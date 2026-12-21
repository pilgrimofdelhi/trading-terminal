//! Volatility forecasts of NSE's stocks (crates/volatility): how far each
//! normally moves in a session, worked out after each daily build, for the
//! order ticket's stop hint, the info box's "Exp. move" and the chart's
//! "Expected move" band. The owner's alone (`/api/vol*`: 401 signed out, 403
//! for any other account).
//!
//! - **When.** A task looks every ten minutes at the bhavcopy's newest day; a
//!   new one is worked out a quarter of an hour after it appears (the build
//!   writing the stocks' files meanwhile), and once more three hours later,
//!   for the night's 5-minute bars the backfill brings after the close. And
//!   once at start. On a thread of its own at the lowest priority.
//! - **Data.** Edge Lab's reader of the stores (`edgelab::ServerSource`):
//!   each stock's back-adjusted daily bars, its 5-minute bars adjusted as
//!   the charts are. Only stocks that traded on the newest day, with 60 days
//!   or more.
//! - **Realised variance** per stock per day is kept in
//!   `{data}/vol/rv/{SYMBOL}.json`, so only new days' 5-minute bars are read
//!   after the first run (the last week's are read again: the backfill may
//!   have filled them in since).
//! - **Fits**, refitted weekly (five sessions after the last), kept in
//!   `{data}/vol/fits.json`: the pool, over the 200 stocks with the most
//!   turnover in 20 days, and each stock's model shrunk toward it. Between
//!   refits the kept models forecast from the new days.
//! - **Validation**, with each refit: the out-of-sample comparison against
//!   ATR(14) and the 20-day σ over the same 200 (`/api/vol/validation`,
//!   `{data}/vol/validation.json`), said in the log too.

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
use tradoor_brokers::{IstDate, NseClock};
use tradoor_core::time::DAY;
use tradoor_edgelab::DataSource;
use tradoor_edgelab::data::day_of_ms;
use tradoor_volatility::DayObs;
use tradoor_volatility::estimate::realised_variance;
use tradoor_volatility::har::{HarFit, KAPPA, Model, Sums, model, pooled};
use tradoor_volatility::outlook::{Outlook, Prepared};
use tradoor_volatility::validate::{Config, Validation, validate};

use crate::api::{ApiError, ApiResult};
use crate::brokers::owner_only;
use crate::trade::api::Auth;

/// Sessions of daily bars read per stock: the two-year window, its month of
/// warm-up and the validation's year before it.
const HISTORY: usize = 800;
/// Days a stock needs to be forecast at all.
const MIN_DAYS: usize = 60;
/// The liquid stocks the pool and the validation are over.
const LIQUID: usize = 200;
/// Sessions between refits.
const REFIT_EVERY: usize = 5;
/// Days of bands `/api/vol/days` gives, before the next session's.
const BAND_DAYS: usize = 260;
/// The most markets one request may ask for.
pub const MAX_MARKETS: usize = 500;
/// The last days' 5-minute bars read again on each run.
const RECHECK_DAYS: i64 = 7;

/// The newest day the bhavcopy keeps (days since 1970).
pub type Newest = Arc<dyn Fn() -> Option<i64> + Send + Sync>;

/// One stock's forecast as served.
#[derive(Clone, Debug)]
struct Row {
    outlook: Outlook,
    /// `(day, σ, the close it is around)` of the last days, then the next session's.
    bands: Vec<(i64, f32, f32)>,
}

#[derive(Default)]
struct Snapshot {
    /// The last session worked from, and the next one forecast.
    day: Option<i64>,
    next: Option<i64>,
    built_at: i64,
    rows: HashMap<String, Row>,
}

/// The kept fits.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fits {
    /// The session they were fitted after.
    fitted_on: i64,
    pool: Option<(HarFit, HarFit)>,
    stocks: BTreeMap<String, Model>,
}

/// A stock's kept realised variances.
#[derive(Default, Serialize, Deserialize)]
struct RvFile {
    /// Every day up to this one was read.
    checked: i64,
    /// The first day of 5-minute bars the store held when it was read: older
    /// ones imported since (a history import) are read again.
    #[serde(default)]
    span_from: Option<i64>,
    rv: Vec<(i64, f64)>,
}

