//! India's index futures and BSE's BANKEX, from the broker (Dhan): markets no
//! bhavcopy carries, so their daily bars, search entries and live day are the
//! broker's (docs/brokers/dhan-api.md §2, §3).
//!
//! - **Markets.** `index:NIFTY_FUT_NSEI`, `index:BANKNIFTY_FUT_NSEI`
//!   (NSE_FNO), `index:SENSEX_FUT_BSEI`, `index:BANKEX_FUT_BSEI` (BSE_FNO):
//!   continuous front-month futures, each the nearest unexpired `FUTIDX`
//!   contract, rolled to the next at 15:30 IST on the expiry date
//!   (`dhan::instruments::front`). And `index:BANKEX` (IDX_I 69). SENSEX keeps
//!   its own market, `index:SENSEX`, whose daily bars stay Yahoo's (indices.rs);
//!   the broker adds its live ticks and intraday bars.
//! - **Live, intraday.** Like NSE's indices: the LiveHub streams them with the
//!   indices (live.rs), the intraday store and backfill keep their bars
//!   (`intraday::serves`), the adapter resolving each to its contract of the
//!   moment. A future's intraday history is its contract's own: Dhan's
//!   intraday chart API takes no `expiryCode`, so bars before the front month
//!   was the front are the then-later month's, and nothing before its listing
//!   (about three months); kept bars stay as fetched, so from here on the store
//!   stitches the months by itself, each day fetched with the contract that
//!   was the front that day.
//! - **Daily.** Dhan's daily chart API with `expiryCode: 0` on the front
//!   contract's id (Dhan's continuous current-expiry series), and BANKEX's
//!   index id, read at most every [`DAILY_TTL_MS`] and kept in memory, today's
//!   bar from the live feed until Dhan has it. The broker's data: to a signed-in
//!   account only, as its intraday bars are.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use axum::body::Bytes;
use serde_json::Value;
use tokio::sync::Mutex;
use tradoor_brokers::dhan::instruments::INDEX_FUTURES;
use tradoor_brokers::{Interval, IstDate};
use tradoor_core::{Candle, ChartTimeframe};
use tradoor_store::now_ms;
use tradoor_venues::{Product, Venue};

use crate::api::ApiError;
use crate::brokers::Brokers;
use crate::live::LiveHub;

const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;
/// The daily bars are read again from the broker at most this often.
pub const DAILY_TTL_MS: i64 = 30 * MINUTE;
/// After a failed read, the next is not tried for this long.
const RETRY_MS: i64 = 2 * MINUTE;
/// Bars one request returns at most (indices.rs's).
const MAX_BARS: usize = 2000;
/// Daily bars are asked from here on: before any of these markets' continuous data.
const DAILY_FROM: (i64, u32, u32) = (2008, 1, 1);

/// BSE indices the broker adds: symbol, name, search base. SENSEX has its daily market already (indices.rs).
const BSE_INDICES: [(&str, &str, &str); 1] = [("BANKEX", "BSE BANKEX, India", "BANKEX")];

/// The symbols whose daily bars come from here.
pub fn handles(symbol: &str) -> bool {
    INDEX_FUTURES.iter().any(|(_, _, s, _)| *s == symbol) || BSE_INDICES.iter().any(|(s, _, _)| *s == symbol)
}

/// What a search finds a market by, its letters run together as the picker
/// joins a query's words (`NIFTY FUT` → `NIFTYFUT`).
pub fn search_base(symbol: &str) -> Option<String> {
    if let Some((_, underlying, _, _)) = INDEX_FUTURES.iter().find(|(_, _, s, _)| *s == symbol) {
        return Some(format!("{underlying}FUT"));
    }
    BSE_INDICES.iter().find(|(s, _, _)| *s == symbol).map(|(_, _, b)| b.to_string())
}

/// Every symbol kept in intraday history from here: the futures, SENSEX and
/// BANKEX (the backfill's universe takes them with NSE's indices).
pub fn intraday_symbols() -> Vec<String> {
    INDEX_FUTURES.iter().map(|(_, _, s, _)| s.to_string()).chain(["SENSEX".to_string()]).chain(BSE_INDICES.iter().map(|(s, _, _)| s.to_string())).collect()
}

