//! Indian stocks from NSE's Bhavcopy: the end-of-day file of every equity
//! traded on the National Stock Exchange, one file a trading day. Read only
//! when `TRADOOR_BHAVCOPY` names `nse`; off, nothing here runs.
//!
//! Each day's file is fetched once, after Mumbai's close, and kept as NSE
//! serves it under `{data}/bhavcopy/nse/{YYYY}/{YYYYMMDD}.zip`; a day NSE has
//! no file for (a holiday, a weekend) is listed in `missing.txt` once it is a
//! few days old, so it is not asked for again. Two layouts: the old
//! `cmDDMONYYYYbhav.csv` until July 2024 and the UDiFF one after; both are read
//! by their header names.
//!
//! From the kept days every stock's daily bars are built into the same
//! partition files as IHSG's (`{data}/series/index/{SYMBOL}_NS/1d/{YYYY}.tdc.gz`),
//! back-adjusted for splits, bonuses and rights: on such a day NSE's previous
//! close is the last close already adjusted, so the ratio of the two is the
//! factor every older bar is scaled by. A stock renamed keeps its history
//! (followed by ISIN), as does one whose ISIN changed with a split (followed
//! by symbol). The stocks traded lately are listed in `stocks.json`, which the
//! symbol search reads, so a restart needs no rebuild.
//!
//! A day may come first from the broker, provisionally (dhan_eod.rs): its
//! quotes after the close written as a day file of the same layout under
//! `provisional/{YYYYMMDD}.csv` (with `.json`, when and whence), read as the
//! day while NSE's own file is not kept. NSE's file, once fetched, replaces it
//! (the provisional one is deleted) and the stocks are built again; a
//! provisional day NSE never publishes a file for is kept, still marked so. The
//! screens, breadth, health and sectors say so (`provisional`).
//!
//! Shown as the server's own series (`index:RELIANCE_NS`, displayed
//! `RELIANCE.NS`): daily bars and longer, no stream. NSE's data is for personal
//! use; redistributing it may need NSE's licence.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use anyhow::{anyhow, bail, Context};
use serde::{Deserialize, Serialize};
use tradoor_codec::{Period, RawCandle, Tier, TickCandles};
use tradoor_core::time::{civil_from_days, days_from_civil, DAY, HOUR, MINUTE};
use tradoor_core::{Candle, Interval};
use tradoor_store::{now_ms, DataDir};
use tradoor_venues::{MarketRef, Product, Venue};

use crate::dns::Doh;
use crate::screens::{self, BreadthDay, Tracker};

mod live;
pub use live::LiveDay;

/// The exchange a Bhavcopy is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exch {
    Nse,
    /// BSE: its files read the same way, its stocks ending `_BO` (`RELIANCE_BO`,
    /// shown `RELIANCE.BO`). Before July 2024 its file has no ticker, only the
    /// scrip code and ISIN: a stock's later ticker names its whole history.
    Bse,
    /// NSE's indices, every one in a file a day (`ind_close_all`): NIFTY 50,
    /// the sectors and the rest, as `NIFTY_50_NSEI` (shown `NIFTY 50`). Read
    /// whenever NSE's stocks are.
    NseIndex,
}

impl Exch {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "nse" => Some(Self::Nse),
            "bse" => Some(Self::Bse),
            "nse-indices" => Some(Self::NseIndex),
            _ => None,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Nse => "nse",
            Self::Bse => "bse",
            Self::NseIndex => "nse-indices",
        }
    }

    /// What every symbol of the exchange's stocks ends in.
    pub fn suffix(self) -> &'static str {
        match self {
            Self::Nse => "_NS",
            Self::Bse => "_BO",
            Self::NseIndex => "_NSEI",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Nse => "NSE",
            Self::Bse => "BSE",
            Self::NseIndex => "NSE indices",
        }
    }

    /// Whether its stocks are screened and counted for breadth.
    fn has_screens(self) -> bool {
        self != Self::NseIndex
    }

    fn referer(self) -> &'static str {
        match self {
            Self::Nse | Self::NseIndex => "https://www.nseindia.com/",
            Self::Bse => "https://www.bseindia.com/",
        }
    }
}

/// The first day of the UDiFF layout; days before it are in the old one.
const UDIFF_FROM: (i64, u32, u32) = (2024, 7, 8);
const MONTHS: [&str; 12] = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];
/// The series kept: the main board's equities, normal (EQ) or trade-for-trade
/// (BE, BZ), and the SME board's (SM, ST).
const SERIES: [&str; 5] = ["EQ", "BE", "BZ", "SM", "ST"];

/// A day's file is looked for from 19:00 in Mumbai (UTC+5:30), when NSE has published it.
const PUBLISHED: i64 = 13 * HOUR + 30 * MINUTE;
/// A day with no file this old is taken as one NSE did not trade.
const MISSING_AFTER: i64 = 4 * DAY;
/// Between two requests to NSE.
const PAUSE: Duration = Duration::from_millis(700);
/// Between BSE's days.
const BSE_PAUSE: Duration = Duration::from_secs(2);
/// After a pass that failed.
const RETRY: Duration = Duration::from_secs(15 * 60);
/// Between passes otherwise.
const PASS_EVERY: Duration = Duration::from_secs(10 * 60);
/// New days fetched before the stocks are rebuilt mid-pass, so a long first backfill shows as it goes.
const REBUILD_EVERY: usize = 250;
/// NSE's delivery files kept: the last year of trading days.
const DELIVERY_DAYS: usize = 260;
/// Days of delivery the screens read.
const DELIVERY_SCREENED: usize = 40;
/// NSE's PR zips read in one pass: the years since 2018 come over some hours, gently.
const PR_PER_PASS: usize = 150;
/// NSE's board meetings files (`bm` of each PR zip) kept this far back: the results
/// days of about five years come from them (results_days.rs). Older days' zips are read
/// again for their `bm` alone, `PR_PER_PASS` a pass, newest first.
const BM_KEPT_DAYS: i64 = 5 * 366;
/// A stock not traded in this many days of the newest file is left out of the search.
const LISTED_WITHIN: i64 = 14;
/// A symbol seen again within this many days with a new ISIN is the same stock (a split).
const SAME_STOCK_WITHIN: i64 = 45;
/// Stocks' bars held in memory at most.
const CACHED: usize = 256;
/// NSE's price band lists kept: only the newest is read.
const BANDS_KEPT: usize = 10;
/// Days of NSE's side files (delivery, PR zips) in one pass that may answer oddly before the pass stops.
const UNREAD_AT_MOST: usize = 3;
/// A file unpacked from an exchange's zip, at most: a day's bhavcopy is a few MB.
const UNZIPPED_MOST: u64 = 64 << 20;
/// A day's move past this (down to 0.6 or up to 1.4 times the last close) with no
/// corporate action known to explain it is reported (`adjustments.json`): a missing action shows.
const UNEXPLAINED_MOVE: f64 = 0.4;
/// Traded value (paise) a stock had on the day or the one before for its unexplained moves to be
/// reported: ₹5 Cr. A thin stock's jumps are its own.
const LIQUID_PAISE: f64 = 5e9;

/// One stock's day as the file has it, prices in paise.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    symbol: String,
    isin: String,
    name: Option<String>,
    series: String,
    open: i64,
    high: i64,
    low: i64,
    close: i64,
    prev: i64,
    volume: u64,
    /// BSE's scrip code (`500325`), where the file gives one.
    code: Option<String>,
}

/// A stock as the search lists it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct Stock {
    /// `M_M_NS`.
    symbol: String,
    /// NSE's own: `M&M`.
    ticker: String,
    name: Option<String>,
    isin: String,
    last: f64,
    prev: Option<f64>,
    /// BSE's scrip code, for its announcements.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    code: Option<String>,
    /// Splits, bonuses and rights read from the previous closes: the day each
    /// took effect and the factor older prices were scaled by.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    actions: Vec<(i64, f64)>,
}

#[derive(Default, Serialize, Deserialize)]
struct Listing {
    /// The newest day built from, as days since the epoch.
    newest: i64,
    /// How many day files it was built from.
    days: usize,
    stocks: Vec<Stock>,
    /// What built it (`BUILT_WITH`): an older build is done again, so what a
    /// new server works out (the screens, the breadth) is there without
    /// waiting for the next day's file.
    #[serde(default)]
    built_with: u32,
    /// Each sector's and theme's index, built with NSE's stocks.
    #[serde(default)]
    groups: Vec<GroupRef>,
    /// The corporate actions known when it was built (`known_signature`): new ones known build it again.
    #[serde(default)]
    actions_seen: u64,
    /// The provisional days it was built with (the broker's, NSE's file not kept yet): day and when taken.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    provisional: Vec<(i64, i64)>,
}

/// A provisional day's note (`provisional/{YYYYMMDD}.json`).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ProvisionalNote {
    /// `dhan`.
    pub source: String,
    /// When the quotes were taken, epoch ms.
    pub at: i64,
    /// Rows written.
    pub rows: usize,
}

/// A stock's (or index's) day as the broker quoted it after the close, rupees.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EodQuote {
    pub open: f64,
    pub high: f64,
    pub low: f64,
    /// The quote's `close`: today's close once the broker rolled it over, else the previous close.
    pub close: f64,
    /// The last traded price.
    pub ltp: f64,
    pub volume: f64,
}

/// A sector's or theme's index as the search lists it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct GroupRef {
    /// `SEC_CAPITAL_GOODS_SX`, `TH_DEFENCE_SX`.
    symbol: String,
    name: String,
    /// `sector` or `theme`.
    kind: String,
}

/// A sector's or theme's index symbol: `SEC_CAPITAL_GOODS_SX`, `TH_SHIPBUILDING_MARITIME_SX`.
pub fn group_symbol(kind: &str, name: &str) -> String {
    let mut s = String::new();
    for c in name.to_ascii_uppercase().chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if !s.ends_with('_') {
            s.push('_');
        }
    }
    let prefix = match kind {
        "sector" => "SEC",
        "industry" => "IND",
        _ => "TH",
    };
    format!("{prefix}_{}_SX", s.trim_matches('_'))
}

/// A group index's level before its first day, a stock's move taken at most, and the fewest stocks a day moves it.
pub const GROUP_BASE: f64 = 1000.0;
pub const GROUP_MOVE_CAP: f64 = 0.25;
pub const GROUP_MIN_MEMBERS: u32 = 3;

/// Each sector's and theme's equal-weight index, a day at a time: each stock's
/// move from its last close at the open, high, low and close, averaged over the
/// group's stocks that traded (a move past 25% is taken as 25%, a bad print not
/// to swing it), compounded from 1,000. A group of fewer than three stocks that day keeps its level.
/// sector_season.rs extends these back past the bhavcopy's first day the same way (`GROUP_*`).
#[derive(Default)]
pub(crate) struct GroupIndices {
    member: HashMap<usize, Vec<String>>,
    names: HashMap<String, (String, &'static str)>,
    last: HashMap<usize, f64>,
    level: HashMap<String, f64>,
    year: HashMap<String, Vec<(i64, [f64; 4], f64)>>,
}

impl GroupIndices {
    fn add_day(&mut self, day: i64, bars: &[(usize, screens::Bar)]) {
        if self.member.is_empty() {
            return;
        }
        let mut sums: HashMap<&str, ([f64; 4], u32)> = HashMap::new();
        for (key, bar) in bars {
            let Some(groups) = self.member.get(key) else { continue };
            if let Some(&prev) = self.last.get(key).filter(|p| **p > 0.0) {
                let mv = |v: f64| (v / prev - 1.0).clamp(-GROUP_MOVE_CAP, GROUP_MOVE_CAP);
                let moves = [mv(bar.open), mv(bar.high), mv(bar.low), mv(bar.close)];
                for g in groups {
                    let e = sums.entry(g.as_str()).or_insert(([0.0; 4], 0));
                    for i in 0..4 {
                        e.0[i] += moves[i];
                    }
                    e.1 += 1;
                }
            }
            self.last.insert(*key, bar.close);
        }
        for (g, (sum, n)) in sums {
            if n < GROUP_MIN_MEMBERS {
                continue;
            }
            let level = *self.level.get(g).unwrap_or(&GROUP_BASE);
            let [o, h, l, c] = sum.map(|v| level * (1.0 + v / f64::from(n)));
            self.level.insert(g.to_string(), c);
            self.year.entry(g.to_string()).or_default().push((day * DAY, [o, h.max(o).max(c), l.min(o).min(c), c], f64::from(n)));
        }
    }

    /// For tests elsewhere (sector_season.rs): the closes of each group's index over
    /// `days` (each day's stocks and closes), its members `member` (a stock's key and groups).
    #[cfg(test)]
    pub(crate) fn closes_for_test(member: &[(usize, Vec<String>)], days: &[(i64, Vec<(usize, f64)>)]) -> HashMap<String, Vec<(i64, f64)>> {
        let mut g = GroupIndices { member: member.iter().cloned().collect(), ..Default::default() };
        for (day, closes) in days {
            let bars: Vec<(usize, screens::Bar)> = closes.iter().map(|&(k, c)| (k, screens::Bar { day: *day, open: c, high: c, low: c, close: c, volume: 1.0 })).collect();
            g.add_day(*day, &bars);
        }
        g.take_year().into_iter().map(|(s, rows)| (s, rows.into_iter().map(|(t, b, _)| (t.div_euclid(DAY), b[3])).collect())).collect()
    }

    /// The year's bars of each index, taken.
    fn take_year(&mut self) -> HashMap<String, Vec<(i64, [f64; 4], f64)>> {
        std::mem::take(&mut self.year)
    }
}

/// Raised whenever a rebuild would work out something new; a screen added or
/// reworded needs no raise (`built_with`).
const BUILT_WITH: u32 = 17;

/// `BUILT_WITH` and the screens' ids, names and rules as one number (FNV-1a, the
/// same in every build): a new screen has the stocks built again when the server
/// starts, not at the next day's file.
fn built_with() -> u32 {
    let words = tradoor_screens::RULES.iter().flat_map(|r| [r.0, r.1, r.2, r.3]);
    words.flat_map(|w| w.bytes().chain([0])).chain(BUILT_WITH.to_le_bytes()).fold(0x811c_9dc5, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193))
}

/// A stock's joined days and the generations they were built on (`Bhavcopy::bars_joined`).
type Joined = (u64, u64, Arc<TickCandles>);

/// What other parts of the server read of a listed stock.
pub struct StockRef {
    pub ticker: String,
    pub name: Option<String>,
    pub isin: String,
    pub code: Option<String>,
    /// Days since the epoch and the factor older prices were scaled by.
    pub actions: Vec<(i64, f64)>,
}

/// The screens and breadth as served, JSON already.
#[derive(Default)]
struct Analysis {
    screens: Option<axum::body::Bytes>,
    breadth: Option<axum::body::Bytes>,
    health: Option<axum::body::Bytes>,
    sectors: Option<axum::body::Bytes>,
    /// Each NSE ticker's delivered share of its volume and the shares by day, oldest first: a chart's `delivery`.
    delivery: Arc<HashMap<String, Vec<(i64, f64, f64)>>>,
    /// Each NSE ticker's corporate actions from NSE's daily PR files: ex-date and purpose, oldest first.
    actions: Arc<HashMap<String, Vec<(i64, String)>>>,
}

pub struct Bhavcopy {
    exch: Exch,
    raw: PathBuf,
    dir: DataDir,
    first: i64,
    listing: RwLock<Listing>,
    bars: Mutex<HashMap<String, Arc<TickCandles>>>,
    /// A stock's days with the broker's older ones joined before them
    /// (dhan_daily.rs), and the generations (this one's, the broker store's) they were built on.
    joined: Mutex<HashMap<String, Joined>>,
    analysis: RwLock<Analysis>,
    /// Moves with every rebuild.
    pub generation: AtomicU64,
    /// NSE's: BSE's stocks, where a company traded before it listed on NSE (`analyse`).
    older: RwLock<Option<Arc<Bhavcopy>>>,
    /// BSE's: NSE's stocks, whose splits and bonuses (by ISIN) BSE's prices are adjusted by too.
    newer: RwLock<Option<std::sync::Weak<Bhavcopy>>>,
    /// Held while the stocks are built: the pass's builds and dhan_eod.rs's take turns.
    building: tokio::sync::Mutex<()>,
    /// NSE's: the market regime as served (regime.rs), rebuilt after each build.
    regime: RwLock<Option<axum::body::Bytes>>,
    /// NSE's: the results board meetings of every kept `bm` file, by ticker, and how many
    /// files they were read from (read again once that changes). See `results_meetings_of`.
    results_bm: Mutex<(usize, Arc<HashMap<String, Vec<ResultsMeeting>>>)>,
    /// What a live reading of a day being traded starts from (bhavcopy/live.rs): in memory
    /// only, replaced or dropped by every rebuild.
    live_base: RwLock<Option<Arc<live::Base>>>,
    /// Whether a rebuild keeps it, ready for the next session.
    keep_live_base: AtomicBool,
}

/// A board meeting NSE listed to consider a company's financial results.
#[derive(Clone, Debug, PartialEq)]
pub struct ResultsMeeting {
    /// The day NSE listed it (its PR zip's day), days since the epoch.
    pub listed: i64,
    /// The meeting's day.
    pub day: i64,
    /// As NSE gave it: "Financial Results To consider and approve the financial results for the period ended…".
    pub purpose: String,
}

