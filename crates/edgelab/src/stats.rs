//! The statistics of a set of trades, honestly: everything net of charges,
//! slippage and MTF interest; R is net P&L over the trade's initial risk.
//!
//! - **Expectancy** is the mean net R, with a bootstrap 90% interval. The
//!   *days* are resampled with replacement, each with all its trades (the
//!   5th and 95th percentiles of the resampled means; a fixed seed, so a run
//!   reads the same twice): breakouts on one day move together (a market-wide
//!   up day lifts them all), so resampling trades one by one would treat ten
//!   trades of one day as ten independent tries and narrow the interval.
//! - **Drawdown** in rupees and percent is on the daily equity curve (open
//!   carried positions marked at the close); in R on the running sum of R in
//!   the order trades closed.
//! - **In-sample / out-of-sample**: trades are split by their entry day at
//!   the split day (the latest `oosFraction` of the period's trading days held
//!   out). Nothing was fitted on either half (the rules are fixed), so the
//!   split is a check that the result is not one lucky stretch.
//! - Fewer than [`MIN_TRADES`] trades: "not enough trades to judge"; an
//!   edge needs at least [`MIN_OOS_TRADES`] out-of-sample trades too.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::data::{Day, day_str, parse_day};
use crate::sim::{EquityPoint, TradeRecord};

pub const MIN_TRADES: usize = 30;
/// Out-of-sample trades below this cannot confirm (or refute) an edge.
pub const MIN_OOS_TRADES: usize = 15;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub trades: usize,
    pub wins: usize,
    pub losses: usize,
    pub win_rate: f64,
    pub avg_win_r: f64,
    pub avg_loss_r: f64,
    pub expectancy_r: f64,
    pub expectancy_rs: f64,
    /// Σ net of winners ÷ |Σ net of losers|; none without a loser.
    pub profit_factor: Option<f64>,
    pub gross: f64,
    pub charges: f64,
    pub interest: f64,
    /// Rupees given up to slippage (in the prices, so already in `gross` and `net`). Old runs: none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slippage: Option<f64>,
    /// The average trade's costs in R: (charges + MTF interest + slippage) ÷ its initial risk. Old runs: none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_r: Option<f64>,
    pub net: f64,
    pub total_r: f64,
    pub max_dd_rs: f64,
    pub max_dd_pct: f64,
    pub max_dd_r: f64,
    pub longest_losing_streak: usize,
    pub avg_hold_min: f64,
    /// The share of trading days with a position open at some time, percent.
    pub exposure_pct: f64,
    /// Net over capital, percent.
    pub return_pct: f64,
    /// The return a year at that pace (250 trading days a year), percent.
    pub cagr_pct: Option<f64>,
    /// Bootstrap 90% interval of the expectancy, R.
    pub ci90: Option<[f64; 2]>,
    /// The bootstrap's standard error of the expectancy (the resampled means' spread), R.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub se_r: Option<f64>,
    pub enough: bool,
    pub days: usize,
    pub from: Option<String>,
    pub to: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub key: String,
    pub trades: usize,
    pub win_rate: f64,
    pub avg_r: f64,
    pub total_r: f64,
    pub net: f64,
    pub profit_factor: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bin {
    /// R, the bin's low edge; none: everything below the first.
    pub lo: Option<f64>,
    pub hi: Option<f64>,
    pub count: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CurvePoint {
    pub day: String,
    pub equity: f64,
    /// Below the running peak, percent (≤ 0).
    pub dd_pct: f64,
}

/// What the numbers say, in a sentence.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Verdict {
    /// `edge`, `noEdge`, `inconclusive`, `decays` (in-sample only) or `insufficient`.
    pub kind: String,
    pub text: String,
}

/// xorshift64*: enough for resampling, and the same every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn mean(xs: &[f64]) -> f64 {
    if xs.is_empty() { 0.0 } else { xs.iter().sum::<f64>() / xs.len() as f64 }
}

/// The `q` quantile (0..1) of sorted values, interpolated.
fn quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let pos = q * (sorted.len() - 1) as f64;
    let (lo, hi) = (pos.floor() as usize, pos.ceil() as usize);
    sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo as f64)
}

/// The bootstrap 90% interval of the mean of `rs`, each value its own draw (i.i.d.).
pub fn bootstrap_ci(rs: &[f64], iterations: u32, seed: u64) -> Option<[f64; 2]> {
    let groups: Vec<(f64, usize)> = rs.iter().map(|r| (*r, 1)).collect();
    bootstrap_ci_grouped(&groups, iterations, seed)
}

