//! When a market trades, for the bars still to come: a chart's space past its
//! newest bar, the drawings that stand in it and the countdown.
//!
//! Bars held say themselves when they opened. Those ahead are worked out here:
//! the next one opens with the first trading after the last one's period ends,
//! so a week-end, a night or a holiday has no slot, as it will have no bar.

use crate::time::{weekday, DAY};
use crate::ChartTimeframe;

/// A market's hours. The default is a market that never shuts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Calendar {
    /// Where the session opens, ms after UTC midnight.
    pub anchor: i64,
    /// How long it runs, ms; 0 for a market with no session.
    pub len: i64,
    /// Shut on Saturdays and Sundays though it has no session of known hours
    /// (an index read once a day): told by its bars.
    pub weekdays: bool,
    /// Holidays, days since the epoch.
    pub closed: Vec<i64>,
    /// Days with hours of their own, a Sunday's Muhurat session or a Budget
    /// Saturday: the day, and its open and close, ms after its UTC midnight.
    pub special: Vec<(i64, i64, i64)>,
}

/// How far ahead an opening is looked for: a market shut longer has no calendar.
const SEARCH_DAYS: i64 = 60;

impl Calendar {
    /// Whether it has a session with a bell.
    pub fn bell(&self) -> bool {
        self.len > 0 && self.len < DAY
    }

    /// The trading on `day`: from and to, epoch ms.
    fn session(&self, day: i64) -> Option<(i64, i64)> {
        let at = day * DAY;
        if !self.bell() {
            return (!self.weekdays || !matches!(weekday(at), 0 | 6)).then_some((at, at + DAY));
        }
        if let Some(&(_, open, close)) = self.special.iter().find(|s| s.0 == day) {
            return Some((at + open, at + close));
        }
        let open = at + self.anchor.rem_euclid(DAY);
        (!matches!(weekday(at), 0 | 6) && !self.closed.contains(&day)).then_some((open, open + self.len))
    }

    /// The first instant from `t` on at which it trades.
    fn trades_from(&self, t: i64) -> i64 {
        let day = t.div_euclid(DAY);
        (day - 1..day + SEARCH_DAYS).filter_map(|d| self.session(d)).find(|s| s.1 > t).map_or(t, |s| s.0.max(t))
    }

    /// When the bar after the one opened at `open` opens.
    pub fn next(&self, tf: ChartTimeframe, open: i64) -> i64 {
        let end = tf.end_at(open, self.anchor);
        if self.bell() || self.weekdays { tf.align_at(self.trades_from(end), self.anchor) } else { end }
    }

    /// When a period ending at `end` stops taking trades, counted from `now`: its last
    /// session's bell. `None` while the market is shut; `end` where it never is.
    pub fn stops(&self, now: i64, end: i64) -> Option<i64> {
        if !self.bell() {
            return Some(end);
        }
        let today = now.div_euclid(DAY);
        if !(today - 1..=today).any(|d| self.session(d).is_some_and(|(a, b)| (a..b).contains(&now))) {
            return None;
        }
        (today - 1..=(end - 1).div_euclid(DAY)).rev().filter_map(|d| self.session(d)).find(|s| s.0 < end).map(|s| s.1.min(end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::{iso_minute, parse_iso, HOUR};

    fn t(s: &str) -> i64 {
        parse_iso(s).unwrap()
    }

    fn nse() -> Calendar {
        let day = |s: &str| t(s) / DAY;
        Calendar { anchor: 13_500_000, len: 22_500_000, closed: vec![day("2026-12-25"), day("2027-01-26")], special: vec![(day("2026-11-08"), 12 * HOUR + HOUR / 2, 13 * HOUR + HOUR / 2)], ..Calendar::default() }
    }

    fn after(c: &Calendar, tf: &str, open: &str, n: usize) -> Vec<String> {
        let tf = ChartTimeframe::parse(tf).unwrap();
        std::iter::successors(Some(t(open)), |t| Some(c.next(tf, *t))).skip(1).take(n).map(iso_minute).collect()
    }

    #[test]
    fn the_bars_ahead_skip_nights_weekends_and_holidays() {
        let c = nse();
        assert_eq!(after(&c, "1d", "2026-12-23", 3), ["2026-12-24 00:00", "2026-12-28 00:00", "2026-12-29 00:00"], "Christmas and the weekend");
        assert_eq!(after(&c, "2d", "2026-12-24", 2), ["2026-12-27 00:00", "2026-12-29 00:00"], "counted from the epoch, a Sunday and its Monday one bar");
        assert_eq!(after(&c, "1w", "2026-12-21", 2), ["2026-12-28 00:00", "2027-01-04 00:00"]);
        assert_eq!(after(&c, "1M", "2026-12-01", 2), ["2027-01-01 00:00", "2027-02-01 00:00"]);
        // 15:15 IST is 09:45 UTC; the next session opens at 03:45.
        assert_eq!(after(&c, "15m", "2026-12-24T09:30:00Z", 3), ["2026-12-24 09:45", "2026-12-28 03:45", "2026-12-28 04:00"]);
        assert_eq!(after(&c, "1h", "2026-12-23T09:45:00Z", 2), ["2026-12-24 03:45", "2026-12-24 04:45"]);
        // Muhurat trading, a Sunday evening's hour: a bar on it, and Monday's as ever.
        assert_eq!(after(&c, "1d", "2026-11-06", 2), ["2026-11-08 00:00", "2026-11-09 00:00"]);
        assert_eq!(after(&c, "15m", "2026-11-06T09:45:00Z", 5), ["2026-11-08 12:30", "2026-11-08 12:45", "2026-11-08 13:00", "2026-11-08 13:15", "2026-11-09 03:45"]);
    }

    #[test]
    fn a_market_that_never_shuts_runs_on_and_one_of_weekdays_skips_them() {
        let c = Calendar::default();
        assert_eq!(after(&c, "1d", "2026-12-25", 2), ["2026-12-26 00:00", "2026-12-27 00:00"]);
        assert_eq!(after(&c, "4h", "2026-12-25T20:00:00Z", 1), ["2026-12-26 00:00"]);
        let w = Calendar { weekdays: true, ..Calendar::default() };
        assert_eq!(after(&w, "1d", "2026-12-25", 1), ["2026-12-28 00:00"]);
    }

    #[test]
    fn a_countdown_runs_to_the_period_s_last_bell_and_not_on_a_holiday() {
        let c = nse();
        let stops = |now: &str, end: &str| c.stops(t(now), t(end)).map(iso_minute);
        assert_eq!(stops("2026-12-23T05:00:00Z", "2026-12-24"), Some("2026-12-23 10:00".into()));
        assert_eq!(stops("2026-12-23T05:00:00Z", "2026-12-28"), Some("2026-12-24 10:00".into()), "the week ends on Thursday, Friday being Christmas");
        assert_eq!(stops("2026-12-25T05:00:00Z", "2026-12-26"), None, "Christmas");
        assert_eq!(stops("2026-11-08T12:40:00Z", "2026-11-09"), Some("2026-11-08 13:30".into()), "Muhurat trading");
        assert_eq!(stops("2026-11-08T05:00:00Z", "2026-11-09"), None, "that Sunday's morning");
        assert_eq!(Calendar::default().stops(t("2026-12-26T05:00:00Z"), t("2026-12-27")), Some(t("2026-12-27")));
    }
}
