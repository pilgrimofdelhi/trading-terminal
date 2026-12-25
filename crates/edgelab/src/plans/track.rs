//! Paper tracking: the owner's main setup followed forward, on days that had
//! not come when it was begun (Edge Lab → Tracking; docs/edgelab/tracking.md).
//! No order, no broker: a sum on paper.
//!
//! **The rules** are [`super::setups`]'s, called from there and not written
//! again: the main setup bought at the next open; sold after a close 15% under
//! the price paid, then after one 20% under the highest close since; 1% of the
//! account risked, ten positions at most, the order of a day's signals by a
//! number made of the stock's name and the day.
//!
//! **Beside it**, with the same money on the same days: his own plan with a 5%
//! stop from the same signals; [`LISTS`] lists of as many stocks drawn by
//! chance, each evening, from the same strong stocks, sold as the main one; and
//! NIFTY 50 and 500.
//!
//! **Forward only.** Each session gives one [`DayRecord`], worked out after its
//! close from prices up to it and written once ([`catch_up`]'s `keep`). What a
//! track holds is what its records add up to ([`State::apply`]) and nothing
//! else. A stock followed keeps the bars as they were on their evenings: a bar
//! the exchange corrects later is told and not taken; bars scaled by a split
//! scale what is held with them.
//!
//! **The question** is asked of every signal, bought whether or not the account
//! had a place, against the trades of the first [`BESIDE`] lists seen the same
//! evenings; once, when the time named at the start is over ([`Need`]).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use super::account::{self, Lot};
use super::entries;
use super::mine::{self, From, Mine, Out, Sold as Followed, Why};
use super::setups::{self, SetupsResult, TRAIL};
use super::trade::{self, Path};
use super::*;
use crate::building::LEAST as LEAST_CASES;
use crate::data::parse_day;

/// The rules' own: a track of another version is read and not gone on with.
pub const VERSION: u32 = 1;
pub const CAPITAL: f64 = 1_000_000.0;
/// Percent of the account risked a position.
pub const RISK: f64 = 1.0;
/// His own plan's stop.
pub const OWN_STOP: f64 = 5.0;
pub const LISTS: usize = 50;
/// Lists whose every trade is followed, a place in their account or not.
pub const BESIDE: usize = 5;
/// The days kept before a buy: the averages and the slippage are read from them.
const BEFORE: usize = 60;
/// The books: the main one, his own plan's, the lists'.
const MAIN: usize = 0;
const OWN: usize = 1;
/// A difference worth finding, points for each year in the market.
pub const WORTH: f64 = 10.0;
/// Found with 95 in 100 sure, 8 times in 10.
const SURE: f64 = 2.8;
/// Months without a study's spread to work them out from.
const UNKNOWN: u32 = 36;

fn own_plan() -> Mine {
    Mine { stop: OWN_STOP, touch: true, from: From::Buy }
}

// ------------------------------------------------------------------ the rules and how long

/// How long a track runs before it says anything, named when it begins.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Need {
    pub months: u32,
    /// Signals bought and sold again.
    pub trades: usize,
    /// The difference it could then tell from chance, 8 times in 10, points for each year in the market.
    pub sees: Option<f64>,
    /// How far the study's own difference may be off (one standard error), over how many years and trades; none without a study.
    pub spread: Option<f64>,
    pub years: Option<f64>,
    pub studied: Option<usize>,
}

impl Need {
    /// From the study's main setup, bought at the next open and sold as here: its error shrinks with the square root of the
    /// time. Never shorter than the test itself asks: five stretches as long as a trade, and a year.
    pub fn of(study: Option<&SetupsResult>) -> Self {
        let unknown = Self { months: UNKNOWN, trades: 100, sees: None, spread: None, years: None, studied: None };
        let Some(s) = study else { return unknown };
        let Some((r, ci)) = s.rows.iter().find(|r| r.setup == "main" && r.trigger == "inside" && r.exit == "trail").and_then(|r| Some((r, r.against_random.ci90?))) else { return unknown };
        let (Some(from), Some(to)) = (parse_day(&s.from), parse_day(&s.to)) else { return unknown };
        let years = (to - from) as f64 / 365.25 * (1.0 - WARMUP as f64 / s.sessions.max(WARMUP + 1) as f64);
        let spread = (ci[1] - ci[0]) / 2.0 / 1.645;
        let held = r.days / 30.4;
        let block = held.round().clamp(3.0, 12.0);
        let months = (12.0 * years * (SURE * spread / WORTH).powi(2)).max(STRETCHES as f64 * block).max(12.0).ceil();
        let rate = r.trades as f64 / (years * 12.0);
        Self {
            months: months as u32,
            trades: ((rate * (months - held).max(0.0)) as usize).max(LEAST_CASES),
            sees: Some(SURE * spread * (years * 12.0 / months).sqrt()),
            spread: Some(spread),
            years: Some(years),
            studied: Some(r.trades),
        }
    }
}

/// What a track was begun with; never changed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rules {
    pub version: u32,
    pub id: String,
    pub started_at: i64,
    /// The first day whose close may give a signal.
    pub from: String,
    pub capital: f64,
    pub charges: ChargesModel,
    pub need: Need,
}

// ------------------------------------------------------------------ what is written of a day

/// A trade by its stock, the day it was bought and which way it is sold.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Key {
    pub stock: String,
    pub day: String,
    pub own: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bought {
    #[serde(flatten)]
    pub key: Key,
    pub seen: String,
    pub paid: f64,
    /// A signal of the main setup, and the lists that drew it.
    pub main: bool,
    pub lists: Vec<u8>,
}

/// What an ended trade came to, percent; over NIFTY 50; calendar days.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Came {
    pub ret: f64,
    pub over: f64,
    pub days: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sale {
    #[serde(flatten)]
    pub key: Key,
    pub on: String,
    pub price: f64,
    /// `stop`, `trail`, `average`, `target`, `cap`, `gone` or `torn`.
    pub why: String,
    /// The last of it, with what the trade came to.
    pub came: Option<Came>,
}

