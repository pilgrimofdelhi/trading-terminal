//! The stock screens (the server's premade scans, Top Picks among them) as
//! pure rules over a stock's adjusted daily bars: the same code for the live
//! screens (the server's bhavcopy build, `bins/server/src/screens.rs`) and for
//! the setup quality's lists (`crates/edgelab`), which run them point in time,
//! day by day, over history.
//!
//! Only liquid stocks count: a close of ₹20 or more and ₹50 lakh traded a day
//! over the last 20 days. The rules follow the traders they are named after
//! as their own writing and common scans have them; each screen's `about`
//! says exactly what it asks.
//!
//! - [`evaluate`]: every screen's full list (every stock that passes, in the
//!   screen's own order) and Top Picks' scores, for a set of stocks on one day.
//! - [`run`]: what the live page shows: the lists cut to [`MOST`] (50 for
//!   gainers and losers), Top Picks' best 15 and a word on the market.
#![forbid(unsafe_code)]

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

mod smooth;
pub use smooth::{Smoothness, Tick, Way, Word, look_back, measure, smoothness};

/// Bars kept a stock: a year of trading days and a little more.
pub const KEPT: usize = 260;
/// A trading year.
pub const YEAR: usize = 252;
pub const MIN_PRICE: f64 = 20.0;
/// ₹50 lakh a day.
pub const MIN_TURNOVER: f64 = 5_000_000.0;
/// Hits a screen lists at most on the live page (the backtest reads the whole list).
pub const MOST: usize = 200;
/// Top Picks' list on the live page.
pub const TOP_PICKS: usize = 15;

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
    /// How smoothly it got here (smooth.rs): shown and filtered by, no screen reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smooth: Option<Smoothness>,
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
    pub delivery: &'a [(i64, f64, f64)],
    /// Its financials' figures, where screener.in's page has been read (financials.rs).
    pub fin: Option<&'a Fundamentals>,
    /// Its industry's (else sector's) three months against NIFTY 50, in points.
    pub group: Option<f64>,
    /// Its sector, for the page to filter by (the hits carry it).
    pub sector: Option<String>,
}

/// A company's figures the screens read, worked out of its kept page
/// (the server's financials.rs; point in time in Edge Lab).
/// A company's figures the screens read, worked out of its kept page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fundamentals {
    /// The latest quarter: `Sep 2026`.
    pub quarter: String,
    /// Growth against the same quarter a year before, in percent: the latest, and the two quarters before it.
    pub sales_yoy: Option<f64>,
    pub profit_yoy: Option<f64>,
    pub profit_yoy_prev: Option<f64>,
    pub profit_yoy_prev2: Option<f64>,
    /// The latest quarter's net profit, and the same quarter's a year before (crores).
    pub profit: Option<f64>,
    pub profit_year_ago: Option<f64>,
    pub roe: Option<f64>,
    pub roce: Option<f64>,
    pub pe: Option<f64>,
    pub debt_equity: Option<f64>,
}

/// Liquid enough to count: see the module's head.
pub fn liquid(s: &[Bar]) -> bool {
    let n = s.len();
    let Some(last) = s.last() else { return false };
    let from = n.saturating_sub(20);
    let turnover = s[from..].iter().map(|b| b.close * b.volume).sum::<f64>() / (n - from) as f64;
    last.close >= MIN_PRICE && turnover >= MIN_TURNOVER
}

/// The average close of `len` days ending `back` days before the last.
pub fn sma(s: &[Bar], len: usize, back: usize) -> Option<f64> {
    let end = s.len().checked_sub(back)?;
    let start = end.checked_sub(len)?;
    Some(s[start..end].iter().map(|b| b.close).sum::<f64>() / len as f64)
}

/// The average volume of the `len` days before the last.
pub fn avg_volume(s: &[Bar], len: usize) -> Option<f64> {
    let end = s.len().checked_sub(1)?;
    let start = end.checked_sub(len)?;
    Some(s[start..end].iter().map(|b| b.volume).sum::<f64>() / len as f64)
}

