//! The paper trading service end to end: a real LiveHub fed scripted ticks
//! (its 1m and 5m bars made as in production), the PaperBroker, the engine,
//! and a scripted [`MarketInfo`] for the daily bars, RVol, NIFTY, events and
//! the MTF list.

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tokio::sync::broadcast;
use tradoor_brokers::{FeedEvent, IstDate, NseClock, OrderStatus, Segment, Tick};
use tradoor_core::Candle;
use tradoor_engine::{ExitReason, ItemMode, ItemProduct, Mode, PositionStatus, Product, Settings};

use super::service::{ManualOrder, PlanItem, Trade};
use super::MarketInfo;
use crate::live::tests::{instrument, rig, Lists, Rig, MON};
use crate::live::LiveEvent;

const A: &str = "index:AAA_NS";
const B: &str = "index:BBB_NS";
const NIFTY: &str = "index:NIFTY_50_NSEI";

#[derive(Default)]
struct FakeInfo {
    daily: Mutex<HashMap<String, Vec<Candle>>>,
    recent: Mutex<HashMap<String, Vec<Candle>>>,
    nifty: Mutex<Vec<f64>>,
    events: Mutex<HashMap<String, Vec<String>>>,
    mtf: Mutex<HashMap<String, Option<f64>>>,
    rvol: Mutex<HashMap<String, f64>>,
}

impl MarketInfo for FakeInfo {
    fn daily(&self, market: &str, today: IstDate) -> Vec<Candle> {
        self.daily.lock().unwrap().get(market).cloned().unwrap_or_default().into_iter().filter(|c| c.open_time < today.utc_midnight_ms()).collect()
    }
    fn recent_5m(&self, market: &str, _today: IstDate) -> Vec<Candle> {
        self.recent.lock().unwrap().get(market).cloned().unwrap_or_default()
    }
    fn nifty_closes(&self, _today: IstDate) -> Vec<f64> {
        self.nifty.lock().unwrap().clone()
    }
    fn events(&self, market: &str, _today: IstDate) -> Vec<String> {
        self.events.lock().unwrap().get(market).cloned().unwrap_or_default()
    }
    fn mtf(&self, market: &str) -> Option<Option<f64>> {
        self.mtf.lock().unwrap().get(market).copied()
    }
    fn rvol(&self, markets: &[String]) -> HashMap<String, f64> {
        let r = self.rvol.lock().unwrap();
        markets.iter().filter_map(|m| Some((m.clone(), *r.get(m)?))).collect()
    }
}

/// Twenty daily bars before MON: highs at `pdh`, lows 4% under, closes 2% under.
fn dailies(pdh: f64) -> Vec<Candle> {
    (1..=20).rev().map(|i| Candle { open_time: MON.add_days(-i).utc_midnight_ms(), open: pdh * 0.98, high: pdh, low: pdh * 0.96, close: pdh * 0.98, volume: 1e6, ..Candle::default() }).collect()
}

/// Forty flat 5-min bars of the session before: the trail's EMA at `close`, ATR 1.
fn flat_5m(close: f64) -> Vec<Candle> {
    let fri = MON.add_days(-3);
    (0..40).map(|i| Candle { open_time: fri.at_minute(12 * 60 + 5 * i), open: close, high: close + 0.5, low: close - 0.5, close, volume: 1000.0, ..Candle::default() }).collect()
}

fn ms(day: IstDate, h: u32, m: u32, s: i64) -> i64 {
    day.at_minute(h * 60 + m) + s * 1000
}

struct T {
    r: Rig,
    trade: Arc<Trade>,
    info: Arc<FakeInfo>,
    rx: broadcast::Receiver<LiveEvent>,
    cum: HashMap<String, (IstDate, u64)>,
    day: IstDate,
}

fn settings(mode: Mode) -> Settings {
    Settings { mode, ..Settings::default() }
}

impl T {
    async fn new(s: Settings) -> Self {
        let instruments = vec![instrument(A, "NSE_EQ:1", Segment::NseEq), instrument(B, "NSE_EQ:2", Segment::NseEq), instrument(NIFTY, "IDX_I:13", Segment::Index)];
        let r = rig(instruments, Lists::default(), 10, ms(MON, 9, 10, 0));
        let info = Arc::new(FakeInfo::default());
        info.daily.lock().unwrap().insert(A.into(), dailies(100.0));
        info.daily.lock().unwrap().insert(B.into(), dailies(200.0));
        info.recent.lock().unwrap().insert(A.into(), flat_5m(100.0));
        info.recent.lock().unwrap().insert(B.into(), flat_5m(200.0));
        *info.nifty.lock().unwrap() = vec![20_000.0; 60];
        info.mtf.lock().unwrap().insert(A.into(), Some(4.0));
        info.rvol.lock().unwrap().insert(A.into(), 2.5);
        info.rvol.lock().unwrap().insert(B.into(), 3.0);
        let rx = r.hub.subscribe();
        let trade = Self::open_trade(&r, info.clone());
        let mut t = T { r, trade, info, rx, cum: HashMap::new(), day: MON };
        t.timer(9, 10, 0).await;
        t.trade.put_settings(s).unwrap();
        t
    }

    fn open_trade(r: &Rig, info: Arc<FakeInfo>) -> Arc<Trade> {
        let c = r.clock.clone();
        Trade::open(&r.dir, Some(r.hub.clone()), info, NseClock::new(), Arc::new(move || c.load(Ordering::SeqCst)))
    }

    async fn plan(&self, items: &[(&str, ItemMode, ItemProduct)]) {
        let items = items.iter().map(|(m, mode, product)| PlanItem { market: m.to_string(), mode: *mode, product: *product }).collect();
        self.trade.put_plan(self.day, items).await.unwrap();
    }

    async fn drain(&mut self) {
        while let Ok(ev) = self.rx.try_recv() {
            self.trade.on_event(ev).await;
        }
    }

    async fn tick(&mut self, market: &str, h: u32, m: u32, s: i64, price: f64) {
        let t = ms(self.day, h, m, s);
        self.r.clock.store(t + 200, Ordering::SeqCst);
        let e = self.cum.entry(market.to_string()).or_insert((self.day, 0));
        if e.0 != self.day {
            *e = (self.day, 0);
        }
        e.1 += 100;
        let tick = Tick { market: Arc::from(market), ltp: price, ltq: 5, ltt_ms: t, cum_volume: e.1, day_ohl: None, prev_close: Some(if market == NIFTY { 20_000.0 } else { 99.0 }), atp: None, seq: 0 };
        self.r.hub.on_event(FeedEvent::Tick(tick));
        self.drain().await;
    }

    async fn timer(&mut self, h: u32, m: u32, s: i64) {
        self.r.clock.store(ms(self.day, h, m, s), Ordering::SeqCst);
        self.trade.on_timer().await;
    }

    fn positions(&self) -> Vec<Value> {
        self.trade.positions_view().as_array().unwrap().clone()
    }

    fn position(&self, market: &str) -> Value {
        self.positions().into_iter().find(|p| p["market"] == market).unwrap_or(Value::Null)
    }

