//! A whole run: the daily pass ([`crate::prepare`]), then the sessions in
//! order. Each session's candidates (a stock that passed at least one
//! variant's daily filters) get their 5-min bars read once, RVol worked out
//! from the 30 sessions before only, and every variant's book trades the
//! session over the cases its own filters pass. Memory is bounded by a
//! session's cases, not the period.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use tradoor_brokers::rvol::{baseline, rvol};
use tradoor_core::Candle;
use tradoor_core::time::MINUTE;
use tradoor_engine::{Sma, Trail5m};

use crate::config::{RunConfig, Variant};
use crate::data::{DataSource, Day, day_of_ms, day_str};
use crate::prepare::{Candidate, PrepCounts, Prepared, passes, prepare};
use crate::setup::setup_of;
use crate::sim::{Case, Counters, EntryMeta, MarketDay, TradeRecord, VariantSim};
pub use crate::sim::EquityPoint;
use crate::stats::{self, Bin, CurvePoint, Row, Summary, Verdict};

/// Sessions before a day whose 5-min bars make its RVol baseline (rvol.rs's look-back).
pub const RVOL_LOOK_BACK: usize = 30;
/// 5-min bars before the session that warm the trail up (the live engine's 120).
pub const TRAIL_SEED: usize = 120;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// `prepare` (the daily pass), `simulate`, `done`; the swing plans' own: `delisted`, `entries`, `exits`, `building`,
    /// `account`, `earlier`; and my exit plan's: `draws`, `myexits`, `myaccount`; and my entry's: `setups`, `mysetups`, `myaccount`.
    pub phase: String,
    pub done: usize,
    pub total: usize,
    /// The day being simulated.
    pub day: Option<String>,
    pub trades: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataUsed {
    #[serde(flatten)]
    pub prep: PrepCounts,
    /// Candidate stock-days read at 5-min, and those without bars or without an RVol baseline.
    pub cases: usize,
    pub no_intraday: usize,
    pub no_baseline: usize,
    pub intraday_from: Option<String>,
    pub intraday_to: Option<String>,
    pub fundamentals_from: Option<String>,
    /// Whether NIFTY's 5-min bars were there for the intraday market checks.
    pub nifty_intraday_days: usize,
    /// Over the period's sessions: stock-days liquid and priced enough at the
    /// time, and those of them with 5-min bars kept (the rest cannot be tested).
    pub liquid_stock_days: usize,
    pub liquid_with_intraday: usize,
}

/// Below this share of the period's liquid stock-days with 5-min bars, a run warns that its universe is incomplete.
pub const MIN_INTRADAY_COVERAGE: f64 = 0.9;
/// Above this share of a growth variant's candidates left out for want of results, it warns.
pub const MAX_NO_FUNDAMENTALS: f64 = 0.2;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VariantResult {
    pub id: String,
    pub label: String,
    pub filters: Vec<String>,
    /// The period it was run over (a growth filter starts once results are usable).
    pub from: Option<String>,
    pub to: Option<String>,
    /// The out-of-sample part starts on this day.
    pub split: Option<String>,
    pub summary: Summary,
    pub in_sample: Summary,
    pub out_sample: Summary,
    pub verdict: Verdict,
    pub curve: Vec<CurvePoint>,
    pub histogram: Vec<Bin>,
    pub breakdowns: BTreeMap<String, Vec<Row>>,
    pub counters: Counters,
    /// Candidate stock-days its daily filters passed, and those left out for want of results.
    pub watched: usize,
    pub no_fundamentals: usize,
    pub trades: Vec<TradeRecord>,
    /// When the trades kept are fewer than the trades the figures are on (a shortlist pair keeps its latest).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trades_total: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunResult {
    /// What was tested; old runs are the universe mode.
    #[serde(default)]
    pub mode: crate::config::Mode,
    pub setup: String,
    pub setup_name: String,
    pub from: Option<String>,
    pub to: Option<String>,
    pub days: usize,
    pub data: DataUsed,
    pub variants: Vec<VariantResult>,
    /// The assumptions this run made, in plain words.
    pub notes: Vec<String>,
    /// What makes this run's figures less trustworthy than they look (shown above the results).
    #[serde(default)]
    pub warnings: Vec<String>,
    /// The shortlist mode's matrix (its pairs are `variants`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matrix: Option<crate::matrix::Matrix>,
    /// The momentum mode's portfolios and benchmark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub momentum: Option<crate::momentum::MomentumResult>,
    /// The swing plans' answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plans: Option<crate::plans::PlansResult>,
    /// My exit plan's answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_plan: Option<crate::plans::mine::MineResult>,
    /// My entry and exit's answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_plan: Option<crate::plans::setups::SetupsResult>,
    /// Buying in parts's answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<crate::plans::parts::PartsResult>,
}

