//! Where axis labels go.

use tradoor_core::time::{civil, DAY};

use crate::scale::{PriceScale, ScaleMode};

pub fn nice_step(raw: f64) -> f64 {
    if !(raw.is_finite() && raw > 0.0) {
        return 1.0;
    }
    let pow = 10f64.powi(raw.log10().floor() as i32);
    [1.0, 2.0, 2.5, 5.0, 10.0].into_iter().map(|m| m * pow).find(|s| *s >= raw * (1.0 - 1e-9)).unwrap_or(10.0 * pow)
}

/// The round step nearest `raw`, by ratio: 1, 2, 2.5 or 5 times a power of ten,
/// and a whole number of `unit`s where one is given (a price's tick: no 2.5 paise
/// on a stock quoted to the paisa). A step is never under `unit`.
pub fn nearest_step(raw: f64, unit: f64) -> f64 {
    let unit = if unit.is_finite() && unit > 0.0 { unit } else { 0.0 };
    if !(raw.is_finite() && raw > 0.0) {
        return if unit > 0.0 { unit } else { 1.0 };
    }
    let pow = 10f64.powi(raw.log10().floor() as i32);
    let whole = |s: f64| unit == 0.0 || (s >= unit * (1.0 - 1e-9) && ((s / unit).round() * unit - s).abs() <= s * 1e-6);
    [pow / 10.0, pow, pow * 10.0]
        .into_iter()
        .flat_map(|p| [1.0, 2.0, 2.5, 5.0].map(|m| m * p))
        .filter(|s| whole(*s))
        .min_by(|a, b| (a / raw).ln().abs().total_cmp(&(b / raw).ln().abs()))
        .unwrap_or(if unit > 0.0 { unit.max(nice_step(raw)) } else { nice_step(raw) })
}

/// Multiples of a round step from `lo` to `hi`, the step the one that puts them
/// nearest `gap` pixels apart at `px` pixels a unit: never closer than 0.7 of it.
pub fn linear_ticks(lo: f64, hi: f64, px: f64, gap: f64, unit: f64) -> Vec<f64> {
    let mut out = Vec::new();
    if !(lo.is_finite() && hi.is_finite() && px.is_finite() && px > 0.0 && hi >= lo) {
        return out;
    }
    let mut step = nearest_step(gap / px, unit);
    while step * px < gap * 0.7 {
        step = nearest_step(step * 1.5, unit).max(step * 2.0);
    }
    let mut k = (lo / step - 1e-9).ceil();
    while out.len() < 128 {
        let v = k * step;
        if v > hi + step * 1e-9 {
            break;
        }
        out.push(if v.abs() < step * 1e-9 { 0.0 } else { v });
        k += 1.0;
    }
    out
}

/// Round prices from `lo` to `hi` on a log axis, `px` pixels to a unit of the natural
/// log, about `gap` pixels apart however far the axis runs. Over a narrow range the
/// step grows with the price (1,150 1,200 1,250 … then 1,300 1,400 past where 50 has
/// grown too close); over a wide one, where a label's gap at least doubles the price,
/// powers of ten come first, then fives, then twos, each where it clears the rest.
pub fn log_ticks(lo: f64, hi: f64, px: f64, gap: f64, unit: f64) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    if !(lo.is_finite() && hi.is_finite() && px.is_finite() && px > 0.0 && lo > 0.0 && hi >= lo) {
        return out;
    }
    let least = gap * 0.7;
    let apart = |a: f64, b: f64| (b / a).ln().abs() * px >= least;
    let grow = (gap / px).exp() - 1.0;
    if grow >= 0.3 {
        // Rounder figures first, each where it clears those placed.
        let (from, to) = (lo.log10().floor() as i32, hi.log10().ceil() as i32);
        for m in [1.0, 5.0, 2.0, 3.0, 1.5, 4.0, 2.5, 6.0, 7.0, 8.0, 9.0] {
            for e in from..=to {
                let v = m * 10f64.powi(e);
                let whole = unit == 0.0 || (v >= unit * (1.0 - 1e-9) && ((v / unit).round() * unit - v).abs() <= v * 1e-6);
                if v < lo || v > hi || !whole || out.len() >= 128 {
                    continue;
                }
                let at = out.partition_point(|t| *t < v);
                if out.get(at).is_none_or(|n| apart(v, *n)) && (at == 0 || apart(out[at - 1], v)) {
                    out.insert(at, v);
                }
            }
        }
        return out;
    }
    // A step for the price it starts from, kept until a multiple of the next one comes:
    // 1,275 then 1,350 read as a slip where 1,300 then 1,350 do not.
    let mut step = nearest_step(lo * grow, unit);
    let mut v = (lo / step - 1e-9).ceil() * step;
    while v <= hi * (1.0 + 1e-12) && out.len() < 128 {
        out.push(v);
        let wanted = nearest_step(v * grow, unit);
        let on_grid = ((v / wanted).round() * wanted - v).abs() <= wanted * 1e-6;
        if on_grid || !apart(v, v + step) {
            step = wanted;
        }
        let mut k = (v / step + 1e-6).floor() + 1.0;
        while !apart(v, k * step) {
            k += 1.0;
        }
        v = k * step;
    }
    out
}

