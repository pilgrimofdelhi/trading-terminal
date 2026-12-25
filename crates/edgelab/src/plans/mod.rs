//! Swing plans: which entry, exit, buy back and way of building a position
//! would have paid on every NSE company, tested with one button (Edge Lab →
//! Swing plans; docs/edgelab/swing-plans.md has the whole of the design).
//!
//! Everything is fixed here, before any result: four entries ([`entries`]),
//! fourteen exits and five ways to put the money in ([`trade`]), one account
//! ([`account`]). It is a funnel and not every combination:
//!
//! - **A** each entry as one buy, against random liquid stocks bought the same days;
//! - **B** each exit on each entry, against the plain 15% stop;
//! - **C** the 10% and 15% stops with one buy back, against without;
//! - **D** the five ways to build on each entry, against one buy;
//! - **E** the best entry, exit and way of building over the first 60% of the
//!   time, then that one choice, once, on the last 40%;
//! - **F** it as an account of ₹10 lakh, beside two plain ones and the indices.
//!
//! **The measure** of an exit, a way of building and a choice is what the
//! money made over NIFTY 50 in percent of the plan, for each year it was in the
//! market: an exit that holds long does not lead for that alone.
//!
//! **Point in time.** The first 60% is chosen from what was known on the day it
//! ends: a trade still going then is valued at that day's close. Companies
//! since delisted are in it, valued out at their last close.
//!
//! **Judged** by resampling months of entry in blocks as long as what is
//! measured, Student's t for the few such blocks there are, Holm's correction
//! inside each step, and the same direction in both halves of the time.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tradoor_engine::charges::ChargesModel;

use crate::building::{ALPHA, PLANS, STRETCHES, t_tail};
use crate::config::RunConfig;
use crate::data::{DataSource, Day, DayBar, StockInfo, day_str};
use crate::exits::{median, month};
use crate::matrix::holm;
use crate::momentum::bench_series;
use crate::rsi_weeks::FRESH;
use crate::run::{DataUsed, Progress, RunError, RunResult};
use crate::stats::bootstrap_blocks;

pub mod account;
pub mod entries;
pub mod mine;
pub mod parts;
pub mod setups;
pub mod track;
pub mod trade;

use account::{Closes, Figures, Order, Rules, Script, Traded, traded};
use entries::{CONTROL, ENTRIES, Signal};
use trade::{BACKS, BASE, Calendar, EXITS, Path, exit_at};

