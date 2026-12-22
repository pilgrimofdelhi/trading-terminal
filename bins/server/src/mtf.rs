//! The MTF (margin trading facility) eligibility list: which NSE stocks a
//! broker will fund, and at what leverage. `GET /api/mtf` and
//! `POST /api/mtf/upload`.
//!
//! **Source.** Dhan's instrument list for NSE equities
//! (`https://api.dhan.co/v2/instrument/NSE_EQ`, public, no token; see
//! docs/brokers/dhan-api.md §2) carries an `MTF_LEVERAGE` column: a stock with
//! leverage above 1× is on Dhan's MTF list. It is read once a day after Dhan
//! refreshes it (~08:20 IST), unless a list was already saved that IST day.
//! `TRADOOR_MTF_URL` names another URL in the same format, or `off` to read
//! none. dhan.co/mtf-stocks-list itself is a web page and is never scraped.
//!
//! **Upload.** The server's owner (`brokers::Caller`) can upload a list instead (or as well): a CSV with a
//! symbol, ISIN or company-name column and an optional leverage or margin %
//! column, a plain list of symbols one per line, or Dhan's instrument CSV
//! itself. Rows are matched to the NSE tickers of the bhavcopy's
//! `stocks.json` (`M&M`, `BAJAJ-AUTO`); those that match none are answered.
//!
//! **Storage.** `{data}/mtf/{YYYYMMDD}.json`, one a day (IST), and
//! `current.json`, the latest; each holds what `GET /api/mtf` answers.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{header, HeaderMap};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::api::{ApiError, ApiResult, AppState};
use crate::dns::Doh;

/// The most an uploaded list may be.
pub const MAX_UPLOAD: usize = 4 * 1024 * 1024;

/// Dhan's NSE equities, with `MTF_LEVERAGE`: about 1.6 MB.
const DHAN_NSE_EQ: &str = "https://api.dhan.co/v2/instrument/NSE_EQ";
/// The most a fetched list may be (Dhan's whole detailed master is ~36 MB).
const MAX_FETCH: usize = 64 * 1024 * 1024;
/// Dhan writes the day's file at about 08:20 IST: read it after 08:40.
const FETCH_AFTER_MIN: i64 = 8 * 60 + 40;
const IST_MS: i64 = 330 * 60_000;
const DAY_MS: i64 = 86_400_000;
/// How many unmatched rows an upload answers with.
const MAX_UNMATCHED: usize = 200;

/// A stock on the list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// How many times the margin the broker funds (`4.5` = 22% margin); absent when the list gave none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leverage: Option<f64>,
    /// The app's symbol of the ticker (`M_M_NS`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
}

/// One day's list, as kept and as served.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct List {
    /// The IST day it was saved, `YYYY-MM-DD`.
    pub as_of: String,
    /// `dhan` (read from Dhan's instrument list) or `upload`.
    pub source: String,
    pub count: usize,
    /// When it was saved, ms since the epoch.
    #[serde(default)]
    pub saved_at: i64,
    /// By NSE ticker (`M&M`).
    pub stocks: BTreeMap<String, Entry>,
}

pub struct Mtf {
    dir: PathBuf,
    /// The bhavcopy's NSE listing: `{data}/bhavcopy/nse/stocks.json`.
    listing: PathBuf,
    current: RwLock<Option<List>>,
}

impl Mtf {
    /// The kept list, and the daily read from Dhan unless `TRADOOR_MTF_URL` is `off`.
    pub fn open(data_dir: &Path, doh: &Arc<Doh>) -> Arc<Self> {
        let me = Arc::new(Self::new(data_dir));
        let url = std::env::var("TRADOOR_MTF_URL").unwrap_or_else(|_| DHAN_NSE_EQ.to_string());
        let url = url.trim();
        if url.is_empty() || url.eq_ignore_ascii_case("off") {
            tracing::info!("mtf: no daily read (TRADOOR_MTF_URL is off); uploads only");
        } else {
            me.start(url.to_string(), doh.clone());
        }
        me
    }

