//! `GET /api/tradebook/context`: what the owner's tradebook needs of this
//! server to be judged (Holdings → Analytics), worked out for the whole book in
//! one answer, so the page asks for no chart's history:
//!
//! - **Splits and bonuses** of each stock, with the day and factor, and price
//!   falls no corporate action explains: a trade held across one is not what
//!   its two prices say.
//! - **The chart before each buy**: which kind of entry it was ([`setup_of`]), how
//!   far ahead of NIFTY the stock had been, the market regime. Read from the days
//!   *before* the buy and the price paid, never the day's own candle; what is of
//!   the day itself (its volume, a pocket pivot) is named so (`day…`).
//! - **What came after each sale** ([`After`]): the closes 21, 63, 126 and 252 sessions on and the
//!   latest, the highest before each, in the shares sold that day whatever split since; each stock's latest close, and
//!   NIFTY 50's closes, for what is still held and to set either against the market.
//! - **Charges**, estimated by the journal's model (crates/engine charges.rs)
//!   at Zerodha's delivery brokerage of nothing: a tradebook has none.
//!
//! How the trades are grouped is the page's (web lib/trade-analytics); the two
//! agree on what one stock is ([`stock_keys`]) and on netting a stock's day:
//! what was both bought and sold that day is intraday, the rest delivery.
//!
//! The owner's alone, `private, no-store`, and never in a log. One is worked
//! out at a time and kept until the tradebook or the stocks' days change.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use serde::Serialize;
use tradoor_edgelab::data::{day_str, parse_day};
use tradoor_engine::charges::{orders_of, ChargesModel, OrderFill};
use tradoor_screens::{highest, sma, Bar, Ctx, QUARTER, RULES};

use super::{Book, Trade, Tradebook};
use crate::api::{ApiError, ApiResult};
use crate::brokers::owner_only;
use crate::trade::api::Auth;

/// Bought this far over the 50-day average: extended.
const EXTENDED: f64 = 1.20;
/// The days whose highest price a breakout passes, as the screens' 50-day breakout.
const PIVOT_DAYS: usize = 50;
/// A pullback: this far under the 20-day high, and this near the average.
const PULLED_BACK: f64 = 0.05;
const NEAR: f64 = 0.03;
/// Days of prices an entry needs before it.
const LEAST: usize = 50;
/// The last price before an entry is this many calendar days old at most.
pub(super) const FRESH: i64 = 10;
/// A price paid this far outside the day's range is of another scale than the chart.
pub(super) const OFF_CHART: f64 = 0.10;
/// A day's close under this share of the day before's, with no action known.
pub(super) const JUMP: f64 = 0.55;
/// Sessions after a sale it is looked at again: one, three and six months, and a year.
const LATER: [usize; 4] = [21, 63, 126, 252];
/// Stock-days worked out at most, the newest kept: many years of daily trading.
const MOST_DAYS: usize = 60_000;

/// What an adjustment did to the shares held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Each became several, its cost with it.
    Split,
    /// More came at no cost, told apart from a split for tax.
    Bonus,
    /// Nothing: the price alone moved (rights, a demerger).
    Other,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Split => "split",
            Kind::Bonus => "bonus",
            Kind::Other => "other",
        }
    }
}

/// A stock's split, bonus or the like: from `day` on, older prices are scaled by `factor`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub day: i64,
    pub factor: f64,
    pub kind: Kind,
}

/// A stock as this server has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// `RELIANCE_NS`.
    pub symbol: String,
    pub sector: Option<String>,
    pub events: Vec<Event>,
}

