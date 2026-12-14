//! Dhan's full market depth feeds: 20 levels a side (up to 50 instruments a
//! connection) and 200 levels a side (one instrument a connection), for the
//! server's order book heatmap. docs/brokers/dhan-api.md §5.4; the design is
//! docs/phase-a/heatmap.md.
//!
//! - Connects to `{url}?token=…&clientId=…&authType=2`, the token and client
//!   id percent-encoded. The URL holds the token, so it is never logged.
//! - Packets: a 12-byte header (length i16, code u8 — 41 bids, 51 asks, 50
//!   disconnect —, segment u8, security id u32, then a u32 that is a sequence
//!   on the 20-level feed and the number of rows on the 200-level one), then
//!   16-byte levels (price f64, quantity u32, orders u32). Several stacked in
//!   one message ([`decode`] reads any number, bounds-checked).
//! - [`DepthFeed`] holds up to `connections_20` 20-level connections (the
//!   shortlist and the charts open on it, kept on the connection they were
//!   given) and one 200-level connection (the market the owner's heatmap
//!   shows; another market makes a new connection: one instrument each).
//! - Backoff, staleness and a refused token are handled as the main feed
//!   handles them (`feed.rs`): a refused token (807-809, HTTP 401/403) stops a
//!   connection until a new token is set or the token is renewed.
//! - `TRADOOR_DHAN_RECORD=dir` writes every binary frame to
//!   `dir/dhan-depth20-{ms}.bin` / `dhan-depth200-{ms}.bin`, read back by
//!   [`super::feed::read_recording`]: fixtures from a real session.
//!
//! Unverified against Dhan (its sockets take the token in the URL, which this
//! sandbox's proxy cannot carry): what the length field counts; whether the
//! 200-level rows field is the rows sent; which of the two documented
//! disconnect layouts is sent; whether the 200-level socket takes an
//! unsubscribe (it is not relied on: another market is another connection).

use std::collections::HashSet;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use tokio::sync::{Notify, mpsc};
use tokio_tungstenite::tungstenite::{self, Message};

use super::feed::{Directory, Ws, describe, feed_key, query_value, with_path};
use super::instruments::split_id;
use super::packets::DISCONNECT_REQUEST;
use crate::config::TokenStore;
use crate::types::{FeedStatus, InstrumentId, Secret};

/// The 20-level feed.
pub const URL_20: &str = "wss://depth-api-feed.dhan.co/twentydepth";
/// The 200-level feed.
pub const URL_200: &str = "wss://full-depth-api.dhan.co/twohundreddepth";
/// Overrides of the two URLs (tests, a mock).
pub const ENV_URL_20: &str = "TRADOOR_DHAN_DEPTH20_URL";
pub const ENV_URL_200: &str = "TRADOOR_DHAN_DEPTH200_URL";

/// The header every depth packet starts with.
pub const HEADER: usize = 12;
/// One level: price f64, quantity u32, orders u32.
pub const LEVEL: usize = 16;
/// Levels a side on the 20-level feed.
pub const ROWS_20: usize = 20;
/// The most levels a side on the 200-level feed.
pub const MAX_ROWS_200: usize = 200;
/// A 20-level packet's size.
pub const PACKET_20: usize = HEADER + ROWS_20 * LEVEL;
/// Instruments one 20-level connection carries.
pub const PER_CONNECTION_20: usize = 50;
/// 20-level connections held at most. With the main feed and the 200-level
/// one, four of the five connections Dhan allows a user.
pub const CONNECTIONS_20: usize = 2;

/// Response codes.
pub mod code {
    pub const BID: u8 = 41;
    pub const ASK: u8 = 51;
    pub const DISCONNECT: u8 = 50;
}

/// Request codes: subscribe and unsubscribe full depth.
pub const SUBSCRIBE: u8 = 23;
pub const UNSUBSCRIBE: u8 = 25;

/// Which feed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub enum Depth {
    Twenty,
    TwoHundred,
}

impl Depth {
    pub fn name(self) -> &'static str {
        match self {
            Self::Twenty => "20",
            Self::TwoHundred => "200",
        }
    }
}

/// One price level.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Level {
    pub price: f64,
    pub qty: u32,
    pub orders: u32,
}

/// One side of one instrument's book, as a packet gives it whole.
#[derive(Clone, Debug, PartialEq)]
pub struct SidePacket {
    pub bid: bool,
    pub segment: u8,
    pub security_id: u32,
    /// Levels with a price and a quantity, in the order sent (best first).
    pub levels: Vec<Level>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Side(SidePacket),
    /// The server is closing the connection, with Dhan's reason (807-809: the token).
    Disconnect { reason: u16 },
    /// A code not known here, sized by its length field.
    Unknown { code: u8, len: usize },
}

