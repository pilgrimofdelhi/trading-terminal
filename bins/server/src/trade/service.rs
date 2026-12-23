//! The paper trading service: its state, the LiveHub events and the day's
//! timers driving `tradoor-engine`, and the engine's actions carried out on
//! the `PaperBroker`. See the module docs (`trade/mod.rs`).
//!
//! Locks: one `std::sync::Mutex` over everything ([`Inner`]), never held
//! across an `.await`; what blocks (RVol, daily bars, files) runs before or
//! after it, off the async threads.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tradoor_brokers::paper::{PaperBroker, PaperConfig};
use tradoor_brokers::{IstDate, NseClock, OrderId, OrderKind, OrderModify, OrderRequest, OrderState, OrderStatus, PriceSource, Product as BProduct, Side};
use tradoor_core::time::MINUTE;
use tradoor_core::{Candle, ChartTimeframe};
use tradoor_engine::entry::{confirm_problem, entry_deadline};
use tradoor_engine::exit_plan::{Dir, ExitPlan, ExitPlanSpec, PlanContext, Preset};
use tradoor_engine::ladder::{self, Distribution, RungExit, RungLevel, Unit};
use tradoor_engine::position::PendingPartial;
use tradoor_engine::price::{ceil_tick, floor_tick, ist_minute, money};
use tradoor_engine::review::ReviewDecision;
use tradoor_engine::rung_stops::{self, RungLot};
use tradoor_engine::sizing::{raw_stop, sl_limit};
use tradoor_engine::{
    entry, review, risk, sizing, Action, Atr, EntryEval, EntryInput, EntrySignal, ExitReason, ItemMode, ItemProduct, ItemStatus, JournalEvent, Mode, OrderPlan, OrderRole, Outcome, Position, Product, ReviewInput, RiskBook, Settings, SizeCap, SizingInput, Sma, StopBasis, Trail5m,
};

use super::store::Store;
use super::{MarketInfo, NIFTY};
use crate::api::ApiError;
use crate::live::{Clock, LiveEvent, LiveHub};

/// A price's tick when the broker lists none.
pub const DEFAULT_TICK: f64 = 0.05;
/// The most market-order slippage a paper account may be reset with, basis points.
pub const MAX_SLIPPAGE_BPS: f64 = 100.0;
/// The most items a day's plan may hold: as many as one relative volume request answers.
pub const MAX_ITEMS: usize = crate::rvol::MAX_MARKETS;
/// The state is written at least this often while anything moves (prices, MAE/MFE).
const SAVE_EVERY_MS: i64 = 30_000;
/// The day's close routine (interest, roll) runs this long after the close.
const CLOSE_AFTER_MS: i64 = 5 * MINUTE;
/// A market whose previous day's bar was missing is read again this often.
const DAILY_RETRY_MS: i64 = 60_000;

fn conflict(msg: impl Into<String>) -> ApiError {
    ApiError(axum::http::StatusCode::CONFLICT, msg.into())
}

/// One plan item, as `PUT /api/trade/plan` takes it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanItem {
    pub market: String,
    #[serde(default)]
    pub mode: ItemMode,
    #[serde(default)]
    pub product: ItemProduct,
    /// On the bench ("Keep strongest", or by hand): no new entry of the rules' own, whatever its mode;
    /// its mode and product wait unchanged for when it is brought back.
    #[serde(default)]
    pub benched: bool,
}

/// One plan item as asked for. A page from before the bench sends no `benched`: what is saved for the stock stays.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanAsk {
    pub market: String,
    #[serde(default)]
    pub mode: ItemMode,
    #[serde(default)]
    pub product: ItemProduct,
    pub benched: Option<bool>,
}

impl From<PlanItem> for PlanAsk {
    fn from(i: PlanItem) -> Self {
        Self { market: i.market, mode: i.mode, product: i.product, benched: Some(i.benched) }
    }
}

/// A day's plan, as kept in `plan/{YYYYMMDD}.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub date: String,
    pub items: Vec<PlanItem>,
}

/// A plan market's state for the day.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemDay {
    pub status: ItemStatus,
    pub reason: Option<String>,
    /// Entries filled today.
    pub entries: u32,
    pub last_stopped_out: bool,
    /// RVol at the last 5-min close evaluated.
    pub rvol: Option<f64>,
}

impl Default for ItemDay {
    fn default() -> Self {
        Self { status: ItemStatus::Waiting, reason: None, entries: 0, last_stopped_out: false, rvol: None }
    }
}

/// A sized signal waiting for the owner's tap.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ticket {
    pub id: String,
    pub market: String,
    pub plan: OrderPlan,
    pub rvol: f64,
    pub reason: String,
    pub created: i64,
    pub expires: i64,
    pub entry_no: u32,
    pub product: ItemProduct,
    /// Bought as MTF (a swing item that is MTF-eligible), sized at its MTF leverage.
    #[serde(default)]
    pub mtf: bool,
}

/// An entry order working at the paper broker.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingEntry {
    pub pos_id: String,
    pub market: String,
    pub plan: OrderPlan,
    pub order_id: String,
    pub placed: i64,
    /// Cancelled unfilled after this (signals); `None` for a manual order (a day order).
    pub expires: Option<i64>,
    pub product: ItemProduct,
    /// An MTF buy (a manual one, or a swing item's): the position starts as MTF.
    pub mtf: bool,
    pub entry_no: u32,
    /// The owner's take-profit (a chart ticket's target), set on the position at the fill.
    #[serde(default)]
    pub target: Option<f64>,
    /// The exit plan asked for with a manual order, checked; sized on the fill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_plan: Option<ExitPlan>,
    /// The owner's manual order (the chart ticket's): its position exits only
    /// as asked, never by the rulebook ([`Position::open_manual`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub manual: bool,
    /// A ladder's rung (1 is the top). In a ladder of independent rungs
    /// (`ladder` set) `pos_id` is the rung's own position; in an older one,
    /// the ladder's position, shared by every rung.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rung: Option<u32>,
    /// The ladder of independent rungs this rung's entry is of (docs/design/entries.md).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ladder: Option<String>,
    /// The breakout this entry is the order of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub breakout: Option<String>,
}

/// When a breakout buys (docs/design/entries.md).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BreakoutOn {
    /// A stop-limit buy at the broker: trigger at the level, limit the buffer above.
    #[default]
    #[serde(rename = "touch")]
    Touch,
    /// The server waits for a completed 5-min bar closing above the level, then a marketable limit, the buffer above it.
    #[serde(rename = "close5m")]
    Close5m,
}

/// How long a breakout waits: today, or until cancelled (CNC and MTF).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EntryValidity {
    #[default]
    Day,
    Gtc,
}

/// A manual buy's way in (`entry` on `POST /api/trade/orders`): a breakout or a scale-in ladder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum EntrySpec {
    Breakout {
        level: f64,
        /// Rupees above the level the limit may pay; absent: [`default_buffer`].
        #[serde(default)]
        buffer: Option<f64>,
        #[serde(default)]
        on: BreakoutOn,
        #[serde(default)]
        validity: EntryValidity,
    },
    /// The rungs, one of three ways: `levels` (each price and shares);
    /// `start`, `gap` (`gapUnit` pct or rs) and `count` going down; or `from`,
    /// `to` and `rungs` evenly spaced (`distribution`). The shares: `levels`'
    /// own, `qtys` (one per rung, top first, adding up to the order's `qty`),
    /// else the order's `qty` split. Each rung's stop: `rungStop` from its own
    /// buy, else the order's `stop` for all; its target: `rungTarget`, else
    /// the order's `target` for all, else none.
    Ladder {
        #[serde(default)]
        from: Option<f64>,
        #[serde(default)]
        to: Option<f64>,
        #[serde(default)]
        rungs: Option<u32>,
        #[serde(default)]
        distribution: Distribution,
        #[serde(default)]
        start: Option<f64>,
        #[serde(default)]
        gap: Option<f64>,
        #[serde(default)]
        gap_unit: Unit,
        #[serde(default)]
        count: Option<u32>,
        #[serde(default)]
        qtys: Option<Vec<u32>>,
        #[serde(default)]
        levels: Option<Vec<ladder::Rung>>,
        #[serde(default)]
        rung_stop: Option<RungLevel>,
        #[serde(default)]
        rung_target: Option<RungLevel>,
    },
}

/// A breakout's or a rung's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EntryStatus {
    /// Waiting: for its 5-min close, or (until cancelled) for the next session to place it again.
    Armed,
    /// Its order works at the paper broker.
    Working,
    Filled,
    /// By the owner.
    Cancelled,
    /// Expired, refused when it fired, the kill switch or the square-off: `reason` says.
    Ended,
}

/// A breakout entry: armed on the server or working as its order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Breakout {
    pub id: String,
    pub market: String,
    pub level: f64,
    pub buffer: f64,
    pub on: BreakoutOn,
    pub validity: EntryValidity,
    /// The order it places (a stop-limit on touch, a limit on the close), checked again each time it is placed.
    pub order: ManualOrder,
    pub created: i64,
    pub status: EntryStatus,
    pub order_id: Option<String>,
    pub position_id: Option<String>,
    pub reason: Option<String>,
}

/// One limit buy of a ladder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LadderRung {
    pub price: f64,
    pub qty: u32,
    pub order_id: Option<String>,
    pub status: EntryStatus,
    pub fill_price: Option<f64>,
    /// An independent rung's own stop and target, fixed at placing from its limit price.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<f64>,
    /// An independent rung's own position (`{ladder id}-r{n}`), once it fills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position_id: Option<String>,
}

/// A scale-in ladder. Now (`independent`): each rung is a trade of its own, a
/// limit buy that becomes its own manual position with its own stop and
/// target when it fills; a rung's exit never touches another rung's shares.
/// From an older book (`independent` false): the rungs are entry orders of
/// one managed position (`id`, the position's) with one stop price, one stop
/// order per filled rung, finished under those rules.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LadderBook {
    pub id: String,
    pub market: String,
    /// The one stop (older ladders); the lowest rung's stop (independent ones).
    pub stop: f64,
    pub distribution: Distribution,
    pub rungs: Vec<LadderRung>,
    pub created: i64,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub independent: bool,
}

/// An independent ladder rung's position: its ladder and rung.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RungOf {
    pub ladder: String,
    pub rung: u32,
}

/// An entry placed: its (first) order, the outcomes of fills it made at
/// once (applied by the caller), and a ladder's warning when it is partial.
type Placed = (OrderState, Vec<Outcome>, Option<String>);

/// How an entry order is linked: a ladder's rung (and its independent
/// ladder), and the target its position takes at the fill.
#[derive(Clone, Debug, Default)]
struct EntryLink {
    rung: Option<u32>,
    ladder: Option<String>,
    target: Option<f64>,
}

/// The buffer a breakout's limit may pay above its level when none is given:
/// three ticks or 0.1% of the level, the larger, on the tick.
pub fn default_buffer(level: f64, tick: f64) -> f64 {
    ceil_tick((3.0 * tick).max(level * 0.001), tick)
}

/// A managed position and what the server keeps with it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pos {
    pub p: Position,
    pub product: ItemProduct,
    pub entry_no: u32,
    pub plan: OrderPlan,
    pub trail: Trail5m,
    /// The IST date `on_session_open` last ran for (MTF).
    pub session_day: Option<IstDate>,
    /// The last completed day's low, kept at that day's close (the MTF trail).
    pub day_low: Option<(IstDate, f64)>,
    /// The tag counter: `{id}:{role}:{n}`.
    pub n: u32,
    /// A scale-in ladder's filled rungs, in fill order: one stop order each
    /// ([`rung_stops`], docs/design/entries.md). Empty for every other
    /// position (one stop order), and for a ladder's from an older book
    /// (its one stop, kept). Left out of the JSON when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rungs: Vec<RungLot>,
    /// A rung of a ladder of independent rungs: its own trade. Left out of the JSON when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ladder: Option<RungOf>,
}

/// Which position and role an order of ours is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderRef {
    pub market: String,
    /// `None`: a manual order with no managed position.
    pub pos_id: Option<String>,
    pub role: Option<OrderRole>,
    /// A ladder's rung stop: the rung whose shares it covers. Left out of the JSON when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rung: Option<u32>,
}

/// Everything in `state.json`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct State {
    /// The IST date the book is of.
    pub day: Option<IstDate>,
    pub risk: RiskBook,
    /// Open ones, and today's closed ones.
    pub positions: Vec<Pos>,
    pub pending: Vec<PendingEntry>,
    pub tickets: Vec<Ticket>,
    pub items: BTreeMap<String, ItemDay>,
    /// Orders of the day by paper order id.
    pub orders: BTreeMap<String, OrderRef>,
    /// Filled orders already handled.
    pub handled: BTreeSet<String>,
    pub reviews: BTreeMap<String, ReviewDecision>,
    /// The kill switch: mode off for that day (no new buys; exits and stop raises still work).
    pub mode_off: Option<IstDate>,
    /// The id and tag counter: never reused (seeded on a restart from the
    /// paper broker's tags of the day, if it is ahead).
    pub seq: u64,
    /// The paper broker's MTF interest already booked into the day's risk
    /// book (`None` in a state from before it was kept: nothing back-booked).
    pub interest_seen: Option<f64>,
    /// MTF interest already journalled (`mtfInterest`), by MTF paper book
    /// (market): what the paper broker charged since is journalled next
    /// (`None` in a state from before it was kept: started from what is
    /// charged now, nothing back-journalled).
    pub interest_journalled: Option<BTreeMap<String, f64>>,
    pub reviewed: Option<IstDate>,
    pub squared: Option<IstDate>,
    pub closed: Option<IstDate>,
    /// The day's manual orders by the caller's tag (the ticket's idempotency
    /// key) and what was answered: the same tag again is the same order.
    pub client_tags: BTreeMap<String, (IstDate, Value)>,
    /// Breakout entries: today's, and those until cancelled (docs/design/entries.md).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub breakouts: Vec<Breakout>,
    /// Today's scale-in ladders.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ladders: Vec<LadderBook>,
}

/// A market's figures from its daily bars and lists, read once a day.
#[derive(Clone, Debug, Default)]
pub struct Daily {
    pub date: Option<IstDate>,
    pub pdh: Option<f64>,
    pub atr: Option<f64>,
    pub prev_low: Option<f64>,
    pub recent_5m: Vec<Candle>,
    pub events: Vec<String>,
    pub mtf: Option<Option<f64>>,
    /// The previous trading day whose daily bar was not there: PDH, ATR and
    /// the previous low are then unknown (never an older day's), and no entry
    /// is taken until it comes (read again every [`DAILY_RETRY_MS`]).
    pub missing: Option<IstDate>,
    pub read_at: i64,
}

pub struct Inner {
    pub settings: Settings,
    pub plan: Plan,
    pub st: State,
    pub broker: PaperBroker,
    prices: Arc<dyn PriceSource>,
    pub daily: HashMap<String, Daily>,
    /// NIFTY 50's closes up to the previous trading day, read on that day;
    /// empty while that day's close is missing.
    pub nifty: Option<(IstDate, Vec<f64>)>,
    /// When to read again what was missing (a market's previous day's bar, NIFTY's close).
    daily_retry: Option<i64>,
    /// Average prices of the paper books just before a fill could change
    /// them, by (market, product): an unmanaged sale's realised P&L.
    pre_avg: HashMap<(String, BProduct), f64>,
    /// Journal lines to append, with their day.
    journal: Vec<(IstDate, String)>,
    dirty: bool,
    saved_at: i64,
    /// `book.json`'s generation, one more each write.
    generation: u64,
    /// Read from the old `state.json` + `paper.json`: removed after the first `book.json`.
    legacy: bool,
    /// Tests of the older ladders' rules: a ladder is placed in the old shape
    /// (one position, one stop price), as a book saved before independent rungs has it.
    #[cfg(test)]
    pub legacy_ladders: bool,
    /// The market regime's latest report (kept so it is read once) and what sizing needs of it.
    regime_src: Option<axum::body::Bytes>,
    regime_head: Option<crate::regime::Head>,
    /// The day and kind of the last "no regime in force" logged: logged once.
    regime_logged: Option<(IstDate, &'static str)>,
}

/// The paper broker's prices: the hub's, or none.
struct Prices(Option<Arc<LiveHub>>);

impl PriceSource for Prices {
    fn last(&self, market: &str) -> Option<(f64, i64)> {
        self.0.as_ref()?.last(market)
    }
}

pub struct Trade {
    now: Clock,
    clock: NseClock,
    hub: Option<Arc<LiveHub>>,
    info: Arc<dyn MarketInfo>,
    store: Store,
    inner: Mutex<Inner>,
    /// Held while the markets' daily figures are read: one reading at a time.
    refreshing: tokio::sync::Mutex<()>,
    /// The daily bars the shortlist is ranked on, apart from `inner`: ranking never keeps a tick waiting.
    strength: tokio::sync::Mutex<StrengthBars>,
    /// Held while a plan is saved: one is read and written whole before the next.
    planning: tokio::sync::Mutex<()>,
}

/// Daily bars kept for the strength ranking, all of days before `before`.
#[derive(Default)]
struct StrengthBars {
    before: Option<IstDate>,
    /// By market: when they were read, and the bars.
    by: HashMap<String, (i64, Arc<Vec<Candle>>)>,
}

/// The daily bars the ranking keeps a stock: its 64 closes, with enough before them for a settled ATR(14).
const STRENGTH_BARS: usize = 200;
/// The ranking's bars are read again after this (a split's adjustment, a corrected close)...
const STRENGTH_KEPT_MS: i64 = 30 * MINUTE;
/// ...and after this while the latest close is not in.
const STRENGTH_RETRY_MS: i64 = 60_000;

/// What a step needs besides the state.
struct Env<'a> {
    hub: Option<&'a LiveHub>,
    clock: &'a NseClock,
    now: i64,
}

impl Env<'_> {
    fn today(&self) -> IstDate {
        IstDate::of_ms(self.now)
    }

    fn tick(&self, market: &str) -> f64 {
        self.hub.and_then(|h| h.tick_size(market)).unwrap_or(DEFAULT_TICK)
    }

    /// The instrument's lot (1 for equity, or when the broker lists none).
    fn lot(&self, market: &str) -> u32 {
        self.hub.and_then(|h| h.lot_size(market)).unwrap_or(1).max(1)
    }

    /// Today's day bar (high, low) and last price of a market, from the hub.
    fn day(&self, market: &str) -> (Option<Candle>, Option<f64>) {
        let today = self.today();
        let Some(s) = self.hub.and_then(|h| h.snapshot(market)) else { return (None, None) };
        if s.date != Some(today) {
            return (None, None);
        }
        (s.day, s.last.map(|(p, _)| p))
    }

    fn last(&self, market: &str) -> Option<f64> {
        self.hub.and_then(|h| h.last(market)).map(|(p, _)| p)
    }
}

fn bproduct(p: Product) -> BProduct {
    match p {
        Product::Mis => BProduct::Intraday,
        Product::Mtf => BProduct::Mtf,
    }
}

fn role_name(r: OrderRole) -> &'static str {
    match r {
        OrderRole::Entry => "entry",
        OrderRole::Stop => "stop",
        OrderRole::Partial => "partial",
        OrderRole::Exit => "exit",
    }
}

fn is_open(s: OrderStatus) -> bool {
    matches!(s, OrderStatus::Open | OrderStatus::Pending | OrderStatus::PartiallyFilled)
}

/// Why a stock whose mode is off takes no entry.
fn off_word(item: &PlanItem) -> &'static str {
    if item.benched { "On the bench" } else { "Mode off" }
}

/// `RELIANCE` of `index:RELIANCE_NS`.
pub fn symbol(market: &str) -> String {
    let s = market.strip_prefix("index:").unwrap_or(market);
    s.strip_suffix("_NS").unwrap_or(s).to_string()
}

impl Inner {
    /// New ladders in the old shape: only a test of the old rules asks (an older book's ladders finish under them).
    #[cfg(test)]
    fn legacy_ladders(&self) -> bool {
        self.legacy_ladders
    }
    #[cfg(not(test))]
    fn legacy_ladders(&self) -> bool {
        false
    }

    fn mark(&mut self) {
        self.dirty = true;
    }

    fn journal(&mut self, env: &Env, ev: &JournalEvent) {
        self.journal.push((env.today(), ev.to_line()));
    }

    fn journal_value(&mut self, env: &Env, v: Value) {
        self.journal.push((env.today(), v.to_string()));
    }

    fn journal_value_at(&mut self, day: IstDate, v: Value) {
        self.journal.push((day, v.to_string()));
    }

    /// The day's mode for a plan item: the kill switch, then the item, then the settings.
    /// The regime report as read now: parsed again only when it is a new one.
    fn take_regime(&mut self, body: Option<axum::body::Bytes>) {
        let same = match (&self.regime_src, &body) {
            (Some(a), Some(b)) => a.as_ptr() == b.as_ptr() && a.len() == b.len(),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.regime_head = body.as_deref().and_then(crate::regime::Head::parse);
            self.regime_src = body;
        }
    }

    /// The regime an entry is sized by now: with "Scale risk by market regime"
    /// on, the one in force (`regime::in_force`); none (×1) otherwise, and
    /// when none is in force (logged once a day for each reason).
    fn regime_for_sizing(&mut self, env: &Env) -> Option<tradoor_engine::Regime> {
        if !self.settings.regime_scale {
            return None;
        }
        match crate::regime::in_force(self.regime_head.as_ref(), env.now, env.clock) {
            Ok(r) => Some(r),
            Err(why) => {
                let key = (env.today(), why.kind());
                if self.regime_logged != Some(key) {
                    self.regime_logged = Some(key);
                    tracing::warn!(why = why.kind(), "trade: scale by market regime is on but no regime is in force; entries are sized at ×1");
                }
                None
            }
        }
    }

    fn mode_of(&self, env: &Env, item: &PlanItem) -> Mode {
        if item.benched || self.st.mode_off == Some(env.today()) {
            return Mode::Off;
        }
        item.mode.effective(&self.settings)
    }

    fn global_mode(&self, today: IstDate) -> Mode {
        if self.st.mode_off == Some(today) { Mode::Off } else { self.settings.mode }
    }

    fn pos_index(&self, id: &str) -> Option<usize> {
        self.st.positions.iter().position(|p| p.p.id == id)
    }

    fn open_in(&self, market: &str) -> bool {
        self.st.positions.iter().any(|p| p.p.is_open() && p.p.market == market)
    }

    fn busy(&self, market: &str) -> bool {
        self.open_in(market) || self.st.pending.iter().any(|e| e.market == market) || self.st.tickets.iter().any(|t| t.market == market)
    }

    /// The positions the risk checks count: the book's and the entries working.
    fn risk_positions(&self, env: &Env) -> Vec<Position> {
        let mut v = self.book_positions(env);
        for e in &self.st.pending {
            // A manual entry risks the owner's own stop, not the rulebook's floor under it.
            let open = if e.manual { Position::open_manual } else { Position::open };
            let (p, _) = open(e.pos_id.clone(), e.market.clone(), &e.plan, e.plan.qty, e.plan.entry_limit, env.now, &self.settings);
            v.push(p);
        }
        v
    }

    /// The managed positions open.
    fn open_positions(&self) -> Vec<Position> {
        self.st.positions.iter().filter(|p| p.p.is_open()).map(|p| p.p.clone()).collect()
    }

    /// What the risk book counts: the managed positions open and the paper
    /// holdings none of them accounts for ([`Self::unmanaged_positions`]).
    fn book_positions(&self, env: &Env) -> Vec<Position> {
        let mut v = self.open_positions();
        v.extend(self.unmanaged_positions(env));
        v
    }

    /// Paper holdings no managed position accounts for (a CNC buy, or a fill
    /// from before every intraday and MTF buy needed a stop), each as a
    /// position at a rule stop below its average price: the farthest of
    /// today's low, `minStopPct` and `atrStopMult` × daily ATR. Their open risk
    /// counts as any position's.
    fn unmanaged_positions(&self, env: &Env) -> Vec<Position> {
        let s = &self.settings;
        let mut v = Vec::new();
        for b in self.broker.positions_detail() {
            if b.qty <= 0 || b.avg_price.is_nan() || b.avg_price <= 0.0 {
                continue;
            }
            let managed: i64 = self.st.positions.iter().filter(|p| p.p.is_open() && p.p.market == b.market && bproduct(p.p.product) == b.product).map(|p| p.p.qty as i64).sum();
            let qty = b.qty - managed;
            if qty <= 0 {
                continue;
            }
            let tick = env.tick(&b.market);
            let day_low = env.day(&b.market).0.map_or(0.0, |c| c.low);
            let (raw, basis) = raw_stop(s, b.avg_price, day_low, self.daily.get(&b.market).and_then(|d| d.atr));
            let stop = floor_tick(raw, tick);
            let plan = OrderPlan { qty: qty as u32, entry_limit: b.avg_price, stop, sl_limit: sl_limit(s, stop, tick), tick, risk_per_share: b.avg_price - stop, risk_rs: 0.0, risk_pct: 0.0, notional: 0.0, margin: 0.0, stop_basis: basis, cap: SizeCap::Risk, regime: None };
            let (mut p, _) = Position::open(format!("unmanaged:{}", b.market), b.market.clone(), &plan, qty as u32, b.avg_price, env.now, s);
            if b.product == BProduct::Mtf {
                p.product = Product::Mtf;
            }
            if let Some(l) = b.ltp {
                p.ltp = l;
            }
            v.push(p);
        }
        v
    }

    /// Shares on sell orders working at the paper broker in a market and product.
    fn resting_sells(&self, market: &str, product: BProduct) -> i64 {
        self.broker.open_orders().iter().filter(|o| o.request.market == market && o.request.product == product && o.request.side == Side::Sell).map(|o| o.request.qty as i64).sum()
    }

    /// Reduce-only, ours (Indian brokers have none, and the paper broker lets
    /// an intraday sell go short): the shares a sell of a market and product
    /// may still take, held less what working sells other than `except` take.
    fn free_to_sell(&self, market: &str, product: BProduct, except: Option<&OrderId>) -> u32 {
        let resting: i64 = self.broker.open_orders().iter().filter(|o| Some(&o.id) != except && o.request.market == market && o.request.product == product && o.request.side == Side::Sell).map(|o| o.request.qty as i64).sum();
        (self.held(market, product) - resting).max(0) as u32
    }

    /// Notes the paper books' average prices (of `market`, or all) before a
    /// fill can change them: an unmanaged sale's realised P&L is figured from them.
    fn note_avgs(&mut self, market: Option<&str>) {
        for b in self.broker.positions_detail() {
            if market.is_none_or(|m| m == b.market) && b.qty > 0 {
                self.pre_avg.insert((b.market.clone(), b.product), b.avg_price);
            }
        }
    }

    /// MTF interest the paper broker charged since it was last seen, booked
    /// as a realised cost of the day (it counts toward the daily loss limit).
    fn book_costs(&mut self) {
        let charged = self.broker.account().interest;
        let seen = *self.st.interest_seen.get_or_insert(charged);
        if charged > seen + 1e-9 {
            self.st.risk.add_realised(-money(charged - seen));
            self.mark();
        }
        if (charged - seen).abs() > 1e-9 {
            self.st.interest_seen = Some(charged);
            self.mark();
        }
    }

    /// MTF interest the paper broker charged since it was last journalled,
    /// journalled with the position each book belongs to (`mtfInterest`, the
    /// trade journal's per-trade interest). The broker charges at the day's
    /// close and also at a fill of an MTF book (the days since its last
    /// charge, before the fill changes it): a carried position sold the next
    /// morning is charged then, and that is journalled here too.
    fn journal_interest(&mut self, env: &Env) {
        let books: Vec<(String, f64)> = self.broker.positions_detail().into_iter().filter(|b| b.product == BProduct::Mtf).map(|b| (b.market, b.interest)).collect();
        let Some(seen) = self.st.interest_journalled.as_mut() else {
            self.st.interest_journalled = Some(books.into_iter().collect());
            self.mark();
            return;
        };
        let mut charged = Vec::new();
        for (market, interest) in &books {
            let before = seen.get(market).copied().unwrap_or(0.0);
            if interest - before > 1e-9 {
                charged.push((market.clone(), interest - before));
            }
        }
        let changed = books.len() != seen.len() || books.iter().any(|(m, i)| seen.get(m) != Some(i));
        if changed {
            *seen = books.into_iter().collect();
            self.mark();
        }
        if charged.is_empty() {
            return;
        }
        let total: f64 = charged.iter().map(|(_, c)| c).sum();
        let items: Vec<Value> = charged
            .into_iter()
            .map(|(market, c)| {
                // The position holding the book: the open one, else the latest closed today.
                let pos = self.st.positions.iter().filter(|p| p.p.market == market && p.p.product == Product::Mtf).max_by_key(|p| (p.p.is_open(), p.p.opened)).map(|p| p.p.id.clone());
                json!({ "market": market, "positionId": pos, "charged": c })
            })
            .collect();
        self.journal_value(env, json!({ "type": "mtfInterest", "ts": env.now, "charged": total, "items": items }));
    }

