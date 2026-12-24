//! Drawings and price alerts carried over a split, a bonus or a consolidation.
//!
//! NSE's bars are scaled back at each (bhavcopy.rs): a stock of 1,350 split one
//! into five trades at 270 and its whole past is drawn so. A line or an alert
//! kept at 1,350 is then off the chart, and an alert under the price would fire
//! at the open for a fall that never was. So each row keeps the day its prices
//! were put down in (`basis_day`), and is scaled by what went ex since:
//!
//! - a drawing by the actions its stock's bars are scaled by, once they are (the
//!   evening of the ex-date): the lines move with the bars they were drawn on;
//! - an alert from the ex-date's morning, by what NSE's files list ahead, since
//!   the day's first price is already of the new shares.
//!
//! The scaled price is worked out from the one put down each time (`original`),
//! never from the last scaled one, and written only where the list of actions
//! changed: a second look does nothing, a restart does nothing, and an action the
//! exchange takes back or moves takes its scaling back with it. Rights issues
//! and demergers scale the bars too, but by no ratio of shares: those are left be.

use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio_postgres::Client;
use tradoor_brokers::clock::{IstDate, NSE_ANCHOR_MS};
use tradoor_venues::{MarketRef, Venue};

use crate::api::AppState;

/// One action: its ex-date (days since the epoch), what older prices are scaled by, and its name (`1:5 split`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Action {
    pub day: i64,
    pub factor: f64,
    pub words: String,
}

/// What a stock's rows are scaled by.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Actions {
    /// The newest day its bars are built from.
    pub built: i64,
    /// The splits, bonuses and consolidations its bars are scaled by, oldest first.
    pub done: Vec<Action>,
    /// Those listed to go ex after `built`.
    pub ahead: Vec<Action>,
    /// Its last close, as built.
    pub last: f64,
}

/// A purpose as NSE writes it, named: `1:5 split`, `1:1 bonus`. A corporate action that is neither: none.
pub fn named(purpose: &str) -> Option<(f64, String)> {
    let factors = crate::bhavcopy::action_factors(purpose);
    if factors.is_empty() {
        return None;
    }
    let bonus = purpose.to_ascii_uppercase().contains("BONUS");
    let whole = |v: f64| (v - v.round()).abs() < 1e-6 && v.round() >= 1.0;
    let ratio = |a: f64| (1..=100).map(f64::from).find(|b| whole(a * b)).map_or(format!("{a:.2}:1"), |b| format!("{:.0}:{b:.0}", a * b));
    let words = factors.iter().enumerate().map(|(i, &f)| {
        if i == 0 && bonus {
            // Held b, given a: b/(a+b).
            format!("{} bonus", ratio(1.0 / f - 1.0))
        } else if f < 1.0 {
            format!("{} split", (1..=100).map(f64::from).find(|b| whole(b / f)).map_or(format!("1:{:.2}", 1.0 / f), |b| format!("{b:.0}:{:.0}", b / f)))
        } else {
            format!("{} consolidation", ratio(f))
        }
    });
    Some((factors.iter().product(), words.collect::<Vec<_>>().join(" and ")))
}

pub fn product(list: &[Action]) -> f64 {
    list.iter().map(|a| a.factor).product()
}

/// Whether `v` stands nearer `old` scaled by `factor` than `old` itself.
fn scaled(old: f64, factor: f64, v: f64) -> bool {
    old > 0.0 && v > 0.0 && (v / (old * factor)).ln().abs() < (v / old).ln().abs()
}

/// The actions of a chart's market: a stock's, or for one priced in another both sides', the second's the other way up.
pub fn of_market(state: &AppState, market: &str) -> Option<Actions> {
    of_legs(market, |symbol| state.indices.actions_of(symbol))
}

fn of_legs(market: &str, get: impl Fn(&str) -> Option<Actions>) -> Option<Actions> {
    let one = |m: &str| MarketRef::parse(m).filter(|m| m.venue == Venue::Index).and_then(|m| get(&m.symbol));
    let Some((a, b)) = market.split_once('/') else { return one(market) };
    let (a, b) = (one(a), one(b));
    if a.is_none() && b.is_none() {
        return None;
    }
    let mut out = a.unwrap_or_default();
    if let Some(b) = b {
        let over = |l: Vec<Action>| l.into_iter().map(|x| Action { factor: 1.0 / x.factor, ..x });
        out.built = if out.built == 0 { b.built } else { out.built.min(b.built) };
        out.done.extend(over(b.done));
        out.ahead.extend(over(b.ahead));
        out.done.sort_by_key(|x| x.day);
    }
    // No close of a ratio's is at hand to tell which shares a price is of.
    out.last = 0.0;
    Some(out)
}

