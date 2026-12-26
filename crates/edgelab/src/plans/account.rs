//! One plan traded as one account: ₹10 lakh, a set part of it risked on each
//! position, ten at most, and more signals on a day than places for them.
//!
//! A position's money is what loses the risked part if its first exit is hit
//! ([`super::trade::Exit::risk`]), at most a fifth of the account, and no more
//! than the cash there is. Its buys and sales are its trade's own fills, scaled:
//! they are of the stock alone, whatever else the account holds. A day's signals
//! are taken in an order by chance, one position a stock, and so are later parts when
//! cash is short. An account may keep the money of a plan's later parts aside
//! ([`Rules::full`]): then a plan is begun only if all of it fits, and nothing is cut. What a stock that stopped trading last
//! closed at is what it is sold for, the day after its last. Shares are counted
//! in fractions.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use tradoor_engine::charges::{ChargesModel, OrderFill};

use crate::data::{Day, day_str};
use crate::momentum;

pub const POSITIONS: usize = 10;
/// The most of the account in one position, percent.
pub const MOST: f64 = 20.0;

/// One trade as an account can take it: by the market's sessions, for a plan of ₹1.
#[derive(Clone, Debug)]
pub struct Script {
    pub stock: u32,
    /// How far under the price paid the first exit is, percent.
    pub risk: f64,
    /// (session, units bought or under 0 sold, price), at that session's open.
    pub fills: Vec<(u32, f64, f64)>,
    /// By fill: made during the day, not at its open. Its money is there the next day. Empty: all at the open.
    pub within: Vec<bool>,
    /// The session after which a stock that stopped trading is written out at its last close.
    pub gone: Option<u32>,
    /// The session at whose close no later part can come any more, as was known that day. None: not in what was read.
    pub over: Option<u32>,
}

/// Each stock's closes by session, the last one standing where it did not trade; from its first session there.
pub type Closes = BTreeMap<u32, (u32, Vec<f32>)>;

/// How a day's signals are ordered.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    /// By chance, from a seed.
    Random(u64),
    /// As the list has them.
    Given,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    pub capital: f64,
    /// Percent of the account risked a position.
    pub risk: f64,
    /// A plan is begun only if its whole size fits in the cash, and the money of the parts to come is kept for them
    /// until they are bought or can come no more. Else as far as the cash goes, first come first served.
    pub full: bool,
}

/// Cash wanted for ₹1 of shares, the charges with it.
const WITH_CHARGES: f64 = 1.005;

/// What an account holds of one stock.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Lot {
    /// ₹ of its plan, shares held, and what they cost.
    pub plan: f64,
    pub units: f64,
    pub cost: f64,
    pub got: f64,
    /// The script's own units still held, for a plan of ₹1.
    pub whole: f64,
}

impl Lot {
    /// A fill's part of what is held (`units` under 0) sold at its price: what came in, and the charges.
    pub fn sell(&mut self, units: f64, price: f64, charge: impl Fn(f64) -> f64) -> (f64, f64) {
        let part = (-units / self.whole).min(1.0);
        let rs = self.units * part * price;
        let c = charge(rs);
        self.got += rs - c;
        self.units *= 1.0 - part;
        self.whole += units;
        (rs - c, c)
    }

    /// A fill bought, as far as the cash goes, the charges with it: what was paid in charges.
    pub fn buy(&mut self, units: f64, price: f64, cash: &mut f64, charge: impl Fn(f64) -> f64) -> f64 {
        let want = units * self.plan * price;
        // What cash allows, the charges with it.
        let rs = want.min(*cash / WITH_CHARGES).max(0.0);
        self.whole += units;
        if rs <= 1.0 {
            return 0.0;
        }
        let c = charge(rs);
        *cash -= rs + c;
        self.units += rs / price;
        self.cost += rs + c;
        c
    }

    pub fn sold(&self) -> bool {
        self.whole <= 1e-12 || self.units <= 0.0
    }
}

/// ₹ a new position gets, its first exit `stop` percent under the price paid; none without a place or cash for it.
pub(super) fn place(held: usize, cash: f64, equity: f64, risk: f64, stop: f64) -> Option<f64> {
    (held < POSITIONS && cash >= equity * 0.01).then(|| equity * (risk / stop).min(MOST / 100.0))
}

