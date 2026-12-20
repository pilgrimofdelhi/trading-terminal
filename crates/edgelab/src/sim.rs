//! The day-by-day simulation of one variant's book: the live engine's
//! position manager, sizing and risk book (tradoor-engine) driven by
//! historical 5-min bars, with a simulated broker in place of the paper one.
//!
//! **The broker.** The engine returns [`Action`]s; here they become working
//! orders, filled against the prices of a bar's path:
//! - a bar is walked open → low → high → close when it closed up (or flat),
//!   open → high → low → close when it closed down (a carried position's
//!   daily bar always low first: a day is too long to guess); between two of those
//!   points the price passes every level on the way, and the walk stops at
//!   each level that matters (the entry limit, the stop's trigger, the
//!   partial's level) so the engine sees the tick it would have seen;
//! - the **entry** (a buy limit at last + 0.1%, placed at the trigger bar's
//!   close) fills in the next bar of that stock if its path reaches the limit:
//!   at the open with slippage when the open is at or under the limit (never
//!   above it), else at the limit; not reached, it is cancelled and the stock
//!   may signal again at a later close;
//! - the **stop** (SL-limit) fills at its trigger less slippage (never below
//!   its limit) when the price reaches it; a price already under its limit
//!   (a gap) is the engine's to handle: it sells with an aggressive limit,
//!   filled at that price less slippage;
//! - **sells** (the partial, a trail or square-off exit) fill at the price
//!   then less slippage, never below their limit.
//!
//! **The fill rule** ([`FillRule`], the run's and the column's [`Stress`]). By
//! default (`Default`) an intraday bar's path follows its colour, as above. On
//! an ORB entry bar that closed up the low is therefore taken to have come
//! *before* the buy-stop's trigger: the new position cannot be stopped out by
//! that bar's low, only by its close (and only when the close is at or under the
//! stop); on a down entry bar the walk goes trigger → high (a target there is
//! taken) → low (then the stop). `StopFirst` walks every intraday bar open →
//! (a waiting buy-stop's trigger, when the bar reaches it) → low → high → close:
//! a stop within a bar's range is taken before any target or partial, and the
//! entry bar's low is taken to come after the entry. The open itself is still
//! the first price (a gap through the stop sells there, a gap over a target
//! sells there). Carried positions' daily bars are low first under both.
//! **Slippage** is the run's `slippagePct` times the stress's multiple, on every
//! fill that carries slippage (entries, stops, partials, exits, the carry).
//!
//! The engine's own functions decide everything else: `evaluate_bar` (through
//! the setup), `prepare_entry` (sizing and the risk book's checks), `Position`
//! (stop, partial and breakeven, trail, carry, MTF mornings) and `review`.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tradoor_core::Candle;
use tradoor_core::time::MINUTE;
use tradoor_engine::charges::OrderFill;
use tradoor_engine::entry::{EntryEval, EntryInput, EntrySignal, ItemProduct};
use tradoor_engine::position::Product;
use tradoor_engine::price::EPS;
use tradoor_engine::review::{self, ReviewInput};
use tradoor_engine::risk::{self, BlockKind, RiskBook};
use tradoor_engine::sizing::{self, OrderPlan, SizingInput};
use tradoor_engine::{Action, ExitPlanSpec, OrderRole, Outcome, PlanContext, Position, Preset, Settings, Trail5m, TrailKind, TrailSpec};

use crate::config::{ExitVariant, FillRule, Filter, Model, OrbStop, RunConfig, Stress, Variant};
use crate::data::{Day, DayBar, day_of_ms, day_str, session_open_ms};
use crate::setup::Setup;

/// A stock's session, ready to trade: its 5-min bars, RVol at each bar's
/// close (from the 30 sessions before it only), and the bars before the
/// session that warm the trail up.
#[derive(Clone, Debug)]
pub struct Case {
    /// The candidate it came from (`Prepared::candidates`).
    pub cand: usize,
    pub stock: u32,
    pub symbol: Arc<str>,
    pub sector: Option<Arc<str>>,
    pub bars: Vec<Candle>,
    pub rvol: Vec<Option<f64>>,
    /// The 5-min trail's EMA and ATR warmed on the 120 bars before the session (the live trail's warm-up).
    pub trail0: Trail5m,
    pub pdh: f64,
    pub atr: Option<f64>,
}

/// What the market said before and during a session.
#[derive(Clone, Debug, Default)]
pub struct MarketDay {
    pub day: Day,
    /// NIFTY 50's 5-min bars of the session (may be empty).
    pub nifty_bars: Vec<Candle>,
    pub nifty_prev_close: Option<f64>,
    pub nifty_open: Option<f64>,
    pub nifty_close: Option<f64>,
    /// NIFTY's `marketSma`-day average of the closes before the session.
    pub nifty_sma: Option<f64>,
    /// NIFTY's previous close above that average.
    pub nifty_above_sma: Option<bool>,
    /// The universe's share above its 50-day average at the previous close, percent.
    pub breadth: Option<f64>,
    /// For stocks held overnight: the session's daily bar and the previous one's low.
    pub held: HashMap<u32, (Option<DayBar>, Option<f64>)>,
}

impl MarketDay {
    /// NIFTY's change from the previous close at `at` (epoch ms): from its 5-min
    /// bars where kept (the last one closed by then), else its open's gap.
    pub fn nifty_change_at(&self, at: i64) -> Option<f64> {
        let prev = self.nifty_prev_close.filter(|p| *p > 0.0)?;
        let last = self.nifty_bars.iter().rev().find(|c| c.open_time + 5 * MINUTE <= at).map(|c| c.close).or(self.nifty_open)?;
        Some((last / prev - 1.0) * 100.0)
    }
}

/// What is known of the trade at its entry, for the breakdowns.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryMeta {
    pub rvol: f64,
    pub above_pdh_pct: f64,
    pub entry_no: u32,
    pub nifty_above_sma: Option<bool>,
    pub breadth: Option<f64>,
    pub rs3m: Option<f64>,
    pub sales_yoy: Option<f64>,
    pub profit_yoy: Option<f64>,
    /// The stock's place on its shortlist that day (1 = the screen's best), in the shortlist mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<u32>,
    /// ORB: the opening range's volume over its 14-session average.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub or_rvol: Option<f64>,
}

