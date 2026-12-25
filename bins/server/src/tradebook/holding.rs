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
//! For a demerger or a rights issue the exchange scales past prices, and Dhan, sooner or later, its cost. So Dhan's shares are
//! kept as buys too ([`Seen::lots`]): each has the day from which its price is as Dhan says it, and is scaled for what came
//! after, until Dhan says another average for the same shares.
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
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    pub qty: f64,
    pub avg: f64,
    pub day: String,
    /// The first trading day it said there were none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
    /// The same shares as buys: the day each price is good from, how many, at what; in Dhan's own shares of `day`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lots: Vec<(String, f64, f64)>,
    /// The day it was first seen, and the splits since that are in this answer: one the exchange's file brings late is found so.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub first: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub had: Option<f64>,
    /// A split Dhan had before the file did: seen on which day, and by how much.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ahead: Option<(String, f64)>,
    /// The days of the demergers and the like that Dhan has taken off its average itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub taken: Vec<String>,
}

impl Seen {
    /// Whether a fall nobody has recorded is the split that Dhan's shares have in them already.
    pub fn has(&self, fell: i64) -> bool {
        self.ahead.as_ref().and_then(|a| parse_day(&a.0)).is_some_and(|d| (d - fell).abs() <= 5)
    }
    /// The day splits are counted from.
    fn first(&self) -> &str {
        if self.first.is_empty() { &self.day } else { &self.first }
    }
    fn bits(&self) -> Vec<Lot> {
        if self.lots.is_empty() {
            return parse_day(&self.day).map(|day| Lot { day, qty: self.qty, price: self.avg }).into_iter().collect();
        }
        self.lots.iter().filter_map(|(d, qty, price)| Some(Lot { day: parse_day(d)?, qty: *qty, price: *price })).collect()
    }
}

/// Dhan's holdings as it last answered, and the day it did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dhan {
    pub day: i64,
    /// Market (`index:AAA_NS`), ISIN, shares and average.
    pub rows: Vec<(Option<String>, String, f64, f64)>,
}

/// Dhan's shares of a stock today, in today's shares, and what is to be kept of its answer. `unsure`: a split lately, and no telling
/// whether the average is of before it.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub lots: Vec<Lot>,
    pub seen: Seen,
    pub unsure: bool,
}

fn near(a: f64, b: f64, by: f64) -> bool {
    a > 0.0 && b > 0.0 && (a / b).ln().abs() <= by
}

/// What took a price down for something other than a split: its day and factor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moved {
    pub day: i64,
    pub factor: f64,
    /// A dividend is never in a cost of Dhan's; a demerger may be, sooner or later.
    pub dividend: bool,
    /// Recorded by the exchange; else he said so, or has not yet.
    pub filed: bool,
}

/// What a stock has been through, for Dhan's average.
pub struct Around<'a> {
    /// Splits, which change its shares: their product since a day.
    pub splits: &'a dyn Fn(i64) -> f64,
    /// The rest its price was scaled for.
    pub rest: Vec<Moved>,
    /// The last close, in today's shares.
    pub close: f64,
}

/// As many more shares as the average is lower, in a ratio companies split by (1:5, 3 for 2): a split, by how much.
fn split_by(was: (f64, f64), now: (f64, f64)) -> Option<f64> {
    let by = was.0 / now.0;
    let less = by.min(1.0 / by);
    let plain = [15, 20, 25, 50, 100].iter().any(|n| near(less, 1.0 / f64::from(*n), 0.003)) || (2..=10).any(|b| (1..b).any(|a| near(less, f64::from(a) / f64::from(b), 0.003)));
    (plain && near(now.1, was.1 * by, 0.003)).then_some(by)
}

/// A buy or a sale is of a whole share, however many he has: a daily SIP of one into five hundred counts. Less is a split's rounding.
const ONE: f64 = 0.5;