#[derive(Debug, PartialEq)]
pub enum RunError {
    Cancelled,
    Invalid(String),
    NoData(String),
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunError::Cancelled => f.write_str("cancelled"),
            RunError::Invalid(e) | RunError::NoData(e) => f.write_str(e),
        }
    }
}

/// A candidate's session at 5-min: its bars, RVol at each close and the trail's warm-up.
pub fn load_case(src: &dyn DataSource, p: &Prepared, c: &Candidate, index: usize, trail_ema: u32) -> Result<Case, &'static str> {
    let cal = &p.calendar.days;
    let first = cal[c.cal.saturating_sub(RVOL_LOOK_BACK)];
    let bars = src.intraday(&p.symbols[c.stock as usize], first, c.day);
    let (today, sessions) = split_sessions(bars, &cal[c.cal.saturating_sub(RVOL_LOOK_BACK)..c.cal], c.day);
    let (bars, rvol, trail0) = session_case(today, &sessions, trail_ema)?;
    Ok(Case { cand: index, stock: c.stock, symbol: p.symbols[c.stock as usize].clone(), sector: p.sectors[c.stock as usize].clone(), bars, rvol, trail0, pdh: c.pdh, atr: c.atr })
}

/// A stock's 5-min bars split into `day`'s (sorted) and each of `before`'s (calendar days, in order; empty where none).
pub fn split_sessions(bars: Vec<Candle>, before: &[Day], day: Day) -> (Vec<Candle>, Vec<Vec<Candle>>) {
    let mut by_day: BTreeMap<Day, Vec<Candle>> = before.iter().map(|d| (*d, Vec::new())).collect();
    let mut today = Vec::new();
    for b in bars {
        let d = day_of_ms(b.open_time);
        if d == day {
            today.push(b);
        } else if let Some(v) = by_day.get_mut(&d) {
            v.push(b);
        }
    }
    today.sort_by_key(|b| b.open_time);
    (today, by_day.into_values().collect())
}

/// A session ready to trade from its bars and the sessions before it: RVol at
/// each close against rvol.rs's baseline of those sessions (nothing after the
/// bar read), and the 5-min trail warmed on the last 120 bars before it.
#[allow(clippy::type_complexity)]
pub fn session_case(today: Vec<Candle>, sessions: &[Vec<Candle>], trail_ema: u32) -> Result<(Vec<Candle>, Vec<Option<f64>>, Trail5m), &'static str> {
    if today.is_empty() {
        return Err("noIntraday");
    }
    let Some(base) = baseline(sessions) else { return Err("noBaseline") };
    let mut cum = 0.0;
    let rv: Vec<Option<f64>> = today
        .iter()
        .map(|b| {
            cum += b.volume.max(0.0);
            rvol(&base, cum, b.open_time + 5 * MINUTE).map(|r| r.rvol)
        })
        .collect();
    let seed: Vec<&Candle> = sessions.iter().flatten().collect();
    let mut trail = Trail5m::new(trail_ema);
    for b in &seed[seed.len().saturating_sub(TRAIL_SEED)..] {
        // The level is not kept: the multiple does not change the state.
        trail.update(b, 1.0);
    }
    Ok((today, rv, trail))
}

fn meta_of(c: &Candidate, p: &Prepared) -> EntryMeta {
    let prev = c.cal.checked_sub(1);
    EntryMeta {
        nifty_above_sma: prev.and_then(|i| p.market.above_sma(i)),
        breadth: prev.and_then(|i| p.market.breadth[i]),
        rs3m: c.rs3m,
        sales_yoy: c.growth.sales_yoy,
        profit_yoy: c.growth.profit_yoy,
        ..EntryMeta::default()
    }
}