/// One closed trade, net of costs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeRecord {
    pub id: String,
    pub symbol: String,
    pub sector: Option<String>,
    /// The entry's day, `YYYY-MM-DD`.
    pub day: String,
    pub entry_ts: i64,
    pub entry_price: f64,
    pub qty: u32,
    pub initial_stop: f64,
    pub stop_basis: String,
    /// qty × (entry − initial stop), ₹.
    pub risk_rs: f64,
    pub exit_ts: i64,
    pub exit_day: String,
    /// The sells' average price.
    pub exit_price: f64,
    /// The last sale's reason: stop, breakeven, trail, stopGap, gapOpen, target, squareOff, mtfTrail (a carried position's stop above entry), endOfData.
    pub exit_reason: String,
    /// The +4% partial was booked.
    pub partial: bool,
    /// Carried to MTF at 15:15.
    pub carried: bool,
    pub hold_min: f64,
    pub gross: f64,
    pub charges: f64,
    pub interest: f64,
    /// Rupees given up to slippage on every fill (already in the prices, so in `gross`). Old runs: 0.
    #[serde(default)]
    pub slippage: f64,
    pub net: f64,
    /// Net R: net ÷ initial risk.
    pub r: f64,
    pub r_gross: f64,
    pub mae_r: f64,
    pub mfe_r: f64,
    /// Each sale: the partial, the exit (and a carry's trim).
    pub legs: Vec<Leg>,
    #[serde(flatten)]
    pub meta: EntryMeta,
}

/// One sale of a trade.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Leg {
    pub ts: i64,
    pub qty: u32,
    pub price: f64,
    /// `partial`, `exit` or `carryTrim`.
    pub kind: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EquityPoint {
    pub day: Day,
    /// Capital + net realised + open positions marked at the day's close.
    pub equity: f64,
    /// Open positions at the close (carried ones).
    pub open: u32,
    /// Trades entered that day.
    pub entries: u32,
}

/// What happened besides trades.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Counters {
    /// Days the variant was run, and days its daily filters left a stock to watch.
    pub days: u32,
    pub days_with_candidates: u32,
    pub signals: u32,
    pub entries: u32,
    /// Entry limits the next bar did not reach.
    pub unfilled: u32,
    pub blocked: BTreeMap<String, u32>,
    /// Signals over the day's trade limit.
    pub max_trades: u32,
    /// Signals dropped by an intraday filter (NIFTY down).
    pub filtered_intraday: u32,
    /// ORB: buy-stops placed at the opening range's close, and those the price never reached by the entry window's end.
    #[serde(default)]
    pub stops_placed: u32,
    #[serde(default)]
    pub untriggered: u32,
    pub carried: u32,
    /// Reviews that judged the market on NIFTY's daily close (no 5-min bars kept).
    pub review_daily_nifty: u32,
}

#[derive(Clone, Copy, Debug)]
struct StopOrder {
    trigger: f64,
    limit: f64,
    qty: u32,
}

#[derive(Clone, Copy, Debug)]
struct SellOrder {
    limit: f64,
    qty: u32,
}

#[derive(Clone, Debug, Default)]
struct Orders {
    stop: Option<StopOrder>,
    partial: Option<SellOrder>,
    exit: Option<SellOrder>,
}

struct SimPos {
    p: Position,
    stock: u32,
    sector: Option<Arc<str>>,
    trail: Trail5m,
    orders: Orders,
    fills: Vec<OrderFill>,
    sells: Vec<Leg>,
    interest: f64,
    /// Rupees given up to slippage so far.
    slip_rs: f64,
    /// The day MTF interest was last charged up to.
    interest_day: Day,
    stop_basis: String,
    meta: EntryMeta,
    risk_rs: f64,
}

struct Pending {
    stock: u32,
    plan: OrderPlan,
    meta: EntryMeta,
    sector: Option<Arc<str>>,
    /// A buy-stop at this price (ORB), working from `bar_time` to the deadline; none: a buy limit for one bar.
    trigger: Option<f64>,
    /// A limit fills only in this bar (the one after the trigger bar); a stop works from it.
    bar_time: i64,
    /// And not after the live ticket's deadline: its time to live, never past `entryEnd` + a minute (`entry_deadline`).
    deadline: i64,
}

#[derive(Clone, Copy, Debug, Default)]
struct SymDay {
    entries: u32,
    last_stopped_out: bool,
    day_low: f64,
    day_high: f64,
}

/// A variant's book over the whole run.
pub struct VariantSim {
    pub variant: Variant,
    s: Settings,
    cfg: Arc<RunConfig>,
    setup: &'static dyn Setup,
    open: Vec<SimPos>,
    pub trades: Vec<TradeRecord>,
    pub equity: Vec<EquityPoint>,
    pub counters: Counters,
    realised_net: f64,
    seq: u64,
    // The day's state.
    book: RiskBook,
    pending: Vec<Pending>,
    sym: HashMap<u32, SymDay>,
    carry: HashMap<String, bool>,
    entries_today: u32,
    day: Day,
    /// The entry model, its exits, and whether same-time signals go by the shortlist's rank (else by RVol).
    model: Model,
    exit: ExitVariant,
    by_rank: bool,
    /// ORB: today's daily ATR(14) by stock (as of the previous close), for an ATR-fraction stop.
    orb_atr: HashMap<u32, f64>,
    /// The fill rule and the slippage multiple this book runs with.
    stress: Stress,
}

impl Pending {
    /// Whether it may fill in the bar opening at `t`.
    fn live_in(&self, t: i64) -> bool {
        if self.trigger.is_some() { t >= self.bar_time && t <= self.deadline } else { self.bar_time == t }
    }
}

/// The walk of a bar: open, then the extreme on the side it did not close
/// to, then the other, then the close.
pub fn path(bar: &Candle) -> [f64; 4] {
    if bar.close >= bar.open { [bar.open, bar.low, bar.high, bar.close] } else { [bar.open, bar.high, bar.low, bar.close] }
}

/// The first of `levels` met going from `cur` to `target`, strictly between them.
pub fn next_level(cur: f64, target: f64, levels: &[f64]) -> Option<f64> {
    if target < cur - EPS {
        levels.iter().copied().filter(|l| *l < cur - EPS && *l > target + EPS).max_by(f64::total_cmp)
    } else if target > cur + EPS {
        levels.iter().copied().filter(|l| *l > cur + EPS && *l < target - EPS).min_by(f64::total_cmp)
    } else {
        None
    }
}

