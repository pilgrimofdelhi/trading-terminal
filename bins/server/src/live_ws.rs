//! `GET /api/live/ws`: live klines and trades of NSE markets for a signed-in
//! browser, from the LiveHub. The wire format is docs/phase-a/live-wire.md.
//!
//! - In: `{"op":"auth","session":"…"}` (a browser cannot set headers on a
//!   WebSocket, so its session token comes as the first message; a client
//!   that can send `x-tradoor-session` is signed in from the start),
//!   `{"op":"sub"|"unsub","topics":["k:RELIANCE_NS:5m","t:RELIANCE_NS"]}`,
//!   `{"op":"ping"}`.
//! - Out: `{"k":{…}}`, `{"t":{…}}`, `{"s":{…}}` (state), `{"e":"…","topic":"…"}`
//!   (a refused topic), `{"op":"pong"}`.
//! - Each topic is sent at most twice a second: what changed in between is
//!   coalesced into its latest state. A kline whose bar has closed since the
//!   last frame is sent once more, final (`"x":true`), before the next one.
//! - A socket that says nothing for a minute is closed (the browser pings
//!   every 15 s).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tradoor_core::time::{DAY, MINUTE};
use tradoor_core::ChartTimeframe;

use crate::api::{ApiError, AppState};
use crate::live::LiveHub;

/// How often each topic may be sent.
pub const PUSH_EVERY: Duration = Duration::from_millis(500);
/// A socket silent this long is closed.
pub const SILENT: Duration = Duration::from_secs(60);
/// Topics one socket may hold: a page's charts and a long watchlist.
pub const MAX_TOPICS: usize = 600;
/// Sockets one address may hold: one per tab, a few tabs.
pub const PER_ADDRESS: usize = 8;
/// The largest message taken from a browser.
const MAX_MESSAGE: usize = 64 * 1024;

/// Whether a session token is a signed-in account's.
pub type Auth = Arc<dyn Fn(&str) -> bool + Send + Sync>;

pub async fn ws(State(state): State<AppState>, headers: HeaderMap, upgrade: WebSocketUpgrade) -> Response {
    let Some(hub) = state.live.clone() else {
        return ApiError(StatusCode::SERVICE_UNAVAILABLE, "this server streams no live prices".into()).into_response();
    };
    let held = match crate::limits::client(&headers) {
        Some(ip) => match state.limits.hold("live-ws", &ip, PER_ADDRESS) {
            Some(held) => Some(held),
            None => return crate::limits::too_many("live streams open"),
        },
        None => None,
    };
    let signed_in = crate::brokers::account_of(&state, &headers).is_some();
    let sessions = state.sessions.clone();
    let auth: Auth = Arc::new(move |token: &str| sessions.owner_of(token).is_some_and(|o| sessions.is_account(&o)));
    upgrade.max_message_size(MAX_MESSAGE).max_frame_size(MAX_MESSAGE).on_upgrade(move |socket| async move {
        let _held = held;
        serve(socket, hub, signed_in, auth).await;
    })
}

/// What a topic is of.
#[derive(Clone, Debug, PartialEq)]
pub enum Topic {
    /// `k:{SYM}:{iv}`: the bar at `tf` (folded from 1m on NSE's anchor; 1d is the day's).
    Kline { market: String, symbol: String, interval: String, tf: ChartTimeframe },
    /// `t:{SYM}`: the last trade.
    Trade { market: String, symbol: String },
}