impl Bhavcopy {
    /// From the kept files; `first` the first day to fetch, `YYYY-MM-DD`.
    pub fn open(data_dir: &Path, exch: Exch, first: &str) -> anyhow::Result<Self> {
        let first = parse_day(first).ok_or_else(|| anyhow!("TRADOOR_BHAVCOPY_FROM is no date: {first}"))?;
        let raw = data_dir.join("bhavcopy").join(exch.id());
        std::fs::create_dir_all(&raw)?;
        let listing = std::fs::read(raw.join("stocks.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let read = |name: &str| std::fs::read(raw.join(name)).ok().map(axum::body::Bytes::from);
        let analysis = RwLock::new(Analysis { screens: read("screens.json"), breadth: read("breadth.json"), health: read("health.json"), sectors: read("sectors.json"), delivery: Arc::default(), actions: Arc::default() });
        let regime = RwLock::new(read(crate::regime::REPORT));
        let me = Self { exch, analysis, raw, dir: DataDir::new(data_dir.join("series")), first, listing: RwLock::new(listing), bars: Mutex::new(HashMap::new()), joined: Mutex::new(HashMap::new()), generation: AtomicU64::new(0), older: RwLock::new(None), newer: RwLock::new(None), building: tokio::sync::Mutex::new(()), regime, results_bm: Mutex::new((usize::MAX, Arc::default())), live_base: RwLock::new(None), keep_live_base: AtomicBool::new(false) };
        // The delivery kept, for the charts, before the first rebuild.
        let year = me.delivery_by_ticker(DELIVERY_DAYS);
        me.analysis.write().unwrap_or_else(|e| e.into_inner()).delivery = Arc::new(year);
        me.load_actions();
        Ok(me)
    }

    /// NSE's stocks given BSE's: a company's BSE days before its first on NSE count in the screens and RS.
    pub fn set_older(&self, bse: Arc<Bhavcopy>) {
        *self.older.write().unwrap_or_else(|e| e.into_inner()) = Some(bse);
    }

    /// BSE's stocks given NSE's: NSE's splits and bonuses, known from its PR files, adjust BSE's prices too.
    pub fn set_newer(&self, nse: &Arc<Bhavcopy>) {
        *self.newer.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::downgrade(nse));
    }

    /// The splits, bonuses and consolidations known, each with its ex-date and the factor older
    /// prices are scaled by: NSE's from its PR files by ticker; BSE's from NSE's stocks by ISIN.
    /// The exchanges' previous close is not adjusted on an ex-date (in either layout), so these
    /// are what adjust the history.
    fn known_actions(&self) -> HashMap<String, Vec<(i64, f64)>> {
        let mut out: HashMap<String, Vec<(i64, f64)>> = HashMap::new();
        match self.exch {
            Exch::Nse => {
                let actions = self.analysis.read().unwrap_or_else(|e| e.into_inner()).actions.clone();
                for (ticker, list) in actions.iter() {
                    let mut known: Vec<(i64, f64)> = Vec::new();
                    for (day, purpose) in list {
                        for f in action_factors(purpose) {
                            // One action written two ways over the days (`FV SPLT`, `FVSPLT`) is one.
                            if !known.iter().any(|&(d, g)| d == *day && (g - f).abs() < 1e-9) {
                                known.push((*day, f));
                            }
                        }
                    }
                    if !known.is_empty() {
                        out.insert(ticker.clone(), known);
                    }
                }
            }
            Exch::Bse => {
                let nse = self.newer.read().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(std::sync::Weak::upgrade);
                if let Some(nse) = nse {
                    let listing = nse.listing.read().unwrap_or_else(|e| e.into_inner());
                    for s in listing.stocks.iter().filter(|s| !s.actions.is_empty()) {
                        out.insert(s.isin.clone(), s.actions.clone());
                    }
                }
            }
            Exch::NseIndex => {}
        }
        for list in out.values_mut() {
            list.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        }
        out
    }

    pub fn start(self: &Arc<Self>, doh: &Arc<Doh>) -> anyhow::Result<()> {
        let http = reqwest::Client::builder()
            .dns_resolver(doh.resolver())
            // NSE turns away clients that do not look like a browser.
            .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36")
            .default_headers({
                let mut h = reqwest::header::HeaderMap::new();
                h.insert(reqwest::header::ACCEPT, "*/*".parse()?);
                h.insert(reqwest::header::REFERER, self.exch.referer().parse()?);
                h
            })
            .timeout(Duration::from_secs(60))
            .build()?;
        tokio::spawn(self.clone().run(http));
        Ok(())
    }

    async fn run(self: Arc<Self>, http: reqwest::Client) {
        loop {
            let wait = match self.pass(&http).await {
                Ok(()) => PASS_EVERY,
                Err(e) => {
                    tracing::warn!(error = format!("{e:#}"), exchange = self.exch.label(), "reading the bhavcopy");
                    RETRY
                }
            };
            tokio::time::sleep(wait).await;
        }
    }

    /// Fetch every day due and not kept, rebuilding the stocks as they come
    /// and at the end; and rebuild once if the files are newer than the listing.
    async fn pass(self: &Arc<Self>, http: &reqwest::Client) -> anyhow::Result<()> {
        let now = now_ms();
        let missing = self.missing();
        // Newest first: the days that matter most arrive first, the history fills in behind them.
        let due: Vec<i64> = due_days(self.first, now).into_iter().rev().filter(|&d| !missing.contains(&d) && self.day_file(d).is_none()).collect();
        if !due.is_empty() {
            tracing::info!(days = due.len(), exchange = self.exch.label(), "fetching the bhavcopy");
        }
        let mut fresh = 0;
        let mut result = Ok(());
        // While the years of PR files come in, a pass at a time, the actions they bring wait for the
        // last of them: the stocks are not built again every pass for them.
        let mut pr_backfilling = false;
        for day in due {
            match self.fetch(http, day, now).await {
                Ok(true) => fresh += 1,
                Ok(false) => {}
                Err(e) => {
                    // Said now, so a rebuild's own trouble below cannot hide it.
                    tracing::warn!(error = format!("{e:#}"), day = compact(day), exchange = self.exch.label(), "fetching a bhavcopy day");
                    result = Err(e);
                    break;
                }
            }
            if fresh >= REBUILD_EVERY {
                self.rebuild_now().await?;
                fresh = 0;
            }
            // BSE's site is gentler with a slower pace.
            tokio::time::sleep(if self.exch == Exch::Bse { BSE_PAUSE } else { PAUSE }).await;
        }
        // NSE's delivery files, the last year of the days kept: a new one rebuilds the screens.
        if self.exch == Exch::Nse && result.is_ok() {
            match self.fetch_delivery(http, now).await {
                Ok(n) => fresh += n,
                Err(e) => tracing::warn!(error = format!("{e:#}"), "reading NSE's delivery files"),
            }
            match self.fetch_bands(http).await {
                Ok(n) => fresh += n,
                Err(e) => tracing::warn!(error = format!("{e:#}"), "reading NSE's price bands"),
            }
            match self.fetch_deals(http).await {
                Ok(_) => {}
                Err(e) => tracing::warn!(error = format!("{e:#}"), "reading NSE's bulk and block deals"),
            }
            match self.fetch_pr(http, now).await {
                Ok(n) => {
                    if n > 0 {
                        self.load_actions();
                    }
                    pr_backfilling = n >= PR_PER_PASS;
                }
                Err(e) => tracing::warn!(error = format!("{e:#}"), "reading NSE's PR files (corporate actions, market cap)"),
            }
        }
        let stale = {
            let listing = self.listing.read().unwrap_or_else(|e| e.into_inner());
            let analysed = !self.exch.has_screens() || {
                let a = self.analysis.read().unwrap_or_else(|e| e.into_inner());
                a.screens.is_some() && a.health.is_some() && a.sectors.is_some()
            };
            // A split or bonus newly known (a PR file read, or NSE's stocks built anew for BSE's).
            let actions_new = !pr_backfilling && listing.actions_seen != known_signature(&self.known_actions());
            self.kept_days().len() != listing.days || listing.built_with != built_with() || !analysed || actions_new
        };
        if fresh > 0 || stale {
            self.rebuild_now().await?;
        }
        result
    }

    pub(crate) async fn rebuild_now(self: &Arc<Self>) -> anyhow::Result<()> {
        let _turn = self.building.lock().await;
        let me = self.clone();
        let listing = tokio::task::spawn_blocking(move || me.rebuild()).await??;
        tracing::info!(stocks = listing.stocks.len(), days = listing.days, exchange = self.exch.label(), "stocks built");
        *self.listing.write().unwrap_or_else(|e| e.into_inner()) = listing;
        self.bars.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.generation.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    /// One day: kept and true when NSE has it; false when it has none.
    async fn fetch(&self, http: &reqwest::Client, day: i64, now: i64) -> anyhow::Result<bool> {
        // A file that came but did not read (a zip cut short, a layout this server does not
        // know yet) is no proof the day had none: it is asked for again, not listed missing.
        let mut unread = false;
        for url in urls(self.exch, day) {
            let resp = http.get(&url).send().await.with_context(|| format!("asking {url}"))?;
            let status = resp.status();
            if status == reqwest::StatusCode::NOT_FOUND {
                continue;
            }
            if !status.is_success() {
                bail!("{status} from {url}");
            }
            let bytes = resp.bytes().await?;
            // Read before it is kept: a page of the exchange's in place of the file, or a file
            // with no equities, is no day at this address. Tried at the next, then the day is
            // counted missing (below): an error here would stop every pass at this day for good.
            match answer_of(&bytes, self.exch) {
                Answer::Day => {}
                Answer::NoDay(why) => {
                    tracing::info!(url, why, "taken as no day here");
                    continue;
                }
                Answer::Unread(why) => {
                    tracing::warn!(url, why, "a file came for the day but did not read: asked for again next pass");
                    unread = true;
                    continue;
                }
            }
            let path = self.day_path(day, if bytes.starts_with(b"PK") { "zip" } else { "csv" });
            std::fs::create_dir_all(path.parent().expect("a day's file has a folder"))?;
            let tmp = path.with_extension("tmp");
            std::fs::write(&tmp, &bytes)?;
            std::fs::rename(&tmp, &path)?;
            if self.drop_provisional(day) {
                tracing::info!(day = compact(day), exchange = self.exch.label(), "NSE's file replaces the broker's provisional day");
            }
            return Ok(true);
        }
        if now - day * DAY > MISSING_AFTER && !unread {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(self.raw.join("missing.txt"))?;
            writeln!(f, "{}", compact(day))?;
        }
        Ok(false)
    }

    fn delivery_path(&self, day: i64) -> PathBuf {
        let (y, _, _) = civil_from_days(day);
        self.raw.with_file_name("nse-delivery").join(y.to_string()).join(format!("{}.csv", compact(day)))
    }

    /// The delivery files of the last `DELIVERY_DAYS` days kept that are not yet: how many came.
    async fn fetch_delivery(&self, http: &reqwest::Client, now: i64) -> anyhow::Result<usize> {
        let missing_list = self.raw.with_file_name("nse-delivery").join("missing.txt");
        let missing: HashSet<i64> = std::fs::read_to_string(&missing_list).unwrap_or_default().lines().filter_map(|l| parse_compact(l.trim())).collect();
        let days = self.kept_days();
        // A day the broker's provisional one: NSE's files of it, delivery with them, are not out yet.
        let provisional: HashSet<i64> = self.provisional_days().into_iter().collect();
        let (mut fresh, mut unread) = (0, 0);
        for &day in days.iter().rev().take(DELIVERY_DAYS) {
            if provisional.contains(&day) || missing.contains(&day) || self.delivery_path(day).is_file() {
                continue;
            }
            let (y, m, d) = civil_from_days(day);
            let url = format!("https://nsearchives.nseindia.com/products/content/sec_bhavdata_full_{d:02}{m:02}{y:04}.csv");
            let resp = http.get(&url).send().await.with_context(|| format!("asking {url}"))?;
            if resp.status() == reqwest::StatusCode::NOT_FOUND {
                if now - day * DAY > MISSING_AFTER {
                    use std::io::Write;
                    std::fs::create_dir_all(missing_list.parent().expect("a folder"))?;
                    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&missing_list)?;
                    writeln!(f, "{}", compact(day))?;
                }
                continue;
            }
            if !resp.status().is_success() {
                bail!("{} from {url}", resp.status());
            }
            let text = resp.text().await?;
            if parse_delivery(&text).is_empty() {
                // One day's odd answer leaves the older days to come; a run of them is NSE turning the server away.
                unread += 1;
                if unread >= UNREAD_AT_MOST {
                    bail!("no delivery rows in {url}");
                }
                tracing::info!(url, "no delivery rows: the day is asked for again next pass");
                continue;
            }
            let path = self.delivery_path(day);
            std::fs::create_dir_all(path.parent().expect("a day's file has a folder"))?;
            let tmp = path.with_extension("tmp");
            std::fs::write(&tmp, text)?;
            std::fs::rename(&tmp, &path)?;
            fresh += 1;
            tokio::time::sleep(PAUSE).await;
        }
        Ok(fresh)
    }

    /// Where NSE's price bands (circuit limits) are kept, a file per day they were read.
    fn bands_dir(&self) -> PathBuf {
        self.raw.with_file_name("nse-bands")
    }

    /// NSE's price bands, once for the newest day kept: 1 when they came.
    async fn fetch_bands(&self, http: &reqwest::Client) -> anyhow::Result<usize> {
        let Some(&newest) = self.kept_days().last() else { return Ok(0) };
        let path = self.bands_dir().join(format!("{}.csv", compact(newest)));
        if path.is_file() {
            return Ok(0);
        }
        let url = "https://nsearchives.nseindia.com/content/equities/sec_list.csv";
        let resp = http.get(url).send().await.with_context(|| format!("asking {url}"))?;
        if !resp.status().is_success() {
            bail!("{} from {url}", resp.status());
        }
        let text = resp.text().await?;
        if parse_bands(&text).is_empty() {
            bail!("no price bands in {url}");
        }
        std::fs::create_dir_all(self.bands_dir())?;
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &path)?;
        // Only the newest is read: a few kept, not a file every day for good.
        prune_oldest(&self.bands_dir(), "csv", BANDS_KEPT);
        Ok(1)
    }

    /// One NSE ticker's newest price band (see `bands`).
    pub fn band_of(&self, ticker: &str) -> Option<String> {
        self.bands().remove(ticker)
    }