/// Dhan's lots after it has gone from `was` to `now` shares and average, both in the shares of the lots, and the days of what is in
/// its average by now (`had`, before). `close`, the stock's price in the same shares.
fn moved(lots: Vec<Lot>, had: &[i64], was: (f64, f64), now: (f64, f64), day: i64, close: f64, x: &Around) -> (Vec<Lot>, Vec<i64>) {
    let off = |a: f64, b: f64| if a > 0.0 && b > 0.0 { (a / b).ln().abs() } else { f64::INFINITY };
    let since = |of: &[Moved], d: i64| of.iter().filter(|m| m.day > d).map(|m| m.factor).product::<f64>();
    // The average of lots, each less by some of what came after it: the true one with all, Dhan's with those it has taken off.
    let average = |l: &[Lot], of: &[Moved]| l.iter().map(|x| x.qty * x.price * since(of, x.day)).sum::<f64>() / l.iter().map(|x| x.qty).sum::<f64>();
    let more = now.0 - was.0;
    if more.abs() <= ONE && near(now.1, was.1, 0.005) {
        return (lots, had.to_vec());
    }
    let (taken, mut open): (Vec<Moved>, Vec<Moved>) = x.rest.iter().filter(|m| !m.dividend && lots.iter().any(|l| l.day < m.day)).partition(|m| had.iter().any(|d| (d - m.day).abs() <= 5));
    let at_dhan = average(&lots, &taken);

    if let Some(by) = split_by(was, now) {
        return (lots.iter().map(|l| Lot { day: l.day, qty: l.qty / by, price: l.price * by }).collect(), had.to_vec());
    }

    // Which of what came Dhan may just have taken off its average: of the last four, any together; and what the old ones are at then.
    open.sort_by_key(|m| std::cmp::Reverse(m.day));
    open.truncate(4);
    let paid = |old: f64| (now.0 * now.1 - was.0 * old) / more;
    // A paisa in the average of many is rupees in what one more cost: no nearer than that can it be told.
    let paisa = 0.01 * now.0 / more.abs().max(1.0);
    let cost = |old: f64| if (paid(old) - close).abs() <= paisa { close } else { paid(old) };
    // How far an answer is from what it would be: by the price of the new ones, or by the average.
    let far = |old: f64| if more > ONE { off(cost(old), close) } else { off(old, now.1) };
    let mut best: Option<(f64, f64, Vec<Moved>)> = None;
    for set in (1..1usize << open.len()).rev() {
        let some: Vec<Moved> = open.iter().enumerate().filter(|(i, _)| set >> i & 1 == 1).map(|(_, m)| *m).collect();
        let old = was.1 * average(&lots, &[taken.clone(), some.clone()].concat()) / at_dhan;
        if best.as_ref().is_none_or(|b| far(old) < b.0 - 1e-9) {
            best = Some((far(old), old, some));
        }
    }
    let rather = best.as_ref().map_or(f64::INFINITY, |b| b.0);

    if more > ONE && far(was.1) <= 0.5 && far(was.1) <= rather + 0.01 {
        return (lots.into_iter().chain([Lot { day, qty: more, price: cost(was.1) }]).collect(), had.to_vec());
    }
    if more < -ONE {
        // Sold: of all alike where the average stayed, the first ones first where it moved so.
        if near(now.1, was.1, 0.005) {
            return (lots.iter().map(|l| Lot { qty: l.qty * now.0 / was.0, ..*l }).collect(), had.to_vec());
        }
        let mut left = lots.clone();
        let mut sold = -more;
        while sold > 1e-9 && !left.is_empty() {
            let take = sold.min(left[0].qty);
            left[0].qty -= take;
            sold -= take;
            if left[0].qty <= 1e-9 {
                left.remove(0);
            }
        }
        let first = off(average(&left, &taken), now.1);
        if first <= 0.01 && first <= rather {
            return (left, had.to_vec());
        }
    }
    // Dhan's own adjustment. As the exchange has it, or nearly: the same buys, by its figure; what it has not taken off still counts.
    let allowed = if more > ONE { 0.5 } else { 0.05 };
    if let Some((_, old, some)) = best.filter(|b| b.0 <= allowed) {
        let buys = more > ONE;
        let by = if buys { 1.0 } else { now.1 / old };
        let qty = if buys { 1.0 } else { now.0 / was.0 };
        let mut lots: Vec<Lot> = lots.iter().map(|l| Lot { day: l.day, qty: l.qty * qty, price: l.price * by }).collect();
        if buys {
            lots.push(Lot { day, qty: more, price: cost(old) });
        }
        let days = had.iter().copied().chain(some.iter().map(|m| m.day)).collect();
        return (lots, days);
    }
    // For whatever else: its word from here on, less the dividends, which it takes off no cost.
    let dividends: Vec<Moved> = x.rest.iter().filter(|m| m.dividend).copied().collect();
    let less = average(&lots, &dividends) / average(&lots, &[]);
    (vec![Lot { day, qty: now.0, price: now.1 * less }], Vec::new())
}