    async fn item(&self, market: &str) -> Value {
        let v = self.trade.plan_view(self.day).await;
        v["items"].as_array().unwrap().iter().find(|i| i["market"] == market).cloned().unwrap()
    }

    /// Ticks once a minute from `from` to `to` (IST minutes of the day), prices by `price(minute)`.
    async fn walk(&mut self, market: &str, from: u32, to: u32, price: impl Fn(u32) -> f64) {
        for min in from..=to {
            self.tick(market, min / 60, min % 60, 10, price(min)).await;
        }
    }

    /// A morning that crosses PDH 100: the 10:00 bar closes at 101.5, last 101.6 at 10:05:05.
    async fn breakout_a(&mut self) {
        self.tick(A, 9, 16, 0, 99.0).await;
        self.tick(A, 10, 0, 10, 101.0).await;
        self.tick(A, 10, 4, 30, 101.5).await;
        self.tick(A, 10, 5, 5, 101.6).await;
    }

    fn journal(&self, day: IstDate) -> Vec<Value> {
        let path = self.trade.store_dir().join("journal").join(format!("{}.jsonl", super::store::ymd(day)));
        std::fs::read_to_string(path).unwrap_or_default().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    fn paper_orders_open(&self) -> usize {
        self.trade.with(|i| i.st.orders.keys().filter(|id| i.broker.order(&tradoor_brokers::OrderId((*id).clone())).is_ok_and(|s| s.status == OrderStatus::Open)).count())
    }
}

fn keys(v: &Value) -> Vec<String> {
    let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
    k.sort();
    k
}

fn sorted(v: &[&str]) -> Vec<String> {
    let mut k: Vec<String> = v.iter().map(|s| s.to_string()).collect();
    k.sort();
    k
}

#[tokio::test]
async fn a_full_day_confirm_ticket_partial_breakeven_trail_and_exit() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto), (B, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.tick(B, 9, 16, 0, 195.0).await;
    t.tick(A, 9, 16, 0, 99.0).await;
    assert_eq!(t.item(A).await["state"]["status"], "waiting");
    t.tick(A, 10, 0, 10, 101.0).await;
    let a = t.item(A).await;
    assert_eq!(a["state"]["status"], "armed", "above PDH, no 5-min close yet: {a}");
    assert_eq!((a["state"]["pdh"].clone(), a["state"]["dayLow"].clone(), a["state"]["atrDaily"].clone()), (json!(100.0), json!(99.0), json!(4.0)));
    assert_eq!(a["mtf"], json!({ "eligible": true, "leverage": 4.0 }));
    assert_eq!(t.item(B).await["mtf"], json!({ "eligible": false, "leverage": null }));
    t.tick(A, 10, 4, 30, 101.5).await;
    t.tick(A, 10, 5, 5, 101.6).await;
    // The 10:00 bar closed at 101.5 > PDH with RVol 2.5: a ticket.
    let tickets = t.trade.tickets_view();
    let tk = tickets[0].clone();
    assert_eq!(tickets.as_array().unwrap().len(), 1, "{tickets}");
    assert_eq!(keys(&tk), sorted(&["id", "market", "symbol", "side", "qty", "entryLimit", "stop", "slLimit", "riskRs", "riskPct", "notional", "rvol", "reason", "created", "expires"]));
    // Entry 101.6 × 1.001 → 101.75; stop at today's low 99; 5,000 / 2.75 → 1,818.
    assert_eq!((tk["entryLimit"].clone(), tk["stop"].clone(), tk["slLimit"].clone(), tk["qty"].clone(), tk["side"].clone(), tk["symbol"].clone()), (json!(101.75), json!(99.0), json!(98.5), json!(1818), json!("buy"), json!("AAA")));
    assert_eq!(tk["expires"].as_i64().unwrap() - tk["created"].as_i64().unwrap(), 120_000);
    assert_eq!(t.item(A).await["state"]["status"], "ticket");
    assert_eq!(t.item(B).await["state"]["status"], "waiting");
    // Confirmed: the limit is marketable, so the paper broker fills at the last price.
    let ok = t.trade.confirm(tk["id"].as_str().unwrap(), None).unwrap();
    assert_eq!(ok["status"], "filled");
    let p = t.position(A);
    assert_eq!((p["qty"].clone(), p["entry"].clone(), p["stop"].clone(), p["slLimit"].clone(), p["status"].clone(), p["product"].clone()), (json!(1818), json!(101.6), json!(99.0), json!(98.5), json!("open"), json!("intraday")));
    assert_eq!(t.item(A).await["state"]["status"], "in-trade");
    assert_eq!(t.item(A).await["state"]["entries"], 1);
    assert_eq!(t.paper_orders_open(), 1, "the broker-side SL-limit");
    let stop_order = t.trade.with(|i| i.st.orders.iter().find(|(_, r)| r.role == Some(tradoor_engine::OrderRole::Stop)).map(|(id, _)| i.broker.order(&tradoor_brokers::OrderId(id.clone())).unwrap()).unwrap());
    assert_eq!((stop_order.request.kind, stop_order.request.trigger, stop_order.request.price, stop_order.request.qty), (tradoor_brokers::OrderKind::Sl, Some(99.0), Some(98.5), 1818));
    assert!(stop_order.request.tag.ends_with(":stop:2"), "{}", stop_order.request.tag);
    // The ticket is gone.
    assert!(t.trade.tickets_view().as_array().unwrap().is_empty());
    // +4% (105.664): half booked, stop to breakeven.
    t.walk(A, 10 * 60 + 6, 10 * 60 + 19, |m| 101.6 + (m - 605) as f64 * 0.25).await;
    t.tick(A, 10, 20, 30, 105.7).await;
    let p = t.position(A);
    assert_eq!((p["qty"].clone(), p["partialDone"].clone(), p["stop"].clone()), (json!(909), json!(true), json!(101.6)), "{p}");
    assert!(p["pnl"].as_f64().unwrap() > 0.0);
    // The trail climbs with the 5-min bars.
    let mut trailed = None;
    for min in (10 * 60 + 21)..(13 * 60) {
        t.tick(A, min / 60, min % 60, 10, 105.7 + (min - 620) as f64 * 0.08).await;
        let p = t.position(A);
        if p["trailing"] == true && p["stop"].as_f64().unwrap() > 101.6 {
            trailed = Some((min, p["stop"].as_f64().unwrap()));
            break;
        }
    }
    let (min, first) = trailed.expect("the trail moved the stop");
    for k in 1..=20 {
        let m = min + k;
        t.tick(A, m / 60, m % 60, 10, 105.7 + (m - 620) as f64 * 0.08).await;
    }
    let stop = t.position(A)["stop"].as_f64().unwrap();
    assert!(stop > first, "up only, and up again: {first} → {stop}");
    // The broker's stop follows.
    let (trigger, qty) = t.trade.with(|i| {
        let id = i.st.orders.iter().filter(|(_, r)| r.role == Some(tradoor_engine::OrderRole::Stop)).map(|(id, _)| id.clone()).find(|id| i.broker.order(&tradoor_brokers::OrderId(id.clone())).is_ok_and(|s| s.status == OrderStatus::Open)).unwrap();
        let s = i.broker.order(&tradoor_brokers::OrderId(id)).unwrap();
        (s.request.trigger.unwrap(), s.request.qty)
    });
    assert_eq!((trigger, qty), (stop, 909));
    // A drop through the trail: the SL-limit fills.
    let m = min + 21;
    t.tick(A, m / 60, m % 60, 20, stop - 0.05).await;
    let p = t.position(A);
    assert_eq!((p["status"].clone(), p["exitReason"].clone(), p["qty"].clone()), (json!("closed"), json!("trail"), json!(1818)), "{p}");
    assert!(p["pnl"].as_f64().unwrap() > 0.0 && p["rMultiple"].as_f64().unwrap() > 0.5);
    assert_eq!(t.paper_orders_open(), 0);
    assert_eq!(t.trade.with(|i| i.broker.positions_detail().iter().map(|b| b.qty).sum::<i64>()), 0, "flat at the paper broker");
    let risk = t.trade.risk_view();
    assert_eq!(keys(&risk), sorted(&["capital", "openRisk", "openRiskPct", "dailyRealised", "dailyWorst", "dailyLossPct", "locked", "lockReason", "mtfValue", "mtfCapitalX", "gapLoss", "paper"]));
    assert_eq!(keys(&risk["paper"]), sorted(&["capital", "cash", "equity", "available", "flat"]));
    assert_eq!(risk["paper"]["flat"], true);
    assert!(risk["dailyRealised"].as_f64().unwrap() > 0.0);
    assert_eq!(risk["openRisk"], 0.0);
    // Journal: the engine's lines and the fills.
    t.trade.flush().await;
    let lines = t.journal(MON);
    let types: Vec<&str> = lines.iter().filter_map(|l| l["type"].as_str()).collect();
    for want in ["signal", "ticket", "fill", "stopMove", "partial", "closed"] {
        assert!(types.contains(&want), "{want} not in {types:?}");
    }
    assert_eq!(lines.iter().filter(|l| l["type"] == "fill").count(), 3, "entry, partial, trail stop");
    assert!(lines.iter().any(|l| l["type"] == "stopMove" && l["why"] == "trail"));
    // Files: private and never served.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for f in ["state.json", "paper.json", "settings.json", "plan/20261214.json", "journal/20261214.jsonl"] {
            let mode = std::fs::metadata(t.trade.store_dir().join(f)).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "{f}");
        }
    }
    for p in ["/trade/state.json", "/trade/paper.json", "/trade/journal/20261214.jsonl", "/trade/settings.json", "/trade/plan/20261214.json"] {
        assert!(!crate::api::public_data_path(p), "{p}");
    }
    // The hub streams the plan's markets (with the account's positions, apart from them).
    t.r.hub.plan_once().await;
    let wanted: Vec<String> = t.r.fake.wanted().into_iter().map(|i| i.0).collect();
    assert!(wanted.contains(&"NSE_EQ:1".to_string()) && wanted.contains(&"NSE_EQ:2".to_string()), "{wanted:?}");
    t.r.hub.set_positions(vec![]);
    t.r.hub.plan_once().await;
    assert_eq!(t.r.fake.wanted().len(), wanted.len(), "the account's list does not replace the plan's");
}