/// What the market said before and during session `day` (calendar index `cal_i`),
/// with the daily bars of the stocks held overnight.
pub fn market_day(src: &dyn DataSource, p: &Prepared, cfg: &RunConfig, cal_i: usize, day: Day, held_stocks: &HashSet<u32>) -> MarketDay {
    let nifty_bars = src.index_intraday(day, day);
    let prev = cal_i.checked_sub(1);
    let nifty_closes: Vec<f64> = p.market.nifty[..cal_i].iter().flatten().map(|b| b.close).collect();
    let mut held: HashMap<u32, (Option<crate::data::DayBar>, Option<f64>)> = HashMap::new();
    for &st in held_stocks {
        let bars = p.daily.get(&st);
        let today = bars.and_then(|b| b.iter().find(|x| x.day == day).copied());
        let prev_low = bars.and_then(|b| b.iter().rev().find(|x| x.day < day).map(|x| x.low));
        held.insert(st, (today, prev_low));
    }
    MarketDay {
        day,
        nifty_bars,
        nifty_prev_close: prev.and_then(|i| p.market.nifty[i]).map(|b| b.close),
        nifty_open: p.market.nifty[cal_i].map(|b| b.open),
        nifty_close: p.market.nifty[cal_i].map(|b| b.close),
        nifty_sma: Sma::last_of(&nifty_closes, cfg.settings.market_sma),
        nifty_above_sma: prev.and_then(|i| p.market.above_sma(i)),
        breadth: prev.and_then(|i| p.market.breadth[i]),
        held,
    }
}

/// The notes every run carries: what it assumes.
pub fn notes(cfg: &RunConfig) -> Vec<String> {
    let mut n = vec![
        "Rules are the live engine's (tradoor-engine): entry evaluate_bar, sizing and the risk book's checks, the position manager's stop, +4% partial, breakeven, 5-min trail and 15:15 square-off.".to_string(),
        "Entry: a limit at the trigger bar's close + 0.1%, filled in the next 5-min bar if its range reaches it (at the open plus slippage when the open is under the limit), else cancelled; the stock may signal again later.".to_string(),
        match cfg.stress.fill {
            crate::config::FillRule::Default => "A bar's path is open, low, high, close when it closed up (open, high, low, close when down): a stop and a target in one bar are taken in that order. On an entry bar that closed up the low is taken to come before the entry, so it cannot stop the trade out; columns marked stop first walk every bar open, (a buy-stop's trigger), low, high, close instead.".to_string(),
            crate::config::FillRule::StopFirst => "Stress: stop first. Every 5-min bar is walked open, (a buy-stop's trigger, when reached), low, high, close: a stop within a bar's range is taken before any target or partial, and the entry bar's low is taken to come after the entry (the stop is hit when that low reaches it).".to_string(),
        },
        format!(
            "Slippage {}% a side{} on every fill but limit fills at their limit; charges by the journal's model (brokerage, STT, exchange, SEBI, GST, stamp, DP).",
            cfg.slippage_pct * cfg.stress.slippage_mult,
            if (cfg.stress.slippage_mult - 1.0).abs() > 1e-9 { format!(" ({}× the {}% set, a stress test)", cfg.stress.slippage_mult, cfg.slippage_pct) } else { String::new() }
        ),
        format!("Universe: stocks with daily bars on the day (delisted ones the data lacks are missing: survivorship bias), 20-day average traded value ≥ ₹{} cr, previous close ≥ ₹{}.", cfg.min_avg_value_cr, cfg.min_price),
        "RVol at each 5-min close from the 30 sessions before the day only (rvol.rs's baseline), the REST 09:15 bar's pre-open counted both in the baseline and the day.".to_string(),
        format!("At most {} entries a day; signals at one close in order of RVol; entries waiting count toward open risk.", cfg.max_trades_per_day),
        format!("Quarterly results count from the quarter's end + {} days (real filing dates are not kept); screener.in pages hold about 13 quarters, so a growth filter covers about the last 2½ years.", cfg.fundamentals_lag_days),
        "Capital stays the settings' figure (no compounding): returns are on that capital.".to_string(),
        "Quarterly figures are as the screener.in page shows them today: a restated quarter replaces what was first reported, and the page's choice of consolidated or standalone holds for every quarter.".to_string(),
        "The expectancy's 90% interval resamples whole days (all of a day's trades together): breakouts of one day move together.".to_string(),
    ];
    if cfg.carry {
        n.push(format!(
            "Carry on: the 15:00 review with every stock taken as MTF-eligible{}, no results/board-meeting check (dates not kept), margin assumed; held days run on daily bars (gap at the open, then the day's range), MTF interest {}% a year on the financed {:.0}%.",
            if cfg.assume_mtf_eligible { "" } else { " (off: none carried)" },
            cfg.mtf_interest_pa,
            (1.0 - 1.0 / cfg.mtf_leverage) * 100.0
        ));
    } else {
        n.push("Carry off: every trade is squared off at 15:15 (the 15:00 review's MTF eligibility and results dates are not kept historically).".to_string());
    }
    n
}

