//! The owner's own way out, and what the studies share: which stocks are strong
//! and in an uptrend, what a trade came to, prices that tore apart, and one
//! list of signals as many accounts.
//!
//! **His exit** ([`sell_at`]). A stop on all the shares, never moved; a quarter
//! sold at +40%, a quarter at +50%; and whatever is held sold at the open after
//! a close under the 50-day average, from the buy on.
//!
//! **In the day.** A stop fills at its price, or the open if that is under it,
//! less slippage; a target is a limit order: its price, or the open if over it.
//! In one bar that touched both the stop is taken to have come first. What the
//! open itself decides came before either. The day of the buy counts whole, as
//! it is bought at the open. A stock locked at its lower limit is not sold until
//! the open of a day it can be.
//!
//! What came after [`LOOKED`] had been seen before the studies were made: no
//! figure of theirs is a clean check, and none is called one.

use tradoor_screens::{self as screens, Bar};

use super::account::{self, Closes, Figures, Order, Rules, Script};
use super::trade::{self, CAP, Calendar, Fill, Path};
use super::*;
use crate::exits::tradable;

/// The least RS rating: the strongest fifth.
pub(super) const RATING: u8 = 80;
pub(super) const YEAR: usize = 252;
/// His targets, percent over the price paid, and the part of the first shares sold at each.
pub(super) const TARGETS: [f64; 2] = [40.0, 50.0];
const PART: f64 = 0.25;
const AVERAGE: usize = 50;
/// A best gain of this much, percent, and what was given back of it is told.
pub(super) const BIG: f64 = 20.0;
/// The first study was read by the owner up to here: the time after it is no longer unseen.
const LOOKED: &str = "2024-01-01";
/// What a position risks, percent of the account.
pub const RISKS: [f64; 2] = [1.0, 0.5];

/// A fill, and whether it was a limit order (no slippage) and made during the day rather than at its open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Deal {
    pub fill: Fill,
    pub limit: bool,
    pub within: bool,
}

/// What sold the last of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Why {
    #[default]
    Held,
    Stop,
    /// The 50-day rule, before the first target was sold or after.
    Early,
    Average,
    /// The longest a trade lasts, or another exit's own rule.
    Other,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sold {
    pub deals: Vec<Deal>,
    pub end: usize,
    pub left: f64,
    pub why: Why,
}

/// His plan from a buy at `paid` on bar `buy`, its stop so many percent under that, read no further than `last`. Bought at
/// the open, or during that day, of which the low may have come before: with `low` it counts for the stop, without it only
/// a close there does, which surely came after.
pub fn sell_at(p: &Path, buy: usize, paid: f64, stop: f64, last: usize, low: bool) -> Sold {
    let bars = p.bars;
    let stop = paid * (1.0 - stop / 100.0);
    let targets = TARGETS.map(|t| paid * (1.0 + t / 100.0));
    let all = 1.0 / paid;
    let mut t = Sold { deals: vec![Deal { fill: Fill { bar: buy, units: all, price: paid }, limit: false, within: false }], end: buy, left: all, ..Sold::default() };
    // Targets sold.
    let mut hit = 0;
    // Decided, and sold at the next open that can be.
    let mut waiting: Option<Why> = None;
    let last = last.min(bars.len() - 1);
    for j in buy..=last {
        let b = &bars[j];
        let can = tradable(b, if j > 0 { bars[j - 1].close } else { b.open });
        t.end = j;
        let deal = |units: f64, price: f64, limit: bool, within: bool| Deal { fill: Fill { bar: j, units: -units, price }, limit, within };
        let market = |price: f64| price * (1.0 - p.slip(j));
        if j > buy {
            // The open: a stop it is at or under is a sale there.
            if waiting.is_none() && b.volume > 0.0 && b.open <= stop {
                waiting = Some(Why::Stop);
            }
            if let Some(why) = waiting {
                if can {
                    t.deals.push(deal(t.left, market(b.open), false, false));
                    (t.left, t.why) = (0.0, why);
                    break;
                }
                continue;
            }
            while b.volume > 0.0 && hit < TARGETS.len() && b.open >= targets[hit] {
                t.deals.push(deal(all * PART, b.open, true, false));
                (t.left, hit) = (t.left - all * PART, hit + 1);
            }
        }
        if b.volume > 0.0 {
            if (if j == buy && !low { b.close } else { b.low }) <= stop {
                if can {
                    t.deals.push(deal(t.left, market(stop), false, true));
                    (t.left, t.why) = (0.0, Why::Stop);
                    break;
                }
                waiting = Some(Why::Stop);
                continue;
            }
            while hit < TARGETS.len() && b.high >= targets[hit] {
                t.deals.push(deal(all * PART, targets[hit], true, true));
                (t.left, hit) = (t.left - all * PART, hit + 1);
            }
        }
        if p.average(j, AVERAGE).is_some_and(|a| b.close < a) {
            waiting = Some(if hit == 0 { Why::Early } else { Why::Average });
        } else if p.at[j] + 1 >= p.at[buy] + CAP {
            waiting = Some(Why::Other);
        }
    }
    t
}