#[tokio::test]
async fn auto_mode_stops_out_re_enters_once_then_is_done() {
    let mut t = T::new(settings(Mode::Auto)).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    let p = t.position(A);
    assert_eq!((p["status"].clone(), p["entry"].clone(), p["qty"].clone()), (json!("open"), json!(101.6), json!(1818)), "auto: no ticket, straight in");
    assert!(t.trade.tickets_view().as_array().unwrap().is_empty());
    // Through the stop (between trigger 99 and limit 98.5): the SL-limit fills.
    t.tick(A, 10, 6, 10, 98.9).await;
    let p = t.position(A);
    assert_eq!((p["status"].clone(), p["exitReason"].clone()), (json!("closed"), json!("stop")));
    let realised = t.trade.risk_view()["dailyRealised"].as_f64().unwrap();
    assert!((realised - (98.9 - 101.6) * 1818.0).abs() < 0.01, "{realised}");
    // Back above PDH: one re-entry.
    t.walk(A, 10 * 60 + 7, 10 * 60 + 15, |_| 101.0).await;
    let open: Vec<Value> = t.positions().into_iter().filter(|p| p["status"] == "open").collect();
    assert_eq!(open.len(), 1, "re-entered on the 10:10 bar: {:?}", t.item(A).await);
    assert_eq!(t.item(A).await["state"]["entries"], 2);
    let reentry_stop = open[0]["stop"].as_f64().unwrap();
    assert!(reentry_stop <= 98.9, "today's low is lower now: {reentry_stop}");
    // Stopped again: that was the last entry.
    t.tick(A, 10, 16, 10, reentry_stop - 0.05).await;
    assert!(t.positions().iter().all(|p| p["status"] == "closed"));
    t.walk(A, 10 * 60 + 17, 10 * 60 + 26, |_| 101.0).await;
    let item = t.item(A).await;
    assert_eq!((item["state"]["status"].clone(), item["state"]["entries"].clone()), (json!("done"), json!(2)), "{item}");
    assert!(item["state"]["reason"].as_str().unwrap().contains("All 2 entries"));
    assert_eq!(t.positions().len(), 2);
}

#[tokio::test]
async fn open_risk_blocks_a_second_entry() {
    let s = Settings { mode: Mode::Auto, open_risk_pct: 0.5, ..Settings::default() };
    let mut t = T::new(s).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto), (B, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    assert_eq!(t.position(A)["status"], "open");
    t.tick(B, 10, 6, 0, 199.0).await;
    t.tick(B, 10, 9, 30, 202.0).await;
    t.tick(B, 10, 10, 5, 202.1).await;
    let b = t.item(B).await;
    assert_eq!(b["state"]["status"], "blocked", "{b}");
    assert!(b["state"]["reason"].as_str().unwrap().starts_with("Open risk would be"), "{b}");
    assert!(t.position(B).is_null());
    t.trade.flush().await;
    assert!(t.journal(MON).iter().any(|l| l["type"] == "blocked" && l["kind"] == "openRisk"));
    // A manual order is checked the same way: 409 with the reason.
    let err = t.trade.order(ManualOrder { market: B.into(), side: "buy".into(), qty: 100, kind: "limit".into(), price: Some(202.0), trigger: None, product: "intraday".into(), stop: Some(198.0) }).unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::CONFLICT);
    assert!(err.1.starts_with("Open risk would be"), "{}", err.1);
}

