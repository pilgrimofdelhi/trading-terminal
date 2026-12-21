//! The position manager: one long position from its entry fill to its last
//! sale, as a state machine fed ticks, completed 5-min bars, fills and the
//! day's times.
//!
//! - **Stop** (each tick). The broker holds an SL-limit sell: trigger at the
//!   stop, limit `slLimitGapPct` below. A price between the two means the
//!   broker's stop is filling: nothing to do but wait for its fill. A price
//!   below the limit means the stop cannot fill: cancel it and sell with an
//!   aggressive limit ([`AGGRESSIVE_EXIT_PCT`] below the last price), flagged
//!   as a gap; if the price keeps falling through that limit, re-price it.
//! - **Partial** (each tick). At entry × (1 + `partialAtPct`%), sell
//!   ⌊qty × `partialFrac`⌋ (at least 1; a 1-share position sells outright),
//!   and move the stop to breakeven (the entry, up to a tick).
//! - **Trail** (each completed 5-min bar; MIS, after the partial).
//!   EMA(`trailEma`) − `trailAtrMult` × ATR(14) of the 5-min chart, down to a
//!   tick; up only, so never below breakeven. A trail at or above the bar's
//!   close exits instead (a stop cannot sit above the price).
//! - **Carry** (15:00, see [`crate::review`]): to MTF, stop to the carry day's
//!   low, trimmed so the carried risk is at most `riskPct` of capital. Done
//!   as a sale of the intraday shares and a buy back of the kept ones as MTF
//!   (a real broker cannot convert MIS to MTF), one trade throughout: the buy
//!   back's cost against the sale counts in its P&L.
//! - **MTF mornings**: stop = max(stop, previous completed day's low); stops
//!   are day orders, so the server places one again after each close, and the
//!   morning's stop changes that one ([`Action::ModifyStop`], which places it
//!   when none is working): one stop order per position, never two. An open at
//!   or below it exits with an aggressive limit.
//! - **MAE/MFE**: the lowest and highest prices seen since entry.
//!
//! A **manual** position (the chart ticket's order, [`Position::open_manual`])
//! is not the rulebook's: it comes off only as the owner asked. Its stop is
//! the owner's (no `minStopPct` floor, no MTF morning raise), a target sells
//! everything held there, an exit plan runs as given, and with neither it sits
//! on its stop: no partial, no breakeven, no trail (docs/trading-rulebook.md,
//! "Manual orders"). Intraday ones still go at the square-off.

use serde::{Deserialize, Serialize};
use tradoor_core::Candle;

use crate::action::{Action, OrderRole, Outcome};
use crate::exit_plan::{Dir, ExitPlan};
use crate::journal::{JournalEvent, PlanTarget, StopMoveWhy};
use crate::price::{AGGRESSIVE_EXIT_PCT, EPS, ceil_tick, floor_tick, money, pct, rs, sell_limit, whole};
use crate::settings::Settings;
use crate::sizing::{OrderPlan, sl_limit};

/// A position's product; `"intraday"` or `"mtf"` in JSON, as the broker types say.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Product {
    #[serde(rename = "intraday")]
    Mis,
    Mtf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PositionStatus {
    Open,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExitReason {
    /// The initial (or carry/overnight) stop, below entry.
    Stop,
    /// The stop at entry, after the partial.
    Breakeven,
    /// The MIS trail.
    Trail,
    /// The price gapped below the stop's limit intraday.
    StopGap,
    /// An MTF position opened at or below its stop.
    GapOpen,
    /// The partial took the whole (1-share) position.
    Target,
    /// Not carried: out at `squareOff`.
    SquareOff,
    Manual,
    Kill,
    /// An exit plan's time exit: its time of day, or its bars with no target reached.
    TimeExit,
}

impl ExitReason {
    /// Whether the trade ended at its stop, whatever level the stop stood at
    /// (the initial one, breakeven, a carry or overnight stop, or past it on a
    /// gap): what allows the day's one re-entry. The trail, the target, the
    /// square-off and the owner's or the kill switch's exits do not.
    pub fn is_stop_out(self) -> bool {
        matches!(self, ExitReason::Stop | ExitReason::Breakeven | ExitReason::StopGap | ExitReason::GapOpen)
    }
}

/// A working sell order of the engine's own (not the stop).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingExit {
    pub reason: ExitReason,
    pub qty: u32,
    pub limit: f64,
    pub gap: bool,
}

/// A working partial sell.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingPartial {
    pub qty: u32,
    pub limit: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Position {
    pub id: String,
    pub market: String,
    pub product: Product,
    /// Shares held now.
    pub qty: u32,
    pub initial_qty: u32,
    /// Average entry price.
    pub entry: f64,
    pub initial_stop: f64,
    /// The stop's trigger.
    pub stop: f64,
    /// The stop's limit.
    pub sl_limit: f64,
    pub tick: f64,
    pub ltp: f64,
    /// Rupees realised by sales so far.
    pub realised: f64,
    pub partial_done: bool,
    pub partial: Option<PendingPartial>,
    /// The MIS trail has moved the stop.
    pub trailing: bool,
    pub carried: bool,
    /// The price reached the stop and the broker's stop order is filling.
    pub stop_triggered: bool,
    /// A gap below a stop forced an aggressive exit.
    pub gap: bool,
    pub exit: Option<PendingExit>,
    /// Highest and lowest prices since entry.
    pub high: f64,
    pub low: f64,
    pub opened: i64,
    pub closed: Option<i64>,
    pub status: PositionStatus,
    pub exit_reason: Option<ExitReason>,
    /// The owner's take-profit (the chart ticket's target): the whole position
    /// is sold once the price reaches it. Held here, not at the broker: the
    /// shares are already on the stop order, and one sell order per share.
    #[serde(default)]
    pub target: Option<f64>,
    /// How it comes off, when asked for with the order
    /// ([`crate::exit_plan`]); `None`: the rulebook's partial and trail (a
    /// manual position: its target, else its stop, alone).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_plan: Option<ExitPlan>,
    /// The owner's own order (the chart ticket's): exits only as asked, never
    /// the rulebook's partial, breakeven or trail. Left out of the JSON when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub manual: bool,
}

impl Position {
    /// From the entry fill of `plan`'s order: places the stop. The stop is the
    /// plan's, or lower if the fill came in under the limit, so it stays at
    /// least `minStopPct` below the actual entry.
    pub fn open(id: impl Into<String>, market: impl Into<String>, plan: &OrderPlan, qty: u32, price: f64, now_ms: i64, s: &Settings) -> (Self, Outcome) {
        let stop = plan.stop.min(floor_tick(price * (1.0 - s.min_stop_pct / 100.0), plan.tick));
        Self::opened(id.into(), market.into(), plan, qty, price, stop, false, now_ms, s)
    }

    /// A manual order's entry fill (the chart ticket's): the stop is exactly
    /// the owner's, never clamped, and the position exits only as the owner
    /// asked ([`Position::manual`]).
    pub fn open_manual(id: impl Into<String>, market: impl Into<String>, plan: &OrderPlan, qty: u32, price: f64, now_ms: i64, s: &Settings) -> (Self, Outcome) {
        Self::opened(id.into(), market.into(), plan, qty, price, plan.stop, true, now_ms, s)
    }

    #[allow(clippy::too_many_arguments)]
    fn opened(id: String, market: String, plan: &OrderPlan, qty: u32, price: f64, stop: f64, manual: bool, now_ms: i64, s: &Settings) -> (Self, Outcome) {
        let tick = plan.tick;
        let p = Position {
            id,
            market,
            product: Product::Mis,
            qty,
            initial_qty: qty,
            entry: price,
            initial_stop: stop,
            stop,
            sl_limit: sl_limit(s, stop, tick),
            tick,
            ltp: price,
            realised: 0.0,
            partial_done: false,
            partial: None,
            trailing: false,
            carried: false,
            stop_triggered: false,
            gap: false,
            exit: None,
            high: price,
            low: price,
            opened: now_ms,
            closed: None,
            status: PositionStatus::Open,
            exit_reason: None,
            target: None,
            exit_plan: None,
            manual,
        };
        let mut out = Outcome::default();
        out.events.push(JournalEvent::Fill {
            ts: now_ms,
            market: p.market.clone(),
            position_id: p.id.clone(),
            role: OrderRole::Entry,
            buy: true,
            qty,
            price,
            expected: Some(plan.entry_limit),
            slippage: Some(price - plan.entry_limit),
        });
        out.events.push(p.stop_event(now_ms, StopMoveWhy::Initial, None));
        out.actions.push(Action::PlaceStop { position_id: p.id.clone(), market: p.market.clone(), qty, trigger: p.stop, limit: p.sl_limit });
        (p, out)
    }

    pub fn is_open(&self) -> bool {
        self.status == PositionStatus::Open
    }

    /// Initial risk per share.
    pub fn risk_per_share(&self) -> f64 {
        self.entry - self.initial_stop
    }

    /// max(0, entry − stop) × qty: what the stop still risks.
    pub fn open_risk(&self) -> f64 {
        if self.is_open() { (self.entry - self.stop).max(0.0) * self.qty as f64 } else { 0.0 }
    }

    pub fn unrealised(&self) -> f64 {
        (self.ltp - self.entry) * self.qty as f64
    }

    pub fn pnl(&self) -> f64 {
        self.realised + self.unrealised()
    }

    /// The whole trade's P&L in R (initial risk × initial qty).
    pub fn r_multiple(&self) -> f64 {
        self.in_r(self.pnl() / self.initial_qty.max(1) as f64)
    }

    /// The R multiple were the last price `last`.
    pub fn r_multiple_at(&self, last: f64) -> f64 {
        self.in_r((self.realised + (last - self.entry) * self.qty as f64) / self.initial_qty.max(1) as f64)
    }

    fn in_r(&self, per_share: f64) -> f64 {
        let r = self.risk_per_share();
        if r > 0.0 { per_share / r } else { 0.0 }
    }

