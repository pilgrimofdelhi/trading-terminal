//! Tick rounding, percentages and IST time of day: the small arithmetic every
//! rule shares.

use tradoor_core::time::{DAY, MINUTE};

/// IST is UTC+05:30, in milliseconds.
pub const IST_OFFSET_MS: i64 = 19_800_000;

/// How far below the last price an aggressive exit's limit goes, in percent:
/// used when a price gaps past a stop's limit, so the exit fills at once.
pub const AGGRESSIVE_EXIT_PCT: f64 = 2.0;

/// Slack for float comparisons of prices (well under any tick).
pub const EPS: f64 = 1e-6;

/// Milliseconds after IST midnight.
pub fn ist_ms_of_day(ms: i64) -> i64 {
    (ms + IST_OFFSET_MS).rem_euclid(DAY)
}

/// Whole minutes after IST midnight.
pub fn ist_minute(ms: i64) -> u32 {
    (ist_ms_of_day(ms) / MINUTE) as u32
}

/// `p` percent of `x`.
pub fn pct(x: f64, p: f64) -> f64 {
    x * p / 100.0
}

/// Drops float dust left by multiplying a tick count back out (61.7000000001).
fn clean(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}

/// The highest tick at or below `x`. A tick of 0 or less leaves `x` as it is.
pub fn floor_tick(x: f64, tick: f64) -> f64 {
    if tick <= 0.0 {
        return clean(x);
    }
    clean((x / tick + 1e-7).floor() * tick)
}

/// The lowest tick at or above `x`.
pub fn ceil_tick(x: f64, tick: f64) -> f64 {
    if tick <= 0.0 {
        return clean(x);
    }
    clean((x / tick - 1e-7).ceil() * tick)
}

/// A sell limit that fills now: the last price less `slip_pct`, down to a tick.
pub fn sell_limit(ltp: f64, slip_pct: f64, tick: f64) -> f64 {
    floor_tick(ltp * (1.0 - slip_pct / 100.0), tick).max(tick.max(0.0))
}

/// Rupees without float dust (19.500000000000014 → 19.5): four decimals.
pub fn money(x: f64) -> f64 {
    (x * 1e4).round() / 1e4
}

/// Whole shares in `x`, forgiving float dust just under an integer (199.9999999).
pub fn whole(x: f64) -> u32 {
    if !x.is_finite() || x <= 0.0 {
        return 0;
    }
    (x + 1e-9).floor().min(u32::MAX as f64) as u32
}

/// Rupees (or any price) in a reason: two decimals.
pub fn rs(x: f64) -> String {
    format!("{x:.2}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_to_ticks() {
        let cases: &[(f64, f64, f64, f64)] = &[
            // x, tick, floor, ceil
            (1235.79456, 0.05, 1235.75, 1235.80),
            (2452.45, 0.05, 2452.45, 2452.45),
            (100.1, 0.05, 100.10, 100.10),
            (99.099, 0.05, 99.05, 99.10),
            (61.7, 0.05, 61.70, 61.70),
            (123.456, 0.01, 123.45, 123.46),
            (123.456, 0.0, 123.456, 123.456),
            (10.0, 0.1, 10.0, 10.0),
        ];
        for &(x, tick, f, c) in cases {
            assert_eq!(floor_tick(x, tick), f, "floor {x} @ {tick}");
            assert_eq!(ceil_tick(x, tick), c, "ceil {x} @ {tick}");
        }
    }

    #[test]
    fn ist_minutes() {
        // 2026-12-14 09:15 IST = 03:45 UTC.
        let day = 1_797_206_400_000i64; // 2026-12-14T00:00Z
        assert_eq!(ist_minute(day + 3 * 3_600_000 + 45 * 60_000), 9 * 60 + 15);
        assert_eq!(ist_minute(day + 8 * 3_600_000 + 30 * 60_000), 14 * 60);
        assert_eq!(ist_minute(day + 20 * 3_600_000), 90);
    }

    #[test]
    fn whole_shares_forgive_dust() {
        assert_eq!(whole(199.99999999999), 200);
        assert_eq!(whole(199.6), 199);
        assert_eq!(whole(-1.0), 0);
        assert_eq!(whole(f64::NAN), 0);
    }

    #[test]
    fn sell_limits() {
        assert_eq!(sell_limit(100.0, 2.0, 0.05), 98.0);
        assert_eq!(sell_limit(101.23, 0.1, 0.05), 101.10);
    }
}
