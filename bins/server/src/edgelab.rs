//! Edge Lab (docs/edgelab/design.md): backtests of the rulebook's setups over
//! the data this server keeps, the owner's alone (`/api/edgelab/*`, the
//! `/api/trade` check: 401 signed out, 403 for any other account).
//!
//! - **Data** ([`ServerSource`]): every stock's daily bars from the bhavcopy
//!   store (`{data}/series/index/{SYM}_NS/1d`, back-adjusted), its 5-min bars
//!   from the intraday store (adjusted as the charts are), NIFTY 50's, and
//!   the quarterly results kept from screener.in (`{data}/financials`). What
//!   is there is what is tested on; `GET /coverage` says what that is.
//! - **Runs**: one at a time, on a thread of its own at the lowest priority
//!   (nice 19) that rests a quarter of the time it works, so live trading is
//!   never short of a core; a panic in a run fails that run, never the lock. A run's file is
//!   `{data}/edgelab/runs/{id}.json` (0600, the folder 0700): its config, its
//!   status and, once done, its results. A run left running by a restart is
//!   marked failed when the server opens again. The newest [`KEEP`] are kept.
//! - **Defaults** come from the Trade Plan's settings (capital, risk, stops,
//!   exits) and the journal's charges model.
//! - **Today's list** (`GET /today`) reads the latest close; adding a name to
//!   the Trade Plan is the page's call to `PUT /api/trade/plan`, by the owner.
//! - **Paper tracking** ([`tracking`]): one setup followed on days to come.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tradoor_codec::Period;
use tradoor_core::time::{DAY, MINUTE};
use tradoor_core::{Candle, Interval};
use tradoor_edgelab::data::{day_str, session_open_ms};
use tradoor_edgelab::config::Mode;
use tradoor_edgelab::{DataSource, Day, DayBar, Filter, Progress, Quarter, RunConfig, RunResult, StockInfo, Variant, VariantResult};
use tradoor_store::{now_ms, DataDir};
use tradoor_venues::{MarketRef, Venue};

use crate::api::{ApiError, ApiResult};
use crate::brokers::owner_only;
use crate::intraday::{Daily, Intraday};
use crate::trade::api::Auth;

pub mod tracking;

/// Runs kept; older ones are removed when a new one starts.
pub const KEEP: usize = 40;
/// Shortlist runs kept (each holds hundreds of pairs' files).
pub const KEEP_SHORTLISTS: usize = 8;
/// A shortlist pair's file keeps its latest trades, this many (its figures are on all of them).
pub const PAIR_TRADES: usize = 1000;
/// The most a request's body may be.
pub const MAX_BODY: usize = 64 * 1024;
/// 5-min store files kept decoded while a run reads them.
const CACHED_FILES: usize = 160;
/// NIFTY 50 as the stores name it.
pub const NIFTY: &str = "NIFTY_50_NSEI";

// ------------------------------------------------------------------ the data

/// A 5-min bar kept small while cached: prices to the paisa fit an f32's precision when rounded back.
#[derive(Clone, Copy)]
struct Compact {
    t: i64,
    v: [f32; 5],
}

impl Compact {
    fn of(c: &Candle) -> Self {
        Self { t: c.open_time, v: [c.open as f32, c.high as f32, c.low as f32, c.close as f32, c.volume as f32] }
    }

    fn candle(&self) -> Candle {
        let px = |x: f32| (x as f64 * 100.0).round() / 100.0;
        Candle { open_time: self.t, open: px(self.v[0]), high: px(self.v[1]), low: px(self.v[2]), close: px(self.v[3]), volume: (self.v[4] as f64).round(), quote_volume: None, taker_buy: None }
    }
}

/// A small least-recently-used cache of decoded store files.
#[derive(Default)]
struct Lru {
    map: HashMap<(String, String), Arc<Vec<Compact>>>,
    order: VecDeque<(String, String)>,
}

impl Lru {
    fn get(&mut self, k: &(String, String)) -> Option<Arc<Vec<Compact>>> {
        let v = self.map.get(k)?.clone();
        if let Some(i) = self.order.iter().position(|x| x == k) {
            let k = self.order.remove(i).expect("just found");
            self.order.push_back(k);
        }
        Some(v)
    }

    fn put(&mut self, k: (String, String), v: Arc<Vec<Compact>>) {
        if self.map.insert(k.clone(), v).is_none() {
            self.order.push_back(k);
        }
        while self.order.len() > CACHED_FILES {
            if let Some(old) = self.order.pop_front() {
                self.map.remove(&old);
            }
        }
    }
}

/// Each stock's ticker by its symbol (the bhavcopy's listing), and a stock's corporate actions.
pub type Listing = Arc<dyn Fn() -> HashMap<String, String> + Send + Sync>;
pub type Actions = Arc<dyn Fn(&str) -> Daily + Send + Sync>;
/// Every kept day's delivery by NSE ticker (bhavcopy.rs's delivery files).
pub type Delivery = Arc<dyn Fn() -> HashMap<String, Vec<(i64, f64, f64)>> + Send + Sync>;

/// What only a test of every company reads (Edge Lab's swing plans).
pub struct Companies {
    /// The companies listed now, by symbol: no funds.
    pub listed: Box<dyn Fn() -> std::collections::HashSet<String> + Send + Sync>,
    /// Those that have stopped trading, by ticker, with their days (bhavcopy.rs `gone`).
    #[allow(clippy::type_complexity)]
    pub gone: Box<dyn Fn(&AtomicBool) -> Vec<(String, Vec<DayBar>)> + Send + Sync>,
    /// A stock's days, or NIFTY 50's, the broker's older ones before them.
    pub joined: Box<dyn Fn(&str) -> Vec<DayBar> + Send + Sync>,
}

/// The server's stores as Edge Lab reads them. One per run (its caches are the run's).
pub struct ServerSource {
    series: DataDir,
    intraday: Arc<Intraday>,
    financials: PathBuf,
    tickers: HashMap<String, String>,
    actions: Actions,
    files: Mutex<Lru>,
    daily_of: Mutex<HashMap<String, Arc<Daily>>>,
    delivery: Option<Delivery>,
    companies: Option<Arc<Companies>>,
}

fn market(symbol: &str) -> Option<MarketRef> {
    MarketRef::new(Venue::Index, symbol)
}

