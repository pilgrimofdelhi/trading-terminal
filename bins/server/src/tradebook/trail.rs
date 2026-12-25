//! The trailing kind of a planned stop (`stops`), and the look at each day's close that tells its owner when one is under it.
//!
//! **The rule** (the owner's, 2026-12-25): a first stop some percent (15) under his average price; then some percent (20)
//! under the highest daily close since the first buy of the shares he holds; the higher of the two, decided on closes
//! alone. So the level is `max(average less 15%, highest close less 20%)`:
//!
//! - It never goes down, since the highest close never does, but for two things. A split, a bonus or a consolidation
//!   scales it, by the server's own rules (splits.rs; the closes are the chart's, scaled already). And while the trail has
//!   not yet passed the first stop, the first stop follows the average: bought more under it, both go down. Once passed,
//!   a lower average changes nothing.
//! - A part sold changes nothing of the highest close, even where the shares first bought are the ones gone: the day it
//!   counts from never moves later while something is held.
//! - Sold out, the plan sleeps (`gone`), and the page says so; the same shares back (a broker that had answered short), it
//!   wakes; another position bought, it stays asleep until set anew.
//!
//! **What he holds** is worked out here (`holding`), never taken from a page that can work it out only as well as it is old.
//!
//! **On hold** ([`Odd`]): the exchange scales past prices for a rights issue or a demerger, not what he paid; one it has not
//! recorded, or a large special dividend, looks like a crash. After either, or a fall of more than 35% in a day, nothing is
//! said of closes under the level: one word that the price was adjusted or is unusual, until he keeps the stop again. His
//! average is then scaled as the chart's prices are.
//!
//! **The look** ([`update`]): the day's prices are in from 16:30 in India (the broker's closing prices are taken at 16:10,
//! dhan_eod.rs; NSE's and BSE's files come in the evening). Every few minutes every close after `from`, the last one held
//! when the stop was set, is walked again from the first, so days missed while the computer was off and late files need no
//! case of their own; a holiday brings no close. A crossing is a close at or under the level after one over it: noted once
//! (`told`), and corrected once where the final figures have it over.
//!
//! **Telling** ([`watch`]): what is to be said (`tell`) is kept with the stop, and taken off only when Telegram, Discord or
//! a browser has taken the message: tried again with a growing wait, and after a restart. Twice, where the server stops
//! between the two; never not at all.
//!
//! **Never an order**: nothing here reaches a broker.

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tradoor_edgelab::data::{day_of_ms, day_str, parse_day};

use super::context::{Found, Kind, Prices};
use super::holding::{dhan_today, Holdings, Seen, Sources, MOVED};
use super::stops::{All, Stop, Stops, Today};
use crate::splits;

/// The minute of India's day from which its own close is in: the broker's closing prices are taken at 16:10.
const IN_FROM: i64 = 16 * 60 + 30;
const EVERY: Duration = Duration::from_secs(300);
/// The waits after a message nobody took, in minutes; the last one over and over.
const WAITS: [i64; 6] = [5, 10, 20, 40, 60, 120];
/// A corrected close can move a crossing by this many days and still be the one told of; an action's day likewise.
const SAME: i64 = 5;
/// Stocks in one message: a chat takes some 3,500 letters.
const A_MESSAGE: usize = 10;
/// A close under this share of the day before's is no day's trading: NSE's bands stop most stocks at 20%.
const FALL: f64 = 0.65;
/// A dividend of this share of the price is no ordinary one.
const LARGE: f64 = 0.05;
/// A tradebook this many trading days behind is said in a message.
const BEHIND: usize = 5;
/// An average this near is the same one: a split's parts of a share.
const ALIKE: f64 = 2e-4;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Trail {
    /// Percent under the average, and under the highest close since.
    pub first: f64,
    pub trail: f64,
    /// His average price, in the terms of the stop's own (`Stop::on`, `Stop::base`).
    pub avg: f64,
    /// The first buy of the shares held, `YYYY-MM-DD`; the day it was set where nobody said.
    #[serde(default)]
    pub since: String,
    /// The last close held when it was set, or his average changed: only later ones are told of.
    #[serde(default)]
    pub from: String,
    /// It was under the level then already, and he knew.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub known: bool,
    /// The crossings noted, by day.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub told: Vec<String>,
    /// What is still to be said, until somebody has taken it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tell: Vec<Note>,
    /// Nothing is held any more, since `gone_on`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub gone_on: String,
    /// The last close held when he last kept it: what is odd before it he has seen.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kept: String,
    /// The odd days he has settled.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settled: Vec<Settled>,
    /// The odd day noted.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub odd: String,
    /// The last close it was held against.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub checked: String,
    /// Shares of it are in his tradebook, and what Dhan last said of it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub book: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dhan: Option<Seen>,
    /// The day a page's average is of: sent with one set, kept no longer.
    #[serde(default, skip_serializing)]
    pub terms: Option<String>,
}

