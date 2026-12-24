//! The owner's observation on weekly RSI, put to every stock: "when the RSI
//! hits 80+ on weekly for the first time, the RSI starts dropping but the price
//! keeps on rising, and then RSI again moves back above 80 and price starts to
//! stall" (Holdings → Analytics → Exit test).
//!
//! **Weeks** are Monday to Sunday, closed at the last session's adjusted close;
//! one still trading is not read. RSI is Wilder's over 14 of them.
//!
//! **An episode** begins with the *first* close at [`HOT`] or more after at least
//! [`QUIET`] weeks without one. After a close back under it, the next at 80 or
//! more within [`WINDOW`] weeks of the first is the *second* time; after another
//! dip, within the same weeks, the *third*.
//!
//! **What is measured**: from the next session's open, the stock's return over
//! 4, 8, 13 and 26 weeks less NIFTY 50's, and the highest and lowest close
//! inside. Only stocks liquid enough at that week's close, as Edge Lab's.
//!
//! **What "stalls" means**: worse than otherwise, not merely flat. So what
//! follows a second (third) time is set against
//! - *strong stocks the same weeks*: every liquid stock at an RSI of 70 to 80
//!   that week and in no episode; each week against itself, so the market's own
//!   moves cancel;
//! - *first times*: what followed every first time, of any stock.
//!
//! The same stocks' own first times are shown but not tested: a stock only has a
//! second time if its price held up after the first, so those firsts look good
//! by how they were picked.
//!
//! Weeks are resampled in blocks as long as the span measured (returns that
//! overlap move together), one-sided, Holm's correction over every test, and the
//! latest 30% of the weeks must agree. The window of 13 weeks is shown as the
//! one other setting, without a verdict.

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;

use crate::data::{Day, DayBar, day_str};
use crate::matrix::{holm, p_value};
use crate::stats::bootstrap_blocks;

/// RSI's length, weeks.
const LEN: usize = 14;
pub const HOT: f64 = 80.0;
/// Weeks without a close at 80 or more before a first time.
pub const QUIET: i64 = 13;
/// Weeks from the first in which a second and a third count; and the one other setting shown.
pub const WINDOW: i64 = 9;
pub const WIDER: i64 = 13;
/// A strong stock that is not at 80.
const STRONG: f64 = 70.0;
/// The spans, weeks and sessions.
pub const SPANS: [usize; 4] = [4, 8, 13, 26];
const SESSIONS: usize = 5;
/// The Lab's floor: 20-day average traded value and price at the week's close.
pub const MIN_VALUE: f64 = 1e8;
pub const MIN_PRICE: f64 = 50.0;
/// A close stands in for a day it is missing for no longer than this, calendar days.
pub(crate) const FRESH: i64 = 10;
/// Strong stocks a week needs to be compared with.
const PEERS: usize = 5;
/// What a test needs: events, the weeks they fell in, and separate stretches as long as the span.
pub const LEAST: usize = 30;
const LEAST_WEEKS: usize = 20;
const STRETCHES: usize = 8;
/// The same of the latest part held out.
const HELD: f64 = 0.3;
const HELD_LEAST: usize = 15;
const ALPHA: f64 = 0.05;
const DRAWS: u32 = 2_000;
const EXAMPLES: usize = 12;
/// Weeks of history the answer needs to mean much: under this it says so.
const ENOUGH_WEEKS: usize = 156;

/// A completed week of a stock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Week {
    /// Weeks since that of 1970-01-01, Mondays first.
    pub week: i64,
    /// Its last bar.
    pub bar: usize,
    pub close: f64,
    pub rsi: Option<f64>,
}

pub fn week_of(day: Day) -> i64 {
    (day + 3).div_euclid(7)
}

/// The stock's completed weeks with their RSI; `latest`: the market's latest session, whose week counts once its
/// Friday has traded (else from the next Monday on).
pub fn weeks(bars: &[DayBar], latest: Day) -> Vec<Week> {
    let done = week_of(latest) + i64::from((latest + 3).rem_euclid(7) >= 4);
    let mut out: Vec<Week> = Vec::new();
    for (i, b) in bars.iter().enumerate() {
        let week = week_of(b.day);
        if week >= done {
            break;
        }
        match out.last_mut().filter(|w| w.week == week) {
            Some(w) => (w.bar, w.close) = (i, b.close),
            None => out.push(Week { week, bar: i, close: b.close, rsi: None }),
        }
    }
    let (mut up, mut down) = (0.0, 0.0);
    for i in 1..out.len() {
        let d = out[i].close - out[i - 1].close;
        let (u, l) = (d.max(0.0), (-d).max(0.0));
        let n = LEN as f64;
        if i <= LEN {
            (up, down) = (up + u / n, down + l / n);
        } else {
            (up, down) = ((up * (n - 1.0) + u) / n, (down * (n - 1.0) + l) / n);
        }
        if i >= LEN {
            out[i].rsi = Some(if up + down <= 0.0 { 50.0 } else { 100.0 * up / (up + down) });
        }
    }
    out
}

/// A first time and what came of it, as places in the weeks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Episode {
    pub first: usize,
    pub second: Option<usize>,
    pub third: Option<usize>,
    /// Its window is over: none can come any more.
    pub over: bool,
}

