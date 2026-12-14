//! Dhan's REST client and instrument list against a local mock server.
#![cfg(feature = "dhan")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use tradoor_brokers::dhan::Dhan;
use tradoor_brokers::dhan::rest::Rest;
use tradoor_brokers::{BrokerError, Broker, DhanConfig, DhanUrls, Instrument, InstrumentId, Interval, MarketData, Secret, Segment};
use tradoor_core::time::{DAY, MINUTE, days_from_civil};

const RELIANCE_5M: &str = include_str!("fixtures/dhan/intraday-reliance-5m-20261214.json");
const NIFTY_5M: &str = include_str!("fixtures/dhan/intraday-nifty-5m-20261214.json");
const RELIANCE_1D: &str = include_str!("fixtures/dhan/daily-reliance-20261201-20261212.json");
const DH905: &str = include_str!("fixtures/dhan/error-dh905.json");
const OHLC: &str = include_str!("fixtures/dhan/marketfeed-ohlc.json");
const COMPACT: &str = include_str!("fixtures/dhan/scrip-master-compact.csv");
const EMPTY: &str = r#"{"open":[],"high":[],"low":[],"close":[],"volume":[],"timestamp":[]}"#;
const TOKEN: &str = "test-access-token";

/// What the mock heard: path, body, whether `access-token` was the test token, the `client-id` header.
#[derive(Clone, Debug)]
struct Heard {
    path: String,
    body: serde_json::Value,
    token_ok: bool,
    client_id: Option<String>,
}

/// The mock's answers, in order; the last repeats.
#[derive(Clone, Default)]
struct Mock {
    heard: Arc<Mutex<Vec<Heard>>>,
    answers: Arc<Mutex<Vec<(u16, String)>>>,
}

impl Mock {
    fn answering(answers: Vec<(u16, &str)>) -> Self {
        Self { heard: Arc::default(), answers: Arc::new(Mutex::new(answers.into_iter().map(|(s, b)| (s, b.to_string())).collect())) }
    }

    fn heard(&self) -> Vec<Heard> {
        self.heard.lock().unwrap().clone()
    }
}

async fn answer(State(mock): State<Mock>, uri: axum::http::Uri, headers: HeaderMap, body: String) -> (StatusCode, String) {
    mock.heard.lock().unwrap().push(Heard {
        path: uri.path().to_string(),
        body: serde_json::from_str(&body).unwrap_or_default(),
        token_ok: headers.get("access-token").and_then(|v| v.to_str().ok()) == Some(TOKEN),
        client_id: headers.get("client-id").and_then(|v| v.to_str().ok()).map(str::to_string),
    });
    let mut answers = mock.answers.lock().unwrap();
    let (status, body) = if answers.len() > 1 { answers.remove(0) } else { answers[0].clone() };
    (StatusCode::from_u16(status).unwrap(), body)
}

/// Serves the mock; the REST root's URL.
async fn serve(mock: Mock) -> String {
    let app = Router::new()
        .route("/v2/{*path}", post(answer))
        .route("/scrip-master.csv", get(|| async { COMPACT }))
        .route("/missing.csv", get(|| async { (StatusCode::NOT_FOUND, "") }))
        .with_state(mock);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tradoor-dhan-rest-{name}-{}-{}", std::process::id(), tradoor_brokers::now_ms()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn config(root: &str, dir: &std::path::Path, instruments: &str) -> DhanConfig {
    DhanConfig::new("1100000000", TOKEN, dir).unwrap().with_urls(DhanUrls { rest: format!("{root}/v2"), feed: "ws://127.0.0.1:9".into(), instruments: format!("{root}{instruments}") })
}

fn rest(root: &str) -> Rest {
    let dir = temp_dir("rest");
    let c = config(root, &dir, "/scrip-master.csv");
    Rest::new(reqwest::Client::new(), c.urls.rest.clone(), Arc::new(c.tokens()), c.client_id.clone()).with_retries(3, 5)
}

