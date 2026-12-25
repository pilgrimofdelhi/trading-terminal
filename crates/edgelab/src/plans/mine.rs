//! My exit plan: the owner's own way out, tested on strong stocks in an uptrend
//! (Edge Lab → Run; docs/edgelab/my-exit-plan.md). A study of its own beside the
//! swing plans: its own trades, table and family of tests.
//!
//! **Entry.** His day of buying is his own judgement, so none is made up: days
//! are drawn by chance. A stock counts at a close when it passes the Screener's
//! own Trend template ([`screens::trend_template`]) with an RS rating of
//! [`RATING`] or more among the liquid stocks. Every other session one of them is
//! drawn and bought at the next open; a stock drawn is not drawn again for a
//! year. [`SEEDS`] such lists are drawn, each with a random liquid stock beside
//! every trade, bought after the same close.
//!
//! **His exit** ([`sell`]). A stop on all the shares, never moved; a quarter sold
//! at +40%, a quarter at +50%; and whatever is held sold at the open after a
//! close under the 50-day average, from the buy on. Whether that closes too
//! early is the open question, so three variations start the 50-day rule later
//! ([`From`]): once the stock has been 10% up, 20% up, or both targets are sold.
//!
//! **In the day.** A stop fills at its price, or the open if that is under it,
//! less slippage; a target is a limit order: its price, or the open if over it.
//! One bar that touched both: the stop is taken to have come first, and counted.
//! What the open itself decides came before either. The day of the buy counts
//! whole, as it is bought at the open. A stock locked at its lower limit is not
//! sold until the open of a day it can be. The same stops are also decided on
//! the close and sold at the next open.
//!
//! **Judged** as the swing plans are, all of this study's tests as one family.
//! Trades across a price that tore apart overnight ([`trade::torn`]) are left out of every
//! row since version 2, counted, and each such day is told by name.
//!
//! What came after [`LOOKED`] had been seen before the study was made: no figure
//! here is a clean check, and none is called one.

use std::collections::HashMap;

use tradoor_screens::{self as screens, Bar};

use super::account::{self, Closes, Figures, Order, Rules, Script};
use super::entries::{self, Signal};
use super::trade::{self, CAP, Calendar, EXITS, Fill, Path, exit_at};
use super::*;
use crate::building::Plan;
use crate::exits::tradable;

/// Changes with what the study works out, as [`super::VERSION`].
pub const VERSION: u32 = 2;
pub const SEEDS: usize = 50;
/// Sessions between two draws of a list, and those a stock drawn is left out for.
const EVERY: usize = 2;
const REST: usize = 252;
/// The least RS rating: the strongest fifth.
pub(super) const RATING: u8 = 80;
pub(super) const YEAR: usize = 252;
/// The stops tried, percent: his four, and three wider ones beside them.
pub const STOPS: [f64; 7] = [3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 15.0];
pub const HIS: usize = 4;
/// His targets, percent over the price paid, and the part of the first shares sold at each.
pub(super) const TARGETS: [f64; 2] = [40.0, 50.0];
const PART: f64 = 0.25;
const AVERAGE: usize = 50;
/// A best gain of this much, percent, and what was given back of it is told.
pub(super) const BIG: f64 = 20.0;
/// The swing plans were read by the owner up to here: the time after it is no longer unseen.
const LOOKED: &str = "2024-01-01";
/// What a position risks, percent of the account.
pub const RISKS: [f64; 2] = [1.0, 0.5];

/// From when a close under the 50-day average sells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum From {
    /// The day of the buy: his plan.
    Buy,
    /// Once the stock has been this many percent over the price paid, in the day.
    Up(f64),
    /// Once both targets are sold.
    Targets,
}

/// The variations of when, by the name their rows begin with.
const LATER: [(&str, From); 3] = [("from10_", From::Up(10.0)), ("from20_", From::Up(20.0)), ("after50_", From::Targets)];

/// His plan with one stop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mine {
    pub stop: f64,
    /// Sold in the day the stop is touched; else after a close at or under it.
    pub touch: bool,
    pub from: From,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    Mine(Mine),
    /// One of the swing plans' exits, as it is there: decided on the close, with its 15% stop.
    Other(usize),
}

