//! Where the cases are: a stock's weeks, its trends over the 30-week average,
//! the days in them the Screener's own rules hit, and the market's breadth and
//! ratings by day, all in one pass over the companies.

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};

use serde::{Deserialize, Serialize};
use tradoor_screens::{self as screens, Bar, Ctx, Rule};

use super::super::entries;
use super::super::mine::YEAR;
use super::super::trade::{Calendar, Path};
use crate::data::{Day, DayBar};

/// Weeks of the average a trend is told by.
pub const WEEKS: usize = 30;
/// The rules a setup is one of, a bit each.
pub const KINDS: [&str; 3] = ["trend-template", "flat-base", "vcp"];
const FLAT: u8 = 1 << 1;
/// The least rating the Trend template and the VCP ask for.
const RATED: u8 = 70;
/// The most a setup's close is under its 52-week high, a part.
const UNDER: f64 = 0.30;
/// Sessions of a quarter: what a sector's strength is over.
const QUARTER: usize = 63;

/// Monday to Sunday, numbered from the first Monday of 1970.
pub fn week_of(day: Day) -> i64 {
    (day + 3).div_euclid(7)
}

/// A stock's week.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Week {
    pub id: i64,
    /// Its first and last bar.
    pub first: usize,
    pub last: usize,
    /// The market's last session of that week: from its close on the week is known.
    pub known: usize,
    pub close: f64,
}

/// The weeks that are over, by the market's own sessions `days`: the last counts from its Friday on.
pub fn weeks(bars: &[DayBar], days: &[Day]) -> Vec<Week> {
    let Some(&end) = days.last() else { return Vec::new() };
    let going_on = ((end + 3).rem_euclid(7) < 4).then(|| week_of(end));
    let mut out: Vec<Week> = Vec::new();
    for (i, b) in bars.iter().enumerate() {
        let id = week_of(b.day);
        if Some(id) == going_on || b.day > end {
            break;
        }
        match out.last_mut().filter(|w| w.id == id) {
            Some(w) => (w.last, w.close) = (i, b.close),
            None => out.push(Week { id, first: i, last: i, known: days.partition_point(|d| *d < (id + 1) * 7 - 3).saturating_sub(1), close: b.close }),
        }
    }
    out
}

/// The average close of the 30 weeks ending with each.
pub fn averages(weeks: &[Week]) -> Vec<Option<f64>> {
    (0..weeks.len()).map(|k| (k + 1 >= WEEKS).then(|| weeks[k + 1 - WEEKS..=k].iter().map(|w| w.close).sum::<f64>() / WEEKS as f64)).collect()
}

/// A rise over the 30-week average, by week: the first close over it after one under it, and the first under it since.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trend {
    pub start: usize,
    pub end: Option<usize>,
}

pub fn trends(weeks: &[Week], average: &[Option<f64>]) -> Vec<Trend> {
    let mut out: Vec<Trend> = Vec::new();
    let (mut under, mut on) = (false, false);
    for (k, (w, a)) in weeks.iter().zip(average).enumerate() {
        let Some(a) = *a else { continue };
        if w.close > a {
            if under && !on {
                out.push(Trend { start: k, end: None });
                on = true;
            }
            under = false;
        } else if w.close < a {
            if on {
                out.last_mut().expect("one is on").end = Some(k);
                on = false;
            }
            under = true;
        }
    }
    out
}

pub fn seen_of(bars: &[DayBar]) -> Vec<Bar> {
    bars.iter().map(|b| Bar { day: b.day, open: b.open, high: b.high, low: b.low, close: b.close, volume: b.volume }).collect()
}

pub fn rule(id: &str) -> Rule {
    screens::RULES.iter().find(|r| r.0 == id).map(|r| r.4).expect("a screen of that name")
}

/// The Screener's window of a stock at bar `i`. The rating is asked for apart: here it only opens the rules that want one.
pub fn ctx(seen: &[Bar], i: usize) -> Ctx<'_> {
    Ctx { s: &seen[(i + 1).saturating_sub(screens::KEPT)..=i], rs: Some(99), bench: None, delivery: &[], fin: None }
}

/// The highest of the last `n` values up to each, that one with them.
pub fn highest_of(of: impl Iterator<Item = f64>, n: usize) -> Vec<f64> {
    let mut held: std::collections::VecDeque<(usize, f64)> = Default::default();
    of.enumerate()
        .map(|(i, v)| {
            while held.back().is_some_and(|b| b.1 <= v) {
                held.pop_back();
            }
            held.push_back((i, v));
            while held[0].0 + n <= i {
                held.pop_front();
            }
            held[0].1
        })
        .collect()
}

/// Whether a close is at most 30% under its high; just 30% is.
pub fn near(close: f64, high: f64) -> bool {
    close >= high * (1.0 - UNDER) - high * 1e-9
}