/// Round numbers spaced about `gap` pixels apart over the scale's height: evenly in
/// price on a regular axis, evenly in log space on a logarithmic one. Each is a
/// whole number of `unit`s (0: any).
pub fn price_ticks(scale: &PriceScale, gap: f64, unit: f64) -> Vec<f64> {
    let (p_top, p_bottom) = (scale.price(scale.top), scale.price(scale.top + scale.height));
    let (lo, hi) = (p_bottom.min(p_top), p_bottom.max(p_top));
    let tall = scale.height.abs();
    match scale.mode {
        ScaleMode::Normal => linear_ticks(lo, hi, tall / (hi - lo).max(f64::MIN_POSITIVE), gap, unit),
        ScaleMode::Log => {
            let (lo, hi) = (lo.max(1e-12), hi.max(1e-12));
            log_ticks(lo, hi, tall / (hi / lo).ln().max(f64::MIN_POSITIVE), gap, unit)
        }
    }
}

/// Decimals a tick step needs to be told apart from its neighbours: 0.025 needs three.
pub fn step_decimals(ticks: &[f64]) -> usize {
    let step = ticks.windows(2).map(|w| (w[1] - w[0]).abs()).fold(f64::INFINITY, f64::min);
    if !step.is_finite() || step <= 0.0 {
        return 2;
    }
    (0..8).find(|d| {
        let scaled = step * 10f64.powi(*d as i32);
        scaled >= 1.0 - 1e-6 && (scaled - scaled.round()).abs() < 1e-6 * scaled.max(1.0)
    }).unwrap_or(8)
}

