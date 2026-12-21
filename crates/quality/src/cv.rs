//! Honest validation for overlapping labels (López de Prado, *Advances in
//! Financial Machine Learning*, ch. 4 and 7).
//!
//! - **Uniqueness weights.** An event's label is decided over its window (the
//!   entry session to the exit session). Two events of one stock whose windows
//!   overlap share their outcome in part: the same stock on five screens the
//!   same day is one outcome, not five. On each session a stock's concurrency
//!   is the number of its events whose window covers it; an event weighs the
//!   mean of `1 / concurrency` over its window (1 when alone, 1/5 for each of
//!   five copies). Weights are then scaled to average 1.
//! - **Walk-forward folds, purged and embargoed.** The labelled events, in
//!   time order, are cut into `k` blocks of about equal size at day
//!   boundaries. Fold `j` (1 ≤ j < k) tests block `j` with a model trained on
//!   blocks before it only. A training event is **purged** when its window
//!   reaches the test block's first entry session (its outcome was still
//!   being decided while the test events were) and **embargoed** when it
//!   ends within `embargo` sessions before it (serial correlation leaks a
//!   little past the window's end). The first block is never tested.

/// An event's place in time, in calendar sessions: the day it is known (its
/// close), and the first and last sessions of its label's window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub t: u32,
    pub start: u32,
    pub end: u32,
}

/// Each event's uniqueness weight, scaled to average 1; `groups` the stock of each event.
pub fn uniqueness(spans: &[Span], groups: &[u32]) -> Vec<f64> {
    assert_eq!(spans.len(), groups.len());
    let n = spans.len();
    if n == 0 {
        return Vec::new();
    }
    let mut out = vec![0.0; n];
    // Per stock: its events, and the concurrency of each session they cover.
    let mut by: std::collections::HashMap<u32, Vec<usize>> = std::collections::HashMap::new();
    for (i, g) in groups.iter().enumerate() {
        by.entry(*g).or_default().push(i);
    }
    for idx in by.values() {
        let lo = idx.iter().map(|&i| spans[i].start).min().unwrap_or(0);
        let hi = idx.iter().map(|&i| spans[i].end).max().unwrap_or(0);
        let len = (hi - lo + 1) as usize;
        // Difference array: +1 at each start, −1 after each end.
        let mut diff = vec![0i32; len + 1];
        for &i in idx {
            diff[(spans[i].start - lo) as usize] += 1;
            diff[(spans[i].end - lo) as usize + 1] -= 1;
        }
        let mut conc = vec![0i32; len];
        let mut run = 0;
        for (c, d) in conc.iter_mut().zip(&diff) {
            run += d;
            *c = run;
        }
        for &i in idx {
            let (a, b) = ((spans[i].start - lo) as usize, (spans[i].end - lo) as usize);
            let s: f64 = conc[a..=b].iter().map(|&c| 1.0 / c.max(1) as f64).sum();
            out[i] = s / (b - a + 1) as f64;
        }
    }
    let mean = out.iter().sum::<f64>() / n as f64;
    if mean > 0.0 {
        out.iter_mut().for_each(|w| *w /= mean);
    }
    out
}

/// One fold: the events (indices into the spans) to train on and to test.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fold {
    pub train: Vec<usize>,
    pub test: Vec<usize>,
    /// Events dropped from training by the purge and the embargo.
    pub purged: usize,
}

