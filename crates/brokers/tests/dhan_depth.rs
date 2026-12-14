//! Dhan's 20- and 200-level depth feeds against a local WebSocket server.
#![cfg(feature = "dhan")]

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tradoor_brokers::dhan::depth::{Depth, DepthConfig, DepthEvent, DepthFeed, Level, encode};
use tradoor_brokers::dhan::feed::{Directory, Target};
use tradoor_brokers::{DhanConfig, FeedStatus, InstrumentId, Secret, TokenStore};

/// A token with characters a URL's query must escape.
const TOKEN: &str = "eyJ.test+tok/en=&x";

struct Conn {
    path: String,
    query: String,
    from_client: mpsc::UnboundedReceiver<String>,
    to_client: mpsc::UnboundedSender<Message>,
    closed: mpsc::UnboundedReceiver<()>,
}

impl Conn {
    async fn next_request(&mut self) -> serde_json::Value {
        let text = timeout(Duration::from_secs(5), self.from_client.recv()).await.expect("a request in time").expect("connection open");
        serde_json::from_str(&text).unwrap()
    }

    fn send(&self, frame: Vec<u8>) {
        self.to_client.send(Message::binary(frame)).unwrap();
    }

    async fn closed_in_time(&mut self) -> bool {
        timeout(Duration::from_secs(5), self.closed.recv()).await.is_ok()
    }
}

/// A WebSocket server taking any number of connections; `refuse` answers the handshake with that status.
async fn mock(refuse: Option<u16>) -> (String, mpsc::UnboundedReceiver<Conn>, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let (tx, rx) = mpsc::unbounded_channel();
    let attempts = Arc::new(AtomicUsize::new(0));
    let counted = attempts.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            counted.fetch_add(1, Ordering::SeqCst);
            let tx = tx.clone();
            tokio::spawn(async move {
                let (mut path, mut query) = (String::new(), String::new());
                #[allow(clippy::result_large_err)]
                let cb = |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
                    path = req.uri().path().to_string();
                    query = req.uri().query().unwrap_or("").to_string();
                    match refuse {
                        Some(status) => Err(Response::builder().status(status).body(None).unwrap()),
                        None => Ok(resp),
                    }
                };
                let Ok(ws) = tokio_tungstenite::accept_hdr_async(stream, cb).await else { return };
                let (mut sink, mut stream) = ws.split();
                let (from_tx, from_client) = mpsc::unbounded_channel();
                let (to_client, mut to_rx) = mpsc::unbounded_channel::<Message>();
                let (closed_tx, closed) = mpsc::unbounded_channel();
                let _ = tx.send(Conn { path, query, from_client, to_client, closed });
                loop {
                    tokio::select! {
                        m = stream.next() => match m {
                            Some(Ok(Message::Text(t))) => { let _ = from_tx.send(t.to_string()); }
                            Some(Ok(Message::Close(_))) | None | Some(Err(_)) => { let _ = closed_tx.send(()); return; }
                            Some(Ok(_)) => {}
                        },
                        out = to_rx.recv() => match out {
                            Some(Message::Close(f)) => { let _ = sink.send(Message::Close(f)).await; let _ = closed_tx.send(()); return; }
                            Some(m) => { if sink.send(m).await.is_err() { return; } }
                            None => return,
                        },
                    }
                }
            });
        }
    });
    (url, rx, attempts)
}

fn tokens(name: &str) -> Arc<TokenStore> {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("tradoor-dhan-depth-{name}-{}-{}-{}", std::process::id(), tradoor_brokers::now_ms(), N.fetch_add(1, Ordering::SeqCst)));
    Arc::new(DhanConfig::new("1100000000", TOKEN, &dir).unwrap().tokens())
}

fn fast(url: &str) -> DepthConfig {
    let mut c = DepthConfig::with_urls(format!("{url}/twentydepth"), format!("{url}/twohundreddepth"), Secret::new("1100000000"));
    c.min_backoff = Duration::from_millis(20);
    c.max_backoff = Duration::from_millis(200);
    c.stale = Duration::from_secs(5);
    c.record_dir = None;
    c
}

fn directory() -> Directory {
    let mut d = HashMap::new();
    d.insert((1, 2885), Target { market: "index:RELIANCE_NS".into(), tick: 0.1 });
    d.insert((1, 11536), Target { market: "index:TCS_NS".into(), tick: 0.1 });
    d.insert((1, 1333), Target { market: "index:HDFCBANK_NS".into(), tick: 0.05 });
    Arc::new(RwLock::new(d))
}

fn ids(list: &[&str]) -> Vec<InstrumentId> {
    list.iter().map(|s| InstrumentId::from(*s)).collect()
}

async fn next_event(rx: &mut mpsc::Receiver<DepthEvent>) -> DepthEvent {
    timeout(Duration::from_secs(5), rx.recv()).await.expect("an event in time").expect("feed open")
}

