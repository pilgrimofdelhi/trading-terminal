//! Time-of-day relative volume, and `GET /api/rvol?markets=`.
//!
//! RVol is today's volume so far over the average of the last 20 regular
//! sessions' volume at the same time of day (the maths: `tradoor_brokers::rvol`).
//! The trading rulebook enters only at RVol ≥ 2.
//!
//! - **Baselines.** Per market, once a day: from the stored 5m bars of the
//!   regular sessions before today (special sessions, e.g. Muhurat trading,
//!   are left out; up to 30 looked at, the latest 20 usable averaged, at least
//!   10). Worked out when a market is first asked for, and for every market
//!   the live feed streams once the pre-open starts; kept in memory and in
//!   `{data}/intraday/rvol/{YYYYMMDD}.json`, so a restart does not read the
//!   store again. A market without enough history is tried again after a
//!   while (the backfill may be filling it in), and not kept on disk.
//! - **Today's volume.** The sum of today's 5m bars in the session, the
//!   forming one included: LiveHub's when it streams the market, else the
//!   stored ones. Not the feed's cumulative count, which also holds the
//!   pre-open and post-close sessions' trades: the bars count what the
//!   baseline's bars count (see `tradoor_brokers::rvol` on the 09:15 bar).
//!   The live bars leave the pre-open auction out; its volume is added back
//!   when the broker's REST 09:15 bars, which make the baseline, were found
//!   to hold it (`Intraday::rest_0915_includes_preopen`, false until learnt).
//! - **Readings** are worked out per request; nothing runs per tick.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tradoor_brokers::rvol::{baseline, rvol, slot_of};
use tradoor_brokers::{IstDate, NseClock, RvolBaseline};
use tradoor_core::time::MINUTE;
use tradoor_core::{Candle, ChartTimeframe, Interval};

use crate::api::{ApiError, ApiResult, AppState};
use crate::intraday::Intraday;
use crate::live::{Clock, LiveHub};

/// The most markets one request may ask for.
pub const MAX_MARKETS: usize = 200;
/// Regular sessions looked at for a baseline; the latest 20 usable are averaged.
const LOOK_BACK: usize = 30;
/// A market found without enough history is looked at again after this long.
const RETRY_MS: i64 = 15 * MINUTE;
/// How often the streamed markets' baselines are checked for.
const PRECOMPUTE_EVERY: Duration = Duration::from_secs(5 * 60);

/// A market's baseline for the day, or when it was found to have none.
#[derive(Clone, Debug)]
enum Entry {
    Ready(RvolBaseline),
    Missing { at: i64 },
}

/// The day's baselines, as kept on disk.
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DayFile {
    date: Option<IstDate>,
    baselines: BTreeMap<String, RvolBaseline>,
}

#[derive(Default)]
struct Cache {
    date: Option<IstDate>,
    entries: HashMap<String, Entry>,
}

pub struct Rvol {
    live: Option<Arc<LiveHub>>,
    intraday: Arc<Intraday>,
    clock: NseClock,
    /// `{data}/intraday/rvol`.
    dir: PathBuf,
    cache: Mutex<Cache>,
    now: Clock,
    /// A stock's corporate actions (`Indices::daily_of`): the baseline's days
    /// before a split are scaled to today's shares, as a chart's are.
    actions: std::sync::OnceLock<Actions>,
}

/// A stock's corporate actions and adjusted closes, by symbol.
pub type Actions = Arc<dyn Fn(&str) -> crate::intraday::Daily + Send + Sync>;

/// Why a market has no reading.
fn reason_of(symbol: &str) -> &'static str {
    if symbol.ends_with("_NSEI") { "an index trades no volume" } else { "not enough 5m history: fewer than 10 full sessions kept" }
}

impl Rvol {
    /// The service, and its task working out the streamed markets' baselines each morning.
    pub fn start(live: Option<Arc<LiveHub>>, intraday: &Arc<Intraday>, clock: &NseClock, data_dir: &Path) -> Arc<Self> {
        Self::start_with(live, intraday, clock, data_dir, Arc::new(tradoor_brokers::now_ms))
    }

