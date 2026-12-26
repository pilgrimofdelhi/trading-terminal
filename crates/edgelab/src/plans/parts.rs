//! Buying in parts: the owner's framework for a larger position behind a tight
//! stop (Edge Lab → Run; docs/edgelab/buying-in-parts.md). The fourth study on
//! the same years, with a family of tests of its own.
//!
//! **Who and when.** The main setup of [`super::setups`], every signal, bought at
//! the next open; and beside it the random days of the same strong stocks.
//!
//! **The plan** ([`MAIN`], named so before any result): 40% of the position at the
//! open; 30% after a close 5% or more over the first price, 30% after one 10% or
//! more over it. One stop for all, decided on the close: 15% under the first
//! price while that part is alone, then 7% under the average price of all that
//! is held; it never moves down. Over it, once higher, the stop 20% under the
//! highest close since the first buy. All out after 24 months.
//!
//! **A part is added** only within [`ADDING`] sessions of the first buy, and only
//! where the stop as it would be with it is under its own price by no more than
//! 15%, and is still the 7% one and not the trailing one. That is asked at the
//! close that decides, with the close for its price, and again of the open it is
//! bought at; a part turned down may come after a later close.
//!
//! **R** is what the whole position risks: its size times the 7%. The size is 1%
//! of the account over the 7%, so that 1 R is 1% of the account in every row, the
//! single buys' too. No stage risks more ([`Walk::risk`]).
//!
//! **Judged** twice against one buy with the 15% stop, trade by trade: in R, and
//! for each rupee in the market a year over NIFTY 50. A larger bet that only wins
//! the first has no edge. One family with the plan against NIFTY 50, against the
//! random days and against one buy with a 7% stop.

use std::collections::HashMap;

use tradoor_screens::{self as screens, Bar};

use super::account::{self, MOST, Order, Rules, Script};
use super::mine::{self, Deal, Lists, Out, Sold, Torn, Why};
use super::setups::{self, RANDOM, TRAIL, week};
use super::trade::{self, CAP, Calendar, Exit, Fill, INITIAL, Kind, Path};
use super::*;
use crate::building::buyable;
use crate::exits::tradable;

/// Changes with what the study works out.
pub const VERSION: u32 = 2;

/// When a part is bought: at the first open; after a close so far over the first price; after a dip that held.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum When {
    Open,
    Up(f64),
    Dip,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    /// What part of the money, and when.
    pub parts: &'static [(f64, When)],
    /// The first part's own stop, and that of all under their average price, percent.
    pub first: f64,
    pub whole: f64,
    /// Half is sold at +50% over the average price.
    pub half: bool,
    /// The trailing stop is 15% once the position has been 100% up.
    pub tighter: bool,
    /// Sold on the 60th session if under +5% then.
    pub idle: bool,
}

const THREE: &[(f64, When)] = &[(0.4, When::Open), (0.3, When::Up(5.0)), (0.3, When::Up(10.0))];
const FOUR: &[(f64, When)] = &[(0.25, When::Open), (0.25, When::Up(4.0)), (0.25, When::Up(8.0)), (0.25, When::Up(12.0))];
const DIP: &[(f64, When)] = &[(0.4, When::Open), (0.3, When::Dip), (0.3, When::Up(10.0))];
pub const MAIN: Plan = Plan { parts: THREE, first: INITIAL, whole: 7.0, half: false, tighter: false, idle: false };

/// One buy with the 15% stop and the 20% trailing one, as Tracking follows; and with a 7% one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    Parts(Plan),
    One(Exit),
}

/// Every row: the plan, what it is held against, and the variations, in the order shown.
pub const WAYS: [(&str, Way); 10] = [
    ("main", Way::Parts(MAIN)),
    ("one15", Way::One(TRAIL)),
    ("one7", Way::One(Exit { stop: 7.0, kind: Kind::Trail(20.0) })),
    ("stop6", Way::Parts(Plan { whole: 6.0, ..MAIN })),
    ("stop8", Way::Parts(Plan { whole: 8.0, ..MAIN })),
    ("four", Way::Parts(Plan { parts: FOUR, ..MAIN })),
    ("dip", Way::Parts(Plan { parts: DIP, ..MAIN })),
    ("half", Way::Parts(Plan { half: true, ..MAIN })),
    ("tighter", Way::Parts(Plan { tighter: true, ..MAIN })),
    ("idle", Way::Parts(Plan { idle: true, ..MAIN })),
];
const ONE15: usize = 1;
const ONE7: usize = 2;
const TRAILS: f64 = 20.0;
const TIGHTER: f64 = 15.0;
const HALF: f64 = 50.0;
/// No part's price is more than this over the stop, percent: his absolute one.
pub const WIDEST: f64 = 15.0;
/// Sessions after the first buy in which a close may ask for a part, and after which one that goes nowhere is sold.
pub const ADDING: usize = 60;
const IDLE: f64 = 5.0;
/// Percent of the account the whole position risks.
pub const RISK: f64 = 1.0;
/// The gains told of, in R.
pub const REACHED: [f64; 3] = [3.0, 5.0, 10.0];
/// The falls a 50% rise is held against, percent.
pub const FALLS: [f64; 3] = [7.0, 8.0, 15.0];
/// Trades in a row looked at for the longest run of losses.
const ROW: usize = 50;
const ORDERS: u32 = setups::ORDERS;

