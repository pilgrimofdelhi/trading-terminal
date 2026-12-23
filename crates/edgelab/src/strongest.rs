//! Does keeping the strongest names of a list help? The Trade Plan's "Keep
//! strongest" tested: every screen × entry of a shortlist run is traded three
//! ways over the same days, on the day's whole list, on its strongest N and
//! on its weakest N, ranked by the Trade Plan's own score
//! ([`tradoor_engine::strength`]) at the close before.
//!
//! - **Days compared**: only those whose list had more than N ranked names. On
//!   the others the three are the same trades and would only blur the answer.
//!   (The matrix's own cells keep every day, as they would be traded.)
//! - **The questions**, both in net R a trade after every cost: does strength
//!   order the trades (the strongest less the *weakest*), and is it worth
//!   pruning for (the strongest less the *whole list*, which is what he would
//!   trade otherwise)? Only both together are "strength helped".
//! - **The noise**: the run's sessions are resampled with all three books'
//!   trades of a session together, so the gaps are paired by day (the
//!   strongest are part of the whole list, and share the market's day with the
//!   weakest). A trade held for days overlaps the next ones, so sessions are
//!   drawn in blocks of consecutive ones, as long as nine in ten of the trades
//!   were held (one session for intraday entries: plain days, as elsewhere).
//! - **All pairs together** answer the run's one line. Each pair compares only
//!   with itself (weighted by its trades), so a pair that made more and also
//!   had more strong names does not pass for strength; and a stock entered on
//!   one day under several screens or exits is one entry shared among them,
//!   not several.
//! - **Many tests**: both gaps of each judged comparison, and of the one over
//!   all, join the matrix's own family: Holm's correction counts them with the
//!   pairs.
//! - **Order**: a real effect puts the strongest above the whole list and the
//!   whole above the weakest, also in the held-out latest part. Any of these
//!   missing, or trades on too few days, and the verdict says so.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::data::{Day, parse_day};
use crate::matrix::p_value;
use crate::sim::{EquityPoint, TradeRecord};
use crate::stats::{self, MIN_OOS_TRADES, Verdict};

/// With entries on fewer days than this on any side nothing is said, however many trades they made.
pub const MIN_DAYS: usize = 20;
/// Nor on fewer than this many blocks' worth of days: trades held for days say less a day.
pub const MIN_BLOCKS: usize = 10;
/// The days with entries the held-out part needs on each side.
pub const MIN_OOS_DAYS: usize = 10;

/// One way of trading the lists, over the days compared.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Side {
    /// All pairs together: a stock entered on one day under several pairs once.
    pub trades: usize,
    /// The days it entered on.
    pub entry_days: usize,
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
#[serde(default, rename_all = "camelCase")]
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
    /// The strongest less the weakest: does strength order the trades?
    pub vs_weakest: Gap,
    /// The strongest less the whole list: is it worth keeping only them?
    pub vs_whole: Gap,
    /// Sessions a block of the resampling holds.
    pub block: usize,
    pub verdict: Verdict,
}

/// The strongest's expectancy less another side's.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Gap {
    /// R a trade, with its bootstrap 90% interval.
    pub diff_r: f64,
    pub ci90: Option<[f64; 2]>,
    /// The same over the held-out latest part, where every side has the entries for it.
    pub oos_diff_r: Option<f64>,
    /// One-sided p-value of "no better"; none when too thin to be judged.
    pub p_value: Option<f64>,
    /// Passed Holm's correction with everything else the run tested.
    pub holm: bool,
}

impl Gap {
    /// Above zero through the correction, and in the held-out part too.
    fn stands(&self) -> bool {
        self.holm && self.diff_r > 0.0 && self.oos_diff_r.is_some_and(|o| o > 0.0)
    }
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
    let entry_days = trades.iter().map(|t| t.day.as_str()).collect::<HashSet<_>>().len();
    Side { trades: s.trades, entry_days, expectancy_r: s.expectancy_r, win_rate: s.win_rate, profit_factor: s.profit_factor, net: s.net, max_dd_pct: s.max_dd_pct, max_dd_r: s.max_dd_r }
}

