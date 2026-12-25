//! `/api/tradebook`: the owner's trades from other brokers' tradebooks
//! (Zerodha Console → Reports → Tradebook), kept on this server once read, so
//! an old year's file is given once and the current year's again and again.
//!
//! - `GET` answers every trade kept: `{trades: [[symbol, isin, date, time,
//!   exchange, buy, qty, price, id, order], …], total, first, last, years, trouble}`.
//! - `POST {trades: [[…], …]}` (one file's rows, read in the browser) adds what is new:
//!   `{read, added, already, changed, rejected, total, first, last, years}`.
//! - `DELETE` forgets them all, the backup too (the page asks first).
//! - `GET /api/tradebook/context`: the charts, splits and charges behind them (`context`).
//! - `GET /api/tradebook/exits` and `/exits/rsi`: his buys replayed with simple exits, and weekly RSI on every stock (`exits`).
//!
//! The owner's alone (401 signed out, 403 for anyone else), `private,
//! no-store`, and never in a log: only counts are.
//!
//! **Nothing is deleted by an import.** Each row is matched to a trade kept or
//! is a new one ([`Book::merge`]), whatever file or order it came in:
//!
//! - The same day, side, exchange and trade id, for the same stock (symbol or
//!   ISIN), second, quantity and price: the same trade, whatever the two order
//!   ids say (a spreadsheet rounds them).
//! - The same ids of trade and order: the same trade, if the stock is the same
//!   or the figures are (a company renamed, a new ISIN after a split): it takes
//!   the newer name.
//! - One of the two without an order id (rows kept in a browser before order
//!   ids were): the same trade if it is the same stock, or else to the second,
//!   share and paisa; it takes the order id. Exchanges number trades a segment
//!   at a time, so the trade id alone is not enough.
//! - Two rows of one file that differ are two trades, even under the same ids.
//!   An id a spreadsheet wrote as `1.3E+15` is no id.
//! - A row with no trade id: the same second, quantity, price and stock, each
//!   kept trade standing for one row of a file, so two fills alike stay two.
//! - The same trade with another quantity or price (the broker corrected it):
//!   the file read last is taken, the figures before are kept beside it in the
//!   file (`was`), and the answer counts it as changed.
//!
//! **The file** is `{data}/journal/tradebook.json`, 0600 in a 0700 folder that
//! `/data` does not serve, in the data folder's backup. An import writes a
//! temporary file whole, syncs it, keeps the file before as
//! `tradebook.backup.json`, and only then renames the new one into place; one
//! import at a time. A file that cannot be read is set aside
//! (`tradebook.unreadable-….json`), never written over: the backup is used
//! where there is one, and the answers say so (`trouble`) until an import.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tradoor_brokers::IstDate;

use crate::api::{ApiError, ApiResult};
use crate::brokers::owner_only;
use crate::trade::api::Auth;

pub mod context;
pub mod holding;
pub mod stops;
pub mod trail;
pub mod exits;

/// Some 150,000 trades: many more than one file holds.
pub const MAX_BODY: usize = 24 * 1024 * 1024;
/// The most trades kept.
const MAX_TRADES: usize = 1_000_000;
/// A corrected trade's figures before, at most.
const MAX_WAS: usize = 10;
const VERSION: u32 = 1;

/// One execution, as a tradebook lists it. In the file and over the wire a plain list, in this order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(into = "Row", try_from = "Row")]
pub struct Trade {
    pub symbol: String,
    pub isin: String,
    /// `YYYY-MM-DD`, in India.
    pub date: String,
    /// `YYYY-MM-DDTHH:MM:SS` in India; empty where the file gave the date alone.
    pub time: String,
    pub exchange: String,
    pub buy: bool,
    pub qty: f64,
    pub price: f64,
    pub id: String,
    pub order: String,
    /// Quantities and prices a later file corrected, the latest last.
    pub was: Vec<(f64, f64)>,
}

