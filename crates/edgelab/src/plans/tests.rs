//! The exits decided on the close and the account by hand; and histories as they really come: begun before the index,
//! ended early, with holes.

use tradoor_engine::charges::ChargesModel;

use super::account::{Order, Rules, Run, Script};
use super::trade::{Exit, INITIAL, Kind, Made, Trade};
use super::*;

fn free() -> ChargesModel {
    ChargesModel { brokerage_pct: 0.0, delivery_brokerage_pct: 0.0, stt_delivery_pct: 0.0, exchange_pct: 0.0, sebi_per_crore: 0.0, stamp_delivery_pct: 0.0, dp_per_sell: 0.0, ..ChargesModel::default() }
}

/// A session a day from `from`, each opening at the close before; ₹1,000 crore a day, so 0.1% slippage once 20 are known.
fn bars_from(from: Day, closes: &[f64]) -> Vec<DayBar> {
    let mut last = closes[0];
    closes
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            let o = std::mem::replace(&mut last, c);
            DayBar { day: from + i as i64, open: o, high: o.max(c) * 1.001, low: o.min(c) * 0.999, close: c, volume: 1e10 / c }
        })
        .collect()
}

/// 20 flat days, then these: the first of them is the day bought.
fn held(closes: &[f64]) -> Vec<DayBar> {
    bars_from(1000, &[vec![100.0; 20], closes.to_vec()].concat())
}

fn flat(n: usize) -> Calendar {
    Calendar::new(&bars_from(1000, &vec![1000.0; n]))
}

const BUY: usize = 20;
/// What 100 costs, bought and sold.
const IN: f64 = 100.1;
const OUT: f64 = 0.999;

fn go(b: &[DayBar], exit: Exit) -> (Trade, Made) {
    let market = flat(3000);
    let p = Path::new(b, &market);
    let t = trade::run_at(&p, BUY, b[BUY].open * (1.0 + p.slip(BUY)), exit, b.len() - 1);
    let m = trade::made(&p, &t, &market, &free()).unwrap();
    (t, m)
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} is not {b}");
}

/// Never by its second rule.
const NEVER: Kind = Kind::Trail(99.0);

/// Sold on this day after the buy, percent.
fn sold(b: &[DayBar], stop: f64, kind: Kind) -> Option<(usize, f64)> {
    let (t, m) = go(b, Exit { stop, kind });
    (t.left == 0.0).then_some((t.end - BUY, m.ret))
}

#[test]
fn stops_and_trails_by_hand() {
    // Bought at 100.1. 92.1 is not 8% under it, 92.0 is; sold at the next open, a gap down to 85.
    let mut b = held(&[100.0, 92.1, 92.0, 80.0, 80.0]);
    b[BUY + 3].open = 85.0;
    let (at, ret) = sold(&b, 8.0, NEVER).unwrap();
    assert_eq!(at, 3);
    near(ret, (85.0 * OUT / IN - 1.0) * 100.0);
    assert_eq!(sold(&b, 10.0, NEVER).map(|s| s.0), Some(4));
    assert_eq!(sold(&held(&[100.0, 92.0]), 8.0, NEVER), None, "seen on the last close: not sold");
    // The trail counts from the highest close: 150 less 20% is 120.
    let b = held(&[100.0, 150.0, 121.0, 120.0, 118.0]);
    assert_eq!([20.0, 30.0].map(|t| sold(&b, INITIAL, Kind::Trail(t)).map(|s| s.0)), [Some(4), None]);
    let t = go(&held(&[100.0, 85.0, 84.0]), Exit { stop: INITIAL, kind: Kind::Trail(20.0) }).0;
    assert_eq!((t.end - BUY, t.stopped), (2, true));
}

#[test]
fn an_average_and_the_cap_by_hand() {
    // Rising 1 a day for 60 days, then flat a little under: the close crosses its 50-day average only after having been over it.
    let up: Vec<f64> = (0..60).map(|i| 100.0 + i as f64).chain([130.0; 5]).collect();
    assert_eq!(sold(&held(&up), INITIAL, Kind::Under(50)).map(|s| s.0), Some(61));
    // Under it all along since the buy: not sold for that.
    let b = bars_from(1000, &[vec![100.0; 20], vec![95.0; 60]].concat());
    assert_eq!(sold(&b, INITIAL, Kind::Under(50)), None);
    // 504 sessions held, the buy's day the first; sold at the open after.
    assert_eq!(sold(&held(&vec![100.0; 600]), INITIAL, NEVER).map(|s| s.0), Some(504));
}