/// Every row, in the order shown: his plan by stop, the same on the close, the variations, the others.
pub fn ways() -> Vec<(String, Way)> {
    let named = |name: &str, n: usize, touch: bool, from: From| STOPS[..n].iter().map(|&stop| (format!("{name}{stop}"), Way::Mine(Mine { stop, touch, from }))).collect::<Vec<_>>();
    let mut out = [named("day", STOPS.len(), true, From::Buy), named("close", STOPS.len(), false, From::Buy)].concat();
    LATER.iter().for_each(|(name, from)| out.extend(named(name, HIS, true, *from)));
    out.extend(["avg200", "avg50", "trail20", "time12"].map(|id| (id.to_string(), Way::Other(exit_at(id)))));
    out
}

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
    /// Bars that touched the stop and a target, the stop taken as first.
    pub both: u8,
}

/// His plan from a buy at the open of `buy`, read no further than `last`.
pub fn sell(p: &Path, buy: usize, m: Mine, last: usize) -> Sold {
    sell_at(p, buy, p.bars[buy].open * (1.0 + p.slip(buy)), m, last, true)
}

/// The same, bought at `paid`: at the open, or during that day. Of a day bought in, its low may have come before: with
/// `low` it counts for the stop, without it only a close there does, which surely came after.
pub fn sell_at(p: &Path, buy: usize, paid: f64, m: Mine, last: usize, low: bool) -> Sold {
    let bars = p.bars;
    let stop = paid * (1.0 - m.stop / 100.0);
    let targets = TARGETS.map(|t| paid * (1.0 + t / 100.0));
    let all = 1.0 / paid;
    let mut t = Sold { deals: vec![Deal { fill: Fill { bar: buy, units: all, price: paid }, limit: false, within: false }], end: buy, left: all, ..Sold::default() };
    // Targets sold, and whether the 50-day rule has begun.
    let (mut hit, mut begun) = (0, m.from == From::Buy);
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
            if waiting.is_none() && m.touch && b.volume > 0.0 && b.open <= stop {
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
            let reached = |hit: usize| hit < TARGETS.len() && b.high >= targets[hit];
            if m.touch && (if j == buy && !low { b.close } else { b.low }) <= stop {
                t.both += reached(hit) as u8;
                if can {
                    t.deals.push(deal(t.left, market(stop), false, true));
                    (t.left, t.why) = (0.0, Why::Stop);
                    break;
                }
                waiting = Some(Why::Stop);
                continue;
            }
            while reached(hit) {
                t.deals.push(deal(all * PART, targets[hit], true, true));
                (t.left, hit) = (t.left - all * PART, hit + 1);
            }
            begun |= hit == TARGETS.len() || matches!(m.from, From::Up(pct) if b.high >= paid * (1.0 + pct / 100.0));
        }
        if !m.touch && b.close <= stop {
            waiting = Some(Why::Stop);
        } else if begun && p.average(j, AVERAGE).is_some_and(|a| b.close < a) {
            waiting = Some(if hit == 0 { Why::Early } else { Why::Average });
        } else if p.at[j] + 1 >= p.at[buy] + CAP {
            waiting = Some(Why::Other);
        }
    }
    t
}

fn follow(p: &Path, buy: usize, way: Way, last: usize) -> Sold {
    match way {
        Way::Mine(m) => sell(p, buy, m, last),
        Way::Other(exit) => closes(p, buy, p.bars[buy].open * (1.0 + p.slip(buy)), EXITS[exit].1, last),
    }
}

/// One of the swing plans' exits, all bought at `paid` on `buy`.
pub(super) fn closes(p: &Path, buy: usize, paid: f64, exit: trade::Exit, last: usize) -> Sold {
    let t = trade::run_at(p, buy, paid, Plan::Once, exit, false, last);
    let why = if t.left > 0.0 { Why::Held } else if t.stopped { Why::Stop } else { Why::Other };
    Sold { deals: t.fills.iter().map(|&fill| Deal { fill, limit: false, within: false }).collect(), end: t.end, left: t.left, why, both: 0 }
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
    pub both: u8,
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
        both: s.both,
    })
}

