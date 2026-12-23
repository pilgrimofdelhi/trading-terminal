//! Does keeping the strongest names of a list help? The Trade Plan's "Keep
//! strongest" tested: every screen × entry of a shortlist run is traded three
//! ways over the same days, on the day's whole list, on its strongest N and
//! on its weakest N, ranked by the Trade Plan's own score
//! ([`tradoor_engine::strength`]) at the close before.
//!
//! - **Days compared**: only those whose list had more than N ranked names. On
//!   the others the three are the same trades and would only blur the answer.
//!   (The matrix's own cells keep every day, as they would be traded.)
//! - **The question** is one number a pair: the strongest's expectancy less the
//!   weakest's, in net R after every cost. Whole days are resampled, both
//!   books' trades together: they share the market's day (and names, when a
//!   list is shorter than twice N).
//! - **All pairs together** answer the run's one line. Each pair compares only
//!   with itself (weighted by its trades), so a pair that made more and also
//!   had more strong names does not pass for strength.
//! - **Many tests**: each judged comparison, and the one over all, joins the
//!   matrix's own family: Holm's correction counts them with the pairs.
//! - **Order**: a real effect puts the strongest above the whole list and the
//!   whole above the weakest, also in the held-out latest part. Any of these
//!   missing, or too few trades or days, and the verdict says so.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::data::{Day, parse_day};
use crate::matrix::p_value;
use crate::sim::{EquityPoint, TradeRecord};
use crate::stats::{self, MIN_OOS_TRADES, Verdict};

/// Fewer compared days than this and nothing is said, however many trades they held.
pub const MIN_DAYS: usize = 20;

/// One way of trading the lists, over the days compared.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Side {
    pub trades: usize,
    /// Net R a trade.
    pub expectancy_r: f64,
    pub win_rate: f64,
    pub profit_factor: Option<f64>,
    /// Net ₹ over the days compared.
    pub net: f64,
    /// The deepest fall of its realised P&L from a peak: percent of the equity, and in R.
    pub max_dd_pct: f64,
    pub max_dd_r: f64,
}

/// One comparison: a screen × entry, or every one together.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    /// The matrix's row and column of the whole list's pair; none for all together.
    pub row: Option<usize>,
    pub col: Option<usize>,
    /// Sessions whose list had more names than are kept, of those with any name.
    pub days: usize,
    pub list_days: usize,
    pub strongest: Side,
    pub whole: Side,
    pub weakest: Side,
    /// The strongest's expectancy less the weakest's, R, with its bootstrap 90% interval.
    pub diff_r: f64,
    pub ci90: Option<[f64; 2]>,
    /// The same over the held-out latest part, where both have the trades for it.
    pub oos_diff_r: Option<f64>,
    /// One-sided p-value of "no better than the weakest"; none when too thin to be judged.
    pub p_value: Option<f64>,
    /// Passed Holm's correction with everything else the run tested.
    pub holm: bool,
    pub verdict: Verdict,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StrengthReport {
    /// How many names were kept.
    pub keep: u32,
    /// The one line.
    pub verdict: Verdict,
    pub pairs: Vec<Comparison>,
}

/// A pair's trades three ways, the days compared already picked out.
pub struct Books<'a> {
    pub row: usize,
    pub col: usize,
    pub days: usize,
    pub list_days: usize,
    pub strongest: Vec<&'a TradeRecord>,
    pub whole: Vec<&'a TradeRecord>,
    pub weakest: Vec<&'a TradeRecord>,
}

/// The trades entered on one of `days`.
pub fn on_days<'a>(trades: &'a [TradeRecord], days: &HashSet<Day>) -> Vec<&'a TradeRecord> {
    trades.iter().filter(|t| parse_day(&t.day).is_some_and(|d| days.contains(&d))).collect()
}

