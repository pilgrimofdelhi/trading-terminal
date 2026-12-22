//! `/api/journal/{trades,stats,export.csv}`: the trade journal, the
//! server's owner only (the `/api/trade` check: 401 signed out, 403 for any
//! other account). Filters, on every route: `from`, `to` (`YYYY-MM-DD`, IST,
//! by the day a trade closed, or opened while open), `source` (`paper`,
//! `dhan`, `both`), `template`, `tag`, `product` (`mis`, `mis-mtf`, `mtf`,
//! `cnc`…), `symbol`, `status` (`open`, `closed`). The list pages with
//! `page` (from 1) and `limit` (default 50, at most 500), newest first.
//! `/api/journal/fills?market=index:AAA_NS`: each execution on that company's
//! stock (NSE's and BSE's alike), for the marks on its chart.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};

use super::record::TradeRecord;
use super::stats::{self, Filter};
use super::{AutoJournal, Book, EditBody};
use crate::api::{ApiError, ApiResult};
use crate::brokers::owner_only;
use crate::trade::api::Auth;

pub const MAX_BODY: usize = 16 * 1024;
const PAGE: usize = 50;
const MAX_PAGE: usize = 500;

#[derive(Clone)]
pub struct JournalApi {
    pub journal: Arc<AutoJournal>,
    pub auth: Auth,
}

/// Routes under `/api` (merged beside the chart journal's `/journal` routes).
pub fn router<S>(api: JournalApi) -> Router<S> {
    Router::new()
        .route("/journal/trades", get(list))
        .route("/journal/trades/{id}", get(detail).patch(edit))
        .route("/journal/fills", get(fills))
        .route("/journal/stats", get(stats_get))
        .route("/journal/export.csv", get(export))
        .layer(axum::extract::DefaultBodyLimit::max(MAX_BODY))
        .with_state(api)
}

async fn owner(api: &JournalApi, headers: HeaderMap) -> ApiResult<()> {
    let (caller, account) = (api.auth)(headers).await;
    owner_only(caller, account.as_deref(), "read the trade journal").map(|_| ())
}

async fn book(api: &JournalApi) -> ApiResult<Arc<Book>> {
    let j = api.journal.clone();
    tokio::task::spawn_blocking(move || j.fresh()).await.map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

fn filtered<'a>(book: &'a Book, f: &Filter) -> Vec<&'a TradeRecord> {
    book.records.iter().filter(|r| f.takes(r)).collect()
}

/// A list row: the record without its timeline, fills and stop steps.
pub fn row(r: &TradeRecord) -> Value {
    let mut v = serde_json::to_value(r).unwrap_or(Value::Null);
    if let Some(o) = v.as_object_mut() {
        for k in ["timeline", "fills", "stopMoves"] {
            o.remove(k);
        }
        o.insert("partialCount".into(), r.partials.len().into());
        o.insert("stopMoveCount".into(), r.stop_moves.len().into());
    }
    v
}

/// What the filters can choose from, over every record: tags (with counts), templates, products, symbols.
fn options(book: &Book) -> Value {
    let mut tags: BTreeMap<String, usize> = BTreeMap::new();
    let mut templates: BTreeMap<String, usize> = BTreeMap::new();
    let mut products: BTreeMap<String, String> = BTreeMap::new();
    let mut symbols: BTreeMap<String, usize> = BTreeMap::new();
    for r in &book.records {
        for t in r.all_tags() {
            *tags.entry(t.clone()).or_default() += 1;
        }
        *templates.entry(r.template.clone()).or_default() += 1;
        products.insert(r.product.clone(), r.product_path.clone());
        *symbols.entry(r.symbol.clone()).or_default() += 1;
    }
    let mut tags: Vec<(String, usize)> = tags.into_iter().collect();
    tags.sort_by_key(|(t, n)| (std::cmp::Reverse(*n), t.clone()));
    json!({
        "tags": tags.into_iter().map(|(t, n)| json!({ "tag": t, "count": n })).collect::<Vec<_>>(),
        "templates": templates.into_keys().collect::<Vec<_>>(),
        "products": products.into_iter().map(|(k, l)| json!({ "key": k, "label": l })).collect::<Vec<_>>(),
        "symbols": symbols.into_keys().collect::<Vec<_>>(),
    })
}

fn filter(q: &HashMap<String, String>) -> ApiResult<Filter> {
    Filter::of_query(q).map_err(ApiError::bad_request)
}