    fn next_id(&mut self, env: &Env, market: &str) -> String {
        self.st.seq += 1;
        format!("{}-{}-{}", super::store::ymd(env.today()), symbol(market), self.st.seq)
    }

    /// The markets the hub should stream: the plan's, the open positions' and
    /// the paper account's other holdings' (their risk is counted).
    pub fn markets(&self) -> Vec<String> {
        // What is held comes first: a feed with room for fewer (the depth recorder's) keeps it.
        let mut v: Vec<String> = Vec::new();
        let held = self.broker.positions_detail().into_iter().filter(|b| b.qty != 0).map(|b| b.market);
        // Manual entries working or armed: their prices and 5-min bars.
        let entries = self.st.pending.iter().map(|e| e.market.clone()).chain(self.st.breakouts.iter().filter(|b| matches!(b.status, EntryStatus::Armed | EntryStatus::Working)).map(|b| b.market.clone())).collect::<Vec<_>>();
        // The benched ones last: they are only watched.
        let planned = self.plan.items.iter().filter(|i| !i.benched).chain(self.plan.items.iter().filter(|i| i.benched)).map(|i| i.market.clone());
        for m in self.st.positions.iter().filter(|p| p.p.is_open()).map(|p| p.p.market.clone()).chain(held).chain(entries).chain(planned) {
            if !v.contains(&m) {
                v.push(m);
            }
        }
        v
    }

    fn item(&mut self, market: &str) -> &mut ItemDay {
        self.st.items.entry(market.to_string()).or_default()
    }

    fn set_status(&mut self, market: &str, status: ItemStatus, reason: Option<String>) {
        let it = self.item(market);
        if it.status != status || it.reason != reason {
            it.status = status;
            it.reason = reason;
        }
    }

    fn held(&self, market: &str, product: BProduct) -> i64 {
        self.broker.positions_detail().iter().filter(|b| b.market == market && b.product == product).map(|b| b.qty).sum()
    }

    // ------------------------------------------------------------ outcomes and actions

    /// Journals an engine outcome and carries out its actions, and those of
    /// any fills they made at once.
    fn apply(&mut self, env: &Env, out: Outcome) {
        let mut queue: VecDeque<Outcome> = VecDeque::from([out]);
        while let Some(out) = queue.pop_front() {
            for ev in &out.events {
                self.journal(env, ev);
            }
            if out.realised != 0.0 {
                self.st.risk.add_realised(out.realised);
            }
            if !out.is_empty() {
                self.mark();
            }
            // A stop's qty comes down before a partial sells those shares: an MTF
            // (delivery) book refuses a sell over what is held less what is on sell orders.
            let mut actions = out.actions;
            actions.sort_by_key(|a| matches!(a, Action::PartialExit { .. }));
            for a in actions {
                queue.extend(self.exec(env, a));
            }
        }
    }

    /// Our open orders of a position, of the given roles.
    fn orders_of(&self, pos_id: &str, roles: &[OrderRole]) -> Vec<String> {
        self.st.orders.iter().filter(|(_, r)| r.pos_id.as_deref() == Some(pos_id) && r.role.is_some_and(|x| roles.contains(&x))).map(|(id, _)| id.clone()).collect()
    }

    /// Cancels a position's working orders of `roles`; a fill one already had
    /// is handled first (answered as outcomes).
    fn cancel_orders(&mut self, env: &Env, pos_id: &str, roles: &[OrderRole]) -> Vec<Outcome> {
        let mut outs = Vec::new();
        for id in self.orders_of(pos_id, roles) {
            let oid = OrderId(id.clone());
            match self.broker.order(&oid) {
                Ok(st) if st.status == OrderStatus::Filled => outs.extend(self.fill_of_state(env, &st)),
                Ok(st) if is_open(st.status) => {
                    let _ = self.broker.cancel_order(&oid);
                }
                _ => {}
            }
        }
        outs
    }

    fn tag(&mut self, idx: usize, role: OrderRole) -> String {
        let pos = &mut self.st.positions[idx];
        pos.n += 1;
        format!("{}:{}:{}", pos.p.id, role_name(role), pos.n)
    }

    /// Places a sell for a position; a fill at once is handled (answered).
    #[allow(clippy::too_many_arguments)]
    fn place_sell(&mut self, env: &Env, idx: usize, role: OrderRole, kind: OrderKind, qty: u32, price: f64, trigger: Option<f64>) -> (OrderState, Vec<Outcome>) {
        self.place_sell_for(env, idx, role, None, kind, qty, price, trigger)
    }

    /// [`Self::place_sell`], linked to a ladder's rung (a rung's own stop).
    #[allow(clippy::too_many_arguments)]
    fn place_sell_for(&mut self, env: &Env, idx: usize, role: OrderRole, rung: Option<u32>, kind: OrderKind, qty: u32, price: f64, trigger: Option<f64>) -> (OrderState, Vec<Outcome>) {
        let tag = self.tag(idx, role);
        let pos = &self.st.positions[idx];
        let req = OrderRequest { market: pos.p.market.clone(), side: Side::Sell, qty, kind, product: bproduct(pos.p.product), price: Some(price), trigger, tag };
        let market = req.market.clone();
        let id = pos.p.id.clone();
        let st = self.broker.place_order(req);
        if st.status != OrderStatus::Rejected {
            self.st.orders.insert(st.id.0.clone(), OrderRef { market, pos_id: Some(id), role: Some(role), rung });
        }
        self.mark();
        let outs = if st.status == OrderStatus::Filled { self.fill_of_state(env, &st) } else { Vec::new() };
        (st, outs)
    }

    /// One engine action on the paper broker. Answers the outcomes of fills it made.
    fn exec(&mut self, env: &Env, a: Action) -> Vec<Outcome> {
        match a {
            Action::PlaceEntry { .. } => {
                // Entries are placed by `place_entry`, with their position id.
                Vec::new()
            }
            // One stop order per position: placing one where one works changes it.
            Action::PlaceStop { position_id, qty, trigger, limit, .. } | Action::ModifyStop { position_id, qty, trigger, limit, .. } => self.put_stop(env, &position_id, qty, trigger, limit),
            Action::PartialExit { position_id, qty, limit, .. } => {
                let Some(idx) = self.pos_index(&position_id) else { return Vec::new() };
                if !self.st.positions[idx].p.is_open() || qty == 0 {
                    return Vec::new();
                }
                // Never more than is free: the stop came down first (`apply` sorts it so).
                let (market, product) = (self.st.positions[idx].p.market.clone(), bproduct(self.st.positions[idx].p.product));
                let qty = qty.min(self.free_to_sell(&market, product, None));
                self.st.positions[idx].p.trim_partial(qty);
                if qty == 0 {
                    tracing::warn!("trade: a partial sell found no free shares");
                    return Vec::new();
                }
                let (st, outs) = self.place_sell(env, idx, OrderRole::Partial, OrderKind::Limit, qty, limit, None);
                if st.status == OrderStatus::Rejected {
                    tracing::warn!("trade: the paper broker refused a partial sell");
                    if let Some(i) = self.pos_index(&position_id) {
                        self.st.positions[i].p.drop_partial();
                    }
                }
                outs
            }
            Action::Exit { position_id, qty, limit, .. } => {
                if self.pos_index(&position_id).is_none() {
                    return Vec::new();
                }
                // The stop and any partial go first (a ladder's unfilled rungs too); a fill they already had counts.
                let roles: &[OrderRole] = if self.is_ladder(&position_id) { &[OrderRole::Stop, OrderRole::Partial, OrderRole::Entry] } else { &[OrderRole::Stop, OrderRole::Partial] };
                let mut outs = self.cancel_orders(env, &position_id, roles);
                let Some(idx) = self.pos_index(&position_id) else { return outs };
                if !self.st.positions[idx].p.is_open() {
                    return outs;
                }
                let product = bproduct(self.st.positions[idx].p.product);
                let market = self.st.positions[idx].p.market.clone();
                // An exit already working: re-priced.
                let mut working = None;
                for id in self.orders_of(&position_id, &[OrderRole::Exit]) {
                    let oid = OrderId(id);
                    match self.broker.order(&oid) {
                        Ok(st) if st.status == OrderStatus::Filled => outs.extend(self.fill_of_state(env, &st)),
                        Ok(st) if is_open(st.status) => working = Some(oid),
                        _ => {}
                    }
                }
                // Reduce-only: what is held less other working sells (the exit's own aside).
                let qty = qty.min(self.st.positions[idx].p.qty).min(self.free_to_sell(&market, product, working.as_ref()));
                if !self.st.positions[idx].p.is_open() {
                    return outs;
                }
                if qty == 0 {
                    tracing::warn!("trade: an exit found no paper shares to sell");
                    return outs;
                }
                if let Some(oid) = working {
                    match self.broker.modify_order(&oid, OrderModify { qty: Some(qty), kind: None, price: Some(limit), trigger: None }) {
                        Ok(st) => {
                            self.mark();
                            if st.status == OrderStatus::Filled {
                                outs.extend(self.fill_of_state(env, &st));
                            }
                            return outs;
                        }
                        Err(_) => {
                            let _ = self.broker.cancel_order(&oid);
                        }
                    }
                }
                let (st, more) = self.place_sell(env, idx, OrderRole::Exit, OrderKind::Limit, qty, limit, None);
                if st.status == OrderStatus::Rejected {
                    tracing::warn!("trade: the paper broker refused an exit");
                }
                outs.extend(more);
                outs
            }
            Action::SwitchToMtf { position_id, sell_qty, keep_qty, stop, .. } => self.switch_to_mtf(env, &position_id, sell_qty, keep_qty, stop),
        }
    }

    /// A position's one broker-side stop, for `qty` at `trigger`/`limit`: the
    /// working one changed (any other of its stops cancelled), or one placed
    /// when none works; `qty` 0 cancels it. A fill its stops already had is
    /// handled first. Nothing while an exit works (the exit cancelled the stop).
    ///
    /// A change the paper broker refuses is done as cancel-then-place. A place
    /// refused because the shares are on other sell orders never exits the
    /// position: it is reconciled with the broker ([`Self::reconcile_stop`]).
    /// Any other refusal (the price already through the trigger) exits.
    fn put_stop(&mut self, env: &Env, position_id: &str, qty: u32, trigger: f64, limit: f64) -> Vec<Outcome> {
        let s = self.settings.clone();
        let Some(idx) = self.pos_index(position_id) else { return Vec::new() };
        if !self.st.positions[idx].p.is_open() {
            return Vec::new();
        }
        if !self.st.positions[idx].rungs.is_empty() {
            // A ladder's: one stop order per filled rung.
            return self.put_rung_stops(env, position_id, qty, trigger, limit);
        }
        let product = bproduct(self.st.positions[idx].p.product);
        let mut outs = Vec::new();
        let mut live = None;
        for id in self.orders_of(position_id, &[OrderRole::Stop]) {
            let oid = OrderId(id);
            match self.broker.order(&oid) {
                Ok(st) if st.status == OrderStatus::Filled => outs.extend(self.fill_of_state(env, &st)),
                Ok(st) if is_open(st.status) && st.request.product == product && live.is_none() => live = Some(oid),
                Ok(st) if is_open(st.status) => {
                    let _ = self.broker.cancel_order(&oid);
                    self.mark();
                }
                _ => {}
            }
        }
        let Some(idx) = self.pos_index(position_id).filter(|&i| self.st.positions[i].p.is_open()) else { return outs };
        if qty == 0 || self.st.positions[idx].p.exit.is_some() {
            if let Some(oid) = live {
                let _ = self.broker.cancel_order(&oid);
                self.mark();
            }
            return outs;
        }
        let market = self.st.positions[idx].p.market.clone();
        if let Some(oid) = live {
            // Reduce-only: never over what is held less the position's other working sells.
            let qty = qty.min(self.free_to_sell(&market, product, Some(&oid)));
            if qty == 0 {
                let _ = self.broker.cancel_order(&oid);
                self.mark();
                return outs;
            }
            match self.broker.modify_order(&oid, OrderModify { qty: Some(qty), kind: None, price: Some(limit), trigger: Some(trigger) }) {
                Ok(st) => {
                    self.mark();
                    if st.status == OrderStatus::Filled {
                        outs.extend(self.fill_of_state(env, &st));
                    }
                    return outs;
                }
                Err(_) => {
                    // Cancel, then place afresh below: one stop either way.
                    let _ = self.broker.cancel_order(&oid);
                    self.mark();
                }
            }
        }
        if self.free_to_sell(&market, product, None) < qty {
            // Shares on other sell orders: reconciled, never an oversell (an intraday book would go short).
            outs.extend(self.reconcile_stop(env, idx, None, qty, trigger, limit));
            return outs;
        }
        let (st, more) = self.place_sell(env, idx, OrderRole::Stop, OrderKind::Sl, qty, limit, Some(trigger));
        outs.extend(more);
        if st.status == OrderStatus::Rejected {
            if st.message.as_deref().is_some_and(|m| m.contains("already on sell orders")) {
                outs.extend(self.reconcile_stop(env, idx, None, qty, trigger, limit));
            } else {
                tracing::warn!("trade: the paper broker refused a stop; exiting the position");
                outs.push(self.st.positions[idx].p.exit(ExitReason::Stop, env.now, &s));
            }
        }
        outs
    }

    /// A ladder's position: one stop order per filled rung, every one at
    /// `trigger`/`limit`, for `qty` shares in all ([`rung_stops::split`]):
    /// each rung's stop covers its own shares still held, and when `qty` is
    /// less than is held (a target about to sell, the owner's partial) the
    /// most recently filled rung's stop is cut first (last in, first out).
    ///
    /// One step under the lock, so a breakeven or trail move is one move:
    /// first what comes down (cancelled or cut, freeing the shares), then the
    /// changes and the new stops, each within what is free to sell
    /// ([`Self::free_to_sell`]). A change the paper broker refuses is
    /// cancel-then-place; a place refused because the shares are on other
    /// sell orders is reconciled ([`Self::reconcile_stop`], never an
    /// oversell); any other refusal (the price already through the trigger)
    /// exits the whole position, so it is never left part-protected. A
    /// `rungStops` journal line when the stops changed (one per move).
    fn put_rung_stops(&mut self, env: &Env, position_id: &str, qty: u32, trigger: f64, limit: f64) -> Vec<Outcome> {
        let s = self.settings.clone();
        let mut outs = Vec::new();
        // A fill the rung stops already had comes first.
        for id in self.orders_of(position_id, &[OrderRole::Stop]) {
            if let Ok(st) = self.broker.order(&OrderId(id))
                && st.status == OrderStatus::Filled
            {
                outs.extend(self.fill_of_state(env, &st));
            }
        }
        let Some(idx) = self.pos_index(position_id).filter(|&i| self.st.positions[i].p.is_open()) else { return outs };
        let product = bproduct(self.st.positions[idx].p.product);
        let market = self.st.positions[idx].p.market.clone();
        let held_now = self.st.positions[idx].p.qty;
        rung_stops::fit(&mut self.st.positions[idx].rungs, held_now);
        let before = self.rung_stop_orders(position_id);
        // The working stop of each rung: one; any other stop of the position goes.
        let mut live: Vec<(u32, OrderId, OrderRequest)> = Vec::new();
        for id in self.orders_of(position_id, &[OrderRole::Stop]) {
            let oid = OrderId(id.clone());
            let Ok(st) = self.broker.order(&oid) else { continue };
            if !is_open(st.status) {
                continue;
            }
            match self.st.orders.get(&id).and_then(|r| r.rung) {
                Some(k) if st.request.product == product && !live.iter().any(|(x, _, _)| *x == k) => live.push((k, oid, st.request)),
                _ => {
                    let _ = self.broker.cancel_order(&oid);
                    self.mark();
                }
            }
        }
        let exiting = self.st.positions[idx].p.exit.is_some();
        let want: Vec<(u32, u32)> = if exiting || qty == 0 { Vec::new() } else { rung_stops::split(&self.st.positions[idx].rungs, qty.min(held_now)).into_iter().filter(|&(_, q)| q > 0).collect() };
        let want_of = |k: u32| want.iter().find(|(x, _)| *x == k).map_or(0, |(_, q)| *q);
        // What comes down first: the shares it frees are what a stop going up may take.
        live.sort_by_key(|(k, _, r)| want_of(*k) >= r.qty);
        let mut kept: Vec<u32> = Vec::new();
        for (k, oid, req) in live {
            if self.pos_index(position_id).is_none_or(|i| !self.st.positions[i].p.is_open()) {
                return outs;
            }
            let w = want_of(k).min(self.free_to_sell(&market, product, Some(&oid)));
            if w == 0 {
                let _ = self.broker.cancel_order(&oid);
                self.mark();
                continue;
            }
            kept.push(k);
            if req.qty == w && req.trigger == Some(trigger) && req.price == Some(limit) {
                continue;
            }
            match self.broker.modify_order(&oid, OrderModify { qty: Some(w), kind: None, price: Some(limit), trigger: Some(trigger) }) {
                Ok(st) => {
                    self.mark();
                    if st.status == OrderStatus::Filled {
                        outs.extend(self.fill_of_state(env, &st));
                    }
                }
                Err(_) => {
                    // Cancel, then place afresh below: one stop for the rung either way.
                    let _ = self.broker.cancel_order(&oid);
                    self.mark();
                    kept.pop();
                }
            }
        }
        for &(k, w) in want.iter().filter(|(k, _)| !kept.contains(k)) {
            let Some(idx) = self.pos_index(position_id).filter(|&i| self.st.positions[i].p.is_open() && self.st.positions[i].p.exit.is_none()) else { break };
            if self.free_to_sell(&market, product, None) < w {
                // Shares on other sell orders: reconciled, never an oversell.
                outs.extend(self.reconcile_stop(env, idx, Some(k), w, trigger, limit));
                continue;
            }
            let (st, more) = self.place_sell_for(env, idx, OrderRole::Stop, Some(k), OrderKind::Sl, w, limit, Some(trigger));
            outs.extend(more);
            if st.status == OrderStatus::Rejected {
                if st.message.as_deref().is_some_and(|m| m.contains("already on sell orders")) {
                    outs.extend(self.reconcile_stop(env, idx, Some(k), w, trigger, limit));
                } else {
                    // Not protected as asked: the whole position goes (its exit cancels every rung's stop).
                    tracing::warn!("trade: the paper broker refused a leg's stop; exiting the position");
                    outs.push(self.st.positions[idx].p.exit(ExitReason::Stop, env.now, &s));
                    break;
                }
            }
        }
        let after = self.rung_stop_orders(position_id);
        if after != before
            && let Some(i) = self.pos_index(position_id)
        {
            let held = self.st.positions[i].p.qty;
            let stops: Vec<Value> = after.iter().map(|(k, id, q, _)| json!({ "rung": k, "qty": q, "orderId": id })).collect();
            self.journal_value(env, json!({ "type": "rungStops", "ts": env.now, "market": market, "positionId": position_id, "trigger": trigger, "limit": limit, "heldQty": held, "stopQty": after.iter().map(|x| x.2).sum::<u32>(), "stops": stops }));
        }
        outs
    }

    /// A position's rung stops working at the paper broker: (rung, order id, qty, trigger), by rung.
    fn rung_stop_orders(&self, position_id: &str) -> Vec<(u32, String, u32, f64)> {
        let mut v: Vec<(u32, String, u32, f64)> = self
            .orders_of(position_id, &[OrderRole::Stop])
            .into_iter()
            .filter_map(|id| {
                let k = self.st.orders.get(&id)?.rung?;
                let st = self.broker.order(&OrderId(id.clone())).ok().filter(|st| is_open(st.status))?;
                Some((k, id, st.request.qty, st.request.trigger.unwrap_or_default()))
            })
            .collect();
        v.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        v
    }

    /// A ladder's rungs not filled yet, cancelled now (`why` journalled with
    /// `ladderCancelled`); a rung that filled before it could go joins the
    /// position (answered as outcomes).
    fn end_unfilled_rungs(&mut self, env: &Env, pos_id: &str, why: &str) -> Vec<Outcome> {
        let Some(l) = self.st.ladders.iter().position(|l| l.id == pos_id) else { return Vec::new() };
        let working: Vec<(usize, String)> = self.st.ladders[l].rungs.iter().enumerate().filter(|(_, r)| r.status == EntryStatus::Working).filter_map(|(k, r)| Some((k, r.order_id.clone()?))).collect();
        if working.is_empty() {
            return Vec::new();
        }
        let mut outs = Vec::new();
        let mut cancelled = 0;
        for (k, id) in working {
            let oid = OrderId(id.clone());
            match self.broker.order(&oid) {
                Ok(st) if st.status == OrderStatus::Filled => outs.extend(self.fill_of_state(env, &st)),
                Ok(st) if is_open(st.status) => {
                    if self.broker.cancel_order(&oid).is_ok() {
                        self.st.ladders[l].rungs[k].status = EntryStatus::Cancelled;
                        self.st.pending.retain(|e| e.order_id != id);
                        cancelled += 1;
                    }
                }
                _ => {
                    self.st.ladders[l].rungs[k].status = EntryStatus::Cancelled;
                    self.st.pending.retain(|e| e.order_id != id);
                }
            }
        }
        let b = &self.st.ladders[l];
        let filled: u32 = b.rungs.iter().filter(|r| r.status == EntryStatus::Filled).map(|r| r.qty).sum();
        let v = json!({ "type": "ladderCancelled", "ts": env.now, "market": b.market, "ladderId": b.id, "cancelled": cancelled, "filledQty": filled, "reason": why });
        self.journal_value(env, v);
        self.mark();
        outs
    }

    /// A stop refused because the position's shares are on other sell
    /// orders: stop orders at the paper broker that no open position of ours
    /// holds (left from before a restart) are cancelled, and the stop goes in
    /// for what is free. Never an exit; journalled (`stopReconciled`).
    fn reconcile_stop(&mut self, env: &Env, idx: usize, rung: Option<u32>, qty: u32, trigger: f64, limit: f64) -> Vec<Outcome> {
        let (market, id) = (self.st.positions[idx].p.market.clone(), self.st.positions[idx].p.id.clone());
        let product = bproduct(self.st.positions[idx].p.product);
        let ours: BTreeSet<String> = self.st.orders.iter().filter(|(_, r)| r.pos_id.as_ref().and_then(|p| self.pos_index(p)).is_some_and(|i| self.st.positions[i].p.is_open())).map(|(k, _)| k.clone()).collect();
        let mut cancelled = 0;
        for o in self.broker.open_orders() {
            let r = &o.request;
            if r.market == market && r.product == product && r.side == Side::Sell && matches!(r.kind, OrderKind::Sl | OrderKind::SlM) && !ours.contains(&o.id.0) && self.broker.cancel_order(&o.id).is_ok() {
                self.st.orders.remove(&o.id.0);
                cancelled += 1;
            }
        }
        let free = (self.held(&market, product) - self.resting_sells(&market, product)).max(0) as u32;
        let q = qty.min(free);
        let mut outs = Vec::new();
        let mut placed = 0;
        if q > 0 {
            let (st, more) = self.place_sell_for(env, idx, OrderRole::Stop, rung, OrderKind::Sl, q, limit, Some(trigger));
            outs.extend(more);
            if st.status != OrderStatus::Rejected {
                placed = q;
            }
        }
        tracing::warn!(cancelled, short = placed < qty, "trade: a stop was refused for shares on other sell orders; reconciled with the paper broker");
        let mut v = json!({ "type": "stopReconciled", "ts": env.now, "market": market, "positionId": id, "wanted": qty, "placed": placed, "orphansCancelled": cancelled });
        if let Some(k) = rung {
            v["rung"] = json!(k);
        }
        self.journal_value(env, v);
        self.mark();
        outs
    }

    /// A stock's MTF leverage: the MTF list's, else the paper account's
    /// default; `None` when it is not MTF-eligible.
    fn mtf_leverage(&self, market: &str) -> Option<f64> {
        let lev = self.daily.get(market).and_then(|d| d.mtf)?;
        Some(lev.unwrap_or(self.broker.config().mtf_default_leverage).max(1.0))
    }

    /// The carry ([`Action::SwitchToMtf`]): a real broker cannot convert MIS
    /// to MTF (Dhan's Convert Position has no MTF), so the paper account does
    /// what the live one will: the position's intraday orders go, its
    /// `sell_qty` intraday shares are sold at market and `keep_qty` bought
    /// back at market as MTF, each a paper order with the market-order
    /// slippage; [`Position::switched_to_mtf`] takes the two fills (one trade,
    /// the switch's cost in its P&L, the overnight stop placed for the MTF
    /// shares). Checked first: MTF eligibility, margin for the buy back after
    /// the sale frees the intraday margin, and the MTF cap. A carry that
    /// cannot be done squares off instead (journal `carryFailed`). The two
    /// orders are tagged `{id}:carry-sell:{n}` / `{id}:carry-buy:{n}` and
    /// handled here, not as fills of a role.
    fn switch_to_mtf(&mut self, env: &Env, position_id: &str, sell_qty: u32, keep_qty: u32, stop: f64) -> Vec<Outcome> {
        let s = self.settings.clone();
        let Some(idx) = self.pos_index(position_id) else { return Vec::new() };
        let market = self.st.positions[idx].p.market.clone();
        let fail = |me: &mut Self, why: String, outs: &mut Vec<Outcome>| {
            // The reason (amounts in it) goes to the journal only: logs carry kinds.
            tracing::warn!("trade: the carry to MTF failed; squaring off");
            me.journal_value(env, json!({ "type": "carryFailed", "ts": env.now, "market": market, "positionId": position_id, "reason": why }));
            if let Some(i) = me.pos_index(position_id) {
                let out = me.st.positions[i].p.exit(ExitReason::SquareOff, env.now, &s);
                outs.push(out);
            }
        };
        let mut outs = Vec::new();
        let Some(mtf_lev) = self.mtf_leverage(&market) else {
            fail(self, "Not MTF-eligible: it cannot be carried".into(), &mut outs);
            return outs;
        };
        let (held, last, avg) = {
            let p = &self.st.positions[idx].p;
            let avg = self.broker.positions_detail().into_iter().find(|b| b.market == market && b.product == BProduct::Intraday).map_or(p.entry, |b| b.avg_price);
            (self.held(&market, BProduct::Intraday).max(0) as u32, env.last(&market).unwrap_or(p.ltp), avg)
        };
        let sell = sell_qty.min(self.st.positions[idx].p.qty).min(held);
        let keep = keep_qty.min(sell);
        if keep == 0 {
            fail(self, format!("{held} intraday shares held, {sell_qty} to carry"), &mut outs);
            return outs;
        }
        let cfg = self.broker.config().clone();
        let slip = cfg.slippage_bps / 10_000.0;
        let need = keep as f64 * last * (1.0 + slip) / mtf_lev;
        let freed = sell as f64 * avg / cfg.mis_leverage.max(1.0);
        let available = self.broker.account().available;
        if need > available + freed + 1e-6 {
            fail(self, format!("MTF margin {need:.2} more than the {:.2} available after the sale", available + freed), &mut outs);
            return outs;
        }
        let mut others = self.book_positions(env);
        others.retain(|p| p.market != market || p.product == Product::Mtf);
        if !risk::mtf_room(&s, &others, keep as f64 * last) {
            fail(self, format!("MTF value would pass {}× capital", s.mtf_max_capital_x), &mut outs);
            return outs;
        }
        // Its intraday orders would sell the shares twice: they go first (a fill they had counts).
        outs.extend(self.cancel_orders(env, position_id, &[OrderRole::Stop, OrderRole::Partial, OrderRole::Exit]));
        let Some(idx) = self.pos_index(position_id).filter(|&i| self.st.positions[i].p.is_open()) else { return outs };
        let sell = sell.min(self.st.positions[idx].p.qty);
        let keep = keep.min(sell);
        if let Some(l) = self.daily.get(&market).and_then(|d| d.mtf).flatten() {
            self.broker.set_mtf_leverage(&market, l);
        }
        let leg = |me: &mut Self, side: Side, qty: u32, product: BProduct, name: &str| {
            let pos = &mut me.st.positions[idx];
            pos.n += 1;
            let tag = format!("{}:{name}:{}", pos.p.id, pos.n);
            let st = me.broker.place_order(OrderRequest { market: market.clone(), side, qty, kind: OrderKind::Market, product, price: None, trigger: None, tag });
            me.mark();
            if st.status == OrderStatus::Filled {
                me.st.handled.insert(st.id.0.clone());
            }
            st
        };
        let sold = leg(self, Side::Sell, sell, BProduct::Intraday, "carry-sell");
        if sold.status != OrderStatus::Filled {
            if is_open(sold.status) {
                let _ = self.broker.cancel_order(&sold.id);
            }
            fail(self, format!("The paper broker did not fill the sale: {}", sold.message.unwrap_or_default()), &mut outs);
            return outs;
        }
        let sell_price = sold.avg_price.unwrap_or(last);
        let bought = leg(self, Side::Buy, keep, BProduct::Mtf, "carry-buy");
        if bought.status != OrderStatus::Filled {
            if is_open(bought.status) {
                let _ = self.broker.cancel_order(&bought.id);
            }
            // The shares are sold: the position ends there, squared off at the sale's price.
            self.journal_value(env, json!({ "type": "carryFailed", "ts": env.now, "market": market, "positionId": position_id, "reason": format!("The MTF buy back was refused after the sale: {}", bought.message.unwrap_or_default()) }));
            let p = &mut self.st.positions[idx].p;
            let mut out = p.exit(ExitReason::SquareOff, env.now, &s);
            out.actions.clear();
            let fill = p.on_fill(OrderRole::Exit, sold.filled_qty, sell_price, sold.updated_ms);
            out.events.extend(fill.events);
            out.realised += fill.realised;
            if !self.st.positions[idx].p.is_open() {
                self.closed(env, idx);
            }
            outs.push(out);
            return outs;
        }
        let buy_price = bought.avg_price.unwrap_or(last);
        let out = self.st.positions[idx].p.switched_to_mtf(sold.filled_qty, sell_price, bought.filled_qty, buy_price, stop, env.now, &s);
        if !self.st.positions[idx].p.manual {
            let it = self.item(&market);
            it.reason = Some(format!("Carried to MTF: {} shares", bought.filled_qty));
        }
        outs.push(out);
        outs
    }

