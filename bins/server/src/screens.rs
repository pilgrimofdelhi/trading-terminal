//! Premade stock screens and market breadth, worked out from the Bhavcopy's
//! daily bars as they are rebuilt (bhavcopy.rs): each stock's last year of
//! adjusted bars is kept as the days go by, every day's breadth is counted from
//! them, and after the newest day every screen is run over the stocks traded on it.
//!
//! Only liquid stocks count, in breadth and in screens alike: a close of ₹20 or
//! more and ₹50 lakh traded a day over the last 20 days. The rules follow the
//! traders they are named after as their own writing and common scans have them;
//! each screen's `about` says exactly what it asks.

use std::collections::{HashMap, VecDeque};

use serde::{Deserialize, Serialize};

/// Bars kept a stock: a year of trading days and a little more.
pub const KEPT: usize = 260;
/// A trading year.
const YEAR: usize = 252;
const MIN_PRICE: f64 = 20.0;
/// ₹50 lakh a day.
const MIN_TURNOVER: f64 = 5_000_000.0;
/// Hits a screen lists at most.
const MOST: usize = 200;

/// One day's adjusted bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    pub day: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

/// One day of the market's breadth, Stockbee's Market Monitor among it.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct BreadthDay {
    /// Days since the epoch.
    pub day: i64,
    /// Liquid stocks traded that day with a day before it.
    pub stocks: u32,
    pub advancing: u32,
    pub declining: u32,
    /// Up or down 4% or more on the day.
    pub up4: u32,
    pub down4: u32,
    /// Up or down 25% or more over a quarter (65 trading days).
    pub up25q: u32,
    pub down25q: u32,
    /// Up or down 13% or more over 34 trading days.
    pub up13x34: u32,
    pub down13x34: u32,
    /// Above their 50- and 200-day averages, of those with as many days behind them.
    pub above50: u32,
    pub of50: u32,
    pub above200: u32,
    pub of200: u32,
    /// At a new 52-week high or low.
    pub highs: u32,
    pub lows: u32,
    /// Above their 20-day average, of those with 20 days behind them.
    #[serde(default)]
    pub above20: u32,
    #[serde(default)]
    pub of20: u32,
    /// Within 20% of their 52-week high, or of their low, of those with a year behind them.
    #[serde(default)]
    pub near_high: u32,
    #[serde(default)]
    pub near_low: u32,
    #[serde(default)]
    pub of52: u32,
}

/// A stock a screen found.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Hit {
    /// `index:RELIANCE_NS`.
    pub market: String,
    pub ticker: String,
    pub name: Option<String>,
    pub close: f64,
    /// The day's change, in percent.
    pub change: f64,
    pub volume: f64,
    /// The day's volume over its 50-day average.
    pub vol_ratio: f64,
    /// Relative strength, 1 to 99: the year's weighted performance ranked among all.
    pub rs: Option<u8>,
    /// What the screen measured: "RSI 27.4", "pivot 1,234.50".
    pub note: String,
    /// The stock's sector, for the page to filter by.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sector: Option<String>,
    /// Top Picks only: the score out of 100, its parts, the setup's tags and a stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick: Option<Pick>,
}

/// How a stock scored for Top Picks (see `top_picks`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Pick {
    pub score: f64,
    /// Each part's points and what it was out of: RS, Earnings, Setup, Demand, Sector, Screens.
    pub parts: Vec<(String, f64, f64)>,
    /// `Burst`, `Breakout-ready`, `Pullback`: what kind of entry the chart offers.
    pub tags: Vec<String>,
    /// A stop under the last few days' lows (or 1.5 ATR, the nearer), and how far that is, in percent.
    pub stop: f64,
    pub risk: f64,
    /// The figures behind it: `Profit +45% · Sales +22% (Sep 2026)`, or why there are none.
    pub why: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Screen {
    pub id: &'static str,
    pub group: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub hits: Vec<Hit>,
    /// A word on the market, where the screen gives one (Top Picks: NIFTY's trend and breadth).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub market: Option<String>,
}

/// The stock a screen is run on: its name and its bars, oldest first.
pub struct Listed<'a> {
    pub market: String,
    pub ticker: String,
    pub name: Option<String>,
    pub bars: &'a [Bar],
    /// Its delivery by day, oldest first, where NSE's delivery files have it:
    /// the day, the delivered share of what traded (percent), and the shares delivered.
    pub delivery: Vec<(i64, f64, f64)>,
    /// Its financials' figures, where screener.in's page has been read (financials.rs).
    pub fin: Option<crate::financials::Fundamentals>,
    /// Its industry's (else sector's) three months against NIFTY 50, in points.
    pub group: Option<f64>,
}

/// Every stock's last bars, kept as the days go by, and the breadth counted from them.
#[derive(Default)]
pub struct Tracker {
    bars: HashMap<usize, VecDeque<Bar>>,
    pub breadth: Vec<BreadthDay>,
}

impl Tracker {
    /// One day's bars, a stock's key with each: kept, and the day's breadth counted.
    pub fn add_day(&mut self, day: i64, bars: &[(usize, Bar)]) {
        let mut b = BreadthDay { day, ..Default::default() };
        for &(key, bar) in bars {
            let kept = self.bars.entry(key).or_default();
            kept.push_back(bar);
            if kept.len() > KEPT {
                kept.pop_front();
            }
            let s = kept.make_contiguous();
            if !liquid(s) || s.len() < 2 {
                continue;
            }
            let n = s.len();
            let (c, prev) = (bar.close, s[n - 2].close);
            b.stocks += 1;
            b.advancing += u32::from(c > prev);
            b.declining += u32::from(c < prev);
            b.up4 += u32::from(c >= prev * 1.04);
            b.down4 += u32::from(c <= prev * 0.96);
            if n > 65 {
                let q = s[n - 66].close;
                b.up25q += u32::from(c >= q * 1.25);
                b.down25q += u32::from(c <= q * 0.75);
            }
            if n > 34 {
                let m = s[n - 35].close;
                b.up13x34 += u32::from(c >= m * 1.13);
                b.down13x34 += u32::from(c <= m * 0.87);
            }
            if let Some(a) = sma(s, 20, 0) {
                b.of20 += 1;
                b.above20 += u32::from(c > a);
            }
            if let Some(a) = sma(s, 50, 0) {
                b.of50 += 1;
                b.above50 += u32::from(c > a);
            }
            if let Some(a) = sma(s, 200, 0) {
                b.of200 += 1;
                b.above200 += u32::from(c > a);
            }
            if n > YEAR {
                let before = &s[n - YEAR..n - 1];
                b.highs += u32::from(bar.high > before.iter().map(|x| x.high).fold(f64::MIN, f64::max));
                b.lows += u32::from(bar.low < before.iter().map(|x| x.low).fold(f64::MAX, f64::min));
                let year = &s[n - YEAR..];
                b.of52 += 1;
                b.near_high += u32::from(c >= highest(year) * 0.8);
                b.near_low += u32::from(c <= lowest(year) * 1.2);
            }
        }
        if b.stocks > 0 {
            self.breadth.push(b);
        }
    }

    /// A stock's bars, oldest first, if it traded on `day`.
    pub fn bars_on(&mut self, key: usize, day: i64) -> Option<&[Bar]> {
        let kept = self.bars.get_mut(&key)?;
        (kept.back()?.day == day).then(|| &*kept.make_contiguous())
    }
}

/// Liquid enough to count: see the module's head.
fn liquid(s: &[Bar]) -> bool {
    let n = s.len();
    let Some(last) = s.last() else { return false };
    let from = n.saturating_sub(20);
    let turnover = s[from..].iter().map(|b| b.close * b.volume).sum::<f64>() / (n - from) as f64;
    last.close >= MIN_PRICE && turnover >= MIN_TURNOVER
}

/// The average close of `len` days ending `back` days before the last.
fn sma(s: &[Bar], len: usize, back: usize) -> Option<f64> {
    let end = s.len().checked_sub(back)?;
    let start = end.checked_sub(len)?;
    Some(s[start..end].iter().map(|b| b.close).sum::<f64>() / len as f64)
}

/// The average volume of the `len` days before the last.
fn avg_volume(s: &[Bar], len: usize) -> Option<f64> {
    let end = s.len().checked_sub(1)?;
    let start = end.checked_sub(len)?;
    Some(s[start..end].iter().map(|b| b.volume).sum::<f64>() / len as f64)
}

