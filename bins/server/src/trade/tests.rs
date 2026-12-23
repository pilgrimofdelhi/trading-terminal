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

use super::service::{ManualOrder, PlanAsk, PlanItem, Trade};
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
    /// The last daily bar's day of every market and NIFTY: the previous trading day of `today` unless set.
    last_day: Mutex<Option<IstDate>>,
    events: Mutex<HashMap<String, Vec<String>>>,
    mtf: Mutex<HashMap<String, Option<f64>>>,
    rvol: Mutex<HashMap<String, f64>>,
    regime: Mutex<Option<axum::body::Bytes>>,
    /// Markets whose daily bars end a trading day before the rest's; with a count, for that many reads only.
    behind: Mutex<HashMap<String, usize>>,
}

impl MarketInfo for FakeInfo {
    fn daily(&self, market: &str, today: IstDate) -> Vec<Candle> {
        // The fixture's bars, dated back from the day the bhavcopy has (yesterday's trading day).
        let mut bars = self.daily.lock().unwrap().get(market).cloned().unwrap_or_default();
        if let Some(n) = self.behind.lock().unwrap().get_mut(market).filter(|n| **n > 0) {
            *n -= 1;
            let days = self.days_before(today, bars.len());
            bars.pop();
            return bars.into_iter().zip(days).map(|(c, d)| Candle { open_time: d.utc_midnight_ms(), ..c }).collect();
        }
        let days = self.days_before(today, bars.len());
        bars.into_iter().zip(days).map(|(c, d)| Candle { open_time: d.utc_midnight_ms(), ..c }).collect()
    }
    fn recent_5m(&self, market: &str, _today: IstDate) -> Vec<Candle> {
        self.recent.lock().unwrap().get(market).cloned().unwrap_or_default()
    }
    fn nifty_closes(&self, today: IstDate) -> Vec<(IstDate, f64)> {
        let closes = self.nifty.lock().unwrap().clone();
        let days = self.days_before(today, closes.len());
        days.into_iter().zip(closes).collect()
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

    fn regime(&self) -> Option<axum::body::Bytes> {
        self.regime.lock().unwrap().clone()
    }
}

impl FakeInfo {
    /// `n` trading days, oldest first, up to the last day the bhavcopy has.
    fn days_before(&self, today: IstDate, n: usize) -> Vec<IstDate> {
        let clock = NseClock::new();
        let last = self.last_day.lock().unwrap().or_else(|| clock.prev_trading_day(today)).unwrap();
        let mut days = vec![last];
        while days.len() < n {
            days.push(clock.prev_trading_day(*days.last().unwrap()).unwrap());
        }
        days.truncate(n);
        days.reverse();
        days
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
        let items = items.iter().map(|(m, mode, product)| PlanItem { market: m.to_string(), mode: *mode, product: *product, benched: false }).collect();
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
        let tick = Tick { market: Arc::from(market), ltp: price, ltq: 5, ltt_ms: t, cum_volume: e.1, day_ohl: None, prev_close: Some(if market == NIFTY { 20_000.0 } else { 99.0 }), atp: None, seq: 0, book_qty: None };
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
    assert_eq!(keys(&tk), sorted(&["id", "market", "symbol", "side", "qty", "entryLimit", "stop", "slLimit", "riskRs", "riskPct", "notional", "rvol", "reason", "product", "created", "expires"]));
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
    assert!(lines.iter().any(|l| l["type"] == "entryOrder" && l["origin"] == "ticket" && l["pdh"] == 100.0 && l["rvol"] == 2.5));
    // The trade journal makes one record of it, with nothing typed in.
    let j = crate::journal::auto::AutoJournal::new(&t.r.dir, None, Arc::new(tradoor_brokers::now_ms));
    let book = j.fresh();
    assert_eq!(book.records.len(), 1, "{:?}", book.records);
    let rec = &book.records[0];
    assert_eq!((rec.template.as_str(), rec.origin.as_str(), rec.product_path.as_str(), rec.status.as_str()), ("PDH breakout", "ticket", "MIS", "closed"));
    assert_eq!((rec.qty, rec.entry_price, rec.planned_entry, rec.initial_stop, rec.stop_basis.as_deref()), (1818.0, Some(101.6), Some(101.75), Some(99.0), Some("dayLow")));
    assert_eq!((rec.slippage_rs, rec.risk_rs, rec.rvol, rec.above_pdh_pct), (Some(-272.7), Some(4726.8), Some(2.5), Some(1.6)));
    assert_eq!((rec.partials.len(), rec.exit_reason.as_deref()), (1, Some("trail")));
    assert_eq!(rec.pnl_gross, p["pnl"].as_f64());
    assert!((rec.r_multiple.unwrap() - p["rMultiple"].as_f64().unwrap()).abs() < 0.01);
    assert!(rec.stop_moves.iter().map(|m| m.why.as_str()).collect::<Vec<_>>().starts_with(&["initial", "breakeven", "trail"]));
    assert!(rec.pnl_net.unwrap() < rec.pnl_gross.unwrap());
    // Files: private and never served.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for f in ["book.json", "settings.json", "plan/20261214.json", "journal/20261214.jsonl"] {
            let mode = std::fs::metadata(t.trade.store_dir().join(f)).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "{f}");
        }
    }
    for p in ["/trade/book.json", "/trade/state.json", "/trade/paper.json", "/trade/journal/20261214.jsonl", "/trade/settings.json", "/trade/plan/20261214.json"] {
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
    let err = t.trade.order(ManualOrder { market: B.into(), side: "buy".into(), qty: 100, kind: "limit".into(), price: Some(202.0), trigger: None, product: "intraday".into(), stop: Some(198.0), ..Default::default() }).unwrap_err();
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
    let err = t.trade.order(ManualOrder { market: B.into(), side: "buy".into(), qty: 10, kind: "market".into(), price: None, trigger: None, product: "intraday".into(), stop: Some(198.0), ..Default::default() }).unwrap_err();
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
    // The close: the day rolls; stops were day orders, so the carried one is placed again at once.
    t.timer(15, 36, 0).await;
    assert_eq!(t.paper_orders_open(), 1, "one stop for the night");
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

/// TC-12: a pre-open print under yesterday's stop neither fills the stop nor starts an
/// exit: the position meets the day at the open, where the gap rule judges it (end to end,
/// through LiveHub, which keeps pre-open ticks out).
#[tokio::test]
async fn a_pre_open_print_does_not_stop_out_a_carried_position() {
    let mut t = T::new(settings(Mode::Auto)).await;
    mtf_before_tuesday_open(&mut t).await;
    let qty = t.position(A)["qty"].as_u64().unwrap() as u32;
    assert_eq!(stops_of(&t, A), [(tradoor_brokers::Product::Mtf, qty, 99.0)]);
    t.tick(A, 9, 8, 0, 97.0).await;
    let p = t.position(A);
    assert_eq!((p["status"].clone(), p["exitReason"].clone()), (json!("open"), Value::Null), "{p}");
    assert_eq!(stops_of(&t, A), [(tradoor_brokers::Product::Mtf, qty, 99.0)], "the stop did not fill on a pre-open print");
    t.tick(A, 9, 15, 5, 103.0).await;
    assert_eq!(t.position(A)["status"], "open");
}

#[tokio::test]
async fn the_kill_switch_cancels_exits_and_turns_the_day_off() {
    let mut t = T::new(settings(Mode::Auto)).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto), (B, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    assert_eq!(t.paper_orders_open(), 1);
    // A manual resting order too.
    t.tick(B, 10, 6, 0, 199.0).await;
    let o = t.trade.order(ManualOrder { market: B.into(), side: "buy".into(), qty: 10, kind: "limit".into(), price: Some(190.0), trigger: None, product: "cnc".into(), stop: None, ..Default::default() }).unwrap();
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
    let o = t.trade.order(ManualOrder { market: B.into(), side: "buy".into(), qty: 100, kind: "market".into(), price: None, trigger: None, product: "intraday".into(), stop: Some(196.0), ..Default::default() }).unwrap();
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
    let short = t.trade.order(ManualOrder { market: B.into(), side: "sell".into(), qty: 5, kind: "market".into(), price: None, trigger: None, product: "intraday".into(), stop: None, ..Default::default() }).unwrap_err();
    assert_eq!(short.0, axum::http::StatusCode::CONFLICT);
    let bad = t.trade.order(ManualOrder { market: "binance:BTCUSDT".into(), side: "buy".into(), qty: 5, kind: "market".into(), price: None, trigger: None, product: "intraday".into(), stop: None, ..Default::default() }).unwrap_err();
    assert_eq!(bad.0, axum::http::StatusCode::BAD_REQUEST);
    // Notional cap.
    let big = t.trade.order(ManualOrder { market: B.into(), side: "buy".into(), qty: 3000, kind: "limit".into(), price: Some(199.0), trigger: None, product: "intraday".into(), stop: Some(190.0), ..Default::default() }).unwrap_err();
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
    let err = t.trade.put_plan(MON, vec![PlanItem { market: "RELIANCE".into(), mode: ItemMode::Inherit, product: ItemProduct::Auto, benched: false }]).await.unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    // Another day's plan is kept and answered as it is.
    t.trade.put_plan(MON.add_days(1), vec![PlanItem { market: A.into(), mode: ItemMode::Auto, product: ItemProduct::Swing, benched: false }]).await.unwrap();
    // Read back at once, and without today's previous-day figures: that day has its own.
    let v = t.trade.plan_view(MON.add_days(1)).await;
    assert!(v["items"][0]["state"]["pdh"].is_null());
    assert_eq!(v["date"], "2026-12-15");
    assert_eq!(keys(&v["items"][0]), sorted(&["market", "symbol", "mode", "product", "benched", "mtf", "state"]));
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
        sorted(&["id", "market", "symbol", "product", "qty", "entry", "initialStop", "stop", "slLimit", "ltp", "pnl", "r", "rMultiple", "partialDone", "trailing", "carried", "mae", "mfe", "opened", "status", "exitReason", "target"])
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
    let gets = ["/settings", "/plan", "/plan?date=2026-12-14", "/strength", "/strength?date=2026-12-14", "/tickets", "/orders", "/instrument?market=index:AAA_NS", "/positions", "/risk", "/review", "/exit-presets"];
    for p in gets {
        assert_eq!(http.get(url(p)).send().await.unwrap().status(), reqwest::StatusCode::UNAUTHORIZED, "{p}");
        assert_eq!(http.get(url(p)).header("x-who", "other").send().await.unwrap().status(), reqwest::StatusCode::FORBIDDEN, "{p}");
        assert_eq!(http.get(url(p)).header("x-who", "owner").send().await.unwrap().status(), reqwest::StatusCode::OK, "{p}");
    }
    for p in ["/kill", "/tickets/x/reject", "/orders", "/orders/x/cancel", "/orders/x/modify", "/positions/x/target", "/review/x", "/positions/x/exit", "/paper/reset", "/exit-plan/check"] {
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
    // A partial body changes what it names only; an empty one changes nothing.
    let put = |body: Value| http.put(url("/settings")).header("x-who", "owner").header("content-type", "application/json").body(body.to_string()).send();
    let s: Value = put(json!({ "riskPct": 0.4 })).await.unwrap().text().await.unwrap().parse().unwrap();
    assert_eq!((s["capital"].clone(), s["mode"].clone(), s["entryEnd"].clone(), s["riskPct"].clone()), (json!(500000.0), json!("auto"), json!("13:30"), json!(0.4)));
    let s: Value = put(json!({})).await.unwrap().text().await.unwrap().parse().unwrap();
    assert_eq!((s["capital"].clone(), s["riskPct"].clone()), (json!(500000.0), json!(0.4)));
    assert_eq!(put(json!([1])).await.unwrap().status(), reqwest::StatusCode::BAD_REQUEST);
    let bad = http.put(url("/settings")).header("x-who", "owner").header("content-type", "application/json").body(json!({ "paper": false }).to_string()).send().await.unwrap();
    assert_eq!(bad.status(), reqwest::StatusCode::BAD_REQUEST);
    // The ranking is the owner's own: no shared cache keeps it.
    let res = http.get(url("/strength")).header("x-who", "owner").send().await.unwrap();
    assert_eq!(res.headers()["cache-control"], "private, no-store");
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
    t.trade.order(ManualOrder { market: B.into(), side: "buy".into(), qty: 10, kind: "market".into(), price: None, trigger: None, product: "cnc".into(), stop: None, ..Default::default() }).unwrap();
    t.trade.order(ManualOrder { market: B.into(), side: "buy".into(), qty: 5, kind: "limit".into(), price: Some(190.0), trigger: None, product: "cnc".into(), stop: None, ..Default::default() }).unwrap();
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

// ---------------------------------------------------------------- audit regressions (Phase C audit, inverted proofs)

fn mbuy(market: &str, qty: u32, kind: &str, price: Option<f64>, product: &str, stop: Option<f64>) -> ManualOrder {
    ManualOrder { market: market.into(), side: "buy".into(), qty, kind: kind.into(), price, trigger: None, product: product.into(), stop, ..Default::default() }
}

fn msell(market: &str, qty: u32, kind: &str, price: Option<f64>, product: &str) -> ManualOrder {
    ManualOrder { market: market.into(), side: "sell".into(), qty, kind: kind.into(), price, trigger: None, product: product.into(), stop: None, ..Default::default() }
}

fn paper_qty(t: &T, m: &str, product: tradoor_brokers::Product) -> i64 {
    t.trade.with(|i| i.broker.positions_detail().iter().filter(|b| b.market == m && b.product == product).map(|b| b.qty).sum())
}

/// The paper broker's working stop orders of a market: (product, qty, trigger).
fn stops_of(t: &T, m: &str) -> Vec<(tradoor_brokers::Product, u32, f64)> {
    t.trade.with(|i| i.broker.open_orders().into_iter().filter(|o| o.request.market == m && o.request.kind == tradoor_brokers::OrderKind::Sl).map(|o| (o.request.product, o.request.qty, o.request.trigger.unwrap_or_default())).collect())
}

/// A carried MTF position in A, the day after: Tuesday 09:05, before the open.
async fn mtf_before_tuesday_open(t: &mut T) {
    two_positions_to_review(t).await;
    t.timer(15, 0, 0).await;
    t.timer(15, 15, 0).await;
    assert_eq!(t.position(A)["product"], "mtf");
    t.timer(15, 36, 0).await;
    t.day = MON.add_days(1);
    t.timer(9, 0, 0).await;
    t.timer(9, 5, 0).await;
}

/// F1 (Medium-1): a ticket is confirmed only inside the entry window (a minute's
/// grace for the bar that closes at entryEnd); 55 minutes later it is refused.
#[tokio::test]
async fn a_ticket_is_not_confirmed_after_the_entry_window() {
    let s = Settings { mode: Mode::Confirm, ticket_ttl_sec: 600, ..Settings::default() };
    let mut t = T::new(s).await;
    assert_eq!(t.trade.put_settings(Settings { ticket_ttl_sec: 3600, ..Settings::default() }).unwrap_err().0, axum::http::StatusCode::BAD_REQUEST, "at most 600 s");
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto), (B, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.tick(A, 9, 16, 0, 99.0).await;
    t.tick(A, 13, 55, 10, 101.0).await;
    t.tick(A, 13, 59, 30, 101.5).await;
    t.tick(A, 14, 0, 5, 101.6).await;
    let tk = t.trade.tickets_view()[0].clone();
    assert!(tk["id"].is_string(), "a ticket on the 13:55 bar: {tk}");
    t.tick(A, 14, 9, 0, 101.6).await;
    let err = t.trade.confirm(tk["id"].as_str().unwrap(), None).unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::CONFLICT);
    assert!(err.1.starts_with("Entries are taken from 09:15 to 14:00"), "{}", err.1);
    assert!(t.position(A).is_null());
    // B's ticket on the same bar, confirmed within the grace: taken.
    t.tick(B, 9, 16, 0, 199.0).await;
    t.tick(B, 13, 59, 30, 202.0).await;
    t.tick(B, 14, 0, 6, 202.1).await;
    let tk = t.trade.tickets_view().as_array().unwrap().iter().find(|k| k["market"] == B).cloned().unwrap();
    t.tick(B, 14, 0, 40, 202.1).await;
    t.trade.confirm(tk["id"].as_str().unwrap(), None).unwrap();
    assert_eq!(t.position(B)["status"], "open");
}

/// F1b (High-3): no manual intraday or MTF buy after the square-off (or before
/// 09:15); one before it is taken.
#[tokio::test]
async fn a_manual_buy_after_the_square_off_is_refused() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.timer(9, 12, 0).await;
    let early = t.trade.order(mbuy(B, 100, "limit", Some(199.0), "intraday", Some(196.0))).unwrap_err();
    assert_eq!(early.0, axum::http::StatusCode::CONFLICT);
    assert!(early.1.starts_with("Intraday and MTF buys are taken from 09:15 to the square-off (15:15)"), "{}", early.1);
    t.timer(15, 15, 0).await;
    t.tick(B, 15, 25, 0, 199.0).await;
    let late = t.trade.order(mbuy(B, 100, "market", None, "intraday", Some(196.0))).unwrap_err();
    assert_eq!(late.0, axum::http::StatusCode::CONFLICT);
    assert!(t.position(B).is_null());
    t.timer(15, 36, 0).await;
    assert_eq!(paper_qty(&t, B, tradoor_brokers::Product::Intraday), 0);
}

/// High-3: an intraday position still open at the day's close (its square-off
/// missed) is squared off then, not held overnight.
#[tokio::test]
async fn an_intraday_position_still_open_at_the_close_is_squared_off() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 15, 10, 0, 199.0).await;
    t.trade.order(mbuy(B, 100, "market", None, "intraday", Some(196.0))).unwrap();
    assert_eq!(t.position(B)["status"], "open");
    // The 15:15 square-off did not happen (as if the server were busy then).
    t.trade.with(|i| i.st.squared = Some(MON));
    t.timer(15, 36, 0).await;
    let p = t.position(B);
    assert_eq!((p["status"].clone(), p["exitReason"].clone()), (json!("closed"), json!("squareOff")), "{p}");
    assert_eq!(paper_qty(&t, B, tradoor_brokers::Product::Intraday), 0);
}

/// F2 (High-2): an intraday buy needs a stop; an unmanaged (CNC) holding counts
/// in open risk at a rule stop, and its realised loss counts toward the daily
/// limit, which then locks the day.
#[tokio::test]
async fn manual_buys_need_a_stop_and_unmanaged_holdings_count_in_the_risk_book() {
    let mut t = T::new(settings(Mode::Auto)).await;
    t.tick(B, 10, 0, 0, 199.0).await;
    let err = t.trade.order(mbuy(B, 2400, "market", None, "intraday", None)).unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::CONFLICT);
    assert!(err.1.starts_with("A stop is required"), "{}", err.1);
    let err = t.trade.order(mbuy(A, 10, "market", None, "mtf", None)).unwrap_err();
    assert!(err.1.contains("No live price") || err.1.starts_with("A stop is required"), "{}", err.1);
    // CNC: unmanaged, at a rule stop: B's ATR 8 → 0.5 × 8 = 4 below 199 → 195.
    let o = t.trade.order(mbuy(B, 2400, "market", None, "cnc", None)).unwrap();
    assert_eq!(o["status"], "filled");
    assert!(t.position(B).is_null(), "not a managed position");
    // Its daily figures are read with the next second's timer.
    t.timer(10, 0, 1).await;
    assert!(t.trade.with(|i| i.markets()).contains(&B.to_string()));
    let r = t.trade.risk_view();
    let open = r["openRisk"].as_f64().unwrap();
    assert!((open - 2400.0 * (199.0 - 195.0)).abs() < 1.0, "{r}");
    // A second one passes (1.92% open); 300 more would not (2.04% > 2%).
    t.trade.order(mbuy(B, 2400, "market", None, "cnc", None)).unwrap();
    let third = t.trade.order(mbuy(B, 300, "market", None, "cnc", None)).unwrap_err();
    assert!(third.1.starts_with("Open risk would be"), "{}", third.1);
    t.tick(B, 10, 30, 0, 190.0).await;
    let o = t.trade.order(msell(B, 4800, "market", None, "cnc")).unwrap();
    assert_eq!(o["status"], "filled");
    let r = t.trade.risk_view();
    assert!((r["dailyRealised"].as_f64().unwrap() - (190.0 - 199.0) * 4800.0).abs() < 1.0, "{r}");
    assert_eq!(r["locked"], true, "{r}");
    t.tick(A, 10, 31, 0, 101.0).await;
    let err = t.trade.order(mbuy(A, 100, "market", None, "intraday", Some(100.0))).unwrap_err();
    assert!(err.1.starts_with("Daily loss limit hit"), "{}", err.1);
    t.trade.flush().await;
    assert!(t.journal(MON).iter().any(|l| l["type"] == "paperFill" && l["manual"] == true && l["realised"].as_f64().is_some_and(|r| r < 0.0)));
}

/// F3 (Medium-2): manual sells never go short: what is held less what is
/// already on sell orders, in every product.
#[tokio::test]
async fn manual_sells_never_go_short() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 199.0).await;
    // Unmanaged intraday shares (as from before buys needed a stop).
    t.trade.with(|i| i.broker.place_order(tradoor_brokers::OrderRequest { market: B.into(), side: tradoor_brokers::Side::Buy, qty: 100, kind: tradoor_brokers::OrderKind::Market, product: tradoor_brokers::Product::Intraday, price: None, trigger: None, tag: "legacy".into() }));
    t.trade.order(msell(B, 100, "limit", Some(205.0), "intraday")).unwrap();
    let second = t.trade.order(msell(B, 100, "limit", Some(205.0), "intraday")).unwrap_err();
    assert_eq!(second.0, axum::http::StatusCode::CONFLICT);
    assert!(second.1.contains("100 already on sell orders"), "{}", second.1);
    t.tick(B, 10, 5, 0, 206.0).await;
    assert_eq!(paper_qty(&t, B, tradoor_brokers::Product::Intraday), 0, "flat, not short");
    let cnc = t.trade.order(msell(B, 1, "market", None, "cnc")).unwrap_err();
    assert_eq!(cnc.0, axum::http::StatusCode::CONFLICT);
}

/// F4 (High-1): an MTF stop raised before the open, then the open: one stop
/// order, changed in place, and the position stays.
#[tokio::test]
async fn an_mtf_stop_raised_before_the_open_keeps_the_position() {
    let mut t = T::new(settings(Mode::Auto)).await;
    mtf_before_tuesday_open(&mut t).await;
    let p = t.position(A);
    let (id, qty) = (p["id"].as_str().unwrap().to_string(), p["qty"].as_u64().unwrap() as u32);
    assert_eq!(stops_of(&t, A), [(tradoor_brokers::Product::Mtf, qty, 99.0)], "placed again after the close");
    t.trade.set_stop(&id, 100.0, false).unwrap();
    assert_eq!(stops_of(&t, A), [(tradoor_brokers::Product::Mtf, qty, 100.0)], "changed, not a second order");
    t.tick(A, 9, 15, 5, 103.0).await;
    let p = t.position(A);
    assert_eq!((p["status"].clone(), p["exitReason"].clone()), (json!("open"), Value::Null), "{p}");
    assert_eq!(stops_of(&t, A), [(tradoor_brokers::Product::Mtf, qty, 100.0)]);
}

/// F4b (High-1, Low-3): the kill switch before the open keeps an MTF position
/// with one stop for every share (a working trim dropped first), and keeps it
/// through the open; stop raises still work after the kill.
#[tokio::test]
async fn the_kill_switch_before_the_open_keeps_an_mtf_position_with_one_stop() {
    let mut t = T::new(settings(Mode::Auto)).await;
    mtf_before_tuesday_open(&mut t).await;
    let p = t.position(A);
    let (id, qty) = (p["id"].as_str().unwrap().to_string(), p["qty"].as_u64().unwrap() as u32);
    // A trim working (as after a carry over the risk cap).
    t.trade.with(|i| i.st.positions.iter_mut().find(|p| p.p.market == A).unwrap().p.partial = Some(tradoor_engine::position::PendingPartial { qty: 100, limit: 110.0 }));
    t.trade.kill();
    assert_eq!(stops_of(&t, A), [(tradoor_brokers::Product::Mtf, qty, 99.0)], "every share");
    t.tick(A, 9, 15, 5, 103.0).await;
    let p = t.position(A);
    assert_eq!((p["status"].clone(), p["qty"].clone()), (json!("open"), json!(qty)), "{p}");
    assert_eq!(stops_of(&t, A).len(), 1);
    t.trade.set_stop(&id, 100.0, false).unwrap();
    assert_eq!(stops_of(&t, A), [(tradoor_brokers::Product::Mtf, qty, 100.0)]);
}

