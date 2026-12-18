//! The simulator on hand-made bars, and whole runs on the synthetic market.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use tradoor_core::Candle;
use tradoor_core::time::MINUTE;
use tradoor_engine::charges::{ChargesModel, OrderFill};

use crate::config::{Filter, RunConfig, Variant, growth_variants};
use crate::data::{DataSource, Day, DayBar, day_of_ms, parse_day, session_open_ms};
use crate::setup::{PDH_BREAKOUT, setup_of};
use crate::sim::{Case, EntryMeta, MarketDay, TradeRecord, VariantSim, next_level, path};
use crate::synth::{Spec, generate};

fn day() -> Day {
    parse_day("2024-06-03").unwrap()
}

fn at(slot: i64) -> i64 {
    session_open_ms(day()) + slot * 5 * MINUTE
}

fn candle(t: i64, o: f64, h: f64, l: f64, c: f64) -> Candle {
    Candle { open_time: t, open: o, high: h, low: l, close: c, volume: 1000.0, quote_volume: None, taker_buy: None }
}

/// 75 bars of `day()`: the ones given by slot, the rest flat at the last close.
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

/// 120 flat bars before the session at `px`, for the trail's warm-up.
fn seed(px: f64) -> tradoor_engine::Trail5m {
    let mut t = tradoor_engine::Trail5m::new(tradoor_engine::Settings::default().trail_ema);
    for i in 0..120 {
        t.update(&candle(session_open_ms(day() - 3) + i * 5 * MINUTE, px, px + 0.05, px - 0.05, px), 1.0);
    }
    t
}

fn case(stock: u32, bars: Vec<Candle>, rvol_at: &[(usize, f64)], pdh: f64) -> Case {
    let mut rvol = vec![Some(1.0); bars.len()];
    for &(i, r) in rvol_at {
        rvol[i] = Some(r);
    }
    Case { cand: 0, stock, symbol: Arc::from(format!("S{stock}_NS").as_str()), sector: Some(Arc::from("Tests")), bars, rvol, trail0: seed(pdh - 1.0), pdh, atr: None }
}

fn cfg(edit: impl FnOnce(&mut RunConfig)) -> Arc<RunConfig> {
    let mut c = RunConfig::default();
    edit(&mut c);
    c.validate().unwrap();
    Arc::new(c)
}

fn sim(c: &Arc<RunConfig>) -> VariantSim {
    VariantSim::new(Variant { id: "a".into(), label: "a".into(), filters: vec![] }, c.clone(), setup_of(PDH_BREAKOUT).unwrap())
}

fn market() -> MarketDay {
    MarketDay { day: day(), ..MarketDay::default() }
}

fn run_one(c: &Arc<RunConfig>, cases: &[Case]) -> VariantSim {
    let mut s = sim(c);
    let refs: Vec<(&Case, EntryMeta)> = cases.iter().map(|c| (c, EntryMeta::default())).collect();
    s.run_day(&market(), &refs);
    s
}

