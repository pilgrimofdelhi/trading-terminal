//! Each NSE company's financials, read slowly from its public page on
//! screener.in (the pages its robots.txt leaves open), for this server's own
//! reader only: kept as a file a company under `{data}/financials/`, read once
//! and again only after the company files new results (NSE's announcements
//! say so) or a month on. One page every `GAP`, the biggest companies first; a
//! company asked for by the page goes ahead of the rest. Screener turning the
//! server away leaves it alone for an hour.
//!
//! **Older periods stay.** A page shows about thirteen quarters and a dozen years. Read again,
//! what it still has is as it is now; the quarters and years it had before and no longer shows
//! are kept beside them ([`keep`]), the group's figures and the company's own never joined.
//! What a page shows it shows as restated: after a demerger or a restatement the growth of the
//! next year may set new figures against older ones that are not alike.
//!
//! A page gives the top ratios (market cap, P/E, ROCE, ROE…) and its tables:
//! quarterly results, profit and loss, balance sheet, cash flow, ratios and
//! shareholding, each a row of periods and a row of figures a line.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{bail, Context};
use serde::{Deserialize, Serialize};
use tradoor_core::time::{DAY, HOUR};
use tradoor_store::now_ms;

use crate::bhavcopy::Bhavcopy;
use crate::dns::Doh;

