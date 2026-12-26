//! Company announcements as screener.in lists them on a company's page, for
//! when NSE's and BSE's own APIs turn this server away (as they do from many
//! homes). Screener shows a company's five latest announcements (subject, the
//! time it was filed, a one-line summary and the filing on NSE's or BSE's site)
//! on its page and in the small fragment its page loads, `/announcements/recent/<id>/`.
//! Its market-wide list wants a login and is never asked for.
//!
//! What is kept: each company's items as read, newest first, the last 90 days,
//! in one file (`{data}/filings/screener.json`), so a followed company's list
//! builds up as it is read again. A company's page that financials.rs reads
//! anyway gives its items (and the id the fragment is asked by) for nothing.
//!
//! Who is read: a followed set (`followed`) of at most `FOLLOW_MOST` NSE
//! stocks: the account's holdings and positions, the trade plan's markets, the
//! signed-in accounts' watchlists, the stocks a page asked about lately (a
//! Stock 360, the Announcements panel's holdings), the screens' hits, then the
//! most traded. Each is read again when due (`every`): hourly on a weekday's
//! working hours for the stocks of one's own and those that filed lately, three
//! hours for the rest, less often at night and at weekends. Every request goes
//! through financials.rs's queue: one page to screener.in every 15 s at most,
//! whoever asks, and none for an hour after Screener turns the server away.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tradoor_core::time::{DAY, HOUR, MINUTE};
use tradoor_store::now_ms;

use crate::filings::{category_of, safe_link, Filing, IST};

const HOST: &str = "https://www.screener.in";
/// Days of a company's items kept.
const KEEP_DAYS: i64 = 90;
/// A company's items kept at most.
const KEEP_EACH: usize = 60;
/// A company read this recently is not read again for a page that asks about it.
pub const COMPANY_FOR: i64 = 4 * HOUR;
/// The followed set, at most.
pub const FOLLOW_MOST: usize = 350;
/// Stocks a page asked about, kept followed this long, this many at most.
const ASKED_FOR: i64 = 3 * DAY;
const ASKED_MOST: usize = 150;
/// The kept file is written at most this often while items come in.
const SAVE_EVERY: i64 = MINUTE;
/// A summary longer than this is cut.
const TEXT_MOST: usize = 600;

/// One announcement as Screener lists it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Item {
    /// When it was filed, ms since the epoch.
    pub at: i64,
    /// Its subject as the exchange files it: "General Updates", "Bagging/Receiving of orders/contracts".
    pub subject: String,
    /// Screener's one-line summary.
    pub text: String,
    /// The filing on NSE's or BSE's site.
    pub link: Option<String>,
}

/// The address of a company's page: its NSE ticker or BSE scrip code, escaped.
pub fn company_url(code: &str) -> Option<String> {
    let code = code.trim();
    if code.is_empty() || code.len() > 40 {
        return None;
    }
    let mut out = String::new();
    for b in code.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    Some(format!("{HOST}/company/{out}/"))
}

/// The address of the fragment with a company's latest announcements, by Screener's id.
pub fn recent_url(id: u64) -> String {
    format!("{HOST}/announcements/recent/{id}/")
}

/// Whether an address is one this module may ask: a company's page or its
/// recent announcements, never the market-wide list (it wants a login) nor any other.
pub fn may_ask(url: &str) -> bool {
    let Some(path) = url.strip_prefix(HOST) else { return false };
    if let Some(id) = path.strip_prefix("/announcements/recent/").and_then(|r| r.strip_suffix('/')) {
        return !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
    }
    if let Some(code) = path.strip_prefix("/company/").and_then(|r| r.strip_suffix('/')) {
        return !code.is_empty() && !code.contains('/') && !code.contains('?');
    }
    false
}

/// Screener's id of the company a page is of (`data-company-id`, else its fragment's address).
pub fn company_id(html: &str) -> Option<u64> {
    let digits = |s: &str| -> Option<u64> {
        let d: String = s.chars().take_while(char::is_ascii_digit).collect();
        d.parse().ok().filter(|&n| n > 0)
    };
    if let Some(n) = html.find("data-company-id=\"").and_then(|i| digits(&html[i + "data-company-id=\"".len()..])) {
        return Some(n);
    }
    let i = html.find("/announcements/recent/")?;
    digits(&html[i + "/announcements/recent/".len()..])
}