/// Runs `cfg` over `src` in its mode. `progress` is called often; `cancel` is read between stocks and sessions.
pub fn run(src: &dyn DataSource, cfg: &RunConfig, cancel: &AtomicBool, progress: &dyn Fn(Progress)) -> Result<RunResult, RunError> {
    cfg.validate().map_err(RunError::Invalid)?;
    match cfg.mode {
        crate::config::Mode::Universe => run_universe(src, cfg, cancel, progress),
        crate::config::Mode::Shortlists => crate::shortlist::run(src, cfg, cancel, progress),
        crate::config::Mode::Momentum => crate::momentum::run(src, cfg, cancel, progress),
        crate::config::Mode::Plans => crate::plans::run(src, cfg, cancel, progress),
        crate::config::Mode::ExitPlan => crate::plans::mine::run(src, cfg, cancel, progress),
        crate::config::Mode::EntryPlan => crate::plans::setups::run(src, cfg, cancel, progress),
        crate::config::Mode::Parts => crate::plans::parts::run(src, cfg, cancel, progress),
    }
}

/// The universe mode: a setup and its variants over every liquid stock.
fn run_universe(src: &dyn DataSource, cfg: &RunConfig, cancel: &AtomicBool, progress: &dyn Fn(Progress)) -> Result<RunResult, RunError> {
    let setup = setup_of(&cfg.setup).ok_or_else(|| RunError::Invalid("no such setup".into()))?;
    let tick = |done: usize, total: usize| {
        if done.is_multiple_of(25) || done == total {
            progress(Progress { phase: "prepare".into(), done, total, ..Progress::default() })
        }
    };
    let p = prepare(src, cfg, setup, cancel, &tick).ok_or(RunError::Cancelled)?;
    if p.calendar.days.is_empty() {
        return Err(RunError::NoData("no daily bars: nothing to test on".into()));
    }
    // The period: the configured one, within the days that have 5-min bars (with a month for RVol's baseline).
    let intraday_from = p.intraday.iter().flatten().map(|s| s.0).min();
    let intraday_to = p.intraday.iter().flatten().map(|s| s.1).max();
    let (Some(i_from), Some(i_to)) = (intraday_from, intraday_to) else {
        return Err(RunError::NoData("no 5-min bars kept for any stock: the entry rule needs them".into()));
    };
    let cal = &p.calendar.days;
    let warm = p.calendar.pos(i_from).or_else(|| cal.iter().position(|d| *d >= i_from)).map_or(i_from, |k| cal[(k + 10).min(cal.len() - 1)]);
    let start = cfg.from_day().map_or(warm, |f| f.max(warm));
    let end = cfg.to_day().map_or(i_to, |t| t.min(i_to));
    let days: Vec<(usize, Day)> = cal.iter().copied().enumerate().filter(|(_, d)| *d >= start && *d <= end).collect();
    if days.is_empty() {
        return Err(RunError::NoData(format!("no trading days with 5-min bars in the period (5-min bars kept {} to {})", day_str(i_from), day_str(i_to))));
    }
    let cfg_arc = Arc::new(cfg.clone());
    let starts: Vec<Day> = cfg.variants.iter().map(|v| if v.needs_fundamentals() { p.fundamentals_from.map_or(Day::MAX, |f| f.max(start)) } else { start }).collect();
    let mut sims: Vec<VariantSim> = cfg.variants.iter().map(|v| VariantSim::new(v.clone(), cfg_arc.clone(), setup)).collect();
    let mut watched = vec![0usize; sims.len()];
    let mut no_fund = vec![0usize; sims.len()];
    let mut considered = vec![0usize; sims.len()];
    let mut used = DataUsed { prep: p.counts.clone(), intraday_from: Some(day_str(i_from)), intraday_to: Some(day_str(i_to)), fundamentals_from: p.fundamentals_from.map(day_str), ..DataUsed::default() };
    let mut ci = p.candidates.partition_point(|c| c.day < start);
    let total = days.len();
    for (k, &(cal_i, day)) in days.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(RunError::Cancelled);
        }
        // Today's candidates, each with the variants it passes.
        let mut cases: Vec<(Case, Vec<bool>)> = Vec::new();
        while ci < p.candidates.len() && p.candidates[ci].day == day {
            let c = &p.candidates[ci];
            let pass: Vec<bool> = cfg
                .variants
                .iter()
                .enumerate()
                .map(|(vi, v)| {
                    if day < starts[vi] {
                        return false;
                    }
                    considered[vi] += 1;
                    if v.needs_fundamentals() && !c.has_fundamentals {
                        no_fund[vi] += 1;
                        return false;
                    }
                    passes(v, c, &p)
                })
                .collect();
            let covered = p.intraday[c.stock as usize].is_some_and(|(a, b)| day >= a && day <= b);
            if pass.iter().any(|x| *x) {
                if !covered {
                    used.no_intraday += 1;
                } else {
                    match load_case(src, &p, c, ci, cfg.settings.trail_ema) {
                        Ok(case) => {
                            used.cases += 1;
                            cases.push((case, pass));
                        }
                        Err("noBaseline") => used.no_baseline += 1,
                        Err(_) => used.no_intraday += 1,
                    }
                }
            }
            ci += 1;
        }
        // The market's day.
        let held_stocks: HashSet<u32> = sims.iter().flat_map(|s| s.held_stocks()).collect();
        let m = market_day(src, &p, cfg, cal_i, day, &held_stocks);
        used.nifty_intraday_days += !m.nifty_bars.is_empty() as usize;
        for (vi, sim) in sims.iter_mut().enumerate() {
            if day < starts[vi] {
                continue;
            }
            let mine: Vec<(&Case, EntryMeta)> = cases.iter().filter(|(_, pass)| pass[vi]).map(|(c, _)| (c, meta_of(&p.candidates[c.cand], &p))).collect();
            watched[vi] += mine.len();
            sim.run_day(&m, &mine);
        }
        progress(Progress { phase: "simulate".into(), done: k + 1, total, day: Some(day_str(day)), trades: sims.iter().map(|s| s.trades.len()).sum() });
    }
    let last = days.last().map(|d| d.1).unwrap_or(end);
    for s in &mut sims {
        s.finish(last);
    }
    for &(cal_i, _) in &days {
        let (l, w) = p.liquid.get(cal_i).copied().unwrap_or_default();
        used.liquid_stock_days += l as usize;
        used.liquid_with_intraday += w as usize;
    }
    let warnings = warnings(cfg, &used, &considered, &no_fund);
    let all_days: Vec<Day> = days.iter().map(|d| d.1).collect();
    let variants = sims.into_iter().enumerate().map(|(vi, sim)| result_of(sim, cfg, &all_days, starts[vi], watched[vi], no_fund[vi])).collect();
    progress(Progress { phase: "done".into(), done: total, total, ..Progress::default() });
    Ok(RunResult {
        mode: crate::config::Mode::Universe,
        matrix: None,
        momentum: None,
        plans: None,
        exit_plan: None,
        entry_plan: None,
        parts: None,
        setup: setup.id().into(),
        setup_name: setup.name().into(),
        from: Some(day_str(days[0].1)),
        to: Some(day_str(last)),
        days: days.len(),
        data: used,
        variants,
        notes: notes(cfg),
        warnings,
    })
}

