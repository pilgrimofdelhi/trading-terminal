//! The Winner Study module's side of the server, the owner's alone
//! (`/api/winner-study/*`: 401 signed out, 403 for any other account; nothing of
//! it is kept by a shared cache).
//!
//! - **One stock** (`GET /stock?market=`): every trend over the 30-week average
//!   since its first kept day, its setups, pocket pivots and results, worked out by
//!   the Winners study's own code (`tradoor_edgelab` plans/winners/stock.rs).
//! - **The market** (`GET /market`): breadth and 4% movers by the day.
//! - **What needs every company**, the ratings and the breadth, is worked out once
//!   a day's prices ([`Days`]), on a thread of its own at the lowest priority, and
//!   kept in `{data}/winner-study/market.json`. Until the newest is in, the day
//!   before's answers.
//! - **The list** (`GET /cases`): the winners and failures of the newest finished
//!   Winners study; none is said, not failed.
//! - **Tags and notes** (`GET`, `PUT /notes`): `{data}/winner-study/notes.json`,
//!   in the data folder and so in its backup.
//! - **Train my eye** (`/train…`): a chart whose name, dates and prices are not its
//!   own, cut off at a day. The page is given no bar, figure or word of what came
//!   after, nor which stock it is, until it has answered.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tradoor_brokers::config::write_private;
use tradoor_core::time::DAY;
use tradoor_edgelab::data::{day_str, parse_day};
use tradoor_edgelab::plans::winners::stock::{self, Days, History, MarketDay};
use tradoor_edgelab::plans::winners::{CaseRow, VERSION};
use tradoor_edgelab::{DataSource, Day, DayBar};
use tradoor_store::now_ms;

use crate::api::{ApiError, ApiResult};
use crate::brokers::owner_only;
use crate::edgelab::{EdgeLab, Sources};
use crate::trade::api::Auth;

/// The most a request's body may be.
const MAX_BODY: usize = 64 * 1024;
/// Stocks whose answer is kept for the day.
const KEPT: usize = 400;
/// Charts in a set of Train my eye.
const SET: usize = 50;
/// Weeks a chart of it can be let run on.
const MOST_WEEKS: u32 = 26;
/// How a disguised chart's name begins (`EYE_9F2C11AA_NSEI`): the bars of one are asked for by it.
pub const EYE: &str = "EYE_";

/// What is his of a stock, or of one of its trends.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    pub tags: Vec<String>,
    pub note: String,
    /// By the day a trend began.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub trends: BTreeMap<String, Note>,
}

impl Note {
    fn empty(&self) -> bool {
        self.tags.is_empty() && self.note.is_empty() && self.trends.is_empty()
    }

    /// Words kept as they are but for their length and what no text has.
    fn cleaned(tags: Vec<String>, note: &str) -> Self {
        let clean = |s: &str, most: usize, lines: bool| s.chars().filter(|c| !c.is_control() || (lines && *c == '\n')).take(most).collect::<String>().trim().to_string();
        let mut out: Vec<String> = Vec::new();
        for t in tags.iter().map(|t| clean(t, 40, false)).filter(|t| !t.is_empty()) {
            if out.len() < 20 && !out.iter().any(|o| o.eq_ignore_ascii_case(&t)) {
                out.push(t);
            }
        }
        Self { tags: out, note: clean(note, 4_000, true), trends: BTreeMap::new() }
    }
}

/// One chart answered.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Answered {
    market: String,
    setup: String,
    /// `buy`, `skip`, or none: shown without choosing.
    said: Option<String>,
    reasons: Vec<String>,
    /// Weeks it was let run on before.
    weeks: u32,
    won: bool,
    rise: f64,
    at: i64,
}

/// The set of charts he is at.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Training {
    seed: u64,
    /// The study the set is from, and its charts: a market and the day of its setup.
    run: String,
    set: Vec<(String, String)>,
    /// Of 100 cases of that study, the winners.
    mix: f64,
    done: Vec<Answered>,
    /// Weeks the one in front of him was let run on.
    weeks: u32,
}

/// A chart in disguise: what the page is given.
struct Card {
    symbol: String,
    bars: Vec<DayBar>,
    body: Value,
}

