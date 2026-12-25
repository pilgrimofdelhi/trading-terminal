//! What the studies judge by: a figure's spread by drawing its days (or
//! months) again and again, in blocks where one lasts into the next; the
//! normal's tail; and Holm's correction for many looks at one history.

/// xorshift64*: enough for resampling, and the same every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn mean(xs: &[f64]) -> f64 {
    if xs.is_empty() { 0.0 } else { xs.iter().sum::<f64>() / xs.len() as f64 }
}

/// The `q` quantile (0..1) of sorted values, interpolated.
fn quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let pos = q * (sorted.len() - 1) as f64;
    let (lo, hi) = (pos.floor() as usize, pos.ceil() as usize);
    sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo as f64)
}

/// The bootstrap 90% interval and standard error of any figure worked out from whole days: `of` is given the
/// days drawn (`days` of them, by index, with replacement), and is none for a draw that has no such figure.
/// With `block` over 1 they are drawn in runs of that many consecutive days (the last day followed by the
/// first): what lasts from one day into the next, a trade held for a week, stays together.
pub fn bootstrap_blocks(days: usize, block: usize, iterations: u32, seed: u64, of: impl Fn(&[usize]) -> Option<f64>) -> Option<([f64; 2], f64)> {
    if days < 2 || iterations == 0 {
        return None;
    }
    let mut rng = Rng(seed | 1);
    let mut picked = vec![0; days];
    let mut means: Vec<f64> = (0..iterations)
        .filter_map(|_| {
            for run in picked.chunks_mut(block.max(1)) {
                let start = rng.below(days);
                run.iter_mut().enumerate().for_each(|(i, p)| *p = (start + i) % days);
            }
            of(&picked)
        })
        .collect();
    if means.len() < 2 {
        return None;
    }
    means.sort_by(f64::total_cmp);
    let m = mean(&means);
    let sd = (means.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (means.len().max(2) - 1) as f64).sqrt();
    Some(([quantile(&means, 0.05), quantile(&means, 0.95)], sd))
}

/// The standard normal's upper tail, 1 − Φ(z) (erfc by Numerical Recipes' Chebyshev fit, |error| < 1.2e-7).
pub fn upper_tail(z: f64) -> f64 {
    let x = z / std::f64::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.5 * x.abs());
    let y = t * (-x * x - 1.265_512_23 + t * (1.000_023_68 + t * (0.374_091_96 + t * (0.096_784_18 + t * (-0.186_288_06 + t * (0.278_868_07 + t * (-1.135_203_98 + t * (1.488_515_87 + t * (-0.822_152_23 + t * 0.170_872_77))))))))).exp();
    let erfc = if x >= 0.0 { y } else { 2.0 - y };
    0.5 * erfc
}

/// Holm's step-down over p-values: which pass at family error rate `alpha`.
pub fn holm(ps: &[f64], alpha: f64) -> Vec<bool> {
    let m = ps.len();
    let mut order: Vec<usize> = (0..m).collect();
    order.sort_by(|&a, &b| ps[a].total_cmp(&ps[b]));
    let mut pass = vec![false; m];
    for (k, &i) in order.iter().enumerate() {
        if ps[i] <= alpha / (m - k) as f64 {
            pass[i] = true;
        } else {
            break;
        }
    }
    pass
}

/// A one-sided p-value of "`estimate` ≤ 0" from its bootstrap standard error. With none (the bootstrap
/// off, or everything on one day: one cluster) there is nothing to test with: 1, never a free pass.
pub fn p_value(estimate: f64, se: Option<f64>) -> f64 {
    se.filter(|se| se.is_finite() && *se > 0.0).map_or(1.0, |se| upper_tail(estimate / se))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bootstrap_interval_narrows_with_more_days() {
        let of = |n: usize| {
            let v: Vec<f64> = (0..n).map(|i| if i % 3 == 0 { 2.0 } else { -0.5 }).collect();
            bootstrap_blocks(n, 1, 2000, 7, |picked| Some(mean(&picked.iter().map(|&i| v[i]).collect::<Vec<_>>()))).unwrap()
        };
        let ([a, b], few) = of(30);
        let ([c, d], many) = of(300);
        assert!(b - a > d - c && few > many && c < 1.0 / 3.0 && d > 1.0 / 3.0);
        assert!(bootstrap_blocks(1, 1, 2000, 7, |_| Some(1.0)).is_none() && bootstrap_blocks(30, 1, 0, 7, |_| Some(1.0)).is_none());
    }

    #[test]
    fn days_that_move_together_widen_it_in_blocks() {
        // Ten good days, ten bad ones: drawn one by one they look like chance, drawn in tens they do not.
        let v: Vec<f64> = (0..200).map(|i| if i / 10 % 2 == 0 { 1.0 } else { -1.0 }).collect();
        let spread = |block: usize| bootstrap_blocks(200, block, 2000, 7, |picked| Some(mean(&picked.iter().map(|&i| v[i]).collect::<Vec<_>>()))).unwrap().1;
        assert!(spread(10) > spread(1) * 1.8, "{} {}", spread(10), spread(1));
    }

    #[test]
    fn the_normal_tail_and_a_figure_without_a_spread() {
        assert!((upper_tail(0.0) - 0.5).abs() < 1e-7);
        assert!((upper_tail(1.644_853_6) - 0.05).abs() < 1e-6);
        assert!((upper_tail(-1.959_964) - 0.975).abs() < 1e-6);
        assert_eq!((p_value(5.0, None), p_value(5.0, Some(0.0))), (1.0, 1.0), "never a free pass");
    }

    #[test]
    fn holm_by_hand() {
        // m = 4, α = 0.05: thresholds 0.0125, 0.0167, 0.025, 0.05 in p order.
        assert_eq!(holm(&[0.01, 0.04, 0.03, 0.005], 0.05), [true, false, false, true], "0.005, 0.01 pass; 0.03 > 0.025 stops it");
        assert_eq!(holm(&[0.01, 0.012, 0.02, 0.04], 0.05), [true, true, true, true]);
        assert_eq!(holm(&[0.02, 0.001], 0.05), [true, true], "0.001 ≤ 0.025, then 0.02 ≤ 0.05");
        assert_eq!(holm(&[0.03, 0.03], 0.05), [false, false], "0.03 > 0.025 stops it at the first");
    }
}