fn highest(s: &[Bar]) -> f64 {
    s.iter().map(|b| b.high).fold(f64::MIN, f64::max)
}

fn lowest(s: &[Bar]) -> f64 {
    s.iter().map(|b| b.low).fold(f64::MAX, f64::min)
}

/// Wilder's 14-day RSI over what is kept.
fn rsi(s: &[Bar]) -> Option<f64> {
    if s.len() < 30 {
        return None;
    }
    let (mut up, mut down) = (0.0, 0.0);
    for w in s[..15].windows(2) {
        let d = w[1].close - w[0].close;
        if d > 0.0 { up += d } else { down -= d }
    }
    let (mut up, mut down) = (up / 14.0, down / 14.0);
    for w in s[14..].windows(2) {
        let d = w[1].close - w[0].close;
        up = (up * 13.0 + d.max(0.0)) / 14.0;
        down = (down * 13.0 + (-d).max(0.0)) / 14.0;
    }
    Some(if down == 0.0 { 100.0 } else { 100.0 - 100.0 / (1.0 + up / down) })
}

/// The year's weighted performance, as relative-strength ratings rank it: the
/// last quarter counted twice.
fn rs_score(s: &[Bar]) -> Option<f64> {
    let n = s.len();
    if n <= YEAR {
        return None;
    }
    let c = s[n - 1].close;
    let at = |back: usize| s[n - 1 - back].close;
    Some(0.4 * c / at(63) + 0.2 * c / at(126) + 0.2 * c / at(189) + 0.2 * c / at(252))
}

/// Minervini's trend template, the RS rating aside: price above a rising 200-day
/// average, the 50 above the 150 above the 200, 30% above the year's low and
/// within 25% of its high.
fn trend_template(s: &[Bar]) -> bool {
    let n = s.len();
    let (Some(a50), Some(a150), Some(a200), Some(a200_then)) = (sma(s, 50, 0), sma(s, 150, 0), sma(s, 200, 0), sma(s, 200, 22)) else { return false };
    if n < YEAR {
        return false;
    }
    let c = s[n - 1].close;
    let year = &s[n - YEAR..];
    c > a150 && c > a200 && a150 > a200 && a200 > a200_then && a50 > a150 && a50 > a200 && c > a50 && c >= 1.3 * lowest(year) && c >= 0.75 * highest(year)
}

/// A flag: a pole that rose `gain` or more in at most `pole_most` days to its
/// high, then `flag` days (between its bounds) since that high, none falling
/// more than `depth` below it, quieter than the pole, closing in the flag's
/// upper half. The pole's gain, the flag's days and its depth.
fn flag(s: &[Bar], gain: f64, pole_most: usize, flag_days: (usize, usize), depth: f64) -> Option<(f64, usize, f64)> {
    let n = s.len();
    let window = flag_days.1 + 1;
    if n < pole_most + window + 1 {
        return None;
    }
    // The high the flag hangs from: the highest within the flag's longest reach, not today.
    let (top, &top_bar) = s[n - window..n - 1].iter().enumerate().max_by(|a, b| a.1.high.total_cmp(&b.1.high)).map(|(i, b)| (n - window + i, b))?;
    let days = n - 1 - top;
    if days < flag_days.0 {
        return None;
    }
    let pole = &s[top - pole_most..=top];
    let low = lowest(pole);
    let rise = top_bar.high / low - 1.0;
    let flag = &s[top + 1..];
    let floor = lowest(flag);
    let fall = 1.0 - floor / top_bar.high;
    let quiet = flag.iter().map(|b| b.volume).sum::<f64>() / flag.len() as f64 <= pole.iter().map(|b| b.volume).sum::<f64>() / pole.len() as f64;
    let upper = s[n - 1].close >= floor + 0.5 * (top_bar.high - floor);
    (rise >= gain && fall <= depth && quiet && upper && s[n - 1].close <= top_bar.high).then_some((rise, days, fall))
}

/// The longest stretch of the last 25 to 60 days whose range is 15% or less of its high: weeks and depth.
fn flat_base(s: &[Bar]) -> Option<(usize, f64)> {
    let n = s.len();
    let mut best = None;
    for len in 25..=60.min(n) {
        let part = &s[n - len..];
        let depth = 1.0 - lowest(part) / highest(part);
        if depth <= 0.15 {
            best = Some((len, depth));
        }
    }
    best
}

/// A screen's rule: whether a stock passes, its sort key (larger first) and its note.
type Rule = fn(&Ctx) -> Option<(f64, String)>;

/// What every rule reads of a stock.
struct Ctx<'a> {
    s: &'a [Bar],
    rs: Option<u8>,
    /// NIFTY 50's close by day, where the server has it.
    bench: Option<&'a HashMap<i64, f64>>,
    delivery: &'a [(i64, f64, f64)],
    fin: Option<&'a crate::financials::Fundamentals>,
}

impl Ctx<'_> {
    fn last(&self) -> Bar {
        self.s[self.s.len() - 1]
    }
    fn prev(&self) -> Bar {
        self.s[self.s.len() - 2]
    }
    fn change(&self) -> f64 {
        (self.last().close / self.prev().close - 1.0) * 100.0
    }
    fn vol_ratio(&self, len: usize) -> Option<f64> {
        avg_volume(self.s, len).filter(|a| *a > 0.0).map(|a| self.last().volume / a)
    }
    fn ti65(&self) -> Option<f64> {
        Some(sma(self.s, 7, 0)? / sma(self.s, 65, 0)?)
    }
    fn nr7(&self) -> bool {
        let n = self.s.len();
        n >= 7 && {
            let r = |b: &Bar| b.high - b.low;
            let today = r(&self.last());
            self.s[n - 7..n - 1].iter().all(|b| today < r(b))
        }
    }
    fn inside(&self) -> bool {
        let (l, p) = (self.last(), self.prev());
        l.high <= p.high && l.low >= p.low
    }
    /// The last day's delivery, if it is the last bar's: percent and shares.
    fn delivered(&self) -> Option<(f64, f64)> {
        let &(day, pct, qty) = self.delivery.last()?;
        (day == self.last().day).then_some((pct, qty))
    }

    /// The average shares delivered over the `n` days before the last that have them.
    fn delivered_avg(&self, n: usize) -> Option<f64> {
        let before = &self.delivery[..self.delivery.len().checked_sub(1)?];
        let part = &before[before.len().saturating_sub(n)..];
        (part.len() * 2 >= n).then(|| part.iter().map(|d| d.2).sum::<f64>() / part.len() as f64)
    }

    /// The stock's RS line against NIFTY 50 (its close over NIFTY's), on the days both have, oldest first.
    fn rs_line(&self) -> Option<Vec<f64>> {
        let bench = self.bench?;
        let line: Vec<f64> = self.s.iter().filter_map(|b| bench.get(&b.day).filter(|n| **n > 0.0).map(|n| b.close / n)).collect();
        (line.len() > YEAR && self.s.last().is_some_and(|b| bench.contains_key(&b.day))).then_some(line)
    }

    /// The stock's return less NIFTY's over `back` trading days, in percentage points.
    fn vs_nifty(&self, back: usize) -> Option<f64> {
        let bench = self.bench?;
        let n = self.s.len();
        let (now, then) = (self.s.last()?, self.s.get(n.checked_sub(back + 1)?)?);
        let (bn, bt) = (bench.get(&now.day)?, bench.get(&then.day)?);
        Some(((now.close / then.close) - (bn / bt)) * 100.0)
    }

    fn template_rs(&self) -> bool {
        trend_template(self.s) && self.rs.is_some_and(|r| r >= 70)
    }
}

fn price(v: f64) -> String {
    format!("{v:.2}")
}

