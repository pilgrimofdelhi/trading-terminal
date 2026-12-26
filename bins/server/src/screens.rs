//! Premade stock screens and market breadth, worked out from the Bhavcopy's
//! daily bars as they are rebuilt (bhavcopy.rs): each stock's last year of
//! adjusted bars is kept as the days go by, every day's breadth is counted from
//! them, and after the newest day every screen is run over the stocks traded on it.
//!
//! The screens' rules live in `tradoor-screens` (crates/screens), so Edge Lab's
//! shortlists run the very same code over history; this module keeps the
//! server's side: the bars kept day by day, the breadth and each stock's health.
//!
//! Only liquid stocks count, in breadth and in screens alike: a close of ₹20 or
//! more and ₹50 lakh traded a day over the last 20 days.

use std::collections::{HashMap, VecDeque};

use serde::{Deserialize, Serialize};
pub use tradoor_screens::{Bar, KEPT, Listed, Screen, picks_digest, run};
use tradoor_screens::{Ctx, Smoothness, YEAR, highest, liquid, lowest, rate, rs_score, rs_scores, sma, smoothness, trend_template};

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


/// The days after a 52-week high that the regime's check scores it on (crates/regime).
pub const HIT_AHEAD: usize = 20;

/// What a [`Tracker`] has counted up to a day: the breadth, the 52-week highs still
/// waiting for their 20th day, and those scored.
#[derive(Clone, Default)]
pub struct Counted {
    pub breadth: Vec<BreadthDay>,
    waiting: VecDeque<Vec<(usize, f64)>>,
    hits: Vec<(i64, u32, f64)>,
}

/// Every stock's last bars, kept as the days go by, and the breadth counted from them.
#[derive(Default)]
pub struct Tracker {
    bars: HashMap<usize, VecDeque<Bar>>,
    pub breadth: Vec<BreadthDay>,
    /// The last 20 days' liquid stocks at a new 52-week high, with their close: waiting for the 20th day after.
    waiting: VecDeque<Vec<(usize, f64)>>,
    /// Each day with stocks at a new 52-week high: the day, how many were still traded 20
    /// trading days on, and their mean return by then in percent (the regime's check).
    pub hits: Vec<(i64, u32, f64)>,
}

impl Tracker {
    /// A tracker as it stood after its last day, holding `bars` alone of the stocks'
    /// (live_market.rs: the next day is added to a copy, never to the one kept).
    pub fn resumed(from: &Counted, bars: impl Iterator<Item = (usize, VecDeque<Bar>)>) -> Self {
        Self { bars: bars.collect(), breadth: from.breadth.clone(), waiting: from.waiting.clone(), hits: from.hits.clone() }
    }

    /// What it has counted so far, the stocks' bars aside.
    pub fn counted(&self) -> Counted {
        Counted { breadth: self.breadth.clone(), waiting: self.waiting.clone(), hits: self.hits.clone() }
    }

    /// A stock's kept bars, oldest first, whenever it last traded.
    pub fn bars_of(&mut self, key: usize) -> Option<&[Bar]> {
        self.bars.get_mut(&key).map(|b| &*b.make_contiguous())
    }

    /// One day's bars, a stock's key with each: kept, and the day's breadth counted.
    pub fn add_day(&mut self, day: i64, bars: &[(usize, Bar)]) {
        let mut b = BreadthDay { day, ..Default::default() };
        let mut highs_today = Vec::new();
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
                let high = bar.high > before.iter().map(|x| x.high).fold(f64::MIN, f64::max);
                b.highs += u32::from(high);
                if high {
                    highs_today.push((key, c));
                }
                b.lows += u32::from(bar.low < before.iter().map(|x| x.low).fold(f64::MAX, f64::min));
                let year = &s[n - YEAR..];
                b.of52 += 1;
                b.near_high += u32::from(c >= highest(year) * 0.8);
                b.near_low += u32::from(c <= lowest(year) * 1.2);
            }
        }
        if b.stocks > 0 {
            self.breadth.push(b);
            self.score_highs(bars, highs_today);
        }
    }

    /// Today's 52-week highs kept; those of 20 trading days ago scored on today's closes.
    fn score_highs(&mut self, bars: &[(usize, Bar)], today: Vec<(usize, f64)>) {
        self.waiting.push_back(today);
        if self.waiting.len() <= HIT_AHEAD {
            return;
        }
        let then = self.waiting.pop_front().unwrap_or_default();
        if then.is_empty() {
            return;
        }
        let closes: HashMap<usize, f64> = bars.iter().map(|(k, b)| (*k, b.close)).collect();
        let back = self.breadth.len().checked_sub(HIT_AHEAD + 1).map(|i| self.breadth[i].day);
        let rets: Vec<f64> = then.iter().filter_map(|(k, c)| closes.get(k).map(|now| (now / c - 1.0) * 100.0)).filter(|r| r.is_finite()).collect();
        if let (Some(at), false) = (back, rets.is_empty()) {
            self.hits.push((at, rets.len() as u32, rets.iter().sum::<f64>() / rets.len() as f64));
        }
    }

    /// A stock's bars, oldest first, if it traded on `day`.
    pub fn bars_on(&mut self, key: usize, day: i64) -> Option<&[Bar]> {
        let kept = self.bars.get_mut(&key)?;
        (kept.back()?.day == day).then(|| &*kept.make_contiguous())
    }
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
    /// How smoothly it moved over the year, and over six months (tradoor-screens smooth.rs).
    #[serde(default)]
    pub smooth: Option<Smoothness>,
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
            let ctx = Ctx { s: b, rs: None, bench: None, delivery: s.delivery, fin: None };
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
                smooth: smoothness(b),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Bars from closes, each day's range 1% either side, volume `v`.
    fn bars(closes: &[f64], v: f64) -> Vec<Bar> {
        closes.iter().enumerate().map(|(i, &c)| Bar { day: i as i64, open: c, high: c * 1.01, low: c * 0.99, close: c, volume: v }).collect()
    }

    fn listed(bars: &[Bar]) -> Listed<'_> {
        Listed { market: "index:TEST_NS".into(), ticker: "TEST".into(), name: None, bars, delivery: &[], fin: None, group: None, sector: None }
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
    fn a_52_week_high_is_scored_20_days_on() {
        let mut t = Tracker::default();
        // One stock up 0.4% a day: a new 52-week high every day once it has a year behind it.
        let n = 320i64;
        for day in 0..n {
            let c = 100.0 * 1.004f64.powi(day as i32);
            t.add_day(day, &[(1, Bar { day, open: c, high: c, low: c, close: c, volume: 100_000.0 })]);
        }
        let first_high = t.breadth.iter().find(|b| b.highs > 0).unwrap().day;
        assert_eq!(t.hits.first().map(|h| h.0), Some(first_high), "scored as the day it was made");
        assert_eq!(t.hits.last().map(|h| h.0), Some(n - 1 - HIT_AHEAD as i64), "the last 20 days still wait");
        let (_, count, mean) = t.hits[0];
        assert_eq!(count, 1);
        assert!((mean - (1.004f64.powi(20) - 1.0) * 100.0).abs() < 1e-9, "{mean}");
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
}