fn reliance() -> Instrument {
    Instrument { id: InstrumentId::new("NSE_EQ:2885"), market: "index:RELIANCE_NS".into(), segment: Segment::NseEq, ticker: "RELIANCE".into(), isin: None, tick: 0.1, lot: 1 }
}

fn nifty() -> Instrument {
    Instrument { id: InstrumentId::new("IDX_I:13"), market: "index:NIFTY_50_NSEI".into(), segment: Segment::Index, ticker: "NIFTY".into(), isin: None, tick: 0.05, lot: 1 }
}

/// Midnight UTC of a date.
fn day(y: i64, m: u32, d: u32) -> i64 {
    days_from_civil(y, m, d) * DAY
}

#[tokio::test]
async fn intraday_history_is_chunked_by_ninety_days_and_merged() {
    // The first chunk answers RELIANCE's 14th; the last answers it again (deduplicated).
    let mock = Mock::answering(vec![(200, RELIANCE_5M), (200, EMPTY), (200, RELIANCE_5M)]);
    let root = serve(mock.clone()).await;
    let r = rest(&root);
    // 2026-06-01 00:00 IST .. 2026-12-15 00:00 IST: 197 IST days.
    let from = day(2026, 6, 1) - 330 * MINUTE;
    let to = day(2026, 12, 15) - 330 * MINUTE;
    let bars = r.history(&reliance(), Interval::M5, from, to).await.unwrap();
    assert_eq!(bars.len(), 75, "one day's bars, once");
    assert!(bars.windows(2).all(|w| w[0].open_time < w[1].open_time));

    let heard = mock.heard();
    let ranges: Vec<(String, String)> = heard.iter().map(|h| (h.body["fromDate"].as_str().unwrap().into(), h.body["toDate"].as_str().unwrap().into())).collect();
    assert_eq!(
        ranges,
        vec![("2026-06-01".into(), "2026-08-30".into()), ("2026-08-31".into(), "2026-11-29".into()), ("2026-11-30".into(), "2026-12-14".into())],
        "dates only, toDate inclusive, at most 90 days apart"
    );
    for h in &heard {
        assert_eq!(h.path, "/v2/charts/intraday");
        assert!(h.token_ok, "the access token is sent");
        assert_eq!(h.client_id, None, "charts need no client id");
        assert_eq!((h.body["securityId"].as_str(), h.body["exchangeSegment"].as_str(), h.body["instrument"].as_str(), h.body["interval"].as_str()), (Some("2885"), Some("NSE_EQ"), Some("EQUITY"), Some("5")));
    }
}

#[tokio::test]
async fn index_bars_after_the_close_are_dropped_and_the_window_is_kept() {
    let mock = Mock::answering(vec![(200, NIFTY_5M)]);
    let root = serve(mock.clone()).await;
    let r = rest(&root);
    let open = day(2026, 12, 14) + (3 * 60 + 45) * MINUTE;
    let bars = r.history(&nifty(), Interval::M5, open - 6 * 60 * MINUTE, open + 12 * 60 * MINUTE).await.unwrap();
    assert_eq!(bars.len(), 75, "the 19:50 IST bar is not a session bar");
    assert_eq!(mock.heard()[0].body["instrument"], "INDEX");
    assert_eq!(mock.heard()[0].body["exchangeSegment"], "IDX_I");
    // `to` is excluded and `from` included.
    let bars = r.history(&nifty(), Interval::M5, open + 5 * MINUTE, open + 15 * MINUTE).await.unwrap();
    assert_eq!(bars.iter().map(|c| c.open_time).collect::<Vec<_>>(), vec![open + 5 * MINUTE, open + 10 * MINUTE]);
    assert_eq!(r.history(&nifty(), Interval::M30, open, open + DAY).await, Err(BrokerError::Unsupported("this interval")));
    assert!(r.history(&nifty(), Interval::M5, open, open).await.unwrap().is_empty());
}

