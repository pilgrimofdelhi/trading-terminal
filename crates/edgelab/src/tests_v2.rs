//! The shortlist mode, the entry models and momentum: hand-made sessions and
//! whole runs on the synthetic market.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use tradoor_core::Candle;
use tradoor_core::time::MINUTE;

use crate::config::{DIP_DEFAULT, ExitVariant, FillRule, Mode, Model, ModelSpec, ORB_PAPER, OrbStop, RunConfig, ShortlistConfig, Stress, Variant};
use crate::data::{Day, parse_day, session_open_ms};
use crate::prepare::Calendar;
use crate::setup::{PDH_BREAKOUT, setup_of};
use crate::sim::{Case, EntryMeta, MarketDay, VariantSim};
use crate::synth::{Phases, Spec, SynthMarket, generate};

fn day() -> Day {
    parse_day("2024-06-03").unwrap()
}

fn at(slot: i64) -> i64 {
    session_open_ms(day()) + slot * 5 * MINUTE
}

fn candle(t: i64, o: f64, h: f64, l: f64, c: f64) -> Candle {
    Candle { open_time: t, open: o, high: h, low: l, close: c, volume: 1000.0, quote_volume: None, taker_buy: None }
}

/// 75 bars: the given ones by slot, the rest flat at the last close.
fn session(given: &[(i64, f64, f64, f64, f64)], start: f64) -> Vec<Candle> {
    let by: HashMap<i64, (f64, f64, f64, f64)> = given.iter().map(|&(s, o, h, l, c)| (s, (o, h, l, c))).collect();
    let mut last = start;
    (0..75)
        .map(|s| {
            let (o, h, l, c) = by.get(&s).copied().unwrap_or((last, last, last, last));
            last = c;
            candle(at(s), o, h, l, c)
        })
        .collect()
}

fn case(bars: Vec<Candle>, atr: f64) -> Case {
    let n = bars.len();
    Case { cand: 0, stock: 1, symbol: Arc::from("S1_NS"), sector: None, bars, rvol: vec![Some(1.0); n], trail0: tradoor_engine::Trail5m::new(24), pdh: 101.0, atr: Some(atr) }
}

fn book(model: Model, exit: ExitVariant) -> VariantSim {
    let cfg = Arc::new(RunConfig::default());
    VariantSim::new(Variant { id: "o".into(), label: "o".into(), filters: vec![] }, cfg, setup_of(PDH_BREAKOUT).unwrap()).with_model(model, exit, true)
}

fn run(b: &mut VariantSim, c: &Case) {
    b.run_day(&MarketDay { day: day(), ..MarketDay::default() }, &[(c, EntryMeta { rank: Some(1), or_rvol: Some(3.0), ..EntryMeta::default() })]);
}

/// The first 5 minutes: 100 → 100.8, range 99.9–101.0, closing up.
fn orb_day(after: &[(i64, f64, f64, f64, f64)]) -> Vec<Candle> {
    let mut given = vec![(0, 100.0, 101.0, 99.9, 100.8)];
    given.extend_from_slice(after);
    session(&given, 100.8)
}

#[test]
fn orb_buys_the_break_of_the_range_high_with_a_stop_order() {
    // The 09:30 bar trades up through 101.05 (a tick over the range's high): filled there plus slippage.
    let c = case(orb_day(&[(3, 100.8, 101.6, 100.7, 101.5)]), 6.0);
    let mut b = book(ORB_PAPER, ExitVariant::HoldClose);
    run(&mut b, &c);
    assert_eq!(b.trades.len(), 1, "{:?}", b.counters);
    let t = &b.trades[0];
    assert!((t.entry_price - 101.05 * 1.0005).abs() < 1e-9, "{}", t.entry_price);
    assert_eq!(t.entry_ts, at(3) + 2 * MINUTE, "the walk reaches the trigger on its way to the high");
    // Stop: 10% of the daily ATR (6) under the fill, to a tick: 101.10 − 0.6 → 100.50.
    assert_eq!(t.initial_stop, 100.5);
    assert_eq!(t.stop_basis, "atrFrac");
    assert_eq!((t.exit_reason.as_str(), t.exit_ts), ("squareOff", at(72)), "held to the close");
    assert_eq!(b.counters.stops_placed, 1);
    // The opening range's low instead: 99.85 (a tick under 99.9).
    let m = Model::Orb { minutes: 5, top_k: 20, require_up: true, stop: OrbStop::OrLow };
    let mut b = book(m, ExitVariant::HoldClose);
    run(&mut b, &c);
    assert_eq!(b.trades[0].initial_stop, 99.85);
    assert_eq!(b.trades[0].stop_basis, "orLow");
}

#[test]
fn orb_fills_a_gap_at_the_open_and_never_before_the_range_is_done() {
    // A gap above the trigger at 09:25: bought at that open plus slippage.
    let c = case(orb_day(&[(2, 102.0, 102.5, 101.8, 102.2)]), 6.0);
    let mut b = book(ORB_PAPER, ExitVariant::HoldClose);
    run(&mut b, &c);
    assert!((b.trades[0].entry_price - 102.0 * 1.0005).abs() < 1e-9);
    assert_eq!(b.trades[0].entry_ts, at(2));
    // The 15-minute range: the 09:20 bar's high (103) is inside it; no entry before 09:30.
    let m = Model::Orb { minutes: 15, top_k: 20, require_up: false, stop: OrbStop::OrLow };
    let c = case(session(&[(0, 100.0, 101.0, 99.9, 100.8), (1, 100.8, 103.0, 100.5, 102.0), (2, 102.0, 102.4, 101.5, 101.9), (3, 101.9, 103.5, 101.9, 103.4)], 100.0), 6.0);
    let mut b = book(m, ExitVariant::HoldClose);
    run(&mut b, &c);
    assert_eq!(b.trades.len(), 1);
    assert_eq!(b.trades[0].entry_ts, at(3) + 2 * MINUTE);
    assert!((b.trades[0].entry_price - 103.05 * 1.0005).abs() < 1e-9);
    assert_eq!(b.trades[0].initial_stop, 99.85);
}