/// An exit decided on the close, all bought at `paid` on `buy`.
pub(super) fn closes(p: &Path, buy: usize, paid: f64, exit: trade::Exit, last: usize) -> Sold {
    let t = trade::run_at(p, buy, paid, exit, last);
    let why = if t.left > 0.0 { Why::Held } else if t.stopped { Why::Stop } else { Why::Other };
    Sold { deals: t.fills.iter().map(|&fill| Deal { fill, limit: false, within: false }).collect(), end: t.end, left: t.left, why }
}

/// The day a price tore apart that a trade seen on bar `seen` was read or held across: from the year its setup is read
/// from to the bar its longest exit ends on.
pub(super) fn torn_in(torn: &[(usize, f64)], seen: usize, end: usize) -> Option<(usize, f64)> {
    torn.iter().copied().find(|(j, _)| (seen.saturating_sub(YEAR - 1) + 1..=end).contains(j))
}

/// What came in the year after a sale is not known where the price tore apart in it.
pub(super) fn torn_after(p: &Path, torn: &[(usize, f64)], end: usize, o: &mut Out) {
    if torn.iter().any(|(j, _)| *j > end && p.at[*j] <= p.at[end] + YEAR) {
        o.later = None;
    }
}

/// A day a stock's price tore apart, and the trades left out for it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Torn {
    /// The company's ticker as it was last.
    pub symbol: String,
    pub day: String,
    /// The open against the close before, percent.
    pub change: f64,
    pub trades: usize,
}

/// The torn days of a study, the most trades first; `of`: stock, day, part.
pub(super) fn torn_list(names: &[String], of: impl Iterator<Item = (u32, Day, f64)>) -> Vec<Torn> {
    let mut by: BTreeMap<(u32, Day), (f64, usize)> = BTreeMap::new();
    for (stock, day, part) in of {
        by.entry((stock, day)).or_insert((part, 0)).1 += 1;
    }
    // `ABC_NS`, or a company that has left, `ABC#12`.
    let name = |s: &str| s.split('#').next().unwrap_or(s).trim_end_matches("_NS").to_string();
    let mut out: Vec<Torn> = by.into_iter().map(|((stock, day), (part, trades))| Torn { symbol: name(&names[stock as usize]), day: day_str(day), change: (part - 1.0) * 100.0, trades }).collect();
    out.sort_by(|a, b| b.trades.cmp(&a.trades).then_with(|| a.day.cmp(&b.day)));
    out
}

/// What a trade came to, percent of the money put in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Out {
    pub ret: f32,
    pub over: f32,
    pub days: f32,
    /// Charges and slippage.
    pub cost: f32,
    /// The best gain while it was held, by the day's high; and the last sale's own gain, none while held.
    pub best: f32,
    pub last: Option<f32>,
    /// Sessions from the buy's to the last sale's; the day of the buy is 0.
    pub wait: u16,
    pub why: Why,
    /// Sold by the stop, or the 50-day rule before +40%: whether the stock was over +40% in the 252 sessions after; none
    /// where they are not over.
    pub later: Option<bool>,
}

pub(super) fn outcome(p: &Path, buy: usize, s: &Sold, market: &Calendar, model: &ChargesModel) -> Option<Out> {
    let t = trade::Trade { fills: s.deals.iter().map(|d| d.fill).collect(), end: s.end, left: s.left, ..trade::Trade::default() };
    let m = trade::made(p, &t, market, model)?;
    // What is not in the result but was paid: the charges as the result has them, and the slippage in the prices.
    let mut cost = 0.0;
    for d in &s.deals {
        let rs = d.fill.units.abs() * d.fill.price;
        cost += trade::charge(model, d.fill.units > 0.0, rs, p.bars[d.fill.bar].day);
        if !d.limit {
            let slip = p.slip(d.fill.bar);
            cost += rs * slip / (1.0 + slip * d.fill.units.signum());
        }
    }
    let paid = s.deals.first()?.fill.price;
    let gain = |price: f64| (price / paid - 1.0) * 100.0;
    let sold = s.left <= 0.0;
    // Of the last day only what surely came before the sale: its open, if sold after it, and what a target filled at.
    let last = s.deals.last()?;
    let mut best = p.bars[buy..s.end + usize::from(!sold)].iter().map(|b| b.high).fold(paid, f64::max);
    if sold && last.within {
        best = best.max(p.bars[s.end].open);
    }
    best = s.deals.iter().filter(|d| d.limit).map(|d| d.fill.price).fold(best, f64::max);
    let until = p.at[s.end] + YEAR;
    let later = (matches!(s.why, Why::Stop | Why::Early) && until < market.days.len()).then(|| p.bars.iter().enumerate().skip(s.end + 1).take_while(|(j, _)| p.at[*j] <= until).any(|(_, b)| gain(b.high) >= TARGETS[0]));
    Some(Out {
        ret: m.ret as f32,
        over: m.over as f32,
        days: m.days as f32,
        cost: (cost * 100.0) as f32,
        best: gain(best) as f32,
        last: sold.then(|| gain(last.fill.price) as f32),
        wait: (p.at[s.end] - p.at[buy]).min(u16::MAX as usize) as u16,
        why: s.why,
        later,
    })
}

