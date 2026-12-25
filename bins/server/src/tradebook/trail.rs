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
//! - Sold out, the plan sleeps (`gone`); bought again it stays asleep until set anew.
//!
//! **The look** ([`watch`]): the day's prices are in from 16:30 in India (the broker's closing prices are taken at 16:10,
//! dhan_eod.rs; NSE's and BSE's files come in the evening). Every few minutes, where any price here has changed since the
//! last look, every close after the stop was set is walked again from the first, so days missed while the computer was
//! off, late files and corrected ones need no case of their own; a holiday brings no close and changes nothing. A
//! crossing is a close at or under the level after one over it: told once, and its day kept (`told`), before it is sent.
//! What he was told in the box as he set it (`known`) is not told again.
//!
//! **Never an order**: nothing here reaches a broker.

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tradoor_edgelab::data::{day_of_ms, day_str, parse_day};

use super::context::Prices;
use super::stops::{All, Stop, Stops, Today};
use crate::splits;

/// The minute of India's day from which its own close is in: the broker's closing prices are taken at 16:10.
const IN_FROM: i64 = 16 * 60 + 30;
const EVERY: Duration = Duration::from_secs(300);
/// A corrected close can move a crossing by this many days and still be the one told of.
const SAME: i64 = 5;
/// Stocks in one message: a chat takes some 3,500 letters.
const A_MESSAGE: usize = 12;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trail {
    /// Percent under the average, and under the highest close since.
    pub first: f64,
    pub trail: f64,
    /// His average price, in the terms of the stop's own (`Stop::on`, `Stop::base`).
    pub avg: f64,
    /// The first buy of the shares held, `YYYY-MM-DD`; the day it was set where nobody said.
    #[serde(default)]
    pub since: String,
    /// The last day whose close was in when it was set, or his average changed: only later closes are told of.
    #[serde(default)]
    pub from: String,
    /// It was under the level then already, and he knew.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub known: bool,
    /// The crossings told, by day.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub told: Vec<String>,
    /// Nothing is held any more.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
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

/// The crossings nobody was told of, `t.told` taking them: one a corrected close moved by a day or two is the one told.
fn untold(t: &mut Trail, crossed: &[Under]) -> Vec<Under> {
    let told: Vec<i64> = t.told.iter().filter_map(|d| parse_day(d)).collect();
    let from = parse_day(&t.from).unwrap_or(i64::MIN);
    let mut moved: Vec<i64> = told.iter().copied().filter(|d| *d > from && !crossed.iter().any(|c| c.day == *d)).collect();
    let mut new = Vec::new();
    for c in crossed.iter().filter(|c| !told.contains(&c.day)) {
        t.told.push(day_str(c.day));
        match moved.iter().position(|d| (c.day - d).abs() <= SAME) {
            Some(i) => drop(moved.remove(i)),
            None => new.push(*c),
        }
    }
    new
}

/// A stock's closes that are in at `now`, oldest first, in today's shares.
pub fn closes(symbol: &str, prices: &dyn Prices, today: &Today, now: i64) -> Vec<(i64, f64)> {
    let last = last_in(now);
    // On an ex-date's day the bars are of before it until the evening; the average is of today's shares.
    let due = today(symbol).map_or(1.0, |(a, own)| splits::carried(&a, own, day_of_ms(now), 1e6, a.built, &a.done) / 1e6);
    prices.bars(symbol).into_iter().map(|b| (b.day, b.close * due)).filter(|c| c.0 <= last).collect()
}

/// The last day whose prices are in by the clock, whether or not it was a trading day.
pub fn last_in(now: i64) -> i64 {
    let day = day_of_ms(now);
    let minute = (now + tradoor_engine::price::IST_OFFSET_MS).rem_euclid(86_400_000) / 60_000;
    if minute >= IN_FROM { day } else { day - 1 }
}

/// Every trailing stop held against the closes that are in: what is to be told, each with its stock's name and how it
/// stands now; `all` left with it told, and at its level (what a server of before this kind reads).
pub fn look(all: &mut All, prices: &dyn Prices, today: &Today, now: i64) -> Vec<Told> {
    let mut out = Vec::new();
    for s in all.values_mut() {
        let Some(t) = s.trail.clone().filter(|t| !t.gone) else { continue };
        let Some(found) = prices.find(&[(s.symbol.clone(), s.isin.clone())]) else { continue };
        let closes = closes(&found.symbol, prices, today, now);
        let factor = s.factor(prices, today, now);
        let w = walk(&t, t.avg * factor, &closes);
        if factor > 0.0 {
            s.price = w.level / factor;
        }
        let new = untold(s.trail.as_mut().expect("it has one"), &w.crossed);
        if let (Some(&crossed), Some(&last)) = (new.last(), closes.last()) {
            out.push(Told { symbol: if s.symbol.is_empty() { found.symbol } else { s.symbol.clone() }, crossed, earlier: new.len() - 1, last, level: w.level, under: w.under });
        }
    }
    out
}

/// One stock's crossing, to be told.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub symbol: String,
    pub crossed: Under,
    /// More of them in the days missed, before it.
    pub earlier: usize,
    /// Its last close, and the level the next is held against.
    pub last: (i64, f64),
    pub level: f64,
    pub under: bool,
}