/// `2026-12-17T11:45:07+05:30` (an offset, `Z`, or none: Mumbai's time) as ms since the epoch.
pub fn parse_time(s: &str) -> Option<i64> {
    let s = s.trim();
    let (local, offset) = if s.len() > 19 { s.split_at(19) } else { (s, "") };
    let at = tradoor_core::time::parse_iso(local)?;
    let off = match offset {
        "" => IST,
        "Z" => 0,
        o => {
            let sign = match o.as_bytes()[0] {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let (h, m) = o[1..].split_once(':').unwrap_or((&o[1..], "0"));
            sign * (h.parse::<i64>().ok()? * HOUR + m.parse::<i64>().ok()? * MINUTE)
        }
    };
    Some(at - off)
}

/// A company's announcements in its page or its fragment: the first
/// `<ul class="list-links">` of the announcements' part, an item a `<li>`.
pub fn parse_items(html: &str) -> Vec<Item> {
    // On the whole page, the announcements' part only (its annual reports are links too).
    let from = html.find("id=\"company-announcements-tab\"").unwrap_or(0);
    let rest = &html[from..];
    let Some(ul) = rest.find("<ul class=\"list-links\"") else { return Vec::new() };
    let rest = &rest[ul..];
    let list = &rest[..rest.find("</ul>").unwrap_or(rest.len())];
    list.split("<li").skip(1).filter_map(parse_item).collect()
}

fn parse_item(li: &str) -> Option<Item> {
    let li = li.split("</li>").next()?;
    let link = li.find("href=\"").and_then(|i| {
        let rest = &li[i + 6..];
        rest.find('"').map(|e| rest[..e].replace("&amp;", "&"))
    });
    // The anchor's text up to its summary is the subject.
    let a = &li[li.find("<a").unwrap_or(0)..];
    let a = &a[a.find('>').map_or(0, |g| g + 1)..];
    let (head, tail) = a.split_once("<div").unwrap_or((a, ""));
    let subject = crate::financials::text_of(head.split("</a>").next().unwrap_or(head));
    let i = tail.find("datetime=\"")?;
    let rest = &tail[i + 10..];
    let at = parse_time(&rest[..rest.find('"')?])?;
    let after = rest.find("</time>").map_or("", |t| &rest[t + 7..]);
    let summary = crate::financials::text_of(after.split("</div>").next().unwrap_or(""));
    let mut text = summary.strip_prefix('-').map_or(summary.as_str(), str::trim).to_string();
    if text.len() > TEXT_MOST {
        let cut = (0..=TEXT_MOST).rev().find(|&i| text.is_char_boundary(i)).unwrap_or(0);
        text.truncate(cut);
        text.push('…');
    }
    if subject.is_empty() {
        return None;
    }
    Some(Item { at, subject, text, link: link.and_then(|l| safe_link(&l)) })
}

/// The file a link names, whatever the host: `MARINE_17122026114359_x.pdf` (the
/// same filing on `nsearchives.nseindia.com` and `.in` is one), or with its query
/// where that names it (BSE's `AnnPdfOpen.aspx?Pname=….pdf`).
pub fn file_of(link: &str) -> String {
    let link = link.split('#').next().unwrap_or(link);
    let (path, query) = link.split_once('?').unwrap_or((link, ""));
    let file = path.rsplit('/').next().unwrap_or("");
    if query.is_empty() {
        file.to_string()
    } else {
        format!("{file}?{query}")
    }
}

/// Whose site a link is on: `nse` or `bse` (any of their hosts), else none.
fn site_of(link: &str) -> Option<&'static str> {
    let host = link.strip_prefix("https://").unwrap_or(link).split(['/', '?', '#']).next().unwrap_or("").to_ascii_lowercase();
    if host.contains("nseindia.") {
        Some("nse")
    } else if host.contains("bseindia.") {
        Some("bse")
    } else {
        None
    }
}

/// Whether two links name different files on the same exchange's site: two filings then,
/// however alike their subjects (two orders won within minutes are two orders).
pub fn other_files(a: Option<&str>, b: Option<&str>) -> bool {
    let (Some(a), Some(b)) = (a, b) else { return false };
    let (fa, fb) = (file_of(a), file_of(b));
    !fa.is_empty() && !fb.is_empty() && fa != fb && site_of(a).is_some() && site_of(a) == site_of(b)
}

/// Whether two items are one filing: its file, else (files on two sites, or none) its subject within a quarter hour.
fn same(a: &Item, b: &Item) -> bool {
    match (a.link.as_deref().map(file_of).filter(|f| !f.is_empty()), b.link.as_deref().map(file_of).filter(|f| !f.is_empty())) {
        (Some(x), Some(y)) if x == y => true,
        _ if other_files(a.link.as_deref(), b.link.as_deref()) => false,
        _ => a.subject.eq_ignore_ascii_case(&b.subject) && (a.at - b.at).abs() <= 15 * MINUTE,
    }
}