/// One thing an account did: units over 0 bought, under 0 sold, for a plan of ₹1.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Op {
    pub stock: String,
    pub bought: String,
    pub units: f64,
    pub price: f64,
    pub charge: f64,
    /// ₹ the position was given; of a buy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BookDay {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ops: Vec<Op>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passed: Vec<String>,
    pub equity: f64,
}

/// Something to know that changed nothing written before.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Note {
    /// `revised`, `scaled`, `renamed`, `torn`, `gone` or `lapsed`.
    pub kind: String,
    pub stock: String,
    /// The day it is about, and a figure: percent, or a factor.
    pub day: String,
    pub figure: Option<f64>,
    pub to: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DayRecord {
    pub version: u32,
    /// The session, whose price files it was worked out from.
    pub day: String,
    pub written_at: i64,
    /// Written after the next session had begun: the computer was off.
    pub late: bool,
    pub nifty: [Option<f64>; 2],
    pub renamed: Vec<(String, String)>,
    /// What a stock's older prices were scaled by.
    pub scaled: Vec<(String, f64)>,
    /// New bars of the stocks followed; of one new here, those before its buy too.
    pub bars: BTreeMap<String, Vec<DayBar>>,
    pub bought: Vec<Bought>,
    pub sold: Vec<Sale>,
    pub books: Vec<BookDay>,
    /// At this close: the main setup's signals, and what the lists drew.
    pub seen: Vec<String>,
    pub drawn: Vec<(String, Vec<u8>)>,
    /// Waiting ones done with, not bought: stock and the day seen.
    pub dropped: Vec<(String, String)>,
    pub notes: Vec<Note>,
    /// Said once, when the time is over.
    pub verdict: Option<Gap>,
}

// ------------------------------------------------------------------ what the days add up to

#[derive(Clone, Debug, Default, PartialEq)]
struct Trade {
    seen: String,
    paid: f64,
    main: bool,
    lists: Vec<u8>,
    /// Sales written so far.
    sales: usize,
}

#[derive(Clone, Debug, PartialEq)]
struct Ended {
    key: Key,
    trade: Trade,
    sale: Sale,
}

#[derive(Clone, Debug, PartialEq)]
struct Waiting {
    stock: String,
    seen: String,
    main: bool,
    lists: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Book {
    cash: f64,
    held: BTreeMap<String, (String, Lot)>,
    /// Bought and sold again, by the trade.
    done: Vec<(Key, f64)>,
    passed: usize,
}

impl Book {
    fn apply(&mut self, op: &Op, own: bool) {
        if op.units > 0.0 {
            let mut lot = Lot { plan: op.plan.unwrap_or(0.0), ..Lot::default() };
            lot.buy(op.units, op.price, &mut self.cash, |_| op.charge);
            self.held.insert(op.stock.clone(), (op.bought.clone(), lot));
        } else if let Some((_, lot)) = self.held.get_mut(&op.stock) {
            self.cash += lot.sell(op.units, op.price, |_| op.charge).0;
            if lot.sold() {
                self.done.push((Key { stock: op.stock.clone(), day: op.bought.clone(), own }, lot.got - lot.cost));
                self.held.remove(&op.stock);
            }
        }
    }

    fn worth(&self, close: impl Fn(&str) -> f64) -> f64 {
        self.cash + self.held.iter().map(|(s, (_, l))| l.units * close(s)).sum::<f64>()
    }
}

/// An evening's worth of every line.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub day: String,
    pub main: f64,
    pub own: f64,
    /// The lists' 5th, middle and 95th of 100.
    pub lists: [f64; 3],
    pub nifty50: Option<f64>,
    pub nifty500: Option<f64>,
    pub late: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub day: Option<Day>,
    capital: f64,
    bars: BTreeMap<String, Vec<DayBar>>,
    trades: BTreeMap<Key, Trade>,
    waiting: Vec<Waiting>,
    books: Vec<Book>,
    ended: Vec<Ended>,
    signals: usize,
    lines: Vec<Line>,
    base: [Option<f64>; 2],
    notes: Vec<Note>,
    told: BTreeSet<(String, String)>,
    verdict: Option<Gap>,
}

impl State {
    pub fn new(rules: &Rules) -> Self {
        Self { capital: rules.capital, books: vec![Book { cash: rules.capital, ..Book::default() }; 2 + LISTS], ..Self::default() }
    }

