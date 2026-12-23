//! Phase C: the PAPER trading service (docs/phase-c/design.md, rules in
//! docs/trading-rulebook.md). It drives `tradoor-engine` from the LiveHub and
//! places every order on the server's own `PaperBroker`
//! (crates/brokers/src/paper.rs). **No order here can reach a real broker:**
//! there is no path from this module to Dhan's `Orders` (which answers
//! `Unsupported` anyway); the only `Orders`-like object it holds is a
//! `PaperBroker` it made itself.
//!
//! ```text
//! LiveHub::subscribe() ─► service loop ─┬─ Tick: PaperBroker::on_price (fills) → Position::on_fill;
//!                                       │        Position::on_tick / on_session_open; entry::evaluate_tick
//!                                       ├─ Bar (1m closed on a 5-min boundary, NSE 09:15 anchor):
//!                                       │        the hub's 5m bar → Trail5m + Position::on_bar; entry::evaluate_bar
//!                                       │        (RVol now) → sizing::prepare_entry → ticket / entry / blocked
//!                                       └─ every second: tickets and unfilled entries expire, the 15:00
//!                                                review, the 15:15 square-off (+ PaperBroker's as a safety
//!                                                net), the day's close (interest, roll) and a new day's book
//! ```
//!
//! **Orders.** Every order carries an idempotent tag `{positionId}:{role}:{n}`
//! (role `entry`, `stop`, `partial` or `exit`; a carry's two market orders
//! `carry-sell` and `carry-buy`, handled where they are placed), and its id is kept with the
//! position and [`OrderRole`](tradoor_engine::OrderRole) it belongs to, so a
//! paper fill goes back to `Position::on_fill`. A fill is handled once (by
//! order id), whether it came from `on_price` or at placement.
//!
//! **Files** (`{data}/trade/`, 0600 in a 0700 folder, written whole through a
//! temporary file, outside what `/data` serves: `api::public_data_path`):
//! `settings.json`, `plan/{YYYYMMDD}.json`, `book.json` (`{generation, state,
//! paper}` in one file, so the two can never be of different moments: the
//! state is the positions, pending entries, tickets, the risk book, per-market
//! entry counters and the kill switch's mode override; paper is the
//! PaperBroker's snapshot) and `journal/{YYYYMMDD}.jsonl` (the engine's
//! `JournalEvent` lines and the paper fills). Everything comes back on a
//! restart, and the positions are then made to agree with the paper broker's
//! books, which are the truth (`Inner::reconcile`: cut, adopted at a rule
//! stop, missing stops placed again; tag counters moved past every tag the
//! broker has). The older `state.json` + `paper.json` pair is read once and removed.
//!
//! **Reset** (`POST /api/trade/paper/reset`): a fresh `PaperBroker` of a new
//! capital once the account is flat (or, forced, after every order is
//! cancelled and every position closed at the last price); the account it
//! replaced is kept in `archive/{YYYYMMDD-HHMMSS-mmm}/`.
//!
//! **Logs** carry counts and kinds only: no amount, symbol or id.

pub mod api;
pub mod service;
pub mod store;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::Arc;

use tradoor_brokers::{IstDate, NseClock};
use tradoor_core::{Candle, Interval};

pub use service::Trade;

/// The NIFTY 50's market, for the review's market check.
pub const NIFTY: &str = "index:NIFTY_50_NSEI";

/// What the service reads besides the LiveHub. Every method may block (files):
/// the service calls them off the async threads.
pub trait MarketInfo: Send + Sync {
    /// The stock's completed daily bars before `today`, oldest first (PDH, daily ATR).
    fn daily(&self, market: &str, today: IstDate) -> Vec<Candle>;
    /// The stock's last 5-min bars of the sessions before `today`, oldest
    /// first, split-adjusted as the charts show them (the trail's warm-up).
    fn recent_5m(&self, market: &str, today: IstDate) -> Vec<Candle>;
    /// NIFTY 50's daily closes before `today` with their dates, oldest first.
    fn nifty_closes(&self, today: IstDate) -> Vec<(IstDate, f64)>;
    /// The stock's results and board-meeting dates from `today` on, `YYYY-MM-DD`.
    fn events(&self, market: &str, today: IstDate) -> Vec<String>;
    /// `events` of several stocks at once.
    fn events_of(&self, markets: &[String], today: IstDate) -> HashMap<String, Vec<String>> {
        markets.iter().map(|m| (m.clone(), self.events(m, today))).collect()
    }
    /// `None`: not MTF-eligible; else its leverage, when the list gives one.
    fn mtf(&self, market: &str) -> Option<Option<f64>>;
    /// Time-of-day RVol now, of the markets that have a reading.
    fn rvol(&self, markets: &[String]) -> HashMap<String, f64>;
    /// The market regime's latest report as served (regime.rs), held in memory: none until built.
    /// None in a replay: its days are the past, and the report is of today.
    fn regime(&self) -> Option<axum::body::Bytes> {
        None
    }
}

