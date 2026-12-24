//! The owner's own past buys replayed with a few simple exits (Holdings →
//! Analytics → Exit test): what each position would have come to had it been
//! sold by a rule instead of as it was. Pure: the positions, their adjusted
//! daily bars and NIFTY's closes come in, the report comes out.
//!
//! **The rules** are a fixed list ([`RULES`]): each one more tried makes it
//! likelier that the best of them is luck.
//!
//! **How a rule sells.** It decides on closing prices and sells at the *next*
//! session's open, less slippage; a stop the price jumped over is so filled at
//! that open, not at the stop. On a day the stock did not trade, or was locked
//! at its lower limit all day (one price, under the day before's close),
//! nothing is sold: the next open that can be is taken ([`tradable`]). With no
//! signal, or none that could be acted on yet, the position is valued at the
//! latest close. No rule buys again.
//!
//! **Two readings.**
//! - *Equal money*: one buy on the first day, at the price paid; percent.
//!   Every position counts alike.
//! - *Real money*: every lot bought before the rule's exit, sold at it; what
//!   was bought on that day or later is left out, and told. The owner's own
//!   part sales are not made under a rule.
//!
//! A rule's exit day is the same in both: it watches the first buy.
//!
//! **Against what was done.** Each rule's result less the owner's own, position
//! by position, averaged. Entries come in clusters and long holds overlap, so
//! the months of entry are resampled in blocks at least three months long, and
//! as long as the middle position was held; Holm's correction counts every
//! rule. Only a gap that passes, in the same direction in both halves of the
//! entries and without its three largest differences, is called clear.

use std::collections::HashSet;

use serde::Serialize;
use tradoor_engine::charges::{ChargesModel, OrderFill};

use crate::data::{Day, DayBar, day_str};
use crate::matrix::{holm, upper_tail};
use crate::rsi_weeks::{self, WINDOW};
use crate::stats::bootstrap_blocks;

/// Slippage on a rule's sale at the open, percent: the momentum portfolio's, delivery too.
pub const SLIPPAGE_PCT: f64 = 0.1;
/// The average a close has to be under.
const AVERAGE: usize = 50;
/// Fewer positions than this and no rule is judged.
pub const LEAST: usize = 30;
/// Nor with entries in fewer stretches than this, each as long as a block.
pub const STRETCHES: usize = 8;
/// A block's months, at the least and the most.
const BLOCK: (usize, usize) = (3, 12);
const ALPHA: f64 = 0.05;
const DRAWS: u32 = 4_000;
/// The winners looked at one by one, and the largest results left out in turn.
const TOP: usize = 5;
const EXTREMES: usize = 3;
/// A close this far over the price paid after a stop sold: the stop shook a winner out, percent.
const SHAKEN: f64 = 25.0;
/// A result this bad or worse is a disaster, percent.
pub const DISASTER: f64 = -50.0;

/// When a position is sold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rule {
    /// As the owner did; what is still held at the latest close.
    Yours,
    /// Never.
    Held,
    /// A close this many percent under the price paid, or more.
    Stop(f64),
    /// A close this many percent under the highest since, or more; the price paid is the first high.
    Trail(f64),
    /// A close under the 50-day average, once there has been one over it since the buy; with a stop from the start, if any.
    Average(Option<f64>),
    /// The nth week at an RSI of 80 or more ([`rsi_weeks`]), with a stop from the start.
    Rsi(u8, f64),
}

/// The list, in the order shown; the first is what the rest are compared with.
pub const RULES: [(&str, Rule); 11] = [
    ("yours", Rule::Yours),
    ("held", Rule::Held),
    ("stop8", Rule::Stop(8.0)),
    ("stop10", Rule::Stop(10.0)),
    ("stop15", Rule::Stop(15.0)),
    ("stop20", Rule::Stop(20.0)),
    ("trail20", Rule::Trail(20.0)),
    ("avg50", Rule::Average(None)),
    ("avg50stop15", Rule::Average(Some(15.0))),
    ("rsi2", Rule::Rsi(2, 15.0)),
    ("rsi3", Rule::Rsi(3, 15.0)),
];

/// A buy of a position, in the chart's prices (adjusted for every split since).
#[derive(Clone, Debug, PartialEq)]
pub struct Lot {
    pub day: Day,
    pub price: f64,
    /// ₹ paid, and the charges on it.
    pub paid: f64,
    pub charges: f64,
}

/// A sale of part of a position (or all of it) as the owner made it.
#[derive(Clone, Debug, PartialEq)]
pub struct Sale {
    pub day: Day,
    pub price: f64,
    /// The part of all the shares the position ever held.
    pub share: f64,
    pub got: f64,
    pub charges: f64,
}

/// One stock from the first share bought to the last sold, or still held.
#[derive(Clone, Debug)]
pub struct Position {
    pub key: String,
    pub symbol: String,
    /// The first buy's price as it was paid (the chart's, unadjusted).
    pub price: f64,
    pub lots: Vec<Lot>,
    pub sales: Vec<Sale>,
    /// The part still held: 0 once it is all sold.
    pub left: f64,
    /// The stock's adjusted days, oldest first, some from the buy's day on.
    pub bars: Vec<DayBar>,
    pub charges: ChargesModel,
}

