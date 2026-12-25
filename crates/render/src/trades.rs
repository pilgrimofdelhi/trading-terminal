//! The reader's own buys and sells as marks on the candles: which bar each
//! fill belongs to, and one mark a side a bar. Pure: `chart.rs` places and
//! paints them beside the scripts' bar marks.
//!
//! Times are epoch ms. The market is Indian, so a fill's day is its day in
//! India whatever the browser's or the chart's time zone.

use tradoor_core::format::format_price;
use tradoor_core::time::{civil, DAY, MINUTE};
use tradoor_core::ChartTimeframe;

use crate::color::Color;

/// India's clock ahead of UTC.
const IST: i64 = 330 * MINUTE;
/// NSE's and BSE's open, 09:15 IST, from the day's start in UTC.
const OPEN: i64 = 225 * MINUTE;
/// NSE's and BSE's close, 15:30 IST, from the day's start in UTC.
const CLOSE: i64 = 10 * 60 * MINUTE;
/// Hyphen-minus is too short between two dates or times.
const TO: char = '–';

/// One execution, or a row of a broker's file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TradeFill {
    /// When, or for a row with only a date (`dated`) that date's UTC midnight.
    pub at: i64,
    pub dated: bool,
    pub buy: bool,
    /// Done on paper, not with money.
    pub paper: bool,
    pub qty: f64,
    pub price: f64,
    /// Which order it filled: the fills of one order share it.
    pub order: u32,
}

/// How the marks are drawn (Chart settings → Trades).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TradeStyle {
    /// Arrows in place of the round tags.
    pub arrows: bool,
    pub price: bool,
    pub qty: bool,
    /// What it came to in rupees: quantity by price.
    pub amount: bool,
    /// The reader's own colours; the theme's candles' where none.
    pub buy: Option<Color>,
    pub sell: Option<Color>,
}

/// Every buy, or every sell, of one bar.
#[derive(Clone, Debug, PartialEq)]
pub struct TradeMark {
    pub bar: usize,
    pub buy: bool,
    pub paper: bool,
    pub qty: f64,
    /// The average price paid, by quantity: as traded, never adjusted.
    pub price: f64,
    pub orders: usize,
    pub first: i64,
    pub last: i64,
    pub dated: bool,
}

/// A moment's day in India, as that date's UTC midnight: how daily bars are keyed.
fn day_of(at: i64) -> i64 {
    (at + IST).div_euclid(DAY) * DAY
}

/// The bar a fill belongs to: the one it happened in. On bars shorter than a
/// day a fill outside the session's bars (the opening auction at 09:07, the
/// closing session after 15:30) goes to its day's first or last bar. None for
/// a fill outside the bars held or in a gap of them, and for one with only a date on such bars.
pub fn bar_of(f: &TradeFill, times: &[f64], tf: ChartTimeframe, anchor: i64) -> Option<usize> {
    let intraday = tf.approx_ms() < DAY;
    if f.dated && intraday {
        return None;
    }
    let at = if f.dated || intraday { f.at } else { day_of(f.at) };
    let after = times.partition_point(|t| *t <= at as f64);
    let same_day = |i: usize| times.get(i).is_some_and(|t| day_of(*t as i64) == day_of(at));
    if after > 0 {
        let i = after - 1;
        if at < tf.end_at(times[i] as i64, anchor) {
            return Some(i);
        }
        // During the session, past the newest bar: its own bar is still to come.
        let to_come = after == times.len() && at.rem_euclid(DAY) < CLOSE;
        if intraday && !to_come && same_day(i) && at.rem_euclid(DAY) >= CLOSE {
            return Some(i);
        }
    }
    (intraday && same_day(after) && at.rem_euclid(DAY) < OPEN).then_some(after)
}

/// The marks of `fills` on the bars opening at `times`, by bar: at most a buy
/// and a sell each for real trades and for paper.
pub fn marks_of(fills: &[TradeFill], times: &[f64], tf: ChartTimeframe, anchor: i64) -> Vec<TradeMark> {
    let mut placed: Vec<(usize, bool, bool, &TradeFill)> = fills.iter().filter(|f| f.qty > 0.0 && f.price >= 0.0).filter_map(|f| Some((bar_of(f, times, tf, anchor)?, f.paper, !f.buy, f))).collect();
    placed.sort_by_key(|(bar, paper, sell, f)| (*bar, *paper, *sell, f.order));
    let mut out: Vec<TradeMark> = Vec::new();
    let mut order = 0;
    for (bar, paper, sell, f) in placed {
        match out.last_mut() {
            Some(m) if (m.bar, m.paper, m.buy) == (bar, paper, !sell) => {
                m.price = (m.price * m.qty + f.price * f.qty) / (m.qty + f.qty);
                m.qty += f.qty;
                m.orders += usize::from(f.order != order);
                m.first = m.first.min(f.at);
                m.last = m.last.max(f.at);
                m.dated |= f.dated;
            }
            _ => out.push(TradeMark { bar, buy: !sell, paper, qty: f.qty, price: f.price, orders: 1, first: f.at, last: f.at, dated: f.dated }),
        }
        order = f.order;
    }
    out
}