/// The server's sources: the bhavcopy's daily bars and board meetings, the
/// intraday store, the MTF list and the RVol service.
pub struct ServerInfo {
    pub indices: Arc<crate::indices::Indices>,
    pub intraday: Arc<crate::intraday::Intraday>,
    pub mtf: Arc<crate::mtf::Mtf>,
    pub rvol: Arc<crate::rvol::Rvol>,
}

fn symbol_of(market: &str) -> &str {
    market.strip_prefix("index:").unwrap_or(market)
}

impl MarketInfo for ServerInfo {
    fn daily(&self, market: &str, today: IstDate) -> Vec<Candle> {
        let symbol = symbol_of(market);
        let Some(stocks) = self.indices.stock(symbol) else { return Vec::new() };
        let mut bars = stocks.bars(symbol, Interval::D1, None, None, 400);
        bars.retain(|c| c.open_time < today.utc_midnight_ms());
        bars
    }

    fn recent_5m(&self, market: &str, today: IstDate) -> Vec<Candle> {
        let symbol = symbol_of(market);
        // The charts' read: adjusted for splits and bonuses by the daily bars, so a
        // warm-up across a corporate action is in today's prices.
        let midnight = today.at_minute(0);
        let mut bars = self.intraday.bars(symbol, tradoor_core::ChartTimeframe::M5, Some(today.add_days(-10).at_minute(0)), Some(midnight), 2_000, &self.indices.daily_of(symbol));
        bars.retain(|c| c.open_time < midnight);
        let keep = 120;
        if bars.len() > keep {
            bars.drain(..bars.len() - keep);
        }
        bars
    }

    fn nifty_closes(&self, today: IstDate) -> Vec<(IstDate, f64)> {
        let Some(nse) = self.indices.nse_stocks() else { return Vec::new() };
        nse.daily_closes(symbol_of(NIFTY)).into_iter().filter(|(day, _)| *day < today.0).map(|(day, c)| (IstDate(day), c)).collect()
    }

    fn events(&self, market: &str, today: IstDate) -> Vec<String> {
        let market = market.to_string();
        self.events_of(std::slice::from_ref(&market), today).remove(&market).unwrap_or_default()
    }

    /// The month's meeting files are read once for all of them.
    fn events_of(&self, markets: &[String], today: IstDate) -> HashMap<String, Vec<String>> {
        let Some(nse) = self.indices.nse_stocks().filter(|_| !markets.is_empty()) else { return HashMap::new() };
        let asked: HashMap<&str, &String> = markets.iter().map(|m| (symbol_of(m), m)).collect();
        let (_, _, by_ticker) = nse.maps();
        let mut out: HashMap<String, Vec<String>> = HashMap::new();
        for (ticker, day, _) in nse.meetings_from(today.0) {
            if let Some(m) = by_ticker.get(&ticker).and_then(|s| asked.get(s.as_str())) {
                out.entry((*m).clone()).or_default().push(IstDate(day).to_string());
            }
        }
        out
    }

    fn mtf(&self, market: &str) -> Option<Option<f64>> {
        self.mtf.lookup(market)
    }

    fn rvol(&self, markets: &[String]) -> HashMap<String, f64> {
        let v = self.rvol.readings(markets);
        markets.iter().filter_map(|m| Some((m.clone(), v["rows"][m.as_str()]["rvol"].as_f64()?))).collect()
    }

    fn regime(&self) -> Option<axum::body::Bytes> {
        self.indices.nse_stocks().and_then(|s| s.regime())
    }
}

/// The service with the server's sources; its loop runs on the hub's events.
pub fn start(data_dir: &std::path::Path, hub: Option<Arc<crate::live::LiveHub>>, info: ServerInfo, clock: &NseClock) -> Arc<Trade> {
    start_with(data_dir, hub, Arc::new(info), clock, Arc::new(tradoor_brokers::now_ms), std::time::Duration::from_secs(1))
}

/// [`start`] with sources, a clock and a timer period of the caller's: replay
/// mode (`replay.rs`) runs it on the replay's clock with a timer fast enough
/// for its minutes (the entry window, 15:00, 15:15 and the close in market time).
pub fn start_with(data_dir: &std::path::Path, hub: Option<Arc<crate::live::LiveHub>>, info: Arc<dyn MarketInfo>, clock: &NseClock, now: crate::live::Clock, every: std::time::Duration) -> Arc<Trade> {
    let trade = Trade::open(data_dir, hub, info, clock.clone(), now);
    trade.spawn_every(every);
    trade
}
