//! The shortlist mode's matrix: rows the screens, columns the entry models
//! (with their exits), each cell one pair's book; and the **multiple-testing
//! correction** its verdicts are judged by.
//!
//! Dozens of pairs tested on the same history: some look good by luck alone.
//! With the usual 90% interval, a pair with no edge at all still shows its
//! whole interval above zero 5% of the time, so N pairs give about 0.05·N
//! false "edges". The matrix therefore judges a pair by:
//!
//! 1. **Enough trades**: at least `minTrades` (50 by default) to be judged.
//! 2. **A one-sided test, corrected (Holm, 1979)**: each judged pair's
//!    expectancy over its day-clustered bootstrap standard error gives z and a
//!    one-sided p-value (H0: expectancy ≤ 0, normal approximation of the
//!    bootstrap distribution). Holm's step-down procedure over the m judged
//!    pairs (sorted by p: the k-th passes while p ≤ α/(m−k+1), α the family's
//!    0.05) controls the chance of even one false edge among them at 5%.
//! 3. **An adjusted interval** shown beside the plain one: Bonferroni's, the
//!    expectancy ± z(1 − α/m) standard errors (with α = 0.05 a two-sided
//!    90% interval widened for m tests). Holm passes a pair whenever this
//!    interval's low end is above zero, and sometimes a little more.
//! 4. **Out-of-sample confirmation**: an edge also needs at least
//!    [`MIN_OOS_TRADES`] trades in the held-out latest part and a positive
//!    expectancy there.
//!
//! Only a pair that passes all four is an *edge*.

use serde::{Deserialize, Serialize};

use crate::run::VariantResult;
use crate::stats::{MIN_OOS_TRADES, Summary, Verdict};

/// A screen as a row.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowInfo {
    pub id: String,
    pub name: String,
    pub group: String,
    /// Sessions whose list had a tradeable name, and the average names on those days.
    pub days_with_names: usize,
    pub avg_names: f64,
    /// With `strongest` set: the screen this row is of, and which part of its list it trades. Other runs: none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<crate::config::Part>,
}

/// An entry model with one exit as a column.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColInfo {
    pub id: String,
    pub model: String,
    pub exit: Option<String>,
    pub label: String,
    /// The stress test its book ran with (the run's and the model's, the stricter), in words; none: the default fills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stress: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cell {
    /// The pair's id (`{row}~{col}`): its full result is read by it.
    pub pair: String,
    pub row: usize,
    pub col: usize,
    pub trades: usize,
    pub win_rate: f64,
    pub expectancy_r: f64,
    /// Net ₹ after every cost, the whole period (the average trade: `net ÷ trades`).
    pub net: f64,
    /// The average trade's costs (charges, interest and slippage) in R. Old runs: none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_r: Option<f64>,
    pub ci90: Option<[f64; 2]>,
    /// The Bonferroni-adjusted interval (judged pairs only).
    pub ci_adj: Option<[f64; 2]>,
    /// One-sided p-value of "expectancy ≤ 0", from the bootstrap's standard error.
    pub p_value: Option<f64>,
    /// Passed Holm's step-down at the family's α.
    pub holm: bool,
    pub in_expectancy_r: f64,
    pub oos_trades: usize,
    pub oos_expectancy_r: f64,
    pub verdict: Verdict,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Matrix {
    pub rows: Vec<RowInfo>,
    pub cols: Vec<ColInfo>,
    pub cells: Vec<Cell>,
    /// Pairs run, and those with enough trades to be judged (the m of the correction).
    pub pairs: usize,
    pub judged: usize,
    pub min_trades: usize,
    pub family_alpha: f64,
    /// About this many judged pairs would show a whole 90% interval above zero by luck alone (5% of them).
    pub expected_false: f64,
    /// Judged pairs whose plain 90% interval is above zero, before the correction.
    pub naive_edges: usize,
    pub edges: usize,
    /// The method, in a sentence.
    pub method: String,
    /// With `strongest` set: whether strength ordered the trades ([`crate::strongest`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strength: Option<crate::strongest::StrengthReport>,
}

/// The standard normal's upper tail, 1 − Φ(z) (erfc by Numerical Recipes' Chebyshev fit, |error| < 1.2e-7).
pub fn upper_tail(z: f64) -> f64 {
    let x = z / std::f64::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.5 * x.abs());
    let y = t * (-x * x - 1.265_512_23 + t * (1.000_023_68 + t * (0.374_091_96 + t * (0.096_784_18 + t * (-0.186_288_06 + t * (0.278_868_07 + t * (-1.135_203_98 + t * (1.488_515_87 + t * (-0.822_152_23 + t * 0.170_872_77))))))))).exp();
    let erfc = if x >= 0.0 { y } else { 2.0 - y };
    0.5 * erfc
}

