//! Dhan's REST API: intraday and daily history, chunked, and the market quote,
//! each request through `tradoor_limits` (buckets `dhan` and `dhan-quote`).
//! docs/brokers/dhan-api.md §3, §4, §8.
//!
//! - History: `POST /charts/intraday` (1, 5, 15, 60 minutes) and
//!   `/charts/historical` (daily). Ranges are sent as dates only (datetimes are
//!   honoured inconsistently); intraday `toDate` is inclusive and a request may
//!   span 90 days at most (DH-905 past that), daily `toDate` is exclusive.
//!   Answers are parallel arrays of floats, timestamps in scientific notation
//!   (`1.7967015E9`). Intraday bars outside 09:15–15:30 IST are dropped: index
//!   series end with a flat bar at the time of the latest tick, after hours.
//! - Every request carries `access-token`; only `/marketfeed/*` needs
//!   `client-id`, so nothing else is sent it. Neither is ever logged.
//! - `GET /RenewToken` ([`Rest::renew_token`]) trades the token in use, while
//!   it is still valid, for one valid 24 h more. Sent exactly as Dhan's docs and
//!   SDK send it: a GET, no body, headers `access-token` and `dhanClientId`
//!   (not `client-id`) and nothing else of ours. Asked once, never retried
//!   here: the server's scheduler (bins/server `brokers.rs`) decides when to
//!   ask again, and does not ask twice more for a token Dhan turned away.
//! - The account's read-only calls (`GET /fundlimit`, `/positions`,
//!   `/holdings`, `/orders`, `/trades`) go through [`Rest::get`]; their
//!   answers are read in `dhan::account`. Nothing here places, changes or
//!   cancels an order.
//! - Errors come in three shapes (`errorCode`, `{"data"|"Data":{code:msg}}`,
//!   `RL001`): a 401, DH-901/807/808/809 or a DH-906 "Invalid Token" is the token, a 429/805/DH-904 is
//!   too many, anything else is the broker's own.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use tradoor_core::time::{DAY, MINUTE, civil_from_days};
use tradoor_core::{Candle, Interval};

use super::instruments::{BSE_FNO, IDX_I, NSE_FNO, split_id};
use crate::config::TokenStore;
use crate::error::{BrokerError, Result};
use crate::types::{Instrument, InstrumentId, Secret, Segment};

/// IST is UTC+05:30, with no summer time.
pub const IST_MS: i64 = 330 * MINUTE;
/// NSE's continuous session, as time of day in IST.
pub const SESSION_OPEN: i64 = (9 * 60 + 15) * MINUTE;
pub const SESSION_CLOSE: i64 = (15 * 60 + 30) * MINUTE;
/// The widest intraday request, `toDate - fromDate` in days.
pub const MAX_INTRADAY_DAYS: i64 = 90;
/// Instruments one market-quote request may carry.
pub const MAX_QUOTE_IDS: usize = 1000;
/// Dhan's "no data" error code, which an empty holdings list may answer with.
pub const NO_DATA: &str = "DH-907";

/// A window Dhan has no candles for (before a listing, a holiday) answers `DH-907`:
/// that is an empty window, not a refusal, so a backfill walking back does not
/// count it towards "the broker refuses everything".
fn no_data_empty(r: Result<Vec<Candle>>) -> Result<Vec<Candle>> {
    match r {
        Err(BrokerError::Upstream { code, .. }) if code == NO_DATA => Ok(Vec::new()),
        r => r,
    }
}

/// The IST calendar day of an instant, as days since 1970-01-01.
pub fn ist_day(ms: i64) -> i64 {
    (ms + IST_MS).div_euclid(DAY)
}

/// `YYYY-MM-DD` of a day number.
pub fn date(day: i64) -> String {
    let (y, m, d) = civil_from_days(day);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Day ranges `[from, to]` (both included) covering `first..=last`, none
/// wider than `max` days between its ends.
pub fn chunks(first: i64, last: i64, max: i64) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    let mut from = first;
    while from <= last {
        let to = (from + max).min(last);
        out.push((from, to));
        from = to + 1;
    }
    out
}

/// The chart APIs' `instrument` of an instrument: `INDEX`, `FUTIDX` (an index
/// future, on NSE_FNO or BSE_FNO) or `EQUITY`.
pub fn instrument_kind(segment: Segment, api_segment: &str) -> &'static str {
    match segment {
        _ if api_segment == IDX_I => "INDEX",
        Segment::Index => "INDEX",
        Segment::NseFno | Segment::BseFno => "FUTIDX",
        _ if api_segment == NSE_FNO || api_segment == BSE_FNO => "FUTIDX",
        _ => "EQUITY",
    }
}