/// What could make a run look better than the rule is: an incomplete universe
/// (the 5-min store and the results are fetched biggest-today first, so a
/// partial store is a list of today's winners), growth variants on fewer
/// stocks than the rest, and picking the best of several variants.
pub fn warnings(cfg: &RunConfig, used: &DataUsed, considered: &[usize], no_fund: &[usize]) -> Vec<String> {
    let mut w = Vec::new();
    if used.liquid_stock_days > 0 {
        let share = used.liquid_with_intraday as f64 / used.liquid_stock_days as f64;
        if share < MIN_INTRADAY_COVERAGE {
            w.push(format!(
                "Incomplete universe: only {:.0}% of the stock-days liquid enough at the time have 5-min bars kept ({} of {}). The 5-min history is downloaded busiest-by-today's-turnover first, so a partial store holds mostly stocks that did well since: results lean optimistic until the download is complete.",
                share * 100.0,
                used.liquid_with_intraday,
                used.liquid_stock_days
            ));
        }
    }
    for (vi, v) in cfg.variants.iter().enumerate() {
        let (c, n) = (considered.get(vi).copied().unwrap_or(0), no_fund.get(vi).copied().unwrap_or(0));
        if v.needs_fundamentals() && c > 0 && n as f64 / c as f64 > MAX_NO_FUNDAMENTALS {
            w.push(format!(
                "{}: {:.0}% of its candidate stock-days were left out for want of quarterly results. Results are fetched biggest companies (by today's size) first, so this variant is tested mostly on today's large companies, not on the same stocks as a variant without a growth filter: part of any difference is the universe.",
                v.label,
                n as f64 / c as f64 * 100.0
            ));
        }
    }
    if cfg.variants.len() > 1 {
        w.push(format!(
            "{} variants compared on the same data: the best of several looks better than it is by chance alone. Prefer a variant whose out-of-sample result holds, decide before looking again, and confirm on paper.",
            cfg.variants.len()
        ));
    }
    w
}