/// What one message held.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Decoded {
    pub items: Vec<Item>,
    /// Bytes left unread at the end: a truncated packet or one that could not be sized.
    pub unread: usize,
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn f64_at(b: &[u8], at: usize) -> Option<f64> {
    Some(f64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// A disconnect's reason, from either layout the docs give: an i16 at 12
/// (the docs) or a u32 at 8 (the SDK). The one that reads as a Dhan data
/// error (800-899) wins; else the first not zero.
fn disconnect_reason(b: &[u8]) -> u16 {
    let docs = u16_at(b, HEADER).filter(|_| b.len() >= HEADER + 2);
    let sdk = u32_at(b, 8).map(|v| u16::try_from(v).unwrap_or(u16::MAX));
    let dhan = |v: &u16| (800..900).contains(v);
    docs.filter(dhan).or(sdk.filter(dhan)).or(docs.filter(|v| *v != 0)).or(sdk).unwrap_or(0)
}

/// Every packet of one message from a depth feed, stacked or alone.
///
/// Bids and asks are sized by the feed: 20 levels, or on the 200-level feed
/// the rows its header gives (the length field when that does not fit). A
/// disconnect is read in both documented layouts. Reading stops at a packet
/// that does not fit or cannot be sized; levels without a price or quantity
/// (an empty level) are left out.
pub fn decode(depth: Depth, buf: &[u8]) -> Decoded {
    let mut out = Decoded::default();
    let mut off = 0usize;
    while buf.len().saturating_sub(off) >= HEADER {
        let b = &buf[off..];
        let len = usize::from(u16_at(b, 0).unwrap_or(0));
        let (code, segment) = (b[2], b[3]);
        let security_id = u32_at(b, 4).unwrap_or(0);
        let extra = u32_at(b, 8).unwrap_or(0) as usize;
        match code {
            code::BID | code::ASK => {
                let rows = match depth {
                    Depth::Twenty => Some(ROWS_20),
                    Depth::TwoHundred => {
                        let by_len = (len >= HEADER && (len - HEADER).is_multiple_of(LEVEL)).then(|| (len - HEADER) / LEVEL);
                        [Some(extra), by_len].into_iter().flatten().find(|r| *r <= MAX_ROWS_200 && HEADER + r * LEVEL <= b.len())
                    }
                };
                let Some(rows) = rows else { break };
                let size = HEADER + rows * LEVEL;
                if b.len() < size {
                    break;
                }
                let levels = (0..rows)
                    .filter_map(|i| {
                        let at = HEADER + i * LEVEL;
                        let (price, qty, orders) = (f64_at(b, at)?, u32_at(b, at + 8)?, u32_at(b, at + 12)?);
                        (price.is_finite() && price > 0.0 && qty > 0).then_some(Level { price, qty, orders })
                    })
                    .collect();
                out.items.push(Item::Side(SidePacket { bid: code == code::BID, segment, security_id, levels }));
                off += size;
            }
            code::DISCONNECT => {
                let size = if (HEADER..=b.len()).contains(&len) { len.max(HEADER + 2).min(b.len()) } else { (HEADER + 2).min(b.len()) };
                out.items.push(Item::Disconnect { reason: disconnect_reason(&b[..size]) });
                off += size;
            }
            _ => {
                if !(HEADER..=b.len()).contains(&len) {
                    break;
                }
                out.items.push(Item::Unknown { code, len });
                off += len;
            }
        }
    }
    out.unread = buf.len() - off;
    out
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct Request20<'a> {
    request_code: u8,
    instrument_count: usize,
    instrument_list: Vec<Item20<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct Item20<'a> {
    exchange_segment: &'a str,
    security_id: &'a str,
}

/// The 20-level feed's messages (un)subscribing `items` (segment name,
/// security id), [`PER_CONNECTION_20`] at most each.
pub fn requests_20<S: AsRef<str>>(request_code: u8, items: &[(S, S)]) -> Vec<String> {
    items
        .chunks(PER_CONNECTION_20)
        .map(|chunk| {
            let instrument_list: Vec<Item20<'_>> = chunk.iter().map(|(s, id)| Item20 { exchange_segment: s.as_ref(), security_id: id.as_ref() }).collect();
            serde_json::to_string(&Request20 { request_code, instrument_count: instrument_list.len(), instrument_list }).unwrap_or_default()
        })
        .collect()
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct Request200<'a> {
    request_code: u8,
    exchange_segment: &'a str,
    security_id: &'a str,
}

/// The 200-level feed's message (un)subscribing one instrument.
pub fn request_200(request_code: u8, segment: &str, security_id: &str) -> String {
    serde_json::to_string(&Request200 { request_code, exchange_segment: segment, security_id }).unwrap_or_default()
}

/// Whether a full-depth feed carries an instrument: NSE's cash and F&O only.
pub fn carries(id: &InstrumentId) -> bool {
    matches!(split_id(id), Some(("NSE_EQ" | "NSE_FNO", _)))
}

/// Where the depth feeds are and how they pace themselves.
#[derive(Clone, Debug)]
pub struct DepthConfig {
    pub url_20: String,
    pub url_200: String,
    pub client_id: Secret,
    pub min_backoff: Duration,
    pub max_backoff: Duration,
    /// A connection this long without a frame (pings included) is made again.
    pub stale: Duration,
    /// A connection this long lived resets the backoff.
    pub healthy: Duration,
    pub per_connection_20: usize,
    pub connections_20: usize,
    pub record_dir: Option<PathBuf>,
}

impl DepthConfig {
    /// Dhan's URLs, or `TRADOOR_DHAN_DEPTH20_URL` / `TRADOOR_DHAN_DEPTH200_URL`.
    pub fn new(client_id: Secret) -> Self {
        let pick = |key: &str, default: &str| std::env::var(key).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).unwrap_or_else(|| default.to_string());
        Self::with_urls(pick(ENV_URL_20, URL_20), pick(ENV_URL_200, URL_200), client_id)
    }

    pub fn with_urls(url_20: impl Into<String>, url_200: impl Into<String>, client_id: Secret) -> Self {
        Self {
            url_20: url_20.into(),
            url_200: url_200.into(),
            client_id,
            min_backoff: Duration::from_secs(2),
            max_backoff: Duration::from_secs(120),
            stale: Duration::from_secs(40),
            healthy: Duration::from_secs(60),
            per_connection_20: PER_CONNECTION_20,
            connections_20: CONNECTIONS_20,
            record_dir: std::env::var_os(super::feed::ENV_RECORD).filter(|v| !v.is_empty()).map(PathBuf::from),
        }
    }
}

/// What the depth feeds tell.
#[derive(Clone, Debug, PartialEq)]
pub enum DepthEvent {
    /// One side of a market's book, whole, as the feed sent it.
    Side { market: Arc<str>, depth: Depth, bid: bool, levels: Vec<Level>, at_ms: i64 },
    /// A connection's state: `slot` 0.. of its feed.
    Status { depth: Depth, slot: usize, status: FeedStatus },
}

/// One connection's wanted instruments.
struct Slot {
    depth: Depth,
    index: usize,
    wanted: Mutex<Vec<InstrumentId>>,
    wanted_gen: AtomicU64,
    wake: Notify,
}

struct Shared {
    slots: Vec<Arc<Slot>>,
    token_gen: AtomicU64,
    renew_gen: AtomicU64,
    closed: AtomicBool,
    started: AtomicBool,
}

impl Shared {
    fn wake_all(&self) {
        for s in &self.slots {
            s.wake.notify_one();
        }
    }
}

struct Task {
    config: DepthConfig,
    tokens: Arc<TokenStore>,
    directory: Directory,
    tx: mpsc::Sender<DepthEvent>,
}

/// The depth feeds' handle. Its tasks start on the first `set_*` (inside a
/// Tokio runtime) and stop when it is dropped.
pub struct DepthFeed {
    shared: Arc<Shared>,
    per_connection_20: usize,
    start: Mutex<Option<Task>>,
}

impl DepthFeed {
    pub fn new(config: DepthConfig, tokens: Arc<TokenStore>, directory: Directory, tx: mpsc::Sender<DepthEvent>) -> Self {
        let slot = |depth, index| Arc::new(Slot { depth, index, wanted: Mutex::new(Vec::new()), wanted_gen: AtomicU64::new(0), wake: Notify::new() });
        let mut slots: Vec<Arc<Slot>> = (0..config.connections_20.max(1)).map(|i| slot(Depth::Twenty, i)).collect();
        slots.push(slot(Depth::TwoHundred, 0));
        let shared = Arc::new(Shared { slots, token_gen: AtomicU64::new(0), renew_gen: AtomicU64::new(0), closed: AtomicBool::new(false), started: AtomicBool::new(false) });
        Self { shared, per_connection_20: config.per_connection_20.max(1), start: Mutex::new(Some(Task { config, tokens, directory, tx })) }
    }

    fn ensure_started(&self) {
        if self.shared.started.load(Ordering::SeqCst) {
            return;
        }
        let Ok(handle) = tokio::runtime::Handle::try_current() else { return };
        if let Some(task) = self.start.lock().ok().and_then(|mut s| s.take()) {
            self.shared.started.store(true, Ordering::SeqCst);
            for slot in &self.shared.slots {
                handle.spawn(run(task.config.clone(), task.tokens.clone(), task.directory.clone(), task.tx.clone(), self.shared.clone(), slot.clone()));
            }
        }
    }

    fn twenty(&self) -> impl Iterator<Item = &Arc<Slot>> {
        self.shared.slots.iter().filter(|s| s.depth == Depth::Twenty)
    }

    fn set_slot(slot: &Slot, list: Vec<InstrumentId>) {
        let mut w = slot.wanted.lock().unwrap_or_else(|e| e.into_inner());
        if *w != list {
            *w = list;
            slot.wanted_gen.fetch_add(1, Ordering::SeqCst);
            slot.wake.notify_one();
        }
    }

    /// The 20-level instruments, in order of priority (past what the
    /// connections carry the last are left out; only NSE's cash and F&O are
    /// carried). One already on a connection stays on it, so a change to the
    /// list moves nothing else.
    pub fn set_twenty(&self, ids: &[InstrumentId]) {
        let mut seen = HashSet::new();
        let slots: Vec<&Arc<Slot>> = self.twenty().collect();
        let cap = self.per_connection_20 * slots.len();
        let want: Vec<InstrumentId> = ids.iter().filter(|id| carries(id) && feed_key(id).is_some() && seen.insert((*id).clone())).take(cap).cloned().collect();
        if want.len() < ids.iter().filter(|id| carries(id)).collect::<HashSet<_>>().len() {
            tracing::debug!(cap, "Dhan depth: more instruments wanted than the 20-level connections carry; the last are left out");
        }
        let wanted: HashSet<&InstrumentId> = want.iter().collect();
        let mut lists: Vec<Vec<InstrumentId>> = slots.iter().map(|s| s.wanted.lock().map(|w| w.iter().filter(|id| wanted.contains(id)).cloned().collect()).unwrap_or_default()).collect();
        let placed: HashSet<InstrumentId> = lists.iter().flatten().cloned().collect();
        for id in want.iter().filter(|id| !placed.contains(*id)) {
            if let Some(list) = lists.iter_mut().find(|l| l.len() < self.per_connection_20) {
                list.push(id.clone());
            }
        }
        for (slot, list) in slots.iter().zip(lists) {
            Self::set_slot(slot, list);
        }
        self.ensure_started();
    }

    /// The 200-level instrument, or none.
    pub fn set_full(&self, id: Option<&InstrumentId>) {
        let list = id.filter(|id| carries(id) && feed_key(id).is_some()).cloned().into_iter().collect();
        if let Some(slot) = self.shared.slots.iter().find(|s| s.depth == Depth::TwoHundred) {
            Self::set_slot(slot, list);
        }
        self.ensure_started();
    }

    /// What each connection is asked to carry now: the 20-level ones, then the 200-level one.
    pub fn wanted(&self) -> (Vec<Vec<InstrumentId>>, Option<InstrumentId>) {
        let read = |s: &Slot| s.wanted.lock().map(|w| w.clone()).unwrap_or_default();
        let twenty = self.twenty().map(|s| read(s)).collect();
        let full = self.shared.slots.iter().find(|s| s.depth == Depth::TwoHundred).and_then(|s| read(s).into_iter().next());
        (twenty, full)
    }

    /// A new token was saved: every connection is made again with it.
    pub fn token_changed(&self) {
        self.shared.token_gen.fetch_add(1, Ordering::SeqCst);
        self.shared.wake_all();
    }

    /// The token was renewed: live connections carry on; one stopped on a refused token tries the new one.
    pub fn token_renewed(&self) {
        self.shared.renew_gen.fetch_add(1, Ordering::SeqCst);
        self.shared.wake_all();
    }
}

impl Drop for DepthFeed {
    fn drop(&mut self) {
        self.shared.closed.store(true, Ordering::SeqCst);
        self.shared.wake_all();
    }
}

enum End {
    Closed,
    Idle,
    /// The 200-level connection is wanted for another market: made again at once.
    Switch,
    TokenChanged,
    Auth,
    Down { reason: String, lived: Duration },
}

async fn status(tx: &mpsc::Sender<DepthEvent>, slot: &Slot, status: FeedStatus) {
    let _ = tx.send_timeout(DepthEvent::Status { depth: slot.depth, slot: slot.index, status }, Duration::from_secs(2)).await;
}

/// Sleeps `d`, or less when the token changes, the wanted set empties, or the feed is closed.
async fn pause(shared: &Shared, slot: &Slot, d: Duration, token_gen: u64) {
    let until = tokio::time::Instant::now() + d;
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(until) => return,
            _ = slot.wake.notified() => {
                let empty = slot.wanted.lock().map(|w| w.is_empty()).unwrap_or(true);
                if shared.closed.load(Ordering::SeqCst) || shared.token_gen.load(Ordering::SeqCst) != token_gen || empty {
                    return;
                }
            }
        }
    }
}

