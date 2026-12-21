//! The exchanges' own RSS feeds of company filings, read on a schedule
//! (filings.rs keeps what they give in its day files):
//!
//! - BSE's announcements, `www.bseindia.com/data/xml/announcements.xml`: every
//!   company's filings of the current day, with BSE's scrip code and the PDF;
//! - NSE's, on its archive server: `Online_announcements` (the current day's
//!   filings), and the structured `Financial_Results`, `Board_Meetings`,
//!   `Corporate_action` and `Insider_Trading` feeds.
//!
//! Each holds only the latest items, so they are read often while companies file
//! (08:00 to midnight in Mumbai) and now and then outside; what a read gives is
//! kept, so the days build up. A feed that errs for over an hour, or gives no
//! item on a trading day after 10:00, is reported (`FeedState::ok`) so the
//! Announcements panel can say a day may have gaps. Nothing here gets around
//! any protection: a feed that turns the server away is left alone an hour.

use std::collections::{HashMap, HashSet};

use tradoor_core::time::{civil_from_days, DAY, HOUR, MINUTE};

use crate::filings::{name_key, unescape, IST};

/// One of the feeds read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Feed {
    NseAnnouncements,
    BseAnnouncements,
    NseResults,
    NseBoard,
    NseActions,
    NseInsider,
}

impl Feed {
    pub const ALL: [Feed; 6] = [Feed::NseAnnouncements, Feed::BseAnnouncements, Feed::NseResults, Feed::NseBoard, Feed::NseActions, Feed::NseInsider];

    pub fn url(self) -> &'static str {
        match self {
            Feed::NseAnnouncements => "https://nsearchives.nseindia.com/content/RSS/Online_announcements.xml",
            Feed::BseAnnouncements => "https://www.bseindia.com/data/xml/announcements.xml",
            Feed::NseResults => "https://nsearchives.nseindia.com/content/RSS/Financial_Results.xml",
            Feed::NseBoard => "https://nsearchives.nseindia.com/content/RSS/Board_Meetings.xml",
            Feed::NseActions => "https://nsearchives.nseindia.com/content/RSS/Corporate_action.xml",
            Feed::NseInsider => "https://nsearchives.nseindia.com/content/RSS/Insider_Trading.xml",
        }
    }

    /// Its name in logs and in `/api/filings`' `sources`.
    pub fn name(self) -> &'static str {
        match self {
            Feed::NseAnnouncements => "nse_rss",
            Feed::BseAnnouncements => "bse_rss",
            Feed::NseResults => "nse_results",
            Feed::NseBoard => "nse_board",
            Feed::NseActions => "nse_actions",
            Feed::NseInsider => "nse_insider",
        }
    }

    pub fn referer(self) -> &'static str {
        match self {
            Feed::BseAnnouncements => "https://www.bseindia.com/",
            _ => "https://www.nseindia.com/",
        }
    }

    /// An announcements feed: every filing, so a trading day without one is a gap.
    pub fn announcements(self) -> bool {
        matches!(self, Feed::NseAnnouncements | Feed::BseAnnouncements)
    }

    /// How often it is read at `now` (ms, UTC): announcements every 5 minutes from
    /// 08:00 to midnight in Mumbai, the structured feeds every 15 (corporate actions,
    /// set once a morning, every 30); every feed hourly outside those hours.
    pub fn every(self, now: i64) -> i64 {
        if !in_window(now) {
            return HOUR;
        }
        match self {
            Feed::NseAnnouncements | Feed::BseAnnouncements => 5 * MINUTE,
            Feed::NseActions => 30 * MINUTE,
            _ => 15 * MINUTE,
        }
    }
}

/// Whether `now` (ms, UTC) is within 08:00–24:00 in Mumbai, when companies file.
pub fn in_window(now: i64) -> bool {
    (now + IST).rem_euclid(DAY) >= 8 * HOUR
}

/// From this time of day (IST) an announcements feed is read once more before midnight.
const LAST_CALL: i64 = DAY - 3 * MINUTE;
/// A feed that turned the server away (403, 429) is asked again this much later.
pub const REFUSED_BACK_OFF: i64 = HOUR;
/// An error for longer than this marks the feed down.
const DOWN_AFTER: i64 = HOUR;
/// From this time (IST) on a trading day an announcements feed with no item is a gap.
const EMPTY_FROM: i64 = 10 * HOUR;