    /// The state after all of these.
    pub fn of<'a>(rules: &Rules, days: impl Iterator<Item = &'a DayRecord>) -> Self {
        let mut s = Self::new(rules);
        days.for_each(|d| s.apply(d));
        s
    }

    fn rename(&mut self, from: &str, to: &str) {
        if let Some(b) = self.bars.remove(from) {
            self.bars.insert(to.into(), b);
        }
        let at: Vec<Key> = self.trades.keys().filter(|k| k.stock == from).cloned().collect();
        for k in at {
            if let Some(t) = self.trades.remove(&k) {
                self.trades.insert(Key { stock: to.into(), ..k }, t);
            }
        }
        for b in &mut self.books {
            if let Some(l) = b.held.remove(from) {
                b.held.insert(to.into(), l);
            }
        }
        self.waiting.iter_mut().filter(|w| w.stock == from).for_each(|w| w.stock = to.into());
    }

    fn scale(&mut self, stock: &str, f: f64) {
        for b in self.bars.get_mut(stock).into_iter().flatten() {
            (b.open, b.high, b.low, b.close, b.volume) = (b.open * f, b.high * f, b.low * f, b.close * f, b.volume / f);
        }
        self.trades.iter_mut().filter(|(k, _)| k.stock == stock).for_each(|(_, t)| t.paid *= f);
        for (_, lot) in self.books.iter_mut().filter_map(|b| b.held.get_mut(stock)) {
            (lot.units, lot.whole) = (lot.units / f, lot.whole / f);
        }
    }

    fn close(&self, stock: &str) -> f64 {
        self.bars.get(stock).and_then(|b| b.last()).map_or(0.0, |b| b.close)
    }

    /// A day as it was written.
    pub fn apply(&mut self, d: &DayRecord) {
        d.renamed.iter().for_each(|(a, b)| self.rename(a, b));
        d.scaled.iter().for_each(|(s, f)| self.scale(s, *f));
        for (s, b) in &d.bars {
            self.bars.entry(s.clone()).or_default().extend(b);
        }
        for b in &d.bought {
            self.trades.insert(b.key.clone(), Trade { seen: b.seen.clone(), paid: b.paid, main: b.main, lists: b.lists.clone(), sales: 0 });
            self.waiting.retain(|w| w.stock != b.key.stock);
        }
        for s in &d.sold {
            if s.came.is_none() {
                if let Some(t) = self.trades.get_mut(&s.key) {
                    t.sales += 1;
                }
            } else if let Some(trade) = self.trades.remove(&s.key) {
                self.ended.push(Ended { key: s.key.clone(), trade, sale: s.clone() });
            }
        }
        for (k, (book, b)) in self.books.iter_mut().zip(&d.books).enumerate() {
            b.ops.iter().for_each(|op| book.apply(op, k == OWN));
            book.passed += b.passed.len();
        }
        let followed: BTreeSet<&str> = self.trades.keys().map(|k| k.stock.as_str()).collect();
        self.bars.retain(|s, _| followed.contains(s.as_str()));
        self.waiting.retain(|w| !d.dropped.iter().any(|(s, day)| w.stock == *s && w.seen == *day));
        self.signals += d.seen.len();
        for (stock, lists) in d.seen.iter().map(|s| (s, &[][..])).chain(d.drawn.iter().map(|(s, l)| (s, &l[..]))) {
            let main = d.seen.contains(stock);
            match self.waiting.iter_mut().find(|w| w.stock == *stock) {
                // Waiting already, for a day it can be bought on: the same buy.
                Some(w) => {
                    w.main |= main;
                    lists.iter().filter(|l| !w.lists.contains(l)).copied().collect::<Vec<_>>().into_iter().for_each(|l| w.lists.push(l));
                }
                None => self.waiting.push(Waiting { stock: stock.clone(), seen: d.day.clone(), main, lists: lists.to_vec() }),
            }
        }
        let mut lists: Vec<f64> = d.books.iter().skip(2).map(|b| b.equity).collect();
        lists.sort_by(f64::total_cmp);
        let at = |q: f64| lists.get((lists.len().saturating_sub(1) as f64 * q).round() as usize).copied().unwrap_or(self.capital);
        let lists = [0.05, 0.5, 0.95].map(at);
        self.base = [0, 1].map(|i| self.base[i].or(d.nifty[i]));
        let index = [0, 1].map(|i| Some(d.nifty[i]? / self.base[i]? * self.capital));
        self.lines.push(Line { day: d.day.clone(), main: d.books[MAIN].equity, own: d.books[OWN].equity, lists, nifty50: index[0], nifty500: index[1], late: d.late });
        self.told.extend(d.notes.iter().filter(|n| n.kind == "revised").map(|n| (n.stock.clone(), n.day.clone())));
        self.notes.extend(d.notes.iter().cloned());
        self.verdict = self.verdict.take().or_else(|| d.verdict.clone());
        self.day = parse_day(&d.day);
    }

    /// The main signals' trades beside the first lists' of the same evenings: each one's over NIFTY and days, and theirs.
    /// An open trade's as valued at the last close.
    fn cases(&self, market: &Calendar, model: &ChargesModel) -> Vec<Case> {
        let ended = self.ended.iter().filter(|e| !e.key.own && e.sale.why != "torn").filter_map(|e| Some((&e.trade, e.sale.came?)));
        let all: Vec<(&Trade, Came)> = ended.chain(self.valued(market, model)).collect();
        let mut beside: HashMap<&str, [f64; 3]> = HashMap::new();
        for (t, c) in &all {
            // As often as it was drawn.
            let n = t.lists.iter().filter(|l| (**l as usize) < BESIDE).count() as f64;
            let e = beside.entry(t.seen.as_str()).or_default();
            *e = [e[0] + n * c.over, e[1] + n * c.days.max(1.0), e[2] + n];
        }
        all.iter().filter(|(t, _)| t.main).filter_map(|(t, c)| beside.get(t.seen.as_str()).filter(|b| b[2] > 0.0).and_then(|b| Some((parse_day(&t.seen)?, [c.over, c.days.max(1.0), b[0] / b[2], b[1] / b[2]])))).collect()
    }
}

// ------------------------------------------------------------------ one evening

/// The prices as they stand after a session's close; nothing in it is of a later day.
struct Evening<'a> {
    day: Day,
    market: Calendar,
    /// A stock's days.
    file: &'a dyn Fn(&str) -> Vec<DayBar>,
    /// The name a stock no longer listed under `.0` goes by, whose days were these.
    renamed: &'a dyn Fn(&str, &[DayBar]) -> Option<String>,
    nifty: [Option<f64>; 2],
    /// The main setup's signals, and every strong stock.
    seen: Vec<String>,
    strong: Vec<String>,
}

/// How far two prices of one day may be apart by their rounding, a part.
fn rounding(price: f64) -> f64 {
    0.002f64.max(0.011 / price.max(0.01))
}

fn why_of(w: Why, own: bool, long: bool) -> &'static str {
    match w {
        Why::Stop => "stop",
        Why::Early | Why::Average => "average",
        _ if long || own => "cap",
        _ => "trail",
    }
}