/// Whether a bar opening at `ms` is inside NSE's session.
pub fn in_session(ms: i64) -> bool {
    let tod = (ms + IST_MS).rem_euclid(DAY);
    (SESSION_OPEN..SESSION_CLOSE).contains(&tod)
}

/// The chart API's interval for ours; `None` for daily and the unserved.
fn minutes(interval: Interval) -> Option<u32> {
    Some(match interval {
        Interval::M1 => 1,
        Interval::M5 => 5,
        Interval::M15 => 15,
        Interval::H1 => 60,
        _ => return None,
    })
}

/// A chart answer: parallel arrays, every number a float.
#[derive(Deserialize)]
struct Columns {
    #[serde(default)]
    open: Vec<f64>,
    #[serde(default)]
    high: Vec<f64>,
    #[serde(default)]
    low: Vec<f64>,
    #[serde(default)]
    close: Vec<f64>,
    #[serde(default)]
    volume: Vec<f64>,
    timestamp: Vec<f64>,
}

/// The bars of a chart answer, `open_time` from the timestamp through `time`.
fn candles(body: &str, time: impl Fn(i64) -> i64) -> Result<Vec<Candle>> {
    let c: Columns = serde_json::from_str(body).map_err(|e| BrokerError::Decode(format!("chart answer: {e}")))?;
    let n = c.timestamp.len();
    if [c.open.len(), c.high.len(), c.low.len(), c.close.len()].iter().any(|&l| l != n) {
        return Err(BrokerError::Decode("chart answer: arrays of different lengths".into()));
    }
    Ok((0..n)
        // A timestamp past any real date (a corrupt answer) would overflow the times worked from it.
        .filter(|&i| c.timestamp[i].is_finite() && c.timestamp[i].abs() < 1e12)
        .map(|i| Candle {
            open_time: time(c.timestamp[i].round() as i64),
            open: c.open[i],
            high: c.high[i],
            low: c.low[i],
            close: c.close[i],
            volume: c.volume.get(i).copied().unwrap_or(0.0).round(),
            ..Default::default()
        })
        .collect())
}

/// An intraday bar's open time: epoch seconds, true UTC (verified).
fn intraday_time(secs: i64) -> i64 {
    secs.saturating_mul(1000)
}

/// A daily bar's open time: Dhan's is 00:00 IST; here, as the bhavcopy's, UTC
/// midnight of that date.
fn daily_time(secs: i64) -> i64 {
    secs.saturating_mul(1000).saturating_add(IST_MS).div_euclid(DAY) * DAY
}

/// An error answer, any of its three shapes, as a `BrokerError`.
pub fn error_of(status: u16, body: &str, rate_retry_ms: u64) -> BrokerError {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let (code, msg) = if let Some(code) = v.get("errorCode").and_then(Value::as_str) {
        (code.to_string(), v.get("errorMessage").and_then(Value::as_str).unwrap_or("").to_string())
    } else if let Some((code, msg)) = v.as_object().and_then(|o| o.iter().find(|(k, _)| k.eq_ignore_ascii_case("data"))).and_then(|(_, d)| d.as_object()).and_then(|d| d.iter().next()) {
        (code.clone(), msg.as_str().unwrap_or("").to_string())
    } else {
        (String::new(), body.chars().take(200).collect())
    };
    match code.as_str() {
        "807" => BrokerError::Auth { expired: true },
        "DH-901" => BrokerError::Auth { expired: true },
        "808" | "809" => BrokerError::Auth { expired: false },
        // Live (2026-12-15): a token Dhan no longer takes (one superseded by a newer one
        // generated on Dhan Web, or one malformed) is answered 400 DH-906 "Invalid Token" by
        // `/charts/*`, `/profile` and the account reads alike. DH-906's other answers (an
        // order's "Market is Closed!") are the broker's own.
        "DH-906" if msg.to_ascii_lowercase().contains("token") => BrokerError::Auth { expired: false },
        "805" | "DH-904" | "RL001" => BrokerError::RateLimited { retry_ms: rate_retry_ms },
        // A missing or wrong client id is set-up, not the token.
        "810" => BrokerError::Upstream { status, code, msg },
        _ if status == 401 => BrokerError::Auth { expired: false },
        _ if status == 429 => BrokerError::RateLimited { retry_ms: rate_retry_ms },
        _ => BrokerError::Upstream { status, code, msg },
    }
}

