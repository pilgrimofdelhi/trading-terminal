//! The overnight intraday history download: the turnover universe's 5m bars,
//! resumable, within the broker's allowance (docs/phase-a/design.md, (c)
//! History, (d), WP11).
//!
//! What is fetched:
//! - 5m bars, a year back, of NSE's busiest `universe` stocks by their last 20
//!   sessions' turnover (`TRADOOR_INTRADAY_UNIVERSE`, 1,500 by default) and of
//!   NSE's indices the adapter can resolve;
//! - 1m bars, 90 days back, of the focus set (`set_focus`: the shortlist and
//!   positions), nightly;
//! - 1m bars of a market asked for on demand (`request_1m`), at once, market
//!   hours or not: a small queue, each market in it once.
//!
//! When: nightly from 16:30 IST on a trading day, and at start when the last
//! completed day is not in yet. While the market is open (09:00 to 15:35 IST on
//! a trading day) runs go on at a gentler pace, unless
//! TRADOOR_BACKFILL_IN_MARKET_HOURS is off: then only the on-demand queue does. Only completed days are
//! asked for; today's bars are LiveHub's until the night's run replaces them
//! (`Intraday::write`: a bar written again replaces the kept one).
//!
//! How: each market and base keeps a cursor, the span of days fetched, in
//! `{data}/intraday/backfill.json` (written whole, then renamed into place).
//! A run goes in rounds, one request a market a round, newest window first:
//! a known market tops up from its last stored day, a new one walks back from
//! the last completed day in windows of the broker's widest request (90 days
//! for Dhan) to its depth. So the recent days of every market are in before
//! anyone's older ones. One request at a time: the adapter's own limiter
//! (`tradoor-limits`, 2 a second for Dhan) sets the pace.
//!
//! When it goes wrong: a market the adapter cannot resolve is skipped; a
//! refused request is recorded on its cursor and not asked again for a while
//! (an hour, doubling to a week); a rate limit is waited out as the broker
//! says; a network error is retried thrice. A refused token stops everything
//! until the token changes (or half an hour has passed), so a dead token is
//! not hammered.

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use tradoor_brokers::{BrokerError, Instrument, Interval, IstDate, MarketData, NseClock, TokenInfo};
use tradoor_core::time::{DAY, HOUR, MINUTE};

use crate::brokers::Brokers;
use crate::indices::Indices;
use crate::intraday::{self, Intraday};

/// Stocks kept in intraday history by default (`TRADOOR_INTRADAY_UNIVERSE`).
pub const DEFAULT_UNIVERSE: usize = 1500;
/// Sessions the universe's turnover is averaged over.
const TURNOVER_DAYS: usize = 20;
/// How far back 5m bars are kept, in calendar days.
const DEPTH_5M: i64 = 365;
/// How far back 1m bars are kept for the focus set and on demand.
const DEPTH_1M: i64 = 90;
/// The nightly run starts at 16:30 IST, minutes after midnight.
const NIGHTLY_MIN: u32 = 16 * 60 + 30;
/// No run from the pre-open (09:00), or this long before the open, on a trading day…
const GATE_BEFORE_OPEN_MIN: u32 = 15;
/// …through five minutes past the close.
const GATE_AFTER_CLOSE_MIN: u32 = 5;
/// Extra wait before each request of a run while the market is open.
const MARKET_HOURS_GAP_MS: u64 = 1_000;
/// The cursors are written at most this often while a run goes, and at its end.
const SAVE_EVERY_MS: i64 = 15_000;
/// A token refused is tried again after this long even if it did not change.
const AUTH_RETRY_MS: i64 = 30 * MINUTE;
/// Seconds a request takes, for an estimate before any was timed (2 a second).
const SECS_PER_REQUEST: f64 = 0.5;
/// Rate limits waited out in a row before a request counts as failed.
const MAX_RATE_WAITS: u32 = 10;
/// Network errors retried before a request counts as failed.
const MAX_NETWORK_RETRIES: u32 = 3;

/// How the backfill is getting on: `/api/broker/status`'s `backfill`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackfillProgress {
    /// A run is going (the on-demand queue aside).
    pub running: bool,
    pub phase: Phase,
    /// Requests made in this run, and those it needs in all.
    pub done: usize,
    pub total: usize,
    /// The market and base asked for now: `RELIANCE_NS 5m`.
    pub current: Option<String>,
    /// Requests refused in this run.
    pub errors: usize,
    /// Markets left out of this run: the broker does not list them.
    pub skipped: usize,
    /// Markets waiting in the on-demand 1m queue.
    pub queued: usize,
    /// When the last run finished, epoch ms.
    pub last_run: Option<i64>,
    /// When the next is due, epoch ms.
    pub next_run: Option<i64>,
    /// Seconds this run has left, as it goes.
    pub eta_sec: Option<u64>,
}

/// What the backfill is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    /// Up to date; the next run waits for its time.
    #[default]
    Idle,
    /// No broker serving history is up.
    NoBroker,
    /// The universe or the broker's instrument list is not in yet.
    WaitingForInstruments,
    /// Behind, but the market is open: from its close on.
    MarketHours,
    Running,
    /// The token was refused: waiting for a new one.
    WaitingForToken,
}

/// The span of days fetched of one market and base, and its last failure.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Cursor {
    /// `[from, to)`, epoch ms at IST midnights: every completed day in it is stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    span: Option<(i64, i64)>,
    #[serde(default, skip_serializing_if = "is_zero")]
    errors: u32,
    /// Not asked again before this, after a failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retry_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_error: Option<String>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// `backfill.json`.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    /// When the last run finished.
    #[serde(default)]
    last_run: Option<i64>,
    /// The end of the days that run covered: IST midnight after its last completed day.
    #[serde(default)]
    covered_to: Option<i64>,
    /// By `SYMBOL/5m`.
    #[serde(default)]
    cursors: BTreeMap<String, Cursor>,
    #[serde(skip)]
    dirty: bool,
    #[serde(skip)]
    saved_at: i64,
}

/// How a run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Everything due was asked for.
    Done,
    /// The market opened (or a test's request budget ran out): resumed later.
    Stopped,
    /// The token was refused.
    Auth,
    /// Nothing to fetch yet: no universe, or the broker resolves none of it.
    NoInstruments,
    /// The broker serves no history.
    NoHistory,
}