/// What is known of one feed's reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FeedState {
    pub last_try: i64,
    /// The last read that answered, ms (0: none).
    pub last_ok: i64,
    /// Since when it has erred without a good read between, ms (0: it has not).
    pub failing_since: i64,
    pub fails: u32,
    /// Its last error turned the server away.
    pub refused: bool,
    /// Items in the feed at the last good read.
    pub last_items: usize,
    /// The IST day `day_*` counts are of.
    pub day: i64,
    /// Items new to the day files today.
    pub day_new: usize,
    /// The most items one of today's good reads gave, and whether one came at or after 10:00 IST.
    pub day_most: usize,
    pub day_late_read: bool,
}

/// One day's reads of a feed, as logged when the day is over.
#[derive(Clone, Debug, PartialEq)]
pub struct DayTotal {
    pub day: i64,
    pub new: usize,
    pub most: usize,
}

impl FeedState {
    /// Whether the feed is to be read at `now`.
    pub fn due(&self, feed: Feed, now: i64) -> bool {
        if self.last_try == 0 {
            return true;
        }
        // The day's last minutes: an announcements feed holds the day only, so it is read once
        // more before midnight, keeping the filings since the last read.
        let since_midnight = (now + IST).rem_euclid(DAY);
        if feed.announcements() && !self.refused && since_midnight >= LAST_CALL && now - self.last_try > since_midnight - LAST_CALL {
            return true;
        }
        let wait = if self.refused {
            REFUSED_BACK_OFF
        } else {
            // A failing feed is asked less often: twice, four, eight times the wait, an hour at most.
            (feed.every(now) << self.fails.min(3)).min(HOUR.max(feed.every(now)))
        };
        // A little early is on time: the loop wakes once a minute.
        now - self.last_try >= wait - 30_000
    }

    fn roll_day(&mut self, now: i64) -> Option<DayTotal> {
        let today = (now + IST).div_euclid(DAY);
        if self.day == today {
            return None;
        }
        let done = (self.day != 0).then_some(DayTotal { day: self.day, new: self.day_new, most: self.day_most });
        self.day = today;
        self.day_new = 0;
        self.day_most = 0;
        self.day_late_read = false;
        done
    }

    /// A good read at `now`: `items` in the feed, `new` of them new. The day before, when it ended.
    pub fn answered(&mut self, now: i64, items: usize, new: usize) -> Option<DayTotal> {
        let done = self.roll_day(now);
        self.last_try = now;
        self.last_ok = now;
        self.failing_since = 0;
        self.fails = 0;
        self.refused = false;
        self.last_items = items;
        self.day_new += new;
        self.day_most = self.day_most.max(items);
        self.day_late_read |= (now + IST).rem_euclid(DAY) >= EMPTY_FROM;
        done
    }

    /// A read that failed at `now`; `refused` when the server was turned away.
    pub fn failed(&mut self, now: i64, refused: bool) -> Option<DayTotal> {
        let done = self.roll_day(now);
        self.last_try = now;
        if self.failing_since == 0 {
            self.failing_since = now;
        }
        self.fails = self.fails.saturating_add(1);
        self.refused = refused;
        done
    }

    /// Whether the feed looks whole at `now`: it has not erred for over an hour and,
    /// for an announcements feed on a trading day, today's reads from 10:00 on found items.
    pub fn ok(&self, feed: Feed, now: i64, trading_day: bool) -> bool {
        if self.failing_since != 0 && now - self.failing_since > DOWN_AFTER {
            return false;
        }
        let today = (now + IST).div_euclid(DAY);
        let empty_today = self.day == today && self.day_late_read && self.day_most == 0;
        !(feed.announcements() && trading_day && empty_today)
    }
}

/// The `<name>` element's text in one RSS item, unescaped.
fn tag(item: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let start = item.find(&open)? + open.len();
    let end = item[start..].find(&format!("</{name}>"))? + start;
    Some(unescape(&item[start..end]))
}

fn items(xml: &str) -> impl Iterator<Item = &str> {
    xml.split("<item>").skip(1).filter_map(|i| i.split("</item>").next())
}

