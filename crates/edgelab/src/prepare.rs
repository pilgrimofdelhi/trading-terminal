//! The first pass, on daily bars only: the trading calendar, NIFTY's regime,
//! the universe's breadth and sectors' relative strength by day, and the
//! candidate stock-days (a stock that could trigger, liquid enough, priced
//! high enough), each with what was known before its open.
//!
//! Every figure a candidate carries is as of the **previous close** or
//! earlier: PDH, the previous low and close, daily ATR(14) (from the 400
//! bars before the day, as the live engine reads it), the 20-day average
//! traded value, 3-month relative strength, and growth from the quarters
//! usable on the day. The day's own daily bar is read only by the
//! setup's prefilter, which may drop days that cannot trigger and never one
//! that can.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tradoor_core::Candle;
use tradoor_engine::Atr;

use crate::config::{Filter, RunConfig, Variant};
use crate::data::{DataSource, Day, DayBar, Quarter, StockInfo};
use crate::fundamentals::{Growth, first_usable, growth_on};
use crate::setup::{DayCtx, Setup};

/// The trading days, from NIFTY 50's bars (or every stock's, when NIFTY has none).
#[derive(Clone, Debug, Default)]
pub struct Calendar {
    pub days: Vec<Day>,
    index: HashMap<Day, usize>,
}

impl Calendar {
    pub fn new(mut days: Vec<Day>) -> Self {
        days.sort_unstable();
        days.dedup();
        let index = days.iter().enumerate().map(|(i, d)| (*d, i)).collect();
        Self { days, index }
    }

    pub fn pos(&self, day: Day) -> Option<usize> {
        self.index.get(&day).copied()
    }
}

/// Per calendar day, as of that day's close.
#[derive(Clone, Debug, Default)]
pub struct MarketSeries {
    pub nifty: Vec<Option<DayBar>>,
    /// The SMA of `marketSma` closes up to and including the day.
    pub nifty_sma: Vec<Option<f64>>,
    /// The 63-session return, percent.
    pub nifty_ret63: Vec<Option<f64>>,
    /// The share of stocks (with 50 days behind them) above their 50-day average, percent.
    pub breadth: Vec<Option<f64>>,
    /// Each sector's average 3-month return less NIFTY's, percentage points.
    pub sector_rs: HashMap<Arc<str>, Vec<Option<f64>>>,
}

impl MarketSeries {
    /// NIFTY's close above its average at the close of calendar day `i`.
    pub fn above_sma(&self, i: usize) -> Option<bool> {
        Some(self.nifty.get(i).copied().flatten()?.close > self.nifty_sma.get(i).copied().flatten()?)
    }
}

/// A stock-day that could trigger, with what was known before its open.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub stock: u32,
    pub day: Day,
    /// The day's index in the calendar.
    pub cal: usize,
    pub pdh: f64,
    pub prev_low: f64,
    pub prev_close: f64,
    pub atr: Option<f64>,
    pub avg_value: f64,
    /// 3-month return less NIFTY's at the previous close, percentage points.
    pub rs3m: Option<f64>,
    pub growth: Growth,
    pub has_fundamentals: bool,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PrepCounts {
    pub stocks: usize,
    pub stocks_with_daily: usize,
    pub stock_days: usize,
    /// Stock-days dropped: no previous day's bar, too illiquid, too cheap, could not trigger.
    pub no_prev_day: usize,
    pub illiquid: usize,
    pub cheap: usize,
    pub no_trigger: usize,
    /// Stock-days liquid and priced enough with no 5-min bars kept for the stock that day (outside its 5-min span): not read further.
    pub outside_intraday: usize,
    pub candidates: usize,
    pub stocks_with_fundamentals: usize,
    pub stocks_with_intraday: usize,
}

pub struct Prepared {
    pub stocks: Vec<StockInfo>,
    pub sectors: Vec<Option<Arc<str>>>,
    pub symbols: Vec<Arc<str>>,
    pub calendar: Calendar,
    pub market: MarketSeries,
    pub candidates: Vec<Candidate>,
    /// Daily bars of the stocks with a candidate, for carried positions (kept only with carry on).
    pub daily: HashMap<u32, Arc<Vec<DayBar>>>,
    /// Each stock's 5-min span, where kept.
    pub intraday: Vec<Option<(Day, Day)>>,
    /// The first day any company's growth is usable.
    pub fundamentals_from: Option<Day>,
    /// Per calendar day: stocks liquid and priced enough that day (as of the
    /// previous close), and how many of them have 5-min bars kept. The 5-min
    /// store is filled busiest-by-*today's*-turnover first, so a short second
    /// figure means the test runs on today's winners (see `run`'s warnings).
    pub liquid: Vec<(u32, u32)>,
    pub counts: PrepCounts,
}