/// A market-quote OHLC answer for one instrument.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ohlc {
    pub ltp: f64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    /// Today's close after the close on NSE, else the previous close (see the spec, §4).
    pub close: f64,
}

/// A full market quote (`/marketfeed/quote`) for one instrument: what a day's
/// bar is built of after the close (bins/server `dhan_eod.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quote {
    pub ltp: f64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    /// `ohlc.close`: today's close once NSE's has rolled over after the close, else the previous close (§4).
    pub close: f64,
    /// Shares traded today.
    pub volume: f64,
    /// The day's VWAP (`average_price`); 0 for indices.
    pub average: f64,
    /// `last_trade_time` (`14/12/2026 15:59:46`, IST) as epoch ms, when it reads.
    pub last_trade: Option<i64>,
}

/// `14/12/2026 15:59:46` (Dhan's quote `last_trade_time`, IST) as epoch ms.
pub fn quote_time_ms(s: &str) -> Option<i64> {
    let (date, time) = s.trim().split_once(' ')?;
    let mut d = date.split('/');
    let (dd, m, y) = (d.next()?, d.next()?, d.next()?);
    ist_datetime_ms(&format!("{y}-{m}-{dd} {time}"))
}

/// What `RenewToken` answered: the new token, and what it says of it.
/// `Debug` shows no token (it is a `Secret`) and no client id.
#[derive(Debug)]
pub struct Renewal {
    pub token: Secret,
    /// `expiryTime` read as IST wall-clock time (it carries no zone), epoch
    /// ms; `None` when absent or unreadable. The JWT's `exp` is what counts.
    pub expiry_time: Option<i64>,
    /// Whether the answer named the client id this server is set up with
    /// (`None`: it named none).
    pub client_matches: Option<bool>,
}

/// `2025-01-01T09:00:00.000` (IST, no zone; fraction optional) as epoch ms.
pub fn ist_datetime_ms(s: &str) -> Option<i64> {
    let s = s.trim();
    let (date, time) = s.split_once('T').or_else(|| s.split_once(' '))?;
    let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, dd) = (d.next()??, d.next()??, d.next()??);
    let time = time.split('.').next()?;
    let mut t = time.split(':').map(|p| p.parse::<i64>().ok());
    let (h, mi) = (t.next()??, t.next()??);
    let sec = t.next().flatten().unwrap_or(0);
    if !(1..=12).contains(&m) || !(1..=31).contains(&dd) || h > 23 || mi > 59 || sec > 60 {
        return None;
    }
    let day = tradoor_core::time::days_from_civil(y, m as u32, dd as u32);
    Some(day * DAY + (h * 60 + mi) * MINUTE + sec * 1000 - IST_MS)
}

/// Dhan's REST client.
pub struct Rest {
    http: reqwest::Client,
    base: String,
    tokens: Arc<TokenStore>,
    client_id: Secret,
    attempts: u32,
    backoff_ms: u64,
}

impl Rest {
    /// `base` is the REST root (`https://api.dhan.co/v2`), no trailing slash.
    pub fn new(http: reqwest::Client, base: impl Into<String>, tokens: Arc<TokenStore>, client_id: Secret) -> Self {
        Self { http, base: base.into(), tokens, client_id, attempts: 3, backoff_ms: 1_000 }
    }

    /// Retries of a rate-limited or failed request, and the first wait,
    /// doubling (tests shorten it).
    pub fn with_retries(mut self, attempts: u32, backoff_ms: u64) -> Self {
        self.attempts = attempts;
        self.backoff_ms = backoff_ms;
        self
    }