impl Way {
    /// What the whole position risks, percent of its size.
    pub fn stop(&self) -> f64 {
        match self {
            Way::Parts(p) => p.whole,
            Way::One(e) => e.stop,
        }
    }
}

// ------------------------------------------------------------------ one position

/// A position followed to its end.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Walk {
    pub sold: Sold,
    /// Parts bought.
    pub parts: usize,
    /// The most that stood to be lost at the stop after a buy, a part of the plan.
    pub risk: f64,
    /// The bar at whose close it was known that no later part would come: none left, too late, sold, or none that could fit.
    pub over: Option<usize>,
}

/// `plan` begun at `paid` on bar `buy`, read no further than `last`.
pub fn walk(p: &Path, buy: usize, paid: f64, plan: &Plan, last: usize) -> Walk {
    let bars = p.bars;
    let share = plan.parts[0].0;
    let mut t = Sold { deals: vec![Deal { fill: Fill { bar: buy, units: share / paid, price: paid }, limit: false, within: false }], end: buy, ..Sold::default() };
    let (mut units, mut put, mut stop, mut high) = (share / paid, share, paid * (1.0 - plan.first / 100.0), paid);
    let mut out = Walk { parts: 1, risk: share * plan.first / 100.0, ..Walk::default() };
    // Parts still to come, and those the last close asked for.
    let mut left: Vec<(f64, When)> = plan.parts[1..].to_vec();
    let mut due: Vec<(f64, When)> = Vec::new();
    let (mut asked_idle, mut halved, mut doubled, mut away) = (false, false, false, false);
    let mut waiting: Option<Why> = None;
    for j in buy..=last.min(bars.len() - 1) {
        let b = &bars[j];
        let before = if j > 0 { bars[j - 1].close } else { b.open };
        let mut deal = |units: f64, price: f64, limit: bool, within: bool| t.deals.push(Deal { fill: Fill { bar: j, units, price }, limit, within });
        if j > buy {
            if let Some(why) = waiting {
                t.end = j;
                if tradable(b, before) {
                    deal(-units, b.open * (1.0 - p.slip(j)), false, false);
                    (units, t.why) = (0.0, why);
                    break;
                }
                continue;
            }
            if !due.is_empty() && buyable(b, before) {
                let price = b.open * (1.0 + p.slip(j));
                for part in &due {
                    let money = part.0;
                    let Some(with) = fits(plan, (units, put, stop, high), money, price) else { continue };
                    left.retain(|x| x != part);
                    deal(money / price, price, false, false);
                    (units, put, stop) = (units + money / price, put + money, with);
                    out.parts += 1;
                    out.risk = out.risk.max(put - units * stop);
                }
            }
            due.clear();
            let target = put / units * (1.0 + HALF / 100.0);
            if plan.half && !halved && b.volume > 0.0 && b.high >= target {
                // Opened over it: there, as a limit order is.
                let within = b.open < target;
                deal(-units / 2.0, if within { target } else { b.open }, true, within);
                (units, put, halved) = (units / 2.0, put / 2.0, true);
            }
        }
        t.end = j;
        high = high.max(b.close);
        let average = put / units;
        doubled |= b.close >= average * 2.0 - 1e-9;
        let trail = high * (1.0 - if plan.tighter && doubled { TIGHTER } else { TRAILS } / 100.0);
        let held = p.at[j] - p.at[buy];
        let nowhere = plan.idle && !asked_idle && held >= ADDING && b.close < average * (1.0 + IDLE / 100.0);
        asked_idle |= held >= ADDING;
        waiting = if b.close <= stop + 1e-9 {
            Some(Why::Stop)
        } else if held + 1 >= CAP || b.close <= trail + 1e-9 || nowhere {
            Some(Why::Other)
        } else {
            None
        };
        if waiting.is_some() || halved || held > ADDING || !left.iter().any(|x| can_fit(plan, (units, put, stop, high), x.0)) {
            out.over.get_or_insert(j);
            continue;
        }
        // What this close asks for, each part with those before it.
        let near = left.iter().any(|x| x.1 == When::Dip).then(|| from_line(p, j)).flatten();
        let mut with = (units, put, stop, high);
        for part in &left {
            let (money, when) = *part;
            let asked = match when {
                When::Open => true,
                When::Up(pct) => b.close >= paid * (1.0 + pct / 100.0) - 1e-9,
                When::Dip => away && near.is_some_and(|(over, range)| over.abs() <= range / 2.0) && b.close > paid * (1.0 - plan.whole / 100.0),
            };
            let Some(next) = fits(plan, with, money, b.close).filter(|_| asked) else { continue };
            with = (with.0 + money / b.close, with.1 + money, next, high);
            due.push(*part);
        }
        if held == ADDING && due.is_empty() {
            out.over.get_or_insert(j);
        }
        away |= near.is_some_and(|(over, range)| over > range);
    }
    t.left = units;
    out.sold = t;
    out
}

