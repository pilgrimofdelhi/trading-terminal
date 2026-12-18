//! Dhan's live market feed: one WebSocket, the wanted instruments subscribed in
//! Quote mode, binary packets turned into `Tick`s. docs/brokers/dhan-api.md §5.
//!
//! - Connects to `{feed}?version=2&token=…&clientId=…&authType=2`. The URL
//!   holds the token, so it is never logged; errors are described without it.
//! - Subscribes in messages of 100, the difference whenever the wanted set
//!   changes, and everything again after a reconnect. One connection carries
//!   5,000 instruments; more are not subscribed (Dhan allows five connections,
//!   but the server's live cap is far under one).
//! - A renewed token (`token_renewed`) leaves a live connection alone: the
//!   new one is used at the next connection. Should Dhan end the connection
//!   for the old token (807-809) after a renewal, the feed connects again with
//!   the new one at once, without reporting `AuthExpired`.
//! - Reconnects with exponential backoff (1 s to 60 s, reset once a connection
//!   has lived a minute). Dhan pings every 10 s; a connection silent for 40 s
//!   is dropped and made again.
//! - A refused token (disconnect 807/808/809, or HTTP 401/403 at the
//!   handshake) emits `AuthExpired` and stops trying until a new token is set:
//!   Dhan blocks an address after ten bad attempts.
//! - `TRADOOR_DHAN_RECORD=dir` writes every binary frame to
//!   `dir/dhan-feed-{ms}.bin` ([`read_recording`] reads them back), for fixtures.
//!
//! Unverified against the live feed (the token rides in the URL, so it could
//! not be tried through the proxy): the last trade time's base. The SDK reads
//! it as seconds of IST wall-clock, not true UTC. It is learnt from fresh
//! evidence only, again each IST day and after each reconnect (see
//! [`LttBase`], [`Ticks::ltt_ms_of`]).

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use tokio::sync::{Notify, mpsc};
use tokio_tungstenite::tungstenite::{self, Message};
use tradoor_core::time::MINUTE;

use super::instruments::split_id;
use super::packets::{self, Body, Mode, Packet, segment_code, segment_name};
use super::rest::{IST_MS, in_session};
use crate::config::TokenStore;
use crate::types::{FeedEvent, FeedStatus, InstrumentId, Secret, Tick};

/// Instruments one connection carries.
pub const MAX_PER_CONNECTION: usize = 5000;
/// The environment variable naming a directory to record raw frames in.
pub const ENV_RECORD: &str = "TRADOOR_DHAN_RECORD";

/// How the feed connects and paces itself.
#[derive(Clone, Debug)]
pub struct FeedConfig {
    /// `wss://api-feed.dhan.co`, without the query.
    pub url: String,
    pub client_id: Secret,
    pub mode: Mode,
    pub max_instruments: usize,
    pub min_backoff: Duration,
    pub max_backoff: Duration,
    /// A connection this long without a frame (pings included) is made again.
    pub stale: Duration,
    /// A connection this long lived resets the backoff.
    pub healthy: Duration,
    pub record_dir: Option<PathBuf>,
}

impl FeedConfig {
    pub fn new(url: impl Into<String>, client_id: Secret) -> Self {
        Self {
            url: url.into(),
            client_id,
            mode: Mode::Quote,
            max_instruments: MAX_PER_CONNECTION,
            min_backoff: Duration::from_secs(1),
            max_backoff: Duration::from_secs(60),
            stale: Duration::from_secs(40),
            healthy: Duration::from_secs(60),
            record_dir: std::env::var_os(ENV_RECORD).filter(|v| !v.is_empty()).map(PathBuf::from),
        }
    }
}

/// What a packet's instrument is to the terminal.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub market: Arc<str>,
    /// Tick size in rupees: f32 prices are rounded to it.
    pub tick: f64,
}

/// Instruments by (feed segment number, security id).
pub type Directory = Arc<RwLock<HashMap<(u8, u32), Target>>>;

/// An `InstrumentId`'s feed key.
pub fn feed_key(id: &InstrumentId) -> Option<(u8, u32)> {
    let (seg, sec) = split_id(id)?;
    Some((segment_code(seg)?, sec.parse().ok()?))
}

/// What the last trade time counts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LttBase {
    /// Not yet decided this day and connection.
    Unknown,
    /// Seconds since 1970-01-01 00:00 IST: 19,800 s ahead of true epoch.
    Ist,
    Utc,
}

/// A price as f32 on the wire, to its tick.
pub fn round_to(v: f32, tick: f64) -> f64 {
    let v = v as f64;
    if tick.is_nan() || tick <= 0.0 {
        return v;
    }
    ((v / tick).round() * tick * 1e6).round() / 1e6
}