    // ------------------------------------------------------------ fills

    /// A filled order's fill, handled once.
    fn fill_of_state(&mut self, env: &Env, st: &OrderState) -> Vec<Outcome> {
        let price = st.avg_price.unwrap_or(0.0);
        self.fill(env, &st.id.0, &st.request.market, st.request.side, st.request.product, st.filled_qty, price, st.updated_ms)
    }

    #[allow(clippy::too_many_arguments)]
    fn fill(&mut self, env: &Env, order_id: &str, market: &str, side: Side, product: BProduct, qty: u32, price: f64, ts: i64) -> Vec<Outcome> {
        if !self.st.handled.insert(order_id.to_string()) {
            return Vec::new();
        }
        self.mark();
        let Some(r) = self.st.orders.get(order_id).cloned() else {
            // Not ours (the broker's own square-off): journalled as it is.
            self.journal_value(env, json!({ "type": "paperFill", "ts": ts, "market": market, "orderId": order_id, "side": if side == Side::Buy { "buy" } else { "sell" }, "qty": qty, "price": price, "product": product }));
            return Vec::new();
        };
        let (Some(pos_id), Some(role)) = (r.pos_id.clone(), r.role) else {
            // An unmanaged sale's P&L counts in the day's risk book all the same.
            let realised = (side == Side::Sell).then(|| self.pre_avg.get(&(market.to_string(), product)).copied()).flatten().filter(|a| *a > 0.0).map(|a| money((price - a) * qty as f64));
            if let Some(r) = realised {
                self.st.risk.add_realised(r);
            }
            self.journal_value(env, json!({ "type": "paperFill", "ts": ts, "market": market, "orderId": order_id, "side": if side == Side::Buy { "buy" } else { "sell" }, "qty": qty, "price": price, "product": product, "manual": true, "realised": realised }));
            return Vec::new();
        };
        if role == OrderRole::Entry {
            return self.entry_filled(env, order_id, &pos_id, qty, price, ts);
        }
        let Some(idx) = self.pos_index(&pos_id) else { return Vec::new() };
        let laddered = !self.st.positions[idx].rungs.is_empty();
        if laddered && role == OrderRole::Stop {
            // A rung's own stop: that rung's shares, and only those, are sold.
            let q = qty.min(self.st.positions[idx].p.qty);
            rung_stops::sold_by_stop(&mut self.st.positions[idx].rungs, r.rung.unwrap_or(0), q);
        }
        let out = self.st.positions[idx].p.on_fill(role, qty, price, ts);
        if laddered {
            // Any other sale comes off the latest rung's shares first.
            let held = self.st.positions[idx].p.qty;
            rung_stops::fit(&mut self.st.positions[idx].rungs, held);
        }
        if !self.st.positions[idx].p.is_open() {
            self.closed(env, idx);
            return vec![out];
        }
        let mut outs = vec![out];
        if laddered && role == OrderRole::Stop {
            let p = &mut self.st.positions[idx].p;
            // The other rungs' stops still work: a price back over the stop is managed as before.
            if p.exit.is_none() && p.ltp > p.stop + 1e-9 {
                p.stop_triggered = false;
            }
            let (market, held) = (p.market.clone(), p.qty);
            self.journal_value(env, json!({ "type": "rungStopFilled", "ts": ts, "market": market, "positionId": pos_id, "rung": r.rung, "qty": qty, "price": price, "heldQty": held }));
            // The price is at the stop, under every rung still unfilled: those rungs go.
            outs.extend(self.end_unfilled_rungs(env, &pos_id, "A leg's stop filled"));
        }
        outs
    }

    /// An entry fill: the position opens and its stop goes in. A ladder's
    /// later rung joins the position: its stop then covers those shares too.
    fn entry_filled(&mut self, env: &Env, order_id: &str, pos_id: &str, qty: u32, price: f64, ts: i64) -> Vec<Outcome> {
        let Some(at) = self.st.pending.iter().position(|e| e.order_id == order_id).or_else(|| self.st.pending.iter().position(|e| e.pos_id == pos_id && e.rung.is_none())) else { return Vec::new() };
        let mut e = self.st.pending.remove(at);
        let s = self.settings.clone();
        // A ladder's first rung: the position's first rung lot (one stop order per filled rung).
        let mut rungs = Vec::new();
        let mut of_ladder = None;
        // A ladder's later rung counts as no new entry of the stock's.
        let mut new_entry = true;
        if let (Some(k), Some(lid)) = (e.rung, e.ladder.clone()) {
            // An independent rung: a position of its own, with its own stop and target, below.
            if let Some(b) = self.st.ladders.iter_mut().find(|b| b.id == lid) {
                new_entry = !b.rungs.iter().any(|r| r.status == EntryStatus::Filled);
                if let Some(r) = b.rungs.get_mut(k as usize - 1) {
                    r.status = EntryStatus::Filled;
                    r.fill_price = Some(price);
                    r.position_id = Some(e.pos_id.clone());
                }
            }
            self.journal_value(env, json!({ "type": "ladderRung", "ts": ts, "market": e.market, "ladderId": lid, "positionId": e.pos_id, "rung": k, "qty": qty, "price": price, "heldQty": qty, "avg": price, "stop": e.plan.stop, "target": e.target }));
            of_ladder = Some(RungOf { ladder: lid, rung: k });
        } else if let Some(k) = e.rung {
            let open = self.pos_index(&e.pos_id).filter(|&i| self.st.positions[i].p.is_open());
            if let Some(b) = self.st.ladders.iter_mut().find(|b| b.id == e.pos_id)
                && let Some(r) = b.rungs.get_mut(k as usize - 1)
            {
                r.status = EntryStatus::Filled;
                r.fill_price = Some(price);
            }
            if let Some(idx) = open {
                // The shares join the position: their own stop goes in (an exit working takes them too).
                if !self.st.positions[idx].rungs.is_empty() {
                    rung_stops::add_fill(&mut self.st.positions[idx].rungs, k, qty);
                }
                let out = self.st.positions[idx].p.add_entry_exiting(qty, price, ts);
                let p = &self.st.positions[idx].p;
                self.journal_value(env, json!({ "type": "ladderRung", "ts": ts, "market": p.market, "ladderId": e.pos_id, "positionId": p.id, "rung": k, "qty": qty, "price": price, "heldQty": p.qty, "avg": p.entry, "stop": p.stop }));
                self.mark();
                return vec![out];
            }
            if self.pos_index(&e.pos_id).is_some() {
                // The ladder's position already closed: these shares are a position of their own, on the same stop.
                e.pos_id = format!("{}-{k}", e.pos_id);
            } else {
                rungs.push(RungLot { rung: k, filled: qty, held: qty });
            }
            self.journal_value(env, json!({ "type": "ladderRung", "ts": ts, "market": e.market, "ladderId": pos_id, "positionId": e.pos_id, "rung": k, "qty": qty, "price": price, "heldQty": qty, "avg": price, "stop": e.plan.stop }));
        }
        // A manual order's position keeps the owner's stop and exits only as asked; the rules' own are the rulebook's.
        let (mut p, out) = if e.manual { Position::open_manual(e.pos_id.clone(), e.market.clone(), &e.plan, qty, price, ts, &s) } else { Position::open(e.pos_id.clone(), e.market.clone(), &e.plan, qty, price, ts, &s) };
        // The stop goes in with the position's product (the pushed `Pos`'s, below).
        if e.mtf {
            p.product = Product::Mtf;
            p.carried = true;
        }
        p.target = e.target;
        let mut trail = Trail5m::new(s.trail_ema);
        let today = env.today();
        let mut seed: Vec<Candle> = self.daily.get(&e.market).map(|d| d.recent_5m.clone()).unwrap_or_default();
        if let Some((bars, _)) = env.hub.and_then(|h| h.bars(&e.market, ChartTimeframe::M5)) {
            seed.extend(bars.into_iter().filter(|c| IstDate::of_ms(c.open_time) == today && c.open_time + 5 * MINUTE <= env.now));
        }
        for c in &seed {
            trail.update(c, s.trail_atr_mult);
        }
        let mut outs = vec![out];
        if let Some(plan) = e.exit_plan {
            outs.push(p.attach_plan(plan, &seed, ts, &s));
        }
        self.st.positions.push(Pos { p, product: e.product, entry_no: e.entry_no, plan: e.plan.clone(), trail, session_day: Some(today), day_low: None, n: 1, rungs, ladder: of_ladder });
        // A manual buy (a single order, a breakout, a ladder's rung) is the owner's, not the Trade Plan's:
        // the plan item's entries, status and re-entry are left as they are.
        if !e.manual {
            let it = self.item(&e.market);
            if new_entry {
                it.entries += 1;
            }
            it.status = ItemStatus::InTrade;
            it.reason = Some(format!("Bought {qty} at {price:.2}"));
        }
        self.mark();
        outs
    }

    /// A position closed: its leftover orders go, and its plan item learns how.
    fn closed(&mut self, env: &Env, idx: usize) {
        let id = self.st.positions[idx].p.id.clone();
        let market = self.st.positions[idx].p.market.clone();
        let reason = self.st.positions[idx].p.exit_reason;
        // A ladder's position closed: its unfilled rungs go with it (the trade is over).
        let roles: &[OrderRole] = if self.is_ladder(&id) { &[OrderRole::Stop, OrderRole::Partial, OrderRole::Exit, OrderRole::Entry] } else { &[OrderRole::Stop, OrderRole::Partial, OrderRole::Exit] };
        for oid in self.orders_of(&id, roles) {
            let oid = OrderId(oid);
            if self.broker.order(&oid).is_ok_and(|st| is_open(st.status)) {
                let _ = self.broker.cancel_order(&oid);
            }
        }
        // A stop hit at any level (breakeven too) allows the re-entry; the trail and the target do not.
        let stopped = reason.is_some_and(ExitReason::is_stop_out);
        if self.st.positions[idx].p.manual || (self.st.positions[idx].ladder.is_some() && self.open_in(&market)) {
            // The owner's own position: the plan item is not told. Or another rung of the ladder (or another position of the stock) is still on.
            self.mark();
            return;
        }
        let it = self.item(&market);
        it.last_stopped_out = stopped;
        it.status = ItemStatus::Waiting;
        it.reason = Some(format!("Closed: {}", reason.map(|r| serde_json::to_value(r).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()).unwrap_or_default()));
        let _ = env;
        self.mark();
    }

    // ------------------------------------------------------------ entries

    /// Whether `pos_id` is a ladder's position.
    fn is_ladder(&self, pos_id: &str) -> bool {
        self.st.ladders.iter().any(|l| l.id == pos_id)
    }

    /// A ladder's rungs as entry orders of one position `pos_id` (each its
    /// own `OrderPlan` at its price and shares, all on `plan`'s stop). The
    /// stop goes in at the first fill for that rung's shares and grows by
    /// each later rung's: it only ever covers shares held.
    #[allow(clippy::too_many_arguments)]
    fn place_ladder(&mut self, env: &Env, pos_id: &str, market: &str, plan: &OrderPlan, l: &ladder::Ladder, mtf: bool, entry_no: u32, exit_plan: Option<ExitPlan>, spec: Option<&EntrySpec>) -> Result<Placed, String> {
        let need = plan.margin;
        let available = self.broker.account().available;
        if need > available + 1e-6 {
            return Err(format!("Margin {need:.2} for every leg is more than the {available:.2} available"));
        }
        let distribution = match spec {
            Some(EntrySpec::Ladder { distribution, .. }) => *distribution,
            _ => Distribution::Equal,
        };
        let rungs = l.rungs.iter().map(|r| LadderRung { price: r.price, qty: r.qty, order_id: None, status: EntryStatus::Working, fill_price: None, stop: None, target: None, position_id: None }).collect();
        self.st.ladders.push(LadderBook { id: pos_id.to_string(), market: market.to_string(), stop: plan.stop, distribution, rungs, created: env.now, warnings: l.warnings.clone(), independent: false });
        self.journal_value(env, json!({ "type": "ladderPlaced", "ts": env.now, "market": market, "ladderId": pos_id, "stop": plan.stop, "avg": l.avg, "qty": l.qty(), "distribution": distribution, "rungs": l.rungs }));
        let lev = if plan.notional > 0.0 { plan.notional / plan.margin.max(1e-9) } else { 1.0 };
        let mut first = None;
        let mut outs = Vec::new();
        for (i, r) in l.rungs.iter().enumerate() {
            let k = i as u32 + 1;
            let risk_rs = (r.price - plan.stop) * r.qty as f64;
            let notional = r.price * r.qty as f64;
            let rung = OrderPlan { qty: r.qty, entry_limit: r.price, risk_per_share: r.price - plan.stop, risk_rs, risk_pct: risk_rs / self.settings.capital * 100.0, notional, margin: notional / lev, ..plan.clone() };
            match self.place_entry(env, pos_id.to_string(), market, rung, OrderKind::Limit, None, ItemProduct::Auto, mtf, entry_no, None, "manual", exit_plan.clone(), EntryLink { rung: Some(k), ..EntryLink::default() }) {
                Ok((st, more)) => {
                    if let Some(b) = self.st.ladders.iter_mut().find(|b| b.id == pos_id) {
                        b.rungs[i].order_id = Some(st.id.0.clone());
                    }
                    outs.extend(more);
                    first.get_or_insert(st);
                }
                Err(why) => {
                    // The rungs placed go again: no half ladder left working.
                    for id in self.orders_of(pos_id, &[OrderRole::Entry]) {
                        let oid = OrderId(id);
                        if self.broker.order(&oid).is_ok_and(|st| is_open(st.status)) {
                            let _ = self.broker.cancel_order(&oid);
                        }
                    }
                    if let Some(b) = self.st.ladders.iter_mut().find(|b| b.id == pos_id) {
                        for r in b.rungs.iter_mut().filter(|r| r.status == EntryStatus::Working) {
                            r.status = EntryStatus::Cancelled;
                        }
                    }
                    self.mark();
                    return self.ladder_refused(pos_id, k, why, first, outs);
                }
            }
        }
        Ok((first.expect("a ladder has legs"), outs, None))
    }

    /// Rung `k` of ladder `id` refused after the rungs above it were placed
    /// (their working orders already cancelled): with no rung filled, nothing
    /// is left and the refusal stands. A rung that filled as it was placed is
    /// kept and protected, its stop placed with the outcomes, and the ladder is
    /// answered as partial with a warning (a refusal would invite the same buy again).
    fn ladder_refused(&mut self, id: &str, k: u32, why: String, first: Option<OrderState>, outs: Vec<Outcome>) -> Result<Placed, String> {
        let filled: Vec<u32> = self.st.ladders.iter().find(|b| b.id == id).map(|b| b.rungs.iter().enumerate().filter(|(_, r)| r.status == EntryStatus::Filled).map(|(i, _)| i as u32 + 1).collect()).unwrap_or_default();
        match first {
            Some(st) if !filled.is_empty() => {
                let names = filled.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(", ");
                let rungs = if filled.len() == 1 { format!("Leg {names} filled as it was placed and keeps") } else { format!("Legs {names} filled as they were placed and keep") };
                Ok((st, outs, Some(format!("Leg {k} was refused ({why}). {rungs} its stop; the other legs were cancelled, so this ladder is partial"))))
            }
            _ => {
                self.st.ladders.retain(|b| b.id != id);
                Err(why)
            }
        }
    }

    /// A ladder of independent rungs (`ladder_id`): each rung a limit buy for
    /// a position of its own (`{ladder_id}-r{n}`), with its own stop and
    /// target (`exits`, from its limit price), placed with its stop order at
    /// its fill. A rung's stop or target sells only that rung's shares; the
    /// other rungs, filled or waiting, go on. Every rung is placed or none.
    #[allow(clippy::too_many_arguments)]
    fn place_rungs(&mut self, env: &Env, ladder_id: &str, market: &str, base: &OrderPlan, l: &ladder::Ladder, exits: &[RungExit], mtf: bool, entry_no: u32, distribution: Distribution) -> Result<Placed, String> {
        let need = base.margin;
        let available = self.broker.account().available;
        if need > available + 1e-6 {
            return Err(format!("Margin {need:.2} for every leg is more than the {available:.2} available"));
        }
        let s = self.settings.clone();
        let rungs = l.rungs.iter().zip(exits).map(|(r, e)| LadderRung { price: r.price, qty: r.qty, order_id: None, status: EntryStatus::Working, fill_price: None, stop: Some(e.stop), target: e.target, position_id: None }).collect();
        let lowest = exits.iter().map(|e| e.stop).fold(f64::INFINITY, f64::min);
        self.st.ladders.push(LadderBook { id: ladder_id.to_string(), market: market.to_string(), stop: lowest, distribution, rungs, created: env.now, warnings: l.warnings.clone(), independent: true });
        let each: Vec<Value> = l.rungs.iter().zip(exits).map(|(r, e)| json!({ "price": r.price, "qty": r.qty, "stop": e.stop, "target": e.target })).collect();
        self.journal_value(env, json!({ "type": "ladderPlaced", "ts": env.now, "market": market, "ladderId": ladder_id, "independent": true, "avg": l.avg, "qty": l.qty(), "riskRs": money(ladder::risk_each(l, exits)), "rungs": each }));
        let lev = if base.notional > 0.0 { base.notional / base.margin.max(1e-9) } else { 1.0 };
        let mut first = None;
        let mut outs = Vec::new();
        for (i, (r, e)) in l.rungs.iter().zip(exits).enumerate() {
            let k = i as u32 + 1;
            let risk_rs = (r.price - e.stop) * r.qty as f64;
            let notional = r.price * r.qty as f64;
            let plan = OrderPlan { qty: r.qty, entry_limit: r.price, stop: e.stop, sl_limit: sl_limit(&s, e.stop, base.tick), risk_per_share: r.price - e.stop, risk_rs, risk_pct: risk_rs / s.capital * 100.0, notional, margin: notional / lev, ..base.clone() };
            let link = EntryLink { rung: Some(k), ladder: Some(ladder_id.to_string()), target: e.target };
            match self.place_entry(env, format!("{ladder_id}-r{k}"), market, plan, OrderKind::Limit, None, ItemProduct::Auto, mtf, entry_no, None, "manual", None, link) {
                Ok((st, more)) => {
                    if let Some(b) = self.st.ladders.iter_mut().find(|b| b.id == ladder_id) {
                        b.rungs[i].order_id = Some(st.id.0.clone());
                    }
                    outs.extend(more);
                    first.get_or_insert(st);
                }
                Err(why) => {
                    // The rungs placed go again: no half ladder left working.
                    let placed: Vec<String> = self.st.ladders.iter().find(|b| b.id == ladder_id).map(|b| b.rungs.iter().filter(|r| r.status == EntryStatus::Working).filter_map(|r| r.order_id.clone()).collect()).unwrap_or_default();
                    for id in placed {
                        let oid = OrderId(id.clone());
                        if self.broker.order(&oid).is_ok_and(|st| is_open(st.status)) {
                            let _ = self.broker.cancel_order(&oid);
                        }
                        self.st.pending.retain(|p| p.order_id != id);
                    }
                    if let Some(b) = self.st.ladders.iter_mut().find(|b| b.id == ladder_id) {
                        for r in b.rungs.iter_mut().filter(|r| r.status == EntryStatus::Working) {
                            r.status = EntryStatus::Cancelled;
                        }
                    }
                    self.mark();
                    return self.ladder_refused(ladder_id, k, why, first, outs);
                }
            }
        }
        Ok((first.expect("a ladder has legs"), outs, None))
    }

    /// A breakout kept: armed (its 5-min close awaited) or working as `order_id`.
    #[allow(clippy::too_many_arguments)]
    fn add_breakout(&mut self, env: &Env, order: ManualOrder, level: f64, buffer: f64, on: BreakoutOn, validity: EntryValidity, order_id: Option<String>, position_id: Option<String>) -> String {
        self.st.seq += 1;
        let id = format!("b{}-{}-{}", super::store::ymd(env.today()), symbol(&order.market), self.st.seq);
        let status = if order_id.is_some() { EntryStatus::Working } else { EntryStatus::Armed };
        if let Some(oid) = &order_id
            && let Some(e) = self.st.pending.iter_mut().find(|e| &e.order_id == oid)
        {
            e.breakout = Some(id.clone());
        }
        self.journal_value(env, json!({ "type": "breakoutArmed", "ts": env.now, "market": order.market, "breakoutId": id, "on": on, "level": level, "limit": order.price, "validity": validity, "qty": order.qty, "stop": order.stop, "product": order.product, "orderId": order_id }));
        self.st.breakouts.push(Breakout { id: id.clone(), market: order.market.clone(), level, buffer, on, validity, order, created: env.now, status, order_id, position_id, reason: None });
        self.mark();
        id
    }

    /// Breakouts and ladders brought in line with the paper broker: a
    /// working order filled or ended (until cancelled: armed again for the
    /// next session), each rung's order filled or gone.
    fn entries_sweep(&mut self, env: &Env) {
        for i in 0..self.st.breakouts.len() {
            let b = &self.st.breakouts[i];
            if b.status != EntryStatus::Working {
                continue;
            }
            let st = b.order_id.as_ref().and_then(|id| self.broker.order(&OrderId(id.clone())).ok());
            let (filled, open) = st.as_ref().map_or((false, false), |st| (st.status == OrderStatus::Filled, is_open(st.status)));
            if open {
                continue;
            }
            let b = &mut self.st.breakouts[i];
            if filled {
                b.status = EntryStatus::Filled;
            } else if b.validity == EntryValidity::Gtc {
                // Until cancelled: placed again (touch) or watched again (close) next session.
                b.status = EntryStatus::Armed;
                b.order_id = None;
                b.position_id = None;
            } else {
                b.status = EntryStatus::Ended;
                b.reason = Some("Its order ended unfilled".into());
            }
            let v = json!({ "type": "breakoutDone", "ts": env.now, "market": b.market, "breakoutId": b.id, "status": b.status, "reason": b.reason });
            self.journal_value(env, v);
            self.mark();
        }
        let mut changed = false;
        for l in 0..self.st.ladders.len() {
            for k in 0..self.st.ladders[l].rungs.len() {
                let r = &self.st.ladders[l].rungs[k];
                if r.status != EntryStatus::Working {
                    continue;
                }
                let st = r.order_id.as_ref().and_then(|id| self.broker.order(&OrderId(id.clone())).ok());
                if st.as_ref().is_some_and(|st| is_open(st.status) || st.status == OrderStatus::Filled) {
                    continue;
                }
                self.st.ladders[l].rungs[k].status = EntryStatus::Cancelled;
                changed = true;
            }
        }
        if changed {
            self.mark();
        }
    }

    /// Breakouts that end now (`why`): those `which` picks, armed or working (their orders cancelled).
    fn end_breakouts(&mut self, env: &Env, why: &str, which: impl Fn(&Breakout) -> bool) {
        for i in 0..self.st.breakouts.len() {
            let b = &self.st.breakouts[i];
            if !matches!(b.status, EntryStatus::Armed | EntryStatus::Working) || !which(b) {
                continue;
            }
            if let Some(id) = b.order_id.clone() {
                let oid = OrderId(id);
                if self.broker.order(&oid).is_ok_and(|st| is_open(st.status)) {
                    let _ = self.broker.cancel_order(&oid);
                }
            }
            let b = &mut self.st.breakouts[i];
            b.status = EntryStatus::Ended;
            b.reason = Some(why.to_string());
            let v = json!({ "type": "breakoutDone", "ts": env.now, "market": b.market, "breakoutId": b.id, "status": b.status, "reason": why });
            self.journal_value(env, v);
            self.mark();
        }
    }

    /// Places an entry buy for a new position `pos_id`.
    #[allow(clippy::too_many_arguments)]
    fn place_entry(&mut self, env: &Env, pos_id: String, market: &str, plan: OrderPlan, kind: OrderKind, trigger: Option<f64>, product: ItemProduct, mtf: bool, entry_no: u32, expires: Option<i64>, origin: &str, exit_plan: Option<ExitPlan>, link: EntryLink) -> Result<(OrderState, Vec<Outcome>), String> {
        let rung = link.rung;
        let price = match kind {
            OrderKind::Limit | OrderKind::Sl => Some(plan.entry_limit),
            _ => None,
        };
        if mtf && let Some(l) = self.daily.get(market).and_then(|d| d.mtf).flatten() {
            // Its margin at the MTF list's leverage for the stock.
            self.broker.set_mtf_leverage(market, l);
        }
        let req = OrderRequest { market: market.to_string(), side: Side::Buy, qty: plan.qty, kind, product: if mtf { BProduct::Mtf } else { BProduct::Intraday }, price, trigger, tag: format!("{pos_id}:entry:{}", rung.unwrap_or(1)) };
        let st = self.broker.place_order(req);
        if st.status == OrderStatus::Rejected {
            return Err(format!("The paper broker refused the order: {}", st.message.clone().unwrap_or_default()));
        }
        self.st.orders.insert(st.id.0.clone(), OrderRef { market: market.to_string(), pos_id: Some(pos_id.clone()), role: Some(OrderRole::Entry), rung: None });
        // Where the entry came from, for the trade journal (journal/auto): before its fill's lines.
        let pdh = self.daily.get(market).and_then(|d| d.pdh);
        let rvol = self.st.items.get(market).and_then(|i| i.rvol);
        let mut line = json!({ "type": "entryOrder", "ts": env.now, "market": market, "positionId": pos_id, "origin": origin, "entryNo": entry_no, "qty": plan.qty, "limit": plan.entry_limit, "stop": plan.stop, "stopBasis": plan.stop_basis, "riskRs": plan.risk_rs, "riskPct": plan.risk_pct, "product": if mtf { "mtf" } else { "intraday" }, "pdh": pdh, "rvol": rvol });
        // Sized down by the market regime: which, how likely and by how much (the audit trail).
        if let Some(r) = &plan.regime {
            line["regime"] = json!(r);
        }
        self.journal_value(env, line);
        self.st.pending.push(PendingEntry { pos_id, market: market.to_string(), plan, order_id: st.id.0.clone(), placed: env.now, expires, product, mtf, entry_no, target: link.target, exit_plan, manual: origin == "manual", rung, ladder: link.ladder, breakout: None });
        self.mark();
        let outs = if st.status == OrderStatus::Filled { self.fill_of_state(env, &st) } else { Vec::new() };
        Ok((st, outs))
    }

