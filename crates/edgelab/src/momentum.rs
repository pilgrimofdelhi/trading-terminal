//! Cross-sectional momentum (Jegadeesh & Titman 1993; NSE's Nifty200
//! Momentum 30 in spirit): a portfolio of the strongest stocks, rebalanced
//! monthly, on daily bars, against NIFTY bought and held.
//!
//! - **Rebalance** on the last session of every `months`-th month; the scores
//!   are worked out at that close and the trades done at the **next session's
//!   open** (plus slippage), so nothing of a close is traded at that close.
//! - **Universe**, point in time at each rebalance: stocks that traded that
//!   day with a year and a month of history and a close of at least the
//!   floor price, the top `universe` by their 6-month average traded value.
//! - **Scores**: *12-1* is the return from 12 months back to 1 month back
//!   (the latest month skipped: short-term reversal); *volatility-adjusted* is
//!   the 6- and 12-month returns each over the year's annualised volatility
//!   of daily log returns, z-scored across the universe and averaged (NSE's
//!   method; its final normalisation does not change the order).
//! - **Holdings**: the top `topN`, equal weight when bought. A holding is
//!   kept while it ranks within `buffer × topN` (cuts turnover); the rest of
//!   the places go to the best-ranked names not held. Kept holdings are not
//!   resized; a new name is bought with an equal share of the equity at the
//!   open (what cash allows).
//! - **Regime** (as a second variant of each score): NIFTY's close at the
//!   rebalance under its 200-day average sells everything into cash until a
//!   rebalance finds it above again. Cash earns nothing.
//! - **Costs**: the journal's delivery charges on every order (STT both ways,
//!   stamp, exchange, SEBI, GST, DP on sales) and slippage a side.
//! - **Prices** are the store's, back-adjusted for splits and bonuses;
//!   dividends are not in them (nor in NIFTY 50's price index): both sides
//!   are price returns.
//! - **Survivorship**: stocks delisted before the store began, or never
//!   written to it, are missing; momentum's losers that left the market are
//!   among them, so results lean optimistic.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use tradoor_engine::charges::OrderFill;

use crate::config::{MomentumScore, RunConfig};
use crate::data::{DataSource, Day, DayBar, day_str};
use crate::prepare::Calendar;
use crate::run::{DataUsed, Progress, RunError, RunResult};