fn side(trades: &[&TradeRecord], capital: f64) -> Side {
    let mut by_exit: BTreeMap<Day, f64> = BTreeMap::new();
    for t in trades {
        *by_exit.entry(parse_day(&t.exit_day).unwrap_or(0)).or_default() += t.net;
    }
    let mut equity = capital;
    let curve: Vec<EquityPoint> = by_exit
        .into_iter()
        .map(|(day, net)| {
            equity += net;
            EquityPoint { day, equity, open: 0, entries: 0 }
        })
        .collect();
    let s = stats::summarise(trades, &curve, capital, 0);
    Side { trades: s.trades, expectancy_r: s.expectancy_r, win_rate: s.win_rate, profit_factor: s.profit_factor, net: s.net, max_dd_pct: s.max_dd_pct, max_dd_r: s.max_dd_r }
}

/// A side of all the pairs together: expectancy and win rate weighted as the difference is; no drawdown, as the
/// pairs are books of their own and trade many of the same names.
fn together(sides: &[&Side], weights: &[f64]) -> Side {
    let w: f64 = weights.iter().sum();
    let mean = |f: fn(&Side) -> f64| if w > 0.0 { sides.iter().zip(weights).map(|(s, w)| f(s) * w).sum::<f64>() / w } else { 0.0 };
    Side { trades: sides.iter().map(|s| s.trades).sum(), expectancy_r: mean(|s| s.expectancy_r), win_rate: mean(|s| s.win_rate), net: sides.iter().map(|s| s.net).sum(), ..Side::default() }
}

/// A pair's weight among the others: its trades on both sides (harmonic, so one side alone counts for nothing).
fn weight(a: f64, b: f64) -> f64 {
    if a > 0.0 && b > 0.0 { a * b / (a + b) } else { 0.0 }
}

/// The comparison of `books` (one pair, or several each against itself), before its verdict.
fn compare(books: &[&Books], sides: &[&Comparison], split: Option<Day>, bootstrap: u32) -> Comparison {
    let day_of = |t: &TradeRecord| parse_day(&t.day).unwrap_or(0);
    // By day, each pair's sums: (pair, strongest's R and trades, weakest's R and trades).
    let mut by_day: BTreeMap<Day, Vec<(usize, [f64; 4])>> = BTreeMap::new();
    for (k, b) in books.iter().enumerate() {
        for (trades, at) in [(&b.strongest, 0), (&b.weakest, 2)] {
            for t in trades.iter() {
                let v = by_day.entry(day_of(t)).or_default();
                let i = v.iter().position(|x| x.0 == k).unwrap_or_else(|| {
                    v.push((k, [0.0; 4]));
                    v.len() - 1
                });
                v[i].1[at] += t.r;
                v[i].1[at + 1] += 1.0;
            }
        }
    }
    // Several pairs share most of their days: counted once.
    let days: Vec<Vec<(usize, [f64; 4])>> = by_day.values().cloned().collect();
    let diff_of = |sums: &[[f64; 4]]| {
        let w: f64 = sums.iter().map(|s| weight(s[1], s[3])).sum();
        (w > 0.0).then(|| sums.iter().filter(|s| s[1] > 0.0 && s[3] > 0.0).map(|s| (s[0] / s[1] - s[2] / s[3]) * weight(s[1], s[3])).sum::<f64>() / w)
    };
    let total = |keep: &dyn Fn(Day) -> bool| {
        let mut sums = vec![[0.0; 4]; books.len()];
        for (_, v) in by_day.iter().filter(|(d, _)| keep(**d)) {
            for (k, x) in v {
                (0..4).for_each(|i| sums[*k][i] += x[i]);
            }
        }
        sums
    };
    let all = total(&|_| true);
    let boot = stats::bootstrap_days(days.len(), bootstrap, 0x57e4_0000 ^ days.len() as u64, |picked| {
        let mut sums = vec![[0.0; 4]; books.len()];
        for &d in picked {
            for (k, x) in &days[d] {
                (0..4).for_each(|i| sums[*k][i] += x[i]);
            }
        }
        diff_of(&sums)
    });
    let oos = split.map(|s| total(&|d| d >= s)).filter(|sums| {
        let n = |i: usize| sums.iter().map(|s| s[i]).sum::<f64>() as usize;
        n(1) >= MIN_OOS_TRADES && n(3) >= MIN_OOS_TRADES
    });
    let diff_r = diff_of(&all).unwrap_or(0.0);
    let weights: Vec<f64> = all.iter().map(|s| weight(s[1], s[3])).collect();
    let pooled = |f: fn(&Comparison) -> &Side| together(&sides.iter().map(|c| f(c)).collect::<Vec<_>>(), &weights);
    Comparison {
        strongest: pooled(|c| &c.strongest),
        whole: pooled(|c| &c.whole),
        weakest: pooled(|c| &c.weakest),
        diff_r,
        ci90: boot.map(|b| b.0),
        oos_diff_r: oos.and_then(|s| diff_of(&s)),
        p_value: Some(p_value(diff_r, boot.map(|b| b.1))),
        ..Comparison::default()
    }
}

