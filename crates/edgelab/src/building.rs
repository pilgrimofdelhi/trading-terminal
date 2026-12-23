//! Ways to build a position (Holdings → Analytics → Exit test): the same money
//! planned for the same stock on the same day, put in at once, a little every
//! day, or as the price rises. Pure: a case (a stock's adjusted days and the day
//! and price of the first buy) in, what each plan came to out. Asked of the
//! owner's own first buys, and of every start of an uptrend ([`crate::uptrends`]).
//!
//! **The plans** ([`PLANS`]) are a fixed list. ₹1 lakh is planned for each case;
//! shares are counted in fractions.
//!
//! **Buys** are at a session's open plus slippage; what decides one is known by
//! the close before. The first is the case's own. On a day without trades, or at
//! one price all day over the close before (locked at the upper limit), nothing
//! can be bought: that day's money goes in on the next day it can.
//!
//! **Three readings**, each over the cases old enough for it, whatever became of
//! them: held 6 months; held 12 months; and a stop, all sold at the next open
//! after a close 15% or more under the average price paid (and nothing bought
//! after it), else held the 12 months. Six and twelve months are 126 and 252
//! sessions of the market. What is still held is valued at the close.
//!
//! **Against one buy.** Each plan's result, and its worst fall, less those of all
//! the money on day one, case by case. Judged as [`judge`] says; Holm's
//! correction counts every plan, reading and both measures.

use serde::Serialize;
use tradoor_engine::charges::{ChargesModel, OrderFill};

use crate::data::{Day, DayBar, day_str};
use crate::exits::{SLIPPAGE_PCT, month, tradable};
use crate::matrix::holm;
use crate::stats::bootstrap_blocks;

/// ₹ planned for each case.
pub const PLANNED: f64 = 100_000.0;
/// Sessions of daily buying.
pub const DAILY: usize = 40;
/// The part put in on day one by the plans that keep some back.
const FIRST: f64 = 0.4;
/// Added on the first closes this far over the first price, percent.
const STEPS: [f64; 2] = [10.0, 20.0];
/// The stop, percent under the average price paid.
pub const STOP: f64 = 15.0;
/// The two horizons, sessions of the market.
pub const HORIZONS: [usize; 2] = [126, 252];
pub const ALPHA: f64 = 0.05;
const DRAWS: u32 = 4_000;
/// Fewer cases, or stretches of a block's length with one, are not judged.
pub const LEAST: usize = 30;
pub const STRETCHES: usize = 5;
const EXTREMES: usize = 3;

/// How the money goes in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Plan {
    /// All on day one.
    Once,
    /// The same every session, day one the first of [`DAILY`].
    Daily,
    /// [`FIRST`], and half of the rest after the first close over each of [`STEPS`].
    Steps,
    /// [`FIRST`], and the rest the same every session over the next [`DAILY`]; if `above`, a day's part is
    /// left out for good when the close before was under the average price paid.
    Both { above: bool },
}

/// The list, in the order shown; the first is what the rest are compared with.
pub const PLANS: [(&str, Plan); 5] = [("once", Plan::Once), ("daily", Plan::Daily), ("steps", Plan::Steps), ("both", Plan::Both { above: false }), ("above", Plan::Both { above: true })];
pub const READINGS: [&str; 3] = ["stop", "held6", "held12"];

/// What a plan came to, ₹ of [`PLANNED`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Made {
    pub rs: f64,
    /// Put in, without the charges.
    pub put: f64,
    /// The largest fall of what it had made, from its highest close so far (or the start) to a later one.
    pub fall: f64,
    /// The average price paid over the first price, percent.
    pub cost: f64,
    pub orders: u32,
    pub charges: f64,
    pub stopped: bool,
}

/// Whether shares could be bought at a day's open: it traded, and was not at one price all day over the close before.
pub fn buyable(bar: &DayBar, before: f64) -> bool {
    bar.volume > 0.0 && !(bar.high <= bar.low && bar.close > before)
}