/// New items joined to those kept: each once, newest first, the last `KEEP_DAYS` days, `KEEP_EACH` at most.
pub fn merge_items(kept: &mut Vec<Item>, new: Vec<Item>, now: i64) {
    for it in new {
        match kept.iter_mut().find(|k| same(k, &it)) {
            // Read again: Screener's own words may have changed.
            Some(k) => *k = it,
            None => kept.push(it),
        }
    }
    kept.retain(|k| now - k.at <= KEEP_DAYS * DAY);
    kept.sort_by_key(|k| std::cmp::Reverse(k.at));
    kept.truncate(KEEP_EACH);
}

/// One company as kept.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Kept {
    /// When its page or fragment was last read, ms.
    pub at: i64,
    /// `NSE` (its code an NSE ticker) or `BSE` (a scrip code).
    pub exchange: String,
    #[serde(default)]
    pub name: String,
    /// Screener's id, for the fragment.
    #[serde(default)]
    pub id: Option<u64>,
    pub items: Vec<Item>,
}

/// Whether a company read at `at` is still fresh for a page's ask at `now`.
pub fn fresh(at: Option<i64>, now: i64) -> bool {
    at.is_some_and(|at| now - at < COMPANY_FOR)
}

/// How often a followed company is read: hourly on a weekday's working hours
/// (08:00 to 22:00 in Mumbai, filings come in the evening too) for one's own
/// and those that filed lately (`hot`), three hours for the rest; at night and
/// at weekends four and eight.
pub fn every(now: i64, hot: bool) -> i64 {
    let ist = now + IST;
    let day = tradoor_core::time::weekday(ist);
    let hour = ist.rem_euclid(DAY) / HOUR;
    let busy = (1..=5).contains(&day) && (8..22).contains(&hour);
    match (busy, hot) {
        (true, true) => HOUR,
        (true, false) => 3 * HOUR,
        (false, true) => 4 * HOUR,
        (false, false) => 8 * HOUR,
    }
}

/// The followed set: each list in turn (the first the most wanted), each market once, `most` at most.
pub fn followed(lists: &[&[String]], most: usize) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for list in lists {
        for m in list.iter() {
            if out.len() >= most {
                return out;
            }
            if seen.insert(m.as_str()) {
                out.push(m.clone());
            }
        }
    }
    out
}

/// The markets the screens hit: Top Picks first, then every other screen's, in order.
pub fn screen_hits(screens: &[u8]) -> Vec<String> {
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(screens) else { return Vec::new() };
    let list = v.get("screens").and_then(|s| s.as_array()).cloned().unwrap_or_default();
    let hits = |s: &serde_json::Value| s.get("hits").and_then(|h| h.as_array()).cloned().unwrap_or_default().into_iter().filter_map(|h| h.get("market").and_then(|m| m.as_str()).map(str::to_string)).collect::<Vec<_>>();
    let top = list.iter().filter(|s| s.get("id").and_then(|i| i.as_str()) == Some("top-picks")).flat_map(hits);
    let rest = list.iter().filter(|s| s.get("id").and_then(|i| i.as_str()) != Some("top-picks")).flat_map(hits);
    top.chain(rest).collect()
}

/// The next company to read: of those due, the one read longest ago (never read first),
/// in the followed set's order among equals.
pub fn next_due(targets: &[(String, bool)], read_at: impl Fn(&str) -> Option<i64>, now: i64) -> Option<&str> {
    targets
        .iter()
        .enumerate()
        .filter_map(|(i, (code, hot))| {
            let at = read_at(code);
            let due = at.is_none_or(|at| now - at >= every(now, *hot));
            due.then_some((at.unwrap_or(i64::MIN), i, code.as_str()))
        })
        .min_by_key(|&(at, i, _)| (at, i))
        .map(|(_, _, c)| c)
}

/// The kept companies, read and written as one file.
pub struct Store {
    path: PathBuf,
    kept: RwLock<HashMap<String, Kept>>,
    dirty: AtomicBool,
    saved_at: AtomicI64,
    /// Markets a page asked about, with when.
    asked: Mutex<HashMap<String, i64>>,
    /// Markets the owner's pages named (the holdings their browser keeps), with when: apart
    /// from `asked`, so other readers' asks never push them out.
    pinned: Mutex<HashMap<String, i64>>,
    /// How many companies the followed set holds, for the page.
    followed: AtomicUsize,
}

