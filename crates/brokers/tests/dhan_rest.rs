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
const DETAILED: &str = include_str!("fixtures/dhan/scrip-master-detailed.csv");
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
        .route("/scrip-master-detailed.csv", get(|| async { DETAILED }))
        .route("/missing.csv", get(|| async { (StatusCode::NOT_FOUND, "") }))
        .with_state(mock);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

fn temp_dir(name: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!("tradoor-dhan-rest-{name}-{}-{}-{}", std::process::id(), tradoor_brokers::now_ms(), N.fetch_add(1, Ordering::SeqCst)));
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
    Instrument { id: InstrumentId::new("NSE_EQ:2885"), market: "index:RELIANCE_NS".into(), segment: Segment::NseEq, ticker: "RELIANCE".into(), isin: None, tick: 0.1, lot: 1, limits: None }
}

fn nifty() -> Instrument {
    Instrument { id: InstrumentId::new("IDX_I:13"), market: "index:NIFTY_50_NSEI".into(), segment: Segment::Index, ticker: "NIFTY".into(), isin: None, tick: 0.05, lot: 1, limits: None }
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
    assert_eq!(again.list_day().as_deref(), Some("19700101"), "the old list's day, so its limits read as stale");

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
async fn the_detailed_list_gives_the_days_price_limits() {
    let mock = Mock::answering(vec![]);
    let root = serve(mock.clone()).await;
    let dir = temp_dir("limits");
    let dhan = Dhan::new(config(&root, &dir, "/scrip-master-detailed.csv")).unwrap();
    assert_eq!(dhan.list_day(), None, "no list yet");
    dhan.instruments().await.unwrap();
    let today = tradoor_brokers::dhan::instruments::list_day(tradoor_brokers::now_ms());
    assert_eq!(dhan.list_day().as_deref(), Some(today.as_str()));
    let rel = dhan.resolve("index:RELIANCE_NS").unwrap().limits.unwrap();
    assert_eq!((rel.upper, rel.lower, rel.freeze_qty), (1413.1, 1156.3, Some(67662)));

    // Today's list saved before limits were kept is read again from the day's raw file.
    let json = dir.join("brokers/dhan/instruments.json");
    let mut saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&json).unwrap()).unwrap();
    for i in saved["instruments"].as_array_mut().unwrap() {
        i.as_object_mut().unwrap().remove("limits");
    }
    std::fs::write(&json, saved.to_string()).unwrap();
    let again = Dhan::new(config(&root, &dir, "/missing.csv")).unwrap();
    assert_eq!(again.resolve("index:RELIANCE_NS").unwrap().limits, None, "as saved");
    again.instruments().await.unwrap();
    assert_eq!(again.resolve("index:RELIANCE_NS").unwrap().limits.map(|l| l.upper), Some(1413.1));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 15:30 IST on a date, true epoch ms.
fn ist_close(y: i64, m: u32, d: u32) -> i64 {
    day(y, m, d) + (15 * 60 + 30 - 330) * MINUTE
}

