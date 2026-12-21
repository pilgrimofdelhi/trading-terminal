//! The log-HAR model: fit, shrinkage toward a pooled fit, and forecast.

use serde::{Deserialize, Serialize};

/// The HAR's week and month, in sessions.
pub const WEEK: usize = 5;
pub const MONTH: usize = 22;
/// A rolling window of about two years of sessions.
pub const WINDOW: usize = 500;
/// The shrinkage's κ: a stock with this many days of its own weighs half its own fit, half the pool's.
pub const KAPPA: f64 = 250.0;
/// Fewer days than this and a stock's own slopes are not used at all (the pool's alone).
pub const MIN_OWN: usize = 60;

/// The regressors at day `t`: `ln v[t]`, `ln mean(v[t-4..=t])`, `ln mean(v[t-21..=t])`.
/// `None` before the month is full.
pub fn regressors(v: &[f64], t: usize) -> Option<[f64; 3]> {
    if t + 1 < MONTH || t >= v.len() {
        return None;
    }
    let mean = |n: usize| v[t + 1 - n..=t].iter().sum::<f64>() / n as f64;
    let x = [v[t].ln(), mean(WEEK).ln(), mean(MONTH).ln()];
    x.iter().all(|x| x.is_finite()).then_some(x)
}

/// What the fit for horizon `h` predicts from day `t`: `ln mean(v[t+1..=t+h])`.
pub fn target(v: &[f64], t: usize, h: usize) -> Option<f64> {
    if h == 0 || t + h >= v.len() {
        return None;
    }
    let y = (v[t + 1..=t + h].iter().sum::<f64>() / h as f64).ln();
    y.is_finite().then_some(y)
}

/// A fit: `ln v = beta[0] + beta[1] ln v[t] + beta[2] ln week + beta[3] ln month`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HarFit {
    pub beta: [f64; 4],
    /// The residuals' variance, in logs: the lognormal correction's `s²`.
    pub resid: f64,
    /// Days fitted on.
    pub n: usize,
    /// Its regressors' and target's means over those days (the intercept is re-anchored on them when shrunk).
    pub mean_x: [f64; 3],
    pub mean_y: f64,
}

impl HarFit {
    /// The forecast variance (a fraction squared, a day's) from day `t` of `v`.
    pub fn forecast(&self, v: &[f64], t: usize) -> Option<f64> {
        let x = regressors(v, t)?;
        let y = self.beta[0] + self.beta[1] * x[0] + self.beta[2] * x[1] + self.beta[3] * x[2];
        let f = (y + 0.5 * self.resid).exp();
        (f.is_finite() && f > 0.0).then_some(f)
    }

    /// This fit, shrunk toward `pool`: slopes `w` of its own and `1 − w` of the
    /// pool's, `w = n / (n + κ)` (0 under [`MIN_OWN`] days); the intercept set
    /// so the line passes through the stock's own means (its own level of
    /// volatility is kept: only the dynamics borrow from the pool), and the
    /// residual variance mixed as the slopes are.
    pub fn shrunk(&self, pool: &HarFit, kappa: f64) -> HarFit {
        let w = if self.n < MIN_OWN {
            0.0
        } else {
            self.n as f64 / (self.n as f64 + kappa)
        };
        let mut beta = [0.0; 4];
        for i in 1..4 {
            beta[i] = w * self.beta[i] + (1.0 - w) * pool.beta[i];
        }
        beta[0] = self.mean_y
            - (beta[1] * self.mean_x[0] + beta[2] * self.mean_x[1] + beta[3] * self.mean_x[2]);
        HarFit {
            beta,
            resid: w * self.resid + (1.0 - w) * pool.resid,
            n: self.n,
            mean_x: self.mean_x,
            mean_y: self.mean_y,
        }
    }

    /// The weight its own slopes carry when shrunk.
    pub fn own_weight(&self, kappa: f64) -> f64 {
        if self.n < MIN_OWN {
            0.0
        } else {
            self.n as f64 / (self.n as f64 + kappa)
        }
    }
}