    /// The newest price bands kept, by NSE ticker: "2", "5", "10", "20" (percent) or "No Band".
    fn bands(&self) -> HashMap<String, String> {
        let mut files: Vec<PathBuf> = std::fs::read_dir(self.bands_dir()).into_iter().flatten().filter_map(Result::ok).map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "csv")).collect();
        files.sort();
        files.last().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| parse_bands(&t)).unwrap_or_default()
    }

    /// NSE's corporate actions, a CSV per day read (`bc` of the day's PR zip), kept for good.
    fn pr_dir(&self) -> PathBuf {
        self.raw.with_file_name("nse-actions")
    }

    /// The days' PR zips not yet read, newest first, `PR_PER_PASS` a pass: each
    /// day's corporate actions kept, and the newest day's shares (`mcap`) too.
    async fn fetch_pr(&self, http: &reqwest::Client, now: i64) -> anyhow::Result<usize> {
        let dir = self.pr_dir();
        let missing_list = dir.join("missing.txt");
        let missing: HashSet<i64> = std::fs::read_to_string(&missing_list).unwrap_or_default().lines().filter_map(|l| parse_compact(l.trim())).collect();
        let days = self.kept_days();
        let newest = days.last().copied();
        let (mut fresh, mut unread) = (0, 0);
        for &day in days.iter().rev() {
            let (y, m, d) = civil_from_days(day);
            let path = dir.join(y.to_string()).join(format!("{}.csv", compact(day)));
            let want_mcap = Some(day) == newest && !dir.join(format!("mcap-{}.csv", compact(day))).is_file();
            let an_path = self.an_dir().join(y.to_string()).join(format!("{}.txt", compact(day)));
            // The board meetings NSE lists each day, kept for about five years: what is coming,
            // and the results days gone by (results_days.rs). A zip read before they were kept is read again for them.
            let bm_path = self.bm_dir().join(format!("{}.txt", compact(day)));
            let want_bm = newest.is_some_and(|n| day > n - BM_KEPT_DAYS) && !bm_path.is_file();
            if missing.contains(&day) || (path.is_file() && an_path.is_file() && !want_mcap && !want_bm) {
                continue;
            }
            if fresh >= PR_PER_PASS {
                break;
            }
            let url = format!("https://nsearchives.nseindia.com/archives/equities/bhavcopy/pr/PR{d:02}{m:02}{:02}.zip", y % 100);
            let resp = http.get(&url).send().await.with_context(|| format!("asking {url}"))?;
            if resp.status() == reqwest::StatusCode::NOT_FOUND {
                if now - day * DAY > MISSING_AFTER {
                    use std::io::Write;
                    std::fs::create_dir_all(&dir)?;
                    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&missing_list)?;
                    writeln!(f, "{}", compact(day))?;
                }
                continue;
            }
            if !resp.status().is_success() {
                bail!("{} from {url}", resp.status());
            }
            let bytes = resp.bytes().await?;
            let members = match unzip_members(&bytes, &["bc", "mcap", "an", "bm"]) {
                Ok(m) => m,
                // A page or a zip cut short: this day is asked for again next pass, the older ones go on.
                Err(e) => {
                    unread += 1;
                    if unread >= UNREAD_AT_MOST {
                        return Err(e.context(format!("reading {url}")));
                    }
                    tracing::info!(url, error = format!("{e:#}"), "a PR zip that did not read: asked for again next pass");
                    continue;
                }
            };
            // NSE's archive has served another year's zip for a day: its files name their own day.
            let (short, long) = (format!("{d:02}{m:02}{:02}", y % 100), format!("{d:02}{m:02}{y:04}"));
            if !members.iter().any(|(n, _)| n.contains(&short) || n.contains(&long)) {
                tracing::info!(day = compact(day), "NSE's PR zip for the day holds another day's files: left out");
                std::fs::create_dir_all(&dir)?;
                use std::io::Write;
                let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&missing_list)?;
                writeln!(f, "{}", compact(day))?;
                continue;
            }
            // A day with no actions is kept too, empty: it is not asked for again.
            let bc = members.iter().find(|(n, _)| n.starts_with("bc")).map(|(_, t)| t.as_str()).unwrap_or("");
            // Each written whole or not at all: a file kept is never asked for again, so one cut short
            // by a stop would lose its corporate actions (and their adjustments) for good.
            write_whole(&path, bc)?;
            if want_bm {
                // A day without the file is kept empty: it is not asked for again.
                let bm = members.iter().find(|(n, _)| n.starts_with("bm")).map(|(_, t)| t.as_str()).unwrap_or("");
                write_whole(&bm_path, bm)?;
            }
            // The day's announcements, kept as NSE wrote them and filed by company.
            if !an_path.is_file() {
                let an = members.iter().find(|(n, _)| n.starts_with("an")).map(|(_, t)| t.as_str()).unwrap_or("");
                self.file_announcements(day, an)?;
                write_whole(&an_path, an)?;
            }
            if Some(day) == newest {
                if let Some((_, t)) = members.iter().find(|(n, _)| n.starts_with("mcap")) {
                    // Only the newest is read: the older ones go.
                    for old in std::fs::read_dir(&dir).into_iter().flatten().filter_map(Result::ok) {
                        if old.file_name().to_string_lossy().starts_with("mcap-") {
                            let _ = std::fs::remove_file(old.path());
                        }
                    }
                    write_whole(&dir.join(format!("mcap-{}.csv", compact(day))), t)?;
                }
            }
            fresh += 1;
            tokio::time::sleep(PAUSE).await;
        }
        Ok(fresh)
    }

    /// NSE's bulk and block deals, a file a day and kind, kept for good: NSE serves the latest day's only.
    fn deals_dir(&self) -> PathBuf {
        self.raw.with_file_name("nse-deals")
    }

    /// The latest day's bulk and block deals, kept under the day they are of: how many files came.
    async fn fetch_deals(&self, http: &reqwest::Client) -> anyhow::Result<usize> {
        let mut fresh = 0;
        for kind in ["bulk", "block"] {
            let url = format!("https://nsearchives.nseindia.com/content/equities/{kind}.csv");
            let resp = http.get(&url).send().await.with_context(|| format!("asking {url}"))?;
            if !resp.status().is_success() {
                bail!("{} from {url}", resp.status());
            }
            let text = resp.text().await?;
            let deals = parse_deals(&text, kind);
            // A day without deals says so in a line; nothing to keep.
            let Some(day) = deals.first().map(|d| d.day) else { continue };
            let path = self.deals_dir().join(format!("{}-{kind}.csv", compact(day)));
            if path.is_file() {
                continue;
            }
            std::fs::create_dir_all(self.deals_dir())?;
            let tmp = path.with_extension("tmp");
            std::fs::write(&tmp, text)?;
            std::fs::rename(&tmp, &path)?;
            fresh += 1;
        }
        Ok(fresh)
    }

    /// Every kept deal from `from` (days since the epoch) on, newest first; of one ticker, or all.
    pub fn deals(&self, ticker: Option<&str>, from: i64) -> Vec<Deal> {
        let mut out = Vec::new();
        for f in std::fs::read_dir(self.deals_dir()).into_iter().flatten().filter_map(Result::ok) {
            let name = f.file_name().to_string_lossy().to_string();
            let Some((day, kind)) = name.strip_suffix(".csv").and_then(|n| n.split_once('-')) else { continue };
            if parse_compact(day).is_none_or(|d| d < from) {
                continue;
            }
            let kind = if kind == "block" { "block" } else { "bulk" };
            out.extend(parse_deals(&std::fs::read_to_string(f.path()).unwrap_or_default(), kind).into_iter().filter(|d| ticker.is_none_or(|t| d.symbol == t)));
        }
        out.sort_by(|a, b| b.day.cmp(&a.day).then_with(|| (b.qty * b.price).total_cmp(&(a.qty * a.price))));
        out
    }

    /// NSE's board meetings files (`bm` of each day's PR zip), the last month's.
    fn bm_dir(&self) -> PathBuf {
        self.raw.with_file_name("nse-meetings")
    }

    /// Board meetings from today (days since the epoch) on, by every listed company,
    /// as the last month's files list them: ticker, day, purpose; soonest first.
    pub fn meetings_from(&self, today: i64) -> Vec<(String, i64, String)> {
        let tickers: HashSet<String> = self.listing.read().unwrap_or_else(|e| e.into_inner()).stocks.iter().map(|s| s.ticker.clone()).collect();
        let mut files: Vec<PathBuf> = std::fs::read_dir(self.bm_dir()).into_iter().flatten().filter_map(Result::ok).map(|f| f.path()).collect();
        files.sort();
        let mut seen: HashMap<(String, i64), String> = HashMap::new();
        for f in files.iter().rev().take(31) {
            for (ticker, day, purpose) in parse_bm(&std::fs::read_to_string(f).unwrap_or_default()) {
                if day >= today && tickers.contains(&ticker) {
                    seen.entry((ticker, day)).or_insert(purpose);
                }
            }
        }
        let mut out: Vec<(String, i64, String)> = seen.into_iter().map(|((t, d), p)| (t, d, p)).collect();
        out.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        out
    }

    /// One NSE ticker's results board meetings from every kept `bm` file (about five
    /// years'), in the order NSE listed them. Read once and again when files are added.
    pub fn results_meetings_of(&self, ticker: &str) -> Vec<ResultsMeeting> {
        let files: Vec<PathBuf> = std::fs::read_dir(self.bm_dir()).into_iter().flatten().filter_map(Result::ok).map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "txt")).collect();
        let held = {
            let held = self.results_bm.lock().unwrap_or_else(|e| e.into_inner());
            (held.0 == files.len()).then(|| held.1.clone())
        };
        let index = match held {
            Some(i) => i,
            None => {
                let i = Arc::new(results_meetings(&files));
                *self.results_bm.lock().unwrap_or_else(|e| e.into_inner()) = (files.len(), i.clone());
                i
            }
        };
        index.get(ticker).cloned().unwrap_or_default()
    }

    /// NSE's daily announcements files (`an` of each day's PR zip), kept for good.
    fn an_dir(&self) -> PathBuf {
        self.raw.with_file_name("nse-announcements")
    }

    /// A day's announcements added to each listed company's own file
    /// (`by-ticker/{TICKER}.jsonl`, a line each: day, subject, summary).
    fn file_announcements(&self, day: i64, text: &str) -> anyhow::Result<()> {
        use std::io::Write;
        let tickers: HashSet<String> = self.listing.read().unwrap_or_else(|e| e.into_inner()).stocks.iter().map(|s| s.ticker.clone()).collect();
        let mut by: HashMap<String, Vec<String>> = HashMap::new();
        // Before the first build (a first backfill short of `REBUILD_EVERY` days) no stock is listed
        // yet: every ticker's are filed then, or the days read now would be lost to it for good.
        for (ticker, subject, summary) in parse_an(text) {
            if tickers.is_empty() || tickers.contains(&ticker) {
                by.entry(ticker).or_default().push(serde_json::json!([day, subject, summary]).to_string());
            }
        }
        let dir = self.an_dir().join("by-ticker");
        std::fs::create_dir_all(&dir)?;
        for (ticker, lines) in by {
            let name: String = ticker.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(format!("{name}.jsonl")))?;
            for l in lines {
                writeln!(f, "{l}")?;
            }
        }
        Ok(())
    }

    /// Every listed company's announcements from NSE's daily files of the days kept
    /// since `from` (days since the epoch): ticker, name, day, subject, summary.
    pub fn announcements_since(&self, from: i64) -> Vec<(String, Option<String>, i64, String, String)> {
        let names: HashMap<String, Option<String>> = self.listing.read().unwrap_or_else(|e| e.into_inner()).stocks.iter().map(|s| (s.ticker.clone(), s.name.clone())).collect();
        let mut out = Vec::new();
        for day in self.kept_days().into_iter().rev().take_while(|d| *d >= from) {
            let (y, _, _) = civil_from_days(day);
            let Ok(text) = std::fs::read_to_string(self.an_dir().join(y.to_string()).join(format!("{}.txt", compact(day)))) else { continue };
            for (ticker, subject, summary) in parse_an(&text) {
                if let Some(name) = names.get(&ticker) {
                    out.push((ticker, name.clone(), day, subject, summary));
                }
            }
        }
        out
    }

    /// One NSE stock's announcements from NSE's daily files: day, subject and summary, newest first.
    pub fn announcements_of(&self, ticker: &str) -> Vec<(i64, String, String)> {
        let name: String = ticker.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
        let text = std::fs::read_to_string(self.an_dir().join("by-ticker").join(format!("{name}.jsonl"))).unwrap_or_default();
        let mut out: Vec<(i64, String, String)> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
        out.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.cmp(&b.2)));
        out.dedup();
        out
    }

    /// Every kept day's corporate actions, by NSE ticker.
    fn load_actions(&self) {
        if self.exch != Exch::Nse {
            return;
        }
        let mut out: HashMap<String, Vec<(i64, String)>> = HashMap::new();
        for year in std::fs::read_dir(self.pr_dir()).into_iter().flatten().filter_map(Result::ok).filter(|y| y.path().is_dir()) {
            for f in std::fs::read_dir(year.path()).into_iter().flatten().filter_map(Result::ok).filter(|f| f.path().extension().is_some_and(|e| e == "csv")) {
                let Ok(text) = std::fs::read_to_string(f.path()) else { continue };
                for (ticker, day, purpose) in parse_bc(&text) {
                    let list = out.entry(ticker).or_default();
                    if !list.iter().any(|(d, p)| *d == day && *p == purpose) {
                        list.push((day, purpose));
                    }
                }
            }
        }
        for list in out.values_mut() {
            list.sort();
        }
        self.analysis.write().unwrap_or_else(|e| e.into_inner()).actions = Arc::new(out);
    }

    /// One NSE stock's corporate actions: ex-date (days since the epoch) and purpose, oldest first.
    pub fn actions_of(&self, ticker: &str) -> Vec<(i64, String)> {
        self.analysis.read().unwrap_or_else(|e| e.into_inner()).actions.get(ticker).cloned().unwrap_or_default()
    }

    /// The newest shares outstanding kept, by NSE ticker (NSE's `mcap` file).
    fn shares(&self) -> HashMap<String, f64> {
        let mut files: Vec<PathBuf> = std::fs::read_dir(self.pr_dir()).into_iter().flatten().filter_map(Result::ok).map(|f| f.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("mcap-"))).collect();
        files.sort();
        files.last().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| parse_mcap(&t)).unwrap_or_default()
    }

    /// One NSE stock's delivered share and shares by day (days since the epoch), oldest first.
    pub fn delivery_of(&self, ticker: &str) -> Option<Vec<(i64, f64, f64)>> {
        self.analysis.read().unwrap_or_else(|e| e.into_inner()).delivery.get(ticker).cloned()
    }

    /// Every kept day's delivery by NSE ticker, oldest first (Edge Lab's shortlists read it point in time).
    pub fn delivery_history(&self) -> HashMap<String, Vec<(i64, f64, f64)>> {
        self.delivery_by_ticker(DELIVERY_DAYS)
    }

    /// The last `days_wanted` days' delivery by NSE ticker, oldest first.
    fn delivery_by_ticker(&self, days_wanted: usize) -> HashMap<String, Vec<(i64, f64, f64)>> {
        let mut out: HashMap<String, Vec<(i64, f64, f64)>> = HashMap::new();
        if self.exch != Exch::Nse {
            return out;
        }
        let days = self.kept_days();
        for &day in days.iter().rev().take(days_wanted).rev() {
            let Ok(text) = std::fs::read_to_string(self.delivery_path(day)) else { continue };
            for (ticker, (pct, qty)) in parse_delivery(&text) {
                out.entry(ticker).or_default().push((day, pct, qty));
            }
        }
        out
    }

    /// Where a day's file is kept: as the exchange served it, a zip or a CSV.
    fn day_path(&self, day: i64, ext: &str) -> PathBuf {
        let (y, _, _) = civil_from_days(day);
        self.raw.join(y.to_string()).join(format!("{}.{ext}", compact(day)))
    }

    fn day_file(&self, day: i64) -> Option<PathBuf> {
        ["zip", "csv"].into_iter().map(|ext| self.day_path(day, ext)).find(|p| p.is_file())
    }

    /// Where the broker's provisional day files are kept (dhan_eod.rs).
    fn provisional_dir(&self) -> PathBuf {
        self.raw.join("provisional")
    }

    fn provisional_path(&self, day: i64, ext: &str) -> PathBuf {
        self.provisional_dir().join(format!("{}.{ext}", compact(day)))
    }

    /// The provisional days kept whose own file is not, oldest first.
    fn provisional_days(&self) -> Vec<i64> {
        let mut days: Vec<i64> = std::fs::read_dir(self.provisional_dir())
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter_map(|f| f.file_name().to_str().and_then(|n| n.strip_suffix(".csv")).and_then(parse_compact))
            .filter(|&d| self.day_file(d).is_none())
            .collect();
        days.sort_unstable();
        days
    }

    /// A provisional day's note, when the day is one.
    pub fn provisional_note(&self, day: i64) -> Option<ProvisionalNote> {
        if self.day_file(day).is_some() || !self.provisional_path(day, "csv").is_file() {
            return None;
        }
        std::fs::read(self.provisional_path(day, "json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).or_else(|| Some(ProvisionalNote { source: "dhan".into(), ..Default::default() }))
    }

    /// The provisional files of `day` deleted: whether there were any.
    fn drop_provisional(&self, day: i64) -> bool {
        let had = self.provisional_path(day, "csv").is_file();
        let _ = std::fs::remove_file(self.provisional_path(day, "csv"));
        let _ = std::fs::remove_file(self.provisional_path(day, "json"));
        had
    }

    /// Whether NSE's own file of `day` is kept.
    pub fn has_official(&self, day: i64) -> bool {
        self.day_file(day).is_some()
    }

    /// The newest day kept (NSE's or provisional).
    pub fn newest_day(&self) -> Option<i64> {
        self.kept_days().last().copied()
    }

    /// The build the stocks are of, and its newest day read from the exchange's own file and not the broker's.
    pub fn settled(&self) -> Option<(u64, i64)> {
        let build = self.generation.load(Ordering::Relaxed);
        let (newest, provisional) = {
            let l = self.listing.read().unwrap_or_else(|e| e.into_inner());
            (l.newest, l.provisional.iter().map(|p| p.0).collect::<Vec<_>>())
        };
        if newest <= 0 {
            return None;
        }
        let day = if provisional.contains(&newest) { self.kept_days().into_iter().rev().find(|d| *d < newest && !provisional.contains(d))? } else { newest };
        Some((build, day))
    }

    /// The symbols the broker is asked to quote for a provisional `day`: every one
    /// the last day kept before it has (`RELIANCE_NS`, `NIFTY_50_NSEI`).
    pub fn eod_symbols(&self, day: i64) -> Vec<String> {
        let Some(prev) = self.kept_days().into_iter().rev().find(|&d| d < day) else { return Vec::new() };
        let rows = self.read_day(prev).unwrap_or_default();
        let mut out: Vec<String> = pick(&rows).into_iter().filter_map(|r| symbol_of(&r.symbol, self.exch.suffix())).collect();
        out.sort();
        out.dedup();
        out
    }

    /// The broker's quotes of `day` after its close (by symbol, as `eod_symbols`) written as
    /// the day's provisional file, a row a stock the last day kept before it has and the
    /// broker quotes as traded that day. Each row carries that day's ISIN, series and name,
    /// and, as NSE's previous close, its close then, unadjusted as NSE's own files have it,
    /// so a split or bonus going ex on `day` is applied once, as NSE's file would have it.
    /// The close is the quote's once the broker rolled it over (`quoted_close`), else the
    /// last traded price. Nothing is written, `Ok(None)`, when NSE's own file
    /// is kept, or fewer than `min_share` of the stocks were quoted (no session that day, or
    /// the broker's day not in yet). The rows written, else.
    pub fn write_provisional(&self, day: i64, quotes: &HashMap<String, EodQuote>, at: i64, min_share: f64) -> anyhow::Result<Option<usize>> {
        if self.has_official(day) {
            return Ok(None);
        }
        let Some(prev) = self.kept_days().into_iter().rev().find(|&d| d < day) else { return Ok(None) };
        let rows = self.read_day(prev)?;
        let picked = pick(&rows);
        let known = self.known_actions();
        let out = quoted_rows(&picked, quotes, self.exch, true, |r| due_actions(&known, if self.exch == Exch::Bse { &r.isin } else { &r.symbol }, prev, day));
        if picked.is_empty() || (out.len() as f64) < min_share * picked.len() as f64 {
            return Ok(None);
        }
        let text = provisional_csv(&out, self.exch);
        std::fs::create_dir_all(self.provisional_dir())?;
        let csv = self.provisional_path(day, "csv");
        let tmp = csv.with_extension("tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &csv)?;
        std::fs::write(self.provisional_path(day, "json"), serde_json::to_vec(&ProvisionalNote { source: "dhan".into(), at, rows: out.len() })?)?;
        Ok(Some(out.len()))
    }

    fn missing(&self) -> HashSet<i64> {
        std::fs::read_to_string(self.raw.join("missing.txt")).unwrap_or_default().lines().filter_map(|l| parse_compact(l.trim())).collect()
    }

    /// The kept days, oldest first: NSE's files' and the provisional ones'.
    fn kept_days(&self) -> Vec<i64> {
        let mut days: BTreeSet<i64> = self.provisional_days().into_iter().collect();
        for year in std::fs::read_dir(&self.raw).into_iter().flatten().filter_map(Result::ok) {
            if !year.path().is_dir() {
                continue;
            }
            for f in std::fs::read_dir(year.path()).into_iter().flatten().filter_map(Result::ok) {
                if let Some(day) = f.file_name().to_str().and_then(|n| n.strip_suffix(".zip").or_else(|| n.strip_suffix(".csv"))).and_then(parse_compact) {
                    days.insert(day);
                }
            }
        }
        days.into_iter().collect()
    }

    /// A day's rows: NSE's file, else the provisional one.
    fn read_day(&self, day: i64) -> anyhow::Result<Vec<Row>> {
        let path = self.day_file(day).or_else(|| Some(self.provisional_path(day, "csv")).filter(|p| p.is_file())).ok_or_else(|| anyhow!("no file of {}", compact(day)))?;
        parse(&text_of(&std::fs::read(path)?)?, self.exch)
    }

    /// The stocks followed through `days`' files, with the splits and bonuses known.
    fn chains_of(&self, days: &[i64]) -> Chains {
        let mut chains = Chains { known: self.known_actions(), known_by_isin: self.exch == Exch::Bse, ..Chains::default() };
        for &day in days {
            match self.read_day(day) {
                Ok(rows) => chains.add_day(day, &rows),
                Err(e) => tracing::warn!(error = format!("{e:#}"), day = compact(day), "reading a bhavcopy day"),
            }
        }
        chains
    }

    /// Every stock's files from the kept days, and the listing, written.
    fn rebuild(&self) -> anyhow::Result<Listing> {
        let days = self.kept_days();
        let chains = self.chains_of(&days);
        let actions_seen = known_signature(&chains.known);
        let newest = days.last().copied().unwrap_or(0);
        let provisional: Vec<(i64, i64)> = self.provisional_days().into_iter().map(|d| (d, self.provisional_note(d).map_or(0, |n| n.at))).collect();
        let unpublished: Vec<String> = provisional.iter().filter(|(d, _)| *d < newest).map(|(d, _)| compact(*d)).collect();
        if !unpublished.is_empty() {
            tracing::warn!(days = unpublished.join(", "), exchange = self.exch.label(), "days still the broker's provisional ones: NSE's file of them is not kept (late, or never published)");
        }
        // An index has no corporate actions: its large moves (March 2020's) are no adjustment missed.
        if self.exch != Exch::NseIndex {
            self.report_adjustments(&chains.report);
        }
        let listed = chains.listed(newest, self.exch.suffix());
        // The year files, a year of days at a time.
        let mut by_year: Vec<(i64, Vec<i64>)> = Vec::new();
        for &day in &days {
            let (y, _, _) = civil_from_days(day);
            match by_year.last_mut() {
                Some((year, list)) if *year == y => list.push(day),
                _ => by_year.push((y, vec![day])),
            }
        }
        // Every stock's last year as the days go by, for the breadth and the screens (screens.rs).
        let mut tracker = Tracker::default();
        // Each sector's and theme's index (NSE's stocks only): the stocks it holds now, by key.
        let mut indexing = GroupIndices::default();
        if self.exch == Exch::Nse {
            let map = crate::sectors::Map::get();
            for (&k, st) in &listed {
                let c = map.class_of(&st.ticker);
                let mut groups: Vec<(String, String, &'static str)> = c.sector.iter().map(|s| (group_symbol("sector", s), s.clone(), "sector")).collect();
                groups.extend(c.themes.iter().map(|t| (group_symbol("theme", t), t.clone(), "theme")));
                groups.extend(c.industry.iter().map(|i| (group_symbol("industry", i), i.clone(), "industry")));
                for (symbol, name, kind) in &groups {
                    indexing.names.insert(symbol.clone(), (name.clone(), *kind));
                }
                indexing.member.insert(k, groups.into_iter().map(|g| g.0).collect());
            }
        }
        for (year, list) in by_year {
            let mut bars: HashMap<usize, Vec<(i64, [f64; 4], f64)>> = HashMap::new();
            let mut read_any = false;
            for &day in &list {
                let Ok(rows) = self.read_day(day) else { continue };
                read_any = true;
                let today = chains.adjusted(day, &rows);
                for (key, b) in today.iter().filter(|(key, _)| listed.contains_key(key)) {
                    bars.entry(*key).or_default().push((day * DAY, [b.open, b.high, b.low, b.close], b.volume));
                }
                if self.exch.has_screens() {
                    tracker.add_day(day, &today);
                }
                indexing.add_day(day, &today);
            }
            let period = Period::containing(days_from_civil(year, 1, 1) * DAY, Tier::Year);
            for (symbol, rows) in indexing.take_year() {
                let Some(market) = MarketRef::new(Venue::Index, &symbol) else { continue };
                if let Ok(ticks) = ticks_of(&rows) {
                    if self.dir.read(&market, Interval::D1, period).ok().flatten().as_ref() != Some(&ticks.lean()) {
                        self.dir.write(&market, Interval::D1, period, &ticks)?;
                    }
                }
            }
            // A listed stock with no day this year: a file of the year kept under its symbol is
            // another's (a symbol given to a new company, an old chain's), not to be joined to its chart.
            for (key, st) in listed.iter().filter(|_| read_any) {
                if bars.contains_key(key) {
                    continue;
                }
                if let Some(market) = MarketRef::new(Venue::Index, &st.symbol).filter(|m| self.dir.exists(m, Interval::D1, period)) {
                    tracing::info!(stock = st.symbol, year, "a year kept of another stock under this symbol: removed");
                    self.dir.remove(&market, Interval::D1, period)?;
                }
            }
            for (key, rows) in bars {
                let market = MarketRef::new(Venue::Index, &listed[&key].symbol).ok_or_else(|| anyhow!("{} is no symbol", listed[&key].symbol))?;
                // One stock that cannot be written leaves the others to be.
                let ticks = match ticks_of(&rows) {
                    Ok(ticks) => ticks,
                    Err(e) => {
                        tracing::warn!(error = format!("{e:#}"), stock = listed[&key].symbol, "building a stock's year");
                        continue;
                    }
                };
                if self.dir.read(&market, Interval::D1, period).ok().flatten().as_ref() != Some(&ticks.lean()) {
                    self.dir.write(&market, Interval::D1, period, &ticks)?;
                }
            }
        }
        if self.exch.has_screens() {
            let note = provisional.iter().find(|(d, _)| *d == newest).map(|&(_, at)| at);
            let inputs = self.analyse(&mut tracker, &listed, newest, note)?;
            // The next session's live readings start from this build, where they are read at all.
            let base = if self.keep_live_base.load(Ordering::Relaxed) { self.base_of(&chains, &mut tracker, &listed, newest, inputs).map(Arc::new) } else { None };
            *self.live_base.write().unwrap_or_else(|e| e.into_inner()) = base;
        }
        let mut stocks: Vec<Stock> = listed.into_values().collect();
        stocks.sort_by(|a, b| a.symbol.cmp(&b.symbol));
        let mut groups: Vec<GroupRef> = indexing.names.into_iter().map(|(symbol, (name, kind))| GroupRef { symbol, name, kind: kind.to_string() }).collect();
        groups.sort_by(|a, b| a.symbol.cmp(&b.symbol));
        let listing = Listing { newest, days: days.len(), stocks, built_with: built_with(), groups, actions_seen, provisional };
        let tmp = self.raw.join("stocks.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(&listing)?)?;
        std::fs::rename(&tmp, self.raw.join("stocks.json"))?;
        Ok(listing)
    }

    /// The companies this history holds that no longer trade (delisted, merged away, long suspended), each with its
    /// ticker and its days, adjusted as a listed one's are. Their bars are kept nowhere else: every day's file is
    /// read twice, for a run that can wait (Edge Lab's swing plans). None once `cancel` is set.
    pub fn gone(&self, cancel: &AtomicBool) -> Vec<(String, Vec<screens::Bar>)> {
        let days = self.kept_days();
        let mut chains = Chains { known: self.known_actions(), known_by_isin: self.exch == Exch::Bse, ..Chains::default() };
        let mut bars: HashMap<usize, Vec<screens::Bar>> = HashMap::new();
        for second in [false, true] {
            let listed = if second { chains.listed(days.last().copied().unwrap_or(0), self.exch.suffix()) } else { HashMap::new() };
            for &day in &days {
                if cancel.load(Ordering::Relaxed) {
                    return Vec::new();
                }
                let Ok(rows) = self.read_day(day) else { continue };
                if second {
                    for (key, bar) in chains.adjusted(day, &rows) {
                        if !listed.contains_key(&key) && chains.chains[key].isin.starts_with("INE") {
                            bars.entry(key).or_default().push(bar);
                        }
                    }
                } else {
                    chains.add_day(day, &rows);
                }
            }
        }
        let mut out: Vec<(usize, Vec<screens::Bar>)> = bars.into_iter().collect();
        out.sort_unstable_by_key(|x| x.0);
        out.into_iter().map(|(k, b)| (chains.chains[k].ticker.clone(), b)).collect()
    }

    /// What the build made of the corporate actions, kept as `adjustments.json` for a look:
    /// each applied, each known one the prices did not show, and each large move nothing explains.
    fn report_adjustments(&self, report: &Adjustments) {
        if !report.unmatched.is_empty() || !report.unexplained.is_empty() {
            let show = |list: &[(String, i64, f64, f64)]| list.iter().rev().take(8).map(|(t, d, _, r)| format!("{t} {} {:+.1}%", compact(*d), (r - 1.0) * 100.0)).collect::<Vec<_>>().join(", ");
            tracing::warn!(
                exchange = self.exch.label(),
                applied = report.applied.len(),
                unmatched = report.unmatched.len(),
                unexplained = report.unexplained.len(),
                latest_unmatched = show(&report.unmatched),
                latest_unexplained = show(&report.unexplained),
                "corporate actions: some known ones not seen in the prices, or large moves no action explains (adjustments.json)"
            );
        }
        let rows = |list: &[(String, i64, f64, f64)]| list.iter().map(|(t, d, f, r)| serde_json::json!({ "ticker": t, "day": compact(*d), "factor": f, "move": r - 1.0 })).collect::<Vec<_>>();
        let body = serde_json::json!({ "exchange": self.exch.label(), "applied": rows(&report.applied), "unmatched": rows(&report.unmatched), "unexplained": rows(&report.unexplained) });
        let tmp = self.raw.join("adjustments.json.tmp");
        if let Err(e) = serde_json::to_vec_pretty(&body).map_err(anyhow::Error::from).and_then(|b| Ok(std::fs::write(&tmp, b)?)).and_then(|()| Ok(std::fs::rename(&tmp, self.raw.join("adjustments.json"))?)) {
            tracing::warn!(error = format!("{e:#}"), "writing adjustments.json");
        }
    }

    /// The screens over the stocks traded on the newest day, and every day's
    /// breadth: written as `screens.json` and `breadth.json`, and held to serve.
    /// `provisional`: when the newest day is the broker's provisional one, when it was taken.
    fn analyse(&self, tracker: &mut Tracker, listed: &HashMap<usize, Stock>, newest: i64, provisional: Option<i64>) -> anyhow::Result<Inputs> {
        let held: Vec<(usize, i64, usize)> = listed.keys().filter_map(|&k| tracker.bars_on(k, newest).map(|b| (k, b[0].day, b.len()))).collect();
        let inputs = self.inputs(listed, &held);
        // NIFTY 50's closes, as NSE's indices were last built (the same series folder): the RS screens' benchmark.
        let bench = self.bench();
        let worked = work_out(self.exch, tracker, listed, newest, &inputs, &inputs.older, bench.as_ref());
        let built_at = now_ms();
        // A line a build: the day the screens are of, whose close, and Top Picks' list, to see it move day to day.
        let (hash, tickers) = screens::picks_digest(&worked.screens);
        tracing::info!(exchange = self.exch.label(), as_of = compact(newest), source = if provisional.is_some() { "dhan-provisional" } else { "exchange-file" }, stocks = held.len(), top_picks = tickers.len(), top15 = hash, picks = tickers.join(" "), "screens built");
        // The newest day the broker's, after its close, NSE's file not in yet (delivery with it).
        let prov = provisional.map(|at| serde_json::json!({ "source": "dhan", "day": newest * DAY, "at": at }));
        let [screens, breadth, health, sectors] = worked.bodies(self.exch, newest, built_at, prov.as_ref(), &tracker.breadth)?;
        for (name, body) in [("screens.json", &screens), ("breadth.json", &breadth), ("health.json", &health), ("sectors.json", &sectors)] {
            let tmp = self.raw.join(format!("{name}.tmp"));
            std::fs::write(&tmp, body)?;
            std::fs::rename(&tmp, self.raw.join(name))?;
        }
        // The market regime from NSE's breadth and NIFTY 50 (regime.rs): a new month's fit at most.
        if self.exch == Exch::Nse {
            if let Some(regime) = crate::regime::rebuild(&self.raw, &tracker.breadth, &tracker.hits, bench.as_ref()) {
                *self.regime.write().unwrap_or_else(|e| e.into_inner()) = Some(regime);
            }
        }
        let actions = self.analysis.read().unwrap_or_else(|e| e.into_inner()).actions.clone();
        *self.analysis.write().unwrap_or_else(|e| e.into_inner()) = Analysis {
            screens: Some(screens),
            breadth: Some(breadth),
            health: Some(health),
            sectors: Some(sectors),
            delivery: inputs.delivery.clone(),
            actions,
        };
        Ok(inputs)
    }

    /// What the screens read besides the bars, as kept now; `held` the stocks they run
    /// over: each one's key, its first bar's day and how many it has.
    fn inputs(&self, listed: &HashMap<usize, Stock>, held: &[(usize, i64, usize)]) -> Inputs {
        // A company new to NSE that traded on BSE before: its BSE days ahead of its first on NSE,
        // up to the year the screens and RS read, so it is screened and rated on its whole history.
        let mut older = HashMap::new();
        let bse = self.older.read().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(bse) = bse.filter(|_| self.exch == Exch::Nse) {
            for &(k, first, len) in held.iter().filter(|h| h.2 < screens::KEPT) {
                let Some(bo) = bse.symbol_of_isin(&listed[&k].isin) else { continue };
                let before: Vec<screens::Bar> = bse
                    .bars(&bo, Interval::D1, None, Some(first * DAY - 1), screens::KEPT - len)
                    .into_iter()
                    .map(|c| screens::Bar { day: c.open_time.div_euclid(DAY), open: c.open, high: c.high, low: c.low, close: c.close, volume: c.volume })
                    .filter(|b| b.day < first)
                    .collect();
                if !before.is_empty() {
                    older.insert(k, before);
                }
            }
        }
        Inputs {
            delivery: Arc::new(self.delivery_by_ticker(DELIVERY_DAYS)),
            bands: self.bands(),
            shares: self.shares(),
            // Each company's figures where screener.in's page has been read (financials.rs): NSE's only.
            fundamentals: if self.exch == Exch::Nse { self.raw.parent().and_then(|b| b.parent()).map(crate::financials::kept_fundamentals).unwrap_or_default() } else { HashMap::new() },
            older,
        }
    }

    /// NIFTY 50's close by day, as NSE's indices were last built.
    fn bench(&self) -> Option<HashMap<i64, f64>> {
        MarketRef::new(Venue::Index, "NIFTY_50_NSEI").map(|m| load(&self.dir, &m).to_candles().into_iter().map(|c| (c.open_time.div_euclid(DAY), c.close)).collect()).filter(|m: &HashMap<i64, f64>| !m.is_empty())
    }

    /// The screens as JSON, once the stocks have been built.
    pub fn screens(&self) -> Option<axum::body::Bytes> {
        self.analysis.read().unwrap_or_else(|e| e.into_inner()).screens.clone()
    }

    /// The market regime as JSON (regime.rs), NSE's once built.
    pub fn regime(&self) -> Option<axum::body::Bytes> {
        self.regime.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Every day's breadth as JSON, once the stocks have been built.
    pub fn breadth(&self) -> Option<axum::body::Bytes> {
        self.analysis.read().unwrap_or_else(|e| e.into_inner()).breadth.clone()
    }

    /// Every sector's, industry's and theme's day as JSON (sectors.rs), once built.
    pub fn sectors(&self) -> Option<axum::body::Bytes> {
        self.analysis.read().unwrap_or_else(|e| e.into_inner()).sectors.clone()
    }

    /// Every stock's health as JSON (screens.rs `Health`), once built.
    pub fn health(&self) -> Option<axum::body::Bytes> {
        self.analysis.read().unwrap_or_else(|e| e.into_inner()).health.clone()
    }

    /// A listed stock's ticker, ISIN, BSE scrip code and corporate actions.
    pub fn stock_of(&self, symbol: &str) -> Option<StockRef> {
        let listing = self.listing.read().unwrap_or_else(|e| e.into_inner());
        let s = &listing.stocks[listing.stocks.binary_search_by(|s| s.symbol.as_str().cmp(symbol)).ok()?];
        Some(StockRef { ticker: s.ticker.clone(), name: s.name.clone(), isin: s.isin.clone(), code: s.code.clone(), actions: s.actions.clone() })
    }

    /// What a listed stock's drawings and alerts are scaled by (splits.rs): of what its bars are,
    /// the splits, bonuses and consolidations NSE's files name; and those listed to go ex.
    pub fn splits_of(&self, symbol: &str) -> Option<crate::splits::Actions> {
        let (ticker, isin, last, events, built) = {
            let listing = self.listing.read().unwrap_or_else(|e| e.into_inner());
            let s = &listing.stocks[listing.stocks.binary_search_by(|s| s.symbol.as_str().cmp(symbol)).ok()?];
            (s.ticker.clone(), s.isin.clone(), s.last, s.actions.clone(), listing.newest)
        };
        let purposes = match self.exch {
            Exch::Nse => self.actions_of(&ticker),
            // BSE's by the same company's on NSE; of one BSE alone lists, no file names them.
            Exch::Bse => {
                let nse = self.newer.read().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(std::sync::Weak::upgrade);
                let its = nse.and_then(|nse| {
                    let ticker = nse.listing.read().unwrap_or_else(|e| e.into_inner()).stocks.iter().find(|s| s.isin == isin).map(|s| s.ticker.clone())?;
                    Some(nse.actions_of(&ticker))
                });
                match its {
                    Some(list) => list,
                    // Its bars are scaled only where BSE's own previous close was: by a plain ratio of shares, that is a split or a bonus.
                    None => {
                        let done: Vec<crate::splits::Action> = events.iter().filter_map(|&(day, f)| crate::splits::plain_ratio(f).map(|words| crate::splits::Action { day, factor: f, words })).collect();
                        return Some(crate::splits::Actions { built, traded: built, done, last, ..Default::default() });
                    }
                }
            }
            Exch::NseIndex => return None,
        };
        let mut known: Vec<crate::splits::Action> = Vec::new();
        for (day, purpose) in &purposes {
            let Some((factor, words)) = crate::splits::named(purpose) else { continue };
            // One action written two ways over the days is one.
            if !known.iter().any(|k| k.day == *day && (k.factor - factor).abs() < 1e-9) {
                known.push(crate::splits::Action { day: *day, factor, words });
            }
        }
        known.sort_by_key(|k| k.day);
        // As the bars are: an action applied on the first day traded from its ex-date, which may be long after it, by its
        // factor (a hair off where read from a close): the newest listed by then that make it up.
        let done: Vec<crate::splits::Action> = events
            .iter()
            .filter_map(|&(day, f)| {
                let by: Vec<&crate::splits::Action> = known.iter().filter(|k| k.day <= day && k.day > day - 400).collect();
                let its = (1..=by.len()).map(|n| &by[by.len() - n..]).find(|l| (f / l.iter().map(|k| k.factor).product::<f64>() - 1.0).abs() < 0.03)?;
                Some(crate::splits::Action { day, factor: f, words: its.iter().map(|k| k.words.as_str()).collect::<Vec<_>>().join(" and ") })
            })
            .collect();
        let traded = self.bars(symbol, Interval::D1, None, None, 1).last().map_or(built, |c| c.open_time.div_euclid(DAY));
        let missed = known.iter().filter(|k| k.day <= traded && k.day > traded - 10 && !done.iter().any(|d| d.day >= k.day && d.day < k.day + 10)).cloned().collect();
        known.retain(|k| k.day > traded);
        Some(crate::splits::Actions { built, traded, done, ahead: known, missed, last })
    }

    /// The listed stocks' tickers, the biggest first (NSE's shares × the last close; those with none last).
    pub fn tickers_by_size(&self) -> Vec<String> {
        let shares = self.shares();
        let listing = self.listing.read().unwrap_or_else(|e| e.into_inner());
        let mut list: Vec<(f64, String)> = listing.stocks.iter().map(|s| (shares.get(&s.ticker).map_or(0.0, |n| n * s.last), s.ticker.clone())).collect();
        list.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        list.into_iter().map(|(_, t)| t).collect()
    }

    /// The listed stocks' tickers, the most traded first: by average traded
    /// value (close × volume) over the last `days` sessions kept, a session a
    /// stock did not trade counting as none. For the intraday backfill's universe.
    #[allow(dead_code)] // read from WP11 on
    pub fn tickers_by_turnover(&self, days: usize) -> Vec<String> {
        let kept = self.kept_days();
        let sessions: Vec<Vec<Row>> = kept[kept.len().saturating_sub(days)..].iter().filter_map(|&d| self.read_day(d).ok()).collect();
        let listing = self.listing.read().unwrap_or_else(|e| e.into_inner());
        let listed: HashSet<&str> = listing.stocks.iter().map(|s| s.ticker.as_str()).collect();
        by_turnover(&sessions, &listed)
    }

    /// The listed stocks' tickers, and each ticker by its name's key (filings.rs `name_key`).
    pub fn ticker_names(&self) -> (std::collections::HashSet<String>, HashMap<String, String>) {
        let listing = self.listing.read().unwrap_or_else(|e| e.into_inner());
        let tickers = listing.stocks.iter().map(|s| s.ticker.clone()).collect();
        let names = listing.stocks.iter().filter_map(|s| Some((crate::filings::name_key(s.name.as_deref()?), s.ticker.clone()))).collect();
        (tickers, names)
    }

    /// Each listed stock's ISIN, BSE scrip code (BSE's stocks), ticker and name (filing_feeds.rs `ScripMap`).
    pub fn identities(&self) -> Vec<(String, Option<String>, String, Option<String>)> {
        let listing = self.listing.read().unwrap_or_else(|e| e.into_inner());
        listing.stocks.iter().map(|s| (s.isin.clone(), s.code.clone(), s.ticker.clone(), s.name.clone())).collect()
    }

    /// Each listed stock's symbol, ticker and ISIN.
    pub fn symbols(&self) -> Vec<(String, String, String)> {
        let listing = self.listing.read().unwrap_or_else(|e| e.into_inner());
        listing.stocks.iter().map(|s| (s.symbol.clone(), s.ticker.clone(), s.isin.clone())).collect()
    }

    /// The listed stocks' symbols by ISIN, by BSE scrip code, and by ticker.
    pub fn maps(&self) -> (HashMap<String, String>, HashMap<String, String>, HashMap<String, String>) {
        let listing = self.listing.read().unwrap_or_else(|e| e.into_inner());
        let mut by_isin = HashMap::new();
        let mut by_code = HashMap::new();
        let mut by_ticker = HashMap::new();
        for st in &listing.stocks {
            by_isin.insert(st.isin.clone(), st.symbol.clone());
            if let Some(c) = &st.code {
                by_code.insert(c.clone(), st.symbol.clone());
            }
            by_ticker.insert(st.ticker.clone(), st.symbol.clone());
        }
        (by_isin, by_code, by_ticker)
    }

    /// The listed stock of an ISIN: its symbol here.
    pub fn symbol_of_isin(&self, isin: &str) -> Option<String> {
        self.listing.read().unwrap_or_else(|e| e.into_inner()).stocks.iter().find(|s| s.isin == isin).map(|s| s.symbol.clone())
    }



    /// A listed stock's (or index's) daily closes as kept: day (since the epoch) and close, oldest first.
    pub fn daily_closes(&self, symbol: &str) -> Vec<(i64, f64)> {
        MarketRef::new(Venue::Index, symbol).map(|m| load(&self.dir, &m).to_candles().into_iter().map(|c| (c.open_time.div_euclid(DAY), c.close)).collect()).unwrap_or_default()
    }

    /// As `daily_closes`, only the days before `until` (days since the epoch): only the year files reaching there read.
    pub fn closes_before(&self, symbol: &str, until: i64) -> Vec<(i64, f64)> {
        let Some(market) = MarketRef::new(Venue::Index, symbol) else { return Vec::new() };
        self.dir.read_range(&market, Interval::D1, i64::MIN, until * DAY).ok().flatten().map(|t| t.to_candles().into_iter().map(|c| (c.open_time.div_euclid(DAY), c.close)).collect()).unwrap_or_default()
    }

    pub fn exchange(&self) -> Exch {
        self.exch
    }

    /// The sectors', industries' or themes' indices kept (`kind`: `sector`, `industry`, `theme`): symbol and name.
    pub fn groups_of(&self, kind: &str) -> Vec<(String, String)> {
        let listing = self.listing.read().unwrap_or_else(|e| e.into_inner());
        listing.groups.iter().filter(|g| g.kind == kind).map(|g| (g.symbol.clone(), g.name.clone())).collect()
    }

    /// Every stock (or, for NSE's indices, index) listed: symbol (`M_M_NS`), ticker (`M&M`) and name.
    pub fn listed_stocks(&self) -> Vec<(String, String, Option<String>)> {
        let listing = self.listing.read().unwrap_or_else(|e| e.into_inner());
        listing.stocks.iter().map(|s| (s.symbol.clone(), s.ticker.clone(), s.name.clone())).collect()
    }

    /// Whether `symbol` is a stock listed here.
    pub fn has(&self, symbol: &str) -> bool {
        let listing = self.listing.read().unwrap_or_else(|e| e.into_inner());
        (symbol.ends_with(self.exch.suffix()) && listing.stocks.binary_search_by(|s| s.symbol.as_str().cmp(symbol)).is_ok()) || (symbol.ends_with("_SX") && listing.groups.iter().any(|g| g.symbol == symbol))
    }

    /// A stock's bars of a length from `start` to `end`, as `Ihsg::bars`: the
    /// first `limit` of them when `start` is given, else the last. None shorter than a day.
    pub fn bars(&self, symbol: &str, interval: Interval, start: Option<i64>, end: Option<i64>, limit: usize) -> Vec<Candle> {
        match self.days(symbol) {
            Some(days) => slice(&days, interval, start, end, limit),
            None => Vec::new(),
        }
    }

    /// As `bars`, with the broker's daily bars before the bhavcopy's first day
    /// joined on where `older` keeps any (dhan_daily.rs): one series from the
    /// broker's first day. For a signed-in account: the broker's data.
    pub fn bars_joined(&self, symbol: &str, interval: Interval, start: Option<i64>, end: Option<i64>, limit: usize, older: &crate::dhan_daily::DhanDaily) -> Vec<Candle> {
        let Some(days) = self.days(symbol) else { return Vec::new() };
        let (built, older_gen) = (self.generation.load(Ordering::Relaxed), older.generation());
        let hit = self.joined.lock().unwrap_or_else(|e| e.into_inner()).get(symbol).filter(|(g, o, _)| *g == built && *o == older_gen).map(|(_, _, t)| t.clone());
        let joined = hit.unwrap_or_else(|| {
            let actions = self.stock_of(symbol).map(|s| s.actions).unwrap_or_default();
            let joined = crate::dhan_daily::joined_days(&days, &older.read(symbol), |first| crate::dhan_daily::volume_known(&actions, first)).map(Arc::new).unwrap_or_else(|| days.clone());
            let mut cache = self.joined.lock().unwrap_or_else(|e| e.into_inner());
            if cache.len() >= CACHED {
                cache.clear();
            }
            cache.insert(symbol.to_string(), (built, older_gen, joined.clone()));
            joined
        });
        slice(&joined, interval, start, end, limit)
    }

    /// The first day kept of a stock (UTC midnight), from its first year's file alone.
    pub fn first_day(&self, symbol: &str) -> Option<i64> {
        if !self.has(symbol) {
            return None;
        }
        let market = MarketRef::new(Venue::Index, symbol)?;
        let first = *self.dir.periods(&market, Interval::D1).ok()?.first()?;
        self.dir.read(&market, Interval::D1, first).ok()??.open_time.first().copied()
    }

    /// The first day fetched (`TRADOOR_BHAVCOPY_FROM`), days since the epoch.
    pub fn first_fetched(&self) -> i64 {
        self.first
    }

    /// A stock's days as kept, from the cache.
    fn days(&self, symbol: &str) -> Option<Arc<TickCandles>> {
        if !self.has(symbol) {
            return None;
        }
        let mut cache = self.bars.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(days) = cache.get(symbol) {
            return Some(days.clone());
        }
        let market = MarketRef::new(Venue::Index, symbol)?;
        let days = Arc::new(load(&self.dir, &market));
        if cache.len() >= CACHED {
            cache.clear();
        }
        cache.insert(symbol.to_string(), days.clone());
        Some(days)
    }

    /// The stocks as the symbol search lists them, and the sectors' and themes' indices.
    pub fn products(&self) -> Vec<Product> {
        let listing = self.listing.read().unwrap_or_else(|e| e.into_inner());
        let groups = listing.groups.iter().map(|g| Product {
            market: format!("{}:{}", Venue::Index.id(), g.symbol),
            venue: Venue::Index.id(),
            symbol: g.symbol.clone(),
            base: g.name.clone(),
            quote: "INR".to_string(),
            kind: "index",
            native: None,
            name: Some(format!("{} · {} index, equal weight, daily", g.name, match g.kind.as_str() { "sector" => "NSE sector", "industry" => "industry", _ => "theme" })),
            price_decimals: Some(2),
            quote_volume_24h: None,
            last_price: None,
            change_pct: None,
            class: Some("index"),
        });
        listing
            .stocks
            .iter()
            .map(|s| Product {
                market: format!("{}:{}", Venue::Index.id(), s.symbol),
                venue: Venue::Index.id(),
                symbol: s.symbol.clone(),
                base: s.ticker.clone(),
                quote: "INR".to_string(),
                kind: "index",
                native: None,
                name: Some(match &s.name {
                    _ if self.exch == Exch::NseIndex => format!("{} · NSE index, daily", s.ticker),
                    Some(name) => format!("{name} · {}, daily", self.exch.label()),
                    None => format!("{} · {}, daily", s.ticker, self.exch.label()),
                }),
                price_decimals: Some(2),
                quote_volume_24h: None,
                last_price: Some(s.last),
                change_pct: s.prev.filter(|p| *p != 0.0).map(|p| (s.last / p - 1.0) * 100.0),
                class: Some(if self.exch == Exch::NseIndex { "index" } else { "stock" }),
            })
            .chain(groups)
            .collect()
    }
}

/// What the screens read of a stock besides its bars (`Bhavcopy::inputs`).
struct Inputs {
    /// The last year's delivery by ticker, the files' days.
    delivery: Arc<HashMap<String, Vec<(i64, f64, f64)>>>,
    bands: HashMap<String, String>,
    shares: HashMap<String, f64>,
    fundamentals: HashMap<String, crate::financials::Fundamentals>,
    /// A stock's BSE days before its first here, by its key.
    older: HashMap<usize, Vec<screens::Bar>>,
}

/// One day's screens, health and sectors (`work_out`).
struct Worked {
    screens: Vec<screens::Screen>,
    healths: Vec<screens::Health>,
    groups: Vec<crate::sectors::Group>,
    nifty3m: Option<f64>,
}

/// Every stock's health, every group's day and every screen, over the stocks traded on
/// `newest`, their bars the tracker's: the one place they are worked out, for a build of
/// the kept days and for a live reading of a day being traded alike. Reads no file and
/// writes none. `older`: BSE's days before a stock's first here.
fn work_out(exch: Exch, tracker: &mut Tracker, listed: &HashMap<usize, Stock>, newest: i64, inputs: &Inputs, older: &HashMap<usize, Vec<screens::Bar>>, bench: Option<&HashMap<i64, f64>>) -> Worked {
    let delivery: HashMap<&String, &[(i64, f64, f64)]> = inputs.delivery.iter().map(|(t, d)| (t, &d[d.len().saturating_sub(DELIVERY_SCREENED)..])).collect();
    let mut held: Vec<(usize, Vec<screens::Bar>)> = listed.keys().filter_map(|&k| tracker.bars_on(k, newest).map(|b| (k, b.to_vec()))).collect();
    // One order, whatever the build: equal hits stand the same in every one.
    held.sort_by(|a, b| listed[&a.0].symbol.cmp(&listed[&b.0].symbol));
    for (k, bars) in &mut held {
        if let Some(before) = older.get(k).filter(|_| bars.len() < screens::KEPT) {
            let from = before.len().saturating_sub(screens::KEPT - bars.len());
            bars.splice(0..0, before[from..].iter().copied());
        }
    }
    let map = crate::sectors::Map::get();
    let mut stocks: Vec<screens::Listed<'_>> = held
        .iter()
        .map(|(k, bars)| screens::Listed {
            market: format!("{}:{}", Venue::Index.id(), listed[k].symbol),
            ticker: listed[k].ticker.clone(),
            name: listed[k].name.clone(),
            bars,
            delivery: delivery.get(&listed[k].ticker).copied().unwrap_or(&[]),
            fin: inputs.fundamentals.get(&listed[k].ticker).filter(|_| exch == Exch::Nse),
            group: None,
            sector: None,
        })
        .collect();
    // Each stock's industry, sector and themes, and every group's day (sectors.rs).
    let classes: HashMap<String, crate::sectors::Class> = stocks.iter().map(|s| (s.market.clone(), map.class_of(&s.ticker))).collect();
    let mut healths = screens::health(&stocks);
    // `health` leaves out a stock of one bar alone: the rest stand in the stocks' order.
    for (h, st) in healths.iter_mut().zip(stocks.iter().filter(|s| s.bars.len() >= 2)) {
        h.class = classes.get(&st.market).cloned().unwrap_or_default();
        h.band = inputs.bands.get(&st.ticker).cloned();
        // In crores of rupees, at the newest close.
        h.mcap = inputs.shares.get(&st.ticker).map(|n| n * h.close / 1e7);
    }
    let nifty3m = bench.and_then(|b| {
        let mut days: Vec<(&i64, &f64)> = b.iter().collect();
        days.sort_by_key(|d| *d.0);
        let n = days.len();
        (n > 63).then(|| (days[n - 1].1 / days[n - 64].1 - 1.0) * 100.0)
    });
    let groups = crate::sectors::groups(&healths, &classes, nifty3m);
    // Each stock's industry's (else sector's) three months against NIFTY, for Top Picks.
    let strength: HashMap<(&str, &str), f64> = groups.iter().filter_map(|g| Some(((g.kind, g.name.as_str()), g.vs_nifty3m?))).collect();
    for st in &mut stocks {
        let c = classes.get(&st.market);
        st.sector = c.and_then(|c| c.sector.clone());
        st.group = c.and_then(|c| c.industry.as_deref().and_then(|i| strength.get(&("industry", i))).or_else(|| c.sector.as_deref().and_then(|s| strength.get(&("sector", s))))).copied();
    }
    let screens = screens::run(&stocks, bench);
    Worked { screens, healths, groups, nifty3m }
}

impl Worked {
    /// The screens, breadth, health and sectors as served.
    fn bodies(&self, exch: Exch, newest: i64, built_at: i64, provisional: Option<&serde_json::Value>, breadth: &[BreadthDay]) -> serde_json::Result<[axum::body::Bytes; 4]> {
        let as_of = newest * DAY;
        let screens = serde_json::to_vec(&serde_json::json!({ "exchange": exch.label(), "asOf": as_of, "builtAt": built_at, "provisional": provisional, "screens": self.screens }))?;
        let breadth = serde_json::to_vec(&serde_json::json!({ "exchange": exch.label(), "provisional": provisional, "days": breadth }))?;
        let health = serde_json::to_vec(&serde_json::json!({ "exchange": exch.label(), "asOf": as_of, "provisional": provisional, "stocks": self.healths }))?;
        let sectors = serde_json::to_vec(&serde_json::json!({ "exchange": exch.label(), "asOf": as_of, "provisional": provisional, "nifty3m": self.nifty3m, "groups": self.groups }))?;
        Ok([screens.into(), breadth.into(), health.into(), sectors.into()])
    }
}

/// The factors of the actions known of a stock (`id`) going ex after `after`, up to `through`.
fn due_actions(known: &HashMap<String, Vec<(i64, f64)>>, id: &str, after: i64, through: i64) -> Vec<f64> {
    known.get(id).map(|l| l.iter().filter(|(ex, _)| *ex > after && *ex <= through).map(|&(_, f)| f).collect()).unwrap_or_default()
}

/// Rupees as paise, where a price at all.
fn quoted_paise(v: f64) -> Option<i64> {
    (v.is_finite() && v > 0.0).then(|| (v * 100.0).round() as i64)
}

/// A quote's price for the day, paise. While the session is open (`closed` false) the last
/// traded price: the quote's `close` is then the previous close. After it the quote's `close`,
/// once the broker rolled it over to the day's: it differs from the last close `last`, and from
/// the last close adjusted by `factor` (a split or bonus going ex that day, which the broker's
/// previous close may already hold); the last traded price until then.
fn quoted_close(q: &EodQuote, last: i64, factor: f64, closed: bool) -> Option<i64> {
    let adjusted = (last as f64 * factor).round() as i64;
    // The day's own close could stand so near the adjusted one: the last price is then as near.
    let before = |c: i64| c == last || (factor != 1.0 && (c - adjusted).abs() <= (adjusted / 1000).max(10));
    quoted_paise(q.close).filter(|&c| closed && !before(c)).or(quoted_paise(q.ltp)).or(quoted_paise(q.close).filter(|_| closed))
}

/// A day's rows from the broker's quotes of it, one a row of the day before (`picked`) quoted:
/// that day's ISIN, series and name, its close as the previous close, and the quote's prices,
/// unadjusted. `due`: the factors of a row's actions going ex since. For the provisional day
/// (`closed`) and for a live reading alike.
fn quoted_rows(picked: &[&Row], quotes: &HashMap<String, EodQuote>, exch: Exch, closed: bool, due: impl Fn(&Row) -> Vec<f64>) -> Vec<Row> {
    let mut out = Vec::new();
    for r in picked {
        let Some(q) = symbol_of(&r.symbol, exch.suffix()).and_then(|s| quotes.get(&s)) else { continue };
        let factor = due(r).iter().product();
        let (Some(open), Some(close)) = (quoted_paise(q.open), quoted_close(q, r.close, factor, closed)) else { continue };
        let high = quoted_paise(q.high).unwrap_or(close).max(open).max(close);
        let low = quoted_paise(q.low).unwrap_or(close).min(open).min(close);
        out.push(Row { open, high, low, close, prev: r.close, volume: q.volume.max(0.0).round() as u64, ..(*r).clone() });
    }
    out
}

/// Stocks followed through renames and ISIN changes, each a chain with the
/// factors its older bars are scaled by.
#[derive(Clone, Default)]
struct Chains {
    by_isin: HashMap<String, usize>,
    by_symbol: HashMap<String, usize>,
    chains: Vec<Chain>,
    /// Which chain a symbol and ISIN belonged to from a day on.
    spans: HashMap<(String, String), Vec<(i64, usize)>>,
    /// Splits and bonuses known (`Bhavcopy::known_actions`): ex-date and factor, by ticker or by ISIN.
    known: HashMap<String, Vec<(i64, f64)>>,
    known_by_isin: bool,
    report: Adjustments,
}

/// What a build made of the corporate actions: ticker, day, factor and the day's move
/// (the open or close over the last close).
#[derive(Clone, Default)]
struct Adjustments {
    applied: Vec<(String, i64, f64, f64)>,
    /// Known, but the prices did not move by it on the day: not applied.
    unmatched: Vec<(String, i64, f64, f64)>,
    /// A liquid stock's move past `UNEXPLAINED_MOVE` with no action known.
    unexplained: Vec<(String, i64, f64, f64)>,
}

#[derive(Clone, Default)]
struct Chain {
    ticker: String,
    isin: String,
    name: Option<String>,
    last_day: i64,
    last_close: i64,
    /// NSE's previous close of the last day.
    prev_close: Option<i64>,
    /// The last day's traded value, paise.
    last_value: f64,
    /// Days a split, bonus or rights issue took effect, with the factor.
    events: Vec<(i64, f64)>,
    code: Option<String>,
}

impl Chains {
    fn add_day(&mut self, day: i64, rows: &[Row]) {
        // Two rows of one stock in a day (BSE lists some ISINs under two scrip
        // codes): the first, the busier one as `pick` orders them, is the day.
        let mut seen = HashSet::new();
        for row in pick(rows) {
            let key = match (self.by_isin.get(&row.isin), self.by_symbol.get(&row.symbol)) {
                (Some(&k), _) if !seen.contains(&k) => k,
                (Some(_), _) => continue,
                (None, Some(&k)) if seen.contains(&k) && day - self.chains[k].last_day <= SAME_STOCK_WITHIN => continue,
                (None, Some(&k)) if day - self.chains[k].last_day <= SAME_STOCK_WITHIN => k,
                _ => {
                    self.chains.push(Chain::default());
                    self.chains.len() - 1
                }
            };
            seen.insert(key);
            self.by_isin.insert(row.isin.clone(), key);
            self.by_symbol.insert(row.symbol.clone(), key);
            let spans = self.spans.entry((row.symbol.clone(), row.isin.clone())).or_default();
            if spans.last().is_none_or(|&(_, k)| k != key) {
                spans.push((day, key));
            }
            let chain = &mut self.chains[key];
            let mut prev = row.prev;
            if let Some(f) = factor(chain.last_close, row.prev) {
                chain.events.push((day, f));
            } else if chain.last_close > 0 {
                // The previous close is the last close, unadjusted: a split or bonus known to
                // go ex since the last day is applied here, where the prices moved by it.
                let id = if self.known_by_isin { &row.isin } else { &row.symbol };
                let due = due_actions(&self.known, id, chain.last_day, day);
                let last = chain.last_close as f64;
                let (opened, closed) = (row.open as f64 / last, row.close as f64 / last);
                if !due.is_empty() {
                    let f: f64 = due.iter().product();
                    if seen_in_prices(f, opened, closed) {
                        chain.events.push((day, f));
                        prev = (last * f).round() as i64;
                        self.report.applied.push((row.symbol.clone(), day, f, opened));
                    } else {
                        self.report.unmatched.push((row.symbol.clone(), day, f, opened));
                    }
                } else if (closed - 1.0).abs() > UNEXPLAINED_MOVE && chain.last_value.max(row.close as f64 * row.volume as f64) >= LIQUID_PAISE {
                    self.report.unexplained.push((row.symbol.clone(), day, 1.0, closed));
                }
            }
            chain.ticker = row.symbol.clone();
            if row.code.is_some() {
                chain.code = row.code.clone();
            }
            chain.isin = row.isin.clone();
            if row.name.is_some() {
                chain.name = row.name.clone();
            }
            // NSE's own previous close, adjusted on a split day, for the search's change.
            chain.prev_close = (prev > 0).then_some(prev).or((chain.last_close > 0).then_some(chain.last_close));
            chain.last_close = row.close;
            chain.last_value = row.close as f64 * row.volume as f64;
            chain.last_day = day;
        }
    }

    /// The chain a row of `symbol` and `isin` on `day` belongs to.
    fn key_on(&self, symbol: &str, isin: &str, day: i64) -> Option<usize> {
        let spans = self.spans.get(&(symbol.to_string(), isin.to_string()))?;
        spans.iter().rev().find(|(from, _)| *from <= day).map(|&(_, k)| k)
    }

    /// A day's bars, adjusted for what took effect after it: one a stock, by its key, as `add_day` took them.
    fn adjusted(&self, day: i64, rows: &[Row]) -> Vec<(usize, screens::Bar)> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for row in pick(rows) {
            let Some(key) = self.key_on(&row.symbol, &row.isin, day) else { continue };
            if !seen.insert(key) {
                continue;
            }
            let f = self.factor_after(key, day);
            let p = |paise: i64| paise as f64 / 100.0 * f;
            let (open, close) = (p(row.open), p(row.close));
            out.push((key, screens::Bar { day, open, high: p(row.high).max(open).max(close), low: p(row.low).min(open).min(close), close, volume: row.volume as f64 / f }));
        }
        out
    }

    /// What a bar of `day` is scaled by: every factor that took effect after it.
    fn factor_after(&self, key: usize, day: i64) -> f64 {
        self.chains[key].events.iter().filter(|(d, _)| *d > day).map(|(_, f)| f).product()
    }

    /// The chains traded within `LISTED_WITHIN` days of `newest`, by key; of
    /// two with one symbol, the one traded last.
    fn listed(&self, newest: i64, suffix: &str) -> HashMap<usize, Stock> {
        let mut by_symbol: HashMap<String, usize> = HashMap::new();
        for (k, c) in self.chains.iter().enumerate() {
            if newest - c.last_day > LISTED_WITHIN || c.last_close <= 0 {
                continue;
            }
            let Some(symbol) = symbol_of(&c.ticker, suffix) else { continue };
            match by_symbol.get(&symbol) {
                Some(&other) if self.chains[other].last_day >= c.last_day => {}
                _ => {
                    by_symbol.insert(symbol, k);
                }
            }
        }
        by_symbol
            .into_iter()
            .map(|(symbol, k)| {
                let c = &self.chains[k];
                let stock = Stock {
                    symbol,
                    ticker: c.ticker.clone(),
                    name: c.name.clone(),
                    isin: c.isin.clone(),
                    last: c.last_close as f64 / 100.0,
                    prev: c.prev_close.map(|p| p as f64 / 100.0),
                    code: c.code.clone(),
                    actions: c.events.clone(),
                };
                (k, stock)
            })
            .collect()
    }
}

/// The factor older bars are scaled by when today's previous close is not the
/// last close: a split, bonus or rights issue. A tick or a percent apart is
/// rounding, not an event.
fn factor(last_close: i64, prev: i64) -> Option<f64> {
    if last_close <= 0 || prev <= 0 {
        return None;
    }
    let diff = (prev - last_close).abs();
    if diff <= 10 || diff * 100 <= last_close {
        return None;
    }
    let f = prev as f64 / last_close as f64;
    (0.01..=100.0).contains(&f).then_some(f)
}

/// Whether a day's prices moved by a split's or bonus's factor `f`: its open or its close
/// over the last close nearer `f` than no change at all (on a log scale). An action whose
/// ex-date moved after it was first listed leaves the old date in the files: there it is not.
fn seen_in_prices(f: f64, opened: f64, closed: f64) -> bool {
    [opened, closed].into_iter().any(|r| r > 0.0 && (r / f).ln().abs() < r.ln().abs())
}

/// The factors older prices are scaled by for a corporate action's purpose as NSE writes it:
/// `BONUS a:b` (a new share for every b held) `b/(a+b)`; a split or consolidation of the face
/// value (`FVSPLT FRM RS 10 TO RS 2`, `FV SPLT FRM RS 5 TO RE 1`) the new face value over the
/// old. A purpose may hold both. Rights, dividends and the rest are none.
pub(crate) fn action_factors(purpose: &str) -> Vec<f64> {
    let p = purpose.to_ascii_uppercase();
    let numbers = |s: &str| -> Vec<f64> {
        let mut out = Vec::new();
        let mut cur = String::new();
        for c in s.chars().chain([' ']) {
            if c.is_ascii_digit() || (c == '.' && !cur.is_empty() && !cur.contains('.')) {
                cur.push(c);
            } else if !cur.is_empty() {
                out.extend(cur.trim_end_matches('.').parse::<f64>().ok());
                cur.clear();
            }
        }
        out
    };
    let mut out = Vec::new();
    if let Some(i) = p.find("BONUS") {
        let rest = &p[i + 5..];
        // `a:b` straight after the word.
        let ratio = rest.split_once(':').filter(|(a, _)| a.len() < 12).and_then(|(a, b)| Some((*numbers(a).last()?, *numbers(b).first()?)));
        if let Some((a, b)) = ratio.filter(|&(a, b)| a > 0.0 && b > 0.0) {
            out.push(b / (a + b));
        }
    }
    if let Some(i) = ["SPLT", "SPLIT", "SUB-DIV", "SUBDIV", "CONSOL", "CNSLDATN"].iter().filter_map(|k| p.find(k)).min() {
        let rest = &p[i..];
        let from = ["FRM", "FROM"].iter().filter_map(|k| rest.find(k)).min();
        // The ` TO ` after the `FROM`: a purpose may say `TO` before it (`PURSUANT TO … FRM RS 10 TO RE 1`).
        let to = from.and_then(|f| rest[f..].find(" TO ").map(|t| f + t));
        if let (Some(from), Some(to)) = (from, to) {
            let (old, new) = (numbers(&rest[from..to]).first().copied(), numbers(&rest[to..]).first().copied());
            if let (Some(old), Some(new)) = (old.filter(|v| *v > 0.0), new.filter(|v| *v > 0.0 && Some(*v) != old)) {
                out.push(new / old);
            }
        }
    }
    out.retain(|f| (0.001..=1000.0).contains(f));
    out
}

/// What the known actions add up to, to tell when they change.
fn known_signature(known: &HashMap<String, Vec<(i64, f64)>>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut keys: Vec<&String> = known.keys().collect();
    keys.sort();
    let mut h = std::hash::DefaultHasher::new();
    for k in keys {
        k.hash(&mut h);
        for (d, f) in &known[k] {
            d.hash(&mut h);
            f.to_bits().hash(&mut h);
        }
    }
    h.finish()
}

/// `listed` tickers by their average traded value over `sessions`, the most first.
fn by_turnover(sessions: &[Vec<Row>], listed: &HashSet<&str>) -> Vec<String> {
    let mut value: HashMap<&str, f64> = listed.iter().map(|t| (*t, 0.0)).collect();
    for rows in sessions {
        for row in pick(rows) {
            if let Some(v) = value.get_mut(row.symbol.as_str()) {
                *v += row.close as f64 / 100.0 * row.volume as f64;
            }
        }
    }
    let n = sessions.len().max(1) as f64;
    let mut list: Vec<(f64, &str)> = value.into_iter().map(|(t, v)| (v / n, t)).collect();
    list.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    list.into_iter().map(|(_, t)| t.to_string()).collect()
}

/// The rows kept, one a symbol (EQ before BE before BZ), busiest first.
fn pick(rows: &[Row]) -> Vec<&Row> {
    let mut best: HashMap<&str, &Row> = HashMap::new();
    let rank = |s: &str| SERIES.iter().position(|x| *x == s).unwrap_or(usize::MAX);
    for row in rows {
        match best.get(row.symbol.as_str()) {
            Some(b) if rank(&b.series) <= rank(&row.series) => {}
            _ => {
                best.insert(&row.symbol, row);
            }
        }
    }
    let mut out: Vec<&Row> = best.into_values().collect();
    // The busiest first, so of two rows of one ISIN the one most traded is the day's.
    out.sort_by(|a, b| b.volume.cmp(&a.volume).then_with(|| a.symbol.cmp(&b.symbol)));
    out
}

/// An exchange's ticker as a symbol here: NSE's `M&M` is `M_M_NS`, `BAJAJ-AUTO` `BAJAJ_AUTO_NS`.
fn symbol_of(ticker: &str, suffix: &str) -> Option<String> {
    let s: String = ticker.trim().to_ascii_uppercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let s = format!("{s}{suffix}");
    MarketRef::new(Venue::Index, &s).map(|_| s)
}

pub(crate) fn ticks_of(rows: &[(i64, [f64; 4], f64)]) -> anyhow::Result<TickCandles> {
    let text: Vec<([String; 4], String)> = rows
        .iter()
        .map(|(_, [o, h, l, c], v)| {
            let (o, c) = (*o, *c);
            let h = h.max(o).max(c);
            let l = l.min(o).min(c);
            ([o, h, l, c].map(|p| format!("{p:.2}")), format!("{:.0}", v.max(0.0)))
        })
        .collect();
    let raw: Vec<RawCandle<'_>> = rows
        .iter()
        .zip(&text)
        .map(|((t, _, _), ([open, high, low, close], volume))| RawCandle { open_time: *t, open, high, low, close, volume, quote_volume: None, taker_buy_volume: None, trades: None })
        .collect();
    Ok(TickCandles::from_raw(Interval::D1, &raw)?)
}

/// Days folded to `interval` (1d, 1w, 1M) from `start` to `end`: the first
/// `limit` when `start` is given, else the last.
fn slice(days: &TickCandles, interval: Interval, start: Option<i64>, end: Option<i64>, limit: usize) -> Vec<Candle> {
    let folded = match interval {
        Interval::D1 => days.to_candles(),
        Interval::W1 | Interval::Mo1 => days.aggregate(interval).to_candles(),
        _ => return Vec::new(),
    };
    let from = start.map_or(0, |s| folded.partition_point(|c| c.open_time < s));
    let to = end.map_or(folded.len(), |e| folded.partition_point(|c| c.open_time <= e)).max(from);
    let range = &folded[from..to];
    let cut = range.len().saturating_sub(limit);
    if start.is_some() { range[..range.len() - cut].to_vec() } else { range[cut..].to_vec() }
}

fn load(dir: &DataDir, market: &MarketRef) -> TickCandles {
    let parts: Vec<TickCandles> = dir.periods(market, Interval::D1).unwrap_or_default().into_iter().filter_map(|year| dir.read(market, Interval::D1, year).ok().flatten()).collect();
    TickCandles::merge(&parts).ok().flatten().unwrap_or_else(|| TickCandles::empty(Interval::D1))
}

/// The days to have by `now`, oldest first: every day from `first` whose file
/// is published by now. Weekends too: NSE has opened on some (budget days,
/// Diwali's Muhurat session); a day with no file is asked for once.
fn due_days(first: i64, now: i64) -> Vec<i64> {
    let last = (now - PUBLISHED).div_euclid(DAY);
    (first..=last).collect()
}

/// Where an exchange keeps a day's file: the layout of its time first, the other after.
fn urls(exch: Exch, day: i64) -> Vec<String> {
    let (y, m, d) = civil_from_days(day);
    let mon = MONTHS[(m - 1) as usize];
    if exch == Exch::NseIndex {
        return vec![format!("https://nsearchives.nseindia.com/content/indices/ind_close_all_{d:02}{m:02}{y:04}.csv")];
    }
    let (udiff, old) = match exch {
        Exch::Nse => (
            format!("https://nsearchives.nseindia.com/content/cm/BhavCopy_NSE_CM_0_0_0_{y:04}{m:02}{d:02}_F_0000.csv.zip"),
            format!("https://nsearchives.nseindia.com/content/historical/EQUITIES/{y}/{mon}/cm{d:02}{mon}{y}bhav.csv.zip"),
        ),
        Exch::Bse | Exch::NseIndex => (
            format!("https://www.bseindia.com/download/BhavCopy/Equity/BhavCopy_BSE_CM_0_0_0_{y:04}{m:02}{d:02}_F_0000.CSV"),
            format!("https://www.bseindia.com/download/BhavCopy/Equity/EQ_ISINCODE_{d:02}{m:02}{:02}.zip", y % 100),
        ),
    };
    let (a, b, c) = UDIFF_FROM;
    let weekend = (day + 3).rem_euclid(7) >= 5;
    let mut out = if day >= days_from_civil(a, b, c) { vec![udiff, old] } else { vec![old, udiff] };
    // A weekend is most likely no trading day: asked once, in its own layout.
    if weekend {
        out.truncate(1);
    }
    out
}

/// The files of `ext` in `dir` beyond the newest `keep` (by name: a compact day sorts as time) removed.
fn prune_oldest(dir: &Path, ext: &str, keep: usize) {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().filter_map(Result::ok).map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == ext)).collect();
    files.sort();
    for old in &files[..files.len().saturating_sub(keep)] {
        let _ = std::fs::remove_file(old);
    }
}

/// `text` written to `path` by way of a temporary file beside it, its folder made: a reader, or the next
/// start, finds it whole or not at all.
fn write_whole(path: &Path, text: &str) -> anyhow::Result<()> {
    std::fs::create_dir_all(path.parent().ok_or_else(|| anyhow!("{} has no folder", path.display()))?)?;
    let tmp = path.with_file_name(format!(".{}.tmp", path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// What an exchange's answer for a day's address is.
#[derive(Debug, PartialEq)]
enum Answer {
    /// The day's file, with equities in it.
    Day,
    /// A page in place of the file, or a file with no equities: no day at this address.
    NoDay(String),
    /// A file that did not read (a zip cut short, a layout not known): asked for again, never taken as no day.
    Unread(String),
}

fn answer_of(bytes: &[u8], exch: Exch) -> Answer {
    match text_of(bytes).and_then(|t| parse(&t, exch)) {
        Ok(rows) if !rows.is_empty() => Answer::Day,
        Ok(_) => Answer::NoDay("no equities in the file".into()),
        Err(e) if is_page(bytes) => Answer::NoDay(format!("{e:#}")),
        Err(e) => Answer::Unread(format!("{e:#}")),
    }
}

/// Whether an answer is a page (an exchange's error page served with a 200), not a file.
fn is_page(bytes: &[u8]) -> bool {
    !bytes.starts_with(b"PK") && bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'<')
}

/// A day's file as text: the CSV itself, or the one in a zip.
fn text_of(bytes: &[u8]) -> anyhow::Result<String> {
    if is_page(bytes) {
        bail!("an HTML page, not a bhavcopy");
    }
    if !bytes.starts_with(b"PK") {
        return Ok(String::from_utf8_lossy(bytes).into_owned());
    }
    unzip(bytes)
}

/// The CSVs in a zip whose names start with one of `prefixes`, lower-cased name and text.
fn unzip_members(bytes: &[u8], prefixes: &[&str]) -> anyhow::Result<Vec<(String, String)>> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;
    let mut out = Vec::new();
    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        let name = file.name().unwrap_or_default().to_ascii_lowercase();
        let base = name.rsplit('/').next().unwrap_or(&name).to_string();
        if base.ends_with(".csv") && prefixes.iter().any(|p| base.starts_with(p)) {
            out.push((base, read_member(&mut file)?));
        }
    }
    Ok(out)
}

/// A date as NSE's PR files write it: `26/07/2024`, `2024-07-26` or `26-JUL-2024`.
fn parse_any_day(s: &str) -> Option<i64> {
    const MONTHS: [&str; 12] = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];
    let s = s.trim();
    if let Some(d) = parse_day(s) {
        return Some(d);
    }
    let p: Vec<&str> = s.split(['/', '-', ' ']).collect();
    let [d, m, y] = p.as_slice() else { return None };
    let d: u32 = d.parse().ok()?;
    let m: u32 = m.parse().ok().or_else(|| MONTHS.iter().position(|x| x.eq_ignore_ascii_case(m)).map(|i| i as u32 + 1))?;
    let y: i64 = y.parse().ok()?;
    ((1..=12).contains(&m) && (1..=31).contains(&d) && y > 1990).then(|| days_from_civil(y, m, d))
}

/// NSE's corporate actions (`bc` of a PR zip): SERIES, SYMBOL, SECURITY, RECORD_DT,
/// BC_STRT_DT, BC_END_DT, EX_DT, ND_STRT_DT, ND_END_DT, PURPOSE. The security's name
/// and the purpose may hold bare commas, so the six dates are found as a run.
fn parse_bc(text: &str) -> Vec<(String, i64, String)> {
    let dateish = |f: &str| f.trim().is_empty() || parse_any_day(f).is_some();
    let mut out = Vec::new();
    for line in text.lines().skip(1) {
        let f: Vec<&str> = line.split(',').map(str::trim).collect();
        if f.len() < 10 || !SERIES.contains(&f[0]) {
            continue;
        }
        let Some(i) = (3..=f.len().saturating_sub(7)).find(|&i| f[i..i + 6].iter().all(|x| dateish(x)) && f[i..i + 6].iter().any(|x| !x.is_empty())) else { continue };
        let (Some(ex), purpose) = (parse_any_day(f[i + 3]), f[i + 6..].join(", ")) else { continue };
        let purpose = purpose.trim_matches([',', ' ']).to_string();
        if !purpose.is_empty() {
            out.push((f[1].to_string(), ex, purpose));
        }
    }
    out
}

/// NSE's daily announcements (`an` of a PR zip): a line each, `Company SYMBOL :
/// Subject SYMBOL : summary` (or the summary straight after the subject, from the
/// company's name on); a line that does not read so is left out.
fn parse_an(text: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for line in text.lines().skip(1) {
        let Some((head, rest)) = line.split_once(" : ") else { continue };
        let head = head.trim();
        let Some((company, symbol)) = head.rsplit_once(char::is_whitespace) else { continue };
        let (company, symbol) = (company.trim(), symbol.trim());
        if symbol.is_empty() || !symbol.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b"&-_".contains(&b)) {
            continue;
        }
        let rest = rest.trim();
        let (subject, summary) = if let Some((s, t)) = rest.split_once(&format!(" {symbol} : ")) {
            (s.trim(), t.trim())
        } else if let Some(i) = (!company.is_empty()).then(|| rest.to_ascii_lowercase().find(&company.to_ascii_lowercase())).flatten().filter(|&i| i > 0) {
            (rest[..i].trim(), rest[i..].trim())
        } else {
            (rest, "")
        };
        if !subject.is_empty() {
            out.push((symbol.to_string(), subject.to_string(), summary.to_string()));
        }
    }
    out
}