/// A pair's weight among the others: its trades on both sides (harmonic, so one side alone counts for nothing).
fn weight(a: f64, b: f64) -> f64 {
    if a > 0.0 && b > 0.0 { a * b / (a + b) } else { 0.0 }
}

/// Sums of a pair's R and entries: the strongest's, the whole list's, the weakest's.
type Sums = [f64; 6];

/// The three expectancies over several pairs, each pair's weighted by its strongest and weakest entries; none
/// where no pair has all three.
fn expectancies(sums: &[Sums]) -> Option<[f64; 3]> {
    let (mut w, mut out) = (0.0, [0.0; 3]);
    for s in sums.iter().filter(|s| s[1] > 0.0 && s[3] > 0.0 && s[5] > 0.0) {
        let k = weight(s[1], s[5]);
        w += k;
        (0..3).for_each(|i| out[i] += k * s[2 * i] / s[2 * i + 1]);
    }
    (w > 0.0).then(|| out.map(|x| x / w))
}

/// Sessions nine in ten of `trades` were held over, the day of the entry included.
fn held(trades: &[&TradeRecord], at: &dyn Fn(&str) -> usize) -> usize {
    let mut n: Vec<usize> = trades.iter().map(|t| at(&t.exit_day).saturating_sub(at(&t.day)) + 1).collect();
    n.sort_unstable();
    n.get((n.len() * 9).div_ceil(10).saturating_sub(1)).copied().unwrap_or(1)
}

/// The comparison of `books` (one pair, or several each against itself), before its verdict. `sides`: each
/// book's own figures; `sessions`: the run's, in order.
fn compare(books: &[&Books], sides: &[&Comparison], sessions: &[Day], split: Option<Day>, bootstrap: u32) -> Comparison {
    let at = |day: &str| {
        let d = parse_day(day).unwrap_or(0);
        sessions.partition_point(|s| *s < d).min(sessions.len().saturating_sub(1))
    };
    let of = |b: &Books<'_>| -> [Vec<usize>; 3] { [&b.strongest, &b.whole, &b.weakest].map(|v| v.iter().map(|t| at(&t.day)).collect()) };
    // How many pairs entered the same stock on the same day, on each side: it is one entry, shared among them.
    let mut shared: HashMap<(usize, usize, &str), BTreeSet<usize>> = HashMap::new();
    for (k, b) in books.iter().enumerate() {
        for (i, v) in [&b.strongest, &b.whole, &b.weakest].into_iter().enumerate() {
            for t in v {
                shared.entry((i, at(&t.day), t.symbol.as_str())).or_default().insert(k);
            }
        }
    }
    // By session, each pair's sums.
    let mut by_day: Vec<Vec<(usize, Sums)>> = vec![Vec::new(); sessions.len()];
    let mut entered: [BTreeSet<usize>; 3] = Default::default();
    for (k, b) in books.iter().enumerate() {
        let days = of(b);
        for (i, v) in [&b.strongest, &b.whole, &b.weakest].into_iter().enumerate() {
            for (t, &d) in v.iter().zip(&days[i]) {
                let part = 1.0 / shared[&(i, d, t.symbol.as_str())].len() as f64;
                let row = &mut by_day[d];
                let j = row.iter().position(|x| x.0 == k).unwrap_or_else(|| {
                    row.push((k, [0.0; 6]));
                    row.len() - 1
                });
                row[j].1[2 * i] += t.r * part;
                row[j].1[2 * i + 1] += part;
                entered[i].insert(d);
            }
        }
    }
    let total = |days: &mut dyn Iterator<Item = usize>| {
        let mut sums = vec![[0.0; 6]; books.len()];
        for d in days {
            for (k, x) in &by_day[d] {
                (0..6).for_each(|i| sums[*k][i] += x[i]);
            }
        }
        sums
    };
    let block = books.iter().flat_map(|b| [&b.strongest, &b.whole, &b.weakest]).map(|v| held(v, &at)).max().unwrap_or(1);
    let all = total(&mut (0..sessions.len()));
    let made = expectancies(&all).unwrap_or_default();
    let boot = |i: usize| {
        stats::bootstrap_blocks(sessions.len(), block, bootstrap, 0x57e4_0000 ^ sessions.len() as u64, |picked| {
            let e = expectancies(&total(&mut picked.iter().copied()))?;
            Some(e[0] - e[i])
        })
    };
    let from = split.map(|s| sessions.partition_point(|d| *d < s));
    let oos = from.and_then(|from| {
        let sums = total(&mut (from..sessions.len()));
        let enough = (0..3).all(|i| sums.iter().map(|s| s[2 * i + 1]).sum::<f64>() + 1e-9 >= MIN_OOS_TRADES as f64 && entered[i].range(from..).count() >= MIN_OOS_DAYS);
        expectancies(&sums).filter(|_| enough)
    });
    let gap = |i: usize| {
        let b = boot(i);
        let diff_r = made[0] - made[i];
        Gap { diff_r, ci90: b.map(|b| b.0), oos_diff_r: oos.map(|o| o[0] - o[i]), p_value: Some(p_value(diff_r, b.map(|b| b.1))), holm: false }
    };
    // The sides over every pair: no drawdown, as the pairs are books of their own that trade many of the same names.
    let weights: Vec<f64> = all.iter().map(|s| if s[3] > 0.0 { weight(s[1], s[5]) } else { 0.0 }).collect();
    let w: f64 = weights.iter().sum();
    let side = |i: usize, f: fn(&Comparison) -> &Side| Side {
        trades: all.iter().map(|s| s[2 * i + 1]).sum::<f64>().round() as usize,
        entry_days: entered[i].len(),
        expectancy_r: made[i],
        win_rate: if w > 0.0 { sides.iter().zip(&weights).map(|(c, k)| f(c).win_rate * k).sum::<f64>() / w } else { 0.0 },
        net: sides.iter().map(|c| f(c).net).sum(),
        ..Side::default()
    };
    Comparison { strongest: side(0, |c| &c.strongest), whole: side(1, |c| &c.whole), weakest: side(2, |c| &c.weakest), vs_weakest: gap(2), vs_whole: gap(1), block, ..Comparison::default() }
}