/// A stock's episodes, a second or third time counted within `window` weeks of the first.
pub fn episodes(weeks: &[Week], window: i64) -> Vec<Episode> {
    let hot = |w: &Week| w.rsi.is_some_and(|r| r >= HOT);
    let Some(known) = weeks.iter().find(|w| w.rsi.is_some()).map(|w| w.week) else { return Vec::new() };
    let mut out: Vec<Episode> = Vec::new();
    // The latest week at 80 or more before; before the first RSI there may have been one.
    let mut last = known - 1;
    let mut dipped = false;
    for (i, w) in weeks.iter().enumerate() {
        if !hot(w) {
            dipped |= w.rsi.is_some();
            continue;
        }
        let e = out.last_mut().filter(|e| w.week <= weeks[e.first].week + window);
        match e {
            Some(e) if dipped && e.second.is_none() => e.second = Some(i),
            Some(e) if dipped && e.third.is_none() => e.third = Some(i),
            Some(_) => {}
            None if w.week - last > QUIET => out.push(Episode { first: i, second: None, third: None, over: false }),
            None => {}
        }
        (last, dipped) = (w.week, false);
    }
    let end = weeks.last().map_or(0, |w| w.week);
    out.iter_mut().for_each(|e| e.over = e.third.is_some() || end >= weeks[e.first].week + window);
    out
}

/// The bars on whose close a second (2) or third (3) time was known: what an exit rule reads.
pub fn nths(weeks: &[Week], window: i64) -> Vec<(usize, u8)> {
    episodes(weeks, window).iter().flat_map(|e| [(e.second, 2), (e.third, 3)]).filter_map(|(i, n)| Some((weeks[i?].bar, n))).collect()
}

// ------------------------------------------------------------------ what followed

/// NIFTY 50's days, which are the market's.
pub struct Market {
    bars: Vec<DayBar>,
}

/// What followed a week's close over one span, percent.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct After {
    pub ret: f64,
    pub over: f64,
    pub high: f64,
    pub low: f64,
    /// The stock had no close for days by the end: its last is taken.
    pub gone: bool,
}

impl Market {
    /// A day with no close is none; one with no open (an index's file may lack it) opened at the close before.
    pub fn new(mut bars: Vec<DayBar>) -> Self {
        let price = |v: f64| v.is_finite() && v > 0.0;
        bars.retain(|b| price(b.close));
        for i in 0..bars.len() {
            if !price(bars[i].open) {
                bars[i].open = if i > 0 { bars[i - 1].close } else { bars[i].close };
            }
        }
        Self { bars }
    }

    pub fn latest(&self) -> Option<Day> {
        self.bars.last().map(|b| b.day)
    }

    /// Its first session: a stock's own history may begin years before (Dhan's stocks go back to 2002, its NIFTY 50 to 2006).
    pub fn first(&self) -> Option<Day> {
        self.bars.first().map(|b| b.day)
    }

    /// The market's day `n` sessions on, `day`'s own the first of them, and NIFTY's change from that open to its close, percent; none before it is reached, nor for a day before the market's first.
    pub fn after_sessions(&self, day: Day, n: usize) -> Option<(Day, f64)> {
        if day < self.first()? {
            return None;
        }
        let s = self.bars.partition_point(|b| b.day < day);
        let end = self.bars.get(s + n - 1)?;
        Some((end.day, (end.close / self.bars[s].open - 1.0) * 100.0))
    }

    /// From the open after bar `i`, over each span the market has reached; none with no open for days.
    fn after(&self, bars: &[DayBar], i: usize) -> [Option<After>; 4] {
        let Some(entry) = bars.get(i + 1).filter(|b| b.day - bars[i].day <= FRESH && b.open > 0.0 && self.first().is_some_and(|f| b.day >= f)) else { return [None; 4] };
        let s = self.bars.partition_point(|b| b.day < entry.day);
        SPANS.map(|w| {
            let end = self.bars.get(s + w * SESSIONS - 1)?;
            let to = &bars[i + 1..bars.partition_point(|b| b.day <= end.day)];
            let last = to.last()?;
            let pct = |v: f64| (v / entry.open - 1.0) * 100.0;
            let ret = pct(last.close);
            let (high, low) = to.iter().fold((f64::MIN, f64::MAX), |(h, l), b| (h.max(b.close), l.min(b.close)));
            Some(After { ret, over: ret - (end.close / self.bars[s].open - 1.0) * 100.0, high: pct(high), low: pct(low), gone: end.day - last.day > FRESH })
        })
    }
}

/// Liquid enough at bar `i`'s close.
pub(crate) fn liquid(bars: &[DayBar], i: usize) -> bool {
    i + 1 >= 20 && bars[i].close >= MIN_PRICE && bars[i + 1 - 20..=i].iter().map(|b| b.close * b.volume).sum::<f64>() / 20.0 >= MIN_VALUE
}

#[derive(Clone, Debug)]
struct Event {
    week: i64,
    after: [Option<After>; 4],
}

/// The strong stocks of a week over one span: sums of return, over NIFTY, up, highest, lowest, and how many.
type Peers = [[f64; 6]; 4];