/// One thing to be said: a close `under`, one that was not after all (`over`), a price to `check`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub kind: String,
    pub day: String,
    #[serde(default)]
    pub close: f64,
    #[serde(default)]
    pub level: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub words: String,
}

/// An odd day as he settled it: `factor` what the prices of before it are scaled by (1: a real fall, or one the exchange
/// has scaled for); `dhan`, Dhan's average then, which is scaled only as long as Dhan has not done so.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settled {
    pub day: String,
    pub factor: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dhan: Option<f64>,
}

impl Trail {
    pub fn check(&self) -> Result<(), &'static str> {
        let percent = |v: f64| v.is_finite() && (1.0..=90.0).contains(&v);
        if !percent(self.first) || !percent(self.trail) || !(self.avg.is_finite() && self.avg > 0.0 && self.avg < 1e9) {
            return Err("a trailing stop is 1 to 90 percent under a price above zero");
        }
        Ok(())
    }
}

/// A close at or under the level it was held against.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Under {
    pub day: i64,
    pub close: f64,
    pub level: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Walk {
    /// Where the next close is held against.
    pub level: f64,
    /// The highest close since, and its day.
    pub high: Option<(i64, f64)>,
    /// The first close at or under it: when it would have sold.
    pub sold: Option<Under>,
    /// Each time it went under after `from`, oldest first.
    pub crossed: Vec<Under>,
    /// Whether the last close is under.
    pub under: bool,
}

fn paise(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// The rule over a stock's closes (day and price, oldest first), in today's shares; `avg` too. Pure: web lib/trail does the same.
pub fn walk(t: &Trail, avg: f64, closes: &[(i64, f64)]) -> Walk {
    let since = parse_day(&t.since).unwrap_or(i64::MIN);
    let from = parse_day(&t.from).unwrap_or(i64::MIN);
    let first = avg * (1.0 - t.first / 100.0);
    let mut w = Walk { level: paise(first), high: None, sold: None, crossed: Vec::new(), under: false };
    // Under before `from`: known only where he was told so.
    let mut was = t.known;
    for &(day, close) in closes.iter().filter(|c| c.0 >= since && c.1 > 0.0) {
        if w.high.is_none_or(|h| close > h.1) {
            w.high = Some((day, close));
        }
        w.level = paise(first.max(w.high.map_or(0.0, |h| h.1) * (1.0 - t.trail / 100.0)));
        w.under = close <= w.level;
        let now = Under { day, close, level: w.level };
        if w.under && w.sold.is_none() {
            w.sold = Some(now);
        }
        if day > from {
            if w.under && !was {
                w.crossed.push(now);
            }
            was = w.under;
        }
    }
    w
}

// ---------------------------------------------------------------- what is read

/// Everything a look is held against, read once.
pub struct World<'a> {
    pub prices: &'a dyn Prices,
    pub today: &'a Today,
    pub held: &'a Holdings,
    pub trading: &'a dyn Fn(i64) -> bool,
    pub now: i64,
}