#[tokio::test]
async fn the_daily_loss_limit_locks_the_day() {
    let s = Settings { mode: Mode::Auto, daily_loss_pct: 0.5, ..Settings::default() };
    let mut t = T::new(s).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto), (B, ItemMode::Inherit, ItemProduct::Auto)]).await;
    // A full 0.5% risk fills the 0.5% daily figure exactly: allowed.
    t.breakout_a().await;
    assert_eq!(t.position(A)["status"], "open");
    // A gap through the stop's limit: the engine exits with an aggressive limit.
    t.tick(A, 10, 6, 10, 95.0).await;
    let p = t.position(A);
    assert_eq!((p["status"].clone(), p["exitReason"].clone()), (json!("closed"), json!("stopGap")), "{p}");
    let risk = t.trade.risk_view();
    assert_eq!(risk["locked"], true, "{risk}");
    assert!(risk["lockReason"].as_str().unwrap().starts_with("Daily loss limit hit"));
    assert_eq!(t.trade.status()["locked"], true);
    // B's breakout is blocked for the rest of the day.
    t.tick(B, 10, 7, 0, 199.0).await;
    t.tick(B, 10, 9, 30, 202.0).await;
    t.tick(B, 10, 10, 5, 202.1).await;
    let b = t.item(B).await;
    assert_eq!(b["state"]["status"], "blocked");
    assert!(b["state"]["reason"].as_str().unwrap().starts_with("Daily loss limit hit"), "{b}");
    let err = t.trade.order(ManualOrder { market: B.into(), side: "buy".into(), qty: 10, kind: "market".into(), price: None, trigger: None, product: "intraday".into(), stop: Some(198.0) }).unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::CONFLICT);
}

/// Two positions at 15:00: A passes every check (carry), B is under 1R (square off).
async fn two_positions_to_review(t: &mut T) {
    t.info.mtf.lock().unwrap().insert(B.into(), Some(4.0));
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto), (B, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.tick(NIFTY, 9, 16, 0, 20_100.0).await;
    t.breakout_a().await;
    t.tick(B, 10, 6, 0, 199.0).await;
    t.tick(B, 10, 9, 30, 202.0).await;
    t.tick(B, 10, 10, 5, 202.1).await;
    assert_eq!(t.position(A)["status"], "open");
    assert_eq!(t.position(B)["status"], "open");
    // The afternoon: A at 104.5 (+1.1R, at the day's high), B flat.
    t.tick(A, 14, 58, 0, 104.5).await;
    t.tick(B, 14, 58, 0, 202.2).await;
    t.tick(NIFTY, 14, 58, 0, 20_150.0).await;
}

#[tokio::test]
async fn the_review_carries_or_squares_off_and_the_owner_can_override() {
    let mut t = T::new(settings(Mode::Auto)).await;
    two_positions_to_review(&mut t).await;
    t.timer(15, 0, 0).await;
    let rows = t.trade.review_view();
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for r in rows {
        assert_eq!(keys(r), sorted(&["positionId", "market", "carry", "checks", "reasons", "decidedBy"]));
        assert_eq!(keys(&r["checks"]), sorted(&["mtf", "rMultiple", "closeInRange", "noEvents", "marketOk", "margin"]));
    }
    let row = |m: &str| rows.iter().find(|r| r["market"] == m).unwrap().clone();
    assert_eq!((row(A)["carry"].clone(), row(A)["decidedBy"].clone()), (json!(true), json!("rules")), "{}", row(A));
    assert_eq!(row(B)["carry"], false);
    assert_eq!(row(B)["checks"]["rMultiple"], false);
    // The owner turns both around before 15:15.
    let a_id = row(A)["positionId"].as_str().unwrap().to_string();
    let b_id = row(B)["positionId"].as_str().unwrap().to_string();
    t.trade.override_review(&a_id, false).unwrap();
    t.trade.override_review(&b_id, true).unwrap();
    let rows = t.trade.review_view();
    assert!(rows.as_array().unwrap().iter().all(|r| r["decidedBy"] == "owner"));
    // 15:15: A squared off, B carried to MTF.
    t.timer(15, 15, 0).await;
    let a = t.position(A);
    assert_eq!((a["status"].clone(), a["exitReason"].clone()), (json!("closed"), json!("squareOff")), "{a}");
    let b = t.position(B);
    assert_eq!((b["status"].clone(), b["product"].clone(), b["carried"].clone()), (json!("open"), json!("mtf"), json!(true)), "{b}");
    let books = t.trade.with(|i| i.broker.positions_detail());
    assert!(books.iter().any(|p| p.market == B && p.product == tradoor_brokers::Product::Mtf && p.qty > 0), "{books:?}");
    assert!(books.iter().all(|p| p.product != tradoor_brokers::Product::Intraday || p.qty == 0), "no intraday left: {books:?}");
    // B keeps a broker-side stop, as MTF.
    let mtf_stop = t.trade.with(|i| i.st.orders.keys().filter_map(|id| i.broker.order(&tradoor_brokers::OrderId(id.clone())).ok()).any(|s| s.status == OrderStatus::Open && s.request.product == tradoor_brokers::Product::Mtf && s.request.kind == tradoor_brokers::OrderKind::Sl));
    assert!(mtf_stop);
    // Too late to change a decision now.
    assert_eq!(t.trade.override_review(&b_id, false).unwrap_err().0, axum::http::StatusCode::CONFLICT, "after 15:15");
    t.trade.flush().await;
    let lines = t.journal(MON);
    assert!(lines.iter().any(|l| l["type"] == "review" && l["decidedBy"] == "owner"));
    assert!(lines.iter().any(|l| l["type"] == "carry"));
}

#[tokio::test]
async fn the_rules_decide_when_the_owner_does_not_and_overrides_end_at_square_off() {
    let mut t = T::new(settings(Mode::Auto)).await;
    two_positions_to_review(&mut t).await;
    t.timer(15, 0, 0).await;
    t.timer(15, 15, 0).await;
    assert_eq!((t.position(A)["product"].clone(), t.position(A)["status"].clone()), (json!("mtf"), json!("open")));
    assert_eq!(t.position(B)["exitReason"], "squareOff");
    let a_id = t.position(A)["id"].as_str().unwrap().to_string();
    assert_eq!(t.trade.override_review(&a_id, false).unwrap_err().0, axum::http::StatusCode::CONFLICT);
}