async fn next_status(rx: &mut mpsc::Receiver<DepthEvent>, depth: Depth) -> FeedStatus {
    loop {
        if let DepthEvent::Status { depth: d, status, .. } = next_event(rx).await
            && d == depth
        {
            return status;
        }
    }
}

async fn next_side(rx: &mut mpsc::Receiver<DepthEvent>) -> (String, Depth, bool, Vec<Level>) {
    loop {
        if let DepthEvent::Side { market, depth, bid, levels, .. } = next_event(rx).await {
            return (market.to_string(), depth, bid, levels);
        }
    }
}

async fn next_conn(conns: &mut mpsc::UnboundedReceiver<Conn>) -> Conn {
    timeout(Duration::from_secs(5), conns.recv()).await.expect("a connection in time").unwrap()
}

fn listed(r: &serde_json::Value) -> Vec<String> {
    r["InstrumentList"].as_array().unwrap().iter().map(|i| format!("{}:{}", i["ExchangeSegment"].as_str().unwrap(), i["SecurityId"].as_str().unwrap())).collect()
}

#[tokio::test]
async fn the_20_level_feed_subscribes_the_list_and_reads_stacked_books() {
    let (url, mut conns, _) = mock(None).await;
    let (tx, mut rx) = mpsc::channel(1024);
    let feed = DepthFeed::new(fast(&url), tokens("twenty"), directory(), tx);
    feed.set_twenty(&ids(&["NSE_EQ:2885", "NSE_EQ:11536", "IDX_I:13"]));
    assert_eq!(next_status(&mut rx, Depth::Twenty).await, FeedStatus::Connecting);
    let mut c = next_conn(&mut conns).await;
    assert_eq!(c.path, "/twentydepth");
    assert!(c.query.contains("token=eyJ.test%2Btok%2Fen%3D%26x") && c.query.contains("clientId=1100000000") && c.query.ends_with("authType=2"), "the token encoded: {}", c.query);
    let r = c.next_request().await;
    assert_eq!((r["RequestCode"].as_u64(), r["InstrumentCount"].as_u64()), (Some(23), Some(2)));
    assert_eq!(listed(&r), ["NSE_EQ:2885", "NSE_EQ:11536"], "an index has no full depth");
    assert_eq!(next_status(&mut rx, Depth::Twenty).await, FeedStatus::Live { subscribed: 2 });

    // Bid then ask of each, stacked in one message; one instrument not in the directory.
    let mut frame = encode::side_20(true, 1, 2885, 1, &[(1283.7, 500, 3), (1283.6, 900, 4)]);
    frame.extend(encode::side_20(false, 1, 2885, 1, &[(1283.8, 70, 1)]));
    frame.extend(encode::side_20(true, 1, 999, 1, &[(1.0, 1, 1)]));
    frame.extend(encode::side_20(false, 1, 11536, 2, &[(3500.0, 10, 1)]));
    c.send(frame);
    let (m, d, bid, levels) = next_side(&mut rx).await;
    assert_eq!((m.as_str(), d, bid, levels.len()), ("index:RELIANCE_NS", Depth::Twenty, true, 2));
    assert_eq!(levels[0], Level { price: 1283.7, qty: 500, orders: 3 });
    let (m, _, bid, _) = next_side(&mut rx).await;
    assert_eq!((m.as_str(), bid), ("index:RELIANCE_NS", false));
    let (m, _, bid, _) = next_side(&mut rx).await;
    assert_eq!((m.as_str(), bid), ("index:TCS_NS", false), "the unknown instrument is skipped");

    // A new list: what went is unsubscribed, what is new subscribed, on the same connection.
    feed.set_twenty(&ids(&["NSE_EQ:11536", "NSE_EQ:1333"]));
    let un = c.next_request().await;
    assert_eq!((un["RequestCode"].as_u64(), listed(&un)), (Some(25), vec!["NSE_EQ:2885".to_string()]));
    let sub = c.next_request().await;
    assert_eq!((sub["RequestCode"].as_u64(), listed(&sub)), (Some(23), vec!["NSE_EQ:1333".to_string()]));

    // Nothing wanted: the connection is let go, with Dhan's disconnect request.
    feed.set_twenty(&[]);
    assert_eq!(c.next_request().await["RequestCode"], 12);
    assert!(c.closed_in_time().await);
}