    fn new(data_dir: &Path) -> Self {
        let dir = data_dir.join("mtf");
        let current = std::fs::read(dir.join("current.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
        Self { dir, listing: data_dir.join("bhavcopy").join("nse").join("stocks.json"), current: RwLock::new(current) }
    }

    fn start(self: &Arc<Self>, url: String, doh: Arc<Doh>) {
        let me = self.clone();
        tokio::spawn(async move {
            let http = match reqwest::Client::builder().dns_resolver(doh.resolver()).user_agent(concat!("tradoor/", env!("CARGO_PKG_VERSION"))).timeout(Duration::from_secs(120)).build() {
                Ok(h) => h,
                Err(e) => return tracing::warn!(error = %e, "mtf: no http client"),
            };
            loop {
                if me.due(tradoor_store::now_ms()) {
                    match me.fetch(&http, &url).await {
                        Ok(n) => tracing::info!(stocks = n, "mtf: read the day's list"),
                        Err(e) => tracing::warn!(error = %e, "mtf: reading the list failed; trying again in half an hour"),
                    }
                }
                tokio::time::sleep(Duration::from_secs(30 * 60)).await;
            }
        });
    }

    /// Nothing kept at all, or nothing saved today (IST) and Dhan has written today's file.
    fn due(&self, now: i64) -> bool {
        let Some(list) = self.current.read().unwrap_or_else(|e| e.into_inner()).as_ref().map(|l| l.as_of.clone()) else { return true };
        let ist = now + IST_MS;
        list != ist_day(now) && ist.rem_euclid(DAY_MS) / 60_000 >= FETCH_AFTER_MIN
    }

    async fn fetch(&self, http: &reqwest::Client, url: &str) -> anyhow::Result<usize> {
        let res = http.get(url).send().await?.error_for_status()?;
        if res.content_length().is_some_and(|n| n as usize > MAX_FETCH) {
            anyhow::bail!("the list is larger than {MAX_FETCH} bytes");
        }
        let body = res.bytes().await?;
        let parsed = parse(&decode(&body));
        if parsed.format != Format::Dhan {
            anyhow::bail!("{url} is not Dhan's instrument list (no MTF_LEVERAGE column)");
        }
        let outcome = self.save(&parsed, "dhan", tradoor_store::now_ms()).map_err(|e| anyhow::anyhow!(e.1))?;
        if !outcome.unmatched.is_empty() {
            tracing::debug!(unmatched = outcome.unmatched.len(), "mtf: Dhan's tickers not in the bhavcopy");
        }
        Ok(outcome.count)
    }

    /// The NSE stocks the bhavcopy lists; empty before its first build.
    fn stocks(&self) -> Stocks {
        #[derive(Deserialize)]
        struct File {
            stocks: Vec<Listed>,
        }
        let file: Option<File> = std::fs::read(&self.listing).ok().and_then(|b| serde_json::from_slice(&b).ok());
        Stocks::new(file.map(|f| f.stocks).unwrap_or_default())
    }

    /// Matches the rows, and keeps the list as the day's and the current one.
    /// Fails, keeping nothing, when no row matches.
    fn save(&self, parsed: &Parsed, source: &str, now: i64) -> ApiResult<Outcome> {
        let stocks = self.stocks();
        let mut list = BTreeMap::new();
        let mut unmatched = Vec::new();
        for row in &parsed.rows {
            match stocks.find(row) {
                Some((ticker, symbol)) => {
                    list.insert(ticker, Entry { leverage: row.leverage, symbol: Some(symbol) });
                }
                None => unmatched.push(row.text.clone()),
            }
        }
        if list.is_empty() {
            let some: Vec<&str> = unmatched.iter().take(5).map(String::as_str).collect();
            return Err(ApiError::bad_request(if parsed.rows.is_empty() {
                "found no stocks in it: give a CSV with a Symbol (or ISIN, or company name) column, or one NSE symbol a line".to_string()
            } else {
                format!("none of its {} rows is an NSE stock (such as {}): is it an NSE list?", parsed.rows.len(), some.join(", "))
            }));
        }
        let day = ist_day(now);
        let list = List { as_of: day.clone(), source: source.to_string(), count: list.len(), saved_at: now, stocks: list };
        let body = serde_json::to_vec(&list).map_err(anyhow::Error::from)?;
        write(&self.dir, &format!("{}.json", day.replace('-', "")), &body)?;
        write(&self.dir, "current.json", &body)?;
        let outcome = Outcome { count: list.count, as_of: day, unmatched };
        *self.current.write().unwrap_or_else(|e| e.into_inner()) = Some(list);
        Ok(outcome)
    }

    /// A market (`index:M_M_NS` or `M_M_NS`) on the current list: `None` when
    /// it is not on it, else its leverage when the list gave one (paper trading's carry review).
    pub fn lookup(&self, market: &str) -> Option<Option<f64>> {
        let symbol = market.strip_prefix("index:").unwrap_or(market);
        let current = self.current.read().unwrap_or_else(|e| e.into_inner());
        current.as_ref()?.stocks.values().find(|e| e.symbol.as_deref() == Some(symbol)).map(|e| e.leverage)
    }

    /// What `GET /api/mtf` answers.
    fn answer(&self) -> Value {
        match self.current.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
            Some(l) => json!({ "asOf": l.as_of, "source": l.source, "count": l.count, "savedAt": l.saved_at, "stocks": l.stocks }),
            None => json!({ "asOf": null, "source": null, "count": 0, "stocks": {} }),
        }
    }

    /// An upload, from the server's owner only.
    fn take(&self, caller: crate::brokers::Caller, body: &[u8], now: i64) -> ApiResult<Value> {
        if caller == crate::brokers::Caller::Unknown {
            crate::brokers::owner_only(caller, None, "upload the MTF list")?;
        }
        if caller != crate::brokers::Caller::Owner {
            return Err(ApiError::forbidden("only this server's owner may upload the MTF list"));
        }
        let text = decode(body);
        if text.trim().is_empty() {
            return Err(ApiError::bad_request("the file is empty"));
        }
        let parsed = parse(&text);
        let out = self.save(&parsed, "upload", now)?;
        let format = match parsed.format {
            Format::Dhan => "dhan",
            Format::Csv => "csv",
            Format::Lines => "lines",
        };
        Ok(json!({
            "saved": true,
            "asOf": out.as_of,
            "count": out.count,
            "matched": parsed.rows.len() - out.unmatched.len(),
            "unmatchedCount": out.unmatched.len(),
            "unmatched": out.unmatched.iter().take(MAX_UNMATCHED).collect::<Vec<_>>(),
            "skipped": parsed.skipped,
            "format": format,
        }))
    }
}

struct Outcome {
    count: usize,
    as_of: String,
    unmatched: Vec<String>,
}

fn write(dir: &Path, name: &str, body: &[u8]) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = tradoor_brokers::config::unique_tmp(&dir.join(name));
    std::fs::write(&tmp, body)?;
    std::fs::rename(&tmp, dir.join(name))?;
    Ok(())
}