/// What the context is read from: the server's stores, or a test's hand-made days.
pub trait Prices: Send + Sync {
    /// The stock of a tradebook's names, `(symbol, isin)`, the latest first.
    fn find(&self, names: &[(String, String)]) -> Option<Found>;
    /// Its days, adjusted for every event, oldest first.
    fn bars(&self, symbol: &str) -> Vec<Bar>;
    /// NIFTY 50's closes by day.
    fn nifty(&self) -> HashMap<i64, f64>;
    /// Each day's market regime: 2 uptrend, 1 choppy, 0 downtrend.
    fn regime(&self) -> BTreeMap<i64, u8>;
    fn charges(&self) -> ChargesModel;
    /// Moves when any of it does.
    fn generation(&self) -> u64;
    /// NIFTY 50's days whole, and every company listed on NSE (`RELIANCE_NS`): what the weekly RSI is tested on (`exits`).
    fn index(&self) -> Vec<Bar> {
        Vec::new()
    }
    fn universe(&self) -> Vec<String> {
        Vec::new()
    }
    /// A stock's corporate actions as the exchange words them, by ex-date.
    fn purposes(&self, _symbol: &str) -> Vec<(i64, String)> {
        Vec::new()
    }
}

/// The ratio of small numbers a split's or bonus's factor is, by its size alone (1 for 2, 5 for 1, 2 for 3), exact: the
/// exchange's is worked out from prices in paise, a little off. None where it is no such ratio.
pub fn clean_ratio(f: f64) -> Option<f64> {
    let n = if f < 1.0 { 1.0 / f } else { f };
    if n < 1.2 {
        return None;
    }
    // To the rounding of a price: any factor is near some ratio of small numbers otherwise.
    let k = [1.0, 2.0, 3.0, 4.0, 5.0].into_iter().find(|k| (n * k - (n * k).round()).abs() < 0.003 * n * k)?;
    let m = (n * k).round();
    Some(if f < 1.0 { k / m } else { m / k })
}

/// What an adjustment of `factor` was, and the factor exact where shares were multiplied: as the exchange worded the
/// actions of those days, else by its size.
pub fn action_of<'a>(factor: f64, purposes: impl Iterator<Item = &'a str>) -> (Kind, f64) {
    let purposes: Vec<String> = purposes.map(str::to_ascii_uppercase).collect();
    let said: Vec<(f64, bool)> = purposes
        .iter()
        .flat_map(|p| {
            let bonus = !["SPLT", "SPLIT", "SUB-DIV", "SUBDIV", "CONSOL", "CNSLDATN"].iter().any(|w| p.contains(w));
            crate::bhavcopy::action_factors(p).into_iter().map(move |f| (f, bonus))
        })
        .collect();
    if said.is_empty() && purposes.iter().any(|p| ["RIGHT", "DEMERG", "ARRANGEMENT", "AMALGAM"].iter().any(|w| p.contains(w))) {
        return (Kind::Other, factor);
    }
    // All of those days together, or one of them: an action listed again on another date is there twice.
    let exact = std::iter::once(said.iter().map(|(f, _)| f).product::<f64>()).chain(said.iter().map(|(f, _)| *f)).find(|f| !said.is_empty() && (f / factor - 1.0).abs() < 0.05).or_else(|| clean_ratio(factor));
    match exact {
        Some(f) if !said.is_empty() && f < 1.0 && said.iter().all(|(_, bonus)| *bonus) => (Kind::Bonus, f),
        Some(f) => (Kind::Split, f),
        None => (Kind::Other, factor),
    }
}

