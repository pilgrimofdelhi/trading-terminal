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

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tradoor_core::time::{DAY, HOUR, MINUTE, civil_from_days};
use tradoor_store::now_ms;

use crate::dns::Doh;

const HOME: &str = "https://www.nseindia.com/";
const API: &str = "https://www.nseindia.com/api/corporate-announcements?index=equities";
const REFERER: &str = "https://www.nseindia.com/companies-listing/corporate-filings-announcements";
/// Days kept of every company's filings.
const RECENT_DAYS: i64 = 30;
/// Of BSE's, fewer: each day is many pages.
const BSE_BACK: i64 = 5;
/// Mumbai is UTC+5:30.
pub const IST: i64 = 5 * HOUR + 30 * MINUTE;
const POLL: Duration = Duration::from_secs(15 * 60);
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
}

/// What a filing is about, from its subject and summary: the first that fits.
const CATEGORIES: &[(&str, &[&str])] = &[
    (
        "order",
        &[
            "bagging",
            "receiving of order",
            "order received",
            "orders received",
            "work order",
            "purchase order",
            "letter of award",
            "letter of acceptance",
            "loa ",
            "contract award",
            "awarded",
            "secured an order",
            "receipt of order",
        ],
    ),
    (
        "results",
        &[
            "financial result",
            "quarterly result",
            "audited result",
            "unaudited result",
        ],
    ),
    ("board", &["board meeting", "outcome of board"]),
    ("dividend", &["dividend"]),
    ("bonus", &["bonus", "split", "sub-division", "subdivision"]),
    ("rating", &["credit rating", "rating"]),
    (
        "deal",
        &[
            "acquisition",
            "amalgamation",
            "merger",
            "scheme of arrangement",
            "joint venture",
            "investment in",
        ],
    ),
    (
        "fundraise",
        &[
            "preferential",
            "qip",
            "rights issue",
            "allotment",
            "warrants",
            "fund raising",
            "raising of funds",
        ],
    ),
    (
        "insider",
        &[
            "sast",
            "insider trading",
            "regulation 29",
            "regulation 31",
            "reg. 29",
            "reg. 31",
            "pledge",
            "encumbrance",
        ],
    ),
    (
        "meeting",
        &[
            "analyst",
            "investor meet",
            "earnings call",
            "conference call",
            "investor presentation",
        ],
    ),
    (
        "agm",
        &[
            "agm",
            "egm",
            "annual general",
            "extra-ordinary general",
            "postal ballot",
            "e-voting",
        ],
    ),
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
    let rows = answer
        .as_array()
        .or_else(|| answer["data"].as_array())
        .cloned()
        .unwrap_or_default();
    rows.iter()
        .filter_map(|r| {
            let s = |k: &str| r[k].as_str().map(str::trim).filter(|v| !v.is_empty());
            let symbol = s("symbol")?.to_string();
            let subject = s("desc")
                .or(s("subject"))
                .unwrap_or("Announcement")
                .to_string();
            let mut text = s("attchmntText")
                .or(s("text"))
                .unwrap_or("")
                .replace(['\r', '\n'], " ");
            if text.len() > TEXT_MOST {
                let cut = (0..=TEXT_MOST)
                    .rev()
                    .find(|&i| text.is_char_boundary(i))
                    .unwrap_or(0);
                text.truncate(cut);
                text.push('…');
            }
            let at = s("sort_date")
                .and_then(parse_sort_date)
                .or_else(|| s("an_dt").and_then(parse_an_dt))?;
            Some(Filing {
                exchange: "NSE",
                market: None,
                company: s("sm_name").unwrap_or(&symbol).to_string(),
                category: category_of(&subject, &text),
                // A full address, or (as some of NSE's answers give it) a file on its archive.
                link: s("attchmntFile").filter(|l| *l != "-").map(|l| {
                    if l.starts_with("https://") {
                        l.to_string()
                    } else {
                        format!("https://nsearchives.nseindia.com/corporate/ANNC/{l}")
                    }
                }),
                symbol,
                at,
                subject,
                text,
            })
        })
        .collect()
}

