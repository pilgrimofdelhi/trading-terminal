//! `GET /api/screens/export?exchange=nse&screen=high52`: a screen's stocks with
//! everything the Screener's export (a picture and a CSV, web/src/lib/sheet)
//! shows of each, in one answer: the screen's own figures, each stock's
//! health (RS, relative volume, market cap, delivery), its days (the last
//! month's closes for the sparkline, one and three months' returns, the
//! 52-week range and the highest high kept: its all-time high) and its
//! latest quarter's growth, each quarter against the same quarter a year
//! before, matched by date (financials.rs `fundamentals_of`).
//!
//! The owner's alone: the history joined with the broker's older days and
//! the financials read from screener.in are not for anyone else.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tradoor_core::Candle;
use tradoor_screens::Fundamentals;

use crate::api::{ApiError, ApiResult};
use crate::brokers::owner_only;
use crate::trade::api::Auth;

/// Closes for the sparkline: a month of sessions, and the one before it.
pub const SPARK: usize = 22;
/// Sessions back for a month's and three months' return (screens.rs `Health`).
const MONTH: usize = 21;
const QUARTER: usize = 63;
const YEAR: usize = tradoor_screens::YEAR;

/// A screen's export rows, worked out from what the server keeps: `exchange`, `screen`.
pub type Source = Arc<dyn Fn(&str, &str) -> Result<Value, ApiError> + Send + Sync>;

#[derive(Clone)]
pub struct ExportApi {
    pub source: Source,
    pub auth: Auth,
}

pub fn router<S>(api: ExportApi) -> Router<S> {
    Router::new().route("/screens/export", get(export)).with_state(api)
}

#[derive(Deserialize)]
pub struct Ask {
    exchange: Option<String>,
    screen: String,
}

async fn export(State(api): State<ExportApi>, headers: HeaderMap, Query(ask): Query<Ask>) -> ApiResult<axum::response::Response> {
    let (caller, account) = (api.auth)(headers).await;
    owner_only(caller, account.as_deref(), "export a screen")?;
    let exchange = ask.exchange.unwrap_or_else(|| "nse".into());
    let source = api.source.clone();
    let body = tokio::task::spawn_blocking(move || source(&exchange, &ask.screen)).await.map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))??;
    use axum::response::IntoResponse;
    Ok(([(axum::http::header::CACHE_CONTROL, "private, no-store")], Json(body)).into_response())
}

/// The answer for one screen: `screens` and `health` as `/api/screens` and
/// `/api/stock-health` serve them, a stock's days (oldest first, all kept) by
/// its symbol (`RELIANCE_NS`), and a company's figures by the stock's ticker.
pub fn assemble(screens: &[u8], health: &[u8], screen: &str, days_of: impl Fn(&str) -> Vec<Candle>, fin_of: impl Fn(&str, &str) -> Option<Fundamentals>) -> Result<Value, ApiError> {
    let screens: Value = serde_json::from_slice(screens).map_err(|e| ApiError::bad_request(format!("the screens could not be read: {e}")))?;
    let found = screens["screens"].as_array().and_then(|list| list.iter().find(|s| s["id"] == screen)).ok_or_else(|| ApiError::not_found(format!("no screen {screen}")))?;
    let health: Value = serde_json::from_slice(health).unwrap_or(Value::Null);
    let by_market: std::collections::HashMap<&str, &Value> = health["stocks"].as_array().map(|l| l.iter().filter_map(|h| Some((h["market"].as_str()?, h))).collect()).unwrap_or_default();
    let rows: Vec<Value> = found["hits"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|hit| {
            let market = hit["market"].as_str().unwrap_or_default();
            let ticker = hit["ticker"].as_str().unwrap_or_default();
            let symbol = market.strip_prefix("index:").unwrap_or(market);
            row(hit, by_market.get(market).copied(), &days_of(symbol), fin_of(symbol, ticker).as_ref())
        })
        .collect();
    let mut out = Map::new();
    for key in ["exchange", "asOf", "builtAt", "provisional", "live"] {
        if let Some(v) = screens.get(key) {
            out.insert(key.into(), v.clone());
        }
    }
    out.insert("screen".into(), json!({ "id": found["id"], "name": found["name"], "group": found["group"] }));
    out.insert("rows".into(), Value::Array(rows));
    Ok(Value::Object(out))
}

