//! Dhan's live feed against a local WebSocket server.
#![cfg(feature = "dhan")]

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tradoor_brokers::dhan::feed::{Directory, Feed, FeedConfig, Target};
use tradoor_brokers::dhan::packets::{Quote, encode};
use tradoor_brokers::{DhanConfig, DhanUrls, FeedEvent, FeedStatus, InstrumentId, Secret, TokenStore};

const TOKEN: &str = "test-access-token";

/// One connection the mock took: its query, what the client sent, and a way to send it frames.
struct Conn {
    query: String,
    from_client: mpsc::UnboundedReceiver<String>,
    to_client: mpsc::UnboundedSender<Message>,
}

impl Conn {
    /// The next text message, parsed.
    async fn next_request(&mut self) -> serde_json::Value {
        let text = timeout(Duration::from_secs(5), self.from_client.recv()).await.expect("a request in time").expect("connection open");
        serde_json::from_str(&text).unwrap()
    }

    /// Subscribe requests until `n` instruments were asked for: (code, count) per message, and the ids.
    async fn requests_for(&mut self, n: usize) -> (Vec<(u64, u64)>, Vec<String>) {
        let (mut msgs, mut ids) = (Vec::new(), Vec::new());
        while ids.len() < n {
            let r = self.next_request().await;
            msgs.push((r["RequestCode"].as_u64().unwrap(), r["InstrumentCount"].as_u64().unwrap()));
            for i in r["InstrumentList"].as_array().unwrap() {
                ids.push(format!("{}:{}", i["ExchangeSegment"].as_str().unwrap(), i["SecurityId"].as_str().unwrap()));
            }
        }
        (msgs, ids)
    }

    fn send(&self, frame: Vec<u8>) {
        self.to_client.send(Message::binary(frame)).unwrap();
    }
}

