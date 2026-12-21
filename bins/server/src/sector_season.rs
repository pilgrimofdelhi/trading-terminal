//! Sector seasonality (web panels/SectorSeason): how each sector did month by
//! month, quarter by quarter and year by year, for the Sectors panel's
//! Seasonality view. The server sends each series' closes thinned to what a
//! calendar return needs: its first close and every month's last close (IST
//! trading days, as the daily series are kept). The browser works the
//! returns, ranks and averages out (web lib/sector-season), as the stock
//! Seasonality panel does from the same closes.
//!
//! - `GET /api/sector-seasonality?source=nse|sector|industry|theme`: NSE's own
//!   sector indices (`ind_close_all`, as `NIFTY_BANK_NSEI`), or Stonky's
//!   equal-weight indices of its sectors, industries and themes (bhavcopy.rs
//!   `GroupIndices`, `SEC_*_SX`), with NIFTY 50 as the reference.
//! - `GET /api/sector-seasonality/stocks?market=index:SEC_HEALTHCARE_SX`: the
//!   stocks Stonky files under that group (assets/sectors), or, for an NSE
//!   index, under the group it matches (`NSE_SECTORS`): each with its closes
//!   thinned the same way.
//!
//! Public market data, as `/api/sectors` is, to anyone: from NSE's files alone
//! (`TRADOOR_BHAVCOPY_FROM`, 2018 on). To a signed-in account, longer: the
//! broker's older daily closes (dhan_daily.rs, fetched by the History
//! download) go before NSE's where their join is sound (`older_closes`):
//! - an NSE index's row and NIFTY 50's, the index's own older closes (where
//!   the broker has the index: Dhan's NIFTY 50 from 2006);
//! - a Stonky group's row, its equal-weight index worked back the way
//!   bhavcopy.rs `GroupIndices` builds it, from its members' joined closes
//!   (`Extend`): today's members only, so the further back, the more it leans
//!   on the stocks that survived. Worked once a new day is read (or the
//!   broker's bars move on, at most every half hour) for every group at once,
//!   and kept as month ends (`groups_back`). The kept `SEC_*_SX` series and
//!   their charts are not changed.
//!
//! The answers say how far NSE's own files go back (`nseFrom`) and whether
//! anything older is in them (`older`: `some`; `waiting`, an account whose
//! History download has not fetched any yet; `off`, not signed in).
//!
//! Each answer is kept until a new day's file is read, of the stocks or of the
//! indices (NIFTY 50 comes from the indices' file), or half an hour; an
//! account's apart from anyone's, and sent private.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{json, Value};
use tradoor_core::time::{civil_from_days, days_from_civil};
use tradoor_core::Candle;

use crate::api::{ApiError, ApiResult, AppState};
use crate::bhavcopy::{Bhavcopy, Exch, GROUP_BASE, GROUP_MIN_MEMBERS, GROUP_MOVE_CAP};
use crate::dhan_daily::{self, DhanDaily};

const DAY_MS: i64 = 86_400_000;
const KEEP: Duration = Duration::from_secs(30 * 60);
/// Answers kept at most: the four sources and the groups' stock lists last asked.
const KEPT: usize = 48;
/// Bytes of answers kept at most (a big group's list is a few MB).
const KEPT_BYTES: usize = 64 << 20;
/// Stocks a list answers at most (the biggest group today has about 220): past it the
/// answer says how many there are (`total`, `capped`), so the list says it shows only some.
const MAX_STOCKS: usize = 800;
pub const NIFTY: &str = "NIFTY_50_NSEI";

/// NSE's sector indices shown, by name with every character but letters and
/// digits dropped (`NIFTYOILGAS`), as `ind_close_all` names them over the
/// years; the name shown; and the Stonky groups (kind, name) whose stocks
/// stand for its members: NSE's own lists of members are not read.
pub const NSE_SECTORS: &[(&[&str], &str, &[(&str, &str)])] = &[
    (&["NIFTYAUTO"], "Nifty Auto", &[("sector", "Automobile and Auto Components")]),
    (&["NIFTYBANK"], "Nifty Bank", &[("theme", "Banks")]),
    (&["NIFTYCAPITALMARKETS"], "Nifty Capital Markets", &[("theme", "Capital Markets")]),
    (&["NIFTYCHEMICALS"], "Nifty Chemicals", &[("sector", "Chemicals")]),
    (&["NIFTYCOMMODITIES"], "Nifty Commodities", &[]),
    (&["NIFTYCONSUMERDURABLES"], "Nifty Consumer Durables", &[("sector", "Consumer Durables")]),
    (&["NIFTYCPSE"], "Nifty CPSE", &[("theme", "PSU")]),
    (&["NIFTYENERGY"], "Nifty Energy", &[("sector", "Oil, Gas & Consumable Fuels"), ("sector", "Power")]),
    (&["NIFTYEVNEWAGEAUTOMOTIVE"], "Nifty EV & New Age Automotive", &[("theme", "EV & Batteries")]),
    (&["NIFTYFINANCIALSERVICES", "NIFTYFINSERVICE"], "Nifty Financial Services", &[("sector", "Financial Services")]),
    (&["NIFTYFMCG"], "Nifty FMCG", &[("sector", "Fast Moving Consumer Goods")]),
    (&["NIFTYHEALTHCAREINDEX", "NIFTYHEALTHCARE"], "Nifty Healthcare", &[("sector", "Healthcare")]),
    (&["NIFTYHOUSING"], "Nifty Housing", &[("theme", "Housing & Building Materials")]),
    (&["NIFTYINDIACONSUMPTION", "NIFTYCONSUMPTION"], "Nifty India Consumption", &[]),
    (&["NIFTYINDIADEFENCE"], "Nifty India Defence", &[("theme", "Defence")]),
    (&["NIFTYINDIADIGITAL"], "Nifty India Digital", &[("theme", "Fintech & New-age Internet")]),
    (&["NIFTYINDIAMANUFACTURING"], "Nifty India Manufacturing", &[]),
    (&["NIFTYINDIARAILWAYSPSU"], "Nifty India Railways PSU", &[("theme", "Railways")]),
    (&["NIFTYINDIATOURISM"], "Nifty India Tourism", &[("theme", "Travel & Hospitality")]),
    (&["NIFTYINFRASTRUCTURE", "NIFTYINFRA"], "Nifty Infrastructure", &[("theme", "Infrastructure")]),
    (&["NIFTYIT"], "Nifty IT", &[("sector", "Information Technology")]),
    (&["NIFTYMEDIA"], "Nifty Media", &[("sector", "Media, Entertainment & Publication")]),
    (&["NIFTYMETAL"], "Nifty Metal", &[("sector", "Metals & Mining")]),
    (&["NIFTYMNC"], "Nifty MNC", &[]),
    (&["NIFTYOILGAS"], "Nifty Oil & Gas", &[("theme", "Oil & Gas")]),
    (&["NIFTYPHARMA"], "Nifty Pharma", &[("industry", "Pharmaceuticals")]),
    (&["NIFTYPRIVATEBANK"], "Nifty Private Bank", &[("industry", "Private Sector Bank")]),
    (&["NIFTYPSE"], "Nifty PSE", &[("theme", "PSU")]),
    (&["NIFTYPSUBANK"], "Nifty PSU Bank", &[("theme", "PSU Banks")]),
    (&["NIFTYREALTY"], "Nifty Realty", &[("sector", "Realty")]),
    (&["NIFTYSERVICESSECTOR"], "Nifty Services Sector", &[]),
    (&["NIFTYTRANSPORTATIONLOGISTICS"], "Nifty Transportation & Logistics", &[("theme", "Logistics")]),
];

