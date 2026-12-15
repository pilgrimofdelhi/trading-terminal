//! Dhan's account, read only, against a local mock server. The fixtures are
//! made from the documented fields (docs/brokers/dhan-api.md §6) with made-up
//! figures: no real account's data.
#![cfg(feature = "dhan")]

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode};
use axum::routing::{any, get};
use tradoor_brokers::dhan::Dhan;
use tradoor_brokers::{Account, Broker, BrokerError, DhanConfig, DhanUrls, MarketData, OrderKind, PositionSide, Product, Side};
use tradoor_core::time::{DAY, days_from_civil};

const FUNDS: &str = include_str!("fixtures/dhan/account-fundlimit.json");
const POSITIONS: &str = include_str!("fixtures/dhan/account-positions.json");
const HOLDINGS: &str = include_str!("fixtures/dhan/account-holdings.json");
const ORDERS: &str = include_str!("fixtures/dhan/account-orders.json");
const TRADES: &str = include_str!("fixtures/dhan/account-trades.json");
const DH907: &str = include_str!("fixtures/dhan/error-dh907.json");
const COMPACT: &str = include_str!("fixtures/dhan/scrip-master-compact.csv");
const TOKEN: &str = "test-access-token";

/// Answers by path (`/v2/positions`), and what was asked: method and path.
#[derive(Clone, Default)]
struct Mock {
    answers: Arc<Mutex<HashMap<String, (u16, String)>>>,
    heard: Arc<Mutex<Vec<(Method, String, bool)>>>,
}

impl Mock {
    fn with(answers: &[(&str, u16, &str)]) -> Self {
        let m = Self::default();
        for (path, status, body) in answers {
            m.answers.lock().unwrap().insert(format!("/v2{path}"), (*status, body.to_string()));
        }
        m
    }
}

async fn answer(State(mock): State<Mock>, method: Method, uri: axum::http::Uri, headers: HeaderMap) -> (StatusCode, String) {
    let token_ok = headers.get("access-token").and_then(|v| v.to_str().ok()) == Some(TOKEN);
    mock.heard.lock().unwrap().push((method, uri.path().to_string(), token_ok));
    let (status, body) = mock.answers.lock().unwrap().get(uri.path()).cloned().unwrap_or((404, String::new()));
    (StatusCode::from_u16(status).unwrap(), body)
}