const BSE_API: &str = "https://api.bseindia.com/BseIndiaAPI/api/AnnSubCategoryGetData/w";
/// BSE's corporate actions, by ex-date (as BseIndiaApi's `actions` asks them).
const BSE_ACTIONS: &str = "https://api.bseindia.com/BseIndiaAPI/api/DefaultData/w";

/// A corporate action as BSE lists it: its ex-date and what it is.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Action {
    /// The ex-date, days since the epoch.
    pub day: i64,
    /// BSE's words: "Interim Dividend - Rs. - 18.0000", "Bonus issue 1:1".
    pub purpose: String,
    /// `dividend`, `bonus`, `split`, `rights`, `buyback` or `other`.
    pub kind: &'static str,
}

pub fn action_kind(purpose: &str) -> &'static str {
    let p = purpose.to_ascii_lowercase();
    if p.contains("dividend") {
        "dividend"
    } else if p.contains("bonus") {
        "bonus"
    } else if p.contains("split") || p.contains("sub-division") || p.contains("subdivision") {
        "split"
    } else if p.contains("right") {
        "rights"
    } else if p.contains("buy back") || p.contains("buyback") {
        "buyback"
    } else {
        "other"
    }
}

/// BSE's corporate actions answer as actions: `exdate` (YYYYMMDD) and `Purpose`.
pub fn parse_actions(answer: &Value) -> Vec<Action> {
    let rows = answer
        .as_array()
        .or_else(|| answer["Table"].as_array())
        .cloned()
        .unwrap_or_default();
    let mut out: Vec<Action> = rows
        .iter()
        .filter_map(|r| {
            let ex = r["exdate"]
                .as_str()
                .map(str::trim)
                .filter(|s| s.len() == 8)?;
            let day = tradoor_core::time::days_from_civil(
                ex[..4].parse().ok()?,
                ex[4..6].parse().ok()?,
                ex[6..].parse().ok()?,
            );
            let purpose = r["Purpose"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())?
                .to_string();
            Some(Action {
                day,
                kind: action_kind(&purpose),
                purpose,
            })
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
            let code = r["SCRIP_CD"]
                .as_i64()
                .map(|c| c.to_string())
                .or_else(|| s("SCRIP_CD").map(str::to_string))?;
            let subject = s("NEWSSUB")
                .or(s("HEADLINE"))
                .unwrap_or("Announcement")
                .to_string();
            let headline = s("HEADLINE").unwrap_or("").replace(['\r', '\n'], " ");
            let mut text = if headline == subject {
                String::new()
            } else {
                headline
            };
            if text.len() > TEXT_MOST {
                let cut = (0..=TEXT_MOST)
                    .rev()
                    .find(|&i| text.is_char_boundary(i))
                    .unwrap_or(0);
                text.truncate(cut);
                text.push('…');
            }
            let at = s("DT_TM").or(s("NEWS_DT")).and_then(parse_bse_time)?;
            let kind = format!(
                "{} {} {subject}",
                s("CATEGORYNAME").unwrap_or(""),
                s("SUBCATNAME").unwrap_or("")
            );
            Some(Filing {
                company: s("SLONGNAME").unwrap_or(&code).to_string(),
                exchange: "BSE",
                market: None,
                category: category_of(&kind, &text),
                link: s("ATTACHMENTNAME").map(|a| format!("{BSE_PDF}{a}")),
                symbol: code,
                at,
                subject,
                text,
            })
        })
        .collect()
}