/// Each row's stock, by one name whatever the file called it: a company's ISIN without its serial
/// (a split gives the shares a new one), another security's first ISIN under its symbol, else the
/// symbol. web lib/trade-analytics `stockKeys` does the same, and the two are tested on the same rows.
pub fn stock_keys(trades: &[Trade]) -> Vec<String> {
    let mut isin_of: HashMap<&str, &str> = HashMap::new();
    for t in trades {
        if !t.isin.is_empty() {
            isin_of.entry(&t.symbol).or_insert(&t.isin);
        }
    }
    let mut by_code: HashMap<String, String> = HashMap::new();
    let mut by_symbol: HashMap<&str, String> = HashMap::new();
    trades
        .iter()
        .map(|t| {
            let isin = if t.isin.is_empty() { isin_of.get(t.symbol.as_str()).copied().unwrap_or("") } else { &t.isin };
            if isin.is_empty() {
                return t.symbol.clone();
            }
            if isin.starts_with("INE") {
                return isin.get(..9).unwrap_or(isin).to_string();
            }
            let key = by_code.get(isin).or_else(|| by_symbol.get(t.symbol.as_str())).cloned().unwrap_or_else(|| isin.to_string());
            by_code.insert(isin.to_string(), key.clone());
            by_symbol.entry(&t.symbol).or_insert_with(|| key.clone());
            key
        })
        .collect()
}

/// A buy day's chart. Percentages; none where the history is too short to say.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// As [`setup_of`] names it, else why there is none: `short` (too little history), `none` (no days near it), `scale` (the price paid is not the chart's).
    pub setup: &'static str,
    /// The price paid from the 50 and 200-day averages, and from the highest price of the 50 days before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from50: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from200: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_high: Option<f64>,
    /// The stock's three months less NIFTY's, in points, to the day before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rs: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub regime: Option<u8>,
    /// The entry day's own volume over its 50-day average, and whether it was a pocket pivot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day_volume: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day_pivot: Option<bool>,
}

fn pct(v: f64, of: f64) -> Option<f64> {
    (of > 0.0).then(|| ((v / of - 1.0) * 1000.0).round() / 10.0)
}

/// Which kind of entry `paid` was, from the days before it. The rules, each tried in turn, the first
/// that fits the entry's; the page has a sentence for each (web lib/trade-analytics `SETUP_RULES`):
///
/// 1. `below200`: under the 200-day average.
/// 2. `extended`: 20% or more over the 50-day average.
/// 3. `breakout`: over the highest price of the 50 days before.
/// 4. `pullback20` / `pullback50`: 5% or more under the highest price of the 20 days before, within 3%
///    of the 10 or 20-day (else the 50-day) average — the nearest of them — the 50-day average rising.
/// 5. `other`: none of these.
pub fn setup_of(before: &[Bar], paid: f64) -> &'static str {
    let (Some(a10), Some(a20), Some(a50)) = (sma(before, 10, 0), sma(before, 20, 0), sma(before, 50, 0)) else { return "short" };
    if sma(before, 200, 0).is_some_and(|a| paid < a) {
        return "below200";
    }
    if paid >= EXTENDED * a50 {
        return "extended";
    }
    let n = before.len();
    if paid > highest(&before[n - PIVOT_DAYS..]) {
        return "breakout";
    }
    let off = |a: f64| (paid / a - 1.0).abs();
    let short = off(a10).min(off(a20));
    // Ten days ago's; a stock with too few days for it is not called rising.
    let rising = sma(before, 50, 10).is_some_and(|then| a50 > then);
    if rising && paid <= (1.0 - PULLED_BACK) * highest(&before[n - 20..]) && short.min(off(a50)) <= NEAR {
        return if short <= off(a50) { "pullback20" } else { "pullback50" };
    }
    "other"
}

