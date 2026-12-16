//! Exit plans (docs/design/exit-plans.md): how a managed position comes off,
//! asked for with the order instead of the rulebook's one partial and trail.
//!
//! - **Targets** (take-profit tranches): each a price, an R multiple or a
//!   percent move from the entry, and a share of the position. R multiples
//!   and moves are resolved to prices at the entry fill (the fill's price and
//!   the stop the position opened with). Shares are whole lots of the
//!   **filled** quantity, at least one each; a position too small to split
//!   has its later targets merged into earlier ones (with a warning). What
//!   the targets leave is the remainder: it stays on the stop, and on the
//!   trail when there is one.
//! - **Targets are the server's, not resting orders.** When the price
//!   reaches a target, the stop is first cut to the shares the targets do not
//!   take, then a marketable limit sells the target's shares (the rulebook's
//!   partial, done the same way): the stop and the targets never cover more
//!   than is held, so the two can never sell more than the position (Indian
//!   brokers have no reduce-only and no OCO). One target order works at a
//!   time; targets reached together go as one order.
//! - **Breakeven** after the first target (optional): the stop to the entry, up to a tick.
//! - **Trail** of the stop, in the trade's favour only: a percent or a fixed
//!   number of rupees from the best price since it came on (each tick), or,
//!   on each completed 5-min bar, the best bar extreme ∓ k × ATR(14), or
//!   EMA(n) ∓ k × ATR(14) (the rulebook's trail, [`crate::Trail5m`]).
//!   Optional: it comes on at an activation price, or after the first target.
//! - **Time exit**: everything out at an IST time of day, or after N
//!   completed 5-min bars when no target was reached by then.
//!
//! The rules are the same for a short position, mirrored ([`Dir`]); the
//! server's managed positions are long only today (the rulebook's manual
//! orders are long-only), so it asks only for long plans.

use serde::{Deserialize, Serialize};
use tradoor_core::Candle;

use crate::indicators::Trail5m;
use crate::price::{EPS, ceil_tick, floor_tick, ist_ms_of_day, rs, whole};
use crate::settings::{HhMm, Settings};

/// The most targets a plan may have.
pub const MAX_TARGETS: usize = 6;
/// NSE's close: an MTF (or CNC) time exit is before it.
pub const SESSION_CLOSE: HhMm = HhMm(15 * 60 + 30);

/// The most 5-min bars a time exit may wait (a whole session is 75).
pub const MAX_BARS: u32 = 75;

/// Which way the trade makes money.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Dir {
    #[default]
    Long,
    Short,
}

impl Dir {
    fn sign(self) -> f64 {
        match self {
            Dir::Long => 1.0,
            Dir::Short => -1.0,
        }
    }

    /// `a` is strictly further in the trade's favour than `b`.
    pub fn beyond(self, a: f64, b: f64) -> bool {
        self.sign() * (a - b) > EPS
    }

    /// `price` has reached `level` (at or beyond it).
    pub fn reached(self, price: f64, level: f64) -> bool {
        self.sign() * (price - level) >= -EPS
    }

    /// `x` moved by `by` in the trade's favour (`by` < 0: against it).
    fn favour(self, x: f64, by: f64) -> f64 {
        x + self.sign() * by
    }

    /// A target on the tick: never nearer than asked (a long's up, a short's down).
    fn target_tick(self, x: f64, tick: f64) -> f64 {
        match self {
            Dir::Long => ceil_tick(x, tick),
            Dir::Short => floor_tick(x, tick),
        }
    }

    /// A stop on the tick: never tighter than computed (a long's down, a short's up).
    fn stop_tick(self, x: f64, tick: f64) -> f64 {
        match self {
            Dir::Long => floor_tick(x, tick),
            Dir::Short => ceil_tick(x, tick),
        }
    }

    fn word(self) -> (&'static str, &'static str) {
        match self {
            Dir::Long => ("above", "buy"),
            Dir::Short => ("below", "short sale"),
        }
    }
}

/// One target as asked: exactly one of `price`, `r` or `movePct`, and `pct`
/// of the position.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<f64>,
    /// A multiple of the initial risk (entry − stop) from the entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r: Option<f64>,
    /// A percent move from the entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub move_pct: Option<f64>,
    /// The share of the position it takes, percent.
    pub pct: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TrailKind {
    /// `value` percent from the best price since the trail came on (each tick).
    Pct,
    /// `value` rupees from the best price since the trail came on (each tick).
    Points,
    /// `value` × ATR(14) of the 5-min chart from the best bar extreme (each 5-min bar).
    Atr,
    /// EMA(`ema`) ∓ `value` × ATR(14) of the 5-min chart (each 5-min bar): the rulebook's trail.
    EmaAtr,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrailSpec {
    pub kind: TrailKind,
    /// The percent, the rupees, or the ATR multiple.
    pub value: f64,
    /// EMA length for `emaAtr` (the settings' `trailEma` when absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ema: Option<u32>,
    /// The trail comes on once the price reaches this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation: Option<f64>,
    /// The trail comes on once the first target is reached.
    #[serde(default)]
    pub after_first_target: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeExitSpec {
    /// Out at this IST time of day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<HhMm>,
    /// Out after this many completed 5-min bars, if no target was reached by then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bars: Option<u32>,
}

/// The named plans. A preset fills what the request leaves out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Preset {
    /// 100% at one target (`target`). Alone, the server runs it as the
    /// order's own `target` (`Position::target`, all of a manual position
    /// sold there), byte for byte; expanded here, it is one target at 100%,
    /// which is how it runs with a trail, breakeven or time exit beside it.
    AllAtTarget,
    /// The rulebook's exits: `partialFrac` at +`partialAtPct`%, the stop to
    /// breakeven, the rest on the 5-min `trailEma` EMA − `trailAtrMult` × ATR.
    Rulebook,
    /// ⅓ at 1.5R, ⅓ at 3R, breakeven after the first, ⅓ on the rulebook's trail.
    Thirds,
    /// As given.
    Custom,
}

impl Preset {
    pub const ALL: [Preset; 4] = [Preset::AllAtTarget, Preset::Rulebook, Preset::Thirds, Preset::Custom];

    pub fn name(self) -> &'static str {
        match self {
            Preset::AllAtTarget => "All at target",
            Preset::Rulebook => "Rulebook",
            Preset::Thirds => "Thirds",
            Preset::Custom => "Custom",
        }
    }

    pub fn about(self, s: &Settings) -> String {
        match self {
            Preset::AllAtTarget => "Everything held sold at the ticket's target; until then only the stop".into(),
            Preset::Rulebook => format!("{}% at +{}%, the stop to breakeven, the rest trails the 5-min {} EMA − {}×ATR", s.partial_frac * 100.0, s.partial_at_pct, s.trail_ema, s.trail_atr_mult),
            Preset::Thirds => format!("⅓ at 1.5R, ⅓ at 3R, the stop to breakeven after the first, ⅓ trails the 5-min {} EMA − {}×ATR", s.trail_ema, s.trail_atr_mult),
            Preset::Custom => "Your own targets, trail and time exit".into(),
        }
    }
}