/// A bulk or block deal as NSE lists it.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Deal {
    /// Days since the epoch.
    pub day: i64,
    pub symbol: String,
    pub client: String,
    pub buy: bool,
    pub qty: f64,
    pub price: f64,
    /// `bulk` or `block`.
    pub kind: &'static str,
}

/// NSE's bulk.csv or block.csv: Date, Symbol, Security Name, Client Name, Buy/Sell,
/// Quantity Traded, Trade Price / Wght. Avg. Price — read by the header's names.
fn parse_deals(text: &str, kind: &'static str) -> Vec<Deal> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let Some(head) = lines.next() else { return Vec::new() };
    let header: Vec<String> = split(head).into_iter().map(|h| h.trim().trim_start_matches('\u{feff}').to_ascii_uppercase()).collect();
    let col = |n: &str| header.iter().position(|h| h.contains(n));
    let (Some(date), Some(symbol), Some(client), Some(side), Some(qty), Some(price)) = (col("DATE"), col("SYMBOL"), col("CLIENT"), col("BUY"), col("QUANTITY"), col("PRICE")) else { return Vec::new() };
    lines
        .filter_map(|line| {
            let f = split(line);
            let get = |i: usize| f.get(i).map(|s| s.trim()).unwrap_or("");
            Some(Deal {
                day: parse_any_day(get(date))?,
                symbol: get(symbol).to_string(),
                client: get(client).to_string(),
                buy: get(side).eq_ignore_ascii_case("buy"),
                qty: get(qty).replace(',', "").parse().ok()?,
                price: get(price).replace(',', "").parse().ok()?,
                kind,
            })
        })
        .collect()
}

