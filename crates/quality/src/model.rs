//! Training, validation and scoring.
//!
//! 1. The labelled events ([`crate::dataset`]) get **uniqueness weights**
//!    ([`crate::cv::uniqueness`], by stock).
//! 2. **Walk-forward folds**, purged and embargoed ([`crate::cv::walk_forward`],
//!    6 blocks, 10 sessions' embargo): each later block is scored by trees
//!    trained on the blocks before it alone. The screen's record (feature 18)
//!    is worked out from each fold's training events only.
//! 3. The out-of-fold scores give the **AUC**, the **lift** (each fold's events
//!    cut into fifths by score, then pooled: the top fifth's hit rate, forward
//!    10-session return and net R against the bottom fifth's and all events')
//!    and, once calibrated, the **reliability** table and the **Quality
//!    filter** check (per screen: every event against those with Quality ≥ X,
//!    net R with Edge Lab's costs).
//! 4. **Calibration**: isotonic regression of the outcome on the out-of-fold
//!    probability. For the report each fold is calibrated by a map fitted on
//!    the other folds (cross-fitting: its own outcomes never shape its own
//!    numbers); the served map is fitted on every fold.
//! 5. The served trees are trained on every labelled event.
//!
//! **The verdict**, said plainly on the page: *lift* when the out-of-fold AUC
//! is at least 0.53, the top fifth hit at least 3 points more often than all
//! events, its net R was better than all events', and it beat all events in
//! at least 60% of the folds; *too few* under 600 labelled events or 300
//! scored out of fold; else *no lift*, and the Screener hides the column.
//!
//! Fixed settings, nothing tuned on the folds (tuning on them would make the
//! out-of-fold numbers look better than the future will be).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::calibrate::{Bin, Isotonic, auc, reliability};
use crate::cv::{Span, uniqueness, walk_forward};
use crate::dataset::{Dataset, Event};
use crate::explain;
use crate::features::{F, NAMES, P_UP, SCREEN_REC, STATE};
use crate::gbdt::{Gbdt, Params};
use crate::label::Barrier;

/// Moves when the features, labels or model change shape: a kept model of another version is retrained.
pub const VERSION: u32 = 2;

/// How the model is trained and judged.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    pub folds: usize,
    pub embargo: u32,
    pub params: Params,
    pub barrier: Barrier,
    /// Smoothing of the screen's record toward the overall rate, in events' weight.
    pub record_prior: f64,
    pub min_labelled: usize,
    pub min_scored: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self { folds: 6, embargo: 10, params: Params::default(), barrier: Barrier::default(), record_prior: 50.0, min_labelled: 600, min_scored: 300 }
    }
}

/// Hit rate, return and net R of a group of setups.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cell {
    pub n: usize,
    /// Percent that reached the upper barrier first.
    pub hit: f64,
    /// The mean forward 10-session return, percent.
    pub ret: f64,
    /// The mean net R with costs, and how many could be sized.
    pub r: Option<f64>,
}

