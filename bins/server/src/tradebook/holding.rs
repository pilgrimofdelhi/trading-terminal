//! What the owner holds of a stock, worked out here for his trailing stops (`trail`): his tradebook's open shares and the
//! Dhan account's, by the same rules as the page's "My position" (web lib/trade-analytics `roundsOf`, lib/my-position). The
//! two are tested on one set of cases, `web/src/lib/holding-cases.json`.
//!
//! No page has a say in it: one left open over a split, or two that had read different files, would each send its own average.
//!
//! **Dhan's average** is its own figure, and Dhan changes it for a split when it gets to it. What it said last is kept beside
//! the stop with its day (`Seen`): the same shares at the same price after an ex-date are of before it, and are scaled here;
//! once they change as the split would have them, they are taken as they are ([`dhan_today`]).
//!
//! **An empty answer** is how Dhan says "none", and now and then how it says nothing (DH-907). Shares it had are gone only
//! when it says so on two trading days ([`Seen::empty`]).

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tradoor_edgelab::data::{day_str, parse_day};

use super::context::{stock_keys, Kind, Prices, JUMP};
use super::{Book, Trade};

/// A price moved by more than this with a rights issue or a demerger is a cost in doubt (web lib/trade-context `MOVED`).
pub const MOVED: f64 = 0.05;

/// Shares of one buy still held: its day, how many and what each cost, in the shares of the bars as built.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lot {
    pub day: i64,
    pub qty: f64,
    pub price: f64,
}

/// A tradebook's position still open.
#[derive(Clone, Debug, PartialEq)]
pub struct Open {
    pub key: String,
    /// `AAA_NS`, where its prices are here.
    pub market: Option<String>,
    /// The day it was begun, from nothing held.
    pub entry: i64,
    /// First in, first out: the first the first bought.
    pub lots: Vec<Lot>,
    /// `action` or `jump`, as the page has it.
    pub doubt: Option<&'static str>,
    pub parked: bool,
}