impl World<'_> {
    fn day(&self) -> i64 {
        day_of_ms(self.now)
    }

    pub fn found(&self, s: &Stop) -> Option<Found> {
        self.prices.find(&[(s.symbol.clone(), s.isin.clone())])
    }

    /// What the prices of a day are scaled by to be of today's shares.
    fn since(&self, symbol: &str, day: i64) -> f64 {
        (self.today)(symbol).map_or(1.0, |(a, own)| splits::carried(&a, own, self.day(), 1e6, day, &[]) / 1e6)
    }

    /// The bars are of before an ex-date until its evening: what brings them to its shares.
    fn due(&self, symbol: &str) -> f64 {
        (self.today)(symbol).map_or(1.0, |(a, own)| splits::carried(&a, own, self.day(), 1e6, a.built, &a.done) / 1e6)
    }

    /// The last trading day before today: its prices should be in.
    pub fn expected(&self) -> Option<i64> {
        (1..=15).map(|n| self.day() - n).find(|d| (self.trading)(*d))
    }

    /// The tradebook's last day, where it is many trading days behind.
    fn behind(&self) -> Option<i64> {
        let last = self.held.book?;
        ((last + 1..self.day()).filter(|d| (self.trading)(*d)).count() > BEHIND).then_some(last)
    }
}

/// The last day whose prices are in by the clock, whether or not it was a trading day.
pub fn last_in(now: i64) -> i64 {
    let day = day_of_ms(now);
    let minute = (now + tradoor_engine::price::IST_OFFSET_MS).rem_euclid(86_400_000) / 60_000;
    if minute >= IN_FROM { day } else { day - 1 }
}

/// A stock's closes that are in, oldest first, in today's shares; an odd day settled as an adjustment scales those before it.
pub fn closes(symbol: &str, settled: &[Settled], w: &World) -> Vec<(i64, f64)> {
    let (last, due) = (last_in(w.now), w.due(symbol));
    w.prices.bars(symbol).into_iter().filter(|b| b.day <= last).map(|b| (b.day, b.close * due * scaled(settled, b.day))).collect()
}

fn scaled(settled: &[Settled], day: i64) -> f64 {
    settled.iter().filter(|x| parse_day(&x.day).is_some_and(|d| d > day)).map(|x| x.factor).product()
}

/// A day whose prices cannot be held against those before it as they are.
#[derive(Clone, Debug, PartialEq)]
pub struct Odd {
    pub day: i64,
    pub words: String,
    /// What it was as an adjustment, where nobody has scaled for it yet; none where the exchange has.
    pub factor: Option<f64>,
}

/// The rupees a share of a dividend's purpose, all of them together.
fn dividend(purpose: &str) -> f64 {
    let p = purpose.to_ascii_uppercase();
    if !p.contains("DIV") {
        return 0.0;
    }
    let mut sum = 0.0;
    for part in p.split("RS").skip(1).chain(p.split("RE ").skip(1)) {
        let n: String = part.trim_start_matches([' ', '.', '-', ':']).chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        sum += n.trim_end_matches('.').parse::<f64>().unwrap_or(0.0);
    }
    sum
}

