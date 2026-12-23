//! The setup-quality score (crates/quality), the server's side: how often
//! setups like each of today's screener hits worked before. The owner's alone
//! (`/api/quality*`: 401 signed out, 403 for any other account).
//!
//! - **Training**, weekly (seven days after the last, or when the kept model
//!   is of another version), on a thread of its own at the lowest priority:
//!   every long-bias screen's list since 2020 from Edge Lab's reader of the
//!   stores, the market regime's daily readings (`regime.json`), the owner's
//!   costs. The model and its check are kept in `{data}/quality/model.json`.
//! - **Scoring**, after each daily build (a quarter of an hour after a new
//!   day appears, as the volatility forecasts): the newest close's lists,
//!   scored, kept in `{data}/quality/today.json`.
//! - **API**: `GET /api/quality?screen=…` (that screen's rows by market),
//!   `?market=index:…` (one stock, each screen it is on), `/api/quality/report`
//!   (the out-of-sample check, for Edge Lab's Quality filter view).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tradoor_core::time::DAY;
use tradoor_edgelab::DataSource;
use tradoor_edgelab::data::parse_day;
use tradoor_quality::{Build, Model, Options, Regime, Report, Scored, VERSION};

use crate::api::{ApiError, ApiResult};
use crate::brokers::owner_only;
use crate::trade::api::Auth;

/// The regime's report as served (regime.rs), when built.
pub type RegimeSource = Arc<dyn Fn() -> Option<axum::body::Bytes> + Send + Sync>;

/// Days between trainings.
const RETRAIN_DAYS: i64 = 7;
/// The first list day.
const FROM: &str = "2020-01-01";
/// The most events a training keeps.
const MAX_EVENTS: usize = 400_000;

/// The kept model and its check.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Kept {
    pub version: u32,
    /// The newest session when it was trained, and when (ms).
    pub trained_on: i64,
    pub trained_at: i64,
    pub model: Model,
    pub report: Report,
}

/// The newest close's scores.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Today {
    pub day: Option<i64>,
    /// The bhavcopy's newest day the run was for: `day` (NIFTY 50's last
    /// session) can lag it, and a run is not made again for the same newest day.
    #[serde(default)]
    pub asked: Option<i64>,
    pub rows: Vec<Scored>,
}

pub struct Quality {
    sources: crate::edgelab::Sources,
    defaults: crate::edgelab::Defaults,
    newest: crate::vol::Newest,
    regime: RegimeSource,
    /// `{data}/quality`.
    dir: PathBuf,
    kept: RwLock<Option<Arc<Kept>>>,
    today: RwLock<Arc<Today>>,
    running: AtomicBool,
    /// The day last scored, and when a run last failed (ms), so a failure waits.
    last: Mutex<(Option<i64>, i64)>,
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(value)?)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// The regime's daily readings from its served report: `history` rows `[day ms, NIFTY, P(up), P(choppy), P(down)]`.
pub fn regime_of(body: &[u8]) -> Regime {
    #[derive(Deserialize)]
    struct R {
        #[serde(default)]
        history: Vec<(i64, f64, f64, f64, f64)>,
    }
    let Ok(r) = serde_json::from_slice::<R>(body) else { return Regime::new() };
    r.history
        .into_iter()
        .map(|(ms, _, up, choppy, down)| {
            let state = if up >= choppy && up >= down { 2 } else if choppy >= down { 1 } else { 0 };
            (ms.div_euclid(DAY), (up, state))
        })
        .collect()
}

impl Quality {
    pub fn new(data_dir: &Path, sources: crate::edgelab::Sources, defaults: crate::edgelab::Defaults, newest: crate::vol::Newest, regime: RegimeSource) -> Arc<Self> {
        let dir = data_dir.join("quality");
        let kept = read_json::<Kept>(&dir.join("model.json")).filter(|k| k.version == VERSION).map(Arc::new);
        let today = read_json::<Today>(&dir.join("today.json")).unwrap_or_default();
        let last = (today.asked.or(today.day), 0);
        Arc::new(Self { sources, defaults, newest, regime, dir, kept: RwLock::new(kept), today: RwLock::new(Arc::new(today)), running: AtomicBool::new(false), last: Mutex::new(last) })
    }