    /// [`Self::start`] on a clock of the caller's (replay mode).
    pub fn start_with(live: Option<Arc<LiveHub>>, intraday: &Arc<Intraday>, clock: &NseClock, data_dir: &Path, now: Clock) -> Arc<Self> {
        let rvol = Self::new(live, intraday.clone(), clock.clone(), data_dir, now);
        if rvol.live.is_some() {
            let r = rvol.clone();
            tokio::spawn(async move {
                let mut every = tokio::time::interval(PRECOMPUTE_EVERY);
                every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                loop {
                    every.tick().await;
                    r.precompute().await;
                }
            });
        }
        rvol
    }

    /// The service, no task started (tests).
    pub fn new(live: Option<Arc<LiveHub>>, intraday: Arc<Intraday>, clock: NseClock, data_dir: &Path, now: Clock) -> Arc<Self> {
        Arc::new(Self { live, intraday, clock, dir: data_dir.join("intraday").join("rvol"), cache: Mutex::default(), now, actions: std::sync::OnceLock::new() })
    }

    /// Where the stocks' corporate actions come from (once; later calls are ignored).
    pub fn set_actions(&self, actions: Actions) {
        let _ = self.actions.set(actions);
    }

    fn file(&self, date: IstDate) -> PathBuf {
        let (y, m, d) = date.ymd();
        self.dir.join(format!("{y:04}{m:02}{d:02}.json"))
    }

    /// The baselines of `today` for the markets asked, working out those not
    /// known yet (reading the store: call off the async threads).
    fn baselines(&self, symbols: &[String], today: IstDate) -> HashMap<String, Option<RvolBaseline>> {
        let now = (self.now)();
        let wanted: Vec<String> = {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            if cache.date != Some(today) {
                *cache = Cache { date: Some(today), entries: self.load(today) };
            }
            symbols
                .iter()
                .filter(|s| match cache.entries.get(s.as_str()) {
                    Some(Entry::Ready(_)) => false,
                    Some(Entry::Missing { at }) => now - at >= RETRY_MS,
                    None => true,
                })
                .cloned()
                .collect()
        };
        let worked: Vec<(String, Option<RvolBaseline>)> = wanted.into_iter().map(|s| (s.clone(), self.work_out(&s, today))).collect();
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if cache.date != Some(today) {
            return HashMap::new();
        }
        let found = worked.iter().any(|(_, b)| b.is_some());
        for (s, b) in worked {
            cache.entries.insert(s, b.map_or(Entry::Missing { at: now }, Entry::Ready));
        }
        if found {
            self.save(today, &cache.entries);
        }
        symbols
            .iter()
            .map(|s| {
                let b = match cache.entries.get(s.as_str()) {
                    Some(Entry::Ready(b)) => Some(b.clone()),
                    _ => None,
                };
                (s.clone(), b)
            })
            .collect()
    }

    /// A market's baseline for `today` from the store: the regular sessions before it.
    fn work_out(&self, symbol: &str, today: IstDate) -> Option<RvolBaseline> {
        if !crate::intraday::serves(symbol) || symbol.ends_with("_NSEI") {
            return None;
        }
        let days: Vec<IstDate> = self.clock.trading_days_back(today, LOOK_BACK + 5).into_iter().filter(|d| !self.clock.is_special(*d)).collect();
        let days = &days[days.len().saturating_sub(LOOK_BACK)..];
        let first = *days.first()?;
        let bars = match self.intraday.read(symbol, Interval::M5, first.at_minute(0), today.at_minute(0)) {
            Ok(b) => b,
            Err(e) => {
                tracing::warn!(error = format!("{e:#}"), symbol, "reading 5m bars for RVol");
                return None;
            }
        };
        // Volumes before a split or bonus in today's shares (the store keeps them raw).
        let bars = match self.actions.get() {
            Some(actions) => self.intraday.adjusted(bars, &actions(symbol)),
            None => bars,
        };
        let mut by_day: BTreeMap<IstDate, Vec<Candle>> = days.iter().map(|d| (*d, Vec::new())).collect();
        for c in bars {
            if let Some(day) = by_day.get_mut(&IstDate::of_ms(c.open_time)) {
                day.push(c);
            }
        }
        let sessions: Vec<Vec<Candle>> = by_day.into_values().collect();
        baseline(&sessions)
    }

    /// The day's baselines kept on disk, if any.
    fn load(&self, date: IstDate) -> HashMap<String, Entry> {
        let Ok(text) = std::fs::read(self.file(date)) else { return HashMap::new() };
        match serde_json::from_slice::<DayFile>(&text) {
            Ok(f) if f.date == Some(date) => f.baselines.into_iter().map(|(k, b)| (k, Entry::Ready(b))).collect(),
            Ok(_) => HashMap::new(),
            Err(e) => {
                tracing::warn!(error = %e, "an RVol baseline file could not be read: worked out again");
                HashMap::new()
            }
        }
    }

