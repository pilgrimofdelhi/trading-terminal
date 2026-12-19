//! LiveHub: the broker's feed made into today's bars and last prices, and the
//! planner choosing which markets stream (docs/phase-a/design.md, (c)).
//!
//! ```text
//! MarketData::events() ─► ingest task ─► per market TickAggregator (1m bars, day OHLC, cum volume)
//!                                          ├─► broadcast<LiveEvent>   (subscribe(): later triggers/paper)
//!                                          ├─► LiveBars for intraday.rs (today's 1m bars under the stored ones)
//!                                          ├─► PriceSource (last price)
//!                                          ├─► flush task: today's 1m and 5m bars to the intraday store every 5 min and at the close
//!                                          └─► live_ws.rs reads `kline`/`snapshot` per topic, at most twice a second
//! planner task (every 5 min, and when demand changes) ─► MarketData::set_wanted
//! ```
//!
//! **Last trade time.** The Dhan adapter already turns the feed's LTT into
//! true UTC (dhan/feed.rs `LttBase`: learnt from the first in-session tick,
//! IST assumed until then). Exactly one place may correct it, so the
//! aggregators here are built with `ltt_is_ist_shifted: false`.
//!
//! **Restarts.** A market's aggregator is seeded with today's 1m bars kept in
//! the intraday store (the last flush) before its first tick, so a restart
//! mid-session neither loses the morning nor counts its volume twice.
//!
//! **Hours.** The feed runs from NSE's pre-open (09:00 IST) to five minutes
//! past the close on a trading day (`NseClock`; a special session by its own
//! hours). Outside, nothing is wanted, the adapter lets the connection go, and
//! the last state is kept for the evening's charts.
//!
//! **Ids.** Every change to a market's bars gets a new id that only rises, also
//! across restarts: the server's clock in seconds × 2^20, or the last id + 1
//! when that is not more. It is what the browser's `lastTradeId` compares.
//!
//! **Holes.** What the feed did not see of today (a start after the open, a
//! reconnect after a break of `DARK_MS` or more, the machine asleep: the 1 s
//! clock seeing a jump) is a hole up to then, for every market held then and
//! for a market from when it was first held (`watched_since`). After each
//! plan the streamed markets with one are handed to the backfill
//! (`Backfill::want_today`, by `today_wants`' tiers), which fetches today's
//! REST 1m bars and gives them back (`LiveBars::fill`, `TickAggregator::fill`).
//!
//! RVol (rvol.rs) reads today's 5m bars with [`LiveHub::bars`] when asked.
//! [`LiveHub::subscribe`] gives every tick (with the day's cumulative volume)
//! and closed 1m bar; [`LiveHub::snapshot`] a market's last price, cumulative
//! volume, day bar and previous close at any time.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use tokio::sync::{broadcast, mpsc, Notify};
use tradoor_brokers::bars::Ingest;
use tradoor_brokers::{BarsConfig, BoxFuture, FeedEvent, FeedStatus, InstrumentId, IstDate, MarketData, NseClock, PriceSource, Segment, Tick, TickAggregator};
use tradoor_core::time::MINUTE;
use tradoor_core::{Candle, ChartTimeframe, Interval};

use crate::brokers::Brokers;
use crate::indices::Indices;
use crate::intraday::{Intraday, LiveBars};
use crate::notify::Notifier;

/// Markets streamed at once by default (`TRADOOR_LIVE_MAX`).
pub const DEFAULT_MAX: usize = 1000;
/// A forming 1m bar is closed this long after its minute when no tick closed it.
pub const CLOSE_GRACE_MS: i64 = 2_000;
pub const FLUSH_EVERY: Duration = Duration::from_secs(5 * 60);
pub const PLAN_EVERY: Duration = Duration::from_secs(5 * 60);
/// A browser's market is kept streaming this long after its last viewer left.
pub const DEMAND_KEEP_MS: i64 = 10 * 60_000;
/// Events kept for a slow subscriber before it is told it lagged.
pub const EVENTS: usize = 16_384;
/// The instrument list is fetched again each day at this IST minute (08:35).
const REFRESH_MIN: u32 = 8 * 60 + 35;
/// With no instrument list at all, the download is tried again this often at most.
const REFRESH_RETRY_MAX: Duration = Duration::from_secs(5 * 60);
/// A feed break at least this long, or a clock jump (the machine asleep), leaves a hole in today's bars.
pub const DARK_MS: i64 = 30_000;
/// The indices streamed first, in this order (the names `dhan::instruments::NSE_INDICES` gives them); the rest of the broker's after.
const MAJOR_INDICES: &[&str] = &["index:NIFTY_50_NSEI", "index:NIFTY_BANK_NSEI", "index:NIFTY_FUT_NSEI", "index:BANKNIFTY_FUT_NSEI", "index:SENSEX", "index:BANKEX", "index:SENSEX_FUT_BSEI", "index:BANKEX_FUT_BSEI", "index:NIFTY_FINANCIAL_SERVICES_NSEI", "index:NIFTY_MIDCAP_100_NSEI", "index:NIFTY_SMALLCAP_100_NSEI", "index:INDIA_VIX_NSEI"];

/// What the hub tells in-process subscribers.
#[derive(Clone, Debug, PartialEq)]
pub enum LiveEvent {
    /// A tick that changed a market's bars.
    Tick(LiveTick),
    /// A 1m bar closed (by the next minute's tick or by the clock).
    Bar { market: Arc<str>, bar: Candle },
    Status(FeedStatus),
}

/// One tick, as the hub took it.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveTick {
    /// `index:RELIANCE_NS`.
    pub market: Arc<str>,
    pub price: f64,
    pub qty: u32,
    /// Trade time, true epoch ms.
    pub time_ms: i64,
    /// The day's volume so far, as the feed counts it (pre-open included).
    pub cum_volume: u64,
    /// The market's change id (see the module docs).
    pub id: i64,
}

/// A market as the hub holds it now.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub market: String,
    /// The IST date the figures are of.
    pub date: Option<IstDate>,
    /// Last traded price and its time (epoch ms), in session.
    pub last: Option<(f64, i64)>,
    pub cum_volume: u64,
    /// Today's daily bar: open time UTC midnight of the IST date.
    pub day: Option<Candle>,
    pub prev_close: Option<f64>,
    pub atp: Option<f64>,
    /// The pre-open auction's volume, kept out of the bars; `None` when not seen.
    pub pre_open: Option<u64>,
    pub id: i64,
}

struct Market {
    agg: TickAggregator,
    /// The change id, and the aggregator seq it is for.
    id: i64,
    id_seq: u64,
    /// The aggregator seq last written to the store.
    flushed_seq: u64,
    /// The day's open as last noted for the REST calibration (`Intraday::note_opens`).
    noted: Option<(IstDate, crate::intraday::OpenNote)>,
    /// When the hub began to hold it (wall clock): the feed saw nothing of it before.
    since: i64,
}

impl Market {
    fn new(agg: TickAggregator, since: i64) -> Self {
        Self { agg, id: 0, id_seq: u64::MAX, flushed_seq: 0, noted: None, since }
    }

    /// Today's open to note: the pre-open's volume, and the live 09:15 5m
    /// bar's once it closed (`now` past 09:20). `None` when it is not known
    /// or was noted already.
    fn open_note(&self, today: IstDate, now: i64) -> Option<crate::intraday::OpenNote> {
        let pre_open = self.agg.pre_open_volume().filter(|_| self.agg.day() == Some(today))?;
        let open = today.at_minute(tradoor_brokers::clock::OPEN_MIN);
        let open5m = (now >= open + 5 * MINUTE).then(|| self.agg.fold(ChartTimeframe::M5).into_iter().find(|c| c.open_time == open).map(|c| c.volume)).flatten();
        let note = crate::intraday::OpenNote { pre_open, open5m };
        (self.noted != Some((today, note))).then_some(note)
    }

    /// The change id, moved on if the bars changed since it was given.
    fn touch(&mut self, now_ms: i64) -> i64 {
        if self.agg.seq() != self.id_seq {
            self.id_seq = self.agg.seq();
            self.id = (self.id + 1).max(now_ms.div_euclid(1000) << 20);
        }
        self.id
    }
}