/// The file name financials.rs keeps a ticker's page under.
fn financials_file(ticker: &str) -> String {
    let name: String = ticker.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    format!("{name}.json")
}

impl ServerSource {
    pub fn new(data_dir: &Path, intraday: Arc<Intraday>, listing: &Listing, actions: Actions) -> Self {
        Self {
            series: DataDir::new(data_dir.join("series")),
            intraday,
            financials: data_dir.join("financials"),
            tickers: listing(),
            actions,
            files: Mutex::new(Lru::default()),
            daily_of: Mutex::new(HashMap::new()),
            delivery: None,
            companies: None,
        }
    }

    /// With every company there is and was, for the swing plans.
    pub fn with_companies(mut self, c: Arc<Companies>) -> Self {
        self.companies = Some(c);
        self
    }

    /// With the delivery files' history, for the delivery screens.
    pub fn with_delivery(mut self, d: Delivery) -> Self {
        self.delivery = Some(d);
        self
    }

    fn ticker_of(&self, symbol: &str) -> String {
        self.tickers.get(symbol).cloned().unwrap_or_else(|| symbol.strip_suffix("_NS").unwrap_or(symbol).to_string())
    }

    fn day_bars(&self, symbol: &str) -> Vec<DayBar> {
        let Some(m) = market(symbol) else { return Vec::new() };
        let ticks = self.series.read_range(&m, Interval::D1, 0, i64::MAX / 4).ok().flatten();
        ticks
            .map(|t| t.to_candles())
            .unwrap_or_default()
            .into_iter()
            .map(|c| DayBar { day: c.open_time.div_euclid(DAY), open: c.open, high: c.high, low: c.low, close: c.close, volume: c.volume })
            .collect()
    }

    fn daily_actions(&self, symbol: &str) -> Arc<Daily> {
        if let Some(d) = self.daily_of.lock().unwrap_or_else(|e| e.into_inner()).get(symbol) {
            return d.clone();
        }
        let d = Arc::new((self.actions)(symbol));
        self.daily_of.lock().unwrap_or_else(|e| e.into_inner()).insert(symbol.to_string(), d.clone());
        d
    }

    /// The 5-min bars of `symbol` in `[from, to)` ms, from its store files (cached).
    fn five(&self, symbol: &str, from: i64, to: i64) -> Vec<Candle> {
        let Some(m) = market(symbol) else { return Vec::new() };
        let mut periods: Vec<Period> = self.series.periods(&m, Interval::M5).unwrap_or_default().into_iter().filter(|p| p.start() < to && p.end() > from).collect();
        // A finer file is the newer write where two overlap: last, so it wins.
        periods.sort_by_key(|p| (std::cmp::Reverse(p.tier()), p.start()));
        let mut by_time: BTreeMap<i64, Candle> = BTreeMap::new();
        for p in periods {
            let key = (symbol.to_string(), p.name());
            let cached = self.files.lock().unwrap_or_else(|e| e.into_inner()).get(&key);
            let bars = match cached {
                Some(b) => b,
                None => {
                    let read = self.series.read(&m, Interval::M5, p).ok().flatten().map(|t| t.to_candles()).unwrap_or_default();
                    let b = Arc::new(read.iter().map(Compact::of).collect::<Vec<_>>());
                    self.files.lock().unwrap_or_else(|e| e.into_inner()).put(key, b.clone());
                    b
                }
            };
            let i = bars.partition_point(|c| c.t < from);
            for c in bars[i..].iter().take_while(|c| c.t < to) {
                by_time.insert(c.t, c.candle());
            }
        }
        by_time.into_values().collect()
    }
}

/// From the first session's 05:15 IST to the last one's 23:15: every bar of those days.
fn day_range(from: Day, to: Day) -> (i64, i64) {
    (session_open_ms(from) - 4 * 60 * MINUTE, session_open_ms(to) + 14 * 60 * MINUTE)
}

impl DataSource for ServerSource {
    fn stocks(&self) -> Vec<StockInfo> {
        let dir = self.series.root().join("index");
        let mut out: Vec<StockInfo> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter_map(|e| e.file_name().to_str().map(str::to_string))
            .filter(|s| s.ends_with("_NS") && dir.join(s).join("1d").is_dir())
            .map(|symbol| {
                let ticker = self.ticker_of(&symbol);
                let class = crate::sectors::Map::get().class_of(&ticker);
                StockInfo { symbol, ticker, sector: class.sector, industry: class.industry }
            })
            .collect();
        out.sort_by(|a, b| a.symbol.cmp(&b.symbol));
        out
    }

    fn daily(&self, symbol: &str) -> Vec<DayBar> {
        self.day_bars(symbol)
    }

    fn index_daily(&self) -> Vec<DayBar> {
        self.day_bars(NIFTY)
    }

    fn intraday(&self, symbol: &str, from: Day, to: Day) -> Vec<Candle> {
        let (a, b) = day_range(from, to);
        let bars = self.five(symbol, a, b);
        self.intraday.adjusted(bars, &self.daily_actions(symbol))
    }

    fn index_intraday(&self, from: Day, to: Day) -> Vec<Candle> {
        let (a, b) = day_range(from, to);
        self.intraday.adjusted(self.five(NIFTY, a, b), &Daily::default())
    }

    fn quarters(&self, symbol: &str) -> Option<Vec<Quarter>> {
        let bytes = std::fs::read(self.financials.join(financials_file(&self.ticker_of(symbol)))).ok()?;
        let c: crate::financials::Company = serde_json::from_slice(&bytes).ok()?;
        quarters_of(&c)
    }

    fn intraday_span(&self, symbol: &str) -> Option<(Day, Day)> {
        let (a, b) = self.intraday.span(symbol, Interval::M5)?;
        Some((tradoor_edgelab::data::day_of_ms(a), tradoor_edgelab::data::day_of_ms(b)))
    }

    fn delivery(&self) -> HashMap<String, Vec<(Day, f64, f64)>> {
        let Some(d) = &self.delivery else { return HashMap::new() };
        let by_ticker = d();
        self.tickers.iter().filter_map(|(symbol, ticker)| by_ticker.get(ticker).map(|v| (symbol.clone(), v.clone()))).collect()
    }

    fn companies(&self) -> Vec<StockInfo> {
        let all = self.stocks();
        match &self.companies {
            Some(c) => {
                let listed = (c.listed)();
                all.into_iter().filter(|s| listed.contains(&s.symbol)).collect()
            }
            None => all,
        }
    }