async fn run(config: DepthConfig, tokens: Arc<TokenStore>, directory: Directory, tx: mpsc::Sender<DepthEvent>, shared: Arc<Shared>, slot: Arc<Slot>) {
    let mut backoff = config.min_backoff;
    let mut refused: Option<(u64, u64)> = None;
    let base = match slot.depth {
        Depth::Twenty => &config.url_20,
        Depth::TwoHundred => &config.url_200,
    };
    loop {
        if shared.closed.load(Ordering::SeqCst) {
            return;
        }
        let token_gen = shared.token_gen.load(Ordering::SeqCst);
        let gens = (token_gen, shared.renew_gen.load(Ordering::SeqCst));
        if slot.wanted.lock().map(|w| w.is_empty()).unwrap_or(true) {
            slot.wake.notified().await;
            continue;
        }
        let token = tokens.current();
        if refused == Some(gens) || token.is_none() {
            if refused != Some(gens) {
                refused = Some(gens);
                status(&tx, &slot, FeedStatus::AuthExpired).await;
            }
            slot.wake.notified().await;
            continue;
        }
        let Some(token) = token else { continue };
        status(&tx, &slot, FeedStatus::Connecting).await;
        let url = format!("{}?token={}&clientId={}&authType=2", with_path(base), query_value(token.expose()), query_value(config.client_id.expose()));
        let end = match tokio::time::timeout(Duration::from_secs(20), tokio_tungstenite::connect_async(url.as_str())).await {
            Err(_) => End::Down { reason: "connect timed out".into(), lived: Duration::ZERO },
            Ok(Err(tungstenite::Error::Http(r))) if matches!(r.status().as_u16(), 401 | 403) => End::Auth,
            Ok(Err(e)) => End::Down { reason: format!("connect: {}", describe(&e)), lived: Duration::ZERO },
            Ok(Ok((ws, _))) => {
                drop(url);
                session(ws, &config, &shared, &slot, &directory, &tx, token_gen).await
            }
        };
        let which = slot.depth.name();
        match end {
            End::Closed => return,
            End::Idle => {
                tracing::info!(depth = which, slot = slot.index, "Dhan depth: nothing wanted; disconnected");
                backoff = config.min_backoff;
            }
            End::Switch | End::TokenChanged => {}
            End::Auth if shared.renew_gen.load(Ordering::SeqCst) != gens.1 || shared.token_gen.load(Ordering::SeqCst) != gens.0 => backoff = config.min_backoff,
            End::Auth => {
                tracing::warn!(depth = which, slot = slot.index, "Dhan depth: the token was refused; waiting for a new one");
                refused = Some(gens);
                status(&tx, &slot, FeedStatus::AuthExpired).await;
            }
            End::Down { reason, lived } => {
                if lived >= config.healthy {
                    backoff = config.min_backoff;
                }
                tracing::warn!(depth = which, slot = slot.index, %reason, retry_s = backoff.as_secs_f64(), "Dhan depth down");
                status(&tx, &slot, FeedStatus::Down { reason, retry_in_ms: backoff.as_millis() as i64 }).await;
                pause(&shared, &slot, backoff, token_gen).await;
                backoff = (backoff * 2).min(config.max_backoff);
            }
        }
    }
}