/// The bootstrap 90% interval of the mean per item of `groups` (each a sum
/// and a count: one day's trades), the groups resampled whole: a cluster
/// bootstrap, honest when items inside a group move together.
pub fn bootstrap_ci_grouped(groups: &[(f64, usize)], iterations: u32, seed: u64) -> Option<[f64; 2]> {
    bootstrap_grouped(groups, iterations, seed).map(|b| b.0)
}

/// [`bootstrap_ci_grouped`]'s interval and the resampled means' standard deviation (the standard error).
pub fn bootstrap_grouped(groups: &[(f64, usize)], iterations: u32, seed: u64) -> Option<([f64; 2], f64)> {
    let items: usize = groups.iter().map(|g| g.1).sum();
    if groups.len() < 2 || items < 2 || iterations == 0 {
        return None;
    }
    bootstrap_blocks(groups.len(), 1, iterations, seed, |picked| {
        let (sum, n) = picked.iter().fold((0.0, 0usize), |(sum, n), &i| (sum + groups[i].0, n + groups[i].1));
        Some(sum / n.max(1) as f64)
    })
}

/// The bootstrap 90% interval and standard error of any figure worked out from whole days: `of` is given the
/// days drawn (`days` of them, by index, with replacement), and is none for a draw that has no such figure.
/// With `block` over 1 they are drawn in runs of that many consecutive days (the last day followed by the
/// first): what lasts from one day into the next, a trade held for a week, stays together.
pub fn bootstrap_blocks(days: usize, block: usize, iterations: u32, seed: u64, of: impl Fn(&[usize]) -> Option<f64>) -> Option<([f64; 2], f64)> {
    if days < 2 || iterations == 0 {
        return None;
    }
    let mut rng = Rng(seed | 1);
    let mut picked = vec![0; days];
    let mut means: Vec<f64> = (0..iterations)
        .filter_map(|_| {
            for run in picked.chunks_mut(block.max(1)) {
                let start = rng.below(days);
                run.iter_mut().enumerate().for_each(|(i, p)| *p = (start + i) % days);
            }
            of(&picked)
        })
        .collect();
    if means.len() < 2 {
        return None;
    }
    means.sort_by(f64::total_cmp);
    let m = mean(&means);
    let sd = (means.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (means.len().max(2) - 1) as f64).sqrt();
    Some(([quantile(&means, 0.05), quantile(&means, 0.95)], sd))
}

/// Trades' net R summed by entry day: the groups of [`bootstrap_ci_grouped`].
fn by_day(trades: &[&TradeRecord]) -> Vec<(f64, usize)> {
    let mut m: BTreeMap<&str, (f64, usize)> = BTreeMap::new();
    for t in trades {
        let e = m.entry(t.day.as_str()).or_default();
        e.0 += t.r;
        e.1 += 1;
    }
    m.into_values().collect()
}

fn profit_factor(trades: &[&TradeRecord]) -> Option<f64> {
    let won: f64 = trades.iter().filter(|t| t.net > 0.0).map(|t| t.net).sum();
    let lost: f64 = trades.iter().filter(|t| t.net < 0.0).map(|t| -t.net).sum();
    (lost > 0.0).then(|| won / lost)
}

/// Peak-to-trough of a running series, as the largest fall (≥ 0) and its depth from the peak in percent.
fn drawdown(values: impl IntoIterator<Item = f64>) -> (f64, f64) {
    let (mut peak, mut dd, mut dd_pct) = (f64::NEG_INFINITY, 0.0f64, 0.0f64);
    for v in values {
        peak = peak.max(v);
        dd = dd.max(peak - v);
        if peak > 0.0 {
            dd_pct = dd_pct.max((peak - v) / peak * 100.0);
        }
    }
    (dd, dd_pct)
}