#[tokio::test]
async fn an_mtf_position_is_re_stopped_each_morning_and_exits_on_a_gap() {
    let mut t = T::new(settings(Mode::Auto)).await;
    two_positions_to_review(&mut t).await;
    t.timer(15, 0, 0).await;
    t.timer(15, 15, 0).await;
    let carried = t.position(A);
    assert_eq!(carried["product"], "mtf");
    let carry_stop = carried["stop"].as_f64().unwrap();
    assert_eq!(carry_stop, 99.0, "the carry day's low");
    // The close: the day rolls; stops were day orders.
    t.timer(15, 36, 0).await;
    assert_eq!(t.paper_orders_open(), 0);
    // Tuesday: a new book; at the first tick after the open, the stop goes in again.
    t.day = MON.add_days(1);
    t.timer(9, 0, 0).await;
    assert_eq!(t.trade.risk_view()["dailyRealised"], 0.0, "a fresh risk book");
    assert_eq!(t.position(A)["status"], "open");
    assert!(t.position(B).is_null(), "yesterday's closed positions are gone");
    t.tick(A, 9, 15, 5, 103.0).await;
    assert_eq!(t.paper_orders_open(), 1);
    let p = t.position(A);
    assert_eq!(p["stop"], 99.0, "Monday's low is the stop on night 1");
    t.walk(A, 9 * 60 + 16, 9 * 60 + 20, |_| 102.0).await;
    t.tick(A, 11, 0, 0, 101.0).await;
    t.timer(15, 36, 0).await;
    // Wednesday opens below Tuesday's low (101): out with an aggressive limit.
    t.day = MON.add_days(2);
    t.timer(9, 0, 0).await;
    t.tick(A, 9, 15, 5, 97.0).await;
    let p = t.position(A);
    assert_eq!((p["status"].clone(), p["exitReason"].clone()), (json!("closed"), json!("gapOpen")), "{p}");
    t.trade.flush().await;
    assert!(t.journal(MON.add_days(1)).iter().any(|l| l["type"] == "mtfInterest"), "Tuesday's close charged MTF interest");
    assert!(t.journal(MON.add_days(2)).iter().any(|l| l["type"] == "exit" && l["reason"] == "gapOpen" && l["gap"] == true));
    assert!(t.journal(MON.add_days(2)).iter().any(|l| l["type"] == "closed" && l["product"] == "mtf"));
}

#[tokio::test]
async fn the_kill_switch_cancels_exits_and_turns_the_day_off() {
    let mut t = T::new(settings(Mode::Auto)).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto), (B, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    assert_eq!(t.paper_orders_open(), 1);
    // A manual resting order too.
    t.tick(B, 10, 6, 0, 199.0).await;
    let o = t.trade.order(ManualOrder { market: B.into(), side: "buy".into(), qty: 10, kind: "limit".into(), price: Some(190.0), trigger: None, product: "cnc".into(), stop: None }).unwrap();
    assert_eq!(o["status"], "open");
    assert_eq!(t.paper_orders_open(), 2);
    t.trade.kill();
    assert_eq!(t.paper_orders_open(), 0);
    let p = t.position(A);
    assert_eq!((p["status"].clone(), p["exitReason"].clone()), (json!("closed"), json!("kill")));
    assert_eq!(t.trade.status()["mode"], "off");
    // B's breakout is not taken.
    t.tick(B, 10, 9, 30, 202.0).await;
    t.tick(B, 10, 10, 5, 202.1).await;
    assert!(t.position(B).is_null());
    assert_eq!(t.item(B).await["state"]["status"], "skipped");
    // The next day, the mode is back.
    t.day = MON.add_days(1);
    t.timer(9, 0, 0).await;
    assert_eq!(t.trade.status()["mode"], "auto");
}

#[tokio::test]
async fn a_restart_mid_position_restores_and_keeps_managing() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    let id = t.trade.tickets_view()[0]["id"].as_str().unwrap().to_string();
    t.trade.confirm(&id, Some(1000)).unwrap();
    assert_eq!(t.position(A)["qty"], 1000);
    t.trade.flush().await;
    let before = t.positions();
    // A new service from the files.
    let again = T::open_trade(&t.r, t.info.clone());
    t.trade = again;
    t.trade.refresh_daily().await;
    assert_eq!(t.positions(), before);
    assert_eq!(t.trade.settings().mode, Mode::Confirm);
    assert_eq!(t.trade.plan_view(MON).await["items"].as_array().unwrap().len(), 1);
    assert_eq!(t.paper_orders_open(), 1, "the stop is still at the paper broker");
    assert_eq!(t.item(A).await["state"]["entries"], 1);
    // It keeps managing: a stop-out after the restart.
    t.tick(A, 10, 30, 0, 98.9).await;
    let p = t.position(A);
    assert_eq!((p["status"].clone(), p["exitReason"].clone()), (json!("closed"), json!("stop")));
}

#[tokio::test]
async fn manual_orders_tickets_and_stops() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    let id = t.trade.tickets_view()[0]["id"].as_str().unwrap().to_string();
    // A smaller qty than the ticket's: fine; more: refused.
    assert_eq!(t.trade.confirm(&id, Some(5000)).unwrap_err().0, axum::http::StatusCode::BAD_REQUEST);
    t.trade.reject(&id).unwrap();
    assert_eq!(t.item(A).await["state"]["status"], "skipped");
    assert_eq!(t.trade.confirm(&id, None).unwrap_err().0, axum::http::StatusCode::NOT_FOUND);
    // A manual buy with a stop: a managed position.
    t.tick(B, 10, 6, 0, 199.0).await;
    let o = t.trade.order(ManualOrder { market: B.into(), side: "buy".into(), qty: 100, kind: "market".into(), price: None, trigger: None, product: "intraday".into(), stop: Some(196.0) }).unwrap();
    assert_eq!(o["status"], "filled");
    let b = t.position(B);
    assert_eq!((b["qty"].clone(), b["stop"].clone(), b["entry"].clone()), (json!(100), json!(196.0), json!(199.0)));
    // Stops move up only, unless forced; and stay under the price.
    let bid = b["id"].as_str().unwrap().to_string();
    assert_eq!(t.trade.set_stop(&bid, 195.0, false).unwrap_err().0, axum::http::StatusCode::CONFLICT);
    t.trade.set_stop(&bid, 197.0, false).unwrap();
    assert_eq!(t.position(B)["stop"], 197.0);
    t.trade.set_stop(&bid, 195.0, true).unwrap();
    assert_eq!(t.position(B)["stop"], 195.0);
    assert_eq!(t.trade.set_stop(&bid, 200.0, false).unwrap_err().0, axum::http::StatusCode::CONFLICT);
    // A partial exit by the owner, then the rest.
    t.trade.exit(&bid, Some(40)).unwrap();
    assert_eq!(t.position(B)["qty"], 60);
    t.trade.exit(&bid, None).unwrap();
    assert_eq!((t.position(B)["status"].clone(), t.position(B)["exitReason"].clone()), (json!("closed"), json!("manual")));
    assert_eq!(t.trade.exit(&bid, None).unwrap_err().0, axum::http::StatusCode::NOT_FOUND);
    // No short sells; bad bodies refused.
    let short = t.trade.order(ManualOrder { market: B.into(), side: "sell".into(), qty: 5, kind: "market".into(), price: None, trigger: None, product: "intraday".into(), stop: None }).unwrap_err();
    assert_eq!(short.0, axum::http::StatusCode::CONFLICT);
    let bad = t.trade.order(ManualOrder { market: "binance:BTCUSDT".into(), side: "buy".into(), qty: 5, kind: "market".into(), price: None, trigger: None, product: "intraday".into(), stop: None }).unwrap_err();
    assert_eq!(bad.0, axum::http::StatusCode::BAD_REQUEST);
    // Notional cap.
    let big = t.trade.order(ManualOrder { market: B.into(), side: "buy".into(), qty: 3000, kind: "limit".into(), price: Some(199.0), trigger: None, product: "intraday".into(), stop: None }).unwrap_err();
    assert_eq!(big.0, axum::http::StatusCode::CONFLICT);
    assert!(big.1.starts_with("Notional"));
    // Settings: validated.
    assert_eq!(t.trade.put_settings(Settings { paper: false, ..Settings::default() }).unwrap_err().0, axum::http::StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn tickets_expire_and_plans_are_validated() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto), (B, ItemMode::Off, ItemProduct::Mis)]).await;
    t.breakout_a().await;
    assert_eq!(t.trade.tickets_view().as_array().unwrap().len(), 1);
    t.timer(10, 7, 6).await;
    assert!(t.trade.tickets_view().as_array().unwrap().is_empty());
    assert_eq!(t.item(A).await["state"]["status"], "armed");
    // An item set off takes no signal.
    t.tick(B, 10, 8, 0, 199.0).await;
    t.tick(B, 10, 9, 30, 202.0).await;
    t.tick(B, 10, 10, 5, 202.1).await;
    assert_eq!(t.item(B).await["state"]["status"], "skipped");
    assert!(t.trade.tickets_view().as_array().unwrap().iter().all(|tk| tk["market"] != B));
    let err = t.trade.put_plan(MON, vec![PlanItem { market: "RELIANCE".into(), mode: ItemMode::Inherit, product: ItemProduct::Auto }]).await.unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    // Another day's plan is kept and answered as it is.
    t.trade.put_plan(MON.add_days(1), vec![PlanItem { market: A.into(), mode: ItemMode::Auto, product: ItemProduct::Swing }]).await.unwrap();
    t.trade.flush().await;
    let v = t.trade.plan_view(MON.add_days(1)).await;
    assert_eq!(v["date"], "2026-12-15");
    assert_eq!(keys(&v["items"][0]), sorted(&["market", "symbol", "mode", "product", "mtf", "state"]));
    assert_eq!(keys(&v["items"][0]["state"]), sorted(&["pdh", "ltp", "distPct", "rvol", "dayLow", "atrDaily", "status", "reason", "entries"]));
    assert_eq!((v["items"][0]["mode"].clone(), v["items"][0]["product"].clone()), (json!("auto"), json!("swing")));
    // The trade markets are streamed.
    assert!(t.trade.with(|i| i.markets()).contains(&A.to_string()));
}