/// The stop with `money` more bought at `price`, if that part may be: under its price by no more than 15%, and still the
/// one under the average and not the trailing one. `held`: units, money put in, the stop and the highest close.
fn fits(plan: &Plan, held: (f64, f64, f64, f64), money: f64, price: f64) -> Option<f64> {
    let (units, put, stop, high) = held;
    let average = (put + money) / (units + money / price);
    let with = stop.max(average * (1.0 - plan.whole / 100.0));
    (price > with && with >= price * (1.0 - WIDEST / 100.0) - 1e-9 && high * (1.0 - TRAILS / 100.0) <= with).then_some(with)
}

/// Whether there is still a price at which a part of `money` could be bought. The stop with it rises with its price until
/// that is 15% over the stop; the trailing stop, which has to be under it, never comes down.
fn can_fit(plan: &Plan, held: (f64, f64, f64, f64), money: f64) -> bool {
    let (units, put, stop, high) = held;
    let widest = 1.0 - WIDEST / 100.0;
    let most = stop.max((put + money) * (1.0 - plan.whole / 100.0) / units - money / units * widest);
    high * (1.0 - TRAILS / 100.0) <= most + 1e-9
}

/// How far the close is over its 20-day average, and the average day's range, percent.
fn from_line(p: &Path, j: usize) -> Option<(f64, f64)> {
    let days: Vec<Bar> = p.bars[(j + 1).checked_sub(20)?..=j].iter().map(|b| Bar { day: b.day, open: b.open, high: b.high, low: b.low, close: b.close, volume: b.volume }).collect();
    Some(((p.bars[j].close / p.average(j, 20)? - 1.0) * 100.0, screens::adr(&days, 20, 0)?))
}

fn follow(p: &Path, buy: usize, paid: f64, way: &Way) -> Walk {
    let last = p.bars.len() - 1;
    match way {
        Way::Parts(plan) => walk(p, buy, paid, plan, last),
        Way::One(exit) => Walk { sold: mine::closes(p, buy, paid, *exit, last), parts: 1, risk: exit.stop / 100.0, over: Some(buy) },
    }
}

/// The first part alone, sold when and at what the whole was.
fn first_part(sold: &Sold) -> Sold {
    let (mut own, mut all) = (0.0, 0.0);
    let mut out = Sold { deals: Vec::new(), ..sold.clone() };
    for (k, d) in sold.deals.iter().enumerate() {
        let units = if d.fill.units > 0.0 { if k == 0 { d.fill.units } else { 0.0 } } else { d.fill.units * own / all };
        (own, all) = (own + units, all + d.fill.units);
        if units != 0.0 {
            out.deals.push(Deal { fill: Fill { units, ..d.fill }, ..*d });
        }
    }
    out.left = if sold.left > 0.0 { own } else { 0.0 };
    out
}

/// Money in the market times the days it was there, for a plan of ₹1; a day at the least.
fn money_days(p: &Path, sold: &Sold) -> f64 {
    let (mut sum, mut put, mut units) = (0.0, 0.0, 0.0);
    let mut since = p.bars[sold.deals[0].fill.bar].day;
    for d in &sold.deals {
        let day = p.bars[d.fill.bar].day;
        sum += put * (day - since) as f64;
        since = day;
        put += if d.fill.units > 0.0 { d.fill.units * d.fill.price } else { put * d.fill.units / units };
        units += d.fill.units;
    }
    if sold.left > 0.0 {
        sum += put * (p.bars[sold.end].day - since) as f64;
    }
    sum.max(sold.deals[0].fill.units * sold.deals[0].fill.price)
}

/// Whether a close came 50% or more over the price paid before one so far under it, by [`FALLS`], within 24 months; and
/// whether it did at all. None where the 24 months are not over among so many `sessions`: a fall is seen sooner than such a
/// rise, and the last buys would tell of falls alone.
pub fn rally(p: &Path, buy: usize, paid: f64, sessions: usize) -> [Option<bool>; FALLS.len() + 1] {
    let mut out = [None; FALLS.len() + 1];
    if p.at[buy] + CAP > sessions {
        return out;
    }
    for j in buy..p.bars.len() {
        if p.at[j] >= p.at[buy] + CAP {
            break;
        }
        let close = p.bars[j].close;
        for (o, fall) in out.iter_mut().zip(FALLS) {
            if o.is_none() && close <= paid * (1.0 - fall / 100.0) + 1e-9 {
                *o = Some(false);
            }
        }
        if close >= paid * (1.0 + HALF / 100.0) - 1e-9 {
            return out.map(|o| o.or(Some(true)));
        }
    }
    // Time over, or the company gone.
    out.map(|o| o.or(Some(false)))
}

// ------------------------------------------------------------------ the answer