/// The summary of `trades` over `equity`'s days (the curve of the same period).
pub fn summarise(trades: &[&TradeRecord], equity: &[EquityPoint], capital: f64, bootstrap: u32) -> Summary {
    let n = trades.len();
    let rs: Vec<f64> = trades.iter().map(|t| t.r).collect();
    let wins: Vec<f64> = trades.iter().filter(|t| t.net > 0.0).map(|t| t.r).collect();
    let losses: Vec<f64> = trades.iter().filter(|t| t.net <= 0.0).map(|t| t.r).collect();
    let mut by_exit: Vec<&&TradeRecord> = trades.iter().collect();
    by_exit.sort_by_key(|t| (t.exit_ts, t.entry_ts));
    let mut cum = 0.0;
    let (dd_r, _) = drawdown(std::iter::once(0.0).chain(by_exit.iter().map(|t| {
        cum += t.r;
        cum
    })));
    let (mut streak, mut longest) = (0, 0);
    for t in &by_exit {
        if t.net < 0.0 {
            streak += 1;
            longest = longest.max(streak);
        } else {
            streak = 0;
        }
    }
    let (dd_rs, dd_pct) = drawdown(std::iter::once(capital).chain(equity.iter().map(|e| e.equity)));
    let net: f64 = trades.iter().map(|t| t.net).sum();
    let days = equity.len();
    // Days with a position open: each trade's entry day through its exit day, on the curve's days.
    let mut held = std::collections::BTreeSet::new();
    for t in trades {
        let (a, b) = (parse_day(&t.day).unwrap_or(0), parse_day(&t.exit_day).unwrap_or(0));
        for e in equity.iter().filter(|e| e.day >= a && e.day <= b) {
            held.insert(e.day);
        }
    }
    let end = equity.last().map_or(capital, |e| e.equity);
    let years = days as f64 / 250.0;
    let cagr = (years >= 0.25 && capital > 0.0 && end > 0.0).then(|| ((end / capital).powf(1.0 / years) - 1.0) * 100.0);
    let seed = 0x5eed_0000 ^ n as u64;
    let boot = bootstrap_grouped(&by_day(trades), bootstrap, seed);
    Summary {
        trades: n,
        wins: wins.len(),
        losses: losses.len(),
        win_rate: if n > 0 { wins.len() as f64 / n as f64 * 100.0 } else { 0.0 },
        avg_win_r: mean(&wins),
        avg_loss_r: mean(&losses),
        expectancy_r: mean(&rs),
        expectancy_rs: if n > 0 { net / n as f64 } else { 0.0 },
        profit_factor: profit_factor(trades),
        gross: trades.iter().map(|t| t.gross).sum(),
        charges: trades.iter().map(|t| t.charges).sum(),
        interest: trades.iter().map(|t| t.interest).sum(),
        slippage: Some(trades.iter().map(|t| t.slippage).sum()),
        cost_r: (n > 0).then(|| mean(&trades.iter().map(|t| if t.risk_rs > 0.0 { (t.charges + t.interest + t.slippage) / t.risk_rs } else { 0.0 }).collect::<Vec<_>>())),
        net,
        total_r: rs.iter().sum(),
        max_dd_rs: dd_rs,
        max_dd_pct: dd_pct,
        max_dd_r: dd_r,
        longest_losing_streak: longest,
        avg_hold_min: mean(&trades.iter().map(|t| t.hold_min).collect::<Vec<_>>()),
        exposure_pct: if days > 0 { held.len() as f64 / days as f64 * 100.0 } else { 0.0 },
        return_pct: if capital > 0.0 { net / capital * 100.0 } else { 0.0 },
        cagr_pct: cagr,
        ci90: boot.map(|b| b.0),
        se_r: boot.map(|b| b.1),
        enough: n >= MIN_TRADES,
        days,
        from: equity.first().map(|e| day_str(e.day)),
        to: equity.last().map(|e| day_str(e.day)),
    }
}

/// Rows by `key`, in key order.
pub fn breakdown(trades: &[&TradeRecord], key: impl Fn(&TradeRecord) -> String) -> Vec<Row> {
    let mut groups: BTreeMap<String, Vec<&TradeRecord>> = BTreeMap::new();
    for t in trades {
        groups.entry(key(t)).or_default().push(t);
    }
    groups
        .into_iter()
        .map(|(k, ts)| {
            let n = ts.len();
            let total_r: f64 = ts.iter().map(|t| t.r).sum();
            Row {
                key: k,
                trades: n,
                win_rate: ts.iter().filter(|t| t.net > 0.0).count() as f64 / n as f64 * 100.0,
                avg_r: total_r / n as f64,
                total_r,
                net: ts.iter().map(|t| t.net).sum(),
                profit_factor: profit_factor(&ts),
            }
        })
        .collect()
}

