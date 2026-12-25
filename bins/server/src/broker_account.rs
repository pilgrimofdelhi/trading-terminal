//! The broker account, read only (Phase B): `AccountSync` polls the broker's
//! funds, positions, holdings and the day's order and trade books, keeps the
//! latest in memory and in `{data}/account/snapshot.json`, and appends the
//! day's trades to `{data}/account/trades/{YYYYMMDD}.jsonl` (each exchange
//! trade id once: the seed of the auto-journal). Nothing here places,
//! changes, converts or cancels anything at the broker: the adapter's
//! `Account` trait is `GET`s alone.
//!
//! (`account.rs` is the terminal's own sign-in accounts; this is the broker's.)
//!
//! **Cadence.** In market hours (09:00–15:45 IST on a trading day) positions,
//! orders and trades every 10 s, funds every 30 s, holdings every 10 min;
//! otherwise every 5 min, 15 min and hour. Everything at start. A failure
//! backs off (5 s doubling, up to 5 min, longer when the broker asks); a
//! refused token stops every read until the token changes (pasted or renewed).
//! Requests count in the `dhan-account` limits bucket (five a second).
//!
//! **Live prices.** Positions and holdings take the LiveHub's last price and
//! previous close where it streams them today: unrealised = (ltp − avg) × net
//! quantity (signed, so shorts too), day P&L marked to market (see
//! `position_day_pnl`), a holding's `dayChange` = qty × (ltp − previous
//! close) in rupees. The broker's own figures are used where no live price
//! is. Open positions and holdings are streamed before the shortlist
//! (`LiveHub::set_positions`); open positions get the backfill's 1m focus.
//!
//! **Privacy.** The account is the owner's alone: `/api/broker/account` and
//! its refresh answer 401 signed out and 403 to any other account (the token
//! PUT's check). The files are written readable by this user only and sit
//! outside what `/data` serves (`api::public_data_path`). Logs carry counts
//! and plain reasons, never an amount, a symbol, an id or the token.
//!
//! `GET /api/broker/account`:
//!
//! ```json
//! { "broker": "dhan", "asOf": 1797300000000, "stale": false, "error": null,
//!   "funds": { "available": 0, "used": 0, "collateral": 0, "withdrawable": 0, "sodLimit": 0, "receivable": 0, "blockedPayout": 0 },
//!   "positions": [{ "market": "index:RELIANCE_NS", "symbol": "RELIANCE", "exchange": "NSE", "product": "intraday", "side": "long",
//!                   "netQty": 10, "buyQty": 10, "sellQty": 0, "buyAvg": 0, "sellAvg": 0, "avgPrice": 0, "ltp": null,
//!                   "realised": 0, "unrealised": 0, "dayPnl": 0, "carryForward": false }],
//!   "holdings": [{ "market": …, "symbol": …, "isin": …, "qty": 0, "t1Qty": 0, "mtfQty": 0, "mtfT1Qty": 0, "availableQty": 0,
//!                  "collateralQty": 0, "avgCost": 0, "ltp": null, "value": 0, "invested": 0, "pnl": 0, "pnlPct": 0, "dayChange": null }],
//!   "orders": [{ "id": …, "market": …, "symbol": …, "side": "buy", "qty": 0, "filledQty": 0, "remainingQty": 0, "price": 0,
//!                "triggerPrice": 0, "avgPrice": 0, "type": "limit", "product": "cnc", "validity": "day", "status": "open",
//!                "time": 0, "updated": 0, "error": null, "tag": null }],
//!   "trades": [{ "id": …, "orderId": …, "market": …, "symbol": …, "side": "buy", "qty": 0, "price": 0, "product": "cnc", "time": 0 }],
//!   "totals": { "invested": 0, "current": 0, "holdingsPnl": 0, "dayPnl": 0, "positionsRealised": 0, "positionsUnrealised": 0 } }
//! ```

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::Notify;
use tradoor_brokers::{Account, BookOrder, BrokerError, Funds, Holding, IstDate, NseClock, OrderKind, Position, PositionSide, Product, Side, TokenInfo, Trade};

use crate::api::{ApiError, ApiResult, AppState};
use crate::brokers::{owner_only, Brokers, Caller};

const SECOND: i64 = 1000;
const MINUTE: i64 = 60 * SECOND;
/// Positions, orders and trades: in market hours, and outside.
pub const FAST_IN: i64 = 10 * SECOND;
pub const FAST_OUT: i64 = 5 * MINUTE;
pub const FUNDS_IN: i64 = 30 * SECOND;
pub const FUNDS_OUT: i64 = 15 * MINUTE;
pub const HOLDINGS_IN: i64 = 10 * MINUTE;
pub const HOLDINGS_OUT: i64 = 60 * MINUTE;
/// The first wait after a failure, doubling, and the longest.
pub const BACKOFF_FIRST: i64 = 5 * SECOND;
pub const BACKOFF_MAX: i64 = 5 * MINUTE;
/// A refresh asked within this long of the last is folded into it.
pub const REFRESH_DEBOUNCE: i64 = 5 * SECOND;
/// Market hours for the cadence, IST minutes of a trading day: 09:00–15:45.
const HOURS: (u32, u32) = (9 * 60, 15 * 60 + 45);

/// A market's live price and previous close, from the LiveHub, today's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LivePrice {
    pub ltp: f64,
    pub prev_close: Option<f64>,
}

/// Where live prices come from (the LiveHub; a map in tests).
pub type Prices = Arc<dyn Fn(&str) -> Option<LivePrice> + Send + Sync>;
/// Told the markets to stream (open positions, then holdings) and the open
/// positions' markets (the backfill's focus) whenever either changes.
pub type MarketsHook = Arc<dyn Fn(&[String], &[String]) + Send + Sync>;

