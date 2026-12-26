//! The market read live from Dhan while it trades: breadth, screens, sectors, stock
//! health and the regime of the day so far, for the owner's own page alone.
//!
//! **When.** NSE's stocks all through the session: one reading a minute while a page asks
//! (`live=1` within the last `DEMAND_MS`, three minutes), else one every two and a half, so a
//! page opened, or come back to, has today at once (owner, 2026-12-23: it showed yesterday
//! until refreshed). BSE's only while a page asks, every two and a half. Never two at once:
//! one task takes them in turn. The first comes
//! `SETTLE_MS` (three minutes) after the open: earlier, half the smaller stocks have
//! not traded and the opening auction's prices are most of what there is. One more
//! is taken a minute after the close, and stands until the day's end-of-day build
//! lands (dhan_eod.rs at 15:45, or the exchange's own file), or the next session opens.
//!
//! **How.** Every stock the last kept day has, and NIFTY 50, is quoted
//! (`/marketfeed/quote`, 1,000 ids a request); a stock whose last trade is not today,
//! or with no volume, is left out, as the end of day leaves it out; under `MIN_SHARE`
//! of the stocks left is no session. The day so far goes on top of the kept days in
//! memory (bhavcopy/live.rs), through the same code as the evening's build.
//!
//! **Dhan's limit.** The quotes share the `dhan-quote` bucket: one request a second
//! by Dhan's rule, one every two by this server's share (`tradoor_limits`), handed out
//! in turn. Requests go one at a time, so anyone else quoting waits for one of these at
//! most: two seconds. Today that is dhan_eod.rs alone; orders, tickets and the live
//! prices do not use it. NSE's take is three or four requests a minute of the thirty.
//! A refusal (429, the token, the network) is asked again after one, two, four… up to
//! five minutes, fifteen for the token; a refused token at once when a new one is set.
//!
//! **Who.** Nothing is written, and nothing but these answers reads it: the trades'
//! regime sizing, Top Picks' live planner, setup quality, the exports and Edge Lab
//! read `Bhavcopy`'s own results, the last close's. Dhan's data goes to the server's
//! owner only: anyone else asking `live=1` gets the end of day's answer, and does not
//! count as asking.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use tradoor_brokers::dhan::rest::MAX_QUOTE_IDS;
use tradoor_brokers::types::{InstrumentId, TokenInfo};
use tradoor_brokers::{BrokerError, IstDate, NseClock};
use tradoor_core::time::{DAY, MINUTE};

use crate::api::{ApiError, ApiResult, AppState};
use crate::bhavcopy::{Bhavcopy, EodQuote, Exch, LiveDay};
use crate::brokers::{Brokers, Caller, caller_of, owner_only};
use crate::dhan_eod::{DhanQuotes, MIN_SHARE, QuoteSource};
use crate::indices::Indices;

/// A page asking keeps the readings coming for this long.
const DEMAND_MS: i64 = 3 * MINUTE;
/// Between readings: NSE's stocks, and BSE's (under `FRESH_MS`, the taking of it included).
const NSE_EVERY_MS: i64 = MINUTE;
const BSE_EVERY_MS: i64 = 150_000;
/// NSE's with no page asking: still never older than `FRESH_MS`.
const NSE_IDLE_EVERY_MS: i64 = 150_000;
/// The oldest reading shown while the session is open.
const FRESH_MS: i64 = 3 * MINUTE;
/// The first reading after the open, and the last after the close.
const SETTLE_MS: i64 = 3 * MINUTE;
const CLOSE_SETTLE_MS: i64 = MINUTE;
/// After a failure: doubled each time in a row, to the most.
const RETRY_MS: i64 = MINUTE;
const RETRY_MAX_MS: i64 = 5 * MINUTE;
/// The most after a refused token: a new one is taken up at once.
const REFUSED_MAX_MS: i64 = 15 * MINUTE;
/// With too few stocks traded: soon again early in the session, seldom later (a holiday no calendar knew).
const THIN_FOR_MS: i64 = 30 * MINUTE;
const THIN_RETRY_MS: i64 = 5 * MINUTE;
/// One reading's quotes, all of them, at most.
const QUOTES_WITHIN: Duration = Duration::from_secs(60);
/// BSE's days let go when no page has asked for this long.
const BSE_IDLE_MS: i64 = 30 * MINUTE;
/// How often the task looks when nothing wakes it.
const TICK: Duration = Duration::from_secs(20);
const NIFTY: &str = "NIFTY_50_NSEI";