/// NSE's board meetings (`bm` of a PR zip): `Company SYMBOL : 15-DEC-2026 : Purpose`, a line each.
fn parse_bm(text: &str) -> Vec<(String, i64, String)> {
    let mut out = Vec::new();
    for line in text.lines().skip(1) {
        let parts: Vec<&str> = line.splitn(3, " : ").collect();
        let [head, date, purpose] = parts.as_slice() else { continue };
        let Some(symbol) = head.trim().rsplit(char::is_whitespace).next().filter(|s| !s.is_empty()) else { continue };
        let Some(day) = parse_any_day(date) else { continue };
        out.push((symbol.to_string(), day, purpose.trim().to_string()));
    }
    out
}

/// The results board meetings of `bm` files named by the day NSE listed them
/// (`20241031.txt`), by ticker, each ticker's in the order listed.
fn results_meetings(files: &[PathBuf]) -> HashMap<String, Vec<ResultsMeeting>> {
    let mut out: HashMap<String, Vec<ResultsMeeting>> = HashMap::new();
    for f in files {
        let Some(listed) = f.file_stem().and_then(|s| s.to_str()).and_then(parse_compact) else { continue };
        let Ok(text) = std::fs::read_to_string(f) else { continue };
        for (ticker, day, purpose) in parse_bm(&text) {
            if !purpose.to_ascii_lowercase().contains("result") {
                continue;
            }
            let cut = (0..=purpose.len().min(400)).rev().find(|&i| purpose.is_char_boundary(i)).unwrap_or(0);
            out.entry(ticker).or_default().push(ResultsMeeting { listed, day, purpose: purpose[..cut].to_string() });
        }
    }
    for list in out.values_mut() {
        list.sort_by_key(|m| (m.listed, m.day));
        list.dedup();
    }
    out
}

/// NSE's `mcap` file of a PR zip: each equity's issue size (shares), by its header's names.
fn parse_mcap(text: &str) -> HashMap<String, f64> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let Some(head) = lines.next() else { return HashMap::new() };
    let header: Vec<String> = split(head).into_iter().map(|h| h.trim().trim_start_matches('\u{feff}').to_ascii_uppercase()).collect();
    let col = |n: &str| header.iter().position(|h| h.contains(n));
    let (Some(symbol), Some(issue)) = (col("SYMBOL"), col("ISSUE")) else { return HashMap::new() };
    let series = col("SERIES");
    let mut out = HashMap::new();
    for line in lines {
        let f = split(line);
        let get = |i: usize| f.get(i).map(|s| s.trim()).unwrap_or("");
        if series.is_some_and(|s| !SERIES.contains(&get(s))) {
            continue;
        }
        if let Ok(n) = get(issue).replace(',', "").parse::<f64>() {
            if n > 0.0 {
                out.entry(get(symbol).to_string()).or_insert(n);
            }
        }
    }
    out
}

/// A zip member unpacked, at most `UNZIPPED_MOST` bytes (a day's file is a few MB: more is
/// no bhavcopy, nor memory to spend), as text: a byte that is no UTF-8 (a Latin-1 name in
/// BSE's file) is replaced, not the whole file refused.
fn read_member(file: &mut impl Read) -> anyhow::Result<String> {
    let mut raw = Vec::new();
    file.take(UNZIPPED_MOST + 1).read_to_end(&mut raw)?;
    if raw.len() as u64 > UNZIPPED_MOST {
        bail!("a file in the zip unpacks past {} MB", UNZIPPED_MOST >> 20);
    }
    Ok(String::from_utf8_lossy(&raw).into_owned())
}

/// The CSV in a zip.
fn unzip(bytes: &[u8]) -> anyhow::Result<String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;
    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        if file.name().is_ok_and(|n| n.to_ascii_lowercase().ends_with(".csv")) {
            return read_member(&mut file);
        }
    }
    bail!("no CSV in the zip")
}