fn date(day: i64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let s = day_str(day);
    let month = s[5..7].parse::<usize>().unwrap_or(1);
    format!("{} {} {}", s[8..].trim_start_matches('0'), MONTHS[(month - 1) % 12], &s[..4])
}

/// The message, without what is held or what it is worth: a chat is read over shoulders.
pub fn words(list: &[Told]) -> String {
    let lines = list.iter().map(|t| {
        let c = t.crossed;
        let mut s = format!("🔴 {} closed at {:.2} on {}, under your trailing stop of {:.2}.", t.symbol, c.close, date(c.day), c.level);
        if t.earlier > 0 {
            s.push_str(&format!(" It had gone under it before in the days since the last look ({}×).", t.earlier));
        }
        if t.last.0 != c.day {
            s.push_str(&format!(" Its last close, {:.2} on {}, is {} it ({:.2}).", t.last.1, date(t.last.0), if t.under { "still under" } else { "back over" }, t.level));
        }
        s
    });
    format!("{}\nYour own plan, checked on the close. Nothing was sold and no order was sent.", lines.collect::<Vec<_>>().join("\n"))
}

/// Who is told, and by what.
pub struct Teller {
    pub notify: Option<Arc<crate::notify::Notifier>>,
    pub owner: Arc<dyn Fn() -> tradoor_brokers::BoxFuture<'static, Option<String>> + Send + Sync>,
}

/// Looks at the closes whenever there may be new ones, for as long as the server runs.
pub async fn watch(stops: Arc<Stops>, prices: Arc<dyn Prices>, today: Today, tell: Teller) {
    let mut seen = None;
    loop {
        tokio::time::sleep(EVERY).await;
        let now = tradoor_store::now_ms();
        let at = (prices.generation(), last_in(now));
        if seen == Some(at) {
            continue;
        }
        let (s, p, t) = (stops.clone(), prices.clone(), today.clone());
        // Kept as told before it is sent: a server stopped between the two is silent once, never loud every evening.
        match tokio::task::spawn_blocking(move || s.change(|all| look(all, p.as_ref(), &t, now))).await {
            Ok(Ok((_, told))) => {
                seen = Some(at);
                if told.is_empty() {
                    continue;
                }
                match (&tell.notify, (tell.owner)().await) {
                    (Some(n), Some(owner)) => {
                        for part in told.chunks(A_MESSAGE) {
                            let text = words(part);
                            n.send_to_owner(&owner, |_| text.clone()).await;
                        }
                    }
                    _ => tracing::warn!(stops = told.len(), "a trailing stop was crossed: no account or no way to tell"),
                }
            }
            Ok(Err(e)) => tracing::warn!(error = %e, "the trailing stops could not be looked at"),
            Err(e) => tracing::warn!(error = %e, "the look at the trailing stops failed"),
        }
    }
}

/// A trailing stop as it is set: counted from the last close in, what it says of itself then known to him.
pub fn begun(s: &mut Stop, prices: &dyn Prices, today: &Today, now: i64, known: Option<bool>) {
    let factor = s.factor(prices, today, now);
    let found = prices.find(&[(s.symbol.clone(), s.isin.clone())]);
    let Some(t) = s.trail.as_mut() else { return };
    let day = day_of_ms(now);
    if parse_day(&t.since).is_none_or(|d| d > day) {
        t.since = day_str(day);
    }
    t.from = day_str(last_in(now));
    t.gone = false;
    let w = walk(t, t.avg * factor, &found.map(|f| closes(&f.symbol, prices, today, now)).unwrap_or_default());
    t.known = known.unwrap_or(w.under);
    if factor > 0.0 {
        s.price = w.level / factor;
    }
}

#[cfg(test)]
mod tests;