/// Averages over trades.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Side {
    pub n: f64,
    pub won: f64,
    pub r: f64,
    /// Percent of the money put in; and over NIFTY 50 for each rupee in the market a year.
    pub ret: f64,
    pub a_year: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: String,
    /// What the whole position risks of itself, and its part of the account, percent.
    pub stop: f64,
    pub size: f64,
    pub trades: usize,
    pub all: Side,
    pub before: Side,
    pub after: Side,
    /// The random days of the same weeks, bought and sold the same way.
    pub random: Side,
    pub gain: Option<f64>,
    pub loss: Option<f64>,
    pub median: f64,
    pub worst: f64,
    /// Percent of trades that got 1, 2, 3 and 4 parts; and how much of the full size was bought on average.
    pub parts: Vec<f64>,
    pub filled: f64,
    /// Percent of trades worth so many R at a close while held, and that ended with it: [`REACHED`].
    pub reached: [f64; 3],
    pub ended: [f64; 3],
    /// What the first part made by itself on the same days, R, and what the later ones added.
    pub first_part: f64,
    pub added: f64,
    /// Of the trades that were added to: percent that ended at a loss, and by the stop.
    pub turned: Option<f64>,
    /// Losing trades in a row among 50 one after the other: the middle such fifty and the worst.
    pub losing: [f64; 2],
    /// Of trades worth 3 R at some close and sold: the part of the best gone at the end, the middle one, percent.
    pub back: Option<f64>,
    /// Percent of trades in which the stock closed 50% over the first price while held, and that made it on the money put in.
    pub half_up: [f64; 2],
    /// The most any trade stood to lose at its stop, R; and what one that got the first part alone did.
    pub risk: f64,
    pub first_risk: f64,
    pub days: f64,
    pub cost: f64,
    pub stopped: f64,
    pub open: f64,
    /// Against one buy with the 15% stop, trade by trade: in R; and for each rupee in the market a year.
    pub by_r: Option<Gap>,
    pub by_money: Option<Gap>,
    /// For each rupee in the market a year: over NIFTY 50, and over the random days.
    pub nifty: Option<Gap>,
    pub against_random: Option<Gap>,
}

/// How often a stock rose 50% first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rally {
    /// `setup` or `random`.
    pub id: String,
    pub trades: usize,
    /// Buys left out as a price tore apart in the 24 months, or in the year before that the setup is read on.
    pub left_out: usize,
    /// Percent of the trades known (the random days': each trade's week counted once for it): before a close 7, 8 and 15% under the price paid, and at any time in 24 months.
    pub share: Vec<f64>,
    pub known: Vec<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    /// Percent of the account a position risks, and its size when full.
    pub risk: f64,
    pub size: f64,
    pub whole: Lists,
    pub later: Lists,
    /// Positions held at a time, on average, and signals passed over of 100, those with a place and no money among them:
    /// the middle order's, over the whole time.
    pub positions: f64,
    pub passed: f64,
    pub short: f64,
    /// Of the money meant for the first buys of the signals taken, and for the later parts asked for, the part bought, percent.
    pub first_bought: f64,
    pub later_bought: Option<f64>,
}

/// The plan and the two single buys, each made as small as the one with the least of something.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Equal {
    /// `fall` or `invested`.
    pub by: String,
    pub level: f64,
    pub accounts: Vec<Account>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartsResult {
    pub from: String,
    pub to: String,
    pub split: String,
    pub looked: bool,
    pub sessions: usize,
    pub stocks: usize,
    pub gone: usize,
    pub liquid: usize,
    pub signals: usize,
    /// Different stocks bought on a signal; the random days bought.
    pub bought: usize,
    pub random_days: usize,
    pub left_out: usize,
    pub torn: Vec<Torn>,
    pub capital: f64,
    pub orders: u32,
    pub tests: usize,
    pub rows: Vec<Row>,
    /// The plan against one buy with a 7% stop: in R, and for each rupee in the market a year.
    pub by_r7: Gap,
    pub by_money7: Gap,
    pub rallies: Vec<Rally>,
    /// Each plan as it is: begun only if all of it fits, the later parts' money kept for them. The equal ones too.
    pub accounts: Vec<Account>,
    pub equal: Vec<Equal>,
    /// No money kept: each buy as far as the cash goes.
    pub loose: Vec<Account>,
    pub indices: Vec<IndexRow>,
}

// ------------------------------------------------------------------ the run

/// What one way made of one buy, in R where it says so.
#[derive(Clone, Copy, Debug, Default)]
struct Made {
    r: f32,
    over: f32,
    /// Percent of the money put in.
    ret: f32,
    money: f32,
    best: f32,
    first: f32,
    risk: f32,
    filled: f32,
    days: f32,
    cost: f32,
    /// The stock closed 50% over the first price while held.
    rose: bool,
    parts: u8,
    why: Why,
}

struct Followed {
    stock: u32,
    random: bool,
    day: Day,
    made: Vec<Made>,
    scripts: Vec<Script>,
    rally: [Option<bool>; FALLS.len() + 1],
    /// A price tore apart where the rally is read.
    rally_torn: bool,
    torn: Option<(Day, f64)>,
}