/// One stock's part in the study.
#[derive(Clone, Debug, Default)]
pub struct Part {
    liquid: bool,
    /// First, second and third times, by the window; then the second and third of the wider one.
    events: [Vec<Event>; 5],
    /// The firsts of episodes that had a second.
    same: Vec<Event>,
    peers: Vec<(i64, Peers)>,
    path: Path,
    examples: Vec<Example>,
}

/// What came between a first time and the second, over the episodes whose window is over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Path {
    pub firsts: usize,
    pub seconds: usize,
    pub thirds: usize,
    /// Firsts after which RSI fell back under 80 with weeks of the window left to look at.
    pub dipped: usize,
    /// At its lowest RSI before the second time (or the window's end), the price stood above the first's.
    pub rose_on: usize,
    /// At the second time: a higher price than at the first, and a lower RSI.
    pub second_higher: usize,
    pub second_weaker: usize,
}

/// A second time to look at on the chart.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Example {
    pub symbol: String,
    pub first: String,
    pub first_rsi: f64,
    pub second: String,
    pub second_rsi: f64,
    pub third: Option<String>,
    /// From the first's close to the second's, percent.
    pub between: f64,
    /// What followed the second over each span, percent.
    pub after: [Option<f64>; 4],
}

/// A stock read: its bars in, its part out.
pub fn read(symbol: &str, bars: &[DayBar], market: &Market) -> Part {
    let mut out = Part::default();
    let (Some(began), Some(latest)) = (market.first(), market.latest()) else { return out };
    let weeks = weeks(bars, latest);
    // A stock's history may begin before NIFTY's: those weeks lead RSI in, but have nothing to be set against.
    let event = |i: usize| (bars[weeks[i].bar].day >= began && liquid(bars, weeks[i].bar)).then(|| Event { week: weeks[i].week, after: market.after(bars, weeks[i].bar) });
    let found = episodes(&weeks, WINDOW);
    for e in &found {
        let Some(first) = event(e.first) else { continue };
        out.events[0].push(first.clone());
        out.events[1].extend(e.second.and_then(event));
        out.events[2].extend(e.third.and_then(event));
        if e.second.is_some() {
            out.same.push(first);
        }
        let (f, end) = (&weeks[e.first], weeks[e.first].week + WINDOW);
        if e.over {
            let p = &mut out.path;
            p.firsts += 1;
            p.seconds += e.second.is_some() as usize;
            p.thirds += e.third.is_some() as usize;
            let between = weeks[e.first + 1..e.second.unwrap_or(weeks.len())].iter().take_while(|w| w.week <= end);
            if let Some(low) = between.min_by(|a, b| a.rsi.unwrap_or(100.0).total_cmp(&b.rsi.unwrap_or(100.0))).filter(|w| w.rsi.is_some_and(|r| r < HOT)) {
                p.dipped += 1;
                p.rose_on += (low.close > f.close) as usize;
            }
            if let Some(s) = e.second.map(|i| &weeks[i]) {
                p.second_higher += (s.close > f.close) as usize;
                p.second_weaker += (s.rsi < f.rsi) as usize;
            }
        }
        if let Some(s) = e.second.filter(|&i| liquid(bars, weeks[i].bar)).map(|i| &weeks[i]) {
            let round = |v: f64| (v * 10.0).round() / 10.0;
            let day = |w: &Week| day_str(bars[w.bar].day);
            out.examples.push(Example {
                symbol: symbol.into(),
                first: day(f),
                first_rsi: round(f.rsi.unwrap_or(0.0)),
                second: day(s),
                second_rsi: round(s.rsi.unwrap_or(0.0)),
                third: e.third.map(|i| day(&weeks[i])),
                between: round((s.close / f.close - 1.0) * 100.0),
                after: market.after(bars, s.bar).map(|a| a.map(|a| round(a.ret))),
            });
        }
    }
    for e in episodes(&weeks, WIDER) {
        if liquid(bars, weeks[e.first].bar) {
            out.events[3].extend(e.second.and_then(event));
            out.events[4].extend(e.third.and_then(event));
        }
    }
    let inside = |week: i64| found.iter().any(|e| (0..=WINDOW).contains(&(week - weeks[e.first].week)));
    for (i, w) in weeks.iter().enumerate() {
        if !w.rsi.is_some_and(|r| (STRONG..HOT).contains(&r)) || inside(w.week) {
            continue;
        }
        if let Some(e) = event(i) {
            let one = e.after.map(|a| a.map_or([0.0; 6], |a| [a.ret, a.over, (a.ret > 0.0) as u8 as f64, a.high, a.low, 1.0]));
            out.peers.push((e.week, one));
        }
    }
    out.liquid = weeks.iter().any(|w| w.rsi.is_some() && liquid(bars, w.bar));
    out
}

// ------------------------------------------------------------------ the answer

/// What followed a group's weeks over one span.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Figures {
    pub n: usize,
    /// Average return, the middle one (none for the strong stocks, which are averages already), and less NIFTY's.
    pub avg: f64,
    pub median: Option<f64>,
    pub over: f64,
    /// Percent of them up.
    pub up: f64,
    pub high: f64,
    pub low: f64,
    /// Too recent for the span; and with no close for days by its end, valued at their last.
    pub yet: usize,
    pub gone: usize,
}