impl Store {
    pub fn open(dir: &Path) -> Arc<Self> {
        let path = dir.join("screener.json");
        let kept = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Arc::new(Self { path, kept: RwLock::new(kept), dirty: AtomicBool::new(false), saved_at: AtomicI64::new(0), asked: Mutex::new(HashMap::new()), pinned: Mutex::new(HashMap::new()), followed: AtomicUsize::new(0) })
    }

    /// A page (or fragment) of a company read at `now`: its id and items kept.
    pub fn absorb(&self, code: &str, exchange: &'static str, name: Option<&str>, html: &str, now: i64) -> usize {
        let items = parse_items(html);
        let n = items.len();
        {
            let mut kept = self.kept.write().unwrap_or_else(|e| e.into_inner());
            let k = kept.entry(code.to_string()).or_default();
            k.at = now;
            k.exchange = exchange.to_string();
            if let Some(name) = name.filter(|n| !n.is_empty()) {
                k.name = name.to_string();
            }
            if let Some(id) = company_id(html) {
                k.id = Some(id);
            }
            merge_items(&mut k.items, items, now);
        }
        self.dirty.store(true, Ordering::Relaxed);
        self.save_if_due(now);
        n
    }

    /// A company with no page on Screener: read, nothing in it.
    pub fn none_there(&self, code: &str, exchange: &'static str, now: i64) {
        let mut kept = self.kept.write().unwrap_or_else(|e| e.into_inner());
        let k = kept.entry(code.to_string()).or_default();
        k.at = now;
        k.exchange = exchange.to_string();
        k.id = None;
        self.dirty.store(true, Ordering::Relaxed);
    }

    /// A company asked for and not read (its own failing): left until due again, its id kept.
    pub fn mark_read(&self, code: &str, exchange: &'static str, now: i64) {
        let mut kept = self.kept.write().unwrap_or_else(|e| e.into_inner());
        let k = kept.entry(code.to_string()).or_default();
        k.at = now;
        k.exchange = exchange.to_string();
    }

    pub fn id(&self, code: &str) -> Option<u64> {
        self.kept.read().unwrap_or_else(|e| e.into_inner()).get(code).and_then(|k| k.id)
    }

    pub fn forget_id(&self, code: &str) {
        if let Some(k) = self.kept.write().unwrap_or_else(|e| e.into_inner()).get_mut(code) {
            k.id = None;
        }
    }

    pub fn read_at(&self, code: &str) -> Option<i64> {
        self.kept.read().unwrap_or_else(|e| e.into_inner()).get(code).map(|k| k.at).filter(|&at| at > 0)
    }

    /// When the company last filed, as kept.
    pub fn last_filed(&self, code: &str) -> Option<i64> {
        self.kept.read().unwrap_or_else(|e| e.into_inner()).get(code).and_then(|k| k.items.first()).map(|i| i.at)
    }

    /// One company's kept items as filings, newest first.
    pub fn filings_of(&self, code: &str) -> Vec<Filing> {
        self.kept.read().unwrap_or_else(|e| e.into_inner()).get(code).map(|k| as_filings(code, k, i64::MIN)).unwrap_or_default()
    }

    /// Every company's items filed since `from`, newest first.
    pub fn recent(&self, from: i64) -> Vec<Filing> {
        let kept = self.kept.read().unwrap_or_else(|e| e.into_inner());
        let mut out: Vec<Filing> = kept.iter().flat_map(|(code, k)| as_filings(code, k, from)).collect();
        out.sort_by_key(|f| std::cmp::Reverse(f.at));
        out
    }

    /// Written when items came in and the last write is a while ago (or `force`).
    pub fn save_if_due(&self, now: i64) {
        if !self.dirty.load(Ordering::Relaxed) || now - self.saved_at.load(Ordering::Relaxed) < SAVE_EVERY {
            return;
        }
        self.save(now);
    }