#[test]
fn orb_needs_an_up_range_and_a_break_before_the_window_ends() {
    // The range closed down (100 → 99.95): no order when the up range is required.
    let down = case(session(&[(0, 100.0, 101.0, 99.9, 99.95), (3, 100.0, 102.0, 100.0, 101.8)], 99.95), 6.0);
    let mut b = book(ORB_PAPER, ExitVariant::HoldClose);
    run(&mut b, &down);
    assert_eq!((b.trades.len(), b.counters.stops_placed), (0, 0));
    // Never reaching the trigger: the order lapses at the window's end, counted.
    let flat = case(orb_day(&[]), 6.0);
    let mut b = book(ORB_PAPER, ExitVariant::HoldClose);
    run(&mut b, &flat);
    assert_eq!((b.trades.len(), b.counters.untriggered), (0, 1));
    // A break at 14:05 (slot 58) is after the window: no trade.
    let late = case(orb_day(&[(58, 100.8, 102.0, 100.8, 101.9)]), 6.0);
    let mut b = book(ORB_PAPER, ExitVariant::HoldClose);
    run(&mut b, &late);
    assert_eq!(b.trades.len(), 0);
}

#[test]
fn exit_variants_take_the_same_trade_off_differently() {
    // S1 at 100.5 (PDH 100): up 4.5%, then back to 101 by the close.
    let mut given = vec![(0, 99.5, 99.8, 99.0, 99.6), (1, 99.6, 100.6, 99.5, 100.5), (2, 100.6, 101.0, 100.5, 100.9)];
    for s in 3..20 {
        let p = 100.9 + (s - 2) as f64 * 0.25;
        given.push((s, p - 0.25, p + 0.05, p - 0.3, p));
    }
    given.push((20, 105.15, 105.2, 103.0, 103.2));
    for s in 21..75 {
        given.push((s, 103.2 - (s - 21) as f64 * 0.04, 103.25 - (s - 21) as f64 * 0.04, 103.0 - (s - 21) as f64 * 0.04 - 0.2, 103.2 - (s - 20) as f64 * 0.04));
    }
    let bars = session(&given, 99.5);
    let mut rv = vec![Some(1.0); 75];
    rv[1] = Some(3.0);
    let c = Case { rvol: rv, pdh: 100.0, ..case(bars, 2.0) };
    let mut out = HashMap::new();
    for e in [ExitVariant::Rulebook, ExitVariant::HoldClose, ExitVariant::TrailOnly, ExitVariant::WideTrail { atr_mult: 3.0 }] {
        let mut b = book(Model::Pdh, e);
        run(&mut b, &c);
        assert_eq!(b.trades.len(), 1, "{e:?}: {:?}", b.counters);
        out.insert(e.id(), b.trades[0].clone());
    }
    let rb = &out["rb"];
    assert!(rb.partial && rb.legs.len() == 2, "the rulebook books half at +4%: {:?}", rb.legs);
    let close = &out["close"];
    assert!(!close.partial && close.legs.len() == 1 && close.exit_reason == "squareOff", "stop only: {} {:?}", close.exit_reason, close.legs);
    let trail = &out["trail"];
    assert!(!trail.partial && trail.exit_reason == "trail", "trail only: {}", trail.exit_reason);
    // The wider trail gives back more, or holds on longer.
    let wide = &out["wide30"];
    assert!(!wide.partial && wide.exit_ts >= trail.exit_ts, "{} {}", wide.exit_ts, trail.exit_ts);
    // Same entry for all four.
    assert!(out.values().all(|t| t.entry_price == rb.entry_price && t.initial_stop == rb.initial_stop));
}

fn market() -> SynthMarket {
    generate(Spec { stocks: 30, days: 420, intraday_days: 120, ..Spec::default() })
}

fn shortlist_cfg(screens: &[&str], models: Vec<ModelSpec>) -> RunConfig {
    RunConfig { mode: Mode::Shortlists, bootstrap: 200, shortlist: ShortlistConfig { screens: screens.iter().map(|s| s.to_string()).collect(), models, min_trades: 20, family_alpha: 0.05, strongest: None }, ..RunConfig::default() }
}