/// A day's bars kept, and when read.
#[derive(Default)]
struct Kept {
    read_at: i64,
    failed_at: i64,
    bars: Vec<Candle>,
}

pub struct BrokerIndices {
    brokers: Arc<Brokers>,
    live: Option<Arc<LiveHub>>,
    daily: Mutex<HashMap<String, Kept>>,
}

static HANDLE: OnceLock<Arc<BrokerIndices>> = OnceLock::new();

/// Set up with the broker (none: nothing is served here, and the markets are not listed).
pub fn start(brokers: &Arc<Brokers>, live: Option<Arc<LiveHub>>) -> Option<Arc<BrokerIndices>> {
    brokers.market_data()?;
    let me = Arc::new(BrokerIndices { brokers: brokers.clone(), live, daily: Mutex::default() });
    let _ = HANDLE.set(me.clone());
    Some(me)
}

pub fn handle() -> Option<Arc<BrokerIndices>> {
    HANDLE.get().cloned()
}

/// The markets as the symbol search lists them (none without a broker).
pub fn products() -> Vec<Product> {
    handle().map(|h| h.products()).unwrap_or_default()
}

/// A product row for one of these markets.
fn product(symbol: &str, name: String, base: String, last: Option<f64>, prev: Option<f64>) -> Product {
    Product {
        market: format!("{}:{symbol}", Venue::Index.id()),
        venue: Venue::Index.id(),
        symbol: symbol.to_string(),
        base,
        quote: "INR".to_string(),
        kind: "index",
        native: None,
        name: Some(name),
        price_decimals: Some(2),
        quote_volume_24h: None,
        last_price: last,
        change_pct: last.zip(prev).filter(|(_, p)| *p != 0.0).map(|(l, p)| (l / p - 1.0) * 100.0),
        class: Some("index"),
    }
}

/// A future's name with its contract now: `NIFTY Futures (current month) · NIFTY-Dec2026-FUT, expires 2026-12-29`.
pub fn future_name(name: &str, contract: Option<(&str, &str)>) -> String {
    match contract {
        Some((ticker, expiry)) => format!("{name} · {ticker}, expires {expiry}"),
        None => name.to_string(),
    }
}

/// The rows `[t, o, h, l, c, v]` of `bars` folded to `interval` (1d, 1w, 1M),
/// the forming one kept, within `start`..=`end`: from `start` on when given,
/// else the last `limit`.
pub fn rows(bars: &[Candle], interval: &str, start: Option<i64>, end: Option<i64>, limit: usize) -> Result<Vec<Value>, ApiError> {
    let tf = match interval {
        "1d" | "1w" | "1M" => ChartTimeframe::parse(interval),
        _ => None,
    }
    .ok_or_else(|| ApiError::bad_request("no such bar length"))?;
    let mut folded: Vec<Candle> = Vec::new();
    for c in bars {
        let at = tf.align(c.open_time);
        match folded.last_mut() {
            Some(b) if b.open_time == at => {
                b.high = b.high.max(c.high);
                b.low = b.low.min(c.low);
                b.close = c.close;
                b.volume += c.volume;
            }
            _ => folded.push(Candle { open_time: at, ..*c }),
        }
    }
    let within = folded.into_iter().filter(|c| start.is_none_or(|s| c.open_time >= s) && end.is_none_or(|e| c.open_time <= e));
    let limit = limit.clamp(1, MAX_BARS);
    let picked: Vec<Candle> = if start.is_some() {
        within.take(limit).collect()
    } else {
        let all: Vec<Candle> = within.collect();
        all[all.len().saturating_sub(limit)..].to_vec()
    };
    let round = |v: f64| (v * 100.0).round() / 100.0;
    Ok(picked.iter().map(|c| Value::from(vec![c.open_time as f64, round(c.open), round(c.high), round(c.low), round(c.close), c.volume.round()])).collect())
}