fn r(x: f64) -> String {
    format!("{x:+.2}R")
}

/// Rupees in lakh or crore where large, as the panel writes them.
fn rs(x: f64) -> String {
    let (sign, a) = (if x < -0.5 { "-" } else { "" }, x.abs());
    match a {
        _ if a >= 1e7 => format!("{sign}₹{:.2}Cr", a / 1e7),
        _ if a >= 1e5 => format!("{sign}₹{:.2}L", a / 1e5),
        _ if a >= 1e3 => format!("{sign}₹{:.1}K", a / 1e3),
        _ => format!("{sign}₹{a:.0}"),
    }
}

/// The days with entries a side needs: more when the trades were held for days.
fn days_needed(block: usize) -> usize {
    MIN_DAYS.max(MIN_BLOCKS * block)
}

/// Whether every side has the entries, on enough different days, to be judged.
fn enough(c: &Comparison, min_trades: usize) -> bool {
    [&c.strongest, &c.whole, &c.weakest].iter().all(|s| s.trades >= min_trades && s.entry_days >= days_needed(c.block))
}

/// What a comparison says, in one plain sentence or two. `tested`: everything the correction counted, in words.
fn verdict(c: &Comparison, keep: u32, min_trades: usize, tested: &str) -> Verdict {
    let v = |kind: &str, text: String| Verdict { kind: kind.into(), text };
    let (s, w, l) = (&c.strongest, &c.whole, &c.weakest);
    if c.days == 0 {
        return v("insufficient", format!("Nothing to compare: no list ever had more than {keep} names with a rank, so none was pruned. Try a smaller number, or a screen with longer lists."));
    }
    if !enough(c, min_trades) {
        return v(
            "insufficient",
            format!(
                "Too thin to say whether strength helps: {} trades on {} days among the strongest and {} on {} among the weakest (at least {min_trades} on {} different days needed on each side).",
                s.trades,
                s.entry_days,
                l.trades,
                l.entry_days,
                days_needed(c.block)
            ),
        );
    }
    let made = format!("the strongest {keep} made {} a trade, the whole list {}, the weakest {keep} {}", r(s.expectancy_r), r(w.expectancy_r), r(l.expectancy_r));
    // Fewer trades can earn less even when each is better.
    let less = if s.net < w.net { format!(" In total the strongest made less: {} against {} for the whole list, on {} trades against {}.", rs(s.net), rs(w.net), s.trades, w.trades) } else { String::new() };
    let gap = |g: &Gap| format!("{}{}", r(g.diff_r), g.ci90.map(|[lo, hi]| format!(" (90% interval {}…{})", r(lo), r(hi))).unwrap_or_default());
    let g = &c.vs_weakest;
    if g.diff_r <= 0.0 {
        return v("noEdge", format!("No sign that strength helps: {made}.{less}"));
    }
    match g.oos_diff_r {
        None => return v("inconclusive", format!("Not proven: {made}, but the held-out latest part has too few entries (at least {MIN_OOS_TRADES} on {MIN_OOS_DAYS} days a side) to check that it holds.{less}")),
        Some(o) if o <= 0.0 => return v("decays", format!("Did not hold: {made}, but in the held-out latest part the strongest were {} a trade against the weakest.{less}", r(o))),
        _ => {}
    }
    if !g.holm {
        return v("inconclusive", format!("Could be luck: {made}; the strongest's lead of {} over the weakest is not enough after testing {tested} together.{less}", gap(g)));
    }
    if w.expectancy_r <= l.expectancy_r {
        return v("inconclusive", format!("Not proven: {made}. The strongest beat the weakest, but the whole list did no better than the weakest, as it would if strength were the reason.{less}"));
    }
    let h = &c.vs_whole;
    if !h.stands() {
        let why = match h.oos_diff_r {
            _ if h.diff_r <= 0.0 => "they made no more a trade".to_string(),
            Some(o) if o <= 0.0 => format!("in the held-out latest part they were {} a trade against it", r(o)),
            _ => format!("their lead of {} over it is not enough after testing {tested} together", gap(h)),
        };
        return v("orders", format!("Strength put the trades in order, but keeping only the strongest is not shown to beat the whole list: {made}; {why}.{less}"));
    }
    let pays = if s.expectancy_r <= 0.0 { " Even so the strongest lost money after costs: strength made it less bad, not good." } else { "" };
    v("edge", format!("Strength helped: {made}. The strongest's lead of {} over the whole list and of {} over the weakest both stand after testing {tested} together and held in the latest part.{pays}{less}", gap(h), gap(g)))
}