fn reason_name(r: tradoor_engine::ExitReason) -> String {
    serde_json::to_value(r).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_else(|| format!("{r:?}"))
}

impl VariantSim {
    pub fn new(variant: Variant, cfg: Arc<RunConfig>, setup: &'static dyn Setup) -> Self {
        let stress = cfg.stress;
        Self {
            variant,
            s: cfg.settings.clone(),
            cfg,
            setup,
            open: Vec::new(),
            trades: Vec::new(),
            equity: Vec::new(),
            counters: Counters::default(),
            realised_net: 0.0,
            seq: 0,
            book: RiskBook::new(),
            pending: Vec::new(),
            sym: HashMap::new(),
            carry: HashMap::new(),
            entries_today: 0,
            day: 0,
            model: Model::Pdh,
            exit: ExitVariant::Rulebook,
            by_rank: false,
            orb_atr: HashMap::new(),
            stress,
        }
    }

    /// The exit plan an entry runs with: none for S1 with the rulebook's own exits (the
    /// position manager's partial, breakeven and trail, as live); else the engine's exit
    /// plans: the rulebook preset, stop only, or the 5-min EMA − ATR trail from the entry.
    fn exit_spec(&self) -> Option<ExitPlanSpec> {
        let trail = |mult: f64| TrailSpec { kind: TrailKind::EmaAtr, value: mult, ema: Some(self.s.trail_ema), activation: None, after_first_target: false };
        match self.exit {
            ExitVariant::Rulebook if self.model == Model::Pdh => None,
            ExitVariant::Rulebook => Some(ExitPlanSpec { preset: Some(Preset::Rulebook), ..ExitPlanSpec::default() }),
            ExitVariant::HoldClose => Some(ExitPlanSpec { preset: Some(Preset::Custom), ..ExitPlanSpec::default() }),
            ExitVariant::TrailOnly => Some(ExitPlanSpec { preset: Some(Preset::Custom), trail: Some(trail(self.s.trail_atr_mult)), ..ExitPlanSpec::default() }),
            ExitVariant::WideTrail { atr_mult } => Some(ExitPlanSpec { preset: Some(Preset::Custom), trail: Some(trail(atr_mult)), ..ExitPlanSpec::default() }),
        }
    }

    /// ORB at the opening range's close: a buy-stop a tick over its high for each
    /// stock in play (the cases this book was given), working until the entry
    /// window ends. Sized now from the range's high and the stop; the day's limits
    /// (trades, open risk, daily loss) are checked when one triggers, so the first
    /// to break out are taken (same bar: the list's order).
    #[allow(clippy::too_many_arguments)]
    fn orb_signals(&mut self, cases: &[(&Case, EntryMeta)], at: &[Vec<Option<usize>>], slot: usize, close_at: i64, minutes: u32, require_up: bool, stop: OrbStop) {
        let n = (minutes / 5) as usize;
        if slot + 1 != n {
            return;
        }
        let s = self.s.clone();
        let tick = self.cfg.tick;
        let deadline = tradoor_engine::entry::entry_deadline(&s, close_at, i64::MAX / 4);
        for (ci, (c, meta)) in cases.iter().enumerate() {
            let range: Vec<&Candle> = (0..n).filter_map(|k| at[ci][k].map(|bi| &c.bars[bi])).collect();
            if range.len() != n || self.index_of(c.stock).is_some() || self.pending.iter().any(|p| p.stock == c.stock) {
                continue;
            }
            let (hi, lo) = range.iter().fold((f64::MIN, f64::MAX), |(h, l), b| (h.max(b.high), l.min(b.low)));
            if require_up && range[n - 1].close <= range[0].open {
                continue;
            }
            self.counters.signals += 1;
            let trigger = tradoor_engine::price::ceil_tick(hi + tick, tick);
            let stop_px = match stop {
                OrbStop::OrLow => tradoor_engine::price::floor_tick(lo - tick, tick),
                OrbStop::AtrFrac { frac } => match c.atr {
                    Some(a) => {
                        self.orb_atr.insert(c.stock, a);
                        tradoor_engine::price::floor_tick(trigger - frac * a, tick)
                    }
                    None => continue,
                },
            };
            let risk_per_share = trigger - stop_px;
            if !(stop_px > 0.0 && risk_per_share > 0.0) {
                *self.counters.blocked.entry("badStop".into()).or_default() += 1;
                continue;
            }
            // The rulebook's size: 0.5% risk, at most 50% of capital, within MIS margin.
            let used: f64 = self.open.iter().filter(|sp| sp.p.is_open()).map(|sp| sp.p.qty as f64 * sp.p.entry / self.cfg.mis_leverage).sum();
            let by_risk = (s.capital * s.risk_pct / 100.0 / risk_per_share).floor();
            let by_notional = (s.capital * s.max_notional_pct / 100.0 / trigger).floor();
            let by_margin = ((s.capital - used).max(0.0) * self.cfg.mis_leverage / trigger).floor();
            let (qty, cap) = [(by_risk, tradoor_engine::SizeCap::Risk), (by_notional, tradoor_engine::SizeCap::Notional), (by_margin, tradoor_engine::SizeCap::Margin)].into_iter().fold((f64::MAX, tradoor_engine::SizeCap::Risk), |a, b| if b.0 < a.0 { b } else { a });
            if qty < 1.0 {
                *self.counters.blocked.entry("zeroQty".into()).or_default() += 1;
                continue;
            }
            let qty = qty as u32;
            let notional = qty as f64 * trigger;
            let plan = OrderPlan {
                qty,
                entry_limit: trigger,
                stop: stop_px,
                sl_limit: tradoor_engine::sizing::sl_limit(&s, stop_px, tick),
                tick,
                risk_per_share,
                risk_rs: qty as f64 * risk_per_share,
                risk_pct: qty as f64 * risk_per_share / s.capital * 100.0,
                notional,
                margin: notional / self.cfg.mis_leverage,
                stop_basis: tradoor_engine::StopBasis::Manual,
                cap,
                regime: None,
            };
            self.counters.stops_placed += 1;
            let meta = EntryMeta { above_pdh_pct: (trigger / c.pdh - 1.0) * 100.0, entry_no: 1, ..meta.clone() };
            self.pending.push(Pending { stock: c.stock, plan, meta, sector: c.sector.clone(), trigger: Some(trigger), bar_time: close_at, deadline });
        }
    }