    fn gone(&self, cancel: &AtomicBool) -> Vec<(StockInfo, Vec<DayBar>)> {
        let Some(c) = &self.companies else { return Vec::new() };
        // A ticker may be another company's by now: a name of its own.
        (c.gone)(cancel).into_iter().enumerate().map(|(i, (ticker, bars))| (StockInfo { symbol: format!("{ticker}#{i}"), ticker, sector: None, industry: None }, bars)).collect()
    }

    fn joined(&self, symbol: &str) -> Vec<DayBar> {
        self.companies.as_ref().map_or_else(|| self.day_bars(symbol), |c| (c.joined)(symbol))
    }

    fn index_joined(&self) -> Vec<DayBar> {
        self.joined(NIFTY)
    }

    fn stamp(&self) -> Option<String> {
        // NIFTY's own days are built with the stocks'.
        let nifty = self.index_daily();
        nifty.first().zip(nifty.last()).map(|(a, b)| format!("{}|{}|{}|{}", nifty.len(), day_str(a.day), day_str(b.day), b.close))
    }

    fn benchmark_daily(&self, name: &str) -> Vec<DayBar> {
        if name.ends_with("_NSEI") && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') { self.day_bars(name) } else { Vec::new() }
    }
}

/// A company page's quarterly sales (or revenue) and net profit by quarter end, oldest first.
pub fn quarters_of(c: &crate::financials::Company) -> Option<Vec<Quarter>> {
    let t = c.tables.get("quarters")?;
    let line = |names: &[&str]| t.rows.iter().find(|r| names.iter().any(|n| r.label.eq_ignore_ascii_case(n))).map(|r| r.values.clone());
    let (sales, profit) = (line(&["Sales", "Revenue"]), line(&["Net Profit"]));
    let mut out: Vec<Quarter> = t
        .columns
        .iter()
        .enumerate()
        .filter_map(|(i, col)| {
            let end = crate::financials::period_end(col)?;
            let at = |v: &Option<Vec<Option<f64>>>| v.as_ref().and_then(|v| v.get(i).copied().flatten());
            Some(Quarter { end, sales: at(&sales), profit: at(&profit) })
        })
        .collect();
    out.sort_by_key(|q| q.end);
    (!out.is_empty()).then_some(out)
}

// ------------------------------------------------------------------ the runs

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VariantMeta {
    pub id: String,
    pub label: String,
    pub trades: usize,
    pub expectancy_r: f64,
    pub verdict: String,
}

/// A run as the list shows it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RunMeta {
    pub id: String,
    /// `running`, `done`, `failed` or `cancelled`.
    pub status: String,
    pub created_at: i64,
    pub finished_at: Option<i64>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub carry: bool,
    pub variants: Vec<VariantMeta>,
    pub error: Option<String>,
    /// What the run tested; old runs are the universe mode.
    #[serde(default)]
    pub mode: Mode,
    /// Shortlist runs: pairs run, judged and passed as an edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pairs: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub judged: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edges: Option<usize>,
    /// Swing plans: the days it was worked out from; the same days and settings, and it is the answer again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stamp: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunFile {
    #[serde(flatten)]
    pub meta: RunMeta,
    pub config: RunConfig,
    pub result: Option<RunResult>,
}

struct Job {
    id: String,
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<Progress>>,
}

pub type Sources = Arc<dyn Fn() -> Arc<dyn DataSource> + Send + Sync>;
pub type Defaults = Arc<dyn Fn() -> RunConfig + Send + Sync>;

pub struct EdgeLab {
    dir: PathBuf,
    source: Sources,
    defaults: Defaults,
    job: Mutex<Option<Job>>,
    coverage: Mutex<Option<(i64, Value)>>,
    /// Between sessions the run sleeps this long, so it never holds a core for long.
    pause: std::time::Duration,
    pub tracks: Arc<tracking::Tracking>,
}

fn new_id(now: i64) -> String {
    let mut b = [0u8; 3];
    getrandom::fill(&mut b).expect("the system's randomness");
    let ist = now + tradoor_engine::price::IST_OFFSET_MS;
    let d = day_str(ist.div_euclid(DAY)).replace('-', "");
    let s = ist.rem_euclid(DAY) / 1000;
    format!("{d}-{:02}{:02}{:02}-{:02x}{:02x}{:02x}", s / 3600, s / 60 % 60, s % 60, b[0], b[1], b[2])
}