fn made(p: &Path, buy: usize, way: &Way, w: &Walk, market: &Calendar, model: &ChargesModel) -> Option<Made> {
    let o: Out = mine::outcome(p, buy, &w.sold, market, model)?;
    let stop = way.stop();
    let first = if w.parts > 1 { mine::outcome(p, buy, &first_part(&w.sold), market, model)?.ret as f64 } else { o.ret as f64 };
    // The best close while held, as the whole was worth then; charges left out.
    let (mut cash, mut units, mut best, mut put, mut next) = (0.0, 0.0, 0.0f64, 0.0, 0);
    for j in buy..=w.sold.end {
        while let Some(d) = w.sold.deals.get(next).filter(|d| d.fill.bar == j) {
            (cash, units, next) = (cash - d.fill.units * d.fill.price, units + d.fill.units, next + 1);
            put += (d.fill.units * d.fill.price).max(0.0);
        }
        best = best.max(cash + units * p.bars[j].close);
    }
    Some(Made {
        r: (o.ret as f64 / stop) as f32,
        over: o.over,
        ret: (o.ret as f64 / put) as f32,
        money: money_days(p, &w.sold) as f32,
        best: (best * 100.0 / stop) as f32,
        first: (first / stop) as f32,
        risk: (w.risk * 100.0 / stop) as f32,
        filled: (put * 100.0) as f32,
        days: o.days,
        cost: o.cost,
        // Sold at the open of its last day: that day's close was no longer held.
        rose: p.bars[buy..w.sold.end + usize::from(w.sold.left > 0.0)].iter().any(|b| b.close >= w.sold.deals[0].fill.price * (1.0 + HALF / 100.0) - 1e-9),
        parts: w.parts as u8,
        why: o.why,
    })
}

fn side<'a>(of: impl Iterator<Item = &'a Made>) -> Side {
    let (mut n, mut v) = (0.0, [0.0; 5]);
    for m in of {
        n += 1.0;
        [(m.r > 0.0) as u8 as f64, m.r as f64, m.ret as f64, m.over as f64, m.money as f64].iter().zip(&mut v).for_each(|(a, b)| *b += a);
    }
    let avg = |i: usize| if n > 0.0 { v[i] / n } else { 0.0 };
    Side { n, won: avg(0) * 100.0, r: avg(1), ret: avg(2), a_year: if v[4] > 0.0 { v[3] / v[4] * 365.0 } else { 0.0 } }
}

/// The random days of each week by way: the sums of [won, R, percent, over, money] and how many.
type Pools = HashMap<i64, Vec<([f64; 5], f64)>>;

fn pools(all: &[Followed]) -> Pools {
    let mut out: Pools = HashMap::new();
    for f in all.iter().filter(|f| f.random && f.torn.is_none()) {
        let pool = out.entry(week(f.day)).or_insert_with(|| vec![([0.0; 5], 0.0); WAYS.len()]);
        for (m, p) in f.made.iter().zip(pool) {
            [(m.r > 0.0) as u8 as f64, m.r as f64, m.ret as f64, m.over as f64, m.money as f64].iter().zip(&mut p.0).for_each(|(a, b)| *b += a);
            p.1 += 1.0;
        }
    }
    out
}

/// The longest run of losses in each fifty trades one after the other: the middle and the worst. The last group is the
/// last fifty, some of them in the one before too, so every group has as many; under fifty in all they are one group.
pub(super) fn losing(results: &[f64]) -> [f64; 2] {
    let n = results.len();
    let runs: Vec<f64> = (0..n.div_ceil(ROW))
        .map(|k| {
            let from = (k * ROW).min(n.saturating_sub(ROW));
            let c = &results[from..(from + ROW).min(n)];
            let (mut now, mut most) = (0, 0);
            for r in c {
                now = if *r > 0.0 { 0 } else { now + 1 };
                most = most.max(now);
            }
            most as f64
        })
        .collect();
    if runs.is_empty() { [0.0; 2] } else { [median(runs.clone()), runs.into_iter().fold(0.0, f64::max)] }
}

