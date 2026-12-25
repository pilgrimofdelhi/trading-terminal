//! `/api/stops`: the stop the owner plans for a stock he holds, drawn on its
//! chart ("My position") and used by Holdings. **A plan, never an order**:
//! nothing here reaches a broker. A stop is one price, or a trailing one
//! (`trail`: its rule, and the look at each day's close that tells its owner).
//!
//! - `GET` answers `{stops: {key: {price, on, how, symbol, isin, alert, now, moved, close, trail?}}, tells}`:
//!   the price as set on day `on`, and `now`, what it is after the splits and
//!   bonuses since (tradebook/context.rs), or a trailing one's level for the next close;
//!   `moved` where a rights issue or demerger has moved the price since, which nothing
//!   here allows for; `close`, the last one in, `{day, price, under}`. `tells`: whether
//!   there is anywhere to tell him.
//! - `PUT /{key}` `{price, how, symbol, isin, alert, was?, atPrice?}` sets one: in the terms of
//!   the stop the page showed (`was`), else of the price beside it (`atPrice`), as a price
//!   alert is (splits.rs), so that the two stay at one price over a split's ex-date;
//!   with `trail: {first, trail, avg, since}` a trailing one. `DELETE /{key}` forgets it.
//! - `PUT` `{stops: {key: stop or null}}` sets or forgets several at once.
//! - `PUT /held` `{held: {key: {avg, since, entry} or null}}`: what a page finds he holds now, for
//!   the trailing ones alone: a changed average, or nothing left (null).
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
use super::trail::{self, Trail};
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
    /// How it was chosen, for the page to say: `price`, `10%`, `50-day`, `trail`.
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
    /// A trailing stop's rule. `price` is then its level at the last look: a server of before this kind reads the row as a
    /// fixed stop there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trail: Option<Trail>,
}

/// What a page finds held of a stock now: his average, the first buy of it, and the day the position was begun.
#[derive(Clone, Default, Deserialize)]
struct Held {
    avg: f64,
    since: Option<String>,
    entry: Option<String>,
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
        self.trail.as_ref().map_or(Ok(()), Trail::check)
    }

    /// What its prices are scaled by today.
    pub fn factor(&self, prices: &dyn Prices, today: &Today, now: i64) -> f64 {
        let whole = Stop { price: 1e6, trail: None, ..self.clone() };
        now_of(&whole, prices, today, now) / 1e6
    }
}

fn key_ok(key: &str) -> bool {
    (1..=80).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_alphanumeric() || b":_&.-".contains(&b))
}

