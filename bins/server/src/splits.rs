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
//! exchange takes back or moves takes its scaling back with it, from a price put
//! down after it as well (`base`). A price that is not what this file made of it was
//! set by an older Stonky, and is taken as put down anew. Rights issues and
//! demergers scale the bars too, but by no ratio of shares: those are left be.
//!
//! Whether a listed action is in is read from the server's own first and last
//! trade of the day (`Own`), looked at each time the alerts are: never from a price
//! a page sends, which may be yesterday's. Where it cannot be told, and wherever
//! an alert's price could be of either day's shares, the alert says so (`note`).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio_postgres::Client;
use tradoor_brokers::clock::IstDate;
use tradoor_core::time::DAY;
use tradoor_core::Interval;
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
    /// The newest day it traded on in them.
    pub traded: i64,
    /// Those listed to go ex after it last traded: a stock that does not trade on its ex-date waits for its next trade.
    pub ahead: Vec<Action>,
    /// Those listed for a day of the last week or so that its prices did not show.
    pub missed: Vec<Action>,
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

/// A factor read from prices alone, named where it is a plain ratio of shares: a demerger's or a rights issue's hardly ever is.
pub fn plain_ratio(f: f64) -> Option<String> {
    let to = |n: f64| (f * n - 1.0).abs() < 0.003;
    let of = [2.0, 3.0, 4.0, 5.0, 10.0, 20.0, 100.0].into_iter().find(|n| to(*n));
    of.map(|n| format!("1:{n} split or bonus"))
}

pub fn product(list: &[Action]) -> f64 {
    list.iter().map(|a| a.factor).product()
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
        out.traded = out.built;
        out.done.extend(over(b.done));
        out.ahead.extend(over(b.ahead));
        out.done.sort_by_key(|x| x.day);
    }
    // No close of a ratio's is at hand to tell which shares a price is of.
    out.last = 0.0;
    Some(out)
}

/// The first and the last price the server itself has of a stock's trading today.
pub type Own = Option<(f64, f64)>;

/// From the broker's feed, else the bars of the day kept so far. Neither: it has not traded, as far as is known.
pub fn own_today(state: &AppState, market: &str, now: i64) -> Own {
    own_of(state.live.as_ref(), &state.intraday, market, now)
}

pub fn own_of(live: Option<&std::sync::Arc<crate::live::LiveHub>>, intraday: &crate::intraday::Intraday, market: &str, now: i64) -> Own {
    let day = IstDate::of_ms(now);
    let fed = live.and_then(|l| l.snapshot(market)).filter(|s| s.date == Some(day)).and_then(|s| Some((s.day?.open, s.last.map_or(s.day?.close, |l| l.0))));
    fed.or_else(|| kept_today(intraday, market, day)).filter(|p| p.0 > 0.0 && p.1 > 0.0)
}

fn kept_today(intraday: &crate::intraday::Intraday, market: &str, day: IstDate) -> Own {
    let bars = intraday.read(market.strip_prefix("index:")?, Interval::M5, day.0 * DAY, (day.0 + 1) * DAY).ok()?;
    Some((bars.first()?.open, bars.last()?.close))
}

/// Whether what is listed to be in by today is, by the server's own trades of the day.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seen {
    /// Nothing is listed.
    Nothing,
    /// It has not traded yet: taken to be in, and no alert fires on what a page still holds.
    Waiting,
    Yes,
    /// It trades as it did: put off, or never.
    No(f64),
    /// Between the two, or first one then the other: taken as listed, and said.
    Unclear(f64),
}

fn due(a: &Actions, today: i64) -> Vec<Action> {
    a.ahead.iter().filter(|x| x.day <= today).cloned().collect()
}