/// The heavy background jobs' turn (the volatility forecasts, the setup
/// quality's training and scoring): one at a time, so the jobs that fall due
/// together (each a quarter of an hour after a new day, and at start) do not
/// all load a 4-core machine and the whole universe's bars at once.
static HEAVY: Mutex<()> = Mutex::new(());

/// Waits for, and holds while kept, the heavy jobs' turn.
pub fn heavy_turn() -> std::sync::MutexGuard<'static, ()> {
    HEAVY.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Vol {
    sources: crate::edgelab::Sources,
    newest: Newest,
    clock: NseClock,
    /// `{data}/vol`.
    dir: PathBuf,
    snapshot: RwLock<Arc<Snapshot>>,
    validation: RwLock<Option<Arc<Validation>>>,
    running: AtomicBool,
    /// What the task last worked out: the day, and whether its second run (three hours on) was made.
    last: Mutex<(Option<i64>, i64, bool)>,
}

impl Vol {
    pub fn new(
        data_dir: &Path,
        sources: crate::edgelab::Sources,
        newest: Newest,
        clock: NseClock,
    ) -> Arc<Self> {
        let dir = data_dir.join("vol");
        let validation = std::fs::read(dir.join("validation.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Validation>(&b).ok())
            .map(Arc::new);
        Arc::new(Self {
            sources,
            newest,
            clock,
            dir,
            snapshot: RwLock::default(),
            validation: RwLock::new(validation),
            running: AtomicBool::new(false),
            last: Mutex::new((None, 0, false)),
        })
    }

    /// The service and its task.
    pub fn start(
        data_dir: &Path,
        sources: crate::edgelab::Sources,
        newest: Newest,
        clock: NseClock,
    ) -> Arc<Self> {
        let vol = Self::new(data_dir, sources, newest, clock);
        let v = vol.clone();
        tokio::spawn(async move {
            // Let the stores open and the first build begin.
            tokio::time::sleep(Duration::from_secs(90)).await;
            let mut every = tokio::time::interval(Duration::from_secs(600));
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let mut seen: Option<(i64, i64)> = None;
            loop {
                every.tick().await;
                let now = tradoor_brokers::now_ms();
                let newest = (v.newest)();
                // The newest day and when it was first seen: worked out a quarter of an hour on.
                if let Some(d) = newest
                    && seen.is_none_or(|(s, _)| s != d)
                {
                    seen = Some((d, now));
                }
                let due = {
                    let last = v.last.lock().unwrap_or_else(|e| e.into_inner());
                    match (newest, seen, last.0) {
                        (Some(_), _, None) => true,
                        (Some(d), Some((_, at)), Some(l)) if d != l => now - at >= 15 * 60_000,
                        (Some(d), _, Some(l)) if d == l => !last.2 && now - last.1 >= 3 * 3_600_000,
                        _ => false,
                    }
                };
                if due {
                    v.clone().run_now();
                }
            }
        });
        vol
    }

    /// Works the forecasts out now on a thread of its own (one run at a time).
    pub fn run_now(self: Arc<Self>) {
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let v = self.clone();
        let spawned = std::thread::Builder::new()
            .name("vol".into())
            .spawn(move || {
                crate::edgelab::lower_priority();
                let _turn = heavy_turn();
                let started = std::time::Instant::now();
                let src = (v.sources)();
                let newest = (v.newest)();
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    v.build(src.as_ref(), newest)
                }));
                let failed = match result {
                    Ok(Ok(n)) => {
                        tracing::info!(
                            stocks = n,
                            secs = started.elapsed().as_secs(),
                            "volatility forecasts worked out"
                        );
                        false
                    }
                    Ok(Err(e)) => {
                        tracing::warn!(error = format!("{e:#}"), "volatility forecasts");
                        true
                    }
                    Err(_) => {
                        tracing::error!("volatility forecasts: the run panicked");
                        true
                    }
                };
                // A run that failed is tried again three hours on (or with the next day), not every ten minutes.
                if failed {
                    *v.last.lock().unwrap_or_else(|e| e.into_inner()) =
                        (newest, tradoor_brokers::now_ms(), false);
                }
                v.running.store(false, Ordering::SeqCst);
            });
        if spawned.is_err() {
            self.running.store(false, Ordering::SeqCst);
        }
    }

    fn rv_path(&self, symbol: &str) -> PathBuf {
        self.dir.join("rv").join(format!("{symbol}.json"))
    }

    /// A stock's realised variances for its days, read from its 5-minute bars where not kept.
    fn rv_of(&self, src: &dyn DataSource, symbol: &str, days: &[i64]) -> HashMap<i64, f64> {
        let path = self.rv_path(symbol);
        let mut kept: RvFile = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let (Some(&first), Some(&last)) = (days.first(), days.last()) else {
            return HashMap::new();
        };
        let span = src.intraday_span(symbol);
        // 5-minute days older than those read before have been imported since: all read again.
        let older = matches!((span, kept.span_from), (Some((a, _)), Some(f)) if a < f);
        let from = if kept.checked > 0 && !older {
            (kept.checked - RECHECK_DAYS).max(first)
        } else {
            first
        };
        if from <= last && span.is_some_and(|(a, b)| b >= from && a <= last) {
            let mut by_day: BTreeMap<i64, Vec<(f64, f64)>> = BTreeMap::new();
            for c in src.intraday(symbol, from, last) {
                by_day
                    .entry(day_of_ms(c.open_time))
                    .or_default()
                    .push((c.open, c.close));
            }
            kept.rv.retain(|(d, _)| *d < from);
            kept.rv.extend(
                by_day
                    .into_iter()
                    .filter_map(|(d, bars)| Some((d, realised_variance(&bars)?))),
            );
        }
        kept.checked = kept.checked.max(last);
        if let Some((a, _)) = span {
            kept.span_from = Some(kept.span_from.map_or(a, |f| f.min(a)));
        }
        // Only the window's days are kept.
        kept.rv.retain(|(d, _)| *d >= first);
        if let Err(e) = write_json(&path, &kept) {
            tracing::warn!(
                error = format!("{e:#}"),
                stock = symbol,
                "keeping realised variance"
            );
        }
        kept.rv.into_iter().collect()
    }

    /// Every stock's forecast after `newest`; how many were worked out.
    fn build(&self, src: &dyn DataSource, newest: Option<i64>) -> anyhow::Result<usize> {
        let newest = newest.ok_or_else(|| anyhow::anyhow!("no bhavcopy day kept yet"))?;
        std::fs::create_dir_all(self.dir.join("rv"))?;
        // Each stock's days, and how much it trades.
        let mut prepared: Vec<Turnover<String, Prepared, (Sums, Sums)>> = Vec::new();
        for st in src.stocks() {
            // Its realised variances are kept under its symbol: never a name that leaves the folder.
            if !file_safe(&st.symbol) {
                continue;
            }
            let mut daily = src.daily(&st.symbol);
            if daily.last().is_none_or(|b| b.day != newest) || daily.len() < MIN_DAYS {
                continue;
            }
            daily.drain(..daily.len().saturating_sub(HISTORY));
            let days: Vec<i64> = daily.iter().map(|b| b.day).collect();
            let rv = self.rv_of(src, &st.symbol, &days);
            let obs: Vec<DayObs> = daily
                .iter()
                .map(|b| DayObs {
                    day: b.day,
                    open: b.open,
                    high: b.high,
                    low: b.low,
                    close: b.close,
                    rv: rv.get(&b.day).copied(),
                })
                .collect();
            let turnover = daily
                .iter()
                .rev()
                .take(20)
                .map(|b| b.close * b.volume)
                .sum::<f64>()
                / 20.0;
            let p = Prepared::new(&obs);
            let sums = p.sums();
            let keep = (p.var.len() >= 250).then_some(obs);
            prepared.push((st.symbol, p, sums, turnover, keep));
            // Only the most traded stocks' days are needed again (the pool's test): the rest let go as
            // they fall behind, so the whole universe's bars are never held at once.
            if prepared.iter().filter(|p| p.4.is_some()).count() > 2 * LIQUID {
                drop_all_but_liquid(&mut prepared);
            }
        }
        if prepared.is_empty() {
            anyhow::bail!("no stock traded on the newest day has {MIN_DAYS} days");
        }
        // The liquid ones, for the pool and the test.
        let mut liquid: Vec<usize> = (0..prepared.len())
            .filter(|&i| prepared[i].4.is_some())
            .collect();
        liquid.sort_by(|&a, &b| prepared[b].3.total_cmp(&prepared[a].3));
        liquid.truncate(LIQUID);
        if liquid.len() < 5 {
            // A young store: the pool from every stock there is.
            liquid = (0..prepared.len()).collect();
        }

        let mut fits: Fits = std::fs::read(self.dir.join("fits.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let sessions_since = prepared
            .iter()
            .map(|p| p.1.day.iter().filter(|&&d| d > fits.fitted_on).count())
            .max()
            .unwrap_or(0);
        let refit = fits.pool.is_none() || sessions_since >= REFIT_EVERY;
        if refit {
            let sums: Vec<(Sums, Sums)> = liquid.iter().map(|&i| prepared[i].2).collect();
            let pool = pooled(&sums)
                .ok_or_else(|| anyhow::anyhow!("too few days to fit the pooled model"))?;
            fits = Fits {
                fitted_on: newest,
                pool: Some(pool),
                stocks: BTreeMap::new(),
            };
            for (symbol, _, sums, _, _) in &prepared {
                if let Some(m) = model(sums, &pool, KAPPA) {
                    fits.stocks.insert(symbol.clone(), m);
                }
            }
            write_json(&self.dir.join("fits.json"), &fits)?;
            let panel: Vec<Vec<DayObs>> = liquid
                .iter()
                .filter_map(|&i| prepared[i].4.clone())
                .collect();
            match validate(&panel, Config::default()) {
                Some(v) => {
                    let line = v
                        .scores
                        .iter()
                        .map(|s| format!("{} QLIKE {:.3} MSE {:.2}", s.name, s.qlike, s.mse))
                        .collect::<Vec<_>>()
                        .join("; ");
                    tracing::info!(
                        stocks = v.stocks,
                        stock_days = v.stock_days,
                        har_wins = v.har_wins,
                        scores = line,
                        "volatility forecast validated out of sample"
                    );
                    write_json(&self.dir.join("validation.json"), &v)?;
                    *self.validation.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(v));
                }
                None => tracing::info!(
                    "volatility forecast: too little history yet to validate out of sample"
                ),
            }
        }
        let pool = fits.pool.ok_or_else(|| anyhow::anyhow!("no pooled fit"))?;
        let next = self
            .clock
            .next_trading_day(IstDate::of_ms(newest * DAY + 12 * 3_600_000))
            .map(|d| d.utc_midnight_ms().div_euclid(DAY));
        let mut rows = HashMap::new();
        for (symbol, p, sums, _, _) in &prepared {
            // A stock new since the refit: its own model on the kept pool.
            let Some(m) = fits
                .stocks
                .get(symbol)
                .copied()
                .or_else(|| model(sums, &pool, KAPPA))
            else {
                continue;
            };
            let Some(outlook) = p.outlook(&m) else {
                continue;
            };
            let bands = p
                .bands(&m, BAND_DAYS)
                .into_iter()
                .filter_map(|(d, s, c)| Some((d.or(next)?, s as f32, c as f32)))
                .collect();
            rows.insert(symbol.clone(), Row { outlook, bands });
        }
        let n = rows.len();
        *self.snapshot.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(Snapshot {
            day: Some(newest),
            next,
            built_at: tradoor_brokers::now_ms(),
            rows,
        });
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let second = last.0 == Some(newest);
        *last = (Some(newest), tradoor_brokers::now_ms(), second);
        Ok(n)
    }

    fn snapshot(&self) -> Arc<Snapshot> {
        self.snapshot
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

/// A stock's row while the forecasts are worked out: its symbol, days and sums, 20-day turnover, and its daily bars where kept.
type Turnover<A, B, C> = (A, B, C, f64, Option<Vec<DayObs>>);

/// Lets go of the kept days of every stock but the [`LIQUID`] most traded among those keeping theirs.
fn drop_all_but_liquid<A, B, C>(prepared: &mut [Turnover<A, B, C>]) {
    let mut kept: Vec<usize> = (0..prepared.len())
        .filter(|&i| prepared[i].4.is_some())
        .collect();
    if kept.len() <= LIQUID {
        return;
    }
    kept.sort_by(|&a, &b| prepared[b].3.total_cmp(&prepared[a].3).then(a.cmp(&b)));
    for &i in &kept[LIQUID..] {
        prepared[i].4 = None;
    }
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> anyhow::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(value)?)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// A symbol that is a plain file name: letters, digits, `_`, `-`, `&`, at most 64.
fn file_safe(symbol: &str) -> bool {
    (1..=64).contains(&symbol.len())
        && symbol
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'&')
}

/// `index:RELIANCE_NS` as stored: `RELIANCE_NS`; anything but an NSE stock is none.
fn symbol_of(market: &str) -> Option<&str> {
    let s = market.strip_prefix("index:")?;
    (s.ends_with("_NS")
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'&'))
    .then_some(s)
}