/// Which answer is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Screens,
    Breadth,
    Health,
    Sectors,
    Regime,
}

/// A state for `/api/market-live`, a sentence for the page, the error for the log, and the least wait.
type Failed = (&'static str, &'static str, String, Option<i64>);

/// A reading: the day (days since the epoch), when its quotes were asked for, and the answers.
struct Reading {
    day: i64,
    at: i64,
    /// Taken after the close: the whole day's.
    closed: bool,
    answers: LiveDay,
}

/// Why the last try came to nothing.
#[derive(Clone, Debug, PartialEq)]
struct Trouble {
    day: i64,
    state: &'static str,
    message: &'static str,
    /// The token it was refused with.
    token: Option<TokenInfo>,
}

#[derive(Default)]
struct Inner {
    asked: Option<i64>,
    reading: Option<Arc<Reading>>,
    trouble: Option<Trouble>,
    fails: u32,
    retry_at: i64,
}

/// One exchange's stocks.
struct Market {
    book: Arc<Bhavcopy>,
    every: i64,
    inner: Mutex<Inner>,
}

impl Market {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// What comes next for a market.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Plan {
    /// A reading of this day, now.
    Take(i64),
    /// One then.
    At(i64),
    /// None in sight.
    Never,
}

type Now = Box<dyn Fn() -> i64 + Send + Sync>;

pub struct LiveMarket {
    clock: NseClock,
    markets: Vec<Market>,
    /// NSE's indices, for NIFTY 50.
    indices: Option<Arc<Bhavcopy>>,
    source: Arc<dyn QuoteSource>,
    now: Now,
    wake: tokio::sync::Notify,
}

static HANDLE: OnceLock<Arc<LiveMarket>> = OnceLock::new();

/// Starts the live readings where Dhan and NSE's stocks are both set up; nothing otherwise.
pub fn start(brokers: &Arc<Brokers>, indices: &Arc<Indices>) {
    if brokers.dhan.is_none() || indices.exchange(Exch::Nse).is_none() {
        return;
    }
    let books = [Exch::Nse, Exch::Bse].into_iter().filter_map(|e| indices.exchange(e).cloned()).collect();
    let live = Arc::new(LiveMarket::new(brokers.clock.clone(), books, indices.exchange(Exch::NseIndex).cloned(), Arc::new(DhanQuotes(brokers.clone())), Box::new(tradoor_brokers::now_ms)));
    if HANDLE.set(live.clone()).is_ok() {
        tokio::spawn(live.run());
    }
}

fn handle() -> Option<&'static LiveMarket> {
    HANDLE.get().map(|l| &**l)
}

impl LiveMarket {
    fn new(clock: NseClock, books: Vec<Arc<Bhavcopy>>, indices: Option<Arc<Bhavcopy>>, source: Arc<dyn QuoteSource>, now: Now) -> Self {
        let markets = books
            .into_iter()
            .map(|book| {
                let nse = book.exchange() == Exch::Nse;
                if nse {
                    book.keep_live_base();
                }
                Market { book, every: if nse { NSE_EVERY_MS } else { BSE_EVERY_MS }, inner: Mutex::default() }
            })
            .collect();
        Self { clock, markets, indices, source, now, wake: tokio::sync::Notify::new() }
    }

    fn market(&self, exch: Exch) -> Option<&Market> {
        self.markets.iter().find(|m| m.book.exchange() == exch)
    }