impl Topic {
    pub fn parse(s: &str) -> Result<Self, &'static str> {
        let symbol_ok = |sym: &str| !sym.is_empty() && sym.len() <= 64 && sym.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') && crate::intraday::serves(sym);
        if let Some(rest) = s.strip_prefix("k:") {
            let (sym, iv) = rest.rsplit_once(':').ok_or("a kline topic is k:SYMBOL:interval")?;
            if !symbol_ok(sym) {
                return Err("only NSE's stocks and indices stream");
            }
            let tf = ChartTimeframe::parse(iv).ok_or("no such interval")?;
            let ms = tf.approx_ms();
            if !(MINUTE..=DAY).contains(&ms) || ms % MINUTE != 0 {
                return Err("klines stream from 1m to 1d");
            }
            return Ok(Self::Kline { market: format!("index:{sym}"), symbol: sym.to_string(), interval: iv.to_string(), tf });
        }
        if let Some(sym) = s.strip_prefix("t:") {
            if !symbol_ok(sym) {
                return Err("only NSE's stocks and indices stream");
            }
            return Ok(Self::Trade { market: format!("index:{sym}"), symbol: sym.to_string() });
        }
        Err("a topic is k:SYMBOL:interval or t:SYMBOL")
    }

    pub fn market(&self) -> &str {
        match self {
            Self::Kline { market, .. } | Self::Trade { market, .. } => market,
        }
    }
}

/// A topic held by one socket, and what it was last sent.
struct Held {
    topic: Topic,
    sent_id: Option<i64>,
    /// A kline's bar last sent.
    sent_open: Option<i64>,
    /// A trade topic's cumulative volume last sent.
    sent_cum: Option<u64>,
}

/// The frames due for one topic now, and what they leave sent.
fn frames(hub: &LiveHub, h: &mut Held) -> Vec<Value> {
    let Some(id) = hub.version(h.topic.market()) else { return Vec::new() };
    if h.sent_id == Some(id) {
        return Vec::new();
    }
    h.sent_id = Some(id);
    match &h.topic {
        Topic::Kline { market, symbol, interval, tf } => {
            let Some((bars, id)) = hub.bars(market, *tf) else { return Vec::new() };
            let Some(last) = bars.last() else { return Vec::new() };
            let k = |c: &tradoor_core::Candle, closed: bool| json!({ "k": { "s": symbol, "i": interval, "t": c.open_time, "o": c.open, "h": c.high, "l": c.low, "c": c.close, "v": c.volume, "n": id, "x": closed } });
            let mut out = Vec::new();
            // The bar last sent has closed since: once more, final.
            if let Some(prev) = h.sent_open.filter(|p| *p < last.open_time)
                && let Some(done) = bars.iter().rev().find(|c| c.open_time == prev)
            {
                out.push(k(done, true));
            }
            out.push(k(last, false));
            h.sent_open = Some(last.open_time);
            out
        }
        Topic::Trade { market, symbol } => {
            let Some(snap) = hub.snapshot(market) else { return Vec::new() };
            let Some((price, time)) = snap.last else { return Vec::new() };
            let qty = h.sent_cum.map_or(0, |c| snap.cum_volume.saturating_sub(c));
            h.sent_cum = Some(snap.cum_volume);
            vec![json!({ "t": { "s": symbol, "T": time, "p": price, "q": qty, "n": snap.id } })]
        }
    }
}

/// The state frame: the feed's, and whether this socket is signed in.
fn state_frame(hub: &LiveHub, authed: bool) -> Value {
    let feed = hub.feed();
    let state = if feed.idle {
        "idle".to_string()
    } else {
        feed.status.as_ref().and_then(|s| serde_json::to_value(s).ok()).and_then(|v| v.get("state").and_then(|s| s.as_str()).map(str::to_string)).unwrap_or_else(|| "connecting".into())
    };
    json!({ "s": { "feed": state, "live": feed.live(), "auth": authed } })
}

