//! Company announcements filed with NSE: orders won, results, board meetings,
//! dividends, ratings and the rest, read from the JSON behind nseindia.com's
//! Corporate Filings page. It is not an official feed: it wants the cookies a
//! visit to the site's home page sets, and it may change or turn this server
//! away; read only when NSE's Bhavcopy is.
//!
//! The last `RECENT_DAYS` days of every company are kept, a file a day under
//! `{data}/filings/nse/{YYYYMMDD}.json`, today's read again every quarter hour
//! from 08:00 to midnight in Mumbai; one company's older filings are asked for
//! when they are, and kept a few hours. Each is given a category from its
//! subject and summary, an order won among them.
//!
//! When NSE's site and BSE's API turn the server away (as they do from many
//! homes), the exchanges' own RSS feeds stand in (filing_feeds.rs): NSE's
//! announcements and structured feeds on its archive server, BSE's announcements
//! on its www host, read every 5 to 30 minutes, their items kept in the same day
//! files, so the days build up and are never asked for again. The feed holds only the
//! latest items, so a followed set of companies is also read from screener.in
//! (screener_news.rs) and joined in, each filing once (`dedup`); a company a
//! page asks about is read there when NSE does not answer for it. While an
//! exchange is left alone after turning the server away, nothing is asked of it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use anyhow::{bail, Context};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tradoor_core::time::{civil_from_days, DAY, HOUR, MINUTE};
use tradoor_store::now_ms;

use crate::dns::Doh;
use crate::filing_feeds::{Feed, FeedState, ScripMap};

const HOME: &str = "https://www.nseindia.com/";
const API: &str = "https://www.nseindia.com/api/corporate-announcements?index=equities";
const REFERER: &str = "https://www.nseindia.com/companies-listing/corporate-filings-announcements";
/// Days kept of every company's filings.
const RECENT_DAYS: i64 = 90;
/// After BSE turns the server away, it is asked again this much later.
const BSE_BACK_OFF: i64 = HOUR;
/// One scrip's corporate actions from BSE, kept as a file, read again this often.
const ACTIONS_EVERY: i64 = 7 * DAY;
/// Of BSE's, fewer: each day is many pages.
const BSE_BACK: i64 = 5;
/// Mumbai is UTC+5:30.
pub const IST: i64 = 5 * HOUR + 30 * MINUTE;
const POLL: Duration = Duration::from_secs(15 * 60);
/// A day's file read this long after the day ended (IST) holds the whole day; one read earlier,
/// say while the machine slept through the evening, is read again.
const SETTLED_AFTER: i64 = 2 * HOUR;
/// The last days whose files are read again until they hold the whole day.
const RECHECK_DAYS: i64 = 4;

/// Whether `path`, the file of IST day `day`, was written once the day was over.
fn settled(path: &std::path::Path, day: i64) -> bool {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .is_some_and(|t| written_after_day(t.as_millis() as i64, day))
}

/// A write at `at_ms` (UTC) came after IST day `day` ended, with a margin for late filings.
fn written_after_day(at_ms: i64, day: i64) -> bool {
    at_ms + IST >= (day + 1) * DAY + SETTLED_AFTER
}
/// One company's older filings, kept this long once asked for.
const COMPANY_FOR: i64 = 6 * HOUR;
/// A summary longer than this is cut: the filing itself is a link away.
const TEXT_MOST: usize = 600;

/// One filing.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Filing {
    /// NSE's ticker (`M&M`), or BSE's scrip code (`500325`).
    pub symbol: String,
    /// `NSE` or `BSE`.
    pub exchange: &'static str,
    /// The stock as the page names it (`index:M_M_NS`), where it is listed here.
    #[serde(default)]
    pub market: Option<String>,
    pub company: String,
    /// When it was filed, milliseconds since the epoch.
    pub at: i64,
    /// NSE's subject: "Outcome of Board Meeting", "Bagging/Receiving of orders/contracts".
    pub subject: String,
    /// The company's own summary.
    pub text: String,
    /// The filing as filed, a PDF on NSE's archive.
    pub link: Option<String>,
    pub category: &'static str,
    /// Where it was read, when not from the exchange itself: `screener` (screener.in).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<&'static str>,
}

/// A filing's link as shown: `https` on NSE's or BSE's own sites only (a page
/// opens it as is), a space escaped; anything else none.
pub fn safe_link(link: &str) -> Option<String> {
    let link = link.trim();
    let rest = link.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?.to_ascii_lowercase();
    let on = |site: &str| host == site || host.strip_suffix(site).is_some_and(|h| h.ends_with('.'));
    if !(on("nseindia.com") || on("nseindia.in") || on("bseindia.com")) {
        return None;
    }
    if link.chars().any(|c| c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | '\\' | '`')) {
        return None;
    }
    Some(link.replace(' ', "%20"))
}

/// What a filing is about, from its subject and summary: the first that fits.
const CATEGORIES: &[(&str, &[&str])] = &[
    ("order", &["bagging", "receiving of order", "order received", "orders received", "work order", "purchase order", "letter of award", "letter of acceptance", "loa ", "contract award", "awarding of order", "awarded", "secured an order", "receipt of order"]),
    ("results", &["financial result", "quarterly result", "audited result", "unaudited result"]),
    ("board", &["board meeting", "outcome of board"]),
    ("dividend", &["dividend"]),
    ("bonus", &["bonus", "split", "sub-division", "subdivision"]),
    ("rating", &["credit rating", "rating"]),
    ("deal", &["acquisition", "amalgamation", "merger", "scheme of arrangement", "joint venture", "investment in"]),
    ("fundraise", &["preferential", "qip", "rights issue", "allotment", "warrants", "fund raising", "raising of funds"]),
    ("insider", &["sast", "insider trading", "regulation 29", "regulation 31", "reg. 29", "reg. 31", "pledge", "encumbrance"]),
    ("meeting", &["analyst", "investor meet", "earnings call", "conference call", "investor presentation"]),
    ("agm", &["agm", "egm", "annual general", "extra-ordinary general", "postal ballot", "e-voting"]),
];

pub fn category_of(subject: &str, text: &str) -> &'static str {
    let subject = subject.to_ascii_lowercase();
    let text = text.to_ascii_lowercase();
    // The subject first: a summary mentions much it is not about.
    for &(name, words) in CATEGORIES {
        if words.iter().any(|w| subject.contains(w)) {
            return name;
        }
    }
    // An order is often filed under "General Updates": its summary says so.
    if CATEGORIES[0].1.iter().any(|w| text.contains(w)) {
        return "order";
    }
    "other"
}

/// NSE's answer as filings, whatever of its fields it carries.
pub fn parse(answer: &Value) -> Vec<Filing> {
    let rows = answer.as_array().or_else(|| answer["data"].as_array()).cloned().unwrap_or_default();
    rows.iter()
        .filter_map(|r| {
            let s = |k: &str| r[k].as_str().map(str::trim).filter(|v| !v.is_empty());
            let symbol = s("symbol")?.to_string();
            let subject = s("desc").or(s("subject")).unwrap_or("Announcement").to_string();
            let mut text = s("attchmntText").or(s("text")).unwrap_or("").replace(['\r', '\n'], " ");
            if text.len() > TEXT_MOST {
                let cut = (0..=TEXT_MOST).rev().find(|&i| text.is_char_boundary(i)).unwrap_or(0);
                text.truncate(cut);
                text.push('…');
            }
            let at = s("sort_date").and_then(parse_sort_date).or_else(|| s("an_dt").and_then(parse_an_dt))?;
            Some(Filing {
                exchange: "NSE",
                market: None,
                company: s("sm_name").unwrap_or(&symbol).to_string(),
                category: category_of(&subject, &text),
                // A full address, or (as some of NSE's answers give it) a file on its archive.
                link: s("attchmntFile").filter(|l| *l != "-").map(|l| if l.starts_with("https://") { l.to_string() } else { format!("https://nsearchives.nseindia.com/corporate/ANNC/{l}") }).and_then(|l| safe_link(&l)),
                symbol,
                at,
                subject,
                text,
                source: None,
            })
        })
        .collect()
}

const BSE_API: &str = "https://api.bseindia.com/BseIndiaAPI/api/AnnSubCategoryGetData/w";
/// BSE's corporate actions, by ex-date (as BseIndiaApi's `actions` asks them).
const BSE_ACTIONS: &str = "https://api.bseindia.com/BseIndiaAPI/api/DefaultData/w";

/// A corporate action as BSE lists it: its ex-date and what it is.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Action {
    /// The ex-date, days since the epoch.
    pub day: i64,
    /// BSE's words: "Interim Dividend - Rs. - 18.0000", "Bonus issue 1:1".
    pub purpose: String,
    /// `dividend`, `bonus`, `split`, `rights`, `buyback` or `other`.
    #[serde(skip_deserializing, default = "other_kind")]
    pub kind: &'static str,
}

fn other_kind() -> &'static str {
    "other"
}

/// What an action is, from BSE's words or NSE's short ones (its PR files'
/// `bc`): `INTDIV - RS 3 PER SH`, `FVSPLT FRM RS 10 TO RS 2`, `CNSLDATNRE1 TO RS10`,
/// `RIGHTS97:1000@PRMRS140/-`, `BUY BACK`, `BONUS 1:1`.
pub fn action_kind(purpose: &str) -> &'static str {
    let p = purpose.to_ascii_lowercase();
    if p.contains("bonus") {
        "bonus"
    } else if p.contains("split") || p.contains("splt") || p.contains("sub-division") || p.contains("subdivision") || p.contains("consolidat") || p.contains("cnsldatn") {
        "split"
    } else if p.contains("buy back") || p.contains("buyback") {
        "buyback"
    } else if p.contains("right") {
        "rights"
    } else if p.contains("dividend") || p.contains("div ") || p.contains("div-") || p.contains("intdiv") || p.starts_with("div") || p.contains("spl div") || p.contains("fnldiv") {
        "dividend"
    } else {
        "other"
    }
}