/// An exit plan as `POST /api/trade/orders` takes it (`exitPlan`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExitPlanSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<Preset>,
    /// `allAtTarget`'s price.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<TargetSpec>,
    #[serde(default, rename = "breakevenAfterTp1", skip_serializing_if = "Option::is_none")]
    pub breakeven_after_tp1: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trail: Option<TrailSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_exit: Option<TimeExitSpec>,
}

/// What a plan is checked against when it is asked for.
#[derive(Clone, Copy, Debug)]
pub struct PlanContext {
    pub dir: Dir,
    /// The entry it expects (the order's limit, trigger or the last price).
    pub entry: f64,
    pub stop: f64,
    /// The planned quantity (the fill's decides in the end).
    pub qty: u32,
    pub lot: u32,
    pub tick: f64,
    pub now_ms: i64,
    /// An intraday position: everything must be out by the square-off.
    pub intraday: bool,
    pub square_off: HhMm,
}

impl ExitPlanSpec {
    /// The preset's figures under what the request did not give.
    pub fn expanded(&self, s: &Settings) -> Result<ExitPlanSpec, String> {
        let mut e = self.clone();
        let rule_trail = TrailSpec { kind: TrailKind::EmaAtr, value: s.trail_atr_mult, ema: Some(s.trail_ema), activation: None, after_first_target: true };
        match self.preset.unwrap_or(Preset::Custom) {
            Preset::AllAtTarget => {
                if e.targets.is_empty() {
                    let price = self.target.ok_or("All at target needs a target price")?;
                    e.targets = vec![TargetSpec { price: Some(price), pct: 100.0, ..TargetSpec::default() }];
                }
            }
            Preset::Rulebook => {
                if e.targets.is_empty() {
                    e.targets = vec![TargetSpec { move_pct: Some(s.partial_at_pct), pct: s.partial_frac * 100.0, ..TargetSpec::default() }];
                }
                e.breakeven_after_tp1.get_or_insert(true);
                e.trail.get_or_insert(rule_trail);
            }
            Preset::Thirds => {
                if e.targets.is_empty() {
                    e.targets = vec![TargetSpec { r: Some(1.5), pct: 100.0 / 3.0, ..TargetSpec::default() }, TargetSpec { r: Some(3.0), pct: 100.0 / 3.0, ..TargetSpec::default() }];
                }
                e.breakeven_after_tp1.get_or_insert(true);
                e.trail.get_or_insert(rule_trail);
            }
            Preset::Custom => {}
        }
        if let Some(t) = e.trail.as_mut()
            && t.kind == TrailKind::EmaAtr
        {
            t.ema.get_or_insert(s.trail_ema);
        }
        Ok(e)
    }