#[test]
fn locks_and_days_without_trades_wait() {
    let mut b = held(&[100.0, 80.0, 72.0, 65.0, 60.0]);
    let lock = |b: &mut DayBar| (b.open, b.high, b.low) = (b.close, b.close, b.close);
    lock(&mut b[BUY + 2]);
    b[BUY + 3].volume = 0.0;
    assert_eq!(sold(&b, 10.0, NEVER).map(|s| s.0), Some(4));
    // Locked up all day after the signal: bought on the next. None in ten days: not at all.
    let market = flat(3000);
    let mut b = held(&[105.0, 110.0, 111.0]);
    lock(&mut b[BUY]);
    assert_eq!(Path::new(&b, &market).buy_after(BUY - 1), Some(BUY + 1));
    b[BUY + 1].day += 20;
    b[BUY + 2].day += 20;
    assert_eq!(Path::new(&b, &market).buy_after(BUY - 1), None);
}

#[test]
fn a_result_is_set_against_the_same_money_in_nifty() {
    // NIFTY opens 1000 on the buy's day and 1100 on the sale's: +10%.
    let mut index = bars_from(1000, &[1000.0; 40]);
    index[BUY + 2].open = 1100.0;
    let market = Calendar::new(&index);
    let b = held(&[100.0, 80.0, 80.0]);
    let p = Path::new(&b, &market);
    let t = trade::run_at(&p, BUY, IN, Exit { stop: 8.0, kind: NEVER }, b.len() - 1);
    let m = trade::made(&p, &t, &market, &free()).unwrap();
    near(m.ret - m.over, 10.0);
    // Two halves put in on two days: each from its own.
    let mut index = bars_from(1000, &[1000.0; 40]);
    (index[BUY + 1].open, index[BUY + 1].close) = (2000.0, 2000.0);
    let market = Calendar::new(&index);
    let b = held(&[100.0, 100.0]);
    let p = Path::new(&b, &market);
    let t = Trade { fills: vec![trade::Fill { bar: BUY, units: 0.005, price: 100.0 }, trade::Fill { bar: BUY + 1, units: 0.005, price: 100.0 }], end: BUY + 1, left: 0.01, ..Trade::default() };
    let m = trade::made(&p, &t, &market, &free()).unwrap();
    near(m.ret, 0.0);
    near(m.over, -50.0);
    // The charges are each order's own; the depository's fixed sum is there once.
    let m = trade::made(&p, &t, &market, &ChargesModel { dp_per_sell: 1_000.0, delivery_brokerage_pct: 1.0, delivery_brokerage_cap: 20.0, ..free() }).unwrap();
    near(m.ret, -2.0 * 20.0 * 1.18 / 1_000.0);
}

// ---------------------------------------------------------------- the account

fn script(stock: u32, fills: &[(u32, f64, f64)], risk: f64) -> Script {
    Script { stock, risk, fills: fills.to_vec(), within: Vec::new(), gone: None, over: None }
}

fn account(scripts: &[Script], closes: &[(u32, u32, Vec<f32>)], n: usize) -> Run {
    account_as(scripts, closes, n, false, Order::Given)
}

fn account_as(scripts: &[Script], closes: &[(u32, u32, Vec<f32>)], n: usize, full: bool, order: Order) -> Run {
    let closes: Closes = closes.iter().map(|c| (c.0, (c.1, c.2.clone()))).collect();
    let days: Vec<Day> = (0..n as i64).map(|d| 20_000 + d).collect();
    account::run(scripts, &closes, &days, 0, n - 1, Rules { capital: 1_000_000.0, risk: 1.0, full }, order, &free())
}