    /// Keep the day's baselines, and drop the other days' files.
    fn save(&self, date: IstDate, entries: &HashMap<String, Entry>) {
        let baselines = entries
            .iter()
            .filter_map(|(k, e)| match e {
                Entry::Ready(b) => Some((k.clone(), b.clone())),
                Entry::Missing { .. } => None,
            })
            .collect();
        let file = DayFile { date: Some(date), baselines };
        let path = self.file(date);
        let wrote = (|| -> std::io::Result<()> {
            std::fs::create_dir_all(&self.dir)?;
            let tmp = tradoor_brokers::config::unique_tmp(&path);
            std::fs::write(&tmp, serde_json::to_vec(&file).unwrap_or_default())?;
            std::fs::rename(&tmp, &path)
        })();
        if let Err(e) = wrote {
            tracing::warn!(error = %e, "keeping the RVol baselines");
            return;
        }
        if let Ok(list) = std::fs::read_dir(&self.dir) {
            for f in list.flatten().map(|f| f.path()) {
                if f != path && f.extension().is_some_and(|x| x == "json") {
                    let _ = std::fs::remove_file(f);
                }
            }
        }
    }

    /// Today's volume of `symbol` so far: the sum of today's 5m bars in the
    /// session, the live ones when the feed streams it, else those kept.
    fn today_volume(&self, symbol: &str, today: IstDate) -> f64 {
        let ours = |c: &Candle| IstDate::of_ms(c.open_time) == today && slot_of(c.open_time).is_some() && c.volume.is_finite() && c.volume > 0.0;
        let live: Vec<Candle> = self.live.as_ref().and_then(|h| h.bars(&format!("index:{symbol}"), ChartTimeframe::M5)).map(|(b, _)| b).unwrap_or_default().into_iter().filter(ours).collect();
        let bars = if live.is_empty() { self.intraday.read(symbol, Interval::M5, today.at_minute(0), today.add_days(1).at_minute(0)).unwrap_or_default() } else { live };
        bars.iter().filter(|c| ours(c)).map(|c| c.volume).sum::<f64>() + self.pre_open(symbol, today)
    }

    /// The pre-open auction's volume of `symbol` today when the baseline's
    /// REST 09:15 bars count it, else 0: LiveHub's, else its note of the day.
    fn pre_open(&self, symbol: &str, today: IstDate) -> f64 {
        if !self.intraday.rest_0915_includes_preopen() {
            return 0.0;
        }
        let live = self.live.as_ref().and_then(|h| h.snapshot(&format!("index:{symbol}"))).filter(|s| s.date == Some(today)).and_then(|s| s.pre_open);
        live.or_else(|| self.intraday.open_note(symbol, today).map(|n| n.pre_open)).unwrap_or(0) as f64
    }

    /// The readings for `markets` (`index:RELIANCE_NS` or `RELIANCE_NS`) now:
    /// `{asOf, rows:{market: reading | null}, reasons:{market: why null}}`.
    pub fn readings(&self, markets: &[String]) -> Value {
        let now = (self.now)();
        let today = IstDate::of_ms(now);
        let mut rows = Map::new();
        let mut reasons = Map::new();
        let symbol_of = |m: &str| m.strip_prefix("index:").unwrap_or(m).to_string();
        let session = if !self.clock.is_trading_day(today) {
            Err("no session today")
        } else if self.clock.is_special(today) {
            Err("a special session: no like-for-like history")
        } else if self.clock.session_open_ms(today).is_some_and(|open| now < open + MINUTE) {
            Err("before the open")
        } else {
            Ok(())
        };
        let served: Vec<String> = markets.iter().map(|m| symbol_of(m)).filter(|s| crate::intraday::serves(s)).collect();
        let baselines = if session.is_ok() { self.baselines(&served, today) } else { HashMap::new() };
        for m in markets {
            let symbol = symbol_of(m);
            let why = if !crate::intraday::serves(&symbol) {
                Some("not an NSE stock")
            } else if let Err(why) = session {
                Some(why)
            } else {
                match baselines.get(&symbol).cloned().flatten() {
                    None => Some(reason_of(&symbol)),
                    Some(b) => match rvol(&b, self.today_volume(&symbol, today), now) {
                        Some(r) => {
                            let round = |v: f64, p: f64| (v * p).round() / p;
                            rows.insert(m.clone(), json!({ "rvol": round(r.rvol, 1000.0), "cumVol": r.cum_vol.round(), "expected": r.expected.round(), "slot": r.slot, "days": r.days }));
                            None
                        }
                        None => Some("nothing expected yet"),
                    },
                }
            };
            if let Some(why) = why {
                rows.insert(m.clone(), Value::Null);
                reasons.insert(m.clone(), Value::from(why));
            }
        }
        json!({ "asOf": now, "rows": rows, "reasons": reasons })
    }