/// `GET /api/mtf`: `{asOf, source, count, stocks:{TICKER:{leverage?, symbol}}}`; `asOf` null with no list yet.
pub async fn current(State(state): State<AppState>) -> Response {
    ([(header::CACHE_CONTROL, "public, max-age=300")], Json(state.mtf.answer())).into_response()
}

/// `POST /api/mtf/upload`: a broker's MTF list as CSV or one symbol a line;
/// the server's owner only (`brokers::caller_of`).
/// Answers `{saved, asOf, count, matched, unmatched:[...], unmatchedCount, skipped, format}`.
pub async fn upload(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> ApiResult<Json<Value>> {
    let (caller, _) = crate::brokers::caller_of(&state, &headers).await;
    state.mtf.take(caller, &body, tradoor_store::now_ms()).map(Json)
}

// ---------------------------------------------------------------- days

/// `YYYY-MM-DD` of the IST day at `ms`.
fn ist_day(ms: i64) -> String {
    let (y, m, d) = civil((ms + IST_MS).div_euclid(DAY_MS));
    format!("{y:04}-{m:02}-{d:02}")
}

/// Days since the epoch as a calendar date (Howard Hinnant's).
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

// ---------------------------------------------------------------- matching

#[derive(Deserialize)]
struct Listed {
    symbol: String,
    ticker: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    isin: String,
}

/// The NSE stocks a row can be matched to.
struct Stocks {
    /// Ticker → symbol.
    by_ticker: HashMap<String, String>,
    /// Symbol → ticker.
    by_symbol: HashMap<String, String>,
    by_isin: HashMap<String, String>,
    by_name: HashMap<String, String>,
}

impl Stocks {
    fn new(listed: Vec<Listed>) -> Self {
        let mut s = Self { by_ticker: HashMap::new(), by_symbol: HashMap::new(), by_isin: HashMap::new(), by_name: HashMap::new() };
        for l in listed {
            s.by_symbol.insert(l.symbol.clone(), l.ticker.clone());
            if !l.isin.is_empty() {
                s.by_isin.insert(l.isin.to_ascii_uppercase(), l.ticker.clone());
            }
            if let Some(n) = l.name.as_deref().map(crate::filings::name_key).filter(|k| !k.is_empty()) {
                s.by_name.insert(n, l.ticker.clone());
            }
            s.by_ticker.insert(l.ticker, l.symbol);
        }
        s
    }

    /// A row's NSE ticker and symbol: by its symbol as written or in the app's
    /// form, then its ISIN, then its company's name. With no listing yet (a new
    /// server) a symbol that looks like a ticker is taken as it is.
    fn find(&self, row: &Row) -> Option<(String, String)> {
        let found = |t: &String| self.by_ticker.get(t).map(|s| (t.clone(), s.clone()));
        for c in candidates(&row.text) {
            if let Some(hit) = self.by_ticker.get_key_value(&c).map(|(t, s)| (t.clone(), s.clone())) {
                return Some(hit);
            }
            let sym = app_symbol(&c);
            if let Some(t) = self.by_symbol.get(&sym).or_else(|| self.by_symbol.get(&c)) {
                return found(t);
            }
        }
        if let Some(t) = row.isin.as_deref().and_then(|i| self.by_isin.get(&i.to_ascii_uppercase())) {
            return found(t);
        }
        let names = row.name.iter().chain(std::iter::once(&row.text));
        for n in names {
            if let Some(t) = self.by_name.get(&crate::filings::name_key(n)) {
                return found(t);
            }
        }
        if self.by_ticker.is_empty() {
            let t = candidates(&row.text).into_iter().last()?;
            let looks = !t.is_empty() && t.len() <= 20 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'&' || b == b'-' || b == b'_');
            return looks.then(|| (t.clone(), app_symbol(&t)));
        }
        None
    }
}