// ------------------------------------------------------------------ the answer

/// The same trades over a part of the time.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Side {
    /// Trades a list, on average.
    pub n: f64,
    pub won: f64,
    pub ret: f64,
    pub over: f64,
    pub a_year: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: String,
    /// Different trades, of all lists.
    pub trades: usize,
    pub all: Side,
    pub before: Side,
    pub after: Side,
    /// The random stocks bought the same days, sold the same way.
    pub random: Side,
    pub gain: Option<f64>,
    pub loss: Option<f64>,
    pub median: f64,
    pub worst: f64,
    /// The average result with the trades left out for a torn price: what version 1 told.
    pub with_torn: f64,
    /// The average result of a list: the 5th and 95th of 100 lists.
    pub lists: [f64; 2],
    pub days: f64,
    pub cost: f64,
    /// Percent sold by the first stop, sessions till then (middle), and percent of all sold by it in their first five.
    pub stopped: f64,
    pub wait: Option<f64>,
    pub soon: f64,
    pub hit40: f64,
    pub hit50: f64,
    /// Losing trades in a row in a list: the middle list and the worst.
    pub losing: [f64; 2],
    /// Trades sold whose best gain was 20% or more, percent; what of it was gone at the last sale, middle and average, percent; the average best gain and the average result.
    pub big: f64,
    pub back: Option<[f64; 2]>,
    pub best: Option<f64>,
    pub kept: Option<f64>,
    /// Had been 20% up or more and still ended at a loss, percent of all.
    pub round: f64,
    /// Of the stop-outs a year old, percent over +40% within the year after.
    pub missed: Option<f64>,
    /// His plan only: sold by the 50-day rule before +40%, percent; and of those a year old, percent over +40% within it.
    pub early: Option<f64>,
    pub too_early: Option<f64>,
    /// Percent of trades with a day that touched stop and target.
    pub both: f64,
    pub open: f64,
    /// For each year in the market: over NIFTY 50; over the random stocks; over the same trades sold under the 200-day average.
    pub nifty: Gap,
    pub against_random: Gap,
    pub against200: Option<Gap>,
    /// Stops in the day only: points a trade over the same stop decided on the close.
    pub against_close: Option<Gap>,
    /// Variations only: for each year in the market, over his plan with the same stop.
    pub against_plan: Option<Gap>,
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

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    /// Asked for, percent of the account a position.
    pub risk: f64,
    /// The part of it one position gets, percent; what that risks at the stop's price; and what a stop-out lost on average.
    pub size: f64,
    pub taken: f64,
    pub lost: Option<f64>,
    pub capped: bool,
    pub whole: Lists,
    pub later: Lists,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MineResult {
    pub from: String,
    pub to: String,
    /// The first session of the later part, and whether that is the date the swing plans had been read by.
    pub split: String,
    pub looked: bool,
    pub sessions: usize,
    pub stocks: usize,
    pub gone: usize,
    pub liquid: usize,
    /// Stocks that qualified on an average session, trades drawn a list, and those that could not be bought in ten days.
    pub qualified: f64,
    pub lists: usize,
    pub drawn: f64,
    pub unbought: usize,
    /// Different trades left out for a torn price, and its days.
    pub left_out: usize,
    pub torn: Vec<Torn>,
    pub capital: f64,
    pub rows: Vec<Row>,
    pub accounts: Vec<Account>,
    pub indices: Vec<IndexRow>,
}

// ------------------------------------------------------------------ the draws

/// (session, bar) a stock was liquid on; and with the shape of an uptrend, its RS score; and its score each session it has one.
#[derive(Default)]
pub(super) struct Seen {
    pub liquid: Vec<(u32, u32)>,
    pub strong: Vec<(u32, u32, f32)>,
    pub scores: Vec<(u32, f32)>,
}

/// Whether the stock passes the Screener's Trend template on bar `i`.
pub(super) fn in_shape(p: &Path, seen: &[Bar], i: usize) -> bool {
    // The averages at hand first: the template adds each up anew.
    let line = |n: usize| p.average(i, n).unwrap_or(f64::MAX);
    p.bars[i].close > line(50) * 0.999_999 && line(50) > line(200) * 0.999_999 && screens::trend_template(&seen[i + 1 - YEAR..=i])
}

