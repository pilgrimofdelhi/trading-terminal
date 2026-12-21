//! A Gaussian hidden Markov model with a diagonal covariance.
//!
//! Emissions are worked in logs and scaled a day at a time, so a long history
//! does not underflow. [`Hmm::filter`] is the forward pass alone: day `t`'s
//! probabilities from days `1..=t` only, what a reading on that day could have
//! known. [`Hmm::smooth`] (forward-backward) uses the days after too: EM needs
//! it, a reading never does.

use serde::{Deserialize, Serialize};

const LOG_2PI: f64 = 1.837_877_066_409_345_5;
/// The smallest variance a state may take, in standardised units: a state on a
/// handful of near-equal days would otherwise collapse onto them.
const VAR_FLOOR: f64 = 1e-3;
/// The smallest transition probability kept: none is ever ruled out.
const PROB_FLOOR: f64 = 1e-6;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Hmm {
    /// The first day's state probabilities.
    pub pi: Vec<f64>,
    /// `a[i][j]`: the chance of state `j` tomorrow given state `i` today.
    pub a: Vec<Vec<f64>>,
    /// Each state's mean, a value a feature.
    pub mu: Vec<Vec<f64>>,
    /// Each state's variance, a value a feature (diagonal covariance).
    pub var: Vec<Vec<f64>>,
}

#[derive(Clone, Copy, Debug)]
pub struct FitOptions {
    /// Random starts, beside the warm one when one is given.
    pub restarts: usize,
    pub max_iter: usize,
    /// Stop once the log-likelihood gains less than this a day.
    pub tol: f64,
    pub seed: u64,
}

impl Default for FitOptions {
    fn default() -> Self {
        Self { restarts: 6, max_iter: 300, tol: 1e-7, seed: 1 }
    }
}

/// SplitMix64: a small, fixed random stream, so a fit is the same every time.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in [0, 1).
    pub fn f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// A standard normal draw (Box-Muller).
    pub fn normal(&mut self) -> f64 {
        let u = self.f64().max(1e-300);
        let v = self.f64();
        (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
    }
}

impl Hmm {
    pub fn k(&self) -> usize {
        self.pi.len()
    }

    /// Each state's log density of `x`.
    fn log_b(&self, x: &[f64], out: &mut [f64]) {
        for (j, o) in out.iter_mut().enumerate() {
            let mut s = 0.0;
            for ((&xi, &m), &v) in x.iter().zip(&self.mu[j]).zip(&self.var[j]) {
                let d = xi - m;
                s += LOG_2PI + v.ln() + d * d / v;
            }
            *o = -0.5 * s;
        }
    }

    /// Every day's densities scaled by the day's largest, and that largest's log.
    fn emissions(&self, obs: &[Vec<f64>]) -> (Vec<Vec<f64>>, Vec<f64>) {
        let k = self.k();
        let mut b = vec![vec![0.0; k]; obs.len()];
        let mut scale = vec![0.0; obs.len()];
        let mut lb = vec![0.0; k];
        for (t, x) in obs.iter().enumerate() {
            self.log_b(x, &mut lb);
            let m = lb.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            for j in 0..k {
                b[t][j] = (lb[j] - m).exp();
            }
            scale[t] = m;
        }
        (b, scale)
    }

    /// The forward pass over scaled densities: the filtered probabilities, each
    /// day's normaliser, and the log-likelihood.
    fn forward(&self, b: &[Vec<f64>], scale: &[f64]) -> (Vec<Vec<f64>>, Vec<f64>, f64) {
        let k = self.k();
        let mut alpha = vec![vec![0.0; k]; b.len()];
        let mut c = vec![0.0; b.len()];
        let mut ll = 0.0;
        for t in 0..b.len() {
            for j in 0..k {
                let prior = if t == 0 { self.pi[j] } else { (0..k).map(|i| alpha[t - 1][i] * self.a[i][j]).sum() };
                alpha[t][j] = prior * b[t][j];
            }
            let s: f64 = alpha[t].iter().sum();
            // Every state rules the day out (a value far from all): carry the prior rather than divide by nothing.
            let s = if s > 0.0 && s.is_finite() {
                s
            } else {
                for j in 0..k {
                    alpha[t][j] = if t == 0 { self.pi[j] } else { (0..k).map(|i| alpha[t - 1][i] * self.a[i][j]).sum() };
                }
                1.0
            };
            for v in &mut alpha[t] {
                *v /= s;
            }
            c[t] = s;
            ll += s.ln() + scale[t];
        }
        (alpha, c, ll)
    }