    /// The next session's first reading after `now`.
    fn next_session(&self, now: i64) -> Plan {
        // An opening just gone by still has its first reading ahead.
        self.clock.next_open(now - SETTLE_MS).map_or(Plan::Never, |o| Plan::At(o + SETTLE_MS))
    }

    /// Read whether or not a page asks.
    fn always(m: &Market) -> bool {
        m.book.exchange() == Exch::Nse
    }

    /// When `m` is read next: BSE's, were a page asking.
    fn plan(&self, m: &Market, now: i64) -> Plan {
        let date = IstDate::of_ms(now);
        let (Some(open), Some(close)) = (self.clock.session_open_ms(date), self.clock.session_close_ms(date)) else { return self.next_session(now) };
        let first = open + SETTLE_MS;
        if now < first {
            return Plan::At(first);
        }
        // The day's end-of-day build is in: nothing more to read of it.
        if m.book.built_through() >= date.0 {
            return self.next_session(now);
        }
        let inner = m.lock();
        let renewed = inner.trouble.as_ref().is_some_and(|t| t.state == "token-refused" && t.token != self.source.token());
        let retry_at = if renewed { 0 } else { inner.retry_at };
        let last = inner.reading.as_ref().filter(|r| r.day == date.0).map(|r| r.at);
        let at = if now < close {
            let idle = Self::always(m) && inner.asked.is_none_or(|a| now - a > DEMAND_MS);
            last.map_or(first, |l| l + if idle { NSE_IDLE_EVERY_MS } else { m.every })
        } else {
            let end = close + CLOSE_SETTLE_MS;
            if last.is_some_and(|l| l >= end) {
                return self.next_session(now);
            }
            end
        }
        .max(retry_at);
        if now >= at { Plan::Take(date.0) } else { Plan::At(at) }
    }