pub(super) fn scan(p: &Path, market: &Calendar) -> Seen {
    let mut out = Seen::default();
    let bars = p.bars;
    let seen: Vec<Bar> = bars.iter().map(|b| Bar { day: b.day, open: b.open, high: b.high, low: b.low, close: b.close, volume: b.volume }).collect();
    for i in YEAR..bars.len() {
        let at = p.at[i];
        if market.days.get(at) != Some(&bars[i].day) {
            continue;
        }
        let score = screens::liquid(&seen[i - 19..=i]).then(|| screens::rs_score(&seen[i - YEAR..=i])).flatten().map(|s| s as f32);
        out.scores.extend(score.map(|s| (at as u32, s)));
        if !entries::liquid(p, i) {
            continue;
        }
        out.liquid.push((at as u32, i as u32));
        if let Some(s) = score.filter(|_| in_shape(p, &seen, i)) {
            out.strong.push((at as u32, i as u32, s));
        }
    }
    out
}

/// One trade of a list: the strong stock's signal and the random one's, by their places.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Draw {
    pub list: u32,
    pub strong: u32,
    pub random: Option<u32>,
}

#[derive(Default)]
pub(super) struct Drawn {
    pub signals: Vec<Signal>,
    pub draws: Vec<Draw>,
    qualified: f64,
    liquid: usize,
}

pub(super) fn draw(scans: Vec<Seen>, market: &Calendar) -> Drawn {
    let n = market.days.len();
    let mut scores: Vec<Vec<f64>> = vec![Vec::new(); n];
    let mut strong: Vec<Vec<(u32, u32)>> = vec![Vec::new(); n];
    let mut liquid: Vec<Vec<(u32, u32)>> = vec![Vec::new(); n];
    scans.iter().flat_map(|s| &s.scores).for_each(|(at, s)| scores[*at as usize].push(*s as f64));
    scores.iter_mut().for_each(|v| v.sort_by(f64::total_cmp));
    let ever = scans.iter().filter(|s| !s.liquid.is_empty()).count();
    for (stock, s) in scans.into_iter().enumerate() {
        s.liquid.into_iter().for_each(|(at, bar)| liquid[at as usize].push((stock as u32, bar)));
        s.strong.into_iter().filter(|(at, _, s)| screens::rate(&scores[*at as usize], *s as f64) >= RATING).for_each(|(at, bar, _)| strong[at as usize].push((stock as u32, bar)));
    }
    let mut found: HashMap<(u32, u8, u32), u32> = HashMap::new();
    let mut signals: Vec<Signal> = Vec::new();
    let mut place = |stock: u32, bar: u32, entry: u8, at: usize| {
        *found.entry((stock, entry, bar)).or_insert_with(|| {
            signals.push(Signal::at(stock, entry, bar, market.days[at]));
            signals.len() as u32 - 1
        })
    };
    let mut draws = Vec::new();
    for list in 0..SEEDS {
        let mut s = (list as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut below = |n: usize| {
            s ^= s >> 12;
            s ^= s << 25;
            s ^= s >> 27;
            (((s.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 32) as usize) * n) >> 32
        };
        // By kind, the session from which a stock may be drawn again.
        let mut free: [HashMap<u32, usize>; 2] = Default::default();
        // The last session's close has no open after it here.
        for at in (WARMUP + list % EVERY..n.saturating_sub(1)).step_by(EVERY) {
            let mut pick = |of: &[(u32, u32)], kind: usize| {
                let open: Vec<(u32, u32)> = of.iter().copied().filter(|x| free[kind].get(&x.0).is_none_or(|t| at >= *t)).collect();
                if open.is_empty() {
                    return None;
                }
                let x = open[below(open.len())];
                free[kind].insert(x.0, at + REST);
                Some(place(x.0, x.1, kind as u8, at))
            };
            let Some(strong) = pick(&strong[at], 0) else { continue };
            draws.push(Draw { list: list as u32, strong, random: pick(&liquid[at], 1) });
        }
    }
    let from = WARMUP.min(n);
    let qualified = strong[from..].iter().map(Vec::len).sum::<usize>() as f64 / (n - from).max(1) as f64;
    Drawn { signals, draws, qualified, liquid: ever }
}

// ------------------------------------------------------------------ the tables

fn risk_of(way: Way) -> f64 {
    match way {
        Way::Mine(m) => m.stop,
        Way::Other(x) => EXITS[x].1.risk(),
    }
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

fn side<'a>(of: impl Iterator<Item = &'a Out>) -> Side {
    side_of(of, SEEDS)
}

/// Averages over trades, `n` told a list of so many.
pub(super) fn side_of<'a>(of: impl Iterator<Item = &'a Out>, lists: usize) -> Side {
    let (mut n, mut won, mut ret, mut over, mut days) = (0usize, 0usize, 0.0, 0.0, 0.0);
    for o in of {
        (n, won) = (n + 1, won + (o.ret > 0.0) as usize);
        (ret, over, days) = (ret + o.ret as f64, over + o.over as f64, days + held(o));
    }
    let each = n.max(1) as f64;
    Side { n: n as f64 / lists as f64, won: share(won, n), ret: ret / each, over: over / each, a_year: if days > 0.0 { over / days * 365.0 } else { 0.0 } }
}