    fn save(&self, now: i64) {
        let bytes = {
            let kept = self.kept.read().unwrap_or_else(|e| e.into_inner());
            serde_json::to_vec(&*kept)
        };
        let Ok(bytes) = bytes else { return };
        let tmp = self.path.with_extension("tmp");
        if std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, &self.path)).is_ok() {
            self.dirty.store(false, Ordering::Relaxed);
            self.saved_at.store(now, Ordering::Relaxed);
        }
    }

    /// A page asked about a market: followed for a few days.
    pub fn ask(&self, market: &str, now: i64) {
        note(&mut self.asked.lock().unwrap_or_else(|e| e.into_inner()), market, now);
    }

    /// The owner's page named a market (a holding): followed for a few days, ahead of other asks.
    pub fn pin(&self, market: &str, now: i64) {
        note(&mut self.pinned.lock().unwrap_or_else(|e| e.into_inner()), market, now);
    }

    /// The markets pages asked about lately, the owner's first, the latest first.
    pub fn asked(&self, now: i64) -> Vec<String> {
        let latest = |m: &HashMap<String, i64>| {
            let mut v: Vec<(String, i64)> = m.iter().filter(|(_, at)| now - **at < ASKED_FOR).map(|(k, at)| (k.clone(), *at)).collect();
            v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            v.into_iter().map(|(k, _)| k)
        };
        let pinned: Vec<String> = latest(&self.pinned.lock().unwrap_or_else(|e| e.into_inner())).collect();
        let rest: Vec<String> = latest(&self.asked.lock().unwrap_or_else(|e| e.into_inner())).filter(|m| !pinned.contains(m)).collect();
        pinned.into_iter().chain(rest).collect()
    }

    pub fn set_followed(&self, n: usize) {
        self.followed.store(n, Ordering::Relaxed);
    }

    pub fn followed_len(&self) -> usize {
        self.followed.load(Ordering::Relaxed)
    }
}

/// A market noted at `now` in a list of asks: those older than `ASKED_FOR` gone, the oldest
/// giving way past `ASKED_MOST`.
fn note(asked: &mut HashMap<String, i64>, market: &str, now: i64) {
    asked.retain(|_, at| now - *at < ASKED_FOR);
    if asked.len() >= ASKED_MOST
        && !asked.contains_key(market)
        && let Some(old) = asked.iter().min_by_key(|(_, at)| **at).map(|(m, _)| m.clone())
    {
        asked.remove(&old);
    }
    asked.insert(market.to_string(), now);
}

fn as_filings(code: &str, k: &Kept, from: i64) -> Vec<Filing> {
    let exchange = if k.exchange == "BSE" { "BSE" } else { "NSE" };
    k.items
        .iter()
        .filter(|i| i.at >= from)
        .map(|i| Filing {
            symbol: code.to_string(),
            exchange,
            market: None,
            company: if k.name.is_empty() { code.to_string() } else { k.name.clone() },
            at: i.at,
            category: category_of(&i.subject, &i.text),
            subject: i.subject.clone(),
            text: i.text.clone(),
            link: i.link.clone(),
            source: Some("screener"),
        })
        .collect()
}

/// A followed market as Screener names it: its code there (NSE ticker, else BSE
/// scrip code), the exchange of that code, and the company's name.
fn target_of(indices: &crate::indices::Indices, market: &str) -> Option<(String, &'static str, Option<String>)> {
    use crate::bhavcopy::Exch;
    let symbol = market.strip_prefix("index:").unwrap_or(market);
    let (nse, bse) = (indices.exchange(Exch::Nse), indices.exchange(Exch::Bse));
    let own = nse.and_then(|b| b.stock_of(symbol)).or_else(|| bse.and_then(|b| b.stock_of(symbol)))?;
    if let Some(n) = nse.and_then(|b| b.symbol_of_isin(&own.isin).and_then(|s| b.stock_of(&s))) {
        return Some((n.ticker, "NSE", n.name));
    }
    let b = bse.and_then(|b| b.symbol_of_isin(&own.isin).and_then(|s| b.stock_of(&s)))?;
    Some((b.code?, "BSE", b.name))
}