fn pairs(ids: &[&InstrumentId]) -> Vec<(String, String)> {
    ids.iter().filter_map(|id| split_id(id).map(|(s, n)| (s.to_string(), n.to_string()))).collect()
}

async fn session(ws: Ws, config: &DepthConfig, shared: &Shared, slot: &Slot, directory: &Directory, tx: &mpsc::Sender<DepthEvent>, token_gen: u64) -> End {
    let born = Instant::now();
    let (mut sink, mut stream) = ws.split();
    let mut subscribed: Vec<InstrumentId> = Vec::new();
    let mut wanted_gen = u64::MAX;
    let mut last_frame = Instant::now();
    let mut check = tokio::time::interval(Duration::from_millis((config.stale.as_millis() as u64 / 4).clamp(50, 5_000)));
    let mut record = config.record_dir.as_ref().and_then(|dir| {
        let _ = std::fs::create_dir_all(dir);
        let path = dir.join(format!("dhan-depth{}-{}.bin", slot.depth.name(), crate::now_ms()));
        std::fs::File::create(&path).map_err(|e| tracing::warn!(error = %e, "Dhan depth: cannot record frames")).ok()
    });
    let down = |reason: String| End::Down { reason, lived: born.elapsed() };
    loop {
        let now_gen = slot.wanted_gen.load(Ordering::SeqCst);
        if now_gen != wanted_gen {
            wanted_gen = now_gen;
            let want = slot.wanted.lock().map(|w| w.clone()).unwrap_or_default();
            if want.is_empty() {
                let _ = sink.send(Message::text(DISCONNECT_REQUEST)).await;
                let _ = sink.close().await;
                return End::Idle;
            }
            let msgs = match slot.depth {
                Depth::Twenty => {
                    let (want_set, had): (HashSet<&InstrumentId>, HashSet<&InstrumentId>) = (want.iter().collect(), subscribed.iter().collect());
                    let gone: Vec<&InstrumentId> = subscribed.iter().filter(|id| !want_set.contains(id)).collect();
                    let new: Vec<&InstrumentId> = want.iter().filter(|id| !had.contains(id)).collect();
                    let mut m = requests_20(UNSUBSCRIBE, &pairs(&gone));
                    m.extend(requests_20(SUBSCRIBE, &pairs(&new)));
                    m
                }
                Depth::TwoHundred if subscribed.is_empty() => pairs(&[&want[0]]).iter().map(|(s, n)| request_200(SUBSCRIBE, s, n)).collect(),
                Depth::TwoHundred if subscribed[..] == want[..1] => Vec::new(),
                Depth::TwoHundred => {
                    // One instrument a connection: another market is another connection.
                    let _ = sink.send(Message::text(DISCONNECT_REQUEST)).await;
                    let _ = sink.close().await;
                    return End::Switch;
                }
            };
            for m in msgs {
                if let Err(e) = sink.send(Message::text(m)).await {
                    return down(format!("subscribe: {}", describe(&e)));
                }
            }
            subscribed = match slot.depth {
                Depth::Twenty => want,
                Depth::TwoHundred => want.into_iter().take(1).collect(),
            };
            status(tx, slot, FeedStatus::Live { subscribed: subscribed.len() }).await;
        }

        tokio::select! {
            msg = stream.next() => {
                last_frame = Instant::now();
                match msg {
                    None => return down("closed by Dhan".into()),
                    Some(Err(e)) => return down(describe(&e)),
                    Some(Ok(Message::Binary(b))) => {
                        if let Some(f) = record.as_mut() {
                            let mut head = crate::now_ms().to_le_bytes().to_vec();
                            head.extend_from_slice(&(b.len() as u32).to_le_bytes());
                            if f.write_all(&head).and_then(|_| f.write_all(&b)).is_err() {
                                record = None;
                            }
                        }
                        let got = decode(slot.depth, &b);
                        if got.unread > 0 {
                            tracing::debug!(unread = got.unread, len = b.len(), depth = slot.depth.name(), "Dhan depth: part of a message not read");
                        }
                        let now = crate::now_ms();
                        let mut out = Vec::new();
                        {
                            let dir = directory.read().unwrap_or_else(|e| e.into_inner());
                            for item in got.items {
                                match item {
                                    Item::Disconnect { reason } => {
                                        tracing::warn!(reason, depth = slot.depth.name(), "Dhan depth: disconnected by the server");
                                        if matches!(reason, 807..=809) {
                                            return End::Auth;
                                        }
                                        return down(format!("Dhan disconnected: {reason}{}", if reason == 805 { " (too many connections)" } else { "" }));
                                    }
                                    Item::Unknown { code, len } => tracing::debug!(code, len, "Dhan depth: unknown packet"),
                                    Item::Side(p) => {
                                        if let Some(t) = dir.get(&(p.segment, p.security_id)) {
                                            out.push(DepthEvent::Side { market: t.market.clone(), depth: slot.depth, bid: p.bid, levels: p.levels, at_ms: now });
                                        }
                                    }
                                }
                            }
                        }
                        for ev in out {
                            if let Err(mpsc::error::TrySendError::Full(_)) = tx.try_send(ev) {
                                tracing::debug!("Dhan depth: event channel full; a book side dropped");
                            }
                        }
                    }
                    Some(Ok(Message::Close(frame))) => return down(format!("closed by Dhan{}", frame.map(|f| format!(": {} {}", u16::from(f.code), f.reason)).unwrap_or_default())),
                    Some(Ok(Message::Text(t))) => tracing::debug!(len = t.len(), "Dhan depth: text frame"),
                    Some(Ok(_)) => {}
                }
            }
            _ = slot.wake.notified() => {
                if shared.closed.load(Ordering::SeqCst) {
                    let _ = sink.send(Message::text(DISCONNECT_REQUEST)).await;
                    let _ = sink.close().await;
                    return End::Closed;
                }
                if shared.token_gen.load(Ordering::SeqCst) != token_gen {
                    let _ = sink.close().await;
                    return End::TokenChanged;
                }
            }
            _ = check.tick() => {
                if last_frame.elapsed() > config.stale {
                    return down(format!("no data for {} s", config.stale.as_secs()));
                }
            }
        }
    }
}