/// The first odd day since the first buy that he has not seen.
fn odd(t: &Trail, found: &Found, w: &World) -> Option<Odd> {
    let day = |s: &str| parse_day(s).unwrap_or(i64::MIN);
    let after = day(&t.since).max(day(&t.kept));
    let settled = |d: i64| t.settled.iter().any(|x| (day(&x.day) - d).abs() <= SAME);
    let purposes = w.prices.purposes(&found.symbol);
    let why = |d: i64| {
        let near = purposes.iter().filter(|(x, _)| (x - d).abs() <= SAME).map(|(_, p)| p.to_ascii_uppercase()).collect::<Vec<_>>().join(" ");
        if ["DEMERG", "ARRANGEMENT", "AMALGAM"].iter().any(|x| near.contains(x)) { "a demerger" } else if near.contains("RIGHT") { "a rights issue" } else { "" }
    };
    let mut out: Vec<Odd> = Vec::new();
    for e in found.events.iter().filter(|e| e.kind == Kind::Other && (1.0 - e.factor).abs() > MOVED) {
        let words = Some(why(e.day)).filter(|x| !x.is_empty()).unwrap_or("the exchange adjusted its prices");
        out.push(Odd { day: e.day, words: words.into(), factor: None });
    }
    let last = last_in(w.now);
    let bars = w.prices.bars(&found.symbol);
    for b in bars.windows(2).filter(|b| b[1].day > after && b[1].day <= last && b[0].close > 0.0) {
        let (d, f) = (b[1].day, b[1].close / b[0].close);
        if out.iter().any(|o| (o.day - d).abs() <= SAME) {
            continue;
        }
        // In the shares of its own day, as the dividend was paid on.
        let of_then = found.events.iter().filter(|e| e.day > d).map(|e| e.factor).product::<f64>();
        let paid = purposes.iter().filter(|(x, _)| *x > b[0].day && *x <= d).map(|(_, p)| dividend(p)).sum::<f64>() * of_then;
        if paid >= b[0].close * LARGE && paid < b[0].close {
            out.push(Odd { day: d, words: format!("a dividend of {:.0}% of its price", paid / b[0].close * 100.0), factor: Some(1.0 - paid / b[0].close) });
        } else if f < FALL {
            let words = match why(d) { "" => format!("it closed {:.0}% lower in a day", (1.0 - f) * 100.0), known => known.into() };
            out.push(Odd { day: d, words, factor: Some(f) });
        }
    }
    out.into_iter().filter(|o| o.day > after && o.day <= last && !settled(o.day)).min_by_key(|o| o.day)
}

// ---------------------------------------------------------------- what he holds

/// His shares of a stock as the server can tell.
#[derive(Clone, Debug, PartialEq)]
enum Now {
    /// It cannot, and why.
    Unknown(&'static str),
    /// None, for certain.
    None,
    Held { avg: f64, since: Option<i64>, entry: Option<i64>, book: bool, dhan: Option<Seen>, unsure: bool },
}

fn code(isin: &str) -> &str {
    isin.strip_prefix("INE").map_or(isin, |_| isin.get(..9).unwrap_or(isin))
}

fn holds(key: &str, s: &Stop, t: &Trail, found: &Found, w: &World) -> Now {
    if w.held.broken {
        return Now::Unknown("your tradebook could not be read");
    }
    let open = w.held.open.get(key).or_else(|| w.held.open.values().find(|o| o.market.as_deref() == Some(&found.symbol)));
    let since = |d: i64| w.since(&found.symbol, d);
    let part = match &w.held.dhan {
        None => t.dhan.clone().map(|x| { let f = parse_day(&x.day).map_or(1.0, since); (x.qty / f, x.avg * f, x, false) }),
        Some(d) => {
            let row = d.rows.iter().find(|(m, isin, ..)| m.as_deref().is_some_and(|m| m.strip_prefix("index:") == Some(&found.symbol)) || (isin.starts_with("INE") && code(isin) == code(&s.isin)));
            dhan_today(t.dhan.as_ref(), row.map(|r| (r.2, r.3)), d.day, (w.trading)(d.day), since).map(|p| (p.qty, p.avg, p.seen, p.unsure))
        }
    };
    if open.is_none() && part.is_none() {
        return match (t.book, &t.dhan) {
            (true, _) if w.held.book.is_none() => Now::Unknown("there is no tradebook here any more"),
            (false, None) => Now::Unknown("it is not in your tradebook or your Dhan account here"),
            _ => Now::None,
        };
    }
    let due = w.due(&found.symbol);
    let (mut qty, mut cost) = (0.0, 0.0);
    for l in open.iter().flat_map(|o| &o.lots) {
        // As the chart's prices of that day are: for a demerger too, once he has seen it.
        let adjusted = found.events.iter().filter(|e| e.kind == Kind::Other && e.day > l.day).map(|e| e.factor).product::<f64>() * scaled(&t.settled, l.day);
        qty += l.qty / due;
        cost += l.qty * l.price * adjusted;
    }
    let seen = part.map(|(q, avg, seen, unsure)| {
        let settled = t.settled.iter().filter(|x| x.dhan.is_some_and(|a| (a / seen.avg - 1.0).abs() < 0.005)).map(|x| x.factor).product::<f64>();
        qty += q;
        cost += q * avg * settled;
        (seen, unsure)
    });
    if qty <= 0.0 {
        return Now::None;
    }
    Now::Held {
        avg: cost / qty,
        since: open.map(|o| o.lots[0].day),
        // With Dhan's shares beside them, nobody says when it was begun.
        entry: open.filter(|_| seen.is_none()).map(|o| o.entry),
        book: open.is_some(),
        unsure: seen.as_ref().is_some_and(|x| x.1),
        dhan: seen.map(|x| x.0),
    }
}

// ---------------------------------------------------------------- the look

/// How a stop stands after a look: what the page is told besides.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub walk: Option<Walk>,
    pub odd: Option<Odd>,
    pub last: Option<(i64, f64)>,
    pub avg: f64,
    /// Why it was not held against a close it should have been.
    pub late: Option<String>,
    /// What is uncertain of the average, in words.
    pub note: Option<String>,
}