fn row(k: usize, of: &[&Followed], pools: &Pools, split: Day) -> Row {
    let (id, way) = &WAYS[k];
    let n = of.len();
    let mut row = Row { id: id.to_string(), stop: way.stop(), size: (RISK / way.stop() * 100.0).min(MOST), trades: n, ..Row::default() };
    if n == 0 {
        return row;
    }
    let trades: Vec<&Made> = of.iter().map(|f| &f.made[k]).collect();
    let some = |f: &dyn Fn(&Made) -> bool| share(trades.iter().filter(|m| f(m)).count(), n);
    let avg = |f: &dyn Fn(&Made) -> f32| mean(trades.iter().map(|m| f(m) as f64));
    let of_some = |v: Vec<f64>, f: &dyn Fn(Vec<f64>) -> f64| (!v.is_empty()).then(|| f(v));
    let average = |v: Vec<f64>| mean(v.into_iter());
    (row.gain, row.loss) = {
        let (g, l): (Vec<f64>, Vec<f64>) = trades.iter().map(|m| m.r as f64).partition(|r| *r > 0.0);
        (of_some(g, &average), of_some(l, &average))
    };
    row.all = side(trades.iter().copied());
    row.before = side(of.iter().filter(|f| f.day < split).map(|f| &f.made[k]));
    row.after = side(of.iter().filter(|f| f.day >= split).map(|f| &f.made[k]));
    let mut sums = ([0.0; 5], 0.0);
    for (s, m) in of.iter().filter_map(|f| pools.get(&week(f.day))).map(|p| p[k]).filter(|p| p.1 > 0.0) {
        sums.0.iter_mut().zip(s).for_each(|(a, b)| *a += b / m);
        sums.1 += 1.0;
    }
    let (s, w) = (sums.0, f64::max(sums.1, 1.0));
    row.random = Side { n: sums.1, won: s[0] / w * 100.0, r: s[1] / w, ret: s[2] / w, a_year: if s[4] > 0.0 { s[3] / s[4] * 365.0 } else { 0.0 } };
    row.median = median(trades.iter().map(|m| m.r as f64).collect());
    row.worst = trades.iter().map(|m| m.r as f64).fold(f64::INFINITY, f64::min);
    row.parts = (1..=4).map(|x| some(&|m| m.parts == x)).collect();
    row.filled = avg(&|m| m.filled);
    row.reached = REACHED.map(|r| some(&|m| m.best as f64 >= r - 1e-4));
    row.ended = REACHED.map(|r| some(&|m| m.r as f64 >= r - 1e-4));
    (row.first_part, row.added) = (avg(&|m| m.first), avg(&|m| m.r - m.first));
    let added: Vec<&&Made> = trades.iter().filter(|m| m.parts > 1 && m.why != Why::Held).collect();
    row.turned = (!added.is_empty()).then(|| share(added.iter().filter(|m| m.r <= 0.0 && m.why == Why::Stop).count(), added.len()));
    row.losing = losing(&trades.iter().map(|m| m.r as f64).collect::<Vec<_>>());
    row.half_up = [some(&|m| m.rose), some(&|m| m.ret as f64 >= HALF - 1e-4)];
    row.first_risk = match way {
        Way::Parts(p) => p.parts[0].0 * p.first / p.whole,
        Way::One(_) => 1.0,
    };
    let back: Vec<f64> = trades.iter().filter(|m| m.best as f64 >= REACHED[0] && m.why != Why::Held).map(|m| (1.0 - m.r as f64 / m.best as f64) * 100.0).collect();
    row.back = of_some(back, &median);
    row.risk = trades.iter().map(|m| m.risk as f64).fold(0.0, f64::max);
    (row.days, row.cost) = (avg(&|m| m.days), avg(&|m| m.cost));
    (row.stopped, row.open) = (some(&|m| m.why == Why::Stop), some(&|m| m.why == Why::Held));
    row
}

/// Every row with the family's verdicts, the plan against one buy with a 7% stop, and how many tests that was.
fn rows(of: &[&Followed], pools: &Pools, split: Day) -> (Vec<Row>, [Gap; 2], usize) {
    let mut out: Vec<Row> = (0..WAYS.len()).map(|k| row(k, of, pools, split)).collect();
    let mut tests: Vec<Judged> = Vec::new();
    let mut pair = |a: usize, b: usize| {
        let block = block_of(of.iter().map(|f| f.made[a].days.max(f.made[b].days) as f64));
        let by = |f: &dyn Fn(&Made) -> [f64; 2]| of.iter().map(|x| (x.day, [f(&x.made[a]), f(&x.made[b])])).map(|(d, [a, b])| (d, [a[0], a[1], b[0], b[1]])).collect::<Vec<Case>>();
        tests.push(judge(&by(&|m| [m.r as f64, 1.0]), block, 1.0));
        tests.push(judge(&by(&|m| [m.over as f64, m.money as f64]), block, 365.0));
    };
    (0..WAYS.len()).filter(|k| *k != ONE15).for_each(|k| pair(k, ONE15));
    pair(0, ONE7);
    for k in [0, ONE15, ONE7] {
        let block = block_of(of.iter().map(|f| f.made[k].days as f64));
        tests.push(judge(&of.iter().map(|f| (f.day, [f.made[k].over as f64, f.made[k].money as f64, 0.0, 0.0])).collect::<Vec<Case>>(), block, 365.0));
        let beside = of.iter().filter_map(|f| pools.get(&week(f.day)).map(|p| p[k]).filter(|p| p.1 > 0.0).map(|(s, n)| (f.day, [f.made[k].over as f64, f.made[k].money as f64, s[3] / n, s[4] / n]))).collect::<Vec<Case>>();
        tests.push(judge(&beside, block, 365.0));
    }
    let n = tests.len();
    let mut said = super::settle(tests).into_iter();
    let mut next = || said.next().unwrap_or_default();
    for r in out.iter_mut().enumerate().filter(|(k, _)| *k != ONE15).map(|x| x.1) {
        (r.by_r, r.by_money) = (Some(next()), Some(next()));
    }
    let seven = [next(), next()];
    for k in [0, ONE15, ONE7] {
        (out[k].nifty, out[k].against_random) = (Some(next()), Some(next()));
    }
    (out, seven, n)
}

/// Whether a price tore apart where the setup at bar `seen` and the 24 months after the buy are read, sold by then or not.
pub(super) fn torn_in_rally(p: &Path, torn: &[(usize, f64)], seen: usize, buy: usize) -> bool {
    mine::torn_in(torn, seen, p.at.partition_point(|at| *at < p.at[buy] + CAP) - 1).is_some()
}