fn came(p: &Path, buy: usize, sold: &Followed, market: &Calendar, model: &ChargesModel) -> Option<Came> {
    mine::outcome(p, buy, sold, market, model).map(|o: Out| Came { ret: o.ret as f64, over: o.over as f64, days: o.days as f64 })
}

/// A trade followed over the bars kept of its stock; where it was bought.
fn follow(p: &Path, key: &Key, paid: f64) -> Option<(usize, Followed)> {
    let day = parse_day(&key.day)?;
    let buy = p.bars.iter().position(|b| b.day == day)?;
    let last = p.bars.len() - 1;
    Some((buy, if key.own { mine::sell_at(p, buy, paid, own_plan(), last, true) } else { mine::closes(p, buy, paid, TRAIL, last) }))
}

/// What an evening's prices make of a track: to be written, and then applied.
fn step(rules: &Rules, before: &State, e: &Evening, written_at: i64, late: bool) -> DayRecord {
    let today = day_str(e.day);
    let mut s = before.clone();
    let mut d = DayRecord { version: VERSION, day: today.clone(), written_at, late, nifty: e.nifty, ..DayRecord::default() };
    let note = |kind: &str, stock: &str, day: String, figure: Option<f64>| Note { kind: kind.into(), stock: stock.into(), day, figure, to: None };

    // What is followed: its name, its scale, its new days.
    let mut out_at: BTreeMap<String, (&str, f64)> = BTreeMap::new();
    for old in s.bars.keys().cloned().collect::<Vec<_>>() {
        let mut stock = old.clone();
        if let Some(new) = (e.renamed)(&old, &s.bars[&old]).filter(|n| !s.bars.contains_key(n)) {
            s.rename(&old, &new);
            d.notes.push(Note { to: Some(new.clone()), ..note("renamed", &old, today.clone(), None) });
            d.renamed.push((old, new.clone()));
            stock = new;
        }
        let file = (e.file)(&stock);
        let kept = &s.bars[&stock];
        let on: HashMap<Day, f64> = file.iter().map(|b| (b.day, b.close)).collect();
        let pairs: Vec<(Day, f64, f64)> = kept.iter().rev().take(20).filter_map(|b| Some((b.day, b.close, on.get(&b.day)? / b.close))).collect();
        if !pairs.is_empty() {
            let f = median(pairs.iter().map(|p| p.2).collect());
            let far = (f - 1.0).abs() > rounding(kept[kept.len() - 1].close);
            let f = if far { f } else { 1.0 };
            for (day, close, r) in &pairs {
                let day = day_str(*day);
                if (r / f - 1.0).abs() > rounding(*close) * 1.5 && !s.told.contains(&(stock.clone(), day.clone())) {
                    d.notes.push(note("revised", &stock, day, Some((r / f - 1.0) * 100.0)));
                }
            }
            if far {
                s.scale(&stock, f);
                d.notes.push(note("scaled", &stock, today.clone(), Some(f)));
                d.scaled.push((stock.clone(), f));
            }
        }
        let last = s.bars[&stock][s.bars[&stock].len() - 1];
        let new: Vec<DayBar> = file.into_iter().filter(|b| b.day > last.day).collect();
        let seam: Vec<DayBar> = std::iter::once(last).chain(new.iter().copied()).collect();
        if let Some((_, part)) = trade::torn(&seam).first() {
            d.notes.push(note("torn", &stock, today.clone(), Some((part - 1.0) * 100.0)));
            out_at.insert(stock, ("torn", last.close));
        } else if new.is_empty() && e.day - last.day > FRESH {
            d.notes.push(note("gone", &stock, day_str(last.day), None));
            out_at.insert(stock, ("gone", last.close));
        } else if !new.is_empty() {
            s.bars.entry(stock.clone()).or_default().extend(&new);
            d.bars.insert(stock, new);
        }
    }

    // What the trades held did today. `within`: during the day and not at its open.
    let mut ops: BTreeMap<Key, Vec<(f64, f64, bool)>> = BTreeMap::new();
    let told = |s: &State, keys: &[Key], d: &mut DayRecord, ops: &mut BTreeMap<Key, Vec<(f64, f64, bool)>>| {
        let mut path: Option<(&str, Path)> = None;
        for key in keys {
            let t = &s.trades[key];
            if path.as_ref().is_none_or(|p| p.0 != key.stock) {
                path = s.bars.get_key_value(&key.stock).map(|(k, b)| (k.as_str(), Path::new(b, &e.market)));
            }
            let Some((_, p)) = &path else { continue };
            let Some((buy, sold)) = follow(p, key, t.paid) else { continue };
            if let Some((why, price)) = out_at.get(&key.stock) {
                let left = sold.left.max(0.0);
                let came = came(p, buy, &sold, &e.market, &rules.charges).or(Some(Came::default()));
                d.sold.push(Sale { key: key.clone(), on: today.clone(), price: *price, why: why.to_string(), came });
                ops.entry(key.clone()).or_default().push((-left, *price, false));
                continue;
            }
            for (k, x) in sold.deals.iter().enumerate().skip(1 + t.sales) {
                let last = sold.left <= 0.0 && k + 1 == sold.deals.len();
                let why = if last { why_of(sold.why, key.own, p.at[sold.end] + 1 >= p.at[buy] + trade::CAP) } else { "target" };
                let came = if last { came(p, buy, &sold, &e.market, &rules.charges).or(Some(Came::default())) } else { None };
                d.sold.push(Sale { key: key.clone(), on: today.clone(), price: x.fill.price, why: why.into(), came });
                ops.entry(key.clone()).or_default().push((x.fill.units, x.fill.price, x.within));
            }
        }
    };
    let held: Vec<Key> = s.trades.keys().cloned().collect();
    told(&s, &held, &mut d, &mut ops);

    // Those waiting: bought at today's open, or done with.
    let mut arrivals: Vec<(u64, Bought)> = Vec::new();
    for w in &before.waiting {
        // Under its new name, if a stock followed was renamed.
        let known = d.renamed.iter().find(|r| r.0 == w.stock).map_or(w.stock.clone(), |r| r.1.clone());
        let mut stock = known.clone();
        let mut file = (e.file)(&stock);
        if file.last().is_none_or(|b| b.day < e.day)
            && let Some(new) = (e.renamed)(&stock, &file)
        {
            file = (e.file)(&new);
            stock = new;
        }
        let mut drop = |kind: &str, figure: Option<f64>| {
            d.dropped.push((known.clone(), w.seen.clone()));
            if w.main {
                d.notes.push(note(kind, &known, w.seen.clone(), figure));
            }
        };
        let seen = parse_day(&w.seen).unwrap_or(0);
        let Some(i) = file.iter().position(|b| b.day == seen) else {
            drop("lapsed", None);
            continue;
        };
        let p = Path::new(&file, &e.market);
        let Some(j) = p.buy_after(i) else {
            if e.day - seen > FRESH {
                drop("lapsed", None);
            }
            continue;
        };
        if let Some((_, part)) = trade::torn(&file[i..=j]).first() {
            drop("torn", Some((part - 1.0) * 100.0));
            continue;
        }
        // Followed already, by the bars kept; new, by the file's.
        if s.bars.get(&stock).is_some_and(|b| b.iter().all(|b| b.day != file[j].day)) {
            drop("lapsed", None);
            continue;
        }
        if !s.bars.contains_key(&stock) {
            let from = file[j.saturating_sub(BEFORE)..].to_vec();
            s.bars.insert(stock.clone(), from.clone());
            d.bars.insert(stock.clone(), from);
        }
        if stock != known {
            d.renamed.push((known, stock.clone()));
        }
        let key = Key { stock, day: day_str(file[j].day), own: false };
        arrivals.push((entries::draw(&w.stock, seen as usize), Bought { key, seen: w.seen.clone(), paid: file[j].open * (1.0 + p.slip(j)), main: w.main, lists: w.lists.clone() }));
    }
    arrivals.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.key.cmp(&b.1.key)));
    for (_, b) in &arrivals {
        d.bought.push(b.clone());
        if b.main {
            d.bought.push(Bought { key: Key { own: true, ..b.key.clone() }, lists: Vec::new(), ..b.clone() });
        }
    }
    for b in &d.bought {
        s.trades.insert(b.key.clone(), Trade { seen: b.seen.clone(), paid: b.paid, main: b.main, lists: b.lists.clone(), sales: 0 });
    }
    // His stop, on the day of the buy.
    let new: Vec<Key> = d.bought.iter().map(|b| b.key.clone()).collect();
    told(&s, &new, &mut d, &mut ops);

    // The accounts.
    let closes: HashMap<&str, (f64, f64)> = s
        .bars
        .iter()
        .map(|(k, b)| {
            let prev = b.iter().rev().find(|b| b.day < e.day || !d.bars.contains_key(k)).map_or(b[0].close, |b| b.close);
            (k.as_str(), (prev, b[b.len() - 1].close))
        })
        .collect();
    let mut taken: BTreeSet<Key> = BTreeSet::new();
    for (k, book) in s.books.iter_mut().enumerate() {
        let own = k == OWN;
        let mut day = BookDay::default();
        let sell = |book: &mut Book, inside: bool, day: &mut BookDay| {
            for (stock, (bought, lot)) in book.held.clone() {
                let key = Key { stock: stock.clone(), day: bought.clone(), own };
                let mut lot = lot;
                for &(units, price, _) in ops.get(&key).into_iter().flatten().filter(|o| o.2 == inside) {
                    let charge = |rs: f64| if out_at.contains_key(&stock) { 0.0 } else { account::charge(&rules.charges, false, rs, e.day) };
                    let c = lot.sell(units, price, charge).1;
                    let op = Op { stock: stock.clone(), bought: bought.clone(), units, price, charge: c, plan: None };
                    book.apply(&op, own);
                    day.ops.push(op);
                }
            }
        };
        sell(book, false, &mut day);
        let equity = book.worth(|x| closes.get(x).map_or(0.0, |c| c.0));
        for b in arrivals.iter().map(|a| &a.1).filter(|b| if k < 2 { b.main } else { b.lists.contains(&((k - 2) as u8)) }) {
            let (stock, bought) = (&b.key.stock, &b.key.day);
            if book.held.contains_key(stock) {
                continue;
            }
            let stop = if own { OWN_STOP } else { trade::INITIAL };
            let Some(plan) = account::place(book.held.len(), book.cash, equity, RISK, stop) else {
                day.passed.push(stock.clone());
                continue;
            };
            let (mut lot, mut cash) = (Lot { plan, ..Lot::default() }, book.cash);
            let charge = lot.buy(1.0 / b.paid, b.paid, &mut cash, |rs| account::charge(&rules.charges, true, rs, e.day));
            let op = Op { stock: stock.clone(), bought: bought.clone(), units: 1.0 / b.paid, price: b.paid, charge, plan: Some(plan) };
            book.apply(&op, own);
            day.ops.push(op);
            taken.insert(Key { own, ..b.key.clone() });
        }
        sell(book, true, &mut day);
        day.equity = book.worth(|x| closes.get(x).map_or(0.0, |c| c.1));
        d.books.push(day);
    }
    // A list's trade past the first ones is followed only if its account took it.
    let idle = |b: &Bought| !b.main && !b.lists.iter().any(|l| (*l as usize) < BESIDE) && !taken.contains(&b.key);
    for b in d.bought.iter().filter(|b| idle(b)) {
        d.dropped.push((b.key.stock.clone(), b.seen.clone()));
    }
    let gone: BTreeSet<Key> = d.bought.iter().filter(|b| idle(b)).map(|b| b.key.clone()).collect();
    d.bought.retain(|b| !gone.contains(&b.key));
    d.sold.retain(|x| !gone.contains(&x.key));
    d.bars.retain(|stock, _| before.bars.contains_key(stock) || d.renamed.iter().any(|r| r.1 == *stock) || d.bought.iter().any(|b| b.key.stock == *stock));

    // This close: tomorrow's.
    d.seen = e.seen.clone();
    let mut drawn: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for list in 0..LISTS {
        let mut by: Vec<(u64, &String)> = e.strong.iter().map(|x| (entries::draw(&format!("{x}#{list}"), e.day as usize), x)).collect();
        by.sort_unstable();
        by.iter().take(d.seen.len()).for_each(|x| drawn.entry(x.1.clone()).or_default().push(list as u8));
    }
    d.drawn = drawn.into_iter().collect();

    // The question, once.
    let begun = parse_day(&rules.from).unwrap_or(e.day);
    if before.verdict.is_none() && (e.day - begun) as f64 / 30.4375 >= rules.need.months as f64 {
        let mut after = before.clone();
        after.apply(&d);
        if after.closed() >= rules.need.trades {
            let cases = after.cases(&e.market, &rules.charges);
            let gap = super::settle(vec![judge(&cases, block_of(cases.iter().map(|c| c.1[1])), 365.0)]).remove(0);
            d.verdict = Some(gap).filter(|g| g.verdict != "few");
        }
    }
    d
}