    /// One request: a POST of `body`, or a GET when there is none.
    async fn send_once(&self, path: &str, body: Option<&Value>, client_id: bool, attempt: u32) -> Result<String> {
        let token = self.tokens.current().ok_or(BrokerError::Auth { expired: false })?;
        let url = format!("{}{path}", self.base);
        let mut req = match body {
            Some(body) => self.http.post(&url).header("content-type", "application/json").body(body.to_string()),
            None => self.http.get(&url),
        }
        .header("access-token", token.expose())
        .header("accept", "application/json");
        if client_id {
            req = req.header("client-id", self.client_id.expose());
        }
        let resp = match tradoor_limits::send(req).await {
            Ok(r) => r,
            Err(tradoor_limits::Error::Held { until, .. }) => return Err(BrokerError::RateLimited { retry_ms: (until - tradoor_limits::now_ms()).max(1) as u64 }),
            Err(tradoor_limits::Error::Http(e)) => return Err(BrokerError::Network(e.without_url().to_string())),
        };
        let status = resp.status().as_u16();
        let text = resp.text().await.map_err(|e| BrokerError::Network(e.without_url().to_string()))?;
        let failed = text.contains("\"status\":\"failed\"") || text.contains("\"status\":\"failure\"")
            // An account read answering 200 with an error object instead of its list.
            || (body.is_none() && text.trim_start().starts_with('{') && text.contains("\"errorCode\""));
        if !(200..300).contains(&status) || failed {
            let e = error_of(status, &text, self.backoff_ms << attempt.min(10));
            // Dhan's "too many" (805, DH-904, RL001) under another status than 429: the
            // limiter slows down for it as for a 429 (it has heard a 429 itself).
            if matches!(e, BrokerError::RateLimited { .. }) && status != 429 {
                tradoor_limits::told_to_wait(&url);
            }
            // DH-907 ("no data") is how an empty holdings list may answer: not worth a warning.
            let quiet = matches!(&e, BrokerError::RateLimited { .. }) || matches!(&e, BrokerError::Upstream { code, .. } if code == NO_DATA);
            if !quiet {
                tracing::warn!(path, status, error = %e, "Dhan refused a request");
            }
            return Err(e);
        }
        Ok(text)
    }

    /// Sends to `path` (POST with a body, else GET), retrying what is worth retrying.
    async fn send(&self, path: &str, body: Option<&Value>, client_id: bool) -> Result<String> {
        let mut attempt = 0;
        loop {
            match self.send_once(path, body, client_id, attempt).await {
                Err(e) if e.is_transient() && attempt < self.attempts => {
                    let wait = match e {
                        BrokerError::RateLimited { retry_ms } => retry_ms,
                        _ => self.backoff_ms << attempt.min(10),
                    };
                    tracing::debug!(path, attempt, wait, error = %e, "Dhan: waiting to ask again");
                    tokio::time::sleep(Duration::from_millis(wait.min(120_000))).await;
                    attempt += 1;
                }
                r => return r,
            }
        }
    }

    /// POSTs `body` to `path`, retrying what is worth retrying.
    async fn post(&self, path: &str, body: &Value, client_id: bool) -> Result<String> {
        self.send(path, Some(body), client_id).await
    }

    /// GETs `path` (`/positions`): the account's read-only calls, counted in
    /// the `dhan-account` bucket. Nothing sent here changes anything.
    pub async fn get(&self, path: &str) -> Result<String> {
        self.send(path, None, false).await
    }