#[test]
fn a_list_is_the_live_screens_output_as_of_the_close_before() {
    let m = market();
    let cfg = RunConfig { min_avg_value_cr: 0.0, min_price: 0.0, shortlist: ShortlistConfig { screens: vec!["top-picks".into(), "trend-template".into(), "gainers".into(), "ti65".into(), "inside-day".into()], ..ShortlistConfig::default() }, ..RunConfig::default() };
    let cal = Calendar::new(m.nifty.iter().map(|b| b.day).collect());
    let p = cal.days.len() - 40;
    let lists = crate::lists::build(&m, &cfg, &m.stocks, &cal, p, p, false, &AtomicBool::new(false), &|_, _| {}).unwrap();
    // The live screens on the stocks' bars up to that close (the server's own call).
    let bars: Vec<Vec<tradoor_screens::Bar>> = m
        .stocks
        .iter()
        .map(|s| m.daily[&s.symbol].iter().filter(|b| b.day <= cal.days[p]).map(|b| tradoor_screens::Bar { day: b.day, open: b.open, high: b.high, low: b.low, close: b.close, volume: b.volume }).collect())
        .collect();
    let fins: Vec<Option<tradoor_screens::Fundamentals>> = m.stocks.iter().map(|s| m.quarters.get(&s.symbol).and_then(|q| crate::lists::fundamentals_on(q, cal.days[p], cfg.fundamentals_lag_days))).collect();
    let bench: HashMap<i64, f64> = m.nifty.iter().filter(|b| b.day <= cal.days[p]).map(|b| (b.day, b.close)).collect();
    // Each stock's sector's three months against NIFTY, from the day's stocks (as the server does).
    let n3 = {
        let c: Vec<f64> = m.nifty.iter().filter(|b| b.day <= cal.days[p]).map(|b| b.close).collect();
        (c[c.len() - 1] / c[c.len() - 64] - 1.0) * 100.0
    };
    let mut by_sector: HashMap<String, (f64, u32)> = HashMap::new();
    for (k, b) in bars.iter().enumerate() {
        let w = &b[b.len().saturating_sub(tradoor_screens::KEPT)..];
        if w.len() > 63 {
            let e = by_sector.entry(m.stocks[k].sector.clone().unwrap()).or_default();
            e.0 += (w[w.len() - 1].close / w[w.len() - 64].close - 1.0) * 100.0;
            e.1 += 1;
        }
    }
    let listed: Vec<tradoor_screens::Listed<'_>> = m
        .stocks
        .iter()
        .enumerate()
        .map(|(k, s)| tradoor_screens::Listed {
            market: s.symbol.clone(),
            ticker: s.ticker.clone(),
            name: None,
            bars: &bars[k][bars[k].len().saturating_sub(tradoor_screens::KEPT)..],
            delivery: &[],
            fin: fins[k].as_ref(),
            group: by_sector.get(s.sector.as_deref().unwrap()).map(|(a, n)| a / *n as f64 - n3),
            sector: None,
        })
        .collect();
    let live = tradoor_screens::run(&listed, Some(&bench));
    let mut checked = 0;
    for (k, id) in cfg.shortlist.screens.iter().enumerate() {
        let want: Vec<String> = live.iter().find(|s| s.id == id).unwrap().hits.iter().map(|h| h.market.clone()).collect();
        let got: Vec<String> = lists.by_day[p].as_ref().unwrap()[k].iter().map(|s| m.stocks[*s as usize].symbol.clone()).collect();
        if id == "top-picks" {
            assert_eq!(got[..want.len().min(got.len())], want[..], "Top Picks: the live 15 lead the whole list");
        } else {
            assert_eq!(got, want, "{id}: the same names in the same order");
        }
        checked += got.len();
    }
    assert!(checked > 20, "the lists are not all empty: {checked}");
    // Nothing after the close is read: tomorrow's bars changed, the list is the same.
    let mut later = m.clone();
    for bars in later.daily.values_mut() {
        for b in bars.iter_mut().filter(|b| b.day > cal.days[p]) {
            b.close *= 1.5;
            b.high *= 1.5;
            b.volume *= 9.0;
        }
    }
    for b in later.nifty.iter_mut().filter(|b| b.day > cal.days[p]) {
        b.close *= 0.5;
    }
    let again = crate::lists::build(&later, &cfg, &later.stocks, &cal, p, p, false, &AtomicBool::new(false), &|_, _| {}).unwrap();
    assert_eq!(again.by_day[p], lists.by_day[p]);
}