/// What is kept of the account, as the broker last said it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    /// When positions, orders and trades were last read (epoch ms).
    pub as_of: Option<i64>,
    pub funds: Option<Funds>,
    pub positions: Vec<Position>,
    pub holdings: Vec<Holding>,
    pub orders: Vec<BookOrder>,
    pub trades: Vec<Trade>,
    /// When the holdings were last answered for, none held being an answer (epoch ms).
    #[serde(default)]
    pub holdings_at: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Group {
    /// Positions, orders and trades.
    Fast,
    Funds,
    Holdings,
}

const GROUPS: [Group; 3] = [Group::Fast, Group::Funds, Group::Holdings];

impl Group {
    fn every(self, in_hours: bool) -> i64 {
        match (self, in_hours) {
            (Group::Fast, true) => FAST_IN,
            (Group::Fast, false) => FAST_OUT,
            (Group::Funds, true) => FUNDS_IN,
            (Group::Funds, false) => FUNDS_OUT,
            (Group::Holdings, true) => HOLDINGS_IN,
            (Group::Holdings, false) => HOLDINGS_OUT,
        }
    }
}

/// The sync's own state: when each group was last read, failures and pauses.
#[derive(Debug, Default)]
struct SyncState {
    saved: Saved,
    /// Last successful read of each group.
    done: HashMap<Group, i64>,
    /// Read again at once, whatever the cadence (a refresh).
    forced: bool,
    last_attempt: Option<i64>,
    ok: bool,
    error: Option<String>,
    failures: u32,
    not_before: i64,
    /// The token Dhan refused: nothing is asked again until it changes.
    refused: Option<TokenInfo>,
    /// Nothing more is asked: the broker reads no account.
    unsupported: bool,
    last_refresh: Option<i64>,
    /// Markets last given to the hook.
    streamed: (Vec<String>, Vec<String>),
    /// The day (`YYYYMMDD`) whose trade ids are in `seen`, and they.
    seen_day: Option<String>,
    seen: HashSet<String>,
}

pub struct AccountSync {
    broker: &'static str,
    account: Arc<dyn Account>,
    clock: NseClock,
    dir: PathBuf,
    prices: Prices,
    hook: MarketsHook,
    state: Mutex<SyncState>,
    wake: Notify,
}

fn lock(m: &Mutex<SyncState>) -> MutexGuard<'_, SyncState> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether `now` is in the cadence's market hours: 09:00–15:45 IST of a trading day.
pub fn in_hours(clock: &NseClock, now: i64) -> bool {
    let date = IstDate::of_ms(now);
    let minute = NseClock::ist_minute(now);
    clock.is_trading_day(date) && (HOURS.0..HOURS.1).contains(&minute)
}

/// Why a read failed, in plain words: no amount, id or message of the broker's.
pub fn reason(e: &BrokerError) -> String {
    match e {
        BrokerError::Auth { expired: true } => "Dhan says the token has expired: paste a new one".into(),
        BrokerError::Auth { expired: false } => "Dhan refused the token: paste a new one".into(),
        BrokerError::RateLimited { .. } => "Dhan asked to wait (too many requests)".into(),
        BrokerError::Network(_) => "Dhan could not be reached".into(),
        BrokerError::Upstream { status, code, .. } if code.is_empty() => format!("Dhan answered with an error ({status})"),
        BrokerError::Upstream { status, code, .. } => format!("Dhan answered with an error ({status}, {code})"),
        BrokerError::Decode(_) => "Dhan's answer could not be read".into(),
        BrokerError::Unsupported(_) => "this broker's account cannot be read".into(),
        BrokerError::NotFound(_) => "Dhan has no such data".into(),
        BrokerError::Config(_) => "the broker is not set up".into(),
    }
}

/// `YYYYMMDD` of an instant, IST.
fn day_of(ms: i64) -> String {
    let (y, m, d) = IstDate::of_ms(ms).ymd();
    format!("{y:04}{m:02}{d:02}")
}

/// Appends to `path`, made readable by this user only.
fn append_private(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        tradoor_brokers::config::private_dir(dir)?;
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)?.write_all(text.as_bytes())
}

