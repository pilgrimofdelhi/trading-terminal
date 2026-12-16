//! A scale-in ladder (docs/design/entries.md): N limit buys spread evenly
//! between two prices (the shares split equally or weighted toward the
//! better, lower, prices), or N buys a fixed gap apart going down from a
//! start price; each rung with its own stop and optional target, figured from
//! its own buy ([`exits`]). Pure: the server places the rungs, the web's
//! `lib/ladder.ts` shows the same numbers before anything is sent.

use serde::{Deserialize, Serialize};

use crate::price::{ceil_tick, floor_tick};

/// The fewest and the most rungs a ladder has.
pub const MIN_RUNGS: u32 = 2;
pub const MAX_RUNGS: u32 = 20;

/// The highest price an order or a rung may name (₹10,00,000): far above any
/// NSE share, low enough that no sum or tick count from it overflows.
pub const MAX_PRICE: f64 = 1_000_000.0;
/// The most shares an order (every rung together) or a rung may have.
pub const MAX_QTY: u32 = 1_000_000;

/// `price` is a price an order may name: finite, above zero, at most [`MAX_PRICE`].
pub fn price_ok(price: f64) -> bool {
    price.is_finite() && price > 0.0 && price <= MAX_PRICE
}

/// The plain-English refusal of a price over [`MAX_PRICE`].
pub fn price_too_high() -> String {
    "Prices must be at most ₹10,00,000".to_string()
}

/// The plain-English refusal of too many shares.
pub fn qty_too_high() -> String {
    format!("At most {MAX_QTY} shares an order")
}

/// The sum of `qtys`, or the refusal when it passes [`MAX_QTY`] (no overflow, whatever is sent).
pub fn total_qty(qtys: &[u32]) -> Result<u32, String> {
    let total: u64 = qtys.iter().map(|&q| u64::from(q)).sum();
    u32::try_from(total).ok().filter(|&t| t <= MAX_QTY).ok_or_else(qty_too_high)
}

/// How the shares are split over the rungs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Distribution {
    /// The same number of shares at every rung.
    #[default]
    Equal,
    /// More shares at the better prices: the k-th rung from the top weighs k.
    Weighted,
}

/// One limit buy of a ladder.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rung {
    pub price: f64,
    pub qty: u32,
}

/// The rungs, top (nearest a falling price) first.
#[derive(Clone, Debug, PartialEq)]
pub struct Ladder {
    pub rungs: Vec<Rung>,
    /// The average price if every rung fills.
    pub avg: f64,
    pub warnings: Vec<String>,
}

impl Ladder {
    pub fn qty(&self) -> u32 {
        self.rungs.iter().fold(0u32, |a, r| a.saturating_add(r.qty))
    }

    pub fn top(&self) -> f64 {
        self.rungs.first().map_or(0.0, |r| r.price)
    }

    pub fn bottom(&self) -> f64 {
        self.rungs.last().map_or(0.0, |r| r.price)
    }

    /// Rupees lost at `stop` if every rung fills: Σ (price − stop) × qty.
    pub fn risk(&self, stop: f64) -> f64 {
        self.rungs
            .iter()
            .map(|r| (r.price - stop) * r.qty as f64)
            .sum()
    }
}

/// The nearest tick to `x`.
fn round_tick(x: f64, tick: f64) -> f64 {
    if tick <= 0.0 {
        return x;
    }
    ((x / tick).round() * tick * 1e6).round() / 1e6
}

/// What a gap or a rung's offset is measured in: a percent of the price, or rupees.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Unit {
    #[default]
    Pct,
    Rs,
}