    /// Day `t`'s state probabilities from days `0..=t` alone, and the log-likelihood.
    pub fn filter(&self, obs: &[Vec<f64>]) -> (Vec<Vec<f64>>, f64) {
        let (b, scale) = self.emissions(obs);
        let (alpha, _, ll) = self.forward(&b, &scale);
        (alpha, ll)
    }

    fn backward(&self, b: &[Vec<f64>], c: &[f64]) -> Vec<Vec<f64>> {
        let k = self.k();
        let n = b.len();
        let mut beta = vec![vec![1.0; k]; n];
        for t in (0..n.saturating_sub(1)).rev() {
            for i in 0..k {
                beta[t][i] = (0..k).map(|j| self.a[i][j] * b[t + 1][j] * beta[t + 1][j]).sum::<f64>() / c[t + 1];
            }
        }
        beta
    }

    /// Day `t`'s state probabilities given every day, before and after it.
    pub fn smooth(&self, obs: &[Vec<f64>]) -> Vec<Vec<f64>> {
        let (b, scale) = self.emissions(obs);
        let (alpha, c, _) = self.forward(&b, &scale);
        let beta = self.backward(&b, &c);
        alpha
            .iter()
            .zip(&beta)
            .map(|(a, be)| {
                let g: Vec<f64> = a.iter().zip(be).map(|(x, y)| x * y).collect();
                let s: f64 = g.iter().sum();
                g.into_iter().map(|x| x / s).collect()
            })
            .collect()
    }

    /// One Baum-Welch step in place; the log-likelihood before it.
    fn em_step(&mut self, obs: &[Vec<f64>]) -> f64 {
        let (k, n, d) = (self.k(), obs.len(), obs[0].len());
        let (b, scale) = self.emissions(obs);
        let (alpha, c, ll) = self.forward(&b, &scale);
        let beta = self.backward(&b, &c);
        let mut gamma = vec![vec![0.0; k]; n];
        for t in 0..n {
            let s: f64 = (0..k).map(|j| alpha[t][j] * beta[t][j]).sum();
            for j in 0..k {
                gamma[t][j] = alpha[t][j] * beta[t][j] / s;
            }
        }
        let mut xi = vec![vec![0.0; k]; k];
        for t in 0..n - 1 {
            for i in 0..k {
                for j in 0..k {
                    xi[i][j] += alpha[t][i] * self.a[i][j] * b[t + 1][j] * beta[t + 1][j] / c[t + 1];
                }
            }
        }
        self.pi = gamma[0].iter().map(|&g| g.max(PROB_FLOOR)).collect();
        normalise(&mut self.pi);
        for i in 0..k {
            let row: f64 = xi[i].iter().sum();
            if row > 0.0 {
                for j in 0..k {
                    self.a[i][j] = (xi[i][j] / row).max(PROB_FLOOR);
                }
                normalise(&mut self.a[i]);
            }
            let w: f64 = gamma.iter().map(|g| g[i]).sum();
            // A state no day belongs to keeps its place: its mean and spread stay as they were.
            if w < 1e-9 {
                continue;
            }
            for f in 0..d {
                let m = gamma.iter().zip(obs).map(|(g, x)| g[i] * x[f]).sum::<f64>() / w;
                let v = gamma.iter().zip(obs).map(|(g, x)| g[i] * (x[f] - m).powi(2)).sum::<f64>() / w;
                self.mu[i][f] = m;
                self.var[i][f] = v.max(VAR_FLOOR);
            }
        }
        ll
    }

    /// EM to convergence from here; the final log-likelihood.
    fn train(&mut self, obs: &[Vec<f64>], o: &FitOptions) -> f64 {
        let mut last = f64::NEG_INFINITY;
        for _ in 0..o.max_iter {
            let ll = self.em_step(obs);
            if !ll.is_finite() {
                return f64::NEG_INFINITY;
            }
            if ll - last < o.tol * obs.len() as f64 {
                break;
            }
            last = ll;
        }
        self.filter(obs).1
    }

