//! NSE's order book heatmap: Dhan's 20- and 200-level depth made into the
//! crypto heatmap's columns (heatmap.rs, `tradoor_codec::heat`), streamed to
//! the owner's charts and recorded for replay. The design and its decisions
//! are docs/phase-a/heatmap.md.
//!
//! - **Feeds.** The day's shortlist (the trade plan's markets, as the LiveHub
//!   holds them) and every market a heatmap is open on stream 20 levels a side;
//!   the market the owner's heatmap was opened on last streams 200 (one
//!   instrument a connection). A chart let go keeps its depth `KEEP_MS` more.
//!   Only in NSE's hours (`live::feed_hours`); nothing connects outside them.
//! - **Columns.** Every `SAMPLE_MS` each market's book, the 200-level one
//!   while it is fresh and else the 20-level one, is summed into `ROWS` rows of
//!   the market's step around its mid price, sizes in shares, as the crypto
//!   heatmap samples: the page's heatmap worker and wasm draw them unchanged.
//! - **Step.** A round step near one basis point of the price, never finer
//!   than the tick, kept from day to day while it suits the price (the day
//!   files carry it), so the days line up.
//! - **Recording.** In hours, every column is appended to
//!   `{data}/depth/{SYMBOL}/{YYYYMMDD}.heat` every five minutes: `TDH1`, the
//!   step (f64), then blocks of `u32` length and the columns as heatmap.rs
//!   packs them (`heat::encode`, deflated). Kept `retentionDays` (30 unless
//!   changed in Settings), pruned hourly. Never under `/data`'s public paths
//!   (api.rs `public_data_path` serves venue folders only).
//! - **Private.** Every endpoint and the `d:` topic of `/api/live/ws` are the
//!   server's owner's alone: Dhan's data is not for redistribution.

use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use tradoor_brokers::dhan::depth::{Depth, DepthEvent, Level};
use tradoor_brokers::{FeedStatus, InstrumentId, IstDate, MarketData, NseClock};
use tradoor_codec::heat::{self, Column, MID, ROWS};

use crate::api::{ApiError, ApiResult, AppState};
use crate::brokers::{caller_of, owner_only};
use crate::heatmap::{pack, unpack};

/// A column this often: the crypto heatmap's.
pub const SAMPLE_MS: i64 = 3_000;
/// A chart let go keeps its depth streaming this long.
pub const KEEP_MS: i64 = 5 * 60_000;
/// A 200-level book older than this gives way to the 20-level one.
pub const FRESH_200_MS: i64 = 60_000;
/// A 20-level book older than this is not sampled (its feed is gone).
pub const FRESH_20_MS: i64 = 10 * 60_000;
/// Columns written down this often.
pub const FLUSH_EVERY: i64 = 5 * 60_000;
/// The feeds are planned again this often (and at once when a chart opens).
pub const PLAN_EVERY: i64 = 10_000;
/// Columns one history reply may hold (the crypto heatmap's cap).
pub const MAX_COLUMNS: i64 = 4_000;
/// Days kept unless the owner says otherwise, and the bounds of what they may say.
pub const DEFAULT_RETENTION_DAYS: u32 = 30;
pub const MAX_RETENTION_DAYS: u32 = 365;
/// A day file starts with this, then its step.
const MAGIC: &[u8; 4] = b"TDH1";
/// The step's share of the price: one basis point.
const STEP_SHARE: f64 = 0.0001;

/// The row height of an NSE market: a round step (1, 2, 2.5, 5 × 10ⁿ) near
/// one basis point of the price, never finer than the tick and a whole number
/// of ticks (web/src/lib/heatmap.ts `heatStep` does the same at four).
pub fn heat_step(price: f64, tick: f64) -> f64 {
    if price.is_nan() || price <= 0.0 {
        return 0.0;
    }
    let want = (price * STEP_SHARE).max(tick.max(0.0));
    let pow = 10f64.powf(want.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0].iter().map(|m| m * pow).find(|s| *s >= want * 0.999).unwrap_or(10.0 * pow);
    let step = if tick > 0.0 { tick.max((step / tick).round() * tick) } else { step };
    (step * 1e9).round() / 1e9
}

