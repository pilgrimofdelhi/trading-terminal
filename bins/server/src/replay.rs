//! Replay mode: a past day (or days) of real 1-minute bars played back as the
//! live feed, on an accelerated clock, so the paper trading service, the
//! trade plan and the journal can be tried end to end in minutes
//! (docs/phase-c/replay.md). **Development only:** it is on solely when
//! `TRADOOR_REPLAY` names a fixture folder; no compose file or image sets it.
//! It places no real order (the trade service only ever has its PaperBroker)
//! and reads no network: the bars are files the developer fetched.
//!
//! With it on, the server's LiveHub reads `tradoor_brokers::replay::ReplayBroker`
//! instead of a broker's feed, and the LiveHub, RVol and the trade service run
//! on the replay's clock (`ReplayClock`), not the wall clock. The trade
//! service's daily inputs come from the fixtures ([`ReplayInfo`]): daily bars
//! (PDH, ATR, NIFTY's closes), the MTF list and events; the 5m history is
//! written into the intraday store at start, so RVol's baselines and the
//! trail's warm-up read it as they would live.
//!
//! **Fixtures** (`{dir}`): `manifest.json`
//! `{days:["YYYY-MM-DD",…], speed?, afterCloseMin?, markets:[{symbol, market, tick, mtfLeverage?, segment?}], events?:{market:["YYYY-MM-DD"]}}`
//! and `bars/{symbol}.json` `{m1, m5, daily}`, each `[[epochSec, o, h, l, c, v], …]`
//! as Dhan's chart API answers (daily stamped 00:00 IST). `mtfLeverage`
//! absent or null: not MTF-eligible.
//!
//! **Control** (`/api/replay`, the owner's alone): `GET` → the clock and the
//! feed's progress; `POST {action:"pause"|"resume"|"speed", speed?}`. The
//! clock starts paused at 09:00 of the first day unless
//! `TRADOOR_REPLAY_START=running`, so a test can set things up first.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use tradoor_brokers::replay::{ReplayBroker, ReplayClock, ReplayMarket, DEFAULT_SPEED};
use tradoor_brokers::{Instrument, InstrumentId, IstDate, Segment};
use tradoor_core::{Candle, Interval};

use crate::api::{ApiError, ApiResult};
use crate::brokers::owner_only;
use crate::live::Clock;
use crate::trade::{MarketInfo, ServerInfo};

/// The routine after the close runs at 15:35: the feed lets the clock run to 15:40 before the night.
const AFTER_CLOSE_MIN: u32 = 15 * 60 + 40;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    days: Vec<String>,
    #[serde(default)]
    speed: Option<f64>,
    #[serde(default)]
    after_close_min: Option<u32>,
    markets: Vec<FxMarket>,
    #[serde(default)]
    events: HashMap<String, Vec<String>>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FxMarket {
    symbol: String,
    market: String,
    #[serde(default)]
    tick: Option<f64>,
    #[serde(default)]
    mtf_leverage: Option<f64>,
    #[serde(default)]
    segment: Option<String>,
}

#[derive(Default, Deserialize)]
struct FxBars {
    #[serde(default)]
    m1: Vec<[f64; 6]>,
    #[serde(default)]
    m5: Vec<[f64; 6]>,
    #[serde(default)]
    daily: Vec<[f64; 6]>,
}

fn candle(r: &[f64; 6]) -> Candle {
    Candle { open_time: r[0].round() as i64 * 1000, open: r[1], high: r[2], low: r[3], close: r[4], volume: r[5], ..Candle::default() }
}

/// What the replay knows of one market.
struct Fx {
    market: FxMarket,
    /// Daily bars, each at its IST date's UTC midnight (the bhavcopy's stamp), oldest first.
    daily: Vec<Candle>,
    /// 5m bars from before the first replayed day.
    history_5m: Vec<Candle>,
}

pub struct Replay {
    pub broker: Arc<ReplayBroker>,
    pub clock: Arc<ReplayClock>,
    fx: Vec<Fx>,
    events: HashMap<String, Vec<String>>,
    after_close_min: u32,
    dir: PathBuf,
}