    /// Maximum adverse excursion, rupees per share (≥ 0).
    pub fn mae(&self) -> f64 {
        (self.entry - self.low).max(0.0)
    }

    /// Maximum favourable excursion, rupees per share (≥ 0).
    pub fn mfe(&self) -> f64 {
        (self.high - self.entry).max(0.0)
    }

    pub fn mae_r(&self) -> f64 {
        self.in_r(self.mae())
    }

    pub fn mfe_r(&self) -> f64 {
        self.in_r(self.mfe())
    }

    /// The shares the stop order covers: all but a working partial's.
    pub fn stop_qty(&self) -> u32 {
        self.qty - self.partial.map_or(0, |p| p.qty).min(self.qty)
    }

    fn mark(&mut self, price: f64) {
        self.ltp = price;
        self.high = self.high.max(price);
        self.low = self.low.min(price);
    }

    fn stop_event(&self, now_ms: i64, why: StopMoveWhy, from: Option<f64>) -> JournalEvent {
        JournalEvent::StopMove { ts: now_ms, market: self.market.clone(), position_id: self.id.clone(), why, from, to: self.stop, sl_limit: self.sl_limit }
    }

    fn set_stop_level(&mut self, to: f64, s: &Settings) {
        self.stop = to;
        self.sl_limit = sl_limit(s, to, self.tick);
    }

    fn modify_stop_action(&self) -> Action {
        Action::ModifyStop { position_id: self.id.clone(), market: self.market.clone(), qty: self.stop_qty(), trigger: self.stop, limit: self.sl_limit }
    }

    fn move_stop(&mut self, to: f64, why: StopMoveWhy, now_ms: i64, s: &Settings, out: &mut Outcome) {
        let from = self.stop;
        self.set_stop_level(to, s);
        out.actions.push(self.modify_stop_action());
        out.events.push(self.stop_event(now_ms, why, Some(from)));
    }

    /// Sell everything: cancels the stop and any partial.
    fn start_exit(&mut self, reason: ExitReason, limit: f64, gap: bool, now_ms: i64, out: &mut Outcome) {
        self.partial = None;
        self.gap |= gap;
        self.exit = Some(PendingExit { reason, qty: self.qty, limit, gap });
        out.actions.push(Action::Exit { position_id: self.id.clone(), market: self.market.clone(), qty: self.qty, limit, reason, gap });
        out.events.push(JournalEvent::Exit { ts: now_ms, market: self.market.clone(), position_id: self.id.clone(), reason, qty: self.qty, limit: Some(limit), at: self.ltp, gap });
    }

    /// What a fill of the broker's stop is called.
    fn stop_reason(&self) -> ExitReason {
        if self.trailing {
            ExitReason::Trail
        } else if self.manual && !self.exit_plan.as_ref().is_some_and(|p| p.breakeven_after_tp1) {
            // The owner's stop, wherever the owner put it: only a plan's breakeven is one.
            ExitReason::Stop
        } else if self.stop >= self.entry - EPS {
            ExitReason::Breakeven
        } else {
            ExitReason::Stop
        }
    }

    /// Each tick: the stop, a gap past it, the partial and breakeven.
    pub fn on_tick(&mut self, ltp: f64, now_ms: i64, s: &Settings) -> Outcome {
        let mut out = Outcome::default();
        if !self.is_open() || !(ltp.is_finite() && ltp > 0.0) {
            return out;
        }
        self.mark(ltp);
        if let Some(ex) = self.exit {
            // An exit is working; a price through its limit means it will not fill there.
            if ltp < ex.limit - EPS {
                let limit = sell_limit(ltp, AGGRESSIVE_EXIT_PCT, self.tick);
                self.exit = Some(PendingExit { limit, ..ex });
                out.actions.push(Action::Exit { position_id: self.id.clone(), market: self.market.clone(), qty: ex.qty, limit, reason: ex.reason, gap: ex.gap });
            }
            return out;
        }
        if ltp <= self.stop + EPS {
            if ltp >= self.sl_limit - EPS {
                // Between trigger and limit: the broker's SL-limit fills.
                self.stop_triggered = true;
            } else {
                self.start_exit(ExitReason::StopGap, sell_limit(ltp, AGGRESSIVE_EXIT_PCT, self.tick), true, now_ms, &mut out);
            }
            return out;
        }
        if self.stop_triggered {
            return out;
        }
        // An exit plan runs its own targets (the owner's single target is never set beside one).
        if self.exit_plan.is_some() {
            self.plan_tick(ltp, now_ms, s, &mut out);
            return out;
        }
        if self.target.is_some_and(|t| ltp >= t - EPS) {
            self.start_exit(ExitReason::Target, sell_limit(ltp, s.entry_limit_pct, self.tick), false, now_ms, &mut out);
            return out;
        }
        if !self.manual && !self.partial_done && ltp >= self.entry * (1.0 + s.partial_at_pct / 100.0) - EPS {
            self.partial_done = true;
            let qty = whole(self.qty as f64 * s.partial_frac).max(1).min(self.qty);
            let limit = sell_limit(ltp, s.entry_limit_pct, self.tick);
            if qty >= self.qty {
                self.start_exit(ExitReason::Target, limit, false, now_ms, &mut out);
                return out;
            }
            self.partial = Some(PendingPartial { qty, limit });
            out.actions.push(Action::PartialExit { position_id: self.id.clone(), market: self.market.clone(), qty, limit });
            out.events.push(JournalEvent::Partial {
                ts: now_ms,
                market: self.market.clone(),
                position_id: self.id.clone(),
                qty,
                limit,
                at: ltp,
                reason: format!("+{}% from entry {}", s.partial_at_pct, rs(self.entry)),
            });
            let be = ceil_tick(self.entry, self.tick);
            if be > self.stop + EPS {
                self.move_stop(be, StopMoveWhy::Breakeven, now_ms, s, &mut out);
            } else {
                out.actions.push(self.modify_stop_action());
            }
        }
        out
    }

    /// Each completed 5-min bar, with the trail level from [`crate::Trail5m`]
    /// after it took this bar (`None` while it warms up).
    pub fn on_bar(&mut self, bar: &Candle, trail: Option<f64>, now_ms: i64, s: &Settings) -> Outcome {
        let mut out = Outcome::default();
        if !self.is_open() {
            return out;
        }
        self.high = self.high.max(bar.high);
        self.low = self.low.min(bar.low);
        self.ltp = bar.close;
        if self.exit_plan.is_some() {
            if self.exit.is_none() && !self.stop_triggered {
                self.plan_bar(bar, now_ms, s, &mut out);
            }
            return out;
        }
        if self.manual || self.product != Product::Mis || !self.partial_done || self.exit.is_some() || self.stop_triggered {
            return out;
        }
        let Some(level) = trail.filter(|t| t.is_finite()) else { return out };
        let to = floor_tick(level, self.tick);
        if to <= self.stop + EPS {
            return out;
        }
        self.trailing = true;
        if to >= bar.close - EPS {
            self.start_exit(ExitReason::Trail, sell_limit(bar.close, s.entry_limit_pct, self.tick), false, now_ms, &mut out);
        } else {
            self.move_stop(to, StopMoveWhy::Trail, now_ms, s, &mut out);
        }
        out
    }

    /// A fill of one of this position's sell orders (`role` from the action
    /// that placed it). Closes the position on its last share.
    pub fn on_fill(&mut self, role: OrderRole, qty: u32, price: f64, now_ms: i64) -> Outcome {
        let mut out = Outcome::default();
        if !self.is_open() || role == OrderRole::Entry {
            return out;
        }
        let q = qty.min(self.qty);
        if q == 0 {
            return out;
        }
        let expected = match role {
            OrderRole::Stop => Some(self.stop),
            OrderRole::Partial => self.partial.map(|p| p.limit),
            OrderRole::Exit => self.exit.map(|e| e.limit),
            OrderRole::Entry => None,
        };
        let stop_reason = self.stop_reason();
        let realised = money((price - self.entry) * q as f64);
        self.qty -= q;
        self.realised = money(self.realised + realised);
        self.ltp = price;
        self.high = self.high.max(price);
        self.low = self.low.min(price);
        out.realised = realised;
        out.events.push(JournalEvent::Fill {
            ts: now_ms,
            market: self.market.clone(),
            position_id: self.id.clone(),
            role,
            buy: false,
            qty: q,
            price,
            expected,
            slippage: expected.map(|e| e - price),
        });
        let mut reason = ExitReason::Target;
        match role {
            OrderRole::Partial => {
                self.partial = self.partial.and_then(|p| (p.qty > q).then_some(PendingPartial { qty: p.qty - q, ..p }));
            }
            OrderRole::Exit => {
                if let Some(ex) = self.exit {
                    reason = ex.reason;
                    self.exit = (ex.qty > q).then_some(PendingExit { qty: ex.qty - q, ..ex });
                }
            }
            OrderRole::Stop => {
                reason = stop_reason;
                self.stop_triggered = true;
                out.events.push(JournalEvent::Exit { ts: now_ms, market: self.market.clone(), position_id: self.id.clone(), reason, qty: q, limit: None, at: price, gap: false });
            }
            OrderRole::Entry => {}
        }
        if let Some(plan) = self.exit_plan.as_mut() {
            // The target order's fill (or an exit of the targets' shares) goes to its targets.
            if role == OrderRole::Partial || (role == OrderRole::Exit && reason == ExitReason::Target) {
                for (i, n) in plan.on_fill(q) {
                    out.events.push(JournalEvent::TrancheFilled { ts: now_ms, market: self.market.clone(), position_id: self.id.clone(), target: i as u32 + 1, qty: n, price, left: self.qty });
                }
            }
            plan.fit(self.qty);
        }
        if self.qty == 0 {
            self.status = PositionStatus::Closed;
            self.closed = Some(now_ms);
            self.exit_reason = Some(reason);
            self.partial = None;
            self.exit = None;
            out.events.push(JournalEvent::Closed {
                ts: now_ms,
                market: self.market.clone(),
                position_id: self.id.clone(),
                reason,
                pnl: self.realised,
                r_multiple: self.r_multiple(),
                mae_r: self.mae_r(),
                mfe_r: self.mfe_r(),
                product: self.product,
            });
        } else if role == OrderRole::Stop && self.exit.is_none() && self.partial.is_some_and(|pp| self.exit_plan.is_some() || self.qty <= pp.qty) {
            // The stop covered all but a working target's (or the rulebook's or the owner's partial's)
            // shares: those, on no stop now, go too.
            self.start_exit(reason, sell_limit(price, AGGRESSIVE_EXIT_PCT, self.tick), false, now_ms, &mut out);
        }
        out
    }

