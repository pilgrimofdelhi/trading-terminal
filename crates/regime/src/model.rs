//! The market regime from the days the server keeps: the inputs, the
//! walk-forward fits, the filtered readings, the out-of-sample check and the
//! report.
//!
//! No look-ahead, by construction:
//! - a fit is made at each month's last trading day on the days up to it, its
//!   inputs standardised by those days' means and spreads alone;
//! - that fit reads the days after it, up to the next month's end, by the
//!   forward filter alone: day `t`'s reading uses days up to `t` only;
//! - a fit already made is kept (cached by the server) and made again only
//!   when the days it was made on change.
//!
//! The forward 20-day figures (NIFTY's, and the 52-week-high stocks') are used
//! only to score the readings afterwards, never as inputs.

use serde::{Deserialize, Serialize};
use tradoor_core::time::{DAY, civil_from_days};

use crate::hmm::{FitOptions, Hmm};

/// Uptrend, choppy, downtrend.
pub const K: usize = 3;
/// The inputs, in the order a fit holds them.
pub const FEATURES: [&str; 7] = [
    "NIFTY 50's 5-day return",
    "NIFTY 50's 20-day volatility (log)",
    "Share of stocks above their 50-day average",
    "Share of stocks above their 200-day average",
    "New 52-week highs less lows, 10-day average",
    "Advancers less decliners, 10-day average",
    "NIFTY 50 against its 200-day average",
];
const D: usize = FEATURES.len();
pub const STATES: [&str; K] = ["up", "choppy", "down"];
pub const LABELS: [&str; K] = ["Uptrend (risk-on)", "Choppy", "Downtrend (risk-off)"];
const SHORT: [&str; K] = ["Uptrend", "Choppy", "Downtrend"];
/// The position-size multiplier suggested in each state.
pub const MULTIPLIER: [f64; K] = [1.0, 0.6, 0.3];
/// The days ahead the check scores a reading on.
pub const AHEAD: usize = 20;

/// One trading day: NIFTY 50's close and the market's breadth counts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Day {
    /// Days since the epoch.
    pub day: i64,
    pub nifty: f64,
    pub stocks: u32,
    pub advancing: u32,
    pub declining: u32,
    pub above50: u32,
    pub of50: u32,
    pub above200: u32,
    pub of200: u32,
    pub highs: u32,
    pub lows: u32,
    /// The stocks at a new 52-week high that day, and their mean return over
    /// the next 20 trading days in percent: for the check only, never an input.
    pub hits: Option<(u32, f64)>,
}

/// A fit made at a month's end, kept so the next build need not make it again.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Fit {
    /// The last day it was made on.
    pub through: i64,
    /// Of every input up to `through`: a fit is made again when they change.
    pub fingerprint: u64,
    /// The inputs' means and spreads over its days, which standardise them.
    pub mean: Vec<f64>,
    pub sd: Vec<f64>,
    /// States in the fixed order: up, choppy, down.
    pub hmm: Hmm,
    pub loglik: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Days before the first fit: the readings start after them.
    pub min_train: usize,
    pub first: FitOptions,
    pub refit: FitOptions,
    /// Make no fit: the kept ones read the days as they are, matched by their last day
    /// alone. For a day still being traded (the server's live reading).
    pub frozen: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { min_train: 375, first: FitOptions { restarts: 8, max_iter: 300, tol: 1e-7, seed: 0 }, refit: FitOptions { restarts: 2, max_iter: 200, tol: 1e-7, seed: 0 }, frozen: false }
    }
}

