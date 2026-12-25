//! Holdings → Analytics → Exit test, worked out here on request:
//!
//! - `GET /api/tradebook/exits`: each delivery position of the tradebook, its
//!   own exits against a fixed list of simple ones (crates/edgelab `exits`).
//! - `GET /api/tradebook/exits/rsi`: what followed a weekly RSI of 80 the first,
//!   second and third time, on every stock listed on NSE (crates/edgelab
//!   `rsi_weeks`).
//! - `GET /api/tradebook/exits/trends`: how long uptrends lasted on the same
//!   stocks (`uptrends`), and ways to build a position begun on each. The same
//!   ways on the owner's own first buys are in the first answer (`building`).
//!
//! **A position** is web lib/trade-analytics' `roundsOf`'s, the whole of it: from
//! nothing held to nothing held, or to today, one with a part sold not cut in
//! two. A day's buys and sales are netted first (what was both is an intraday
//! trade of its own), splits and bonuses multiply what is held. Left out, and
//! counted by why ([`Left`]): cash parked in funds, one held through a rights
//! issue, demerger or a fall nothing explains, and any with no price here for
//! its entry, or whose price paid is not the chart's. One whose stock no longer
//! trades stays in, at its last close: without them the worst would be missing.
//!
//! The owner's alone, `private, no-store`, never in a log. The first is kept
//! until the tradebook or the stocks' days change, the others until the days do;
//! one of each is worked out at a time, off the async threads, the others on a
//! few threads of the lowest priority.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use serde::Serialize;
use serde_json::json;
use tradoor_edgelab::data::{day_str, parse_day, DayBar};
use tradoor_edgelab::exits::{self, Lot, Position, Results, Sale, RULES, SLIPPAGE_PCT};
use tradoor_edgelab::rsi_weeks::{self, Market, Study};
use tradoor_edgelab::{building, uptrends};
use tradoor_engine::charges::ChargesModel;
use tradoor_screens::Bar;

use super::context::{charges_of, stock_keys, zerodha, Event, Kind, Prices, FRESH, JUMP, OFF_CHART};
use super::{Book, Trade, Tradebook};
use crate::api::{ApiError, ApiResult};
use crate::brokers::owner_only;
use crate::trade::api::Auth;

/// A rights issue or demerger that moved the price by more than this (web lib/trade-context `MOVED`).
const MOVED: f64 = 0.05;
/// Threads the whole market is read on, at most.
const THREADS: usize = 3;

/// Positions left out, by why.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Left {
    /// Cash in liquid, gilt and bond funds.
    pub parked: usize,
    /// Held through a rights issue or demerger that moved the price.
    pub action: usize,
    /// The price fell by almost half or more in a day since the buy, and nothing here says why.
    pub jump: usize,
    /// No prices here at the entry, or none since.
    pub none: usize,
    /// The price paid is not the chart's.
    pub scale: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Found {
    pub positions: Vec<Position>,
    pub left: Left,
    /// Of the positions, those whose stock has had no close here for days.
    pub stale: usize,
}

/// As web lib/trade-analytics `isParked`.
pub(super) fn parked(key: &str, symbol: &str) -> bool {
    let company = key.starts_with("INE") || key.starts_with("IN9");
    let digits = symbol.bytes().take_while(u8::is_ascii_digit).count();
    let security = digits > 0 && symbol[digits..].strip_prefix("GS").is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()));
    !company && (["LIQUID", "CASH", "GILT", "GSEC", "BOND"].iter().any(|w| symbol.contains(w)) || security)
}

fn day_bar(b: &Bar) -> DayBar {
    DayBar { day: b.day, open: b.open, high: b.high, low: b.low, close: b.close, volume: b.volume }
}

/// A position as it is read off the trades, in the shares and prices of each day.
#[derive(Default)]
struct Held {
    /// What is held now, in the shares of the day reached.
    qty: f64,
    split: bool,
    action: bool,
    lots: Vec<(i64, f64, f64, f64)>,
    sales: Vec<(i64, f64, f64, f64)>,
}

