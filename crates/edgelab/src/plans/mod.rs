//! What the studies of the whole market share: every company there is and was,
//! read a few at a time; signals bought at the next open that can be; the
//! accounts' closes; and how a figure is judged.
//!
//! - [`setups`]: my entry and exit, the owner's setups with his exits;
//! - [`parts`]: buying in parts, a larger position behind one tight stop;
//! - [`winners`]: what the stocks that rose far had in common;
//! - [`track`]: the main setup followed on days to come.
//!
//! What was tried before them and taken out is in docs/edgelab/what-was-tried.md.
//!
//! **Point in time.** A signal is read from nothing after its close. Companies
//! since delisted are in it, valued out at their last close.
//!
//! **Judged** by resampling months of entry in blocks as long as what is
//! measured, Student's t for the few such blocks there are, Holm's correction
//! over all of a study's tests, and the same direction in both halves of the time.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tradoor_engine::charges::ChargesModel;

use crate::building::{ALPHA, STRETCHES, t_tail};
use crate::config::RunConfig;
use crate::data::{DataSource, Day, DayBar, StockInfo, day_str};
use crate::exits::{median, month};
use crate::momentum::bench_series;
use crate::rsi_weeks::FRESH;
use crate::run::{DataUsed, Progress, RunError, RunResult};
use crate::stats::{bootstrap_blocks, holm};

pub mod account;
pub mod entries;
pub mod mine;
pub mod parts;
pub mod setups;
pub mod track;
pub mod trade;
pub mod winners;

use account::{Closes, Figures};
use entries::Signal;
use trade::{Calendar, Path};

/// The part of the time that is the earlier one, where no date says so.
const LEARN: f64 = 0.6;
/// Sessions before the first signal there can be.
const WARMUP: usize = 378;
/// The market's sessions there must be at the least.
const LEAST_SESSIONS: usize = WARMUP + 252;
/// Fewer trades than this are not judged.
const LEAST: usize = 30;
const DRAWS: u32 = 4_000;
const THREADS: usize = 3;

// ------------------------------------------------------------------ the answer

/// A figure less another, and how sure it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Gap {
    pub gap: f64,
    pub ci90: Option<[f64; 2]>,
    /// Over the earlier half of the cases and the later.
    pub halves: [Option<f64>; 2],
    /// `up`, `down`, `luck` or `few`.
    pub verdict: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IndexRow {
    pub id: String,
    pub whole: Option<Figures>,
    pub later: Option<Figures>,
}

// ------------------------------------------------------------------ judging

/// One case: its day, its own sum and count, and its control's.
type Case = (Day, [f64; 4]);

struct Judged {
    gap: Gap,
    /// Two-sided; none when too few.
    p: Option<f64>,
}

/// The cases' own sum over their count, less the control's (if any), times `scale`.
fn judge(cases: &[Case], block: usize, scale: f64) -> Judged {
    let mut out = Judged { gap: Gap { verdict: "few".into(), ..Gap::default() }, p: None };
    let Some(first) = cases.iter().map(|c| month(c.0)).min() else { return out };
    let months = (cases.iter().map(|c| month(c.0)).max().unwrap_or(first) - first + 1) as usize;
    let mut days: Vec<Day> = cases.iter().map(|c| c.0).collect();
    days.sort_unstable();
    let split = days[days.len() / 2];
    let mut by = vec![[0.0; 4]; months];
    let mut half = [[0.0; 4]; 2];
    for (day, v) in cases {
        for row in [&mut by[(month(*day) - first) as usize], &mut half[(*day >= split) as usize]] {
            (0..4).for_each(|i| row[i] += v[i]);
        }
    }
    let controlled = cases.iter().any(|c| c.1[3] > 0.0);
    let of = |rows: &mut dyn Iterator<Item = &[f64; 4]>| {
        let t = rows.fold([0.0; 4], |t, r| [0, 1, 2, 3].map(|i| t[i] + r[i]));
        (t[1] > 0.0 && (!controlled || t[3] > 0.0)).then(|| (t[0] / t[1] - if controlled { t[2] / t[3] } else { 0.0 }) * scale)
    };
    let Some(gap) = of(&mut by.iter()) else { return out };
    let boot = bootstrap_blocks(months, block, DRAWS, 0x91a2_0000 ^ cases.len() as u64, |picked| of(&mut picked.iter().map(|&m| &by[m])));
    let stretches = by.chunks(block).filter(|c| c.iter().any(|m| m[1] > 0.0)).count();
    out.gap = Gap { gap, ci90: boot.map(|b| b.0), halves: half.map(|h| of(&mut std::iter::once(&h))), verdict: "few".into() };
    if cases.len() >= LEAST && stretches >= STRETCHES {
        let t = boot.filter(|b| b.1 > 1e-12).map(|b| gap / b.1);
        out.p = Some(t.map_or(1.0, |t| (2.0 * t_tail(t.abs(), stretches - 1)).min(1.0)));
    }
    out
}