/// Each day's inputs, where it has enough days behind it (200 for NIFTY's average).
pub fn features(days: &[Day]) -> Vec<Option<[f64; D]>> {
    let n = days.len();
    let lr: Vec<f64> = (0..n).map(|i| if i == 0 { 0.0 } else { (days[i].nifty / days[i - 1].nifty).ln() }).collect();
    let share = |a: u32, of: u32| {
        if of > 0 { f64::from(a) / f64::from(of) } else { 0.0 }
    };
    (0..n)
        .map(|i| {
            let d = &days[i];
            if i < 200 || d.stocks < 20 || d.of50 < 20 || d.of200 < 20 || days[i - 200..=i].iter().any(|x| !(x.nifty > 0.0)) {
                return None;
            }
            let ret5 = (d.nifty / days[i - 5].nifty).ln() * 100.0;
            let w = &lr[i - 19..=i];
            let m = w.iter().sum::<f64>() / 20.0;
            let sd = (w.iter().map(|x| (x - m).powi(2)).sum::<f64>() / 19.0).sqrt();
            let vol = (sd * 252f64.sqrt() * 100.0).max(0.5).ln();
            let ten = &days[i - 9..=i];
            let hl = ten.iter().map(|x| (f64::from(x.highs) - f64::from(x.lows)) / f64::from(x.stocks.max(1))).sum::<f64>() / 10.0;
            let ad = ten.iter().map(|x| (f64::from(x.advancing) - f64::from(x.declining)) / f64::from(x.stocks.max(1))).sum::<f64>() / 10.0;
            let sma200 = days[i - 199..=i].iter().map(|x| x.nifty).sum::<f64>() / 200.0;
            let row = [ret5, vol, share(d.above50, d.of50), share(d.above200, d.of200), hl, ad, (d.nifty / sma200).ln() * 100.0];
            row.iter().all(|x| x.is_finite()).then_some(row)
        })
        .collect()
}

/// Which way a state leans: its mean return less its volatility (standardised).
fn lean(mu: &[f64]) -> f64 {
    mu[0] - mu[1]
}

fn month_of(day: i64) -> i64 {
    let (y, m, _) = civil_from_days(day);
    y * 12 + i64::from(m)
}