pub fn seen(a: &Actions, own: Own, today: i64) -> Seen {
    let f = product(&due(a, today));
    if (f - 1.0).abs() < 1e-9 || a.last <= 0.0 {
        return Seen::Nothing;
    }
    let Some((first, last)) = own else { return Seen::Waiting };
    // 0 at the last close, 1 at the last close scaled.
    let at = |p: f64| (p / a.last).ln() / f.ln();
    match (at(first), at(last)) {
        (x, y) if x > 0.65 && y > 0.5 => Seen::Yes,
        (x, y) if x < 0.35 && y < 0.5 => Seen::No(first),
        _ => Seen::Unclear(first),
    }
}

/// One and the same action, though the bars have it on the day the stock next traded.
fn alike(a: &Action, b: &Action) -> bool {
    (a.day - b.day).abs() <= 10 && (a.factor / b.factor - 1.0).abs() < 0.03
}

/// How far back an action still matters to a price put down since: a page is not open longer, nor a file corrected later.
const LATELY: i64 = 60;

/// What prices put down on `basis`, `base` in them already, are scaled by: what `now` holds that they do not, and the other
/// way up what they hold that is no more. `before`: what they are scaled by, where one long taken back stays so.
fn wanted(now: &[Action], basis: i64, base: &[Action], before: &[Action], a: &Actions) -> Vec<Action> {
    let mut out: Vec<Action> = now.iter().filter(|x| x.day > basis && !base.iter().any(|b| alike(b, x))).cloned().collect();
    for b in base.iter().filter(|b| !now.iter().any(|x| alike(b, x))) {
        let back = Action { day: b.day, factor: 1.0 / b.factor, words: format!("{} taken back", b.words) };
        if b.day > a.built - LATELY || before.contains(&back) {
            out.push(back);
        }
    }
    out.sort_by_key(|x| x.day);
    out
}

/// What an alert's price is scaled by today: what the bars are, and what is listed to be in by now unless the day's trades say it is not.
fn in_force(a: &Actions, seen: Seen, today: i64) -> Vec<Action> {
    let mut out = a.done.clone();
    if !matches!(seen, Seen::No(_)) {
        out.extend(due(a, today));
    }
    out
}

fn same(a: &[Action], b: &[Action]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.day == y.day && (x.factor / y.factor - 1.0).abs() < 1e-6)
}

pub fn list_of(v: Option<Value>) -> Vec<Action> {
    v.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
}

/// Which shares a price of before the stamps is of.
#[derive(Debug, PartialEq)]
enum Terms {
    /// Of the day it was put down: to be scaled by what went ex since.
    Old,
    /// Today's already: near the bars as they are now. A support at half the price stood there too before a 1:1 bonus.
    New,
    Unclear,
}

/// `at` pairs a price with the close of its day, as the bars have it now; `factor` is what went ex since.
fn terms_of(at: &[(f64, f64)], factor: f64) -> Terms {
    let near: Vec<f64> = at.iter().filter(|(p, c)| *p > 0.0 && *c > 0.0).map(|(p, c)| (p / c).ln()).collect();
    if near.is_empty() {
        return Terms::Unclear;
    }
    let far = |shift: f64| near.iter().map(|x| (x + shift).abs()).sum::<f64>() / near.len() as f64;
    let clear = factor.ln().abs() * 0.35;
    match (far(factor.ln()), far(0.0)) {
        (old, new) if old < clear && old < new => Terms::Old,
        (_, new) if new < clear => Terms::New,
        _ => Terms::Unclear,
    }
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

/// How a price is put down: the day its terms are of, and the actions already in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Put {
    pub basis: i64,
    pub base: Vec<Action>,
    /// Where it could be of either day's shares: what the alert tells its owner.
    pub doubt: Option<Value>,
    /// The price it was set from, in the same terms.
    pub start: Option<f64>,
}

impl Put {
    pub fn base_json(&self) -> Option<Value> {
        some(&self.base)
    }
}