/// NSE's `M&M` as the app's symbol `M_M_NS` (bhavcopy.rs `symbol_of`).
fn app_symbol(ticker: &str) -> String {
    let s: String = ticker.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    format!("{s}_NS")
}

/// What a written symbol may be, most literal first: `nse:reliance-eq` →
/// `NSE:RELIANCE-EQ`, `RELIANCE-EQ`, `RELIANCE`. A series suffix is dropped
/// only as a later choice, so `BAJAJ-AUTO` stays itself.
fn candidates(text: &str) -> Vec<String> {
    let t = text.trim().trim_matches(['"', '\'']).replace("&amp;", "&").to_ascii_uppercase();
    let mut out = vec![t.clone()];
    let mut t = t.as_str();
    for p in ["NSE:", "NSE_EQ:", "NSE_EQ|", "NSE|"] {
        if let Some(rest) = t.strip_prefix(p) {
            t = rest.trim();
            out.push(t.to_string());
        }
    }
    for s in [".NS", "_NS"] {
        if let Some(rest) = t.strip_suffix(s) {
            t = rest;
            out.push(t.to_string());
        }
    }
    for s in ["-EQ", "-BE", "-BZ", "-SM", "-ST", " EQ"] {
        if let Some(rest) = t.strip_suffix(s) {
            t = rest.trim();
            out.push(t.to_string());
            break;
        }
    }
    out.dedup();
    out
}

// ---------------------------------------------------------------- parsing

#[derive(Clone, Copy, Debug, PartialEq)]
enum Format {
    /// Dhan's instrument CSV, with `MTF_LEVERAGE`.
    Dhan,
    /// A CSV with a header naming its symbol column.
    Csv,
    /// One symbol a line.
    Lines,
}

/// A stock as a list gives it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Row {
    /// The symbol as written (or the name, when that is all there is).
    text: String,
    isin: Option<String>,
    name: Option<String>,
    leverage: Option<f64>,
}

#[derive(Debug)]
struct Parsed {
    format: Format,
    rows: Vec<Row>,
    /// Rows left out on purpose: another exchange's, or a leverage of nothing.
    skipped: usize,
}

/// Bytes as text: UTF-8 (a BOM dropped), or UTF-16 as Excel saves "Unicode text".
fn decode(body: &[u8]) -> String {
    if let Some(rest) = body.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&units);
    }
    if let Some(rest) = body.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&units);
    }
    let body = body.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(body);
    String::from_utf8_lossy(body).into_owned()
}

/// A header's cell as compared: lower case, letters and digits only.
fn key(cell: &str) -> String {
    cell.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase()
}

const SYMBOL_HEADERS: &[&str] = &["symbol", "tradingsymbol", "nsesymbol", "nsecode", "nseticker", "ticker", "underlyingsymbol", "stocksymbol", "scripsymbol", "symbolname", "scrip", "stock", "instrument", "security", "stockcode", "tradingsymbolnse"];
const NAME_HEADERS: &[&str] = &["companyname", "name", "stockname", "securityname", "scripname", "company", "nameofsecurity", "nameofthecompany"];
const ISIN_HEADERS: &[&str] = &["isin", "isincode", "isinno", "isinnumber"];
const EXCHANGE_HEADERS: &[&str] = &["exchange", "exch", "exchid", "exchangename"];

/// The cells of a line, `"` quoting allowed.
fn cells(line: &str, delim: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            c if c == delim && !quoted => out.push(std::mem::take(&mut cur).trim().to_string()),
            c => cur.push(c),
        }
    }
    out.push(cur.trim().to_string());
    out
}

