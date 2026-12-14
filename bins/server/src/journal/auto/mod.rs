//! Stonky's automatic trade journal (Phase D, docs/phase-d/design.md): one
//! record per trade, built with no input from the owner out of what the
//! server already writes down:
//!
//! - **Paper** positions from the trade service's journal lines,
//!   `{data}/trade/journal/{YYYYMMDD}.jsonl` (signal, ticket, `entryOrder`,
//!   fills with slippage, stop moves, partials, exits, the 15:00 review,
//!   the carry, MTF interest, `closed` with P&L, R and MAE/MFE in R), and
//!   paper orders of no managed position as round trips of their fills.
//! - **Dhan** round trips from the account's trade book,
//!   `{data}/account/trades/{YYYYMMDD}.jsonl` (FIFO per stock and product;
//!   `fifo`), linked to the paper position they match for its stop and R.
//!
//! Records are derived, never stored: they are rebuilt whenever one of
//! those files changes (`fresh`, a size-and-time check of the folders, run
//! at start — the backfill — and before every answer), so a rebuild is
//! idempotent by construction. What the owner adds, tags, notes and a
//! rating, is kept apart in `{data}/journal/edits.json` by record id and
//! laid over each build. Each trade's 5-min bars (09:15 of the entry day to
//! the close of the exit day, from the intraday store) are kept in
//! `{data}/journal/bars/{id}.json` once its last day is over: the
//! "screenshot" the browser draws. Charges are an estimate (`charges`),
//! configurable in `{data}/journal/charges.json`.
//!
//! Everything under `{data}/journal/` is the owner's: 0600 files in 0700
//! folders, outside what `/data` serves. `/api/journal/{trades,stats,export.csv}`
//! answer the owner alone (`api`). Logs carry counts only.
//!
//! (The rest of `journal.rs` is the chart-drawn journal of crypto positions
//! kept in the database per Telegram account: another thing.)

pub mod api;
pub mod charges;
pub mod fifo;
pub mod record;
pub mod stats;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tradoor_brokers::IstDate;
use tradoor_core::{Candle, ChartTimeframe};

use charges::ChargesModel;
use record::{Adherence, PaperBuilder, TradeRecord};

/// The most tags a trade keeps, and the longest tag and note.
pub const MAX_TAGS: usize = 20;
pub const MAX_TAG: usize = 32;
pub const MAX_NOTES: usize = 4_000;
/// How far apart a Dhan entry and a paper entry may be to be the same trade.
pub const LINK_WINDOW_MS: i64 = 30 * 60_000;
/// Sessions of bars a trade's picture keeps at most.
const BAR_DAYS: i64 = 10;
const REFRESH_EVERY: Duration = Duration::from_secs(30);
/// Pictures kept per refresh, the oldest missing first.
const BARS_PER_ROUND: usize = 10;

/// Where 5-min bars come from: the intraday store (unadjusted: the prices
/// traded). `symbol` is the store's: the market without `index:` (`AAA_NS`).
pub trait BarSource: Send + Sync {
    fn bars5(&self, symbol: &str, from: i64, to: i64) -> Vec<Candle>;
}

pub struct ServerBars(pub Arc<crate::intraday::Intraday>);

impl BarSource for ServerBars {
    fn bars5(&self, symbol: &str, from: i64, to: i64) -> Vec<Candle> {
        self.0.bars(symbol, ChartTimeframe::M5, Some(from), Some(to), 2_000, &crate::intraday::Daily::default())
    }
}

/// The owner's additions to a record.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Edit {
    pub tags: Vec<String>,
    pub notes: String,
    pub rating: Option<u8>,
    pub updated: i64,
}

/// A PATCH body: each field present changes; `rating` 0 or null clears it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditBody {
    pub tags: Option<Vec<String>>,
    pub notes: Option<String>,
    #[serde(default, deserialize_with = "some_null")]
    pub rating: Option<Option<u8>>,
}

fn some_null<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<u8>>, D::Error> {
    Option::<u8>::deserialize(d).map(Some)
}

/// Tags as kept: trimmed, no control characters, once each (case aside), at most [`MAX_TAGS`].
pub fn clean_tags(tags: &[String]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for t in tags {
        let t: String = t.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string();
        if t.is_empty() {
            continue;
        }
        if t.chars().count() > MAX_TAG {
            return Err(format!("a tag is at most {MAX_TAG} characters"));
        }
        if !out.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
            out.push(t);
        }
    }
    if out.len() > MAX_TAGS {
        return Err(format!("at most {MAX_TAGS} tags"));
    }
    Ok(out)
}