    /// `GET /RenewToken` with the token in use: a new token, 24 h more.
    /// docs/brokers/dhan-api.md §1.3. Dhan renews only a token still valid,
    /// so none is sent once ours has run out (`Auth { expired: true }`).
    /// Asked once (no retry: the caller schedules the next try). The answer
    /// holds the new token, so neither it nor its body is ever logged or put
    /// in an error. Nothing is saved here: [`super::Dhan::renew_token`] checks
    /// the token and saves it.
    ///
    /// The request is the docs' sample (docs/brokers/dhan-api.md §1.3): `GET
    /// {base}/RenewToken`, `access-token` and `dhanClientId`, no body, no
    /// `Accept` or `Content-Type` of ours (reqwest's default `Accept: */*`, as
    /// curl's). A POST is answered DH-905 (DhanHQ-py issue #108).
    ///
    /// Unverified against Dhan (a live call would replace the owner's token):
    /// whether the old token stops working once renewed, how often this may
    /// be asked, and what DH-906 means here. The docs say only tokens
    /// generated on Dhan Web renew.
    pub async fn renew_token(&self) -> Result<Renewal> {
        let token = self.tokens.current().ok_or(BrokerError::Auth { expired: false })?;
        if !crate::config::token_info(&token, crate::now_ms()).valid {
            return Err(BrokerError::Auth { expired: true });
        }
        let req = self
            .http
            .get(format!("{}/RenewToken", self.base))
            .header("access-token", token.expose())
            .header("dhanClientId", self.client_id.expose());
        let resp = match tradoor_limits::send(req).await {
            Ok(r) => r,
            Err(tradoor_limits::Error::Held { until, .. }) => return Err(BrokerError::RateLimited { retry_ms: (until - tradoor_limits::now_ms()).max(1) as u64 }),
            Err(tradoor_limits::Error::Http(e)) => return Err(BrokerError::Network(e.without_url().to_string())),
        };
        let status = resp.status().as_u16();
        let text = resp.text().await.map_err(|e| BrokerError::Network(e.without_url().to_string()))?;
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let token = v.get("accessToken").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty());
        let failed = matches!(v.get("status").and_then(Value::as_str), Some("failed" | "failure"));
        let token = match token {
            Some(t) if (200..300).contains(&status) && !failed => Secret::new(t),
            // An error answer: read for its code alone. A body holding a token is never read into an error.
            _ if v.get("accessToken").is_none() && (!(200..300).contains(&status) || failed) => {
                let e = error_of(status, &text, 15 * 60_000);
                tracing::warn!(status, error = %e, "Dhan refused to renew the token");
                return Err(e);
            }
            _ => return Err(BrokerError::Decode("the renewal answer held no new token".into())),
        };
        let client_matches = v.get("dhanClientId").and_then(|c| c.as_str().map(str::to_string).or_else(|| c.as_i64().map(|n| n.to_string()))).map(|c| c.trim() == self.client_id.expose());
        let expiry_time = v.get("expiryTime").and_then(Value::as_str).and_then(ist_datetime_ms);
        Ok(Renewal { token, expiry_time, client_matches })
    }

    /// One intraday request: bars of `minutes` from `from` to `to` (IST day
    /// numbers, both included), as sent, oldest first.
    pub async fn intraday(&self, segment: &str, security_id: &str, instrument: &str, minutes: u32, from: i64, to: i64) -> Result<Vec<Candle>> {
        let body = json!({
            "securityId": security_id,
            "exchangeSegment": segment,
            "instrument": instrument,
            "interval": minutes.to_string(),
            "oi": false,
            "fromDate": date(from),
            "toDate": date(to),
        });
        candles(&self.post("/charts/intraday", &body, false).await?, intraday_time)
    }

    /// One daily request: days `from` up to `to_excl` (day numbers, the last excluded).
    pub async fn daily(&self, segment: &str, security_id: &str, instrument: &str, from: i64, to_excl: i64) -> Result<Vec<Candle>> {
        let body = json!({
            "securityId": security_id,
            "exchangeSegment": segment,
            "instrument": instrument,
            "expiryCode": 0,
            "oi": false,
            "fromDate": date(from),
            "toDate": date(to_excl),
        });
        candles(&self.post("/charts/historical", &body, false).await?, daily_time)
    }

    /// Bars of `interval` opening in `[from_ms, to_ms)`, oldest first, each once:
    /// intraday in requests of at most 90 days and inside the session only,
    /// daily (opening at UTC midnight of the IST date) in one.
    pub async fn history(&self, instrument: &Instrument, interval: Interval, from_ms: i64, to_ms: i64) -> Result<Vec<Candle>> {
        let (segment, security_id) = split_id(&instrument.id).ok_or_else(|| BrokerError::NotFound(instrument.id.to_string()))?;
        let kind = instrument_kind(instrument.segment, segment);
        if from_ms >= to_ms {
            return Ok(Vec::new());
        }
        let mut bars: BTreeMap<i64, Candle> = BTreeMap::new();
        if interval == Interval::D1 {
            let first = from_ms.div_euclid(DAY) + i64::from(from_ms.rem_euclid(DAY) != 0);
            let to_excl = to_ms.div_euclid(DAY) + i64::from(to_ms.rem_euclid(DAY) != 0);
            if first < to_excl {
                for c in no_data_empty(self.daily(segment, security_id, kind, first, to_excl).await)? {
                    bars.insert(c.open_time, c);
                }
            }
        } else {
            let minutes = minutes(interval).ok_or(BrokerError::Unsupported("this interval"))?;
            for (from, to) in chunks(ist_day(from_ms), ist_day(to_ms - 1), MAX_INTRADAY_DAYS) {
                for c in no_data_empty(self.intraday(segment, security_id, kind, minutes, from, to).await)? {
                    if in_session(c.open_time) {
                        bars.insert(c.open_time, c);
                    }
                }
            }
        }
        Ok(bars.into_values().filter(|c| c.open_time >= from_ms && c.open_time < to_ms).collect())
    }

    /// Last price and the day's OHLC of up to any number of instruments, in
    /// requests of 1,000 (one a second, by the `dhan-quote` bucket). Unknown
    /// ids are simply absent.
    pub async fn ohlc(&self, ids: &[InstrumentId]) -> Result<HashMap<InstrumentId, Ohlc>> {
        let mut out = HashMap::new();
        for chunk in ids.chunks(MAX_QUOTE_IDS) {
            let mut body: BTreeMap<&str, Vec<u64>> = BTreeMap::new();
            for id in chunk {
                if let Some((seg, sec)) = split_id(id) {
                    body.entry(seg).or_default().push(sec.parse().unwrap_or_default());
                }
            }
            if body.is_empty() {
                continue;
            }
            let text = self.post("/marketfeed/ohlc", &json!(body), true).await?;
            let v: Value = serde_json::from_str(&text).map_err(|e| BrokerError::Decode(format!("quote answer: {e}")))?;
            let f = |v: &Value, k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
            for (seg, by_id) in v.get("data").and_then(Value::as_object).into_iter().flatten() {
                for (sec, q) in by_id.as_object().into_iter().flatten() {
                    let o = q.get("ohlc").unwrap_or(&Value::Null);
                    let quote = Ohlc { ltp: f(q, "last_price"), open: f(o, "open"), high: f(o, "high"), low: f(o, "low"), close: f(o, "close") };
                    out.insert(InstrumentId(format!("{seg}:{sec}")), quote);
                }
            }
        }
        Ok(out)
    }

    /// Full quotes of up to any number of instruments (`/marketfeed/quote`): the
    /// day's OHLC, volume, VWAP and last trade time, in requests of 1,000 (one a
    /// second, by the `dhan-quote` bucket). Unknown ids are simply absent.
    pub async fn quote(&self, ids: &[InstrumentId]) -> Result<HashMap<InstrumentId, Quote>> {
        let mut out = HashMap::new();
        for chunk in ids.chunks(MAX_QUOTE_IDS) {
            let mut body: BTreeMap<&str, Vec<u64>> = BTreeMap::new();
            for id in chunk {
                if let Some((seg, sec)) = split_id(id) {
                    body.entry(seg).or_default().push(sec.parse().unwrap_or_default());
                }
            }
            if body.is_empty() {
                continue;
            }
            let text = self.post("/marketfeed/quote", &json!(body), true).await?;
            out.extend(quotes_of(&text)?);
        }
        Ok(out)
    }
}

