//! What the model reads about a setup, every figure known at the setup day's
//! close (nothing of the next session or later: a test changes every later bar
//! and checks no figure moves).
//!
//! | # | Feature | How |
//! |---|---|---|
//! | 0 | RS rating | the screens' own rating that day, 1–99, among the day's liquid stocks |
//! | 1 | RVol | the day's volume over the 50 sessions before it |
//! | 2 | Pocket pivot today | an up close on more volume than any down day of the 10 sessions before (Morales & Kacher), 1 or 0 |
//! | 3 | Pocket pivots, 20 days | how many of the last 20 sessions were pocket pivots |
//! | 4 | Base tightness | the last 10 sessions' high-to-low range over ATR(14): small is tight (the VCP's contraction) |
//! | 5 | From the 52-week high | close over the highest high of the last 252 sessions, less 1, percent |
//! | 6, 7 | Vs the 50- and 200-day | close over each average, less 1, percent |
//! | 8 | 50-day slope | the 50-day average over itself 10 sessions before, less 1, percent |
//! | 9, 10 | Sales, profit YoY | the latest quarter usable that day (its end + 60 days) against the same quarter a year before |
//! | 11 | Industry strength | its industry's (else sector's) 3 months against NIFTY, ranked among the day's stocks, 0–100 |
//! | 12 | Market P(up) | the regime model's filtered probability of the uptrend state that day (crates/regime) |
//! | 13 | Market state | that day's most likely state: 0 downtrend, 1 choppy, 2 uptrend |
//! | 14 | Volatility percentile | the HAR's three horizons of the daily range variance (Garman–Klass plus the overnight gap), the day, the week and the month averaged, ranked in the stock's own last year, 0–100 |
//! | 15 | Gap | the day's open over the close before, less 1, percent |
//! | 16 | Screens | how many of the long-bias screens list the stock that day |
//! | 17 | ATR % | ATR(14) over the close, percent |
//! | 18 | Screen record | the screen's own hit rate, worked out from the training events only (target encoding, smoothed toward the overall rate) |
//!
//! No delivery: the owner reads pocket pivots for institutional buying.
//! Missing figures are NaN; the trees send them down a learned side.

use tradoor_edgelab::DayBar;
use tradoor_volatility::estimate::garman_klass;

pub const F: usize = 19;

pub const RS: usize = 0;
pub const RVOL: usize = 1;
pub const PP_TODAY: usize = 2;
pub const PP_20: usize = 3;
pub const TIGHT: usize = 4;
pub const FROM_HIGH: usize = 5;
pub const VS50: usize = 6;
pub const VS200: usize = 7;
pub const SLOPE50: usize = 8;
pub const SALES: usize = 9;
pub const PROFIT: usize = 10;
pub const GROUP: usize = 11;
pub const P_UP: usize = 12;
pub const STATE: usize = 13;
pub const VOL_PCT: usize = 14;
pub const GAP: usize = 15;
pub const SCREENS: usize = 16;
pub const ATR_PCT: usize = 17;
pub const SCREEN_REC: usize = 18;

/// Each feature's name as the page shows it.
pub const NAMES: [&str; F] = [
    "RS rating",
    "Relative volume",
    "Pocket pivot today",
    "Pocket pivots (20 days)",
    "Base tightness",
    "From 52-week high",
    "Vs 50-day average",
    "Vs 200-day average",
    "50-day slope",
    "Sales growth",
    "Profit growth",
    "Industry strength",
    "Market uptrend odds",
    "Market state",
    "Volatility percentile",
    "Gap",
    "Screens it is on",
    "Daily range (ATR %)",
    "Screen's record",
];

/// A pocket pivot at `j`: an up close on more volume than every down day of the 10 sessions before.
pub fn pocket_pivot(b: &[DayBar], j: usize) -> bool {
    if j < 11 || j >= b.len() || b[j].close <= b[j - 1].close {
        return false;
    }
    let most_down = (j - 10..j).filter(|&k| b[k].close < b[k - 1].close).map(|k| b[k].volume).fold(0.0, f64::max);
    b[j].volume > most_down
}

fn sma(b: &[DayBar], end: usize, n: usize) -> Option<f64> {
    (end + 1 >= n).then(|| b[end + 1 - n..=end].iter().map(|x| x.close).sum::<f64>() / n as f64)
}

fn pct(a: f64, b: f64) -> f32 {
    if b > 0.0 && a.is_finite() { ((a / b - 1.0) * 100.0) as f32 } else { f32::NAN }
}

/// A day's variance from its bar: Garman–Klass plus the overnight gap squared.
fn day_var(b: &[DayBar], j: usize) -> Option<f64> {
    let d = b[j];
    let gk = garman_klass(d.open, d.high, d.low, d.close)?;
    let on = if j > 0 && b[j - 1].close > 0.0 && d.open > 0.0 { (d.open / b[j - 1].close).ln().powi(2) } else { 0.0 };
    Some(gk + on)
}

/// The HAR blend at each bar (none until 22 days of variances).
pub fn har_blend(b: &[DayBar]) -> Vec<Option<f64>> {
    let v: Vec<Option<f64>> = (0..b.len()).map(|j| day_var(b, j)).collect();
    (0..b.len())
        .map(|j| {
            if j + 1 < 22 {
                return None;
            }
            let w: Vec<f64> = v[j + 1 - 22..=j].iter().flatten().copied().collect();
            if w.len() < 18 {
                return None;
            }
            let d = v[j]?;
            let m5: Vec<f64> = v[j + 1 - 5..=j].iter().flatten().copied().collect();
            let m5 = m5.iter().sum::<f64>() / m5.len().max(1) as f64;
            let m22 = w.iter().sum::<f64>() / w.len() as f64;
            Some((d + m5 + m22) / 3.0)
        })
        .collect()
}