/// Of so many buys (their days, and whether each rose), how many did, percent; `beside` them the random days: each buy's
/// week counted once for it, as every row's are.
pub(super) fn rose(buys: &[(Day, bool)], beside: Option<&[(Day, bool)]>) -> f64 {
    let one = |rose: bool| rose as u8 as f64;
    let each: Vec<f64> = match beside {
        None => buys.iter().map(|b| one(b.1)).collect(),
        Some(random) => {
            let mut weeks: HashMap<i64, (f64, f64)> = HashMap::new();
            for (day, rose) in random {
                let w = weeks.entry(week(*day)).or_default();
                *w = (w.0 + one(*rose), w.1 + 1.0);
            }
            buys.iter().filter_map(|b| weeks.get(&week(b.0)).map(|w| w.0 / w.1)).collect()
        }
    };
    if each.is_empty() { 0.0 } else { mean(each.into_iter()) * 100.0 }
}

fn rallies(all: &[Followed]) -> Vec<Rally> {
    let clean = |random: bool| all.iter().filter(move |f| f.random == random && !f.rally_torn);
    let known = |random: bool, k: usize| clean(random).filter_map(|f| Some((f.day, f.rally[k]?))).collect::<Vec<(Day, bool)>>();
    [("setup", false), ("random", true)]
        .map(|(id, random)| {
            let (known, share) = (0..=FALLS.len())
                .map(|k| {
                    let (buys, beside) = (known(false, k), known(true, k));
                    if random { (beside.len(), rose(&buys, Some(&beside))) } else { (buys.len(), rose(&buys, None)) }
                })
                .unzip();
            let left_out = all.iter().filter(|f| f.random == random && f.rally_torn && f.rally[0].is_some()).count();
            Rally { id: id.into(), trades: clean(random).count(), left_out, share, known }
        })
        .into()
}

/// What the accounts are worked out from.
struct Desk<'a> {
    scripts: Vec<Vec<Script>>,
    closes: Closes,
    days: &'a [Day],
    split: usize,
    capital: f64,
    nifty: [Option<f64>; 2],
    model: &'a ChargesModel,
}

impl Desk<'_> {
    fn runs(&self, k: usize, rules: Rules, from: usize) -> Vec<account::Run> {
        (1..=ORDERS as u64).map(|o| account::run(&self.scripts[k], &self.closes, self.days, from, self.days.len() - 1, rules, Order::Random(o.wrapping_mul(0x9e37_79b9_7f4a_7c15)), self.model)).collect()
    }

    fn account(&self, k: usize, risk: f64, full: bool) -> Account {
        let (id, way) = &WAYS[k];
        let rules = Rules { capital: self.capital, risk, full };
        let part = |x: [f64; 2]| (x[0] > 0.0).then(|| x[1] / x[0] * 100.0);
        let told = |from: usize, index: Option<f64>| {
            let runs = self.runs(k, rules, from);
            let middle = |f: &dyn Fn(&account::Run) -> Option<f64>| {
                let of: Vec<f64> = runs.iter().filter_map(f).collect();
                (!of.is_empty()).then(|| median(of))
            };
            let signals = |r: &account::Run, n: usize| Some(share(n, r.passed + r.taken));
            let told = [middle(&|r| Some(r.positions)), middle(&|r| signals(r, r.passed)), middle(&|r| signals(r, r.short)), middle(&|r| part(r.first)), middle(&|r| part(r.later))];
            (mine::told(runs, self.days, from, rules, index), told)
        };
        let (whole, [positions, passed, short, first, later_bought]) = told(WARMUP, self.nifty[0]);
        let or = |v: Option<f64>| v.unwrap_or_default();
        Account {
            id: id.to_string(),
            risk,
            size: (risk / way.stop() * 100.0).min(MOST),
            later: told(self.split, self.nifty[1]).0,
            whole,
            positions: or(positions),
            passed: or(passed),
            short: or(short),
            first_bought: or(first),
            later_bought,
        }
    }

    /// The plan and the single buys, each at the risk that brings it down to the least worst fall, or money invested, of the three.
    fn equal(&self, by: &str, at: &[Account]) -> Equal {
        let of = |l: &Lists| if by == "fall" { l.fall[1] } else { l.invested };
        let level = [0, ONE15, ONE7].map(|k| of(&at[k].whole)).into_iter().fold(f64::INFINITY, f64::min);
        let accounts = [0, ONE15, ONE7]
            .map(|k| {
                if of(&at[k].whole) <= level * 1.001 {
                    return at[k].clone();
                }
                let (mut low, mut high) = (0.0, RISK);
                for _ in 0..7 {
                    let risk = (low + high) / 2.0;
                    let rules = Rules { capital: self.capital, risk, full: true };
                    if of(&mine::told(self.runs(k, rules, WARMUP), self.days, WARMUP, rules, None)) > level { high = risk } else { low = risk }
                }
                // The last risk found at or under the level; if none was, the smallest tried.
                self.account(k, if low > 0.0 { low } else { high }, true)
            })
            .into();
        Equal { by: by.into(), level, accounts }
    }
}