/// One drawn trade that was bought: its list and day, its outcomes every way and the random stock's.
pub(super) type Taken<'a> = (u32, Day, &'a [Out], Option<&'a [Out]>);

fn row(id: &str, k: usize, mine: bool, taken: &[Taken], trades: usize, split: Day) -> Row {
    let of: Vec<&Out> = taken.iter().map(|t| &t.2[k]).collect();
    let n = of.len();
    if n == 0 {
        return Row { id: id.into(), ..Row::default() };
    }
    let avg = |v: &[f64]| (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64);
    let some = |f: &dyn Fn(&Out) -> bool| share(of.iter().filter(|o| f(o)).count(), n);
    let (gains, losses): (Vec<f64>, Vec<f64>) = of.iter().map(|o| o.ret as f64).partition(|r| *r > 0.0);
    let waits: Vec<f64> = of.iter().filter(|o| o.why == Why::Stop).map(|o| o.wait as f64).collect();
    let big: Vec<&&Out> = of.iter().filter(|o| o.last.is_some() && o.best as f64 >= BIG).collect();
    let back: Vec<f64> = big.iter().filter_map(|o| Some((1.0 - o.last? as f64 / o.best as f64) * 100.0)).collect();
    let after = |why: Why| {
        let v: Vec<bool> = of.iter().filter(|o| o.why == why).filter_map(|o| o.later).collect();
        (!v.is_empty()).then(|| share(v.iter().filter(|m| **m).count(), v.len()))
    };
    // By list, in the order bought: the sum, the count, the losing run going on and the longest.
    let mut lists: Vec<(f64, usize, usize, usize)> = vec![(0.0, 0, 0, 0); SEEDS];
    for t in taken {
        let (sum, n, run, most) = &mut lists[t.0 as usize];
        let r = t.2[k].ret as f64;
        *run = if r > 0.0 { 0 } else { *run + 1 };
        (*sum, *n, *most) = (*sum + r, *n + 1, (*most).max(*run));
    }
    lists.retain(|l| l.1 > 0);
    let means: Vec<f64> = lists.iter().map(|l| l.0 / l.1 as f64).collect();
    let runs: Vec<f64> = lists.iter().map(|l| l.3 as f64).collect();
    Row {
        id: id.into(),
        trades,
        all: side(of.iter().copied()),
        before: side(taken.iter().filter(|t| t.1 < split).map(|t| &t.2[k])),
        after: side(taken.iter().filter(|t| t.1 >= split).map(|t| &t.2[k])),
        random: side(taken.iter().filter_map(|t| Some(&t.3?[k]))),
        gain: avg(&gains),
        loss: avg(&losses),
        median: median(of.iter().map(|o| o.ret as f64).collect()),
        worst: of.iter().map(|o| o.ret as f64).fold(f64::INFINITY, f64::min),
        lists: [at(&means, 0.05), at(&means, 0.95)],
        days: mean(of.iter().map(|o| o.days as f64)),
        cost: mean(of.iter().map(|o| o.cost as f64)),
        stopped: some(&|o| o.why == Why::Stop),
        wait: (!waits.is_empty()).then(|| median(waits)),
        soon: some(&|o| o.why == Why::Stop && o.wait < 5),
        hit40: some(&|o| o.best as f64 >= TARGETS[0] - 1e-4),
        hit50: some(&|o| o.best as f64 >= TARGETS[1] - 1e-4),
        losing: [median(runs.clone()), runs.iter().copied().fold(0.0, f64::max)],
        big: share(big.len(), n),
        best: avg(&big.iter().map(|o| o.best as f64).collect::<Vec<_>>()),
        kept: avg(&big.iter().map(|o| o.ret as f64).collect::<Vec<_>>()),
        back: avg(&back).map(|a| [median(back), a]),
        round: share(big.iter().filter(|o| o.ret < 0.0).count(), n),
        missed: after(Why::Stop),
        early: mine.then(|| some(&|o| o.why == Why::Early)),
        too_early: after(Why::Early),
        both: some(&|o| o.both > 0),
        open: some(&|o| o.why == Why::Held),
        ..Row::default()
    }
}