fn round(x: f64, places: i32) -> f64 {
    let f = 10f64.powi(places);
    (x * f).round() / f
}

/// A row as the page reads it: percentages, rupees, days as their UTC midnight in ms.
fn row_json(market: &str, snap: &Snapshot, r: &Row) -> Value {
    let o = &r.outlook;
    json!({
        "market": market,
        "day": o.day * DAY,
        "next": snap.next.map(|d| d * DAY),
        "close": o.close,
        "sigma1": round(o.sigma1 * 100.0, 3),
        "sigma5": round(o.sigma5 * 100.0, 3),
        "band": round(o.band, 2),
        "lastReturn": o.last_return.map(|r| round(r * 100.0, 3)),
        "lastMove": o.last_move.map(|m| round(m, 2)),
        "percentile": o.percentile.map(|p| round(p, 0)),
        "level": o.level,
        "source": if o.measured { "5-min" } else { "daily range" },
        "own": round(o.own, 2),
        "days": o.days,
    })
}

// ------------------------------------------------------------------ the API

#[derive(Clone)]
pub struct VolApi {
    pub vol: Arc<Vol>,
    pub auth: Auth,
}

pub fn router<S>(api: VolApi) -> Router<S> {
    Router::new()
        .route("/", get(rows))
        .route("/days", get(days))
        .route("/validation", get(validation))
        .with_state(api)
}