pub fn candles(bars: &[DayBar]) -> Vec<Candle> {
    bars.iter().map(DayBar::candle).collect()
}

/// The SMA of the `n` values ending at `i` (inclusive), from a prefix sum.
fn sma_at(prefix: &[f64], i: usize, n: usize) -> Option<f64> {
    (i + 1 >= n).then(|| (prefix[i + 1] - prefix[i + 1 - n]) / n as f64)
}

fn prefix(xs: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut out = vec![0.0];
    for x in xs {
        out.push(out.last().unwrap() + x);
    }
    out
}

/// Whether a candidate passes a variant's daily filters (the intraday one is the simulator's).
pub fn passes(v: &Variant, c: &Candidate, p: &Prepared) -> bool {
    let prev = c.cal.checked_sub(1);
    v.filters.iter().all(|f| match f {
        Filter::SalesYoy { min_pct } => c.growth.sales_yoy.is_some_and(|g| g > *min_pct),
        Filter::ProfitYoy { min_pct } => c.growth.profit_yoy.is_some_and(|g| g > *min_pct),
        Filter::NiftyAboveSma => prev.and_then(|i| p.market.above_sma(i)).unwrap_or(false),
        Filter::NiftyNotDown { .. } => true,
        Filter::Breadth { min_pct } => prev.and_then(|i| p.market.breadth[i]).is_some_and(|b| b >= *min_pct),
        Filter::RelStrength { sector_leading } => {
            c.rs3m.is_some_and(|r| r > 0.0)
                && (!sector_leading || prev.and_then(|i| p.sectors[c.stock as usize].as_ref().and_then(|s| p.market.sector_rs.get(s)).and_then(|v| v[i])).is_some_and(|r| r > 0.0))
        }
    })
}

/// Progress: done and total of the stocks read.
pub type Tick<'a> = &'a dyn Fn(usize, usize);

/// The pass over every stock's daily bars. `None` when cancelled.
pub fn prepare(src: &dyn DataSource, cfg: &RunConfig, setup: &dyn Setup, cancel: &AtomicBool, tick: Tick) -> Option<Prepared> {
    prepare_with(src, cfg, setup, None, cancel, tick)
}