/// A drawing's prices put down now: on its bars as they are built, or at the price of an ex-date whose bars are not yet.
pub fn put_down(a: &Actions, prices: &[f64], today: i64) -> Put {
    let due = due(a, today);
    let mut held: Vec<f64> = prices.iter().copied().filter(|p| *p > 0.0).collect();
    held.sort_by(f64::total_cmp);
    let new = !due.is_empty() && a.last > 0.0 && held.get(held.len() / 2).is_some_and(|p| (p / a.last).ln() / product(&due).ln() > 0.5);
    let mut base: Vec<Action> = a.done.iter().filter(|x| x.day > a.built - LATELY).cloned().collect();
    if new {
        base.extend(due);
    }
    Put { basis: if new { today } else { a.built }, base, ..Put::default() }
}

/// Whether a page that says nothing of its bars' day may be holding prices of before a split: one opened before an
/// update that brought `terms`. Then nobody can say what its prices are of, and it is asked to load again.
pub fn may_be_stale(a: &Actions, today: i64) -> bool {
    a.done.iter().chain(&a.missed).any(|x| x.day > today - LATELY) || !due(a, today).is_empty()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 + b.abs() * 1e-6
}

/// Whether a drawing's points and its position's legs are as this file made them: no time moved, no price.
fn as_made(points: &Value, style: &Value, first: &Value, factor: f64) -> bool {
    let of = |v: &Value| v.as_array().map(|l| l.iter().flat_map(|p| [p["time"].as_f64().unwrap_or(0.0), p["price"].as_f64().unwrap_or(0.0)]).collect::<Vec<_>>()).unwrap_or_default();
    let mut legs = json!({ "legs": first["legs"] });
    scale_legs(&mut legs, factor);
    let figures = |v: &Value| v["legs"].as_str().unwrap_or("").split(['|', ',']).map(|x| x.trim().parse::<f64>().map_err(|_| x.trim().to_string())).collect::<Vec<_>>();
    let same = |a: Vec<f64>, b: Vec<f64>| a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| near(*x, *y));
    let (has, made) = (figures(style), figures(&legs));
    same(of(points), of(&scale_points(&first["points"], factor)))
        && has.len() == made.len()
        && has.iter().zip(&made).all(|(x, y)| match (x, y) {
            (Ok(x), Ok(y)) => near(*x, *y),
            (x, y) => x == y,
        })
}

/// The list of a row's prices of before, with one more: the last twenty.
pub fn remembered(history: Option<Value>, entry: Value) -> Value {
    let mut list = history.and_then(|h| h.as_array().cloned()).unwrap_or_default();
    list.push(entry);
    let from = list.len().saturating_sub(20);
    Value::Array(list.split_off(from))
}