    /// The service and its task: every ten minutes, a new day scored a quarter of an hour after it appears.
    pub fn start(data_dir: &Path, sources: crate::edgelab::Sources, defaults: crate::edgelab::Defaults, newest: crate::vol::Newest, regime: RegimeSource) -> Arc<Self> {
        let q = Self::new(data_dir, sources, defaults, newest, regime);
        let me = q.clone();
        tokio::spawn(async move {
            // After the stores open and the volatility job's first run.
            tokio::time::sleep(Duration::from_secs(180)).await;
            let mut every = tokio::time::interval(Duration::from_secs(600));
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let mut seen: Option<(i64, i64)> = None;
            loop {
                every.tick().await;
                let now = tradoor_brokers::now_ms();
                let Some(d) = (me.newest)() else { continue };
                if seen.is_none_or(|(s, _)| s != d) {
                    seen = Some((d, now));
                }
                let first_seen = seen.map_or(now, |s| s.1);
                if me.due(d, now, first_seen) {
                    me.clone().run_now();
                }
            }
        });
        q
    }

    /// Whether a run is due on newest day `d` at `now`, first seen at `seen`.
    fn due(&self, d: i64, now: i64, seen: i64) -> bool {
        let (scored, failed_at) = *self.last.lock().unwrap_or_else(|e| e.into_inner());
        if now - failed_at < 3 * 3_600_000 {
            return false;
        }
        self.needs_training(d) || (scored != Some(d) && (scored.is_none() || now - seen >= 15 * 60_000))
    }

    fn needs_training(&self, d: i64) -> bool {
        // A model trained on too little history (a store still filling) is trained again with each new day, not a week on.
        self.kept.read().unwrap_or_else(|e| e.into_inner()).as_ref().is_none_or(|k| k.version != VERSION || d - k.trained_on >= RETRAIN_DAYS || (k.report.verdict == "too-few" && d > k.trained_on))
    }