    /// A shortlist book: its entry model, its exits, and same-time signals by the list's rank.
    pub fn with_model(mut self, model: Model, exit: ExitVariant, by_rank: bool) -> Self {
        self.model = model;
        self.exit = exit;
        self.by_rank = by_rank;
        self
    }

    /// A column's own stress test, on top of the run's (the stricter of the two).
    pub fn with_stress(mut self, stress: Stress) -> Self {
        self.stress = self.cfg.stress.stricter(stress);
        self
    }

    /// The 15:00 review's carry: the rulebook's S1 with its own exits only.
    fn carries(&self) -> bool {
        self.cfg.carry && self.model == Model::Pdh && self.exit == ExitVariant::Rulebook
    }

    /// The stocks held overnight now.
    pub fn held_stocks(&self) -> Vec<u32> {
        self.open.iter().map(|sp| sp.stock).collect()
    }

    /// Slippage a side as a fraction: the run's, times the stress's multiple.
    fn slip(&self) -> f64 {
        self.cfg.slippage_pct / 100.0 * self.stress.slippage_mult
    }

    /// One session. `cases` are the stocks this variant watches today (its
    /// daily filters passed), each with its candidate's entry facts.
    pub fn run_day(&mut self, m: &MarketDay, cases: &[(&Case, EntryMeta)]) {
        self.day = m.day;
        self.book = RiskBook::new();
        self.pending.clear();
        self.sym.clear();
        self.carry.clear();
        self.orb_atr.clear();
        self.entries_today = 0;
        self.counters.days += 1;
        if !cases.is_empty() {
            self.counters.days_with_candidates += 1;
        }
        self.mornings(m);
        let open = session_open_ms(m.day);
        // Each case's bar index by slot.
        let slot_of = |t: i64| ((t - open) / (5 * MINUTE)) as usize;
        let mut at: Vec<Vec<Option<usize>>> = cases.iter().map(|_| vec![None; 75]).collect();
        for (ci, (c, _)) in cases.iter().enumerate() {
            for (bi, b) in c.bars.iter().enumerate() {
                if b.open_time >= open && slot_of(b.open_time) < 75 {
                    at[ci][slot_of(b.open_time)] = Some(bi);
                }
            }
        }
        let review_at = open - 9 * 60 * MINUTE - 15 * MINUTE + self.s.review_at.ms();
        let square_at = open - 9 * 60 * MINUTE - 15 * MINUTE + self.s.square_off.ms();
        let mut squared = false;
        for slot in 0..75usize {
            let t = open + slot as i64 * 5 * MINUTE;
            let close_at = t + 5 * MINUTE;
            // The bar's path: entries waiting, then the positions.
            for (ci, (c, _)) in cases.iter().enumerate() {
                let Some(bi) = at[ci][slot] else { continue };
                let bar = &c.bars[bi];
                let sd = self.sym.entry(c.stock).or_insert(SymDay { day_low: f64::INFINITY, day_high: 0.0, ..SymDay::default() });
                sd.day_low = sd.day_low.min(bar.low);
                sd.day_high = sd.day_high.max(bar.high);
                self.walk(c.stock, bar, Some((c, bi)));
            }
            // Entries not filled in their bar are cancelled; buy-stops at their deadline.
            let (mut unfilled, mut untriggered) = (0, 0);
            self.pending.retain(|p| {
                let keep = if p.trigger.is_some() { p.deadline > close_at } else { p.bar_time > t };
                if !keep {
                    if p.trigger.is_some() { untriggered += 1 } else { unfilled += 1 }
                }
                keep
            });
            self.counters.unfilled += unfilled;
            self.counters.untriggered += untriggered;
            // The bar's close: the trail.
            for (ci, (c, _)) in cases.iter().enumerate() {
                let Some(bi) = at[ci][slot] else { continue };
                self.bar_close(c.stock, &c.bars[bi], close_at);
            }
            self.lock();
            if close_at == review_at && self.carries() {
                self.review(m, close_at);
            }
            if close_at >= square_at {
                // Carried positions are left alone until the next session (their stop is on).
                self.square_off(close_at);
                squared = true;
                break;
            }
            self.signals(m, cases, &at, slot, close_at);
        }
        // Anything intraday left (the data stopped before 15:15): out at its last price.
        if !squared {
            self.square_off(square_at);
        }
        self.pending.clear();
        let entries = self.entries_today;
        self.mark_equity(m, entries);
    }

    /// Carried positions at the session's open and through its daily bar.
    fn mornings(&mut self, m: &MarketDay) {
        let held: Vec<usize> = (0..self.open.len()).filter(|&i| self.open[i].p.product == Product::Mtf).collect();
        for i in held.into_iter().rev() {
            let stock = self.open[i].stock;
            let Some((Some(bar), prev_low)) = m.held.get(&stock).copied() else { continue };
            // Interest for the nights since it was last charged.
            let nights = (m.day - self.open[i].interest_day).max(0);
            if nights > 0 {
                let sp = &mut self.open[i];
                let financed = sp.p.qty as f64 * sp.p.entry * (1.0 - 1.0 / self.cfg.mtf_leverage.max(1.0));
                let charge = financed * self.cfg.mtf_interest_pa / 100.0 / 365.0 * nights as f64;
                sp.interest += charge;
                sp.interest_day = m.day;
                self.book.add_realised(-charge);
            }
            let candle = bar.candle();
            let s = self.s.clone();
            let out = self.open[i].p.on_session_open(bar.open, prev_low.unwrap_or(0.0), candle.open_time, &s);
            self.apply(i, out);
            self.fills_at(i, bar.open, candle.open_time);
            if self.open.get(i).is_some_and(|sp| sp.stock == stock && sp.p.is_open()) {
                self.walk(stock, &candle, None);
            }
            self.close_done();
        }
    }

    fn index_of(&self, stock: u32) -> Option<usize> {
        self.open.iter().position(|sp| sp.stock == stock && sp.p.is_open())
    }