/// Test and fixture helpers: packets as the depth feeds send them.
pub mod encode {
    use super::*;

    /// A header; `len` the whole packet's size, `extra` the sequence (20) or rows (200).
    pub fn header(len: usize, code: u8, segment: u8, security_id: u32, extra: u32) -> Vec<u8> {
        let mut b = (len as u16).to_le_bytes().to_vec();
        b.push(code);
        b.push(segment);
        b.extend_from_slice(&security_id.to_le_bytes());
        b.extend_from_slice(&extra.to_le_bytes());
        b
    }

    fn levels(b: &mut Vec<u8>, levels: &[(f64, u32, u32)], rows: usize) {
        for i in 0..rows {
            let (p, q, o) = levels.get(i).copied().unwrap_or((0.0, 0, 0));
            b.extend_from_slice(&p.to_le_bytes());
            b.extend_from_slice(&q.to_le_bytes());
            b.extend_from_slice(&o.to_le_bytes());
        }
    }

    /// A 20-level side: 20 rows, the ones not given empty.
    pub fn side_20(bid: bool, segment: u8, security_id: u32, seq: u32, given: &[(f64, u32, u32)]) -> Vec<u8> {
        let mut b = header(PACKET_20, if bid { code::BID } else { code::ASK }, segment, security_id, seq);
        levels(&mut b, given, ROWS_20);
        b
    }