pub fn highest(s: &[Bar]) -> f64 {
    s.iter().map(|b| b.high).fold(f64::MIN, f64::max)
}

pub fn lowest(s: &[Bar]) -> f64 {
    s.iter().map(|b| b.low).fold(f64::MAX, f64::min)
}

/// Bars a quarter holds: what "3 months" is here, as in the chart's HVQ.
pub const QUARTER: usize = 63;
/// Sessions a Bull Snort out of a quiet base stays listed, its own day the first.
pub const SNORT_KEPT: usize = 5;

/// Oliver Kell's Bull Snort at bar `i`, as the Pocket Pivot Volume indicator marks it (ppv.frost):
/// at least 3 times the average volume of the 50 days ending with it, a close in the top 35% of the
/// day's range and above the day before's. How many times the average.
pub fn bull_snort(s: &[Bar], i: usize) -> Option<f64> {
    let b = s.get(i)?;
    let before = s.get(i.checked_sub(1)?)?;
    let avg = s[(i + 1).checked_sub(50)?..=i].iter().map(|x| x.volume).sum::<f64>() / 50.0;
    let range = b.high - b.low;
    (avg > 0.0 && b.volume >= 3.0 * avg && range > 0.0 && b.close >= b.low + 0.65 * range && b.close > before.close).then(|| b.volume / avg)
}

/// A Bull Snort of the last `SNORT_KEPT` sessions out of a quiet quarter: none in the `QUARTER` days
/// before it, whose high to low is 30% at most and whose last close is within 15% of the first, and no
/// close since under its low. How many sessions ago, how many times the average volume, and that range.
pub fn quiet_snort(s: &[Bar]) -> Option<(usize, f64, f64)> {
    (0..SNORT_KEPT).find_map(|ago| {
        let i = s.len().checked_sub(1 + ago)?;
        let ratio = bull_snort(s, i)?;
        let from = i.checked_sub(QUARTER)?;
        let base = &s[from..i];
        let depth = 1.0 - lowest(base) / highest(base);
        let drift = (base[base.len() - 1].close / base[0].close - 1.0).abs();
        let first = !(from..i).any(|j| bull_snort(s, j).is_some());
        let holds = s[i..].iter().all(|b| b.close >= s[i].low);
        (first && holds && depth <= 0.30 && drift <= 0.15).then_some((ago, ratio, depth))
    })
}