    /// Sell everything at a marketable limit: square-off, the owner's exit, the kill switch.
    pub fn exit(&mut self, reason: ExitReason, now_ms: i64, s: &Settings) -> Outcome {
        let mut out = Outcome::default();
        if self.is_open() && self.exit.is_none() {
            self.start_exit(reason, sell_limit(self.ltp, s.entry_limit_pct, self.tick), false, now_ms, &mut out);
        }
        out
    }

    /// The owner's take-profit (`POST /api/trade/positions/{id}/target`), or
    /// none: above the last price, on a tick; reached, the whole position is sold.
    pub fn set_target(&mut self, target: Option<f64>) -> Result<(), String> {
        if !self.is_open() {
            return Err("The position is closed".into());
        }
        if let Some(t) = target {
            // Up to the tick, as every other target: 1.11 stays 1.11 (no float step to 1.12).
            let to = ceil_tick(t, self.tick);
            if !(to.is_finite() && to > self.ltp + EPS) {
                return Err(format!("A target must be above the last price {}", rs(self.ltp)));
            }
            self.target = Some(to);
        } else {
            self.target = None;
        }
        Ok(())
    }

    /// The owner sets the stop (`POST /api/trade/positions/{id}/stop`): up only
    /// unless `force`, and always below the last price.
    pub fn set_stop(&mut self, stop: f64, force: bool, now_ms: i64, s: &Settings) -> Result<Outcome, String> {
        if !self.is_open() {
            return Err("The position is closed".into());
        }
        let to = floor_tick(stop, self.tick);
        if !force && to < self.stop - EPS {
            return Err(format!("Stops move up only: {} is below the current {}", rs(to), rs(self.stop)));
        }
        if to >= self.ltp - EPS || to <= 0.0 {
            return Err(format!("A stop must be between 0 and the last price {}", rs(self.ltp)));
        }
        let mut out = Outcome::default();
        self.move_stop(to, StopMoveWhy::Manual, now_ms, s, &mut out);
        Ok(out)
    }

    /// Carry to MTF (the review said so, or the owner did). The overnight
    /// stop is `day_low` (the carry day's low, even if that is below the
    /// current stop), and if (entry − stop) × shares is over `riskPct` of
    /// capital only enough shares to bring it there are kept. A real broker
    /// cannot convert MIS to MTF, so the carry is a sale and a buy back: this
    /// asks for it ([`Action::SwitchToMtf`]: every share not on a working
    /// partial sold, the kept ones bought back as MTF) and changes nothing
    /// yet; [`Self::switched_to_mtf`] takes the two fills. If no share could
    /// stay, it exits instead.
    pub fn carry(&mut self, day_low: f64, now_ms: i64, s: &Settings) -> Outcome {
        let mut out = Outcome::default();
        if !self.is_open() || self.product == Product::Mtf || self.exit.is_some() {
            return out;
        }
        let qty = self.stop_qty();
        let to = self.carry_stop(day_low);
        let per_share = self.entry - to;
        let cap = pct(s.capital, s.risk_pct);
        let keep = if per_share > 0.0 && per_share * qty as f64 > cap + 1e-6 { whole(cap / per_share).min(qty) } else { qty };
        if keep == 0 {
            self.start_exit(ExitReason::SquareOff, sell_limit(self.ltp, s.entry_limit_pct, self.tick), false, now_ms, &mut out);
            return out;
        }
        // A working partial's shares go in the sale too (its order is cancelled first).
        out.actions.push(Action::SwitchToMtf { position_id: self.id.clone(), market: self.market.clone(), sell_qty: self.qty, keep_qty: keep, stop: to });
        out
    }

    /// The carry's overnight stop for a day low of `day_low`: that low, and
    /// always a tick under the last price.
    pub fn carry_stop(&self, day_low: f64) -> f64 {
        floor_tick(day_low, self.tick).min(floor_tick(self.ltp - self.tick, self.tick))
    }

    /// The carry's two fills ([`Action::SwitchToMtf`]): `sold` intraday
    /// shares at `sell_price`, `kept` bought back as MTF at `buy_price`. It is
    /// one trade throughout: the entry stays, the trim (`sold − kept`) is
    /// realised at the sale, and the buy back's cost against the sale,
    /// (buy − sell) × kept, is realised as a loss, so the trade's P&L is what
    /// the account made. The stop goes to `stop` (journal: `carry`, then the
    /// stop move).
    #[allow(clippy::too_many_arguments)]
    pub fn switched_to_mtf(&mut self, sold: u32, sell_price: f64, kept: u32, buy_price: f64, stop: f64, now_ms: i64, s: &Settings) -> Outcome {
        let mut out = Outcome::default();
        if !self.is_open() || self.product == Product::Mtf || kept == 0 || kept > sold {
            return out;
        }
        let trim = sold - kept;
        let switch_cost = money((buy_price - sell_price) * kept as f64);
        let realised = money((sell_price - self.entry) * trim as f64 - switch_cost);
        self.qty = self.qty.saturating_sub(trim);
        self.realised = money(self.realised + realised);
        out.realised = realised;
        self.product = Product::Mtf;
        self.carried = true;
        self.trailing = false;
        self.stop_triggered = false;
        self.drop_partial();
        if let Some(plan) = self.exit_plan.as_mut() {
            plan.fit(self.qty);
        }
        self.mark(sell_price);
        self.mark(buy_price);
        let per_share = self.entry - stop;
        if trim > 0 {
            // The trim first, so the journal's next line (the carry) names the sale it came from.
            let cap = pct(s.capital, s.risk_pct);
            out.events.push(JournalEvent::Partial {
                ts: now_ms,
                market: self.market.clone(),
                position_id: self.id.clone(),
                qty: trim,
                limit: sell_price,
                at: sell_price,
                reason: format!("Carry trim: {} carried risk over {}% of capital ({})", rs(per_share * sold as f64), s.risk_pct, rs(cap)),
            });
        }
        out.events.push(JournalEvent::Carry {
            ts: now_ms,
            market: self.market.clone(),
            position_id: self.id.clone(),
            qty: self.qty,
            stop,
            trim_qty: trim,
            carried_risk: per_share.max(0.0) * self.qty as f64,
            sold: Some(sold),
            sell_price: Some(sell_price),
            buy_price: Some(buy_price),
            switch_cost: Some(switch_cost),
        });
        self.move_stop(stop, StopMoveWhy::Carry, now_ms, s, &mut out);
        out
    }

    /// An MTF position at a new session's open (`open` the first price):
    /// stop = max(stop, `prev_day_low`), the working stop changed to it (or
    /// placed, when none works); at or below it, exit.
    pub fn on_session_open(&mut self, open: f64, prev_day_low: f64, now_ms: i64, s: &Settings) -> Outcome {
        let mut out = Outcome::default();
        if !self.is_open() || self.product != Product::Mtf || !(open.is_finite() && open > 0.0) {
            return out;
        }
        self.mark(open);
        // Yesterday's orders were day orders: none is working now.
        self.stop_triggered = false;
        self.drop_partial();
        let pending = self.exit.take();
        // The MTF trail is the rulebook's: a manual position keeps the owner's stop.
        let to = if self.manual { self.stop } else { self.stop.max(floor_tick(prev_day_low, self.tick)) };
        if open <= to + EPS {
            self.start_exit(ExitReason::GapOpen, sell_limit(open, AGGRESSIVE_EXIT_PCT, self.tick), true, now_ms, &mut out);
            return out;
        }
        if let Some(ex) = pending {
            self.start_exit(ex.reason, sell_limit(open, s.entry_limit_pct, self.tick), ex.gap, now_ms, &mut out);
            return out;
        }
        if to > self.stop + EPS {
            let from = self.stop;
            self.set_stop_level(to, s);
            out.events.push(self.stop_event(now_ms, StopMoveWhy::Overnight, Some(from)));
        }
        out.actions.push(self.modify_stop_action());
        out
    }

    /// The working partial could sell only `qty` shares (reduce-only: the
    /// rest are on other sell orders): it, and a plan's targets on it, shrink to that.
    pub fn trim_partial(&mut self, qty: u32) {
        if let Some(pp) = self.partial.as_mut() {
            pp.qty = pp.qty.min(qty);
        }
        if let Some(plan) = self.exit_plan.as_mut() {
            plan.trim_working(qty);
        }
        if qty == 0 {
            self.partial = None;
        }
    }

    /// The working partial (a plan's target order or the owner's) is gone:
    /// a plan's targets on it are reached again by the next price.
    pub fn drop_partial(&mut self) {
        self.partial = None;
        if let Some(plan) = self.exit_plan.as_mut() {
            plan.release();
        }
    }