/// One browser's socket, until it closes or falls silent.
pub async fn serve(socket: WebSocket, hub: Arc<LiveHub>, mut authed: bool, auth: Auth) {
    let (mut tx, mut rx) = socket.split();
    let mut held: HashMap<String, Held> = HashMap::new();
    let mut push = tokio::time::interval(PUSH_EVERY);
    push.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut heard = Instant::now();
    let mut state = state_frame(&hub, authed);
    let send = |v: &Value| Message::text(v.to_string());
    if tx.send(send(&state)).await.is_err() {
        return;
    }
    'socket: loop {
        tokio::select! {
            msg = rx.next() => {
                heard = Instant::now();
                let text = match msg {
                    Some(Ok(Message::Text(t))) => t,
                    Some(Ok(Message::Ping(_) | Message::Pong(_) | Message::Binary(_))) => continue,
                    _ => break,
                };
                let Ok(msg) = serde_json::from_str::<Value>(text.as_str()) else { continue };
                let mut out: Vec<Value> = Vec::new();
                match msg.get("op").and_then(|o| o.as_str()) {
                    Some("ping") => out.push(json!({ "op": "pong" })),
                    Some("auth") => {
                        let token = msg.get("session").and_then(|s| s.as_str()).unwrap_or_default();
                        authed = authed || (!token.is_empty() && auth(token));
                        if !authed {
                            out.push(json!({ "e": "sign in to see NSE's live prices", "code": "auth" }));
                        }
                        state = state_frame(&hub, authed);
                        out.push(state.clone());
                    }
                    Some(op @ ("sub" | "unsub")) => {
                        let topics: Vec<&str> = msg.get("topics").and_then(|t| t.as_array()).map(|a| a.iter().filter_map(|t| t.as_str()).collect()).unwrap_or_default();
                        for t in topics {
                            if op == "unsub" {
                                if let Some(h) = held.remove(t) {
                                    hub.demand_remove(h.topic.market());
                                }
                                continue;
                            }
                            if held.contains_key(t) {
                                continue;
                            }
                            let refused = if !authed {
                                Some("sign in to see NSE's live prices")
                            } else if held.len() >= MAX_TOPICS {
                                Some("too many topics on one socket")
                            } else {
                                match Topic::parse(t) {
                                    Ok(topic) if hub.knows(topic.market()) => {
                                        hub.demand_add(topic.market());
                                        // A 1m chart: its minutes' history fetched ahead of the nightly run.
                                        if let (Topic::Kline { tf: ChartTimeframe::M1, market, .. }, Some(b)) = (&topic, crate::intraday_backfill::handle()) {
                                            b.request_1m(market);
                                        }
                                        held.insert(t.to_string(), Held { topic, sent_id: None, sent_open: None, sent_cum: None });
                                        None
                                    }
                                    Ok(_) => Some("the broker does not stream this market"),
                                    Err(why) => Some(why),
                                }
                            };
                            if let Some(why) = refused {
                                out.push(json!({ "e": why, "topic": t }));
                            }
                        }
                    }
                    _ => {}
                }
                for v in &out {
                    if tx.send(send(v)).await.is_err() {
                        break 'socket;
                    }
                }
            }
            _ = push.tick() => {
                if heard.elapsed() > SILENT {
                    break;
                }
                let now_state = state_frame(&hub, authed);
                if now_state != state {
                    state = now_state;
                    if tx.send(send(&state)).await.is_err() {
                        break;
                    }
                }
                let due: Vec<Value> = held.values_mut().flat_map(|h| frames(&hub, h)).collect();
                for v in &due {
                    if tx.send(send(v)).await.is_err() {
                        break 'socket;
                    }
                }
            }
        }
    }
    for h in held.values() {
        hub.demand_remove(h.topic.market());
    }
    let _ = tx.close().await;
}

#[cfg(test)]
mod tests {
    use axum::routing::get;
    use axum::Router;
    use tokio_tungstenite::tungstenite::Message as Msg;
    use tradoor_brokers::{FeedEvent, Segment};

    use super::*;
    use crate::live::tests::{at, instrument, rig, tick, Lists, Rig};