/// R in half-R bins from −2 to +5, with an open bin each end.
pub fn histogram(trades: &[&TradeRecord]) -> Vec<Bin> {
    let edges: Vec<f64> = (0..=14).map(|i| -2.0 + i as f64 * 0.5).collect();
    let mut bins: Vec<Bin> = Vec::new();
    bins.push(Bin { lo: None, hi: Some(edges[0]), count: 0 });
    for w in edges.windows(2) {
        bins.push(Bin { lo: Some(w[0]), hi: Some(w[1]), count: 0 });
    }
    bins.push(Bin { lo: edges.last().copied(), hi: None, count: 0 });
    for t in trades {
        let i = match edges.iter().position(|e| t.r < *e) {
            Some(0) => 0,
            Some(k) => k,
            None => bins.len() - 1,
        };
        bins[i].count += 1;
    }
    bins
}

pub fn curve(equity: &[EquityPoint]) -> Vec<CurvePoint> {
    let mut peak = f64::NEG_INFINITY;
    equity
        .iter()
        .map(|e| {
            peak = peak.max(e.equity);
            CurvePoint { day: day_str(e.day), equity: (e.equity * 100.0).round() / 100.0, dd_pct: if peak > 0.0 { (e.equity / peak - 1.0) * 100.0 } else { 0.0 } }
        })
        .collect()
}

fn fmt_r(x: f64) -> String {
    format!("{x:+.2}R")
}

/// The plain-English line. Judged on net R; "both halves" means the
/// in-sample and out-of-sample expectancies are both above zero.
pub fn verdict(all: &Summary, ins: &Summary, oos: &Summary) -> Verdict {
    let v = |kind: &str, text: String| Verdict { kind: kind.into(), text };
    let ci = all.ci90.map(|[lo, hi]| format!(" (90% CI {}…{})", fmt_r(lo), fmt_r(hi))).unwrap_or_default();
    if all.trades < MIN_TRADES {
        return v("insufficient", format!("Not enough trades to judge: {} trade{} (at least {MIN_TRADES} needed); {}/trade so far.", all.trades, if all.trades == 1 { "" } else { "s" }, fmt_r(all.expectancy_r)));
    }
    let lo = all.ci90.map_or(f64::NEG_INFINITY, |c| c[0]);
    let hi = all.ci90.map_or(f64::INFINITY, |c| c[1]);
    let halves = format!("in-sample {} over {}, out-of-sample {} over {}", fmt_r(ins.expectancy_r), ins.trades, fmt_r(oos.expectancy_r), oos.trades);
    if all.expectancy_r <= 0.0 || hi < 0.0 {
        return v("noEdge", format!("No edge: {} trades; {}/trade{ci} after costs; {halves}.", all.trades, fmt_r(all.expectancy_r)));
    }
    if oos.trades < MIN_OOS_TRADES {
        // A hold-out of a handful of trades says nothing either way: one loser is not decay, a few winners are not proof.
        return v("inconclusive", format!("Inconclusive: {}/trade over {} trades{ci}, but only {} out-of-sample trade{} (at least {MIN_OOS_TRADES} needed to check it holds); {halves}.", fmt_r(all.expectancy_r), all.trades, oos.trades, if oos.trades == 1 { "" } else { "s" }));
    }
    if oos.expectancy_r <= 0.0 {
        return v("decays", format!("Does not hold out of sample: {halves}; {} trades in all, {}/trade{ci}.", all.trades, fmt_r(all.expectancy_r)));
    }
    if lo <= 0.0 {
        return v("inconclusive", format!("Inconclusive: {}/trade over {} trades, but the 90% interval{ci} includes zero; {halves}.", fmt_r(all.expectancy_r), all.trades));
    }
    let oos_note = if oos.trades < MIN_TRADES { format!(" (only {} out-of-sample trades: treat the hold-out as thin)", oos.trades) } else { String::new() };
    let both = if ins.expectancy_r > 0.0 { "Positive expectancy in both halves" } else { "Positive expectancy" };
    v("edge", format!("{both}; {} trades; {}/trade{ci}; {halves}{oos_note}.", all.trades, fmt_r(all.expectancy_r)))
}