    /// The exit plan asked for with the order, from the entry fill: its
    /// prices from the fill and the position's initial stop, its shares from
    /// the filled quantity, an ATR or EMA trail warmed on `bars` (the 5-min
    /// bars before now). Long positions only (the position is long).
    pub fn attach_plan(&mut self, mut plan: ExitPlan, bars: &[Candle], now_ms: i64, s: &Settings) -> Outcome {
        let mut out = Outcome::default();
        if !self.is_open() || plan.dir != Dir::Long {
            return out;
        }
        plan.resolve(self.entry, self.initial_stop, self.qty, self.tick);
        plan.warm(bars, s);
        out.events.push(JournalEvent::PlanSet {
            ts: now_ms,
            market: self.market.clone(),
            position_id: self.id.clone(),
            preset: plan.preset,
            targets: plan.tranches.iter().enumerate().map(|(i, t)| PlanTarget { target: i as u32 + 1, price: t.price, qty: t.qty }).collect(),
            breakeven_after_tp1: plan.breakeven_after_tp1,
            trail: plan.trail,
            deadline: plan.deadline,
            bars: plan.time_exit.and_then(|t| t.bars),
            warnings: plan.all_warnings(),
        });
        self.exit_plan = Some(plan);
        out
    }

    /// A further fill of the entry order (a partial fill before it): the
    /// average entry, the quantity, the plan's shares and the stop's quantity
    /// follow what is filled.
    pub fn add_entry(&mut self, qty: u32, price: f64, now_ms: i64) -> Outcome {
        let mut out = Outcome::default();
        if !self.is_open() || qty == 0 || self.exit.is_some() {
            return out;
        }
        let total = self.qty + qty;
        self.entry = (self.entry * self.qty as f64 + price * qty as f64) / total as f64;
        self.qty = total;
        self.initial_qty += qty;
        out.events.push(JournalEvent::Fill { ts: now_ms, market: self.market.clone(), position_id: self.id.clone(), role: OrderRole::Entry, buy: true, qty, price, expected: None, slippage: None });
        let (entry, stop, tick) = (self.entry, self.initial_stop, self.tick);
        if let Some(plan) = self.exit_plan.as_mut() {
            plan.resolve(entry, stop, total, tick);
        }
        out.actions.push(self.modify_stop_action());
        out
    }

    /// A further entry fill that came while the position was already on its
    /// way out (a ladder's rung filling as its exit started): the shares join
    /// the position and the exit is asked again for every share, so nothing
    /// bought is left behind. With no exit working it is [`Self::add_entry`].
    pub fn add_entry_exiting(&mut self, qty: u32, price: f64, now_ms: i64) -> Outcome {
        let Some(ex) = self.exit else { return self.add_entry(qty, price, now_ms) };
        let mut out = Outcome::default();
        if !self.is_open() || qty == 0 {
            return out;
        }
        let total = self.qty + qty;
        self.entry = (self.entry * self.qty as f64 + price * qty as f64) / total as f64;
        self.qty = total;
        self.initial_qty += qty;
        out.events.push(JournalEvent::Fill { ts: now_ms, market: self.market.clone(), position_id: self.id.clone(), role: OrderRole::Entry, buy: true, qty, price, expected: None, slippage: None });
        self.exit = Some(PendingExit { qty: total, ..ex });
        out.actions.push(Action::Exit { position_id: self.id.clone(), market: self.market.clone(), qty: total, limit: ex.limit, reason: ex.reason, gap: ex.gap });
        out
    }

    /// The server's clock (each second): an exit plan's time of day.
    pub fn on_time(&mut self, now_ms: i64, s: &Settings) -> Outcome {
        let mut out = Outcome::default();
        if self.is_open() && self.exit.is_none() && !self.stop_triggered && self.exit_plan.as_ref().is_some_and(|p| p.time_up(now_ms)) {
            self.start_exit(ExitReason::TimeExit, sell_limit(self.ltp, s.entry_limit_pct, self.tick), false, now_ms, &mut out);
        }
        out
    }

    /// A tick of a position with an exit plan, past the stop's checks: the
    /// time exit, the targets the price reached (the stop cut to the rest
    /// first, then one marketable limit for their shares; breakeven after
    /// the first) and a percent or rupee trail.
    fn plan_tick(&mut self, ltp: f64, now_ms: i64, s: &Settings, out: &mut Outcome) {
        let Some(mut plan) = self.exit_plan.take() else { return };
        if self.partial.is_none() {
            plan.release();
        }
        let tick = self.tick;
        if plan.time_up(now_ms) {
            self.exit_plan = Some(plan);
            self.start_exit(ExitReason::TimeExit, sell_limit(ltp, s.entry_limit_pct, tick), false, now_ms, out);
            return;
        }
        // One target order at a time; the owner's partial sell, too, waits it out.
        let due = if self.partial.is_none() { plan.due(ltp) } else { Vec::new() };
        if !due.is_empty() {
            let first = !plan.first_hit;
            let qty = plan.fire(&due, self.qty);
            let limit = sell_limit(ltp, s.entry_limit_pct, tick);
            for &i in &due {
                let t = &plan.tranches[i];
                out.events.push(JournalEvent::Tranche { ts: now_ms, market: self.market.clone(), position_id: self.id.clone(), target: i as u32 + 1, qty: t.working, limit, at: ltp, price: t.price });
            }
            self.partial_done = true;
            if qty >= self.qty {
                self.exit_plan = Some(plan);
                self.start_exit(ExitReason::Target, limit, false, now_ms, out);
                return;
            }
            let be = ceil_tick(self.entry, tick);
            let to_be = first && plan.breakeven_after_tp1 && be > self.stop + EPS && be < ltp - EPS;
            self.partial = Some(PendingPartial { qty, limit });
            out.actions.push(Action::PartialExit { position_id: self.id.clone(), market: self.market.clone(), qty, limit });
            if to_be {
                self.move_stop(be, StopMoveWhy::Breakeven, now_ms, s, out);
            } else {
                // The stop's quantity comes down to the shares the targets do not take.
                out.actions.push(self.modify_stop_action());
            }
        }
        let to = plan.trail_tick(ltp, self.stop, tick);
        self.exit_plan = Some(plan);
        if let Some(to) = to {
            self.trailing = true;
            if to >= ltp - EPS {
                self.start_exit(ExitReason::Trail, sell_limit(ltp, s.entry_limit_pct, tick), false, now_ms, out);
            } else {
                self.move_stop(to, StopMoveWhy::Trail, now_ms, s, out);
            }
        }
    }

