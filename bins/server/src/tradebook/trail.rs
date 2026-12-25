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
//! **One scale** ([`Scales`]): every price here, close, buy or average, is brought to today's before two are held against each
//! other. A split changes the shares; for a rights issue or a demerger the exchange scales past prices, not what he paid, so
//! that is done here; an average that is kept is kept with the product of all that was in it.
//!
//! **On hold** ([`Odd`]): after a rights issue or a demerger, or a fall of more than 35% in a day that nobody has recorded a
//! reason for, one word that the price was adjusted or is unusual, again each week, until he keeps the stop again. Meanwhile
//! it is reckoned as an adjustment, the lower of the two levels: a close under that is under both, and is told all the same.
//! What he settled as an adjustment gives way to the exchange's own figure once it records one near that day.
//!
//! **A dividend** is money he got. One of 5% of the price or more takes the level, the average and the earlier closes down
//! by as much, and the page says so; no hold, since there is nothing to ask. A smaller one is left: it is less than two
//! common days, and the level stays the one the chart shows.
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
use super::holding::{dhan_today, Around, Holdings, Moved, Seen, Sources, MOVED};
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
/// A dividend of this share of the price takes the level down with it.
const LARGE: f64 = 0.05;
/// A tradebook this many trading days behind is said in a message.
const BEHIND: usize = 5;
/// An average this near is the same one: a split's parts of a share.
const ALIKE: f64 = 2e-4;
/// A close this near its level, looked at before, is on the side it was: scaled prices are rounded.
const EDGE: f64 = 5e-4;
/// Days between two words on a stop on hold.
const REMIND: i64 = 7;
/// The same dividend again within this many days is the first one put off: a quarter's next is some ninety on.
const POSTPONED: i64 = 45;
/// Trading days without a price before that is told.
const SILENT: usize = 3;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Trail {
    /// Percent under the average, and under the highest close since.
    pub first: f64,
    pub trail: f64,
    /// His average price, and the product of every adjustment since `since` that is in it.
    pub avg: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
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
    /// The last odd day noted, and when a word of one was.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub odd: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reminded: String,
    /// The last close held when it was told that no more come.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub silent: String,
    /// The large dividends counted at the last look, by ex-date and share of the price: one read otherwise since is no fall.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paid: Option<Vec<(String, f64)>>,
    /// Set on Dhan's shares days after a split, whose average may be of before it: since when.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unsure: String,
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

/// One thing to be said: a close `under`, one that was not after all (`over`), a price to `check`, prices that have stopped (`silent`).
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

/// An odd day as he settled it: `factor` what the prices of before it are scaled by (1: a real fall, or one the exchange has scaled for).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settled {
    pub day: String,
    pub factor: f64,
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

/// A stock's closes that are in, oldest first, in today's shares; `more` scales those of before a day besides.
pub fn closes(symbol: &str, more: &[(i64, f64)], w: &World) -> Vec<(i64, f64)> {
    let (last, due) = (last_in(w.now), w.due(symbol));
    w.prices.bars(symbol).into_iter().filter(|b| b.day <= last).map(|b| (b.day, b.close * due * after(more, b.day))).collect()
}

/// What a price of `day` is scaled by for all that came after it.
fn after(list: &[(i64, f64)], day: i64) -> f64 {
    list.iter().filter(|x| x.0 > day).map(|x| x.1).product()
}

/// What brings the prices of a stock to today's, by who has done it already.
#[derive(Clone, Debug, Default, PartialEq)]
struct Scales {
    /// In the bars, and in the tradebook's lots: splits, bonuses and consolidations.
    splits: Vec<(i64, f64)>,
    /// In the bars alone: rights issues, demergers.
    others: Vec<(i64, f64)>,
    /// In neither: what he settled, what is odd and not settled, large dividends.
    ours: Vec<(i64, f64)>,
    /// Listed and in by today, in no bar yet.
    due: f64,
    /// The dividends of `ours`, for the page: ex-date and share of the price.
    dividends: Vec<(i64, f64)>,
}

impl Scales {
    /// For a price that is of the bars' shares and nothing else: a buy.
    fn paid(&self, day: i64) -> f64 {
        after(&self.others, day) * after(&self.ours, day)
    }
    /// All of it since a day.
    fn all(&self, day: i64) -> f64 {
        after(&self.splits, day) * self.paid(day) * self.due
    }
}

/// A day whose prices cannot be held against those before it as they are.
#[derive(Clone, Debug, PartialEq)]
pub struct Odd {
    pub day: i64,
    pub words: String,
    /// What it was as an adjustment, where nobody has scaled for it yet; none where the exchange has.
    pub factor: Option<f64>,
}

/// What a dividend is called: two of one stock on one day are two only where they are called differently.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Named {
    /// `DIV`, and nothing more: mostly the final one.
    Plain,
    Interim,
    Final,
    Special,
}