impl Replay {
    /// The replay `TRADOOR_REPLAY` names, if any (an error if it cannot be read).
    pub fn from_env() -> anyhow::Result<Option<Arc<Self>>> {
        let dir = std::env::var("TRADOOR_REPLAY").unwrap_or_default();
        if dir.trim().is_empty() {
            return Ok(None);
        }
        let running = std::env::var("TRADOOR_REPLAY_START").is_ok_and(|v| v.trim() == "running");
        let r = Self::open(Path::new(dir.trim()), running)?;
        tracing::warn!(days = r.broker.days().len(), markets = r.fx.len(), "REPLAY MODE: the live feed is a replay of past bars on a clock of its own (development only)");
        Ok(Some(r))
    }

    pub fn open(dir: &Path, running: bool) -> anyhow::Result<Arc<Self>> {
        let m: Manifest = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).context("reading the replay's manifest.json")?).context("manifest.json")?;
        let mut days: Vec<IstDate> = m.days.iter().map(|d| d.parse().map_err(|_| anyhow::anyhow!("{d:?} is not a YYYY-MM-DD day"))).collect::<anyhow::Result<_>>()?;
        days.sort();
        let first = *days.first().context("the manifest names no day")?;
        let mut fx = Vec::new();
        let mut markets = Vec::new();
        for mk in &m.markets {
            let path = dir.join("bars").join(format!("{}.json", mk.symbol));
            let b: FxBars = serde_json::from_slice(&std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?).with_context(|| path.display().to_string())?;
            let daily: Vec<Candle> = b.daily.iter().map(|r| {
                let c = candle(r);
                Candle { open_time: IstDate::of_ms(c.open_time).utc_midnight_ms(), ..c }
            }).collect();
            let history_5m: Vec<Candle> = b.m5.iter().map(candle).filter(|c| IstDate::of_ms(c.open_time) < first).collect();
            let session = |c: &Candle| {
                let min = (c.open_time + 19_800_000).rem_euclid(86_400_000) / 60_000;
                (555..930).contains(&min)
            };
            let mut by_day: HashMap<IstDate, Vec<Candle>> = HashMap::new();
            for c in b.m1.iter().map(candle).filter(session) {
                let d = IstDate::of_ms(c.open_time);
                if days.contains(&d) {
                    by_day.entry(d).or_default().push(c);
                }
            }
            for v in by_day.values_mut() {
                v.sort_by_key(|c| c.open_time);
            }
            let prev_close = days.iter().filter_map(|d| Some((*d, daily.iter().rfind(|c| c.open_time < d.utc_midnight_ms())?.close))).collect();
            let segment = match mk.segment.as_deref() {
                Some("IDX_I") => Segment::Index,
                _ => Segment::NseEq,
            };
            let instrument = Instrument { id: InstrumentId::new(format!("REPLAY:{}", mk.symbol)), market: mk.market.clone(), segment, ticker: mk.symbol.clone(), isin: None, tick: mk.tick.unwrap_or(0.05), lot: 1, limits: None };
            markets.push(ReplayMarket { instrument, days: by_day, prev_close });
            fx.push(Fx { market: mk.clone(), daily, history_5m });
        }
        let (start, speed) = (first.at_minute(9 * 60), m.speed.unwrap_or(DEFAULT_SPEED));
        let clock = if running { ReplayClock::new(start, speed) } else { ReplayClock::new_paused(start, speed) };
        let broker = ReplayBroker::new(markets, days, clock.clone());
        Ok(Arc::new(Self { broker, clock, fx, events: m.events, after_close_min: m.after_close_min.unwrap_or(AFTER_CLOSE_MIN), dir: dir.to_path_buf() }))
    }

    /// The replay's clock, for the LiveHub, RVol and the trade service.
    pub fn now_fn(&self) -> Clock {
        let c = self.clock.clone();
        Arc::new(move || c.now())
    }

    /// The 5m history into the intraday store (RVol's baselines, the trail's warm-up).
    pub fn seed_store(&self, intraday: &crate::intraday::Intraday) {
        let mut written = 0;
        for f in &self.fx {
            let symbol = f.market.market.strip_prefix("index:").unwrap_or(&f.market.market);
            match intraday.write(symbol, Interval::M5, &f.history_5m) {
                Ok(n) => written += n,
                Err(e) => tracing::warn!(error = %e, "replay: 5m history not written"),
            }
        }
        tracing::info!(bars = written, from = %self.dir.display(), "replay: 5m history in the intraday store");
    }

    /// Starts the feed. At each day's end (the clock paused) the hub's last
    /// bars are closed and written to the intraday store, as its own close
    /// routine does on a live day (its 30-second check is too slow for a
    /// replayed day): the journal's trade charts and the next day's RVol and
    /// trail warm-up read them.
    pub fn start(self: &Arc<Self>, hub: Option<Arc<crate::live::LiveHub>>) {
        let clock = self.clock.clone();
        tokio::spawn(self.broker.clone().run(self.after_close_min, move |day| {
            let (hub, clock) = (hub.clone(), clock.clone());
            async move {
                if let Some(h) = hub {
                    h.close_due(clock.now());
                    h.flush().await;
                    tracing::info!(%day, "replay: the day's bars kept");
                }
            }
        }));
    }

    fn status(&self) -> Value {
        let now = self.clock.now();
        let p = self.broker.progress();
        let ist = now + 19_800_000;
        let of_day = ist.rem_euclid(86_400_000);
        json!({
            "now": now,
            "ist": format!("{} {:02}:{:02}:{:02}", IstDate::of_ms(now), of_day / 3_600_000, of_day / 60_000 % 60, of_day / 1000 % 60),
            "paused": self.clock.paused(),
            "speed": self.clock.speed(),
            "day": p.day.map(|d| d.to_string()),
            "sent": p.sent,
            "total": p.total,
            "done": p.done,
            "days": self.broker.days().iter().map(|d| d.to_string()).collect::<Vec<_>>(),
        })
    }
}