#[tokio::test]
async fn daily_history_asks_an_exclusive_end() {
    let mock = Mock::answering(vec![(200, RELIANCE_1D)]);
    let root = serve(mock.clone()).await;
    let bars = rest(&root).history(&reliance(), Interval::D1, day(2026, 12, 1), day(2026, 12, 12)).await.unwrap();
    assert_eq!(bars.len(), 9);
    assert_eq!(bars[0].open_time, day(2026, 12, 1));
    let h = &mock.heard()[0];
    assert_eq!(h.path, "/v2/charts/historical");
    assert_eq!((h.body["fromDate"].as_str(), h.body["toDate"].as_str()), (Some("2026-12-01"), Some("2026-12-12")));
}

#[tokio::test]
async fn too_many_is_waited_out() {
    let too_many = r#"{"data":{"805":"Too many requests. Further requests may result in the user being blocked."},"status":"failed"}"#;
    let mock = Mock::answering(vec![(429, too_many), (429, too_many), (200, RELIANCE_5M)]);
    let root = serve(mock.clone()).await;
    let started = std::time::Instant::now();
    let bars = rest(&root).intraday("NSE_EQ", "2885", "EQUITY", 5, 0, 0).await.unwrap();
    assert_eq!(bars.len(), 75);
    assert_eq!(mock.heard().len(), 3);
    assert!(started.elapsed() >= std::time::Duration::from_millis(15), "5 ms then 10 ms between tries");

    // Out of retries: the error says so.
    let mock = Mock::answering(vec![(429, too_many)]);
    let root = serve(mock.clone()).await;
    let r = rest(&root).with_retries(1, 5);
    assert!(matches!(r.intraday("NSE_EQ", "2885", "EQUITY", 5, 0, 0).await, Err(BrokerError::RateLimited { .. })));
    assert_eq!(mock.heard().len(), 2);
}

