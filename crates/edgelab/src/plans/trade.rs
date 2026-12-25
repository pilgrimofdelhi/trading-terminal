//! One buy followed to its end: how the money goes in ([`Plan`]), what sells
//! ([`Exit`]), the fills that made, and what they came to.
//!
//! Everything is decided on a close and done at the next open that can be:
//! nothing is bought on a day at one price all day over the close before
//! (locked at the upper limit), nothing sold on one locked at the lower, and
//! neither on a day without trades. The first buy is on the day the caller
//! gives. A plan's money is 1; a result is a part of it.

use tradoor_engine::charges::{ChargesModel, OrderFill};

use crate::building::{DAILY, Plan, buyable};
use crate::data::{Day, DayBar, day_str};
use crate::exits::tradable;
use crate::rsi_weeks;

/// Everything still held is sold after this many sessions.
pub const CAP: usize = 504;
/// Sessions after a stop's sale in which the stock may be bought back.
pub const BACK: usize = 126;
/// ₹ a plan's charges are worked out on (they hold a fixed sum a day sold).
const MONEY: f64 = 100_000.0;
const FIRST: f64 = 0.4;
const STEPS: [f64; 2] = [10.0, 20.0];
/// The stop from the start that goes with every exit that is none itself, percent.
pub const INITIAL: f64 = 15.0;