/// High-1: a stop refused because the shares are on another sell order (an
/// orphan stop) is reconciled, never an exit.
#[tokio::test]
async fn a_stop_refused_for_shares_on_sell_orders_is_reconciled_not_an_exit() {
    let mut t = T::new(settings(Mode::Auto)).await;
    mtf_before_tuesday_open(&mut t).await;
    let p = t.position(A);
    let (id, qty) = (p["id"].as_str().unwrap().to_string(), p["qty"].as_u64().unwrap() as u32);
    // The stop is lost to us, and an orphan holds every share at the broker.
    t.trade.with(|i| {
        i.st.orders.clear();
        for o in i.broker.open_orders() {
            let _ = i.broker.cancel_order(&o.id);
        }
        i.broker.place_order(tradoor_brokers::OrderRequest { market: A.into(), side: tradoor_brokers::Side::Sell, qty, kind: tradoor_brokers::OrderKind::Sl, product: tradoor_brokers::Product::Mtf, price: Some(98.0), trigger: Some(98.5), tag: "orphan".into() })
    });
    t.trade.set_stop(&id, 100.0, false).unwrap();
    assert_eq!(t.position(A)["status"], "open");
    assert_eq!(stops_of(&t, A), [(tradoor_brokers::Product::Mtf, qty, 100.0)]);
    t.trade.flush().await;
    assert!(t.journal(MON.add_days(1)).iter().any(|l| l["type"] == "stopReconciled" && l["placed"] == qty));
}

/// F5 (Medium-1): a ticket confirmed after the price fell under its stop is refused.
#[tokio::test]
async fn a_stale_ticket_below_its_stop_is_refused() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    let tk = t.trade.tickets_view()[0].clone();
    t.tick(A, 10, 6, 30, 98.0).await;
    let err = t.trade.confirm(tk["id"].as_str().unwrap(), None).unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::CONFLICT);
    assert!(err.1.contains("at or below the ticket's stop 99.00"), "{}", err.1);
    assert!(t.position(A).is_null());
    assert_eq!(t.trade.with(|i| i.broker.positions_detail().len()), 0);
}

/// Medium-1: a confirm checks the mode (item and day) and PDH + maxAbovePdhPct
/// again, and sizes at the price now.
#[tokio::test]
async fn a_confirm_checks_the_mode_and_the_price_again() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    let id = t.trade.tickets_view()[0]["id"].as_str().unwrap().to_string();
    // Too far above PDH now: 103.5 → limit 103.65 > 103.
    t.tick(A, 10, 5, 30, 103.5).await;
    let err = t.trade.confirm(&id, None).unwrap_err();
    assert!(err.1.contains("above PDH 100.00 (max 3%)"), "{}", err.1);
    // The item set off after the ticket.
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    let id = t.trade.tickets_view()[0]["id"].as_str().unwrap().to_string();
    t.trade.with(|i| i.plan.items[0].mode = ItemMode::Off);
    assert!(t.trade.confirm(&id, None).unwrap_err().1.starts_with("The mode is Off"));
    // The day's mode set off.
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    let id = t.trade.tickets_view()[0]["id"].as_str().unwrap().to_string();
    t.trade.put_settings(settings(Mode::Off)).unwrap();
    assert!(t.trade.confirm(&id, None).unwrap_err().1.starts_with("The mode is Off"));
    // Sized again at the price now: 101.0 → limit 101.15, stop 99 → 5,000 / 2.15 = 2,325, capped at the ticket's 1,818.
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    let id = t.trade.tickets_view()[0]["id"].as_str().unwrap().to_string();
    t.tick(A, 10, 5, 40, 101.0).await;
    t.trade.confirm(&id, None).unwrap();
    let p = t.position(A);
    assert_eq!((p["qty"].clone(), p["entry"].clone(), p["stop"].clone()), (json!(1818), json!(101.0), json!(99.0)), "{p}");
}

/// F6 (Low-1): after the kill switch, no manual buy today; a sell of what is held still works.
#[tokio::test]
async fn no_manual_buy_after_the_kill_switch() {
    let mut t = T::new(settings(Mode::Auto)).await;
    t.tick(B, 10, 0, 0, 199.0).await;
    t.trade.order(mbuy(B, 10, "market", None, "cnc", None)).unwrap();
    t.trade.kill();
    for o in [mbuy(B, 100, "market", None, "intraday", Some(196.0)), mbuy(B, 10, "market", None, "cnc", None)] {
        let err = t.trade.order(o).unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::CONFLICT);
        assert!(err.1.starts_with("The kill switch is on: no new buys today"), "{}", err.1);
    }
    assert_eq!(t.trade.order(msell(B, 10, "market", None, "cnc")).unwrap()["status"], "filled");
}

/// Medium-3: with the previous trading day's bar missing, the item is blocked
/// with the day named and takes no entry; once the bar is in, it trades.
#[tokio::test]
async fn no_entry_on_stale_daily_bars() {
    let mut t = T::new(settings(Mode::Auto)).await;
    // The bhavcopy has Thursday, not Friday (the trading day before Monday).
    *t.info.last_day.lock().unwrap() = Some(MON.add_days(-4));
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    let a = t.item(A).await;
    assert_eq!(a["state"]["status"], "blocked", "{a}");
    assert_eq!(a["state"]["reason"], "No data for 2026-12-11: no entry until its daily bar is in");
    assert_eq!(a["state"]["pdh"], Value::Null, "never an older day's high");
    assert!(t.position(A).is_null());
    // Friday's bar comes in: read again within a minute, and the next bar signals.
    *t.info.last_day.lock().unwrap() = None;
    t.timer(10, 6, 30).await;
    assert_eq!(t.item(A).await["state"]["pdh"], 100.0);
    t.walk(A, 10 * 60 + 7, 10 * 60 + 10, |_| 101.6).await;
    assert_eq!(t.position(A)["status"], "open", "{}", t.item(A).await);
}

/// Low-2: the owner's carry still needs MTF eligibility.
#[tokio::test]
async fn the_owner_cannot_carry_a_stock_that_is_not_mtf_eligible() {
    let mut t = T::new(settings(Mode::Auto)).await;
    t.info.mtf.lock().unwrap().clear();
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    t.tick(A, 14, 58, 0, 104.5).await;
    t.timer(15, 0, 0).await;
    let id = t.position(A)["id"].as_str().unwrap().to_string();
    let err = t.trade.override_review(&id, true).unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::CONFLICT);
    assert_eq!(err.1, "It cannot be carried: it is not on the MTF list");
    t.trade.override_review(&id, false).unwrap();
    t.timer(15, 15, 0).await;
    assert_eq!(t.position(A)["exitReason"], "squareOff");
}

/// Info (decision): a stop-out at breakeven allows the one re-entry.
#[tokio::test]
async fn a_breakeven_stop_out_allows_the_re_entry() {
    let mut t = T::new(settings(Mode::Auto)).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    let id = t.position(A)["id"].as_str().unwrap().to_string();
    t.tick(A, 10, 6, 0, 103.0).await;
    t.trade.set_stop(&id, 101.6, false).unwrap();
    t.tick(A, 10, 7, 0, 101.5).await;
    let p = t.position(A);
    assert_eq!((p["status"].clone(), p["exitReason"].clone()), (json!("closed"), json!("breakeven")), "{p}");
    t.walk(A, 10 * 60 + 8, 10 * 60 + 15, |_| 101.6).await;
    assert_eq!(t.item(A).await["state"]["entries"], 2, "{}", t.item(A).await);
}

/// Info: MTF interest is a realised cost of the day.
#[tokio::test]
async fn mtf_interest_counts_in_the_daily_figure() {
    let mut t = T::new(settings(Mode::Auto)).await;
    mtf_before_tuesday_open(&mut t).await;
    t.tick(A, 9, 15, 5, 103.0).await;
    assert_eq!(t.trade.risk_view()["dailyRealised"], 0.0);
    t.timer(15, 36, 0).await;
    let realised = t.trade.risk_view()["dailyRealised"].as_f64().unwrap();
    t.trade.flush().await;
    let charged: f64 = t.journal(MON.add_days(1)).iter().filter(|l| l["type"] == "mtfInterest").map(|l| l["charged"].as_f64().unwrap()).sum();
    assert!(charged > 0.0 && (realised + charged).abs() < 0.01, "{realised} {charged}");
    // Each MTF book's share, with its position: the trade journal's per-trade interest.
    let line = t.journal(MON.add_days(1)).into_iter().find(|l| l["type"] == "mtfInterest").unwrap();
    let pos = line["items"][0]["positionId"].as_str().expect("the position holding it").to_string();
    assert!((line["items"][0]["charged"].as_f64().unwrap() - charged).abs() < 1e-9);
    let book = crate::journal::auto::AutoJournal::new(&t.r.dir, None, Arc::new(tradoor_brokers::now_ms)).fresh();
    let rec = book.get(&format!("paper-{pos}")).expect("a record of the carried position");
    assert!((rec.interest - crate::journal::auto::record::money(charged)).abs() < 0.011 && rec.carried && rec.product_path == "MIS→MTF", "{rec:?}");
}

/// Low-5: the state and the paper account are one file; a state lost beside
/// a good paper account is rebuilt from its books (a managed position, with a
/// stop), and no tag of the day is used again.
#[tokio::test]
async fn a_lost_state_is_rebuilt_from_the_paper_books_and_tags_are_never_reused() {
    let mut t = T::new(settings(Mode::Auto)).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    let old = t.position(A);
    t.trade.flush().await;
    let dir = t.trade.store_dir().to_path_buf();
    assert!(!dir.join("state.json").exists() && !dir.join("paper.json").exists());
    let mut book: Value = serde_json::from_slice(&std::fs::read(dir.join("book.json")).unwrap()).unwrap();
    assert!(book["generation"].as_u64().unwrap() > 0);
    // The state part is lost; the paper account is fine.
    book["state"] = json!({});
    std::fs::write(dir.join("book.json"), book.to_string()).unwrap();
    t.trade = T::open_trade(&t.r, t.info.clone());
    let p = t.position(A);
    assert_eq!((p["status"].clone(), p["qty"].clone(), p["entry"].clone(), p["product"].clone()), (json!("open"), old["qty"].clone(), old["entry"].clone(), json!("intraday")), "{p}");
    assert_ne!(p["id"], old["id"], "a new id");
    assert_eq!(stops_of(&t, A), [(tradoor_brokers::Product::Intraday, 1818, 99.0)], "the broker's working stop, adopted: not a second one");
    assert_eq!(p["stop"], 99.0);
    let tags: Vec<String> = t.trade.with(|i| i.broker.orders().into_iter().map(|o| o.request.tag).collect());
    let mut unique = tags.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), tags.len(), "{tags:?}");
    t.trade.flush().await;
    assert!(t.journal(MON).iter().any(|l| l["type"] == "reconciled" && l["adopted"] == old["qty"]));
}

/// Low-5: the older `state.json` + `paper.json` are read once, then replaced by `book.json`.
#[tokio::test]
async fn the_old_two_files_are_read_once_and_replaced() {
    let mut t = T::new(settings(Mode::Auto)).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    let before = t.positions();
    t.trade.flush().await;
    let dir = t.trade.store_dir().to_path_buf();
    let book: Value = serde_json::from_slice(&std::fs::read(dir.join("book.json")).unwrap()).unwrap();
    std::fs::write(dir.join("state.json"), book["state"].to_string()).unwrap();
    std::fs::write(dir.join("paper.json"), book["paper"].to_string()).unwrap();
    std::fs::remove_file(dir.join("book.json")).unwrap();
    t.trade = T::open_trade(&t.r, t.info.clone());
    assert_eq!(t.positions(), before);
    assert_eq!(stops_of(&t, A).len(), 1);
    t.trade.flush().await;
    assert!(dir.join("book.json").exists());
    assert!(!dir.join("state.json").exists() && !dir.join("paper.json").exists());
}

/// High-1: an MTF position's partial goes in after its stop comes down to the
/// rest (the MTF book refuses a sell over held less what is on sell orders).
/// A manual order has no rulebook partial: its plan's half at 207 is one.
#[tokio::test]
async fn an_mtf_partial_sells_after_the_stop_comes_down() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.info.mtf.lock().unwrap().insert(B.into(), Some(4.0));
    t.plan(&[(B, ItemMode::Off, ItemProduct::Auto)]).await;
    t.tick(B, 10, 0, 0, 199.0).await;
    t.trade.order(with_plan(mbuy(B, 100, "market", None, "mtf", Some(196.0)), json!({ "targets": [{ "price": 207, "pct": 50 }], "breakevenAfterTp1": true }))).unwrap();
    let p = t.position(B);
    assert_eq!((p["product"].clone(), p["status"].clone()), (json!("mtf"), json!("open")), "{p}");
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Mtf, 100, 196.0)]);
    t.tick(B, 10, 30, 0, 207.0).await;
    let p = t.position(B);
    assert_eq!((p["qty"].clone(), p["partialDone"].clone(), p["stop"].clone()), (json!(50), json!(true), json!(199.0)), "{p}");
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Mtf, 50, 199.0)]);
}

/// The paper orders whose tag has `part` (`:carry-sell:`, `:carry-buy:`), as they ended.
fn tagged(t: &T, part: &str) -> Vec<tradoor_brokers::OrderState> {
    t.trade.with(|i| i.broker.orders().into_iter().filter(|o| o.request.tag.contains(part)).collect())
}

/// The owner's MTF decision: a carry is a sale of the intraday shares and a
/// buy back as MTF (Dhan cannot convert MIS to MTF), each a market order with
/// the paper account's slippage; one trade throughout, one stop after, and
/// the journal shows it as one MIS→MTF record with the switch's cost.
#[tokio::test]
async fn a_carry_sells_the_intraday_shares_and_buys_them_back_as_mtf() {
    let mut t = T::new(settings(Mode::Auto)).await;
    // 10 bps a market order.
    t.trade.reset_paper_with(None, false, Some(10.0)).unwrap();
    two_positions_to_review(&mut t).await;
    t.timer(15, 0, 0).await;
    let a_id = t.position(A)["id"].as_str().unwrap().to_string();
    let qty = t.position(A)["qty"].as_u64().unwrap() as u32;
    t.timer(15, 15, 0).await;
    let a = t.position(A);
    assert_eq!((a["status"].clone(), a["product"].clone(), a["carried"].clone(), a["qty"].clone()), (json!("open"), json!("mtf"), json!(true), json!(qty)), "{a}");
    // Two filled market orders: the sale at 104.50 − 10 bps, the buy back at 104.50 + 10 bps.
    let (sells, buys) = (tagged(&t, ":carry-sell:"), tagged(&t, ":carry-buy:"));
    assert_eq!((sells.len(), buys.len()), (1, 1));
    let (sell, buy) = (&sells[0], &buys[0]);
    assert_eq!((sell.status, sell.request.side, sell.request.product, sell.request.kind, sell.filled_qty), (OrderStatus::Filled, tradoor_brokers::Side::Sell, tradoor_brokers::Product::Intraday, tradoor_brokers::OrderKind::Market, qty));
    assert_eq!((buy.status, buy.request.side, buy.request.product, buy.request.kind, buy.filled_qty), (OrderStatus::Filled, tradoor_brokers::Side::Buy, tradoor_brokers::Product::Mtf, tradoor_brokers::OrderKind::Market, qty));
    let (sp, bp) = (sell.avg_price.unwrap(), buy.avg_price.unwrap());
    assert_eq!((sp, bp), (104.4, 104.6));
    // The paper books: no intraday shares left in A, the MTF book holds them at the buy back's price.
    let books = t.trade.with(|i| i.broker.positions_detail());
    assert!(books.iter().all(|b| b.market != A || b.product != tradoor_brokers::Product::Intraday || b.qty == 0), "{books:?}");
    let mtf = books.iter().find(|b| b.market == A && b.product == tradoor_brokers::Product::Mtf).unwrap();
    assert_eq!((mtf.qty, mtf.avg_price), (qty as i64, 104.6));
    // One broker-side stop, for the MTF shares at the carry day's low.
    assert_eq!(stops_of(&t, A), [(tradoor_brokers::Product::Mtf, qty, 99.0)]);
    // The switch's cost is in the trade's P&L (entry kept): 0.20 × qty, realised today.
    let (entry, realised) = t.trade.with(|i| {
        let p = &i.st.positions.iter().find(|p| p.p.id == a_id).unwrap().p;
        (p.entry, p.realised)
    });
    assert!(entry < sp && (realised + 0.2 * qty as f64).abs() < 0.01, "realised {realised}");
    t.trade.flush().await;
    let lines = t.journal(MON);
    let carry = lines.iter().find(|l| l["type"] == "carry").unwrap();
    assert_eq!((carry["sold"].clone(), carry["sellPrice"].clone(), carry["buyPrice"].clone(), carry["trimQty"].clone()), (json!(qty), json!(104.4), json!(104.6), json!(0)), "{carry}");
    assert!((carry["switchCost"].as_f64().unwrap() - 0.2 * qty as f64).abs() < 0.01);
    // Not journalled as unmanaged fills: the journal would count them twice.
    assert!(!lines.iter().any(|l| l["type"] == "paperFill" && l["market"] == A), "no paperFill for the switch");
    // Out the next morning at 106: the trade's P&L is the account's.
    t.timer(15, 36, 0).await;
    t.day = MON.add_days(1);
    t.timer(9, 0, 0).await;
    t.tick(A, 9, 15, 5, 106.0).await;
    t.trade.exit(&a_id, None).unwrap();
    t.tick(A, 9, 16, 5, 106.0).await;
    let a = t.position(A);
    assert_eq!(a["status"], "closed", "{a}");
    t.trade.flush().await;
    // The journal: one MIS→MTF trade, both legs among its fills, the switch's cost told.
    let j = crate::journal::auto::AutoJournal::new(&t.r.dir, None, Arc::new(|| ms(MON.add_days(1), 16, 0, 0)));
    let book = j.build();
    let ours: Vec<_> = book.records.iter().filter(|r| r.market == A).collect();
    assert_eq!(ours.len(), 1, "{:?}", ours.iter().map(|r| r.id.clone()).collect::<Vec<_>>());
    let rec = ours[0];
    assert_eq!((rec.id.clone(), rec.product.as_str(), rec.product_path.as_str(), rec.status.as_str(), rec.carried), (format!("paper-{a_id}"), "mis-mtf", "MIS→MTF", "closed", true));
    let c = rec.carry.as_ref().unwrap();
    assert_eq!((c.sold, c.sell_price, c.buy_price), (Some(qty as f64), Some(104.4), Some(104.6)));
    assert!((c.switch_cost.unwrap() - 0.2 * qty as f64).abs() < 0.01);
    let roles: Vec<&str> = rec.fills.iter().map(|f| f.role.as_str()).collect();
    assert_eq!(roles, ["entry", "carry-sell", "carry-buy", "exit"]);
    assert!(rec.timeline.iter().any(|m| m.kind == "carry" && m.text.starts_with("Carried MIS→MTF: sold")), "{:?}", rec.timeline);
    // Gross P&L: (106 − entry − slip of the exit) × qty less the switch: as the position closed it.
    let pos_pnl = t.journal(MON.add_days(1)).iter().find(|l| l["type"] == "closed" && l["positionId"] == a_id.as_str()).unwrap()["pnl"].as_f64().unwrap();
    assert_eq!(rec.pnl_gross, Some(pos_pnl));
    assert!(rec.charges.total > 0.0 && rec.pnl_net.unwrap() < pos_pnl);
    // The night's MTF interest, charged by the paper broker at the morning's sale
    // (not at a close), is journalled with the position and in the record's net (the replay's bug).
    let interest: Vec<Value> = t.journal(MON.add_days(1)).into_iter().filter(|l| l["type"] == "mtfInterest").collect();
    assert_eq!(interest.len(), 1, "{interest:?}");
    assert_eq!(interest[0]["items"][0]["positionId"], a_id.as_str());
    let charged = interest[0]["charged"].as_f64().unwrap();
    assert!(charged > 0.0);
    assert!((rec.interest - charged).abs() < 0.01, "{} vs {charged}", rec.interest);
    assert_eq!(rec.pnl_net, Some(crate::journal::auto::record::money(pos_pnl - rec.charges.total - rec.interest)));
}

/// The owner's MTF decision: a swing item enters as MTF straight away when it
/// is MTF-eligible (sized at its MTF leverage, never reviewed), and as MIS when
/// it is not, never carried: squared off at 15:15.
#[tokio::test]
async fn a_swing_item_enters_as_mtf_when_eligible_and_as_mis_when_not() {
    let mut t = T::new(settings(Mode::Auto)).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Swing), (B, ItemMode::Inherit, ItemProduct::Swing)]).await;
    t.tick(NIFTY, 9, 16, 0, 20_100.0).await;
    t.breakout_a().await;
    let a = t.position(A);
    assert_eq!((a["status"].clone(), a["product"].clone()), (json!("open"), json!("mtf")), "{a}");
    let qty = a["qty"].as_u64().unwrap() as i64;
    let books = t.trade.with(|i| i.broker.positions_detail());
    let book = books.iter().find(|b| b.market == A).unwrap();
    assert_eq!((book.product, book.qty), (tradoor_brokers::Product::Mtf, qty));
    // Margin at the MTF list's 4×.
    assert!((book.margin - qty as f64 * book.avg_price / 4.0).abs() < 0.01, "{book:?}");
    assert_eq!(stops_of(&t, A).len(), 1);
    assert_eq!(stops_of(&t, A)[0].0, tradoor_brokers::Product::Mtf);
    // B is not on the MTF list: MIS.
    t.tick(B, 10, 6, 0, 199.0).await;
    t.tick(B, 10, 9, 30, 202.0).await;
    t.tick(B, 10, 10, 5, 202.1).await;
    assert_eq!(t.position(B)["product"], "intraday");
    t.tick(A, 14, 58, 0, 104.5).await;
    t.tick(B, 14, 58, 0, 206.0).await;
    t.tick(NIFTY, 14, 58, 0, 20_150.0).await;
    t.timer(15, 0, 0).await;
    let rows = t.trade.review_view();
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 1, "only the MIS position is reviewed: {rows:?}");
    assert_eq!((rows[0]["market"].clone(), rows[0]["carry"].clone(), rows[0]["checks"]["mtf"].clone()), (json!(B), json!(false), json!(false)));
    t.timer(15, 15, 0).await;
    assert_eq!((t.position(B)["status"].clone(), t.position(B)["exitReason"].clone()), (json!("closed"), json!("squareOff")));
    assert_eq!((t.position(A)["status"].clone(), t.position(A)["product"].clone()), (json!("open"), json!("mtf")));
    assert!(tagged(&t, ":carry-").is_empty(), "nothing to switch");
    t.trade.flush().await;
    let lines = t.journal(MON);
    assert!(lines.iter().any(|l| l["type"] == "entryOrder" && l["market"] == A && l["product"] == "mtf" && l["origin"] == "auto"));
    assert!(lines.iter().any(|l| l["type"] == "entryOrder" && l["market"] == B && l["product"] == "intraday"));
}

/// A swing ticket is an MTF ticket; the MTF cap blocks an MTF entry that would pass it.
#[tokio::test]
async fn a_swing_ticket_is_mtf_and_the_mtf_cap_blocks() {
    let mut t = T::new(Settings { mtf_max_capital_x: 0.1, ..settings(Mode::Confirm) }).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Swing)]).await;
    t.breakout_a().await;
    // 0.1 × 10L = 1L of MTF at most; the ticket's ~5,000 shares at 101.70 would pass it.
    assert!(t.trade.tickets_view().as_array().unwrap().is_empty());
    let it = t.item(A).await;
    assert_eq!(it["state"]["status"], "blocked");
    assert!(it["state"]["reason"].as_str().unwrap().contains("MTF value would pass 0.1× capital"), "{it}");
    t.trade.put_settings(settings(Mode::Confirm)).unwrap();
    t.trade.with(|i| i.st.items.clear());
    t.tick(A, 10, 9, 30, 101.7).await;
    t.tick(A, 10, 10, 5, 101.8).await;
    let tk = t.trade.tickets_view()[0].clone();
    assert_eq!(tk["product"], "mtf", "{tk}");
    let id = tk["id"].as_str().unwrap().to_string();
    t.trade.confirm(&id, None).unwrap();
    t.tick(A, 10, 10, 30, 101.8).await;
    assert_eq!(t.position(A)["product"], "mtf");
}