/// [`prepare`], keeping only the candidates `keep(stock, calendar index)` wants
/// (the shortlist mode: stocks on some list that day). Everything else is counted as before.
pub fn prepare_with(src: &dyn DataSource, cfg: &RunConfig, setup: &dyn Setup, keep: Option<&dyn Fn(u32, usize) -> bool>, cancel: &AtomicBool, tick: Tick) -> Option<Prepared> {
    let s = &cfg.settings;
    let stocks = src.stocks();
    let nifty_bars = src.index_daily();
    let mut counts = PrepCounts { stocks: stocks.len(), ..PrepCounts::default() };
    let calendar = if nifty_bars.is_empty() {
        let mut days = Vec::new();
        for st in &stocks {
            days.extend(src.daily(&st.symbol).iter().map(|b| b.day));
        }
        Calendar::new(days)
    } else {
        Calendar::new(nifty_bars.iter().map(|b| b.day).collect())
    };
    let n = calendar.days.len();
    let mut market = MarketSeries { nifty: vec![None; n], nifty_sma: vec![None; n], nifty_ret63: vec![None; n], breadth: vec![None; n], sector_rs: HashMap::new() };
    {
        let closes = prefix(nifty_bars.iter().map(|b| b.close));
        for (k, b) in nifty_bars.iter().enumerate() {
            let Some(i) = calendar.pos(b.day) else { continue };
            market.nifty[i] = Some(*b);
            market.nifty_sma[i] = sma_at(&closes, k, s.market_sma as usize);
            market.nifty_ret63[i] = (k >= 63).then(|| (b.close / nifty_bars[k - 63].close - 1.0) * 100.0);
        }
    }
    let sectors: Vec<Option<Arc<str>>> = stocks.iter().map(|st| st.sector.as_deref().map(Arc::from)).collect();
    let symbols: Vec<Arc<str>> = stocks.iter().map(|st| Arc::from(st.symbol.as_str())).collect();
    let (from, to) = (cfg.from_day(), cfg.to_day());
    let lag = cfg.fundamentals_lag_days;
    let mut above = vec![(0u32, 0u32); n];
    let mut liquid = vec![(0u32, 0u32); n];
    let mut sector_acc: HashMap<Arc<str>, Vec<(f64, u32)>> = HashMap::new();
    let mut candidates = Vec::new();
    let mut daily = HashMap::new();
    let mut intraday = vec![None; stocks.len()];
    let mut fundamentals_from: Option<Day> = None;
    let min_value = cfg.min_avg_value();
    for (si, st) in stocks.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        tick(si, stocks.len());
        let bars = src.daily(&st.symbol);
        if bars.is_empty() {
            continue;
        }
        counts.stocks_with_daily += 1;
        intraday[si] = src.intraday_span(&st.symbol);
        counts.stocks_with_intraday += intraday[si].is_some() as usize;
        let quarters: Option<Vec<Quarter>> = src.quarters(&st.symbol).filter(|q| !q.is_empty());
        if let Some(q) = &quarters {
            counts.stocks_with_fundamentals += 1;
            if let Some(d) = first_usable(q, lag) {
                fundamentals_from = Some(fundamentals_from.map_or(d, |f: Day| f.min(d)));
            }
        }
        let closes = prefix(bars.iter().map(|b| b.close));
        let values = prefix(bars.iter().map(|b| b.close * b.volume));
        let mut any = false;
        for i in 0..bars.len() {
            let b = bars[i];
            let Some(ci) = calendar.pos(b.day) else { continue };
            // Breadth and sector strength at this close.
            if let Some(sma) = sma_at(&closes, i, 50) {
                above[ci].1 += 1;
                above[ci].0 += (b.close > sma) as u32;
            }
            if i >= 63
                && let (Some(sector), Some(nr)) = (&sectors[si], market.nifty_ret63[ci])
            {
                let acc = sector_acc.entry(sector.clone()).or_insert_with(|| vec![(0.0, 0); n]);
                acc[ci].0 += (b.close / bars[i - 63].close - 1.0) * 100.0 - nr;
                acc[ci].1 += 1;
            }
            if from.is_some_and(|f| b.day < f) || to.is_some_and(|t| b.day > t) || i == 0 {
                continue;
            }
            counts.stock_days += 1;
            let prev = bars[i - 1];
            if ci == 0 || calendar.days[ci - 1] != prev.day {
                // The previous trading day's bar is missing: no PDH (the live rule).
                counts.no_prev_day += 1;
                continue;
            }
            let avg_value = if i >= 20 { (values[i] - values[i - 20]) / 20.0 } else { 0.0 };
            if avg_value < min_value {
                counts.illiquid += 1;
                continue;
            }
            if prev.close < cfg.min_price {
                counts.cheap += 1;
                continue;
            }
            // In the universe that day: counted, with or without 5-min bars, so a store
            // missing part of it shows (`liquid`).
            liquid[ci].0 += 1;
            if !intraday[si].is_some_and(|(lo, hi)| b.day >= lo && b.day <= hi) {
                counts.outside_intraday += 1;
                continue;
            }
            liquid[ci].1 += 1;
            let ctx = DayCtx { pdh: prev.high, prev_low: prev.low, prev_close: prev.close, high: b.high, low: b.low };
            if !setup.could_trigger(s, &ctx) {
                counts.no_trigger += 1;
                continue;
            }
            if keep.is_some_and(|k| !k(si as u32, ci)) {
                continue;
            }
            let atr = Atr::last_of(&candles(&bars[i.saturating_sub(400)..i]), 14);
            let rs3m = (i >= 64).then(|| ci.checked_sub(1).and_then(|p| market.nifty_ret63[p]).map(|nr| (prev.close / bars[i - 64].close - 1.0) * 100.0 - nr)).flatten();
            let growth = quarters.as_deref().map(|q| growth_on(q, b.day, lag)).unwrap_or_default();
            candidates.push(Candidate { stock: si as u32, day: b.day, cal: ci, pdh: prev.high, prev_low: prev.low, prev_close: prev.close, atr, avg_value, rs3m, growth, has_fundamentals: quarters.is_some() });
            any = true;
        }
        // Carried positions need the stock's later days; without carry nothing does.
        if any && cfg.carry {
            daily.insert(si as u32, Arc::new(bars));
        }
    }
    tick(stocks.len(), stocks.len());
    for (i, (a, t)) in above.iter().enumerate() {
        market.breadth[i] = (*t >= 10).then(|| *a as f64 / *t as f64 * 100.0);
    }
    market.sector_rs = sector_acc.into_iter().map(|(k, v)| (k, v.into_iter().map(|(sum, c)| (c >= 3).then(|| sum / c as f64)).collect())).collect();
    candidates.sort_by_key(|c| (c.day, c.stock));
    counts.candidates = candidates.len();
    Some(Prepared { stocks, sectors, symbols, calendar, market, candidates, daily, intraday, fundamentals_from, liquid, counts })
}