/// BSE's corporate actions answer as actions: `exdate` (YYYYMMDD) and `Purpose`.
pub fn parse_actions(answer: &Value) -> Vec<Action> {
    let rows = answer.as_array().or_else(|| answer["Table"].as_array()).cloned().unwrap_or_default();
    let mut out: Vec<Action> = rows
        .iter()
        .filter_map(|r| {
            let ex = r["exdate"].as_str().map(str::trim).filter(|s| s.len() == 8)?;
            let day = tradoor_core::time::days_from_civil(ex[..4].parse().ok()?, ex[4..6].parse().ok()?, ex[6..].parse().ok()?);
            let purpose = r["Purpose"].as_str().map(str::trim).filter(|s| !s.is_empty())?.to_string();
            Some(Action { day, kind: action_kind(&purpose), purpose })
        })
        .collect();
    out.sort_by_key(|a| a.day);
    out.dedup();
    out
}
const BSE_PDF: &str = "https://www.bseindia.com/xml-data/corpfiling/AttachLive/";
/// Pages of BSE's answer read at most: fifty filings a page.
const BSE_PAGES: u32 = 40;

/// BSE's answer (`Table`) as filings: its scrip code as the symbol.
pub fn parse_bse(answer: &Value) -> Vec<Filing> {
    let rows = answer["Table"].as_array().cloned().unwrap_or_default();
    rows.iter()
        .filter_map(|r| {
            let s = |k: &str| r[k].as_str().map(str::trim).filter(|v| !v.is_empty());
            let code = r["SCRIP_CD"].as_i64().map(|c| c.to_string()).or_else(|| s("SCRIP_CD").map(str::to_string))?;
            let subject = s("NEWSSUB").or(s("HEADLINE")).unwrap_or("Announcement").to_string();
            let headline = s("HEADLINE").unwrap_or("").replace(['\r', '\n'], " ");
            let mut text = if headline == subject { String::new() } else { headline };
            if text.len() > TEXT_MOST {
                let cut = (0..=TEXT_MOST).rev().find(|&i| text.is_char_boundary(i)).unwrap_or(0);
                text.truncate(cut);
                text.push('…');
            }
            let at = s("DT_TM").or(s("NEWS_DT")).and_then(parse_bse_time)?;
            let kind = format!("{} {} {subject}", s("CATEGORYNAME").unwrap_or(""), s("SUBCATNAME").unwrap_or(""));
            Some(Filing {
                company: s("SLONGNAME").unwrap_or(&code).to_string(),
                exchange: "BSE",
                market: None,
                category: category_of(&kind, &text),
                // A file on BSE's archive, or (as its RSS feed's items are kept) a full address.
                link: s("ATTACHMENTNAME").and_then(|a| safe_link(&if a.starts_with("https://") { a.to_string() } else { format!("{BSE_PDF}{a}") })),
                symbol: code,
                at,
                subject,
                text,
                source: None,
            })
        })
        .collect()
}

/// BSE's list of securities as scrips: `SCRIP_CD`, `scrip_id`, `ISIN_NUMBER`, `INDUSTRY`.
pub fn parse_scrips(answer: &Value) -> Vec<Scrip> {
    let rows = answer.as_array().or_else(|| answer["Table"].as_array()).cloned().unwrap_or_default();
    rows.iter()
        .filter_map(|r| {
            let s = |k: &str| r[k].as_str().map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
            let code = s("SCRIP_CD").or_else(|| r["SCRIP_CD"].as_i64().map(|c| c.to_string()))?;
            Some(Scrip { code, id: s("scrip_id").unwrap_or_default(), isin: s("ISIN_NUMBER").unwrap_or_default(), industry: s("INDUSTRY").unwrap_or_default() })
        })
        .collect()
}

/// `2026-06-25T11:02:46.533`, in Mumbai.
fn parse_bse_time(s: &str) -> Option<i64> {
    let s = s.split('.').next()?.replace('T', " ");
    parse_sort_date(&s)
}

/// `2026-12-13 18:30:15`, in Mumbai.
fn parse_sort_date(s: &str) -> Option<i64> {
    let (date, time) = s.split_once(' ').unwrap_or((s, "00:00:00"));
    let day = tradoor_core::time::parse_iso(date)?;
    let mut t = time.split(':').map(|p| p.parse::<i64>().ok());
    let (h, m, sec) = (t.next().flatten().unwrap_or(0), t.next().flatten().unwrap_or(0), t.next().flatten().unwrap_or(0));
    Some(day + h * HOUR + m * MINUTE + sec * 1000 - IST)
}

/// `13-Dec-2026 18:30:15`, in Mumbai.
/// One item of NSE's RSS feed of announcements.
#[derive(Debug, PartialEq)]
pub struct RssItem {
    pub company: String,
    pub link: String,
    pub subject: String,
    pub text: String,
    /// `08-NOV-2026 14:53:00`, as NSE's answers write `an_dt`.
    pub an_dt: String,
    /// The ticker the attachment's file name starts with (`RELIANCE_08112026…pdf`), if any.
    pub file_ticker: Option<String>,
}

pub(crate) fn unescape(s: &str) -> String {
    let s = s.trim();
    let s = s.strip_prefix("<![CDATA[").and_then(|x| x.strip_suffix("]]>")).unwrap_or(s);
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'").replace("&amp;", "&").trim().to_string()
}

/// NSE's RSS feed: title (the company), link (the filing), description (its
/// summary, then `|SUBJECT: …`) and pubDate (`08-NOV-2026 14:53`, Mumbai's time).
pub fn parse_rss(xml: &str) -> Vec<RssItem> {
    let tag = |item: &str, name: &str| -> Option<String> {
        let open = format!("<{name}>");
        let start = item.find(&open)? + open.len();
        let end = item[start..].find(&format!("</{name}>"))? + start;
        Some(unescape(&item[start..end]))
    };
    xml.split("<item>")
        .skip(1)
        .filter_map(|item| {
            let item = item.split("</item>").next()?;
            let company = tag(item, "title")?;
            let link = tag(item, "link").unwrap_or_default();
            let description = tag(item, "description").unwrap_or_default();
            let (text, subject) = match description.rsplit_once("|SUBJECT:") {
                Some((t, s)) => (t.trim().to_string(), s.trim().to_string()),
                None => (description.clone(), "Announcement".to_string()),
            };
            let date = tag(item, "pubDate")?;
            let an_dt = if date.matches(':').count() == 1 { format!("{date}:00") } else { date };
            let file = link.rsplit('/').next().unwrap_or("");
            let file_ticker = file.split('_').next().filter(|t| file.contains('_') && !t.is_empty()).map(|t| t.to_ascii_uppercase());
            Some(RssItem { company, link, subject, text, an_dt, file_ticker })
        })
        .collect()
}

/// A company's name as matched between NSE's feed and its Bhavcopy: letters and
/// digits only, upper case, without a trailing LIMITED or LTD.
pub fn name_key(name: &str) -> String {
    let k: String = name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_uppercase();
    k.strip_suffix("LIMITED").or_else(|| k.strip_suffix("LTD")).unwrap_or(&k).to_string()
}

pub(crate) fn parse_an_dt(s: &str) -> Option<i64> {
    const MONTHS: [&str; 12] = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];
    let (date, time) = s.split_once(' ').unwrap_or((s, "00:00:00"));
    let mut p = date.split('-');
    let (d, mon, y) = (p.next()?.parse::<u32>().ok()?, p.next()?.to_ascii_uppercase(), p.next()?.parse::<i64>().ok()?);
    let m = MONTHS.iter().position(|x| *x == mon)? as u32 + 1;
    parse_sort_date(&format!("{y:04}-{m:02}-{d:02} {time}"))
}

/// `13-12-2026`, as NSE's dates are asked.
fn ddmmyyyy(day: i64) -> String {
    let (y, m, d) = civil_from_days(day);
    format!("{d:02}-{m:02}-{y:04}")
}

fn compact(day: i64) -> String {
    let (y, m, d) = civil_from_days(day);
    format!("{y:04}{m:02}{d:02}")
}

pub struct Filings {
    dir: PathBuf,
    /// BSE's days, beside NSE's.
    bse_dir: PathBuf,
    http: reqwest::Client,
    /// The cookies NSE's home page set, sent with each question.
    cookies: Mutex<Option<(i64, String)>>,
    /// The recent days' filings, newest first.
    recent: RwLock<Vec<Filing>>,
    /// One company's filings asked for, with when.
    companies: Mutex<HashMap<String, (i64, Arc<Vec<Filing>>)>>,
    /// One scrip's corporate actions asked for, with when.
    actions: Mutex<HashMap<String, (i64, Arc<Vec<Action>>)>>,
    /// Until when NSE is left alone after turning the server away.
    nse_blocked_until: AtomicI64,
    /// BSE's active equity scrips: code, ticker, ISIN, industry.
    bse_scrips: RwLock<Vec<Scrip>>,
    /// Until when BSE is left alone after turning the server away.
    bse_blocked_until: AtomicI64,
    /// When NSE's RSS feed was last read, ms; 0 before.
    rss_at: AtomicI64,
    /// NSE's stocks, to give each RSS item its ticker.
    nse: Option<Arc<crate::bhavcopy::Bhavcopy>>,
    /// One company's filings or actions asked of NSE or BSE for a page, a few at a time: a
    /// crowd of charts opening (any reader's, signed in or not) is not a burst at the exchanges.
    on_demand: tokio::sync::Semaphore,
    /// screener.in's announcements of the followed companies (screener_news.rs).
    screener: Arc<crate::screener_news::Store>,
    /// screener.in's queue (financials.rs), every page to it asked through: set once it starts.
    screener_queue: std::sync::OnceLock<Arc<crate::financials::Financials>>,
    /// A page's own asks of screener.in, a couple at a time; one company's once.
    screener_demand: Arc<tokio::sync::Semaphore>,
    screener_reading: Mutex<std::collections::HashSet<String>>,
    /// When NSE and BSE last answered and last turned the server away, ms (0: never).
    nse_ok_at: AtomicI64,
    nse_refused_at: AtomicI64,
    bse_ok_at: AtomicI64,
    bse_refused_at: AtomicI64,
    /// BSE's stocks (scrip code and ISIN), to give a BSE filing its NSE ticker.
    bse: Option<Arc<crate::bhavcopy::Bhavcopy>>,
    /// NSE's calendar: a feed with no item on a trading day is a gap.
    clock: tradoor_brokers::NseClock,
    /// What is known of each RSS feed's reads (filing_feeds.rs).
    feeds: Mutex<HashMap<Feed, FeedState>>,
    /// BSE scrip codes to NSE tickers, with when it was built.
    scrip_map: Mutex<(i64, Arc<ScripMap>)>,
    /// Corporate actions from NSE's feed of them, by ticker: ex-date and purpose.
    feed_actions: RwLock<HashMap<String, Vec<Action>>>,
}

