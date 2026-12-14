//! Time-of-day relative volume: the baseline and the live figure, pure maths.
//!
//! NSE's day is 75 five-minute slots, 09:15 to 15:30 IST; slot 0 is 09:15–09:20.
//!
//! - **Baseline.** From the last N (default 20) full sessions of 5m bars, the
//!   average *cumulative* volume up to and including each slot. A session
//!   with too few slots traded (missing data, a short special session) is
//!   left out; fewer than 10 sessions left gives no baseline.
//! - **Live.** RVol is today's cumulative volume over the baseline's expected
//!   cumulative volume at this instant, which runs linearly through the
//!   current slot from the last slot's figure to this one's. After the close
//!   it compares with the whole day.
//!
//! Compare like with like: if the baseline's 09:15 bar carries the pre-open
//! auction (as REST 5m bars may), so should today's count. The live bars
//! leave it out (`TickAggregator::pre_open_volume`); bins/server learns which
//! REST does and adds it back when it does.

use serde::{Deserialize, Serialize};
use tradoor_core::Candle;
use tradoor_core::time::{DAY, MINUTE};

use crate::clock::{IST_OFFSET_MS, OPEN_MIN};

/// Five-minute slots in a regular session.
pub const SLOTS: usize = 75;
pub const SLOT_MS: i64 = 5 * MINUTE;
/// The session's open, ms after IST midnight.
const OPEN_MS: i64 = OPEN_MIN as i64 * MINUTE;

/// Which slot `ms` falls in, if it is in the session.
pub fn slot_of(ms: i64) -> Option<usize> {
    let into = (ms + IST_OFFSET_MS).rem_euclid(DAY) - OPEN_MS;
    (0..SLOTS as i64 * SLOT_MS).contains(&into).then_some((into / SLOT_MS) as usize)
}

/// How a baseline is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaselineOpts {
    /// The most sessions averaged: the latest ones.
    pub max_days: usize,
    /// Fewer usable sessions than this gives no baseline.
    pub min_days: usize,
    /// A session counts only if this many of its slots have a bar.
    pub min_slots: usize,
}

impl Default for BaselineOpts {
    fn default() -> Self {
        Self { max_days: 20, min_days: 10, min_slots: 60 }
    }
}

/// Average cumulative volume by slot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RvolBaseline {
    /// `slots[i]`: the average volume from the open to the end of slot `i`.
    pub slots: Vec<f64>,
    /// How many sessions were averaged.
    pub days: usize,
}

/// RVol now.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RvolReading {
    pub rvol: f64,
    pub cum_vol: f64,
    /// The baseline's cumulative volume at this instant.
    pub expected: f64,
    pub slot: usize,
    pub days: usize,
}

/// The baseline from past sessions, oldest first, each its own day's 5m bars
/// (finer bars are added up per slot; bars outside the session are ignored).
/// Default options: the last 20 usable sessions, at least 10.
pub fn baseline(sessions: &[Vec<Candle>]) -> Option<RvolBaseline> {
    baseline_with(sessions, &BaselineOpts::default())
}

pub fn baseline_with(sessions: &[Vec<Candle>], opts: &BaselineOpts) -> Option<RvolBaseline> {
    let mut used: Vec<[f64; SLOTS]> = sessions.iter().rev().filter_map(|s| cumulative(s, opts.min_slots)).take(opts.max_days).collect();
    if used.len() < opts.min_days.max(1) {
        return None;
    }
    used.reverse();
    let days = used.len();
    let slots = (0..SLOTS).map(|i| used.iter().map(|s| s[i]).sum::<f64>() / days as f64).collect();
    Some(RvolBaseline { slots, days })
}

