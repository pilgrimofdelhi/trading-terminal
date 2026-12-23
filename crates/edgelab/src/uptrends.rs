//! How long uptrends last: the owner's claim that "when a stock starts a new
//! uptrend, it generally runs for 1–2 years with pullbacks in between", put to
//! every stock (Holdings → Analytics → Exit test).
//!
//! **A start** uses only what is known at that close: the highest close of 252
//! sessions, the 50-day average over the 200-day, the 200-day higher than 20
//! sessions before, no such day in the 126 sessions before, and a stock liquid
//! enough as in [`crate::rsi_weeks`]. So 378 sessions of prices come first. It
//! is bought at the next open that can be: the start price of everything here.
//!
//! **Its end**, in two readings: a close with the 50-day average under the
//! 200-day; or a close 30% or more under the highest close since the start. One
//! that has not ended is unfinished: it counts in how many still run for as long
//! as it is known, and as neither ended nor lasting after that (Kaplan and
//! Meier's curve). A stock with no close for days ends with its last.
//!
//! **Gains** are of the trends begun 504 sessions or more before the latest day,
//! picked by when they began and not by how they went; one still running among
//! them is taken at the latest close. The rows by year take every trend, so far.
//!
//! **Pullbacks** are falls of 5% or more from a highest close to the lowest one
//! before a new high. The fall a trend ended in has no new high and is told by
//! itself. Months are 21 sessions.
//!
//! **Judged**, one family with Holm's correction ([`crate::building::judge`]):
//! whether more or fewer than half still ran after 12 months, in each reading;
//! and for each group by the rise of the year before, whether the 12 months after
//! and the deepest fall in them differ from the group that had risen least.

use std::collections::BTreeMap;

use serde::Serialize;
use tradoor_engine::charges::ChargesModel;

use crate::building::{self, Built, Case, Judged, buyable, judge, verdicts};
use crate::data::{Day, DayBar, day_str};
use crate::exits::{SLIPPAGE_PCT, median, tradable};
use crate::rsi_weeks::{FRESH, Market, liquid};

const YEAR: usize = 252;
const QUIET: usize = 126;
/// The 200-day average is rising when over its own of this many sessions before.
const RISING: usize = 20;
/// Sessions still running after which are shown: 3, 6, 12, 18 and 24 months.
pub const SPANS: [usize; 5] = [63, 126, 252, 378, 504];
const OLD: usize = 504;
/// The second reading's end, percent under the highest close.
const FALL: f64 = 30.0;
const PULLBACK: f64 = 5.0;
pub const STOPS: [f64; 4] = [8.0, 10.0, 15.0, 20.0];
/// The groups by the rise of the 252 sessions before, percent: under each, and the rest.
pub const RISES: [f64; 3] = [50.0, 100.0, 200.0];
const READINGS: [&str; 2] = ["cross", "fall30"];

/// A trend under one reading.
#[derive(Clone, Debug, PartialEq)]
struct Trend {
    /// Sessions from the start's close to the one it ended on, or to the latest.
    len: usize,
    ended: bool,
    /// From the start price, percent: at the next open after the end (or the latest close), and at the highest close.
    gain: f64,
    peak: f64,
    /// Depth in percent, and sessions from the high to the new one.
    pulls: Vec<(f64, usize)>,
    /// How far under its high it ended.
    last: Option<f64>,
    /// By [`stops`]: the result of each stop that sold inside its first 12 months, and before it had ended.
    stops: [Option<f64>; 8],
}

impl Trend {
    fn long(&self) -> bool {
        self.len > YEAR || (self.len == YEAR && !self.ended)
    }
    fn failed(&self) -> bool {
        self.ended && self.len <= YEAR
    }
}

/// The 12 months after a start, whatever became of the trend: percent.
#[derive(Clone, Copy, Debug, PartialEq)]
struct After {
    ret: f64,
    over: f64,
    /// The deepest fall from a highest close, and the lowest close under the start price (0 if never under).
    fall: f64,
    under: f64,
}

#[derive(Clone, Debug)]
struct Start {
    day: Day,
    rise: f64,
    old: bool,
    /// Begun while the one before still ran by the first reading.
    inside: bool,
    trends: [Trend; 2],
    after: Option<After>,
    case: Case,
}