#[tokio::test]
async fn the_200_level_feed_carries_one_market_and_reconnects_for_another() {
    let (url, mut conns, _) = mock(None).await;
    let (tx, mut rx) = mpsc::channel(1024);
    let feed = DepthFeed::new(fast(&url), tokens("full"), directory(), tx);
    feed.set_full(Some(&InstrumentId::from("NSE_EQ:2885")));
    let mut c = next_conn(&mut conns).await;
    assert_eq!(c.path, "/twohundreddepth");
    assert_eq!(c.next_request().await, serde_json::json!({ "RequestCode": 23, "ExchangeSegment": "NSE_EQ", "SecurityId": "2885" }));
    assert_eq!(next_status(&mut rx, Depth::TwoHundred).await, FeedStatus::Connecting);
    assert_eq!(next_status(&mut rx, Depth::TwoHundred).await, FeedStatus::Live { subscribed: 1 });
    let many: Vec<(f64, u32, u32)> = (0..200).map(|i| (1283.7 - f64::from(i) * 0.1, 100 + i, 1)).collect();
    let mut frame = encode::side_200(true, 1, 2885, &many);
    frame.extend(encode::side_200(false, 1, 2885, &[(1283.8, 5, 1)]));
    c.send(frame);
    let (m, d, bid, levels) = next_side(&mut rx).await;
    assert_eq!((m.as_str(), d, bid, levels.len()), ("index:RELIANCE_NS", Depth::TwoHundred, true, 200));
    assert_eq!(next_side(&mut rx).await.3.len(), 1);

    // Another market: this connection is closed and a new one carries it.
    feed.set_full(Some(&InstrumentId::from("NSE_EQ:11536")));
    assert_eq!(c.next_request().await["RequestCode"], 12);
    assert!(c.closed_in_time().await);
    let mut c2 = next_conn(&mut conns).await;
    assert_eq!(c2.next_request().await["SecurityId"], "11536");
    // Let go when nobody looks.
    feed.set_full(None);
    assert_eq!(c2.next_request().await["RequestCode"], 12);
}

#[tokio::test]
async fn a_refused_token_stops_until_a_new_one() {
    let (url, mut conns, attempts) = mock(None).await;
    let (tx, mut rx) = mpsc::channel(1024);
    let feed = DepthFeed::new(fast(&url), tokens("auth"), directory(), tx);
    feed.set_twenty(&ids(&["NSE_EQ:2885"]));
    let mut c = next_conn(&mut conns).await;
    c.next_request().await;
    assert_eq!(next_status(&mut rx, Depth::Twenty).await, FeedStatus::Connecting);
    assert_eq!(next_status(&mut rx, Depth::Twenty).await, FeedStatus::Live { subscribed: 1 });

    // 805 (the SDK's layout): down, and back after the backoff.
    c.send(encode::disconnect_sdk(805));
    match next_status(&mut rx, Depth::Twenty).await {
        FeedStatus::Down { reason, retry_in_ms } => assert!(reason.contains("805") && retry_in_ms == 20, "{reason}"),
        s => panic!("{s:?}"),
    }
    let mut c = next_conn(&mut conns).await;
    c.next_request().await;
    // 807 (the docs' layout): the token ran out. No more attempts until a new one.
    c.send(encode::disconnect_docs(807));
    loop {
        if next_status(&mut rx, Depth::Twenty).await == FeedStatus::AuthExpired {
            break;
        }
    }
    let before = attempts.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(300)).await;
    feed.set_twenty(&ids(&["NSE_EQ:2885", "NSE_EQ:1333"]));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(attempts.load(Ordering::SeqCst), before, "not retried with the same token, nor for a new list");
    feed.token_changed();
    let mut c = next_conn(&mut conns).await;
    assert_eq!(listed(&c.next_request().await).len(), 2);
}

#[tokio::test]
async fn a_refused_handshake_is_auth_expired_and_the_token_never_shows() {
    let (url, _conns, attempts) = mock(Some(401)).await;
    let (tx, mut rx) = mpsc::channel(1024);
    let feed = DepthFeed::new(fast(&url), tokens("refused"), directory(), tx);
    feed.set_full(Some(&InstrumentId::from("NSE_EQ:2885")));
    assert_eq!(next_status(&mut rx, Depth::TwoHundred).await, FeedStatus::Connecting);
    assert_eq!(next_status(&mut rx, Depth::TwoHundred).await, FeedStatus::AuthExpired);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(attempts.load(Ordering::SeqCst), 1);

    // Unreachable: backs off, the reason without the URL.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dead = format!("ws://{}", listener.local_addr().unwrap());
    drop(listener);
    let (tx, mut rx) = mpsc::channel(1024);
    let feed = DepthFeed::new(fast(&dead), tokens("dead"), directory(), tx);
    feed.set_twenty(&ids(&["NSE_EQ:2885"]));
    let mut waits = Vec::new();
    while waits.len() < 4 {
        if let FeedStatus::Down { reason, retry_in_ms } = next_status(&mut rx, Depth::Twenty).await {
            assert!(!reason.contains("tok") && !reason.contains("1100000000"), "{reason}");
            waits.push(retry_in_ms);
        }
    }
    assert_eq!(waits, vec![20, 40, 80, 160]);
}