/// The standard normal's quantile Φ⁻¹(p) (Acklam's rational fit, refined by one Halley step).
pub fn normal_quantile(p: f64) -> f64 {
    if p <= 0.0 {
        return f64::NEG_INFINITY;
    }
    if p >= 1.0 {
        return f64::INFINITY;
    }
    const A: [f64; 6] = [-3.969_683_028_665_376e1, 2.209_460_984_245_205e2, -2.759_285_104_469_687e2, 1.383_577_518_672_69e2, -3.066_479_806_614_716e1, 2.506_628_277_459_239];
    const B: [f64; 5] = [-5.447_609_879_822_406e1, 1.615_858_368_580_409e2, -1.556_989_798_598_866e2, 6.680_131_188_771_972e1, -1.328_068_155_288_572e1];
    const C: [f64; 6] = [-7.784_894_002_430_293e-3, -3.223_964_580_411_365e-1, -2.400_758_277_161_838, -2.549_732_539_343_734, 4.374_664_141_464_968, 2.938_163_982_698_783];
    const D: [f64; 4] = [7.784_695_709_041_462e-3, 3.224_671_290_700_398e-1, 2.445_134_137_142_996, 3.754_408_661_907_416];
    let lo = 0.024_25;
    let x = if p < lo {
        let q = (-2.0 * p.ln()).sqrt();
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5]) / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    } else if p <= 1.0 - lo {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    } else {
        let q = (-2.0 * (1.0 - p).ln()).sqrt();
        -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5]) / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    };
    // One Halley step on Φ(x) − p.
    let e = (1.0 - upper_tail(x)) - p;
    let u = e * (2.0 * std::f64::consts::PI).sqrt() * (x * x / 2.0).exp();
    x - u / (1.0 + x * u / 2.0)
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

fn r(x: f64) -> String {
    format!("{x:+.2}R")
}

/// A one-sided p-value of "`estimate` ≤ 0" from its bootstrap standard error. With none (the bootstrap
/// off, or everything on one day: one cluster) there is nothing to test with: 1, never a free pass.
pub fn p_value(estimate: f64, se: Option<f64>) -> f64 {
    se.filter(|se| se.is_finite() && *se > 0.0).map_or(1.0, |se| upper_tail(estimate / se))
}

/// What was tested together, in words: `39 pairs`, `9 pairs and 4 strength comparisons`.
pub fn family(judged: usize, extra: usize) -> String {
    if extra == 0 { format!("{judged} pairs") } else { format!("{judged} pairs and {extra} strength comparison{}", if extra == 1 { "" } else { "s" }) }
}

/// A pair's verdict with the correction: see the module's head. `tested`: the family, in words.
pub fn verdict(all: &Summary, ins: &Summary, oos: &Summary, min_trades: usize, adj: Option<[f64; 2]>, holm_pass: bool, tested: &str) -> Verdict {
    let v = |kind: &str, text: String| Verdict { kind: kind.into(), text };
    let ci = all.ci90.map(|[lo, hi]| format!(" (90% CI {}…{})", r(lo), r(hi))).unwrap_or_default();
    let adj_txt = adj.map(|[lo, hi]| format!("; corrected for {tested} {}…{}", r(lo), r(hi))).unwrap_or_default();
    let halves = format!("in-sample {} over {}, out-of-sample {} over {}", r(ins.expectancy_r), ins.trades, r(oos.expectancy_r), oos.trades);
    if all.trades < min_trades {
        return v("insufficient", format!("Not enough trades to judge: {} (at least {min_trades} needed); {}/trade so far.", all.trades, r(all.expectancy_r)));
    }
    if all.expectancy_r <= 0.0 || all.ci90.is_some_and(|c| c[1] < 0.0) {
        return v("noEdge", format!("No edge: {} trades, {}/trade{ci} after costs; {halves}.", all.trades, r(all.expectancy_r)));
    }
    if oos.trades < MIN_OOS_TRADES {
        return v("inconclusive", format!("Inconclusive: {}/trade over {} trades{ci}, but only {} out-of-sample trades (at least {MIN_OOS_TRADES} needed); {halves}.", r(all.expectancy_r), all.trades, oos.trades));
    }
    if oos.expectancy_r <= 0.0 {
        return v("decays", format!("Does not hold out of sample: {halves}; {}/trade{ci}.", r(all.expectancy_r)));
    }
    if !holm_pass {
        return v("inconclusive", format!("Could be luck: {}/trade over {} trades{ci}{adj_txt}: not enough after testing {tested} together; {halves}.", r(all.expectancy_r), all.trades));
    }
    v("edge", format!("Edge after the correction: {} trades, {}/trade{ci}{adj_txt}; {halves}.", all.trades, r(all.expectancy_r)))
}