async fn serve(mock: Mock) -> String {
    let app = Router::new().route("/v2/{*path}", any(answer)).route("/scrip-master.csv", get(|| async { COMPACT })).with_state(mock);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

fn temp_dir() -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!("tradoor-dhan-account-{}-{}-{}", std::process::id(), tradoor_brokers::now_ms(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// The adapter against the mock, its instrument list loaded.
async fn dhan(mock: &Mock) -> (Dhan, PathBuf) {
    let root = serve(mock.clone()).await;
    let dir = temp_dir();
    let config = DhanConfig::new("1000000001", TOKEN, &dir).unwrap().with_urls(DhanUrls { rest: format!("{root}/v2"), feed: "ws://127.0.0.1:9".into(), instruments: format!("{root}/scrip-master.csv") });
    let dhan = Dhan::new(config).unwrap();
    dhan.instruments().await.unwrap();
    (dhan, dir)
}

/// 2026-12-14 at `h:m:s` IST, epoch ms.
fn ist(h: i64, m: i64, s: i64) -> i64 {
    days_from_civil(2026, 12, 14) * DAY + ((h * 60 + m) * 60 + s) * 1000 - 330 * 60_000
}

#[tokio::test]
async fn every_read_is_a_get_with_the_token() {
    let mock = Mock::with(&[("/fundlimit", 200, FUNDS), ("/positions", 200, POSITIONS), ("/holdings", 200, HOLDINGS), ("/orders", 200, ORDERS), ("/trades", 200, TRADES)]);
    let (dhan, dir) = dhan(&mock).await;
    assert!(dhan.caps().account_read && !dhan.caps().orders);
    dhan.funds().await.unwrap();
    dhan.positions().await.unwrap();
    dhan.holdings().await.unwrap();
    dhan.orders_today().await.unwrap();
    dhan.trades_today().await.unwrap();
    let heard = mock.heard.lock().unwrap().clone();
    let paths: Vec<&str> = heard.iter().map(|(_, p, _)| p.as_str()).collect();
    assert_eq!(paths, ["/v2/fundlimit", "/v2/positions", "/v2/holdings", "/v2/orders", "/v2/trades"]);
    assert!(heard.iter().all(|(m, _, ok)| *m == Method::GET && *ok), "GET only, with the token: {heard:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn funds_read_with_the_wire_typos() {
    let mock = Mock::with(&[("/fundlimit", 200, FUNDS)]);
    let (dhan, dir) = dhan(&mock).await;
    let f = dhan.funds().await.unwrap();
    assert_eq!((f.available, f.used, f.sod_limit, f.withdrawable, f.receivable, f.collateral, f.blocked_payout), (98440.0, 15202.0, 113642.0, 98310.0, 0.0, 0.0, 0.0));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn positions_map_markets_products_and_sides() {
    let mock = Mock::with(&[("/positions", 200, POSITIONS)]);
    let (dhan, dir) = dhan(&mock).await;
    let p = dhan.positions().await.unwrap();
    assert_eq!(p.len(), 5);
    let r = &p[0];
    assert_eq!((r.market.as_deref(), r.exchange.as_str(), r.product, r.side, r.qty, r.avg_price, r.unrealised), (Some("index:RELIANCE_NS"), "NSE", Product::Intraday, PositionSide::Long, 10, 1300.0, 50.0));
    assert!(!r.carry_forward);
    let t = &p[1];
    assert_eq!((t.market.as_deref(), t.side, t.qty, t.sell_qty, t.avg_price), (Some("index:TCS_NS"), PositionSide::Short, -4, 4, 3000.5), "numbers sent as strings");
    let i = &p[2];
    assert_eq!((i.market.as_deref(), i.exchange.as_str(), i.product, i.side, i.realised, i.carry_forward, i.carry_qty), (Some("index:INFY_BO"), "BSE", Product::Cnc, PositionSide::Closed, 20.0, true, 2));
    assert_eq!((p[3].product, p[3].carry_forward), (Product::Mtf, true));
    let fno = &p[4];
    assert_eq!((fno.market.as_deref(), fno.symbol.as_str(), fno.product, fno.exchange.as_str()), (None, "NIFTY-Dec2026-24000-CE", Product::Margin, "NSE"), "a derivative the list does not hold keeps its symbol");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn holdings_map_all_to_nse_and_read_snake_case() {
    let mock = Mock::with(&[("/holdings", 200, HOLDINGS)]);
    let (dhan, dir) = dhan(&mock).await;
    let h = dhan.holdings().await.unwrap();
    assert_eq!(h.len(), 3);
    assert_eq!((h[0].market.as_deref(), h[0].exchange.as_str(), h[0].qty, h[0].t1_qty, h[0].avg_price, h[0].ltp), (Some("index:RELIANCE_NS"), "ALL", 12, 2, 1200.0, Some(1300.0)));
    assert_eq!(h[0].isin.as_deref(), Some("INE002A01018"));
    assert_eq!((h[1].market.as_deref(), h[1].mtf_qty, h[1].mtf_t1_qty, h[1].collateral_qty, h[1].avg_price), (Some("index:INFY_BO"), 2, 1, 1, 1450.5));
    assert_eq!((h[2].market.as_deref(), h[2].symbol.as_str(), h[2].ltp), (None, "NEWLISTING", None), "unknown id: no market; a zero price is none");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn no_holdings_may_answer_dh907() {
    for (status, body) in [(400, DH907), (200, DH907), (200, "[]")] {
        let mock = Mock::with(&[("/holdings", status, body)]);
        let (dhan, dir) = dhan(&mock).await;
        assert_eq!(dhan.holdings().await.unwrap(), vec![], "{status} {body}");
        let _ = std::fs::remove_dir_all(dir);
    }
    // DH-907 elsewhere stays an error.
    let mock = Mock::with(&[("/positions", 400, DH907)]);
    let (dhan, dir) = dhan(&mock).await;
    assert!(matches!(dhan.positions().await, Err(BrokerError::Upstream { ref code, .. }) if code == "DH-907"));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn orders_map_statuses_kinds_and_times() {
    let mock = Mock::with(&[("/orders", 200, ORDERS)]);
    let (dhan, dir) = dhan(&mock).await;
    let o = dhan.orders_today().await.unwrap();
    assert_eq!(o.len(), 4);
    let a = &o[0];
    assert_eq!((a.id.as_str(), a.side, a.qty, a.filled_qty, a.remaining_qty, a.avg_price, a.kind, a.status.as_str()), ("112111182198", Side::Buy, 10, 10, 0, 1300.0, Some(OrderKind::Market), "traded"));
    assert_eq!((a.time_ms, a.updated_ms, a.tag.as_deref(), a.error.as_deref()), (Some(ist(9, 20, 31)), Some(ist(9, 20, 32)), Some("stonky-t1"), None));
    let b = &o[1];
    assert_eq!((b.status.as_str(), b.kind, b.product, b.price, b.trigger_price, b.error.as_deref(), b.tag.as_deref()), ("rejected", Some(OrderKind::Sl), Product::Cnc, 2990.5, 2995.0, Some("Insufficient holdings"), None));
    assert_eq!((o[2].status.as_str(), o[2].product, o[2].market.as_deref(), o[2].remaining_qty), ("partial", Product::Mtf, Some("index:INFY_BO"), 3));
    assert_eq!((o[3].status.as_str(), o[3].kind, o[3].remaining_qty), ("pending", Some(OrderKind::SlM), 10));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn trades_read_with_ids_and_ist_times() {
    let mock = Mock::with(&[("/trades", 200, TRADES)]);
    let (dhan, dir) = dhan(&mock).await;
    let t = dhan.trades_today().await.unwrap();
    assert_eq!(t.len(), 3);
    assert_eq!((t[0].id.as_str(), t[0].order_id.as_str(), t[0].qty, t[0].price, t[0].time_ms), ("50001", "112111182198", 6, 1299.5, Some(ist(9, 20, 31))));
    assert_eq!((t[1].qty, t[1].price), (4, 1300.75));
    assert_eq!((t[2].market.as_deref(), t[2].product, t[2].side), (Some("index:INFY_BO"), Product::Mtf, Side::Buy));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_refused_token_is_an_auth_error() {
    let mock = Mock::with(&[("/positions", 401, r#"{"errorType":"Invalid_Authentication","errorCode":"DH-901","errorMessage":"Client ID or user generated access token is invalid or expired."}"#)]);
    let (dhan, dir) = dhan(&mock).await;
    assert_eq!(dhan.positions().await, Err(BrokerError::Auth { expired: true }));
    assert_eq!(mock.heard.lock().unwrap().len(), 1, "not retried");
    let _ = std::fs::remove_dir_all(dir);
}