    async fn run(self: Arc<Self>) {
        loop {
            let mut wait = TICK;
            for m in &self.markets {
                let now = (self.now)();
                let asked = m.lock().asked;
                if !Self::always(m) && asked.is_none_or(|a| now - a > DEMAND_MS) {
                    if asked.is_some_and(|a| now - a > BSE_IDLE_MS) {
                        m.book.drop_live_base();
                        m.lock().asked = None;
                    }
                    continue;
                }
                match self.plan(m, now) {
                    Plan::Take(day) => {
                        self.take(m, day).await;
                        wait = Duration::ZERO;
                    }
                    Plan::At(at) => wait = wait.min(Duration::from_millis((at - now).max(0) as u64)),
                    Plan::Never => {}
                }
            }
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                () = self.wake.notified() => {}
            }
        }
    }

    /// One reading of `day`: kept where it came to something, else why not and when again.
    async fn take(&self, m: &Market, day: i64) {
        match self.read(m, day).await {
            Ok(r) => {
                let mut inner = m.lock();
                let first = inner.reading.as_ref().is_none_or(|l| l.day != day);
                if first || inner.trouble.is_some() {
                    tracing::info!(exchange = ?m.book.exchange(), stocks = r.answers.stocks, "the market is read live from Dhan");
                }
                *inner = Inner { asked: inner.asked, reading: Some(Arc::new(r)), ..Inner::default() };
            }
            Err((state, message, error, wait)) => {
                let now = (self.now)();
                let mut inner = m.lock();
                if inner.trouble.as_ref().is_none_or(|t| t.state != state) {
                    tracing::warn!(exchange = ?m.book.exchange(), state, error, "the market could not be read live: the end of day's figures stand");
                }
                let backoff = (RETRY_MS << inner.fails.min(4)).min(if state == "token-refused" { REFUSED_MAX_MS } else { RETRY_MAX_MS });
                inner.fails = if state == "no-session" { 0 } else { inner.fails + 1 };
                inner.retry_at = now + wait.unwrap_or(0).max(if state == "no-session" { 0 } else { backoff });
                inner.trouble = Some(Trouble { day, state, message, token: self.source.token() });
            }
        }
    }

    /// The quotes and what they make, or why nothing.
    async fn read(&self, m: &Market, day: i64) -> Result<Reading, Failed> {
        const REFUSED: &str = "Dhan refused the access token. Set a new one in Settings.";
        if self.source.token().is_some_and(|t| !t.valid) {
            return Err(("token-refused", REFUSED, "the token has run out, or there is none".into(), None));
        }
        let base = match m.book.live_base(day).await {
            Ok(Some(b)) => b,
            Ok(None) => return Err(("failed", "No earlier day's closing prices are kept yet to compare with.", "no day kept before today".into(), None)),
            Err(e) => return Err(("failed", "The earlier days' prices could not be read.", format!("{e:#}"), None)),
        };
        let mut by_id: HashMap<InstrumentId, String> = base.symbols().into_iter().filter_map(|s| Some((self.source.resolve(&s)?, s))).collect();
        if by_id.is_empty() {
            return Err(("failed", "Dhan's list of stocks is not loaded yet.", "the broker's instrument list resolves none of the stocks".into(), None));
        }
        let index = self.indices.as_ref().filter(|b| b.has(NIFTY)).and_then(|_| self.source.resolve(NIFTY));
        let mut ids: Vec<InstrumentId> = by_id.keys().cloned().collect();
        ids.extend(index.iter().cloned());
        // Read of the days took its time: when the quotes are asked for is the reading's time.
        let at = (self.now)();
        let date = IstDate(day);
        let closed = self.clock.session_close_ms(date).is_some_and(|c| at >= c);
        let mut quotes = HashMap::with_capacity(ids.len());
        let asked = tokio::time::timeout(QUOTES_WITHIN, async {
            // A request at a time, so whoever else quotes takes a turn between them.
            for chunk in ids.chunks(MAX_QUOTE_IDS) {
                quotes.extend(self.source.quotes(chunk).await?);
                tokio::task::yield_now().await;
            }
            Ok::<(), BrokerError>(())
        });
        match asked.await {
            Ok(Ok(())) => {}
            Ok(Err(e @ BrokerError::Auth { .. })) => return Err(("token-refused", REFUSED, e.to_string(), None)),
            Ok(Err(e @ BrokerError::RateLimited { retry_ms })) => return Err(("failed", "Dhan asked for fewer requests. Trying again shortly.", e.to_string(), Some(i64::try_from(retry_ms).unwrap_or(RETRY_MAX_MS).min(RETRY_MAX_MS)))),
            Ok(Err(e)) => return Err(("failed", "Dhan did not answer. Trying again shortly.", e.to_string(), None)),
            Err(_) => return Err(("failed", "Dhan took too long to answer. Trying again shortly.", "the quotes took too long".into(), None)),
        }
        let thin = |n: usize| {
            let early = self.clock.session_open_ms(date).is_some_and(|o| at < o + THIN_FOR_MS);
            ("no-session", "Too few stocks have traded today to read the market.", format!("{n} stocks quoted as traded today"), Some(if early { RETRY_MS } else { THIN_RETRY_MS }))
        };
        let of_day = |q: &tradoor_brokers::dhan::rest::Quote| q.last_trade.is_some_and(|t| IstDate::of_ms(t) == date);
        let eod = |q: &tradoor_brokers::dhan::rest::Quote| EodQuote { open: q.open, high: q.high, low: q.low, close: q.close, ltp: q.ltp, volume: q.volume };
        let nifty = index.as_ref().and_then(|id| quotes.get(id).filter(|q| of_day(q)).map(|q| q.ltp).filter(|p| p.is_finite() && *p > 0.0));
        let by_symbol: HashMap<String, EodQuote> = quotes.iter().filter(|(_, q)| of_day(q) && q.volume > 0.0).filter_map(|(id, q)| Some((by_id.remove(id)?, eod(q)))).collect();
        if by_symbol.is_empty() || (by_symbol.len() as f64) < MIN_SHARE * base.stocks() as f64 {
            return Err(thin(by_symbol.len()));
        }
        if index.is_some() && nifty.is_none() {
            return Err(("failed", "Dhan gave no price for NIFTY 50. Trying again shortly.", "NIFTY 50 not quoted as traded today".into(), None));
        }
        // The day before is not kept (its file still to come): today's moves would be two days'.
        // Unless the quotes say it had no session: a holiday the calendar did not know.
        if self.clock.prev_trading_day(date).is_some_and(|p| p.0 > base.newest) && !base.is_the_day_before(&by_symbol) {
            return Err(("failed", "The last trading day's closing prices are not in yet, so there is nothing to compare today with.", format!("the newest day kept before today is {}", IstDate(base.newest)), None));
        }
        let (book, n) = (m.book.clone(), by_symbol.len());
        match tokio::task::spawn_blocking(move || book.live_day(&base, day, &by_symbol, nifty, (at, closed), MIN_SHARE)).await.map_err(anyhow::Error::from).and_then(|r| r) {
            Ok(Some(answers)) => Ok(Reading { day, at, closed, answers }),
            Ok(None) => Err(thin(n)),
            Err(e) => Err(("failed", "Today's figures could not be worked out.", format!("{e:#}"), None)),
        }
    }

    /// Whether the session is on at `now`.
    fn is_open(&self, now: i64) -> bool {
        self.clock.phase_at(now) == tradoor_brokers::clock::Phase::Open
    }

    /// The reading to show at `now`: during the session one of the last three minutes;
    /// after it the day's last, until its end-of-day build lands or the next session opens.
    fn current(&self, m: &Market, now: i64) -> Option<Arc<Reading>> {
        let r = m.lock().reading.clone()?;
        if m.book.built_through() >= r.day || now < r.at {
            return None;
        }
        let close = self.clock.session_close_ms(IstDate(r.day))?;
        if now < close {
            return (now - r.at <= FRESH_MS).then_some(r);
        }
        self.clock.next_open(close).is_none_or(|o| now < o).then_some(r)
    }

    /// The owner's page asks: noted, and the live answer when there is one, with its `live` note.
    fn ask(&self, exch: Exch, what: What) -> Option<Bytes> {
        let m = self.market(exch)?;
        let now = (self.now)();
        let waiting = {
            let mut inner = m.lock();
            let before = inner.asked.replace(now);
            before.is_none_or(|a| now - a > DEMAND_MS)
        };
        if waiting {
            self.wake.notify_one();
        }
        let r = self.current(m, now)?;
        let a = &r.answers;
        let body = match what {
            What::Screens => Some(&a.screens),
            What::Breadth => Some(&a.breadth),
            What::Health => Some(&a.health),
            What::Sectors => Some(&a.sectors),
            What::Regime => a.regime.as_ref(),
        }?;
        // A finished day's screens drop out no more.
        let early: &[&str] = if r.closed { &[] } else { tradoor_screens::EARLY };
        let note = json!({ "source": "dhan", "day": r.day * DAY, "at": r.at, "open": self.is_open(now), "stocks": a.stocks, "early": early, "whole": r.closed });
        Some(with_field(body, "live", &note))
    }

    /// `/api/market-live`'s answer. Asking is no demand.
    fn status(&self, exch: Exch) -> Option<Value> {
        let m = self.market(exch)?;
        let now = (self.now)();
        let shown = self.current(m, now).map(|r| r.at);
        let asked = m.lock().asked.is_some_and(|a| now - a <= DEMAND_MS);
        // In a session none of BSE's comes unless a page asks.
        let next = match self.plan(m, now) {
            _ if !asked && !Self::always(m) && self.is_open(now) => None,
            Plan::Take(_) => Some(now),
            Plan::At(at) => Some(at),
            Plan::Never => None,
        };
        let trouble = m.lock().trouble.clone().filter(|t| t.day == IstDate::of_ms(now).0);
        let (state, message) = match (self.is_open(now), shown, trouble) {
            // After the close with none of the day's last figures yet, a page waiting for them.
            (false, None, None) if asked && matches!(self.plan(m, now), Plan::Take(_)) => ("starting", Some("The day's last figures are on their way.")),
            (false, _, _) => ("closed", None),
            (true, Some(_), _) => ("live", None),
            // The end-of-day build of a day still open (a clock put wrong): it stands.
            (true, None, _) if m.book.built_through() >= IstDate::of_ms(now).0 => ("closed", None),
            (true, None, Some(t)) => (t.state, Some(t.message)),
            (true, None, None) => ("starting", Some("The first live figures of the session are on their way.")),
        };
        Some(json!({ "state": state, "at": shown, "next": next, "message": message }))
    }
}