#[tokio::test]
async fn positions_answer_the_design_keys() {
    let mut t = T::new(settings(Mode::Auto)).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    let p = t.position(A);
    assert_eq!(
        keys(&p),
        sorted(&["id", "market", "symbol", "product", "qty", "entry", "initialStop", "stop", "slLimit", "ltp", "pnl", "r", "rMultiple", "partialDone", "trailing", "carried", "mae", "mfe", "opened", "status", "exitReason"])
    );
    assert_eq!(p["exitReason"], Value::Null);
    let status = t.trade.status();
    assert_eq!(status, json!({ "mode": "auto", "paper": true, "openPositions": 1, "locked": false }));
    let _ = (PositionStatus::Open, Product::Mis, ExitReason::Stop);
}

// ---------------------------------------------------------------- the HTTP API

#[tokio::test]
async fn the_api_is_the_owner_s_alone_and_answers_json() {
    use axum::http::HeaderMap;
    use tradoor_brokers::BoxFuture;

    use super::api::{router, Auth, TradeApi};
    use crate::brokers::Caller;

    let t = T::new(settings(Mode::Confirm)).await;
    let auth: Auth = Arc::new(|h: HeaderMap| -> BoxFuture<'static, (Caller, Option<String>)> {
        let who = h.get("x-who").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        Box::pin(async move {
            match who.as_str() {
                "owner" => (Caller::Owner, Some("owner-account-0000".to_string())),
                "other" => (Caller::Account, Some("other-account-0000".to_string())),
                _ => (Caller::Anonymous, None),
            }
        })
    });
    let app: axum::Router = axum::Router::new().nest("/api/trade", router(TradeApi { trade: t.trade.clone(), auth }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = reqwest::Client::new();
    let url = |p: &str| format!("http://{addr}/api/trade{p}");
    let gets = ["/settings", "/plan", "/plan?date=2026-12-14", "/tickets", "/positions", "/risk", "/review"];
    for p in gets {
        assert_eq!(http.get(url(p)).send().await.unwrap().status(), reqwest::StatusCode::UNAUTHORIZED, "{p}");
        assert_eq!(http.get(url(p)).header("x-who", "other").send().await.unwrap().status(), reqwest::StatusCode::FORBIDDEN, "{p}");
        assert_eq!(http.get(url(p)).header("x-who", "owner").send().await.unwrap().status(), reqwest::StatusCode::OK, "{p}");
    }
    for p in ["/kill", "/tickets/x/reject", "/orders", "/review/x", "/positions/x/exit", "/paper/reset"] {
        assert_eq!(http.post(url(p)).header("x-who", "other").send().await.unwrap().status(), reqwest::StatusCode::FORBIDDEN, "{p}");
        assert_eq!(http.post(url(p)).send().await.unwrap().status(), reqwest::StatusCode::UNAUTHORIZED, "{p}");
    }
    assert_eq!(http.put(url("/settings")).header("x-who", "other").header("content-type", "application/json").body(json!({}).to_string()).send().await.unwrap().status(), reqwest::StatusCode::FORBIDDEN);
    // Settings round-trip with the design's keys.
    let s: Value = http.get(url("/settings")).header("x-who", "owner").send().await.unwrap().text().await.unwrap().parse().unwrap();
    assert_eq!(s, serde_json::to_value(Settings::default()).unwrap());
    let res = http.put(url("/settings")).header("x-who", "owner").header("content-type", "application/json").body(json!({ "capital": 500000, "mode": "auto", "entryEnd": "13:30" }).to_string()).send().await.unwrap();
    assert_eq!(res.status(), reqwest::StatusCode::OK);
    let s: Value = res.text().await.unwrap().parse().unwrap();
    assert_eq!((s["capital"].clone(), s["mode"].clone(), s["entryEnd"].clone(), s["riskPct"].clone()), (json!(500000.0), json!("auto"), json!("13:30"), json!(0.5)));
    // The paper account still has the capital it started with: the web can offer a reset.
    assert_eq!((s["paperCapital"].clone(), s["paperFlat"].clone()), (json!(1000000.0), json!(true)));
    let bad = http.put(url("/settings")).header("x-who", "owner").header("content-type", "application/json").body(json!({ "paper": false }).to_string()).send().await.unwrap();
    assert_eq!(bad.status(), reqwest::StatusCode::BAD_REQUEST);
    // A plan PUT answers the GET form.
    let res = http.put(url("/plan")).header("x-who", "owner").header("content-type", "application/json").body(json!({ "date": "2026-12-14", "items": [{ "market": A, "mode": "inherit", "product": "auto" }] }).to_string()).send().await.unwrap();
    assert_eq!(res.status(), reqwest::StatusCode::OK);
    let plan: Value = res.text().await.unwrap().parse().unwrap();
    assert_eq!(plan["items"][0]["symbol"], "AAA");
    assert_eq!(plan["items"][0]["state"]["status"], "waiting");
    // No body where one is optional; 404 for what is not there.
    assert_eq!(http.post(url("/tickets/nope/confirm")).header("x-who", "owner").send().await.unwrap().status(), reqwest::StatusCode::NOT_FOUND);
    let kill = http.post(url("/kill")).header("x-who", "owner").send().await.unwrap();
    assert_eq!(kill.status(), reqwest::StatusCode::OK);
    assert_eq!(kill.text().await.unwrap().parse::<Value>().unwrap(), json!({ "ok": true }));
    // A blocked manual order: 409 with the reason in `error`.
    let res = http.post(url("/orders")).header("x-who", "owner").header("content-type", "application/json").body(json!({ "market": A, "side": "buy", "qty": 1, "kind": "market", "product": "intraday" }).to_string()).send().await.unwrap();
    assert_eq!(res.status(), reqwest::StatusCode::CONFLICT, "no price yet");
    assert!(res.text().await.unwrap().parse::<Value>().unwrap()["error"].is_string());
    let risk: Value = http.get(url("/risk")).header("x-who", "owner").send().await.unwrap().text().await.unwrap().parse().unwrap();
    assert_eq!(risk["gapLoss"], json!({ "pct": 5.0, "rs": 0.0 }));
    // A paper reset: no body takes the settings' capital; a bad one is refused.
    let reset = |body: Option<Value>| {
        let r = http.post(url("/paper/reset")).header("x-who", "owner");
        match body {
            Some(b) => r.header("content-type", "application/json").body(b.to_string()),
            None => r,
        }
        .send()
    };
    let res = reset(Some(json!({ "capital": -5 }))).await.unwrap();
    assert_eq!(res.status(), reqwest::StatusCode::BAD_REQUEST);
    let res = reset(None).await.unwrap();
    assert_eq!(res.status(), reqwest::StatusCode::OK);
    assert_eq!(res.text().await.unwrap().parse::<Value>().unwrap(), json!({ "ok": true, "capital": 500000.0 }));
    let res = reset(Some(json!({ "capital": 250000 }))).await.unwrap();
    assert_eq!(res.text().await.unwrap().parse::<Value>().unwrap(), json!({ "ok": true, "capital": 250000.0 }));
    let s: Value = http.put(url("/settings")).header("x-who", "owner").header("content-type", "application/json").body(json!({ "capital": 250000 }).to_string()).send().await.unwrap().text().await.unwrap().parse().unwrap();
    assert_eq!(s["paperCapital"], s["capital"]);
}

// ---------------------------------------------------------------- resetting the paper account

/// The folders of `archive/`, oldest first.
fn archives(t: &T) -> Vec<std::path::PathBuf> {
    let mut v: Vec<std::path::PathBuf> = std::fs::read_dir(t.trade.store_dir().join("archive")).map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).collect()).unwrap_or_default();
    v.sort();
    v
}