    /// The levels the walk stops at for `stock`.
    fn levels(&self, stock: u32) -> Vec<f64> {
        let mut out = Vec::new();
        if let Some(p) = self.pending.iter().find(|p| p.stock == stock) {
            out.push(p.trigger.unwrap_or(p.plan.entry_limit));
        }
        if let Some(i) = self.index_of(stock) {
            let sp = &self.open[i];
            if let Some(st) = sp.orders.stop {
                out.push(st.trigger);
            }
            if let Some(plan) = &sp.p.exit_plan {
                if sp.p.exit.is_none() {
                    out.extend(plan.tranches.iter().filter(|t| !t.hit).map(|t| t.price));
                }
            } else if !sp.p.partial_done && !sp.p.manual && sp.p.exit.is_none() {
                out.push(sp.p.entry * (1.0 + self.s.partial_at_pct / 100.0));
            }
        }
        out
    }

    /// Walks a bar of `stock` (with its case and index for an entry's warm-up).
    fn walk(&mut self, stock: u32, bar: &Candle, case: Option<(&Case, usize)>) {
        // A carried position goes through its session's daily bar in the morning, once.
        if case.is_some() && self.index_of(stock).is_some_and(|i| self.open[i].p.product == Product::Mtf) {
            return;
        }
        if self.index_of(stock).is_none() && !self.pending.iter().any(|p| p.stock == stock && p.live_in(bar.open_time)) {
            return;
        }
        // A carried position's day is one daily bar: whether its high or its low came first is
        // anyone's guess, so the low goes first (the stop before the partial), whichever way it closed.
        let pts: Vec<f64> = if case.is_none() {
            vec![bar.open, bar.low, bar.high, bar.close]
        } else if self.stress.fill == FillRule::StopFirst {
            // Stop first: a buy-stop the bar reaches triggers on the way up from the open, then
            // the low (the stop, before anything better), then the high and the close.
            let trigger = self.pending.iter().find(|p| p.stock == stock && p.live_in(bar.open_time)).and_then(|p| p.trigger).filter(|t| *t > bar.open + EPS && *t <= bar.high + EPS);
            [bar.open].into_iter().chain(trigger).chain([bar.low, bar.high, bar.close]).collect()
        } else {
            path(bar).to_vec()
        };
        let mut cur = pts[0];
        self.on_price(stock, cur, bar.open_time, true, case);
        for (k, &target) in pts[1..].iter().enumerate() {
            let ts = bar.open_time + (k as i64 + 1) * MINUTE;
            for _ in 0..32 {
                match next_level(cur, target, &self.levels(stock)) {
                    Some(l) => {
                        cur = l;
                        self.on_price(stock, l, ts, false, case);
                    }
                    None => break,
                }
            }
            cur = target;
            self.on_price(stock, target, ts, false, case);
        }
    }

    fn on_price(&mut self, stock: u32, px: f64, ts: i64, first: bool, case: Option<(&Case, usize)>) {
        if let Some(k) = self.pending.iter().position(|p| p.stock == stock && p.trigger.is_none() && px <= p.plan.entry_limit + EPS && ts <= p.deadline) {
            let pend = self.pending.remove(k);
            let price = if first { (px * (1.0 + self.slip())).min(pend.plan.entry_limit) } else { px.min(pend.plan.entry_limit) };
            self.enter(pend, price, (price - px).max(0.0), ts, case);
        } else if let Some(k) = self.pending.iter().position(|p| p.stock == stock && p.trigger.is_some_and(|tr| px >= tr - EPS) && ts <= p.deadline && case.is_some_and(|(c, bi)| c.bars[bi].open_time >= p.bar_time)) {
            // A buy-stop: a market order once touched, at the price then (the open, on a gap above it) plus slippage.
            let pend = self.pending.remove(k);
            let at = px.max(pend.trigger.unwrap_or(px));
            let price = at * (1.0 + self.slip());
            if let Some(pend) = self.stop_entry_allowed(pend, price) {
                self.enter(pend, price, price - at, ts, case);
            }
        }
        let Some(i) = self.index_of(stock) else { return };
        let s = self.s.clone();
        let out = self.open[i].p.on_tick(px, ts, &s);
        self.apply(i, out);
        self.fills_at(i, px, ts);
        self.close_done();
    }

    /// A triggered buy-stop: the day's limits checked now, with the stop worked
    /// out from the fill (an ATR fraction under it, or the range's low). None: blocked.
    fn stop_entry_allowed(&mut self, mut pend: Pending, price: f64) -> Option<Pending> {
        let s = self.s.clone();
        if let Model::Orb { stop: OrbStop::AtrFrac { frac }, .. } = self.model
            && let Some(atr) = self.orb_atr.get(&pend.stock).copied()
        {
            pend.plan.stop = tradoor_engine::price::floor_tick(price - frac * atr, pend.plan.tick);
            pend.plan.sl_limit = tradoor_engine::sizing::sl_limit(&s, pend.plan.stop, pend.plan.tick);
        }
        pend.plan.risk_per_share = price - pend.plan.stop;
        pend.plan.risk_rs = pend.plan.qty as f64 * pend.plan.risk_per_share;
        let blocked = if pend.plan.risk_per_share <= 0.0 {
            Some("badStop")
        } else if self.entries_today + self.pending.iter().filter(|p| p.trigger.is_none()).count() as u32 >= self.cfg.max_trades_per_day {
            self.counters.max_trades += 1;
            return None;
        } else {
            let ps: Vec<Position> = self.open.iter().map(|sp| sp.p.clone()).collect();
            match self.book.check_entry(&s, &ps, pend.plan.risk_rs) {
                Ok(()) => None,
                Err(b) => {
                    let key = serde_json::to_value(b.kind).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
                    *self.counters.blocked.entry(key).or_default() += 1;
                    return None;
                }
            }
        };
        if let Some(k) = blocked {
            *self.counters.blocked.entry(k.into()).or_default() += 1;
            return None;
        }
        Some(pend)
    }