/// `20-Dec-2026 00:14:35` or `02-May-2026 16:46` (Mumbai's time) as ms.
pub fn parse_time(s: &str) -> Option<i64> {
    let s = s.trim();
    let (date, time) = s.split_once(' ').unwrap_or((s, "00:00"));
    let day = parse_day(date)?;
    let mut t = time.trim().split(':').map(|p| p.trim().parse::<i64>().ok());
    let (h, m, sec) = (t.next().flatten()?, t.next().flatten().unwrap_or(0), t.next().flatten().unwrap_or(0));
    if h > 23 || m > 59 || sec > 59 {
        return None;
    }
    Some(day * DAY + h * HOUR + m * MINUTE + sec * 1000 - IST)
}

/// `23-Dec-2026` as days since the epoch.
pub fn parse_day(s: &str) -> Option<i64> {
    const MONTHS: [&str; 12] = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];
    let mut p = s.trim().split('-');
    let d = p.next()?.trim().parse::<u32>().ok()?;
    let mon = p.next()?.trim().to_ascii_uppercase();
    let y = p.next()?.trim().parse::<i64>().ok()?;
    let m = MONTHS.iter().position(|x| *x == mon)? as u32 + 1;
    if !(1..=31).contains(&d) {
        return None;
    }
    Some(tradoor_core::time::days_from_civil(y, m, d))
}

/// `2026-12-20T00:14:35`: a time in Mumbai as BSE's answers write it.
pub fn bse_time(at: i64) -> String {
    let local = at + IST;
    let (y, m, d) = civil_from_days(local.div_euclid(DAY));
    let s = local.rem_euclid(DAY) / 1000;
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// `08-NOV-2026 14:53:00`, as NSE's answers write `an_dt`.
pub fn nse_time(at: i64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let local = at + IST;
    let (y, m, d) = civil_from_days(local.div_euclid(DAY));
    let s = local.rem_euclid(DAY) / 1000;
    format!("{d:02}-{}-{y:04} {:02}:{:02}:{:02}", MONTHS[m as usize - 1], s / 3600, s / 60 % 60, s % 60)
}

/// A summary's opening as a subject: its first sentence, 120 characters at most.
fn heading(text: &str) -> String {
    let text = text.trim();
    let first = text.split(". ").next().unwrap_or(text).trim_end_matches(['.', ' ']);
    if first.chars().count() <= 120 {
        return first.to_string();
    }
    let cut: String = first.chars().take(120).collect();
    let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(a, _)| a).to_string();
    format!("{cut}…")
}

/// One item of BSE's announcements feed.
#[derive(Clone, Debug, PartialEq)]
pub struct BseItem {
    pub code: String,
    pub company: String,
    pub link: String,
    /// Its summary's first sentence.
    pub subject: String,
    /// The whole summary.
    pub text: String,
    pub at: i64,
}

/// BSE's announcements feed: `<title>` (`BN Agrochem Ltd (526125)`), `<link>` (the PDF),
/// `<scripcode>`, `<description>` (the summary) and `<pubDate>` (`20-Dec-2026 00:14:35`, Mumbai).
pub fn parse_bse_rss(xml: &str) -> Vec<BseItem> {
    items(xml)
        .filter_map(|item| {
            let title = tag(item, "title")?;
            let (name, in_title) = match title.rsplit_once('(') {
                Some((n, c)) if c.trim_end_matches(')').trim().chars().all(|c| c.is_ascii_digit()) => (n.trim().to_string(), Some(c.trim_end_matches(')').trim().to_string())),
                _ => (title.trim().to_string(), None),
            };
            let code = tag(item, "scripcode").filter(|c| !c.is_empty() && c.chars().all(|c| c.is_ascii_digit())).or(in_title).filter(|c| !c.is_empty())?;
            let text = tag(item, "description").unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
            let at = parse_time(&tag(item, "pubDate")?)?;
            let subject = if text.is_empty() { "Announcement".to_string() } else { heading(&text) };
            Some(BseItem { company: if name.is_empty() { code.clone() } else { name }, code, link: tag(item, "link").unwrap_or_default(), subject, text, at })
        })
        .collect()
}

/// One item of one of NSE's structured feeds, as a filing's parts.
#[derive(Clone, Debug, PartialEq)]
pub struct NseItem {
    pub company: String,
    pub subject: String,
    pub text: String,
    /// The filing itself (a PDF or XBRL file), not a page of NSE's site.
    pub link: Option<String>,
    pub at: i64,
    /// A corporate action's ex-date (days since the epoch) and purpose.
    pub action: Option<(i64, String)>,
}