async fn list(State(api): State<JournalApi>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let f = filter(&q)?;
    let limit = q.get("limit").and_then(|v| v.parse::<usize>().ok()).unwrap_or(PAGE).clamp(1, MAX_PAGE);
    let page = q.get("page").and_then(|v| v.parse::<usize>().ok()).unwrap_or(1).max(1);
    let book = book(&api).await?;
    let mut rs = filtered(&book, &f);
    rs.sort_by_key(|r| std::cmp::Reverse((r.exit_time.unwrap_or(r.entry_time), r.entry_time, r.id.clone())));
    let total = rs.len();
    let trades: Vec<Value> = rs.into_iter().skip((page - 1) * limit).take(limit).map(row).collect();
    Ok(Json(json!({ "total": total, "page": page, "limit": limit, "trades": trades, "options": options(&book) })))
}

/// The most stocks one question may name (NSE's name for a company and BSE's).
const MAX_MARKETS: usize = 4;

/// A stock's name whichever exchange it is on: `AAA` of `index:AAA_NS` and `index:AAA_BO`.
fn company(market: &str) -> &str {
    let s = market.strip_prefix("index:").unwrap_or(market);
    s.strip_suffix("_NS").or_else(|| s.strip_suffix("_BO")).unwrap_or(s)
}

/// The executions on these companies' stocks, oldest first. A restart's adopted
/// shares are left out: when they were bought is not known, only when the server came back.
fn executions(book: &Book, markets: &[&str]) -> Vec<Value> {
    let mut out: Vec<(i64, Value)> = Vec::new();
    for r in book.records.iter().filter(|r| markets.iter().any(|m| company(m).eq_ignore_ascii_case(company(&r.market)))) {
        for f in r.fills.iter().filter(|f| !(r.origin == "adopted" && f.role == "entry")) {
            out.push((f.ts, json!({ "time": f.ts, "side": if f.buy { "buy" } else { "sell" }, "qty": f.qty, "price": f.price, "order": f.order, "source": r.source, "market": r.market })));
        }
    }
    out.sort_by_key(|(t, _)| *t);
    out.into_iter().map(|(_, v)| v).collect()
}

async fn fills(State(api): State<JournalApi>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> ApiResult<Response> {
    owner(&api, headers).await?;
    let markets: Vec<&str> = q.get("market").map(|m| m.split(',').map(str::trim).filter(|m| !m.is_empty()).take(MAX_MARKETS).collect()).unwrap_or_default();
    if markets.is_empty() {
        return Err(ApiError::bad_request("name a stock: market=index:AAA_NS"));
    }
    let book = book(&api).await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(json!({ "fills": executions(&book, &markets) }))).into_response())
}

async fn detail(State(api): State<JournalApi>, headers: HeaderMap, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let book = book(&api).await?;
    let r = book.get(&id).cloned().ok_or_else(|| ApiError::not_found("no such trade"))?;
    let j = api.journal.clone();
    let rec = r.clone();
    let bars = tokio::task::spawn_blocking(move || j.bars(&rec)).await.unwrap_or_default();
    let mut v = serde_json::to_value(&r).unwrap_or(Value::Null);
    if let Some(o) = v.as_object_mut() {
        o.insert("bars".into(), bars.iter().map(|c| json!([c.open_time, c.open, c.high, c.low, c.close, c.volume])).collect::<Vec<_>>().into());
    }
    Ok(Json(v))
}

async fn edit(State(api): State<JournalApi>, headers: HeaderMap, Path(id): Path<String>, bytes: Bytes) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let body: EditBody = serde_json::from_slice(&bytes).map_err(|e| ApiError::bad_request(format!("the body is not what was expected: {e}")))?;
    let j = api.journal.clone();
    let done = tokio::task::spawn_blocking(move || j.edit(&id, body)).await.map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    match done {
        Ok(r) => Ok(Json(row(&r))),
        Err((code, msg)) => Err(ApiError(StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST), msg)),
    }
}

async fn stats_get(State(api): State<JournalApi>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let f = filter(&q)?;
    let book = book(&api).await?;
    let rs = filtered(&book, &f);
    let rules: Vec<_> = book.adherence.iter().filter(|a| f.takes_rule(a)).collect();
    let mut v = stats::stats(&rs, &rules);
    if let Some(o) = v.as_object_mut() {
        o.insert("options".into(), options(&book));
        o.insert("chargesModel".into(), serde_json::to_value(api.journal.model()).unwrap_or(Value::Null));
        o.insert("range".into(), json!({ "from": f.from.map(|d| d.to_string()), "to": f.to.map(|d| d.to_string()) }));
    }
    Ok(Json(v))
}

async fn export(State(api): State<JournalApi>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> ApiResult<Response> {
    owner(&api, headers).await?;
    let f = filter(&q)?;
    let book = book(&api).await?;
    let rs = filtered(&book, &f);
    let name = format!("stonky-journal-{}-{}.csv", f.from.map(|d| d.to_string()).unwrap_or_else(|| "start".into()), f.to.map(|d| d.to_string()).unwrap_or_else(|| "now".into()));
    Ok((
        [(header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()), (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")), (header::CACHE_CONTROL, "no-store".to_string())],
        stats::csv(&rs),
    )
        .into_response())
}
