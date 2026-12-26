//! One buy followed to its end: what sells ([`Exit`]), the fills that made, and
//! what they came to.
//!
//! Everything is decided on a close and done at the next open that can be:
//! nothing is bought on a day at one price all day over the close before
//! (locked at the upper limit), nothing sold on one locked at the lower, and
//! neither on a day without trades. The buy is on the day the caller gives. A
//! plan's money is 1; a result is a part of it.

use tradoor_engine::charges::{ChargesModel, OrderFill};

use crate::building::buyable;
use crate::data::{Day, DayBar, day_str};
use crate::exits::tradable;
use crate::rsi_weeks::FRESH;

/// Everything still held is sold after this many sessions.
pub const CAP: usize = 504;
/// ₹ a plan's charges are worked out on (they hold a fixed sum a day sold).
const MONEY: f64 = 100_000.0;
/// The first stop of the exits that are none from the start, percent.
pub const INITIAL: f64 = 15.0;

/// What sells besides the stop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// A close this many percent under the highest since the buy (the price paid the first).
    Trail(f64),
    /// A close under the average of this many days, once there has been one over it since the buy.
    Under(usize),
}

/// A close `stop` percent under the price paid, or what `kind` says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exit {
    pub stop: f64,
    pub kind: Kind,
}

/// The market's sessions and NIFTY 50's prices on them.
#[derive(Clone, Debug, Default)]
pub struct Calendar {
    pub days: Vec<Day>,
    open: Vec<f64>,
    close: Vec<f64>,
}

impl Calendar {
    /// A day with no close is none; one with no open opened at the close before.
    pub fn new(bars: &[DayBar]) -> Self {
        let price = |v: f64| v.is_finite() && v > 0.0;
        let mut out = Self::default();
        for b in bars.iter().filter(|b| price(b.close)) {
            if out.days.last().is_some_and(|d| *d >= b.day) {
                continue;
            }
            out.open.push(if price(b.open) { b.open } else { out.close.last().copied().unwrap_or(b.close) });
            out.days.push(b.day);
            out.close.push(b.close);
        }
        out
    }

    /// The session of a day, or the last before it; none before the first.
    pub fn at(&self, day: Day) -> Option<usize> {
        self.days.partition_point(|d| *d <= day).checked_sub(1)
    }

    /// NIFTY as a day opened; where it has no such session, as it last closed.
    fn opened(&self, day: Day) -> Option<f64> {
        let i = self.at(day)?;
        Some(if self.days[i] == day { self.open[i] } else { self.close[i] })
    }

    pub(super) fn closed(&self, day: Day) -> Option<f64> {
        self.at(day).map(|i| self.close[i])
    }

    /// NIFTY from the open of `from` to the close of `to`, percent.
    pub fn change(&self, from: Day, to: Day) -> Option<f64> {
        Some((self.closed(to)? / self.opened(from)? - 1.0) * 100.0)
    }
}

/// A stock's days as the rules read them.
pub struct Path<'a> {
    pub bars: &'a [DayBar],
    closes: Vec<f64>,
    values: Vec<f64>,
    /// Each bar's session of the market; 0 before its first.
    pub at: Vec<usize>,
}

fn sums(of: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut out = vec![0.0];
    for v in of {
        out.push(out[out.len() - 1] + v);
    }
    out
}

/// Bars fit to be read: a real close on each day once, oldest first; a missing open is the close before, and
/// the day's range holds both.
pub fn clean(bars: Vec<DayBar>) -> Vec<DayBar> {
    let price = |v: f64| v.is_finite() && v > 0.0;
    let mut out: Vec<DayBar> = Vec::with_capacity(bars.len());
    for mut b in bars {
        if !price(b.close) || out.last().is_some_and(|l| l.day >= b.day) {
            continue;
        }
        if !price(b.open) {
            b.open = out.last().map_or(b.close, |l| l.close);
        }
        b.high = if price(b.high) { b.high } else { b.close }.max(b.open).max(b.close);
        b.low = if price(b.low) { b.low } else { b.close }.min(b.open).min(b.close);
        b.volume = if b.volume.is_finite() { b.volume.max(0.0) } else { 0.0 };
        out.push(b);
    }
    out
}

impl<'a> Path<'a> {
    pub fn new(bars: &'a [DayBar], market: &Calendar) -> Self {
        Self { closes: sums(bars.iter().map(|b| b.close)), values: sums(bars.iter().map(|b| b.close * b.volume)), at: bars.iter().map(|b| market.at(b.day).unwrap_or(0)).collect(), bars }
    }

    /// The average close of `n` days ending with bar `i`.
    pub fn average(&self, i: usize, n: usize) -> Option<f64> {
        (i + 1 >= n).then(|| (self.closes[i + 1] - self.closes[i + 1 - n]) / n as f64)
    }

    /// The traded value a day over the 20 days ending with bar `i`, ₹; none with fewer.
    pub fn value(&self, i: usize) -> Option<f64> {
        (i + 1 >= 20).then(|| (self.values[i + 1] - self.values[i - 19]) / 20.0)
    }

