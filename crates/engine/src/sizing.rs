//! The stop and the size of a new entry, then the risk book's checks.
//!
//! - **Entry limit** = last × (1 + `entryLimitPct`%), rounded **up** to a tick
//!   (a buy limit that still fills).
//! - **Stop** = the farthest below the entry limit of: today's low,
//!   entry × (1 − `minStopPct`%) and entry − `atrStopMult` × daily ATR(14);
//!   so never closer than `minStopPct`. Rounded **down** to a tick (never closer).
//! - **SL-limit** = stop × (1 − `slLimitGapPct`%), rounded down to a tick.
//! - **Qty** = ⌊capital × `riskPct`% ÷ (entry limit − stop)⌋, capped by
//!   ⌊capital × `maxNotionalPct`% ÷ entry limit⌋ and by
//!   ⌊available margin × MIS leverage ÷ entry limit⌋. No shares: blocked.
//! - **Market regime** (`regimeScale` on, and a regime in force: the server's
//!   regime.rs `in_force`): the risk's shares × the regime's multiplier,
//!   [`regime_qty`] (never below one share, never above the risk's), **before**
//!   the notional and margin caps, which still bind. The one place it is done:
//!   auto entries, confirm tickets and their re-check at the confirm all come
//!   here, and the web's `regimeQty` (lib/regime) is the same sum, tested on
//!   the same vectors (`regime-vectors.json`).

use serde::{Deserialize, Serialize};

use crate::action::Action;
use crate::entry::EntrySignal;
use crate::journal::JournalEvent;
use crate::position::{Position, Product};
use crate::price::{ceil_tick, floor_tick, pct, rs, whole};
use crate::risk::{BlockKind, Blocked, RiskBook};
use crate::settings::Settings;

/// Which candidate set the stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StopBasis {
    DayLow,
    MinPct,
    Atr,
    /// The owner's own stop (a manual order's).
    Manual,
}

/// The market regime's most likely state (crates/regime).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RegimeState {
    Up,
    Choppy,
    Down,
}

impl RegimeState {
    /// `up`, `choppy` or `down`, as the regime report says it.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "up" => Some(Self::Up),
            "choppy" => Some(Self::Choppy),
            "down" => Some(Self::Down),
            _ => None,
        }
    }

    /// The state's plain name, as the page says it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Up => "Uptrend",
            Self::Choppy => "Choppy",
            Self::Down => "Downtrend",
        }
    }
}

/// The regime in force at a decision: its most likely state, that state's
/// probability and the size multiplier (1, 0.6 or 0.3).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Regime {
    pub state: RegimeState,
    pub probability: f64,
    pub multiplier: f64,
}

/// What the regime did to a plan, kept with it for the audit trail (the
/// order, the position, the journal): the regime, and the shares the rules
/// would have bought without it (`None` where not known: a manual order the
/// web sized).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegimeApplied {
    pub state: RegimeState,
    pub probability: f64,
    pub multiplier: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_qty: Option<u32>,
}

impl RegimeApplied {
    /// "Regime: Choppy ×0.6", as the Journal and the positions say it.
    pub fn words(&self) -> String {
        format!("Regime: {} ×{}", self.state.name(), trim_mult(self.multiplier))
    }
}