    fn entry_input<'a>(&self, env: &Env, market: &'a str, last: f64, rvol: Option<f64>) -> EntryInput<'a> {
        let d = self.daily.get(market);
        let (day, _) = env.day(market);
        let it = self.st.items.get(market).cloned().unwrap_or_default();
        EntryInput {
            market,
            pdh: d.and_then(|d| d.pdh).unwrap_or(0.0),
            last,
            day_low: day.map_or(last, |c| c.low.min(last)),
            atr_daily: d.and_then(|d| d.atr),
            rvol,
            entries_today: it.entries,
            last_stopped_out: it.last_stopped_out,
            tick: env.tick(market),
        }
    }

    /// A ticket at its confirm: whether the rules still take it now, and its
    /// plan sized again at the price now ([`confirm_problem`], [`sizing::size`]).
    fn recheck(&mut self, env: &Env, t: &Ticket, mode: Mode) -> Result<OrderPlan, String> {
        if mode == Mode::Off {
            return Err("The mode is Off for this stock now".into());
        }
        if !env.clock.is_trading_day(env.today()) {
            return Err("Not a trading day".into());
        }
        if let Some(day) = self.daily.get(&t.market).and_then(|d| d.missing) {
            return Err(format!("No data for {day}"));
        }
        let last = env.last(&t.market).ok_or("No live price for this stock yet")?;
        let input = self.entry_input(env, &t.market, last, None);
        if let Some(why) = confirm_problem(&self.settings, &input, t.plan.stop, env.now) {
            return Err(why);
        }
        let funds = self.broker.account();
        let leverage = if t.mtf { self.mtf_leverage(&t.market).ok_or("No longer on the MTF list")? } else { self.broker.config().mis_leverage };
        let regime = self.regime_for_sizing(env);
        let sizing = SizingInput { last, day_low: input.day_low, atr_daily: input.atr_daily, tick: input.tick, available_margin: funds.available, leverage, regime };
        sizing::size(&self.settings, &sizing).map_err(|b| b.reason)
    }

    /// Whether the market's previous trading day's bar is missing: then it is
    /// `blocked` with the day named, and no entry is taken on older figures.
    fn no_data(&mut self, market: &str) -> bool {
        let Some(day) = self.daily.get(market).and_then(|d| d.missing) else { return false };
        self.set_status(market, ItemStatus::Blocked, Some(format!("No data for {day}: no entry until its daily bar is in")));
        true
    }

    /// How an entry of `product` in `market` is bought: as MTF (a swing
    /// item that is MTF-eligible: [`ItemProduct::entry_product`]) at the MTF
    /// list's leverage, else as MIS at the paper account's.
    fn entry_terms(&self, market: &str, product: ItemProduct) -> (bool, f64) {
        let lev = self.mtf_leverage(market);
        if product.entry_product(lev.is_some()) == Product::Mtf
            && let Some(l) = lev
        {
            return (true, l);
        }
        (false, self.broker.config().mis_leverage)
    }

    /// An MTF entry of `notional` more: within `mtfMaxCapitalX` × capital, or the reason it is not.
    fn mtf_cap_problem(&self, env: &Env, notional: f64) -> Option<tradoor_engine::Blocked> {
        let s = &self.settings;
        (!risk::mtf_room(s, &self.risk_positions(env), notional)).then(|| tradoor_engine::Blocked::new(tradoor_engine::BlockKind::MtfCap, format!("MTF value would pass {}× capital", s.mtf_max_capital_x)))
    }

    /// A signal: blocked, a ticket or (auto) an entry. A swing item that is
    /// MTF-eligible is bought as MTF from the start, sized at its MTF leverage
    /// and within the MTF cap.
    fn on_signal(&mut self, env: &Env, item: &PlanItem, sig: EntrySignal) {
        let market = item.market.clone();
        let mode = self.mode_of(env, item);
        if mode == Mode::Off {
            self.set_status(&market, ItemStatus::Skipped, Some(format!("{}: signal not taken ({})", off_word(item), sig.reason)));
            return;
        }
        let s = self.settings.clone();
        let tick = env.tick(&market);
        let funds = self.broker.account();
        let (mtf, leverage) = self.entry_terms(&market, item.product);
        let sizing = SizingInput::from_signal(&sig, tick, funds.available, leverage).with_regime(self.regime_for_sizing(env));
        let positions = self.risk_positions(env);
        let (mut res, mut events) = sizing::prepare_entry(&s, &sig, &sizing, &mut self.st.risk, &positions, env.now);
        if mtf
            && let Ok(plan) = &res
            && let Some(b) = self.mtf_cap_problem(env, plan.notional)
        {
            events.pop();
            events.push(JournalEvent::Blocked { ts: env.now, market: market.clone(), kind: b.kind, reason: b.reason.clone() });
            res = Err(b);
        }
        for ev in &events {
            self.journal(env, ev);
        }
        self.mark();
        match res {
            Err(b) => self.set_status(&market, ItemStatus::Blocked, Some(b.reason)),
            Ok(plan) if mode == Mode::Auto => {
                let id = self.next_id(env, &market);
                let expires = Some(entry_deadline(&s, env.now, s.ticket_ttl_sec as i64 * 1000));
                match self.place_entry(env, id, &market, plan, OrderKind::Limit, None, item.product, mtf, sig.entry_no, expires, "auto", None, EntryLink::default()) {
                    Ok((_, outs)) => {
                        if !self.open_in(&market) {
                            self.set_status(&market, ItemStatus::InTrade, Some(format!("Entry working{}: {}", if mtf { " (MTF)" } else { "" }, sig.reason)));
                        }
                        for o in outs {
                            self.apply(env, o);
                        }
                    }
                    Err(why) => self.set_status(&market, ItemStatus::Blocked, Some(why)),
                }
            }
            Ok(plan) => {
                self.st.seq += 1;
                let id = format!("t{}-{}", super::store::ymd(env.today()), self.st.seq);
                self.st.tickets.push(Ticket { id, market: market.clone(), plan, rvol: sig.rvol, reason: sig.reason.clone(), created: env.now, expires: env.now + s.ticket_ttl_sec as i64 * 1000, entry_no: sig.entry_no, product: item.product, mtf });
                self.set_status(&market, ItemStatus::Ticket, Some(sig.reason));
            }
        }
    }

    // ------------------------------------------------------------ ticks and bars

    /// A tick; false when the market is none of the service's (nothing done).
    fn on_tick(&mut self, env: &Env, market: &str, price: f64, ts: i64) -> bool {
        if !(price.is_finite() && price > 0.0) {
            return false;
        }
        // TC-12: no order is filled, no stop judged and no entry weighed on a print before
        // the session's open (the pre-open auction's): a carried MTF position meets the new
        // day at the open (`on_session_open`'s gap rule, today's stop). LiveHub's aggregator
        // already keeps such ticks out (bars.rs `OutsideSession`); this holds whatever the source.
        if env.clock.session_open_ms(env.today()).is_some_and(|o| ts < o) {
            return false;
        }
        let ours = self.st.orders.values().any(|r| r.market == market);
        let planned = self.plan.items.iter().position(|i| i.market == market);
        let positions: Vec<usize> = (0..self.st.positions.len()).filter(|&i| self.st.positions[i].p.is_open() && self.st.positions[i].p.market == market).collect();
        if !ours && planned.is_none() && positions.is_empty() {
            return false;
        }
        let s = self.settings.clone();
        self.note_avgs(Some(market));
        for f in self.broker.on_price(market, price, ts) {
            for o in self.fill(env, &f.order_id.0, &f.market, f.side, product_of(&self.broker, &f.order_id), f.qty, f.price, f.time_ms) {
                self.apply(env, o);
            }
        }
        let today = env.today();
        let open_ms = env.clock.session_open_ms(today);
        for idx in positions {
            let pos = &mut self.st.positions[idx];
            if !pos.p.is_open() {
                continue;
            }
            let out = if pos.session_day != Some(today) && open_ms.is_some_and(|o| ts >= o) {
                pos.session_day = Some(today);
                self.dirty = true;
                let pos = &mut self.st.positions[idx];
                if pos.p.product == Product::Mtf {
                    let prev_low = pos.day_low.map(|(_, l)| l).or_else(|| self.daily.get(market).and_then(|d| d.prev_low)).unwrap_or(0.0);
                    let pos = &mut self.st.positions[idx];
                    pos.p.on_session_open(price, prev_low, ts, &s)
                } else {
                    // An intraday position left from an earlier session (it had no price at
                    // the square-off): out at the first price of this one.
                    pos.p.exit = None;
                    pos.p.exit(ExitReason::SquareOff, ts, &s)
                }
            } else {
                pos.p.on_tick(price, ts, &s)
            };
            self.apply(env, out);
        }
        if let Some(i) = planned
            && !self.busy(market)
            && !self.no_data(market)
        {
            let item = self.plan.items[i].clone();
            let input = self.entry_input(env, market, price, None);
            let ev = entry::evaluate_tick(&s, &input, ts);
            let blocked = self.st.items.get(market).is_some_and(|it| it.status == ItemStatus::Blocked);
            if !blocked {
                let status = ev.item_status();
                let reason = ev.reason().to_string();
                let status = if self.mode_of(env, &item) == Mode::Off && status == ItemStatus::Armed { ItemStatus::Skipped } else { status };
                let reason = if status == ItemStatus::Skipped && ev.item_status() == ItemStatus::Armed { format!("{}: {reason}", off_word(&item)) } else { reason };
                self.set_status(market, status, Some(reason));
            }
        }
        true
    }

    /// A completed 5-min bar of `market`, with RVol at its close.
    fn on_bar5(&mut self, env: &Env, market: &str, bar: &Candle, rvol: Option<f64>) {
        let s = self.settings.clone();
        let closed_at = bar.open_time + 5 * MINUTE;
        // An exit plan counts the session's bars only (its time exit in bars sells in the session).
        let day = IstDate::of_ms(bar.open_time);
        let in_session = env.clock.session_open_ms(day).zip(env.clock.session_close_ms(day)).is_some_and(|(a, b)| bar.open_time >= a && closed_at <= b);
        for idx in 0..self.st.positions.len() {
            let pos = &mut self.st.positions[idx];
            if !pos.p.is_open() || pos.p.market != market || (!in_session && pos.p.exit_plan.is_some()) {
                continue;
            }
            let level = pos.trail.update(bar, s.trail_atr_mult);
            let out = pos.p.on_bar(bar, level, closed_at, &s);
            self.mark();
            self.apply(env, out);
        }
        let Some(i) = self.plan.items.iter().position(|i| i.market == market) else { return };
        if rvol.is_some() {
            self.item(market).rvol = rvol;
        }
        if self.busy(market) || self.no_data(market) {
            return;
        }
        let item = self.plan.items[i].clone();
        let last = env.last(market).unwrap_or(bar.close);
        let input = self.entry_input(env, market, last, rvol);
        match entry::evaluate_bar(&s, &input, bar) {
            EntryEval::Signal(sig) => self.on_signal(env, &item, sig),
            EntryEval::Status { status, reason } => {
                let status = if self.mode_of(env, &item) == Mode::Off && status == ItemStatus::Armed { ItemStatus::Skipped } else { status };
                self.set_status(market, status, Some(reason));
            }
        }
    }

    // ------------------------------------------------------------ the day

    /// Tickets and unfilled entries past their time; entries the broker ended.
    fn expire(&mut self, env: &Env) {
        let now = env.now;
        let gone: Vec<Ticket> = self.st.tickets.iter().filter(|t| t.expires <= now).cloned().collect();
        if !gone.is_empty() {
            self.st.tickets.retain(|t| t.expires > now);
            for t in gone {
                self.journal_value(env, json!({ "type": "ticketExpired", "ts": now, "market": t.market, "ticketId": t.id }));
                self.set_status(&t.market, ItemStatus::Armed, Some("The ticket expired unconfirmed".into()));
            }
            self.mark();
        }
        let pending = self.st.pending.clone();
        for e in pending {
            let oid = OrderId(e.order_id.clone());
            let st = self.broker.order(&oid).ok();
            if let Some(st) = &st
                && st.status == OrderStatus::Filled
            {
                for o in self.fill_of_state(env, st) {
                    self.apply(env, o);
                }
                continue;
            }
            let ended = st.as_ref().is_none_or(|st| !is_open(st.status));
            let late = e.expires.is_some_and(|x| x <= now);
            if ended || late {
                if !ended {
                    let _ = self.broker.cancel_order(&oid);
                }
                // By its order: a ladder's other rungs (the same position) still work.
                self.st.pending.retain(|p| p.order_id != e.order_id);
                self.journal_value(env, json!({ "type": "entryCancelled", "ts": now, "market": e.market, "positionId": e.pos_id, "late": late }));
                if !e.manual {
                    self.set_status(&e.market, ItemStatus::Armed, Some(if late { "The entry did not fill in time: cancelled".into() } else { "The entry order ended unfilled".into() }));
                }
                self.mark();
            }
        }
    }

    /// The benched stocks' new entries stopped: a ticket not confirmed yet is withdrawn, and the rules' own
    /// entry order still unfilled is cancelled. What filled already is a position, managed to its exit as any
    /// other, and the owner's manual orders are the owner's.
    fn bench(&mut self, env: &Env) {
        let benched: BTreeSet<String> = self.plan.items.iter().filter(|i| i.benched).map(|i| i.market.clone()).collect();
        let (gone, kept): (Vec<Ticket>, Vec<Ticket>) = std::mem::take(&mut self.st.tickets).into_iter().partition(|t| benched.contains(&t.market));
        self.st.tickets = kept;
        for t in gone {
            self.journal_value(env, json!({ "type": "ticketWithdrawn", "ts": env.now, "market": t.market, "ticketId": t.id }));
            self.set_status(&t.market, ItemStatus::Skipped, Some("On the bench: its ticket was withdrawn".into()));
        }
        let working: Vec<PendingEntry> = self.st.pending.iter().filter(|e| !e.manual && benched.contains(&e.market)).cloned().collect();
        for e in working {
            let oid = OrderId(e.order_id.clone());
            // Filled, or already ended: `expire` sees to it.
            if !self.broker.order(&oid).is_ok_and(|st| is_open(st.status)) || self.broker.cancel_order(&oid).is_err() {
                continue;
            }
            self.st.pending.retain(|p| p.order_id != e.order_id);
            self.journal_value(env, json!({ "type": "entryCancelled", "ts": env.now, "market": e.market, "positionId": e.pos_id, "late": false, "benched": true }));
            self.set_status(&e.market, ItemStatus::Skipped, Some("On the bench: its unfilled entry was cancelled".into()));
        }
    }

    /// Exit plans' times of day.
    fn plan_clock(&mut self, env: &Env) {
        // Only while NSE trades: nothing is sold after the close (a time passed while shut waits for the next session).
        let today = env.today();
        let open = env.clock.session_open_ms(today).zip(env.clock.session_close_ms(today)).is_some_and(|(a, b)| env.now >= a && env.now < b);
        if !open {
            return;
        }
        let s = self.settings.clone();
        for idx in 0..self.st.positions.len() {
            let p = &mut self.st.positions[idx].p;
            if p.is_open() && p.exit_plan.is_some() {
                let out = p.on_time(env.now, &s);
                self.apply(env, out);
            }
        }
    }

    /// The carry review of an open MIS position now.
    fn review_one(&self, env: &Env, idx: usize) -> ReviewDecision {
        let s = &self.settings;
        let p = &self.st.positions[idx];
        let d = self.daily.get(&p.p.market);
        let (day, last) = env.day(&p.p.market);
        let last = last.unwrap_or(p.p.ltp);
        let (high, low) = day.map_or((p.p.high, p.p.low), |c| (c.high, c.low));
        let events = d.map(|d| d.events.clone()).unwrap_or_default();
        let today = env.today();
        let closes = self.nifty.as_ref().filter(|(d, _)| *d == today).map(|(_, c)| c.clone()).unwrap_or_default();
        let nifty_prev = env.hub.and_then(|h| h.snapshot(NIFTY)).filter(|s| s.date == Some(today)).and_then(|s| s.prev_close).or(closes.last().copied());
        // Margin: what MTF blocks over what MIS does, against the paper funds.
        let lev = d.and_then(|d| d.mtf).flatten().unwrap_or(self.broker.config().mtf_default_leverage).max(1.0);
        let extra = p.p.qty as f64 * p.p.entry * (1.0 / lev - 1.0 / self.broker.config().mis_leverage.max(1.0));
        let mut next = Vec::new();
        let mut at = today;
        for _ in 0..s.event_days {
            match env.clock.next_trading_day(at) {
                Some(n) => {
                    next.push(n.to_string());
                    at = n;
                }
                None => break,
            }
        }
        let today_s = today.to_string();
        let input = ReviewInput {
            product: p.product,
            mtf_eligible: d.and_then(|d| d.mtf).is_some(),
            last,
            day_high: high,
            day_low: low,
            today: &today_s,
            next_trading_days: &next,
            event_dates: &events,
            nifty_last: env.day(NIFTY).1,
            nifty_sma: Sma::last_of(&closes, s.market_sma),
            nifty_prev_close: nifty_prev,
            margin_ok: extra <= self.broker.account().available + 1e-6,
            mtf_value_others: risk::mtf_value(&self.book_positions(env)),
        };
        let mut pos = p.p.clone();
        pos.ltp = last;
        review::review(&pos, &input, s)
    }

    fn run_review(&mut self, env: &Env) {
        for idx in 0..self.st.positions.len() {
            let p = &self.st.positions[idx];
            // A manual position is not the rulebook's: no carry review, out at the square-off.
            if !p.p.is_open() || p.p.product != Product::Mis || p.p.manual {
                continue;
            }
            if self.st.reviews.get(&p.p.id).is_some_and(|d| d.decided_by == tradoor_engine::DecidedBy::Owner) {
                continue;
            }
            let d = self.review_one(env, idx);
            self.journal(env, &d.event(env.now));
            self.st.reviews.insert(d.position_id.clone(), d);
        }
        self.st.reviewed = Some(env.today());
        self.mark();
    }

    fn square_off(&mut self, env: &Env) {
        let s = self.settings.clone();
        self.end_breakouts(env, "Ended at the square-off", |b| b.order.product == "intraday");
        // An independent ladder's intraday rungs still waiting are cancelled (its filled rungs are squared off below).
        let waiting: Vec<String> = self.st.ladders.iter().filter(|l| l.independent && self.st.pending.iter().any(|e| e.ladder.as_deref() == Some(l.id.as_str()) && !e.mtf)).map(|l| l.id.clone()).collect();
        for id in waiting {
            for o in self.end_unfilled_rungs(env, &id, "Ended at the square-off") {
                self.apply(env, o);
            }
        }
        for idx in 0..self.st.positions.len() {
            let p = &self.st.positions[idx];
            if !p.p.is_open() || p.p.product != Product::Mis {
                continue;
            }
            let carry = self.st.reviews.get(&p.p.id).is_some_and(|d| d.carry);
            let market = p.p.market.clone();
            let out = if carry {
                let low = env.day(&market).0.map_or(self.st.positions[idx].p.low, |c| c.low);
                self.st.positions[idx].p.carry(low, env.now, &s)
            } else {
                self.st.positions[idx].p.exit(ExitReason::SquareOff, env.now, &s)
            };
            self.apply(env, out);
        }
        self.broker_square_off(env);
        self.st.squared = Some(env.today());
        self.mark();
    }

    /// The paper broker's own square-off, as a safety net: what it closes is
    /// matched to the intraday positions of its market; the rest (unmanaged
    /// shares) counts its P&L in the day's book.
    fn broker_square_off(&mut self, env: &Env) {
        let s = self.settings.clone();
        self.note_avgs(None);
        for st in self.broker.square_off_intraday(env.now) {
            if st.status != OrderStatus::Filled || !self.st.handled.insert(st.id.0.clone()) {
                continue;
            }
            let price = st.avg_price.unwrap_or(0.0);
            let mut left = st.filled_qty;
            for idx in 0..self.st.positions.len() {
                let p = &self.st.positions[idx].p;
                if left == 0 || !p.is_open() || p.product != Product::Mis || p.market != st.request.market {
                    continue;
                }
                let q = left.min(p.qty);
                left -= q;
                if self.st.positions[idx].p.exit.is_none() {
                    let out = self.st.positions[idx].p.exit(ExitReason::SquareOff, env.now, &s);
                    for ev in &out.events {
                        self.journal(env, ev);
                    }
                }
                let out = self.st.positions[idx].p.on_fill(OrderRole::Exit, q, price, st.updated_ms);
                if !self.st.positions[idx].p.is_open() {
                    self.closed(env, idx);
                }
                // Its actions (none for a fill) are not carried out: the broker closed it.
                for ev in &out.events {
                    self.journal(env, ev);
                }
                self.st.risk.add_realised(out.realised);
            }
            if left > 0
                && st.request.side == Side::Sell
                && let Some(avg) = self.pre_avg.get(&(st.request.market.clone(), BProduct::Intraday)).copied().filter(|a| *a > 0.0)
            {
                self.st.risk.add_realised(money((price - avg) * left as f64));
            }
            self.journal_value(env, json!({ "type": "paperFill", "ts": st.updated_ms, "market": st.request.market, "orderId": st.id.0, "side": "sell", "qty": st.filled_qty, "price": price, "product": st.request.product, "squareOff": true }));
        }
        self.mark();
    }

    /// After a trading day's close: an intraday position still open goes out
    /// (one opened late, or with no price at the square-off), MTF interest
    /// (a cost of the day), the paper day rolled, the day's lows kept for the
    /// MTF trail, and every position held overnight given its stop again (day
    /// orders expire with the roll; the morning changes that one).
    fn close_day(&mut self, env: &Env, day: IstDate) {
        let s = self.settings.clone();
        // Today's breakouts end with the day; those until cancelled wait for the next session.
        self.end_breakouts(env, "Expired with the day", |b| b.validity == EntryValidity::Day);
        let mut left_open = 0;
        for idx in 0..self.st.positions.len() {
            let p = &mut self.st.positions[idx].p;
            if p.is_open() && p.product == Product::Mis {
                left_open += 1;
                p.exit = None;
                let out = p.exit(ExitReason::SquareOff, env.now, &s);
                self.apply(env, out);
            }
        }
        if left_open > 0 {
            tracing::warn!(left_open, "trade: intraday positions were still open at the close; squared off");
            self.broker_square_off(env);
        }
        for idx in 0..self.st.positions.len() {
            let market = self.st.positions[idx].p.market.clone();
            if !self.st.positions[idx].p.is_open() {
                continue;
            }
            let low = env.hub.and_then(|h| h.snapshot(&market)).filter(|s| s.date == Some(day)).and_then(|s| s.day).map(|c| c.low);
            if let Some(l) = low {
                self.st.positions[idx].day_low = Some((day, l));
            }
        }
        // What is charged now is journalled with each position (`journal_interest`).
        self.journal_interest(env);
        self.broker.accrue_mtf_interest(env.now);
        self.journal_interest(env);
        self.book_costs();
        self.broker.roll_day();
        self.st.orders.clear();
        self.st.handled.clear();
        self.st.pending.clear();
        self.st.tickets.clear();
        self.st.closed = Some(day);
        for idx in 0..self.st.positions.len() {
            let p = &mut self.st.positions[idx].p;
            // A price at or under the stop is left to the morning's check (a gap exit), not sold after hours.
            if !p.is_open() || p.exit.is_some() || p.stop_triggered || p.ltp <= p.stop {
                if p.is_open() {
                    p.partial = None;
                }
                continue;
            }
            // A trim working at the close expired with it: the stop covers every share.
            p.partial = None;
            let out = Outcome { actions: vec![Action::PlaceStop { position_id: p.id.clone(), market: p.market.clone(), qty: p.qty, trigger: p.stop, limit: p.sl_limit }], ..Outcome::default() };
            self.apply(env, out);
        }
        self.mark();
    }

    /// A new IST day: a fresh risk book and counters.
    fn new_day(&mut self, env: &Env, plan: Option<Plan>) {
        let today = env.today();
        if let Some(d) = self.st.day
            && self.st.closed != Some(d)
            && env.clock.is_trading_day(d)
        {
            if self.st.squared != Some(d) {
                self.square_off(env);
            }
            self.close_day(env, d);
        }
        self.st.day = Some(today);
        self.st.risk = RiskBook::new();
        self.st.items.clear();
        self.st.tickets.clear();
        self.st.reviews.clear();
        self.st.positions.retain(|p| p.p.is_open());
        self.st.breakouts.retain(|b| matches!(b.status, EntryStatus::Armed | EntryStatus::Working));
        self.st.ladders.clear();
        self.plan = plan.unwrap_or_else(|| Plan { date: today.to_string(), items: Vec::new() });
        self.mark();
    }

    /// Kill switch: every paper order cancelled, intraday positions out, MTF
    /// positions kept with one stop each, mode off today: no new buys of any
    /// kind (tickets, signals, manual) until tomorrow; exits and stop raises still work.
    fn kill(&mut self, env: &Env) {
        let s = self.settings.clone();
        self.st.mode_off = Some(env.today());
        self.st.tickets.clear();
        self.end_breakouts(env, "Kill switch: no new buys today", |_| true);
        let ids: Vec<String> = self.st.orders.keys().cloned().collect();
        for id in ids {
            let oid = OrderId(id);
            match self.broker.order(&oid) {
                Ok(st) if st.status == OrderStatus::Filled => {
                    for o in self.fill_of_state(env, &st) {
                        self.apply(env, o);
                    }
                }
                Ok(st) if is_open(st.status) => {
                    let _ = self.broker.cancel_order(&oid);
                }
                _ => {}
            }
        }
        for e in std::mem::take(&mut self.st.pending).into_iter().filter(|e| !e.manual) {
            self.set_status(&e.market, ItemStatus::Skipped, Some("Kill switch: entry cancelled".into()));
        }
        for idx in 0..self.st.positions.len() {
            let p = &mut self.st.positions[idx].p;
            if !p.is_open() {
                continue;
            }
            let out = if p.product == Product::Mis {
                p.exit = None;
                p.exit(ExitReason::Kill, env.now, &s)
            } else if let Some(ex) = p.exit.take() {
                // An MTF exit the rules or the owner had working (cancelled above): sent again.
                p.partial = None;
                p.exit(ex.reason, env.now, &s)
            } else {
                // An MTF position is kept with one broker-side stop for every share: a
                // working trim (cancelled above) is dropped first.
                p.partial = None;
                p.stop_triggered = false;
                Outcome { actions: vec![Action::PlaceStop { position_id: p.id.clone(), market: p.market.clone(), qty: p.qty, trigger: p.stop, limit: p.sl_limit }], ..Outcome::default() }
            };
            self.apply(env, out);
        }
        let markets: Vec<String> = self.plan.items.iter().map(|i| i.market.clone()).collect();
        for m in markets {
            if !self.open_in(&m) {
                self.set_status(&m, ItemStatus::Skipped, Some("Kill switch: no entries today".into()));
            }
        }
        self.journal_value(env, json!({ "type": "kill", "ts": env.now }));
        self.mark();
    }

    /// Whether the paper account holds no position and works no order.
    fn paper_flat(&self) -> bool {
        !self.st.positions.iter().any(|p| p.p.is_open()) && self.st.pending.is_empty() && self.broker.positions_detail().iter().all(|b| b.qty == 0) && self.broker.open_orders().is_empty()
    }

    /// The paper account's money: `paper` in `GET /api/trade/risk`.
    fn paper_json(&self) -> Value {
        let a = self.broker.account();
        let m = tradoor_engine::price::money;
        json!({ "capital": m(a.capital), "cash": m(a.cash), "equity": m(a.cash + a.unrealised), "available": m(a.available), "flat": self.paper_flat() })
    }

    /// A forced reset's first step: every working paper order cancelled, then
    /// every paper position closed at the last price (a market order), each
    /// journalled. Refused, with nothing done, while a position has no price.
    fn close_all(&mut self, env: &Env) -> Result<(), String> {
        let held = self.broker.positions_detail();
        if let Some(b) = held.iter().find(|b| b.qty != 0 && b.ltp.is_none()) {
            return Err(format!("No live price for {} yet: it cannot be closed now", symbol(&b.market)));
        }
        let s = self.settings.clone();
        self.st.tickets.clear();
        // A fill an order of ours already had counts first.
        let ids: Vec<String> = self.st.orders.keys().cloned().collect();
        for id in ids {
            if let Ok(st) = self.broker.order(&OrderId(id))
                && st.status == OrderStatus::Filled
            {
                for o in self.fill_of_state(env, &st) {
                    self.apply(env, o);
                }
            }
        }
        for o in self.broker.open_orders() {
            if self.broker.cancel_order(&o.id).is_ok() {
                self.journal_value(env, json!({ "type": "paperCancel", "ts": env.now, "market": o.request.market, "orderId": o.id.0, "reset": true }));
            }
        }
        self.st.pending.clear();
        for b in self.broker.positions_detail().into_iter().filter(|b| b.qty != 0) {
            let side = if b.qty > 0 { Side::Sell } else { Side::Buy };
            let tag = format!("reset:{}:{}:{}", b.market, serde_json::to_value(b.product).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default(), env.now);
            let st = self.broker.place_order(OrderRequest { market: b.market.clone(), side, qty: b.qty.unsigned_abs() as u32, kind: OrderKind::Market, product: b.product, price: None, trigger: None, tag });
            if st.status != OrderStatus::Filled {
                return Err(format!("The paper broker could not close {}: {}", symbol(&b.market), st.message.unwrap_or_default()));
            }
            self.st.handled.insert(st.id.0.clone());
            let price = st.avg_price.unwrap_or(0.0);
            let mut left = st.filled_qty;
            for idx in 0..self.st.positions.len() {
                let p = &self.st.positions[idx].p;
                if left == 0 || !p.is_open() || p.market != b.market || bproduct(p.product) != b.product {
                    continue;
                }
                let q = left.min(p.qty);
                left -= q;
                if self.st.positions[idx].p.exit.is_none() {
                    // Its actions are not carried out: the market order above is the exit.
                    let out = self.st.positions[idx].p.exit(ExitReason::Manual, env.now, &s);
                    for ev in &out.events {
                        self.journal(env, ev);
                    }
                }
                let out = self.st.positions[idx].p.on_fill(OrderRole::Exit, q, price, st.updated_ms);
                if !self.st.positions[idx].p.is_open() {
                    self.closed(env, idx);
                }
                for ev in &out.events {
                    self.journal(env, ev);
                }
                self.st.risk.add_realised(out.realised);
            }
            self.journal_value(env, json!({ "type": "paperFill", "ts": st.updated_ms, "market": b.market, "orderId": st.id.0, "side": if side == Side::Buy { "buy" } else { "sell" }, "qty": st.filled_qty, "price": price, "product": b.product, "reset": true }));
        }
        // An MTF book sold now was charged its interest since the last charge.
        self.journal_interest(env);
        self.mark();
        Ok(())
    }

    /// A fresh paper account of `capital`: the book, tickets, positions and
    /// the day's per-market counters start again; settings, the plan, the
    /// kill switch and the day's schedule stay.
    fn reset_paper(&mut self, env: &Env, capital: f64, forced: bool, slippage_bps: Option<f64>) {
        let old = self.broker.config().clone();
        let config = PaperConfig { capital, slippage_bps: slippage_bps.unwrap_or(old.slippage_bps), ..old };
        self.broker = PaperBroker::new(config, self.prices.clone());
        let st = &mut self.st;
        st.risk = RiskBook::new();
        st.positions.clear();
        st.pending.clear();
        st.tickets.clear();
        st.items.clear();
        st.orders.clear();
        st.handled.clear();
        st.reviews.clear();
        st.breakouts.clear();
        st.ladders.clear();
        st.interest_seen = Some(0.0);
        st.interest_journalled = Some(BTreeMap::new());
        self.journal_value(env, json!({ "type": "paperReset", "ts": env.now, "at": env.now, "capital": capital, "forced": forced, "slippageBps": self.broker.config().slippage_bps }));
        self.mark();
    }

    /// After a restart: the positions made to agree with the paper broker's
    /// books, which are the truth. Orders it does not know are dropped; the id
    /// and tag counters are moved past every tag it has today (never reused);
    /// a managed position holding more than its book is cut to it (closed at
    /// 0); intraday or MTF shares no position holds become a managed position
    /// at a rule stop; and an open position with no working stop gets one.
    /// What changed is journalled (`reconciled`) and logged (counts only).
    fn reconcile(&mut self, env: &Env) {
        let s = self.settings.clone();
        let mut dropped = 0;
        let ids: Vec<String> = self.st.orders.keys().cloned().collect();
        for id in ids {
            if self.broker.order(&OrderId(id.clone())).is_err() {
                self.st.orders.remove(&id);
                dropped += 1;
            }
        }
        self.seed_counters();
        // Managed shares over the book's: cut, newest first.
        let mut want: BTreeMap<(String, String), i64> = BTreeMap::new();
        for p in self.st.positions.iter().filter(|p| p.p.is_open()) {
            *want.entry((p.p.market.clone(), product_key(bproduct(p.p.product)))).or_default() += p.p.qty as i64;
        }
        let mut cut = 0;
        for ((market, pk), qty) in want {
            let product = if pk == "mtf" { BProduct::Mtf } else { BProduct::Intraday };
            let mut over = qty - self.held(&market, product).max(0);
            for idx in (0..self.st.positions.len()).rev() {
                let p = &mut self.st.positions[idx].p;
                if over <= 0 || !p.is_open() || p.market != market || bproduct(p.product) != product {
                    continue;
                }
                let q = (over as u32).min(p.qty);
                over -= q as i64;
                p.qty -= q;
                p.drop_partial();
                let held = p.qty;
                if let Some(plan) = p.exit_plan.as_mut() {
                    plan.fit(held);
                }
                rung_stops::fit(&mut self.st.positions[idx].rungs, held);
                let p = &mut self.st.positions[idx].p;
                if p.qty == 0 {
                    p.status = tradoor_engine::PositionStatus::Closed;
                    p.closed = Some(env.now);
                    p.exit_reason = Some(ExitReason::Manual);
                    p.exit = None;
                }
                cut += 1;
                let (pid, m) = (p.id.clone(), p.market.clone());
                self.journal_value(env, json!({ "type": "reconciled", "ts": env.now, "market": m, "positionId": pid, "cut": q }));
            }
        }
        // Intraday or MTF shares no position holds: managed from now on, at a rule stop.
        let mut adopted = 0;
        for b in self.broker.positions_detail() {
            if b.qty <= 0 || b.avg_price.is_nan() || b.avg_price <= 0.0 || !matches!(b.product, BProduct::Intraday | BProduct::Mtf) {
                continue;
            }
            let managed: i64 = self.st.positions.iter().filter(|p| p.p.is_open() && p.p.market == b.market && bproduct(p.p.product) == b.product).map(|p| p.p.qty as i64).sum();
            let qty = (b.qty - managed) as u32;
            if b.qty <= managed {
                continue;
            }
            let tick = env.tick(&b.market);
            let (raw, basis) = raw_stop(&s, b.avg_price, 0.0, self.daily.get(&b.market).and_then(|d| d.atr));
            let stop = floor_tick(raw, tick);
            let plan = OrderPlan { qty, entry_limit: b.avg_price, stop, sl_limit: sl_limit(&s, stop, tick), tick, risk_per_share: b.avg_price - stop, risk_rs: (b.avg_price - stop) * qty as f64, risk_pct: 0.0, notional: b.avg_price * qty as f64, margin: b.margin, stop_basis: basis, cap: SizeCap::Risk, regime: None };
            let id = self.next_id(env, &b.market);
            let (mut p, _) = Position::open(id.clone(), b.market.clone(), &plan, qty, b.avg_price, env.now, &s);
            if b.product == BProduct::Mtf {
                p.product = Product::Mtf;
                p.carried = true;
            }
            if let Some(l) = b.ltp {
                p.ltp = l;
            }
            // A stop order the paper broker still works for these shares (the lost
            // state's) becomes this position's: its level kept, no second one placed.
            let orphan = self.broker.open_orders().into_iter().find(|o| {
                let r = &o.request;
                r.market == b.market && r.product == b.product && r.side == Side::Sell && r.kind == OrderKind::Sl && !self.st.orders.contains_key(&o.id.0)
            });
            if let Some(o) = orphan
                && let (Some(trigger), Some(limit)) = (o.request.trigger, o.request.price)
                && trigger < p.entry
            {
                (p.stop, p.initial_stop, p.sl_limit) = (trigger, trigger, limit);
                self.st.orders.insert(o.id.0.clone(), OrderRef { market: b.market.clone(), pos_id: Some(id.clone()), role: Some(OrderRole::Stop), rung: None });
            }
            let (entry, stop, product) = (p.entry, p.initial_stop, p.product);
            self.st.positions.push(Pos { p, product: ItemProduct::Auto, entry_no: 1, plan, trail: Trail5m::new(s.trail_ema), session_day: Some(env.today()), day_low: None, n: 1, rungs: Vec::new(), ladder: None });
            adopted += 1;
            self.journal_value(env, json!({ "type": "reconciled", "ts": env.now, "market": b.market, "positionId": id, "adopted": qty, "entry": entry, "stop": stop, "product": product }));
        }
        // Every open position keeps a stop at the paper broker.
        let mut stops = 0;
        for idx in 0..self.st.positions.len() {
            let p = &self.st.positions[idx].p;
            if !p.is_open() || p.exit.is_some() || p.stop_triggered || p.ltp <= p.stop {
                continue;
            }
            let product = bproduct(p.product);
            let id = p.id.clone();
            let working = self.orders_of(&id, &[OrderRole::Stop]).iter().any(|o| self.broker.order(&OrderId(o.clone())).is_ok_and(|st| is_open(st.status) && st.request.product == product));
            if working && !self.st.positions[idx].rungs.is_empty() {
                // A ladder's: each filled rung keeps its own stop (one missing goes in; none changes otherwise).
                let p = &self.st.positions[idx].p;
                let before = self.rung_stop_orders(&id);
                let out = Outcome { actions: vec![Action::PlaceStop { position_id: id.clone(), market: p.market.clone(), qty: p.stop_qty(), trigger: p.stop, limit: p.sl_limit }], ..Outcome::default() };
                self.apply(env, out);
                stops += usize::from(self.rung_stop_orders(&id) != before);
                continue;
            }
            if working {
                continue;
            }
            let p = &mut self.st.positions[idx].p;
            p.partial = None;
            let out = Outcome { actions: vec![Action::PlaceStop { position_id: id, market: p.market.clone(), qty: p.qty, trigger: p.stop, limit: p.sl_limit }], ..Outcome::default() };
            self.apply(env, out);
            stops += 1;
        }
        if dropped > 0 || cut > 0 || adopted > 0 || stops > 0 {
            tracing::warn!(dropped, cut, adopted, stops, "trade: the positions were made to agree with the paper broker's after the restart");
            self.mark();
        }
    }

    /// Moves the id counter, and each position's tag counter, past every tag
    /// the paper broker has today: a tag is never used twice, even when the
    /// state was older than the paper account.
    fn seed_counters(&mut self) {
        for o in self.broker.orders() {
            let tag = o.request.tag;
            let Some(head) = tag.split(':').next() else { continue };
            // An independent ladder rung's position is `{ladder id}-r{n}`: the ladder's number counts.
            let mut segs = head.rsplit('-');
            let last = segs.next();
            let num = if last.is_some_and(|x| x.len() > 1 && x.starts_with('r') && x[1..].bytes().all(|c| c.is_ascii_digit())) { segs.next() } else { last };
            if let Some(n) = num.and_then(|n| n.parse::<u64>().ok()) {
                self.st.seq = self.st.seq.max(n);
            }
            let mut parts = tag.rsplitn(3, ':');
            if let (Some(n), Some(_role), Some(pos)) = (parts.next().and_then(|n| n.parse::<u32>().ok()), parts.next(), parts.next())
                && let Some(i) = self.pos_index(pos)
            {
                let p = &mut self.st.positions[i];
                p.n = p.n.max(n);
            }
        }
    }
}