impl Cell {
    fn of<'a>(evs: impl Iterator<Item = &'a Event>) -> Cell {
        let (mut n, mut hits, mut ret, mut rs, mut rn) = (0usize, 0usize, 0.0, 0.0, 0usize);
        for e in evs {
            let Some(y) = e.y else { continue };
            n += 1;
            hits += usize::from(y.hit);
            ret += f64::from(y.ret);
            if let Some(r) = y.r {
                rs += f64::from(r);
                rn += 1;
            }
        }
        let k = n.max(1) as f64;
        Cell { n, hit: round(hits as f64 / k * 100.0, 1), ret: round(ret / k, 2), r: (rn > 0).then(|| round(rs / rn as f64, 3)) }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FoldInfo {
    /// The test block's first and last list days.
    pub from: i64,
    pub to: i64,
    pub train: usize,
    pub test: usize,
    pub purged: usize,
    pub auc: Option<f64>,
    /// The top fifth's hit rate and all test events', percent.
    pub top_hit: f64,
    pub all_hit: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Quintile {
    /// `Top 20%` … `Bottom 20%`, `All`.
    pub label: String,
    #[serde(flatten)]
    pub cell: Cell,
}

/// One screen's Quality filter check.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterRow {
    /// A screen id, or `all` for every screen.
    pub screen: String,
    pub all: Cell,
    /// With Quality ≥ each threshold (in [`Report::thresholds`]' order).
    pub by: Vec<Cell>,
    /// Per threshold: the net R clearly better (or worse) than the rest of the screen's setups, after allowing for
    /// every cell of the table being looked at (Bonferroni): +1 better, −1 worse, 0 could be chance.
    #[serde(default)]
    pub sure: Vec<i8>,
}

/// What `/api/quality/report` answers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub version: u32,
    /// `lift`, `no-lift` or `too-few`.
    pub verdict: String,
    /// One plain sentence for the page, and a second with the caveat.
    pub headline: String,
    pub note: String,
    /// The list days the events span, and the last day whose outcome is known.
    pub from: Option<i64>,
    pub to: Option<i64>,
    pub events: usize,
    pub seen: usize,
    pub keep_rate: f64,
    pub scored: usize,
    /// Percent of all labelled events that hit.
    pub base_rate: f64,
    pub auc: Option<f64>,
    pub folds: Vec<FoldInfo>,
    pub reliability: Vec<Bin>,
    pub lift: Vec<Quintile>,
    pub thresholds: Vec<f64>,
    pub filter: Vec<FilterRow>,
    /// Each feature's share of the served trees' split gain, percent, largest first.
    pub importance: Vec<(String, f64)>,
    pub barrier: Option<Barrier>,
    pub params: Option<Params>,
    /// Labelled setups left out because they came before the market regime's first reading (its features would
    /// have been missing only then, standing in for the date); the regime's first day when that was done.
    #[serde(default)]
    pub before_regime: usize,
    #[serde(default)]
    pub regime_from: Option<i64>,
    /// The market regime's features were left out altogether: its readings start too late to cut the setups to them.
    #[serde(default)]
    pub regime_unused: bool,
    /// The z a filter cell's gap must pass to be called clear (one-sided 5% over the table's comparisons).
    #[serde(default)]
    pub filter_z: Option<f64>,
}

/// The served model.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub version: u32,
    pub trees: Gbdt,
    pub calibration: Isotonic,
    /// Each screen's record (feature 18), and the overall rate for a screen not seen.
    pub records: Vec<(String, f64)>,
    pub prior: f64,
    /// Whether the check found lift: the page shows Quality only then.
    pub lift: bool,
    pub base_rate: f64,
}

fn round(x: f64, places: i32) -> f64 {
    let f = 10f64.powi(places);
    (x * f).round() / f
}

/// Each screen's weighted hit rate, smoothed toward the overall rate.
fn records(evs: &[&Event], w: &[f64], n_screens: usize, prior_w: f64) -> (Vec<f64>, f64) {
    let (mut ws, mut ys) = (vec![0.0; n_screens], vec![0.0; n_screens]);
    let (mut tw, mut ty) = (0.0, 0.0);
    for (e, &wi) in evs.iter().zip(w) {
        let y = if e.y.is_some_and(|y| y.hit) { 1.0 } else { 0.0 };
        if let Some(s) = ws.get_mut(e.screen as usize) {
            *s += wi;
            ys[e.screen as usize] += wi * y;
        }
        tw += wi;
        ty += wi * y;
    }
    let prior = if tw > 0.0 { ty / tw } else { 0.0 };
    ((0..n_screens).map(|k| (ys[k] + prior_w * prior) / (ws[k] + prior_w)).collect(), prior)
}

fn rows(evs: &[&Event], rec: &[f64], prior: f64) -> Vec<Vec<f32>> {
    evs.iter()
        .map(|e| {
            let mut x = e.x.to_vec();
            x[SCREEN_REC] = rec.get(e.screen as usize).copied().unwrap_or(prior) as f32;
            x
        })
        .collect()
}

/// The market regime's features before its first reading. They are missing only in the first stretch of history
/// (the regime learns from about a year and a half of days before it reads one), so "missing" would mean "early",
/// and trees would learn the date through them. When the readings cover at least half the labelled setups, the
/// setups before the first reading are left out; else the regime's features are blanked on every setup (the trees
/// then never split on them). Gaps after the first reading are kept missing: they are not tied to the date.
/// Returns the setups kept (and their copies when blanked), how many were left out, the first reading's
/// session, and whether the regime was blanked.
fn regime_cut<'a>(evs: Vec<&'a Event>) -> (Vec<std::borrow::Cow<'a, Event>>, usize, Option<u32>, bool) {
    use std::borrow::Cow;
    let has = |e: &Event| e.x[P_UP].is_finite();
    let Some(first) = evs.iter().filter(|e| has(e)).map(|e| e.t).min() else {
        return (evs.into_iter().map(Cow::Borrowed).collect(), 0, None, false);
    };
    let before = evs.iter().filter(|e| e.t < first).count();
    if before == 0 {
        return (evs.into_iter().map(Cow::Borrowed).collect(), 0, Some(first), false);
    }
    if before * 2 <= evs.len() {
        return (evs.into_iter().filter(|e| e.t >= first).map(Cow::Borrowed).collect(), before, Some(first), false);
    }
    let blank = |e: &Event| {
        let mut c = e.clone();
        c.x[P_UP] = f32::NAN;
        c.x[STATE] = f32::NAN;
        c
    };
    (evs.into_iter().map(|e| Cow::Owned(blank(e))).collect(), 0, None, true)
}