/// A trade time agrees with the clock under a reading when it lands this
/// close to now: it was made in the last few minutes.
pub const LTT_AGREE: i64 = 3 * MINUTE;
/// Instruments (an index counting twice) whose fresh trade times must agree
/// before the base is decided.
pub const LTT_VOTES: u32 = 5;

/// Packets to ticks: the previous close and the day's volume carried between
/// packets, a rising sequence per market, the trade time's base.
pub struct Ticks {
    /// The base decided this IST day and connection; `Unknown` until then.
    pub ltt_base: LttBase,
    /// What a trade time that is not fresh is read as while `ltt_base` is
    /// unknown: the base decided last, IST (the SDK's reading) before any.
    pub assumed: LttBase,
    /// The IST day `ltt_base` was decided on.
    day: i64,
    /// Fresh evidence so far: each instrument's last vote (`true` for IST) and its weight.
    votes: HashMap<(u8, u32), (bool, u32)>,
    seq: HashMap<Arc<str>, u64>,
    prev_close: HashMap<(u8, u32), f64>,
    volume: HashMap<(u8, u32), u64>,
    /// The IST day `prev_close` and `volume` are of: a new day forgets them.
    carried_day: i64,
}

impl Default for Ticks {
    fn default() -> Self {
        Self { ltt_base: LttBase::Unknown, assumed: LttBase::Ist, day: i64::MIN, votes: HashMap::new(), seq: HashMap::new(), prev_close: HashMap::new(), volume: HashMap::new(), carried_day: i64::MIN }
    }
}

impl Ticks {
    /// Forget the decided base and learn it again from fresh ticks: at each
    /// reconnect (the server may have changed) and each new IST day.
    pub fn relearn(&mut self) {
        if self.ltt_base != LttBase::Unknown {
            self.assumed = self.ltt_base;
        }
        self.ltt_base = LttBase::Unknown;
        self.votes.clear();
    }

    /// A trade time in epoch ms UTC (`ltt_ms_of` for an instrument unknown).
    pub fn ltt_ms(&mut self, ltt: u32, now_ms: i64) -> i64 {
        self.ltt_ms_of((u8::MAX, 0), ltt, now_ms)
    }

    /// A trade time in epoch ms UTC, from instrument `key`'s packet.
    ///
    /// The base is decided from fresh evidence only. In session, a trade time
    /// that lands within `LTT_AGREE` of now under one reading is a vote for
    /// it; one further from now under both readings is stale (an illiquid
    /// stock's last trade, minutes or hours old) and ignored. Once
    /// `LTT_VOTES` instruments (an index, which trades every second, counting
    /// twice) vote one way and four times as many as the other, that is the
    /// base for the rest of the IST day and the connection. Until then a fresh trade time is read the way
    /// it lands near now, and any other as `assumed`.
    pub fn ltt_ms_of(&mut self, key: (u8, u32), ltt: u32, now_ms: i64) -> i64 {
        let t = i64::from(ltt) * 1000;
        let day = (now_ms + IST_MS).div_euclid(tradoor_core::time::DAY);
        if day != self.day {
            self.day = day;
            self.relearn();
        }
        let (as_utc, as_ist) = (t, t - IST_MS);
        let near = |at: i64, within: i64| (at - now_ms).abs() <= within;
        let fresh = if near(as_ist, LTT_AGREE) {
            Some(LttBase::Ist)
        } else if near(as_utc, LTT_AGREE) {
            Some(LttBase::Utc)
        } else {
            None
        };
        if let (LttBase::Unknown, true, Some(base)) = (self.ltt_base, ltt > 0 && in_session(now_ms), fresh) {
            let weight = if key.0 == 0 { 2 } else { 1 };
            self.votes.insert(key, (base == LttBase::Ist, weight));
            let (ist, utc) = self.votes.values().fold((0, 0), |(i, u), (is_ist, w)| if *is_ist { (i + w, u) } else { (i, u + w) });
            let decided = if ist >= LTT_VOTES && ist >= 4 * utc {
                LttBase::Ist
            } else if utc >= LTT_VOTES && utc >= 4 * ist {
                LttBase::Utc
            } else {
                LttBase::Unknown
            };
            if decided != LttBase::Unknown {
                self.ltt_base = decided;
                self.assumed = decided;
                self.votes.clear();
                tracing::info!(base = ?decided, ist, utc, "Dhan feed: last trade times read");
            }
        }
        let base = match self.ltt_base {
            LttBase::Unknown => fresh.unwrap_or(self.assumed),
            known => known,
        };
        match base {
            LttBase::Utc => as_utc,
            LttBase::Ist | LttBase::Unknown => as_ist,
        }
    }