pub struct WinnerStudy {
    dir: PathBuf,
    source: Sources,
    lab: Arc<EdgeLab>,
    days: Mutex<Option<Arc<Days>>>,
    building: Arc<AtomicBool>,
    stocks: Mutex<HashMap<String, (String, Bytes)>>,
    /// Held over a change of a file, so that two do not write one's away.
    notes: Mutex<()>,
    training: Mutex<()>,
    card: Mutex<Option<Arc<Card>>>,
    cases: Mutex<Option<(String, Arc<Cases>)>>,
}

/// The newest study's list.
struct Cases {
    run: String,
    to: String,
    rows: Vec<CaseRow>,
}

fn draw(seed: u64, n: usize) -> u64 {
    let mut h = seed ^ (n as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    for _ in 0..2 {
        h ^= h >> 32;
        h = h.wrapping_mul(0xd6e8_feb8_6659_fd93);
    }
    h ^ (h >> 32)
}

/// `index:RELIANCE_NS` as the stores name it.
fn symbol_of(market: &str) -> Option<&str> {
    market.strip_prefix("index:").filter(|s| (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"_&.-".contains(&b)) && !s.starts_with(EYE))
}

impl WinnerStudy {
    pub fn open(data_dir: &Path, source: Sources, lab: Arc<EdgeLab>) -> Arc<Self> {
        Arc::new(Self { dir: data_dir.join("winner-study"), source, lab, days: Mutex::default(), building: Arc::default(), stocks: Mutex::default(), notes: Mutex::default(), training: Mutex::default(), card: Mutex::default(), cases: Mutex::default() })
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn read<T: serde::de::DeserializeOwned>(&self, name: &str) -> Option<T> {
        std::fs::read(self.path(name)).ok().and_then(|b| serde_json::from_slice(&b).ok())
    }

    /// The market's days, and whether they are the newest: else those are being worked out now. None before the first.
    pub fn market_days(self: &Arc<Self>, src: &dyn DataSource) -> (Option<Arc<Days>>, bool) {
        let stamp = src.stamp().unwrap_or_default();
        let mut held = self.days.lock().unwrap_or_else(|e| e.into_inner());
        if held.is_none() {
            *held = self.read::<Days>("market.json").filter(|d| d.version == VERSION).map(Arc::new);
        }
        let fresh = held.as_ref().is_some_and(|d| d.stamp == stamp);
        if !fresh && !self.building.swap(true, Ordering::AcqRel) {
            let me = self.clone();
            let spawned = std::thread::Builder::new().name("winner-study".into()).spawn(move || {
                crate::edgelab::lower_priority();
                let started = std::time::Instant::now();
                // A bad file must not leave it building for good.
                let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| stock::days((me.source)().as_ref(), &AtomicBool::new(false))));
                match got {
                    Ok(Ok(d)) => {
                        if let Err(e) = serde_json::to_vec(&d).map_err(std::io::Error::from).and_then(|b| write_private(&me.path("market.json"), &b)) {
                            tracing::warn!(error = %e, "winner study: the market's days could not be kept");
                        }
                        *me.days.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(d));
                        tracing::info!(secs = started.elapsed().as_secs(), "winner study: the market's days worked out");
                    }
                    Ok(Err(e)) => tracing::warn!(error = %e, "winner study: the market's days could not be worked out"),
                    Err(_) => tracing::error!("winner study: working out the market's days stopped on an internal error"),
                }
                me.building.store(false, Ordering::Release);
            });
            if spawned.is_err() {
                self.building.store(false, Ordering::Release);
            }
        }
        (held.clone(), fresh)
    }

    fn history(&self, src: &dyn DataSource, days: &Days, symbol: &str, until: Option<Day>) -> Option<History> {
        let info = src.one(symbol);
        stock::history(src, days, symbol, info.as_ref(), self.lab.defaults().fundamentals_lag_days, until)
    }

    /// A stock's answer; `Err(None)`: the market's days are not in yet.
    /// `until`: as it stood on that day, for a chart in a replay; those are not kept.
    fn stock(self: &Arc<Self>, symbol: &str, until: Option<Day>) -> Result<Bytes, Option<ApiError>> {
        let src = (self.source)();
        let (Some(days), fresh) = self.market_days(src.as_ref()) else { return Err(None) };
        let key = format!("{}|{fresh}", days.stamp);
        if let Some((_, b)) = self.stocks.lock().unwrap_or_else(|e| e.into_inner()).get(symbol).filter(|k| k.0 == key && until.is_none()) {
            return Ok(b.clone());
        }
        let h = self.history(src.as_ref(), &days, symbol, until).ok_or_else(|| Some(ApiError::not_found("no daily prices of this stock are kept")))?;
        let mut v = serde_json::to_value(&h).map_err(|e| Some(ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())))?;
        v["fresh"] = json!(fresh);
        let body = Bytes::from(v.to_string());
        if until.is_some() {
            return Ok(body);
        }
        let mut kept = self.stocks.lock().unwrap_or_else(|e| e.into_inner());
        if kept.len() >= KEPT {
            kept.clear();
        }
        kept.insert(symbol.to_string(), (key, body.clone()));
        Ok(body)
    }

    /// The newest finished Winners study's cases, read once a run.
    fn cases(&self) -> Option<Arc<Cases>> {
        let id = self.lab.newest_winners()?;
        let mut held = self.cases.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, c)) = held.as_ref().filter(|h| h.0 == id) {
            return Some(c.clone());
        }
        let w = self.lab.winners_of(&id)?;
        let c = Arc::new(Cases { run: id.clone(), to: w.to, rows: w.cases });
        *held = Some((id, c.clone()));
        Some(c)
    }

    fn list(&self) -> Value {
        let Some(c) = self.cases() else { return json!({ "run": null, "cases": [] }) };
        let rows: Vec<Value> = c
            .rows
            .iter()
            .filter(|r| r.market.is_some())
            .map(|r| json!({ "symbol": r.symbol, "market": r.market, "sector": r.sector, "setups": r.setups, "start": r.start, "setup": r.setup, "outcome": r.outcome, "rise": r.rise }))
            .collect();
        // One that no longer trades has no chart to study.
        json!({ "run": c.run, "to": c.to, "gone": c.rows.len() - rows.len(), "cases": rows })
    }

    // -------------------------------------------------------------- his notes

    fn all_notes(&self) -> Result<BTreeMap<String, Note>, ApiError> {
        match std::fs::read(self.path("notes.json")) {
            // Never written over by an empty one where it cannot be read.
            Ok(b) => serde_json::from_slice(&b).map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "your notes could not be read: the file notes.json is damaged and was left as it is".into())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(e) => Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR, format!("your notes could not be read: {e}"))),
        }
    }

    /// A stock's notes, and every tag used, the most used first.
    fn notes_of(&self, symbol: &str) -> Result<Value, ApiError> {
        let all = self.all_notes()?;
        let mut used: HashMap<&str, usize> = HashMap::new();
        all.values().flat_map(|n| n.tags.iter().chain(n.trends.values().flat_map(|t| &t.tags))).for_each(|t| *used.entry(t).or_default() += 1);
        let mut used: Vec<(&str, usize)> = used.into_iter().collect();
        used.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        Ok(json!({ "note": all.get(symbol).cloned().unwrap_or_default(), "tags": used.iter().take(60).map(|t| t.0).collect::<Vec<_>>() }))
    }

    fn put_note(&self, symbol: &str, trend: Option<&str>, tags: Vec<String>, note: &str) -> Result<Value, ApiError> {
        let _held = self.notes.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = self.all_notes()?;
        let of = all.entry(symbol.to_string()).or_default();
        let new = Note::cleaned(tags, note);
        match trend {
            Some(t) if new.empty() => { of.trends.remove(t); }
            Some(t) => { of.trends.insert(t.to_string(), new); }
            None => (of.tags, of.note) = (new.tags, new.note),
        }
        all.retain(|_, n| !n.empty());
        write_private(&self.path("notes.json"), &serde_json::to_vec_pretty(&all).unwrap_or_default()).map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, format!("not saved: {e}")))?;
        drop(all);
        self.notes_of(symbol)
    }

    // -------------------------------------------------------------- train my eye

    fn save(&self, t: &Training) -> Result<(), ApiError> {
        write_private(&self.path("training.json"), &serde_json::to_vec(t).unwrap_or_default()).map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, format!("not saved: {e}")))
    }

    /// The set he is at, a new one drawn where there is none or `anew`: winners and failures of the newest study as they
    /// come, in an order of chance.
    fn set(&self, anew: bool) -> Result<Option<Training>, ApiError> {
        if let Some(t) = self.read::<Training>("training.json").filter(|t| !anew && !t.set.is_empty()) {
            return Ok(Some(t));
        }
        let Some(c) = self.cases() else { return Ok(None) };
        let of: Vec<&CaseRow> = c.rows.iter().filter(|r| r.market.is_some() && matches!(r.outcome.as_str(), "winner" | "failure")).collect();
        if of.is_empty() {
            return Ok(None);
        }
        let mut b = [0u8; 8];
        getrandom::fill(&mut b).expect("the system's randomness");
        let seed = u64::from_le_bytes(b) | 1;
        let mut order: Vec<(u64, usize)> = (0..of.len()).map(|i| (draw(seed, i), i)).collect();
        order.sort_unstable();
        let won = of.iter().filter(|r| r.outcome == "winner").count();
        let t = Training { seed, run: c.run.clone(), set: order.iter().take(SET).map(|(_, i)| (of[*i].market.clone().unwrap_or_default(), of[*i].setup.clone())).collect(), mix: won as f64 / of.len() as f64 * 100.0, done: Vec::new(), weeks: 0 };
        self.save(&t)?;
        Ok(Some(t))
    }

    fn score(t: &Training) -> Value {
        let of = |said: &str, won: bool| t.done.iter().filter(|a| a.said.as_deref() == Some(said) && (!won || a.won)).count();
        json!({ "done": t.done.iter().filter(|a| a.said.is_some()).count(), "buys": of("buy", false), "buysWon": of("buy", true), "skips": of("skip", false), "skipsWon": of("skip", true), "shown": t.done.iter().filter(|a| a.said.is_none()).count(), "of": t.set.len(), "mix": t.mix.round() })
    }

    /// The false name of the chart in front of him: another for each, and each week it is let run on.
    fn eye_name(t: &Training) -> String {
        format!("{EYE}{:08X}_NSEI", draw(t.seed ^ 0x5eed, t.done.len() * 64 + t.weeks as usize) as u32)
    }

    /// The chart in front of him, in disguise. `Ok(None)`: no study to draw from; `Err(None)`: the market's days not in yet.
    fn card(self: &Arc<Self>) -> Result<Option<Arc<Card>>, Option<ApiError>> {
        let _held = self.training.lock().unwrap_or_else(|e| e.into_inner());
        let Some(mut t) = self.set(false).map_err(Some)? else { return Ok(None) };
        let n = t.done.len();
        if let Some(c) = self.card.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|c| c.symbol == Self::eye_name(&t) && n < t.set.len()) {
            return Ok(Some(c.clone()));
        }
        // One whose prices are no longer kept (it left, or has another ticker) is passed over: the next takes its place.
        let src = (self.source)();
        let listed = src.stocks();
        let gone = |market: &str| !listed.is_empty() && !listed.iter().any(|s| s.symbol == market) && src.daily(market).is_empty();
        let before = t.set.len();
        while t.set.get(n).is_some_and(|(market, _)| gone(market)) {
            t.set.remove(n);
            t.weeks = 0;
        }
        if t.set.len() < before {
            self.save(&t).map_err(Some)?;
        }
        let symbol = Self::eye_name(&t);
        let card = match t.set.get(n) {
            None => Card { symbol: String::new(), bars: Vec::new(), body: json!({ "over": true, "score": Self::score(&t) }) },
            Some((market, setup)) => {
                let (Some(days), _) = self.market_days(src.as_ref()) else { return Err(None) };
                let until = parse_day(setup).ok_or(Some(ApiError::not_found("this chart cannot be read")))? + 7 * Day::from(t.weeks);
                let h = self.history(src.as_ref(), &days, market, Some(until)).ok_or_else(|| Some(ApiError::not_found("this chart's prices are no longer kept")))?;
                let bars: Vec<DayBar> = src.daily(market).into_iter().filter(|b| b.day <= until && b.close > 0.0).collect();
                // Whole weeks back, 20 to 40 years, so that weekdays stay; the setup's close as 100, its volume as a million.
                let shift = 7 * (1_040 + (draw(t.seed ^ 0xda7e, n) % 1_040) as Day);
                let (at, volume) = bars.iter().rev().find(|b| Some(b.day) <= parse_day(setup)).map_or((1.0, 1.0), |b| (b.close, b.volume.max(1.0)));
                let masked: Vec<DayBar> = bars.iter().map(|b| { let p = |v: f64| (v / at * 10_000.0).round() / 100.0; DayBar { day: b.day - shift, open: p(b.open), high: p(b.high), low: p(b.low), close: p(b.close), volume: (b.volume / volume * 1e6).round() } }).collect();
                let market_days = disguised_market(days.sessions(Some(until)), shift);
                Card { symbol: symbol.clone(), bars: masked, body: json!({ "over": false, "symbol": symbol, "n": n + 1, "weeks": t.weeks, "more": t.weeks < MOST_WEEKS, "setup": day_str(parse_day(setup).unwrap_or(0) - shift), "history": disguised(h, shift, 100.0 / at, 1e6 / volume), "market": market_days, "score": Self::score(&t) }) }
            }
        };
        let card = Arc::new(card);
        *self.card.lock().unwrap_or_else(|e| e.into_inner()) = Some(card.clone());
        Ok(Some(card))
    }

    /// `[time, open, high, low, close, volume]` of the chart in front of him, by its false name: no other's, and none after its day.
    pub fn eye_bars(self: &Arc<Self>, symbol: &str, interval: &str, start: Option<i64>, end: Option<i64>, limit: usize) -> Option<Value> {
        let card = self.card().ok()??;
        if card.symbol != symbol {
            return None;
        }
        let mut rows: Vec<[f64; 6]> = Vec::new();
        let mut of = i64::MIN;
        for b in &card.bars {
            // A week's bar opens on its Monday.
            let open = match interval { "1d" => b.day, "1w" => (b.day + 3).div_euclid(7) * 7 - 3, _ => return Some(json!([])) };
            if open == of && let Some(r) = rows.last_mut() {
                *r = [r[0], r[1], r[2].max(b.high), r[3].min(b.low), b.close, r[5] + b.volume];
            } else {
                rows.push([(open * DAY) as f64, b.open, b.high, b.low, b.close, b.volume]);
                of = open;
            }
        }
        rows.retain(|r| start.is_none_or(|s| r[0] >= s as f64) && end.is_none_or(|e| r[0] <= e as f64));
        // The newest of the range, or the first of one with only a beginning.
        let keep = limit.min(rows.len());
        let rows = if start.is_some() && end.is_none() { &rows[..keep] } else { &rows[rows.len() - keep..] };
        Some(json!(rows))
    }

    fn more(self: &Arc<Self>) -> Result<(), ApiError> {
        let _held = self.training.lock().unwrap_or_else(|e| e.into_inner());
        let mut t = self.set(false)?.ok_or_else(|| ApiError::not_found("no set to train on"))?;
        if t.weeks >= MOST_WEEKS {
            return Err(ApiError(StatusCode::CONFLICT, "half a year is as far as a chart goes on: choose, or see it all".into()));
        }
        t.weeks += 1;
        self.save(&t)
    }

    /// His answer kept, and what it was.
    /// `symbol`: the false name of the chart he saw, so that one left open in another tab is not taken for this one.
    fn answer(self: &Arc<Self>, symbol: &str, said: Option<String>, reasons: Vec<String>) -> Result<Value, ApiError> {
        let _held = self.training.lock().unwrap_or_else(|e| e.into_inner());
        let mut t = self.set(false)?.ok_or_else(|| ApiError::not_found("no set to train on"))?;
        let (market, setup) = t.set.get(t.done.len()).cloned().ok_or_else(|| ApiError::not_found("this set is over: begin a new one"))?;
        if symbol != Self::eye_name(&t) {
            return Err(ApiError(StatusCode::CONFLICT, "another chart is up by now, from another tab perhaps: nothing was counted".into()));
        }
        // The study's own answer; from its file where a newer study has come since.
        let row = |rows: &[CaseRow]| rows.iter().find(|c| c.market.as_ref() == Some(&market) && c.setup == setup).cloned();
        let case = self.cases().and_then(|c| row(&c.rows)).or_else(|| row(&self.lab.winners_of(&t.run)?.cases)).ok_or_else(|| ApiError::not_found("the study this chart is from is gone: begin a new set"))?;
        t.done.push(Answered { market: market.clone(), setup: setup.clone(), said, reasons: Note::cleaned(reasons, "").tags, weeks: t.weeks, won: case.outcome == "winner", rise: case.rise, at: now_ms() });
        t.weeks = 0;
        self.save(&t)?;
        Ok(json!({ "market": format!("index:{market}"), "case": case, "answer": t.done.last(), "score": Self::score(&t), "over": t.done.len() >= t.set.len() }))
    }
}