#[test]
fn a_shortlist_run_trades_each_pair_on_its_own_list() {
    let m = market();
    let models = vec![
        ModelSpec { id: "pdh".into(), label: "S1".into(), model: Model::Pdh, exits: vec![ExitVariant::Rulebook, ExitVariant::HoldClose], stress: Stress::default() },
        ModelSpec { id: "orb".into(), label: "ORB".into(), model: Model::Orb { minutes: 5, top_k: 5, require_up: false, stop: OrbStop::OrLow }, exits: vec![ExitVariant::HoldClose], stress: Stress::default() },
        ModelSpec { id: "dip".into(), label: "Dip".into(), model: DIP_DEFAULT, exits: vec![], stress: Stress::default() },
    ];
    let cfg = shortlist_cfg(&["gainers", "inside-day", "universe", "top-picks"], models);
    cfg.validate().unwrap();
    let phases = std::sync::Mutex::new(Vec::new());
    let r = crate::run(&m, &cfg, &AtomicBool::new(false), &|p| phases.lock().unwrap().push(p.phase.clone())).unwrap();
    let mx = r.matrix.as_ref().unwrap();
    assert_eq!((mx.rows.len(), mx.cols.len(), mx.cells.len(), r.variants.len()), (4, 4, 16, 16));
    assert_eq!(r.mode, Mode::Shortlists);
    assert!(r.warnings.iter().any(|w| w.contains("16 pairs tested")), "{:?}", r.warnings);
    let trades: usize = r.variants.iter().map(|v| v.summary.trades).sum();
    assert!(trades > 30, "{trades}");
    // Each pair's trades were on its list at the previous close (rank given), in the period.
    let cal = Calendar::new(m.nifty.iter().map(|b| b.day).collect());
    let lists = crate::lists::build(&m, &cfg, &m.stocks, &cal, 0, cal.days.len() - 2, false, &AtomicBool::new(false), &|_, _| {}).unwrap();
    for (v, cell) in r.variants.iter().zip(&mx.cells) {
        assert_eq!(v.id, cell.pair);
        assert_eq!(v.verdict, cell.verdict);
        for t in &v.trades {
            let ci = cal.pos(parse_day(&t.day).unwrap()).unwrap();
            let list = lists.for_trading(ci, cell.row);
            let stock = m.stocks.iter().position(|s| s.symbol == t.symbol).unwrap() as u32;
            let pos = list.iter().position(|s| *s == stock);
            assert!(pos.is_some(), "{} traded {} on {} off its list", v.id, t.symbol, t.day);
            if mx.rows[cell.row].id != "universe" {
                assert_eq!(t.meta.rank, pos.map(|p| p as u32 + 1));
            }
            assert!(t.day.as_str() >= r.from.as_deref().unwrap());
        }
    }
    // The ORB pairs trade only stocks in play; the dip pairs hold overnight on delivery charges.
    let orb: Vec<_> = r.variants.iter().filter(|v| v.id.ends_with("orb.close")).flat_map(|v| &v.trades).collect();
    assert!(orb.iter().all(|t| t.meta.or_rvol.is_some_and(|x| x > 1.0) && t.stop_basis == "orLow"));
    let dips: Vec<_> = r.variants.iter().filter(|v| v.id.ends_with("~dip")).flat_map(|v| &v.trades).collect();
    assert!(dips.iter().all(|t| t.exit_day >= t.day));
    // Same data, same answer.
    let again = crate::run(&m, &cfg, &AtomicBool::new(false), &|_| {}).unwrap();
    assert_eq!(again, r);
    let ph = phases.lock().unwrap();
    assert_eq!((ph.first().map(String::as_str), ph.last().map(String::as_str)), (Some("lists"), Some("done")));
}

#[test]
fn old_runs_and_configs_read_as_the_universe_mode() {
    // A run saved before the modes: no mode, no matrix, no momentum.
    let mut old = serde_json::to_value(crate::RunResult { setup: "pdh-breakout".into(), ..crate::RunResult::default() }).unwrap();
    let o = old.as_object_mut().unwrap();
    o.remove("mode");
    assert!(!o.contains_key("matrix") && !o.contains_key("momentum"));
    let r: crate::RunResult = serde_json::from_value(old).unwrap();
    assert_eq!((r.mode, r.matrix.is_none(), r.momentum.is_none()), (Mode::Universe, true, true));
    let c: RunConfig = serde_json::from_str(r#"{"from":"2024-01-01"}"#).unwrap();
    assert_eq!(c.mode, Mode::Universe);
    c.validate().unwrap();
}

#[test]
fn a_momentum_run_against_nifty() {
    let m = generate(Spec { stocks: 60, days: 700, intraday_days: 0, ..Spec::default() });
    let cfg = RunConfig { mode: Mode::Momentum, momentum: crate::config::MomentumConfig { universe: 40, top_n: 8, ..Default::default() }, ..RunConfig::default() };
    cfg.validate().unwrap();
    let r = crate::run(&m, &cfg, &AtomicBool::new(false), &|_| {}).unwrap();
    let mo = r.momentum.as_ref().unwrap();
    assert_eq!(mo.portfolios.len(), 4, "two scores, with and without the regime filter");
    assert_eq!(mo.benchmarks.len(), 1, "NIFTY 50; no NIFTY 200 kept");
    let n = mo.benchmarks[0].curve.len();
    for p in &mo.portfolios {
        assert_eq!(p.curve.len(), n);
        assert!(p.rebalances >= 15, "{}", p.rebalances);
        assert!(p.metrics.turnover_pct.unwrap() > 0.0 && p.metrics.costs.unwrap() > 0.0);
        assert!(p.avg_names <= 8.0);
        assert!(!p.years.is_empty() && p.years.iter().all(|y| y.bench_pct.is_some()));
    }
    // Before the first rebalance's next open nothing is held: the first point is the capital.
    assert_eq!(mo.portfolios[0].curve[0].1, cfg.settings.capital);
    assert!(r.warnings[0].starts_with("Survivorship"));
    let again = crate::run(&m, &cfg, &AtomicBool::new(false), &|_| {}).unwrap();
    assert_eq!(again, r);
}

/// How long a shortlist run takes on a larger synthetic market (run by hand: `-- --ignored --nocapture`).
#[test]
#[ignore]
fn time_a_shortlist_run() {
    let n: usize = std::env::var("EL_STOCKS").ok().and_then(|v| v.parse().ok()).unwrap_or(200);
    let m = generate(Spec { stocks: n, days: 450, intraday_days: 200, ..Spec::default() });
    let cfg = RunConfig { mode: Mode::Shortlists, shortlist: ShortlistConfig::default(), ..RunConfig::default() };
    let t = std::time::Instant::now();
    let phase = std::sync::Mutex::new((String::new(), std::time::Instant::now()));
    let r = crate::run(&m, &cfg, &AtomicBool::new(false), &|p| {
        let mut g = phase.lock().unwrap();
        if g.0 != p.phase {
            eprintln!("{} after {:?}", p.phase, t.elapsed());
            *g = (p.phase.clone(), std::time::Instant::now());
        }
    })
    .unwrap();
    let mx = r.matrix.unwrap();
    eprintln!("{} pairs, {} judged, {} trades, {} cases in {:?}", mx.pairs, mx.judged, r.variants.iter().map(|v| v.summary.trades).sum::<usize>(), r.data.cases, t.elapsed());
}

/// The synthetic market with some sessions' stock bars taken away, and a NIFTY 200 kept from late in it.
struct Gappy {
    m: SynthMarket,
    gone: std::collections::HashSet<Day>,
    n200_from: Option<Day>,
}

impl crate::data::DataSource for Gappy {
    fn stocks(&self) -> Vec<crate::data::StockInfo> {
        self.m.stocks()
    }
    fn daily(&self, symbol: &str) -> Vec<crate::data::DayBar> {
        self.m.daily(symbol).into_iter().filter(|b| !self.gone.contains(&b.day)).collect()
    }
    fn index_daily(&self) -> Vec<crate::data::DayBar> {
        self.m.index_daily()
    }
    fn intraday(&self, symbol: &str, from: Day, to: Day) -> Vec<Candle> {
        self.m.intraday(symbol, from, to)
    }
    fn index_intraday(&self, from: Day, to: Day) -> Vec<Candle> {
        self.m.index_intraday(from, to)
    }
    fn quarters(&self, symbol: &str) -> Option<Vec<crate::data::Quarter>> {
        self.m.quarters(symbol)
    }
    fn intraday_span(&self, symbol: &str) -> Option<(Day, Day)> {
        self.m.intraday_span(symbol)
    }
    fn benchmark_daily(&self, name: &str) -> Vec<crate::data::DayBar> {
        match (name, self.n200_from) {
            ("NIFTY_200_NSEI", Some(f)) => self.m.index_daily().into_iter().filter(|b| b.day >= f).collect(),
            _ => Vec::new(),
        }
    }
}

#[test]
fn momentum_buys_at_the_next_open_when_the_first_is_missing() {
    use crate::data::DataSource;
    let m = generate(Spec { stocks: 60, days: 700, intraday_days: 0, ..Spec::default() });
    // Every month's first session has no stock bars: each rebalance's own open is missing.
    let cal: Vec<Day> = m.index_daily().iter().map(|b| b.day).collect();
    let month = |d: Day| tradoor_core::time::civil_from_days(d).1;
    let gone: std::collections::HashSet<Day> = cal.windows(2).filter(|w| month(w[0]) != month(w[1])).map(|w| w[1]).collect();
    let late = cal[cal.len() - 100];
    let src = Gappy { m, gone, n200_from: Some(late) };
    let cfg = RunConfig { mode: Mode::Momentum, momentum: crate::config::MomentumConfig { universe: 40, top_n: 8, regime: false, ..Default::default() }, ..RunConfig::default() };
    let r = crate::run(&src, &cfg, &AtomicBool::new(false), &|_| {}).unwrap();
    let mo = r.momentum.as_ref().unwrap();
    for p in &mo.portfolios {
        // Bought a session late, not left in cash for the whole month (or for ever).
        assert!(p.curve.iter().any(|c| (c.1 - cfg.settings.capital).abs() > 1.0), "{} never invested", p.id);
        assert!(p.metrics.costs.unwrap() > 0.0);
    }
    // NIFTY 200 kept only for the last 100 sessions: left out, said so, not drawn flat before.
    assert_eq!(mo.benchmarks.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), ["nifty50"]);
    assert!(r.warnings.iter().any(|w| w.starts_with("NIFTY 200 is kept only from")), "{:?}", r.warnings);
}