impl State {
    /// The main setup's signals bought and sold again.
    pub fn closed(&self) -> usize {
        self.ended.iter().filter(|e| e.trade.main && !e.key.own && e.sale.why != "torn").count()
    }

    /// Every open trade sold as the main one is, as valued at its last close.
    fn valued(&self, market: &Calendar, model: &ChargesModel) -> Vec<(&Trade, Came)> {
        let mut path: Option<(&str, Path)> = None;
        let mut out = Vec::new();
        for (k, t) in self.trades.iter().filter(|(k, _)| !k.own) {
            if path.as_ref().is_none_or(|p| p.0 != k.stock) {
                path = self.bars.get(&k.stock).map(|b| (k.stock.as_str(), Path::new(b, market)));
            }
            out.extend(path.as_ref().and_then(|(_, p)| {
                let (buy, sold) = follow(p, k, t.paid)?;
                Some((t, came(p, buy, &sold, market, model)?))
            }));
        }
        out
    }

    /// An open trade as valued at its last close, where it would be sold, and whether that is decided already.
    fn now(&self, k: &Key, t: &Trade, market: &Calendar, model: &ChargesModel) -> Option<(Came, f64, bool)> {
        let bars = self.bars.get(&k.stock)?;
        let p = Path::new(bars, market);
        let (buy, sold) = follow(&p, k, t.paid)?;
        let came = came(&p, buy, &sold, market, model)?;
        // One more day at the last close: is there a sale at its open?
        let last = *bars.last()?;
        let mut more = bars.clone();
        more.push(DayBar { day: last.day + 1, open: last.close, high: last.close * 1.0001, low: last.close * 0.9999, close: last.close, volume: last.volume.max(1.0) });
        let due = follow(&Path::new(&more, market), k, t.paid).is_some_and(|f| f.1.deals.iter().any(|d| d.fill.bar + 1 == more.len() && !d.within));
        let high = bars[buy..].iter().map(|b| b.close).fold(t.paid, f64::max);
        let level = match (k.own, TRAIL.kind) {
            (true, _) => t.paid * (1.0 - OWN_STOP / 100.0),
            (_, trade::Kind::Trail(pct)) => (high * (1.0 - pct / 100.0)).max(t.paid * (1.0 - trade::INITIAL / 100.0)),
            _ => t.paid * (1.0 - trade::INITIAL / 100.0),
        };
        Some((came, level, due))
    }
}

