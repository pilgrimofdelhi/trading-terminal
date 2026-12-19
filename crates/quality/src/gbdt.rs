//! Small gradient-boosted trees for a yes/no outcome (logloss), with
//! histogram splits, sample weights and missing values, deterministic.
//!
//! - **Bins.** Each feature's values are cut at up to [`Params::bins`]
//!   quantiles of the training rows (weights ignored, ties merged). A row's bin
//!   is the number of cuts at or under its value; a missing value (NaN) has a
//!   bin of its own. A split "bin ≤ b" is kept as the raw cut `x < cuts[b]`,
//!   so prediction reads raw values.
//! - **Trees.** Newton boosting on the logloss: gradient `w (p − y)`, hessian
//!   `w p (1 − p)`. Each tree grows level by level to [`Params::depth`]; a split
//!   maximises `GL²/(HL+λ) + GR²/(HR+λ) − G²/(H+λ)`, with each side holding at
//!   least `min_leaf` of the root's hessian. Missing values go to whichever side
//!   gains more (learned per split). A leaf's value is `−G/(H+λ)` times the
//!   learning rate.
//! - **Rows.** A fixed share of rows per tree (`subsample`), drawn by a seeded
//!   generator: the same data gives the same model, bit for bit.
//! - **Contributions.** Every node keeps the value a leaf there would have had,
//!   so a prediction splits exactly into the base, the first node's value and,
//!   per feature, the sum over the path of child less parent (the "Saabas"
//!   path attribution: the cheap cousin of tree SHAP).

use serde::{Deserialize, Serialize};

/// How the trees are grown.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Params {
    pub trees: usize,
    pub depth: usize,
    pub learning_rate: f64,
    /// L2 penalty on leaf values (λ).
    pub lambda: f64,
    /// Each side of a split holds at least this share of the root's hessian (the tree's rows).
    pub min_leaf: f64,
    /// Bins a feature is cut into, at most (2 to 64).
    pub bins: usize,
    /// The share of rows each tree sees.
    pub subsample: f64,
    pub seed: u64,
}

impl Default for Params {
    fn default() -> Self {
        Self { trees: 150, depth: 3, learning_rate: 0.05, lambda: 1.0, min_leaf: 0.01, bins: 32, subsample: 0.8, seed: 7 }
    }
}

const MISSING: u8 = u8::MAX;

/// Each feature's cuts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Binner {
    pub cuts: Vec<Vec<f32>>,
}

impl Binner {
    /// Quantile cuts of each column of `x` (rows of `n_features` values).
    pub fn fit(x: &[Vec<f32>], n_features: usize, bins: usize) -> Self {
        let bins = bins.clamp(2, 64);
        let cuts = (0..n_features)
            .map(|f| {
                let mut v: Vec<f32> = x.iter().map(|r| r[f]).filter(|v| v.is_finite()).collect();
                v.sort_by(f32::total_cmp);
                let mut c: Vec<f32> = Vec::new();
                if v.is_empty() {
                    return c;
                }
                for k in 1..bins {
                    let q = v[(k * v.len() / bins).min(v.len() - 1)];
                    // A cut above the smallest value, and never twice the same.
                    if q > v[0] && c.last().is_none_or(|l| q > *l) {
                        c.push(q);
                    }
                }
                c
            })
            .collect();
        Self { cuts }
    }

    pub fn bin(&self, f: usize, v: f32) -> u8 {
        if !v.is_finite() {
            return MISSING;
        }
        self.cuts[f].partition_point(|c| *c <= v) as u8
    }