/// The figures that come from the stock's own bars, at the close of `b[i]`;
/// `blend` is [`har_blend`] of the same bars, `atr` ATR(14) at the close.
/// The rest (RS, growth, group, regime, screens, record) are NaN here.
pub fn bar_features(b: &[DayBar], blend: &[Option<f64>], i: usize, atr: Option<f64>) -> [f32; F] {
    let mut x = [f32::NAN; F];
    let d = b[i];
    if i >= 50 {
        let avg = b[i - 50..i].iter().map(|x| x.volume).sum::<f64>() / 50.0;
        if avg > 0.0 {
            x[RVOL] = (d.volume / avg) as f32;
        }
    }
    if i >= 11 {
        x[PP_TODAY] = if pocket_pivot(b, i) { 1.0 } else { 0.0 };
    }
    if i >= 30 {
        x[PP_20] = (i + 1 - 20..=i).filter(|&j| pocket_pivot(b, j)).count() as f32;
    }
    if let Some(a) = atr.filter(|a| *a > 0.0) {
        if i >= 9 {
            let w = &b[i - 9..=i];
            let range = w.iter().map(|x| x.high).fold(f64::MIN, f64::max) - w.iter().map(|x| x.low).fold(f64::MAX, f64::min);
            x[TIGHT] = (range / a) as f32;
        }
        if d.close > 0.0 {
            x[ATR_PCT] = (a / d.close * 100.0) as f32;
        }
    }
    if i + 1 >= 120 {
        let high = b[(i + 1).saturating_sub(252)..=i].iter().map(|x| x.high).fold(f64::MIN, f64::max);
        x[FROM_HIGH] = pct(d.close, high);
    }
    if let Some(m) = sma(b, i, 50) {
        x[VS50] = pct(d.close, m);
        if i >= 10
            && let Some(before) = sma(b, i - 10, 50)
        {
            x[SLOPE50] = pct(m, before);
        }
    }
    if let Some(m) = sma(b, i, 200) {
        x[VS200] = pct(d.close, m);
    }
    if i >= 1 {
        x[GAP] = pct(d.open, b[i - 1].close);
    }
    if let Some(now) = blend.get(i).copied().flatten() {
        let year: Vec<f64> = blend[(i + 1).saturating_sub(252)..=i].iter().flatten().copied().collect();
        if year.len() >= 120 {
            let below = year.iter().filter(|v| **v < now).count();
            x[VOL_PCT] = (below as f64 * 100.0 / (year.len() - 1) as f64) as f32;
        }
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(n: usize) -> Vec<DayBar> {
        (0..n)
            .map(|i| {
                let c = 100.0 + (i as f64 * 0.7).sin() * 3.0 + i as f64 * 0.1;
                let v = 1e5 * (1.0 + ((i * 37) % 11) as f64 / 10.0);
                DayBar { day: i as i64, open: c - 0.3, high: c + 1.0, low: c - 1.2, close: c, volume: v }
            })
            .collect()
    }

    #[test]
    fn a_pocket_pivot_by_hand() {
        // Ten sessions: a down day on 500k is the largest down volume; today's up close on 600k beats it.
        let mut b: Vec<DayBar> = (0..12).map(|i| DayBar { day: i, open: 100.0, high: 101.0, low: 99.0, close: 100.0 + i as f64 * 0.1, volume: 100_000.0 }).collect();
        b[5].close = 99.0;
        b[5].volume = 500_000.0;
        b[11].volume = 600_000.0;
        assert!(pocket_pivot(&b, 11));
        b[11].volume = 400_000.0;
        assert!(!pocket_pivot(&b, 11), "under the largest down day's volume");
        b[11].volume = 600_000.0;
        b[11].close = b[10].close - 0.01;
        assert!(!pocket_pivot(&b, 11), "a down close is never one");
    }

    #[test]
    fn figures_read_nothing_after_the_day() {
        let b = mk(400);
        let i = 330;
        let atr = Some(2.0);
        let x = bar_features(&b, &har_blend(&b), i, atr);
        let mut later = b.clone();
        for d in later.iter_mut().skip(i + 1) {
            d.close *= 3.0;
            d.high *= 3.5;
            d.low *= 0.2;
            d.volume *= 50.0;
            d.open *= 0.1;
        }
        let y = bar_features(&later, &har_blend(&later), i, atr);
        for f in 0..F {
            assert!(x[f].to_bits() == y[f].to_bits(), "{} moved: {} → {}", NAMES[f], x[f], y[f]);
        }
        // And on the shortened history: the same.
        let z = bar_features(&b[..=i], &har_blend(&b[..=i]), i, atr);
        for f in 0..F {
            assert!(x[f].to_bits() == z[f].to_bits(), "{}", NAMES[f]);
        }
        assert!(x[RVOL].is_finite() && x[TIGHT].is_finite() && x[VOL_PCT].is_finite() && x[VS200].is_finite());
        assert!(x[RS].is_nan() && x[SCREEN_REC].is_nan(), "filled in by the dataset");
    }

    #[test]
    fn short_histories_leave_gaps_not_guesses() {
        let b = mk(60);
        let x = bar_features(&b, &har_blend(&b), 59, Some(1.5));
        assert!(x[VS200].is_nan() && x[FROM_HIGH].is_nan() && x[VOL_PCT].is_nan());
        assert!(x[VS50].is_finite() && x[RVOL].is_finite());
        let tight = bar_features(&b, &har_blend(&b), 59, Some(2.2))[TIGHT];
        assert!(tight > 0.0);
    }
}