/// `"intraday"`, `"mtf"` or `"cnc"`.
fn product_key(p: BProduct) -> String {
    serde_json::to_value(p).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
}

fn product_of(broker: &PaperBroker, id: &OrderId) -> BProduct {
    broker.order(id).map_or(BProduct::Intraday, |s| s.request.product)
}

impl Trade {
    /// The service from its files under `{data_dir}/trade` (none: a fresh paper account).
    pub fn open(data_dir: &Path, hub: Option<Arc<LiveHub>>, info: Arc<dyn MarketInfo>, clock: NseClock, now: Clock) -> Arc<Self> {
        let store = Store::new(data_dir);
        let settings: Settings = Store::read(&store.settings_path()).and_then(|b| serde_json::from_slice(&b).ok())
            // A ticket life saved before the 600 s cap is brought under it rather than losing every setting.
            .map(|mut s: Settings| {
                s.ticket_ttl_sec = s.ticket_ttl_sec.clamp(1, 600);
                s
            })
            .filter(|s: &Settings| s.validate().is_ok())
            .unwrap_or_default();
        let prices: Arc<dyn PriceSource> = Arc::new(Prices(hub.clone()));
        let (st, broker, generation, legacy) = read_book(&store, &prices);
        let broker = broker.unwrap_or_else(|| PaperBroker::new(PaperConfig { capital: settings.capital, ..PaperConfig::default() }, prices.clone()));
        let today = IstDate::of_ms(now());
        let plan = st.day.filter(|d| *d == today).and_then(|d| Store::read(&store.plan_path(d))).and_then(|b| serde_json::from_slice::<Plan>(&b).ok()).unwrap_or_default();
        let mut inner = Inner { settings, plan, st, broker, prices, daily: HashMap::new(), nifty: None, daily_retry: None, pre_avg: HashMap::new(), journal: Vec::new(), dirty: legacy, saved_at: now(),
            generation,
            legacy,
            #[cfg(test)]
            legacy_ladders: false,
            regime_src: None,
            regime_head: None,
            regime_logged: None,
        };
        {
            let env = Env { hub: hub.as_deref(), clock: &clock, now: now() };
            inner.reconcile(&env);
            // The plan is newer than the book when the server went down between the two: an entry left
            // working in a stock benched meanwhile goes now.
            inner.bench(&env);
            inner.book_costs();
        }
        let me = Arc::new(Self { now, clock, hub, info, store, inner: Mutex::new(inner), refreshing: tokio::sync::Mutex::new(()), strength: tokio::sync::Mutex::default(), planning: tokio::sync::Mutex::default() });
        me.sync_markets();
        {
            let mut inner = me.lock();
            me.save(&mut inner, false);
        }
        me
    }

