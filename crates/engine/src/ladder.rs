//! A scale-in ladder (docs/design/entries.md): N limit buys spread evenly
//! between two prices, the shares split equally or weighted toward the
//! better (lower) prices. Pure: the server places the rungs, the web's
//! `lib/ladder.ts` shows the same numbers before anything is sent.

use serde::{Deserialize, Serialize};

/// The fewest and the most rungs a ladder has.
pub const MIN_RUNGS: u32 = 2;
pub const MAX_RUNGS: u32 = 10;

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
        self.rungs.iter().map(|r| r.qty).sum()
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
        ((hi - lo) / tick + 1e-6).floor() as u32 + 1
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
        assert!(ladder(100.0, 90.0, 11, 100, Distribution::Equal, 1, 0.05).is_err());
        assert!(ladder(100.0, 90.0, 1, 100, Distribution::Equal, 1, 0.05).is_err());
    }
}