async fn owner(api: &VolApi, headers: HeaderMap) -> ApiResult<()> {
    let (caller, account) = (api.auth)(headers).await;
    owner_only(caller, account.as_deref(), "see volatility forecasts").map(|_| ())
}

fn private(body: Value) -> Response {
    (
        [(header::CACHE_CONTROL, "private, max-age=600")],
        Json(body),
    )
        .into_response()
}

#[derive(Deserialize)]
pub struct Ask {
    market: Option<String>,
    markets: Option<String>,
}

/// `GET /api/vol?market=index:RELIANCE_NS`: one stock's forecast (404 when it
/// has none); `?markets=a,b,…` (at most [`MAX_MARKETS`]): `{day, next, rows}`
/// by market, those without one left out.
async fn rows(
    State(api): State<VolApi>,
    headers: HeaderMap,
    Query(ask): Query<Ask>,
) -> ApiResult<Response> {
    owner(&api, headers).await?;
    let snap = api.vol.snapshot();
    if let Some(market) = ask.market {
        let row = symbol_of(&market)
            .and_then(|s| snap.rows.get(s))
            .ok_or_else(|| {
                ApiError::not_found(if snap.day.is_none() {
                    "the forecasts are still being worked out"
                } else {
                    "no forecast for this market: NSE stocks with 60 days or more only"
                })
            })?;
        return Ok(private(row_json(&market, &snap, row)));
    }
    let list: Vec<&str> = ask
        .markets
        .as_deref()
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .collect();
    if list.len() > MAX_MARKETS {
        return Err(ApiError::bad_request(format!(
            "ask for at most {MAX_MARKETS} markets"
        )));
    }
    let rows: serde_json::Map<String, Value> = list
        .iter()
        .filter_map(|m| {
            Some((
                m.to_string(),
                row_json(m, &snap, snap.rows.get(symbol_of(m)?)?),
            ))
        })
        .collect();
    Ok(private(
        json!({ "day": snap.day.map(|d| d * DAY), "next": snap.next.map(|d| d * DAY), "builtAt": snap.built_at, "rows": rows }),
    ))
}

