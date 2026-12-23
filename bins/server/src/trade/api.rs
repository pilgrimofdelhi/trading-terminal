//! `/api/trade/*` (docs/phase-c/design.md), the server's owner only: 401
//! signed out, 403 for any other account (`brokers::owner_only`, the token
//! PUT's check). Bodies are JSON; the POSTs whose body is optional
//! (`confirm`, `reject`, `exit`, `kill`, `paper/reset`) take none at all too.
//! The chart's order ticket (docs/brokers/order-fields.md) places, lists,
//! cancels and moves paper orders here: nothing reaches a real broker. A rule that
//! blocks an order answers 409 with its reason as `{error}`.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tradoor_brokers::{BoxFuture, IstDate};
use tradoor_engine::Settings;

use super::service::{ManualOrder, PlanItem, Trade};
use crate::api::{ApiError, ApiResult};
use crate::brokers::{owner_only, Caller};

/// The most a request's body may be.
pub const MAX_BODY: usize = 64 * 1024;

/// Who a request is from (`brokers::caller_of` in the server).
pub type Auth = Arc<dyn Fn(HeaderMap) -> BoxFuture<'static, (Caller, Option<String>)> + Send + Sync>;

#[derive(Clone)]
pub struct TradeApi {
    pub trade: Arc<Trade>,
    pub auth: Auth,
}

pub fn router<S>(api: TradeApi) -> Router<S> {
    Router::new()
        .route("/settings", get(settings_get).put(settings_put))
        .route("/plan", get(plan_get).put(plan_put))
        .route("/strength", get(strength))
        .route("/tickets", get(tickets))
        .route("/tickets/{id}/confirm", post(confirm))
        .route("/tickets/{id}/reject", post(reject))
        .route("/instrument", get(instrument))
        .route("/orders", get(orders).post(order))
        .route("/orders/{id}/cancel", post(cancel_order))
        .route("/orders/{id}/modify", post(modify_order))
        .route("/entries", get(entries))
        .route("/entries/{id}/cancel", post(cancel_entry))
        .route("/exit-presets", get(exit_presets))
        .route("/exit-plan/check", post(check_exit_plan))
        .route("/positions", get(positions))
        .route("/positions/{id}/exit", post(exit))
        .route("/positions/{id}/stop", post(stop))
        .route("/positions/{id}/target", post(target))
        .route("/risk", get(risk))
        .route("/review", get(review))
        .route("/review/{id}", post(review_set))
        .route("/kill", post(kill))
        .route("/paper/reset", post(paper_reset))
        .layer(axum::extract::DefaultBodyLimit::max(MAX_BODY))
        .with_state(api)
}

async fn owner(api: &TradeApi, headers: HeaderMap) -> ApiResult<()> {
    let (caller, account) = (api.auth)(headers).await;
    owner_only(caller, account.as_deref(), "use paper trading").map(|_| ())
}

/// A JSON body, or `None` for an empty one.
fn body<T: DeserializeOwned>(bytes: &[u8]) -> ApiResult<Option<T>> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    serde_json::from_slice(bytes).map(Some).map_err(|e| ApiError::bad_request(format!("the body is not what was expected: {e}")))
}

fn needed<T: DeserializeOwned>(bytes: &[u8]) -> ApiResult<T> {
    body(bytes)?.ok_or_else(|| ApiError::bad_request("a JSON body is needed"))
}

async fn settings_get(State(api): State<TradeApi>, headers: HeaderMap) -> ApiResult<Json<Settings>> {
    owner(&api, headers).await?;
    Ok(Json(api.trade.settings()))
}

/// The settings saved, with `paperCapital` (the paper account's starting
/// cash) and `paperFlat`: a capital that differs from it can be offered as a
/// paper reset.
async fn settings_put(State(api): State<TradeApi>, headers: HeaderMap, bytes: Bytes) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let s = merged(&api.trade.settings(), needed(&bytes)?)?;
    let saved = api.trade.put_settings(s)?;
    let (paper_capital, flat) = api.trade.paper_capital();
    let mut v = serde_json::to_value(saved).map_err(|e| ApiError::bad_request(e.to_string()))?;
    if let Some(o) = v.as_object_mut() {
        o.insert("paperCapital".into(), paper_capital.into());
        o.insert("paperFlat".into(), flat.into());
    }
    Ok(Json(v))
}

/// The settings saved with the fields of `body` over them: a partial body
/// changes only what it names (the whole object works as before).
fn merged(current: &Settings, body: Value) -> ApiResult<Settings> {
    let Value::Object(fields) = body else { return Err(ApiError::bad_request("the settings must be a JSON object")) };
    let mut v = serde_json::to_value(current).map_err(|e| ApiError::bad_request(e.to_string()))?;
    if let Some(o) = v.as_object_mut() {
        o.extend(fields);
    }
    serde_json::from_value(v).map_err(|e| ApiError::bad_request(format!("the body is not what was expected: {e}")))
}

#[derive(Deserialize)]
struct DateAsk {
    date: Option<String>,
}

fn date_of(s: Option<&str>, now: i64) -> ApiResult<IstDate> {
    match s.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(IstDate::of_ms(now)),
        Some(d) => d.parse().map_err(ApiError::bad_request),
    }
}

async fn plan_get(State(api): State<TradeApi>, headers: HeaderMap, Query(ask): Query<DateAsk>) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let date = date_of(ask.date.as_deref(), api.trade.now())?;
    Ok(Json(api.trade.plan_view(date).await))
}

#[derive(Deserialize)]
struct PlanBody {
    date: Option<String>,
    items: Vec<PlanItem>,
}