const RULES: &[(&str, &str, &str, &str, Rule)] = &[
    ("vol25-above-50", "Yours", "Volume 2.5× · above 50-day", "Volume at least 2.5 times its 50-day average, closing above the 50-day moving average.", |c| {
        let r = c.vol_ratio(50)?;
        (r >= 2.5 && c.last().close > sma(c.s, 50, 0)?).then(|| (r, format!("{r:.1}× volume")))
    }),
    ("burst4", "Stockbee", "4% breakout (momentum burst)", "Up 4% or more on the day, on more volume than the day before (100,000 shares at least), closing in the top 30% of the day's range.", |c| {
        let (l, p) = (c.last(), c.prev());
        let top = l.high == l.low || (l.close - l.low) / (l.high - l.low) >= 0.7;
        (l.close >= p.close * 1.04 && l.volume > p.volume && l.volume >= 100_000.0 && top).then(|| (c.change(), format!("+{:.1}%", c.change())))
    }),
    ("burst4-down", "Stockbee", "4% breakdown", "Down 4% or more on the day, on more volume than the day before (100,000 shares at least).", |c| {
        let (l, p) = (c.last(), c.prev());
        (l.close <= p.close * 0.96 && l.volume > p.volume && l.volume >= 100_000.0).then(|| (-c.change(), format!("{:.1}%", c.change())))
    }),
    ("episodic-pivot", "Stockbee", "Episodic pivot", "Opened 8% or more above the day before's close, on at least 3 times its 50-day average volume: a gap on news.", |c| {
        let r = c.vol_ratio(50)?;
        let gap = (c.last().open / c.prev().close - 1.0) * 100.0;
        (gap >= 8.0 && r >= 3.0).then(|| (r, format!("gap +{gap:.1}%, {r:.1}× volume")))
    }),
    ("ti65", "Stockbee", "TI65 strong trend", "The 7-day average close at least 5% above the 65-day average (TI65 ≥ 1.05): stocks in a strong uptrend.", |c| {
        let t = c.ti65()?;
        (t >= 1.05).then(|| (t, format!("TI65 {t:.2}")))
    }),
    ("anticipation", "Stockbee", "Anticipation", "In a strong trend (TI65 ≥ 1.05), a quiet day within 1% of the last close, its range the narrowest in 7 days or inside the day before, within 10% of the 20-day high: set up for the next burst.", |c| {
        let t = c.ti65()?;
        let n = c.s.len();
        let near = c.last().close >= 0.9 * highest(&c.s[n.saturating_sub(20)..]);
        (t >= 1.05 && c.change().abs() <= 1.0 && (c.nr7() || c.inside()) && near).then(|| (t, format!("TI65 {t:.2}{}", if c.nr7() { ", NR7" } else { ", inside day" })))
    }),
    ("trend-template", "Minervini", "Trend template", "Minervini's trend template: price above the 150- and 200-day averages, the 200-day rising for a month, the 50-day above both, price above the 50-day, 30% above the 52-week low and within 25% of the high, RS rating 70 or more.", |c| {
        let rs = c.rs.filter(|_| c.template_rs())?;
        Some((f64::from(rs), format!("RS {rs}")))
    }),
    ("vcp", "Minervini", "VCP (volatility contraction)", "Trend template stocks whose last 45 days tightened in three steps, each 15-day range narrower than the one before, the last 10% or less, volume drying up (10-day average below 80% of the 50-day), within 5% of the base's high: the pivot.", |c| {
        let n = c.s.len();
        if !c.template_rs() || n < 60 {
            return None;
        }
        let range = |p: &[Bar]| 1.0 - lowest(p) / highest(p);
        let (a, b, d) = (range(&c.s[n - 45..n - 30]), range(&c.s[n - 30..n - 15]), range(&c.s[n - 15..]));
        let quiet = c.s[n - 10..].iter().map(|x| x.volume).sum::<f64>() / 10.0 <= 0.8 * avg_volume(c.s, 50)?;
        let pivot = highest(&c.s[n - 45..]);
        (a > b && b > d && d <= 0.10 && quiet && c.last().close >= 0.95 * pivot).then(|| (-d, format!("pivot {}, last range {:.1}%", price(pivot), d * 100.0)))
    }),
    ("pivot-breakout", "Minervini", "Pivot breakout", "Trend template stocks closing above their highest high of the 20 days before, on volume at least 40% above the 50-day average.", |c| {
        let n = c.s.len();
        let r = c.vol_ratio(50)?;
        let pivot = highest(&c.s[n - 21..n - 1]);
        (c.template_rs() && c.last().close > pivot && r >= 1.4).then(|| (r, format!("over {} on {r:.1}× volume", price(pivot))))
    }),
    ("htf", "Minervini", "High tight flag", "Up 90% or more within 8 weeks to a high, then 10 to 25 days of flag no more than 25% deep, on less volume than the run, closing in the flag's upper half.", |c| {
        let (rise, days, fall) = flag(c.s, 0.9, 40, (10, 25), 0.25)?;
        Some((rise, format!("pole +{:.0}%, flag {days}d, -{:.0}%", rise * 100.0, fall * 100.0)))
    }),
    ("bull-flag", "Minervini", "Bull flag", "Up 20% or more within 5 weeks to a high, then 3 to 15 days of flag no more than 12% deep, on less volume than the run, closing in the flag's upper half.", |c| {
        let (rise, days, fall) = flag(c.s, 0.2, 25, (3, 15), 0.12)?;
        Some((rise, format!("pole +{:.0}%, flag {days}d, -{:.0}%", rise * 100.0, fall * 100.0)))
    }),
    ("flat-base", "Minervini", "Flat base", "In an uptrend (above the 200-day average, the 50-day above the 200-day), 5 to 12 weeks moving within 15% of the base's high, closing within 5% of it.", |c| {
        let (len, depth) = flat_base(c.s)?;
        let n = c.s.len();
        let up = c.last().close > sma(c.s, 200, 0)? && sma(c.s, 50, 0)? > sma(c.s, 200, 0)?;
        let near = c.last().close >= 0.95 * highest(&c.s[n - len..]);
        (up && near).then(|| (len as f64, format!("{} weeks, {:.0}% deep", len / 5, depth * 100.0)))
    }),
    ("tight-range", "Minervini", "Tight range", "The last 10 days within 6% of their high, above the 50-day average: coiling.", |c| {
        let n = c.s.len();
        let part = &c.s[n.checked_sub(10)?..];
        let depth = 1.0 - lowest(part) / highest(part);
        (depth <= 0.06 && c.last().close > sma(c.s, 50, 0)?).then(|| (-depth, format!("{:.1}% range", depth * 100.0)))
    }),
    ("pocket-pivot", "Minervini", "Pocket pivot", "An up day above the 50-day average on more volume than any down day of the 10 days before.", |c| {
        let n = c.s.len();
        let downs = c.s[n.checked_sub(11)?..n - 1].windows(2).filter(|w| w[1].close < w[0].close).map(|w| w[1].volume).fold(0.0, f64::max);
        let r = c.vol_ratio(50)?;
        (c.last().close > c.prev().close && c.last().volume > downs && c.last().close > sma(c.s, 50, 0)?).then(|| (r, format!("{r:.1}× volume")))
    }),
    ("strongest-vs-nifty", "Relative strength", "Strongest vs NIFTY", "Beating NIFTY 50 the most: the stock's return less NIFTY's over 3 months (half the weight), 6 months (30%) and a year (20%), above zero.", |c| {
        let (q, h, y) = (c.vs_nifty(63)?, c.vs_nifty(126)?, c.vs_nifty(252)?);
        let score = 0.5 * q + 0.3 * h + 0.2 * y;
        (score > 0.0).then(|| (score, format!("{q:+.0} / {h:+.0} / {y:+.0} pts vs NIFTY (3M/6M/1Y)")))
    }),
    ("rs-new-high", "Relative strength", "RS line at a new high", "The stock's RS line against NIFTY 50 (its close over NIFTY's) at its highest of the last 52 weeks: leading the market.", |c| {
        let line = c.rs_line()?;
        let n = line.len();
        let top = line[n - YEAR..n - 1].iter().copied().fold(f64::MIN, f64::max);
        (line[n - 1] > top).then(|| (c.vs_nifty(63).unwrap_or(0.0), format!("{:+.0} pts vs NIFTY (3M)", c.vs_nifty(63).unwrap_or(0.0))))
    }),
    ("rs-leads-price", "Relative strength", "RS line leads price", "The RS line against NIFTY 50 at a 52-week high while the price is still more than 5% under its own 52-week high: strength showing before the breakout, as Minervini and IBD watch for.", |c| {
        let line = c.rs_line()?;
        let n = line.len();
        let top = line[n - YEAR..n - 1].iter().copied().fold(f64::MIN, f64::max);
        let s = c.s.len();
        let high = highest(&c.s[s.saturating_sub(YEAR)..]);
        let off = (c.last().close / high - 1.0) * 100.0;
        (line[n - 1] > top && off < -5.0).then(|| (off, format!("price {off:.0}% under its high")))
    }),
    ("high-delivery-up", "Delivery", "High delivery, price up", "60% or more of the day's volume taken as delivery, up 2% or more, on at least 1.5 times the 50-day average volume: buyers taking the shares home.", |c| {
        let (pct, _) = c.delivered()?;
        let r = c.vol_ratio(50)?;
        (pct >= 60.0 && c.change() >= 2.0 && r >= 1.5).then(|| (pct, format!("{pct:.0}% delivered, {r:.1}× volume")))
    }),
    ("delivery-spike", "Delivery", "Delivery spike", "Shares delivered at least 3 times their average of the 20 days before, on an up day.", |c| {
        let (pct, qty) = c.delivered()?;
        let ratio = qty / c.delivered_avg(20).filter(|a| *a > 0.0)?;
        (ratio >= 3.0 && c.change() > 0.0).then(|| (ratio, format!("{ratio:.1}× delivery, {pct:.0}% delivered")))
    }),
    ("vol-spike", "Classic", "Volume spike", "Volume at least twice its 20-day average.", |c| {
        let r = c.vol_ratio(20)?;
        (r >= 2.0).then(|| (r, format!("{r:.1}× volume")))
    }),
    ("high52", "Classic", "52-week high", "A high above every high of the 52 weeks before.", |c| {
        let n = c.s.len();
        (n > YEAR && c.last().high > highest(&c.s[n - YEAR..n - 1])).then(|| (c.change(), String::new()))
    }),
    ("low52", "Classic", "52-week low", "A low below every low of the 52 weeks before.", |c| {
        let n = c.s.len();
        (n > YEAR && c.last().low < lowest(&c.s[n - YEAR..n - 1])).then(|| (-c.change(), String::new()))
    }),
    ("breakout20", "Classic", "20-day breakout", "A close above the highest high of the 20 days before.", |c| {
        let n = c.s.len();
        let top = highest(&c.s[n.checked_sub(21)?..n - 1]);
        (c.last().close > top).then(|| (c.change(), format!("over {}", price(top))))
    }),
    ("breakout50", "Classic", "50-day breakout", "A close above the highest high of the 50 days before.", |c| {
        let n = c.s.len();
        let top = highest(&c.s[n.checked_sub(51)?..n - 1]);
        (c.last().close > top).then(|| (c.change(), format!("over {}", price(top))))
    }),
    ("golden-cross", "Classic", "Golden cross", "The 50-day average crossed above the 200-day average today.", |c| {
        (sma(c.s, 50, 0)? > sma(c.s, 200, 0)? && sma(c.s, 50, 1)? <= sma(c.s, 200, 1)?).then(|| (c.change(), String::new()))
    }),
    ("death-cross", "Classic", "Death cross", "The 50-day average crossed below the 200-day average today.", |c| {
        (sma(c.s, 50, 0)? < sma(c.s, 200, 0)? && sma(c.s, 50, 1)? >= sma(c.s, 200, 1)?).then(|| (-c.change(), String::new()))
    }),
    ("rsi-oversold", "Classic", "RSI oversold", "14-day RSI below 30.", |c| {
        let r = rsi(c.s)?;
        (r < 30.0).then(|| (-r, format!("RSI {r:.1}")))
    }),
    ("rsi-overbought", "Classic", "RSI overbought", "14-day RSI above 70.", |c| {
        let r = rsi(c.s)?;
        (r > 70.0).then(|| (r, format!("RSI {r:.1}")))
    }),
    ("near-200", "Classic", "Near a rising 200-day", "Within 2% of a 200-day average that is higher than a month ago: a pullback to support.", |c| {
        let a = sma(c.s, 200, 0)?;
        let off = (c.last().close / a - 1.0) * 100.0;
        (off.abs() <= 2.0 && a > sma(c.s, 200, 22)?).then(|| (-off.abs(), format!("{off:+.1}% from the 200-day")))
    }),
    ("gap-up", "Classic", "Gap up", "Opened 3% or more above the day before's close.", |c| {
        let gap = (c.last().open / c.prev().close - 1.0) * 100.0;
        (gap >= 3.0).then(|| (gap, format!("gap +{gap:.1}%")))
    }),
    ("gap-down", "Classic", "Gap down", "Opened 3% or more below the day before's close.", |c| {
        let gap = (c.last().open / c.prev().close - 1.0) * 100.0;
        (gap <= -3.0).then(|| (-gap, format!("gap {gap:.1}%")))
    }),
    ("gainers", "Classic", "Top gainers", "The day's 50 largest rises.", |c| (c.change() > 0.0).then(|| (c.change(), String::new()))),
    ("losers", "Classic", "Top losers", "The day's 50 largest falls.", |c| (c.change() < 0.0).then(|| (-c.change(), String::new()))),
    ("inside-day", "Classic", "Inside day", "The day's range inside the day before's.", |c| c.inside().then(|| (c.ti65().unwrap_or(0.0), String::new()))),
    ("nr7", "Classic", "NR7", "The narrowest range of the last 7 days.", |c| c.nr7().then(|| (c.ti65().unwrap_or(0.0), String::new()))),
    // Growth: the company's own figures (screener.in's page, financials.rs), its price as well where it says so.
    ("earnings-growth", "Growth", "Earnings growth", "The latest quarter's net profit up 25% or more on the same quarter a year before, and sales up 15% or more.", |c| {
        let f = c.fin?;
        let (p, sa) = (f.profit_yoy?, f.sales_yoy?);
        (p >= 25.0 && sa >= 15.0).then(|| (p, format!("Profit {p:+.0}% · Sales {sa:+.0}% ({})", f.quarter)))
    }),
    ("earnings-acceleration", "Growth", "Earnings acceleration", "Profit growth (on the same quarter a year before) rising three quarters running, and positive: the quarters are getting better faster.", |c| {
        let f = c.fin?;
        let (a, b, d) = (f.profit_yoy?, f.profit_yoy_prev?, f.profit_yoy_prev2?);
        (a > b && b > d && a > 0.0).then(|| (a - d, format!("Profit YoY {d:+.0}% → {b:+.0}% → {a:+.0}%")))
    }),
    ("growth-leaders", "Growth", "Growth leaders (CAN SLIM)", "Profit up 25% or more on a year before, RS rating 80 or more, above the 50-day and within 15% of the year's high: the best businesses the market is already buying.", |c| {
        let f = c.fin?;
        let p = f.profit_yoy?;
        let rs = c.rs?;
        let off = (1.0 - c.last().close / highest(&c.s[c.s.len().saturating_sub(YEAR)..])) * 100.0;
        (p >= 25.0 && rs >= 80 && off <= 15.0 && c.last().close > sma(c.s, 50, 0)?).then(|| (f64::from(rs) + p.min(200.0) / 10.0, format!("Profit {p:+.0}% · RS {rs} · {off:.0}% off high")))
    }),
    ("quality", "Growth", "Quality compounders", "ROE and ROCE 18% or more, debt under half of equity, above a rising 200-day: strong businesses in an uptrend.", |c| {
        let f = c.fin?;
        let (roe, roce) = (f.roe?, f.roce?);
        let a = sma(c.s, 200, 0)?;
        (roe >= 18.0 && roce >= 18.0 && f.debt_equity.is_none_or(|d| d < 0.5) && c.last().close > a && a > sma(c.s, 200, 22)?).then(|| (roce, format!("ROE {roe:.0}% · ROCE {roce:.0}%{}", f.debt_equity.map_or(String::new(), |d| format!(" · D/E {d:.2}")))))
    }),
    ("turnaround", "Growth", "Turnaround", "A profit this quarter after a loss in the same quarter a year before.", |c| {
        let f = c.fin?;
        let (now, then) = (f.profit?, f.profit_year_ago?);
        (now > 0.0 && then < 0.0).then(|| (now - then, format!("Net profit {then:.0} → {now:.0} Cr ({})", f.quarter)))
    }),
];