/// The normal quantile for a small upper-tail `p` (Abramowitz & Stegun 26.2.23, within 0.00045).
fn z_upper(p: f64) -> f64 {
    let p = p.clamp(1e-12, 0.5);
    let t = (-2.0 * p.ln()).sqrt();
    t - (2.515_517 + 0.802_853 * t + 0.010_328 * t * t) / (1.0 + 1.432_788 * t + 0.189_269 * t * t + 0.001_308 * t * t * t)
}

/// The mean, variance and count of the net R of `idx`'s events that could be sized.
fn r_stats(evs: &[&Event], idx: impl Iterator<Item = usize>) -> (f64, f64, usize) {
    let v: Vec<f64> = idx.filter_map(|i| evs[i].y.and_then(|y| y.r).map(f64::from)).collect();
    let n = v.len();
    if n < 2 {
        return (0.0, 0.0, n);
    }
    let m = v.iter().sum::<f64>() / n as f64;
    (m, v.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / (n - 1) as f64, n)
}

/// A filter cell against the rest of its screen's setups (Welch's z): +1 clearly better, −1 clearly worse, 0 neither.
fn sure_of(evs: &[&Event], idx: &[usize], keep: &dyn Fn(usize) -> bool, z: f64) -> i8 {
    let (ma, va, na) = r_stats(evs, idx.iter().copied().filter(|&i| keep(i)));
    let (mb, vb, nb) = r_stats(evs, idx.iter().copied().filter(|&i| !keep(i)));
    if na < 30 || nb < 30 {
        return 0;
    }
    let se = (va / na as f64 + vb / nb as f64).sqrt();
    if !(se > 0.0) {
        return 0;
    }
    let d = (ma - mb) / se;
    if d > z {
        1
    } else if d < -z {
        -1
    } else {
        0
    }
}