/// Between two pages asked for.
const GAP: Duration = Duration::from_secs(15);
/// A company's page is read again after this long, new results or not.
const STALE: i64 = 30 * DAY;
/// After Screener turns the server away.
const BACK_OFF: i64 = HOUR;
/// A company whose page could not be read (none on screener.in, or none that reads) is
/// asked for again after this long: it does not hold up every company after it meanwhile.
const FAILED_RETRY: i64 = DAY;
/// The tables read, by their section's id on the page.
const SECTIONS: [&str; 6] = ["quarters", "profit-loss", "balance-sheet", "cash-flow", "ratios", "shareholding"];

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Table {
    /// The periods: `Dec 2023`, `Mar 2025`, `TTM`.
    pub columns: Vec<String>,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Row {
    pub label: String,
    /// A figure a period: crores of rupees, or percent where the line is one.
    pub values: Vec<Option<f64>>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Company {
    pub ticker: String,
    /// When its page was read, ms.
    pub fetched_at: i64,
    /// The group's figures (consolidated), or the company's alone where it files no others.
    pub consolidated: bool,
    /// The top ratios as shown: `Market Cap` → `₹ 42,818 Cr.`.
    pub ratios: Vec<(String, String)>,
    pub tables: BTreeMap<String, Table>,
    /// Both pages were read and the more recent kept (a stale consolidated page is not trusted alone).
    #[serde(default)]
    pub compared: bool,
}

/// A consolidated page whose latest quarter is older than this is read beside the standalone one.
const QUARTERS_STALE: i64 = 270 * DAY;

/// The day (since the epoch) a period's column ends: `Sep 2026` is 30 Sep 2026; `TTM` none.
pub(crate) fn period_end(col: &str) -> Option<i64> {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (m, y) = col.trim().split_once(' ')?;
    let m = MONTHS.iter().position(|x| x.eq_ignore_ascii_case(m))? as u32 + 1;
    let y: i64 = y.trim().parse().ok()?;
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    Some(tradoor_core::time::days_from_civil(ny, nm, 1) - 1)
}

/// The end of a company's latest quarter on its page, days since the epoch.
fn latest_quarter(c: &Company) -> Option<i64> {
    c.tables.get("quarters")?.columns.iter().filter_map(|col| period_end(col)).max()
}

/// Whether a page's quarters stop long before `now` (ms).
fn stale_quarters(c: &Company, now: i64) -> bool {
    latest_quarter(c).is_none_or(|d| now - d * DAY > QUARTERS_STALE)
}

pub struct Financials {
    dir: PathBuf,
    http: reqwest::Client,
    nse: Arc<Bhavcopy>,
    /// Tickers asked for by the page, read before the rest.
    wanted: Mutex<VecDeque<String>>,
    /// When the last page was asked for, ms: the gap is kept across the queue and the page's asks.
    last_ask: tokio::sync::Mutex<i64>,
    blocked_until: AtomicI64,
    /// Tickers whose page did not read, and until when they are passed over.
    failed: Mutex<HashMap<String, i64>>,
    /// The announcements a company's page lists, kept for screener_news.rs: read from the same page.
    news: Option<Arc<crate::screener_news::Store>>,
}

/// The next company to read: the page's asks first, then the biggest due, each passed over
/// while its last read failed (`FAILED_RETRY`).
fn next_in_line(wanted: &mut VecDeque<String>, by_size: impl IntoIterator<Item = String>, due: impl Fn(&str) -> bool, failed: &HashMap<String, i64>, now: i64) -> Option<String> {
    let resting = |t: &str| failed.get(t).is_some_and(|&until| now < until);
    while let Some(t) = wanted.pop_front() {
        if !resting(&t) {
            return Some(t);
        }
    }
    by_size.into_iter().find(|t| !resting(t) && due(t))
}

impl Financials {
    pub fn start(data_dir: &std::path::Path, doh: &Arc<Doh>, nse: Arc<Bhavcopy>, news: Option<Arc<crate::screener_news::Store>>) -> anyhow::Result<Arc<Self>> {
        let dir = data_dir.join("financials");
        std::fs::create_dir_all(&dir)?;
        let http = reqwest::Client::builder()
            .dns_resolver(doh.resolver())
            .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36")
            .timeout(Duration::from_secs(30))
            .build()?;
        let me = Arc::new(Self { dir, http, nse, wanted: Mutex::new(VecDeque::new()), last_ask: tokio::sync::Mutex::new(0), blocked_until: AtomicI64::new(0), failed: Mutex::new(HashMap::new()), news });
        tokio::spawn(me.clone().run());
        Ok(me)
    }

    fn path(&self, ticker: &str) -> PathBuf {
        let name: String = ticker.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
        self.dir.join(format!("{name}.json"))
    }

    /// A company's kept financials, if read.
    pub fn kept(&self, ticker: &str) -> Option<Company> {
        std::fs::read(self.path(ticker)).ok().and_then(|b| serde_json::from_slice(&b).ok())
    }

    /// A company's financials: the kept ones, or its page read now (put ahead of the queue).
    pub async fn company(&self, ticker: &str) -> anyhow::Result<Company> {
        // While screener.in turns the server away, a page's ask is answered now, not held for the hour.
        let blocked = now_ms() < self.blocked_until.load(Ordering::Relaxed);
        if blocked {
            if let Some(c) = self.kept(ticker) {
                return Ok(c);
            }
            bail!("screener.in turned the server away lately; it is asked again within the hour");
        }
        let resting = self.failed.lock().unwrap_or_else(|e| e.into_inner()).get(ticker).is_some_and(|&until| now_ms() < until);
        if resting && self.kept(ticker).is_none() {
            bail!("screener.in had no page that reads for {ticker} lately; it is asked again within a day");
        }
        if let Some(c) = self.kept(ticker) {
            if !self.due(&c) {
                return Ok(c);
            }
            // Kept from a stale consolidated page: wrong, not just old, so read now (the
            // standalone page beside it); the kept one stands if that fails.
            if c.consolidated && !c.compared && stale_quarters(&c, now_ms()) {
                return Ok(self.read(ticker).await.unwrap_or(c));
            }
            // Out of date: what is kept now, the new page soon.
            self.want(ticker);
            return Ok(c);
        }
        let got = self.read(ticker).await;
        if got.is_err() && now_ms() >= self.blocked_until.load(Ordering::Relaxed) {
            self.failed.lock().unwrap_or_else(|e| e.into_inner()).insert(ticker.to_string(), now_ms() + FAILED_RETRY);
        }
        got
    }

    fn want(&self, ticker: &str) {
        let mut q = self.wanted.lock().unwrap_or_else(|e| e.into_inner());
        if !q.iter().any(|t| t == ticker) {
            q.push_back(ticker.to_string());
        }
    }

    /// Whether a kept company wants reading again: a month on, or results filed since.
    fn due(&self, c: &Company) -> bool {
        if now_ms() - c.fetched_at > STALE {
            return true;
        }
        // Kept from a stale consolidated page before both were compared: read again, once.
        if c.consolidated && !c.compared && stale_quarters(c, now_ms()) {
            return true;
        }
        let read_day = (c.fetched_at + crate::filings::IST).div_euclid(DAY);
        self.nse.announcements_of(&c.ticker).iter().take_while(|(day, ..)| *day >= read_day).any(|(_, subject, text)| crate::filings::category_of(subject, text) == "results")
    }

    async fn run(self: Arc<Self>) {
        // A while after start, the stocks built first.
        tokio::time::sleep(Duration::from_secs(120)).await;
        loop {
            let failed = self.failed.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let mut wanted = std::mem::take(&mut *self.wanted.lock().unwrap_or_else(|e| e.into_inner()));
            let next = next_in_line(&mut wanted, self.nse.tickers_by_size(), |t| self.kept(t).is_none_or(|c| self.due(&c)), &failed, now_ms());
            // The asks not taken stay ahead of any that came meanwhile.
            {
                let mut q = self.wanted.lock().unwrap_or_else(|e| e.into_inner());
                for t in wanted.into_iter().rev() {
                    if !q.contains(&t) {
                        q.push_front(t);
                    }
                }
            }
            match next {
                Some(t) => {
                    if let Err(e) = self.read(&t).await {
                        tracing::warn!(error = format!("{e:#}"), ticker = t, "reading a company's financials from screener.in");
                        // Its own failing (not screener.in turning every page away): passed over for a while.
                        if now_ms() >= self.blocked_until.load(Ordering::Relaxed) {
                            let mut f = self.failed.lock().unwrap_or_else(|e| e.into_inner());
                            f.retain(|_, until| *until > now_ms());
                            f.insert(t, now_ms() + FAILED_RETRY);
                        }
                    }
                }
                None => tokio::time::sleep(Duration::from_secs(30 * 60)).await,
            }
        }
    }

    /// Whether screener.in may be asked now: not within the hour after it turned the server away.
    pub fn open(&self) -> bool {
        now_ms() >= self.blocked_until.load(Ordering::Relaxed)
    }

    /// Another page of screener.in's asked through this queue (the gap kept across
    /// both): refused at once, not waited for, while Screener turns the server away.
    pub async fn page(&self, url: &str) -> anyhow::Result<(reqwest::StatusCode, String)> {
        if !self.open() {
            bail!("screener.in turned the server away lately; it is asked again within the hour");
        }
        self.get(url).await
    }

    /// Waits out the gap since the last page, then asks for this one.
    async fn get(&self, url: &str) -> anyhow::Result<(reqwest::StatusCode, String)> {
        let blocked = self.blocked_until.load(Ordering::Relaxed);
        if now_ms() < blocked {
            let wait = (blocked - now_ms()).max(0) as u64;
            tokio::time::sleep(Duration::from_millis(wait)).await;
        }
        let mut last = self.last_ask.lock().await;
        let since = now_ms() - *last;
        let gap = GAP.as_millis() as i64;
        if since < gap {
            tokio::time::sleep(Duration::from_millis((gap - since) as u64)).await;
        }
        *last = now_ms();
        let resp = self.http.get(url).header(reqwest::header::ACCEPT, "text/html").send().await.with_context(|| format!("asking {url}"))?;
        let status = resp.status();
        if matches!(status.as_u16(), 403 | 429 | 503) {
            self.blocked_until.store(now_ms() + BACK_OFF, Ordering::Relaxed);
        }
        // A page is a few hundred kB: one far larger (broken, hostile) is not read whole.
        Ok((status, crate::filings::text_capped(resp, 8 << 20).await.unwrap_or_default()))
    }

    /// A company's page read (the group's figures, else its own) and kept.
    async fn read(&self, ticker: &str) -> anyhow::Result<Company> {
        let mut code = String::new();
        for b in ticker.bytes() {
            if b.is_ascii_alphanumeric() || b == b'-' {
                code.push(b as char);
            } else {
                code.push_str(&format!("%{b:02X}"));
            }
        }
        let mut pages: Vec<Company> = Vec::new();
        for (url, consolidated) in [(format!("https://www.screener.in/company/{code}/consolidated/"), true), (format!("https://www.screener.in/company/{code}/"), false)] {
            let (status, html) = self.get(&url).await?;
            if status == reqwest::StatusCode::NOT_FOUND {
                continue;
            }
            if !status.is_success() {
                bail!("{status} from {url}");
            }
            // Its announcements, for screener_news.rs, from the page already read.
            if let Some(news) = &self.news {
                let name = self.nse.stock_of(&crate::live::nse_market(ticker)["index:".len()..]).and_then(|s| s.name);
                news.absorb(ticker, "NSE", name.as_deref(), &html, now_ms());
            }
            let mut c = parse_page(&html);
            c.consolidated = consolidated;
            let empty = c.tables.get("quarters").is_none_or(|t| t.columns.is_empty() || t.rows.is_empty());
            // A current consolidated page is the one; a stale or empty one is set beside the standalone page.
            let done = consolidated && !empty && !stale_quarters(&c, now_ms());
            if !empty {
                pages.push(c);
            }
            if done {
                break;
            }
        }
        let compared = pages.len() > 1 || pages.first().is_some_and(|c| !c.consolidated);
        // The more recent quarters win; the group's figures where both are as recent.
        let got = pages.into_iter().max_by_key(|c| (latest_quarter(c).unwrap_or(i64::MIN), c.consolidated)).map(|mut c| {
            c.compared = compared;
            c
        });
        let mut c = got.ok_or_else(|| anyhow::anyhow!("no page on screener.in for {ticker}"))?;
        c.ticker = ticker.to_string();
        c.fetched_at = now_ms();
        keep(&self.path(ticker), c)
    }
}

/// A company's page written to its file, with the older periods read before that the page no longer shows: about thirteen
/// quarters are on it, and each new one pushes the oldest off for good. The group's figures and the company's own are never
/// joined: each kind not read this time waits in `other/`, in a file of its own, so that a stop at any moment loses nothing.
fn keep(path: &std::path::Path, new: Company) -> anyhow::Result<Company> {
    let write = |p: &std::path::Path, c: &Company| -> anyhow::Result<()> {
        let tmp = p.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(c)?)?;
        Ok(std::fs::rename(&tmp, p)?)
    };
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let others = path.parent().unwrap_or(std::path::Path::new(".")).join("other");
    let aside = |consolidated: bool| others.join(format!("{name}.{}.json", if consolidated { "group" } else { "own" }));
    // One that cannot be made sense of is set aside, for its periods may be got back by hand; one that cannot be read now stays.
    let read = |p: &std::path::Path| -> anyhow::Result<Option<Company>> {
        let b = match std::fs::read(p) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            b => b?,
        };
        if let Ok(c) = serde_json::from_slice(&b) {
            return Ok(Some(c));
        }
        std::fs::create_dir_all(&others)?;
        let to = others.join(format!("{}.unreadable-{}", p.file_name().unwrap_or_default().to_string_lossy(), now_ms()));
        std::fs::rename(p, &to)?;
        tracing::warn!(file = %to.display(), "financials: a file that could not be made sense of was set aside");
        Ok(None)
    };
    let was = read(path)?;
    // The other kind's to its own file first, with what waits there: only then is its place taken.
    if let Some(old) = was.as_ref().filter(|c| c.consolidated != new.consolidated) {
        let at = aside(old.consolidated);
        let old = read(&at)?.map_or_else(|| old.clone(), |o| with_older(old.clone(), &o));
        std::fs::create_dir_all(&others)?;
        write(&at, &old)?;
    }
    let waiting = read(&aside(new.consolidated))?;
    let c = [was.filter(|c| c.consolidated == new.consolidated), waiting].iter().flatten().fold(new, with_older);
    write(path, &c)?;
    Ok(c)
}