/// A WebSocket server taking any number of connections; `refuse` answers the
/// handshake with that HTTP status instead.
async fn mock(refuse: Option<u16>) -> (String, mpsc::UnboundedReceiver<Conn>, Arc<std::sync::atomic::AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let (tx, rx) = mpsc::unbounded_channel();
    let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = attempts.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let tx = tx.clone();
            tokio::spawn(async move {
                let mut query = String::new();
                #[allow(clippy::result_large_err)]
                let cb = |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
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
                let _ = tx.send(Conn { query, from_client, to_client });
                loop {
                    tokio::select! {
                        m = stream.next() => match m {
                            Some(Ok(Message::Text(t))) => { let _ = from_tx.send(t.to_string()); }
                            Some(Ok(_)) => {}
                            _ => return,
                        },
                        out = to_rx.recv() => match out {
                            Some(Message::Close(f)) => { let _ = sink.send(Message::Close(f)).await; return; }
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

fn tokens(dir_name: &str) -> Arc<TokenStore> {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!("tradoor-dhan-feed-{dir_name}-{}-{}-{}", std::process::id(), tradoor_brokers::now_ms(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    Arc::new(DhanConfig::new("1100000000", TOKEN, &dir).unwrap().tokens())
}

fn fast(url: &str) -> FeedConfig {
    let mut c = FeedConfig::new(url, Secret::new("1100000000"));
    c.min_backoff = Duration::from_millis(20);
    c.max_backoff = Duration::from_millis(200);
    c.stale = Duration::from_secs(5);
    c.record_dir = None;
    c
}

fn directory() -> Directory {
    let mut d = HashMap::new();
    d.insert((1, 2885), Target { market: "index:RELIANCE_NS".into(), tick: 0.1 });
    d.insert((0, 13), Target { market: "index:NIFTY_50_NSEI".into(), tick: 0.05 });
    Arc::new(RwLock::new(d))
}

fn ids(list: &[&str]) -> Vec<InstrumentId> {
    list.iter().map(|s| InstrumentId::from(*s)).collect()
}

/// The next status, skipping ticks.
async fn next_status(rx: &mut mpsc::Receiver<FeedEvent>) -> FeedStatus {
    loop {
        match timeout(Duration::from_secs(5), rx.recv()).await.expect("an event in time").expect("feed open") {
            FeedEvent::Status(s) => return s,
            FeedEvent::Tick(_) => {}
        }
    }
}

async fn next_tick(rx: &mut mpsc::Receiver<FeedEvent>) -> tradoor_brokers::Tick {
    loop {
        match timeout(Duration::from_secs(5), rx.recv()).await.expect("an event in time").expect("feed open") {
            FeedEvent::Tick(t) => return t,
            FeedEvent::Status(_) => {}
        }
    }
}

async fn next_conn(conns: &mut mpsc::UnboundedReceiver<Conn>) -> Conn {
    timeout(Duration::from_secs(5), conns.recv()).await.expect("a connection in time").unwrap()
}

#[tokio::test]
async fn subscribes_in_hundreds_and_turns_packets_into_ticks() {
    let (url, mut conns, _) = mock(None).await;
    let (tx, mut rx) = mpsc::channel(1024);
    let feed = Feed::new(fast(&url), tokens("ticks"), directory(), tx);
    let mut wanted = ids(&["NSE_EQ:2885", "IDX_I:13"]);
    wanted.extend((1..=248).map(|i| InstrumentId(format!("NSE_EQ:{}", 100_000 + i))));
    wanted.push(InstrumentId::from("NSE_EQ:2885")); // a repeat counts once
    wanted.push(InstrumentId::from("NOPE:1")); // not a feed segment: left out
    feed.set_wanted(&wanted);

    assert_eq!(next_status(&mut rx).await, FeedStatus::Connecting);
    let mut c = next_conn(&mut conns).await;
    assert!(c.query.contains("version=2") && c.query.contains(&format!("token={TOKEN}")) && c.query.contains("clientId=1100000000") && c.query.contains("authType=2"));
    let (msgs, got) = c.requests_for(250).await;
    assert_eq!(msgs, vec![(17, 100), (17, 100), (17, 50)], "Quote mode, at most 100 a message");
    assert_eq!(got[0], "NSE_EQ:2885");
    assert_eq!(got[1], "IDX_I:13");
    assert_eq!(next_status(&mut rx).await, FeedStatus::Live { subscribed: 250 });

    // A stacked frame: previous close, a quote, an index ticker, and an instrument not in the directory.
    let q = Quote { ltp: 1283.7, ltq: 7, ltt: 1_797_241_799 + 19_800, atp: 1284.12, volume: 9_000_000, open: 1285.5, high: 1294.1, low: 1276.8, ..Default::default() };
    let mut frame = encode::prev_close(1, 2885, 1280.0);
    frame.extend(encode::quote(1, 2885, &q));
    frame.extend(encode::ticker(0, 13, 25931.55, 1_797_241_800 + 19_800));
    frame.extend(encode::quote(1, 999, &q));
    c.send(frame);
    let t = next_tick(&mut rx).await;
    assert_eq!(&*t.market, "index:RELIANCE_NS");
    assert_eq!((t.ltp, t.ltq, t.cum_volume, t.prev_close, t.seq), (1283.7, 7, 9_000_000, Some(1280.0), 1));
    assert_eq!(t.ltt_ms, 1_797_241_799_000, "IST wall-clock seconds, assumed out of session");
    assert_eq!(t.day_ohl, Some([1285.5, 1294.1, 1276.8]));
    let t = next_tick(&mut rx).await;
    assert_eq!((&*t.market, t.ltp), ("index:NIFTY_50_NSEI", 25931.55));
    assert!(timeout(Duration::from_millis(200), rx.recv()).await.is_err(), "nothing for an unknown instrument");

    // A smaller wanted set: unsubscribe what went, subscribe what is new.
    feed.set_wanted(&ids(&["NSE_EQ:2885", "BSE_EQ:500325"]));
    let (unsub, gone) = c.requests_for(249).await;
    assert_eq!(unsub, vec![(18, 100), (18, 100), (18, 49)], "unsubscribed first, in hundreds too");
    assert!(gone.contains(&"IDX_I:13".to_string()) && !gone.contains(&"NSE_EQ:2885".to_string()));
    let sub = c.next_request().await;
    assert_eq!(sub["RequestCode"], 17);
    assert_eq!(sub["InstrumentList"], serde_json::json!([{ "ExchangeSegment": "BSE_EQ", "SecurityId": "500325" }]));
    assert_eq!(next_status(&mut rx).await, FeedStatus::Live { subscribed: 2 });
    drop(feed);
}

#[tokio::test]
async fn a_dropped_connection_is_made_again_and_resubscribed() {
    let (url, mut conns, _) = mock(None).await;
    let (tx, mut rx) = mpsc::channel(1024);
    let feed = Feed::new(fast(&url), tokens("reconnect"), directory(), tx);
    feed.set_wanted(&ids(&["NSE_EQ:2885", "IDX_I:13"]));
    let mut c = next_conn(&mut conns).await;
    assert_eq!(c.requests_for(2).await.1, vec!["NSE_EQ:2885", "IDX_I:13"]);
    assert_eq!(next_status(&mut rx).await, FeedStatus::Connecting);
    assert_eq!(next_status(&mut rx).await, FeedStatus::Live { subscribed: 2 });

    c.to_client.send(Message::Close(None)).unwrap();
    match next_status(&mut rx).await {
        FeedStatus::Down { retry_in_ms, .. } => assert_eq!(retry_in_ms, 20),
        s => panic!("{s:?}"),
    }
    assert_eq!(next_status(&mut rx).await, FeedStatus::Connecting);
    let mut again = next_conn(&mut conns).await;
    assert_eq!(again.requests_for(2).await.1, vec!["NSE_EQ:2885", "IDX_I:13"], "everything again");
    assert_eq!(next_status(&mut rx).await, FeedStatus::Live { subscribed: 2 });

    // A wanted set changed while down is what the next connection subscribes.
    again.to_client.send(Message::Close(None)).unwrap();
    assert!(matches!(next_status(&mut rx).await, FeedStatus::Down { retry_in_ms: 40, .. }), "backing off");
    feed.set_wanted(&ids(&["IDX_I:13"]));
    let mut third = next_conn(&mut conns).await;
    assert_eq!(third.requests_for(1).await.1, vec!["IDX_I:13"]);
}

#[tokio::test]
async fn disconnect_codes_close_the_feed() {
    let (url, mut conns, attempts) = mock(None).await;
    let (tx, mut rx) = mpsc::channel(1024);
    let feed = Feed::new(fast(&url), tokens("disconnect"), directory(), tx);
    feed.set_wanted(&ids(&["NSE_EQ:2885"]));
    let mut c = next_conn(&mut conns).await;
    c.requests_for(1).await;
    assert_eq!(next_status(&mut rx).await, FeedStatus::Connecting);
    assert_eq!(next_status(&mut rx).await, FeedStatus::Live { subscribed: 1 });

    // 805: too many connections. Down, and back.
    c.send(encode::disconnect(805));
    match next_status(&mut rx).await {
        FeedStatus::Down { reason, .. } => assert!(reason.contains("805"), "{reason}"),
        s => panic!("{s:?}"),
    }
    let mut c = next_conn(&mut conns).await;
    c.requests_for(1).await;
    assert_eq!(next_status(&mut rx).await, FeedStatus::Connecting);
    assert_eq!(next_status(&mut rx).await, FeedStatus::Live { subscribed: 1 });

    // 807: the token ran out. AuthExpired, and no more attempts...
    c.send(encode::disconnect(807));
    assert_eq!(next_status(&mut rx).await, FeedStatus::AuthExpired);
    let before = attempts.load(std::sync::atomic::Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), before, "not retried with the same token");
    feed.set_wanted(&ids(&["NSE_EQ:2885", "IDX_I:13"]));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), before, "nor when the wanted set changes");

    // ...until a new token is set.
    feed.token_changed();
    assert_eq!(next_status(&mut rx).await, FeedStatus::Connecting);
    let mut c = next_conn(&mut conns).await;
    assert_eq!(c.requests_for(2).await.1.len(), 2);
    assert_eq!(next_status(&mut rx).await, FeedStatus::Live { subscribed: 2 });
}

#[tokio::test]
async fn a_refused_handshake_is_auth_expired() {
    let (url, _conns, attempts) = mock(Some(401)).await;
    let (tx, mut rx) = mpsc::channel(1024);
    let feed = Feed::new(fast(&url), tokens("refused"), directory(), tx);
    feed.set_wanted(&ids(&["NSE_EQ:2885"]));
    assert_eq!(next_status(&mut rx).await, FeedStatus::Connecting);
    assert_eq!(next_status(&mut rx).await, FeedStatus::AuthExpired);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[tokio::test]
async fn no_token_is_auth_expired_at_once() {
    let (url, _conns, attempts) = mock(None).await;
    let dir = std::env::temp_dir().join(format!("tradoor-dhan-feed-notoken-{}", std::process::id()));
    let tokens = Arc::new(DhanConfig::new("1100000000", "", &dir).unwrap().tokens());
    let (tx, mut rx) = mpsc::channel(1024);
    let feed = Feed::new(fast(&url), tokens, directory(), tx);
    feed.set_wanted(&ids(&["NSE_EQ:2885"]));
    assert_eq!(next_status(&mut rx).await, FeedStatus::AuthExpired);
    assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 0);
}

#[tokio::test]
async fn an_unreachable_feed_backs_off() {
    // A port nothing listens on.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    drop(listener);
    let (tx, mut rx) = mpsc::channel(1024);
    let feed = Feed::new(fast(&url), tokens("unreachable"), directory(), tx);
    feed.set_wanted(&ids(&["NSE_EQ:2885"]));
    let mut waits = Vec::new();
    while waits.len() < 5 {
        if let FeedStatus::Down { reason, retry_in_ms } = next_status(&mut rx).await {
            assert!(!reason.contains(TOKEN), "the URL, with its token, stays out of the reason: {reason}");
            waits.push(retry_in_ms);
        }
    }
    assert_eq!(waits, vec![20, 40, 80, 160, 200]);
}

#[tokio::test]
async fn the_adapter_streams_its_instruments() {
    use tradoor_brokers::MarketData;
    use tradoor_brokers::dhan::Dhan;

    let (url, mut conns, _) = mock(None).await;
    let dir = std::env::temp_dir().join(format!("tradoor-dhan-feed-adapter-{}-{}", std::process::id(), tradoor_brokers::now_ms()));
    // The instrument list as last saved, so nothing is downloaded.
    let list = tradoor_brokers::dhan::instruments::parse(include_str!("fixtures/dhan/scrip-master-compact.csv")).unwrap();
    tradoor_brokers::dhan::instruments::Store::new(dir.join("brokers/dhan")).save("20000101", b"", &list).unwrap();
    let config = DhanConfig::new("1100000000", TOKEN, &dir).unwrap().with_urls(DhanUrls { rest: "http://127.0.0.1:9/v2".into(), feed: url.clone(), instruments: "http://127.0.0.1:9/x".into() });
    let dhan = Dhan::with_feed(config, fast(&url)).unwrap();
    let mut rx = dhan.events().unwrap();
    assert!(dhan.events().is_none());
    let rel = dhan.resolve("index:RELIANCE_NS").unwrap();
    let nifty = dhan.resolve("index:NIFTY_50_NSEI").unwrap();
    dhan.set_wanted(&[rel.id.clone(), nifty.id.clone()]);
    let mut c = next_conn(&mut conns).await;
    assert_eq!(c.requests_for(2).await.1, vec!["NSE_EQ:2885", "IDX_I:13"]);
    let full = tradoor_brokers::dhan::packets::Full { quote: Quote { ltp: 1283.7, ltq: 1, ltt: 1, volume: 10, open: 1.0, high: 2.0, low: 0.5, ..Default::default() }, ..Default::default() };
    c.send(encode::full(1, 2885, &full));
    let t = next_tick(&mut rx).await;
    assert_eq!((&*t.market, t.ltp, t.cum_volume), ("index:RELIANCE_NS", 1283.7, 10));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_renewed_token_leaves_a_live_connection_alone_and_is_used_when_the_old_one_is_refused() {
    use base64::Engine;
    let (url, mut conns, attempts) = mock(None).await;
    let (tx, mut rx) = mpsc::channel(1024);
    let store = tokens("renewed");
    let feed = Feed::new(fast(&url), store.clone(), directory(), tx);
    feed.set_wanted(&ids(&["NSE_EQ:2885"]));
    let mut c = next_conn(&mut conns).await;
    c.requests_for(1).await;
    assert_eq!(next_status(&mut rx).await, FeedStatus::Connecting);
    assert_eq!(next_status(&mut rx).await, FeedStatus::Live { subscribed: 1 });

    // Renewed: saved, but the live connection carries on.
    let e = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let renewed = format!("{}.{}.c2ln", e.encode(r#"{"alg":"HS512"}"#), e.encode(format!(r#"{{"exp":{}}}"#, tradoor_brokers::now_ms() / 1000 + 24 * 3600)));
    store.save(Secret::new(renewed.clone()), tradoor_brokers::now_ms()).unwrap();
    feed.token_renewed();
    assert!(timeout(Duration::from_millis(300), rx.recv()).await.is_err(), "no status change: still live");
    assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 1, "not reconnected");

    // Dhan ends it for the old token: connected again with the new one, no AuthExpired.
    c.send(encode::disconnect(807));
    assert_eq!(next_status(&mut rx).await, FeedStatus::Connecting);
    let mut c = next_conn(&mut conns).await;
    assert!(c.query.contains(&format!("token={renewed}")), "the renewed token");
    c.requests_for(1).await;
    assert_eq!(next_status(&mut rx).await, FeedStatus::Live { subscribed: 1 });

    // Refused again with no newer token: that one is final.
    c.send(encode::disconnect(807));
    assert_eq!(next_status(&mut rx).await, FeedStatus::AuthExpired);
}