impl AccountSync {
    /// The sync of `account`, keeping its files in `{data_dir}/account`. The
    /// last snapshot saved is read at once (shown stale until a read).
    pub fn new(broker: &'static str, account: Arc<dyn Account>, clock: NseClock, data_dir: &Path, prices: Prices, hook: MarketsHook) -> Arc<Self> {
        let dir = data_dir.join("account");
        let saved: Saved = std::fs::read(dir.join("snapshot.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Arc::new(Self { broker, account, clock, dir, prices, hook, state: Mutex::new(SyncState { saved, ..SyncState::default() }), wake: Notify::new() })
    }

    /// The sync of the server's Dhan, when it reads an account: live prices
    /// from the hub, open positions and holdings streamed and focused. Runs
    /// in the background.
    pub fn start(brokers: &Arc<Brokers>, live: Option<Arc<crate::live::LiveHub>>, data_dir: &Path) -> Option<Arc<Self>> {
        let d = brokers.dhan.as_ref()?;
        if !d.adapter.caps().account_read {
            return None;
        }
        let account: Arc<dyn Account> = d.adapter.clone();
        let hub = live.clone();
        let prices: Prices = Arc::new(move |market: &str| {
            let s = hub.as_ref()?.snapshot(market)?;
            if s.date != Some(IstDate::of_ms(tradoor_brokers::now_ms())) {
                return None;
            }
            let (ltp, _) = s.last?;
            Some(LivePrice { ltp, prev_close: s.prev_close })
        });
        let hook: MarketsHook = Arc::new(move |stream: &[String], open: &[String]| {
            if let Some(hub) = &live {
                hub.set_positions(stream.to_vec());
            }
            if let Some(b) = crate::intraday_backfill::handle() {
                b.set_focus(open);
            }
        });
        let sync = Self::new(d.adapter.id(), account, brokers.clock.clone(), data_dir, prices, hook);
        let (s, b) = (sync.clone(), brokers.clone());
        tokio::spawn(async move {
            loop {
                let now = tradoor_brokers::now_ms();
                s.tick(now, b.dhan.as_ref().map_or(TokenInfo::NONE, |d| d.adapter.token())).await;
                b.set_account(s.status());
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                    _ = s.wake.notified() => {}
                }
            }
        });
        Some(sync)
    }

    /// The holdings as the broker last answered, and when; none where it never has.
    pub fn holdings(&self) -> Option<(Vec<Holding>, i64)> {
        let st = lock(&self.state);
        Some((st.saved.holdings.clone(), st.saved.holdings_at?))
    }

    /// The groups due at `now`, or none while paused.
    fn due(&self, st: &SyncState, now: i64, token: TokenInfo) -> Vec<Group> {
        if st.unsupported || now < st.not_before || !token.valid || st.refused == Some(token) {
            return Vec::new();
        }
        let hours = in_hours(&self.clock, now);
        GROUPS.into_iter().filter(|g| st.forced || st.done.get(g).is_none_or(|at| now - at >= g.every(hours))).collect()
    }

    /// Reads what is due at `now` with the token in use being `token`; true
    /// when anything was asked.
    pub async fn tick(&self, now: i64, token: TokenInfo) -> bool {
        let due = {
            let mut st = lock(&self.state);
            // A new token: try again at once.
            if st.refused.is_some_and(|r| r != token) && token.valid {
                st.refused = None;
                st.not_before = 0;
                st.failures = 0;
            }
            let due = self.due(&st, now, token);
            if !token.valid && !st.unsupported {
                st.error = Some("no valid Dhan token: paste one in Settings → Broker".into());
                st.ok = false;
            }
            st.forced = false;
            due
        };
        if due.is_empty() {
            return false;
        }
        lock(&self.state).last_attempt = Some(now);
        let mut failed = None;
        for g in &due {
            let r = match g {
                Group::Fast => self.read_fast(now).await,
                Group::Funds => self.account.funds().await.map(|f| lock(&self.state).saved.funds = Some(f)),
                Group::Holdings => self.account.holdings().await.map(|h| {
                    let mut st = lock(&self.state);
                    (st.saved.holdings, st.saved.holdings_at) = (h, Some(now));
                }),
            };
            match r {
                Ok(()) => {
                    lock(&self.state).done.insert(*g, now);
                }
                // One group failing does not keep the others from being read; a
                // refused token stops them all.
                Err(e) => {
                    let auth = matches!(e, BrokerError::Auth { .. });
                    tracing::warn!(group = ?g, reason = %reason(&e), "Dhan account read failed");
                    if failed.is_none() || auth {
                        failed = Some(e);
                    }
                    if auth {
                        break;
                    }
                }
            }
        }
        let mut st = lock(&self.state);
        match failed {
            None => {
                st.ok = true;
                st.error = None;
                st.failures = 0;
                st.not_before = 0;
            }
            Some(e) => {
                st.ok = false;
                st.error = Some(reason(&e));
                st.failures += 1;
                let backoff = (BACKOFF_FIRST << (st.failures - 1).min(10)).min(BACKOFF_MAX);
                st.not_before = now
                    + match &e {
                        BrokerError::RateLimited { retry_ms } => backoff.max(*retry_ms as i64),
                        _ => backoff,
                    };
                match e {
                    BrokerError::Auth { .. } => st.refused = Some(token),
                    BrokerError::Unsupported(_) => st.unsupported = true,
                    _ => {}
                }
                tracing::warn!(error = %st.error.as_deref().unwrap_or(""), failures = st.failures, retry_in_s = (st.not_before - now) / 1000, "broker account: read failed");
            }
        }
        let changed = self.markets_changed(&mut st);
        let saved = st.saved.clone();
        drop(st);
        if let Some((stream, open)) = changed {
            (self.hook)(&stream, &open);
        }
        if let Ok(bytes) = serde_json::to_vec(&saved)
            && let Err(e) = tradoor_brokers::config::write_private(&self.dir.join("snapshot.json"), &bytes)
        {
            tracing::warn!(error = %e, "broker account: snapshot not saved");
        }
        true
    }

    /// Positions, orders and trades, kept together; the new trades journalled.
    async fn read_fast(&self, now: i64) -> Result<(), BrokerError> {
        let positions = self.account.positions().await?;
        let orders = self.account.orders_today().await?;
        let trades = self.account.trades_today().await?;
        let new = self.journal(&trades, now);
        if new > 0 {
            tracing::info!(new, "broker account: trades journalled");
        }
        let mut st = lock(&self.state);
        st.saved.positions = positions;
        st.saved.orders = orders;
        st.saved.trades = trades;
        st.saved.as_of = Some(now);
        Ok(())
    }

    /// Appends the trades not yet in their day's file; how many were new.
    pub fn journal(&self, trades: &[Trade], now: i64) -> usize {
        let mut st = lock(&self.state);
        let mut new = 0;
        for t in trades {
            let day = day_of(t.time_ms.unwrap_or(now));
            let path = self.dir.join("trades").join(format!("{day}.jsonl"));
            if st.seen_day.as_deref() != Some(day.as_str()) {
                st.seen = std::fs::read_to_string(&path)
                    .unwrap_or_default()
                    .lines()
                    .filter_map(|l| serde_json::from_str::<Value>(l).ok()?.get("id")?.as_str().map(str::to_string))
                    .collect();
                st.seen_day = Some(day.clone());
            }
            if st.seen.contains(&t.id) {
                continue;
            }
            let line = json!({ "broker": self.broker, "id": t.id, "orderId": t.order_id, "market": t.market, "symbol": t.symbol, "exchange": t.exchange, "side": side_name(t.side), "qty": t.qty, "price": t.price, "product": product_name(t.product), "time": t.time_ms, "seen": now });
            match append_private(&path, &format!("{line}\n")) {
                Ok(()) => {
                    st.seen.insert(t.id.clone());
                    new += 1;
                }
                Err(e) => tracing::warn!(error = %e, "broker account: a trade could not be journalled"),
            }
        }
        new
    }

    /// The markets to stream and focus, when they changed since last told.
    fn markets_changed(&self, st: &mut SyncState) -> Option<(Vec<String>, Vec<String>)> {
        let mut seen = HashSet::new();
        let open: Vec<String> = st.saved.positions.iter().filter(|p| p.qty != 0).filter_map(|p| p.market.clone()).filter(|m| seen.insert(m.clone())).collect();
        let mut stream = open.clone();
        stream.extend(st.saved.holdings.iter().filter(|h| h.qty > 0).filter_map(|h| h.market.clone()).filter(|m| seen.insert(m.clone())));
        let now = (stream, open);
        (st.streamed != now).then(|| {
            st.streamed = now.clone();
            now
        })
    }

    /// Asks for every read at once: false when one was asked within the debounce.
    pub fn refresh(&self, now: i64) -> bool {
        let mut st = lock(&self.state);
        if st.last_refresh.is_some_and(|at| now - at < REFRESH_DEBOUNCE) {
            return false;
        }
        st.last_refresh = Some(now);
        st.forced = true;
        // A refresh skips a backoff, not a refused token.
        st.not_before = 0;
        drop(st);
        self.wake.notify_one();
        true
    }

    /// `{lastSync, ok, error}` for the owner's broker status.
    pub fn status(&self) -> Value {
        let st = lock(&self.state);
        json!({ "lastSync": st.last_attempt, "ok": st.ok, "error": st.error })
    }

    /// The `/api/broker/account` answer at `now`.
    pub fn view(&self, now: i64) -> Value {
        let st = lock(&self.state);
        let stale_after = if in_hours(&self.clock, now) { 6 * FAST_IN } else { 3 * FAST_OUT };
        let stale = st.saved.as_of.is_none_or(|at| now - at > stale_after);
        view(self.broker, &st.saved, &*self.prices, stale, st.error.as_deref())
    }
}

pub fn side_name(s: Side) -> &'static str {
    match s {
        Side::Buy => "buy",
        Side::Sell => "sell",
    }
}