/// `said`: Dhan's shares and average on `day`, a trading day or not; none where it has none. None: it has none, for certain.
pub fn dhan_today(seen: Option<&Seen>, said: Option<(f64, f64)>, day: i64, trading: bool, x: &Around) -> Option<Part> {
    let splits = |s: &Seen| parse_day(s.first()).map_or(1.0, x.splits);
    // The splits that are not in what it said last.
    let of = |s: &Seen| {
        let f = splits(s) / s.had.unwrap_or(1.0);
        if s.ahead.as_ref().is_some_and(|a| near(a.1, f, 0.02)) { 1.0 } else { f }
    };
    let scaled = |lots: Vec<Lot>, f: f64| lots.into_iter().map(|l| Lot { day: l.day, qty: l.qty / f, price: l.price * f }).collect::<Vec<_>>();
    let keep = |lots: &[Lot]| lots.iter().map(|l| (day_str(l.day), l.qty, l.price)).collect::<Vec<_>>();
    let Some(now) = said.filter(|s| s.0 > 0.0 && s.1 > 0.0) else {
        // None now. What it had stands until it says so on another trading day.
        let s = seen?;
        let mut kept = s.clone();
        match &s.empty {
            Some(first) if trading && *first != day_str(day) => return None,
            None if trading => kept.empty = Some(day_str(day)),
            _ => {}
        }
        return Some(Part { lots: scaled(s.bits(), of(s)), seen: kept, unsure: false });
    };
    let Some(s) = seen else {
        // Never seen before: a split of the last days may not be in its average yet.
        let lots = vec![Lot { day, qty: now.0, price: now.1 }];
        let seen = Seen { qty: now.0, avg: now.1, day: day_str(day), empty: None, lots: keep(&lots), first: day_str(day), ..Seen::default() };
        return Some(Part { unsure: !near((x.splits)(day - 10), 1.0, 0.01), lots, seen });
    };
    let rest = x.rest.iter().filter(|m| m.filed || m.dividend || !s.has(m.day)).copied().collect();
    let x = &Around { splits: x.splits, rest, close: x.close };
    let f = of(s);
    let split = !near(f, 1.0, 0.01);
    // As it was, not adjusted for the split yet; or as the split would have it; or traded since too: by which its average stands nearer.
    let (as_was, as_split) = ((now.1 / s.avg).ln().abs(), (now.1 / (s.avg * f)).ln().abs());
    let same = near(now.0, s.qty, 0.002) && near(now.1, s.avg, 0.005);
    let done = near(now.0, s.qty / f, 0.01) || near(now.1, s.avg * f, 0.005);
    let late = split && (same || (!done && as_was < as_split));
    let unsure = split && !same && !done && (as_was - as_split).abs() <= f.ln().abs() * 0.3;
    let had: Vec<i64> = s.taken.iter().filter_map(|d| parse_day(d)).collect();
    let named = |days: Vec<i64>| days.into_iter().map(day_str).collect();
    let price = if late { x.close / f } else { x.close };
    if late {
        // Its day stays the one it was said on, or the split would be forgotten.
        let (lots, taken) = moved(s.bits(), &had, (s.qty, s.avg), now, day, price, x);
        let seen = Seen { qty: now.0, avg: now.1, day: s.day.clone(), empty: None, lots: keep(&lots), taken: named(taken), ..s.clone() };
        return Some(Part { lots: scaled(lots, f), seen, unsure });
    }
    let (lots, taken) = moved(scaled(s.bits(), f), &had, (s.qty / f, s.avg * f), now, day, price, x);
    // One nobody else has recorded yet.
    let ahead = if let Some(by) = split_by((s.qty / f, s.avg * f), now) { Some((day_str(day), by)) } else { s.ahead.clone().filter(|a| !near(a.1, splits(s) / s.had.unwrap_or(1.0), 0.02)) };
    let seen = Seen { qty: now.0, avg: now.1, day: day_str(day), empty: None, lots: keep(&lots), first: s.first().into(), had: Some(splits(s)), ahead, taken: named(taken) };
    Some(Part { seen, lots, unsure })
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