/// Browsers' markets: how many look at each, and when it was last asked for or left.
#[derive(Default)]
struct Demand {
    held: HashMap<String, (usize, i64)>,
}

impl Demand {
    /// True when the market was not wanted before.
    fn add(&mut self, market: &str, now: i64) -> bool {
        let e = self.held.entry(market.to_string()).or_insert((0, i64::MIN / 2));
        let new = e.0 == 0 && now - e.1 > DEMAND_KEEP_MS;
        e.0 += 1;
        e.1 = now;
        new
    }

    fn remove(&mut self, market: &str, now: i64) {
        if let Some(e) = self.held.get_mut(market) {
            e.0 = e.0.saturating_sub(1);
            e.1 = now;
        }
    }

    /// Held markets first, then those left most recently, within the last ten minutes.
    fn list(&mut self, now: i64) -> Vec<String> {
        self.held.retain(|_, (n, at)| *n > 0 || now - *at <= DEMAND_KEEP_MS);
        let mut v: Vec<(&String, &(usize, i64))> = self.held.iter().collect();
        v.sort_by(|a, b| (b.1 .0 > 0).cmp(&(a.1 .0 > 0)).then(b.1 .1.cmp(&a.1 .1)).then(a.0.cmp(b.0)));
        v.into_iter().map(|(m, _)| m.clone()).collect()
    }
}

/// Where the planner's lists come from, besides the hub's own (indices,
/// positions, browser demand).
pub trait PlanSources: Send + Sync {
    /// The day's shortlist (Top Picks), markets.
    fn shortlist(&self) -> BoxFuture<'_, Vec<String>>;
    /// Markets on accounts' watchlists, the most watched first.
    fn watchlists(&self) -> BoxFuture<'_, Vec<String>>;
    /// NSE's stocks by turnover, markets, the most traded first.
    fn turnover(&self) -> BoxFuture<'_, Vec<String>>;
}

/// The planner's lists, in priority order.
#[derive(Default)]
pub struct PlanInput<'a> {
    pub indices: &'a [String],
    pub positions: &'a [String],
    pub shortlist: &'a [String],
    pub watchlists: &'a [String],
    pub demand: &'a [String],
    pub turnover: &'a [String],
}

/// The markets to stream, at most `cap`, in priority order: indices,
/// positions, shortlist, watchlists, browser demand, turnover. Each once; a
/// market the broker does not know (or not NSE's, but for indices) is skipped.
pub fn plan(input: &PlanInput<'_>, cap: usize, resolve: impl Fn(&str) -> Option<InstrumentId>) -> Vec<(String, InstrumentId)> {
    let mut out: Vec<(String, InstrumentId)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let tiers: [(&[String], bool); 6] = [(input.indices, true), (input.positions, false), (input.shortlist, false), (input.watchlists, false), (input.demand, false), (input.turnover, false)];
    for (list, any) in tiers {
        for m in list {
            if out.len() >= cap {
                return out;
            }
            if !any && !m.strip_prefix("index:").is_some_and(crate::intraday::serves) {
                continue;
            }
            if !seen.insert(m.as_str()) {
                continue;
            }
            if let Some(id) = resolve(m) {
                out.push((m.clone(), id));
            }
        }
    }
    out
}

/// Whether the feed should run at `now`: from the pre-open to five minutes
/// past the close of a trading day.
pub fn feed_hours(clock: &NseClock, now: i64) -> bool {
    let date = IstDate::of_ms(now);
    let Some(h) = clock.hours(date) else { return false };
    let from = date.at_minute(h.pre_open.unwrap_or(h.open).0);
    let to = date.at_minute(h.close.0) + 5 * MINUTE;
    (from..to).contains(&now)
}

pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// The feed's breaks: whether it is up, since when it is down, and when it
/// last came back after a hole (or the clock jumped).
#[derive(Default)]
struct Dark {
    up: bool,
    down_at: Option<i64>,
    /// Every market's bars before this are not known whole.
    after: Option<i64>,
    /// The 1 s clock's last beat.
    beat: Option<i64>,
}

/// NSE's total quantity resting to buy and to sell, and when the feed told it.
pub type BookTotals = ([u64; 2], i64);

pub struct LiveHub {
    md: Arc<dyn MarketData>,
    brokers: Arc<Brokers>,
    intraday: Arc<Intraday>,
    sources: Arc<dyn PlanSources>,
    cfg: BarsConfig,
    markets: Mutex<HashMap<Arc<str>, Market>>,
    tx: broadcast::Sender<LiveEvent>,
    demand: Mutex<Demand>,
    positions: RwLock<Vec<String>>,
    /// The paper trading service's markets (plan items, open positions): streamed with the positions.
    trade: RwLock<Vec<String>>,
    /// NSE's total quantity resting to buy and to sell by market, as the feed's quotes last told, and when.
    book_qty: Mutex<HashMap<Arc<str>, BookTotals>>,
    indices: RwLock<Vec<String>>,
    /// What the last plan wanted, markets in order; `None` while idle.
    planned: RwLock<Option<Vec<String>>>,
    /// The feed's breaks, for today's holes.
    dark: Mutex<Dark>,
    replan: Notify,
    max: usize,
    now: Clock,
}

impl LiveHub {
    /// The hub, when a broker with a live feed is set up; `max` caps the
    /// markets streamed (`min(max, caps.max_live)`). Starts its tasks and
    /// gives the intraday store today's bars.
    pub fn start(brokers: &Arc<Brokers>, intraday: &Arc<Intraday>, indices: &Arc<Indices>, work: deadpool_postgres::Pool, notify: Option<Arc<Notifier>>, max: usize) -> Option<Arc<Self>> {
        let md = brokers.market_data()?;
        Self::start_with(md, brokers, intraday, indices, work, notify, max, Arc::new(tradoor_brokers::now_ms))
    }

    /// [`Self::start`] with a feed and a clock of the caller's: replay mode
    /// (`replay.rs`) plays past bars through it on the replay's clock.
    #[allow(clippy::too_many_arguments)]
    pub fn start_with(md: Arc<dyn MarketData>, brokers: &Arc<Brokers>, intraday: &Arc<Intraday>, indices: &Arc<Indices>, work: deadpool_postgres::Pool, notify: Option<Arc<Notifier>>, max: usize, now: Clock) -> Option<Arc<Self>> {
        if !md.caps().live_ticks {
            return None;
        }
        let events = md.events()?;
        let sources = Arc::new(ServerSources { indices: indices.clone(), pool: work, turnover: Mutex::new(None) });
        let hub = Self::new(md, brokers.clone(), intraday.clone(), sources, max, now);
        hub.spawn(events, notify);
        Some(hub)
    }

    /// The hub, its tasks not started (tests drive it by hand).
    pub fn new(md: Arc<dyn MarketData>, brokers: Arc<Brokers>, intraday: Arc<Intraday>, sources: Arc<dyn PlanSources>, max: usize, now: Clock) -> Arc<Self> {
        let (tx, _) = broadcast::channel(EVENTS);
        let hub = Arc::new(Self {
            md,
            brokers,
            intraday: intraday.clone(),
            sources,
            cfg: BarsConfig { ltt_is_ist_shifted: false, ..BarsConfig::default() },
            markets: Mutex::default(),
            tx,
            demand: Mutex::default(),
            positions: RwLock::default(),
            trade: RwLock::default(),
            book_qty: Mutex::default(),
            indices: RwLock::default(),
            planned: RwLock::new(None),
            dark: Mutex::default(),
            replan: Notify::new(),
            max,
            now,
        });
        let cap = hub.cap();
        hub.brokers.set_feed(|f| f.max = cap);
        intraday.set_live(hub.clone());
        hub
    }