/// One series' figures.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    pub start: f64,
    pub end: f64,
    pub total_return_pct: f64,
    pub cagr_pct: f64,
    /// Annualised volatility of daily returns, percent.
    pub vol_pct: f64,
    pub sharpe: Option<f64>,
    pub sortino: Option<f64>,
    pub max_dd_pct: f64,
    pub worst_month_pct: f64,
    pub best_month_pct: f64,
    /// Months up, percent of months.
    pub months_up_pct: f64,
    /// Months beating the benchmark, percent (none for the benchmark itself).
    pub months_beat_pct: Option<f64>,
    /// Turnover a year: half of everything bought and sold, over the average equity, percent.
    pub turnover_pct: Option<f64>,
    pub costs: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YearRow {
    pub year: i64,
    pub ret_pct: f64,
    pub bench_pct: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Holding {
    pub symbol: String,
    pub qty: u64,
    pub entry: f64,
    pub last: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Portfolio {
    pub id: String,
    pub label: String,
    pub score: MomentumScore,
    pub regime: bool,
    pub metrics: Metrics,
    /// Equity at each session's close (rounded rupees).
    pub curve: Vec<(String, f64)>,
    pub years: Vec<YearRow>,
    pub rebalances: usize,
    /// Rebalances spent in cash by the regime filter.
    pub in_cash: usize,
    pub avg_names: f64,
    pub holdings: Vec<Holding>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bench {
    pub id: String,
    pub label: String,
    pub metrics: Metrics,
    pub curve: Vec<(String, f64)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MomentumResult {
    pub portfolios: Vec<Portfolio>,
    pub benchmarks: Vec<Bench>,
    /// Stocks scored at the average rebalance, and the rebalances.
    pub avg_universe: f64,
    pub rebalances: usize,
    pub survivorship: String,
}

fn mean(xs: &[f64]) -> f64 {
    if xs.is_empty() { 0.0 } else { xs.iter().sum::<f64>() / xs.len() as f64 }
}

fn sd(xs: &[f64]) -> f64 {
    if xs.len() < 2 {
        return 0.0;
    }
    let m = mean(xs);
    (xs.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (xs.len() - 1) as f64).sqrt()
}

/// The figures of an equity series by day (oldest first); `bench` the benchmark's on the same days.
pub fn metrics(series: &[(Day, f64)], bench: Option<&[(Day, f64)]>, rf_pct: f64) -> Metrics {
    let n = series.len();
    if n < 2 {
        return Metrics::default();
    }
    let (start, end) = (series[0].1, series[n - 1].1);
    let rets: Vec<f64> = series.windows(2).map(|w| w[1].1 / w[0].1 - 1.0).collect();
    let years = ((series[n - 1].0 - series[0].0) as f64 / 365.25).max(1.0 / 365.25);
    let cagr = ((end / start).max(1e-12).powf(1.0 / years) - 1.0) * 100.0;
    let vol = sd(&rets) * 252f64.sqrt();
    let rf_d = rf_pct / 100.0 / 252.0;
    let ann = mean(&rets) * 252.0;
    let sharpe = (vol > 0.0).then(|| (ann - rf_pct / 100.0) / vol);
    let down = (rets.iter().map(|r| (r - rf_d).min(0.0).powi(2)).sum::<f64>() / rets.len() as f64).sqrt() * 252f64.sqrt();
    let sortino = (down > 0.0).then(|| (ann - rf_pct / 100.0) / down);
    let (mut peak, mut dd) = (f64::MIN, 0.0f64);
    for (_, v) in series {
        peak = peak.max(*v);
        dd = dd.max(1.0 - v / peak);
    }
    let months = monthly(series);
    let bm = bench.map(monthly);
    let mr: Vec<f64> = months.values().copied().collect();
    Metrics {
        start,
        end,
        total_return_pct: (end / start - 1.0) * 100.0,
        cagr_pct: cagr,
        vol_pct: vol * 100.0,
        sharpe,
        sortino,
        max_dd_pct: dd * 100.0,
        worst_month_pct: if mr.is_empty() { 0.0 } else { mr.iter().copied().fold(f64::INFINITY, f64::min) * 100.0 },
        best_month_pct: if mr.is_empty() { 0.0 } else { mr.iter().copied().fold(f64::NEG_INFINITY, f64::max) * 100.0 },
        months_up_pct: if mr.is_empty() { 0.0 } else { mr.iter().filter(|r| **r > 0.0).count() as f64 / mr.len() as f64 * 100.0 },
        months_beat_pct: bm.map(|b| {
            let both: Vec<(f64, f64)> = months.iter().filter_map(|(k, v)| b.get(k).map(|x| (*v, *x))).collect();
            if both.is_empty() { 0.0 } else { both.iter().filter(|(a, b)| a > b).count() as f64 / both.len() as f64 * 100.0 }
        }),
        turnover_pct: None,
        costs: None,
    }
}

/// Month-by-month returns (month-end to month-end; the first month from the series' start).
pub fn monthly(series: &[(Day, f64)]) -> BTreeMap<(i64, u32), f64> {
    let mut ends: BTreeMap<(i64, u32), f64> = BTreeMap::new();
    for (d, v) in series {
        let (y, m, _) = tradoor_core::time::civil_from_days(*d);
        ends.insert((y, m), *v);
    }
    let mut out = BTreeMap::new();
    let mut prev = series.first().map(|s| s.1);
    for (k, v) in ends {
        if let Some(p) = prev.filter(|p| *p > 0.0) {
            out.insert(k, v / p - 1.0);
        }
        prev = Some(v);
    }
    out
}

/// Year-by-year returns.
pub fn yearly(series: &[(Day, f64)]) -> BTreeMap<i64, f64> {
    let mut ends: BTreeMap<i64, f64> = BTreeMap::new();
    for (d, v) in series {
        ends.insert(tradoor_core::time::civil_from_days(*d).0, *v);
    }
    let mut out = BTreeMap::new();
    let mut prev = series.first().map(|s| s.1);
    for (y, v) in ends {
        if let Some(p) = prev.filter(|p| *p > 0.0) {
            out.insert(y, (v / p - 1.0) * 100.0);
        }
        prev = Some(v);
    }
    out
}

/// What a stock offers at a rebalance's close.
#[derive(Clone, Copy, Debug)]
struct Inputs {
    stock: u32,
    value: f64,
    r12_1: f64,
    r6: f64,
    r12: f64,
    vol: f64,
}

/// The scores of the universe at one rebalance, best first: (stock, score).
pub fn rank(universe: &[(u32, f64, f64, f64, f64)], score: MomentumScore) -> Vec<(u32, f64)> {
    let mut out: Vec<(u32, f64)> = match score {
        MomentumScore::TwelveOne => universe.iter().map(|u| (u.0, u.1)).collect(),
        MomentumScore::VolAdjusted => {
            let ok: Vec<&(u32, f64, f64, f64, f64)> = universe.iter().filter(|u| u.4 > 0.0).collect();
            let m6: Vec<f64> = ok.iter().map(|u| u.2 / u.4).collect();
            let m12: Vec<f64> = ok.iter().map(|u| u.3 / u.4).collect();
            let (a6, s6, a12, s12) = (mean(&m6), sd(&m6), mean(&m12), sd(&m12));
            let z = |x: f64, a: f64, s: f64| if s > 0.0 { (x - a) / s } else { 0.0 };
            ok.iter().enumerate().map(|(i, u)| (u.0, 0.5 * z(m6[i], a6, s6) + 0.5 * z(m12[i], a12, s12))).collect()
        }
    };
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    out
}

/// The holdings after a rebalance: the held ones still within `keep_within`, then the best not held, `n` in all.
pub fn select(ranked: &[(u32, f64)], held: &[u32], n: usize, buffer: f64) -> Vec<u32> {
    let keep_within = (n as f64 * buffer).ceil() as usize;
    let mut out: Vec<u32> = ranked.iter().take(keep_within).map(|r| r.0).filter(|s| held.contains(s)).take(n).collect();
    for r in ranked {
        if out.len() >= n {
            break;
        }
        if !out.contains(&r.0) {
            out.push(r.0);
        }
    }
    out
}

/// A benchmark bought at the period's first close and held, on the period's days
/// (`capital` at the start; a missing day carries the last close). None when its
/// bars do not reach back to the start (a close within a week before or on the
/// first day): shown flat until its data began, its figures would be wrong.
pub fn bench_series(bars: &[DayBar], period: &[Day], capital: f64) -> Option<Vec<(Day, f64)>> {
    let first = *period.first()?;
    let k = bars.partition_point(|b| b.day <= first);
    let base = bars[..k].last().filter(|b| first - b.day <= 7 && b.close > 0.0)?.close;
    let mut j = k;
    let mut last = base;
    Some(
        period
            .iter()
            .map(|&d| {
                while j < bars.len() && bars[j].day <= d {
                    last = bars[j].close;
                    j += 1;
                }
                (d, capital * last / base)
            })
            .collect(),
    )
}

/// How deep in a ranking [`select`] can reach, whatever is held: the kept ones lie
/// within `buffer × n`, and the places left are filled from the top, skipping only
/// the kept ones, so within the first `n` ranks.
pub fn select_reach(n: usize, buffer: f64) -> usize {
    ((n as f64 * buffer).ceil() as usize).max(n)
}

struct Book {
    score: MomentumScore,
    regime: bool,
    cash: f64,
    /// Stock → (shares, average entry).
    pos: BTreeMap<u32, (u64, f64)>,
    curve: Vec<(Day, f64)>,
    traded: f64,
    costs: f64,
    rebalances: usize,
    in_cash: usize,
    names: Vec<usize>,
    /// Decided at a close, done at the next open.
    target: Option<Vec<u32>>,
}

/// Runs the momentum mode.
pub fn run(src: &dyn DataSource, cfg: &RunConfig, cancel: &AtomicBool, progress: &dyn Fn(Progress)) -> Result<RunResult, RunError> {
    let mc = &cfg.momentum;
    let capital = cfg.settings.capital;
    let stocks = src.stocks();
    let nifty = src.index_daily();
    let calendar = if nifty.is_empty() {
        let mut days = Vec::new();
        for st in &stocks {
            days.extend(src.daily(&st.symbol).iter().map(|b| b.day));
        }
        Calendar::new(days)
    } else {
        Calendar::new(nifty.iter().map(|b| b.day).collect())
    };
    let cal = &calendar.days;
    if cal.len() < 300 {
        return Err(RunError::NoData("momentum needs more than a year of daily bars".into()));
    }
    let start = cfg.from_day().map_or(cal[273.min(cal.len() - 1)], |f| f.max(cal[273.min(cal.len() - 1)]));
    let end = cfg.to_day().map_or(cal[cal.len() - 1], |t| t.min(cal[cal.len() - 1]));
    let days: Vec<usize> = (0..cal.len()).filter(|&i| cal[i] >= start && cal[i] <= end).collect();
    let (Some(&first), Some(&last)) = (days.first(), days.last()) else { return Err(RunError::NoData("no trading days in the period".into())) };
    // The rebalance closes: the last session of every `months`-th month in the period (but the last day).
    let mut rebal: Vec<usize> = Vec::new();
    let mut month_k = 0;
    for &i in &days {
        let next = cal.get(i + 1).map(|d| tradoor_core::time::civil_from_days(*d).1);
        let this = tradoor_core::time::civil_from_days(cal[i]).1;
        if i < last && next != Some(this) {
            if month_k % mc.months == 0 {
                rebal.push(i);
            }
            month_k += 1;
        }
    }
    if rebal.is_empty() {
        return Err(RunError::NoData("no rebalance in the period".into()));
    }
    // NIFTY's 200-day average at each rebalance.
    let nifty_close: Vec<Option<f64>> = {
        let mut v = vec![None; cal.len()];
        for b in &nifty {
            if let Some(i) = calendar.pos(b.day) {
                v[i] = Some(b.close);
            }
        }
        v
    };
    let regime_ok = |i: usize| -> bool {
        if i < 199 {
            return true;
        }
        let w: Vec<f64> = nifty_close[i - 199..=i].iter().flatten().copied().collect();
        match nifty_close[i] {
            Some(c) if w.len() >= 150 => c > mean(&w),
            _ => true,
        }
    };
    // Pass 1, stock by stock: each rebalance's inputs.
    let mut inputs: Vec<Vec<Inputs>> = vec![Vec::new(); rebal.len()];
    for (si, st) in stocks.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(RunError::Cancelled);
        }
        if si % 25 == 0 {
            progress(Progress { phase: "prepare".into(), done: si, total: stocks.len(), ..Progress::default() });
        }
        let bars = src.daily(&st.symbol);
        for (ri, &ci) in rebal.iter().enumerate() {
            let d = cal[ci];
            let i = bars.partition_point(|b| b.day < d);
            if bars.get(i).is_none_or(|b| b.day != d) || i < 273 {
                continue;
            }
            let c = |k: usize| bars[i - k].close;
            if c(0) < cfg.min_price || [21, 126, 252].iter().any(|k| c(*k) <= 0.0) {
                continue;
            }
            let value = bars[i + 1 - 126..=i].iter().map(|b| b.close * b.volume).sum::<f64>() / 126.0;
            let logs: Vec<f64> = bars[i - 252..=i].windows(2).filter(|w| w[0].close > 0.0 && w[1].close > 0.0).map(|w| (w[1].close / w[0].close).ln()).collect();
            inputs[ri].push(Inputs { stock: si as u32, value, r12_1: c(21) / c(252) - 1.0, r6: c(0) / c(126) - 1.0, r12: c(0) / c(252) - 1.0, vol: sd(&logs) * 252f64.sqrt() });
        }
    }
    let mut universe_sizes = Vec::new();
    #[allow(clippy::type_complexity)]
    let universes: Vec<Vec<(u32, f64, f64, f64, f64)>> = inputs
        .into_iter()
        .map(|mut v| {
            v.sort_by(|a, b| b.value.total_cmp(&a.value).then(a.stock.cmp(&b.stock)));
            v.truncate(mc.universe);
            universe_sizes.push(v.len() as f64);
            v.into_iter().map(|u| (u.stock, u.r12_1, u.r6, u.r12, u.vol)).collect()
        })
        .collect();
    // The books, and every stock any of them will hold (decided from the ranks alone).
    let mut books: Vec<Book> = Vec::new();
    for &score in &mc.scores {
        for regime in if mc.regime { vec![false, true] } else { vec![false] } {
            books.push(Book { score, regime, cash: capital, pos: BTreeMap::new(), curve: Vec::new(), traded: 0.0, costs: 0.0, rebalances: 0, in_cash: 0, names: Vec::new(), target: None });
        }
    }
    let ranks: Vec<HashMap<MomentumScore, Vec<(u32, f64)>>> = universes.iter().map(|u| mc.scores.iter().map(|s| (*s, rank(u, *s))).collect()).collect();
    // Every stock a book can come to want: not a replay of the selections (a book's real
    // holdings differ when a buy fails, e.g. a share dearer than its slot, and its later
    // choices with them), but each rebalance's top `reach` ranks, where every selection lies.
    let reach = select_reach(mc.top_n, mc.buffer);
    let mut ever: HashSet<u32> = HashSet::new();
    for r in &ranks {
        for v in r.values() {
            ever.extend(v.iter().take(reach).map(|x| x.0));
        }
    }
    // Pass 2: the held stocks' opens and closes on the calendar.
    let mut px: HashMap<u32, Vec<Option<(f64, f64)>>> = HashMap::new();
    for &s in &ever {
        let bars = src.daily(&stocks[s as usize].symbol);
        let mut v = vec![None; cal.len()];
        for b in bars {
            if let Some(i) = calendar.pos(b.day) {
                v[i] = Some((b.open, b.close));
            }
        }
        px.insert(s, v);
    }
    let slip = mc.slippage_pct / 100.0;
    let charges = &cfg.charges;
    let rebal_at: HashMap<usize, usize> = rebal.iter().enumerate().map(|(ri, ci)| (*ci, ri)).collect();
    let last_px = |s: u32, i: usize, open: bool| -> Option<f64> { px.get(&s).and_then(|v| v[..=i].iter().rev().flatten().next().map(|p| if open { p.0 } else { p.1 })) };
    for (k, &i) in days.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(RunError::Cancelled);
        }
        let day = cal[i];
        for b in books.iter_mut() {
            // The open: yesterday's decision traded.
            if let Some(target) = b.target.take() {
                let today = |s: u32| px.get(&s).and_then(|v| v[i]).map(|p| p.0);
                let held: Vec<u32> = b.pos.keys().copied().collect();
                for s in held.iter().filter(|s| !target.contains(s)) {
                    // A stock with no bar today is sold at its next open; until then it stays.
                    let Some(open) = today(*s) else { continue };
                    let (q, _) = b.pos.remove(s).unwrap_or_default();
                    let price = open * (1.0 - slip);
                    let cost = charges.estimate(&[OrderFill { buy: false, qty: q as f64, price, day: day_str(day) }], true).total;
                    b.cash += q as f64 * price - cost;
                    b.costs += cost;
                    b.traded += q as f64 * price;
                }
                let equity = b.cash + b.pos.iter().map(|(s, (q, _))| *q as f64 * last_px(*s, i, true).unwrap_or(0.0)).sum::<f64>();
                let new: Vec<u32> = target.iter().copied().filter(|s| !b.pos.contains_key(s)).collect();
                let slot = equity / mc.top_n as f64;
                let mut missed = false;
                for (j, s) in new.iter().enumerate() {
                    let Some(open) = today(*s) else {
                        missed = true;
                        continue;
                    };
                    let price = open * (1.0 + slip);
                    let budget = slot.min(b.cash / (new.len() - j) as f64 * 1.0).min(b.cash) * 0.998;
                    let q = (budget / price).floor();
                    if q < 1.0 {
                        continue;
                    }
                    let cost = charges.estimate(&[OrderFill { buy: true, qty: q, price, day: day_str(day) }], true).total;
                    b.cash -= q * price + cost;
                    b.costs += cost;
                    b.traded += q * price;
                    b.pos.insert(*s, (q as u64, price));
                }
                // Names held over, or not bought, for a missing open are tried again tomorrow.
                if missed || b.pos.keys().any(|s| !target.contains(s)) {
                    b.target = Some(target);
                }
            }
            // The close.
            let value: f64 = b.pos.iter().map(|(s, (q, _))| *q as f64 * last_px(*s, i, false).unwrap_or(0.0)).sum();
            b.curve.push((day, b.cash + value));
            if let Some(&ri) = rebal_at.get(&i) {
                b.rebalances += 1;
                let held: Vec<u32> = b.pos.keys().copied().collect();
                let t = if b.regime && !regime_ok(i) {
                    b.in_cash += 1;
                    Vec::new()
                } else {
                    select(&ranks[ri][&b.score], &held, mc.top_n, mc.buffer)
                };
                b.names.push(t.len());
                b.target = Some(t);
            }
        }
        if k % 20 == 0 || k + 1 == days.len() {
            progress(Progress { phase: "simulate".into(), done: k + 1, total: days.len(), day: Some(day_str(day)), trades: 0 });
        }
    }
    // The benchmarks, on the same days.
    let period: Vec<Day> = days.iter().map(|&i| cal[i]).collect();
    let bench_of = |bars: &[DayBar]| -> Vec<(Day, f64)> { bench_series(bars, &period, capital).unwrap_or_default() };
    let n50 = bench_of(&nifty);
    let n200_bars = src.benchmark_daily("NIFTY_200_NSEI");
    let n200 = bench_of(&n200_bars);
    let mut warnings = vec![];
    if !n200_bars.is_empty() && n200.is_empty() {
        warnings.push(format!("NIFTY 200 is kept only from {}: it does not cover the period's start, so it is left out rather than shown flat before its data.", day_str(n200_bars[0].day)));
    }
    let years_n50 = yearly(&n50);
    let mut portfolios = Vec::new();
    for b in &books {
        let years_f = ((cal[last] - cal[first]) as f64 / 365.25).max(1e-9);
        let avg_eq = mean(&b.curve.iter().map(|c| c.1).collect::<Vec<_>>());
        let mut m = metrics(&b.curve, (!n50.is_empty()).then_some(&n50[..]), mc.rf_pct);
        m.turnover_pct = (avg_eq > 0.0).then(|| b.traded / 2.0 / avg_eq / years_f * 100.0);
        m.costs = Some(b.costs);
        let name = match b.score {
            MomentumScore::TwelveOne => "12-1 month return",
            MomentumScore::VolAdjusted => "Volatility-adjusted 6 & 12 months",
        };
        let id = format!("{}{}", if b.score == MomentumScore::TwelveOne { "m12-1" } else { "mvol" }, if b.regime { "-regime" } else { "" });
        portfolios.push(Portfolio {
            id,
            label: format!("Top {} by {name}{}", mc.top_n, if b.regime { ", cash under NIFTY's 200-day" } else { "" }),
            score: b.score,
            regime: b.regime,
            metrics: m,
            curve: b.curve.iter().map(|(d, v)| (day_str(*d), v.round())).collect(),
            years: yearly(&b.curve).into_iter().map(|(y, r)| YearRow { year: y, ret_pct: r, bench_pct: years_n50.get(&y).copied() }).collect(),
            rebalances: b.rebalances,
            in_cash: b.in_cash,
            avg_names: mean(&b.names.iter().map(|x| *x as f64).collect::<Vec<_>>()),
            holdings: b.pos.iter().map(|(s, (q, e))| Holding { symbol: stocks[*s as usize].symbol.clone(), qty: *q, entry: *e, last: last_px(*s, last, false).unwrap_or(0.0) }).collect(),
        });
    }
    let mut benchmarks = Vec::new();
    for (id, label, series) in [("nifty50", "NIFTY 50 bought and held", &n50), ("nifty200", "NIFTY 200 bought and held", &n200)] {
        if series.len() >= 2 {
            benchmarks.push(Bench { id: id.into(), label: label.into(), metrics: metrics(series, None, mc.rf_pct), curve: series.iter().map(|(d, v)| (day_str(*d), v.round())).collect() });
        }
    }
    let survivorship = "Survivorship: the universe is the stocks the store has bars for today. Companies delisted, merged away or suspended before the store began are missing, and those are disproportionately past losers, so a momentum portfolio's history leans optimistic, maybe by a few percent a year. Prices are back-adjusted for splits and bonuses but carry no dividends (NIFTY's price index neither).".to_string();
    progress(Progress { phase: "done".into(), done: days.len(), total: days.len(), ..Progress::default() });
    Ok(RunResult {
        mode: crate::config::Mode::Momentum,
        setup: "momentum".into(),
        setup_name: "Cross-sectional momentum".into(),
        from: Some(day_str(cal[first])),
        to: Some(day_str(cal[last])),
        days: days.len(),
        data: DataUsed { prep: crate::prepare::PrepCounts { stocks: stocks.len(), ..Default::default() }, ..DataUsed::default() },
        variants: Vec::new(),
        notes: vec![
            format!("Rebalanced every {} month(s) on the month's last session; scores at that close, trades at the next open with {}% slippage a side and the journal's delivery charges.", mc.months, mc.slippage_pct),
            format!("Universe at each rebalance: the {} most traded stocks over 6 months (point in time) with a year and a month of history and a close ≥ ₹{}.", mc.universe, cfg.min_price),
            format!("Top {} held, equal weight when bought; a holding stays while it ranks within the top {:.0}; kept holdings are not resized.", mc.top_n, (mc.top_n as f64 * mc.buffer).ceil()),
            format!("Sharpe and Sortino against a risk-free {}% a year; cash earns nothing.", mc.rf_pct),
            "Both sides are price returns: dividends are in neither the stocks' prices nor NIFTY's index.".into(),
        ],
        warnings: std::iter::once(survivorship.clone()).chain(warnings).collect(),
        matrix: None,
        plans: None,
        exit_plan: None,
        entry_plan: None,
        parts: None,
        momentum: Some(MomentumResult { portfolios, benchmarks, avg_universe: mean(&universe_sizes), rebalances: rebal.len(), survivorship }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scores_rank_and_the_buffer_keeps_holdings() {
        // (stock, 12-1, 6m, 12m, vol)
        let u = vec![(1, 0.50, 0.2, 0.6, 0.30), (2, 0.40, 0.3, 0.5, 0.20), (3, 0.30, 0.1, 0.3, 0.10), (4, 0.20, 0.0, 0.1, 0.40), (5, -0.1, -0.1, -0.2, 0.25)];
        let r = rank(&u, MomentumScore::TwelveOne);
        assert_eq!(r.iter().map(|x| x.0).collect::<Vec<_>>(), [1, 2, 3, 4, 5]);
        // Vol-adjusted: 6m/vol = .67, 1.5, 1, 0, −.4; 12m/vol = 2, 2.5, 3, .25, −.8: stock 2 then 3 then 1.
        let v = rank(&u, MomentumScore::VolAdjusted);
        assert_eq!(v.iter().map(|x| x.0).take(3).collect::<Vec<_>>(), [2, 3, 1]);
        // Top 2 with a 1.5× buffer (keep within 3): holding 3 and 5; 3 is kept (rank 3), 5 goes, 1 comes in.
        assert_eq!(select(&r, &[3, 5], 2, 1.5), [3, 1]);
        assert_eq!(select(&r, &[], 2, 1.5), [1, 2]);
    }

    #[test]
    fn every_selection_lies_within_its_reach() {
        // Whatever a book holds (its real holdings drift from the plan when a buy fails),
        // what it selects is among the top `select_reach` ranks: those are the prices loaded.
        let ranked: Vec<(u32, f64)> = (0..60).map(|i| (i, 100.0 - i as f64)).collect();
        let mut seed = 0x9e37_79b9_u64;
        for _ in 0..2000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let n = 1 + (seed % 10) as usize;
            let buffer = 1.0 + (seed >> 8) as f64 % 200.0 / 100.0;
            let held: Vec<u32> = (0..60).filter(|i| (seed >> (i % 50)) & 3 == 0).take(n).collect();
            let reach = select_reach(n, buffer);
            let top: Vec<u32> = ranked.iter().take(reach).map(|r| r.0).collect();
            let out = select(&ranked, &held, n, buffer);
            assert!(out.iter().all(|s| top.contains(s)), "n {n} buffer {buffer} held {held:?} → {out:?} beyond {reach}");
        }
        // The case that broke the old replay: planned {0, 1}, but 1 was never bought; the next
        // ranking keeps 0 and fills with 2, a name the plan never chose.
        assert_eq!(select(&ranked, &[0], 2, 1.5), [0, 1]);
        let later: Vec<(u32, f64)> = [(2, 9.0), (0, 8.0), (1, 7.0), (3, 6.0)].into();
        assert_eq!(select(&later, &[0], 2, 1.5), [0, 2]);
        assert_eq!(select(&later, &[0, 1], 2, 1.5), [0, 1]);
        assert!(select_reach(2, 1.5) >= 3);
    }

    #[test]
    fn a_benchmark_must_cover_the_period() {
        let bar = |day: Day, close: f64| DayBar { day, open: close, high: close, low: close, close, volume: 0.0 };
        let period: Vec<Day> = vec![100, 101, 102, 105];
        // Kept from day 102 only: not drawn flat at the capital for days 100-101 and judged on that.
        assert_eq!(bench_series(&[bar(102, 50.0), bar(105, 55.0)], &period, 1000.0), None);
        // From before the start: bought at the first day's close, carried over a missing day.
        let s = bench_series(&[bar(90, 40.0), bar(100, 50.0), bar(102, 60.0), bar(105, 55.0)], &period, 1000.0).unwrap();
        assert_eq!(s, vec![(100, 1000.0), (101, 1000.0), (102, 1200.0), (105, 1100.0)]);
        // The index's day off on the first day: its close before it is the price paid.
        let s = bench_series(&[bar(98, 50.0), bar(101, 55.0)], &period, 1000.0).unwrap();
        assert_eq!(s[0], (100, 1000.0));
        assert_eq!(s[1], (101, 1100.0));
        // A close weeks before the start is no base.
        assert_eq!(bench_series(&[bar(60, 50.0), bar(101, 55.0)], &period, 1000.0), None);
        assert_eq!(bench_series(&[], &period, 1000.0), None);
    }

    #[test]
    fn metrics_by_hand() {
        // 100 → 110 → 99 → 121 over three days a year apart (CAGR over 3 years: 1.21^(1/3) − 1).
        let s = vec![(0, 100.0), (365, 110.0), (730, 99.0), (1096, 121.0)];
        let m = metrics(&s, None, 0.0);
        assert!((m.total_return_pct - 21.0).abs() < 1e-9);
        assert!((m.cagr_pct - (1.21f64.powf(365.25 / 1096.0) - 1.0) * 100.0).abs() < 1e-9);
        assert!((m.max_dd_pct - 10.0).abs() < 1e-9, "110 → 99");
        // Monthly: Jan 1970 from 100 to 100 (one point), then each new month's end over the last.
        let mo = monthly(&s);
        assert_eq!(mo.len(), 4);
        assert!((m.worst_month_pct + 10.0).abs() < 1e-9 && (m.best_month_pct - 100.0 * (121.0 / 99.0 - 1.0)).abs() < 1e-9);
        let y = yearly(&s);
        assert!((y[&1971] - 10.0).abs() < 1e-9 && (y[&1972] + 10.0).abs() < 1e-9);
        // Against a flat benchmark it beats in the up months only.
        let flat: Vec<(Day, f64)> = s.iter().map(|x| (x.0, 100.0)).collect();
        assert_eq!(metrics(&s, Some(&flat), 0.0).months_beat_pct, Some(50.0));
    }
}