fn date(day: i64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let s = day_str(day);
    let month = s[5..7].parse::<usize>().unwrap_or(1);
    format!("{} {} {}", s[8..].trim_start_matches('0'), MONTHS[(month - 1) % 12], &s[..4])
}

/// The crossings and corrections nobody has noted yet, into `t.told` and `t.tell`.
fn note(t: &mut Trail, w: &Walk, avg: f64, closes: &[(i64, f64)]) {
    let from = parse_day(&t.from).unwrap_or(i64::MIN);
    let told: Vec<i64> = t.told.iter().filter_map(|d| parse_day(d)).collect();
    let mut moved: Vec<i64> = told.iter().copied().filter(|d| *d > from && !w.crossed.iter().any(|c| c.day == *d) && closes.iter().any(|c| c.0 == *d)).collect();
    for c in w.crossed.iter().filter(|c| !told.contains(&c.day)) {
        t.told.push(day_str(c.day));
        match moved.iter().position(|d| (c.day - d).abs() <= SAME) {
            // One a corrected close moved by a day or two, both seen in one look: the same fall.
            Some(i) => {
                let old = day_str(moved.remove(i));
                t.told.retain(|d| *d != old);
            }
            None => t.tell.push(Note { kind: "under".into(), day: day_str(c.day), close: c.close, level: c.level, words: String::new() }),
        }
    }
    for d in moved {
        let day = day_str(d);
        t.told.retain(|x| *x != day);
        // Not said yet: nothing to take back.
        let waiting = t.tell.len();
        t.tell.retain(|n| n.kind != "under" || n.day != day);
        if t.tell.len() == waiting {
            let upto: Vec<(i64, f64)> = closes.iter().copied().filter(|c| c.0 <= d).collect();
            t.tell.push(Note { kind: "over".into(), day, close: upto.last().map_or(0.0, |c| c.1), level: walk(t, avg, &upto).level, words: String::new() });
        }
    }
}