/// A description's `KEY:value |KEY:value` fields, keys in upper case.
fn fields(description: &str) -> Vec<(String, String)> {
    description
        .split('|')
        .filter_map(|f| {
            let (k, v) = f.split_once(':')?;
            let (k, v) = (k.trim().to_ascii_uppercase(), v.trim().to_string());
            (!k.is_empty()).then_some((k, v))
        })
        .collect()
}

fn field<'a>(fields: &'a [(String, String)], key: &str) -> Option<&'a str> {
    fields.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str()).filter(|v| !v.is_empty() && *v != "-")
}

/// A link that names a file (`…/x.pdf`, `…/IT_….xml`), not one of NSE's pages.
fn file_link(link: &str) -> Option<String> {
    let l = link.trim().to_ascii_lowercase();
    let path = l.split(['?', '#']).next().unwrap_or("");
    (path.ends_with(".pdf") || path.ends_with(".xml") || path.ends_with(".zip")).then(|| link.trim().to_string())
}

/// `Bosch Limited - Ex-Date: 23-Dec-2026` as the company and the date's words.
fn split_title<'a>(title: &'a str, marker: &str) -> (&'a str, Option<&'a str>) {
    let up = title.to_ascii_uppercase();
    match up.rfind(&marker.to_ascii_uppercase()) {
        Some(i) => (title[..i].trim().trim_end_matches('-').trim(), Some(title[i + marker.len()..].trim())),
        None => (title.trim(), None),
    }
}

/// `Unaudited` and the like in the feed's words, `Non-Consolidated` as standalone.
fn words(v: &str) -> String {
    match v.to_ascii_lowercase().as_str() {
        "non-consolidated" => "standalone".to_string(),
        other => other.to_string(),
    }
}

/// NSE's structured feeds: each item's fields read into a subject and summary.
pub fn parse_nse_feed(feed: Feed, xml: &str) -> Vec<NseItem> {
    items(xml)
        .filter_map(|item| {
            let title = tag(item, "title")?;
            let description = tag(item, "description").unwrap_or_default();
            let f = fields(&description);
            let at = parse_time(&tag(item, "pubDate")?)?;
            let link = tag(item, "link").as_deref().and_then(file_link);
            let mut action = None;
            let (company, subject, text) = match feed {
                Feed::NseResults => {
                    let period = field(&f, "RELATING TO").unwrap_or("Results");
                    let ended = field(&f, "PERIOD ENDED");
                    let subject = match ended {
                        Some(e) => format!("Financial results: {period}, period ended {e}"),
                        None => format!("Financial results: {period}"),
                    };
                    let text = ["AUDITED/UNAUDITED", "CONSOLIDATED/NON-CONSOLIDATED", "CUMULATIVE/NON-CUMULATIVE", "PERIOD", "IND AS/ NON IND AS"].iter().filter_map(|k| field(&f, k)).map(words).collect::<Vec<_>>().join(", ");
                    (title.trim().to_string(), subject, text)
                }
                Feed::NseBoard => {
                    // Its title may carry the meeting's date as the actions feed's carries the ex-date.
                    let (name, in_title) = split_title(&title, "- Meeting Date:");
                    let purpose = field(&f, "PURPOSE").or(field(&f, "SUBJECT")).unwrap_or("Board meeting");
                    let date = ["MEETING DATE", "BOARD MEETING DATE", "DATE"].iter().find_map(|k| field(&f, k)).or(in_title);
                    // The purpose in the summary: "Financial Results" in a subject would make it a result.
                    let subject = match date {
                        Some(d) => format!("Board meeting on {d}"),
                        None => "Board meeting".to_string(),
                    };
                    let rest = f.iter().filter(|(k, _)| !matches!(k.as_str(), "PURPOSE" | "SUBJECT" | "MEETING DATE" | "BOARD MEETING DATE" | "DATE")).filter(|(_, v)| !v.is_empty() && v != "-").map(|(k, v)| format!("{}: {v}", title_case(k)));
                    let text = std::iter::once(format!("Purpose: {purpose}")).chain(rest).collect::<Vec<_>>().join(", ");
                    (name.to_string(), subject, text)
                }
                Feed::NseActions => {
                    let (name, ex) = split_title(&title, "- Ex-Date:");
                    let purpose = field(&f, "PURPOSE").unwrap_or("Corporate action").to_string();
                    let record = field(&f, "RECORD DATE");
                    let ex_day = ex.and_then(parse_day).or_else(|| record.and_then(parse_day));
                    if let Some(d) = ex_day {
                        action = Some((d, purpose.clone()));
                    }
                    let mut parts = Vec::new();
                    if let Some(e) = ex {
                        parts.push(format!("Ex-date {e}"));
                    }
                    if let Some(r) = record {
                        parts.push(format!("record date {r}"));
                    }
                    for (k, label) in [("BOOK CLOSURE START DATE", "book closure from"), ("BOOK CLOSURE END DATE", "to"), ("FACE VALUE", "face value"), ("SERIES", "series")] {
                        if let Some(v) = field(&f, k) {
                            parts.push(format!("{label} {v}"));
                        }
                    }
                    (name.to_string(), format!("Corporate action: {purpose}"), parts.join(", "))
                }
                Feed::NseInsider => {
                    let text = f.iter().filter(|(_, v)| !v.is_empty() && v != "-").map(|(k, v)| format!("{}: {v}", title_case(k))).collect::<Vec<_>>().join(", ");
                    (title.trim().to_string(), "Insider trading disclosure (PIT)".to_string(), text)
                }
                Feed::NseAnnouncements | Feed::BseAnnouncements => return None,
            };
            (!company.is_empty()).then_some(NseItem { company, subject, text, link, at, action })
        })
        .collect()
}