#[derive(Deserialize)]
pub struct OneAsk {
    market: String,
}

/// `GET /api/vol/days?market=`: `[[day ms, σ %, the close it is around], …]`,
/// the σ forecast for each of the last sessions from the close before it (the
/// current fit's), then the next session's: as `/api/delivery` gives its rows,
/// for the chart's "Expected move" band (engine/delivery.ts).
async fn days(
    State(api): State<VolApi>,
    headers: HeaderMap,
    Query(ask): Query<OneAsk>,
) -> ApiResult<Response> {
    owner(&api, headers).await?;
    let snap = api.vol.snapshot();
    let row = symbol_of(&ask.market)
        .and_then(|s| snap.rows.get(s))
        .ok_or_else(|| ApiError::not_found("no forecast for this market"))?;
    let list: Vec<Value> = row
        .bands
        .iter()
        .map(|&(d, s, c)| json!([d * DAY, round(s as f64 * 100.0, 3), round(c as f64, 2)]))
        .collect();
    Ok(private(Value::Array(list)))
}

/// `GET /api/vol/validation`: the last out-of-sample comparison (crates/volatility `Validation`).
async fn validation(State(api): State<VolApi>, headers: HeaderMap) -> ApiResult<Response> {
    owner(&api, headers).await?;
    let v = api
        .vol
        .validation
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let v = v.ok_or_else(|| {
        ApiError::not_found("not validated yet: it needs a year and more of history")
    })?;
    Ok(private(serde_json::to_value(&*v).unwrap_or(Value::Null)))
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;
    use tradoor_edgelab::synth::{Spec, generate};

    use super::*;
    use crate::brokers::Caller;

    fn temp_dir() -> PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!(
            "tradoor-vol-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn rig(spec: Spec) -> (Arc<Vol>, Arc<tradoor_edgelab::synth::SynthMarket>, PathBuf) {
        let market = Arc::new(generate(spec));
        let newest = market
            .daily
            .values()
            .filter_map(|d| d.last().map(|b| b.day))
            .max();
        let src = market.clone();
        let sources: crate::edgelab::Sources = Arc::new(move || src.clone() as Arc<dyn DataSource>);
        let dir = temp_dir();
        (
            Vol::new(&dir, sources, Arc::new(move || newest), NseClock::new()),
            market,
            dir,
        )
    }

    fn api(vol: Arc<Vol>, caller: Caller) -> Router {
        let auth: Auth = Arc::new(move |_| {
            Box::pin(async move {
                (
                    caller,
                    (caller != Caller::Anonymous).then(|| "acct".to_string()),
                )
            })
        });
        router(VolApi { vol, auth })
    }

    /// `uri` after `/api/vol` asked of the router, served on a port of its own.
    async fn get_json(app: Router, uri: &str) -> (StatusCode, Value) {
        let app: Router = Router::new().nest("/api/vol", app);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let uri = uri.strip_prefix('/').map_or(uri.to_string(), |u| {
            if u.starts_with('?') {
                u.to_string()
            } else {
                format!("/{u}")
            }
        });
        let res = reqwest::get(format!("http://{addr}/api/vol{uri}"))
            .await
            .unwrap();
        let status = StatusCode::from_u16(res.status().as_u16()).unwrap();
        let body = res.text().await.unwrap();
        server.abort();
        (status, serde_json::from_str(&body).unwrap_or(Value::Null))
    }

    #[tokio::test]
    async fn forecasts_are_the_owners_alone_and_read_as_the_page_wants() {
        let (vol, market, dir) = rig(Spec {
            stocks: 8,
            days: 420,
            intraday_days: 120,
            ..Spec::default()
        });
        let newest = market
            .daily
            .values()
            .filter_map(|d| d.last().map(|b| b.day))
            .max();
        let n = vol.build(market.as_ref(), newest).unwrap();
        assert_eq!(n, 8);
        let sym = &market.stocks[0].symbol;
        let uri = format!("/?market=index:{sym}");
        assert_eq!(
            get_json(api(vol.clone(), Caller::Anonymous), &uri).await.0,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            get_json(api(vol.clone(), Caller::Account), &uri).await.0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            get_json(api(vol.clone(), Caller::Account), "/validation")
                .await
                .0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            get_json(
                api(vol.clone(), Caller::Anonymous),
                &format!("/days?market=index:{sym}")
            )
            .await
            .0,
            StatusCode::UNAUTHORIZED
        );
        let (status, row) = get_json(api(vol.clone(), Caller::Owner), &uri).await;
        assert_eq!(status, StatusCode::OK, "{row}");
        let (sigma1, close, band) = (
            row["sigma1"].as_f64().unwrap(),
            row["close"].as_f64().unwrap(),
            row["band"].as_f64().unwrap(),
        );
        assert!(sigma1 > 0.1 && sigma1 < 20.0, "{row}");
        assert!((band - close * sigma1 / 100.0).abs() < 0.02, "{row}");
        assert!(row["sigma5"].as_f64().unwrap() > sigma1);
        assert!(["low", "normal", "high"].contains(&row["level"].as_str().unwrap()));
        assert_eq!(row["source"], "5-min");
        // In bulk: the known ones, an unknown one left out.
        let (_, bulk) = get_json(
            api(vol.clone(), Caller::Owner),
            &format!("/?markets=index:{sym},index:NOPE_NS,binance:BTC"),
        )
        .await;
        assert_eq!(bulk["rows"].as_object().unwrap().len(), 1);
        // The bands: the last sessions', then the next one's, after the newest day.
        let (_, days) = get_json(
            api(vol.clone(), Caller::Owner),
            &format!("/days?market=index:{sym}"),
        )
        .await;
        let days = days.as_array().unwrap();
        assert!(days.len() > 200);
        let last = days.last().unwrap();
        assert!(last[0].as_i64().unwrap() > newest.unwrap() * DAY);
        assert_eq!(last[2].as_f64().unwrap(), close);
        // An unknown market: 404.
        assert_eq!(
            get_json(api(vol.clone(), Caller::Owner), "/?market=index:NOPE_NS")
                .await
                .0,
            StatusCode::NOT_FOUND
        );
        // The realised variances and the fits were kept.
        assert!(
            dir.join("vol")
                .join("rv")
                .join(format!("{sym}.json"))
                .is_file()
        );
        assert!(dir.join("vol").join("fits.json").is_file());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn refits_wait_a_week_and_validation_needs_history() {
        let (vol, market, dir) = rig(Spec {
            stocks: 6,
            days: 620,
            intraday_days: 60,
            ..Spec::default()
        });
        let newest = market
            .daily
            .values()
            .filter_map(|d| d.last().map(|b| b.day))
            .max()
            .unwrap();
        vol.build(market.as_ref(), Some(newest)).unwrap();
        let fitted: Fits =
            serde_json::from_slice(&std::fs::read(dir.join("vol").join("fits.json")).unwrap())
                .unwrap();
        assert_eq!(fitted.fitted_on, newest);
        // 620 days: a year of test after 250 of training (and the HAR's month).
        let (status, v) = get_json(api(vol.clone(), Caller::Owner), "/validation").await;
        assert_eq!(status, StatusCode::OK, "{v}");
        assert_eq!(v["scores"].as_array().unwrap().len(), 4);
        // Run again on the same day: the kept fit is used, not refitted.
        std::fs::write(
            dir.join("vol").join("fits.json"),
            serde_json::to_vec(&Fits {
                fitted_on: newest,
                ..fitted.clone()
            })
            .unwrap(),
        )
        .unwrap();
        vol.build(market.as_ref(), Some(newest)).unwrap();
        let again: Fits =
            serde_json::from_slice(&std::fs::read(dir.join("vol").join("fits.json")).unwrap())
                .unwrap();
        assert_eq!(again.fitted_on, newest);
        // The kept realised variances are read back, not recomputed past the last week.
        let rv: RvFile = serde_json::from_slice(
            &std::fs::read(
                dir.join("vol")
                    .join("rv")
                    .join(format!("{}.json", market.stocks[0].symbol)),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(rv.checked, newest);
        assert!(rv.rv.len() >= 55, "{}", rv.rv.len());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_the_most_traded_keep_their_days() {
        let mut p: Vec<Turnover<(), (), ()>> = (0..2 * LIQUID + 1)
            .map(|i| ((), (), (), i as f64, Some(Vec::new())))
            .collect();
        p.push(((), (), (), 1e12, None));
        drop_all_but_liquid(&mut p);
        let kept: Vec<f64> = p.iter().filter(|r| r.4.is_some()).map(|r| r.3).collect();
        assert_eq!(kept.len(), LIQUID);
        assert!(
            kept.iter().all(|&t| t > (LIQUID as f64)),
            "the top {LIQUID} by turnover"
        );
        assert!(
            p.last().unwrap().4.is_none(),
            "one without days is not given any"
        );
    }

    #[test]
    fn older_five_minute_days_imported_later_are_read() {
        let (vol, market, dir) = rig(Spec {
            stocks: 2,
            days: 200,
            intraday_days: 120,
            ..Spec::default()
        });
        let newest = market
            .daily
            .values()
            .filter_map(|d| d.last().map(|b| b.day))
            .max();
        vol.build(market.as_ref(), newest).unwrap();
        let sym = &market.stocks[0].symbol;
        let path = dir.join("vol").join("rv").join(format!("{sym}.json"));
        let full: RvFile = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(full.rv.len() >= 100, "{}", full.rv.len());
        // As if the store had held only the last ten days when it was read, and the rest were imported since.
        let cut = full.rv[full.rv.len() - 10].0;
        let short = RvFile {
            checked: full.checked,
            span_from: Some(cut),
            rv: full.rv.iter().copied().filter(|(d, _)| *d >= cut).collect(),
        };
        std::fs::write(&path, serde_json::to_vec(&short).unwrap()).unwrap();
        vol.build(market.as_ref(), newest).unwrap();
        let again: RvFile = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(again.rv.len(), full.rv.len(), "the imported days read");
        assert!(again.span_from.is_some_and(|f| f < cut));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_run_waits_its_turn_behind_another_heavy_job() {
        let (vol, _market, dir) = rig(Spec {
            stocks: 3,
            days: 120,
            intraday_days: 20,
            ..Spec::default()
        });
        let turn = heavy_turn();
        vol.clone().run_now();
        std::thread::sleep(Duration::from_millis(400));
        assert!(
            vol.snapshot().day.is_none(),
            "not started while another job runs"
        );
        assert!(
            vol.running.load(Ordering::SeqCst),
            "and not asked twice meanwhile"
        );
        drop(turn);
        let t = std::time::Instant::now();
        while vol.running.load(Ordering::SeqCst) && t.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(
            vol.snapshot().day.is_some(),
            "worked out once its turn came"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_nse_stocks_are_symbols() {
        assert_eq!(symbol_of("index:M&M_NS"), Some("M&M_NS"));
        assert_eq!(symbol_of("index:NIFTY_50_NSEI"), None);
        assert_eq!(symbol_of("binance:BTCUSDT"), None);
        assert_eq!(symbol_of("index:../x_NS"), None);
        assert!(file_safe("M&M_NS") && file_safe("BAJAJ-AUTO_NS"));
        assert!(!file_safe("../x_NS") && !file_safe("a/b") && !file_safe("") && !file_safe(".."));
    }
}