    fn spawn(self: &Arc<Self>, mut events: mpsc::Receiver<FeedEvent>, notify: Option<Arc<Notifier>>) {
        let hub = self.clone();
        let told = notify.clone();
        tokio::spawn(async move {
            let mut close = tokio::time::interval(Duration::from_secs(1));
            close.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    ev = events.recv() => match ev {
                        Some(ev) => {
                            if let Some(msg) = hub.on_event(ev) {
                                tell(&hub.brokers, told.as_deref(), msg).await;
                            }
                        }
                        None => {
                            tracing::warn!("the broker's feed ended");
                            return;
                        }
                    },
                    _ = close.tick() => {
                        let now = (hub.now)();
                        hub.beat(now);
                        hub.close_due(now);
                    }
                }
            }
        });
        let hub = self.clone();
        tokio::spawn(async move {
            let mut failures = 0;
            loop {
                failures = if hub.refresh_instruments().await { 0 } else { failures + 1 };
                tokio::time::sleep(next_refresh_in(failures, (hub.now)())).await;
            }
        });
        let hub = self.clone();
        tokio::spawn(async move {
            loop {
                hub.plan_once().await;
                tokio::select! {
                    _ = tokio::time::sleep(PLAN_EVERY) => {}
                    _ = hub.replan.notified() => tokio::time::sleep(Duration::from_secs(1)).await,
                }
            }
        });
        let hub = self.clone();
        tokio::spawn(async move {
            let mut closed_day: Option<IstDate> = None;
            let mut every = tokio::time::interval(FLUSH_EVERY);
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let mut check = tokio::time::interval(Duration::from_secs(30));
            loop {
                tokio::select! {
                    _ = every.tick() => hub.flush().await,
                    _ = check.tick() => {
                        let now = (hub.now)();
                        let today = IstDate::of_ms(now);
                        // At the close: the last bars closed and kept, once a day.
                        if closed_day != Some(today) && hub.brokers.clock.session_close_ms(today).is_some_and(|c| now >= c + MINUTE) {
                            closed_day = Some(today);
                            hub.close_due(now + MINUTE + CLOSE_GRACE_MS);
                            hub.flush().await;
                        }
                    }
                }
            }
        });
        let hub = self.clone();
        tokio::spawn(async move {
            let mut every = tokio::time::interval(Duration::from_secs(60));
            loop {
                every.tick().await;
                if let Some(msg) = hub.brokers.expiry_warning((hub.now)()) {
                    tell(&hub.brokers, notify.as_deref(), msg).await;
                }
            }
        });
    }

    /// `min(TRADOOR_LIVE_MAX, caps.max_live)`.
    pub fn cap(&self) -> usize {
        self.max.min(self.md.caps().max_live)
    }

    /// What the hub sees of the broker's feed now.
    pub fn feed(&self) -> crate::brokers::FeedView {
        self.brokers.feed()
    }

    /// Every tick and closed bar from now on, and the feed's state changes.
    pub fn subscribe(&self) -> broadcast::Receiver<LiveEvent> {
        self.tx.subscribe()
    }

    /// A market (`index:RELIANCE_NS`) as the hub holds it now; `None` when
    /// nothing was streamed for it since the start.
    pub fn snapshot(&self, market: &str) -> Option<Snapshot> {
        let markets = self.markets.lock().unwrap_or_else(|e| e.into_inner());
        let m = markets.get(market)?;
        Some(Snapshot {
            market: market.to_string(),
            date: m.agg.day(),
            last: m.agg.last(),
            cum_volume: m.agg.cum_volume(),
            day: m.agg.daily(),
            prev_close: m.agg.prev_close(),
            atp: m.agg.atp(),
            pre_open: m.agg.pre_open_volume().or(m.agg.pre_open_estimate()),
            id: m.id,
        })
    }

    /// A market's change id; moves whenever its bars do.
    pub fn version(&self, market: &str) -> Option<i64> {
        self.markets.lock().unwrap_or_else(|e| e.into_inner()).get(market).map(|m| m.id)
    }

    /// A market's bars at `tf` held now (today's, the forming one last), and the change id.
    pub fn bars(&self, market: &str, tf: ChartTimeframe) -> Option<(Vec<Candle>, i64)> {
        let markets = self.markets.lock().unwrap_or_else(|e| e.into_inner());
        let m = markets.get(market)?;
        Some((m.agg.fold(tf), m.id))
    }

    /// Whether the broker knows a market (it can be streamed).
    pub fn knows(&self, market: &str) -> bool {
        self.md.resolve(market).is_some()
    }

    /// The markets the last plan streams; empty while idle.
    pub fn planned(&self) -> Vec<String> {
        self.planned.read().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
    }

    /// A browser looks at `market`: streamed while it does and ten minutes after.
    pub fn demand_add(&self, market: &str) {
        let new = self.demand.lock().unwrap_or_else(|e| e.into_inner()).add(market, (self.now)());
        if new && !self.planned().iter().any(|m| m == market) {
            self.replan.notify_one();
        }
    }

    pub fn demand_remove(&self, market: &str) {
        self.demand.lock().unwrap_or_else(|e| e.into_inner()).remove(market, (self.now)());
    }

    /// Phase B: the account's positions and holdings, streamed before the shortlist.
    #[allow(dead_code)]
    pub fn set_positions(&self, markets: Vec<String>) {
        *self.positions.write().unwrap_or_else(|e| e.into_inner()) = markets;
        self.replan.notify_one();
    }

    /// Phase C: the trade plan's markets and the paper positions', streamed
    /// with the account's positions and given the backfill's focus. Kept apart
    /// from `set_positions`, so neither replaces the other's list.
    pub fn set_trade_markets(&self, markets: Vec<String>) {
        let changed = {
            let mut held = self.trade.write().unwrap_or_else(|e| e.into_inner());
            let changed = *held != markets;
            *held = markets;
            changed
        };
        if changed {
            self.replan.notify_one();
        }
    }

    /// The account's positions and holdings, as `set_positions` last gave them.
    pub fn position_markets(&self) -> Vec<String> {
        self.positions.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The trade plan's markets and the paper positions', as `set_trade_markets` last gave them (the depth recorder's shortlist).
    pub fn trade_markets(&self) -> Vec<String> {
        self.trade.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// NSE's total quantity resting to buy and to sell in a market's book (every
    /// level, as a broker's depth window totals them), and when the feed told it.
    pub fn book_totals(&self, market: &str) -> Option<BookTotals> {
        self.book_qty.lock().unwrap_or_else(|e| e.into_inner()).get(market).copied()
    }

    /// The instrument's tick size, when the broker lists it.
    pub fn tick_size(&self, market: &str) -> Option<f64> {
        self.md.resolve(market).map(|i| i.tick).filter(|t| t.is_finite() && *t > 0.0)
    }

    /// The instrument's lot size, where the broker's list has one.
    pub fn lot_size(&self, market: &str) -> Option<u32> {
        self.md.resolve(market).map(|i| i.lot).filter(|l| *l > 0)
    }

    /// The feed went up or down at `now`: back up after `DARK_MS` or more down, a hole for every market.
    fn feed_state(&self, up: bool, now: i64) {
        let hole = {
            let mut d = self.dark.lock().unwrap_or_else(|e| e.into_inner());
            let hole = up && !d.up && d.down_at.is_some_and(|at| now - at >= DARK_MS);
            if hole {
                d.after = Some(now);
            }
            if up {
                d.down_at = None;
            } else if d.up || d.down_at.is_none() {
                d.down_at = Some(now);
            }
            d.up = up;
            hole
        };
        if hole {
            tracing::info!("the feed is back after a break: today's hole to be filled");
            self.replan.notify_one();
        }
    }

    /// The 1 s clock: a jump of `DARK_MS` or more (the machine asleep) is a hole for every market.
    pub fn beat(&self, now: i64) {
        let hole = {
            let mut d = self.dark.lock().unwrap_or_else(|e| e.into_inner());
            let hole = d.beat.is_some_and(|b| now - b >= DARK_MS);
            if hole {
                d.after = Some(now);
            }
            d.beat = Some(now);
            hole
        };
        if hole {
            tracing::info!("the clock jumped (asleep?): today's hole to be filled");
            self.replan.notify_one();
        }
    }

    /// Since when the feed has watched `market` (`index:RELIANCE_NS`)
    /// without a break; `None` when the hub does not hold it.
    pub fn watched_since(&self, market: &str) -> Option<i64> {
        let since = self.markets.lock().unwrap_or_else(|e| e.into_inner()).get(market)?.since;
        let after = self.dark.lock().unwrap_or_else(|e| e.into_inner()).after;
        Some(after.map_or(since, |a| a.max(since)))
    }

    /// The planned markets whose today has a hole, by whose it is first: the
    /// charts open now (`demand`), the positions and the trade plan's, the
    /// shortlist and watchlists, then the rest, each in plan order.
    pub fn today_wants(&self, positions: &[String], lists: &[String], demand: &[String], planned: &[String]) -> Vec<crate::intraday_backfill::TodayWant> {
        use crate::intraday_backfill::{Tier, TodayWant};
        let today = IstDate::of_ms((self.now)());
        let Some(open) = self.brokers.clock.session_open_ms(today) else { return Vec::new() };
        let tier = |m: &String| {
            if demand.contains(m) {
                Tier::Chart
            } else if positions.contains(m) {
                Tier::Held
            } else if lists.contains(m) {
                Tier::Watch
            } else {
                Tier::Universe
            }
        };
        let mut wants: Vec<TodayWant> = planned
            .iter()
            .filter(|m| m.strip_prefix("index:").is_some_and(crate::intraday::serves))
            .filter_map(|m| {
                let since = self.watched_since(m)?;
                (since > open + MINUTE).then(|| TodayWant { market: m.clone(), tier: tier(m), hole_to: since })
            })
            .collect();
        wants.sort_by_key(|w| w.tier);
        wants
    }

    /// One feed event taken; a message for the account when there is one to send.
    pub fn on_event(&self, ev: FeedEvent) -> Option<String> {
        match ev {
            FeedEvent::Tick(t) => {
                self.on_tick(&t);
                None
            }
            FeedEvent::Status(s) => {
                self.feed_state(matches!(s, FeedStatus::Live { .. }), (self.now)());
                let subscribed = match &s {
                    FeedStatus::Live { subscribed } => Some(*subscribed),
                    _ => None,
                };
                self.brokers.set_feed(|f| {
                    f.status = Some(s.clone());
                    if let Some(n) = subscribed {
                        f.subscribed = n;
                    }
                });
                let _ = self.tx.send(LiveEvent::Status(s.clone()));
                match s {
                    FeedStatus::AuthExpired => {
                        tracing::warn!("the broker refused its token: no live prices until a new one is set");
                        self.brokers.auth_warning()
                    }
                    _ => None,
                }
            }
        }
    }

    fn aggregator(&self, market: Arc<str>, date: Option<IstDate>) -> TickAggregator {
        let mut agg = TickAggregator::new(market, self.cfg);
        let clock = &self.brokers.clock;
        if let Some(d) = date.filter(|d| clock.is_special(*d))
            && let (Some(open), Some(close)) = (clock.session_open_ms(d), clock.session_close_ms(d))
        {
            agg.set_session(d, open, close);
        }
        agg
    }

    fn on_tick(&self, t: &Tick) {
        let now = (self.now)();
        if let Some(q) = t.book_qty {
            self.book_qty.lock().unwrap_or_else(|e| e.into_inner()).insert(t.market.clone(), (q, now));
        }
        if t.ltt_ms > now.saturating_add(tradoor_brokers::bars::MAX_AHEAD_MS) {
            tracing::debug!(market = %t.market, ahead_ms = t.ltt_ms - now, "a tick from the future refused");
            return;
        }
        let event = {
            let mut markets = self.markets.lock().unwrap_or_else(|e| e.into_inner());
            if !markets.contains_key(&t.market) {
                let agg = self.aggregator(t.market.clone(), Some(IstDate::of_ms(t.ltt_ms)));
                markets.insert(t.market.clone(), Market::new(agg, now));
            }
            let m = markets.get_mut(&t.market).expect("just put there");
            // A tick far ahead of the clock (a corrupt trade time) is refused: it would end today.
            match m.agg.ingest_at(t, now) {
                Ingest::Updated { closed } => {
                    let id = m.touch(now);
                    let time_ms = m.agg.last().map_or(t.ltt_ms, |(_, at)| at);
                    Some((LiveTick { market: t.market.clone(), price: t.ltp, qty: t.ltq, time_ms, cum_volume: m.agg.cum_volume(), id }, closed))
                }
                Ingest::Ignored(_) => None,
            }
        };
        if let Some((tick, closed)) = event {
            let market = tick.market.clone();
            let _ = self.tx.send(LiveEvent::Tick(tick));
            if let Some(bar) = closed {
                let _ = self.tx.send(LiveEvent::Bar { market, bar });
            }
        }
    }

    /// Closes the forming bars whose minute is past, for markets that stopped trading.
    pub fn close_due(&self, now: i64) {
        let wall = (self.now)();
        let closed: Vec<(Arc<str>, Candle)> = {
            let mut markets = self.markets.lock().unwrap_or_else(|e| e.into_inner());
            markets
                .iter_mut()
                .filter_map(|(k, m)| {
                    let bar = m.agg.close_due(now, CLOSE_GRACE_MS)?;
                    m.touch(wall);
                    Some((k.clone(), bar))
                })
                .collect()
        };
        for (market, bar) in closed {
            let _ = self.tx.send(LiveEvent::Bar { market, bar });
        }
    }

    /// Reads the broker's instrument list (the last saved one when the
    /// download fails); false when there is none at all.
    async fn refresh_instruments(&self) -> bool {
        match self.md.instruments().await {
            Ok(list) => {
                // The continuous index futures stream with the indices (the adapter resolves each to its front contract).
                self.set_indices(list.iter().filter(|i| matches!(i.segment, Segment::Index | Segment::NseFno | Segment::BseFno)).map(|i| i.market.clone()).collect());
                self.replan.notify_one();
                true
            }
            Err(e) => {
                tracing::warn!(error = %e, "the broker's instrument list could not be read; trying again soon");
                false
            }
        }
    }

    /// The broker's indices: the majors first, then the rest by name.
    pub fn set_indices(&self, mut list: Vec<String>) {
        let rank = |m: &str| MAJOR_INDICES.iter().position(|x| *x == m).unwrap_or(MAJOR_INDICES.len());
        list.sort_by(|a, b| rank(a).cmp(&rank(b)).then(a.cmp(b)));
        list.dedup();
        *self.indices.write().unwrap_or_else(|e| e.into_inner()) = list;
    }

    /// Plans now: the markets to stream, or none outside market hours.
    pub async fn plan_once(&self) {
        let now = (self.now)();
        if !feed_hours(&self.brokers.clock, now) {
            let was = self.planned.write().unwrap_or_else(|e| e.into_inner()).take();
            if was.is_some() {
                tracing::info!("NSE is closed: the live feed rests until the next pre-open");
                self.md.set_wanted(&[]);
            }
            self.brokers.set_feed(|f| {
                f.idle = true;
                f.wanted = 0;
            });
            return;
        }
        let (shortlist, watchlists, turnover) = tokio::join!(self.sources.shortlist(), self.sources.watchlists(), self.sources.turnover());
        let trade = self.trade.read().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(b) = crate::intraday_backfill::handle() {
            b.set_focus(&trade.iter().chain(shortlist.iter()).cloned().collect::<Vec<_>>());
        }
        let indices = self.indices.read().unwrap_or_else(|e| e.into_inner()).clone();
        let mut positions = self.positions.read().unwrap_or_else(|e| e.into_inner()).clone();
        positions.extend(trade);
        let demand = self.demand.lock().unwrap_or_else(|e| e.into_inner()).list(now);
        let input = PlanInput { indices: &indices, positions: &positions, shortlist: &shortlist, watchlists: &watchlists, demand: &demand, turnover: &turnover };
        let chosen = plan(&input, self.cap(), |m| self.md.resolve(m).map(|i| i.id));
        let markets: Vec<String> = chosen.iter().map(|(m, _)| m.clone()).collect();
        self.ensure(&markets, IstDate::of_ms(now)).await;
        {
            // A market joining the plan was not watched before now, whatever it held from an earlier day.
            let before: std::collections::HashSet<String> = self.planned.read().unwrap_or_else(|e| e.into_inner()).iter().flatten().cloned().collect();
            let mut held = self.markets.lock().unwrap_or_else(|e| e.into_inner());
            for m in markets.iter().filter(|m| !before.contains(*m)) {
                if let Some(market) = held.get_mut(m.as_str()) {
                    market.since = market.since.max(now);
                }
            }
        }
        if let Some(b) = crate::intraday_backfill::handle() {
            let lists: Vec<String> = shortlist.iter().chain(watchlists.iter()).cloned().collect();
            b.want_today(&self.today_wants(&positions, &lists, &demand, &markets));
        }
        let changed = self.planned.read().unwrap_or_else(|e| e.into_inner()).as_ref() != Some(&markets);
        if changed {
            let ids: Vec<InstrumentId> = chosen.into_iter().map(|(_, id)| id).collect();
            tracing::info!(markets = ids.len(), "live feed planned");
            self.md.set_wanted(&ids);
            *self.planned.write().unwrap_or_else(|e| e.into_inner()) = Some(markets.clone());
        }
        let n = markets.len();
        self.brokers.set_feed(|f| {
            f.idle = false;
            f.wanted = n;
        });
    }

    /// An aggregator for each market that has none, seeded with today's 1m
    /// bars kept in the store (a restart mid-session).
    async fn ensure(&self, markets: &[String], today: IstDate) {
        let missing: Vec<String> = {
            let held = self.markets.lock().unwrap_or_else(|e| e.into_inner());
            markets.iter().filter(|m| !held.contains_key(m.as_str())).cloned().collect()
        };
        if missing.is_empty() {
            return;
        }
        let Some((open, close)) = self.brokers.clock.session_open_ms(today).zip(self.brokers.clock.session_close_ms(today)) else { return };
        let intraday = self.intraday.clone();
        let read = tokio::task::spawn_blocking(move || {
            missing
                .into_iter()
                .map(|m| {
                    let bars = m.strip_prefix("index:").map(|s| intraday.read(s, Interval::M1, open, close + 1).unwrap_or_default()).unwrap_or_default();
                    (m, bars)
                })
                .collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default();
        let mut held = self.markets.lock().unwrap_or_else(|e| e.into_inner());
        let now = (self.now)();
        for (m, bars) in read {
            let key: Arc<str> = Arc::from(m.as_str());
            if held.contains_key(&key) {
                continue;
            }
            let mut agg = self.aggregator(key.clone(), Some(today));
            if !bars.is_empty() {
                agg.seed(today, &bars, None);
            }
            let mut market = Market::new(agg, now);
            market.flushed_seq = market.agg.seq();
            market.touch(now);
            held.insert(key, market);
        }
    }

    /// Today's 1m and 5m bars of every market that changed since its last
    /// flush, written to the intraday store.
    pub async fn flush(&self) {
        let now = (self.now)();
        let today = IstDate::of_ms(now);
        type Work = Vec<(String, u64, Vec<Candle>, Vec<Candle>)>;
        let (work, notes): (Work, Vec<(String, crate::intraday::OpenNote)>) = {
            let markets = self.markets.lock().unwrap_or_else(|e| e.into_inner());
            let work = markets
                .iter()
                .filter(|(_, m)| m.agg.day() == Some(today) && m.agg.seq() != m.flushed_seq)
                .filter_map(|(k, m)| Some((k.strip_prefix("index:")?.to_string(), m.agg.seq(), m.agg.bars(), m.agg.fold(ChartTimeframe::M5))))
                .collect();
            let notes = markets.iter().filter_map(|(k, m)| Some((k.strip_prefix("index:")?.to_string(), m.open_note(today, now)?))).collect();
            (work, notes)
        };
        if !notes.is_empty() {
            let intraday = self.intraday.clone();
            let list = notes.clone();
            let kept = tokio::task::spawn_blocking(move || intraday.note_opens(today, &list)).await;
            match kept {
                Ok(Ok(())) => {
                    let mut markets = self.markets.lock().unwrap_or_else(|e| e.into_inner());
                    for (symbol, note) in notes {
                        if let Some(m) = markets.get_mut(format!("index:{symbol}").as_str()) {
                            m.noted = Some((today, note));
                        }
                    }
                }
                Ok(Err(e)) => tracing::warn!(error = format!("{e:#}"), "the pre-open notes not kept"),
                Err(e) => tracing::warn!(error = %e, "the pre-open notes not kept"),
            }
        }
        if work.is_empty() {
            return;
        }
        let intraday = self.intraday.clone();
        let done = tokio::task::spawn_blocking(move || {
            let mut done = Vec::new();
            for (symbol, seq, ones, fives) in work {
                let wrote = intraday.write(&symbol, Interval::M1, &ones).and_then(|_| intraday.write(&symbol, Interval::M5, &fives));
                match wrote {
                    Ok(_) => done.push((format!("index:{symbol}"), seq)),
                    Err(e) => tracing::warn!(error = format!("{e:#}"), symbol, "today's live bars not kept"),
                }
            }
            done
        })
        .await
        .unwrap_or_default();
        let n = done.len();
        let mut markets = self.markets.lock().unwrap_or_else(|e| e.into_inner());
        for (m, seq) in done {
            if let Some(m) = markets.get_mut(m.as_str()) {
                m.flushed_seq = seq;
            }
        }
        tracing::debug!(markets = n, "live bars flushed");
    }
}

/// How long until the instrument list is read again: the next 08:35 IST once
/// one was read; after `failures` in a row with none at all, 30 s doubling to
/// `REFRESH_RETRY_MAX`, so a download that failed at start does not leave the
/// feed without a list until the next morning.
fn next_refresh_in(failures: u32, now: i64) -> Duration {
    if failures > 0 {
        return (Duration::from_secs(30) * 2u32.saturating_pow(failures - 1).min(64)).min(REFRESH_RETRY_MAX);
    }
    let mut next = IstDate::of_ms(now).at_minute(REFRESH_MIN);
    if next <= now {
        next = IstDate::of_ms(now).add_days(1).at_minute(REFRESH_MIN);
    }
    Duration::from_millis((next - now).max(60_000) as u64)
}

/// Sends `msg` to the account that set the token, or logs it when none can be told.
async fn tell(brokers: &Brokers, notify: Option<&Notifier>, msg: String) {
    match (notify, brokers.notify_owner()) {
        (Some(n), Some(owner)) => n.send_to_owner(&owner, |_| msg.clone()).await,
        _ => tracing::warn!(%msg, "broker warning: no account to tell"),
    }
}

impl PriceSource for LiveHub {
    fn last(&self, market: &str) -> Option<(f64, i64)> {
        self.markets.lock().unwrap_or_else(|e| e.into_inner()).get(market)?.agg.last()
    }
}

impl LiveBars for LiveHub {
    fn today(&self, symbol: &str) -> Vec<Candle> {
        let today = IstDate::of_ms((self.now)());
        let markets = self.markets.lock().unwrap_or_else(|e| e.into_inner());
        markets.get(format!("index:{symbol}").as_str()).filter(|m| m.agg.day() == Some(today)).map(|m| m.agg.bars()).unwrap_or_default()
    }

    fn watched_since(&self, symbol: &str) -> Option<i64> {
        LiveHub::watched_since(self, &format!("index:{symbol}"))
    }

    fn fill(&self, symbol: &str, day: IstDate, bars: &[Candle], cut: i64) -> bool {
        let now = (self.now)();
        if day != IstDate::of_ms(now) {
            return false;
        }
        let mut markets = self.markets.lock().unwrap_or_else(|e| e.into_inner());
        let Some(m) = markets.get_mut(format!("index:{symbol}").as_str()) else { return false };
        let changed = m.agg.fill(day, bars, cut);
        if changed {
            m.touch(now);
        }
        changed
    }
}

/// The server's lists: Top Picks from the screens, accounts' watchlists from
/// their workspaces, and NSE's turnover from the bhavcopy.
struct ServerSources {
    indices: Arc<Indices>,
    pool: deadpool_postgres::Pool,
    /// The turnover list, worked out once a day.
    turnover: Mutex<Option<(IstDate, Vec<String>)>>,
}

/// An NSE ticker's market, as the bhavcopy names it (`M&M` → `index:M_M_NS`).
pub fn nse_market(ticker: &str) -> String {
    let s: String = ticker.trim().to_ascii_uppercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    format!("index:{s}_NS")
}

/// The Top Picks' markets in a screens answer (`/api/screens`).
pub fn top_picks(screens: &[u8]) -> Vec<String> {
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(screens) else { return Vec::new() };
    let Some(list) = v.get("screens").and_then(|s| s.as_array()) else { return Vec::new() };
    list.iter()
        .filter(|s| s.get("id").and_then(|i| i.as_str()) == Some("top-picks"))
        .flat_map(|s| s.get("hits").and_then(|h| h.as_array()).cloned().unwrap_or_default())
        .filter_map(|h| h.get("market").and_then(|m| m.as_str()).map(str::to_string))
        .collect()
}

/// Watchlists' markets, the most watched first, from the panels' `markets` lists.
pub fn watched(lists: &[serde_json::Value]) -> Vec<String> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    for list in lists {
        for m in list.as_array().into_iter().flatten().filter_map(|m| m.as_str()) {
            if m.strip_prefix("index:").is_some_and(crate::intraday::serves) {
                *count.entry(m).or_default() += 1;
            }
        }
    }
    let mut v: Vec<(&str, usize)> = count.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    v.into_iter().map(|(m, _)| m.to_string()).collect()
}

/// Signed-in accounts' watchlists' markets, of workspaces used in the last month, the most watched first.
pub async fn account_watchlists(pool: &deadpool_postgres::Pool) -> Vec<String> {
    const SQL: &str = "SELECT p.value->'markets' FROM workspace w \
        CROSS JOIN LATERAL jsonb_each(CASE WHEN jsonb_typeof(w.doc->'panels') = 'object' THEN w.doc->'panels' ELSE '{}'::jsonb END) p \
        WHERE p.value->>'type' = 'watchlist' AND w.owner IN (SELECT owner FROM account) AND w.updated_at > now() - interval '30 days'";
    let rows = async {
        let client = pool.get().await?;
        let rows = client.query(SQL, &[]).await?;
        anyhow::Ok(rows.iter().filter_map(|r| r.try_get::<_, serde_json::Value>(0).ok()).collect::<Vec<_>>())
    };
    match rows.await {
        Ok(lists) => watched(&lists),
        Err(e) => {
            tracing::warn!(error = %e, "reading watchlists");
            Vec::new()
        }
    }
}

impl PlanSources for ServerSources {
    fn shortlist(&self) -> BoxFuture<'_, Vec<String>> {
        Box::pin(async move { self.indices.nse_stocks().and_then(|b| b.screens()).map(|s| top_picks(&s)).unwrap_or_default() })
    }

    fn watchlists(&self) -> BoxFuture<'_, Vec<String>> {
        Box::pin(account_watchlists(&self.pool))
    }

    fn turnover(&self) -> BoxFuture<'_, Vec<String>> {
        Box::pin(async move {
            let today = IstDate::of_ms(tradoor_brokers::now_ms());
            if let Some((day, list)) = self.turnover.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
                && *day == today
            {
                return list.clone();
            }
            let Some(nse) = self.indices.nse_stocks() else { return Vec::new() };
            let list: Vec<String> = tokio::task::spawn_blocking(move || nse.tickers_by_turnover(20).iter().map(|t| nse_market(t)).collect()).await.unwrap_or_default();
            *self.turnover.lock().unwrap_or_else(|e| e.into_inner()) = Some((today, list.clone()));
            list
        })
    }
}