    #[test]
    fn topics_parse() {
        assert_eq!(
            Topic::parse("k:RELIANCE_NS:5m"),
            Ok(Topic::Kline { market: "index:RELIANCE_NS".into(), symbol: "RELIANCE_NS".into(), interval: "5m".into(), tf: ChartTimeframe::M5 })
        );
        assert!(matches!(Topic::parse("k:NIFTY_50_NSEI:1h"), Ok(Topic::Kline { tf: ChartTimeframe::H1, .. })));
        assert!(matches!(Topic::parse("k:M_M_NS:1d"), Ok(Topic::Kline { tf: ChartTimeframe::D1, .. })));
        assert_eq!(Topic::parse("t:M_M_NS"), Ok(Topic::Trade { market: "index:M_M_NS".into(), symbol: "M_M_NS".into() }));
        for bad in ["k:RELIANCE_NS:1w", "k:RELIANCE_NS:5s", "k:RELIANCE_BO:5m", "k:BTCUSDT:1m", "t:", "x:RELIANCE_NS", "k:reliance_ns:1m", "k:RELIANCE_NS"] {
            assert!(Topic::parse(bad).is_err(), "{bad}");
        }
    }

    async fn serve_on_a_port(r: &Rig, authed: bool) -> String {
        let hub = r.hub.clone();
        let auth: Auth = Arc::new(|t: &str| t == "good-session");
        let app = Router::new().route(
            "/ws",
            get(move |up: WebSocketUpgrade| {
                let (hub, auth) = (hub.clone(), auth.clone());
                async move { up.on_upgrade(move |s| serve(s, hub, authed, auth)) }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("ws://{addr}/ws")
    }

    type Client = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

    async fn send(ws: &mut Client, v: Value) {
        ws.send(Msg::text(v.to_string())).await.unwrap();
    }

    /// The frames that arrive within `ms`.
    async fn read_for(ws: &mut Client, ms: u64) -> Vec<Value> {
        let mut out = Vec::new();
        let until = tokio::time::Instant::now() + Duration::from_millis(ms);
        while let Ok(Some(Ok(m))) = tokio::time::timeout_at(until, ws.next()).await {
            if let Msg::Text(t) = m {
                out.push(serde_json::from_str(t.as_str()).unwrap());
            }
        }
        out
    }

    #[tokio::test]
    async fn a_subscriber_gets_coalesced_klines_and_trades() {
        let r = rig(vec![instrument("index:RELIANCE_NS", "NSE_EQ:2885", Segment::NseEq)], Lists::default(), 10, at(10, 1, 0));
        let url = serve_on_a_port(&r, true).await;
        let (mut ws, _) = tokio_tungstenite::connect_async(url.as_str()).await.unwrap();
        let first = read_for(&mut ws, 100).await;
        assert_eq!(first[0]["s"]["auth"], true, "{first:?}");
        send(&mut ws, json!({ "op": "sub", "topics": ["k:RELIANCE_NS:5m", "t:RELIANCE_NS", "k:RELIANCE_BO:5m", "k:TCS_NS:1m"] })).await;
        // Refused: a BSE stock, and one the broker does not know.
        let refused = read_for(&mut ws, 100).await;
        let bad: Vec<&str> = refused.iter().filter_map(|v| v["topic"].as_str()).collect();
        assert_eq!(bad, ["k:RELIANCE_BO:5m", "k:TCS_NS:1m"], "{refused:?}");
        // A burst of 30 ticks in one 5m bar.
        for i in 0..30_u64 {
            r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", at(10, 0, i as i64), 100.0 + i as f64, 1_000 + 10 * i)));
        }
        let got = read_for(&mut ws, 1_300).await;
        let klines: Vec<&Value> = got.iter().filter(|v| v.get("k").is_some()).collect();
        let trades: Vec<&Value> = got.iter().filter(|v| v.get("t").is_some()).collect();
        assert!(!klines.is_empty() && klines.len() <= 3, "coalesced to at most two a second: {got:?}");
        let k = &klines.last().unwrap()["k"];
        assert_eq!((k["s"].as_str(), k["i"].as_str(), k["t"].as_i64(), k["o"].as_f64(), k["h"].as_f64(), k["c"].as_f64(), k["v"].as_f64(), k["x"].as_bool()), (Some("RELIANCE_NS"), Some("5m"), Some(at(10, 0, 0)), Some(100.0), Some(129.0), Some(129.0), Some(1_290.0), Some(false)));
        assert!(trades.len() <= 3, "{got:?}");
        let t = &trades.last().unwrap()["t"];
        assert_eq!((t["p"].as_f64(), t["T"].as_i64()), (Some(129.0), Some(at(10, 0, 29))));
        assert_eq!(t["n"], k["n"], "one id for both");
        // The next bar: the last one sent once more, final, then the new one.
        r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", at(10, 5, 1), 90.0, 2_000)));
        let got = read_for(&mut ws, 700).await;
        let ks: Vec<(i64, bool, f64)> = got.iter().filter_map(|v| v.get("k")).map(|k| (k["t"].as_i64().unwrap(), k["x"].as_bool().unwrap(), k["c"].as_f64().unwrap())).collect();
        assert_eq!(ks, [(at(10, 0, 0), true, 129.0), (at(10, 5, 0), false, 90.0)]);
        let t = got.iter().find_map(|v| v.get("t")).unwrap();
        assert_eq!((t["p"].as_f64(), t["q"].as_u64()), (Some(90.0), Some(710)), "a trade's quantity is the volume since the last frame");
        // Nothing new, nothing sent; a ping is answered.
        send(&mut ws, json!({ "op": "ping" })).await;
        let quiet = read_for(&mut ws, 700).await;
        assert_eq!(quiet, [json!({ "op": "pong" })]);
        // Unsubscribed: no more frames for it.
        send(&mut ws, json!({ "op": "unsub", "topics": ["k:RELIANCE_NS:5m"] })).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", at(10, 5, 9), 91.0, 2_100)));
        let got = read_for(&mut ws, 700).await;
        assert!(got.iter().all(|v| v.get("k").is_none()) && got.iter().any(|v| v.get("t").is_some()), "{got:?}");
    }

    #[tokio::test]
    async fn a_socket_streams_only_once_signed_in() {
        let r = rig(vec![instrument("index:RELIANCE_NS", "NSE_EQ:2885", Segment::NseEq)], Lists::default(), 10, at(10, 1, 0));
        r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", at(10, 0, 0), 100.0, 1_000)));
        let url = serve_on_a_port(&r, false).await;
        let (mut ws, _) = tokio_tungstenite::connect_async(url.as_str()).await.unwrap();
        assert_eq!(read_for(&mut ws, 100).await[0]["s"]["auth"], false);
        send(&mut ws, json!({ "op": "sub", "topics": ["k:RELIANCE_NS:1m"] })).await;
        let got = read_for(&mut ws, 700).await;
        assert_eq!(got, [json!({ "e": "sign in to see NSE's live prices", "topic": "k:RELIANCE_NS:1m" })]);
        send(&mut ws, json!({ "op": "auth", "session": "stolen" })).await;
        assert_eq!(read_for(&mut ws, 100).await[0]["code"], "auth");
        send(&mut ws, json!({ "op": "auth", "session": "good-session" })).await;
        assert_eq!(read_for(&mut ws, 100).await[0]["s"]["auth"], true);
        send(&mut ws, json!({ "op": "sub", "topics": ["k:RELIANCE_NS:1m", "k:RELIANCE_NS:1d"] })).await;
        let got = read_for(&mut ws, 700).await;
        let mut ks: Vec<(String, i64)> = got.iter().filter_map(|v| v.get("k")).map(|k| (k["i"].as_str().unwrap().to_string(), k["t"].as_i64().unwrap())).collect();
        ks.sort();
        // What the hub holds is sent at once: the forming minute and the day (UTC midnight of the IST date).
        assert_eq!(ks, [("1d".to_string(), crate::live::tests::MON.utc_midnight_ms()), ("1m".to_string(), at(10, 0, 0))]);
        // The browser looking is demand for the planner.
        r.hub.demand_remove("index:RELIANCE_NS");
    }
}