    /// The loop: the hub's events and a timer every `period` (a second; less in replay mode).
    pub fn spawn_every(self: &Arc<Self>, period: Duration) {
        let me = self.clone();
        let mut rx = self.hub.as_ref().map(|h| h.subscribe());
        tokio::spawn(async move {
            me.refresh_daily().await;
            let mut every = tokio::time::interval(period);
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                match rx.as_mut() {
                    Some(rx) => tokio::select! {
                        ev = rx.recv() => match ev {
                            Ok(ev) => me.on_event(ev).await,
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => tracing::warn!(missed = n, "trade: the service fell behind the live feed"),
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                        },
                        _ = every.tick() => me.on_timer().await,
                    },
                    None => {
                        every.tick().await;
                        me.on_timer().await;
                    }
                }
            }
        });
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn env(&self) -> Env<'_> {
        Env { hub: self.hub.as_deref(), clock: &self.clock, now: (self.now)() }
    }

    pub fn now(&self) -> i64 {
        (self.now)()
    }

    /// Writes what changed: the state and the paper account in one file
    /// (`book.json`, of one moment, replaced whole), then the journal lines.
    fn save(&self, inner: &mut Inner, force: bool) {
        let now = (self.now)();
        let lines = std::mem::take(&mut inner.journal);
        if inner.dirty || (force && now - inner.saved_at >= SAVE_EVERY_MS) {
            inner.dirty = false;
            inner.saved_at = now;
            match (serde_json::to_string(&inner.st), inner.broker.snapshot()) {
                (Ok(state), Ok(paper)) => {
                    inner.generation += 1;
                    let book = format!(r#"{{"generation":{},"state":{state},"paper":{paper}}}"#, inner.generation);
                    self.store.write(self.store.book_path(), book.into_bytes());
                    if std::mem::take(&mut inner.legacy) {
                        self.store.remove(self.store.state_path());
                        self.store.remove(self.store.paper_path());
                    }
                }
                _ => tracing::error!("trade: the state could not be serialised"),
            }
        }
        let mut by_day: BTreeMap<IstDate, String> = BTreeMap::new();
        for (d, l) in lines {
            let e = by_day.entry(d).or_default();
            e.push_str(&l);
            e.push('\n');
        }
        for (d, text) in by_day {
            self.store.append(self.store.journal_path(d), text);
        }
    }

    /// Waits until every write asked so far is on disk.
    pub async fn flush(&self) {
        {
            let mut inner = self.lock();
            self.save(&mut inner, false);
        }
        self.store.flush().await;
    }

    #[cfg(test)]
    pub fn store_dir(&self) -> &Path {
        self.store.dir()
    }

    fn sync_markets(&self) {
        let markets = self.lock().markets();
        if let Some(hub) = &self.hub {
            hub.set_trade_markets(markets);
        }
    }

    /// Reads the daily figures of the plan's and the positions' markets, and
    /// NIFTY's closes, once a day; again every [`DAILY_RETRY_MS`] while the
    /// previous trading day's bar is missing (the bhavcopy comes in late).
    /// Every figure is of the previous trading day ([`NseClock`]), never an
    /// older one's.
    pub async fn refresh_daily(&self) {
        let turn = self.refreshing.lock().await;
        self.read_daily(&turn).await;
    }

    async fn read_daily(&self, _turn: &tokio::sync::MutexGuard<'_, ()>) {
        let now = (self.now)();
        let today = IstDate::of_ms(now);
        let prev = self.clock.prev_trading_day(today);
        let retry = |d: &Daily| d.missing.is_some() && now - d.read_at >= DAILY_RETRY_MS;
        let (markets, nifty_due) = {
            let inner = self.lock();
            // With what was read earlier today, for one whose last daily bar was not in.
            let m: Vec<(String, Option<Daily>)> = inner.markets().into_iter().filter(|m| inner.daily.get(m).is_none_or(|d| d.date != Some(today) || retry(d))).map(|m| (m.clone(), inner.daily.get(&m).filter(|d| d.date == Some(today)).cloned())).collect();
            let nifty_due = inner.nifty.as_ref().is_none_or(|(d, c)| *d != today || (c.is_empty() && inner.daily_retry.is_some_and(|r| now >= r)));
            (m, nifty_due)
        };
        if markets.is_empty() && !nifty_due {
            return;
        }
        let info = self.info.clone();
        let read = tokio::task::spawn_blocking(move || {
            let mut events = info.events_of(&markets.iter().map(|(m, _)| m.clone()).collect::<Vec<_>>(), today);
            let daily: Vec<(String, Daily)> = markets
                .into_iter()
                .map(|(m, held)| {
                    let bars = info.daily(&m, today);
                    let fresh = bars.last().is_some_and(|c| Some(IstDate::of_ms(c.open_time)) == prev);
                    if let Some(d) = held.filter(|_| !fresh) {
                        // Still not in: the rest was read already.
                        return (m, Daily { read_at: now, ..d });
                    }
                    let d = if fresh {
                        Daily { date: Some(today), pdh: bars.last().map(|c| c.high), atr: Atr::last_of(&bars, 14), prev_low: bars.last().map(|c| c.low), missing: None, ..Daily::default() }
                    } else {
                        Daily { date: Some(today), missing: prev, ..Daily::default() }
                    };
                    let d = Daily { recent_5m: info.recent_5m(&m, today), events: events.remove(&m).unwrap_or_default(), mtf: info.mtf(&m), read_at: now, ..d };
                    (m, d)
                })
                .collect();
            let nifty = nifty_due.then(|| {
                let closes = info.nifty_closes(today);
                if closes.last().is_some_and(|(d, _)| Some(*d) == prev) { closes.into_iter().map(|(_, c)| c).collect() } else { Vec::new() }
            });
            (daily, nifty)
        })
        .await;
        let Ok((daily, nifty)) = read else { return };
        let mut inner = self.lock();
        let mut missing = 0;
        for (m, d) in daily {
            missing += d.missing.is_some() as usize;
            inner.daily.insert(m, d);
        }
        if let Some(n) = nifty {
            missing += n.is_empty() as usize;
            inner.nifty = Some((today, n));
        }
        inner.daily_retry = (missing > 0).then_some(now + DAILY_RETRY_MS);
        if missing > 0 {
            tracing::warn!(missing, "trade: the previous trading day's daily bars are not in yet; no entries on them until they are");
        }
    }

    /// One LiveHub event.
    pub async fn on_event(&self, ev: LiveEvent) {
        match ev {
            LiveEvent::Tick(t) => {
                let env = self.env();
                let mut inner = self.lock();
                if inner.on_tick(&env, &t.market, t.price, t.time_ms) {
                    self.after(&mut inner);
                }
            }
            LiveEvent::Bar { market, bar } => self.on_bar1m(&market, &bar).await,
            LiveEvent::Status(_) => {}
        }
    }

    /// After a change: costs booked (and MTF interest journalled), the hub's markets and the files.
    fn after(&self, inner: &mut Inner) {
        let env = self.env();
        inner.journal_interest(&env);
        inner.book_costs();
        let markets = inner.markets();
        if let Some(hub) = &self.hub {
            hub.set_trade_markets(markets);
        }
        self.save(inner, true);
    }

    /// A closed 1m bar: on a 5-min boundary from 09:15, the hub's completed 5-min bar.
    async fn on_bar1m(&self, market: &str, bar: &Candle) {
        let end = bar.open_time + MINUTE;
        let minute = ist_minute(end) as i64;
        let open = tradoor_brokers::clock::OPEN_MIN as i64;
        if minute < open + 5 || (minute - open) % 5 != 0 {
            return;
        }
        let Some(hub) = &self.hub else { return };
        let Some(bar5) = hub.bars(market, ChartTimeframe::M5).and_then(|(bars, _)| bars.into_iter().find(|c| c.open_time == end - 5 * MINUTE)) else { return };
        let (wanted, involved) = {
            let inner = self.lock();
            let planned = inner.plan.items.iter().any(|i| i.market == market);
            let armed = inner.st.breakouts.iter().any(|b| b.market == market && b.status == EntryStatus::Armed && b.on == BreakoutOn::Close5m);
            (planned && !inner.busy(market), planned || inner.open_in(market) || armed)
        };
        if !involved {
            return;
        }
        let rvol = if wanted {
            let info = self.info.clone();
            let m = vec![market.to_string()];
            tokio::task::spawn_blocking(move || info.rvol(&m)).await.ok().and_then(|r| r.get(market).copied())
        } else {
            None
        };
        self.sync_regime();
        let env = self.env();
        let mut inner = self.lock();
        inner.on_bar5(&env, market, &bar5, rvol);
        self.breakouts_on_bar(&env, &mut inner, market, &bar5);
        self.after(&mut inner);
    }

    /// The market regime's report as the server has it now (a cheap copy of what is held).
    fn sync_regime(&self) {
        let body = self.info.regime();
        self.lock().take_regime(body);
    }

    /// The regime the service would size an entry by now, or why none (`GET /api/regime`'s `sizing`).
    pub fn regime_in_force(&self) -> Result<tradoor_engine::Regime, crate::regime::NotInForce> {
        self.sync_regime();
        let inner = self.lock();
        crate::regime::in_force(inner.regime_head.as_ref(), (self.now)(), &self.clock)
    }

    /// The day's clock: expiries, the review, the square-off, the close, a new day.
    pub async fn on_timer(&self) {
        let now = (self.now)();
        let today = IstDate::of_ms(now);
        let new_day = self.lock().st.day != Some(today);
        if new_day {
            // A list saved a moment before midnight is on disk first.
            self.store.flush().await;
            let path = self.store.plan_path(today);
            let plan = tokio::task::spawn_blocking(move || Store::read(&path).and_then(|b| serde_json::from_slice::<Plan>(&b).ok())).await.ok().flatten();
            {
                let env = self.env();
                let mut inner = self.lock();
                if inner.st.day != Some(today) {
                    inner.new_day(&env, plan);
                    self.after(&mut inner);
                }
            }
            self.refresh_daily().await;
        }
        // A new market (a manual buy's), or a retry of what was missing; nothing to read: nothing
        // done. While a pasted list is being read already, the ticks and stops do not wait for it.
        if let Ok(turn) = self.refreshing.try_lock() {
            self.read_daily(&turn).await;
        }
        self.sync_regime();
        let env = self.env();
        let mut inner = self.lock();
        inner.expire(&env);
        inner.plan_clock(&env);
        if self.clock.is_trading_day(today) {
            let s = &inner.settings;
            let (review_at, square_at) = (today.at_minute(s.review_at.minutes()), today.at_minute(s.square_off.minutes()));
            if now >= review_at && now < square_at && inner.st.reviewed != Some(today) {
                inner.run_review(&env);
            }
            if now >= square_at && inner.st.squared != Some(today) {
                if inner.st.reviewed != Some(today) {
                    inner.run_review(&env);
                }
                inner.square_off(&env);
            }
            if self.clock.session_close_ms(today).is_some_and(|c| now >= c + CLOSE_AFTER_MS) && inner.st.closed != Some(today) {
                inner.close_day(&env, today);
            }
        }
        inner.entries_sweep(&env);
        self.breakouts_replace(&env, &mut inner);
        self.after(&mut inner);
    }

    // ------------------------------------------------------------ the API's

    pub fn settings(&self) -> Settings {
        self.lock().settings.clone()
    }

    pub fn put_settings(&self, s: Settings) -> Result<Settings, ApiError> {
        s.validate().map_err(|e| ApiError::bad_request(e.to_string()))?;
        let bytes = serde_json::to_vec_pretty(&s).map_err(|e| ApiError::bad_request(e.to_string()))?;
        self.lock().settings = s.clone();
        self.store.write(self.store.settings_path(), bytes);
        Ok(s)
    }

    /// The day's plan as kept (today's is the live one).
    pub async fn plan_of(&self, date: IstDate) -> Plan {
        let today = IstDate::of_ms((self.now)());
        if date == today {
            return self.lock().plan.clone();
        }
        let path = self.store.plan_path(date);
        tokio::task::spawn_blocking(move || Store::read(&path).and_then(|b| serde_json::from_slice::<Plan>(&b).ok())).await.ok().flatten().unwrap_or(Plan { date: date.to_string(), items: Vec::new() })
    }

    pub async fn put_plan(&self, date: IstDate, items: Vec<impl Into<PlanAsk>>) -> Result<Plan, ApiError> {
        let items: Vec<PlanAsk> = items.into_iter().map(Into::into).collect();
        let turn = self.planning.lock().await;
        let saved: HashMap<String, bool> = if items.iter().any(|i| i.benched.is_none()) { self.plan_of(date).await.items.into_iter().map(|i| (i.market, i.benched)).collect() } else { HashMap::new() };
        let mut seen = BTreeSet::new();
        let mut list = Vec::new();
        for i in items {
            let m = i.market.trim().to_string();
            let sym = m.strip_prefix("index:").unwrap_or("");
            if !(sym.ends_with("_NS") && sym.len() > 3 && sym.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')) {
                return Err(ApiError::bad_request(format!("{m:?} is not an NSE stock (index:SYMBOL_NS)")));
            }
            if seen.insert(m.clone()) {
                let benched = i.benched.unwrap_or_else(|| saved.get(&m).copied().unwrap_or(false));
                list.push(PlanItem { market: m, mode: i.mode, product: i.product, benched });
            }
        }
        if list.len() > MAX_ITEMS {
            return Err(ApiError::bad_request(format!("at most {MAX_ITEMS} stocks a day")));
        }
        let plan = Plan { date: date.to_string(), items: list };
        let bytes = serde_json::to_vec_pretty(&plan).map_err(|e| ApiError::bad_request(e.to_string()))?;
        self.store.write(self.store.plan_path(date), bytes);
        let today = IstDate::of_ms((self.now)());
        if date == today {
            {
                let mut inner = self.lock();
                inner.plan = plan.clone();
                let keep: BTreeSet<String> = plan.items.iter().map(|i| i.market.clone()).collect();
                inner.st.tickets.retain(|t| keep.contains(&t.market));
                inner.bench(&self.env());
                inner.mark();
                self.after(&mut inner);
            }
            drop(turn);
            self.refresh_daily().await;
        } else {
            // Read back from its file, by the answer to this very request.
            self.store.flush().await;
        }
        Ok(plan)
    }

    /// `GET /api/trade/plan`'s answer for `date`.
    pub async fn plan_view(&self, date: IstDate) -> Value {
        let today = IstDate::of_ms((self.now)());
        let plan = self.plan_of(date).await;
        let live = date == today;
        let rvol = if live && !plan.items.is_empty() {
            let info = self.info.clone();
            let markets: Vec<String> = plan.items.iter().map(|i| i.market.clone()).collect();
            tokio::task::spawn_blocking(move || info.rvol(&markets)).await.unwrap_or_default()
        } else {
            HashMap::new()
        };
        let env = self.env();
        let inner = self.lock();
        let items: Vec<Value> = plan
            .items
            .iter()
            .map(|i| {
                let d = inner.daily.get(&i.market);
                let mtf = d.and_then(|d| d.mtf).or_else(|| self.info.mtf(&i.market));
                let it = if live { inner.st.items.get(&i.market).cloned().unwrap_or_default() } else { ItemDay::default() };
                let (day, last) = if live { env.day(&i.market) } else { (None, None) };
                // The figures held are for today's entries: another day has its own previous day.
                let d = d.filter(|_| live);
                let pdh = d.and_then(|d| d.pdh);
                let status = if !live {
                    ItemStatus::Waiting
                } else if inner.open_in(&i.market) || inner.st.pending.iter().any(|e| e.market == i.market) {
                    ItemStatus::InTrade
                } else if inner.st.tickets.iter().any(|t| t.market == i.market) {
                    ItemStatus::Ticket
                } else {
                    it.status
                };
                json!({
                    "market": i.market,
                    "symbol": symbol(&i.market),
                    "mode": i.mode,
                    "product": i.product,
                    "benched": i.benched,
                    "mtf": { "eligible": mtf.is_some(), "leverage": mtf.flatten() },
                    "state": {
                        "pdh": pdh,
                        "ltp": last,
                        "distPct": last.zip(pdh).filter(|(_, p)| *p > 0.0).map(|(l, p)| ((l / p - 1.0) * 100.0 * 100.0).round() / 100.0),
                        "rvol": rvol.get(&i.market).copied().or(it.rvol),
                        "dayLow": day.map(|c| c.low),
                        "atrDaily": d.and_then(|d| d.atr),
                        "status": status,
                        "reason": it.reason,
                        "entries": it.entries,
                    }
                })
            })
            .collect();
        // The days a list can be made for, by this server's calendar: today's session and the next.
        let open_today = self.clock.is_trading_day(today);
        let days: Vec<String> = open_today.then_some(today).into_iter().chain(self.clock.next_trading_day(today)).map(|d| d.to_string()).collect();
        let sessions = json!({ "days": days, "close": self.clock.session_close_ms(today).filter(|_| open_today) });
        json!({ "date": date.to_string(), "items": items, "sessions": sessions })
    }

    /// `GET /api/trade/strength`'s answer: `date`'s list ranked against itself (tradoor_engine::strength),
    /// at the last completed close before that day. Read-only: what is benched is the owner's own click.
    pub async fn strength_view(&self, date: IstDate) -> Value {
        use tradoor_engine::strength::{self, Unranked, SESSIONS, STRETCHED_ATRS};
        let markets: Vec<String> = self.plan_of(date).await.items.into_iter().map(|i| i.market).collect();
        let now = (self.now)();
        let today = IstDate::of_ms(now);
        // Never a bar of the day itself, nor of a session still trading.
        let over = self.clock.session_close_ms(today).is_none_or(|c| now >= c);
        let before = date.min(if over { today.add_days(1) } else { today });
        let expected = self.clock.prev_trading_day(before);
        let mut kept = self.strength.lock().await;
        if kept.before != Some(before) {
            *kept = StrengthBars { before: Some(before), by: HashMap::new() };
        }
        if kept.by.len() > 2 * MAX_ITEMS {
            kept.by.retain(|m, _| markets.contains(m));
        }
        let last_day = |b: &[Candle]| b.last().map(|c| IstDate::of_ms(c.open_time));
        let mut due: Vec<String> = markets.iter().filter(|m| kept.by.get(*m).is_none_or(|(at, b)| now - at >= if last_day(b) == expected { STRENGTH_KEPT_MS } else { STRENGTH_RETRY_MS })).cloned().collect();
        // Twice at most: a day's file landing between two reads leaves some of the bars a day behind the rest,
        // so those are read again at once. What still differs is ranked at one close (`strength::sessions_of`).
        for _ in 0..2 {
            if !due.is_empty() {
                let info = self.info.clone();
                let read = tokio::task::spawn_blocking(move || {
                    due.into_iter()
                        .map(|m| {
                            let mut bars = info.daily(&m, before);
                            bars.drain(..bars.len().saturating_sub(STRENGTH_BARS));
                            (m, bars)
                        })
                        .collect::<Vec<_>>()
                })
                .await
                .unwrap_or_default();
                kept.by.extend(read.into_iter().map(|(m, b)| (m, (now, Arc::new(b)))));
            }
            let last = |m: &String| kept.by.get(m).and_then(|(_, b)| last_day(b));
            let newest = markets.iter().filter_map(last).max();
            due = markets.iter().filter(|m| last(m) < newest).cloned().collect();
        }
        let bars: Vec<Arc<Vec<Candle>>> = markets.iter().map(|m| kept.by.get(m).map(|k| k.1.clone()).unwrap_or_default()).collect();
        drop(kept);
        let day = |c: &Candle| IstDate::of_ms(c.open_time).0;
        let sessions = strength::sessions_of(&bars.iter().map(|b| b.iter().map(day).collect()).collect::<Vec<_>>());
        let as_of = sessions.last().map(|d| IstDate(*d));
        let moves: Vec<_> = bars.iter().map(|b| strength::moves(&sessions, &b.iter().map(|c| (day(c), c.close)).collect::<Vec<_>>())).collect();
        let ranked = strength::rank(&markets.iter().zip(&moves).map(|(m, x)| (m.as_str(), x.ok())).collect::<Vec<_>>());
        let to = |x: f64, d: f64| (x * d).round() / d;
        let rows: Vec<Value> = (0..markets.len())
            .map(|i| {
                let mut row = json!({ "market": markets[i], "order": ranked.order[i] });
                match (&moves[i], ranked.ranks[i]) {
                    (Ok(m), Some(r)) => {
                        let upto = bars[i].partition_point(|c| Some(IstDate(day(c))) <= as_of);
                        let atrs = strength::atrs_above_50d(&bars[i][..upto]);
                        row["score"] = json!(to(r.score, 10.0));
                        row["ranks"] = json!(r.ranks.map(|x| to(x, 10.0)));
                        row["returns"] = json!(m.pct.map(|x| to(x, 100.0)));
                        row["atrs"] = json!(atrs.map(|a| to(a, 10.0)));
                        row["stretched"] = json!(atrs.is_some_and(|a| a >= STRETCHED_ATRS));
                    }
                    (Err(Unranked::Short(n)), _) => row["unranked"] = json!(format!("Too little history: traded on {n} of the last {SESSIONS} trading days")),
                    _ => row["unranked"] = json!(as_of.map_or("No daily closes kept".to_string(), |d| format!("No close on {d}"))),
                }
                row
            })
            .collect();
        json!({ "date": date.to_string(), "asOf": as_of.map(|d| d.to_string()), "expected": expected.map(|d| d.to_string()), "ranked": ranked.ranked, "rows": rows })
    }

    pub fn tickets_view(&self) -> Value {
        let inner = self.lock();
        let now = (self.now)();
        Value::Array(
            inner
                .st
                .tickets
                .iter()
                .filter(|t| t.expires > now)
                .map(|t| {
                    (json!({
                        "id": t.id, "market": t.market, "symbol": symbol(&t.market), "side": "buy", "qty": t.plan.qty,
                        "entryLimit": t.plan.entry_limit, "stop": t.plan.stop, "slLimit": t.plan.sl_limit, "riskRs": t.plan.risk_rs,
                        "riskPct": t.plan.risk_pct, "notional": t.plan.notional, "rvol": t.rvol, "reason": t.reason, "product": if t.mtf { "mtf" } else { "intraday" },
                        "created": t.created, "expires": t.expires,
                    }), t)
                })
                .map(|(mut v, t)| {
                    // Sized down by the market regime: which, and the rules' shares before it.
                    if let Some(r) = &t.plan.regime {
                        v["regime"] = json!(r);
                    }
                    v
                })
                .collect(),
        )
    }

    pub fn confirm(&self, id: &str, qty: Option<u32>) -> Result<Value, ApiError> {
        self.sync_regime();
        let env = self.env();
        let mut inner = self.lock();
        let at = inner.st.tickets.iter().position(|t| t.id == id && t.expires > env.now).ok_or_else(|| ApiError::not_found("no such ticket: it expired or was already handled"))?;
        let t = inner.st.tickets[at].clone();
        let qty = qty.unwrap_or(t.plan.qty);
        if qty == 0 || qty > t.plan.qty {
            return Err(ApiError::bad_request(format!("qty must be 1 to {}", t.plan.qty)));
        }
        if inner.st.mode_off == Some(env.today()) {
            return Err(conflict("The kill switch is on: no entries today"));
        }
        let s = inner.settings.clone();
        // Checked again now, as the rules would at a signal: the item's mode and the
        // day's, the window, the price against the stop and PDH; then sized again at
        // the price now (never more than the ticket's qty).
        let mode = inner.plan.items.iter().find(|i| i.market == t.market).map_or(Mode::Off, |i| inner.mode_of(&env, i));
        let plan = match inner.recheck(&env, &t, mode) {
            // Fewer shares than sized now: the ticket's own (or fewer) set the size, so the ticket's regime is the one
            // that sized them (since gone stale, turned off or changed: an uptrend's ×1 now does not say how a choppy
            // ×0.6 ticket was sized), for the audit trail. Otherwise the size is sized now, with the regime now.
            Ok(fresh) => OrderPlan { regime: if qty < fresh.qty { t.plan.regime.or(fresh.regime) } else { fresh.regime }, ..fresh.with_qty(qty.min(fresh.qty), &s) },
            Err(why) => {
                inner.st.tickets.remove(at);
                inner.journal_value(&env, json!({ "type": "ticketRefused", "ts": env.now, "market": t.market, "ticketId": t.id, "reason": why }));
                inner.set_status(&t.market, ItemStatus::Skipped, Some(format!("Ticket not entered: {why}")));
                inner.mark();
                self.after(&mut inner);
                return Err(conflict(why));
            }
        };
        let positions = inner.risk_positions(&env);
        let checked = inner.st.risk.check_entry(&s, &positions, plan.risk_rs).and_then(|()| match t.mtf.then(|| inner.mtf_cap_problem(&env, plan.notional)).flatten() {
            Some(b) => Err(b),
            None => Ok(()),
        });
        if let Err(b) = checked {
            inner.st.tickets.remove(at);
            inner.journal(&env, &JournalEvent::Blocked { ts: env.now, market: t.market.clone(), kind: b.kind, reason: b.reason.clone() });
            inner.set_status(&t.market, ItemStatus::Blocked, Some(b.reason.clone()));
            inner.mark();
            self.after(&mut inner);
            return Err(conflict(b.reason));
        }
        inner.st.tickets.remove(at);
        let pos_id = inner.next_id(&env, &t.market);
        let expires = Some(entry_deadline(&s, env.now, s.ticket_ttl_sec as i64 * 1000));
        let res = inner.place_entry(&env, pos_id.clone(), &t.market, plan, OrderKind::Limit, None, t.product, t.mtf, t.entry_no, expires, "ticket", None, EntryLink::default());
        let answer = match res {
            Ok((st, outs)) => {
                if !inner.open_in(&t.market) {
                    inner.set_status(&t.market, ItemStatus::InTrade, Some("Entry working (ticket confirmed)".into()));
                }
                for o in outs {
                    inner.apply(&env, o);
                }
                Ok(json!({ "ok": true, "positionId": pos_id, "orderId": st.id.0, "status": st.status }))
            }
            Err(why) => {
                inner.set_status(&t.market, ItemStatus::Blocked, Some(why.clone()));
                Err(conflict(why))
            }
        };
        self.after(&mut inner);
        answer
    }

    pub fn reject(&self, id: &str) -> Result<Value, ApiError> {
        let mut inner = self.lock();
        let at = inner.st.tickets.iter().position(|t| t.id == id).ok_or_else(|| ApiError::not_found("no such ticket: it expired or was already handled"))?;
        let t = inner.st.tickets.remove(at);
        let now = self.now();
        inner.journal_value_at(IstDate::of_ms(now), json!({ "type": "ticketRejected", "ts": now, "market": t.market, "ticketId": t.id }));
        inner.set_status(&t.market, ItemStatus::Skipped, Some("Ticket rejected".into()));
        inner.mark();
        self.after(&mut inner);
        Ok(json!({ "ok": true }))
    }

    /// A manual order (`POST /api/trade/orders`), through the same risk checks.
    ///
    /// - An intraday or MTF **buy** needs a stop (409 "A stop is required"):
    ///   it becomes a managed position, with its stop at the paper broker from
    ///   the fill. It is the owner's, not the rulebook's: the stop as given,
    ///   all of it sold at `target` (or by its `exitPlan`), else the stop
    ///   alone; intraday, out at the square-off, never carried. It is taken from 09:15 to the square-off on trading days
    ///   (automatic entries alone keep to `entryEnd`). A CNC buy, taken in the
    ///   session, stays unmanaged but counts in the risk book (at a rule stop).
    /// - After the kill switch, no buy of any kind until tomorrow.
    /// - A **sell** never goes short: at most what is held in that product less
    ///   what is already on sell orders; not while a managed position is open
    ///   in the stock (exit it from Positions).
    pub fn order(&self, o: ManualOrder) -> Result<Value, ApiError> {
        // The regime report as held now: a regime-sized order's audit stamp is of the report in force, not one read before.
        self.sync_regime();
        let env = self.env();
        let mut inner = self.lock();
        self.order_in(&env, &mut inner, o)
    }

    /// [`Self::order`] under the lock: also how an armed breakout places its
    /// order when it fires, checked again as if sent now.
    fn order_in(&self, env: &Env, inner: &mut Inner, mut o: ManualOrder) -> Result<Value, ApiError> {
        let env = Env { hub: env.hub, clock: env.clock, now: env.now };
        let s = inner.settings.clone();
        let today = env.today();
        // The caller's key: the same tag the same day is the order already placed.
        let tag = o.tag.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
        if let Some(t) = &tag {
            if t.len() > 40 || !t.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':')) {
                return Err(ApiError::bad_request("tag must be at most 40 letters, digits, -, _ or :"));
            }
            if let Some((day, answer)) = inner.st.client_tags.get(t)
                && *day == today
            {
                let mut a = answer.clone();
                a["repeat"] = json!(true);
                return Ok(a);
            }
        }
        if o.amo {
            return Err(ApiError::bad_request("After-market orders arrive with live brokers (Phase E): paper orders are taken in the session"));
        }
        let ioc = match o.validity.as_deref().unwrap_or("day") {
            "day" => false,
            "ioc" => true,
            _ => return Err(ApiError::bad_request("validity must be day or ioc")),
        };
        if o.disclosed_qty.is_some_and(|d| d > o.qty) {
            return Err(ApiError::bad_request("the disclosed quantity is more than the order's"));
        }
        // Sane bounds on what a request may name: no sum or tick count below overflows (a plain 400, never a panic).
        if o.qty > ladder::MAX_QTY {
            return Err(ApiError::bad_request(ladder::qty_too_high()));
        }
        if [o.price, o.trigger, o.stop, o.target].into_iter().flatten().any(|p| p.is_finite() && p > ladder::MAX_PRICE) {
            return Err(ApiError::bad_request(ladder::price_too_high()));
        }
        // A breakout or a ladder (docs/design/entries.md): the order it is, checked below as any buy.
        let entry = o.entry.take();
        let mut rungs: Option<ladder::Ladder> = None;
        // A ladder of independent rungs: its rungs, each one's stop and target, and the risk if every rung fills and stops out.
        let mut independent: Option<(ladder::Ladder, Vec<RungExit>, f64, Distribution)> = None;
        let mut breakout: Option<(f64, f64, BreakoutOn, EntryValidity)> = None;
        if let Some(spec) = &entry {
            if o.side != "buy" {
                return Err(ApiError::bad_request("Breakouts and ladders are buys: a paper sell only closes what is held (no short sells)"));
            }
            if ioc {
                return Err(ApiError::bad_request("IOC is for a plain order, not a breakout or a ladder"));
            }
            let m = o.market.trim().to_string();
            let tick = env.tick(&m);
            match spec {
                &EntrySpec::Breakout { level, buffer, on, validity } => {
                    if !(level.is_finite() && level > 0.0) {
                        return Err(ApiError::bad_request("A breakout needs its level"));
                    }
                    if level > ladder::MAX_PRICE {
                        return Err(ApiError::bad_request(ladder::price_too_high()));
                    }
                    let level = floor_tick(level + tick / 2.0, tick);
                    let buffer = buffer.unwrap_or_else(|| default_buffer(level, tick));
                    if !(buffer.is_finite() && buffer >= 0.0 && buffer <= level * 0.02 + 1e-9) {
                        return Err(ApiError::bad_request("The buffer must be from 0 to 2% of the level"));
                    }
                    if validity == EntryValidity::Gtc && o.product == "intraday" {
                        return Err(ApiError::bad_request("Until cancelled is for CNC or MTF: an intraday order ends with the day"));
                    }
                    let limit = ceil_tick(level + buffer, tick);
                    match on {
                        BreakoutOn::Touch => {
                            if let Some(l) = env.last(&m)
                                && l >= level - 1e-9
                            {
                                return Err(conflict(format!("The price ({l:.2}) is already at or above the level: buy with a limit, or wait for a 5-min close above it")));
                            }
                            (o.kind, o.trigger, o.price) = ("sl".into(), Some(level), Some(limit));
                        }
                        BreakoutOn::Close5m => (o.kind, o.trigger, o.price) = ("limit".into(), None, Some(limit)),
                    }
                    breakout = Some((level, buffer, on, validity));
                }
                EntrySpec::Ladder { from, to, rungs: n, distribution, start, gap, gap_unit, count, qtys, levels, rung_stop, rung_target } if !inner.legacy_ladders() => {
                    if o.product == "cnc" {
                        return Err(ApiError::bad_request("A ladder goes with an intraday or MTF buy that has a stop"));
                    }
                    // Each rung is a trade of its own: its stop, and a target or none. No plan of targets in parts.
                    if let Some(spec) = &o.exit_plan {
                        let plain = spec.preset == Some(Preset::AllAtTarget) && spec.targets.is_empty() && spec.trail.is_none() && spec.time_exit.is_none() && spec.breakeven_after_tp1.is_none();
                        if !plain {
                            return Err(ApiError::bad_request("Exit plans (targets in parts, a trail, breakeven, a time exit) are for single orders and breakouts: on a ladder, each leg takes its own stop and, if you like, its own target"));
                        }
                        if let Some(t) = spec.target {
                            if o.target.is_some_and(|x| (x - t).abs() > 1e-9) {
                                return Err(ApiError::bad_request("Two different targets: send the target once"));
                            }
                            o.target = Some(t);
                        }
                        o.exit_plan = None;
                    }
                    let lot = env.lot(&m);
                    let ways = usize::from(levels.is_some()) + usize::from(start.is_some()) + usize::from(from.is_some() || to.is_some());
                    if ways > 1 {
                        return Err(ApiError::bad_request("Send the legs one way: levels, a start and gap, or from and to"));
                    }
                    let l = if let Some(lv) = levels {
                        if qtys.is_some() {
                            return Err(ApiError::bad_request("Levels carry their own shares: send them without qtys"));
                        }
                        ladder::from_levels(lv, lot, tick).map_err(ApiError::bad_request)?
                    } else if let Some(st) = *start {
                        let gap = gap.ok_or_else(|| ApiError::bad_request("A gap ladder needs its gap"))?;
                        let count = count.ok_or_else(|| ApiError::bad_request("A gap ladder needs its count of legs"))?;
                        let (prices, warnings) = ladder::gap_prices(st, gap, *gap_unit, count, tick).map_err(ApiError::bad_request)?;
                        let q = match qtys {
                            Some(q) => q.clone(),
                            None => ladder::equal_qtys(prices.len() as u32, o.qty, lot).map_err(ApiError::bad_request)?,
                        };
                        if q.len() != prices.len() {
                            return Err(ApiError::bad_request(format!("{} quantities for {} legs", q.len(), prices.len())));
                        }
                        let lv: Vec<ladder::Rung> = prices.into_iter().zip(q).map(|(price, qty)| ladder::Rung { price, qty }).collect();
                        let mut l = ladder::from_levels(&lv, lot, tick).map_err(ApiError::bad_request)?;
                        l.warnings = warnings;
                        l
                    } else {
                        let (Some(a), Some(b), Some(n)) = (*from, *to, *n) else {
                            return Err(ApiError::bad_request("A ladder needs its legs: a start, gap and count, or from, to and legs"));
                        };
                        let total = match qtys {
                            Some(q) => ladder::total_qty(q).map_err(ApiError::bad_request)?,
                            None => o.qty,
                        };
                        let mut l = ladder::ladder(a, b, n, total, *distribution, lot, tick).map_err(ApiError::bad_request)?;
                        if let Some(q) = qtys {
                            if q.len() != l.rungs.len() {
                                return Err(ApiError::bad_request(format!("{} quantities for {} legs", q.len(), l.rungs.len())));
                            }
                            let lv: Vec<ladder::Rung> = l.rungs.iter().zip(q).map(|(r, &qty)| ladder::Rung { price: r.price, qty }).collect();
                            let warnings = std::mem::take(&mut l.warnings);
                            l = ladder::from_levels(&lv, lot, tick).map_err(ApiError::bad_request)?;
                            l.warnings = warnings;
                        }
                        l
                    };
                    if l.qty() != o.qty {
                        if levels.is_none() && qtys.is_none() {
                            return Err(ApiError::bad_request(format!("The legs hold {} shares, the order {}", l.qty(), o.qty)));
                        }
                        return Err(ApiError::bad_request(format!("The legs' shares add up to {}, the order's qty is {}", l.qty(), o.qty)));
                    }
                    let stop_l = match (rung_stop, o.stop) {
                        (Some(x), _) => *x,
                        (None, Some(st)) => RungLevel { mode: ladder::LevelMode::Same, value: st },
                        (None, None) => return Err(ApiError::bad_request("A ladder goes with an intraday or MTF buy that has a stop: a stop for every leg")),
                    };
                    let target_l = match (rung_target, o.target) {
                        (Some(_), Some(_)) => return Err(ApiError::bad_request("Send a target per leg or one target for all, not both")),
                        (Some(x), None) => Some(*x),
                        (None, Some(t)) => Some(RungLevel { mode: ladder::LevelMode::Same, value: t }),
                        (None, None) => None,
                    };
                    let exits = ladder::exits(&l, stop_l, target_l, tick).map_err(ApiError::bad_request)?;
                    // A rung at or over the last price buys now, at about the last price: its stop goes under that too.
                    if let Some(last) = env.last(&m) {
                        ladder::check_marketable(&l, &exits, last).map_err(ApiError::bad_request)?;
                    }
                    let risk = ladder::risk_each(&l, &exits);
                    // The order's checks below: the lowest stop, no one target (each rung has its own).
                    o.stop = exits.iter().map(|e| e.stop).reduce(f64::min);
                    o.target = None;
                    (o.kind, o.trigger, o.price) = ("limit".into(), None, Some(l.top()));
                    independent = Some((l, exits, risk, *distribution));
                }
                &EntrySpec::Ladder { from, to, rungs: n, distribution, .. } => {
                    // An older ladder (tests of the old rules): one stop price, one position.
                    let (Some(from), Some(to), Some(n)) = (from, to, n) else {
                        return Err(ApiError::bad_request("A ladder needs from, to and legs"));
                    };
                    if o.product == "cnc" || o.stop.is_none() {
                        return Err(ApiError::bad_request("A ladder goes with an intraday or MTF buy that has a stop"));
                    }
                    let l = ladder::ladder(from, to, n, o.qty, distribution, env.lot(&m), tick).map_err(ApiError::bad_request)?;
                    if o.stop.is_some_and(|st| st >= l.bottom()) {
                        return Err(ApiError::bad_request(format!("The stop must be below the ladder's lowest buy ({:.2})", l.bottom())));
                    }
                    if o.target.is_some_and(|t| t <= l.top()) {
                        return Err(ApiError::bad_request(format!("The target must be above the ladder's top buy ({:.2})", l.top())));
                    }
                    (o.kind, o.trigger, o.price) = ("limit".into(), None, Some(l.top()));
                    rungs = Some(l);
                }
            }
        }
        let market = o.market.trim().to_string();
        if !market.strip_prefix("index:").is_some_and(|m| m.ends_with("_NS") && m.len() > 3) {
            return Err(ApiError::bad_request("market must be an NSE stock (index:SYMBOL_NS)"));
        }
        if o.qty == 0 {
            return Err(ApiError::bad_request("qty must be at least 1"));
        }
        let kind = match o.kind.as_str() {
            "limit" => OrderKind::Limit,
            "market" => OrderKind::Market,
            "sl" => OrderKind::Sl,
            "slm" => OrderKind::SlM,
            _ => return Err(ApiError::bad_request("kind must be limit, market, sl or slm")),
        };
        let product = match o.product.as_str() {
            "intraday" => BProduct::Intraday,
            "mtf" => BProduct::Mtf,
            "cnc" => BProduct::Cnc,
            _ => return Err(ApiError::bad_request("product must be intraday, mtf or cnc")),
        };
        let positive = |v: Option<f64>| v.filter(|p| p.is_finite() && *p > 0.0);
        if matches!(kind, OrderKind::Limit | OrderKind::Sl) && positive(o.price).is_none() {
            return Err(ApiError::bad_request("a limit or SL order needs a price"));
        }
        if matches!(kind, OrderKind::Sl | OrderKind::SlM) && positive(o.trigger).is_none() {
            return Err(ApiError::bad_request("an SL or SL-M order needs a trigger"));
        }
        // A target and an exit plan (docs/design/exit-plans.md). A manual
        // position sells all it holds at its target, so `allAtTarget` is that
        // target: alone it runs as the order's `target`, byte for byte; with a
        // trail, breakeven or a time exit beside it, as a plan of one 100%
        // target. Any other plan replaces the target: both are refused.
        if let Some(spec) = o.exit_plan.as_mut() {
            if spec.preset == Some(Preset::AllAtTarget) {
                if !spec.targets.is_empty() {
                    return Err(ApiError::bad_request("All at target is one target: for more targets, use a custom plan"));
                }
                let t = match (spec.target, o.target) {
                    (Some(a), Some(b)) if (a - b).abs() > 1e-9 => return Err(ApiError::bad_request("Two different targets: send the target once")),
                    (a, b) => a.or(b).ok_or_else(|| ApiError::bad_request("All at target needs a target price"))?,
                };
                if spec.trail.is_none() && spec.time_exit.is_none() && spec.breakeven_after_tp1.is_none() {
                    o.target = Some(t);
                    o.exit_plan = None;
                } else {
                    spec.target = Some(t);
                    o.target = None;
                }
            } else if o.target.is_some() {
                return Err(ApiError::bad_request("Send a target or an exit plan, not both: the plan's targets replace the ticket's target"));
            }
        }
        if ioc && matches!(kind, OrderKind::Sl | OrderKind::SlM) {
            return Err(ApiError::bad_request("IOC is for market and limit orders"));
        }
        if o.target.is_some() && (o.side != "buy" || o.stop.is_none() || product == BProduct::Cnc) {
            return Err(ApiError::bad_request("a target goes with a stop on an intraday or MTF buy (a managed position)"));
        }
        if o.target.is_some_and(|t| !(t.is_finite() && t > 0.0)) {
            return Err(ApiError::bad_request("the target must be a price"));
        }
        // On the tick, up: what the position and its entry keep is what the owner is shown.
        o.target = o.target.map(|t| ceil_tick(t, env.tick(o.market.trim())));
        if o.exit_plan.is_some() && (o.side != "buy" || product == BProduct::Cnc || o.stop.is_none()) {
            return Err(ApiError::bad_request("An exit plan goes with an intraday or MTF buy that has a stop"));
        }
        let tick = env.tick(&market);
        let last = env.last(&market);
        let reference = match kind {
            OrderKind::Limit | OrderKind::Sl => o.price,
            OrderKind::SlM => o.trigger,
            OrderKind::Market => last,
        }
        .ok_or_else(|| conflict("No live price for this stock yet"))?;
        // A ladder is sized and checked on its average if every rung fills.
        let reference = rungs.as_ref().or(independent.as_ref().map(|x| &x.0)).map_or(reference, |l| l.avg);
        if o.target.is_some_and(|t| t <= reference) {
            return Err(ApiError::bad_request("the target must be above the entry price"));
        }
        let mut answer = match o.side.as_str() {
            "buy" => {
                if inner.st.mode_off == Some(today) {
                    return Err(conflict("The kill switch is on: no new buys today (exits and stop raises still work)"));
                }
                let open_ms = self.clock.session_open_ms(today);
                let until = if product == BProduct::Cnc { self.clock.session_close_ms(today) } else { open_ms.map(|_| today.at_minute(s.square_off.minutes())) };
                if !open_ms.zip(until).is_some_and(|(a, b)| env.now >= a && env.now < b) {
                    return Err(conflict(if product == BProduct::Cnc {
                        "Buys are taken during the session, on trading days".to_string()
                    } else {
                        format!("Intraday and MTF buys are taken from 09:15 to the square-off ({}) on trading days", s.square_off)
                    }));
                }
                if product != BProduct::Cnc && o.stop.is_none() {
                    return Err(conflict("A stop is required: an intraday or MTF buy is a managed position with its stop at the broker"));
                }
                if product == BProduct::Mtf && self.info.mtf(&market).is_none() && inner.daily.get(&market).and_then(|d| d.mtf).is_none() {
                    return Err(conflict("Not MTF-eligible"));
                }
                if let Some(stop) = o.stop {
                    if product == BProduct::Cnc {
                        return Err(ApiError::bad_request("a stop makes a managed position: intraday or MTF, not CNC"));
                    }
                    if !(stop.is_finite() && stop > 0.0 && stop < reference) {
                        return Err(ApiError::bad_request("the stop must be below the entry price"));
                    }
                    // Where the buy can fill: a breakout above its level; a stop order at its trigger;
                    // a limit at or over the market (and a market order) now, at about the last price.
                    if let Some((level, ..)) = breakout {
                        if stop >= level - 1e-9 {
                            return Err(ApiError::bad_request(format!("The stop ({stop:.2}) must be below the breakout level ({level:.2}): the buy fills at or above the level")));
                        }
                    } else if matches!(kind, OrderKind::Sl | OrderKind::SlM)
                        && let Some(tr) = o.trigger
                        && stop >= tr - 1e-9
                    {
                        // A stop buy fills at about its trigger: a stop at or over it would be hit at the fill.
                        return Err(ApiError::bad_request(format!("The stop ({stop:.2}) must be below the trigger ({tr:.2}): a stop buy fills at about its trigger")));
                    } else if matches!(kind, OrderKind::Limit | OrderKind::Market)
                        && let Some(l) = last
                        && stop >= l - 1e-9
                    {
                        return Err(ApiError::bad_request(format!("The stop ({stop:.2}) must be below the last price ({l:.2}): a buy at or above the market fills now, at about {l:.2}")));
                    }
                }
                let notional = reference * o.qty as f64;
                let notional_cap = s.capital * s.max_notional_pct / 100.0;
                if notional > notional_cap + 1e-6 {
                    return Err(conflict(format!("Notional {notional:.2} is over {}% of capital ({notional_cap:.2})", s.max_notional_pct)));
                }
                let (stop, basis) = match o.stop {
                    Some(st) => (floor_tick(st, tick), StopBasis::Manual),
                    None => {
                        let day_low = env.day(&market).0.map_or(0.0, |c| c.low);
                        let (raw, basis) = raw_stop(&s, reference, day_low, inner.daily.get(&market).and_then(|d| d.atr));
                        (floor_tick(raw, tick), basis)
                    }
                };
                // The exit plan, checked before anything is placed or journalled.
                let exit_plan = match &o.exit_plan {
                    None => None,
                    Some(spec) => {
                        let lot = env.lot(&market);
                        if !o.qty.is_multiple_of(lot) {
                            return Err(ApiError::bad_request(format!("The quantity must be whole lots of {lot}")));
                        }
                        let ctx = PlanContext { dir: Dir::Long, entry: reference, stop, qty: o.qty, lot, tick, now_ms: env.now, intraday: product == BProduct::Intraday, square_off: s.square_off };
                        Some(spec.expanded(&s).and_then(|e| e.plan(&ctx)).map_err(ApiError::bad_request)?)
                    }
                };
                if let (Some(l), Some(plan)) = (&rungs, &exit_plan)
                    && let Some((i, t)) = plan.tranches.iter().enumerate().find(|(_, t)| t.price <= l.top())
                {
                    return Err(ApiError::bad_request(format!("Target {} ({:.2}) must be above the ladder's top buy ({:.2})", i + 1, t.price, l.top())));
                }
                // An independent ladder's: Σ qty × (buy − its own stop), every rung filled and stopped out.
                let risk_rs = independent.as_ref().map_or((reference - stop).max(0.0) * o.qty as f64, |x| x.2);
                let cap = s.capital * s.risk_pct / 100.0;
                if o.stop.is_some() && risk_rs > cap + 1e-6 {
                    return Err(conflict(format!("Risk {risk_rs:.2} is over {}% of capital ({cap:.2})", s.risk_pct)));
                }
                let positions = inner.risk_positions(&env);
                if let Err(b) = inner.st.risk.check_entry(&s, &positions, risk_rs) {
                    inner.journal(&env, &JournalEvent::Blocked { ts: env.now, market: market.clone(), kind: b.kind, reason: b.reason.clone() });
                    self.after(inner);
                    return Err(conflict(b.reason));
                }
                if product == BProduct::Mtf && !risk::mtf_room(&s, &inner.book_positions(&env), notional) {
                    return Err(conflict(format!("MTF value would pass {}× capital", s.mtf_max_capital_x)));
                }
                if product == BProduct::Mtf
                    && let Some(l) = inner.daily.get(&market).and_then(|d| d.mtf).or_else(|| self.info.mtf(&market)).flatten()
                {
                    // Its margin (and MTF interest) at the MTF list's leverage for the stock, a planned one or not.
                    inner.broker.set_mtf_leverage(&market, l);
                }
                if let Some((level, buffer, BreakoutOn::Close5m, validity)) = breakout {
                    // Nothing placed now: armed, it places its limit at a 5-min close above the level.
                    let template = ManualOrder { tag: None, ..o.clone() };
                    let id = inner.add_breakout(&env, template, level, buffer, BreakoutOn::Close5m, validity, None, None);
                    json!({ "ok": true, "orderId": null, "status": "armed", "positionId": null, "breakoutId": id, "message": format!("Armed: buys on a 5-min close above ₹{level:.2}, limit ₹{:.2}", ceil_tick(level + buffer, tick)) })
                } else if o.stop.is_some() {
                    let lev = inner.broker.config().leverage(product, &market);
                    let plan = OrderPlan {
                        qty: o.qty,
                        entry_limit: reference,
                        stop,
                        sl_limit: sl_limit(&s, stop, tick),
                        tick,
                        risk_per_share: reference - stop,
                        risk_rs,
                        risk_pct: risk_rs / s.capital * 100.0,
                        notional,
                        margin: notional / lev,
                        stop_basis: basis,
                        cap: SizeCap::Risk,
                        regime: None,
                    };
                    // Sized by the web by the regime (Size by risk): the regime kept with it, as the server's own sizing keeps it.
                    let regime = if o.regime_sized { inner.regime_for_sizing(&env) } else { None };
                    let plan = OrderPlan { regime: regime.map(|r| tradoor_engine::RegimeApplied { state: r.state, probability: r.probability, multiplier: r.multiplier, full_qty: None }), ..plan };
                    let pos_id = inner.next_id(&env, &market);
                    let entry_no = inner.st.items.get(&market).map_or(0, |i| i.entries) + 1;
                    let trigger = o.trigger;
                    let preview = exit_plan.clone();
                    let mut target_warning: Option<String> = None;
                    let res = match (&rungs, &independent) {
                        (_, Some((l, exits, _, dist))) => inner.place_rungs(&env, &pos_id, &market, &plan, l, exits, product == BProduct::Mtf, entry_no, *dist),
                        (Some(l), _) => inner.place_ladder(&env, &pos_id, &market, &plan, l, product == BProduct::Mtf, entry_no, exit_plan, entry.as_ref()),
                        (None, None) => inner.place_entry(&env, pos_id.clone(), &market, plan, kind, trigger, ItemProduct::Auto, product == BProduct::Mtf, entry_no, None, "manual", exit_plan, EntryLink::default()).map(|(st, outs)| (st, outs, None)),
                    };
                    match res {
                        Ok((st, outs, partial)) => {
                            // A filled rung's stop (and its fill's journal lines) go in, a partial ladder's too.
                            for out in outs {
                                inner.apply(&env, out);
                            }
                            if let Some(t) = o.target {
                                // Every rung of a ladder; the position too once one filled.
                                let mut on_entry = false;
                                for e in inner.st.pending.iter_mut().filter(|e| e.pos_id == pos_id) {
                                    e.target = Some(t);
                                    on_entry = true;
                                }
                                if (!on_entry || rungs.is_some())
                                    && let Some(i) = inner.pos_index(&pos_id)
                                    && let Err(why) = inner.st.positions[i].p.set_target(Some(t))
                                {
                                    // Filled at or past the target (a market buy's slippage): kept on its stop, no target, and said so.
                                    let p = &inner.st.positions[i].p;
                                    let (market, id, entry, ltp) = (p.market.clone(), p.id.clone(), p.entry, p.ltp);
                                    let w = format!("Filled at ₹{entry:.2}, at or past the target ₹{t:.2}: no target set, the position is on its stop. Set a new target from Positions");
                                    inner.journal_value(&env, json!({ "type": "targetNotSet", "ts": env.now, "market": market, "positionId": id, "target": t, "entry": entry, "last": ltp, "why": why }));
                                    target_warning = Some(w);
                                }
                                inner.mark();
                            }
                            let mut v = json!({ "ok": true, "orderId": st.id.0, "status": st.status, "positionId": pos_id, "message": st.message });
                            if let Some((l, _, risk, _)) = &independent {
                                // The ladder is no position: each rung's is its own (`{ladderId}-r{n}`) once it fills.
                                v["positionId"] = Value::Null;
                                v["ladderId"] = json!(pos_id);
                                v["message"] = json!(format!("{} buys ₹{:.2} → ₹{:.2} · avg ₹{:.2} · {} sh · risk ₹{:.0}", l.rungs.len(), l.top(), l.bottom(), l.avg, l.qty(), risk));
                                if let Some(b) = inner.st.ladders.iter().find(|b| b.id == pos_id) {
                                    v["rungs"] = ladder_rungs_json(b);
                                }
                                if !l.warnings.is_empty() {
                                    v["warnings"] = json!(l.warnings);
                                }
                            }
                            if let Some(l) = &rungs {
                                v["ladderId"] = json!(pos_id);
                                v["message"] = json!(format!("{} buys ₹{:.2}–₹{:.2} · avg ₹{:.2} · {} sh", l.rungs.len(), l.top(), l.bottom(), l.avg, l.qty()));
                                if let Some(b) = inner.st.ladders.iter().find(|b| b.id == pos_id) {
                                    v["rungs"] = ladder_rungs_json(b);
                                }
                                if !l.warnings.is_empty() {
                                    v["warnings"] = json!(l.warnings);
                                }
                            }
                            if let Some(plan) = preview {
                                // The position's plan once filled (sized on the fill), else the preview on the order's figures; a ladder's on all its rungs.
                                let filled = inner.pos_index(&pos_id).filter(|_| rungs.is_none()).map(|i| &inner.st.positions[i].p).and_then(|p| p.exit_plan.as_ref().map(|x| plan_json(x, p.entry, p.qty, p.stop, p.stop_qty())));
                                let shown = filled.unwrap_or_else(|| plan_json(&plan, reference, o.qty, stop, o.qty));
                                let mut warnings = v["warnings"].as_array().cloned().unwrap_or_default();
                                warnings.extend(shown["warnings"].as_array().cloned().unwrap_or_default());
                                v["warnings"] = Value::Array(warnings);
                                v["exitPlan"] = shown;
                            }
                            if let Some((level, buffer, on, validity)) = breakout {
                                let id = inner.add_breakout(&env, ManualOrder { tag: None, ..o.clone() }, level, buffer, on, validity, Some(st.id.0.clone()), Some(pos_id.clone()));
                                v["breakoutId"] = json!(id);
                            }
                            if let Some(w) = partial {
                                v["status"] = json!("partial");
                                v["message"] = json!(w.clone());
                                let mut warnings = v["warnings"].as_array().cloned().unwrap_or_default();
                                warnings.insert(0, json!(w));
                                v["warnings"] = Value::Array(warnings);
                            }
                            if let Some(w) = target_warning.take() {
                                let mut warnings = v["warnings"].as_array().cloned().unwrap_or_default();
                                warnings.push(json!(w));
                                v["warnings"] = Value::Array(warnings);
                            }
                            v
                        }
                        Err(why) => return Err(conflict(why)),
                    }
                } else {
                    let mut v = self.plain(&env, inner, &market, Side::Buy, o.qty, kind, product, o.price, o.trigger, today)?;
                    if let Some((level, buffer, on, validity)) = breakout {
                        let id = inner.add_breakout(&env, ManualOrder { tag: None, ..o.clone() }, level, buffer, on, validity, v["orderId"].as_str().map(str::to_string), None);
                        v["breakoutId"] = json!(id);
                    }
                    v
                }
            }
            "sell" => {
                if inner.open_in(&market) {
                    return Err(conflict("A managed paper position is open in this stock: exit it from Positions"));
                }
                let held = inner.held(&market, product);
                let selling = inner.resting_sells(&market, product);
                if (o.qty as i64) > held - selling {
                    return Err(conflict(format!("Only {} held in that product, {} already on sell orders: a sell may not go short", held.max(0), selling)));
                }
                self.plain(&env, inner, &market, Side::Sell, o.qty, kind, product, o.price, o.trigger, today)?
            }
            _ => return Err(ApiError::bad_request("side must be buy or sell")),
        };
        // IOC: what did not fill at once is cancelled (an entry's position with it).
        if ioc && let Some(id) = answer["orderId"].as_str().map(str::to_string) {
            let oid = OrderId(id.clone());
            if inner.broker.order(&oid).is_ok_and(|st| is_open(st.status)) && inner.broker.cancel_order(&oid).is_ok() {
                inner.journal_value(&env, json!({ "type": "paperCancel", "ts": env.now, "market": market, "orderId": id, "ioc": true }));
                inner.expire(&env);
                answer["status"] = json!("cancelled");
                answer["message"] = json!("IOC: not filled at once, so cancelled");
            }
        }
        if let Some(t) = tag {
            inner.st.client_tags.retain(|_, (d, _)| *d == today);
            inner.st.client_tags.insert(t, (today, answer.clone()));
            inner.mark();
        }
        self.after(inner);
        Ok(answer)
    }

    /// A completed 5-min bar: armed breakouts of `market` that closed above
    /// their level place their limit now, checked as a fresh order (the
    /// session, the kill switch, the risk limits); one refused ends.
    fn breakouts_on_bar(&self, env: &Env, inner: &mut Inner, market: &str, bar: &Candle) {
        let closed_at = bar.open_time + 5 * MINUTE;
        let due: Vec<usize> = (0..inner.st.breakouts.len())
            .filter(|&i| {
                let b = &inner.st.breakouts[i];
                b.market == market && b.status == EntryStatus::Armed && b.on == BreakoutOn::Close5m && closed_at > b.created && bar.close > b.level + 1e-9
            })
            .collect();
        for i in due {
            let order = inner.st.breakouts[i].order.clone();
            let got = self.order_in(env, inner, order);
            let b = &mut inner.st.breakouts[i];
            let v = match got {
                Ok(a) => {
                    b.status = EntryStatus::Working;
                    b.order_id = a["orderId"].as_str().map(str::to_string);
                    b.position_id = a["positionId"].as_str().map(str::to_string);
                    json!({ "type": "breakoutTriggered", "ts": env.now, "market": market, "breakoutId": b.id, "close": bar.close, "level": b.level, "limit": b.order.price, "orderId": b.order_id, "positionId": b.position_id })
                }
                Err(e) => {
                    b.status = EntryStatus::Ended;
                    b.reason = Some(format!("Refused when it fired: {}", e.1));
                    json!({ "type": "breakoutDone", "ts": env.now, "market": market, "breakoutId": b.id, "status": b.status, "reason": b.reason })
                }
            };
            if let (Some(oid), Some(id)) = (b.order_id.clone(), Some(b.id.clone()))
                && let Some(e) = inner.st.pending.iter_mut().find(|e| e.order_id == oid)
            {
                e.breakout = Some(id);
            }
            inner.journal_value(env, v);
            inner.mark();
        }
    }

    /// Breakouts on touch kept until cancelled: placed again in the session
    /// after the one their order expired in, once today has a price below
    /// the level (above it, the breakout is over: ended).
    fn breakouts_replace(&self, env: &Env, inner: &mut Inner) {
        let today = env.today();
        let Some(open) = self.clock.session_open_ms(today).filter(|_| self.clock.is_trading_day(today)) else { return };
        if env.now < open || env.now >= today.at_minute(inner.settings.square_off.minutes()) {
            return;
        }
        for i in 0..inner.st.breakouts.len() {
            let b = &inner.st.breakouts[i];
            if b.status != EntryStatus::Armed || b.on != BreakoutOn::Touch {
                continue;
            }
            let (_, Some(last)) = env.day(&b.market) else { continue };
            let (level, order) = (b.level, b.order.clone());
            let got = if last >= level - 1e-9 { Err(format!("The price ({last:.2}) is already above the level")) } else { self.order_in(env, inner, order).map_err(|e| e.1) };
            let b = &mut inner.st.breakouts[i];
            match got {
                Ok(a) => {
                    b.status = EntryStatus::Working;
                    b.order_id = a["orderId"].as_str().map(str::to_string);
                    b.position_id = a["positionId"].as_str().map(str::to_string);
                }
                Err(why) => {
                    b.status = EntryStatus::Ended;
                    b.reason = Some(why);
                }
            }
            let v = json!({ "type": "breakoutPlaced", "ts": env.now, "market": b.market, "breakoutId": b.id, "status": b.status, "orderId": b.order_id, "reason": b.reason });
            if let Some(oid) = b.order_id.clone() {
                let id = b.id.clone();
                if let Some(e) = inner.st.pending.iter_mut().find(|e| e.order_id == oid) {
                    e.breakout = Some(id);
                }
            }
            inner.journal_value(env, v);
            inner.mark();
        }
    }

    /// `GET /api/trade/entries`: the breakouts (armed, working, and today's
    /// done ones) and today's ladders with each rung's state, for the chart.
    pub fn entries_view(&self) -> Value {
        let inner = self.lock();
        json!({
            "breakouts": inner.st.breakouts.iter().map(breakout_json).collect::<Vec<_>>(),
            "ladders": inner.st.ladders.iter().map(|l| ladder_json(l, &inner)).collect::<Vec<_>>(),
        })
    }

    /// `POST /api/trade/entries/{id}/cancel`: a breakout no longer waits
    /// (its order cancelled), or a ladder's unfilled rungs are cancelled —
    /// the shares it bought stay, with their stop.
    pub fn cancel_entry(&self, id: &str) -> Result<Value, ApiError> {
        let env = self.env();
        let mut inner = self.lock();
        if let Some(i) = inner.st.breakouts.iter().position(|b| b.id == id) {
            let b = inner.st.breakouts[i].clone();
            if !matches!(b.status, EntryStatus::Armed | EntryStatus::Working) {
                return Err(conflict("This breakout is no longer waiting"));
            }
            if let Some(oid) = b.order_id.clone().map(OrderId) {
                match inner.broker.order(&oid) {
                    Ok(st) if st.status == OrderStatus::Filled => {
                        for o in inner.fill_of_state(&env, &st) {
                            inner.apply(&env, o);
                        }
                    }
                    Ok(st) if is_open(st.status) => {
                        let _ = inner.broker.cancel_order(&oid);
                    }
                    _ => {}
                }
            }
            let filled = b.order_id.as_ref().is_some_and(|o| inner.st.handled.contains(o));
            let b = &mut inner.st.breakouts[i];
            b.status = if filled { EntryStatus::Filled } else { EntryStatus::Cancelled };
            let v = json!({ "type": "breakoutDone", "ts": env.now, "market": b.market, "breakoutId": b.id, "status": b.status, "owner": true });
            inner.journal_value(&env, v);
            inner.expire(&env);
            inner.mark();
            self.after(&mut inner);
            return Ok(json!({ "ok": true, "status": if filled { "filled" } else { "cancelled" } }));
        }
        let l = inner.st.ladders.iter().position(|l| l.id == id).ok_or_else(|| ApiError::not_found("no such breakout or ladder"))?;
        let working: Vec<(usize, String)> = inner.st.ladders[l].rungs.iter().enumerate().filter(|(_, r)| r.status == EntryStatus::Working).filter_map(|(k, r)| Some((k, r.order_id.clone()?))).collect();
        if working.is_empty() {
            return Err(conflict("This ladder has no leg working"));
        }
        let mut cancelled = 0;
        for (k, oid) in working {
            let oid = OrderId(oid);
            match inner.broker.order(&oid) {
                Ok(st) if st.status == OrderStatus::Filled => {
                    // Filled before it could go: its shares join the position (and its stop).
                    for o in inner.fill_of_state(&env, &st) {
                        inner.apply(&env, o);
                    }
                }
                Ok(st) if is_open(st.status) => {
                    if inner.broker.cancel_order(&oid).is_ok() {
                        inner.st.ladders[l].rungs[k].status = EntryStatus::Cancelled;
                        inner.st.pending.retain(|e| e.order_id != oid.0);
                        cancelled += 1;
                    }
                }
                _ => inner.st.ladders[l].rungs[k].status = EntryStatus::Cancelled,
            }
        }
        let b = &inner.st.ladders[l];
        let filled: u32 = b.rungs.iter().filter(|r| r.status == EntryStatus::Filled).map(|r| r.qty).sum();
        let v = json!({ "type": "ladderCancelled", "ts": env.now, "market": b.market, "ladderId": b.id, "cancelled": cancelled, "filledQty": filled });
        inner.journal_value(&env, v);
        inner.mark();
        self.after(&mut inner);
        Ok(json!({ "ok": true, "cancelled": cancelled, "filledQty": filled }))
    }

    /// What the chart's ticket needs of a stock (`GET /api/trade/instrument?market=`):
    /// its tick, last price, MTF eligibility and leverage, whether NSE trades
    /// now, and how much of it the paper account holds by product (what a sell may close).
    pub fn instrument_view(&self, market: &str) -> Value {
        let env = self.env();
        let inner = self.lock();
        let mtf = self.info.mtf(market).or_else(|| inner.daily.get(market).and_then(|d| d.mtf));
        let today = env.today();
        let open = self.clock.session_open_ms(today).zip(self.clock.session_close_ms(today)).is_some_and(|(a, b)| env.now >= a && env.now < b);
        let held = |p: BProduct| (inner.held(market, p) - inner.resting_sells(market, p)).max(0);
        json!({
            "market": market,
            "symbol": symbol(market),
            "tick": env.tick(market),
            "last": env.last(market),
            "mtf": { "eligible": mtf.is_some(), "leverage": mtf.flatten() },
            "misLeverage": inner.broker.config().mis_leverage,
            "open": open,
            "sellable": { "intraday": held(BProduct::Intraday), "cnc": held(BProduct::Cnc), "mtf": held(BProduct::Mtf) },
            "managed": inner.open_in(market),
        })
    }

    /// The paper orders working now (`GET /api/trade/orders`), for the chart's
    /// order lines: each with its position and role where it is a managed one's.
    pub fn orders_view(&self) -> Value {
        let inner = self.lock();
        let mut list: Vec<Value> = inner
            .broker
            .open_orders()
            .into_iter()
            .filter_map(|st| {
                let r = inner.st.orders.get(&st.id.0)?;
                let target = r.pos_id.as_ref().and_then(|id| inner.st.pending.iter().find(|e| &e.pos_id == id)).and_then(|e| e.target);
                let stop = r.pos_id.as_ref().and_then(|id| inner.st.pending.iter().find(|e| &e.pos_id == id)).map(|e| e.plan.stop);
                let regime = r.pos_id.as_ref().filter(|_| r.role == Some(OrderRole::Entry)).and_then(|id| inner.st.pending.iter().find(|e| &e.pos_id == id)).and_then(|e| e.plan.regime);
                Some(json!({
                    "id": st.id.0,
                    "market": st.request.market,
                    "symbol": symbol(&st.request.market),
                    "side": st.request.side,
                    "qty": st.request.qty,
                    "filledQty": st.filled_qty,
                    "kind": match st.request.kind { OrderKind::Limit => "limit", OrderKind::Market => "market", OrderKind::Sl => "sl", OrderKind::SlM => "slm" },
                    "price": st.request.price,
                    "trigger": st.request.trigger,
                    "product": st.request.product,
                    "status": st.status,
                    "positionId": r.pos_id,
                    "role": r.role.map(role_name),
                    "stop": stop,
                    "target": target,
                    "updated": st.updated_ms,
                    "regime": regime,
                }))
                .map(|mut v| {
                    // A ladder's rung stop: the rung whose shares it covers.
                    if let Some(k) = r.rung {
                        v["rung"] = json!(k);
                    }
                    // A ladder's rung or a breakout's order: named so the chart draws it as one.
                    if let Some(e) = inner.st.pending.iter().find(|e| e.order_id == st.id.0) {
                        if let Some(k) = e.rung {
                            v["rung"] = json!(k);
                            v["ladderId"] = json!(e.ladder.as_ref().unwrap_or(&e.pos_id));
                        }
                        if let Some(b) = &e.breakout {
                            v["breakoutId"] = json!(b);
                        }
                    }
                    v
                })
            })
            .collect();
        list.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        Value::Array(list)
    }

    /// `POST /api/trade/orders/{id}/cancel`: a manual order, or a managed
    /// position's entry still working (the position never opens). A managed
    /// position's stop or exits are not cancelled here: move the stop or exit.
    pub fn cancel_order(&self, id: &str) -> Result<Value, ApiError> {
        let env = self.env();
        let mut inner = self.lock();
        let r = inner.st.orders.get(id).cloned().ok_or_else(|| ApiError::not_found("no such paper order"))?;
        let oid = OrderId(id.to_string());
        if !inner.broker.order(&oid).is_ok_and(|st| is_open(st.status)) {
            return Err(ApiError::not_found("That order is no longer working"));
        }
        if r.role.is_some_and(|role| role != OrderRole::Entry) {
            return Err(conflict("This order belongs to a managed position: move its stop or exit it from Positions"));
        }
        inner.broker.cancel_order(&oid).map_err(|e| conflict(e.to_string()))?;
        inner.journal_value(&env, json!({ "type": "paperCancel", "ts": env.now, "market": r.market, "orderId": id, "owner": true }));
        // The owner's cancel: a breakout's order is not placed again, a rung is cancelled.
        for b in inner.st.breakouts.iter_mut().filter(|b| b.order_id.as_deref() == Some(id) && b.status == EntryStatus::Working) {
            b.status = EntryStatus::Cancelled;
        }
        for r in inner.st.ladders.iter_mut().flat_map(|l| l.rungs.iter_mut()).filter(|r| r.order_id.as_deref() == Some(id) && r.status == EntryStatus::Working) {
            r.status = EntryStatus::Cancelled;
        }
        inner.expire(&env);
        inner.mark();
        self.after(&mut inner);
        Ok(json!({ "ok": true }))
    }

    /// `POST /api/trade/orders/{id}/modify` `{price?, trigger?}`: a working
    /// manual order, or a managed entry (its risk to the stop checked again,
    /// as at its placing). Dragging an order line on the chart lands here.
    pub fn modify_order(&self, id: &str, price: Option<f64>, trigger: Option<f64>) -> Result<Value, ApiError> {
        let env = self.env();
        let mut inner = self.lock();
        let s = inner.settings.clone();
        let r = inner.st.orders.get(id).cloned().ok_or_else(|| ApiError::not_found("no such paper order"))?;
        let oid = OrderId(id.to_string());
        let st = inner.broker.order(&oid).ok().filter(|st| is_open(st.status)).ok_or_else(|| ApiError::not_found("That order is no longer working"))?;
        if r.role.is_some_and(|role| role != OrderRole::Entry) {
            return Err(conflict("This order belongs to a managed position: move its stop from Positions or the chart's stop line"));
        }
        let positive = |v: Option<f64>| v.filter(|p| p.is_finite() && *p > 0.0);
        let tick = env.tick(&st.request.market);
        let on_tick = |v: f64| (v / tick).round() * tick;
        let price = positive(price).map(on_tick).map(money);
        let trigger = positive(trigger).map(on_tick).map(money);
        let kind = st.request.kind;
        let price = price.filter(|_| matches!(kind, OrderKind::Limit | OrderKind::Sl));
        let trigger = trigger.filter(|_| matches!(kind, OrderKind::Sl | OrderKind::SlM));
        if price.is_none() && trigger.is_none() {
            return Err(ApiError::bad_request("nothing to change: a limit order takes a price, a stop order a trigger"));
        }
        let mut moved = None;
        if let Some(at) = r.pos_id.as_ref().and_then(|pid| inner.st.pending.iter().position(|e| e.order_id == id).or_else(|| inner.st.pending.iter().position(|e| &e.pos_id == pid && e.rung.is_none()))) {
            // An entry: the new price against its stop and target, and the risk cap.
            let e = inner.st.pending[at].clone();
            let reference = match kind {
                OrderKind::SlM => trigger.or(st.request.trigger),
                _ => price.or(st.request.price),
            }
            .unwrap_or(e.plan.entry_limit);
            if reference <= e.plan.stop {
                return Err(conflict("The entry must stay above its stop"));
            }
            // A stop buy fills at about its trigger: the trigger too stays over the stop.
            if trigger.or(st.request.trigger).is_some_and(|tr| matches!(kind, OrderKind::Sl | OrderKind::SlM) && tr <= e.plan.stop + 1e-9) {
                return Err(conflict("The entry's trigger must stay above its stop"));
            }
            if e.target.is_some_and(|t| reference >= t) {
                return Err(conflict("The entry must stay below its target"));
            }
            let risk_rs = (reference - e.plan.stop) * e.plan.qty as f64;
            let cap = s.capital * s.risk_pct / 100.0;
            if risk_rs > cap + 1e-6 {
                return Err(conflict(format!("Risk {risk_rs:.2} would be over {}% of capital ({cap:.2})", s.risk_pct)));
            }
            // More risk than it had: the book's limits (open risk, daily loss) again, as at its placing.
            let more = risk_rs - (e.plan.entry_limit - e.plan.stop).max(0.0) * e.plan.qty as f64;
            if more > 1e-6 {
                let positions = inner.risk_positions(&env);
                if let Err(b) = inner.st.risk.check_entry(&s, &positions, more) {
                    return Err(conflict(b.reason));
                }
            }
            moved = Some((at, reference, risk_rs));
        }
        let out = inner.broker.modify_order(&oid, OrderModify { price, trigger, ..OrderModify::default() }).map_err(|e| conflict(e.to_string()))?;
        // The entry's figures change only once the broker took the change (a refusal leaves them as they were).
        if let Some((at, reference, risk_rs)) = moved {
            let p = &mut inner.st.pending[at].plan;
            p.entry_limit = reference;
            p.risk_per_share = reference - p.stop;
            p.risk_rs = risk_rs;
            p.risk_pct = risk_rs / s.capital * 100.0;
            p.notional = reference * p.qty as f64;
        }
        // A breakout's order moved: placed again (until cancelled) where it is now.
        for b in inner.st.breakouts.iter_mut().filter(|b| b.order_id.as_deref() == Some(id)) {
            if let Some(t) = trigger {
                (b.level, b.order.trigger) = (t, Some(t));
            }
            if let Some(p) = price {
                b.order.price = Some(p);
            }
        }
        for r in inner.st.ladders.iter_mut().flat_map(|l| l.rungs.iter_mut()).filter(|r| r.order_id.as_deref() == Some(id)) {
            if let Some(p) = price {
                r.price = p;
            }
        }
        inner.mark();
        if out.status == OrderStatus::Filled {
            for o in inner.fill_of_state(&env, &out) {
                inner.apply(&env, o);
            }
        }
        self.after(&mut inner);
        Ok(json!({ "ok": true, "status": out.status }))
    }

    /// `POST /api/trade/positions/{id}/target` `{target}` (null clears): the
    /// owner's take-profit on a managed position, or on its entry still working.
    pub fn set_target(&self, id: &str, target: Option<f64>) -> Result<Value, ApiError> {
        let mut inner = self.lock();
        let planned = inner.st.pending.iter().any(|e| e.pos_id == id && e.exit_plan.is_some()) || inner.pos_index(id).is_some_and(|i| inner.st.positions[i].p.exit_plan.is_some());
        if planned {
            return Err(conflict("This position has an exit plan: its targets come from the plan"));
        }
        if let Some(tick) = inner.st.pending.iter().find(|e| e.pos_id == id).map(|e| e.plan.tick) {
            // On the tick, up, as a position's target is.
            let target = target.map(|t| if t.is_finite() { ceil_tick(t, tick) } else { t });
            if let Some(t) = target
                && inner.st.pending.iter().any(|e| e.pos_id == id && !(t.is_finite() && t > e.plan.entry_limit))
            {
                return Err(conflict("The target must be above the entry price"));
            }
            // Every rung of a ladder, and its position once a rung filled.
            for e in inner.st.pending.iter_mut().filter(|e| e.pos_id == id) {
                e.target = target;
            }
            if let Some(i) = inner.pos_index(id).filter(|&i| inner.st.positions[i].p.is_open() && inner.st.positions[i].p.exit.is_none()) {
                inner.st.positions[i].p.set_target(target).map_err(conflict)?;
            }
        } else {
            let idx = inner.pos_index(id).filter(|&i| inner.st.positions[i].p.is_open()).ok_or_else(|| ApiError::not_found("no such open position"))?;
            if inner.st.positions[idx].p.exit.is_some() {
                return Err(conflict("An exit is already working"));
            }
            inner.st.positions[idx].p.set_target(target).map_err(conflict)?;
        }
        inner.mark();
        self.after(&mut inner);
        Ok(json!({ "ok": true }))
    }

    /// A paper order with no managed position.
    #[allow(clippy::too_many_arguments)]
    fn plain(&self, env: &Env, inner: &mut Inner, market: &str, side: Side, qty: u32, kind: OrderKind, product: BProduct, price: Option<f64>, trigger: Option<f64>, today: IstDate) -> Result<Value, ApiError> {
        inner.st.seq += 1;
        let tag = format!("m{}-{}:manual:1", super::store::ymd(today), inner.st.seq);
        let price = if matches!(kind, OrderKind::Limit | OrderKind::Sl) { price } else { None };
        let trigger = if matches!(kind, OrderKind::Sl | OrderKind::SlM) { trigger } else { None };
        inner.note_avgs(Some(market));
        let st = inner.broker.place_order(OrderRequest { market: market.to_string(), side, qty, kind, product, price, trigger, tag });
        if st.status == OrderStatus::Rejected {
            return Err(conflict(format!("The paper broker refused the order: {}", st.message.unwrap_or_default())));
        }
        inner.st.orders.insert(st.id.0.clone(), OrderRef { market: market.to_string(), pos_id: None, role: None, rung: None });
        inner.mark();
        if st.status == OrderStatus::Filled {
            for o in inner.fill_of_state(env, &st) {
                inner.apply(env, o);
            }
        }
        Ok(json!({ "ok": true, "orderId": st.id.0, "status": st.status, "positionId": null, "message": st.message }))
    }

    pub fn exit_presets(&self) -> Value {
        presets_json(&self.lock().settings)
    }

    /// `POST /api/trade/exit-plan/check`: the ticket's exit plan checked and
    /// sized as the order would be (the same plain-English refusals and
    /// warnings), without placing anything: the plan's targets with their
    /// shares and rupees, or 400 with the reason.
    pub fn check_exit_plan(&self, c: &ExitPlanCheck) -> Result<Value, ApiError> {
        let env = self.env();
        let s = self.lock().settings.clone();
        let intraday = match c.product.as_str() {
            "intraday" => true,
            "mtf" => false,
            _ => return Err(ApiError::bad_request("An exit plan goes with an intraday or MTF buy that has a stop")),
        };
        if c.qty == 0 {
            return Err(ApiError::bad_request("qty must be at least 1"));
        }
        let (tick, lot) = (env.tick(&c.market), env.lot(&c.market));
        if !c.qty.is_multiple_of(lot) {
            return Err(ApiError::bad_request(format!("The quantity must be whole lots of {lot}")));
        }
        let ctx = PlanContext { dir: Dir::Long, entry: c.entry, stop: floor_tick(c.stop, tick), qty: c.qty, lot, tick, now_ms: env.now, intraday, square_off: s.square_off };
        let plan = c.exit_plan.expanded(&s).and_then(|e| e.plan(&ctx)).map_err(ApiError::bad_request)?;
        Ok(plan_json(&plan, c.entry, c.qty, ctx.stop, c.qty))
    }

    pub fn positions_view(&self) -> Value {
        let inner = self.lock();
        let mut list: Vec<&Pos> = inner.st.positions.iter().collect();
        list.sort_by_key(|p| (!p.p.is_open(), std::cmp::Reverse(p.p.opened)));
        Value::Array(
            list.into_iter()
                .map(|p| {
                    let mut v = position_json(p);
                    if !p.rungs.is_empty() {
                        v["stops"] = rung_stops_json(&inner, p);
                    }
                    v
                })
                .collect(),
        )
    }

    pub fn exit(&self, id: &str, qty: Option<u32>) -> Result<Value, ApiError> {
        let env = self.env();
        let mut inner = self.lock();
        let s = inner.settings.clone();
        let idx = inner.pos_index(id).filter(|&i| inner.st.positions[i].p.is_open()).ok_or_else(|| ApiError::not_found("no such open position"))?;
        let p = &mut inner.st.positions[idx].p;
        if p.exit.is_some() {
            return Err(conflict("An exit is already working"));
        }
        let held = p.qty;
        let out = match qty {
            Some(0) => return Err(ApiError::bad_request("qty must be at least 1")),
            Some(q) if q < held => {
                if p.partial.is_some() {
                    return Err(conflict("A partial sell is already working"));
                }
                let limit = tradoor_engine::price::sell_limit(p.ltp, s.entry_limit_pct, p.tick);
                p.partial = Some(PendingPartial { qty: q, limit });
                let ev = JournalEvent::Partial { ts: env.now, market: p.market.clone(), position_id: p.id.clone(), qty: q, limit, at: p.ltp, reason: "The owner's partial exit".into() };
                let modify = Action::ModifyStop { position_id: p.id.clone(), market: p.market.clone(), qty: p.stop_qty(), trigger: p.stop, limit: p.sl_limit };
                Outcome { actions: vec![Action::PartialExit { position_id: p.id.clone(), market: p.market.clone(), qty: q, limit }, modify], events: vec![ev], realised: 0.0 }
            }
            _ => p.exit(ExitReason::Manual, env.now, &s),
        };
        inner.apply(&env, out);
        self.after(&mut inner);
        Ok(json!({ "ok": true }))
    }

    pub fn set_stop(&self, id: &str, stop: f64, force: bool) -> Result<Value, ApiError> {
        let env = self.env();
        let mut inner = self.lock();
        let s = inner.settings.clone();
        let idx = inner.pos_index(id).filter(|&i| inner.st.positions[i].p.is_open()).ok_or_else(|| ApiError::not_found("no such open position"))?;
        if inner.st.positions[idx].p.exit.is_some() {
            return Err(conflict("An exit is already working"));
        }
        let out = inner.st.positions[idx].p.set_stop(stop, force, env.now, &s).map_err(conflict)?;
        inner.apply(&env, out);
        self.after(&mut inner);
        Ok(json!({ "ok": true }))
    }

    pub fn risk_view(&self) -> Value {
        let env = self.env();
        let mut inner = self.lock();
        let s = inner.settings.clone();
        let positions = inner.book_positions(&env);
        let snap = inner.st.risk.snapshot(&s, &positions);
        let mut v = serde_json::to_value(snap).unwrap_or(Value::Null);
        if let Some(o) = v.as_object_mut() {
            o.insert("paper".into(), inner.paper_json());
        }
        v
    }

    /// The paper account's starting cash and whether it is flat: `paperCapital`
    /// and `paperFlat` in `PUT /api/trade/settings`'s answer, so the web can
    /// offer a reset when the capital saved differs.
    pub fn paper_capital(&self) -> (f64, bool) {
        let inner = self.lock();
        (inner.broker.config().capital, inner.paper_flat())
    }

    /// `POST /api/trade/paper/reset`: a fresh paper account of `capital` (the
    /// settings' when `None`). Refused (409) while a position is open or an
    /// order works, unless `force`: then every order is cancelled and every
    /// position closed at the last price first. The account it replaces is
    /// kept in `archive/{stamp}/` (`state.json`, `paper.json`).
    #[cfg(test)]
    pub fn reset_paper(&self, capital: Option<f64>, force: bool) -> Result<Value, ApiError> {
        self.reset_paper_with(capital, force, None)
    }

    /// [`Self::reset_paper`] with the new account's market-order slippage
    /// (basis points, 0 to [`MAX_SLIPPAGE_BPS`]; `None` keeps the old one's).
    pub fn reset_paper_with(&self, capital: Option<f64>, force: bool, slippage_bps: Option<f64>) -> Result<Value, ApiError> {
        let env = self.env();
        let mut inner = self.lock();
        let capital = capital.unwrap_or(inner.settings.capital);
        if !(capital.is_finite() && capital > 0.0 && capital <= 1e12) {
            return Err(ApiError::bad_request(format!("capital must be more than 0 and at most 1e12 (got {capital})")));
        }
        if let Some(bps) = slippage_bps
            && !(bps.is_finite() && (0.0..=MAX_SLIPPAGE_BPS).contains(&bps))
        {
            return Err(ApiError::bad_request(format!("slippageBps must be 0 to {MAX_SLIPPAGE_BPS} (got {bps})")));
        }
        if !inner.paper_flat() {
            if !force {
                return Err(conflict("Exit or close your paper positions first"));
            }
            let closed = inner.close_all(&env);
            if let Err(why) = closed.and_then(|()| if inner.paper_flat() { Ok(()) } else { Err("Some paper positions or orders are still open: try again".into()) }) {
                self.after(&mut inner);
                return Err(conflict(why));
            }
        }
        // The account it replaces, as it is now (closings included), kept aside.
        let (state, paper) = match (serde_json::to_vec(&inner.st), inner.broker.snapshot()) {
            (Ok(state), Ok(paper)) => (state, paper),
            _ => return Err(ApiError(axum::http::StatusCode::INTERNAL_SERVER_ERROR, "the paper account could not be saved aside".into())),
        };
        // Its journal lines so far go to the day's file before the reset's.
        self.save(&mut inner, false);
        let dir = self.store.archive_dir(&archive_stamp(env.now));
        self.store.private_dir(dir.clone());
        self.store.write(dir.join("state.json"), state);
        self.store.write(dir.join("paper.json"), paper.into_bytes());
        inner.reset_paper(&env, capital, force, slippage_bps);
        tracing::info!(forced = force, "trade: the paper account was reset");
        self.after(&mut inner);
        Ok(json!({ "ok": true, "capital": capital }))
    }

    pub fn review_view(&self) -> Value {
        let inner = self.lock();
        let mut rows: Vec<&ReviewDecision> = inner.st.reviews.values().filter(|d| inner.pos_index(&d.position_id).is_some_and(|i| inner.st.positions[i].p.is_open())).collect();
        rows.sort_by(|a, b| a.position_id.cmp(&b.position_id));
        Value::Array(rows.into_iter().map(|d| json!({ "positionId": d.position_id, "market": d.market, "carry": d.carry, "checks": d.checks, "reasons": d.reasons, "decidedBy": d.decided_by })).collect())
    }

    pub fn override_review(&self, id: &str, carry: bool) -> Result<Value, ApiError> {
        let env = self.env();
        let mut inner = self.lock();
        let today = env.today();
        let square_at = today.at_minute(inner.settings.square_off.minutes());
        if inner.st.squared == Some(today) || env.now >= square_at {
            return Err(conflict(format!("The square-off ({}) has passed", inner.settings.square_off)));
        }
        let idx = inner.pos_index(id).filter(|&i| inner.st.positions[i].p.is_open() && inner.st.positions[i].p.product == Product::Mis).ok_or_else(|| ApiError::not_found("no open intraday position by that id"))?;
        if carry && inner.st.positions[idx].p.manual {
            return Err(conflict(format!("A manual order is not carried to MTF: its intraday position is squared off at {}", inner.settings.square_off)));
        }
        // Eligibility and margin are checked now (they can change after 15:00).
        let now = inner.review_one(&env, idx);
        if carry && !(now.checks.mtf && now.checks.margin) {
            let why = if !now.checks.mtf { "it is not on the MTF list" } else { "the paper account has not the margin to hold it as MTF" };
            return Err(conflict(format!("It cannot be carried: {why}")));
        }
        let base = inner.st.reviews.get(id).cloned().unwrap_or(now);
        let d = base.overridden(carry);
        inner.journal(&env, &d.event(env.now));
        inner.st.reviews.insert(id.to_string(), d);
        inner.mark();
        self.after(&mut inner);
        Ok(json!({ "ok": true }))
    }

    pub fn kill(&self) -> Value {
        let env = self.env();
        let mut inner = self.lock();
        inner.kill(&env);
        tracing::warn!("trade: the kill switch was used");
        self.after(&mut inner);
        json!({ "ok": true })
    }

    /// `trade` in the owner's `/api/broker/status`.
    pub fn status(&self) -> Value {
        let mut inner = self.lock();
        let env = self.env();
        let today = env.today();
        let s = inner.settings.clone();
        let open = inner.open_positions().len();
        let positions = inner.book_positions(&env);
        let locked = inner.st.risk.update_lock(&s, &positions);
        json!({ "mode": inner.global_mode(today), "paper": true, "openPositions": open, "locked": locked })
    }

    /// For tests: the state as it is.
    #[cfg(test)]
    pub fn with<T>(&self, f: impl FnOnce(&mut Inner) -> T) -> T {
        f(&mut self.lock())
    }
}