/// The part of the time a choice is made on.
const LEARN: f64 = 0.6;
/// Sessions before the first signal there can be: the first entry's, the longest.
const WARMUP: usize = 378;
/// The market's sessions there must be at the least.
const LEAST_SESSIONS: usize = WARMUP + 252;
/// Fewer trades than this are not judged, nor chosen.
const LEAST: usize = 30;
const DRAWS: u32 = 4_000;
/// The spans an entry is followed over: 3, 6 and 12 months.
pub const SPANS: [usize; 3] = [63, 126, 252];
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
#[serde(rename_all = "camelCase")]
pub struct SpanRow {
    pub sessions: usize,
    pub n: usize,
    pub ret: f64,
    pub median: f64,
    /// Percent that were up.
    pub up: f64,
    /// Less NIFTY 50 over the same days.
    pub over: f64,
    /// The random stocks of the same days, and the entry less them; none for the random stocks themselves.
    pub control: Option<f64>,
    pub against: Option<Gap>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryRow {
    /// One of [`ENTRIES`], or `control`.
    pub id: String,
    pub signals: usize,
    /// Signals no open in ten days could be bought after.
    pub unbought: usize,
    pub n: usize,
    pub stocks: usize,
    /// Bought in a company that has stopped trading since.
    pub gone: usize,
    pub spans: Vec<SpanRow>,
    /// The deepest fall from a high in the 12 months after: middle and 90th percentile.
    pub fall: Option<[f64; 2]>,
}

/// A set of trades' figures, percent of the plan.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sum {
    pub n: usize,
    pub ret: f64,
    pub median: f64,
    pub won: f64,
    pub over: f64,
    pub days: f64,
    /// Over NIFTY for each year in the market: the measure.
    pub a_year: f64,
    pub worst: f64,
    pub fall: f64,
    pub put: f64,
    pub orders: f64,
    /// Percent sold by the first stop.
    pub stopped: f64,
    pub open: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tried {
    pub id: String,
    #[serde(flatten)]
    pub sum: Sum,
    /// Against the step's plain one, by its measure.
    pub against: Option<Gap>,
    /// Ways of building only: the worst fall less one buy's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fall_against: Option<Gap>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub entry: String,
    pub rows: Vec<Tried>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackRow {
    pub entry: String,
    pub exit: String,
    pub plain: Sum,
    pub back: Sum,
    /// How many were bought back.
    pub again: usize,
    /// Points of the plan over NIFTY a trade, with less without.
    pub against: Gap,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub entry: String,
    pub exit: String,
    pub build: String,
    /// Combinations looked at to choose it.
    pub tried: usize,
    /// Over the first part, as known on its last day; over the later; and the random stocks of the later part's days.
    pub learnt: Sum,
    pub later: Sum,
    pub control: Sum,
    /// The later part a year in the market: against NIFTY 50, and against the random stocks.
    pub nifty: Gap,
    pub random: Gap,
    /// `held`, `luck`, `no` or `few`.
    pub verdict: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AccountRow {
    /// `chosen`, `plain` or `control`.
    pub id: String,
    pub entry: String,
    pub exit: String,
    pub build: String,
    pub whole: Traded,
    pub later: Traded,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IndexRow {
    pub id: String,
    pub whole: Option<Figures>,
    pub later: Option<Figures>,
}

/// The years before the main part, on companies listed today alone: a look, never judged.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Earlier {
    pub from: String,
    pub to: String,
    pub stocks: usize,
    pub entries: Vec<EntryRow>,
    pub chosen: Option<Sum>,
    pub control: Option<Sum>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlansResult {
    pub from: String,
    pub to: String,
    /// The day the later part begins.
    pub split: String,
    pub sessions: usize,
    /// Companies read, those of them that have stopped trading, and those ever liquid enough.
    pub stocks: usize,
    pub gone: usize,
    pub liquid: usize,
    pub capital: f64,
    pub risk: f64,
    pub entries: Vec<EntryRow>,
    pub exits: Vec<Step>,
    pub backs: Vec<BackRow>,
    /// Sold by the choice's exit, whatever the entry.
    pub builds: Vec<Step>,
    pub choice: Option<Choice>,
    pub accounts: Vec<AccountRow>,
    pub indices: Vec<IndexRow>,
    pub earlier: Option<Earlier>,
}

// ------------------------------------------------------------------ judging

/// One case: its day, its own sum and count, and its control's.
type Case = (Day, [f64; 4]);

struct Judged {
    gap: Gap,
    /// Two-sided, and of "no more than nothing"; none when too few.
    p: Option<f64>,
    p_up: Option<f64>,
}

/// The cases' own sum over their count, less the control's (if any), times `scale`.
fn judge(cases: &[Case], block: usize, scale: f64) -> Judged {
    let mut out = Judged { gap: Gap { verdict: "few".into(), ..Gap::default() }, p: None, p_up: None };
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
        out.p_up = Some(t.map_or(1.0, |t| t_tail(t, stretches - 1)));
    }
    out
}

/// A step's verdicts, corrected together.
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

/// A trade's figures kept small: there are a million of them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Out {
    ret: f32,
    over: f32,
    days: f32,
    fall: f32,
    put: f32,
    orders: u8,
    open: bool,
    stopped: bool,
    back: bool,
}

impl Out {
    fn of(m: trade::Made) -> Self {
        Self { ret: m.ret as f32, over: m.over as f32, days: m.days as f32, fall: m.fall as f32, put: m.put as f32, orders: m.orders.min(255) as u8, open: m.open, stopped: m.stopped, back: m.back }
    }
}

/// A signal bought: what followed.
#[derive(Clone, Debug)]
struct Bought {
    entry: usize,
    /// The day it was seen on, and the one it was bought on.
    seen: Day,
    day: Day,
    stock: u32,
    gone: bool,
    /// Return and return over NIFTY by [`SPANS`].
    spans: [Option<[f32; 2]>; 3],
    fall: Option<f32>,
    exits: Vec<Out>,
    /// As known on the day the first part ends; only those bought in it.
    learnt: Vec<Out>,
    backs: Vec<Out>,
}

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
    liquid: usize,
}

type Tell<'a> = &'a dyn Fn(&str, usize, usize);

fn look<'a>(stocks: Stocks<'a>, cancel: &AtomicBool, phase: &str, tell: Tell) -> Result<Look<'a>, RunError> {
    let n = stocks.names.len();
    let scans = each(n, cancel, &|d| tell(phase, d, n), |i| {
        let bars = (stocks.bars)(i);
        entries::scan(i as u32, &stocks.names[i], &Path::new(&bars, &stocks.market), &stocks.market)
    })?;
    let liquid = scans.iter().filter(|s| s.liquid).count();
    let signals = entries::settle(scans, &stocks.market);
    Ok(Look::of(stocks, signals, liquid))
}