/// A carry that can no longer be done at 15:15 (margin, or off the MTF list)
/// squares off, journalled `carryFailed`; nothing is sold to be bought back.
#[tokio::test]
async fn a_carry_without_the_margin_or_eligibility_squares_off() {
    for case in ["margin", "eligibility"] {
        let mut t = T::new(settings(Mode::Auto)).await;
        // 2L in the paper account: at 1× the buy back of A's ~1.9L cannot be had after B's margin.
        t.trade.reset_paper(Some(200_000.0), false).unwrap();
        two_positions_to_review(&mut t).await;
        t.timer(15, 0, 0).await;
        assert_eq!(t.trade.review_view().as_array().unwrap().iter().find(|r| r["market"] == A).unwrap()["carry"], true, "{case}");
        t.trade.with(|i| i.daily.get_mut(A).unwrap().mtf = if case == "margin" { Some(Some(1.0)) } else { None });
        t.timer(15, 15, 0).await;
        t.tick(A, 15, 15, 30, 104.5).await;
        let a = t.position(A);
        assert_eq!((a["status"].clone(), a["exitReason"].clone(), a["product"].clone()), (json!("closed"), json!("squareOff"), json!("intraday")), "{case}: {a}");
        assert!(tagged(&t, ":carry-").is_empty(), "{case}");
        t.trade.flush().await;
        let failed = t.journal(MON).into_iter().find(|l| l["type"] == "carryFailed").unwrap();
        let why = failed["reason"].as_str().unwrap().to_string();
        assert!(if case == "margin" { why.contains("MTF margin") } else { why.contains("Not MTF-eligible") }, "{case}: {why}");
    }
}

/// The replay's bug: a manual MTF buy of a stock not in the plan took the paper
/// account's default MTF leverage (4×), not the MTF list's, so its margin and
/// its interest were off; and its stop was journalled as the 1% floor's.
#[tokio::test]
async fn a_manual_mtf_buy_off_the_plan_uses_the_mtf_lists_leverage_and_its_own_stop() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.info.mtf.lock().unwrap().insert(B.into(), Some(2.0));
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.tick(B, 10, 0, 0, 200.0).await;
    t.trade.order(mbuy(B, 100, "market", None, "mtf", Some(195.0))).unwrap();
    let books = t.trade.with(|i| i.broker.positions_detail());
    let b = books.iter().find(|b| b.market == B).unwrap();
    assert_eq!(b.product, tradoor_brokers::Product::Mtf);
    assert!((b.margin - 100.0 * b.avg_price / 2.0).abs() < 0.01, "{b:?}");
    t.trade.flush().await;
    let order = t.journal(MON).into_iter().find(|l| l["type"] == "entryOrder" && l["market"] == B).unwrap();
    assert_eq!(order["stopBasis"], "manual", "{order}");
}

/// The chart's order ticket on paper (docs/brokers/order-fields.md): a
/// bracketed buy (stop and target) is a managed position that sells itself at
/// the target; working orders are listed, moved and cancelled; IOC cancels
/// what does not fill at once; a tag twice is one order; AMO is refused.
#[tokio::test]
async fn the_chart_ticket_places_moves_and_cancels_paper_orders() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 199.0).await;
    // What the ticket asks first: the tick, the price, MTF, what a sell may close.
    let i = t.trade.instrument_view(A);
    assert_eq!((i["tick"].clone(), i["mtf"].clone(), i["open"].clone(), i["sellable"]["cnc"].clone()), (json!(0.05), json!({ "eligible": true, "leverage": 4.0 }), json!(true), json!(0)), "{i}");
    assert_eq!(t.trade.instrument_view(B)["last"], 199.0);
    // A limit buy under the price with a stop and a target, tagged: working.
    let ticket = |tag: &str| ManualOrder { tag: Some(tag.into()), target: Some(206.0), validity: Some("day".into()), ..mbuy(B, 100, "limit", Some(198.0), "intraday", Some(196.0)) };
    let o = t.trade.order(ticket("st-1")).unwrap();
    assert_eq!(o["status"], "open", "{o}");
    let id = o["orderId"].as_str().unwrap().to_string();
    // The same tag again: the same order, not a second one.
    let again = t.trade.order(ticket("st-1")).unwrap();
    assert_eq!((again["orderId"].clone(), again["repeat"].clone()), (json!(id), json!(true)));
    let list = t.trade.orders_view();
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
    let row = &list[0];
    assert_eq!((row["side"].clone(), row["kind"].clone(), row["price"].clone(), row["role"].clone(), row["stop"].clone(), row["target"].clone()), (json!("buy"), json!("limit"), json!(198.0), json!("entry"), json!(196.0), json!(206.0)));
    // Dragged on the chart: the entry moves; past its target or with too much risk, refused.
    assert_eq!(t.trade.modify_order(&id, Some(207.0), None).unwrap_err().0, axum::http::StatusCode::CONFLICT);
    t.trade.modify_order(&id, Some(198.52), None).unwrap();
    assert_eq!(t.trade.orders_view()[0]["price"], 198.5, "on a tick");
    // Filled when the price comes down: a managed position with its stop at the broker and the target held.
    t.tick(B, 10, 1, 0, 198.4).await;
    let p = t.position(B);
    assert_eq!((p["status"].clone(), p["stop"].clone(), p["target"].clone()), (json!("open"), json!(196.0), json!(206.0)), "{p}");
    let pid = p["id"].as_str().unwrap().to_string();
    let stops: Vec<Value> = t.trade.orders_view().as_array().unwrap().iter().filter(|o| o["role"] == "stop").cloned().collect();
    assert_eq!(stops.len(), 1);
    // A stop order is not cancelled or moved as an order: its position's stop is.
    let sid = stops[0]["id"].as_str().unwrap();
    assert_eq!(t.trade.cancel_order(sid).unwrap_err().0, axum::http::StatusCode::CONFLICT);
    assert_eq!(t.trade.modify_order(sid, None, Some(197.0)).unwrap_err().0, axum::http::StatusCode::CONFLICT);
    // The target line dragged: moved; under the price refused.
    assert_eq!(t.trade.set_target(&pid, Some(198.0)).unwrap_err().0, axum::http::StatusCode::CONFLICT);
    t.trade.set_target(&pid, Some(205.0)).unwrap();
    // Reached: the whole position is sold.
    t.tick(B, 10, 2, 0, 205.2).await;
    t.tick(B, 10, 2, 30, 205.3).await;
    let p = t.position(B);
    assert_eq!((p["status"].clone(), p["exitReason"].clone()), (json!("closed"), json!("target")), "{p}");
    assert!(t.trade.orders_view().as_array().unwrap().is_empty(), "the stop went with it");

    // A plain CNC limit far under the price: cancelled from the chart's ×.
    let o = t.trade.order(mbuy(B, 5, "limit", Some(150.0), "cnc", None)).unwrap();
    let id = o["orderId"].as_str().unwrap().to_string();
    t.trade.modify_order(&id, Some(151.0), None).unwrap();
    t.trade.cancel_order(&id).unwrap();
    assert_eq!(t.trade.cancel_order(&id).unwrap_err().0, axum::http::StatusCode::NOT_FOUND);
    // IOC: not marketable, cancelled at once; marketable, filled.
    let o = t.trade.order(ManualOrder { validity: Some("ioc".into()), ..mbuy(B, 5, "limit", Some(150.0), "cnc", None) }).unwrap();
    assert_eq!((o["status"].clone(), o["message"].clone()), (json!("cancelled"), json!("IOC: not filled at once, so cancelled")));
    let o = t.trade.order(ManualOrder { validity: Some("ioc".into()), ..mbuy(B, 5, "limit", Some(210.0), "cnc", None) }).unwrap();
    assert_eq!(o["status"], "filled");
    // An IOC managed entry that does not fill: its position never opens.
    let o = t.trade.order(ManualOrder { validity: Some("ioc".into()), ..mbuy(B, 10, "limit", Some(190.0), "intraday", Some(185.0)) }).unwrap();
    assert_eq!(o["status"], "cancelled");
    assert!(t.trade.with(|i| i.st.pending.is_empty()));
    // Refused: AMO, IOC on a stop order, a target without a stop or on a sell, disclosed over qty.
    for (bad, why) in [
        (ManualOrder { amo: true, ..mbuy(B, 5, "limit", Some(150.0), "cnc", None) }, "After-market"),
        (ManualOrder { validity: Some("ioc".into()), trigger: Some(201.0), ..mbuy(B, 5, "slm", None, "cnc", None) }, "IOC"),
        (ManualOrder { target: Some(210.0), ..mbuy(B, 5, "limit", Some(198.0), "cnc", None) }, "a target goes with a stop"),
        (ManualOrder { target: Some(190.0), ..mbuy(B, 5, "limit", Some(198.0), "intraday", Some(195.0)) }, "above the entry"),
        (ManualOrder { disclosed_qty: Some(10), ..mbuy(B, 5, "limit", Some(198.0), "cnc", None) }, "disclosed"),
        (ManualOrder { tag: Some("has spaces!".into()), ..mbuy(B, 5, "limit", Some(198.0), "cnc", None) }, "tag"),
    ] {
        let e = t.trade.order(bad).unwrap_err();
        assert_eq!(e.0, axum::http::StatusCode::BAD_REQUEST, "{}", e.1);
        assert!(e.1.contains(why), "{} ≠ {why}", e.1);
    }
    t.trade.flush().await;
    assert!(t.journal(MON).iter().any(|l| l["type"] == "paperCancel" && l["ioc"] == true));
    assert!(t.journal(MON).iter().any(|l| l["type"] == "exit" && l["reason"] == "target"));
}

// ---------------------------------------------------------------- exit plans (docs/design/exit-plans.md)

fn with_plan(mut o: ManualOrder, plan: Value) -> ManualOrder {
    o.exit_plan = Some(serde_json::from_value(plan).unwrap());
    o
}

/// Every working sell of a market and product, against what is held: never more.
fn sells_within_held(t: &T, m: &str, product: tradoor_brokers::Product) -> (u32, i64) {
    let selling = t
        .trade
        .with(|i| i.broker.open_orders().into_iter().filter(|o| o.request.market == m && o.request.product == product && o.request.side == tradoor_brokers::Side::Sell).map(|o| o.request.qty).sum());
    (selling, paper_qty(t, m, product))
}

/// B bought at 199 with a stop at 196 (R 3): targets at 1.5R (203.50) and 3R
/// (208.00), a third of 90 each, breakeven after the first. Each target sells
/// what it should, the stop follows the shares left on every fill, the plan
/// survives a restart and the journal has every step.
#[tokio::test]
async fn an_exit_plan_sells_in_tranches_resizes_the_stop_and_survives_a_restart() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.plan(&[(B, ItemMode::Off, ItemProduct::Auto)]).await;
    t.tick(B, 10, 0, 0, 199.0).await;
    let spec = json!({ "targets": [{ "r": 1.5, "pct": 100.0 / 3.0 }, { "r": 3, "pct": 100.0 / 3.0 }], "breakevenAfterTp1": true });
    let o = t.trade.order(with_plan(mbuy(B, 90, "market", None, "intraday", Some(196.0)), spec)).unwrap();
    assert_eq!(o["status"], "filled");
    let plan = &o["exitPlan"];
    assert_eq!(
        plan["targets"].as_array().unwrap().iter().map(|x| (x["price"].as_f64().unwrap(), x["qty"].as_u64().unwrap(), x["rewardRs"].as_f64().unwrap())).collect::<Vec<_>>(),
        [(203.5, 30, 135.0), (208.0, 30, 270.0)]
    );
    assert_eq!(o["warnings"], json!(["33.33% of the position has no target and no trail: it stays on the stop until the square-off"]));
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 90, 196.0)]);
    // The rulebook's +4% partial does not apply to a planned position.
    t.tick(B, 10, 5, 0, 203.0).await;
    assert_eq!(t.position(B)["qty"], 90);
    // Target 1: 30 sold, the stop to breakeven for the 60 left.
    t.tick(B, 10, 6, 0, 203.5).await;
    let p = t.position(B);
    assert_eq!((p["qty"].clone(), p["stop"].clone(), p["partialDone"].clone()), (json!(60), json!(199.0), json!(true)), "{p}");
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 60, 199.0)]);
    assert_eq!(p["exitPlan"]["targets"][0]["status"], "done");
    assert_eq!((p["exitPlan"]["stopQty"].clone(), p["exitPlan"]["heldQty"].clone(), p["exitPlan"]["trailQty"].clone()), (json!(60), json!(60), json!(30)));
    // A restart in between: the plan comes back from book.json and goes on.
    t.trade.flush().await;
    let before = t.positions();
    t.trade = T::open_trade(&t.r, t.info.clone());
    t.trade.refresh_daily().await;
    assert_eq!(t.positions(), before);
    t.tick(B, 10, 12, 0, 208.2).await;
    let p = t.position(B);
    assert_eq!(p["qty"], 30, "{p}");
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 30, 199.0)]);
    assert_eq!(p["exitPlan"]["targets"].as_array().unwrap().iter().map(|x| x["status"].clone()).collect::<Vec<_>>(), [json!("done"), json!("done")]);
    // The rest at breakeven.
    t.tick(B, 10, 20, 0, 198.9).await;
    let p = t.position(B);
    assert_eq!((p["status"].clone(), p["exitReason"].clone()), (json!("closed"), json!("breakeven")), "{p}");
    assert_eq!(paper_qty(&t, B, tradoor_brokers::Product::Intraday), 0);
    t.trade.flush().await;
    let j = t.journal(MON);
    let kinds = |k: &str| j.iter().filter(|l| l["type"] == k).count();
    assert_eq!((kinds("planSet"), kinds("tranche"), kinds("trancheFilled")), (1, 2, 2));
    assert!(j.iter().any(|l| l["type"] == "stopMove" && l["why"] == "breakeven" && l["to"] == 199.0));
    assert!(j.iter().any(|l| l["type"] == "trancheFilled" && l["target"] == 2 && l["qty"] == 30 && l["left"] == 30));
    // The trade journal names each sale: target 1, target 2, then the (breakeven) stop.
    let book = crate::journal::auto::AutoJournal::new(&t.r.dir, None, Arc::new(tradoor_brokers::now_ms)).fresh();
    let rec = book.records.iter().find(|r| r.market == B).unwrap();
    assert_eq!(rec.partials.iter().map(|l| l.reason.as_str()).collect::<Vec<_>>(), ["Target 1", "Target 2"]);
    assert_eq!(rec.exit_reason.as_deref(), Some("breakeven"));
    assert!(rec.timeline.iter().any(|n| n.text.starts_with("Exit plan: 30 at")), "{:?}", rec.timeline);
}

/// No plan: the order's answer and the position are as they were.
#[tokio::test]
async fn an_order_without_a_plan_answers_as_before() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.plan(&[(B, ItemMode::Off, ItemProduct::Auto)]).await;
    t.tick(B, 10, 0, 0, 199.0).await;
    let o = t.trade.order(mbuy(B, 90, "market", None, "intraday", Some(196.0))).unwrap();
    assert_eq!(keys(&o), sorted(&["ok", "orderId", "status", "positionId", "message"]));
    assert!(t.position(B).get("exitPlan").is_none());
    // The body without `exitPlan` reads as before.
    let body: ManualOrder = serde_json::from_value(json!({ "market": B, "side": "buy", "qty": 1, "kind": "market", "product": "intraday", "stop": 196.0 })).unwrap();
    assert!(body.exit_plan.is_none());
}

#[tokio::test]
async fn exit_plans_are_checked_in_plain_english() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.plan(&[(B, ItemMode::Off, ItemProduct::Auto)]).await;
    t.tick(B, 10, 0, 0, 199.0).await;
    let refused = |o: ManualOrder| {
        let e = t.trade.order(o).unwrap_err();
        assert_eq!(e.0, axum::http::StatusCode::BAD_REQUEST);
        e.1
    };
    let buy = || mbuy(B, 90, "market", None, "intraday", Some(196.0));
    assert_eq!(refused(with_plan(buy(), json!({ "targets": [{ "price": 205, "pct": 60 }, { "price": 210, "pct": 60 }] }))), "Targets add up to 120% — max 100%");
    assert_eq!(refused(with_plan(buy(), json!({ "targets": [{ "price": 195, "pct": 50 }] }))), "Target 1 (195.00) must be above the entry (199.00) for a buy");
    assert_eq!(refused(with_plan(buy(), json!({ "timeExit": { "at": "15:20" } }))), "The time exit (15:20) must be before the 15:15 square-off for an intraday position");
    assert_eq!(refused(with_plan(buy(), json!({ "preset": "allAtTarget" }))), "All at target needs a target price");
    assert_eq!(refused(with_plan(mbuy(B, 90, "market", None, "cnc", None), json!({ "preset": "thirds" }))), "An exit plan goes with an intraday or MTF buy that has a stop");
    // Nothing was placed or journalled for them.
    assert!(t.position(B).is_null());
    assert_eq!(t.paper_orders_open(), 0);
}

#[tokio::test]
async fn a_time_exit_closes_at_its_time() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.plan(&[(B, ItemMode::Off, ItemProduct::Auto)]).await;
    t.tick(B, 10, 0, 0, 199.0).await;
    let o = t.trade.order(with_plan(mbuy(B, 50, "market", None, "intraday", Some(196.0)), json!({ "targets": [{ "price": 230, "pct": 100 }], "timeExit": { "at": "11:00" } }))).unwrap();
    assert_eq!(o["exitPlan"]["targets"][0]["qty"], 50);
    t.tick(B, 10, 59, 0, 201.0).await;
    t.timer(10, 59, 59).await;
    assert_eq!(t.position(B)["status"], "open");
    t.timer(11, 0, 0).await;
    let p = t.position(B);
    assert_eq!((p["status"].clone(), p["exitReason"].clone()), (json!("closed"), json!("timeExit")), "{p}");
    assert_eq!(paper_qty(&t, B, tradoor_brokers::Product::Intraday), 0);
}

/// "All at target" is the ticket's own `target`, run exactly as one: the
/// same answer, positions and journal as an order sent with `target` alone
/// (a limit entry working first, no partial at the rulebook's +4% on the way
/// (206.6), all 50 sold at the target).
#[tokio::test]
async fn all_at_target_is_the_ticket_s_target_byte_for_byte() {
    async fn run(o: ManualOrder) -> (Value, Vec<Value>, Vec<Value>, Value) {
        let mut t = T::new(settings(Mode::Confirm)).await;
        t.plan(&[(B, ItemMode::Off, ItemProduct::Auto)]).await;
        t.tick(B, 10, 0, 0, 199.0).await;
        let answer = t.trade.order(o).unwrap();
        let pending = t.trade.orders_view();
        t.tick(B, 10, 1, 0, 198.4).await;
        t.tick(B, 10, 2, 0, 206.6).await;
        t.tick(B, 10, 3, 0, 210.2).await;
        t.trade.flush().await;
        (answer, t.positions(), t.journal(MON), pending)
    }
    let limit = || mbuy(B, 50, "limit", Some(198.5), "intraday", Some(196.0));
    let plain = run(ManualOrder { target: Some(210.0), ..limit() }).await;
    let preset = run(with_plan(limit(), json!({ "preset": "allAtTarget", "target": 210 }))).await;
    assert_eq!(preset, plain);
    // The order's target can be the preset's price too.
    let preset2 = run(with_plan(ManualOrder { target: Some(210.0), ..limit() }, json!({ "preset": "allAtTarget" }))).await;
    assert_eq!(preset2, plain);
    let p = plain.1.iter().find(|p| p["market"] == B).unwrap();
    assert_eq!((p["status"].clone(), p["exitReason"].clone(), p["target"].clone(), p["partialDone"].clone(), p["qty"].clone()), (json!("closed"), json!("target"), json!(210.0), json!(false), json!(50)), "{p}");
    assert!(p.get("exitPlan").is_none());
    let j = &plain.2;
    assert!(!j.iter().any(|l| l["type"] == "partial"), "no rulebook partial");
    assert_eq!(j.iter().filter(|l| l["type"] == "fill" && l["role"] == "exit").map(|l| l["qty"].clone()).collect::<Vec<_>>(), [json!(50)]);
}

#[tokio::test]
async fn a_target_and_an_exit_plan_are_not_sent_together() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.plan(&[(B, ItemMode::Off, ItemProduct::Auto)]).await;
    t.tick(B, 10, 0, 0, 199.0).await;
    let both = ManualOrder { target: Some(210.0), ..mbuy(B, 90, "market", None, "intraday", Some(196.0)) };
    let e = t.trade.order(with_plan(both.clone(), json!({ "preset": "thirds" }))).unwrap_err();
    assert_eq!((e.0, e.1.as_str()), (axum::http::StatusCode::BAD_REQUEST, "Send a target or an exit plan, not both: the plan's targets replace the ticket's target"));
    let e = t.trade.order(with_plan(both.clone(), json!({ "preset": "allAtTarget", "target": 220 }))).unwrap_err();
    assert_eq!(e.1, "Two different targets: send the target once");
    let e = t.trade.order(with_plan(both.clone(), json!({ "preset": "allAtTarget", "targets": [{ "price": 205, "pct": 50 }] }))).unwrap_err();
    assert_eq!(e.1, "All at target is one target: for more targets, use a custom plan");
    assert!(t.position(B).is_null());
    // With a trail beside it: a plan of one 100% target at the order's target.
    let o = t.trade.order(with_plan(both, json!({ "preset": "allAtTarget", "trail": { "kind": "pct", "value": 1 } }))).unwrap();
    let plan = &o["exitPlan"];
    assert_eq!((plan["targets"][0]["price"].clone(), plan["targets"][0]["qty"].clone(), plan["targets"][0]["pct"].clone()), (json!(210.0), json!(90), json!(100.0)), "{o}");
    let p = t.position(B);
    assert_eq!((p["target"].clone(), p["exitPlan"]["trail"]["kind"].clone()), (Value::Null, json!("pct")), "{p}");
    t.trade.exit(p["id"].as_str().unwrap(), None).unwrap();
    // A planned position takes no single target afterwards.
    let o = t.trade.order(with_plan(mbuy(B, 90, "market", None, "intraday", Some(196.0)), json!({ "preset": "thirds" }))).unwrap();
    let e = t.trade.set_target(o["positionId"].as_str().unwrap(), Some(230.0)).unwrap_err();
    assert_eq!((e.0, e.1.as_str()), (axum::http::StatusCode::CONFLICT, "This position has an exit plan: its targets come from the plan"));
}

/// A rupee trail from the best price, up only; out at it.
#[tokio::test]
async fn a_points_trail_moves_the_one_stop_up_only() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.plan(&[(B, ItemMode::Off, ItemProduct::Auto)]).await;
    t.tick(B, 10, 0, 0, 199.0).await;
    t.trade.order(with_plan(mbuy(B, 100, "market", None, "intraday", Some(196.0)), json!({ "trail": { "kind": "points", "value": 2, "activation": 202 } }))).unwrap();
    t.tick(B, 10, 1, 0, 201.0).await;
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 100, 196.0)], "not yet active");
    t.tick(B, 10, 2, 0, 205.0).await;
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 100, 203.0)]);
    t.tick(B, 10, 3, 0, 204.0).await;
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 100, 203.0)]);
    assert_eq!(t.position(B)["exitPlan"]["trailLevel"], 203.0);
    t.tick(B, 10, 4, 0, 202.9).await;
    let p = t.position(B);
    assert_eq!((p["status"].clone(), p["exitReason"].clone()), (json!("closed"), json!("trail")), "{p}");
    t.trade.flush().await;
    assert!(t.journal(MON).iter().any(|l| l["type"] == "stopMove" && l["why"] == "trail" && l["to"] == 203.0));
}