/// The trade service's daily inputs from the fixtures; the 5m bars and RVol
/// from the server's own services (on the replay's clock).
pub struct ReplayInfo {
    pub replay: Arc<Replay>,
    pub server: ServerInfo,
}

impl ReplayInfo {
    fn fx(&self, market: &str) -> Option<&Fx> {
        self.replay.fx.iter().find(|f| f.market.market == market)
    }
}

impl MarketInfo for ReplayInfo {
    fn daily(&self, market: &str, today: IstDate) -> Vec<Candle> {
        self.fx(market).map(|f| f.daily.iter().filter(|c| c.open_time < today.utc_midnight_ms()).copied().collect()).unwrap_or_default()
    }

    fn recent_5m(&self, market: &str, today: IstDate) -> Vec<Candle> {
        self.server.recent_5m(market, today)
    }

    fn nifty_closes(&self, today: IstDate) -> Vec<(IstDate, f64)> {
        self.daily(crate::trade::NIFTY, today).into_iter().map(|c| (IstDate::of_ms(c.open_time), c.close)).collect()
    }

    fn events(&self, market: &str, today: IstDate) -> Vec<String> {
        let t = today.to_string();
        self.replay.events.get(market).map(|v| v.iter().filter(|d| **d >= t).cloned().collect()).unwrap_or_default()
    }

    fn mtf(&self, market: &str) -> Option<Option<f64>> {
        let f = self.fx(market)?;
        f.market.mtf_leverage.map(Some)
    }

    fn rvol(&self, markets: &[String]) -> HashMap<String, f64> {
        self.server.rvol(markets)
    }
}

#[derive(Clone)]
pub struct ReplayApi {
    pub replay: Arc<Replay>,
    pub auth: crate::trade::api::Auth,
}

pub fn router<S>(api: ReplayApi) -> Router<S> {
    Router::new().route("/", get(status).post(control)).with_state(api)
}