// ---------------------------------------------------------------- stress tests of the fills

fn stressed(model: Model, exit: ExitVariant, cfg: RunConfig, own: Stress) -> VariantSim {
    VariantSim::new(Variant { id: "o".into(), label: "o".into(), filters: vec![] }, Arc::new(cfg), setup_of(PDH_BREAKOUT).unwrap()).with_model(model, exit, true).with_stress(own)
}

const STOP_FIRST: Stress = Stress { fill: FillRule::StopFirst, slippage_mult: 1.0 };

/// One ORB day under the default fills and under stop first: (default's trade, stop first's).
fn both(bars: Vec<Candle>, exit: ExitVariant) -> (crate::sim::TradeRecord, crate::sim::TradeRecord) {
    let c = case(bars, 6.0);
    let mut d = stressed(ORB_PAPER, exit, RunConfig::default(), Stress::default());
    run(&mut d, &c);
    let mut s = stressed(ORB_PAPER, exit, RunConfig::default(), STOP_FIRST);
    run(&mut s, &c);
    assert_eq!((d.trades.len(), s.trades.len()), (1, 1), "{:?} / {:?}", d.counters, s.counters);
    (d.trades[0].clone(), s.trades[0].clone())
}

#[test]
fn stop_first_takes_the_entry_bars_low_after_the_entry() {
    // The 09:30 bar dips to 100.30 and breaks out to 101.60, closing up at 101.50. Bought at
    // 101.05 + slippage = 101.1005, stop 10% of ATR 6 under it: 100.50.
    let (d, s) = both(orb_day(&[(3, 100.8, 101.6, 100.3, 101.5)]), ExitVariant::HoldClose);
    assert_eq!((d.initial_stop, s.initial_stop), (100.5, 100.5));
    // Default: an up bar walks open → low → high → close, so the low (100.30, under the stop)
    // is taken to come before the trigger: the trade survives and is held to the close.
    assert_eq!((d.entry_ts, d.exit_reason.as_str()), (at(3) + 2 * MINUTE, "squareOff"));
    assert!((d.exit_price - 101.5 * 0.9995).abs() < 1e-9, "{}", d.exit_price);
    // Stop first: open → trigger (the entry) → low: the low after the entry stops it out at once.
    assert_eq!((s.entry_ts, s.exit_reason.as_str(), s.exit_ts), (at(3) + MINUTE, "stop", at(3) + 2 * MINUTE));
    assert!((s.entry_price - d.entry_price).abs() < 1e-12, "the same fill");
    assert!((s.exit_price - 100.5 * 0.9995).abs() < 1e-9, "at the stop less slippage: {}", s.exit_price);
    assert!(s.net < d.net && s.r < 0.0);
    // A down entry bar (open → high → low under the default): both are stopped in it.
    let (d, s) = both(orb_day(&[(3, 101.0, 101.6, 100.3, 100.4)]), ExitVariant::HoldClose);
    assert_eq!((d.exit_reason.as_str(), s.exit_reason.as_str()), ("stop", "stop"));
    assert_eq!(d.exit_price, s.exit_price);
}