/// Reduce-only is ours: with 30 of 100 shares already on a stray sell, a
/// target and the stop together never cover more than is held, and the
/// intraday book (which the paper broker would let go short) never does.
#[tokio::test]
async fn targets_and_the_stop_never_sell_more_than_is_held() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.plan(&[(B, ItemMode::Off, ItemProduct::Auto)]).await;
    t.tick(B, 10, 0, 0, 199.0).await;
    t.trade.order(with_plan(mbuy(B, 100, "market", None, "intraday", Some(196.0)), json!({ "targets": [{ "price": 203, "pct": 50 }] }))).unwrap();
    t.trade.with(|i| {
        i.broker.place_order(tradoor_brokers::OrderRequest {
            market: B.into(),
            side: tradoor_brokers::Side::Sell,
            qty: 30,
            kind: tradoor_brokers::OrderKind::Limit,
            product: tradoor_brokers::Product::Intraday,
            price: Some(250.0),
            trigger: None,
            tag: "stray".into(),
        })
    });
    t.tick(B, 10, 1, 0, 203.0).await;
    let (selling, held) = sells_within_held(&t, B, tradoor_brokers::Product::Intraday);
    assert!(selling as i64 <= held, "{selling} on sells, {held} held");
    assert!(held >= 0);
    // The stop came down to the 50 the target leaves; the target got only the 20 still free.
    assert_eq!(t.position(B)["qty"], 80);
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 50, 196.0)]);
    // The 30 the target could not sell are not asked for again: one tranche line, done.
    assert_eq!(t.position(B)["exitPlan"]["targets"][0]["qty"], 20);
    assert_eq!(t.position(B)["exitPlan"]["targets"][0]["status"], "done");
    for (s, min) in [(204.0, 2), (205.0, 3)] {
        t.tick(B, 10, min, 0, s).await;
        let (selling, held) = sells_within_held(&t, B, tradoor_brokers::Product::Intraday);
        assert!(selling as i64 <= held && held >= 0, "{selling} on sells, {held} held");
    }
    t.trade.flush().await;
    assert_eq!(t.journal(MON).iter().filter(|l| l["type"] == "tranche").count(), 1);
}

#[tokio::test]
async fn the_presets_are_named_with_the_settings_figures() {
    let t = T::new(settings(Mode::Confirm)).await;
    let v = t.trade.exit_presets();
    let ids: Vec<Value> = v.as_array().unwrap().iter().map(|p| p["id"].clone()).collect();
    assert_eq!(ids, [json!("allAtTarget"), json!("rulebook"), json!("thirds"), json!("custom")]);
    assert_eq!(v[0]["default"], true);
    assert_eq!(
        v[1]["spec"],
        json!({ "preset": "rulebook", "targets": [{ "movePct": 4.0, "pct": 50.0 }], "breakevenAfterTp1": true, "trail": { "kind": "emaAtr", "value": 1.0, "ema": 24, "afterFirstTarget": true } })
    );
    assert_eq!(v[1]["about"], "50% at +4%, the stop to breakeven, the rest trails the 5-min 24 EMA − 1×ATR");
}

// ---------------------------------------------------------------- manual orders are the owner's, not the rulebook's

/// A manual buy with a target above the rulebook's +4%: nothing at +4% (no
/// partial, no breakeven), no rule trail on the 5-min bars, then all of it
/// at the target. The journal names the exit `target`.
#[tokio::test]
async fn a_manual_target_above_four_percent_sells_everything_at_the_target() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.plan(&[(B, ItemMode::Off, ItemProduct::Auto)]).await;
    t.tick(B, 10, 0, 0, 200.0).await;
    let o = t.trade.order(ManualOrder { target: Some(212.0), ..mbuy(B, 100, "market", None, "intraday", Some(196.0)) }).unwrap();
    assert_eq!(o["status"], "filled");
    // Up through +4% (208) and on for an hour of 5-min bars, under the target.
    t.walk(B, 10 * 60 + 1, 11 * 60 + 30, |m| (200.0 + (m - 601) as f64 * 0.2).min(211.5)).await;
    let p = t.position(B);
    assert_eq!((p["qty"].clone(), p["stop"].clone(), p["partialDone"].clone(), p["trailing"].clone(), p["manual"].clone()), (json!(100), json!(196.0), json!(false), json!(false), json!(true)), "{p}");
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 100, 196.0)]);
    t.tick(B, 11, 31, 0, 212.0).await;
    let p = t.position(B);
    assert_eq!((p["status"].clone(), p["exitReason"].clone(), p["qty"].clone()), (json!("closed"), json!("target"), json!(100)), "{p}");
    assert_eq!(paper_qty(&t, B, tradoor_brokers::Product::Intraday), 0);
    t.trade.flush().await;
    let j = t.journal(MON);
    assert!(!j.iter().any(|l| l["type"] == "partial"));
    assert!(!j.iter().any(|l| l["type"] == "stopMove" && l["why"] != "initial"), "the stop never moved");
    let book = crate::journal::auto::AutoJournal::new(&t.r.dir, None, Arc::new(tradoor_brokers::now_ms)).fresh();
    let rec = book.records.iter().find(|r| r.market == B).unwrap();
    assert_eq!((rec.origin.as_str(), rec.template.as_str()), ("manual", "Manual"));
    assert_eq!((rec.exit_reason.as_deref(), rec.partials.len(), rec.exits.len()), (Some("target"), 0, 1));
}

/// A manual buy with no target and no plan: only its stop, all day; no
/// 15:00 carry review; out at the 15:15 square-off (as the broker would).
#[tokio::test]
async fn a_manual_buy_without_a_target_is_only_its_stop_until_the_square_off() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.info.mtf.lock().unwrap().insert(B.into(), Some(4.0));
    t.plan(&[(B, ItemMode::Off, ItemProduct::Auto)]).await;
    t.tick(NIFTY, 9, 16, 0, 20_100.0).await;
    t.tick(B, 10, 0, 0, 200.0).await;
    // A 0.5% stop: the rulebook's 1% floor would have lowered it; the owner's stays.
    t.trade.order(mbuy(B, 100, "market", None, "intraday", Some(199.0))).unwrap();
    assert_eq!(t.position(B)["initialStop"], 199.0);
    t.walk(B, 10 * 60 + 1, 14 * 60 + 58, |m| 200.0 + (m - 601) as f64 * 0.1).await;
    let p = t.position(B);
    assert_eq!((p["qty"].clone(), p["stop"].clone(), p["partialDone"].clone(), p["trailing"].clone()), (json!(100), json!(199.0), json!(false), json!(false)), "{p}");
    t.timer(15, 0, 0).await;
    assert!(t.trade.review_view().as_array().unwrap().is_empty(), "no carry review for a manual position");
    let id = p["id"].as_str().unwrap().to_string();
    let e = t.trade.override_review(&id, true).unwrap_err();
    assert_eq!((e.0, e.1.as_str()), (axum::http::StatusCode::CONFLICT, "A manual order is not carried to MTF: its intraday position is squared off at 15:15"));
    t.timer(15, 15, 0).await;
    let p = t.position(B);
    assert_eq!((p["status"].clone(), p["exitReason"].clone(), p["product"].clone()), (json!("closed"), json!("squareOff"), json!("intraday")), "{p}");
    t.trade.flush().await;
    let j = t.journal(MON);
    assert!(!j.iter().any(|l| matches!(l["type"].as_str(), Some("partial" | "review" | "carry"))));
}

/// A manual stop is the owner's: a stop fill is a `stop` exit, at the owner's level.
#[tokio::test]
async fn a_manual_stop_is_unchanged_and_named_stop() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.plan(&[(B, ItemMode::Off, ItemProduct::Auto)]).await;
    t.tick(B, 10, 0, 0, 200.0).await;
    t.trade.order(ManualOrder { target: Some(230.0), ..mbuy(B, 100, "market", None, "intraday", Some(198.6)) }).unwrap();
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 100, 198.6)]);
    t.tick(B, 10, 20, 0, 209.0).await;
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 100, 198.6)], "no breakeven at +4%");
    t.tick(B, 10, 40, 0, 198.6).await;
    let p = t.position(B);
    assert_eq!((p["status"].clone(), p["exitReason"].clone(), p["initialStop"].clone()), (json!("closed"), json!("stop"), json!(198.6)), "{p}");
}

/// The rules' own trades keep the rulebook, beside a manual one in the same day:
/// the confirmed ticket books half at +4% and moves to breakeven; the manual
/// position, at a bigger move, does neither.
#[tokio::test]
async fn auto_trades_keep_the_rulebook_beside_manual_ones() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto), (B, ItemMode::Off, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    let id = t.trade.tickets_view()[0]["id"].as_str().unwrap().to_string();
    t.trade.confirm(&id, None).unwrap();
    t.tick(B, 10, 5, 30, 200.0).await;
    t.trade.order(mbuy(B, 100, "market", None, "intraday", Some(196.0))).unwrap();
    t.tick(A, 10, 30, 0, 105.7).await;
    t.tick(B, 10, 30, 0, 210.0).await;
    let (a, b) = (t.position(A), t.position(B));
    assert_eq!((a["partialDone"].clone(), a["qty"].clone(), a["stop"].clone(), a.get("manual").is_none()), (json!(true), json!(909), json!(101.6), true), "{a}");
    assert_eq!((b["partialDone"].clone(), b["qty"].clone(), b["stop"].clone()), (json!(false), json!(100), json!(196.0)), "{b}");
}

/// The ticket's preview: the plan checked and sized as the order would be,
/// nothing placed; refusals in the order's own words.
#[tokio::test]
async fn an_exit_plan_is_checked_without_placing_anything() {
    let t = T::new(settings(Mode::Confirm)).await;
    let check = |qty: u32, plan: Value| t.trade.check_exit_plan(&serde_json::from_value(json!({ "market": B, "qty": qty, "entry": 199.0, "stop": 196.0, "product": "intraday", "exitPlan": plan })).unwrap());
    let v = check(90, json!({ "preset": "thirds" })).unwrap();
    assert_eq!(v["targets"].as_array().unwrap().iter().map(|x| (x["price"].as_f64().unwrap(), x["qty"].as_u64().unwrap())).collect::<Vec<_>>(), [(203.5, 30), (208.0, 30)]);
    assert_eq!(v["trailQty"], 30);
    // Too few shares: merged, with the server's warning.
    let v = check(2, json!({ "targets": [{ "r": 1, "pct": 30 }, { "r": 2, "pct": 30 }, { "r": 3, "pct": 40 }] })).unwrap();
    assert!(v["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap().starts_with("Too few shares to split")), "{v}");
    let e = check(90, json!({ "targets": [{ "price": 205, "pct": 60 }, { "price": 210, "pct": 60 }] })).unwrap_err();
    assert_eq!((e.0, e.1.as_str()), (axum::http::StatusCode::BAD_REQUEST, "Targets add up to 120% — max 100%"));
    assert_eq!(t.paper_orders_open(), 0);
    assert!(t.positions().is_empty());
}

// ---------------------------------------------------------------- manual entries: breakouts and ladders (docs/design/entries.md)

fn with_entry(mut o: ManualOrder, entry: Value) -> ManualOrder {
    o.entry = Some(serde_json::from_value(entry).unwrap());
    o
}

/// A breakout's or a ladder's record in `GET /api/trade/entries`.
fn entry_of(t: &T, kind: &str, id: &str) -> Value {
    t.trade.entries_view()[kind].as_array().unwrap().iter().find(|e| e["id"] == id).cloned().unwrap_or(Value::Null)
}

/// Ladders placed from now on in the older shape (one position, one stop
/// price, one stop order per filled rung): what a book saved before
/// independent rungs holds, and finishes under its old rules. The tests of
/// those rules ask for it.
fn old_ladders(t: &T) {
    t.trade.with(|i| i.legacy_ladders = true);
}

fn open_buys(t: &T, m: &str) -> Vec<(f64, u32)> {
    let mut v: Vec<(f64, u32)> = t.trade.with(|i| i.broker.open_orders().into_iter().filter(|o| o.request.market == m && o.request.side == tradoor_brokers::Side::Buy).map(|o| (o.request.price.unwrap_or_default(), o.request.qty)).collect());
    v.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
    v
}

/// On touch: a stop-limit buy at the broker, trigger at the level, limit the
/// buffer above it; it fills once the price trades through the level, and the
/// position is the owner's (its stop, no rulebook).
#[tokio::test]
async fn a_breakout_on_touch_is_a_stop_limit_at_the_level() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 199.0).await;
    let o = with_entry(mbuy(B, 30, "limit", None, "intraday", Some(196.0)), json!({ "type": "breakout", "level": 200, "buffer": 0.5 }));
    let a = t.trade.order(o).unwrap();
    let id = a["breakoutId"].as_str().unwrap().to_string();
    assert_eq!(a["status"], "open", "{a}");
    let w = t.trade.orders_view();
    let w = &w.as_array().unwrap()[0];
    assert_eq!((w["kind"].clone(), w["trigger"].clone(), w["price"].clone(), w["breakoutId"].clone(), w["stop"].clone()), (json!("sl"), json!(200.0), json!(200.5), json!(id), json!(196.0)), "{w}");
    assert_eq!(entry_of(&t, "breakouts", &id)["status"], "working");
    t.tick(B, 10, 1, 0, 199.8).await;
    assert!(t.position(B).is_null());
    t.tick(B, 10, 2, 0, 200.2).await;
    let p = t.position(B);
    assert_eq!((p["qty"].clone(), p["entry"].clone(), p["stop"].clone(), p["manual"].clone()), (json!(30), json!(200.2), json!(196.0), json!(true)), "{p}");
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 30, 196.0)]);
    t.timer(10, 2, 30).await;
    assert_eq!(entry_of(&t, "breakouts", &id)["status"], "filled");
    // Already through the level: refused, with the way to do it.
    let e = t.trade.order(with_entry(mbuy(B, 30, "limit", None, "intraday", Some(196.0)), json!({ "type": "breakout", "level": 200, "on": "touch" }))).unwrap_err();
    assert!(e.1.starts_with("The price (200.20) is already at or above the level"), "{}", e.1);
    // Buys only; until cancelled is not for MIS.
    let sell = ManualOrder { side: "sell".into(), ..with_entry(mbuy(B, 1, "limit", None, "intraday", None), json!({ "type": "breakout", "level": 210 })) };
    assert!(t.trade.order(sell).unwrap_err().1.starts_with("Breakouts and ladders are buys"));
    let gtc = with_entry(mbuy(B, 1, "limit", None, "intraday", Some(196.0)), json!({ "type": "breakout", "level": 210, "validity": "gtc" }));
    assert_eq!(t.trade.order(gtc).unwrap_err().1, "Until cancelled is for CNC or MTF: an intraday order ends with the day");
}

/// On a 5-min close: nothing at the broker until a completed 5-min bar closes
/// above the level (a touch inside the bar is not enough); then a limit the
/// buffer above the level, sized on that price, its stop at the fill.
#[tokio::test]
async fn a_breakout_on_a_5_min_close_waits_for_the_bar() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 10, 199.0).await;
    let o = with_entry(mbuy(B, 40, "limit", None, "intraday", Some(196.0)), json!({ "type": "breakout", "level": 200, "buffer": 1, "on": "close5m" }));
    let a = t.trade.order(o).unwrap();
    assert_eq!((a["status"].clone(), a["orderId"].clone()), (json!("armed"), Value::Null), "{a}");
    let id = a["breakoutId"].as_str().unwrap().to_string();
    assert_eq!(t.paper_orders_open(), 0);
    // Above the level inside the bar, closing under it: nothing.
    t.tick(B, 10, 2, 0, 200.5).await;
    t.tick(B, 10, 4, 30, 199.8).await;
    t.tick(B, 10, 5, 5, 199.8).await;
    assert_eq!(entry_of(&t, "breakouts", &id)["status"], "armed");
    assert!(t.position(B).is_null());
    assert!(open_buys(&t, B).is_empty());
    // The next bar closes above: the limit goes in at 201 and fills at the price.
    t.tick(B, 10, 7, 0, 200.4).await;
    t.tick(B, 10, 9, 30, 200.6).await;
    t.tick(B, 10, 10, 5, 200.6).await;
    let p = t.position(B);
    assert_eq!((p["qty"].clone(), p["entry"].clone(), p["stop"].clone(), p["manual"].clone()), (json!(40), json!(200.6), json!(196.0), json!(true)), "{p}");
    t.trade.flush().await;
    let j = t.journal(MON);
    let fired = j.iter().find(|l| l["type"] == "breakoutTriggered").unwrap();
    assert_eq!((fired["close"].clone(), fired["limit"].clone()), (json!(200.6), json!(201.0)));
    assert_eq!(j.iter().filter(|l| l["type"] == "entryOrder" && l["market"] == B).map(|l| l["limit"].clone()).collect::<Vec<_>>(), [json!(201.0)]);
}

/// A ladder: five limit buys 199…195, one stop price, 193. A stop order is
/// placed only when a rung fills, for that rung's shares (one per filled
/// rung); working sells never pass what is held. Cancelling the ladder takes the
/// unfilled rungs and leaves the shares with their stop.
#[tokio::test]
async fn a_ladder_stops_only_what_filled_rung_by_rung() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    old_ladders(&t);
    t.tick(B, 10, 0, 0, 200.0).await;
    let o = with_entry(mbuy(B, 50, "limit", None, "intraday", Some(193.0)), json!({ "type": "ladder", "from": 199, "to": 195, "rungs": 5 }));
    let a = t.trade.order(o).unwrap();
    let id = a["ladderId"].as_str().unwrap().to_string();
    assert_eq!(a["message"], "5 buys ₹199.00–₹195.00 · avg ₹197.00 · 50 sh");
    assert_eq!(open_buys(&t, B), [(199.0, 10), (198.0, 10), (197.0, 10), (196.0, 10), (195.0, 10)]);
    assert!(stops_of(&t, B).is_empty(), "no stop before a fill");
    let w = t.trade.orders_view();
    assert!(w.as_array().unwrap().iter().all(|o| o["ladderId"] == json!(id) && o["rung"].is_u64() && o["stop"] == 193.0), "{w}");
    t.tick(B, 10, 1, 0, 198.9).await;
    assert_eq!((t.position(B)["qty"].clone(), stops_of(&t, B)), (json!(10), vec![(tradoor_brokers::Product::Intraday, 10, 193.0)]));
    assert_eq!(sells_within_held(&t, B, tradoor_brokers::Product::Intraday), (10, 10));
    t.tick(B, 10, 2, 0, 197.9).await;
    let p = t.position(B);
    assert_eq!((p["qty"].clone(), p["entry"].clone()), (json!(20), json!(198.5)), "{p}");
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 10, 193.0); 2], "one stop per filled rung");
    assert_eq!(sells_within_held(&t, B, tradoor_brokers::Product::Intraday), (20, 20));
    let l = entry_of(&t, "ladders", &id);
    assert_eq!((l["filledQty"].clone(), l["plannedQty"].clone(), l["working"].clone()), (json!(20), json!(50), json!(true)), "{l}");
    assert_eq!(l["rungs"].as_array().unwrap().iter().map(|r| r["status"].clone()).collect::<Vec<_>>(), [json!("filled"), json!("filled"), json!("working"), json!("working"), json!("working")]);
    // Cancelled: the three unfilled rungs go; the 20 shares keep their stop.
    let c = t.trade.cancel_entry(&id).unwrap();
    assert_eq!((c["cancelled"].clone(), c["filledQty"].clone()), (json!(3), json!(20)));
    assert!(open_buys(&t, B).is_empty());
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 10, 193.0); 2], "one stop per filled rung");
    assert_eq!(t.position(B)["status"], "open");
    assert_eq!(entry_of(&t, "ladders", &id)["working"], false);
    assert_eq!(t.trade.cancel_entry(&id).unwrap_err().1, "This ladder has no leg working");
    // The stop takes exactly what is held: nothing sold short.
    t.tick(B, 10, 5, 0, 192.9).await;
    let p = t.position(B);
    assert_eq!((p["status"].clone(), p["exitReason"].clone()), (json!("closed"), json!("stop")), "{p}");
    assert_eq!(paper_qty(&t, B, tradoor_brokers::Product::Intraday), 0);
    t.trade.flush().await;
    let j = t.journal(MON);
    assert_eq!(j.iter().filter(|l| l["type"] == "ladderRung").map(|l| (l["rung"].clone(), l["qty"].clone(), l["heldQty"].clone())).collect::<Vec<_>>(), [(json!(1), json!(10), json!(10)), (json!(2), json!(10), json!(20))]);
    assert!(j.iter().any(|l| l["type"] == "ladderCancelled" && l["cancelled"] == 3));
}

/// A ladder's size by risk: the stop's loss if every rung fills is the
/// owner's risk; refusals in plain words.
#[tokio::test]
async fn a_ladder_is_checked_on_its_average_and_its_ends() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    old_ladders(&t);
    t.tick(B, 10, 0, 0, 200.0).await;
    let lad = |qty: u32, stop: f64| with_entry(mbuy(B, qty, "limit", None, "intraday", Some(stop)), json!({ "type": "ladder", "from": 199, "to": 195, "rungs": 5, "distribution": "weighted" }));
    // Risk cap 5,000 (0.5% of 10 lakh): Σ (price − 190) × qty for weighted rungs.
    let e = t.trade.order(lad(1000, 190.0)).unwrap_err();
    assert!(e.1.starts_with("Risk "), "{}", e.1);
    assert_eq!(t.trade.order(lad(50, 196.0)).unwrap_err().1, "The stop must be below the ladder's lowest buy (195.00)");
    assert_eq!(t.trade.order(ManualOrder { target: Some(198.0), ..lad(50, 190.0) }).unwrap_err().1, "The target must be above the ladder's top buy (199.00)");
    let cnc = with_entry(mbuy(B, 50, "limit", None, "cnc", None), json!({ "type": "ladder", "from": 199, "to": 195, "rungs": 5 }));
    assert_eq!(t.trade.order(cnc).unwrap_err().1, "A ladder goes with an intraday or MTF buy that has a stop");
    let plan = with_plan(lad(50, 190.0), json!({ "targets": [{ "r": 0.1, "pct": 50 }] }));
    assert!(t.trade.order(plan).unwrap_err().1.contains("must be above the ladder's top buy (199.00)"));
    assert_eq!(t.paper_orders_open(), 0);
    // Weighted: more shares lower.
    let a = t.trade.order(lad(50, 190.0)).unwrap();
    assert_eq!(a["rungs"].as_array().unwrap().iter().map(|r| r["qty"].as_u64().unwrap()).collect::<Vec<_>>(), [4, 7, 10, 13, 16]);
}

/// A plan on a ladder sizes its targets on the shares filled: two rungs of
/// ten, half at 203, sells ten; the stop then covers the other ten.
#[tokio::test]
async fn a_ladder_s_exit_plan_follows_the_filled_shares() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    old_ladders(&t);
    t.tick(B, 10, 0, 0, 200.0).await;
    let o = with_plan(with_entry(mbuy(B, 50, "limit", None, "intraday", Some(193.0)), json!({ "type": "ladder", "from": 199, "to": 195, "rungs": 5 })), json!({ "targets": [{ "price": 203, "pct": 50 }] }));
    let a = t.trade.order(o).unwrap();
    assert_eq!(a["exitPlan"]["targets"][0]["qty"], 25, "the preview: every rung filled");
    t.tick(B, 10, 1, 0, 198.9).await;
    t.tick(B, 10, 2, 0, 197.9).await;
    assert_eq!(t.position(B)["exitPlan"]["targets"][0]["qty"], 10);
    t.tick(B, 10, 3, 0, 203.0).await;
    let p = t.position(B);
    assert_eq!((p["qty"].clone(), p["exitPlan"]["targets"][0]["status"].clone()), (json!(10), json!("done")), "{p}");
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 10, 193.0)]);
    assert_eq!(sells_within_held(&t, B, tradoor_brokers::Product::Intraday), (10, 10));
}