    /// A random start: the means at `k` days picked at random, a little apart,
    /// every variance the data's, states that tend to last.
    fn random(obs: &[Vec<f64>], k: usize, rng: &mut Rng) -> Self {
        let d = obs[0].len();
        let n = obs.len() as f64;
        let mean: Vec<f64> = (0..d).map(|f| obs.iter().map(|x| x[f]).sum::<f64>() / n).collect();
        let var: Vec<f64> = (0..d).map(|f| (obs.iter().map(|x| (x[f] - mean[f]).powi(2)).sum::<f64>() / n).max(VAR_FLOOR)).collect();
        let mu = (0..k).map(|_| obs[(rng.next_u64() % obs.len() as u64) as usize].iter().zip(&var).map(|(x, v)| x + 0.1 * v.sqrt() * rng.normal()).collect()).collect();
        let a = (0..k).map(|i| (0..k).map(|j| if i == j { 0.9 } else { 0.1 / (k - 1).max(1) as f64 }).collect()).collect();
        Self { pi: vec![1.0 / k as f64; k], a, mu, var: vec![var; k] }
    }

    /// The best of several EM runs by log-likelihood: `warm` (when given) and
    /// `restarts` random starts. `None` when no run gives a finite likelihood.
    pub fn fit(obs: &[Vec<f64>], k: usize, o: &FitOptions, warm: Option<&Hmm>) -> Option<(Hmm, f64)> {
        if obs.len() < 2 * k || obs[0].is_empty() {
            return None;
        }
        let mut rng = Rng::new(o.seed);
        let mut starts: Vec<Hmm> = warm.filter(|w| w.k() == k && w.mu[0].len() == obs[0].len()).cloned().into_iter().collect();
        starts.extend((0..o.restarts).map(|_| Self::random(obs, k, &mut rng)));
        let mut best: Option<(Hmm, f64)> = None;
        for mut h in starts {
            let ll = h.train(obs, o);
            if ll.is_finite() && best.as_ref().is_none_or(|(_, b)| ll > *b) {
                best = Some((h, ll));
            }
        }
        best
    }

    /// The same model with its states in descending order of `score` (of a
    /// state's means), ties by their first place: a fixed order, so the
    /// labels do not swap between fits.
    pub fn sorted_by(&self, score: impl Fn(&[f64]) -> f64) -> Hmm {
        let mut order: Vec<usize> = (0..self.k()).collect();
        order.sort_by(|&x, &y| score(&self.mu[y]).total_cmp(&score(&self.mu[x])).then(x.cmp(&y)));
        Hmm {
            pi: order.iter().map(|&i| self.pi[i]).collect(),
            a: order.iter().map(|&i| order.iter().map(|&j| self.a[i][j]).collect()).collect(),
            mu: order.iter().map(|&i| self.mu[i].clone()).collect(),
            var: order.iter().map(|&i| self.var[i].clone()).collect(),
        }
    }

    /// Today's probabilities carried `steps` days ahead by the transitions.
    pub fn ahead(&self, p: &[f64], steps: usize) -> Vec<f64> {
        let k = self.k();
        let mut cur = p.to_vec();
        for _ in 0..steps {
            cur = (0..k).map(|j| (0..k).map(|i| cur[i] * self.a[i][j]).sum()).collect();
        }
        cur
    }

    /// How long state `s` lasts on average once in it, in days: 1 / (1 − a_ss).
    pub fn typical_days(&self, s: usize) -> f64 {
        1.0 / (1.0 - self.a[s][s]).max(1e-9)
    }
}