    /// Slippage at bar `j`'s open, a part of the price: more the less was traded in the 20 days before.
    pub fn slip(&self, j: usize) -> f64 {
        let v = j.checked_sub(1).and_then(|i| self.value(i)).unwrap_or(0.0) / 1e7;
        (match v {
            v if v >= 100.0 => 0.1,
            v if v >= 25.0 => 0.2,
            v if v >= 10.0 => 0.3,
            v if v >= 5.0 => 0.5,
            _ => 1.0,
        }) / 100.0
    }

    /// The bar a buy decided on the close of `i` is made on: none that can be in ten days, and it is not made.
    pub fn buy_after(&self, i: usize) -> Option<usize> {
        (i + 1..self.bars.len()).take_while(|&j| self.bars[j].day - self.bars[i].day <= FRESH).find(|&j| buyable(&self.bars[j], self.bars[j - 1].close))
    }
}

/// Shares bought (or, under 0, sold) for a plan of ₹1, at an open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fill {
    pub bar: usize,
    pub units: f64,
    pub price: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trade {
    pub fills: Vec<Fill>,
    /// The bar of the last sale, or the last read, at whose close the rest is valued.
    pub end: usize,
    /// Units left at `end`.
    pub left: f64,
    /// Whether the stop sold it.
    pub stopped: bool,
}

/// Two closes and opens this far apart are not a market's: no stock here may open a tenth so far from its last close
/// under NSE's price bands, and splits and bonuses the exchange told of are already in the prices.
const TORN: f64 = 0.6;

/// The bars that opened over 40% under the close before, or as far over it (two thirds up): a split, bonus or demerger
/// nobody told of, another company under the same name, or a wrong price. What it changed by, a part.
pub fn torn(bars: &[DayBar]) -> Vec<(usize, f64)> {
    bars.windows(2).enumerate().filter_map(|(i, w)| Some((i + 1, w[1].open / w[0].close)).filter(|(_, r)| *r < TORN || *r > 1.0 / TORN)).collect()
}

/// A plan bought at `paid` on bar `buy`, sold by `exit`, read no further than bar `last`.
pub fn run_at(p: &Path, buy: usize, paid: f64, exit: Exit, last: usize) -> Trade {
    let bars = p.bars;
    let units = 1.0 / paid;
    let mut t = Trade { fills: vec![Fill { bar: buy, units, price: paid }], end: buy, left: units, stopped: false };
    // The highest close since, whether one was over the average, and whether the last one decided to sell.
    let (mut high, mut above, mut sell) = (paid, false, false);
    for j in buy..=last.min(bars.len() - 1) {
        let b = &bars[j];
        t.end = j;
        if sell {
            if tradable(b, bars[j - 1].close) {
                t.fills.push(Fill { bar: j, units: -units, price: b.open * (1.0 - p.slip(j)) });
                t.left = 0.0;
                break;
            }
            continue;
        }
        high = high.max(b.close);
        let under = |of: f64, pct: f64| b.close <= of * (1.0 - pct / 100.0) + 1e-9;
        t.stopped = under(paid, exit.stop);
        sell = t.stopped
            || p.at[j] + 1 >= p.at[buy] + CAP
            || match exit.kind {
                Kind::Trail(pct) => under(high, pct),
                Kind::Under(n) => p.average(j, n).is_some_and(|a| {
                    let crossed = above && b.close < a;
                    above |= b.close > a;
                    crossed
                }),
            };
    }
    t
}

/// What a trade came to, percent of its plan.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Made {
    pub ret: f64,
    /// Less what the same money made in NIFTY 50, put in and taken out on the same days.
    pub over: f64,
    /// Calendar days it was in the market.
    pub days: f64,
}

/// The charges on an order of `rs` of a plan of ₹1.
pub(super) fn charge(model: &ChargesModel, buy: bool, rs: f64, day: Day) -> f64 {
    model.estimate(&[OrderFill { buy, qty: 1.0, price: rs * MONEY, day: day_str(day) }], true).total / MONEY
}

/// A trade's figures after charges; none where NIFTY has no price for its days.
pub fn made(p: &Path, t: &Trade, market: &Calendar, model: &ChargesModel) -> Option<Made> {
    let mut m = Made::default();
    let (mut cash, mut units, mut index, mut paid_index) = (0.0, 0.0, 0.0, 0.0);
    let mut since: Option<Day> = None;
    let mut next = 0;
    for j in t.fills.first()?.bar..=t.end {
        let b = &p.bars[j];
        while let Some(f) = t.fills.get(next).filter(|f| f.bar == j) {
            next += 1;
            let rs = f.units.abs() * f.price;
            let charge = charge(model, f.units > 0.0, rs, b.day);
            let nifty = market.opened(b.day)?;
            if f.units > 0.0 {
                since.get_or_insert(b.day);
                (cash, index, paid_index) = (cash - rs - charge, index + rs / nifty, paid_index - rs);
            } else {
                let part = (-f.units / units).min(1.0);
                paid_index += index * part * nifty;
                index -= index * part;
                cash += rs - charge;
            }
            units += f.units;
            if units <= 1e-12 {
                units = 0.0;
                m.days += (b.day - since.take()?) as f64;
            }
        }
    }
    let end = p.bars[t.end].day;
    if let Some(from) = since {
        m.days += (end - from) as f64;
        paid_index += index * market.closed(end)?;
    }
    m.ret = (cash + units * p.bars[t.end].close) * 100.0;
    m.over = m.ret - paid_index * 100.0;
    Some(m)
}