/// `body`, a JSON object, with one more field at its front.
pub fn with_field(body: &Bytes, name: &str, value: &Value) -> Bytes {
    if body.first() != Some(&b'{') || body.get(1) == Some(&b'}') {
        return body.clone();
    }
    let field = format!("{{\"{name}\":{value},");
    let mut out = Vec::with_capacity(body.len() + field.len());
    out.extend_from_slice(field.as_bytes());
    out.extend_from_slice(&body[1..]);
    out.into()
}

// ---------------------------------------------------------------- the answers

/// The live answer for a request with `live=1`: the owner's, where there is one.
pub fn answer(caller: Caller, exch: Exch, what: What) -> Option<Bytes> {
    answer_of(handle(), caller, exch, what)
}

/// As [`answer`], from `live`: nothing of Dhan's to anyone but the owner, and no reading started by them.
fn answer_of(live: Option<&LiveMarket>, caller: Caller, exch: Exch, what: What) -> Option<Bytes> {
    live.filter(|_| caller == Caller::Owner)?.ask(exch, what)
}

/// An answer to `live=1`, live or not: kept nowhere, so the next ask, or another account's, is answered anew.
pub fn unkept(mut r: Response) -> Response {
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    r
}

/// One of the end-of-day answers (`eod`), or the live one in its place for the owner's `live=1`.
pub async fn or_eod(state: &AppState, headers: &HeaderMap, asked: bool, exch: Exch, what: What, eod: Response) -> Response {
    if !asked {
        return eod;
    }
    let (caller, _) = caller_of(state, headers).await;
    shown(answer(caller, exch, what), eod)
}