/// `plan` begun at `price` on `bars[from]`, up to the last bar on or before `end`; sold by the stop if `stop`.
pub fn run(plan: Plan, bars: &[DayBar], from: usize, price: f64, end: Day, stop: bool, model: &ChargesModel) -> Made {
    let slip = SLIPPAGE_PCT / 100.0;
    let order = |buy: bool, rs: f64, day: Day| model.estimate(&[OrderFill { buy, qty: 1.0, price: rs, day: day_str(day) }], true).total;
    let mut m = Made::default();
    let mut units = 0.0;
    let mut peak = 0.0f64;
    // Money wanted in and not in yet, and steps passed.
    let mut due = 0.0;
    let mut steps = 0;
    let mut selling = false;
    let mut close = price;
    for (k, b) in bars[from..].iter().take_while(|b| b.day <= end).enumerate() {
        let before = if from + k > 0 { bars[from + k - 1].close } else { b.open };
        if selling {
            if tradable(b, before) {
                let got = units * b.open * (1.0 - slip);
                m.charges += order(false, got, b.day);
                m.rs = got - m.put - m.charges;
                m.fall = m.fall.max(peak - m.rs);
                m.stopped = true;
                m.cost = (m.put / units / price - 1.0) * 100.0;
                return m;
            }
        } else {
            due += PLANNED
                * match plan {
                    Plan::Once => (k == 0) as u8 as f64,
                    Plan::Daily if k < DAILY => 1.0 / DAILY as f64,
                    Plan::Steps | Plan::Both { .. } if k == 0 => FIRST,
                    Plan::Both { above } if k <= DAILY && !(above && close < m.put / units) => (1.0 - FIRST) / DAILY as f64,
                    _ => 0.0,
                };
            if due > 0.0 && (k == 0 || buyable(b, before)) {
                units += due / if k == 0 { price } else { b.open * (1.0 + slip) };
                m.put += due;
                m.charges += order(true, due, b.day);
                m.orders += 1;
                due = 0.0;
            }
        }
        close = b.close;
        m.rs = units * close - m.put - m.charges;
        peak = peak.max(m.rs);
        m.fall = m.fall.max(peak - m.rs);
        if !selling {
            if plan == Plan::Steps {
                while steps < STEPS.len() && close >= price * (1.0 + STEPS[steps] / 100.0) - 1e-9 {
                    steps += 1;
                    due += PLANNED * (1.0 - FIRST) / STEPS.len() as f64;
                }
            }
            selling = stop && close <= m.put / units * (1.0 - STOP / 100.0) + 1e-9;
        }
    }
    m.cost = if units > 0.0 { (m.put / units / price - 1.0) * 100.0 } else { 0.0 };
    m
}

/// One first buy under every plan, by reading then plan; none for a reading it is too young for.
#[derive(Clone, Debug, PartialEq)]
pub struct Case {
    pub day: Day,
    pub made: [Option<[Made; PLANS.len()]>; 3],
}

/// `ends`: the market's day 126 and 252 sessions on, the first buy's the first of them.
pub fn case(bars: &[DayBar], from: usize, price: f64, ends: [Option<Day>; 2], model: &ChargesModel) -> Case {
    let all = |end: Option<Day>, stop: bool| end.map(|end| PLANS.map(|(_, p)| run(p, bars, from, price, end, stop, model)));
    Case { day: bars[from].day, made: [all(ends[1], true), all(ends[0], false), all(ends[1], false)] }
}

// ------------------------------------------------------------------ judging

/// The upper tail of Student's t: with few separate stretches the normal's is too thin.
pub fn t_tail(t: f64, df: usize) -> f64 {
    // With x = √df·tan θ the density is cos^(df−1) θ.
    let half = std::f64::consts::FRAC_PI_2;
    let area = |from: f64| {
        let n = 2_000;
        let h = (half - from) / n as f64;
        (0..=n).map(|i| (from + h * i as f64).cos().max(0.0).powi(df as i32 - 1) * if i == 0 || i == n { 1.0 } else if i % 2 == 1 { 4.0 } else { 2.0 }).sum::<f64>() * h / 3.0
    };
    area((t / (df as f64).sqrt()).atan()) / area(-half)
}

/// An average (less a control's, if any) and how sure it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Judged {
    pub gap: f64,
    pub ci90: Option<[f64; 2]>,
    /// Two-sided; none when too few to judge.
    pub p: Option<f64>,
    /// Over the earlier and the later half of the cases.
    pub halves: [Option<f64>; 2],
    /// The same way in both halves, and (with no control) without the three that lean most its way.
    pub steady: bool,
}