/// One stock's part in the study.
#[derive(Clone, Debug, Default)]
pub struct Part {
    known: bool,
    starts: Vec<Start>,
}

/// The averages of a stock's closes, by day.
struct Lines {
    sum: Vec<f64>,
}

impl Lines {
    fn new(bars: &[DayBar]) -> Self {
        let mut sum = vec![0.0];
        bars.iter().for_each(|b| sum.push(sum[sum.len() - 1] + b.close));
        Self { sum }
    }
    fn at(&self, i: usize, n: usize) -> Option<f64> {
        (i + 1 >= n).then(|| (self.sum[i + 1] - self.sum[i + 1 - n]) / n as f64)
    }
}

/// The days a start is seen on the close of (by its shape alone, not how liquid it is).
pub fn starts(bars: &[DayBar]) -> Vec<usize> {
    let lines = Lines::new(bars);
    // The day of the highest close of the last 252 sessions: the front of a falling queue.
    let mut top: std::collections::VecDeque<usize> = Default::default();
    let mut last: Option<usize> = None;
    let mut out = Vec::new();
    for (i, b) in bars.iter().enumerate() {
        while top.back().is_some_and(|&j| bars[j].close <= b.close) {
            top.pop_back();
        }
        top.push_back(i);
        while top.front().is_some_and(|&j| j + YEAR <= i) {
            top.pop_front();
        }
        if i + 1 < YEAR || top.front() != Some(&i) {
            continue;
        }
        let (Some(fast), Some(slow), Some(was)) = (lines.at(i, 50), lines.at(i, 200), lines.at(i - RISING, 200)) else { continue };
        if !(fast > slow && slow > was) {
            continue;
        }
        if i + 1 >= YEAR + QUIET && last.is_none_or(|l| i - l > QUIET) {
            out.push(i);
        }
        last = Some(i);
    }
    out
}

/// The eight stops, in the order kept: under the start price, then trailing the highest close.
fn stops() -> impl Iterator<Item = (bool, f64)> {
    [false, true].into_iter().flat_map(|trail| STOPS.map(|p| (trail, p)))
}

/// The trend begun on the close of `i` and bought at `price` on bar `buy`. `gone`: the stock has stopped trading.
fn trend(bars: &[DayBar], lines: &Lines, i: usize, buy: usize, price: f64, cross: bool, gone: bool) -> Trend {
    let pct = |v: f64| (v / price - 1.0) * 100.0;
    let sold = |at: usize| (at + 1..bars.len()).find(|&j| tradable(&bars[j], bars[j - 1].close)).map(|j| pct(bars[j].open * (1.0 - SLIPPAGE_PCT / 100.0)));
    let (mut high, mut high_at, mut low) = (bars[i].close, i, bars[i].close);
    let mut pulls = Vec::new();
    let mut fired = [None; 8];
    let mut end = None;
    // The stop trails the price paid until there is a higher close.
    let mut trailed = price;
    for (j, b) in bars.iter().enumerate().skip(i + 1) {
        if b.close > high {
            let depth = (1.0 - low / high) * 100.0;
            if depth >= PULLBACK - 1e-9 {
                pulls.push((depth, j - high_at));
            }
            (high, high_at, low) = (b.close, j, b.close);
        }
        low = low.min(b.close);
        let over = if cross { lines.at(j, 50) < lines.at(j, 200) } else { b.close <= high * (1.0 - FALL / 100.0) + 1e-9 };
        if over {
            end = Some(j);
            break;
        }
        if j >= buy && j - i <= YEAR {
            trailed = trailed.max(b.close);
            for (at, (trail, p)) in fired.iter_mut().zip(stops()) {
                if at.is_none() && b.close <= if trail { trailed } else { price } * (1.0 - p / 100.0) + 1e-9 {
                    *at = Some(j);
                }
            }
        }
    }
    let last = bars.len() - 1;
    let latest = pct(bars[last].close);
    Trend {
        len: end.unwrap_or(last) - i,
        ended: end.is_some() || gone,
        gain: end.and_then(sold).unwrap_or(latest),
        peak: pct(high).max(0.0),
        pulls,
        last: (end.is_some() || gone).then(|| (1.0 - bars[end.unwrap_or(last)].close / high) * 100.0),
        stops: fired.map(|f| f.map(|j| sold(j).unwrap_or(latest))),
    }
}