/// `book.json` as written: the state and the paper account of one moment.
#[derive(Deserialize)]
struct BookFile {
    #[serde(default)]
    generation: u64,
    state: Value,
    paper: Value,
}

/// The state and the paper account from `book.json`, or from the older
/// `state.json` + `paper.json` (then `legacy`). A state that cannot be read
/// beside a paper account that can starts empty: the restart's reconcile
/// rebuilds the positions from the paper broker's books.
fn read_book(store: &Store, prices: &Arc<dyn PriceSource>) -> (State, Option<PaperBroker>, u64, bool) {
    let restore = |j: String| match PaperBroker::restore(&j, prices.clone()) {
        Ok(b) => Some(b),
        Err(e) => {
            tracing::error!(error = %e, "trade: the paper account could not be read; a fresh one");
            None
        }
    };
    let state_of = |v: Result<State, serde_json::Error>| match v {
        Ok(s) => s,
        Err(e) => {
            tracing::error!(error = %e, "trade: the state could not be read; positions are rebuilt from the paper account");
            State::default()
        }
    };
    if let Some(bytes) = Store::read(&store.book_path()) {
        let read = match serde_json::from_slice::<BookFile>(&bytes) {
            Ok(b) => {
                let state = serde_json::from_value::<State>(b.state);
                let whole = state.is_ok();
                let paper = restore(b.paper.to_string());
                (state_of(state), paper.is_some() && whole, paper, b.generation)
            }
            Err(e) => {
                tracing::error!(error = %e, "trade: book.json could not be read; starting with a fresh paper account");
                (State::default(), false, None, 0)
            }
        };
        let (state, whole, paper, generation) = read;
        if !whole {
            // The next save replaces book.json: what could not be read is kept aside first, never lost.
            keep_aside(&store.book_path(), &bytes);
        }
        return (state, paper, generation, false);
    }
    let state = Store::read(&store.state_path()).map(|b| state_of(serde_json::from_slice(&b))).unwrap_or_default();
    let paper = Store::read(&store.paper_path()).and_then(|b| String::from_utf8(b).ok()).and_then(restore);
    let legacy = paper.is_some() || state.day.is_some();
    (state, paper, 0, legacy)
}