/// One market and base to keep.
struct Job {
    key: String,
    symbol: String,
    base: Interval,
    depth_days: i64,
    instrument: Instrument,
}

type Now = Box<dyn Fn() -> i64 + Send + Sync>;
type AdapterSource = Box<dyn Fn() -> Option<Arc<dyn MarketData>> + Send + Sync>;
type UniverseSource = Box<dyn Fn() -> Vec<String> + Send + Sync>;

pub struct Backfill {
    path: PathBuf,
    series: PathBuf,
    intraday: Arc<Intraday>,
    clock: NseClock,
    now: Now,
    adapter: AdapterSource,
    /// Symbols (`RELIANCE_NS`, `NIFTY_50_NSEI`), stocks busiest first.
    universe: UniverseSource,
    state: Mutex<State>,
    progress: Mutex<BackfillProgress>,
    focus: Mutex<Vec<String>>,
    queue: Mutex<VecDeque<String>>,
    wake: Notify,
    /// Requests a run may make before it stops (tests).
    limit: Option<usize>,
    /// Whether runs go on while the market is open, at a gentler pace
    /// (`TRADOOR_BACKFILL_IN_MARKET_HOURS`, on unless `false`/`0`/`no`/`off`).
    in_hours: bool,
}

static HANDLE: OnceLock<Arc<Backfill>> = OnceLock::new();

/// Starts the nightly backfill when a broker is set up; nothing otherwise. It
/// waits for the broker's adapter (`Brokers::market_data`) and the universe.
pub fn start(brokers: &Arc<Brokers>, intraday: &Arc<Intraday>, indices: &Arc<Indices>, data_dir: &Path, universe: usize) -> Option<Arc<Backfill>> {
    brokers.dhan.as_ref()?;
    let clock = NseClock::load(data_dir).unwrap_or_else(|e| {
        tracing::warn!(error = %e, "NSE's session overrides; the built-in calendar it is");
        NseClock::new()
    });
    let (b, ix) = (brokers.clone(), indices.clone());
    let backfill = Backfill::new(data_dir, intraday.clone(), clock, Box::new(move || b.market_data()), Box::new(move || universe_of(&ix, universe)), Box::new(tradoor_brokers::now_ms));
    if HANDLE.set(backfill.clone()).is_err() {
        tracing::warn!("intraday backfill started twice");
        return None;
    }
    tokio::spawn(backfill.clone().run());
    Some(backfill)
}

/// The backfill started, for the shortlist, positions and charts to feed.
#[allow(dead_code)] // fed from the shortlist and charts on
pub fn handle() -> Option<Arc<Backfill>> {
    HANDLE.get().cloned()
}

/// The backfill's progress, when one was started: for `/api/broker/status`.
#[allow(dead_code)] // shown by brokers.rs from WP9 on
pub fn progress() -> Option<BackfillProgress> {
    HANDLE.get().map(|b| b.progress())
}

/// NSE's top `n` stocks by 20-session turnover, then NSE's indices.
fn universe_of(indices: &Indices, n: usize) -> Vec<String> {
    use crate::bhavcopy::Exch;
    let mut out: Vec<String> = Vec::new();
    if let Some(nse) = indices.exchange(Exch::Nse) {
        let by_ticker = nse.maps().2;
        out.extend(nse.tickers_by_turnover(TURNOVER_DAYS).into_iter().filter_map(|t| by_ticker.get(&t).cloned()).take(n));
    }
    if let Some(ix) = indices.exchange(Exch::NseIndex) {
        out.extend(ix.products().into_iter().map(|p| p.symbol).filter(|s| s.ends_with("_NSEI")));
    }
    out
}

/// A market as stored (`RELIANCE_NS`) from either spelling (`index:RELIANCE_NS`),
/// when it is one kept in intraday history.
fn symbol_of(market: &str) -> Option<String> {
    let s = market.strip_prefix("index:").unwrap_or(market).trim();
    intraday::serves(s).then(|| s.to_string())
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The next window `[from, to)` to ask for, given the span fetched, the end of
/// the completed days and the oldest wanted: a top-up from the span's end, else
/// the window before its start; the newest window when there is no span or it
/// ends more than a window ago (the gap is fetched again from scratch).
fn next_window(span: Option<(i64, i64)>, end: i64, target: i64, chunk: i64) -> Option<(i64, i64)> {
    if target >= end {
        return None;
    }
    match span {
        Some((_, hi)) if hi < end && end - hi <= chunk => Some((hi.max(target), end)),
        Some((lo, hi)) if hi >= end => (lo > target).then(|| ((lo - chunk).max(target), lo)),
        _ => Some(((end - chunk).max(target), end)),
    }
}

/// The span after `[from, to)` is fetched.
fn merged(span: Option<(i64, i64)>, from: i64, to: i64) -> (i64, i64) {
    match span {
        Some((lo, hi)) if from <= hi && to >= lo => (lo.min(from), hi.max(to)),
        _ => (from, to),
    }
}

/// Requests a cursor needs.
fn remaining(mut span: Option<(i64, i64)>, end: i64, target: i64, chunk: i64) -> usize {
    let mut n = 0;
    while let Some((from, to)) = next_window(span, end, target, chunk) {
        n += 1;
        span = Some(merged(span, from, to));
        if n > 10_000 {
            break;
        }
    }
    n
}

/// How long a cursor rests after `errors` failures: an hour, doubling, a week at most.
fn backoff(errors: u32) -> i64 {
    (HOUR << errors.saturating_sub(1).min(8)).min(7 * DAY)
}

/// Bytes under `dir`, all the way down.
fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            Ok(_) => e.metadata().map_or(0, |m| m.len()),
            Err(_) => 0,
        })
        .sum()
}