/// One session's cumulative volume by slot, if enough of it is there.
fn cumulative(bars: &[Candle], min_slots: usize) -> Option<[f64; SLOTS]> {
    let mut per = [0.0; SLOTS];
    let mut seen = [false; SLOTS];
    for c in bars {
        if let Some(i) = slot_of(c.open_time).filter(|_| c.volume.is_finite() && c.volume >= 0.0) {
            per[i] += c.volume;
            seen[i] = true;
        }
    }
    if seen.iter().filter(|s| **s).count() < min_slots.max(1) {
        return None;
    }
    let mut total = 0.0;
    for v in &mut per {
        total += *v;
        *v = total;
    }
    (total > 0.0).then_some(per)
}

impl RvolBaseline {
    /// The expected cumulative volume at `now_ms` and its slot: interpolated
    /// through the slot by the time gone in it; the whole day after the close.
    /// `None` before the open.
    pub fn expected_at(&self, now_ms: i64) -> Option<(f64, usize)> {
        let into = (now_ms + IST_OFFSET_MS).rem_euclid(DAY) - OPEN_MS;
        if into < 0 || self.slots.is_empty() {
            return None;
        }
        let last = self.slots.len() - 1;
        let slot = ((into / SLOT_MS) as usize).min(last);
        let frac = ((into - slot as i64 * SLOT_MS) as f64 / SLOT_MS as f64).min(1.0);
        let before = if slot == 0 { 0.0 } else { self.slots[slot - 1] };
        Some((before + (self.slots[slot] - before) * frac, slot))
    }
}