/// An action listed for a day that its prices did not show: the ex-date was moved, or the first
/// price is still the day before's. Told again by the next price, and by the evening's build.
static DENIED: LazyLock<Mutex<HashSet<(String, i64)>>> = LazyLock::new(Mutex::default);

/// What an alert's price is scaled by today: what the bars are, and what goes ex by today and is listed ahead.
fn for_alerts(a: &Actions, market: &str, basis: i64, today: i64) -> Vec<Action> {
    let denied = DENIED.lock().unwrap_or_else(|e| e.into_inner());
    a.done.iter().filter(|x| x.day > basis).chain(a.ahead.iter().filter(|x| x.day > basis && x.day <= today && !denied.contains(&(market.to_string(), x.day)))).cloned().collect()
}

fn same(a: &[Action], b: &[Action]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.day == y.day && (x.factor / y.factor - 1.0).abs() < 1e-6)
}

fn list_of(v: Option<Value>) -> Vec<Action> {
    v.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
}

/// Whether prices put down on some past day already stand in today's shares: nearer the bars as
/// they are now than as they were. `at` pairs a price with the close of its day. Unsure: yes, left be.
fn in_new_terms(at: &[(f64, f64)], factor: f64) -> bool {
    let far = |k: f64| at.iter().filter(|(p, c)| *p > 0.0 && *c > 0.0).map(|(p, c)| (p * k / c).ln().abs()).sum::<f64>();
    at.iter().all(|(p, c)| !(*p > 0.0 && *c > 0.0)) || far(1.0) <= far(factor)
}

fn close_on(closes: &[(i64, f64)], day: i64) -> Option<f64> {
    closes[..closes.partition_point(|c| c.0 <= day)].last().map(|c| c.1)
}

// ---------------------------------------------------------------- drawings

/// A style's own prices: a position's partial takes, cuts and adds, `kind,price,percent|…`.
fn scale_legs(style: &mut Value, factor: f64) {
    let Some(legs) = style.get("legs").and_then(Value::as_str) else { return };
    let scaled: Vec<String> = legs
        .split('|')
        .map(|leg| {
            let parts: Vec<&str> = leg.split(',').collect();
            match parts.get(1).and_then(|p| p.trim().parse::<f64>().ok()) {
                Some(price) if parts.len() == 3 => format!("{},{},{}", parts[0], tidy(price * factor), parts[2]),
                _ => leg.to_string(),
            }
        })
        .collect();
    style["legs"] = Value::String(scaled.join("|"));
}