#[test]
fn the_account_sizes_by_risk_and_adds_up() {
    // 1% of ₹10 lakh over a 10% stop: ₹1 lakh, 1,000 at 100. Sold at 120: ₹20,000 made.
    let r = account(&[script(1, &[(1, 0.01, 100.0), (3, -0.01, 120.0)], 10.0)], &[(1, 1, vec![110.0, 115.0, 120.0])], 5);
    assert_eq!(r.equity.iter().map(|e| e.1.round()).collect::<Vec<_>>(), [1e6, 1.01e6, 1.015e6, 1.02e6, 1.02e6]);
    assert_eq!((r.trades, r.won, r.passed), (1, 1, 0));
    // A 4% stop would be a quarter of it: a fifth at the most.
    let r = account(&[script(1, &[(1, 0.01, 100.0)], 4.0)], &[(1, 1, vec![110.0])], 3);
    near(r.equity[2].1, 1_020_000.0);
    near(r.invested, (0.0 + 2.0 * 220.0 / 1020.0) / 3.0 * 100.0);
    // Half sold, then the rest.
    let r = account(&[script(1, &[(0, 0.01, 100.0), (1, -0.005, 150.0), (2, -0.005, 130.0)], 10.0)], &[(1, 0, vec![100.0, 150.0, 130.0])], 4);
    near(r.equity[3].1, 1_000_000.0 + 500.0 * 50.0 + 500.0 * 30.0);
    // Money added on later days is of the plan made at the start.
    let r = account(&[script(1, &[(0, 0.004, 100.0), (1, 0.003, 200.0)], 10.0)], &[(1, 0, vec![200.0, 200.0])], 2);
    near(r.equity[1].1, 1_000_000.0 + 40_000.0);
    // A company gone: written out at its last close, its place free.
    let mut s = script(1, &[(0, 0.01, 100.0)], 10.0);
    s.gone = Some(1);
    let r = account(&[s], &[(1, 0, vec![100.0, 40.0])], 4);
    assert_eq!((r.trades, r.won, r.equity[3].1.round()), (1, 0, 940_000.0));
}

#[test]
fn ten_places_and_a_stock_is_held_once() {
    let closes: Vec<(u32, u32, Vec<f32>)> = (0..13).map(|s| (s, 0, vec![100.0, if s == 0 { 200.0 } else { 100.0 }])).collect();
    let mut list: Vec<Script> = (0..13).map(|s| script(s, &[(0, 0.01, 100.0)], 15.0)).collect();
    list.push(script(0, &[(1, 0.01, 200.0)], 15.0));
    let r = account(&list, &closes, 2);
    // The first, stock 0, is among them, and is not bought again on the second day.
    assert_eq!((r.passed, r.taken), (3, 10));
    near(r.equity[1].1, 1_000_000.0 + 1_000_000.0 / 15.0);
    near(r.positions, 10.0);
    // Too little cash left passes a signal over: five of a fifth each.
    let list: Vec<Script> = (0..6).map(|s| script(s, &[(0, 0.01, 100.0)], 5.0)).collect();
    assert_eq!(account(&list, &closes, 2).passed, 1);
}

/// 40% on day 0 and 60% on day 2 at a 5% stop: a fifth of the account, ₹80,000 and then ₹1,20,000, at 100 all along.
fn in_two(stock: u32) -> Script {
    script(stock, &[(0, 0.004, 100.0), (2, 0.006, 100.0)], 5.0)
}

#[test]
fn an_account_that_keeps_the_later_parts_money_buys_all_of_a_plan_or_none() {
    let closes: Vec<(u32, u32, Vec<f32>)> = (0..12).map(|s| (s, 0, vec![100.0; 6])).collect();
    let list: Vec<Script> = (0..8).map(in_two).collect();
    // As the cash goes: all eight begun with ₹6,40,000, and ₹3,60,000 left for the ₹9,60,000 of the second parts.
    let r = account(&list, &closes, 6);
    assert_eq!((r.taken, r.passed, r.first), (8, 0, [640_000.0; 2]));
    assert!((r.later[0] - 960_000.0).abs() < 1.0 && (358_000.0..=360_000.0).contains(&r.later[1]), "{:?}", r.later);
    // Kept for them: four whole plans, and a little under a fifth left over for the charges; both parts bought in full.
    let r = account_as(&list, &closes, 6, true, Order::Given);
    assert_eq!((r.taken, r.passed, r.short, r.first), (4, 4, 4, [320_000.0; 2]));
    assert!((r.later[0] - 480_000.0).abs() < 1.0 && (r.later[1] - 480_000.0).abs() < 1.0, "{:?}", r.later);
    // One buy the same way: whole or not at all, where the cash would have given the fifth a little less.
    let one: Vec<Script> = (0..6).map(|s| script(s, &[(0, 0.01, 100.0)], 5.0)).collect();
    let [r, cut] = [true, false].map(|full| account_as(&one, &closes, 6, full, Order::Given));
    assert_eq!((r.taken, r.short, r.first, r.later), (4, 2, [800_000.0; 2], [0.0; 2]));
    assert!(cut.taken == 5 && cut.first[1] < cut.first[0] - 900.0);
    // Passed over for want of a place is not for want of money.
    let small: Vec<Script> = (0..12).map(|s| script(s, &[(0, 0.01, 100.0)], 20.0)).collect();
    let r = account_as(&small, &closes, 6, true, Order::Given);
    assert_eq!((r.taken, r.passed, r.short), (10, 2, 0));
}

