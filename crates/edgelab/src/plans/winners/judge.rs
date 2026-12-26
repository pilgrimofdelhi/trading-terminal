//! Whether winners differ from failures: by ranks, with the cases of one time
//! kept together, corrected for how many traits are looked at.
//!
//! **The figure.** Take a winner and a failure at random: in how many of 100
//! such pairs has the winner the larger value (a tie is half)? 50 is no gap. It
//! reads the order alone, so one growth of 4,000% weighs as one of 90% does.
//!
//! **Like for like.** A rise ends at the 30-week average, so a setup far over it
//! has further to fall before it is over, and a stock that swings widely gets to
//! +50% more easily: on prices of pure chance both tell winners from failures, and
//! so does whatever goes with them. Only pairs about as far over the average
//! (tenths of all) with about the same daily range (quarters) are therefore held
//! against each other, and those two traits themselves are called *built in*.
//!
//! **How sure.** Years are drawn again and again, twelve months in a row with all
//! their cases together: setups come in crowds, in good markets, a market's mood
//! outlasts a trade, and a crowd is not so many separate proofs. (Blocks as long as
//! a trade called something Strong in one market of chance in six; docs/edgelab/
//! winners-study.md has the rates.) Student's t with one degree less than there are
//! such blocks with a case; a trait of the market has no more than there were
//! markets. Holm over all the traits.
//!
//! **In the same weeks.** The same share over pairs set up in one week alone. A
//! trait of a stock that shows only across weeks is the market in disguise.
//!
//! **The words**, written before any result:
//! - *Too few*: under 30 winners or 30 failures with the figure, or under 5
//!   blocks (markets).
//! - *Strong*: clear after Holm; 60 of 100 pairs or more; the same way in both
//!   halves of the time; and, for a stock's trait, in 55 or more of 100 pairs of
//!   the same weeks as well.
//! - *Some*: p under 0.05 alone; 55 pairs or more; the
//!   same way in both halves.
//! - *No real gap*: the rest. *Built in*: see above.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::super::{LEAST, median};
use super::find::week_of;
use crate::building::{ALPHA, t_tail};
pub use crate::building::STRETCHES;
use crate::data::Day;
use crate::exits::month;
use crate::stats::{bootstrap_blocks, holm};

const DRAWS: u32 = 3_000;
/// Pairs of 100 away from 50.
const WIDE: f64 = 10.0;
pub const SOME: f64 = 5.0;
/// Weeks with a winner and a failure both, for their figure to be told.
const SHARED: usize = 10;

/// How far apart two groups are, and how sure that is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Apart {
    /// Of 100 pairs, those the first has the larger value in.
    pub pairs: Option<f64>,
    pub ci90: Option<[f64; 2]>,
    pub same_week: Option<f64>,
    pub halves: [Option<f64>; 2],
    /// `strong`, `some`, `none` or `few`.
    pub verdict: String,
}

pub struct Judged {
    pub apart: Apart,
    pub p: Option<f64>,
    of_market: bool,
}

/// A case with a figure: its day, whether it is a winner, the figure, and the kind of setup it is held against ([`kinds`]).
pub type Point = (Day, bool, f64, u8);

/// Kinds of setup: tenths by the first figure, quarters by the second.
const PARTS: [usize; 2] = [10, 4];
const KINDS: usize = PARTS[0] * PARTS[1];

/// Each case's kind, by how far over the average it is and its daily range.
pub fn kinds(of: &[(f64, f64)]) -> Vec<u8> {
    let part = |v: Vec<f64>, n: usize| -> Vec<usize> {
        let mut sorted = v.clone();
        sorted.sort_by(f64::total_cmp);
        v.iter().map(|x| sorted.partition_point(|s| s < x) * n / sorted.len()).collect()
    };
    let [m, n] = PARTS;
    part(of.iter().map(|x| x.0).collect(), m).into_iter().zip(part(of.iter().map(|x| x.1).collect(), n)).map(|(a, b)| (a * n + b) as u8).collect()
}