/// Every drawing of an owner's on a market, or one of them, scaled by what its bars are.
/// `closes`: the market's daily closes as its bars have them, asked for only where a row of before the stamps needs them.
pub async fn drawings(client: &Client, owner: &str, market: &str, only: Option<i64>, a: &Actions, closes: impl Fn() -> Vec<(i64, f64)>) -> Result<(), tokio_postgres::Error> {
    let rows = client
        .query(
            "SELECT id, points, style, basis_day, splits, original, (extract(epoch FROM created_at) * 1000)::int8, base, history FROM drawing
             WHERE owner = $1 AND market = $2 AND ($3::int8 IS NULL OR id = $3) AND style->>'pane' IS NULL
               AND (splits IS NOT NULL OR base IS NOT NULL OR COALESCE(basis_day, (extract(epoch FROM created_at) / 86400)::int8 - 1) < $4)",
            &[&owner, &market, &only, &a.done.last().map_or(0, |x| x.day)],
        )
        .await?;
    let mut held: Option<Vec<(i64, f64)>> = None;
    for r in &rows {
        let (id, points, style): (i64, Value, Value) = (r.get(0), r.get(1), r.get(2));
        let stamped: Option<i64> = r.get(3);
        let (was, mut original, was_base): (Option<Value>, Option<Value>, Option<Value>) = (r.get(4), r.get(5), r.get(7));
        let mut history: Option<Value> = r.get(8);
        let (mut before, mut base) = (list_of(was.clone()), list_of(was_base));
        let mut basis = stamped.unwrap_or_else(|| IstDate::of_ms(r.get(6)).0);
        // Not what was made of it: moved by a Stonky of before the stamps. As put down then, what it was scaled by in it.
        let mut moved = false;
        if let Some(first) = original.clone().filter(|f| !as_made(&points, &style, f, product(&before))) {
            history = Some(remembered(history, json!({ "original": first, "splits": before, "basis": basis })));
            basis = before.iter().map(|x| x.day).max().unwrap_or(basis).max(basis);
            base = [base, before.clone()].concat();
            (original, before, moved) = (None, Vec::new(), true);
        }
        let want = wanted(&a.done, basis, &base, &before, a);
        if (stamped.is_none() || moved) && !want.is_empty() {
            // Moved since onto the bars after the split, perhaps: only where it stands on those of before is it carried.
            // Near neither, or as near a line far from the price of then, it is left as it is, and looked at again.
            let closes = held.get_or_insert_with(&closes);
            let at: Vec<(f64, f64)> = points.as_array().into_iter().flatten().filter_map(|p| Some((p.get("price")?.as_f64()?, close_on(closes, IstDate::of_ms(p.get("time")?.as_f64()? as i64).0)?))).collect();
            if terms_of(&at, product(&want)) != Terms::Old {
                continue;
            }
        }
        if !moved && same(&want, &before) {
            continue;
        }
        let first = original.unwrap_or_else(|| json!({ "points": points, "legs": style.get("legs") }));
        let mut back = style.clone();
        if let Some(legs) = first.get("legs").filter(|l| l.is_string()) {
            back["legs"] = legs.clone();
        }
        let factor = product(&want);
        scale_legs(&mut back, factor);
        let none = want.is_empty();
        let (new_points, splits, kept) = if none { (first["points"].clone(), None, None) } else { (scale_points(&first["points"], factor), Some(json!(want)), Some(first.clone())) };
        // Only as it was read: a change made meanwhile is looked at the next time.
        client
            .execute(
                "UPDATE drawing SET points = $2, style = $3, basis_day = $4, splits = $5, original = $6, base = $10, history = $11
                 WHERE id = $1 AND points = $7 AND splits IS NOT DISTINCT FROM $8 AND basis_day IS NOT DISTINCT FROM $9",
                &[&id, &new_points, &if none && before.is_empty() { style } else { back }, &basis, &splits, &kept, &points, &was, &stamped, &some(&base), &history],
            )
            .await?;
    }
    Ok(())
}

fn some(list: &[Action]) -> Option<Value> {
    (!list.is_empty()).then(|| json!(list))
}

// ---------------------------------------------------------------- alerts

/// What today's price of a stock is, as far as the server knows: its last trade, else its last close in today's shares.
fn price_now(a: &Actions, own: Own, now: &[Action], today: i64) -> f64 {
    own.map_or_else(|| a.last * product(&due(a, today).into_iter().filter(|x| now.iter().any(|n| n == x)).collect::<Vec<_>>()), |p| p.1)
}

/// How many of the newest actions `price` is of before: 0 where it stands at today's price rather than at one of before a split.
/// `now` newest last; `at` today's price.
fn behind(now: &[Action], at: f64, price: f64) -> usize {
    let mut best = (0, (price / at).ln().abs());
    let mut f = 1.0;
    for (k, x) in now.iter().rev().enumerate() {
        f *= x.factor;
        let far = (price * f / at).ln().abs();
        // As near either way, it is today's.
        if far < best.1 - 1e-9 {
            best = (k + 1, far);
        }
    }
    best.0
}