#[test]
fn stop_first_takes_the_stop_before_a_target_in_the_same_bar() {
    // Bought in the 09:30 bar (101.1005, stop 100.50). The 09:40 bar closes down after
    // reaching both the +4% target (105.14) and the stop: 101.5 → 105.5 / 100.0 → 100.2.
    let bars = orb_day(&[(3, 100.8, 101.6, 100.7, 101.5), (5, 101.5, 105.5, 100.0, 100.2)]);
    let (d, s) = both(bars, ExitVariant::Rulebook);
    // Default: a down bar walks open → high → low: half sold at the target, the rest at breakeven.
    assert!(d.partial && d.legs.len() == 2, "{:?}", d.legs);
    assert_eq!(d.exit_reason, "breakeven");
    // Stop first: the low first, the whole position at the stop, no target.
    assert!(!s.partial && s.legs.len() == 1, "{:?}", s.legs);
    assert_eq!((s.exit_reason.as_str(), s.exit_ts), ("stop", at(5) + MINUTE));
    assert!(s.net < d.net, "{} {}", s.net, d.net);
}

#[test]
fn a_gap_through_the_stop_is_the_same_under_both_rules() {
    // Bought at 09:30; the 09:40 bar opens at 99.0, under the stop (100.50) and its limit.
    let bars = orb_day(&[(3, 100.8, 101.6, 100.7, 101.5), (5, 99.0, 99.6, 98.8, 99.4)]);
    for exit in [ExitVariant::HoldClose, ExitVariant::Rulebook] {
        let (d, s) = both(bars.clone(), exit);
        assert_eq!(d.exit_reason, "stopGap");
        assert_eq!(d.exit_ts, at(5));
        assert!((d.exit_price - 99.0 * 0.9995).abs() < 1e-9, "at the open less slippage: {}", d.exit_price);
        // Only the entry's minute differs (stop first reaches the trigger straight from the open).
        assert_eq!(crate::sim::TradeRecord { entry_ts: d.entry_ts, hold_min: d.hold_min, ..s.clone() }, d, "{exit:?}");
    }
}

#[test]
fn the_slippage_multiple_scales_every_slipped_fill() {
    // Bought in the 09:30 bar, stopped in the 09:40 bar's dip to 100.0 (a stop fill, both sides slipped).
    let bars = orb_day(&[(3, 100.8, 101.6, 100.7, 101.5), (5, 101.5, 101.6, 100.0, 100.2)]);
    let c = case(bars, 6.0);
    let one = |cfg: RunConfig, own: Stress| {
        let mut b = stressed(ORB_PAPER, ExitVariant::HoldClose, cfg, own);
        run(&mut b, &c);
        assert_eq!(b.trades.len(), 1);
        b.trades[0].clone()
    };
    let x1 = one(RunConfig::default(), Stress::default());
    let x2 = one(RunConfig::default(), Stress { fill: FillRule::Default, slippage_mult: 2.0 });
    let x3 = one(RunConfig { stress: Stress { fill: FillRule::Default, slippage_mult: 3.0 }, ..RunConfig::default() }, Stress::default());
    let none = one(RunConfig { slippage_pct: 0.0, ..RunConfig::default() }, Stress::default());
    assert!((x1.entry_price - 101.05 * 1.0005).abs() < 1e-9);
    assert!((x2.entry_price - 101.05 * 1.001).abs() < 1e-9, "{}", x2.entry_price);
    assert!((x3.entry_price - 101.05 * 1.0015).abs() < 1e-9, "the run's stress: {}", x3.entry_price);
    // The stop sits 10% of ATR under each fill; it fills at its trigger less the slippage.
    assert_eq!(x2.exit_reason, "stop");
    assert!((x2.exit_price - x2.initial_stop * 0.999).abs() < 1e-9, "{} {}", x2.exit_price, x2.initial_stop);
    assert_eq!(none.slippage, 0.0);
    let per_share = |t: &crate::sim::TradeRecord| t.slippage / t.qty as f64;
    assert!((per_share(&x1) - (101.05 + x1.initial_stop) * 0.0005).abs() < 0.01, "{}", per_share(&x1));
    assert!((per_share(&x2) / per_share(&x1) - 2.0).abs() < 0.01 && (per_share(&x3) / per_share(&x1) - 3.0).abs() < 0.01);
    assert!(x1.net > x2.net && x2.net > x3.net);
    // Costs in R include the slippage.
    let s = crate::stats::summarise(&[&x2], &[], 100_000.0, 0);
    assert!((s.cost_r.unwrap() - (x2.charges + x2.slippage) / x2.risk_rs).abs() < 1e-12);
    // The stricter of the run's and the column's: stop first from either, the larger multiple.
    let a = Stress { fill: FillRule::StopFirst, slippage_mult: 2.0 };
    let b = Stress { fill: FillRule::Default, slippage_mult: 3.0 };
    assert_eq!(a.stricter(b), Stress { fill: FillRule::StopFirst, slippage_mult: 3.0 });
    assert_eq!(a.stricter(b).label().as_deref(), Some("stop first · 3× slippage"));
    assert_eq!(Stress::default().label(), None);
}