/// A stock read: its bars in, its part out.
pub fn read(bars: &[DayBar], market: &Market, model: &ChargesModel) -> Part {
    let mut out = Part { known: bars.len() >= YEAR + QUIET, starts: Vec::new() };
    let (Some(began), Some(latest)) = (market.first(), market.latest()) else { return out };
    let lines = Lines::new(bars);
    let gone = bars.last().is_some_and(|b| latest - b.day > FRESH);
    let mut before: Option<(usize, usize)> = None;
    // From the market's first day on: before it there is no session to count from, nor NIFTY to set against.
    for i in starts(bars).into_iter().filter(|&i| bars[i].day >= began && liquid(bars, i)) {
        // The next open that can be bought: none in days, and there is nothing to follow.
        let Some(buy) = (i + 1..bars.len()).take_while(|&j| bars[j].day - bars[i].day <= FRESH).find(|&j| buyable(&bars[j], bars[j - 1].close) && bars[j].open > 0.0) else { continue };
        let price = bars[buy].open * (1.0 + SLIPPAGE_PCT / 100.0);
        let trends = [true, false].map(|cross| trend(bars, &lines, i, buy, price, cross, gone));
        let ends = building::HORIZONS.map(|n| market.after_sessions(bars[buy].day, n));
        let after = ends[1].map(|(end, nifty)| {
            let to = &bars[buy..bars.partition_point(|b| b.day <= end)];
            let (mut high, mut fall, mut low) = (price, 0.0f64, price);
            for b in to {
                high = high.max(b.close);
                fall = fall.max((1.0 - b.close / high) * 100.0);
                low = low.min(b.close);
            }
            let ret = (to[to.len() - 1].close / price - 1.0) * 100.0;
            After { ret, over: ret - nifty, fall, under: (1.0 - low / price) * 100.0 }
        });
        out.starts.push(Start {
            day: bars[i].day,
            rise: (bars[i].close / bars[i + 1 - YEAR].close - 1.0) * 100.0,
            old: market.after_sessions(bars[buy].day, OLD).is_some(),
            inside: before.is_some_and(|(at, len)| i <= at + len),
            after,
            case: building::case(bars, buy, price, ends.map(|e| e.map(|e| e.0)), model),
            trends: trends.clone(),
        });
        before = Some((i, trends[0].len));
    }
    out
}

// ------------------------------------------------------------------ the study

/// Trends' lengths and gains.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub n: usize,
    /// Of them, still running.
    pub running: usize,
    /// Percent still running after each of [`SPANS`]; none past what is known.
    pub alive: Vec<Option<f64>>,
    /// The middle length, sessions; none while over half still run.
    pub middle: Option<usize>,
    /// How many the gains are of; at the end and at the highest close: middle and average, percent; and percent of them that were up 50% and 100% at a close.
    pub old: usize,
    pub gain: Option<f64>,
    pub gain_avg: Option<f64>,
    pub peak: Option<f64>,
    pub peak_avg: Option<f64>,
    pub half: Option<f64>,
    pub double: Option<f64>,
}

/// The pullbacks inside one kind of trend.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pulls {
    pub trends: usize,
    /// Percent that had one; a trend's middle and average number, and the average for 252 sessions of it.
    pub any: Option<f64>,
    pub middle: Option<f64>,
    pub each: Option<f64>,
    pub a_year: Option<f64>,
    /// Depth, percent: middle, 75th and 90th percentile; sessions from the high to a new one, middle and 90th.
    pub depth: Option<[f64; 3]>,
    pub days: Option<[f64; 2]>,
    /// The deepest of each trend, middle; and the fall it ended in, middle.
    pub deepest: Option<f64>,
    pub last: Option<f64>,
}

/// A stop held against how the trends turned out.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stop {
    pub trail: bool,
    pub pct: f64,
    /// Percent of the trends of 12 months or more it sold in their first 12, and of the failed ones it sold before their end.
    pub sold: Option<f64>,
    pub cut: Option<f64>,
    /// The failed ones' average result with it, and without.
    pub with: Option<f64>,
    pub without: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Reading {
    pub id: &'static str,
    pub all: Row,
    pub long: Pulls,
    pub failed: Pulls,
    /// Not known yet to be either.
    pub open: usize,
    pub stops: Vec<Stop>,
    /// By [`RISES`].
    pub rises: Vec<Row>,
    pub years: Vec<(i64, Row)>,
    /// Percent of the starts of 12 months ago or more that ran past them, its 90% interval, and whether that is `most`, `fewer` than half, `unclear` or `few`.
    pub year: f64,
    pub ci90: Option<[f64; 2]>,
    pub verdict: &'static str,
}