pub fn run(src: &dyn DataSource, cfg: &RunConfig, cancel: &AtomicBool, progress: &dyn Fn(Progress)) -> Result<RunResult, RunError> {
    let tell = |phase: &str, done: usize, total: usize| progress(Progress { phase: phase.into(), done, total, ..Progress::default() });
    let (stocks, left) = everyone(src, cancel, &tell)?;
    let market = stocks.market.clone();
    let days = &market.days;
    let sessions = days.len();
    let n = stocks.names.len();
    let scans = each(n, cancel, &|d| tell("setups", d, n), |i| {
        let bars = (stocks.bars)(i);
        setups::scan(&Path::new(&bars, &market), &market)
    })?;
    let (mut signals, _, liquid) = setups::settle(scans, &stocks.names, &market);
    signals.retain(|s| s.entry == 0 || s.entry == RANDOM);
    let seen = signals.iter().filter(|s| s.entry == 0).count();
    let look = Look::of(stocks, signals);
    let followed = look.bought(cancel, "parts", &tell, |_| true, |p, s, buy| {
        let paid = p.bars[buy].open * (1.0 + p.slip(buy));
        let gone = look.gone(p);
        let walks: Vec<Walk> = WAYS.iter().map(|(_, way)| follow(p, buy, paid, way)).collect();
        let end = walks.iter().map(|w| w.sold.end).max().unwrap_or(buy);
        let made = walks.iter().zip(&WAYS).map(|(w, (_, way))| made(p, buy, way, w, &market, &cfg.charges)).collect::<Option<Vec<Made>>>()?;
        let script = |(w, (_, way)): (&Walk, &(&str, Way))| Script {
            stock: s.stock,
            risk: way.stop(),
            fills: w.sold.deals.iter().map(|d| (p.at[d.fill.bar] as u32, d.fill.units, d.fill.price)).collect(),
            within: w.sold.deals.iter().map(|d| d.within).collect(),
            gone: (gone && w.sold.left > 0.0).then(|| p.at[w.sold.end] as u32),
            over: w.over.map(|j| p.at[j] as u32),
        };
        let torn = trade::torn(p.bars);
        Some(Followed {
            stock: s.stock,
            random: s.entry == RANDOM,
            day: p.bars[buy].day,
            made,
            scripts: if s.entry == 0 { walks.iter().zip(&WAYS).map(script).collect() } else { Vec::new() },
            rally: rally(p, buy, paid, sessions),
            rally_torn: torn_in_rally(p, &torn, s.bar as usize, buy),
            torn: mine::torn_in(&torn, s.bar as usize, end).map(|(j, r)| (p.bars[j].day, r)),
        })
    })?;
    let (split_at, looked) = mine::later_part(days);
    let mut kept: Vec<&Followed> = followed.iter().filter(|f| !f.random && f.torn.is_none()).collect();
    kept.sort_by_key(|f| (f.day, f.stock));
    let (rows, [by_r7, by_money7], tests) = rows(&kept, &pools(&followed), days[split_at]);
    let torn: Vec<(u32, Day, f64)> = followed.iter().filter(|f| !f.random).filter_map(|f| f.torn.map(|(d, r)| (f.stock, d, r))).collect();

    let closes = closes_of(&look, cancel, &tell, |s| s.entry == 0)?;
    let capital = cfg.plans.capital;
    let indices = indices(src, days, capital, split_at);
    let fifty = indices.iter().find(|i| i.id == "nifty50");
    let desk = Desk {
        scripts: (0..WAYS.len()).map(|k| kept.iter().map(|f| f.scripts[k].clone()).collect()).collect(),
        closes,
        days,
        split: split_at,
        capital,
        nifty: [fifty.and_then(|i| i.whole.as_ref()).map(|f| f.a_year), fifty.and_then(|i| i.later.as_ref()).map(|f| f.a_year)],
        model: &cfg.charges,
    };
    let steps = WAYS.len() * 2 + 2;
    let go_on = |k: usize| {
        tell("myaccount", k, steps);
        if cancel.load(Ordering::Relaxed) { Err(RunError::Cancelled) } else { Ok(()) }
    };
    let (mut accounts, mut loose) = (Vec::new(), Vec::new());
    for k in 0..WAYS.len() {
        go_on(k * 2)?;
        accounts.push(desk.account(k, RISK, true));
        go_on(k * 2 + 1)?;
        loose.push(desk.account(k, RISK, false));
    }
    let mut equal = Vec::new();
    for (k, by) in ["fall", "invested"].iter().enumerate() {
        go_on(WAYS.len() * 2 + k)?;
        equal.push(desk.equal(by, &accounts));
    }
    tell("done", 1, 1);
    let result = PartsResult {
        from: day_str(days[0]),
        to: day_str(days[sessions - 1]),
        split: day_str(days[split_at]),
        looked,
        sessions,
        stocks: n,
        gone: left,
        liquid,
        signals: seen,
        bought: kept.iter().map(|f| f.stock).collect::<std::collections::HashSet<_>>().len(),
        random_days: followed.iter().filter(|f| f.random && f.torn.is_none()).count(),
        left_out: torn.len(),
        torn: mine::torn_list(&look.stocks.names, torn.into_iter()),
        capital,
        orders: ORDERS,
        tests,
        rows,
        by_r7,
        by_money7,
        rallies: rallies(&followed),
        accounts,
        equal,
        loose,
        indices,
    };
    Ok(RunResult {
        mode: crate::config::Mode::Parts,
        setup: "buying-in-parts".into(),
        setup_name: "Buying in parts".into(),
        from: Some(result.from.clone()),
        to: Some(result.to.clone()),
        days: sessions,
        data: DataUsed { stocks: n },
        parts: Some(result),
        ..RunResult::default()
    })
}