/// Makes the calling thread the machine's last call on a core (nice 19), on
/// Linux; elsewhere nothing. Whether it did.
pub fn lower_priority() -> bool {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: plain syscalls on the calling thread's own id; no memory is handed over.
        unsafe {
            let tid = libc::syscall(libc::SYS_gettid) as libc::id_t;
            libc::setpriority(libc::PRIO_PROCESS, tid, 19) == 0
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

fn valid_id(id: &str) -> bool {
    (1..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// A pair's file name: `{screen}~{model}.{exit}` as letters, digits, `-`, `~` and `.` only, never `..`.
fn pair_file(pair: &str) -> Option<String> {
    ((1..=80).contains(&pair.len()) && pair.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'~' | b'.')) && !pair.contains("..") && !pair.starts_with('.')).then(|| format!("{pair}.json"))
}

fn meta_of(id: &str, status: &str, created: i64, cfg: &RunConfig, result: Option<&RunResult>, error: Option<String>) -> RunMeta {
    RunMeta {
        id: id.into(),
        status: status.into(),
        created_at: created,
        finished_at: (status != "running").then(now_ms),
        from: result.and_then(|r| r.from.clone()).or_else(|| cfg.from.clone()),
        to: result.and_then(|r| r.to.clone()).or_else(|| cfg.to.clone()),
        carry: cfg.carry,
        variants: match (cfg.mode, result) {
            (Mode::Universe, Some(r)) => r.variants.iter().map(|v| VariantMeta { id: v.id.clone(), label: v.label.clone(), trades: v.summary.trades, expectancy_r: v.summary.expectancy_r, verdict: v.verdict.kind.clone() }).collect(),
            (Mode::Universe, None) => cfg.variants.iter().map(|v| VariantMeta { id: v.id.clone(), label: v.label.clone(), trades: 0, expectancy_r: 0.0, verdict: String::new() }).collect(),
            // A shortlist run lists its edges (the matrix holds the rest).
            (Mode::Shortlists, Some(r)) => r.matrix.iter().flat_map(|m| m.cells.iter().filter(|c| c.verdict.kind == "edge").take(12).map(|c| VariantMeta { id: c.pair.clone(), label: c.pair.clone(), trades: c.trades, expectancy_r: c.expectancy_r, verdict: c.verdict.kind.clone() })).collect(),
            (Mode::Momentum, Some(r)) => r.momentum.iter().flat_map(|m| m.portfolios.iter().map(|p| VariantMeta { id: p.id.clone(), label: p.label.clone(), trades: p.rebalances, expectancy_r: p.metrics.cagr_pct, verdict: String::new() })).collect(),
            // The accounts over the later part, percent a year; the choice's own verdict.
            (Mode::Plans, Some(r)) => r.plans.iter().flat_map(|p| p.accounts.iter().map(|a| VariantMeta { id: a.id.clone(), label: a.id.clone(), trades: a.later.trades, expectancy_r: a.later.figures.a_year, verdict: if a.id == "chosen" { p.choice.as_ref().map(|c| c.verdict.clone()).unwrap_or_default() } else { String::new() } })).collect(),
            // His four stops as accounts at 1% risked, the middle list's percent a year over the later part.
            (Mode::ExitPlan, Some(r)) => r.exit_plan.iter().flat_map(|p| p.accounts.iter().filter(|a| a.risk == 1.0 && a.id.starts_with("day")).map(|a| VariantMeta { id: a.id.clone(), label: a.id.clone(), trades: a.later.trades_a_year.round() as usize, expectancy_r: a.later.a_year[1], verdict: String::new() })).collect(),
            // The main setup as accounts at 1% risked, both ways in with each exit, the same figure.
            (Mode::EntryPlan, Some(r)) => r.entry_plan.iter().flat_map(|p| p.accounts.iter().filter(|a| a.risk == 1.0 && a.exit == "day5").map(|a| VariantMeta { id: a.trigger.clone(), label: a.trigger.clone(), trades: a.later.trades_a_year.round() as usize, expectancy_r: a.later.a_year[1], verdict: String::new() })).collect(),
            // The plan and the two single buys as accounts, the same figure.
            (Mode::Parts, Some(r)) => r.parts.iter().flat_map(|p| p.accounts.iter().take(3).map(|a| VariantMeta { id: a.id.clone(), label: a.id.clone(), trades: a.later.trades_a_year.round() as usize, expectancy_r: a.later.a_year[1], verdict: String::new() })).collect(),
            _ => Vec::new(),
        },
        error,
        mode: cfg.mode,
        pairs: result.and_then(|r| r.matrix.as_ref()).map(|m| m.pairs),
        judged: result.and_then(|r| r.matrix.as_ref()).map(|m| m.judged),
        edges: result.and_then(|r| r.matrix.as_ref()).map(|m| m.edges),
        stamp: None,
    }
}

impl EdgeLab {
    /// Opens `{data}/edgelab`; runs a restart cut short are marked failed.
    pub fn open(data_dir: &Path, source: Sources, defaults: Defaults) -> Arc<Self> {
        let dir = data_dir.join("edgelab");
        let tracks = Arc::new(tracking::Tracking::open(&dir, source.clone(), defaults.clone()));
        let me = Arc::new(Self { tracks, dir, source, defaults, job: Mutex::new(None), coverage: Mutex::new(None), pause: std::time::Duration::from_millis(2) });
        for mut f in me.files() {
            if f.meta.status == "running" {
                f.meta.status = "failed".into();
                f.meta.error = Some("The server restarted during the run".into());
                f.meta.finished_at = Some(now_ms());
                me.save(&f);
            }
        }
        me
    }

    /// No pause between sessions (tests).
    #[cfg(test)]
    pub fn unpaused(self: Arc<Self>) -> Arc<Self> {
        let mut me = Arc::try_unwrap(self).ok().expect("not shared yet");
        me.pause = std::time::Duration::ZERO;
        Arc::new(me)
    }

    fn runs_dir(&self) -> PathBuf {
        self.dir.join("runs")
    }

    fn path(&self, id: &str) -> PathBuf {
        self.runs_dir().join(format!("{id}.json"))
    }

    /// A shortlist run's pairs, one file each (the main file holds the matrix).
    fn pairs_dir(&self, id: &str) -> PathBuf {
        self.runs_dir().join(format!("{id}.pairs"))
    }

    /// Writes a shortlist run's pairs to their own files and leaves the matrix in the result.
    fn save_pairs(&self, id: &str, result: &mut RunResult) {
        if result.mode != Mode::Shortlists || result.variants.is_empty() {
            return;
        }
        let dir = self.pairs_dir(id);
        if let Err(e) = tradoor_brokers::config::private_dir(&self.dir).and_then(|()| tradoor_brokers::config::private_dir(&dir)) {
            return tracing::warn!(error = %e, "edgelab: a run's pairs could not be written");
        }
        for mut v in std::mem::take(&mut result.variants) {
            let Some(name) = pair_file(&v.id) else { continue };
            if v.trades.len() > PAIR_TRADES {
                v.trades_total = Some(v.trades.len());
                v.trades.drain(..v.trades.len() - PAIR_TRADES);
            }
            match serde_json::to_vec(&v) {
                Ok(b) => {
                    if let Err(e) = tradoor_brokers::config::write_private(&dir.join(name), &b) {
                        tracing::warn!(error = %e, "edgelab: a pair could not be written");
                    }
                }
                Err(e) => tracing::warn!(error = %e, "edgelab: a pair could not be written"),
            }
        }
    }

    /// One pair of a shortlist run.
    pub fn pair(&self, id: &str, pair: &str) -> Option<VariantResult> {
        if !valid_id(id) {
            return None;
        }
        let bytes = std::fs::read(self.pairs_dir(id).join(pair_file(pair)?)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    fn remove_run(&self, id: &str) -> bool {
        let _ = std::fs::remove_dir_all(self.pairs_dir(id));
        std::fs::remove_file(self.path(id)).is_ok()
    }

    fn save(&self, f: &RunFile) {
        let bytes = match serde_json::to_vec(f) {
            Ok(b) => b,
            Err(e) => return tracing::warn!(error = %e, "edgelab: a run could not be written"),
        };
        if let Err(e) = tradoor_brokers::config::private_dir(&self.dir).and_then(|()| tradoor_brokers::config::write_private(&self.path(&f.meta.id), &bytes)) {
            tracing::warn!(error = %e, "edgelab: a run could not be written");
        }
    }

    fn load(&self, id: &str) -> Option<RunFile> {
        valid_id(id).then(|| std::fs::read(self.path(id)).ok().and_then(|b| serde_json::from_slice(&b).ok())).flatten()
    }

    fn ids(&self) -> Vec<String> {
        std::fs::read_dir(self.runs_dir()).into_iter().flatten().filter_map(Result::ok).filter_map(|e| e.file_name().to_str()?.strip_suffix(".json").map(str::to_string)).filter(|id| valid_id(id)).collect()
    }

    fn files(&self) -> Vec<RunFile> {
        let mut out: Vec<RunFile> = self.ids().into_iter().filter_map(|id| self.load(&id)).collect();
        out.sort_by(|a, b| b.meta.created_at.cmp(&a.meta.created_at).then_with(|| b.meta.id.cmp(&a.meta.id)));
        out
    }

    /// Every run's meta, newest first, read without building the results (a run file may hold thousands of trades).
    fn metas(&self) -> Vec<RunMeta> {
        let mut out: Vec<RunMeta> = self.ids().into_iter().filter_map(|id| std::fs::read(self.path(&id)).ok().and_then(|b| serde_json::from_slice::<RunMeta>(&b).ok())).collect();
        out.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.id.cmp(&a.id)));
        out
    }

    /// The runs, newest first, without their results.
    pub fn list(&self) -> Vec<RunMeta> {
        let running = self.job.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|j| j.id.clone());
        let mut metas = self.metas();
        if let Some(id) = running {
            metas.iter_mut().filter(|m| m.id == id).for_each(|m| m.status = "running".into());
        }
        metas
    }

    /// A run with its progress while it runs.
    pub fn get(&self, id: &str) -> Option<Value> {
        let f = self.load(id)?;
        let mut v = serde_json::to_value(&f).ok()?;
        if let Some(j) = self.job.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|j| j.id == id) {
            v["progress"] = serde_json::to_value(&*j.progress.lock().unwrap_or_else(|e| e.into_inner())).unwrap_or(Value::Null);
        }
        Some(v)
    }

    pub fn defaults(&self) -> RunConfig {
        (self.defaults)()
    }

    /// How long a track begun now would need, from the newest result of My entry and exit.
    pub fn track_need(&self) -> tradoor_edgelab::plans::track::Need {
        let study = self.metas().into_iter().filter(|m| m.status == "done" && m.mode == Mode::EntryPlan).find_map(|m| self.load(&m.id)?.result?.entry_plan);
        tradoor_edgelab::plans::track::Need::of(study.as_ref())
    }

    /// Starts a run of `cfg`: its id, or why not (one runs at a time).
    pub fn start(self: &Arc<Self>, cfg: RunConfig) -> Result<String, ApiError> {
        cfg.validate().map_err(ApiError::bad_request)?;
        let mut job = self.job.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(j) = job.as_ref() {
            return Err(ApiError(StatusCode::CONFLICT, format!("run {} is still running: one at a time", j.id)));
        }
        // The swing plans, or my exit plan, on the same days with the same account: the answer there is.
        let version = match cfg.mode {
            Mode::Plans => Some(tradoor_edgelab::plans::VERSION),
            Mode::ExitPlan => Some(tradoor_edgelab::plans::mine::VERSION),
            Mode::EntryPlan => Some(tradoor_edgelab::plans::setups::VERSION),
            Mode::Parts => Some(tradoor_edgelab::plans::parts::VERSION),
            _ => None,
        };
        let stamp = version.and_then(|v| Some(format!("{v}|{}", (self.source)().stamp()?)));
        if stamp.is_some() {
            let same = |f: &RunFile| f.config.plans == cfg.plans && f.config.charges == cfg.charges;
            if let Some(f) = self.metas().into_iter().filter(|m| m.status == "done" && m.mode == cfg.mode && m.stamp == stamp).filter_map(|m| self.load(&m.id)).find(same) {
                return Ok(f.meta.id);
            }
        }
        let now = now_ms();
        let id = new_id(now);
        let file = RunFile { meta: meta_of(&id, "running", now, &cfg, None, None), config: cfg.clone(), result: None };
        self.save(&file);
        self.prune();
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(Progress { phase: "queued".into(), ..Progress::default() }));
        *job = Some(Job { id: id.clone(), cancel: cancel.clone(), progress: progress.clone() });
        drop(job);
        let me = self.clone();
        let run_id = id.clone();
        let spawned = std::thread::Builder::new().name("edgelab".into()).spawn(move || {
            // Live trading first: the run takes what the machine has spare.
            lower_priority();
            let pause = me.pause;
            let started = std::time::Instant::now();
            let last = std::cell::Cell::new(std::time::Instant::now());
            // A panic in the run (a bad file, a bug) must not leave the job taken forever: caught, the run fails.
            let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let source = (me.source)();
                tradoor_edgelab::run(source.as_ref(), &cfg, &cancel, &|p: Progress| {
                    if p.phase == "simulate" && !pause.is_zero() {
                        // Rest a quarter of the time worked (2 ms at least): never more than ~80% of a core.
                        std::thread::sleep(pause.max(last.get().elapsed() / 4));
                        last.set(std::time::Instant::now());
                    }
                    *progress.lock().unwrap_or_else(|e| e.into_inner()) = p;
                })
            }));
            let (status, result, error) = match out {
                Ok(Ok(r)) => ("done", Some(r), None),
                Ok(Err(tradoor_edgelab::RunError::Cancelled)) => ("cancelled", None, None),
                Ok(Err(e)) => ("failed", None, Some(e.to_string())),
                Err(panic) => {
                    let why = panic.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| panic.downcast_ref::<String>().cloned()).unwrap_or_default();
                    tracing::error!(id = run_id, why, "edgelab: the run panicked");
                    ("failed", None, Some(format!("The run stopped on an internal error: {why}")))
                }
            };
            tracing::info!(id = run_id, status, secs = started.elapsed().as_secs(), "edgelab: run ended");
            let mut result = result;
            if let Some(r) = result.as_mut() {
                me.save_pairs(&run_id, r);
            }
            let file = RunFile { meta: RunMeta { stamp, ..meta_of(&run_id, status, now, &cfg, result.as_ref(), error) }, config: cfg, result };
            me.save(&file);
            *me.job.lock().unwrap_or_else(|e| e.into_inner()) = None;
        });
        if let Err(e) = spawned {
            *self.job.lock().unwrap_or_else(|e| e.into_inner()) = None;
            return Err(ApiError(StatusCode::SERVICE_UNAVAILABLE, format!("the run could not start: {e}")));
        }
        Ok(id)
    }

    /// Asks the running run to stop; false when `id` is not running.
    pub fn cancel(&self, id: &str) -> bool {
        match self.job.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            Some(j) if j.id == id => {
                j.cancel.store(true, Ordering::Relaxed);
                true
            }
            _ => false,
        }
    }

    /// Removes a finished run; Err when it is running.
    pub fn delete(&self, id: &str) -> Result<bool, ApiError> {
        if self.job.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|j| j.id == id) {
            return Err(ApiError(StatusCode::CONFLICT, "the run is running: cancel it first".into()));
        }
        Ok(valid_id(id) && self.remove_run(id))
    }

    fn prune(&self) {
        for m in self.metas().into_iter().filter(|m| m.status != "running").skip(KEEP) {
            self.remove_run(&m.id);
        }
        for m in self.metas().into_iter().filter(|m| m.status != "running" && m.mode == Mode::Shortlists).skip(KEEP_SHORTLISTS) {
            self.remove_run(&m.id);
        }
    }

    /// Whether a run is going on (tests).
    #[cfg(test)]
    pub fn running(&self) -> bool {
        self.job.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    /// What data there is, cached for ten minutes (it reads every stock's files).
    pub fn coverage(&self) -> Value {
        let now = now_ms();
        if let Some((at, v)) = self.coverage.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
            && now - at < 10 * MINUTE
        {
            return v.clone();
        }
        let v = coverage((self.source)().as_ref(), &self.defaults());
        *self.coverage.lock().unwrap_or_else(|e| e.into_inner()) = Some((now, v.clone()));
        v
    }

    /// The A+ list for a variant, with what the latest finished run that tested it found.
    pub fn today(&self, v: &Variant) -> Value {
        let cfg = self.defaults();
        let list = tradoor_edgelab::today((self.source)().as_ref(), &cfg, v);
        // Newest first; a run's whole file (its trades) is read only when its meta names the variant.
        let tested = self.metas().into_iter().filter(|m| m.status == "done" && m.variants.iter().any(|x| x.id == v.id)).find_map(|m| {
            let f = self.load(&m.id)?;
            let r = f.result?;
            let found = r.variants.into_iter().find(|x| x.id == v.id && x.filters == v.filters.iter().map(Filter::label).collect::<Vec<_>>())?;
            Some(json!({ "runId": f.meta.id, "finishedAt": f.meta.finished_at, "from": found.from, "to": found.to, "summary": found.summary, "outSample": found.out_sample, "verdict": found.verdict }))
        });
        json!({ "list": list, "tested": tested })
    }
}