impl Backfill {
    /// A backfill keeping its cursors under `{data_dir}/intraday/`, reading the
    /// adapter, the universe and the time from the closures given.
    fn new(data_dir: &Path, intraday: Arc<Intraday>, clock: NseClock, adapter: AdapterSource, universe: UniverseSource, now: Now) -> Arc<Self> {
        let path = data_dir.join("intraday").join("backfill.json");
        let state = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                tracing::warn!(error = %e, path = %path.display(), "intraday backfill cursors unreadable: starting over");
                State::default()
            }),
            Err(_) => State::default(),
        };
        let progress = BackfillProgress { last_run: state.last_run, ..Default::default() };
        Arc::new(Self {
            path,
            series: data_dir.join("series").join("index"),
            intraday,
            clock,
            now,
            adapter,
            universe,
            state: Mutex::new(state),
            progress: Mutex::new(progress),
            focus: Mutex::new(Vec::new()),
            queue: Mutex::new(VecDeque::new()),
            wake: Notify::new(),
            limit: None,
            in_hours: !matches!(std::env::var("TRADOOR_BACKFILL_IN_MARKET_HOURS").unwrap_or_default().trim().to_ascii_lowercase().as_str(), "false" | "0" | "no" | "off"),
        })
    }

    /// How the backfill is getting on.
    pub fn progress(&self) -> BackfillProgress {
        let mut p = lock(&self.progress).clone();
        p.queued = lock(&self.queue).len();
        p
    }

    /// The markets whose 1m bars are kept 90 days back, from the next run on
    /// (the shortlist and positions): replaces the last set. Either spelling,
    /// `index:RELIANCE_NS` or `RELIANCE_NS`; others are left out.
    #[allow(dead_code)] // fed from the shortlist and positions on
    pub fn set_focus(&self, markets: &[String]) {
        let mut seen = HashSet::new();
        *lock(&self.focus) = markets.iter().filter_map(|m| symbol_of(m)).filter(|s| seen.insert(s.clone())).collect();
    }

    /// Fetches a market's 1m bars, 90 days back, as soon as may be, market
    /// hours or not. False when it is no market kept here or is queued already.
    #[allow(dead_code)] // asked for by charts on
    pub fn request_1m(&self, market: &str) -> bool {
        let Some(symbol) = symbol_of(market) else { return false };
        {
            let mut q = lock(&self.queue);
            if q.contains(&symbol) {
                return false;
            }
            q.push_back(symbol);
        }
        self.wake.notify_one();
        true
    }

    /// Whether a run may go at `now`: always when runs go on in market hours,
    /// else not from 09:00 to five past the close on a trading day.
    pub(crate) fn allowed(&self, now: i64) -> bool {
        self.in_hours || !self.market_hours(now)
    }

    /// Whether `now` is from 09:00 to five past the close on a trading day.
    pub(crate) fn market_hours(&self, now: i64) -> bool {
        !self.outside_hours(now)
    }

    fn outside_hours(&self, now: i64) -> bool {
        let date = IstDate::of_ms(now);
        let Some(h) = self.clock.hours(date) else { return true };
        let from = h.pre_open.map_or(h.open.0, |p| p.0).min(h.open.0.saturating_sub(GATE_BEFORE_OPEN_MIN));
        let to = h.close.0 + GATE_AFTER_CLOSE_MIN;
        !(from..to).contains(&NseClock::ist_minute(now))
    }

    /// When a run may start on `date`, minutes after IST midnight: 16:30, or an
    /// hour after a late special session's close.
    fn nightly_min(&self, date: IstDate) -> u32 {
        self.clock.hours(date).map_or(NIGHTLY_MIN, |h| NIGHTLY_MIN.max(h.close.0 + 60))
    }

    /// The IST midnight after the last completed trading day at `now`: today
    /// from its nightly time on, else the trading day before.
    pub(crate) fn end_at(&self, now: i64) -> i64 {
        let today = IstDate::of_ms(now);
        let last = if self.clock.is_trading_day(today) && NseClock::ist_minute(now) >= self.nightly_min(today) { Some(today) } else { self.clock.prev_trading_day(today) };
        last.unwrap_or(today.add_days(-1)).add_days(1).at_minute(0)
    }

    /// Whether the last completed day is not in yet.
    pub(crate) fn behind(&self, now: i64) -> bool {
        lock(&self.state).covered_to.is_none_or(|c| c < self.end_at(now))
    }

    /// When the next run is due: now when behind and allowed, the close when
    /// behind in market hours, else the next trading day's nightly time.
    pub(crate) fn next_run(&self, now: i64) -> i64 {
        let today = IstDate::of_ms(now);
        if self.behind(now) {
            if self.allowed(now) {
                return now;
            }
            return self.clock.hours(today).map_or(now, |h| today.at_minute(h.close.0 + GATE_AFTER_CLOSE_MIN));
        }
        (0..30).map(|i| today.add_days(i)).filter(|&d| self.clock.is_trading_day(d)).map(|d| d.at_minute(self.nightly_min(d))).find(|&t| t > now).unwrap_or(now + DAY)
    }

    fn set_phase(&self, phase: Phase) {
        let next = self.next_run((self.now)());
        let mut p = lock(&self.progress);
        p.phase = phase;
        p.next_run = Some(next);
    }

    fn save(&self) {
        let bytes = {
            let mut s = lock(&self.state);
            s.dirty = false;
            s.saved_at = (self.now)();
            serde_json::to_vec(&*s)
        };
        let write = || -> anyhow::Result<()> {
            let bytes = bytes?;
            if let Some(dir) = self.path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let tmp = self.path.with_extension("json.tmp");
            std::fs::write(&tmp, bytes)?;
            std::fs::rename(&tmp, &self.path)?;
            Ok(())
        };
        if let Err(e) = write() {
            tracing::warn!(error = format!("{e:#}"), path = %self.path.display(), "writing the intraday backfill cursors");
        }
    }

    fn maybe_save(&self, now: i64) {
        let due = {
            let s = lock(&self.state);
            s.dirty && now - s.saved_at >= SAVE_EVERY_MS
        };
        if due {
            self.save();
        }
    }

    fn cursor(&self, key: &str) -> Cursor {
        lock(&self.state).cursors.get(key).cloned().unwrap_or_default()
    }

    fn record_ok(&self, key: &str, from: i64, to: i64) {
        let mut s = lock(&self.state);
        let c = s.cursors.entry(key.to_string()).or_default();
        c.span = Some(merged(c.span, from, to));
        c.errors = 0;
        c.retry_at = None;
        c.last_error = None;
        s.dirty = true;
    }

    fn record_err(&self, key: &str, error: String, now: i64) {
        let mut s = lock(&self.state);
        let c = s.cursors.entry(key.to_string()).or_default();
        c.errors = c.errors.saturating_add(1);
        c.retry_at = Some(now + backoff(c.errors));
        c.last_error = Some(error.chars().take(200).collect());
        s.dirty = true;
    }

    /// Whether any trading day falls in `[from, to)`.
    fn has_session(&self, from: i64, to: i64) -> bool {
        let (first, last) = (IstDate::of_ms(from), IstDate::of_ms(to - 1));
        (first.0..=last.0).any(|d| self.clock.is_trading_day(IstDate(d)))
    }

    fn job(md: &dyn MarketData, symbol: &str, base: Interval, depth_days: i64) -> Option<Job> {
        let instrument = md.resolve(&format!("index:{symbol}"))?;
        Some(Job { key: format!("{symbol}/{}", base.as_str()), symbol: symbol.to_string(), base, depth_days, instrument })
    }

    /// One window of one job, waited out through rate limits and retried
    /// through network errors. The bars kept, or why not.
    async fn fetch(&self, md: &dyn MarketData, job: &Job, from: i64, to: i64) -> Result<usize, BrokerError> {
        let (mut waits, mut retries) = (0, 0);
        loop {
            match md.history(&job.instrument, job.base, from, to).await {
                Ok(bars) => {
                    // Off the async threads: a month's file is read, merged and written.
                    let (intraday, symbol, base) = (self.intraday.clone(), job.symbol.clone(), job.base);
                    let kept = tokio::task::spawn_blocking(move || {
                        let n = intraday.write(&symbol, base, &bars)?;
                        // A REST day LiveHub saw open tells whether REST's 09:15 bar holds the pre-open.
                        if base == Interval::M5 {
                            intraday.calibrate(&symbol, &bars);
                        }
                        anyhow::Ok(n)
                    })
                    .await
                    .unwrap_or_else(|e| Err(anyhow::anyhow!("writing task: {e}")));
                    return match kept {
                        Ok(n) => {
                            self.record_ok(&job.key, from, to);
                            Ok(n)
                        }
                        Err(e) => {
                            tracing::warn!(error = format!("{e:#}"), symbol = job.symbol, base = job.base.as_str(), "keeping backfilled bars");
                            let e = BrokerError::Config(format!("{e:#}"));
                            self.record_err(&job.key, e.to_string(), (self.now)());
                            Err(e)
                        }
                    };
                }
                Err(e @ BrokerError::Auth { .. }) => return Err(e),
                Err(BrokerError::RateLimited { retry_ms }) if waits < MAX_RATE_WAITS => {
                    waits += 1;
                    tracing::debug!(retry_ms, symbol = job.symbol, "intraday backfill rate limited");
                    tokio::time::sleep(Duration::from_millis(retry_ms.max(50))).await;
                }
                Err(e) if e.is_transient() && retries < MAX_NETWORK_RETRIES => {
                    retries += 1;
                    tokio::time::sleep(Duration::from_secs(2 << retries)).await;
                }
                Err(e) => {
                    tracing::debug!(error = %e, symbol = job.symbol, base = job.base.as_str(), "intraday backfill request refused");
                    self.record_err(&job.key, e.to_string(), (self.now)());
                    return Err(e);
                }
            }
        }
    }

    /// The on-demand 1m queue, all of it. Stops at a refused token, leaving
    /// the market it was on queued.
    pub(crate) async fn serve_queue(&self, md: &dyn MarketData) -> Outcome {
        let Some(spec) = md.caps().history.clone() else { return Outcome::NoHistory };
        let chunk = i64::from(spec.max_days_per_request.max(1)) * DAY;
        loop {
            let Some(symbol) = lock(&self.queue).front().cloned() else { return Outcome::Done };
            if let Some(job) = spec.serves(Interval::M1).then(|| Self::job(md, &symbol, Interval::M1, DEPTH_1M)).flatten() {
                let end = self.end_at((self.now)());
                let target = end - job.depth_days * DAY;
                for _ in 0..4 {
                    let Some((from, to)) = next_window(self.cursor(&job.key).span, end, target, chunk) else { break };
                    if !self.has_session(from, to) {
                        self.record_ok(&job.key, from, to);
                        continue;
                    }
                    match self.fetch(md, &job, from, to).await {
                        Ok(_) => {}
                        Err(BrokerError::Auth { .. }) => {
                            self.save();
                            return Outcome::Auth;
                        }
                        Err(_) => break,
                    }
                }
                self.save();
            }
            lock(&self.queue).pop_front();
        }
    }

    /// A run: every job's due windows, newest first across the universe.
    pub(crate) async fn pass(&self, md: &dyn MarketData) -> Outcome {
        let started_ms = (self.now)();
        if !self.allowed(started_ms) {
            self.set_phase(Phase::MarketHours);
            return Outcome::Stopped;
        }
        let Some(spec) = md.caps().history.clone() else { return Outcome::NoHistory };
        let chunk = i64::from(spec.max_days_per_request.max(1)) * DAY;
        let depth = |d: i64| if spec.depth_days > 0 { d.min(i64::from(spec.depth_days)) } else { d };
        let end = self.end_at(started_ms);

        let mut seen = HashSet::new();
        let symbols: Vec<String> = (self.universe)().into_iter().filter(|s| intraday::serves(s) && seen.insert(s.clone())).collect();
        let focus = lock(&self.focus).clone();
        let mut jobs = Vec::new();
        let mut skipped = 0;
        if spec.serves(Interval::M5) {
            for s in &symbols {
                match Self::job(md, s, Interval::M5, depth(DEPTH_5M)) {
                    Some(j) => jobs.push(j),
                    None => skipped += 1,
                }
            }
        }
        if spec.serves(Interval::M1) {
            jobs.extend(focus.iter().filter_map(|s| Self::job(md, s, Interval::M1, depth(DEPTH_1M))));
        }
        if jobs.is_empty() {
            self.set_phase(Phase::WaitingForInstruments);
            tracing::info!(universe = symbols.len(), "intraday backfill: nothing the broker resolves yet");
            return Outcome::NoInstruments;
        }
        if skipped > 0 {
            tracing::info!(skipped, "intraday backfill: markets the broker does not list, left out");
        }

        let held = |key: &str| lock(&self.state).cursors.get(key).and_then(|c| c.retry_at).is_some_and(|t| t > started_ms);
        let total: usize = jobs.iter().filter(|j| !held(&j.key)).map(|j| remaining(self.cursor(&j.key).span, end, end - j.depth_days * DAY, chunk)).sum();
        {
            let mut p = lock(&self.progress);
            *p = BackfillProgress { running: true, phase: Phase::Running, total, skipped, last_run: p.last_run, next_run: Some(started_ms), eta_sec: Some((total as f64 * SECS_PER_REQUEST) as u64), ..Default::default() };
        }
        tracing::info!(markets = jobs.len(), requests = total, eta_min = (total as f64 * SECS_PER_REQUEST / 60.0).round() as u64, "intraday backfill starting");

        let clock = Instant::now();
        let (mut done, mut errors, mut bars) = (0usize, 0usize, 0usize);
        let mut failed: HashSet<usize> = HashSet::new();
        let stop = |outcome: Outcome, phase: Phase| {
            self.save();
            let mut p = lock(&self.progress);
            p.running = false;
            p.current = None;
            drop(p);
            self.set_phase(phase);
            outcome
        };
        loop {
            let mut asked = false;
            for (i, job) in jobs.iter().enumerate() {
                if failed.contains(&i) || held(&job.key) {
                    continue;
                }
                let Some((from, to)) = next_window(self.cursor(&job.key).span, end, end - job.depth_days * DAY, chunk) else { continue };
                if !self.has_session(from, to) {
                    self.record_ok(&job.key, from, to);
                    continue;
                }
                // The on-demand queue goes first.
                if self.serve_queue(md).await == Outcome::Auth {
                    return stop(Outcome::Auth, Phase::WaitingForToken);
                }
                let now = (self.now)();
                if !self.allowed(now) {
                    tracing::info!(done, total, "intraday backfill paused for market hours");
                    return stop(Outcome::Stopped, Phase::MarketHours);
                }
                if self.limit.is_some_and(|l| done >= l) {
                    return stop(Outcome::Stopped, Phase::Idle);
                }
                lock(&self.progress).current = Some(format!("{} {}", job.symbol, job.base.as_str()));
                // While the market is open: a request every ~1.5 s at most, leaving the
                // broker's budget to the live side and the on-demand queue.
                if self.market_hours(now) {
                    tokio::time::sleep(std::time::Duration::from_millis(MARKET_HOURS_GAP_MS)).await;
                }
                match self.fetch(md, job, from, to).await {
                    Ok(n) => bars += n,
                    Err(BrokerError::Auth { expired }) => {
                        tracing::warn!(expired, done, "intraday backfill: the broker refused the token; waiting for a new one");
                        return stop(Outcome::Auth, Phase::WaitingForToken);
                    }
                    Err(_) => {
                        errors += 1;
                        failed.insert(i);
                    }
                }
                done += 1;
                asked = true;
                let secs = clock.elapsed().as_secs_f64();
                let left = total.saturating_sub(done);
                let eta = if secs > 0.0 { left as f64 * secs / done as f64 } else { left as f64 * SECS_PER_REQUEST };
                {
                    let mut p = lock(&self.progress);
                    p.done = done;
                    p.errors = errors;
                    p.total = total.max(done);
                    p.eta_sec = Some(eta.round() as u64);
                }
                if done % 250 == 0 {
                    tracing::info!(done, total, errors, eta_min = (eta / 60.0).round() as u64, "intraday backfill");
                }
                self.maybe_save(now);
            }
            if !asked {
                break;
            }
        }

        let finished = (self.now)();
        {
            let mut s = lock(&self.state);
            s.covered_to = Some(end);
            s.last_run = Some(finished);
            s.dirty = true;
        }
        lock(&self.progress).last_run = Some(finished);
        let outcome = stop(Outcome::Done, Phase::Idle);
        let series = self.series.clone();
        let bytes = tokio::task::spawn_blocking(move || dir_size(&series)).await.unwrap_or(0);
        tracing::info!(requests = done, errors, bars, secs = clock.elapsed().as_secs(), stored_mb = bytes / 1_000_000, "intraday backfill done");
        outcome
    }

    /// Waits `for_ms` at most, or until a market is asked for on demand.
    async fn rest(&self, for_ms: i64) {
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(for_ms.clamp(1_000, 10 * MINUTE) as u64)) => {}
            _ = self.wake.notified() => {}
        }
    }

    async fn run(self: Arc<Self>) {
        // A token refused, as it was then, and when.
        let mut refused: Option<(TokenInfo, i64)> = None;
        loop {
            let now = (self.now)();
            let Some(md) = (self.adapter)() else {
                self.set_phase(Phase::NoBroker);
                self.rest(30_000).await;
                continue;
            };
            if md.caps().history.is_none() {
                self.set_phase(Phase::NoBroker);
                self.rest(10 * MINUTE).await;
                continue;
            }
            if let Some((token, at)) = refused {
                if md.token() == token && now - at < AUTH_RETRY_MS {
                    self.set_phase(Phase::WaitingForToken);
                    tokio::time::sleep(Duration::from_secs(30)).await;
                    continue;
                }
                refused = None;
            }
            if self.serve_queue(&*md).await == Outcome::Auth {
                refused = Some((md.token(), now));
                continue;
            }
            if self.behind(now) && self.allowed(now) {
                match self.pass(&*md).await {
                    Outcome::Auth => refused = Some((md.token(), (self.now)())),
                    Outcome::NoInstruments | Outcome::NoHistory => self.rest(5 * MINUTE).await,
                    Outcome::Done | Outcome::Stopped => {}
                }
                continue;
            }
            self.set_phase(if self.behind(now) { Phase::MarketHours } else { Phase::Idle });
            self.rest(self.next_run(now) - now).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};

    use tradoor_brokers::fake::FakeBroker;
    use tradoor_brokers::{BoxFuture, Broker, Candle, Capabilities, InstrumentId, Secret, Segment};

    use super::*;

    static DIRS: AtomicUsize = AtomicUsize::new(0);

    struct Temp(PathBuf);

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn temp(name: &str) -> Temp {
        let n = DIRS.fetch_add(1, Ordering::Relaxed);
        Temp(std::env::temp_dir().join(format!("tradoor-backfill-{name}-{}-{n}-{}", std::process::id(), tradoor_brokers::now_ms())))
    }

    /// `y-m-d h:m` IST, epoch ms.
    fn ist(y: i64, m: u32, d: u32, h: u32, min: u32) -> i64 {
        IstDate::from_ymd(y, m, d).unwrap().at_minute(h * 60 + min)
    }

    fn midnight(y: i64, m: u32, d: u32) -> i64 {
        ist(y, m, d, 0, 0)
    }

    fn instrument(symbol: &str, id: &str) -> Instrument {
        Instrument { id: InstrumentId::new(id), market: format!("index:{symbol}"), segment: Segment::NseEq, ticker: symbol.trim_end_matches("_NS").into(), isin: None, tick: 0.05, lot: 1, limits: None }
    }

    /// A bar at 09:15 IST of every weekday from 2025-11-01 to 2026-12-31.
    fn year_of_days() -> Vec<Candle> {
        let (first, last) = (IstDate::from_ymd(2025, 11, 1).unwrap(), IstDate::from_ymd(2026, 12, 31).unwrap());
        (first.0..=last.0).map(IstDate).filter(|d| !d.is_weekend()).map(|d| Candle { open_time: d.at_minute(9 * 60 + 15), open: 1.0, high: 2.0, low: 0.5, close: 1.5, volume: 10.0, ..Default::default() }).collect()
    }

    fn fake() -> FakeBroker {
        let rel = instrument("RELIANCE_NS", "NSE_EQ:2885");
        let tcs = instrument("TCS_NS", "NSE_EQ:11536");
        FakeBroker::new()
            .with_instruments(vec![rel.clone(), tcs.clone()])
            .with_history(rel.id.clone(), Interval::M5, year_of_days())
            .with_history(rel.id.clone(), Interval::M1, year_of_days())
            .with_history(tcs.id.clone(), Interval::M5, year_of_days())
    }

    /// FakeBroker with scripted failures before its answers, and every request recorded.
    struct Scripted {
        inner: FakeBroker,
        fail: Mutex<VecDeque<Option<BrokerError>>>,
        calls: Mutex<Vec<(String, Interval, i64, i64)>>,
    }

    impl Scripted {
        fn new(inner: FakeBroker) -> Arc<Self> {
            Arc::new(Self { inner, fail: Mutex::new(VecDeque::new()), calls: Mutex::new(Vec::new()) })
        }

        /// The next requests' answers: an error, or `None` for the fake's own.
        fn failing(self: &Arc<Self>, errors: Vec<Option<BrokerError>>) {
            lock(&self.fail).extend(errors);
        }

        fn calls(&self) -> Vec<(String, Interval, i64, i64)> {
            lock(&self.calls).clone()
        }
    }

    impl Broker for Scripted {
        fn id(&self) -> &'static str {
            self.inner.id()
        }
        fn caps(&self) -> &Capabilities {
            self.inner.caps()
        }
        fn token(&self) -> TokenInfo {
            self.inner.token()
        }
        fn set_token(&self, token: Secret) -> tradoor_brokers::Result<TokenInfo> {
            self.inner.set_token(token)
        }
    }

    impl MarketData for Scripted {
        fn instruments(&self) -> BoxFuture<'_, tradoor_brokers::Result<Vec<Instrument>>> {
            self.inner.instruments()
        }
        fn resolve(&self, market: &str) -> Option<Instrument> {
            self.inner.resolve(market)
        }
        fn set_wanted(&self, ids: &[InstrumentId]) {
            self.inner.set_wanted(ids)
        }
        fn events(&self) -> Option<tokio::sync::mpsc::Receiver<tradoor_brokers::FeedEvent>> {
            self.inner.events()
        }
        fn history<'a>(&'a self, instrument: &'a Instrument, interval: Interval, from_ms: i64, to_ms: i64) -> BoxFuture<'a, tradoor_brokers::Result<Vec<Candle>>> {
            lock(&self.calls).push((instrument.market.trim_start_matches("index:").to_string(), interval, from_ms, to_ms));
            let fail = lock(&self.fail).pop_front().flatten();
            match fail {
                Some(e) => Box::pin(async move { Err(e) }),
                None => self.inner.history(instrument, interval, from_ms, to_ms),
            }
        }
    }

    struct Rig {
        backfill: Arc<Backfill>,
        now: Arc<AtomicI64>,
        intraday: Arc<Intraday>,
    }

    fn rig(dir: &Path, universe: &[&str], now: i64) -> Rig {
        let clock = Arc::new(AtomicI64::new(now));
        let c = clock.clone();
        let universe: Vec<String> = universe.iter().map(|s| s.to_string()).collect();
        let intraday = Intraday::open(dir);
        let mut backfill = Backfill::new(dir, intraday.clone(), NseClock::new(), Box::new(|| None), Box::new(move || universe.clone()), Box::new(move || c.load(Ordering::Relaxed)));
        Arc::get_mut(&mut backfill).expect("fresh").in_hours = false;
        Rig { backfill, now: clock, intraday }
    }

    fn froms(calls: &[(String, Interval, i64, i64)]) -> Vec<(i64, i64)> {
        calls.iter().map(|c| (c.2, c.3)).collect()
    }

    #[test]
    fn windows_go_newest_first_then_top_up() {
        let (chunk, end) = (90 * DAY, 1000 * DAY);
        let target = end - 365 * DAY;
        assert_eq!(next_window(None, end, target, chunk), Some((end - chunk, end)));
        assert_eq!(next_window(Some((end - chunk, end)), end, target, chunk), Some((end - 2 * chunk, end - chunk)));
        assert_eq!(next_window(Some((end - 4 * chunk, end)), end, target, chunk), Some((target, end - 4 * chunk)));
        assert_eq!(next_window(Some((target, end)), end, target, chunk), None);
        assert_eq!(next_window(Some((target, end - 3 * DAY)), end, target, chunk), Some((end - 3 * DAY, end)), "a top-up asks only the days missing");
        assert_eq!(next_window(Some((target, end - 200 * DAY)), end, target, chunk), Some((end - chunk, end)), "too far behind: from the newest again");
        assert_eq!(merged(Some((target, end - 200 * DAY)), end - chunk, end), (end - chunk, end));
        assert_eq!(remaining(None, end, target, chunk), 5);
        assert_eq!(remaining(Some((target, end - DAY)), end, target, chunk), 1);
        assert_eq!(backoff(1), HOUR);
        assert_eq!(backoff(3), 4 * HOUR);
        assert_eq!(backoff(40), 7 * DAY);
    }

    #[tokio::test]
    async fn a_first_run_walks_back_a_year_newest_first() {
        let tmp = temp("first");
        // Monday evening, after the nightly time.
        let r = rig(&tmp.0, &["RELIANCE_NS", "TCS_NS", "NOPE_NS"], ist(2026, 12, 14, 20, 0));
        let md = Scripted::new(fake());
        assert!(r.backfill.behind(r.now.load(Ordering::Relaxed)));
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);

        let end = midnight(2026, 12, 15);
        let calls = md.calls();
        assert_eq!(calls.len(), 10, "five windows each of two stocks");
        // Rounds: both stocks' newest window before either's older ones.
        assert_eq!(calls[0].0, "RELIANCE_NS");
        assert_eq!(calls[1].0, "TCS_NS");
        let rel: Vec<(i64, i64)> = froms(&calls.iter().filter(|c| c.0 == "RELIANCE_NS").cloned().collect::<Vec<_>>());
        assert_eq!(rel[0], (end - 90 * DAY, end));
        assert!(rel.windows(2).all(|w| w[1].1 == w[0].0), "each window ends where the last began: {rel:?}");
        assert_eq!(rel.last().unwrap().0, end - 365 * DAY);
        assert!(calls.iter().all(|c| c.1 == Interval::M5));

        let kept = r.intraday.read("RELIANCE_NS", Interval::M5, 0, i64::MAX).unwrap();
        assert!(kept.len() > 250, "a year of sessions: {}", kept.len());
        assert_eq!(kept.last().unwrap().open_time, ist(2026, 12, 14, 9, 15));
        let p = r.backfill.progress();
        assert_eq!((p.running, p.phase, p.done, p.total, p.errors, p.skipped), (false, Phase::Idle, 10, 10, 0, 1));
        assert!(p.last_run.is_some());
        assert!(!r.backfill.behind(r.now.load(Ordering::Relaxed)));
        assert!(tmp.0.join("intraday/backfill.json").exists());
    }

    #[tokio::test]
    async fn a_run_resumes_from_its_cursors_after_a_restart() {
        let tmp = temp("resume");
        let now = ist(2026, 12, 14, 20, 0);
        let end = midnight(2026, 12, 15);
        {
            let mut r = rig(&tmp.0, &["RELIANCE_NS"], now);
            Arc::get_mut(&mut r.backfill).unwrap().limit = Some(2);
            let md = Scripted::new(fake());
            assert_eq!(r.backfill.pass(&*md).await, Outcome::Stopped);
            assert_eq!(froms(&md.calls()), vec![(end - 90 * DAY, end), (end - 180 * DAY, end - 90 * DAY)]);
            assert!(r.backfill.behind(now), "not done");
        }
        // A new process: the cursors come from the file.
        let r = rig(&tmp.0, &["RELIANCE_NS"], now);
        let md = Scripted::new(fake());
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
        let calls = froms(&md.calls());
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[0], (end - 270 * DAY, end - 180 * DAY), "on from where it stopped");
        assert_eq!(calls[2].0, end - 365 * DAY);
    }

    #[tokio::test]
    async fn later_runs_top_up_only_the_days_missing() {
        let tmp = temp("topup");
        // Friday evening: a full first run.
        let r = rig(&tmp.0, &["RELIANCE_NS"], ist(2026, 12, 11, 18, 0));
        let md = Scripted::new(fake());
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
        let first = md.calls().len();

        // Saturday: nothing completed since.
        r.now.store(ist(2026, 12, 12, 20, 0), Ordering::Relaxed);
        assert!(!r.backfill.behind(r.now.load(Ordering::Relaxed)));
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
        assert_eq!(md.calls().len(), first, "no request");

        // Monday, before the nightly time: still not behind; after it, Monday alone.
        r.now.store(ist(2026, 12, 14, 16, 0), Ordering::Relaxed);
        assert!(!r.backfill.behind(r.now.load(Ordering::Relaxed)));
        r.now.store(ist(2026, 12, 14, 16, 30), Ordering::Relaxed);
        assert!(r.backfill.behind(r.now.load(Ordering::Relaxed)));
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
        let calls = md.calls();
        assert_eq!(froms(&calls[first..]), vec![(midnight(2026, 12, 12), midnight(2026, 12, 15))], "from the last stored day on");
        assert_eq!(r.intraday.read("RELIANCE_NS", Interval::M5, midnight(2026, 12, 14), i64::MAX).unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_refused_token_stops_the_run_at_once() {
        let tmp = temp("auth");
        let r = rig(&tmp.0, &["RELIANCE_NS", "TCS_NS"], ist(2026, 12, 14, 20, 0));
        let md = Scripted::new(fake());
        md.failing(vec![Some(BrokerError::Auth { expired: true })]);
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Auth);
        assert_eq!(md.calls().len(), 1, "no request after the refusal");
        let p = r.backfill.progress();
        assert_eq!((p.phase, p.running), (Phase::WaitingForToken, false));
        assert!(r.backfill.cursor("RELIANCE_NS/5m").span.is_none(), "nothing recorded as fetched");
        assert_eq!(r.backfill.cursor("RELIANCE_NS/5m").errors, 0, "a token is no fault of the market's");
        assert!(r.backfill.behind(r.now.load(Ordering::Relaxed)));
        // A new token: on it goes, from the same window.
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
        assert_eq!(md.calls()[1].2, md.calls()[0].2);
    }

    #[tokio::test]
    async fn rate_limits_are_waited_out_and_refusals_rest_the_market() {
        let tmp = temp("errors");
        let r = rig(&tmp.0, &["RELIANCE_NS", "TCS_NS"], ist(2026, 12, 14, 20, 0));
        let md = Scripted::new(fake());
        md.failing(vec![Some(BrokerError::RateLimited { retry_ms: 5 }), None, Some(BrokerError::Upstream { status: 400, code: "DH-905".into(), msg: "bad".into() })]);
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
        let calls = md.calls();
        // RELIANCE: limited, then asked again and fine; TCS: refused, left for this run.
        assert_eq!(calls.iter().filter(|c| c.0 == "TCS_NS").count(), 1);
        assert_eq!(calls.iter().filter(|c| c.0 == "RELIANCE_NS").count(), 6);
        let tcs = r.backfill.cursor("TCS_NS/5m");
        assert_eq!(tcs.errors, 1);
        assert!(tcs.retry_at.unwrap() > r.now.load(Ordering::Relaxed));
        assert!(tcs.last_error.unwrap().contains("DH-905"));
        assert_eq!(r.backfill.progress().errors, 1);
        // The next night, after its rest, TCS is asked again.
        r.now.store(ist(2026, 12, 15, 20, 0), Ordering::Relaxed);
        assert_eq!(r.backfill.pass(&*md).await, Outcome::Done);
        assert_eq!(md.calls().iter().filter(|c| c.0 == "TCS_NS").count(), 6);
    }

    #[test]
    fn runs_go_on_in_market_hours_when_allowed() {
        let tmp = temp("in-hours");
        let monday = |h, m| ist(2026, 12, 14, h, m);
        let mut r = rig(&tmp.0, &["RELIANCE_NS"], monday(10, 0));
        Arc::get_mut(&mut r.backfill).expect("fresh").in_hours = true;
        assert!(r.backfill.market_hours(monday(10, 0)));
        assert!(r.backfill.allowed(monday(10, 0)), "market hours, but runs may go on");
        assert!(!r.backfill.market_hours(monday(16, 0)));
    }

    #[tokio::test]
    async fn market_hours_hold_the_run_but_not_the_on_demand_queue() {
        let tmp = temp("gate");
        let monday = |h, m| ist(2026, 12, 14, h, m);
        let r = rig(&tmp.0, &["RELIANCE_NS"], monday(10, 0));
        let b = &r.backfill;
        assert!(b.allowed(monday(8, 59)));
        assert!(!b.allowed(monday(9, 0)));
        assert!(!b.allowed(monday(15, 34)));
        assert!(b.allowed(monday(15, 35)));
        assert!(b.allowed(ist(2026, 12, 12, 10, 0)), "a Saturday");
        assert!(b.allowed(ist(2026, 12, 25, 10, 0)), "Christmas");
        assert_eq!(b.next_run(monday(10, 0)), monday(15, 35), "behind: from the close");

        let md = Scripted::new(fake());
        assert_eq!(b.pass(&*md).await, Outcome::Stopped);
        assert!(md.calls().is_empty());
        assert_eq!(b.progress().phase, Phase::MarketHours);

        // On demand: at once, completed days only (to Friday's).
        assert!(b.request_1m("index:RELIANCE_NS"));
        assert_eq!(b.progress().queued, 1);
        assert_eq!(b.serve_queue(&*md).await, Outcome::Done);
        assert_eq!(md.calls().iter().map(|c| (c.1, c.2, c.3)).collect::<Vec<_>>(), vec![(Interval::M1, midnight(2026, 12, 12) - 90 * DAY, midnight(2026, 12, 12))]);
        assert_eq!(b.progress().queued, 0);

        // Up to date after a run: the next nightly time.
        r.now.store(monday(20, 0), Ordering::Relaxed);
        assert_eq!(b.pass(&*md).await, Outcome::Done);
        assert_eq!(b.next_run(monday(20, 0)), ist(2026, 12, 15, 16, 30));
        assert_eq!(b.next_run(ist(2026, 12, 24, 20, 0)), ist(2026, 12, 24, 20, 0), "behind again later");
    }

    #[tokio::test]
    async fn on_demand_minutes_are_queued_once_and_focus_joins_the_night() {
        let tmp = temp("focus");
        let r = rig(&tmp.0, &["TCS_NS"], ist(2026, 12, 14, 20, 0));
        let b = &r.backfill;
        assert!(b.request_1m("index:RELIANCE_NS"));
        assert!(!b.request_1m("index:RELIANCE_NS"), "queued already");
        assert!(!b.request_1m("RELIANCE_NS"), "either spelling");
        assert!(!b.request_1m("binance:BTCUSDT"), "not kept here");
        assert_eq!(b.progress().queued, 1);
        let md = Scripted::new(fake());
        assert_eq!(b.serve_queue(&*md).await, Outcome::Done);
        assert_eq!(md.calls().len(), 1);
        // Asked again when up to date: queued, but no request.
        assert!(b.request_1m("RELIANCE_NS"));
        assert_eq!(b.serve_queue(&*md).await, Outcome::Done);
        assert_eq!(md.calls().len(), 1);
        assert_eq!(r.intraday.read("RELIANCE_NS", Interval::M1, 0, i64::MAX).unwrap().len(), 64, "a bar a weekday of the 90 days, holidays included");

        // The focus set's 1m bars join the nightly run; RELIANCE's are in already.
        b.set_focus(&["index:RELIANCE_NS".into(), "RELIANCE_NS".into(), "index:TCS_NS".into()]);
        assert_eq!(*lock(&b.focus), vec!["RELIANCE_NS".to_string(), "TCS_NS".to_string()]);
        assert_eq!(b.pass(&*md).await, Outcome::Done);
        let calls = md.calls();
        assert_eq!(calls.iter().filter(|c| c.1 == Interval::M1).count(), 2, "TCS's minutes asked once (none served), RELIANCE's not again");
        assert!(calls.iter().any(|c| c.0 == "TCS_NS" && c.1 == Interval::M1));
    }

    #[test]
    fn progress_reads_as_the_status_shows_it() {
        let p = BackfillProgress { running: true, phase: Phase::WaitingForToken, done: 3, total: 10, eta_sec: Some(4), ..Default::default() };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["phase"], "waiting-for-token");
        assert_eq!(v["etaSec"], 4);
        assert!(v.get("lastRun").is_some() && v.get("nextRun").is_some());
    }
}