#[test]
fn stop_first_never_does_better_than_the_default_on_the_synthetic_market() {
    let m = market();
    let orb = |id: &str, label: &str, stress: Stress| ModelSpec { id: id.into(), label: label.into(), model: Model::Orb { minutes: 5, top_k: 10, require_up: true, stop: OrbStop::AtrFrac { frac: 0.1 } }, exits: vec![ExitVariant::HoldClose, ExitVariant::Rulebook], stress };
    let models = vec![orb("orb", "ORB", Stress::default()), orb("orbsf", "ORB · stop first", STOP_FIRST), orb("orbx3", "ORB · 3× slippage", Stress { fill: FillRule::Default, slippage_mult: 3.0 })];
    let cfg = shortlist_cfg(&["gainers", "universe", "top-picks", "trend-template"], models);
    cfg.validate().unwrap();
    let r = crate::run(&m, &cfg, &AtomicBool::new(false), &|_| {}).unwrap();
    let mx = r.matrix.as_ref().unwrap();
    assert_eq!(mx.cols.iter().map(|c| c.stress.clone()).collect::<Vec<_>>(), [None, None, Some("stop first".into()), Some("stop first".into()), Some("3× slippage".into()), Some("3× slippage".into())]);
    let by = |id: &str| r.variants.iter().find(|v| v.id == id).unwrap();
    let mut compared = 0;
    for row in ["gainers", "universe", "top-picks", "trend-template"] {
        for exit in ["close", "rb"] {
            let (d, s, x) = (by(&format!("{row}~orb.{exit}")), by(&format!("{row}~orbsf.{exit}")), by(&format!("{row}~orbx3.{exit}")));
            if d.summary.trades == 0 {
                continue;
            }
            compared += 1;
            assert!(s.summary.net <= d.summary.net + 1e-6, "{row} {exit}: stop first ₹{} > default ₹{}", s.summary.net, d.summary.net);
            assert!(s.summary.expectancy_r <= d.summary.expectancy_r + 1e-9, "{row} {exit}: {} > {}", s.summary.expectancy_r, d.summary.expectancy_r);
            assert!(x.summary.net <= d.summary.net + 1e-6 && x.summary.cost_r.unwrap() > d.summary.cost_r.unwrap(), "{row} {exit}: 3× slippage");
            assert!(x.summary.slippage.unwrap() > 2.5 * d.summary.slippage.unwrap());
        }
    }
    assert!(compared >= 4, "{compared}");
    // The matrix carries the costs in R; the notes say the default's rule.
    assert!(mx.cells.iter().filter(|c| c.trades > 0).all(|c| c.cost_r.is_some_and(|x| x > 0.0)));
}