/// A trade as listed; the last two may be left out.
#[derive(Clone, Serialize, Deserialize)]
struct Row(String, String, String, String, String, bool, f64, f64, String, #[serde(default)] String, #[serde(default, skip_serializing_if = "Vec::is_empty")] Vec<(f64, f64)>);

impl From<Trade> for Row {
    fn from(t: Trade) -> Self {
        Row(t.symbol, t.isin, t.date, t.time, t.exchange, t.buy, t.qty, t.price, t.id, t.order, t.was)
    }
}

/// A word of a file: trimmed, in capitals, short and printable; else none.
fn word(s: &str, max: usize) -> Option<String> {
    let s = s.trim().to_ascii_uppercase();
    (s.len() <= max && s.bytes().all(|b| (0x20..0x7f).contains(&b))).then_some(s)
}

/// An id, but for one a spreadsheet rounded (`1.3E+15`): many trades share that, so it is none.
fn id_of(s: &str) -> Result<String, String> {
    let s = word(s, 40).ok_or("an id too long to be one")?;
    let rounded = s.split_once("E+").is_some_and(|(n, e)| !e.is_empty() && e.bytes().all(|b| b.is_ascii_digit()) && n.parse::<f64>().is_ok());
    Ok(if rounded { String::new() } else { s })
}

/// `YYYY-MM-DDTHH:MM:SS` on `date`, a space for the T too; empty for anything else.
fn clock(s: &str, date: &str) -> String {
    let s = s.trim();
    let (Some(d), Some(t)) = (s.get(..10), s.get(11..19)) else { return String::new() };
    let b = t.as_bytes();
    let two = |i: usize, below: u32| t.get(i..i + 2).filter(|x| x.bytes().all(|c| c.is_ascii_digit())).and_then(|x| x.parse::<u32>().ok()).is_some_and(|n| n < below);
    if d != date || !matches!(s.as_bytes()[10], b'T' | b' ') || b[2] != b':' || b[5] != b':' || !two(0, 24) || !two(3, 60) || !two(6, 60) {
        return String::new();
    }
    format!("{d}T{t}")
}

impl TryFrom<Row> for Trade {
    type Error = String;

    fn try_from(r: Row) -> Result<Self, String> {
        let Row(symbol, isin, date, time, exchange, buy, qty, price, id, order, was) = r;
        let symbol = word(&symbol, 60).filter(|s| !s.is_empty()).ok_or("no symbol")?;
        let date = date.trim().to_string();
        if date.len() != 10 || !("1990-01-01".."2200-01-01").contains(&date.as_str()) || date.parse::<IstDate>().is_err() {
            return Err("no date".into());
        }
        if !(qty.is_finite() && qty > 0.0 && price.is_finite() && price >= 0.0) {
            return Err("no quantity or price".into());
        }
        let isin = word(&isin, 12).filter(|s| s.len() == 12 && s.bytes().all(|b| b.is_ascii_alphanumeric())).unwrap_or_default();
        let time = clock(&time, &date);
        let exchange = word(&exchange, 12).ok_or("no exchange so long")?;
        Ok(Trade { symbol, isin, time, date, exchange, buy, qty, price, id: id_of(&id)?, order: id_of(&order)?, was })
    }
}

impl Trade {
    fn same_stock(&self, o: &Trade) -> bool {
        self.symbol == o.symbol || (!self.isin.is_empty() && self.isin == o.isin)
    }

    fn same_figures(&self, o: &Trade) -> bool {
        (self.qty - o.qty).abs() < 1e-6 && (self.price - o.price).abs() < 1e-6
    }

    /// The same second, or as near as the two say.
    fn same_time(&self, o: &Trade) -> bool {
        self.time.is_empty() || o.time.is_empty() || self.time == o.time
    }

    /// To the figure and the second.
    fn alike(&self, o: &Trade) -> bool {
        self.same_figures(o) && self.same_time(o)
    }

    /// Whether a row of a file is this trade: see the module's rules. The day and side agree already.
    fn is(&self, row: &Trade) -> bool {
        if !self.exchange.is_empty() && !row.exchange.is_empty() && self.exchange != row.exchange {
            return false;
        }
        let orders = self.order.is_empty() || row.order.is_empty() || self.order == row.order;
        if self.id.is_empty() || row.id.is_empty() {
            return orders && self.same_stock(row) && self.alike(row);
        }
        if self.id != row.id {
            return false;
        }
        if self.same_stock(row) {
            return orders || self.alike(row);
        }
        let both = !self.order.is_empty() && !row.order.is_empty();
        orders && self.same_figures(row) && (both || self.same_time(row))
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Kept {
    version: u32,
    /// What each place of a trade's list is, for whoever opens the file.
    #[serde(default)]
    columns: Vec<String>,
    trades: Vec<Trade>,
}

/// What an import did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Merged {
    pub read: usize,
    pub added: usize,
    pub already: usize,
    pub changed: usize,
    pub rejected: usize,
}

/// Every trade kept, oldest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Book {
    pub trades: Vec<Trade>,
}

impl Book {
    /// Adds a file's rows: only ever adds or completes a trade, never takes one away.
    pub fn merge(&mut self, rows: Vec<Trade>) -> Merged {
        let mut out = Merged { read: rows.len(), ..Merged::default() };
        // By day, side and trade id: few trades share those. Those with no id are looked for among the whole day's.
        type Day = (String, bool);
        let mut by_id: HashMap<(String, bool, String), Vec<usize>> = HashMap::new();
        let mut by_day: HashMap<Day, Vec<usize>> = HashMap::new();
        for (i, t) in self.trades.iter().enumerate() {
            by_id.entry((t.date.clone(), t.buy, t.id.clone())).or_default().push(i);
            by_day.entry((t.date.clone(), t.buy)).or_default().push(i);
        }
        // Kept trades that some row of this file is exactly: a row that differs is not taken for one of them.
        let spoken: HashSet<usize> = rows
            .iter()
            .filter(|r| !r.id.is_empty())
            .flat_map(|r| by_id.get(&(r.date.clone(), r.buy, r.id.clone())).into_iter().flatten().copied().filter(|&i| self.trades[i].is(r) && self.trades[i].alike(r)))
            .collect();
        // Those a row of this file already stands for, or added: the next row, unless alike, is another trade; with no id, even then.
        let mut taken: HashSet<usize> = HashSet::new();
        for row in rows {
            let ids = (row.date.clone(), row.buy, row.id.clone());
            let day = (row.date.clone(), row.buy);
            let find = |list: Option<&Vec<usize>>, fits: &dyn Fn(usize) -> bool| list.and_then(|l| l.iter().copied().find(|&i| self.trades[i].is(&row) && fits(i)));
            let free = |i: usize| !taken.contains(&i);
            let hit = if row.id.is_empty() {
                find(by_day.get(&day), &free)
            } else {
                // Under its own id, the one like it, else one with other figures (corrected); then a kept row that has no id.
                let mine = by_id.get(&ids);
                find(mine, &|i| self.trades[i].alike(&row))
                    .or_else(|| find(mine, &|i| free(i) && !spoken.contains(&i)))
                    .or_else(|| find(by_id.get(&(row.date.clone(), row.buy, String::new())), &free))
            };
            let Some(i) = hit else {
                let i = self.trades.len();
                by_id.entry(ids).or_default().push(i);
                by_day.entry(day).or_default().push(i);
                taken.insert(i);
                self.trades.push(row);
                out.added += 1;
                continue;
            };
            let t = &mut self.trades[i];
            taken.insert(i);
            if t.same_figures(&row) {
                out.already += 1;
            } else {
                if t.was.last() != Some(&(t.qty, t.price)) {
                    t.was.push((t.qty, t.price));
                    let over = t.was.len().saturating_sub(MAX_WAS);
                    t.was.drain(..over);
                }
                (t.qty, t.price) = (row.qty, row.price);
                out.changed += 1;
            }
            // What the newer file knows; what only the older knew stays.
            t.symbol = row.symbol;
            for (kept, new) in [(&mut t.isin, row.isin), (&mut t.time, row.time), (&mut t.exchange, row.exchange)] {
                if !new.is_empty() {
                    *kept = new;
                }
            }
            // An order id is completed, never changed: where two differ, the later may be a spreadsheet's.
            if t.order.is_empty() {
                t.order = row.order;
            }
            if t.id.is_empty() && !row.id.is_empty() {
                t.id = row.id.clone();
                by_id.entry(ids).or_default().push(i);
            }
        }
        self.trades.sort_by(|a, b| (&a.date, &a.time).cmp(&(&b.date, &b.time)));
        out
    }

    /// How many, the first and last days, and each financial year's (April to March), the newest first.
    fn summary(&self) -> Value {
        let mut years: BTreeMap<i32, usize> = BTreeMap::new();
        for t in &self.trades {
            let (y, m) = (t.date[..4].parse::<i32>().unwrap_or(0), t.date[5..7].parse::<u32>().unwrap_or(1));
            *years.entry(if m >= 4 { y } else { y - 1 }).or_default() += 1;
        }
        json!({
            "total": self.trades.len(),
            "first": self.trades.iter().map(|t| &t.date).min(),
            "last": self.trades.iter().map(|t| &t.date).max(),
            "years": years.iter().rev().map(|(y, n)| json!({ "fy": format!("FY{y}-{:02}", (y + 1) % 100), "trades": n })).collect::<Vec<_>>(),
        })
    }
}

/// A file's length and time: another process (a restore) changing it is noticed.
type Sig = Option<(u64, Option<SystemTime>)>;

struct Held {
    sig: Sig,
    book: Arc<Book>,
    trouble: Option<String>,
}

pub struct Tradebook {
    dir: PathBuf,
    /// One reader or writer at a time: an import reads, merges and writes under it.
    held: Mutex<Option<Held>>,
}

const FILE: &str = "tradebook.json";
const BACKUP: &str = "tradebook.backup.json";
const ASIDE: &str = "tradebook.unreadable-";

enum Read {
    None,
    Book(Book),
    Bad,
}

impl Tradebook {
    pub fn new(data_dir: &Path) -> Arc<Self> {
        Arc::new(Self { dir: data_dir.join("journal"), held: Mutex::new(None) })
    }

    fn sig(&self) -> Sig {
        std::fs::metadata(self.dir.join(FILE)).ok().map(|m| (m.len(), m.modified().ok()))
    }

    /// A file's trades. `Err` where the disk would not say: nothing may be concluded from that.
    fn read(&self, name: &str) -> Result<Read, String> {
        let bytes = match std::fs::read(self.dir.join(name)) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Read::None),
            Err(e) => return Err(format!("the tradebook could not be read from the disk ({})", e.kind())),
        };
        Ok(match serde_json::from_slice::<Kept>(&bytes) {
            Ok(k) if k.version == VERSION => Read::Book(Book { trades: k.trades }),
            _ => Read::Bad,
        })
    }

    fn aside(&self) -> bool {
        std::fs::read_dir(&self.dir).is_ok_and(|d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with(ASIDE)))
    }

    /// The trades kept, from memory while the file is as last read.
    fn load<'a>(&self, held: &'a mut Option<Held>) -> Result<&'a Held, String> {
        let sig = self.sig();
        if held.as_ref().is_none_or(|h| h.sig != sig) {
            *held = Some(self.load_fresh()?);
        }
        Ok(held.as_ref().expect("just read"))
    }

    fn load_fresh(&self) -> Result<Held, String> {
        match self.read(FILE)? {
            Read::Book(book) => return Ok(Held { sig: self.sig(), book: Arc::new(book), trouble: None }),
            Read::Bad => {
                // Out of the way with all it holds, so nothing is ever written over it.
                let name = format!("{ASIDE}{}.json", tradoor_store::now_ms());
                std::fs::rename(self.dir.join(FILE), self.dir.join(&name)).map_err(|_| "the saved tradebook cannot be read, and could not be set aside: nothing was changed".to_string())?;
                tracing::warn!(file = name, "the tradebook could not be read and was set aside");
            }
            Read::None => {}
        }
        // No file of its own: the one before it, if any.
        let (book, trouble) = match (self.read(BACKUP)?, self.aside()) {
            (Read::Book(b), true) => (b, Some("The saved tradebook could not be read and was set aside. The copy from before the last import is in use: import your latest tradebook again.")),
            (Read::Book(b), false) => (b, Some("The saved tradebook was missing. The copy from before the last import is in use: import your latest tradebook again.")),
            (_, true) => (Book::default(), Some("The saved tradebook could not be read and was set aside, and there is no older copy. Import your tradebooks again: the unreadable file is kept in the data folder.")),
            _ => (Book::default(), None),
        };
        Ok(Held { sig: self.sig(), book: Arc::new(book), trouble: trouble.map(str::to_string) })
    }

    /// The trades kept, and what is wrong with the file, if anything (blocking).
    pub fn all(&self) -> Result<(Arc<Book>, Option<String>), String> {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        self.load(&mut held).map(|h| (h.book.clone(), h.trouble.clone()))
    }

    /// Adds a file's rows and writes the whole (blocking). An error: nothing was added.
    pub fn add(&self, rows: Vec<Trade>) -> Result<(Merged, Arc<Book>), String> {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        let mut book = (*self.load(&mut held)?.book).clone();
        let before = book.clone();
        let merged = book.merge(rows);
        if book.trades.len() > MAX_TRADES {
            return Err(format!("that would be more than {MAX_TRADES} trades: nothing was added"));
        }
        // Nothing new, and its file as it should be: left alone, its backup still the one before the last change.
        if book != before || (self.sig().is_none() && !book.trades.is_empty()) {
            self.write(&book)?;
        }
        let book = Arc::new(book);
        let sig = self.sig();
        let trouble = held.take().and_then(|h| h.trouble).filter(|_| sig.is_none());
        *held = Some(Held { sig, book: book.clone(), trouble });
        Ok((merged, book))
    }

    fn write(&self, book: &Book) -> Result<(), String> {
        let columns = ["symbol", "isin", "date", "time (India)", "exchange", "buy", "quantity", "price", "trade id", "order id", "before corrections"].map(String::from).to_vec();
        let bytes = serde_json::to_vec(&Kept { version: VERSION, columns, trades: book.trades.clone() }).map_err(|e| e.to_string())?;
        self.swap_in(&bytes).map_err(|e| {
            tracing::warn!(error = %e.kind(), "the tradebook could not be saved");
            format!("the trades could not be saved on the server ({}): nothing was added", e.kind())
        })
    }

    fn swap_in(&self, bytes: &[u8]) -> std::io::Result<()> {
        let file = self.dir.join(FILE);
        // Each written whole under another name, synced, then renamed: a stop at any point leaves
        // the file before, and once the backup is in, a copy of it too.
        if file.exists() {
            tradoor_brokers::config::write_private(&self.dir.join(BACKUP), &std::fs::read(&file)?)?;
        }
        tradoor_brokers::config::write_private(&file, bytes)?;
        Ok(())
    }

    /// Everything forgotten: the file, its backup, any set aside (blocking).
    pub fn forget(&self) -> Result<(), String> {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        *held = None;
        let Ok(list) = std::fs::read_dir(&self.dir) else { return Ok(()) };
        for e in list.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            // The ones an import cut short left behind too.
            if name.trim_start_matches('.').starts_with("tradebook.") {
                std::fs::remove_file(e.path()).map_err(|e| format!("the tradebook could not be deleted ({})", e.kind()))?;
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- HTTP

#[derive(Clone)]
pub struct TradebookApi {
    pub book: Arc<Tradebook>,
    pub auth: Auth,
}

pub fn router<S>(api: TradebookApi) -> Router<S> {
    Router::new().route("/tradebook", get(read).post(add).delete(forget)).with_state(api)
}

async fn owner(api: &TradebookApi, headers: HeaderMap) -> ApiResult<()> {
    let (caller, account) = (api.auth)(headers).await;
    owner_only(caller, account.as_deref(), "keep a tradebook here").map(|_| ())
}

/// `f` off the async threads: it reads and writes files.
async fn blocking<T: Send + 'static>(api: &TradebookApi, f: impl FnOnce(&Tradebook) -> Result<T, String> + Send + 'static) -> ApiResult<T> {
    let book = api.book.clone();
    let failed = |e: String| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e);
    tokio::task::spawn_blocking(move || f(&book)).await.map_err(|_| failed("the tradebook could not be read".into()))?.map_err(failed)
}