/// `(day, value, control)`. The days' months are resampled in blocks of `block` of them, as long as what is measured,
/// as cases that overlap move together; judged by Student's t with one degree less than there are such stretches.
pub fn judge(of: &[(Day, f64, bool)], block: usize) -> Judged {
    let mut mine: Vec<(Day, f64)> = of.iter().filter(|c| !c.2).map(|c| (c.0, c.1)).collect();
    let controlled = mine.len() < of.len();
    if mine.is_empty() {
        return Judged::default();
    }
    mine.sort_by_key(|c| c.0);
    let first = of.iter().map(|c| month(c.0)).min().unwrap_or(0);
    let last = of.iter().map(|c| month(c.0)).max().unwrap_or(0);
    let mut by = vec![[0.0; 4]; (last - first + 1) as usize];
    let split = mine[mine.len() / 2].0;
    let mut half = [[0.0; 4]; 2];
    for (day, v, control) in of {
        let k = *control as usize * 2;
        for row in [&mut by[(month(*day) - first) as usize], &mut half[(*day >= split) as usize]] {
            row[k] += v;
            row[k + 1] += 1.0;
        }
    }
    let gap = |rows: &mut dyn Iterator<Item = &[f64; 4]>| {
        let t = rows.fold([0.0; 4], |t, r| [0, 1, 2, 3].map(|i| t[i] + r[i]));
        (t[1] > 0.0 && (!controlled || t[3] > 0.0)).then(|| t[0] / t[1] - if controlled { t[2] / t[3] } else { 0.0 })
    };
    let made = gap(&mut by.iter()).unwrap_or(0.0);
    let boot = bootstrap_blocks(by.len(), block, DRAWS, 0xb11d_0000 ^ of.len() as u64, |picked| gap(&mut picked.iter().map(|&m| &by[m])));
    let stretches = by.chunks(block).filter(|c| c.iter().any(|m| m[1] > 0.0)).count();
    let halves = half.map(|h| gap(&mut std::iter::once(&h)));
    let trimmed = controlled || {
        let mut lean: Vec<f64> = mine.iter().map(|c| c.1 * made.signum()).collect();
        lean.sort_by(|a, b| b.total_cmp(a));
        lean.iter().skip(EXTREMES).sum::<f64>() > 0.0
    };
    Judged {
        gap: made,
        ci90: boot.map(|b| b.0),
        p: (mine.len() >= LEAST && stretches >= STRETCHES).then(|| boot.filter(|b| b.1 > 1e-12).map_or(1.0, |b| (2.0 * t_tail((made / b.1).abs(), stretches - 1)).min(1.0))),
        halves,
        steady: halves.iter().all(|h| h.is_some_and(|h| h * made > 0.0)) && trimmed,
    }
}

/// Which of a family are clear: `up`, `down`, `luck` or `few`.
pub fn verdicts(all: &[&Judged]) -> Vec<&'static str> {
    let at: Vec<usize> = (0..all.len()).filter(|&i| all[i].p.is_some()).collect();
    let passed = holm(&at.iter().map(|&i| all[i].p.unwrap_or(1.0)).collect::<Vec<_>>(), ALPHA);
    let mut out = vec!["few"; all.len()];
    for (&i, pass) in at.iter().zip(passed) {
        out[i] = if !(pass && all[i].steady) { "luck" } else if all[i].gap > 0.0 { "up" } else { "down" };
    }
    out
}

// ------------------------------------------------------------------ the report