fn r(x: f64) -> String {
    format!("{x:+.2}R")
}

/// What a comparison says, in one plain sentence or two. `tested`: everything the correction counted, in words.
fn verdict(c: &Comparison, keep: u32, min_trades: usize, tested: &str) -> Verdict {
    let v = |kind: &str, text: String| Verdict { kind: kind.into(), text };
    let (s, w, l) = (&c.strongest, &c.whole, &c.weakest);
    if c.days == 0 {
        return v("insufficient", format!("Nothing to compare: no list ever had more than {keep} names with a rank, so none was pruned. Try a smaller number, or a screen with longer lists."));
    }
    if c.days < MIN_DAYS || s.trades < min_trades || l.trades < min_trades {
        return v(
            "insufficient",
            format!("Too thin to say whether strength helps: the lists were longer than {keep} on {} day{} (at least {MIN_DAYS} needed), with {} trades among the strongest and {} among the weakest (at least {min_trades} of each needed).", c.days, if c.days == 1 { "" } else { "s" }, s.trades, l.trades),
        );
    }
    let made = format!("the strongest {keep} made {} a trade, the whole list {}, the weakest {keep} {}", r(s.expectancy_r), r(w.expectancy_r), r(l.expectancy_r));
    let ci = c.ci90.map(|[lo, hi]| format!(" (90% interval {}…{})", r(lo), r(hi))).unwrap_or_default();
    if c.diff_r <= 0.0 {
        return v("noEdge", format!("No sign that strength helps: {made}."));
    }
    match c.oos_diff_r {
        None => return v("inconclusive", format!("Not proven: {made}, but fewer than {MIN_OOS_TRADES} trades a side in the held-out latest part, too few to check that it holds.")),
        Some(o) if o <= 0.0 => return v("decays", format!("Did not hold: {made}, but in the held-out latest part the strongest were {} a trade against the weakest.", r(o))),
        _ => {}
    }
    if !c.holm {
        return v("inconclusive", format!("Could be luck: {made}; the gap of {}{ci} is not enough after testing {tested} together.", r(c.diff_r)));
    }
    if !(s.expectancy_r > w.expectancy_r && w.expectancy_r > l.expectancy_r) {
        return v("inconclusive", format!("Not proven: {made}. The strongest beat the weakest, but the whole list is not between them, as it would be if strength were the reason."));
    }
    let pays = if s.expectancy_r <= 0.0 { " Even so the strongest lost money after costs: strength made it less bad, not good." } else { "" };
    v("edge", format!("Strength helped: {made}; the gap of {}{ci} stands after testing {tested} together and held in the latest part.{pays}", r(c.diff_r)))
}

/// The comparisons of a run, before the correction: every pair's, then all together's when there are several.
pub struct Draft {
    pairs: Vec<Comparison>,
    all: Option<Comparison>,
    keep: u32,
    min_trades: usize,
}