/// A trailing stop held against what is known now: its crossings noted, his average followed, its level set.
pub fn update(key: &str, s: &mut Stop, w: &World) -> State {
    let mut out = State::default();
    let Some(mut t) = s.trail.clone() else { return out };
    let factor = s.factor(w.prices, w.today, w.now);
    out.avg = t.avg * factor;
    let expected = w.expected();
    let Some(found) = w.found(s) else {
        out.late = expected.filter(|e| parse_day(&t.checked).is_none_or(|c| c < *e)).map(|_| "this stock is not among those whose prices are kept here".into());
        out.walk = Some(walk(&t, out.avg, &[]));
        return out;
    };
    let all = closes(&found.symbol, &t.settled, w);
    out.last = all.last().copied();
    let upto = |odd: &Option<Odd>| all.iter().copied().filter(|c| odd.as_ref().is_none_or(|o| c.0 < o.day)).collect::<Vec<_>>();
    out.odd = odd(&t, &found, w);
    let mut before = walk(&t, out.avg, &upto(&out.odd));
    if !t.gone {
        note(&mut t, &before, out.avg, &upto(&out.odd));
        if let Some(o) = &out.odd
            && parse_day(&t.odd).is_none_or(|d| (d - o.day).abs() > SAME)
        {
            t.odd = day_str(o.day);
            t.tell.push(Note { kind: "check".into(), day: t.odd.clone(), close: 0.0, level: 0.0, words: o.words.clone() });
        }
    }

    let held = holds(key, s, &t, &found, w);
    match held {
        Now::Unknown(why) => out.note = Some(format!("{why}: it goes by the average it was set with")),
        Now::None if t.gone => {}
        Now::None => (t.gone, t.gone_on) = (true, day_str(w.day())),
        Now::Held { avg, since, entry, book, dhan, unsure } => {
            let begun = parse_day(&t.since);
            let another = entry.zip(begun).is_some_and(|(e, s)| e > s);
            let same = !another
                && (entry.is_some() || dhan.as_ref().zip(t.dhan.as_ref()).is_some_and(|(a, b)| {
                    let f = parse_day(&b.day).zip(parse_day(&a.day)).map_or(1.0, |(b, a)| w.since(&found.symbol, b) / w.since(&found.symbol, a));
                    (a.qty * f / b.qty - 1.0).abs() < 0.002 && (a.avg / f / b.avg - 1.0).abs() < 0.005
                }));
            if t.gone && !same {
                // Another position, or nobody can say: asleep until he sets it.
            } else if another {
                (t.gone, t.gone_on) = (true, day_str(w.day()));
            } else {
                let earlier = since.filter(|d| begun.is_none_or(|s| *d < s));
                if t.gone || earlier.is_some() || (avg / out.avg - 1.0).abs() > ALIKE {
                    // From here on by the new one: what was crossed by the old is noted above.
                    if let Some(d) = earlier {
                        t.since = day_str(d);
                    }
                    (t.gone, t.gone_on, t.avg) = (false, String::new(), avg);
                    (s.on, s.base) = terms(&found.symbol, avg, w);
                    (t.from, t.known) = (last_held(&all, w), before.under);
                    out.avg = avg;
                }
                (t.book, t.dhan) = (book, dhan);
                if unsure {
                    out.note = Some("it split in the last days, and Dhan’s average may still be of before it: check it".into());
                }
            }
        }
    }

    before = walk(&t, out.avg, &upto(&out.odd));
    if let Some(l) = out.last {
        t.checked = day_str(l.0);
    }
    if let Some(e) = expected.filter(|e| out.last.is_none_or(|l| l.0 < *e)) {
        out.late = Some(out.last.map_or("there are no prices of it here".into(), |l| format!("its prices of {} have not come: the last here are of {}", date(e), date(l.0))));
    }
    let factor = Stop { trail: None, ..s.clone() }.factor(w.prices, w.today, w.now);
    if factor > 0.0 {
        s.price = before.level / factor;
    }
    out.walk = Some(before);
    s.trail = Some(t);
    out
}

/// The day of the last close held, whatever the clock says; with none, the day before today, so that today's is told.
fn last_held(closes: &[(i64, f64)], w: &World) -> String {
    day_str(closes.last().map_or(w.day() - 1, |c| c.0))
}

/// How a price of today's shares is put down.
fn terms(symbol: &str, price: f64, w: &World) -> (String, Vec<splits::Action>) {
    (w.today)(symbol).map_or((day_str(w.day()), Vec::new()), |(a, own)| {
        let put = splits::today_s(&a, own, w.day(), price, None);
        (day_str(put.basis), put.base)
    })
}

