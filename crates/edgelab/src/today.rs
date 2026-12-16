//! The A+ list: for the next session, the stocks that pass a variant's daily
//! filters as of the latest close and sit just under tomorrow's trigger,
//! ranked by a plain score. Nothing here trades or adds anything: the owner
//! picks names and adds them to the Trade Plan.
//!
//! **Score** (0–100, each part shown):
//! - **Near** (0–40): 40 at the trigger, falling to 0 at `nearPdhPct` under it.
//! - **Strength** (0–30): 3-month return less NIFTY's, 30 at +30 points or more, 0 at 0 or less.
//! - **Growth** (0–30): the average of sales and profit YoY growth, 30 at +100% or more (none known: 0).

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::config::{RunConfig, Variant};
use crate::data::{DataSource, Day, day_str};
use crate::fundamentals::growth_on;
use crate::prepare::{Calendar, Candidate, MarketSeries, Prepared, PrepCounts, passes};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pick {
    pub symbol: String,
    pub ticker: String,
    pub sector: Option<String>,
    pub close: f64,
    /// Tomorrow's trigger: today's high.
    pub trigger: f64,
    /// How far the close is under it, percent.
    pub dist_pct: f64,
    pub atr: Option<f64>,
    pub avg_value_cr: f64,
    pub rs3m: Option<f64>,
    pub sales_yoy: Option<f64>,
    pub profit_yoy: Option<f64>,
    pub score: f64,
    pub near: f64,
    pub strength: f64,
    pub growth: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TodayList {
    /// The close the list is made from, and the session it is for (the next weekday).
    pub as_of: Option<String>,
    pub variant: String,
    pub label: String,
    pub filters: Vec<String>,
    pub near_pdh_pct: f64,
    pub nifty_above_sma: Option<bool>,
    pub breadth: Option<f64>,
    pub picks: Vec<Pick>,
    /// Stocks read, liquid enough, and those without results where the variant needs them.
    pub stocks: usize,
    pub liquid: usize,
    pub no_fundamentals: usize,
}

fn clamp01(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}

/// The list for the session after the latest daily bar kept.
pub fn today(src: &dyn DataSource, cfg: &RunConfig, v: &Variant) -> TodayList {
    let stocks = src.stocks();
    let nifty = src.index_daily();
    let mut list = TodayList { variant: v.id.clone(), label: v.label.clone(), filters: v.filters.iter().map(|f| f.label()).collect(), near_pdh_pct: cfg.near_pdh_pct, ..TodayList::default() };
    // Daily bars of every stock, the last 300 sessions: enough for the averages, RS and ATR.
    let all: Vec<Vec<crate::data::DayBar>> = stocks
        .iter()
        .map(|s| {
            let mut b = src.daily(&s.symbol);
            if b.len() > 300 {
                b.drain(..b.len() - 300);
            }
            b
        })
        .collect();
    let last = nifty.last().map(|b| b.day).or_else(|| all.iter().filter_map(|b| b.last().map(|x| x.day)).max());
    let Some(last) = last else { return list };
    list.as_of = Some(day_str(last));
    // A one-day calendar and market series as of `last`, so the run's filters apply unchanged
    // (a candidate dated the next session reads them at index 0, "the previous close").
    let next: Day = last + 1;
    let calendar = Calendar::new(vec![last, next]);
    let mut market = MarketSeries { nifty: vec![None; 2], nifty_sma: vec![None; 2], nifty_ret63: vec![None; 2], breadth: vec![None; 2], sector_rs: Default::default() };
    if let Some(k) = nifty.iter().rposition(|b| b.day == last) {
        market.nifty[0] = Some(nifty[k]);
        let n = cfg.settings.market_sma as usize;
        market.nifty_sma[0] = (k + 1 >= n).then(|| nifty[k + 1 - n..=k].iter().map(|b| b.close).sum::<f64>() / n as f64);
        market.nifty_ret63[0] = (k >= 63).then(|| (nifty[k].close / nifty[k - 63].close - 1.0) * 100.0);
    }
    let (mut above, mut counted) = (0, 0);
    let mut sector_acc: std::collections::HashMap<Arc<str>, (f64, u32)> = Default::default();
    let sectors: Vec<Option<Arc<str>>> = stocks.iter().map(|s| s.sector.as_deref().map(Arc::from)).collect();
    let mut rs: Vec<Option<f64>> = vec![None; stocks.len()];
    for (i, bars) in all.iter().enumerate() {
        let Some(b) = bars.last().filter(|b| b.day == last) else { continue };
        let k = bars.len() - 1;
        if k >= 49 {
            counted += 1;
            above += (b.close > bars[k - 49..=k].iter().map(|x| x.close).sum::<f64>() / 50.0) as u32;
        }
        if k >= 63
            && let Some(nr) = market.nifty_ret63[0]
        {
            let r = (b.close / bars[k - 63].close - 1.0) * 100.0 - nr;
            rs[i] = Some(r);
            if let Some(s) = &sectors[i] {
                let e = sector_acc.entry(s.clone()).or_default();
                e.0 += r;
                e.1 += 1;
            }
        }
    }
    market.breadth[0] = (counted >= 10).then(|| above as f64 / counted as f64 * 100.0);
    market.sector_rs = sector_acc.into_iter().map(|(k, (sum, c))| (k, vec![(c >= 3).then(|| sum / c as f64), None])).collect();
    list.nifty_above_sma = market.above_sma(0);
    list.breadth = market.breadth[0];
    let mut prepared = Prepared {
        stocks: stocks.clone(),
        sectors: sectors.clone(),
        symbols: stocks.iter().map(|s| Arc::from(s.symbol.as_str())).collect(),
        calendar,
        market,
        candidates: Vec::new(),
        daily: Default::default(),
        intraday: Vec::new(),
        fundamentals_from: None,
        liquid: Vec::new(),
        counts: PrepCounts::default(),
    };
    let min_value = cfg.min_avg_value();
    let near = cfg.near_pdh_pct.max(0.01);
    let mut picks = Vec::new();
    for (i, bars) in all.iter().enumerate() {
        let Some(b) = bars.last().filter(|b| b.day == last) else { continue };
        list.stocks += 1;
        let k = bars.len() - 1;
        let avg_value = if k + 1 >= 20 { bars[k + 1 - 20..=k].iter().map(|x| x.close * x.volume).sum::<f64>() / 20.0 } else { 0.0 };
        if avg_value < min_value || b.close < cfg.min_price {
            continue;
        }
        list.liquid += 1;
        let dist = (b.high / b.close - 1.0) * 100.0;
        if dist > near {
            continue;
        }
        let quarters = src.quarters(&stocks[i].symbol).filter(|q| !q.is_empty());
        if v.needs_fundamentals() && quarters.is_none() {
            list.no_fundamentals += 1;
            continue;
        }
        let growth = quarters.as_deref().map(|q| growth_on(q, next, cfg.fundamentals_lag_days)).unwrap_or_default();
        let atr = tradoor_engine::Atr::last_of(&crate::prepare::candles(&bars[k.saturating_sub(399)..=k]), 14);
        let c = Candidate { stock: i as u32, day: next, cal: 1, pdh: b.high, prev_low: b.low, prev_close: b.close, atr, avg_value, rs3m: rs[i], growth, has_fundamentals: quarters.is_some() };
        if !passes(v, &c, &prepared) {
            continue;
        }
        let near_pts = 40.0 * clamp01(1.0 - dist / near);
        let strength = 30.0 * clamp01(rs[i].unwrap_or(0.0) / 30.0);
        let g = match (growth.sales_yoy, growth.profit_yoy) {
            (Some(s), Some(p)) => (s.min(200.0) + p.min(200.0)) / 2.0,
            (Some(x), None) | (None, Some(x)) => x.min(200.0) / 2.0,
            (None, None) => 0.0,
        };
        let growth_pts = 30.0 * clamp01(g / 100.0);
        let round = |x: f64| (x * 10.0).round() / 10.0;
        picks.push(Pick {
            symbol: stocks[i].symbol.clone(),
            ticker: stocks[i].ticker.clone(),
            sector: stocks[i].sector.clone(),
            close: b.close,
            trigger: b.high,
            dist_pct: (dist * 100.0).round() / 100.0,
            atr,
            avg_value_cr: (avg_value / 1e7 * 10.0).round() / 10.0,
            rs3m: rs[i],
            sales_yoy: growth.sales_yoy,
            profit_yoy: growth.profit_yoy,
            score: round(near_pts + strength + growth_pts),
            near: round(near_pts),
            strength: round(strength),
            growth: round(growth_pts),
        });
    }
    prepared.candidates.clear();
    picks.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.symbol.cmp(&b.symbol)));
    list.picks = picks;
    list
}