/// A study's verdicts, corrected together.
fn settle(mut all: Vec<Judged>) -> Vec<Gap> {
    let at: Vec<usize> = (0..all.len()).filter(|&i| all[i].p.is_some()).collect();
    let passed = holm(&at.iter().map(|&i| all[i].p.unwrap_or(1.0)).collect::<Vec<_>>(), ALPHA);
    for (&i, pass) in at.iter().zip(passed) {
        let g = &mut all[i].gap;
        let steady = g.halves.iter().all(|h| h.is_some_and(|h| h * g.gap > 0.0));
        g.verdict = if !(pass && steady) { "luck" } else if g.gap > 0.0 { "up" } else { "down" }.into();
    }
    all.into_iter().map(|j| j.gap).collect()
}

/// Months a block holds for trades held about so many days.
fn block_of(days: impl Iterator<Item = f64>) -> usize {
    ((median(days.collect()) / 30.4).round() as usize).clamp(3, 12)
}

// ------------------------------------------------------------------ the passes

/// Works `n` stocks a few at a time, results in their order; `report` hears how many are done.
fn each<T: Send>(n: usize, cancel: &AtomicBool, report: &dyn Fn(usize), work: impl Fn(usize) -> T + Sync) -> Result<Vec<T>, RunError> {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).saturating_sub(1).clamp(1, THREADS);
    let mut out: Vec<Option<T>> = (0..n).map(|_| None).collect();
    std::thread::scope(|scope| {
        let (send, got) = mpsc::channel();
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                let (send, next, work) = (send.clone(), &next, &work);
                // On Linux a thread takes the priority of the one that starts it: the run's, the lowest.
                scope.spawn(move || {
                    while !cancel.load(Ordering::Relaxed) {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= n {
                            break;
                        }
                        let started = Instant::now();
                        if send.send((i, work(i))).is_err() {
                            break;
                        }
                        // Elsewhere, and besides: a fifth of the time is left to the rest of the machine.
                        std::thread::sleep(started.elapsed() / 4);
                    }
                })
            })
            .collect();
        drop(send);
        let (mut done, mut told) = (0, Instant::now() - Duration::from_secs(1));
        while let Ok((i, v)) = got.recv() {
            out[i] = Some(v);
            done += 1;
            if told.elapsed() > Duration::from_millis(200) {
                report(done);
                told = Instant::now();
            }
        }
        for h in handles {
            if let Err(e) = h.join() {
                std::panic::resume_unwind(e);
            }
        }
    });
    if cancel.load(Ordering::Relaxed) {
        return Err(RunError::Cancelled);
    }
    Ok(out.into_iter().flatten().collect())
}

/// The companies of a look, and where their days are read.
struct Stocks<'a> {
    names: Vec<String>,
    bars: Box<dyn Fn(usize) -> Vec<DayBar> + Sync + 'a>,
    market: Calendar,
}

struct Look<'a> {
    stocks: Stocks<'a>,
    signals: Vec<Signal>,
    /// The places of each stock's signals.
    of: BTreeMap<u32, std::ops::Range<usize>>,
}

type Tell<'a> = &'a dyn Fn(&str, usize, usize);

impl<'a> Look<'a> {
    /// `signals`: each stock's together.
    fn of(stocks: Stocks<'a>, signals: Vec<Signal>) -> Self {
        let mut of: BTreeMap<u32, std::ops::Range<usize>> = BTreeMap::new();
        for (k, s) in signals.iter().enumerate() {
            of.entry(s.stock).or_insert(k..k).end = k + 1;
        }
        Look { stocks, signals, of }
    }
}

impl Look<'_> {
    /// `work` on every signal that could be bought, with its stock's path, the signal and the bar it was bought on.
    fn bought<T: Send>(&self, cancel: &AtomicBool, phase: &str, tell: Tell, keep: impl Fn(&Signal) -> bool + Sync, work: impl Fn(&Path, &Signal, usize) -> Option<T> + Sync) -> Result<Vec<T>, RunError> {
        let list: Vec<u32> = self.of.iter().filter(|(_, r)| self.signals[(*r).clone()].iter().any(&keep)).map(|x| *x.0).collect();
        let out = each(list.len(), cancel, &|d| tell(phase, d, list.len()), |k| {
            let bars = (self.stocks.bars)(list[k] as usize);
            let path = Path::new(&bars, &self.stocks.market);
            self.signals[self.of[&list[k]].clone()].iter().filter(|s| keep(s)).filter_map(|s| work(&path, s, path.buy_after(s.bar as usize)?)).collect::<Vec<T>>()
        })?;
        Ok(out.into_iter().flatten().collect())
    }

    fn gone(&self, p: &Path) -> bool {
        self.stocks.market.days.last().is_some_and(|l| p.bars.last().is_some_and(|b| l - b.day > FRESH))
    }
}