/// A trailing stop as it is set. His average is the server's own where it can tell; else the page's, in the shares of the day
/// the page says it is of. An error where that cannot be told and a split lately could make it five times what it is.
pub fn begin(key: &str, s: &mut Stop, w: &World) -> Result<(), String> {
    let Some(asked) = s.trail.take() else { return Ok(()) };
    let day = w.day();
    let mut t = Trail { first: asked.first, trail: asked.trail, avg: asked.avg, since: asked.since.clone(), ..Trail::default() };
    if parse_day(&t.since).is_none_or(|d| d > day) {
        t.since = day_str(day);
    }
    (s.on, s.base) = (day_str(day), Vec::new());
    if let Some(found) = w.found(s) {
        t.from = last_held(&closes(&found.symbol, &[], w), w);
        match holds(key, s, &t, &found, w) {
            Now::Held { avg, since, book, dhan, .. } => {
                (t.avg, t.book, t.dhan) = (avg, book, dhan);
                if let Some(d) = since {
                    t.since = day_str(d);
                }
            }
            _ => {
                let said = asked.terms.as_deref().and_then(parse_day);
                match (said, (w.today)(&found.symbol)) {
                    (Some(d), _) => t.avg = asked.avg * w.since(&found.symbol, d),
                    (None, Some((a, _))) if splits::may_be_stale(&a, day) => return Err("this page does not say whether its average is of before the split: load it again".into()),
                    _ => {}
                }
            }
        }
        (s.on, s.base) = terms(&found.symbol, t.avg, w);
        t.known = walk(&t, t.avg, &closes(&found.symbol, &[], w)).under;
    } else {
        t.from = day_str(day - 1);
    }
    t.kept = t.from.clone();
    s.trail = Some(t);
    update(key, s, w);
    Ok(())
}

/// Kept again after an odd day: `real`, it was a fall; else an adjustment, the prices before it scaled as it says.
pub fn settle(key: &str, s: &mut Stop, real: bool, w: &World) {
    let Some(found) = w.found(s) else { return };
    let Some(t) = s.trail.as_mut() else { return };
    let Some(o) = odd(t, &found, w) else { return };
    let factor = o.factor.filter(|_| !real).unwrap_or(1.0);
    t.settled.push(Settled { day: day_str(o.day), factor, dhan: t.dhan.as_ref().map(|d| d.avg) });
    t.avg *= factor;
    t.odd = String::new();
    t.tell.retain(|n| n.kind != "check");
    // What he has just looked at is known; the next odd day, if there is one, is not.
    let all = closes(&found.symbol, &t.settled, w);
    t.from = last_held(&all, w);
    t.known = false;
    update(key, s, w);
    let factor = Stop { trail: None, ..s.clone() }.factor(w.prices, w.today, w.now);
    let t = s.trail.as_mut().expect("it has one");
    let under = walk(t, t.avg * factor, &all).under;
    (t.from, t.known) = (last_held(&all, w), under);
}

// ---------------------------------------------------------------- the telling

/// One stock's notes as they go into a message.
#[derive(Clone, Debug, PartialEq)]
pub struct Say {
    pub key: String,
    pub symbol: String,
    pub notes: Vec<Note>,
    pub last: Option<(i64, f64)>,
    pub level: f64,
    pub under: bool,
    /// The tradebook its average is of, where it is behind.
    pub behind: Option<i64>,
}

/// Every trailing stop looked at; what waits to be said.
pub fn look(all: &mut All, w: &World) -> Vec<Say> {
    let mut out = Vec::new();
    for (key, s) in all.iter_mut() {
        let state = update(key, s, w);
        let Some(t) = s.trail.as_ref().filter(|t| !t.tell.is_empty()) else { continue };
        let walk = state.walk.as_ref();
        out.push(Say {
            key: key.clone(),
            symbol: if s.symbol.is_empty() { key.clone() } else { s.symbol.clone() },
            notes: t.tell.clone(),
            last: state.last.filter(|_| state.odd.is_none()),
            level: walk.map_or(0.0, |w| w.level),
            under: walk.is_some_and(|w| w.under),
            behind: w.behind().filter(|_| t.book),
        });
    }
    out
}

/// Said: taken off, a note added meanwhile left.
pub fn said(all: &mut All, list: &[Say]) {
    for x in list {
        if let Some(t) = all.get_mut(&x.key).and_then(|s| s.trail.as_mut()) {
            t.tell.retain(|n| !x.notes.contains(n));
        }
    }
}

