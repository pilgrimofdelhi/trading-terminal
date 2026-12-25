//! The four entries tested and the stocks they are set against, each seen on
//! one close and read from nothing after it. `crates/edgelab/src/plans/mod.rs`
//! says what for.
//!
//! 1. **A new uptrend**: [`crate::uptrends::starts`].
//! 2. **A pullback in an uptrend**: a close over a rising 200-day average, in a
//!    stock with a 52-week high close within 60 sessions, that is back over its
//!    20-day average after closes under it in which a low came within 3% of the
//!    50-day average (or under it).
//! 3. **Already up 100%**: a 52-week high close at least twice the close of 252
//!    sessions before; the first in 63 sessions.
//! 4. **A breakout from a tight base with volume**: the day before, the stock
//!    passed the Screener's own VCP or Flat base; today it passes its Pocket
//!    pivot and closes over that base's highest high.
//!
//! The second and fourth count once in 20 sessions. A stock counts on days it
//! traded ₹10 crore a day over 20 days. There is no floor on its price: the
//! prices here are adjusted for later splits, and a floor on them would leave
//! out just the stocks that rose enough to be split.

use tradoor_engine::strength::{self, Moves};
use tradoor_screens::{self as screens, Bar, Ctx, Rule};

use super::trade::{Calendar, Path};
use crate::data::{Day, DayBar};
use crate::uptrends;

pub const ENTRIES: [&str; 4] = ["trend", "pullback", "doubled", "breakout"];
/// The random liquid stocks' place after the entries.
pub const CONTROL: usize = 4;
/// Random stocks kept a session.
pub const PICKS: usize = 10;
const YEAR: usize = 252;
/// The least traded a day, ₹.
const VALUE: f64 = 1e8;
const RISING: usize = 20;
/// Sessions between two of an entry in one stock.
const GAPS: [usize; 4] = [0, 20, 63, 20];

/// A close an entry was seen on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Signal {
    pub stock: u32,
    pub entry: u8,
    /// The stock's bar, and its day.
    pub bar: u32,
    pub day: Day,
    /// An entry on a VCP counts only if the stock's RS rating the day before was 70 or more: its score, to be rated.
    needs: Option<(usize, f64)>,
}

impl Signal {
    /// One that needs nothing more to stand.
    pub(super) fn at(stock: u32, entry: u8, bar: u32, day: Day) -> Self {
        Self { stock, entry, bar, day, needs: None }
    }
}

/// What a stock gives the first pass.
#[derive(Default)]
pub struct Scan {
    pub signals: Vec<Signal>,
    /// Its RS score on each session it was liquid enough for the Screener.
    pub scores: Vec<(u32, f32)>,
    /// Sessions it could have been picked at random on, with its draw.
    pub draws: Vec<(u32, u32, u64)>,
    pub liquid: bool,
}

pub fn liquid(p: &Path, i: usize) -> bool {
    p.value(i).is_some_and(|v| v >= VALUE)
}

fn rule(id: &str) -> Rule {
    screens::RULES.iter().find(|r| r.0 == id).map(|r| r.4).expect("a screen of that name")
}

/// A number for a stock on a session, the same every run, that nothing about the stock shows in.
pub(super) fn draw(symbol: &str, session: usize) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in symbol.bytes().chain((session as u64).to_le_bytes()) {
        h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
    }
    h ^= h >> 32;
    h = h.wrapping_mul(0xd6e8_feb8_6659_fd93);
    h ^ (h >> 32)
}

/// How strong the stock was at the close of `i`: the order an account takes the day's signals in.
pub fn moves(p: &Path, i: usize, market: &Calendar) -> Option<Moves> {
    let at = p.at[i];
    let sessions = &market.days[(at + 1).saturating_sub(strength::SESSIONS)..=at];
    let from = p.bars.partition_point(|b| b.day < sessions[0]).saturating_sub(1);
    let closes: Vec<(i64, f64)> = p.bars[from..=i].iter().map(|b| (b.day, b.close)).collect();
    strength::moves(sessions, &closes).ok()
}

/// Whether bar `i` closed at its highest of 252, by bar.
fn highs(bars: &[DayBar]) -> Vec<bool> {
    let mut top: std::collections::VecDeque<usize> = Default::default();
    (0..bars.len())
        .map(|i| {
            while top.back().is_some_and(|&j| bars[j].close <= bars[i].close) {
                top.pop_back();
            }
            top.push_back(i);
            while top.front().is_some_and(|&j| j + YEAR <= i) {
                top.pop_front();
            }
            i + 1 >= YEAR && top.front() == Some(&i)
        })
        .collect()
}

/// The closes a pullback ended on.
fn pullbacks(p: &Path, high: &[bool]) -> Vec<usize> {
    let mut out = Vec::new();
    // The dip going on: whether a low in it came near the 50-day average.
    let mut dip: Option<bool> = None;
    let mut last_high: Option<usize> = None;
    for i in 0..p.bars.len() {
        if high[i] {
            last_high = Some(i);
        }
        let (Some(a20), Some(a50)) = (p.average(i, 20), p.average(i, 50)) else { continue };
        if p.bars[i].close <= a20 {
            dip = Some(dip.unwrap_or(false) || p.bars[i].low <= a50 * 1.03);
            continue;
        }
        let touched = dip.take() == Some(true);
        let up = p.average(i, 200).is_some_and(|a| p.bars[i].close > a && i >= RISING && p.average(i - RISING, 200).is_some_and(|b| a > b));
        if touched && up && last_high.is_some_and(|h| i - h <= 60) {
            out.push(i);
        }
    }
    out
}