fn shown(live: Option<Bytes>, eod: Response) -> Response {
    unkept(match live {
        Some(body) => ([(header::CONTENT_TYPE, "application/json")], body).into_response(),
        None => eod,
    })
}

#[derive(Deserialize)]
pub struct Ask {
    exchange: Option<String>,
}

/// `GET /api/market-live?exchange=nse`: how the live readings are getting on, the owner's only.
pub async fn get(State(state): State<AppState>, Query(ask): Query<Ask>, headers: HeaderMap) -> ApiResult<Response> {
    let (caller, account) = caller_of(&state, &headers).await;
    status_answer(handle(), caller, account.as_deref(), ask.exchange.as_deref())
}

fn status_answer(live: Option<&LiveMarket>, caller: Caller, account: Option<&str>, exchange: Option<&str>) -> ApiResult<Response> {
    owner_only(caller, account, "see the live market readings")?;
    let exch = Exch::parse(exchange.unwrap_or("nse")).filter(|e| *e != Exch::NseIndex).ok_or_else(|| ApiError::bad_request("no such exchange: nse or bse"))?;
    let body = match live {
        None => json!({ "state": "off", "at": null, "next": null, "message": "Dhan is not set up on this server." }),
        Some(l) => l.status(exch).unwrap_or_else(|| json!({ "state": "off", "at": null, "next": null, "message": "This server does not read that exchange's stocks." })),
    };
    Ok(unkept(axum::Json(body).into_response()))
}

#[cfg(test)]
#[path = "live_market_tests.rs"]
mod tests;