/// The 12 months after the starts of a group, whatever became of the trend.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rise {
    pub n: usize,
    pub avg: Option<f64>,
    pub median: Option<f64>,
    pub over: Option<f64>,
    /// The deepest fall from a high: middle and 90th percentile; the lowest under the start price, middle.
    pub fall: Option<[f64; 2]>,
    pub under: Option<f64>,
    /// Over NIFTY and the deepest fall, less the least risen group's: points and verdicts (`up`, `down`, `luck`, `few`; empty for that group).
    pub gap: Option<f64>,
    pub verdict: &'static str,
    pub fall_gap: Option<f64>,
    pub fall_verdict: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Study {
    pub stocks: usize,
    /// With prices enough for a start to be known.
    pub known: usize,
    pub starts: usize,
    pub inside: usize,
    pub from: Option<String>,
    pub to: Option<String>,
    pub readings: Vec<Reading>,
    pub rises: Vec<Rise>,
    /// The ways to build a position, begun on every start.
    pub build: Built,
}

fn mean(xs: &[f64]) -> Option<f64> {
    (!xs.is_empty()).then(|| xs.iter().sum::<f64>() / xs.len() as f64)
}
fn mid(xs: &[f64]) -> Option<f64> {
    (!xs.is_empty()).then(|| median(xs.to_vec()))
}
/// The value a part `q` of them are at or under.
fn at(xs: &[f64], q: f64) -> Option<f64> {
    let mut xs = xs.to_vec();
    xs.sort_by(f64::total_cmp);
    xs.get(((xs.len() as f64 * q).ceil() as usize).saturating_sub(1)).copied()
}
fn share(n: usize, of: usize) -> Option<f64> {
    (of > 0).then(|| n as f64 / of as f64 * 100.0)
}

/// Kaplan and Meier: the part still running after each length something ended at. `(length, ended)`.
fn curve(of: &[(usize, bool)]) -> Vec<(usize, f64)> {
    let mut by: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
    for (len, ended) in of {
        let e = by.entry(*len).or_default();
        if *ended { e.0 += 1 } else { e.1 += 1 }
    }
    let (mut left, mut alive) = (of.len(), 1.0);
    let mut out = Vec::new();
    for (len, (ended, open)) in by {
        if ended > 0 {
            alive *= 1.0 - ended as f64 / left as f64;
            out.push((len, alive));
        }
        left -= ended + open;
    }
    out
}

fn row(of: &[(&Start, &Trend)], every: bool) -> Row {
    let lens: Vec<(usize, bool)> = of.iter().map(|(_, t)| (t.len, t.ended)).collect();
    let curve = curve(&lens);
    let most = lens.iter().map(|l| l.0).max().unwrap_or(0);
    let old: Vec<&Trend> = of.iter().filter(|(s, _)| every || s.old).map(|(_, t)| *t).collect();
    let of_old = |f: &dyn Fn(&Trend) -> f64| old.iter().map(|t| f(t)).collect::<Vec<f64>>();
    let (gain, peak) = (of_old(&|t| t.gain), of_old(&|t| t.peak));
    Row {
        n: of.len(),
        running: lens.iter().filter(|l| !l.1).count(),
        alive: SPANS.iter().map(|&s| (most >= s || (!lens.is_empty() && lens.iter().all(|l| l.1))).then(|| curve.iter().take_while(|c| c.0 <= s).last().map_or(1.0, |c| c.1) * 100.0)).collect(),
        middle: curve.iter().find(|c| c.1 <= 0.5 + 1e-12).map(|c| c.0),
        old: old.len(),
        gain: mid(&gain),
        gain_avg: mean(&gain),
        peak: mid(&peak),
        peak_avg: mean(&peak),
        half: share(peak.iter().filter(|p| **p >= 50.0).count(), peak.len()),
        double: share(peak.iter().filter(|p| **p >= 100.0).count(), peak.len()),
    }
}