/// The closes a stock broke out of a tight base on; with the RS score to be rated where only the VCP saw the base.
fn breakouts(p: &Path, bars: &[Bar]) -> Vec<(usize, Option<f64>)> {
    let (vcp, flat, pocket) = (rule("vcp"), rule("flat-base"), rule("pocket-pivot"));
    let ctx = |i: usize, rs| Ctx { s: &bars[(i + 1).saturating_sub(screens::KEPT)..=i], rs, bench: None, delivery: &[], fin: None };
    (YEAR + 1..bars.len())
        .filter_map(|i| {
            // The cheap checks first: over the last five weeks' high, as either base's is, on an up day.
            let near = screens::highest(&bars[i - 25..i]);
            if bars[i].close <= near || !liquid(p, i) || pocket(&ctx(i, None)).is_none() {
                return None;
            }
            let base = ctx(i - 1, Some(99));
            let over = |days: usize| bars[i].close > screens::highest(&bars[i.saturating_sub(days)..i]);
            if flat(&base).is_some() && screens::flat_base(base.s).is_some_and(|(days, _)| over(days)) {
                return Some((i, None));
            }
            (vcp(&base).is_some() && over(45)).then(|| (i, screens::rs_score(base.s)))
        })
        .collect()
}

/// Everything the first pass takes from a stock.
pub fn scan(stock: u32, symbol: &str, p: &Path, market: &Calendar) -> Scan {
    let mut out = Scan::default();
    let bars = p.bars;
    let Some(began) = market.days.first().copied() else { return out };
    let high = highs(bars);
    let up = |i: usize| i >= YEAR && high[i] && bars[i].close >= 2.0 * bars[i - YEAR].close;
    let seen: Vec<Bar> = bars.iter().map(|b| Bar { day: b.day, open: b.open, high: b.high, low: b.low, close: b.close, volume: b.volume }).collect();
    let lists: [Vec<(usize, Option<f64>)>; 4] = [
        uptrends::starts(bars).into_iter().map(|i| (i, None)).collect(),
        pullbacks(p, &high).into_iter().map(|i| (i, None)).collect(),
        (0..bars.len()).filter(|&i| up(i)).map(|i| (i, None)).collect(),
        breakouts(p, &seen),
    ];
    // A day the market has no session of is none to act on.
    let session = |i: usize| (bars[i].day >= began && market.days[p.at[i]] == bars[i].day).then_some(p.at[i]);
    for (entry, list) in lists.into_iter().enumerate() {
        // "The first in 63 sessions" is of the shape, liquid or not; the others' gap is of what counted. The last
        // entry's waits for [`settle`]: a VCP's rating is not known yet.
        let mut last: Option<usize> = None;
        for (i, needs) in list {
            let fresh = entry == 3 || last.is_none_or(|l| i - l > GAPS[entry]);
            if entry == 2 {
                last = Some(i);
            }
            if session(i).is_none() || !fresh || !liquid(p, i) {
                continue;
            }
            last = Some(i);
            out.signals.push(Signal { stock, entry: entry as u8, bar: i as u32, day: bars[i].day, needs: needs.map(|s| (p.at[i - 1], s)) });
        }
    }
    for i in YEAR..bars.len() {
        let Some(at) = session(i) else { continue };
        if screens::liquid(&seen[i - 19..=i])
            && let Some(s) = screens::rs_score(&seen[i - YEAR..=i])
        {
            out.scores.push((at as u32, s as f32));
        }
        if liquid(p, i) {
            out.liquid = true;
            // Far more than a session keeps, far fewer than there are.
            let d = draw(symbol, at);
            if d < u64::MAX / 8 {
                out.draws.push((at as u32, i as u32, d));
            }
        }
    }
    out
}

/// The signals that stand once every stock's RS score is known, and the random stocks of each session.
pub fn settle(scans: Vec<Scan>, market: &Calendar) -> Vec<Signal> {
    let mut by: Vec<Vec<f64>> = vec![Vec::new(); market.days.len()];
    for (at, s) in scans.iter().flat_map(|s| &s.scores) {
        by[*at as usize].push(*s as f64);
    }
    by.iter_mut().for_each(|v| v.sort_by(f64::total_cmp));
    let mut picks: Vec<Vec<(u64, u32, u32)>> = vec![Vec::new(); market.days.len()];
    let mut out: Vec<Signal> = Vec::new();
    for (stock, s) in scans.into_iter().enumerate() {
        for (at, bar, d) in s.draws {
            picks[at as usize].push((d, stock as u32, bar));
        }
        let mut last: Option<u32> = None;
        for x in s.signals {
            if x.entry == 3 {
                let rated = x.needs.is_none_or(|(at, score)| screens::rate(&by[at], score as f32 as f64) >= 70);
                if !rated || last.is_some_and(|l| (x.bar - l) as usize <= GAPS[3]) {
                    continue;
                }
                last = Some(x.bar);
            }
            out.push(x);
        }
    }
    for (at, mut list) in picks.into_iter().enumerate() {
        list.sort_unstable();
        out.extend(list.into_iter().take(PICKS).map(|(_, stock, bar)| Signal { stock, entry: CONTROL as u8, bar, day: market.days[at], needs: None }));
    }
    out.sort_by_key(|s| (s.stock, s.bar, s.entry));
    out
}