#[tokio::test]
async fn a_flat_paper_account_resets_to_a_new_capital_and_survives_a_restart() {
    let mut t = T::new(settings(Mode::Auto)).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    let id = t.position(A)["id"].as_str().unwrap().to_string();
    t.tick(A, 10, 20, 0, 103.0).await;
    t.trade.exit(&id, None).unwrap();
    assert_eq!(t.position(A)["status"], "closed");
    let before = t.trade.risk_view();
    assert!(before["dailyRealised"].as_f64().unwrap() > 0.0);
    assert_eq!(before["paper"]["capital"], 1_000_000.0);
    assert!(before["paper"]["cash"].as_f64().unwrap() > 1_000_000.0, "{before}");
    assert_eq!(before["paper"]["flat"], true);
    // Settings saved with another capital: the paper account keeps its own until reset.
    t.trade.put_settings(Settings { mode: Mode::Auto, capital: 400_000.0, ..Settings::default() }).unwrap();
    assert_eq!(t.trade.paper_capital(), (1_000_000.0, true));
    t.r.clock.store(ms(MON, 10, 30, 0), Ordering::SeqCst);
    // No capital given: the settings'.
    assert_eq!(t.trade.reset_paper(None, false).unwrap(), json!({ "ok": true, "capital": 400000.0 }));
    assert_eq!(t.trade.paper_capital(), (400_000.0, true));
    let risk = t.trade.risk_view();
    assert_eq!((risk["dailyRealised"].clone(), risk["openRisk"].clone(), risk["locked"].clone()), (json!(0.0), json!(0.0), json!(false)), "a fresh book: {risk}");
    assert_eq!((risk["paper"]["capital"].clone(), risk["paper"]["cash"].clone(), risk["paper"]["equity"].clone()), (json!(400000.0), json!(400000.0), json!(400000.0)));
    assert!(t.positions().is_empty(), "today's paper trades are in the journal, not the book");
    assert!(t.trade.tickets_view().as_array().unwrap().is_empty());
    // The plan and the settings stay; the per-market counters start again.
    let item = t.item(A).await;
    assert_eq!((item["state"]["entries"].clone(), item["state"]["status"].clone()), (json!(0), json!("waiting")), "{item}");
    assert_eq!(t.trade.settings().capital, 400_000.0);
    assert_eq!(t.trade.settings().mode, Mode::Auto);
    // Another capital than the settings'.
    t.r.clock.store(ms(MON, 10, 31, 0), Ordering::SeqCst);
    assert_eq!(t.trade.reset_paper(Some(750_000.0), false).unwrap()["capital"], 750000.0);
    assert_eq!(t.trade.paper_capital().0, 750_000.0);
    assert_eq!(t.trade.settings().capital, 400_000.0, "the settings are the owner's to change");
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY, 2e12] {
        assert_eq!(t.trade.reset_paper(Some(bad), false).unwrap_err().0, axum::http::StatusCode::BAD_REQUEST, "{bad}");
    }
    t.trade.flush().await;
    // The journal keeps the day's trades and both resets.
    let lines = t.journal(MON);
    assert!(lines.iter().any(|l| l["type"] == "fill"));
    let resets: Vec<&Value> = lines.iter().filter(|l| l["type"] == "paperReset").collect();
    assert_eq!(resets.len(), 2);
    assert_eq!((resets[0]["capital"].clone(), resets[0]["at"].clone(), resets[0]["forced"].clone()), (json!(400000.0), json!(ms(MON, 10, 30, 0)), json!(false)));
    let last_fill = lines.iter().rposition(|l| l["type"] == "closed").unwrap();
    assert!(lines.iter().position(|l| l["type"] == "paperReset").unwrap() > last_fill, "in order");
    // The accounts replaced are kept aside, private.
    let kept = archives(&t);
    assert_eq!(kept.len(), 2, "{kept:?}");
    assert_eq!(kept[0].file_name().unwrap().to_str().unwrap(), "20261214-103000-000");
    let old: Value = serde_json::from_slice(&std::fs::read(kept[0].join("paper.json")).unwrap()).unwrap();
    assert_eq!(old["config"]["capital"], 1_000_000.0);
    assert!(old["state"]["realised"].as_f64().unwrap() > 0.0);
    let old_state: Value = serde_json::from_slice(&std::fs::read(kept[0].join("state.json")).unwrap()).unwrap();
    assert_eq!(old_state["positions"].as_array().unwrap().len(), 1);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&t.trade.store_dir().join("archive")), 0o700);
        assert_eq!(mode(&kept[0]), 0o700);
        assert_eq!(mode(&kept[0].join("paper.json")), 0o600);
        assert_eq!(mode(&kept[0].join("state.json")), 0o600);
    }
    assert!(!crate::api::public_data_path("/trade/archive/20261214-103000-000/paper.json"));
    // A restart: the fresh account comes back, not the old one.
    t.trade = T::open_trade(&t.r, t.info.clone());
    t.trade.refresh_daily().await;
    assert_eq!(t.trade.paper_capital(), (750_000.0, true));
    assert!(t.positions().is_empty());
    assert_eq!(t.trade.risk_view()["dailyRealised"], 0.0);
    assert_eq!(t.trade.plan_view(MON).await["items"].as_array().unwrap().len(), 1);
    assert_eq!(t.item(A).await["state"]["entries"], 0);
    // And it trades from the new cash.
    t.walk(A, 10 * 60 + 32, 10 * 60 + 38, |_| 99.5).await;
    t.tick(A, 10, 39, 30, 101.5).await;
    t.tick(A, 10, 40, 5, 101.6).await;
    assert_eq!(t.position(A)["status"], "open", "{}", t.item(A).await);
    assert_eq!(t.trade.paper_capital(), (750_000.0, false));
}