pub type All = BTreeMap<String, Stop>;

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

    /// `f`'s change to them, written only where it is one; what is kept after, and `f`'s answer.
    pub fn change<R>(&self, f: impl FnOnce(&mut All) -> R) -> Result<(All, R), String> {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let before = self.read()?;
        let mut all = before.clone();
        let r = f(&mut all);
        if all == before {
            return Ok((all, r));
        }
        if all.len() > MOST {
            return Err(format!("no more than {MOST} stops are kept"));
        }
        let bytes = serde_json::to_vec(&all).map_err(|e| e.to_string())?;
        tradoor_brokers::config::write_private(&self.path, &bytes).map_err(|e| format!("the stop could not be saved ({})", e.kind()))?;
        Ok((all, r))
    }

    /// One set, or forgotten; what is kept after.
    #[cfg(test)]
    pub fn set(&self, key: &str, stop: Option<Stop>) -> Result<All, String> {
        let put = |all: &mut All| match stop {
            Some(s) => all.insert(key.to_string(), s),
            None => all.remove(key),
        };
        self.change(put).map(|(all, _)| all)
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

/// A trailing stop with this average, in its terms: as a line drawn at the price he paid would be.
fn averaged(mut stop: Stop, avg: f64, prices: &dyn Prices, today: &Today, now: i64) -> Stop {
    let day = day_of_ms(now);
    (stop.on, stop.base) = (day_str(day), Vec::new());
    if let Some((a, _)) = prices.find(&[(stop.symbol.clone(), stop.isin.clone())]).and_then(|f| today(&f.symbol)) {
        let put = splits::put_down(&a, &[avg], day);
        (stop.on, stop.base) = (day_str(put.basis), put.base);
    }
    if let Some(t) = stop.trail.as_mut() {
        t.avg = avg;
    }
    stop
}

/// A trailing stop after what he holds has changed: the average followed, the day it counts from never later. `None`: nothing held.
fn followed(s: &Stop, held: Option<&Held>, prices: &dyn Prices, today: &Today, now: i64) -> Stop {
    let mut s = s.clone();
    let Some(t) = s.trail.as_mut() else { return s };
    let Some(h) = held.filter(|h| h.avg.is_finite() && h.avg > 0.0 && h.avg < 1e9) else {
        t.gone |= held.is_none();
        return s;
    };
    let day = |d: &Option<String>| d.as_deref().and_then(parse_day);
    let since = parse_day(&t.since);
    // Sold out since, and bought again: another position, which this was not planned for. Asleep already, only a position
    // known to be the old one wakes it (a broker that had answered short).
    let entry = day(&h.entry);
    if entry.zip(since).is_some_and(|(e, s)| e > s) || (t.gone && entry.is_none()) {
        t.gone = true;
        return s;
    }
    if let Some(d) = day(&h.since).filter(|d| since.is_none_or(|s| *d < s)) {
        t.since = day_str(d);
    }
    // Under it already by his average of before: he has been told, or was as he set it.
    let factor = s.factor(prices, today, now);
    let t = s.trail.as_ref().expect("it has one");
    let closes = prices.find(&[(s.symbol.clone(), s.isin.clone())]).map(|f| trail::closes(&f.symbol, prices, today, now)).unwrap_or_default();
    let w = trail::walk(t, t.avg * factor, &closes);
    let knew = w.under && w.crossed.last().is_none_or(|c| t.told.contains(&day_str(c.day)));
    let mut s = averaged(s, h.avg, prices, today, now);
    trail::begun(&mut s, prices, today, now, Some(knew));
    s
}

/// A stop put down now, in its terms: as an alert's price is, moved or set.
fn put_down(mut stop: Stop, said: &Said, before: Option<&Stop>, prices: &dyn Prices, today: &Today, now: i64) -> Stop {
    let day = day_of_ms(now);
    stop.on = day_str(day);
    stop.base = Vec::new();
    // What the server alone keeps of a trailing one starts afresh.
    if let Some(t) = stop.trail.as_mut() {
        (t.told, t.known, t.gone) = (Vec::new(), false, false);
        let avg = t.avg;
        let mut stop = averaged(stop, avg, prices, today, now);
        trail::begun(&mut stop, prices, today, now, None);
        return stop;
    }
    // One typed over a trailing one is a price of its own: the level it stood at is no price put down.
    let before = before.filter(|b| b.trail.is_none());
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
    let mut level = now_of(s, prices, today, now);
    let found = prices.find(&[(s.symbol.clone(), s.isin.clone())]);
    let closes = found.map(|f| trail::closes(&f.symbol, prices, today, now)).unwrap_or_default();
    if let Some(t) = &s.trail {
        let avg = t.avg * s.factor(prices, today, now);
        let w = trail::walk(t, avg, &closes);
        level = w.level;
        let day = |d: i64| day_str(d);
        v["trail"] = json!({
            "first": t.first, "trail": t.trail, "avg": (avg * 100.0).round() / 100.0, "since": t.since, "gone": t.gone,
            "high": w.high.map(|(d, c)| json!({ "day": day(d), "price": c })),
            "sold": w.sold.map(|u| json!({ "day": day(u.day), "price": u.close })),
        });
    }
    v["now"] = json!(level);
    v["moved"] = json!(moved);
    v["close"] = json!(closes.last().map(|&(d, c)| json!({ "day": day_str(d), "price": c, "under": c <= level })));
    v
}

pub type Linked = Arc<dyn Fn(String) -> tradoor_brokers::BoxFuture<'static, bool> + Send + Sync>;

#[derive(Clone)]
pub struct StopsApi {
    pub stops: Arc<Stops>,
    pub prices: Arc<dyn Prices>,
    pub today: Today,
    pub auth: Auth,
    /// Whether an account has anywhere a message reaches.
    pub linked: Linked,
}

pub fn router<S>(api: StopsApi) -> Router<S> {
    Router::new().route("/stops", get(list).put(several)).route("/stops/held", put(held)).route("/stops/{key}", put(save).delete(forget)).with_state(api)
}

/// `f` for the owner, off the async threads, and the stops it leaves.
async fn answer(api: StopsApi, headers: HeaderMap, f: impl FnOnce(&Stops) -> Result<All, String> + Send + 'static) -> ApiResult<Response> {
    let (caller, account) = (api.auth)(headers).await;
    let owner = owner_only(caller, account.as_deref(), "keep a stop here")?;
    let tells = (api.linked)(owner.to_string()).await;
    let failed = |e: String| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e);
    let v = tokio::task::spawn_blocking(move || f(&api.stops).map(|all| all.iter().map(|(k, s)| (k.clone(), told(s, api.prices.as_ref(), &api.today, tradoor_store::now_ms()))).collect::<BTreeMap<_, _>>()))
        .await
        .map_err(|_| failed("the stops could not be read".into()))?
        .map_err(failed)?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(json!({ "stops": v, "tells": tells }))).into_response())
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
    let stop = asked(serde_json::from_slice(&body).map_err(|_| ApiError::bad_request("that is not a stop"))?)?;
    put_all(api, headers, BTreeMap::from([(key, Some(stop))])).await
}