/// Screens that say nothing for buying: left out of the Top Picks' count.
const BEARISH: &[&str] = &["burst4-down", "gap-down", "losers", "rsi-overbought", "rsi-oversold", "low52", "death-cross"];

/// The 14-day average true range.
fn atr(s: &[Bar]) -> Option<f64> {
    let n = s.len();
    (n > 15).then(|| s[n - 15..].windows(2).map(|w| (w[1].high - w[1].low).max((w[1].high - w[0].close).abs()).max((w[1].low - w[0].close).abs())).sum::<f64>() / 14.0)
}

/// The average daily range, (high / low − 1) in percent, of the `len` days ending `back` days before the last.
fn adr(s: &[Bar], len: usize, back: usize) -> Option<f64> {
    let end = s.len().checked_sub(back)?;
    let start = end.checked_sub(len)?;
    let part = &s[start..end];
    Some(part.iter().filter(|b| b.low > 0.0).map(|b| (b.high / b.low - 1.0) * 100.0).sum::<f64>() / len as f64)
}

/// Top Picks: the liquid stocks in an uptrend with RS 70 or more, within 25% of
/// the year's high and not shrinking (where their figures are known), scored out
/// of 100 and the best 15 kept, each with its parts, its setup and a stop.
///
/// - RS (25): the rating above 70.
/// - Earnings (25): the quarter's profit and sales growth on a year before, its
///   acceleration, ROE and ROCE. None for a company whose page is not read yet.
/// - Setup (20): how near the year's high, and how much the daily range has
///   tightened (the last 10 days' against the 50 before).
/// - Demand (15): volume on up days against down days over 20, delivery above
///   its average, the day's volume.
/// - Sector (10): its industry's three months against NIFTY.
/// - Screens (5): a point for each other buying screen it is in.
fn top_picks(usable: &[&Listed<'_>], rs: &HashMap<usize, u8>, bench: Option<&HashMap<i64, f64>>, screens: &[Screen]) -> Screen {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for sc in screens.iter().filter(|sc| !BEARISH.contains(&sc.id) && !matches!(sc.id, "gainers" | "inside-day" | "nr7")) {
        for h in &sc.hits {
            *seen.entry(h.market.as_str()).or_default() += 1;
        }
    }
    let clamp = |v: f64, most: f64| v.clamp(0.0, most);
    let mut picks: Vec<(f64, Hit)> = usable
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let c = Ctx { s: s.bars, rs: rs.get(&i).copied(), bench, delivery: &s.delivery, fin: s.fin.as_ref() };
            let b = c.s;
            let last = c.last();
            let rating = c.rs?;
            let (a20, a50) = (sma(b, 20, 0)?, sma(b, 50, 0)?);
            let a200 = sma(b, 200, 0);
            let high = highest(&b[b.len().saturating_sub(YEAR)..]);
            let off = (1.0 - last.close / high) * 100.0;
            // The gates: a leader in an uptrend, near its highs, its business not shrinking.
            if rating < 70 || last.close < a50 || a200.is_some_and(|a| a50 < a) || off > 25.0 {
                return None;
            }
            if let Some(f) = &c.fin {
                if f.profit_yoy.is_some_and(|p| p < 0.0) || f.sales_yoy.is_some_and(|v| v < 0.0) {
                    return None;
                }
            }
            let p_rs = clamp((f64::from(rating) - 70.0) / 29.0 * 25.0, 25.0);
            let (p_earn, why) = match &c.fin {
                Some(f) => {
                    let mut e = clamp(f.profit_yoy.unwrap_or(0.0) / 100.0 * 10.0, 10.0) + clamp(f.sales_yoy.unwrap_or(0.0) / 50.0 * 6.0, 6.0);
                    if f.profit_yoy.zip(f.profit_yoy_prev).is_some_and(|(a, b)| a > b) {
                        e += 4.0;
                    }
                    if f.roe.is_some_and(|r| r >= 15.0) {
                        e += 2.5;
                    }
                    if f.roce.is_some_and(|r| r >= 15.0) {
                        e += 2.5;
                    }
                    let g = |v: Option<f64>| v.map_or("–".to_string(), |v| format!("{v:+.0}%"));
                    (e, format!("Profit {} · Sales {} ({}){}", g(f.profit_yoy), g(f.sales_yoy), f.quarter, f.roce.map_or(String::new(), |r| format!(" · ROCE {r:.0}%"))))
                }
                None => (0.0, "Financials not read yet: scored on price alone".to_string()),
            };
            let tight = adr(b, 10, 0).zip(adr(b, 50, 10)).filter(|(_, then)| *then > 0.0).map(|(now, then)| now / then);
            let p_setup = clamp((25.0 - off) / 25.0 * 10.0, 10.0) + tight.map_or(0.0, |t| clamp((1.0 - t) * 20.0, 10.0));
            let from = b.len().saturating_sub(21);
            let (mut up, mut down) = (0.0, 0.0);
            for w in b[from..].windows(2) {
                if w[1].close >= w[0].close { up += w[1].volume } else { down += w[1].volume }
            }
            let ud = if down > 0.0 { up / down } else { 2.0 };
            let mut p_demand = clamp((ud - 1.0) * 8.0, 8.0);
            if let (Some((pct, _)), Some(avg)) = (c.delivered(), {
                let part = &c.delivery[c.delivery.len().saturating_sub(21)..c.delivery.len().saturating_sub(1)];
                (!part.is_empty()).then(|| part.iter().map(|d| d.1).sum::<f64>() / part.len() as f64)
            }) {
                if pct >= avg * 1.2 {
                    p_demand += 4.0;
                }
            }
            if c.vol_ratio(50).is_some_and(|r| r >= 1.5) && c.change() > 0.0 {
                p_demand += 3.0;
            }
            let p_sector = s.group.map_or(5.0, |g| clamp(5.0 + g / 2.0, 10.0));
            let n_seen = seen.get(s.market.as_str()).copied().unwrap_or(0) as f64;
            let p_screens = clamp(n_seen, 5.0);
            let score = p_rs + p_earn + p_setup + p_demand + p_sector + p_screens;
            // The setup: a burst under way or coiled for one, a breakout near, or a pullback to buy.
            let mut tags = Vec::new();
            let high20 = highest(&b[b.len().saturating_sub(20)..]);
            if (c.change() >= 4.0 && last.volume > c.prev().volume) || ((c.nr7() || c.inside()) && last.close > a20 && last.close >= high20 * 0.95) {
                tags.push("Burst".to_string());
            }
            if off <= 5.0 && tight.is_some_and(|t| t < 0.8) {
                tags.push("Breakout-ready".to_string());
            }
            if (last.close / a20 - 1.0).abs() <= 0.03 && last.close < high20 * 0.95 {
                tags.push("Pullback".to_string());
            }
            let low5 = b[b.len().saturating_sub(5)..].iter().map(|x| x.low).fold(f64::MAX, f64::min);
            let stop = atr(b).map_or(low5, |a| low5.max(last.close - 1.5 * a)).min(last.close * 0.99);
            let risk = (1.0 - stop / last.close) * 100.0;
            let parts = vec![("RS".to_string(), p_rs, 25.0), ("Earnings".to_string(), p_earn, 25.0), ("Setup".to_string(), p_setup, 20.0), ("Demand".to_string(), p_demand, 15.0), ("Sector".to_string(), p_sector, 10.0), ("Screens".to_string(), p_screens, 5.0)];
            let round = |v: f64| (v * 10.0).round() / 10.0;
            Some((
                score,
                Hit {
                    market: s.market.clone(),
                    ticker: s.ticker.clone(),
                    name: s.name.clone(),
                    close: last.close,
                    change: c.change(),
                    volume: last.volume,
                    vol_ratio: c.vol_ratio(50).unwrap_or(0.0),
                    rs: c.rs,
                    note: format!("Score {:.0}{}", score, if tags.is_empty() { String::new() } else { format!(" · {}", tags.join(", ")) }),
                    sector: crate::sectors::Map::get().class_of(&s.ticker).sector,
                    pick: Some(Pick { score: round(score), parts: parts.into_iter().map(|(n, v, m)| (n, round(v), m)).collect(), tags, stop: (stop * 100.0).round() / 100.0, risk: round(risk), why }),
                },
            ))
        })
        .collect();
    picks.sort_by(|a, b| b.0.total_cmp(&a.0));
    // The market, from NIFTY 50: above its 50 and 200-day averages, or not.
    let market = bench.and_then(|bench| {
        let mut days: Vec<(&i64, &f64)> = bench.iter().collect();
        days.sort_by_key(|d| *d.0);
        let closes: Vec<f64> = days.iter().map(|d| *d.1).collect();
        let n = closes.len();
        let avg = |len: usize| (n >= len).then(|| closes[n - len..].iter().sum::<f64>() / len as f64);
        let (a50, a200) = (avg(50)?, avg(200)?);
        let last = closes[n - 1];
        Some(match (last > a50, last > a200) {
            (true, true) => format!("NIFTY above its 50 and 200-day averages: a market for buying breakouts."),
            (false, true) => format!("NIFTY under its 50-day, above its 200-day: be choosy, smaller size."),
            (true, false) => format!("NIFTY above its 50-day but under its 200-day: a bounce in a downtrend, careful."),
            (false, false) => format!("NIFTY under its 50 and 200-day averages: most breakouts fail now; little or no buying."),
        })
    });
    Screen {
        id: "top-picks",
        group: "Best",
        name: "Top Picks",
        about: "The best 15 of the day: liquid NSE stocks in an uptrend (above the 50-day, the 50 above the 200), RS 70 or more, within 25% of the year's high and not shrinking, scored out of 100 on RS (25), earnings growth and quality (25), setup — near the high and tightening (20), demand — up-day volume and delivery (15), sector strength (10) and the other buying screens it is in (5). Tags: Burst (a 4% day or coiled near the 20-day high, for 3–6 day trades), Breakout-ready (within 5% of the high and tight), Pullback (back at the 20-day in an uptrend). A shortlist to check, not advice.",
        hits: picks.into_iter().take(15).map(|(_, h)| h).collect(),
        market,
    }
}