// ------------------------------------------------------------------ the days not written yet

/// The days of a market up to one, NIFTY 50's.
fn cut(bars: &[DayBar], day: Day) -> &[DayBar] {
    &bars[..bars.partition_point(|b| b.day <= day)]
}

/// The sessions a track has yet to write, oldest first, no further than `until`.
pub fn due(rules: &Rules, state: &State, nifty: &[DayBar], until: Day) -> Vec<Day> {
    let from = parse_day(&rules.from).unwrap_or(Day::MAX).max(state.day.map_or(Day::MIN, |d| d + 1));
    Calendar::new(nifty).days.into_iter().filter(|d| (from..=until).contains(d)).collect()
}

/// When a day was written, and whether that was late; and the writing: an error stops it there.
pub struct Desk<'a> {
    pub clock: &'a dyn Fn(Day, Option<Day>) -> (i64, bool),
    pub keep: &'a mut dyn FnMut(&DayRecord) -> Result<(), String>,
}

/// Every session closed since the last one written, in order, each from the prices up to it alone. How many.
pub fn catch_up(src: &dyn DataSource, rules: &Rules, state: &mut State, until: Day, cancel: &AtomicBool, desk: Desk) -> Result<usize, RunError> {
    if rules.version != VERSION {
        return Err(RunError::NoData("this track was begun with other rules than this version of Stonky has: it can be read, and a new one begun".into()));
    }
    let nifty = src.index_daily();
    let days = due(rules, state, &nifty, until);
    let Some(&last) = days.last() else { return Ok(0) };
    let nifty500 = src.benchmark_daily("NIFTY_500_NSEI");
    let whole = Calendar::new(cut(&nifty, last));
    if whole.days.len() < LEAST_SESSIONS {
        return Err(RunError::NoData(format!("tracking needs two and a half years of NIFTY 50's days, and this server has {} sessions", whole.days.len())));
    }
    // Everyone listed; after a longer time off, those that have left meanwhile too.
    let listed: Vec<String> = src.companies().into_iter().map(|s| s.symbol).collect();
    let left: Vec<(String, Vec<DayBar>)> = if last - days[0] > FRESH {
        src.gone(cancel).into_iter().filter(|(_, b)| b.last().is_some_and(|b| b.day >= days[0])).map(|(s, b)| (format!("{}_NS", s.ticker), trade::clean(b))).filter(|x| !listed.contains(&x.0)).collect()
    } else {
        Vec::new()
    };
    let names: Vec<String> = listed.iter().cloned().chain(left.iter().map(|l| l.0.clone())).collect();
    let bars_of = |i: usize| if i < listed.len() { trade::clean(src.daily(&listed[i])) } else { left[i - listed.len()].1.clone() };
    let scans = each(names.len(), cancel, &|_| {}, |i| {
        let mut bars = bars_of(i);
        bars.truncate(cut(&bars, last).len());
        let p = Path::new(&bars, &whole);
        let torn = trade::torn(&bars);
        // The bars whose year before has a torn price in it: no signal there, nor a random day.
        let bad: Vec<(u32, u32)> = torn.iter().map(|(j, _)| (*j as u32, (*j + mine::YEAR - 2) as u32)).collect();
        (setups::scan(&p, &whole), bad)
    })?;
    let (scans, bad): (Vec<_>, Vec<_>) = scans.into_iter().unzip();
    let found = setups::found(scans, &names, &whole);
    let fine = |stock: u32, bar: u32| !bad[stock as usize].iter().any(|(a, b)| (*a..=*b).contains(&bar));
    let mut seen: BTreeMap<Day, Vec<(u64, String)>> = BTreeMap::new();
    for s in found.signals.iter().filter(|s| s.entry == 0 && s.day >= days[0] && fine(s.stock, s.bar)) {
        let name = &names[s.stock as usize];
        seen.entry(s.day).or_default().push((entries::draw(name, s.day as usize), name.clone()));
    }
    seen.values_mut().for_each(|v| v.sort());
    let at: HashMap<&str, usize> = names.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
    let cache: RefCell<HashMap<String, Rc<Vec<DayBar>>>> = RefCell::default();
    let read = |stock: &str| {
        cache.borrow_mut().entry(stock.to_string()).or_insert_with(|| Rc::new(at.get(stock).map_or_else(|| trade::clean(src.daily(stock)), |i| bars_of(*i)))).clone()
    };
    let moved: RefCell<HashMap<String, Option<String>>> = RefCell::default();
    // Every stock's last days, read once and only if a name is looked for.
    let tails: std::cell::OnceCell<Vec<HashMap<Day, f64>>> = std::cell::OnceCell::new();
    let since = days[0] - 2 * FRESH - 60;
    let mut done = 0;
    for (n, &day) in days.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(RunError::Cancelled);
        }
        let file = |stock: &str| cut(&read(stock), day).to_vec();
        // Listed no more: is it another's past now, to the day and in one ratio?
        let renamed = |stock: &str, kept: &[DayBar]| {
            if at.contains_key(stock) || kept.len() < 10 {
                return None;
            }
            moved
                .borrow_mut()
                .entry(stock.to_string())
                .or_insert_with(|| {
                    let kept = &kept[kept.len().saturating_sub(20)..];
                    let tails = tails.get_or_init(|| (0..listed.len()).map(|i| bars_of(i).iter().filter(|b| b.day >= since).map(|b| (b.day, b.close)).collect()).collect());
                    (0..listed.len()).find(|&i| {
                        let on = &tails[i];
                        let r: Vec<f64> = kept.iter().filter_map(|b| Some(on.get(&b.day)? / b.close)).collect();
                        let (low, high) = r.iter().fold((f64::MAX, 0.0f64), |(l, h), x| (l.min(*x), h.max(*x)));
                        // One corrected bar may be off: all but it.
                        r.len() >= 10 && r.len() + 1 >= kept.len() && high / low - 1.0 < 2.0 * rounding(kept[0].close)
                    })
                    .map(|i| listed[i].clone())
                })
                .clone()
        };
        let session = whole.days.partition_point(|d| *d < day);
        let strong = found.pools[session].iter().filter(|(_, s, b)| fine(*s, *b)).map(|x| names[x.1 as usize].clone()).collect();
        let close = |bars: &[DayBar]| cut(bars, day).last().map(|b| b.close).filter(|c| *c > 0.0);
        let e = Evening {
            day,
            market: Calendar::new(cut(&nifty, day)),
            file: &file,
            renamed: &renamed,
            nifty: [close(&nifty), close(&nifty500)],
            seen: seen.remove(&day).unwrap_or_default().into_iter().map(|x| x.1).collect(),
            strong,
        };
        let (written_at, late) = (desk.clock)(day, days.get(n + 1).copied());
        let d = step(rules, state, &e, written_at, late);
        (desk.keep)(&d).map_err(RunError::NoData)?;
        state.apply(&d);
        done += 1;
    }
    Ok(done)
}