#[test]
fn money_kept_is_free_again_once_the_parts_can_come_no_more_or_the_trade_ends() {
    let closes: Vec<(u32, u32, Vec<f32>)> = (0..9).map(|s| (s, 0, vec![100.0; 8])).collect();
    let taken = |change: &dyn Fn(&mut Script), day: u32| {
        // Four begun on day 0 whose second part never comes; three more signals on `day`.
        let mut list: Vec<Script> = (0..4).map(|s| script(s, &[(0, 0.004, 100.0)], 5.0)).collect();
        list.iter_mut().for_each(change);
        list.extend((4..7).map(|s| script(s, &[(day, 0.01, 100.0)], 5.0)));
        account_as(&list, &closes, 8, true, Order::Given).taken - 4
    };
    assert_eq!(taken(&|_| {}, 3), 0, "still to come, as far as anybody knows");
    // Known at the close of day 2: free at the open of day 3, not before. ₹6,80,000 then: three fifths.
    assert_eq!([2, 3].map(|d| taken(&|s| s.over = Some(2), d)), [0, 3]);
    // Sold on day 3: its place and its money are there the same morning.
    let sold = |s: &mut Script| s.fills.push((3, -0.004, 100.0));
    assert_eq!([2, 3].map(|d| taken(&sold, d)), [0, 3]);
    // The company gone.
    assert_eq!([2, 3].map(|d| taken(&|s| s.gone = Some(2), d)), [0, 3]);
}

#[test]
fn later_parts_get_the_last_cash_by_chance_and_not_by_the_stock_s_number() {
    // Eight second parts for the money of three: which stock gets it shows in what it is worth the day after.
    let list: Vec<Script> = (0..8).map(in_two).collect();
    let winner = |seed: u64| {
        let ends: Vec<f64> = (0..8u32)
            .map(|up| {
                let closes: Vec<(u32, u32, Vec<f32>)> = (0..8).map(|s| (s, 0, vec![100.0, 100.0, 100.0, if s == up { 200.0 } else { 100.0 }])).collect();
                account_as(&list, &closes, 4, false, Order::Random(seed)).equity[3].1
            })
            .collect();
        ends.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0
    };
    let won: std::collections::BTreeSet<usize> = (1..=30).map(|s| winner(s * 7_919)).collect();
    assert!(won.len() > 4, "{won:?}");
}

#[test]
fn a_fall_and_the_time_under_a_high_by_hand() {
    let f = account::figures(&[(0, 100.0), (1, 120.0), (5, 90.0), (9, 119.0), (12, 130.0), (13, 125.0)]);
    assert_eq!((f.fall, f.under_days, f.total), (25.0, 8, 25.0));
}

// ---------------------------------------------------------------- whole markets

struct Made_ {
    stocks: Vec<(String, Vec<DayBar>)>,
    gone: Vec<(String, Vec<DayBar>)>,
    nifty: Vec<DayBar>,
}

fn info(s: &str) -> StockInfo {
    StockInfo { symbol: s.into(), ticker: s.trim_end_matches("_NS").into(), sector: None, industry: None }
}

impl DataSource for Made_ {
    fn stocks(&self) -> Vec<StockInfo> {
        self.stocks.iter().map(|s| info(&s.0)).collect()
    }
    fn daily(&self, symbol: &str) -> Vec<DayBar> {
        self.stocks.iter().find(|s| s.0 == symbol).map(|s| s.1.clone()).unwrap_or_default()
    }
    fn index_daily(&self) -> Vec<DayBar> {
        self.nifty.clone()
    }
    fn gone(&self, _: &AtomicBool) -> Vec<(StockInfo, Vec<DayBar>)> {
        self.gone.iter().map(|g| (info(&g.0), g.1.clone())).collect()
    }
    fn intraday(&self, _: &str, _: Day, _: Day) -> Vec<tradoor_core::Candle> {
        Vec::new()
    }
    fn index_intraday(&self, _: Day, _: Day) -> Vec<tradoor_core::Candle> {
        Vec::new()
    }
    fn quarters(&self, _: &str) -> Option<Vec<crate::data::Quarter>> {
        None
    }
    fn intraday_span(&self, _: &str) -> Option<(Day, Day)> {
        None
    }
}