/// Walk-forward folds over `spans` (any order): `k` blocks, block 0 never tested.
pub fn walk_forward(spans: &[Span], k: usize, embargo: u32) -> Vec<Fold> {
    let k = k.max(2);
    let mut order: Vec<usize> = (0..spans.len()).collect();
    order.sort_by_key(|&i| (spans[i].t, i));
    let n = order.len();
    if n < k {
        return Vec::new();
    }
    // Block edges at day boundaries, about n/k events each.
    let mut edges = vec![0usize];
    for b in 1..k {
        let mut e = (b * n / k).max(*edges.last().unwrap_or(&0));
        while e < n && e > 0 && spans[order[e]].t == spans[order[e - 1]].t {
            e += 1;
        }
        edges.push(e);
    }
    edges.push(n);
    let mut folds = Vec::new();
    for j in 1..k {
        let (a, b) = (edges[j], edges[j + 1]);
        if a >= b || a == 0 {
            continue;
        }
        let test: Vec<usize> = order[a..b].to_vec();
        let first_start = test.iter().map(|&i| spans[i].start).min().unwrap_or(0);
        let mut train = Vec::new();
        let mut purged = 0;
        for &i in &order[..a] {
            // Kept only when its window closed more than `embargo` sessions before the test's first entry.
            if spans[i].end + embargo < first_start {
                train.push(i);
            } else {
                purged += 1;
            }
        }
        folds.push(Fold { train, test, purged });
    }
    folds
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(t: u32, len: u32) -> Span {
        Span { t, start: t + 1, end: t + len }
    }

    #[test]
    fn uniqueness_by_hand() {
        // Stock 1: a alone (days 1-2); b and c share days 11-12, c runs on to 14. Stock 2: d alone over b's days.
        let spans = [span(0, 2), span(10, 2), span(10, 4), span(10, 2)];
        let groups = [1, 1, 1, 2];
        let raw = [1.0, 0.5, (0.5 + 0.5 + 1.0 + 1.0) / 4.0, 1.0];
        let mean = raw.iter().sum::<f64>() / 4.0;
        let w = uniqueness(&spans, &groups);
        for (a, b) in w.iter().zip(raw) {
            assert!((a - b / mean).abs() < 1e-12, "{w:?}");
        }
        // Five screens, one stock, one day: each a fifth of the one alone the next month.
        let spans = [span(0, 10), span(0, 10), span(0, 10), span(0, 10), span(0, 10), span(40, 10)];
        let w = uniqueness(&spans, &[7; 6]);
        assert!((w[0] * 5.0 - w[5]).abs() < 1e-12 && (w.iter().sum::<f64>() - 6.0).abs() < 1e-9, "{w:?}");
    }

    #[test]
    fn no_training_window_touches_a_test_window_and_the_embargo_holds() {
        // Many stocks a day, windows of 1 to 10 sessions, 600 days.
        let mut spans = Vec::new();
        for t in 0..600u32 {
            for s in 0..(1 + t % 4) {
                spans.push(span(t, 1 + (t * 7 + s * 3) % 10));
            }
        }
        let embargo = 10;
        let folds = walk_forward(&spans, 6, embargo);
        assert_eq!(folds.len(), 5, "block 0 is never tested");
        let mut tested = std::collections::HashSet::new();
        for f in &folds {
            assert!(!f.train.is_empty() && !f.test.is_empty() && f.purged > 0);
            let test_lo = f.test.iter().map(|&i| spans[i].start).min().unwrap();
            let test_t = f.test.iter().map(|&i| spans[i].t).min().unwrap();
            for &tr in &f.train {
                let a = spans[tr];
                assert!(a.t < test_t, "walk-forward: only the past trains");
                for &te in &f.test {
                    let b = spans[te];
                    assert!(a.end < b.start || a.start > b.end, "a training window overlaps a test window");
                }
                assert!(a.end + embargo < test_lo, "the embargo: {} sessions at least between", embargo);
            }
            // A block never splits a day.
            let days_test: std::collections::HashSet<u32> = f.test.iter().map(|&i| spans[i].t).collect();
            assert!(f.train.iter().all(|&i| !days_test.contains(&spans[i].t)));
            for &i in &f.test {
                assert!(tested.insert(i), "an event is tested once");
            }
        }
        // Everything after the first block is tested.
        assert!(tested.len() * 6 >= spans.len() * 5 - 50);
    }

    #[test]
    fn too_few_events_give_no_folds() {
        assert!(walk_forward(&[span(0, 1)], 5, 10).is_empty());
        assert!(uniqueness(&[], &[]).is_empty());
    }
}