/// Of 100 pairs of a kind those the winner is over in, each case counted `weight` times; `points` sorted by value. A kind
/// weighs as its two groups allow, n·m/(n+m).
fn pairs_of(points: &[Point], weight: impl Fn(usize) -> f64) -> Option<f64> {
    // By kind: failures so far, winners so far, pairs won.
    let (mut lost, mut won, mut pairs) = ([0.0f64; KINDS], [0.0f64; KINDS], [0.0f64; KINDS]);
    let mut i = 0;
    while i < points.len() {
        let v = points[i].2;
        if points.get(i + 1).is_none_or(|p| p.2 != v) {
            let (k, w) = (points[i].3 as usize, weight(i));
            if points[i].1 {
                pairs[k] += w * lost[k];
                won[k] += w;
            } else {
                lost[k] += w;
            }
            i += 1;
            continue;
        }
        let (mut f, mut w) = ([0.0f64; KINDS], [0.0f64; KINDS]);
        while i < points.len() && points[i].2 == v {
            (if points[i].1 { &mut w } else { &mut f })[points[i].3 as usize] += weight(i);
            i += 1;
        }
        for k in 0..KINDS {
            pairs[k] += w[k] * (lost[k] + f[k] / 2.0);
            won[k] += w[k];
            lost[k] += f[k];
        }
    }
    let (sum, of) = (0..KINDS).filter(|&k| lost[k] > 0.0 && won[k] > 0.0).fold((0.0, 0.0), |t, k| (t.0 + pairs[k] / (lost[k] + won[k]), t.1 + lost[k] * won[k] / (lost[k] + won[k])));
    (of > 0.0).then(|| sum / of * 100.0)
}

/// A spread drawn from `n` blocks is too narrow by their mean being drawn from them too.
fn widened(n: usize) -> f64 {
    (n as f64 / (n as f64 - 1.0).max(1.0)).sqrt()
}

/// Winners against failures. `block`: months that go together; `markets`: how many there were, for a trait of the market;
/// `least`: so many blocks with a case, or nothing is said.
pub fn judge(points: &[Point], block: usize, markets: Option<usize>, least: usize) -> Judged {
    let mut out = Judged { apart: Apart { verdict: "few".into(), ..Apart::default() }, p: None, of_market: markets.is_some() };
    let mut points = points.to_vec();
    points.sort_by(|a, b| a.2.total_cmp(&b.2).then(a.0.cmp(&b.0)));
    let Some(pairs) = pairs_of(&points, |_| 1.0) else { return out };
    let months: Vec<i64> = points.iter().map(|p| month(p.0)).collect();
    let first = *months.iter().min().expect("there are some");
    let at: Vec<usize> = months.iter().map(|m| (m - first) as usize).collect();
    let n = at.iter().max().expect("there are some") + 1;
    let mut days: Vec<Day> = points.iter().map(|p| p.0).collect();
    days.sort_unstable();
    let split = days[days.len() / 2];
    let boot = bootstrap_blocks(n, block, DRAWS, 0x71a3_0000 ^ points.len() as u64, |picked| {
        let mut times = vec![0u16; n];
        picked.iter().for_each(|m| times[*m] += 1);
        pairs_of(&points, |i| times[at[i]] as f64)
    });
    let mut weeks: BTreeMap<i64, Vec<Point>> = BTreeMap::new();
    // Too few in a week to keep to one kind as well.
    points.iter().for_each(|p| weeks.entry(week_of(p.0)).or_default().push((p.0, p.1, p.2, 0)));
    // A week weighs as its groups allow: n·m/(n+m).
    let shared: Vec<(f64, f64)> = weeks.values().filter_map(|w| { let won = w.iter().filter(|p| p.1).count() as f64; let lost = w.len() as f64 - won; Some((pairs_of(w, |_| 1.0)?, won * lost / (won + lost))) }).collect();
    let mut with = vec![false; n];
    at.iter().for_each(|m| with[*m] = true);
    let stretches = with.chunks(block).filter(|c| c.iter().any(|m| *m)).count().min(markets.unwrap_or(usize::MAX));
    out.apart = Apart {
        pairs: Some(pairs),
        ci90: boot.map(|b| b.0),
        same_week: (markets.is_none() && shared.len() >= SHARED).then(|| shared.iter().map(|s| s.0 * s.1).sum::<f64>() / shared.iter().map(|s| s.1).sum::<f64>()),
        halves: [false, true].map(|later| pairs_of(&points, |i| ((points[i].0 >= split) == later) as u8 as f64)),
        verdict: "few".into(),
    };
    let won = points.iter().filter(|p| p.1).count();
    if won >= LEAST && points.len() - won >= LEAST && stretches >= least {
        let t = boot.filter(|b| b.1 > 1e-9).map(|b| (pairs - 50.0) / (b.1 * widened(stretches)));
        out.p = Some(t.map_or(1.0, |t| (2.0 * t_tail(t.abs(), stretches - 1)).min(1.0)));
    }
    out
}

/// Whether both halves are on the side of 50 the whole is on.
pub fn steady(a: &Apart) -> bool {
    a.pairs.is_some_and(|p| a.halves.iter().all(|h| h.is_some_and(|h| (h - 50.0) * (p - 50.0) > 0.0)))
}