/// BSE's list of securities as scrips: `SCRIP_CD`, `scrip_id`, `ISIN_NUMBER`, `INDUSTRY`.
pub fn parse_scrips(answer: &Value) -> Vec<Scrip> {
    let rows = answer
        .as_array()
        .or_else(|| answer["Table"].as_array())
        .cloned()
        .unwrap_or_default();
    rows.iter()
        .filter_map(|r| {
            let s = |k: &str| {
                r[k].as_str()
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_string)
            };
            let code = s("SCRIP_CD").or_else(|| r["SCRIP_CD"].as_i64().map(|c| c.to_string()))?;
            Some(Scrip {
                code,
                id: s("scrip_id").unwrap_or_default(),
                isin: s("ISIN_NUMBER").unwrap_or_default(),
                industry: s("INDUSTRY").unwrap_or_default(),
            })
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
    let (h, m, sec) = (
        t.next().flatten().unwrap_or(0),
        t.next().flatten().unwrap_or(0),
        t.next().flatten().unwrap_or(0),
    );
    Some(day + h * HOUR + m * MINUTE + sec * 1000 - IST)
}

/// `13-Dec-2026 18:30:15`, in Mumbai.
fn parse_an_dt(s: &str) -> Option<i64> {
    const MONTHS: [&str; 12] = [
        "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
    ];
    let (date, time) = s.split_once(' ').unwrap_or((s, "00:00:00"));
    let mut p = date.split('-');
    let (d, mon, y) = (
        p.next()?.parse::<u32>().ok()?,
        p.next()?.to_ascii_uppercase(),
        p.next()?.parse::<i64>().ok()?,
    );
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
}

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
const BSE_GROUPS: [&str; 16] = [
    "A", "B", "T", "X", "XT", "Z", "ZP", "M", "MT", "MS", "P", "R", "W", "XD", "F", "IF",
];
/// After NSE turns the server away, it is asked again this much later.
const NSE_BACK_OFF: i64 = 6 * HOUR;
/// BSE's list of securities is read again this often.
const SCRIPS_EVERY: i64 = 7 * DAY;

impl Filings {
    pub fn start(data_dir: &std::path::Path, doh: &Arc<Doh>) -> anyhow::Result<Arc<Self>> {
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
            http,
            cookies: Mutex::new(None),
            recent: RwLock::new(Vec::new()),
            companies: Mutex::new(HashMap::new()),
            actions: Mutex::new(HashMap::new()),
            nse_blocked_until: AtomicI64::new(0),
            bse_scrips: RwLock::new(Vec::new()),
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
        for day in today - RECENT_DAYS..=today {
            if let Ok(bytes) = std::fs::read(self.dir.join(format!("{}.json", compact(day)))) {
                if let Ok(list) = serde_json::from_slice::<Vec<Value>>(&bytes) {
                    all.extend(parse(&Value::Array(list)));
                }
            }
            if let Ok(bytes) = std::fs::read(self.bse_dir.join(format!("{}.json", compact(day)))) {
                if let Ok(list) = serde_json::from_slice::<Vec<Value>>(&bytes) {
                    all.extend(parse_bse(&serde_json::json!({ "Table": list })));
                }
            }
        }
        self.set_recent(all);
    }

    fn set_recent(&self, mut all: Vec<Filing>) {
        all.sort_by(|a, b| b.at.cmp(&a.at));
        all.dedup_by(|a, b| {
            a.exchange == b.exchange
                && a.symbol == b.symbol
                && a.at == b.at
                && a.subject == b.subject
        });
        *self.recent.write().unwrap_or_else(|e| e.into_inner()) = all;
    }

    async fn run(self: Arc<Self>) {
        let mut backfilled = false;
        loop {
            let stale = std::fs::metadata(self.scrips_path())
                .and_then(|m| m.modified())
                .map_or(true, |t| {
                    t.elapsed()
                        .map_or(true, |e| e.as_millis() as i64 > SCRIPS_EVERY)
                });
            if stale
                || self
                    .bse_scrips
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .is_empty()
            {
                if let Err(e) = self.fetch_scrips().await {
                    tracing::warn!(error = format!("{e:#}"), "reading BSE's list of securities");
                }
            }
            let now = now_ms() + IST;
            let today = now.div_euclid(DAY);
            let awake = now.rem_euclid(DAY) >= 8 * HOUR;
            let mut changed = false;
            if !backfilled {
                for day in today - RECENT_DAYS..today {
                    if self.dir.join(format!("{}.json", compact(day))).is_file() {
                        continue;
                    }
                    match self.fetch_day(day).await {
                        Ok(()) => changed = true,
                        Err(e) => {
                            tracing::warn!(
                                error = format!("{e:#}"),
                                day = compact(day),
                                "reading NSE's announcements"
                            );
                            break;
                        }
                    }
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
                // BSE's days are many pages each: the last few only.
                for day in today - BSE_BACK..today {
                    if self
                        .bse_dir
                        .join(format!("{}.json", compact(day)))
                        .is_file()
                    {
                        continue;
                    }
                    match self.fetch_bse_day(day).await {
                        Ok(()) => changed = true,
                        Err(e) => {
                            tracing::warn!(
                                error = format!("{e:#}"),
                                day = compact(day),
                                "reading BSE's announcements"
                            );
                            break;
                        }
                    }
                }
                backfilled = true;
            }
            if awake {
                match self.fetch_day(today).await {
                    Ok(()) => changed = true,
                    Err(e) => {
                        tracing::warn!(error = format!("{e:#}"), "reading NSE's announcements")
                    }
                }
                match self.fetch_bse_day(today).await {
                    Ok(()) => changed = true,
                    Err(e) => {
                        tracing::warn!(error = format!("{e:#}"), "reading BSE's announcements")
                    }
                }
            }
            if changed {
                self.load();
            }
            tokio::time::sleep(POLL).await;
        }
    }

    /// The cookies NSE's home page sets, kept for half an hour.
    async fn cookies(&self) -> anyhow::Result<String> {
        if let Some((at, c)) = self
            .cookies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            if now_ms() - at < 30 * MINUTE {
                return Ok(c);
            }
        }
        let resp = self
            .http
            .get(HOME)
            .header(reqwest::header::ACCEPT, "text/html")
            .send()
            .await
            .context("visiting nseindia.com")?;
        let jar: Vec<String> = resp
            .headers()
            .get_all(reqwest::header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .filter_map(|v| v.split(';').next())
            .map(str::to_string)
            .collect();
        if jar.is_empty() {
            bail!("nseindia.com set no cookies ({})", resp.status());
        }
        let mut c = jar.join("; ");
        // A second page, as a browser goes on to one, sets the rest of what the API looks for.
        tokio::time::sleep(Duration::from_millis(300)).await;
        if let Ok(more) = self
            .http
            .get(REFERER)
            .header(reqwest::header::ACCEPT, "text/html")
            .header(reqwest::header::REFERER, HOME)
            .header(reqwest::header::COOKIE, &c)
            .send()
            .await
        {
            let extra: Vec<String> = more
                .headers()
                .get_all(reqwest::header::SET_COOKIE)
                .iter()
                .filter_map(|v| v.to_str().ok())
                .filter_map(|v| v.split(';').next())
                .map(str::to_string)
                .collect();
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
            self.nse_blocked_until
                .store(now_ms() + NSE_BACK_OFF, Ordering::Relaxed);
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
            if (status == reqwest::StatusCode::UNAUTHORIZED
                || status == reqwest::StatusCode::FORBIDDEN)
                && attempt == 0
            {
                // The cookies went stale: new ones, once.
                *self.cookies.lock().unwrap_or_else(|e| e.into_inner()) = None;
                continue;
            }
            if !status.is_success() {
                bail!("{status} from {url}");
            }
            let body = resp
                .text()
                .await
                .with_context(|| format!("reading {url}"))?;
            return serde_json::from_str(&body).with_context(|| {
                format!(
                    "NSE's answer is no JSON: {}",
                    body.chars().take(80).collect::<String>()
                )
            });
        }
        bail!("NSE turned the announcements away twice")
    }

    /// One day's filings of every company, kept as NSE gave them.
    async fn fetch_day(&self, day: i64) -> anyhow::Result<()> {
        let d = ddmmyyyy(day);
        let answer = self.ask(&format!("&from_date={d}&to_date={d}")).await?;
        let rows = answer
            .as_array()
            .cloned()
            .or_else(|| answer["data"].as_array().cloned())
            .ok_or_else(|| anyhow::anyhow!("no list in NSE's answer"))?;
        let path = self.dir.join(format!("{}.json", compact(day)));
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(&rows)?)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    /// One question of BSE's: no cookies, its own site as Origin and Referer.
    async fn ask_bse(&self, query: &[(&str, String)]) -> anyhow::Result<Value> {
        // Digits, letters and the minus of `-1` only, as every value here is: no escaping wanted.
        let q: Vec<String> = query
            .iter()
            .map(|(k, v)| {
                format!(
                    "{k}={}",
                    v.chars()
                        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
                        .collect::<String>()
                )
            })
            .collect();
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
            bail!("{status} from BSE's announcements");
        }
        serde_json::from_str(&body).with_context(|| {
            format!(
                "BSE's answer is no JSON: {}",
                body.chars().take(80).collect::<String>()
            )
        })
    }

    /// Every page of BSE's filings of a range, of one scrip or all: the rows as BSE gave them.
    async fn bse_rows(
        &self,
        from: i64,
        to: i64,
        scrip: Option<&str>,
    ) -> anyhow::Result<Vec<Value>> {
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
        if let Some((at, l)) = self
            .companies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
        {
            if now_ms() - at < COMPANY_FOR {
                return Ok((**l).clone());
            }
        }
        let today = (now_ms() + IST).div_euclid(DAY);
        let mut got = parse_bse(
            &serde_json::json!({ "Table": self.bse_rows(today - 730, today, Some(code)).await? }),
        );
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
        let mut all: Vec<Scrip> = Vec::new();
        for group in BSE_GROUPS {
            let url = format!(
                "{BSE_SCRIPS}?Group={group}&Scripcode=&industry=&segment=Equity&status=Active"
            );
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
        list.iter()
            .find(|s| !isin.is_empty() && s.isin == isin)
            .or_else(|| list.iter().find(|s| s.id.eq_ignore_ascii_case(ticker)))
            .map(|s| s.code.clone())
    }

    /// One BSE scrip's corporate actions by ex-date, from 2018 to a year ahead, kept a day.
    pub async fn actions_bse(&self, code: &str) -> anyhow::Result<Vec<Action>> {
        let key = format!("actions:{code}");
        if let Some((at, l)) = self
            .actions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
        {
            if now_ms() - at < DAY {
                return Ok((**l).clone());
            }
        }
        let today = (now_ms() + IST).div_euclid(DAY);
        let code: String = code.chars().filter(char::is_ascii_digit).collect();
        let url = format!(
            "{BSE_ACTIONS}?ddlcategorys=E&ddlindustrys=&segment=0&strSearch=D&Fdate=20180101&TDate={}&Purposecode=&scripcode={code}",
            compact(today + 365)
        );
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
            bail!("{status} from BSE's corporate actions");
        }
        let got = parse_actions(&serde_json::from_str(&body).with_context(|| {
            format!(
                "BSE's answer is no JSON: {}",
                body.chars().take(80).collect::<String>()
            )
        })?);
        let mut held = self.actions.lock().unwrap_or_else(|e| e.into_inner());
        if held.len() > 500 {
            held.clear();
        }
        held.insert(key, (now_ms(), Arc::new(got.clone())));
        Ok(got)
    }

    /// The recent days' filings, newest first: of one category, or all.
    pub fn recent(&self, category: Option<&str>, days: i64, most: usize) -> Vec<Filing> {
        let from = now_ms() - days.clamp(1, RECENT_DAYS) * DAY;
        self.recent
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|f| f.at >= from && category.is_none_or(|c| f.category == c))
            .take(most)
            .cloned()
            .collect()
    }

    /// One company's filings, newest first: NSE asked for its whole list the
    /// first time, the recent days' joined to it.
    pub async fn company(&self, symbol: &str) -> anyhow::Result<Vec<Filing>> {
        let held = self
            .companies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(symbol)
            .filter(|(at, _)| now_ms() - at < COMPANY_FOR)
            .map(|(_, l)| l.clone());
        let mut list: Vec<Filing> = match held {
            Some(l) => (*l).clone(),
            None => {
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
        list.extend(
            self.recent
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .filter(|f| f.exchange == "NSE" && f.symbol == symbol)
                .cloned(),
        );
        list.sort_by(|a, b| b.at.cmp(&a.at));
        list.dedup_by(|a, b| a.at == b.at && a.subject == b.subject);
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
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
        assert_eq!(
            (
                got[0].symbol.as_str(),
                got[0].category,
                got[0].company.as_str()
            ),
            ("RVNL", "order", "Rail Vikas Nigam Limited")
        );
        assert_eq!(got[0].at, parse_sort_date("2026-12-13 18:30:15").unwrap());
        assert_eq!(
            got[0].at % DAY,
            13 * HOUR + 15_000,
            "18:30:15 in Mumbai is 13:00:15 UTC"
        );
        assert_eq!(
            (got[1].category, got[1].link.as_ref()),
            ("order", None),
            "an order filed as a general update"
        );
        assert_eq!(got[1].at, parse_an_dt("12-Dec-2026 10:00:00").unwrap());
        assert_eq!(got[2].category, "board");
        assert_eq!(category_of("Dividend", ""), "dividend");
        let scrips = parse_scrips(
            &serde_json::json!([{ "SCRIP_CD": "500002", "Scrip_Name": "ABB India", "ISIN_NUMBER": "INE117A01022", "INDUSTRY": "Heavy Electrical Equipment", "scrip_id": "ABB" }]),
        );
        assert_eq!(
            scrips,
            [Scrip {
                code: "500002".into(),
                id: "ABB".into(),
                isin: "INE117A01022".into(),
                industry: "Heavy Electrical Equipment".into()
            }]
        );
        let acts = parse_actions(&serde_json::json!([
            { "scrip_code": 500209, "short_name": "INFY", "Ex_date": "25 Oct 2023", "Purpose": "Interim Dividend - Rs. - 18.0000", "exdate": "20231025" },
            { "scrip_code": 500209, "Purpose": "Bonus issue 1:1", "exdate": "20180905" },
            { "Purpose": "no date" },
        ]));
        assert_eq!(
            acts.iter().map(|a| a.kind).collect::<Vec<_>>(),
            ["bonus", "dividend"],
            "oldest first"
        );
        assert_eq!(
            acts[1].day,
            tradoor_core::time::days_from_civil(2023, 10, 25)
        );
        let bse = parse_bse(&serde_json::json!({ "Table": [
            { "NEWSID": "x", "SCRIP_CD": 543287, "SLONGNAME": "Veefin Solutions Ltd", "HEADLINE": "Veefin bags order worth Rs 12 crore", "NEWSSUB": "Announcement under Regulation 30 (LODR)-Bagging/Receiving of Orders/Contracts", "CATEGORYNAME": "Company Update", "SUBCATNAME": "Award of Order / Receipt of Order", "ATTACHMENTNAME": "abc.pdf", "DT_TM": "2026-12-13T11:02:46.533" }
        ], "Table1": [{ "ROWCNT": 1 }] }));
        assert_eq!(bse.len(), 1);
        assert_eq!(
            (bse[0].symbol.as_str(), bse[0].exchange, bse[0].category),
            ("543287", "BSE", "order")
        );
        assert_eq!(
            bse[0].link.as_deref(),
            Some("https://www.bseindia.com/xml-data/corpfiling/AttachLive/abc.pdf")
        );
        assert_eq!(bse[0].at, parse_sort_date("2026-12-13 11:02:46").unwrap());
        assert_eq!(category_of("Shareholding", "nothing"), "other");
    }
}