/// A name with only its letters and digits, upper case: `Nifty Oil & Gas` is `NIFTYOILGAS`.
pub fn squash(name: &str) -> String {
    name.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect()
}

/// The NSE sector index a listed index's ticker is, if one shown.
fn nse_sector(ticker: &str) -> Option<&'static (&'static [&'static str], &'static str, &'static [(&'static str, &'static str)])> {
    let key = squash(ticker);
    NSE_SECTORS.iter().find(|(keys, _, _)| keys.contains(&key.as_str()))
}

/// Daily closes (days since the epoch, oldest first) thinned to what a
/// calendar return needs: the first close and each month's last. Closes not
/// above nought are left out. As `[ms, close]`, the close trimmed (`trim`).
pub fn month_closes(days: &[(i64, f64)]) -> Vec<(i64, f64)> {
    month_ends(days).into_iter().map(|(day, close)| (day * DAY_MS, trim(close))).collect()
}

/// As `month_closes`, kept as days and as they are: what a series thinned so is
/// thinned to the same again with more days after it (`month_ends(a ++ b)` is
/// `month_ends(month_ends(a) ++ b)`).
fn month_ends(days: &[(i64, f64)]) -> Vec<(i64, f64)> {
    let ok: Vec<(i64, f64)> = days.iter().copied().filter(|(_, c)| c.is_finite() && *c > 0.0).collect();
    let mut out: Vec<(i64, f64)> = Vec::new();
    for (i, &(day, close)) in ok.iter().enumerate() {
        let (y, m, _) = civil_from_days(day);
        let last_of_month = ok.get(i + 1).map_or(true, |&(next, _)| {
            let (ny, nm, _) = civil_from_days(next);
            (ny, nm) != (y, m)
        });
        if i == 0 || last_of_month {
            out.push((day, close));
        }
    }
    out
}

// ---------------------------------------------------------------- the broker's older closes

/// Overlap days a join is measured on at least (dhan_daily.rs: about 30 there are).
const MIN_OVERLAP: usize = 5;

/// How a join is checked past the overlap's agreement: an index's has no day
/// before it that moved 40% or more (no index has); a stock's none that looks
/// like a split or bonus (the broker adjusts its history, so one is an action it missed).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Check {
    Index,
    Stock,
}

/// The broker's closes before `days` (a market's NSE closes, days since the
/// epoch, oldest first), scaled to them as dhan_daily.rs `join` does, where
/// that join is sound: overlap days enough, none of them farther than 3% from
/// the ratio taken (`DISAGREE`: a step inside the overlap would otherwise put
/// a jump that never was at the join), and no big move `check` refuses. Else
/// none: the market's row starts where NSE's files do, as without the broker.
pub fn older_closes(older: &[Candle], days: &[(i64, f64)], check: Check) -> Vec<(i64, f64)> {
    let Some(&(first, _)) = days.first() else { return Vec::new() };
    if older.is_empty() {
        return Vec::new();
    }
    let head: Vec<Candle> = days.iter().take_while(|(d, _)| *d < first + 2 * dhan_daily::OVERLAP_DAYS).map(|&(d, c)| Candle { open_time: d * DAY_MS, open: c, high: c, low: c, close: c, ..Default::default() }).collect();
    let Some(j) = dhan_daily::join(older, &head, None) else { return Vec::new() };
    let r = &j.report;
    let moves = match check {
        Check::Index => r.moves.is_empty(),
        Check::Stock => r.moves.iter().all(|m| m.like.is_none()),
    };
    if r.overlap < MIN_OVERLAP || r.spread > dhan_daily::DISAGREE || !moves {
        return Vec::new();
    }
    j.bars.iter().filter(|c| c.close.is_finite() && c.close > 0.0).map(|c| (c.open_time.div_euclid(DAY_MS), c.close)).collect()
}

