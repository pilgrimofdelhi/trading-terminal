//! `/api/stops`: the stop the owner plans for a stock he holds, drawn on its
//! chart ("My position") and used by Holdings. **A plan, never an order**:
//! nothing here reaches a broker, and no part of the server acts on it.
//!
//! - `GET` answers `{stops: {key: {price, on, how, symbol, isin, alert, now, moved}}}`:
//!   the price as set on day `on`, and `now`, what it is after the splits and
//!   bonuses since (tradebook/context.rs); `moved` where a rights issue or demerger
//!   has moved the price since, which nothing here allows for.
//! - `PUT /{key}` `{price, how, symbol, isin, alert, was?, atPrice?}` sets one: in the terms of
//!   the stop the page showed (`was`), else of the price beside it (`atPrice`), as a price
//!   alert is (splits.rs), so that the two stay at one price over a split's ex-date;
//!   `DELETE /{key}` forgets it.
//!
//! A key is the page's name of the stock: its ISIN's company, or its market (web
//! lib/my-stops). The owner's alone, `private, no-store`, and never in a log. The
//! file is `{data}/journal/stops.json`, 0600, written whole; one that cannot be
//! read is left alone and said, never written over.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::extract::{Path as Part, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tradoor_edgelab::data::{day_of_ms, day_str, parse_day};

use super::context::{Kind, Prices};
use crate::api::{ApiError, ApiResult};
use crate::brokers::owner_only;
use crate::splits::{self, Action, Actions, Own};
use crate::trade::api::Auth;

/// The most kept: far more stocks than anybody holds.
const MOST: usize = 2_000;
/// A rights issue or demerger that moved the price by more than this is said.
const MOVED: f64 = 0.05;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stop {
    pub price: f64,
    /// The day it was set, `YYYY-MM-DD` in India: splits after it apply.
    #[serde(default)]
    pub on: String,
    /// How it was chosen, for the page to say: `price`, `10%`, `50-day`.
    #[serde(default)]
    pub how: String,
    #[serde(default)]
    pub symbol: String,
    #[serde(default)]
    pub isin: String,
    /// The price alert that goes with it, if any (`/api/alerts`).
    #[serde(default)]
    pub alert: Option<i64>,
    /// The splits already in the price when it was set, late ones (`splits::Put`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub base: Vec<Action>,
}

/// What a page says of a stop besides: the one it showed, and the stock's price it showed.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Said {
    was: Option<f64>,
    at_price: Option<f64>,
}

impl Stop {
    fn check(&self) -> Result<(), &'static str> {
        let word = |s: &str, max: usize| s.len() <= max && s.bytes().all(|b| (0x20..0x7f).contains(&b));
        if !(self.price.is_finite() && self.price > 0.0 && self.price < 1e9) {
            return Err("a stop is a price above zero");
        }
        if !word(&self.how, 20) || !word(&self.symbol, 60) || !word(&self.isin, 12) {
            return Err("that is not a stop");
        }
        Ok(())
    }
}

fn key_ok(key: &str) -> bool {
    (1..=80).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_alphanumeric() || b":_&.-".contains(&b))
}

type All = BTreeMap<String, Stop>;

pub struct Stops {
    path: PathBuf,
    /// One reader or writer at a time.
    turn: Mutex<()>,
}

impl Stops {
    pub fn new(data_dir: &Path) -> Arc<Self> {
        Arc::new(Self { path: data_dir.join("journal").join("stops.json"), turn: Mutex::new(()) })
    }