/// A group less a control, over one span, percentage points.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Test {
    /// 2 or 3: the second or third time. `strong` or `firsts`: what it is set against.
    pub nth: u8,
    pub against: &'static str,
    pub weeks: usize,
    pub n: usize,
    pub gap: f64,
    pub ci90: Option<[f64; 2]>,
    /// Over the latest part alone; none with too few there.
    pub held: Option<f64>,
    /// One-sided, "no worse than the control"; none when too few to judge.
    pub p_value: Option<f64>,
    /// `worse` (it stalls, clearly), `luck` (not clear), `no` (did as well or better) or `few`.
    pub verdict: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Year {
    pub year: i64,
    /// Second times that year.
    pub n: usize,
    /// By span: how many have it, their average over NIFTY's, the strong stocks' of the same weeks, and first times'.
    pub spans: Vec<(usize, f64, Option<f64>, Option<f64>)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Study {
    pub stocks: usize,
    pub liquid: usize,
    pub from: Option<String>,
    pub to: Option<String>,
    pub weeks: usize,
    /// Under three years of weeks.
    pub short: bool,
    /// By span, in [`SPANS`]' order: first, second and third times, the same stocks' first times, strong stocks in the
    /// weeks of the second times and of the third.
    pub groups: BTreeMap<&'static str, Vec<Figures>>,
    pub tests: Vec<Test>,
    /// The latest part starts in the week of this day.
    pub split: Option<String>,
    /// The other window: its second and third times, and the same gaps with no verdict.
    pub wider: BTreeMap<&'static str, Vec<Figures>>,
    pub wider_gaps: Vec<Test>,
    pub path: Path,
    pub years: Vec<Year>,
    pub examples: Vec<Example>,
    /// `yes`, `partly`, `no` or `few`.
    pub verdict: &'static str,
}

fn figures(list: &[Event], span: usize) -> Figures {
    let got: Vec<After> = list.iter().filter_map(|e| e.after[span]).collect();
    if got.is_empty() {
        return Figures { yet: list.len(), ..Figures::default() };
    }
    let n = got.len() as f64;
    let mean = |f: fn(&After) -> f64| got.iter().map(f).sum::<f64>() / n;
    let mut sorted: Vec<f64> = got.iter().map(|a| a.ret).collect();
    sorted.sort_by(f64::total_cmp);
    let mid = sorted.len() / 2;
    Figures {
        n: got.len(),
        avg: mean(|a| a.ret),
        median: Some(if sorted.len() % 2 == 1 { sorted[mid] } else { (sorted[mid - 1] + sorted[mid]) / 2.0 }),
        over: mean(|a| a.over),
        up: mean(|a| (a.ret > 0.0) as u8 as f64) * 100.0,
        high: mean(|a| a.high),
        low: mean(|a| a.low),
        yet: list.len() - got.len(),
        gone: got.iter().filter(|a| a.gone).count(),
    }
}

/// The answer from every stock's part.
pub fn study(parts: Vec<Part>, market: &Market) -> Study {
    let mut out = Study { stocks: parts.len(), liquid: parts.iter().filter(|p| p.liquid).count(), verdict: "few", ..Study::default() };
    let (Some(first), Some(latest)) = (market.bars.first(), market.latest()) else { return out };
    (out.from, out.to) = (Some(day_str(first.day)), Some(day_str(latest)));
    let span0 = week_of(first.day);
    out.weeks = (week_of(latest) - span0 + 1) as usize;
    out.short = out.weeks < ENOUGH_WEEKS;
    let mut events: [Vec<Event>; 5] = Default::default();
    let mut same = Vec::new();
    let mut peers: HashMap<i64, Peers> = HashMap::new();
    for p in parts {
        for (all, some) in events.iter_mut().zip(p.events) {
            all.extend(some);
        }
        same.extend(p.same);
        for (week, sums) in p.peers {
            let at = peers.entry(week).or_insert([[0.0; 6]; 4]);
            for (a, s) in at.iter_mut().zip(sums) {
                a.iter_mut().zip(s).for_each(|(a, s)| *a += s);
            }
        }
        let q = &mut out.path;
        for (a, b) in [(&mut q.firsts, p.path.firsts), (&mut q.seconds, p.path.seconds), (&mut q.thirds, p.path.thirds), (&mut q.dipped, p.path.dipped), (&mut q.rose_on, p.path.rose_on), (&mut q.second_higher, p.path.second_higher), (&mut q.second_weaker, p.path.second_weaker)] {
            *a += b;
        }
        out.examples.extend(p.examples);
    }
    out.examples.sort_by(|a, b| b.second.cmp(&a.second).then_with(|| a.symbol.cmp(&b.symbol)));
    out.examples.truncate(EXAMPLES);
    // The strong stocks' averages of a week over a span: return, over NIFTY, share up, highest, lowest.
    let strong = |week: i64, s: usize| peers.get(&week).map(|p| p[s]).filter(|p| p[5] >= PEERS as f64).map(|p| [0, 1, 2, 3, 4].map(|i| p[i] / p[5]));
    let beside = |list: &[Event], s: usize| {
        let of: Vec<[f64; 5]> = list.iter().filter(|e| e.after[s].is_some()).filter_map(|e| strong(e.week, s)).collect();
        let mean = |i: usize| of.iter().map(|p| p[i]).sum::<f64>() / of.len().max(1) as f64;
        Figures { n: of.len(), avg: mean(0), over: mean(1), up: mean(2) * 100.0, high: mean(3), low: mean(4), ..Figures::default() }
    };
    let every = |f: &dyn Fn(usize) -> Figures| (0..SPANS.len()).map(f).collect::<Vec<_>>();
    let [firsts, seconds, thirds, wide2, wide3] = &events;
    out.groups = [("first", every(&|s| figures(firsts, s))), ("second", every(&|s| figures(seconds, s))), ("third", every(&|s| figures(thirds, s))), ("same", every(&|s| figures(&same, s))), ("strong2", every(&|s| beside(seconds, s))), ("strong3", every(&|s| beside(thirds, s)))].into();
    out.wider = [("second", every(&|s| figures(wide2, s))), ("third", every(&|s| figures(wide3, s)))].into();
    // The held-out part: the latest of the weeks that have first times.
    let split = firsts.iter().map(|e| e.week).min().map(|from| {
        let to = firsts.iter().map(|e| e.week).max().unwrap_or(from);
        from + ((to - from) as f64 * (1.0 - HELD)).round() as i64
    });
    out.split = split.map(|w| day_str(w * 7 - 3));

    let test = |nth: u8, list: &[Event], against: &'static str, s: usize| {
        // By week: the events' sum and count, and the control's (matched ones: the events' own weeks').
        let mut by: Vec<[f64; 4]> = vec![[0.0; 4]; out.weeks];
        let at = |week: i64| (week - span0) as usize;
        let mut n = 0;
        for e in list {
            let Some(a) = e.after[s] else { continue };
            let control = if against == "strong" { strong(e.week, s).map(|p| p[1]) } else { Some(0.0) };
            let Some(control) = control else { continue };
            let row = &mut by[at(e.week)];
            (row[0], row[1]) = (row[0] + a.over - control, row[1] + 1.0);
            n += 1;
        }
        if against == "firsts" {
            for e in firsts {
                if let Some(a) = e.after[s] {
                    let row = &mut by[at(e.week)];
                    (row[2], row[3]) = (row[2] + a.over, row[3] + 1.0);
                }
            }
        }
        let gap = |weeks: &mut dyn Iterator<Item = usize>| {
            let t = weeks.fold([0.0; 4], |t, w| [0, 1, 2, 3].map(|i| t[i] + by[w][i]));
            (t[1] > 0.0 && (against == "strong" || t[3] > 0.0)).then(|| t[0] / t[1] - if t[3] > 0.0 { t[2] / t[3] } else { 0.0 })
        };
        let made = gap(&mut (0..by.len())).unwrap_or(0.0);
        let boot = bootstrap_blocks(by.len(), SPANS[s], DRAWS, 0x8080_0000 ^ by.len() as u64, |picked| gap(&mut picked.iter().copied()));
        let weeks = by.iter().filter(|w| w[1] > 0.0).count();
        let stretches = by.chunks(SPANS[s]).filter(|c| c.iter().any(|w| w[1] > 0.0)).count();
        let from = split.map_or(by.len(), &at);
        let late: f64 = by[from..].iter().map(|w| w[1]).sum();
        let enough = n >= LEAST && weeks >= LEAST_WEEKS && stretches >= STRETCHES;
        Test {
            nth,
            against,
            weeks: SPANS[s],
            n,
            gap: made,
            ci90: boot.map(|b| b.0),
            held: (late >= HELD_LEAST as f64).then(|| gap(&mut (from..by.len()))).flatten(),
            p_value: enough.then(|| p_value(-made, boot.map(|b| b.1))),
            verdict: "few",
        }
    };
    let all = |two: &[Event], three: &[Event]| -> Vec<Test> { [(2, two), (3, three)].into_iter().flat_map(|(nth, l)| ["strong", "firsts"].into_iter().flat_map(move |a| (0..SPANS.len()).map(move |s| (nth, l, a, s)))).map(|(nth, l, a, s)| test(nth, l, a, s)).collect() };
    let mut tests = all(seconds, thirds);
    let wider = all(wide2, wide3);
    let years: BTreeMap<i64, Vec<&Event>> = seconds.iter().fold(BTreeMap::new(), |mut m, e| {
        m.entry(year_of(e.week)).or_insert_with(Vec::new).push(e);
        m
    });
    let years = years
        .into_iter()
        .map(|(year, list)| Year {
            year,
            n: list.len(),
            spans: (0..SPANS.len())
                .map(|s| {
                    let mean = |v: Vec<f64>| (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64);
                    let of: Vec<f64> = list.iter().filter_map(|e| e.after[s]).map(|a| a.over).collect();
                    let beside = list.iter().filter(|e| e.after[s].is_some()).filter_map(|e| strong(e.week, s)).map(|p| p[1]).collect();
                    let first = firsts.iter().filter(|e| year_of(e.week) == year).filter_map(|e| e.after[s]).map(|a| a.over).collect();
                    (of.len(), mean(of).unwrap_or(0.0), mean(beside), mean(first))
                })
                .collect(),
        })
        .collect();
    let judged: Vec<usize> = (0..tests.len()).filter(|&i| tests[i].p_value.is_some()).collect();
    let passed = holm(&judged.iter().map(|&i| tests[i].p_value.unwrap_or(1.0)).collect::<Vec<_>>(), ALPHA);
    for (&i, pass) in judged.iter().zip(passed) {
        let t = &mut tests[i];
        t.verdict = if t.gap >= 0.0 { "no" } else if pass && t.held.is_some_and(|h| h < 0.0) { "worse" } else { "luck" };
    }
    // Clear against both controls over the same span; else against one; else not.
    let clear = |nth: u8, s: usize, a: &str| tests.iter().any(|t| t.nth == nth && t.weeks == SPANS[s] && t.against == a && t.verdict == "worse");
    let both = [2, 3].into_iter().any(|nth| (0..SPANS.len()).any(|s| clear(nth, s, "strong") && clear(nth, s, "firsts")));
    out.verdict = if both { "yes" } else if tests.iter().any(|t| t.verdict == "worse") { "partly" } else if tests.iter().any(|t| t.nth == 2 && t.p_value.is_some()) { "no" } else { "few" };
    (out.tests, out.wider_gaps, out.years) = (tests, wider, years);
    out
}