    /// The tick a packet makes, if it makes one.
    pub fn on_packet(&mut self, p: &Packet, target: &Target, now_ms: i64) -> Option<Tick> {
        let key = (p.header.segment, p.header.security_id);
        // Yesterday's close and volume are not today's: a quote before today's
        // previous-close packet carries none rather than the day before's.
        let today = (now_ms + IST_MS).div_euclid(tradoor_core::time::DAY);
        if today != self.carried_day {
            self.carried_day = today;
            self.prev_close.clear();
            self.volume.clear();
        }
        let book_qty = match &p.body {
            Body::Quote(q) => Some([q.total_buy_qty, q.total_sell_qty]),
            Body::Full(f) => Some([f.quote.total_buy_qty, f.quote.total_sell_qty]),
            _ => None,
        }
        .filter(|[b, s]| *b > 0 || *s > 0)
        .map(|q| q.map(u64::from));
        let (ltp, ltq, ltt, volume, day_ohl, atp) = match &p.body {
            Body::PrevClose { close, .. } => {
                if *close > 0.0 {
                    self.prev_close.insert(key, round_to(*close, target.tick));
                }
                return None;
            }
            Body::Ticker { ltp, ltt } => (*ltp, 0, *ltt, None, None, None),
            Body::Quote(q) => (q.ltp, q.ltq, q.ltt, Some(q.volume), Some([q.open, q.high, q.low]), Some(q.atp)),
            Body::Full(f) => {
                let q = &f.quote;
                (q.ltp, q.ltq, q.ltt, Some(q.volume), Some([q.open, q.high, q.low]), Some(q.atp))
            }
            _ => return None,
        };
        if !ltp.is_finite() || ltp <= 0.0 {
            return None;
        }
        if let Some(v) = volume {
            self.volume.insert(key, u64::from(v));
        }
        let ltt_ms = if ltt > 0 { self.ltt_ms_of(key, ltt, now_ms) } else { now_ms };
        let seq = self.seq.entry(target.market.clone()).or_default();
        *seq += 1;
        Some(Tick {
            market: target.market.clone(),
            ltp: round_to(ltp, target.tick),
            ltq: u32::from(ltq),
            ltt_ms,
            cum_volume: self.volume.get(&key).copied().unwrap_or(0),
            day_ohl: day_ohl.filter(|[o, h, l]| *o > 0.0 && *h > 0.0 && *l > 0.0).map(|ohl| ohl.map(|v| round_to(v, target.tick))),
            prev_close: self.prev_close.get(&key).copied(),
            atp: atp.filter(|a| *a > 0.0).map(|a| round_to(a, target.tick)),
            seq: *seq,
            book_qty,
        })
    }
}

/// Frames recorded by `TRADOOR_DHAN_RECORD`: (receive time ms, frame).
pub fn read_recording(mut b: &[u8]) -> Vec<(i64, Vec<u8>)> {
    let mut out = Vec::new();
    while b.len() >= 12 {
        let at = i64::from_le_bytes(b[..8].try_into().unwrap_or_default());
        let len = u32::from_le_bytes(b[8..12].try_into().unwrap_or_default()) as usize;
        if b.len() < 12 + len {
            break;
        }
        out.push((at, b[12..12 + len].to_vec()));
        b = &b[12 + len..];
    }
    out
}

struct Shared {
    wanted: Mutex<Vec<InstrumentId>>,
    wanted_gen: AtomicU64,
    token_gen: AtomicU64,
    /// Bumped by a renewed token: no reconnect, but a refusal of an older token is not final.
    renew_gen: AtomicU64,
    wake: Notify,
    closed: AtomicBool,
    started: AtomicBool,
}

impl Shared {
    fn bump(&self, counter: &AtomicU64) {
        counter.fetch_add(1, Ordering::SeqCst);
        self.wake.notify_one();
    }
}

/// The feed's handle. Its task starts on the first `set_wanted` (inside a
/// Tokio runtime) and stops when the handle is dropped.
pub struct Feed {
    shared: Arc<Shared>,
    start: Mutex<Option<Task>>,
}

struct Task {
    config: FeedConfig,
    tokens: Arc<TokenStore>,
    directory: Directory,
    tx: mpsc::Sender<FeedEvent>,
}

impl Feed {
    pub fn new(config: FeedConfig, tokens: Arc<TokenStore>, directory: Directory, tx: mpsc::Sender<FeedEvent>) -> Self {
        let shared = Arc::new(Shared {
            wanted: Mutex::new(Vec::new()),
            wanted_gen: AtomicU64::new(0),
            token_gen: AtomicU64::new(0),
            renew_gen: AtomicU64::new(0),
            wake: Notify::new(),
            closed: AtomicBool::new(false),
            started: AtomicBool::new(false),
        });
        Self { shared, start: Mutex::new(Some(Task { config, tokens, directory, tx })) }
    }