/// A notice in its parts: words of letters alone, numbers (whether a dot stands right before one, and a space before that), signs.
#[derive(Debug)]
enum Part {
    Word(String),
    Number { v: f64, digits: i32, dot: bool, apart: bool },
    Sign(char),
}

fn parts_of(purpose: &str) -> Vec<Part> {
    let c: Vec<char> = purpose.to_ascii_uppercase().chars().collect();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < c.len() {
        let from = i;
        if c[i].is_ascii_alphabetic() {
            while i < c.len() && c[i].is_ascii_alphabetic() {
                i += 1;
            }
            out.push(Part::Word(c[from..i].iter().collect()));
        } else if c[i].is_ascii_digit() {
            while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.' && c.get(i + 1).is_some_and(char::is_ascii_digit) && !c[from..i].contains(&'.')) {
                i += 1;
            }
            let dot = from > 0 && c[from - 1] == '.';
            let v = c[from..i].iter().collect::<String>().parse().unwrap_or(0.0);
            out.push(Part::Number { v, digits: (i - from) as i32, dot, apart: dot && from > 1 && c[from - 2] == ' ' });
        } else {
            if c[i] != ' ' {
                out.push(Part::Sign(c[i]));
            }
            i += 1;
        }
    }
    out
}

/// A dividend's word, with its name where that is in it: `DIVIDEND`, `DIV`, `DV`, `INTDIV`, `INTDV`, `SPDV`, `FNLDIV`.
fn dividend_word(w: &str) -> Option<Named> {
    let name = ["DIVIDENDS", "DIVIDEND", "DIVD", "DIV", "DV"].iter().find_map(|end| w.strip_suffix(end))?;
    match name {
        "" => Some(Named::Plain),
        "INT" | "INTR" | "INTERIM" | "IN" => Some(Named::Interim),
        "F" | "FN" | "FNL" | "FIN" | "FINAL" => Some(Named::Final),
        "S" | "SP" | "SPL" | "SPC" | "SPCL" | "SPEC" | "SPECIAL" => Some(Named::Special),
        _ => None,
    }
}

/// A notice's dividends, in rupees a share. The names come first and then as many amounts, one after the other or all
/// together: `SPL DIV - RS 45 / INTDIV RS 9.50`, `INTDV/SPDV RS 19 & RS 10`, `AGM/DIV/SPDV - RS 4 & 8`. None of the rupees
/// of a split, a bonus or a rights issue.
fn dividends(purpose: &str) -> Vec<(Named, f64)> {
    let parts = parts_of(purpose);
    let word = |i: usize| match parts.get(i) { Some(Part::Word(w)) => w.as_str(), _ => "" };
    let mut out = Vec::new();
    // The names since the last amount, and the amounts since the last name.
    let (mut names, mut amounts): (Vec<Named>, Vec<f64>) = (Vec::new(), Vec::new());
    let mut close = |names: &mut Vec<Named>, amounts: &mut Vec<f64>| {
        // `DIVIDEND - FINAL RS 5`: one, by its name.
        if names.len() > amounts.len() && names.iter().any(|n| *n != Named::Plain) {
            names.retain(|n| *n != Named::Plain);
        }
        let last = names.last().copied().unwrap_or(Named::Plain);
        out.extend(amounts.drain(..).enumerate().map(|(i, a)| (names.get(i).copied().unwrap_or(last), a)));
        names.clear();
    };
    // Whether what is being named is a dividend; a name without its word yet (`FINAL + SPL DIV`); the last amount's place.
    let (mut ours, mut named, mut after) = (false, false, None::<usize>);
    for (i, part) in parts.iter().enumerate() {
        match part {
            Part::Word(w) => {
                let name = match w.as_str() {
                    "INT" | "INTERIM" => Some(Named::Interim),
                    "FIN" | "FNL" | "FINAL" => Some(Named::Final),
                    "SPL" | "SPEC" | "SPCL" | "SPECIAL" => Some(Named::Special),
                    _ => None,
                };
                let stem = w.strip_suffix("RS").filter(|s| dividend_word(s).is_some()).unwrap_or(w);
                let split = i > 0 && (word(i - 1) == "SUB" || i > 1 && word(i - 2) == "SUB" && matches!(parts[i - 1], Part::Sign('-')));
                if let Some(kind) = name.or_else(|| dividend_word(stem).filter(|_| !split)) {
                    if !amounts.is_empty() {
                        close(&mut names, &mut amounts);
                    }
                    if name.is_some() || kind != Named::Plain || !named {
                        names.push(kind);
                    }
                    named = name.is_some();
                    ours |= name.is_none();
                } else if ["SPLT", "SPLIT", "SUBDIV", "FACE", "RIGHT", "RGHT", "PRM", "PREM", "CONSOL", "CNSL"].iter().any(|x| w.contains(x)) || split || w == "SUB" || w.starts_with("BONUS") && names.is_empty() | !amounts.is_empty() {
                    close(&mut names, &mut amounts);
                    (ours, named) = (false, false);
                }
            }
            Part::Number { v, digits, dot, apart } => {
                if !ours || *v <= 0.0 || matches!(parts.get(i + 1), Some(Part::Sign(':' | '%'))) {
                    continue;
                }
                // `RS 5`, `RS. - 5`, `RE.1`; or, after an amount, `& 8`.
                let mut at = i;
                while at > 0 && matches!(parts[at - 1], Part::Sign('.' | '-' | ':')) {
                    at -= 1;
                }
                let coin = at.checked_sub(1).map_or("", word);
                let rupees = matches!(coin, "RS" | "RE" | "INR") || coin.strip_suffix("RS").is_some_and(|s| dividend_word(s).is_some());
                if rupees {
                    let of = at.checked_sub(2).map_or("", word);
                    let face = matches!(of, "TO" | "FROM" | "FRM" | "FV" | "VALUE") || of == "OF" && (amounts.len() == names.len() || at > 2 && matches!(word(at - 3), "SHARE" | "SHARES" | "SH" | "VALUE" | "FV" | "EACH"));
                    if face {
                        continue;
                    }
                } else {
                    let between = |a: usize| parts[a + 1..i].iter().filter(|p| !matches!(p, Part::Sign('/' | '-' | '.')) && !matches!(p, Part::Word(w) if matches!(w.as_str(), "PER" | "SH" | "SHARE" | "PS" | "PERSH" | "PERSHARE"))).collect::<Vec<_>>();
                    let joined = after.is_some_and(|a| matches!(between(a)[..], [Part::Sign('&' | '+')]) || matches!(between(a)[..], [Part::Word(w)] if w == "AND"));
                    let ends = match parts.get(i + 1) { None | Some(Part::Sign(_)) => true, Some(Part::Word(w)) => matches!(w.as_str(), "PER" | "PS" | "SH" | "PERSH" | "PERSHARE" | "AND"), _ => false };
                    if amounts.is_empty() || !joined || !ends {
                        continue;
                    }
                }
                // `RS .50` is half a rupee, and so is `RE.50`: `RE` is said of no more than one. `RE.1` is one.
                let small = *dot && (*apart || coin == "RE" && *v > 1.0);
                amounts.push(if small { v / 10f64.powi(*digits) } else { *v });
                after = Some(i);
                named = false;
            }
            Part::Sign(_) => {}
        }
    }
    close(&mut names, &mut amounts);
    out
}