fn bucket(x: Option<f64>, edges: &[(f64, &str)], none: &str) -> String {
    match x {
        None => none.into(),
        Some(v) => edges.iter().rev().find(|(e, _)| v >= *e).map_or(edges[0].1, |(_, l)| l).into(),
    }
}

fn time_bucket(ts: i64) -> String {
    let m = tradoor_engine::price::ist_minute(ts);
    match m {
        ..600 => "09:15–10:00",
        600..660 => "10:00–11:00",
        660..720 => "11:00–12:00",
        720..780 => "12:00–13:00",
        _ => "13:00–14:05",
    }
    .into()
}

/// Every breakdown of a set of trades.
pub fn breakdowns(trades: &[&TradeRecord]) -> BTreeMap<String, Vec<Row>> {
    let mut b = BTreeMap::new();
    b.insert("year".into(), stats::breakdown(trades, |t| t.day[..4].to_string()));
    b.insert("month".into(), stats::breakdown(trades, |t| t.day[..7].to_string()));
    b.insert("sector".into(), stats::breakdown(trades, |t| t.sector.clone().unwrap_or_else(|| "Unknown".into())));
    b.insert(
        "regime".into(),
        stats::breakdown(trades, |t| match t.meta.nifty_above_sma {
            Some(true) => "NIFTY above 50-DMA".into(),
            Some(false) => "NIFTY below 50-DMA".into(),
            None => "Unknown".into(),
        }),
    );
    b.insert("breadth".into(), stats::breakdown(trades, |t| bucket(t.meta.breadth, &[(0.0, "< 30%"), (30.0, "30–50%"), (50.0, "50–70%"), (70.0, "≥ 70%")], "Unknown")));
    b.insert("rvol".into(), stats::breakdown(trades, |t| bucket(Some(t.meta.rvol), &[(0.0, "< 3"), (3.0, "3–5"), (5.0, "5–10"), (10.0, "≥ 10")], "Unknown")));
    b.insert("entryTime".into(), stats::breakdown(trades, |t| time_bucket(t.entry_ts)));
    b.insert("exit".into(), stats::breakdown(trades, |t| if t.carried { format!("carried, then {}", t.exit_reason) } else { t.exit_reason.clone() }));
    b.insert("partial".into(), stats::breakdown(trades, |t| if t.partial { "Partial booked".into() } else { "No partial".into() }));
    b.insert("entryNo".into(), stats::breakdown(trades, |t| if t.meta.entry_no > 1 { "Re-entry".into() } else { "First entry".into() }));
    b.insert("stopBasis".into(), stats::breakdown(trades, |t| t.stop_basis.clone()));
    if trades.iter().any(|t| t.meta.rank.is_some()) {
        b.insert("rank".into(), stats::breakdown(trades, |t| bucket(t.meta.rank.map(f64::from), &[(1.0, "1–5"), (6.0, "6–15"), (16.0, "16–50"), (51.0, "51+")], "Unknown")));
    }
    if trades.iter().any(|t| t.meta.or_rvol.is_some()) {
        b.insert("orRvol".into(), stats::breakdown(trades, |t| bucket(t.meta.or_rvol, &[(0.0, "< 2"), (2.0, "2–4"), (4.0, "4–8"), (8.0, "≥ 8")], "Unknown")));
    }
    b
}