/// Stocks moving with a market of their own and by chance; with `edge`, each also goes through long runs up and down of
/// that much a day, so that what has begun to rise goes on.
fn random_market(seed: u64, edge: f64, stocks: usize, days: usize) -> Made_ {
    let mut s = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut unit = move || {
        s ^= s >> 12;
        s ^= s << 25;
        s ^= s >> 27;
        (s.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    };
    let dates = crate::synth::weekdays(17_532, days);
    let common: Vec<f64> = (0..days).map(|_| 0.0004 + (unit() - 0.5) * 0.02).collect();
    let build = |closes: Vec<f64>| -> Vec<DayBar> { bars_from(0, &closes).into_iter().zip(&dates).map(|(b, d)| DayBar { day: *d, ..b }).collect() };
    let mut px = 10_000.0;
    let nifty = build(common.iter().map(|r| { px *= 1.0 + r; px }).collect());
    let stocks = (0..stocks)
        .map(|k| {
            let (mut px, mut up, mut rest) = (100.0 + unit() * 400.0, unit() > 0.5, (unit() * 400.0) as usize);
            let closes = common
                .iter()
                .map(|r| {
                    if rest == 0 {
                        (up, rest) = (!up, 200 + (unit() * 400.0) as usize);
                    }
                    rest -= 1;
                    px *= 1.0 + r + if up { edge } else { -edge } + (unit() - 0.5) * 0.05;
                    px
                })
                .collect();
            (format!("S{k}_NS"), build(closes))
        })
        .collect();
    Made_ { stocks, gone: Vec::new(), nifty }
}

fn both(m: &Made_, cancel: &AtomicBool) -> [Result<RunResult, RunError>; 2] {
    [crate::config::Mode::EntryPlan, crate::config::Mode::Parts].map(|mode| crate::run::run(m, &RunConfig { mode, ..RunConfig::default() }, cancel, &|_| {}))
}

#[test]
fn histories_as_they_come_are_read_without_falling_over() {
    // The index begins four years after some stocks.
    let mut m = setups::coiled(21, 0.004, 0.006, 80, 3_000);
    m.nifty.drain(..1_000);
    let end = m.nifty.last().unwrap().day;
    for (k, (_, b)) in m.stocks.iter_mut().enumerate() {
        match k % 12 {
            // Listed late, ended early, away for months, on days the index has none of.
            0 => drop(b.drain(..1_900)),
            1 => b.truncate(2_400),
            2 => drop(b.drain(2_200..2_260)),
            3 => b.iter_mut().skip(2_000).step_by(50).for_each(|b| b.day += 1),
            // Zeros, no numbers, a day twice.
            4 => b.iter_mut().step_by(97).for_each(|b| (b.open, b.volume) = (0.0, 0.0)),
            5 => b.iter_mut().step_by(89).for_each(|b| (b.close, b.high) = (f64::NAN, 0.0)),
            6 => b.iter_mut().step_by(83).for_each(|b| (b.low, b.volume) = (f64::NAN, f64::NAN)),
            7 => b.truncate(30),
            _ => {}
        }
        b.sort_by_key(|b| b.day);
    }
    m.stocks.push(("NONE_NS".into(), Vec::new()));
    m.nifty.iter_mut().step_by(61).for_each(|b| b.open = 0.0);
    m.nifty.iter_mut().skip(7).step_by(307).for_each(|b| b.close = 0.0);
    m.gone = setups::coiled(22, 0.004, 0.006, 20, 3_000).stocks;
    m.gone.iter_mut().for_each(|(s, b)| {
        s.insert(0, 'G');
        b.retain(|b| b.day < end - 900);
    });
    let [setups, parts] = both(&m, &AtomicBool::new(false)).map(|r| r.unwrap());
    let (setups, parts) = (setups.entry_plan.unwrap(), parts.parts.unwrap());
    assert_eq!((setups.stocks, setups.gone, parts.stocks, parts.gone), (101, 20, 101, 20));
    assert!(setups.rows[0].trades > 30 && parts.rows[0].trades == setups.rows[0].trades);
    // Every figure is a number: one that is not is written as null, and does not come back as one.
    assert!(serde_json::from_str::<super::setups::SetupsResult>(&serde_json::to_string(&setups).unwrap()).is_ok());
    assert!(serde_json::from_str::<super::parts::PartsResult>(&serde_json::to_string(&parts).unwrap()).is_ok());
    // Stopped; and too little of NIFTY: said, not run.
    assert!(both(&m, &AtomicBool::new(true)).iter().all(|r| r.as_ref().err() == Some(&RunError::Cancelled)));
    m.nifty.drain(..1_700);
    assert!(both(&m, &AtomicBool::new(false)).iter().all(|r| matches!(r, Err(RunError::NoData(e)) if e.contains("two and a half years"))));
}

mod mine;
mod parts;
mod setups;
mod track;
mod winners;