/// 15:15: a MIS ladder's unfilled rungs are cancelled and its shares squared
/// off; an armed MIS breakout ends.
#[tokio::test]
async fn at_the_square_off_unfilled_rungs_go_and_the_shares_are_squared_off() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 200.0).await;
    let a = t.trade.order(with_entry(mbuy(B, 30, "limit", None, "intraday", Some(193.0)), json!({ "type": "ladder", "from": 199, "to": 197, "rungs": 3 }))).unwrap();
    let id = a["ladderId"].as_str().unwrap().to_string();
    let b = t.trade.order(with_entry(mbuy(A, 10, "limit", None, "intraday", Some(95.0)), json!({ "type": "breakout", "level": 110, "on": "close5m" }))).unwrap();
    let bid = b["breakoutId"].as_str().unwrap().to_string();
    t.tick(B, 10, 1, 0, 198.9).await;
    assert_eq!(t.position(B)["qty"], 10);
    t.tick(B, 15, 14, 0, 199.5).await;
    t.timer(15, 15, 0).await;
    t.timer(15, 15, 1).await;
    let p = t.position(B);
    assert_eq!((p["status"].clone(), p["exitReason"].clone()), (json!("closed"), json!("squareOff")), "{p}");
    assert_eq!(paper_qty(&t, B, tradoor_brokers::Product::Intraday), 0);
    assert!(open_buys(&t, B).is_empty());
    let l = entry_of(&t, "ladders", &id);
    assert_eq!(l["rungs"].as_array().unwrap().iter().map(|r| r["status"].clone()).collect::<Vec<_>>(), [json!("filled"), json!("cancelled"), json!("cancelled")], "{l}");
    let b = entry_of(&t, "breakouts", &bid);
    assert_eq!((b["status"].clone(), b["reason"].clone()), (json!("ended"), json!("Ended at the square-off")));
}

/// A restart: the armed breakout and the ladder come back from book.json and
/// go on (a later rung becomes its own position, with its own stop).
#[tokio::test]
async fn breakouts_and_ladders_survive_a_restart() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 200.0).await;
    t.trade.order(with_entry(mbuy(B, 20, "limit", None, "intraday", Some(193.0)), json!({ "type": "ladder", "from": 199, "to": 198, "rungs": 2 }))).unwrap();
    t.trade.order(with_entry(mbuy(B, 10, "limit", None, "intraday", Some(195.0)), json!({ "type": "breakout", "level": 205, "on": "close5m" }))).unwrap();
    t.tick(B, 10, 1, 0, 198.9).await;
    t.trade.flush().await;
    let before = t.trade.entries_view();
    t.trade = T::open_trade(&t.r, t.info.clone());
    t.trade.refresh_daily().await;
    assert_eq!(t.trade.entries_view(), before);
    t.tick(B, 10, 2, 0, 197.9).await;
    assert_eq!(t.positions().iter().filter(|p| p["market"] == B && p["status"] == "open").map(|p| p["qty"].as_u64().unwrap()).collect::<Vec<_>>(), [10, 10]);
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 10, 193.0); 2], "one stop per rung");
    // The 10:00 bar closes above 205: the restored breakout fires.
    t.tick(B, 10, 4, 0, 205.5).await;
    t.tick(B, 10, 5, 5, 205.5).await;
    let fired = t.trade.entries_view()["breakouts"][0].clone();
    // Its limit is the buffer over the level (205.25): above it, the order waits for the price to come back.
    assert_eq!((fired["status"].clone(), fired["limit"].clone()), (json!("working"), json!(205.25)), "{fired}");
    t.tick(B, 10, 6, 0, 205.2).await;
    t.timer(10, 6, 1).await;
    assert_eq!(t.trade.entries_view()["breakouts"][0]["status"], "filled");
}

/// Without entries the book is written as before: no `breakouts` or `ladders` keys.
#[tokio::test]
async fn a_book_without_entries_has_no_entry_keys() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 199.0).await;
    t.trade.order(mbuy(B, 10, "market", None, "intraday", Some(196.0))).unwrap();
    t.trade.flush().await;
    let book = std::fs::read_to_string(t.trade.store_dir().join("book.json")).unwrap();
    assert!(!book.contains("\"breakouts\"") && !book.contains("\"ladders\"") && !book.contains("\"rung\""));
    assert_eq!(t.trade.entries_view(), json!({ "breakouts": [], "ladders": [] }));
}

/// An MTF breakout until cancelled: its stop-limit expires with the day and is
/// placed again in the next session; cancelled by the owner, it is not.
#[tokio::test]
async fn an_mtf_breakout_until_cancelled_is_placed_again_next_session() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(A, 10, 0, 0, 99.0).await;
    let a = t.trade.order(with_entry(mbuy(A, 20, "limit", None, "mtf", Some(96.0)), json!({ "type": "breakout", "level": 101, "validity": "gtc" }))).unwrap();
    let id = a["breakoutId"].as_str().unwrap().to_string();
    t.timer(15, 36, 0).await;
    assert_eq!(entry_of(&t, "breakouts", &id)["status"], "armed");
    t.day = MON.add_days(1);
    t.timer(9, 0, 0).await;
    t.tick(A, 9, 16, 0, 99.5).await;
    t.timer(9, 16, 1).await;
    let b = entry_of(&t, "breakouts", &id);
    assert_eq!(b["status"], "working", "{b}");
    assert_eq!(open_buys(&t, A), [(101.15, 20)]);
    t.trade.cancel_entry(&id).unwrap();
    assert!(open_buys(&t, A).is_empty());
    assert_eq!(entry_of(&t, "breakouts", &id)["status"], "cancelled");
}

/// One rung cancelled from its own order: the ladder's other rungs keep working.
#[tokio::test]
async fn cancelling_one_rung_leaves_the_others() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 200.0).await;
    let a = t.trade.order(with_entry(mbuy(B, 30, "limit", None, "intraday", Some(193.0)), json!({ "type": "ladder", "from": 199, "to": 197, "rungs": 3 }))).unwrap();
    let id = a["ladderId"].as_str().unwrap().to_string();
    let rung2 = a["rungs"][1]["orderId"].as_str().unwrap().to_string();
    // A rung's line dragged: that rung moves, the others stay.
    let rung3 = a["rungs"][2]["orderId"].as_str().unwrap().to_string();
    t.trade.modify_order(&rung3, Some(196.5), None).unwrap();
    assert_eq!(open_buys(&t, B), [(199.0, 10), (198.0, 10), (196.5, 10)]);
    t.trade.with(|i| assert_eq!(i.st.pending.iter().map(|e| e.plan.entry_limit).collect::<Vec<_>>(), [199.0, 198.0, 196.5]));
    t.trade.cancel_order(&rung2).unwrap();
    t.timer(10, 0, 30).await;
    assert_eq!(open_buys(&t, B), [(199.0, 10), (196.5, 10)]);
    t.tick(B, 10, 1, 0, 196.4).await;
    assert_eq!(t.positions().iter().filter(|p| p["market"] == B && p["status"] == "open").map(|p| (p["rung"].clone(), p["qty"].clone())).collect::<Vec<_>>(), [(json!(1), json!(10)), (json!(3), json!(10))]);
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 10, 193.0); 2], "one stop per rung");
    let l = entry_of(&t, "ladders", &id);
    assert_eq!(l["rungs"].as_array().unwrap().iter().map(|r| r["status"].clone()).collect::<Vec<_>>(), [json!("filled"), json!("cancelled"), json!("filled")]);
}

// ---------------------------------------------------------------- older ladders: one stop order per filled rung (docs/design/entries.md)
// A ladder saved before independent rungs finishes under these rules; the tests place one in that shape (`old_ladders`).

/// A position's rung stops working at the paper broker: (rung, qty, trigger), by rung.
fn rung_stops(t: &T, m: &str) -> Vec<(u32, u32, f64)> {
    let mut v: Vec<(u32, u32, f64)> = t.trade.with(|i| {
        i.st.orders
            .iter()
            .filter(|(_, r)| r.market == m && r.rung.is_some())
            .filter_map(|(id, r)| {
                let st = i.broker.order(&tradoor_brokers::OrderId(id.clone())).ok().filter(|s| s.status == OrderStatus::Open)?;
                Some((r.rung?, st.request.qty, st.request.trigger.unwrap_or_default()))
            })
            .collect()
    });
    v.sort_by_key(|x| x.0);
    v
}

/// Every working sell of B (intraday) within what is held, and nothing short.
fn within_held(t: &T) {
    let (selling, held) = sells_within_held(t, B, tradoor_brokers::Product::Intraday);
    assert!(selling as i64 <= held && held >= 0, "{selling} on sells, {held} held");
}

/// An older ladder on B: `rungs` rungs of 10 from 199 down a rupee each, stop 193, with `plan` if any.
async fn ladder_b(t: &mut T, rungs: u32, plan: Option<Value>) -> String {
    old_ladders(t);
    t.tick(B, 10, 0, 0, 200.0).await;
    let o = with_entry(mbuy(B, 10 * rungs, "limit", None, "intraday", Some(193.0)), json!({ "type": "ladder", "from": 199, "to": 200 - rungs as i32, "rungs": rungs }));
    let o = match plan {
        Some(p) => with_plan(o, p),
        None => o,
    };
    t.trade.order(o).unwrap()["ladderId"].as_str().unwrap().to_string()
}

/// Three rungs fill one by one: a stop order for each, for exactly its
/// shares, at the one stop price; none for a rung not filled.
#[tokio::test]
async fn three_rungs_fill_one_by_one_each_with_its_own_stop() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    let id = ladder_b(&mut t, 4, None).await;
    assert!(rung_stops(&t, B).is_empty());
    t.tick(B, 10, 1, 0, 198.9).await;
    assert_eq!(rung_stops(&t, B), [(1, 10, 193.0)]);
    within_held(&t);
    t.tick(B, 10, 2, 0, 197.9).await;
    assert_eq!(rung_stops(&t, B), [(1, 10, 193.0), (2, 10, 193.0)]);
    within_held(&t);
    t.tick(B, 10, 3, 0, 196.9).await;
    assert_eq!(rung_stops(&t, B), [(1, 10, 193.0), (2, 10, 193.0), (3, 10, 193.0)], "rung 4 is not filled: no stop");
    within_held(&t);
    assert_eq!(open_buys(&t, B), [(196.0, 10)]);
    let p = t.position(B);
    assert_eq!(p["qty"], 30);
    let stops = p["stops"].as_array().unwrap();
    assert_eq!(stops.iter().map(|s| (s["rung"].clone(), s["qty"].clone(), s["heldQty"].clone(), s["status"].clone())).collect::<Vec<_>>(), (1..=3).map(|k| (json!(k), json!(10), json!(10), json!("open"))).collect::<Vec<_>>(), "{p}");
    assert!(stops.iter().all(|s| s["orderId"].is_string()));
    // The orders list names each stop's rung.
    let w = t.trade.orders_view();
    let mut named: Vec<u64> = w.as_array().unwrap().iter().filter(|o| o["role"] == "stop").map(|o| o["rung"].as_u64().unwrap()).collect();
    named.sort();
    assert_eq!(named, [1, 2, 3]);
    t.trade.flush().await;
    let j = t.journal(MON);
    let lines: Vec<Value> = j.iter().filter(|l| l["type"] == "rungStops").map(|l| l["stops"].clone()).collect();
    assert_eq!(lines.len(), 3, "one line per rung's fill");
    assert_eq!(lines[2].as_array().unwrap().len(), 3);
    assert_eq!(entry_of(&t, "ladders", &id)["filledQty"], 30);
}

/// TP1 sells 50% of three rungs of 20: before it sells, the stops come down to
/// the 30 left, the last rung's first (rung 3 cancelled, rung 2 cut to 10);
/// working sells never pass what is held. Breakeven after TP1 moves every
/// rung's stop, once, in the same step.
#[tokio::test]
async fn a_target_cuts_the_latest_rung_s_stop_first_and_breakeven_moves_them_all() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    old_ladders(&t);
    t.tick(B, 10, 0, 0, 200.0).await;
    let o = with_plan(with_entry(mbuy(B, 60, "limit", None, "intraday", Some(193.0)), json!({ "type": "ladder", "from": 199, "to": 197, "rungs": 3 })), json!({ "targets": [{ "price": 203, "pct": 50 }], "breakevenAfterTp1": true }));
    t.trade.order(o).unwrap();
    for (m, px) in [(1, 198.9), (2, 197.9), (3, 196.9)] {
        t.tick(B, 10, m, 0, px).await;
        within_held(&t);
    }
    assert_eq!(rung_stops(&t, B), [(1, 20, 193.0), (2, 20, 193.0), (3, 20, 193.0)]);
    assert_eq!(t.position(B)["entry"], 198.0);
    t.tick(B, 10, 5, 0, 203.0).await;
    within_held(&t);
    let p = t.position(B);
    assert_eq!((p["qty"].clone(), p["exitPlan"]["targets"][0]["status"].clone()), (json!(30), json!("done")), "{p}");
    assert_eq!(rung_stops(&t, B), [(1, 20, 198.0), (2, 10, 198.0)], "LIFO: rung 3's stop went, rung 2's was cut; breakeven on both");
    assert_eq!(p["stops"].as_array().unwrap().iter().map(|s| (s["rung"].clone(), s["heldQty"].clone())).collect::<Vec<_>>(), [(json!(1), json!(20)), (json!(2), json!(10)), (json!(3), json!(0))]);
    t.trade.flush().await;
    let j = t.journal(MON);
    assert_eq!(j.iter().filter(|l| l["type"] == "stopMove" && l["why"] == "breakeven").count(), 1, "one move");
    let moved: Vec<&Value> = j.iter().filter(|l| l["type"] == "rungStops" && l["trigger"] == 198.0).collect();
    assert_eq!(moved.len(), 1, "journalled once for the move");
    assert_eq!(moved[0]["stopQty"], 30);
    // Breakeven stops out the rest: both rungs' stops sell, nothing short.
    t.tick(B, 10, 7, 0, 197.95).await;
    let p = t.position(B);
    assert_eq!((p["status"].clone(), p["exitReason"].clone()), (json!("closed"), json!("breakeven")), "{p}");
    assert_eq!(paper_qty(&t, B, tradoor_brokers::Product::Intraday), 0);
}

/// A plan's trail moves every rung's stop up together (one stopMove, one
/// rungStops line per move), then all of them sell.
#[tokio::test]
async fn a_trail_moves_every_rung_s_stop() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    ladder_b(&mut t, 3, Some(json!({ "trail": { "kind": "points", "value": 2, "activation": 202 } }))).await;
    for (m, px) in [(1, 198.9), (2, 197.9), (3, 196.9)] {
        t.tick(B, 10, m, 0, px).await;
    }
    t.tick(B, 10, 4, 0, 201.0).await;
    assert_eq!(rung_stops(&t, B), [(1, 10, 193.0), (2, 10, 193.0), (3, 10, 193.0)], "not yet active");
    t.tick(B, 10, 5, 0, 205.0).await;
    assert_eq!(rung_stops(&t, B), [(1, 10, 203.0), (2, 10, 203.0), (3, 10, 203.0)]);
    within_held(&t);
    t.tick(B, 10, 6, 0, 206.0).await;
    assert_eq!(rung_stops(&t, B), [(1, 10, 204.0), (2, 10, 204.0), (3, 10, 204.0)]);
    t.trade.flush().await;
    let j = t.journal(MON);
    assert_eq!(j.iter().filter(|l| l["type"] == "stopMove" && l["why"] == "trail").count(), 2);
    assert_eq!(j.iter().filter(|l| l["type"] == "rungStops" && (l["trigger"] == 203.0 || l["trigger"] == 204.0)).count(), 2);
    t.tick(B, 10, 7, 0, 203.9).await;
    let p = t.position(B);
    assert_eq!((p["status"].clone(), p["exitReason"].clone()), (json!("closed"), json!("trail")), "{p}");
    assert_eq!(paper_qty(&t, B, tradoor_brokers::Product::Intraday), 0);
}

/// One rung's stop fills alone (here moved at the paper broker, as a live
/// broker may fill one order before another): only that rung's shares are
/// sold, the other rungs keep their stops, and the unfilled rung is
/// cancelled (the price came to the stop, under it). The rest stop out later.
#[tokio::test]
async fn one_rung_s_stop_fills_alone_and_the_others_stay() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    let id = ladder_b(&mut t, 4, None).await;
    for (m, px) in [(1, 198.9), (2, 197.9), (3, 196.9)] {
        t.tick(B, 10, m, 0, px).await;
    }
    let rung2 = t.trade.with(|i| i.st.orders.iter().find(|(_, r)| r.rung == Some(2)).map(|(k, _)| k.clone()).unwrap());
    t.trade.with(|i| i.broker.modify_order(&tradoor_brokers::OrderId(rung2.clone()), tradoor_brokers::OrderModify { qty: None, kind: None, price: Some(196.0), trigger: Some(196.5) }).unwrap());
    t.tick(B, 10, 4, 0, 196.4).await;
    let p = t.position(B);
    assert_eq!((p["status"].clone(), p["qty"].clone()), (json!("open"), json!(20)), "{p}");
    assert_eq!(rung_stops(&t, B), [(1, 10, 193.0), (3, 10, 193.0)]);
    within_held(&t);
    let stops = p["stops"].as_array().unwrap();
    assert_eq!(stops.iter().map(|s| (s["rung"].clone(), s["heldQty"].clone(), s["status"].clone())).collect::<Vec<_>>(), [(json!(1), json!(10), json!("open")), (json!(2), json!(0), json!("filled")), (json!(3), json!(10), json!("open"))]);
    // The unfilled rung went with it.
    assert!(open_buys(&t, B).is_empty());
    assert_eq!(entry_of(&t, "ladders", &id)["rungs"][3]["status"], "cancelled");
    assert!(t.trade.with(|i| !i.st.positions[0].p.stop_triggered), "the price is over the stop: managed as before");
    t.trade.flush().await;
    let j = t.journal(MON);
    assert!(j.iter().any(|l| l["type"] == "rungStopFilled" && l["rung"] == 2 && l["heldQty"] == 20));
    assert!(j.iter().any(|l| l["type"] == "ladderCancelled" && l["reason"] == "A leg's stop filled" && l["cancelled"] == 1));
    t.tick(B, 10, 6, 0, 192.9).await;
    let p = t.position(B);
    assert_eq!((p["status"].clone(), p["exitReason"].clone()), (json!("closed"), json!("stop")), "{p}");
    assert_eq!(paper_qty(&t, B, tradoor_brokers::Product::Intraday), 0);
}

/// A single target sells 100%: every rung's stop is cancelled with the exit,
/// in the same step, and the unfilled rung too.
#[tokio::test]
async fn a_single_target_cancels_every_rung_s_stop_with_the_exit() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    old_ladders(&t);
    t.tick(B, 10, 0, 0, 200.0).await;
    let o = ManualOrder { target: Some(203.0), ..with_entry(mbuy(B, 40, "limit", None, "intraday", Some(193.0)), json!({ "type": "ladder", "from": 199, "to": 196, "rungs": 4 })) };
    t.trade.order(o).unwrap();
    for (m, px) in [(1, 198.9), (2, 197.9), (3, 196.9)] {
        t.tick(B, 10, m, 0, px).await;
    }
    assert_eq!(rung_stops(&t, B).len(), 3);
    t.tick(B, 10, 4, 0, 203.0).await;
    let p = t.position(B);
    assert_eq!((p["status"].clone(), p["exitReason"].clone()), (json!("closed"), json!("target")), "{p}");
    assert!(stops_of(&t, B).is_empty());
    assert!(open_buys(&t, B).is_empty());
    assert_eq!(paper_qty(&t, B, tradoor_brokers::Product::Intraday), 0);
    assert!(p["stops"].as_array().unwrap().iter().all(|s| s["status"] == "cancelled"), "{p}");
    // The stops were never cut one by one: the exit took them all at once.
    t.trade.flush().await;
    assert_eq!(t.journal(MON).iter().filter(|l| l["type"] == "rungStops").count(), 3);
}

/// The owner's exit, and 15:15: every rung's stop goes with the exit, the unfilled rungs too.
#[tokio::test]
async fn the_owner_s_exit_and_the_square_off_take_every_rung_s_stop() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    old_ladders(&t);
    ladder_b(&mut t, 3, None).await;
    t.tick(A, 10, 0, 0, 100.0).await;
    t.trade.order(with_entry(mbuy(A, 30, "limit", None, "intraday", Some(95.0)), json!({ "type": "ladder", "from": 99, "to": 97, "rungs": 3 }))).unwrap();
    t.tick(B, 10, 1, 0, 198.9).await;
    t.tick(B, 10, 2, 0, 197.9).await;
    t.tick(A, 10, 3, 0, 98.9).await;
    t.tick(A, 10, 4, 0, 97.9).await;
    assert_eq!(rung_stops(&t, B).len(), 2);
    assert_eq!(rung_stops(&t, A).len(), 2);
    let pid = t.position(B)["id"].as_str().unwrap().to_string();
    t.trade.exit(&pid, None).unwrap();
    t.tick(B, 10, 6, 0, 198.0).await;
    let p = t.position(B);
    assert_eq!((p["status"].clone(), p["exitReason"].clone()), (json!("closed"), json!("manual")), "{p}");
    assert!(stops_of(&t, B).is_empty() && open_buys(&t, B).is_empty());
    assert_eq!(paper_qty(&t, B, tradoor_brokers::Product::Intraday), 0);
    t.tick(A, 15, 14, 0, 98.5).await;
    t.timer(15, 15, 0).await;
    t.timer(15, 15, 1).await;
    let p = t.position(A);
    assert_eq!((p["status"].clone(), p["exitReason"].clone()), (json!("closed"), json!("squareOff")), "{p}");
    assert!(stops_of(&t, A).is_empty() && open_buys(&t, A).is_empty());
    assert_eq!(paper_qty(&t, A, tradoor_brokers::Product::Intraday), 0);
    assert!(p["stops"].as_array().unwrap().iter().all(|s| s["status"] == "cancelled"), "{p}");
}

/// A restart: the rung lots and each stop's rung come back from book.json;
/// nothing is placed again, and a later rung gets its own stop.
#[tokio::test]
async fn rung_stops_survive_a_restart() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    ladder_b(&mut t, 3, None).await;
    t.tick(B, 10, 1, 0, 198.9).await;
    t.tick(B, 10, 2, 0, 197.9).await;
    t.trade.flush().await;
    let book = std::fs::read_to_string(t.trade.store_dir().join("book.json")).unwrap();
    assert!(book.contains("\"rungs\"") && book.contains("\"rung\""));
    // The older shape: no `independent`, no rung positions. It loads (the test switch is gone with the restart) and finishes under its rules.
    assert!(!book.contains("\"independent\"") && !book.contains("\"ladder\":"));
    let before = (t.positions(), rung_stops(&t, B), t.paper_orders_open());
    t.trade = T::open_trade(&t.r, t.info.clone());
    t.trade.refresh_daily().await;
    t.timer(10, 2, 30).await;
    assert_eq!((t.positions(), rung_stops(&t, B), t.paper_orders_open()), before);
    t.tick(B, 10, 3, 0, 196.9).await;
    assert_eq!(rung_stops(&t, B), [(1, 10, 193.0), (2, 10, 193.0), (3, 10, 193.0)]);
    within_held(&t);
    t.tick(B, 10, 4, 0, 192.9).await;
    assert_eq!(t.position(B)["status"], "closed");
    assert_eq!(paper_qty(&t, B, tradoor_brokers::Product::Intraday), 0);
}

/// A book from before rung stops (a ladder's position with its one stop, no
/// `rungs`, its stop order with no `rung`) loads and keeps working as it did:
/// a later rung grows that one stop.
#[tokio::test]
async fn an_old_book_with_one_ladder_stop_loads_and_keeps_it() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    let id = ladder_b(&mut t, 3, None).await;
    t.tick(B, 10, 1, 0, 198.9).await;
    t.trade.flush().await;
    let path = t.trade.store_dir().join("book.json");
    let mut book: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    for p in book["state"]["positions"].as_array_mut().unwrap() {
        p.as_object_mut().unwrap().remove("rungs");
    }
    for o in book["state"]["orders"].as_object_mut().unwrap().values_mut() {
        o.as_object_mut().unwrap().remove("rung");
    }
    std::fs::write(&path, serde_json::to_string(&book).unwrap()).unwrap();
    t.trade = T::open_trade(&t.r, t.info.clone());
    t.trade.refresh_daily().await;
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 10, 193.0)]);
    assert!(t.position(B).get("stops").is_none());
    t.tick(B, 10, 2, 0, 197.9).await;
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 20, 193.0)], "the one stop, grown");
    within_held(&t);
    t.trade.cancel_entry(&id).unwrap();
    t.tick(B, 10, 4, 0, 192.9).await;
    assert_eq!(t.position(B)["exitReason"], "stop");
    assert_eq!(paper_qty(&t, B, tradoor_brokers::Product::Intraday), 0);
}