/// `count` buys going down from `start`, `gap` apart: rung i (0 the top) at
/// `start × (1 − i × gap / 100)` for a percent gap, `start − i × gap` for
/// rupees, each on the nearest tick. Rungs the tick puts on the same price
/// as the one above are merged, with a warning; fewer than two left is an
/// error. Top first.
pub fn gap_prices(start: f64, gap: f64, unit: Unit, count: u32, tick: f64) -> Result<(Vec<f64>, Vec<String>), String> {
    if !(start.is_finite() && start > 0.0) {
        return Err("A ladder needs its start price".into());
    }
    if start > MAX_PRICE {
        return Err(price_too_high());
    }
    if !(MIN_RUNGS..=MAX_RUNGS).contains(&count) {
        return Err(format!("A ladder has {MIN_RUNGS} to {MAX_RUNGS} rungs"));
    }
    if !(gap.is_finite() && gap > 0.0) {
        return Err("The gap between rungs must be above zero".into());
    }
    let mut prices: Vec<f64> = Vec::with_capacity(count as usize);
    for i in 0..count {
        let raw = match unit {
            Unit::Pct => start * (1.0 - (i as f64) * gap / 100.0),
            Unit::Rs => start - (i as f64) * gap,
        };
        let p = round_tick(raw, tick);
        if p <= 0.0 || p.is_nan() {
            return Err("The gap is too wide: the lowest rung would be at or under zero".into());
        }
        if prices.last().is_none_or(|&q| (q - p).abs() > 1e-9) {
            prices.push(p);
        }
    }
    let mut warnings = Vec::new();
    let n = prices.len() as u32;
    if n < MIN_RUNGS {
        return Err("The gap is under a tick: every rung is the same price".into());
    }
    if n < count {
        warnings.push(format!("Rungs closer than a tick merged: {n} rungs"));
    }
    Ok((prices, warnings))
}

/// The rungs as given (each price and shares), top first: whole lots, at
/// least one lot each, prices on the tick and all different.
pub fn from_levels(levels: &[Rung], lot: u32, tick: f64) -> Result<Ladder, String> {
    let lot = lot.max(1);
    if !(MIN_RUNGS as usize..=MAX_RUNGS as usize).contains(&levels.len()) {
        return Err(format!("A ladder has {MIN_RUNGS} to {MAX_RUNGS} rungs"));
    }
    let mut rungs: Vec<Rung> = Vec::with_capacity(levels.len());
    for r in levels {
        if !(r.price.is_finite() && r.price > 0.0) {
            return Err("Every rung needs a price".into());
        }
        if r.price > MAX_PRICE {
            return Err(price_too_high());
        }
        if r.qty == 0 || !r.qty.is_multiple_of(lot) {
            return Err(format!("Every rung needs whole lots of {lot}"));
        }
        rungs.push(Rung { price: round_tick(r.price, tick), qty: r.qty });
    }
    rungs.sort_by(|a, b| b.price.partial_cmp(&a.price).unwrap_or(std::cmp::Ordering::Equal));
    if rungs.windows(2).any(|w| (w[0].price - w[1].price).abs() < 1e-9) {
        return Err("Two rungs are at the same price".into());
    }
    let q = total_qty(&rungs.iter().map(|r| r.qty).collect::<Vec<_>>())?;
    let avg = rungs.iter().map(|r| r.price * r.qty as f64).sum::<f64>() / q as f64;
    Ok(Ladder { rungs, avg, warnings: Vec::new() })
}

/// `qty` shares (whole lots) over `n` rungs, the same at each: one lot each,
/// the rest by the largest remainders, the lower price first. Too few lots is an error.
pub fn equal_qtys(n: u32, qty: u32, lot: u32) -> Result<Vec<u32>, String> {
    let lot = lot.max(1);
    if !qty.is_multiple_of(lot) {
        return Err(format!("The quantity must be whole lots of {lot}"));
    }
    let lots = qty / lot;
    if lots < n {
        return Err(format!("{n} rungs need at least {n} lots ({} shares)", n * lot));
    }
    let (each, extra) = (lots / n, lots % n);
    // The remainder to the lower (better) prices.
    Ok((0..n).map(|i| (each + u32::from(i >= n - extra)) * lot).collect())
}

/// How each rung's stop or target is set: a percent or rupees from the rung's own buy, or one price for every rung.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LevelMode {
    Pct,
    Rs,
    Same,
}