/// Why a rule sold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Why {
    Stop,
    Trail,
    Average,
    Rsi,
    /// The owner's own sale.
    Own,
}

/// Where a rule left a position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exit {
    /// The bar it was sold on at the open; none: valued at the latest close.
    pub sold: Option<usize>,
    /// What the rule saw and on which bar's close, sold or not.
    pub signal: Option<(Why, usize)>,
    /// Sessions the sale waited for a day it could be made on.
    pub waited: u32,
}

/// Whether shares could be sold at a day's open: it traded, and was not at one price all day under the close
/// before (locked at the lower limit, with sellers only).
pub fn tradable(bar: &DayBar, before: f64) -> bool {
    bar.volume > 0.0 && !(bar.high <= bar.low && bar.close < before)
}

/// Where `rule` sells a position bought at `price` on bar `from`. `rsi`: the bars on whose close a week at an RSI of
/// 80 or more was the second or the third time.
pub fn exit_of(rule: Rule, bars: &[DayBar], from: usize, price: f64, rsi: &[(usize, u8)]) -> Exit {
    let mut high = price;
    let mut above = false;
    let sum: Vec<f64> = std::iter::once(0.0)
        .chain(bars.iter().scan(0.0, |a, b| {
            *a += b.close;
            Some(*a)
        }))
        .collect();
    let average = |i: usize| (i + 1 >= AVERAGE).then(|| (sum[i + 1] - sum[i + 1 - AVERAGE]) / AVERAGE as f64);
    let under = |close: f64, of: f64, pct: f64| close <= of * (1.0 - pct / 100.0) + 1e-9;
    let mut signal = None;
    for (i, b) in bars.iter().enumerate().skip(from) {
        high = high.max(b.close);
        let stop = match rule {
            Rule::Stop(p) | Rule::Average(Some(p)) | Rule::Rsi(_, p) => under(b.close, price, p),
            _ => false,
        };
        let why = match rule {
            _ if stop => Some(Why::Stop),
            Rule::Trail(p) => under(b.close, high, p).then_some(Why::Trail),
            Rule::Average(_) => average(i).and_then(|a| {
                let crossed = above && b.close < a;
                above |= b.close > a;
                crossed.then_some(Why::Average)
            }),
            Rule::Rsi(nth, _) => rsi.contains(&(i, nth)).then_some(Why::Rsi),
            _ => None,
        };
        if let Some(why) = why {
            signal = Some((why, i));
            break;
        }
    }
    let Some((_, at)) = signal else { return Exit { sold: None, signal, waited: 0 } };
    let sold = (at + 1..bars.len()).find(|&j| tradable(&bars[j], bars[j - 1].close));
    Exit { sold, signal, waited: (sold.unwrap_or(bars.len()) - at - 1) as u32 }
}

/// What a position came to under a rule.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    /// Equal money: percent on the first buy.
    pub pct: f64,
    /// Real money: ₹ made on the lots of before the exit, what they cost, and what the later ones did.
    pub rs: f64,
    pub paid: f64,
    pub later: f64,
    /// Calendar days held, by shares where they were sold in parts.
    pub days: f64,
    /// NIFTY 50 over the same days, percent.
    pub nifty: Option<f64>,
    /// The day it was (last) sold; none: still held.
    pub sold: Option<String>,
    pub why: Option<Why>,
    /// Sessions the sale waited; and with no sale, whether the rule has already asked for one.
    pub waited: u32,
    pub asked: bool,
    /// Sold by a stop under the price paid, and later closed 25% or more over that price.
    pub shaken: bool,
}

/// NIFTY 50's close on a day or the last before it.
pub type Index<'a> = &'a dyn Fn(Day) -> Option<f64>;

fn charge(m: &ChargesModel, buy: Option<f64>, sales: &[(Day, f64)]) -> f64 {
    let one = |buy: bool, rs: f64, day: String| OrderFill { buy, qty: 1.0, price: rs, day };
    let orders: Vec<OrderFill> = buy.map(|rs| one(true, rs, String::new())).into_iter().chain(sales.iter().map(|(d, rs)| one(false, *rs, day_str(*d)))).collect();
    if orders.is_empty() { 0.0 } else { m.estimate(&orders, true).total }
}