fn pulls(of: &[&Trend]) -> Pulls {
    let count: Vec<f64> = of.iter().map(|t| t.pulls.len() as f64).collect();
    let depth: Vec<f64> = of.iter().flat_map(|t| t.pulls.iter().map(|p| p.0)).collect();
    let days: Vec<f64> = of.iter().flat_map(|t| t.pulls.iter().map(|p| p.1 as f64)).collect();
    let sessions: usize = of.iter().map(|t| t.len).sum();
    Pulls {
        trends: of.len(),
        any: share(count.iter().filter(|c| **c > 0.0).count(), of.len()),
        middle: mid(&count),
        each: mean(&count),
        a_year: (sessions > 0).then(|| depth.len() as f64 / sessions as f64 * YEAR as f64),
        depth: mid(&depth).zip(at(&depth, 0.75)).zip(at(&depth, 0.9)).map(|((a, b), c)| [a, b, c]),
        days: mid(&days).zip(at(&days, 0.9)).map(|(a, b)| [a, b]),
        deepest: mid(&of.iter().map(|t| t.pulls.iter().map(|p| p.0).fold(0.0, f64::max)).collect::<Vec<_>>()),
        last: mid(&of.iter().filter_map(|t| t.last).collect::<Vec<_>>()),
    }
}

fn group(rise: f64) -> usize {
    RISES.iter().take_while(|r| rise >= **r).count()
}