/// A market's daily closes, the broker's older ones before them where `older`
/// is given and the join is sound; and whether they were.
fn closes_of(b: &Bhavcopy, symbol: &str, older: Option<&DhanDaily>, check: Check) -> (Vec<(i64, f64)>, bool) {
    let days = b.daily_closes(symbol);
    let Some(store) = older else { return (days, false) };
    let mut before = older_closes(&store.read_passing(symbol), &days, check);
    if before.is_empty() {
        return (days, false);
    }
    before.extend(days);
    (before, true)
}

/// Stonky's group indices worked back before their first kept day, the way
/// bhavcopy.rs `GroupIndices` builds them: each day, each member's move from
/// its last close (taken at most ±25%), averaged over the members that traded
/// and had one, compounded; a day fewer than three traded keeps the level.
/// Members are added one at a time (`add`), so only the sums are held: a few
/// MB a group at most, whatever the stocks.
pub struct Extend {
    /// Each group's first kept day (days since the epoch): its days before it are worked out here.
    first: Vec<i64>,
    /// The first day a sum is kept for.
    base: i64,
    sums: Vec<Vec<f64>>,
    counts: Vec<Vec<u16>>,
}

impl Extend {
    pub fn new(first: Vec<i64>, base: i64) -> Self {
        let n = first.len();
        Self { first, base, sums: vec![Vec::new(); n], counts: vec![Vec::new(); n] }
    }

    /// A member's closes (days since the epoch, oldest first; NSE's own on and
    /// after its first day): each day's move counted in each of its `groups`
    /// before that group's first kept day.
    pub fn add(&mut self, groups: &[usize], closes: &[(i64, f64)]) {
        let mut last: Option<f64> = None;
        for &(day, close) in closes {
            if !close.is_finite() || close <= 0.0 {
                continue;
            }
            if let Some(prev) = last {
                let mv = (close / prev - 1.0).clamp(-GROUP_MOVE_CAP, GROUP_MOVE_CAP);
                for &g in groups {
                    let Some(&first) = self.first.get(g) else { continue };
                    if day >= first || day < self.base {
                        continue;
                    }
                    if self.sums[g].is_empty() {
                        let len = (first - self.base) as usize;
                        self.sums[g] = vec![0.0; len];
                        self.counts[g] = vec![0; len];
                    }
                    let i = (day - self.base) as usize;
                    self.sums[g][i] += mv;
                    self.counts[g][i] = self.counts[g][i].saturating_add(1);
                }
            }
            last = Some(close);
        }
    }

    /// Each group's closes before its first kept day, scaled so the level it
    /// ends on is where the kept index starts from (`GROUP_BASE`): the kept one
    /// goes on from it seamlessly. None for a group too few members ever traded in.
    pub fn finish(self) -> Vec<Vec<(i64, f64)>> {
        let base = self.base;
        self.sums
            .into_iter()
            .zip(self.counts)
            .map(|(sums, counts)| {
                let mut level = 1.0;
                let mut out = Vec::new();
                for (i, (s, n)) in sums.iter().zip(&counts).enumerate() {
                    if u32::from(*n) >= GROUP_MIN_MEMBERS {
                        level *= 1.0 + s / f64::from(*n);
                        out.push((base + i as i64, level));
                    }
                }
                let scale = if level.is_finite() && level > 0.0 { GROUP_BASE / level } else { return Vec::new() };
                out.into_iter().map(|(d, l)| (d, l * scale)).collect()
            })
            .collect()
    }
}

/// Every group's index worked back (`Extend`), thinned to month ends, by its
/// symbol; and how many stocks had older closes joined.
struct Back {
    newest: Option<i64>,
    built: u64,
    older_gen: u64,
    at: Instant,
    groups: Arc<HashMap<String, Vec<(i64, f64)>>>,
}

/// The groups' indices worked back, kept while the stocks are the same and the
/// broker's bars are too (or half an hour while the History download writes
/// them). Held while it is worked out: asked for by two sources at once, done once.
pub(crate) fn groups_back(stocks: &Bhavcopy, store: &DhanDaily) -> Arc<HashMap<String, Vec<(i64, f64)>>> {
    static BACK: std::sync::OnceLock<Mutex<Option<Back>>> = std::sync::OnceLock::new();
    let mut kept = BACK.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner());
    let (newest, built, older_gen) = (stocks.newest_day(), stocks.generation.load(std::sync::atomic::Ordering::Relaxed), store.generation());
    if let Some(b) = kept.as_ref().filter(|b| b.newest == newest && b.built == built && (b.older_gen == older_gen || b.at.elapsed() < KEEP)) {
        return b.groups.clone();
    }
    let at = Instant::now();
    let groups = Arc::new(work_groups_back(stocks, store));
    tracing::info!(groups = groups.len(), took_ms = at.elapsed().as_millis() as u64, "sector seasonality: Stonky's groups worked back with the broker's older closes");
    *kept = Some(Back { newest, built, older_gen, at, groups: groups.clone() });
    groups
}