    /// Works out the baselines of the markets the feed streams, from the
    /// pre-open of a regular trading day on.
    pub async fn precompute(self: &Arc<Self>) {
        let Some(hub) = &self.live else { return };
        let now = (self.now)();
        let today = IstDate::of_ms(now);
        if !self.clock.is_trading_day(today) || self.clock.is_special(today) || now < today.at_minute(tradoor_brokers::clock::PRE_OPEN_MIN) {
            return;
        }
        let symbols: Vec<String> = hub.planned().iter().filter_map(|m| m.strip_prefix("index:")).filter(|s| crate::intraday::serves(s) && !s.ends_with("_NSEI")).map(str::to_string).collect();
        if symbols.is_empty() {
            return;
        }
        let r = self.clone();
        let n = symbols.len();
        let _ = tokio::task::spawn_blocking(move || r.baselines(&symbols, today)).await;
        tracing::debug!(markets = n, "RVol baselines ready");
    }
}

/// The markets of a `markets=` list, each once, in order.
fn parse_markets(list: &str) -> ApiResult<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for m in list.split(',').map(str::trim).filter(|m| !m.is_empty()) {
        if !out.iter().any(|o| o == m) {
            out.push(m.to_string());
        }
    }
    if out.is_empty() {
        return Err(ApiError::bad_request("markets= lists the markets, e.g. index:RELIANCE_NS,index:TCS_NS"));
    }
    if out.len() > MAX_MARKETS {
        return Err(ApiError::bad_request(format!("at most {MAX_MARKETS} markets at once")));
    }
    Ok(out)
}

/// The answer to `markets` for a request, refused unless `account`: the
/// broker's data is served to a signed-in account only.
pub async fn answer(rvol: &Arc<Rvol>, account: bool, markets: &str) -> ApiResult<Value> {
    if !account {
        return Err(ApiError(StatusCode::UNAUTHORIZED, "sign in to see live relative volume".into()));
    }
    let markets = parse_markets(markets)?;
    let r = rvol.clone();
    tokio::task::spawn_blocking(move || r.readings(&markets)).await.map_err(|e| ApiError::from(anyhow::anyhow!("rvol: {e}")))
}

#[derive(Deserialize)]
pub struct Ask {
    #[serde(default)]
    markets: String,
}