/// The chart of a buy on `day` at `raw`, `scale` bringing that price to the bars'.
fn entry(bars: &[Bar], day: i64, raw: f64, scale: f64, nifty: &HashMap<i64, f64>, regime: &BTreeMap<i64, u8>) -> Entry {
    let at = bars.partition_point(|b| b.day < day);
    let (before, today) = (&bars[..at], bars.get(at).filter(|b| b.day == day));
    let regime = regime.range(day - FRESH..day).next_back().map(|(_, r)| *r);
    let none = |setup| Entry { setup, regime, ..Entry::default() };
    let Some(last) = before.last().filter(|b| day - b.day <= FRESH) else { return none(if today.is_some() { "short" } else { "none" }) };
    let paid = raw * scale;
    let (low, high) = today.map_or((last.low, last.high), |b| (b.low, b.high));
    // With no candle of the day itself, a day's move is allowed for.
    let room = OFF_CHART + if today.is_some() { 0.0 } else { 0.20 };
    if paid < low * (1.0 - room) || paid > high * (1.0 + room) {
        return none("scale");
    }
    let rs = Ctx { s: before, rs: None, bench: Some(nifty), delivery: &[], fin: None }.vs_nifty(QUARTER).map(|v| (v * 10.0).round() / 10.0);
    let whole = today.map(|_| Ctx { s: &bars[..=at], rs: None, bench: None, delivery: &[], fin: None });
    let pivot = RULES.iter().find(|r| r.0 == "pocket-pivot").map(|r| r.4);
    Entry {
        setup: if before.len() < LEAST { "short" } else { setup_of(before, paid) },
        from50: sma(before, 50, 0).and_then(|a| pct(paid, a)),
        from200: sma(before, 200, 0).and_then(|a| pct(paid, a)),
        from_high: (before.len() >= PIVOT_DAYS).then(|| pct(paid, highest(&before[before.len() - PIVOT_DAYS..]))).flatten(),
        rs,
        regime,
        day_volume: whole.as_ref().and_then(|c| c.vol_ratio(50)).map(|v| (v * 100.0).round() / 100.0),
        day_pivot: whole.as_ref().filter(|_| before.len() >= LEAST).and_then(|c| pivot.map(|p| p(c).is_some())),
    }
}

/// A stock's day: its charges, and on a buy day the chart before it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct StockDay {
    /// Estimated ₹: of what was bought and sold the same day, of the rest bought, of the rest sold.
    pub charges: [f64; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry: Option<Entry>,
    /// On a day more was sold than bought.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<After>,
}

/// A session after a sale, the close then and the highest close from the sale to it (known only in hindsight);
/// neither where the stock had no close for days (suspended, delisted, not here).
pub type Later = (String, Option<f64>, Option<f64>);

/// The stock after a sale, in the shares of the day it was sold. A session not reached yet is absent.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct After {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub d21: Option<Later>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub d63: Option<Later>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub d126: Option<Later>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub d252: Option<Later>,
    /// At its latest close, on that close's day; the market's latest where the stock's is long before it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub now: Option<Later>,
    /// Its falls from the sale to that latest close.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fall: Option<Fall>,
}

/// The falls a holder would have sat through after a sale, by the closes of the days after it (the sale day's own is not
/// one, as for the highest), the sale's price the first high.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fall {
    /// The deepest fall from a high to a later close, in percent of the high; 0 where each close was the highest yet.
    pub worst: f64,
    /// The high's day (the sale's, where its price was the high) and the low's.
    pub from: String,
    pub to: String,
    /// The first day it closed at that high again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub back: Option<String>,
    /// The lowest close under the sale's price, in percent of it, and its day; 0 and none where it never was.
    pub under: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub under_on: Option<String>,
}

/// The falls over `since`, the days after a sale on `day` at `price`, in the bars' scale.
fn fall(since: &[Bar], day: i64, price: f64) -> Option<Fall> {
    let lowest = since.iter().min_by(|a, b| a.close.total_cmp(&b.close)).filter(|_| price > 0.0)?;
    let (mut high, mut worst) = ((day, price), (0.0, (day, price), day));
    for b in since {
        if b.close >= high.1 {
            high = (b.day, b.close);
        } else if 1.0 - b.close / high.1 > worst.0 {
            worst = (1.0 - b.close / high.1, high, b.day);
        }
    }
    let (depth, (from, peak), to) = worst;
    let hundredth = |v: f64| (v * 10_000.0).round() / 100.0;
    let under = (1.0 - lowest.close / price).max(0.0);
    Some(Fall {
        worst: hundredth(depth),
        from: day_str(from),
        to: day_str(to),
        back: since.iter().find(|b| depth > 0.0 && b.day > to && b.close >= peak).map(|b| day_str(b.day)),
        under: hundredth(under),
        under_on: (under > 0.0).then(|| day_str(lowest.day)),
    })
}