/// A `/marketfeed/quote` answer, by instrument.
pub fn quotes_of(text: &str) -> Result<HashMap<InstrumentId, Quote>> {
    let v: Value = serde_json::from_str(text).map_err(|e| BrokerError::Decode(format!("quote answer: {e}")))?;
    let f = |v: &Value, k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let mut out = HashMap::new();
    for (seg, by_id) in v.get("data").and_then(Value::as_object).into_iter().flatten() {
        for (sec, q) in by_id.as_object().into_iter().flatten() {
            let o = q.get("ohlc").unwrap_or(&Value::Null);
            let quote = Quote {
                ltp: f(q, "last_price"),
                open: f(o, "open"),
                high: f(o, "high"),
                low: f(o, "low"),
                close: f(o, "close"),
                volume: f(q, "volume"),
                average: f(q, "average_price"),
                last_trade: q.get("last_trade_time").and_then(Value::as_str).and_then(quote_time_ms),
            };
            out.insert(InstrumentId(format!("{seg}:{sec}")), quote);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tradoor_core::time::days_from_civil;

    const RELIANCE_5M: &str = include_str!("../../tests/fixtures/dhan/intraday-reliance-5m-20261214.json");
    const NIFTY_5M: &str = include_str!("../../tests/fixtures/dhan/intraday-nifty-5m-20261214.json");
    const RELIANCE_1D: &str = include_str!("../../tests/fixtures/dhan/daily-reliance-20261201-20261212.json");

    #[test]
    fn a_corrupt_timestamp_is_skipped_not_overflowed() {
        let body = r#"{"open":[1,2],"high":[1,2],"low":[1,2],"close":[1,2],"volume":[1,2],"timestamp":[1.7967015E9,9.3E18]}"#;
        for time in [intraday_time as fn(i64) -> i64, daily_time] {
            let bars = candles(body, time).unwrap();
            assert_eq!(bars.len(), 1);
        }
        assert_eq!(intraday_time(i64::MAX), i64::MAX);
        let _ = daily_time(i64::MAX);
    }

    #[test]
    fn chart_answers_read_with_float_timestamps() {
        let bars = candles(RELIANCE_5M, intraday_time).unwrap();
        assert_eq!(bars.len(), 75);
        // 2026-12-14 09:15 IST = 03:45 UTC.
        let open = days_from_civil(2026, 12, 14) * DAY + (3 * 60 + 45) * MINUTE;
        assert_eq!(bars[0].open_time, open);
        assert_eq!((bars[0].open, bars[0].volume.fract()), (1285.5, 0.0));
        assert_eq!(bars[74].open_time, open + 74 * 5 * MINUTE, "the last bar opens 15:25 IST");
        assert!(bars.iter().all(|c| in_session(c.open_time)));

        // NIFTY's answer ends with a flat bar at the time of its last tick, after hours.
        let nifty = candles(NIFTY_5M, intraday_time).unwrap();
        assert_eq!(nifty.len(), 76);
        let last = nifty.last().unwrap();
        assert!(!in_session(last.open_time) && last.open == last.close && last.volume == 0.0);
        assert_eq!(nifty.iter().filter(|c| in_session(c.open_time)).count(), 75);
    }

    #[test]
    fn daily_bars_open_at_utc_midnight_of_their_date() {
        let bars = candles(RELIANCE_1D, daily_time).unwrap();
        assert_eq!(bars.len(), 9);
        assert_eq!(bars[0].open_time, days_from_civil(2026, 12, 1) * DAY);
        assert_eq!(bars[8].open_time, days_from_civil(2026, 12, 11) * DAY);
        assert_eq!(bars[0].volume, 20_591_561.0, "2.0591561E7");
    }

    #[test]
    fn older_history_reads_already_adjusted_in_price_raw_in_volume() {
        // RELIANCE's 1:1 bonuses (ex 7 Sep 2017, 28 Oct 2024): no step either time.
        for body in [include_str!("../../tests/fixtures/dhan/daily-reliance-20170828-20170919.json"), include_str!("../../tests/fixtures/dhan/daily-reliance-20241022-20241104.json")] {
            let bars = candles(body, daily_time).unwrap();
            assert!(bars.windows(2).all(|w| (w[1].close / w[0].close - 1.0).abs() < 0.05));
        }
        let oct = candles(include_str!("../../tests/fixtures/dhan/daily-reliance-20241022-20241104.json"), daily_time).unwrap();
        assert_eq!(oct.iter().find(|c| c.open_time == days_from_civil(2024, 10, 25) * DAY).map(|c| c.close), Some(1327.85), "NSE's 2655.70 halved");
        // TATASTEEL's 1:10 split (28 Jul 2022): prices adjusted, volumes not.
        let tata = candles(include_str!("../../tests/fixtures/dhan/daily-tatasteel-20220725-20220729.json"), daily_time).unwrap();
        assert_eq!(tata[3].open_time, days_from_civil(2022, 7, 28) * DAY);
        assert!((tata[3].close / tata[2].close - 1.0).abs() < 0.06 && tata[3].volume / tata[2].volume > 20.0);
        // The first 5m bars Dhan has: 3 April 2017, 09:15 IST.
        let first = candles(include_str!("../../tests/fixtures/dhan/intraday-reliance-5m-20170403.json"), intraday_time).unwrap();
        assert_eq!(first[0].open_time, days_from_civil(2017, 4, 3) * DAY + (3 * 60 + 45) * MINUTE);
        assert!(first.iter().all(|c| in_session(c.open_time)));
        assert_eq!(first.len(), 225);
    }

    #[test]
    fn ranges_chunk_to_ninety_days() {
        assert_eq!(chunks(0, 0, 90), vec![(0, 0)]);
        assert_eq!(chunks(0, 90, 90), vec![(0, 90)]);
        assert_eq!(chunks(0, 91, 90), vec![(0, 90), (91, 91)]);
        assert_eq!(chunks(10, 300, 90), vec![(10, 100), (101, 191), (192, 282), (283, 300)]);
        assert!(chunks(5, 4, 90).is_empty());
        assert_eq!(date(days_from_civil(2026, 9, 5)), "2026-09-05");
    }

    #[test]
    fn errors_in_every_shape() {
        let dh905 = include_str!("../../tests/fixtures/dhan/error-dh905.json");
        assert!(matches!(error_of(400, dh905, 0), BrokerError::Upstream { status: 400, ref code, .. } if code == "DH-905"));
        assert_eq!(error_of(401, r#"{"errorType":"Invalid_Authentication","errorCode":"DH-901","errorMessage":"x"}"#, 0), BrokerError::Auth { expired: true });
        assert_eq!(error_of(401, r#"{"data":{"807":"Access token is expired"},"status":"failed"}"#, 0), BrokerError::Auth { expired: true });
        assert_eq!(error_of(401, r#"{"Data":{"809":"bad"},"status":"failed"}"#, 0), BrokerError::Auth { expired: false });
        assert!(matches!(error_of(401, r#"{"Data":{"810":"ClientId is invalid"},"status":"failed"}"#, 0), BrokerError::Upstream { ref code, .. } if code == "810"));
        assert_eq!(error_of(429, r#"{"data":{"805":"Too many requests."},"status":"failed"}"#, 700), BrokerError::RateLimited { retry_ms: 700 });
        assert_eq!(error_of(429, r#"{"status":"failure","errorType":"RATE_LIMIT_ERROR","errorCode":"RL001","errorMessage":"x"}"#, 5), BrokerError::RateLimited { retry_ms: 5 });
        assert_eq!(error_of(429, "<html>", 5), BrokerError::RateLimited { retry_ms: 5 });
        assert_eq!(error_of(401, "", 0), BrokerError::Auth { expired: false });
        // A token Dhan no longer takes, as `/charts/historical`, `/profile` and `/positions` answered it live.
        assert_eq!(error_of(400, r#"{"errorType":"Order_Error","errorCode":"DH-906","errorMessage":"Invalid Token"}"#, 0), BrokerError::Auth { expired: false });
        assert!(matches!(error_of(400, r#"{"errorType":"Order_Error","errorCode":"DH-906","errorMessage":"Market is Closed!"}"#, 0), BrokerError::Upstream { ref code, .. } if code == "DH-906"));
        assert!(matches!(error_of(502, "bad gateway", 0), BrokerError::Upstream { status: 502, .. }));
    }

    #[test]
    fn a_full_quote_reads_its_day() {
        let body = r#"{"data":{"NSE_EQ":{"2885":{"average_price":1284.12,"last_price":1283.7,"last_quantity":5,"last_trade_time":"14/12/2026 15:59:46","volume":9876543,"net_change":0,"ohlc":{"open":1285.5,"close":1283.7,"high":1294.1,"low":1276.8},"52_week_high":1600}},"IDX_I":{"13":{"last_price":25931.5,"volume":0,"average_price":0,"last_trade_time":"14/12/2026 19:45:23","ohlc":{"open":26000,"close":25931.5,"high":26050,"low":25900}}}},"status":"success"}"#;
        let q = quotes_of(body).unwrap();
        let rel = q[&InstrumentId::from("NSE_EQ:2885")];
        assert_eq!((rel.open, rel.high, rel.low, rel.close, rel.volume, rel.average), (1285.5, 1294.1, 1276.8, 1283.7, 9_876_543.0, 1284.12));
        // 15:59:46 IST = 10:29:46 UTC.
        assert_eq!(rel.last_trade, Some(days_from_civil(2026, 12, 14) * DAY + (10 * 60 + 29) * MINUTE + 46_000));
        assert_eq!(q[&InstrumentId::from("IDX_I:13")].volume, 0.0);
        assert_eq!(quote_time_ms("garbage"), None);
    }

    #[test]
    fn expiry_time_is_read_as_ist() {
        // 2025-01-01 09:00 IST = 03:30 UTC.
        let at = days_from_civil(2025, 1, 1) * DAY + (3 * 60 + 30) * MINUTE;
        assert_eq!(ist_datetime_ms("2025-01-01T09:00:00.000"), Some(at));
        assert_eq!(ist_datetime_ms("2025-01-01T09:00:00"), Some(at));
        assert_eq!(ist_datetime_ms("2025-01-01 09:00"), Some(at));
        assert_eq!(ist_datetime_ms("2025-13-01T09:00:00"), None);
        assert_eq!(ist_datetime_ms("tomorrow"), None);
    }

    #[test]
    fn the_session_is_half_open() {
        let day = days_from_civil(2026, 12, 14) * DAY;
        assert!(in_session(day + SESSION_OPEN - IST_MS));
        assert!(!in_session(day + SESSION_OPEN - IST_MS - MINUTE));
        assert!(!in_session(day + SESSION_CLOSE - IST_MS));
        assert_eq!(ist_day(day + 18 * 60 * MINUTE + 30 * MINUTE), days_from_civil(2026, 12, 15), "00:00 IST is the next day");
    }
}