    /// Opens a position at `price`, `slip` a share of it slippage.
    fn enter(&mut self, pend: Pending, price: f64, slip: f64, ts: i64, case: Option<(&Case, usize)>) {
        self.seq += 1;
        let Some((c, bi)) = case else { return };
        let id = format!("{}-{}", self.variant.id, self.seq);
        let s = self.s.clone();
        let mut trail = c.trail0.clone();
        for b in &c.bars[..bi] {
            trail.update(b, s.trail_atr_mult);
        }
        // The model's own stop (ORB) is kept as it is; S1's is never closer than the rulebook's 1%.
        let (mut p, mut out) = if self.model == Model::Pdh { Position::open(id, c.symbol.to_string(), &pend.plan, pend.plan.qty, price, ts, &s) } else { Position::open_manual(id, c.symbol.to_string(), &pend.plan, pend.plan.qty, price, ts, &s) };
        if let Some(spec) = self.exit_spec() {
            let ctx = PlanContext { dir: tradoor_engine::Dir::Long, entry: price, stop: p.initial_stop, qty: p.qty, lot: 1, tick: pend.plan.tick, now_ms: ts, intraday: true, square_off: s.square_off };
            if let Ok(plan) = spec.expanded(&s).and_then(|e| e.plan(&ctx)) {
                let more = p.attach_plan(plan, &[], ts, &s);
                out.actions.extend(more.actions);
                if let Some(pl) = p.exit_plan.as_mut() {
                    pl.ind = Some(trail.clone());
                }
            }
        }
        let risk_rs = (p.entry - p.initial_stop) * p.qty as f64;
        let slip_rs = slip * p.qty as f64;
        let stop_basis = match self.model {
            Model::Orb { stop: OrbStop::OrLow, .. } => "orLow".to_string(),
            Model::Orb { stop: OrbStop::AtrFrac { .. }, .. } => "atrFrac".to_string(),
            _ => serde_json::to_value(pend.plan.stop_basis).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default(),
        };
        self.open.push(SimPos {
            stock: pend.stock,
            sector: pend.sector,
            trail,
            orders: Orders::default(),
            fills: vec![OrderFill { buy: true, qty: p.qty as f64, price, day: day_str(day_of_ms(ts)) }],
            sells: Vec::new(),
            interest: 0.0,
            slip_rs,
            interest_day: day_of_ms(ts),
            stop_basis,
            meta: pend.meta,
            risk_rs,
            p,
        });
        let sd = self.sym.entry(pend.stock).or_default();
        sd.entries += 1;
        self.entries_today += 1;
        self.counters.entries += 1;
        let i = self.open.len() - 1;
        self.apply(i, out);
    }

    /// The engine's actions become orders.
    fn apply(&mut self, i: usize, out: Outcome) {
        self.book.add_realised(out.realised);
        let sp = &mut self.open[i];
        for a in out.actions {
            match a {
                Action::PlaceStop { qty, trigger, limit, .. } | Action::ModifyStop { qty, trigger, limit, .. } => sp.orders.stop = Some(StopOrder { trigger, limit, qty }),
                Action::PartialExit { qty, limit, .. } => sp.orders.partial = Some(SellOrder { limit, qty }),
                Action::Exit { qty, limit, .. } => {
                    sp.orders.stop = None;
                    sp.orders.partial = None;
                    sp.orders.exit = Some(SellOrder { limit, qty });
                }
                Action::SwitchToMtf { .. } | Action::PlaceEntry { .. } => {}
            }
        }
    }

    /// Fills the working orders a price reaches.
    fn fills_at(&mut self, i: usize, px: f64, ts: i64) {
        let slip = self.slip();
        for _ in 0..8 {
            let Some(sp) = self.open.get_mut(i) else { return };
            if !sp.p.is_open() {
                return;
            }
            // (role, qty, the fill, the price it would have been without slippage)
            let fill = if let Some(ex) = sp.orders.exit {
                (px >= ex.limit - EPS).then(|| {
                    sp.orders.exit = None;
                    (OrderRole::Exit, ex.qty, (px * (1.0 - slip)).max(ex.limit), px)
                })
            } else if let Some(st) = sp.orders.stop.filter(|st| px <= st.trigger + EPS && px >= st.limit - EPS) {
                sp.orders.stop = None;
                let at = px.min(st.trigger);
                Some((OrderRole::Stop, st.qty, (at * (1.0 - slip)).max(st.limit), at))
            } else if let Some(pt) = sp.orders.partial.filter(|pt| px >= pt.limit - EPS) {
                sp.orders.partial = None;
                Some((OrderRole::Partial, pt.qty, (px * (1.0 - slip)).max(pt.limit), px))
            } else {
                None
            };
            let Some((role, qty, price, ideal)) = fill else { return };
            let qty = qty.min(sp.p.qty);
            sp.slip_rs += (ideal - price).max(0.0) * qty as f64;
            sp.fills.push(OrderFill { buy: false, qty: qty as f64, price, day: day_str(day_of_ms(ts)) });
            sp.sells.push(Leg { ts, qty, price, kind: if role == OrderRole::Partial { "partial".into() } else { "exit".into() } });
            let out = sp.p.on_fill(role, qty, price, ts);
            self.apply(i, out);
        }
    }

    /// A completed 5-min bar of `stock`: the trail.
    fn bar_close(&mut self, stock: u32, bar: &Candle, close_at: i64) {
        let Some(i) = self.index_of(stock) else { return };
        if self.open[i].p.product != Product::Mis {
            return;
        }
        let s = self.s.clone();
        let sp = &mut self.open[i];
        let level = sp.trail.update(bar, s.trail_atr_mult);
        let out = sp.p.on_bar(bar, level, close_at, &s);
        self.apply(i, out);
        self.fills_at(i, bar.close, close_at);
        self.close_done();
    }

    /// The daily loss lock, sticky for the day as the live book's is.
    fn lock(&mut self) {
        let ps: Vec<Position> = self.open.iter().map(|sp| sp.p.clone()).collect();
        self.book.update_lock(&self.s, &ps);
    }

    fn review(&mut self, m: &MarketDay, now: i64) {
        let mtf_value: f64 = self.open.iter().filter(|sp| sp.p.product == Product::Mtf).map(|sp| sp.p.qty as f64 * sp.p.ltp).sum();
        let nifty_last = match m.nifty_bars.iter().rev().find(|c| c.open_time + 5 * MINUTE <= now) {
            Some(c) => Some(c.close),
            None => {
                self.counters.review_daily_nifty += 1;
                m.nifty_close
            }
        };
        let today = day_str(m.day);
        for sp in self.open.iter().filter(|sp| sp.p.is_open() && sp.p.product == Product::Mis && sp.p.exit_plan.is_none() && !sp.p.manual) {
            let sd = self.sym.get(&sp.stock).copied().unwrap_or_default();
            let input = ReviewInput {
                product: ItemProduct::Auto,
                mtf_eligible: self.cfg.assume_mtf_eligible,
                last: sp.p.ltp,
                day_high: sd.day_high.max(sp.p.ltp),
                day_low: if sd.day_low.is_finite() { sd.day_low } else { sp.p.ltp },
                today: &today,
                next_trading_days: &[],
                event_dates: &[],
                nifty_last,
                nifty_sma: m.nifty_sma,
                nifty_prev_close: m.nifty_prev_close,
                margin_ok: true,
                mtf_value_others: mtf_value,
            };
            let d = review::review(&sp.p, &input, &self.s);
            self.carry.insert(sp.p.id.clone(), d.carry);
        }
    }