fn result_of(sim: VariantSim, cfg: &RunConfig, all_days: &[Day], start: Day, watched: usize, no_fund: usize) -> VariantResult {
    result_from(&sim.variant, &sim.trades, &sim.equity, &sim.counters, cfg, all_days, start, watched, no_fund)
}

/// A book's result from its trades, its equity curve and its counters.
#[allow(clippy::too_many_arguments)]
pub fn result_from(v: &Variant, trades: &[TradeRecord], equity: &[crate::sim::EquityPoint], counters: &Counters, cfg: &RunConfig, all_days: &[Day], start: Day, watched: usize, no_fund: usize) -> VariantResult {
    let days: Vec<Day> = all_days.iter().copied().filter(|d| *d >= start).collect();
    let split = stats::split_day(&days, cfg.oos_fraction);
    let capital = cfg.settings.capital;
    let refs: Vec<&TradeRecord> = trades.iter().collect();
    let is_in = |t: &&TradeRecord| split.is_none_or(|s| crate::data::parse_day(&t.day).unwrap_or(0) < s);
    let ins: Vec<&TradeRecord> = refs.iter().copied().filter(is_in).collect();
    let outs: Vec<&TradeRecord> = refs.iter().copied().filter(|t| !is_in(t)).collect();
    let eq_in: Vec<_> = equity.iter().copied().filter(|e| split.is_none_or(|s| e.day < s)).collect();
    let eq_out: Vec<_> = equity.iter().copied().filter(|e| split.is_some_and(|s| e.day >= s)).collect();
    let summary = stats::summarise(&refs, equity, capital, cfg.bootstrap);
    let in_sample = stats::summarise(&ins, &eq_in, capital, cfg.bootstrap);
    // Out of sample starts from the equity it reached, so its drawdown and return are its own.
    let out_base = eq_in.last().map_or(capital, |e| e.equity);
    let rebased: Vec<_> = eq_out.iter().map(|e| crate::sim::EquityPoint { equity: e.equity - out_base + capital, ..*e }).collect();
    let out_sample = stats::summarise(&outs, &rebased, capital, cfg.bootstrap);
    let verdict = stats::verdict(&summary, &in_sample, &out_sample);
    let mut trades = trades.to_vec();
    trades.sort_by_key(|t| (t.entry_ts, t.id.clone()));
    VariantResult {
        id: v.id.clone(),
        label: v.label.clone(),
        filters: v.filters.iter().map(|f| f.label()).collect(),
        from: days.first().map(|d| day_str(*d)),
        to: days.last().map(|d| day_str(*d)),
        split: split.map(day_str),
        curve: stats::curve(equity),
        histogram: stats::histogram(&refs),
        breakdowns: breakdowns(&refs),
        summary,
        in_sample,
        out_sample,
        verdict,
        counters: counters.clone(),
        watched,
        no_fundamentals: no_fund,
        trades,
        trades_total: None,
    }
}
