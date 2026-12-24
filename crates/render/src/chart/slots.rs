//! Where a time stands among the bars, and the bars still to come.
//!
//! A drawing is kept by time. Between bars held, a time stands in proportion
//! between the two around it (`geometry`). Past the newest, forming one
//! included, it stands on the slots the market's calendar says will come: the
//! same ones the bars then fill, so a line's end ahead stays where it was put
//! as they do. The last gap carried on instead, as it was, a Monday's
//! three days made every slot ahead of it three days long.

use super::*;

/// Slots worked out ahead of the newest bar; past them they are as long as those, on the average.
const MOST: usize = 20_000;

impl Chart {
    /// Bars seen on no Saturday or Sunday over a fortnight: a market of weekdays, whose hours nothing else tells.
    pub(super) fn shut_at_weekends(&self) -> bool {
        let last = &self.candles[self.candles.len().saturating_sub(400)..];
        let span = last.last().map_or(0, |c| c.open_time) - last.first().map_or(0, |c| c.open_time);
        bar_span(self.timeframe) <= DAY && span >= 14 * DAY && !last.iter().any(|c| matches!(tradoor_core::time::weekday(c.open_time), 0 | 6))
    }

    /// The market's holidays and its days with hours of their own (`Calendar`): `[day, …]`, and `[day, open, close, …]`.
    pub fn set_holidays(&mut self, closed: &[f64], special: &[f64]) {
        self.calendar.closed = closed.iter().map(|d| *d as i64).collect();
        self.calendar.special = special.chunks_exact(3).map(|s| (s[0] as i64, s[1] as i64, s[2] as i64)).collect();
        self.ahead.get_mut().clear();
        self.touch();
    }

    /// When the bar after the one opened at `open` opens.
    pub(super) fn next_open(&self, open: i64) -> i64 {
        self.calendar.next(self.timeframe, open)
    }

    /// The slots ahead as `read` needs them, made as far as `enough` wants.
    fn slots<T>(&self, enough: impl Fn(&[f64]) -> bool, read: impl FnOnce(&[f64]) -> T) -> T {
        let mut ahead = self.ahead.borrow_mut();
        let mut last = ahead.last().or(self.times.last()).map_or(0, |t| *t as i64);
        while ahead.len() < MOST && !enough(&ahead) {
            // Never standing still, whatever the times are.
            last = self.next_open(last).max(last + 1);
            ahead.push(last as f64);
        }
        read(&ahead)
    }

    /// Where `time` stands on the bar axis, past the newest bar too.
    pub(super) fn logical_of(&self, time: f64) -> Option<f64> {
        let newest = *self.times.last()?;
        if !(time > newest) {
            return time_to_logical(&self.times, time);
        }
        let last = (self.times.len() - 1) as f64;
        Some(last + self.slots(|a| a.last().is_some_and(|t| *t >= time), |a| {
            let k = a.partition_point(|t| *t < time);
            let before = if k == 0 { newest } else { a[k - 1] };
            match a.get(k) {
                Some(t) => k as f64 + (time - before) / (t - before),
                None => k as f64 + (time - before) / ((before - newest) / k as f64),
            }
        }))
    }

    /// The slot ahead an event of `at` stands on: the one it falls in, or the next where the market is shut then.
    pub(super) fn slot_of_day(&self, at: i64) -> Option<usize> {
        let slot = self.logical_of(at as f64)?.floor();
        let open = self.time_of(slot)?.round() as i64;
        Some(slot as usize + usize::from(self.timeframe.end_at(open, self.session_anchor) <= at))
    }