impl EdgeLab {
    /// Today's names of the pairs that passed as an edge in the newest finished
    /// shortlist run: each pair's screen run on the latest close, with the pair's
    /// tested figures. Nothing is added anywhere: the page adds names to the Trade
    /// Plan only when the owner ticks them and confirms.
    pub fn today_pairs(&self) -> Value {
        let Some(f) = self.metas().into_iter().filter(|m| m.status == "done" && m.mode == Mode::Shortlists).find_map(|m| self.load(&m.id)) else {
            return json!({ "run": null, "pairs": [] });
        };
        today_pairs_of(&f, (self.source)().as_ref(), &self.defaults())
    }
}

/// Today's names of `f`'s passing pairs (see [`EdgeLab::today_pairs`]).
pub fn today_pairs_of(f: &RunFile, src: &dyn DataSource, defaults: &RunConfig) -> Value {
    {
        let Some(mx) = f.result.as_ref().and_then(|r| r.matrix.as_ref()) else { return json!({ "run": null, "pairs": [] }) };
        let run = json!({ "id": f.meta.id, "finishedAt": f.meta.finished_at, "from": f.meta.from, "to": f.meta.to, "pairs": mx.pairs, "judged": mx.judged, "edges": mx.edges, "expectedFalse": mx.expected_false });
        let passed: Vec<&tradoor_edgelab::matrix::Cell> = mx.cells.iter().filter(|c| c.verdict.kind == "edge").collect();
        if passed.is_empty() {
            return json!({ "run": run, "pairs": [] });
        }
        let mut cfg = f.config.clone();
        cfg.settings = defaults.settings.clone();
        // A pruned row's screen: its strongest (or weakest) names are picked out again at the latest close.
        let mut screens: Vec<String> = passed.iter().filter_map(|c| mx.rows.get(c.row).map(|r| r.screen.clone().unwrap_or_else(|| r.id.clone()))).collect();
        screens.sort();
        screens.dedup();
        cfg.shortlist.screens = screens;
        let latest = tradoor_edgelab::shortlist::latest_lists(src, &cfg);
        let as_of = latest.as_ref().map(|l| day_str(l.0));
        let lists: HashMap<String, Vec<tradoor_edgelab::shortlist::ListName>> = latest.map(|l| l.1.into_iter().collect()).unwrap_or_default();
        let models: HashMap<String, tradoor_edgelab::config::Model> = cfg.shortlist.models.iter().flat_map(|m| m.columns().into_iter().map(|(id, _)| (id, m.model))).collect();
        let pairs: Vec<Value> = passed
            .iter()
            .map(|c| {
                let row = &mx.rows[c.row];
                let col = mx.cols.get(c.col).cloned().unwrap_or_default();
                let model = models.get(&col.id).copied();
                let names: Vec<Value> = lists
                    .get(&row.id)
                    .map(|l| {
                        l.iter()
                            .take(60)
                            .map(|(symbol, ticker, rank, facts)| {
                                // The dip trades only names pulled back at this close.
                                let signal = match (model, facts) {
                                    (Some(m @ tradoor_edgelab::config::Model::Dip { .. }), Some(fx)) => Some(tradoor_edgelab::swing::is_dip(&m, fx)),
                                    _ => None,
                                };
                                json!({ "symbol": symbol, "ticker": ticker, "rank": rank, "close": facts.map(|f| f.close), "signal": signal })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                json!({
                    "pair": c.pair, "screen": row.id, "screenName": row.name, "column": col.id, "label": col.label,
                    "intraday": model.is_some_and(|m| m.is_intraday()),
                    "trades": c.trades, "expectancyR": c.expectancy_r, "winRate": c.win_rate, "ci90": c.ci90, "ciAdj": c.ci_adj,
                    "oosTrades": c.oos_trades, "oosExpectancyR": c.oos_expectancy_r, "verdict": c.verdict, "names": names,
                })
            })
            .collect();
        json!({ "run": run, "asOf": as_of, "pairs": pairs })
    }
}

/// What data the server keeps for Edge Lab: by stock, their spans, by year.
pub fn coverage(src: &dyn DataSource, cfg: &RunConfig) -> Value {
    let stocks = src.stocks();
    let nifty = src.index_daily();
    let mut years: BTreeMap<i64, (u32, u32, u32)> = BTreeMap::new();
    let (mut daily_n, mut five_n, mut fin_n, mut liquid_n) = (0, 0, 0, 0);
    let (mut d_from, mut d_to, mut i_from, mut i_to, mut q_from, mut q_to): (Option<Day>, Option<Day>, Option<Day>, Option<Day>, Option<Day>, Option<Day>) = (None, None, None, None, None, None);
    let lo = |a: Option<Day>, b: Day| Some(a.map_or(b, |a| a.min(b)));
    let hi = |a: Option<Day>, b: Day| Some(a.map_or(b, |a| a.max(b)));
    let year = |d: Day| tradoor_core::time::civil_from_days(d).0;
    let mut rows = Vec::new();
    for st in &stocks {
        let bars = src.daily(&st.symbol);
        let span = bars.first().zip(bars.last()).map(|(a, b)| (a.day, b.day));
        let five = src.intraday_span(&st.symbol);
        let q = src.quarters(&st.symbol);
        let avg_value = if bars.len() >= 20 { bars[bars.len() - 20..].iter().map(|b| b.close * b.volume).sum::<f64>() / 20.0 } else { 0.0 };
        if let Some((a, b)) = span {
            daily_n += 1;
            d_from = lo(d_from, a);
            d_to = hi(d_to, b);
            for y in year(a)..=year(b) {
                years.entry(y).or_default().0 += 1;
            }
        }
        if let Some((a, b)) = five {
            five_n += 1;
            i_from = lo(i_from, a);
            i_to = hi(i_to, b);
            for y in year(a)..=year(b) {
                years.entry(y).or_default().1 += 1;
            }
        }
        let q_span = q.as_ref().and_then(|q| q.first().zip(q.last()).map(|(a, b)| (a.end, b.end)));
        if let Some((a, b)) = q_span {
            fin_n += 1;
            q_from = lo(q_from, a);
            q_to = hi(q_to, b);
            for y in year(a)..=year(b) {
                years.entry(y).or_default().2 += 1;
            }
        }
        let liquid = avg_value >= cfg.min_avg_value();
        liquid_n += liquid as usize;
        rows.push(json!({
            "symbol": st.symbol, "ticker": st.ticker, "sector": st.sector,
            "dailyFrom": span.map(|s| day_str(s.0)), "dailyTo": span.map(|s| day_str(s.1)),
            "intradayFrom": five.map(|s| day_str(s.0)), "intradayTo": five.map(|s| day_str(s.1)),
            "quarters": q.as_ref().map_or(0, Vec::len), "quartersTo": q_span.map(|s| day_str(s.1)),
            "avgValueCr": (avg_value / 1e7 * 10.0).round() / 10.0, "liquid": liquid,
        }));
    }
    let nifty5 = nifty.last().map(|b| !src.index_intraday(b.day.saturating_sub(10), b.day).is_empty()).unwrap_or(false);
    let ds = |d: Option<Day>| d.map(day_str);
    json!({
        "stocks": stocks.len(),
        "daily": { "stocks": daily_n, "from": ds(d_from), "to": ds(d_to) },
        "intraday": { "stocks": five_n, "from": ds(i_from), "to": ds(i_to) },
        "financials": { "stocks": fin_n, "from": ds(q_from), "to": ds(q_to) },
        "liquid": liquid_n,
        "nifty": { "from": nifty.first().map(|b| day_str(b.day)), "to": nifty.last().map(|b| day_str(b.day)), "intraday": nifty5 },
        "years": years.into_iter().map(|(y, (d, i, f))| json!({ "year": y, "daily": d, "intraday": i, "financials": f })).collect::<Vec<_>>(),
        "rows": rows,
        "notes": [
            "Delisted stocks are missing where the store never kept them: results lean optimistic (survivorship).",
            "Growth filters need quarterly results; screener.in's pages hold about 13 quarters.",
            "Entries need 5-min bars and an RVol baseline (10 of the 30 sessions before): runs start once those exist."
        ],
    })
}

// ------------------------------------------------------------------ the API

#[derive(Clone)]
pub struct EdgeLabApi {
    pub lab: Arc<EdgeLab>,
    pub auth: Auth,
}

pub fn router<S>(api: EdgeLabApi) -> Router<S> {
    Router::new()
        .route("/setups", get(setups))
        .route("/coverage", get(coverage_get))
        .route("/runs", get(runs).post(start))
        .route("/runs/{id}", get(run_get).delete(run_delete))
        .route("/runs/{id}/cancel", post(run_cancel))
        .route("/runs/{id}/pairs/{pair}", get(pair_get))
        .route("/today", get(today))
        .route("/today/pairs", get(today_pairs))
        .route("/tracks", get(tracks).post(track_start))
        .route("/tracks/{id}", get(track_get))
        .route("/tracks/{id}/end", post(track_end))
        .layer(axum::extract::DefaultBodyLimit::max(MAX_BODY))
        .with_state(api)
}

async fn owner(api: &EdgeLabApi, headers: HeaderMap) -> ApiResult<()> {
    let (caller, account) = (api.auth)(headers).await;
    owner_only(caller, account.as_deref(), "use Edge Lab").map(|_| ())
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> ApiResult<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

async fn setups(State(api): State<EdgeLabApi>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let mut v = tradoor_edgelab::setup::catalogue();
    v["defaults"] = serde_json::to_value(api.lab.defaults()).unwrap_or(Value::Null);
    Ok(Json(v))
}

async fn coverage_get(State(api): State<EdgeLabApi>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let lab = api.lab.clone();
    Ok(Json(blocking(move || lab.coverage()).await?))
}

async fn runs(State(api): State<EdgeLabApi>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let lab = api.lab.clone();
    Ok(Json(blocking(move || json!({ "runs": lab.list() })).await?))
}

/// The body: a run's config; anything left out is the defaults' (the Trade Plan's settings, the journal's charges).
async fn start(State(api): State<EdgeLabApi>, headers: HeaderMap, bytes: Bytes) -> ApiResult<(StatusCode, Json<Value>)> {
    owner(&api, headers).await?;
    let given: Value = if bytes.iter().all(u8::is_ascii_whitespace) { json!({}) } else { serde_json::from_slice(&bytes).map_err(|e| ApiError::bad_request(format!("the body is not JSON: {e}")))? };
    let Value::Object(given) = given else { return Err(ApiError::bad_request("the body must be a JSON object")) };
    let mut merged = serde_json::to_value(api.lab.defaults()).unwrap_or(Value::Null);
    for (k, v) in given {
        // Settings merge field by field, so a body may set only the risk.
        if k == "settings" && v.is_object() {
            for (sk, sv) in v.as_object().into_iter().flatten() {
                merged["settings"][sk] = sv.clone();
            }
        } else {
            merged[k] = v;
        }
    }
    let cfg: RunConfig = serde_json::from_value(merged).map_err(|e| ApiError::bad_request(format!("the config is not what was expected: {e}")))?;
    let id = api.lab.start(cfg)?;
    Ok((StatusCode::ACCEPTED, Json(json!({ "id": id }))))
}

async fn run_get(State(api): State<EdgeLabApi>, headers: HeaderMap, UrlPath(id): UrlPath<String>) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let lab = api.lab.clone();
    blocking(move || lab.get(&id)).await?.map(Json).ok_or_else(|| ApiError::not_found("no such run"))
}

async fn pair_get(State(api): State<EdgeLabApi>, headers: HeaderMap, UrlPath((id, pair)): UrlPath<(String, String)>) -> ApiResult<Json<VariantResult>> {
    owner(&api, headers).await?;
    let lab = api.lab.clone();
    blocking(move || lab.pair(&id, &pair)).await?.map(Json).ok_or_else(|| ApiError::not_found("no such pair"))
}

async fn today_pairs(State(api): State<EdgeLabApi>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let lab = api.lab.clone();
    Ok(Json(blocking(move || lab.today_pairs()).await?))
}

async fn run_cancel(State(api): State<EdgeLabApi>, headers: HeaderMap, UrlPath(id): UrlPath<String>) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    if api.lab.cancel(&id) { Ok(Json(json!({ "cancelling": id }))) } else { Err(ApiError(StatusCode::CONFLICT, "that run is not running".into())) }
}

async fn run_delete(State(api): State<EdgeLabApi>, headers: HeaderMap, UrlPath(id): UrlPath<String>) -> ApiResult<StatusCode> {
    owner(&api, headers).await?;
    if api.lab.delete(&id)? { Ok(StatusCode::NO_CONTENT) } else { Err(ApiError::not_found("no such run")) }
}

async fn tracks(State(api): State<EdgeLabApi>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let lab = api.lab.clone();
    Ok(Json(blocking(move || lab.tracks.list(now_ms(), lab.track_need())).await?))
}

#[derive(Default, Deserialize)]
struct TrackStart {
    /// End the one going on first.
    #[serde(default)]
    replace: bool,
}

async fn track_start(State(api): State<EdgeLabApi>, headers: HeaderMap, bytes: Bytes) -> ApiResult<(StatusCode, Json<Value>)> {
    owner(&api, headers).await?;
    let given: TrackStart = if bytes.iter().all(u8::is_ascii_whitespace) { TrackStart::default() } else { serde_json::from_slice(&bytes).map_err(|e| ApiError::bad_request(format!("the body is not what was expected: {e}")))? };
    let lab = api.lab.clone();
    let id = blocking(move || lab.tracks.start(now_ms(), given.replace, lab.track_need())).await??;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

async fn track_get(State(api): State<EdgeLabApi>, headers: HeaderMap, UrlPath(id): UrlPath<String>) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let lab = api.lab.clone();
    blocking(move || lab.tracks.view(&id)).await?.map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e))?.map(Json).ok_or_else(|| ApiError::not_found("no such track"))
}

async fn track_end(State(api): State<EdgeLabApi>, headers: HeaderMap, UrlPath(id): UrlPath<String>) -> ApiResult<StatusCode> {
    owner(&api, headers).await?;
    let lab = api.lab.clone();
    blocking(move || lab.tracks.end(&id, now_ms())).await??;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct TodayQuery {
    /// `a`, `b` or `c` (the growth presets).
    variant: Option<String>,
    /// Growth threshold, percent.
    growth: Option<f64>,
    /// Add the market regime filters.
    regime: Option<bool>,
    /// Add relative strength (sector leading).
    rs: Option<bool>,
}

async fn today(State(api): State<EdgeLabApi>, headers: HeaderMap, Query(q): Query<TodayQuery>) -> ApiResult<Json<Value>> {
    owner(&api, headers).await?;
    let min = q.growth.unwrap_or(25.0);
    if !(min.is_finite() && (0.0..=1000.0).contains(&min)) {
        return Err(ApiError::bad_request("growth must be 0 to 1000"));
    }
    let id = q.variant.unwrap_or_else(|| "c".into());
    let mut v = tradoor_edgelab::growth_variants(min).into_iter().find(|v| v.id == id).ok_or_else(|| ApiError::bad_request("variant must be a, b or c"))?;
    if q.regime == Some(true) {
        // As the page's regime toggle adds them (the intraday one passes every daily check).
        v.filters.push(Filter::NiftyAboveSma);
        v.filters.push(Filter::NiftyNotDown { max_drop_pct: 1.0 });
        v.id.push_str("-mkt");
    }
    if q.rs == Some(true) {
        v.filters.push(Filter::RelStrength { sector_leading: true });
        v.id.push_str("-rs");
    }
    let lab = api.lab.clone();
    Ok(Json(blocking(move || lab.today(&v)).await?))
}

#[cfg(test)]
mod tests;