/// What sells besides the stop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Nothing,
    /// A close this many percent under the highest since the buy (the price paid the first).
    Trail(f64),
    /// A close under the average of this many days, once there has been one over it since the buy.
    Under(usize),
    /// The second week at an RSI of 80 or more ([`rsi_weeks`]).
    Rsi,
    /// A close this many percent over the average price paid: all of it.
    Target(f64),
    /// Half at a close this far over it; the rest trails by the second figure.
    Half(f64, f64),
    /// This many sessions held.
    Time(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exit {
    /// A close this many percent under the average price paid; none where the trailing stop is there from the start.
    pub stop: Option<f64>,
    pub kind: Kind,
}

impl Exit {
    /// What a buy risks, percent: how far under the price paid the first exit is.
    pub fn risk(&self) -> f64 {
        match (self.stop, self.kind) {
            (Some(p), _) | (None, Kind::Trail(p)) => p,
            _ => INITIAL,
        }
    }
}

const fn with(kind: Kind) -> Exit {
    Exit { stop: Some(INITIAL), kind }
}
const fn stop(p: f64) -> Exit {
    Exit { stop: Some(p), kind: Kind::Nothing }
}

/// The list, fixed; the 15% stop is what the rest are compared with.
pub const EXITS: [(&str, Exit); 14] = [
    ("stop8", stop(8.0)),
    ("stop10", stop(10.0)),
    ("stop15", stop(15.0)),
    ("stop20", stop(20.0)),
    ("trail20", Exit { stop: None, kind: Kind::Trail(20.0) }),
    ("trail30", Exit { stop: None, kind: Kind::Trail(30.0) }),
    ("avg50", with(Kind::Under(50))),
    ("avg200", with(Kind::Under(200))),
    ("rsi2", with(Kind::Rsi)),
    ("target25", with(Kind::Target(25.0))),
    ("target50", with(Kind::Target(50.0))),
    ("half50", with(Kind::Half(50.0, 30.0))),
    ("time6", with(Kind::Time(126))),
    ("time12", with(Kind::Time(252))),
];
pub const BASE: usize = 2;
/// The stops tried with a buy-back.
pub const BACKS: [usize; 2] = [1, 2];

pub fn exit_at(id: &str) -> usize {
    EXITS.iter().position(|e| e.0 == id).unwrap_or(BASE)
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

    fn closed(&self, day: Day) -> Option<f64> {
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
    /// The bars on whose close weekly RSI was at 80 a second time.
    hot: Vec<usize>,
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
        let latest = market.days.last().copied().unwrap_or(0);
        let hot = rsi_weeks::nths(&rsi_weeks::weeks(bars, latest), rsi_weeks::WINDOW).into_iter().filter(|n| n.1 == 2).map(|n| n.0).collect();
        Self { closes: sums(bars.iter().map(|b| b.close)), values: sums(bars.iter().map(|b| b.close * b.volume)), hot, at: bars.iter().map(|b| market.at(b.day).unwrap_or(0)).collect(), bars }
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
        (i + 1..self.bars.len()).take_while(|&j| self.bars[j].day - self.bars[i].day <= rsi_weeks::FRESH).find(|&j| buyable(&self.bars[j], self.bars[j - 1].close))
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
    /// Whether the first stop sold it, and whether it was bought back.
    pub stopped: bool,
    pub back: bool,
}

/// Two closes and opens this far apart are not a market's: no stock here may open a tenth so far from its last close
/// under NSE's price bands, and splits and bonuses the exchange told of are already in the prices.
const TORN: f64 = 0.6;

/// The bars that opened over 40% under the close before, or as far over it (two thirds up): a split, bonus or demerger
/// nobody told of, another company under the same name, or a wrong price. What it changed by, a part.
pub fn torn(bars: &[DayBar]) -> Vec<(usize, f64)> {
    bars.windows(2).enumerate().filter_map(|(i, w)| Some((i + 1, w[1].open / w[0].close)).filter(|(_, r)| *r < TORN || *r > 1.0 / TORN)).collect()
}

/// `plan` begun on bar `buy`, sold by `exit`, read no further than bar `last`. `back`: bought once more at the open after a
/// close over the first price, within [`BACK`] sessions of a stop's sale.
pub fn run(p: &Path, buy: usize, plan: Plan, exit: Exit, back: bool, last: usize) -> Trade {
    run_at(p, buy, p.bars[buy].open * (1.0 + p.slip(buy)), plan, exit, back, last)
}

/// The same, the first buy at `first`: at the open, or during that day.
pub fn run_at(p: &Path, buy: usize, first: f64, plan: Plan, exit: Exit, back: bool, last: usize) -> Trade {
    let bars = p.bars;
    let mut t = Trade { end: buy, ..Trade::default() };
    // What is held: units and what they cost; the highest close since; whether a close was over the average.
    let (mut units, mut put, mut high, mut above, mut halved) = (0.0f64, 0.0f64, first, false, false);
    let (mut due, mut steps) = (0.0f64, 0);
    // What the last close decided: a part of the units to sell, and whether to buy back.
    let (mut sell, mut again, mut over) = (0.0f64, false, false);
    let mut sold_at: Option<usize> = None;
    let mut k = 0;
    for j in buy..=last.min(bars.len() - 1) {
        let b = &bars[j];
        let before = if j > 0 { bars[j - 1].close } else { b.open };
        if let Some(sold) = sold_at {
            if again {
                if buyable(b, before) {
                    let price = b.open * (1.0 + p.slip(j));
                    (units, put, high, above) = (1.0 / price, 1.0, price, false);
                    t.fills.push(Fill { bar: j, units, price });
                    (t.back, again, sold_at) = (true, false, None);
                } else {
                    continue;
                }
            } else {
                // Found out only while it may still be bought back.
                if t.back || !back || p.at[j] - p.at[sold] > BACK {
                    break;
                }
                again = b.close > first;
                continue;
            }
        } else if sell > 0.0 {
            if tradable(b, before) {
                let n = units * sell;
                t.fills.push(Fill { bar: j, units: -n, price: b.open * (1.0 - p.slip(j)) });
                put -= put * sell;
                units -= n;
                t.end = j;
                if sell >= 1.0 {
                    (units, sell) = (0.0, 0.0);
                    sold_at = Some(j);
                    if !(back && t.stopped && !t.back) || over {
                        break;
                    }
                    again = b.close > first;
                    continue;
                }
                sell = 0.0;
            }
        } else if !halved && !t.back {
            due += match plan {
                Plan::Once => (k == 0) as u8 as f64,
                Plan::Daily if k < DAILY => 1.0 / DAILY as f64,
                Plan::Steps | Plan::Both { .. } if k == 0 => FIRST,
                Plan::Both { above } if k <= DAILY && !(above && before < put / units) => (1.0 - FIRST) / DAILY as f64,
                _ => 0.0,
            };
            if due > 0.0 && (k == 0 || buyable(b, before)) {
                let price = if k == 0 { first } else { b.open * (1.0 + p.slip(j)) };
                t.fills.push(Fill { bar: j, units: due / price, price });
                (units, put, due) = (units + due / price, put + due, 0.0);
            }
        }
        k += 1;
        t.end = j;
        high = high.max(b.close);
        if sell > 0.0 {
            continue;
        }
        if plan == Plan::Steps && !t.back {
            while steps < STEPS.len() && b.close >= first * (1.0 + STEPS[steps] / 100.0) - 1e-9 {
                steps += 1;
                due += (1.0 - FIRST) / STEPS.len() as f64;
            }
        }
        let paid = put / units;
        let under = |of: f64, pct: f64| b.close <= of * (1.0 - pct / 100.0) + 1e-9;
        let gained = |pct: f64| b.close >= paid * (1.0 + pct / 100.0) - 1e-9;
        if !halved && exit.stop.is_some_and(|s| under(paid, s)) {
            (sell, t.stopped) = (1.0, true);
            continue;
        }
        if p.at[j] + 1 >= p.at[buy] + CAP {
            (sell, over) = (1.0, true);
            continue;
        }
        sell = match exit.kind {
            Kind::Nothing => 0.0,
            Kind::Trail(pct) => under(high, pct) as u8 as f64,
            Kind::Under(n) => p.average(j, n).map_or(0.0, |a| {
                let crossed = above && b.close < a;
                above |= b.close > a;
                crossed as u8 as f64
            }),
            Kind::Rsi => p.hot.contains(&j) as u8 as f64,
            Kind::Target(pct) => gained(pct) as u8 as f64,
            Kind::Half(..) if !halved && matches!(exit.kind, Kind::Half(at, _) if gained(at)) => {
                halved = true;
                0.5
            }
            Kind::Half(_, trail) => (halved && under(high, trail)) as u8 as f64,
            Kind::Time(n) => (p.at[j] + 1 >= p.at[buy] + n) as u8 as f64,
        };
    }
    t.left = units;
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
    /// The largest fall of what it had made, from its best close (or the start).
    pub fall: f64,
    pub put: f64,
    pub orders: u32,
    /// Still held at the end; stopped; bought back.
    pub open: bool,
    pub stopped: bool,
    pub back: bool,
}

/// The charges on an order of `rs` of a plan of ₹1.
pub(super) fn charge(model: &ChargesModel, buy: bool, rs: f64, day: Day) -> f64 {
    model.estimate(&[OrderFill { buy, qty: 1.0, price: rs * MONEY, day: day_str(day) }], true).total / MONEY
}

/// A trade's figures after charges; none where NIFTY has no price for its days.
pub fn made(p: &Path, t: &Trade, market: &Calendar, model: &ChargesModel) -> Option<Made> {
    let mut m = Made { open: t.left > 0.0, stopped: t.stopped, back: t.back, ..Made::default() };
    let (mut cash, mut units, mut index, mut paid_index) = (0.0, 0.0, 0.0, 0.0);
    let mut peak = 0.0f64;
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
                m.put += rs;
                m.orders += 1;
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
        let now = cash + units * b.close;
        peak = peak.max(now);
        m.fall = m.fall.max(peak - now);
    }
    let end = p.bars[t.end].day;
    if let Some(from) = since {
        m.days += (end - from) as f64;
        paid_index += index * market.closed(end)?;
    }
    // A buy back is the same money again, not more of it.
    m.put = m.put.min(1.0);
    m.ret = (cash + units * p.bars[t.end].close) * 100.0;
    m.over = m.ret - paid_index * 100.0;
    (m.fall, m.put) = (m.fall * 100.0, m.put * 100.0);
    Some(m)
}