/// Six decimals at the most: no price needs more, and a scaled one would carry sixteen.
fn tidy(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

fn scale_points(points: &Value, factor: f64) -> Value {
    let mut out = points.clone();
    for p in out.as_array_mut().into_iter().flatten() {
        if let Some(price) = p.get("price").and_then(Value::as_f64) {
            p["price"] = json!(tidy(price * factor));
        }
    }
    out
}

/// Prices a page sends, put in the terms of the bars as they are now: it says which day's bars it
/// drew them on (`terms`), and a split may have been applied since.
pub fn caught_up(a: &Actions, terms: Option<i64>, points: &mut [f64], style: Option<&mut Value>) {
    let since: Vec<Action> = a.done.iter().filter(|x| terms.is_some_and(|t| x.day > t)).cloned().collect();
    if since.is_empty() {
        return;
    }
    let factor = product(&since);
    for p in points.iter_mut() {
        *p = tidy(*p * factor);
    }
    if let Some(style) = style {
        scale_legs(style, factor);
    }
}

/// The day prices put down now are in the terms of: the newest its bars are built from, or today
/// where they stand at the price of an ex-date whose bars are not built yet.
pub fn put_down(a: &Actions, prices: &[f64], today: i64) -> i64 {
    let due: Vec<Action> = a.ahead.iter().filter(|x| x.day <= today).cloned().collect();
    let mut held: Vec<f64> = prices.iter().copied().filter(|p| *p > 0.0).collect();
    held.sort_by(f64::total_cmp);
    let mid = held.get(held.len() / 2);
    if !due.is_empty() && mid.is_some_and(|p| scaled(a.last, product(&due), *p)) { today } else { a.built }
}

/// Every drawing of an owner's on a market, or one of them, scaled by what its bars are.
/// `closes`: the market's daily closes as its bars have them, asked for only where a row of before the stamps needs them.
pub async fn drawings(client: &Client, owner: &str, market: &str, only: Option<i64>, a: &Actions, closes: impl Fn() -> Vec<(i64, f64)>) -> Result<(), tokio_postgres::Error> {
    let rows = client
        .query(
            "SELECT id, points, style, basis_day, splits, original, (extract(epoch FROM created_at) * 1000)::int8 FROM drawing
             WHERE owner = $1 AND market = $2 AND ($3::int8 IS NULL OR id = $3) AND style->>'pane' IS NULL AND (splits IS NOT NULL OR COALESCE(basis_day, (extract(epoch FROM created_at) / 86400)::int8 - 1) < $4)",
            &[&owner, &market, &only, &a.done.last().map_or(0, |x| x.day)],
        )
        .await?;
    let mut held: Option<Vec<(i64, f64)>> = None;
    for r in &rows {
        let (id, points, style): (i64, Value, Value) = (r.get(0), r.get(1), r.get(2));
        let stamped: Option<i64> = r.get(3);
        let (was, original): (Option<Value>, Option<Value>) = (r.get(4), r.get(5));
        let before = list_of(was.clone());
        let mut basis = stamped.unwrap_or_else(|| IstDate::of_ms(r.get(6)).0);
        let mut wanted: Vec<Action> = a.done.iter().filter(|x| x.day > basis).cloned().collect();
        if stamped.is_none() && !wanted.is_empty() {
            // Of before the stamps: drawn before a split, and perhaps moved since onto the bars after it.
            let closes = held.get_or_insert_with(&closes);
            let at: Vec<(f64, f64)> = points.as_array().into_iter().flatten().filter_map(|p| Some((p.get("price")?.as_f64()?, close_on(closes, IstDate::of_ms(p.get("time")?.as_f64()? as i64).0)?))).collect();
            if in_new_terms(&at, product(&wanted)) {
                basis = a.built;
                wanted.clear();
            }
        }
        if same(&wanted, &before) && stamped == Some(basis) {
            continue;
        }
        let first = original.clone().unwrap_or_else(|| json!({ "points": points, "legs": style.get("legs") }));
        let mut back = style.clone();
        if let Some(legs) = first.get("legs").filter(|l| l.is_string()) {
            back["legs"] = legs.clone();
        }
        let factor = product(&wanted);
        scale_legs(&mut back, factor);
        let (new_points, splits, kept) = if wanted.is_empty() { (first["points"].clone(), None, None) } else { (scale_points(&first["points"], factor), Some(json!(wanted)), Some(first.clone())) };
        // Only as it was read: a change made meanwhile is looked at the next time.
        client
            .execute(
                "UPDATE drawing SET points = $2, style = $3, basis_day = $4, splits = $5, original = $6
                 WHERE id = $1 AND points = $7 AND splits IS NOT DISTINCT FROM $8 AND basis_day IS NOT DISTINCT FROM $9",
                &[&id, &new_points, &if wanted.is_empty() && before.is_empty() { style } else { back }, &basis, &splits, &kept, &points, &was, &stamped],
            )
            .await?;
    }
    Ok(())
}

// ---------------------------------------------------------------- alerts

/// An owner's price alerts, or one of them, scaled as of `now`. `closes` as for `drawings`, by market.
pub async fn alerts(client: &Client, owner: &str, only: Option<i64>, now: i64, actions: impl Fn(&str) -> Option<Actions>, closes: impl Fn(&str) -> Vec<(i64, f64)>) -> Result<(), tokio_postgres::Error> {
    let today = IstDate::of_ms(now).0;
    let rows = client
        .query("SELECT id, market, price, start_price, created_at, basis_day, splits, original FROM alert WHERE owner = $1 AND ($2::int8 IS NULL OR id = $2) AND condition NOT IN ('rule', 'script') AND market LIKE 'index:%'", &[&owner, &only])
        .await?;
    for r in &rows {
        let (id, market, price, start): (i64, String, f64, Option<f64>) = (r.get(0), r.get(1), r.get(2), r.get(3));
        let Some(a) = actions(&market) else { continue };
        let stamped: Option<i64> = r.get(5);
        let (was, original): (Option<Value>, Option<Value>) = (r.get(6), r.get(7));
        let before = list_of(was.clone());
        let made = IstDate::of_ms(r.get(4)).0;
        let mut basis = stamped.unwrap_or(made);
        let mut wanted = for_alerts(&a, &market, basis, today);
        if stamped.is_none() && !wanted.is_empty() {
            let at: Vec<(f64, f64)> = close_on(&closes(&market), made).map(|c| (start.unwrap_or(price), c)).into_iter().collect();
            // The closes are scaled by what is built alone.
            let built: Vec<Action> = wanted.iter().filter(|x| x.day <= a.built).cloned().collect();
            if !built.is_empty() && in_new_terms(&at, product(&built)) {
                basis = a.built;
                wanted.retain(|x| x.day > a.built);
            }
        }
        if same(&wanted, &before) && (stamped == Some(basis) || wanted.is_empty()) {
            continue;
        }
        let first = original.unwrap_or_else(|| json!({ "price": price, "start": start }));
        let factor = product(&wanted);
        let paise = |v: f64| (v * factor * 100.0).round() / 100.0;
        let (new, from) = if wanted.is_empty() { (first["price"].as_f64().unwrap_or(price), first["start"].as_f64()) } else { (paise(first["price"].as_f64().unwrap_or(price)), first["start"].as_f64().map(paise)) };
        client
            .execute(
                "UPDATE alert SET price = $2, start_price = $3, basis_day = $4, splits = $5, original = $6
                 WHERE id = $1 AND price = $7 AND splits IS NOT DISTINCT FROM $8 AND basis_day IS NOT DISTINCT FROM $9",
                &[&id, &new, &from, &basis, &(!wanted.is_empty()).then(|| json!(wanted)), &(!wanted.is_empty()).then_some(first), &price, &was, &stamped],
            )
            .await?;
    }
    Ok(())
}

/// An alert's price as a page moved it, carried from the day its page says it is of (`terms`) to today's.
pub fn moved(a: Option<&Actions>, market: &str, price: f64, terms: Option<i64>, today: i64) -> f64 {
    let (Some(a), Some(terms)) = (a, terms) else { return price };
    let since = for_alerts(a, market, terms, today);
    if since.is_empty() { price } else { (price * product(&since) * 100.0).round() / 100.0 }
}

/// Told that a stock's price is `value` now: whether the action listed for today shows in it. One that
/// does not (moved to another day) is left out until a price does; the day before's last price, before the open, is no sign.
pub fn seen_today(market: &str, a: &Actions, value: f64, now: i64) -> bool {
    let today = IstDate::of_ms(now).0;
    let due: Vec<Action> = a.ahead.iter().filter(|x| x.day <= today).cloned().collect();
    if due.is_empty() || a.last <= 0.0 {
        return true;
    }
    let seen = scaled(a.last, product(&due), value);
    let open = now >= today * tradoor_core::time::DAY + NSE_ANCHOR_MS;
    let mut denied = DENIED.lock().unwrap_or_else(|e| e.into_inner());
    for x in &due {
        let key = (market.to_string(), x.day);
        if seen {
            denied.remove(&key);
        } else if open {
            denied.insert(key);
        }
    }
    seen
}

/// The price before the one that met a level, in today's shares: a page open since yesterday remembers yesterday's.
pub fn since(a: &Actions, from: f64, value: f64, now: i64) -> f64 {
    let today = IstDate::of_ms(now).0;
    let due: Vec<Action> = a.done.iter().chain(&a.ahead).filter(|x| x.day == today).cloned().collect();
    let factor = product(&due);
    if !due.is_empty() && scaled(from, factor, value) { from * factor } else { from }
}

#[cfg(test)]
#[path = "splits_tests.rs"]
mod tests;