/// The open positions of a book, of the stocks `wanted` says by key and by a trade's symbol and ISIN (blocking: it reads their days).
pub fn open_of(book: &Book, prices: &dyn Prices, wanted: impl Fn(&str, &Trade) -> bool) -> Vec<Open> {
    let keys = stock_keys(&book.trades);
    let mut stocks: BTreeMap<&str, BTreeMap<&str, Vec<&Trade>>> = BTreeMap::new();
    for (t, k) in book.trades.iter().zip(&keys) {
        stocks.entry(k).or_default().entry(&t.date).or_default().push(t);
    }
    let mut out = Vec::new();
    for (key, days) in stocks.into_iter().filter(|(k, days)| days.values().flatten().any(|t| wanted(k, t))) {
        let last_named = days.values().flatten().max_by(|a, b| (&a.date, &a.time).cmp(&(&b.date, &b.time)));
        let symbol = last_named.map(|t| t.symbol.clone()).unwrap_or_default();
        let mut names: Vec<(String, String)> = Vec::new();
        for t in days.values().rev().flatten() {
            let name = (t.symbol.clone(), t.isin.clone());
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let found = prices.find(&names);
        let first = days.keys().next().and_then(|d| parse_day(d)).unwrap_or(0);
        // Each day's: what it does to the shares, or to what is known of their cost.
        let mut events: Vec<(i64, f64, Option<&'static str>)> =
            found.iter().flat_map(|f| &f.events).filter(|e| e.day >= first).map(|e| (e.day, e.factor, (e.kind == Kind::Other).then_some("action"))).collect();
        let bars = found.as_ref().map(|f| prices.bars(&f.symbol)).unwrap_or_default();
        events.extend(bars.windows(2).filter(|w| w[1].day > first && w[0].close > 0.0 && w[1].close / w[0].close < JUMP).map(|w| (w[1].day, w[1].close / w[0].close, Some("jump"))));
        events.sort_by_key(|e| e.0);
        if let Some((entry, lots, doubt)) = walk(&days, &events) {
            out.push(Open { key: key.to_string(), market: found.map(|f| f.symbol), entry, lots, doubt, parked: super::exits::parked(key, &symbol) });
        }
    }
    out
}

struct Held {
    entry: i64,
    lots: Vec<Lot>,
    split: bool,
    doubt: Option<&'static str>,
}

type Left = (i64, Vec<Lot>, Option<&'static str>);

/// A stock's days one after another: each netted first, the rest bought or sold first in, first out; what is held at the end.
fn walk(days: &BTreeMap<&str, Vec<&Trade>>, events: &[(i64, f64, Option<&'static str>)]) -> Option<Left> {
    let mut held: Option<Held> = None;
    let mut next = 0;
    let mut adjust = |held: &mut Option<Held>, upto: i64| {
        while let Some(&(_, factor, doubt)) = events.get(next).filter(|e| e.0 <= upto) {
            next += 1;
            let Some(h) = held.as_mut().filter(|_| factor > 0.0) else { continue };
            match doubt {
                None => {
                    for l in &mut h.lots {
                        (l.qty, l.price) = (l.qty / factor, l.price * factor);
                    }
                    h.split = true;
                }
                Some("jump") => h.doubt = Some("jump"),
                Some(d) if (1.0 - factor).abs() > MOVED => h.doubt = h.doubt.or(Some(d)),
                Some(_) => {}
            }
        }
    };
    for (date, rows) in days {
        let Some(day) = parse_day(date) else { continue };
        adjust(&mut held, day);
        let side = |buy: bool| rows.iter().filter(|t| t.buy == buy).fold((0.0, 0.0), |(q, v), t| (q + t.qty, v + t.qty * t.price));
        let ((bq, bv), (sq, _)) = (side(true), side(false));
        let both = f64::min(bq, sq);
        let (buying, mut selling) = (bq - both, sq - both);
        if buying > 1e-9 {
            held.get_or_insert_with(|| Held { entry: day, lots: Vec::new(), split: false, doubt: None }).lots.push(Lot { day, qty: buying, price: bv / bq });
        }
        if selling > 1e-9
            && let Some(h) = held.as_mut()
        {
            while selling > 1e-9 && !h.lots.is_empty() {
                let take = selling.min(h.lots[0].qty);
                h.lots[0].qty -= take;
                selling -= take;
                if h.lots[0].qty <= 1e-9 {
                    h.lots.remove(0);
                }
            }
            // No smaller than a share is a holding once a split has left a part of one, paid out in cash.
            if h.lots.iter().map(|l| l.qty).sum::<f64>() <= if h.split { 0.999 } else { 1e-6 } {
                held = None;
            }
        }
    }
    adjust(&mut held, i64::MAX);
    held.map(|h| (h.entry, h.lots, h.doubt))
}

// ---------------------------------------------------------------- Dhan's

/// What Dhan last said of a stock, and on which day.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    pub qty: f64,
    pub avg: f64,
    pub day: String,
    /// The first trading day it said there were none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
}

/// Dhan's holdings as it last answered, and the day it did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dhan {
    pub day: i64,
    /// Market (`index:AAA_NS`), ISIN, shares and average.
    pub rows: Vec<(Option<String>, String, f64, f64)>,
}

/// Dhan's shares of a stock today: how many, at what, and what is to be kept of its answer. `unsure`: a split lately, and no telling
/// whether the average is of before it. None: it has none, for certain.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub qty: f64,
    pub avg: f64,
    pub seen: Seen,
    pub unsure: bool,
}

/// `said`: Dhan's shares and average on `day`, a trading day or not; none where it has none. `factor_since(day)`: what went ex since a day.
pub fn dhan_today(seen: Option<&Seen>, said: Option<(f64, f64)>, day: i64, trading: bool, factor_since: impl Fn(i64) -> f64) -> Option<Part> {
    let of = |s: &Seen| parse_day(&s.day).map_or(1.0, &factor_since);
    let new = |(qty, avg): (f64, f64)| Seen { qty, avg, day: day_str(day), empty: None };
    let near = |a: f64, b: f64, by: f64| (a / b).ln().abs() <= by;
    let Some(now) = said.filter(|s| s.0 > 0.0 && s.1 > 0.0) else {
        // None now. What it had stands until it says so on another trading day.
        let s = seen?;
        let mut kept = s.clone();
        match &s.empty {
            Some(first) if trading && *first != day_str(day) => return None,
            None if trading => kept.empty = Some(day_str(day)),
            _ => {}
        }
        let f = of(s);
        return Some(Part { qty: s.qty / f, avg: s.avg * f, seen: kept, unsure: false });
    };
    let raw = Part { qty: now.0, avg: now.1, seen: new(now), unsure: false };
    let Some(s) = seen else {
        // Never seen before: a split of the last days may not be in its average yet.
        let f = factor_since(day - 10);
        return Some(Part { unsure: !near(f, 1.0, 0.01), ..raw });
    };
    let f = of(s);
    if near(f, 1.0, 0.01) {
        return Some(raw);
    }
    // As it was: not adjusted yet. Its day stays the one it was said on, or the split would be forgotten.
    let late = Part { qty: now.0 / f, avg: now.1 * f, seen: Seen { empty: None, ..s.clone() }, unsure: false };
    if near(now.0, s.qty, 0.002) && near(now.1, s.avg, 0.005) {
        return Some(late);
    }
    if near(now.0, s.qty / f, 0.01) || near(now.1, s.avg * f, 0.005) {
        return Some(raw);
    }
    // Traded since too: by which of the two its average stands nearer.
    let (as_was, as_split) = ((now.1 / s.avg).ln().abs(), (now.1 / (s.avg * f)).ln().abs());
    let clear = (as_was - as_split).abs() > f.ln().abs() * 0.3;
    Some(if as_was < as_split { Part { unsure: !clear, ..late } } else { Part { unsure: !clear, ..raw } })
}

// ---------------------------------------------------------------- where it is read

/// The server's word on what he holds, and the exchange's days.
#[derive(Clone)]
pub struct Sources {
    /// The tradebook; an error where it could not be read.
    pub book: Arc<dyn Fn() -> Result<Arc<Book>, String> + Send + Sync>,
    /// Dhan's last answer; none where no account is set up, or it has never answered.
    pub dhan: Arc<dyn Fn() -> Option<Dhan> + Send + Sync>,
    pub trading: Arc<dyn Fn(i64) -> bool + Send + Sync>,
}

/// Read once for a look at the stops.
#[derive(Default)]
pub struct Holdings {
    pub open: HashMap<String, Open>,
    /// The tradebook's last day; none where there is no tradebook.
    pub book: Option<i64>,
    /// It could not be read: nothing is known of what is not in it.
    pub broken: bool,
    pub dhan: Option<Dhan>,
}

impl Sources {
    pub fn read(&self, prices: &dyn Prices, wanted: impl Fn(&str, &Trade) -> bool) -> Holdings {
        let (book, broken) = match (self.book)() {
            Ok(b) => (Some(b).filter(|b| !b.trades.is_empty()), false),
            Err(_) => (None, true),
        };
        let open = book.as_ref().map(|b| open_of(b, prices, wanted)).unwrap_or_default();
        Holdings {
            open: open.into_iter().map(|o| (o.key.clone(), o)).collect(),
            book: book.and_then(|b| b.trades.iter().map(|t| &t.date).max().and_then(|d| parse_day(d))),
            broken,
            dhan: (self.dhan)(),
        }
    }
}

#[cfg(test)]
mod tests;
