//! One plan traded as one account: ₹10 lakh, a set part of it risked on each
//! position, ten at most, and more signals on a day than places for them.
//!
//! A position's money is what loses the risked part if its first exit is hit
//! ([`super::trade::Exit::risk`]), at most a fifth of the account, and no more
//! than the cash there is. Its buys and sales are its trade's own fills, scaled:
//! they are of the stock alone, whatever else the account holds. A day's signals
//! are taken strongest first ([`tradoor_engine::strength`], ranked among
//! themselves), one position a stock. What a stock that stopped trading last
//! closed at is what it is sold for, the day after its last. Shares are counted
//! in fractions.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use tradoor_engine::charges::{ChargesModel, OrderFill};
use tradoor_engine::strength::{self, Moves};

use crate::data::{Day, day_str};
use crate::momentum;

pub const POSITIONS: usize = 10;
/// The most of the account in one position, percent.
pub const MOST: f64 = 20.0;

/// One trade as an account can take it: by the market's sessions, for a plan of ₹1.
#[derive(Clone, Debug)]
pub struct Script {
    pub stock: u32,
    pub moves: Option<Moves>,
    /// How far under the price paid the first exit is, percent.
    pub risk: f64,
    /// (session, units bought or under 0 sold, price), at that session's open.
    pub fills: Vec<(u32, f64, f64)>,
    /// By fill: made during the day, not at its open. Its money is there the next day. Empty: all at the open.
    pub within: Vec<bool>,
    /// The session after which a stock that stopped trading is written out at its last close.
    pub gone: Option<u32>,
}

/// Each stock's closes by session, the last one standing where it did not trade; from its first session there.
pub type Closes = BTreeMap<u32, (u32, Vec<f32>)>;

/// How a day's signals are ordered.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    Strongest,
    /// By chance, from a seed ([`traded`] takes the middle one of many).
    Random(u64),
    /// As the list has them.
    Given,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    pub capital: f64,
    /// Percent of the account risked a position.
    pub risk: f64,
    /// What idle cash earns, percent a year.
    pub idle: f64,
}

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
        let rs = want.min(*cash / 1.005).max(0.0);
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
        cash *= 1.0 + rules.idle / 100.0 / 252.0;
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
        for h in held.values_mut() {
            while let Some(&(_, units, price)) = scripts[h.script].fills.get(h.next).filter(|f| f.0 as usize == at && f.1 > 0.0) {
                h.next += 1;
                out.costs += buy(h, units, price, &mut cash);
            }
        }
        // Then the new signals, while there is a place.
        let first = upcoming;
        while scripts.get(upcoming).is_some_and(|s| s.fills[0].0 as usize == at) {
            upcoming += 1;
        }
        let mut list: Vec<usize> = (first..upcoming).collect();
        match order {
            Order::Strongest if list.len() > 1 => {
                let ranked = strength::rank(&list.iter().map(|&i| (scripts[i].stock, scripts[i].moves)).collect::<Vec<_>>());
                let mut by: Vec<(usize, usize)> = list.iter().enumerate().map(|(k, &i)| (ranked.order[k], i)).collect();
                by.sort_unstable();
                list = by.into_iter().map(|b| b.1).collect();
            }
            Order::Random(_) => {
                for i in (1..list.len()).rev() {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    list.swap(i, (seed % (i as u64 + 1)) as usize);
                }
            }
            Order::Strongest | Order::Given => {}
        }
        let equity = worth(&held, cash, before);
        for i in list {
            let s = &scripts[i];
            if held.contains_key(&s.stock) {
                continue;
            }
            let Some(plan) = place(held.len(), cash, equity, rules.risk, s.risk) else {
                out.passed += 1;
                continue;
            };
            let mut h = Held { script: i, next: 1, lot: Lot { plan, ..Lot::default() } };
            out.costs += buy(&mut h, s.fills[0].1, s.fills[0].2, &mut cash);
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

/// What only an account has.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Traded {
    #[serde(flatten)]
    pub figures: Figures,
    pub trades: usize,
    pub trades_a_year: f64,
    pub won: Option<f64>,
    pub invested: f64,
    pub passed: usize,
    /// Percent of the capital.
    pub costs: f64,
    /// Percent a year with idle cash earning 6%.
    pub idle_a_year: f64,
    /// The same signals taken in 200 random orders: percent a year and worst fall, the 5th, 50th and 95th of 100.
    pub luck_a_year: [f64; 3],
    pub luck_fall: [f64; 3],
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

pub const ORDERS: u64 = 200;

/// `scripts` as an account over a span, with what other orders of the same signals would have made. Taken in a random
/// order, the account told is the middle one of them: one draw could be a lucky one.
pub fn traded(scripts: &[Script], closes: &Closes, days: &[Day], from: usize, to: usize, rules: Rules, order: Order, model: &ChargesModel) -> Traded {
    let go = |rules, order| run(scripts, closes, days, from, to, rules, order, model);
    let years = ((days[to] - days[from]) as f64 / 365.25).max(1e-9);
    let mut luck: [Vec<f64>; 2] = Default::default();
    let mut drawn: Vec<(f64, u64)> = Vec::new();
    for seed in (1..=ORDERS).map(|s| s.wrapping_mul(0x9e37_79b9_7f4a_7c15)) {
        let f = with_start(&go(rules, Order::Random(seed)), rules.capital);
        luck[0].push(f.a_year);
        luck[1].push(f.fall);
        drawn.push((f.a_year, seed));
    }
    drawn.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let order = if order == Order::Strongest { order } else { Order::Random(drawn[drawn.len() / 2].1) };
    let main = go(rules, order);
    let figures = with_start(&main, rules.capital);
    let [a_year, fall] = luck.map(|mut v| {
        v.sort_by(f64::total_cmp);
        [0.05, 0.5, 0.95].map(|q| v[((v.len() - 1) as f64 * q).round() as usize])
    });
    Traded {
        trades: main.trades,
        trades_a_year: main.trades as f64 / years,
        won: (main.trades > 0).then(|| main.won as f64 / main.trades as f64 * 100.0),
        invested: main.invested,
        passed: main.passed,
        costs: main.costs / rules.capital * 100.0,
        idle_a_year: with_start(&go(Rules { idle: 6.0, ..rules }, order), rules.capital).a_year,
        luck_a_year: a_year,
        luck_fall: fall,
        figures,
    }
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