/// An alert's price put down now, in the terms of the price its owner was looking at (`shown`): a chart open since
/// yesterday, or any before the open of an ex-date, still shows yesterday's shares.
pub fn set(a: &Actions, own: Own, today: i64, price: f64, shown: Option<f64>) -> Put {
    let seen = seen(a, own, today);
    let now: Vec<Action> = in_force(a, seen, today).into_iter().filter(|x| x.day > today - LATELY).collect();
    let at = price_now(a, own, &now, today);
    if now.is_empty() || at <= 0.0 {
        return Put { basis: today, start: shown, ..Put::default() };
    }
    let mut old = shown.map_or(0, |s| behind(&now, at, s));
    let start = shown.map(|s| s * product(&now[now.len() - old..]));
    let words = |k: usize| now[now.len() - k..].iter().map(|x| x.words.as_str()).collect::<Vec<_>>().join(" and ");
    let mut doubt = None;
    // Looking at yesterday's shares, he typed a price that stands at today's: taken as typed, and said.
    if old > 0 && (price / at).ln().abs() < 0.25 {
        doubt = Some(json!({ "kind": "typed", "words": words(old), "day": now[now.len() - old].day, "price": price }));
        old = 0;
    }
    // Nothing says what he was looking at, and the price could be of before.
    if shown.is_none() && behind(&now, at, price) > 0 {
        let k = behind(&now, at, price);
        doubt = Some(json!({ "kind": "typed", "words": words(k), "day": now[now.len() - k].day, "price": price }));
    }
    let (base, since) = now.split_at(now.len() - old);
    let start = start.map(|s| s / product(since));
    Put { basis: since.iter().map(|x| x.day - 1).min().unwrap_or(today), base: base.to_vec(), doubt, start }
}

/// A price as it is kept, for one put down in its place: what it is now, and as it was put down where a split carried it since.
pub struct Kept {
    pub now: f64,
    pub first: Option<f64>,
    pub basis: Option<i64>,
    pub base: Vec<Action>,
    /// What it is scaled by since, and the price it was set from, in the terms of `now`.
    pub since: Vec<Action>,
    pub start: Option<f64>,
}

/// A price put down in another's place: in the terms of the one its owner was shown (`was`), whatever the chart beside it
/// still shows. A page that holds the level as set, from before the split, means it in that day's shares. None: not another price.
pub fn edited(a: &Actions, own: Own, today: i64, price: f64, was: Option<f64>, kept: &Kept, shown: Option<f64>) -> Option<Put> {
    let is = |x: f64, y: f64| (x - y).abs() < 0.005;
    let of_now = was.is_some_and(|w| is(w, kept.now));
    let of_then = !of_now && was.is_some() && kept.first.is_some_and(|f| was.is_some_and(|w| is(w, f)));
    match was {
        Some(w) if (of_now || of_then) && is(price, w) => None,
        Some(_) if of_now => Some(today_s(a, own, today, price, shown)),
        Some(_) if of_then => Some(Put { basis: kept.basis.unwrap_or(today), base: kept.base.clone(), doubt: None, start: kept.start.map(|s| s / product(&kept.since)) }),
        // Neither the one nor the other, or a page of before it was asked: by the price it was looking at.
        _ if is(price, kept.now) => None,
        _ => Some(set(a, own, today, price, shown)),
    }
}

/// A price in today's shares, as the server has them; said where it stands nearer one of before a split.
pub fn today_s(a: &Actions, own: Own, today: i64, price: f64, shown: Option<f64>) -> Put {
    let seen = seen(a, own, today);
    let now: Vec<Action> = in_force(a, seen, today).into_iter().filter(|x| x.day > today - LATELY).collect();
    let at = price_now(a, own, &now, today);
    if now.is_empty() || at <= 0.0 {
        return Put { basis: today, start: shown, ..Put::default() };
    }
    let start = shown.map(|s| s * product(&now[now.len() - behind(&now, at, s)..]));
    let k = shown.map_or(0, |s| behind(&now, at, s)).min(behind(&now, at, price));
    let doubt = (k > 0).then(|| json!({ "kind": "typed", "words": now[now.len() - k..].iter().map(|x| x.words.as_str()).collect::<Vec<_>>().join(" and "), "day": now[now.len() - k].day, "price": price }));
    Put { basis: today, base: now, doubt, start }
}