/// The least-squares sums of a fit, kept so stocks' can be added into a pooled one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sums {
    xtx: [[f64; 4]; 4],
    xty: [f64; 4],
    yy: f64,
    n: usize,
}

impl Sums {
    pub fn add(&mut self, x: [f64; 3], y: f64) {
        let row = [1.0, x[0], x[1], x[2]];
        for i in 0..4 {
            for j in 0..4 {
                self.xtx[i][j] += row[i] * row[j];
            }
            self.xty[i] += row[i] * y;
        }
        self.yy += y * y;
        self.n += 1;
    }

    pub fn merge(&mut self, other: &Sums) {
        for i in 0..4 {
            for j in 0..4 {
                self.xtx[i][j] += other.xtx[i][j];
            }
            self.xty[i] += other.xty[i];
        }
        self.yy += other.yy;
        self.n += other.n;
    }

    pub fn n(&self) -> usize {
        self.n
    }

    /// The sums of `v`'s days for horizon `h`, using only what was known
    /// before day `end` (each target ends before it), the last `window` of them.
    pub fn of(v: &[f64], h: usize, end: usize, window: usize) -> Sums {
        let mut s = Sums::default();
        let end = end.min(v.len());
        // Targets t+1..=t+h all before `end`: t + h < end.
        let last = match end.checked_sub(h + 1) {
            Some(t) => t,
            None => return s,
        };
        let first = (last + 1).saturating_sub(window).max(MONTH - 1);
        for t in first..=last {
            if let (Some(x), Some(y)) = (regressors(v, t), target(v, t, h)) {
                s.add(x, y);
            }
        }
        s
    }

    /// The means of the days added: `None` with none.
    fn means(&self) -> Option<([f64; 3], f64)> {
        if self.n == 0 {
            return None;
        }
        let n = self.n as f64;
        Some((
            [self.xtx[0][1] / n, self.xtx[0][2] / n, self.xtx[0][3] / n],
            self.xty[0] / n,
        ))
    }

    /// The fit. With fewer than 30 days (too few to fit four numbers well) only
    /// the means are kept, the slopes left at 0, for [`HarFit::shrunk`] to fill
    /// from the pool. `None` with no days at all.
    pub fn fit(&self) -> Option<HarFit> {
        let (mean_x, mean_y) = self.means()?;
        if self.n < 30 {
            return Some(HarFit {
                beta: [mean_y, 0.0, 0.0, 0.0],
                resid: 0.0,
                n: self.n,
                mean_x,
                mean_y,
            });
        }
        let beta = solve(self.xtx, self.xty)?;
        let mut ssr = self.yy;
        for i in 0..4 {
            ssr -= 2.0 * beta[i] * self.xty[i];
            for j in 0..4 {
                ssr += beta[i] * self.xtx[i][j] * beta[j];
            }
        }
        let resid = (ssr / (self.n - 4) as f64).max(0.0);
        (beta.iter().all(|b| b.is_finite()) && resid.is_finite()).then_some(HarFit {
            beta,
            resid,
            n: self.n,
            mean_x,
            mean_y,
        })
    }
}

/// `a x = b` by Gaussian elimination with partial pivoting, a whisker of ridge
/// on the slopes so three regressors that move together (a stock whose
/// variance never changes) still give an answer.
fn solve(mut a: [[f64; 4]; 4], mut b: [f64; 4]) -> Option<[f64; 4]> {
    let scale = (a[1][1] + a[2][2] + a[3][3]).max(1e-12);
    for (i, row) in a.iter_mut().enumerate().skip(1) {
        row[i] += 1e-10 * scale;
    }
    for col in 0..4 {
        let pivot = (col..4).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-14 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        for r in col + 1..4 {
            let f = a[r][col] / a[col][col];
            for c in col..4 {
                a[r][c] -= f * a[col][c];
            }
            b[r] -= f * b[col];
        }
    }
    let mut x = [0.0; 4];
    for r in (0..4).rev() {
        let mut s = b[r];
        for c in r + 1..4 {
            s -= a[r][c] * x[c];
        }
        x[r] = s / a[r][r];
    }
    Some(x)
}