    /// 15:15: carry what the review said to, square off the rest.
    fn square_off(&mut self, now: i64) {
        let s = self.s.clone();
        let slip = self.slip();
        let idx: Vec<usize> = (0..self.open.len()).filter(|&i| self.open[i].p.is_open() && self.open[i].p.product == Product::Mis).collect();
        for i in idx {
            let carry = self.cfg.carry && self.carry.get(&self.open[i].p.id).copied().unwrap_or(false);
            let px = self.open[i].p.ltp;
            if carry {
                let low = self.sym.get(&self.open[i].stock).map(|d| d.day_low).filter(|l| l.is_finite()).unwrap_or(px);
                let out = self.open[i].p.carry(low, now, &s);
                let switch = out.actions.iter().find_map(|a| match a {
                    Action::SwitchToMtf { sell_qty, keep_qty, stop, .. } => Some((*sell_qty, *keep_qty, *stop)),
                    _ => None,
                });
                if let Some((sold, kept, stop)) = switch {
                    let (sell, buy) = (px * (1.0 - slip), px * (1.0 + slip));
                    let day = day_str(day_of_ms(now));
                    let sp = &mut self.open[i];
                    sp.slip_rs += (px - sell) * sold as f64 + (buy - px) * kept as f64;
                    sp.fills.push(OrderFill { buy: false, qty: sold as f64, price: sell, day: day.clone() });
                    sp.fills.push(OrderFill { buy: true, qty: kept as f64, price: buy, day });
                    if sold > kept {
                        sp.sells.push(Leg { ts: now, qty: sold - kept, price: sell, kind: "carryTrim".into() });
                    }
                    sp.orders = Orders::default();
                    sp.interest_day = day_of_ms(now);
                    let out = sp.p.switched_to_mtf(sold, sell, kept, buy, stop, now, &s);
                    self.counters.carried += 1;
                    self.apply(i, out);
                    continue;
                }
                self.apply(i, out);
            } else {
                let out = self.open[i].p.exit(tradoor_engine::ExitReason::SquareOff, now, &s);
                self.apply(i, out);
            }
            self.fills_at(i, px, now);
            if self.open[i].p.is_open() {
                // A limit not reached at the last price (it always is): sell at it.
                let out = self.open[i].p.exit(tradoor_engine::ExitReason::SquareOff, now, &s);
                self.apply(i, out);
                let limit = self.open[i].orders.exit.map_or(px, |e| e.limit);
                self.fills_at(i, limit.max(px), now);
            }
        }
        self.close_done();
    }

    fn signals(&mut self, m: &MarketDay, cases: &[(&Case, EntryMeta)], at: &[Vec<Option<usize>>], slot: usize, close_at: i64) {
        let s = self.s.clone();
        if let Model::Orb { minutes, require_up, stop, .. } = self.model {
            self.orb_signals(cases, at, slot, close_at, minutes, require_up, stop);
            return;
        }
        let mut sigs: Vec<(EntrySignal, usize)> = Vec::new();
        for (ci, (c, _)) in cases.iter().enumerate() {
            let Some(bi) = at[ci][slot] else { continue };
            if self.index_of(c.stock).is_some() || self.pending.iter().any(|p| p.stock == c.stock) {
                continue;
            }
            let sd = self.sym.get(&c.stock).copied().unwrap_or_default();
            let bar = &c.bars[bi];
            let input = EntryInput {
                market: &c.symbol,
                pdh: c.pdh,
                last: bar.close,
                day_low: sd.day_low,
                atr_daily: c.atr,
                rvol: c.rvol[bi],
                entries_today: sd.entries,
                last_stopped_out: sd.last_stopped_out,
                tick: self.cfg.tick,
            };
            if let EntryEval::Signal(sig) = self.setup.on_bar(&s, &input, bar) {
                sigs.push((sig, ci));
            }
        }
        if sigs.is_empty() {
            return;
        }
        // Conflicts: the same close time, so the list's better rank first (shortlists), else the higher RVol.
        let rank = |ci: usize| cases[ci].1.rank.unwrap_or(u32::MAX);
        if self.by_rank {
            sigs.sort_by(|a, b| rank(a.1).cmp(&rank(b.1)).then_with(|| b.0.rvol.total_cmp(&a.0.rvol)).then_with(|| a.0.market.cmp(&b.0.market)));
        } else {
            sigs.sort_by(|a, b| b.0.rvol.total_cmp(&a.0.rvol).then_with(|| a.0.market.cmp(&b.0.market)));
        }
        let max_drop = self.variant.filters.iter().find_map(|f| match f {
            Filter::NiftyNotDown { max_drop_pct } => Some(*max_drop_pct),
            _ => None,
        });
        for (sig, ci) in sigs {
            self.counters.signals += 1;
            if let Some(max) = max_drop
                && m.nifty_change_at(close_at).is_none_or(|ch| ch < -max)
            {
                self.counters.filtered_intraday += 1;
                continue;
            }
            if self.entries_today + self.pending.len() as u32 >= self.cfg.max_trades_per_day {
                self.counters.max_trades += 1;
                continue;
            }
            let (c, meta) = &cases[ci];
            let ps: Vec<Position> = self.open.iter().map(|sp| sp.p.clone()).collect();
            let used: f64 = self.open.iter().filter(|sp| sp.p.is_open()).map(|sp| sp.p.qty as f64 * sp.p.entry / if sp.p.product == Product::Mtf { self.cfg.mtf_leverage } else { self.cfg.mis_leverage }).sum::<f64>()
                + self.pending.iter().map(|p| p.plan.margin).sum::<f64>();
            let input = SizingInput::from_signal(&sig, self.cfg.tick, (s.capital - used).max(0.0), self.cfg.mis_leverage);
            let (plan, _) = sizing::prepare_entry(&s, &sig, &input, &mut self.book, &ps, close_at);
            let plan = plan.and_then(|plan| {
                // Entries placed and not yet filled count toward open risk here (live they
                // cannot overlap for long; a backtest's bar makes them overlap for five minutes).
                // The same for the daily loss limit's worst case: realised loss plus every stop, the waiting entries' too.
                let pending: f64 = self.pending.iter().map(|p| p.plan.risk_rs).sum();
                if risk::open_risk(&ps) + pending + plan.risk_rs > s.capital * s.open_risk_pct / 100.0 + 1e-6 {
                    Err(tradoor_engine::Blocked::new(BlockKind::OpenRisk, "open risk with the entries waiting"))
                } else if self.book.daily_worst(&ps) + pending + plan.risk_rs > s.capital * s.daily_loss_pct / 100.0 + 1e-6 {
                    Err(tradoor_engine::Blocked::new(BlockKind::DailyLoss, "daily loss worst case with the entries waiting"))
                } else {
                    Ok(plan)
                }
            });
            match plan {
                Ok(plan) => {
                    let meta = EntryMeta { rvol: sig.rvol, above_pdh_pct: (plan.entry_limit / sig.pdh - 1.0) * 100.0, entry_no: sig.entry_no, ..meta.clone() };
                    let deadline = tradoor_engine::entry::entry_deadline(&s, close_at, s.ticket_ttl_sec as i64 * 1000);
                    self.pending.push(Pending { stock: c.stock, plan, meta, sector: c.sector.clone(), trigger: None, bar_time: close_at, deadline });
                }
                Err(b) => {
                    let key = serde_json::to_value(b.kind).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
                    *self.counters.blocked.entry(key).or_default() += 1;
                }
            }
        }
    }