/// The place of his plan with the same stop, for a variation.
fn plan_of(ways: &[(String, Way)], k: usize) -> Option<usize> {
    match ways[k].1 {
        Way::Mine(m) if m.from != From::Buy => ways.iter().position(|w| w.1 == Way::Mine(Mine { from: From::Buy, ..m })),
        _ => None,
    }
}

pub(super) fn rows(ways: &[(String, Way)], taken: &[Taken], trades: usize, split: Day) -> Vec<Row> {
    let mut out: Vec<Row> = ways.iter().enumerate().map(|(k, (id, w))| row(id, k, matches!(w, Way::Mine(_)), taken, trades, split)).collect();
    let two = ways.iter().position(|w| w.0 == "avg200").unwrap_or(0);
    let year = |o: &Out| [o.over as f64, held(o)];
    let mut tests = Vec::new();
    // Every test of the study, in the order they are handed back below.
    for k in 0..ways.len() {
        let block = |b: usize| block_of(taken.iter().map(|t| t.2[k].days.max(t.2[b].days) as f64));
        let mut test = |b: usize, other: &dyn Fn(&Taken) -> Option<[f64; 2]>| {
            let cases: Vec<Case> = taken.iter().filter_map(|t| other(t).map(|o| (t.1, [year(&t.2[k])[0], year(&t.2[k])[1], o[0], o[1]]))).collect();
            tests.push(judge(&cases, block(b), 365.0));
        };
        test(k, &|_| Some([0.0; 2]));
        test(k, &|t| Some(year(&t.3?[k])));
        if k != two {
            test(two, &|t| Some(year(&t.2[two])));
        }
        if let Some(plan) = plan_of(ways, k) {
            test(plan, &|t| Some(year(&t.2[plan])));
        }
        if k < STOPS.len() {
            let close = k + STOPS.len();
            tests.push(judge(&taken.iter().map(|t| (t.1, [t.2[k].over as f64, 1.0, t.2[close].over as f64, 1.0])).collect::<Vec<Case>>(), block(close), 1.0));
        }
    }
    let mut said = settle(tests).into_iter();
    for (k, r) in out.iter_mut().enumerate() {
        r.nifty = said.next().unwrap_or_default();
        r.against_random = said.next().unwrap_or_default();
        r.against200 = if k == two { None } else { said.next() };
        r.against_plan = plan_of(ways, k).and_then(|_| said.next());
        r.against_close = if k < STOPS.len() { said.next() } else { None };
    }
    out
}

// ------------------------------------------------------------------ the run

/// A signal followed every way; for the account, a strong stock's fills by [`traded_ways`].
struct Followed {
    key: (u32, u32, u8),
    day: Day,
    outs: Vec<Out>,
    scripts: Vec<Script>,
    torn: Option<(Day, f64)>,
}