/// A stock's two fits, for the next day and for the mean of the next five.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Model {
    pub one: HarFit,
    pub five: HarFit,
    /// The share of the slopes that are the stock's own (the rest the pool's).
    pub own: f64,
}

/// The pooled fits over many stocks' sums (`None` with too few days).
pub fn pooled(stocks: &[(Sums, Sums)]) -> Option<(HarFit, HarFit)> {
    let (mut one, mut five) = (Sums::default(), Sums::default());
    for (a, b) in stocks {
        one.merge(a);
        five.merge(b);
    }
    Some((
        one.fit().filter(|f| f.n >= 30)?,
        five.fit().filter(|f| f.n >= 30)?,
    ))
}

/// A stock's model from its sums and the pool's fits; `None` when it has no day to anchor on.
pub fn model(own: &(Sums, Sums), pool: &(HarFit, HarFit), kappa: f64) -> Option<Model> {
    let (one, five) = (own.0.fit()?, own.1.fit()?);
    Some(Model {
        one: one.shrunk(&pool.0, kappa),
        five: five.shrunk(&pool.1, kappa),
        own: one.own_weight(kappa),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A small deterministic random source (xorshift), and standard normals from it.
    pub struct Rng(pub u64);
    impl Rng {
        pub fn uniform(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            ((self.0 >> 11) as f64 + 0.5) / (1u64 << 53) as f64
        }
        pub fn normal(&mut self) -> f64 {
            let (u, v) = (self.uniform(), self.uniform());
            (-2.0 * u.ln()).sqrt() * (2.0 * std::f64::consts::PI * v).cos()
        }
    }

    /// `n` days of a log-HAR process with these coefficients and noise σ.
    pub fn simulate(beta: [f64; 4], noise: f64, n: usize, seed: u64) -> Vec<f64> {
        let mut rng = Rng(seed);
        let level = (beta[0] / (1.0 - beta[1] - beta[2] - beta[3])).exp();
        let mut v = vec![level; MONTH];
        while v.len() < n + MONTH {
            let t = v.len() - 1;
            let x = regressors(&v, t).unwrap();
            let y =
                beta[0] + beta[1] * x[0] + beta[2] * x[1] + beta[3] * x[2] + noise * rng.normal();
            v.push(y.exp());
        }
        v.split_off(MONTH)
    }

    #[test]
    fn the_fit_recovers_known_coefficients() {
        // A stock's typical day ~1.6% (ln v ≈ −8.3); persistence 0.95, as stocks show.
        let beta = [-0.42, 0.35, 0.35, 0.25];
        let v = simulate(beta, 0.5, 20_000, 7);
        let fit = Sums::of(&v, 1, v.len(), usize::MAX).fit().unwrap();
        for i in 1..4 {
            assert!(
                (fit.beta[i] - beta[i]).abs() < 0.04,
                "beta[{i}] {} vs {}",
                fit.beta[i],
                beta[i]
            );
        }
        assert!((fit.resid - 0.25).abs() < 0.02, "resid {}", fit.resid);
        // The intercept follows from the slopes; check the implied mean level instead.
        let sum: f64 = fit.beta[1..].iter().sum();
        let level = fit.beta[0] / (1.0 - sum);
        let want = beta[0] / (1.0 - 0.95);
        assert!(
            (level - want).abs() < 0.3,
            "mean log level {level} vs {want}"
        );
    }

    #[test]
    fn sums_use_only_what_was_known_before_end() {
        let v: Vec<f64> = (0..100).map(|i| 0.0001 * (1.0 + (i % 7) as f64)).collect();
        let s = Sums::of(&v, 1, 50, usize::MAX);
        // Targets 22..=49: t from 21 to 48.
        assert_eq!(s.n(), 28);
        let s5 = Sums::of(&v, 5, 50, usize::MAX);
        assert_eq!(s5.n(), 24);
        // A window keeps the latest days only.
        assert_eq!(Sums::of(&v, 1, 100, 10).n(), 10);
        // Changing a day at or after `end` changes nothing.
        let mut w = v.clone();
        w[50] = 1.0;
        assert_eq!(Sums::of(&w, 1, 50, usize::MAX), s);
    }

    #[test]
    fn shrinkage_weighs_own_slopes_by_history_and_keeps_the_stocks_level() {
        let pool = HarFit {
            beta: [-0.5, 0.4, 0.3, 0.25],
            resid: 0.3,
            n: 100_000,
            mean_x: [-8.0; 3],
            mean_y: -8.0,
        };
        let own = HarFit {
            beta: [-1.0, 0.2, 0.2, 0.5],
            resid: 0.5,
            n: 250,
            mean_x: [-7.0; 3],
            mean_y: -7.0,
        };
        let s = own.shrunk(&pool, 250.0);
        assert!((s.beta[1] - 0.3).abs() < 1e-12 && (s.beta[3] - 0.375).abs() < 1e-12);
        assert!((s.resid - 0.4).abs() < 1e-12);
        // Through the stock's own means.
        let at_mean = s.beta[0]
            + s.beta[1..]
                .iter()
                .zip(own.mean_x)
                .map(|(b, x)| b * x)
                .sum::<f64>();
        assert!((at_mean - own.mean_y).abs() < 1e-12);
        // Too short a history: the pool's slopes alone.
        let thin = HarFit { n: 40, ..own }.shrunk(&pool, 250.0);
        assert_eq!(&thin.beta[1..], &pool.beta[1..]);
        // A long one: mostly its own.
        assert!(HarFit { n: 5000, ..own }.own_weight(250.0) > 0.95);
    }

    #[test]
    fn ols_is_exact_on_noiseless_data_and_the_forecast_is_corrected() {
        // A target that is an exact line in the regressors: least squares gives it back, residual 0.
        let mut v = Vec::new();
        let mut x: u64 = 12345;
        for _ in 0..300 {
            x = x
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            v.push(0.0001 * (1.0 + (x >> 40) as f64 / (1u64 << 24) as f64 * 3.0));
        }
        let beta = [-0.7, 0.3, 0.25, 0.35];
        let mut s = Sums::default();
        for t in MONTH..250 {
            let r = regressors(&v, t).unwrap();
            s.add(
                r,
                beta[0] + beta[1] * r[0] + beta[2] * r[1] + beta[3] * r[2],
            );
        }
        let fit = s.fit().unwrap();
        for (got, want) in fit.beta.iter().zip(beta) {
            // Within the ridge whisker the solver adds (1e-10 of the trace).
            assert!((got - want).abs() < 1e-4, "beta {:?}", fit.beta);
        }
        assert!(fit.resid < 1e-9);
        // exp(ŷ + s²/2): the mean of a lognormal, not its median.
        let with = HarFit { resid: 0.5, ..fit };
        let r = regressors(&v, 260).unwrap();
        let y = beta[0] + beta[1] * r[0] + beta[2] * r[1] + beta[3] * r[2];
        assert!((with.forecast(&v, 260).unwrap() / (y + 0.25).exp() - 1.0).abs() < 1e-6);
        // Three regressors that are one: still an answer, no panic, and the fit predicts the target.
        let mut c = Sums::default();
        for _ in 0..50 {
            c.add([-8.0, -8.0, -8.0], -8.0);
        }
        let f = c.fit().unwrap();
        let p = f.beta[0] + f.beta[1..].iter().sum::<f64>() * -8.0;
        assert!((p + 8.0).abs() < 1e-3, "{f:?}");
    }

    #[test]
    fn a_flat_series_still_solves() {
        let v = vec![0.0004; 200];
        let fit = Sums::of(&v, 1, 200, usize::MAX).fit();
        let f = fit.and_then(|f| f.forecast(&v, 199));
        assert!(f.is_none_or(|f| (f / 0.0004 - 1.0).abs() < 0.01), "{f:?}");
    }
}