fn moved(day: &str, shift: Day) -> String {
    parse_day(day).map_or_else(String::new, |d| day_str(d - shift))
}

fn disguised_market(mut days: Vec<MarketDay>, shift: Day) -> Vec<MarketDay> {
    days.iter_mut().for_each(|d| d.0 = moved(&d.0, shift));
    days
}

/// Without what says which stock and when it was: no name, no sector, other dates, prices and volumes of 100 and a million.
/// A case's row is what became of it, and is not there.
fn disguised(mut h: History, shift: Day, price: f64, volume: f64) -> History {
    let day = |d: &mut String| *d = moved(d, shift);
    (h.symbol, h.sector, h.industry) = (String::new(), None, None);
    [&mut h.from, &mut h.to].into_iter().for_each(day);
    let two = |v: f64| (v * price * 100.0).round() / 100.0;
    for w in &mut h.weeks {
        day(&mut w.day);
        w.price = w.price.map(two);
        w.average = w.average.map(two);
        w.volume = (w.volume * volume).round();
    }
    for t in &mut h.trends {
        [&mut t.start, &mut t.top].into_iter().chain(t.end.as_mut()).chain(t.setup.as_mut().map(|s| &mut s.day)).for_each(day);
        t.case = None;
    }
    h.pivots.iter_mut().chain(&mut h.torn).for_each(day);
    for g in h.quarters.iter_mut().chain(&mut h.years) {
        day(&mut g.day);
        // Which quarter it was would name the year.
        g.end = String::new();
    }
    h
}