/// Trains, checks and calibrates. `None` when cancelled.
pub fn train(ds: &Dataset, o: &Options, cancel: &AtomicBool) -> Option<(Model, Report)> {
    let (kept, before_regime, regime_first, regime_unused) = regime_cut(ds.events.iter().filter(|e| e.y.is_some()).collect());
    let evs: Vec<&Event> = kept.iter().map(|c| c.as_ref()).collect();
    let n = evs.len();
    let spans: Vec<Span> = evs.iter().map(|e| Span { t: e.t, start: e.t + 1, end: e.y.map_or(e.t + 1, |y| y.end.max(e.t + 1)) }).collect();
    let groups: Vec<u32> = evs.iter().map(|e| e.stock).collect();
    let w = uniqueness(&spans, &groups);
    let ys: Vec<bool> = evs.iter().map(|e| e.y.is_some_and(|y| y.hit)).collect();
    let n_screens = ds.screens.len();
    let day = |t: u32| ds.days.get(t as usize).copied().unwrap_or(0);
    let mut report = Report {
        version: VERSION,
        from: evs.first().map(|e| day(e.t)),
        to: evs.last().map(|e| day(e.t)),
        events: n,
        seen: ds.seen,
        keep_rate: ds.keep_rate,
        base_rate: round(ys.iter().filter(|v| **v).count() as f64 / n.max(1) as f64 * 100.0, 1),
        barrier: Some(o.barrier),
        params: Some(o.params),
        before_regime,
        regime_from: if before_regime > 0 { regime_first.map(day) } else { None },
        regime_unused,
        ..Report::default()
    };
    // 2. The folds.
    let folds = if n >= o.min_labelled { walk_forward(&spans, o.folds, o.embargo) } else { Vec::new() };
    let mut oof = vec![f64::NAN; n];
    let mut fold_of = vec![usize::MAX; n];
    for (j, f) in folds.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let tr: Vec<&Event> = f.train.iter().map(|&i| evs[i]).collect();
        let tw: Vec<f64> = f.train.iter().map(|&i| w[i]).collect();
        let ty: Vec<bool> = f.train.iter().map(|&i| ys[i]).collect();
        let (rec, prior) = records(&tr, &tw, n_screens, o.record_prior);
        let gb = Gbdt::fit(&rows(&tr, &rec, prior), &ty, &tw, F, &o.params);
        let te: Vec<&Event> = f.test.iter().map(|&i| evs[i]).collect();
        for (&i, x) in f.test.iter().zip(rows(&te, &rec, prior)) {
            oof[i] = gb.predict(&x);
            fold_of[i] = j;
        }
    }
    let scored: Vec<usize> = (0..n).filter(|&i| oof[i].is_finite()).collect();
    report.scored = scored.len();
    // 4. Cross-fitted calibration for the report; the served map on every fold.
    let mut cal = vec![f64::NAN; n];
    for j in 0..folds.len() {
        let others: Vec<usize> = scored.iter().copied().filter(|&i| fold_of[i] != j).collect();
        let iso = Isotonic::fit(&others.iter().map(|&i| oof[i]).collect::<Vec<_>>(), &others.iter().map(|&i| ys[i]).collect::<Vec<_>>(), &others.iter().map(|&i| w[i]).collect::<Vec<_>>());
        for &i in scored.iter().filter(|&&i| fold_of[i] == j) {
            cal[i] = iso.apply(oof[i]);
        }
    }
    let served_cal = Isotonic::fit(&scored.iter().map(|&i| oof[i]).collect::<Vec<_>>(), &scored.iter().map(|&i| ys[i]).collect::<Vec<_>>(), &scored.iter().map(|&i| w[i]).collect::<Vec<_>>());
    // 3. AUC, lift, reliability, the filter.
    report.auc = auc(&scored.iter().map(|&i| oof[i]).collect::<Vec<_>>(), &scored.iter().map(|&i| ys[i]).collect::<Vec<_>>()).map(|a| round(a, 3));
    let mut fifth = vec![usize::MAX; n];
    let mut beats = 0;
    for (j, f) in folds.iter().enumerate() {
        let mut idx: Vec<usize> = f.test.iter().copied().filter(|&i| fold_of[i] == j).collect();
        idx.sort_by(|&a, &b| oof[a].total_cmp(&oof[b]).then(a.cmp(&b)));
        let m = idx.len();
        for (r, &i) in idx.iter().enumerate() {
            fifth[i] = r * 5 / m.max(1);
        }
        let all = Cell::of(idx.iter().map(|&i| evs[i]));
        let top = Cell::of(idx.iter().filter(|&&i| fifth[i] == 4).map(|&i| evs[i]));
        beats += usize::from(top.hit > all.hit);
        let (from, to) = (f.test.iter().map(|&i| day(evs[i].t)).min().unwrap_or(0), f.test.iter().map(|&i| day(evs[i].t)).max().unwrap_or(0));
        report.folds.push(FoldInfo {
            from,
            to,
            train: f.train.len(),
            test: f.test.len(),
            purged: f.purged,
            auc: auc(&idx.iter().map(|&i| oof[i]).collect::<Vec<_>>(), &idx.iter().map(|&i| ys[i]).collect::<Vec<_>>()).map(|a| round(a, 3)),
            top_hit: top.hit,
            all_hit: all.hit,
        });
    }
    const FIFTHS: [&str; 5] = ["Bottom 20%", "Next 20%", "Middle 20%", "Next 20%", "Top 20%"];
    for q in (0..5).rev() {
        report.lift.push(Quintile { label: FIFTHS[q].to_string(), cell: Cell::of(scored.iter().filter(|&&i| fifth[i] == q).map(|&i| evs[i])) });
    }
    let all_scored = Cell::of(scored.iter().map(|&i| evs[i]));
    report.lift.push(Quintile { label: "All".into(), cell: all_scored.clone() });
    report.reliability = reliability(&scored.iter().map(|&i| cal[i]).collect::<Vec<_>>(), &scored.iter().map(|&i| ys[i]).collect::<Vec<_>>(), 10).into_iter().map(|b| Bin { predicted: round(b.predicted, 1), actual: round(b.actual, 1), ..b }).collect();
    report.thresholds = [20.0, 25.0, 30.0, 35.0, 40.0, 50.0, 60.0].into_iter().filter(|&x| scored.iter().filter(|&&i| cal[i] * 100.0 >= x).count() >= 30).collect();
    // Every screen's row and every threshold is a comparison: picking the best-looking cell from the lot would find
    // one by chance. A cell is called clear only past the one-sided 5% z for all of them together (Bonferroni).
    let mut rows_idx: Vec<(String, Vec<usize>)> = vec![("all".into(), scored.clone())];
    for (k, id) in ds.screens.iter().enumerate() {
        let idx: Vec<usize> = scored.iter().copied().filter(|&i| evs[i].screen as usize == k).collect();
        if idx.len() >= 30 {
            rows_idx.push((id.clone(), idx));
        }
    }
    let tests = (rows_idx.len() * report.thresholds.len()).max(1);
    let z = z_upper(0.05 / tests as f64);
    report.filter_z = Some(round(z, 2));
    report.filter = rows_idx
        .into_iter()
        .map(|(name, idx)| FilterRow {
            screen: name,
            all: Cell::of(idx.iter().map(|&i| evs[i])),
            by: report.thresholds.iter().map(|&x| Cell::of(idx.iter().filter(|&&i| cal[i] * 100.0 >= x).map(|&i| evs[i]))).collect(),
            sure: report.thresholds.iter().map(|&x| sure_of(&evs, &idx, &|i| cal[i] * 100.0 >= x, z)).collect(),
        })
        .collect();
    // The verdict.
    let top = report.lift.first().map(|q| q.cell.clone()).unwrap_or_default();
    let bottom = report.lift.get(4).map(|q| q.cell.clone()).unwrap_or_default();
    let lift = report.auc.is_some_and(|a| a >= 0.53) && top.hit - all_scored.hit >= 3.0 && top.r.zip(all_scored.r).is_some_and(|(a, b)| a > b) && !folds.is_empty() && beats * 10 >= folds.len() * 6;
    report.verdict = if n < o.min_labelled || report.scored < o.min_scored {
        "too-few"
    } else if lift {
        "lift"
    } else {
        "no-lift"
    }
    .to_string();
    let horizon = o.barrier.horizon;
    (report.headline, report.note) = match report.verdict.as_str() {
        "lift" => (
            format!(
                "It helps: in years it never trained on, the top fifth of setups by Quality reached +2× a normal move first {:.0}% of the time, against {:.0}% for all setups and {:.0}% for the bottom fifth.",
                top.hit, all_scored.hit, bottom.hit
            ),
            "Past results, costs included; a guide to which names to look at first, not a promise. Markets change: the check is run again every week.".to_string(),
        ),
        "too-few" => ("Not enough history yet to judge setups: Quality is not shown.".to_string(), format!("It needs {} setups with a known outcome; it has {}.", o.min_labelled, n)),
        _ => (
            "No reliable edge found: in years it never trained on, high-Quality setups did not do clearly better than the rest, so the Screener does not show Quality.".to_string(),
            format!("Top fifth {:.0}% against {:.0}% for all setups ({} sessions to reach +2× a normal move before −1×). Checked again every week.", top.hit, all_scored.hit, horizon),
        ),
    };
    if before_regime > 0 {
        report.note.push_str(&format!(" The first {before_regime} setups are left out: they came before the market regime's first reading."));
    }
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    // 5. The served trees, on everything.
    let (rec, prior) = records(&evs, &w, n_screens, o.record_prior);
    let gb = Gbdt::fit(&rows(&evs, &rec, prior), &ys, &w, F, &o.params);
    let total: f64 = gb.gain.iter().sum();
    let mut imp: Vec<(String, f64)> = NAMES.iter().zip(&gb.gain).map(|(n, g)| (n.to_string(), if total > 0.0 { round(g / total * 100.0, 1) } else { 0.0 })).collect();
    imp.sort_by(|a, b| b.1.total_cmp(&a.1));
    report.importance = imp;
    let model = Model { version: VERSION, trees: gb, calibration: served_cal, records: ds.screens.iter().cloned().zip(rec).collect(), prior, lift: report.verdict == "lift", base_rate: report.base_rate };
    Some((model, report))
}