/// Top Picks as a build's log line names them: the tickers in order, and an
/// FNV-1a hash of that order (8 hex digits, the same in every build of the
/// server), so two days' lists are told apart, or seen the same, at a glance.
pub fn picks_digest(screens: &[Screen]) -> (String, Vec<&str>) {
    let tickers: Vec<&str> = screens.iter().find(|s| s.id == "top-picks").map(|s| s.hits.iter().map(|h| h.ticker.as_str()).collect()).unwrap_or_default();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for t in &tickers {
        for b in t.bytes().chain(std::iter::once(b',')) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    (format!("{:08x}", (h >> 32) as u32 ^ h as u32), tickers)
}

/// The RS rating of a score among the liquid stocks' scores, sorted: 1 to 99.
fn rate(sorted: &[f64], score: f64) -> u8 {
    let below = sorted.partition_point(|v| *v < score);
    (1 + below * 98 / sorted.len().saturating_sub(1).max(1)).min(99) as u8
}

/// The liquid stocks' RS scores, sorted, that every rating is placed among.
fn rs_scores(stocks: &[Listed<'_>]) -> Vec<f64> {
    let mut scores: Vec<f64> = stocks.iter().filter(|s| liquid(s.bars)).filter_map(|s| rs_score(s.bars)).collect();
    scores.sort_by(f64::total_cmp);
    scores
}

/// One stock's health, for a holdings view to read: where it stands against
/// its averages, its year and the market. Every stock traded on the newest
/// day, liquid or not; its RS rated among the liquid ones.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Health {
    pub market: String,
    pub close: f64,
    /// The day's change, and over a month, three, six and a year, in percent.
    pub change: f64,
    pub ret1m: Option<f64>,
    pub ret3m: Option<f64>,
    pub ret6m: Option<f64>,
    pub ret1y: Option<f64>,
    /// The 20-day average, for a stop under it.
    #[serde(default)]
    pub sma20: Option<f64>,
    pub sma50: Option<f64>,
    pub sma200: Option<f64>,
    /// Whether the 200-day average is higher than a month ago.
    pub rising200: Option<bool>,
    /// The highest high and lowest low of the last year, or of what is kept.
    pub high52: f64,
    pub low52: f64,
    /// The 14-day average true range.
    pub atr: Option<f64>,
    pub rs: Option<u8>,
    /// Minervini's trend template, the RS rating aside.
    pub template: bool,
    pub vol_ratio: Option<f64>,
    /// The last day's delivered share of the volume, in percent, and its 20-day average.
    pub delivery: Option<f64>,
    pub delivery_avg: Option<f64>,
    /// The average daily range over 20 days, (high / low − 1) in percent.
    pub adr: Option<f64>,
    /// NSE's price band (circuit limit) for the next day: "2", "5", "10", "20" or "No Band"; set where the stocks are built.
    pub band: Option<String>,
    /// Market capitalisation in crores of rupees (NSE's shares × the close); set where the stocks are built.
    pub mcap: Option<f64>,
    /// Its industry, sector and themes (sectors.rs), set where the stocks are built.
    #[serde(flatten)]
    pub class: crate::sectors::Class,
}

/// Every stock's health (see `Health`).
pub fn health(stocks: &[Listed<'_>]) -> Vec<Health> {
    let scores = rs_scores(stocks);
    stocks
        .iter()
        .filter(|s| s.bars.len() >= 2)
        .map(|s| {
            let b = s.bars;
            let n = b.len();
            let c = b[n - 1].close;
            let ret = |back: usize| (n > back).then(|| (c / b[n - 1 - back].close - 1.0) * 100.0);
            let year = &b[n.saturating_sub(YEAR)..];
            let atr = (n > 15).then(|| {
                b[n - 15..].windows(2).map(|w| (w[1].high - w[1].low).max((w[1].high - w[0].close).abs()).max((w[1].low - w[0].close).abs())).sum::<f64>() / 14.0
            });
            let ctx = Ctx { s: b, rs: None, bench: None, delivery: &s.delivery, fin: None };
            Health {
                market: s.market.clone(),
                close: c,
                change: ret(1).unwrap_or(0.0),
                ret1m: ret(21),
                ret3m: ret(63),
                ret6m: ret(126),
                ret1y: ret(252),
                sma20: sma(b, 20, 0),
                sma50: sma(b, 50, 0),
                sma200: sma(b, 200, 0),
                rising200: sma(b, 200, 0).zip(sma(b, 200, 22)).map(|(now, then)| now > then),
                high52: highest(year),
                low52: lowest(year),
                atr,
                rs: rs_score(b).filter(|_| !scores.is_empty()).map(|v| rate(&scores, v)),
                template: trend_template(b),
                vol_ratio: if n > 2 { ctx.vol_ratio(50.min(n - 1)) } else { None },
                class: crate::sectors::Class::default(),
                adr: (n >= 20).then(|| b[n - 20..].iter().filter(|x| x.low > 0.0).map(|x| (x.high / x.low - 1.0) * 100.0).sum::<f64>() / 20.0),
                band: None,
                mcap: None,
                delivery: ctx.delivered().map(|d| d.0),
                delivery_avg: {
                    let part = &s.delivery[s.delivery.len().saturating_sub(20)..];
                    (!part.is_empty()).then(|| part.iter().map(|d| d.1).sum::<f64>() / part.len() as f64)
                },
            }
        })
        .collect()
}

/// Every screen, run over the stocks given: those traded on the newest day;
/// `bench` NIFTY 50's close by day, for the relative-strength screens.
pub fn run(stocks: &[Listed<'_>], bench: Option<&HashMap<i64, f64>>) -> Vec<Screen> {
    let usable: Vec<&Listed<'_>> = stocks.iter().filter(|s| s.bars.len() >= 30 && liquid(s.bars)).collect();
    // RS: each stock's score's place among all scored, 1 to 99.
    let scores = rs_scores(stocks);
    let rs: HashMap<usize, u8> = usable.iter().enumerate().filter_map(|(i, s)| rs_score(s.bars).map(|v| (i, rate(&scores, v)))).collect();
    let screens = RULES
        .iter()
        .map(|&(id, group, name, about, rule)| {
            let mut hits: Vec<(f64, Hit)> = usable
                .iter()
                .enumerate()
                .filter_map(|(i, s)| {
                    let c = Ctx { s: s.bars, rs: rs.get(&i).copied(), bench, delivery: &s.delivery, fin: s.fin.as_ref() };
                    let (key, note) = rule(&c)?;
                    let last = c.last();
                    Some((
                        key,
                        Hit {
                            market: s.market.clone(),
                            ticker: s.ticker.clone(),
                            name: s.name.clone(),
                            close: last.close,
                            change: c.change(),
                            volume: last.volume,
                            vol_ratio: c.vol_ratio(50).unwrap_or(0.0),
                            rs: c.rs,
                            note,
                            sector: crate::sectors::Map::get().class_of(&s.ticker).sector,
                            pick: None,
                        },
                    ))
                })
                .collect();
            hits.sort_by(|a, b| b.0.total_cmp(&a.0));
            let most = if matches!(id, "gainers" | "losers") { 50 } else { MOST };
            Screen { id, group, name, about, hits: hits.into_iter().take(most).map(|(_, h)| h).collect(), market: None }
        })
        .collect::<Vec<_>>();
    let picks = top_picks(&usable, &rs, bench, &screens);
    let mut all = vec![picks];
    all.extend(screens);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bars from closes, each day's range 1% either side, volume `v`.
    fn bars(closes: &[f64], v: f64) -> Vec<Bar> {
        closes.iter().enumerate().map(|(i, &c)| Bar { day: i as i64, open: c, high: c * 1.01, low: c * 0.99, close: c, volume: v }).collect()
    }

    fn listed(bars: &[Bar]) -> Listed<'_> {
        Listed { market: "index:TEST_NS".into(), ticker: "TEST".into(), name: None, bars, delivery: Vec::new(), fin: None, group: None }
    }

    fn hit(screens: &[Screen], id: &str) -> bool {
        screens.iter().find(|s| s.id == id).is_some_and(|s| !s.hits.is_empty())
    }

    #[test]
    fn many_random_stocks_with_and_without_figures_never_panic() {
        // A cheap random walk, the same every run.
        let mut seed = 42u64;
        let mut rnd = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) as f64) / f64::from(u32::MAX)
        };
        let all: Vec<Vec<Bar>> = (0..300)
            .map(|k| {
                let drift = (k as f64 - 150.0) / 100_000.0;
                let mut c = 100.0 + k as f64;
                (0..260)
                    .map(|i| {
                        let o = c;
                        c *= 1.0 + drift * 20.0 + (rnd() - 0.5) * 0.012;
                        Bar { day: i, open: o, high: o.max(c) * (1.0 + rnd() * 0.01), low: o.min(c) * (1.0 - rnd() * 0.01), close: c, volume: 100_000.0 + rnd() * 900_000.0 }
                    })
                    .collect()
            })
            .collect();
        let fin = |k: usize| (k % 3 != 0).then(|| crate::financials::Fundamentals { quarter: "Sep 2026".into(), sales_yoy: Some(k as f64 % 40.0), profit_yoy: Some(k as f64 % 90.0 - 10.0), profit_yoy_prev: (k % 2 == 0).then_some(5.0), profit_yoy_prev2: None, profit: Some(1.0), profit_year_ago: Some(-1.0), roe: Some(18.0), roce: None, pe: Some(30.0), debt_equity: Some(0.2) });
        let stocks: Vec<Listed<'_>> = all
            .iter()
            .enumerate()
            .map(|(k, b)| Listed { market: format!("index:S{k}_NS"), ticker: format!("S{k}"), name: None, bars: b, delivery: if k % 5 == 0 { vec![(258, 40.0, 1.0), (259, 70.0, 2.0)] } else { Vec::new() }, fin: fin(k), group: (k % 4 != 0).then_some(k as f64 % 20.0 - 10.0) })
            .collect();
        let bench: HashMap<i64, f64> = (0..260).map(|d| (d, 100.0 + d as f64 * 0.05)).collect();
        let screens = run(&stocks, Some(&bench));
        let picks = screens.iter().find(|s| s.id == "top-picks").unwrap();
        assert!(!picks.hits.is_empty() && picks.hits.len() <= 15, "{}", picks.hits.len());
        assert!(picks.market.is_some());
        assert!(picks.hits.windows(2).all(|w| w[0].pick.as_ref().unwrap().score >= w[1].pick.as_ref().unwrap().score));
    }

    /// Top Picks over 20 trading days in a row, as each day's build runs it: how much of the
    /// list turns over a day, and how much of the picks' scores comes from the slow parts
    /// (earnings, a quarter's figures; sector, three months) against those the day moves.
    /// The owner's "the list did not change" checked: the latest bar is read, the list moves,
    /// but most of a score is slow, so a day replaces only a few of the 15.
    #[test]
    fn top_picks_follow_the_days_but_turn_over_slowly() {
        let mut seed = 7u64;
        // Uniform in [0, 1).
        let mut rnd = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        const DAYS: usize = 420;
        let all: Vec<Vec<Bar>> = (0..400)
            .map(|k| {
                let drift = (k as f64 % 40.0 - 15.0) / 20_000.0;
                let vol = 0.01 + (k % 7) as f64 * 0.004;
                let mut c = 100.0 + k as f64;
                (0..DAYS)
                    .map(|i| {
                        let o = c;
                        c *= 1.0 + drift + (rnd() - 0.5) * 2.0 * vol;
                        let v = 200_000.0 * (0.5 + rnd()) * if c > o { 1.3 } else { 1.0 };
                        Bar { day: i as i64, open: o, high: o.max(c) * (1.0 + rnd() * vol * 0.5), low: o.min(c) * (1.0 - rnd() * vol * 0.5), close: c, volume: v }
                    })
                    .collect()
            })
            .collect();
        let fin = |k: usize| (k % 3 != 0).then(|| crate::financials::Fundamentals { quarter: "Sep 2026".into(), sales_yoy: Some((k * 7 % 45) as f64), profit_yoy: Some((k * 13 % 110) as f64 - 5.0), profit_yoy_prev: Some(20.0), roe: (k % 2 == 0).then_some(18.0), roce: (k % 4 == 0).then_some(20.0), ..Default::default() });
        let mut lists: Vec<Vec<String>> = Vec::new();
        let (mut slow, mut rs, mut fast) = (0.0, 0.0, 0.0);
        for end in DAYS - 20..=DAYS {
            let stocks: Vec<Listed<'_>> = all
                .iter()
                .enumerate()
                .map(|(k, b)| Listed { market: format!("index:S{k}_NS"), ticker: format!("S{k}"), name: None, bars: &b[end.saturating_sub(KEPT)..end], delivery: Vec::new(), fin: fin(k), group: Some((k % 11) as f64 - 4.0) })
                .collect();
            let screens = run(&stocks, None);
            let picks = &screens[0];
            assert_eq!(picks.id, "top-picks");
            assert_eq!(picks.hits.len(), 15, "enough leaders every day");
            for h in &picks.hits {
                let parts = &h.pick.as_ref().unwrap().parts;
                let part = |n: &str| parts.iter().find(|p| p.0 == n).unwrap().1;
                slow += part("Earnings") + part("Sector");
                rs += part("RS");
                fast += part("Setup") + part("Demand") + part("Screens");
            }
            lists.push(picks.hits.iter().map(|h| h.ticker.clone()).collect());
        }
        let kept: Vec<usize> = lists.windows(2).map(|w| w[1].iter().filter(|t| w[0].contains(t)).count()).collect();
        let total = slow + rs + fast;
        eprintln!(
            "top 15 kept from the day before: {kept:?} (mean {:.1}); score: earnings+sector {:.0}%, RS {:.0}%, setup+demand+screens {:.0}%; the list over 20 days kept {} of its first day's",
            kept.iter().sum::<usize>() as f64 / kept.len() as f64,
            slow / total * 100.0,
            rs / total * 100.0,
            fast / total * 100.0,
            lists[0].iter().filter(|t| lists.last().unwrap().contains(t)).count()
        );
        assert!(kept.iter().any(|&k| k < 15), "the list moves with the days: {kept:?}");
        assert!(lists.first() != lists.last(), "twenty days change it");
        assert!(kept.iter().sum::<usize>() as f64 / kept.len() as f64 >= 10.0, "but a day replaces only a few: {kept:?}");
    }

    /// Only the newest bar differs, and the picks follow it: a leader that closes
    /// under its 50-day leaves, and a 5% day on volume lifts a stock's score.
    #[test]
    fn top_picks_read_the_newest_bar() {
        let closes: Vec<f64> = (0..300).map(|i| 100.0 * 1.003f64.powi(i)).collect();
        let base = bars(&closes, 200_000.0);
        let flat = bars(&vec![100.0; 300], 200_000.0);
        let run_with = |last: Bar| {
            let mut b = base.clone();
            let n = b.len();
            b[n - 1] = Bar { day: b[n - 1].day, ..last };
            let screens = run(&[Listed { market: "index:LEAD_NS".into(), ..listed(&b) }, Listed { market: "index:FLAT_NS".into(), ..listed(&flat) }], None);
            screens[0].hits.first().and_then(|h| h.pick.as_ref().map(|p| p.score))
        };
        let prev = base[base.len() - 2].close;
        let quiet = run_with(Bar { open: prev, high: prev * 1.005, low: prev * 0.995, close: prev * 1.001, volume: 200_000.0, ..base[0] }).expect("a pick on a quiet day");
        let burst = run_with(Bar { open: prev, high: prev * 1.05, low: prev, close: prev * 1.05, volume: 600_000.0, ..base[0] }).expect("a pick on a burst");
        assert!(burst > quiet, "the day's move counts: {quiet} then {burst}");
        assert_eq!(run_with(Bar { open: prev, high: prev, low: prev * 0.8, close: prev * 0.8, volume: 600_000.0, ..base[0] }), None, "a close under the 50-day leaves the list");
    }

    #[test]
    fn top_picks_score_a_growing_leader_and_skip_the_rest() {
        let mut closes: Vec<f64> = (0..300).map(|i| 100.0 * 1.004f64.powi(i)).collect();
        let last = *closes.last().unwrap() * 1.05;
        closes.push(last);
        let mut b = bars(&closes, 200_000.0);
        let n = b.len();
        b[n - 1].volume = 600_000.0;
        b[n - 1].high = last;
        let flat = bars(&vec![100.0; 301], 200_000.0);
        let fin = crate::financials::Fundamentals { quarter: "Sep 2026".into(), sales_yoy: Some(30.0), profit_yoy: Some(60.0), profit_yoy_prev: Some(40.0), roe: Some(20.0), roce: Some(22.0), ..Default::default() };
        let leader = Listed { fin: Some(fin), group: Some(8.0), ..listed(&b) };
        let screens = run(&[leader, Listed { market: "index:FLAT_NS".into(), ..listed(&flat) }], None);
        let picks = screens.iter().find(|s| s.id == "top-picks").unwrap();
        assert_eq!(picks.hits.len(), 1, "the flat one is no pick");
        let p = picks.hits[0].pick.as_ref().unwrap();
        assert!(p.score > 50.0, "{p:?}");
        assert!(p.tags.contains(&"Burst".to_string()), "{p:?}");
        assert!(p.stop < picks.hits[0].close && p.risk > 0.0);
        assert!(p.why.starts_with("Profit +60% · Sales +30% (Sep 2026)"));
        assert!(hit(&screens, "earnings-growth") && hit(&screens, "earnings-acceleration") == false, "two quarters known, not three");
    }

    #[test]
    fn a_steady_riser_passes_the_trend_template_and_a_burst_is_seen() {
        let mut closes: Vec<f64> = (0..300).map(|i| 100.0 * 1.004f64.powi(i)).collect();
        // A 5% day on rising volume, closing at its high.
        let last = *closes.last().unwrap() * 1.05;
        closes.push(last);
        let mut b = bars(&closes, 200_000.0);
        let n = b.len();
        b[n - 1].volume = 600_000.0;
        b[n - 1].high = last;
        let weak = bars(&vec![100.0; 301], 200_000.0);
        let screens = run(&[listed(&b), Listed { market: "index:FLAT_NS".into(), ..listed(&weak) }], None);
        assert!(hit(&screens, "burst4"), "4% on more volume, at the high");
        assert!(hit(&screens, "trend-template"), "a steady riser, RS above the flat one");
        assert!(hit(&screens, "vol25-above-50"), "3× volume above the 50-day");
        let tt = screens.iter().find(|s| s.id == "trend-template").unwrap();
        assert_eq!(tt.hits.len(), 1, "not the flat one");
        assert!(!hit(&screens, "burst4-down"));
    }

    #[test]
    fn beating_nifty_and_an_rs_line_at_its_high() {
        // NIFTY flat; one stock rising, one flat with it.
        let riser: Vec<f64> = (0..300).map(|i| 100.0 * 1.003f64.powi(i)).collect();
        let (up, flat) = (bars(&riser, 200_000.0), bars(&vec![100.0; 300], 200_000.0));
        let bench: HashMap<i64, f64> = (0..300).map(|d| (d, 20_000.0)).collect();
        let screens = run(&[listed(&up), Listed { market: "index:FLAT_NS".into(), ..listed(&flat) }], Some(&bench));
        let of = |id: &str| screens.iter().find(|s| s.id == id).unwrap().hits.iter().map(|h| h.market.clone()).collect::<Vec<_>>();
        assert_eq!(of("strongest-vs-nifty"), ["index:TEST_NS"], "only the one beating NIFTY");
        assert_eq!(of("rs-new-high"), ["index:TEST_NS"]);
        assert!(of("rs-leads-price").is_empty(), "the price is at its high too");
        assert!(run(&[listed(&up)], None).iter().find(|s| s.id == "rs-new-high").unwrap().hits.is_empty(), "no NIFTY, no RS line");
    }

    #[test]
    fn a_flag_hangs_from_its_pole() {
        // Flat, then 30% up in 10 days on heavy volume, then a quiet 5-day dip of 5%.
        let mut closes = vec![100.0; 60];
        closes.extend((1..=10).map(|i| 100.0 * (1.0 + 0.03 * f64::from(i))));
        closes.extend([128.0, 126.0, 125.0, 126.0, 128.5]);
        let mut b = bars(&closes, 100_000.0);
        for bar in &mut b[60..70] {
            bar.volume = 400_000.0;
        }
        let (rise, days, fall) = flag(&b, 0.2, 25, (3, 15), 0.12).expect("a bull flag");
        assert!(rise > 0.25 && days == 5 && fall < 0.06, "{rise} {days} {fall}");
        assert!(flag(&b, 0.9, 40, (10, 25), 0.25).is_none(), "not a high tight flag");
    }

    #[test]
    fn breadth_counts_the_liquid_days() {
        let mut t = Tracker::default();
        for day in 0..3 {
            let c = if day == 2 { 105.0 } else { 100.0 };
            t.add_day(day, &[(1, Bar { day, open: c, high: c, low: c, close: c, volume: 100_000.0 }), (2, Bar { day, open: 5.0, high: 5.0, low: 5.0, close: 5.0, volume: 1.0 })]);
        }
        let last = t.breadth.last().unwrap();
        assert_eq!((last.day, last.stocks, last.advancing, last.up4), (2, 1, 1, 1), "the illiquid stock is not counted");
        assert!(t.bars_on(1, 2).is_some() && t.bars_on(1, 1).is_none());
    }

    #[test]
    fn health_rates_every_stock_among_the_liquid() {
        let riser: Vec<f64> = (0..300).map(|i| 100.0 * 1.004f64.powi(i)).collect();
        let (up, flat) = (bars(&riser, 200_000.0), bars(&vec![100.0; 300], 200_000.0));
        // Too thin to count among the liquid, but rated among them.
        let thin = bars(&riser, 10.0);
        let all = [listed(&up), listed(&flat), Listed { market: "index:THIN_NS".into(), ..listed(&thin) }];
        let h = health(&all);
        assert_eq!(h.len(), 3);
        assert_eq!((h[0].rs, h[1].rs, h[2].rs), (Some(99), Some(1), Some(99)));
        assert!(h[0].template && !h[1].template);
        assert!(h[0].ret1y.unwrap() > 100.0 && h[0].rising200 == Some(true));
        assert!((h[1].atr.unwrap() - 2.0).abs() < 1e-9, "a 2-point range a day");
    }

    #[test]
    fn delivery_screens_read_the_last_day() {
        let mut closes = vec![100.0; 60];
        closes.push(103.0);
        let mut b = bars(&closes, 200_000.0);
        let n = b.len();
        b[n - 1].volume = 400_000.0;
        let mut l = listed(&b);
        l.delivery = (0..n as i64).map(|d| (d, if d == n as i64 - 1 { 70.0 } else { 30.0 }, if d == n as i64 - 1 { 280_000.0 } else { 60_000.0 })).collect();
        let screens = run(&[l], None);
        assert!(hit(&screens, "high-delivery-up"), "70% delivered, up 3% on 2× volume");
        assert!(hit(&screens, "delivery-spike"), "4.7× the shares delivered");
    }

    #[test]
    fn rsi_reads_a_fall_as_oversold() {
        let falling: Vec<f64> = (0..40).map(|i| 100.0 - f64::from(i)).collect();
        assert!(rsi(&bars(&falling, 1.0)).unwrap() < 5.0);
    }
}