/// A stock's dividends by ex-date, as its notices have them: each once, however often it was announced.
///
/// - **Near one date** they are one announcement, amended or worded twice. Of each name the largest amount counts, and the
///   names together: a special one beside a final is two. A notice of as much as two or more others together is their sum.
///   A plain `DIV` beside an interim or a final one is that one under another name; beside a special one, a dividend of its own.
/// - **The same again within `POSTPONED` days**, by name and amount, is the first one put off: only the later date counts.
///
/// Where the notices cannot tell: an amended amount at another date is two, as an interim and a final weeks apart are; two true
/// ones alike in name and amount within those days are one, and the level stays higher by the first.
fn paid_out(purposes: &[(i64, String)]) -> Vec<(i64, f64)> {
    let mut rows: Vec<(i64, Vec<(Named, f64)>)> = purposes.iter().map(|(d, p)| (*d, dividends(p))).filter(|x| !x.1.is_empty()).collect();
    rows.sort_by_key(|r| r.0);
    let same = |a: f64, b: f64| (a / b - 1.0).abs() < 0.001;
    let total = |r: &[(Named, f64)]| r.iter().map(|x| x.1).sum::<f64>();
    let again = |a: &(i64, Vec<(Named, f64)>), b: &(i64, Vec<(Named, f64)>)| b.0 > a.0 && b.0 - a.0 <= POSTPONED && a.1.len() == b.1.len() && a.1.iter().zip(&b.1).all(|(x, y)| x.0 == y.0 && same(x.1, y.1));
    // Put off: gone, and with it what it had amended on that day.
    let off: Vec<_> = rows.iter().filter(|a| rows.iter().any(|b| again(a, b))).cloned().collect();
    rows.retain(|r| !off.iter().any(|a| r.0 == a.0 && r.1.iter().all(|x| a.1.iter().any(|y| x.0 == y.0 && x.1 <= y.1 * 1.001))));
    let mut out: Vec<(i64, Vec<(Named, f64)>)> = Vec::new();
    let mut at = 0;
    while at < rows.len() {
        let end = at + rows[at..].iter().take_while(|r| r.0 - rows[at].0 <= SAME).count();
        let near = &rows[at..end];
        at = end;
        // One amount for two or more of the others.
        let single: Vec<(Named, f64)> = near.iter().filter(|r| r.1.len() == 1).map(|r| r.1[0]).collect();
        let sum = |r: &(Named, f64)| {
            let mut parts: Vec<(Named, f64)> = Vec::new();
            for s in single.iter().filter(|s| s.1 < r.1 * 0.999) {
                if !parts.iter().any(|p| p.0 == s.0 && same(p.1, s.1)) {
                    parts.push(*s);
                }
            }
            parts.len() > 1 && same(total(&parts), r.1)
        };
        let mut best: Vec<(Named, f64)> = Vec::new();
        for r in near.iter().filter(|r| r.1.len() > 1 || !sum(&r.1[0])) {
            // Two of one name in one notice are two.
            let mut of: Vec<(Named, f64)> = Vec::new();
            for (n, a) in &r.1 {
                match of.iter_mut().find(|x| x.0 == *n) {
                    Some(x) => x.1 += a,
                    None => of.push((*n, *a)),
                }
            }
            for (n, a) in of {
                match best.iter_mut().find(|x| x.0 == n) {
                    Some(x) => x.1 = x.1.max(a),
                    None => best.push((n, a)),
                }
            }
        }
        if let (Some(plain), Some(i)) = (best.iter().position(|x| x.0 == Named::Plain), best.iter().position(|x| matches!(x.0, Named::Interim | Named::Final))) {
            // In one notice both are named on purpose.
            if !near.iter().any(|r| r.1.iter().any(|x| x.0 == Named::Plain) && r.1.iter().any(|x| x.0 == best[i].0)) {
                best[i].1 = best[i].1.max(best[plain].1);
                best.remove(plain);
            }
        }
        best.sort_by_key(|x| x.0);
        // The day of the largest notice; of two alike, the later.
        let day = near.iter().fold((0.0, 0), |b, r| if total(&r.1) >= b.0 { (total(&r.1), r.0) } else { b }).1;
        out.push((day, best));
    }
    out.iter().filter(|a| !out.iter().any(|b| again(a, b))).map(|(d, of)| (*d, total(of))).collect()
}