/// Every rule's outcome of a position, in [`RULES`]' order; none without a close since the buy.
pub fn outcomes(p: &Position, index: Index, charged: bool) -> Option<Vec<Outcome>> {
    let first = p.lots.first()?;
    let from = p.bars.partition_point(|b| b.day < first.day);
    let last = p.bars.last().filter(|_| from < p.bars.len())?;
    let weeks = rsi_weeks::weeks(&p.bars, last.day);
    let nths = rsi_weeks::nths(&weeks, WINDOW);
    let made = |to: f64, from: f64| (to / from - 1.0) * 100.0;
    let market = |days: &[(Day, f64)]| {
        // By the part held to each day.
        let at = index(first.day)?;
        days.iter().map(|(d, share)| index(*d).map(|c| made(c, at) * share)).sum::<Option<f64>>()
    };
    let cost = |buy: Option<f64>, sales: &[(Day, f64)]| if charged { charge(&p.charges, buy, sales) } else { 0.0 };
    let lots = |upto: Day| {
        let kept: Vec<&Lot> = p.lots.iter().filter(|l| l.day < upto).collect();
        (kept.iter().map(|l| l.paid).sum::<f64>(), kept.iter().map(|l| if charged { l.charges } else { 0.0 }).sum::<f64>(), kept.iter().map(|l| l.paid / l.price).sum::<f64>())
    };
    let all: f64 = p.lots.iter().map(|l| l.paid).sum();
    let one = |rule: Rule| {
        if rule == Rule::Yours {
            let price = p.sales.iter().map(|s| s.price * s.share).sum::<f64>() + p.left * last.close;
            let parts: Vec<(Day, f64)> = p.sales.iter().map(|s| (s.day, s.share)).chain((p.left > 0.0).then_some((last.day, p.left))).collect();
            let sold: Vec<(Day, f64)> = p.sales.iter().map(|s| (s.day, first.paid * s.share * s.price / first.price)).collect();
            // The shares still held, by what all of them would be worth at the average paid.
            let (paid, charges, units) = lots(Day::MAX);
            let got: f64 = p.sales.iter().map(|s| s.got).sum();
            let sale: f64 = p.sales.iter().map(|s| if charged { s.charges } else { 0.0 }).sum();
            return Outcome {
                pct: made(price, first.price) - cost(Some(first.paid), &sold) / first.paid * 100.0,
                rs: got + p.left * units * last.close - paid - charges - sale,
                paid,
                later: 0.0,
                days: parts.iter().map(|(d, s)| (d - first.day) as f64 * s).sum(),
                nifty: market(&parts),
                sold: (p.left <= 0.0).then(|| p.sales.last().map(|s| day_str(s.day))).flatten(),
                why: (p.left <= 0.0).then_some(Why::Own),
                waited: 0,
                asked: false,
                shaken: false,
            };
        }
        let e = exit_of(rule, &p.bars, from, first.price, &nths);
        let (day, price) = e.sold.map_or((last.day, last.close), |i| (p.bars[i].day, p.bars[i].open * (1.0 - SLIPPAGE_PCT / 100.0)));
        let (paid, charges, units) = lots(if e.sold.is_some() { day } else { Day::MAX });
        let sale = |rs: f64| if e.sold.is_some() { vec![(day, rs)] } else { Vec::new() };
        Outcome {
            pct: made(price, first.price) - cost(Some(first.paid), &sale(first.paid * price / first.price)) / first.paid * 100.0,
            rs: units * price - paid - charges - cost(None, &sale(units * price)),
            paid,
            later: all - paid,
            days: (day - first.day) as f64,
            nifty: market(&[(day, 1.0)]),
            sold: e.sold.map(|_| day_str(day)),
            why: e.sold.and(e.signal).map(|s| s.0),
            waited: e.waited,
            asked: e.sold.is_none() && e.signal.is_some(),
            shaken: e.sold.is_some_and(|i| e.signal.is_some_and(|s| s.0 == Why::Stop) && p.bars[i..].iter().any(|b| b.close >= first.price * (1.0 + SHAKEN / 100.0))),
        }
    };
    Some(RULES.iter().map(|(_, r)| one(*r)).collect())
}

// ------------------------------------------------------------------ the report

/// Averages of a set of results, left out some of them.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub n: usize,
    pub avg: f64,
    /// Less the owner's own over the same positions.
    pub gap: f64,
    pub rs: f64,
}

/// A rule's figures over every position.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub id: &'static str,
    // Equal money.
    pub avg: f64,
    pub median: f64,
    pub won: usize,
    pub avg_gain: Option<f64>,
    pub avg_loss: Option<f64>,
    pub worst: f64,
    pub days: f64,
    /// NIFTY's average over the same days, and the average gap to it, of those it has the days of.
    pub nifty: Option<f64>,
    pub ahead: Option<f64>,
    // Real money.
    pub rs: f64,
    pub paid: f64,
    pub later: f64,
    pub later_positions: usize,
    // What it did.
    pub sold: usize,
    pub by_stop: usize,
    pub by_average: usize,
    pub by_rsi: usize,
    /// Of those its stop under the price paid sold, how many later closed 25% or more over that price; none without such a stop.
    pub shaken: Option<usize>,
    /// Sales that had to wait for a day they could be made on, and the sessions they waited; signals not acted on yet.
    pub waited: usize,
    pub waited_sessions: u32,
    pub asked: usize,
    /// Of the owner's best winners in ₹: how many it sold before he did, and what it kept of all they made, percent.
    pub top_early: usize,
    pub top_kept: Option<f64>,
    /// Of his positions down by half or more: how many ended better than that, and their average.
    pub saved: usize,
    pub disasters_avg: Option<f64>,
    // Whether it holds up.
    pub no_losses: Part,
    pub no_gains: Part,
    pub first_half: Part,
    pub second_half: Part,
    /// Against the owner's own, percentage points a position, with the 90% interval; none for his.
    pub gap: Option<f64>,
    pub ci90: Option<[f64; 2]>,
    /// Two-sided; none when too few to judge.
    pub p_value: Option<f64>,
    /// `better`, `worse`, `luck` or `few`; empty for his own.
    pub verdict: &'static str,
}