/// A copy of an unreadable `book.json` beside it, `book.unreadable-{ms}.json`
/// (0600), before the fresh book's first save replaces it.
fn keep_aside(path: &Path, bytes: &[u8]) {
    let aside = path.with_file_name(format!("book.unreadable-{}.json", tradoor_store::now_ms()));
    match tradoor_brokers::config::write_private(&aside, bytes) {
        Ok(()) => tracing::error!(file = %aside.display(), "trade: the unreadable book was kept aside"),
        Err(e) => tracing::error!(error = %e, "trade: the unreadable book could not be kept aside"),
    }
}

/// An archive folder's name: the IST time, `YYYYMMDD-HHMMSS-mmm`.
fn archive_stamp(now: i64) -> String {
    let ist = now + 19_800_000;
    let of_day = ist.rem_euclid(86_400_000);
    let (h, m, s, ms) = (of_day / 3_600_000, of_day / 60_000 % 60, of_day / 1000 % 60, of_day % 1000);
    format!("{}-{h:02}{m:02}{s:02}-{ms:03}", super::store::ymd(IstDate::of_ms(now)))
}

/// `POST /api/trade/orders`'s body: the paper broker's mapping of the chart
/// ticket's broker-agnostic order (`tradoor_brokers::order_model`,
/// docs/brokers/order-fields.md).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualOrder {
    pub market: String,
    pub side: String,
    pub qty: u32,
    pub kind: String,
    #[serde(default)]
    pub price: Option<f64>,
    #[serde(default)]
    pub trigger: Option<f64>,
    pub product: String,
    #[serde(default)]
    pub stop: Option<f64>,
    /// The owner's take-profit for the managed position (with `stop`).
    #[serde(default)]
    pub target: Option<f64>,
    /// `day` (default) or `ioc`.
    #[serde(default)]
    pub validity: Option<String>,
    /// Checked (at most the qty), not used: the paper broker shows no book.
    #[serde(default)]
    pub disclosed_qty: Option<u32>,
    /// After-market: refused on paper (live brokers, Phase E).
    #[serde(default)]
    pub amo: bool,
    /// The caller's idempotency key.
    #[serde(default)]
    pub tag: Option<String>,
    /// How the position comes off (docs/design/exit-plans.md); absent: all
    /// at `target` if one is sent, else the stop alone (a manual order is
    /// never managed by the rulebook).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_plan: Option<ExitPlanSpec>,
    /// A breakout or a scale-in ladder (docs/design/entries.md); absent: the order as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<EntrySpec>,
    /// The ticket sized the shares by risk scaled by the market regime (lib/regime
    /// `regimeQty`): the regime in force is kept with the position for the audit
    /// trail, when "Scale risk by market regime" is on and one is in force.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub regime_sized: bool,
}

/// `POST /api/trade/exit-plan/check`'s body: what the ticket would send.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExitPlanCheck {
    pub market: String,
    pub qty: u32,
    /// The entry the ticket expects (its limit, trigger or the last price).
    pub entry: f64,
    pub stop: f64,
    /// `intraday` or `mtf`.
    pub product: String,
    pub exit_plan: ExitPlanSpec,
}

fn position_json(p: &Pos) -> Value {
    let q = &p.p;
    let r = q.risk_per_share() * q.initial_qty as f64;
    let mut v = json!({
        "id": q.id,
        "market": q.market,
        "symbol": symbol(&q.market),
        "product": q.product,
        "qty": if q.is_open() { q.qty } else { q.initial_qty },
        "entry": q.entry,
        "initialStop": q.initial_stop,
        "stop": q.stop,
        "slLimit": q.sl_limit,
        "ltp": q.ltp,
        "pnl": tradoor_engine::price::money(q.pnl()),
        "r": tradoor_engine::price::money(r),
        "rMultiple": (q.r_multiple() * 100.0).round() / 100.0,
        "partialDone": q.partial_done,
        "trailing": q.trailing,
        "carried": q.carried,
        "mae": q.mae(),
        "mfe": q.mfe(),
        "opened": q.opened,
        "status": q.status,
        "exitReason": q.exit_reason,
        "target": q.target,
    });
    if q.manual {
        v["manual"] = json!(true);
    }
    if let Some(r) = &p.plan.regime {
        v["regime"] = json!(r);
    }
    if let Some(of) = &p.ladder {
        v["ladderId"] = json!(of.ladder);
        v["rung"] = json!(of.rung);
    }
    if let Some(plan) = &q.exit_plan {
        v["exitPlan"] = plan_json(plan, q.entry, if q.is_open() { q.qty } else { 0 }, q.stop, if q.is_open() { q.stop_qty() } else { 0 });
    }
    v
}

/// An exit plan as the web draws it: a line per target with its shares,
/// what it filled and its reward in rupees from the entry, the stop's (and
/// the trail's) level and quantity, and the warnings.
pub fn plan_json(plan: &ExitPlan, entry: f64, held: u32, stop: f64, stop_qty: u32) -> Value {
    let sign = if plan.dir == Dir::Long { 1.0 } else { -1.0 };
    let targets: Vec<Value> = plan
        .tranches
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let status = if t.qty == 0 {
                "dropped"
            } else if t.filled >= t.qty {
                "done"
            } else if t.working > 0 {
                "working"
            } else {
                "waiting"
            };
            json!({
                "target": i + 1,
                "of": t.of.iter().map(|x| x + 1).collect::<Vec<_>>(),
                "pct": t.pct,
                "price": t.price,
                "qty": t.qty,
                "filledQty": t.filled,
                "workingQty": t.working,
                "remainingQty": t.qty.saturating_sub(t.filled),
                "status": status,
                "rewardRs": money(sign * (t.price - entry) * t.qty as f64),
            })
        })
        .collect();
    json!({
        "preset": plan.preset,
        "dir": plan.dir,
        "targets": targets,
        "heldQty": held,
        "trailQty": held.saturating_sub(plan.unsold()),
        "stop": stop,
        "stopQty": stop_qty,
        "breakevenAfterTp1": plan.breakeven_after_tp1,
        "trail": plan.trail,
        "trailActive": plan.trail_on,
        "trailLevel": plan.trail_level,
        "timeExit": plan.time_exit,
        "deadline": plan.deadline,
        "barsSeen": plan.bars,
        "warnings": plan.all_warnings(),
    })
}

/// A ladder's position's stops (`stops` in `GET /api/trade/positions`), one
/// per filled rung in fill order: the rung, its working stop's shares (0 when
/// none works), its shares bought and still held, and its stop order's id and
/// status (`open`, `filled`, `cancelled`; null when it has none).
fn rung_stops_json(inner: &Inner, p: &Pos) -> Value {
    let ours: Vec<(String, u32)> = inner.st.orders.iter().filter(|(_, r)| r.pos_id.as_deref() == Some(p.p.id.as_str()) && r.role == Some(OrderRole::Stop)).filter_map(|(id, r)| Some((id.clone(), r.rung?))).collect();
    Value::Array(
        p.rungs
            .iter()
            .map(|l| {
                let states: Vec<OrderState> = ours.iter().filter(|(_, k)| *k == l.rung).filter_map(|(id, _)| inner.broker.order(&OrderId(id.clone())).ok()).collect();
                let st = states.iter().find(|s| is_open(s.status)).or_else(|| states.iter().find(|s| s.status == OrderStatus::Filled)).or_else(|| states.iter().max_by_key(|s| s.updated_ms));
                let qty = st.map_or(0, |s| if is_open(s.status) { s.request.qty } else if s.status == OrderStatus::Filled { s.filled_qty } else { 0 });
                json!({ "rung": l.rung, "qty": qty, "filledQty": l.filled, "heldQty": l.held, "orderId": st.map(|s| s.id.0.clone()), "status": st.map(|s| s.status) })
            })
            .collect(),
    )
}

fn breakout_json(b: &Breakout) -> Value {
    json!({
        "id": b.id,
        "market": b.market,
        "symbol": symbol(&b.market),
        "level": b.level,
        "buffer": b.buffer,
        "limit": b.order.price,
        "on": b.on,
        "validity": b.validity,
        "product": b.order.product,
        "qty": b.order.qty,
        "stop": b.order.stop,
        "target": b.order.target,
        "status": b.status,
        "orderId": b.order_id,
        "positionId": b.position_id,
        "reason": b.reason,
        "created": b.created,
    })
}

fn ladder_rungs_json(l: &LadderBook) -> Value {
    Value::Array(
        l.rungs
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let mut v = json!({ "n": i + 1, "price": r.price, "qty": r.qty, "status": r.status, "orderId": r.order_id, "fillPrice": r.fill_price });
                if l.independent {
                    v["stop"] = json!(r.stop);
                    v["target"] = json!(r.target);
                    v["positionId"] = json!(r.position_id);
                }
                v
            })
            .collect(),
    )
}

fn ladder_json(l: &LadderBook, inner: &Inner) -> Value {
    let filled: Vec<&LadderRung> = l.rungs.iter().filter(|r| r.status == EntryStatus::Filled).collect();
    let fq: u32 = filled.iter().map(|r| r.qty).sum();
    let planned: u32 = l.rungs.iter().map(|r| r.qty).sum();
    let avg_fill = (fq > 0).then(|| filled.iter().map(|r| r.fill_price.unwrap_or(r.price) * r.qty as f64).sum::<f64>() / fq as f64);
    let ours = |e: &PendingEntry| e.pos_id == l.id || e.ladder.as_deref() == Some(l.id.as_str());
    let rung_pos = |i: &usize| inner.st.positions[*i].ladder.as_ref().is_some_and(|o| o.ladder == l.id);
    let product = inner.st.pending.iter().find(|e| ours(e)).map(|e| if e.mtf { "mtf" } else { "intraday" }).or_else(|| inner.pos_index(&l.id).or_else(|| (0..inner.st.positions.len()).find(rung_pos)).map(|i| if inner.st.positions[i].p.product == Product::Mtf { "mtf" } else { "intraday" }));
    if l.independent {
        // Each filled rung is a position of its own: how many still hold shares, and with a stop working.
        let open: Vec<usize> = (0..inner.st.positions.len()).filter(rung_pos).filter(|&i| inner.st.positions[i].p.is_open()).collect();
        let stops = open.iter().filter(|&&i| inner.orders_of(&inner.st.positions[i].p.id, &[OrderRole::Stop]).into_iter().any(|id| inner.broker.order(&OrderId(id)).is_ok_and(|st| is_open(st.status)))).count();
        return json!({
            "id": l.id,
            "market": l.market,
            "symbol": symbol(&l.market),
            "independent": true,
            "positionId": null,
            "product": product,
            "stop": l.stop,
            "distribution": l.distribution,
            "rungs": ladder_rungs_json(l),
            "working": l.rungs.iter().any(|r| r.status == EntryStatus::Working),
            "plannedQty": planned,
            "filledQty": fq,
            "heldQty": open.iter().map(|&i| inner.st.positions[i].p.qty).sum::<u32>(),
            "openRungs": open.len(),
            "stopsWorking": stops,
            "avgFill": avg_fill.map(money),
            "warnings": l.warnings,
            "created": l.created,
        });
    }
    json!({
        "id": l.id,
        "market": l.market,
        "symbol": symbol(&l.market),
        "positionId": l.id,
        "product": product,
        "stop": l.stop,
        "distribution": l.distribution,
        "rungs": ladder_rungs_json(l),
        "working": l.rungs.iter().any(|r| r.status == EntryStatus::Working),
        "plannedQty": planned,
        "filledQty": fq,
        "avgFill": avg_fill.map(money),
        "warnings": l.warnings,
        "created": l.created,
    })
}

/// `GET /api/trade/exit-presets`: the named plans with their figures from the settings.
pub fn presets_json(s: &Settings) -> Value {
    Value::Array(
        Preset::ALL
            .iter()
            .map(|&p| {
                let spec = ExitPlanSpec { preset: Some(p), ..ExitPlanSpec::default() };
                // All at target needs the ticket's price: its shape is shown with none.
                let filled = spec.expanded(s).unwrap_or(spec.clone());
                json!({ "id": p, "name": p.name(), "about": p.about(s), "default": p == Preset::AllAtTarget, "spec": filled })
            })
            .collect(),
    )
}
