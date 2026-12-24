//! `/api/stops`: the stop the owner plans for a stock he holds, drawn on its
//! chart ("My position") and used by Holdings. **A plan, never an order**:
//! nothing here reaches a broker, and no part of the server acts on it.
//!
//! - `GET` answers `{stops: {key: {price, on, how, symbol, isin, alert, now, moved}}}`:
//!   the price as set on day `on`, and `now`, what it is after the splits and
//!   bonuses since (tradebook/context.rs); `moved` where a rights issue or demerger
//!   has moved the price since, which nothing here allows for.
//! - `PUT /{key}` `{price, how, symbol, isin, alert}` sets one, as of today in India;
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

/// A stop as the page is told it: with its price after the splits and bonuses since.
fn told(s: &Stop, prices: &dyn Prices) -> Value {
    let since = parse_day(&s.on).unwrap_or(i64::MAX);
    let events = prices.find(&[(s.symbol.clone(), s.isin.clone())]).map(|f| f.events).unwrap_or_default();
    let after = || events.iter().filter(|e| e.day > since);
    let factor: f64 = after().filter(|e| e.kind != Kind::Other).map(|e| e.factor).product();
    let moved = after().any(|e| e.kind == Kind::Other && (1.0 - e.factor).abs() > MOVED);
    let mut v = serde_json::to_value(s).unwrap_or(Value::Null);
    v["now"] = json!((s.price * factor * 100.0).round() / 100.0);
    v["moved"] = json!(moved);
    v
}

#[derive(Clone)]
pub struct StopsApi {
    pub stops: Arc<Stops>,
    pub prices: Arc<dyn Prices>,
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
    let v = tokio::task::spawn_blocking(move || f(&api.stops).map(|all| all.iter().map(|(k, s)| (k.clone(), told(s, api.prices.as_ref()))).collect::<BTreeMap<_, _>>()))
        .await
        .map_err(|_| failed("the stops could not be read".into()))?
        .map_err(failed)?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(json!({ "stops": v }))).into_response())
}

async fn list(State(api): State<StopsApi>, headers: HeaderMap) -> ApiResult<Response> {
    answer(api, headers, Stops::all).await
}

async fn save(State(api): State<StopsApi>, Part(key): Part<String>, headers: HeaderMap, body: axum::body::Bytes) -> ApiResult<Response> {
    let on = day_str(day_of_ms(tradoor_store::now_ms()));
    // Who is asking first; then what for.
    let (caller, account) = (api.auth)(headers.clone()).await;
    owner_only(caller, account.as_deref(), "keep a stop here")?;
    if !key_ok(&key) {
        return Err(ApiError::bad_request("no such stock"));
    }
    let stop: Stop = serde_json::from_slice(&body).map_err(|_| ApiError::bad_request("that is not a stop"))?;
    stop.check().map_err(ApiError::bad_request)?;
    answer(api, headers, move |s| s.set(&key, Some(Stop { on, ..stop }))).await
}

async fn forget(State(api): State<StopsApi>, Part(key): Part<String>, headers: HeaderMap) -> ApiResult<Response> {
    answer(api, headers, move |s| s.set(&key, None)).await
}

#[cfg(test)]
mod tests;