/// Today's RVol: `cum_vol` (today's volume up to `now_ms`) over the baseline's
/// expectation. `None` before the open or while nothing is expected yet.
pub fn rvol(baseline: &RvolBaseline, cum_vol: f64, now_ms: i64) -> Option<RvolReading> {
    let (expected, slot) = baseline.expected_at(now_ms)?;
    if expected.is_nan() || expected <= 0.0 || !cum_vol.is_finite() {
        return None;
    }
    Some(RvolReading { rvol: cum_vol / expected, cum_vol, expected, slot, days: baseline.days })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::IstDate;

    fn day(n: i64) -> IstDate {
        "2026-11-02".parse::<IstDate>().unwrap().add_days(n)
    }

    /// A session of 75 five-minute bars of `per_slot(i)` shares each.
    fn session(d: IstDate, per_slot: impl Fn(usize) -> f64) -> Vec<Candle> {
        (0..SLOTS).map(|i| Candle { open_time: d.at_minute(OPEN_MIN + 5 * i as u32), open: 1.0, high: 1.0, low: 1.0, close: 1.0, volume: per_slot(i), quote_volume: None, taker_buy: None }).collect()
    }

    /// Five sessions of 100 a slot and five of 300: 200 a slot on average.
    fn ten() -> Vec<Vec<Candle>> {
        (0..10).map(|n| session(day(n), |_| if n < 5 { 100.0 } else { 300.0 })).collect()
    }

    fn now(h: u32, m: u32, s: i64) -> i64 {
        day(20).at_minute(h * 60 + m) + s * 1000
    }

    #[test]
    fn slots_run_from_09_15_to_15_30() {
        assert_eq!(slot_of(now(9, 14, 59)), None);
        assert_eq!(slot_of(now(9, 15, 0)), Some(0));
        assert_eq!(slot_of(now(9, 19, 59)), Some(0));
        assert_eq!(slot_of(now(9, 20, 0)), Some(1));
        assert_eq!(slot_of(now(15, 25, 0)), Some(74));
        assert_eq!(slot_of(now(15, 30, 0)), None);
    }

    #[test]
    fn the_baseline_averages_cumulative_volume() {
        let b = baseline(&ten()).unwrap();
        assert_eq!(b.days, 10);
        assert_eq!(b.slots.len(), SLOTS);
        assert_eq!(b.slots[0], 200.0);
        assert_eq!(b.slots[1], 400.0);
        assert_eq!(b.slots[74], 15_000.0);
        // Uneven through the day: (10 + 30) / 2 at the first slot, then +5 a slot.
        let mut s: Vec<_> = (0..10).map(|n| session(day(n), |i| if i == 0 { if n % 2 == 0 { 10.0 } else { 30.0 } } else { 5.0 })).collect();
        let b = baseline(&s).unwrap();
        assert_eq!((b.slots[0], b.slots[1], b.slots[74]), (20.0, 25.0, 20.0 + 5.0 * 74.0));
        // A missing slot adds nothing there, but the session still counts.
        s.iter_mut().for_each(|bars| bars.retain(|c| slot_of(c.open_time) != Some(3)));
        let b = baseline(&s).unwrap();
        assert_eq!((b.slots[2], b.slots[3], b.slots[4]), (30.0, 30.0, 35.0));
    }

    #[test]
    fn too_few_sessions_give_no_baseline() {
        let mut s = ten();
        s.pop();
        assert!(baseline(&s).is_none());
        // A session cut short (a third of its slots) is not one.
        s.push(session(day(9), |_| 300.0).into_iter().take(25).collect());
        assert!(baseline(&s).is_none());
        s.push(Vec::new());
        assert!(baseline(&s).is_none());
        s.push(session(day(10), |_| 300.0));
        let b = baseline(&s).unwrap();
        assert_eq!(b.days, 10);
        // 5 × 100 + 5 × 300 again, the short and empty days skipped.
        assert_eq!(b.slots[0], 200.0);
    }

    #[test]
    fn the_latest_sessions_are_the_ones_averaged() {
        // 25 sessions: the first five of 1,000 a slot, then 20 of 100.
        let s: Vec<_> = (0..25).map(|n| session(day(n), |_| if n < 5 { 1_000.0 } else { 100.0 })).collect();
        let b = baseline(&s).unwrap();
        assert_eq!(b.days, 20);
        assert_eq!(b.slots[0], 100.0);
        let b = baseline_with(&s, &BaselineOpts { max_days: 25, ..BaselineOpts::default() }).unwrap();
        // (5 × 1,000 + 20 × 100) / 25 = 280.
        assert_eq!(b.slots[0], 280.0);
    }

    #[test]
    fn live_rvol_interpolates_through_the_slot() {
        let b = baseline(&ten()).unwrap();
        // 09:17:30: half of slot 0 expected, 100 shares.
        let r = rvol(&b, 150.0, now(9, 17, 30)).unwrap();
        assert_eq!((r.slot, r.expected, r.rvol, r.days), (0, 100.0, 1.5, 10));
        // 09:22:30: slot 1, 200 + half of the next 200.
        let r = rvol(&b, 600.0, now(9, 22, 30)).unwrap();
        assert_eq!((r.slot, r.expected, r.rvol), (1, 300.0, 2.0));
        // 12:00 is slot 33, at its start: 33 × 200.
        let r = rvol(&b, 3_300.0, now(12, 0, 0)).unwrap();
        assert_eq!((r.slot, r.expected, r.rvol), (33, 6_600.0, 0.5));
        // After the close, against the whole day.
        let r = rvol(&b, 30_000.0, now(17, 0, 0)).unwrap();
        assert_eq!((r.slot, r.expected, r.rvol), (74, 15_000.0, 2.0));
        // Before the open, and at the very open, nothing to compare with.
        assert!(rvol(&b, 100.0, now(9, 0, 0)).is_none());
        assert!(rvol(&b, 100.0, now(9, 15, 0)).is_none());
    }

    #[test]
    fn readings_serialize_for_the_api() {
        let b = baseline(&ten()).unwrap();
        let v = serde_json::to_value(rvol(&b, 150.0, now(9, 17, 30)).unwrap()).unwrap();
        assert_eq!(v, serde_json::json!({ "rvol": 1.5, "cumVol": 150.0, "expected": 100.0, "slot": 0, "days": 10 }));
        let back: RvolBaseline = serde_json::from_value(serde_json::to_value(&b).unwrap()).unwrap();
        assert_eq!(back, b);
    }
}
