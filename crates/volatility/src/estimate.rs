//! Each day's variance: realised from 5-minute bars, else from the daily range.

use serde::{Deserialize, Serialize};

/// A session's 5-minute bars on NSE: 09:15 to 15:30.
pub const SESSION_BARS: usize = 75;
/// The fewest of them a day must have for its realised variance to be used.
pub const MIN_BARS: usize = 60;
/// Days with both estimates a stock needs before its range days are scaled to its 5-minute ones.
pub const MIN_OVERLAP: usize = 20;

/// One session of a stock: its daily bar (back-adjusted, as the charts are),
/// and its realised variance from 5-minute bars where enough were kept.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DayObs {
    /// Days since 1970-01-01, the IST date.
    pub day: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    /// The session's realised variance (open to close, no overnight), from [`realised_variance`].
    pub rv: Option<f64>,
}

/// A day's variance, overnight included, as a fraction squared (0.0004 is a 2% day).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DayVar {
    pub day: i64,
    pub var: f64,
    /// From 5-minute bars (else from the daily range).
    pub measured: bool,
}

fn ln_ratio(a: f64, b: f64) -> Option<f64> {
    (a > 0.0 && b > 0.0 && a.is_finite() && b.is_finite()).then(|| (a / b).ln())
}

/// The realised variance of a session from its 5-minute bars, `(open, close)`
/// each, oldest first: the first bar's open to close, then each close to the
/// next, squared and summed. `None` with fewer than [`MIN_BARS`] or a price
/// that is no price.
pub fn realised_variance(bars: &[(f64, f64)]) -> Option<f64> {
    if bars.len() < MIN_BARS {
        return None;
    }
    let mut sum = ln_ratio(bars[0].1, bars[0].0)?.powi(2);
    for w in bars.windows(2) {
        sum += ln_ratio(w[1].1, w[0].1)?.powi(2);
    }
    Some(sum)
}

/// Garman and Klass's (1980) estimate of a session's variance from its open,
/// high, low and close: `½ ln(H/L)² − (2 ln 2 − 1) ln(C/O)²`, never below 0.
pub fn garman_klass(open: f64, high: f64, low: f64, close: f64) -> Option<f64> {
    let hl = ln_ratio(high, low)?;
    let co = ln_ratio(close, open)?;
    Some((0.5 * hl * hl - (2.0 * std::f64::consts::LN_2 - 1.0) * co * co).max(0.0))
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        0.5 * (v[n / 2 - 1] + v[n / 2])
    })
}

/// What a stock's Garman–Klass days are multiplied by to read as its 5-minute
/// ones: the median of realised over range variance on the days with both
/// (5-minute returns see moves the range cannot, and noise it does not), kept
/// within ½ to 3; 1 with fewer than [`MIN_OVERLAP`] such days.
pub fn range_scale(obs: &[DayObs]) -> f64 {
    let ratios: Vec<f64> = obs
        .iter()
        .filter_map(|o| {
            let gk = garman_klass(o.open, o.high, o.low, o.close)?;
            let rv = o.rv?;
            (gk > 0.0 && rv > 0.0).then(|| rv / gk)
        })
        .collect();
    if ratios.len() < MIN_OVERLAP {
        return 1.0;
    }
    median(ratios).unwrap_or(1.0).clamp(0.5, 3.0)
}