pub(crate) fn work_groups_back(stocks: &Bhavcopy, store: &DhanDaily) -> HashMap<String, Vec<(i64, f64)>> {
    let mut symbols: Vec<String> = Vec::new();
    let mut first: Vec<i64> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for kind in ["sector", "industry", "theme"] {
        for (symbol, _) in stocks.groups_of(kind) {
            let Some(day) = stocks.first_day(&symbol).map(|t| t.div_euclid(DAY_MS)) else { continue };
            index.insert(symbol.clone(), symbols.len());
            symbols.push(symbol);
            first.push(day);
        }
    }
    if symbols.is_empty() {
        return HashMap::new();
    }
    let (y, m, d) = dhan_daily::DAILY_FLOOR;
    let mut extend = Extend::new(first.clone(), days_from_civil(y, m, d));
    let map = crate::sectors::Map::get();
    for (symbol, ticker, _) in stocks.listed_stocks() {
        let c = map.class_of(&ticker);
        let mut groups: Vec<usize> = Vec::new();
        let named = c.sector.iter().map(|n| ("sector", n)).chain(c.industry.iter().map(|n| ("industry", n))).chain(c.themes.iter().map(|n| ("theme", n)));
        for (kind, name) in named {
            if let Some(&g) = index.get(&crate::bhavcopy::group_symbol(kind, name)) {
                groups.push(g);
            }
        }
        let Some(until) = groups.iter().map(|&g| first[g]).max() else { continue };
        let older = store.read_passing(&symbol);
        // The days before its groups' first: NSE's (and, joined before them, the broker's).
        let closes = if older.is_empty() {
            stocks.closes_before(&symbol, until)
        } else {
            let days = stocks.daily_closes(&symbol);
            let mut all = older_closes(&older, &days, Check::Stock);
            all.extend(days.into_iter().take_while(|(d, _)| *d < until));
            all
        };
        extend.add(&groups, &closes);
    }
    symbols.into_iter().zip(extend.finish()).filter(|(_, v)| !v.is_empty()).map(|(s, v)| (s, month_ends(&v))).collect()
}

/// A group's closes: its index worked back (`back`, month ends) before its kept days.
pub(crate) fn with_back(back: Option<&HashMap<String, Vec<(i64, f64)>>>, symbol: &str, kept: Vec<(i64, f64)>) -> (Vec<(i64, f64)>, bool) {
    match back.and_then(|b| b.get(symbol)).filter(|v| !v.is_empty() && !kept.is_empty()) {
        Some(before) => {
            let from = kept[0].0;
            (before.iter().copied().take_while(|(d, _)| *d < from).chain(kept).collect(), true)
        }
        None => (kept, false),
    }
}

/// A close to four decimals, or, under one rupee (a penny stock's old close back-adjusted for
/// later splits and bonuses can be a fraction of a paisa), to six significant figures.
fn trim(close: f64) -> f64 {
    let decimals = if close >= 1.0 { 4 } else { (5 - close.log10().floor() as i32).clamp(4, 15) };
    let scale = 10f64.powi(decimals);
    (close * scale).round() / scale
}

fn closes_json(rows: &[(i64, f64)]) -> Value {
    Value::Array(rows.iter().map(|&(t, c)| json!([t, c])).collect())
}

#[derive(Deserialize)]
pub struct SourceAsk {
    source: Option<String>,
}

#[derive(Deserialize)]
pub struct StocksAsk {
    market: String,
}

/// The newest day read of the stocks' file and of the indices' file: an answer is
/// worked out again once either moves on.
type Stamp = (Option<i64>, Option<i64>);
type Kept = Mutex<HashMap<String, (Stamp, Instant, Bytes)>>;

fn kept() -> &'static Kept {
    static KEPT_ANSWERS: std::sync::OnceLock<Kept> = std::sync::OnceLock::new();
    KEPT_ANSWERS.get_or_init(Kept::default)
}

/// The newest days of both files: a series answer's NIFTY 50 row is the indices', its
/// sectors' rows may be the stocks'.
fn stamp(state: &AppState) -> Stamp {
    (store(state, Exch::Nse).and_then(|b| b.newest_day()), store(state, Exch::NseIndex).and_then(|b| b.newest_day()))
}

/// The answer kept for `key` while the files' newest days are the same and it is fresh; else worked out again (off the async threads).
/// `private`: an account's, with the broker's closes: kept by its browser alone.
async fn cached(key: String, newest: Stamp, private: bool, work: impl FnOnce() -> Result<Value, ApiError> + Send + 'static) -> ApiResult<Response> {
    if let Some((day, at, body)) = kept().lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        if *day == newest && at.elapsed() < KEEP {
            return Ok(answer(body.clone(), private));
        }
    }
    let value = tokio::task::spawn_blocking(work).await.map_err(|e| ApiError(axum::http::StatusCode::INTERNAL_SERVER_ERROR, format!("sector seasonality: {e}")))??;
    let body = Bytes::from(serde_json::to_vec(&value).map_err(|e| ApiError(axum::http::StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?);
    let mut map = kept().lock().unwrap_or_else(|e| e.into_inner());
    if map.len() >= KEPT || map.values().map(|(_, _, b)| b.len()).sum::<usize>() + body.len() > KEPT_BYTES {
        map.clear();
    }
    map.insert(key, (newest, Instant::now(), body.clone()));
    Ok(answer(body, private))
}

/// Anyone's answer may be kept by a cache between; an account's (the broker's closes in it) by its browser alone.
fn answer(body: Bytes, private: bool) -> Response {
    if private {
        return ([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "private, max-age=300"), (header::VARY, "x-tradoor-session")], body).into_response();
    }
    ([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "public, max-age=300"), (header::VARY, "x-tradoor-session")], body).into_response()
}

/// The broker's older daily bars, to a signed-in account only (they are its broker's data); and whether it is one.
fn older_for(state: &AppState, headers: &HeaderMap) -> (bool, Option<Arc<DhanDaily>>) {
    let account = crate::brokers::account_of(state, headers).is_some();
    (account, account.then(dhan_daily::handle).flatten())
}