    fn read(&self) -> Result<All, String> {
        match std::fs::read(&self.path) {
            Ok(b) => serde_json::from_slice(&b).map_err(|_| "the saved stops cannot be read: nothing was changed".to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(All::new()),
            Err(e) => Err(format!("the stops could not be read from the disk ({})", e.kind())),
        }
    }

    pub fn all(&self) -> Result<All, String> {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        self.read()
    }

    /// One set, or forgotten; what is kept after.
    pub fn set(&self, key: &str, stop: Option<Stop>) -> Result<All, String> {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = self.read()?;
        match stop {
            Some(s) => all.insert(key.to_string(), s),
            None => all.remove(key),
        };
        if all.len() > MOST {
            return Err(format!("no more than {MOST} stops are kept"));
        }
        let bytes = serde_json::to_vec(&all).map_err(|e| e.to_string())?;
        tradoor_brokers::config::write_private(&self.path, &bytes).map_err(|e| format!("the stop could not be saved ({})", e.kind()))?;
        Ok(all)
    }
}

/// A stock's splits, by its symbol here (`AAA_NS`), and the server's trades of it today.
pub type Today = Arc<dyn Fn(&str) -> Option<(Actions, Own)> + Send + Sync>;

/// A stop's price today: by the splits its alert goes by, where they are known; else those of the context, once built.
fn now_of(s: &Stop, prices: &dyn Prices, today: &Today, now: i64) -> f64 {
    let since = parse_day(&s.on).unwrap_or(i64::MAX);
    let Some(found) = prices.find(&[(s.symbol.clone(), s.isin.clone())]) else { return s.price };
    match today(&found.symbol) {
        Some((a, own)) if since < i64::MAX => splits::carried(&a, own, day_of_ms(now), s.price, since, &s.base),
        _ => {
            let factor: f64 = found.events.iter().filter(|e| e.day > since && e.kind != Kind::Other).map(|e| e.factor).product();
            (s.price * factor * 100.0).round() / 100.0
        }
    }
}

/// A stop put down now, in its terms: as an alert's price is, moved or set.
fn put_down(mut stop: Stop, said: &Said, before: Option<&Stop>, prices: &dyn Prices, today: &Today, now: i64) -> Stop {
    let day = day_of_ms(now);
    stop.on = day_str(day);
    stop.base = Vec::new();
    let Some((a, own)) = prices.find(&[(stop.symbol.clone(), stop.isin.clone())]).and_then(|f| today(&f.symbol)) else { return stop };
    let put = match before {
        Some(b) => {
            let was = now_of(b, prices, today, now);
            let kept = splits::Kept { now: was, first: (b.price != was).then_some(b.price), basis: parse_day(&b.on), base: b.base.clone(), since: Vec::new(), start: None };
            match splits::edited(&a, own, day, stop.price, said.was, &kept, said.at_price) {
                Some(put) => put,
                // The same stop, kept again: as it was put down.
                None => return Stop { price: b.price, on: b.on.clone(), base: b.base.clone(), ..stop },
            }
        }
        None => splits::set(&a, own, day, stop.price, said.at_price),
    };
    (stop.on, stop.base) = (day_str(put.basis), put.base);
    stop
}

/// A stop as the page is told it: with its price after the splits and bonuses since.
fn told(s: &Stop, prices: &dyn Prices, today: &Today, now: i64) -> Value {
    let since = parse_day(&s.on).unwrap_or(i64::MAX);
    let events = prices.find(&[(s.symbol.clone(), s.isin.clone())]).map(|f| f.events).unwrap_or_default();
    let after = || events.iter().filter(|e| e.day > since);
    let moved = after().any(|e| e.kind == Kind::Other && (1.0 - e.factor).abs() > MOVED);
    let mut v = serde_json::to_value(s).unwrap_or(Value::Null);
    v["now"] = json!(now_of(s, prices, today, now));
    v["moved"] = json!(moved);
    v
}

#[derive(Clone)]
pub struct StopsApi {
    pub stops: Arc<Stops>,
    pub prices: Arc<dyn Prices>,
    pub today: Today,
    pub auth: Auth,
}

pub fn router<S>(api: StopsApi) -> Router<S> {
    Router::new().route("/stops", get(list)).route("/stops/{key}", put(save).delete(forget)).with_state(api)
}

/// `f` for the owner, off the async threads, and the stops it leaves.
async fn answer(api: StopsApi, headers: HeaderMap, f: impl FnOnce(&Stops) -> Result<All, String> + Send + 'static) -> ApiResult<Response> {
    let (caller, account) = (api.auth)(headers).await;
    owner_only(caller, account.as_deref(), "keep a stop here")?;
    let failed = |e: String| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e);
    let v = tokio::task::spawn_blocking(move || f(&api.stops).map(|all| all.iter().map(|(k, s)| (k.clone(), told(s, api.prices.as_ref(), &api.today, tradoor_store::now_ms()))).collect::<BTreeMap<_, _>>()))
        .await
        .map_err(|_| failed("the stops could not be read".into()))?
        .map_err(failed)?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(json!({ "stops": v }))).into_response())
}

async fn list(State(api): State<StopsApi>, headers: HeaderMap) -> ApiResult<Response> {
    answer(api, headers, Stops::all).await
}

async fn save(State(api): State<StopsApi>, Part(key): Part<String>, headers: HeaderMap, body: axum::body::Bytes) -> ApiResult<Response> {
    // Who is asking first; then what for.
    let (caller, account) = (api.auth)(headers.clone()).await;
    owner_only(caller, account.as_deref(), "keep a stop here")?;
    if !key_ok(&key) {
        return Err(ApiError::bad_request("no such stock"));
    }
    let stop: Stop = serde_json::from_slice(&body).map_err(|_| ApiError::bad_request("that is not a stop"))?;
    stop.check().map_err(ApiError::bad_request)?;
    let said: Said = serde_json::from_slice(&body).unwrap_or_default();
    let (prices, today) = (api.prices.clone(), api.today.clone());
    answer(api, headers, move |s| {
        let before = s.all()?.remove(&key);
        s.set(&key, Some(put_down(stop, &said, before.as_ref(), prices.as_ref(), &today, tradoor_store::now_ms())))
    })
    .await
}

async fn forget(State(api): State<StopsApi>, Part(key): Part<String>, headers: HeaderMap) -> ApiResult<Response> {
    answer(api, headers, move |s| s.set(&key, None)).await
}

#[cfg(test)]
mod tests;