/// A single entry and a breakout keep exactly one stop, no `stops` and no rung anywhere.
#[tokio::test]
async fn positions_that_are_not_ladders_keep_one_stop() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 199.0).await;
    t.tick(A, 10, 0, 0, 99.0).await;
    t.trade.order(mbuy(B, 30, "market", None, "intraday", Some(196.0))).unwrap();
    t.trade.order(with_entry(mbuy(A, 20, "limit", None, "intraday", Some(96.0)), json!({ "type": "breakout", "level": 100, "buffer": 0.5 }))).unwrap();
    t.tick(A, 10, 1, 0, 100.2).await;
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 30, 196.0)]);
    assert_eq!(stops_of(&t, A), [(tradoor_brokers::Product::Intraday, 20, 96.0)]);
    assert!(t.positions().iter().all(|p| p.get("stops").is_none()));
    t.trade.flush().await;
    let book = std::fs::read_to_string(t.trade.store_dir().join("book.json")).unwrap();
    assert!(!book.contains("\"rungs\"") && !book.contains("\"rung\""));
    assert!(!t.journal(MON).iter().any(|l| l["type"] == "rungStops"));
}

/// A fall through the last rung and the stop on one tick: the rung's buy and
/// the other rungs' stops fill together; the new shares cannot get a stop
/// (the price is through it), so they are sold at once: nothing is left
/// unprotected and nothing sold short.
#[tokio::test]
async fn a_rung_filling_as_the_stops_fill_is_sold_with_them() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    ladder_b(&mut t, 3, None).await;
    t.tick(B, 10, 1, 0, 198.9).await;
    t.tick(B, 10, 2, 0, 197.9).await;
    t.tick(B, 10, 3, 0, 192.9).await;
    t.tick(B, 10, 4, 0, 192.9).await;
    let p = t.position(B);
    assert_eq!(p["status"], "closed", "{p}");
    assert_eq!(paper_qty(&t, B, tradoor_brokers::Product::Intraday), 0);
    assert!(stops_of(&t, B).is_empty() && open_buys(&t, B).is_empty());
}

/// An MTF ladder held overnight: each rung's stop is placed again after the
/// close (day orders expire), one per rung; a target's cut next morning
/// passes the delivery book's own check (the stop comes down first).
#[tokio::test]
async fn an_mtf_ladder_keeps_one_stop_per_rung_overnight() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    old_ladders(&t);
    t.tick(A, 10, 0, 0, 100.0).await;
    let o = with_plan(with_entry(mbuy(A, 40, "limit", None, "mtf", Some(95.0)), json!({ "type": "ladder", "from": 99, "to": 98, "rungs": 2 })), json!({ "targets": [{ "price": 104, "pct": 50 }] }));
    t.trade.order(o).unwrap();
    t.tick(A, 10, 1, 0, 98.9).await;
    t.tick(A, 10, 2, 0, 97.9).await;
    assert_eq!(rung_stops(&t, A), [(1, 20, 95.0), (2, 20, 95.0)]);
    t.tick(A, 15, 20, 0, 99.0).await;
    t.timer(15, 36, 0).await;
    t.day = MON.add_days(1);
    t.timer(9, 0, 0).await;
    t.timer(9, 5, 0).await;
    assert_eq!(t.position(A)["status"], "open");
    assert_eq!(rung_stops(&t, A), [(1, 20, 95.0), (2, 20, 95.0)], "placed again, one per rung");
    t.tick(A, 9, 16, 0, 101.0).await;
    assert_eq!(rung_stops(&t, A), [(1, 20, 95.0), (2, 20, 95.0)], "the session's open keeps them");
    t.tick(A, 9, 17, 0, 104.0).await;
    let p = t.position(A);
    assert_eq!((p["qty"].clone(), p["exitPlan"]["targets"][0]["status"].clone()), (json!(20), json!("done")), "{p}");
    assert_eq!(rung_stops(&t, A), [(1, 20, 95.0)]);
    let (selling, held) = sells_within_held(&t, A, tradoor_brokers::Product::Mtf);
    assert!(selling as i64 <= held, "{selling} on sells, {held} held");
}

// ---------------------------------------------------------------- independent ladder rungs (docs/design/entries.md)

/// B's open positions that are rungs of a ladder: (rung, qty, entry, stop, target), by rung.
fn rung_positions(t: &T, m: &str) -> Vec<(u64, u64, f64, f64, Option<f64>)> {
    let mut v: Vec<(u64, u64, f64, f64, Option<f64>)> = t.positions().iter().filter(|p| p["market"] == m && p["status"] == "open" && p["rung"].is_u64()).map(|p| (p["rung"].as_u64().unwrap(), p["qty"].as_u64().unwrap(), p["entry"].as_f64().unwrap(), p["stop"].as_f64().unwrap(), p["target"].as_f64())).collect();
    v.sort_by_key(|x| x.0);
    v
}

/// The owner's ladder: each rung a limit buy that becomes its own trade. A
/// higher rung's stop fills while the lower rungs wait: only its shares go;
/// the lower rungs stay, fill later and get their own stops, which also sell
/// only their own shares. Nothing is ever sold short.
#[tokio::test]
async fn independent_rungs_a_higher_rung_s_stop_leaves_the_lower_rungs_waiting() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 200.0).await;
    // 199, 190, 181: ₹9 apart; each rung's stop 1% under its own buy.
    let o = with_entry(mbuy(B, 30, "limit", None, "intraday", None), json!({ "type": "ladder", "start": 199, "gap": 9, "gapUnit": "rs", "count": 3, "qtys": [10, 10, 10], "rungStop": { "mode": "pct", "value": 1 } }));
    let a = t.trade.order(o).unwrap();
    let id = a["ladderId"].as_str().unwrap().to_string();
    assert_eq!(a["positionId"], Value::Null);
    // Σ qty × (buy − its stop): 10 × (2.00 + 1.90 + 1.85) = 57.50.
    assert_eq!(a["message"], "3 buys ₹199.00 → ₹181.00 · avg ₹190.00 · 30 sh · risk ₹58", "{a}");
    assert_eq!(a["rungs"].as_array().unwrap().iter().map(|r| r["stop"].as_f64().unwrap()).collect::<Vec<_>>(), [197.0, 188.1, 179.15]);
    assert_eq!(open_buys(&t, B), [(199.0, 10), (190.0, 10), (181.0, 10)]);
    assert!(stops_of(&t, B).is_empty(), "no stop before a fill");
    let w = t.trade.orders_view();
    assert!(w.as_array().unwrap().iter().all(|o| o["ladderId"] == json!(id) && o["positionId"].as_str().unwrap().starts_with(&format!("{id}-r"))), "{w}");
    // Rung 1 fills: its own position, its own stop for exactly its shares.
    t.tick(B, 10, 1, 0, 198.9).await;
    // Paper fills a limit buy at its limit.
    assert_eq!(rung_positions(&t, B), [(1, 10, 199.0, 197.0, None)]);
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 10, 197.0)]);
    // Its stop fills: only rung 1's shares are sold; rungs 2 and 3 keep waiting.
    t.tick(B, 10, 2, 0, 196.9).await;
    let p1 = t.positions().into_iter().find(|p| p["id"] == format!("{id}-r1")).unwrap();
    assert_eq!((p1["status"].clone(), p1["exitReason"].clone(), p1["ladderId"].clone(), p1["rung"].clone()), (json!("closed"), json!("stop"), json!(id), json!(1)), "{p1}");
    assert_eq!(open_buys(&t, B), [(190.0, 10), (181.0, 10)], "the lower rungs stay");
    assert_eq!(paper_qty(&t, B, tradoor_brokers::Product::Intraday), 0);
    let l = entry_of(&t, "ladders", &id);
    assert_eq!(l["rungs"].as_array().unwrap().iter().map(|r| r["status"].clone()).collect::<Vec<_>>(), [json!("filled"), json!("working"), json!("working")], "{l}");
    assert_eq!((l["working"].clone(), l["independent"].clone(), l["stopsWorking"].clone()), (json!(true), json!(true), json!(0)));
    // Lower: rung 2 fills and gets its own stop; then rung 3; rung 2's stop sells only its 10.
    t.tick(B, 10, 3, 0, 189.9).await;
    assert_eq!(rung_positions(&t, B), [(2, 10, 190.0, 188.1, None)]);
    t.tick(B, 10, 4, 0, 180.9).await;
    // 180.9 went through rung 2's stop (188.10): it sold rung 2's shares; rung 3's are held with their own stop.
    assert_eq!(rung_positions(&t, B), [(3, 10, 181.0, 179.15, None)]);
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 10, 179.15)]);
    assert_eq!(sells_within_held(&t, B, tradoor_brokers::Product::Intraday), (10, 10));
    let l = entry_of(&t, "ladders", &id);
    assert_eq!((l["working"].clone(), l["openRungs"].clone(), l["stopsWorking"].clone(), l["heldQty"].clone()), (json!(false), json!(1), json!(1), json!(10)), "{l}");
    t.trade.flush().await;
    let j = t.journal(MON);
    assert_eq!(j.iter().filter(|l| l["type"] == "ladderRung").map(|l| (l["rung"].clone(), l["positionId"].clone(), l["stop"].clone())).collect::<Vec<_>>(), [(json!(1), json!(format!("{id}-r1")), json!(197.0)), (json!(2), json!(format!("{id}-r2")), json!(188.1)), (json!(3), json!(format!("{id}-r3")), json!(179.15))]);
    assert!(!j.iter().any(|l| l["type"] == "ladderCancelled" || l["type"] == "rungStops" || l["type"] == "rungStopFilled"), "no old-ladder lines");
    // Each rung's exit is journalled as its own trade.
    // Each rung is its own trade: rung 1 out at 196.90, rung 2 past its stop's limit on the gap to 180.90.
    let closed: Vec<(Value, Value, Value)> = j.iter().filter(|l| l["type"] == "closed").map(|l| (l["positionId"].clone(), l["reason"].clone(), l["pnl"].clone())).collect();
    assert_eq!(closed, [(json!(format!("{id}-r1")), json!("stop"), json!(-21.0)), (json!(format!("{id}-r2")), json!("stopGap"), json!(-91.0))], "each rung its own P&L: {closed:?}");
}

/// A rung's own target sells exactly that rung's shares and takes its stop
/// with it, in the same step; the other rung keeps its shares and stop.
#[tokio::test]
async fn a_rung_s_target_sells_only_its_rung() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 200.0).await;
    let o = with_entry(mbuy(B, 20, "limit", None, "intraday", None), json!({ "type": "ladder", "start": 199, "gap": 1, "gapUnit": "rs", "count": 2, "rungStop": { "mode": "pct", "value": 2 }, "rungTarget": { "mode": "pct", "value": 1 } }));
    let a = t.trade.order(o).unwrap();
    // Stops floor(199 × 0.98) = 195.00, floor(198 × 0.98 = 194.04) = 194.00; targets ceil(200.99) = 201.00, ceil(199.98) = 200.00.
    assert_eq!(a["rungs"].as_array().unwrap().iter().map(|r| (r["stop"].as_f64().unwrap(), r["target"].as_f64().unwrap())).collect::<Vec<_>>(), [(195.0, 201.0), (194.0, 200.0)]);
    t.tick(B, 10, 1, 0, 197.9).await;
    assert_eq!(rung_positions(&t, B), [(1, 10, 199.0, 195.0, Some(201.0)), (2, 10, 198.0, 194.0, Some(200.0))]);
    let mut stops = stops_of(&t, B);
    stops.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap());
    assert_eq!(stops, [(tradoor_brokers::Product::Intraday, 10, 195.0), (tradoor_brokers::Product::Intraday, 10, 194.0)]);
    // 200: rung 2's target. Its 10 shares sell and its stop goes; rung 1 is untouched.
    t.tick(B, 10, 2, 0, 200.0).await;
    t.tick(B, 10, 2, 30, 200.0).await;
    assert_eq!(rung_positions(&t, B), [(1, 10, 199.0, 195.0, Some(201.0))]);
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 10, 195.0)]);
    assert_eq!(paper_qty(&t, B, tradoor_brokers::Product::Intraday), 10);
    let p2 = t.positions().into_iter().find(|p| p["rung"] == 2).unwrap();
    assert_eq!((p2["status"].clone(), p2["exitReason"].clone()), (json!("closed"), json!("target")), "{p2}");
    assert!(p2["pnl"].as_f64().unwrap() > 0.0);
    within_held(&t);
}

/// Every rung's risk to its own stop counts, as for any manual order; exit
/// plans in parts are for single orders and breakouts, refused on a ladder.
#[tokio::test]
async fn an_independent_ladder_is_checked_rung_by_rung() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 200.0).await;
    let gap = |qty: u32, stop: Value| with_entry(mbuy(B, qty, "limit", None, "intraday", None), json!({ "type": "ladder", "start": 199, "gap": 0.5, "gapUnit": "pct", "count": 10, "rungStop": stop }));
    // Cap 5,000: 1,000 shares 5% under each buy is ~9,700 at risk.
    let e = t.trade.order(gap(1000, json!({ "mode": "pct", "value": 5 }))).unwrap_err();
    assert!(e.1.starts_with("Risk "), "{}", e.1);
    let plan = with_plan(gap(100, json!({ "mode": "pct", "value": 1 })), json!({ "targets": [{ "price": 210, "pct": 50 }] }));
    assert!(t.trade.order(plan).unwrap_err().1.starts_with("Exit plans (targets in parts, a trail, breakeven, a time exit) are for single orders and breakouts"));
    let trail = with_plan(gap(100, json!({ "mode": "pct", "value": 1 })), json!({ "preset": "allAtTarget", "target": 205, "trail": { "kind": "pct", "value": 1 } }));
    assert!(t.trade.order(trail).unwrap_err().1.starts_with("Exit plans"));
    assert_eq!(t.trade.order(gap(100, json!({ "mode": "same", "value": 195 }))).unwrap_err().1, "Leg 5's stop (195.00) must be below its buy (195.00)");
    let both = ManualOrder { target: Some(210.0), ..with_entry(mbuy(B, 20, "limit", None, "intraday", None), json!({ "type": "ladder", "start": 199, "gap": 1, "gapUnit": "rs", "count": 2, "rungStop": { "mode": "pct", "value": 1 }, "rungTarget": { "mode": "pct", "value": 1 } })) };
    assert_eq!(t.trade.order(both).unwrap_err().1, "Send a target per leg or one target for all, not both");
    let off = with_entry(mbuy(B, 25, "limit", None, "intraday", None), json!({ "type": "ladder", "start": 199, "gap": 1, "gapUnit": "rs", "count": 2, "qtys": [10, 10], "rungStop": { "mode": "pct", "value": 1 } }));
    assert_eq!(t.trade.order(off).unwrap_err().1, "The legs' shares add up to 20, the order's qty is 25");
    let many = with_entry(mbuy(B, 21, "limit", None, "intraday", None), json!({ "type": "ladder", "start": 199, "gap": 0.1, "count": 21, "rungStop": { "mode": "pct", "value": 1 } }));
    assert_eq!(t.trade.order(many).unwrap_err().1, "A ladder has 2 to 20 legs");
    assert_eq!(t.paper_orders_open(), 0);
    // All at target alone is one target for every rung; twenty rungs are taken.
    let plain = with_plan(gap(100, json!({ "mode": "pct", "value": 1 })), json!({ "preset": "allAtTarget", "target": 205 }));
    let a = t.trade.order(plain).unwrap();
    assert!(a["rungs"].as_array().unwrap().iter().all(|r| r["target"] == 205.0), "{a}");
    let twenty = with_entry(mbuy(B, 40, "limit", None, "intraday", None), json!({ "type": "ladder", "start": 180, "gap": 0.1, "count": 20, "rungStop": { "mode": "rs", "value": 1 } }));
    let a = t.trade.order(twenty).unwrap();
    assert_eq!(a["rungs"].as_array().unwrap().len(), 20);
    // The old request shape (from, to, rungs and one stop) is a ladder of independent rungs on that stop.
    let old = with_entry(mbuy(B, 30, "limit", None, "intraday", Some(170.0)), json!({ "type": "ladder", "from": 178, "to": 176, "rungs": 3 }));
    let a = t.trade.order(old).unwrap();
    assert!(a["rungs"].as_array().unwrap().iter().all(|r| r["stop"] == 170.0 && r["positionId"].is_null()), "{a}");
}

/// A restart with rungs filled and waiting: each rung's position, stop and
/// target come back from book.json and go on.
#[tokio::test]
async fn independent_rungs_survive_a_restart() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 200.0).await;
    let o = with_entry(mbuy(B, 30, "limit", None, "intraday", None), json!({ "type": "ladder", "start": 199, "gap": 3, "gapUnit": "rs", "count": 3, "rungStop": { "mode": "rs", "value": 3 }, "rungTarget": { "mode": "same", "value": 203 } }));
    let id = t.trade.order(o).unwrap()["ladderId"].as_str().unwrap().to_string();
    t.tick(B, 10, 1, 0, 198.9).await;
    t.trade.flush().await;
    let book = std::fs::read_to_string(t.trade.store_dir().join("book.json")).unwrap();
    assert!(book.contains("\"independent\":true") && book.contains(&format!("\"ladder\":\"{id}\"")), "{book}");
    let before = (t.positions(), t.trade.entries_view(), t.paper_orders_open());
    t.trade = T::open_trade(&t.r, t.info.clone());
    t.trade.refresh_daily().await;
    t.timer(10, 1, 30).await;
    assert_eq!((t.positions(), t.trade.entries_view(), t.paper_orders_open()), before);
    assert_eq!(rung_positions(&t, B), [(1, 10, 199.0, 196.0, Some(203.0))]);
    // 195.9: rung 2 (196) buys and rung 1's stop (196) sells its own 10.
    t.tick(B, 10, 3, 0, 195.9).await;
    assert_eq!(rung_positions(&t, B), [(2, 10, 196.0, 193.0, Some(203.0))]);
    t.tick(B, 10, 4, 0, 203.0).await;
    assert!(rung_positions(&t, B).is_empty());
    assert_eq!(open_buys(&t, B), [(193.0, 10)], "rung 3 still waits");
    assert_eq!(paper_qty(&t, B, tradoor_brokers::Product::Intraday), 0);
}

// ---------------------------------------------------------------- manual order audit (the order ticket's workflow)

/// Finding 1: a limit at or over the market buys at once, at about the last
/// price, so its stop is checked against the last price, not the limit (a
/// stop between them was stopped out as it filled).
#[tokio::test]
async fn a_marketable_limit_needs_its_stop_under_the_last_price() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 200.0).await;
    let e = t.trade.order(mbuy(B, 10, "limit", Some(205.0), "intraday", Some(202.0))).unwrap_err();
    assert_eq!((e.0, e.1.as_str()), (axum::http::StatusCode::BAD_REQUEST, "The stop (202.00) must be below the last price (200.00): a buy at or above the market fills now, at about 200.00"));
    assert!(t.positions().is_empty());
    assert_eq!(t.paper_orders_open(), 0);
    // Under the last price: it fills at 200 and stays open on its stop.
    let a = t.trade.order(mbuy(B, 10, "limit", Some(205.0), "intraday", Some(198.0))).unwrap();
    assert_eq!(a["status"], "filled");
    let p = t.position(B);
    assert_eq!((p["status"].clone(), p["entry"].clone(), p["stop"].clone()), (json!("open"), json!(200.0), json!(198.0)), "{p}");
    // A limit under the market waits: its stop is checked against the limit, as before.
    assert!(t.trade.order(mbuy(A, 10, "limit", Some(95.0), "intraday", Some(96.0))).is_err());
}

/// Finding 1: a breakout buys at or above its level, so its stop is below the level.
#[tokio::test]
async fn a_breakout_needs_its_stop_under_the_level() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 199.0).await;
    for on in ["touch", "close5m"] {
        let e = t.trade.order(with_entry(mbuy(B, 10, "limit", None, "intraday", Some(200.5)), json!({ "type": "breakout", "level": 200, "buffer": 1, "on": on }))).unwrap_err();
        assert_eq!(e.1, "The stop (200.50) must be below the breakout level (200.00): the buy fills at or above the level", "{on}");
    }
    assert_eq!(t.paper_orders_open(), 0);
    assert!(t.trade.entries_view()["breakouts"].as_array().unwrap().is_empty());
    // A stop under the level but over the last price is fine: the buy only fills above the level.
    let a = t.trade.order(with_entry(mbuy(B, 10, "limit", None, "intraday", Some(199.5)), json!({ "type": "breakout", "level": 200, "buffer": 1, "on": "touch" }))).unwrap();
    assert_eq!(a["status"], "open", "{a}");
}

/// Finding 1: a ladder's rung at or over the last price buys now; its own
/// stop must be under the last price (the audit's gap ladder from 205 with the price at 200).
#[tokio::test]
async fn a_ladder_rung_over_the_last_price_needs_its_stop_under_it() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 200.0).await;
    let o = with_entry(mbuy(B, 20, "limit", None, "intraday", None), json!({ "type": "ladder", "start": 205, "gap": 1, "gapUnit": "rs", "count": 2, "rungStop": { "mode": "pct", "value": 1 } }));
    let e = t.trade.order(o).unwrap_err();
    assert_eq!((e.0, e.1.as_str()), (axum::http::StatusCode::BAD_REQUEST, "Leg 1 (205.00) is at or above the last price (200.00), so it buys now at about 200.00: its stop (202.95) must be below that"));
    assert!(t.positions().is_empty());
    assert_eq!(t.paper_orders_open(), 0);
    t.trade.flush().await;
    assert!(!t.journal(MON).iter().any(|l| l["type"] == "fill" || l["type"] == "closed"));
    // With stops under the last price both rungs fill at 200 and stay open.
    let o = with_entry(mbuy(B, 20, "limit", None, "intraday", None), json!({ "type": "ladder", "start": 205, "gap": 1, "gapUnit": "rs", "count": 2, "rungStop": { "mode": "pct", "value": 3 } }));
    t.trade.order(o).unwrap();
    assert_eq!(t.positions().iter().filter(|p| p["status"] == "open").count(), 2);
}

/// Finding 2: an MTF time exit is in the session: 15:30 or later is refused,
/// and a time that is due while NSE is shut (a book saved before) sells nothing then.
#[tokio::test]
async fn an_mtf_time_exit_never_sells_after_hours() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(A, 10, 0, 0, 100.0).await;
    let late = with_plan(mbuy(A, 10, "market", None, "mtf", Some(98.0)), json!({ "targets": [{ "price": 110, "pct": 50 }], "timeExit": { "at": "20:00" } }));
    let e = t.trade.order(late).unwrap_err();
    assert_eq!((e.0, e.1.as_str()), (axum::http::StatusCode::BAD_REQUEST, "The time exit (20:00) must be before the 15:30 close: nothing sells after it"));
    assert!(t.positions().is_empty());
    let ok = with_plan(mbuy(A, 10, "market", None, "mtf", Some(98.0)), json!({ "targets": [{ "price": 110, "pct": 50 }], "timeExit": { "at": "15:25" } }));
    t.trade.order(ok).unwrap();
    // As an older book could hold it: due at 20:00.
    t.trade.with(|i| i.st.positions[0].p.exit_plan.as_mut().unwrap().deadline = Some(ms(MON, 20, 0, 0)));
    t.timer(15, 36, 0).await;
    t.timer(20, 0, 1).await;
    t.timer(23, 0, 0).await;
    let p = t.position(A);
    assert_eq!((p["status"].clone(), p["qty"].clone()), (json!("open"), json!(10)), "{p}");
    assert_eq!(paper_qty(&t, A, tradoor_brokers::Product::Mtf), 10);
    assert!(t.trade.with(|i| i.broker.open_orders().iter().all(|o| o.request.side == tradoor_brokers::Side::Sell && o.request.kind == tradoor_brokers::OrderKind::Sl)), "only the stop works");
}