    /// The plan, checked (plain-English errors) and sized on the planned
    /// quantity for a preview; [`ExitPlan::resolve`] sizes it again on the
    /// fill. Call on an [`Self::expanded`] spec.
    pub fn plan(&self, ctx: &PlanContext) -> Result<ExitPlan, String> {
        let dir = ctx.dir;
        let (side, deal) = dir.word();
        let mut warnings = Vec::new();
        if !(ctx.entry.is_finite() && ctx.entry > 0.0) {
            return Err("No entry price to plan the exits from".into());
        }
        if !(ctx.stop.is_finite() && ctx.stop > 0.0) || !dir.beyond(ctx.entry, ctx.stop) {
            return Err("An exit plan needs a stop on the losing side of the entry".into());
        }
        if self.targets.len() > MAX_TARGETS {
            return Err(format!("At most {MAX_TARGETS} targets ({} asked)", self.targets.len()));
        }
        let mut total = 0.0;
        for (i, t) in self.targets.iter().enumerate() {
            let n = i + 1;
            let given = [t.price, t.r, t.move_pct].iter().filter(|v| v.is_some()).count();
            if given != 1 {
                return Err(format!("Target {n} needs one of a price, an R multiple or a percent move"));
            }
            if [t.price, t.r, t.move_pct].iter().flatten().any(|v| !(v.is_finite() && *v > 0.0)) {
                return Err(format!("Target {n}'s price, R multiple or percent move must be above 0"));
            }
            if !(t.pct.is_finite() && t.pct > 0.0 && t.pct <= 100.0 + EPS) {
                return Err(format!("Target {n}'s share must be more than 0% and at most 100%"));
            }
            total += t.pct;
        }
        if total > 100.0 + 1e-6 {
            return Err(format!("Targets add up to {}% — max 100%", fmt_pct(total)));
        }
        let mut prev: Option<f64> = None;
        for (i, t) in self.targets.iter().enumerate() {
            let p = level(t, dir, ctx.entry, ctx.stop, ctx.tick);
            if !dir.beyond(p, ctx.entry) {
                return Err(format!("Target {} ({}) must be {side} the entry ({}) for a {deal}", i + 1, rs(p), rs(ctx.entry)));
            }
            if let Some(q) = prev
                && dir.beyond(q, p)
            {
                return Err(format!("Targets must run in order away from the entry: target {} ({}) comes before target {} ({})", i + 1, rs(p), i, rs(q)));
            }
            prev = Some(p);
        }
        if let Some(t) = &self.trail {
            if !(t.value.is_finite() && t.value > 0.0) {
                return Err("The trail needs a value above 0".into());
            }
            if t.kind == TrailKind::Pct && t.value >= 100.0 {
                return Err("A percent trail must be under 100%".into());
            }
            if t.kind == TrailKind::EmaAtr && !t.ema.is_some_and(|e| (2..=200).contains(&e)) {
                return Err("The trail's EMA length must be 2 to 200".into());
            }
            if let Some(a) = t.activation
                && !(a.is_finite() && dir.beyond(a, ctx.entry))
            {
                return Err(format!("The trail's activation price ({}) must be {side} the entry ({}) for a {deal}", rs(a), rs(ctx.entry)));
            }
            if t.after_first_target && self.targets.is_empty() {
                return Err("The trail is set to start after the first target, but there is no target".into());
            }
        }
        let mut deadline = None;
        if let Some(te) = &self.time_exit {
            if te.at.is_none() && te.bars.is_none() {
                return Err("A time exit needs a time of day or a number of bars".into());
            }
            let today = ctx.now_ms - ist_ms_of_day(ctx.now_ms);
            if let Some(at) = te.at {
                if ctx.intraday && at.minutes() >= ctx.square_off.minutes() {
                    return Err(format!("The time exit ({at}) must be before the {} square-off for an intraday position", ctx.square_off));
                }
                // An MTF position sells in the session too: nothing is sold after the close.
                if !ctx.intraday && at.minutes() >= SESSION_CLOSE.minutes() {
                    return Err(format!("The time exit ({at}) must be before the {SESSION_CLOSE} close: nothing sells after it"));
                }
                let d = today + at.ms();
                if d <= ctx.now_ms {
                    return Err(format!("The time exit ({at}) has already passed"));
                }
                deadline = Some(d);
            }
            if let Some(b) = te.bars {
                if !(1..=MAX_BARS).contains(&b) {
                    return Err(format!("The time exit's bars must be 1 to {MAX_BARS} (5-minute bars)"));
                }
                let ends = ctx.now_ms + b as i64 * 300_000;
                if ctx.intraday && ends > today + ctx.square_off.ms() {
                    let m = HhMm((ist_ms_of_day(ends) / 60_000) as u32);
                    warnings.push(format!("{b} five-minute bars from now end at about {m}, after the {} square-off: the square-off closes it first", ctx.square_off));
                }
            }
        }
        if total < 100.0 - 1e-6 && self.trail.is_none() {
            let rest = fmt_pct(100.0 - total);
            warnings.push(if ctx.intraday {
                format!("{rest}% of the position has no target and no trail: it stays on the stop until the square-off")
            } else {
                format!("{rest}% of the position has no target and no trail: it stays on the stop")
            });
        }
        let mut plan = ExitPlan {
            dir,
            preset: self.preset,
            asked: self.targets.clone(),
            tranches: Vec::new(),
            breakeven_after_tp1: self.breakeven_after_tp1.unwrap_or(false),
            trail: self.trail,
            time_exit: self.time_exit,
            deadline,
            lot: ctx.lot.max(1),
            base_qty: 0,
            first_hit: false,
            trail_on: false,
            best: None,
            trail_level: None,
            bars: 0,
            ind: None,
            notes: warnings,
            warnings: Vec::new(),
        };
        plan.resolve(ctx.entry, ctx.stop, ctx.qty, ctx.tick);
        Ok(plan)
    }
}

/// A target's price, on the tick.
fn level(t: &TargetSpec, dir: Dir, entry: f64, stop: f64, tick: f64) -> f64 {
    let raw = if let Some(p) = t.price {
        p
    } else if let Some(r) = t.r {
        dir.favour(entry, r * (entry - stop).abs())
    } else {
        dir.favour(entry, entry * t.move_pct.unwrap_or(0.0) / 100.0)
    };
    dir.target_tick(raw, tick)
}

fn fmt_pct(x: f64) -> String {
    let r = (x * 100.0).round() / 100.0;
    if (r - r.round()).abs() < 1e-9 { format!("{}", r.round() as i64) } else { format!("{r}") }
}

/// One target of a working plan.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tranche {
    /// The targets asked that it is (more than one when merged).
    pub of: Vec<usize>,
    /// Its share of the position, percent (merged ones summed).
    pub pct: f64,
    pub price: f64,
    /// Shares it takes, of the filled quantity.
    pub qty: u32,
    pub filled: u32,
    /// Shares on the target order working now.
    pub working: u32,
    /// The price reached it.
    pub hit: bool,
}

impl Tranche {
    /// Shares it still has to sell (none on a working order).
    pub fn open_qty(&self) -> u32 {
        self.qty.saturating_sub(self.filled + self.working)
    }
}