/// The equities of a bhavcopy, either layout of either exchange, by its header's names.
fn parse(text: &str, exch: Exch) -> anyhow::Result<Vec<Row>> {
    if exch == Exch::NseIndex {
        return parse_indices(text);
    }
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header: Vec<String> = split(lines.next().ok_or_else(|| anyhow!("an empty bhavcopy"))?).into_iter().map(|h| h.trim().trim_start_matches('\u{feff}').to_string()).collect();
    let col = |names: &[&str]| header.iter().position(|h| names.iter().any(|n| h.eq_ignore_ascii_case(n)));
    let need = |names: &[&str]| col(names).ok_or_else(|| anyhow!("no {} column in the bhavcopy", names[0]));
    // The ticker, else (BSE's old file, or a row without one) the scrip code.
    let symbols: Vec<usize> = ["SYMBOL", "TckrSymb", "SC_CODE", "FinInstrmId"].iter().filter_map(|n| col(&[n])).collect();
    if symbols.is_empty() {
        bail!("no SYMBOL column in the bhavcopy");
    }
    let series = match exch {
        Exch::Nse => Some(need(&["SERIES", "SctySrs"])?),
        Exch::Bse | Exch::NseIndex => col(&["SctySrs", "SC_GROUP"]),
    };
    // BSE lists debt and preference shares too: its equities are `STK` (UDiFF) or type `Q` (old).
    let instrument = col(&["FinInstrmTp"]);
    let scrip_type = col(&["SC_TYPE"]);
    let open = need(&["OPEN", "OpnPric"])?;
    let high = need(&["HIGH", "HghPric"])?;
    let low = need(&["LOW", "LwPric"])?;
    let close = need(&["CLOSE", "ClsPric"])?;
    let prev = need(&["PREVCLOSE", "PrvsClsgPric"])?;
    let volume = need(&["TOTTRDQTY", "TtlTradgVol", "NO_OF_SHRS"])?;
    let isin = need(&["ISIN", "ISIN_CODE"])?;
    let name = col(&["FinInstrmNm", "SC_NAME"]);
    // BSE's scrip code: its own column in the old file, the instrument id in UDiFF.
    let code = match exch {
        Exch::Bse => col(&["SC_CODE", "FinInstrmId"]),
        _ => None,
    };
    let mut out = Vec::new();
    for line in lines {
        let f = split(line);
        let get = |i: usize| f.get(i).map(|s| s.trim()).unwrap_or("");
        let keep = match exch {
            Exch::Nse => series.is_some_and(|s| SERIES.contains(&get(s))),
            Exch::Bse => instrument.is_none_or(|i| get(i) == "STK") && scrip_type.is_none_or(|t| get(t) == "Q"),
            Exch::NseIndex => false,
        };
        let Some(symbol) = symbols.iter().map(|&i| get(i)).find(|s| !s.is_empty()) else { continue };
        if !keep {
            continue;
        }
        let (Some(o), Some(h), Some(l), Some(c)) = (paise(get(open)), paise(get(high)), paise(get(low)), paise(get(close))) else { continue };
        if o <= 0 || c <= 0 {
            continue;
        }
        out.push(Row {
            symbol: symbol.to_string(),
            isin: get(isin).to_string(),
            name: name.map(|i| get(i).to_string()).filter(|n| !n.is_empty()),
            series: series.map(|s| get(s).to_string()).unwrap_or_default(),
            open: o,
            high: h,
            low: l,
            close: c,
            prev: paise(get(prev)).unwrap_or(0),
            volume: get(volume).parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0).map_or(0, |v| v as u64),
            code: code.map(|i| get(i).to_string()).filter(|c| !c.is_empty()),
        });
    }
    Ok(out)
}

/// NSE's daily file of its indices: a row an index, by its header's names
/// ("Index Name", "Open Index Value", … "Closing Index Value", "Volume"). An
/// index has no corporate actions: no previous close is read. A value of "-"
/// (an index with no open) is its close.
fn parse_indices(text: &str) -> anyhow::Result<Vec<Row>> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header: Vec<String> = split(lines.next().ok_or_else(|| anyhow!("an empty index file"))?).into_iter().map(|h| h.trim().trim_start_matches('\u{feff}').to_ascii_lowercase()).collect();
    let col = |part: &str| header.iter().position(|h| h.contains(part));
    let name = col("name").ok_or_else(|| anyhow!("no Index Name column in the index file"))?;
    let close = col("clos").ok_or_else(|| anyhow!("no Closing Index Value column in the index file"))?;
    let (open, high, low, volume) = (col("open"), col("high"), col("low"), col("volume"));
    let mut out = Vec::new();
    for line in lines {
        let f = split(line);
        let get = |i: usize| f.get(i).map(|s| s.trim()).unwrap_or("");
        let index = get(name);
        let Some(c) = paise(get(close)).filter(|c| *c > 0) else { continue };
        if index.is_empty() {
            continue;
        }
        let or_close = |i: Option<usize>| i.and_then(|i| paise(get(i))).filter(|v| *v > 0).unwrap_or(c);
        let (o, h, l) = (or_close(open), or_close(high), or_close(low));
        out.push(Row {
            symbol: index.to_string(),
            isin: index.to_ascii_uppercase(),
            name: Some(index.to_string()),
            series: String::new(),
            open: o,
            high: h.max(o).max(c),
            low: l.min(o).min(c),
            close: c,
            prev: 0,
            code: None,
            volume: volume.map(get).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite() && *v >= 0.0).map_or(0, |v| v as u64),
        });
    }
    Ok(out)
}

/// NSE's full bhavcopy with delivery (`sec_bhavdata_full`): each equity's
/// delivered share of its volume (DELIV_PER) and shares delivered (DELIV_QTY), by symbol.
fn parse_delivery(text: &str) -> HashMap<String, (f64, f64)> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let Some(head) = lines.next() else { return HashMap::new() };
    let header: Vec<String> = split(head).into_iter().map(|h| h.trim().trim_start_matches('\u{feff}').to_ascii_uppercase()).collect();
    let col = |n: &str| header.iter().position(|h| h == n);
    let (Some(symbol), Some(series), Some(pct), Some(qty)) = (col("SYMBOL"), col("SERIES"), col("DELIV_PER"), col("DELIV_QTY")) else { return HashMap::new() };
    let mut out = HashMap::new();
    for line in lines {
        let f = split(line);
        let get = |i: usize| f.get(i).map(|s| s.trim()).unwrap_or("");
        if !SERIES.contains(&get(series)) {
            continue;
        }
        if let (Ok(p), Ok(q)) = (get(pct).parse::<f64>(), get(qty).parse::<f64>()) {
            out.entry(get(symbol).to_string()).or_insert((p, q));
        }
    }
    out
}

/// NSE's price band list (`sec_list.csv`): each equity's band by symbol, read by
/// its header's names (Symbol, Series, Band) so a moved column still reads.
fn parse_bands(text: &str) -> HashMap<String, String> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let Some(head) = lines.next() else { return HashMap::new() };
    let header: Vec<String> = split(head).into_iter().map(|h| h.trim().trim_start_matches('\u{feff}').to_ascii_uppercase()).collect();
    let col = |n: &str| header.iter().position(|h| h.contains(n));
    let (Some(symbol), Some(band)) = (col("SYMBOL"), col("BAND")) else { return HashMap::new() };
    let series = col("SERIES");
    let mut out = HashMap::new();
    for line in lines {
        let f = split(line);
        let get = |i: usize| f.get(i).map(|s| s.trim()).unwrap_or("");
        if series.is_some_and(|s| !SERIES.contains(&get(s))) {
            continue;
        }
        let b = get(band);
        if !get(symbol).is_empty() && !b.is_empty() {
            out.entry(get(symbol).to_string()).or_insert_with(|| b.to_string());
        }
    }
    out
}

/// A CSV line's fields, double quotes respected.
fn split(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut field)),
            _ => field.push(c),
        }
    }
    out.push(field);
    out
}

/// Rows as a day file `parse` reads back: NSE's UDiFF columns for stocks, the
/// index file's for indices (dhan_eod.rs's provisional days).
fn provisional_csv(rows: &[Row], exch: Exch) -> String {
    let field = |s: &str| if s.contains([',', '"']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() };
    let rs = |p: i64| format!("{:.2}", p as f64 / 100.0);
    let mut out = String::new();
    if exch == Exch::NseIndex {
        out.push_str("Index Name,Open Index Value,High Index Value,Low Index Value,Closing Index Value,Volume\n");
        for r in rows {
            out.push_str(&format!("{},{},{},{},{},{}\n", field(&r.symbol), rs(r.open), rs(r.high), rs(r.low), rs(r.close), r.volume));
        }
        return out;
    }
    out.push_str("TckrSymb,SctySrs,ISIN,FinInstrmNm,OpnPric,HghPric,LwPric,ClsPric,PrvsClsgPric,TtlTradgVol\n");
    for r in rows {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{}\n",
            field(&r.symbol),
            field(&r.series),
            field(&r.isin),
            field(r.name.as_deref().unwrap_or("")),
            rs(r.open),
            rs(r.high),
            rs(r.low),
            rs(r.close),
            rs(r.prev),
            r.volume
        ));
    }
    out
}

/// A price as paise: `1234.5` is 123450.
fn paise(s: &str) -> Option<i64> {
    let v: f64 = s.parse().ok()?;
    v.is_finite().then(|| (v * 100.0).round() as i64)
}

/// `20240708`.
fn compact(day: i64) -> String {
    let (y, m, d) = civil_from_days(day);
    format!("{y:04}{m:02}{d:02}")
}

fn parse_compact(s: &str) -> Option<i64> {
    if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(days_from_civil(s[..4].parse().ok()?, s[4..6].parse().ok()?, s[6..].parse().ok()?))
}