#[test]
fn old_runs_without_stress_or_costs_still_read() {
    let c: RunConfig = serde_json::from_str(r#"{"mode":"shortlists","shortlist":{"screens":["gainers"],"models":[{"id":"orb5","label":"ORB","model":{"kind":"orb","minutes":5,"topK":20,"requireUp":true,"stop":{"kind":"atrFrac","frac":0.1}},"exits":[{"kind":"holdClose"}]}]}}"#).unwrap();
    assert_eq!((c.stress, c.shortlist.models[0].stress), (Stress::default(), Stress::default()));
    c.validate().unwrap();
    let col: crate::matrix::ColInfo = serde_json::from_str(r#"{"id":"orb5.close","model":"ORB","exit":"hold to close","label":"ORB · hold to close"}"#).unwrap();
    assert_eq!(col.stress, None);
    let s: crate::stats::Summary = serde_json::from_value(serde_json::json!({"trades":1,"wins":1,"losses":0,"winRate":100,"avgWinR":1,"avgLossR":0,"expectancyR":1,"expectancyRs":10,"profitFactor":null,"gross":12,"charges":2,"interest":0,"net":10,"totalR":1,"maxDdRs":0,"maxDdPct":0,"maxDdR":0,"longestLosingStreak":0,"avgHoldMin":5,"exposurePct":1,"returnPct":0.1,"cagrPct":null,"ci90":null,"enough":false,"days":1,"from":null,"to":null})).unwrap();
    assert_eq!((s.slippage, s.cost_r), (None, None));
    // A stressed config writes its stress, and a model with none leaves it out.
    let mut c2 = c.clone();
    c2.stress = STOP_FIRST;
    let v = serde_json::to_value(&c2).unwrap();
    assert_eq!(v["stress"], serde_json::json!({"fill": "stopFirst", "slippageMult": 1.0}));
    assert!(v["shortlist"]["models"][0].get("stress").is_none());
    assert!(RunConfig { stress: Stress { fill: FillRule::Default, slippage_mult: 9.0 }, ..RunConfig::default() }.validate().unwrap_err().contains("slippage multiple"));
}

// ---------------------------------------------------------------- the strongest of a list

fn strength_run(phases: Phases, keep: u32) -> (SynthMarket, RunConfig, crate::RunResult) {
    let m = generate(Spec { stocks: 40, days: 420, intraday_days: 300, phases: Some(phases), ..Spec::default() });
    let models = vec![ModelSpec { id: "pdh".into(), label: "S1".into(), model: Model::Pdh, exits: vec![ExitVariant::HoldClose], stress: Stress::default() }];
    let mut cfg = shortlist_cfg(&["universe"], models);
    cfg.shortlist.strongest = Some(keep);
    cfg.validate().unwrap();
    let r = crate::run(&m, &cfg, &AtomicBool::new(false), &|_| {}).unwrap();
    (m, cfg, r)
}

#[test]
fn strength_is_found_where_it_pays_and_not_where_it_does_not() {
    // (a) Leaders' breakouts follow through, laggards' fail: the strongest, the whole list and the weakest in that order.
    let (_, _, r) = strength_run(Phases::Pay, 12);
    let mx = r.matrix.as_ref().unwrap();
    assert_eq!(mx.rows.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["universe", "universe-top12", "universe-low12"]);
    let s = mx.strength.as_ref().unwrap();
    let c = &s.pairs[0];
    assert_eq!((s.keep, s.pairs.len()), (12, 1));
    assert!(c.strongest.expectancy_r > c.whole.expectancy_r + 0.1 && c.whole.expectancy_r > c.weakest.expectancy_r + 0.1, "{c:?}");
    assert!(c.vs_weakest.holm && c.vs_whole.holm && c.days > 100 && c.strongest.trades > 100 && c.vs_whole.oos_diff_r.unwrap() > 0.0, "{c:?}");
    // Better each, and fewer: less in all, and said so.
    assert!(c.strongest.net < c.whole.net && s.verdict.text.contains("In total the strongest made less"), "{}", s.verdict.text);
    assert_eq!(s.verdict.kind, "edge", "{}", s.verdict.text);
    // The comparison is in the family the pairs are judged by.
    assert!(mx.method.contains("3 pairs and 2 strength comparisons judged"), "{}", mx.method);
    assert!(s.verdict.text.contains("after testing 3 pairs and 2 strength comparisons together"), "{}", s.verdict.text);
    // (b) The same leaders and laggards, whose breakouts turn out alike.
    let (_, _, r) = strength_run(Phases::Nothing, 12);
    let s = r.matrix.as_ref().unwrap().strength.as_ref().unwrap();
    assert!(!s.pairs[0].vs_weakest.holm && !s.pairs[0].vs_whole.holm && s.verdict.kind != "edge", "{}", s.verdict.text);
    assert!(s.pairs[0].strongest.trades > 100, "not for want of trades");
    // Too few names to prune: it says so.
    let (_, _, r) = strength_run(Phases::Pay, 40);
    let s = r.matrix.as_ref().unwrap().strength.as_ref().unwrap();
    assert_eq!((s.pairs[0].days, s.verdict.kind.as_str()), (0, "insufficient"));
}

#[test]
fn the_strongest_are_picked_by_the_trade_plans_score_from_the_day_before() {
    let m = generate(Spec { stocks: 40, days: 200, intraday_days: 30, phases: Some(Phases::Pay), ..Spec::default() });
    let mut cfg = shortlist_cfg(&["gainers", "universe"], vec![]);
    cfg.shortlist.strongest = Some(8);
    let cal = Calendar::new(m.nifty.iter().map(|b| b.day).collect());
    let lists = |m: &SynthMarket| crate::lists::build(m, &cfg, &m.stocks, &cal, 0, 150, false, &AtomicBool::new(false), &|_, _| {}).unwrap();
    let all = lists(&m);
    let day = all.by_day[150].as_ref().unwrap();
    assert_eq!(day.len(), 6);
    // Worked out again as the Trade Plan does for a pasted list: each stock's own bars, its days from the list itself.
    let list = &day[3];
    let bars: Vec<Vec<(i64, f64)>> = list.iter().map(|s| m.daily[&m.stocks[*s as usize].symbol].iter().take(151).map(|b| (b.day, b.close)).collect()).collect();
    let sessions = tradoor_engine::strength::sessions_of(&bars.iter().map(|b| b.iter().map(|x| x.0).collect()).collect::<Vec<_>>());
    let ranked = tradoor_engine::strength::rank(&list.iter().zip(&bars).map(|(s, b)| (m.stocks[*s as usize].symbol.as_str(), tradoor_engine::strength::moves(&sessions, b).ok())).collect::<Vec<_>>());
    let by = |places: Vec<usize>| places.into_iter().map(|i| list[i]).collect::<Vec<u32>>();
    assert_eq!((day[4].clone(), day[5].clone()), (by(ranked.strongest(8)), by(ranked.weakest(8))));
    assert!(day[4].iter().all(|s| !day[5].contains(s)), "40 names: the two do not meet");
    assert!(all.was_pruned(151, 1) && !all.was_pruned(20, 1), "nobody has a rank in the first weeks");
    // Nothing after that close is read.
    let mut later = m.clone();
    for b in later.daily.values_mut().flatten().filter(|b| b.day > cal.days[150]) {
        b.close *= 3.0;
    }
    assert_eq!(lists(&later).by_day[150], all.by_day[150]);
    // Off, the rows are the screens alone and nothing is said of strength.
    let off = RunConfig { shortlist: ShortlistConfig { strongest: None, ..cfg.shortlist.clone() }, ..cfg.clone() };
    assert_eq!(off.shortlist.rows().len(), 2);
    assert!(serde_json::to_value(&off).unwrap()["shortlist"].get("strongest").is_none());
}