/// `index:RELIANCE_NS` → `RELIANCE_NS`: an NSE stock's symbol (or an NSE
/// index future's, `NIFTY_FUT_NSEI`, whose book is its front contract's), safe as a folder name.
pub fn symbol_of(market: &str) -> Option<&str> {
    let s = market.strip_prefix("index:")?;
    (s.len() > 3 && s.len() <= 64 && (s.ends_with("_NS") || s.ends_with("_FUT_NSEI")) && s.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')).then_some(s)
}

/// Starts and stops the broker's depth connections (Dhan's `DepthFeed`; a fake in tests).
pub trait DepthControl: Send + Sync {
    fn set_twenty(&self, ids: &[InstrumentId]);
    fn set_full(&self, id: Option<&InstrumentId>);
}

struct DhanDepth(Arc<tradoor_brokers::Dhan>);

impl DepthControl for DhanDepth {
    fn set_twenty(&self, ids: &[InstrumentId]) {
        self.0.depth().set_twenty(ids);
    }
    fn set_full(&self, id: Option<&InstrumentId>) {
        self.0.depth().set_full(id);
    }
}

pub type Shortlist = Arc<dyn Fn() -> Vec<String> + Send + Sync>;
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

#[derive(Clone, Debug)]
struct Side {
    levels: Vec<Level>,
    at: i64,
}

#[derive(Default)]
struct Book {
    /// 20-level bids, asks; 200-level bids, asks.
    sides: [Option<Side>; 4],
}

fn slot(depth: Depth, bid: bool) -> usize {
    (if depth == Depth::TwoHundred { 2 } else { 0 }) + usize::from(!bid)
}

impl Book {
    /// The freshest whole book: the 200-level one while it is fresh, else the 20-level one.
    fn pick(&self, now: i64) -> Option<(Depth, &Side, &Side)> {
        for (depth, fresh) in [(Depth::TwoHundred, FRESH_200_MS), (Depth::Twenty, FRESH_20_MS)] {
            let (b, a) = (&self.sides[slot(depth, true)], &self.sides[slot(depth, false)]);
            if let (Some(b), Some(a)) = (b, a)
                && now - b.at.max(a.at) <= fresh
                && !b.levels.is_empty()
                && !a.levels.is_empty()
            {
                return Some((depth, b, a));
            }
        }
        None
    }
}

/// A book as it can be drawn: bids under asks. In continuous trading, sides
/// labelled the wrong way round (every bid over every ask) are swapped back,
/// and where one side is older than the other its levels the newer one has
/// crossed are gone — the price went through them since it was sent. In an
/// auction (`continuous` false: the pre-open, the close) a book may cross
/// for real, and is kept as sent. The book, and whether it was swapped.
///
/// 41 is bids and 51 asks in the docs (§5.4) and in Dhan's SDK
/// (`dhanhq/fulldepth.py`: `"Bid" if msg_code == 41 else "Ask"`); the swap
/// only guards against a feed that would send them otherwise.
fn upright(bids: &Side, asks: &Side, continuous: bool) -> (Vec<Level>, Vec<Level>, bool) {
    if !continuous {
        return (bids.levels.clone(), asks.levels.clone(), false);
    }
    let lo = |s: &Side| s.levels.iter().map(|l| l.price).fold(f64::INFINITY, f64::min);
    let hi = |s: &Side| s.levels.iter().map(|l| l.price).fold(f64::NEG_INFINITY, f64::max);
    let swapped = lo(bids) > hi(asks);
    let (bids, asks) = if swapped { (asks, bids) } else { (bids, asks) };
    let (mut b, mut a) = (bids.levels.clone(), asks.levels.clone());
    if bids.at < asks.at {
        let best_ask = lo(asks);
        b.retain(|l| l.price < best_ask);
    } else if asks.at < bids.at {
        let best_bid = hi(bids);
        a.retain(|l| l.price > best_bid);
    }
    (b, a, swapped)
}

/// A row of `price` at `step`, safe from a price a hair under its row in floating point.
fn row(price: f64, step: f64) -> i64 {
    (price / step + 1e-7).floor() as i64
}

/// A book summed into `ROWS` rows of `step` around its mid: a column at `k`, and the mid.
pub fn column(k: i64, bids: &[Level], asks: &[Level], step: f64) -> Option<(Column, f64)> {
    let best_bid = bids.iter().map(|l| l.price).fold(f64::NAN, f64::max);
    let best_ask = asks.iter().map(|l| l.price).fold(f64::NAN, f64::min);
    if !(best_bid > 0.0 && best_ask > 0.0 && step > 0.0) {
        return None;
    }
    let mid = (best_bid + best_ask) / 2.0;
    let base = row(mid, step) - (ROWS / 2) as i64;
    let mut sizes = [0f64; ROWS];
    let mut bid = 0f64;
    for (levels, is_bid) in [(bids, true), (asks, false)] {
        for l in levels {
            let r = row(l.price, step) - base;
            if (0..ROWS as i64).contains(&r) {
                sizes[r as usize] += f64::from(l.qty);
                if is_bid && r == MID as i64 {
                    bid += f64::from(l.qty);
                }
            }
        }
    }
    Some((Column { k, base, q: sizes.iter().map(|s| heat::quantize(*s)).collect(), bid: heat::quantize(bid) }, mid))
}

/// Levels a side the owner's ladder shows (`GET /api/depth/book`).
pub const LADDER: usize = 10;

/// The book a column was taken from, as the owner can set it beside his
/// broker's depth window: the best levels a side, and each side's quantity —
/// all the levels held, and those within the column's rows (what the heatmap
/// and its profile draw). NSE's own totals (every order resting, however far
/// from the price: the "Total" of a broker's 5-level window) are the main
/// feed's, put beside these by [`DepthBook::ladder`].
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ladder {
    /// Best first.
    pub bids: Vec<Level>,
    pub asks: Vec<Level>,
    /// Shares on every level held, and how many levels.
    pub bid_total: u64,
    pub ask_total: u64,
    pub bid_levels: usize,
    pub ask_levels: usize,
    /// The farthest price held a side.
    pub bid_deepest: f64,
    pub ask_deepest: f64,
    /// Shares within the column's rows, `low` to `high`: what is drawn.
    pub bid_drawn: u64,
    pub ask_drawn: u64,
    pub low: f64,
    pub high: f64,
}

/// A book's ladder, its column's first row `base` at `step`.
pub fn ladder(bids: &[Level], asks: &[Level], base: i64, step: f64) -> Ladder {
    let best = |levels: &[Level], bid: bool| {
        let mut v = levels.to_vec();
        v.sort_by(|a, b| if bid { b.price.total_cmp(&a.price) } else { a.price.total_cmp(&b.price) });
        v.truncate(LADDER);
        v
    };
    let total = |levels: &[Level]| levels.iter().map(|l| u64::from(l.qty)).sum::<u64>();
    let drawn = |levels: &[Level]| levels.iter().filter(|l| (0..ROWS as i64).contains(&(row(l.price, step) - base))).map(|l| u64::from(l.qty)).sum::<u64>();
    Ladder {
        bids: best(bids, true),
        asks: best(asks, false),
        bid_total: total(bids),
        ask_total: total(asks),
        bid_levels: bids.len(),
        ask_levels: asks.len(),
        bid_deepest: bids.iter().map(|l| l.price).fold(f64::INFINITY, f64::min).min(f64::MAX),
        ask_deepest: asks.iter().map(|l| l.price).fold(0.0, f64::max),
        bid_drawn: drawn(bids),
        ask_drawn: drawn(asks),
        low: base as f64 * step,
        high: (base + ROWS as i64) as f64 * step,
    }
}

/// A market's newest column, for its charts.
#[derive(Clone, Debug, PartialEq)]
pub struct Live {
    pub column: Column,
    pub step: f64,
    pub mid: f64,
    pub depth: Depth,
    pub ladder: Ladder,
}

/// NSE's total buy and sell quantity of a market and when it was told (the main feed's quote).
pub type ExchangeTotals = Arc<dyn Fn(&str) -> Option<([u64; 2], i64)> + Send + Sync>;

#[derive(Clone, Copy, Debug, Default)]
struct Watch {
    viewers: usize,
    added: i64,
    left: i64,
}

/// A day's columns not yet written down.
struct Open {
    day: IstDate,
    step: f64,
    pending: Vec<Column>,
}

#[derive(Default)]
struct Inner {
    books: HashMap<Arc<str>, Book>,
    watch: HashMap<String, Watch>,
    latest: HashMap<String, Live>,
    steps: HashMap<String, f64>,
    open: HashMap<String, Open>,
    feeds: HashMap<(Depth, usize), FeedStatus>,
    /// What the feeds were last asked for.
    planned: (Vec<String>, Option<String>),
    /// Markets whose sides came labelled the wrong way round (told once).
    swapped: std::collections::HashSet<String>,
}

pub struct DepthBook {
    dir: PathBuf,
    control: Option<Arc<dyn DepthControl>>,
    md: Option<Arc<dyn MarketData>>,
    shortlist: Shortlist,
    clock: NseClock,
    now: Clock,
    inner: Mutex<Inner>,
    retention: AtomicU32,
    replan: AtomicBool,
    /// NSE's totals from the main feed, for the owner's ladder.
    exchange: std::sync::OnceLock<ExchangeTotals>,
}

/// `YYYYMMDD` of an IST date.
fn day_name(d: IstDate) -> String {
    let (y, m, dd) = d.ymd();
    format!("{y:04}{m:02}{dd:02}")
}

fn day_of(name: &str) -> Option<IstDate> {
    let stem = name.strip_suffix(".heat")?;
    if stem.len() != 8 || !stem.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    IstDate::from_ymd(stem[..4].parse().ok()?, stem[4..6].parse().ok()?, stem[6..].parse().ok()?)
}

/// A day file's step and columns, as far as they were written whole.
pub fn read_day(bytes: &[u8]) -> Option<(f64, Vec<Column>)> {
    if bytes.len() < 12 || &bytes[..4] != MAGIC {
        return None;
    }
    let step = f64::from_le_bytes(bytes[4..12].try_into().ok()?);
    let mut out = Vec::new();
    let mut at = 12;
    while bytes.len() >= at + 4 {
        let len = u32::from_le_bytes(bytes[at..at + 4].try_into().ok()?) as usize;
        let Some(block) = bytes.get(at + 4..at + 4 + len) else { break };
        match unpack(block) {
            Some(cols) => out.extend(cols),
            None => break,
        }
        at += 4 + len;
    }
    Some((step, out))
}

/// Columns appended to a day file, its header first when it is new.
fn append(path: &Path, step: f64, columns: &[Column]) -> std::io::Result<()> {
    if columns.is_empty() {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    if f.metadata()?.len() == 0 {
        f.write_all(MAGIC)?;
        f.write_all(&step.to_le_bytes())?;
    }
    let block = pack(columns);
    let mut out = (block.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(&block);
    f.write_all(&out)?;
    f.flush()
}

/// What the recordings take, for Settings.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub bytes: u64,
    pub files: usize,
    pub markets: usize,
    /// `YYYYMMDD` of the oldest and newest day kept.
    pub oldest: Option<String>,
    pub newest: Option<String>,
}

impl DepthBook {
    pub fn new(dir: PathBuf, control: Option<Arc<dyn DepthControl>>, md: Option<Arc<dyn MarketData>>, shortlist: Shortlist, clock: NseClock, now: Clock) -> Arc<Self> {
        let retention = std::fs::read(dir.join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| v.get("retentionDays").and_then(Value::as_u64))
            .map_or(DEFAULT_RETENTION_DAYS, |d| (d as u32).clamp(1, MAX_RETENTION_DAYS));
        Arc::new(Self { dir, control, md, shortlist, clock, now, inner: Mutex::default(), retention: AtomicU32::new(retention), replan: AtomicBool::new(true), exchange: std::sync::OnceLock::new() })
    }

    /// The server's: Dhan's depth feeds when Dhan is set up, the trade plan's
    /// markets from the LiveHub, recordings under `{data}/depth`. Starts its tasks.
    pub fn start(brokers: &Arc<crate::brokers::Brokers>, live: Option<Arc<crate::live::LiveHub>>, data_dir: &Path) -> Arc<Self> {
        let dhan = brokers.dhan_adapter();
        let control: Option<Arc<dyn DepthControl>> = dhan.clone().map(|d| Arc::new(DhanDepth(d)) as Arc<dyn DepthControl>);
        let shortlist: Shortlist = match live.clone() {
            Some(hub) => Arc::new(move || hub.trade_markets()),
            None => Arc::new(Vec::new),
        };
        let book = Self::new(data_dir.join("depth"), control, brokers.market_data(), shortlist, brokers.clock.clone(), Arc::new(tradoor_brokers::now_ms));
        if let Some(hub) = live {
            book.set_exchange_totals(Arc::new(move |m: &str| hub.book_totals(m)));
        }
        if let Some(mut rx) = dhan.and_then(|d| d.depth_events()) {
            let b = book.clone();
            tokio::spawn(async move {
                while let Some(ev) = rx.recv().await {
                    b.on_event(ev);
                }
            });
        }
        tokio::spawn(run(book.clone()));
        book
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn retention_days(&self) -> u32 {
        self.retention.load(Ordering::SeqCst)
    }

    /// One event of the depth feeds.
    pub fn on_event(&self, ev: DepthEvent) {
        let mut inner = self.lock();
        match ev {
            DepthEvent::Side { market, depth, bid, levels, at_ms } => {
                inner.books.entry(market).or_default().sides[slot(depth, bid)] = Some(Side { levels, at: at_ms });
            }
            DepthEvent::Status { depth, slot, status } => {
                inner.feeds.insert((depth, slot), status);
            }
        }
    }

    /// Whether the broker can stream a market's depth.
    pub fn knows(&self, market: &str) -> bool {
        symbol_of(market).is_some() && self.md.as_ref().and_then(|md| md.resolve(market)).is_some_and(|i| tradoor_brokers::dhan::depth::carries(&i.id))
    }

    /// A chart's heatmap opened on `market`: its depth streams, the 200 levels for the newest.
    pub fn watch(&self, market: &str) {
        let now = (self.now)();
        let mut inner = self.lock();
        let w = inner.watch.entry(market.to_string()).or_default();
        w.viewers += 1;
        w.added = now;
        self.replan.store(true, Ordering::SeqCst);
    }

    pub fn unwatch(&self, market: &str) {
        let now = (self.now)();
        let mut inner = self.lock();
        if let Some(w) = inner.watch.get_mut(market) {
            w.viewers = w.viewers.saturating_sub(1);
            w.left = now;
        }
    }

    /// A market's newest column.
    pub fn latest(&self, market: &str) -> Option<Live> {
        self.lock().latest.get(market).cloned()
    }

    /// Where NSE's own totals of a market's book come from (the main feed's quotes).
    pub fn set_exchange_totals(&self, f: ExchangeTotals) {
        let _ = self.exchange.set(f);
    }

    /// NSE's total buy and sell quantity of a market, and when it was told.
    fn exchange_totals(&self, market: &str) -> Option<([u64; 2], i64)> {
        self.exchange.get().and_then(|f| f(market))
    }

    /// The owner's ladder of a market's newest column: its best levels a side,
    /// the sides' totals, and NSE's own totals where the main feed told them.
    pub fn ladder(&self, market: &str) -> Option<Value> {
        let live = self.latest(market)?;
        let exchange = self.exchange_totals(market);
        Some(json!({
            "market": market,
            "time": live.column.k * SAMPLE_MS,
            "levels": live.depth.name(),
            "step": live.step,
            "mid": live.mid,
            "ladder": live.ladder,
            "exchange": exchange.map(|([buy, sell], at)| json!({ "buy": buy, "sell": sell, "time": at })),
        }))
    }

    /// The step a market's rows are kept at: today's file's, else the last
    /// day's while it suits `price`, else a fresh one.
    fn step_for(&self, inner: &mut Inner, market: &str, price: f64, tick: f64) -> f64 {
        if let Some(s) = inner.steps.get(market) {
            return *s;
        }
        let fresh = heat_step(price, tick);
        let kept = symbol_of(market).and_then(|sym| last_step(&self.dir.join(sym))).filter(|s| *s >= fresh / 2.0 && *s <= fresh * 2.0 && (tick <= 0.0 || *s >= tick * 0.999));
        let step = kept.unwrap_or(fresh);
        inner.steps.insert(market.to_string(), step);
        step
    }

    /// Every market's book sampled at `now`: its newest column, recorded in hours.
    /// Days finished are handed back to be written.
    pub(crate) fn sample(&self, now: i64) -> Vec<(String, IstDate, f64, Vec<Column>)> {
        let k = now.div_euclid(SAMPLE_MS);
        let recording = crate::live::feed_hours(&self.clock, now);
        let today = IstDate::of_ms(now);
        let mut done = Vec::new();
        let mut inner = self.lock();
        // In an auction (the pre-open, the close) a book crosses for real: kept as sent.
        let continuous = self.clock.phase_at(now) == tradoor_brokers::clock::Phase::Open;
        let markets: Vec<Arc<str>> = inner.books.keys().cloned().collect();
        for market in markets {
            let picked = inner.books.get(&market).and_then(|b| b.pick(now)).map(|(d, b, a)| (d, upright(b, a, continuous)));
            let Some((depth, (bids, asks, swapped))) = picked else { continue };
            if swapped && !inner.swapped.contains(&*market) {
                tracing::warn!(market = %market, depth = depth.name(), "Dhan depth: bids came over asks, read the other way round");
                inner.swapped.insert(market.to_string());
            }
            let tick = self.md.as_ref().and_then(|md| md.resolve(&market)).map_or(0.0, |i| i.tick);
            let best = bids.iter().map(|l| l.price).fold(0.0, f64::max);
            let step = self.step_for(&mut inner, &market, best, tick);
            let Some((col, mid)) = column(k, &bids, &asks, step) else { continue };
            let ladder = ladder(&bids, &asks, col.base, step);
            inner.latest.insert(market.to_string(), Live { column: col.clone(), step, mid, depth, ladder });
            if !recording {
                continue;
            }
            let open = inner.open.entry(market.to_string()).or_insert_with(|| Open { day: today, step, pending: Vec::new() });
            if open.day != today {
                done.push((market.to_string(), open.day, open.step, std::mem::take(&mut open.pending)));
                open.day = today;
            }
            open.step = step;
            match open.pending.last_mut() {
                Some(last) if last.k == k => *last = col,
                _ => open.pending.push(col),
            }
        }
        done
    }

    /// The pending columns of every market, taken to be written.
    fn take_pending(&self) -> Vec<(String, IstDate, f64, Vec<Column>)> {
        self.lock().open.iter_mut().filter(|(_, o)| !o.pending.is_empty()).map(|(m, o)| (m.clone(), o.day, o.step, std::mem::take(&mut o.pending))).collect()
    }

    fn write(&self, blocks: Vec<(String, IstDate, f64, Vec<Column>)>) {
        for (market, day, step, cols) in blocks {
            let Some(sym) = symbol_of(&market) else { continue };
            let path = self.dir.join(sym).join(format!("{}.heat", day_name(day)));
            if let Err(e) = append(&path, step, &cols) {
                tracing::warn!(market, error = %e, "writing depth columns");
            }
        }
    }

    /// Everything not yet written, written.
    pub async fn flush(self: &Arc<Self>) {
        let blocks = self.take_pending();
        if blocks.is_empty() {
            return;
        }
        let me = self.clone();
        let _ = tokio::task::spawn_blocking(move || me.write(blocks)).await;
    }

    /// The feeds asked for what is wanted now: nothing outside NSE's hours.
    pub fn plan(&self, now: i64) {
        let Some(control) = &self.control else { return };
        let (twenty, full) = if crate::live::feed_hours(&self.clock, now) { self.wanted(now) } else { (Vec::new(), None) };
        let resolve = |m: &str| self.md.as_ref().and_then(|md| md.resolve(m)).map(|i| i.id).filter(tradoor_brokers::dhan::depth::carries);
        let ids: Vec<InstrumentId> = twenty.iter().filter_map(|m| resolve(m)).collect();
        let full_id = full.as_deref().and_then(resolve);
        control.set_twenty(&ids);
        control.set_full(full_id.as_ref());
        let mut inner = self.lock();
        if inner.planned != (twenty.clone(), full.clone()) {
            tracing::info!(twenty = twenty.len(), full = ?full, "depth feeds planned");
            inner.planned = (twenty, full);
        }
        // Charts let go before today are forgotten.
        inner.watch.retain(|_, w| w.viewers > 0 || today(w, now));
    }

    /// The 20-level markets (charts open first, then the shortlist, then the
    /// markets a heatmap was open on earlier today: recorded to the close, so
    /// opening one again shows the day) and the 200-level one.
    fn wanted(&self, now: i64) -> (Vec<String>, Option<String>) {
        let inner = self.lock();
        let mut watched: Vec<(&String, &Watch)> = inner.watch.iter().filter(|(_, w)| w.viewers > 0 || now - w.left <= KEEP_MS).collect();
        watched.sort_by_key(|(m, w)| (std::cmp::Reverse(w.viewers > 0), std::cmp::Reverse(if w.viewers > 0 { w.added } else { w.left }), (*m).clone()));
        let full = watched.first().map(|(m, _)| (*m).clone());
        let mut twenty: Vec<String> = watched.iter().map(|(m, _)| (*m).clone()).collect();
        let mut earlier: Vec<(&String, &Watch)> = inner.watch.iter().filter(|(m, w)| today(w, now) && !twenty.contains(m)).collect();
        earlier.sort_by_key(|(m, w)| (std::cmp::Reverse(w.left), (*m).clone()));
        let earlier: Vec<String> = earlier.into_iter().map(|(m, _)| m.clone()).collect();
        drop(inner);
        for m in (self.shortlist)().into_iter().chain(earlier) {
            if symbol_of(&m).is_some() && !twenty.contains(&m) {
                twenty.push(m);
            }
        }
        (twenty, full)
    }

    /// A market's columns from `from` to `to`, each `every` wide (a whole
    /// number of `SAMPLE_MS`), and their step: what was written and what is
    /// still pending, at the step the market is kept at now.
    pub fn history(&self, market: &str, from: i64, to: i64, every: i64) -> Option<(f64, Vec<Column>)> {
        let sym = symbol_of(market)?;
        let dir = self.dir.join(sym);
        let (pending, step_now) = {
            let inner = self.lock();
            let open = inner.open.get(market);
            (open.map(|o| (o.day, o.pending.clone())), inner.steps.get(market).copied().or(open.map(|o| o.step)))
        };
        let step = step_now.or_else(|| last_step(&dir))?;
        let (k0, k1) = (from.div_euclid(SAMPLE_MS), to.div_euclid(SAMPLE_MS));
        let mut held: BTreeMap<i64, Column> = BTreeMap::new();
        let (d0, d1) = (IstDate::of_ms(from), IstDate::of_ms(to));
        let mut d = d0;
        while d <= d1 {
            if let Ok(bytes) = std::fs::read(dir.join(format!("{}.heat", day_name(d))))
                && let Some((s, cols)) = read_day(&bytes)
                && s == step
            {
                held.extend(cols.into_iter().filter(|c| (k0..=k1).contains(&c.k)).map(|c| (c.k, c)));
            }
            d = d.add_days(1);
        }
        if let Some((_, cols)) = pending {
            held.extend(cols.into_iter().filter(|c| (k0..=k1).contains(&c.k)).map(|c| (c.k, c)));
        }
        let cols: Vec<Column> = held.into_values().collect();
        Some((step, heat::fold(&cols, (every / SAMPLE_MS).max(1))))
    }

    /// What the recordings take on disk.
    pub fn usage(&self) -> Usage {
        let mut u = Usage::default();
        let Ok(dirs) = std::fs::read_dir(&self.dir) else { return u };
        for d in dirs.flatten().filter(|d| d.path().is_dir()) {
            let mut any = false;
            for f in std::fs::read_dir(d.path()).into_iter().flatten().flatten() {
                let name = f.file_name().to_string_lossy().to_string();
                let Some(day) = day_of(&name) else { continue };
                any = true;
                u.files += 1;
                u.bytes += f.metadata().map(|m| m.len()).unwrap_or(0);
                let n = day_name(day);
                if u.oldest.as_ref().is_none_or(|o| n < *o) {
                    u.oldest = Some(n.clone());
                }
                if u.newest.as_ref().is_none_or(|o| n > *o) {
                    u.newest = Some(n);
                }
            }
            u.markets += usize::from(any);
        }
        u
    }

    /// Day files older than the days kept, gone; empty folders too. The bytes freed.
    pub fn prune(&self, now: i64) -> u64 {
        let keep_from = IstDate::of_ms(now).add_days(-i64::from(self.retention_days()));
        self.remove(|day| day < keep_from)
    }

    fn remove(&self, gone: impl Fn(IstDate) -> bool) -> u64 {
        let mut freed = 0;
        let Ok(dirs) = std::fs::read_dir(&self.dir) else { return 0 };
        for d in dirs.flatten().filter(|d| d.path().is_dir()) {
            for f in std::fs::read_dir(d.path()).into_iter().flatten().flatten() {
                let name = f.file_name().to_string_lossy().to_string();
                if day_of(&name).is_some_and(&gone) {
                    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
                    if std::fs::remove_file(f.path()).is_ok() {
                        freed += len;
                    }
                }
            }
            let _ = std::fs::remove_dir(d.path());
        }
        freed
    }

    /// Every recording gone, what was pending to be written too. The bytes freed.
    pub fn delete_all(&self) -> u64 {
        for o in self.lock().open.values_mut() {
            o.pending.clear();
        }
        self.remove(|_| true)
    }

    pub fn set_retention(&self, days: u32) -> std::io::Result<()> {
        let days = days.clamp(1, MAX_RETENTION_DAYS);
        std::fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join("settings.json.tmp");
        std::fs::write(&tmp, json!({ "retentionDays": days }).to_string())?;
        std::fs::rename(&tmp, self.dir.join("settings.json"))?;
        self.retention.store(days, Ordering::SeqCst);
        Ok(())
    }

    /// The feeds' state for Settings: each connection's last word and what it carries.
    fn feeds_json(&self) -> Value {
        let inner = self.lock();
        let mut feeds: Vec<Value> = inner
            .feeds
            .iter()
            .map(|((d, s), st)| json!({ "depth": d.name(), "slot": s, "status": serde_json::to_value(st).unwrap_or(Value::Null) }))
            .collect();
        feeds.sort_by_key(|v| (v["depth"].as_str().unwrap_or_default().to_string(), v["slot"].as_u64()));
        json!({ "twenty": inner.planned.0, "full": inner.planned.1, "connections": feeds })
    }

    /// The live frame of a `d:{SYMBOL}` topic when its market has a column newer than `sent`.
    pub fn frame(&self, market: &str, symbol: &str, sent: &mut Option<i64>) -> Option<Value> {
        let live = self.latest(market)?;
        if *sent == Some(live.column.k) {
            return None;
        }
        *sent = Some(live.column.k);
        let exchange = self.exchange_totals(market).map(|(q, _)| q);
        let q = &live.column.q;
        let first = q.iter().position(|v| *v > 0).unwrap_or(0);
        let last = q.iter().rposition(|v| *v > 0).map_or(first, |l| l + 1);
        Some(json!({ "d": {
            "s": symbol,
            "T": live.column.k * SAMPLE_MS,
            "step": live.step,
            "mid": live.mid,
            "base": live.column.base,
            "o": first,
            "q": &q[first..last],
            "b": live.column.bid,
            "n": live.depth.name(),
            // Each side's shares, bids then asks: every level held, and those drawn (within the rows).
            "tot": [live.ladder.bid_total, live.ladder.ask_total],
            "drawn": [live.ladder.bid_drawn, live.ladder.ask_drawn],
            // NSE's own totals, every order resting (the main feed's quote), where told.
            "x": exchange,
        } }))
    }
}

/// Whether a chart's heatmap was open on the market on `now`'s IST day.
fn today(w: &Watch, now: i64) -> bool {
    IstDate::of_ms(w.added.max(w.left)) == IstDate::of_ms(now)
}

/// The step of a market's newest day file.
fn last_step(dir: &Path) -> Option<f64> {
    let mut days: Vec<(IstDate, PathBuf)> = std::fs::read_dir(dir).ok()?.flatten().filter_map(|f| Some((day_of(&f.file_name().to_string_lossy())?, f.path()))).collect();
    days.sort_by_key(|(d, _)| std::cmp::Reverse(*d));
    days.into_iter().find_map(|(_, p)| {
        let mut head = [0u8; 12];
        let mut f = std::fs::File::open(p).ok()?;
        std::io::Read::read_exact(&mut f, &mut head).ok()?;
        (&head[..4] == MAGIC).then(|| f64::from_le_bytes(head[4..].try_into().unwrap_or_default())).filter(|s| *s > 0.0)
    })
}

async fn run(book: Arc<DepthBook>) {
    let mut tick = tokio::time::interval(Duration::from_millis(SAMPLE_MS as u64));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let (mut planned, mut flushed, mut pruned) = (i64::MIN / 2, (book.now)(), i64::MIN / 2);
    let mut was_recording = false;
    loop {
        tick.tick().await;
        let now = (book.now)();
        let done = book.sample(now);
        if !done.is_empty() {
            let b = book.clone();
            let _ = tokio::task::spawn_blocking(move || b.write(done)).await;
        }
        if book.replan.swap(false, Ordering::SeqCst) || now - planned >= PLAN_EVERY {
            planned = now;
            book.plan(now);
        }
        let recording = crate::live::feed_hours(&book.clock, now);
        if now - flushed >= FLUSH_EVERY || (was_recording && !recording) {
            flushed = now;
            book.flush().await;
        }
        was_recording = recording;
        if now - pruned >= 3_600_000 {
            pruned = now;
            let b = book.clone();
            if let Ok(freed) = tokio::task::spawn_blocking(move || b.prune(now)).await
                && freed > 0
            {
                tracing::info!(freed, days = book.retention_days(), "depth recordings past keeping deleted");
            }
        }
    }
}

async fn owner(state: &AppState, headers: &HeaderMap, what: &str) -> ApiResult<()> {
    let (caller, account) = caller_of(state, headers).await;
    owner_only(caller, account.as_deref(), what).map(|_| ())
}

#[derive(Deserialize)]
pub struct Ask {
    market: String,
    from: i64,
    to: i64,
    every: i64,
}

/// `GET /api/depth/history?market=&from=&to=&every=`: the owner's. A market's
/// recorded columns, `every` wide, as `/api/heatmap` answers (deflated
/// `heat` columns, the step in `x-heat-step`).
pub async fn history(State(state): State<AppState>, headers: HeaderMap, Query(ask): Query<Ask>) -> ApiResult<Response> {
    owner(&state, &headers, "see NSE's order book").await?;
    if symbol_of(&ask.market).is_none() {
        return Err(ApiError::bad_request("only NSE stocks' books are recorded"));
    }
    if ask.every < SAMPLE_MS || ask.every % SAMPLE_MS != 0 || ask.to < ask.from || (ask.to - ask.from) / ask.every > MAX_COLUMNS {
        return Err(ApiError::bad_request(format!("ask for at most {MAX_COLUMNS} columns, each a whole number of {SAMPLE_MS} ms")));
    }
    let book = state.depth.clone();
    let read = tokio::task::spawn_blocking(move || book.history(&ask.market, ask.from, ask.to, ask.every)).await.map_err(|e| anyhow::anyhow!("depth history: {e}"))?;
    let Some((step, cols)) = read else { return Err(ApiError::not_found("nothing recorded of this market's book")) };
    Ok(([(header::CONTENT_TYPE, "application/octet-stream"), (header::HeaderName::from_static("x-heat-step"), step.to_string().as_str()), (header::CACHE_CONTROL, "private, no-store")], pack(&cols)).into_response())
}

#[derive(Deserialize)]
pub struct BookAsk {
    market: String,
}

/// `GET /api/depth/book?market=`: the owner's. The book a market's newest
/// column was taken from, as a broker's depth window shows it: the best
/// `LADDER` levels a side, each side's shares (all levels held, and those
/// drawn), and NSE's own totals where the main feed told them.
pub async fn book(State(state): State<AppState>, headers: HeaderMap, Query(ask): Query<BookAsk>) -> ApiResult<Response> {
    owner(&state, &headers, "see NSE's order book").await?;
    let Some(body) = state.depth.ladder(&ask.market) else { return Err(ApiError::not_found("no book of this market now")) };
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(body)).into_response())
}

/// `GET /api/depth/recordings`: the owner's. Disk used, days kept, the feeds.
pub async fn recordings(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    owner(&state, &headers, "see the depth recordings").await?;
    let book = state.depth.clone();
    let usage = tokio::task::spawn_blocking(move || book.usage()).await.unwrap_or_default();
    Ok(Json(json!({ "usage": usage, "retentionDays": state.depth.retention_days(), "feeds": state.depth.feeds_json() })))
}

/// `PUT /api/depth/recordings` `{"retentionDays": n}` (1 to 365): the owner's.
pub async fn set_recordings(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> ApiResult<Json<Value>> {
    owner(&state, &headers, "change the depth recordings").await?;
    let days = serde_json::from_slice::<Value>(&body).ok().and_then(|v| v.get("retentionDays").and_then(Value::as_u64)).filter(|d| (1..=u64::from(MAX_RETENTION_DAYS)).contains(d));
    let Some(days) = days else { return Err(ApiError::bad_request(format!("retentionDays is a whole number of days, 1 to {MAX_RETENTION_DAYS}"))) };
    state.depth.set_retention(days as u32).map_err(|e| anyhow::anyhow!("saving the depth settings: {e}"))?;
    let book = state.depth.clone();
    let freed = tokio::task::spawn_blocking(move || book.prune(tradoor_brokers::now_ms())).await.unwrap_or(0);
    Ok(Json(json!({ "retentionDays": days, "freed": freed })))
}

/// `DELETE /api/depth/recordings`: the owner's. Every recording gone now.
pub async fn delete_recordings(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    owner(&state, &headers, "delete the depth recordings").await?;
    let book = state.depth.clone();
    let freed = tokio::task::spawn_blocking(move || book.delete_all()).await.unwrap_or(0);
    tracing::info!(freed, "depth recordings deleted by the owner");
    Ok(Json(json!({ "freed": freed })))
}

#[cfg(test)]
pub mod tests {
    use std::sync::atomic::AtomicI64;

    use tradoor_brokers::fake::FakeBroker;
    use tradoor_brokers::{Instrument, Segment};

    use super::*;
    use crate::live::tests::{at, temp_dir};

    #[derive(Default)]
    pub struct Calls {
        pub twenty: Mutex<Vec<Vec<String>>>,
        pub full: Mutex<Vec<Option<String>>>,
    }

    impl DepthControl for Calls {
        fn set_twenty(&self, ids: &[InstrumentId]) {
            self.twenty.lock().unwrap().push(ids.iter().map(|i| i.0.clone()).collect());
        }
        fn set_full(&self, id: Option<&InstrumentId>) {
            self.full.lock().unwrap().push(id.map(|i| i.0.clone()));
        }
    }

    fn instrument(market: &str, id: &str, tick: f64) -> Instrument {
        Instrument { id: InstrumentId::from(id), market: market.into(), segment: Segment::NseEq, ticker: market.into(), isin: None, tick, lot: 1, limits: None }
    }

    pub struct Rig {
        pub book: Arc<DepthBook>,
        pub calls: Arc<Calls>,
        pub now: Arc<AtomicI64>,
        pub shortlist: Arc<Mutex<Vec<String>>>,
        pub dir: PathBuf,
    }

    pub fn rig(now: i64) -> Rig {
        let fake = FakeBroker::new().with_instruments(vec![instrument("index:RELIANCE_NS", "NSE_EQ:2885", 0.1), instrument("index:TCS_NS", "NSE_EQ:11536", 0.1), instrument("index:NIFTY_50_NSEI", "IDX_I:13", 0.05), instrument("index:MACPOWER_NS", "NSE_EQ:4090", 0.1)]);
        let md: Arc<dyn MarketData> = Arc::new(fake);
        let dir = temp_dir();
        let calls = Arc::new(Calls::default());
        let clock = Arc::new(AtomicI64::new(now));
        let c = clock.clone();
        let shortlist = Arc::new(Mutex::new(Vec::new()));
        let s = shortlist.clone();
        let book = DepthBook::new(dir.join("depth"), Some(calls.clone() as Arc<dyn DepthControl>), Some(md), Arc::new(move || s.lock().unwrap().clone()), NseClock::new(), Arc::new(move || c.load(Ordering::SeqCst)));
        Rig { book, calls, now: clock, shortlist, dir }
    }

    fn side(market: &str, depth: Depth, bid: bool, levels: &[(f64, u32)], at_ms: i64) -> DepthEvent {
        DepthEvent::Side { market: market.into(), depth, bid, levels: levels.iter().map(|(p, q)| Level { price: *p, qty: *q, orders: 1 }).collect(), at_ms }
    }

    #[test]
    fn steps_are_round_near_a_basis_point_and_whole_ticks() {
        assert_eq!(heat_step(1283.7, 0.1), 0.2);
        assert_eq!(heat_step(25_000.0, 0.05), 2.5);
        assert_eq!(heat_step(48.3, 0.01), 0.01);
        assert_eq!(heat_step(3_520.0, 0.05), 0.5);
        assert_eq!(heat_step(152.0, 0.05), 0.05, "never finer than the tick");
        assert_eq!(heat_step(0.0, 0.1), 0.0);
    }

    #[test]
    fn recordings_are_never_public_data() {
        for path in ["/depth/RELIANCE_NS/20261214.heat", "/depth/settings.json", "depth/RELIANCE_NS/20261214.heat"] {
            assert!(!crate::api::public_data_path(path), "{path}");
        }
    }

    #[test]
    fn symbols_are_nse_stocks_and_safe_folder_names() {
        assert_eq!(symbol_of("index:RELIANCE_NS"), Some("RELIANCE_NS"));
        assert_eq!(symbol_of("index:M_M_NS"), Some("M_M_NS"));
        for bad in ["index:NIFTY_50_NSEI", "binance-perp:BTCUSDT", "index:../X_NS", "index:_NS", "RELIANCE_NS", "index:reliance_ns"] {
            assert_eq!(symbol_of(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_book_sums_into_rows_around_its_mid() {
        let l = |p: f64, q: u32| Level { price: p, qty: q, orders: 1 };
        // 1283.7 would floor a row low in plain floating point (1283.7 / 0.1 = 12836.99…).
        let (c, mid) = column(9, &[l(1283.7, 500), l(1283.6, 300), l(1270.0, 9_000)], &[l(1283.8, 200), l(1284.0, 50)], 0.1).unwrap();
        assert!((mid - 1283.75).abs() < 1e-9);
        assert_eq!((c.k, c.base), (9, 12_837 - 128));
        assert!((heat::size_of(c.q[MID]) - 500.0).abs() < 12.0, "the best bid in the mid row");
        assert!((c.sides(MID).0 - 500.0).abs() < 12.0, "all of it bids");
        assert!((heat::size_of(c.q[MID + 1]) - 200.0).abs() < 5.0);
        assert!((heat::size_of(c.q[MID - 1]) - 300.0).abs() < 7.0);
        assert_eq!(c.q[MID - 128 + 1], 0);
        assert!(c.q[0] == 0, "1270 is 137 rows down: out of the column");
        assert!(column(1, &[], &[l(1.0, 1)], 0.1).is_none());
    }

    #[test]
    fn the_200_level_book_wins_while_fresh() {
        let r = rig(at(10, 0, 0));
        let now = at(10, 0, 0);
        r.book.on_event(side("index:RELIANCE_NS", Depth::Twenty, true, &[(1283.6, 100)], now));
        r.book.on_event(side("index:RELIANCE_NS", Depth::Twenty, false, &[(1283.8, 100)], now));
        r.book.sample(now);
        let live = r.book.latest("index:RELIANCE_NS").unwrap();
        assert_eq!((live.depth, live.step), (Depth::Twenty, 0.2));
        r.book.on_event(side("index:RELIANCE_NS", Depth::TwoHundred, true, &[(1283.6, 100), (1283.0, 7_000)], now));
        r.book.on_event(side("index:RELIANCE_NS", Depth::TwoHundred, false, &[(1283.8, 100)], now));
        r.book.sample(now + 3_000);
        assert_eq!(r.book.latest("index:RELIANCE_NS").unwrap().depth, Depth::TwoHundred);
        r.book.sample(now + FRESH_200_MS + 3_000);
        assert_eq!(r.book.latest("index:RELIANCE_NS").unwrap().depth, Depth::Twenty, "stale: back to 20 levels");
        r.book.sample(now + FRESH_20_MS + 3_000);
        assert_eq!(r.book.latest("index:RELIANCE_NS").unwrap().column.k, (now + FRESH_200_MS + 3_000) / SAMPLE_MS, "nothing fresh: no new column");
    }

    #[test]
    fn feeds_follow_charts_and_the_shortlist_in_hours_only() {
        let r = rig(at(10, 0, 0));
        *r.shortlist.lock().unwrap() = vec!["index:TCS_NS".into(), "index:NIFTY_50_NSEI".into(), "binance-perp:BTCUSDT".into()];
        r.book.plan(at(10, 0, 0));
        assert_eq!(r.calls.twenty.lock().unwrap().last().unwrap(), &vec!["NSE_EQ:11536".to_string()], "an index and a coin have no NSE depth");
        assert_eq!(r.calls.full.lock().unwrap().last().unwrap(), &None);
        // A chart opens on RELIANCE: 200 levels for it, 20 too.
        r.book.watch("index:RELIANCE_NS");
        r.book.plan(at(10, 0, 5));
        assert_eq!(r.calls.twenty.lock().unwrap().last().unwrap(), &vec!["NSE_EQ:2885".to_string(), "NSE_EQ:11536".into()]);
        assert_eq!(r.calls.full.lock().unwrap().last().unwrap(), &Some("NSE_EQ:2885".into()));
        // Then one on TCS: the newest takes the 200 levels.
        r.now.store(at(10, 1, 0), Ordering::SeqCst);
        r.book.watch("index:TCS_NS");
        r.book.plan(at(10, 1, 0));
        assert_eq!(r.calls.full.lock().unwrap().last().unwrap(), &Some("NSE_EQ:11536".into()));
        // Both let go: kept five minutes, the last let go first, then gone.
        r.book.unwatch("index:TCS_NS");
        r.now.store(at(10, 2, 0), Ordering::SeqCst);
        r.book.unwatch("index:RELIANCE_NS");
        r.book.plan(at(10, 3, 0));
        assert_eq!(r.calls.full.lock().unwrap().last().unwrap(), &Some("NSE_EQ:2885".into()));
        r.book.plan(at(10, 7, 1));
        assert_eq!(r.calls.full.lock().unwrap().last().unwrap(), &None);
        // Their 20 levels go on to the close, to be recorded: the shortlist's first, then the charts' of earlier.
        assert_eq!(r.calls.twenty.lock().unwrap().last().unwrap(), &vec!["NSE_EQ:11536".to_string(), "NSE_EQ:2885".into()]);
        r.book.plan(at(15, 20, 0));
        assert_eq!(r.calls.twenty.lock().unwrap().last().unwrap(), &vec!["NSE_EQ:11536".to_string(), "NSE_EQ:2885".into()]);
        // After the close: nothing.
        r.book.watch("index:RELIANCE_NS");
        r.book.plan(at(15, 40, 0));
        assert!(r.calls.twenty.lock().unwrap().last().unwrap().is_empty());
        assert_eq!(r.calls.full.lock().unwrap().last().unwrap(), &None);
        // The next day the charts of the day before are forgotten: the shortlist alone.
        r.book.unwatch("index:RELIANCE_NS");
        let next = at(10, 0, 0) + 86_400_000;
        r.now.store(next, Ordering::SeqCst);
        r.book.plan(next);
        assert_eq!(r.calls.twenty.lock().unwrap().last().unwrap(), &vec!["NSE_EQ:11536".to_string()]);
    }

    #[test]
    fn a_book_is_drawn_bids_under_asks() {
        let r = rig(at(10, 0, 0));
        let now = at(10, 0, 0);
        let m = "index:RELIANCE_NS";
        // A RELIANCE-like book with its sides labelled the wrong way round: the "bids" are over the "asks".
        let bids: Vec<(f64, u32)> = (0..20).map(|i| (1284.0 + i as f64 * 0.1, 400 + i * 10)).collect();
        let asks: Vec<(f64, u32)> = (0..20).map(|i| (1283.9 - i as f64 * 0.1, 900 + i * 10)).collect();
        r.book.on_event(side(m, Depth::Twenty, true, &bids, now));
        r.book.on_event(side(m, Depth::Twenty, false, &asks, now));
        r.book.sample(now);
        let live = r.book.latest(m).unwrap();
        assert!((live.mid - 1283.95).abs() < 1e-9, "the mid between the best of each: {}", live.mid);
        // Read the right way round, the rows under the mid hold the 900s, over it the 400s.
        let c = &live.column;
        let near = |r: usize| heat::size_of(c.q[r]);
        assert!((near(MID - 1) - 1_850.0).abs() < 50.0, "1283.9 and 1283.8 under the mid: {}", near(MID - 1));
        assert!((near(MID + 1) - 830.0).abs() < 30.0, "1284.1 and 1284.2 over it: {}", near(MID + 1));
        assert!((c.sides(MID).0 - 1_810.0).abs() < 45.0, "the mid row's 1283.8 and 1283.9 are bids: {:?}", c.sides(MID));
        // A stale ask side the price has since gone through: its asks under the newest bids are gone.
        let r = rig(now);
        r.book.on_event(side(m, Depth::Twenty, false, &[(1280.0, 100), (1280.2, 100), (1284.4, 700)], now - 20_000));
        r.book.on_event(side(m, Depth::Twenty, true, &[(1284.0, 500), (1283.8, 300)], now));
        r.book.sample(now);
        let live = r.book.latest(m).unwrap();
        assert!((live.mid - 1284.2).abs() < 1e-9, "the mid from the best bid and the ask left: {}", live.mid);
        let held: Vec<usize> = (0..ROWS).filter(|&r| live.column.q[r] > 0).collect();
        assert_eq!(held.len(), 3, "1283.8, 1284.0 and 1284.4 alone: {held:?}");
        // And the newer ask side trims stale bids the same way.
        r.book.on_event(side(m, Depth::Twenty, false, &[(1283.9, 100)], now + 1_000));
        r.book.sample(now + 3_000);
        let live = r.book.latest(m).unwrap();
        assert!((live.mid - (1283.8 + 1283.9) / 2.0).abs() < 1e-9, "{}", live.mid);
    }

    /// MACPOWER on 2026-12-15 as Dhan's app showed it (best five a side, and
    /// NSE's totals 4,221 bought / 6,352 sold), the rest of each side made up:
    /// bids from the price down to ₹2,400; asks a few near the price and the
    /// bulk of them far above it, past the column's rows.
    fn macpower(heavy_near_asks: bool) -> [Vec<(f64, u32)>; 2] {
        let mut bids = vec![(2456.9, 1), (2456.8, 2), (2456.1, 4), (2455.4, 3), (2455.3, 2)];
        let mut asks = vec![(2461.0, 1), (2461.2, 1), (2461.7, 2), (2461.9, 4), (2462.0, 10)];
        // 4,209 more bids, ₹2,455 down to ₹2,400: 4,221 in all.
        let more: Vec<(f64, u32)> = (0..61).map(|i| (2455.0 - i as f64 * 0.9, if i == 6 { 849 } else { 56 })).collect();
        bids.extend(more);
        if heavy_near_asks {
            // Sellers' walls near the price: 6,334 more within ₹2,462–2,490.
            asks.extend((0..28).map(|i| (2462.5 + i as f64, if i == 10 { 984 } else { 198 })));
            asks.push((2490.5, 4));
        } else {
            // A few sellers near the price, the rest at ₹2,520 and up: 6,352 in all.
            asks.extend((0..20).map(|i| (2463.0 + i as f64 * 1.5, 40)));
            asks.extend((0..20).map(|i| (2520.0 + i as f64 * 4.0, 276)));
            asks.push((2600.0, 14));
        }
        [bids, asks]
    }

    /// Shares in a column's rows under the price's row, over it, and in it (bids, asks).
    fn sides_of(c: &Column) -> (f64, f64) {
        (0..ROWS).map(|r| c.sides(r)).fold((0.0, 0.0), |(b, a), (rb, ra)| (b + rb, a + ra))
    }

    #[test]
    fn macpowers_book_is_drawn_the_right_way_up_and_centred() {
        for heavy_near_asks in [false, true] {
            let r = rig(at(15, 0, 0));
            let now = at(15, 0, 0);
            let m = "index:MACPOWER_NS";
            let [bids, asks] = macpower(heavy_near_asks);
            assert_eq!((bids.iter().map(|l| l.1).sum::<u32>(), asks.iter().map(|l| l.1).sum::<u32>()), (4_221, 6_352));
            r.book.on_event(side(m, Depth::TwoHundred, true, &bids, now));
            r.book.on_event(side(m, Depth::TwoHundred, false, &asks, now));
            r.book.sample(now);
            let live = r.book.latest(m).unwrap();
            let (c, step) = (&live.column, live.step);
            // ₹2,459: a basis point is ₹0.246, a whole number of ₹0.10 ticks near it is ₹0.30.
            assert_eq!(step, 0.3);
            // The window is centred on the mid (₹2,458.95), the price's row its middle one: ±₹38.4.
            assert!((live.mid - 2458.95).abs() < 1e-9);
            assert_eq!(c.base + MID as i64, row(live.mid, step));
            let l = &live.ladder;
            assert!((l.low - (live.mid - 38.4)).abs() <= step && (l.high - (live.mid + 38.4)).abs() <= step, "{} to {}", l.low, l.high);
            // Every ask over the price's row, every bid under it: nothing upside down.
            let row_in = |p: f64| (row(p, step) - c.base) as usize;
            for (p, _) in asks.iter().filter(|(p, _)| *p < l.high) {
                assert!(row_in(*p) > MID && c.sides(row_in(*p)).1 > 0.0 && c.sides(row_in(*p)).0 == 0.0, "the ask at {p}");
            }
            for (p, _) in bids.iter().filter(|(p, _)| *p >= l.low) {
                assert!(row_in(*p) < MID && c.sides(row_in(*p)).0 > 0.0, "the bid at {p}");
            }
            // The spread is empty: ₹4.10 between the best bid and the best ask, 13 rows of nothing.
            assert!((row_in(2456.9) + 1..row_in(2461.0)).all(|r| c.q[r] == 0));
            assert_eq!(row_in(2461.0) - row_in(2456.9), 14);
            // The ladder is Dhan's window: best first, with the sides' totals.
            assert_eq!(l.bids.iter().take(5).map(|v| (v.price, v.qty)).collect::<Vec<_>>(), bids[..5].to_vec());
            assert_eq!(l.asks.iter().take(5).map(|v| (v.price, v.qty)).collect::<Vec<_>>(), asks[..5].to_vec());
            assert_eq!((l.bid_total, l.ask_total, l.bid_levels, l.ask_levels), (4_221, 6_352, bids.len(), asks.len()));
            // The rows hold each side's shares within them, as the profile sums them out from the price.
            let drawn = |side: &[(f64, u32)]| side.iter().filter(|(p, _)| *p >= l.low && *p < l.high).map(|v| u64::from(v.1)).sum::<u64>();
            assert_eq!((l.bid_drawn, l.ask_drawn), (drawn(&bids), drawn(&asks)));
            let (b, a) = sides_of(c);
            assert!((b / l.bid_drawn as f64 - 1.0).abs() < 0.03 && (a / l.ask_drawn as f64 - 1.0).abs() < 0.03, "{b} {a} against {l:?}");
            if heavy_near_asks {
                assert!(a > b * 1.4, "sellers heavier near the price: drawn heavier above ({a} against {b})");
            } else {
                // What the owner saw: NSE's sellers outweigh its buyers, but most of them rest past ₹2,497, off the rows;
                // within them the bids outweigh the asks and the profile's lower half is the longer.
                assert!(l.ask_total > l.bid_total && b > a * 2.0, "drawn {b} bids against {a} asks");
                assert!(l.ask_deepest >= 2_600.0 && l.ask_deepest > l.high);
            }
            // The frame and the ladder carry the totals; NSE's own when the main feed told them.
            let f = r.book.frame(m, "MACPOWER_NS", &mut None).unwrap();
            assert_eq!(f["d"]["tot"], json!([4_221, 6_352]));
            assert_eq!(f["d"]["drawn"], json!([l.bid_drawn, l.ask_drawn]));
            assert_eq!(f["d"]["x"], Value::Null);
            assert_eq!(r.book.ladder(m).unwrap()["exchange"], Value::Null);
            r.book.set_exchange_totals(Arc::new(move |mk: &str| (mk == "index:MACPOWER_NS").then_some(([4_221, 6_352], now))));
            let lad = r.book.ladder(m).unwrap();
            assert_eq!(lad["exchange"], json!({ "buy": 4_221, "sell": 6_352, "time": now }));
            assert_eq!(r.book.frame(m, "MACPOWER_NS", &mut None).unwrap()["d"]["x"], json!([4_221, 6_352]));
            assert_eq!((lad["ladder"]["bids"][0]["price"].as_f64(), lad["ladder"]["asks"][0]["qty"].as_u64(), lad["levels"].as_str()), (Some(2456.9), Some(1), Some("200")));
        }
    }

    #[test]
    fn an_auctions_crossed_book_is_kept_as_sent() {
        // 09:05, the pre-open: buyers over sellers is the auction, not sides labelled the wrong way round.
        let now = at(9, 5, 0);
        let r = rig(now);
        let m = "index:RELIANCE_NS";
        r.book.on_event(side(m, Depth::Twenty, true, &[(1290.0, 500), (1289.0, 100)], now));
        r.book.on_event(side(m, Depth::Twenty, false, &[(1280.0, 300), (1281.0, 50)], now - 1_000));
        r.book.sample(now);
        let live = r.book.latest(m).unwrap();
        assert_eq!((live.ladder.bids[0].price, live.ladder.asks[0].price), (1290.0, 1280.0));
        assert_eq!((live.ladder.bid_total, live.ladder.ask_total), (600, 350), "nothing swapped, nothing trimmed");
        // At 10:00 the same book is read the other way round.
        let r = rig(at(10, 0, 0));
        r.book.on_event(side(m, Depth::Twenty, true, &[(1290.0, 500), (1289.0, 100)], at(10, 0, 0)));
        r.book.on_event(side(m, Depth::Twenty, false, &[(1280.0, 300), (1281.0, 50)], at(10, 0, 0)));
        r.book.sample(at(10, 0, 0));
        assert_eq!(r.book.latest(m).unwrap().ladder.bids[0].price, 1281.0);
    }

    /// The `d` frame's rows, read as the page reads them (web/src/lib/nse-depth.ts `readColumn`):
    /// the price each lands at on the chart is the price the book had there.
    #[test]
    fn frames_put_each_level_at_its_price() {
        let r = rig(at(10, 0, 0));
        let now = at(10, 0, 0);
        let m = "index:RELIANCE_NS";
        let bids: Vec<(f64, u32)> = (0..20).map(|i| (1283.6 - i as f64 * 0.1, 100 * (i + 1))).collect();
        let asks: Vec<(f64, u32)> = (0..20).map(|i| (1283.8 + i as f64 * 0.1, 50 * (i + 1))).collect();
        r.book.on_event(side(m, Depth::Twenty, true, &bids, now));
        r.book.on_event(side(m, Depth::Twenty, false, &asks, now));
        r.book.sample(now);
        let f = r.book.frame(m, "RELIANCE_NS", &mut None).unwrap();
        let d = &f["d"];
        let (step, base, o) = (d["step"].as_f64().unwrap(), d["base"].as_i64().unwrap(), d["o"].as_i64().unwrap());
        let q: Vec<u32> = d["q"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u32).collect();
        // Each row's shares against the levels whose prices fall in it.
        for (i, v) in q.iter().enumerate() {
            let lo = (base + o + i as i64) as f64 * step;
            let want: u32 = bids.iter().chain(&asks).filter(|(p, _)| *p >= lo - 1e-9 && *p < lo + step - 1e-9).map(|l| l.1).sum();
            let got = heat::size_of(*v);
            assert!((got - f64::from(want)).abs() <= f64::from(want) * 0.025 + 1e-9, "row at {lo}: {got} for {want}");
        }
        // Nothing in the spread: the best bid's row and the best ask's are next to each other.
        let row_of = |p: f64| ((p / step + 1e-7).floor() as i64 - base - o) as usize;
        assert_eq!(row_of(1283.8) - row_of(1283.6), 1);
        assert!(q[row_of(1283.6)] > 0 && q[row_of(1283.8)] > 0);
    }

    #[test]
    fn columns_are_recorded_by_day_read_back_and_pruned() {
        let r = rig(at(10, 0, 0));
        let t0 = at(10, 0, 0);
        for i in 0..40 {
            let now = t0 + i * SAMPLE_MS;
            r.book.on_event(side("index:RELIANCE_NS", Depth::Twenty, true, &[(1283.6, 100 + i as u32), (1283.0, 5_000)], now));
            r.book.on_event(side("index:RELIANCE_NS", Depth::Twenty, false, &[(1283.8, 300)], now));
            r.book.sample(now);
            if i == 19 {
                let blocks = r.book.take_pending();
                r.book.write(blocks);
            }
        }
        // Half written, half pending: the history has both.
        let (step, cols) = r.book.history("index:RELIANCE_NS", t0, t0 + 40 * SAMPLE_MS, SAMPLE_MS).unwrap();
        assert_eq!((step, cols.len()), (0.2, 40));
        assert_eq!(cols[0].k, t0 / SAMPLE_MS);
        let (_, folded) = r.book.history("index:RELIANCE_NS", t0, t0 + 40 * SAMPLE_MS, 60_000).unwrap();
        assert_eq!(folded.len(), 2, "two minutes");
        // Out of hours nothing is recorded, though the chart still gets its column.
        let late = at(16, 0, 0);
        r.book.on_event(side("index:RELIANCE_NS", Depth::Twenty, true, &[(1283.6, 1)], late));
        r.book.on_event(side("index:RELIANCE_NS", Depth::Twenty, false, &[(1283.8, 1)], late));
        r.book.sample(late);
        assert_eq!(r.book.latest("index:RELIANCE_NS").unwrap().column.k, late / SAMPLE_MS);
        let blocks = r.book.take_pending();
        assert_eq!(blocks.iter().map(|b| b.3.len()).sum::<usize>(), 20);
        r.book.write(blocks);
        let path = r.dir.join("depth/RELIANCE_NS/20261214.heat");
        let (s, all) = read_day(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!((s, all.len()), (0.2, 40));
        let u = r.book.usage();
        assert_eq!((u.files, u.markets, u.oldest.as_deref(), u.newest.as_deref()), (1, 1, Some("20261214"), Some("20261214")));
        assert!(u.bytes > 12 && u.bytes < 40 * 200, "{} bytes for 40 columns", u.bytes);
        // A torn last block (a crash mid-write) reads as far as it is whole.
        let mut torn = std::fs::read(&path).unwrap();
        torn.extend_from_slice(&[200, 0, 0, 0, 1, 2]);
        assert_eq!(read_day(&torn).unwrap().1.len(), 40);
        // A file from 31 days ago goes at the next prune; the last 30 days stay.
        let old = r.dir.join("depth/RELIANCE_NS/20261113.heat");
        let kept = r.dir.join("depth/RELIANCE_NS/20261114.heat");
        std::fs::copy(&path, &old).unwrap();
        std::fs::copy(&path, &kept).unwrap();
        assert!(r.book.prune(t0) > 0);
        assert!(!old.exists() && kept.exists() && path.exists());
        // A shorter retention, kept across restarts.
        r.book.set_retention(7).unwrap();
        let again = DepthBook::new(r.dir.join("depth"), None, None, Arc::new(Vec::new), NseClock::new(), Arc::new(move || t0));
        assert_eq!(again.retention_days(), 7);
        again.prune(t0);
        assert!(!kept.exists());
        // The step is carried to the next day from the file.
        assert_eq!(last_step(&r.dir.join("depth/RELIANCE_NS")), Some(0.2));
        // Delete now: everything.
        assert!(r.book.delete_all() > 0);
        assert_eq!(r.book.usage(), Usage::default());
    }

    #[test]
    fn live_frames_carry_the_rows_with_size_once_per_column() {
        let r = rig(at(10, 0, 0));
        let now = at(10, 0, 0);
        r.book.on_event(side("index:RELIANCE_NS", Depth::TwoHundred, true, &[(1283.6, 100)], now));
        r.book.on_event(side("index:RELIANCE_NS", Depth::TwoHundred, false, &[(1284.0, 100)], now));
        let mut sent = None;
        assert!(r.book.frame("index:RELIANCE_NS", "RELIANCE_NS", &mut sent).is_none(), "nothing sampled yet");
        r.book.sample(now);
        let f = r.book.frame("index:RELIANCE_NS", "RELIANCE_NS", &mut sent).unwrap();
        let d = &f["d"];
        assert_eq!((d["s"].as_str(), d["T"].as_i64(), d["step"].as_f64(), d["n"].as_str()), (Some("RELIANCE_NS"), Some(now), Some(0.2), Some("200")));
        let (o, q) = (d["o"].as_u64().unwrap() as usize, d["q"].as_array().unwrap());
        assert_eq!(q.len(), 3, "the rows from the best bid's to the best ask's: {f}");
        assert_eq!(o, MID - 1);
        assert!(r.book.frame("index:RELIANCE_NS", "RELIANCE_NS", &mut sent).is_none(), "once per column");
        assert!(r.book.knows("index:RELIANCE_NS") && !r.book.knows("index:NIFTY_50_NSEI") && !r.book.knows("index:INFY_NS"));
    }

    /// A day of a liquid stock's book, as the recorder writes it: the bytes it takes.
    fn a_day_on_disk(levels: usize, rows_per_level: f64) -> u64 {
        let dir = temp_dir().join("size");
        let path = dir.join("day.heat");
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut rnd = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let (step, tick) = (0.2, 0.1 * rows_per_level);
        let mut mid = 1283.75;
        let mut qty: Vec<(u32, u32)> = (0..levels).map(|_| ((50.0 + rnd() * 3_000.0) as u32, (50.0 + rnd() * 3_000.0) as u32)).collect();
        let mut block = Vec::new();
        // 09:00 to 15:35: 7,900 columns.
        for k in 0..7_900i64 {
            if rnd() < 0.3 {
                mid += if rnd() < 0.5 { -tick } else { tick };
            }
            for q in qty.iter_mut() {
                if rnd() < 0.4 {
                    q.0 = (50.0 + rnd() * 3_000.0) as u32;
                }
                if rnd() < 0.4 {
                    q.1 = (50.0 + rnd() * 3_000.0) as u32;
                }
            }
            let bids: Vec<Level> = qty.iter().enumerate().map(|(i, q)| Level { price: mid - tick / 2.0 - i as f64 * tick, qty: q.0, orders: 1 }).collect();
            let asks: Vec<Level> = qty.iter().enumerate().map(|(i, q)| Level { price: mid + tick / 2.0 + i as f64 * tick, qty: q.1, orders: 1 }).collect();
            block.push(column(k, &bids, &asks, step).unwrap().0);
            if block.len() == 100 {
                append(&path, step, &std::mem::take(&mut block)).unwrap();
            }
        }
        append(&path, step, &block).unwrap();
        let len = std::fs::metadata(&path).unwrap().len();
        assert_eq!(read_day(&std::fs::read(&path).unwrap()).unwrap().1.len(), 7_900);
        let _ = std::fs::remove_dir_all(dir);
        len
    }

    #[test]
    fn a_day_of_columns_takes_well_under_a_megabyte() {
        let twenty = a_day_on_disk(20, 1.0);
        let full = a_day_on_disk(200, 1.0);
        println!("a day on disk: 20 levels {twenty} bytes, 200 levels {full} bytes");
        assert!(twenty < 1_000_000, "{twenty}");
        assert!(full < 2_500_000, "{full}");
    }
}