fn private(v: Value) -> Response {
    ([(header::CACHE_CONTROL, "private, no-store")], Json(v)).into_response()
}

/// The book's summary with these laid over it.
fn with(book: &Book, more: Value) -> Value {
    let mut v = book.summary();
    if let (Some(o), Value::Object(m)) = (v.as_object_mut(), more) {
        o.extend(m);
    }
    v
}

async fn read(State(api): State<TradebookApi>, headers: HeaderMap) -> ApiResult<Response> {
    owner(&api, headers).await?;
    let v = blocking(&api, |b| {
        let (book, trouble) = b.all()?;
        // The figures before a correction stay in the file.
        let rows: Vec<Trade> = book.trades.iter().map(|t| Trade { was: Vec::new(), ..t.clone() }).collect();
        Ok(with(&book, json!({ "trades": rows, "trouble": trouble })))
    })
    .await?;
    Ok(private(v))
}

async fn add(State(api): State<TradebookApi>, req: Request) -> ApiResult<Response> {
    #[derive(Deserialize)]
    struct Body {
        trades: Vec<Value>,
    }
    // Who is asking first: nobody else's body is read.
    let (parts, body) = req.into_parts();
    owner(&api, parts.headers).await?;
    let body = axum::body::to_bytes(body, MAX_BODY).await.map_err(|_| ApiError(StatusCode::PAYLOAD_TOO_LARGE, "the file is too large, or did not arrive whole".into()))?;
    // Said without the reason: it would quote the trades.
    let v = blocking(&api, move |b| {
        let Ok(Body { trades }) = serde_json::from_slice::<Body>(&body) else { return Ok(None) };
        let read = trades.len();
        // A row's old figures are this server's to say, not a file's.
        let rows: Vec<Trade> = trades.into_iter().filter_map(|v| serde_json::from_value::<Trade>(v).ok()).map(|t| Trade { was: Vec::new(), ..t }).collect();
        let (mut m, book) = b.add(rows)?;
        m.rejected = read - m.read;
        m.read = read;
        tracing::info!(read, added = m.added, changed = m.changed, rejected = m.rejected, "tradebook import");
        Ok(Some(with(&book, serde_json::to_value(m).unwrap_or(Value::Null))))
    })
    .await?;
    v.map(private).ok_or_else(|| ApiError::bad_request("that is not a list of trades"))
}

async fn forget(State(api): State<TradebookApi>, headers: HeaderMap) -> ApiResult<Response> {
    owner(&api, headers).await?;
    blocking(&api, Tradebook::forget).await?;
    Ok(private(with(&Book::default(), json!({}))))
}

#[cfg(test)]
mod tests;