/// The comparisons of a run, before the correction: every pair's, then all together's when there are several.
pub struct Draft {
    pairs: Vec<Comparison>,
    all: Option<Comparison>,
    keep: u32,
    min_trades: usize,
}

impl Draft {
    /// `sessions`: every session of the run, in order.
    pub fn new(books: &[Books], keep: u32, min_trades: usize, capital: f64, sessions: &[Day], split: Option<Day>, bootstrap: u32) -> Self {
        let judged = |mut c: Comparison| {
            if !enough(&c, min_trades) {
                (c.vs_weakest.p_value, c.vs_whole.p_value) = (None, None);
            }
            c
        };
        let pairs: Vec<Comparison> = books
            .iter()
            .map(|b| {
                let sides = Comparison { strongest: side(&b.strongest, capital), whole: side(&b.whole, capital), weakest: side(&b.weakest, capital), ..Comparison::default() };
                let c = compare(&[b], &[&sides], sessions, split, bootstrap);
                judged(Comparison { row: Some(b.row), col: Some(b.col), days: b.days, list_days: b.list_days, strongest: sides.strongest, whole: sides.whole, weakest: sides.weakest, ..c })
            })
            .collect();
        let all = (books.len() > 1).then(|| {
            let c = compare(&books.iter().collect::<Vec<_>>(), &pairs.iter().collect::<Vec<_>>(), sessions, split, bootstrap);
            // The most days any one screen's list was pruned on: the same days are not counted once a screen.
            judged(Comparison { days: pairs.iter().map(|p| p.days).max().unwrap_or(0), list_days: pairs.iter().map(|p| p.list_days).max().unwrap_or(0), ..c })
        });
        Self { pairs, all, keep, min_trades }
    }

    /// The p-values that join the matrix's family, in order.
    pub fn p_values(&self) -> Vec<f64> {
        self.pairs.iter().chain(&self.all).flat_map(|c| [&c.vs_weakest, &c.vs_whole]).filter_map(|g| g.p_value).collect()
    }