/// The delimiter a line uses most: comma, tab, semicolon or bar.
fn delimiter(line: &str) -> char {
    [',', '\t', ';', '|'].into_iter().max_by_key(|d| (line.matches(*d).count(), *d == ',')).unwrap_or(',')
}

/// A leverage cell: `4`, `4.5x`, `4.5 X`; with `margin` a percent (`22.22%`, `25`) as 100 ÷ it.
fn leverage(cell: &str, margin: bool) -> Option<f64> {
    let c = cell.trim().to_ascii_lowercase();
    let times = c.ends_with('x');
    let n: f64 = c.trim_end_matches(['x', '%', ' ']).trim().parse().ok().filter(|n: &f64| n.is_finite() && *n >= 0.0)?;
    if margin && !times {
        return (n > 0.0 && n <= 100.0).then(|| 100.0 / n);
    }
    Some(n)
}

fn round(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// A list in any of the shapes `Format` names.
fn parse(text: &str) -> Parsed {
    let lines: Vec<&str> = text.lines().map(|l| l.trim_end_matches('\r')).collect();
    // A header among the first lines: a title or a blank line may come before it.
    for (at, line) in lines.iter().enumerate().take(20) {
        if line.trim().is_empty() {
            continue;
        }
        let delim = delimiter(line);
        let head: Vec<String> = cells(line, delim).iter().map(|c| key(c)).collect();
        let col = |names: &[&str]| names.iter().find_map(|n| head.iter().position(|h| h == n));
        if head.iter().any(|h| h == "mtfleverage") && col(&["underlyingsymbol"]).is_some() {
            return dhan(&lines[at + 1..], delim, &head);
        }
        let symbol = col(SYMBOL_HEADERS);
        let name = col(NAME_HEADERS);
        let isin = col(ISIN_HEADERS);
        if symbol.is_none() && name.is_none() && isin.is_none() {
            continue;
        }
        let exch = col(EXCHANGE_HEADERS);
        let lev = head.iter().position(|h| h.contains("leverage") || h.contains("multiplier") || h == "times" || h.contains("exposure"));
        let margin = head.iter().position(|h| h.contains("margin") || h.contains("haircut"));
        let (lev, as_margin) = match (lev, margin) {
            (Some(l), _) => (Some(l), false),
            (None, Some(m)) => (Some(m), true),
            _ => (None, false),
        };
        let mut rows = Vec::new();
        let mut skipped = 0;
        for line in &lines[at + 1..] {
            if line.trim().is_empty() {
                continue;
            }
            let c = cells(line, delim);
            let get = |i: Option<usize>| i.and_then(|i| c.get(i)).map(|s| s.trim().to_string()).filter(|s| !s.is_empty() && s != "-");
            if get(exch).is_some_and(|e| !e.to_ascii_uppercase().starts_with("NSE")) {
                skipped += 1;
                continue;
            }
            let (sym, nm, isin) = (get(symbol), get(name), get(isin).filter(|i| i.len() == 12));
            let Some(text) = sym.clone().or_else(|| nm.clone()).or_else(|| isin.clone()) else { continue };
            let leverage = get(lev).and_then(|v| leverage(&v, as_margin));
            if leverage == Some(0.0) {
                skipped += 1;
                continue;
            }
            rows.push(Row { text, isin, name: if sym.is_some() { nm } else { None }, leverage: leverage.map(round) });
        }
        return Parsed { format: Format::Csv, rows, skipped };
    }
    // No header: one symbol a line (the first cell, should a line have more).
    let rows = lines
        .iter()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| Row { text: cells(l, delimiter(l)).into_iter().next().unwrap_or_default(), ..Row::default() })
        .filter(|r| !r.text.is_empty())
        .collect();
    Parsed { format: Format::Lines, rows, skipped: 0 }
}