/// The rows the accounts trade: his four stops, and the four exits he compares them with.
fn traded_ways(ways: &[(String, Way)]) -> Vec<usize> {
    (0..HIS).chain(ways.len() - 4..ways.len()).collect()
}

pub fn run(src: &dyn DataSource, cfg: &RunConfig, cancel: &AtomicBool, progress: &dyn Fn(Progress)) -> Result<RunResult, RunError> {
    let tell = |phase: &str, done: usize, total: usize| progress(Progress { phase: phase.into(), done, total, ..Progress::default() });
    let (stocks, left) = everyone(src, cancel, &tell)?;
    let market = stocks.market.clone();
    let days = &market.days;
    let sessions = days.len();
    let n = stocks.names.len();
    let scans = each(n, cancel, &|d| tell("draws", d, n), |i| {
        let bars = (stocks.bars)(i);
        scan(&Path::new(&bars, &market), &market)
    })?;
    let Drawn { mut signals, draws, qualified, liquid } = draw(scans, &market);
    // The passes want them by stock; the draws know them by place.
    let key = |s: &Signal| (s.stock, s.bar, s.entry);
    let keys: Vec<(u32, u32, u8)> = signals.iter().map(key).collect();
    signals.sort_by_key(key);
    let look = Look::of(stocks, signals, liquid);
    let ways = ways();
    let paid = traded_ways(&ways);
    let followed = look.bought(cancel, "myexits", &tell, |_| true, |p, s, buy| {
        let last = p.bars.len() - 1;
        let sold: Vec<Sold> = ways.iter().map(|w| follow(p, buy, w.1, last)).collect();
        let tears = trade::torn(p.bars);
        let mut outs = sold.iter().map(|t| outcome(p, buy, t, &market, &cfg.charges)).collect::<Option<Vec<Out>>>()?;
        outs.iter_mut().zip(&sold).for_each(|(o, t)| torn_after(p, &tears, t.end, o));
        let gone = look.gone(p);
        let end = sold.iter().map(|t| t.end).max().unwrap_or(buy);
        let torn = torn_in(&tears, s.bar as usize, end).map(|(j, r)| (p.bars[j].day, r));
        let script = |k: usize| {
            let t = &sold[k];
            Script {
                stock: s.stock,
                moves: None,
                risk: risk_of(ways[k].1),
                fills: t.deals.iter().map(|d| (p.at[d.fill.bar] as u32, d.fill.units, d.fill.price)).collect(),
                within: t.deals.iter().map(|d| d.within).collect(),
                gone: (gone && t.left > 0.0).then(|| p.at[t.end] as u32),
            }
        };
        Some(Followed { key: key(s), day: p.bars[buy].day, outs, scripts: if s.entry == 0 { paid.iter().map(|&k| script(k)).collect() } else { Vec::new() }, torn })
    })?;
    let closes = closes_of(&look, cancel, &tell, |s| s.entry == 0)?;
    let by: HashMap<(u32, u32, u8), usize> = followed.iter().enumerate().map(|(i, f)| (f.key, i)).collect();
    let got = |place: u32| by.get(&keys[place as usize]).map(|&i| &followed[i]);
    let every: Vec<(u32, &Followed, Option<&Followed>)> = draws.iter().filter_map(|d| Some((d.list, got(d.strong)?, d.random.and_then(got).filter(|r| r.torn.is_none())))).collect();
    let with_torn: Vec<f64> = (0..ways.len()).map(|k| mean(every.iter().map(|t| t.1.outs[k].ret as f64))).collect();
    let torn_trades: BTreeMap<(u32, u32, u8), (Day, f64)> = every.iter().filter_map(|t| Some((t.1.key, t.1.torn?))).collect();
    let torn = torn_list(&look.stocks.names, torn_trades.iter().map(|(k, (day, part))| (k.0, *day, *part)));
    let mut taken = every;
    taken.retain(|t| t.1.torn.is_none());
    let unbought = draws.iter().filter(|d| got(d.strong).is_none()).map(|d| d.strong).collect::<std::collections::HashSet<_>>().len();
    taken.sort_by_key(|t| (t.0, t.1.day, t.1.key));
    let (split_at, looked) = later_part(days);
    let split = days[split_at];
    let table: Vec<Taken> = taken.iter().map(|t| (t.0, t.1.day, t.1.outs.as_slice(), t.2.map(|r| r.outs.as_slice()))).collect();
    let trades = taken.iter().map(|t| t.1.key).collect::<std::collections::HashSet<_>>().len();
    let mut rows = rows(&ways, &table, trades, split);
    rows.iter_mut().zip(with_torn).for_each(|(r, v)| r.with_torn = v);

    let capital = cfg.plans.capital;
    let indices = indices(src, days, capital, split_at);
    let nifty = |later: bool| indices.iter().find(|i| i.id == "nifty50").and_then(|i| if later { i.later.as_ref() } else { i.whole.as_ref() }).map(|f| f.a_year);
    let mut accounts = Vec::new();
    for (place, &k) in paid.iter().enumerate() {
        tell("myaccount", place + 1, paid.len() + 1);
        let lists: Vec<Vec<Script>> = (0..SEEDS as u32)
            .map(|l| {
                let mut v: Vec<Script> = taken.iter().filter(|t| t.0 == l).map(|t| t.1.scripts[place].clone()).collect();
                v.sort_by_key(|s| (s.fills[0].0, s.stock));
                v
            })
            .collect();
        let stop = risk_of(ways[k].1);
        let lost: Vec<f64> = table.iter().map(|t| &t.2[k]).filter(|o| o.why == Why::Stop).map(|o| o.ret as f64).collect();
        for risk in RISKS {
            if cancel.load(Ordering::Relaxed) {
                return Err(RunError::Cancelled);
            }
            let over = |from: usize, index: Option<f64>| lists_of(&lists, &closes, days, from, Rules { capital, risk, idle: 0.0 }, index, &cfg.charges);
            let size = (risk / stop * 100.0).min(account::MOST);
            accounts.push(Account {
                id: ways[k].0.clone(),
                risk,
                size,
                taken: size * stop / 100.0,
                lost: (!lost.is_empty()).then(|| -mean(lost.iter().copied()) * size / 100.0),
                capped: risk / stop * 100.0 > account::MOST,
                whole: over(WARMUP, nifty(false)),
                later: over(split_at, nifty(true)),
            });
        }
    }
    tell("done", 1, 1);
    let result = MineResult {
        from: day_str(days[0]),
        to: day_str(days[sessions - 1]),
        split: day_str(split),
        looked,
        sessions,
        stocks: n,
        gone: left,
        liquid,
        qualified,
        lists: SEEDS,
        drawn: draws.len() as f64 / SEEDS as f64,
        unbought,
        left_out: torn_trades.len(),
        torn,
        capital,
        rows,
        accounts,
        indices,
    };
    Ok(RunResult {
        mode: crate::config::Mode::ExitPlan,
        setup: "my-exit-plan".into(),
        setup_name: "My exit plan".into(),
        from: Some(result.from.clone()),
        to: Some(result.to.clone()),
        days: sessions,
        data: DataUsed { prep: crate::prepare::PrepCounts { stocks: n, ..Default::default() }, ..DataUsed::default() },
        exit_plan: Some(result),
        ..RunResult::default()
    })
}

/// The session the later part begins on: the first the swing plans had been read on, where there is enough either side
/// of it, and whether it is that; else as theirs.
pub(super) fn later_part(days: &[Day]) -> (usize, bool) {
    let sessions = days.len();
    let marked = days.partition_point(|d| *d < crate::data::parse_day(LOOKED).unwrap_or(0));
    let looked = marked > WARMUP + 126 && marked + 126 < sessions;
    (if looked { marked } else { WARMUP + ((sessions - WARMUP) as f64 * LEARN) as usize }, looked)
}

/// Every list as an account of its own over a span.
fn lists_of(lists: &[Vec<Script>], closes: &Closes, days: &[Day], from: usize, rules: Rules, index: Option<f64>, model: &ChargesModel) -> Lists {
    told(lists.iter().map(|l| account::run(l, closes, days, from, days.len() - 1, rules, Order::Strongest, model)).collect(), days, from, rules, index)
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