impl Draft {
    pub fn new(books: &[Books], keep: u32, min_trades: usize, capital: f64, split: Option<Day>, bootstrap: u32) -> Self {
        let enough = |c: &Comparison| c.days >= MIN_DAYS && c.strongest.trades >= min_trades && c.weakest.trades >= min_trades;
        let judged = |mut c: Comparison| {
            c.p_value = c.p_value.filter(|_| enough(&c));
            c
        };
        let pairs: Vec<Comparison> = books
            .iter()
            .map(|b| {
                let sides = Comparison { strongest: side(&b.strongest, capital), whole: side(&b.whole, capital), weakest: side(&b.weakest, capital), ..Comparison::default() };
                let c = compare(&[b], &[&sides], split, bootstrap);
                judged(Comparison { row: Some(b.row), col: Some(b.col), days: b.days, list_days: b.list_days, strongest: sides.strongest, whole: sides.whole, weakest: sides.weakest, ..c })
            })
            .collect();
        let all = (books.len() > 1).then(|| {
            let c = compare(&books.iter().collect::<Vec<_>>(), &pairs.iter().collect::<Vec<_>>(), split, bootstrap);
            // The most days any one screen's list was pruned on: the same days are not counted once a screen.
            judged(Comparison { days: pairs.iter().map(|p| p.days).max().unwrap_or(0), list_days: pairs.iter().map(|p| p.list_days).max().unwrap_or(0), ..c })
        });
        Self { pairs, all, keep, min_trades }
    }

    /// The p-values that join the matrix's family, in order.
    pub fn p_values(&self) -> Vec<f64> {
        self.pairs.iter().chain(&self.all).filter_map(|c| c.p_value).collect()
    }