/// A setup scored for the page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scored {
    pub symbol: String,
    pub ticker: String,
    pub screen: String,
    pub rank: u16,
    /// Calibrated, percent.
    pub quality: f64,
    /// The reasons for and against, strongest first, and the line the page shows.
    pub reasons: Vec<String>,
    pub against: Vec<String>,
    pub line: String,
}

impl Model {
    fn row(&self, e: &Event, screens: &[String]) -> Vec<f32> {
        let rec: HashMap<&str, f64> = self.records.iter().map(|(s, v)| (s.as_str(), *v)).collect();
        let mut x = e.x.to_vec();
        x[SCREEN_REC] = screens.get(e.screen as usize).and_then(|s| rec.get(s.as_str())).copied().unwrap_or(self.prior) as f32;
        x
    }

    /// The calibrated chance, percent.
    pub fn quality(&self, e: &Event, screens: &[String]) -> f64 {
        let p = self.trees.predict(&self.row(e, screens));
        round(self.calibration.apply(p) * 100.0, 1)
    }

    /// Every event of `ds` scored, with its reasons.
    pub fn score(&self, ds: &Dataset) -> Vec<Scored> {
        ds.events
            .iter()
            .map(|e| {
                let x = self.row(e, &ds.screens);
                let (c, _) = self.trees.contributions(&x);
                let (reasons, against) = explain::reasons(&x, &c, 3, 2, 0.01);
                let st = &ds.stocks[e.stock as usize];
                Scored {
                    symbol: st.symbol.clone(),
                    ticker: st.ticker.clone(),
                    screen: ds.screens.get(e.screen as usize).cloned().unwrap_or_default(),
                    rank: e.rank,
                    quality: self.quality(e, &ds.screens),
                    line: explain::line(&reasons),
                    reasons,
                    against,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dataset::Label;
    use crate::features::*;
    use crate::label::Exit;

    /// A made market of setups: day t, a few stocks a day on a few screens; a hidden rule
    /// (strong RS and pocket pivots in an uptrend) decides who hits, with noise.
    pub fn made(days: u32, per_day: u32, signal: bool, seed: u64) -> Dataset {
        let mut s = seed | 1;
        let mut unit = move || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut events = Vec::new();
        for t in 0..days {
            let up = ((t / 60) % 3) != 2;
            for k in 0..per_day {
                let stock = (t * 7 + k * 13) % 200;
                let mut x = [f32::NAN; F];
                x[RS] = (unit() * 98.0 + 1.0) as f32;
                x[PP_20] = (unit() * 4.0).floor() as f32;
                x[TIGHT] = (2.0 + unit() * 6.0) as f32;
                x[P_UP] = if up { 0.8 } else { 0.1 } as f32;
                x[STATE] = if up { 2.0 } else { 0.0 };
                x[RVOL] = (0.5 + unit() * 2.0) as f32;
                let score = if signal { 0.15 + 0.25 * (x[RS] as f64 / 99.0) + 0.06 * x[PP_20] as f64 + if up { 0.1 } else { -0.1 } } else { 0.3 };
                let hit = unit() < score;
                let held = 1 + (unit() * 9.0) as u32;
                let r = if hit { 1.85 } else if unit() < 0.7 { -1.1 } else { 0.1 };
                events.push(Event { stock, t, screen: (k % 3) as u16, rank: 1, x, y: Some(Label { hit, exit: if hit { Exit::Upper } else { Exit::Lower }, end: t + held, ret: if hit { 4.0 } else { -2.0 }, r: Some(r) }) });
            }
        }
        Dataset { stocks: (0..200).map(|i| tradoor_edgelab::StockInfo { symbol: format!("S{i}_NS"), ticker: format!("S{i}"), sector: None, industry: None }).collect(), screens: vec!["a".into(), "b".into(), "c".into()], days: (0..days as i64 + 20).collect(), events, keep_rate: 1.0, seen: 0 }
    }

    #[test]
    fn a_real_signal_shows_lift_and_calibrates() {
        let ds = made(900, 8, true, 9);
        let (model, rep) = train(&ds, &Options::default(), &AtomicBool::new(false)).unwrap();
        assert_eq!(rep.verdict, "lift", "{rep:#?}");
        assert!(model.lift);
        assert!(rep.auc.unwrap() > 0.6, "{:?}", rep.auc);
        let (top, bottom) = (&rep.lift[0].cell, &rep.lift[4].cell);
        assert!(top.hit > bottom.hit + 15.0, "{top:?} vs {bottom:?}");
        assert_eq!(rep.folds.len(), 5);
        eprintln!("planted signal: AUC {:?}, top fifth {:?}, bottom {:?}, all {:?}, reliability {:?}", rep.auc, top, bottom, rep.lift[5].cell, rep.reliability);
        // Calibrated: each decile's prediction within a few points of what happened.
        let gap = rep.reliability.iter().map(|b| (b.predicted - b.actual).abs()).sum::<f64>() / rep.reliability.len() as f64;
        assert!(gap < 5.0, "{:?}", rep.reliability);
        // The filter: a higher bar, a better hit rate, on every screen's events together.
        let all = &rep.filter[0];
        assert_eq!(all.screen, "all");
        let last = all.by.iter().rev().find(|c| c.n >= 30).unwrap();
        assert!(last.hit > all.all.hit && last.r.unwrap() > all.all.r.unwrap());
        // RS and the market carry the most.
        let names: Vec<&str> = rep.importance.iter().take(3).map(|i| i.0.as_str()).collect();
        assert!(names.contains(&"RS rating"), "{names:?}");
        // Scores: strong setup above a weak one, with reasons that say so.
        let mut strong = ds.events[0].clone();
        strong.x[RS] = 97.0;
        strong.x[PP_20] = 3.0;
        strong.x[P_UP] = 0.8;
        strong.x[STATE] = 2.0;
        let mut weak = strong.clone();
        weak.x[RS] = 5.0;
        weak.x[PP_20] = 0.0;
        weak.x[P_UP] = 0.1;
        weak.x[STATE] = 0.0;
        assert!(model.quality(&strong, &ds.screens) > model.quality(&weak, &ds.screens) + 15.0);
        let one = Dataset { events: vec![strong, weak], ..ds.clone() };
        let sc = model.score(&one);
        assert!(sc[0].reasons.iter().any(|r| r.starts_with("Strong RS")), "{:?}", sc[0]);
        assert!(sc[1].against.iter().any(|r| r.starts_with("Weak RS") || r.starts_with("Market")), "{:?}", sc[1]);
    }

    /// The real scale: ~400,000 events (run with --release --ignored).
    #[test]
    #[ignore]
    fn time_a_full_size_training() {
        let ds = made(1700, 240, true, 1);
        let t = std::time::Instant::now();
        let (_, rep) = train(&ds, &Options::default(), &AtomicBool::new(false)).unwrap();
        eprintln!("{} events: {:?}, AUC {:?}", ds.events.len(), t.elapsed(), rep.auc);
    }

    #[test]
    fn noise_is_called_no_lift() {
        let ds = made(900, 8, false, 4);
        let (model, rep) = train(&ds, &Options::default(), &AtomicBool::new(false)).unwrap();
        assert_eq!(rep.verdict, "no-lift", "{:?} {:?}", rep.auc, rep.lift);
        eprintln!("noise: AUC {:?}, top fifth {:?}, all {:?}", rep.auc, rep.lift[0].cell, rep.lift[5].cell);
        assert!(!model.lift && rep.headline.starts_with("No reliable edge"));
    }

    #[test]
    fn too_little_is_said_and_training_is_deterministic() {
        let ds = made(40, 5, true, 2);
        let (_, rep) = train(&ds, &Options::default(), &AtomicBool::new(false)).unwrap();
        assert_eq!(rep.verdict, "too-few");
        assert!(rep.folds.is_empty());
        let ds = made(400, 6, true, 3);
        let a = train(&ds, &Options::default(), &AtomicBool::new(false)).unwrap();
        let b = train(&ds, &Options::default(), &AtomicBool::new(false)).unwrap();
        assert_eq!(a, b);
        let back: Model = serde_json::from_str(&serde_json::to_string(&a.0).unwrap()).unwrap();
        assert_eq!(back.trees.trees.len(), a.0.trees.trees.len(), "every figure reads back from JSON (an infinity would be written as null)");
        let rep: Report = serde_json::from_str(&serde_json::to_string(&a.1).unwrap()).unwrap();
        assert_eq!((rep.verdict.as_str(), rep.events), (a.1.verdict.as_str(), a.1.events));
        assert_eq!(back.quality(&ds.events[5], &ds.screens), a.0.quality(&ds.events[5], &ds.screens), "kept on disk and read back, the same scores");
    }

    #[test]
    fn a_screens_record_comes_from_training_events_only() {
        let ds = made(300, 6, true, 5);
        let evs: Vec<&Event> = ds.events.iter().collect();
        let w = vec![1.0; evs.len()];
        let (rec, prior) = records(&evs[..900], &w[..900], 3, 50.0);
        let (rec2, _) = records(&evs[..900], &w[..900], 3, 50.0);
        assert_eq!(rec, rec2);
        // Flipping every later outcome leaves the record untouched.
        let mut flipped = ds.clone();
        for e in flipped.events.iter_mut().skip(900) {
            if let Some(y) = e.y.as_mut() {
                y.hit = !y.hit;
            }
        }
        let fe: Vec<&Event> = flipped.events.iter().collect();
        assert_eq!(records(&fe[..900], &w[..900], 3, 50.0), (rec, prior));
    }
}

#[cfg(test)]
mod review_tests {
    use super::tests::made;
    use super::*;
    use crate::features::{P_UP, STATE};

    /// The regime's features missing only early on would stand in for the date: those setups are left out of
    /// training and the check, and a model never sees "missing" as a sign of the period.
    #[test]
    fn setups_before_the_regime_s_first_reading_are_left_out() {
        let mut ds = made(900, 8, true, 9);
        let first = 200;
        for e in ds.events.iter_mut().filter(|e| e.t < first) {
            e.x[P_UP] = f32::NAN;
            e.x[STATE] = f32::NAN;
        }
        let early = ds.events.iter().filter(|e| e.t < first).count();
        let (model, rep) = train(&ds, &Options::default(), &AtomicBool::new(false)).unwrap();
        assert_eq!(rep.before_regime, early);
        assert_eq!(rep.events, ds.events.len() - early);
        assert_eq!(rep.from, Some(i64::from(first)), "the check starts at the first reading");
        assert_eq!(rep.regime_from, Some(i64::from(first)));
        assert!(rep.note.contains("left out"), "{}", rep.note);
        // The served trees never learned a side for a missing reading from the early years: no early event trained them.
        let early_only = Dataset { events: ds.events.iter().filter(|e| e.t < first).cloned().collect(), ..ds.clone() };
        let (_, rep2) = train(&early_only, &Options::default(), &AtomicBool::new(false)).unwrap();
        assert_eq!((rep2.before_regime, rep2.regime_unused), (0, false), "no reading at all: nothing to cut");
        assert!(model.lift);
    }

    /// Readings that start late (most setups before them): the regime is blanked everywhere, every setup kept.
    #[test]
    fn a_late_regime_is_blanked_not_cut() {
        let mut ds = made(600, 6, true, 3);
        for e in ds.events.iter_mut().filter(|e| e.t < 450) {
            e.x[P_UP] = f32::NAN;
            e.x[STATE] = f32::NAN;
        }
        let (model, rep) = train(&ds, &Options::default(), &AtomicBool::new(false)).unwrap();
        assert!(rep.regime_unused && rep.before_regime == 0 && rep.events == ds.events.len());
        let imp: HashMap<String, f64> = rep.importance.iter().cloned().collect();
        assert_eq!((imp["Market uptrend odds"], imp["Market state"]), (0.0, 0.0), "{:?}", rep.importance);
        // Scored today with a reading: the trees ignore it.
        let mut a = ds.events[0].clone();
        a.x[P_UP] = 0.9;
        a.x[STATE] = 2.0;
        let mut b = a.clone();
        b.x[P_UP] = 0.05;
        b.x[STATE] = 0.0;
        assert_eq!(model.quality(&a, &ds.screens), model.quality(&b, &ds.screens));
    }

    /// The per-screen "Quality ≥ X" table: with pure noise, no cell is called clearly better, however many there
    /// are to pick from; with a planted signal the all-screens row's high bars are.
    #[test]
    fn the_filter_table_calls_no_cell_clear_on_noise() {
        let ds = made(900, 8, false, 4);
        let (_, rep) = train(&ds, &Options::default(), &AtomicBool::new(false)).unwrap();
        let cells: usize = rep.filter.iter().map(|f| f.sure.len()).sum();
        assert!(cells >= 4, "{:?}", rep.thresholds);
        assert!(rep.filter.iter().all(|f| f.sure.len() == f.by.len() && f.sure.iter().all(|&s| s <= 0)), "{:?}", rep.filter.iter().map(|f| &f.sure).collect::<Vec<_>>());
        assert!(rep.filter_z.unwrap() > 2.5, "Bonferroni over the cells: {:?}", rep.filter_z);
        let ds = made(900, 8, true, 9);
        let (_, rep) = train(&ds, &Options::default(), &AtomicBool::new(false)).unwrap();
        assert!(rep.filter[0].sure.contains(&1), "{:?}", rep.filter[0]);
    }

    #[test]
    fn the_normal_quantile() {
        assert!((z_upper(0.05) - 1.645).abs() < 0.002);
        assert!((z_upper(0.025) - 1.960).abs() < 0.002);
        assert!((z_upper(0.05 / 100.0) - 3.29).abs() < 0.01);
    }
}