/// The followed set read again, a company at a time, for as long as the server runs.
pub fn start(filings: Arc<crate::filings::Filings>, indices: Arc<crate::indices::Indices>, pool: deadpool_postgres::Pool, live: Option<Arc<crate::live::LiveHub>>) {
    tokio::spawn(async move {
        // A while after start: the stocks built, financials.rs's first page asked.
        tokio::time::sleep(Duration::from_secs(180)).await;
        let store = filings.screener();
        let mut targets: Vec<(String, &'static str, Option<String>, bool)> = Vec::new();
        let mut built_at = i64::MIN / 2; // halved: `now - i64::MIN` overflows, and then never comes due
        let mut turnover: (i64, Vec<String>) = (-1, Vec::new());
        loop {
            let now = now_ms();
            if now - built_at > 10 * MINUTE {
                let (held, plan) = live.as_ref().map(|l| (l.position_markets(), l.trade_markets())).unwrap_or_default();
                let watch = crate::live::account_watchlists(&pool).await;
                let asked = store.asked(now);
                let nse = indices.nse_stocks();
                let hits = nse.as_ref().and_then(|b| b.screens()).map(|s| screen_hits(&s)).unwrap_or_default();
                let today = (now + IST).div_euclid(DAY);
                if let (true, Some(b)) = (turnover.0 != today, nse.clone()) {
                    let list = tokio::task::spawn_blocking(move || b.tickers_by_turnover(20).iter().map(|t| crate::live::nse_market(t)).collect::<Vec<_>>()).await.unwrap_or_default();
                    turnover = (today, list);
                }
                let own: HashSet<&String> = held.iter().chain(&plan).chain(&watch).chain(&asked).collect();
                let chosen = followed(&[&held, &plan, &watch, &asked, &hits, &turnover.1], FOLLOW_MOST);
                let mut seen = HashSet::new();
                targets = chosen.iter().filter_map(|m| target_of(&indices, m).map(|(c, x, n)| (c, x, n, own.contains(m)))).filter(|t| seen.insert(t.0.clone())).collect();
                store.set_followed(targets.len());
                built_at = now;
            }
            // Hot: one's own, or filed in the last three days.
            let hot: Vec<(String, bool)> = targets.iter().map(|(c, _, _, own)| (c.clone(), *own || store.last_filed(c).is_some_and(|at| now - at < 3 * DAY))).collect();
            let next = next_due(&hot, |c| store.read_at(c), now).map(str::to_string);
            match next.and_then(|c| targets.iter().find(|t| t.0 == c).cloned()) {
                Some((code, exchange, name, _)) => {
                    if let Err(e) = filings.screener_fetch(&code, exchange, name.as_deref()).await {
                        tracing::info!(error = format!("{e:#}"), code, "reading a company's announcements from screener.in");
                        // Screener turning the server away: financials.rs waits the hour out; so does this.
                        if !filings.screener_open() {
                            tokio::time::sleep(Duration::from_secs(5 * 60)).await;
                        } else {
                            // Its own failing: not asked again until due.
                            store.mark_read(&code, exchange, now_ms());
                        }
                    }
                    // A little room for a page's ask between the queue's own.
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
                None => {
                    store.save_if_due(now_ms());
                    tokio::time::sleep(Duration::from_secs(60)).await;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MARINE's page as Screener served it (Dec 2026), its announcements' part and two annual reports, trimmed.
    const PAGE: &str = include_str!("../tests/fixtures/screener_marine.html");

    fn at(y: i64, mo: u32, d: u32, h: i64, mi: i64, s: i64) -> i64 {
        tradoor_core::time::days_from_civil(y, mo, d) * DAY + h * HOUR + mi * MINUTE + s * 1000 - IST
    }

    #[test]
    fn a_company_page_s_announcements_read() {
        let items = parse_items(PAGE);
        assert_eq!(items.len(), 5, "the annual reports are not announcements");
        let first = &items[0];
        assert_eq!(first.subject, "General Updates");
        assert_eq!(first.at, at(2026, 12, 17, 11, 45, 7), "11:45:07 in Mumbai");
        assert_eq!(first.text, "Inaugurated DG set integration and testing plant at Palghar via subsidiary; enters GOEM segment with up to 2 MW testing.");
        assert_eq!(first.link.as_deref(), Some("https://nsearchives.nseindia.in/corporate/MARINE_17122026114359_Signed_Regulation_SEBI_Update_Palghar.pdf"));
        assert_eq!(items[1].subject, "Bagging/Receiving of orders/contracts");
        assert!(items[1].text.starts_with("Marine Electricals secures ₹25.93 crore orders"), "{}", items[1].text);
        assert_eq!(category_of(&items[1].subject, &items[1].text), "order");
        assert_eq!(category_of(&items[3].subject, &items[3].text), "order", "Awarding of order(s)/contract(s)");
        assert_eq!(category_of(&first.subject, &first.text), "other");
        assert_eq!(company_id(PAGE), Some(1274579));
    }

    #[test]
    fn the_fragment_reads_as_the_page_does() {
        let from = PAGE.find("<div class=\"flex\">").unwrap();
        let fragment = &PAGE[from..PAGE.find("Annual reports").unwrap()];
        assert_eq!(parse_items(fragment), parse_items(PAGE));
        assert_eq!(company_id(fragment), Some(1274579), "by the fragment's own address");
    }

    #[test]
    fn times_are_read_with_their_offset() {
        assert_eq!(parse_time("2026-12-17T11:45:07+05:30"), Some(at(2026, 12, 17, 11, 45, 7)));
        assert_eq!(parse_time("2026-12-17T06:15:07Z"), Some(at(2026, 12, 17, 11, 45, 7)));
        assert_eq!(parse_time("2026-12-17T11:45:07"), Some(at(2026, 12, 17, 11, 45, 7)), "none: Mumbai's");
        assert_eq!(parse_time("2026-12-17T01:00:00-04:00"), Some(at(2026, 12, 17, 10, 30, 0)));
        assert_eq!(parse_time("17 Dec"), None);
        assert_eq!(parse_time("2026-12-17T11:45:07+xx"), None);
    }

    #[test]
    fn an_item_with_no_summary_or_an_unsafe_link() {
        let html = r#"<ul class="list-links"><li><a href="javascript:alert(1)">Outcome of Board Meeting <div class="ink-600 smaller"><time datetime="2026-12-01T16:00:00+05:30">1 Dec</time></div></a></li><li><a href="https://evil.example/x.pdf">No time here</a></li></ul>"#;
        let items = parse_items(html);
        assert_eq!(items.len(), 1, "an item with no time is left out");
        assert_eq!((items[0].subject.as_str(), items[0].text.as_str(), items[0].link.as_deref()), ("Outcome of Board Meeting", "", None));
        assert_eq!(safe_link("https://www.bseindia.com/xml-data/corpfiling/AttachLive/a.pdf").as_deref(), Some("https://www.bseindia.com/xml-data/corpfiling/AttachLive/a.pdf"));
        assert_eq!(safe_link("http://nsearchives.nseindia.com/a.pdf"), None, "https only");
        assert_eq!(safe_link("https://nseindia.com.evil.example/a.pdf"), None);
        assert_eq!(safe_link("https://nsearchives.nseindia.com/a\".pdf"), None);
    }

    #[test]
    fn a_link_s_file_is_its_name_or_its_query() {
        assert_eq!(file_of("https://nsearchives.nseindia.in/corporate/MARINE_1.pdf"), file_of("https://nsearchives.nseindia.com/corporate/MARINE_1.pdf"));
        let (a, b) = (file_of("https://www.bseindia.com/stockinfo/AnnPdfOpen.aspx?Pname=9e00.pdf"), file_of("https://www.bseindia.com/stockinfo/AnnPdfOpen.aspx?Pname=d0a8.pdf"));
        assert_ne!(a, b, "BSE's filings differ by their query alone");
        assert_eq!(file_of("https://x.bseindia.com/a/"), "");
    }

    #[test]
    fn items_read_again_are_kept_once() {
        let now = at(2026, 12, 19, 12, 0, 0);
        let mut kept = parse_items(PAGE);
        let again = parse_items(PAGE);
        merge_items(&mut kept, again, now);
        assert_eq!(kept.len(), 5);
        // The same filing linked on .com rather than .in, a minute apart.
        let mut moved = kept[0].clone();
        moved.link = Some(moved.link.unwrap().replace(".nseindia.in/", ".nseindia.com/"));
        moved.at += MINUTE;
        let old = Item { at: now - 100 * DAY, subject: "Old".into(), text: String::new(), link: None };
        let new = Item { at: now - HOUR, subject: "Newest".into(), text: String::new(), link: None };
        merge_items(&mut kept, vec![moved, old, new], now);
        assert_eq!(kept.len(), 6, "one new; the 100-day-old one dropped");
        assert_eq!(kept[0].subject, "Newest");
        // Two orders under one subject minutes apart, each its own file on NSE's site: two.
        let order = |at: i64, file: &str| Item { at, subject: "Bagging/Receiving of orders/contracts".into(), text: String::new(), link: Some(format!("https://nsearchives.nseindia.in/corporate/{file}")) };
        let mut two = Vec::new();
        merge_items(&mut two, vec![order(now - HOUR, "X_1.pdf"), order(now - HOUR + 5 * MINUTE, "X_2.pdf")], now);
        assert_eq!(two.len(), 2);
        // The same filing linked on BSE's site and NSE's: one, by subject and time.
        let mut bse = order(now - HOUR + MINUTE, "x");
        bse.link = Some("https://www.bseindia.com/xml-data/corpfiling/AttachLive/a.pdf".into());
        merge_items(&mut two, vec![bse], now);
        assert_eq!(two.len(), 2);
    }

    #[test]
    fn the_followed_set_is_built_in_order_and_capped() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let (held, plan, watch, asked, hits, turnover) = (s(&["A", "B"]), s(&["B", "C"]), s(&["D"]), s(&["E", "A"]), s(&["F", "G"]), s(&["H", "I", "J"]));
        assert_eq!(followed(&[&held, &plan, &watch, &asked, &hits, &turnover], 100), s(&["A", "B", "C", "D", "E", "F", "G", "H", "I", "J"]));
        assert_eq!(followed(&[&held, &plan, &watch, &asked, &hits, &turnover], 4), s(&["A", "B", "C", "D"]), "the most liquid fill the rest, never past the cap");
        let screens = br#"{"screens":[{"id":"breakout","hits":[{"market":"index:X_NS"},{"market":"index:Y_NS"}]},{"id":"top-picks","hits":[{"market":"index:Y_NS"}]}]}"#;
        assert_eq!(screen_hits(screens), s(&["index:Y_NS", "index:X_NS", "index:Y_NS"]), "Top Picks first");
    }

    #[test]
    fn a_kept_company_expires_and_comes_due() {
        let now = at(2026, 12, 16, 11, 0, 0); // a Wednesday, 11:00
        assert!(fresh(Some(now - COMPANY_FOR + 1), now));
        assert!(!fresh(Some(now - COMPANY_FOR), now));
        assert!(!fresh(None, now));
        assert_eq!(every(now, true), HOUR);
        assert_eq!(every(now, false), 3 * HOUR);
        assert_eq!(every(at(2026, 12, 16, 23, 0, 0), false), 8 * HOUR, "at night");
        assert_eq!(every(at(2026, 12, 19, 11, 0, 0), true), 4 * HOUR, "a Saturday");
        let targets = vec![("A".to_string(), false), ("B".to_string(), true), ("C".to_string(), false), ("D".to_string(), false)];
        let read: HashMap<&str, i64> = [("A", now - 2 * HOUR), ("B", now - 2 * HOUR), ("C", now - 4 * HOUR)].into();
        let read_at = |c: &str| read.get(c).copied();
        assert_eq!(next_due(&targets, read_at, now), Some("D"), "never read first");
        let targets = &targets[..3];
        assert_eq!(next_due(targets, read_at, now), Some("C"), "the longest ago of those due (A is not, B and C are)");
        assert_eq!(next_due(&targets[..2], read_at, now), Some("B"));
        assert_eq!(next_due(&targets[..1], read_at, now), None);
    }

    #[test]
    fn the_market_wide_list_is_never_asked() {
        assert!(!may_ask("https://www.screener.in/announcements/"));
        assert!(!may_ask("https://www.screener.in/announcements/?page=2"));
        assert!(!may_ask("https://www.screener.in/announcements/important/1274579/"));
        assert!(!may_ask("https://www.screener.in/company//"));
        assert!(!may_ask("https://www.screener.in/register/"));
        assert!(!may_ask("https://example.com/company/X/"));
        assert!(may_ask(&recent_url(1274579)));
        assert_eq!(company_url("M&M").as_deref(), Some("https://www.screener.in/company/M%26M/"));
        assert!(may_ask(&company_url("M&M").unwrap()));
        assert!(may_ask(&company_url("543287").unwrap()));
        assert_eq!(company_url(""), None);
        assert!(company_url("../announcements").is_none_or(|u| may_ask(&u) && !u.contains("/announcements/")));
    }

    #[test]
    fn the_store_keeps_and_answers() {
        let dir = std::env::temp_dir().join(format!("tradoor-screener-news-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let now = at(2026, 12, 19, 12, 0, 0);
        let store = Store::open(&dir);
        assert_eq!(store.absorb("MARINE", "NSE", Some("Marine Electricals (India) Ltd"), PAGE, now), 5);
        assert_eq!(store.id("MARINE"), Some(1274579));
        assert_eq!(store.read_at("MARINE"), Some(now));
        let f = store.filings_of("MARINE");
        assert_eq!((f[0].exchange, f[0].source, f[0].company.as_str()), ("NSE", Some("screener"), "Marine Electricals (India) Ltd"));
        assert_eq!(store.recent(at(2026, 12, 9, 0, 0, 0)).len(), 2, "filed since 9 Dec");
        store.save(now);
        assert_eq!(Store::open(&dir).filings_of("MARINE"), f, "read back from its file");
        store.ask("index:A_NS", now - 4 * DAY);
        store.ask("index:B_NS", now - HOUR);
        store.ask("index:C_NS", now);
        assert_eq!(store.asked(now), ["index:C_NS", "index:B_NS"], "the latest first; one asked four days ago no more");
        // The owner's holdings stay followed whatever other readers ask.
        store.pin("index:HELD_NS", now - HOUR);
        for i in 0..ASKED_MOST + 20 {
            store.ask(&format!("index:X{i}_NS"), now);
        }
        let asked = store.asked(now);
        assert_eq!(asked[0], "index:HELD_NS");
        assert_eq!(asked.len(), 1 + ASKED_MOST, "other asks capped as before");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