    /// A 200-level side: as many rows as given.
    pub fn side_200(bid: bool, segment: u8, security_id: u32, given: &[(f64, u32, u32)]) -> Vec<u8> {
        let mut b = header(HEADER + given.len() * LEVEL, if bid { code::BID } else { code::ASK }, segment, security_id, given.len() as u32);
        levels(&mut b, given, given.len());
        b
    }

    /// A disconnect as the docs lay it out: the reason an i16 after the header.
    pub fn disconnect_docs(reason: u16) -> Vec<u8> {
        let mut b = header(HEADER + 2, code::DISCONNECT, 0, 0, 0);
        b.extend_from_slice(&reason.to_le_bytes());
        b
    }

    /// A disconnect as the SDK reads it: the reason the u32 at 8.
    pub fn disconnect_sdk(reason: u16) -> Vec<u8> {
        header(HEADER, code::DISCONNECT, 0, 0, u32::from(reason))
    }
}

#[cfg(test)]
mod tests {
    use super::encode::*;
    use super::*;

    fn bids() -> Vec<(f64, u32, u32)> {
        vec![(1283.7, 500, 3), (1283.6, 1200, 9), (1283.5, 40, 1)]
    }

    #[test]
    fn a_20_level_side_reads_its_levels_and_leaves_out_the_empty_ones() {
        let b = side_20(true, 1, 2885, 77, &bids());
        assert_eq!(b.len(), PACKET_20);
        let d = decode(Depth::Twenty, &b);
        assert_eq!(d.unread, 0);
        let [Item::Side(p)] = &d.items[..] else { panic!("{d:?}") };
        assert!(p.bid);
        assert_eq!((p.segment, p.security_id), (1, 2885));
        assert_eq!(p.levels, vec![Level { price: 1283.7, qty: 500, orders: 3 }, Level { price: 1283.6, qty: 1200, orders: 9 }, Level { price: 1283.5, qty: 40, orders: 1 }]);
    }