pub fn product_name(p: Product) -> &'static str {
    match p {
        Product::Cnc => "cnc",
        Product::Intraday => "intraday",
        Product::Margin => "margin",
        Product::Mtf => "mtf",
    }
}

fn kind_name(k: Option<OrderKind>) -> Option<&'static str> {
    Some(match k? {
        OrderKind::Limit => "limit",
        OrderKind::Market => "market",
        OrderKind::Sl => "sl",
        OrderKind::SlM => "slm",
    })
}

/// A position's unrealised P&L at `ltp`: (ltp − avg) × net quantity.
pub fn unrealised(p: &Position, ltp: f64) -> f64 {
    (ltp - p.avg_price) * p.qty as f64
}

/// A position's P&L for the day, marked to market: today's sales less
/// today's buys, plus the net quantity at `ltp`, less the carried quantity at
/// the previous close. `None` when a figure it needs is missing (no live
/// price for an open position, no previous close for a carried one, or the
/// day's values absent where there were trades).
pub fn position_day_pnl(p: &Position, ltp: Option<f64>, prev_close: Option<f64>) -> Option<f64> {
    let values_known = !(p.day_buy_qty != 0 && p.day_buy_value == 0.0) && !(p.day_sell_qty != 0 && p.day_sell_value == 0.0);
    // No trade today and nothing carried: the figures are not the day's (or not given).
    if !values_known || (p.day_buy_qty == 0 && p.day_sell_qty == 0 && p.carry_qty == 0) {
        return None;
    }
    let held = if p.qty != 0 { ltp? * p.qty as f64 } else { 0.0 };
    let carried = if p.carry_qty != 0 { prev_close? * p.carry_qty as f64 } else { 0.0 };
    Some(p.day_sell_value - p.day_buy_value + held - carried)
}