fn normalise(v: &mut [f64]) {
    let s: f64 = v.iter().sum();
    if s > 0.0 {
        for x in v {
            *x /= s;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path through three known states (sticky), each with its own mean and spread on two features.
    pub fn synthetic(n: usize, seed: u64) -> (Vec<Vec<f64>>, Vec<usize>) {
        let truth =
            Hmm { pi: vec![1.0, 0.0, 0.0], a: vec![vec![0.97, 0.02, 0.01], vec![0.02, 0.96, 0.02], vec![0.01, 0.03, 0.96]], mu: vec![vec![1.0, -1.0], vec![0.0, 0.0], vec![-1.5, 1.5]], var: vec![vec![0.15, 0.1], vec![0.1, 0.1], vec![0.3, 0.25]] };
        let mut rng = Rng::new(seed);
        let mut s = 0;
        let (mut obs, mut states) = (Vec::new(), Vec::new());
        for _ in 0..n {
            obs.push((0..2).map(|f| truth.mu[s][f] + truth.var[s][f].sqrt() * rng.normal()).collect());
            states.push(s);
            let u = rng.f64();
            let mut acc = 0.0;
            for (j, p) in truth.a[s].iter().enumerate() {
                acc += p;
                if u < acc {
                    s = j;
                    break;
                }
            }
        }
        (obs, states)
    }

    fn argmax(p: &[f64]) -> usize {
        (0..p.len()).max_by(|&a, &b| p[a].total_cmp(&p[b])).unwrap()
    }

    #[test]
    fn recovers_known_states() {
        let (obs, states) = synthetic(1500, 7);
        let (h, ll) = Hmm::fit(&obs, 3, &FitOptions::default(), None).unwrap();
        assert!(ll.is_finite());
        // Sorted by the first feature's mean less the second's: the truth's order, 0 (up) to 2 (down).
        let h = h.sorted_by(|m| m[0] - m[1]);
        for (got, want) in h.mu.iter().zip([[1.0, -1.0], [0.0, 0.0], [-1.5, 1.5]]) {
            assert!((got[0] - want[0]).abs() < 0.15 && (got[1] - want[1]).abs() < 0.15, "means {:?}", h.mu);
        }
        assert!((h.a[0][0] - 0.97).abs() < 0.03 && (h.a[2][2] - 0.96).abs() < 0.03, "transitions {:?}", h.a);
        let (filtered, _) = h.filter(&obs);
        let right = filtered.iter().zip(&states).filter(|(p, s)| argmax(p) == **s).count();
        assert!(right as f64 / obs.len() as f64 > 0.93, "filtered states right on {right} of {} days", obs.len());
    }

    #[test]
    fn the_filter_never_reads_a_later_day() {
        let (obs, _) = synthetic(400, 3);
        let (h, _) = Hmm::fit(&obs, 3, &FitOptions { restarts: 3, ..Default::default() }, None).unwrap();
        let (full, _) = h.filter(&obs);
        // Day t's filtered reading is the same whether the days after it exist or not; the smoothed one is not.
        let mut changed = 0;
        let smooth = h.smooth(&obs);
        for t in [50, 120, 199, 300] {
            let (cut, _) = h.filter(&obs[..=t]);
            assert_eq!(cut[t], full[t], "day {t}");
            let smooth_cut = h.smooth(&obs[..=t]);
            assert!(smooth_cut[t].iter().zip(&cut[t]).all(|(a, b)| (a - b).abs() < 1e-12), "on the last day the smoothed and filtered agree");
            if smooth[t].iter().zip(&full[t]).any(|(a, b)| (a - b).abs() > 1e-6) {
                changed += 1;
            }
        }
        assert!(changed > 0, "the smoothed probabilities look ahead, so somewhere they differ");
        // Changing tomorrow's value leaves today's filtered reading alone.
        let mut moved = obs.clone();
        moved[201] = vec![9.0, -9.0];
        assert_eq!(h.filter(&moved).0[200], full[200]);
    }

    #[test]
    fn sorting_is_fixed_and_carries_the_transitions() {
        let h = Hmm { pi: vec![0.2, 0.3, 0.5], a: vec![vec![0.8, 0.1, 0.1], vec![0.2, 0.7, 0.1], vec![0.05, 0.05, 0.9]], mu: vec![vec![0.0], vec![-1.0], vec![2.0]], var: vec![vec![1.0], vec![2.0], vec![3.0]] };
        let s = h.sorted_by(|m| m[0]);
        assert_eq!(s.mu, vec![vec![2.0], vec![0.0], vec![-1.0]]);
        assert_eq!(s.var, vec![vec![3.0], vec![1.0], vec![2.0]]);
        assert_eq!(s.pi, vec![0.5, 0.2, 0.3]);
        assert_eq!(s.a[0], vec![0.9, 0.05, 0.05]);
        assert_eq!(s.a[2], vec![0.1, 0.2, 0.7]);
        // Sorting a sorted model changes nothing; ties keep their first place.
        assert_eq!(s.sorted_by(|m| m[0]), s);
        let tie = Hmm { mu: vec![vec![1.0], vec![1.0], vec![0.0]], ..h.clone() };
        assert_eq!(tie.sorted_by(|m| m[0]).var, vec![vec![1.0], vec![2.0], vec![3.0]]);
        assert!((s.typical_days(0) - 10.0).abs() < 1e-9);
        let ahead = s.ahead(&[1.0, 0.0, 0.0], 1);
        assert_eq!(ahead, s.a[0]);
    }

    /// Every state path of a small model summed by hand: the scaled passes must agree with it.
    #[test]
    #[allow(clippy::needless_range_loop)]
    fn scaled_passes_match_brute_force() {
        let h = Hmm { pi: vec![0.6, 0.4], a: vec![vec![0.7, 0.3], vec![0.2, 0.8]], mu: vec![vec![0.5, -1.0], vec![-0.5, 2.0]], var: vec![vec![0.4, 1.0], vec![2.0, 0.3]] };
        // A far day too, whose densities differ by many orders: the scaling must not lose it.
        let obs: Vec<Vec<f64>> = vec![vec![0.1, -0.8], vec![3.0, 2.5], vec![-0.4, 1.9], vec![6.0, -5.0], vec![0.6, -1.2]];
        let dens = |s: usize, x: &[f64]| -> f64 { (0..2).map(|f| (-(x[f] - h.mu[s][f]).powi(2) / (2.0 * h.var[s][f])).exp() / (std::f64::consts::TAU * h.var[s][f]).sqrt()).product() };
        let n = obs.len();
        let (mut total, mut post) = (0.0, vec![vec![0.0; 2]; n]);
        // Filtered: P(s_t | x_0..=t) from the paths of the first t+1 days.
        let mut filt = vec![vec![0.0; 2]; n];
        for path in 0..(1usize << n) {
            let s = |t: usize| (path >> t) & 1;
            let mut p = h.pi[s(0)] * dens(s(0), &obs[0]);
            let mut prefix = vec![p];
            for t in 1..n {
                p *= h.a[s(t - 1)][s(t)] * dens(s(t), &obs[t]);
                prefix.push(p);
            }
            total += p;
            for t in 0..n {
                post[t][s(t)] += p;
                // Each prefix is counted once per completion of the later days: 2^(n-1-t) times.
                filt[t][s(t)] += prefix[t] / (1usize << (n - 1 - t)) as f64;
            }
        }
        let (f, ll) = h.filter(&obs);
        assert!((ll - total.ln()).abs() < 1e-9 * total.ln().abs().max(1.0), "{ll} vs {}", total.ln());
        let sm = h.smooth(&obs);
        for t in 0..n {
            let z: f64 = filt[t].iter().sum();
            for k in 0..2 {
                assert!((f[t][k] - filt[t][k] / z).abs() < 1e-9, "filtered day {t}");
                assert!((sm[t][k] - post[t][k] / total).abs() < 1e-9, "smoothed day {t}");
            }
        }
        // Five steps ahead is p·A⁵.
        let mut a5 = vec![1.0, 0.0];
        for _ in 0..5 {
            a5 = vec![a5[0] * 0.7 + a5[1] * 0.2, a5[0] * 0.3 + a5[1] * 0.8];
        }
        let got = h.ahead(&[1.0, 0.0], 5);
        assert!((got[0] - a5[0]).abs() < 1e-12 && (got[1] - a5[1]).abs() < 1e-12);
    }

    #[test]
    fn degenerate_data_fits_without_a_panic_or_a_nan() {
        // Every day the same: the variances stop at their floor, the likelihood stays finite.
        let flat = vec![vec![0.0, 0.0]; 60];
        let (h, ll) = Hmm::fit(&flat, 3, &FitOptions { restarts: 2, ..Default::default() }, None).unwrap();
        assert!(ll.is_finite());
        assert!(h.var.iter().flatten().all(|v| *v >= VAR_FLOOR && v.is_finite()));
        assert!(h.filter(&flat).0.iter().flatten().all(|p| p.is_finite()));
        // Two values only, far apart.
        let two: Vec<Vec<f64>> = (0..80).map(|i| vec![if i % 2 == 0 { -50.0 } else { 50.0 }]).collect();
        let (h, _) = Hmm::fit(&two, 3, &FitOptions { restarts: 2, ..Default::default() }, None).unwrap();
        assert!(h.filter(&two).0.iter().flatten().all(|p| p.is_finite()));
        assert!(h.a.iter().all(|r| (r.iter().sum::<f64>() - 1.0).abs() < 1e-9));
    }

    #[test]
    fn a_fit_is_the_same_every_time() {
        let (obs, _) = synthetic(300, 11);
        let o = FitOptions { restarts: 2, ..Default::default() };
        assert_eq!(Hmm::fit(&obs, 3, &o, None).unwrap().0, Hmm::fit(&obs, 3, &o, None).unwrap().0);
        assert!(Hmm::fit(&obs[..4], 3, &o, None).is_none(), "too few days to fit");
    }
}