#[cfg(test)]
pub mod tests {
    use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

    use tradoor_brokers::fake::FakeBroker;
    use tradoor_brokers::{Instrument, Segment};

    use super::*;

    static DIRS: AtomicU64 = AtomicU64::new(0);

    /// 2026-12-14, a Monday.
    pub const MON: IstDate = IstDate(20_801);

    pub fn at(h: u32, m: u32, s: i64) -> i64 {
        MON.at_minute(h * 60 + m) + s * 1000
    }

    pub fn temp_dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("tradoor-server-live-{}-{}", std::process::id(), DIRS.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    pub fn instrument(market: &str, id: &str, segment: Segment) -> Instrument {
        Instrument { id: InstrumentId::new(id), market: market.into(), segment, ticker: market.trim_start_matches("index:").into(), isin: None, tick: 0.05, lot: 1, limits: None }
    }

    pub fn tick(market: &str, ms: i64, ltp: f64, cum: u64) -> Tick {
        Tick { market: Arc::from(market), ltp, ltq: 5, ltt_ms: ms, cum_volume: cum, day_ohl: None, prev_close: Some(99.0), atp: None, seq: 0, book_qty: None }
    }

    #[derive(Default)]
    pub struct Lists {
        pub shortlist: Vec<String>,
        pub watchlists: Vec<String>,
        pub turnover: Vec<String>,
    }

    impl PlanSources for Lists {
        fn shortlist(&self) -> BoxFuture<'_, Vec<String>> {
            Box::pin(async move { self.shortlist.clone() })
        }
        fn watchlists(&self) -> BoxFuture<'_, Vec<String>> {
            Box::pin(async move { self.watchlists.clone() })
        }
        fn turnover(&self) -> BoxFuture<'_, Vec<String>> {
            Box::pin(async move { self.turnover.clone() })
        }
    }

    pub struct Rig {
        pub hub: Arc<LiveHub>,
        pub fake: Arc<FakeBroker>,
        pub brokers: Arc<Brokers>,
        pub intraday: Arc<Intraday>,
        pub clock: Arc<AtomicI64>,
        pub dir: std::path::PathBuf,
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    pub fn rig(instruments: Vec<Instrument>, lists: Lists, max: usize, now: i64) -> Rig {
        let dir = temp_dir();
        let fake = Arc::new(FakeBroker::new().with_instruments(instruments));
        let brokers = Brokers::with_adapter(fake.clone());
        let intraday = Intraday::with_adjust(&dir, crate::intraday::Adjust::Off);
        let clock = Arc::new(AtomicI64::new(now));
        let c = clock.clone();
        let hub = LiveHub::new(fake.clone(), brokers.clone(), intraday.clone(), Arc::new(lists), max, Arc::new(move || c.load(Ordering::SeqCst)));
        Rig { hub, fake, brokers, intraday, clock, dir }
    }

    fn reliance() -> Instrument {
        instrument("index:RELIANCE_NS", "NSE_EQ:2885", Segment::NseEq)
    }

    #[test]
    fn the_plan_fills_by_priority_up_to_the_cap() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let indices = s(&["index:NIFTY_50_NSEI", "index:SENSEX"]);
        let positions = s(&["index:HDFCBANK_NS"]);
        let shortlist = s(&["index:TCS_NS", "index:HDFCBANK_NS"]);
        let watch = s(&["index:INFY_NS", "binance-perp:BTCUSDT", "index:TATA_BO"]);
        let demand = s(&["index:ITC_NS"]);
        let turnover = s(&["index:RELIANCE_NS", "index:UNKNOWN_NS", "index:SBIN_NS"]);
        let input = PlanInput { indices: &indices, positions: &positions, shortlist: &shortlist, watchlists: &watch, demand: &demand, turnover: &turnover };
        let resolve = |m: &str| (m != "index:UNKNOWN_NS").then(|| InstrumentId::new(format!("ID:{m}")));
        let all: Vec<String> = plan(&input, 100, resolve).into_iter().map(|(m, _)| m).collect();
        assert_eq!(
            all,
            ["index:NIFTY_50_NSEI", "index:SENSEX", "index:HDFCBANK_NS", "index:TCS_NS", "index:INFY_NS", "index:ITC_NS", "index:RELIANCE_NS", "index:SBIN_NS"],
            "by tier, each once, BSE stocks, crypto and unknown markets left out"
        );
        let capped: Vec<String> = plan(&input, 4, resolve).into_iter().map(|(m, _)| m).collect();
        assert_eq!(capped, ["index:NIFTY_50_NSEI", "index:SENSEX", "index:HDFCBANK_NS", "index:TCS_NS"]);
        assert_eq!(plan(&input, 0, resolve), vec![]);
    }

    #[test]
    fn a_missing_instrument_list_is_tried_again_soon() {
        assert_eq!(next_refresh_in(1, at(10, 0, 0)), Duration::from_secs(30));
        assert_eq!(next_refresh_in(2, at(10, 0, 0)), Duration::from_secs(60));
        assert_eq!(next_refresh_in(9, at(10, 0, 0)), REFRESH_RETRY_MAX);
        assert_eq!(next_refresh_in(u32::MAX, at(10, 0, 0)), REFRESH_RETRY_MAX);
        // Read: the next morning's 08:35 IST.
        assert_eq!(next_refresh_in(0, at(10, 0, 0)), Duration::from_millis((at(8, 35, 0) + 86_400_000 - at(10, 0, 0)) as u64));
    }

    #[test]
    fn the_major_indices_are_the_broker_s_names() {
        use tradoor_brokers::dhan::instruments::{BSE_INDICES, INDEX_FUTURES, NSE_INDICES};
        let known: Vec<String> = NSE_INDICES.iter().chain(BSE_INDICES.iter()).map(|(_, _, m)| format!("index:{m}")).chain(INDEX_FUTURES.iter().map(|(_, _, m, _)| format!("index:{m}"))).collect();
        for m in MAJOR_INDICES {
            assert!(known.contains(&m.to_string()), "{m} is no market the broker's list makes");
        }
    }

    #[test]
    fn browser_demand_is_counted_and_kept_ten_minutes() {
        let mut d = Demand::default();
        assert!(d.add("index:A_NS", 1_000));
        assert!(!d.add("index:A_NS", 1_000));
        assert!(d.add("index:B_NS", 2_000));
        d.remove("index:A_NS", 3_000);
        assert_eq!(d.list(3_000), ["index:A_NS", "index:B_NS"], "still held by one");
        d.remove("index:A_NS", 4_000);
        assert_eq!(d.list(4_000), ["index:B_NS", "index:A_NS"], "held ones first, then the last left");
        d.remove("index:B_NS", 5_000);
        assert_eq!(d.list(4_000 + DEMAND_KEEP_MS), ["index:B_NS", "index:A_NS"]);
        assert_eq!(d.list(4_001 + DEMAND_KEEP_MS), ["index:B_NS"], "ten minutes after the last viewer left, gone");
        assert!(d.add("index:A_NS", 5_000 + 2 * DEMAND_KEEP_MS), "wanted again");
    }

    #[test]
    fn the_feed_runs_from_the_pre_open_to_just_after_the_close() {
        let clock = NseClock::new();
        assert!(!feed_hours(&clock, at(8, 59, 59)));
        assert!(feed_hours(&clock, at(9, 0, 0)));
        assert!(feed_hours(&clock, at(15, 34, 59)));
        assert!(!feed_hours(&clock, at(15, 35, 0)));
        // Christmas, and a Saturday.
        assert!(!feed_hours(&clock, MON.add_days(11).at_minute(11 * 60)));
        assert!(!feed_hours(&clock, MON.add_days(5).at_minute(11 * 60)));
    }

    #[test]
    fn lists_are_read_from_the_screens_and_watchlists() {
        let screens = serde_json::json!({ "screens": [
            { "id": "rsi", "hits": [{ "market": "index:X_NS" }] },
            { "id": "top-picks", "hits": [{ "market": "index:TCS_NS" }, { "market": "index:INFY_NS" }] }
        ]});
        assert_eq!(top_picks(&serde_json::to_vec(&screens).unwrap()), ["index:TCS_NS", "index:INFY_NS"]);
        assert!(top_picks(b"junk").is_empty());
        let lists = [serde_json::json!(["index:INFY_NS", "#Banks", "index:SBIN_NS", "binance-perp:BTCUSDT"]), serde_json::json!(["index:SBIN_NS", "index:NIFTY_50_NSEI"]), serde_json::json!(null)];
        assert_eq!(watched(&lists), ["index:SBIN_NS", "index:INFY_NS", "index:NIFTY_50_NSEI"]);
        assert_eq!(nse_market("M&M"), "index:M_M_NS");
        assert_eq!(nse_market("BAJAJ-AUTO"), "index:BAJAJ_AUTO_NS");
    }

    #[tokio::test]
    async fn ticks_make_bars_prices_and_events() {
        let r = rig(vec![reliance()], Lists::default(), 10, at(10, 0, 30));
        let mut rx = r.hub.subscribe();
        r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", at(10, 0, 0), 100.0, 1_000)));
        r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", at(10, 0, 20), 101.0, 1_200)));
        let LiveEvent::Tick(first) = rx.recv().await.unwrap() else { panic!("a tick") };
        assert_eq!((first.price, first.cum_volume, first.time_ms), (100.0, 1_000, at(10, 0, 0)));
        let LiveEvent::Tick(second) = rx.recv().await.unwrap() else { panic!("a tick") };
        assert!(second.id > first.id, "ids rise");
        assert!(second.id >= (at(10, 0, 30) / 1000) << 20, "ids start from the clock");
        // NSE's totals resting a side, kept for the depth ladder as the quotes tell them, even from a tick that makes no bar.
        assert_eq!(r.hub.book_totals("index:RELIANCE_NS"), None);
        r.hub.on_event(FeedEvent::Tick(Tick { book_qty: Some([4_221, 6_352]), ..tick("index:RELIANCE_NS", at(9, 5, 0), 50.0, 1_300) }));
        assert_eq!(r.hub.book_totals("index:RELIANCE_NS"), Some(([4_221, 6_352], at(10, 0, 30))));
        // An ignored tick (pre-open) says nothing.
        r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", at(9, 5, 0), 50.0, 1_300)));
        // The next minute closes the bar.
        r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", at(10, 1, 2), 102.0, 1_500)));
        assert!(matches!(rx.recv().await.unwrap(), LiveEvent::Tick(t) if t.price == 102.0));
        let LiveEvent::Bar { market, bar } = rx.recv().await.unwrap() else { panic!("a closed bar") };
        assert_eq!((&*market, bar.open_time, bar.close, bar.volume), ("index:RELIANCE_NS", at(10, 0, 0), 101.0, 1_200.0));

        assert_eq!(r.hub.last("index:RELIANCE_NS"), Some((102.0, at(10, 1, 2))));
        let snap = r.hub.snapshot("index:RELIANCE_NS").unwrap();
        assert_eq!((snap.cum_volume, snap.prev_close, snap.date), (1_500, Some(99.0), Some(MON)));
        assert_eq!(snap.day.unwrap().open_time, MON.utc_midnight_ms());
        // The clock closes a bar no tick closed.
        r.hub.close_due(at(10, 2, 3));
        assert!(matches!(rx.recv().await.unwrap(), LiveEvent::Bar { bar, .. } if bar.open_time == at(10, 1, 0)));
        // Status changes reach the broker's status and subscribers; auth expiry warns once.
        assert!(r.hub.on_event(FeedEvent::Status(FeedStatus::Live { subscribed: 1 })).is_none());
        assert_eq!(r.brokers.status(0, true)["brokers"][0]["feed"]["state"], "live");
        assert!(r.hub.on_event(FeedEvent::Status(FeedStatus::AuthExpired)).is_some());
        assert!(r.hub.on_event(FeedEvent::Status(FeedStatus::AuthExpired)).is_none());
        assert_eq!(r.brokers.status(0, true)["brokers"][0]["live"], false);
    }

    #[tokio::test]
    async fn todays_bars_join_the_intraday_store_and_are_flushed_to_it() {
        let r = rig(vec![reliance()], Lists::default(), 10, at(10, 12, 0));
        for i in 0..10_i64 {
            r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", at(10, 0, 0) + i * MINUTE, 100.0 + i as f64, 100 * (i as u64 + 1))));
        }
        // LiveBars: today's 1m bars, the forming last.
        let today = r.hub.today("RELIANCE_NS");
        assert_eq!(today.len(), 10);
        assert!(r.hub.today("TCS_NS").is_empty());
        // Served with the store: 5m bars from the live 1m ones.
        let five = r.intraday.bars("RELIANCE_NS", ChartTimeframe::M5, None, None, 10, &crate::intraday::Daily::default());
        assert_eq!(five.iter().map(|c| c.open_time).collect::<Vec<_>>(), [at(10, 0, 0), at(10, 5, 0)]);
        // Not yet kept.
        assert!(r.intraday.read("RELIANCE_NS", Interval::M1, 0, i64::MAX).unwrap().is_empty());
        r.hub.flush().await;
        let ones = r.intraday.read("RELIANCE_NS", Interval::M1, 0, i64::MAX).unwrap();
        assert_eq!(ones.len(), 10);
        assert_eq!(ones[3].close, 103.0);
        let fives = r.intraday.read("RELIANCE_NS", Interval::M5, 0, i64::MAX).unwrap();
        assert_eq!(fives.iter().map(|c| (c.open_time, c.volume)).collect::<Vec<_>>(), [(at(10, 0, 0), 500.0), (at(10, 5, 0), 500.0)]);
        // A market another day's is not today's.
        r.clock.store(at(10, 12, 0) + 86_400_000, Ordering::SeqCst);
        assert!(r.hub.today("RELIANCE_NS").is_empty());
    }

    #[tokio::test]
    async fn the_pre_open_stays_out_of_the_open_bar_and_is_noted() {
        let r = rig(vec![reliance()], Lists::default(), 10, at(9, 10, 0));
        r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", at(9, 8, 0), 99.0, 4_000)));
        r.clock.store(at(9, 16, 0), Ordering::SeqCst);
        r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", at(9, 15, 10), 100.0, 4_300)));
        r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", at(9, 19, 10), 100.0, 4_600)));
        assert_eq!(r.hub.snapshot("index:RELIANCE_NS").unwrap().pre_open, Some(4_000));
        assert_eq!(r.hub.today("RELIANCE_NS").iter().map(|c| c.volume).sum::<f64>(), 600.0);
        r.hub.flush().await;
        assert_eq!(r.intraday.open_note("RELIANCE_NS", MON), Some(crate::intraday::OpenNote { pre_open: 4_000, open5m: None }), "the 09:15 bar is still forming");
        r.clock.store(at(9, 21, 0), Ordering::SeqCst);
        r.hub.flush().await;
        assert_eq!(r.intraday.open_note("RELIANCE_NS", MON), Some(crate::intraday::OpenNote { pre_open: 4_000, open5m: Some(600.0) }));
    }

    /// The auditor's: one tick with a corrupt time (2106) no longer ends the day.
    #[tokio::test]
    async fn a_tick_from_the_future_is_dropped() {
        let r = rig(vec![reliance()], Lists::default(), 10, at(10, 0, 30));
        r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", at(10, 0, 0), 100.0, 1_000)));
        r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", u32::MAX as i64 * 1000, 100.0, 1_100)));
        r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", at(10, 0, 20), 101.0, 1_200)));
        assert_eq!(r.hub.snapshot("index:RELIANCE_NS").unwrap().date, Some(MON));
        assert_eq!(r.hub.last("index:RELIANCE_NS"), Some((101.0, at(10, 0, 20))));
    }

    #[tokio::test]
    async fn a_restart_mid_session_seeds_from_the_store() {
        let r = rig(vec![reliance()], Lists { turnover: vec!["index:RELIANCE_NS".into()], ..Default::default() }, 10, at(10, 30, 0));
        let bar = |m: u32, v: f64| Candle { open_time: at(10, m, 0), open: 100.0, high: 101.0, low: 99.0, close: 100.5, volume: v, quote_volume: None, taker_buy: None };
        r.intraday.write("RELIANCE_NS", Interval::M1, &[bar(0, 300.0), bar(1, 200.0)]).unwrap();
        r.hub.plan_once().await;
        assert_eq!(r.fake.wanted(), [InstrumentId::new("NSE_EQ:2885")]);
        assert_eq!(r.hub.today("RELIANCE_NS").len(), 2, "the morning, from the store");
        // The feed's count includes the 500 kept: only what is new lands in the bar.
        r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", at(10, 30, 5), 101.0, 650)));
        assert_eq!(r.hub.today("RELIANCE_NS").last().unwrap().volume, 150.0);
    }

    #[tokio::test]
    async fn the_planner_streams_by_priority_in_hours_and_rests_outside() {
        let instruments = vec![
            instrument("index:NIFTY_BANK_NSEI", "IDX_I:25", Segment::Index),
            instrument("index:NIFTY_50_NSEI", "IDX_I:13", Segment::Index),
            reliance(),
            instrument("index:TCS_NS", "NSE_EQ:11536", Segment::NseEq),
            instrument("index:INFY_NS", "NSE_EQ:1594", Segment::NseEq),
            instrument("index:SBIN_NS", "NSE_EQ:3045", Segment::NseEq),
        ];
        let lists = Lists { shortlist: vec!["index:TCS_NS".into()], watchlists: vec!["index:INFY_NS".into()], turnover: vec!["index:RELIANCE_NS".into(), "index:SBIN_NS".into()] };
        let r = rig(instruments, lists, 5, at(9, 30, 0));
        r.hub.refresh_instruments().await;
        r.hub.demand_add("index:SBIN_NS");
        r.hub.plan_once().await;
        let ids: Vec<String> = r.fake.wanted().into_iter().map(|i| i.0).collect();
        assert_eq!(ids, ["IDX_I:13", "IDX_I:25", "NSE_EQ:11536", "NSE_EQ:1594", "NSE_EQ:3045"], "indices (majors first), shortlist, watchlist, demand; turnover past the cap");
        let s = r.brokers.status(0, true);
        assert_eq!((s["brokers"][0]["wanted"].clone(), s["brokers"][0]["max"].clone()), (serde_json::json!(5), serde_json::json!(5)));
        // After the close: nothing wanted, the state kept.
        r.clock.store(at(15, 40, 0), Ordering::SeqCst);
        r.hub.plan_once().await;
        assert!(r.fake.wanted().is_empty());
        assert_eq!(r.brokers.status(0, true)["brokers"][0]["feed"]["state"], "idle");
        assert!(r.hub.planned().is_empty());
    }

    /// A market held from an earlier day (a chart opened yesterday) that
    /// joins today's plan at 11:00: the feed saw nothing of its morning, so
    /// its today has a hole up to then, filled from REST.
    #[tokio::test]
    async fn a_market_back_in_the_plan_has_a_hole_from_the_open() {
        let r = rig(vec![reliance()], Lists::default(), 10, at(10, 0, 0));
        r.hub.demand_add("index:RELIANCE_NS");
        r.hub.plan_once().await;
        r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", at(10, 0, 5), 100.0, 500)));
        r.hub.demand_remove("index:RELIANCE_NS");
        // Tuesday: not wanted at the pre-open, then a chart opens it at 11:00.
        let tue = |h: u32, m: u32| MON.add_days(1).at_minute(h * 60 + m);
        r.clock.store(tue(9, 0), Ordering::SeqCst);
        r.hub.plan_once().await;
        assert!(r.hub.planned().is_empty());
        r.clock.store(tue(11, 0), Ordering::SeqCst);
        r.hub.demand_add("index:RELIANCE_NS");
        r.hub.plan_once().await;
        assert_eq!(r.hub.planned(), ["index:RELIANCE_NS"]);
        assert_eq!(r.hub.watched_since("index:RELIANCE_NS"), Some(tue(11, 0)), "watched from when it joined the plan");
        let wants = r.hub.today_wants(&[], &[], &["index:RELIANCE_NS".to_string()], &r.hub.planned());
        assert_eq!(wants.iter().map(|w| (w.market.as_str(), w.hole_to)).collect::<Vec<_>>(), [("index:RELIANCE_NS", tue(11, 0))]);
    }
}