/// A stop as a page sends it, and what it says besides.
fn asked(body: Value) -> ApiResult<(Stop, Said)> {
    let said: Said = serde_json::from_value(body.clone()).unwrap_or_default();
    let stop: Stop = serde_json::from_value(body).map_err(|_| ApiError::bad_request("that is not a stop"))?;
    stop.check().map_err(ApiError::bad_request)?;
    Ok((stop, said))
}

async fn put_all(api: StopsApi, headers: HeaderMap, list: BTreeMap<String, Option<(Stop, Said)>>) -> ApiResult<Response> {
    let (prices, today) = (api.prices.clone(), api.today.clone());
    answer(api, headers, move |s| {
        let now = tradoor_store::now_ms();
        s.change(|all| {
            for (key, stop) in list {
                match stop {
                    Some((stop, said)) => {
                        let stop = put_down(stop, &said, all.get(&key), prices.as_ref(), &today, now);
                        all.insert(key, stop);
                    }
                    None => drop(all.remove(&key)),
                }
            }
        })
        .map(|(all, ())| all)
    })
    .await
}

/// A body's list by stock, for the owner alone.
async fn listed(api: &StopsApi, headers: &HeaderMap, body: &[u8], name: &str) -> ApiResult<BTreeMap<String, Value>> {
    let (caller, account) = (api.auth)(headers.clone()).await;
    owner_only(caller, account.as_deref(), "keep a stop here")?;
    let list: BTreeMap<String, Value> = serde_json::from_slice::<Value>(body).ok().and_then(|mut v| serde_json::from_value(v[name].take()).ok()).ok_or_else(|| ApiError::bad_request("that is no list of stops"))?;
    if list.len() > MOST || list.keys().any(|k| !key_ok(k)) {
        return Err(ApiError::bad_request("no such stock"));
    }
    Ok(list)
}

async fn several(State(api): State<StopsApi>, headers: HeaderMap, body: axum::body::Bytes) -> ApiResult<Response> {
    let list = listed(&api, &headers, &body, "stops").await?;
    let list = list.into_iter().map(|(k, v)| Ok((k, if v.is_null() { None } else { Some(asked(v)?) }))).collect::<ApiResult<_>>()?;
    put_all(api, headers, list).await
}

async fn held(State(api): State<StopsApi>, headers: HeaderMap, body: axum::body::Bytes) -> ApiResult<Response> {
    let list = listed(&api, &headers, &body, "held").await?;
    let list = list.into_iter().map(|(k, v)| Ok((k, serde_json::from_value::<Option<Held>>(v).map_err(|_| ApiError::bad_request("that is no holding"))?))).collect::<ApiResult<BTreeMap<_, _>>>()?;
    let (prices, today) = (api.prices.clone(), api.today.clone());
    answer(api, headers, move |s| {
        let now = tradoor_store::now_ms();
        s.change(|all| {
            for (key, h) in &list {
                if let Some(stop) = all.get_mut(key).filter(|s| s.trail.is_some()) {
                    *stop = followed(stop, h.as_ref(), prices.as_ref(), &today, now);
                }
            }
        })
        .map(|(all, ())| all)
    })
    .await
}

async fn forget(State(api): State<StopsApi>, Part(key): Part<String>, headers: HeaderMap) -> ApiResult<Response> {
    put_all(api, headers, BTreeMap::from([(key, None)])).await
}

#[cfg(test)]
mod tests;