/// Every record and the rule events, of one build.
#[derive(Debug, Default)]
pub struct Book {
    pub records: Vec<TradeRecord>,
    pub adherence: Vec<Adherence>,
}

impl Book {
    pub fn get(&self, id: &str) -> Option<&TradeRecord> {
        self.records.iter().find(|r| r.id == id)
    }
}

/// A file's name, length and modified time: what changes when it does.
type Sig = Vec<(String, u64, Option<SystemTime>)>;

pub struct AutoJournal {
    data_dir: PathBuf,
    bars: Option<Arc<dyn BarSource>>,
    now: Arc<dyn Fn() -> i64 + Send + Sync>,
    cache: Mutex<Option<(Sig, Arc<Book>)>>,
    /// One edit at a time: read, change, write.
    edits: Mutex<()>,
    /// Trades whose picture the store had no bars for, this run: not asked again every round.
    no_bars: Mutex<HashSet<String>>,
}

fn lines_of(dir: &Path) -> Vec<(String, String)> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir).map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "jsonl")).collect()).unwrap_or_default();
    files.sort();
    files.into_iter().filter_map(|p| Some((p.file_name()?.to_string_lossy().to_string(), std::fs::read_to_string(&p).ok()?))).collect()
}

fn sig_of(paths: &[PathBuf]) -> Sig {
    let mut sig = Sig::new();
    for p in paths {
        let meta = |q: &Path| std::fs::metadata(q).ok().map(|m| (m.len(), m.modified().ok()));
        if p.is_dir() {
            let mut entries: Vec<PathBuf> = std::fs::read_dir(p).map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).collect()).unwrap_or_default();
            entries.sort();
            for e in entries {
                if let Some((len, t)) = meta(&e) {
                    sig.push((e.to_string_lossy().to_string(), len, t));
                }
            }
        } else if let Some((len, t)) = meta(p) {
            sig.push((p.to_string_lossy().to_string(), len, t));
        }
    }
    sig
}

/// A file name of a record id.
fn file_id(id: &str) -> String {
    id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
}

impl AutoJournal {
    pub fn new(data_dir: &Path, bars: Option<Arc<dyn BarSource>>, now: Arc<dyn Fn() -> i64 + Send + Sync>) -> Arc<Self> {
        Arc::new(Self { data_dir: data_dir.to_path_buf(), bars, now, cache: Mutex::new(None), edits: Mutex::new(()), no_bars: Mutex::new(HashSet::new()) })
    }

    /// The service with the server's intraday store; its refresh started (the backfill first).
    pub fn start(data_dir: &Path, intraday: Arc<crate::intraday::Intraday>) -> Arc<Self> {
        let j = Self::new(data_dir, Some(Arc::new(ServerBars(intraday))), Arc::new(tradoor_store::now_ms));
        let run = j.clone();
        tokio::spawn(async move {
            let mut first = true;
            loop {
                let j = run.clone();
                let done = tokio::task::spawn_blocking(move || {
                    let book = j.fresh();
                    let kept = j.keep_bars(&book);
                    (book.records.len(), kept)
                })
                .await;
                match done {
                    Ok((records, kept)) if first => tracing::info!(records, kept, "trade journal: built"),
                    Ok((_, kept)) if kept > 0 => tracing::debug!(kept, "trade journal: pictures kept"),
                    Err(e) => tracing::warn!(error = %e, "trade journal: a refresh failed"),
                    _ => {}
                }
                first = false;
                tokio::time::sleep(REFRESH_EVERY).await;
            }
        });
        j
    }

    pub fn dir(&self) -> PathBuf {
        self.data_dir.join("journal")
    }

    fn edits_path(&self) -> PathBuf {
        self.dir().join("edits.json")
    }

    fn charges_path(&self) -> PathBuf {
        self.dir().join("charges.json")
    }

    fn bars_path(&self, id: &str) -> PathBuf {
        self.dir().join("bars").join(format!("{}.json", file_id(id)))
    }

    fn sources(&self) -> Vec<PathBuf> {
        vec![self.data_dir.join("trade").join("journal"), self.data_dir.join("account").join("trades"), self.edits_path(), self.charges_path()]
    }

    pub fn now(&self) -> i64 {
        (self.now)()
    }

    pub fn model(&self) -> ChargesModel {
        ChargesModel::read(&self.charges_path())
    }

    /// The book of the files as they are now: built again only when one changed (blocking).
    pub fn fresh(&self) -> Arc<Book> {
        let sig = sig_of(&self.sources());
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((s, book)) = cache.as_ref()
            && *s == sig
        {
            return book.clone();
        }
        let book = Arc::new(self.build());
        *cache = Some((sig, book.clone()));
        book
    }