/// What an answer says of the older closes: `off` (not an account's), `some`, or `waiting` (none fetched yet).
fn older_word(account: bool, any: bool) -> &'static str {
    match (account, any) {
        (false, _) => "off",
        (true, true) => "some",
        (true, false) => "waiting",
    }
}

fn store(state: &AppState, exch: Exch) -> Option<Arc<Bhavcopy>> {
    state.indices.exchange(exch).cloned()
}

/// `GET /api/sector-seasonality?source=nse|sector|industry|theme`.
pub async fn series(State(state): State<AppState>, headers: HeaderMap, Query(ask): Query<SourceAsk>) -> ApiResult<Response> {
    let source = ask.source.unwrap_or_else(|| "nse".into());
    if !["nse", "sector", "industry", "theme"].contains(&source.as_str()) {
        return Err(ApiError::bad_request("source: nse, sector, industry or theme"));
    }
    let indices = store(&state, Exch::NseIndex);
    let stocks = store(&state, Exch::Nse);
    let from = if source == "nse" { indices.clone() } else { stocks.clone() };
    let Some(from) = from else {
        return Err(ApiError::bad_request("this server does not read NSE's Bhavcopy (TRADOOR_BHAVCOPY)"));
    };
    let newest = from.newest_day();
    let nifty_newest = indices.as_ref().and_then(|b| b.newest_day());
    let (account, older) = older_for(&state, &headers);
    cached(format!("series:{source}:{account}"), stamp(&state), account, move || {
        let older = older.as_deref();
        let (nifty, nifty_older) = indices.as_ref().map(|b| closes_of(b, NIFTY, older, Check::Index)).unwrap_or_default();
        let nifty = month_closes(&nifty);
        let mut out: Vec<Value> = Vec::new();
        let mut any_older = nifty_older;
        if source == "nse" {
            let mut seen = std::collections::HashSet::new();
            for (symbol, ticker, _) in from.listed_stocks() {
                let Some((_, name, groups)) = nse_sector(&ticker) else { continue };
                // One series a sector index, whichever of its names was read.
                if !seen.insert(*name) {
                    continue;
                }
                let (days, joined) = closes_of(&from, &symbol, older, Check::Index);
                let closes = month_closes(&days);
                if closes.is_empty() {
                    continue;
                }
                any_older |= joined;
                let groups: Vec<Value> = groups.iter().map(|(k, n)| json!([k, n])).collect();
                out.push(json!({ "name": name, "market": format!("index:{symbol}"), "closes": closes_json(&closes), "groups": groups }));
            }
        } else {
            let back = older.map(|o| groups_back(&from, o));
            for (symbol, name) in from.groups_of(&source) {
                let (days, joined) = with_back(back.as_deref(), &symbol, from.daily_closes(&symbol));
                let closes = month_closes(&days);
                if closes.is_empty() {
                    continue;
                }
                any_older |= joined;
                out.push(json!({ "name": name, "market": format!("index:{symbol}"), "closes": closes_json(&closes), "groups": [[source, name]] }));
            }
        }
        out.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
        Ok(json!({
            "source": source,
            "asOf": newest.map(|d| d * DAY_MS),
            "niftyAsOf": nifty_newest.map(|d| d * DAY_MS),
            "nseFrom": from.first_fetched() * DAY_MS,
            "older": older_word(account, any_older),
            "nifty": { "name": "Nifty 50", "market": format!("index:{NIFTY}"), "closes": closes_json(&nifty) },
            "series": out,
        }))
    })
    .await
}

/// The Stonky groups whose stocks stand for a series' members: its own, or an NSE index's match.
fn groups_for(market: &str, stocks: &Bhavcopy, indices: Option<&Bhavcopy>) -> Option<(String, Vec<(String, String)>)> {
    let symbol = market.strip_prefix("index:")?;
    if symbol.ends_with("_SX") {
        for kind in ["sector", "industry", "theme"] {
            if let Some((_, name)) = stocks.groups_of(kind).into_iter().find(|(s, _)| s == symbol) {
                return Some((name.clone(), vec![(kind.to_string(), name)]));
            }
        }
        return None;
    }
    let (_, ticker, _) = indices?.listed_stocks().into_iter().find(|(s, _, _)| s == symbol)?;
    let (_, name, groups) = nse_sector(&ticker)?;
    Some((name.to_string(), groups.iter().map(|(k, n)| (k.to_string(), n.to_string())).collect()))
}

/// Whether a stock of this class is in any of the groups.
fn in_groups(class: &crate::sectors::Class, groups: &[(String, String)]) -> bool {
    groups.iter().any(|(kind, name)| match kind.as_str() {
        "sector" => class.sector.as_deref() == Some(name),
        "industry" => class.industry.as_deref() == Some(name),
        _ => class.themes.iter().any(|t| t == name),
    })
}

/// The members' rows (those with none left out) up to `cap`, how many members there are,
/// and whether some were left out for the cap: never cut without saying so.
fn up_to<T>(members: Vec<T>, cap: usize, mut row: impl FnMut(T) -> Option<Value>) -> (Vec<Value>, usize, bool) {
    let total = members.len();
    let mut out = Vec::new();
    let mut capped = false;
    for m in members {
        if out.len() >= cap {
            capped = true;
            break;
        }
        out.extend(row(m));
    }
    (out, total, capped)
}