/// Daily bars with today's from the live feed after them, while the broker's lack it.
pub fn with_live_day(mut bars: Vec<Candle>, day: Option<Candle>) -> Vec<Candle> {
    if let Some(day) = day
        && bars.last().is_none_or(|l| l.open_time < day.open_time)
    {
        bars.push(day);
    }
    bars
}

impl BrokerIndices {
    fn products(&self) -> Vec<Product> {
        let dhan = self.brokers.dhan_adapter();
        let kept = self.daily.try_lock().ok();
        let quote = |symbol: &str| -> (Option<f64>, Option<f64>) {
            if let Some(s) = self.live.as_ref().and_then(|l| l.snapshot(&format!("index:{symbol}")))
                && let Some((last, _)) = s.last
            {
                return (Some(last), s.prev_close);
            }
            let bars = kept.as_ref().and_then(|k| k.get(symbol)).map(|k| &k.bars[..]).unwrap_or_default();
            let mut closes = bars.iter().rev().map(|c| c.close);
            (closes.next(), closes.next())
        };
        let mut out = Vec::new();
        for (_, _, symbol, name) in INDEX_FUTURES {
            let contract = dhan.as_ref().and_then(|d| d.front_contract(&format!("index:{symbol}")));
            let (last, prev) = quote(symbol);
            out.push(product(symbol, future_name(name, contract.as_ref().map(|c| (c.ticker.as_str(), c.expiry.as_str()))), search_base(symbol).unwrap_or_default(), last, prev));
        }
        for (symbol, name, base) in BSE_INDICES {
            let (last, prev) = quote(symbol);
            out.push(product(symbol, name.to_string(), base.to_string(), last, prev));
        }
        out
    }

    /// A market's daily bars, read from the broker when the kept ones are old.
    async fn daily(&self, symbol: &str) -> Vec<Candle> {
        let now = now_ms();
        let mut kept = self.daily.lock().await;
        let k = kept.entry(symbol.to_string()).or_default();
        if now - k.read_at < DAILY_TTL_MS || now - k.failed_at < RETRY_MS {
            return k.bars.clone();
        }
        let read = async {
            let md = self.brokers.market_data().ok_or("no broker")?;
            let instrument = md.resolve(&format!("index:{symbol}")).ok_or("the broker does not list it")?;
            let from = tradoor_core::time::days_from_civil(DAILY_FROM.0, DAILY_FROM.1, DAILY_FROM.2) * DAY;
            md.history(&instrument, Interval::D1, from, (now / DAY + 2) * DAY).await.map_err(|e| {
                tracing::warn!(error = %e, symbol, "reading daily bars from the broker");
                "the broker refused"
            })
        };
        match read.await {
            Ok(bars) if !bars.is_empty() => {
                k.bars = bars;
                k.read_at = now;
            }
            Ok(_) | Err(_) => k.failed_at = now,
        }
        k.bars.clone()
    }

    /// Today's daily bar from the live feed.
    fn live_day(&self, symbol: &str) -> Option<Candle> {
        let snap = self.live.as_ref()?.snapshot(&format!("index:{symbol}"))?;
        snap.day.filter(|_| snap.date == Some(IstDate::of_ms(now_ms())))
    }

