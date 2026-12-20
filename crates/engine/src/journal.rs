//! Journal lines: one per decision, appended by the server to
//! `{data}/trade/journal/{YYYYMMDD}.jsonl`. Serialization is deterministic:
//! fixed field order, `type` first, no maps.

use serde::{Deserialize, Serialize};

use crate::action::OrderRole;
use crate::exit_plan::{Preset, TrailSpec};
use crate::position::{ExitReason, Product};
use crate::review::{DecidedBy, ReviewChecks};
use crate::risk::BlockKind;
use crate::sizing::{RegimeApplied, SizeCap, StopBasis};

/// Why a stop moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StopMoveWhy {
    /// Placed with the entry fill.
    Initial,
    /// To entry, after the partial.
    Breakeven,
    /// The MIS 5-min trail.
    Trail,
    /// The carry's overnight stop: the carry day's low.
    Carry,
    /// An MTF morning: the previous completed day's low.
    Overnight,
    /// The owner.
    Manual,
}

/// One target of an exit plan as sized at the entry fill.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanTarget {
    /// 1-based.
    pub target: u32,
    pub price: f64,
    pub qty: u32,
}

/// `ts` is epoch milliseconds UTC throughout.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum JournalEvent {
    /// An entry signal: a 5-min close above PDH with RVol.
    #[serde(rename_all = "camelCase")]
    Signal { ts: i64, market: String, pdh: f64, close: f64, last: f64, rvol: f64, entry_no: u32, reason: String },
    /// A sized order, ready to confirm or place.
    #[serde(rename_all = "camelCase")]
    Ticket {
        ts: i64,
        market: String,
        qty: u32,
        entry_limit: f64,
        stop: f64,
        sl_limit: f64,
        risk_rs: f64,
        risk_pct: f64,
        notional: f64,
        stop_basis: StopBasis,
        cap: SizeCap,
        /// Sized down by the market regime. Left out when not.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        regime: Option<RegimeApplied>,
    },
    /// A fill; `expected` is the price asked for, so `slippage` is what the
    /// fill cost against it (positive: worse).
    #[serde(rename_all = "camelCase")]
    Fill { ts: i64, market: String, position_id: String, role: OrderRole, buy: bool, qty: u32, price: f64, expected: Option<f64>, slippage: Option<f64> },
    #[serde(rename_all = "camelCase")]
    StopMove { ts: i64, market: String, position_id: String, why: StopMoveWhy, from: Option<f64>, to: f64, sl_limit: f64 },
    #[serde(rename_all = "camelCase")]
    Partial { ts: i64, market: String, position_id: String, qty: u32, limit: f64, at: f64, reason: String },
    #[serde(rename_all = "camelCase")]
    Exit { ts: i64, market: String, position_id: String, reason: ExitReason, qty: u32, limit: Option<f64>, at: f64, gap: bool },
    /// A position's last share sold: its result.
    #[serde(rename_all = "camelCase")]
    Closed { ts: i64, market: String, position_id: String, reason: ExitReason, pnl: f64, r_multiple: f64, mae_r: f64, mfe_r: f64, product: Product },
    /// The 15:00 carry review.
    #[serde(rename_all = "camelCase")]
    Review { ts: i64, market: String, position_id: String, carry: bool, checks: ReviewChecks, reasons: Vec<String>, decided_by: DecidedBy },
    /// Carried to MTF: the intraday shares sold (`sold` at `sell_price`) and
    /// `qty` bought back as MTF at `buy_price`, one trade throughout;
    /// `switch_cost` = (buy − sell) × qty, the rupees the sale and the buy
    /// back cost (counted in the position's P&L); `trim_qty` = sold − qty.
    /// The last four are absent in lines from before the switch (an in-place
    /// conversion then).
    #[serde(rename_all = "camelCase")]
    Carry {
        ts: i64,
        market: String,
        position_id: String,
        qty: u32,
        stop: f64,
        trim_qty: u32,
        carried_risk: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sold: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sell_price: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        buy_price: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        switch_cost: Option<f64>,
    },
    /// An entry a rule stopped.
    #[serde(rename_all = "camelCase")]
    Blocked { ts: i64, market: String, kind: BlockKind, reason: String },
    /// An exit plan, sized on the entry fill (crate::exit_plan).
    #[serde(rename_all = "camelCase")]
    PlanSet {
        ts: i64,
        market: String,
        position_id: String,
        preset: Option<Preset>,
        targets: Vec<PlanTarget>,
        breakeven_after_tp1: bool,
        trail: Option<TrailSpec>,
        /// The time exit's moment, epoch ms.
        deadline: Option<i64>,
        bars: Option<u32>,
        warnings: Vec<String>,
    },
    /// The price reached a plan's target (`price`, 1-based `target`): `qty`
    /// shares on a limit sell at `limit`.
    #[serde(rename_all = "camelCase")]
    Tranche { ts: i64, market: String, position_id: String, target: u32, qty: u32, limit: f64, at: f64, price: f64 },
    /// A plan's target sold `qty` at `price`; `left` shares of the position remain.
    #[serde(rename_all = "camelCase")]
    TrancheFilled { ts: i64, market: String, position_id: String, target: u32, qty: u32, price: f64, left: u32 },
}