/// A whole number of shares grouped as India writes it: 12,34,567.
fn grouped(v: f64) -> String {
    let digits = format!("{}", v.round().max(0.0) as u64);
    let head = digits.len().saturating_sub(3);
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && i <= head && (head - i) % 2 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

impl TradeMark {
    /// The letter on its tag.
    pub fn letter(&self) -> &'static str {
        if self.buy { "B" } else { "S" }
    }

    /// The figures asked for, written by the tag; empty where none are.
    pub fn figures(&self, s: &TradeStyle) -> String {
        let price = format_price(self.price, Some(2));
        let traded = match (s.qty, s.price) {
            (false, false) => String::new(),
            (true, false) => grouped(self.qty),
            (false, true) => price,
            (true, true) => format!("{} @ {price}", grouped(self.qty)),
        };
        match (s.amount, traded.is_empty()) {
            (false, _) => traded,
            (true, true) => self.rupees(),
            (true, false) => format!("{traded} · {}", self.rupees()),
        }
    }

    fn rupees(&self) -> String {
        format!("₹{}", grouped(self.qty * self.price))
    }

    /// The words beside a mark under the pointer: what, when, the price paid;
    /// how much only where the reader shows quantities.
    pub fn detail(&self, s: &TradeStyle) -> String {
        let what = match (self.paper, self.buy) {
            (false, true) => "Buy",
            (false, false) => "Sell",
            (true, true) => "Paper buy (not real)",
            (true, false) => "Paper sell (not real)",
        };
        let several = self.orders > 1;
        let mut out = format!("{what}\n{}\n{} {}", self.when(), if several { "Average price" } else { "Price" }, format_price(self.price, Some(2)));
        if s.qty {
            out += &format!("\nQuantity {}", grouped(self.qty));
            if several {
                out += &format!(" in {} orders", self.orders);
            }
        }
        if s.amount {
            out += &format!("\nAmount {}", self.rupees());
        }
        out
    }

    fn when(&self) -> String {
        const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        let day = |at: i64| {
            let c = civil(day_of(at));
            format!("{} {} {}", c.day, MONTHS[c.month0 as usize % 12], c.year)
        };
        let clock = |at: i64| {
            let m = (at + IST).rem_euclid(DAY) / MINUTE;
            format!("{:02}:{:02}", m / 60, m % 60)
        };
        let (a, b) = (day(self.first), day(self.last));
        if a != b {
            return format!("{a} {TO} {b}");
        }
        if self.dated {
            return a;
        }
        let (x, y) = (clock(self.first), clock(self.last));
        if x == y { format!("{a}, {x} IST") } else { format!("{a}, {x}{TO}{y} IST") }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tradoor_core::time::parse_iso;

    /// NSE's open, 09:15 IST, after UTC midnight.
    const ANCHOR: i64 = 13_500_000;

    /// A time on India's clock.
    fn ist(s: &str) -> i64 {
        parse_iso(&format!("{s}Z")).unwrap() - IST
    }
    fn fill(at: &str, buy: bool, qty: f64, price: f64, order: u32) -> TradeFill {
        TradeFill { at: ist(at), dated: false, buy, paper: false, qty, price, order }
    }
    /// Sessions' bars, 09:15 to 15:30 IST, on these days.
    fn session(tf: &str, days: &[&str]) -> (ChartTimeframe, Vec<f64>) {
        let tf = ChartTimeframe::parse(tf).unwrap();
        let mut out: Vec<f64> = Vec::new();
        for d in days {
            for m in 0..375 {
                let t = tf.align_at(ist(&format!("{d}T09:15:00")) + m * MINUTE, ANCHOR) as f64;
                if out.last() != Some(&t) {
                    out.push(t);
                }
            }
        }
        (tf, out)
    }
    fn on(tf: &str, days: &[&str], at: &str) -> Option<String> {
        let (tf, times) = session(tf, days);
        bar_of(&fill(at, true, 1.0, 1.0, 1), &times, tf, ANCHOR).map(|i| tradoor_core::time::iso_minute(times[i] as i64 + IST))
    }

    #[test]
    fn a_fill_before_the_first_bar_held_is_on_none() {
        let (tf, times) = session("1m", &["2026-12-14"]);
        let late = &times[165..];
        let bar = |at: &str| bar_of(&fill(at, true, 1.0, 1.0, 1), late, tf, ANCHOR);
        assert_eq!(bar("2026-12-14T09:20:00"), None, "the bars begin at 12:00");
        assert_eq!(bar("2026-12-14T09:07:00"), Some(0), "the auction: the day's first bar");
    }

    #[test]
    fn a_fill_stands_in_the_bar_that_contains_it_at_the_bell_and_at_the_close() {
        let days = &["2026-12-14", "2026-12-15"][..];
        let bar = |tf: &str, at: &str| on(tf, days, at).unwrap();
        for (tf, open, last) in [("1m", "09:15", "15:29"), ("5m", "09:15", "15:25"), ("15m", "09:15", "15:15"), ("30m", "09:15", "15:15"), ("1h", "09:15", "15:15"), ("2h", "09:15", "15:15"), ("4h", "09:15", "13:15")] {
            assert_eq!(bar(tf, "2026-12-14T09:15:00"), format!("2026-12-14 {open}"), "{tf}");
            assert_eq!(bar(tf, "2026-12-14T15:29:59"), format!("2026-12-14 {last}"), "{tf}");
            assert_eq!(bar(tf, "2026-12-15T09:15:00"), format!("2026-12-15 {open}"), "{tf}");
        }
        assert_eq!(bar("15m", "2026-12-14T09:29:59"), "2026-12-14 09:15");
        assert_eq!(bar("15m", "2026-12-14T09:30:00"), "2026-12-14 09:30");
        // The opening auction and the closing session.
        assert_eq!(bar("15m", "2026-12-15T09:07:42"), "2026-12-15 09:15");
        assert_eq!(bar("15m", "2026-12-14T15:45:00"), "2026-12-14 15:15");
    }

    #[test]
    fn nothing_is_drawn_outside_the_bars_held() {
        let days = &["2026-12-14", "2026-12-15"][..];
        for at in ["2026-12-11T10:00:00", "2026-12-16T10:00:00", "2027-01-20T10:00:00"] {
            assert_eq!(on("15m", days, at), None, "{at}");
        }
        // A day missing between two is not the day before's.
        assert_eq!(on("15m", &["2026-12-14", "2026-12-16"], "2026-12-15T10:00:00"), None);
        // While the session runs, a fill past the newest bar waits for its own.
        let (tf, mut times) = session("5m", &["2026-12-14"]);
        times.truncate(4);
        assert_eq!(bar_of(&fill("2026-12-14T09:36:00", true, 1.0, 1.0, 1), &times, tf, ANCHOR), None);
        assert_eq!(bar_of(&fill("2026-12-14T09:34:00", true, 1.0, 1.0, 1), &times, tf, ANCHOR), Some(3));
        assert_eq!(bar_of(&fill("2026-12-14T09:34:00", true, 1.0, 1.0, 1), &[], tf, ANCHOR), None);
    }

    #[test]
    fn days_weeks_and_months_hold_indias_dates() {
        let at = |s: &str| parse_iso(&format!("{s}T00:00:00Z")).unwrap() as f64;
        let of = |tf: &str, times: &[&str], when: &str| bar_of(&fill(when, true, 1.0, 1.0, 1), &times.iter().map(|t| at(t)).collect::<Vec<_>>(), ChartTimeframe::parse(tf).unwrap(), ANCHOR);
        let days = &["2026-12-11", "2026-12-14", "2026-12-15"][..];
        assert_eq!(of("1d", days, "2026-12-14T09:15:00"), Some(1));
        assert_eq!(of("1d", days, "2026-12-14T15:29:59"), Some(1));
        assert_eq!(of("1d", days, "2026-12-14T00:30:00"), Some(1), "the day in India, not in UTC");
        assert_eq!(of("1d", days, "2026-12-16T10:00:00"), None, "a day with no bar");
        assert_eq!(of("1d", days, "2026-12-12T10:00:00"), None);
        let weeks = &["2026-12-07", "2026-12-14"][..];
        assert_eq!(of("1w", weeks, "2026-12-07T09:15:00"), Some(0));
        assert_eq!(of("1w", weeks, "2026-12-11T15:29:59"), Some(0));
        assert_eq!(of("1w", weeks, "2026-12-18T10:00:00"), Some(1));
        assert_eq!(of("1w", weeks, "2026-12-21T10:00:00"), None);
        let months = &["2026-11-01", "2026-12-01"][..];
        assert_eq!(of("1M", months, "2026-11-30T15:29:59"), Some(0));
        assert_eq!(of("1M", months, "2026-12-01T09:15:00"), Some(1));
        assert_eq!(of("1M", months, "2027-01-01T09:15:00"), None);
    }

    #[test]
    fn a_row_with_only_a_date_shows_on_days_and_not_on_minutes() {
        let day = parse_iso("2026-12-14T00:00:00Z").unwrap();
        let f = TradeFill { at: day, dated: true, ..fill("2026-12-14T00:00:00", false, 5.0, 100.0, 1) };
        assert_eq!(bar_of(&f, &[day as f64], ChartTimeframe::D1, ANCHOR), Some(0));
        let (tf, times) = session("15m", &["2026-12-14"]);
        assert_eq!(bar_of(&f, &times, tf, ANCHOR), None);
        let m = &marks_of(&[f], &[day as f64], ChartTimeframe::D1, ANCHOR)[0];
        assert_eq!(m.detail(&TradeStyle::default()), "Sell\n14 Dec 2026\nPrice 100.00");
    }

    #[test]
    fn a_bars_buys_are_one_mark_its_sells_another_paper_apart() {
        let (tf, times) = session("1h", &["2026-12-14"]);
        let paper = TradeFill { paper: true, ..fill("2026-12-14T09:50:00", true, 7.0, 99.0, 9) };
        let fills = [
            // One order in three parts, another beside it, and a sale on the same candle.
            fill("2026-12-14T09:20:00", true, 10.0, 100.0, 1),
            fill("2026-12-14T09:21:00", false, 12.0, 104.0, 3),
            fill("2026-12-14T09:20:01", true, 20.0, 101.0, 1),
            fill("2026-12-14T09:58:00", true, 40.0, 102.0, 2),
            fill("2026-12-14T09:20:02", true, 30.0, 102.0, 1),
            paper,
            fill("2026-12-14T11:00:00", false, 0.0, 104.0, 4),
        ];
        let got = marks_of(&fills, &times, tf, ANCHOR);
        assert_eq!(got.iter().map(|m| (m.bar, m.buy, m.paper, m.qty, m.orders)).collect::<Vec<_>>(), [(0, true, false, 100.0, 2), (0, false, false, 12.0, 1), (0, true, true, 7.0, 1)]);
        assert!((got[0].price - (1000.0 + 2020.0 + 3060.0 + 4080.0) / 100.0).abs() < 1e-9, "by quantity");
        let (bare, full) = (TradeStyle::default(), TradeStyle { price: true, qty: true, ..TradeStyle::default() });
        assert_eq!((got[0].letter(), got[1].letter(), got[0].figures(&bare)), ("B", "S", String::new()));
        assert_eq!(got[0].figures(&full), "100 @ 101.60");
        let amount = TradeStyle { amount: true, ..TradeStyle::default() };
        assert_eq!([got[0].figures(&amount), got[0].figures(&TradeStyle { amount: true, ..full })], ["₹10,160", "100 @ 101.60 · ₹10,160"]);
        assert!(got[0].detail(&amount).ends_with("\nAmount ₹10,160") && !got[0].detail(&amount).contains("Quantity"));
        assert_eq!(got[0].detail(&bare), "Buy\n14 Dec 2026, 09:20–09:58 IST\nAverage price 101.60", "no quantity unless asked for");
        assert_eq!(got[0].detail(&full), "Buy\n14 Dec 2026, 09:20–09:58 IST\nAverage price 101.60\nQuantity 100 in 2 orders");
        assert!(got[2].detail(&bare).starts_with("Paper buy (not real)\n14 Dec 2026, 09:50 IST"));
    }

    #[test]
    fn quantities_group_as_india_writes_them() {
        assert_eq!([0.0, 999.0, 1_000.0, 98_765.0, 1_234_567.0, 12_345_678.0].map(grouped), ["0", "999", "1,000", "98,765", "12,34,567", "1,23,45,678"]);
    }
}