/// The answer, from what is kept and the live prices.
pub fn view(broker: &str, saved: &Saved, prices: &dyn Fn(&str) -> Option<LivePrice>, stale: bool, error: Option<&str>) -> Value {
    let live = |m: &Option<String>| m.as_deref().and_then(prices).filter(|p| p.ltp.is_finite() && p.ltp > 0.0);
    let (mut realised, mut unreal, mut day) = (0.0, 0.0, 0.0);
    let positions: Vec<Value> = saved
        .positions
        .iter()
        .map(|p| {
            let lp = live(&p.market);
            let ltp = lp.map(|l| l.ltp);
            let u = match ltp {
                Some(ltp) => unrealised(p, ltp),
                None => p.unrealised,
            };
            let d = position_day_pnl(p, ltp, lp.and_then(|l| l.prev_close)).unwrap_or(p.realised + u);
            realised += p.realised;
            unreal += u;
            day += d;
            json!({
                "market": p.market, "symbol": p.symbol, "exchange": p.exchange, "product": product_name(p.product),
                "side": match p.side { PositionSide::Long => "long", PositionSide::Short => "short", PositionSide::Closed => "closed" },
                "netQty": p.qty, "buyQty": p.buy_qty, "sellQty": p.sell_qty, "buyAvg": p.buy_avg, "sellAvg": p.sell_avg, "avgPrice": p.avg_price,
                "ltp": ltp, "realised": p.realised, "unrealised": u, "dayPnl": d, "carryForward": p.carry_forward,
            })
        })
        .collect();
    let (mut invested, mut current) = (0.0, 0.0);
    let holdings: Vec<Value> = saved
        .holdings
        .iter()
        .map(|h| {
            let lp = live(&h.market);
            let ltp = lp.map(|l| l.ltp).or(h.ltp);
            let q = h.qty as f64;
            let cost = h.avg_price * q;
            let value = ltp.map_or(cost, |p| p * q);
            let pnl = value - cost;
            let change = lp.and_then(|l| Some(q * (l.ltp - l.prev_close.filter(|c| *c > 0.0)?)));
            invested += cost;
            current += value;
            day += change.unwrap_or(0.0);
            json!({
                "market": h.market, "symbol": h.symbol, "isin": h.isin, "qty": h.qty, "t1Qty": h.t1_qty, "mtfQty": h.mtf_qty, "mtfT1Qty": h.mtf_t1_qty,
                "availableQty": h.available_qty, "collateralQty": h.collateral_qty, "avgCost": h.avg_price, "ltp": ltp, "value": value,
                "invested": cost, "pnl": pnl, "pnlPct": if cost > 0.0 { pnl / cost * 100.0 } else { 0.0 }, "dayChange": change,
            })
        })
        .collect();
    let orders: Vec<Value> = saved
        .orders
        .iter()
        .map(|o| {
            json!({
                "id": o.id, "market": o.market, "symbol": o.symbol, "side": side_name(o.side), "qty": o.qty, "filledQty": o.filled_qty,
                "remainingQty": o.remaining_qty, "price": o.price, "triggerPrice": o.trigger_price, "avgPrice": o.avg_price, "type": kind_name(o.kind),
                "product": product_name(o.product), "validity": o.validity.to_ascii_lowercase(), "status": o.status, "time": o.time_ms, "updated": o.updated_ms,
                "error": o.error, "tag": o.tag,
            })
        })
        .collect();
    let trades: Vec<Value> = saved
        .trades
        .iter()
        .map(|t| json!({ "id": t.id, "orderId": t.order_id, "market": t.market, "symbol": t.symbol, "side": side_name(t.side), "qty": t.qty, "price": t.price, "product": product_name(t.product), "time": t.time_ms }))
        .collect();
    json!({
        "broker": broker,
        "asOf": saved.as_of,
        "stale": stale,
        "error": error,
        "funds": saved.funds.map(|f| json!({ "available": f.available, "used": f.used, "collateral": f.collateral, "withdrawable": f.withdrawable, "sodLimit": f.sod_limit, "receivable": f.receivable, "blockedPayout": f.blocked_payout })),
        "positions": positions,
        "holdings": holdings,
        "orders": orders,
        "trades": trades,
        "totals": { "invested": invested, "current": current, "holdingsPnl": current - invested, "dayPnl": day, "positionsRealised": realised, "positionsUnrealised": unreal },
    })
}

/// The sync, for the owner alone: 401 signed out, 403 for anyone else, 404
/// when no broker account is read here.
async fn owned(state: &AppState, headers: &HeaderMap, what: &str) -> ApiResult<Arc<AccountSync>> {
    let (caller, account) = crate::brokers::caller_of(state, headers).await;
    gate(caller, account.as_deref(), state.account.as_ref(), what)
}

/// The owner check of `owned`: the token PUT's (`brokers::owner_only`), then whether a sync runs.
fn gate(caller: Caller, account: Option<&str>, sync: Option<&Arc<AccountSync>>, what: &str) -> ApiResult<Arc<AccountSync>> {
    owner_only(caller, account, what)?;
    sync.cloned().ok_or_else(|| ApiError::not_found("no broker account is read on this server"))
}

/// `GET /api/broker/account`: the owner's broker account (module docs).
pub async fn get(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let sync = owned(&state, &headers, "see the broker account").await?;
    Ok(Json(sync.view(tradoor_brokers::now_ms())))
}