/// A position's exit plan as it runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExitPlan {
    pub dir: Dir,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<Preset>,
    pub asked: Vec<TargetSpec>,
    pub tranches: Vec<Tranche>,
    pub breakeven_after_tp1: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trail: Option<TrailSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_exit: Option<TimeExitSpec>,
    /// The time exit's moment, epoch ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline: Option<i64>,
    pub lot: u32,
    /// The filled quantity the tranches are sized on.
    pub base_qty: u32,
    /// A target was reached.
    pub first_hit: bool,
    pub trail_on: bool,
    /// The best price (or bar extreme) since the trail came on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best: Option<f64>,
    /// The trail's last level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trail_level: Option<f64>,
    /// Completed 5-min bars since the entry.
    pub bars: u32,
    /// The 5-min EMA and ATR of an `atr` or `emaAtr` trail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ind: Option<Trail5m>,
    /// Warnings from when it was asked for.
    #[serde(default)]
    pub notes: Vec<String>,
    /// Warnings from sizing it on the filled quantity.
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// One tranche of [`split`]: the targets asked (0-based) it is, their percent summed, its lots.
pub type Group = (Vec<usize>, f64, u32);

/// Whole lots per target for `lots` lots: each at least one, later targets
/// merged into earlier ones when there are too few; with targets at 100% the
/// last takes the rounding. Answers (asked indices, pct, lots) per tranche and warnings.
pub fn split(lots: u32, pcts: &[f64]) -> (Vec<Group>, Vec<String>) {
    let mut groups: Vec<(Vec<usize>, f64)> = pcts.iter().enumerate().map(|(i, &p)| (vec![i], p)).collect();
    let mut warnings = Vec::new();
    if lots == 0 || groups.is_empty() {
        return (Vec::new(), warnings);
    }
    loop {
        let total: f64 = groups.iter().map(|g| g.1).sum();
        let full = total >= 100.0 - 1e-6;
        let mut n: Vec<u32> = groups.iter().map(|g| whole(lots as f64 * g.1 / 100.0 + 1e-6).max(1)).collect();
        let fits = if full {
            let others: u32 = n[..n.len() - 1].iter().sum();
            let last = lots as i64 - others as i64;
            if last >= 1 {
                *n.last_mut().unwrap() = last as u32;
                true
            } else {
                false
            }
        } else {
            n.iter().sum::<u32>() <= lots
        };
        if fits || groups.len() == 1 {
            let n_len = n.len();
            if !fits {
                n[n_len - 1] = lots;
            }
            return (groups.into_iter().zip(n).map(|((of, p), n)| (of, p, n)).collect(), warnings);
        }
        let (of, p) = groups.pop().unwrap();
        let into = groups.last_mut().unwrap();
        let names = |v: &[usize]| v.iter().map(|i| (i + 1).to_string()).collect::<Vec<_>>().join(" and ");
        warnings.push(format!("Too few shares to split: target {} merged into target {}", names(&of), into.0[0] + 1));
        into.0.extend(of);
        into.1 += p;
    }
}

impl ExitPlan {
    /// Prices from the entry fill (`entry`, the position's initial stop) and
    /// shares from the filled quantity `qty`. Called at the entry fill and on
    /// each further entry fill; once a target has sold, the shares stay as
    /// they are and are only fitted to what is held.
    pub fn resolve(&mut self, entry: f64, stop: f64, qty: u32, tick: f64) {
        if self.tranches.iter().any(|t| t.filled > 0 || t.working > 0) {
            self.base_qty = qty;
            self.fit(qty);
            return;
        }
        let lots = qty / self.lot.max(1);
        let pcts: Vec<f64> = self.asked.iter().map(|t| t.pct).collect();
        let (groups, mut warnings) = split(lots, &pcts);
        self.tranches = groups
            .into_iter()
            .map(|(of, pct, n)| Tranche { price: level(&self.asked[of[0]], self.dir, entry, stop, tick), of, pct, qty: n * self.lot.max(1), filled: 0, working: 0, hit: false })
            .collect();
        let taken: u32 = self.tranches.iter().map(|t| t.qty).sum();
        if self.trail.is_some() && taken >= qty && !self.tranches.is_empty() {
            warnings.push(format!("No shares left to trail: the targets take all {qty}"));
        }
        self.base_qty = qty;
        self.warnings = warnings;
    }

    /// The targets' unsold shares cut to `held` (a sale outside the plan, a
    /// carry's trim): the last targets give up shares first.
    pub fn fit(&mut self, held: u32) {
        let mut over = self.tranches.iter().map(|t| t.qty - t.filled).sum::<u32>().saturating_sub(held) as i64;
        for t in self.tranches.iter_mut().rev() {
            if over <= 0 {
                break;
            }
            let give = (t.open_qty() as i64).min(over);
            t.qty -= give as u32;
            over -= give;
        }
    }

    /// Shares on the working target order.
    pub fn working(&self) -> u32 {
        self.tranches.iter().map(|t| t.working).sum()
    }

    /// Shares the targets still have to sell, working or not.
    pub fn unsold(&self) -> u32 {
        self.tranches.iter().map(|t| t.qty - t.filled.min(t.qty)).sum()
    }

    /// The target order went away unfilled (a day order, a carry, a
    /// restart): its targets are reached again by the next price.
    pub fn release(&mut self) {
        for t in &mut self.tranches {
            if t.working > 0 {
                t.working = 0;
                t.hit = t.filled > 0 && t.filled >= t.qty;
            }
        }
    }

    /// Tranches `price` reaches that have shares to sell (none while a target order works).
    pub fn due(&self, price: f64) -> Vec<usize> {
        if self.working() > 0 {
            return Vec::new();
        }
        (0..self.tranches.len()).filter(|&i| !self.tranches[i].hit && self.tranches[i].open_qty() > 0 && self.dir.reached(price, self.tranches[i].price)).collect()
    }

    /// The target order could take only `to` shares (the rest are on other
    /// sell orders): the working targets give up the others, the last first,
    /// so they are not asked for again.
    pub fn trim_working(&mut self, to: u32) {
        let mut excess = self.working().saturating_sub(to);
        for t in self.tranches.iter_mut().rev() {
            let w = t.working.min(excess);
            t.working -= w;
            t.qty -= w;
            excess -= w;
            if w > 0 && t.working == 0 && t.filled < t.qty {
                // Not on the order any more, shares left: reached again later.
                t.hit = false;
            }
        }
    }