/// Every delivery position of a book (blocking: it reads each stock's days).
pub fn positions_of(book: &Book, prices: &dyn Prices) -> Found {
    let keys = stock_keys(&book.trades);
    let mut stocks: BTreeMap<&str, BTreeMap<&str, Vec<&Trade>>> = BTreeMap::new();
    for (t, k) in book.trades.iter().zip(&keys) {
        stocks.entry(k).or_default().entry(&t.date).or_default().push(t);
    }
    let model = zerodha(prices.charges());
    let latest = prices.nifty().into_keys().max();
    let mut out = Found::default();
    for (key, days) in stocks {
        let last_named = days.values().flatten().max_by(|a, b| (&a.date, &a.time).cmp(&(&b.date, &b.time)));
        let symbol = last_named.map(|t| t.symbol.clone()).unwrap_or_default();
        let mut names: Vec<(String, String)> = Vec::new();
        for t in days.values().rev().flatten() {
            let name = (t.symbol.clone(), t.isin.clone());
            if !names.contains(&name) {
                names.push(name);
            }
        }
        // A fund pays next to no STT, on a rule's sale as on his own.
        let fund = names.iter().any(|(_, isin)| isin.starts_with("INF") || isin.starts_with("IN0"));
        let model = if fund { ChargesModel { stt_delivery_pct: 0.0, ..model.clone() } } else { model.clone() };
        let found = prices.find(&names);
        let events = found.as_ref().map(|f| f.events.clone()).unwrap_or_default();
        let rounds = rounds(&days, &events, &model);
        if parked(key, &symbol) {
            out.left.parked += rounds.len();
            continue;
        }
        let bars: Vec<DayBar> = found.as_ref().map(|f| prices.bars(&f.symbol).iter().map(day_bar).collect()).unwrap_or_default();
        // What brings a day's price, and its shares, to today's.
        let price_scale = |day: i64| events.iter().filter(|e| e.day > day).map(|e| e.factor).product::<f64>();
        let share_scale = |day: i64| events.iter().filter(|e| e.day > day && e.kind != Kind::Other).map(|e| e.factor).product::<f64>();
        for h in rounds {
            let (entry, _, paid, _) = h.lots[0];
            let raw = paid / h.lots[0].1;
            let at = bars.partition_point(|b| b.day < entry);
            let near = bars.get(at).filter(|b| b.day == entry).or_else(|| at.checked_sub(1).map(|i| &bars[i]).filter(|b| entry - b.day <= FRESH));
            if h.action {
                out.left.action += 1;
            } else if near.is_none() || at >= bars.len() {
                out.left.none += 1;
            } else if near.is_some_and(|b| {
                let (room, p) = (OFF_CHART + if b.day == entry { 0.0 } else { 0.20 }, raw * price_scale(entry));
                p < b.low * (1.0 - room) || p > b.high * (1.0 + room)
            }) {
                out.left.scale += 1;
            } else if bars[at.saturating_sub(1)..].windows(2).any(|w| w[1].day > entry && w[0].close > 0.0 && w[1].close / w[0].close < JUMP) {
                out.left.jump += 1;
            } else {
                let units: f64 = h.lots.iter().map(|l| l.1 / share_scale(l.0)).sum();
                let gone: f64 = h.sales.iter().map(|s| s.1 / share_scale(s.0)).sum();
                // A part of a share a split left behind, paid out in cash, is not held.
                let whole = if h.qty > 0.0 { units } else { gone };
                out.stale += latest.is_some_and(|l| bars.last().is_some_and(|b| l - b.day > FRESH)) as usize;
                out.positions.push(Position {
                    key: key.to_string(),
                    symbol: symbol.clone(),
                    price: raw,
                    lots: h.lots.iter().map(|&(day, qty, paid, charges)| Lot { day, price: paid / qty * price_scale(day), paid, charges }).collect(),
                    sales: h.sales.iter().map(|&(day, qty, got, charges)| Sale { day, price: got / qty * price_scale(day), share: qty / share_scale(day) / whole, got, charges }).collect(),
                    left: if h.qty > 0.0 { 1.0 - gone / units } else { 0.0 },
                    bars: bars[at.saturating_sub(BEFORE)..].to_vec(),
                    charges: model.clone(),
                });
            }
        }
    }
    out.positions.sort_by(|a, b| (a.lots[0].day, &a.key).cmp(&(b.lots[0].day, &b.key)));
    out
}

/// Days of prices kept before an entry: enough for weekly RSI to settle and a first time to be known.
const BEFORE: usize = 520;