    /// A completed 5-min bar of a position with an exit plan: the bar count's
    /// time exit and an ATR or EMA−ATR trail.
    fn plan_bar(&mut self, bar: &Candle, now_ms: i64, s: &Settings, out: &mut Outcome) {
        let Some(mut plan) = self.exit_plan.take() else { return };
        let to = plan.on_bar(bar, self.stop, self.tick, s);
        let bars_up = plan.bars_up();
        self.exit_plan = Some(plan);
        if bars_up {
            self.start_exit(ExitReason::TimeExit, sell_limit(bar.close, s.entry_limit_pct, self.tick), false, now_ms, out);
            return;
        }
        if let Some(to) = to {
            self.trailing = true;
            if to >= bar.close - EPS {
                self.start_exit(ExitReason::Trail, sell_limit(bar.close, s.entry_limit_pct, self.tick), false, now_ms, out);
            } else {
                self.move_stop(to, StopMoveWhy::Trail, now_ms, s, out);
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::indicators::Trail5m;
    use crate::sizing::{SizeCap, StopBasis};

    /// An open MIS position: `entry`, `stop`, `qty`, tick 0.05, last at entry.
    pub fn pos(entry: f64, stop: f64, qty: u32) -> Position {
        let s = Settings::default();
        let plan = plan(entry, stop, qty);
        let (mut p, _) = Position::open("p1", "index:X_NS", &plan, qty, entry, 0, &s);
        p.initial_stop = stop;
        p.set_stop_level(stop, &s);
        p
    }

    fn plan(entry: f64, stop: f64, qty: u32) -> OrderPlan {
        OrderPlan {
            qty,
            entry_limit: entry,
            stop,
            sl_limit: floor_tick(stop * 0.995, 0.05),
            tick: 0.05,
            risk_per_share: entry - stop,
            risk_rs: (entry - stop) * qty as f64,
            risk_pct: 0.0,
            notional: entry * qty as f64,
            margin: 0.0,
            stop_basis: StopBasis::MinPct,
            cap: SizeCap::Risk,
            regime: None,
        }
    }

    fn bar(h: f64, l: f64, c: f64) -> Candle {
        Candle { open: c, high: h, low: l, close: c, ..Candle::default() }
    }

    fn actions(o: &Outcome) -> Vec<String> {
        o.actions
            .iter()
            .map(|a| match a {
                Action::PlaceEntry { qty, limit, .. } => format!("entry {qty}@{limit}"),
                Action::PlaceStop { qty, trigger, limit, .. } => format!("place-stop {qty} {trigger}/{limit}"),
                Action::ModifyStop { qty, trigger, limit, .. } => format!("modify-stop {qty} {trigger}/{limit}"),
                Action::PartialExit { qty, limit, .. } => format!("partial {qty}@{limit}"),
                Action::Exit { qty, limit, reason, gap, .. } => format!("exit {qty}@{limit} {reason:?}{}", if *gap { " gap" } else { "" }),
                Action::SwitchToMtf { sell_qty, keep_qty, stop, .. } => format!("switch {sell_qty}→{keep_qty} stop {stop}"),
            })
            .collect()
    }

    #[test]
    fn open_places_the_stop_and_keeps_the_floor_under_a_better_fill() {
        let s = Settings::default();
        // Planned 1001.00 / 990.95; filled at 1000.00: 1% below is 990.00, so the stop drops to 990.00.
        let pl = OrderPlan { entry_limit: 1001.0, stop: 990.95, ..plan(1001.0, 990.95, 100) };
        let (p, out) = Position::open("a", "index:X_NS", &pl, 100, 1000.0, 5, &s);
        assert_eq!((p.stop, p.initial_stop, p.sl_limit), (990.0, 990.0, 985.05));
        assert_eq!(actions(&out), ["place-stop 100 990/985.05"]);
        assert!(matches!(out.events[0], JournalEvent::Fill { slippage: Some(sl), .. } if sl == -1.0));
        // Filled at the limit: the plan's stop stands (ATR or day low may set it lower).
        let pl = plan(1001.0, 980.0, 100);
        let (p, _) = Position::open("a", "index:X_NS", &pl, 100, 1001.0, 5, &s);
        assert_eq!(p.stop, 980.0);
    }

    #[test]
    fn partial_math_table() {
        // (qty, frac) → shares sold at +4%
        let cases: &[(u32, f64, Option<u32>)] = &[(333, 0.5, Some(166)), (2, 0.5, Some(1)), (3, 0.5, Some(1)), (10, 0.3, Some(3)), (7, 0.1, Some(1)), (1, 0.5, None), (4, 1.0, None)];
        for &(qty, frac, want) in cases {
            let s = Settings { partial_frac: frac, ..Settings::default() };
            let mut p = pos(100.0, 99.0, qty);
            assert!(p.on_tick(103.99, 1, &s).actions.is_empty());
            let out = p.on_tick(104.0, 2, &s);
            match want {
                Some(n) => {
                    assert_eq!(actions(&out), [format!("partial {n}@103.85"), format!("modify-stop {} 100/99.5", qty - n)], "qty {qty} frac {frac}");
                    assert_eq!(p.stop_qty(), qty - n);
                }
                None => assert_eq!(actions(&out), [format!("exit {qty}@103.85 Target")], "qty {qty} frac {frac}"),
            }
            assert!(p.partial_done);
            // Once only.
            assert!(p.on_tick(105.0, 3, &s).actions.is_empty());
        }
    }

    /// TC-6: the breakeven stop fills while the rulebook's partial (a
    /// marketable limit) is still working unfilled: the partial's shares,
    /// on no stop, go out at once with the rest's reason.
    #[test]
    fn a_stop_filling_under_a_working_partial_sells_the_partial_s_shares_too() {
        let s = Settings::default();
        let mut p = pos(100.0, 99.0, 100);
        p.on_tick(104.2, 1, &s);
        assert_eq!((p.partial.map(|x| x.qty), p.stop_qty()), (Some(50), 50));
        let out = p.on_fill(OrderRole::Stop, 50, 100.0, 2);
        assert_eq!(p.qty, 50);
        assert_eq!(actions(&out), ["exit 50@98 Breakeven"]);
        assert_eq!(p.partial, None);
    }

    #[test]
    fn breakeven_frees_open_risk_and_partial_fill_realises() {
        let s = Settings::default();
        let mut p = pos(100.0, 99.0, 100);
        assert_eq!(p.open_risk(), 100.0);
        p.on_tick(104.2, 1, &s);
        assert_eq!(p.stop, 100.0);
        assert_eq!(p.open_risk(), 0.0);
        let out = p.on_fill(OrderRole::Partial, 50, 104.1, 2);
        assert!((out.realised - 205.0).abs() < 1e-9);
        assert_eq!((p.qty, p.partial), (50, None));
        assert!(matches!(out.events[0], JournalEvent::Fill { role: OrderRole::Partial, qty: 50, .. }));
        // The breakeven stop fills: closed at breakeven; 205 over 100 initial shares at 1 risk each is +2.05R.
        let out = p.on_fill(OrderRole::Stop, 50, 100.0, 3);
        assert_eq!(p.status, PositionStatus::Closed);
        assert_eq!(p.exit_reason, Some(ExitReason::Breakeven));
        assert!((p.r_multiple() - 2.05).abs() < 1e-9);
        assert!(matches!(out.events.last(), Some(JournalEvent::Closed { reason: ExitReason::Breakeven, .. })));
    }

    #[test]
    fn the_owners_target_sells_the_whole_position_once_reached() {
        let s = Settings::default();
        let mut p = pos(100.0, 99.0, 100);
        // On a tick, above the price; none clears it.
        assert!(p.set_target(Some(99.5)).is_err());
        p.set_target(Some(102.01)).unwrap();
        assert_eq!(p.target, Some(102.05));
        assert!(p.on_tick(102.0, 1, &s).actions.is_empty());
        let out = p.on_tick(102.05, 2, &s);
        assert_eq!(actions(&out), ["exit 100@101.9 Target"]);
        assert!(matches!(out.events[0], JournalEvent::Exit { reason: ExitReason::Target, .. }));
        // Before the partial's +4%: a target under it comes first; none set, the partial as before.
        let mut q = pos(100.0, 99.0, 100);
        q.set_target(Some(103.0)).unwrap();
        q.set_target(None).unwrap();
        assert!(q.on_tick(103.5, 1, &s).actions.is_empty());
        // A target already on the tick stays where it is (audit: (1.11 / 0.01).ceil() is 112).
        let mut c = pos(1.0, 0.9, 100);
        c.tick = 0.01;
        c.set_target(Some(1.11)).unwrap();
        assert_eq!(c.target, Some(1.11));
        // An older position (no target in its JSON) reads as none.
        let mut v = serde_json::to_value(&q).unwrap();
        v.as_object_mut().unwrap().remove("target");
        assert_eq!(serde_json::from_value::<Position>(v).unwrap().target, None);
    }

    #[test]
    fn breakeven_rounds_entry_up_to_a_tick() {
        let s = Settings::default();
        let mut p = pos(100.02, 99.0, 10);
        p.on_tick(104.1, 1, &s);
        assert_eq!(p.stop, 100.05);
    }

    #[test]
    fn stop_between_trigger_and_limit_waits_for_the_broker() {
        let s = Settings::default();
        let mut p = pos(100.0, 99.0, 100); // SL-limit 98.50
        let out = p.on_tick(98.8, 1, &s);
        assert!(out.actions.is_empty());
        assert!(p.stop_triggered);
        // Nothing else happens while it fills, not even at the partial target.
        assert!(p.on_tick(104.5, 2, &s).actions.is_empty());
        let out = p.on_fill(OrderRole::Stop, 100, 98.8, 3);
        assert_eq!(p.exit_reason, Some(ExitReason::Stop));
        assert!((out.realised + 120.0).abs() < 1e-9);
        assert!((p.r_multiple() + 1.2).abs() < 1e-9);
        assert!(matches!(&out.events[1], JournalEvent::Exit { reason: ExitReason::Stop, limit: None, .. }));
        assert!(matches!(out.events[0], JournalEvent::Fill { slippage: Some(sl), .. } if (sl - 0.2).abs() < 1e-9));
    }

    #[test]
    fn gap_below_the_limit_exits_aggressively_and_reprices() {
        let s = Settings::default();
        let mut p = pos(100.0, 99.0, 100); // limit 98.50
        let out = p.on_tick(97.0, 1, &s);
        // 97 × 0.98 = 95.06 → 95.05.
        assert_eq!(actions(&out), ["exit 100@95.05 StopGap gap"]);
        assert!(p.gap);
        assert!(matches!(out.events[0], JournalEvent::Exit { gap: true, reason: ExitReason::StopGap, .. }));
        // Above its limit: leave it be.
        assert!(p.on_tick(96.0, 2, &s).actions.is_empty());
        // Through it: re-priced.
        let out = p.on_tick(94.0, 3, &s);
        assert_eq!(actions(&out), ["exit 100@92.1 StopGap gap"]);
        let out = p.on_fill(OrderRole::Exit, 100, 93.9, 4);
        assert_eq!(p.exit_reason, Some(ExitReason::StopGap));
        assert!((p.mae_r() - 6.1).abs() < 1e-9);
        assert!(matches!(out.events.last(), Some(JournalEvent::Closed { reason: ExitReason::StopGap, .. })));
    }

    #[test]
    fn trail_ratchets_up_only_with_hand_computed_ema_and_atr() {
        // EMA(3) of closes, ATR(14), 1 × ATR. Every bar spans 2 (high c+1, low c−1).
        let s = Settings { trail_ema: 3, ..Settings::default() };
        let mut p = pos(100.0, 99.0, 100);
        let mut t = Trail5m::new(s.trail_ema);
        // Before the partial the trail does nothing.
        let lvl = t.update(&bar(102.0, 100.0, 101.0), 1.0);
        assert!(p.on_bar(&bar(102.0, 100.0, 101.0), Some(150.0), 1, &s).actions.is_empty());
        assert_eq!(lvl, None);
        p.on_tick(104.0, 2, &s); // partial; stop → 100
        assert_eq!(p.stop, 100.0);
        // Bars 2–14 close 101: EMA 101, every TR 2 → ATR 2 at bar 14: trail 99 < breakeven: stays.
        let mut last = None;
        for _ in 2..=14 {
            last = t.update(&bar(102.0, 100.0, 101.0), 1.0);
            assert!(p.on_bar(&bar(102.0, 100.0, 101.0), last, 3, &s).actions.is_empty());
        }
        assert_eq!(last, Some(99.0));
        // (high, low, close) → expected stop after the bar.
        let steps: &[(f64, f64, f64, f64, bool)] = &[
            // EMA ½·102 + ½·101 = 101.5; TR max(2, |103−101|, |101−101|) = 2: 99.5 → stays 100.
            (103.0, 101.0, 102.0, 100.0, false),
            // EMA 102.25, ATR 2 → 100.25.
            (104.0, 102.0, 103.0, 100.25, true),
            // EMA 103.125 → 101.125 → 101.10.
            (105.0, 103.0, 104.0, 101.10, true),
            // EMA 103.0625 → 101.0625 → 101.05 < 101.10: no move down.
            (104.0, 102.0, 103.0, 101.10, false),
            // TR max(2, |106−103|, |104−103|) = 3 → ATR (13·2 + 3)/14 = 2.0714…; EMA 104.03125 → 101.9598… → 101.95.
            (106.0, 104.0, 105.0, 101.95, true),
        ];
        for (k, &(h, l, c, want, moved)) in steps.iter().enumerate() {
            let level = t.update(&bar(h, l, c), s.trail_atr_mult);
            let out = p.on_bar(&bar(h, l, c), level, 10 + k as i64, &s);
            assert_eq!(p.stop, want, "step {k}: level {level:?}");
            assert_eq!(!out.actions.is_empty(), moved, "step {k}");
            if moved {
                assert_eq!(actions(&out), [format!("modify-stop 50 {want}/{}", floor_tick(want * 0.995, 0.05))]);
                assert!(matches!(out.events[0], JournalEvent::StopMove { why: StopMoveWhy::Trail, .. }));
            }
        }
        assert!(p.trailing);
        assert!((t.atr.value().unwrap() - 29.0 / 14.0).abs() < 1e-12);
        // The trailed stop fills: reason Trail.
        p.on_fill(OrderRole::Partial, 50, 104.0, 20);
        p.on_fill(OrderRole::Stop, 50, 101.95, 21);
        assert_eq!(p.exit_reason, Some(ExitReason::Trail));
    }

    #[test]
    fn trail_at_or_above_the_close_exits() {
        let s = Settings::default();
        let mut p = pos(100.0, 99.0, 10);
        p.on_tick(104.0, 1, &s);
        let out = p.on_bar(&bar(105.5, 104.5, 105.0), Some(105.2), 2, &s);
        assert_eq!(actions(&out), ["exit 10@104.85 Trail"]);
    }

    #[test]
    fn no_trail_for_mtf() {
        let s = Settings::default();
        let mut p = pos(100.0, 99.0, 10);
        p.on_tick(104.0, 1, &s);
        p.product = Product::Mtf;
        assert!(p.on_bar(&bar(105.0, 103.0, 104.0), Some(102.0), 2, &s).actions.is_empty());
    }

    #[test]
    fn mae_mfe_track_extremes() {
        let s = Settings::default();
        let mut p = pos(100.0, 98.0, 10);
        p.on_tick(99.0, 1, &s);
        p.on_tick(102.0, 2, &s);
        p.on_bar(&bar(103.0, 98.5, 101.0), None, 3, &s);
        assert_eq!((p.mae(), p.mfe()), (1.5, 3.0));
        assert_eq!((p.mae_r(), p.mfe_r()), (0.75, 1.5));
        assert_eq!(p.r_multiple(), 0.5);
    }

    #[test]
    fn manual_stop_moves_up_only_unless_forced() {
        let s = Settings::default();
        let mut p = pos(100.0, 99.0, 10);
        p.on_tick(101.0, 1, &s);
        assert!(p.set_stop(98.0, false, 2, &s).unwrap_err().contains("up only"));
        assert!(p.set_stop(101.0, false, 2, &s).unwrap_err().contains("the last price"));
        let out = p.set_stop(99.52, false, 2, &s).unwrap();
        assert_eq!(actions(&out), ["modify-stop 10 99.5/99"]);
        assert!(p.set_stop(98.0, true, 3, &s).is_ok());
        assert_eq!(p.stop, 98.0);
    }

    #[test]
    fn square_off_exits_at_a_marketable_limit() {
        let s = Settings::default();
        let mut p = pos(100.0, 99.0, 10);
        p.on_tick(101.0, 1, &s);
        let out = p.exit(ExitReason::SquareOff, 2, &s);
        assert_eq!(actions(&out), ["exit 10@100.85 SquareOff"]);
        // Once.
        assert!(p.exit(ExitReason::SquareOff, 3, &s).actions.is_empty());
        p.on_fill(OrderRole::Exit, 10, 100.9, 4);
        assert_eq!(p.exit_reason, Some(ExitReason::SquareOff));
    }

    #[test]
    fn carry_asks_for_a_sale_and_buy_back_trimmed_to_half_a_percent() {
        let s = Settings::default(); // 0.5% of 10L = 5,000
        // (entry, qty, day low) → actions
        let cases: &[(f64, u32, f64, &[&str])] = &[
            // 4/share × 2000 = 8,000 > 5,000: keep ⌊5000/4⌋ = 1250 of the 2000 sold.
            (100.0, 2000, 96.0, &["switch 2000→1250 stop 96"]),
            // 1/share × 2000 = 2,000: no trim.
            (100.0, 2000, 99.0, &["switch 2000→2000 stop 99"]),
            // A day low above entry carries no risk.
            (100.0, 2000, 101.0, &["switch 2000→2000 stop 101"]),
        ];
        for &(entry, qty, low, want) in cases {
            let mut p = pos(entry, 99.0, qty);
            p.on_tick(103.0, 1, &s);
            let before = p.clone();
            let out = p.carry(low, 2, &s);
            assert_eq!(actions(&out), want, "low {low}");
            // Nothing changes until the two fills come back.
            assert_eq!(p, before);
            assert!(out.events.is_empty());
        }
    }

    #[test]
    fn switched_to_mtf_is_one_trade_with_the_switch_cost_realised() {
        let s = Settings::default();
        let mut p = pos(100.0, 99.0, 2000);
        p.on_tick(103.0, 1, &s);
        // Sold 2000 at 102.90, 1250 bought back as MTF at 103.00 (the trim is 750).
        let out = p.switched_to_mtf(2000, 102.9, 1250, 103.0, 96.0, 2, &s);
        assert_eq!(actions(&out), ["modify-stop 1250 96/95.5"]);
        assert_eq!((p.product, p.carried, p.qty, p.initial_qty, p.entry, p.stop), (Product::Mtf, true, 1250, 2000, 100.0, 96.0));
        // Trim 750 × 2.90 = 2,175 less the buy back's 0.10 × 1250 = 125.
        assert!((out.realised - 2050.0).abs() < 1e-9, "{}", out.realised);
        assert!((p.realised - 2050.0).abs() < 1e-9);
        // P&L at 103: 2,050 + 3 × 1250 = 5,800, the same as selling 750 at 102.90 and holding 1250 bought at 103: 2,175 + 0 + (103 − 100) × 1250 − 125.
        assert!((p.pnl() - 5800.0).abs() < 1e-9, "{}", p.pnl());
        assert!((p.open_risk() - 5000.0).abs() < 1e-9);
        let lines: Vec<String> = out.events.iter().map(|e| e.to_line()).collect();
        assert!(lines[0].starts_with(r#"{"type":"partial""#) && lines[0].contains("Carry trim"), "{}", lines[0]);
        assert!(lines[1].starts_with(r#"{"type":"carry","ts":2,"market":"index:X_NS","positionId":"p1","qty":1250,"stop":96.0,"trimQty":750,"carriedRisk":5000.0,"sold":2000,"sellPrice":102.9,"buyPrice":103.0,"switchCost":125.0}"#), "{}", lines[1]);
        assert!(lines[2].contains(r#""why":"carry""#), "{}", lines[2]);
        // Only once.
        assert!(p.switched_to_mtf(2000, 102.9, 1250, 103.0, 96.0, 3, &s).is_empty());
        // A later exit closes it as one trade, MTF.
        p.exit(ExitReason::Manual, 4, &s);
        let out = p.on_fill(OrderRole::Exit, 1250, 104.0, 5);
        assert!(matches!(out.events.last(), Some(JournalEvent::Closed { product: Product::Mtf, pnl, .. }) if (*pnl - 7050.0).abs() < 1e-9));
    }

    #[test]
    fn switched_to_mtf_with_no_trim_costs_only_the_spread() {
        let s = Settings::default();
        let mut p = pos(100.0, 99.0, 1000);
        p.on_tick(102.0, 1, &s);
        let out = p.switched_to_mtf(1000, 101.95, 1000, 102.05, 99.5, 2, &s);
        assert!((out.realised + 100.0).abs() < 1e-9, "{}", out.realised);
        assert_eq!(p.qty, 1000);
        assert_eq!(out.events.iter().filter(|e| matches!(e, JournalEvent::Partial { .. })).count(), 0);
    }

    #[test]
    fn carry_with_no_share_left_under_the_cap_exits() {
        let s = Settings { capital: 10_000.0, ..Settings::default() }; // cap 50
        let mut p = pos(1000.0, 990.0, 5);
        p.on_tick(1010.0, 1, &s);
        // 1000 − 900 = 100/share > 50: none can stay.
        let out = p.carry(900.0, 2, &s);
        assert_eq!(actions(&out), ["exit 5@1008.95 SquareOff"]);
        assert_eq!(p.product, Product::Mis);
    }

    #[test]
    fn mtf_overnight_stop_progression() {
        let s = Settings::default();
        let mut p = pos(100.0, 99.0, 1000);
        p.on_tick(102.0, 1, &s);
        // Carry day low 99.5: 0.5 × 1000 = 500 risk, no trim.
        assert_eq!(actions(&p.carry(99.5, 2, &s)), ["switch 1000→1000 stop 99.5"]);
        p.switched_to_mtf(1000, 102.0, 1000, 102.0, 99.5, 2, &s);
        assert_eq!(p.stop, 99.5);
        // (open, previous completed day's low) → actions, stop after
        let days: &[(f64, f64, &[&str], f64)] = &[
            // Night 1: the carry day's low again.
            (103.0, 99.5, &["modify-stop 1000 99.5/99"], 99.5),
            // Day 2's low 101: up.
            (106.0, 101.0, &["modify-stop 1000 101/100.45"], 101.0),
            // Day 3's low 99: never down.
            (104.0, 99.0, &["modify-stop 1000 101/100.45"], 101.0),
            // Opens at 100.50, below the 101 stop: aggressive exit, 100.5 × 0.98 = 98.49 → 98.45.
            (100.5, 102.0, &["exit 1000@98.45 GapOpen gap"], 101.0),
        ];
        for (k, &(open, low, want, stop)) in days.iter().enumerate() {
            let out = p.on_session_open(open, low, 10 + k as i64, &s);
            assert_eq!(actions(&out), want, "day {k}");
            assert_eq!(p.stop, stop, "day {k}");
        }
        assert!(p.gap);
        p.on_fill(OrderRole::Exit, 1000, 100.4, 20);
        assert_eq!(p.exit_reason, Some(ExitReason::GapOpen));
        // An MIS position ignores mornings.
        let mut q = pos(100.0, 99.0, 10);
        assert!(q.on_session_open(101.0, 100.0, 1, &s).actions.is_empty());
    }

    #[test]
    fn a_stop_hit_at_any_level_is_a_stop_out_and_the_trail_is_not() {
        use ExitReason::*;
        for r in [Stop, Breakeven, StopGap, GapOpen] {
            assert!(r.is_stop_out(), "{r:?}");
        }
        for r in [Trail, Target, SquareOff, Manual, Kill] {
            assert!(!r.is_stop_out(), "{r:?}");
        }
    }

    #[test]
    fn position_round_trips_through_json() {
        let p = pos(100.0, 99.0, 10);
        let json = serde_json::to_string(&p).unwrap();
        assert!(json.contains(r#""product":"intraday""#));
        assert_eq!(serde_json::from_str::<Position>(&json).unwrap(), p);
    }

    // ---------------------------------------------------------------- manual orders

    /// A manual (chart ticket) position: `entry`, the owner's `stop`, `qty`.
    fn manual(entry: f64, stop: f64, qty: u32) -> Position {
        let (p, _) = Position::open_manual("m1", "index:X_NS", &plan(entry, stop, qty), qty, entry, 0, &Settings::default());
        p
    }

    #[test]
    fn a_manual_stop_is_the_owners_and_is_never_clamped() {
        let s = Settings::default();
        // A 0.3% stop: the rulebook's 1% floor would drop it to 990; the owner's stays.
        let pl = plan(1000.0, 997.0, 100);
        let (p, out) = Position::open_manual("m", "index:X_NS", &pl, 100, 1000.0, 5, &s);
        assert_eq!((p.stop, p.initial_stop, p.manual), (997.0, 997.0, true));
        assert_eq!(actions(&out), ["place-stop 100 997/992"]);
        let (q, _) = Position::open("a", "index:X_NS", &pl, 100, 1000.0, 5, &s);
        assert_eq!((q.stop, q.manual), (990.0, false));
        // A better fill keeps it too.
        let (p, _) = Position::open_manual("m", "index:X_NS", &plan(1001.0, 997.0, 100), 100, 999.0, 5, &s);
        assert_eq!(p.stop, 997.0);
    }

    #[test]
    fn a_manual_target_above_the_rulebook_partial_sells_everything_at_the_target() {
        let s = Settings::default();
        let mut p = manual(100.0, 98.0, 100);
        p.set_target(Some(106.0)).unwrap();
        // +4% and +5%: no partial, no breakeven, the stop untouched.
        for (i, px) in [103.0, 104.0, 104.5, 105.95].into_iter().enumerate() {
            assert!(p.on_tick(px, i as i64, &s).actions.is_empty(), "at {px}");
        }
        assert_eq!((p.stop, p.partial_done, p.partial), (98.0, false, None));
        // No rule trail on 5-min bars either.
        assert!(p.on_bar(&bar(105.9, 105.0, 105.5), Some(104.0), 10, &s).actions.is_empty());
        assert_eq!((p.stop, p.trailing), (98.0, false));
        // 100% of what is held at the target.
        let out = p.on_tick(106.0, 11, &s);
        assert_eq!(actions(&out), ["exit 100@105.85 Target"]);
        p.on_fill(OrderRole::Exit, 100, 105.9, 12);
        assert_eq!((p.status, p.exit_reason, p.realised), (PositionStatus::Closed, Some(ExitReason::Target), 590.0));
        // The same order placed by the rules (auto) books its partial at +4% first.
        let mut a = pos(100.0, 98.0, 100);
        a.set_target(Some(106.0)).unwrap();
        assert_eq!(actions(&a.on_tick(104.0, 1, &s)), ["partial 50@103.85", "modify-stop 50 100/99.5"]);
    }

    #[test]
    fn a_manual_position_with_no_target_never_partials_or_trails() {
        let s = Settings::default();
        let mut p = manual(100.0, 98.0, 100);
        for (i, px) in [104.0, 110.0, 120.0].into_iter().enumerate() {
            assert!(p.on_tick(px, i as i64, &s).actions.is_empty());
        }
        for k in 0..5 {
            assert!(p.on_bar(&bar(121.0, 118.0, 120.0), Some(117.0 + k as f64), 10 + k, &s).actions.is_empty());
        }
        assert_eq!((p.stop, p.partial_done, p.trailing, p.qty), (98.0, false, false, 100));
        // Down to the stop: the broker's stop fills, an exit reason of "stop".
        p.on_tick(98.0, 20, &s);
        p.on_fill(OrderRole::Stop, 100, 97.95, 21);
        assert_eq!(p.exit_reason, Some(ExitReason::Stop));
        // The owner's stop raised above the entry is still the stop.
        let mut q = manual(100.0, 98.0, 10);
        q.on_tick(103.0, 1, &s);
        q.set_stop(101.0, false, 2, &s).unwrap();
        q.on_fill(OrderRole::Stop, 10, 101.0, 3);
        assert_eq!(q.exit_reason, Some(ExitReason::Stop));
    }

    #[test]
    fn a_manual_mtf_position_keeps_the_owners_stop_overnight() {
        let s = Settings::default();
        let mut p = manual(100.0, 95.0, 10);
        p.product = Product::Mtf;
        let out = p.on_session_open(102.0, 99.0, 1, &s);
        assert_eq!((actions(&out), p.stop), (vec!["modify-stop 10 95/94.5".to_string()], 95.0));
        // Opens at its stop: out, as any stop.
        assert_eq!(actions(&p.on_session_open(95.0, 99.0, 2, &s)), ["exit 10@93.1 GapOpen gap"]);
        // The rules' MTF position moves up to the day's low.
        let mut a = pos(100.0, 95.0, 10);
        a.product = Product::Mtf;
        a.on_session_open(102.0, 99.0, 1, &s);
        assert_eq!(a.stop, 99.0);
    }

    #[test]
    fn a_manual_plan_runs_as_given_and_manual_round_trips_through_json() {
        let s = Settings::default();
        let mut p = manual(100.0, 98.0, 90);
        let ctx = PlanContext { dir: Dir::Long, entry: 100.0, stop: 98.0, qty: 90, lot: 1, tick: 0.05, now_ms: AT_1050, intraday: true, square_off: s.square_off };
        let plan = ExitPlanSpec { preset: Some(Preset::Thirds), ..Default::default() }.expanded(&s).unwrap().plan(&ctx).unwrap();
        p.attach_plan(plan, &[], AT_1050, &s);
        assert_eq!(actions(&p.on_tick(103.0, 2, &s)), ["partial 30@102.85", "modify-stop 60 100/99.5"]);
        p.on_fill(OrderRole::Partial, 30, 102.9, 3);
        // The plan's breakeven stop is called breakeven.
        p.on_tick(100.0, 4, &s);
        p.on_fill(OrderRole::Stop, 60, 100.0, 5);
        assert_eq!(p.exit_reason, Some(ExitReason::Breakeven));
        let json = serde_json::to_string(&manual(100.0, 98.0, 10)).unwrap();
        assert!(json.contains(r#""manual":true"#));
        assert!(!serde_json::to_string(&pos(100.0, 98.0, 10)).unwrap().contains("manual"));
        assert!(serde_json::from_str::<Position>(&json).unwrap().manual);
    }

    // ---------------------------------------------------------------- exit plans

    use crate::exit_plan::{ExitPlanSpec, PlanContext, Preset, TargetSpec, TimeExitSpec, TrailKind, TrailSpec};
    use crate::settings::HhMm;

    /// 10:50 IST on 2025-12-15.
    const AT_1050: i64 = 1_765_776_000_000;

    fn planned(entry: f64, stop: f64, qty: u32, spec: ExitPlanSpec) -> Position {
        let s = Settings::default();
        let mut p = pos(entry, stop, qty);
        let ctx = PlanContext { dir: Dir::Long, entry, stop, qty, lot: 1, tick: 0.05, now_ms: AT_1050, intraday: true, square_off: s.square_off };
        let plan = spec.expanded(&s).unwrap().plan(&ctx).unwrap();
        let out = p.attach_plan(plan, &[], AT_1050, &s);
        assert!(matches!(out.events[0], JournalEvent::PlanSet { .. }));
        p
    }

    fn price(px: f64, pct: f64) -> TargetSpec {
        TargetSpec { price: Some(px), pct, ..TargetSpec::default() }
    }

    /// What the stop and the working target order cover never passes what is held.
    fn covered(p: &Position) -> u32 {
        p.stop_qty() + p.partial.map_or(0, |x| x.qty)
    }

    #[test]
    fn no_plan_serializes_as_before_and_old_json_loads() {
        let p = pos(100.0, 99.0, 10);
        let json = serde_json::to_string(&p).unwrap();
        assert!(!json.contains("exitPlan"));
        let back: Position = serde_json::from_str(&json).unwrap();
        assert_eq!(back.exit_plan, None);
        let p = planned(100.0, 98.0, 90, ExitPlanSpec { preset: Some(Preset::Thirds), ..Default::default() });
        let json = serde_json::to_string(&p).unwrap();
        assert!(json.contains(r#""exitPlan":{"#));
        assert_eq!(serde_json::from_str::<Position>(&json).unwrap(), p);
    }

    #[test]
    fn the_rulebook_preset_does_what_the_rulebook_does_at_the_partial() {
        let s = Settings::default();
        for qty in [333, 2, 3, 10, 1] {
            let mut plain = pos(100.0, 99.0, qty);
            let mut rule = planned(100.0, 99.0, qty, ExitPlanSpec { preset: Some(Preset::Rulebook), ..Default::default() });
            for (i, px) in [101.0, 103.99, 104.0, 105.0].into_iter().enumerate() {
                assert_eq!(actions(&rule.on_tick(px, i as i64, &s)), actions(&plain.on_tick(px, i as i64, &s)), "qty {qty} at {px}");
                assert_eq!((rule.stop, rule.stop_qty(), rule.partial_done), (plain.stop, plain.stop_qty(), plain.partial_done));
            }
        }
    }

    #[test]
    fn thirds_sell_in_steps_with_the_stop_resized_on_every_fill() {
        let s = Settings::default();
        // Entry 100, stop 98 (R 2): targets 103 (1.5R) and 106 (3R), 30 shares each of 90.
        let mut p = planned(100.0, 98.0, 90, ExitPlanSpec { preset: Some(Preset::Thirds), ..Default::default() });
        assert!(p.on_tick(102.95, 1, &s).actions.is_empty());
        let out = p.on_tick(103.0, 2, &s);
        assert_eq!(actions(&out), ["partial 30@102.85", "modify-stop 60 100/99.5"]);
        assert!(matches!(&out.events[0], JournalEvent::Tranche { target: 1, qty: 30, .. }));
        assert!(matches!(&out.events[1], JournalEvent::StopMove { why: StopMoveWhy::Breakeven, .. }));
        assert_eq!(covered(&p), 90);
        // Nothing more while the target order works.
        assert!(p.on_tick(106.5, 3, &s).actions.is_empty());
        let out = p.on_fill(OrderRole::Partial, 30, 102.9, 4);
        assert!(matches!(out.events.last(), Some(JournalEvent::TrancheFilled { target: 1, qty: 30, left: 60, .. })));
        assert_eq!((p.qty, p.partial), (60, None));
        // Target 2 next; the stop down to the 30 left for the trail.
        let out = p.on_tick(106.5, 5, &s);
        assert_eq!(actions(&out)[..2], ["partial 30@106.35", "modify-stop 30 100/99.5"]);
        assert_eq!(covered(&p), 60);
        p.on_fill(OrderRole::Partial, 30, 106.4, 6);
        assert_eq!(p.stop_qty(), 30);
        let plan = p.exit_plan.as_ref().unwrap();
        assert!(plan.targets_done() && plan.first_hit && plan.trail_on);
        // The rest: stopped at breakeven.
        p.on_fill(OrderRole::Stop, 30, 100.0, 7);
        assert_eq!((p.status, p.exit_reason), (PositionStatus::Closed, Some(ExitReason::Breakeven)));
    }

    #[test]
    fn a_stop_fill_beside_a_working_target_sells_the_rest_and_never_more() {
        let s = Settings::default();
        let mut p = planned(100.0, 98.0, 100, ExitPlanSpec { targets: vec![price(103.0, 40.0)], ..Default::default() });
        p.on_tick(103.0, 1, &s);
        assert_eq!((p.stop_qty(), p.partial.map(|x| x.qty)), (60, Some(40)));
        // The price falls back through the stop in the same moment: the stop fills its 60.
        let out = p.on_fill(OrderRole::Stop, 60, 98.0, 2);
        assert_eq!(p.qty, 40);
        assert_eq!(actions(&out), ["exit 40@96 Stop"]);
        assert_eq!(p.partial, None);
        // A late fill of the target order and of the exit never pass what is held.
        p.on_fill(OrderRole::Partial, 40, 98.0, 3);
        assert_eq!((p.qty, p.status), (0, PositionStatus::Closed));
        let out = p.on_fill(OrderRole::Exit, 40, 96.0, 4);
        assert!(out.is_empty());
    }

    #[test]
    fn all_at_target_exits_everything_at_the_target() {
        let s = Settings::default();
        let mut p = planned(100.0, 98.0, 50, ExitPlanSpec { preset: Some(Preset::AllAtTarget), target: Some(105.0), ..Default::default() });
        assert!(p.on_tick(104.0, 1, &s).actions.is_empty(), "no rulebook partial at +4%");
        let out = p.on_tick(105.1, 2, &s);
        assert_eq!(actions(&out), ["exit 50@104.95 Target"]);
        let out = p.on_fill(OrderRole::Exit, 50, 105.0, 3);
        assert!(out.events.iter().any(|e| matches!(e, JournalEvent::TrancheFilled { target: 1, qty: 50, left: 0, .. })));
        assert_eq!(p.exit_reason, Some(ExitReason::Target));
        assert!(p.exit_plan.as_ref().unwrap().targets_done());
    }

    #[test]
    fn a_percent_trail_follows_the_high_up_only() {
        let s = Settings::default();
        let trail = TrailSpec { kind: TrailKind::Pct, value: 1.0, ema: None, activation: Some(101.0), after_first_target: false };
        let mut p = planned(100.0, 98.0, 10, ExitPlanSpec { trail: Some(trail), ..Default::default() });
        assert!(p.on_tick(100.9, 1, &s).actions.is_empty());
        // 102 × 0.99 = 100.98 → 100.95.
        assert_eq!(actions(&p.on_tick(102.0, 2, &s)), ["modify-stop 10 100.95/100.4"]);
        assert!(p.on_tick(101.5, 3, &s).actions.is_empty());
        assert_eq!(p.stop, 100.95);
        p.on_fill(OrderRole::Stop, 10, 100.95, 4);
        assert_eq!(p.exit_reason, Some(ExitReason::Trail));
    }

    #[test]
    fn time_exits_by_the_clock_and_by_bars() {
        let s = Settings::default();
        let at = |h, m| Some(TimeExitSpec { at: Some(HhMm::new(h, m)), bars: None });
        let mut p = planned(100.0, 98.0, 10, ExitPlanSpec { targets: vec![price(110.0, 100.0)], time_exit: at(14, 0), ..Default::default() });
        let two = AT_1050 + (3 * 60 + 10) * 60_000;
        assert!(p.on_time(two - 1, &s).actions.is_empty());
        assert_eq!(actions(&p.on_time(two, &s)), ["exit 10@99.9 TimeExit"]);
        p.on_fill(OrderRole::Exit, 10, 99.9, two);
        assert_eq!(p.exit_reason, Some(ExitReason::TimeExit));
        assert!(!ExitReason::TimeExit.is_stop_out());
        // Bars: three 5-min bars with no target reached.
        let mut p = planned(100.0, 98.0, 10, ExitPlanSpec { targets: vec![price(110.0, 100.0)], time_exit: Some(TimeExitSpec { at: None, bars: Some(3) }), ..Default::default() });
        let b = bar(100.5, 99.5, 100.2);
        assert!(p.on_bar(&b, None, 1, &s).actions.is_empty());
        assert!(p.on_bar(&b, None, 2, &s).actions.is_empty());
        assert_eq!(actions(&p.on_bar(&b, None, 3, &s)), ["exit 10@100.05 TimeExit"]);
    }

    #[test]
    fn later_entry_fills_resize_the_targets_and_the_stop() {
        let s = Settings::default();
        let mut p = planned(100.0, 98.0, 30, ExitPlanSpec { targets: vec![price(104.0, 50.0)], ..Default::default() });
        assert_eq!(p.exit_plan.as_ref().unwrap().tranches[0].qty, 15);
        let out = p.add_entry(30, 101.0, 5);
        assert_eq!((p.qty, p.entry), (60, 100.5));
        assert_eq!(actions(&out), ["modify-stop 60 98/97.5"]);
        assert_eq!(p.exit_plan.as_ref().unwrap().tranches[0].qty, 30);
        assert_eq!(actions(&p.on_tick(104.0, 6, &s)), ["partial 30@103.85", "modify-stop 30 98/97.5"]);
    }

    #[test]
    fn an_entry_fill_during_an_exit_joins_it() {
        let s = Settings::default();
        let mut p = pos(100.0, 98.0, 10);
        let ex = p.exit(ExitReason::SquareOff, 1, &s);
        assert_eq!(actions(&ex), ["exit 10@99.9 SquareOff"]);
        let out = p.add_entry_exiting(5, 97.0, 2);
        assert_eq!((p.qty, p.entry), (15, 99.0));
        assert_eq!(actions(&out), ["exit 15@99.9 SquareOff"]);
        // No exit working: a plain further fill.
        let mut q = pos(100.0, 98.0, 10);
        assert_eq!(actions(&q.add_entry_exiting(10, 99.0, 3)), ["modify-stop 20 98/97.5"]);
    }

    #[test]
    fn a_plan_runs_its_own_targets_before_a_single_target() {
        let s = Settings::default();
        let mut p = planned(100.0, 98.0, 10, ExitPlanSpec { targets: vec![price(103.0, 50.0)], ..Default::default() });
        // The server never sets both; were it set, the plan still decides.
        p.target = Some(102.0);
        assert!(p.on_tick(102.5, 1, &s).actions.is_empty());
        assert_eq!(actions(&p.on_tick(103.0, 2, &s)), ["partial 5@102.85", "modify-stop 5 98/97.5"]);
    }

    #[test]
    fn an_owner_sale_shrinks_the_targets() {
        let s = Settings::default();
        let mut p = planned(100.0, 98.0, 10, ExitPlanSpec { targets: vec![price(103.0, 50.0), price(105.0, 50.0)], ..Default::default() });
        // The owner sells 7 of 10 (a partial of theirs): the targets fit the 3 left.
        p.partial = Some(PendingPartial { qty: 7, limit: 101.0 });
        assert!(p.on_tick(103.5, 1, &s).actions.is_empty(), "the owner's partial works: targets wait");
        p.on_fill(OrderRole::Partial, 7, 101.0, 2);
        let plan = p.exit_plan.as_ref().unwrap();
        assert_eq!(plan.tranches.iter().map(|t| t.qty).collect::<Vec<_>>(), [3, 0]);
        assert_eq!(actions(&p.on_tick(103.5, 3, &s)), ["exit 3@103.35 Target"]);
    }
}