fn title_case(k: &str) -> String {
    let lower = k.to_ascii_lowercase();
    let mut c = lower.chars();
    c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default()
}

/// BSE scrip codes to NSE tickers, from what the server keeps offline: BSE's
/// Bhavcopy (scrip code and ISIN of each stock), BSE's list of securities saved
/// when it last answered (code, ISIN, BSE's ticker), and NSE's stocks by ISIN.
/// A company listed on BSE only has none, and stays BSE's.
#[derive(Clone, Debug, Default)]
pub struct ScripMap {
    by_code: HashMap<String, String>,
    /// NSE's tickers by their name's key (`name_key`), the last resort.
    by_name: HashMap<String, String>,
}

impl ScripMap {
    /// `bse`: (code, ISIN) of each BSE stock; `saved`: (code, ISIN, BSE ticker);
    /// `nse`: (ISIN, ticker, name) of each NSE stock.
    pub fn build(bse: &[(String, String)], saved: &[(String, String, String)], nse: &[(String, String, Option<String>)]) -> Self {
        let by_isin: HashMap<&str, &str> = nse.iter().filter(|(i, ..)| !i.is_empty()).map(|(i, t, _)| (i.as_str(), t.as_str())).collect();
        let tickers: HashSet<&str> = nse.iter().map(|(_, t, _)| t.as_str()).collect();
        let mut by_code = HashMap::new();
        for (code, isin, id) in saved {
            if let Some(t) = by_isin.get(isin.as_str()).copied().or_else(|| tickers.get(id.to_ascii_uppercase().as_str()).copied()) {
                by_code.insert(code.clone(), t.to_string());
            }
        }
        // The Bhavcopy's, being of today, over the saved list's.
        for (code, isin) in bse {
            if let Some(t) = by_isin.get(isin.as_str()) {
                by_code.insert(code.clone(), t.to_string());
            }
        }
        let by_name = nse.iter().filter_map(|(_, t, n)| Some((name_key(n.as_deref()?), t.clone()))).collect();
        Self { by_code, by_name }
    }