/// A stock's positions, first to last: web `roundsOf`'s walk, a day at a time.
fn rounds(days: &BTreeMap<&str, Vec<&Trade>>, events: &[Event], model: &ChargesModel) -> Vec<Held> {
    let mut out = Vec::new();
    let mut held: Option<Held> = None;
    let mut next = 0;
    let mut events: Vec<Event> = events.to_vec();
    events.sort_by_key(|e| e.day);
    let mut adjust = |held: &mut Option<Held>, upto: i64| {
        while let Some(e) = events.get(next).filter(|e| e.day <= upto) {
            next += 1;
            let Some(h) = held.as_mut().filter(|_| e.factor > 0.0) else { continue };
            if e.kind == Kind::Other {
                h.action |= (1.0 - e.factor).abs() > MOVED;
            } else {
                h.qty /= e.factor;
                h.split = true;
            }
        }
    };
    for (date, rows) in days {
        let Some(day) = parse_day(date) else { continue };
        adjust(&mut held, day);
        let side = |buy: bool| rows.iter().filter(|t| t.buy == buy).fold((0.0, 0.0), |(q, v), t| (q + t.qty, v + t.qty * t.price));
        let ((bq, bv), (sq, sv)) = (side(true), side(false));
        let both = f64::min(bq, sq);
        let [_, c_buy, c_sell] = charges_of(rows, model);
        let (buying, selling) = (bq - both, sq - both);
        if buying > 1e-9 && bv > 0.0 {
            let h = held.get_or_insert_default();
            h.qty += buying;
            h.lots.push((day, buying, buying * bv / bq, c_buy));
        }
        if selling > 1e-9
            && let Some(h) = held.as_mut()
        {
            // Beyond what is held, shares the book never saw bought.
            let take = selling.min(h.qty);
            h.qty -= take;
            h.sales.push((day, take, take * sv / sq, c_sell * take / selling));
            if h.qty <= if h.split { 0.999 } else { 1e-6 } {
                h.qty = 0.0;
                out.extend(held.take());
            }
        }
    }
    adjust(&mut held, i64::MAX);
    out.extend(held);
    out
}

/// One position as the page lists it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Listed {
    key: String,
    symbol: String,
    entry: String,
    price: f64,
}

/// The first answer (blocking).
pub fn replay(book: &Book, prices: &dyn Prices) -> serde_json::Value {
    let found = positions_of(book, prices);
    let mut nifty: Vec<(i64, f64)> = prices.nifty().into_iter().collect();
    nifty.sort_unstable_by_key(|n| n.0);
    let index = |day: i64| nifty[..nifty.partition_point(|n| n.0 <= day)].last().filter(|n| day - n.0 <= FRESH && n.1 > 0.0).map(|n| n.1);
    // A position is in both or in neither: whether it has an outcome is no matter of charges.
    let positions: Vec<&Position> = found.positions.iter().filter(|p| exits::outcomes(p, &index, false).is_some()).collect();
    let entries: Vec<i64> = positions.iter().map(|p| p.lots[0].day).collect();
    let results = |charged: bool| -> Results { exits::report(&entries, positions.iter().filter_map(|p| exits::outcomes(p, &index, charged)).collect()) };
    let market = Market::new(prices.index().iter().map(day_bar).collect());
    let cases: Vec<building::Case> = positions
        .iter()
        .filter_map(|p| {
            let from = p.bars.partition_point(|b| b.day < p.lots[0].day);
            let day = p.bars.get(from)?.day;
            Some(building::case(&p.bars, from, p.lots[0].price, building::HORIZONS.map(|n| market.after_sessions(day, n).map(|e| e.0)), &p.charges))
        })
        .collect();
    let left = Left { none: found.left.none + found.positions.len() - positions.len(), ..found.left };
    json!({
        "asOf": nifty.last().map(|n| day_str(n.0)),
        "from": entries.first().map(|d| day_str(*d)),
        "rules": RULES.iter().map(|r| r.0).collect::<Vec<_>>(),
        "slippagePct": SLIPPAGE_PCT,
        "open": positions.iter().filter(|p| p.left > 0.0).count(),
        "stale": found.stale,
        "left": left,
        "positions": positions.iter().map(|p| Listed { key: p.key.clone(), symbol: p.symbol.clone(), entry: day_str(p.lots[0].day), price: p.price }).collect::<Vec<_>>(),
        "net": results(true),
        // Before charges: what the export without amounts holds, as some of them are a fixed sum a sale.
        "gross": results(false),
        // The same planned money in each: nothing of his sizes in it.
        "build": building::report(&cases),
    })
}

/// The second answer (blocking).
pub fn weekly(prices: &dyn Prices) -> Study {
    let market = Market::new(prices.index().iter().map(day_bar).collect());
    rsi_weeks::study(every(prices, |symbol, bars| rsi_weeks::read(symbol, bars, &market)), &market)
}

/// The third (blocking).
pub fn trends(prices: &dyn Prices) -> uptrends::Study {
    let market = Market::new(prices.index().iter().map(day_bar).collect());
    let model = zerodha(prices.charges());
    uptrends::study(every(prices, |_, bars| uptrends::read(bars, &market, &model)))
}