/// A day in a trend one of the rules hit, but for the rating the Trend template and the VCP ask for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub bar: usize,
    pub at: usize,
    score: Option<f32>,
    pub bits: u8,
    near: bool,
    liquid: bool,
}

/// What a stock gives the first pass.
#[derive(Default)]
pub struct Scan {
    /// Its relative strength by session, where it is liquid as the Screener has it.
    scores: Vec<(u32, f32)>,
    /// Its trends, those over before a year of prices left out, each with the days a rule hit.
    pub trends: Vec<(Trend, Vec<Hit>)>,
}

const COUNTS: usize = 10;
/// The market by session while it is counted, by every thread at once: whole numbers, so that their order does not show.
pub struct Tally {
    counts: Vec<[AtomicU32; COUNTS]>,
    /// By sector or industry: three months' change by session, millionths, and of how many.
    groups: HashMap<String, Vec<(AtomicI64, AtomicU32)>>,
}

impl Tally {
    pub fn new(sessions: usize, groups: impl Iterator<Item = String>) -> Self {
        Self { counts: (0..sessions).map(|_| Default::default()).collect(), groups: groups.map(|g| (g, (0..sessions).map(|_| Default::default()).collect())).collect() }
    }
}

pub fn scan(p: &Path, market: &Calendar, groups: &[Option<String>; 2], tally: &Tally) -> Scan {
    let bars = p.bars;
    let seen = seen_of(bars);
    let mut out = Scan::default();
    let high = highest_of(bars.iter().map(|b| b.high), YEAR);
    // Of the 251 days before a day, as the breadth has a new high.
    let (highs, lows) = (highest_of(bars.iter().map(|b| b.high), YEAR - 1), highest_of(bars.iter().map(|b| -b.low), YEAR - 1));
    let groups: Vec<_> = groups.iter().flatten().filter_map(|g| tally.groups.get(g)).collect();
    let on = |i: usize| market.days.get(p.at[i]) == Some(&bars[i].day);
    for i in (0..bars.len()).filter(|&i| on(i)) {
        let (at, c) = (p.at[i], bars[i].close);
        if i >= QUARTER {
            let change = ((c / bars[i - QUARTER].close - 1.0) * 1e6).clamp(-1e12, 1e12) as i64;
            for g in &groups {
                g[at].0.fetch_add(change, Ordering::Relaxed);
                g[at].1.fetch_add(1, Ordering::Relaxed);
            }
        }
        if i == 0 || !screens::liquid(&seen[(i + 1).saturating_sub(20)..=i]) {
            continue;
        }
        // As the server counts the Breadth panel's (bins/server screens.rs `Tracker`, held to it by a test there).
        let before = bars[i - 1].close;
        let add = |k: usize, yes: bool| {
            if yes {
                tally.counts[at][k].fetch_add(1, Ordering::Relaxed);
            }
        };
        add(0, c >= before * 1.04);
        add(1, c <= before * 0.96);
        for (k, n) in [20, 50, 200].into_iter().enumerate() {
            if let Some(a) = p.average(i, n) {
                add(2 + 2 * k, true);
                // On the line is not over it, whatever the sums leave behind.
                add(3 + 2 * k, c > a * (1.0 + 1e-11));
            }
        }
        if i >= YEAR {
            add(8, bars[i].high > highs[i - 1]);
            add(9, -bars[i].low > lows[i - 1]);
            out.scores.extend(screens::rs_score(&seen[i - YEAR..=i]).map(|s| (at as u32, s as f32)));
        }
    }
    let weeks = weeks(bars, &market.days);
    let rules = KINDS.map(rule);
    for t in trends(&weeks, &averages(&weeks)) {
        if t.end.is_some_and(|e| weeks[e].known < YEAR) {
            continue;
        }
        // From the close that began it to the last before the one that ended it.
        let until = t.end.map_or(bars.len(), |e| weeks[e].last);
        let mut hits = Vec::new();
        for i in weeks[t.start].last..until {
            // What every one of the rules asks for, from the sums at hand.
            let up = |a: f64, b: f64| a > b * 0.999_999;
            let shaped = p.average(i, 200).zip(p.average(i, 50)).is_some_and(|(long, short)| up(bars[i].close, long) && up(short, long));
            if p.at[i] < weeks[t.start].known.max(YEAR) || !on(i) || !shaped {
                continue;
            }
            let c = ctx(&seen, i);
            let bits = rules.iter().enumerate().map(|(k, r)| (r(&c).is_some() as u8) << k).sum::<u8>();
            if bits > 0 {
                let score = (i >= YEAR).then(|| screens::rs_score(&seen[i - YEAR..=i])).flatten().map(|s| s as f32);
                let hit = Hit { bar: i, at: p.at[i], score, bits, near: near(bars[i].close, high[i]), liquid: entries::liquid(p, i) };
                hits.push(hit);
                // A flat base asks for no rating: nothing after it can be the first.
                if hit.near && hit.liquid && bits & FLAT > 0 {
                    break;
                }
            }
        }
        out.trends.push((t, hits));
    }
    out
}