/// Finding 2: a time exit in bars counts the session's bars only. (The hub
/// makes no bars after the close; `on_bar5` skips any for an exit plan all the same.)
#[tokio::test]
async fn a_time_exit_in_bars_counts_session_bars_only() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(A, 15, 0, 0, 100.0).await;
    let o = with_plan(mbuy(A, 10, "market", None, "mtf", Some(98.0)), json!({ "targets": [{ "price": 110, "pct": 50 }], "timeExit": { "bars": 8 } }));
    t.trade.order(o).unwrap();
    // 15:01 to 15:59: five session bars (15:05 … 15:30), the rest after the close.
    t.walk(A, 15 * 60 + 1, 15 * 60 + 59, |_| 100.0).await;
    let bars = t.trade.with(|i| i.st.positions[0].p.exit_plan.as_ref().unwrap().bars);
    assert_eq!(bars, 5, "only session bars counted");
    assert_eq!(t.position(A)["status"], "open");
}

/// Finding 3: a manual trade in a Trade Plan stock (a single order, a
/// ladder's rung) leaves the plan item exactly as it would be without it.
#[tokio::test]
async fn a_manual_trade_leaves_the_plan_item_alone() {
    async fn day(manual: bool) -> (Option<super::service::ItemDay>, Value) {
        let mut t = T::new(settings(Mode::Confirm)).await;
        t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
        t.tick(A, 9, 16, 0, 99.0).await;
        if manual {
            t.trade.order(mbuy(A, 10, "market", None, "intraday", Some(97.0))).unwrap();
            let o = with_entry(mbuy(A, 20, "limit", None, "intraday", None), json!({ "type": "ladder", "start": 98, "gap": 1, "gapUnit": "rs", "count": 2, "rungStop": { "mode": "rs", "value": 1 } }));
            t.trade.order(o).unwrap();
        }
        // Rung 1 (98) fills, everything stops out; rung 2 (97) fills and stops out too.
        t.tick(A, 9, 20, 0, 96.0).await;
        t.tick(A, 9, 21, 0, 95.5).await;
        t.timer(9, 21, 30).await;
        t.tick(A, 9, 25, 0, 99.0).await;
        if manual {
            assert!(t.positions().iter().all(|p| p["status"] == "closed"), "{:?}", t.positions());
            assert!(t.positions().len() >= 2);
        }
        (t.trade.with(|i| i.st.items.get(A).cloned()), t.item(A).await)
    }
    let (with, with_view) = day(true).await;
    let (without, without_view) = day(false).await;
    assert_eq!(with, without);
    assert_eq!(with_view, without_view);
}

/// Finding 4: a later rung refused after an earlier rung filled as it was
/// placed: the filled rung keeps its stop, the rest are cancelled, and the
/// answer is a partial ladder with a warning (not a refusal to send again).
#[tokio::test]
async fn a_ladder_refused_after_a_rung_filled_keeps_that_rung_protected() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 200.0).await;
    // Rung 3's order is made to be refused: the paper broker answers a tag already used with that (rejected) order.
    let next = t.trade.with(|i| i.st.seq) + 1;
    let tag = format!("{}-BBB-{next}-r3:entry:3", super::store::ymd(MON));
    let req = tradoor_brokers::OrderRequest { market: B.into(), side: tradoor_brokers::Side::Buy, qty: 0, kind: tradoor_brokers::OrderKind::Limit, product: tradoor_brokers::Product::Intraday, price: Some(1.0), trigger: None, tag };
    assert_eq!(t.trade.with(|i| i.broker.place_order(req)).status, OrderStatus::Rejected);
    // Rung 1 at 201 is over the price: it fills at once; rung 2 (199) waits; rung 3 is refused.
    let o = with_entry(mbuy(B, 30, "limit", None, "intraday", None), json!({ "type": "ladder", "start": 201, "gap": 2, "gapUnit": "rs", "count": 3, "rungStop": { "mode": "rs", "value": 3 } }));
    let a = t.trade.order(ManualOrder { tag: Some("lad-1".into()), ..o.clone() }).unwrap();
    assert_eq!(a["status"], "partial", "{a}");
    let w = a["warnings"][0].as_str().unwrap();
    assert!(w.starts_with("Leg 3 was refused (The paper broker refused the order: ") && w.ends_with("Leg 1 filled as it was placed and keeps its stop; the other legs were cancelled, so this ladder is partial"), "{w}");
    let rungs: Vec<Value> = a["rungs"].as_array().unwrap().iter().map(|r| r["status"].clone()).collect();
    assert_eq!(rungs, [json!("filled"), json!("cancelled"), json!("cancelled")], "{a}");
    // The filled rung is protected at the broker; nothing else works.
    let p = t.position(B);
    assert_eq!((p["status"].clone(), p["qty"].clone(), p["stop"].clone()), (json!("open"), json!(10), json!(198.0)), "{p}");
    assert_eq!(stops_of(&t, B), [(tradoor_brokers::Product::Intraday, 10, 198.0)]);
    assert!(open_buys(&t, B).is_empty());
    t.trade.flush().await;
    assert!(t.journal(MON).iter().any(|l| l["type"] == "fill" && l["market"] == B), "the fill is journalled");
    // The same tag again is the same answer, not a second buy.
    let again = t.trade.order(ManualOrder { tag: Some("lad-1".into()), ..o }).unwrap();
    assert_eq!((again["repeat"].clone(), again["status"].clone()), (json!(true), json!("partial")));
    assert_eq!(paper_qty(&t, B, tradoor_brokers::Product::Intraday), 10);
}

/// Finding 5: an entry's figures change only once the broker takes the change.
#[tokio::test]
async fn a_refused_modify_leaves_the_entry_as_it_was() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 200.0).await;
    let o = ManualOrder { trigger: Some(201.0), ..mbuy(B, 10, "sl", Some(202.0), "intraday", Some(198.0)) };
    let id = t.trade.order(o).unwrap()["orderId"].as_str().unwrap().to_string();
    let before = t.trade.with(|i| i.st.pending[0].plan.clone());
    // A buy stop-limit's price under its trigger: the paper broker refuses it.
    assert!(t.trade.modify_order(&id, Some(200.5), None).is_err());
    assert_eq!(t.trade.with(|i| i.st.pending[0].plan.clone()), before);
    assert_eq!(before.entry_limit, 202.0);
    // A change the broker takes moves them.
    t.trade.modify_order(&id, Some(202.5), None).unwrap();
    assert_eq!(t.trade.with(|i| i.st.pending[0].plan.entry_limit), 202.5);
}

/// Finding 6: numbers from a request never overflow (a plain 400, no panic in a debug build).
#[tokio::test]
async fn huge_numbers_in_an_order_are_a_plain_refusal() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 200.0).await;
    let bad = |e: Result<Value, crate::api::ApiError>| {
        let e = e.unwrap_err();
        assert_eq!(e.0, axum::http::StatusCode::BAD_REQUEST, "{}", e.1);
        e.1
    };
    let qtys = with_entry(mbuy(B, 1, "limit", None, "intraday", None), json!({ "type": "ladder", "start": 199, "gap": 1, "gapUnit": "rs", "count": 2, "qtys": [4294967295u32, 2], "rungStop": { "mode": "pct", "value": 1 } }));
    assert_eq!(bad(t.trade.order(qtys)), "At most 1000000 shares an order");
    let range = with_entry(mbuy(B, 1, "limit", None, "intraday", None), json!({ "type": "ladder", "from": 199, "to": 190, "rungs": 2, "qtys": [4294967295u32, 2], "rungStop": { "mode": "pct", "value": 1 } }));
    assert_eq!(bad(t.trade.order(range)), "At most 1000000 shares an order");
    let wide = with_entry(mbuy(B, 10, "limit", None, "intraday", None), json!({ "type": "ladder", "from": 3e8, "to": 1, "rungs": 2, "rungStop": { "mode": "pct", "value": 1 } }));
    assert_eq!(bad(t.trade.order(wide)), "Prices must be at most ₹10,00,000");
    let levels = with_entry(mbuy(B, 10, "limit", None, "intraday", None), json!({ "type": "ladder", "levels": [{ "price": 2e8, "qty": 5 }, { "price": 199, "qty": 5 }], "rungStop": { "mode": "pct", "value": 1 } }));
    assert_eq!(bad(t.trade.order(levels)), "Prices must be at most ₹10,00,000");
    assert_eq!(bad(t.trade.order(mbuy(B, u32::MAX, "market", None, "intraday", Some(190.0)))), "At most 1000000 shares an order");
    assert_eq!(bad(t.trade.order(mbuy(B, 1, "limit", Some(5e9), "intraday", Some(190.0)))), "Prices must be at most ₹10,00,000");
    assert_eq!(bad(t.trade.order(with_entry(mbuy(B, 1, "limit", None, "intraday", Some(190.0)), json!({ "type": "breakout", "level": 4e9 })))), "Prices must be at most ₹10,00,000");
    assert_eq!(t.paper_orders_open(), 0);
}

/// Finding 7: targets go on the tick, up, everywhere; a buy that fills past
/// its target keeps its stop, gets no target, and says so (no silent drop).
#[tokio::test]
async fn targets_are_on_the_tick_and_a_fill_past_one_is_said() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 200.0).await;
    // A working entry keeps its target on the tick, from the order and from the target API.
    let o = ManualOrder { target: Some(210.01), ..mbuy(B, 10, "limit", Some(195.0), "intraday", Some(190.0)) };
    let pos = t.trade.order(o).unwrap()["positionId"].as_str().unwrap().to_string();
    assert_eq!(t.trade.with(|i| i.st.pending[0].target), Some(210.05));
    t.trade.set_target(&pos, Some(211.02)).unwrap();
    assert_eq!(t.trade.with(|i| i.st.pending[0].target), Some(211.05));
    // A market buy slipped past its target: filled, on its stop, no target, a warning and a journal line.
    t.trade.reset_paper_with(None, true, Some(10.0)).unwrap();
    t.tick(B, 10, 1, 0, 200.0).await;
    let a = t.trade.order(ManualOrder { target: Some(200.1), ..mbuy(B, 10, "market", None, "intraday", Some(195.0)) }).unwrap();
    assert_eq!(a["status"], "filled", "{a}");
    assert_eq!(a["warnings"], json!(["Filled at ₹200.20, at or past the target ₹200.10: no target set, the position is on its stop. Set a new target from Positions"]));
    let p = t.positions().into_iter().find(|p| p["id"] == a["positionId"]).unwrap();
    assert_eq!((p["status"].clone(), p["target"].clone(), p["stop"].clone()), (json!("open"), Value::Null, json!(195.0)), "{p}");
    t.trade.flush().await;
    assert!(t.journal(MON).iter().any(|l| l["type"] == "targetNotSet" && l["target"] == 200.1));
}

// ------------------------------------------------------------ trading-core audit

/// TC-1: a `book.json` that cannot be read is kept aside before the fresh
/// account's first save replaces it (the owner's positions and paper account
/// are never silently lost).
#[tokio::test]
async fn an_unreadable_book_is_kept_aside_not_overwritten() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 200.0).await;
    t.trade.order(mbuy(B, 10, "market", None, "intraday", Some(195.0))).unwrap();
    t.trade.flush().await;
    let dir = t.trade.store_dir().to_path_buf();
    let garbage = b"{\"generation\": 7, \"state\": {trunc";
    std::fs::write(dir.join("book.json"), garbage).unwrap();
    let again = T::open_trade(&t.r, t.info.clone());
    again.flush().await;
    let kept: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().starts_with("book.unreadable-")).collect();
    assert_eq!(kept.len(), 1, "the unreadable book is kept aside");
    assert_eq!(std::fs::read(kept[0].path()).unwrap(), garbage);
}

/// TC-2: a plain stop-limit (or SL-M) buy's stop must be under its trigger:
/// it fills at about the trigger, so a stop at or over it is refused at the
/// order, not met by an instant stop-out at the fill.
#[tokio::test]
async fn a_stop_buy_s_stop_must_be_under_its_trigger() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 199.0).await;
    let sl = ManualOrder { trigger: Some(201.0), ..mbuy(B, 10, "sl", Some(202.0), "intraday", Some(201.5)) };
    assert_eq!(t.trade.order(sl).unwrap_err().0, axum::http::StatusCode::BAD_REQUEST);
    let slm = ManualOrder { trigger: Some(201.0), ..mbuy(B, 10, "slm", None, "intraday", Some(201.0)) };
    assert_eq!(t.trade.order(slm).unwrap_err().0, axum::http::StatusCode::BAD_REQUEST);
    let ok = ManualOrder { trigger: Some(201.0), ..mbuy(B, 10, "sl", Some(202.0), "intraday", Some(198.0)) };
    t.trade.order(ok).unwrap();
}

/// TC-3: moving a working entry's trigger to or under its stop is refused.
#[tokio::test]
async fn an_entry_s_trigger_is_not_moved_under_its_stop() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 199.0).await;
    let o = ManualOrder { trigger: Some(201.0), ..mbuy(B, 100, "sl", Some(202.0), "intraday", Some(198.0)) };
    let id = t.trade.order(o).unwrap()["orderId"].as_str().unwrap().to_string();
    t.tick(B, 10, 1, 0, 196.5).await;
    assert_eq!(t.trade.modify_order(&id, None, Some(197.0)).unwrap_err().0, axum::http::StatusCode::CONFLICT);
    assert_eq!(t.trade.with(|i| i.broker.order(&tradoor_brokers::OrderId(id.clone())).unwrap().request.trigger), Some(201.0));
}

/// TC-4: moving a working entry up checks the book's limits (open risk,
/// daily loss) again, not only the one-trade cap.
#[tokio::test]
async fn moving_an_entry_up_checks_open_risk_again() {
    let mut t = T::new(Settings { open_risk_pct: 0.5, ..settings(Mode::Confirm) }).await;
    t.tick(B, 10, 0, 0, 199.0).await;
    t.trade.order(mbuy(B, 100, "limit", Some(190.0), "intraday", Some(170.0))).unwrap();
    let id = t.trade.order(mbuy(B, 100, "limit", Some(190.0), "intraday", Some(165.0))).unwrap()["orderId"].as_str().unwrap().to_string();
    // 2,000 + 3,300 > 5,000 (0.5% of 10 lakh).
    let err = t.trade.modify_order(&id, Some(198.0), None).unwrap_err();
    assert_eq!(err.0, axum::http::StatusCode::CONFLICT, "{}", err.1);
    assert_eq!(t.trade.with(|i| i.broker.order(&tradoor_brokers::OrderId(id.clone())).unwrap().request.price), Some(190.0));
    // Within the limits: moved.
    t.trade.modify_order(&id, Some(193.0), None).unwrap();
}

/// TC-5: a working manual entry counts the owner's own stop in the risk
/// book, not the rulebook's 1% floor under it.
#[tokio::test]
async fn a_working_manual_entry_risks_its_own_stop() {
    let mut t = T::new(Settings { open_risk_pct: 0.5, ..settings(Mode::Confirm) }).await;
    t.tick(B, 10, 0, 0, 199.0).await;
    // 1,000 at the owner's stop (1,900 at a 1% floor), then 3,500: 4,500 of 5,000.
    t.trade.order(mbuy(B, 1000, "limit", Some(190.0), "intraday", Some(189.0))).unwrap();
    t.trade.order(mbuy(B, 1000, "limit", Some(190.0), "intraday", Some(186.5))).unwrap();
    // A third over what is left is refused all the same.
    assert_eq!(t.trade.order(mbuy(B, 1000, "limit", Some(190.0), "intraday", Some(189.0))).unwrap_err().0, axum::http::StatusCode::CONFLICT);
}

/// The ticket's Split slider off even (docs/design/order-ticket.md v8): a range ladder sent with its ends and each
/// leg's shares (`qtys`) is placed leg by leg as sent; shares that do not add up to the order, or a count that is
/// not the legs', are refused with nothing placed.
#[tokio::test]
async fn a_range_ladder_split_off_even_places_each_leg_s_shares() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    t.tick(B, 10, 0, 0, 200.0).await;
    let short = with_entry(mbuy(B, 30, "limit", None, "intraday", None), json!({ "type": "ladder", "from": 199, "to": 181, "rungs": 3, "qtys": [5, 10, 14], "rungStop": { "mode": "pct", "value": 1 } }));
    assert!(t.trade.order(short).is_err(), "29 shares in the legs, 30 in the order");
    let count = with_entry(mbuy(B, 30, "limit", None, "intraday", None), json!({ "type": "ladder", "from": 199, "to": 181, "rungs": 3, "qtys": [15, 15], "rungStop": { "mode": "pct", "value": 1 } }));
    assert!(t.trade.order(count).is_err(), "two quantities for three legs");
    assert!(open_buys(&t, B).is_empty(), "nothing placed by a refusal");
    let o = with_entry(mbuy(B, 30, "limit", None, "intraday", None), json!({ "type": "ladder", "from": 199, "to": 181, "rungs": 3, "qtys": [5, 10, 15], "rungStop": { "mode": "pct", "value": 1 } }));
    t.trade.order(o).unwrap();
    assert_eq!(open_buys(&t, B), [(199.0, 5), (190.0, 10), (181.0, 15)]);
}


// ---------------------------------------------------------------- the market regime's sizing

/// A regime report as regime.rs serves it: `state` most likely, as of `day`.
fn regime_report(day: IstDate, state: &str, mult: f64) -> axum::body::Bytes {
    let p = |s: &str| if s == state { 0.7 } else { 0.15 };
    format!(
        r#"{{"status":"ready","note":null,"asOf":{},"today":{{"state":"{state}","label":"x","probs":{{"up":{},"choppy":{},"down":{}}},"days":4,"typicalDays":12.0,"switchWeek":0.2,"score":50,"multiplier":{mult},"headline":"h"}},"history":[],"validation":null,"model":null,"multipliers":{{"up":1.0,"choppy":0.6,"down":0.3}}}}"#,
        day.utc_midnight_ms(),
        p("up"),
        p("choppy"),
        p("down")
    )
    .into()
}

const FRI: IstDate = IstDate(MON.0 - 3);

/// Auto mode's entry in A at the 10:00 bar, with the switch and the report given.
async fn auto_entry(on: bool, report: Option<axum::body::Bytes>) -> T {
    let mut t = T::new(Settings { mode: Mode::Auto, regime_scale: on, ..Settings::default() }).await;
    *t.info.regime.lock().unwrap() = report;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    t
}

#[tokio::test]
async fn auto_mode_sizes_by_the_regime_with_the_switch_on() {
    // 1,818 shares by risk (5,000 / 2.75); × 0.6 → 1,090; × 0.3 → 545.
    for (on, state, mult, want) in [(false, "choppy", 0.6, 1818), (false, "down", 0.3, 1818), (true, "up", 1.0, 1818), (true, "choppy", 0.6, 1090), (true, "down", 0.3, 545)] {
        let t = auto_entry(on, Some(regime_report(FRI, state, mult))).await;
        let p = t.position(A);
        assert_eq!((p["status"].clone(), p["qty"].clone()), (json!("open"), json!(want)), "{on} {state}: {p}");
        t.trade.flush().await;
        let lines = t.journal(MON);
        let order = lines.iter().find(|l| l["type"] == "entryOrder").unwrap();
        let ticket = lines.iter().find(|l| l["type"] == "ticket").unwrap();
        if on {
            let want_regime = json!({ "state": state, "probability": 0.7, "multiplier": mult, "fullQty": 1818 });
            assert_eq!(p["regime"], want_regime, "the position keeps it");
            assert_eq!(order["regime"], want_regime, "the order's line");
            assert_eq!(ticket["regime"], want_regime, "the sized plan's line");
            assert_eq!(order["origin"], "auto");
            let rec = crate::journal::auto::AutoJournal::new(&t.r.dir, None, Arc::new(tradoor_brokers::now_ms)).fresh().records[0].clone();
            assert_eq!(rec.regime.map(|g| g.words()).as_deref(), Some(format!("Regime: {} ×{}", tradoor_engine::RegimeState::parse(state).unwrap().name(), mult).as_str()), "the Journal says it");
            // Its working entry order said it too, before the fill: the orders list's row.
        } else {
            assert!(p.get("regime").is_none(), "off: nothing recorded: {p}");
            assert!(order.get("regime").is_none() && ticket.get("regime").is_none());
        }
    }
}

#[tokio::test]
async fn auto_mode_sizes_at_one_without_a_regime_in_force() {
    let short: axum::body::Bytes = r#"{"status":"short","note":"more history","asOf":1,"today":null,"history":[],"validation":null,"model":null,"multipliers":{"up":1,"choppy":0.6,"down":0.3}}"#.into();
    let cases = [
        ("missing", None),
        ("short", Some(short)),
        // Mon 7th: Tue, Wed, Thu, Fri, Mon is five trading days old.
        ("stale", Some(regime_report(IstDate(MON.0 - 7), "down", 0.3))),
        // Today's, during today's session: of a close still to come.
        ("future", Some(regime_report(MON, "down", 0.3))),
        ("unreadable", Some(axum::body::Bytes::from_static(b"{\"status\":\"ready\"}"))),
    ];
    for (why, report) in cases {
        let t = auto_entry(true, report).await;
        let p = t.position(A);
        assert_eq!(p["qty"], 1818, "{why}: the rules' own size");
        assert!(p.get("regime").is_none(), "{why}");
        assert!(t.trade.regime_in_force().is_err(), "{why}");
    }
    // Three trading days old still sizes (Wed 9th → Thu, Fri, Mon).
    let t = auto_entry(true, Some(regime_report(IstDate(MON.0 - 5), "down", 0.3))).await;
    assert_eq!(t.position(A)["qty"], 545);
}

#[tokio::test]
async fn a_confirm_ticket_is_sized_by_the_regime_and_never_above_it() {
    let mut t = T::new(Settings { mode: Mode::Confirm, regime_scale: true, ..Settings::default() }).await;
    *t.info.regime.lock().unwrap() = Some(regime_report(FRI, "choppy", 0.6));
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    let tk = t.trade.tickets_view()[0].clone();
    assert_eq!(tk["qty"], 1090);
    assert_eq!(tk["regime"]["state"], "choppy");
    assert_eq!(tk["regime"]["fullQty"], 1818);
    // More than the scaled ticket is refused; the ticket's own is placed, with the regime kept.
    let id = tk["id"].as_str().unwrap().to_string();
    assert_eq!(t.trade.confirm(&id, Some(1818)).unwrap_err().0, axum::http::StatusCode::BAD_REQUEST);
    t.trade.confirm(&id, None).unwrap();
    let p = t.position(A);
    assert_eq!((p["qty"].clone(), p["regime"]["multiplier"].clone()), (json!(1090), json!(0.6)));
    // A manual order the ticket sized by the regime (Size by risk) keeps the regime with its working order and position;
    // one sized by hand does not.
    t.tick(B, 10, 6, 0, 200.0).await;
    let o = t.trade.order(ManualOrder { regime_sized: true, ..mbuy(B, 50, "limit", Some(195.0), "intraday", Some(190.0)) }).unwrap();
    let id = o["orderId"].as_str().unwrap().to_string();
    let row = t.trade.orders_view().as_array().unwrap().iter().find(|r| r["id"] == id.as_str()).cloned().unwrap();
    assert_eq!(row["regime"]["state"], "choppy", "{row}");
    assert!(row["regime"].get("fullQty").is_none(), "the web's sizing: the full size is not the server's to say");
    let o = t.trade.order(mbuy(B, 50, "limit", Some(194.0), "intraday", Some(190.0))).unwrap();
    let row = t.trade.orders_view().as_array().unwrap().iter().find(|r| r["id"] == o["orderId"]).cloned().unwrap();
    assert!(row["regime"].is_null(), "{row}");
}