    fn ensure_started(&self) {
        if self.shared.started.load(Ordering::SeqCst) {
            return;
        }
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            tracing::warn!("Dhan feed: not inside a Tokio runtime yet; starts on the next change");
            return;
        };
        if let Some(task) = self.start.lock().ok().and_then(|mut s| s.take()) {
            self.shared.started.store(true, Ordering::SeqCst);
            handle.spawn(run(task, self.shared.clone()));
        }
    }

    /// Streams `ids` from now on, in order of priority (past the connection's
    /// limit the last are left out), replacing the last set.
    pub fn set_wanted(&self, ids: &[InstrumentId]) {
        let mut seen = HashSet::new();
        let list: Vec<InstrumentId> = ids.iter().filter(|id| seen.insert((*id).clone())).cloned().collect();
        if let Ok(mut w) = self.shared.wanted.lock() {
            *w = list;
        }
        self.shared.bump(&self.shared.wanted_gen);
        self.ensure_started();
    }

    /// A new token was saved: reconnect with it, also after `AuthExpired`.
    pub fn token_changed(&self) {
        self.shared.bump(&self.shared.token_gen);
        self.ensure_started();
    }

    /// The token was renewed: a live connection carries on with the token it
    /// was made with (the next connection uses the new one); a feed stopped
    /// on a refused token tries the new one now.
    pub fn token_renewed(&self) {
        self.shared.bump(&self.shared.renew_gen);
        self.ensure_started();
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.shared.closed.store(true, Ordering::SeqCst);
        self.shared.wake.notify_one();
    }
}

/// How a connection ended.
enum End {
    Closed,
    /// Nothing is wanted any more (outside market hours): the connection is
    /// let go, and none is made until something is wanted again.
    Idle,
    TokenChanged,
    Auth,
    Down { reason: String, lived: Duration },
}

async fn status(tx: &mpsc::Sender<FeedEvent>, s: FeedStatus) {
    let _ = tx.send_timeout(FeedEvent::Status(s), Duration::from_secs(2)).await;
}

/// An error, without the URL it was about.
pub(crate) fn describe(e: &tungstenite::Error) -> String {
    use tungstenite::Error as E;
    match e {
        E::Http(r) => format!("HTTP {}", r.status().as_u16()),
        E::Io(e) => format!("io: {}", e.kind()),
        E::ConnectionClosed | E::AlreadyClosed => "connection closed".into(),
        E::Tls(_) => "TLS error".into(),
        E::Url(_) => "bad feed URL".into(),
        E::Protocol(p) => format!("protocol: {p}"),
        E::Capacity(c) => format!("capacity: {c}"),
        _ => "websocket error".into(),
    }
}

/// The feed URL with a path: `wss://api-feed.dhan.co` asks for `/` (as the
/// SDK's client does), never an empty path.
pub(crate) fn with_path(url: &str) -> String {
    let base = url.trim_end_matches('/');
    match base.split_once("://") {
        Some((_, rest)) if rest.contains('/') => base.to_string(),
        _ => format!("{base}/"),
    }
}

/// `s` percent-encoded for a URL's query: anything but letters, digits and
/// `-._~`, so a token cannot add or change a parameter.
pub(crate) fn query_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Sleeps `d`, or less when the token changes or the feed is closed.
async fn pause(shared: &Shared, d: Duration, token_gen: u64) {
    let until = tokio::time::Instant::now() + d;
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(until) => return,
            _ = shared.wake.notified() => {
                if shared.closed.load(Ordering::SeqCst) || shared.token_gen.load(Ordering::SeqCst) != token_gen {
                    return;
                }
            }
        }
    }
}