/// Wilder's 14-day RSI over what is kept.
pub fn rsi(s: &[Bar]) -> Option<f64> {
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
pub fn rs_score(s: &[Bar]) -> Option<f64> {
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
pub fn trend_template(s: &[Bar]) -> bool {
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
pub fn flag(s: &[Bar], gain: f64, pole_most: usize, flag_days: (usize, usize), depth: f64) -> Option<(f64, usize, f64)> {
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
pub fn flat_base(s: &[Bar]) -> Option<(usize, f64)> {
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
pub type Rule = fn(&Ctx) -> Option<(f64, String)>;

/// What every rule reads of a stock.
pub struct Ctx<'a> {
    pub s: &'a [Bar],
    pub rs: Option<u8>,
    /// NIFTY 50's close by day, where the server has it.
    pub bench: Option<&'a HashMap<i64, f64>>,
    pub delivery: &'a [(i64, f64, f64)],
    pub fin: Option<&'a Fundamentals>,
}

impl Ctx<'_> {
    pub fn last(&self) -> Bar {
        self.s[self.s.len() - 1]
    }
    pub fn prev(&self) -> Bar {
        self.s[self.s.len() - 2]
    }
    pub fn change(&self) -> f64 {
        (self.last().close / self.prev().close - 1.0) * 100.0
    }
    pub fn vol_ratio(&self, len: usize) -> Option<f64> {
        avg_volume(self.s, len).filter(|a| *a > 0.0).map(|a| self.last().volume / a)
    }
    pub fn ti65(&self) -> Option<f64> {
        Some(sma(self.s, 7, 0)? / sma(self.s, 65, 0)?)
    }
    pub fn nr7(&self) -> bool {
        let n = self.s.len();
        n >= 7 && {
            let r = |b: &Bar| b.high - b.low;
            let today = r(&self.last());
            self.s[n - 7..n - 1].iter().all(|b| today < r(b))
        }
    }
    pub fn inside(&self) -> bool {
        let (l, p) = (self.last(), self.prev());
        l.high <= p.high && l.low >= p.low
    }
    /// The last day's delivery, if it is the last bar's: percent and shares.
    pub fn delivered(&self) -> Option<(f64, f64)> {
        let &(day, pct, qty) = self.delivery.last()?;
        (day == self.last().day).then_some((pct, qty))
    }

    /// The average shares delivered over the `n` days before the last that have them.
    pub fn delivered_avg(&self, n: usize) -> Option<f64> {
        let before = &self.delivery[..self.delivery.len().checked_sub(1)?];
        let part = &before[before.len().saturating_sub(n)..];
        (part.len() * 2 >= n).then(|| part.iter().map(|d| d.2).sum::<f64>() / part.len() as f64)
    }

    /// The stock's RS line against NIFTY 50 (its close over NIFTY's), on the days both have, oldest first.
    pub fn rs_line(&self) -> Option<Vec<f64>> {
        let bench = self.bench?;
        let line: Vec<f64> = self.s.iter().filter_map(|b| bench.get(&b.day).filter(|n| **n > 0.0).map(|n| b.close / n)).collect();
        (line.len() > YEAR && self.s.last().is_some_and(|b| bench.contains_key(&b.day))).then_some(line)
    }

    /// The stock's return less NIFTY's over `back` trading days, in percentage points.
    pub fn vs_nifty(&self, back: usize) -> Option<f64> {
        let bench = self.bench?;
        let n = self.s.len();
        let (now, then) = (self.s.last()?, self.s.get(n.checked_sub(back + 1)?)?);
        let (bn, bt) = (bench.get(&now.day)?, bench.get(&then.day)?);
        Some(((now.close / then.close) - (bn / bt)) * 100.0)
    }

    pub fn template_rs(&self) -> bool {
        trend_template(self.s) && self.rs.is_some_and(|r| r >= 70)
    }
}

pub fn price(v: f64) -> String {
    format!("{v:.2}")
}

/// Every screen but Top Picks: id, group, name, what it asks, and its rule.
pub const RULES: &[(&str, &str, &str, &str, Rule)] = &[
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
        let downs = c.s[n.checked_sub(12)?..n - 1].windows(2).filter(|w| w[1].close < w[0].close).map(|w| w[1].volume).fold(0.0, f64::max);
        let r = c.vol_ratio(50)?;
        (c.last().close > c.prev().close && c.last().volume > downs && c.last().close > sma(c.s, 50, 0)?).then(|| (r, format!("{r:.1}× volume")))
    }),
    ("bull-snort", "Oliver Kell", "Bull Snort", "Today on 3 times the 50-day average volume or more, closing in the top 35% of the day's range and above the day before's close: the purple square of the Pocket Pivot Volume indicator.", |c| {
        let r = bull_snort(c.s, c.s.len() - 1)?;
        Some((r, format!("{r:.1}× volume, {:+.1}%", c.change())))
    }),
    ("bull-snort-quiet", "Oliver Kell", "Bull Snort after 3 quiet months", "The first Bull Snort (3 times the 50-day average volume or more, closing high and up) in at least 3 months, out of a price that went nowhere: the 63 days before it within 30% from high to low, ending within 15% of where they began. Kept for 5 sessions while the price holds above that day's low, the newest first: the possible start of a new trend.", |c| {
        let (ago, r, depth) = quiet_snort(c.s)?;
        let when = match ago { 0 => "today".to_string(), 1 => "1 session ago".to_string(), n => format!("{n} sessions ago") };
        Some(((SNORT_KEPT - ago) as f64 * 1_000.0 + r.min(999.0), format!("{r:.1}× volume {when}, 3-month range {:.0}%", depth * 100.0)))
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
pub const BEARISH: &[&str] = &["burst4-down", "gap-down", "losers", "rsi-overbought", "rsi-oversold", "low52", "death-cross"];

/// The screens a stock can be in during the session only because the day is young:
/// their rules put a ceiling on today's own range or volume, and both only grow until
/// the close. The rest ask for a price (which moves all day, close or not) or for at
/// least so much volume (once met, a fact).
///
/// - `nr7`, `inside-day`, `anticipation`: today's range narrow or inside yesterday's.
/// - `tight-range`, `flat-base`: today's range is one of the days held within 6% or 15%.
/// - `vcp`, `htf`, `bull-flag`: average volume, today's with it, quiet against the base's or the pole's.
/// - `top-picks`: "Setup" pays for a tight ten days (today's range so far among them, up to
///   about 2 points of 100), "Demand" weighs today's volume so far with the up or down days',
///   the Burst tag reads NR7 and inside days, and "Screens" counts the screens above.
///
/// Checked against every rule by a test (`only_the_early_screens_are_met_by_a_young_day`).
/// The delivery screens are empty until NSE's evening file, as on a provisional day.
pub const EARLY: &[&str] = &["top-picks", "anticipation", "vcp", "htf", "bull-flag", "flat-base", "tight-range", "inside-day", "nr7"];

/// The 14-day average true range.
pub fn atr(s: &[Bar]) -> Option<f64> {
    let n = s.len();
    (n > 15).then(|| s[n - 15..].windows(2).map(|w| (w[1].high - w[1].low).max((w[1].high - w[0].close).abs()).max((w[1].low - w[0].close).abs())).sum::<f64>() / 14.0)
}

/// The average daily range, (high / low − 1) in percent, of the `len` days ending `back` days before the last.
pub fn adr(s: &[Bar], len: usize, back: usize) -> Option<f64> {
    let end = s.len().checked_sub(back)?;
    let start = end.checked_sub(len)?;
    let part = &s[start..end];
    Some(part.iter().filter(|b| b.low > 0.0).map(|b| (b.high / b.low - 1.0) * 100.0).sum::<f64>() / len as f64)
}

/// How a stock scores for Top Picks, if it passes the gates: a liquid stock
/// in an uptrend with RS 70 or more, within 25% of the year's high and not
/// shrinking (where its figures are known), scored out of 100, with its
/// parts, its setup and a stop. `seen`: the other buying screens it is in.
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
pub fn pick_of(s: &Listed<'_>, c: &Ctx<'_>, seen: usize) -> Option<(f64, Pick)> {
    let clamp = |v: f64, most: f64| v.clamp(0.0, most);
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
    if let Some(f) = &c.fin
        && (f.profit_yoy.is_some_and(|p| p < 0.0) || f.sales_yoy.is_some_and(|v| v < 0.0))
    {
        return None;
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
    let part = &c.delivery[c.delivery.len().saturating_sub(21)..c.delivery.len().saturating_sub(1)];
    let avg = (!part.is_empty()).then(|| part.iter().map(|d| d.1).sum::<f64>() / part.len() as f64);
    if let (Some((pct, _)), Some(avg)) = (c.delivered(), avg)
        && pct >= avg * 1.2
    {
        p_demand += 4.0;
    }
    if c.vol_ratio(50).is_some_and(|r| r >= 1.5) && c.change() > 0.0 {
        p_demand += 3.0;
    }
    let p_sector = s.group.map_or(5.0, |g| clamp(5.0 + g / 2.0, 10.0));
    let p_screens = clamp(seen as f64, 5.0);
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
    Some((score, Pick { score: round(score), parts: parts.into_iter().map(|(n, v, m)| (n, round(v), m)).collect(), tags, stop: (stop * 100.0).round() / 100.0, risk: round(risk), why }))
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
pub fn rate(sorted: &[f64], score: f64) -> u8 {
    let below = sorted.partition_point(|v| *v < score);
    (1 + below * 98 / sorted.len().saturating_sub(1).max(1)).min(99) as u8
}

/// The liquid stocks' RS scores, sorted, that every rating is placed among.
pub fn rs_scores(stocks: &[Listed<'_>]) -> Vec<f64> {
    let mut scores: Vec<f64> = stocks.iter().filter(|s| liquid(s.bars)).filter_map(|s| rs_score(s.bars)).collect();
    scores.sort_by(f64::total_cmp);
    scores
}

/// The live page's cut of a screen: [`MOST`], or 50 for the day's gainers and losers.
pub fn most_of(id: &str) -> usize {
    if matches!(id, "gainers" | "losers") { 50 } else { MOST }
}

/// Whether a screen counts toward Top Picks' "Screens" part: the buying ones,
/// less the day's gainers, inside days and NR7.
pub fn counts_for_picks(id: &str) -> bool {
    !BEARISH.contains(&id) && !matches!(id, "gainers" | "inside-day" | "nr7")
}

/// A stock a screen found: its place in the stocks given, its sort key and note.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub stock: usize,
    pub key: f64,
    pub note: String,
}

/// Every screen's whole list for one day's stocks.
#[derive(Clone, Debug, Default)]
pub struct Evaluated {
    /// Per stock given: whether it is screened (30 bars or more, liquid), and its RS rating.
    pub usable: Vec<bool>,
    pub rs: Vec<Option<u8>>,
    /// Per [`RULES`] entry: every stock that passes, larger key first (ties in the stocks' order).
    pub lists: Vec<Vec<Found>>,
    /// Top Picks: every stock past its gates, best score first, with its score.
    pub picks: Vec<(usize, f64, Pick)>,
}

/// Every screen over `stocks` (those traded on one day, each with its bars up
/// to that day's close); `bench` NIFTY 50's close by day, for the RS screens.
/// Nothing after a stock's last bar is read: a rule sees its bars and NIFTY's
/// closes on the same days. The live page's cut and Top Picks' count follow
/// [`run`]'s, so the lists are the page's, uncut.
pub fn evaluate(stocks: &[Listed<'_>], bench: Option<&HashMap<i64, f64>>) -> Evaluated {
    let usable: Vec<bool> = stocks.iter().map(|s| s.bars.len() >= 30 && liquid(s.bars)).collect();
    // RS: each stock's score's place among all scored, 1 to 99.
    let scores = rs_scores(stocks);
    let rs: Vec<Option<u8>> = stocks.iter().zip(&usable).map(|(s, u)| if *u { rs_score(s.bars).map(|v| rate(&scores, v)) } else { None }).collect();
    let ctx = |i: usize| Ctx { s: stocks[i].bars, rs: rs[i], bench, delivery: stocks[i].delivery, fin: stocks[i].fin };
    let idx: Vec<usize> = (0..stocks.len()).filter(|&i| usable[i]).collect();
    let lists: Vec<Vec<Found>> = RULES
        .iter()
        .map(|&(_, _, _, _, rule)| {
            let mut hits: Vec<Found> = idx.iter().filter_map(|&i| rule(&ctx(i)).map(|(key, note)| Found { stock: i, key, note })).collect();
            hits.sort_by(|a, b| b.key.total_cmp(&a.key));
            hits
        })
        .collect();
    // Top Picks' "Screens": the buying screens it is in, as the live page cuts them.
    let mut seen = vec![0usize; stocks.len()];
    for (&(id, ..), list) in RULES.iter().zip(&lists) {
        if counts_for_picks(id) {
            for f in list.iter().take(most_of(id)) {
                seen[f.stock] += 1;
            }
        }
    }
    let mut picks: Vec<(usize, f64, Pick)> = idx.iter().filter_map(|&i| pick_of(&stocks[i], &ctx(i), seen[i]).map(|(score, p)| (i, score, p))).collect();
    picks.sort_by(|a, b| b.1.total_cmp(&a.1));
    Evaluated { usable, rs, lists, picks }
}

fn hit_of(s: &Listed<'_>, rs: Option<u8>, smooth: Option<Smoothness>, note: String, pick: Option<Pick>) -> Hit {
    let c = Ctx { s: s.bars, rs, bench: None, delivery: s.delivery, fin: s.fin };
    let last = c.last();
    Hit {
        market: s.market.clone(),
        ticker: s.ticker.clone(),
        name: s.name.clone(),
        close: last.close,
        change: c.change(),
        volume: last.volume,
        vol_ratio: c.vol_ratio(50).unwrap_or(0.0),
        rs,
        smooth,
        note,
        sector: s.sector.clone(),
        pick,
    }
}

/// NIFTY 50's trend in a sentence, from its closes: above its 50 and 200-day averages, or not.
pub fn market_word(bench: &HashMap<i64, f64>) -> Option<String> {
    let mut days: Vec<(&i64, &f64)> = bench.iter().collect();
    days.sort_by_key(|d| *d.0);
    let closes: Vec<f64> = days.iter().map(|d| *d.1).collect();
    let n = closes.len();
    let avg = |len: usize| (n >= len).then(|| closes[n - len..].iter().sum::<f64>() / len as f64);
    let (a50, a200) = (avg(50)?, avg(200)?);
    let last = closes[n - 1];
    Some(
        match (last > a50, last > a200) {
            (true, true) => "NIFTY above its 50 and 200-day averages: a market for buying breakouts.",
            (false, true) => "NIFTY under its 50-day, above its 200-day: be choosy, smaller size.",
            (true, false) => "NIFTY above its 50-day but under its 200-day: a bounce in a downtrend, careful.",
            (false, false) => "NIFTY under its 50 and 200-day averages: most breakouts fail now; little or no buying.",
        }
        .to_string(),
    )
}

pub const TOP_PICKS_ABOUT: &str = "The best 15 of the day: liquid NSE stocks in an uptrend (above the 50-day, the 50 above the 200), RS 70 or more, within 25% of the year's high and not shrinking, scored out of 100 on RS (25), earnings growth and quality (25), setup — near the high and tightening (20), demand — up-day volume and delivery (15), sector strength (10) and the other buying screens it is in (5). Tags: Burst (a 4% day or coiled near the 20-day high, for 3–6 day trades), Breakout-ready (within 5% of the high and tight), Pullback (back at the 20-day in an uptrend). A shortlist to check, not advice.";

/// Every screen, run over the stocks given: those traded on the newest day;
/// `bench` NIFTY 50's close by day, for the relative-strength screens. Top
/// Picks first, then [`RULES`] in order, each cut as the live page shows it.
pub fn run(stocks: &[Listed<'_>], bench: Option<&HashMap<i64, f64>>) -> Vec<Screen> {
    let ev = evaluate(stocks, bench);
    // Worked out once a stock, however many screens it is in.
    let mut known: HashMap<usize, Option<Smoothness>> = HashMap::new();
    let mut smooth = |i: usize| known.entry(i).or_insert_with(|| smoothness(stocks[i].bars)).clone();
    let screens: Vec<Screen> = RULES.iter().zip(ev.lists).map(|(&(id, group, name, about, _), list)| {
        let hits = list.into_iter().take(most_of(id)).map(|f| hit_of(&stocks[f.stock], ev.rs[f.stock], smooth(f.stock), f.note, None)).collect();
        Screen { id, group, name, about, hits, market: None }
    }).collect();
    let picks = Screen {
        id: "top-picks",
        group: "Best",
        name: "Top Picks",
        about: TOP_PICKS_ABOUT,
        hits: ev
            .picks
            .into_iter()
            .take(TOP_PICKS)
            .map(|(i, score, p)| {
                let note = format!("Score {:.0}{}", score, if p.tags.is_empty() { String::new() } else { format!(" · {}", p.tags.join(", ")) });
                hit_of(&stocks[i], ev.rs[i], smooth(i), note, Some(p))
            })
            .collect(),
        market: bench.and_then(market_word),
    };
    let mut all = vec![picks];
    all.extend(screens);
    all
}

#[cfg(test)]
mod tests;