/// How significant a bar boundary is: a new year outranks a new month, and so on
/// down to seconds. Labels are placed most significant first.
pub fn boundary_weight(prev: Option<i64>, t: i64) -> u8 {
    let Some(prev) = prev else { return 9 };
    let (a, b) = (civil(prev), civil(t));
    if a.year != b.year {
        9
    } else if a.month0 != b.month0 {
        8
    } else if a.day != b.day {
        7
    } else if a.hour != b.hour {
        if b.hour % 6 == 0 { 6 } else { 5 }
    } else if a.minute != b.minute {
        if b.minute % 30 == 0 {
            4
        } else if b.minute % 15 == 0 {
            3
        } else {
            2
        }
    } else if b.second % 15 == 0 {
        1
    } else {
        0
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

pub fn tick_label(t: i64, weight: u8) -> String {
    let c = civil(t);
    match weight {
        9 => format!("{}", c.year),
        8 => MONTHS[c.month0 as usize].to_string(),
        7 => format!("{}", c.day),
        2.. => format!("{:02}:{:02}", c.hour, c.minute),
        _ => format!("{:02}:{:02}:{:02}", c.hour, c.minute, c.second),
    }
}

/// The crosshair's time: minutes on intraday bars, seconds on shorter ones, the date otherwise.
pub fn crosshair_label(t: i64, bar_ms: Option<i64>, monthly: bool) -> String {
    let c = civil(t);
    let yy = c.year.rem_euclid(100);
    if monthly {
        return format!("{} '{yy:02}", MONTHS[c.month0 as usize]);
    }
    let day = format!("{} {:02} {} '{yy:02}", DAYS[tradoor_core::time::weekday(t) as usize], c.day, MONTHS[c.month0 as usize]);
    match bar_ms {
        Some(ms) if ms < 60_000 => format!("{day} {:02}:{:02}:{:02}", c.hour, c.minute, c.second),
        Some(ms) if ms < DAY => format!("{day} {:02}:{:02}", c.hour, c.minute),
        _ => day,
    }
}

/// Pick labels most significant first, never closer than `gap` pixels.
pub fn pick_time_labels(candidates: &[(u8, f32, i64)], gap: f32) -> Vec<(f32, String)> {
    let mut taken: Vec<f32> = Vec::new();
    let mut out = Vec::new();
    // Candidates stand in order along the axis, so taking each weight in turn
    // needs no sort, and there are only a few weights.
    let heaviest = candidates.iter().map(|c| c.0).max().unwrap_or(0);
    for &(weight, x, t) in (0..=heaviest).rev().flat_map(|w| candidates.iter().filter(move |c| c.0 == w)) {
        let pos = taken.partition_point(|v| *v < x);
        let clear = taken.get(pos).is_none_or(|n| n - x >= gap) && (pos == 0 || x - taken[pos - 1] >= gap);
        if clear {
            taken.insert(pos, x);
            out.push((x, tick_label(t, weight)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tradoor_core::time::parse_iso;

    #[test]
    fn steps_are_round() {
        assert_eq!(nice_step(3.2), 5.0);
        assert_eq!(nice_step(0.00018), 0.0002);
        assert_eq!(nice_step(21.0), 25.0);
    }

    /// Pixel gaps between neighbouring ticks on a scale.
    fn gaps(s: &PriceScale, ticks: &[f64]) -> Vec<f64> {
        ticks.windows(2).map(|w| (s.y(w[0]) - s.y(w[1])).abs()).collect()
    }

    fn scale(mode: ScaleMode, height: f64, lo: f64, hi: f64) -> PriceScale {
        let mut s = PriceScale::new(mode, 0.0, height, (0.0, 0.0));
        s.fit(lo, hi);
        s
    }

    /// Every step a round one: 1, 2, 2.5 or 5 times a power of ten.
    fn round(step: f64) -> bool {
        let m = step / 10f64.powi(step.log10().floor() as i32);
        [1.0, 2.0, 2.5, 5.0, 10.0].iter().any(|r| (m - r).abs() < 1e-6)
    }

    #[test]
    fn ticks_cover_the_visible_range() {
        let s = scale(ScaleMode::Normal, 400.0, 64_010.0, 64_950.0);
        let ticks = price_ticks(&s, 50.0, 0.0);
        assert!(ticks.len() >= 6 && ticks.len() <= 12, "{ticks:?}");
        assert!(ticks.windows(2).all(|w| w[1] > w[0]));
        let l = scale(ScaleMode::Log, 400.0, 1.0, 100_000.0);
        assert!(price_ticks(&l, 50.0, 0.0).len() >= 5);
        assert_eq!(step_decimals(&[0.001, 0.002]), 3);
        assert_eq!(step_decimals(&[1.0, 1.025]), 3);
        assert_eq!(step_decimals(&[1200.0, 1250.0]), 0);
    }

    #[test]
    fn nearest_steps_are_round_and_whole_ticks() {
        assert_eq!(nearest_step(43.0, 0.0), 50.0);
        assert_eq!(nearest_step(29.6, 0.0), 25.0);
        assert_eq!(nearest_step(0.0031, 0.0), 0.0025);
        // A stock quoted to the paisa takes no 0.025 step, nor anything under a paisa.
        assert_eq!(nearest_step(0.026, 0.01), 0.02);
        assert_eq!(nearest_step(0.003, 0.01), 0.01);
        assert_eq!(nearest_step(140.0, 0.01), 100.0);
    }

    /// The owner's RELIANCE chart: ₹1,105 to ₹1,465 down a price pane 375 pixels tall, where
    /// three labels stood 100 rupees (some 105 pixels) apart.
    #[test]
    fn reliance_reads_every_fifty_rupees_both_ways() {
        for mode in [ScaleMode::Normal, ScaleMode::Log] {
            let s = scale(mode, 375.0, 1_105.0, 1_465.0);
            let ticks = price_ticks(&s, 50.0, 0.05);
            assert_eq!(ticks, [1_150.0, 1_200.0, 1_250.0, 1_300.0, 1_350.0, 1_400.0, 1_450.0], "{mode:?}");
            assert!(gaps(&s, &ticks).iter().all(|g| (35.0..=75.0).contains(g)), "{mode:?} {:?}", gaps(&s, &ticks));
        }
    }

    #[test]
    fn labels_stand_forty_to_seventy_pixels_apart_at_any_height_and_range() {
        let ranges = [(3.12, 3.61, 0.01), (1_150.0, 1_420.0, 0.05), (108_000.0, 131_500.0, 0.05), (24_310.0, 25_020.0, 0.05), (0.000_041, 0.000_057, 0.0), (61_250.0, 67_900.0, 0.1), (-3.2, 4.7, 0.0), (0.0, 100.0, 0.0)];
        for (lo, hi, unit) in ranges {
            for height in [120.0, 260.0, 400.0, 720.0, 1_100.0] {
                for mode in [ScaleMode::Normal, ScaleMode::Log] {
                    if mode == ScaleMode::Log && lo <= 0.0 {
                        continue;
                    }
                    let s = scale(mode, height, lo, hi);
                    let ticks = price_ticks(&s, 50.0, unit);
                    let g = gaps(&s, &ticks);
                    assert!(ticks.len() >= 2, "{mode:?} {lo}..{hi} at {height}px: {ticks:?}");
                    assert!(g.iter().all(|g| *g >= 35.0), "{mode:?} {lo}..{hi} at {height}px too close: {ticks:?} {g:?}");
                    // Labels as dense as a round step allows: a gap past twice the aim leaves room for one more.
                    assert!(g.iter().all(|g| *g <= 110.0), "{mode:?} {lo}..{hi} at {height}px too far apart: {ticks:?} {g:?}");
                    let mean = g.iter().sum::<f64>() / g.len() as f64;
                    assert!((35.0..=75.0).contains(&mean), "{mode:?} {lo}..{hi} at {height}px: mean {mean} {ticks:?}");
                    for w in ticks.windows(2) {
                        assert!(round(w[1] - w[0]) || mode == ScaleMode::Log, "{mode:?} {w:?}");
                    }
                    if unit > 0.0 {
                        assert!(ticks.iter().all(|t| ((t / unit).round() * unit - t).abs() < unit * 1e-6), "{ticks:?} not in whole ticks of {unit}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_log_axis_over_decades_writes_powers_of_ten_first() {
        let s = scale(ScaleMode::Log, 400.0, 1.0, 100_000.0);
        let ticks = price_ticks(&s, 50.0, 0.0);
        assert!([1.0, 10.0, 100.0, 1_000.0, 10_000.0, 100_000.0].iter().all(|v| ticks.contains(v)), "{ticks:?}");
        assert!(gaps(&s, &ticks).iter().all(|g| *g >= 35.0), "{ticks:?}");
        // Squeezed, the decades alone.
        let s = scale(ScaleMode::Log, 200.0, 1.0, 100_000.0);
        assert_eq!(price_ticks(&s, 50.0, 0.0), [1.0, 10.0, 100.0, 1_000.0, 10_000.0, 100_000.0]);
        let s = scale(ScaleMode::Log, 800.0, 1.0, 1_000.0);
        let ticks = price_ticks(&s, 50.0, 0.0);
        assert!([1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0].iter().all(|v| ticks.contains(v)), "{ticks:?}");
        assert!(gaps(&s, &ticks).iter().all(|g| *g >= 35.0), "{ticks:?}");
        // Bitcoin from 2015 to now: between the decades, fives and twos where they fit.
        let s = scale(ScaleMode::Log, 600.0, 180.0, 126_000.0);
        let ticks = price_ticks(&s, 50.0, 0.0);
        assert!(ticks.contains(&1_000.0) && ticks.contains(&10_000.0) && ticks.contains(&100_000.0), "{ticks:?}");
        assert!(ticks.len() >= 7, "{ticks:?}");
    }

    #[test]
    fn a_denser_aim_writes_more_labels() {
        let s = scale(ScaleMode::Normal, 400.0, 1_150.0, 1_420.0);
        let (dense, sparse) = (price_ticks(&s, 30.0, 0.05), price_ticks(&s, 90.0, 0.05));
        assert!(dense.len() > price_ticks(&s, 50.0, 0.05).len() && sparse.len() < price_ticks(&s, 50.0, 0.05).len(), "{dense:?} {sparse:?}");
    }

    #[test]
    fn boundaries_rank_and_labels_space_out() {
        let t = |s| parse_iso(s).unwrap();
        assert_eq!(boundary_weight(Some(t("2025-12-31T23:00Z")), t("2026-01-01")), 9);
        assert_eq!(boundary_weight(Some(t("2026-08-31T23:00Z")), t("2026-09-01")), 8);
        assert_eq!(boundary_weight(Some(t("2026-09-01T11:00Z")), t("2026-09-01T12:00Z")), 6);
        assert_eq!(boundary_weight(Some(t("2026-09-01T12:00Z")), t("2026-09-01T12:00Z") + 15_000), 1);
        assert_eq!(boundary_weight(Some(t("2026-09-01T12:00Z")), t("2026-09-01T12:00Z") + 5_000), 0);
        assert_eq!(tick_label(t("2026-09-01"), 8), "Sep");
        assert_eq!(tick_label(t("2026-09-01T12:00Z") + 15_000, 1), "12:00:15");
        let picked = pick_time_labels(&[(7, 100.0, t("2026-09-02")), (8, 120.0, t("2026-09-01")), (5, 200.0, t("2026-09-01T13:00Z"))], 60.0);
        assert_eq!(picked.iter().map(|p| p.1.as_str()).collect::<Vec<_>>(), ["Sep", "13:00"]);
        assert_eq!(crosshair_label(t("2026-09-14T13:05Z"), Some(60_000), false), "Mon 14 Sep '26 13:05");
        assert_eq!(crosshair_label(t("2026-09-14T13:05Z") + 7_000, Some(1_000), false), "Mon 14 Sep '26 13:05:07");
    }
}