async fn run(task: Task, shared: Arc<Shared>) {
    let Task { config, tokens, directory, tx } = task;
    let mut backoff = config.min_backoff;
    // The token generations (set, renewed) a refusal was for: nothing until either changes.
    let mut refused: Option<(u64, u64)> = None;
    let mut ticks = Ticks::default();
    loop {
        if shared.closed.load(Ordering::SeqCst) {
            return;
        }
        let token_gen = shared.token_gen.load(Ordering::SeqCst);
        let gens = (token_gen, shared.renew_gen.load(Ordering::SeqCst));
        let token = tokens.current();
        if refused == Some(gens) || token.is_none() {
            if refused != Some(gens) {
                refused = Some(gens);
                status(&tx, FeedStatus::AuthExpired).await;
            }
            shared.wake.notified().await;
            continue;
        }
        let Some(token) = token else { continue };
        if shared.wanted.lock().map(|w| !w.iter().any(|id| feed_key(id).is_some())).unwrap_or(true) {
            shared.wake.notified().await;
            continue;
        }
        status(&tx, FeedStatus::Connecting).await;
        let url = format!("{}?version=2&token={}&clientId={}&authType=2", with_path(&config.url), query_value(token.expose()), query_value(config.client_id.expose()));
        let end = match tokio::time::timeout(Duration::from_secs(20), tokio_tungstenite::connect_async(url.as_str())).await {
            Err(_) => End::Down { reason: "connect timed out".into(), lived: Duration::ZERO },
            Ok(Err(tungstenite::Error::Http(r))) if matches!(r.status().as_u16(), 401 | 403) => End::Auth,
            Ok(Err(e)) => End::Down { reason: format!("connect: {}", describe(&e)), lived: Duration::ZERO },
            Ok(Ok((ws, _))) => {
                drop(url);
                ticks.relearn();
                session(ws, &config, &shared, &directory, &tx, &mut ticks, token_gen).await
            }
        };
        match end {
            End::Closed => return,
            End::Idle => {
                tracing::info!("Dhan feed: nothing wanted; disconnected until something is");
                backoff = config.min_backoff;
            }
            End::TokenChanged => backoff = config.min_backoff,
            End::Auth if shared.renew_gen.load(Ordering::SeqCst) != gens.1 || shared.token_gen.load(Ordering::SeqCst) != gens.0 => {
                // The token was replaced while this connection used the old one: try the new one.
                tracing::info!("Dhan feed: the old token was refused; connecting with the new one");
                backoff = config.min_backoff;
            }
            End::Auth => {
                tracing::warn!("Dhan feed: the token was refused; waiting for a new one");
                refused = Some(gens);
                status(&tx, FeedStatus::AuthExpired).await;
            }
            End::Down { reason, lived } => {
                if lived >= config.healthy {
                    backoff = config.min_backoff;
                }
                tracing::warn!(%reason, retry_s = backoff.as_secs_f64(), "Dhan feed down");
                status(&tx, FeedStatus::Down { reason, retry_in_ms: backoff.as_millis() as i64 }).await;
                pause(&shared, backoff, token_gen).await;
                backoff = (backoff * 2).min(config.max_backoff);
            }
        }
    }
}

/// The wanted set, capped, as feed items in order.
fn wanted_now(shared: &Shared, max: usize) -> Vec<InstrumentId> {
    let w = shared.wanted.lock().map(|w| w.clone()).unwrap_or_default();
    let usable: Vec<InstrumentId> = w.into_iter().filter(|id| feed_key(id).is_some()).collect();
    if usable.len() > max {
        tracing::warn!(wanted = usable.len(), max, "Dhan feed: more instruments wanted than one connection carries; the last are left out");
    }
    usable.into_iter().take(max).collect()
}

fn items(ids: &[&InstrumentId]) -> Vec<(String, String)> {
    ids.iter().filter_map(|id| split_id(id).map(|(s, n)| (s.to_string(), n.to_string()))).collect()
}

pub(crate) type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

