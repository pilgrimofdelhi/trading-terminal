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
//!   What he holds is worked out here (`holding`); the page's `avg`, and the day it is of (`terms`), serve only where it cannot be.
//! - `PUT` `{stops: {key: stop or null}, onlyNew?}` sets or forgets several at once; `onlyNew`, where there is none yet: the
//!   answer's `set` says which.
//! - `POST /undo` `{made: {key: made}}` forgets those set by that and not touched since (`made`, each row's own).
//! - `POST /{key}/checked` `{real}`: a trailing one on hold for an odd price kept again, as a real fall or an adjustment.
//! - `PUT /held`, from pages of before: read and passed over.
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
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tradoor_edgelab::data::{day_of_ms, day_str, parse_day};

use super::context::{Kind, Prices};
use super::holding::{Holdings, Sources};
use super::trail::{self, Trail, World};
use crate::api::{ApiError, ApiResult};
use crate::brokers::owner_only;
use crate::splits::{self, Action, Actions, Own};
use crate::trade::api::Auth;

/// The most kept: far more stocks than anybody holds.
const MOST: usize = 2_000;
/// A rights issue or demerger that moved the price by more than this is said.
const MOVED: f64 = 0.05;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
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
    /// When it was put (epoch ms): Undo takes off only what is still what it set.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub made: i64,
}

fn is_zero(v: &i64) -> bool {
    *v == 0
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

    /// `f`'s change with everything a trailing stop is held against, read for the stocks kept and those in `also` (key, symbol, ISIN).
    pub fn with<R>(&self, prices: &dyn Prices, today: &Today, sources: &Sources, now: i64, also: &[(String, String, String)], f: impl FnOnce(&mut All, &World) -> R) -> Result<(All, R), String> {
        self.change(|all| {
            let mut names: Vec<(String, String, String)> = all.iter().filter(|(_, s)| s.trail.is_some()).map(|(k, s)| (k.clone(), s.symbol.clone(), s.isin.clone())).collect();
            names.extend_from_slice(also);
            let held = if names.is_empty() { Holdings::default() } else { sources.read(prices, |key, t| names.iter().any(|(k, symbol, isin)| k == key || *symbol == t.symbol || (!isin.is_empty() && *isin == t.isin))) };
            let trading = |d: i64| (sources.trading)(d);
            f(all, &World { prices, today, held: &held, trading: &trading, now })
        })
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

/// A stop put down now, in its terms: as an alert's price is, moved or set.
fn put_down(mut stop: Stop, said: &Said, before: Option<&Stop>, prices: &dyn Prices, today: &Today, now: i64) -> Stop {
    let day = day_of_ms(now);
    stop.on = day_str(day);
    stop.base = Vec::new();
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

/// A stop as the page is told it: with its price after the splits and bonuses since, and a trailing one as a look now leaves it.
fn told(key: &str, s: &Stop, w: &World) -> Value {
    let mut s = s.clone();
    let state = trail::update(key, &mut s, w);
    let since = parse_day(&s.on).unwrap_or(i64::MAX);
    let found = w.found(&s);
    let moved = s.trail.is_none() && found.iter().flat_map(|f| &f.events).any(|e| e.day > since && e.kind == Kind::Other && (1.0 - e.factor).abs() > MOVED);
    let mut v = serde_json::to_value(&s).unwrap_or(Value::Null);
    let day = |d: i64| day_str(d);
    let mut level = now_of(&s, w.prices, w.today, w.now);
    let last = match &s.trail {
        Some(_) => state.last,
        None => found.and_then(|f| trail::closes(&f.symbol, &[], w).last().copied()),
    };
    if let (Some(t), Some(walk)) = (&s.trail, &state.walk) {
        level = walk.level;
        v["trail"] = json!({
            "first": t.first, "trail": t.trail, "avg": (state.avg * 100.0).round() / 100.0, "since": t.since,
            "gone": t.gone, "goneOn": t.gone_on, "checked": t.checked,
            "high": walk.high.map(|(d, c)| json!({ "day": day(d), "price": c })),
            "sold": walk.sold.map(|u| json!({ "day": day(u.day), "price": u.close })),
            // On hold: an odd price he has not looked at; `asks`, whether it may have been a real fall.
            "odd": state.odd.as_ref().map(|o| json!({ "day": day(o.day), "words": o.words, "asks": o.factor.is_some() })),
            "scaled": state.scaled, "late": state.late, "note": state.note, "waits": !t.tell.is_empty(),
        });
    }
    v["now"] = json!(level);
    v["moved"] = json!(moved);
    v["close"] = json!(last.map(|(d, c)| json!({ "day": day(d), "price": c, "under": c <= level })));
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
    /// His tradebook, his Dhan account and the exchange's days.
    pub sources: Sources,
}

pub fn router<S>(api: StopsApi) -> Router<S> {
    Router::new().route("/stops", get(list).put(several)).route("/stops/held", put(held)).route("/stops/undo", post(undo)).route("/stops/preview", post(preview)).route("/stops/{key}", put(save).delete(forget)).route("/stops/{key}/checked", post(checked)).with_state(api)
}

/// `f`'s change for the owner, off the async threads, and the stops it leaves; `extra` what else is answered.
async fn answer<F>(api: StopsApi, headers: HeaderMap, also: Vec<(String, String, String)>, f: F) -> ApiResult<Response>
where
    F: FnOnce(&mut All, &World) -> Result<Value, String> + Send + 'static,
{
    let (caller, account) = (api.auth)(headers).await;
    let owner = owner_only(caller, account.as_deref(), "keep a stop here")?;
    let tells = (api.linked)(owner.to_string()).await;
    let failed = |e: String| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e);
    let refused = tokio::task::spawn_blocking(move || {
        let now = tradoor_store::now_ms();
        api.stops.with(api.prices.as_ref(), &api.today, &api.sources, now, &also, |all, w| {
            let before = all.clone();
            match f(all, w) {
                Ok(mut extra) => {
                    extra["stops"] = json!(all.iter().map(|(k, s)| (k.clone(), told(k, s, w))).collect::<BTreeMap<_, _>>());
                    Ok(extra)
                }
                Err(e) => {
                    *all = before;
                    Err(e)
                }
            }
        })
    })
    .await
    .map_err(|_| failed("the stops could not be read".into()))?
    .map_err(failed)?;
    let mut v = refused.1.map_err(ApiError::bad_request)?;
    v["tells"] = json!(tells);
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(v)).into_response())
}