    /// Column-major bins: `[feature][row]`.
    pub fn transform(&self, x: &[Vec<f32>]) -> Vec<Vec<u8>> {
        (0..self.cuts.len()).map(|f| x.iter().map(|r| self.bin(f, r[f])).collect()).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    /// What a leaf here would give (log-odds, learning rate applied).
    pub value: f64,
    /// `(feature, cut, missing goes left, left child, right child)`; none on a leaf. Left: `x < cut`.
    pub split: Option<(u16, f32, bool, u32, u32)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Tree {
    pub nodes: Vec<Node>,
}

impl Tree {
    fn leaf_of(&self, x: &[f32]) -> usize {
        let mut i = 0;
        while let Some((f, cut, missing_left, l, r)) = self.nodes[i].split {
            let v = x[f as usize];
            let left = if v.is_finite() { v < cut } else { missing_left };
            i = if left { l as usize } else { r as usize };
        }
        i
    }

    pub fn predict(&self, x: &[f32]) -> f64 {
        self.nodes[self.leaf_of(x)].value
    }

    /// Adds each feature's share of this tree's answer to `out`; returns the first node's value.
    fn contribute(&self, x: &[f32], out: &mut [f64]) -> f64 {
        let mut i = 0;
        while let Some((f, cut, missing_left, l, r)) = self.nodes[i].split {
            let v = x[f as usize];
            let left = if v.is_finite() { v < cut } else { missing_left };
            let next = if left { l as usize } else { r as usize };
            out[f as usize] += self.nodes[next].value - self.nodes[i].value;
            i = next;
        }
        self.nodes[0].value
    }
}

/// A fitted model.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Gbdt {
    /// The log-odds every prediction starts from (the weighted base rate's).
    pub base: f64,
    pub trees: Vec<Tree>,
    pub n_features: usize,
    /// Each feature's total split gain, for the page's "what it reads most".
    pub gain: Vec<f64>,
}

pub fn sigmoid(z: f64) -> f64 {
    1.0 / (1.0 + (-z).exp())
}

/// A seeded generator (xorshift*): the trees' row draws.
struct Rng(u64);

impl Rng {
    fn unit(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Sums of gradient and hessian per bin (the last slot: missing).
#[derive(Clone, Copy, Default)]
struct Cell {
    g: f64,
    h: f64,
}

struct Split {
    gain: f64,
    feature: usize,
    bin: u8,
    missing_left: bool,
}

fn score(g: f64, h: f64, lambda: f64) -> f64 {
    g * g / (h + lambda)
}

impl Gbdt {
    /// Fits on rows `x` (each `n_features` long, NaN = missing), outcomes `y` and weights `w`.
    pub fn fit(x: &[Vec<f32>], y: &[bool], w: &[f64], n_features: usize, p: &Params) -> Self {
        let n = x.len();
        assert!(y.len() == n && w.len() == n, "rows, outcomes and weights must line up");
        let binner = Binner::fit(x, n_features, p.bins);
        let cols = binner.transform(x);
        let nb = binner.cuts.iter().map(Vec::len).max().unwrap_or(0) + 1;
        let (wsum, ysum) = y.iter().zip(w).fold((0.0, 0.0), |(a, b), (&yi, &wi)| (a + wi, b + if yi { wi } else { 0.0 }));
        let rate = if wsum > 0.0 { (ysum / wsum).clamp(1e-6, 1.0 - 1e-6) } else { 0.5 };
        let base = (rate / (1.0 - rate)).ln();
        let mut model = Gbdt { base, trees: Vec::with_capacity(p.trees), n_features, gain: vec![0.0; n_features] };
        if n == 0 {
            return model;
        }
        let mut z = vec![base; n];
        let mut g = vec![0.0; n];
        let mut h = vec![0.0; n];
        let mut rng = Rng(p.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..p.trees {
            for i in 0..n {
                let pi = sigmoid(z[i]);
                g[i] = w[i] * (pi - if y[i] { 1.0 } else { 0.0 });
                h[i] = (w[i] * pi * (1.0 - pi)).max(1e-12);
            }
            let rows: Vec<u32> = if p.subsample < 1.0 { (0..n as u32).filter(|_| rng.unit() < p.subsample).collect() } else { (0..n as u32).collect() };
            let tree = grow(&cols, &binner, nb, &g, &h, rows, p, &mut model.gain);
            for (zi, row) in z.iter_mut().zip(x) {
                *zi += tree.predict(row);
            }
            model.trees.push(tree);
        }
        model
    }

    /// The log-odds for one row.
    pub fn raw(&self, x: &[f32]) -> f64 {
        self.base + self.trees.iter().map(|t| t.predict(x)).sum::<f64>()
    }

    /// The probability for one row.
    pub fn predict(&self, x: &[f32]) -> f64 {
        sigmoid(self.raw(x))
    }

    /// Each feature's share of the log-odds, and the part no feature owns (the
    /// base and every tree's first node): together they add up to [`Self::raw`].
    pub fn contributions(&self, x: &[f32]) -> (Vec<f64>, f64) {
        let mut out = vec![0.0; self.n_features];
        let mut bias = self.base;
        for t in &self.trees {
            bias += t.contribute(x, &mut out);
        }
        (out, bias)
    }
}

#[allow(clippy::too_many_arguments)]
fn grow(cols: &[Vec<u8>], binner: &Binner, nb: usize, g: &[f64], h: &[f64], rows: Vec<u32>, p: &Params, gain: &mut [f64]) -> Tree {
    let lr = p.learning_rate;
    let (g0, h0) = rows.iter().fold((0.0, 0.0), |(a, b), &i| (a + g[i as usize], b + h[i as usize]));
    let min_h = (p.min_leaf * h0).max(1e-9);
    let mut tree = Tree { nodes: vec![Node { value: -g0 / (h0 + p.lambda) * lr, split: None }] };
    // Nodes still to split: (node index, rows, G, H, depth).
    let mut open = vec![(0usize, rows, g0, h0, 0usize)];
    while let Some((at, rows, gs, hs, depth)) = open.pop() {
        if depth >= p.depth || rows.len() < 2 || hs < 2.0 * min_h {
            continue;
        }
        let Some(best) = best_split(cols, nb, g, h, &rows, gs, hs, min_h, p.lambda) else { continue };
        let col = &cols[best.feature];
        let goes_left = |b: u8| if b == MISSING { best.missing_left } else { b <= best.bin };
        let (left, right): (Vec<u32>, Vec<u32>) = rows.iter().partition(|&&i| goes_left(col[i as usize]));
        let sum = |r: &[u32]| r.iter().fold((0.0, 0.0), |(a, b), &i| (a + g[i as usize], b + h[i as usize]));
        let ((gl, hl), (gr, hr)) = (sum(&left), sum(&right));
        gain[best.feature] += best.gain;
        let li = tree.nodes.len();
        tree.nodes.push(Node { value: -gl / (hl + p.lambda) * lr, split: None });
        tree.nodes.push(Node { value: -gr / (hr + p.lambda) * lr, split: None });
        let cut = binner.cuts[best.feature].get(best.bin as usize).copied().unwrap_or(f32::INFINITY);
        tree.nodes[at].split = Some((best.feature as u16, cut, best.missing_left, li as u32, li as u32 + 1));
        open.push((li + 1, right, gr, hr, depth + 1));
        open.push((li, left, gl, hl, depth + 1));
    }
    tree
}

#[allow(clippy::too_many_arguments)]
fn best_split(cols: &[Vec<u8>], nb: usize, g: &[f64], h: &[f64], rows: &[u32], gs: f64, hs: f64, min_h: f64, lambda: f64) -> Option<Split> {
    let parent = score(gs, hs, lambda);
    let mut best: Option<Split> = None;
    let mut hist = vec![Cell::default(); nb + 1];
    for (f, col) in cols.iter().enumerate() {
        hist.iter_mut().for_each(|c| *c = Cell::default());
        for &i in rows {
            let b = col[i as usize];
            let slot = if b == MISSING { nb } else { b as usize };
            hist[slot].g += g[i as usize];
            hist[slot].h += h[i as usize];
        }
        let miss = hist[nb];
        let (mut gl, mut hl) = (0.0, 0.0);
        for (b, cell) in hist.iter().enumerate().take(nb.saturating_sub(1)) {
            gl += cell.g;
            hl += cell.h;
            for missing_left in [false, true] {
                let (g_l, h_l) = if missing_left { (gl + miss.g, hl + miss.h) } else { (gl, hl) };
                let (g_r, h_r) = (gs - g_l, hs - h_l);
                if h_l < min_h || h_r < min_h {
                    if miss.h == 0.0 {
                        break;
                    }
                    continue;
                }
                let gain = score(g_l, h_l, lambda) + score(g_r, h_r, lambda) - parent;
                if gain > 1e-12 && best.as_ref().is_none_or(|s| gain > s.gain) {
                    best = Some(Split { gain, feature: f, bin: b as u8, missing_left });
                }
                if miss.h == 0.0 {
                    break;
                }
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn logloss(m: &Gbdt, x: &[Vec<f32>], y: &[bool]) -> f64 {
        x.iter().zip(y).map(|(r, &yi)| {
            let p = m.predict(r).clamp(1e-9, 1.0 - 1e-9);
            -(if yi { p.ln() } else { (1.0 - p).ln() })
        }).sum::<f64>() / x.len() as f64
    }

    /// y = 1 when x0 > 0.5 (with 10% noise); x1 is noise; x2 is missing half the time and, where present, says y too.
    fn data(n: usize, seed: u64) -> (Vec<Vec<f32>>, Vec<bool>) {
        let mut r = Rng(seed | 1);
        let mut x = Vec::new();
        let mut y = Vec::new();
        for _ in 0..n {
            let a = r.unit() as f32;
            let b = r.unit() as f32;
            let mut yi = a > 0.5;
            if r.unit() < 0.1 {
                yi = !yi;
            }
            let c = if r.unit() < 0.5 { f32::NAN } else if yi { 1.0 } else { 0.0 };
            x.push(vec![a, b, c]);
            y.push(yi);
        }
        (x, y)
    }

    #[test]
    fn it_learns_a_step_and_ignores_noise() {
        let (x, y) = data(4000, 3);
        let w = vec![1.0; x.len()];
        let m = Gbdt::fit(&x, &y, &w, 3, &Params::default());
        let (tx, ty) = data(2000, 99);
        let base = {
            let r = ty.iter().filter(|v| **v).count() as f64 / ty.len() as f64;
            -(r * r.ln() + (1.0 - r) * (1.0 - r).ln())
        };
        let ll = logloss(&m, &tx, &ty);
        assert!(ll < base * 0.7, "out-of-sample logloss {ll} against the base rate's {base}");
        assert!(m.predict(&[0.9, 0.5, f32::NAN]) > 0.7 && m.predict(&[0.1, 0.5, f32::NAN]) < 0.3);
        // The informative features carry the gain, the noise almost none.
        assert!(m.gain[0] > 5.0 * m.gain[1] && m.gain[2] > m.gain[1], "{:?}", m.gain);
        // Missing values go somewhere sensible: x2 present and 1 says yes even when x0 is ambiguous.
        assert!(m.predict(&[0.5, 0.5, 1.0]) > m.predict(&[0.5, 0.5, 0.0]));
    }

    #[test]
    fn the_same_data_gives_the_same_model() {
        let (x, y) = data(1500, 5);
        let w: Vec<f64> = (0..x.len()).map(|i| 0.5 + (i % 3) as f64 * 0.25).collect();
        let a = Gbdt::fit(&x, &y, &w, 3, &Params::default());
        let b = Gbdt::fit(&x, &y, &w, 3, &Params::default());
        assert_eq!(a, b);
        let c = Gbdt::fit(&x, &y, &w, 3, &Params { seed: 8, ..Params::default() });
        assert_ne!(a, c, "another seed draws other rows");
    }

    #[test]
    fn weights_count() {
        // Same x for all; y = 1 on a quarter of rows, but those rows weigh 3: the weighted base rate is 1/2.
        let x = vec![vec![0.0f32]; 400];
        let y: Vec<bool> = (0..400).map(|i| i % 4 == 0).collect();
        let w: Vec<f64> = y.iter().map(|&v| if v { 3.0 } else { 1.0 }).collect();
        let m = Gbdt::fit(&x, &y, &w, 1, &Params { trees: 5, subsample: 1.0, ..Params::default() });
        assert!((m.predict(&[0.0]) - 0.5).abs() < 1e-6, "{}", m.predict(&[0.0]));
        assert!(m.trees.iter().all(|t| t.nodes.len() == 1), "nothing to split on");
    }

    #[test]
    fn contributions_add_up_and_point_the_right_way() {
        let (x, y) = data(3000, 11);
        let m = Gbdt::fit(&x, &y, &vec![1.0; x.len()], 3, &Params::default());
        for row in [[0.9f32, 0.2, 1.0], [0.1, 0.8, f32::NAN], [0.55, 0.5, 0.0]] {
            let (c, bias) = m.contributions(&row);
            assert!((c.iter().sum::<f64>() + bias - m.raw(&row)).abs() < 1e-9);
        }
        let (c, _) = m.contributions(&[0.95, 0.5, f32::NAN]);
        assert!(c[0] > 0.5 && c[0].abs() > 3.0 * c[1].abs(), "{c:?}");
        let (c, _) = m.contributions(&[0.05, 0.5, f32::NAN]);
        assert!(c[0] < -0.5, "{c:?}");
    }

    #[test]
    fn bins_cut_at_quantiles_and_missing_apart() {
        let x: Vec<Vec<f32>> = (0..100).map(|i| vec![i as f32, 1.0, f32::NAN]).collect();
        let b = Binner::fit(&x, 3, 4);
        assert_eq!(b.cuts[0], vec![25.0, 50.0, 75.0]);
        assert!(b.cuts[1].is_empty() && b.cuts[2].is_empty(), "a constant or empty column has no cut");
        assert_eq!((b.bin(0, 0.0), b.bin(0, 25.0), b.bin(0, 99.0), b.bin(0, f32::NAN)), (0, 1, 3, MISSING));
    }
}