/// Whether an exchange turns the server away now: it did, and has not answered since.
fn refusing(ok_at: i64, refused_at: i64) -> bool {
    refused_at > ok_at
}

/// Two filings that are one: the same exchange's and company's at the same time with the same
/// subject; or one read from screener.in that the exchange's own list has (by its file, else
/// its subject within a quarter hour).
pub fn dedup(list: Vec<Filing>) -> Vec<Filing> {
    dedup_with(list, |_, _| None)
}

/// `dedup`, a BSE filing's company known as NSE's by `nse_ticker` (scrip code, company):
/// then screener.in's item of it goes when either exchange's own list has it, and BSE's own
/// filing goes when NSE's own list has it (by file, else subject within a quarter hour).
pub fn dedup_with(mut list: Vec<Filing>, nse_ticker: impl Fn(&str, &str) -> Option<String>) -> Vec<Filing> {
    use crate::screener_news::file_of;
    list.sort_by(|a, b| b.at.cmp(&a.at).then(a.source.is_some().cmp(&b.source.is_some())));
    list.dedup_by(|a, b| a.exchange == b.exchange && a.symbol == b.symbol && a.at == b.at && a.subject == b.subject);
    // The company each filing is of: NSE's ticker where it has one.
    let company: Vec<(&'static str, String)> = list.iter().map(|f| if f.exchange == "BSE" { nse_ticker(&f.symbol, &f.company).map_or(("BSE", f.symbol.clone()), |t| ("NSE", t)) } else { (f.exchange, f.symbol.clone()) }).collect();
    // The exchanges' own filings by company: when, the subject in lower case, the file, whether NSE's.
    type Own = Vec<(i64, String, String, bool)>;
    let mut own: HashMap<(&'static str, String), Own> = HashMap::new();
    for (f, c) in list.iter().zip(&company).filter(|(f, _)| f.source.is_none()) {
        let file = f.link.as_deref().map(file_of).unwrap_or_default();
        own.entry(c.clone()).or_default().push((f.at, f.subject.to_ascii_lowercase(), file, f.exchange == "NSE"));
    }
    let mut keep = company.iter().zip(&list).map(|(c, f)| {
        let bse_own = f.source.is_none() && f.exchange == "BSE";
        if f.source.is_none() && !bse_own {
            return true;
        }
        let file = f.link.as_deref().map(file_of).unwrap_or_default();
        let subject = f.subject.to_ascii_lowercase();
        !own.get(c).is_some_and(|l| l.iter().filter(|o| !bse_own || o.3).any(|(at, s, fl, _)| (!file.is_empty() && *fl == file) || (*s == subject && (at - f.at).abs() <= 15 * MINUTE)))
    }).collect::<Vec<bool>>().into_iter();
    list.retain(|_| keep.next().unwrap_or(true));
    list
}

/// A feed that turned the server away (403, 401, 429): left alone a while.
#[derive(Debug)]
struct Refused(reqwest::StatusCode);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for Refused {}

/// An item of BSE's feed kept as BSE's own answers' rows are (`parse_bse`).
fn bse_row(i: &crate::filing_feeds::BseItem) -> Value {
    let headline = if i.text == i.subject { String::new() } else { i.text.clone() };
    serde_json::json!({ "SCRIP_CD": i.code, "SLONGNAME": i.company, "NEWSSUB": i.subject, "HEADLINE": headline, "DT_TM": crate::filing_feeds::bse_time(i.at), "ATTACHMENTNAME": i.link })
}

/// One filing in a BSE day file: its scrip and file, else its subject and time.
fn bse_key(r: &Value) -> String {
    let s = |k: &str| r[k].as_str().map(str::to_string).or_else(|| r[k].as_i64().map(|n| n.to_string())).unwrap_or_default();
    let file = crate::screener_news::file_of(&s("ATTACHMENTNAME"));
    if file.is_empty() { format!("{}|{}|{}", s("SCRIP_CD"), s("NEWSSUB"), s("DT_TM")) } else { format!("{}|{file}", s("SCRIP_CD")) }
}

/// One filing in an NSE day file: its ticker, subject and file.
fn nse_key(r: &Value) -> String {
    let s = |k: &str| r[k].as_str().unwrap_or("").to_string();
    format!("{}|{}|{}", s("symbol"), s("desc"), crate::screener_news::file_of(&s("attchmntFile")))
}

/// A corporate action a feed's row carries (`ex_dt`, `purpose`), with its ticker.
fn feed_action(r: &Value) -> Option<(String, Action)> {
    let purpose = r["purpose"].as_str()?.to_string();
    Some((r["symbol"].as_str()?.to_string(), Action { day: r["ex_dt"].as_i64()?, kind: action_kind(&purpose), purpose }))
}

/// Which IST day a feed's item filed at `at` is kept in, at `now`: one of the last
/// `RECHECK_DAYS` (read again from the exchange, should it answer, until settled), or
/// an older day whose file is there already; none for older days (a file made for one
/// would stand in for the exchange's whole day) nor for a time ahead.
fn feed_day(at: i64, now: i64, has_file: impl Fn(i64) -> bool) -> Option<i64> {
    let (day, today) = ((at + IST).div_euclid(DAY), (now + IST).div_euclid(DAY));
    if at > now + HOUR || day < today - RECENT_DAYS {
        return None;
    }
    (day >= today - RECHECK_DAYS || has_file(day)).then_some(day)
}

/// A feed's rows (each with when it was filed) added to the day files under `dir`, each
/// once by `key`: the rows that were new.
fn keep_rows(dir: &std::path::Path, rows: Vec<(i64, Value)>, key: fn(&Value) -> String) -> anyhow::Result<Vec<Value>> {
    let now = now_ms();
    let path_of = |day: i64| dir.join(format!("{}.json", compact(day)));
    let mut days: HashMap<i64, Vec<Value>> = HashMap::new();
    for (at, row) in rows {
        if let Some(day) = feed_day(at, now, |d| path_of(d).is_file()) {
            days.entry(day).or_default().push(row);
        }
    }
    let mut new = Vec::new();
    for (day, rows) in days {
        let path = path_of(day);
        let mut kept: Vec<Value> = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut seen: std::collections::HashSet<String> = kept.iter().map(key).collect();
        let before = kept.len();
        for r in rows {
            if seen.insert(key(&r)) {
                new.push(r.clone());
                kept.push(r);
            }
        }
        if kept.len() > before {
            let tmp = path.with_extension("tmp");
            std::fs::write(&tmp, serde_json::to_vec(&kept)?)?;
            std::fs::rename(&tmp, &path)?;
        }
    }
    Ok(new)
}

/// Questions for a page's company asked of the exchanges at once, at most.
const ON_DEMAND_AT_ONCE: usize = 2;

/// One of BSE's listed equities, from its list of securities.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Scrip {
    pub code: String,
    pub id: String,
    pub isin: String,
    pub industry: String,
}

const BSE_SCRIPS: &str = "https://api.bseindia.com/BseIndiaAPI/api/ListofScripData/w";
/// BSE's equity groups, each asked for in turn: its list is given a group at a time.
const BSE_GROUPS: [&str; 16] = ["A", "B", "T", "X", "XT", "Z", "ZP", "M", "MT", "MS", "P", "R", "W", "XD", "F", "IF"];
/// After NSE turns the server away, it is asked again this much later.
const NSE_BACK_OFF: i64 = 6 * HOUR;
/// BSE's list of securities is read again this often.
const SCRIPS_EVERY: i64 = 7 * DAY;

impl Filings {
    pub fn start(data_dir: &std::path::Path, doh: &Arc<Doh>, nse: Option<Arc<crate::bhavcopy::Bhavcopy>>, bse: Option<Arc<crate::bhavcopy::Bhavcopy>>) -> anyhow::Result<Arc<Self>> {
        let dir = data_dir.join("filings").join("nse");
        std::fs::create_dir_all(&dir)?;
        let bse_dir = data_dir.join("filings").join("bse");
        std::fs::create_dir_all(&bse_dir)?;
        let http = reqwest::Client::builder()
            .dns_resolver(doh.resolver())
            .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36")
            .timeout(Duration::from_secs(30))
            .build()?;
        let me = Arc::new(Self {
            dir,
            bse_dir,
            http, cookies: Mutex::new(None), recent: RwLock::new(Vec::new()), companies: Mutex::new(HashMap::new()), actions: Mutex::new(HashMap::new()), nse_blocked_until: AtomicI64::new(0), bse_scrips: RwLock::new(Vec::new()), bse_blocked_until: AtomicI64::new(0), rss_at: AtomicI64::new(0),
            nse,
            on_demand: tokio::sync::Semaphore::new(ON_DEMAND_AT_ONCE),
            screener: crate::screener_news::Store::open(&data_dir.join("filings")),
            screener_queue: std::sync::OnceLock::new(),
            screener_demand: Arc::new(tokio::sync::Semaphore::new(ON_DEMAND_AT_ONCE)),
            screener_reading: Mutex::new(std::collections::HashSet::new()),
            nse_ok_at: AtomicI64::new(0),
            nse_refused_at: AtomicI64::new(0),
            bse_ok_at: AtomicI64::new(0),
            bse_refused_at: AtomicI64::new(0),
            bse,
            clock: tradoor_brokers::NseClock::load(data_dir).unwrap_or_default(),
            feeds: Mutex::new(HashMap::new()),
            scrip_map: Mutex::new((0, Arc::new(ScripMap::default()))),
            feed_actions: RwLock::new(HashMap::new()),
        });
        if let Ok(bytes) = std::fs::read(me.scrips_path()) {
            if let Ok(list) = serde_json::from_slice::<Vec<Scrip>>(&bytes) {
                *me.bse_scrips.write().unwrap_or_else(|e| e.into_inner()) = list;
            }
        }
        me.load();
        tokio::spawn(me.clone().run());
        Ok(me)
    }

    /// The kept days, read back at start.
    fn load(&self) {
        let today = (now_ms() + IST).div_euclid(DAY);
        let mut all = Vec::new();
        let mut actions: HashMap<String, Vec<Action>> = HashMap::new();
        for day in today - RECENT_DAYS..=today {
            if let Ok(bytes) = std::fs::read(self.dir.join(format!("{}.json", compact(day))))
                && let Ok(list) = serde_json::from_slice::<Vec<Value>>(&bytes)
            {
                for (ticker, a) in list.iter().filter_map(feed_action) {
                    actions.entry(ticker).or_default().push(a);
                }
                all.extend(parse(&Value::Array(list)));
            }
            if let Ok(bytes) = std::fs::read(self.bse_dir.join(format!("{}.json", compact(day)))) {
                if let Ok(list) = serde_json::from_slice::<Vec<Value>>(&bytes) {
                    all.extend(parse_bse(&serde_json::json!({ "Table": list })));
                }
            }
        }
        self.set_recent(all);
        for list in actions.values_mut() {
            list.sort_by_key(|a| a.day);
            list.dedup();
        }
        *self.feed_actions.write().unwrap_or_else(|e| e.into_inner()) = actions;
    }

    /// Filings read from a feed just now, joined to the recent ones without reading the days again.
    fn add_recent(&self, new: Vec<Filing>) {
        if new.is_empty() {
            return;
        }
        let mut all = self.recent.read().unwrap_or_else(|e| e.into_inner()).clone();
        all.extend(new);
        self.set_recent(all);
    }

    fn set_recent(&self, mut all: Vec<Filing>) {
        all.sort_by(|a, b| b.at.cmp(&a.at));
        all.dedup_by(|a, b| a.exchange == b.exchange && a.symbol == b.symbol && a.at == b.at && a.subject == b.subject);
        *self.recent.write().unwrap_or_else(|e| e.into_inner()) = all;
    }

    /// Every minute: each RSS feed when it is due (filing_feeds.rs), and every quarter
    /// hour the exchanges' own lists, tried while they answer the server.
    async fn run(self: Arc<Self>) {
        let mut backfilled = false;
        let mut last_pass = 0;
        loop {
            let mut changed = false;
            if now_ms() - last_pass >= POLL.as_millis() as i64 - 30_000 {
                last_pass = now_ms();
                changed |= self.pass(&mut backfilled).await;
            }
            for feed in Feed::ALL {
                let due = self.feeds.lock().unwrap_or_else(|e| e.into_inner()).entry(feed).or_default().due(feed, now_ms());
                if due {
                    self.poll_feed(feed).await;
                }
            }
            if changed {
                self.load();
            }
            self.screener.save_if_due(now_ms());
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    }

    /// The exchanges' own lists: the days missing, those read before they ended, and today's.
    async fn pass(&self, backfilled: &mut bool) -> bool {
        {
            let stale = std::fs::metadata(self.scrips_path()).and_then(|m| m.modified()).map_or(true, |t| t.elapsed().map_or(true, |e| e.as_millis() as i64 > SCRIPS_EVERY));
            if stale || self.bse_scrips.read().unwrap_or_else(|e| e.into_inner()).is_empty() {
                if let Err(e) = self.fetch_scrips().await {
                    tracing::warn!(error = format!("{e:#}"), "reading BSE's list of securities");
                }
            }
            let now = now_ms() + IST;
            let today = now.div_euclid(DAY);
            let awake = now.rem_euclid(DAY) >= 8 * HOUR;
            let mut changed = false;
            if !*backfilled {
                for day in (today - RECENT_DAYS..today).take_while(|_| self.nse_open()) {
                    if self.dir.join(format!("{}.json", compact(day))).is_file() {
                        continue;
                    }
                    match self.fetch_day(day).await {
                        Ok(()) => changed = true,
                        Err(e) => {
                            tracing::warn!(error = format!("{e:#}"), day = compact(day), "reading NSE's announcements");
                            break;
                        }
                    }
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
                // BSE's days are many pages each: the last few only.
                for day in (today - BSE_BACK..today).take_while(|_| self.bse_ready().is_ok()) {
                    if self.bse_dir.join(format!("{}.json", compact(day))).is_file() {
                        continue;
                    }
                    match self.fetch_bse_day(day).await {
                        Ok(()) => changed = true,
                        Err(e) => {
                            tracing::warn!(error = format!("{e:#}"), day = compact(day), "reading BSE's announcements");
                            break;
                        }
                    }
                }
                // Done only once every day is on disk: a backfill an exchange cut short (it refused
                // the server) is taken up again on a later pass, once its back-off has run out.
                *backfilled = (today - RECENT_DAYS..today).all(|d| self.dir.join(format!("{}.json", compact(d))).is_file())
                    && (today - BSE_BACK..today).all(|d| self.bse_dir.join(format!("{}.json", compact(d))).is_file());
            }
            // The last few days whose files were written before the day was over (the machine
            // asleep or off through the evening, NSE or BSE refusing for a while): read again,
            // so a filing made late in a day is not lost for good.
            // Not while an exchange is left alone after turning the server away: its back-off stands.
            for day in today - RECHECK_DAYS..today {
                if self.nse_open() && !settled(&self.dir.join(format!("{}.json", compact(day))), day) {
                    match self.fetch_day(day).await {
                        Ok(()) => changed = true,
                        Err(e) => tracing::warn!(error = format!("{e:#}"), day = compact(day), "reading NSE's announcements again"),
                    }
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
                if day >= today - BSE_BACK && self.bse_ready().is_ok() && !settled(&self.bse_dir.join(format!("{}.json", compact(day))), day) {
                    match self.fetch_bse_day(day).await {
                        Ok(()) => changed = true,
                        Err(e) => tracing::warn!(error = format!("{e:#}"), day = compact(day), "reading BSE's announcements again"),
                    }
                }
            }
            if awake && self.nse_open() {
                match self.fetch_day(today).await {
                    Ok(()) => changed = true,
                    Err(e) => tracing::warn!(error = format!("{e:#}"), "reading NSE's announcements"),
                }
            }
            if awake && self.bse_ready().is_ok() {
                match self.fetch_bse_day(today).await {
                    Ok(()) => changed = true,
                    Err(e) => tracing::warn!(error = format!("{e:#}"), "reading BSE's announcements"),
                }
            }
            changed
        }
    }

    /// The cookies NSE's home page sets, kept for half an hour.
    async fn cookies(&self) -> anyhow::Result<String> {
        if let Some((at, c)) = self.cookies.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            if now_ms() - at < 30 * MINUTE {
                return Ok(c);
            }
        }
        let resp = self.http.get(HOME).header(reqwest::header::ACCEPT, "text/html").send().await.context("visiting nseindia.com")?;
        let jar: Vec<String> = resp.headers().get_all(reqwest::header::SET_COOKIE).iter().filter_map(|v| v.to_str().ok()).filter_map(|v| v.split(';').next()).map(str::to_string).collect();
        if jar.is_empty() {
            bail!("nseindia.com set no cookies ({})", resp.status());
        }
        let mut c = jar.join("; ");
        // A second page, as a browser goes on to one, sets the rest of what the API looks for.
        tokio::time::sleep(Duration::from_millis(300)).await;
        if let Ok(more) = self.http.get(REFERER).header(reqwest::header::ACCEPT, "text/html").header(reqwest::header::REFERER, HOME).header(reqwest::header::COOKIE, &c).send().await {
            let extra: Vec<String> = more.headers().get_all(reqwest::header::SET_COOKIE).iter().filter_map(|v| v.to_str().ok()).filter_map(|v| v.split(';').next()).map(str::to_string).collect();
            if !extra.is_empty() {
                c = format!("{c}; {}", extra.join("; "));
            }
        }
        *self.cookies.lock().unwrap_or_else(|e| e.into_inner()) = Some((now_ms(), c.clone()));
        Ok(c)
    }

    /// Whether NSE may be asked now: not within `NSE_BACK_OFF` of turning the server away.
    pub fn nse_open(&self) -> bool {
        now_ms() >= self.nse_blocked_until.load(Ordering::Relaxed)
    }

    async fn ask(&self, query: &str) -> anyhow::Result<Value> {
        if !self.nse_open() {
            bail!("NSE turned the server away earlier; it is asked again a few hours on");
        }
        let got = self.ask_nse(query).await;
        if got.is_err() {
            self.nse_blocked_until.store(now_ms() + NSE_BACK_OFF, Ordering::Relaxed);
            self.nse_refused_at.store(now_ms(), Ordering::Relaxed);
        } else {
            self.nse_ok_at.store(now_ms(), Ordering::Relaxed);
        }
        got
    }

    async fn ask_nse(&self, query: &str) -> anyhow::Result<Value> {
        for attempt in 0..2 {
            let cookies = self.cookies().await?;
            let url = format!("{API}{query}");
            let resp = self
                .http
                .get(&url)
                .header(reqwest::header::ACCEPT, "application/json")
                .header(reqwest::header::REFERER, REFERER)
                .header(reqwest::header::COOKIE, cookies)
                .send()
                .await
                .with_context(|| format!("asking {url}"))?;
            let status = resp.status();
            if (status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN) && attempt == 0 {
                // The cookies went stale: new ones, once.
                *self.cookies.lock().unwrap_or_else(|e| e.into_inner()) = None;
                continue;
            }
            if !status.is_success() {
                bail!("{status} from {url}");
            }
            let body = resp.text().await.with_context(|| format!("reading {url}"))?;
            return serde_json::from_str(&body).with_context(|| format!("NSE's answer is no JSON: {}", body.chars().take(80).collect::<String>()));
        }
        bail!("NSE turned the announcements away twice")
    }

    /// One day's filings of every company, kept as NSE gave them.
    async fn fetch_day(&self, day: i64) -> anyhow::Result<()> {
        let d = ddmmyyyy(day);
        let answer = self.ask(&format!("&from_date={d}&to_date={d}")).await?;
        let rows = answer.as_array().cloned().or_else(|| answer["data"].as_array().cloned()).ok_or_else(|| anyhow::anyhow!("no list in NSE's answer"))?;
        let path = self.dir.join(format!("{}.json", compact(day)));
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(&rows)?)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    /// One question of BSE's: no cookies, its own site as Origin and Referer.
    async fn ask_bse(&self, query: &[(&str, String)]) -> anyhow::Result<Value> {
        self.bse_ready()?;
        // Digits, letters and the minus of `-1` only, as every value here is: no escaping wanted.
        let q: Vec<String> = query.iter().map(|(k, v)| format!("{k}={}", v.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect::<String>())).collect();
        let url = format!("{BSE_API}?{}", q.join("&"));
        let resp = self
            .http
            .get(&url)
            .header(reqwest::header::ACCEPT, "application/json, text/plain, */*")
            .header(reqwest::header::ORIGIN, "https://www.bseindia.com")
            .header(reqwest::header::REFERER, "https://www.bseindia.com/")
            .send()
            .await
            .context("asking BSE's announcements")?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            self.bse_refused(status);
            bail!("{status} from BSE's announcements");
        }
        self.bse_ok_at.store(now_ms(), Ordering::Relaxed);
        serde_json::from_str(&body).with_context(|| format!("BSE's answer is no JSON: {}", body.chars().take(80).collect::<String>()))
    }

    /// Every page of BSE's filings of a range, of one scrip or all: the rows as BSE gave them.
    async fn bse_rows(&self, from: i64, to: i64, scrip: Option<&str>) -> anyhow::Result<Vec<Value>> {
        let mut rows = Vec::new();
        for page in 1..=BSE_PAGES {
            let answer = self
                .ask_bse(&[
                    ("pageno", page.to_string()),
                    ("strCat", "-1".to_string()),
                    ("strPrevDate", compact(from)),
                    ("strScrip", scrip.unwrap_or("").into()),
                    ("strSearch", "P".into()),
                    ("strToDate", compact(to)),
                    ("strType", "C".into()),
                    ("subcategory", "-1".into()),
                ])
                .await?;
            let got = answer["Table"].as_array().cloned().unwrap_or_default();
            let total = answer["Table1"][0]["ROWCNT"].as_u64().unwrap_or(0) as usize;
            let empty = got.is_empty();
            rows.extend(got);
            if empty || rows.len() >= total {
                break;
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
        Ok(rows)
    }

    async fn fetch_bse_day(&self, day: i64) -> anyhow::Result<()> {
        let rows = self.bse_rows(day, day, None).await?;
        let path = self.bse_dir.join(format!("{}.json", compact(day)));
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(&rows)?)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    /// One BSE scrip's filings of the last two years, newest first, kept a few hours.
    pub async fn company_bse(&self, code: &str) -> anyhow::Result<Vec<Filing>> {
        let key = format!("bse:{code}");
        if let Some((at, l)) = self.companies.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            if now_ms() - at < COMPANY_FOR {
                return Ok((**l).clone());
            }
        }
        let _turn = self.on_demand.acquire().await?;
        // Read meanwhile by the ask ahead of this one.
        if let Some((at, l)) = self.companies.lock().unwrap_or_else(|e| e.into_inner()).get(&key)
            && now_ms() - at < COMPANY_FOR
        {
            return Ok((**l).clone());
        }
        let today = (now_ms() + IST).div_euclid(DAY);
        let mut got = parse_bse(&serde_json::json!({ "Table": self.bse_rows(today - 730, today, Some(code)).await? }));
        got.sort_by(|a, b| b.at.cmp(&a.at));
        let mut companies = self.companies.lock().unwrap_or_else(|e| e.into_inner());
        if companies.len() > 200 {
            companies.clear();
        }
        companies.insert(key, (now_ms(), Arc::new(got.clone())));
        Ok(got)
    }

    fn scrips_path(&self) -> PathBuf {
        self.bse_dir.with_file_name("bse-scrips.json")
    }

    /// BSE's list of active equities, a group at a time, kept as a file.
    async fn fetch_scrips(&self) -> anyhow::Result<()> {
        self.bse_ready()?;
        let mut all: Vec<Scrip> = Vec::new();
        for group in BSE_GROUPS {
            let url = format!("{BSE_SCRIPS}?Group={group}&Scripcode=&industry=&segment=Equity&status=Active");
            let resp = self
                .http
                .get(&url)
                .header(reqwest::header::ACCEPT, "application/json, text/plain, */*")
                .header(reqwest::header::ORIGIN, "https://www.bseindia.com")
                .header(reqwest::header::REFERER, "https://www.bseindia.com/")
                .send()
                .await
                .context("asking BSE's list of securities")?;
            if !resp.status().is_success() {
                self.bse_refused(resp.status());
                bail!("{} from BSE's list of securities", resp.status());
            }
            let body: Value = serde_json::from_str(&resp.text().await?).unwrap_or(Value::Null);
            all.extend(parse_scrips(&body));
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
        if all.is_empty() {
            bail!("BSE's list of securities came back empty");
        }
        all.sort_by(|a, b| a.code.cmp(&b.code));
        all.dedup_by(|a, b| a.code == b.code);
        let path = self.scrips_path();
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(&all)?)?;
        std::fs::rename(&tmp, &path)?;
        tracing::info!(scrips = all.len(), "BSE's list of securities read");
        *self.bse_scrips.write().unwrap_or_else(|e| e.into_inner()) = all;
        Ok(())
    }

    /// A company's BSE scrip code, by its ISIN, else its ticker.
    pub fn bse_code(&self, isin: &str, ticker: &str) -> Option<String> {
        let list = self.bse_scrips.read().unwrap_or_else(|e| e.into_inner());
        list.iter().find(|s| !isin.is_empty() && s.isin == isin).or_else(|| list.iter().find(|s| s.id.eq_ignore_ascii_case(ticker))).map(|s| s.code.clone())
    }

    /// One BSE scrip's corporate actions by ex-date, from 2018 to a year ahead:
    /// kept as a file and read again a week on; the kept ones when BSE refuses.
    pub async fn actions_bse(&self, code: &str) -> anyhow::Result<Vec<Action>> {
        let code: String = code.chars().filter(char::is_ascii_digit).collect();
        let key = format!("actions:{code}");
        if let Some((at, l)) = self.actions.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            if now_ms() - at < DAY {
                return Ok((**l).clone());
            }
        }
        let path = self.bse_dir.with_file_name("bse-actions").join(format!("{code}.json"));
        let kept: Option<Vec<Action>> = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Vec<Action>>(&b).ok()).map(|l| l.into_iter().map(|a| Action { kind: action_kind(&a.purpose), ..a }).collect());
        let fresh = std::fs::metadata(&path).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| (e.as_millis() as i64) < ACTIONS_EVERY));
        if let Some(l) = kept.as_ref().filter(|_| fresh || self.bse_ready().is_err()) {
            return Ok(l.clone());
        }
        let got = {
            let _turn = self.on_demand.acquire().await?;
            self.ask_actions_bse(&code).await
        };
        match got {
            Ok(got) => {
                std::fs::create_dir_all(path.parent().expect("a folder"))?;
                std::fs::write(&path, serde_json::to_vec(&got)?)?;
                let mut held = self.actions.lock().unwrap_or_else(|e| e.into_inner());
                if held.len() > 500 {
                    held.clear();
                }
                held.insert(key, (now_ms(), Arc::new(got.clone())));
                Ok(got)
            }
            Err(e) => kept.ok_or(e),
        }
    }

    async fn ask_actions_bse(&self, code: &str) -> anyhow::Result<Vec<Action>> {
        self.bse_ready()?;
        let today = (now_ms() + IST).div_euclid(DAY);
        let url = format!("{BSE_ACTIONS}?ddlcategorys=E&ddlindustrys=&segment=0&strSearch=D&Fdate=20180101&TDate={}&Purposecode=&scripcode={code}", compact(today + 365));
        let resp = self
            .http
            .get(&url)
            .header(reqwest::header::ACCEPT, "application/json, text/plain, */*")
            .header(reqwest::header::ORIGIN, "https://www.bseindia.com")
            .header(reqwest::header::REFERER, "https://www.bseindia.com/")
            .send()
            .await
            .context("asking BSE's corporate actions")?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            self.bse_refused(status);
            bail!("{status} from BSE's corporate actions");
        }
        Ok(parse_actions(&serde_json::from_str(&body).with_context(|| format!("BSE's answer is no JSON: {}", body.chars().take(80).collect::<String>()))?))
    }

    /// Whether BSE may be asked: not within an hour of turning the server away.
    fn bse_ready(&self) -> anyhow::Result<()> {
        if now_ms() < self.bse_blocked_until.load(Ordering::Relaxed) {
            bail!("BSE turned the server away lately; it is asked again within the hour");
        }
        Ok(())
    }

    fn bse_refused(&self, status: reqwest::StatusCode) {
        if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            self.bse_blocked_until.store(now_ms() + BSE_BACK_OFF, Ordering::Relaxed);
            self.bse_refused_at.store(now_ms(), Ordering::Relaxed);
        }
    }

    /// Whether NSE's RSS feed was read within the last hour: the saved filings stand for a company then.
    pub fn feed_live(&self) -> bool {
        now_ms() - self.rss_at.load(Ordering::Relaxed) < HOUR
    }

    /// One RSS feed read: its items kept in the day files they fall in, the new ones joined to
    /// the recent filings; each read's count logged, and each day's once it is over.
    async fn poll_feed(&self, feed: Feed) {
        let got = self.read_feed(feed).await;
        let now = now_ms();
        let mut feeds = self.feeds.lock().unwrap_or_else(|e| e.into_inner());
        let state = feeds.entry(feed).or_default();
        let day_done = match &got {
            Ok((items, new)) => {
                tracing::info!(feed = feed.name(), items, new, "filings feed read");
                state.answered(now, *items, *new)
            }
            Err(e) => {
                let refused = e.downcast_ref::<Refused>().is_some();
                tracing::warn!(feed = feed.name(), error = format!("{e:#}"), "reading a filings feed");
                state.failed(now, refused)
            }
        };
        if let Some(d) = day_done {
            let (y, m, dd) = civil_from_days(d.day);
            tracing::info!(feed = feed.name(), day = format!("{y:04}-{m:02}-{dd:02}"), new = d.new, most_in_one_read = d.most, "filings feed: the day's total");
        }
    }

    /// The feed's items in it now and how many were new.
    async fn read_feed(&self, feed: Feed) -> anyhow::Result<(usize, usize)> {
        let resp = self
            .http
            .get(feed.url())
            .header(reqwest::header::ACCEPT, "application/rss+xml, application/xml, text/xml;q=0.9, */*;q=0.8")
            .header(reqwest::header::REFERER, feed.referer())
            .send()
            .await
            .with_context(|| format!("asking {}", feed.url()))?;
        let status = resp.status();
        if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(anyhow::Error::new(Refused(status)).context(format!("{} turned the server away", feed.url())));
        }
        if !status.is_success() {
            bail!("{status} from {}", feed.url());
        }
        let xml = resp.text().await?;
        if !xml.contains("<rss") {
            bail!("{} is no RSS: {}", feed.url(), xml.chars().take(80).collect::<String>());
        }
        if feed == Feed::NseAnnouncements {
            self.rss_at.store(now_ms(), Ordering::Relaxed);
        }
        let (items, new) = match feed {
            Feed::BseAnnouncements => {
                let items = crate::filing_feeds::parse_bse_rss(&xml);
                let map = self.scrip_map();
                let mapped = items.iter().filter(|i| map.nse_ticker(&i.code, &i.company).is_some()).count();
                tracing::debug!(items = items.len(), mapped, "BSE's feed: scrip codes with an NSE ticker");
                let rows = items.iter().map(|i| (i.at, bse_row(i))).collect();
                let new = keep_rows(&self.bse_dir, rows, bse_key)?;
                self.add_recent(parse_bse(&serde_json::json!({ "Table": new })));
                (items.len(), new.len())
            }
            _ => {
                let Some(nse) = &self.nse else { return Ok((0, 0)) };
                let (by_ticker, by_name) = nse.ticker_names();
                let mut rows = Vec::new();
                let count;
                if feed == Feed::NseAnnouncements {
                    let items = parse_rss(&xml);
                    count = items.len();
                    for it in items {
                        let ticker = it.file_ticker.as_deref().filter(|t| by_ticker.contains(*t)).map(str::to_string).or_else(|| by_name.get(&name_key(&it.company)).cloned());
                        let (Some(ticker), Some(at)) = (ticker, parse_an_dt(&it.an_dt)) else { continue };
                        rows.push((at, serde_json::json!({ "symbol": ticker, "desc": it.subject, "attchmntText": it.text, "attchmntFile": it.link, "sm_name": it.company, "an_dt": it.an_dt })));
                    }
                } else {
                    let items = crate::filing_feeds::parse_nse_feed(feed, &xml);
                    count = items.len();
                    for it in items {
                        let Some(ticker) = by_name.get(&name_key(&it.company)).cloned() else { continue };
                        let mut row = serde_json::json!({ "symbol": ticker, "desc": it.subject, "attchmntText": it.text, "sm_name": it.company, "an_dt": crate::filing_feeds::nse_time(it.at) });
                        if let Some(l) = &it.link {
                            row["attchmntFile"] = Value::from(l.clone());
                        }
                        if let Some((day, purpose)) = &it.action {
                            row["ex_dt"] = Value::from(*day);
                            row["purpose"] = Value::from(purpose.clone());
                        }
                        rows.push((it.at, row));
                    }
                }
                let new = keep_rows(&self.dir, rows, nse_key)?;
                {
                    let mut held = self.feed_actions.write().unwrap_or_else(|e| e.into_inner());
                    for (ticker, a) in new.iter().filter_map(feed_action) {
                        let list = held.entry(ticker).or_default();
                        if !list.contains(&a) {
                            list.push(a);
                            list.sort_by_key(|a| a.day);
                        }
                    }
                }
                self.add_recent(parse(&Value::Array(new.clone())));
                (count, new.len())
            }
        };
        Ok((items, new))
    }

    /// BSE scrip codes to NSE tickers, built again hourly from the stocks kept here.
    fn scrip_map(&self) -> Arc<ScripMap> {
        let mut held = self.scrip_map.lock().unwrap_or_else(|e| e.into_inner());
        if now_ms() - held.0 < HOUR && held.1.len() > 0 {
            return held.1.clone();
        }
        let bse: Vec<(String, String)> = self.bse.as_ref().map(|b| b.identities().into_iter().filter_map(|(isin, code, ..)| Some((code?, isin))).collect()).unwrap_or_default();
        let saved: Vec<(String, String, String)> = self.bse_scrips.read().unwrap_or_else(|e| e.into_inner()).iter().map(|s| (s.code.clone(), s.isin.clone(), s.id.clone())).collect();
        let nse: Vec<(String, String, Option<String>)> = self.nse.as_ref().map(|b| b.identities().into_iter().map(|(isin, _, ticker, name)| (isin, ticker, name)).collect()).unwrap_or_default();
        let map = Arc::new(ScripMap::build(&bse, &saved, &nse));
        *held = (now_ms(), map.clone());
        map
    }

    /// Each feed's state, for `/api/filings`' `sources`: `bse_rss_ok`, `nse_rss_ok` and
    /// when each last answered (`*_at`, ms), and every feed's own under `feeds`.
    pub fn feed_sources(&self) -> serde_json::Map<String, Value> {
        let now = now_ms();
        let trading = self.clock.is_trading_day(tradoor_brokers::IstDate::of_ms(now));
        let feeds = self.feeds.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = serde_json::Map::new();
        let mut each = serde_json::Map::new();
        for feed in Feed::ALL {
            let st = feeds.get(&feed).cloned().unwrap_or_default();
            let ok = st.ok(feed, now, trading);
            let at = (st.last_ok > 0).then_some(st.last_ok);
            each.insert(feed.name().into(), serde_json::json!({ "ok": ok, "at": at, "items": st.last_items, "today": st.day_new }));
            if feed.announcements() {
                out.insert(format!("{}_ok", feed.name()), Value::from(ok));
                out.insert(format!("{}_at", feed.name()), serde_json::json!(at));
            }
        }
        out.insert("feeds".into(), Value::Object(each));
        out
    }

    /// The corporate actions NSE's feed of them gave for a ticker, by ex-date.
    pub fn feed_actions(&self, ticker: &str) -> Vec<Action> {
        self.feed_actions.read().unwrap_or_else(|e| e.into_inner()).get(ticker).cloned().unwrap_or_default()
    }

    /// The kept filings of one NSE ticker (NSE's own days and its RSS feed's), newest first.
    /// With screener.in's kept items of it, those the exchange's do not have.
    /// With BSE's own filings of the company (its feed's, kept), where its scrip code is known as this ticker.
    pub fn saved(&self, ticker: &str) -> Vec<Filing> {
        let map = self.scrip_map();
        let mut list: Vec<Filing> = self.recent.read().unwrap_or_else(|e| e.into_inner()).iter().filter(|f| f.symbol == ticker && f.exchange == "NSE" || f.exchange == "BSE" && map.nse_ticker(&f.symbol, &f.company) == Some(ticker)).cloned().collect();
        list.extend(self.screener.filings_of(ticker).into_iter().filter(|f| f.exchange == "NSE"));
        dedup_with(list, |c, n| map.nse_ticker(c, n).map(str::to_string))
    }

    /// The kept BSE filings of one scrip code (BSE's feed's, or its own days').
    pub fn saved_bse(&self, code: &str) -> Vec<Filing> {
        self.recent.read().unwrap_or_else(|e| e.into_inner()).iter().filter(|f| f.exchange == "BSE" && f.symbol == code).cloned().collect()
    }

    /// Whether BSE's feed answered within the last hour.
    pub fn bse_feed_live(&self) -> bool {
        self.feeds.lock().unwrap_or_else(|e| e.into_inner()).get(&Feed::BseAnnouncements).is_some_and(|s| now_ms() - s.last_ok < HOUR)
    }

    /// A BSE-only company's items read from screener.in, by its scrip code.
    pub fn screener_bse(&self, code: &str) -> Vec<Filing> {
        self.screener.filings_of(code).into_iter().filter(|f| f.exchange == "BSE").collect()
    }

    /// The recent days' filings, newest first: of one category, or all.
    pub fn recent(&self, category: Option<&str>, days: i64, most: usize) -> Vec<Filing> {
        let from = now_ms() - days.clamp(1, RECENT_DAYS) * DAY;
        let mut list: Vec<Filing> = self.recent.read().unwrap_or_else(|e| e.into_inner()).iter().filter(|f| f.at >= from && category.is_none_or(|c| f.category == c)).cloned().collect();
        // The followed companies' items from screener.in, those the exchanges' lists do not have.
        list.extend(self.screener.recent(from).into_iter().filter(|f| category.is_none_or(|c| f.category == c)));
        let map = self.scrip_map();
        let mut list = dedup_with(list, |c, n| map.nse_ticker(c, n).map(str::to_string));
        list.truncate(most);
        list
    }

    /// One company's filings, newest first: NSE asked for its whole list the
    /// first time, the recent days' joined to it.
    pub async fn company(&self, symbol: &str) -> anyhow::Result<Vec<Filing>> {
        let held = self.companies.lock().unwrap_or_else(|e| e.into_inner()).get(symbol).filter(|(at, _)| now_ms() - at < COMPANY_FOR).map(|(_, l)| l.clone());
        let mut list: Vec<Filing> = match held {
            Some(l) => (*l).clone(),
            None => {
                let _turn = self.on_demand.acquire().await?;
                let mut q = String::from("&symbol=");
                for b in symbol.bytes() {
                    if b.is_ascii_alphanumeric() || b == b'-' {
                        q.push(b as char);
                    } else {
                        q.push_str(&format!("%{b:02X}"));
                    }
                }
                let got = parse(&self.ask(&q).await?);
                let mut companies = self.companies.lock().unwrap_or_else(|e| e.into_inner());
                if companies.len() > 200 {
                    companies.clear();
                }
                companies.insert(symbol.to_string(), (now_ms(), Arc::new(got.clone())));
                got
            }
        };
        list.extend(self.recent.read().unwrap_or_else(|e| e.into_inner()).iter().filter(|f| f.exchange == "NSE" && f.symbol == symbol).cloned());
        list.sort_by(|a, b| b.at.cmp(&a.at));
        list.dedup_by(|a, b| a.at == b.at && a.subject == b.subject);
        Ok(list)
    }

    /// screener.in's kept announcements (screener_news.rs).
    pub fn screener(&self) -> Arc<crate::screener_news::Store> {
        self.screener.clone()
    }

    /// Every page to screener.in asked through financials.rs's queue, once it starts.
    pub fn attach_screener_queue(&self, queue: Arc<crate::financials::Financials>) {
        let _ = self.screener_queue.set(queue);
    }

    /// Whether screener.in may be asked now.
    pub fn screener_open(&self) -> bool {
        self.screener_queue.get().is_some_and(|q| q.open())
    }

    /// Whether NSE and BSE turn the server away now (each tried and refused, and not answered since).
    pub fn refusing(&self) -> (bool, bool) {
        let l = |a: &AtomicI64| a.load(Ordering::Relaxed);
        (refusing(l(&self.nse_ok_at), l(&self.nse_refused_at)), refusing(l(&self.bse_ok_at), l(&self.bse_refused_at)))
    }

    /// One company's announcements read from screener.in and kept: its small fragment
    /// where its id is known, else its page (which gives the id).
    pub async fn screener_fetch(&self, code: &str, exchange: &'static str, name: Option<&str>) -> anyhow::Result<usize> {
        let queue = self.screener_queue.get().ok_or_else(|| anyhow::anyhow!("screener.in is not read on this server"))?;
        let mut id = self.screener.id(code);
        for _ in 0..2 {
            let url = match id {
                Some(id) => crate::screener_news::recent_url(id),
                None => crate::screener_news::company_url(code).ok_or_else(|| anyhow::anyhow!("no code for screener.in"))?,
            };
            if !crate::screener_news::may_ask(&url) {
                bail!("{url} is not asked of screener.in");
            }
            let (status, html) = queue.page(&url).await?;
            if status == reqwest::StatusCode::NOT_FOUND {
                if id.is_some() {
                    // Its id moved: the page gives the new one.
                    self.screener.forget_id(code);
                    id = None;
                    continue;
                }
                self.screener.none_there(code, exchange, now_ms());
                return Ok(0);
            }
            if !status.is_success() {
                bail!("{status} from {url}");
            }
            return Ok(self.screener.absorb(code, exchange, name, &html, now_ms()));
        }
        bail!("screener.in has no page for {code}")
    }

    /// For a page about one company: its screener.in announcements read now where
    /// they are not fresh, waited for a while (a slow read goes on and is kept for
    /// the next ask); a couple of pages' reads at a time, one company's once.
    pub async fn screener_fresh(self: &Arc<Self>, market: &str, code: &str, exchange: &'static str, name: Option<String>) {
        self.screener.ask(market, now_ms());
        if crate::screener_news::fresh(self.screener.read_at(code), now_ms()) || !self.screener_open() {
            return;
        }
        let wait = Duration::from_secs(20);
        if !self.screener_reading.lock().unwrap_or_else(|e| e.into_inner()).insert(code.to_string()) {
            // Read already for another of the page's asks (its chart's marks, its Stock 360): waited for as well.
            let _ = tokio::time::timeout(wait, async {
                while self.screener_reading.lock().unwrap_or_else(|e| e.into_inner()).contains(code) {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
            })
            .await;
            return;
        }
        let Ok(turn) = self.screener_demand.clone().try_acquire_owned() else {
            self.screener_reading.lock().unwrap_or_else(|e| e.into_inner()).remove(code);
            return;
        };
        let (me, code) = (self.clone(), code.to_string());
        let task = tokio::spawn(async move {
            let _turn = turn;
            if let Err(e) = me.screener_fetch(&code, exchange, name.as_deref()).await {
                tracing::info!(error = format!("{e:#}"), code, "reading a company's announcements from screener.in for a page");
            }
            me.screener_reading.lock().unwrap_or_else(|e| e.into_inner()).remove(&code);
        });
        let _ = tokio::time::timeout(wait, task).await;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_day_read_before_it_ended_is_read_again() {
        use super::*;
        let day = 20_000; // an IST day number
        let end_utc = (day + 1) * DAY - IST; // midnight IST, in UTC ms
        assert!(!written_after_day(end_utc - HOUR, day), "read at 23:00 IST: not the whole day");
        assert!(!written_after_day(end_utc + HOUR, day), "read at 01:00 IST: within the margin");
        assert!(written_after_day(end_utc + 2 * HOUR, day), "read at 02:00 IST the next day: settled");
        assert!(!settled(std::path::Path::new("/no/such/file.json"), day), "no file: not settled");
    }

    use super::*;

    #[test]
    fn nse_s_answer_reads_and_is_sorted_into_kinds() {
        let answer = serde_json::json!([
            { "symbol": "RVNL", "desc": "Bagging/Receiving of orders/contracts", "attchmntText": "Rail Vikas Nigam Limited has informed the Exchange regarding receipt of Letter of Award from Central Railway", "attchmntFile": "https://nsearchives.nseindia.com/corporate/RVNL_13122026.pdf", "sm_name": "Rail Vikas Nigam Limited", "an_dt": "13-Dec-2026 18:30:15", "sort_date": "2026-12-13 18:30:15" },
            { "symbol": "M&M", "desc": "General Updates", "attchmntText": "The company has secured an order worth Rs 500 crore", "an_dt": "12-Dec-2026 10:00:00" },
            { "symbol": "TCS", "desc": "Outcome of Board Meeting", "attchmntText": "Financial results for the quarter", "sort_date": "2026-12-11 16:00:00" },
            { "desc": "no symbol" },
        ]);
        let got = parse(&answer);
        assert_eq!(got.len(), 3);
        assert_eq!((got[0].symbol.as_str(), got[0].category, got[0].company.as_str()), ("RVNL", "order", "Rail Vikas Nigam Limited"));
        assert_eq!(got[0].at, parse_sort_date("2026-12-13 18:30:15").unwrap());
        assert_eq!(got[0].at % DAY, 13 * HOUR + 15_000, "18:30:15 in Mumbai is 13:00:15 UTC");
        assert_eq!((got[1].category, got[1].link.as_ref()), ("order", None), "an order filed as a general update");
        assert_eq!(got[1].at, parse_an_dt("12-Dec-2026 10:00:00").unwrap());
        assert_eq!(got[2].category, "board");
        assert_eq!(category_of("Dividend", ""), "dividend");
        let scrips = parse_scrips(&serde_json::json!([{ "SCRIP_CD": "500002", "Scrip_Name": "ABB India", "ISIN_NUMBER": "INE117A01022", "INDUSTRY": "Heavy Electrical Equipment", "scrip_id": "ABB" }]));
        assert_eq!(scrips, [Scrip { code: "500002".into(), id: "ABB".into(), isin: "INE117A01022".into(), industry: "Heavy Electrical Equipment".into() }]);
        let acts = parse_actions(&serde_json::json!([
            { "scrip_code": 500209, "short_name": "INFY", "Ex_date": "25 Oct 2023", "Purpose": "Interim Dividend - Rs. - 18.0000", "exdate": "20231025" },
            { "scrip_code": 500209, "Purpose": "Bonus issue 1:1", "exdate": "20180905" },
            { "Purpose": "no date" },
        ]));
        assert_eq!(acts.iter().map(|a| a.kind).collect::<Vec<_>>(), ["bonus", "dividend"], "oldest first");
        assert_eq!(acts[1].day, tradoor_core::time::days_from_civil(2023, 10, 25));
        let bse = parse_bse(&serde_json::json!({ "Table": [
            { "NEWSID": "x", "SCRIP_CD": 543287, "SLONGNAME": "Veefin Solutions Ltd", "HEADLINE": "Veefin bags order worth Rs 12 crore", "NEWSSUB": "Announcement under Regulation 30 (LODR)-Bagging/Receiving of Orders/Contracts", "CATEGORYNAME": "Company Update", "SUBCATNAME": "Award of Order / Receipt of Order", "ATTACHMENTNAME": "abc.pdf", "DT_TM": "2026-12-13T11:02:46.533" }
        ], "Table1": [{ "ROWCNT": 1 }] }));
        assert_eq!(bse.len(), 1);
        assert_eq!((bse[0].symbol.as_str(), bse[0].exchange, bse[0].category), ("543287", "BSE", "order"));
        assert_eq!(bse[0].link.as_deref(), Some("https://www.bseindia.com/xml-data/corpfiling/AttachLive/abc.pdf"));
        assert_eq!(bse[0].at, parse_sort_date("2026-12-13 11:02:46").unwrap());
        assert_eq!(category_of("Shareholding", "nothing"), "other");
    }

    #[test]
    fn screener_s_items_stand_only_where_the_exchange_s_do_not() {
        let f = |at: i64, subject: &str, link: Option<&str>, source: Option<&'static str>| Filing { symbol: "MARINE".into(), exchange: "NSE", market: None, company: "Marine".into(), at, subject: subject.into(), text: String::new(), link: link.map(str::to_string), category: "other", source };
        let t = parse_sort_date("2026-12-17 11:45:00").unwrap();
        let list = vec![
            // NSE's RSS item, and Screener's of the same filing (its link on `.in`, seven seconds on).
            f(t, "General Updates", Some("https://nsearchives.nseindia.com/corporate/MARINE_17122026114359_x.pdf"), None),
            f(t + 7_000, "General Updates", Some("https://nsearchives.nseindia.in/corporate/MARINE_17122026114359_x.pdf"), Some("screener")),
            // A BSE PDF for the filing NSE lists with no link: matched by subject and time.
            f(t - 10 * MINUTE, "Bagging/Receiving of orders/contracts", None, None),
            f(t - 5 * MINUTE, "Bagging/Receiving of Orders/Contracts", Some("https://www.bseindia.com/a.pdf"), Some("screener")),
            // Screener's alone: kept.
            f(t - DAY, "Investor Presentation", Some("https://nsearchives.nseindia.in/corporate/MARINE_p.pdf"), Some("screener")),
            // The exchange's twice (its company list and its day file): once.
            f(t - 2 * DAY, "Outcome of Board Meeting", None, None),
            f(t - 2 * DAY, "Outcome of Board Meeting", None, None),
        ];
        let got = dedup(list);
        let shown: Vec<(&str, Option<&str>)> = got.iter().map(|f| (f.subject.as_str(), f.source)).collect();
        assert_eq!(shown, [("General Updates", None), ("Bagging/Receiving of orders/contracts", None), ("Investor Presentation", Some("screener")), ("Outcome of Board Meeting", None)]);
        assert!(!refusing(0, 0), "never asked: not refusing");
        assert!(refusing(10, 20) && !refusing(30, 20), "refused, then answered");
    }

    #[test]
    fn nse_s_short_purposes_are_known() {
        for (purpose, kind) in [
            ("INTDIV - RS 3 PER SH", "dividend"),
            ("INT DIV - RE 0.50 PER SH", "dividend"),
            ("DIV - RE 0.75 PER SH", "dividend"),
            ("Interim Dividend - Rs. - 18.0000", "dividend"),
            ("FVSPLT FRM RS 10 TO RS 2", "split"),
            ("FV SPLT FRM RS 5 TO RE 1", "split"),
            ("CNSLDATNRE1 TO RS10", "split"),
            ("BONUS 5:1", "bonus"),
            ("RIGHTS97:1000@PRMRS140/-", "rights"),
            ("BUY BACK", "buyback"),
            ("MERGER/DEMERGER", "other"),
        ] {
            assert_eq!(action_kind(purpose), kind, "{purpose}");
        }
    }

    #[test]
    fn nse_s_feed_reads() {
        let xml = r#"<rss><channel><title>NSE</title><item><title>Rail Vikas Nigam Limited</title><link>https://nsearchives.nseindia.com/corporate/RVNL_08112026145306_LOA.pdf</link><description>Rail Vikas Nigam Limited has informed the Exchange regarding Letter of Award &amp; contract |SUBJECT: Bagging/Receiving of orders/contracts</description><pubDate>08-NOV-2026 14:53</pubDate></item><item><title>Varanasi Nagar Nigam</title><link>https://nsearchives.nseindia.com/corporate/VNN1234_x.pdf</link><description>Interest |SUBJECT: Payment</description><pubDate>08-NOV-2026 14:50</pubDate></item></channel></rss>"#;
        let items = parse_rss(xml);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].subject, "Bagging/Receiving of orders/contracts");
        assert_eq!(items[0].text, "Rail Vikas Nigam Limited has informed the Exchange regarding Letter of Award & contract");
        assert_eq!(items[0].file_ticker.as_deref(), Some("RVNL"));
        assert_eq!(parse_an_dt(&items[0].an_dt), parse_sort_date("2026-11-08 14:53:00"));
        assert_eq!(name_key("Rail Vikas Nigam Limited"), name_key("RAIL VIKAS NIGAM LTD"));
    }

    fn filing(exchange: &'static str, symbol: &str, at: i64, subject: &str, link: Option<&str>, source: Option<&'static str>) -> Filing {
        Filing { symbol: symbol.into(), exchange, market: None, company: "Co Ltd".into(), at, subject: subject.into(), text: String::new(), link: link.map(str::to_string), category: category_of(subject, ""), source }
    }

    #[test]
    fn one_filing_from_four_sources_is_kept_once() {
        let at = parse_sort_date("2026-12-21 11:00:00").unwrap();
        let map = |code: &str, _: &str| (code == "500325").then(|| "RELIANCE".to_string());
        let list = vec![
            // NSE's announcements feed, read twice.
            filing("NSE", "RELIANCE", at, "Outcome of Board Meeting", Some("https://nsearchives.nseindia.com/corporate/RELIANCE_21122026110000_x.pdf"), None),
            filing("NSE", "RELIANCE", at, "Outcome of Board Meeting", Some("https://nsearchives.nseindia.com/corporate/RELIANCE_21122026110000_x.pdf"), None),
            // NSE's structured feed of results: its own subject, kept beside it.
            filing("NSE", "RELIANCE", at + 5 * MINUTE, "Financial results: Third Quarter, period ended 31-Dec-2026", None, None),
            // screener.in's, linking NSE's file on the .in host.
            filing("NSE", "RELIANCE", at + 2 * MINUTE, "Board meeting outcome", Some("https://nsearchives.nseindia.in/corporate/RELIANCE_21122026110000_x.pdf"), Some("screener")),
            // BSE's feed: the same subject within a quarter hour, and another with its own PDF.
            filing("BSE", "500325", at + 3 * MINUTE, "Outcome of Board Meeting", Some("https://www.bseindia.com/xml-data/corpfiling/AttachLive/aaa.pdf"), None),
            filing("BSE", "500325", at + 40 * MINUTE, "Intimation under Regulation 30", Some("https://www.bseindia.com/xml-data/corpfiling/AttachLive/bbb.pdf"), None),
            // screener.in's of BSE's file.
            filing("NSE", "RELIANCE", at + 41 * MINUTE, "Intimation", Some("https://www.bseindia.com/xml-data/corpfiling/AttachLive/bbb.pdf"), Some("screener")),
            // A BSE-only company's: untouched.
            filing("BSE", "543210", at, "Outcome of Board Meeting", Some("https://www.bseindia.com/xml-data/corpfiling/AttachLive/ccc.pdf"), None),
        ];
        let got = dedup_with(list.clone(), map);
        let kept: Vec<(&str, &str, Option<&str>)> = got.iter().map(|f| (f.exchange, f.subject.as_str(), f.source)).collect();
        assert_eq!(kept, vec![
            ("BSE", "Intimation under Regulation 30", None),
            ("NSE", "Financial results: Third Quarter, period ended 31-Dec-2026", None),
            ("NSE", "Outcome of Board Meeting", None),
            ("BSE", "Outcome of Board Meeting", None),
        ]);
        assert_eq!(got[3].symbol, "543210");
        // Without the scrip map BSE's and NSE's stand apart, as before.
        assert_eq!(dedup(list).len(), 6);
    }

    #[test]
    fn bse_s_feed_items_keep_as_its_answers_rows() {
        let xml = include_str!("../tests/fixtures/rss/bse_announcements.xml");
        let it = &crate::filing_feeds::parse_bse_rss(xml)[0];
        let row = bse_row(it);
        let f = &parse_bse(&serde_json::json!({ "Table": [row.clone()] }))[0];
        assert_eq!((f.exchange, f.symbol.as_str(), f.company.as_str(), f.at), ("BSE", "526125", "BN Agrochem Ltd", it.at));
        assert_eq!(f.link.as_deref(), Some(it.link.as_str()));
        assert_eq!(f.text, it.text);
        // The same item read again, its file given as BSE's own answers give it: one key.
        let mut again = row.clone();
        again["ATTACHMENTNAME"] = Value::from("7ab1df10-c54b-4e45-ba34-1786553c4a98.pdf");
        assert_eq!(bse_key(&row), bse_key(&again));
    }

    #[test]
    fn feed_items_are_kept_once_in_their_days() {
        let dir = std::env::temp_dir().join(format!("filings-keep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let now = now_ms();
        let row = |s: &str, f: &str| serde_json::json!({ "symbol": s, "desc": "Insider trading disclosure (PIT)", "attchmntFile": f, "an_dt": "x" });
        let rows = vec![(now, row("HCLTECH", "https://nsearchives.nseindia.com/corporate/xbrl/IT_1.xml")), (now, row("HCLTECH", "https://nsearchives.nseindia.com/corporate/xbrl/IT_1.xml")), (now, row("HCLTECH", "https://nsearchives.nseindia.com/corporate/xbrl/IT_2.xml"))];
        assert_eq!(keep_rows(&dir, rows.clone(), nse_key).unwrap().len(), 2);
        assert_eq!(keep_rows(&dir, rows, nse_key).unwrap().len(), 0, "read again: nothing new");
        // An item months old (the insider feed holds some) makes no day file.
        let old = now - 200 * DAY;
        assert!(keep_rows(&dir, vec![(old, row("X", "a.xml"))], nse_key).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
        let today = (now + IST).div_euclid(DAY);
        let noon = |d: i64| d * DAY + 12 * HOUR - IST;
        assert_eq!(feed_day(noon(today - 2), now, |_| false), Some(today - 2));
        assert_eq!(feed_day(noon(today - 30), now, |_| false), None, "a whole old day is the exchange's to fill");
        assert_eq!(feed_day(noon(today - 30), now, |_| true), Some(today - 30));
        assert_eq!(feed_day(now + 2 * HOUR, now, |_| true), None);
    }

    #[test]
    fn a_feed_s_corporate_action_reaches_the_chart() {
        let row = serde_json::json!({ "symbol": "BOSCHLTD", "desc": "Corporate action: BONUS 1:1", "ex_dt": 20_000, "purpose": "BONUS 1:1" });
        assert_eq!(feed_action(&row), Some(("BOSCHLTD".to_string(), Action { day: 20_000, purpose: "BONUS 1:1".into(), kind: "bonus" })));
        assert_eq!(feed_action(&serde_json::json!({ "symbol": "X", "desc": "y" })), None);
    }
}