    #[test]
    fn stacked_packets_read_in_turn_for_several_instruments() {
        let mut b = side_20(true, 1, 2885, 1, &bids());
        b.extend(side_20(false, 1, 2885, 1, &[(1283.8, 10, 1)]));
        b.extend(side_20(true, 2, 35_001, 2, &[(25_931.55, 75, 2)]));
        b.extend(side_20(false, 2, 35_001, 2, &[]));
        let d = decode(Depth::Twenty, &b);
        assert_eq!(d.unread, 0);
        let sides: Vec<(bool, u32, usize)> = d.items.iter().map(|i| match i {
            Item::Side(p) => (p.bid, p.security_id, p.levels.len()),
            other => panic!("{other:?}"),
        }).collect();
        assert_eq!(sides, [(true, 2885, 3), (false, 2885, 1), (true, 35_001, 1), (false, 35_001, 0)]);
    }

    #[test]
    fn a_truncated_packet_stops_reading_and_is_counted() {
        let mut b = side_20(true, 1, 2885, 1, &bids());
        let whole = b.len();
        b.extend(&side_20(false, 1, 2885, 1, &bids())[..100]);
        let d = decode(Depth::Twenty, &b);
        assert_eq!((d.items.len(), d.unread), (1, b.len() - whole));
        // Shorter than a header, or empty: nothing, no panic.
        assert_eq!(decode(Depth::Twenty, &[41, 0, 1]), Decoded { items: vec![], unread: 3 });
        assert_eq!(decode(Depth::TwoHundred, &[]), Decoded::default());
    }

    #[test]
    fn a_200_level_side_takes_its_rows_from_the_header() {
        let many: Vec<(f64, u32, u32)> = (0..200).map(|i| (1300.0 - f64::from(i) * 0.1, 10 + i, 1)).collect();
        let mut b = side_200(true, 1, 2885, &many);
        b.extend(side_200(false, 1, 2885, &[(1300.1, 5, 1), (1300.2, 6, 2)]));
        let d = decode(Depth::TwoHundred, &b);
        assert_eq!(d.unread, 0);
        let lens: Vec<usize> = d.items.iter().map(|i| if let Item::Side(p) = i { p.levels.len() } else { 0 }).collect();
        assert_eq!(lens, [200, 2]);
        // Rows past 200 or past the message: the length field, else stop.
        let mut odd = side_200(true, 1, 2885, &[(1.0, 1, 1)]);
        odd[8..12].copy_from_slice(&999u32.to_le_bytes());
        let d = decode(Depth::TwoHundred, &odd);
        assert_eq!((d.items.len(), d.unread), (1, 0), "sized by its length field");
        odd[0..2].copy_from_slice(&9999u16.to_le_bytes());
        assert_eq!(decode(Depth::TwoHundred, &odd).items.len(), 0, "neither fits");
        // No rows: an empty side.
        let d = decode(Depth::TwoHundred, &side_200(false, 1, 2885, &[]));
        assert_eq!(d.items, vec![Item::Side(SidePacket { bid: false, segment: 1, security_id: 2885, levels: vec![] })]);
    }

    #[test]
    fn a_disconnect_reads_in_both_layouts() {
        for (b, want) in [(disconnect_docs(807), 807), (disconnect_sdk(805), 805), (disconnect_docs(808), 808)] {
            let d = decode(Depth::Twenty, &b);
            assert_eq!(d.items, vec![Item::Disconnect { reason: want }], "{b:?}");
        }
        // After a book side, in one message; and a header alone with the length saying more.
        let mut b = side_20(true, 1, 2885, 1, &bids());
        b.extend(disconnect_sdk(809));
        assert_eq!(decode(Depth::Twenty, &b).items.last(), Some(&Item::Disconnect { reason: 809 }));
        let mut b = header(14, code::DISCONNECT, 0, 0, 0);
        b.extend(810u16.to_le_bytes());
        assert_eq!(decode(Depth::TwoHundred, &b).items, vec![Item::Disconnect { reason: 810 }]);
    }