#[tokio::test]
async fn a_reset_is_refused_with_positions_open_and_forced_it_closes_and_journals_them() {
    let mut t = T::new(settings(Mode::Auto)).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    assert_eq!(t.position(A)["status"], "open");
    // An unmanaged CNC buy and a resting order too.
    t.tick(B, 10, 6, 0, 199.0).await;
    t.trade.order(ManualOrder { market: B.into(), side: "buy".into(), qty: 10, kind: "market".into(), price: None, trigger: None, product: "cnc".into(), stop: None }).unwrap();
    t.trade.order(ManualOrder { market: B.into(), side: "buy".into(), qty: 5, kind: "limit".into(), price: Some(190.0), trigger: None, product: "cnc".into(), stop: None }).unwrap();
    assert_eq!(t.paper_orders_open(), 2, "A's stop and B's limit");
    assert_eq!(t.trade.risk_view()["paper"]["flat"], false);
    assert_eq!(t.trade.paper_capital(), (1_000_000.0, false));
    // Refused: nothing changes.
    let err = t.trade.reset_paper(None, false).unwrap_err();
    assert_eq!((err.0, err.1.as_str()), (axum::http::StatusCode::CONFLICT, "Exit or close your paper positions first"));
    assert_eq!(t.position(A)["status"], "open");
    assert_eq!(t.paper_orders_open(), 2);
    t.trade.flush().await;
    assert!(archives(&t).is_empty());
    // Forced: orders cancelled, positions sold at the last price, then the reset.
    t.tick(A, 10, 7, 0, 102.0).await;
    let realised_a = (102.0 - 101.6) * 1818.0;
    assert_eq!(t.trade.reset_paper(Some(300_000.0), true).unwrap(), json!({ "ok": true, "capital": 300000.0 }));
    assert!(t.positions().is_empty());
    assert_eq!(t.trade.paper_capital(), (300_000.0, true));
    assert_eq!(t.trade.with(|i| i.broker.open_orders().len()), 0);
    t.trade.flush().await;
    let lines = t.journal(MON);
    let cancels: Vec<&Value> = lines.iter().filter(|l| l["type"] == "paperCancel" && l["reset"] == true).collect();
    assert_eq!(cancels.len(), 2, "{lines:?}");
    let fills: Vec<&Value> = lines.iter().filter(|l| l["type"] == "paperFill" && l["reset"] == true).collect();
    assert_eq!(fills.len(), 2);
    let fill_a = fills.iter().find(|l| l["market"] == A).unwrap();
    assert_eq!((fill_a["side"].clone(), fill_a["qty"].clone(), fill_a["price"].clone(), fill_a["product"].clone()), (json!("sell"), json!(1818), json!(102.0), json!("intraday")));
    let fill_b = fills.iter().find(|l| l["market"] == B).unwrap();
    assert_eq!((fill_b["qty"].clone(), fill_b["product"].clone()), (json!(10), json!("cnc")));
    assert!(lines.iter().any(|l| l["type"] == "exit" && l["reason"] == "manual"));
    let closed = lines.iter().find(|l| l["type"] == "closed").unwrap();
    assert_eq!(closed["market"], A);
    let reset = lines.iter().find(|l| l["type"] == "paperReset").unwrap();
    assert_eq!((reset["capital"].clone(), reset["forced"].clone()), (json!(300000.0), json!(true)));
    // The account kept aside is the one after the closings: flat, its P&L booked.
    let kept = archives(&t);
    assert_eq!(kept.len(), 1);
    let old: Value = serde_json::from_slice(&std::fs::read(kept[0].join("paper.json")).unwrap()).unwrap();
    assert!(old["state"]["positions"].as_array().unwrap().iter().all(|b| b["qty"] == 0), "{}", old["state"]["positions"]);
    assert!((old["state"]["realised"].as_f64().unwrap() - realised_a).abs() < 0.01, "{}", old["state"]["realised"]);
    let old_state: Value = serde_json::from_slice(&std::fs::read(kept[0].join("state.json")).unwrap()).unwrap();
    assert_eq!(old_state["positions"][0]["p"]["status"], "closed");
    // Flat now: a plain reset works.
    t.r.clock.store(ms(MON, 10, 8, 0), Ordering::SeqCst);
    assert!(t.trade.reset_paper(None, false).is_ok());
}

struct NoPrices;

impl tradoor_brokers::PriceSource for NoPrices {
    fn last(&self, _market: &str) -> Option<(f64, i64)> {
        None
    }
}

#[tokio::test]
async fn a_forced_reset_with_no_price_for_a_position_changes_nothing() {
    let mut t = T::new(settings(Mode::Auto)).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    // The paper broker has no price for A (as after a restart, before the feed is back).
    t.trade.with(|i| i.broker = tradoor_brokers::paper::PaperBroker::restore(&i.broker.snapshot().unwrap(), Arc::new(NoPrices)).unwrap());
    let err = t.trade.reset_paper(None, true).unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::CONFLICT);
    assert!(err.1.starts_with("No live price for AAA"), "{}", err.1);
    assert_eq!(t.position(A)["status"], "open");
    assert_eq!(t.paper_orders_open(), 1, "the stop stays");
    assert_eq!(t.trade.paper_capital(), (1_000_000.0, false));
    t.trade.flush().await;
    assert!(archives(&t).is_empty());
    assert!(!t.journal(MON).iter().any(|l| l["type"] == "paperReset" || l["reset"] == true));
}