fn only(s: &VariantSim) -> &TradeRecord {
    assert_eq!(s.trades.len(), 1, "{:#?}", s.trades);
    &s.trades[0]
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// The rulebook's breakout: PDH 100, the 09:25 bar closes at 100.5 with RVol 3.
fn breakout(after: &[(i64, f64, f64, f64, f64)]) -> Vec<Candle> {
    let mut given = vec![(0, 99.5, 99.8, 99.0, 99.6), (1, 99.6, 100.6, 99.5, 100.5)];
    given.extend_from_slice(after);
    session(&given, 99.5)
}

#[test]
fn the_walk_stops_at_each_level_in_order() {
    let up = candle(0, 100.0, 103.0, 99.0, 102.0);
    assert_eq!(path(&up), [100.0, 99.0, 103.0, 102.0]);
    let down = candle(0, 100.0, 101.0, 97.0, 98.0);
    assert_eq!(path(&down), [100.0, 101.0, 97.0, 98.0]);
    assert_eq!(next_level(100.0, 97.0, &[99.0, 98.0, 101.0]), Some(99.0));
    assert_eq!(next_level(99.0, 97.0, &[99.0, 98.0, 101.0]), Some(98.0));
    assert_eq!(next_level(98.0, 103.0, &[99.0, 104.0, 101.0]), Some(99.0));
    assert_eq!(next_level(100.0, 100.0, &[100.0]), None);
}

#[test]
fn an_entry_triggers_on_the_close_and_fills_in_the_next_bar() {
    let c = cfg(|_| {});
    // 09:30 opens at 100.6, under the limit (100.5 × 1.001 → 100.65): filled at the open plus slippage, capped at the limit.
    let s = run_one(&c, &[case(1, breakout(&[(2, 100.6, 100.9, 100.55, 100.8)]), &[(1, 3.0)], 100.0)]);
    let t = only(&s);
    assert!(near(t.entry_price, (100.6f64 * 1.0005).min(100.65)), "{}", t.entry_price);
    assert_eq!(t.entry_ts, at(2));
    // Stop: today's low 99.0 is farther than 1% (99.64): the day low.
    assert!(near(t.initial_stop, 99.0));
    assert_eq!(t.stop_basis, "dayLow");
    // 0.5% of ₹10 lakh over 1.65 a share (the limit's risk) → 3030 shares.
    assert_eq!(t.qty, 3030);
    assert_eq!(t.exit_reason, "squareOff");
    assert_eq!(t.exit_ts, at(72), "out at 15:15");
    assert_eq!(s.counters.signals, 1);
}

#[test]
fn no_entry_without_rvol_or_above_the_band_and_nothing_from_later_bars() {
    let c = cfg(|_| {});
    // The close above PDH has RVol 1.5; the next bar has RVol 5 but closes under PDH: no signal at either.
    let s = run_one(&c, &[case(1, breakout(&[(2, 100.5, 100.5, 99.6, 99.8)]), &[(1, 1.5), (2, 5.0)], 100.0)]);
    assert_eq!((s.trades.len(), s.counters.signals), (0, 0));
    // 3.5% above PDH: too far to chase.
    let far = session(&[(0, 99.5, 99.8, 99.0, 99.6), (1, 99.6, 103.6, 99.5, 103.5)], 99.5);
    let s = run_one(&c, &[case(1, far, &[(1, 4.0)], 100.0)]);
    assert_eq!(s.trades.len(), 0);
    // After 14:00 no new entries: the 14:00 bar (slot 57) closing above PDH is not one.
    let late = session(&[(57, 99.6, 100.6, 99.5, 100.5)], 99.5);
    let s = run_one(&c, &[case(1, late, &[(57, 3.0)], 100.0)]);
    assert_eq!(s.trades.len(), 0);
}

#[test]
fn an_entry_signalled_at_14_00_fills_only_until_the_live_deadline() {
    let c = cfg(|_| {});
    // The 13:55 bar closes above PDH at 14:00: in the window. The live ticket works until 14:01.
    // The 14:00 bar opens above the limit and comes down to it only after its high (a down bar:
    // open, high, low), i.e. after 14:01: not filled. The same bar closing up (low first) fills.
    let late = |o: f64, h: f64, l: f64, c: f64| session(&[(56, 99.6, 100.6, 99.5, 100.5), (57, o, h, l, c)], 99.5);
    let s = run_one(&c, &[case(1, late(100.8, 101.0, 100.5, 100.6), &[(56, 3.0)], 100.0)]);
    assert_eq!((s.trades.len(), s.counters.unfilled), (0, 1), "{:?}", s.counters);
    let s = run_one(&c, &[case(1, late(100.7, 101.0, 100.5, 100.9), &[(56, 3.0)], 100.0)]);
    assert_eq!(s.trades.len(), 1, "{:?}", s.counters);
}

#[test]
fn an_entry_the_next_bar_does_not_reach_is_cancelled_and_may_signal_again() {
    let c = cfg(|_| {});
    // 09:30 gaps to 101.2 and holds above the limit: no fill. 09:30 closes at 101.4: a new signal (2.0% above PDH), filled at 09:35.
    let bars = breakout(&[(2, 101.2, 101.5, 101.0, 101.4), (3, 101.4, 101.6, 101.3, 101.5)]);
    let s = run_one(&c, &[case(1, bars, &[(1, 3.0), (2, 3.0)], 100.0)]);
    assert_eq!(s.counters.unfilled, 1);
    let t = only(&s);
    assert_eq!(t.entry_ts, at(3));
    assert!(t.entry_price <= 101.55 + 1e-9);
}

#[test]
fn a_stop_inside_a_bar_fills_at_its_trigger_less_slippage() {
    let c = cfg(|_| {});
    // Filled 100.65 at 09:30; 09:35 falls to 98.5 (through the 99.0 stop, above its limit 98.5).
    let bars = breakout(&[(2, 100.6, 100.9, 100.55, 100.8), (3, 100.8, 100.9, 98.6, 98.8)]);
    let s = run_one(&c, &[case(1, bars, &[(1, 3.0)], 100.0)]);
    let t = only(&s);
    assert_eq!(t.exit_reason, "stop");
    assert!(near(t.exit_price, 99.0 * (1.0 - 0.0005)), "{}", t.exit_price);
    assert!(t.r < -1.0, "costs and slippage make a full stop worse than −1R: {}", t.r);
}

#[test]
fn a_gap_through_the_stop_s_limit_sells_at_the_gap() {
    let c = cfg(|_| {});
    // 09:35 opens at 97, under the stop's limit (99 × 0.995 = 98.5): the engine sells at the market.
    let bars = breakout(&[(2, 100.6, 100.9, 100.55, 100.8), (3, 97.0, 97.5, 96.8, 97.2)]);
    let s = run_one(&c, &[case(1, bars, &[(1, 3.0)], 100.0)]);
    let t = only(&s);
    assert_eq!(t.exit_reason, "stopGap");
    assert!(near(t.exit_price, 97.0 * (1.0 - 0.0005)), "{}", t.exit_price);
}

#[test]
fn the_partial_at_4_percent_then_breakeven() {
    let c = cfg(|_| {});
    // Entry 100.65; 09:35 runs to 105 (+4% is 104.676), then back down to 100 by 09:45.
    let bars = breakout(&[(2, 100.6, 100.9, 100.55, 100.8), (3, 100.8, 105.0, 100.7, 104.8), (4, 104.8, 104.9, 102.0, 102.2), (5, 102.2, 102.3, 99.9, 100.0)]);
    let s = run_one(&c, &[case(1, bars, &[(1, 3.0)], 100.0)]);
    let t = only(&s);
    assert!(t.partial);
    assert_eq!(t.exit_reason, "breakeven");
    // Half sold at the +4% level less slippage, half at breakeven (100.65 up to a tick) less slippage.
    let entry = t.entry_price;
    let partial = entry * 1.04 * (1.0 - 0.0005);
    let be = 100.65 * (1.0 - 0.0005);
    let gross = 1515.0 * (partial - entry) + 1515.0 * (be - entry);
    assert!((t.gross - gross).abs() < 1.0, "{} vs {gross}", t.gross);
    assert!(t.net < t.gross);
}

#[test]
fn the_trail_follows_the_5_min_ema_after_the_partial() {
    let c = cfg(|_| {});
    // Up 0.6% a bar from 09:35 for twenty bars, then a slide: the trail (24 EMA − ATR) takes it out above breakeven.
    let mut given = vec![(2, 100.6, 100.9, 100.55, 100.8)];
    let mut px: f64 = 100.8;
    for s in 3..23 {
        let n = px * 1.006;
        given.push((s, px, n + 0.1, px - 0.1, n));
        px = n;
    }
    for s in 23..40 {
        let n = px * 0.992;
        given.push((s, px, px + 0.1, n - 0.1, n));
        px = n;
    }
    let s = run_one(&c, &[case(1, breakout(&given), &[(1, 3.0)], 100.0)]);
    let t = only(&s);
    assert!(t.partial);
    assert_eq!(t.exit_reason, "trail");
    assert!(t.exit_price > t.entry_price * 1.04, "trailed well above the partial: {}", t.exit_price);
    assert!(t.r > 1.0);
}

#[test]
fn charges_are_the_journal_s_model_on_the_fills() {
    let c = cfg(|_| {});
    let s = run_one(&c, &[case(1, breakout(&[(2, 100.6, 100.9, 100.55, 100.8)]), &[(1, 3.0)], 100.0)]);
    let t = only(&s);
    let fills = [OrderFill { buy: true, qty: 3030.0, price: t.entry_price, day: "2024-06-03".into() }, OrderFill { buy: false, qty: 3030.0, price: t.exit_price, day: "2024-06-03".into() }];
    let want = ChargesModel::default().estimate(&fills, false).total;
    assert!(near(t.charges, want), "{} vs {want}", t.charges);
    assert!(near(t.net, t.gross - t.charges));
    assert!(near(t.r, t.net / t.risk_rs));
}

#[test]
fn the_daily_loss_limit_stops_new_entries() {
    // A 0.6% daily limit: one full stop-out (0.5% and slippage) and the next entry's risk would pass it.
    let c = cfg(|c| c.settings.daily_loss_pct = 0.6);
    let loser = breakout(&[(2, 100.6, 100.9, 100.55, 100.8), (3, 100.8, 100.9, 98.6, 98.8)]);
    let later = session(&[(10, 99.6, 100.6, 99.5, 100.5), (11, 100.5, 100.9, 100.4, 100.8)], 99.5);
    let s = run_one(&c, &[case(1, loser, &[(1, 3.0)], 100.0), case(2, later, &[(10, 3.0)], 100.0)]);
    assert_eq!(s.trades.len(), 1);
    let blocked: u32 = s.counters.blocked.values().sum();
    assert_eq!(blocked, 1, "{:?}", s.counters.blocked);
    assert!(s.counters.blocked.contains_key("dailyLoss") || s.counters.blocked.contains_key("locked"));
}

#[test]
fn entries_waiting_count_toward_the_daily_loss_worst_case() {
    // A 1% daily limit and three breakouts at one close, each risking 0.5%: two fit
    // (their stops add up to the limit), the third would make the worst case 1.5%.
    let c = cfg(|c| c.settings.daily_loss_pct = 1.0);
    let mk = |stock: u32, rv: f64| case(stock, breakout(&[(2, 100.6, 100.9, 100.55, 100.8)]), &[(1, rv)], 100.0);
    let s = run_one(&c, &[mk(1, 6.0), mk(2, 5.0), mk(3, 4.0)]);
    assert_eq!(s.trades.len(), 2, "{:?}", s.counters);
    assert_eq!(s.counters.blocked.get("dailyLoss"), Some(&1), "{:?}", s.counters.blocked);
    let worst: f64 = s.trades.iter().map(|t| t.risk_rs).sum();
    assert!(worst <= 10_000.0 + 1e-6, "{worst}");
}

#[test]
fn the_day_s_trade_limit_takes_the_highest_rvol_first() {
    let c = cfg(|c| c.max_trades_per_day = 2);
    let mk = |stock: u32, rv: f64| case(stock, breakout(&[(2, 100.6, 100.9, 100.55, 100.8)]), &[(1, rv)], 100.0);
    let s = run_one(&c, &[mk(1, 2.5), mk(2, 6.0), mk(3, 4.0)]);
    let mut got: Vec<&str> = s.trades.iter().map(|t| t.symbol.as_str()).collect();
    got.sort();
    assert_eq!(got, ["S2_NS", "S3_NS"]);
    assert_eq!(s.counters.max_trades, 1);
}

#[test]
fn one_re_entry_after_a_stop_out_and_no_more() {
    let c = cfg(|_| {});
    // Stopped at 09:35; signals again at 09:50 (filled 09:55), stopped again at 10:00; a third close above PDH is not taken.
    let bars = breakout(&[
        (2, 100.6, 100.9, 100.55, 100.8),
        (3, 100.8, 100.9, 98.6, 98.8),
        (4, 98.8, 99.5, 98.7, 99.4),
        (5, 99.4, 100.6, 99.3, 100.5),
        (6, 100.5, 100.7, 100.4, 100.6),
        (7, 100.6, 100.6, 97.5, 97.8),
        (8, 97.8, 100.6, 97.7, 100.5),
        (9, 100.5, 100.7, 100.4, 100.6),
    ]);
    let s = run_one(&c, &[case(1, bars, &[(1, 3.0), (5, 3.0), (8, 3.0)], 100.0)]);
    assert_eq!(s.trades.len(), 2);
    assert_eq!(s.trades[1].meta.entry_no, 2);
    assert!(s.trades.iter().all(|t| t.exit_reason == "stop"));
}

#[test]
fn a_carry_holds_overnight_pays_interest_and_exits_on_a_gap_open() {
    let c = cfg(|c| c.carry = true);
    // Entry 100.65 at 09:30; a steady climb to ~102.6 at 15:00 (+2R on a 1.65 stop... +1.2R), closing near the high.
    let mut given = vec![(2, 100.6, 100.9, 100.55, 100.8)];
    let mut px: f64 = 100.8;
    for s in 3..59 {
        let n = px * 1.0003;
        given.push((s, px, n + 0.02, px - 0.02, n));
        px = n;
    }
    let bars = breakout(&given);
    let cases = [case(1, bars, &[(1, 3.0)], 100.0)];
    let mut s = sim(&c);
    let refs: Vec<(&Case, EntryMeta)> = cases.iter().map(|c| (c, EntryMeta::default())).collect();
    let m = MarketDay { day: day(), nifty_prev_close: Some(100.0), nifty_close: Some(101.0), nifty_sma: Some(95.0), ..MarketDay::default() };
    s.run_day(&m, &refs);
    assert_eq!(s.counters.carried, 1, "{:?}", s.counters);
    assert_eq!(s.trades.len(), 0);
    assert_eq!(s.open_count(), 1);
    // The next session opens under the carry stop (the day's low, 99.0): out at the open.
    let next = day() + 1;
    let mut held = HashMap::new();
    held.insert(1u32, (Some(DayBar { day: next, open: 98.0, high: 98.5, low: 97.0, close: 97.5, volume: 1e6 }), Some(99.0)));
    s.run_day(&MarketDay { day: next, held, ..MarketDay::default() }, &[]);
    let t = only(&s);
    assert!(t.carried);
    assert_eq!(t.exit_reason, "gapOpen");
    assert!(t.interest > 0.0);
    assert!(near(t.exit_price, 98.0 * (1.0 - 0.0005)));
    // Charged as delivery: STT both sides.
    assert!(t.charges > 400.0, "{}", t.charges);
}

#[test]
fn a_carried_day_takes_its_low_before_its_high() {
    // As above, carried overnight; the next day opens above the stop, trades up past +4% and
    // down through the stop, and closes down. On one daily bar the order is unknown: the
    // stop goes first, never a +4% partial booked on the way.
    let c = cfg(|c| c.carry = true);
    let mut given = vec![(2, 100.6, 100.9, 100.55, 100.8)];
    let mut px: f64 = 100.8;
    for s in 3..59 {
        let n = px * 1.0003;
        given.push((s, px, n + 0.02, px - 0.02, n));
        px = n;
    }
    let cases = [case(1, breakout(&given), &[(1, 3.0)], 100.0)];
    let mut s = sim(&c);
    let refs: Vec<(&Case, EntryMeta)> = cases.iter().map(|c| (c, EntryMeta::default())).collect();
    s.run_day(&MarketDay { day: day(), nifty_prev_close: Some(100.0), nifty_close: Some(101.0), nifty_sma: Some(95.0), ..MarketDay::default() }, &refs);
    assert_eq!(s.open_count(), 1);
    let next = day() + 1;
    let mut held = HashMap::new();
    held.insert(1u32, (Some(DayBar { day: next, open: 101.5, high: 106.0, low: 97.0, close: 98.0, volume: 1e6 }), Some(99.0)));
    s.run_day(&MarketDay { day: next, held, ..MarketDay::default() }, &[]);
    let t = only(&s);
    assert!(!t.partial, "{t:?}");
    assert!(t.net < 0.0, "{t:?}");
}

// ------------------------------------------------------------- whole runs

fn small() -> crate::synth::SynthMarket {
    generate(Spec { stocks: 18, days: 200, intraday_days: 120, ..Spec::default() })
}

#[test]
fn rvol_at_a_bar_reads_only_what_came_before() {
    let mut m = small();
    let cfg = RunConfig::default();
    let setup = setup_of(PDH_BREAKOUT).unwrap();
    let p = crate::prepare::prepare(&m, &cfg, setup, &AtomicBool::new(false), &|_, _| {}).unwrap();
    let (k, c) = p.candidates.iter().enumerate().rev().find(|(_, c)| p.intraday[c.stock as usize].is_some_and(|(a, _)| c.day > a + 60)).unwrap();
    let before = crate::run::load_case(&m, &p, c, k, cfg.settings.trail_ema).unwrap();
    // A later bar of the same session made enormous: the earlier readings do not move.
    let sym = p.symbols[c.stock as usize].to_string();
    let bars = m.intraday.get_mut(&sym).unwrap();
    let i = bars.iter().position(|b| day_of_ms(b.open_time) == c.day).unwrap() + 40;
    bars[i].volume *= 1000.0;
    bars[i].close *= 1.01;
    let after = crate::run::load_case(&m, &p, c, k, cfg.settings.trail_ema).unwrap();
    assert_eq!(before.rvol[..40], after.rvol[..40]);
    assert_ne!(before.rvol[40], after.rvol[40]);
    // And the day's own bars are not in its warm-up: the trail is warmed on the 120 bars before the day.
    let prior: Vec<Candle> = m.intraday[&sym].iter().filter(|b| day_of_ms(b.open_time) < c.day).copied().collect();
    let mut expect = tradoor_engine::Trail5m::new(cfg.settings.trail_ema);
    for b in &prior[prior.len() - 120..] {
        expect.update(b, 1.0);
    }
    assert_eq!(after.trail0, expect);
    assert_eq!(before.trail0, after.trail0);
}

#[test]
fn a_comparison_run_is_deterministic_and_honest_about_its_period() {
    let m = small();
    let cfg = RunConfig { bootstrap: 300, ..RunConfig::default() };
    let progress = std::sync::Mutex::new(Vec::new());
    let r = crate::run(&m, &cfg, &AtomicBool::new(false), &|p| progress.lock().unwrap().push(p.phase.clone())).unwrap();
    assert_eq!(r.variants.len(), 3);
    assert!(r.data.cases > 0);
    let a = &r.variants[0];
    assert!(a.summary.trades > 10, "{}", a.summary.trades);
    // Every trade within its variant's period, the out-of-sample ones after the split.
    for v in &r.variants {
        for t in &v.trades {
            assert!(v.from.as_deref().is_some_and(|f| t.day.as_str() >= f), "{} before {:?}", t.day, v.from);
        }
        assert_eq!(v.in_sample.trades + v.out_sample.trades, v.summary.trades);
        assert!(v.out_sample.trades == 0 || v.trades.iter().filter(|t| t.day.as_str() >= v.split.as_deref().unwrap()).count() == v.out_sample.trades);
    }
    // The growth filters start once results are usable (end of a quarter with a year-ago one + 60 days).
    let c = &r.variants[2];
    assert!(c.from >= r.data.fundamentals_from, "{:?} {:?}", c.from, r.data.fundamentals_from);
    assert!(c.no_fundamentals > 0, "stocks without results are counted: {:?} {:?} {} {}", c.from, r.from, c.watched, r.data.fundamentals_from.clone().unwrap_or_default());
    // The growth variant's trades all had sales and profit growth over 25% on the day.
    assert!(c.trades.iter().all(|t| t.meta.sales_yoy.is_some_and(|g| g > 25.0) && t.meta.profit_yoy.is_some_and(|g| g > 25.0)));
    // Same data, same answer.
    let again = crate::run(&m, &cfg, &AtomicBool::new(false), &|_| {}).unwrap();
    assert_eq!(again, r);
    let phases = progress.lock().unwrap();
    assert_eq!(phases.first().map(String::as_str), Some("prepare"));
    assert_eq!(phases.last().map(String::as_str), Some("done"));
}

#[test]
fn a_store_missing_part_of_the_universe_says_so() {
    let m = small();
    let cfg = RunConfig { bootstrap: 100, ..RunConfig::default() };
    let full = crate::run(&m, &cfg, &AtomicBool::new(false), &|_| {}).unwrap();
    assert!(full.data.liquid_stock_days > 0);
    assert_eq!(full.data.liquid_with_intraday, full.data.liquid_stock_days, "every liquid stock-day has 5-min bars");
    assert!(!full.warnings.iter().any(|w| w.starts_with("Incomplete universe")), "{:?}", full.warnings);
    assert!(full.warnings.iter().any(|w| w.contains("3 variants compared")), "{:?}", full.warnings);
    // Half the stocks' 5-min bars never downloaded: the run still goes, and warns.
    let mut half = m.clone();
    for st in m.stocks.iter().step_by(2) {
        half.intraday.remove(&st.symbol);
    }
    let r = crate::run(&half, &cfg, &AtomicBool::new(false), &|_| {}).unwrap();
    assert!(r.data.liquid_with_intraday * 10 < r.data.liquid_stock_days * 7, "{:?}", r.data);
    assert!(r.warnings.iter().any(|w| w.starts_with("Incomplete universe")), "{:?}", r.warnings);
    // Results kept for few companies: the growth variants say they run on other stocks.
    let mut few = m.clone();
    let keep: Vec<String> = few.quarters.keys().take(2).cloned().collect();
    few.quarters.retain(|k, _| keep.contains(k));
    let r = crate::run(&few, &cfg, &AtomicBool::new(false), &|_| {}).unwrap();
    assert!(r.warnings.iter().any(|w| w.contains("for want of quarterly results")), "{:?}", r.warnings);
}

#[test]
fn a_run_can_be_cancelled_and_says_when_there_is_no_data() {
    let m = small();
    let err = crate::run(&m, &RunConfig::default(), &AtomicBool::new(true), &|_| {}).unwrap_err();
    assert_eq!(err, crate::RunError::Cancelled);
    let mut empty = m.clone();
    empty.intraday.clear();
    let err = crate::run(&empty, &RunConfig::default(), &AtomicBool::new(false), &|_| {}).unwrap_err();
    assert!(matches!(err, crate::RunError::NoData(_)));
}

#[test]
fn regime_and_strength_filters_only_ever_narrow() {
    let m = small();
    let mut cfg = RunConfig { bootstrap: 100, carry: true, ..RunConfig::default() };
    cfg.variants = vec![
        Variant { id: "a".into(), label: "S1".into(), filters: vec![] },
        Variant { id: "r".into(), label: "S1 + regime".into(), filters: vec![Filter::NiftyAboveSma, Filter::NiftyNotDown { max_drop_pct: 1.0 }] },
        Variant { id: "s".into(), label: "S1 + RS".into(), filters: vec![Filter::RelStrength { sector_leading: true }] },
    ];
    let r = crate::run(&m, &cfg, &AtomicBool::new(false), &|_| {}).unwrap();
    assert!(r.variants[1].watched <= r.variants[0].watched);
    assert!(r.variants[2].watched <= r.variants[0].watched);
    assert!(r.variants[1].trades.iter().all(|t| t.meta.nifty_above_sma == Some(true)));
    assert!(r.variants[2].trades.iter().all(|t| t.meta.rs3m.is_some_and(|x| x > 0.0)));
    assert!(r.notes.iter().any(|n| n.starts_with("Carry on")));
}

#[test]
fn today_s_list_ranks_names_under_their_trigger() {
    let m = small();
    let cfg = RunConfig { near_pdh_pct: 3.0, ..RunConfig::default() };
    let l = crate::today(&m, &cfg, &growth_variants(25.0)[0]);
    assert!(l.as_of.is_some());
    assert!(l.liquid > 0);
    for p in &l.picks {
        assert!(p.dist_pct >= 0.0 && p.dist_pct <= 3.0);
        assert!((p.score - (p.near + p.strength + p.growth)).abs() < 0.2);
    }
    assert!(l.picks.windows(2).all(|w| w[0].score >= w[1].score));
    // The growth variant needs results: a stock without them is counted, not listed.
    let g = crate::today(&m, &cfg, &growth_variants(25.0)[2]);
    assert!(g.picks.len() <= l.picks.len());
    assert!(g.picks.iter().all(|p| m.quarters.contains_key(&p.symbol)));
    let _: &dyn DataSource = &m;
}

#[test]
#[ignore]
fn print_a_run() {
    let m = generate(Spec { stocks: 30, days: 300, intraday_days: 220, ..Spec::default() });
    let cfg = RunConfig { carry: true, ..RunConfig::default() };
    let r = crate::run(&m, &cfg, &AtomicBool::new(false), &|_| {}).unwrap();
    for v in &r.variants {
        let mut v = v.clone();
        v.trades.truncate(3);
        v.curve.truncate(2);
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({"id": v.id, "from": v.from, "split": v.split, "summary": v.summary, "verdict": v.verdict, "counters": v.counters, "exit": v.breakdowns["exit"], "trades": v.trades})).unwrap());
    }
    println!("{}", serde_json::to_string_pretty(&r.data).unwrap());
}