/// The ratings there are over the first, 2 to 99.
const STEPS: usize = 98;

/// By session, the strength each rating is over: what `screens::rate` says of a score among every liquid stock's, without
/// the stocks. The least of those a rating of 2 has below it, then 3, to 99.
#[derive(Default, Serialize, Deserialize)]
pub struct Ratings(Vec<Vec<f32>>);

impl Ratings {
    pub fn new(sessions: usize, scans: &[Scan]) -> Self {
        let mut of: Vec<Vec<f32>> = vec![Vec::new(); sessions];
        scans.iter().flat_map(|s| &s.scores).for_each(|(at, s)| of[*at as usize].push(*s));
        Self(of.into_iter().map(Self::steps).collect())
    }

    /// A rating of r has (r − 1)·(n − 1)/98 of the n below it, rounded up.
    pub fn steps(mut scores: Vec<f32>) -> Vec<f32> {
        scores.sort_by(f32::total_cmp);
        let of = scores.len().saturating_sub(1).max(1);
        (1..=STEPS).map_while(|r| scores.get((r * of).div_ceil(STEPS) - 1).copied()).collect()
    }

    pub fn of(&self, at: usize, score: f64) -> u8 {
        1 + self.0[at].partition_point(|s| *s < score as f32) as u8
    }
}

/// Why a trend is no case, or its setup.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Picked {
    /// No rule hit in it.
    None,
    /// One did, always over 30% under the high.
    Far,
    /// One did near enough, always with too little traded.
    Thin,
    Setup(Hit),
}

/// A trend's first day with everything a setup asks for.
pub fn pick(hits: &[Hit], ratings: &Ratings) -> Picked {
    let mut out = Picked::None;
    for h in hits {
        let strong = h.score.is_some_and(|s| ratings.of(h.at, s as f64) >= RATED);
        let bits = if strong { h.bits } else { h.bits & FLAT };
        if bits == 0 {
            continue;
        }
        out = match out {
            _ if h.near && h.liquid => return Picked::Setup(Hit { bits, ..*h }),
            Picked::None | Picked::Far if h.near => Picked::Thin,
            Picked::None => Picked::Far,
            o => o,
        };
    }
    out
}

/// The market by session.
#[derive(Default, Serialize, Deserialize)]
pub struct Market {
    /// Percent over their 20, 50 and 200-day averages.
    pub above: [Vec<Option<f64>>; 3],
    /// Up and down 4% or more on the day; at a new 52-week high and low.
    pub up4: Vec<u32>,
    pub down4: Vec<u32>,
    pub highs: Vec<u32>,
    pub lows: Vec<u32>,
    pub nifty200: Vec<Option<bool>>,
    /// A sector's or industry's three months less NIFTY's, points.
    pub groups: HashMap<String, Vec<Option<f32>>>,
}

impl Market {
    pub fn new(tally: Tally, market: &Calendar) -> Self {
        let n = market.days.len();
        let count = |k: usize| tally.counts.iter().map(|c| c[k].load(Ordering::Relaxed)).collect::<Vec<u32>>();
        let closes: Vec<f64> = market.days.iter().map(|d| market.closed(*d).unwrap_or(0.0)).collect();
        let above = [0, 1, 2].map(|k| count(2 + 2 * k).into_iter().zip(count(3 + 2 * k)).map(|(of, a)| (of > 0).then(|| a as f64 / of as f64 * 100.0)).collect());
        let nifty200 = (0..n).map(|i| (i >= 199).then(|| closes[i] > closes[i - 199..=i].iter().sum::<f64>() / 200.0)).collect();
        let nifty = |i: usize| i.checked_sub(QUARTER).map(|b| (closes[i] / closes[b] - 1.0) * 100.0);
        let groups = tally.groups.into_iter().map(|(g, v)| (g, v.into_iter().enumerate().map(|(i, (sum, n))| { let n = n.into_inner(); Some((sum.into_inner() as f64 / 1e4 / n as f64 - nifty(i).filter(|_| n > 0)?) as f32) }).collect())).collect();
        Self { above, up4: count(0), down4: count(1), highs: count(8), lows: count(9), nifty200, groups }
    }

    /// Which up or down market a session is in, counted from the first: it turns when the share of stocks over their
    /// 50-day average, having been over 60%, falls under 40%, or the other way about.
    pub fn periods(&self) -> Vec<usize> {
        let (mut up, mut n) = (None, 0);
        self.above[1]
            .iter()
            .map(|v| {
                let now = v.and_then(|v| if v > 60.0 { Some(true) } else if v < 40.0 { Some(false) } else { None });
                if now.is_some() && now != up {
                    n += up.is_some() as usize;
                    up = now;
                }
                n
            })
            .collect()
    }
}