/// The charges on an order of `rs` ₹.
pub(super) fn charge(model: &ChargesModel, buy: bool, rs: f64, day: Day) -> f64 {
    model.estimate(&[OrderFill { buy, qty: 1.0, price: rs, day: day_str(day) }], true).total
}

struct Held {
    script: usize,
    next: usize,
    lot: Lot,
    /// Cash kept for its parts to come.
    kept: f64,
}

/// What an account did, day by day.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub equity: Vec<(Day, f64)>,
    pub trades: usize,
    pub won: usize,
    pub costs: f64,
    /// The average part of the account in stocks, percent, and signals passed over for want of a place or cash.
    pub invested: f64,
    pub passed: usize,
    /// Signals bought, and positions held at a close on average.
    pub taken: usize,
    pub positions: f64,
    /// Of the signals passed over, those that had a place and no money.
    pub short: usize,
    /// ₹ wanted and bought: of the first buys of the signals taken, and of the later parts.
    pub first: [f64; 2],
    pub later: [f64; 2],
}

/// By chance.
fn shuffle<T>(list: &mut [T], seed: &mut u64) {
    for i in (1..list.len()).rev() {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        list.swap(i, (*seed % (i as u64 + 1)) as usize);
    }
}

/// `scripts` (by the session of their first buy) traded over the sessions `from..=to`.
pub fn run(scripts: &[Script], closes: &Closes, days: &[Day], from: usize, to: usize, rules: Rules, order: Order, model: &ChargesModel) -> Run {
    let mut out = Run::default();
    let mut cash = rules.capital;
    let mut held: BTreeMap<u32, Held> = BTreeMap::new();
    let close = |stock: u32, at: usize| closes.get(&stock).and_then(|(first, v)| v.get(at.checked_sub(*first as usize)?.min(v.len().checked_sub(1)?))).map_or(0.0, |c| *c as f64);
    let charge = |buy: bool, rs: f64, at: usize| charge(model, buy, rs, days[at]);
    let mut upcoming = scripts.partition_point(|s| (s.fills[0].0 as usize) < from);
    let mut invested = 0.0;
    let sale = |h: &mut Held, units: f64, price: f64, at: usize| {
        h.next += 1;
        h.lot.sell(units, price, |rs| charge(false, rs, at))
    };
    let mut seed = if let Order::Random(s) = order { s | 1 } else { 1 };
    for at in from..=to {
        let before = at.saturating_sub(1).max(from);
        let worth = |held: &BTreeMap<u32, Held>, cash: f64, at: usize| cash + held.iter().map(|(s, h)| h.lot.units * close(*s, at)).sum::<f64>();
        // The open: what is held first, as each trade does; sales before buys, so their cash is there.
        let mut done = Vec::new();
        for (&stock, h) in held.iter_mut() {
            let s = &scripts[h.script];
            while let Some(&(_, units, price)) = s.fills.get(h.next).filter(|f| f.0 as usize == at && f.1 < 0.0 && s.within.get(h.next) != Some(&true)) {
                let (rs, c) = sale(h, units, price, at);
                (cash, out.costs) = (cash + rs, out.costs + c);
            }
            if s.gone.is_some_and(|g| at > g as usize) && h.lot.units > 0.0 {
                let rs = h.lot.units * close(stock, at);
                cash += rs;
                h.lot.got += rs;
                h.lot.units = 0.0;
                h.next = s.fills.len();
            }
            if h.lot.sold() {
                // Sold: a buy back needs a new place, and is not taken here.
                done.push(stock);
            }
        }
        for stock in done {
            if let Some(h) = held.remove(&stock) {
                out.trades += 1;
                out.won += (h.lot.got > h.lot.cost) as usize;
            }
        }
        // What was paid in charges for it.
        let buy = |h: &mut Held, units: f64, price: f64, cash: &mut f64| h.lot.buy(units, price, cash, |rs| charge(true, rs, at));
        // Later parts, by chance too: with too little cash the first of them get it.
        let part = |h: &Held| scripts[h.script].fills.get(h.next).filter(|f| f.0 as usize == at && f.1 > 0.0).copied();
        let mut asked: Vec<u32> = held.iter().filter(|(_, h)| part(h).is_some()).map(|(s, _)| *s).collect();
        if let Order::Random(_) = order {
            shuffle(&mut asked, &mut seed);
        }
        for stock in asked {
            let Some(h) = held.get_mut(&stock) else { continue };
            while let Some((_, units, price)) = part(h) {
                h.next += 1;
                let had = h.lot.units;
                out.costs += buy(h, units, price, &mut cash);
                let want = units * price * h.lot.plan;
                h.kept = (h.kept - want * WITH_CHARGES).max(0.0);
                (out.later[0], out.later[1]) = (out.later[0] + want, out.later[1] + (h.lot.units - had) * price);
            }
        }
        for h in held.values_mut().filter(|h| scripts[h.script].over.is_some_and(|o| at > o as usize)) {
            h.kept = 0.0;
        }
        // Then the new signals, while there is a place.
        let first = upcoming;
        while scripts.get(upcoming).is_some_and(|s| s.fills[0].0 as usize == at) {
            upcoming += 1;
        }
        let mut list: Vec<usize> = (first..upcoming).collect();
        if let Order::Random(_) = order {
            shuffle(&mut list, &mut seed);
        }
        let equity = worth(&held, cash, before);
        for i in list {
            let s = &scripts[i];
            if held.contains_key(&s.stock) {
                continue;
            }
            let free = cash - held.values().map(|h| h.kept).sum::<f64>();
            let Some(plan) = place(held.len(), free, equity, rules.risk, s.risk).filter(|plan| !rules.full || free + 0.01 >= plan * WITH_CHARGES) else {
                out.passed += 1;
                out.short += (held.len() < POSITIONS) as usize;
                continue;
            };
            let (_, units, price) = s.fills[0];
            let kept = if rules.full { plan * (1.0 - units * price).max(0.0) * WITH_CHARGES } else { 0.0 };
            let mut h = Held { script: i, next: 1, lot: Lot { plan, ..Lot::default() }, kept };
            out.costs += buy(&mut h, units, price, &mut cash);
            (out.first[0], out.first[1]) = (out.first[0] + units * price * plan, out.first[1] + h.lot.units * price);
            held.insert(s.stock, h);
            out.taken += 1;
        }
        // During the day: stops and targets, of what was bought this morning too.
        held.retain(|_, h| {
            let s = &scripts[h.script];
            if s.within.is_empty() {
                return true;
            }
            while let Some(&(_, units, price)) = s.fills.get(h.next).filter(|f| f.0 as usize == at && f.1 < 0.0) {
                let (rs, c) = sale(h, units, price, at);
                (cash, out.costs) = (cash + rs, out.costs + c);
            }
            if h.lot.sold() {
                out.trades += 1;
                out.won += (h.lot.got > h.lot.cost) as usize;
            }
            !h.lot.sold()
        });
        let now = worth(&held, cash, at);
        invested += if now > 0.0 { 1.0 - cash / now } else { 0.0 };
        out.positions += held.len() as f64;
        out.equity.push((days[at], now));
    }
    out.invested = invested / (to + 1 - from) as f64 * 100.0;
    out.positions /= (to + 1 - from) as f64;
    out
}