/// `POST /api/broker/account/refresh`: reads everything again now (once per
/// five seconds; a second ask within them is folded into the first).
pub async fn refresh(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<(StatusCode, Json<Value>)> {
    let sync = owned(&state, &headers, "refresh the broker account").await?;
    let queued = sync.refresh(tradoor_brokers::now_ms());
    Ok((StatusCode::ACCEPTED, Json(json!({ "queued": queued }))))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use tradoor_brokers::fake::{FakeAccount, FakeBroker};

    use super::*;

    static DIRS: AtomicU64 = AtomicU64::new(0);

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tradoor-server-broker-account-{}-{}-{}", std::process::id(), tradoor_brokers::now_ms(), DIRS.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// 2026-12-14 (a Monday) at `h:m` IST.
    fn at(h: u32, m: u32) -> i64 {
        IstDate(20_801).at_minute(h * 60 + m)
    }

    const TOKEN: TokenInfo = TokenInfo { valid: true, expires_at: Some(1) };

    fn trade(id: &str, ms: i64) -> Trade {
        Trade { id: id.into(), order_id: "o1".into(), market: Some("index:RELIANCE_NS".into()), symbol: "RELIANCE".into(), exchange: "NSE".into(), side: Side::Buy, qty: 5, price: 98440.25, product: Product::Intraday, time_ms: Some(ms) }
    }

    fn account() -> FakeAccount {
        let mut long = Position::simple("index:RELIANCE_NS", Product::Intraday, 10, 1300.0, 0.0);
        long.unrealised = 7.0;
        let flat = Position::simple("index:TCS_NS", Product::Intraday, 0, 0.0, 12.0);
        let holding = Holding { market: Some("index:INFY_NS".into()), symbol: "INFY".into(), exchange: "ALL".into(), qty: 4, avg_price: 1000.0, ltp: Some(1100.0), ..Holding::default() };
        FakeAccount { funds: Funds { available: 98440.0, ..Funds::default() }, positions: vec![long, flat], holdings: vec![holding], trades: vec![trade("t1", at(9, 20))], ..FakeAccount::default() }
    }

    /// What the markets hook was told, each time.
    type Told = Arc<Mutex<Vec<(Vec<String>, Vec<String>)>>>;

    struct Rig {
        sync: Arc<AccountSync>,
        fake: Arc<FakeBroker>,
        told: Told,
        dir: PathBuf,
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn rig(prices: HashMap<String, LivePrice>) -> Rig {
        let dir = temp_dir();
        let fake = Arc::new(FakeBroker::new().with_account(account()));
        let told: Told = Arc::default();
        let t = told.clone();
        let sync = AccountSync::new("dhan", fake.clone(), NseClock::new(), &dir, Arc::new(move |m: &str| prices.get(m).copied()), Arc::new(move |s: &[String], o: &[String]| t.lock().unwrap().push((s.to_vec(), o.to_vec()))));
        Rig { sync, fake, told, dir }
    }

    fn count(fake: &FakeBroker, what: &str) -> usize {
        fake.account_calls().iter().filter(|c| **c == what).count()
    }

    #[tokio::test]
    async fn the_cadence_follows_market_hours() {
        let r = rig(HashMap::new());
        let t0 = at(10, 0);
        assert!(r.sync.tick(t0, TOKEN).await);
        assert_eq!(r.fake.account_calls(), ["positions", "orders", "trades", "funds", "holdings"], "everything at start");
        assert!(!r.sync.tick(t0 + 9_000, TOKEN).await, "nothing due within 10 s");
        assert!(r.sync.tick(t0 + 10_000, TOKEN).await);
        assert_eq!((count(&r.fake, "positions"), count(&r.fake, "funds"), count(&r.fake, "holdings")), (2, 1, 1));
        r.sync.tick(t0 + 30_000, TOKEN).await;
        assert_eq!((count(&r.fake, "positions"), count(&r.fake, "funds")), (3, 2));
        r.sync.tick(t0 + 10 * 60_000, TOKEN).await;
        assert_eq!(count(&r.fake, "holdings"), 2, "holdings every 10 min in hours");

        // After hours: every 5 min.
        let ev = at(16, 0);
        r.sync.tick(ev, TOKEN).await;
        let n = count(&r.fake, "positions");
        r.sync.tick(ev + 4 * 60_000, TOKEN).await;
        assert_eq!(count(&r.fake, "positions"), n);
        r.sync.tick(ev + 5 * 60_000, TOKEN).await;
        assert_eq!(count(&r.fake, "positions"), n + 1);
        // A Saturday is outside hours all day.
        assert!(!in_hours(&NseClock::new(), IstDate(20_806).at_minute(11 * 60)));
        assert!(in_hours(&NseClock::new(), at(9, 0)) && !in_hours(&NseClock::new(), at(15, 45)));
    }

    #[tokio::test]
    async fn a_refused_token_stops_reads_until_it_changes() {
        let r = rig(HashMap::new());
        r.fake.set_account(FakeAccount { error: Some(BrokerError::Auth { expired: true }), ..FakeAccount::default() });
        let t0 = at(10, 0);
        assert!(r.sync.tick(t0, TOKEN).await);
        assert_eq!(r.fake.account_calls().len(), 1);
        assert_eq!(r.sync.status()["ok"], false);
        for i in 1..20 {
            assert!(!r.sync.tick(t0 + i * 60_000, TOKEN).await, "paused for the refused token");
        }
        r.sync.refresh(t0 + 30 * 60_000);
        assert!(!r.sync.tick(t0 + 30 * 60_000, TOKEN).await, "a refresh does not lift it");
        assert!(!r.sync.tick(t0 + 31 * 60_000, TokenInfo::NONE).await, "no token: nothing asked");
        r.fake.set_account(account());
        let fresh = TokenInfo { valid: true, expires_at: Some(2) };
        assert!(r.sync.tick(t0 + 32 * 60_000, fresh).await, "a new token: at once");
        assert_eq!(r.sync.status()["ok"], true);
        assert_eq!(r.sync.status()["error"], Value::Null);
    }

    #[tokio::test]
    async fn failures_back_off_and_refresh_is_debounced() {
        let r = rig(HashMap::new());
        r.fake.set_account(FakeAccount { error: Some(BrokerError::Network("x".into())), ..FakeAccount::default() });
        let t0 = at(10, 0);
        r.sync.tick(t0, TOKEN).await;
        assert!(!r.sync.tick(t0 + 4_000, TOKEN).await, "5 s first");
        assert!(r.sync.tick(t0 + 5_000, TOKEN).await);
        assert!(!r.sync.tick(t0 + 14_000, TOKEN).await, "then 10 s");
        assert!(r.sync.tick(t0 + 15_000, TOKEN).await);
        assert_eq!(r.sync.status()["error"], "Dhan could not be reached");

        r.fake.set_account(account());
        assert!(r.sync.refresh(t0 + 16_000), "a refresh skips the backoff");
        assert!(!r.sync.refresh(t0 + 18_000), "debounced");
        assert!(r.sync.tick(t0 + 18_000, TOKEN).await);
        assert_eq!(r.sync.status()["ok"], true);
        assert!(r.sync.refresh(t0 + 21_001));
        assert!(r.sync.tick(t0 + 21_001, TOKEN).await, "forced, holdings too");
    }

    #[tokio::test]
    async fn trades_are_journalled_once_per_exchange_id() {
        let r = rig(HashMap::new());
        r.sync.tick(at(10, 0), TOKEN).await;
        r.sync.refresh(at(10, 1));
        r.sync.tick(at(10, 1), TOKEN).await;
        let path = r.dir.join("account/trades/20261214.jsonl");
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 1);
        // A restart reads the day's ids back.
        let again = AccountSync::new("dhan", r.fake.clone(), NseClock::new(), &r.dir, Arc::new(|_: &str| None), Arc::new(|_: &[String], _: &[String]| {}));
        assert_eq!(again.journal(&[trade("t1", at(9, 20)), trade("t2", at(11, 0))], at(11, 0)), 1);
        assert_eq!(again.journal(&[trade("t2", at(11, 0))], at(11, 1)), 0);
        let lines: Vec<Value> = std::fs::read_to_string(&path).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(lines.iter().map(|l| l["id"].as_str().unwrap()).collect::<Vec<_>>(), ["t1", "t2"]);
        assert_eq!((lines[0]["side"].as_str(), lines[0]["product"].as_str(), lines[0]["broker"].as_str()), (Some("buy"), Some("intraday"), Some("dhan")));
        // Another day's trade goes to its own file.
        assert_eq!(again.journal(&[trade("t9", at(10, 0) + 86_400_000)], at(10, 0) + 86_400_000), 1);
        assert!(r.dir.join("account/trades/20261215.jsonl").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(r.dir.join("account/snapshot.json")).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[tokio::test]
    async fn open_positions_and_holdings_are_streamed_and_the_snapshot_kept() {
        let r = rig(HashMap::new());
        r.sync.tick(at(10, 0), TOKEN).await;
        r.sync.tick(at(10, 0) + 10_000, TOKEN).await;
        let told = r.told.lock().unwrap().clone();
        assert_eq!(told.len(), 1, "told once, on change");
        assert_eq!(told[0], (vec!["index:RELIANCE_NS".to_string(), "index:INFY_NS".to_string()], vec!["index:RELIANCE_NS".to_string()]), "the flat position is not streamed");
        // The snapshot is read back after a restart, stale until a read.
        let again = AccountSync::new("dhan", r.fake.clone(), NseClock::new(), &r.dir, Arc::new(|_: &str| None), Arc::new(|_: &[String], _: &[String]| {}));
        let v = again.view(at(10, 0) + 10_000);
        assert_eq!(v["positions"].as_array().unwrap().len(), 2);
        assert_eq!(v["stale"], false);
        assert_eq!(again.view(at(10, 5))["stale"], true);
    }

    #[test]
    fn pnl_with_live_prices() {
        // Intraday long 10 @ 1300, live 1305: +50 unrealised and for the day.
        let long = Position::simple("index:RELIANCE_NS", Product::Intraday, 10, 1300.0, 0.0);
        assert_eq!(unrealised(&long, 1305.0), 50.0);
        assert_eq!(position_day_pnl(&long, Some(1305.0), None), Some(50.0));
        assert_eq!(position_day_pnl(&long, None, None), None, "no live price for an open position");
        // Short 4 @ 3000.5, live 2990: +42.
        let short = Position::simple("index:TCS_NS", Product::Intraday, -4, 3000.5, 0.0);
        assert_eq!(unrealised(&short, 2990.0), 42.0);
        assert_eq!(position_day_pnl(&short, Some(2990.0), None), Some(42.0));
        // Carried 5 MTF, no trades today, previous close 1705, live 1710: +25 for the day.
        let mut mtf = Position::simple("index:HDFCBANK_NS", Product::Mtf, 5, 1700.0, 0.0);
        (mtf.carry_forward, mtf.carry_qty, mtf.day_buy_qty, mtf.day_buy_value) = (true, 5, 0, 0.0);
        assert_eq!(position_day_pnl(&mtf, Some(1710.0), Some(1705.0)), Some(25.0));
        assert_eq!(position_day_pnl(&mtf, Some(1710.0), None), None);
        // Carried 2 sold today at 1510, previous close 1495: +30 (closed: no price needed for the rest).
        let mut sold = Position::simple("index:INFY_NS", Product::Cnc, 0, 0.0, 20.0);
        (sold.carry_qty, sold.day_sell_qty, sold.day_sell_value) = (2, 2, 3020.0);
        assert_eq!(position_day_pnl(&sold, None, Some(1495.0)), Some(30.0));

        let prices = |m: &str| match m {
            "index:RELIANCE_NS" => Some(LivePrice { ltp: 1305.0, prev_close: Some(1290.0) }),
            "index:INFY_NS" => Some(LivePrice { ltp: 1120.0, prev_close: Some(1110.0) }),
            _ => None,
        };
        let saved = Saved { as_of: Some(1), positions: account().positions, holdings: account().holdings, ..Saved::default() };
        let v = view("dhan", &saved, &prices, false, None);
        let p = &v["positions"][0];
        assert_eq!((p["ltp"].as_f64(), p["unrealised"].as_f64(), p["dayPnl"].as_f64(), p["side"].as_str(), p["product"].as_str()), (Some(1305.0), Some(50.0), Some(50.0), Some("long"), Some("intraday")));
        let flat = &v["positions"][1];
        assert_eq!((flat["ltp"].clone(), flat["unrealised"].as_f64(), flat["realised"].as_f64(), flat["side"].as_str()), (Value::Null, Some(0.0), Some(12.0), Some("closed")));
        let h = &v["holdings"][0];
        assert_eq!((h["ltp"].as_f64(), h["value"].as_f64(), h["invested"].as_f64(), h["pnl"].as_f64(), h["pnlPct"].as_f64(), h["dayChange"].as_f64()), (Some(1120.0), Some(4480.0), Some(4000.0), Some(480.0), Some(12.0), Some(40.0)));
        assert_eq!(v["totals"], json!({ "invested": 4000.0, "current": 4480.0, "holdingsPnl": 480.0, "dayPnl": 50.0 + 12.0 + 40.0, "positionsRealised": 12.0, "positionsUnrealised": 50.0 }));
        // Without live prices: the broker's figures; the holding at the broker's price, no day change.
        let v = view("dhan", &saved, &|_| None, true, Some("x"));
        assert_eq!((v["positions"][0]["unrealised"].as_f64(), v["positions"][0]["dayPnl"].as_f64()), (Some(7.0), Some(7.0)));
        assert_eq!((v["holdings"][0]["ltp"].as_f64(), v["holdings"][0]["dayChange"].clone()), (Some(1100.0), Value::Null));
        assert_eq!((v["stale"].as_bool(), v["error"].as_str(), v["funds"].clone()), (Some(true), Some("x"), Value::Null));
    }

    #[test]
    fn the_answer_has_every_field_of_the_contract() {
        let mut a = account();
        a.orders = vec![BookOrder {
            id: "1".into(), market: None, symbol: "X".into(), exchange: "NSE".into(), side: Side::Sell, qty: 5, filled_qty: 0, remaining_qty: 5, price: 1.0, trigger_price: 2.0, avg_price: 0.0,
            kind: Some(OrderKind::SlM), product: Product::Mtf, validity: "DAY".into(), status: "rejected".into(), time_ms: Some(3), updated_ms: Some(4), error: Some("no".into()), tag: None,
        }];
        let saved = Saved { as_of: Some(1), funds: Some(a.funds), positions: a.positions, holdings: a.holdings, orders: a.orders, trades: a.trades, holdings_at: None };
        let v = view("dhan", &saved, &|_| None, false, None);
        let keys = |v: &Value| { let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect(); k.sort(); k };
        let sorted = |s: &[&str]| { let mut k: Vec<String> = s.iter().map(|x| x.to_string()).collect(); k.sort(); k };
        assert_eq!(keys(&v), sorted(&["broker", "asOf", "stale", "error", "funds", "positions", "holdings", "orders", "trades", "totals"]));
        assert_eq!(keys(&v["funds"]), sorted(&["available", "used", "collateral", "withdrawable", "sodLimit", "receivable", "blockedPayout"]));
        assert_eq!(keys(&v["positions"][0]), sorted(&["market", "symbol", "exchange", "product", "side", "netQty", "buyQty", "sellQty", "buyAvg", "sellAvg", "avgPrice", "ltp", "realised", "unrealised", "dayPnl", "carryForward"]));
        assert_eq!(keys(&v["holdings"][0]), sorted(&["market", "symbol", "isin", "qty", "t1Qty", "mtfQty", "mtfT1Qty", "availableQty", "collateralQty", "avgCost", "ltp", "value", "invested", "pnl", "pnlPct", "dayChange"]));
        assert_eq!(keys(&v["orders"][0]), sorted(&["id", "market", "symbol", "side", "qty", "filledQty", "remainingQty", "price", "triggerPrice", "avgPrice", "type", "product", "validity", "status", "time", "updated", "error", "tag"]));
        assert_eq!(keys(&v["trades"][0]), sorted(&["id", "orderId", "market", "symbol", "side", "qty", "price", "product", "time"]));
        assert_eq!(keys(&v["totals"]), sorted(&["invested", "current", "holdingsPnl", "dayPnl", "positionsRealised", "positionsUnrealised"]));
        let o = &v["orders"][0];
        assert_eq!((o["type"].as_str(), o["product"].as_str(), o["side"].as_str(), o["validity"].as_str(), o["time"].as_i64()), (Some("slm"), Some("mtf"), Some("sell"), Some("day"), Some(3)));
    }

    #[test]
    fn only_the_owner_reads_the_account() {
        let r = rig(HashMap::new());
        let me = "owner-0000000000000001";
        let status = |res: ApiResult<Arc<AccountSync>>| res.err().map(|e| e.0);
        assert_eq!(status(gate(Caller::Anonymous, None, Some(&r.sync), "x")), Some(StatusCode::UNAUTHORIZED));
        assert_eq!(status(gate(Caller::Account, Some("someone-else-00000001"), Some(&r.sync), "x")), Some(StatusCode::FORBIDDEN));
        assert_eq!(status(gate(Caller::Owner, Some(me), None, "x")), Some(StatusCode::NOT_FOUND));
        assert!(gate(Caller::Owner, Some(me), Some(&r.sync), "x").is_ok());
        // The owner's status carries the sync's state; nobody else's does.
        let b = Brokers::with_adapter(r.fake.clone());
        b.set_account(r.sync.status());
        assert_eq!(b.status(0, true)["brokers"][0]["account"], json!({ "lastSync": null, "ok": false, "error": null }));
        assert!(b.status(0, false)["brokers"][0].get("account").is_none());
    }

    /// Captures what is logged on this thread.
    #[derive(Clone, Default)]
    struct Logs(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for Logs {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn logs_and_status_carry_no_amounts_ids_or_messages() {
        let logs = Logs::default();
        let w = logs.clone();
        let subscriber = tracing_subscriber::fmt().with_ansi(false).with_writer(move || w.clone()).with_max_level(tracing::Level::TRACE).finish();
        let _guard = tracing::subscriber::set_default(subscriber);
        let r = rig(HashMap::new());
        r.sync.tick(at(10, 0), TOKEN).await;
        r.fake.set_account(FakeAccount { error: Some(BrokerError::Upstream { status: 400, code: "DH-906".into(), msg: "balance 98440 for 1000000001".into() }), ..FakeAccount::default() });
        r.sync.refresh(at(10, 1));
        r.sync.tick(at(10, 1), TOKEN).await;
        let text = String::from_utf8(logs.0.lock().unwrap().clone()).unwrap() + &r.sync.status().to_string();
        // (Whether a line shows depends on other tests' threads: tracing caches interest per callsite.)
        assert!(text.contains("DH-906"), "{text}");
        for secret in ["98440", "1000000001", "RELIANCE", "INFY", "t1"] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
    }
}