// ------------------------------------------------------------------ the API

#[derive(Clone)]
pub struct WinnerStudyApi {
    pub study: Arc<WinnerStudy>,
    pub auth: Auth,
}

pub fn router<S>(api: WinnerStudyApi) -> Router<S> {
    Router::new()
        .route("/stock", get(stock_get))
        .route("/market", get(market_get))
        .route("/cases", get(cases_get))
        .route("/notes", get(notes_get).put(notes_put))
        .route("/train", get(train_get))
        .route("/train/more", post(train_more))
        .route("/train/answer", post(train_answer))
        .route("/train/new", post(train_new))
        .layer(axum::extract::DefaultBodyLimit::max(MAX_BODY))
        .with_state(api)
}

async fn owner(api: &WinnerStudyApi, headers: HeaderMap) -> ApiResult<()> {
    let (caller, account) = (api.auth)(headers).await;
    owner_only(caller, account.as_deref(), "use the Winner Study").map(|_| ())
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> ApiResult<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

/// To the owner's browser alone; `age` seconds it may keep it.
fn private(status: StatusCode, age: u32, body: impl Into<Bytes>) -> Response {
    let kept = if age > 0 { format!("private, max-age={age}") } else { "private, no-store".to_string() };
    (status, [(header::CONTENT_TYPE, "application/json".to_string()), (header::CACHE_CONTROL, kept), (header::VARY, "x-tradoor-session".to_string())], body.into()).into_response()
}

/// The market's days are being worked out for the first time: asked again in a while.
fn waiting() -> Response {
    private(StatusCode::ACCEPTED, 0, json!({ "building": true }).to_string())
}

#[derive(Deserialize)]
struct Ask {
    market: String,
    until: Option<String>,
}

async fn stock_get(State(api): State<WinnerStudyApi>, headers: HeaderMap, Query(ask): Query<Ask>) -> ApiResult<Response> {
    owner(&api, headers).await?;
    let symbol = symbol_of(&ask.market).ok_or_else(|| ApiError::bad_request("the Winner Study reads Indian stocks"))?.to_string();
    let until = ask.until.as_deref().map(|d| parse_day(d).ok_or_else(|| ApiError::bad_request("until is a day, 2024-05-31"))).transpose()?;
    let study = api.study.clone();
    match blocking(move || study.stock(&symbol, until)).await? {
        Ok(b) => Ok(private(StatusCode::OK, 60, b)),
        Err(None) => Ok(waiting()),
        Err(Some(e)) => Err(e),
    }
}

async fn market_get(State(api): State<WinnerStudyApi>, headers: HeaderMap) -> ApiResult<Response> {
    owner(&api, headers).await?;
    let study = api.study.clone();
    let got = blocking(move || study.market_days((study.source)().as_ref()).0.map(|d| json!({ "days": d.sessions(None) }).to_string())).await?;
    Ok(got.map_or_else(waiting, |b| private(StatusCode::OK, 60, b)))
}

async fn cases_get(State(api): State<WinnerStudyApi>, headers: HeaderMap) -> ApiResult<Response> {
    owner(&api, headers).await?;
    let study = api.study.clone();
    Ok(private(StatusCode::OK, 0, blocking(move || study.list()).await?.to_string()))
}

async fn notes_get(State(api): State<WinnerStudyApi>, headers: HeaderMap, Query(ask): Query<Ask>) -> ApiResult<Response> {
    owner(&api, headers).await?;
    let symbol = symbol_of(&ask.market).ok_or_else(|| ApiError::bad_request("no such stock"))?.to_string();
    let study = api.study.clone();
    Ok(private(StatusCode::OK, 0, blocking(move || study.notes_of(&symbol)).await??.to_string()))
}

#[derive(Deserialize)]
struct Written {
    market: String,
    /// The day the trend began; none: of the stock.
    trend: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    note: String,
}

async fn notes_put(State(api): State<WinnerStudyApi>, headers: HeaderMap, Json(w): Json<Written>) -> ApiResult<Response> {
    owner(&api, headers).await?;
    let symbol = symbol_of(&w.market).ok_or_else(|| ApiError::bad_request("no such stock"))?.to_string();
    if w.trend.as_deref().is_some_and(|t| parse_day(t).is_none()) {
        return Err(ApiError::bad_request("a trend is named by the day it began"));
    }
    let study = api.study.clone();
    Ok(private(StatusCode::OK, 0, blocking(move || study.put_note(&symbol, w.trend.as_deref(), w.tags, &w.note)).await??.to_string()))
}

async fn card_of(api: &WinnerStudyApi) -> ApiResult<Response> {
    let study = api.study.clone();
    match blocking(move || study.card()).await? {
        Ok(Some(c)) => Ok(private(StatusCode::OK, 0, c.body.to_string())),
        Ok(None) => Ok(private(StatusCode::OK, 0, json!({ "none": true }).to_string())),
        Err(None) => Ok(waiting()),
        Err(Some(e)) => Err(e),
    }
}

async fn train_get(State(api): State<WinnerStudyApi>, headers: HeaderMap) -> ApiResult<Response> {
    owner(&api, headers).await?;
    card_of(&api).await
}

async fn train_more(State(api): State<WinnerStudyApi>, headers: HeaderMap) -> ApiResult<Response> {
    owner(&api, headers).await?;
    let study = api.study.clone();
    blocking(move || study.more()).await??;
    card_of(&api).await
}

#[derive(Deserialize)]
struct Said {
    symbol: String,
    said: Option<String>,
    #[serde(default)]
    reasons: Vec<String>,
}

async fn train_answer(State(api): State<WinnerStudyApi>, headers: HeaderMap, Json(s): Json<Said>) -> ApiResult<Response> {
    owner(&api, headers).await?;
    if s.said.as_deref().is_some_and(|s| !matches!(s, "buy" | "skip")) {
        return Err(ApiError::bad_request("buy, skip, or nothing"));
    }
    let study = api.study.clone();
    Ok(private(StatusCode::OK, 0, blocking(move || study.answer(&s.symbol, s.said, s.reasons)).await??.to_string()))
}

async fn train_new(State(api): State<WinnerStudyApi>, headers: HeaderMap) -> ApiResult<Response> {
    owner(&api, headers).await?;
    let study = api.study.clone();
    blocking(move || study.set(true).map(|_| ())).await??;
    card_of(&api).await
}

#[cfg(test)]
mod tests;