    /// The report, given which of [`Self::p_values`] passed the correction and what it counted (in words).
    pub fn finish(mut self, passed: &[bool], tested: &str) -> StrengthReport {
        let mut passed = passed.iter().copied();
        for c in self.pairs.iter_mut().chain(&mut self.all) {
            for g in [&mut c.vs_weakest, &mut c.vs_whole] {
                g.holm = g.p_value.is_some() && passed.next().unwrap_or(false);
            }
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

    /// One trade a day from day 0, of `r(day)`, in a stock of its own each day.
    fn trades(days: i64, r: impl Fn(i64) -> f64) -> Vec<TradeRecord> {
        (0..days).map(|d| crate::stats::tests::trade(&day_str(d), r(d), r(d) * 1000.0)).collect()
    }

    fn books<'a>(row: usize, days: usize, s: &'a [TradeRecord], w: &'a [TradeRecord], l: &'a [TradeRecord]) -> Books<'a> {
        Books { row, col: 0, days, list_days: days + 5, strongest: s.iter().collect(), whole: w.iter().collect(), weakest: l.iter().collect() }
    }

    /// `m` a trade, half above and half below it.
    fn around(m: f64) -> impl Fn(i64) -> f64 {
        move |d| m + if d % 2 == 0 { 0.5 } else { -0.5 }
    }

    fn draft(b: &[Books], split: Option<i64>) -> Draft {
        Draft::new(b, 30, 50, 1e6, &(0..200).collect::<Vec<_>>(), split, 500)
    }

    fn report(b: &[Books], split: i64) -> StrengthReport {
        let d = draft(b, Some(split));
        let pass = crate::matrix::holm(&d.p_values(), 0.05);
        d.finish(&pass, "3 tests")
    }

    #[test]
    fn helped_needs_a_lead_on_the_weakest_and_on_the_whole_list() {
        let (hi, mid, lo) = (trades(100, around(0.4)), trades(100, around(0.1)), trades(100, around(-0.2)));
        let r = report(&[books(0, 100, &hi, &mid, &lo)], 70);
        let c = &r.pairs[0];
        assert!((c.vs_weakest.diff_r - 0.6).abs() < 1e-9 && (c.vs_whole.diff_r - 0.3).abs() < 1e-9);
        assert!(c.vs_weakest.stands() && c.vs_whole.stands() && (c.vs_whole.oos_diff_r.unwrap() - 0.3).abs() < 1e-9, "{c:?}");
        assert_eq!((c.strongest.trades, c.strongest.entry_days, c.strongest.win_rate, c.block), (100, 100, 50.0, 1));
        // Winners of 0.9R and losers of 0.1R.
        assert!((c.strongest.profit_factor.unwrap() - 9.0).abs() < 1e-9);
        assert_eq!(r.verdict.kind, "edge");
        assert!(r.verdict.text.starts_with("Strength helped: the strongest 30 made +0.40R a trade, the whole list +0.10R, the weakest 30 -0.20R."), "{}", r.verdict.text);
        assert!(!r.verdict.text.contains("lost money") && !r.verdict.text.contains("In total"));
        // The strongest about as good as the whole list, both far above the weakest: ordered, not helped.
        let r = report(&[books(0, 100, &hi, &hi, &lo)], 70);
        assert!(r.pairs[0].vs_weakest.stands());
        assert_eq!(r.verdict.kind, "orders");
        assert!(r.verdict.text.starts_with("Strength put the trades in order, but keeping only the strongest is not shown to beat the whole list"), "{}", r.verdict.text);
        // Better on average but well inside the noise of the whole list's own trades.
        let whole = trades(100, |d| 0.3 + ((d * 37 % 101) as f64 / 50.0 - 1.0) * 2.0);
        let r = report(&[books(0, 100, &hi, &whole, &lo)], 70);
        assert_eq!(r.verdict.kind, "orders", "{}", r.verdict.text);
        // Ahead of the whole list overall, behind it in the held-out part.
        let whole = trades(100, |d| around(if d < 70 { -0.1 } else { 0.5 })(d));
        let r = report(&[books(0, 100, &hi, &whole, &lo)], 70);
        assert!(r.verdict.kind == "orders" && r.verdict.text.contains("in the held-out latest part they were -0.10R"), "{}", r.verdict.text);
        // Turned round, and with no difference.
        assert_eq!(report(&[books(0, 100, &lo, &mid, &hi)], 70).verdict.kind, "noEdge");
        assert_eq!(report(&[books(0, 100, &mid, &mid, &mid)], 70).verdict.kind, "noEdge");
        // The whole list no better than the weakest: strength is not the reason.
        assert_eq!(report(&[books(0, 100, &hi, &lo, &mid)], 70).verdict.kind, "inconclusive");
        // In order, all of them losing: helped, and said to lose.
        let (a, b, c) = (trades(100, around(-0.1)), trades(100, around(-0.4)), trades(100, around(-0.7)));
        let r = report(&[books(0, 100, &a, &b, &c)], 70);
        assert!(r.verdict.kind == "edge" && r.verdict.text.contains("lost money after costs"));
    }