/// `GET /api/sector-seasonality/stocks?market=index:SEC_HEALTHCARE_SX`.
pub async fn stocks(State(state): State<AppState>, headers: HeaderMap, Query(ask): Query<StocksAsk>) -> ApiResult<Response> {
    if ask.market.len() > 80 {
        return Err(ApiError::bad_request("market: too long"));
    }
    let Some(stocks) = store(&state, Exch::Nse) else {
        return Err(ApiError::bad_request("this server does not read NSE's Bhavcopy (TRADOOR_BHAVCOPY)"));
    };
    let indices = store(&state, Exch::NseIndex);
    let Some((name, groups)) = groups_for(&ask.market, &stocks, indices.as_deref()) else {
        return Err(ApiError::not_found("no such sector, industry, theme or NSE sector index"));
    };
    let newest = stocks.newest_day();
    let market = ask.market.clone();
    let (account, older) = older_for(&state, &headers);
    cached(format!("stocks:{market}:{account}"), stamp(&state), account, move || {
        let older = older.as_deref();
        let map = crate::sectors::Map::get();
        let members = if groups.is_empty() { Vec::new() } else { stocks.listed_stocks().into_iter().filter(|(_, ticker, _)| in_groups(&map.class_of(ticker), &groups)).collect() };
        let (out, total, capped) = up_to(members, MAX_STOCKS, |(symbol, ticker, company)| {
            let closes = month_closes(&closes_of(&stocks, &symbol, older, Check::Stock).0);
            (!closes.is_empty()).then(|| json!({ "market": format!("index:{symbol}"), "ticker": ticker, "name": company, "closes": closes_json(&closes) }))
        });
        let groups: Vec<Value> = groups.iter().map(|(k, n)| json!([k, n])).collect();
        Ok(json!({ "market": market, "name": name, "groups": groups, "asOf": newest.map(|d| d * DAY_MS), "nseFrom": stocks.first_fetched() * DAY_MS, "total": total, "capped": capped, "stocks": out }))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tradoor_core::time::days_from_civil;

    fn d(y: i64, m: u32, day: u32) -> i64 {
        days_from_civil(y, m, day)
    }

    #[test]
    fn a_months_last_close_and_the_first_are_kept() {
        let days = vec![(d(2024, 1, 2), 100.0), (d(2024, 1, 3), 101.0), (d(2024, 1, 31), 102.0), (d(2024, 2, 1), 103.0), (d(2024, 2, 29), 104.5), (d(2024, 3, 1), 105.0)];
        let got = month_closes(&days);
        assert_eq!(got, vec![(d(2024, 1, 2) * DAY_MS, 100.0), (d(2024, 1, 31) * DAY_MS, 102.0), (d(2024, 2, 29) * DAY_MS, 104.5), (d(2024, 3, 1) * DAY_MS, 105.0)]);
    }

    #[test]
    fn a_lone_first_day_is_both_and_kept_once() {
        let days = vec![(d(2024, 1, 31), 100.0), (d(2024, 2, 1), 101.0)];
        assert_eq!(month_closes(&days), vec![(d(2024, 1, 31) * DAY_MS, 100.0), (d(2024, 2, 1) * DAY_MS, 101.0)]);
        assert!(month_closes(&[]).is_empty());
    }

    #[test]
    fn bad_closes_are_left_out() {
        let days = vec![(d(2024, 1, 2), 0.0), (d(2024, 1, 3), f64::NAN), (d(2024, 1, 4), 50.0), (d(2024, 1, 31), -1.0)];
        assert_eq!(month_closes(&days), vec![(d(2024, 1, 4) * DAY_MS, 50.0)]);
    }

    /// A penny stock's old closes, back-adjusted for later splits and bonuses, can be a
    /// fraction of a paisa: sent to a few significant figures, not four decimals, else its
    /// returns are wrong (or its close nought, dropped).
    #[test]
    fn tiny_adjusted_closes_keep_their_figures() {
        let days = vec![(d(2016, 1, 4), 0.000_123_4), (d(2016, 1, 29), 0.000_180_2), (d(2016, 2, 29), 0.000_04)];
        let got = month_closes(&days);
        assert_eq!(got.len(), 3);
        let ret = got[1].1 / got[0].1 - 1.0;
        assert!((ret - (0.000_180_2 / 0.000_123_4 - 1.0)).abs() < 1e-4, "{got:?}");
        assert!(got.iter().all(|(_, c)| *c > 0.0), "{got:?}");
        // Ordinary closes as before: to four decimals.
        assert_eq!(month_closes(&[(d(2024, 1, 2), 22_123.456_78)])[0].1, 22_123.4568);
    }

    #[test]
    fn nse_names_over_the_years_are_one_sector() {
        assert_eq!(nse_sector("Nifty Oil & Gas").map(|s| s.1), Some("Nifty Oil & Gas"));
        assert_eq!(nse_sector("NIFTY FIN SERVICE").map(|s| s.1), Some("Nifty Financial Services"));
        assert_eq!(nse_sector("Nifty Healthcare Index").map(|s| s.1), Some("Nifty Healthcare"));
        assert!(nse_sector("Nifty 50").is_none());
        assert!(nse_sector("Nifty Midcap 100").is_none());
    }

    /// Every Stonky group an NSE index points to is one the sector files name.
    #[test]
    fn nse_matches_name_real_groups() {
        let csv = |s: &str| s.lines().skip(1).map(str::to_string).collect::<Vec<_>>();
        let sectors = csv(include_str!("../../../assets/sectors/industry-sectors.csv"));
        let themes = csv(include_str!("../../../assets/sectors/themes.csv"));
        for (_, nse, groups) in NSE_SECTORS {
            for (kind, name) in *groups {
                let found = match *kind {
                    "sector" => sectors.iter().any(|l| l.ends_with(&format!(",{name}")) || l.ends_with(&format!(",\"{name}\""))),
                    "industry" => sectors.iter().any(|l| l.starts_with(&format!("{name},"))),
                    _ => themes.iter().any(|l| l.starts_with(&format!("{name},"))),
                };
                assert!(found, "{nse}: no {kind} named {name}");
            }
        }
    }

    /// A group bigger than the cap is not cut silently: the answer says it was, and of how many.
    #[test]
    fn a_list_past_the_cap_says_so() {
        let (out, total, capped) = up_to((0..10).collect(), 4, |i| (i != 1).then(|| json!(i)));
        assert_eq!((out, total, capped), (vec![json!(0), json!(2), json!(3), json!(4)], 10, true));
        // Under the cap, nothing left out for it, though a stock without closes is.
        let (out, total, capped) = up_to((0..3).collect(), 4, |i| (i != 1).then(|| json!(i)));
        assert_eq!((out.len(), total, capped), (2, 3, false));
        // Exactly the cap: not capped.
        assert!(!up_to((0..4).collect(), 4, |i| Some(json!(i))).2);
    }

    /// The NIFTY 50 row comes from the indices' file: a new one read is a new answer, even
    /// while the stocks' newest day is the same (a sectors answer was kept half an hour).
    #[tokio::test]
    async fn a_new_index_day_is_a_new_answer() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static WORKED: AtomicUsize = AtomicUsize::new(0);
        let work = || {
            WORKED.fetch_add(1, Ordering::SeqCst);
            Ok(json!(1))
        };
        let key = "test:a-new-index-day".to_string();
        cached(key.clone(), (Some(100), Some(99)), false, work).await.unwrap();
        cached(key.clone(), (Some(100), Some(99)), false, work).await.unwrap();
        assert_eq!(WORKED.load(Ordering::SeqCst), 1);
        cached(key.clone(), (Some(100), Some(100)), false, work).await.unwrap();
        assert_eq!(WORKED.load(Ordering::SeqCst), 2);
        cached(key, (Some(101), Some(100)), false, work).await.unwrap();
        assert_eq!(WORKED.load(Ordering::SeqCst), 3);
    }

    fn candle(day: i64, close: f64) -> Candle {
        Candle { open_time: day * DAY_MS, open: close, high: close, low: close, close, volume: 1_000.0, ..Default::default() }
    }

    /// NSE's closes from day 100; the broker's from day 80 to 110, at half NSE's level (adjusted another way).
    fn pair(step_at: Option<i64>) -> (Vec<Candle>, Vec<(i64, f64)>) {
        let nse: Vec<(i64, f64)> = (100..140).map(|d| (d, 200.0 + d as f64)).collect();
        let older: Vec<Candle> = (80..110).map(|d| candle(d, (200.0 + d as f64) / 2.0 * if step_at.is_some_and(|s| d >= s) { 1.1 } else { 1.0 })).collect();
        (older, nse)
    }

    #[test]
    fn older_closes_go_before_nse_s_scaled_to_meet_them() {
        let (older, nse) = pair(None);
        let got = older_closes(&older, &nse, Check::Index);
        assert_eq!(got.len(), 20, "only the days before NSE's first");
        assert_eq!(got[0], (80, 280.0));
        assert_eq!(got.last().copied(), Some((99, 299.0)), "seamless with NSE's 300 the day after");
        // Nothing older kept, or no NSE days: none.
        assert!(older_closes(&[], &nse, Check::Index).is_empty());
        assert!(older_closes(&older, &[], Check::Index).is_empty());
        // Too few overlap days to measure the join on: none.
        assert!(older_closes(&older[..23], &nse, Check::Index).is_empty());
        assert_eq!(older_closes(&older[..25], &nse, Check::Index).len(), 20);
    }

    /// A step inside the overlap (one side adjusted for an action the other was not):
    /// the median ratio would put a 10% jump that never was at the join. Not joined.
    #[test]
    fn a_join_with_a_step_in_its_overlap_is_refused() {
        let (older, nse) = pair(Some(104));
        assert!(older_closes(&older, &nse, Check::Index).is_empty());
        assert!(older_closes(&older, &nse, Check::Stock).is_empty());
        // A step before the join is a move of the series' own, not the join's: kept.
        let (older, nse) = pair(Some(90));
        assert_eq!(older_closes(&older, &nse, Check::Index).len(), 20);
    }

    #[test]
    fn big_moves_before_the_join_are_checked() {
        // A day halving: an index never did; a stock's looks like a 1:1 bonus the broker missed.
        let (mut older, nse) = pair(None);
        for c in older.iter_mut().take(10) {
            c.close *= 2.0;
        }
        assert!(older_closes(&older, &nse, Check::Index).is_empty());
        assert!(older_closes(&older, &nse, Check::Stock).is_empty());
        // A stock's crash of 45%, like no split or bonus: its own, kept.
        let (mut older, nse) = pair(None);
        for c in older.iter_mut().take(10) {
            c.close /= 0.55;
        }
        assert!(older_closes(&older, &nse, Check::Index).is_empty());
        assert_eq!(older_closes(&older, &nse, Check::Stock).len(), 20);
    }

    /// Seven stocks over 60 days: one starting late, one with days missing, one bad
    /// print. Worked back from the day NSE's files start (`k`) and joined to the index
    /// kept from it, each group is the index GroupIndices builds over every day, to a
    /// constant: the same definition, chained daily, not an average of month returns.
    #[test]
    fn groups_worked_back_are_the_kept_index_s_own_definition() {
        let k = 25;
        let close = |s: usize, d: i64| -> Option<f64> {
            let x = d as f64;
            match s {
                4 if d < 15 => None,      // starts late
                5 if (5..9).contains(&d) => None, // days missing
                6 if d < 30 => None,      // starts after NSE's files do
                3 if d == 12 => Some(400.0), // a bad print, taken as +25%
                _ => Some(100.0 + (s as f64 + 1.0) * (x * 0.37 + s as f64).sin() * 6.0 + x * 0.1 * s as f64),
            }
        };
        let member: Vec<(usize, Vec<String>)> = vec![
            (0, vec!["A".into(), "B".into()]),
            (1, vec!["A".into(), "B".into()]),
            (2, vec!["A".into()]),
            (3, vec!["A".into()]),
            (4, vec!["A".into(), "B".into(), "C".into()]),
            (5, vec!["A".into(), "C".into()]),
            (6, vec!["C".into()]),
        ];
        let day_rows = |from: i64| -> Vec<(i64, Vec<(usize, f64)>)> { (from..60).map(|d| (d, (0..7).filter_map(|s| close(s, d).map(|c| (s, c))).collect())).collect() };
        let ideal = crate::bhavcopy::GroupIndices::closes_for_test(&member, &day_rows(0));
        let kept = crate::bhavcopy::GroupIndices::closes_for_test(&member, &day_rows(k));
        let names = ["A", "B", "C"];
        let first: Vec<i64> = names.iter().map(|n| kept[*n][0].0).collect();
        assert_eq!(first, [k + 1, k + 1, 31], "the kept index's first day: its stocks' second, or once three have a close before");
        let mut ext = Extend::new(first, -10);
        for (s, groups) in &member {
            let gi: Vec<usize> = groups.iter().map(|g| names.iter().position(|n| n == g).unwrap()).collect();
            let closes: Vec<(i64, f64)> = (0..60).filter_map(|d| close(*s, d).map(|c| (d, c))).collect();
            ext.add(&gi, &closes);
        }
        let back = ext.finish();
        for (g, name) in names.iter().enumerate() {
            let joined: Vec<(i64, f64)> = back[g].iter().copied().chain(kept[*name].iter().copied()).collect();
            let want = &ideal[*name];
            assert_eq!(joined.iter().map(|p| p.0).collect::<Vec<_>>(), want.iter().map(|p| p.0).collect::<Vec<_>>(), "{name}: the same days");
            let r0 = joined[0].1 / want[0].1;
            for (j, w) in joined.iter().zip(want) {
                assert!((j.1 / w.1 / r0 - 1.0).abs() < 1e-12, "{name} day {}: {} vs {}", j.0, j.1 / r0, w.1);
            }
        }
        assert_eq!(back[1][0].0, 16, "B: from the day its third stock had a close before");
        assert!(back[2].is_empty(), "C: never three stocks before NSE's files: nothing worked back");
        assert!((back[0].last().unwrap().1 - GROUP_BASE).abs() < 1e-9, "ends where the kept index starts from");
    }

    #[test]
    fn days_before_the_floor_are_left_out() {
        let mut ext = Extend::new(vec![10], 5);
        let closes: Vec<(i64, f64)> = (0..12).map(|d| (d, 100.0 + d as f64)).collect();
        for _ in 0..3 {
            ext.add(&[0], &closes);
        }
        assert_eq!(ext.finish()[0].iter().map(|p| p.0).collect::<Vec<_>>(), [5, 6, 7, 8, 9]);
    }

    #[test]
    fn a_group_s_worked_back_closes_go_before_its_kept_ones() {
        let kept = vec![(100, 1_010.0), (101, 1_020.0)];
        let mut back = HashMap::new();
        back.insert("SEC_X_SX".to_string(), vec![(40, 700.0), (99, 1_000.0), (100, 999.0)]);
        assert_eq!(with_back(Some(&back), "SEC_X_SX", kept.clone()), (vec![(40, 700.0), (99, 1_000.0), (100, 1_010.0), (101, 1_020.0)], true));
        assert_eq!(with_back(Some(&back), "SEC_Y_SX", kept.clone()), (kept.clone(), false));
        assert_eq!(with_back(None, "SEC_X_SX", kept.clone()), (kept, false), "not an account's: NSE's alone");
        assert_eq!(with_back(Some(&back), "SEC_X_SX", Vec::new()), (Vec::new(), false));
    }

    /// Kept as month ends, a series worked back thins with the kept days after it as the whole would.
    #[test]
    fn month_ends_thin_alike_in_parts() {
        let a: Vec<(i64, f64)> = (d(2017, 11, 20)..d(2018, 1, 1)).map(|x| (x, x as f64)).collect();
        let b: Vec<(i64, f64)> = (d(2018, 1, 1)..d(2018, 3, 5)).map(|x| (x, x as f64)).collect();
        let whole = month_ends(&[a.clone(), b.clone()].concat());
        assert_eq!(month_ends(&[month_ends(&a), b].concat()), whole);
    }

    #[test]
    fn the_answer_says_what_older_closes_are_in_it() {
        assert_eq!(older_word(false, true), "off");
        assert_eq!(older_word(true, false), "waiting");
        assert_eq!(older_word(true, true), "some");
    }

    #[test]
    fn a_stock_is_in_a_group_by_its_class() {
        let c = crate::sectors::Class { industry: Some("Private Sector Bank".into()), sector: Some("Financial Services".into()), themes: vec!["Banks".into()] };
        assert!(in_groups(&c, &[("industry".into(), "Private Sector Bank".into())]));
        assert!(in_groups(&c, &[("theme".into(), "PSU".into()), ("theme".into(), "Banks".into())]));
        assert!(in_groups(&c, &[("sector".into(), "Financial Services".into())]));
        assert!(!in_groups(&c, &[("sector".into(), "Healthcare".into())]));
        assert!(!in_groups(&c, &[]));
    }
}