impl<'a> Look<'a> {
    /// `signals`: each stock's together.
    fn of(stocks: Stocks<'a>, signals: Vec<Signal>, liquid: usize) -> Self {
        let mut of: BTreeMap<u32, std::ops::Range<usize>> = BTreeMap::new();
        for (k, s) in signals.iter().enumerate() {
            of.entry(s.stock).or_insert(k..k).end = k + 1;
        }
        Look { stocks, signals, of, liquid }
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

/// The last bar on or before a day.
fn upto(p: &Path, day: Day) -> usize {
    p.bars.partition_point(|b| b.day <= day).saturating_sub(1)
}

fn outcomes(look: &Look, split: Option<Day>, cfg: &RunConfig, cancel: &AtomicBool, phase: &str, tell: Tell) -> Result<Vec<Bought>, RunError> {
    let market = &look.stocks.market;
    let charges = &cfg.charges;
    look.bought(cancel, phase, tell, |_| true, |p, s, buy| {
        let day = p.bars[buy].day;
        let last = p.bars.len() - 1;
        let price = p.bars[buy].open * (1.0 + p.slip(buy));
        let start = market.at(day)?;
        let end = |n: usize| market.days.get(start + n - 1).copied();
        let spans = SPANS.map(|n| {
            let end = end(n)?;
            let ret = (p.bars[upto(p, end)].close / price - 1.0) * 100.0;
            Some([ret as f32, (ret - market.change(day, end)?) as f32])
        });
        let fall = end(SPANS[2]).map(|end| {
            let (mut high, mut fall) = (price, 0.0f64);
            for b in &p.bars[buy..=upto(p, end)] {
                high = high.max(b.close);
                fall = fall.max((1.0 - b.close / high) * 100.0);
            }
            fall as f32
        });
        let out = |exit: usize, back: bool, last: usize| trade::made(p, &trade::run(p, buy, crate::building::Plan::Once, EXITS[exit].1, back, last), market, charges).map(Out::of);
        let exits: Vec<Out> = (0..EXITS.len()).map(|x| out(x, false, last)).collect::<Option<_>>()?;
        let learnt = match split.filter(|s| day < *s) {
            // What had ended by then is the same; the rest is cut there.
            Some(s) => (0..EXITS.len()).map(|x| out(x, false, upto(p, s - 1))).collect::<Option<_>>()?,
            None => Vec::new(),
        };
        let backs = BACKS.iter().map(|&x| out(x, true, last)).collect::<Option<_>>()?;
        Some(Bought { entry: s.entry as usize, seen: s.day, day, stock: s.stock, gone: look.gone(p), spans, fall, exits, learnt, backs })
    })
}

/// A signal built up in each way, sold by one exit: whole, and as known on the split's day.
struct BuiltUp {
    entry: usize,
    seen: Day,
    day: Day,
    ways: Vec<Out>,
    learnt: Vec<Out>,
}

fn build_up(look: &Look, exit: usize, split: Option<Day>, cfg: &RunConfig, cancel: &AtomicBool, phase: &str, tell: Tell) -> Result<Vec<BuiltUp>, RunError> {
    look.bought(cancel, phase, tell, |_| true, |p, s, buy| {
        let day = p.bars[buy].day;
        let all = |last: usize| PLANS.iter().map(|(_, plan)| trade::made(p, &trade::run(p, buy, *plan, EXITS[exit].1, false, last), &look.stocks.market, &cfg.charges).map(Out::of)).collect::<Option<Vec<Out>>>();
        Some(BuiltUp { entry: s.entry as usize, seen: s.day, day, ways: all(p.bars.len() - 1)?, learnt: if split.is_some_and(|s| day < s) { all(upto(p, split? - 1))? } else { Vec::new() } })
    })
}

// ------------------------------------------------------------------ the tables

fn mean(xs: impl Iterator<Item = f64>) -> f64 {
    let (n, s) = xs.fold((0usize, 0.0), |(n, s), x| (n + 1, s + x));
    if n > 0 { s / n as f64 } else { 0.0 }
}

fn share(n: usize, of: usize) -> f64 {
    if of > 0 { n as f64 / of as f64 * 100.0 } else { 0.0 }
}

fn sum(of: &[Out]) -> Sum {
    let n = of.len();
    if n == 0 {
        return Sum::default();
    }
    let avg = |f: &dyn Fn(&Out) -> f32| mean(of.iter().map(|o| f(o) as f64));
    Sum {
        n,
        ret: avg(&|o| o.ret),
        median: median(of.iter().map(|o| o.ret as f64).collect()),
        won: share(of.iter().filter(|o| o.ret > 0.0).count(), n),
        over: avg(&|o| o.over),
        days: avg(&|o| o.days),
        a_year: a_year(of.iter()),
        worst: of.iter().map(|o| o.ret as f64).fold(f64::INFINITY, f64::min),
        fall: avg(&|o| o.fall),
        put: avg(&|o| o.put),
        orders: mean(of.iter().map(|o| o.orders as f64)),
        stopped: share(of.iter().filter(|o| o.stopped).count(), n),
        open: of.iter().filter(|o| o.open).count(),
    }
}

/// Over NIFTY for each year in the market; a trade bought and valued on one day was in it for one.
fn a_year<'a>(of: impl Iterator<Item = &'a Out>) -> f64 {
    let (over, days) = of.fold((0.0, 0.0), |(o, d), x| (o + x.over as f64, d + held(x)));
    if days > 0.0 { over / days * 365.0 } else { 0.0 }
}

fn held(o: &Out) -> f64 {
    (o.days as f64).max(1.0)
}

fn name(entry: usize) -> String {
    ENTRIES.get(entry).copied().unwrap_or("control").into()
}

/// The random stocks bought after the same close, averaged: a control for each signal of that day.
fn control<'a, T>(all: &'a [T], entry: impl Fn(&T) -> usize, day: impl Fn(&T) -> Day, value: impl Fn(&'a T) -> Option<Vec<f64>>) -> HashMap<Day, Vec<f64>> {
    let mut by: HashMap<Day, (usize, Vec<f64>)> = HashMap::new();
    for x in all.iter().filter(|x| entry(x) == CONTROL) {
        if let Some(v) = value(x) {
            let e = by.entry(day(x)).or_insert_with(|| (0, vec![0.0; v.len()]));
            e.0 += 1;
            e.1.iter_mut().zip(v).for_each(|(a, b)| *a += b);
        }
    }
    by.into_iter().map(|(d, (n, v))| (d, v.into_iter().map(|x| x / n as f64).collect())).collect()
}

/// Step A. `judged`: with verdicts (none of the earlier years).
fn entry_rows(look: &Look, all: &[Bought], judged: bool) -> Vec<EntryRow> {
    let pools: Vec<HashMap<Day, Vec<f64>>> = (0..SPANS.len()).map(|s| control(all, |b| b.entry, |b| b.seen, |b| b.spans[s].map(|v| vec![v[0] as f64]))).collect();
    let mut tests = Vec::new();
    let mut rows: Vec<EntryRow> = (0..=CONTROL)
        .map(|e| {
            let of: Vec<&Bought> = all.iter().filter(|b| b.entry == e).collect();
            let signals = look.signals.iter().filter(|s| s.entry as usize == e).count();
            let spans = (0..SPANS.len())
                .map(|s| {
                    let known: Vec<(Day, [f32; 2])> = of.iter().filter_map(|b| Some((b.seen, b.spans[s]?))).collect();
                    let ret: Vec<f64> = known.iter().map(|k| k.1[0] as f64).collect();
                    let mut row = SpanRow { sessions: SPANS[s], n: known.len(), ret: mean(ret.iter().copied()), up: share(ret.iter().filter(|r| **r > 0.0).count(), ret.len()), over: mean(known.iter().map(|k| k.1[1] as f64)), median: median(ret), ..SpanRow::default() };
                    if e != CONTROL {
                        let cases: Vec<Case> = known.iter().filter_map(|k| Some((k.0, [k.1[0] as f64, 1.0, pools[s].get(&k.0)?[0], 1.0]))).collect();
                        row.control = (!cases.is_empty()).then(|| mean(cases.iter().map(|c| c.1[2])));
                        tests.push(judge(&cases, SPANS[s] / 21, 1.0));
                    }
                    row
                })
                .collect();
            let mut fall: Vec<f64> = of.iter().filter_map(|b| b.fall).map(f64::from).collect();
            fall.sort_by(f64::total_cmp);
            let mut stocks: Vec<u32> = of.iter().map(|b| b.stock).collect();
            stocks.sort_unstable();
            stocks.dedup();
            EntryRow {
                id: name(e),
                signals,
                unbought: signals - of.len(),
                n: of.len(),
                stocks: stocks.len(),
                gone: of.iter().filter(|b| b.gone).count(),
                spans,
                fall: (!fall.is_empty()).then(|| [median(fall.clone()), fall[(fall.len() * 9).div_ceil(10) - 1]]),
            }
        })
        .collect();
    if judged {
        let said = settle(tests);
        rows.iter_mut().take(CONTROL).flat_map(|r| r.spans.iter_mut()).zip(said).for_each(|(r, g)| r.against = Some(g));
    }
    rows
}

/// Step B.
fn exit_rows(all: &[Bought]) -> Vec<Step> {
    let mut tests = Vec::new();
    let mut out: Vec<Step> = (0..=CONTROL)
        .map(|e| {
            let of: Vec<&Bought> = all.iter().filter(|b| b.entry == e).collect();
            let rows = EXITS
                .iter()
                .enumerate()
                .map(|(x, (id, _))| {
                    if x != BASE && e != CONTROL {
                        let cases: Vec<Case> = of.iter().map(|b| (b.day, [b.exits[x].over as f64, held(&b.exits[x]), b.exits[BASE].over as f64, held(&b.exits[BASE])])).collect();
                        tests.push(judge(&cases, block_of(of.iter().map(|b| b.exits[x].days.max(b.exits[BASE].days) as f64)), 365.0));
                    }
                    Tried { id: id.to_string(), sum: sum(&of.iter().map(|b| b.exits[x]).collect::<Vec<_>>()), ..Tried::default() }
                })
                .collect();
            Step { entry: name(e), rows }
        })
        .collect();
    let mut said = settle(tests).into_iter();
    for step in out.iter_mut().take(CONTROL) {
        step.rows.iter_mut().enumerate().filter(|(x, _)| *x != BASE).for_each(|(_, r)| r.against = said.next());
    }
    out
}

/// Step C.
fn back_rows(all: &[Bought]) -> Vec<BackRow> {
    let mut tests = Vec::new();
    let mut out = Vec::new();
    for e in 0..CONTROL {
        let of: Vec<&Bought> = all.iter().filter(|b| b.entry == e).collect();
        for (k, &x) in BACKS.iter().enumerate() {
            let cases: Vec<Case> = of.iter().map(|b| (b.day, [b.backs[k].over as f64, 1.0, b.exits[x].over as f64, 1.0])).collect();
            tests.push(judge(&cases, block_of(of.iter().map(|b| b.backs[k].days as f64)), 1.0));
            let pick = |f: &dyn Fn(&Bought) -> Out| sum(&of.iter().map(|b| f(b)).collect::<Vec<_>>());
            out.push(BackRow { entry: name(e), exit: EXITS[x].0.into(), plain: pick(&|b| b.exits[x]), back: pick(&|b| b.backs[k]), again: of.iter().filter(|b| b.backs[k].back).count(), against: Gap::default() });
        }
    }
    out.iter_mut().zip(settle(tests)).for_each(|(r, g)| r.against = g);
    out
}

/// Step D.
fn build_rows(all: &[BuiltUp]) -> Vec<Step> {
    let mut tests = Vec::new();
    let mut out: Vec<Step> = (0..=CONTROL)
        .map(|e| {
            let of: Vec<&BuiltUp> = all.iter().filter(|b| b.entry == e).collect();
            let rows = PLANS
                .iter()
                .enumerate()
                .map(|(k, (id, _))| {
                    if k > 0 && e != CONTROL {
                        let block = block_of(of.iter().map(|b| b.ways[k].days.max(b.ways[0].days) as f64));
                        for f in [(|o: &Out| o.over as f64) as fn(&Out) -> f64, |o| o.fall as f64] {
                            tests.push(judge(&of.iter().map(|b| (b.day, [f(&b.ways[k]), 1.0, f(&b.ways[0]), 1.0])).collect::<Vec<_>>(), block, 1.0));
                        }
                    }
                    Tried { id: id.to_string(), sum: sum(&of.iter().map(|b| b.ways[k]).collect::<Vec<_>>()), ..Tried::default() }
                })
                .collect();
            Step { entry: name(e), rows }
        })
        .collect();
    let mut said = settle(tests).into_iter();
    for step in out.iter_mut().take(CONTROL) {
        for r in step.rows.iter_mut().skip(1) {
            (r.against, r.fall_against) = (said.next(), said.next());
        }
    }
    out
}

/// The best entry and exit over the first part, by the measure; none where nothing has the trades to be chosen.
fn best(all: &[Bought]) -> Option<(usize, usize, usize)> {
    let mut tried = 0;
    let mut top: Option<(f64, usize, usize)> = None;
    for e in 0..CONTROL {
        let of: Vec<&Bought> = all.iter().filter(|b| b.entry == e && !b.learnt.is_empty()).collect();
        if of.len() < LEAST {
            continue;
        }
        for x in 0..EXITS.len() {
            tried += 1;
            let made = a_year(of.iter().map(|b| &b.learnt[x]));
            if top.is_none_or(|t| made > t.0) {
                top = Some((made, e, x));
            }
        }
    }
    top.map(|t| (t.1, t.2, tried))
}

/// Step E: the way of building chosen on the first part, and the one look at the later.
fn choose(all: &[BuiltUp], entry: usize, exit: usize, tried: usize, split: Day) -> Choice {
    let mine: Vec<&BuiltUp> = all.iter().filter(|b| b.entry == entry).collect();
    let learnt: Vec<&BuiltUp> = mine.iter().copied().filter(|b| !b.learnt.is_empty()).collect();
    let way = (0..PLANS.len()).map(|k| (a_year(learnt.iter().map(|b| &b.learnt[k])), k)).reduce(|a, b| if b.0 > a.0 { b } else { a }).map_or(0, |b| b.1);
    let later: Vec<&BuiltUp> = mine.into_iter().filter(|b| b.day >= split).collect();
    let pool = control(all, |b| b.entry, |b| b.seen, |b| Some(vec![b.ways[way].over as f64, held(&b.ways[way])]));
    let block = block_of(later.iter().map(|b| b.ways[way].days as f64));
    let own = |b: &BuiltUp| [b.ways[way].over as f64, held(&b.ways[way])];
    let nifty = judge(&later.iter().map(|b| (b.day, [own(b)[0], own(b)[1], 0.0, 0.0])).collect::<Vec<_>>(), block, 365.0);
    let random = judge(&later.iter().filter_map(|b| pool.get(&b.seen).map(|c| (b.day, [own(b)[0], own(b)[1], c[0], c[1]]))).collect::<Vec<_>>(), block, 365.0);
    // One look, both to be passed: no correction to make.
    let word = |j: &Judged| match j.p_up {
        None => "few",
        Some(_) if j.gap.gap <= 0.0 => "down",
        Some(p) if p < ALPHA => "up",
        Some(_) => "luck",
    };
    let words = [word(&nifty), word(&random)];
    let verdict = if words.contains(&"few") { "few" } else if words == ["up", "up"] { "held" } else if words.contains(&"down") { "no" } else { "luck" };
    let days: std::collections::HashSet<Day> = later.iter().map(|b| b.seen).collect();
    let said = |j: Judged, w: &str| Gap { verdict: w.into(), ..j.gap };
    Choice {
        entry: name(entry),
        exit: EXITS[exit].0.into(),
        build: PLANS[way].0.into(),
        tried: tried + PLANS.len() - 1,
        learnt: sum(&learnt.iter().map(|b| b.learnt[way]).collect::<Vec<_>>()),
        control: sum(&all.iter().filter(|b| b.entry == CONTROL && days.contains(&b.seen)).map(|b| b.ways[way]).collect::<Vec<_>>()),
        later: sum(&later.iter().map(|b| b.ways[way]).collect::<Vec<_>>()),
        nifty: said(nifty, words[0]),
        random: said(random, words[1]),
        verdict: verdict.into(),
    }
}

// ------------------------------------------------------------------ step F

/// The accounts' trades: `plans` as (entry, exit, way of building); each one's scripts, and the closes of every stock in them.
fn scripts(look: &Look, plans: &[(usize, usize, usize)], cancel: &AtomicBool, tell: Tell) -> Result<(Vec<Vec<Script>>, Closes), RunError> {
    let market = &look.stocks.market;
    let wanted = |s: &Signal| plans.iter().any(|p| p.0 == s.entry as usize);
    let list: Vec<u32> = look.of.iter().filter(|(_, r)| look.signals[(*r).clone()].iter().any(wanted)).map(|x| *x.0).collect();
    let got = each(list.len(), cancel, &|d| tell("account", d, list.len()), |k| {
        let bars = (look.stocks.bars)(list[k] as usize);
        let p = Path::new(&bars, market);
        let gone = look.gone(&p);
        let mut made: Vec<(usize, Script)> = Vec::new();
        let mut first = None;
        for s in look.signals[look.of[&list[k]].clone()].iter().filter(|s| wanted(s)) {
            let Some(buy) = p.buy_after(s.bar as usize) else { continue };
            first.get_or_insert(buy);
            let moves = entries::moves(&p, s.bar as usize, market);
            for (k, &(_, exit, way)) in plans.iter().enumerate().filter(|(_, plan)| plan.0 == s.entry as usize) {
                let t = trade::run(&p, buy, PLANS[way].1, EXITS[exit].1, false, p.bars.len() - 1);
                made.push((k, Script { stock: s.stock, moves, risk: EXITS[exit].1.risk(), fills: t.fills.iter().map(|f| (p.at[f.bar] as u32, f.units, f.price)).collect(), within: Vec::new(), gone: (gone && t.left > 0.0).then(|| p.at[t.end] as u32) }));
            }
        }
        let line = first.map(|first| line_from(&p, first));
        (list[k], made, line)
    })?;
    let mut out: Vec<Vec<Script>> = vec![Vec::new(); plans.len()];
    let mut closes = Closes::new();
    for (stock, made, line) in got {
        made.into_iter().for_each(|(k, s)| out[k].push(s));
        closes.extend(line.map(|l| (stock, l)));
    }
    out.iter_mut().for_each(|v| v.sort_by_key(|s| (s.fills[0].0, s.stock)));
    Ok((out, closes))
}

// ------------------------------------------------------------------ the run

/// Changes with what the test works out: an answer kept from an older one is not given again.
pub const VERSION: u32 = 1;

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

pub fn run(src: &dyn DataSource, cfg: &RunConfig, cancel: &AtomicBool, progress: &dyn Fn(Progress)) -> Result<RunResult, RunError> {
    let tell = |phase: &str, done: usize, total: usize| progress(Progress { phase: phase.into(), done, total, ..Progress::default() });
    let stopped = || cancel.load(Ordering::Relaxed);
    let (stocks, left) = everyone(src, cancel, &tell)?;
    let market = stocks.market.clone();
    let sessions = market.days.len();
    let n = stocks.names.len();
    let split = market.days[WARMUP + ((sessions - WARMUP) as f64 * LEARN) as usize];
    let main = look(
        stocks,
        cancel,
        "entries",
        &tell,
    )?;
    let all = outcomes(&main, Some(split), cfg, cancel, "exits", &tell)?;
    let best = best(&all);
    // With nothing to choose from, the plain exit: the ways to build are told all the same.
    let (entry, exit, tried) = best.unwrap_or((0, exit_at("avg200"), 0));
    let built = build_up(&main, exit, Some(split), cfg, cancel, "building", &tell)?;
    let choice = best.map(|_| choose(&built, entry, exit, tried, split));
    let way = choice.as_ref().and_then(|c| PLANS.iter().position(|p| p.0 == c.build)).unwrap_or(0);

    // F: the accounts, from the first session a signal could be bought on, and again from the split.
    let pc = &cfg.plans;
    let rules = Rules { capital: pc.capital, risk: pc.risk_pct, idle: 0.0 };
    let plain = (0, exit_at("avg200"), 0);
    let plans = [(entry, exit, way), plain, (CONTROL, exit, way)];
    let (lists, closes) = scripts(&main, &plans, cancel, &tell)?;
    let days = &market.days;
    let later = days.partition_point(|d| *d < split);
    let mut accounts = Vec::new();
    for (k, id) in ["chosen", "plain", "control"].into_iter().enumerate() {
        if stopped() {
            return Err(RunError::Cancelled);
        }
        tell("account", k, 3);
        if k != 1 && choice.is_none() {
            continue;
        }
        // Random stocks are taken in a random order: strongest first would be a plan of its own.
        let order = if k == 2 { Order::Random(0x5eed) } else { Order::Strongest };
        let go = |from: usize| traded(&lists[k], &closes, days, from, sessions - 1, rules, order, &cfg.charges);
        let (e, x, w) = plans[k];
        accounts.push(AccountRow { id: id.into(), entry: name(e), exit: EXITS[x].0.into(), build: PLANS[w].0.into(), whole: go(WARMUP), later: go(later) });
    }
    let indices = indices(src, days, pc.capital, later);

    let earlier = earlier(src, &src.companies(), days[0], choice.is_some().then_some((entry, exit, way)), cfg, cancel, &tell)?;
    tell("done", 1, 1);
    let result = PlansResult {
        from: day_str(days[0]),
        to: day_str(days[sessions - 1]),
        split: day_str(split),
        sessions,
        stocks: n,
        gone: left,
        liquid: main.liquid,
        capital: pc.capital,
        risk: pc.risk_pct,
        entries: entry_rows(&main, &all, true),
        exits: exit_rows(&all),
        backs: back_rows(&all),
        builds: build_rows(&built),
        choice,
        accounts,
        indices,
        earlier,
    };
    Ok(RunResult {
        mode: crate::config::Mode::Plans,
        setup: "swing-plans".into(),
        setup_name: "Swing plans".into(),
        from: Some(result.from.clone()),
        to: Some(result.to.clone()),
        days: sessions,
        data: DataUsed { prep: crate::prepare::PrepCounts { stocks: result.stocks, ..Default::default() }, ..DataUsed::default() },
        plans: Some(result),
        ..RunResult::default()
    })
}

/// The broker's years before the main part: the same entries on companies still listed, and the choice on them.
fn earlier(src: &dyn DataSource, listed: &[StockInfo], first: Day, choice: Option<(usize, usize, usize)>, cfg: &RunConfig, cancel: &AtomicBool, tell: Tell) -> Result<Option<Earlier>, RunError> {
    let before = |mut b: Vec<DayBar>| {
        b.retain(|b| b.day < first);
        b
    };
    let market = Calendar::new(&before(src.index_joined()));
    if market.days.len() < LEAST_SESSIONS {
        return Ok(None);
    }
    let days = market.days.clone();
    let stocks = Stocks { names: listed.iter().map(|s| s.symbol.clone()).collect(), bars: Box::new(|i| trade::clean(before(src.joined(&listed[i].symbol)))), market };
    let look = look(stocks, cancel, "earlier", tell)?;
    if look.signals.is_empty() {
        return Ok(None);
    }
    let all = outcomes(&look, None, cfg, cancel, "earlier", tell)?;
    let built = match choice {
        Some((entry, exit, way)) => {
            let built = build_up(&look, exit, None, cfg, cancel, "earlier", tell)?;
            let of = |e: usize| sum(&built.iter().filter(|b| b.entry == e).map(|b| b.ways[way]).collect::<Vec<_>>());
            Some((of(entry), of(CONTROL)))
        }
        None => None,
    };
    let (chosen, control) = built.unzip();
    Ok(Some(Earlier { from: day_str(days[0]), to: day_str(days[days.len() - 1]), stocks: look.liquid, entries: entry_rows(&look, &all, false), chosen, control }))
}

#[cfg(test)]
mod tests;