/// Each day's variance, from the second day on (the first has no close
/// before it): the overnight return squared plus the session's realised
/// variance, or its scaled range variance where it has none. A day that
/// moved not at all (a stock locked at its circuit, one that did not trade)
/// is lifted to a floor, 2% of the stock's median day, so a log can be taken.
pub fn daily_variances(obs: &[DayObs]) -> Vec<DayVar> {
    let scale = range_scale(obs);
    let mut out: Vec<DayVar> = Vec::with_capacity(obs.len());
    for w in obs.windows(2) {
        let (prev, o) = (&w[0], &w[1]);
        let Some(night) = ln_ratio(o.open, prev.close) else {
            continue;
        };
        let (session, measured) = match o.rv.filter(|v| v.is_finite() && *v >= 0.0) {
            Some(rv) => (rv, true),
            None => match garman_klass(o.open, o.high, o.low, o.close) {
                Some(gk) => (gk * scale, false),
                None => continue,
            },
        };
        out.push(DayVar {
            day: o.day,
            var: night * night + session,
            measured,
        });
    }
    let floor = median(out.iter().map(|d| d.var).collect()).map_or(1e-8, |m| (m * 0.02).max(1e-8));
    for d in &mut out {
        d.var = d.var.max(floor);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obs(day: i64, o: f64, h: f64, l: f64, c: f64, rv: Option<f64>) -> DayObs {
        DayObs {
            day,
            open: o,
            high: h,
            low: l,
            close: c,
            rv,
        }
    }

    #[test]
    fn realised_variance_sums_squared_returns() {
        // 60 bars: the first opens at 100 and closes at 101; then alternately 100 and 101.
        let mut bars = vec![(100.0, 101.0)];
        for i in 1..60 {
            let c = if i % 2 == 1 { 100.0 } else { 101.0 };
            bars.push((c, c));
        }
        let r: f64 = (101.0f64 / 100.0).ln();
        let got = realised_variance(&bars).unwrap();
        assert!((got - 60.0 * r * r).abs() < 1e-12, "{got}");
        // Too few bars, or a zero price: none.
        assert!(realised_variance(&bars[..59]).is_none());
        bars[10].1 = 0.0;
        assert!(realised_variance(&bars).is_none());
    }

    #[test]
    fn garman_klass_matches_its_formula_and_is_never_negative() {
        let gk = garman_klass(100.0, 103.0, 98.0, 102.0).unwrap();
        let want = 0.5 * (103.0f64 / 98.0).ln().powi(2)
            - (2.0 * 2f64.ln() - 1.0) * (102.0f64 / 100.0).ln().powi(2);
        assert!((gk - want).abs() < 1e-15);
        // A bar that went straight up: its range is all close-to-open, and it stays ≥ 0.
        assert!(garman_klass(100.0, 110.0, 100.0, 110.0).unwrap() >= 0.0);
        assert!(garman_klass(0.0, 1.0, 1.0, 1.0).is_none());
    }

    #[test]
    fn daily_variance_adds_the_overnight_gap_and_falls_back_to_the_range() {
        let days = vec![
            obs(1, 100.0, 101.0, 99.0, 100.0, None),
            obs(2, 102.0, 103.0, 101.0, 102.0, Some(0.0001)),
            obs(3, 102.0, 104.0, 100.0, 103.0, None),
        ];
        let v = daily_variances(&days);
        assert_eq!(v.len(), 2);
        let gap = (102.0f64 / 100.0).ln().powi(2);
        assert!((v[0].var - (gap + 0.0001)).abs() < 1e-15);
        assert!(v[0].measured);
        let gk = garman_klass(102.0, 104.0, 100.0, 103.0).unwrap();
        assert!(
            (v[1].var - gk).abs() < 1e-15,
            "fewer than 20 overlapping days: no scaling"
        );
        assert!(!v[1].measured);
    }

    #[test]
    fn range_days_are_scaled_to_the_stocks_own_five_minute_days() {
        // 30 days whose 5-minute variance is twice the range estimate; then one without.
        let mut days: Vec<DayObs> = (0..30)
            .map(|d| {
                let gk = garman_klass(100.0, 102.0, 99.0, 100.5).unwrap();
                obs(d, 100.0, 102.0, 99.0, 100.5, Some(2.0 * gk))
            })
            .collect();
        assert!((range_scale(&days) - 2.0).abs() < 1e-12);
        days.push(obs(30, 100.5, 102.0, 99.0, 101.0, None));
        let v = daily_variances(&days);
        let last = v.last().unwrap();
        let gk = garman_klass(100.5, 102.0, 99.0, 101.0).unwrap();
        assert!((last.var - 2.0 * gk).abs() < 1e-15);
    }

    #[test]
    fn a_day_locked_at_its_circuit_is_floored() {
        let mut days: Vec<DayObs> = (0..10)
            .map(|d| obs(d, 100.0, 102.0, 98.0, 100.0, None))
            .collect();
        days.push(obs(10, 100.0, 100.0, 100.0, 100.0, None));
        let v = daily_variances(&days);
        assert!(v.last().unwrap().var > 0.0);
        assert!(v.iter().all(|d| d.var.ln().is_finite()));
    }
}