// ------------------------------------------------------------------ the answer

/// The same trades over a part of the time.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Side {
    pub n: f64,
    pub won: f64,
    pub ret: f64,
    pub over: f64,
    pub a_year: f64,
}

/// An account's figures over every list: the 5th, 50th and 95th of 100.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lists {
    pub a_year: [f64; 3],
    pub fall: [f64; 3],
    pub worst_fall: f64,
    pub trades_a_year: f64,
    pub invested: f64,
    /// Percent of the lists that made more than NIFTY 50.
    pub ahead: Option<f64>,
}

/// Whether the stock passes the Screener's Trend template on bar `i`.
pub(super) fn in_shape(p: &Path, seen: &[Bar], i: usize) -> bool {
    // The averages at hand first: the template adds each up anew.
    let line = |n: usize| p.average(i, n).unwrap_or(f64::MAX);
    p.bars[i].close > line(50) * 0.999_999 && line(50) > line(200) * 0.999_999 && screens::trend_template(&seen[i + 1 - YEAR..=i])
}

/// The value a part `q` of them are at or under.
pub(super) fn at(xs: &[f64], q: f64) -> f64 {
    let mut xs = xs.to_vec();
    xs.sort_by(f64::total_cmp);
    xs.get(((xs.len().max(1) - 1) as f64 * q).round() as usize).copied().unwrap_or(0.0)
}

pub(super) fn held(o: &Out) -> f64 {
    (o.days as f64).max(1.0)
}

/// Averages over trades.
pub(super) fn side_of<'a>(of: impl Iterator<Item = &'a Out>) -> Side {
    let (mut n, mut won, mut ret, mut over, mut days) = (0usize, 0usize, 0.0, 0.0, 0.0);
    for o in of {
        (n, won) = (n + 1, won + (o.ret > 0.0) as usize);
        (ret, over, days) = (ret + o.ret as f64, over + o.over as f64, days + held(o));
    }
    let each = n.max(1) as f64;
    Side { n: n as f64, won: share(won, n), ret: ret / each, over: over / each, a_year: if days > 0.0 { over / days * 365.0 } else { 0.0 } }
}

/// The session the later part begins on: the first the owner had read a study on, where there is enough either side
/// of it, and whether it is that; else after the first 60%.
pub(super) fn later_part(days: &[Day]) -> (usize, bool) {
    let sessions = days.len();
    let marked = days.partition_point(|d| *d < crate::data::parse_day(LOOKED).unwrap_or(0));
    let looked = marked > WARMUP + 126 && marked + 126 < sessions;
    (if looked { marked } else { WARMUP + ((sessions - WARMUP) as f64 * LEARN) as usize }, looked)
}

/// One list of signals as so many accounts, a day's taken in another order by each.
#[allow(clippy::too_many_arguments)]
pub(super) fn orders_of(scripts: &[Script], orders: u32, closes: &Closes, days: &[Day], from: usize, rules: Rules, index: Option<f64>, model: &ChargesModel) -> Lists {
    told((1..=orders as u64).map(|o| account::run(scripts, closes, days, from, days.len() - 1, rules, Order::Random(o.wrapping_mul(0x9e37_79b9_7f4a_7c15)), model)).collect(), days, from, rules, index)
}

pub(super) fn told(runs: Vec<account::Run>, days: &[Day], from: usize, rules: Rules, index: Option<f64>) -> Lists {
    let years = ((days[days.len() - 1] - days[from]) as f64 / 365.25).max(1e-9);
    let runs: Vec<(Figures, account::Run)> = runs.into_iter().map(|r| (account::with_start(&r, rules.capital), r)).collect();
    let of = |f: &dyn Fn(&(Figures, account::Run)) -> f64| runs.iter().map(f).collect::<Vec<f64>>();
    let three = |v: &[f64]| [0.05, 0.5, 0.95].map(|q| at(v, q));
    let falls = of(&|r| r.0.fall);
    Lists {
        a_year: three(&of(&|r| r.0.a_year)),
        worst_fall: falls.iter().copied().fold(0.0, f64::max),
        fall: three(&falls),
        trades_a_year: median(of(&|r| r.1.trades as f64)) / years,
        invested: median(of(&|r| r.1.invested)),
        ahead: index.map(|i| share(runs.iter().filter(|r| r.0.a_year > i).count(), runs.len())),
    }
}