// ------------------------------------------------------------------ what is shown

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenRow {
    pub symbol: String,
    pub seen: String,
    pub bought: String,
    pub paid: f64,
    pub now: f64,
    /// Percent since the buy, after the charges so far; ₹ it is worth, and more than it cost.
    pub ret: f64,
    pub worth: f64,
    pub gain: f64,
    /// A close at or under it (his own plan: a touch) and it is sold; and whether that has come: at the next open.
    pub level: f64,
    pub due: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NextRow {
    pub symbol: String,
    pub seen: String,
    /// `buy`, `full` or `held`: with the places as they will be if all that is due is sold.
    pub place: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DoneRow {
    pub symbol: String,
    pub bought: String,
    pub sold: String,
    pub paid: f64,
    pub price: f64,
    pub ret: f64,
    pub over: f64,
    pub days: f64,
    pub gain: f64,
    pub why: String,
}

/// Every signal and the lists beside them, a place or not.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Every {
    pub signals: usize,
    pub bought: usize,
    pub closed: usize,
    pub ret: Option<f64>,
    /// Drawn trades beside them, and theirs.
    pub drawn: usize,
    pub drawn_ret: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub id: String,
    pub version: u32,
    /// Whether this Stonky has the rules it was begun with.
    pub current: bool,
    pub started_at: i64,
    pub from: String,
    pub capital: f64,
    pub need: Need,
    pub day: Option<String>,
    pub sessions: usize,
    pub late: usize,
    pub months: f64,
    pub verdict: Option<Gap>,
    pub cash: f64,
    pub open: Vec<OpenRow>,
    pub own: Vec<OpenRow>,
    pub tomorrow: Vec<NextRow>,
    pub sold: Vec<DoneRow>,
    pub own_sold: usize,
    pub passed: [usize; 2],
    pub lines: Vec<Line>,
    pub every: Every,
    pub notes: Vec<Note>,
}

/// `ABC` of `ABC_NS`.
fn ticker(stock: &str) -> String {
    stock.trim_end_matches("_NS").into()
}

pub fn view(rules: &Rules, s: &State, nifty: &[DayBar]) -> View {
    let day = s.day.unwrap_or(0);
    let market = Calendar::new(cut(nifty, day));
    let open = |book: usize| -> Vec<OpenRow> {
        let mut out: Vec<OpenRow> = s.books[book]
            .held
            .iter()
            .filter_map(|(stock, (bought, lot))| {
                let key = Key { stock: stock.clone(), day: bought.clone(), own: book == OWN };
                let t = s.trades.get(&key)?;
                let (came, level, due) = s.now(&key, t, &market, &rules.charges)?;
                let now = s.close(stock);
                let worth = lot.units * now;
                Some(OpenRow { symbol: ticker(stock), seen: t.seen.clone(), bought: bought.clone(), paid: t.paid, now, ret: came.ret, worth, gain: worth + lot.got - lot.cost, level, due })
            })
            .collect();
        out.sort_by(|a, b| a.bought.cmp(&b.bought).then_with(|| a.symbol.cmp(&b.symbol)));
        out
    };
    let (main, own) = (open(MAIN), open(OWN));
    let mut waiting: Vec<&Waiting> = s.waiting.iter().filter(|w| w.main).collect();
    waiting.sort_by_key(|w| (entries::draw(&w.stock, parse_day(&w.seen).unwrap_or(0) as usize), w.stock.clone()));
    let going: Vec<&str> = main.iter().filter(|r| r.due).map(|r| r.symbol.as_str()).collect();
    let mut places = account::POSITIONS.saturating_sub(main.len() - going.len());
    let tomorrow = waiting
        .into_iter()
        .map(|w| {
            let symbol = ticker(&w.stock);
            let place = if s.books[MAIN].held.contains_key(&w.stock) && !going.contains(&symbol.as_str()) {
                "held"
            } else if places == 0 {
                "full"
            } else {
                places -= 1;
                "buy"
            };
            NextRow { symbol, seen: w.seen.clone(), place: place.into() }
        })
        .collect();
    let gains: HashMap<&Key, f64> = s.books[MAIN].done.iter().map(|(k, g)| (k, *g)).collect();
    let mut sold: Vec<DoneRow> = s
        .ended
        .iter()
        .filter_map(|e| {
            let gain = *gains.get(&e.key)?;
            let c = e.sale.came?;
            Some(DoneRow { symbol: ticker(&e.key.stock), bought: e.key.day.clone(), sold: e.sale.on.clone(), paid: e.trade.paid, price: e.sale.price, ret: c.ret, over: c.over, days: c.days, gain, why: e.sale.why.clone() })
        })
        .collect();
    sold.reverse();
    // Every trade's result, an open one's as it stands.
    let mut every = Every { signals: s.signals, closed: s.closed(), ..Every::default() };
    let mut sums = [(0usize, 0.0); 2];
    let ended = s.ended.iter().filter(|e| !e.key.own && e.sale.why != "torn").filter_map(|e| Some((&e.trade, e.sale.came?.ret)));
    let going = s.valued(&market, &rules.charges).into_iter().map(|(t, c)| (t, c.ret));
    for (t, ret) in ended.chain(going) {
        let n = t.lists.iter().filter(|l| (**l as usize) < BESIDE).count();
        for (sum, n) in sums.iter_mut().zip([t.main as usize, n]) {
            *sum = (sum.0 + n, sum.1 + ret * n as f64);
        }
    }
    let of = |s: (usize, f64)| (s.0 > 0).then(|| s.1 / s.0 as f64);
    (every.bought, every.ret, every.drawn, every.drawn_ret) = (sums[0].0, of(sums[0]), sums[1].0, of(sums[1]));
    let from = parse_day(&rules.from).unwrap_or(day);
    let mut notes: Vec<Note> = s.notes.iter().map(|n| Note { stock: ticker(&n.stock), to: n.to.as_deref().map(ticker), ..n.clone() }).collect();
    notes.reverse();
    View {
        id: rules.id.clone(),
        version: rules.version,
        current: rules.version == VERSION,
        started_at: rules.started_at,
        from: rules.from.clone(),
        capital: rules.capital,
        need: rules.need.clone(),
        day: s.day.map(day_str),
        sessions: s.lines.len(),
        late: s.lines.iter().filter(|l| l.late).count(),
        months: if s.day.is_some() { (day - from).max(0) as f64 / 30.4375 } else { 0.0 },
        verdict: s.verdict.clone(),
        cash: s.books[MAIN].cash,
        open: main,
        own,
        tomorrow,
        sold,
        own_sold: s.books[OWN].done.len(),
        passed: [s.books[MAIN].passed, s.books[OWN].passed],
        lines: s.lines.clone(),
        every,
        notes,
    }
}