/// The day the out-of-sample part starts: the latest `fraction` of `days` (sorted) held out.
pub fn split_day(days: &[Day], fraction: f64) -> Option<Day> {
    if days.is_empty() || fraction <= 0.0 {
        return None;
    }
    let k = ((days.len() as f64) * (1.0 - fraction)).round() as usize;
    days.get(k.min(days.len() - 1)).copied()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::sim::EntryMeta;

    pub fn trade(day: &str, r: f64, net: f64) -> TradeRecord {
        let d = parse_day(day).unwrap();
        TradeRecord {
            id: format!("t{day}{r}"),
            symbol: "A_NS".into(),
            sector: None,
            day: day.into(),
            entry_ts: d * 86_400_000,
            entry_price: 100.0,
            qty: 10,
            initial_stop: 99.0,
            stop_basis: "minPct".into(),
            risk_rs: 10.0,
            exit_ts: d * 86_400_000 + 3_600_000,
            exit_day: day.into(),
            exit_price: 100.0 + r,
            exit_reason: "stop".into(),
            partial: false,
            carried: false,
            hold_min: 60.0,
            gross: net + 1.0,
            charges: 1.0,
            interest: 0.0,
            slippage: 0.0,
            net,
            r,
            r_gross: r,
            mae_r: 0.0,
            mfe_r: 0.0,
            legs: Vec::new(),
            meta: EntryMeta::default(),
        }
    }

    #[test]
    fn summary_by_hand() {
        // +2R, −1R, −1R, +3R, −1R on ₹10 of risk.
        let ts: Vec<TradeRecord> = [(2.0, 20.0), (-1.0, -10.0), (-1.0, -10.0), (3.0, 30.0), (-1.0, -10.0)].iter().enumerate().map(|(i, (r, n))| trade(&format!("2024-01-{:02}", i + 1), *r, *n)).collect();
        let refs: Vec<&TradeRecord> = ts.iter().collect();
        let eq: Vec<EquityPoint> = [1020.0, 1010.0, 1000.0, 1030.0, 1020.0].iter().enumerate().map(|(i, e)| EquityPoint { day: parse_day(&format!("2024-01-{:02}", i + 1)).unwrap(), equity: *e, open: 0, entries: 1 }).collect();
        let s = summarise(&refs, &eq, 1000.0, 500);
        assert_eq!((s.trades, s.wins, s.losses), (5, 2, 3));
        assert!((s.win_rate - 40.0).abs() < 1e-9);
        assert!((s.expectancy_r - 0.4).abs() < 1e-9);
        assert!((s.avg_win_r - 2.5).abs() < 1e-9 && (s.avg_loss_r + 1.0).abs() < 1e-9);
        assert!((s.profit_factor.unwrap() - 50.0 / 30.0).abs() < 1e-9);
        // Equity 1020 → 1000: ₹20, 1.96%; in R: +2, +1, 0 → 2R.
        assert!((s.max_dd_rs - 20.0).abs() < 1e-9);
        assert!((s.max_dd_pct - 20.0 / 1020.0 * 100.0).abs() < 1e-9);
        assert!((s.max_dd_r - 2.0).abs() < 1e-9);
        assert_eq!(s.longest_losing_streak, 2);
        assert!((s.net - 20.0).abs() < 1e-9 && (s.return_pct - 2.0).abs() < 1e-9);
        assert!(!s.enough);
        let [lo, hi] = s.ci90.unwrap();
        assert!(lo < 0.4 && hi > 0.4 && lo >= -1.0 && hi <= 3.0);
        // Same input, same interval.
        assert_eq!(summarise(&refs, &eq, 1000.0, 500).ci90, s.ci90);
    }

    #[test]
    fn the_bootstrap_interval_narrows_with_more_trades() {
        let small: Vec<f64> = (0..20).map(|i| if i % 2 == 0 { 1.5 } else { -1.0 }).collect();
        let big: Vec<f64> = (0..2000).map(|i| if i % 2 == 0 { 1.5 } else { -1.0 }).collect();
        let [a, b] = bootstrap_ci(&small, 2000, 7).unwrap();
        let [c, d] = bootstrap_ci(&big, 2000, 7).unwrap();
        assert!(b - a > (d - c) * 5.0);
        assert!(c < 0.25 && d > 0.25);
    }

    #[test]
    fn histogram_and_breakdowns() {
        let ts: Vec<TradeRecord> = [-3.0, -1.0, -0.9, 0.2, 4.9, 7.0].iter().map(|r| trade("2024-01-02", *r, r * 10.0)).collect();
        let refs: Vec<&TradeRecord> = ts.iter().collect();
        let h = histogram(&refs);
        assert_eq!(h.len(), 16);
        assert_eq!(h.iter().map(|b| b.count).sum::<usize>(), 6);
        assert_eq!(h[0].count, 1, "−3R below −2");
        assert_eq!(h[3].count, 2, "−1R and −0.9R in −1…−0.5");
        assert_eq!(h[15].count, 1, "7R above 5");
        let rows = breakdown(&refs, |t| if t.r > 0.0 { "win".into() } else { "loss".into() });
        assert_eq!(rows.iter().map(|r| (r.key.as_str(), r.trades)).collect::<Vec<_>>(), [("loss", 3), ("win", 3)]);
    }

    #[test]
    fn verdicts() {
        let s = |n: usize, e: f64, ci: Option<[f64; 2]>| Summary { trades: n, expectancy_r: e, ci90: ci, ..Summary::default() };
        assert_eq!(verdict(&s(10, 0.5, None), &s(7, 0.5, None), &s(3, 0.5, None)).kind, "insufficient");
        assert_eq!(verdict(&s(100, -0.1, Some([-0.3, 0.1])), &s(70, 0.0, None), &s(30, -0.2, None)).kind, "noEdge");
        assert_eq!(verdict(&s(100, 0.2, Some([0.05, 0.4])), &s(70, 0.3, None), &s(30, -0.1, None)).kind, "decays");
        assert_eq!(verdict(&s(100, 0.1, Some([-0.05, 0.3])), &s(70, 0.1, None), &s(30, 0.1, None)).kind, "inconclusive");
        let e = verdict(&s(214, 0.31, Some([0.12, 0.49])), &s(150, 0.3, None), &s(64, 0.33, None));
        assert_eq!(e.kind, "edge");
        assert!(e.text.starts_with("Positive expectancy in both halves; 214 trades; +0.31R/trade (90% CI +0.12R…+0.49R)"), "{}", e.text);
    }

    #[test]
    fn a_thin_hold_out_never_makes_an_edge_or_a_decay() {
        let s = |n: usize, e: f64, ci: Option<[f64; 2]>| Summary { trades: n, expectancy_r: e, ci90: ci, ..Summary::default() };
        // A strong in-sample result with no out-of-sample trades (or hold-out off) is not an edge.
        let v = verdict(&s(60, 0.4, Some([0.2, 0.6])), &s(60, 0.4, None), &s(0, 0.0, None));
        assert_eq!(v.kind, "inconclusive", "{}", v.text);
        assert!(v.text.contains("only 0 out-of-sample trades"), "{}", v.text);
        // One out-of-sample loser is not decay either.
        assert_eq!(verdict(&s(60, 0.4, Some([0.2, 0.6])), &s(59, 0.42, None), &s(1, -1.0, None)).kind, "inconclusive");
        // Enough of them, and it is judged.
        assert_eq!(verdict(&s(60, 0.4, Some([0.2, 0.6])), &s(45, 0.5, None), &s(15, -0.1, None)).kind, "decays");
        assert_eq!(verdict(&s(60, 0.4, Some([0.2, 0.6])), &s(45, 0.4, None), &s(15, 0.4, None)).kind, "edge");
    }

    #[test]
    fn trades_of_one_day_are_resampled_together() {
        // 20 days of 10 trades each, every trade of a day with the day's R: 20 independent
        // draws, not 200. Resampled one by one the interval would be about √10 too narrow.
        let mut ts = Vec::new();
        for d in 0..20 {
            let r = if d % 2 == 0 { 1.5 } else { -1.0 };
            for k in 0..10 {
                let mut t = trade(&format!("2024-02-{:02}", d + 1), r, r * 10.0);
                t.id = format!("{d}-{k}");
                ts.push(t);
            }
        }
        let refs: Vec<&TradeRecord> = ts.iter().collect();
        let s = summarise(&refs, &[], 1000.0, 2000);
        let [lo, hi] = s.ci90.unwrap();
        let rs: Vec<f64> = ts.iter().map(|t| t.r).collect();
        let [a, b] = bootstrap_ci(&rs, 2000, 1).unwrap();
        let days: Vec<f64> = (0..20).map(|d| if d % 2 == 0 { 1.5 } else { -1.0 }).collect();
        let [c, d] = bootstrap_ci(&days, 2000, 1).unwrap();
        assert!(hi - lo > (b - a) * 2.5, "clustered {lo}…{hi} vs i.i.d. {a}…{b}");
        assert!(((hi - lo) - (d - c)).abs() < 0.15 * (d - c), "as wide as 20 draws: {lo}…{hi} vs {c}…{d}");
        assert!(lo < 0.0, "20 coin flips do not prove +0.25R: {lo}");
    }

    #[test]
    fn the_split_holds_out_the_latest_share() {
        let days: Vec<Day> = (0..10).collect();
        assert_eq!(split_day(&days, 0.3), Some(7));
        assert_eq!(split_day(&days, 0.0), None);
        assert_eq!(split_day(&[], 0.3), None);
    }
}