/// One stock's row: see the module's head.
pub fn row(hit: &Value, health: Option<&Value>, days: &[Candle], fin: Option<&Fundamentals>) -> Value {
    let n = days.len();
    let close = hit["close"].as_f64().or_else(|| days.last().map(|d| d.close));
    let back = |k: usize| (n > k && days[n - 1 - k].close > 0.0).then(|| (days[n - 1].close / days[n - 1 - k].close - 1.0) * 100.0);
    let year = &days[n.saturating_sub(YEAR)..];
    let most = |xs: &[Candle]| xs.iter().map(|d| d.high).filter(|v| v.is_finite()).reduce(f64::max);
    let least = |xs: &[Candle]| xs.iter().map(|d| d.low).filter(|v| v.is_finite() && *v > 0.0).reduce(f64::min);
    let h = |k: &str| health.and_then(|h| h.get(k)).filter(|v| !v.is_null()).cloned().unwrap_or(Value::Null);
    let f = |v: Option<f64>| v.filter(|x| x.is_finite()).map_or(Value::Null, Value::from);
    json!({
        "market": hit["market"],
        "ticker": hit["ticker"],
        "name": hit["name"],
        "close": f(close),
        "change": hit["change"],
        "mcap": h("mcap"),
        "rs": hit.get("rs").filter(|v| !v.is_null()).cloned().unwrap_or_else(|| h("rs")),
        "rvol": hit.get("vol_ratio").filter(|v| !v.is_null()).cloned().unwrap_or_else(|| h("vol_ratio")),
        "delivery": h("delivery"),
        // How smoothly it got here (tradoor-screens smooth.rs), the hit's own or the health's.
        "smooth": hit.get("smooth").filter(|v| !v.is_null()).cloned().unwrap_or_else(|| h("smooth")),
        // The newest day's range, to tell a stock that made its high (or low) today.
        "dayHigh": f(days.last().map(|d| d.high)),
        "dayLow": f(days.last().map(|d| d.low)),
        "ath": f(most(days)),
        "high52": f(most(year)),
        "low52": f(least(year)),
        "ret1m": f(back(MONTH)),
        "ret3m": f(back(QUARTER)),
        "closes": days[n.saturating_sub(SPARK)..].iter().map(|d| d.close).collect::<Vec<f64>>(),
        "quarter": fin.map(|x| x.quarter.clone()),
        "salesYoy": f(fin.and_then(|x| x.sales_yoy)),
        "profitYoy": f(fin.and_then(|x| x.profit_yoy)),
        "pe": f(fin.and_then(|x| x.pe)),
        "roe": f(fin.and_then(|x| x.roe)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brokers::Caller;
    use axum::http::HeaderMap;
    use tradoor_brokers::BoxFuture;

    fn day(i: i64, close: f64) -> Candle {
        Candle { open_time: i * 86_400_000, open: close, high: close * 1.01, low: close * 0.99, close, volume: 1000.0, quote_volume: None, taker_buy: None }
    }

    /// 300 days rising to 200 at day 199, then falling back to 150.
    fn days() -> Vec<Candle> {
        (0..300).map(|i| day(i, if i < 200 { 100.0 + i as f64 * 0.5 } else { 199.5 - (i - 199) as f64 * 0.5 })).collect()
    }

    const SCREENS: &str = r#"{"exchange":"NSE","asOf":1765929600000,"builtAt":1765960000000,"provisional":null,"screens":[
        {"id":"high52","group":"Classic","name":"52-week high","about":"x","hits":[
            {"market":"index:AAA_NS","ticker":"AAA","name":"Aaa Ltd","close":150.0,"change":1.5,"volume":1,"vol_ratio":2.5,"rs":91,"note":"","smooth":{"score":78}},
            {"market":"index:BBB_NS","ticker":"BBB","name":null,"close":50.0,"change":-1.0,"volume":1,"vol_ratio":0.8,"rs":null,"note":""}]},
        {"id":"empty","group":"Classic","name":"Empty","about":"x","hits":[]}]}"#;
    const HEALTH: &str = r#"{"stocks":[{"market":"index:AAA_NS","mcap":1234.5,"rs":91,"vol_ratio":2.5,"delivery":44.0},{"market":"index:BBB_NS","mcap":null,"rs":12,"vol_ratio":0.8,"delivery":null,"smooth":{"score":null,"word":"Too new"}}]}"#;

    fn fin() -> Fundamentals {
        Fundamentals { quarter: "Sep 2026".into(), sales_yoy: Some(50.0), profit_yoy: Some(100.0), pe: Some(31.0), roe: Some(15.4), ..Fundamentals::default() }
    }

    fn assembled() -> Value {
        assemble(SCREENS.as_bytes(), HEALTH.as_bytes(), "high52", |s| if s == "AAA_NS" { days() } else { Vec::new() }, |_, t| (t == "AAA").then(fin)).unwrap()
    }

    #[test]
    fn a_row_carries_the_month_the_extremes_and_the_quarter() {
        let v = assembled();
        assert_eq!(v["screen"]["name"], "52-week high");
        assert_eq!(v["asOf"], 1765929600000_i64);
        let a = &v["rows"][0];
        assert_eq!(a["closes"].as_array().unwrap().len(), SPARK);
        assert_eq!(a["closes"][SPARK - 1], 149.5, "the last close");
        let ath = a["ath"].as_f64().unwrap();
        assert!((ath - 199.5 * 1.01).abs() < 1e-9, "the highest high kept: {ath}");
        let r1 = a["ret1m"].as_f64().unwrap();
        assert!((r1 - (149.5 / 160.0 - 1.0) * 100.0).abs() < 1e-9, "{r1}");
        assert!((a["low52"].as_f64().unwrap() - 124.0 * 0.99).abs() < 1e-9, "the lowest low of the last 252 days");
        assert_eq!((a["mcap"].clone(), a["rs"].clone(), a["rvol"].clone(), a["delivery"].clone()), (json!(1234.5), json!(91), json!(2.5), json!(44.0)));
        assert_eq!((a["salesYoy"].clone(), a["profitYoy"].clone(), a["quarter"].clone(), a["pe"].clone()), (json!(50.0), json!(100.0), json!("Sep 2026"), json!(31.0)));
        assert_eq!((&a["smooth"]["score"], &v["rows"][1]["smooth"]["word"]), (&json!(78), &json!("Too new")), "the hit's own, else the health's");
        // A stock with no days and no figures: nulls, never a made-up number.
        let b = &v["rows"][1];
        assert_eq!((b["ath"].clone(), b["ret1m"].clone(), b["salesYoy"].clone(), b["mcap"].clone()), (Value::Null, Value::Null, Value::Null, Value::Null));
        assert_eq!(b["rs"], 12, "the screen gave none: the health's");
        assert_eq!(b["closes"], json!([]));
    }

    #[test]
    fn the_year_ago_quarter_is_matched_by_date() {
        // The figures a row carries are financials.rs's, each quarter against its own year-ago quarter.
        use crate::financials::{Company, Row, Table, fundamentals_of};
        let mut c = Company::default();
        let r = |label: &str, v: &[f64]| Row { label: label.into(), values: v.iter().map(|x| Some(*x)).collect() };
        // Dec 2025 is missing: four columns back from Sep 2026 is Jun 2025, not Sep 2025.
        c.tables.insert("quarters".into(), Table { columns: ["Jun 2025", "Sep 2025", "Mar 2026", "Jun 2026", "Sep 2026"].map(String::from).to_vec(), rows: vec![r("Sales", &[80., 100., 110., 120., 150.]), r("Net Profit", &[5., 10., 11., 13., 20.])] });
        let f = fundamentals_of(&c).unwrap();
        let v = row(&json!({"market": "index:X_NS", "close": 1.0}), None, &[], Some(&f));
        assert_eq!((v["salesYoy"].as_f64().map(f64::round), v["profitYoy"].as_f64().map(f64::round)), (Some(50.0), Some(100.0)));
    }

    #[test]
    fn an_unknown_screen_is_not_found() {
        let e = assemble(SCREENS.as_bytes(), HEALTH.as_bytes(), "nope", |_| Vec::new(), |_, _| None).unwrap_err();
        assert_eq!(e.0, StatusCode::NOT_FOUND);
    }

    fn auth() -> Auth {
        Arc::new(|h: HeaderMap| -> BoxFuture<'static, (Caller, Option<String>)> {
            let who = h.get("x-who").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
            Box::pin(async move {
                match who.as_str() {
                    "owner" => (Caller::Owner, Some("owner-account-0000".to_string())),
                    "other" => (Caller::Account, Some("other-account-0000".to_string())),
                    _ => (Caller::Anonymous, None),
                }
            })
        })
    }

    #[tokio::test]
    async fn the_export_is_the_owner_s_alone() {
        let source: Source = Arc::new(|exchange, screen| {
            assert_eq!(exchange, "nse");
            assemble(SCREENS.as_bytes(), HEALTH.as_bytes(), screen, |s| if s == "AAA_NS" { days() } else { Vec::new() }, |_, _| Some(fin()))
        });
        let app: Router = Router::new().nest("/api", router(ExportApi { source, auth: auth() }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let http = reqwest::Client::new();
        let url = |q: &str| format!("http://{addr}/api/screens/export?{q}");
        let anon = http.get(url("screen=high52")).send().await.unwrap();
        assert_eq!(anon.status(), reqwest::StatusCode::UNAUTHORIZED);
        assert!(!anon.text().await.unwrap().contains("AAA"), "nothing of the rows to the signed out");
        let other = http.get(url("screen=high52")).header("x-who", "other").send().await.unwrap();
        assert_eq!(other.status(), reqwest::StatusCode::FORBIDDEN);
        assert!(!other.text().await.unwrap().contains("AAA"));
        let res = http.get(url("screen=high52")).header("x-who", "owner").send().await.unwrap();
        assert_eq!(res.status(), reqwest::StatusCode::OK);
        assert_eq!(res.headers()["cache-control"], "private, no-store");
        let v: Value = serde_json::from_str(&res.text().await.unwrap()).unwrap();
        assert_eq!(v["rows"].as_array().unwrap().len(), 2);
        assert_eq!(v["rows"][0]["ticker"], "AAA");
        let missing = http.get(url("screen=nope")).header("x-who", "owner").send().await.unwrap();
        assert_eq!(missing.status(), reqwest::StatusCode::NOT_FOUND);
    }
}