/// `new` with the periods of `old` it does not have, by date: where both have one, all of it is `new`'s.
fn with_older(mut new: Company, old: &Company) -> Company {
    for (id, was) in &old.tables {
        match new.tables.get_mut(id) {
            Some(t) if !t.columns.is_empty() => join(t, was),
            _ => {
                new.tables.insert(id.clone(), was.clone());
            }
        }
    }
    new
}

fn join(t: &mut Table, was: &Table) {
    let have: std::collections::HashSet<i64> = t.columns.iter().filter_map(|c| period_end(c)).collect();
    // A column that is no date (`TTM`, `Mar 2014 15m`) is of its own reading alone.
    if have.is_empty() {
        return;
    }
    let mut older: Vec<(i64, usize)> = was.columns.iter().enumerate().filter_map(|(i, c)| Some((period_end(c)?, i))).filter(|(d, _)| !have.contains(d)).collect();
    older.sort_unstable();
    older.dedup_by_key(|x| x.0);
    if older.is_empty() {
        return;
    }
    // Each new place's column: an older one's by its place there, or the page's own.
    let mut order: Vec<Result<usize, usize>> = Vec::new();
    let mut left = older.into_iter().peekable();
    for (i, c) in t.columns.iter().enumerate() {
        // `TTM` stands last: what is older than nothing dated goes before the first date after it.
        if let Some(end) = period_end(c) {
            while let Some((_, k)) = left.next_if(|(d, _)| *d < end) {
                order.push(Err(k));
            }
        } else if t.columns[i..].iter().all(|c| period_end(c).is_none()) {
            order.extend(left.by_ref().map(|(_, k)| Err(k)));
        }
        order.push(Ok(i));
    }
    order.extend(left.map(|(_, k)| Err(k)));
    let old_line = |label: &str| was.rows.iter().find(|r| r.label.eq_ignore_ascii_case(label));
    let mut rows: Vec<Row> = t
        .rows
        .iter()
        .map(|r| {
            let old = old_line(&r.label);
            Row { label: r.label.clone(), values: order.iter().map(|at| match at { Ok(i) => r.values.get(*i).copied().flatten(), Err(k) => old.and_then(|o| o.values.get(*k).copied().flatten()) }).collect() }
        })
        .collect();
    // A line the page no longer has keeps the periods only it was read for.
    for r in was.rows.iter().filter(|r| !t.rows.iter().any(|n| n.label.eq_ignore_ascii_case(&r.label))) {
        let values: Vec<Option<f64>> = order.iter().map(|at| at.err().and_then(|k| r.values.get(k).copied().flatten())).collect();
        if values.iter().any(Option::is_some) {
            rows.push(Row { label: r.label.clone(), values });
        }
    }
    t.columns = order.iter().map(|at| match at { Ok(i) => t.columns[*i].clone(), Err(k) => was.columns[*k].clone() }).collect();
    t.rows = rows;
}