/// An account's (or an index's) figures over a span.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Figures {
    pub from: String,
    pub to: String,
    pub end: f64,
    /// Percent in all, and a year.
    pub total: f64,
    pub a_year: f64,
    /// The worst fall from a high, percent, and the longest time under one, calendar days.
    pub fall: f64,
    pub under_days: i64,
    pub years: Vec<(i64, f64)>,
}

pub fn figures(series: &[(Day, f64)]) -> Figures {
    let (Some(first), Some(last)) = (series.first(), series.last()) else { return Figures::default() };
    let m = momentum::metrics(series, None, 0.0);
    let (mut peak, mut since, mut under) = (f64::MIN, first.0, 0);
    for (day, v) in series {
        if *v >= peak {
            (peak, since) = (*v, *day);
        }
        under = under.max(day - since);
    }
    Figures { from: day_str(first.0), to: day_str(last.0), end: last.1, total: m.total_return_pct, a_year: m.cagr_pct, fall: m.max_dd_pct, under_days: under, years: momentum::yearly(series).into_iter().collect() }
}

/// From the capital, the day before the first: the first day's own result counts.
pub(super) fn with_start(run: &Run, capital: f64) -> Figures {
    let Some(first) = run.equity.first() else { return Figures::default() };
    let mut series = vec![(first.0 - 1, capital)];
    series.extend(&run.equity);
    let mut f = figures(&series);
    f.from = day_str(first.0);
    // The day before belongs to the first year, not to one of its own.
    f.years.retain(|y| y.0 >= tradoor_core::time::civil_from_days(first.0).0);
    f
}