/// The whole of a reading, with the charges or without.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Results {
    pub rules: Vec<Report>,
    /// By position, by rule.
    pub outcomes: Vec<Vec<Outcome>>,
    /// The owner's own best winners in ₹ and how many of his were down by half or more.
    pub top: Vec<usize>,
    pub disasters: usize,
}

fn mean(xs: impl Iterator<Item = f64>) -> Option<f64> {
    let (n, sum) = xs.fold((0usize, 0.0), |(n, s), x| (n + 1, s + x));
    (n > 0).then(|| sum / n as f64)
}

pub(crate) fn median(mut xs: Vec<f64>) -> f64 {
    xs.sort_by(f64::total_cmp);
    match xs.len() {
        0 => 0.0,
        n if n % 2 == 1 => xs[n / 2],
        n => (xs[n / 2 - 1] + xs[n / 2]) / 2.0,
    }
}

/// Months since year 0: what the entries are clustered by.
pub(crate) fn month(day: Day) -> i64 {
    let (y, m, _) = tradoor_core::time::civil_from_days(day);
    y * 12 + m as i64
}

/// The figures of every rule over positions entered on `entries` (sorted), from their [`outcomes`].
pub fn report(entries: &[Day], all: Vec<Vec<Outcome>>) -> Results {
    let n = all.len();
    if n == 0 {
        return Results::default();
    }
    let own: Vec<&Outcome> = all.iter().map(|o| &o[0]).collect();
    let mut top: Vec<usize> = (0..n).filter(|&i| own[i].rs > 0.0).collect();
    top.sort_by(|&a, &b| own[b].rs.total_cmp(&own[a].rs).then(a.cmp(&b)));
    top.truncate(TOP);
    let bad: Vec<usize> = (0..n).filter(|&i| own[i].pct <= DISASTER).collect();
    let first = month(entries[0]);
    let months = (month(entries[n - 1]) - first + 1) as usize;
    let of = |k: usize, id: &'static str| {
        let r: Vec<&Outcome> = all.iter().map(|o| &o[k]).collect();
        let part = |keep: &dyn Fn(usize) -> bool, rs: &dyn Fn(usize) -> bool| {
            let at: Vec<usize> = (0..n).filter(|&i| keep(i)).collect();
            let avg = mean(at.iter().map(|&i| r[i].pct)).unwrap_or(0.0);
            Part { n: at.len(), avg, gap: avg - mean(at.iter().map(|&i| own[i].pct)).unwrap_or(0.0), rs: (0..n).filter(|&i| rs(i)).map(|i| r[i].rs).sum() }
        };
        // Its own largest, by percent for the average and by rupees for the total.
        let extremes = |sign: f64| {
            let of = |v: &dyn Fn(usize) -> f64| {
                let mut at: Vec<usize> = (0..n).filter(|&i| v(i) * sign > 0.0).collect();
                at.sort_by(|&a, &b| (v(b) * sign).total_cmp(&(v(a) * sign)).then(a.cmp(&b)));
                at.truncate(EXTREMES);
                at.into_iter().collect::<HashSet<_>>()
            };
            let (pct, rs) = (of(&|i| r[i].pct), of(&|i| r[i].rs));
            part(&|i| !pct.contains(&i), &|i| !rs.contains(&i))
        };
        let half = n.div_ceil(2);
        let (gains, losses): (Vec<f64>, Vec<f64>) = r.iter().map(|o| o.pct).partition(|p| *p > 0.0);
        let known: Vec<(f64, f64)> = r.iter().filter_map(|o| Some((o.pct, o.nifty?))).collect();
        let by = |w: &[Why]| r.iter().filter(|o| o.why.is_some_and(|x| w.contains(&x))).count();
        let best: f64 = top.iter().map(|&i| own[i].rs).sum();
        let mut out = Report {
            id,
            avg: mean(r.iter().map(|o| o.pct)).unwrap_or(0.0),
            median: median(r.iter().map(|o| o.pct).collect()),
            won: gains.len(),
            avg_gain: mean(gains.into_iter()),
            avg_loss: mean(losses.into_iter()),
            worst: r.iter().map(|o| o.pct).fold(f64::INFINITY, f64::min),
            days: mean(r.iter().map(|o| o.days)).unwrap_or(0.0),
            nifty: mean(known.iter().map(|k| k.1)),
            ahead: mean(known.iter().map(|k| k.0 - k.1)),
            rs: r.iter().map(|o| o.rs).sum(),
            paid: r.iter().map(|o| o.paid).sum(),
            later: r.iter().map(|o| o.later).sum(),
            later_positions: r.iter().filter(|o| o.later > 0.0).count(),
            sold: r.iter().filter(|o| o.sold.is_some()).count(),
            by_stop: by(&[Why::Stop, Why::Trail]),
            by_average: by(&[Why::Average]),
            by_rsi: by(&[Why::Rsi]),
            shaken: matches!(RULES[k].1, Rule::Stop(_) | Rule::Average(Some(_)) | Rule::Rsi(..)).then(|| r.iter().filter(|o| o.shaken).count()),
            waited: r.iter().filter(|o| o.waited > 0 && o.sold.is_some()).count(),
            waited_sessions: r.iter().filter(|o| o.sold.is_some()).map(|o| o.waited).sum(),
            asked: r.iter().filter(|o| o.asked).count(),
            top_early: top.iter().filter(|&&i| r[i].sold.as_ref().is_some_and(|d| own[i].sold.as_ref().is_none_or(|o| d < o))).count(),
            top_kept: (best > 0.0).then(|| top.iter().map(|&i| r[i].rs).sum::<f64>() / best * 100.0),
            saved: bad.iter().filter(|&&i| r[i].pct > DISASTER).count(),
            disasters_avg: mean(bad.iter().map(|&i| r[i].pct)),
            no_losses: extremes(-1.0),
            no_gains: extremes(1.0),
            first_half: part(&|i| i < half, &|i| i < half),
            second_half: part(&|i| i >= half, &|i| i >= half),
            ..Report::default()
        };
        if k == 0 {
            return out;
        }
        let diff: Vec<f64> = (0..n).map(|i| r[i].pct - own[i].pct).collect();
        let gap = mean(diff.iter().copied()).unwrap_or(0.0);
        out.gap = Some(gap);
        // By month of entry, the empty ones too.
        let mut sums = vec![(0.0, 0usize); months];
        for (i, d) in diff.iter().enumerate() {
            let at = &mut sums[(month(entries[i]) - first) as usize];
            *at = (at.0 + d, at.1 + 1);
        }
        let held = median(r.iter().zip(&own).map(|(a, b)| a.days.max(b.days)).collect());
        let block = ((held / 30.4).round() as usize).clamp(BLOCK.0, BLOCK.1);
        let boot = bootstrap_blocks(months, block, DRAWS, 0xe817_0000 ^ n as u64, |picked| {
            let (s, c) = picked.iter().fold((0.0, 0usize), |(s, c), &m| (s + sums[m].0, c + sums[m].1));
            (c > 0).then(|| s / c as f64)
        });
        out.ci90 = boot.map(|b| b.0);
        let stretches = sums.chunks(block).filter(|c| c.iter().any(|m| m.1 > 0)).count();
        if n >= LEAST && stretches >= STRETCHES {
            out.p_value = Some(boot.filter(|b| b.1 > 1e-12).map_or(1.0, |b| (2.0 * upper_tail((gap / b.1).abs())).min(1.0)));
        }
        out
    };
    let mut rules: Vec<Report> = RULES.iter().enumerate().map(|(k, (id, _))| of(k, id)).collect();
    let judged: Vec<usize> = (0..rules.len()).filter(|&k| rules[k].p_value.is_some()).collect();
    let passed = holm(&judged.iter().map(|&k| rules[k].p_value.unwrap_or(1.0)).collect::<Vec<_>>(), ALPHA);
    for k in 1..rules.len() {
        let gap = rules[k].gap.unwrap_or(0.0);
        let sure = judged.iter().position(|j| *j == k).is_some_and(|j| passed[j]);
        let steady = [&rules[k].first_half, &rules[k].second_half].iter().all(|h| h.gap * gap > 0.0) && {
            // Not the work of a few positions: without the three that differ most its way, still so.
            let mut diff: Vec<f64> = all.iter().map(|o| (o[k].pct - o[0].pct) * gap.signum()).collect();
            diff.sort_by(|a, b| b.total_cmp(a));
            diff.iter().skip(EXTREMES).sum::<f64>() > 0.0
        };
        rules[k].verdict = if rules[k].p_value.is_none() { "few" } else if !(sure && steady) { "luck" } else if gap > 0.0 { "better" } else { "worse" };
    }
    Results { rules, outcomes: all, top, disasters: bad.len() }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A day a session from day 1000, at each close; the open is the close before, a range about them.
    fn bars(closes: &[f64]) -> Vec<DayBar> {
        closes
            .iter()
            .enumerate()
            .map(|(i, &c)| {
                let o = if i > 0 { closes[i - 1] } else { c };
                DayBar { day: 1000 + i as i64, open: o, high: o.max(c) + 1.0, low: o.min(c) - 1.0, close: c, volume: 100.0 }
            })
            .collect()
    }

    fn sold(rule: Rule, b: &[DayBar], from: usize, price: f64) -> (Option<usize>, Option<(Why, usize)>, u32) {
        let e = exit_of(rule, b, from, price, &[]);
        (e.sold, e.signal, e.waited)
    }

    #[test]
    fn a_stop_is_a_close_sold_at_the_next_open_even_through_a_gap() {
        // Bought at 100. A low of 85 is no signal; the close of 90 is the 10% stop, sold at the next open, 70.
        let mut b = bars(&[100.0, 95.0, 90.0, 72.0, 80.0]);
        b[1].low = 85.0;
        b[3].open = 70.0;
        assert_eq!(sold(Rule::Stop(10.0), &b, 0, 100.0), (Some(3), Some((Why::Stop, 2)), 0));
        assert_eq!(sold(Rule::Stop(15.0), &b, 0, 100.0), (Some(4), Some((Why::Stop, 3)), 0));
        assert_eq!(sold(Rule::Stop(10.0), &bars(&[100.0, 90.01]), 0, 100.0).1, None);
        // The buy's own day can close under it.
        assert_eq!(sold(Rule::Stop(10.0), &bars(&[88.0, 90.0]), 0, 100.0).0, Some(1));
        // On the latest close: seen, and not sold yet.
        assert_eq!(sold(Rule::Stop(10.0), &b[..3], 0, 100.0), (None, Some((Why::Stop, 2)), 0));
        assert_eq!(sold(Rule::Held, &b, 0, 100.0), (None, None, 0));
    }

    #[test]
    fn nothing_is_sold_on_a_day_locked_down_or_without_trades() {
        let mut b = bars(&[100.0, 85.0, 80.0, 76.0, 76.0, 74.0]);
        // Locked at the lower limit all of two days; then no shares traded; then open.
        for i in [2, 3] {
            (b[i].open, b[i].high, b[i].low) = (b[i].close, b[i].close, b[i].close);
        }
        b[4].volume = 0.0;
        assert_eq!(sold(Rule::Stop(10.0), &b, 0, 100.0), (Some(5), Some((Why::Stop, 1)), 3));
        // One price all day at the close before, or over it, is a thin day, not a lock.
        (b[2].open, b[2].high, b[2].low, b[2].close) = (85.0, 85.0, 85.0, 85.0);
        assert_eq!(sold(Rule::Stop(10.0), &b, 0, 100.0).0, Some(2));
        // Locked to the end: never sold.
        let mut b = bars(&[100.0, 85.0, 80.0]);
        (b[2].open, b[2].high, b[2].low) = (80.0, 80.0, 80.0);
        assert_eq!(sold(Rule::Stop(10.0), &b, 0, 100.0), (None, Some((Why::Stop, 1)), 1));
    }

    #[test]
    fn a_trail_is_from_the_highest_close_the_price_paid_the_first() {
        assert_eq!(sold(Rule::Trail(20.0), &bars(&[100.0, 150.0, 121.0, 120.0, 119.0]), 0, 100.0), (Some(4), Some((Why::Trail, 3)), 0));
        assert_eq!(sold(Rule::Trail(20.0), &bars(&[90.0, 80.0, 79.0]), 0, 100.0).0, Some(2), "20% under the price paid, with no close over it");
        // A high of the day that is no close does not count.
        let mut b = bars(&[100.0, 110.0, 90.0, 90.0]);
        b[1].high = 200.0;
        assert_eq!(sold(Rule::Trail(20.0), &b, 0, 100.0).1, None);
    }

    #[test]
    fn the_average_counts_once_it_was_closed_above() {
        // Fifty days at 100, then bought at 90 under the average: closes under it do not sell until one has been over it.
        let mut closes = vec![100.0; 50];
        closes.extend([90.0, 91.0, 92.0, 105.0, 104.0, 98.0, 97.0]);
        let b = bars(&closes);
        assert_eq!(sold(Rule::Average(None), &b, 50, 90.0), (Some(56), Some((Why::Average, 55)), 0));
        // With the stop from the start, that comes first where it does.
        closes[51] = 76.0;
        assert_eq!(sold(Rule::Average(Some(15.0)), &bars(&closes), 50, 90.0), (Some(52), Some((Why::Stop, 51)), 0));
        assert_eq!(sold(Rule::Average(None), &bars(&closes), 50, 90.0).1, Some((Why::Average, 55)));
        // Too short a history for an average: no signal.
        assert_eq!(sold(Rule::Average(None), &bars(&[100.0, 120.0, 60.0, 50.0]), 0, 100.0).1, None);
        // The RSI's nth time, by the bars it is told of, those of before the buy no matter.
        let e = |nth| exit_of(Rule::Rsi(nth, 15.0), &b, 50, 90.0, &[(10, 2), (53, 2), (55, 3)]);
        assert_eq!((e(2).sold, e(3).sold, e(2).signal), (Some(54), Some(56), Some((Why::Rsi, 53))));
    }

    #[test]
    fn later_days_do_not_move_an_exit_already_made() {
        let closes: Vec<f64> = (0..300).map(|i| 100.0 + 30.0 * (i as f64 / 23.0).sin() + (i * 7 % 11) as f64).collect();
        let b = bars(&closes);
        let nths = |b: &[DayBar]| rsi_weeks::nths(&rsi_weeks::weeks(b, b.last().unwrap().day), WINDOW);
        for (id, rule) in RULES {
            let was = exit_of(rule, &b, 60, closes[60], &nths(&b));
            let Some(at) = was.sold else { continue };
            let mut changed = b.clone();
            changed[at + 1..].iter_mut().for_each(|x| (x.open, x.high, x.low, x.close) = (1.0, 900.0, 1.0, 900.0));
            assert_eq!(exit_of(rule, &changed, 60, closes[60], &nths(&changed)), was, "{id}");
            // Nor does the sale's own day after its open.
            changed[at].close = 3.0;
            assert_eq!(exit_of(rule, &changed, 60, closes[60], &nths(&changed)).sold, Some(at), "{id}");
        }
    }

    fn free() -> ChargesModel {
        ChargesModel { delivery_brokerage_pct: 0.0, stt_delivery_pct: 0.0, exchange_pct: 0.0, sebi_per_crore: 0.0, stamp_delivery_pct: 0.0, dp_per_sell: 0.0, ..ChargesModel::default() }
    }

    fn position(lots: &[(i64, f64, f64)], sales: &[(i64, f64, f64)], bars: Vec<DayBar>) -> Position {
        let units: f64 = lots.iter().map(|l| l.2).sum();
        let gone: f64 = sales.iter().map(|s| s.2).sum();
        Position {
            key: "K".into(),
            symbol: "S".into(),
            price: lots[0].1,
            lots: lots.iter().map(|&(d, p, q)| Lot { day: 1000 + d, price: p, paid: p * q, charges: 0.0 }).collect(),
            sales: sales.iter().map(|&(d, p, q)| Sale { day: 1000 + d, price: p, share: q / units, got: p * q, charges: 0.0 }).collect(),
            left: (units - gone) / units,
            bars,
            charges: free(),
        }
    }

    #[test]
    fn both_readings_of_a_position_by_hand() {
        // 10 at 100 on day 0, 10 more at 80 on day 3; half sold at 90 on day 5, the rest held at 70 now, day 6.
        let mut b = bars(&[100.0, 95.0, 90.0, 80.0, 85.0, 90.0, 70.0]);
        b[3].open = 82.0;
        let p = position(&[(0, 100.0, 10.0), (3, 80.0, 10.0)], &[(5, 90.0, 10.0)], b);
        let index = |d: Day| Some(1000.0 + 10.0 * (d - 1000) as f64);
        let o = outcomes(&p, &index, true).unwrap();
        let of = |id: &str| &o[RULES.iter().position(|r| r.0 == id).unwrap()];
        // His: half at 90, half at 70 against 100; in rupees 900 + 700 less 1,800; five days for half, six for half.
        let y = of("yours");
        assert!((y.pct + 20.0).abs() < 1e-9 && (y.rs + 200.0).abs() < 1e-9 && (y.days - 5.5).abs() < 1e-9 && (y.nifty.unwrap() - 5.5).abs() < 1e-9, "{y:?}");
        assert_eq!((y.sold.clone(), y.later, y.paid), (None, 0.0, 1800.0));
        // Held: both lots at 70.
        let h = of("held");
        assert!((h.pct + 30.0).abs() < 1e-9 && (h.rs + 400.0).abs() < 1e-9 && h.sold.is_none() && !h.asked);
        // The 10% stop sees day 2's 90 and sells at day 3's open, 82 less slippage: before the second lot, bought that day.
        let s = of("stop10");
        let got = 82.0 * 0.999;
        assert!((s.pct - (got - 100.0)).abs() < 1e-9 && (s.rs - (got - 100.0) * 10.0).abs() < 1e-9, "{s:?}");
        assert_eq!((s.paid, s.later, s.sold.clone(), s.why, s.days), (1000.0, 800.0, Some(day_str(1003)), Some(Why::Stop), 3.0));
        // The 20% one sees day 3's 80 and has the second lot too.
        let s = of("stop20");
        assert!((s.paid - 1800.0).abs() < 1e-9 && (s.rs - (20.0 * 80.0 * 0.999 - 1800.0)).abs() < 1e-9, "{s:?}");
        // With charges, the same less them: 0.1% STT on each side and no more.
        let taxed = Position { charges: ChargesModel { stt_delivery_pct: 0.1, ..free() }, ..p.clone() };
        let t = &outcomes(&taxed, &index, true).unwrap()[2];
        assert!((t.pct - (got - 100.0) + (1.0 + 0.82) / 1000.0 * 100.0).abs() < 1e-9, "{t:?}");
        assert_eq!(outcomes(&taxed, &index, false).unwrap(), outcomes(&p, &index, true).unwrap());
        // Bought after the last close here: nothing to say.
        assert!(outcomes(&position(&[(9, 100.0, 1.0)], &[], p.bars.clone()), &index, true).is_none());
    }

    #[test]
    fn a_stop_that_shook_a_winner_out_is_told() {
        let of = |closes: &[f64], id: &str| {
            let o = outcomes(&position(&[(0, 100.0, 1.0)], &[], bars(closes)), &|_| None, true).unwrap();
            let o = &o[RULES.iter().position(|r| r.0 == id).unwrap()];
            (o.why, o.shaken)
        };
        // 8% under on day 1, not yet 10%; later 25% over the price paid, or a rupee short of it.
        let back = [100.0, 91.5, 95.0, 110.0, 125.0, 120.0];
        assert_eq!((of(&back, "stop8"), of(&back, "stop10")), ((Some(Why::Stop), true), (None, false)));
        assert!(!of(&[100.0, 91.5, 95.0, 124.0], "stop8").1);
        // That far over it before the stop is no shake-out, nor is a trailing stop's sale.
        assert_eq!(of(&[100.0, 130.0, 91.0, 90.0], "stop8"), (Some(Why::Stop), false));
        assert_eq!(of(&[100.0, 200.0, 150.0, 150.0, 210.0], "trail20"), (Some(Why::Trail), false));
    }

    #[test]
    fn a_split_inside_a_position_changes_nothing() {
        // As the server gives them: bars and lots in today's prices, so a 1-for-5 split at 500 is a flat line at 100.
        let flat = position(&[(0, 100.0, 50.0)], &[(4, 110.0, 50.0)], bars(&[100.0, 101.0, 100.0, 105.0, 110.0, 112.0]));
        let o = outcomes(&flat, &|_| None, true).unwrap();
        assert!((o[0].pct - 10.0).abs() < 1e-9 && o[2].sold.is_none() && (o[1].pct - 12.0).abs() < 1e-9 && o[0].nifty.is_none());
    }

    /// Positions of one kind, `pct` by rule; the rupees as many thousands.
    fn made(pcts: &[[f64; 2]]) -> Vec<Vec<Outcome>> {
        let o = |pct: f64, k: usize| Outcome { pct, rs: pct * 1000.0, paid: 100_000.0, later: 0.0, days: 20.0, nifty: Some(1.0), sold: Some(day_str(if k == 0 { 30_000 } else { 29_000 })), why: Some(Why::Stop), waited: 0, asked: false, shaken: k == 2 && pct > 0.0 };
        pcts.iter().map(|p| (0..RULES.len()).map(|k| o(p[usize::from(k == 2)], k)).collect()).collect()
    }

    #[test]
    fn a_report_by_hand() {
        let r = report(&[20_000, 20_010, 20_020, 20_030], made(&[[60.0, 20.0], [-80.0, -12.0], [10.0, 5.0], [-10.0, -10.0]]));
        let (y, s) = (&r.rules[0], &r.rules[2]);
        assert_eq!((y.avg, y.median, y.won, y.avg_gain, y.avg_loss, y.worst), (-5.0, 0.0, 2, Some(35.0), Some(-45.0), -80.0));
        assert_eq!((s.avg, s.gap, s.rs), (0.75, Some(5.75), 3_000.0));
        assert_eq!((r.top.clone(), r.disasters, s.saved, s.disasters_avg), (vec![0, 2], 1, 1, Some(-12.0)));
        // Of the 70,000 his winners made it kept 25,000, both sold before he did.
        assert_eq!((s.top_early, s.top_kept.map(f64::round)), (2, Some(36.0)));
        assert_eq!((y.top_early, y.top_kept, y.saved), (0, Some(100.0), 0));
        // Halves by entry; each rule without its own three largest.
        assert_eq!((s.first_half.avg, s.first_half.gap, s.second_half.avg, s.second_half.gap), (4.0, 14.0, -2.5, -2.5));
        assert_eq!((y.no_losses.n, y.no_losses.avg, y.no_gains.avg, y.no_gains.rs), (2, 35.0, -45.0, -90_000.0));
        assert_eq!((y.shaken, r.rules[1].shaken, s.shaken), (None, None, Some(2)));
        assert_eq!((s.ahead, s.nifty), (Some(-0.25), Some(1.0)));
        assert!(r.rules[1..].iter().all(|x| x.verdict == "few" && x.p_value.is_none()), "four positions say nothing");
        assert_eq!(report(&[], Vec::new()), Results::default());
    }

    #[test]
    fn a_verdict_needs_many_entries_both_halves_and_more_than_three_of_them() {
        // Two a month over five years.
        let entries: Vec<Day> = (0..120).map(|i| 18_000 + i * 15).collect();
        let kind = |f: &dyn Fn(usize) -> f64| {
            let r = report(&entries, made(&(0..120).map(|i| { let y = (i * 37 % 41) as f64 - 20.0; [y, y + f(i)] }).collect::<Vec<_>>()));
            assert!(r.rules.iter().skip(1).filter(|x| x.id != "stop8").all(|x| x.verdict == "luck"), "the rest did as he did");
            r.rules[2].verdict
        };
        let noise = |i: usize| (i * 53 % 17) as f64 - 8.0;
        assert_eq!(kind(&|i| 5.0 + noise(i)), "better");
        assert_eq!(kind(&|i| -5.0 + noise(i)), "worse");
        assert_eq!(kind(&noise), "luck");
        assert_eq!(kind(&|i| if i < 60 { 12.0 } else { -1.0 } + noise(i)), "luck", "in one half only");
        assert_eq!(kind(&|i| if [20, 60, 100].contains(&i) { 300.0 } else { -0.5 }), "luck", "three positions made all of it");
        // As many, all in one spring: one stretch of time.
        let spring: Vec<Day> = (0..120).map(|i| 18_000 + i / 2).collect();
        let r = report(&spring, made(&(0..120).map(|i| [0.0, 5.0 + noise(i)]).collect::<Vec<_>>()));
        assert_eq!(r.rules[2].verdict, "few");
        assert_eq!(r, report(&spring, r.outcomes.clone()), "the same twice");
    }
}