/// Text of an HTML fragment: tags out, entities read, spaces folded.
pub(crate) fn text_of(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    let out = out.replace("&nbsp;", " ").replace("&amp;", "&").replace("&#39;", "'").replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Each `<tag …>…</tag>` inside `html`, its inner HTML.
fn elements<'a>(html: &'a str, tag: &str) -> Vec<&'a str> {
    let (open, close) = (format!("<{tag}"), format!("</{tag}>"));
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(i) = rest.find(&open) {
        let after = &rest[i + open.len()..];
        // `<th` is not `<thead`.
        if !after.starts_with(|c: char| c == '>' || c.is_whitespace()) {
            rest = after;
            continue;
        }
        let Some(gt) = after.find('>') else { break };
        let body = &after[gt + 1..];
        let Some(end) = body.find(&close) else { break };
        out.push(&body[..end]);
        rest = &body[end + close.len()..];
    }
    out
}

/// A figure as Screener shows it: `1,234`, `-56`, `25%`, `12.5`; none for a blank.
fn number(s: &str) -> Option<f64> {
    let t: String = s.chars().filter(|c| !matches!(c, ',' | '%' | '₹' | ' ')).collect();
    t.parse().ok()
}

/// A company's page read: its top ratios and tables.
pub fn parse_page(html: &str) -> Company {
    let mut c = Company::default();
    if let Some(i) = html.find("id=\"top-ratios\"") {
        let end = html[i..].find("</ul>").map_or(html.len(), |e| i + e);
        for li in elements(&html[i..end], "li") {
            let name = elements(li, "span").first().map(|s| text_of(s)).unwrap_or_default();
            let whole = text_of(li);
            let value = whole.strip_prefix(&name).unwrap_or(&whole).trim().to_string();
            if !name.is_empty() {
                c.ratios.push((name, value));
            }
        }
    }
    for id in SECTIONS {
        let Some(i) = html.find(&format!("id=\"{id}\"")) else { continue };
        let Some(t0) = html[i..].find("<table").map(|t| i + t) else { continue };
        let Some(t1) = html[t0..].find("</table>").map(|t| t0 + t) else { continue };
        let table = &html[t0..t1];
        let head = elements(table, "thead").first().copied().unwrap_or("");
        let columns: Vec<String> = elements(head, "th").iter().skip(1).map(|h| text_of(h)).collect();
        let body = elements(table, "tbody").first().copied().unwrap_or(table);
        let rows = elements(body, "tr")
            .iter()
            .filter_map(|tr| {
                let cells = elements(tr, "td");
                // A line's own name, its note (`CFO/EBITDA Share of operating profit…`) left out.
                let first = cells.first()?;
                let own = first.split("<span class=\"has-tooltip").next().unwrap_or(first);
                let label = text_of(own).trim_end_matches('+').trim().to_string();
                let values: Vec<Option<f64>> = cells[1..].iter().map(|v| number(&text_of(v))).collect();
                (!label.is_empty() && values.iter().any(Option::is_some)).then_some(Row { label, values })
            })
            .collect();
        c.tables.insert(id.to_string(), Table { columns, rows });
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stop_in_between_two_kinds_loses_nothing_and_a_damaged_file_is_set_aside() {
        let dir = std::env::temp_dir().join(format!("tradoor-keep-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ABC.json");
        let page = |consolidated: bool, columns: &[&str], from: f64| Company {
            ticker: "ABC".into(),
            consolidated,
            tables: [("quarters".to_string(), Table { columns: columns.iter().map(|c| c.to_string()).collect(), rows: vec![Row { label: "Sales".into(), values: (0..columns.len()).map(|i| Some(from + i as f64)).collect() }] })].into_iter().collect(),
            ..Company::default()
        };
        let columns = |c: &Company| c.tables["quarters"].columns.clone();
        keep(&path, page(true, &["Mar 2023", "Jun 2023"], 10.0)).unwrap();
        keep(&path, page(false, &["Jun 2023", "Sep 2023"], 20.0)).unwrap();
        // The group's again: its older quarters come back, and are in a file of their own until its place is written.
        let waits = dir.join("other/ABC.group.json");
        let held = std::fs::read(&waits).unwrap();
        let c = keep(&path, page(true, &["Sep 2023", "Dec 2023"], 30.0)).unwrap();
        assert_eq!(columns(&c), ["Mar 2023", "Jun 2023", "Sep 2023", "Dec 2023"]);
        assert_eq!(c.tables["quarters"].rows[0].values, [Some(10.0), Some(11.0), Some(30.0), Some(31.0)]);
        assert_eq!(std::fs::read(&waits).unwrap(), held, "a stop before the last write would have lost them");
        assert_eq!(columns(&serde_json::from_slice(&std::fs::read(dir.join("other/ABC.own.json")).unwrap()).unwrap()), ["Jun 2023", "Sep 2023"]);
        // Half a file: kept under another name, never written over.
        std::fs::write(&path, "{half").unwrap();
        assert_eq!(columns(&keep(&path, page(true, &["Mar 2024"], 40.0)).unwrap()), ["Mar 2023", "Jun 2023", "Mar 2024"]);
        let bad: Vec<_> = std::fs::read_dir(dir.join("other")).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().contains("unreadable")).collect();
        assert_eq!((bad.len(), std::fs::read_to_string(bad[0].path()).unwrap().as_str()), (1, "{half"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_company_whose_page_fails_holds_up_no_other() {
        let by_size = || vec!["BIG".to_string(), "MID".to_string(), "SMALL".to_string()];
        let due = |t: &str| t != "MID";
        let mut failed = HashMap::new();
        let mut wanted = VecDeque::new();
        assert_eq!(next_in_line(&mut wanted, by_size(), due, &failed, 1_000).as_deref(), Some("BIG"));
        // BIG has no page on screener.in: before, it was asked for again and again, every company after it never.
        failed.insert("BIG".to_string(), 1_000 + FAILED_RETRY);
        assert_eq!(next_in_line(&mut wanted, by_size(), due, &failed, 2_000).as_deref(), Some("SMALL"));
        assert_eq!(next_in_line(&mut wanted, by_size(), due, &failed, 1_000 + FAILED_RETRY).as_deref(), Some("BIG"), "asked again a day on");
        wanted.extend(["BIG".to_string(), "ASKED".to_string()]);
        assert_eq!(next_in_line(&mut wanted, by_size(), due, &failed, 2_000).as_deref(), Some("ASKED"), "a page's ask first, a resting one passed over");
    }

    fn page(consolidated: bool, quarters: &[(&str, f64)], extra: &[(&str, &[(&str, f64)])]) -> Company {
        let table = |l: &[(&str, f64)]| Table { columns: l.iter().map(|x| x.0.to_string()).collect(), rows: vec![Row { label: "Sales".into(), values: l.iter().map(|x| Some(x.1)).collect() }] };
        let mut c = Company { ticker: "X".into(), consolidated, ..Company::default() };
        c.tables.insert("quarters".into(), table(quarters));
        extra.iter().for_each(|(id, l)| { c.tables.insert(id.to_string(), table(l)); });
        c
    }

    fn sales(c: &Company, id: &str) -> Vec<(String, Option<f64>)> {
        let t = &c.tables[id];
        t.columns.iter().cloned().zip(t.rows[0].values.iter().copied()).collect()
    }

    #[test]
    fn a_quarter_pushed_off_the_page_is_kept_and_the_newest_reading_wins() {
        let old = page(true, &[("Mar 2023", 1.0), ("Jun 2023", 2.0), ("Sep 2023", 3.0)], &[("profit-loss", &[("Mar 2013", 5.0), ("Mar 2014", 6.0), ("TTM", 7.0)]), ("ratios", &[("Mar 2023", 9.0)])]);
        let new = page(true, &[("Jun 2023", 20.0), ("Sep 2023", 30.0), ("Dec 2023", 40.0)], &[("profit-loss", &[("Mar 2014", 60.0), ("Mar 2015", 61.0), ("TTM", 70.0)])]);
        let c = with_older(new, &old);
        let of = |l: &[(&str, f64)]| l.iter().map(|x| (x.0.to_string(), Some(x.1))).collect::<Vec<_>>();
        assert_eq!(sales(&c, "quarters"), of(&[("Mar 2023", 1.0), ("Jun 2023", 20.0), ("Sep 2023", 30.0), ("Dec 2023", 40.0)]));
        // The last twelve months are the new page's, and stay last.
        assert_eq!(sales(&c, "profit-loss"), of(&[("Mar 2013", 5.0), ("Mar 2014", 60.0), ("Mar 2015", 61.0), ("TTM", 70.0)]));
        // A table the page came without this time is not lost.
        assert_eq!(sales(&c, "ratios"), of(&[("Mar 2023", 9.0)]));
        // A quarter missing between goes in its place; nothing twice; read again, the same.
        let gap = with_older(page(true, &[("Mar 2023", 1.5), ("Dec 2023", 4.0)], &[]), &c);
        assert_eq!(sales(&gap, "quarters"), of(&[("Mar 2023", 1.5), ("Jun 2023", 20.0), ("Sep 2023", 30.0), ("Dec 2023", 4.0)]));
        assert_eq!(with_older(gap.clone(), &gap), gap);
    }

    #[test]
    fn lines_are_joined_by_name_and_one_that_went_keeps_its_own_periods() {
        let row = |label: &str, v: &[Option<f64>]| Row { label: label.into(), values: v.to_vec() };
        let mut t = Table { columns: vec!["Jun 2023".into(), "Sep 2023".into()], rows: vec![row("Net Profit", &[Some(2.0), None]), row("New line", &[Some(8.0), Some(9.0)])] };
        join(&mut t, &Table { columns: vec!["Mar 2023".into(), "Jun 2023".into()], rows: vec![row("Gone line", &[Some(5.0), Some(6.0)]), row("net profit", &[Some(1.0), Some(1.9)])] });
        assert_eq!(t.columns, ["Mar 2023", "Jun 2023", "Sep 2023"]);
        assert_eq!(t.rows, [row("Net Profit", &[Some(1.0), Some(2.0), None]), row("New line", &[None, Some(8.0), Some(9.0)]), row("Gone line", &[Some(5.0), None, None])]);
    }

    #[test]
    fn the_group_s_figures_and_the_company_s_own_are_never_joined() {
        let dir = std::env::temp_dir().join(format!("stonky-fin-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("X.json");
        let names = |c: &Company| c.tables["quarters"].columns.clone();
        keep(&path, page(true, &[("Mar 2023", 1.0), ("Jun 2023", 2.0)], &[])).unwrap();
        // The company's own this time: nothing of the group's in it.
        let own = keep(&path, page(false, &[("Jun 2023", 0.2), ("Sep 2023", 0.3)], &[])).unwrap();
        assert_eq!((names(&own), sales(&own, "quarters")[0].1), (vec!["Jun 2023".to_string(), "Sep 2023".into()], Some(0.2)));
        // The group's again, two quarters on: its own older ones are back, the company's are not among them.
        let group = keep(&path, page(true, &[("Sep 2023", 3.0), ("Dec 2023", 4.0)], &[])).unwrap();
        assert_eq!(sales(&group, "quarters").iter().map(|x| x.1.unwrap()).collect::<Vec<_>>(), [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(serde_json::from_slice::<Company>(&std::fs::read(&path).unwrap()).unwrap(), group);
        // And the company's own waits its turn.
        let own = keep(&path, page(false, &[("Dec 2023", 0.4)], &[])).unwrap();
        assert_eq!(names(&own), ["Jun 2023", "Sep 2023", "Dec 2023"]);
        // What is aside is no company of its own to the screens.
        assert_eq!(std::fs::read_dir(&dir).unwrap().filter(|e| e.as_ref().unwrap().path().extension().is_some_and(|e| e == "json")).count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn periods_end_where_they_should() {
        assert_eq!(period_end("Sep 2026"), Some(tradoor_core::time::days_from_civil(2026, 9, 30)));
        assert_eq!(period_end("Dec 2021"), Some(tradoor_core::time::days_from_civil(2021, 12, 31)));
        assert_eq!(period_end("TTM"), None);
        let mut c = Company::default();
        c.tables.insert("quarters".into(), Table { columns: vec!["Dec 2021".into()], rows: vec![] });
        let now = tradoor_core::time::days_from_civil(2026, 12, 13) * DAY;
        assert!(stale_quarters(&c, now), "MACPOWER's consolidated page stopped in 2021");
        c.tables.get_mut("quarters").unwrap().columns.push("Sep 2026".into());
        assert!(!stale_quarters(&c, now));
    }

    #[test]
    fn a_company_page_reads() {
        let html = r#"<ul id="top-ratios">
  <li class="flex"><span class="name"> Market Cap </span><span class="nowrap value">₹ <span class="number">42,818</span> Cr.</span></li>
  <li class="flex"><span class="name"> Stock P/E </span><span class="nowrap value"><span class="number">112</span></span></li>
</ul>
<section id="quarters"><table class="data-table"><thead><tr><th class="text"></th><th data-date-key="2023-12-31"> Dec 2023 </th><th> Mar 2024 </th></tr></thead>
<tbody><tr><td class="text"><button>Sales&nbsp;<span>+</span></button></td><td> 384 </td><td> 1,439 </td></tr>
<tr><td class="text">OPM %</td><td> 25% </td><td></td></tr></tbody></table></section>"#;
        let c = parse_page(html);
        assert_eq!(c.ratios, [("Market Cap".to_string(), "₹ 42,818 Cr.".to_string()), ("Stock P/E".to_string(), "112".to_string())]);
        let q = &c.tables["quarters"];
        assert_eq!(q.columns, ["Dec 2023", "Mar 2024"]);
        assert_eq!(q.rows[0], Row { label: "Sales".into(), values: vec![Some(384.0), Some(1439.0)] });
        assert_eq!(q.rows[1], Row { label: "OPM %".into(), values: vec![Some(25.0), None] });
    }
}




/// A company's figures the screens read (`tradoor_screens::Fundamentals`), worked out of its kept page by [`fundamentals_of`].
pub use tradoor_screens::Fundamentals;

/// A company's figures out of its page; none where it has no quarters.
pub fn fundamentals_of(c: &Company) -> Option<Fundamentals> {
    let q = c.tables.get("quarters")?;
    let line = |t: &Table, names: &[&str]| t.rows.iter().find(|r| names.iter().any(|n| r.label.eq_ignore_ascii_case(n))).map(|r| r.values.clone());
    let sales = line(q, &["Sales", "Revenue"]);
    let profit = line(q, &["Net Profit"]);
    // Periods are matched by their dates, not their places: a quarter missing from the
    // page must not make a year-ago comparison of Sep 2026 against Jun 2025.
    let ends: Vec<Option<i64>> = q.columns.iter().map(|c| period_end(c)).collect();
    let latest = ends.iter().rposition(Option::is_some);
    // The column `back` quarters before the latest (by date), or that column's year-ago one.
    let quarter = |back: usize| -> Option<usize> {
        let l = latest?;
        if back == 0 {
            return Some(l);
        }
        let end = ends[l]?;
        let want = back as i64 * 91;
        ends[..l].iter().rposition(|e| e.is_some_and(|e| (end - e - want).abs() <= 15))
    };
    let year_before = |i: usize| -> Option<usize> {
        let end = ends[i]?;
        ends[..i].iter().rposition(|e| e.is_some_and(|e| (350..=380).contains(&(end - e))))
    };
    let val = |xs: &Option<Vec<Option<f64>>>, i: Option<usize>| i.and_then(|i| xs.as_ref().and_then(|v| v.get(i).copied().flatten()));
    let at = |xs: &Option<Vec<Option<f64>>>, back: usize| val(xs, quarter(back));
    let ago = |xs: &Option<Vec<Option<f64>>>, back: usize| val(xs, quarter(back).and_then(year_before));
    let yoy = |xs: &Option<Vec<Option<f64>>>, back: usize| match (at(xs, back), ago(xs, back)) {
        (Some(now), Some(then)) if then > 0.0 => Some((now / then - 1.0) * 100.0),
        _ => None,
    };
    let ratio = |name: &str| c.ratios.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).and_then(|(_, v)| v.chars().filter(|ch| ch.is_ascii_digit() || *ch == '.' || *ch == '-').collect::<String>().parse::<f64>().ok());
    let debt_equity = c.tables.get("balance-sheet").and_then(|bs| {
        let last = |names: &[&str]| line(bs, names).and_then(|v| v.last().copied().flatten());
        let equity = last(&["Equity Capital"]).unwrap_or(0.0) + last(&["Reserves"]).unwrap_or(0.0);
        (equity > 0.0).then(|| last(&["Borrowings"]).unwrap_or(0.0) / equity)
    });
    Some(Fundamentals {
        quarter: latest.map(|l| q.columns[l].clone()).unwrap_or_default(),
        sales_yoy: yoy(&sales, 0),
        profit_yoy: yoy(&profit, 0),
        profit_yoy_prev: yoy(&profit, 1),
        profit_yoy_prev2: yoy(&profit, 2),
        profit: at(&profit, 0),
        profit_year_ago: ago(&profit, 0),
        roe: ratio("ROE"),
        roce: ratio("ROCE"),
        pe: ratio("Stock P/E"),
        debt_equity,
    })
}

/// Every kept company's fundamentals, by NSE ticker, read from `{data}/financials/`.
pub fn kept_fundamentals(data_dir: &std::path::Path) -> std::collections::HashMap<String, Fundamentals> {
    let mut out = std::collections::HashMap::new();
    for f in std::fs::read_dir(data_dir.join("financials")).into_iter().flatten().filter_map(Result::ok) {
        if f.path().extension().is_none_or(|e| e != "json") {
            continue;
        }
        let Some(c) = std::fs::read(f.path()).ok().and_then(|b| serde_json::from_slice::<Company>(&b).ok()) else { continue };
        if let Some(fun) = fundamentals_of(&c) {
            out.insert(c.ticker.clone(), fun);
        }
    }
    out
}

#[cfg(test)]
mod fundamentals_tests {
    use super::*;

    #[test]
    fn fundamentals_are_worked_out() {
        let mut c = Company { ratios: vec![("ROE".into(), "15.4 %".into()), ("ROCE".into(), "19.6 %".into()), ("Stock P/E".into(), "112".into())], ..Company::default() };
        let row = |label: &str, v: &[f64]| Row { label: label.into(), values: v.iter().map(|x| Some(*x)).collect() };
        c.tables.insert("quarters".into(), Table { columns: ["Mar 2025", "Jun 2025", "Sep 2025", "Dec 2025", "Mar 2026", "Jun 2026", "Sep 2026"].map(String::from).to_vec(), rows: vec![row("Sales", &[100., 100., 100., 100., 110., 120., 150.]), row("Net Profit", &[10., 10., 10., 10., 11., 13., 20.])] });
        c.tables.insert("balance-sheet".into(), Table { columns: vec!["Mar".into()], rows: vec![row("Equity Capital", &[10.]), row("Reserves", &[90.]), row("Borrowings", &[25.])] });
        let f = fundamentals_of(&c).unwrap();
        assert_eq!(f.quarter, "Sep 2026");
        assert_eq!(f.sales_yoy.map(|v| v.round()), Some(50.0));
        assert_eq!(f.profit_yoy.map(|v| v.round()), Some(100.0));
        assert_eq!(f.profit_yoy_prev.map(|v| v.round()), Some(30.0));
        assert_eq!(f.profit_yoy_prev2.map(|v| v.round()), Some(10.0));
        assert_eq!((f.roe, f.roce, f.pe), (Some(15.4), Some(19.6), Some(112.0)));
        assert_eq!(f.debt_equity, Some(0.25));
    }

    /// WP-2: a quarter missing from the page compares each quarter with its own year-ago
    /// quarter (by date), never the column four places back.
    #[test]
    fn growth_is_matched_by_date_when_a_quarter_is_missing() {
        let mut c = Company::default();
        let row = |label: &str, v: &[f64]| Row { label: label.into(), values: v.iter().map(|x| Some(*x)).collect() };
        // Dec 2025 is missing: position 4 back from Sep 2026 is Jun 2025.
        c.tables.insert("quarters".into(), Table { columns: ["Jun 2025", "Sep 2025", "Mar 2026", "Jun 2026", "Sep 2026"].map(String::from).to_vec(), rows: vec![row("Sales", &[50., 100., 110., 120., 150.]), row("Net Profit", &[5., 10., 12., 12., 20.])] });
        let f = fundamentals_of(&c).unwrap();
        assert_eq!(f.sales_yoy.map(|v| v.round()), Some(50.0), "Sep 2026 against Sep 2025");
        assert_eq!(f.profit_yoy.map(|v| v.round()), Some(100.0));
        assert_eq!(f.profit_year_ago, Some(10.0));
        assert_eq!(f.profit_yoy_prev.map(|v| v.round()), Some(140.0), "Jun 2026 against Jun 2025");
        assert_eq!(f.profit_yoy_prev2, None, "Mar 2026 has no Mar 2025 on the page");
        // A page with no year-ago quarter gives no growth at all.
        c.tables.get_mut("quarters").unwrap().columns = ["Jun 2025", "Dec 2025", "Mar 2026", "Jun 2026", "Sep 2026"].map(String::from).to_vec();
        let f = fundamentals_of(&c).unwrap();
        assert_eq!(f.sales_yoy, None, "Sep 2026 has no Sep 2025");
    }
}