async fn owner(api: &ReplayApi, headers: HeaderMap) -> ApiResult<()> {
    let (caller, account) = (api.auth)(headers).await;
    owner_only(caller, account.as_deref(), "control the replay").map(|_| ())
}

async fn status(State(api): State<ReplayApi>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    Ok(Json(api.replay.status()))
}

#[derive(Deserialize)]
struct Control {
    action: String,
    #[serde(default)]
    speed: Option<f64>,
}

async fn control(State(api): State<ReplayApi>, headers: HeaderMap, bytes: Bytes) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let c: Control = serde_json::from_slice(&bytes).map_err(|e| ApiError::bad_request(format!("the body is not what was expected: {e}")))?;
    let clock = &api.replay.clock;
    match c.action.as_str() {
        "pause" => clock.pause(),
        "resume" => clock.resume(),
        "speed" => match c.speed.filter(|s| s.is_finite() && (0.0..=100_000.0).contains(s)) {
            Some(s) => clock.set_speed(s),
            None => return Err(ApiError::bad_request("speed must be 0 to 100000 (market ms per wall-clock ms)")),
        },
        _ => return Err(ApiError::bad_request("action must be pause, resume or speed")),
    }
    Ok(Json(api.replay.status()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tradoor_brokers::MarketData;

    #[test]
    fn fixtures_read_into_days_daily_bars_and_history() {
        let dir = std::env::temp_dir().join(format!("stonky-replay-{}-{}", std::process::id(), tradoor_brokers::now_ms()));
        std::fs::create_dir_all(dir.join("bars")).unwrap();
        let mon: IstDate = "2026-12-14".parse().unwrap();
        let fri = mon.add_days(-3);
        let sec = |d: IstDate, min: u32| (d.at_minute(min) / 1000) as f64;
        // Daily bars as Dhan stamps them: 00:00 IST.
        let daily = [[sec(fri, 0), 100.0, 105.0, 99.0, 104.0, 1e6], [sec(mon, 0), 104.0, 108.0, 103.0, 107.0, 1e6]];
        let m1 = [[sec(mon, 555), 104.0, 104.5, 103.8, 104.2, 1000.0], [sec(mon, 554), 1.0, 1.0, 1.0, 1.0, 1.0], [sec(mon.add_days(1), 555), 107.0, 107.5, 106.8, 107.2, 900.0]];
        let m5 = [[sec(fri, 555), 100.0, 101.0, 99.0, 100.5, 5000.0], [sec(mon, 555), 104.0, 104.5, 103.8, 104.2, 1000.0]];
        std::fs::write(dir.join("bars/AAA.json"), json!({ "m1": m1, "m5": m5, "daily": daily }).to_string()).unwrap();
        std::fs::write(dir.join("manifest.json"), json!({ "days": ["2026-12-15", "2026-12-14"], "markets": [{ "symbol": "AAA", "market": "index:AAA_NS", "tick": 0.1, "mtfLeverage": 4.5 }] }).to_string()).unwrap();
        let r = Replay::open(&dir, false).unwrap();
        assert_eq!(r.broker.days(), [mon, mon.add_days(1)]);
        assert!(r.clock.paused());
        assert_eq!(r.clock.now(), mon.at_minute(9 * 60));
        let f = &r.fx[0];
        assert_eq!(r.broker.day_ticks(mon).len(), 5, "a pre-open print and one bar's four: the 09:14 bar is left out");
        assert_eq!(f.history_5m.len(), 1, "history is before the first day");
        assert_eq!(f.daily[0].open_time, fri.utc_midnight_ms());
        assert_eq!(r.broker.resolve("index:AAA_NS").unwrap().tick, 0.1);
        // Each day's ticks carry the close before it.
        let t = r.broker.day_ticks(mon.add_days(1));
        assert_eq!(t[0].prev_close, Some(107.0));
        assert_eq!(r.broker.day_ticks(mon)[0].prev_close, Some(104.0));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