/// What `read` makes of each listed stock, in the list's order: read a few at a time, each let go once read.
fn every<T: Send>(prices: &dyn Prices, read: impl Fn(&str, &[DayBar]) -> T + Sync) -> Vec<T> {
    let stocks = prices.universe();
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).saturating_sub(1).clamp(1, THREADS);
    let mut parts: Vec<(usize, T)> = std::thread::scope(|scope| {
        let work = || {
            crate::edgelab::lower_priority();
            let mut mine = Vec::new();
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(symbol) = stocks.get(i) else { return mine };
                let bars: Vec<DayBar> = prices.bars(symbol).iter().filter(|b| b.close.is_finite() && b.close > 0.0).map(day_bar).collect();
                mine.push((i, read(symbol, &bars)));
            }
        };
        let handles: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        handles.into_iter().flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    // In the list's order, whichever thread read it: the same answer each time.
    parts.sort_by_key(|p| p.0);
    parts.into_iter().map(|p| p.1).collect()
}

// ---------------------------------------------------------------- HTTP

type Kept<K> = Arc<tokio::sync::Mutex<Option<(K, Bytes)>>>;

#[derive(Clone)]
pub struct ExitsApi {
    pub book: Arc<Tradebook>,
    pub prices: Arc<dyn Prices>,
    pub auth: Auth,
    /// The answers kept: for the book and the days, and two for the days.
    pub kept: Kept<(Arc<Book>, u64)>,
    pub weekly: Kept<u64>,
    pub trends: Kept<u64>,
}

pub fn router<S>(api: ExitsApi) -> Router<S> {
    Router::new().route("/tradebook/exits", get(own)).route("/tradebook/exits/rsi", get(rsi)).route("/tradebook/exits/trends", get(uptrend)).with_state(api)
}

async fn owner(api: &ExitsApi, headers: HeaderMap) -> ApiResult<()> {
    let (caller, account) = (api.auth)(headers).await;
    owner_only(caller, account.as_deref(), "read a tradebook here").map(|_| ())
}

/// The kept answer where `same` says it still holds, else `work`'s, off the async threads. The lock is held while it is
/// worked out, by the work itself: a second page waits for the same answer, and one that leaves starts none beside it.
async fn answer<K: Send + 'static>(kept: &Kept<K>, same: impl FnOnce(Option<&K>) -> Result<Option<K>, String> + Send + 'static, work: impl FnOnce(&K) -> Result<Vec<u8>, String> + Send + 'static) -> ApiResult<Response> {
    let failed = |e: String| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e);
    let mut kept = kept.clone().lock_owned().await;
    let body = tokio::task::spawn_blocking(move || -> Result<Bytes, String> {
        let Some(key) = same(kept.as_ref().map(|k| &k.0))? else { return Ok(kept.as_ref().map(|k| k.1.clone()).unwrap_or_default()) };
        let body = Bytes::from(work(&key)?);
        *kept = Some((key, body.clone()));
        Ok(body)
    })
    .await
    .map_err(|e| {
        // What broke, for the owner to pass on: a place in the program, never a trade.
        tracing::error!("an exit test failed: {e}");
        failed("the test could not be worked out; the server's log says where it broke".into())
    })?
    .map_err(failed)?;
    Ok(([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "private, no-store")], body).into_response())
}

async fn own(State(api): State<ExitsApi>, headers: HeaderMap) -> ApiResult<Response> {
    owner(&api, headers).await?;
    let (book, prices, now) = (api.book.clone(), api.prices.clone(), api.prices.clone());
    answer(
        &api.kept,
        move |was: Option<&(Arc<Book>, u64)>| {
            let key = (book.all()?.0, now.generation());
            Ok((!was.is_some_and(|w| Arc::ptr_eq(&w.0, &key.0) && w.1 == key.1)).then_some(key))
        },
        move |key| serde_json::to_vec(&replay(&key.0, prices.as_ref())).map_err(|e| e.to_string()),
    )
    .await
}

/// One of the two answers on every stock, kept for the days.
async fn market<T: Serialize + 'static>(api: ExitsApi, headers: HeaderMap, kept: Kept<u64>, name: &'static str, work: fn(&dyn Prices) -> T) -> ApiResult<Response> {
    owner(&api, headers).await?;
    let (prices, now) = (api.prices.clone(), api.prices.clone());
    answer(
        &kept,
        move |was: Option<&u64>| {
            let key = now.generation();
            Ok((was != Some(&key)).then_some(key))
        },
        move |_| {
            let started = std::time::Instant::now();
            let study = work(prices.as_ref());
            tracing::info!(name, ms = started.elapsed().as_millis() as u64, "every stock read");
            serde_json::to_vec(&study).map_err(|e| e.to_string())
        },
    )
    .await
}

async fn rsi(State(api): State<ExitsApi>, headers: HeaderMap) -> ApiResult<Response> {
    let kept = api.weekly.clone();
    market(api, headers, kept, "weekly RSI", weekly).await
}

async fn uptrend(State(api): State<ExitsApi>, headers: HeaderMap) -> ApiResult<Response> {
    let kept = api.trends.clone();
    market(api, headers, kept, "uptrends", trends).await
}

#[cfg(test)]
mod tests;