/// Everything that moved a stock's price for no change in what it is worth to him, and the odd days since the first buy that he
/// has not seen, the first first.
fn scales(t: &Trail, found: &Found, w: &World) -> (Scales, Vec<Odd>) {
    let day = |s: &str| parse_day(s).unwrap_or(i64::MIN);
    let near = |a: i64, b: i64| (a - b).abs() <= SAME;
    let of = |other: bool| found.events.iter().filter(|e| (e.kind == Kind::Other) == other && e.factor > 0.0).map(|e| (e.day, e.factor)).collect::<Vec<_>>();
    let mut out = Scales { splits: of(false), others: of(true), due: w.due(&found.symbol), ..Scales::default() };
    let purposes = w.prices.purposes(&found.symbol);
    let bars = w.prices.bars(&found.symbol);
    let last = last_in(w.now);

    for (d, sum) in paid_out(&purposes).into_iter().filter(|x| x.0 <= w.day()) {
        let Some(before) = bars.iter().rev().find(|b| b.day < d).filter(|b| b.close > 0.0) else { continue };
        // In the shares of its own day, as it was paid on; and none the exchange has taken off itself.
        let then = found.events.iter().filter(|e| e.day > before.day).map(|e| e.factor).product::<f64>();
        let share = sum * then / before.close;
        if (LARGE..0.9).contains(&share) && !out.others.iter().any(|x| near(x.0, d)) {
            out.ours.push((d, 1.0 - share));
            out.dividends.push((d, share));
        }
    }

    // What he settled, unless the exchange has recorded it since.
    let recorded = |d: i64| found.events.iter().any(|e| near(e.day, d));
    out.ours.extend(t.settled.iter().map(|x| (day(&x.day), x.factor)).filter(|x| x.1 != 1.0 && !recorded(x.0)));

    let since = day(&t.since).max(day(&t.kept));
    let settled = |d: i64| t.settled.iter().any(|x| near(day(&x.day), d));
    let why = |d: i64| {
        let near = purposes.iter().filter(|(x, _)| near(*x, d)).map(|(_, p)| p.to_ascii_uppercase()).collect::<Vec<_>>().join(" ");
        if ["DEMERG", "ARRANGEMENT", "AMALGAM"].iter().any(|x| near.contains(x)) { "a demerger" } else if near.contains("RIGHT") { "a rights issue" } else { "" }
    };
    let mut odd: Vec<Odd> = Vec::new();
    for (d, _) in out.others.iter().filter(|x| (1.0 - x.1).abs() > MOVED) {
        let words = Some(why(*d)).filter(|x| !x.is_empty()).unwrap_or("the exchange adjusted its prices");
        odd.push(Odd { day: *d, words: words.into(), factor: None });
    }
    for b in bars.windows(2).filter(|b| b[1].day <= last && b[0].close > 0.0) {
        let (d, f) = (b[1].day, b[1].close / b[0].close);
        // But for what a dividend took of it.
        let f = f / out.dividends.iter().filter(|x| x.0 > b[0].day && x.0 <= d).map(|x| 1.0 - x.1).product::<f64>();
        if f < FALL && !recorded(d) {
            let words = match why(d) { "" => format!("it closed {:.0}% lower in a day", (1.0 - f) * 100.0), known => known.into() };
            odd.push(Odd { day: d, words, factor: Some(f) });
        }
    }
    odd.retain(|o| o.day > since && o.day <= last && !settled(o.day));
    odd.sort_by_key(|o| o.day);
    // Until he says, an adjustment: the lower of the two levels.
    out.ours.extend(odd.iter().filter_map(|o| Some((o.day, o.factor?))));
    (out, odd)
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

fn holds(key: &str, s: &Stop, t: &Trail, found: &Found, x: &Scales, close: f64, w: &World) -> Now {
    if w.held.broken {
        return Now::Unknown("your tradebook could not be read");
    }
    let open = w.held.open.get(key).or_else(|| w.held.open.values().find(|o| o.market.as_deref() == Some(&found.symbol)));
    let since = |d: i64| w.since(&found.symbol, d);
    // With no word from Dhan now, what it said last.
    let (said, on) = match &w.held.dhan {
        None => (t.dhan.as_ref().map(|d| (d.qty, d.avg)), t.dhan.as_ref().and_then(|d| parse_day(&d.day)).unwrap_or(0)),
        Some(d) => {
            let row = d.rows.iter().find(|(m, isin, ..)| m.as_deref().is_some_and(|m| m.strip_prefix("index:") == Some(&found.symbol)) || (isin.starts_with("INE") && code(isin) == code(&s.isin)));
            (row.map(|r| (r.2, r.3)), d.day)
        }
    };
    let ours = x.ours.iter().map(|&(day, factor)| {
        let dividend = x.dividends.iter().any(|d| d.0 == day);
        Moved { day, factor, dividend, filed: false }
    });
    let rest = x.others.iter().map(|&(day, factor)| Moved { day, factor, dividend: false, filed: true }).chain(ours).collect();
    let from = Around { splits: &since, rest, close };
    let mut part = dhan_today(t.dhan.as_ref(), said, on, w.held.dhan.is_some() && (w.trading)(on), &from);
    if let Some(p) = part.as_mut().filter(|_| t.dhan.is_none()) {
        // Seen for the first time days after a demerger: as with a split.
        p.unsure |= x.others.iter().any(|o| o.0 > on - 10 && (1.0 - o.1).abs() > MOVED);
    }
    if open.is_none() && part.is_none() {
        return match (t.book, &t.dhan) {
            (true, _) if w.held.book.is_none() => Now::Unknown("there is no tradebook here any more"),
            (false, None) => Now::Unknown("it is not in your tradebook or your Dhan account here"),
            _ => Now::None,
        };
    }
    let (mut qty, mut cost) = (0.0, 0.0);
    for l in open.iter().flat_map(|o| &o.lots) {
        // The tradebook's are of the bars' shares, which an ex-date's morning is ahead of.
        qty += l.qty / x.due;
        cost += l.qty * l.price * x.paid(l.day);
    }
    let seen = part.map(|p| {
        // But for a split the file has not and Dhan has.
        let has: Vec<(i64, f64)> = x.ours.iter().filter(|o| p.seen.has(o.0) && !x.dividends.iter().any(|d| d.0 == o.0)).copied().collect();
        // As many as they were, beside a tradebook's that are still so.
        let by = p.seen.ahead.as_ref().map_or(1.0, |a| a.1);
        for l in &p.lots {
            qty += l.qty * by;
            cost += l.qty * by * l.price * x.paid(l.day) / after(&has, l.day);
        }
        (p.seen, p.unsure)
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
    /// What is uncertain of the average, or has been done to the level, in words.
    pub note: Option<String>,
    /// The average is not the one he paid: scaled for more than splits.
    pub scaled: bool,
}

fn date(day: i64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let s = day_str(day);
    let month = s[5..7].parse::<usize>().unwrap_or(1);
    format!("{} {} {}", s[8..].trim_start_matches('0'), MONTHS[(month - 1) % 12], &s[..4])
}

/// The crossings and corrections nobody has noted yet, into `t.told` and `t.tell`.
/// `quiet`: the days looked at before whose crossing comes of a dividend read otherwise since, and of nothing else.
fn note(t: &mut Trail, w: &Walk, avg: f64, closes: &[(i64, f64)], quiet: &dyn Fn(i64) -> bool) {
    let from = parse_day(&t.from).unwrap_or(i64::MIN);
    let looked = parse_day(&t.checked).unwrap_or(i64::MIN);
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
            // Over by a hair when it was looked at, under by one now that its prices are scaled: nothing has happened.
            None if c.day <= looked && c.close > c.level * (1.0 - EDGE) => {}
            // The notice changed, not the price: noted, as where a stop is set.
            None if quiet(c.day) => {}
            None => t.tell.push(Note { kind: "under".into(), day: day_str(c.day), close: c.close, level: c.level, words: String::new() }),
        }
    }
    for d in moved {
        let day = day_str(d);
        let upto: Vec<(i64, f64)> = closes.iter().copied().filter(|c| c.0 <= d).collect();
        let (close, level) = (upto.last().map_or(0.0, |c| c.1), walk(t, avg, &upto).level);
        if close <= level * (1.0 + EDGE) {
            continue;
        }
        t.told.retain(|x| *x != day);
        // Not said yet: nothing to take back.
        let waiting = t.tell.len();
        t.tell.retain(|n| n.kind != "under" || n.day != day);
        if t.tell.len() == waiting {
            t.tell.push(Note { kind: "over".into(), day, close, level, words: String::new() });
        }
    }
}

/// A trailing stop held against what is known now: its crossings noted, his average followed, its level set.
pub fn update(key: &str, s: &mut Stop, w: &World) -> State {
    let mut out = State::default();
    let Some(mut t) = s.trail.clone() else { return out };
    let expected = w.expected();
    let missed = |last: Option<i64>| last.map_or(0, |l| (l + 1..w.day()).filter(|d| (w.trading)(*d)).count());
    // Once for each stretch of days without a price.
    let silent = |t: &mut Trail, last: Option<i64>, why: &str| {
        let since = last.map(day_str).unwrap_or_default();
        if !t.gone && missed(last) >= SILENT && t.silent != since {
            t.tell.push(Note { kind: "silent".into(), day: since.clone(), close: 0.0, level: 0.0, words: why.into() });
            t.silent = since;
        }
    };
    let Some(found) = w.found(s) else {
        out.avg = t.avg;
        let why = "this stock is not among those whose prices are kept here";
        let checked = parse_day(&t.checked);
        out.late = expected.filter(|e| checked.is_none_or(|c| c < *e)).map(|_| why.into());
        silent(&mut t, checked, why);
        out.walk = Some(walk(&t, out.avg, &[]));
        s.trail = Some(t);
        return out;
    };
    let begun = parse_day(&t.since).unwrap_or(i64::MIN);
    let (mut x, odd) = scales(&t, &found, w);
    let all = closes(&found.symbol, &x.ours, w);
    out.last = all.last().copied();
    let close = all.last().map_or(0.0, |c| c.1);
    // The one kept, brought to where the closes are now before the two are held against each other.
    // One with no word of what is in it: it is of the day it was put down.
    let on = parse_day(&s.on).unwrap_or(i64::MAX).max(begun);
    let had = *t.scale.get_or_insert_with(|| x.all(begun) / x.all(on));
    out.avg = t.avg * x.all(begun) / had;
    let mut now = walk(&t, out.avg, &all);
    if !t.gone {
        // As it would be with the dividends of the last look: what is under only without them, he is not told of as a fall.
        let looked = parse_day(&t.checked).unwrap_or(i64::MIN);
        let was: Option<Vec<(i64, f64)>> = t.paid.as_ref().map(|p| p.iter().filter_map(|(d, s)| Some((parse_day(d)?, *s))).collect());
        let upto = |l: &[(i64, f64)]| l.iter().filter(|d| d.0 <= looked).copied().collect::<Vec<_>>();
        let before = was.filter(|p| { let (a, b) = (upto(p), upto(&x.dividends)); a.len() != b.len() || a.iter().zip(&b).any(|(a, b)| a.0 != b.0 || (a.1 - b.1).abs() > 1e-6) }).map(|p| {
            let mut y = x.clone();
            y.ours.retain(|o| !x.dividends.iter().any(|d| d.0 == o.0 && 1.0 - d.1 == o.1));
            y.ours.extend(p.iter().map(|d| (d.0, 1.0 - d.1)));
            walk(&t, t.avg * y.all(begun) / had, &closes(&found.symbol, &y.ours, w)).crossed
        });
        note(&mut t, &now, out.avg, &all, &|d| d <= looked && before.as_ref().is_some_and(|b| !b.iter().any(|c| c.day == d)));
        // A fall under it by either reading is one, though by the new one it was under already.
        for c in before.unwrap_or_default().iter().filter(|c| !now.crossed.iter().any(|n| n.day == c.day)) {
            let level = walk(&t, out.avg, &all.iter().filter(|x| x.0 <= c.day).copied().collect::<Vec<_>>()).level;
            if !t.told.contains(&day_str(c.day)) && c.close <= level {
                t.told.push(day_str(c.day));
                t.tell.push(Note { kind: "under".into(), day: day_str(c.day), close: c.close, level, words: String::new() });
            }
        }
        // Each new one, though an earlier one still waits for him; and each week the first.
        let news: Vec<&Odd> = odd.iter().filter(|o| parse_day(&t.odd).is_none_or(|d| o.day > d + SAME)).collect();
        for o in &news {
            (t.odd, t.reminded) = (day_str(o.day), day_str(w.day()));
            t.tell.push(Note { kind: "check".into(), day: t.odd.clone(), close: 0.0, level: 0.0, words: o.words.clone() });
        }
        if let Some(o) = odd.first().filter(|_| news.is_empty()) {
            let again = parse_day(&t.reminded).is_none_or(|d| w.day() - d >= REMIND) && !t.tell.iter().any(|n| n.kind == "check");
            if again {
                t.reminded = day_str(w.day());
                t.tell.push(Note { kind: "check".into(), day: day_str(o.day), close: 0.0, level: 1.0, words: o.words.clone() });
            }
        }
    }

    let held = holds(key, s, &t, &found, &x, close, w);
    match held {
        Now::Unknown(why) => out.note = Some(format!("{why}: it goes by the average it was set with")),
        Now::None if t.gone => {}
        Now::None => (t.gone, t.gone_on) = (true, day_str(w.day())),
        Now::Held { avg, since, entry, book, dhan, unsure } => {
            let another = entry.is_some_and(|e| e > begun);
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
                let earlier = since.filter(|d| *d < begun);
                let woken = t.gone;
                if woken || earlier.is_some() || (avg / out.avg - 1.0).abs() > ALIKE {
                    // From here on by the new one: what was crossed by the old is noted above.
                    if let Some(d) = earlier {
                        t.since = day_str(d);
                        x = scales(&t, &found, w).0;
                    }
                    (t.gone, t.gone_on) = (false, String::new());
                    (t.avg, t.scale) = (avg, Some(x.all(earlier.unwrap_or(begun))));
                    (s.on, s.base) = terms(&found.symbol, w);
                    out.avg = avg;
                    // Under by both, or the next close under the new level is one he has not heard of.
                    let known = now.under && walk(&t, avg, &all).under;
                    (t.from, t.known) = (last_held(&all, w), known);
                    if woken {
                        // Nobody told him while it slept.
                        now = walk(&t, avg, &all);
                        t.known = now.under;
                        if let Some(l) = out.last.filter(|l| now.under && !t.told.contains(&day_str(l.0))) {
                            t.told.push(day_str(l.0));
                            t.tell.push(Note { kind: "under".into(), day: day_str(l.0), close: l.1, level: now.level, words: "woken".into() });
                        }
                    }
                }
                if t.dhan.as_ref().zip(dhan.as_ref()).is_some_and(|(a, b)| (a.avg / b.avg - 1.0).abs() > 0.005) {
                    t.unsure = String::new();
                }
                (t.book, t.dhan) = (book, dhan);
                if unsure || parse_day(&t.unsure).is_some_and(|d| w.day() - d <= 10) {
                    out.note = Some("it split or was adjusted in the days before you set this, and Dhan’s average may still be of before that: check it".into());
                }
            }
        }
    }

    now = walk(&t, out.avg, &all);
    t.paid = (!x.dividends.is_empty() || t.paid.is_some()).then(|| x.dividends.iter().map(|d| (day_str(d.0), d.1)).collect());
    if let Some(l) = out.last {
        t.checked = day_str(l.0);
        silent(&mut t, Some(l.0), "its prices have not come");
    }
    if let Some(e) = expected.filter(|e| out.last.is_none_or(|l| l.0 < *e)) {
        out.late = Some(out.last.map_or("there are no prices of it here".into(), |l| format!("its prices of {} have not come: the last here are of {}", date(e), date(l.0))));
    }
    let begun = parse_day(&t.since).unwrap_or(i64::MIN);
    if let Some((d, share)) = x.dividends.iter().rfind(|d| d.0 > begun) {
        let said = format!("the level is {:.0}% lower for the dividend of {}, which you were paid", share * 100.0, date(*d));
        out.note = Some(out.note.map_or(said.clone(), |n| format!("{n}; {said}")));
    }
    out.scaled = (x.paid(begun) - 1.0).abs() > ALIKE;
    let factor = Stop { trail: None, ..s.clone() }.factor(w.prices, w.today, w.now);
    if factor > 0.0 {
        s.price = now.level / factor;
    }
    out.odd = odd.into_iter().next();
    out.walk = Some(now);
    s.trail = Some(t);
    out
}