/// Every stock's part put together.
pub fn study(parts: Vec<Part>) -> Study {
    let (stocks, known) = (parts.len(), parts.iter().filter(|p| p.known).count());
    let mut all: Vec<Start> = parts.into_iter().flat_map(|p| p.starts).collect();
    all.sort_by_key(|s| s.day);
    let year_of = |s: &Start| tradoor_core::time::civil_from_days(s.day).0;
    let mut readings: Vec<Reading> = Vec::new();
    let mut judged: Vec<Judged> = Vec::new();
    for (r, id) in READINGS.iter().enumerate() {
        let of = |keep: &dyn Fn(&Start) -> bool| all.iter().filter(|s| keep(s)).map(|s| (s, &s.trends[r])).collect::<Vec<_>>();
        let whole = of(&|_| true);
        let long: Vec<&Trend> = whole.iter().map(|w| w.1).filter(|t| t.long()).collect();
        let failed: Vec<&Trend> = whole.iter().map(|w| w.1).filter(|t| t.failed()).collect();
        let without = mean(&failed.iter().map(|t| t.gain).collect::<Vec<_>>());
        let mut years: BTreeMap<i64, Vec<(&Start, &Trend)>> = BTreeMap::new();
        whole.iter().for_each(|w| years.entry(year_of(w.0)).or_default().push(*w));
        // Those whose 12 months are over: known for each, so nothing is left unfinished.
        let mut year = judge(&all.iter().filter(|s| s.after.is_some()).map(|s| (s.day, if s.trends[r].long() { 50.0 } else { -50.0 }, false)).collect::<Vec<_>>(), 12);
        // One trend is worth 50 either way: leaving out three is no test of a share.
        year.steady = year.halves.iter().all(|h| h.is_some_and(|h| h * year.gap > 0.0));
        readings.push(Reading {
            id,
            all: row(&whole, false),
            long: pulls(&long),
            failed: pulls(&failed),
            open: whole.len() - long.len() - failed.len(),
            stops: stops()
                .enumerate()
                .map(|(k, (trail, pct))| Stop {
                    trail,
                    pct,
                    sold: share(long.iter().filter(|t| t.stops[k].is_some()).count(), long.len()),
                    cut: share(failed.iter().filter(|t| t.stops[k].is_some()).count(), failed.len()),
                    with: mean(&failed.iter().map(|t| t.stops[k].unwrap_or(t.gain)).collect::<Vec<_>>()),
                    without,
                })
                .collect(),
            rises: (0..=RISES.len()).map(|g| row(&of(&|s| group(s.rise) == g), false)).collect(),
            years: years.into_iter().map(|(y, list)| (y, row(&list, true))).collect(),
            year: year.gap + 50.0,
            ci90: year.ci90.map(|c| c.map(|v| v + 50.0)),
            verdict: "few",
        });
        judged.push(year);
    }
    let after = |g: usize| all.iter().filter(move |s| group(s.rise) == g).filter_map(|s| Some((s.day, s.after?))).collect::<Vec<_>>();
    let least = after(0);
    let mut rises = Vec::new();
    for g in 0..=RISES.len() {
        let of = after(g);
        let each = |f: &dyn Fn(&After) -> f64| of.iter().map(|a| f(&a.1)).collect::<Vec<f64>>();
        let (ret, fall) = (each(&|a| a.ret), each(&|a| a.fall));
        let mut rise = Rise { n: of.len(), avg: mean(&ret), median: mid(&ret), over: mean(&each(&|a| a.over)), fall: mid(&fall).zip(at(&fall, 0.9)).map(|(a, b)| [a, b]), under: mid(&each(&|a| a.under)), ..Rise::default() };
        if g > 0 {
            let against = |f: &dyn Fn(&After) -> f64| judge(&of.iter().map(|a| (a.0, f(&a.1), false)).chain(least.iter().map(|a| (a.0, f(&a.1), true))).collect::<Vec<_>>(), 12);
            let (over, deep) = (against(&|a| a.over), against(&|a| a.fall));
            if !of.is_empty() && !least.is_empty() {
                (rise.gap, rise.fall_gap) = (Some(over.gap), Some(deep.gap));
            }
            judged.extend([over, deep]);
        }
        rises.push(rise);
    }
    let said = verdicts(&judged.iter().collect::<Vec<_>>());
    for (r, v) in readings.iter_mut().zip(&said) {
        r.verdict = match *v {
            "up" => "most",
            "down" => "fewer",
            "luck" => "unclear",
            v => v,
        };
    }
    for (g, rise) in rises.iter_mut().enumerate().skip(1) {
        let k = READINGS.len() + (g - 1) * 2;
        (rise.verdict, rise.fall_verdict) = (said[k], said[k + 1]);
    }
    let cases: Vec<Case> = all.iter().map(|s| s.case.clone()).collect();
    Study {
        stocks,
        known,
        starts: all.len(),
        inside: all.iter().filter(|s| s.inside).count(),
        from: all.first().map(|s| day_str(s.day)),
        to: all.last().map(|s| day_str(s.day)),
        readings,
        rises,
        build: building::report(&cases),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bars(closes: &[f64]) -> Vec<DayBar> {
        let mut last = closes[0];
        closes
            .iter()
            .enumerate()
            .map(|(i, &c)| {
                let o = std::mem::replace(&mut last, c);
                DayBar { day: 1000 + i as i64, open: o, high: o.max(c) * 1.001, low: o.min(c) * 0.999, close: c, volume: 1e7 }
            })
            .collect()
    }

    /// 400 sessions falling slowly from 200 to 100, then rising 1 a day: the averages cross, and only then is a high of 252 sessions a start.
    fn turn(up: usize) -> Vec<f64> {
        (0..400).map(|i| 200.0 - i as f64 * 0.25).chain((1..=up).map(|i| 100.0 + i as f64)).collect()
    }

    #[test]
    fn a_start_is_the_first_high_with_the_averages_in_line() {
        let closes = turn(300);
        let b = bars(&closes);
        let s = starts(&b);
        assert_eq!(s.len(), 1);
        let i = s[0];
        let avg = |i: usize, n: usize| closes[i + 1 - n..=i].iter().sum::<f64>() / n as f64;
        let ok = |i: usize| closes[i + 1 - 252..=i].iter().all(|c| *c <= closes[i]) && avg(i, 50) > avg(i, 200) && avg(i, 200) > avg(i - 20, 200);
        assert!(ok(i) && (251..i).all(|j| !ok(j)), "the first by hand");
        // Known on the day: nothing after it changes it.
        assert_eq!(starts(&b[..=i]), [i]);
        assert!(starts(&b[..i]).is_empty());
        // A pause of 126 sessions without a high is no new start; of 127 it is.
        let pause = |n: usize| {
            let mut c = turn(200);
            let top = *c.last().unwrap();
            c.extend(vec![top - 1.0; n]);
            c.push(top + 1.0);
            starts(&bars(&c)).len()
        };
        assert_eq!([pause(125), pause(126)], [1, 2]);
        // Too little before it to know there was none.
        assert!(starts(&bars(&(0..377).map(|i| 100.0 + i as f64).collect::<Vec<_>>())).is_empty());
    }

    fn told(closes: &[f64], cross: bool) -> Trend {
        let b = bars(closes);
        trend(&b, &Lines::new(&b), 0, 1, closes[0], cross, false)
    }

    #[test]
    fn a_trend_s_end_pullbacks_and_stops_by_hand() {
        // Up to 110, down to 99 (10%), a new high in 4 sessions; 120; a fall of 4% is none; 130; then 30% off it: 91.
        let c = [100.0, 110.0, 104.0, 99.0, 106.0, 120.0, 115.2, 130.0, 100.0, 91.0, 90.0];
        let t = told(&c, false);
        assert_eq!((t.len, t.ended), (9, true));
        assert_eq!(t.pulls.iter().map(|p| ((p.0 * 100.0).round() / 100.0, p.1)).collect::<Vec<_>>(), [(10.0, 4)]);
        assert!((t.peak - 30.0).abs() < 1e-9 && (t.last.unwrap() - 30.0).abs() < 1e-9);
        // Sold at the open after the end, which is that close.
        assert!((t.gain - (91.0 * 0.999 - 100.0)).abs() < 1e-9, "{}", t.gain);
        // Trailing 8% and 10% sold on the 99 (at the next open, 99); 15% and 20% on the 100 after 130; none under the start price.
        let r = |v: f64| Some(v * 0.999 - 100.0);
        let near = |a: Option<f64>, b: Option<f64>| assert!(a.zip(b).map_or(a == b, |(a, b)| (a - b).abs() < 1e-9), "{a:?} {b:?}");
        for (k, want) in [None, None, None, None, r(99.0), r(99.0), r(100.0), r(100.0)].into_iter().enumerate() {
            near(t.stops[k], want);
        }
        // Not over yet: unfinished, and the fall it is in told as nothing.
        let t = told(&c[..9], false);
        assert_eq!((t.len, t.ended, t.last), (8, false, None));
        assert!((t.gain - 0.0).abs() < 1e-9);
        assert!(!t.long() && !t.failed());
    }

    #[test]
    fn the_averages_crossing_back_ends_the_other_reading() {
        let mut c = turn(250);
        let top = *c.last().unwrap();
        c.extend((1..=200).map(|i| top - i as f64));
        let b = bars(&c);
        let i = starts(&b)[0];
        let t = trend(&b, &Lines::new(&b), i, i + 1, b[i + 1].open, true, false);
        let avg = |i: usize, n: usize| c[i + 1 - n..=i].iter().sum::<f64>() / n as f64;
        let end = (i..c.len()).find(|&j| avg(j, 50) < avg(j, 200)).unwrap();
        assert_eq!((t.len, t.ended), (end - i, true));
    }

    #[test]
    fn the_unfinished_are_neither_dropped_nor_ended() {
        // Ended after 1, 3 and 4; two unfinished, at 2 and 5. By hand: 4/5, then 4/5 × 2/3, then × 1/2.
        let c = curve(&[(1, true), (2, false), (3, true), (4, true), (5, false)]);
        let want = [(1, 0.8), (3, 0.8 * 2.0 / 3.0), (4, 0.8 / 3.0)];
        assert!(c.len() == 3 && c.iter().zip(want).all(|(a, b)| a.0 == b.0 && (a.1 - b.1).abs() < 1e-12), "{c:?}");
        assert_eq!([at(&[4.0, 1.0, 3.0, 2.0], 0.75), at(&[], 0.5)], [Some(3.0), None]);
        assert_eq!([49.9, 50.0, 199.0, 200.0].map(group), [0, 1, 2, 3]);
    }

    /// 240 made-up stocks over 12 years: each falls, turns up at a time of its own and rises for about `run` sessions, over and again.
    fn market(run: usize) -> Study {
        let mut seed = 5u64;
        let mut chance = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as f64 / (1u64 << 31) as f64 - 0.5
        };
        let index = Market::new(bars(&vec![1000.0; 3000]));
        let free = ChargesModel::default();
        let parts = (0..240)
            .map(|_| {
                let mut px = 500.0;
                let mut rest = (chance() * 600.0 + 500.0) as usize;
                let mut up = false;
                let closes: Vec<f64> = (0..3000)
                    .map(|_| {
                        rest -= 1;
                        px *= 1.0 + if up { 0.004 } else { -0.0025 } + chance() * 0.02;
                        px = px.max(60.0);
                        if rest == 0 {
                            up = !up;
                            rest = if up { (run as f64 * (1.0 + chance())) as usize } else { 400 };
                        }
                        px
                    })
                    .collect();
                read(&bars(&closes), &index, &free)
            })
            .collect();
        study(parts)
    }

    #[test]
    fn a_market_of_long_trends_and_one_of_short_ones_are_told_apart() {
        let long = market(440);
        assert!(long.starts > 200, "{}", long.starts);
        assert_eq!(long.readings.iter().map(|r| r.verdict).collect::<Vec<_>>(), ["most", "most"], "{:?}", long.readings.iter().map(|r| (r.year, r.ci90)).collect::<Vec<_>>());
        let short = market(160);
        assert!(short.starts > 200, "{}", short.starts);
        assert_eq!(short.readings.iter().map(|r| r.verdict).collect::<Vec<_>>(), ["fewer", "fewer"], "{:?}", short.readings.iter().map(|r| (r.year, r.ci90)).collect::<Vec<_>>());
        let (l, s) = (&long.readings[0], &short.readings[0]);
        assert!(l.all.middle > s.all.middle.map(|m| m * 2) && l.all.double > s.all.double);
        // Each trend is of one kind, and each row of one group and year.
        for r in &long.readings {
            assert_eq!(r.long.trends + r.failed.trends + r.open, long.starts);
            assert_eq!(r.rises.iter().map(|x| x.n).sum::<usize>(), long.starts);
            assert_eq!(r.years.iter().map(|x| x.1.n).sum::<usize>(), long.starts);
            // A wider stop sells no more of either kind.
            for k in [0, 1, 2, 4, 5, 6] {
                assert!(r.stops[k].sold >= r.stops[k + 1].sold && r.stops[k].cut >= r.stops[k + 1].cut);
            }
        }
        assert_eq!(long.build.cases, long.starts);
        assert_eq!(study(vec![Part::default()]).readings[0].verdict, "few");
    }

    /// A stock's own history may begin years before NIFTY's, or stop, or be next to nothing.
    #[test]
    fn a_history_older_than_the_market_s_counts_from_the_market_s_first_day() {
        let mut seed = 7u64;
        let mut walk = |n: usize| -> Vec<DayBar> {
            let mut p = 100.0;
            (0..n)
                .map(|i| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    p *= 1.0 + ((seed % 10_000) as f64 / 10_000.0 - 0.5) * 0.03 + if i / 260 % 2 == 0 { 0.003 } else { -0.0022 };
                    DayBar { day: 12_000 + (i / 5 * 7 + i % 5) as i64, open: p, high: p * 1.01, low: p * 0.99, close: p, volume: 1e8 }
                })
                .collect()
        };
        let index = walk(4000);
        let mut stocks: Vec<Vec<DayBar>> = (0..40).map(|_| walk(4000)).collect();
        stocks[0].clear();
        stocks[1].truncate(5);
        stocks[2].truncate(1500);
        let parts = |index: &[DayBar]| {
            let m = Market::new(index.to_vec());
            stocks.iter().map(|b| read(b, &m, &ChargesModel::default())).collect::<Vec<_>>()
        };
        let (whole, late) = (parts(&index), parts(&index[1200..]));
        let began = index[1200].day;
        let of = |parts: &[Part]| parts.iter().flat_map(|p| &p.starts).filter(|s| s.day >= began).map(|s| (s.day, s.old, s.after.as_ref().map(|a| a.over.to_bits()))).collect::<Vec<_>>();
        assert!(late.iter().flat_map(|p| &p.starts).all(|s| s.day >= began), "none from before the market's first day");
        assert!(!of(&late).is_empty() && whole.iter().map(|p| p.starts.len()).sum::<usize>() > of(&late).len());
        // The market's years before change nothing about what came after.
        assert_eq!(of(&whole), of(&late));
        study(late);
        assert!(parts(&[]).iter().all(|p| p.starts.is_empty()));
    }
}