/// The matrix of a run's pairs (`results[i]` is pair `cells[i]`'s, `at[i]` its row and column),
/// each pair's verdict replaced by the corrected one.
pub fn build(rows: Vec<RowInfo>, cols: Vec<ColInfo>, results: &mut [VariantResult], at: &[(usize, usize)], min_trades: usize, alpha: f64) -> Matrix {
    build_with(rows, cols, results, at, min_trades, alpha, &[]).0
}

/// [`build`] with other tests' p-values (`extra`: the strength comparisons) in the same family: Holm's
/// correction counts the pairs and them together. And which of them passed.
pub fn build_with(rows: Vec<RowInfo>, cols: Vec<ColInfo>, results: &mut [VariantResult], at: &[(usize, usize)], min_trades: usize, alpha: f64, extra: &[f64]) -> (Matrix, Vec<bool>) {
    let judged_idx: Vec<usize> = (0..results.len()).filter(|&i| results[i].summary.trades >= min_trades).collect();
    let judged = judged_idx.len();
    let m = judged + extra.len();
    let tested = family(judged, extra.len());
    let ps: Vec<f64> = judged_idx.iter().map(|&i| p_value(results[i].summary.expectancy_r, results[i].summary.se_r)).chain(extra.iter().copied()).collect();
    let pass = holm(&ps, alpha);
    let z_adj = if m > 0 { normal_quantile(1.0 - alpha / m as f64) } else { 0.0 };
    let mut cells = Vec::with_capacity(results.len());
    let (mut naive, mut edges) = (0, 0);
    for (i, res) in results.iter_mut().enumerate() {
        let j = judged_idx.iter().position(|&x| x == i);
        let s = &res.summary;
        let adj = j.and(s.se_r).map(|se| [s.expectancy_r - z_adj * se, s.expectancy_r + z_adj * se]);
        let holm_pass = j.is_some_and(|j| pass[j]);
        if j.is_some() && s.ci90.is_some_and(|c| c[0] > 0.0) {
            naive += 1;
        }
        let v = verdict(s, &res.in_sample, &res.out_sample, min_trades, adj, holm_pass, &tested);
        edges += (v.kind == "edge") as usize;
        res.verdict = v.clone();
        cells.push(Cell {
            pair: res.id.clone(),
            row: at[i].0,
            col: at[i].1,
            trades: s.trades,
            win_rate: s.win_rate,
            expectancy_r: s.expectancy_r,
            net: s.net,
            cost_r: s.cost_r,
            ci90: s.ci90,
            ci_adj: adj,
            p_value: j.map(|j| ps[j]),
            holm: holm_pass,
            in_expectancy_r: res.in_sample.expectancy_r,
            oos_trades: res.out_sample.trades,
            oos_expectancy_r: res.out_sample.expectancy_r,
            verdict: v,
        });
    }
    let matrix = Matrix {
        rows,
        cols,
        cells,
        pairs: results.len(),
        judged,
        min_trades,
        family_alpha: alpha,
        expected_false: 0.05 * judged as f64,
        naive_edges: naive,
        edges,
        method: format!(
            "Each pair with at least {min_trades} trades is tested one-sided (expectancy over its day-clustered bootstrap standard error); Holm's step-down over the {} keeps the chance of any false edge at {:.0}%; the corrected interval is Bonferroni's (±{z_adj:.2} standard errors); an edge also needs at least {MIN_OOS_TRADES} out-of-sample trades with a positive expectancy. Pairs share trades (one screen under several exits, overlapping screens): Holm holds whatever the overlap, but two passing neighbours are one finding, not two confirmations, and the out-of-sample part is also inside the whole-period test.",
            if extra.is_empty() { format!("{judged} judged pairs") } else { format!("{tested} judged") },
            alpha * 100.0
        ),
        strength: None,
    };
    (matrix, pass[judged..].to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_normal_tail_and_quantile() {
        assert!((upper_tail(0.0) - 0.5).abs() < 1e-7);
        assert!((upper_tail(1.644_853_6) - 0.05).abs() < 1e-6);
        assert!((upper_tail(-1.959_964) - 0.975).abs() < 1e-6);
        assert!((normal_quantile(0.95) - 1.644_853_6).abs() < 1e-6);
        assert!((normal_quantile(1.0 - 0.05 / 200.0) - 3.480_756).abs() < 1e-4, "{}", normal_quantile(1.0 - 0.05 / 200.0));
        for p in [1e-6, 0.01, 0.3, 0.5, 0.77, 0.999] {
            assert!(((1.0 - upper_tail(normal_quantile(p))) - p).abs() < 1e-7 * p.max(1e-3) * 10.0, "{p}");
        }
    }

    #[test]
    fn holm_by_hand() {
        // m = 4, α = 0.05: thresholds 0.0125, 0.0167, 0.025, 0.05 in p order.
        assert_eq!(holm(&[0.01, 0.04, 0.03, 0.005], 0.05), [true, false, false, true], "0.005, 0.01 pass; 0.03 > 0.025 stops it");
        assert_eq!(holm(&[0.01, 0.012, 0.02, 0.04], 0.05), [true, true, true, true]);
        assert_eq!(holm(&[0.02, 0.001], 0.05), [true, true], "0.001 ≤ 0.025, then 0.02 ≤ 0.05");
        assert_eq!(holm(&[0.03, 0.03], 0.05), [false, false], "0.03 > 0.025 stops it at the first");
    }

    fn res(id: &str, n: usize, e: f64, se: f64, oos_n: usize, oos_e: f64) -> VariantResult {
        let s = Summary { trades: n, expectancy_r: e, se_r: Some(se), ci90: Some([e - 1.645 * se, e + 1.645 * se]), ..Summary::default() };
        VariantResult { id: id.into(), summary: s, in_sample: Summary { trades: n - oos_n, expectancy_r: e, ..Summary::default() }, out_sample: Summary { trades: oos_n, expectancy_r: oos_e, ..Summary::default() }, ..VariantResult::default() }
    }

    #[test]
    fn luck_among_many_pairs_is_not_an_edge() {
        // 40 pairs; one with z = 2.2 (p ≈ 0.014: an "edge" alone at 90%), one with z = 5.
        let mut rs: Vec<VariantResult> = (0..40).map(|i| res(&format!("p{i}"), 200, 0.0, 0.1, 60, 0.0)).collect();
        rs[3] = res("lucky", 200, 0.22, 0.1, 60, 0.1);
        rs[7] = res("real", 400, 0.5, 0.1, 120, 0.4);
        rs[9] = res("thin", 20, 2.0, 0.3, 6, 1.0);
        rs[11] = res("fades", 300, 0.6, 0.1, 90, -0.2);
        let at: Vec<(usize, usize)> = (0..40).map(|i| (i, 0)).collect();
        let m = build(vec![], vec![], &mut rs, &at, 50, 0.05);
        assert_eq!(m.judged, 39, "the thin one is not judged");
        assert!((m.expected_false - 1.95).abs() < 1e-9);
        let kind = |id: &str| m.cells.iter().find(|c| c.pair == id).unwrap().verdict.kind.clone();
        assert_eq!(kind("lucky"), "inconclusive");
        assert!(m.cells[3].ci90.unwrap()[0] > 0.0 && m.cells[3].ci_adj.unwrap()[0] < 0.0, "plain interval above zero, corrected one not");
        assert_eq!(kind("real"), "edge");
        assert_eq!(kind("thin"), "insufficient");
        assert_eq!(kind("fades"), "decays");
        assert_eq!(m.edges, 1);
        assert_eq!(m.naive_edges, 3, "lucky, real and fades look like edges before the correction");
        // The pair's own result carries the corrected verdict.
        assert_eq!(rs[3].verdict.kind, "inconclusive");
        assert!(rs[3].verdict.text.contains("39 pairs"), "{}", rs[3].verdict.text);
    }

    #[test]
    fn a_pair_without_a_standard_error_never_passes() {
        // The bootstrap off (or every trade on one day): no SE. A large positive expectancy
        // must not be read as p = 0 and passed through Holm untested.
        let mut lucky = res("nose", 200, 0.8, 0.1, 60, 0.5);
        lucky.summary.se_r = None;
        lucky.summary.ci90 = None;
        let mut zero = res("zero", 200, 0.8, 0.1, 60, 0.5);
        zero.summary.se_r = Some(0.0);
        let mut rs = vec![lucky, zero, res("real", 400, 0.5, 0.1, 120, 0.4)];
        let m = build(vec![], vec![], &mut rs, &[(0, 0), (1, 0), (2, 0)], 50, 0.05);
        assert_eq!(m.cells[0].p_value, Some(1.0));
        assert_eq!(m.cells[1].p_value, Some(1.0));
        assert!(!m.cells[0].holm && !m.cells[1].holm);
        assert_eq!(m.cells[0].verdict.kind, "inconclusive");
        assert_eq!(m.cells[2].verdict.kind, "edge");
        assert_eq!(m.edges, 1);
    }
}
