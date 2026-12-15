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
}

impl SizingInput {
    /// From a signal, with the account's figures.
    pub fn from_signal(sig: &EntrySignal, tick: f64, available_margin: f64, leverage: f64) -> Self {
        Self { last: sig.last, day_low: sig.day_low, atr_daily: sig.atr_daily, tick, available_margin, leverage }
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
    let by_risk = whole(pct(s.capital, s.risk_pct) / risk_per_share);
    let by_notional = whole(pct(s.capital, s.max_notional_pct) / entry_limit);
    let by_margin = whole(i.available_margin.max(0.0) * leverage / entry_limit);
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
        SizingInput { last, day_low, atr_daily: atr, tick: 0.05, available_margin: 1e9, leverage: 5.0 }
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
}
