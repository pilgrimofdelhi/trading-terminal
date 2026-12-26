//! What a backtest reads, behind one trait: the server reads its stores
//! (bhavcopy daily bars, the intraday store's 5-min bars, screener.in's kept
//! pages); tests hand-make bars.

use serde::{Deserialize, Serialize};
use tradoor_core::Candle;
use tradoor_core::time::{DAY, civil_from_days, days_from_civil};

/// A day, as days since 1970-01-01 (an IST date: the bars' own dates).
pub type Day = i64;

/// `YYYY-MM-DD`.
pub fn day_str(d: Day) -> String {
    let (y, m, dd) = civil_from_days(d);
    format!("{y:04}-{m:02}-{dd:02}")
}

pub fn parse_day(s: &str) -> Option<Day> {
    let mut it = s.trim().splitn(3, '-');
    let (y, m, d) = (it.next()?, it.next()?, it.next()?);
    if y.len() != 4 || m.len() != 2 || d.len() != 2 {
        return None;
    }
    let (y, m, d): (i64, u32, u32) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let day = days_from_civil(y, m, d);
    (civil_from_days(day) == (y, m, d)).then_some(day)
}

/// The IST day a time (epoch ms UTC) falls on.
pub fn day_of_ms(ms: i64) -> Day {
    (ms + tradoor_engine::price::IST_OFFSET_MS).div_euclid(DAY)
}

/// One daily bar, back-adjusted for splits and bonuses.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DayBar {
    pub day: Day,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

impl DayBar {
    /// As a candle opening at the day's 09:15 IST (for the position's tick path).
    pub fn candle(&self) -> Candle {
        Candle { open_time: session_open_ms(self.day), open: self.open, high: self.high, low: self.low, close: self.close, volume: self.volume, quote_volume: None, taker_buy: None }
    }
}

/// 09:15 IST of `day`, epoch ms UTC.
pub fn session_open_ms(day: Day) -> i64 {
    day * DAY + (9 * 60 + 15) * 60_000 - tradoor_engine::price::IST_OFFSET_MS
}

/// One quarter's figures, crores of rupees.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Quarter {
    /// The quarter's last day.
    pub end: Day,
    pub sales: Option<f64>,
    pub profit: Option<f64>,
}

/// The day a quarter's results came out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResultsDay {
    /// The quarter's last day.
    pub quarter: Day,
    pub day: Day,
    /// From this day's close on they were surely known: the day after a real one; no earlier than the law's last day for
    /// an estimate, which is made with what came after it.
    pub known: Day,
    pub estimated: bool,
}

/// A stock of the universe.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StockInfo {
    /// As stored: `RELIANCE_NS`.
    pub symbol: String,
    /// As NSE names it: `RELIANCE`.
    pub ticker: String,
    pub sector: Option<String>,
    /// Its industry, where the sector map has one (the screens' group strength reads it before the sector).
    #[serde(default)]
    pub industry: Option<String>,
}

/// What a backtest reads. Every call may be slow (it reads files): each is made
/// once per stock where it can be.
pub trait DataSource: Send + Sync {
    /// The stocks with daily bars.
    fn stocks(&self) -> Vec<StockInfo>;
    /// A stock's daily bars, oldest first.
    fn daily(&self, symbol: &str) -> Vec<DayBar>;
    /// NIFTY 50's daily bars, oldest first.
    fn index_daily(&self) -> Vec<DayBar>;
    /// A stock's 5-min bars of the sessions `from..=to`, oldest first, in
    /// the session (09:15–15:30 IST), adjusted as the daily bars are.
    fn intraday(&self, symbol: &str, from: Day, to: Day) -> Vec<Candle>;
    /// NIFTY 50's 5-min bars of `from..=to` (empty where none are kept).
    fn index_intraday(&self, from: Day, to: Day) -> Vec<Candle>;
    /// A company's quarterly results, oldest first; `None`: none kept.
    fn quarters(&self, symbol: &str) -> Option<Vec<Quarter>>;
    /// A company's yearly results, oldest first, as [`Quarter`]s ending with the year; `None`: none kept.
    fn years(&self, _symbol: &str) -> Option<Vec<Quarter>> {
        None
    }
    /// The days its results came out, a quarter each, where one is known or can be told from `bars`.
    fn results_days(&self, _symbol: &str, _bars: &[DayBar]) -> Vec<ResultsDay> {
        Vec::new()
    }
    /// The first and last day with 5-min bars kept, if any (for the coverage report).
    fn intraday_span(&self, symbol: &str) -> Option<(Day, Day)>;
    /// Every stock's delivery by day where NSE's delivery files are kept, by symbol:
    /// the day, the delivered share of the volume (percent) and the shares delivered.
    fn delivery(&self) -> std::collections::HashMap<String, Vec<(Day, f64, f64)>> {
        std::collections::HashMap::new()
    }
    /// One stock's names and groups.
    fn one(&self, symbol: &str) -> Option<StockInfo> {
        self.stocks().into_iter().find(|s| s.symbol == symbol)
    }
    /// One stock's delivery, where it can be had without every other's.
    fn delivery_of(&self, symbol: &str) -> Vec<(Day, f64, f64)> {
        self.delivery().remove(symbol).unwrap_or_default()
    }
    /// The companies listed now, funds left out: what a test of every company reads.
    fn companies(&self) -> Vec<StockInfo> {
        self.stocks()
    }
    /// The companies that have stopped trading since the store's first day, each with its days. Slow: read off every
    /// day's file. Fewer or none once `cancel` is set.
    fn gone(&self, _cancel: &std::sync::atomic::AtomicBool) -> Vec<(StockInfo, Vec<DayBar>)> {
        Vec::new()
    }
    /// What the data is of, in a few characters: the same, and a whole run on it would say the same again.
    fn stamp(&self) -> Option<String> {
        None
    }
    /// Another index's daily bars, by its store name (`NIFTY_200_NSEI`); empty where none are kept.
    fn benchmark_daily(&self, _name: &str) -> Vec<DayBar> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_round_trip() {
        let d = parse_day("2024-02-29").unwrap();
        assert_eq!(day_str(d), "2024-02-29");
        assert!(parse_day("2023-02-29").is_none());
        assert!(parse_day("2024-2-1").is_none());
        // 09:15 IST is 03:45 UTC, the same day.
        let open = session_open_ms(d);
        assert_eq!(day_of_ms(open), d);
        assert_eq!(open.rem_euclid(DAY), (3 * 60 + 45) * 60_000);
    }
}