impl JournalEvent {
    /// One JSONL line.
    pub fn to_line(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_event_serializes_deterministically() {
        let checks = ReviewChecks { mtf: true, r_multiple: true, close_in_range: false, no_events: true, market_ok: true, margin: true };
        let cases: Vec<(JournalEvent, &str)> = vec![
            (
                JournalEvent::Signal { ts: 1, market: "index:A_NS".into(), pdh: 100.0, close: 101.5, last: 101.6, rvol: 2.5, entry_no: 1, reason: "r".into() },
                r#"{"type":"signal","ts":1,"market":"index:A_NS","pdh":100.0,"close":101.5,"last":101.6,"rvol":2.5,"entryNo":1,"reason":"r"}"#,
            ),
            (
                JournalEvent::Ticket { ts: 2, market: "index:A_NS".into(), qty: 333, entry_limit: 1001.0, stop: 986.0, sl_limit: 981.05, risk_rs: 4995.0, risk_pct: 0.4995, notional: 333333.0, stop_basis: StopBasis::Atr, cap: SizeCap::Risk, regime: None },
                r#"{"type":"ticket","ts":2,"market":"index:A_NS","qty":333,"entryLimit":1001.0,"stop":986.0,"slLimit":981.05,"riskRs":4995.0,"riskPct":0.4995,"notional":333333.0,"stopBasis":"atr","cap":"risk"}"#,
            ),
            (
                JournalEvent::Ticket {
                    ts: 2,
                    market: "index:A_NS".into(),
                    qty: 199,
                    entry_limit: 1001.0,
                    stop: 986.0,
                    sl_limit: 981.05,
                    risk_rs: 2985.0,
                    risk_pct: 0.2985,
                    notional: 199199.0,
                    stop_basis: StopBasis::Atr,
                    cap: SizeCap::Risk,
                    regime: Some(RegimeApplied { state: crate::sizing::RegimeState::Choppy, probability: 0.71, multiplier: 0.6, full_qty: Some(333) }),
                },
                r#"{"type":"ticket","ts":2,"market":"index:A_NS","qty":199,"entryLimit":1001.0,"stop":986.0,"slLimit":981.05,"riskRs":2985.0,"riskPct":0.2985,"notional":199199.0,"stopBasis":"atr","cap":"risk","regime":{"state":"choppy","probability":0.71,"multiplier":0.6,"fullQty":333}}"#,
            ),
            (
                JournalEvent::Fill { ts: 3, market: "index:A_NS".into(), position_id: "p1".into(), role: OrderRole::Entry, buy: true, qty: 10, price: 100.0, expected: Some(100.1), slippage: None },
                r#"{"type":"fill","ts":3,"market":"index:A_NS","positionId":"p1","role":"entry","buy":true,"qty":10,"price":100.0,"expected":100.1,"slippage":null}"#,
            ),
            (
                JournalEvent::StopMove { ts: 4, market: "index:A_NS".into(), position_id: "p1".into(), why: StopMoveWhy::Breakeven, from: Some(99.0), to: 100.0, sl_limit: 99.5 },
                r#"{"type":"stopMove","ts":4,"market":"index:A_NS","positionId":"p1","why":"breakeven","from":99.0,"to":100.0,"slLimit":99.5}"#,
            ),
            (
                JournalEvent::Partial { ts: 5, market: "index:A_NS".into(), position_id: "p1".into(), qty: 5, limit: 103.85, at: 104.0, reason: "+4% from entry 100.00".into() },
                r#"{"type":"partial","ts":5,"market":"index:A_NS","positionId":"p1","qty":5,"limit":103.85,"at":104.0,"reason":"+4% from entry 100.00"}"#,
            ),
            (
                JournalEvent::Exit { ts: 6, market: "index:A_NS".into(), position_id: "p1".into(), reason: ExitReason::StopGap, qty: 5, limit: Some(95.05), at: 97.0, gap: true },
                r#"{"type":"exit","ts":6,"market":"index:A_NS","positionId":"p1","reason":"stopGap","qty":5,"limit":95.05,"at":97.0,"gap":true}"#,
            ),
            (
                JournalEvent::Closed { ts: 7, market: "index:A_NS".into(), position_id: "p1".into(), reason: ExitReason::SquareOff, pnl: 120.5, r_multiple: 1.2, mae_r: 0.3, mfe_r: 2.0, product: Product::Mis },
                r#"{"type":"closed","ts":7,"market":"index:A_NS","positionId":"p1","reason":"squareOff","pnl":120.5,"rMultiple":1.2,"maeR":0.3,"mfeR":2.0,"product":"intraday"}"#,
            ),
            (
                JournalEvent::Review { ts: 8, market: "index:A_NS".into(), position_id: "p1".into(), carry: false, checks, reasons: vec!["a".into(), "b".into()], decided_by: DecidedBy::Rules },
                r#"{"type":"review","ts":8,"market":"index:A_NS","positionId":"p1","carry":false,"checks":{"mtf":true,"rMultiple":true,"closeInRange":false,"noEvents":true,"marketOk":true,"margin":true},"reasons":["a","b"],"decidedBy":"rules"}"#,
            ),
            (
                JournalEvent::Carry { ts: 9, market: "index:A_NS".into(), position_id: "p1".into(), qty: 1666, stop: 97.0, trim_qty: 1334, carried_risk: 4998.0, sold: None, sell_price: None, buy_price: None, switch_cost: None },
                r#"{"type":"carry","ts":9,"market":"index:A_NS","positionId":"p1","qty":1666,"stop":97.0,"trimQty":1334,"carriedRisk":4998.0}"#,
            ),
            (
                JournalEvent::Carry { ts: 9, market: "index:A_NS".into(), position_id: "p1".into(), qty: 1666, stop: 97.0, trim_qty: 1334, carried_risk: 4998.0, sold: Some(3000), sell_price: Some(102.9), buy_price: Some(103.0), switch_cost: Some(166.6) },
                r#"{"type":"carry","ts":9,"market":"index:A_NS","positionId":"p1","qty":1666,"stop":97.0,"trimQty":1334,"carriedRisk":4998.0,"sold":3000,"sellPrice":102.9,"buyPrice":103.0,"switchCost":166.6}"#,
            ),
            (
                JournalEvent::Blocked { ts: 10, market: "index:A_NS".into(), kind: BlockKind::OpenRisk, reason: "Open risk".into() },
                r#"{"type":"blocked","ts":10,"market":"index:A_NS","kind":"openRisk","reason":"Open risk"}"#,
            ),
            (
                JournalEvent::PlanSet {
                    ts: 11,
                    market: "index:A_NS".into(),
                    position_id: "p1".into(),
                    preset: Some(Preset::Thirds),
                    targets: vec![PlanTarget { target: 1, price: 103.0, qty: 30 }],
                    breakeven_after_tp1: true,
                    trail: None,
                    deadline: None,
                    bars: Some(6),
                    warnings: vec!["w".into()],
                },
                r#"{"type":"planSet","ts":11,"market":"index:A_NS","positionId":"p1","preset":"thirds","targets":[{"target":1,"price":103.0,"qty":30}],"breakevenAfterTp1":true,"trail":null,"deadline":null,"bars":6,"warnings":["w"]}"#,
            ),
            (
                JournalEvent::Tranche { ts: 12, market: "index:A_NS".into(), position_id: "p1".into(), target: 1, qty: 30, limit: 102.85, at: 103.0, price: 103.0 },
                r#"{"type":"tranche","ts":12,"market":"index:A_NS","positionId":"p1","target":1,"qty":30,"limit":102.85,"at":103.0,"price":103.0}"#,
            ),
            (
                JournalEvent::TrancheFilled { ts: 13, market: "index:A_NS".into(), position_id: "p1".into(), target: 1, qty: 30, price: 102.9, left: 60 },
                r#"{"type":"trancheFilled","ts":13,"market":"index:A_NS","positionId":"p1","target":1,"qty":30,"price":102.9,"left":60}"#,
            ),
        ];
        for (ev, want) in cases {
            assert_eq!(ev.to_line(), want);
            // Same line twice, and it reads back as itself.
            assert_eq!(ev.to_line(), want);
            assert_eq!(serde_json::from_str::<JournalEvent>(want).unwrap(), ev);
        }
    }

    #[test]
    fn a_trade_journals_in_order() {
        use crate::action::Action;
        use crate::position::tests::pos;
        use crate::settings::Settings;
        let s = Settings::default();
        let mut p = pos(100.0, 99.0, 10);
        let mut lines = Vec::new();
        for out in [p.on_tick(104.0, 1, &s), p.on_fill(OrderRole::Partial, 5, 103.9, 2), p.exit(ExitReason::SquareOff, 3, &s), p.on_fill(OrderRole::Exit, 5, 104.5, 4)] {
            assert!(out.actions.iter().all(|a| !matches!(a, Action::PlaceEntry { .. })));
            lines.extend(out.events.iter().map(|e| e.to_line()));
        }
        let types: Vec<&str> = lines.iter().map(|l| l.split('"').nth(3).unwrap()).collect();
        assert_eq!(types, ["partial", "stopMove", "fill", "exit", "fill", "closed"]);
        assert!(lines[5].contains(r#""reason":"squareOff","pnl":42.0,"rMultiple":4.2"#), "{}", lines[5]);
    }
}