    #[test]
    fn a_smaller_total_is_said() {
        // Three trades a day at 0.2R against one at 0.4R: better each, less in all.
        let (hi, lo) = (trades(100, around(0.4)), trades(100, around(-0.2)));
        let whole: Vec<TradeRecord> = (0..3).flat_map(|_| trades(100, around(0.2))).collect();
        let r = report(&[books(0, 100, &hi, &whole, &lo)], 70);
        assert!((r.pairs[0].strongest.net - 40_000.0).abs() < 1e-6 && (r.pairs[0].whole.net - 60_000.0).abs() < 1e-6);
        assert!(r.verdict.text.ends_with("In total the strongest made less: ₹40.0K against ₹60.0K for the whole list, on 100 trades against 300."), "{}", r.verdict.text);
        assert_eq!([rs(-1_50_000.0), rs(2.5e7), rs(12.0)], ["-₹1.50L", "₹2.50Cr", "₹12"]);
    }

    #[test]
    fn thin_or_fading_evidence_is_called_so() {
        let (hi, mid, lo) = (trades(100, around(0.4)), trades(100, around(0.1)), trades(100, around(-0.2)));
        let kind = |b: Books| {
            let r = report(&[b], 70);
            (r.pairs[0].vs_whole.p_value.is_some(), r.verdict.kind.clone(), r.verdict.text.clone())
        };
        let (judged, k, text) = kind(books(0, 100, &hi, &mid, &lo[..49]));
        assert_eq!((judged, k.as_str()), (false, "insufficient"), "{text}");
        assert!(text.contains("Too thin") && text.contains("49 on 49 among the weakest"));
        // Trades enough, all of them on nineteen days; however many days the lists were long on.
        let packed: Vec<TradeRecord> = (0..6).flat_map(|_| trades(19, around(-0.2))).collect();
        let (judged, k, text) = kind(books(0, 100, &hi, &mid, &packed));
        assert_eq!((judged, k.as_str()), (false, "insufficient"));
        assert!(text.contains("114 on 19 among the weakest (at least 50 on 20 different days"), "{text}");
        assert!(kind(books(0, 0, &[], &[], &[])).2.contains("no list ever had more than 30"));
        // The hold-out: too few entries, or on too few days, or the other way round there.
        assert!(kind(books(0, 100, &hi[..80], &mid, &lo[..80])).2.contains("too few entries"));
        let mut late = trades(70, around(-0.2));
        late.extend((0..4).flat_map(|_| trades(75, around(-0.2)).split_off(70)));
        assert!(kind(books(0, 100, &hi, &mid, &late)).2.contains("too few entries"), "twenty trades on five days");
        let fades = trades(100, |d| around(if d < 70 { 0.8 } else { -0.5 })(d));
        assert_eq!(kind(books(0, 100, &fades, &mid, &lo)).1, "decays");
        // A gap inside the noise.
        let (n1, n2) = (trades(100, |d| 0.1 + ((d * 37 % 101) as f64 / 50.0 - 1.0) * 3.0), trades(100, |d| ((d * 53 % 101) as f64 / 50.0 - 1.0) * 3.0));
        assert_ne!(kind(books(0, 100, &n1, &n1, &n2)).1, "edge");
    }