/// The words, corrected together.
pub fn settle(all: Vec<Judged>) -> Vec<Apart> {
    let at: Vec<usize> = (0..all.len()).filter(|&i| all[i].p.is_some()).collect();
    let passed = holm(&at.iter().map(|&i| all[i].p.unwrap_or(1.0)).collect::<Vec<_>>(), ALPHA);
    let mut clear = vec![false; all.len()];
    at.iter().zip(passed).for_each(|(&i, p)| clear[i] = p);
    all.into_iter()
        .zip(clear)
        .map(|(j, clear)| {
            let mut a = j.apart;
            let (Some(p), Some(gap)) = (j.p, a.pairs.map(|p| p - 50.0)) else { return a };
            let inside = j.of_market || a.same_week.is_some_and(|w| (w - 50.0) * gap.signum() >= SOME);
            a.verdict = if clear && gap.abs() >= WIDE && steady(&a) && inside {
                "strong"
            } else if p < ALPHA && gap.abs() >= SOME && steady(&a) {
                "some"
            } else {
                "none"
            }
            .into();
            a
        })
        .collect()
}

/// A winner's top against each ordinary week of its own rise: of 100 of those weeks, the ones it is over (half for a tie).
pub fn over_own(top: f64, weeks: &[f64]) -> f64 {
    weeks.iter().map(|w| if top > *w { 100.0 } else if top == *w { 50.0 } else { 0.0 }).sum::<f64>() / weeks.len() as f64
}

/// The average winner's [`over_own`], by the day of its top: 50 where a top is like any other week.
pub fn judge_own(cases: &[(Day, f64)], block: usize) -> Judged {
    let mut out = Judged { apart: Apart { verdict: "few".into(), ..Apart::default() }, p: None, of_market: true };
    let Some(first) = cases.iter().map(|c| month(c.0)).min() else { return out };
    let n = (cases.iter().map(|c| month(c.0)).max().unwrap_or(first) - first + 1) as usize;
    let mut by = vec![(0.0, 0.0); n];
    for c in cases {
        let m = &mut by[(month(c.0) - first) as usize];
        *m = (m.0 + c.1, m.1 + 1.0);
    }
    let of = |rows: &mut dyn Iterator<Item = (f64, f64)>| {
        let (a, b) = rows.fold((0.0, 0.0), |t, r| (t.0 + r.0, t.1 + r.1));
        (b > 0.0).then(|| a / b)
    };
    let mut days: Vec<Day> = cases.iter().map(|c| c.0).collect();
    days.sort_unstable();
    let split = days[days.len() / 2];
    let boot = bootstrap_blocks(n, block, DRAWS, 0x3c91_0000 ^ cases.len() as u64, |picked| of(&mut picked.iter().map(|&m| by[m])));
    let pairs = of(&mut by.iter().copied());
    out.apart = Apart { pairs, ci90: boot.map(|b| b.0), same_week: None, halves: [false, true].map(|later| of(&mut cases.iter().filter(|c| (c.0 >= split) == later).map(|c| (c.1, 1.0)))), verdict: "few".into() };
    let stretches = by.chunks(block).filter(|c| c.iter().any(|m| m.1 > 0.0)).count();
    if cases.len() >= LEAST && stretches >= STRETCHES {
        let t = boot.filter(|b| b.1 > 1e-9).zip(pairs).map(|(b, p)| (p - 50.0) / (b.1 * widened(stretches)));
        out.p = Some(t.map_or(1.0, |t| (2.0 * t_tail(t.abs(), stretches - 1)).min(1.0)));
    }
    out
}

/// How alike two figures order the same cases, −1 to 1 (Spearman's, ties at their middle place).
pub fn alike(pairs: &[(f64, f64)]) -> f64 {
    let rank = |v: Vec<f64>| {
        let mut order: Vec<usize> = (0..v.len()).collect();
        order.sort_by(|&a, &b| v[a].total_cmp(&v[b]));
        let mut out = vec![0.0; v.len()];
        let mut i = 0;
        while i < order.len() {
            let mut j = i;
            while j + 1 < order.len() && v[order[j + 1]] == v[order[i]] {
                j += 1;
            }
            order[i..=j].iter().for_each(|&k| out[k] = (i + j) as f64 / 2.0);
            i = j + 1;
        }
        out
    };
    let (a, b) = (rank(pairs.iter().map(|p| p.0).collect()), rank(pairs.iter().map(|p| p.1).collect()));
    let m = (pairs.len() as f64 - 1.0) / 2.0;
    let sum = |f: &dyn Fn(usize) -> f64| (0..a.len()).map(f).sum::<f64>();
    let (ab, aa, bb) = (sum(&|i| (a[i] - m) * (b[i] - m)), sum(&|i| (a[i] - m).powi(2)), sum(&|i| (b[i] - m).powi(2)));
    if aa * bb > 0.0 { ab / (aa * bb).sqrt() } else { 0.0 }
}

/// The middle value, none of none.
pub fn middle(v: Vec<f64>) -> Option<f64> {
    (!v.is_empty()).then(|| median(v))
}
