//! Calibration and the scores that judge a ranking.
//!
//! - [`Isotonic`]: isotonic regression (pool-adjacent-violators, weighted) of
//!   the outcome on the model's probability, read between its steps by straight
//!   lines. Monotone, so it keeps the model's order; what it changes is the
//!   scale, so that "Quality 40%" means about 40% of such setups worked.
//! - [`auc`]: the area under the ROC curve (Mann–Whitney, ties counted half).
//! - [`reliability`]: predicted against what happened, by decile of the prediction.

use serde::{Deserialize, Serialize};

/// A fitted isotonic map: increasing `x` and non-decreasing `y`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Isotonic {
    pub x: Vec<f64>,
    pub y: Vec<f64>,
}

impl Isotonic {
    /// Fits `y` (0/1, weighted) on `p`.
    pub fn fit(p: &[f64], y: &[bool], w: &[f64]) -> Self {
        let mut idx: Vec<usize> = (0..p.len()).filter(|&i| p[i].is_finite() && w[i] > 0.0).collect();
        idx.sort_by(|&a, &b| p[a].total_cmp(&p[b]).then(a.cmp(&b)));
        // Blocks: (weighted mean of x, weighted mean of y, weight).
        let mut blocks: Vec<(f64, f64, f64)> = Vec::new();
        for i in idx {
            let yi = if y[i] { 1.0 } else { 0.0 };
            blocks.push((p[i], yi, w[i]));
            while blocks.len() >= 2 {
                let (b, a) = (blocks[blocks.len() - 1], blocks[blocks.len() - 2]);
                // Pool when out of order, and pool equal x (one value, one answer).
                if a.1 >= b.1 || a.0 == b.0 {
                    let wt = a.2 + b.2;
                    let merged = ((a.0 * a.2 + b.0 * b.2) / wt, (a.1 * a.2 + b.1 * b.2) / wt, wt);
                    blocks.pop();
                    if let Some(last) = blocks.last_mut() {
                        *last = merged;
                    }
                } else {
                    break;
                }
            }
        }
        Self { x: blocks.iter().map(|b| b.0).collect(), y: blocks.iter().map(|b| b.1).collect() }
    }

    /// The calibrated probability of `p`: flat beyond the ends, straight lines between the steps.
    pub fn apply(&self, p: f64) -> f64 {
        let n = self.x.len();
        if n == 0 || !p.is_finite() {
            return p;
        }
        if p <= self.x[0] {
            return self.y[0];
        }
        if p >= self.x[n - 1] {
            return self.y[n - 1];
        }
        let k = self.x.partition_point(|v| *v <= p);
        let (x0, x1, y0, y1) = (self.x[k - 1], self.x[k], self.y[k - 1], self.y[k]);
        y0 + (y1 - y0) * (p - x0) / (x1 - x0)
    }
}

/// The ROC curve's area: the chance a random success scores above a random failure.
pub fn auc(p: &[f64], y: &[bool]) -> Option<f64> {
    let mut idx: Vec<usize> = (0..p.len()).collect();
    idx.sort_by(|&a, &b| p[a].total_cmp(&p[b]));
    let pos = y.iter().filter(|v| **v).count() as f64;
    let neg = y.len() as f64 - pos;
    if pos == 0.0 || neg == 0.0 {
        return None;
    }
    // Sum of the successes' ranks, ties given their average rank.
    let mut rank_sum = 0.0;
    let mut i = 0;
    while i < idx.len() {
        let mut j = i;
        while j + 1 < idx.len() && p[idx[j + 1]] == p[idx[i]] {
            j += 1;
        }
        let avg = (i + j) as f64 / 2.0 + 1.0;
        rank_sum += idx[i..=j].iter().filter(|&&k| y[k]).count() as f64 * avg;
        i = j + 1;
    }
    Some((rank_sum - pos * (pos + 1.0) / 2.0) / (pos * neg))
}