fn trim_mult(m: f64) -> String {
    let s = format!("{:.2}", m);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Shares scaled by the regime: ⌊`qty` × `multiplier`⌋ (the multiplier held to
/// 0–1; not a number: unscaled), never below one share and never above `qty`.
/// lib/regime's `regimeQty` is the same sum.
pub fn regime_qty(qty: u32, multiplier: f64) -> u32 {
    if qty == 0 || !multiplier.is_finite() {
        return qty;
    }
    whole(qty as f64 * multiplier.clamp(0.0, 1.0)).clamp(1, qty)
}

/// Which limit set the quantity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SizeCap {
    Risk,
    Notional,
    Margin,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SizingInput {
    /// Last traded price.
    pub last: f64,
    /// Today's low so far.
    pub day_low: f64,
    pub atr_daily: Option<f64>,
    pub tick: f64,
    /// The account's available margin, rupees.
    pub available_margin: f64,
    /// MIS leverage (notional per rupee of margin), e.g. 5.
    pub leverage: f64,
    /// The market regime in force now (none: missing, stale or too short a
    /// history; the size is then the rules' own). Used only with `regimeScale` on.
    pub regime: Option<Regime>,
}

impl SizingInput {
    /// From a signal, with the account's figures.
    pub fn from_signal(sig: &EntrySignal, tick: f64, available_margin: f64, leverage: f64) -> Self {
        Self { last: sig.last, day_low: sig.day_low, atr_daily: sig.atr_daily, tick, available_margin, leverage, regime: None }
    }

    /// The same, with the regime in force.
    pub fn with_regime(self, regime: Option<Regime>) -> Self {
        Self { regime, ..self }
    }
}

/// A sized entry: the ticket's figures.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderPlan {
    pub qty: u32,
    pub entry_limit: f64,
    pub stop: f64,
    pub sl_limit: f64,
    pub tick: f64,
    pub risk_per_share: f64,
    pub risk_rs: f64,
    /// `risk_rs` as a percent of capital.
    pub risk_pct: f64,
    pub notional: f64,
    /// Margin it blocks at the leverage given.
    pub margin: f64,
    pub stop_basis: StopBasis,
    pub cap: SizeCap,
    /// Sized down by the market regime ("Scale risk by market regime" on). Left out of the JSON when not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regime: Option<RegimeApplied>,
}

impl OrderPlan {
    /// The buy, for auto mode or a confirmed ticket.
    pub fn place_action(&self, market: &str) -> Action {
        Action::PlaceEntry { market: market.to_string(), qty: self.qty, limit: self.entry_limit, product: Product::Mis }
    }

    pub fn ticket_event(&self, market: &str, now_ms: i64) -> JournalEvent {
        JournalEvent::Ticket {
            ts: now_ms,
            market: market.to_string(),
            qty: self.qty,
            entry_limit: self.entry_limit,
            stop: self.stop,
            sl_limit: self.sl_limit,
            risk_rs: self.risk_rs,
            risk_pct: self.risk_pct,
            notional: self.notional,
            stop_basis: self.stop_basis,
            cap: self.cap,
            regime: self.regime,
        }
    }

    /// The same plan for fewer shares (a ticket confirmed with a smaller qty).
    pub fn with_qty(&self, qty: u32, s: &Settings) -> Self {
        let qty = qty.min(self.qty);
        let leverage = if self.margin > 0.0 { self.notional / self.margin } else { 1.0 };
        let notional = qty as f64 * self.entry_limit;
        let risk_rs = qty as f64 * self.risk_per_share;
        Self { qty, risk_rs, risk_pct: risk_rs / s.capital * 100.0, notional, margin: notional / leverage, ..self.clone() }
    }
}

/// The stop before tick rounding, and which candidate set it.
pub fn raw_stop(s: &Settings, entry: f64, day_low: f64, atr_daily: Option<f64>) -> (f64, StopBasis) {
    let mut best = (entry * (1.0 - s.min_stop_pct / 100.0), StopBasis::MinPct);
    if let Some(atr) = atr_daily.filter(|a| a.is_finite() && *a > 0.0) {
        let c = entry - s.atr_stop_mult * atr;
        if c < best.0 {
            best = (c, StopBasis::Atr);
        }
    }
    if day_low.is_finite() && day_low > 0.0 && day_low < best.0 {
        best = (day_low, StopBasis::DayLow);
    }
    best
}

/// The SL-limit order's limit for a stop at `stop`.
pub fn sl_limit(s: &Settings, stop: f64, tick: f64) -> f64 {
    floor_tick(stop * (1.0 - s.sl_limit_gap_pct / 100.0), tick)
}

/// Prices and sizes an entry at the last price.
pub fn size(s: &Settings, i: &SizingInput) -> Result<OrderPlan, Blocked> {
    let entry_limit = ceil_tick(i.last * (1.0 + s.entry_limit_pct / 100.0), i.tick);
    let (raw, stop_basis) = raw_stop(s, entry_limit, i.day_low, i.atr_daily);
    let stop = floor_tick(raw, i.tick);
    let risk_per_share = entry_limit - stop;
    if !(stop > 0.0 && risk_per_share > 0.0 && entry_limit.is_finite()) {
        return Err(Blocked::new(BlockKind::BadStop, format!("No stop below entry {} (stop {})", rs(entry_limit), rs(stop))));
    }
    let leverage = if i.leverage.is_finite() && i.leverage > 0.0 { i.leverage } else { 1.0 };
    let full = whole(pct(s.capital, s.risk_pct) / risk_per_share);
    let by_notional = whole(pct(s.capital, s.max_notional_pct) / entry_limit);
    let by_margin = whole(i.available_margin.max(0.0) * leverage / entry_limit);
    // The regime scales the risk's shares, then the caps bind as ever: never more shares than without it.
    let regime = i.regime.filter(|_| s.regime_scale);
    let by_risk = regime.map_or(full, |r| regime_qty(full, r.multiplier));
    let regime = regime.map(|r| RegimeApplied { state: r.state, probability: r.probability, multiplier: r.multiplier, full_qty: Some(full.min(by_notional).min(by_margin)) });
    let (mut qty, mut cap) = (by_risk, SizeCap::Risk);
    if by_notional < qty {
        (qty, cap) = (by_notional, SizeCap::Notional);
    }
    if by_margin < qty {
        (qty, cap) = (by_margin, SizeCap::Margin);
    }
    if qty == 0 {
        let why = match cap {
            SizeCap::Risk => format!("{}% risk ({}) is less than one share's risk of {}", s.risk_pct, rs(pct(s.capital, s.risk_pct)), rs(risk_per_share)),
            SizeCap::Notional => format!("{}% of capital ({}) buys no share at {}", s.max_notional_pct, rs(pct(s.capital, s.max_notional_pct)), rs(entry_limit)),
            SizeCap::Margin => format!("available margin {} at {leverage}× buys no share at {}", rs(i.available_margin), rs(entry_limit)),
        };
        return Err(Blocked::new(BlockKind::ZeroQty, format!("Size is 0: {why}")));
    }
    let notional = qty as f64 * entry_limit;
    let risk_rs = qty as f64 * risk_per_share;
    Ok(OrderPlan {
        qty,
        entry_limit,
        stop,
        sl_limit: sl_limit(s, stop, i.tick),
        tick: i.tick,
        risk_per_share,
        risk_rs,
        risk_pct: risk_rs / s.capital * 100.0,
        notional,
        margin: notional / leverage,
        stop_basis,
        cap,
        regime,
    })
}

/// Sizing, then the risk book's checks; journal lines for either result
/// (`signal` and `ticket`, or `signal` and `blocked`).
pub fn prepare_entry(s: &Settings, sig: &EntrySignal, i: &SizingInput, book: &mut RiskBook, positions: &[Position], now_ms: i64) -> (Result<OrderPlan, Blocked>, Vec<JournalEvent>) {
    let mut events = vec![sig.event()];
    let plan = size(s, i).and_then(|plan| book.check_entry(s, positions, plan.risk_rs).map(|()| plan));
    match &plan {
        Ok(p) => events.push(p.ticket_event(&sig.market, now_ms)),
        Err(b) => events.push(JournalEvent::Blocked { ts: now_ms, market: sig.market.clone(), kind: b.kind, reason: b.reason.clone() }),
    }
    (plan, events)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::position::tests::pos;

    fn input(last: f64, day_low: f64, atr: Option<f64>) -> SizingInput {
        SizingInput { last, day_low, atr_daily: atr, tick: 0.05, available_margin: 1e9, leverage: 5.0, regime: None }
    }

    #[test]
    fn stop_candidates_table() {
        let s = Settings::default();
        // last 1000 → entry limit 1001.00. 1% floor = 990.99 → 990.95.
        let cases: &[(f64, Option<f64>, f64, StopBasis)] = &[
            // The 1% floor dominates: day low and ATR both nearer.
            (995.0, Some(10.0), 990.95, StopBasis::MinPct),
            (995.0, None, 990.95, StopBasis::MinPct),
            // ATR dominates: 1001 − 0.5 × 30 = 986.00.
            (995.0, Some(30.0), 986.00, StopBasis::Atr),
            // The day's low dominates.
            (980.0, Some(30.0), 980.00, StopBasis::DayLow),
            (980.03, Some(30.0), 980.00, StopBasis::DayLow),
            // A day low at or above entry is ignored.
            (1005.0, None, 990.95, StopBasis::MinPct),
            (0.0, None, 990.95, StopBasis::MinPct),
        ];
        for &(day_low, atr, stop, basis) in cases {
            let p = size(&s, &input(1000.0, day_low, atr)).unwrap();
            assert_eq!(p.entry_limit, 1001.0);
            assert_eq!((p.stop, p.stop_basis), (stop, basis), "day low {day_low}, atr {atr:?}");
            assert!(p.entry_limit - p.stop >= p.entry_limit * 0.01 - 1e-9, "never closer than 1%");
        }
    }

    #[test]
    fn sl_limit_and_qty_by_risk() {
        let s = Settings::default();
        // Entry 1001, stop 986 (ATR): risk/share 15 → ⌊5000/15⌋ = 333. SL-limit 986 × 0.995 = 981.07 → 981.05.
        let p = size(&s, &input(1000.0, 995.0, Some(30.0))).unwrap();
        assert_eq!(p.sl_limit, 981.05);
        assert_eq!(p.risk_per_share, 15.0);
        assert_eq!((p.qty, p.cap), (333, SizeCap::Risk));
        assert_eq!(p.risk_rs, 4995.0);
        assert!((p.risk_pct - 0.4995).abs() < 1e-12);
        assert_eq!(p.notional, 333_333.0);
        assert!((p.margin - 66_666.6).abs() < 1e-6);
    }

    #[test]
    fn exact_division_is_not_lost_to_float_dust() {
        let s = Settings::default();
        // last 99.9 → limit 99.9999 → 100.00; floor 99.00 → risk 1 → 5000 shares exactly; notional cap 5000.
        let p = size(&s, &input(99.9, 99.5, None)).unwrap();
        assert_eq!((p.entry_limit, p.stop), (100.0, 99.0));
        assert_eq!(p.qty, 5000);
    }

    #[test]
    fn qty_caps_table() {
        // (capital, margin, leverage, last, day low) → (qty, cap)
        let cases: &[(f64, f64, f64, f64, f64, u32, SizeCap)] = &[
            // Risk: entry 1001, day-low stop 981 → 5000 / 20 = 250 (notional allows 499).
            (1e6, 1e9, 5.0, 1000.0, 981.0, 250, SizeCap::Risk),
            (1e5, 1e9, 5.0, 1000.0, 981.0, 25, SizeCap::Risk),
            // Margin: 20,000 × 5 / 1001 = 99.9 → 99.
            (1e6, 20_000.0, 5.0, 1000.0, 981.0, 99, SizeCap::Margin),
            // Leverage 1: 20,000 / 1001 = 19.98 → 19.
            (1e6, 20_000.0, 1.0, 1000.0, 981.0, 19, SizeCap::Margin),
        ];
        for &(capital, margin, lev, last, low, qty, cap) in cases {
            let s = Settings { capital, ..Settings::default() };
            let i = SizingInput { available_margin: margin, leverage: lev, ..input(last, low, None) };
            let p = size(&s, &i).unwrap();
            assert_eq!((p.qty, p.cap), (qty, cap), "capital {capital}, margin {margin}, lev {lev}");
        }
        // At the defaults the notional cap meets the risk size exactly at a 1% stop
        // (0.5% ÷ 1% = 50%), so it binds only when set lower.
        let s = Settings { max_notional_pct: 5.0, ..Settings::default() };
        let p = size(&s, &input(1000.0, 995.0, None)).unwrap();
        // 50,000 / 1001 = 49.95 → 49.
        assert_eq!((p.qty, p.cap), (49, SizeCap::Notional));
    }

    #[test]
    fn zero_qty_is_blocked_with_the_reason() {
        let s = Settings { capital: 1000.0, ..Settings::default() };
        // 0.5% of 1000 = 5 rupees; one share's risk at 1001 is 10.05.
        let err = size(&s, &input(1000.0, 995.0, None)).unwrap_err();
        assert_eq!(err.kind, BlockKind::ZeroQty);
        assert!(err.reason.starts_with("Size is 0: 0.5% risk (5.00) is less than one share's risk of 10.05"), "{}", err.reason);
        let err = size(&Settings::default(), &SizingInput { available_margin: 100.0, ..input(1000.0, 995.0, None) }).unwrap_err();
        assert!(err.reason.contains("available margin 100.00 at 5× buys no share"), "{}", err.reason);
    }

    #[test]
    fn prepare_entry_runs_risk_checks_and_journals() {
        let s = Settings::default();
        let sig = EntrySignal {
            market: "index:TCS_NS".into(),
            at: 1,
            pdh: 990.0,
            close: 999.0,
            last: 1000.0,
            rvol: 2.4,
            day_low: 995.0,
            atr_daily: Some(30.0),
            entry_limit: 1001.0,
            entry_no: 1,
            reason: "r".into(),
        };
        let i = SizingInput::from_signal(&sig, 0.05, 1e9, 5.0);
        let mut book = RiskBook::new();
        let (plan, ev) = prepare_entry(&s, &sig, &i, &mut book, &[], 7);
        let plan = plan.unwrap();
        assert_eq!(plan.qty, 333);
        assert!(matches!(ev.as_slice(), [JournalEvent::Signal { .. }, JournalEvent::Ticket { ts: 7, qty: 333, .. }]));
        assert_eq!(plan.place_action("index:TCS_NS"), Action::PlaceEntry { market: "index:TCS_NS".into(), qty: 333, limit: 1001.0, product: Product::Mis });
        // With 16,000 already at risk, 4,995 more breaks the 2% open-risk cap.
        let open = [pos(100.0, 99.0, 16_000)];
        let s5 = Settings { daily_loss_pct: 5.0, ..Settings::default() };
        let (plan, ev) = prepare_entry(&s5, &sig, &i, &mut book, &open, 8);
        assert_eq!(plan.unwrap_err().kind, BlockKind::OpenRisk);
        assert!(matches!(&ev[1], JournalEvent::Blocked { kind: BlockKind::OpenRisk, .. }));
    }

    #[test]
    fn with_qty_scales_the_plan_down_only() {
        let s = Settings::default();
        let p = size(&s, &input(1000.0, 995.0, Some(30.0))).unwrap();
        let q = p.with_qty(100, &s);
        assert_eq!((q.qty, q.risk_rs, q.notional), (100, 1500.0, 100_100.0));
        assert!((q.margin - 20_020.0).abs() < 1e-6);
        assert_eq!(p.with_qty(10_000, &s).qty, 333);
    }

    fn regime(state: RegimeState, multiplier: f64) -> Option<Regime> {
        Some(Regime { state, probability: 0.7, multiplier })
    }

    const VECTORS: &str = include_str!("regime-vectors.json");

    #[test]
    fn regime_qty_matches_the_shared_vectors() {
        let v: serde_json::Value = serde_json::from_str(VECTORS).unwrap();
        for c in v["regimeQty"].as_array().unwrap() {
            let (qty, m, out) = (c["qty"].as_u64().unwrap() as u32, c["multiplier"].as_f64().unwrap(), c["out"].as_u64().unwrap() as u32);
            assert_eq!(regime_qty(qty, m), out, "{c}");
        }
        assert_eq!(regime_qty(7, f64::NAN), 7, "not a number: unscaled");
        assert_eq!(regime_qty(7, f64::INFINITY), 7);
    }

    #[test]
    fn size_matches_the_shared_vectors() {
        let v: serde_json::Value = serde_json::from_str(VECTORS).unwrap();
        for c in v["size"].as_array().unwrap() {
            let f = |k: &str| c[k].as_f64().unwrap();
            let s = Settings { capital: f("capital"), risk_pct: f("riskPct"), max_notional_pct: f("maxNotionalPct"), entry_limit_pct: 0.0, min_stop_pct: 0.01, regime_scale: true, ..Settings::default() };
            let i = SizingInput { regime: regime(RegimeState::Choppy, f("multiplier")), available_margin: 1e12, ..input(f("entry"), f("stop"), None) };
            let want = c["qty"].as_u64().unwrap() as u32;
            match size(&s, &i) {
                Ok(p) => {
                    assert_eq!((p.entry_limit, p.stop), (f("entry"), f("stop")), "{c}");
                    assert_eq!(p.qty, want, "{c}");
                    assert_eq!(p.regime.unwrap().full_qty, Some(c["fullQty"].as_u64().unwrap() as u32), "{c}");
                }
                Err(b) => {
                    assert_eq!(want, 0, "{c}: {}", b.reason);
                    assert_eq!(b.kind, BlockKind::ZeroQty);
                }
            }
        }
    }

    #[test]
    fn the_regime_scales_only_with_the_switch_on_and_a_regime_in_force() {
        let on = Settings { regime_scale: true, ..Settings::default() };
        let off = Settings::default();
        // Entry 1001, ATR stop 986: 333 shares by risk.
        let base = input(1000.0, 995.0, Some(30.0));
        for (state, m, want) in [(RegimeState::Up, 1.0, 333), (RegimeState::Choppy, 0.6, 199), (RegimeState::Down, 0.3, 99)] {
            let i = base.with_regime(regime(state, m));
            let p = size(&on, &i).unwrap();
            assert_eq!(p.qty, want, "{state:?} on");
            assert_eq!(p.regime, Some(RegimeApplied { state, probability: 0.7, multiplier: m, full_qty: Some(333) }));
            assert!((p.risk_rs - want as f64 * 15.0).abs() < 1e-9, "the risk is the scaled shares'");
            let p = size(&off, &i).unwrap();
            assert_eq!((p.qty, p.regime), (333, None), "{state:?} off: the rules' size, nothing recorded");
        }
        // On, but no regime in force (missing, stale, too short a history): the rules' size, nothing recorded.
        let p = size(&on, &base).unwrap();
        assert_eq!((p.qty, p.regime), (333, None));
    }

    #[test]
    fn scaling_never_increases_the_size() {
        for qty in 0..600u32 {
            for m in [-0.5, 0.0, 0.01, 0.3, 0.6, 0.999, 1.0, 1.7, f64::NAN] {
                assert!(regime_qty(qty, m) <= qty, "{qty} × {m}");
            }
        }
        let on = Settings { regime_scale: true, ..Settings::default() };
        for capital in [5e4, 2e5, 1e6, 7e6] {
            for (last, low) in [(1000.0, 995.0), (100.0, 97.0), (2500.0, 2400.0), (35.0, 34.5)] {
                for margin in [5e3, 1e5, 1e9] {
                    let s = Settings { capital, ..on.clone() };
                    let i = SizingInput { available_margin: margin, ..input(last, low, None) };
                    let full = size(&s, &i).map(|p| p.qty).unwrap_or(0);
                    for m in [0.3, 0.6, 1.0, 1.4] {
                        let scaled = size(&s, &i.with_regime(regime(RegimeState::Choppy, m))).map(|p| p.qty).unwrap_or(0);
                        assert!(scaled <= full, "capital {capital}, {last}/{low}, margin {margin}, × {m}: {scaled} > {full}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_caps_still_bind_after_scaling() {
        let on = Settings { regime_scale: true, max_notional_pct: 5.0, ..Settings::default() };
        // Notional: 50,000 / 1001 = 49 binds under the scaled 199.
        let p = size(&on, &input(1000.0, 995.0, Some(30.0)).with_regime(regime(RegimeState::Choppy, 0.6))).unwrap();
        assert_eq!((p.qty, p.cap), (49, SizeCap::Notional));
        // Margin: 10,000 × 5 / 1001 = 49 binds under the scaled 99.
        let on = Settings { regime_scale: true, ..Settings::default() };
        let i = SizingInput { available_margin: 10_000.0, ..input(1000.0, 995.0, Some(30.0)) }.with_regime(regime(RegimeState::Down, 0.3));
        let p = size(&on, &i).unwrap();
        assert_eq!((p.qty, p.cap), (49, SizeCap::Margin));
        // Open risk: the risk book checks the scaled plan's risk (16,000 open; 99 × 15 = 1,485 more passes the 2% cap of 20,000, 4,995 would not).
        let sig = EntrySignal { market: "index:TCS_NS".into(), at: 1, pdh: 990.0, close: 999.0, last: 1000.0, rvol: 2.4, day_low: 995.0, atr_daily: Some(30.0), entry_limit: 1001.0, entry_no: 1, reason: "r".into() };
        let s5 = Settings { daily_loss_pct: 5.0, regime_scale: true, ..Settings::default() };
        let open = [pos(100.0, 99.0, 16_000)];
        let i = SizingInput::from_signal(&sig, 0.05, 1e9, 5.0);
        let (plan, _) = prepare_entry(&s5, &sig, &i, &mut RiskBook::new(), &open, 8);
        assert_eq!(plan.unwrap_err().kind, BlockKind::OpenRisk, "unscaled: over the cap");
        let (plan, ev) = prepare_entry(&s5, &sig, &i.with_regime(regime(RegimeState::Down, 0.3)), &mut RiskBook::new(), &open, 8);
        assert_eq!(plan.unwrap().qty, 99, "scaled: within it");
        assert!(matches!(&ev[1], JournalEvent::Ticket { qty: 99, regime: Some(RegimeApplied { state: RegimeState::Down, .. }), .. }), "the ticket line records the regime");
        // The daily loss limit refuses the scaled entry as any other: 49,000 lost of the 50,000 allowed.
        let mut book = RiskBook::new();
        book.add_realised(-49_000.0);
        let (plan, _) = prepare_entry(&s5, &sig, &i.with_regime(regime(RegimeState::Down, 0.3)), &mut book, &[], 9);
        assert_eq!(plan.unwrap_err().kind, BlockKind::DailyLoss, "the daily loss limit still binds");
    }

    #[test]
    fn with_qty_keeps_the_regime_and_words_say_it() {
        let on = Settings { regime_scale: true, ..Settings::default() };
        let p = size(&on, &input(1000.0, 995.0, Some(30.0)).with_regime(regime(RegimeState::Choppy, 0.6))).unwrap();
        assert_eq!(p.with_qty(50, &on).regime, p.regime);
        assert_eq!(p.regime.unwrap().words(), "Regime: Choppy ×0.6");
        assert_eq!(RegimeApplied { state: RegimeState::Up, probability: 0.9, multiplier: 1.0, full_qty: None }.words(), "Regime: Uptrend ×1");
        let json = serde_json::to_value(p.regime.unwrap()).unwrap();
        assert_eq!(json, serde_json::json!({"state": "choppy", "probability": 0.7, "multiplier": 0.6, "fullQty": 333}));
        // A plan of before the regime was kept reads as before.
        let old: OrderPlan = serde_json::from_str(r#"{"qty":1,"entryLimit":1.0,"stop":0.5,"slLimit":0.45,"tick":0.05,"riskPerShare":0.5,"riskRs":0.5,"riskPct":0.0,"notional":1.0,"margin":0.2,"stopBasis":"minPct","cap":"risk"}"#).unwrap();
        assert_eq!(old.regime, None);
        assert!(!serde_json::to_string(&old).unwrap().contains("regime"));
    }
}