/// The day of the last close held, whatever the clock says; with none, the day before today, so that today's is told.
fn last_held(closes: &[(i64, f64)], w: &World) -> String {
    day_str(closes.last().map_or(w.day() - 1, |c| c.0))
}

/// How a price of today's shares is put down.
fn terms(symbol: &str, w: &World) -> (String, Vec<splits::Action>) {
    (w.today)(symbol).map_or((day_str(w.day()), Vec::new()), |(a, own)| {
        let put = splits::today_s(&a, own, w.day(), 1.0, None);
        (day_str(put.basis), put.base)
    })
}

/// A trailing stop as it is set. His average is the server's own where it can tell; else the page's, in the shares of the day
/// the page says it is of. An error where that cannot be told and a split lately could make it five times what it is.
/// `before`: the stop it is put in the place of, whose odd days he has settled and whose shares are the same.
pub fn begin(key: &str, s: &mut Stop, before: Option<&Stop>, w: &World) -> Result<(), String> {
    let Some(asked) = s.trail.take() else { return Ok(()) };
    let day = w.day();
    let old = before.and_then(|b| b.trail.as_ref()).filter(|t| !t.gone);
    let mut t = Trail { first: asked.first, trail: asked.trail, avg: asked.avg, since: asked.since.clone(), settled: old.map(|t| t.settled.clone()).unwrap_or_default(), dhan: old.and_then(|t| t.dhan.clone()), ..Trail::default() };
    if parse_day(&t.since).is_none_or(|d| d > day) {
        t.since = day_str(day);
    }
    (s.on, s.base) = (day_str(day), Vec::new());
    if let Some(found) = w.found(s) {
        t.from = last_held(&closes(&found.symbol, &[], w), w);
        // What is odd by now he has seen.
        t.kept = t.from.clone();
        let (mut x, _) = scales(&t, &found, w);
        let close = closes(&found.symbol, &x.ours, w).last().map_or(0.0, |c| c.1);
        match holds(key, s, &t, &found, &x, close, w) {
            Now::Held { avg, since, book, dhan, unsure, .. } => {
                (t.avg, t.book, t.dhan) = (avg, book, dhan);
                if unsure {
                    t.unsure = day_str(day);
                }
                if let Some(d) = since {
                    t.since = day_str(d);
                    x = scales(&t, &found, w).0;
                }
                t.scale = Some(x.all(parse_day(&t.since).unwrap_or(i64::MIN)));
            }
            _ => {
                t.dhan = None;
                // The page's: the splits of up to the day it is of are in it, and nothing else.
                let said = asked.terms.as_deref().and_then(parse_day);
                if said.is_none() && (w.today)(&found.symbol).is_some_and(|(a, _)| splits::may_be_stale(&a, day)) {
                    return Err("this page does not say whether its average is of before the split: load it again".into());
                }
                let since = parse_day(&t.since).unwrap_or(i64::MIN);
                t.scale = Some(match said {
                    Some(d) => after(&x.splits, since) / after(&x.splits, d.max(since)),
                    None => after(&x.splits, since) * x.due,
                });
            }
        }
        (s.on, s.base) = terms(&found.symbol, w);
        s.trail = Some(t);
        // What it says of itself in the box he knows.
        let under = update(key, &mut s.clone(), w).walk.is_some_and(|w| w.under);
        s.trail.as_mut().expect("it has one").known = under;
    } else {
        t.from = day_str(day - 1);
        t.kept = t.from.clone();
        s.trail = Some(t);
    }
    update(key, s, w);
    Ok(())
}