    /// Trains (when due) and scores now on a thread of its own (one run at a time).
    pub fn run_now(self: Arc<Self>) {
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let q = self.clone();
        let spawned = std::thread::Builder::new().name("quality".into()).spawn(move || {
            crate::edgelab::lower_priority();
            // After the volatility forecasts, when both fall due together.
            let _turn = crate::vol::heavy_turn();
            let started = std::time::Instant::now();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| q.run(&AtomicBool::new(false))));
            let failed = match result {
                Ok(Ok(n)) => {
                    tracing::info!(scored = n, secs = started.elapsed().as_secs(), "setup quality worked out");
                    false
                }
                Ok(Err(e)) => {
                    tracing::warn!(error = format!("{e:#}"), "setup quality");
                    true
                }
                Err(_) => {
                    tracing::error!("setup quality: the run panicked");
                    true
                }
            };
            if failed {
                q.last.lock().unwrap_or_else(|e| e.into_inner()).1 = tradoor_brokers::now_ms();
            }
            q.running.store(false, Ordering::SeqCst);
        });
        if spawned.is_err() {
            self.running.store(false, Ordering::SeqCst);
        }
    }

    /// One run: train when due, then score the newest close. The number of rows scored.
    pub fn run(&self, cancel: &AtomicBool) -> anyhow::Result<usize> {
        let src = (self.sources)();
        let newest = (self.newest)().ok_or_else(|| anyhow::anyhow!("no daily bars yet"))?;
        let cfg = (self.defaults)();
        let regime = (self.regime)().map(|b| regime_of(&b)).unwrap_or_default();
        let opts = Options::default();
        let build = Build { cfg: &cfg, regime: &regime, from: parse_day(FROM).unwrap_or(0), max_events: MAX_EVENTS, barrier: opts.barrier };
        if self.needs_training(newest) {
            let started = std::time::Instant::now();
            let ds = tradoor_quality::dataset::build(src.as_ref(), &build, cancel, &|_, _| {}).ok_or_else(|| anyhow::anyhow!("cancelled"))?;
            let (model, report) = tradoor_quality::train(&ds, &opts, cancel).ok_or_else(|| anyhow::anyhow!("cancelled"))?;
            tracing::info!(events = report.events, seen = report.seen, verdict = report.verdict, auc = report.auc, secs = started.elapsed().as_secs(), "setup quality trained");
            let kept = Kept { version: VERSION, trained_on: newest, trained_at: tradoor_brokers::now_ms(), model, report };
            write_json(&self.dir.join("model.json"), &kept)?;
            *self.kept.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(kept));
        }
        let kept = self.kept.read().unwrap_or_else(|e| e.into_inner()).clone().ok_or_else(|| anyhow::anyhow!("no model"))?;
        let n = self.score(src.as_ref(), &build, &kept.model, newest)?;
        Ok(n)
    }

    fn score(&self, src: &dyn DataSource, build: &Build<'_>, model: &Model, newest: i64) -> anyhow::Result<usize> {
        let ds = tradoor_quality::dataset::latest(src, build).ok_or_else(|| anyhow::anyhow!("no lists for the newest close"))?;
        let day = ds.days.last().copied();
        let rows = model.score(&ds);
        let n = rows.len();
        let today = Today { day, asked: Some(newest), rows };
        write_json(&self.dir.join("today.json"), &today)?;
        *self.today.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(today);
        // Done for this newest day, whichever session NIFTY's calendar ends on: not made again every ten minutes.
        self.last.lock().unwrap_or_else(|e| e.into_inner()).0 = Some(newest);
        Ok(n)
    }

    fn kept(&self) -> Option<Arc<Kept>> {
        self.kept.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn today(&self) -> Arc<Today> {
        self.today.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

// ------------------------------------------------------------------ the API

#[derive(Clone)]
pub struct QualityApi {
    pub quality: Arc<Quality>,
    pub auth: Auth,
}

pub fn router<S>(api: QualityApi) -> Router<S> {
    Router::new().route("/", get(rows)).route("/report", get(report)).with_state(api)
}

async fn owner(api: &QualityApi, headers: HeaderMap) -> ApiResult<()> {
    let (caller, account) = (api.auth)(headers).await;
    owner_only(caller, account.as_deref(), "see setup quality").map(|_| ())
}

fn private(body: Value) -> Response {
    ([(header::CACHE_CONTROL, "private, max-age=600")], Json(body)).into_response()
}

#[derive(Deserialize)]
pub struct Ask {
    screen: Option<String>,
    market: Option<String>,
}

fn row_json(r: &Scored) -> Value {
    json!({ "q": r.quality, "line": r.line, "reasons": r.reasons, "against": r.against, "rank": r.rank })
}

/// What every answer starts with: the day, whether to show Quality, and why.
fn head(kept: Option<&Kept>, today: &Today) -> serde_json::Map<String, Value> {
    let mut m = serde_json::Map::new();
    m.insert("day".into(), json!(today.day.map(|d| d * DAY)));
    m.insert("lift".into(), json!(kept.is_some_and(|k| k.model.lift)));
    m.insert("verdict".into(), json!(kept.map_or("training", |k| k.report.verdict.as_str())));
    m.insert("headline".into(), json!(kept.map_or("Setup quality is still being worked out: the first training reads every list since 2020.", |k| k.report.headline.as_str())));
    m.insert("baseRate".into(), json!(kept.map(|k| k.report.base_rate)));
    m.insert("trainedAt".into(), json!(kept.map(|k| k.trained_at)));
    m
}

/// `GET /api/quality?screen=vcp`: `{day, lift, verdict, headline, baseRate, rows: {market: {q, line, reasons, against, rank}}}`;
/// `?market=index:RELIANCE_NS`: `{…, best, screens: [{screen, q, …}]}`, 404 when it is on no list today.
async fn rows(State(api): State<QualityApi>, headers: HeaderMap, Query(ask): Query<Ask>) -> ApiResult<Response> {
    owner(&api, headers).await?;
    let kept = api.quality.kept();
    let today = api.quality.today();
    let mut body = head(kept.as_deref(), &today);
    if let Some(market) = ask.market {
        let sym = market.strip_prefix("index:").unwrap_or(&market);
        let mut mine: Vec<&Scored> = today.rows.iter().filter(|r| r.symbol == sym).collect();
        if mine.is_empty() {
            return Err(ApiError::not_found("not on a long-bias screen's list at the last close"));
        }
        mine.sort_by(|a, b| b.quality.total_cmp(&a.quality).then(a.screen.cmp(&b.screen)));
        let names = screen_names();
        body.insert("best".into(), row_json(mine[0]));
        body.insert("screens".into(), Value::Array(mine.iter().map(|r| {
            let mut v = row_json(r);
            v["screen"] = json!(r.screen);
            v["name"] = json!(names.get(r.screen.as_str()).copied().unwrap_or(r.screen.as_str()));
            v
        }).collect()));
        return Ok(private(Value::Object(body)));
    }
    let screen = ask.screen.ok_or_else(|| ApiError::bad_request("ask for a screen or a market"))?;
    if screen.len() > 64 {
        return Err(ApiError::bad_request("no such screen"));
    }
    let rows: BTreeMap<String, Value> = today.rows.iter().filter(|r| r.screen == screen).map(|r| (format!("index:{}", r.symbol), row_json(r))).collect();
    body.insert("rows".into(), serde_json::to_value(rows).unwrap_or(Value::Null));
    Ok(private(Value::Object(body)))
}

/// Each screen's name as the page shows it, by id.
fn screen_names() -> HashMap<&'static str, &'static str> {
    tradoor_screens::RULES.iter().map(|r| (r.0, r.2)).chain([("top-picks", "Top Picks"), ("all", "Every screen")]).collect()
}

/// `GET /api/quality/report`: the out-of-sample check (crates/quality `Report`), with when it was trained.
async fn report(State(api): State<QualityApi>, headers: HeaderMap) -> ApiResult<Response> {
    owner(&api, headers).await?;
    let kept = api.quality.kept().ok_or_else(|| ApiError::not_found("setup quality is still being trained"))?;
    let mut v = serde_json::to_value(&kept.report).unwrap_or(Value::Null);
    v["trainedAt"] = json!(kept.trained_at);
    v["trainedOn"] = json!(kept.trained_on * DAY);
    let names = screen_names();
    if let Some(rows) = v["filter"].as_array_mut() {
        for r in rows {
            let id = r["screen"].as_str().unwrap_or("").to_string();
            r["name"] = json!(names.get(id.as_str()).copied().unwrap_or(id.as_str()));
        }
    }
    Ok(private(v))
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;
    use tradoor_edgelab::synth::{Spec, generate};

    use super::*;
    use crate::brokers::Caller;

    fn temp_dir() -> PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!("tradoor-quality-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn rig(regime: Option<&'static str>) -> (Arc<Quality>, PathBuf, i64) {
        let market = Arc::new(generate(Spec { stocks: 30, days: 520, intraday_days: 5, start: parse_day("2020-06-01").unwrap(), seed: 7, phases: None }));
        let newest = market.nifty.last().map(|b| b.day).unwrap();
        let sources: crate::edgelab::Sources = Arc::new(move || market.clone() as Arc<dyn DataSource>);
        let defaults: crate::edgelab::Defaults = Arc::new(|| tradoor_edgelab::RunConfig { min_avg_value_cr: 0.0, min_price: 0.0, ..tradoor_edgelab::RunConfig::default() });
        let regime: RegimeSource = Arc::new(move || regime.map(|s| axum::body::Bytes::from_static(s.as_bytes())));
        let dir = temp_dir();
        (Quality::new(&dir, sources, defaults, Arc::new(move || Some(newest)), regime), dir, newest)
    }

    fn api(q: Arc<Quality>, caller: Caller, owner: bool) -> Router {
        let auth: Auth = Arc::new(move |_| Box::pin(async move { (caller, (caller != Caller::Anonymous).then(|| if owner { "owner" } else { "someone" }.to_string())) }));
        router(QualityApi { quality: q, auth })
    }

    async fn get_json(app: Router, uri: &str) -> (StatusCode, Value) {
        let app: Router = Router::new().nest("/api/quality", app);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let res = reqwest::get(format!("http://{addr}/api/quality{uri}")).await.unwrap();
        let status = StatusCode::from_u16(res.status().as_u16()).unwrap();
        let body = res.text().await.unwrap();
        server.abort();
        (status, serde_json::from_str(&body).unwrap_or(Value::Null))
    }

    #[tokio::test]
    async fn a_newest_day_nifty_has_not_reached_is_scored_once_not_every_ten_minutes() {
        let (q, dir, last_nifty) = rig(Some(r#"{"history":[]}"#));
        // The bhavcopy's newest day is two sessions past NIFTY 50's last one (the index file late).
        let newest = last_nifty + 2;
        let q = Arc::new(Quality { newest: Arc::new(move || Some(newest)), ..Arc::try_unwrap(q).ok().unwrap() });
        let n = tokio::task::spawn_blocking({
            let q = q.clone();
            move || q.run(&AtomicBool::new(false)).unwrap()
        })
        .await
        .unwrap();
        assert!(n > 0);
        assert_eq!(q.today().day, Some(last_nifty), "the lists are NIFTY's last session's");
        let later = 2_000_000_000_000;
        assert!(!q.due(newest, later, 0), "done for this newest day: not run again until the next");
        assert!(q.due(newest + 1, later, 0), "the next day is");
        // Read back after a restart: still done.
        let q2 = Quality::new(&dir, q.sources.clone(), q.defaults.clone(), Arc::new(move || Some(newest)), Arc::new(|| None));
        assert!(!q2.due(newest, later, 0));
        // A model judged on too little history is trained again with the next day, not a week on.
        let mut k = (*q.kept().unwrap()).clone();
        k.report.verdict = "too-few".into();
        *q.kept.write().unwrap() = Some(Arc::new(k.clone()));
        assert!(!q.needs_training(k.trained_on));
        assert!(q.needs_training(k.trained_on + 1));
        k.report.verdict = "no-lift".into();
        *q.kept.write().unwrap() = Some(Arc::new(k.clone()));
        assert!(!q.needs_training(k.trained_on + 1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_regime_is_read_from_its_report() {
        let r = regime_of(br#"{"status":"ready","history":[[86400000,100.0,0.7,0.2,0.1],[172800000,101.0,0.2,0.5,0.3],[259200000,99.0,0.1,0.2,0.7]]}"#);
        assert_eq!(r.get(&1), Some(&(0.7, 2)));
        assert_eq!(r.get(&2), Some(&(0.2, 1)));
        assert_eq!(r.get(&3), Some(&(0.1, 0)));
        assert!(regime_of(b"not json").is_empty() && regime_of(br#"{"status":"short"}"#).is_empty());
    }

    #[tokio::test]
    async fn trained_scored_kept_and_the_owners_alone() {
        let (q, dir, newest) = rig(Some(r#"{"history":[]}"#));
        // Nothing yet: training is due, the API says so.
        assert!(q.due(newest, 1_000_000_000_000, 1_000_000_000_000));
        let (s, v) = get_json(api(q.clone(), Caller::Owner, true), "?screen=vcp").await;
        assert_eq!((s, v["verdict"].as_str()), (StatusCode::OK, Some("training")));
        assert_eq!(get_json(api(q.clone(), Caller::Owner, true), "/report").await.0, StatusCode::NOT_FOUND);
        let n = tokio::task::spawn_blocking({
            let q = q.clone();
            move || q.run(&AtomicBool::new(false)).unwrap()
        })
        .await
        .unwrap();
        assert!(n > 0);
        assert!(dir.join("quality/model.json").exists() && dir.join("quality/today.json").exists());
        assert!(!q.needs_training(newest) && !q.due(newest, 1_000_000_000_000, 0), "scored and trained: nothing due");
        assert!(q.needs_training(newest + RETRAIN_DAYS), "a week on, trained again");
        // Only the owner.
        assert_eq!(get_json(api(q.clone(), Caller::Anonymous, false), "?screen=vcp").await.0, StatusCode::UNAUTHORIZED);
        assert_eq!(get_json(api(q.clone(), Caller::Account, false), "?screen=vcp").await.0, StatusCode::FORBIDDEN);
        assert_eq!(get_json(api(q.clone(), Caller::Account, false), "/report").await.0, StatusCode::FORBIDDEN);
        assert_eq!(get_json(api(q.clone(), Caller::Anonymous, false), "/report").await.0, StatusCode::UNAUTHORIZED);
        // A screen's rows by market, and one market's screens.
        let today = q.today();
        let first = today.rows[0].clone();
        let (s, v) = get_json(api(q.clone(), Caller::Owner, true), &format!("?screen={}", first.screen)).await;
        assert_eq!(s, StatusCode::OK);
        let row = &v["rows"][format!("index:{}", first.symbol)];
        assert!(row["q"].as_f64().is_some_and(|x| (0.0..=100.0).contains(&x)), "{v}");
        assert!(v["day"].as_i64().is_some() && v["lift"].is_boolean() && v["headline"].is_string());
        let (s, v) = get_json(api(q.clone(), Caller::Owner, true), &format!("?market=index:{}", first.symbol)).await;
        assert_eq!(s, StatusCode::OK);
        assert!(v["best"]["q"].is_number() && !v["screens"].as_array().unwrap().is_empty());
        assert!(v["screens"][0]["name"].as_str().is_some_and(|n| !n.is_empty()));
        assert_eq!(get_json(api(q.clone(), Caller::Owner, true), "?market=index:NOPE_NS").await.0, StatusCode::NOT_FOUND);
        assert_eq!(get_json(api(q.clone(), Caller::Owner, true), "").await.0, StatusCode::BAD_REQUEST);
        let (s, v) = get_json(api(q.clone(), Caller::Owner, true), "/report").await;
        assert_eq!(s, StatusCode::OK);
        assert!(v["verdict"].is_string() && v["filter"][0]["name"] == "Every screen" && v["trainedAt"].is_number(), "{v}");
        // Read back from disk by a new service: the same rows, no training due.
        let (q2, _, _) = {
            let market = Arc::new(generate(Spec { stocks: 2, days: 10, ..Spec::default() }));
            let sources: crate::edgelab::Sources = Arc::new(move || market.clone() as Arc<dyn DataSource>);
            (Quality::new(&dir, sources, Arc::new(tradoor_edgelab::RunConfig::default), Arc::new(move || Some(newest)), Arc::new(|| None)), (), ())
        };
        assert_eq!(q2.today().rows, today.rows);
        assert!(!q2.needs_training(newest));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