/// One decile of the reliability table.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bin {
    pub n: usize,
    /// The mean prediction and the share that worked, both percent.
    pub predicted: f64,
    pub actual: f64,
}

/// Predictions against outcomes, by tenths of the predictions (equal counts).
pub fn reliability(p: &[f64], y: &[bool], bins: usize) -> Vec<Bin> {
    let mut idx: Vec<usize> = (0..p.len()).filter(|&i| p[i].is_finite()).collect();
    idx.sort_by(|&a, &b| p[a].total_cmp(&p[b]));
    let n = idx.len();
    if n == 0 || bins == 0 {
        return Vec::new();
    }
    (0..bins)
        .filter_map(|b| {
            let part = &idx[b * n / bins..(b + 1) * n / bins];
            (!part.is_empty()).then(|| Bin {
                n: part.len(),
                predicted: part.iter().map(|&i| p[i]).sum::<f64>() / part.len() as f64 * 100.0,
                actual: part.iter().filter(|&&i| y[i]).count() as f64 / part.len() as f64 * 100.0,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isotonic_pools_violators_and_keeps_order() {
        let p = [0.1, 0.2, 0.3, 0.4, 0.5, 0.6];
        let y = [false, true, false, false, true, true];
        let iso = Isotonic::fit(&p, &y, &[1.0; 6]);
        // 0.1 → 0; (0.2, 0.3, 0.4) pooled → 1/3; 0.5, 0.6 → 1.
        assert_eq!(iso.y.len(), 3, "{iso:?}");
        assert!((iso.y[1] - 1.0 / 3.0).abs() < 1e-12 && (iso.x[1] - 0.3).abs() < 1e-12);
        assert_eq!((iso.apply(0.0), iso.apply(0.9)), (0.0, 1.0));
        let mut last = -1.0;
        for k in 0..=100 {
            let v = iso.apply(k as f64 / 100.0);
            assert!(v >= last - 1e-12);
            last = v;
        }
    }

    #[test]
    fn a_miscalibrated_score_is_put_right() {
        // The truth is p², the model says p: after calibration, each decile's prediction is near what happened.
        let mut s = 12345u64;
        let mut unit = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 11) as f64 / (1u64 << 53) as f64
        };
        let n = 20_000;
        let p: Vec<f64> = (0..n).map(|_| unit()).collect();
        let y: Vec<bool> = p.iter().map(|&q| unit() < q * q).collect();
        let iso = Isotonic::fit(&p, &y, &vec![1.0; n]);
        let cal: Vec<f64> = p.iter().map(|&q| iso.apply(q)).collect();
        let before = reliability(&p, &y, 10);
        let after = reliability(&cal, &y, 10);
        let gap = |t: &[Bin]| t.iter().map(|b| (b.predicted - b.actual).abs()).sum::<f64>() / t.len() as f64;
        assert!(gap(&before) > 10.0 && gap(&after) < 2.0, "{} → {}", gap(&before), gap(&after));
        // Weights: doubling the weight of every success moves the curve up.
        let w: Vec<f64> = y.iter().map(|&v| if v { 2.0 } else { 1.0 }).collect();
        assert!(Isotonic::fit(&p, &y, &w).apply(0.5) > iso.apply(0.5));
    }

    #[test]
    fn auc_by_hand() {
        assert_eq!(auc(&[0.1, 0.2, 0.3, 0.4], &[false, false, true, true]), Some(1.0));
        assert_eq!(auc(&[0.4, 0.3, 0.2, 0.1], &[false, false, true, true]), Some(0.0));
        assert_eq!(auc(&[0.5, 0.5], &[false, true]), Some(0.5), "a tie counts half");
        // 1 success at 0.3 among failures at 0.1, 0.5: beats one of two.
        assert_eq!(auc(&[0.1, 0.3, 0.5], &[false, true, false]), Some(0.5));
        assert_eq!(auc(&[0.1], &[true]), None);
    }
}