    fn forget(&self) {
        *self.cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    fn read_edits(&self) -> BTreeMap<String, Edit> {
        std::fs::read(self.edits_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Every record from the files (blocking).
    pub fn build(&self) -> Book {
        let model = self.model();
        let mut b = PaperBuilder::default();
        for (_, text) in lines_of(&self.data_dir.join("trade").join("journal")) {
            for l in text.lines() {
                if let Ok(v) = serde_json::from_str::<Value>(l) {
                    b.line(&v);
                }
            }
        }
        let (mut records, adherence, unmanaged) = b.finish();
        let eps = fifo::episodes(unmanaged);
        for (ep, id) in eps.iter().zip(fifo::ids(&eps, "paper-m")) {
            records.push(record::of_episode(ep, id, "paper"));
        }
        let eps = fifo::episodes(dhan_fills(&self.data_dir.join("account").join("trades")));
        let dhan: Vec<TradeRecord> = eps.iter().zip(fifo::ids(&eps, "dhan")).map(|(ep, id)| record::of_episode(ep, id, "dhan")).collect();
        records.extend(dhan);
        link(&mut records);
        let edits = self.read_edits();
        for r in &mut records {
            r.finish(&model);
            if let Some(e) = edits.get(&r.id) {
                r.tags = e.tags.clone();
                r.notes = e.notes.clone();
                r.rating = e.rating;
            }
        }
        records.sort_by_key(|r| (r.entry_time, r.id.clone()));
        Book { records, adherence }
    }

    /// Changes a record's tags, notes or rating; answers the record.
    pub fn edit(&self, id: &str, body: EditBody) -> Result<TradeRecord, (u16, String)> {
        let book = self.fresh();
        if book.get(id).is_none() {
            return Err((404, "no such trade".into()));
        }
        let tags = body.tags.as_deref().map(clean_tags).transpose().map_err(|e| (400, e))?;
        if let Some(n) = &body.notes
            && n.chars().count() > MAX_NOTES
        {
            return Err((400, format!("notes are at most {MAX_NOTES} characters")));
        }
        let rating = match body.rating {
            Some(Some(r)) if r > 5 => return Err((400, "rating is 1 to 5 (0 or null clears it)".into())),
            Some(r) => Some(r.filter(|r| *r > 0)),
            None => None,
        };
        let _one = self.edits.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = self.read_edits();
        let e = all.entry(id.to_string()).or_default();
        if let Some(t) = tags {
            e.tags = t;
        }
        if let Some(n) = body.notes {
            e.notes = n.trim_end().to_string();
        }
        if let Some(r) = rating {
            e.rating = r;
        }
        e.updated = self.now();
        if *e == (Edit { updated: e.updated, ..Edit::default() }) {
            all.remove(id);
        }
        let bytes = serde_json::to_vec_pretty(&all).map_err(|e| (500, e.to_string()))?;
        tradoor_brokers::config::private_dir(&self.dir()).map_err(|_| (500, "the journal folder could not be made".to_string()))?;
        tradoor_brokers::config::write_private(&self.edits_path(), &bytes).map_err(|_| (500, "the edit could not be saved".to_string()))?;
        self.forget();
        self.fresh().get(id).cloned().ok_or((404, "no such trade".into()))
    }

    /// The window of a trade's picture: 09:15 of its first day to 15:30 of its last (at most [`BAR_DAYS`]).
    fn window(&self, r: &TradeRecord) -> (i64, i64) {
        let first = IstDate::of_ms(r.entry_time);
        let last = IstDate::of_ms(r.exit_time.unwrap_or_else(|| self.now())).min(first.add_days(BAR_DAYS));
        (first.at_minute(9 * 60 + 15), last.at_minute(15 * 60 + 30))
    }

    /// A trade's 5-min bars: kept ones, else the store's (kept once its last day is over).
    pub fn bars(&self, r: &TradeRecord) -> Vec<Candle> {
        if let Some(b) = std::fs::read(self.bars_path(&r.id)).ok().and_then(|b| serde_json::from_slice::<Vec<[f64; 6]>>(&b).ok()) {
            return b.into_iter().map(|[t, o, h, l, c, v]| Candle { open_time: t as i64, open: o, high: h, low: l, close: c, volume: v, ..Candle::default() }).collect();
        }
        let Some(src) = &self.bars else { return Vec::new() };
        let (from, to) = self.window(r);
        let store_symbol = r.market.strip_prefix("index:").unwrap_or(&r.market);
        let bars: Vec<Candle> = src.bars5(store_symbol, from, to).into_iter().filter(|c| c.open_time >= from && c.open_time <= to).collect();
        if r.is_closed() && self.now() > to && !bars.is_empty() {
            let rows: Vec<[f64; 6]> = bars.iter().map(|c| [c.open_time as f64, c.open, c.high, c.low, c.close, c.volume]).collect();
            if let Ok(bytes) = serde_json::to_vec(&rows) {
                let _ = tradoor_brokers::config::private_dir(&self.dir()).and_then(|_| tradoor_brokers::config::private_dir(&self.dir().join("bars"))).and_then(|_| tradoor_brokers::config::write_private(&self.bars_path(&r.id), &bytes));
            }
        }
        bars
    }

    /// Keeps the pictures of closed trades that have none yet, [`BARS_PER_ROUND`]
    /// tries a round; how many were kept.
    fn keep_bars(&self, book: &Book) -> usize {
        if self.bars.is_none() {
            return 0;
        }
        let (mut tried, mut kept) = (0, 0);
        for r in book.records.iter().filter(|r| r.is_closed()) {
            if tried >= BARS_PER_ROUND {
                break;
            }
            if self.now() <= self.window(r).1 || self.no_bars.lock().unwrap_or_else(|e| e.into_inner()).contains(&r.id) || self.bars_path(&r.id).exists() {
                continue;
            }
            tried += 1;
            if self.bars(r).is_empty() {
                self.no_bars.lock().unwrap_or_else(|e| e.into_inner()).insert(r.id.clone());
            } else {
                kept += 1;
            }
        }
        kept
    }
}

/// Dhan's fills, each exchange trade id once, from its day files.
pub fn dhan_fills(dir: &Path) -> Vec<fifo::RawFill> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (_, text) in lines_of(dir) {
        for l in text.lines() {
            let Ok(v) = serde_json::from_str::<Value>(l) else { continue };
            let Some(id) = v.get("id").and_then(Value::as_str) else { continue };
            if !seen.insert(id.to_string()) {
                continue;
            }
            let symbol = v.get("symbol").and_then(Value::as_str).unwrap_or_default().to_string();
            let market = v.get("market").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| format!("index:{symbol}_NS"));
            let ts = v.get("time").and_then(Value::as_i64).or_else(|| v.get("seen").and_then(Value::as_i64)).unwrap_or(0);
            out.push(fifo::RawFill {
                ts,
                symbol: if symbol.is_empty() { record::symbol_of(&market) } else { symbol },
                market,
                buy: v.get("side").and_then(Value::as_str) == Some("buy"),
                qty: v.get("qty").and_then(Value::as_f64).unwrap_or(0.0),
                price: v.get("price").and_then(Value::as_f64).unwrap_or(0.0),
                product: v.get("product").and_then(Value::as_str).unwrap_or("intraday").to_string(),
                order: v.get("orderId").and_then(Value::as_str).unwrap_or(id).to_string(),
            });
        }
    }
    out
}

/// A Dhan trade and the paper position it matches (the same stock, long,
/// entered the same day within [`LINK_WINDOW_MS`]), each named in the
/// other's `linked`: the Dhan trade takes the paper position's template and
/// initial stop, so its risk and R are known.
pub fn link(records: &mut [TradeRecord]) {
    let mut taken: HashSet<usize> = HashSet::new();
    for d in 0..records.len() {
        if records[d].source != "dhan" || records[d].side != "long" || records[d].entry_price.is_none() {
            continue;
        }
        let best = (0..records.len())
            .filter(|&p| {
                let (a, b) = (&records[d], &records[p]);
                b.source == "paper" && b.origin != "fills" && !taken.contains(&p) && b.symbol.eq_ignore_ascii_case(&a.symbol) && b.entry_day == a.entry_day && (b.entry_time - a.entry_time).abs() <= LINK_WINDOW_MS && b.initial_stop.is_some()
            })
            .min_by_key(|&p| (records[p].entry_time - records[d].entry_time).abs());
        let Some(p) = best else { continue };
        taken.insert(p);
        let (pid, did) = (records[p].id.clone(), records[d].id.clone());
        let (template, stop, basis, rvol, pdh) = (records[p].template.clone(), records[p].initial_stop, records[p].stop_basis.clone(), records[p].rvol, records[p].pdh);
        records[p].linked = Some(did);
        let r = &mut records[d];
        r.linked = Some(pid);
        r.template = template;
        r.initial_stop = stop;
        r.stop_basis = basis;
        r.rvol = rvol;
        r.pdh = pdh;
    }
}