    #[test]
    fn trades_held_for_days_are_drawn_in_blocks_and_need_more_days() {
        // Runs of ten good days and ten bad ones, each trade held six sessions.
        let runs = |m: f64| {
            let mut t = trades(180, move |d| m + if d / 10 % 2 == 0 { 1.0 } else { -1.0 });
            t.iter_mut().for_each(|t| t.exit_day = day_str(parse_day(&t.day).unwrap() + 5));
            t
        };
        let (hi, flat) = (runs(0.3), trades(180, around(0.0)));
        let held = report(&[books(0, 180, &hi, &flat, &flat)], 70);
        assert_eq!(held.pairs[0].block, 6);
        let mut quick = hi.clone();
        quick.iter_mut().for_each(|t| t.exit_day = t.day.clone());
        let intraday = report(&[books(0, 180, &quick, &flat, &flat)], 70);
        let width = |r: &StrengthReport| r.pairs[0].vs_whole.ci90.map(|[a, b]| b - a).unwrap();
        assert!(width(&held) > 1.5 * width(&intraday), "{} against {}", width(&held), width(&intraday));
        // Fifty-nine days of entries are under ten blocks of six.
        assert_eq!(report(&[books(0, 180, &hi[..59], &hi, &hi)], 40).verdict.kind, "insufficient");
    }

    #[test]
    fn pairs_compare_with_themselves_only() {
        // Pair 0 makes 1R whoever trades and has mostly strong names; pair 1 loses 1R, mostly weak ones.
        // Thrown together the strongest would look far better; neither pair shows any difference.
        let (good, mut bad) = (trades(200, |_| 1.0), trades(200, |_| -1.0));
        bad.iter_mut().for_each(|t| t.symbol = "B_NS".into());
        let both = || [books(0, 200, &good, &good, &good[..50]), books(1, 200, &bad[..50], &bad, &bad)];
        let r = draft(&both(), Some(20)).finish(&[], "3 tests");
        assert_eq!(r.pairs.iter().map(|p| p.vs_weakest.diff_r).collect::<Vec<_>>(), [0.0, 0.0]);
        assert_eq!(r.verdict.kind, "noEdge");
        assert!(r.verdict.text.contains("made +0.00R a trade, the whole list +0.00R"), "{}", r.verdict.text);
        // Both gaps of every judged comparison count in the family: the two pairs', and those over both.
        assert_eq!(draft(&both(), None).p_values().len(), 6);
    }

    #[test]
    fn one_stock_under_many_pairs_is_one_entry() {
        // The same forty trades under five exits: two hundred records, forty entries, still too few.
        let (hi, mid, lo) = (trades(40, around(0.4)), trades(40, around(0.1)), trades(40, around(-0.2)));
        let many: Vec<Books> = (0..5).map(|k| books(k, 100, &hi, &mid, &lo)).collect();
        let r = report(&many, 20);
        assert_eq!(r.verdict.kind, "insufficient", "{}", r.verdict.text);
        assert!(r.verdict.text.contains("40 trades on 40 days among the strongest"), "{}", r.verdict.text);
        // With enough of them, the five say what one says, no more surely.
        let (hi, mid, lo) = (trades(100, around(0.4)), trades(100, around(0.1)), trades(100, around(-0.2)));
        let of = |n: usize| {
            let b: Vec<Books> = (0..n).map(|k| books(k, 100, &hi, &mid, &lo)).collect();
            let d = draft(&b, Some(70));
            d.all.unwrap_or_else(|| d.pairs[0].clone())
        };
        let (one, five) = (of(1), of(5));
        assert_eq!((five.strongest.trades, five.strongest.entry_days), (100, 100));
        assert!((one.vs_whole.diff_r - five.vs_whole.diff_r).abs() < 1e-9);
        let (a, b) = (one.vs_whole.ci90.unwrap(), five.vs_whole.ci90.unwrap());
        assert!((a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
    }

    #[test]
    fn only_trades_entered_on_the_days_compared_are_read() {
        let all = trades(10, |_| 1.0);
        let days: HashSet<Day> = [2, 5, 40].into();
        assert_eq!(on_days(&all, &days).iter().map(|t| t.day.clone()).collect::<Vec<_>>(), [day_str(2), day_str(5)]);
    }
}