/// `GET /api/rvol?markets=`: `{asOf, rows:{SYM:{rvol, cumVol, expected, slot, days} | null}, reasons:{SYM: why}}`.
pub async fn rows(State(state): State<AppState>, headers: HeaderMap, Query(ask): Query<Ask>) -> ApiResult<Response> {
    let account = crate::brokers::account_of(&state, &headers).is_some();
    let body = answer(&state.rvol, account, &ask.markets).await?;
    Ok(([(header::CACHE_CONTROL, "private, max-age=10"), (header::VARY, "x-tradoor-session")], axum::Json(body)).into_response())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, Ordering};

    use tradoor_brokers::clock::OPEN_MIN;
    use tradoor_brokers::rvol::SLOTS;
    use tradoor_brokers::{FeedEvent, Segment};

    use super::*;
    use crate::live::tests::{at, instrument, rig, temp_dir, tick, Lists, MON};

    /// 75 five-minute bars of `per` shares each on `d`.
    fn session(d: IstDate, per: f64) -> Vec<Candle> {
        (0..SLOTS).map(|i| Candle { open_time: d.at_minute(OPEN_MIN + 5 * i as u32), open: 100.0, high: 101.0, low: 99.0, close: 100.5, volume: per, quote_volume: None, taker_buy: None }).collect()
    }

    /// NSE's calendar with a Muhurat session on Sunday 8 November.
    fn clock_with_muhurat() -> NseClock {
        NseClock::from_json(r#"{"special": [{ "date": "2026-11-08", "label": "Muhurat trading", "open": "18:00", "close": "19:00" }]}"#).unwrap()
    }

    /// RELIANCE's 40 sessions before MON, `per` shares a slot.
    fn fill(intraday: &Intraday, clock: &NseClock, per: f64) {
        for d in clock.trading_days_back(MON, 40) {
            intraday.write("RELIANCE_NS", Interval::M5, &session(d, per)).unwrap();
        }
    }

    struct Fixture {
        rvol: Arc<Rvol>,
        intraday: Arc<Intraday>,
        clock: Arc<AtomicI64>,
        dir: PathBuf,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn fixture(live: Option<Arc<LiveHub>>, intraday: Option<Arc<Intraday>>, now: i64) -> Fixture {
        let dir = temp_dir();
        let intraday = intraday.unwrap_or_else(|| Intraday::with_adjust(&dir, crate::intraday::Adjust::Off));
        let clock = Arc::new(AtomicI64::new(now));
        let c = clock.clone();
        let rvol = Rvol::new(live, intraday.clone(), clock_with_muhurat(), &dir, Arc::new(move || c.load(Ordering::SeqCst)));
        Fixture { rvol, intraday, clock, dir }
    }

    fn markets(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_baseline_is_the_regular_sessions_before_today() {
        let f = fixture(None, None, at(10, 0, 0));
        let clock = clock_with_muhurat();
        fill(&f.intraday, &clock, 100.0);
        // The Muhurat session (a Sunday, its hours its own) traded heavily: left out.
        let muhurat: IstDate = "2026-11-08".parse().unwrap();
        assert!(clock.trading_days_back(MON, 40).contains(&muhurat));
        let heavy: Vec<Candle> = (0..12).map(|i| Candle { open_time: muhurat.at_minute(OPEN_MIN + 5 * i), volume: 1e9, ..session(muhurat, 0.0)[0] }).collect();
        f.intraday.write("RELIANCE_NS", Interval::M5, &heavy).unwrap();
        // Today's bars so far (kept, no live feed): 09:15 to 09:55, 400 a slot.
        let today: Vec<Candle> = session(MON, 400.0).into_iter().take(9).collect();
        f.intraday.write("RELIANCE_NS", Interval::M5, &today).unwrap();
        let v = f.rvol.readings(&markets(&["index:RELIANCE_NS"]));
        let r = &v["rows"]["index:RELIANCE_NS"];
        // At 10:00 nine slots (09:15–10:00) are expected: 900; today 3,600.
        assert_eq!((r["slot"].clone(), r["days"].clone(), r["expected"].clone(), r["cumVol"].clone(), r["rvol"].clone()), (json!(9), json!(20), json!(900.0), json!(3600.0), json!(4.0)));
        assert_eq!(v["asOf"], at(10, 0, 0));
        // The baseline was kept for the day, without the store being read again.
        let file = f.dir.join("intraday/rvol/20261214.json");
        let kept: DayFile = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(kept.date, Some(MON));
        assert_eq!(kept.baselines["RELIANCE_NS"].slots[0], 100.0);
        let again = fixture(None, None, at(10, 0, 0));
        std::fs::create_dir_all(again.dir.join("intraday/rvol")).unwrap();
        std::fs::copy(&file, again.dir.join("intraday/rvol/20261214.json")).unwrap();
        let v = again.rvol.readings(&markets(&["RELIANCE_NS"]));
        assert_eq!(v["rows"]["RELIANCE_NS"]["days"], 20, "from the file, the empty store unread");
    }

    #[test]
    fn the_latest_sessions_count_and_too_few_give_none() {
        let f = fixture(None, None, at(12, 0, 0));
        let clock = NseClock::new();
        let days = clock.trading_days_back(MON, 30);
        // The ten older sessions at 1,000 a slot, the latest 20 at 100.
        for (i, d) in days.iter().enumerate() {
            f.intraday.write("RELIANCE_NS", Interval::M5, &session(*d, if i < 10 { 1_000.0 } else { 100.0 })).unwrap();
        }
        // Only nine sessions of TCS.
        for d in &days[21..] {
            f.intraday.write("TCS_NS", Interval::M5, &session(*d, 100.0)).unwrap();
        }
        let v = f.rvol.readings(&markets(&["index:RELIANCE_NS", "index:TCS_NS", "index:NIFTY_50_NSEI", "binance:BTCUSDT"]));
        assert_eq!(v["rows"]["index:RELIANCE_NS"]["expected"], 3_300.0, "33 slots of the latest 20 sessions' 100");
        assert_eq!(v["rows"]["index:RELIANCE_NS"]["cumVol"], 0.0);
        for m in ["index:TCS_NS", "index:NIFTY_50_NSEI", "binance:BTCUSDT"] {
            assert_eq!(v["rows"][m], Value::Null, "{m}");
            assert!(v["reasons"][m].is_string(), "{m}");
        }
        assert!(v["reasons"]["index:TCS_NS"].as_str().unwrap().contains("history"));
        // Not kept as missing for good: once the history is there, it counts.
        for d in &days[11..21] {
            f.intraday.write("TCS_NS", Interval::M5, &session(*d, 100.0)).unwrap();
        }
        f.clock.store(at(12, 0, 0) + RETRY_MS, Ordering::SeqCst);
        let v = f.rvol.readings(&markets(&["index:TCS_NS"]));
        assert_eq!(v["rows"]["index:TCS_NS"]["days"], 19);
    }

    #[test]
    fn no_reading_before_the_open_or_on_a_closed_day() {
        let f = fixture(None, None, at(9, 10, 0));
        fill(&f.intraday, &NseClock::new(), 100.0);
        let v = f.rvol.readings(&markets(&["index:RELIANCE_NS"]));
        assert_eq!((v["rows"]["index:RELIANCE_NS"].clone(), v["reasons"]["index:RELIANCE_NS"].clone()), (Value::Null, json!("before the open")));
        // Saturday.
        f.clock.store(MON.add_days(5).at_minute(11 * 60), Ordering::SeqCst);
        assert_eq!(f.rvol.readings(&markets(&["index:RELIANCE_NS"]))["reasons"]["index:RELIANCE_NS"], "no session today");
        // After the close: against the whole day.
        f.clock.store(at(16, 0, 0), Ordering::SeqCst);
        assert_eq!(f.rvol.readings(&markets(&["index:RELIANCE_NS"]))["rows"]["index:RELIANCE_NS"]["slot"], 74);
    }

    #[tokio::test]
    async fn todays_volume_is_the_live_bars_not_the_feeds_count() {
        let r = rig(vec![instrument("index:RELIANCE_NS", "NSE_EQ:2885", Segment::NseEq)], Lists::default(), 10, at(9, 25, 0));
        fill(&r.intraday, &NseClock::new(), 100.0);
        let f = fixture(Some(r.hub.clone()), Some(r.intraday.clone()), at(9, 25, 0));
        // The pre-open: its ticks make no bar.
        r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", at(9, 7, 0), 99.0, 700)));
        // In the session: 09:15 (the auction's 700 kept out of it), 09:20, and the forming 09:24.
        r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", at(9, 15, 0), 100.0, 900)));
        r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", at(9, 21, 0), 100.0, 1_000)));
        r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", at(9, 24, 30), 100.0, 1_050)));
        // A stored bar of the day that disagrees is not read while the feed has the market.
        r.intraday.write("RELIANCE_NS", Interval::M5, &[Candle { volume: 99_999.0, ..session(MON, 0.0)[0] }]).unwrap();
        let v = f.rvol.readings(&markets(&["index:RELIANCE_NS"]));
        let row = &v["rows"]["index:RELIANCE_NS"];
        // 09:25: two slots expected, 200; the pre-open not counted while REST's bars are not known to hold it.
        assert_eq!((row["cumVol"].clone(), row["expected"].clone(), row["rvol"].clone()), (json!(350.0), json!(200.0), json!(1.75)));
        // Learnt that they do: the auction's 700 count too, as they do in the baseline's days.
        r.intraday.set_rest_0915_includes_preopen(true);
        let row = f.rvol.readings(&markets(&["index:RELIANCE_NS"]))["rows"]["index:RELIANCE_NS"].clone();
        assert_eq!((row["cumVol"].clone(), row["rvol"].clone()), (json!(1_050.0), json!(5.25)));
        // Post-close prints raise the feed's count, not the bars.
        r.clock.store(at(15, 50, 0), Ordering::SeqCst);
        f.clock.store(at(15, 50, 0), Ordering::SeqCst);
        r.hub.on_event(FeedEvent::Tick(tick("index:RELIANCE_NS", at(15, 45, 0), 100.0, 50_000)));
        assert_eq!(r.hub.snapshot("index:RELIANCE_NS").unwrap().cum_volume, 50_000);
        assert_eq!(f.rvol.readings(&markets(&["index:RELIANCE_NS"]))["rows"]["index:RELIANCE_NS"]["cumVol"], 1_050.0);
    }

    #[tokio::test]
    async fn the_streamed_markets_baselines_are_worked_out_from_the_pre_open() {
        let r = rig(vec![instrument("index:RELIANCE_NS", "NSE_EQ:2885", Segment::NseEq), instrument("index:NIFTY_50_NSEI", "IDX_I:13", Segment::Index)], Lists { turnover: vec!["index:RELIANCE_NS".into()], ..Default::default() }, 10, at(9, 1, 0));
        fill(&r.intraday, &NseClock::new(), 100.0);
        let f = fixture(Some(r.hub.clone()), Some(r.intraday.clone()), at(8, 50, 0));
        r.hub.plan_once().await;
        f.rvol.precompute().await;
        assert!(!f.dir.join("intraday/rvol/20261214.json").exists(), "not before 09:00");
        f.clock.store(at(9, 1, 0), Ordering::SeqCst);
        f.rvol.precompute().await;
        let kept: DayFile = serde_json::from_slice(&std::fs::read(f.dir.join("intraday/rvol/20261214.json")).unwrap()).unwrap();
        assert_eq!(kept.baselines.keys().collect::<Vec<_>>(), ["RELIANCE_NS"]);
        // A new day's file replaces the last.
        let tue = MON.add_days(1).at_minute(9 * 60 + 30);
        f.clock.store(tue, Ordering::SeqCst);
        f.rvol.readings(&markets(&["index:RELIANCE_NS"]));
        assert!(f.dir.join("intraday/rvol/20261215.json").exists());
        assert!(!f.dir.join("intraday/rvol/20261214.json").exists());
    }

    /// A two-for-one split a week ago: the baseline's days before it are
    /// counted in today's shares, or RVol reads double for 20 sessions.
    #[test]
    fn the_baseline_counts_days_before_a_split_in_todays_shares() {
        let dir = temp_dir();
        let intraday = Intraday::with_adjust(&dir, crate::intraday::Adjust::Auto);
        let f = fixture(None, Some(intraday), at(12, 0, 0));
        let days = NseClock::new().trading_days_back(MON, 30);
        let ex = days[25];
        // Prices as the broker serves them (adjusted when fetched), volumes raw: 50 a slot before, 100 after.
        for d in &days {
            f.intraday.write("RELIANCE_NS", Interval::M5, &session(*d, if *d < ex { 50.0 } else { 100.0 })).unwrap();
        }
        let day_of = |d: IstDate| d.utc_midnight_ms().div_euclid(tradoor_core::time::DAY);
        let closes: HashMap<i64, f64> = days.iter().map(|d| (day_of(*d), 100.5)).collect();
        let split = day_of(ex);
        f.rvol.set_actions(Arc::new(move |_: &str| crate::intraday::Daily { actions: vec![(split, 0.5)], closes: closes.clone() }));
        let v = f.rvol.readings(&markets(&["index:RELIANCE_NS"]));
        assert_eq!(v["rows"]["index:RELIANCE_NS"]["expected"], 3_300.0, "33 slots of 100 shares, the split's days doubled");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn only_a_signed_in_account_is_answered() {
        let f = fixture(None, None, at(10, 0, 0));
        fill(&f.intraday, &NseClock::new(), 100.0);
        let refused = answer(&f.rvol, false, "index:RELIANCE_NS").await.unwrap_err();
        assert_eq!(refused.0, StatusCode::UNAUTHORIZED);
        let v = answer(&f.rvol, true, "index:RELIANCE_NS, index:RELIANCE_NS,").await.unwrap();
        assert_eq!(v["rows"].as_object().unwrap().len(), 1);
        assert_eq!(answer(&f.rvol, true, " , ").await.unwrap_err().0, StatusCode::BAD_REQUEST);
        let many: Vec<String> = (0..=MAX_MARKETS).map(|i| format!("index:S{i}_NS")).collect();
        assert_eq!(answer(&f.rvol, true, &many.join(",")).await.unwrap_err().0, StatusCode::BAD_REQUEST);
    }
}