#[tokio::test]
async fn the_switch_is_the_owners_and_survives_a_restart() {
    use axum::http::HeaderMap;
    use tradoor_brokers::BoxFuture;

    use super::api::{router, Auth, TradeApi};
    use crate::brokers::Caller;

    let mut t = T::new(settings(Mode::Confirm)).await;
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
    let url = format!("http://{addr}/api/trade/settings");
    let put = |who: Option<&str>, body: Value| {
        let mut r = http.put(&url).header("content-type", "application/json").body(body.to_string());
        if let Some(w) = who {
            r = r.header("x-who", w);
        }
        r.send()
    };
    // Off unless turned on.
    let s: Value = http.get(&url).header("x-who", "owner").send().await.unwrap().text().await.unwrap().parse().unwrap();
    assert_eq!(s["regimeScale"], false);
    // Nobody but the owner turns it on.
    assert_eq!(put(None, json!({ "regimeScale": true })).await.unwrap().status(), reqwest::StatusCode::UNAUTHORIZED);
    assert_eq!(put(Some("other"), json!({ "regimeScale": true })).await.unwrap().status(), reqwest::StatusCode::FORBIDDEN);
    assert!(!t.trade.settings().regime_scale);
    // The owner's switch alone: nothing else moves.
    let before = t.trade.settings();
    let res = put(Some("owner"), json!({ "regimeScale": true })).await.unwrap();
    assert_eq!(res.status(), reqwest::StatusCode::OK);
    assert_eq!(res.text().await.unwrap().parse::<Value>().unwrap()["regimeScale"], true);
    assert_eq!(t.trade.settings(), Settings { regime_scale: true, ..before.clone() });
    assert_eq!(put(Some("owner"), json!({ "regimeScale": "yes" })).await.unwrap().status(), reqwest::StatusCode::BAD_REQUEST);
    // A full settings save that leaves it out keeps it.
    let mut full = serde_json::to_value(&before).unwrap();
    full.as_object_mut().unwrap().remove("regimeScale");
    full["riskPct"] = json!(0.4);
    assert_eq!(put(Some("owner"), full).await.unwrap().status(), reqwest::StatusCode::OK);
    assert!(t.trade.settings().regime_scale);
    // Kept across a restart.
    t.trade.flush().await;
    t.trade = T::open_trade(&t.r, t.info.clone());
    assert!(t.trade.settings().regime_scale);
    assert_eq!(t.trade.settings().risk_pct, 0.4);
}

#[tokio::test]
async fn a_scaled_ticket_confirmed_after_the_switch_is_off_keeps_its_size_and_says_why() {
    let mut t = T::new(Settings { mode: Mode::Confirm, regime_scale: true, ..Settings::default() }).await;
    *t.info.regime.lock().unwrap() = Some(regime_report(FRI, "down", 0.3));
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    let tk = t.trade.tickets_view()[0].clone();
    assert_eq!(tk["qty"], 545);
    t.trade.put_settings(Settings { mode: Mode::Confirm, ..Settings::default() }).unwrap();
    t.trade.confirm(tk["id"].as_str().unwrap(), None).unwrap();
    let p = t.position(A);
    assert_eq!(p["qty"], 545, "never more than the ticket offered");
    assert_eq!(p["regime"]["state"], "down", "the ticket's regime set its size: kept");
}

// ---------------------------------------------------------------- the market regime's sizing: review (independent reviewer)

/// A manual order sent before any bar or timer has read the report (just after a restart) is stamped by the
/// report the server holds now, not by none.
#[tokio::test]
async fn a_regime_sized_manual_order_reads_the_report_held_now() {
    let mut t = T::new(Settings { mode: Mode::Confirm, regime_scale: true, ..Settings::default() }).await;
    t.tick(B, 10, 0, 0, 200.0).await;
    // The report is built only now: no bar has closed and no timer run since.
    *t.info.regime.lock().unwrap() = Some(regime_report(FRI, "down", 0.3));
    let o = t.trade.order(ManualOrder { regime_sized: true, ..mbuy(B, 15, "limit", Some(195.0), "intraday", Some(190.0)) }).unwrap();
    let row = t.trade.orders_view().as_array().unwrap().iter().find(|r| r["id"] == o["orderId"]).cloned().unwrap();
    assert_eq!(row["regime"]["state"], "down", "{row}");
    assert_eq!(row["qty"], 15, "the web's shares as sent: never scaled again by the server");
}

/// A ladder the chart ticket sized by risk with the regime: every leg keeps the regime, and its shares are the ones sent.
#[tokio::test]
async fn a_regime_sized_ladder_keeps_the_regime_on_every_leg_and_its_shares() {
    let mut t = T::new(Settings { mode: Mode::Confirm, regime_scale: true, ..Settings::default() }).await;
    *t.info.regime.lock().unwrap() = Some(regime_report(FRI, "choppy", 0.6));
    t.tick(B, 10, 0, 0, 200.0).await;
    let o = with_entry(ManualOrder { regime_sized: true, ..mbuy(B, 30, "limit", None, "intraday", None) }, json!({ "type": "ladder", "from": 199, "to": 181, "rungs": 3, "qtys": [5, 10, 15], "rungStop": { "mode": "pct", "value": 1 } }));
    t.trade.order(o).unwrap();
    assert_eq!(open_buys(&t, B), [(199.0, 5), (190.0, 10), (181.0, 15)], "the shares sent, not scaled again");
    let rows: Vec<Value> = t.trade.orders_view().as_array().unwrap().iter().filter(|r| r["market"] == B && r["side"] == "buy").cloned().collect();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|r| r["regime"]["state"] == "choppy"), "{rows:?}");
    // The same ladder sent without the flag: nothing recorded.
    let o = with_entry(mbuy(B, 30, "limit", None, "intraday", None), json!({ "type": "ladder", "from": 198, "to": 180, "rungs": 3, "qtys": [5, 10, 15], "rungStop": { "mode": "pct", "value": 1 } }));
    t.trade.order(o).unwrap();
    let rows: Vec<Value> = t.trade.orders_view().as_array().unwrap().iter().filter(|r| r["market"] == B && r["side"] == "buy" && r["price"] == 198.0).cloned().collect();
    assert!(rows.iter().all(|r| r["regime"].is_null()), "{rows:?}");
}

/// A choppy ×0.6 ticket confirmed once the report says uptrend ×1: the ticket's shares, and the ticket's regime
/// (what sized them), not the uptrend's ×1.
#[tokio::test]
async fn a_scaled_ticket_confirmed_after_the_regime_changed_keeps_the_regime_that_sized_it() {
    let mut t = T::new(Settings { mode: Mode::Confirm, regime_scale: true, ..Settings::default() }).await;
    *t.info.regime.lock().unwrap() = Some(regime_report(FRI, "choppy", 0.6));
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    let tk = t.trade.tickets_view()[0].clone();
    assert_eq!(tk["qty"], 1090);
    *t.info.regime.lock().unwrap() = Some(regime_report(FRI, "up", 1.0));
    t.trade.confirm(tk["id"].as_str().unwrap(), None).unwrap();
    let p = t.position(A);
    assert_eq!(p["qty"], 1090, "never more than the ticket offered");
    assert_eq!((p["regime"]["state"].clone(), p["regime"]["multiplier"].clone()), (json!("choppy"), json!(0.6)), "{p}");
}

/// A ticket sized without the regime and confirmed once a downtrend is in force: sized down at the confirm, with the regime now.
#[tokio::test]
async fn an_unscaled_ticket_confirmed_once_a_regime_is_in_force_is_sized_down() {
    let mut t = T::new(Settings { mode: Mode::Confirm, regime_scale: true, ..Settings::default() }).await;
    t.plan(&[(A, ItemMode::Inherit, ItemProduct::Auto)]).await;
    t.breakout_a().await;
    let tk = t.trade.tickets_view()[0].clone();
    assert_eq!(tk["qty"], 1818);
    assert!(tk.get("regime").is_none());
    *t.info.regime.lock().unwrap() = Some(regime_report(FRI, "down", 0.3));
    t.trade.confirm(tk["id"].as_str().unwrap(), None).unwrap();
    let p = t.position(A);
    assert_eq!(p["qty"], 545, "the re-check at the confirm sizes by the regime now");
    assert_eq!(p["regime"]["state"], "down");
}

/// The regime kept with a position survives a restart.
#[tokio::test]
async fn the_regime_on_a_position_survives_a_restart() {
    let mut t = auto_entry(true, Some(regime_report(FRI, "choppy", 0.6))).await;
    let before = t.position(A);
    assert_eq!(before["regime"]["state"], "choppy");
    t.trade.flush().await;
    t.trade = T::open_trade(&t.r, t.info.clone());
    let after = t.position(A);
    assert_eq!(after["regime"], before["regime"], "{after}");
    assert_eq!(after["qty"], 1090);
}

/// A list made in the evening for the next session is the day's own plan when it
/// starts, however long (up to the limit), and the evening's own day keeps its list.
#[tokio::test]
async fn a_list_made_the_evening_before_is_there_in_the_morning() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    let item = |m: String| PlanItem { market: m, mode: ItemMode::Inherit, product: ItemProduct::Auto, benched: false };
    let many: Vec<PlanItem> = (0..super::service::MAX_ITEMS).map(|i| item(format!("index:S{i}_NS"))).collect();
    t.trade.put_plan(MON, vec![item(A.into())]).await.unwrap();
    t.trade.put_plan(MON.add_days(1), many.clone()).await.unwrap();
    assert_eq!(t.trade.plan_of(MON).await.items.len(), 1);
    // By the server's own calendar: today with its close, and the next session.
    assert_eq!(t.trade.plan_view(MON).await["sessions"], json!({ "days": ["2026-12-14", "2026-12-15"], "close": ms(MON, 15, 30, 0) }));
    let over = many.iter().cloned().chain([item(A.into())]).collect();
    assert_eq!(t.trade.put_plan(MON.add_days(1), over).await.unwrap_err().0, axum::http::StatusCode::BAD_REQUEST);
    // Midnight, with the save not waited for.
    t.day = MON.add_days(1);
    t.timer(0, 0, 0).await;
    assert_eq!(t.trade.plan_of(MON.add_days(1)).await.items.len(), super::service::MAX_ITEMS);
    assert_eq!(t.trade.with(|i| i.markets()).len(), super::service::MAX_ITEMS);
}

/// A stock on the bench takes no new entry of the rules' own, whatever its mode, and keeps that mode for its return.
#[tokio::test]
async fn a_benched_stock_is_off_for_new_entries_and_comes_back_as_it_was() {
    let mut t = T::new(settings(Mode::Auto)).await;
    let item = |benched: bool| PlanItem { market: A.into(), mode: ItemMode::Auto, product: ItemProduct::Mis, benched };
    t.trade.put_plan(MON, vec![item(true)]).await.unwrap();
    t.breakout_a().await;
    assert!(t.positions().is_empty() && t.paper_orders_open() == 0, "auto, on every condition, and benched");
    let v = t.item(A).await;
    assert_eq!((v["benched"].clone(), v["mode"].clone(), v["product"].clone(), v["state"]["status"].clone()), (json!(true), json!("auto"), json!("mis"), json!("skipped")));
    assert!(v["state"]["reason"].as_str().unwrap().starts_with("On the bench"), "{v}");
    // Brought back: the next 5-min close is its entry, in the mode it had.
    t.trade.put_plan(MON, vec![item(false)]).await.unwrap();
    t.tick(A, 10, 9, 0, 101.7).await;
    assert_eq!(t.item(A).await["state"]["status"], "armed", "weighed again from the next tick");
    t.tick(A, 10, 10, 5, 101.7).await;
    let p = t.position(A);
    assert_eq!(p["status"], "open");
    // Benched while in the trade: the position and its stop go on, and the stop takes it out.
    let stops = t.paper_orders_open();
    t.trade.put_plan(MON, vec![item(true)]).await.unwrap();
    assert_eq!((t.position(A)["status"].clone(), t.position(A)["stop"].clone(), t.paper_orders_open()), (json!("open"), p["stop"].clone(), stops));
    assert_eq!(t.item(A).await["state"]["status"], "in-trade");
    t.tick(A, 10, 12, 0, p["stop"].as_f64().unwrap() - 0.05).await;
    let done = t.position(A);
    assert_eq!((done["status"].clone(), done["exitReason"].clone()), (json!("closed"), json!("stop")));
    // No re-entry from the bench after the stop-out.
    t.tick(A, 10, 16, 0, 102.0).await;
    t.tick(A, 10, 20, 5, 102.2).await;
    assert_eq!(t.positions().len(), 1);
}

/// Benching withdraws a ticket not confirmed yet and cancels the rules' own unfilled entry; the owner's manual order stays.
#[tokio::test]
async fn benching_withdraws_the_ticket_and_the_unfilled_entry() {
    let mut t = T::new(settings(Mode::Confirm)).await;
    let item = |m: &str, benched: bool| PlanItem { market: m.into(), mode: ItemMode::Inherit, product: ItemProduct::Auto, benched };
    t.trade.put_plan(MON, vec![item(A, false), item(B, false)]).await.unwrap();
    t.tick(B, 9, 16, 0, 199.0).await;
    t.breakout_a().await;
    let id = t.trade.tickets_view()[0]["id"].as_str().unwrap().to_string();
    // Two limit buys under the market in B: one taken as the rules' own, one the owner's.
    for price in [195.0, 194.0] {
        t.trade.order(mbuy(B, 10, "limit", Some(price), "intraday", Some(190.0))).unwrap();
    }
    t.trade.with(|i| i.st.pending[0].manual = false);
    t.trade.put_plan(MON, vec![item(A, true), item(B, true)]).await.unwrap();
    assert_eq!(t.trade.tickets_view(), json!([]));
    assert_eq!(t.trade.confirm(&id, None).unwrap_err().0, axum::http::StatusCode::NOT_FOUND);
    assert_eq!(t.trade.with(|i| i.st.pending.iter().map(|e| (e.manual, e.plan.entry_limit)).collect::<Vec<_>>()), [(true, 194.0)]);
    assert_eq!(t.paper_orders_open(), 1);
    t.trade.flush().await;
    let kinds: Vec<Value> = t.journal(MON).into_iter().filter(|v| ["ticketWithdrawn", "entryCancelled"].contains(&v["type"].as_str().unwrap_or(""))).collect();
    assert_eq!(kinds.len(), 2, "{kinds:?}");
    assert!(kinds.iter().any(|v| v["type"] == "ticketWithdrawn" && v["ticketId"] == id.as_str()) && kinds.iter().any(|v| v["benched"] == true && v["market"] == B));
    // Brought back at once: no old ticket with it.
    t.trade.put_plan(MON, vec![item(A, false), item(B, false)]).await.unwrap();
    assert_eq!(t.trade.tickets_view(), json!([]));
}

/// The bench is a field of its own: kept in the day's file, and a file from before it reads with nobody benched.
#[tokio::test]
async fn the_bench_is_kept_and_older_plans_read_unchanged() {
    let old: super::service::Plan = serde_json::from_str(r#"{"date":"2026-12-14","items":[{"market":"index:AAA_NS","mode":"off","product":"swing"}]}"#).unwrap();
    assert_eq!(old.items, [PlanItem { market: A.into(), mode: ItemMode::Off, product: ItemProduct::Swing, benched: false }]);
    let mut t = T::new(settings(Mode::Auto)).await;
    let day = MON.add_days(1);
    let list = vec![PlanItem { market: A.into(), mode: ItemMode::Auto, product: ItemProduct::Auto, benched: true }, PlanItem { market: B.into(), mode: ItemMode::Inherit, product: ItemProduct::Auto, benched: false }];
    t.trade.put_plan(day, list.clone()).await.unwrap();
    t.day = day;
    t.timer(0, 0, 0).await;
    assert_eq!(t.trade.plan_of(day).await.items, list);
    // After a restart too; the feed takes those trading before those benched.
    t.trade.flush().await;
    t.trade = T::open_trade(&t.r, t.info.clone());
    assert_eq!(t.trade.plan_of(day).await.items, list);
    assert_eq!(t.trade.with(|i| i.markets()), [B, A]);
}

/// Daily bars drifting by `up` a day over a two-day swing, oldest first.
fn drifting(n: i32, up: f64) -> Vec<Candle> {
    (0..n)
        .map(|i| {
            let c = 100.0 * (1.0 + up).powi(i) * if i % 2 == 0 { 1.01 } else { 1.0 };
            Candle { open: c, high: c * 1.01, low: c * 0.99, close: c, volume: 1e6, ..Candle::default() }
        })
        .collect()
}

#[tokio::test]
async fn a_list_is_ranked_at_the_last_completed_close() {
    let mut t = T::new(settings(Mode::Auto)).await;
    let names = ["index:FALL_NS", "index:RISE_NS", "index:NEWCO_NS", "index:FLAT_NS", "index:NONE_NS"];
    for (m, bars) in names.iter().zip([drifting(90, -0.004), drifting(90, 0.004), drifting(30, 0.02), drifting(90, 0.0), vec![]]) {
        t.info.daily.lock().unwrap().insert(m.to_string(), bars);
    }
    let items = |b: bool| names.map(|m| PlanItem { market: m.into(), mode: ItemMode::Inherit, product: ItemProduct::Auto, benched: b }).to_vec();
    t.trade.put_plan(MON, items(true)).await.unwrap();
    let v = t.trade.strength_view(MON).await;
    // Friday's close; the bench does not change who is ranked, nor does ranking change the bench.
    assert_eq!((v["asOf"].clone(), v["expected"].clone(), v["ranked"].clone()), (json!("2026-12-11"), json!("2026-12-11"), json!(3)));
    let of = |v: &Value, k: &str| v["rows"].as_array().unwrap().iter().map(|r| r[k].clone()).collect::<Vec<_>>();
    assert_eq!(of(&v, "order"), [json!(3), json!(1), json!(4), json!(2), json!(5)]);
    assert_eq!(of(&v, "score"), [json!(0.0), json!(100.0), Value::Null, json!(50.0), Value::Null]);
    assert_eq!(v["rows"][1]["ranks"], json!([100.0, 100.0, 100.0]));
    assert!(v["rows"][2]["unranked"].as_str().unwrap().contains("traded on 30 of the last 64"), "{v}");
    assert_eq!(v["rows"][4]["unranked"], "No close on 2026-12-11");
    assert!(t.trade.plan_of(MON).await.items.iter().all(|i| i.benched));
    // The next session's list, asked while Monday trades: still Friday's close, never Monday's part-formed bar.
    let tue = MON.add_days(1);
    t.trade.put_plan(tue, items(false)).await.unwrap();
    t.timer(14, 0, 0).await;
    assert_eq!(t.trade.strength_view(tue).await["asOf"], "2026-12-11");
    // After the close but before Monday's file is in: Friday's still, and it says which it waits for.
    *t.info.last_day.lock().unwrap() = Some(MON.add_days(-3));
    t.timer(15, 31, 0).await;
    let v = t.trade.strength_view(tue).await;
    assert_eq!((v["asOf"].clone(), v["expected"].clone()), (json!("2026-12-11"), json!("2026-12-14")));
    // Then it comes, and is read within a minute.
    *t.info.last_day.lock().unwrap() = Some(MON);
    assert_eq!(t.trade.strength_view(tue).await["asOf"], "2026-12-11", "kept for a minute");
    t.timer(15, 32, 1).await;
    assert_eq!(t.trade.strength_view(tue).await["asOf"], "2026-12-14");
    assert_eq!(t.trade.strength_view(MON.add_days(8)).await["rows"], json!([]), "a day with no list");
}

/// A day's file landing between the reads of a list's stocks: those a day behind are read again at once, and what
/// still lacks the day is ranked with the rest at the session before, not left without a rank.
#[tokio::test]
async fn a_list_is_ranked_at_one_close_while_a_day_s_file_lands() {
    let mut t = T::new(settings(Mode::Auto)).await;
    let names = ["index:S1_NS", "index:S2_NS", "index:S3_NS", "index:S4_NS"];
    for (k, m) in names.iter().enumerate() {
        t.info.daily.lock().unwrap().insert(m.to_string(), drifting(90, 0.001 * k as f64));
    }
    let tue = MON.add_days(1);
    let list = |n: usize| names[..n].iter().map(|m| PlanItem { market: m.to_string(), mode: ItemMode::Inherit, product: ItemProduct::Auto, benched: false }).collect::<Vec<_>>();
    *t.info.last_day.lock().unwrap() = Some(MON);
    t.timer(15, 50, 0).await;
    // Read before the file came in for two of them, the other two after: the first two are read again.
    t.info.behind.lock().unwrap().extend([(names[0].to_string(), 1), (names[1].to_string(), 1)]);
    t.trade.put_plan(tue, list(4)).await.unwrap();
    let v = t.trade.strength_view(tue).await;
    assert_eq!((v["asOf"].clone(), v["ranked"].clone()), (json!("2026-12-14"), json!(4)));
    // The same with the stale ones kept from an earlier answer, pasted with new names a moment later.
    t.trade = T::open_trade(&t.r, t.info.clone());
    t.info.behind.lock().unwrap().extend([(names[0].to_string(), 1), (names[1].to_string(), 1)]);
    t.trade.put_plan(tue, list(2)).await.unwrap();
    assert_eq!(t.trade.strength_view(tue).await["asOf"], "2026-12-11");
    t.trade.put_plan(tue, list(4)).await.unwrap();
    let v = t.trade.strength_view(tue).await;
    assert_eq!((v["asOf"].clone(), v["ranked"].clone()), (json!("2026-12-14"), json!(4)));
    // Half of them without the day however often read: all four ranked at Friday's close, nobody "No close".
    t.trade = T::open_trade(&t.r, t.info.clone());
    t.info.behind.lock().unwrap().extend([(names[0].to_string(), 99), (names[1].to_string(), 99)]);
    let v = t.trade.strength_view(tue).await;
    assert_eq!((v["asOf"].clone(), v["expected"].clone(), v["ranked"].clone()), (json!("2026-12-11"), json!("2026-12-14"), json!(4)));
}

/// A page from before the bench sends no `benched`: the list is saved with each stock's bench as it was, today's
/// and another day's.
#[tokio::test]
async fn an_older_page_does_not_empty_the_bench() {
    let t = T::new(settings(Mode::Auto)).await;
    for day in [MON, MON.add_days(1)] {
        t.trade.put_plan(day, vec![PlanItem { market: A.into(), mode: ItemMode::Inherit, product: ItemProduct::Auto, benched: true }]).await.unwrap();
        let ask: Vec<PlanAsk> = serde_json::from_value(json!([{ "market": A, "mode": "auto", "product": "mis" }, { "market": B }])).unwrap();
        t.trade.put_plan(day, ask).await.unwrap();
        let of = |p: super::service::Plan| p.items.into_iter().map(|i| (i.market, i.mode, i.benched)).collect::<Vec<_>>();
        assert_eq!(of(t.trade.plan_of(day).await), [(A.to_string(), ItemMode::Auto, true), (B.to_string(), ItemMode::Inherit, false)], "{day}");
        // Said outright, it is what it says.
        let ask: Vec<PlanAsk> = serde_json::from_value(json!([{ "market": A, "benched": false }, { "market": B, "benched": true }])).unwrap();
        t.trade.put_plan(day, ask).await.unwrap();
        assert_eq!(of(t.trade.plan_of(day).await).iter().map(|i| i.2).collect::<Vec<_>>(), [false, true]);
    }
}

/// The server going down after a stock is benched and before the book is saved: the entry still in the book is
/// cancelled as it opens; the owner's own order is left.
#[tokio::test]
async fn a_benched_stock_s_entry_does_not_come_back_with_a_restart() {
    let mut t = T::new(settings(Mode::Auto)).await;
    let item = |benched: bool| PlanItem { market: B.into(), mode: ItemMode::Auto, product: ItemProduct::Auto, benched };
    t.trade.put_plan(MON, vec![item(false)]).await.unwrap();
    t.tick(B, 9, 16, 0, 199.0).await;
    for price in [195.0, 194.0] {
        t.trade.order(mbuy(B, 10, "limit", Some(price), "intraday", Some(190.0))).unwrap();
    }
    t.trade.with(|i| i.st.pending[0].manual = false);
    t.timer(9, 17, 0).await;
    t.trade.flush().await;
    // The day's file says benched; the book is from before.
    let path = t.trade.store_dir().join("plan").join(format!("{}.json", super::store::ymd(MON)));
    std::fs::write(&path, serde_json::to_vec(&super::service::Plan { date: MON.to_string(), items: vec![item(true)] }).unwrap()).unwrap();
    assert_eq!(t.paper_orders_open(), 2);
    t.trade = T::open_trade(&t.r, t.info.clone());
    assert_eq!(t.trade.with(|i| i.st.pending.iter().map(|e| (e.manual, e.plan.entry_limit)).collect::<Vec<_>>()), [(true, 194.0)]);
    assert_eq!(t.paper_orders_open(), 1);
    t.trade.flush().await;
    assert!(t.journal(MON).iter().any(|l| l["type"] == "entryCancelled" && l["benched"] == true));
}