    #[test]
    fn an_unknown_code_is_skipped_by_its_length() {
        let mut b = header(16, 99, 1, 2885, 0);
        b.extend([0u8; 4]);
        b.extend(side_20(false, 1, 2885, 1, &bids()));
        let d = decode(Depth::Twenty, &b);
        assert_eq!(d.items.len(), 2);
        assert_eq!(d.items[0], Item::Unknown { code: 99, len: 16 });
        // One that cannot be sized stops reading.
        let d = decode(Depth::Twenty, &header(3, 99, 1, 2885, 0));
        assert_eq!((d.items.len(), d.unread), (0, HEADER));
    }

    #[test]
    fn nonsense_never_panics() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        for len in 0..600 {
            let b: Vec<u8> = (0..len)
                .map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    seed as u8
                })
                .collect();
            for depth in [Depth::Twenty, Depth::TwoHundred] {
                let d = decode(depth, &b);
                assert!(d.unread <= b.len());
            }
        }
    }

    #[test]
    fn requests_are_dhan_s_json() {
        let items = [("NSE_EQ", "1333"), ("NSE_EQ", "2885")];
        assert_eq!(requests_20(SUBSCRIBE, &items), vec![r#"{"RequestCode":23,"InstrumentCount":2,"InstrumentList":[{"ExchangeSegment":"NSE_EQ","SecurityId":"1333"},{"ExchangeSegment":"NSE_EQ","SecurityId":"2885"}]}"#.to_string()]);
        let many: Vec<(String, String)> = (0..120).map(|i| ("NSE_EQ".to_string(), i.to_string())).collect();
        let msgs = requests_20(UNSUBSCRIBE, &many);
        assert_eq!(msgs.len(), 3, "fifty a message");
        assert!(msgs[0].starts_with(r#"{"RequestCode":25,"InstrumentCount":50,"#));
        assert_eq!(request_200(SUBSCRIBE, "NSE_EQ", "1333"), r#"{"RequestCode":23,"ExchangeSegment":"NSE_EQ","SecurityId":"1333"}"#);
    }

    #[test]
    fn only_nse_cash_and_fno_are_carried() {
        assert!(carries(&InstrumentId::new("NSE_EQ:2885")));
        assert!(carries(&InstrumentId::new("NSE_FNO:35001")));
        assert!(!carries(&InstrumentId::new("BSE_EQ:500325")));
        assert!(!carries(&InstrumentId::new("IDX_I:13")));
    }

    fn feed(per: usize, conns: usize) -> DepthFeed {
        let mut c = DepthConfig::with_urls("ws://127.0.0.1:9", "ws://127.0.0.1:9", Secret::new("1"));
        c.per_connection_20 = per;
        c.connections_20 = conns;
        let dir = std::env::temp_dir().join(format!("tradoor-depth-unit-{}-{}", std::process::id(), crate::now_ms()));
        let tokens = Arc::new(crate::config::DhanConfig::new("1100000000", "x", &dir).unwrap().tokens());
        let (tx, _rx) = mpsc::channel(4);
        DepthFeed::new(c, tokens, Directory::default(), tx)
    }

    fn ids(list: &[&str]) -> Vec<InstrumentId> {
        list.iter().map(|s| InstrumentId::new(*s)).collect()
    }

    #[test]
    fn the_20_level_list_fills_connections_and_keeps_each_on_its_own() {
        // Outside a runtime: nothing connects, the lists are kept.
        let f = feed(2, 2);
        f.set_twenty(&ids(&["NSE_EQ:1", "NSE_EQ:2", "BSE_EQ:9", "NSE_EQ:3", "NSE_EQ:1", "NSE_EQ:4", "NSE_EQ:5"]));
        assert_eq!(f.wanted().0, vec![ids(&["NSE_EQ:1", "NSE_EQ:2"]), ids(&["NSE_EQ:3", "NSE_EQ:4"])], "BSE left out, one twice once, past four the last");
        f.set_twenty(&ids(&["NSE_EQ:4", "NSE_EQ:6", "NSE_EQ:2"]));
        assert_eq!(f.wanted().0, vec![ids(&["NSE_EQ:2", "NSE_EQ:6"]), ids(&["NSE_EQ:4"])], "2 and 4 stay where they were; 6 takes the room");
        f.set_full(Some(&InstrumentId::new("NSE_EQ:2885")));
        assert_eq!(f.wanted().1, Some(InstrumentId::new("NSE_EQ:2885")));
        f.set_full(Some(&InstrumentId::new("IDX_I:13")));
        assert_eq!(f.wanted().1, None, "an index has no full depth");
    }
}