/// The message, without what is held or what it is worth: a chat is read over shoulders.
pub fn words(list: &[Say]) -> String {
    let mut lines: Vec<String> = Vec::new();
    for x in list {
        let day = |n: &Note| parse_day(&n.day).map_or(n.day.clone(), date);
        for n in x.notes.iter().filter(|n| n.kind == "check") {
            lines.push(format!("🟠 {}: price adjusted or unusual on {} ({}). Check this stop: it is on hold, and says nothing of closes under it, until you keep it again.", x.symbol, day(n), n.words));
        }
        for n in x.notes.iter().filter(|n| n.kind == "over") {
            lines.push(format!("🟢 Correction: {} closed at {:.2} on {} by the final figures, over your trailing stop of {:.2}, not under it.", x.symbol, n.close, day(n), n.level));
        }
        let under: Vec<&Note> = x.notes.iter().filter(|n| n.kind == "under").collect();
        let Some(n) = under.last() else { continue };
        let mut s = format!("🔴 {} closed at {:.2} on {}, under your trailing stop of {:.2}.", x.symbol, n.close, day(n), n.level);
        if under.len() > 1 {
            s.push_str(&format!(" It had gone under it before in the days since the last word ({}×).", under.len() - 1));
        }
        if let Some((d, c)) = x.last.filter(|l| parse_day(&n.day).is_some_and(|d| l.0 > d)) {
            s.push_str(&format!(" Its last close, {c:.2} on {}, is {} it ({:.2}).", date(d), if x.under { "still under" } else { "back over" }, x.level));
        }
        if let Some(d) = x.behind {
            s.push_str(&format!(" By your tradebook up to {}: what you sold after it is not known here.", date(d)));
        }
        lines.push(s);
    }
    format!("{}\nYour own plan, checked on the close. Nothing was sold and no order was sent.", lines.join("\n"))
}

/// Sends a message to the owner; whether anything took it.
pub type Sender = Arc<dyn Fn(String) -> tradoor_brokers::BoxFuture<'static, bool> + Send + Sync>;

/// When a message nobody took is tried again.
#[derive(Default)]
pub struct Tries {
    failed: usize,
    next: i64,
}

/// What waits is sent, if its time has come; what was taken is taken off.
pub async fn send(stops: &Arc<Stops>, waiting: Vec<Say>, sender: &Sender, tries: &mut Tries, now: i64) {
    if waiting.is_empty() || now < tries.next {
        return;
    }
    for part in waiting.chunks(A_MESSAGE) {
        if !sender(words(part)).await {
            let wait = WAITS[tries.failed.min(WAITS.len() - 1)];
            (tries.failed, tries.next) = (tries.failed + 1, now + wait * 60_000);
            tracing::warn!(stops = waiting.len(), minutes = wait, "nobody took a trailing stop's message: tried again");
            return;
        }
        let (s, part) = (stops.clone(), part.to_vec());
        if let Ok(Err(e)) = tokio::task::spawn_blocking(move || s.change(|all| said(all, &part))).await {
            tracing::warn!(error = %e, "a trailing stop's message was sent, and could not be noted: it will be sent again");
        }
    }
    *tries = Tries::default();
}

/// Looks at the closes and sends what is to be said, for as long as the server runs.
pub async fn watch(stops: Arc<Stops>, prices: Arc<dyn Prices>, today: Today, sources: Sources, sender: Sender) {
    let mut tries = Tries::default();
    loop {
        tokio::time::sleep(EVERY).await;
        let now = tradoor_store::now_ms();
        let (s, p, t, o) = (stops.clone(), prices.clone(), today.clone(), sources.clone());
        // Written only where something changed.
        match tokio::task::spawn_blocking(move || {
            if !s.all()?.values().any(|x| x.trail.is_some()) {
                return Ok(Vec::new());
            }
            s.with(p.as_ref(), &t, &o, now, &[], |all, w| look(all, w)).map(|(_, waiting)| waiting)
        })
        .await
        {
            Ok(Ok(waiting)) => send(&stops, waiting, &sender, &mut tries, now).await,
            Ok(Err::<_, String>(e)) => tracing::warn!(error = %e, "the trailing stops could not be looked at"),
            Err(e) => tracing::warn!(error = %e, "the look at the trailing stops failed"),
        }
    }
}

#[cfg(test)]
mod tests;