/// A rung's stop (below its buy) or target (above it): `value` percent or
/// rupees from the rung's own limit price, or the price `value` for all.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RungLevel {
    pub mode: LevelMode,
    pub value: f64,
}

/// A rung's stop: `floor_tick(price × (1 − x/100))`, `floor_tick(price − x)`, or the one price, on the tick down.
pub fn rung_stop(price: f64, l: RungLevel, tick: f64) -> f64 {
    match l.mode {
        LevelMode::Pct => floor_tick(price * (1.0 - l.value / 100.0), tick),
        LevelMode::Rs => floor_tick(price - l.value, tick),
        LevelMode::Same => floor_tick(l.value, tick),
    }
}

/// A rung's target: `ceil_tick(price × (1 + y/100))`, `ceil_tick(price + y)`, or the one price, on the tick up.
pub fn rung_target(price: f64, l: RungLevel, tick: f64) -> f64 {
    match l.mode {
        LevelMode::Pct => ceil_tick(price * (1.0 + l.value / 100.0), tick),
        LevelMode::Rs => ceil_tick(price + l.value, tick),
        LevelMode::Same => ceil_tick(l.value, tick),
    }
}

/// One rung's stop and target.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RungExit {
    pub stop: f64,
    pub target: Option<f64>,
}

/// Each rung's own stop and optional target, from its limit price (fixed at
/// placing: what the preview shows is what is placed). Every stop above zero
/// and below its rung's buy; every target above it.
pub fn exits(l: &Ladder, stop: RungLevel, target: Option<RungLevel>, tick: f64) -> Result<Vec<RungExit>, String> {
    if !(stop.value.is_finite() && stop.value > 0.0) || (stop.mode == LevelMode::Pct && stop.value >= 100.0) {
        return Err("The stop must be above zero (a percent under 100)".into());
    }
    if let Some(t) = target
        && !(t.value.is_finite() && t.value > 0.0)
    {
        return Err("The target must be above zero".into());
    }
    l.rungs
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let s = rung_stop(r.price, stop, tick);
            if s <= 0.0 || s.is_nan() {
                return Err("A rung's stop must be above zero".to_string());
            }
            if s >= r.price - 1e-9 {
                return Err(format!("Rung {}'s stop ({s:.2}) must be below its buy ({:.2})", i + 1, r.price));
            }
            let t = target.map(|t| rung_target(r.price, t, tick));
            if let Some(t) = t
                && t <= r.price + 1e-9
            {
                return Err(format!("Rung {}'s target ({t:.2}) must be above its buy ({:.2})", i + 1, r.price));
            }
            Ok(RungExit { stop: s, target: t })
        })
        .collect()
}

/// A rung at or above the last price buys now, at about the last price, not
/// at its limit: its stop must be below the last price too, or the rung is
/// stopped out as it fills. Rungs below the last price wait for their limit.
pub fn check_marketable(l: &Ladder, exits: &[RungExit], last: f64) -> Result<(), String> {
    for (i, (r, e)) in l.rungs.iter().zip(exits).enumerate() {
        if r.price >= last - 1e-9 && e.stop >= last - 1e-9 {
            return Err(format!("Rung {} ({:.2}) is at or above the last price ({last:.2}), so it buys now at about {last:.2}: its stop ({:.2}) must be below that", i + 1, r.price, e.stop));
        }
    }
    Ok(())
}

/// Rupees lost if every rung fills and every rung's own stop is hit: Σ qty × (buy − stop).
pub fn risk_each(l: &Ladder, exits: &[RungExit]) -> f64 {
    l.rungs.iter().zip(exits).map(|(r, e)| (r.price - e.stop) * r.qty as f64).sum()
}