    /// Records and drops closed positions.
    fn close_done(&mut self) {
        let mut i = 0;
        while i < self.open.len() {
            if self.open[i].p.is_open() {
                i += 1;
                continue;
            }
            let sp = self.open.remove(i);
            let mut reason = sp.p.exit_reason.map(reason_name).unwrap_or_else(|| "endOfData".into());
            // A carried position's stop above its entry is the MTF trail (the previous day's low), not breakeven.
            if sp.p.carried && reason == "breakeven" && sp.p.stop > sp.p.entry * 1.001 {
                reason = "mtfTrail".into();
            }
            if let Some(sd) = self.sym.get_mut(&sp.stock) {
                sd.last_stopped_out = sp.p.exit_reason.is_some_and(|r| r.is_stop_out());
            }
            let t = self.record(sp, reason);
            self.realised_net += t.net;
            self.trades.push(t);
        }
    }

    fn record(&self, sp: SimPos, reason: String) -> TradeRecord {
        let delivery = sp.p.carried || sp.p.product == Product::Mtf;
        let charges = self.cfg.charges.estimate(&sp.fills, delivery).total;
        let gross = sp.p.realised;
        let net = gross - charges - sp.interest;
        let sold: u32 = sp.sells.iter().map(|l| l.qty).sum();
        let exit_price = if sold > 0 { sp.sells.iter().map(|l| l.qty as f64 * l.price).sum::<f64>() / sold as f64 } else { sp.p.ltp };
        let exit_ts = sp.p.closed.unwrap_or(sp.p.opened);
        let r = |x: f64| if sp.risk_rs > 0.0 { x / sp.risk_rs } else { 0.0 };
        TradeRecord {
            id: sp.p.id.clone(),
            symbol: sp.p.market.clone(),
            sector: sp.sector.as_deref().map(str::to_string),
            day: day_str(day_of_ms(sp.p.opened)),
            entry_ts: sp.p.opened,
            entry_price: sp.p.entry,
            qty: sp.p.initial_qty,
            initial_stop: sp.p.initial_stop,
            stop_basis: sp.stop_basis.clone(),
            risk_rs: sp.risk_rs,
            exit_ts,
            exit_day: day_str(day_of_ms(exit_ts)),
            exit_price,
            exit_reason: reason,
            partial: sp.p.partial_done,
            carried: sp.p.carried,
            hold_min: (exit_ts - sp.p.opened) as f64 / MINUTE as f64,
            gross,
            charges,
            interest: sp.interest,
            slippage: (sp.slip_rs * 100.0).round() / 100.0,
            net,
            r: r(net),
            r_gross: r(gross),
            mae_r: sp.p.mae_r(),
            mfe_r: sp.p.mfe_r(),
            legs: sp.sells.clone(),
            meta: sp.meta.clone(),
        }
    }

    fn mark_equity(&mut self, m: &MarketDay, entries: u32) {
        let open_value: f64 = self
            .open
            .iter()
            .map(|sp| {
                let close = m.held.get(&sp.stock).and_then(|(b, _)| b.map(|b| b.close)).unwrap_or(sp.p.ltp);
                sp.p.realised + (close - sp.p.entry) * sp.p.qty as f64 - sp.interest
            })
            .sum();
        self.equity.push(EquityPoint { day: m.day, equity: self.s.capital + self.realised_net + open_value, open: self.open.len() as u32, entries });
    }

    /// At the run's end: what is still held goes at its last price.
    pub fn finish(&mut self, last_day: Day) {
        let s = self.s.clone();
        let now = session_open_ms(last_day) + 6 * 60 * MINUTE;
        for i in 0..self.open.len() {
            let px = self.open[i].p.ltp;
            let out = self.open[i].p.exit(tradoor_engine::ExitReason::Manual, now, &s);
            self.apply(i, out);
            let limit = self.open[i].orders.exit.map_or(px, |e| e.limit);
            self.fills_at(i, limit.max(px), now);
        }
        // Their reason says why they ended: the data did.
        let mut i = 0;
        while i < self.open.len() {
            if self.open[i].p.is_open() {
                i += 1;
                continue;
            }
            let sp = self.open.remove(i);
            let t = self.record(sp, "endOfData".into());
            self.realised_net += t.net;
            self.trades.push(t);
        }
    }

    /// Open positions now (tests).
    pub fn open_count(&self) -> usize {
        self.open.len()
    }

    pub fn locked(&self) -> bool {
        self.book.lock.is_some()
    }
}