/// A price put down on `basis`, `base` in it, as it is today: what an alert's is, for whatever else is kept beside one.
pub fn carried(a: &Actions, own: Own, today: i64, price: f64, basis: i64, base: &[Action]) -> f64 {
    let want = wanted(&in_force(a, seen(a, own, today), today), basis, base, &[], a);
    (price * product(&want) * 100.0).round() / 100.0
}

/// An owner's price alerts, or one of them, scaled as of `now`. `closes` as for `drawings`, by market; `own` the server's trades of the day.
pub async fn alerts(client: &Client, owner: &str, only: Option<i64>, now: i64, actions: impl Fn(&str) -> Option<(Actions, Own)>, closes: impl Fn(&str) -> Vec<(i64, f64)>) -> Result<(), tokio_postgres::Error> {
    let today = IstDate::of_ms(now).0;
    let rows = client
        .query("SELECT id, market, price, start_price, created_at, basis_day, splits, original, base, doubt, history FROM alert WHERE owner = $1 AND ($2::int8 IS NULL OR id = $2) AND condition NOT IN ('rule', 'script') AND market LIKE 'index:%'", &[&owner, &only])
        .await?;
    let paise = |v: f64, factor: f64| (v * factor * 100.0).round() / 100.0;
    for r in &rows {
        let (id, market, price, start): (i64, String, f64, Option<f64>) = (r.get(0), r.get(1), r.get(2), r.get(3));
        let Some((a, own)) = actions(&market) else { continue };
        let in_now = in_force(&a, seen(&a, own, today), today);
        let stamped: Option<i64> = r.get(5);
        let (was, mut original, was_base, was_doubt): (Option<Value>, Option<Value>, Option<Value>, Option<Value>) = (r.get(6), r.get(7), r.get(8), r.get(9));
        let mut history: Option<Value> = r.get(10);
        let (mut before, mut base, mut doubt) = (list_of(was.clone()), list_of(was_base), was_doubt.clone());
        let made = IstDate::of_ms(r.get(4)).0;
        let mut basis = stamped.unwrap_or(made);
        let mut anew = false;
        if let Some(first) = original.clone().filter(|f| f["price"].as_f64().is_some_and(|p| (paise(p, product(&before)) - price).abs() > 0.006)) {
            // Set again by a Stonky of before the stamps, which knows of no split: as put down at the price it was set from.
            history = Some(remembered(history, json!({ "original": first, "splits": before, "basis": basis })));
            let put = set(&a, own, today, price, start);
            (basis, base, doubt) = (put.basis, put.base, put.doubt);
            (original, before, anew) = (None, Vec::new(), true);
        }
        let mut want = wanted(&in_now, basis, &base, &before, &a);
        if stamped.is_none() && !anew && !want.is_empty() {
            let built: Vec<Action> = want.iter().filter(|x| a.done.contains(x)).cloned().collect();
            let at: Vec<(f64, f64)> = start.and_then(|s| Some((s, close_on(&closes(&market), made)?))).into_iter().collect();
            match if built.is_empty() { Terms::Old } else { terms_of(&at, product(&built)) } {
                Terms::Old => {}
                // The price it was set from is a market's: near today's bars, it was set again since.
                Terms::New => {
                    basis = built.iter().map(|x| x.day).max().unwrap_or(basis);
                    base = built;
                    want = wanted(&in_now, basis, &base, &before, &a);
                }
                // Left as it is and looked at again; its owner is asked.
                Terms::Unclear => {
                    let asks = json!({ "kind": "old", "words": built.iter().map(|x| x.words.as_str()).collect::<Vec<_>>().join(" and "), "day": built[0].day, "price": price });
                    if doubt.as_ref() != Some(&asks) {
                        client.execute("UPDATE alert SET doubt = $2 WHERE id = $1 AND price = $3", &[&id, &asks, &price]).await?;
                    }
                    continue;
                }
            }
        }
        if doubt.as_ref().is_some_and(|d| d["kind"] == "old") {
            doubt = None;
        }
        // A row nothing went ex for since, made before the stamps, is left without one.
        if !anew && same(&want, &before) && (stamped.is_some() || base.is_empty()) {
            continue;
        }
        let first = original.unwrap_or_else(|| json!({ "price": price, "start": start }));
        let (factor, none) = (product(&want), want.is_empty());
        let (new, from) = if none { (first["price"].as_f64().unwrap_or(price), first["start"].as_f64()) } else { (paise(first["price"].as_f64().unwrap_or(price), factor), first["start"].as_f64().map(|v| paise(v, factor))) };
        client
            .execute(
                "UPDATE alert SET price = $2, start_price = $3, basis_day = $4, splits = $5, original = $6, base = $10, doubt = $11, history = $12
                 WHERE id = $1 AND price = $7 AND splits IS NOT DISTINCT FROM $8 AND basis_day IS NOT DISTINCT FROM $9",
                &[&id, &new, &from, &basis, &some(&want), &(!none).then_some(first), &price, &was, &stamped, &some(&base), &doubt, &history],
            )
            .await?;
    }
    Ok(())
}