    /// Marks `idx` as reached, their shares (at most `held`) on one order: answers the shares.
    pub fn fire(&mut self, idx: &[usize], held: u32) -> u32 {
        let mut left = held;
        let mut total = 0;
        for &i in idx {
            let t = &mut self.tranches[i];
            let q = t.open_qty().min(left);
            t.working += q;
            t.hit = true;
            left -= q;
            total += q;
        }
        self.first_hit |= !idx.is_empty();
        total
    }

    /// A fill of the target order: its shares go to the working targets in
    /// order. Answers (tranche, shares) for each target filled by it.
    pub fn on_fill(&mut self, qty: u32) -> Vec<(usize, u32)> {
        let mut left = qty;
        let mut got = Vec::new();
        for (i, t) in self.tranches.iter_mut().enumerate() {
            if left == 0 {
                break;
            }
            let q = t.working.min(left);
            if q > 0 {
                t.working -= q;
                t.filled += q;
                left -= q;
                got.push((i, q));
            }
        }
        got
    }

    /// Whether every target has sold all its shares.
    pub fn targets_done(&self) -> bool {
        self.tranches.iter().all(|t| t.filled >= t.qty)
    }

    fn activate(&mut self, at: f64) {
        let Some(t) = self.trail else { return };
        if self.trail_on || (t.after_first_target && !self.first_hit) || t.activation.is_some_and(|a| !self.dir.reached(at, a)) {
            return;
        }
        self.trail_on = true;
        self.best = Some(at);
    }

    fn note_best(&mut self, x: f64) {
        if self.trail_on {
            self.best = Some(self.best.map_or(x, |b| if self.dir.beyond(x, b) { x } else { b }));
        }
    }

    /// A price (after its targets were fired): a percent or rupee trail's
    /// new level, when it is beyond the stop.
    pub fn trail_tick(&mut self, price: f64, stop: f64, tick: f64) -> Option<f64> {
        self.activate(price);
        self.note_best(price);
        let (t, best) = (self.trail?, self.best?);
        if !self.trail_on {
            return None;
        }
        let raw = match t.kind {
            TrailKind::Pct => self.dir.favour(best, -best * t.value / 100.0),
            TrailKind::Points => self.dir.favour(best, -t.value),
            TrailKind::Atr | TrailKind::EmaAtr => return None,
        };
        let to = self.dir.stop_tick(raw, tick);
        self.trail_level = Some(to);
        self.dir.beyond(to, stop).then_some(to)
    }

    /// The 5-min EMA and ATR warmed on bars before the entry (an `atr` or `emaAtr` trail).
    pub fn warm(&mut self, bars: &[Candle], s: &Settings) {
        let Some(t) = self.trail.filter(|t| matches!(t.kind, TrailKind::Atr | TrailKind::EmaAtr)) else { return };
        let mut ind = Trail5m::new(t.ema.unwrap_or(s.trail_ema).max(1));
        for b in bars {
            ind.update(b, t.value);
        }
        self.ind = Some(ind);
    }

    /// A completed 5-min bar: the bar count, and an ATR or EMA−ATR trail's
    /// new level, when it is beyond the stop.
    pub fn on_bar(&mut self, bar: &Candle, stop: f64, tick: f64, s: &Settings) -> Option<f64> {
        self.bars += 1;
        let t = self.trail?;
        if !matches!(t.kind, TrailKind::Atr | TrailKind::EmaAtr) {
            return None;
        }
        let ind = self.ind.get_or_insert_with(|| Trail5m::new(t.ema.unwrap_or(s.trail_ema).max(1)));
        ind.update(bar, t.value);
        let (ema, atr) = (ind.ema.value(), ind.atr.value());
        let extreme = match self.dir {
            Dir::Long => bar.high,
            Dir::Short => bar.low,
        };
        self.activate(bar.close);
        self.note_best(extreme);
        if !self.trail_on {
            return None;
        }
        let raw = match t.kind {
            TrailKind::Atr => self.dir.favour(self.best?, -t.value * atr?),
            _ => self.dir.favour(ema?, -t.value * atr?),
        };
        let to = self.dir.stop_tick(raw, tick);
        self.trail_level = Some(to);
        self.dir.beyond(to, stop).then_some(to)
    }

    /// The bar count has run out with no target reached.
    pub fn bars_up(&self) -> bool {
        self.time_exit.and_then(|t| t.bars).is_some_and(|n| self.bars >= n) && !self.first_hit
    }

    /// The time of day has come.
    pub fn time_up(&self, now_ms: i64) -> bool {
        self.deadline.is_some_and(|d| now_ms >= d)
    }