#[tokio::test]
async fn a_refused_token_is_not_retried() {
    let mock = Mock::answering(vec![(401, r#"{"errorType":"Invalid_Authentication","errorCode":"DH-901","errorMessage":"Client ID or user generated access token is invalid or expired."}"#)]);
    let root = serve(mock.clone()).await;
    assert_eq!(rest(&root).history(&reliance(), Interval::M5, day(2026, 12, 14), day(2026, 12, 15)).await, Err(BrokerError::Auth { expired: true }));
    assert_eq!(mock.heard().len(), 1);

    let mock = Mock::answering(vec![(401, r#"{"data":{"807":"Access token is expired"},"status":"failed"}"#)]);
    let root = serve(mock.clone()).await;
    assert_eq!(rest(&root).intraday("NSE_EQ", "2885", "EQUITY", 1, 0, 0).await, Err(BrokerError::Auth { expired: true }));

    let mock = Mock::answering(vec![(400, DH905)]);
    let root = serve(mock.clone()).await;
    let e = rest(&root).intraday("NSE_EQ", "2885", "EQUITY", 1, 0, 91).await.unwrap_err();
    assert!(matches!(e, BrokerError::Upstream { status: 400, ref code, .. } if code == "DH-905"), "{e:?}");
    assert_eq!(mock.heard().len(), 1, "a bad request is not retried");
}

#[tokio::test]
async fn server_errors_are_retried() {
    let mock = Mock::answering(vec![(502, "bad gateway"), (200, RELIANCE_5M)]);
    let root = serve(mock.clone()).await;
    assert_eq!(rest(&root).intraday("NSE_EQ", "2885", "EQUITY", 5, 0, 0).await.unwrap().len(), 75);
    assert_eq!(mock.heard().len(), 2);
}

#[tokio::test]
async fn the_market_quote_sends_the_client_id_and_integer_ids() {
    let mock = Mock::answering(vec![(200, OHLC)]);
    let root = serve(mock.clone()).await;
    let ids: Vec<InstrumentId> = ["NSE_EQ:2885", "NSE_EQ:2031", "IDX_I:13", "IDX_I:21", "NSE_EQ:999999"].into_iter().map(InstrumentId::from).collect();
    let q = rest(&root).ohlc(&ids).await.unwrap();
    assert_eq!(q.len(), 4, "an unknown id is absent");
    let rel = q[&InstrumentId::from("NSE_EQ:2885")];
    assert_eq!((rel.ltp, rel.open, rel.high, rel.low, rel.close), (1283.7, 1285.5, 1294.1, 1276.8, 1283.7));
    assert_eq!(q[&InstrumentId::from("NSE_EQ:2031")].ltp, 3525.0, "integer-valued JSON reads");
    let h = &mock.heard()[0];
    assert_eq!(h.path, "/v2/marketfeed/ohlc");
    assert_eq!(h.client_id.as_deref(), Some("1100000000"));
    assert_eq!(h.body, serde_json::json!({ "IDX_I": [13, 21], "NSE_EQ": [2885, 2031, 999999] }));
}

#[tokio::test]
async fn the_adapter_downloads_saves_and_rereads_instruments() {
    let mock = Mock::answering(vec![(200, RELIANCE_5M)]);
    let root = serve(mock.clone()).await;
    let dir = temp_dir("adapter");
    let dhan = Dhan::new(config(&root, &dir, "/scrip-master.csv")).unwrap();
    assert_eq!(dhan.id(), "dhan");
    assert!(dhan.resolve("index:RELIANCE_NS").is_none(), "nothing before the first list");
    let list = dhan.instruments().await.unwrap();
    assert!(list.len() > 40);
    assert_eq!(dhan.resolve("index:M_M_NS").unwrap().id, InstrumentId::from("NSE_EQ:2031"));
    let raws: Vec<_> = std::fs::read_dir(dir.join("brokers/dhan/instruments")).unwrap().collect();
    assert_eq!(raws.len(), 1, "the raw list is kept, gzipped");
    assert!(dir.join("brokers/dhan/instruments.json").exists());

    // A new adapter resolves from disk at once; today's list is not downloaded again.
    let again = Dhan::new(config(&root, &dir, "/missing.csv")).unwrap();
    assert_eq!(again.resolve("index:NIFTY_50_NSEI").unwrap().id, InstrumentId::from("IDX_I:13"));
    assert_eq!(again.instruments().await.unwrap().len(), list.len());
    // An old list stands in when the day's download fails.
    let json = dir.join("brokers/dhan/instruments.json");
    let text = std::fs::read_to_string(&json).unwrap();
    let mut saved: serde_json::Value = serde_json::from_str(&text).unwrap();
    saved["day"] = "19700101".into();
    std::fs::write(&json, saved.to_string()).unwrap();
    assert_eq!(again.instruments().await.unwrap().len(), list.len());

    // History through the trait.
    let md: Arc<dyn MarketData> = Arc::new(dhan);
    let rel = md.resolve("index:RELIANCE_NS").unwrap();
    assert_eq!(md.history(&rel, Interval::M5, day(2026, 12, 14), day(2026, 12, 15)).await.unwrap().len(), 75);

    // With no list anywhere, the failure shows.
    let none = Dhan::new(config(&root, &temp_dir("none"), "/missing.csv")).unwrap();
    assert!(matches!(none.instruments().await, Err(BrokerError::Upstream { status: 404, .. })));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn account_and_orders_stay_unsupported() {
    use tradoor_brokers::{Account, Orders, OrderKind, OrderRequest, Product, Side};
    let dhan = Dhan::new(config("http://127.0.0.1:9", &temp_dir("unsupported"), "/x")).unwrap();
    assert!(!dhan.caps().orders && !dhan.caps().account_read);
    assert!(matches!(dhan.funds().await, Err(BrokerError::Unsupported(_))));
    let req = OrderRequest { market: "index:RELIANCE_NS".into(), side: Side::Buy, qty: 1, kind: OrderKind::Market, product: Product::Cnc, price: None, trigger: None, tag: "t".into() };
    assert!(matches!(dhan.place(req).await, Err(BrokerError::Unsupported(_))));
    assert!(dhan.set_token(Secret::new("not-a-jwt")).is_err(), "a token that is not one is refused");
}