/// Dhan's instrument CSV: NSE equities whose `MTF_LEVERAGE` is above 1×. A
/// leverage of 1× funds nothing, so it is not counted as eligible.
fn dhan(lines: &[&str], delim: char, head: &[String]) -> Parsed {
    let col = |n: &str| head.iter().position(|h| h == n);
    let (exch, seg, inst, sym, isin, lev) = (col("exchid"), col("segment"), col("instrument"), col("underlyingsymbol"), col("isin"), col("mtfleverage"));
    let mut rows = Vec::new();
    for line in lines {
        let c: Vec<&str> = line.split(delim).collect();
        let get = |i: Option<usize>| i.and_then(|i| c.get(i)).map(|s| s.trim()).unwrap_or("");
        if get(exch) != "NSE" || get(seg) != "E" || get(inst) != "EQUITY" {
            continue;
        }
        let Some(l) = get(lev).parse::<f64>().ok().filter(|l| l.is_finite() && *l > 1.0) else { continue };
        let text = get(sym).to_string();
        if text.is_empty() {
            continue;
        }
        let isin = Some(get(isin).to_string()).filter(|i| i.len() == 12);
        rows.push(Row { text, isin, name: None, leverage: Some(round(l)) });
    }
    Parsed { format: Format::Dhan, rows, skipped: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(ticker: &str, name: &str, isin: &str) -> Listed {
        Listed { symbol: app_symbol(ticker), ticker: ticker.into(), name: Some(name.into()), isin: isin.into() }
    }

    fn stocks() -> Stocks {
        Stocks::new(vec![
            listed("RELIANCE", "RELIANCE INDUSTRIES LTD", "INE002A01018"),
            listed("M&M", "MAHINDRA & MAHINDRA LTD", "INE101A01026"),
            listed("BAJAJ-AUTO", "BAJAJ AUTO LIMITED", "INE917I01010"),
            listed("YESBANK", "YES BANK LIMITED", "INE528G01035"),
            listed("3MINDIA", "3M INDIA LTD", "INE470A01017"),
        ])
    }

    fn find(text: &str) -> Option<String> {
        stocks().find(&Row { text: text.into(), ..Row::default() }).map(|(t, _)| t)
    }

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tradoor-mtf-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bhavcopy").join("nse")).unwrap();
        let listing = json!({ "newest": 0, "days": 0, "stocks": [
            { "symbol": "RELIANCE_NS", "ticker": "RELIANCE", "name": "RELIANCE INDUSTRIES LTD", "isin": "INE002A01018", "last": 1.0, "prev": null },
            { "symbol": "M_M_NS", "ticker": "M&M", "name": "MAHINDRA & MAHINDRA LTD", "isin": "INE101A01026", "last": 1.0, "prev": null },
            { "symbol": "BAJAJ_AUTO_NS", "ticker": "BAJAJ-AUTO", "name": "BAJAJ AUTO LIMITED", "isin": "INE917I01010", "last": 1.0, "prev": null },
        ]});
        std::fs::write(dir.join("bhavcopy/nse/stocks.json"), listing.to_string()).unwrap();
        dir
    }

    #[test]
    fn tickers_are_normalised_to_nse() {
        assert_eq!(find("RELIANCE").as_deref(), Some("RELIANCE"));
        assert_eq!(find(" reliance ").as_deref(), Some("RELIANCE"));
        assert_eq!(find("NSE:RELIANCE").as_deref(), Some("RELIANCE"));
        assert_eq!(find("RELIANCE-EQ").as_deref(), Some("RELIANCE"));
        assert_eq!(find("RELIANCE.NS").as_deref(), Some("RELIANCE"));
        assert_eq!(find("M&M").as_deref(), Some("M&M"));
        assert_eq!(find("M&amp;M").as_deref(), Some("M&M"));
        assert_eq!(find("M_M_NS").as_deref(), Some("M&M"));
        assert_eq!(find("BAJAJ-AUTO").as_deref(), Some("BAJAJ-AUTO"));
        assert_eq!(find("BAJAJ AUTO").as_deref(), Some("BAJAJ-AUTO"), "the app's symbol form matches");
        assert_eq!(find("BAJAJ-AUTO-EQ").as_deref(), Some("BAJAJ-AUTO"));
        assert_eq!(find("3MINDIA").as_deref(), Some("3MINDIA"));
        assert_eq!(find("Yes Bank Ltd").as_deref(), Some("YESBANK"), "a company's name");
        assert_eq!(find("NOSUCHCO"), None);
        let by_isin = Row { text: "Reliance Inds".into(), isin: Some("ine002a01018".into()), ..Row::default() };
        assert_eq!(stocks().find(&by_isin), Some(("RELIANCE".into(), "RELIANCE_NS".into())));
    }

    #[test]
    fn with_no_listing_a_ticker_is_taken_as_written() {
        let none = Stocks::new(vec![]);
        assert_eq!(none.find(&Row { text: "nse:m&m-eq".into(), ..Row::default() }), Some(("M&M".into(), "M_M_NS".into())));
        assert_eq!(none.find(&Row { text: "Mahindra and Mahindra Limited (big)".into(), ..Row::default() }), None);
    }

    #[test]
    fn a_csv_with_symbol_and_leverage() {
        let p = parse("Symbol,Leverage\r\nRELIANCE,4.5x\r\nM&M,4\r\n\r\nBAJAJ-AUTO,\r\n");
        assert_eq!(p.format, Format::Csv);
        let got: Vec<(&str, Option<f64>)> = p.rows.iter().map(|r| (r.text.as_str(), r.leverage)).collect();
        assert_eq!(got, vec![("RELIANCE", Some(4.5)), ("M&M", Some(4.0)), ("BAJAJ-AUTO", None)]);
    }

    #[test]
    fn a_csv_with_a_title_quotes_and_margin_percent() {
        let text = "\u{feff}MTF Approved Securities List as on 14-Dec-2026\n\n\"Sr No\",\"Trading Symbol\",\"Stock Name\",\"ISIN\",\"Exchange\",\"Margin %\"\n1,\"RELIANCE-EQ\",\"Reliance Industries, Ltd\",INE002A01018,NSE,22.22%\n2,\"M&M\",\"Mahindra\",INE101A01026,NSE,25\n3,\"500325\",\"Reliance\",INE002A01018,BSE,22\n";
        let p = parse(text);
        assert_eq!(p.format, Format::Csv);
        assert_eq!(p.skipped, 1, "the BSE row");
        assert_eq!(p.rows.len(), 2);
        assert_eq!(p.rows[0].text, "RELIANCE-EQ");
        assert_eq!(p.rows[0].isin.as_deref(), Some("INE002A01018"));
        assert_eq!(p.rows[0].leverage, Some(4.5));
        assert_eq!(p.rows[1].leverage, Some(4.0));
    }

    #[test]
    fn a_tab_separated_list_by_name_only() {
        let p = parse("Company Name\tMultiplier\nYes Bank Ltd\t3\nFoo Ltd\t0\n");
        assert_eq!(p.format, Format::Csv);
        assert_eq!(p.skipped, 1, "a 0× row is not on the list");
        assert_eq!(p.rows, vec![Row { text: "Yes Bank Ltd".into(), isin: None, name: None, leverage: Some(3.0) }]);
        assert_eq!(stocks().find(&p.rows[0]).map(|(t, _)| t).as_deref(), Some("YESBANK"));
    }

    #[test]
    fn a_plain_list_of_symbols() {
        let p = parse("RELIANCE\nM&M\n# a comment\n\nBAJAJ-AUTO\r\n");
        assert_eq!(p.format, Format::Lines);
        let got: Vec<&str> = p.rows.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(got, vec!["RELIANCE", "M&M", "BAJAJ-AUTO"]);
        assert!(p.rows.iter().all(|r| r.leverage.is_none()));
    }

    #[test]
    fn dhans_instrument_list() {
        let head = "EXCH_ID,SEGMENT,SECURITY_ID,ISIN,INSTRUMENT,UNDERLYING_SECURITY_ID,UNDERLYING_SYMBOL,SYMBOL_NAME,DISPLAY_NAME,INSTRUMENT_TYPE,SERIES,LOT_SIZE,SM_EXPIRY_DATE,STRIKE_PRICE,OPTION_TYPE,TICK_SIZE,EXPIRY_FLAG,BRACKET_FLAG,COVER_FLAG,ASM_GSM_FLAG,ASM_GSM_CATEGORY,BUY_SELL_INDICATOR,BUY_CO_MIN_MARGIN_PER,BUY_CO_SL_RANGE_MAX_PERC,BUY_CO_SL_RANGE_MIN_PERC,BUY_BO_MIN_MARGIN_PER,BUY_BO_PROFIT_RANGE_MAX_PERC,BUY_BO_PROFIT_RANGE_MIN_PERC,MTF_LEVERAGE,SM_UPPER_LIMIT,SM_LOWER_LIMIT,SM_FREEZE_QTY,";
        let text = format!(
            "{head}\n\
NSE,E,2885,INE002A01018,EQUITY,,RELIANCE,RELIANCE INDUSTRIES LTD,Reliance Industries,ES,EQ,1.0,,,,10.0000,NA,N,N,N,NA,A,0,0,0.00,0,0,0.00,4.545455,1700.0,1400.0,100000,\n\
NSE,E,2031,INE101A01026,EQUITY,,M&M,MAHINDRA & MAHINDRA LTD,Mahindra & Mahindra,ES,EQ,1.0,,,,10.0000,NA,N,N,N,NA,A,0,0,0.00,0,0,0.00,4.347826,1.0,1.0,1,\n\
NSE,E,9999,INE999X01010,EQUITY,,ONEX,ONE TIMES LTD,One Times,ES,EQ,1.0,,,,5.0000,NA,N,N,N,NA,A,0,0,0.00,0,0,0.00,1.000000,1.0,1.0,1,\n\
NSE,E,8888,INE888X01010,EQUITY,,NOMTF,NO MTF LTD,No Mtf,ES,BE,1.0,,,,5.0000,NA,N,N,Y,NA,A,0,0,0.00,0,0,0.00,0,1.0,1.0,1,\n\
NSE,E,7777,INE777X01010,ETF,,NIFTYBEES,NIPPON ETF,Nifty Bees,ETF,EQ,1.0,,,,1.0000,NA,N,N,N,NA,A,0,0,0.00,0,0,0.00,5.0,1.0,1.0,1,"
        );
        let p = parse(&text);
        assert_eq!(p.format, Format::Dhan);
        let got: Vec<(&str, Option<f64>)> = p.rows.iter().map(|r| (r.text.as_str(), r.leverage)).collect();
        assert_eq!(got, vec![("RELIANCE", Some(4.55)), ("M&M", Some(4.35))], "1× and 0× funds nothing; ETFs are not stocks");
    }

    #[test]
    fn leverage_cells() {
        assert_eq!(leverage("4.5x", false), Some(4.5));
        assert_eq!(leverage("4 X", false), Some(4.0));
        assert_eq!(leverage("25%", true), Some(4.0));
        assert_eq!(leverage("4x", true), Some(4.0), "an `x` is a leverage under a margin header too");
        assert_eq!(leverage("NA", false), None);
        assert_eq!(leverage("0", true), None);
    }

    #[test]
    fn ist_days() {
        // 2026-12-14 19:00 UTC is 15 Dec 00:30 IST.
        assert_eq!(ist_day(1_797_274_800_000), "2026-12-15");
        assert_eq!(ist_day(0), "1970-01-01");
    }

    #[test]
    fn due_once_a_day_after_dhan_writes() {
        let dir = temp("due");
        let m = Mtf::new(&dir);
        let day = 1_797_206_400_000; // 2026-12-14 00:00 UTC
        assert!(m.due(day), "nothing kept: read at once");
        m.save(&parse("RELIANCE\n"), "dhan", day + 3 * 3_600_000).unwrap(); // 08:30 IST
        assert!(!m.due(day + 4 * 3_600_000), "saved today");
        assert!(!m.due(day + 21 * 3_600_000), "the next IST day, before 08:40");
        assert!(m.due(day + 30 * 3_600_000), "the next IST day, 11:30");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_upload_is_matched_saved_and_served() {
        let dir = temp("upload");
        let m = Mtf::new(&dir);
        assert_eq!(m.answer(), json!({ "asOf": null, "source": null, "count": 0, "stocks": {} }));
        let now = 1_797_235_200_000; // 2026-12-14 08:00 UTC, 13:30 IST
        let err = m.take(crate::brokers::Caller::Account, b"RELIANCE\n", now).unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::FORBIDDEN);

        let got = m.take(crate::brokers::Caller::Owner, b"Symbol,Leverage\nRELIANCE,5\nM&M,4x\nBAJAJ AUTO,\nWHOKNOWS,3\n", now).unwrap();
        assert_eq!(got["saved"], true);
        assert_eq!(got["asOf"], "2026-12-14");
        assert_eq!(got["matched"], 3);
        assert_eq!(got["unmatched"], json!(["WHOKNOWS"]));
        assert_eq!(got["format"], "csv");

        let v = m.answer();
        assert_eq!((v["asOf"].as_str(), v["source"].as_str(), v["count"].as_u64()), (Some("2026-12-14"), Some("upload"), Some(3)));
        assert_eq!(v["stocks"]["M&M"], json!({ "leverage": 4.0, "symbol": "M_M_NS" }));
        assert_eq!(v["stocks"]["BAJAJ-AUTO"], json!({ "symbol": "BAJAJ_AUTO_NS" }));
        assert!(dir.join("mtf/20261214.json").exists() && dir.join("mtf/current.json").exists());

        // Kept: a new server reads it back.
        assert_eq!(Mtf::new(&dir).answer()["count"], 3);

        // Nothing matching keeps nothing.
        let err = m.take(crate::brokers::Caller::Owner, b"FOO\nBAR\n", now).unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
        assert!(err.1.contains("FOO"), "{}", err.1);
        assert_eq!(m.answer()["count"], 3);
        assert_eq!(m.take(crate::brokers::Caller::Owner, b"  \n", now).unwrap_err().0, axum::http::StatusCode::BAD_REQUEST);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn utf16_from_excel() {
        let text = "Symbol\r\nRELIANCE\r\n";
        let mut body = vec![0xFF, 0xFE];
        body.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(decode(&body), text);
        assert_eq!(decode(b"\xEF\xBB\xBFSymbol"), "Symbol");
    }
}