/// Kept again after an odd day: `real`, it was a fall; else an adjustment, the prices before it scaled as it says.
pub fn settle(key: &str, s: &mut Stop, real: bool, w: &World) {
    let Some(found) = w.found(s) else { return };
    let Some(t) = s.trail.as_mut() else { return };
    let Some(o) = scales(t, &found, w).1.into_iter().next() else { return };
    t.settled.push(Settled { day: day_str(o.day), factor: o.factor.filter(|_| !real).unwrap_or(1.0) });
    t.tell.retain(|n| n.kind != "check" || n.day != day_str(o.day));
    // What he has just looked at is known; the next odd day, if there is one, is not.
    t.from = last_held(&closes(&found.symbol, &[], w), w);
    t.known = false;
    let under = update(key, &mut s.clone(), w).walk.is_some_and(|w| w.under);
    s.trail.as_mut().expect("it has one").known = under;
    update(key, s, w);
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
    /// It is on hold for an odd price.
    pub held: bool,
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
            last: state.last,
            held: state.odd.is_some(),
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
            let what = if n.level > 0.0 { "Still on hold" } else { "Check this stop: it is on hold" };
            lines.push(format!("🟠 {}: price adjusted or unusual on {} ({}). {what}, reckoned as an adjustment, until you keep it again.", x.symbol, day(n), n.words));
        }
        for n in x.notes.iter().filter(|n| n.kind == "over") {
            lines.push(format!("🟢 Correction: {} closed at {:.2} on {} by the final figures, over your trailing stop of {:.2}, not under it.", x.symbol, n.close, day(n), n.level));
        }
        for n in x.notes.iter().filter(|n| n.kind == "silent") {
            lines.push(format!("🟠 {}: your trailing stop is not being checked since {}: {}.", x.symbol, day(n), n.words));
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
        if n.words == "woken" {
            s.push_str(" It was asleep, and is at work again now that the shares are back.");
        }
        if x.held {
            s.push_str(" That is under it whether its odd price was an adjustment or a real fall.");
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