    /// Every warning, the request's then the sizing's.
    pub fn all_warnings(&self) -> Vec<String> {
        self.notes.iter().chain(&self.warnings).cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON_10: i64 = 1_765_776_000_000; // 2025-12-15 05:20 UTC: 10:50 IST

    fn ctx(dir: Dir, entry: f64, stop: f64, qty: u32) -> PlanContext {
        PlanContext { dir, entry, stop, qty, lot: 1, tick: 0.05, now_ms: MON_10, intraday: true, square_off: HhMm::new(15, 15) }
    }

    fn tg(price: Option<f64>, r: Option<f64>, pct: f64) -> TargetSpec {
        TargetSpec { price, r, move_pct: None, pct }
    }

    fn qtys(p: &ExitPlan) -> Vec<u32> {
        p.tranches.iter().map(|t| t.qty).collect()
    }

    #[test]
    fn the_clock_constant_is_ten_fifty_ist() {
        assert_eq!(ist_ms_of_day(MON_10), (10 * 60 + 50) * 60_000);
    }

    #[test]
    fn split_table() {
        // (lots, pcts) → lots per tranche, merges
        let third = 100.0 / 3.0;
        let cases: &[(u32, &[f64], &[u32], usize)] = &[
            (100, &[100.0], &[100], 0),
            (10, &[third, third], &[3, 3], 0),
            (9, &[third, third], &[3, 3], 0),
            (3, &[50.0, 50.0], &[1, 2], 0),
            (2, &[third, third], &[1, 1], 0),
            (1, &[third, third], &[1], 1),
            (3, &[10.0, 10.0, 10.0, 70.0], &[1, 1, 1], 1),
            (1, &[50.0], &[1], 0),
            (7, &[25.0, 25.0, 50.0], &[1, 1, 5], 0),
            (1, &[20.0, 20.0, 20.0, 40.0], &[1], 3),
        ];
        for &(lots, pcts, want, merges) in cases {
            let (g, w) = split(lots, pcts);
            assert_eq!(g.iter().map(|x| x.2).collect::<Vec<_>>(), want, "lots {lots} pcts {pcts:?}");
            assert_eq!(w.len(), merges, "lots {lots} pcts {pcts:?}: {w:?}");
            assert!(g.iter().map(|x| x.2).sum::<u32>() <= lots);
        }
        let (_, w) = split(1, &[third, third]);
        assert_eq!(w, ["Too few shares to split: target 2 merged into target 1"]);
    }

    #[test]
    fn plain_english_validation() {
        let s = Settings::default();
        let c = ctx(Dir::Long, 100.0, 98.0, 100);
        let bad = |spec: ExitPlanSpec| spec.expanded(&s).and_then(|e| e.plan(&c)).unwrap_err();
        let bad_with = |c: &PlanContext, spec: ExitPlanSpec| spec.expanded(&s).and_then(|e| e.plan(c)).unwrap_err();
        assert_eq!(bad(ExitPlanSpec { targets: vec![tg(Some(105.0), None, 60.0), tg(Some(110.0), None, 60.0)], ..Default::default() }), "Targets add up to 120% — max 100%");
        assert_eq!(bad(ExitPlanSpec { targets: vec![tg(Some(95.0), None, 50.0)], ..Default::default() }), "Target 1 (95.00) must be above the entry (100.00) for a buy");
        assert_eq!(
            bad(ExitPlanSpec { targets: vec![tg(Some(110.0), None, 50.0), tg(Some(105.0), None, 50.0)], ..Default::default() }),
            "Targets must run in order away from the entry: target 2 (105.00) comes before target 1 (110.00)"
        );
        assert_eq!(
            bad(ExitPlanSpec { targets: vec![TargetSpec { price: Some(105.0), r: Some(2.0), move_pct: None, pct: 50.0 }], ..Default::default() }),
            "Target 1 needs one of a price, an R multiple or a percent move"
        );
        assert_eq!(bad(ExitPlanSpec { targets: vec![tg(Some(105.0), None, 0.0)], ..Default::default() }), "Target 1's share must be more than 0% and at most 100%");
        assert_eq!(bad(ExitPlanSpec { preset: Some(Preset::AllAtTarget), ..Default::default() }), "All at target needs a target price");
        let trail = |kind, value| Some(TrailSpec { kind, value, ema: None, activation: None, after_first_target: false });
        assert_eq!(bad(ExitPlanSpec { trail: trail(TrailKind::Pct, 0.0), ..Default::default() }), "The trail needs a value above 0");
        assert_eq!(
            bad(ExitPlanSpec { trail: Some(TrailSpec { activation: Some(99.0), ..trail(TrailKind::Points, 1.0).unwrap() }), ..Default::default() }),
            "The trail's activation price (99.00) must be above the entry (100.00) for a buy"
        );
        let at = |h, m| Some(TimeExitSpec { at: Some(HhMm::new(h, m)), bars: None });
        assert_eq!(bad(ExitPlanSpec { time_exit: at(15, 20), ..Default::default() }), "The time exit (15:20) must be before the 15:15 square-off for an intraday position");
        assert_eq!(bad(ExitPlanSpec { time_exit: at(10, 0), ..Default::default() }), "The time exit (10:00) has already passed");
        assert_eq!(bad(ExitPlanSpec { time_exit: Some(TimeExitSpec { at: None, bars: Some(0) }), ..Default::default() }), "The time exit's bars must be 1 to 75 (5-minute bars)");
        // An MTF position may hold past the square-off.
        let mtf = PlanContext { intraday: false, ..c };
        assert!(ExitPlanSpec { time_exit: at(15, 20), ..Default::default() }.plan(&mtf).is_ok());
        // But not after the close: nothing sells then (audit: an MTF time exit at 20:00 sold after hours).
        assert_eq!(bad_with(&mtf, ExitPlanSpec { time_exit: at(15, 30), ..Default::default() }), "The time exit (15:30) must be before the 15:30 close: nothing sells after it");
        assert_eq!(bad_with(&mtf, ExitPlanSpec { time_exit: at(20, 0), ..Default::default() }), "The time exit (20:00) must be before the 15:30 close: nothing sells after it");
        assert!(ExitPlanSpec { time_exit: at(15, 29), ..Default::default() }.plan(&mtf).is_ok());
        // Warnings, not errors.
        let p = ExitPlanSpec { targets: vec![tg(Some(105.0), None, 60.0)], time_exit: Some(TimeExitSpec { at: None, bars: Some(60) }), ..Default::default() }.plan(&c).unwrap();
        assert_eq!(
            p.all_warnings(),
            [
                "60 five-minute bars from now end at about 15:50, after the 15:15 square-off: the square-off closes it first",
                "40% of the position has no target and no trail: it stays on the stop until the square-off"
            ]
        );
    }

    #[test]
    fn presets_expand_from_the_settings() {
        let s = Settings::default();
        let c = ctx(Dir::Long, 100.0, 98.0, 100);
        let rule = ExitPlanSpec { preset: Some(Preset::Rulebook), ..Default::default() }.expanded(&s).unwrap().plan(&c).unwrap();
        assert_eq!((rule.tranches[0].price, rule.tranches[0].qty, rule.breakeven_after_tp1), (104.0, 50, true));
        assert_eq!(rule.trail, Some(TrailSpec { kind: TrailKind::EmaAtr, value: 1.0, ema: Some(24), activation: None, after_first_target: true }));
        let thirds = ExitPlanSpec { preset: Some(Preset::Thirds), ..Default::default() }.expanded(&s).unwrap().plan(&c).unwrap();
        assert_eq!(thirds.tranches.iter().map(|t| (t.price, t.qty)).collect::<Vec<_>>(), [(103.0, 33), (106.0, 33)]);
        let all = ExitPlanSpec { preset: Some(Preset::AllAtTarget), target: Some(107.33), ..Default::default() }.expanded(&s).unwrap().plan(&c).unwrap();
        assert_eq!(all.tranches.iter().map(|t| (t.price, t.qty)).collect::<Vec<_>>(), [(107.35, 100)]);
        assert!(all.all_warnings().is_empty());
        // The request's own figures win over the preset's.
        let mine = ExitPlanSpec { preset: Some(Preset::Thirds), breakeven_after_tp1: Some(false), ..Default::default() }.expanded(&s).unwrap();
        assert_eq!(mine.breakeven_after_tp1, Some(false));
        // JSON as the API takes it.
        let j: ExitPlanSpec = serde_json::from_str(r#"{"targets":[{"r":2,"pct":50}],"breakevenAfterTp1":true,"trail":{"kind":"emaAtr","value":1},"timeExit":{"at":"15:00"}}"#).unwrap();
        assert_eq!(j.targets[0].r, Some(2.0));
        assert_eq!(j.time_exit.unwrap().at, Some(HhMm::new(15, 0)));
    }

    #[test]
    fn sizes_follow_the_filled_quantity() {
        let s = Settings::default();
        let spec = ExitPlanSpec { preset: Some(Preset::Thirds), ..Default::default() }.expanded(&s).unwrap();
        let mut p = spec.plan(&ctx(Dir::Long, 100.0, 98.0, 300)).unwrap();
        assert_eq!(qtys(&p), [100, 100]);
        // The entry fills 40 of 300, then 50 more: sized on what is held, R from the fill.
        p.resolve(100.5, 98.0, 40, 0.05);
        assert_eq!(qtys(&p), [13, 13]);
        assert_eq!(p.tranches[0].price, 104.25);
        p.resolve(100.5, 98.0, 90, 0.05);
        assert_eq!(qtys(&p), [30, 30]);
        // Once a target sold, later fills only fit.
        let f = p.fire(&[0], 90);
        assert_eq!(f, 30);
        assert_eq!(p.on_fill(30), [(0, 30)]);
        p.resolve(100.5, 98.0, 60, 0.05);
        assert_eq!(qtys(&p), [30, 30]);
        // Sold outside the plan: the last target gives up shares first.
        p.fit(20);
        assert_eq!(qtys(&p), [30, 20]);
        p.fit(5);
        assert_eq!(qtys(&p), [30, 5]);
        assert_eq!(p.unsold(), 5);
    }

    #[test]
    fn too_small_to_split_merges_with_a_warning() {
        let s = Settings::default();
        let spec = ExitPlanSpec { preset: Some(Preset::Thirds), ..Default::default() }.expanded(&s).unwrap();
        let p = spec.plan(&ctx(Dir::Long, 100.0, 98.0, 1)).unwrap();
        assert_eq!(qtys(&p), [1]);
        assert_eq!(p.tranches[0].of, [0, 1]);
        assert_eq!(p.warnings, ["Too few shares to split: target 2 merged into target 1", "No shares left to trail: the targets take all 1"]);
        // A lot of 25: whole lots only.
        let p = spec.plan(&PlanContext { lot: 25, ..ctx(Dir::Long, 100.0, 98.0, 100) }).unwrap();
        assert_eq!(qtys(&p), [25, 25]);
    }

    #[test]
    fn targets_fire_once_and_fills_are_allocated() {
        let spec = ExitPlanSpec { targets: vec![tg(Some(102.0), None, 30.0), tg(Some(104.0), None, 30.0)], ..Default::default() };
        let mut p = spec.plan(&ctx(Dir::Long, 100.0, 98.0, 100)).unwrap();
        assert!(p.due(101.9).is_empty());
        // A gap through both: one order for both.
        assert_eq!(p.due(104.5), [0, 1]);
        assert_eq!(p.fire(&[0, 1], 100), 60);
        assert!(p.due(105.0).is_empty(), "nothing more while it works");
        assert_eq!(p.on_fill(45), [(0, 30), (1, 15)]);
        assert_eq!(p.on_fill(15), [(1, 15)]);
        assert!(p.targets_done());
        assert!(p.due(110.0).is_empty());
        // An order gone unfilled: reached again.
        let mut p = spec.plan(&ctx(Dir::Long, 100.0, 98.0, 100)).unwrap();
        p.fire(&[0], 100);
        p.release();
        assert_eq!(p.due(102.0), [0]);
        // Never more than held.
        assert_eq!(p.fire(&[0, 1], 40), 40);
        // The order could take only 25 (the rest on other sells): the targets give the others up.
        p.trim_working(25);
        assert_eq!(p.tranches.iter().map(|t| (t.qty, t.working)).collect::<Vec<_>>(), [(25, 25), (20, 0)]);
        p.on_fill(25);
        assert!(p.due(110.0) == [1], "the first is done, not asked again");
    }

    #[test]
    fn trails_move_only_in_favour_and_activate() {
        let s = Settings::default();
        let spec = ExitPlanSpec { trail: Some(TrailSpec { kind: TrailKind::Pct, value: 2.0, ema: None, activation: Some(103.0), after_first_target: false }), ..Default::default() };
        let mut p = spec.plan(&ctx(Dir::Long, 100.0, 98.0, 100)).unwrap();
        assert_eq!(p.trail_tick(102.0, 98.0, 0.05), None, "not active below 103");
        assert_eq!(p.trail_tick(105.0, 98.0, 0.05), Some(102.9));
        assert_eq!(p.trail_tick(104.0, 102.9, 0.05), None, "a lower price never lowers it");
        assert_eq!(p.trail_tick(110.0, 102.9, 0.05), Some(107.8));
        // Points, short: mirrored.
        let spec = ExitPlanSpec { trail: Some(TrailSpec { kind: TrailKind::Points, value: 1.5, ema: None, activation: None, after_first_target: false }), ..Default::default() };
        let mut p = spec.plan(&ctx(Dir::Short, 100.0, 102.0, 100)).unwrap();
        assert_eq!(p.trail_tick(99.0, 102.0, 0.05), Some(100.5));
        assert_eq!(p.trail_tick(99.5, 100.5, 0.05), None);
        assert_eq!(p.trail_tick(97.02, 100.5, 0.05), Some(98.55), "ceil to the tick for a short");
        // ATR: best bar high − k × ATR(14), on bars, warmed first.
        let spec = ExitPlanSpec { trail: Some(TrailSpec { kind: TrailKind::Atr, value: 2.0, ema: None, activation: None, after_first_target: false }), ..Default::default() };
        let mut p = spec.plan(&ctx(Dir::Long, 100.0, 98.0, 100)).unwrap();
        let flat: Vec<Candle> = (0..20).map(|_| Candle { open: 100.0, high: 100.5, low: 99.5, close: 100.0, ..Candle::default() }).collect();
        p.warm(&flat, &s);
        let bar = Candle { open: 100.0, high: 101.5, low: 100.5, close: 101.0, ..Candle::default() };
        // ATR after one 1.5 TR (from 100 close: 1.5) on 1.0s: (13×1 + 1.5)/14 = 1.0357; 101.5 − 2.0714 = 99.43 → 99.4.
        assert_eq!(p.on_bar(&bar, 98.0, 0.05, &s), Some(99.4));
        assert_eq!(p.bars, 1);
    }

    #[test]
    fn ema_atr_matches_the_rulebook_trail() {
        let s = Settings::default();
        let spec = ExitPlanSpec { preset: Some(Preset::Rulebook), ..Default::default() }.expanded(&s).unwrap();
        let mut p = spec.plan(&ctx(Dir::Long, 100.0, 98.0, 100)).unwrap();
        let bars: Vec<Candle> = (0..40).map(|i| Candle { open: 100.0, high: 100.5 + i as f64 * 0.01, low: 99.5, close: 100.0 + i as f64 * 0.02, ..Candle::default() }).collect();
        p.warm(&bars[..30], &s);
        let mut rule = Trail5m::new(s.trail_ema);
        for b in &bars[..30] {
            rule.update(b, s.trail_atr_mult);
        }
        // Before the first target the trail is off.
        assert_eq!(p.on_bar(&bars[30], 0.0, 0.05, &s), None);
        rule.update(&bars[30], s.trail_atr_mult);
        p.fire(&[0], 100);
        let got = p.on_bar(&bars[31], 0.0, 0.05, &s);
        let want = floor_tick(rule.update(&bars[31], s.trail_atr_mult).unwrap(), 0.05);
        assert_eq!(got, Some(want));
    }

    #[test]
    fn short_targets_mirror_long_ones() {
        let s = Settings::default();
        let spec = ExitPlanSpec { preset: Some(Preset::Thirds), ..Default::default() }.expanded(&s).unwrap();
        let p = spec.plan(&ctx(Dir::Short, 100.0, 102.0, 90)).unwrap();
        assert_eq!(p.tranches.iter().map(|t| (t.price, t.qty)).collect::<Vec<_>>(), [(97.0, 30), (94.0, 30)]);
        assert!(p.due(97.05).is_empty());
        assert_eq!(p.due(96.9), [0]);
        let err = ExitPlanSpec { targets: vec![tg(Some(101.0), None, 50.0)], ..Default::default() }.plan(&ctx(Dir::Short, 100.0, 102.0, 90)).unwrap_err();
        assert_eq!(err, "Target 1 (101.00) must be below the entry (100.00) for a short sale");
        let err = ExitPlanSpec::default().plan(&ctx(Dir::Short, 100.0, 98.0, 90)).unwrap_err();
        assert_eq!(err, "An exit plan needs a stop on the losing side of the entry");
    }

    #[test]
    fn time_exits() {
        let spec = ExitPlanSpec { targets: vec![tg(Some(105.0), None, 50.0)], time_exit: Some(TimeExitSpec { at: Some(HhMm::new(14, 30)), bars: Some(3) }), ..Default::default() };
        let mut p = spec.plan(&ctx(Dir::Long, 100.0, 98.0, 100)).unwrap();
        let at = MON_10 - ist_ms_of_day(MON_10) + HhMm::new(14, 30).ms();
        assert!(!p.time_up(at - 1) && p.time_up(at));
        let bar = Candle { open: 100.0, high: 100.5, low: 99.5, close: 100.0, ..Candle::default() };
        let s = Settings::default();
        for _ in 0..3 {
            assert!(!p.bars_up());
            p.on_bar(&bar, 98.0, 0.05, &s);
        }
        assert!(p.bars_up());
        // A target reached: the bar count no longer exits.
        p.fire(&[0], 100);
        assert!(!p.bars_up());
    }
}