/// What an alert tells its owner of a split it met: `{kind, words, day, price?}`, for the page to word.
/// `waiting` for the day's first trade, `unseen` in it, `unclear` from it, `missed` in the day's file; and before any of them the row's own doubt.
pub fn note(a: &Actions, own: Own, today: i64, basis: Option<i64>, base: Option<Value>, doubt: Option<Value>) -> Option<Value> {
    let base = list_of(base);
    // What he is to look at himself goes first.
    if doubt.is_some() {
        return doubt;
    }
    let mine = |l: &[Action]| l.iter().filter(|x| basis.is_none_or(|b| x.day > b) && !base.iter().any(|b| alike(b, x))).cloned().collect::<Vec<_>>();
    let say = |kind: &str, l: &[Action], price: Option<f64>| Some(json!({ "kind": kind, "words": l.iter().map(|x| x.words.as_str()).collect::<Vec<_>>().join(" and "), "day": l[0].day, "price": price }));
    let due = mine(&due(a, today));
    if !due.is_empty() {
        match seen(a, own, today) {
            Seen::Waiting => return say("waiting", &due, None),
            Seen::No(p) => return say("unseen", &due, Some(p)),
            Seen::Unclear(p) => return say("unclear", &due, Some(p)),
            Seen::Yes | Seen::Nothing => {}
        }
    }
    let missed = mine(&a.missed);
    if missed.is_empty() { None } else { say("missed", &missed, None) }
}

/// Whether a page's word that `value` met an alert is taken. Where a split went ex lately it is weighed again: the page may
/// hold yesterday's price, or come to today's from it.
pub fn holds(a: &Actions, own: Own, today: i64, condition: &str, level: f64, from: Option<f64>, value: f64) -> bool {
    let seen = seen(a, own, today);
    let now: Vec<Action> = in_force(a, seen, today).into_iter().filter(|x| x.day > today - 7).collect();
    if now.is_empty() {
        return true;
    }
    // Nothing traded yet in the new shares: whatever the page saw is of before.
    if seen == Seen::Waiting {
        return false;
    }
    let at = price_now(a, own, &now, today);
    if behind(&now, at, value) > 0 {
        return false;
    }
    let from = from.map(|p| p * product(&now[now.len() - behind(&now, at, p)..]));
    crate::alert_watch::fires(condition, level, from, value)
}

#[cfg(test)]
#[path = "splits_tests.rs"]
mod tests;