fn year_of(week: i64) -> i64 {
    // Its Friday's.
    tradoor_core::time::civil_from_days(week * 7 + 1).0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2018-01-01, a Monday.
    const MONDAY: Day = 17_532;

    /// Weeks numbered from 0, their RSI given.
    fn told(rsi: &[f64]) -> Vec<Week> {
        rsi.iter().enumerate().map(|(i, &r)| Week { week: i as i64, bar: i, close: 100.0, rsi: Some(r) }).collect()
    }

    /// 20 quiet weeks, then these.
    fn after_quiet(rsi: &[f64]) -> Vec<Week> {
        told(&[vec![60.0; 20], rsi.to_vec()].concat())
    }

    #[test]
    fn the_first_second_and_third_time_by_hand() {
        let of = |rsi: &[f64], window| episodes(&after_quiet(rsi), window);
        let e = |first, second, third, over| Episode { first, second, third, over };
        // 80 itself counts; a second needs a dip; staying up is no second.
        assert_eq!(of(&[80.0, 85.0, 82.0], 9), [e(20, None, None, false)]);
        assert_eq!(of(&[81.0, 79.9, 80.0, 90.0, 70.0, 83.0, 60.0, 88.0], 9), [e(20, Some(22), Some(25), true)], "a fourth is nothing");
        // Exactly nine weeks after the first, and one later.
        let gap = |n: usize| [vec![81.0], vec![75.0; n - 1], vec![82.0, 70.0]].concat();
        assert_eq!(of(&gap(9), 9), [e(20, Some(29), None, true)]);
        assert_eq!(of(&gap(10), 9), [e(20, None, None, true)], "too late for a second, too soon for a new first");
        assert_eq!(of(&gap(10), 13), [e(20, Some(30), None, false)]);
        // Thirteen weeks without one before a first: twelve are too few.
        assert_eq!(of(&gap(14), 9), [e(20, None, None, true), e(34, None, None, false)]);
        assert_eq!(of(&gap(13), 9).len(), 1);
        // The quiet weeks have to be known: RSI's first readings are followed by no first time.
        assert_eq!(episodes(&told(&[vec![60.0; 12], vec![85.0]].concat()), 9), []);
        assert_eq!(episodes(&told(&[vec![60.0; 13], vec![85.0]].concat()), 9).len(), 1);
        // By the calendar, not by how many weeks the stock traded in.
        let mut halted = after_quiet(&[81.0, 70.0, 82.0]);
        halted[22].week += 7;
        assert_eq!(episodes(&halted, 9)[0].second, Some(22), "nine weeks on");
        halted[22].week += 1;
        assert_eq!(episodes(&halted, 9)[0].second, None);
        assert_eq!(nths(&after_quiet(&[81.0, 70.0, 82.0, 70.0, 83.0]), 9), [(22, 2), (24, 3)]);
    }

    fn day_bars(closes: &[f64], volume: f64) -> Vec<DayBar> {
        closes.iter().enumerate().map(|(i, &c)| DayBar { day: MONDAY + (i / 5 * 7 + i % 5) as i64, open: if i > 0 { closes[i - 1] } else { c }, high: c, low: c, close: c, volume }).collect()
    }

    #[test]
    fn weeks_close_on_their_last_session_once_they_are_over() {
        let b = day_bars(&(0..18).map(|i| 100.0 + i as f64).collect::<Vec<_>>(), 1.0);
        // Four weeks begun; the last has had its Wednesday only.
        let at = |latest: Day| weeks(&b, latest).iter().map(|w| (w.week - week_of(MONDAY), w.bar)).collect::<Vec<_>>();
        assert_eq!(at(b[17].day), [(0, 4), (1, 9), (2, 14)]);
        assert_eq!(at(b[17].day + 1).len(), 3, "Thursday");
        assert_eq!(at(b[17].day + 2), [(0, 4), (1, 9), (2, 14), (3, 17)], "the market's Friday, though the stock did not trade on it");
        // RSI by hand: fourteen changes, eleven of +2 and three of −2, then +1.
        let mut closes = vec![100.0];
        for i in 0..14 {
            closes.push(closes[i] + if i % 5 == 4 || i == 13 { -2.0 } else { 2.0 });
        }
        closes.push(closes[14] + 1.0);
        let daily: Vec<f64> = closes.iter().flat_map(|c| [*c; 5]).collect();
        let b = day_bars(&daily, 1.0);
        let w = weeks(&b, b.last().unwrap().day);
        assert!(w[13].rsi.is_none());
        let (up, down) = (22.0 / 14.0, 6.0 / 14.0);
        assert!((w[14].rsi.unwrap() - 100.0 * up / (up + down)).abs() < 1e-9);
        let (up, down) = ((up * 13.0 + 1.0) / 14.0, down * 13.0 / 14.0);
        assert!((w[15].rsi.unwrap() - 100.0 * up / (up + down)).abs() < 1e-9);
    }

    #[test]
    fn what_followed_is_from_the_next_open_less_nifty() {
        let index = day_bars(&vec![1000.0; 60], 1.0);
        let mut b = day_bars(&(0..60).map(|i| 100.0 + i as f64).collect::<Vec<_>>(), 1.0);
        b[5].open = 110.0;
        let m = Market::new({
            let mut i = index.clone();
            // NIFTY opens at 1,000 and closes the twentieth session at 1,050.
            i[24].close = 1050.0;
            i
        });
        let a = m.after(&b, 4);
        // Friday's close is known; Monday's open is 110; the 20th session from it, bar 24, closes at 124.
        let four = a[0].unwrap();
        assert!((four.ret - (124.0 / 110.0 - 1.0) * 100.0).abs() < 1e-9 && (four.over - (four.ret - 5.0)).abs() < 1e-9);
        assert!((four.low - (105.0 / 110.0 - 1.0) * 100.0).abs() < 1e-9 && four.high == four.ret && !four.gone);
        assert!(a[1].is_some() && a[2].is_none(), "8 weeks are here, 13 are not yet");
        // Suspended a week on: its last close, and said so.
        let gone = m.after(&b[..10], 4)[0].unwrap();
        assert!(gone.gone && (gone.ret - (109.0 / 110.0 - 1.0) * 100.0).abs() < 1e-9);
        assert_eq!(m.after(&b[..5], 4), [None; 4], "no open after it");
    }

    /// Stocks out of step with each other. `Some`: each climbs through a first time, a dip and a second again and again,
    /// after which it drifts that much a day for 60 sessions, then not at all. `None`: every stock rising at the same
    /// pace all along by chance steps, so RSI says nothing of what comes.
    fn made(stocks: usize, days: usize, then: Option<f64>) -> (Vec<(String, Vec<DayBar>)>, Market) {
        let mut seed = 7u64;
        let mut noise = move || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) as f64 / (1u64 << 31) as f64 - 0.5) * 2.0
        };
        let list = (0..stocks)
            .map(|s| {
                let mut px = 200.0;
                let closes: Vec<f64> = (0..days)
                    .map(|d| {
                        // A cycle of 300 sessions: 130 flat, 40 up hard, 10 down, 15 up hard, 60 of what follows, flat.
                        let at = (d + s * 61) % 300;
                        let drift = match (then, at) {
                            (None, _) => 0.004 + 0.028 * noise(),
                            (_, 130..170) => 0.012,
                            (_, 170..180) => -0.012,
                            (_, 180..195) => 0.014,
                            (Some(then), 195..255) => then,
                            _ => 0.0,
                        };
                        px *= 1.0 + drift + 0.012 * noise();
                        px
                    })
                    .collect();
                (format!("S{s:03}_NS"), day_bars(&closes, 1e7))
            })
            .collect();
        (list, Market::new(day_bars(&vec![1000.0; days], 1.0)))
    }

    fn answer(stocks: &[(String, Vec<DayBar>)], m: &Market) -> Study {
        study(stocks.iter().map(|(s, b)| read(s, b, m)).collect(), m)
    }

    #[test]
    fn the_idea_is_found_where_it_is_true_and_not_where_it_is_false() {
        let (list, m) = made(90, 1500, Some(-0.004));
        let yes = answer(&list, &m);
        let second = &yes.groups["second"][1];
        assert!(second.n >= LEAST && second.over < yes.groups["first"][1].over, "{:?}", yes.groups);
        assert!(yes.tests.iter().any(|t| t.nth == 2 && t.against == "firsts" && t.verdict == "worse"), "{:?}", yes.tests);
        assert!(yes.verdict == "yes" || yes.verdict == "partly", "{}", yes.verdict);
        // Chance alone: a second time is worth no less than another, and nothing is claimed.
        let (list, m) = made(200, 2000, None);
        let no = answer(&list, &m);
        assert!(no.groups["second"][1].n >= LEAST);
        assert!(["no", "few"].contains(&no.verdict) && no.tests.iter().all(|t| t.verdict != "worse"), "{} {:?}", no.verdict, no.tests);
        // Sums add up, and the same twice.
        assert_eq!(no.years.iter().map(|y| y.n).sum::<usize>(), no.groups["second"][0].n + no.groups["second"][0].yet);
        assert!(no.path.seconds <= no.path.firsts && no.path.rose_on <= no.path.dipped && !no.short && no.examples.len() == EXAMPLES);
        assert_eq!(no, answer(&list, &m));
    }

    #[test]
    fn later_days_change_nothing_earlier() {
        let (list, m) = made(1, 700, None);
        let bars = &list[0].1;
        let cut = 500;
        let all = weeks(bars, bars.last().unwrap().day);
        let mut later = bars.clone();
        later[cut..].iter_mut().for_each(|b| (b.open, b.close) = (b.open * 3.0, b.close * 0.2));
        let changed = weeks(&later, later.last().unwrap().day);
        let before = |w: &[Week]| w.iter().filter(|w| w.bar < cut - 5).copied().collect::<Vec<_>>();
        assert_eq!(before(&all), before(&changed));
        let marks = |b: &[DayBar], w: &[Week]| nths(w, WINDOW).into_iter().filter(|n| b[n.0].day < bars[cut - 5].day).collect::<Vec<_>>();
        assert_eq!(marks(bars, &all), marks(&later, &changed));
        // What followed a week is of the span after it alone.
        let i = 300;
        assert_eq!(m.after(bars, i)[..3], m.after(&later, i)[..3]);
    }

    #[test]
    fn too_little_history_says_so() {
        let (list, m) = made(5, 300, None);
        let s = answer(&list, &m);
        assert!(s.short && s.verdict == "few" && s.tests.iter().all(|t| t.verdict == "few"));
        assert_eq!(study(Vec::new(), &Market::new(Vec::new())).verdict, "few");
        // Thinly traded: not in it.
        let thin: Vec<_> = made(20, 1500, None).0.into_iter().map(|(s, b)| (s, b.into_iter().map(|b| DayBar { volume: 10.0, ..b }).collect::<Vec<_>>())).collect();
        let s = answer(&thin, &made(0, 1500, None).1);
        assert_eq!((s.liquid, s.groups["first"][0].n), (0, 0));
    }

    /// How long a server's worth of stocks takes, the reading of files aside (run by hand: `-- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn time_a_whole_market() {
        let (list, m) = made(2300, 2000, None);
        let t = std::time::Instant::now();
        let parts: Vec<Part> = list.iter().map(|(s, b)| read(s, b, &m)).collect();
        let one = t.elapsed();
        let s = study(parts, &m);
        println!("2,300 stocks x 2,000 days on one thread: read {one:?}, in all {:?}; {} second times, {}", t.elapsed(), s.groups["second"][0].n, s.verdict);
    }

    /// Files as they are on a real machine: histories that begin or end apart, days missing or twice, prices of 0 or none.
    #[test]
    fn messy_histories_are_read_through() {
        let mut seed = 99u64;
        let mut walk = || -> Vec<DayBar> {
            let mut p = 100.0;
            (0..2900i64)
                .filter(|i| i % 7 < 5)
                .map(|i| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    p *= 1.0 + ((seed % 10_000) as f64 / 10_000.0 - 0.5) * 0.03 + if i / 120 % 3 == 0 { 0.011 } else { -0.004 };
                    DayBar { day: MONDAY + i, open: p, high: p, low: p, close: p, volume: 1e8 }
                })
                .collect()
        };
        let index = walk();
        let stocks: Vec<Vec<DayBar>> = (0..60).map(|_| walk()).collect();
        let run = |index: &[DayBar], stocks: &[Vec<DayBar>]| {
            let m = Market::new(index.to_vec());
            study(stocks.iter().map(|b| read("X", b, &m)).collect(), &m)
        };
        let whole = run(&index, &stocks);
        let n = |s: &Study| s.groups["first"][0].n + s.groups["first"][0].yet;
        // NIFTY kept from a year and a half later: only what came since is counted, none against a day before its first.
        let late = run(&index[400..], &stocks);
        assert!(n(&late) > 0 && n(&late) < n(&whole), "{} of {}", n(&late), n(&whole));
        assert!(late.examples.iter().all(|e| e.second >= day_str(index[400].day)));
        let mut odd = stocks.clone();
        odd[0].clear();
        odd[1].truncate(3);
        odd[2].truncate(900);
        let twice = odd[3][700];
        odd[3].insert(700, twice);
        odd[4].swap(700, 900);
        odd[5][500].close = 0.0;
        odd[6][500].close = f64::NAN;
        let mut gaps: Vec<DayBar> = index.iter().enumerate().filter(|(i, _)| i % 11 != 0).map(|(_, b)| *b).collect();
        gaps.iter_mut().step_by(9).for_each(|b| b.open = 0.0);
        for m in [&gaps[..], &gaps[..4], &[]] {
            let s = run(m, &odd);
            assert!(s.groups.values().flatten().chain(s.wider.values().flatten()).all(|f| f.avg.is_finite() && f.over.is_finite()), "{} days", m.len());
            assert!(s.tests.iter().all(|t| t.gap.is_finite()));
        }
    }
}