#[allow(clippy::too_many_arguments)]
async fn session(ws: Ws, config: &FeedConfig, shared: &Shared, directory: &Directory, tx: &mpsc::Sender<FeedEvent>, ticks: &mut Ticks, token_gen: u64) -> End {
    let born = Instant::now();
    let (mut sink, mut stream) = ws.split();
    let mut subscribed: Vec<InstrumentId> = Vec::new();
    let mut wanted_gen = u64::MAX;
    let mut last_frame = Instant::now();
    let mut check = tokio::time::interval(Duration::from_millis((config.stale.as_millis() as u64 / 4).clamp(50, 5_000)));
    let mut record = config.record_dir.as_ref().and_then(|dir| {
        let _ = std::fs::create_dir_all(dir);
        let path = dir.join(format!("dhan-feed-{}.bin", crate::now_ms()));
        std::fs::File::create(&path).map_err(|e| tracing::warn!(error = %e, "Dhan feed: cannot record frames")).ok()
    });
    let down = |reason: String| End::Down { reason, lived: born.elapsed() };

    loop {
        // Subscribe the difference whenever the wanted set changed (and at first).
        let now_gen = shared.wanted_gen.load(Ordering::SeqCst);
        if now_gen != wanted_gen {
            wanted_gen = now_gen;
            let want = wanted_now(shared, config.max_instruments);
            let want_set: HashSet<&InstrumentId> = want.iter().collect();
            let had: HashSet<&InstrumentId> = subscribed.iter().collect();
            let gone: Vec<&InstrumentId> = subscribed.iter().filter(|id| !want_set.contains(id)).collect();
            let new: Vec<&InstrumentId> = want.iter().filter(|id| !had.contains(id)).collect();
            let mut msgs = packets::requests(config.mode.unsubscribe_code(), &items(&gone));
            msgs.extend(packets::requests(config.mode.subscribe_code(), &items(&new)));
            for m in msgs {
                if let Err(e) = sink.send(Message::text(m)).await {
                    return down(format!("subscribe: {}", describe(&e)));
                }
            }
            subscribed = want;
            if subscribed.is_empty() {
                let _ = sink.send(Message::text(packets::DISCONNECT_REQUEST)).await;
                let _ = sink.close().await;
                return End::Idle;
            }
            status(tx, FeedStatus::Live { subscribed: subscribed.len() }).await;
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
                        let frame = packets::decode_frame(&b);
                        if frame.unread > 0 {
                            tracing::debug!(unread = frame.unread, len = b.len(), "Dhan feed: part of a frame not read");
                        }
                        let now = crate::now_ms();
                        let mut out = Vec::new();
                        {
                            let dir = directory.read().unwrap_or_else(|e| e.into_inner());
                            for p in &frame.packets {
                                match &p.body {
                                    Body::Disconnect { reason } => {
                                        let reason = *reason;
                                        tracing::warn!(reason, "Dhan feed: disconnected by the server");
                                        if matches!(reason, 807..=809) {
                                            return End::Auth;
                                        }
                                        return down(format!("Dhan disconnected: {reason}{}", if reason == 805 { " (too many connections)" } else { "" }));
                                    }
                                    Body::MarketStatus { raw } => tracing::info!(?raw, segment = ?segment_name(p.header.segment), "Dhan feed: market status"),
                                    Body::Unknown { raw } => tracing::debug!(code = p.header.code, len = raw.len(), "Dhan feed: unknown packet"),
                                    _ => {
                                        if let Some(target) = dir.get(&(p.header.segment, p.header.security_id)) {
                                            out.extend(ticks.on_packet(p, target, now));
                                        }
                                    }
                                }
                            }
                        }
                        for t in out {
                            if let Err(mpsc::error::TrySendError::Full(_)) = tx.try_send(FeedEvent::Tick(t)) {
                                tracing::debug!("Dhan feed: event channel full; a tick dropped");
                            }
                        }
                    }
                    Some(Ok(Message::Close(frame))) => return down(format!("closed by Dhan{}", frame.map(|f| format!(": {} {}", u16::from(f.code), f.reason)).unwrap_or_default())),
                    Some(Ok(Message::Text(t))) => tracing::debug!(len = t.len(), "Dhan feed: text frame"),
                    Some(Ok(_)) => {}
                }
            }
            _ = shared.wake.notified() => {
                if shared.closed.load(Ordering::SeqCst) {
                    let _ = sink.send(Message::text(packets::DISCONNECT_REQUEST)).await;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dhan::packets::{Header, Quote};
    use tradoor_core::time::{DAY, days_from_civil};

    fn target() -> Target {
        Target { market: "index:RELIANCE_NS".into(), tick: 0.1 }
    }

    fn quote_packet(ltp: f32, ltt: u32, volume: u32) -> Packet {
        Packet {
            header: Header { code: 4, len: 50, segment: 1, security_id: 2885 },
            body: Body::Quote(Quote { ltp, ltq: 5, ltt, atp: 1284.12, volume, open: 1285.5, high: 1294.1, low: 1276.8, ..Default::default() }),
        }
    }

    #[test]
    fn a_new_day_forgets_the_previous_close_and_volume() {
        let d = crate::IstDate::from_ymd(2026, 12, 14).unwrap();
        let mut t = Ticks { ltt_base: LttBase::Utc, ..Default::default() };
        let prev = Packet { header: Header { code: 6, len: 16, segment: 1, security_id: 2885 }, body: Body::PrevClose { close: 1280.0, oi: 0 } };
        t.on_packet(&prev, &target(), d.at_minute(9 * 60));
        t.on_packet(&quote_packet(1283.7, 1, 9_000_000), &target(), d.at_minute(10 * 60)).unwrap();
        // The next morning, a ticker before any quote or previous close.
        let ticker = Packet { header: Header { code: 2, len: 16, segment: 1, security_id: 2885 }, body: Body::Ticker { ltp: 1290.0, ltt: 0 } };
        let tick = t.on_packet(&ticker, &target(), d.add_days(1).at_minute(9 * 60 + 1)).unwrap();
        assert_eq!((tick.prev_close, tick.cum_volume), (None, 0), "the 14th's figures are not the 15th's");
    }

    #[test]
    fn prices_round_to_the_tick() {
        assert_eq!(round_to(1283.7, 0.1), 1283.7);
        assert_eq!(round_to(25931.55, 0.05), 25931.55);
        assert_eq!(round_to(14.97, 0.0025), 14.97);
        assert_eq!(round_to(3.5, 0.0), 3.5);
    }

    #[test]
    fn quotes_make_ticks_with_the_previous_close() {
        let mut t = Ticks { ltt_base: LttBase::Utc, ..Default::default() };
        let prev = Packet { header: Header { code: 6, len: 16, segment: 1, security_id: 2885 }, body: Body::PrevClose { close: 1280.0, oi: 0 } };
        assert_eq!(t.on_packet(&prev, &target(), 0), None);
        let tick = t.on_packet(&quote_packet(1283.7, 1_797_241_799, 9_000_000), &target(), 0).unwrap();
        assert_eq!(&*tick.market, "index:RELIANCE_NS");
        assert_eq!((tick.ltp, tick.ltq, tick.ltt_ms, tick.cum_volume, tick.seq), (1283.7, 5, 1_797_241_799_000, 9_000_000, 1));
        assert_eq!(tick.day_ohl, Some([1285.5, 1294.1, 1276.8]));
        assert_eq!((tick.prev_close, tick.atp), (Some(1280.0), Some(1284.1)));
        assert_eq!(tick.book_qty, None, "no totals in the quote: none told");
        // NSE's totals resting to buy and to sell, bought first (the packet has sold first).
        let mut q = quote_packet(1283.7, 1_797_241_799, 9_000_000);
        if let Body::Quote(b) = &mut q.body {
            (b.total_buy_qty, b.total_sell_qty) = (4_221, 6_352);
        }
        assert_eq!(Ticks::default().on_packet(&q, &target(), 0).unwrap().book_qty, Some([4_221, 6_352]));
        // A ticker packet carries the volume last known.
        let ticker = Packet { header: Header { code: 2, len: 16, segment: 1, security_id: 2885 }, body: Body::Ticker { ltp: 1284.0, ltt: 1_797_241_800 } };
        let tick = t.on_packet(&ticker, &target(), 0).unwrap();
        assert_eq!((tick.cum_volume, tick.seq, tick.day_ohl), (9_000_000, 2, None));
        // No price, no tick.
        assert_eq!(t.on_packet(&quote_packet(0.0, 1, 1), &target(), 0), None);
    }

    /// The trade time a stock sends at `at` under `base`.
    fn sent(at: i64, base: LttBase) -> u32 {
        ((if base == LttBase::Ist { at + IST_MS } else { at }) / 1000) as u32
    }

    #[test]
    fn the_trade_time_base_is_learnt_in_session() {
        // 2026-12-14 10:00 IST = 04:30 UTC.
        let now = days_from_civil(2026, 12, 14) * DAY + 270 * MINUTE;
        for base in [LttBase::Ist, LttBase::Utc] {
            let mut t = Ticks::default();
            for id in 0..LTT_VOTES {
                assert_eq!(t.ltt_base, LttBase::Unknown, "{base:?}: one instrument's ticks are not enough, {id} so far");
                // Fresh ticks are read right before the base is decided, too.
                assert_eq!(t.ltt_ms_of((1, id), sent(now - 2000, base), now), now - 2000);
                assert_eq!(t.ltt_ms_of((1, id), sent(now - 1000, base), now), now - 1000, "the same instrument again is one vote");
            }
            assert_eq!(t.ltt_base, base);
        }
        // An index counts twice.
        let mut t = Ticks::default();
        for id in 0..3 {
            t.ltt_ms_of((0, id), sent(now, LttBase::Utc), now);
        }
        assert_eq!(t.ltt_base, LttBase::Utc);

        // Out of session nothing is learnt; IST is assumed.
        let evening = days_from_civil(2026, 12, 14) * DAY + 14 * 60 * MINUTE;
        let mut t = Ticks::default();
        assert_eq!(t.ltt_ms(1_000, evening), 1_000_000 - IST_MS);
        assert_eq!(t.ltt_base, LttBase::Unknown);
    }

    /// The auditor's: an illiquid stock's first in-session tick at 14:50 IST
    /// carries its 09:20 trade. It once fixed the base as UTC for good, so
    /// every fresh tick after landed 5.5 h ahead and was dropped.
    #[test]
    fn a_stale_first_tick_teaches_nothing() {
        let d = crate::IstDate::from_ymd(2026, 12, 14).unwrap();
        let now = d.at_minute(14 * 60 + 50);
        let stale = d.at_minute(9 * 60 + 20);
        let mut t = Ticks::default();
        // IST-based feed: the stale tick's raw time reads as 14:50 IST under UTC.
        t.on_packet(&quote_packet(100.0, sent(stale, LttBase::Ist), 10), &target(), now).unwrap();
        assert_eq!(t.ltt_base, LttBase::Unknown, "one tick decides nothing, though one reading of it lands on now");
        // Other illiquid stocks' stale ticks, hours old under both readings: no evidence either way.
        for (id, minute) in [(1000u32, 9 * 60 + 31), (1001, 10 * 60 + 2), (1002, 11 * 60 + 45), (1003, 12 * 60 + 10), (1004, 13 * 60), (1005, 14 * 60 + 5)] {
            let at = d.at_minute(minute);
            assert_eq!(t.ltt_ms_of((1, id), sent(at, LttBase::Ist), now), at, "read as the assumed IST: its real time");
        }
        assert_eq!(t.ltt_base, LttBase::Unknown);
        // Fresh ticks of liquid stocks decide.
        for id in 0..LTT_VOTES {
            let fresh = t.ltt_ms_of((1, id), sent(now - 5_000, LttBase::Ist), now);
            assert_eq!(fresh, now - 5_000);
        }
        assert_eq!(t.ltt_base, LttBase::Ist);
        // The fresh tick the auditor sent then lands on now, not 5.5 h ahead.
        let fresh = t.on_packet(&quote_packet(100.0, sent(now, LttBase::Ist), 20), &target(), now).unwrap();
        assert_eq!(fresh.ltt_ms, now);
    }

    #[test]
    fn the_base_is_learnt_again_each_day_and_connection() {
        let d = crate::IstDate::from_ymd(2026, 12, 14).unwrap();
        let now = d.at_minute(10 * 60);
        let mut t = Ticks::default();
        for id in 0..LTT_VOTES {
            t.ltt_ms_of((1, id), sent(now, LttBase::Utc), now);
        }
        assert_eq!(t.ltt_base, LttBase::Utc);
        // A reconnect: undecided again, the last base assumed meanwhile.
        t.relearn();
        assert_eq!((t.ltt_base, t.assumed), (LttBase::Unknown, LttBase::Utc));
        let old = d.at_minute(9 * 60 + 20);
        assert_eq!(t.ltt_ms_of((1, 99), sent(old, LttBase::Utc), now), old, "stale: read as assumed");
        // The next IST day, the server now sends IST.
        let next = crate::IstDate::from_ymd(2026, 12, 15).unwrap().at_minute(10 * 60);
        for base in [LttBase::Utc, LttBase::Ist] {
            let mut t = Ticks::default();
            for id in 0..LTT_VOTES {
                t.ltt_ms_of((1, id), sent(now, LttBase::Utc), now);
            }
            for id in 0..LTT_VOTES {
                assert_eq!(t.ltt_ms_of((1, id), sent(next, base), next), next);
            }
            assert_eq!(t.ltt_base, base, "decided afresh on the 15th");
        }
    }

    #[test]
    fn recordings_read_back() {
        let mut b = Vec::new();
        for (at, frame) in [(5i64, vec![1u8, 2, 3]), (6, vec![])] {
            b.extend_from_slice(&at.to_le_bytes());
            b.extend_from_slice(&(frame.len() as u32).to_le_bytes());
            b.extend_from_slice(&frame);
        }
        b.extend_from_slice(&[0; 5]);
        assert_eq!(read_recording(&b), vec![(5, vec![1, 2, 3]), (6, vec![])]);
    }

    #[test]
    fn the_token_and_client_id_are_encoded_in_the_url() {
        assert_eq!(query_value("eyJ.a-b_c~d"), "eyJ.a-b_c~d");
        assert_eq!(query_value("x&clientId=OTHER#f g+/="), "x%26clientId%3DOTHER%23f%20g%2B%2F%3D");
    }

    #[test]
    fn the_url_gets_a_path() {
        assert_eq!(with_path("wss://api-feed.dhan.co"), "wss://api-feed.dhan.co/");
        assert_eq!(with_path("ws://127.0.0.1:9/"), "ws://127.0.0.1:9/");
        assert_eq!(with_path("ws://127.0.0.1:9/feed"), "ws://127.0.0.1:9/feed");
    }

    #[test]
    fn ids_key_the_feed() {
        assert_eq!(feed_key(&InstrumentId::new("NSE_EQ:2885")), Some((1, 2885)));
        assert_eq!(feed_key(&InstrumentId::new("IDX_I:13")), Some((0, 13)));
        assert_eq!(feed_key(&InstrumentId::new("XX:1")), None);
    }
}