#[tokio::test]
async fn index_futures_resolve_to_their_front_contract_and_ask_futidx_history() {
    let mock = Mock::answering(vec![(200, NIFTY_5M)]);
    let root = serve(mock.clone()).await;
    let dir = temp_dir("futures");
    let dhan = Dhan::new(config(&root, &dir, "/scrip-master-detailed.csv")).unwrap();
    let list = dhan.instruments().await.unwrap();
    // The BSE indices, and the continuous markets as their front contracts (the fixture's run to Feb 2027).
    assert_eq!(list.iter().find(|i| i.market == "index:BANKEX").map(|i| i.id.as_str()), Some("IDX_I:69"));
    if tradoor_brokers::now_ms() < ist_close(2026, 12, 29) {
        assert_eq!(list.iter().find(|i| i.market == "index:NIFTY_FUT_NSEI").map(|i| (i.id.as_str(), i.segment)), Some(("NSE_FNO:58875", Segment::NseFno)));
        assert_eq!(dhan.resolve("index:BANKNIFTY_FUT_NSEI").map(|i| i.id), Some(InstrumentId::from("NSE_FNO:58872")));
        assert_eq!(dhan.front_contract("index:NIFTY_FUT_NSEI").map(|c| (c.ticker, c.expiry)), Some(("NIFTY-Dec2026-FUT".into(), "2026-12-29".into())));
    }
    let before = ist_close(2026, 12, 29) - MINUTE;
    let nifty = dhan.resolve_at("index:NIFTY_FUT_NSEI", before).unwrap();
    assert_eq!((nifty.id.as_str(), nifty.segment, nifty.ticker.as_str(), nifty.lot, nifty.tick), ("NSE_FNO:58875", Segment::NseFno, "NIFTY-Dec2026-FUT", 65, 0.1));
    assert_eq!(dhan.resolve_at("index:NIFTY_FUT_NSEI", before + MINUTE).unwrap().id.as_str(), "NSE_FNO:54749", "rolled at the close of expiry day");
    let sensex = dhan.resolve_at("index:SENSEX_FUT_BSEI", before).unwrap();
    assert_eq!((sensex.id.as_str(), sensex.segment), ("BSE_FNO:1145756", Segment::BseFno));
    assert_eq!(dhan.resolve_at("index:NIFTY_FUT_NSEI", ist_close(2027, 2, 23)), None);
    assert!(dhan.resolve("index:FINNIFTY_FUT_NSEI").is_none());

    // Intraday: the contract's own bars, as FUTIDX on NSE_FNO.
    let r = rest(&root);
    let open = day(2026, 12, 14) - 330 * MINUTE;
    r.history(&nifty, Interval::M5, open, open + DAY).await.unwrap();
    // Daily: continuous by expiryCode 0, on the front contract's id.
    r.history(&sensex, Interval::D1, day(2026, 12, 1), day(2026, 12, 12)).await.unwrap();
    let heard = mock.heard();
    let ask = |h: &Heard| (h.path.clone(), h.body["securityId"].as_str().map(str::to_string), h.body["exchangeSegment"].as_str().map(str::to_string), h.body["instrument"].as_str().map(str::to_string));
    assert_eq!(ask(&heard[0]), ("/v2/charts/intraday".into(), Some("58875".into()), Some("NSE_FNO".into()), Some("FUTIDX".into())));
    assert_eq!(ask(&heard[1]), ("/v2/charts/historical".into(), Some("1145756".into()), Some("BSE_FNO".into()), Some("FUTIDX".into())));
    assert_eq!(heard[1].body["expiryCode"].as_i64(), Some(0));
    assert_eq!(tradoor_brokers::dhan::rest::instrument_kind(Segment::Index, "IDX_I"), "INDEX");
    assert_eq!(tradoor_brokers::dhan::rest::instrument_kind(Segment::NseEq, "NSE_FNO"), "FUTIDX");

    // The depth feeds carry NSE's futures, not BSE's (docs/brokers/dhan-api.md §5.4).
    assert!(tradoor_brokers::dhan::depth::carries(&nifty.id));
    assert!(!tradoor_brokers::dhan::depth::carries(&sensex.id));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn orders_stay_unsupported() {
    use tradoor_brokers::{Orders, OrderId, OrderKind, OrderModify, OrderRequest, Product, Side};
    let dhan = Dhan::new(config("http://127.0.0.1:9", &temp_dir("unsupported"), "/x")).unwrap();
    assert!(!dhan.caps().orders && dhan.caps().account_read, "the account is read; no order is placed");
    let id = OrderId("1".into());
    assert!(matches!(dhan.modify(&id, OrderModify::default()).await, Err(BrokerError::Unsupported(_))));
    assert!(matches!(dhan.cancel(&id).await, Err(BrokerError::Unsupported(_))));
    let req = OrderRequest { market: "index:RELIANCE_NS".into(), side: Side::Buy, qty: 1, kind: OrderKind::Market, product: Product::Cnc, price: None, trigger: None, tag: "t".into() };
    assert!(matches!(dhan.place(req).await, Err(BrokerError::Unsupported(_))));
    assert!(dhan.set_token(Secret::new("not-a-jwt")).is_err(), "a token that is not one is refused");
}

// ---- RenewToken ----------------------------------------------------------------

const CLIENT: &str = "1100000000";

/// A JWT whose payload is `claims`; the signature is junk, as it is never checked.
fn jwt(claims: &str) -> String {
    use base64::Engine;
    let e = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    format!("{}.{}.c2lnbmF0dXJl", e.encode(r#"{"alg":"HS512","typ":"JWT"}"#), e.encode(claims))
}

/// A Dhan token for `client` running out `hours` from now.
fn token_for(client: &str, hours: i64) -> String {
    jwt(&format!(r#"{{"iss":"dhan","exp":{},"dhanClientId":"{client}"}}"#, tradoor_brokers::now_ms() / 1000 + hours * 3600))
}

/// A request: method, path, every header by name, and the body.
type Request = (String, String, Vec<(String, String)>, String);

/// What the RenewToken mock heard, and what it answers.
#[derive(Clone, Default)]
struct RenewMock {
    heard: Arc<Mutex<Vec<Request>>>,
    answer: Arc<Mutex<(u16, String)>>,
    /// How long it takes to answer, ms.
    delay_ms: Arc<std::sync::atomic::AtomicU64>,
}

async fn renew_answer(State(mock): State<RenewMock>, method: axum::http::Method, uri: axum::http::Uri, headers: HeaderMap, body: String) -> (StatusCode, String) {
    let all = headers.iter().map(|(k, v)| (k.as_str().to_string(), v.to_str().unwrap_or("").to_string())).collect();
    mock.heard.lock().unwrap().push((method.to_string(), uri.path().to_string(), all, body));
    let delay = mock.delay_ms.load(std::sync::atomic::Ordering::SeqCst);
    if delay > 0 {
        tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
    }
    let (status, body) = mock.answer.lock().unwrap().clone();
    (StatusCode::from_u16(status).unwrap(), body)
}

/// A Dhan adapter whose token is `current` (from the environment), talking to a RenewToken mock answering `status`, `body`.
async fn renewing(name: &str, current: &str, status: u16, body: &str) -> (Dhan, RenewMock, PathBuf) {
    let mock = RenewMock { heard: Arc::default(), answer: Arc::new(Mutex::new((status, body.to_string()))), delay_ms: Arc::default() };
    let app = Router::new().route("/v2/RenewToken", get(renew_answer).post(renew_answer)).with_state(mock.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let dir = temp_dir(name);
    let config = DhanConfig::new(CLIENT, current, &dir).unwrap().with_urls(DhanUrls { rest: format!("http://{addr}/v2"), feed: "ws://127.0.0.1:9".into(), instruments: "http://127.0.0.1:9/x".into() });
    (Dhan::new(config).unwrap(), mock, dir)
}

fn renewal(token: &str) -> String {
    serde_json::json!({ "dhanClientId": CLIENT, "dhanClientName": "JOHN DOE", "dhanClientUcc": "ABCD12345E", "givenPowerOfAttorney": true, "accessToken": token, "expiryTime": "2030-01-01T09:00:00.000" }).to_string()
}

#[tokio::test]
async fn renew_sends_the_token_and_dhan_client_id_and_saves_the_new_token() {
    let old = token_for(CLIENT, 2);
    let new = token_for(CLIENT, 26);
    let (dhan, mock, dir) = renewing("renew-ok", &old, 200, &renewal(&new)).await;
    let before = dhan.token();
    let info = dhan.renew_token().await.unwrap();
    assert!(info.valid && info.expires_at > before.expires_at);
    assert_eq!(dhan.token(), info, "used from now on");
    assert_eq!(dhan.token_source(), tradoor_brokers::TokenSource::Saved);

    let heard = mock.heard.lock().unwrap().clone();
    assert_eq!(heard.len(), 1);
    let (method, path, headers, body) = &heard[0];
    // Exactly the docs' sample (docs.dhanhq.co/api/v2/authentication/renew-token) and DhanHQ-py's
    // `DhanLogin.renew_token` (src/dhanhq/auth.py:122-149): GET, no query, no body.
    assert_eq!((method.as_str(), path.as_str()), ("GET", "/v2/RenewToken"));
    assert!(body.is_empty(), "no body");
    let header = |k: &str| headers.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
    assert_eq!(header("access-token"), Some(old.clone()), "the token in use, in `access-token`");
    // HTTP/1 header names travel lower-cased; `dhanClientId` is what is sent.
    assert_eq!(header("dhanclientid"), Some(CLIENT.to_string()), "the client id in `dhanClientId`");
    assert_eq!(header("client-id"), None, "not the market-quote header");
    // Nothing of ours beyond those two: no JSON content type, and reqwest's own `Accept: */*`, as curl's.
    assert_eq!(header("content-type"), None);
    assert_eq!(header("content-length").filter(|l| l != "0"), None);
    assert_eq!(header("accept").as_deref(), Some("*/*"));
    let ours: Vec<&str> = headers.iter().map(|(n, _)| n.as_str()).filter(|n| !["host", "accept", "user-agent", "accept-encoding", "content-length"].contains(n)).collect();
    assert_eq!(ours, ["access-token", "dhanclientid"], "only the documented headers");

    // Saved in the secrets folder, readable by this user only, and read back at the next start.
    let file = dir.join("secrets/dhan/token.json");
    assert!(std::fs::read_to_string(&file).unwrap().contains(&new));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    let again = DhanConfig::new(CLIENT, &old, &dir).unwrap().tokens();
    assert_eq!(again.current().unwrap().expose(), new);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn renew_errors_map_and_keep_the_old_token() {
    let old = token_for(CLIENT, 2);
    for (status, body, want) in [
        (401, r#"{"errorType":"Invalid_Authentication","errorCode":"DH-901","errorMessage":"Client ID or user generated access token is invalid or expired."}"#, BrokerError::Auth { expired: true }),
        (401, r#"{"data":{"807":"Access token is expired"},"status":"failed"}"#, BrokerError::Auth { expired: true }),
        (401, r#"{"data":{"809":"Access token is invalid"},"status":"failed"}"#, BrokerError::Auth { expired: false }),
        (401, "", BrokerError::Auth { expired: false }),
        // As Dhan answers a token it no longer takes (seen live, 2026-12-15): the token, not a turned-away request.
        (400, r#"{"errorType":"Order_Error","errorCode":"DH-906","errorMessage":"Invalid Token"}"#, BrokerError::Auth { expired: false }),
        (429, r#"{"data":{"805":"Too many requests"},"status":"failed"}"#, BrokerError::RateLimited { retry_ms: 15 * 60_000 }),
    ] {
        let (dhan, _, dir) = renewing("renew-err", &old, status, body).await;
        let before = dhan.token();
        assert_eq!(dhan.renew_token().await.unwrap_err(), want, "{status} {body}");
        assert_eq!(dhan.token(), before);
        assert!(!dir.join("secrets/dhan/token.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
    // A request Dhan turns away: its code and message are kept (the token is not in them), the old token stays.
    for (body, code, msg) in [
        (r#"{"errorType":"Order_Error","errorCode":"DH-906","errorMessage":"Market is Closed!"}"#, "DH-906", "Market is Closed!"),
        (r#"{"errorType":"Input_Exception","errorCode":"DH-905","errorMessage":"Missing required fields, bad values for parameters etc."}"#, "DH-905", "Missing required fields, bad values for parameters etc."),
    ] {
        let (dhan, mock, dir) = renewing("renew-906", &old, 400, body).await;
        let before = dhan.token();
        let err = dhan.renew_token().await.unwrap_err();
        assert_eq!(err, BrokerError::Upstream { status: 400, code: code.into(), msg: msg.into() });
        assert!(!err.is_transient(), "not retried by the client");
        assert_eq!(mock.heard.lock().unwrap().len(), 1, "asked once");
        assert_eq!(dhan.token(), before);
        assert!(!dir.join("secrets/dhan/token.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
    let (dhan, _, dir) = renewing("renew-500", &old, 500, "oops").await;
    assert!(matches!(dhan.renew_token().await.unwrap_err(), BrokerError::Upstream { status: 500, .. }));
    let _ = std::fs::remove_dir_all(&dir);
    // A 200 without a token, or with junk for one.
    for body in [r#"{"dhanClientId":"1100000000"}"#.to_string(), "not json".into(), renewal("not-a-jwt")] {
        let (dhan, _, dir) = renewing("renew-junk", &old, 200, &body).await;
        assert!(matches!(dhan.renew_token().await.unwrap_err(), BrokerError::Decode(_) | BrokerError::Config(_)), "{body}");
        assert!(!dir.join("secrets/dhan/token.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[tokio::test]
async fn an_expired_token_is_never_sent_to_renew() {
    let (dhan, mock, dir) = renewing("renew-expired", &token_for(CLIENT, -1), 200, &renewal(&token_for(CLIENT, 24))).await;
    assert_eq!(dhan.renew_token().await.unwrap_err(), BrokerError::Auth { expired: true });
    assert!(mock.heard.lock().unwrap().is_empty(), "Dhan renews only a valid token: not asked");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_renewed_token_for_another_client_is_refused() {
    let old = token_for(CLIENT, 2);
    // The new token's own claim names another client.
    let other = token_for("1100000009", 26);
    let (dhan, _, dir) = renewing("renew-other", &old, 200, &renewal(&other)).await;
    let err = dhan.renew_token().await.unwrap_err();
    assert!(matches!(&err, BrokerError::Config(m) if !m.contains("1100000009") && !m.contains(&other)), "{err:?}");
    assert!(!dir.join("secrets/dhan/token.json").exists());
    let _ = std::fs::remove_dir_all(&dir);
    // The answer names another client, whatever the token says.
    let body = renewal(&token_for(CLIENT, 26)).replace(r#""dhanClientId":"1100000000""#, r#""dhanClientId":"1100000009""#);
    let (dhan, _, dir) = renewing("renew-other-body", &old, 200, &body).await;
    assert!(matches!(dhan.renew_token().await.unwrap_err(), BrokerError::Config(_)));
    assert!(!dir.join("secrets/dhan/token.json").exists());
    let _ = std::fs::remove_dir_all(&dir);
    // One that runs out no later than the current one, or has run out.
    for new in [token_for(CLIENT, 1), token_for(CLIENT, -1)] {
        let (dhan, _, dir) = renewing("renew-short", &old, 200, &renewal(&new)).await;
        let err = dhan.renew_token().await.unwrap_err();
        assert!(matches!(&err, BrokerError::Config(m) if !m.contains(&new)), "{err:?}");
        assert!(!err.to_string().contains(&new));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[tokio::test]
async fn a_window_without_candles_is_empty_not_a_refusal() {
    // Dhan answers DH-907 for a window it has no candles for (before a listing): an empty window.
    let dh907 = r#"{"errorType":"Data_Error","errorCode":"DH-907","errorMessage":"System is unable to fetch data due to incorrect parameters or no data present"}"#;
    let root = serve(Mock::answering(vec![(400, dh907)])).await;
    let r = rest(&root);
    assert!(r.history(&reliance(), Interval::D1, day(2000, 1, 3), day(2000, 2, 1)).await.unwrap().is_empty());
    assert!(r.history(&reliance(), Interval::M5, day(2000, 1, 3), day(2000, 2, 1)).await.unwrap().is_empty());
    // Other refusals stay errors.
    let bad = r#"{"errorType":"Input_Exception","errorCode":"DH-905","errorMessage":"bad"}"#;
    let root = serve(Mock::answering(vec![(400, bad)])).await;
    assert!(matches!(rest(&root).history(&reliance(), Interval::D1, day(2000, 1, 3), day(2000, 2, 1)).await, Err(BrokerError::Upstream { ref code, .. }) if code == "DH-905"));
}

/// A token pasted while a renewal is on its way is the one kept: the
/// renewal of the old one, answered after, does not overwrite it.
#[tokio::test]
async fn a_token_pasted_during_a_renewal_is_not_overwritten_by_it() {
    use tradoor_brokers::Adapter;
    let old = token_for(CLIENT, 2);
    let renewed = token_for(CLIENT, 26);
    let pasted = token_for(CLIENT, 25);
    let (dhan, mock, dir) = renewing("renew-race", &old, 200, &renewal(&renewed)).await;
    mock.delay_ms.store(400, std::sync::atomic::Ordering::SeqCst);
    let (renewal, set) = tokio::join!(dhan.renew_token(), async {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        dhan.set_token(Secret::new(&pasted))
    });
    set.unwrap();
    assert!(matches!(renewal, Err(BrokerError::Config(_))), "{renewal:?}");
    let again = DhanConfig::new(CLIENT, &old, &dir).unwrap().tokens();
    assert_eq!(again.current().unwrap().expose(), pasted, "the pasted token stays saved");
    let _ = std::fs::remove_dir_all(&dir);
}