    /// The NSE ticker of BSE scrip `code` (company `name`, as BSE names it), if it is listed there.
    pub fn nse_ticker(&self, code: &str, name: &str) -> Option<&str> {
        self.by_code.get(code).or_else(|| self.by_name.get(&name_key(name)).filter(|_| !name.trim().is_empty())).map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.by_code.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BSE: &str = include_str!("../tests/fixtures/rss/bse_announcements.xml");
    const ACTIONS: &str = include_str!("../tests/fixtures/rss/nse_corporate_action.xml");
    const RESULTS: &str = include_str!("../tests/fixtures/rss/nse_financial_results.xml");
    const INSIDER: &str = include_str!("../tests/fixtures/rss/nse_insider_trading.xml");
    const EMPTY: &str = include_str!("../tests/fixtures/rss/nse_announcements_empty.xml");
    const BOARD_EMPTY: &str = include_str!("../tests/fixtures/rss/nse_board_meetings_empty.xml");

    fn ist(y: i64, m: u32, d: u32, h: i64, min: i64) -> i64 {
        tradoor_core::time::days_from_civil(y, m, d) * DAY + h * HOUR + min * MINUTE - IST
    }

    #[test]
    fn bse_s_feed_reads() {
        let got = parse_bse_rss(BSE);
        assert_eq!(got.len(), 1);
        let it = &got[0];
        assert_eq!(it.code, "526125");
        assert_eq!(it.company, "BN Agrochem Ltd");
        assert_eq!(it.link, "https://www.bseindia.com/xml-data/corpfiling/AttachLive/7ab1df10-c54b-4e45-ba34-1786553c4a98.pdf");
        assert_eq!(it.at, ist(2026, 12, 20, 0, 14) + 35_000);
        assert!(it.text.starts_with("Pursuant to Regulation 44"));
        assert!(it.subject.chars().count() <= 121 && it.subject.ends_with('…'), "{}", it.subject);
        assert_eq!(bse_time(it.at), "2026-12-20T00:14:35");
    }

    #[test]
    fn a_bse_item_without_scripcode_takes_the_title_s() {
        let xml = "<rss><channel><item><title>Foo &amp; Bar Ltd (543210)</title><link>https://www.bseindia.com/x.pdf</link><description>Board Meeting Intimation for results. More.</description><pubDate>21-Dec-2026 09:05:00</pubDate></item><item><title>No code</title><pubDate>21-Dec-2026 09:05:00</pubDate></item></channel></rss>";
        let got = parse_bse_rss(xml);
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].code.as_str(), got[0].company.as_str(), got[0].subject.as_str()), ("543210", "Foo & Bar Ltd", "Board Meeting Intimation for results"));
    }

    #[test]
    fn nse_s_corporate_actions_read() {
        let got = parse_nse_feed(Feed::NseActions, ACTIONS);
        assert_eq!(got.len(), 4);
        assert_eq!(got[0].company, "Bosch Limited");
        assert_eq!(got[0].subject, "Corporate action: FACE VALUE SPLIT (SUB-DIVISION) - FROM RS 10/- PER SHARE TO RS 2/- PER SHARE");
        assert_eq!(got[0].action, Some((tradoor_core::time::days_from_civil(2026, 12, 23), "FACE VALUE SPLIT (SUB-DIVISION) - FROM RS 10/- PER SHARE TO RS 2/- PER SHARE".to_string())));
        assert_eq!(got[0].text, "Ex-date 23-Dec-2026, record date 23-Dec-2026, face value 10, series EQ");
        assert_eq!(got[0].link, None, "a page of NSE's site is no filing");
        assert_eq!(got[0].at, ist(2026, 12, 18, 6, 12) + 15_000);
        assert_eq!(crate::filings::category_of(&got[1].subject, &got[1].text), "dividend");
        assert_eq!(crate::filings::category_of(&got[2].subject, &got[2].text), "bonus");
        // Camlin: ex-date 18 Dec, record date 19 Dec: the ex-date is the action's day.
        assert_eq!(got[3].action.as_ref().map(|a| a.0), Some(tradoor_core::time::days_from_civil(2026, 12, 18)));
        assert_eq!(crate::filings::action_kind(&got[3].action.as_ref().unwrap().1), "rights");
    }

    #[test]
    fn nse_s_results_read() {
        let got = parse_nse_feed(Feed::NseResults, RESULTS);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].company, "Gammon India Limited");
        assert_eq!(got[0].subject, "Financial results: First Quarter, period ended 30-Jun-2024");
        assert_eq!(got[0].text, "unaudited, standalone, non-cumulative, quarterly, ind-as new");
        assert_eq!(got[1].text, "audited, consolidated, cumulative, annual, ind-as new");
        assert_eq!(crate::filings::category_of(&got[0].subject, &got[0].text), "results");
        assert_eq!(got[0].link, None);
    }

    #[test]
    fn nse_s_insider_feed_reads() {
        let got = parse_nse_feed(Feed::NseInsider, INSIDER);
        assert_eq!(got.len(), 3, "the feed repeats an item; the day files keep it once");
        assert_eq!(got[0].company, "Ravindra Energy Limited");
        assert_eq!(got[0].text, "Type of security: Equity Shares");
        assert_eq!(got[0].link.as_deref(), Some("https://nsearchives.nseindia.com/corporate/xbrl/IT_1197873_1662973_02052026044642_WEB.xml"));
        assert_eq!(got[0].at, ist(2026, 5, 2, 16, 46));
        assert_eq!(crate::filings::category_of(&got[0].subject, &got[0].text), "insider");
        assert_eq!(got[1], got[2]);
    }

    #[test]
    fn board_meetings_read_and_empty_feeds_give_nothing() {
        assert!(parse_nse_feed(Feed::NseBoard, BOARD_EMPTY).is_empty());
        assert!(crate::filings::parse_rss(EMPTY).is_empty());
        assert!(EMPTY.contains("<rss"));
        // Not a saved sample (the feed was empty when this was written): the fields its siblings use.
        let xml = "<rss><channel><item><title>Tata Consultancy Services Limited</title><link>https://www.nseindia.com/companies-listing/corporate-filings-board-meetings</link><description>PURPOSE:Financial Results/Dividend |MEETING DATE:08-Jan-2027 |SERIES:EQ</description><pubDate>22-Dec-2026 17:01:02</pubDate></item></channel></rss>";
        let got = parse_nse_feed(Feed::NseBoard, xml);
        assert_eq!(got[0].subject, "Board meeting on 08-Jan-2027");
        assert_eq!(got[0].text, "Purpose: Financial Results/Dividend, Series: EQ");
        assert_eq!(crate::filings::category_of(&got[0].subject, &got[0].text), "board");
    }

    #[test]
    fn scrip_codes_map_to_nse_tickers() {
        let bse = vec![("500325".to_string(), "INE002A01018".to_string()), ("543210".to_string(), "INE999X01010".to_string())];
        let saved = vec![("532540".to_string(), "INE467B01029".to_string(), "TCS".to_string()), ("500180".to_string(), "".to_string(), "hdfcbank".to_string()), ("500325".to_string(), "INE000000000".to_string(), "OLD".to_string())];
        let nse = vec![("INE002A01018".to_string(), "RELIANCE".to_string(), Some("Reliance Industries Ltd".to_string())), ("INE467B01029".to_string(), "TCS".to_string(), None), ("INE040A01034".to_string(), "HDFCBANK".to_string(), None), ("INE111".to_string(), "MARINE".to_string(), Some("Marine Electricals (India) Limited".to_string()))];
        let map = ScripMap::build(&bse, &saved, &nse);
        assert_eq!(map.nse_ticker("500325", ""), Some("RELIANCE"), "the Bhavcopy's ISIN");
        assert_eq!(map.nse_ticker("532540", ""), Some("TCS"), "the saved list's ISIN");
        assert_eq!(map.nse_ticker("500180", ""), Some("HDFCBANK"), "the saved list's ticker");
        assert_eq!(map.nse_ticker("543210", "Small Co Ltd"), None, "BSE only: stays BSE's");
        assert_eq!(map.nse_ticker("999999", "MARINE ELECTRICALS (INDIA) LTD."), Some("MARINE"), "by name, last");
        assert_eq!(map.nse_ticker("999998", ""), None);
    }

    #[test]
    fn the_schedule_reads_often_while_companies_file() {
        let day = tradoor_core::time::days_from_civil(2026, 12, 21);
        let at = |h: i64, m: i64| day * DAY + h * HOUR + m * MINUTE - IST;
        assert!(!in_window(at(7, 59)) && in_window(at(8, 0)) && in_window(at(23, 59)) && !in_window(at(0, 0)) && !in_window(at(3, 0)));
        assert_eq!(Feed::BseAnnouncements.every(at(11, 0)), 5 * MINUTE);
        assert_eq!(Feed::NseAnnouncements.every(at(11, 0)), 5 * MINUTE);
        assert_eq!(Feed::NseResults.every(at(11, 0)), 15 * MINUTE);
        assert_eq!(Feed::NseActions.every(at(11, 0)), 30 * MINUTE);
        assert_eq!(Feed::BseAnnouncements.every(at(2, 0)), HOUR);
        let mut s = FeedState::default();
        assert!(s.due(Feed::BseAnnouncements, at(11, 0)), "never read: now");
        s.answered(at(11, 0), 40, 40);
        assert!(!s.due(Feed::BseAnnouncements, at(11, 4)));
        assert!(s.due(Feed::BseAnnouncements, at(11, 5)));
        assert!(!s.due(Feed::NseResults, at(11, 14)) && s.due(Feed::NseResults, at(11, 15)));
        // Failing: twice the wait, then four times; turned away: an hour.
        s.failed(at(11, 5), false);
        assert!(!s.due(Feed::BseAnnouncements, at(11, 14)) && s.due(Feed::BseAnnouncements, at(11, 15)));
        s.failed(at(11, 15), false);
        assert!(!s.due(Feed::BseAnnouncements, at(11, 34)) && s.due(Feed::BseAnnouncements, at(11, 35)));
        s.failed(at(11, 35), true);
        assert!(!s.due(Feed::BseAnnouncements, at(12, 30)) && s.due(Feed::BseAnnouncements, at(12, 35)));
        for _ in 0..10 {
            s.failed(at(13, 0), false);
        }
        assert!(s.due(Feed::BseAnnouncements, at(14, 0)), "never more than an hour");
        // Read at 23:55: once more from 23:57, before the feed starts the new day; then not again.
        let mut s = FeedState::default();
        s.answered(at(23, 55), 10, 0);
        assert!(!s.due(Feed::BseAnnouncements, at(23, 56)));
        assert!(s.due(Feed::BseAnnouncements, at(23, 57)), "the day's last call");
        s.answered(at(23, 57), 10, 1);
        assert!(!s.due(Feed::BseAnnouncements, at(23, 58)) && !s.due(Feed::BseAnnouncements, at(23, 59)));
        let mut r = FeedState::default();
        r.answered(at(23, 50), 3, 0);
        assert!(!r.due(Feed::NseResults, at(23, 58)), "a structured feed keeps its pace");
        let mut s = FeedState::default();
        s.failed(at(23, 50), true);
        assert!(!s.due(Feed::BseAnnouncements, at(23, 58)), "turned away: the hour stands");
    }

    #[test]
    fn gaps_are_told() {
        let day = tradoor_core::time::days_from_civil(2026, 12, 21); // a Monday
        let at = |h: i64, m: i64| day * DAY + h * HOUR + m * MINUTE - IST;
        let feed = Feed::BseAnnouncements;
        let mut s = FeedState::default();
        s.answered(at(9, 0), 0, 0);
        assert!(s.ok(feed, at(9, 30), true), "empty before 10:00: early yet");
        s.answered(at(10, 5), 0, 0);
        assert!(!s.ok(feed, at(10, 6), true), "no item on a trading day at 10:05: a gap");
        assert!(s.ok(feed, at(10, 6), false), "a holiday: none expected");
        assert!(s.ok(Feed::NseResults, at(10, 6), true), "a structured feed may be empty");
        s.answered(at(10, 10), 3, 3);
        assert!(s.ok(feed, at(10, 11), true));
        // Erring: fine for an hour, then down; a good read clears it.
        s.failed(at(11, 0), false);
        assert!(s.ok(feed, at(11, 59), true));
        assert!(!s.ok(feed, at(12, 1), true));
        assert_eq!(s.failing_since, at(11, 0));
        // A new day: yesterday's total comes back once.
        let done = s.answered(day * DAY + DAY + 9 * HOUR - IST, 2, 2);
        assert_eq!(done, Some(DayTotal { day, new: 3, most: 3 }));
        assert!(s.ok(feed, day * DAY + DAY + 9 * HOUR - IST, true));
    }

    #[test]
    fn times_read_and_write() {
        assert_eq!(parse_time("02-May-2026 16:46"), Some(ist(2026, 5, 2, 16, 46)));
        assert_eq!(parse_time("20-Dec-2026 25:00:00"), None);
        assert_eq!(parse_time("garbage"), None);
        assert_eq!(nse_time(ist(2026, 5, 2, 16, 46)), "02-May-2026 16:46:00");
        assert_eq!(crate::filings::parse_an_dt(&nse_time(ist(2026, 5, 2, 16, 46))), Some(ist(2026, 5, 2, 16, 46)));
    }
}