fn paise(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// What came after a sale on `day` at `price`, `scale` that of the day's price to the bars', by the market's `sessions`.
fn after(bars: &[Bar], sessions: &[i64], day: i64, price: f64, scale: f64) -> After {
    let from = sessions.partition_point(|d| *d <= day);
    let since = &bars[bars.partition_point(|b| b.day <= day)..];
    let seen = |on: i64| {
        let to = &since[..since.partition_point(|b| b.day <= on)];
        let last = to.last().filter(|b| on - b.day <= FRESH)?;
        let high = to.iter().map(|b| b.close).fold(f64::MIN, f64::max);
        Some((last.day, paise(last.close / scale), paise(high / scale)))
    };
    let [d21, d63, d126, d252] = LATER.map(|n| {
        sessions.get(from + n - 1).map(|&on| {
            let at = seen(on);
            (day_str(on), at.map(|a| a.1), at.map(|a| a.2))
        })
    });
    let now = sessions[from..].last().map(|&on| match seen(on) {
        Some((day, close, high)) => (day_str(day), Some(close), Some(high)),
        None => (day_str(on), None, None),
    });
    // With no close lately, what it fell since is not known.
    let fall = now.as_ref().filter(|n| n.1.is_some()).and_then(|_| fall(since, day, price * scale));
    After { d21, d63, d126, d252, now, fall }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct StockContext {
    /// `index:RELIANCE_NS`; none for a stock this server has no days of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub market: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sector: Option<String>,
    /// Day, factor and `split`, `bonus`, `other` (rights, a demerger) or `jump` (a fall nothing here explains).
    pub events: Vec<(String, f64, &'static str)>,
    /// The latest close here and its day.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<(String, f64)>,
    pub days: BTreeMap<String, StockDay>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Context {
    /// Stock-days left out for there being too many, the oldest.
    pub left: usize,
    /// NIFTY 50's closes from just before the first trade on, oldest first.
    pub nifty: Vec<(String, f64)>,
    pub stocks: BTreeMap<String, StockContext>,
}

/// Zerodha takes no brokerage on delivery, and ₹13 before GST a stock a day sold from the demat account.
pub(super) fn zerodha(m: ChargesModel) -> ChargesModel {
    ChargesModel { delivery_brokerage_pct: 0.0, dp_per_sell: 13.0, ..m }
}

/// A stock's day's charges by part: see [`StockDay::charges`].
pub(super) fn charges_of(rows: &[&Trade], model: &ChargesModel) -> [f64; 3] {
    let keys: Vec<String> = rows.iter().map(|t| if t.order.is_empty() { format!("{}|{}|{}", t.time, t.symbol, t.buy) } else { format!("{}|{}", t.order, t.buy) }).collect();
    let orders = orders_of(keys.iter().zip(rows).map(|(k, t)| (k.as_str(), OrderFill { buy: t.buy, qty: t.qty, price: t.price, day: t.date.clone() })));
    let of = |buy: bool| rows.iter().filter(|t| t.buy == buy).map(|t| t.qty).sum::<f64>();
    let (bought, sold) = (of(true), of(false));
    let both = bought.min(sold);
    // Funds and government securities pay next to no STT.
    let taxed = !rows.iter().any(|t| t.isin.starts_with("INF") || t.isin.starts_with("IN0"));
    let model = if taxed { model.clone() } else { ChargesModel { stt_delivery_pct: 0.0, stt_intraday_sell_pct: 0.0, ..model.clone() } };
    // Each order shared between the two parts as the day's quantity is.
    let part = |intraday: bool, side: Option<bool>| {
        let list: Vec<OrderFill> = orders
            .iter()
            .filter(|o| side.is_none_or(|s| o.buy == s))
            .filter_map(|o| {
                let share = both / if o.buy { bought } else { sold };
                let qty = o.qty * if intraday { share } else { 1.0 - share };
                (qty > 1e-9).then(|| OrderFill { qty, ..o.clone() })
            })
            .collect();
        if list.is_empty() { 0.0 } else { model.estimate(&list, !intraday).total }
    };
    [part(true, None), part(false, Some(true)), part(false, Some(false))]
}

/// The whole book's context (blocking: it reads each stock's days).
pub fn work_out(book: &Book, prices: &dyn Prices) -> Context {
    let keys = stock_keys(&book.trades);
    let mut days: BTreeMap<(&str, &str), Vec<&Trade>> = BTreeMap::new();
    for (t, k) in book.trades.iter().zip(&keys) {
        days.entry((t.date.as_str(), k.as_str())).or_default().push(t);
    }
    let left = days.len().saturating_sub(MOST_DAYS);
    let mut stocks: BTreeMap<&str, BTreeMap<&str, Vec<&Trade>>> = BTreeMap::new();
    for ((date, key), rows) in days.into_iter().skip(left) {
        stocks.entry(key).or_default().insert(date, rows);
    }
    let (nifty, regime, model) = (prices.nifty(), prices.regime(), zerodha(prices.charges()));
    let mut market: Vec<i64> = nifty.keys().copied().collect();
    market.sort_unstable();
    let begun = stocks.values().filter_map(|d| d.keys().next()).min().and_then(|d| parse_day(d)).unwrap_or(0) - FRESH;
    let closes = market.iter().filter(|d| **d >= begun).map(|d| (day_str(*d), nifty[d])).collect();
    let mut out = Context { left, nifty: closes, ..Context::default() };
    for (key, days) in stocks {
        let mut names: Vec<(String, String)> = Vec::new();
        for t in days.values().rev().flatten() {
            let name = (t.symbol.clone(), t.isin.clone());
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let found = prices.find(&names);
        let bars = found.as_ref().map(|f| prices.bars(&f.symbol)).unwrap_or_default();
        let events = found.as_ref().map(|f| f.events.clone()).unwrap_or_default();
        let scale = |day: i64| events.iter().filter(|e| e.day > day).map(|e| e.factor).product::<f64>();
        let mut told: Vec<(i64, f64, &'static str)> = events.iter().map(|e| (e.day, e.factor, e.kind.name())).collect();
        let first = days.keys().next().and_then(|d| parse_day(d)).unwrap_or(0);
        told.retain(|e| e.0 >= first);
        for w in bars.windows(2) {
            if w[1].day > first && w[0].close > 0.0 && w[1].close / w[0].close < JUMP {
                told.push((w[1].day, w[1].close / w[0].close, "jump"));
            }
        }
        told.sort_by_key(|e| e.0);
        // The market's days: NIFTY's, and the stock's own, so a day either is missing is still one.
        let mut sessions = market.clone();
        sessions.extend(bars.iter().map(|b| b.day));
        sessions.sort_unstable();
        sessions.dedup();
        let days = days
            .iter()
            .map(|(date, rows)| {
                let sold = rows.iter().map(|t| if t.buy { -t.qty } else { t.qty }).sum::<f64>() > 1e-9;
                let after = parse_day(date).filter(|_| sold && !sessions.is_empty()).map(|day| {
                    let (got, qty) = rows.iter().filter(|t| !t.buy).fold((0.0, 0.0), |(v, q), t| (v + t.price * t.qty, q + t.qty));
                    after(&bars, &sessions, day, got / qty, scale(day))
                });
                let (value, qty) = rows.iter().filter(|t| t.buy).fold((0.0, 0.0), |(v, q), t| (v + t.price * t.qty, q + t.qty));
                let entry = parse_day(date).filter(|_| qty > 0.0 && !bars.is_empty()).map(|day| entry(&bars, day, value / qty, scale(day), &nifty, &regime));
                (date.to_string(), StockDay { charges: charges_of(rows, &model), entry, after })
            })
            .collect();
        let (market, sector) = found.map_or((None, None), |f| (Some(format!("index:{}", f.symbol)), f.sector));
        out.stocks.insert(key.to_string(), StockContext { market, sector, last: bars.last().map(|b| (day_str(b.day), paise(b.close))), events: told.into_iter().map(|(d, f, k)| (day_str(d), f, k)).collect(), days });
    }
    out
}

// ---------------------------------------------------------------- the server's stores

/// The stores the charts and screens read.
pub struct Stores {
    pub indices: Arc<crate::indices::Indices>,
    pub charges: Box<dyn Fn() -> ChargesModel + Send + Sync>,
    /// The listed stocks by [`code_of`] their ISIN, and the generation they were listed in.
    listed: Mutex<Option<(u64, Arc<Listed>)>>,
}

/// Every exchange's stocks as listed: by a company's ISIN without its serial, and by ticker.
#[derive(Default)]
struct Listed {
    by_code: HashMap<String, String>,
    by_ticker: HashMap<String, (String, String)>,
}

/// A company's ISIN without its serial; another security's whole.
fn code_of(isin: &str) -> &str {
    if isin.starts_with("INE") { isin.get(..9).unwrap_or(isin) } else { isin }
}

impl Stores {
    pub fn new(indices: Arc<crate::indices::Indices>, charges: impl Fn() -> ChargesModel + Send + Sync + 'static) -> Self {
        Self { indices, charges: Box::new(charges), listed: Mutex::new(None) }
    }

    fn listed(&self) -> Arc<Listed> {
        let now = self.generation();
        let mut kept = self.listed.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, l)) = kept.as_ref().filter(|(g, _)| *g == now) {
            return l.clone();
        }
        let mut l = Listed::default();
        // NSE's first: a company on both is read there.
        for exch in [crate::bhavcopy::Exch::Nse, crate::bhavcopy::Exch::Bse] {
            for (symbol, ticker, isin) in self.indices.exchange(exch).map(|b| b.symbols()).unwrap_or_default() {
                l.by_code.entry(code_of(&isin).to_string()).or_insert_with(|| symbol.clone());
                l.by_ticker.entry(ticker).or_insert((symbol, isin));
            }
        }
        let l = Arc::new(l);
        *kept = Some((now, l.clone()));
        l
    }
}

impl Prices for Stores {
    fn find(&self, names: &[(String, String)]) -> Option<Found> {
        let l = self.listed();
        let symbol = names.iter().find_map(|(_, isin)| l.by_code.get(code_of(isin))).cloned().or_else(|| {
            // By ticker, unless it is another company's by now.
            names.iter().find_map(|(ticker, isin)| l.by_ticker.get(ticker).filter(|(_, theirs)| !(isin.starts_with("INE") && theirs.starts_with("INE") && code_of(isin) != code_of(theirs))).map(|(s, _)| s.clone()))
        })?;
        let (stocks, stock) = [crate::bhavcopy::Exch::Nse, crate::bhavcopy::Exch::Bse].into_iter().find_map(|e| self.indices.exchange(e).and_then(|b| b.stock_of(&symbol).map(|s| (b, s))))?;
        let told = stocks.actions_of(&stock.ticker);
        let events = stock
            .actions
            .iter()
            .map(|&(day, factor)| {
                let (kind, factor) = action_of(factor, told.iter().filter(|(d, _)| (d - day).abs() <= 5).map(|(_, p)| p.as_str()));
                Event { day, factor, kind }
            })
            .collect();
        Some(Found { sector: crate::sectors::Map::get().class_of(&stock.ticker).sector, symbol, events })
    }

    fn bars(&self, symbol: &str) -> Vec<Bar> {
        self.indices.days_of(symbol).into_iter().map(|c| Bar { day: c.open_time.div_euclid(tradoor_core::time::DAY), open: c.open, high: c.high, low: c.low, close: c.close, volume: c.volume }).collect()
    }

    fn nifty(&self) -> HashMap<i64, f64> {
        self.index().into_iter().map(|b| (b.day, b.close)).collect()
    }

    fn index(&self) -> Vec<Bar> {
        self.bars(crate::edgelab::NIFTY)
    }

    fn universe(&self) -> Vec<String> {
        // Companies: a fund's price is not a stock's.
        self.indices.nse_stocks().map(|b| b.symbols()).unwrap_or_default().into_iter().filter(|(_, _, isin)| isin.starts_with("INE")).map(|(symbol, ..)| symbol).collect()
    }

    fn purposes(&self, symbol: &str) -> Vec<(i64, String)> {
        [crate::bhavcopy::Exch::Nse, crate::bhavcopy::Exch::Bse].into_iter().find_map(|e| self.indices.exchange(e).and_then(|b| b.stock_of(symbol).map(|s| b.actions_of(&s.ticker)))).unwrap_or_default()
    }

    fn regime(&self) -> BTreeMap<i64, u8> {
        self.indices.nse_stocks().and_then(|b| b.regime()).map(|b| crate::quality::regime_of(&b).into_iter().map(|(day, (_, state))| (day, state as u8)).collect()).unwrap_or_default()
    }

    fn charges(&self) -> ChargesModel {
        (self.charges)()
    }

    fn generation(&self) -> u64 {
        use crate::bhavcopy::Exch;
        [Exch::Nse, Exch::Bse, Exch::NseIndex].into_iter().filter_map(|e| self.indices.exchange(e)).map(|b| b.generation.load(std::sync::atomic::Ordering::Relaxed)).sum()
    }
}

// ---------------------------------------------------------------- HTTP

/// The answer kept, for the book and the days it was worked out from.
type Kept = Arc<tokio::sync::Mutex<Option<(Arc<Book>, u64, axum::body::Bytes)>>>;

#[derive(Clone)]
pub struct ContextApi {
    pub book: Arc<Tradebook>,
    pub prices: Arc<dyn Prices>,
    pub auth: Auth,
    pub kept: Kept,
}

pub fn router<S>(api: ContextApi) -> Router<S> {
    Router::new().route("/tradebook/context", get(read)).with_state(api)
}

async fn read(State(api): State<ContextApi>, headers: HeaderMap) -> ApiResult<Response> {
    let (caller, account) = (api.auth)(headers).await;
    owner_only(caller, account.as_deref(), "read a tradebook here")?;
    let failed = |e: String| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e);
    // Held while it is worked out: a second page asking waits for the same answer. The work holds it
    // itself, so a page that leaves does not let another start beside it.
    let mut kept = api.kept.clone().lock_owned().await;
    let (tradebook, prices) = (api.book.clone(), api.prices.clone());
    let body = tokio::task::spawn_blocking(move || -> Result<axum::body::Bytes, String> {
        let (book, _) = tradebook.all()?;
        let now = prices.generation();
        if let Some((_, _, body)) = kept.as_ref().filter(|(b, g, _)| Arc::ptr_eq(b, &book) && *g == now) {
            return Ok(body.clone());
        }
        let body = axum::body::Bytes::from(serde_json::to_vec(&work_out(&book, prices.as_ref())).map_err(|e| e.to_string())?);
        *kept = Some((book, now, body.clone()));
        Ok(body)
    })
    .await
    .map_err(|_| failed("the tradebook's prices could not be read".into()))?
    .map_err(failed)?;
    Ok(([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "private, no-store")], body).into_response())
}

#[cfg(test)]
mod tests;