fn mean(xs: impl Iterator<Item = f64>) -> f64 {
    let (n, s) = xs.fold((0usize, 0.0), |(n, s), x| (n + 1, s + x));
    if n > 0 { s / n as f64 } else { 0.0 }
}

fn share(n: usize, of: usize) -> f64 {
    if of > 0 { n as f64 / of as f64 * 100.0 } else { 0.0 }
}

// ------------------------------------------------------------------ what is read

/// Every company there is and was, over the store's own days; and how many of them no longer trade.
fn everyone<'a>(src: &'a dyn DataSource, cancel: &AtomicBool, tell: Tell) -> Result<(Stocks<'a>, usize), RunError> {
    tell("delisted", 0, 1);
    let market = Calendar::new(&src.index_daily());
    let sessions = market.days.len();
    if sessions < LEAST_SESSIONS {
        return Err(RunError::NoData(format!("the test needs two and a half years of NIFTY 50's days, and this server has {sessions} sessions")));
    }
    let listed: Vec<StockInfo> = src.companies();
    let gone = src.gone(cancel);
    if cancel.load(Ordering::Relaxed) {
        return Err(RunError::Cancelled);
    }
    if listed.is_empty() {
        return Err(RunError::NoData("no company's daily prices are here yet".into()));
    }
    let gone: Vec<(String, Vec<DayBar>)> = gone.into_iter().map(|(s, b)| (s.symbol, trade::clean(b))).collect();
    let (n, left) = (listed.len(), gone.len());
    let names = listed.iter().map(|s| s.symbol.clone()).chain(gone.iter().map(|g| g.0.clone())).collect();
    Ok((Stocks { names, bars: Box::new(move |i| if i < n { trade::clean(src.daily(&listed[i].symbol)) } else { gone[i - n].1.clone() }), market }, left))
}

/// The indices bought and held over the sessions from [`WARMUP`] on, and from `later` on, where they are kept that far back.
fn indices(src: &dyn DataSource, days: &[Day], capital: f64, later: usize) -> Vec<IndexRow> {
    [("nifty50", src.index_daily()), ("nifty200", src.benchmark_daily("NIFTY_200_NSEI")), ("nifty500", src.benchmark_daily("NIFTY_500_NSEI"))]
        .into_iter()
        .map(|(id, bars)| {
            let of = |from: usize| bench_series(&bars, &days[from..], capital).map(|s| account::figures(&s));
            IndexRow { id: id.into(), whole: of(WARMUP), later: of(later) }
        })
        .filter(|r| r.whole.is_some() || r.later.is_some())
        .collect()
}

/// The closes, for the accounts, of each stock with a signal to `keep`: from its first buy on.
fn closes_of(look: &Look, cancel: &AtomicBool, tell: Tell, keep: impl Fn(&Signal) -> bool + Sync) -> Result<Closes, RunError> {
    let list: Vec<u32> = look.of.iter().filter(|(_, r)| look.signals[(*r).clone()].iter().any(&keep)).map(|x| *x.0).collect();
    let got = each(list.len(), cancel, &|_| tell("myaccount", 0, 1), |k| {
        let bars = (look.stocks.bars)(list[k] as usize);
        let p = Path::new(&bars, &look.stocks.market);
        let first = look.signals[look.of[&list[k]].clone()].iter().filter(|s| keep(s)).find_map(|s| p.buy_after(s.bar as usize));
        first.map(|first| (list[k], line_from(&p, first)))
    })?;
    Ok(got.into_iter().flatten().collect())
}

/// A stock's closes by session from bar `first` on, the last standing where it did not trade.
fn line_from(p: &Path, first: usize) -> (u32, Vec<f32>) {
    let bars = p.bars;
    let mut j = first;
    let closes = (p.at[first]..=p.at[bars.len() - 1])
        .map(|at| {
            while j + 1 < bars.len() && p.at[j + 1] <= at {
                j += 1;
            }
            bars[j].close as f32
        })
        .collect();
    (p.at[first] as u32, closes)
}

#[cfg(test)]
mod tests;