async fn plan_put(State(api): State<TradeApi>, headers: HeaderMap, bytes: Bytes) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let b: PlanBody = needed(&bytes)?;
    let date = date_of(b.date.as_deref(), api.trade.now())?;
    api.trade.put_plan(date, b.items).await?;
    Ok(Json(api.trade.plan_view(date).await))
}

/// The day's list ranked by strength against itself: read off its saved plan, one request for the whole list.
async fn strength(State(api): State<TradeApi>, headers: HeaderMap, Query(ask): Query<DateAsk>) -> ApiResult<impl IntoResponse> {
    owner(&api, headers).await?;
    let date = date_of(ask.date.as_deref(), api.trade.now())?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(api.trade.strength_view(date).await)))
}

async fn tickets(State(api): State<TradeApi>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    Ok(Json(api.trade.tickets_view()))
}

#[derive(Deserialize)]
struct QtyBody {
    qty: Option<u32>,
}

async fn confirm(State(api): State<TradeApi>, headers: HeaderMap, Path(id): Path<String>, bytes: Bytes) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let qty = body::<QtyBody>(&bytes)?.and_then(|b| b.qty);
    api.trade.confirm(&id, qty).map(Json)
}

async fn reject(State(api): State<TradeApi>, headers: HeaderMap, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    api.trade.reject(&id).map(Json)
}

async fn order(State(api): State<TradeApi>, headers: HeaderMap, bytes: Bytes) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let o: ManualOrder = needed(&bytes)?;
    api.trade.order(o).map(Json)
}

#[derive(Deserialize)]
struct MarketAsk {
    market: String,
}

async fn instrument(State(api): State<TradeApi>, headers: HeaderMap, Query(ask): Query<MarketAsk>) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let m = ask.market.trim();
    if !m.strip_prefix("index:").is_some_and(|s| s.ends_with("_NS") && s.len() > 3) {
        return Err(ApiError::bad_request("market must be an NSE stock (index:SYMBOL_NS)"));
    }
    Ok(Json(api.trade.instrument_view(m)))
}

async fn orders(State(api): State<TradeApi>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    Ok(Json(api.trade.orders_view()))
}

async fn cancel_order(State(api): State<TradeApi>, headers: HeaderMap, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    api.trade.cancel_order(&id).map(Json)
}

async fn entries(State(api): State<TradeApi>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    Ok(Json(api.trade.entries_view()))
}

async fn cancel_entry(State(api): State<TradeApi>, headers: HeaderMap, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    api.trade.cancel_entry(&id).map(Json)
}

#[derive(Deserialize)]
struct ModifyBody {
    price: Option<f64>,
    trigger: Option<f64>,
}

async fn modify_order(State(api): State<TradeApi>, headers: HeaderMap, Path(id): Path<String>, bytes: Bytes) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let b: ModifyBody = needed(&bytes)?;
    api.trade.modify_order(&id, b.price, b.trigger).map(Json)
}

#[derive(Deserialize)]
struct TargetBody {
    target: Option<f64>,
}

async fn target(State(api): State<TradeApi>, headers: HeaderMap, Path(id): Path<String>, bytes: Bytes) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let b: TargetBody = needed(&bytes)?;
    api.trade.set_target(&id, b.target).map(Json)
}

async fn exit_presets(State(api): State<TradeApi>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    Ok(Json(api.trade.exit_presets()))
}

async fn check_exit_plan(State(api): State<TradeApi>, headers: HeaderMap, bytes: Bytes) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let b: super::service::ExitPlanCheck = needed(&bytes)?;
    api.trade.check_exit_plan(&b).map(Json)
}

async fn positions(State(api): State<TradeApi>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    Ok(Json(api.trade.positions_view()))
}

async fn exit(State(api): State<TradeApi>, headers: HeaderMap, Path(id): Path<String>, bytes: Bytes) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let qty = body::<QtyBody>(&bytes)?.and_then(|b| b.qty);
    api.trade.exit(&id, qty).map(Json)
}

#[derive(Deserialize)]
struct StopBody {
    stop: f64,
    #[serde(default)]
    force: bool,
}

async fn stop(State(api): State<TradeApi>, headers: HeaderMap, Path(id): Path<String>, bytes: Bytes) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let b: StopBody = needed(&bytes)?;
    api.trade.set_stop(&id, b.stop, b.force).map(Json)
}

async fn risk(State(api): State<TradeApi>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    Ok(Json(api.trade.risk_view()))
}

async fn review(State(api): State<TradeApi>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    Ok(Json(api.trade.review_view()))
}

#[derive(Deserialize)]
struct CarryBody {
    carry: bool,
}

async fn review_set(State(api): State<TradeApi>, headers: HeaderMap, Path(id): Path<String>, bytes: Bytes) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let b: CarryBody = needed(&bytes)?;
    api.trade.override_review(&id, b.carry).map(Json)
}

async fn kill(State(api): State<TradeApi>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    Ok(Json(api.trade.kill()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResetBody {
    capital: Option<f64>,
    #[serde(default)]
    force: bool,
    /// The new account's market-order slippage, basis points (default: the old account's).
    slippage_bps: Option<f64>,
}

async fn paper_reset(State(api): State<TradeApi>, headers: HeaderMap, bytes: Bytes) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let b = body::<ResetBody>(&bytes)?;
    let (capital, force, slippage) = b.map_or((None, false, None), |b| (b.capital, b.force, b.slippage_bps));
    api.trade.reset_paper_with(capital, force, slippage).map(Json)
}