    /// The time at a place on the bar axis: `logical_of` the other way.
    pub(super) fn time_of(&self, logical: f64) -> Option<f64> {
        let newest = *self.times.last()?;
        let past = logical - (self.times.len() - 1) as f64;
        if !(past > 0.0) {
            return logical_to_time(&self.times, logical);
        }
        let k = past.floor() as usize;
        Some(self.slots(|a| a.len() > k, |a| {
            let at = |i: usize| if i == 0 { newest } else { a[i - 1] };
            if k < a.len() {
                at(k) + (past - k as f64) * (a[k] - at(k))
            } else {
                at(a.len()) + (past - a.len() as f64) * (at(a.len()) - newest) / a.len() as f64
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tradoor_core::time::{parse_iso, weekday, HOUR};

    const NOW: i64 = 1_800_000_000_000;
    const ANCHOR: i64 = 13_500_000;

    fn t(s: &str) -> i64 {
        parse_iso(s).unwrap()
    }

    fn candle(open_time: i64, p: f64) -> Candle {
        Candle { open_time, open: p - 1.0, high: p + 3.0, low: p - 3.0, close: p + 1.0, volume: 1e5, quote_volume: None, taker_buy: None }
    }

    /// Christmas, Republic Day and Muhurat trading, a Sunday evening's hour.
    fn holidays(c: &mut Chart) {
        let day = |s: &str| (t(s) / DAY) as f64;
        c.set_holidays(&[day("2026-12-25"), day("2027-01-26")], &[day("2026-11-08"), 12.5 * HOUR as f64, 13.5 * HOUR as f64]);
    }

    fn market(tf: &str, nse: bool) -> Chart {
        let mut c = Chart::new(ChartTimeframe::parse(tf).unwrap());
        c.resize(1000.0, 600.0, 1.0);
        if nse {
            c.set_session_anchor(ANCHOR);
            c.set_session_len(22_500_000);
            holidays(&mut c);
        }
        c
    }

    /// Every bar of a market from `from`, as its calendar opens them.
    fn bars(c: &Chart, from: &str, n: usize) -> Vec<i64> {
        std::iter::successors(Some(t(from)), |t| Some(c.next_open(*t))).take(n).collect()
    }

    fn held(c: &mut Chart, times: &[i64]) {
        c.set_candles(times.iter().enumerate().map(|(i, t)| candle(*t, 1000.0 + i as f64)).collect());
    }

    #[test]
    fn a_time_goes_to_its_place_and_back_and_never_moves_as_bars_come() {
        for (tf, nse, from) in [
            ("1d", true, "2026-10-26"), ("2d", true, "2026-10-26"), ("1w", true, "2026-08-03"), ("1M", true, "2024-01-01"), ("15m", true, "2026-11-05T03:45:00Z"), ("1h", true, "2026-11-05T03:45:00Z"), ("5m", true, "2026-12-23T03:45:00Z"),
            ("1d", false, "2026-10-26"), ("4h", false, "2026-10-26"), ("15m", false, "2026-10-26"), ("7m", false, "2026-10-26"), ("1w", false, "2026-08-03"),
        ] {
            let mut c = market(tf, nse);
            let all = bars(&c, from, 90);
            // Where points a third of a slot apart stand once all their bars are there.
            held(&mut c, &all);
            let points: Vec<(f64, f64)> = (0..267).map(|k| f64::from(k) / 3.0).map(|l| (l, c.time_of(l).unwrap())).collect();
            for n in 2..=all.len() {
                held(&mut c, &all[..n - 1]);
                // The newest forming, as it is while he draws; then closed.
                for live in [true, false] {
                    if live {
                        c.set_live(Some(LiveBar { open_time: all[n - 1], open: 1.0, high: 2.0, low: 0.5, close: 1.5, volume: 1.0, closed: false }));
                    } else {
                        held(&mut c, &all[..n]);
                    }
                    for &(logical, time) in &points {
                        let at = c.logical_of(time).unwrap();
                        assert!((at - logical).abs() < 1e-6, "{tf} nse {nse}, {n} bars, live {live}: {logical} stands at {at}");
                        let back = c.time_of(at).unwrap();
                        assert!((back - time).abs() < 2.0, "{tf}: {time} comes back as {back}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_place_years_ahead_goes_there_and_back() {
        for (tf, nse) in [("1d", true), ("5m", true), ("1m", false), ("1M", true)] {
            let mut c = market(tf, nse);
            let all = bars(&c, "2026-12-01T03:45:00Z", 30);
            held(&mut c, &all);
            for logical in [100.0, 19_990.5, 20_100.25, 250_000.0] {
                let time = c.time_of(logical).unwrap();
                assert!((c.logical_of(time).unwrap() - logical).abs() < 1e-3, "{tf} {logical}");
            }
        }
    }

    #[test]
    fn a_holiday_nobody_knew_of_costs_one_slot() {
        let mut c = market("1d", true);
        let all = bars(&c, "2026-10-26", 20);
        held(&mut c, &all[..10]);
        let time = c.time_of(15.0).unwrap();
        // The 12th bar's day turned out shut: its bar never came.
        let came: Vec<i64> = all.iter().enumerate().filter(|(i, _)| *i != 12).map(|(_, t)| *t).collect();
        held(&mut c, &came);
        assert_eq!(c.logical_of(time), Some(14.0));
    }

    #[test]
    fn a_line_ended_on_the_forming_bar_of_a_monday_stands_on_it() {
        let mut c = market("1d", true);
        let days = bars(&c, "2026-06-01", 146);
        let days = &days[..days.iter().rposition(|d| weekday(*d) == 1).unwrap() + 1];
        let n = days.len() - 1;
        held(&mut c, &days[..n]);
        c.set_live(Some(LiveBar { open_time: days[n], open: 1140.0, high: 1160.0, low: 1130.0, close: 1150.0, volume: 1.0, closed: false }));
        c.set_magnet(Magnet::Strong);
        c.render(NOW);
        let (x0, x1) = (c.time.x(100.0) as f32, c.time.x(n as f64) as f32);
        let y = |c: &Chart, p: f64| c.panes[0].scale.y(p) as f32;
        c.set_tool(Some(DrawingKind::Trendline));
        for (x, y) in [(x0, y(&c, 1103.0)), (x1, y(&c, 1160.0))] {
            c.pointer_move(x, y);
            c.pointer_down(x, y, 0);
            c.pointer_up(x, y);
        }
        let made = c.take_events().into_iter().find_map(|e| if let Event::DrawingCreated { points, .. } = e { Some(points) } else { None }).unwrap();
        assert_eq!((made[1].time, made[1].price), (days[n] as f64, 1160.0));
        assert_eq!(c.logical_of(made[1].time), Some(n as f64));
        // Another chart's crosshair on that day stands on it too.
        c.set_linked_crosshair(Some(days[n]));
        assert_eq!(c.linked_slot(), Some(n as i64));
    }

    #[test]
    fn the_slots_ahead_and_the_countdown_know_christmas() {
        let mut c = market("1d", true);
        let days: Vec<i64> = bars(&c, "2026-10-01", 80).into_iter().filter(|d| *d <= t("2026-12-24")).collect();
        held(&mut c, &days);
        let n = days.len() as i64;
        let read = |k: i64| ticks::crosshair_label(c.slot_time(n + k).unwrap(), Some(DAY), false);
        assert_eq!([read(0), read(1)], ["Mon 28 Dec '26", "Tue 29 Dec '26"], "Thursday's next bars, past Christmas and the weekend");
        assert_eq!(c.countdown_end(t("2026-12-25") + ANCHOR + HOUR), None);
        assert_eq!(c.countdown_end(t("2026-11-08") + 13 * HOUR), Some(t("2026-11-08") + 13 * HOUR + HOUR / 2), "Muhurat trading");
    }

    #[test]
    fn a_market_of_weekdays_is_told_by_its_bars() {
        let mut c = market("1d", false);
        let days: Vec<i64> = (0..30).map(|d| t("2026-11-02") + d * DAY).filter(|d| !matches!(weekday(*d), 0 | 6)).collect();
        held(&mut c, &days);
        assert!(!matches!(weekday(c.slot_time(days.len() as i64).unwrap()), 0 | 6));
        held(&mut c, &(0..30).map(|d| t("2026-11-02") + d * DAY).collect::<Vec<_>>());
        assert_eq!(c.slot_time(30), Some(t("2026-12-02")), "a coin's trade on");
    }

    #[test]
    fn an_event_to_come_stands_on_its_day() {
        let mut c = market("1d", true);
        let days: Vec<i64> = bars(&c, "2026-10-01", 80).into_iter().filter(|d| *d <= t("2026-12-18")).collect();
        held(&mut c, &days);
        c.set_view(8.0, 20.0);
        // Tuesday 22 December, two trading days on; a Saturday's results, read on Monday; and one past the room ahead.
        c.set_events(["2026-12-22", "2026-12-26", "2027-06-01"].iter().map(|d| EventMark { at: t(d), kind: 2 }).collect());
        c.render(NOW);
        let last = days.len() as f64 - 1.0;
        let at: Vec<(usize, f32)> = c.event_places(&c.panes[0]).iter().map(|p| (p.0, p.1)).collect();
        assert_eq!(at, [(0, c.time.x(last + 2.0) as f32), (1, c.time.x(last + 5.0) as f32)]);
        // On weeks, in the week it falls in.
        let mut w = market("1w", true);
        let weeks = bars(&w, "2026-06-01", 28);
        held(&mut w, &weeks);
        w.set_view(8.0, 20.0);
        w.set_events(vec![EventMark { at: weeks[27] + 9 * DAY, kind: 2 }]);
        w.render(NOW);
        assert_eq!(w.event_places(&w.panes[0])[0].1, w.time.x(28.0) as f32);
    }
}