    /// `/api/index/candles` for one of these markets: daily, weekly or monthly rows.
    pub async fn bars(&self, symbol: &str, interval: &str, start: Option<i64>, end: Option<i64>, limit: i64) -> Result<Bytes, ApiError> {
        let bars = with_live_day(self.daily(symbol).await, self.live_day(symbol));
        let rows = rows(&bars, interval, start, end, limit.max(1) as usize)?;
        Ok(Bytes::from(serde_json::to_vec(&rows).unwrap_or_default()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(day: i64, close: f64) -> Candle {
        Candle { open_time: day * DAY, open: close - 1.0, high: close + 2.0, low: close - 3.0, close, volume: 10.0, ..Default::default() }
    }

    #[test]
    fn the_markets_are_named_and_found_as_traders_type_them() {
        for s in ["NIFTY_FUT_NSEI", "BANKNIFTY_FUT_NSEI", "SENSEX_FUT_BSEI", "BANKEX_FUT_BSEI", "BANKEX"] {
            assert!(handles(s), "{s}");
            assert!(crate::intraday::serves(s), "{s} is kept in intraday history");
        }
        assert!(!handles("SENSEX"), "SENSEX's days stay Yahoo's");
        assert!(!handles("NIFTY_50_NSEI"));
        // The picker joins a query's words: "NIFTY FUT", "NIFTYFUT", "BANKNIFTY FUT", "SENSEX FUT", "BANKEX FUT".
        assert_eq!(search_base("NIFTY_FUT_NSEI").as_deref(), Some("NIFTYFUT"));
        assert_eq!(search_base("BANKNIFTY_FUT_NSEI").as_deref(), Some("BANKNIFTYFUT"));
        assert_eq!(search_base("SENSEX_FUT_BSEI").as_deref(), Some("SENSEXFUT"));
        assert_eq!(search_base("BANKEX_FUT_BSEI").as_deref(), Some("BANKEXFUT"));
        assert_eq!(search_base("BANKEX").as_deref(), Some("BANKEX"));
        assert_eq!(intraday_symbols().len(), 6);
        let p = product("NIFTY_FUT_NSEI", future_name("NIFTY Futures (current month)", Some(("NIFTY-Dec2026-FUT", "2026-12-29"))), "NIFTYFUT".into(), Some(101.0), Some(100.0));
        assert_eq!((p.market.as_str(), p.class, p.kind), ("index:NIFTY_FUT_NSEI", Some("index"), "index"));
        assert_eq!(p.name.as_deref(), Some("NIFTY Futures (current month) · NIFTY-Dec2026-FUT, expires 2026-12-29"));
        assert!((p.change_pct.unwrap() - 1.0).abs() < 1e-9);
    }

    /// The NSE heatmap takes NSE's index futures (their front contract's NSE_FNO book); BSE's have none (Dhan's depth feeds are NSE's).
    #[test]
    fn nse_futures_have_a_depth_heatmap_bse_none() {
        assert_eq!(crate::depth::symbol_of("index:NIFTY_FUT_NSEI"), Some("NIFTY_FUT_NSEI"));
        assert_eq!(crate::depth::symbol_of("index:BANKNIFTY_FUT_NSEI"), Some("BANKNIFTY_FUT_NSEI"));
        assert_eq!(crate::depth::symbol_of("index:SENSEX_FUT_BSEI"), None);
        assert_eq!(crate::depth::symbol_of("index:NIFTY_50_NSEI"), None, "an index has no book");
        assert_eq!(crate::depth::symbol_of("index:RELIANCE_NS"), Some("RELIANCE_NS"));
    }

    #[test]
    fn daily_rows_fold_to_weeks_and_months_with_the_forming_one() {
        // 2026-12-14 is a Monday.
        let mon = tradoor_core::time::days_from_civil(2026, 12, 14);
        let bars: Vec<Candle> = (0..5).map(|d| bar(mon + d, 100.0 + d as f64)).collect();
        let days = rows(&bars, "1d", None, None, 3).unwrap();
        assert_eq!(days.len(), 3);
        assert_eq!(days[2][0].as_f64(), Some(((mon + 4) * DAY) as f64));
        let weeks = rows(&bars, "1w", None, None, 10).unwrap();
        assert_eq!(weeks.len(), 1, "the forming week is kept");
        assert_eq!((weeks[0][1].as_f64(), weeks[0][4].as_f64(), weeks[0][5].as_f64()), (Some(99.0), Some(104.0), Some(50.0)));
        assert_eq!(rows(&bars, "1d", Some((mon + 1) * DAY), None, 2).unwrap().len(), 2);
        assert!(rows(&bars, "5m", None, None, 2).is_err());
        // Today's live bar joins until the broker has the day.
        let live = with_live_day(bars.clone(), Some(bar(mon + 5, 200.0)));
        assert_eq!(live.len(), 6);
        assert_eq!(with_live_day(bars.clone(), Some(bar(mon + 4, 200.0))).last().unwrap().close, 104.0, "the broker's own day stands");
    }
}