fn fnv(h: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(h, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

fn argmax(p: &[f64]) -> usize {
    (0..p.len()).max_by(|&a, &b| p[a].total_cmp(&p[b]).then(b.cmp(&a))).unwrap_or(0)
}

fn standardise(rows: &[[f64; D]], mean: &[f64], sd: &[f64]) -> Vec<Vec<f64>> {
    rows.iter().map(|r| r.iter().zip(mean).zip(sd).map(|((x, m), s)| (x - m) / s).collect()).collect()
}

/// One day's reading: its place in the days given, and up/choppy/down.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub at: usize,
    pub p: [f64; K],
}

/// The fits, made or kept, and every day's out-of-sample reading.
#[derive(Clone, Debug, Default)]
pub struct WalkForward {
    pub fits: Vec<Fit>,
    pub readings: Vec<Reading>,
    /// How many fits were made now rather than taken from the cache.
    pub made: usize,
    /// Inputs ready (days with 200 behind them), and the first of them.
    pub ready: usize,
    pub first_ready: Option<usize>,
}

/// The walk-forward: a fit at each month's end once `min_train` days are
/// ready, each reading the days up to the next month's end by the filter.
pub fn walk_forward(days: &[Day], cache: &[Fit], o: &Options) -> WalkForward {
    let feats = features(days);
    let rows: Vec<(usize, [f64; D])> = feats.iter().enumerate().filter_map(|(i, f)| f.map(|f| (i, f))).collect();
    let mut out = WalkForward { ready: rows.len(), first_ready: rows.first().map(|r| r.0), ..Default::default() };
    if rows.len() <= o.min_train {
        return out;
    }
    let mut prints = Vec::with_capacity(rows.len());
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for (i, f) in &rows {
        h = fnv(h, &days[*i].day.to_le_bytes());
        for x in f {
            h = fnv(h, &x.to_bits().to_le_bytes());
        }
        prints.push(h);
    }
    let raw: Vec<[f64; D]> = rows.iter().map(|r| r.1).collect();
    let ends: Vec<usize> = (o.min_train - 1..rows.len() - 1).filter(|&p| month_of(days[rows[p].0].day) != month_of(days[rows[p + 1].0].day)).collect();
    let mut fitted: Vec<(usize, Fit)> = Vec::new();
    for &e in &ends {
        let through = days[rows[e].0].day;
        if let Some(kept) = cache.iter().find(|f| f.through == through && (o.frozen || f.fingerprint == prints[e])) {
            fitted.push((e, kept.clone()));
            continue;
        }
        if o.frozen {
            continue;
        }
        let window = &raw[..=e];
        let n = window.len() as f64;
        let mean: Vec<f64> = (0..D).map(|f| window.iter().map(|r| r[f]).sum::<f64>() / n).collect();
        let sd: Vec<f64> = (0..D)
            .map(|f| {
                let s = (window.iter().map(|r| (r[f] - mean[f]).powi(2)).sum::<f64>() / n).sqrt();
                if s > 1e-9 { s } else { 1.0 }
            })
            .collect();
        let z = standardise(window, &mean, &sd);
        let (warm, mut opts) = match fitted.last() {
            Some((_, prev)) => (Some(&prev.hmm), o.refit),
            None => (None, o.first),
        };
        opts.seed = through as u64;
        let Some((hmm, loglik)) = Hmm::fit(&z, K, &opts, warm) else {
            continue;
        };
        out.made += 1;
        fitted.push((e, Fit { through, fingerprint: prints[e], mean, sd, hmm: hmm.sorted_by(lean), loglik }));
    }
    for (m, (e, fit)) in fitted.iter().enumerate() {
        let stop = fitted.get(m + 1).map_or(rows.len() - 1, |n| n.0);
        let z = standardise(&raw[..=stop], &fit.mean, &fit.sd);
        let (filtered, _) = fit.hmm.filter(&z);
        for p in e + 1..=stop {
            out.readings.push(Reading { at: rows[p].0, p: [filtered[p][0], filtered[p][1], filtered[p][2]] });
        }
    }
    out.fits = fitted.into_iter().map(|f| f.1).collect();
    out
}

// ---------------------------------------------------------------- the report

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Probs {
    pub up: f64,
    pub choppy: f64,
    pub down: f64,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Today {
    pub state: &'static str,
    pub label: &'static str,
    pub probs: Probs,
    /// Days the most likely state has been the most likely, today included.
    pub days: usize,
    /// How long the state usually lasts, in trading days (1 / (1 − p_ii)).
    pub typical_days: f64,
    /// The chance it is another state five trading days from now.
    pub switch_week: f64,
    /// 0 (all risk-off) to 100 (all risk-on): 50 + 50·(P(up) − P(down)).
    pub score: u8,
    pub multiplier: f64,
    pub headline: String,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Bucket {
    /// `up`, `choppy`, `down`, or `all`.
    pub state: &'static str,
    pub days: usize,
    /// NIFTY 50's mean return over the next 20 trading days, percent.
    pub nifty_avg: Option<f64>,
    /// The share of those days NIFTY 50 was higher 20 days later, percent.
    pub nifty_up_share: Option<f64>,
    /// The 52-week-high stocks' mean return over their next 20 days, percent.
    pub hits_avg: Option<f64>,
    /// How many such stock-days.
    pub hits_count: u32,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Validation {
    pub rows: Vec<Bucket>,
    /// `clear`, `some`, `weak` or `too-few`: how well the uptrend days and the
    /// downtrend days were told apart by what NIFTY did next.
    pub verdict: &'static str,
    pub note: String,
    pub from: Option<i64>,
    pub to: Option<i64>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StateInfo {
    pub state: &'static str,
    pub label: &'static str,
    /// The state's mean 5-day NIFTY return, percent.
    pub ret5_pct: f64,
    /// Its typical NIFTY volatility, annualised percent.
    pub vol_pct: f64,
    /// Its mean share of stocks above their 200-day average, percent.
    pub above200_pct: f64,
    pub typical_days: f64,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub features: Vec<&'static str>,
    pub states: Vec<StateInfo>,
    /// The latest fit's transitions, up/choppy/down to up/choppy/down.
    pub transition: Vec<Vec<f64>>,
    pub refits: usize,
    pub trained_from: Option<i64>,
    pub trained_through: Option<i64>,
    pub out_of_sample_from: Option<i64>,
    pub log_lik: Option<f64>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Multipliers {
    pub up: f64,
    pub choppy: f64,
    pub down: f64,
}

/// What `/api/regime` answers.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// `ready`, or `short` (too little history yet: `note` says how much more).
    pub status: &'static str,
    pub note: Option<String>,
    /// The newest day read, ms.
    pub as_of: Option<i64>,
    pub today: Option<Today>,
    /// `[day ms, NIFTY close, P(up), P(choppy), P(down)]`, oldest first: every out-of-sample day.
    pub history: Vec<(i64, f64, f64, f64, f64)>,
    pub validation: Option<Validation>,
    pub model: Option<ModelInfo>,
    pub multipliers: Multipliers,
}

fn round(x: f64, places: i32) -> f64 {
    let f = 10f64.powi(places);
    (x * f).round() / f
}

/// "~3 days", "~6 weeks", "~4 months".
pub fn duration_words(days: f64) -> String {
    if days < 8.0 {
        format!("~{} days", days.round().max(1.0))
    } else if days < 60.0 {
        format!("~{} weeks", (days / 5.0).round())
    } else if days < 250.0 {
        format!("~{} months", (days / 21.0).round())
    } else {
        // A state the fit has (almost) never seen end: 1 / (1 − p) runs to thousands of days.
        "a year or more".to_string()
    }
}

fn mean(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

fn variance(v: &[f64]) -> f64 {
    let Some(m) = mean(v) else { return 0.0 };
    if v.len() < 2 { 0.0 } else { v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (v.len() - 1) as f64 }
}

/// How each state's days did over the next 20, out of sample.
pub fn validate(days: &[Day], readings: &[Reading]) -> Validation {
    let mut nifty: [Vec<f64>; K] = Default::default();
    let mut hits: [(f64, u32); K] = [(0.0, 0); K];
    let mut scored: Vec<i64> = Vec::new();
    for r in readings {
        let Some(later) = days.get(r.at + AHEAD) else {
            continue;
        };
        let s = argmax(&r.p);
        nifty[s].push((later.nifty / days[r.at].nifty - 1.0) * 100.0);
        if let Some((n, m)) = days[r.at].hits.filter(|h| h.0 > 0 && h.1.is_finite()) {
            hits[s].0 += m * f64::from(n);
            hits[s].1 += n;
        }
        scored.push(days[r.at].day);
    }
    let bucket = |state: &'static str, v: &[f64], h: (f64, u32)| Bucket {
        state,
        days: v.len(),
        nifty_avg: mean(v).map(|m| round(m, 2)),
        nifty_up_share: (!v.is_empty()).then(|| round(v.iter().filter(|x| **x > 0.0).count() as f64 / v.len() as f64 * 100.0, 1)),
        hits_avg: (h.1 > 0).then(|| round(h.0 / f64::from(h.1), 2)),
        hits_count: h.1,
    };
    let mut rows: Vec<Bucket> = (0..K).map(|s| bucket(STATES[s], &nifty[s], hits[s])).collect();
    let all: Vec<f64> = nifty.iter().flatten().copied().collect();
    rows.push(bucket("all", &all, hits.iter().fold((0.0, 0), |a, h| (a.0 + h.0, a.1 + h.1))));
    // Twenty-day windows overlap: about one independent window in twenty days.
    let (up, down) = (&nifty[0], &nifty[2]);
    let (eu, ed) = (up.len() as f64 / AHEAD as f64, down.len() as f64 / AHEAD as f64);
    let (verdict, note) = if eu < 3.0 || ed < 3.0 {
        ("too-few", "Too few uptrend or downtrend days out of sample yet to judge how well the regimes are told apart. Treat the reading as a rough guide.".to_string())
    } else {
        let gap = mean(up).unwrap_or(0.0) - mean(down).unwrap_or(0.0);
        let t = gap / (variance(up) / eu + variance(down) / ed).sqrt().max(1e-9);
        let v = if gap > 0.0 && t >= 2.0 {
            "clear"
        } else if gap > 0.0 && t >= 1.0 {
            "some"
        } else {
            "weak"
        };
        let words = match v {
            "clear" => "Out of sample, NIFTY did clearly better in the 20 days after uptrend readings than after downtrend ones.",
            "some" => "Out of sample, NIFTY did somewhat better after uptrend readings than after downtrend ones, but the gap is not large next to the noise.",
            _ => "Out of sample, the regimes did not tell NIFTY's next 20 days apart well. Read the gauge as a description of the market now, not a forecast.",
        };
        (v, format!("{words} (Gap {gap:+.1} points; about {:.0} independent 20-day stretches.)", eu + ed + nifty[1].len() as f64 / AHEAD as f64))
    };
    Validation { rows, verdict, note, from: scored.first().map(|d| d * DAY), to: scored.last().map(|d| d * DAY) }
}

/// The clause on breakouts, from the check: only what the history shows.
fn breakout_words(v: &Validation, s: usize) -> &'static str {
    let (Some(here), Some(all)) = (&v.rows.get(s), v.rows.get(K)) else {
        return "";
    };
    match (here.hits_avg, all.hits_avg) {
        (Some(h), Some(a)) if here.hits_count >= 30 && here.days >= 40 => {
            if h > a + 0.25 {
                "Breakouts have tended to work better in this regime."
            } else if h < a - 0.25 {
                "Breakouts have tended to work worse in this regime."
            } else {
                "Breakouts have done about as well as usual in this regime."
            }
        }
        _ => "Too little history yet to say how breakouts do in this regime.",
    }
}

/// The walk-forward, its check and the page's words, from the days (oldest first) and the kept fits.
pub fn build(days: &[Day], cache: &[Fit], o: &Options) -> (Report, WalkForward) {
    let wf = walk_forward(days, cache, o);
    let multipliers = Multipliers { up: MULTIPLIER[0], choppy: MULTIPLIER[1], down: MULTIPLIER[2] };
    let as_of = days.last().map(|d| d.day * DAY);
    let (Some(last_fit), Some(now)) = (wf.fits.last(), wf.readings.last()) else {
        let need = (o.min_train + 25).saturating_sub(wf.ready);
        let note = if wf.ready == 0 {
            "The regime needs NIFTY 50 and the market's breadth with at least 200 trading days behind them. They are not built yet.".to_string()
        } else {
            format!("The regime needs about {} more trading days of history before its first reading (it learns from {} days first).", need.max(1), o.min_train)
        };
        return (Report { status: "short", note: Some(note), as_of, today: None, history: Vec::new(), validation: None, model: None, multipliers }, wf);
    };
    let validation = validate(days, &wf.readings);
    let s = argmax(&now.p);
    let days_in = wf.readings.iter().rev().take_while(|r| argmax(&r.p) == s).count();
    let typical = last_fit.hmm.typical_days(s);
    let ahead = last_fit.hmm.ahead(&now.p, 5);
    let p = now.p;
    let headline = format!("{}: {:.0}% likely. Usually lasts {}. {}", SHORT[s], p[s] * 100.0, duration_words(typical), breakout_words(&validation, s)).trim_end().to_string();
    let today = Today {
        state: STATES[s],
        label: LABELS[s],
        probs: Probs { up: round(p[0], 3), choppy: round(p[1], 3), down: round(p[2], 3) },
        days: days_in,
        typical_days: round(typical, 1),
        switch_week: round((1.0 - ahead[s]).clamp(0.0, 1.0), 3),
        score: (50.0 + 50.0 * (p[0] - p[2])).round().clamp(0.0, 100.0) as u8,
        multiplier: MULTIPLIER[s],
        headline,
    };
    let fit = last_fit;
    let raw = |s: usize, f: usize| fit.hmm.mu[s][f] * fit.sd[f] + fit.mean[f];
    let states =
        (0..K).map(|s| StateInfo { state: STATES[s], label: LABELS[s], ret5_pct: round(raw(s, 0), 2), vol_pct: round(raw(s, 1).exp(), 1), above200_pct: round(raw(s, 3) * 100.0, 0), typical_days: round(fit.hmm.typical_days(s), 1) }).collect();
    let model = ModelInfo {
        features: FEATURES.to_vec(),
        states,
        transition: fit.hmm.a.iter().map(|r| r.iter().map(|x| round(*x, 3)).collect()).collect(),
        refits: wf.fits.len(),
        trained_from: wf.first_ready.map(|i| days[i].day * DAY),
        trained_through: Some(fit.through * DAY),
        out_of_sample_from: wf.readings.first().map(|r| days[r.at].day * DAY),
        log_lik: Some(round(fit.loglik, 1)),
    };
    let history = wf.readings.iter().map(|r| (days[r.at].day * DAY, round(days[r.at].nifty, 2), round(r.p[0], 3), round(r.p[1], 3), round(r.p[2], 3))).collect();
    (Report { status: "ready", note: None, as_of: Some(days[now.at].day * DAY), today: Some(today), history, validation: Some(validation), model: Some(model), multipliers }, wf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hmm::Rng;

    /// Weekdays from 2018-01-01 with a known regime path: NIFTY's drift and
    /// volatility and the breadth follow the state; the 52-week-high stocks do
    /// better ahead of an uptrend's days.
    fn market(n: usize, seed: u64) -> (Vec<Day>, Vec<usize>) {
        let mut rng = Rng::new(seed);
        let (drift, vol) = ([0.0012, 0.0, -0.0015], [0.007, 0.009, 0.018]);
        let a = [[0.985, 0.01, 0.005], [0.012, 0.976, 0.012], [0.01, 0.02, 0.97]];
        let mut s = 1usize;
        let (mut days, mut states) = (Vec::new(), Vec::new());
        let mut nifty = 10_000.0;
        let mut day: i64 = 17_532; // 2018-01-01, a Monday
        let mut p50 = 0.5f64;
        while days.len() < n {
            if (day + 3).rem_euclid(7) >= 5 {
                day += 1;
                continue;
            }
            nifty *= (drift[s] + vol[s] * rng.normal()).exp();
            let target = [0.7, 0.5, 0.25][s];
            p50 += 0.15 * (target - p50) + 0.02 * rng.normal();
            let p50c = p50.clamp(0.02, 0.98);
            let stocks = 1500u32;
            let adv = ((0.5 + [0.08, 0.0, -0.1][s] + 0.08 * rng.normal()).clamp(0.05, 0.95) * f64::from(stocks)) as u32;
            let (hi, lo) = match s {
                0 => (60 + (rng.f64() * 30.0) as u32, 5 + (rng.f64() * 10.0) as u32),
                1 => (20 + (rng.f64() * 20.0) as u32, 15 + (rng.f64() * 20.0) as u32),
                _ => (3 + (rng.f64() * 10.0) as u32, 50 + (rng.f64() * 60.0) as u32),
            };
            days.push(Day {
                day,
                nifty,
                stocks,
                advancing: adv,
                declining: stocks - adv,
                above50: (p50c * 1400.0) as u32,
                of50: 1400,
                above200: ((p50c * 0.8 + 0.1) * 1300.0) as u32,
                of200: 1300,
                highs: hi,
                lows: lo,
                hits: Some((hi, [3.0, 0.5, -2.0][s] + rng.normal())),
            });
            states.push(s);
            let u = rng.f64();
            let mut acc = 0.0;
            for (j, p) in a[s].iter().enumerate() {
                acc += p;
                if u < acc {
                    s = j;
                    break;
                }
            }
            day += 1;
        }
        (days, states)
    }

    fn quick() -> Options {
        Options { min_train: 300, first: FitOptions { restarts: 4, max_iter: 150, tol: 1e-6, seed: 0 }, refit: FitOptions { restarts: 1, max_iter: 100, tol: 1e-6, seed: 0 }, frozen: false }
    }

    #[test]
    fn the_regimes_are_found_and_named() {
        let (days, states) = market(1100, 5);
        let (report, wf) = build(&days, &[], &quick());
        assert_eq!(report.status, "ready");
        assert!(wf.made > 10, "a fit each month: {}", wf.made);
        let right = wf.readings.iter().filter(|r| argmax(&r.p) == states[r.at]).count();
        assert!(right as f64 / wf.readings.len() as f64 > 0.8, "out of sample, right on {right} of {} days", wf.readings.len());
        let m = report.model.unwrap();
        assert!(m.states[0].ret5_pct > m.states[1].ret5_pct && m.states[1].ret5_pct > m.states[2].ret5_pct, "{:?}", m.states);
        assert!(m.states[2].vol_pct > m.states[0].vol_pct);
        let t = report.today.unwrap();
        assert!((t.probs.up + t.probs.choppy + t.probs.down - 1.0).abs() < 0.01);
        assert_eq!(t.multiplier, MULTIPLIER[STATES.iter().position(|s| *s == t.state).unwrap()]);
        assert_eq!(t.score, (50.0 + 50.0 * (t.probs.up - t.probs.down)).round() as u8);
        assert!(t.headline.contains("% likely. Usually lasts"), "{}", t.headline);
        let v = report.validation.unwrap();
        assert_eq!(v.rows.len(), 4);
        assert!(v.rows[0].hits_avg.unwrap() > v.rows[2].hits_avg.unwrap(), "{:?}", v.rows);
        assert_eq!(v.verdict, "clear", "{}", v.note);
        assert_eq!(report.history.len(), wf.readings.len());
    }

    #[test]
    fn walk_forward_readings_do_not_change_when_later_days_arrive() {
        let (days, _) = market(900, 9);
        let (_, full) = build(&days, &[], &quick());
        let cut = 700;
        let (_, part) = build(&days[..cut], &[], &quick());
        assert!(!part.readings.is_empty());
        // Every reading on the shorter history is the same on the longer one: no day saw a later one.
        for r in &part.readings {
            let same = full.readings.iter().find(|x| x.at == r.at).expect("the day is read in both");
            assert_eq!(same.p, r.p, "day {}", r.at);
        }
        // The fits made on the shorter history are the longer one's first.
        assert_eq!(full.fits[..part.fits.len()], part.fits[..]);
        // Each fit was made on days up to a month's end and reads only days after it.
        for (f, next) in full.fits.iter().zip(full.fits.iter().skip(1)) {
            assert!(month_of(next.through) > month_of(f.through));
        }
        let first_read = days[full.readings[0].at].day;
        assert!(first_read > full.fits[0].through);
    }

    #[test]
    fn kept_fits_are_reused_until_their_days_change() {
        let (mut days, _) = market(800, 2);
        let (a, wf) = build(&days, &[], &quick());
        let (b, again) = build(&days, &wf.fits, &quick());
        assert_eq!(again.made, 0, "every fit taken from the cache");
        assert_eq!(a, b);
        // A day in the middle changes (a corrected file): the fits on or after it are made again.
        let at = 600;
        days[at].nifty *= 1.01;
        let (_, changed) = build(&days, &wf.fits, &quick());
        let after = wf.fits.iter().filter(|f| f.through >= days[at].day).count();
        assert!(changed.made >= after && changed.made > 0, "{} made, {} after the change", changed.made, after);
        assert!(changed.made < wf.fits.len());
    }

    #[test]
    fn frozen_the_kept_fits_read_a_day_still_trading() {
        let (days, _) = market(800, 2);
        let frozen = Options { frozen: true, ..quick() };
        // The last day before a month's first: the build of its close has not made that month's fit yet.
        let turn = (700..799).find(|&i| month_of(days[i].day) != month_of(days[i + 1].day)).unwrap();
        let (_, kept) = build(&days[..=turn], &[], &quick());
        let (live, wf) = build(&days[..=turn + 1], &kept.fits, &frozen);
        assert_eq!((wf.made, wf.fits.len()), (0, kept.fits.len()), "no fit made on the new month's first day");
        assert_eq!((live.status, live.as_of), ("ready", Some(days[turn + 1].day * DAY)));
        assert_eq!(build(&days[..=turn + 1], &kept.fits, &quick()).1.made, 1, "the evening's build makes it");
        // Within the month: the very reading the evening's build makes.
        let (evening, wf) = build(&days[..=turn + 3], &kept.fits, &quick());
        assert_eq!(build(&days[..=turn + 3], &wf.fits, &frozen).0, evening);
        // With none kept there is no reading, and none is made.
        assert_eq!(build(&days, &[], &frozen).0.status, "short");
    }

    #[test]
    fn too_little_history_says_so() {
        let (days, _) = market(400, 1);
        let (report, _) = build(&days, &[], &quick());
        assert_eq!(report.status, "short");
        assert!(report.today.is_none() && report.history.is_empty());
        assert!(report.note.unwrap().contains("more trading days"));
        let (report, _) = build(&days[..50], &[], &quick());
        assert!(report.note.unwrap().contains("not built yet"));
        assert_eq!(build(&[], &[], &quick()).0.status, "short");
    }

    #[test]
    fn inputs_need_200_days_and_breadth() {
        let (mut days, _) = market(260, 4);
        let f = features(&days);
        assert!(f[..200].iter().all(Option::is_none));
        assert!(f[200..].iter().all(Option::is_some));
        days[230].of200 = 0;
        assert!(features(&days)[230].is_none());
        days[240].nifty = f64::NAN;
        assert!(features(&days)[240..].iter().all(Option::is_none), "a bad close rules out the days whose average holds it");
    }

    /// Eight years with the default options, as the server runs it: `cargo test -p tradoor-regime --release -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn eight_years_at_full_size() {
        let (days, _) = market(2_150, 21);
        let t = std::time::Instant::now();
        let (report, wf) = build(&days, &[], &Options::default());
        let cold = t.elapsed();
        let t = std::time::Instant::now();
        let _ = build(&days, &wf.fits, &Options::default());
        println!("cold {cold:?}, cached {:?}, {} fits", t.elapsed(), wf.fits.len());
        println!("{:#?}", report.validation);
    }

    #[test]
    fn durations_in_words() {
        assert_eq!(duration_words(3.2), "~3 days");
        assert_eq!(duration_words(30.0), "~6 weeks");
        assert_eq!(duration_words(126.0), "~6 months");
        assert_eq!(duration_words(1e6), "a year or more", "a state that never ended is not '~47619 months'");
        assert_eq!(duration_words(f64::INFINITY), "a year or more");
    }

    #[test]
    fn the_check_is_honest_when_the_regimes_do_not_differ() {
        // Readings that alternate whatever happens next: no gap.
        let (days, _) = market(700, 8);
        let readings: Vec<Reading> = (300..650).map(|i| Reading { at: i, p: if (i / 40) % 2 == 0 { [0.8, 0.1, 0.1] } else { [0.1, 0.1, 0.8] } }).collect();
        let v = validate(&days, &readings);
        assert_eq!(v.rows[3].days, 350);
        assert!(v.rows[1].days == 0 && v.rows[1].nifty_avg.is_none());
        assert_ne!(v.verdict, "too-few");
        let few = validate(&days, &readings[..30]);
        assert_eq!(few.verdict, "too-few");
        // Days without 20 days after them are not scored.
        let late = validate(&days, &[Reading { at: 690, p: [1.0, 0.0, 0.0] }]);
        assert_eq!(late.rows[3].days, 0);
    }
}