    /// The report, given which of [`Self::p_values`] passed the correction and what it counted (in words).
    pub fn finish(mut self, passed: &[bool], tested: &str) -> StrengthReport {
        let mut passed = passed.iter().copied();
        for c in self.pairs.iter_mut().chain(&mut self.all) {
            c.holm = c.p_value.is_some() && passed.next().unwrap_or(false);
            c.verdict = verdict(c, self.keep, self.min_trades, tested);
        }
        let verdict = self.all.as_ref().or(self.pairs.first()).map(|c| c.verdict.clone()).unwrap_or_default();
        StrengthReport { keep: self.keep, verdict, pairs: self.pairs }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::day_str;

    /// One trade a day from day 0, of `r(day)`.
    fn trades(days: i64, r: impl Fn(i64) -> f64) -> Vec<TradeRecord> {
        (0..days).map(|d| crate::stats::tests::trade(&day_str(d), r(d), r(d) * 1000.0)).collect()
    }

    fn books<'a>(row: usize, days: usize, s: &'a [TradeRecord], w: &'a [TradeRecord], l: &'a [TradeRecord]) -> Books<'a> {
        Books { row, col: 0, days, list_days: days + 5, strongest: s.iter().collect(), whole: w.iter().collect(), weakest: l.iter().collect() }
    }

    /// Wins of 1R every `win`-th day, else −1R... spread so a mean of `m` stays through the period.
    fn around(m: f64) -> impl Fn(i64) -> f64 {
        move |d| m + if d % 2 == 0 { 0.5 } else { -0.5 }
    }

    fn report(b: &[Books], split: i64) -> StrengthReport {
        let d = Draft::new(b, 30, 50, 1e6, Some(split), 500);
        let ps = d.p_values();
        let pass = crate::matrix::holm(&ps, 0.05);
        d.finish(&pass, "3 tests")
    }

    #[test]
    fn a_real_order_is_said_and_a_lack_of_one_too() {
        let (hi, mid, lo) = (trades(100, around(0.4)), trades(100, around(0.1)), trades(100, around(-0.2)));
        let r = report(&[books(0, 100, &hi, &mid, &lo)], 70);
        let c = &r.pairs[0];
        assert!((c.diff_r - 0.6).abs() < 1e-9 && c.holm, "{c:?}");
        assert!((c.oos_diff_r.unwrap() - 0.6).abs() < 1e-9);
        assert_eq!((c.strongest.trades, c.strongest.win_rate, c.weakest.win_rate), (100, 50.0, 50.0));
        // Winners of 0.9R and losers of 0.1R.
        assert!((c.strongest.profit_factor.unwrap() - 9.0).abs() < 1e-9);
        assert_eq!(r.verdict.kind, "edge");
        assert!(r.verdict.text.starts_with("Strength helped: the strongest 30 made +0.40R a trade, the whole list +0.10R, the weakest 30 -0.20R"), "{}", r.verdict.text);
        assert!(!r.verdict.text.contains("lost money"));
        // The same three with the names turned round, and with no difference.
        assert_eq!(report(&[books(0, 100, &lo, &mid, &hi)], 70).verdict.kind, "noEdge");
        assert_eq!(report(&[books(0, 100, &mid, &mid, &mid)], 70).verdict.kind, "noEdge");
        // Better than the weakest, but the whole list better still: strength is not the reason.
        let r = report(&[books(0, 100, &mid, &hi, &lo)], 70);
        assert_eq!(r.verdict.kind, "inconclusive");
        assert!(r.verdict.text.contains("not between them"));
        // In order, all of them losing: helped, and said to lose.
        let (a, b, c) = (trades(100, around(-0.1)), trades(100, around(-0.4)), trades(100, around(-0.7)));
        assert!(report(&[books(0, 100, &a, &b, &c)], 70).verdict.text.contains("lost money after costs"));
    }

    #[test]
    fn thin_or_fading_evidence_is_called_so() {
        let (hi, mid, lo) = (trades(100, around(0.4)), trades(100, around(0.1)), trades(100, around(-0.2)));
        let kind = |b: Books| {
            let r = report(&[b], 70);
            (r.pairs[0].p_value.is_some(), r.verdict.kind.clone(), r.verdict.text.clone())
        };
        let (judged, k, text) = kind(books(0, 100, &hi, &mid, &lo[..49]));
        assert_eq!((judged, k.as_str()), (false, "insufficient"), "{text}");
        assert!(text.contains("Too thin") && text.contains("49 among the weakest"));
        assert_eq!(kind(books(0, 19, &hi, &mid, &lo)).1, "insufficient", "too few days");
        assert!(kind(books(0, 0, &[], &[], &[])).2.contains("no list ever had more than 30"));
        // The hold-out: too few trades to check, or the other way round there.
        assert!(kind(books(0, 100, &hi[..80], &mid, &lo[..80])).2.contains("too few to check"));
        let fades = trades(100, |d| around(if d < 70 { 0.8 } else { -0.5 })(d));
        assert_eq!(kind(books(0, 100, &fades, &mid, &lo)).1, "decays");
        // A gap inside the noise.
        let noise = |m: f64| trades(100, move |d| m + ((d * 37 % 101) as f64 / 50.0 - 1.0) * 3.0);
        let (n1, n2) = (noise(0.1), trades(100, |d| ((d * 53 % 101) as f64 / 50.0 - 1.0) * 3.0));
        let r = report(&[books(0, 100, &n1, &n1, &n2)], 70);
        assert!(!r.pairs[0].holm && r.verdict.kind != "edge", "{r:?}");
    }

    #[test]
    fn pairs_compare_with_themselves_only() {
        // Pair 0 makes 1R whoever trades and has mostly strong names; pair 1 loses 1R, mostly weak ones.
        // Thrown together the strongest would look 0.98R better; neither pair shows any difference.
        let (good, bad) = (trades(200, |_| 1.0), trades(200, |_| -1.0));
        let r = Draft::new(&[books(0, 200, &good, &good, &good[..50]), books(1, 200, &bad[..50], &bad, &bad)], 30, 50, 1e6, Some(20), 200).finish(&[], "3 tests");
        assert_eq!(r.pairs.iter().map(|p| p.diff_r).collect::<Vec<_>>(), [0.0, 0.0]);
        assert_eq!(r.verdict.kind, "noEdge");
        assert!(r.verdict.text.contains("made +0.00R a trade, the whole list +0.00R"), "{}", r.verdict.text);
        // Every judged comparison counts in the family: the two, and the one over both.
        assert_eq!(Draft::new(&[books(0, 200, &good, &good, &good[..50]), books(1, 200, &bad[..50], &bad, &bad)], 30, 50, 1e6, None, 200).p_values().len(), 3);
    }

    #[test]
    fn only_trades_entered_on_the_days_compared_are_read() {
        let all = trades(10, |_| 1.0);
        let days: HashSet<Day> = [2, 5, 40].into();
        assert_eq!(on_days(&all, &days).iter().map(|t| t.day.clone()).collect::<Vec<_>>(), [day_str(2), day_str(5)]);
    }
}