/// A plan over the cases of a reading.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: &'static str,
    /// Percent of the money planned: average, middle, how many made money.
    pub ret: f64,
    pub median: f64,
    pub won: usize,
    /// Everything made, in percent of everything put in.
    pub on_put: f64,
    /// Percent of the plan put in, on average.
    pub put: f64,
    /// The average price paid over the first, percent.
    pub cost: f64,
    /// The worst fall of a case, percent of its plan: average and the worst one; and all of them in percent of all put in.
    pub fall: f64,
    pub deepest: f64,
    pub fall_on_put: f64,
    pub stopped: usize,
    pub orders: f64,
    /// Percent of the plan.
    pub charges: f64,
    /// Against one buy, points of the plan; none for it.
    pub gap: Option<f64>,
    pub ci90: Option<[f64; 2]>,
    pub halves: [Option<f64>; 2],
    /// `higher`, `lower`, `luck`, `few`; empty for the one buy.
    pub verdict: &'static str,
    pub fall_gap: Option<f64>,
    pub fall_ci90: Option<[f64; 2]>,
    /// `smaller`, `larger`, `luck`, `few`.
    pub fall_verdict: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Reading {
    pub id: &'static str,
    pub n: usize,
    /// Cases too young for it.
    pub young: usize,
    pub plans: Vec<Row>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Built {
    pub planned: f64,
    pub cases: usize,
    pub readings: Vec<Reading>,
}

pub fn report(cases: &[Case]) -> Built {
    let pct = |rs: f64| rs / PLANNED * 100.0;
    let mut judged: Vec<Judged> = Vec::new();
    let mut readings: Vec<Reading> = Vec::new();
    for (r, id) in READINGS.iter().enumerate() {
        let of: Vec<(Day, &[Made; PLANS.len()])> = cases.iter().filter_map(|c| Some((c.day, c.made[r].as_ref()?))).collect();
        let n = of.len();
        let mut plans = Vec::new();
        for (k, (plan, _)) in PLANS.iter().enumerate().filter(|_| n > 0) {
            let all: Vec<&Made> = of.iter().map(|c| &c.1[k]).collect();
            let sum = |f: &dyn Fn(&Made) -> f64| all.iter().map(|m| f(m)).sum::<f64>();
            let mean = |f: &dyn Fn(&Made) -> f64| sum(f) / n as f64;
            let put = sum(&|m| m.put);
            let mut row = Row {
                id: plan,
                ret: pct(mean(&|m| m.rs)),
                median: crate::exits::median(all.iter().map(|m| pct(m.rs)).collect()),
                won: all.iter().filter(|m| m.rs > 0.0).count(),
                on_put: sum(&|m| m.rs) / put * 100.0,
                put: pct(mean(&|m| m.put)),
                cost: mean(&|m| m.cost),
                fall: pct(mean(&|m| m.fall)),
                deepest: pct(all.iter().map(|m| m.fall).fold(0.0, f64::max)),
                fall_on_put: sum(&|m| m.fall) / put * 100.0,
                stopped: all.iter().filter(|m| m.stopped).count(),
                orders: mean(&|m| m.orders as f64),
                charges: pct(mean(&|m| m.charges)),
                ..Row::default()
            };
            if k > 0 {
                let against = |f: &dyn Fn(&Made) -> f64| judge(&of.iter().map(|c| (c.0, pct(f(&c.1[k]) - f(&c.1[0])), false)).collect::<Vec<_>>(), if r == 1 { 6 } else { 12 });
                let (made, fall) = (against(&|m| m.rs), against(&|m| m.fall));
                (row.gap, row.ci90, row.halves) = (Some(made.gap), made.ci90, made.halves);
                (row.fall_gap, row.fall_ci90) = (Some(fall.gap), fall.ci90);
                judged.extend([made, fall]);
            }
            plans.push(row);
        }
        readings.push(Reading { id, n, young: cases.len() - n, plans });
    }
    let mut said = verdicts(&judged.iter().collect::<Vec<_>>()).into_iter();
    for row in readings.iter_mut().flat_map(|r| r.plans.iter_mut().skip(1)) {
        let word = |v: Option<&'static str>, up, down| match v.unwrap_or("few") {
            "up" => up,
            "down" => down,
            v => v,
        };
        row.verdict = word(said.next(), "higher", "lower");
        row.fall_verdict = word(said.next(), "larger", "smaller");
    }
    Built { planned: PLANNED, cases: cases.len(), readings }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn free() -> ChargesModel {
        ChargesModel { brokerage_pct: 0.0, delivery_brokerage_pct: 0.0, stt_delivery_pct: 0.0, exchange_pct: 0.0, sebi_per_crore: 0.0, stamp_delivery_pct: 0.0, dp_per_sell: 0.0, ..ChargesModel::default() }
    }

    /// A session a day from day 1000: each opens at the close before.
    fn bars(closes: &[f64]) -> Vec<DayBar> {
        let mut last = closes[0];
        closes
            .iter()
            .enumerate()
            .map(|(i, &c)| {
                let o = std::mem::replace(&mut last, c);
                DayBar { day: 1000 + i as i64, open: o, high: o.max(c) + 1.0, low: o.min(c) - 1.0, close: c, volume: 100.0 }
            })
            .collect()
    }

    fn go(plan: Plan, b: &[DayBar], stop: bool) -> Made {
        run(plan, b, 0, 100.0, Day::MAX, stop, &free())
    }

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-6, "{a} is not {b}");
    }

    #[test]
    fn one_buy_by_hand() {
        // 1,000 shares at 100: up to 120, down to 90, back to 110.
        let m = go(Plan::Once, &bars(&[100.0, 120.0, 90.0, 110.0]), false);
        assert_eq!((m.put, m.orders, m.stopped), (100_000.0, 1, false));
        near(m.rs, 10_000.0);
        near(m.fall, 30_000.0);
        near(m.cost, 0.0);
    }

    #[test]
    fn a_little_every_day_buys_forty_times_at_the_open() {
        // Flat at 100 for 40 sessions, then at 110: each buy after the first pays the slippage.
        let b = bars(&[vec![100.0; 41], vec![110.0; 5]].concat());
        let m = go(Plan::Daily, &b, false);
        assert_eq!(m.orders, 40);
        near(m.put, 100_000.0);
        let units = 25.0 + 39.0 * 2_500.0 / 100.1;
        near(m.rs, units * 110.0 - 100_000.0);
        // 40% at once and the rest over the next forty: 41 orders.
        let m = go(Plan::Both { above: false }, &b, false);
        assert_eq!(m.orders, 41);
        near(m.rs, (400.0 + 39.0 * 1_500.0 / 100.1 + 1_500.0 / 100.1) * 110.0 - 100_000.0);
        // A plan cut short by its horizon has put in what it had reached.
        near(run(Plan::Daily, &b, 0, 100.0, 1009, false, &free()).put, 25_000.0);
    }

    #[test]
    fn steps_are_seen_on_a_close_and_bought_at_the_next_open() {
        // 109.9 is no step; 110 is the first; 121 the second, bought at that close's next open.
        let mut b = bars(&[100.0, 109.9, 110.0, 121.0, 121.0, 130.0]);
        b[3].open = 115.0;
        let m = go(Plan::Steps, &b, false);
        assert_eq!((m.orders, m.put), (3, 100_000.0));
        near(m.rs, (400.0 + 30_000.0 / 115.115 + 30_000.0 / 121.121) * 130.0 - 100_000.0);
        // Never up 10%: 60% of the money never goes in. Both at once: one order.
        assert_eq!(go(Plan::Steps, &bars(&[100.0, 105.0, 109.0]), false).put, 40_000.0);
        let m = go(Plan::Steps, &bars(&[100.0, 125.0, 125.0]), false);
        assert_eq!((m.orders, m.put), (2, 100_000.0));
        // Seen on the last close: nothing known of the next open.
        assert_eq!(go(Plan::Steps, &bars(&[100.0, 125.0]), false).put, 40_000.0);
    }

    #[test]
    fn a_day_under_the_average_is_skipped_for_good() {
        // After closes of 100 (not under), 99 (under), 105 (over): the 2nd and 4th sessions buy, the 3rd does not.
        let m = go(Plan::Both { above: true }, &bars(&[100.0, 99.0, 105.0, 104.0]), false);
        assert_eq!((m.orders, m.put), (3, 43_000.0));
        assert_eq!(go(Plan::Both { above: false }, &bars(&[100.0, 99.0, 105.0, 104.0]), false).put, 44_500.0);
    }

    #[test]
    fn the_stop_is_under_the_average_paid_and_ends_the_buying() {
        // Average 100: 85 is the stop; sold at the next open, 80, less slippage.
        let mut b = bars(&[100.0, 85.0, 80.0, 200.0]);
        b[2].open = 80.0;
        let m = go(Plan::Once, &b, true);
        assert!(m.stopped);
        near(m.rs, 1_000.0 * 80.0 * 0.999 - 100_000.0);
        near(m.fall, -m.rs);
        // Bought lower too, the average is lower and 85 is no stop yet.
        let m = go(Plan::Both { above: false }, &bars(&[100.0, 90.0, 85.0, 84.9, 85.0]), true);
        assert!(!m.stopped);
        // Locked down: it waits, and buys nothing meanwhile.
        let mut b = bars(&[100.0, 84.0, 80.0, 78.0]);
        (b[2].open, b[2].high, b[2].low) = (80.0, 80.0, 80.0);
        b[3].open = 77.0;
        let m = go(Plan::Both { above: false }, &b, true);
        assert_eq!((m.stopped, m.orders), (true, 2));
        near(m.rs, (400.0 + 1_500.0 / 100.1) * 77.0 * 0.999 - 41_500.0);
        // On the last close: not sold.
        assert!(!go(Plan::Once, &bars(&[100.0, 85.0]), true).stopped);
    }

    #[test]
    fn a_day_that_cannot_be_bought_waits_for_the_next() {
        let mut b = bars(&[100.0, 105.0, 105.0, 105.0]);
        (b[1].open, b[1].high, b[1].low) = (105.0, 105.0, 105.0);
        let m = go(Plan::Daily, &b, false);
        assert_eq!((m.orders, m.put), (3, 10_000.0));
        near(m.rs, 25.0 * 105.0 + 7_500.0 / (105.0 * 1.001) * 105.0 - 10_000.0);
    }

    #[test]
    fn charges_are_an_order_s_each() {
        let model = ChargesModel { delivery_brokerage_pct: 3.0, delivery_brokerage_cap: 20.0, gst_pct: 0.0, ..free() };
        let b = bars(&[100.0; 60]);
        let of = |p| run(p, &b, 0, 100.0, Day::MAX, false, &model).charges;
        assert_eq!([of(Plan::Once), of(Plan::Daily)], [20.0, 800.0]);
    }

    #[test]
    fn nothing_after_the_horizon_or_ahead_of_a_day_is_read() {
        let mut b = bars(&(0..300).map(|i| 100.0 + ((i * 37) % 23) as f64).collect::<Vec<_>>());
        let end = b[200].day;
        let was: Vec<Made> = PLANS.iter().map(|p| run(p.1, &b, 0, 100.0, end, true, &free())).collect();
        b[201..].iter_mut().for_each(|x| (x.open, x.close) = (1.0, 1.0));
        assert_eq!(was, PLANS.iter().map(|p| run(p.1, &b, 0, 100.0, end, true, &free())).collect::<Vec<_>>());
        // Too young for a reading: not in it.
        let c = case(&b, 0, 100.0, [Some(b[125].day), None], &free());
        assert_eq!(c.made.each_ref().map(Option::is_some), [false, true, false]);
    }

    #[test]
    fn the_t_tail_is_the_tables() {
        for (t, df, p) in [(2.015, 5, 0.05), (2.571, 5, 0.025), (6.314, 1, 0.05), (1.96, 100_000, 0.025), (0.0, 7, 0.5)] {
            assert!((t_tail(t, df) - p).abs() < 2e-4, "{t} {df} {}", t_tail(t, df));
        }
    }

    /// 1,200 made-up cases over 10 years: `drift` a day and chance.
    fn market(drift: f64) -> Built {
        let mut seed = 9u64;
        let mut chance = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as f64 / (1u64 << 31) as f64 - 0.5
        };
        let cases: Vec<Case> = (0..1_200)
            .map(|i| {
                let mut px = 100.0;
                let closes: Vec<f64> = (0..260).map(|d| if d == 0 { 100.0 } else { px *= 1.0 + drift + chance() * 0.03; px }).collect();
                let mut b = bars(&closes);
                b.iter_mut().for_each(|b| b.day += i * 3);
                case(&b, 0, 100.0, [Some(b[125].day), Some(b[251].day)], &free())
            })
            .collect();
        report(&cases)
    }

    #[test]
    fn a_market_that_rises_and_one_that_falls_are_told_apart() {
        // Rising steadily: money kept back misses it, and falls less in rupees; paying up shows in the average price.
        let up = market(0.002);
        let held = &up.readings[2];
        assert_eq!((held.n, held.young), (1_200, 0));
        for row in &held.plans[1..] {
            assert_eq!(row.verdict, "lower", "{row:?}");
            assert!(row.cost > 0.0);
        }
        assert_eq!(held.plans[1].fall_verdict, "smaller");
        // Falling steadily: it is the other way round.
        let down = market(-0.002);
        assert!(down.readings[2].plans[1..].iter().all(|r| r.verdict == "higher" && r.fall_verdict == "smaller"));
        assert!(down.readings[2].plans[4].put < 60.0 && down.readings[2].plans[1].cost < 0.0);
        // Neither: no way in earns more by itself.
        let flat = market(0.0);
        assert!(flat.readings[2].plans[1..].iter().all(|r| r.verdict == "luck"), "{:?}", flat.readings[2]);
        // A few cases are not judged.
        assert_eq!(report(&[]).readings[0].plans.len(), 0);
    }
}