async fn list(State(api): State<StopsApi>, headers: HeaderMap) -> ApiResult<Response> {
    answer(api, headers, Vec::new(), |_, _| Ok(json!({}))).await
}

async fn save(State(api): State<StopsApi>, Part(key): Part<String>, headers: HeaderMap, body: axum::body::Bytes) -> ApiResult<Response> {
    // Who is asking first; then what for.
    let (caller, account) = (api.auth)(headers.clone()).await;
    owner_only(caller, account.as_deref(), "keep a stop here")?;
    if !key_ok(&key) {
        return Err(ApiError::bad_request("no such stock"));
    }
    let stop = asked(serde_json::from_slice(&body).map_err(|_| ApiError::bad_request("that is not a stop"))?)?;
    put_all(api, headers, BTreeMap::from([(key, Some(stop))]), false).await
}

/// A stop as a page sends it, and what it says besides.
fn asked(body: Value) -> ApiResult<(Stop, Said)> {
    let said: Said = serde_json::from_value(body.clone()).unwrap_or_default();
    let stop: Stop = serde_json::from_value(body).map_err(|_| ApiError::bad_request("that is not a stop"))?;
    stop.check().map_err(ApiError::bad_request)?;
    Ok((stop, said))
}

async fn put_all(api: StopsApi, headers: HeaderMap, list: BTreeMap<String, Option<(Stop, Said)>>, only_new: bool) -> ApiResult<Response> {
    let also = list.iter().filter_map(|(k, s)| s.as_ref().map(|(s, _)| (k.clone(), s.symbol.clone(), s.isin.clone()))).collect();
    answer(api, headers, also, move |all, w| {
        let mut set = Vec::new();
        for (key, stop) in list {
            // Set in another tab since the list was made: his own stands.
            if only_new && all.contains_key(&key) {
                continue;
            }
            match stop {
                Some((mut stop, said)) => {
                    if stop.trail.is_some() {
                        trail::begin(&key, &mut stop, all.get(&key), w)?;
                    } else {
                        stop = put_down(stop, &said, all.get(&key), w.prices, w.today, w.now);
                    }
                    stop.made = w.now;
                    set.push(key.clone());
                    all.insert(key, stop);
                }
                None => drop(all.remove(&key)),
            }
        }
        Ok(json!({ "set": set }))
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
    let only_new = serde_json::from_slice::<Value>(&body).is_ok_and(|v| v["onlyNew"] == true);
    let list = list.into_iter().map(|(k, v)| Ok((k, if v.is_null() { None } else { Some(asked(v)?) }))).collect::<ApiResult<_>>()?;
    put_all(api, headers, list, only_new).await
}

/// What each trailing stop would be if it were kept now, by the average and the closes the server goes by (a page knows of no
/// demerger or dividend since the buy). Nothing is kept.
async fn preview(State(api): State<StopsApi>, headers: HeaderMap, body: axum::body::Bytes) -> ApiResult<Response> {
    let list = listed(&api, &headers, &body, "stops").await?;
    let list = list.into_iter().map(|(k, v)| Ok((k, asked(v)?.0))).collect::<ApiResult<Vec<_>>>()?;
    let also = list.iter().map(|(k, s)| (k.clone(), s.symbol.clone(), s.isin.clone())).collect();
    answer(api, headers, also, move |all, w| {
        let mut would = BTreeMap::new();
        for (key, mut stop) in list.into_iter().filter(|(_, s)| s.trail.is_some()) {
            // One that would be refused is so when it is kept, and says why.
            if trail::begin(&key, &mut stop, all.get(&key), w).is_ok() {
                would.insert(key.clone(), told(&key, &stop, w));
            }
        }
        Ok(json!({ "would": would }))
    })
    .await
}

async fn undo(State(api): State<StopsApi>, headers: HeaderMap, body: axum::body::Bytes) -> ApiResult<Response> {
    let list = listed(&api, &headers, &body, "made").await?;
    answer(api, headers, Vec::new(), move |all, _| {
        let undone: Vec<String> = list.iter().filter(|(k, v)| v.as_i64().is_some_and(|m| m != 0 && all.get(*k).is_some_and(|s| s.made == m))).map(|(k, _)| k.clone()).collect();
        all.retain(|k, _| !undone.contains(k));
        Ok(json!({ "undone": undone }))
    })
    .await
}

async fn checked(State(api): State<StopsApi>, Part(key): Part<String>, headers: HeaderMap, body: axum::body::Bytes) -> ApiResult<Response> {
    let (caller, account) = (api.auth)(headers.clone()).await;
    owner_only(caller, account.as_deref(), "keep a stop here")?;
    let real = serde_json::from_slice::<Value>(&body).ok().and_then(|v| v["real"].as_bool()).ok_or_else(|| ApiError::bad_request("a real fall, or an adjustment?"))?;
    answer(api, headers, Vec::new(), move |all, w| {
        let s = all.get_mut(&key).filter(|s| s.trail.is_some()).ok_or("there is no trailing stop on it")?;
        trail::settle(&key, s, real, w);
        s.made = w.now;
        Ok(json!({}))
    })
    .await
}

/// A page of before 26 December 2026 says what it finds held; the server reads that itself now (`holding`).
async fn held(State(api): State<StopsApi>, headers: HeaderMap) -> ApiResult<Response> {
    answer(api, headers, Vec::new(), |_, _| Ok(json!({}))).await
}

async fn forget(State(api): State<StopsApi>, Part(key): Part<String>, headers: HeaderMap) -> ApiResult<Response> {
    put_all(api, headers, BTreeMap::from([(key, None)]), false).await
}

#[cfg(test)]
mod tests;