/// `2018-01-01`.
fn parse_day(s: &str) -> Option<i64> {
    let mut p = s.trim().split('-');
    let (y, m, d) = (p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?);
    (p.next().is_none() && (1..=12).contains(&m) && (1..=31).contains(&d)).then(|| days_from_civil(y, m, d))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// NSE's file of `day` (an old-layout CSV's text) kept, and the stocks built.
    pub(crate) fn keep_day(b: &Bhavcopy, day: i64, text: &str) {
        let path = b.day_path(day, "zip");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, zip_of("cm.csv", text)).unwrap();
        b.drop_provisional(day);
        *b.listing.write().unwrap() = b.rebuild().unwrap();
        b.bars.lock().unwrap().clear();
    }

    /// The stocks built from what is kept.
    pub(crate) fn build(b: &Bhavcopy) {
        *b.listing.write().unwrap() = b.rebuild().unwrap();
    }

    /// A day's file (a CSV's text) kept, nothing built.
    pub(crate) fn put_day(b: &Bhavcopy, day: i64, text: &str) {
        let path = b.day_path(day, "csv");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
    }

    /// Corporate actions known from a PR file of `day` (rows of ticker, ex-date `YYYY-MM-DD`, purpose).
    pub(crate) fn put_actions(b: &Bhavcopy, day: i64, rows: &[(&str, &str, &str)]) {
        let dir = b.pr_dir().join("2026");
        std::fs::create_dir_all(&dir).unwrap();
        let text: String = rows.iter().map(|(t, ex, purpose)| format!("EQ,{t},{t} LTD,{ex},,,{ex},,,{purpose}\n")).collect();
        std::fs::write(dir.join(format!("{}.csv", compact(day))), format!("SERIES,SYMBOL,SECURITY,RECORD_DT,BC_STRT_DT,BC_END_DT,EX_DT,ND_STRT_DT,ND_END_DT,PURPOSE\n{text}")).unwrap();
        b.load_actions();
    }

    /// As `fetch` keeps NSE's file of a day, then the pass's build.
    pub(crate) async fn keep_official(b: &Arc<Bhavcopy>, day: i64, text: &str) {
        let path = b.day_path(day, "zip");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, zip_of("cm.csv", text)).unwrap();
        assert!(b.drop_provisional(day), "a provisional day was there");
        b.rebuild_now().await.unwrap();
    }

    const OLD: &str = "SYMBOL,SERIES,OPEN,HIGH,LOW,CLOSE,LAST,PREVCLOSE,TOTTRDQTY,TOTTRDVAL,TIMESTAMP,TOTALTRADES,ISIN,\n\
        RELIANCE,EQ,920.5,930,915.25,925.1,925,918.4,1234567,1140000000,01-JAN-2018,45000,INE002A01018,\n\
        RELIANCE,BL,921,921,921,921,921,918.4,1000,921000,01-JAN-2018,1,INE002A01018,\n\
        M&M,EQ,700,710,690,705,705,698,50000,35000000,01-JAN-2018,3000,INE101A01026,\n\
        GSEC,GB,100,100,100,100,100,100,10,1000,01-JAN-2018,1,IN0020170026,\n";

    const UDIFF: &str = "TradDt,BizDt,Sgmt,Src,FinInstrmTp,FinInstrmId,ISIN,TckrSymb,SctySrs,XpryDt,FininstrmActlXpryDt,StrkPric,OptnTp,FinInstrmNm,OpnPric,HghPric,LwPric,ClsPric,LastPric,PrvsClsgPric,UndrlygPric,SttlmPric,OpnIntrst,ChngInOpnIntrst,TtlTradgVol,TtlTrfVal,TtlNbOfTxsExctd,SsnId,NewBrdLotQty,Rmks,Rsvd1,Rsvd2,Rsvd3,Rsvd4\n\
        2024-07-08,2024-07-08,CM,NSE,STK,2885,INE002A01018,RELIANCE,EQ,,,,,\"RELIANCE INDUSTRIES LTD\",3200.00,3215.50,3180.00,3190.25,3190.00,3195.10,,3190.25,,,4567890,14560000000.00,150000,F1,1,,,,,\n\
        2024-07-08,2024-07-08,CM,NSE,STK,999,INE000X01011,TINY,BE,,,,,\"TINY, LTD\",5.00,5.10,4.90,5.05,5.05,5.00,,5.05,,,1000,5050.00,10,F1,1,,,,,\n";

    #[test]
    fn both_layouts_read_by_their_headers() {
        let old = parse(OLD, Exch::Nse).unwrap();
        assert_eq!(old.len(), 2, "EQ only, neither a block deal nor a bond");
        assert_eq!(old[0], Row { symbol: "RELIANCE".into(), isin: "INE002A01018".into(), name: None, series: "EQ".into(), open: 92050, high: 93000, low: 91525, close: 92510, prev: 91840, volume: 1_234_567, code: None });
        assert_eq!(old[1].symbol, "M&M");
        let new = parse(UDIFF, Exch::Nse).unwrap();
        assert_eq!(new.len(), 2);
        assert_eq!(new[0].name.as_deref(), Some("RELIANCE INDUSTRIES LTD"));
        assert_eq!((new[0].close, new[0].prev, new[0].volume), (319_025, 319_510, 4_567_890));
        assert_eq!((new[1].name.as_deref(), new[1].series.as_str()), (Some("TINY, LTD"), "BE"), "a quoted comma is no new field");
        assert!(parse("DATE,PRICE\n1,2\n", Exch::Nse).is_err());
    }

    #[test]
    fn urls_follow_the_layout_of_their_day() {
        let monday = days_from_civil(2024, 7, 8);
        assert_eq!(urls(Exch::Nse, monday)[0], "https://nsearchives.nseindia.com/content/cm/BhavCopy_NSE_CM_0_0_0_20240708_F_0000.csv.zip");
        assert_eq!(urls(Exch::Nse, monday - 3)[0], "https://nsearchives.nseindia.com/content/historical/EQUITIES/2024/JUL/cm05JUL2024bhav.csv.zip");
        assert_eq!(urls(Exch::Nse, monday - 3).len(), 2, "a weekday is asked both ways");
        assert_eq!(urls(Exch::Nse, monday - 1).len(), 1, "a Sunday once");
        assert_eq!(compact(monday), "20240708");
        assert_eq!(parse_compact("20240708"), Some(monday));
        assert_eq!(parse_day("2018-01-01"), Some(days_from_civil(2018, 1, 1)));
        assert_eq!(parse_day("2018-13-01"), None);
    }

    #[test]
    fn a_day_is_due_once_published() {
        let day = days_from_civil(2026, 12, 11);
        assert_eq!(due_days(day - 5, day * DAY + PUBLISHED - 1).last(), Some(&(day - 1)), "not before 19:00 in Mumbai");
        assert_eq!(due_days(day, day * DAY + PUBLISHED).last(), Some(&day));
    }

    #[test]
    fn symbols_are_safe() {
        assert_eq!(symbol_of("M&M", "_NS").as_deref(), Some("M_M_NS"));
        assert_eq!(symbol_of("BAJAJ-AUTO", "_NS").as_deref(), Some("BAJAJ_AUTO_NS"));
        assert_eq!(symbol_of("3MINDIA", "_NS").as_deref(), Some("3MINDIA_NS"));
    }

    #[test]
    fn rounding_is_no_corporate_action() {
        assert_eq!(factor(100_000, 100_005), None, "a tick");
        assert_eq!(factor(300, 305), None, "a tick on a three-rupee stock");
        assert_eq!(factor(200_000, 100_000), Some(0.5), "a split in two");
        assert_eq!(factor(0, 100), None);
    }

    fn row(symbol: &str, isin: &str, close: i64, prev: i64) -> Row {
        Row { symbol: symbol.into(), isin: isin.into(), name: None, series: "EQ".into(), open: close, high: close, low: close, close, prev, volume: 100, code: None }
    }

    #[test]
    fn the_most_traded_come_first() {
        let mut big = row("BIG", "INE0000000B1", 1_000, 0);
        big.volume = 1_000;
        let mut busy = row("BUSY", "INE0000000C1", 100, 0);
        busy.volume = 50_000;
        let mut gone = row("GONE", "INE0000000D1", 100_000, 0);
        gone.volume = 1_000_000;
        let mut once = row("ONCE", "INE0000000E1", 10_000, 0);
        once.volume = 1_500;
        let sessions = vec![vec![big.clone(), busy.clone(), gone, once], vec![big, busy]];
        let listed: HashSet<&str> = ["BIG", "BUSY", "ONCE", "QUIET"].into_iter().collect();
        // BUSY 50,000 a day, BIG 10,000, ONCE 150,000 over two sessions is 75,000; GONE is not listed.
        assert_eq!(by_turnover(&sessions, &listed), ["ONCE", "BUSY", "BIG", "QUIET"]);
    }

    #[test]
    fn companies_that_stopped_trading_are_read_off_the_kept_days() {
        let root = std::env::temp_dir().join(format!("stonky-gone-{}-{}", std::process::id(), now_ms()));
        let b = Bhavcopy::open(&root, Exch::Nse, "2020-01-01").unwrap();
        let day = days_from_civil(2020, 1, 1);
        for i in 0..60 {
            let mut rows = vec![("STAYS", "INE000A01011", 100.0, 100.0)];
            // Split 1 for 2 on its tenth day; gone after the twentieth. A fund gone too.
            if i < 20 {
                rows.push(("LEFT", "INE000B01011", if i < 10 { 200.0 } else { 90.0 }, if i <= 10 { 200.0 / if i == 10 { 2.0 } else { 1.0 } } else { 90.0 }));
                rows.push(("SOMEETF", "INF000C01011", 10.0, 10.0));
            }
            let (y, m, d) = civil_from_days(day + i);
            let head = "SYMBOL,SERIES,OPEN,HIGH,LOW,CLOSE,LAST,PREVCLOSE,TOTTRDQTY,TOTTRDVAL,TIMESTAMP,TOTALTRADES,ISIN,\n";
            let line = |(symbol, isin, close, prev): &(&str, &str, f64, f64)| format!("{symbol},EQ,{close},{close},{close},{close},{close},{prev},1000,1000,{d:02}-{}-{y},10,{isin},\n", MONTHS[m as usize - 1]);
            keep_day(&b, day + i, &rows.iter().map(line).fold(head.to_string(), |a, l| a + &l));
        }
        let gone = b.gone(&AtomicBool::new(false));
        assert_eq!(gone.iter().map(|g| (g.0.as_str(), g.1.len())).collect::<Vec<_>>(), [("LEFT", 20)]);
        assert_eq!([gone[0].1[0].close, gone[0].1[19].close, gone[0].1[0].volume], [100.0, 90.0, 2000.0]);
        assert!(b.gone(&AtomicBool::new(true)).is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn chains_follow_renames_and_splits() {
        let mut c = Chains::default();
        c.add_day(1, &[row("OLDNAME", "INE1", 1000, 990)]);
        // Renamed: the ISIN is the same.
        c.add_day(2, &[row("NEWNAME", "INE1", 1010, 1000)]);
        // Split in two with a new ISIN: the symbol is the same, NSE's previous close halved.
        c.add_day(3, &[row("NEWNAME", "INE2", 520, 505)]);
        let k = c.key_on("NEWNAME", "INE2", 3).unwrap();
        assert_eq!(c.key_on("OLDNAME", "INE1", 1), Some(k));
        assert_eq!(c.key_on("NEWNAME", "INE1", 2), Some(k));
        assert_eq!(c.factor_after(k, 2), 0.5);
        assert_eq!(c.factor_after(k, 3), 1.0);
        let listed = c.listed(3, "_NS");
        assert_eq!(listed.len(), 1);
        assert_eq!((listed[&k].symbol.as_str(), listed[&k].last, listed[&k].prev), ("NEWNAME_NS", 5.2, Some(5.05)));
        // A symbol given to another company long after: a stock of its own.
        c.add_day(200, &[row("NEWNAME", "INE9", 50, 0)]);
        assert_ne!(c.key_on("NEWNAME", "INE9", 200), Some(k));
        assert_eq!(c.listed(200, "_NS").len(), 1, "the old one is no longer traded");
    }

    const BSE_OLD: &str = "SC_CODE,SC_NAME,SC_GROUP,SC_TYPE,OPEN,HIGH,LOW,CLOSE,LAST,PREVCLOSE,NO_TRADES,NO_OF_SHRS,NET_TURNOV,TDCLOINDI,ISIN_CODE,TRADING_DATE,FILLER2,FILLER3\n\
        500325,RELIANCE INDS.  ,A ,Q,920.00,931.00,915.00,925.50,925.00,918.00,9000,345678,320000000.00,,INE002A01018,01-Jan-18,,\n\
        950001,SOME BOND ,F ,D,100,100,100,100,100,100,1,10,1000,,INE999Z01010,01-Jan-18,,\n";

    const BSE_UDIFF: &str = "TradDt,BizDt,Sgmt,Src,FinInstrmTp,FinInstrmId,ISIN,TckrSymb,SctySrs,XpryDt,FininstrmActlXpryDt,StrkPric,OptnTp,FinInstrmNm,OpnPric,HghPric,LwPric,ClsPric,LastPric,PrvsClsgPric,UndrlygPric,SttlmPric,OpnIntrst,ChngInOpnIntrst,TtlTradgVol,TtlTrfVal,TtlNbOfTxsExctd,SsnId,NewBrdLotQty,Rmks,Rsvd1,Rsvd2,Rsvd3,Rsvd4\n\
        2024-07-08,2024-07-08,CM,BSE,STK,500325,INE002A01018,RELIANCE,A,,,,,RELIANCE INDUSTRIES LTD.,3201.00,3214.00,3181.00,3189.90,3189.90,3194.00,,,,,123456,393000000.00,9000,F1,1,,,,,\n\
        2024-07-08,2024-07-08,CM,BSE,STK,543999,INE111A01011,,X,,,,,NO TICKER LTD,10,10,10,10,10,10,,,,,5,50,1,F1,1,,,,,\n";

    #[test]
    fn bse_files_read_both_layouts() {
        let old = parse(BSE_OLD, Exch::Bse).unwrap();
        assert_eq!(old.len(), 1, "equities only");
        assert_eq!((old[0].symbol.as_str(), old[0].isin.as_str(), old[0].name.as_deref(), old[0].close, old[0].volume), ("500325", "INE002A01018", Some("RELIANCE INDS."), 92_550, 345_678), "the scrip code where there is no ticker");
        assert_eq!(old[0].code.as_deref(), Some("500325"));
        let new = parse(BSE_UDIFF, Exch::Bse).unwrap();
        assert_eq!(new.iter().map(|r| r.symbol.as_str()).collect::<Vec<_>>(), ["RELIANCE", "543999"], "a row with no ticker goes by its scrip code");
        assert!(text_of(b"<html>blocked</html>").is_err(), "a page is no bhavcopy");
        assert_eq!(text_of(BSE_UDIFF.as_bytes()).unwrap(), BSE_UDIFF, "BSE's UDiFF file is a plain CSV");
        let monday = days_from_civil(2024, 7, 8);
        assert_eq!(urls(Exch::Bse, monday)[0], "https://www.bseindia.com/download/BhavCopy/Equity/BhavCopy_BSE_CM_0_0_0_20240708_F_0000.CSV");
        assert_eq!(urls(Exch::Bse, monday - 3)[0], "https://www.bseindia.com/download/BhavCopy/Equity/EQ_ISINCODE_050724.zip");
        // The old file's scrip code and the new one's ticker are one stock, by ISIN: named by the ticker.
        let mut c = Chains::default();
        c.add_day(monday - 3, &old);
        c.add_day(monday, &new);
        let listed = c.listed(monday, Exch::Bse.suffix());
        let reliance = listed.values().find(|s| s.isin == "INE002A01018").unwrap();
        assert_eq!(reliance.symbol, "RELIANCE_BO");
        assert_eq!(c.key_on("500325", "INE002A01018", monday - 3), c.key_on("RELIANCE", "INE002A01018", monday));
    }

    #[test]
    fn one_isin_under_two_codes_is_one_bar_a_day() {
        let mut c = Chains::default();
        let mut busy = row("500001", "INE1", 1000, 990);
        busy.volume = 900;
        c.add_day(1, &[row("890001", "INE1", 1005, 990), busy.clone()]);
        let k = c.key_on("500001", "INE1", 1).unwrap();
        assert_eq!(c.key_on("890001", "INE1", 1), None, "the quieter row of the same stock is left out");
        assert_eq!(c.chains[k].last_close, 1000, "the busier row is the day");
        c.add_day(2, &[row("890001", "INE1", 1012, 1000), row("500001", "INE1", 1010, 1000)]);
        assert!(c.chains[k].events.is_empty(), "no split read into the second row");
    }

    #[test]
    fn groups_index_their_stocks_alike() {
        assert_eq!(group_symbol("sector", "Oil, Gas & Consumable Fuels"), "SEC_OIL_GAS_CONSUMABLE_FUELS_SX");
        assert_eq!(group_symbol("theme", "Shipbuilding & Maritime"), "TH_SHIPBUILDING_MARITIME_SX");
        assert_eq!(group_symbol("industry", "Refineries & Marketing"), "IND_REFINERIES_MARKETING_SX");
        let mut g = GroupIndices::default();
        for k in 0..4 {
            g.member.insert(k, vec!["SEC_X_SX".into()]);
        }
        let bar = |day, close| screens::Bar { day, open: close, high: close, low: close, close, volume: 1.0 };
        g.add_day(0, &[(0, bar(0, 100.0)), (1, bar(0, 100.0)), (2, bar(0, 100.0)), (3, bar(0, 100.0))]);
        // Up 10%, 0, 0 and a bad print of +300% taken as +25%: the index moves their average.
        g.add_day(1, &[(0, bar(1, 110.0)), (1, bar(1, 100.0)), (2, bar(1, 100.0)), (3, bar(1, 400.0))]);
        let year = g.take_year();
        let rows = &year["SEC_X_SX"];
        assert_eq!(rows.len(), 1, "the first day only sets each stock's close");
        assert!((rows[0].1[3] - 1000.0 * (1.0 + 0.35 / 4.0)).abs() < 1e-9);
    }

    #[test]
    fn pr_files_read() {
        let bc = "SERIES,SYMBOL,SECURITY,RECORD_DT,BC_STRT_DT,BC_END_DT,EX_DT,ND_STRT_DT,ND_END_DT,PURPOSE\nEQ,XYZ,X, Y AND Z LTD,26/07/2024, , ,26/07/2024, , ,DIV - RS 3, SPL DIV\nEQ,ABC,ABC LTD,, , ,05-SEP-2024, , ,BONUS 1:1\nN1,BOND,SOME BOND,01/01/2024, , ,01/01/2024, , ,INTEREST PAYMENT\n";
        let got = parse_bc(bc);
        assert_eq!(got, [("XYZ".to_string(), days_from_civil(2024, 7, 26), "DIV - RS 3, SPL DIV".to_string()), ("ABC".to_string(), days_from_civil(2024, 9, 5), "BONUS 1:1".to_string())]);
        let mcap = parse_mcap("Trade Date,Symbol,Series,Security Name,Category,Last Trade Date,Face Value(Rs.),Issue Size,Close Price,Market Cap(Rs.)\n13-Dec-2026,RELIANCE,EQ,Reliance Industries,Listed,13-Dec-2026,10,13532472634,1300,17592214424200\n");
        assert_eq!(mcap.get("RELIANCE"), Some(&13532472634.0));
        // As NSE's own files of 11 Dec 2026 have them: ISO dates, blank fields, padded figures.
        let real = "SERIES,SYMBOL,SECURITY,RECORD_DT,BC_STRT_DT,BC_END_DT,EX_DT,ND_STRT_DT,ND_END_DT,PURPOSE\nN1,1003SCL31P,Sammaan Capital Limited,2026-12-11,,,2026-12-11,,,INTEREST PAYMENT\nEQ,BOSCHLTD,Bosch Limited,2026-12-23,,,2026-12-23,,,FVSPLT FRM RS 10 TO RS 2\nEQ,HINDWAREAP,Hindware Hme Inovaton Ltd,2026-12-11,,,,,,MERGER/DEMERGER\n";
        assert_eq!(parse_bc(real), [("BOSCHLTD".to_string(), days_from_civil(2026, 12, 23), "FVSPLT FRM RS 10 TO RS 2".to_string())], "a bond, and a merger with no ex-date, left out");
        let real = "Trade Date,Symbol,Series,Security Name,Category,Last Trade Date,Face Value(Rs.),Issue Size,Close Price/Paid up value(Rs.),Market Cap(Rs.)              \n11 DEC 2026,20MICRONS,EQ,20 MICRONS LTD           ,Listed    ,11 DEC 2026,               5.00,          35286502,            172.70,     6094331760.40 \n";
        assert_eq!(parse_mcap(real).get("20MICRONS"), Some(&35286502.0));
    }

    #[test]
    fn announcements_read() {
        let an = "COMPANY NAME    SYMBOL    : ANNOUNCEMENTS\nIFCI Limited IFCI : Copy of Newspaper Publication IFCI : IFCI Limited has informed the Exchange about Copy of Newspaper Publication\nPNC Infratech Limited PNCINFRA : Analyst/Investor Meet Para A-XBRL PNC Infratech Limited has informed the Exchange about Schedule of Analysts Meet\nMajesco Limited    MAJESCO : Updates MAJESCO : Majesco Limited has informed the Exchange regarding a merger.\nno separator here\n";
        let got = parse_an(an);
        assert_eq!(got.len(), 3);
        assert_eq!(got[0], ("IFCI".to_string(), "Copy of Newspaper Publication".to_string(), "IFCI Limited has informed the Exchange about Copy of Newspaper Publication".to_string()));
        assert_eq!((got[1].0.as_str(), got[1].1.as_str()), ("PNCINFRA", "Analyst/Investor Meet Para A-XBRL"));
        assert!(got[1].2.starts_with("PNC Infratech Limited has informed"));
        assert_eq!((got[2].0.as_str(), got[2].1.as_str()), ("MAJESCO", "Updates"), "the older files' wide spacing");

        // Filed by company before any stock is listed (a first backfill's PR zips come before its first build).
        let root = std::env::temp_dir().join(format!("tradoor-bhav-an-{}-{}", std::process::id(), now_ms()));
        let b = Bhavcopy::open(&root, Exch::Nse, "2018-01-01").unwrap();
        b.file_announcements(days_from_civil(2024, 1, 2), an).unwrap();
        assert_eq!(b.announcements_of("IFCI").len(), 1, "not lost for want of a listing");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn deals_read() {
        let bulk = "Date,Symbol,Security Name,Client Name,Buy/Sell,Quantity Traded,Trade Price / Wght. Avg. Price,Remarks\n11-DEC-2026,AFIL,Akme Fintrade (India) Ltd,ARIHANT CAPITAL MARKETS LIMITED,BUY,6928762,9.63,-\n11-DEC-2026,AHIMSA,Ahimsa Industries Ltd.,\"FIVEX CAPITAL, VCC\",SELL,165000,28.35,-\n";
        let d = parse_deals(bulk, "bulk");
        assert_eq!(d.len(), 2);
        assert_eq!((d[0].symbol.as_str(), d[0].buy, d[0].qty, d[0].day), ("AFIL", true, 6928762.0, days_from_civil(2026, 12, 11)));
        assert_eq!((d[1].client.as_str(), d[1].buy), ("FIVEX CAPITAL, VCC", false));
        assert!(parse_deals("Date,Symbol\nNO RECORDS,\n", "block").is_empty());
    }

    #[test]
    fn board_meetings_read() {
        let bm = "COMPANY NAME    SYMBOL     : BM DATE    : BM PURPOSE\nMason Infratech Limited MASON : 14-DEC-2026 : Financial Results To consider and approve the financial results\nGP Petroleums Limited GULFPETRO : 15-DEC-2026 : Fund Raising/Other business matters To consider\nbroken line\n";
        let got = parse_bm(bm);
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].0.as_str(), got[0].1), ("MASON", days_from_civil(2026, 12, 14)));
        assert!(got[0].2.starts_with("Financial Results"));
    }

    #[test]
    fn results_meetings_come_from_every_kept_board_meetings_file() {
        // NSE's own `bm` files of 31 Oct and 14 Nov 2024 (cut down): MARINE's Q2 meeting was listed on the 31st.
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/nse_bm");
        let files: Vec<PathBuf> = ["20241031.txt", "20241114.txt", "not-a-day.txt"].iter().map(|f| dir.join(f)).collect();
        let got = results_meetings(&files);
        let marine = &got["MARINE"];
        assert_eq!(marine.len(), 1);
        assert_eq!((marine[0].listed, marine[0].day), (days_from_civil(2024, 10, 31), days_from_civil(2024, 11, 12)));
        assert!(marine[0].purpose.contains("period ended September 30, 2024"));
        assert_eq!(got["SAHAJ"][0].day, days_from_civil(2024, 11, 25), "the re-scheduled day NSE lists");
        assert!(!got.contains_key("ASHOKLEY"), "a dividend meeting is no results day");
        assert!(got.contains_key("INGERRAND") && got.contains_key("SHIRPUR-G"));
    }

    #[test]
    fn bands_read_by_header() {
        let text = "Symbol,Series,Security Name,Band,Remarks\nRELIANCE,EQ,Reliance Industries Ltd,No Band,\nTINY,BE,\"Tiny, Ltd\",5,\nGSEC1,GS,Some bond,2,\n";
        let b = parse_bands(text);
        assert_eq!(b.get("RELIANCE").map(String::as_str), Some("No Band"));
        assert_eq!(b.get("TINY").map(String::as_str), Some("5"));
        assert!(!b.contains_key("GSEC1"), "not an equity series");
    }

    /// A chart's `delivery` (indices.rs `/api/delivery`): NSE's `sec_bhavdata_full` files kept in
    /// `{data}/bhavcopy/nse-delivery`, read by the stock's ticker, each day at its UTC midnight; a
    /// day the broker's provisional one has none yet, and is not asked of NSE.
    #[test]
    fn delivery_is_served_by_market_from_the_files_kept() {
        let root = std::env::temp_dir().join(format!("tradoor-deliv-{}-{}", std::process::id(), tradoor_brokers::now_ms()));
        let _ = std::fs::remove_dir_all(&root);
        let b = Bhavcopy::open(&root, Exch::Nse, "2026-12-01").unwrap();
        let head = "SYMBOL,SERIES,OPEN,HIGH,LOW,CLOSE,LAST,PREVCLOSE,TOTTRDQTY,TOTTRDVAL,TIMESTAMP,TOTALTRADES,ISIN,\n";
        let (fri, mon) = (days_from_civil(2026, 12, 11), days_from_civil(2026, 12, 14));
        let full = "SYMBOL, SERIES, DATE1, PREV_CLOSE, OPEN_PRICE, HIGH_PRICE, LOW_PRICE, LAST_PRICE, CLOSE_PRICE, AVG_PRICE, TTL_TRD_QNTY, TURNOVER_LACS, NO_OF_TRADES, DELIV_QTY, DELIV_PER\n";
        for (day, row, deliv) in [(fri, "M&M,EQ,100,110,95,105,105,100,1000000,1,x,1,INE1,\n", "M&M, EQ, 11-Dec-2026, 100, 100, 110, 95, 105, 105, 103, 1000000, 1030, 9000, 450000, 45.00\n"), (mon, "M&M,EQ,105,112,104,110,110,105,2000000,1,x,1,INE1,\n", "M&M, EQ, 14-Dec-2026, 105, 105, 112, 104, 110, 110, 108, 2000000, 2160, 12000, 1240000, 62.00\n")] {
            let path = b.delivery_path(day);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, format!("{full}{deliv}")).unwrap();
            keep_day(&b, day, &format!("{head}{row}"));
        }
        assert_eq!(b.delivery_path(fri), root.join("bhavcopy/nse-delivery/2026/20261211.csv"));
        // Tuesday the broker's, after the close: NSE's files of it not out yet.
        let tue = mon + 1;
        let quote = EodQuote { open: 110.0, high: 115.0, low: 109.0, close: 114.0, ltp: 114.0, volume: 3e6 };
        assert_eq!(b.write_provisional(tue, &HashMap::from([("M_M_NS".to_string(), quote)]), 0, 0.5).unwrap(), Some(1));
        *b.listing.write().unwrap() = b.rebuild().unwrap();
        assert_eq!(b.kept_days().last(), Some(&tue));
        let rows = crate::indices::delivery_rows(&b, "index:M_M_NS");
        assert_eq!(rows, [[(fri * DAY) as f64, 45.0, 450_000.0], [(mon * DAY) as f64, 62.0, 1_240_000.0]], "the provisional day none, the others whole");
        assert!(crate::indices::delivery_rows(&b, "index:NOPE_NS").is_empty() && crate::indices::delivery_rows(&b, "binance-perp:BTCUSDT").is_empty());
        // Opened again, before any rebuild: the same, from the files.
        assert_eq!(crate::indices::delivery_rows(&Bhavcopy::open(&root, Exch::Nse, "2026-12-01").unwrap(), "index:M_M_NS"), rows);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn delivery_reads_by_symbol() {
        let text = "SYMBOL, SERIES, DATE1, PREV_CLOSE, OPEN_PRICE, HIGH_PRICE, LOW_PRICE, LAST_PRICE, CLOSE_PRICE, AVG_PRICE, TTL_TRD_QNTY, TURNOVER_LACS, NO_OF_TRADES, DELIV_QTY, DELIV_PER\n\
            RELIANCE, EQ, 12-Dec-2026, 1500, 1505, 1520, 1495, 1510, 1512, 1508, 1000000, 15080, 50000, 620000, 62.00\n\
            NIFTYBEES, EQ, 12-Dec-2026, 295, 296, 297, 294, 296, 296, 296, 500000, 1480, 9000, -, -\n\
            GSEC, GB, 12-Dec-2026, 100, 100, 100, 100, 100, 100, 100, 10, 1, 1, 10, 100\n";
        let d = parse_delivery(text);
        assert_eq!(d.get("RELIANCE"), Some(&(62.0, 620_000.0)));
        assert!(!d.contains_key("NIFTYBEES") && !d.contains_key("GSEC"), "no delivery, or not an equity");
    }

    #[test]
    fn nse_indices_read_their_daily_file() {
        let text = "Index Name,Index Date,Open Index Value,High Index Value,Low Index Value,Closing Index Value,Points Change,Change(%),Volume,Turnover (Rs. Cr.),P/E,P/B,Div Yield\n\
            Nifty 50,08-07-2024,24329.45,24344.60,24240.55,24320.55,-3.30,-0.01,252418553,25364.54,23.03,4.06,1.18\n\
            Nifty Bank,08-07-2024,52500.10,52764.90,52368.40,52425.30,-235.00,-0.45,-,-,-,-,-\n\
            India VIX,08-07-2024,-,-,-,14.03,0.25,1.81,-,-,-,-,-\n";
        let rows = parse(text, Exch::NseIndex).unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!((rows[0].symbol.as_str(), rows[0].close, rows[0].prev, rows[0].volume), ("Nifty 50", 2_432_055, 0, 252_418_553));
        assert_eq!((rows[2].open, rows[2].high, rows[2].close), (1403, 1403, 1403), "no open: the close");
        assert_eq!(symbol_of("Nifty 50", Exch::NseIndex.suffix()).as_deref(), Some("NIFTY_50_NSEI"));
        assert_eq!(urls(Exch::NseIndex, days_from_civil(2024, 7, 8)), ["https://nsearchives.nseindia.com/content/indices/ind_close_all_08072024.csv"]);
    }

    /// NSE's own `ind_close_all` rows (20, 23 and 24 March 2020, and 6 April 2023's file, whose
    /// Index Date is written month first), checked against Dhan's NIFTY 50 daily closes: every
    /// close of 2018-2026 alike. An index has no corporate actions: a 13% fall is a fall, not a split.
    #[test]
    fn nifty_s_real_days_read_as_they_are_and_no_fall_is_taken_for_a_split() {
        const HEAD: &str = "Index Name,Index Date,Open Index Value,High Index Value,Low Index Value,Closing Index Value,Points Change,Change(%),Volume,Turnover (Rs. Cr.),P/E,P/B,Div Yield\n";
        let days = [
            ((2020, 3, 20), "Nifty 50,20-03-2020,8284.45,8883,8178.2,8745.45,482.0,5.83,1072263600,37321.25,19.72,2.49,1.74"),
            ((2020, 3, 23), "Nifty 50,23-03-2020,7945.7,8159.25,7583.6,7610.25,-1135.2,-12.98,654151814,23891.9,17.15,2.17,2"),
            ((2020, 3, 24), "Nifty 50,24-03-2020,7848.3,8036.95,7511.1,7801.05,190.8,2.51,739354439,28282.09,17.58,2.22,1.95"),
        ];
        let mut chains = Chains::default();
        for ((y, m, d), line) in days {
            chains.add_day(days_from_civil(y, m, d), &parse(&format!("{HEAD}{line}\n"), Exch::NseIndex).unwrap());
        }
        let key = chains.key_on("Nifty 50", "NIFTY 50", days_from_civil(2020, 3, 20)).unwrap();
        assert!(chains.chains[key].events.is_empty(), "no factor: {:?}", chains.chains[key].events);
        assert_eq!(chains.factor_after(key, days_from_civil(2020, 3, 20)), 1.0);
        let listed = chains.listed(days_from_civil(2020, 3, 24), Exch::NseIndex.suffix());
        assert_eq!((listed[&key].symbol.as_str(), listed[&key].last, listed[&key].prev), ("NIFTY_50_NSEI", 7801.05, Some(7610.25)));
        // The day is the file's, whatever its Index Date says.
        let odd = parse(&format!("{HEAD}Nifty 50,04-06-2023,17533.85,17638.7,17502.85,17599.15,42.1,0.24,242708337,23543.21,20.72,4.12,1.41\n"), Exch::NseIndex).unwrap();
        assert_eq!((odd[0].open, odd[0].close), (1_753_385, 1_759_915));
    }

    /// NSE's own `bc` rows (PR zips of 28 Oct 2024, 20 Oct 2021, 15 Mar 2019, 5 Jan 2023), CRLF and padding as served.
    const BC_REAL: &str = "SERIES,SYMBOL,SECURITY,RECORD_DT,BC_STRT_DT,BC_END_DT,EX_DT,ND_STRT_DT,ND_END_DT,PURPOSE\r\n\
        BE,RELIANCE,RELIANCE IND - DEPO SETT.,28/10/2024, , ,28/10/2024, , ,BONUS 1:1                \r\n\
        EQ,RELIANCE,Reliance Industries Ltd,28/10/2024, , ,28/10/2024, , ,BONUS 1:1                \r\n\
        EQ,IRCTC,Indian Rail Tour Corp Ltd,29/10/2021, , ,28/10/2021, , ,FVSPLT FRM RS 10 TO RS 2 \r\n\
        EQ,NTPC,NTPC Limited,20/03/2019, , ,19/03/2019, , ,BONUS 1:5                \r\n\
        EQ,SPLPETRO,Supreme Petrochem Limited,06/01/2023, , ,06/01/2023, , ,FV SPLT FRM RS 4 TO RS 2 \r\n";

    #[test]
    fn real_bc_rows_give_their_factors() {
        let got = parse_bc(BC_REAL);
        assert_eq!(got[1], ("RELIANCE".to_string(), days_from_civil(2024, 10, 28), "BONUS 1:1".to_string()), "the ex-date, not the record date");
        assert_eq!(got[3], ("NTPC".to_string(), days_from_civil(2019, 3, 19), "BONUS 1:5".to_string()));
        let f: Vec<Vec<f64>> = got.iter().map(|(_, _, p)| action_factors(p)).collect();
        assert_eq!(f, [vec![0.5], vec![0.5], vec![0.2], vec![5.0 / 6.0], vec![0.5]]);
        assert_eq!(action_factors("BONUS 3:1"), [0.25]);
        assert_eq!(action_factors("BONUS 1:2"), [2.0 / 3.0]);
        assert_eq!(action_factors("FV SPLT FRM RS 5 TO RE 1"), [0.2]);
        assert_eq!(action_factors("FACE VALUE SPLIT (SUB-DIVISION) - FROM RS 10/- PER SHARE TO RS 2/- PER SHARE"), [0.2]);
        assert_eq!(action_factors("CONSOLIDATION FRM RE 1 TO RS 10"), [10.0]);
        assert_eq!(action_factors("BONUS 1:1 AND FV SPLT FRM RS 10 TO RS 5"), [0.5, 0.5]);
        for none in ["INTDIV - RS 8 PER SH", "RGHTS 119:758 PRM RS 218", "ANNUAL GENERAL MEETING", "BUY BACK", "DIV - RS 10 PER SH (BONUS DEB)"] {
            assert!(action_factors(none).is_empty(), "{none}");
        }
        // A `TO` before the `FROM` panicked the build (a slice backwards), every pass, for good.
        assert_eq!(action_factors("SUB-DIVISION PURSUANT TO SCHEME FRM RS 10 TO RE 1"), [0.1]);
        assert!(action_factors("SPLIT TO BE ANNOUNCED FROM").is_empty());
    }

    #[test]
    fn a_known_action_is_applied_where_the_prices_show_it() {
        // RELIANCE as NSE's UDiFF files have it: on 28 Oct 2024 the previous close is 2655.70, not halved.
        let ex = days_from_civil(2024, 10, 28);
        let mut known = HashMap::new();
        known.insert("RELIANCE".to_string(), vec![(ex, 0.5)]);
        // A bonus whose ex-date moved: the old date stays in the files, the prices did not move then.
        known.insert("MOVED".to_string(), vec![(ex, 0.5), (ex + 3, 0.5)]);
        let mut c = Chains { known, ..Chains::default() };
        let rel = |close: i64, prev: i64, open: i64| {
            let mut r = row("RELIANCE", "INE002A01018", close, prev);
            r.open = open;
            r.volume = 10_000_000;
            r
        };
        let moved = |close: i64| {
            let mut r = row("MOVED", "INE0MOVED001", close, 0);
            r.volume = 10_000_000;
            r
        };
        let crash = |close: i64| {
            let mut r = row("CRASH", "INE0CRASH001", close, 0);
            r.volume = 10_000_000;
            r
        };
        c.add_day(ex - 3, &[rel(265_570, 267_960, 268_700), moved(10_000), crash(10_000)]);
        c.add_day(ex, &[rel(133_435, 265_570, 133_700), moved(10_100), crash(5_000)]);
        c.add_day(ex + 3, &[rel(134_000, 133_435, 133_500), moved(5_000), crash(5_100)]);
        let k = c.key_on("RELIANCE", "INE002A01018", ex).unwrap();
        assert_eq!(c.chains[k].events, [(ex, 0.5)]);
        assert_eq!(c.factor_after(k, ex - 3), 0.5);
        assert_eq!(c.factor_after(k, ex), 1.0);
        let m = c.key_on("MOVED", "INE0MOVED001", ex).unwrap();
        assert_eq!(c.chains[m].events, [(ex + 3, 0.5)], "applied on the day the prices halved only");
        assert_eq!(c.report.applied.iter().map(|a| (a.0.as_str(), a.1)).collect::<Vec<_>>(), [("RELIANCE", ex), ("MOVED", ex + 3)]);
        assert_eq!(c.report.unmatched.iter().map(|a| (a.0.as_str(), a.1)).collect::<Vec<_>>(), [("MOVED", ex)]);
        assert_eq!(c.report.unexplained.iter().map(|a| (a.0.as_str(), a.1)).collect::<Vec<_>>(), [("CRASH", ex)], "a halving with no action known is reported, not adjusted");
        assert!(c.chains[c.key_on("CRASH", "INE0CRASH001", ex).unwrap()].events.is_empty());
        // The search's change on the ex-date is against the adjusted previous close.
        c.add_day(ex + 4, &[]);
        let listed = c.listed(ex + 3, "_NS");
        assert_eq!(listed[&k].prev, Some(1334.35));
        // A price-adjusted previous close is not adjusted twice.
        let mut c = Chains { known: HashMap::from([("ACME".to_string(), vec![(10, 0.5)])]), ..Chains::default() };
        c.add_day(9, &[row("ACME", "INE1", 20_000, 0)]);
        c.add_day(10, &[row("ACME", "INE1", 10_100, 10_000)]);
        assert_eq!(c.chains[0].events, [(10, 0.5)]);
    }

    #[test]
    fn only_the_newest_band_lists_are_kept() {
        let dir = std::env::temp_dir().join(format!("tradoor-bands-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        for d in 1..=12 {
            std::fs::write(dir.join(format!("202401{d:02}.csv")), "x").unwrap();
        }
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        prune_oldest(&dir, "csv", BANDS_KEPT);
        let mut left: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left.len(), BANDS_KEPT + 1);
        assert_eq!(left[0], "20240103.csv", "the two oldest gone");
        assert!(left.contains(&"notes.txt".to_string()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_that_does_not_read_is_no_missing_day() {
        let zip = zip_of("cm.csv", OLD);
        assert_eq!(answer_of(&zip, Exch::Nse), Answer::Day);
        assert!(matches!(answer_of(b"  <html>Not here</html>", Exch::Nse), Answer::NoDay(_)), "an error page");
        assert!(matches!(answer_of(b"SYMBOL,SERIES,OPEN,HIGH,LOW,CLOSE,PREVCLOSE,TOTTRDQTY,ISIN\nGSEC,GB,1,1,1,1,1,1,X\n", Exch::Nse), Answer::NoDay(_)), "no equities");
        // A zip cut short in transfer, or a layout NSE has changed to: asked again, not missing for good.
        assert!(matches!(answer_of(&zip[..zip.len() / 2], Exch::Nse), Answer::Unread(_)), "a cut zip");
        assert!(matches!(answer_of(b"SYMBOL,SERIES,OPEN,HIGH,LOW,CLOSE,TOTTRDQTY,ISIN\nACME,EQ,1,1,1,1,1,INE1\n", Exch::Nse), Answer::Unread(_)), "a column renamed");
    }

    #[test]
    fn a_zip_reads_any_bytes_and_no_bomb() {
        // BSE's names in Latin-1: the file reads, the odd byte replaced.
        let mut latin = OLD.as_bytes().to_vec();
        latin.extend_from_slice(b"CAF\xc9,EQ,10,11,9,10,10,10,100,1000,01-JAN-2018,1,INE0CAFE0011,\n");
        let zip = {
            use std::io::Write;
            let mut buf = std::io::Cursor::new(Vec::new());
            let mut z = zip::ZipWriter::new(&mut buf);
            z.start_file("cm.csv", zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(&latin).unwrap();
            z.finish().unwrap();
            buf.into_inner()
        };
        assert_eq!(parse(&text_of(&zip).unwrap(), Exch::Nse).unwrap().len(), 3, "not refused whole for one byte");
        // A member that unpacks past the cap is refused, not read into memory.
        let mut big = std::io::repeat(b'x').take(UNZIPPED_MOST + 10);
        assert!(read_member(&mut big).is_err());
    }

    #[test]
    fn a_bonus_is_seen_by_its_prices() {
        assert!(seen_in_prices(0.5, 0.503, 0.47));
        assert!(!seen_in_prices(0.5, 1.01, 0.98), "no move: no bonus that day");
        assert!(seen_in_prices(2.0 / 3.0, 0.68, 0.7));
        assert!(!seen_in_prices(2.0 / 3.0, 0.97, 0.93));
        assert!(seen_in_prices(10.0, 9.7, 10.4), "a consolidation");
        assert!(seen_in_prices(0.2, 1.0, 0.21), "the close shows it where the open is missing");
    }

    fn zip_of(name: &str, text: &str) -> Vec<u8> {
        use std::io::Write;
        let mut buf = std::io::Cursor::new(Vec::new());
        let mut z = zip::ZipWriter::new(&mut buf);
        z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(text.as_bytes()).unwrap();
        z.finish().unwrap();
        buf.into_inner()
    }

    /// Sector seasonality's groups worked back before NSE's first day from the members'
    /// older closes (sector_season.rs): four IT stocks, three with the broker's days
    /// before, one whose join steps in its overlap (left out); kept until a day is read.
    #[test]
    fn groups_are_worked_back_from_their_members_older_days() {
        let root = std::env::temp_dir().join(format!("tradoor-bhav-back-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let b = Bhavcopy::open(&root, Exch::Nse, "2018-01-01").unwrap();
        let head = "SYMBOL,SERIES,OPEN,HIGH,LOW,CLOSE,LAST,PREVCLOSE,TOTTRDQTY,TOTTRDVAL,TIMESTAMP,TOTALTRADES,ISIN,\n";
        let d1 = days_from_civil(2018, 1, 1);
        let stocks = [("TCS", "INE1", 100.0), ("INFY", "INE2", 200.0), ("HCLTECH", "INE3", 300.0), ("WIPRO", "INE4", 400.0)];
        let nse = |k: usize, day: i64| stocks[k].2 + (day - d1) as f64 + k as f64 * (day - d1) as f64 * 0.5;
        let write_days = |b: &Bhavcopy, days: std::ops::Range<i64>| {
            for day in days {
                let rows: String = stocks.iter().enumerate().map(|(k, (t, isin, _))| { let c = nse(k, day); format!("{t},EQ,{c},{c},{c},{c},{c},{c},1000,1,x,1,{isin},\n") }).collect();
                let path = b.day_path(day, "zip");
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, zip_of("cm.csv", &format!("{head}{rows}"))).unwrap();
            }
        };
        write_days(&b, d1..d1 + 8);
        *b.listing.write().unwrap() = b.rebuild().unwrap();
        assert_eq!(b.first_day("SEC_INFORMATION_TECHNOLOGY_SX"), Some((d1 + 1) * DAY), "the kept index: from its stocks' second day");
        // The broker's: TCS, INFY, HCLTECH from 40 days before, at half NSE's level, each up 1% a day
        // until NSE's first; WIPRO's with a 10% step in its overlap, so not joined.
        let older = crate::dhan_daily::DhanDaily::open(&root);
        let dhan = |t: i64, close: f64| Candle { open_time: t * DAY, open: close, high: close, low: close, close, volume: 1.0, ..Default::default() };
        for (k, (t, _, _)) in stocks.iter().enumerate() {
            let bars: Vec<Candle> = (d1 - 40..d1 + 8)
                .map(|day| {
                    let c = if day >= d1 { nse(k, day) / 2.0 } else { nse(k, d1) / 2.0 / 1.01f64.powi((d1 - day) as i32) };
                    dhan(day, if k == 3 && day >= d1 + 3 { c * 1.1 } else { c })
                })
                .collect();
            older.write(&format!("{t}_NS"), &bars).unwrap();
        }
        let back = crate::sector_season::groups_back(&b, &older);
        let it = &back["SEC_INFORMATION_TECHNOLOGY_SX"];
        // Month ends: the first day worked out (23 Nov 2017), 30 Nov, 31 Dec, and 1 Jan, the level the kept index starts from.
        assert_eq!(it.iter().map(|p| p.0).collect::<Vec<_>>(), [d1 - 39, days_from_civil(2017, 11, 30), days_from_civil(2017, 12, 31), d1]);
        assert!((it[3].1 - GROUP_BASE).abs() < 1e-9);
        // Every day before NSE's first, three stocks each up 1% (WIPRO's join refused: no move counted): 1% a day,
        // to the paisa the broker's closes are kept to. WIPRO's 10% step joined would make it ~3.5% on 1 Jan.
        assert!((it[2].1 / it[3].1 * 1.01 - 1.0).abs() < 2e-4, "{it:?}");
        assert!((it[0].1 / it[3].1 / 1.01f64.powi(-39) - 1.0).abs() < 2e-3, "{it:?}");
        let (joined, was) = crate::sector_season::with_back(Some(&back), "SEC_INFORMATION_TECHNOLOGY_SX", b.daily_closes("SEC_INFORMATION_TECHNOLOGY_SX"));
        assert!(was && joined.windows(2).all(|w| w[0].0 < w[1].0) && joined[3].0 == d1 && joined[4].0 == d1 + 1, "{joined:?}");
        // Kept: asked again, the same; the broker's bars moving on within the half hour, the same.
        assert!(Arc::ptr_eq(&back, &crate::sector_season::groups_back(&b, &older)));
        older.write("WIPRO_NS", &[dhan(d1 - 1, 1.0)]).unwrap();
        assert!(Arc::ptr_eq(&back, &crate::sector_season::groups_back(&b, &older)));
        // A new day read: worked out again.
        write_days(&b, d1 + 8..d1 + 9);
        *b.listing.write().unwrap() = b.rebuild().unwrap();
        b.generation.fetch_add(1, Ordering::Relaxed);
        assert!(!Arc::ptr_eq(&back, &crate::sector_season::groups_back(&b, &older)));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn days_kept_build_adjusted_stocks() {
        let root = std::env::temp_dir().join(format!("tradoor-bhav-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let b = Bhavcopy::open(&root, Exch::Nse, "2018-01-01").unwrap();
        let head = "SYMBOL,SERIES,OPEN,HIGH,LOW,CLOSE,LAST,PREVCLOSE,TOTTRDQTY,TOTTRDVAL,TIMESTAMP,TOTALTRADES,ISIN,\n";
        let d1 = days_from_civil(2018, 12, 31);
        let days = [
            (d1, "ACME,EQ,200,210,190,200,200,199,1000,1,x,1,INE1,\n"),
            // A bonus of one for one: NSE's previous close is 100, the last close halved.
            (d1 + 1, "ACME,EQ,101,104,99,102,102,100,2000,1,x,1,INE1,\n"),
        ];
        for (day, rows) in days {
            let path = b.day_path(day, "zip");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, zip_of("cm.csv", &format!("{head}{rows}"))).unwrap();
        }
        let listing = b.rebuild().unwrap();
        assert_eq!(listing.days, 2);
        assert_eq!(listing.stocks.len(), 1);
        *b.listing.write().unwrap() = listing;
        assert!(b.has("ACME_NS") && !b.has("ACME"));
        let bars = b.bars("ACME_NS", Interval::D1, None, None, 10);
        assert_eq!(bars.iter().map(|c| (c.open_time, c.high, c.close, c.volume)).collect::<Vec<_>>(), [(d1 * DAY, 105.0, 100.0, 2000.0), ((d1 + 1) * DAY, 104.0, 102.0, 2000.0)], "the older day halved, its volume doubled");
        assert_eq!(std::fs::read_dir(root.join("series/index/ACME_NS/1d")).unwrap().count(), 2, "a file a year");
        let p = &b.products()[0];
        assert_eq!((p.market.as_str(), p.base.as_str(), p.class), ("index:ACME_NS", "ACME", Some("stock")));
        assert!(p.change_pct.unwrap() > 0.0);
        // Opened again, the listing is read back.
        assert_eq!(Bhavcopy::open(&root, Exch::Nse, "2018-01-01").unwrap().listing.read().unwrap().stocks.len(), 1);
        assert_eq!(b.bars("ACME_NS", Interval::H1, None, None, 10).len(), 0);

        // The broker's days before the bhavcopy's (dhan_daily.rs): adjusted its own way
        // (half the bhavcopy's here), volumes raw; joined on seamlessly, for an account.
        let older = crate::dhan_daily::DhanDaily::open(&root);
        let dhan = |t: i64, close: f64, volume: f64| Candle { open_time: t * DAY, open: close, high: close, low: close, close, volume, ..Default::default() };
        older.write("ACME_NS", &[dhan(d1 - 4, 40.0, 500.0), dhan(d1 - 3, 50.0, 1000.0), dhan(d1, 50.0, 1000.0), dhan(d1 + 1, 51.0, 1000.0)]).unwrap();
        let joined = b.bars_joined("ACME_NS", Interval::D1, None, None, 10, &older);
        assert_eq!(
            joined.iter().map(|c| (c.open_time, c.close, c.volume)).collect::<Vec<_>>(),
            [((d1 - 4) * DAY, 80.0, 1000.0), ((d1 - 3) * DAY, 100.0, 2000.0), (d1 * DAY, 100.0, 2000.0), ((d1 + 1) * DAY, 102.0, 2000.0)],
            "the broker's before the first bhavcopy day only, scaled to meet it"
        );
        assert_eq!(b.bars("ACME_NS", Interval::D1, None, None, 10).len(), 2, "signed out: the bhavcopy's alone");
        assert_eq!(b.bars_joined("ACME_NS", Interval::D1, Some(i64::MIN), None, 1, &older)[0].open_time, (d1 - 4) * DAY);
        assert_eq!(b.bars_joined("ACME_NS", Interval::Mo1, None, None, 10, &older).len(), 2, "December 2018 and January 2019");
        // Kept again: answered from the new bars.
        older.write("ACME_NS", &[dhan(d1 - 3, 50.0, 1000.0), dhan(d1, 50.0, 1000.0)]).unwrap();
        assert_eq!(b.bars_joined("ACME_NS", Interval::D1, None, None, 10, &older).len(), 3);
        assert_eq!(b.first_day("ACME_NS"), Some(d1 * DAY));
        assert_eq!(b.first_day("NOPE_NS"), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_symbol_given_to_a_new_company_shows_none_of_the_old_one_s_years() {
        let root = std::env::temp_dir().join(format!("tradoor-bhav-reuse-{}-{}", std::process::id(), now_ms()));
        let _ = std::fs::remove_dir_all(&root);
        let b = Bhavcopy::open(&root, Exch::Nse, "2018-01-01").unwrap();
        let head = "SYMBOL,SERIES,OPEN,HIGH,LOW,CLOSE,LAST,PREVCLOSE,TOTTRDQTY,TOTTRDVAL,TIMESTAMP,TOTALTRADES,ISIN,\n";
        let (old, new) = (days_from_civil(2018, 6, 1), days_from_civil(2020, 6, 1));
        keep_day(&b, old, &format!("{head}ABC,EQ,500,510,490,500,500,500,1000,1,x,1,INE0OLDABC01,\nKEEP,EQ,10,10,10,10,10,10,1000,1,x,1,INE0KEEP0001,\n"));
        assert_eq!(b.bars("ABC_NS", Interval::D1, None, None, 10).len(), 1, "the old company, while it traded");
        // Two years on, the ticker is another company's (a new ISIN): its chart starts with its own first day.
        keep_day(&b, new, &format!("{head}ABC,EQ,20,21,19,20,20,0,1000,1,x,1,INE0NEWABC01,\nKEEP,EQ,11,11,11,11,11,10,1000,1,x,1,INE0KEEP0001,\n"));
        let bars = b.bars("ABC_NS", Interval::D1, None, None, 10);
        assert_eq!(bars.iter().map(|c| (c.open_time, c.close)).collect::<Vec<_>>(), [(new * DAY, 20.0)], "no year of the old company's joined on");
        assert_eq!(b.bars("KEEP_NS", Interval::D1, None, None, 10).len(), 2, "a stock's own years stay");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_provisional_ex_date_is_adjusted_once_and_nse_s_file_changes_nothing_else() {
        let root = std::env::temp_dir().join(format!("tradoor-bhav-prov-{}-{}", std::process::id(), now_ms()));
        let _ = std::fs::remove_dir_all(&root);
        let b = Bhavcopy::open(&root, Exch::Nse, "2024-09-01").unwrap();
        let head = "SYMBOL,SERIES,OPEN,HIGH,LOW,CLOSE,LAST,PREVCLOSE,TOTTRDQTY,TOTTRDVAL,TIMESTAMP,TOTALTRADES,ISIN,\n";
        let (d1, ex) = (days_from_civil(2024, 10, 24), days_from_civil(2024, 10, 28));
        tests::keep_day(&b, d1, &format!("{head}RELIANCE,EQ,2700,2720,2690,2710,2710,2700,1000,1,x,1,INE002A01018,\n"));
        tests::keep_day(&b, d1 + 1, &format!("{head}RELIANCE,EQ,2687,2690,2650,2655.7,2655.7,2710,9298748,1,x,1,INE002A01018,\n"));
        // The 1:1 bonus going ex on the 28th, known from NSE's PR file.
        let pr = root.join("bhavcopy/nse-actions/2024");
        std::fs::create_dir_all(&pr).unwrap();
        std::fs::write(pr.join("20241025.csv"), BC_REAL).unwrap();
        b.load_actions();
        let older = |b: &Bhavcopy| b.bars("RELIANCE_NS", Interval::D1, None, Some(ex * DAY - 1), 10).iter().map(|c| (c.open_time, c.close, c.volume)).collect::<Vec<_>>();
        // Dhan's quotes on the ex-date: today's prices, halved by the bonus, as traded.
        let q = EodQuote { open: 1337.0, high: 1340.0, low: 1330.0, close: 1334.35, ltp: 1334.35, volume: 10_824_350.0 };
        assert_eq!(b.write_provisional(ex, &[("RELIANCE_NS".to_string(), q)].into_iter().collect(), 1, 0.5).unwrap(), Some(1));
        *b.listing.write().unwrap() = b.rebuild().unwrap();
        b.bars.lock().unwrap().clear();
        assert_eq!(b.listing.read().unwrap().stocks[0].actions, [(ex, 0.5)], "applied once, from NSE's PR file");
        assert_eq!(b.listing.read().unwrap().provisional, [(ex, 1)]);
        let before = older(&b);
        assert_eq!(before.iter().map(|c| c.1).collect::<Vec<_>>(), [1355.0, 1327.85], "the days before halved once");
        let all = b.bars("RELIANCE_NS", Interval::D1, None, None, 10);
        assert_eq!(all.last().map(|c| (c.open_time, c.close)), Some((ex * DAY, 1334.35)), "the ex-date's own prices as they are");
        // NSE's file of the ex-date: the same day, its own figures; the days before untouched.
        tests::keep_day(&b, ex, &format!("{head}RELIANCE,EQ,1337,1340,1330,1334.35,1334.35,2655.7,10824350,1,x,1,INE002A01018,\n"));
        assert!(b.listing.read().unwrap().provisional.is_empty());
        assert_eq!(b.listing.read().unwrap().stocks[0].actions, [(ex, 0.5)]);
        assert_eq!(older(&b), before, "only the replaced day can change");
        assert_eq!(b.bars("RELIANCE_NS", Interval::D1, None, None, 10).len(), 3);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_quote_s_close_is_the_day_s_only_once_rolled_over() {
        let q = |close: f64, ltp: f64| EodQuote { close, ltp, ..Default::default() };
        // The session open: the last price, whatever `close` says.
        assert_eq!(quoted_close(&q(100.0, 104.0), 10_000, 1.0, false), Some(10_400));
        assert_eq!(quoted_close(&q(50.0, 51.0), 10_000, 0.5, false), Some(5_100), "an ex-date's previous close, adjusted by Dhan");
        assert_eq!(quoted_close(&q(100.0, 0.0), 10_000, 1.0, false), None, "no price of the day");
        // After it: the day's close once it differs from the last one's.
        assert_eq!(quoted_close(&q(100.0, 104.0), 10_000, 1.0, true), Some(10_400), "not rolled over yet");
        assert_eq!(quoted_close(&q(103.5, 104.0), 10_000, 1.0, true), Some(10_350));
        assert_eq!(quoted_close(&q(50.0, 51.0), 10_000, 0.5, true), Some(5_100), "still the previous close, adjusted");
        assert_eq!(quoted_close(&q(51.2, 51.0), 10_000, 0.5, true), Some(5_120), "the ex-date's own");
    }

    #[test]
    fn a_bonus_from_the_pr_files_adjusts_the_served_bars_and_months() {
        let root = std::env::temp_dir().join(format!("tradoor-bhav-bonus-{}-{}", std::process::id(), now_ms()));
        let _ = std::fs::remove_dir_all(&root);
        let b = Bhavcopy::open(&root, Exch::Nse, "2024-09-01").unwrap();
        let head = "TradDt,BizDt,Sgmt,Src,FinInstrmTp,FinInstrmId,ISIN,TckrSymb,SctySrs,XpryDt,FininstrmActlXpryDt,StrkPric,OptnTp,FinInstrmNm,OpnPric,HghPric,LwPric,ClsPric,LastPric,PrvsClsgPric,UndrlygPric,SttlmPric,OpnIntrst,ChngInOpnIntrst,TtlTradgVol,TtlTrfVal,TtlNbOfTxsExctd,SsnId,NewBrdLotQty,Rmks,Rsvd1,Rsvd2,Rsvd3,Rsvd4\n";
        let day = |y, m, d, o: f64, c: f64, p: f64, v: u64| (days_from_civil(y, m, d), format!("2024-01-01,2024-01-01,CM,NSE,STK,2885,INE002A01018,RELIANCE,EQ,,,,,RELIANCE INDUSTRIES LTD,{o:.2},{:.2},{:.2},{c:.2},{c:.2},{p:.2},,{c:.2},,,{v},1,1,F1,1,,,,,\n", o.max(c), o.min(c)));
        // As NSE's files have it: the close of 25 Oct 2024 and the halved prices of the ex-date,
        // the previous close unadjusted. September ends at 3000, October at 1350.
        let days = [
            day(2024, 9, 30, 2990.0, 3000.0, 2980.0, 1_000_000),
            day(2024, 10, 25, 2687.0, 2655.7, 3000.0, 9_298_748),
            day(2024, 10, 28, 1337.0, 1334.35, 2655.7, 10_824_350),
            day(2024, 10, 31, 1340.0, 1350.0, 1334.35, 9_000_000),
            day(2024, 11, 29, 1300.0, 1296.0, 1350.0, 9_000_000),
        ];
        for (d, rows) in &days {
            let path = b.day_path(*d, "zip");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, zip_of("BhavCopy_NSE_CM.csv", &format!("{head}{rows}"))).unwrap();
        }
        // Without the PR file the bonus is not known: nothing adjusted, the move reported.
        let listing = b.rebuild().unwrap();
        assert!(listing.stocks[0].actions.is_empty());
        let report = std::fs::read_to_string(root.join("bhavcopy/nse/adjustments.json")).unwrap();
        assert!(report.contains("\"unexplained\": [\n    {\n      \"day\": \"20241028\""), "{report}");
        // The PR file of 25 Oct 2024 as NSE serves it, kept where `fetch_pr` keeps it.
        let pr = root.join("bhavcopy/nse-actions/2024");
        std::fs::create_dir_all(&pr).unwrap();
        std::fs::write(pr.join("20241025.csv"), BC_REAL).unwrap();
        b.load_actions();
        assert_ne!(known_signature(&b.known_actions()), listing.actions_seen, "a new action known builds the stocks again");
        let listing = b.rebuild().unwrap();
        assert_eq!(listing.stocks[0].actions, [(days_from_civil(2024, 10, 28), 0.5)]);
        assert_eq!(listing.actions_seen, known_signature(&b.known_actions()));
        *b.listing.write().unwrap() = listing;
        b.bars.lock().unwrap().clear();
        let bars = b.bars("RELIANCE_NS", Interval::D1, None, None, 10);
        let closes: Vec<f64> = bars.iter().map(|c| c.close).collect();
        assert_eq!(closes, [1500.0, 1327.85, 1334.35, 1350.0, 1296.0], "before the ex-date halved");
        assert_eq!(bars[1].volume, 18_597_496.0, "and its volume doubled");
        // What its drawings and alerts are carried by: the same, named; nothing ahead of the newest day.
        let splits = b.splits_of("RELIANCE_NS").unwrap();
        assert_eq!(splits.done.iter().map(|x| (x.day, x.factor, x.words.as_str())).collect::<Vec<_>>(), [(days_from_civil(2024, 10, 28), 0.5, "1:1 bonus")]);
        assert_eq!((splits.built, splits.ahead.len(), splits.last), (days_from_civil(2024, 11, 29), 0, 1296.0));
        assert!(b.splits_of("NOSUCH_NS").is_none());
        // The paging the Seasonality panel does: the page before the ex-date is adjusted too.
        let older = b.bars("RELIANCE_NS", Interval::D1, None, Some(days_from_civil(2024, 10, 28) * DAY - 1), 2);
        assert_eq!(older.iter().map(|c| c.close).collect::<Vec<_>>(), [1500.0, 1327.85]);
        // Months as Seasonality reads them: October -10%, not -55%.
        let months = b.bars("RELIANCE_NS", Interval::Mo1, None, None, 10);
        let ret: Vec<f64> = months.windows(2).map(|w| ((w[1].close / w[0].close - 1.0) * 1000.0).round() / 10.0).collect();
        assert_eq!(ret, [-10.0, -4.0]);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