/// `qty` shares (whole lots of `lot`) in `rungs` limit buys from `a` to `b`
/// (either way round), evenly spaced on the tick. Every rung gets at least one
/// lot; with too few lots, or the prices too close for that many ticks, the
/// rungs are fewer (re-spaced) and a warning says so.
pub fn ladder(
    a: f64,
    b: f64,
    rungs: u32,
    qty: u32,
    dist: Distribution,
    lot: u32,
    tick: f64,
) -> Result<Ladder, String> {
    if !(a.is_finite() && b.is_finite() && a > 0.0 && b > 0.0) {
        return Err("A ladder needs two prices".into());
    }
    if a > MAX_PRICE || b > MAX_PRICE {
        return Err(price_too_high());
    }
    if qty > MAX_QTY {
        return Err(qty_too_high());
    }
    if !(MIN_RUNGS..=MAX_RUNGS).contains(&rungs) {
        return Err(format!("A ladder has {MIN_RUNGS} to {MAX_RUNGS} rungs"));
    }
    let lot = lot.max(1);
    let (hi, lo) = (round_tick(a.max(b), tick), round_tick(a.min(b), tick));
    if hi - lo < tick.max(1e-9) - 1e-9 {
        return Err("The ladder's two prices must be at least a tick apart".into());
    }
    if !qty.is_multiple_of(lot) {
        return Err(format!("The quantity must be whole lots of {lot}"));
    }
    let lots = qty / lot;
    if lots < MIN_RUNGS {
        return Err(format!(
            "A ladder needs at least {MIN_RUNGS} lots ({} shares)",
            MIN_RUNGS * lot
        ));
    }
    let mut warnings = Vec::new();
    let mut n = rungs;
    if lots < n {
        warnings.push(format!(
            "Too few shares for {rungs} rungs: {lots} rungs of {lot}"
        ));
        n = lots;
    }
    let fit = if tick > 0.0 {
        (((hi - lo) / tick + 1e-6).floor() as u32).saturating_add(1)
    } else {
        n
    };
    if fit < n {
        warnings.push(format!(
            "The prices are {} ticks apart: {fit} rungs",
            fit - 1
        ));
        n = fit;
    }
    let step = (hi - lo) / (n - 1) as f64;
    let prices: Vec<f64> = (0..n)
        .map(|i| {
            if i + 1 == n {
                lo
            } else {
                round_tick(hi - step * i as f64, tick)
            }
        })
        .collect();
    let weights: Vec<f64> = (0..n)
        .map(|i| {
            if dist == Distribution::Weighted {
                (i + 1) as f64
            } else {
                1.0
            }
        })
        .collect();
    let total_w: f64 = weights.iter().sum();
    // One lot each, the rest by weight: whole lots, the largest remainders first (the better price on a tie).
    let extra = lots - n;
    let exact: Vec<f64> = weights.iter().map(|w| extra as f64 * w / total_w).collect();
    let mut got: Vec<u32> = exact.iter().map(|x| (x + 1e-9).floor() as u32).collect();
    let mut left = extra - got.iter().sum::<u32>();
    let mut order: Vec<usize> = (0..n as usize).collect();
    order.sort_by(|&i, &j| {
        (exact[j] - got[j] as f64)
            .partial_cmp(&(exact[i] - got[i] as f64))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(j.cmp(&i))
    });
    for i in order {
        if left == 0 {
            break;
        }
        got[i] += 1;
        left -= 1;
    }
    let rungs: Vec<Rung> = prices
        .into_iter()
        .zip(got)
        .map(|(price, g)| Rung {
            price,
            qty: (g + 1) * lot,
        })
        .collect();
    let q: u32 = rungs.iter().map(|r| r.qty).sum();
    let avg = rungs.iter().map(|r| r.price * r.qty as f64).sum::<f64>() / q as f64;
    Ok(Ladder {
        rungs,
        avg,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pq(l: &Ladder) -> Vec<(f64, u32)> {
        l.rungs.iter().map(|r| (r.price, r.qty)).collect()
    }

    #[test]
    fn equal_rungs_are_evenly_spaced_with_the_same_shares() {
        let l = ladder(1520.0, 1480.0, 5, 100, Distribution::Equal, 1, 0.05).unwrap();
        assert_eq!(
            pq(&l),
            [
                (1520.0, 20),
                (1510.0, 20),
                (1500.0, 20),
                (1490.0, 20),
                (1480.0, 20)
            ]
        );
        assert!((l.avg - 1500.0).abs() < 1e-9);
        assert!(l.warnings.is_empty());
        assert!((l.risk(1470.0) - 3000.0).abs() < 1e-9);
        // Either way round: the top first.
        assert_eq!(
            pq(&ladder(1480.0, 1520.0, 5, 100, Distribution::Equal, 1, 0.05).unwrap()),
            pq(&l)
        );
    }

    #[test]
    fn the_rounding_goes_to_the_better_prices() {
        let l = ladder(1520.0, 1480.0, 3, 10, Distribution::Equal, 1, 0.05).unwrap();
        assert_eq!(pq(&l), [(1520.0, 3), (1500.0, 3), (1480.0, 4)]);
    }

    #[test]
    fn weighted_puts_more_shares_lower() {
        let l = ladder(110.0, 100.0, 4, 100, Distribution::Weighted, 1, 0.05).unwrap();
        // One each, then 96 by weights 1:2:3:4 → 9.6, 19.2, 28.8, 38.4.
        assert_eq!(
            pq(&l),
            [(110.0, 11), (106.65, 20), (103.35, 30), (100.0, 39)]
        );
        assert!(l.avg < 105.0);
        assert_eq!(l.qty(), 100);
    }

    #[test]
    fn whole_lots_at_least_one_each_and_merged_when_too_few() {
        let l = ladder(200.0, 190.0, 4, 75, Distribution::Equal, 25, 0.05).unwrap();
        assert_eq!(pq(&l), [(200.0, 25), (195.0, 25), (190.0, 25)]);
        assert_eq!(l.warnings, ["Too few shares for 4 rungs: 3 rungs of 25"]);
        assert_eq!(
            ladder(200.0, 190.0, 4, 1, Distribution::Equal, 1, 0.05).unwrap_err(),
            "A ladder needs at least 2 lots (2 shares)"
        );
        assert_eq!(
            ladder(200.0, 190.0, 4, 30, Distribution::Equal, 25, 0.05).unwrap_err(),
            "The quantity must be whole lots of 25"
        );
    }

    #[test]
    fn prices_closer_than_the_rungs_make_fewer() {
        let l = ladder(100.1, 100.0, 5, 10, Distribution::Equal, 1, 0.05).unwrap();
        assert_eq!(pq(&l), [(100.1, 3), (100.05, 3), (100.0, 4)]);
        assert_eq!(l.warnings, ["The prices are 2 ticks apart: 3 rungs"]);
        assert!(ladder(100.0, 100.0, 3, 10, Distribution::Equal, 1, 0.05).is_err());
        assert!(ladder(100.0, 90.0, 21, 100, Distribution::Equal, 1, 0.05).is_err());
        assert!(ladder(100.0, 90.0, 20, 100, Distribution::Equal, 1, 0.05).is_ok());
        assert!(ladder(100.0, 90.0, 1, 100, Distribution::Equal, 1, 0.05).is_err());
    }

    #[test]
    fn a_gap_ladder_goes_down_from_the_start_on_the_tick() {
        // The owner's example: 10 buys 0.1% apart from 1,500.
        let (p, w) = gap_prices(1500.0, 0.1, Unit::Pct, 10, 0.05).unwrap();
        assert_eq!(p, [1500.0, 1498.5, 1497.0, 1495.5, 1494.0, 1492.5, 1491.0, 1489.5, 1488.0, 1486.5]);
        assert!(w.is_empty());
        // Rounded to the nearest tick: 211.35 × 0.9987 = 211.075…
        let (p, _) = gap_prices(211.35, 0.13, Unit::Pct, 4, 0.05).unwrap();
        assert_eq!(p, [211.35, 211.1, 210.8, 210.55]);
        let (p, _) = gap_prices(100.0, 0.5, Unit::Rs, 3, 0.05).unwrap();
        assert_eq!(p, [100.0, 99.5, 99.0]);
        // Twenty rungs now; twenty-one is too many.
        assert_eq!(gap_prices(500.0, 0.05, Unit::Pct, 20, 0.05).unwrap().0.len(), 20);
        assert!(gap_prices(500.0, 0.05, Unit::Pct, 21, 0.05).is_err());
    }

    #[test]
    fn rungs_closer_than_a_tick_merge_with_a_warning() {
        // 0.01% of 100 is a fifth of a tick: 100, 99.99→100, 99.98→100, 99.97→99.95, …
        let (p, w) = gap_prices(100.0, 0.01, Unit::Pct, 10, 0.05).unwrap();
        assert_eq!(p, [100.0, 99.95, 99.9]);
        assert_eq!(w, ["Rungs closer than a tick merged: 3 rungs"]);
        assert_eq!(gap_prices(100.0, 0.01, Unit::Pct, 2, 0.05).unwrap_err(), "The gap is under a tick: every rung is the same price");
        assert!(gap_prices(100.0, 60.0, Unit::Pct, 3, 0.05).is_err());
        assert!(gap_prices(100.0, 0.0, Unit::Pct, 3, 0.05).is_err());
    }

    #[test]
    fn levels_and_equal_quantities() {
        assert_eq!(equal_qtys(3, 10, 1).unwrap(), [3, 3, 4]);
        assert_eq!(equal_qtys(4, 100, 25).unwrap(), [25, 25, 25, 25]);
        assert!(equal_qtys(4, 75, 25).is_err());
        let l = from_levels(&[Rung { price: 99.0, qty: 10 }, Rung { price: 100.02, qty: 20 }], 1, 0.05).unwrap();
        assert_eq!(pq(&l), [(100.0, 20), (99.0, 10)]);
        assert!((l.avg - (2000.0 + 990.0) / 30.0).abs() < 1e-9);
        assert_eq!(from_levels(&[Rung { price: 100.0, qty: 10 }, Rung { price: 100.01, qty: 10 }], 1, 0.05).unwrap_err(), "Two rungs are at the same price");
        assert!(from_levels(&[Rung { price: 100.0, qty: 0 }, Rung { price: 99.0, qty: 10 }], 1, 0.05).is_err());
    }

    #[test]
    fn each_rung_s_stop_and_target_come_from_its_own_buy() {
        let (p, _) = gap_prices(1500.0, 0.1, Unit::Pct, 3, 0.05).unwrap();
        let qtys = equal_qtys(3, 150, 1).unwrap();
        let levels: Vec<Rung> = p.iter().zip(&qtys).map(|(&price, &qty)| Rung { price, qty }).collect();
        let l = from_levels(&levels, 1, 0.05).unwrap();
        let pct = RungLevel { mode: LevelMode::Pct, value: 0.5 };
        let e = exits(&l, pct, Some(RungLevel { mode: LevelMode::Pct, value: 1.0 }), 0.05).unwrap();
        // floor(1500 × 0.995) = 1492.5, floor(1498.5 × 0.995 = 1491.0075) = 1491.00, floor(1497 × 0.995 = 1489.515) = 1489.50.
        assert_eq!(e.iter().map(|x| x.stop).collect::<Vec<_>>(), [1492.5, 1491.0, 1489.5]);
        // ceil(1500 × 1.01) = 1515, ceil(1498.5 × 1.01 = 1513.485) = 1513.50, ceil(1497 × 1.01 = 1511.97) = 1512.
        assert_eq!(e.iter().map(|x| x.target.unwrap()).collect::<Vec<_>>(), [1515.0, 1513.5, 1512.0]);
        assert!((risk_each(&l, &e) - 50.0 * (7.5 + 7.5 + 7.5)).abs() < 1e-6);
        let rs = exits(&l, RungLevel { mode: LevelMode::Rs, value: 3.0 }, None, 0.05).unwrap();
        assert_eq!(rs.iter().map(|x| x.stop).collect::<Vec<_>>(), [1497.0, 1495.5, 1494.0]);
        assert!(rs.iter().all(|x| x.target.is_none()));
        let same = exits(&l, RungLevel { mode: LevelMode::Same, value: 1480.0 }, Some(RungLevel { mode: LevelMode::Same, value: 1520.0 }), 0.05).unwrap();
        assert!(same.iter().all(|x| x.stop == 1480.0 && x.target == Some(1520.0)));
        assert_eq!(exits(&l, RungLevel { mode: LevelMode::Same, value: 1497.0 }, None, 0.05).unwrap_err(), "Rung 3's stop (1497.00) must be below its buy (1497.00)");
        assert_eq!(exits(&l, pct, Some(RungLevel { mode: LevelMode::Same, value: 1499.0 }), 0.05).unwrap_err(), "Rung 1's target (1499.00) must be above its buy (1500.00)");
        assert!(exits(&l, RungLevel { mode: LevelMode::Pct, value: 0.0 }, None, 0.05).is_err());
    }

    /// Audit: a rung over the last price fills at the last price, so its stop
    /// is checked against that, not only its own limit.
    #[test]
    fn a_rung_over_the_last_price_needs_its_stop_under_it() {
        let (prices, _) = gap_prices(205.0, 1.0, Unit::Pct, 2, 0.05).unwrap();
        let l = from_levels(&prices.iter().map(|&price| Rung { price, qty: 10 }).collect::<Vec<_>>(), 1, 0.05).unwrap();
        let e = exits(&l, RungLevel { mode: LevelMode::Pct, value: 1.0 }, None, 0.05).unwrap();
        assert_eq!(check_marketable(&l, &e, 200.0).unwrap_err(), "Rung 1 (205.00) is at or above the last price (200.00), so it buys now at about 200.00: its stop (202.95) must be below that");
        // The price over both rungs: they wait for their limits, each stop under its own buy is enough.
        assert!(check_marketable(&l, &e, 210.0).is_ok());
        // A stop wide enough to sit under the last price too.
        let wide = exits(&l, RungLevel { mode: LevelMode::Pct, value: 3.0 }, None, 0.05).unwrap();
        assert!(check_marketable(&l, &wide, 200.0).is_ok());
    }

    /// Audit: request numbers can overflow nothing (a plain refusal, no panic in a debug build).
    #[test]
    fn huge_prices_and_quantities_are_refused_not_overflowed() {
        assert_eq!(total_qty(&[u32::MAX, 2]).unwrap_err(), "At most 1000000 shares an order");
        assert_eq!(total_qty(&[MAX_QTY]).unwrap(), MAX_QTY);
        assert_eq!(from_levels(&[Rung { price: 199.0, qty: u32::MAX }, Rung { price: 198.0, qty: 2 }], 1, 0.05).unwrap_err(), "At most 1000000 shares an order");
        assert_eq!(from_levels(&[Rung { price: 2e8, qty: 1 }, Rung { price: 198.0, qty: 2 }], 1, 0.05).unwrap_err(), "Prices must be at most ₹10,00,000");
        assert_eq!(ladder(2e8, 1.0, 5, 10, Distribution::Equal, 1, 0.05).unwrap_err(), "Prices must be at most ₹10,00,000");
        assert_eq!(ladder(200.0, 190.0, 5, u32::MAX, Distribution::Equal, 1, 0.05).unwrap_err(), "At most 1000000 shares an order");
        assert_eq!(gap_prices(2e8, 1.0, Unit::Pct, 5, 0.05).unwrap_err(), "Prices must be at most ₹10,00,000");
        // The widest allowed: no overflow in the tick count.
        assert!(ladder(MAX_PRICE, 0.05, 20, 20, Distribution::Equal, 1, 0.05).is_ok());
        assert!(ladder(MAX_PRICE, 1.0, 20, 20, Distribution::Equal, 1, 1e-9).is_ok());
    }
}
