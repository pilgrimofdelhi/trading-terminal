//! Each entry, exit, buy back, way of building and the account by hand; nothing read ahead; markets with an edge
//! planted and with none; and histories as they really come: begun before the index, ended early, with holes.

use tradoor_engine::charges::ChargesModel;

use super::account::Run;
use super::trade::{Exit, INITIAL, Kind, Made, Trade};
use super::*;
use crate::building::Plan;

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

fn go(b: &[DayBar], plan: Plan, exit: Exit, back: bool) -> (Trade, Made) {
    let market = flat(3000);
    let p = Path::new(b, &market);
    let t = trade::run(&p, BUY, plan, exit, back, b.len() - 1);
    let m = trade::made(&p, &t, &market, &free()).unwrap();
    (t, m)
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} is not {b}");
}

/// Sold on the bar after the one-buy signal at this open, percent.
fn sold(b: &[DayBar], id: &str) -> Option<(usize, f64)> {
    let (t, m) = go(b, Plan::Once, EXITS[exit_at(id)].1, false);
    (t.left == 0.0).then_some((t.end - BUY, m.ret))
}

#[test]
fn stops_trails_and_targets_by_hand() {
    // Bought at 100.1. 92.1 is not 8% under it, 92.0 is; sold at the next open, a gap down to 85.
    let mut b = held(&[100.0, 92.1, 92.0, 80.0, 80.0]);
    b[BUY + 3].open = 85.0;
    assert_eq!(sold(&b, "stop8").map(|s| s.0), Some(3));
    near(sold(&b, "stop8").unwrap().1, (85.0 * OUT / IN - 1.0) * 100.0);
    assert_eq!(sold(&b, "stop10").map(|s| s.0), Some(4));
    assert_eq!(sold(&held(&[100.0, 92.0]), "stop8"), None, "seen on the last close: not sold");
    // The trail counts from the highest close: 150 less 20% is 120.
    let b = held(&[100.0, 150.0, 121.0, 120.0, 118.0]);
    assert_eq!([sold(&b, "trail20").map(|s| s.0), sold(&b, "trail30").map(|s| s.0)], [Some(4), None]);
    // +25% of the price paid is 125.125; +50% 150.15.
    let b = held(&[100.0, 125.0, 125.2, 151.0, 160.0, 160.0]);
    assert_eq!([sold(&b, "target25").map(|s| s.0), sold(&b, "target50").map(|s| s.0)], [Some(3), Some(4)]);
    // Every one that is no stop has a 15% one.
    let b = held(&[100.0, 85.0, 84.0]);
    for (id, e) in EXITS.iter().filter(|e| !e.0.starts_with("trail") && !e.0.starts_with("stop")) {
        assert_eq!((e.stop, sold(&b, id).map(|s| s.0)), (Some(INITIAL), Some(2)), "{id}");
    }
}

#[test]
fn half_is_sold_and_the_rest_trails_from_the_high() {
    // 151: half at the next open, 151; the high 200; 140 is 30% under it: the rest at the open after, 140.
    let b = held(&[100.0, 151.0, 200.0, 141.0, 140.0, 139.0]);
    let (t, m) = go(&b, Plan::Once, EXITS[exit_at("half50")].1, false);
    assert_eq!((t.fills.len(), t.end - BUY, t.left), (3, 5, 0.0));
    near(m.ret, ((151.0 + 140.0) / 2.0 * OUT / IN - 1.0) * 100.0);
    // The first stop is gone once half is sold: 80 is not 30% under 151... 105.7 is where it goes.
    let b = held(&[100.0, 151.0, 110.0, 84.0, 84.0]);
    assert_eq!(go(&b, Plan::Once, EXITS[exit_at("half50")].1, false).0.end - BUY, 4);
}

#[test]
fn averages_time_and_the_cap_by_hand() {
    // Rising 1 a day for 60 days, then flat a little under: the close crosses its 50-day average only after having been over it.
    let up: Vec<f64> = (0..60).map(|i| 100.0 + i as f64).chain([130.0; 5]).collect();
    assert_eq!(sold(&held(&up), "avg50").map(|s| s.0), Some(61));
    // Under it all along since the buy: not sold for that.
    let b = bars_from(1000, &[vec![100.0; 20], vec![95.0; 60]].concat());
    assert_eq!(sold(&b, "avg50"), None);
    // 126 sessions held: seen on the 126th close, the buy's day the first; sold at the 127th's open.
    let long = held(&vec![100.0; 600]);
    assert_eq!([sold(&long, "time6").map(|s| s.0), sold(&long, "time12").map(|s| s.0), sold(&long, "stop15").map(|s| s.0)], [Some(126), Some(252), Some(504)]);
}

#[test]
fn locks_and_days_without_trades_wait() {
    let mut b = held(&[100.0, 80.0, 72.0, 65.0, 60.0]);
    let lock = |b: &mut DayBar| (b.open, b.high, b.low) = (b.close, b.close, b.close);
    lock(&mut b[BUY + 2]);
    b[BUY + 3].volume = 0.0;
    assert_eq!(sold(&b, "stop10").map(|s| s.0), Some(4));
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
fn a_buy_back_is_one_and_only_over_the_first_price_in_time() {
    let stop = EXITS[exit_at("stop10")].1;
    // Stopped on the 90, sold at 90; 100 is not over the 100.1 first paid, 101 is: bought at the next open, 101; stopped again: no third.
    let b = held(&[100.0, 90.0, 95.0, 100.0, 101.0, 120.0, 90.0, 90.0, 130.0, 130.0]);
    let (t, m) = go(&b, Plan::Once, stop, true);
    assert_eq!((t.fills.len(), t.back, t.stopped, t.end - BUY), (4, true, true, 7));
    near(m.ret, (90.0 * OUT / IN - 1.0 + 90.0 * OUT / (101.0 * 1.001) - 1.0) * 100.0);
    // Two days in, two days out of the market in between, two in: only those in it count.
    assert_eq!((m.days, m.put), (4.0, 100.0));
    assert_eq!(go(&b, Plan::Once, stop, false).0.fills.len(), 2);
    // Over it only after 126 sessions: too late; on the 126th still in time.
    let late = |n: usize| [vec![100.0, 90.0], vec![90.0; n], vec![101.0; 5]].concat();
    assert_eq!([126, 127].map(|n| go(&held(&late(n)), Plan::Once, stop, true).0.back), [true, false]);
}

#[test]
fn the_ways_to_build_put_the_money_in_as_told() {
    let hold = Exit { stop: None, kind: Kind::Nothing };
    let calm = held(&[100.0; 60]);
    let orders = |plan| go(&calm, plan, hold, false).0.fills.len();
    assert_eq!([orders(Plan::Once), orders(Plan::Daily), orders(Plan::Both { above: false }), orders(Plan::Steps)], [1, 40, 41, 1]);
    near(go(&calm, Plan::Steps, hold, false).1.put, 40.0);
    // 10% over the first price, 110.11, then 20%, 120.12: a third of the rest each at the opens after.
    let b = held(&[100.0, 110.0, 111.0, 121.0, 130.0]);
    let (t, m) = go(&b, Plan::Steps, hold, false);
    assert_eq!(t.fills.iter().map(|f| f.bar - BUY).collect::<Vec<_>>(), [0, 3, 4]);
    near(m.ret, (0.4 / IN + 0.3 / (111.0 * 1.001) + 0.3 / (121.0 * 1.001)) * 13_000.0 - 100.0);
    // Days under the average are skipped for good.
    assert_eq!(go(&held(&[100.0, 99.0, 105.0, 104.0]), Plan::Both { above: true }, hold, false).0.fills.len(), 2, "the first close is under what was paid, slippage and all");
    // The stop is under the average, and nothing is bought once it is seen.
    let (t, _) = go(&held(&[100.0, 90.0, 80.0, 80.0, 80.0]), Plan::Daily, EXITS[exit_at("stop15")].1, false);
    assert_eq!((t.left, t.end - BUY), (0.0, 3));
}

#[test]
fn a_result_is_set_against_the_same_money_in_nifty() {
    // NIFTY opens 1000 on the buy's day and 1100 on the sale's: +10%.
    let mut index = bars_from(1000, &[1000.0; 40]);
    index[BUY + 2].open = 1100.0;
    let market = Calendar::new(&index);
    let b = held(&[100.0, 80.0, 80.0]);
    let p = Path::new(&b, &market);
    let t = trade::run(&p, BUY, Plan::Once, EXITS[0].1, false, b.len() - 1);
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

// ---------------------------------------------------------------- entries

fn seen(b: &[DayBar], entry: u8) -> Vec<usize> {
    let market = Calendar::new(&bars_from(b[0].day, &vec![1000.0; (b[b.len() - 1].day - b[0].day) as usize + 1]));
    let scan = entries::scan(0, "A_NS", &Path::new(b, &market), &market);
    entries::settle(vec![scan], &market).iter().filter(|s| s.entry == entry).map(|s| s.bar as usize).collect()
}

/// 300 days rising slowly to about 200, so every average is under the price.
fn rising() -> Vec<f64> {
    (0..300).map(|i| 100.0 * 1.0025f64.powi(i)).collect()
}

#[test]
fn a_pullback_touches_the_50_day_and_closes_back_over_the_20_day() {
    let up = rising();
    let top = up[299];
    // The 50-day is about 6% under the top. Down in ten days to it, then back up.
    let dip = |low: f64| [up.clone(), (1..=10).map(|i| top * (1.0 - (1.0 - low) * i as f64 / 10.0)).collect(), vec![top * 0.95, top * 0.985, top * 0.99]].concat();
    let b = bars_from(1000, &dip(0.93));
    let hit = seen(&b, 1);
    assert_eq!(hit.len(), 1, "{hit:?}");
    let i = hit[0];
    let avg = |i: usize, n: usize| b[i + 1 - n..=i].iter().map(|b| b.close).sum::<f64>() / n as f64;
    assert!(b[i].close > avg(i, 20) && b[i - 1].close <= avg(i - 1, 20) && (300..i).any(|j| b[j].low <= avg(j, 50) * 1.03));
    assert_eq!(seen(&b[..=i], 1), [i], "known on the day");
    assert!(seen(&b[..i], 1).is_empty());
    // A dip that stays well over the 50-day is none: rising fast, that is 14% under the top.
    let fast: Vec<f64> = (0..300).map(|i| 100.0 * 1.006f64.powi(i)).collect();
    let high = fast[299];
    let shallow = [fast, (1..=5).map(|i| high * (1.0 - 0.01 * i as f64)).collect(), vec![high * 0.99; 3]].concat();
    let b = bars_from(1000, &shallow);
    assert!((300..305).any(|i| b[i].close < b[i - 19..=i].iter().map(|b| b.close).sum::<f64>() / 20.0) && seen(&b, 1).is_empty());
    // Nor one with no 52-week high in 60 sessions.
    let old = [up.clone(), vec![top * 0.97; 70], (1..=10).map(|i| top * (0.97 - 0.004 * i as f64)).collect(), vec![top * 0.99]].concat();
    assert!(!seen(&bars_from(1000, &old), 1).contains(&(old.len() - 1)));
    // Twenty sessions sooner there was: the same dip counts.
    let sooner = [up.clone(), vec![top * 0.97; 40], (1..=10).map(|i| top * (0.97 - 0.004 * i as f64)).collect(), vec![top * 0.99]].concat();
    assert!(seen(&bars_from(1000, &sooner), 1).contains(&(sooner.len() - 1)));
}

#[test]
fn doubled_in_a_year_counts_once_in_a_quarter() {
    // +0.3% a day is +113% in 252: the first close at which it is known is the first signal, the next 64 sessions on.
    let b = bars_from(1000, &(0..400).map(|i| 100.0 * 1.003f64.powi(i)).collect::<Vec<_>>());
    // Every day passes, so there is never a stretch of 63 without: one signal.
    assert_eq!(seen(&b, 2), [252]);
    assert!(seen(&bars_from(1000, &(0..400).map(|i| 100.0 * 1.0027f64.powi(i)).collect::<Vec<_>>()), 2).is_empty(), "+97%");
    // A pause of 64 sessions, still double, and a new high: another.
    let mut c: Vec<f64> = (0..260).map(|i| 100.0 * 1.004f64.powi(i)).collect();
    let top = c[259];
    c.extend(vec![top * 0.99; 64]);
    c.push(top * 1.01);
    assert_eq!(seen(&bars_from(1000, &c), 2), [252, 324]);
}

#[test]
fn a_breakout_needs_the_base_the_day_before_the_volume_and_a_close_over_it() {
    // Up, then 40 days in a 5% range: a flat base. Then a close over its high on more volume than any down day's.
    let mut c = rising();
    let top = c[299];
    c.extend((0..40).map(|i| top * if i % 2 == 0 { 0.97 } else { 0.99 }));
    c.push(top * 1.03);
    let mut b = bars_from(1000, &c);
    b[340].volume *= 3.0;
    assert_eq!(seen(&b, 3).last(), Some(&340));
    let mut quiet = b.clone();
    quiet[340].volume /= 9.0;
    assert!(!seen(&quiet, 3).contains(&340), "no volume");
    let mut under = b.clone();
    under[320].high = top * 1.05;
    assert!(!seen(&under, 3).contains(&340), "not over the base's high");
    // Not liquid: none of any kind.
    b.iter_mut().for_each(|b| b.volume /= 1e4);
    assert!((0..=4).all(|e| seen(&b, e).is_empty()));
}

#[test]
fn nothing_is_read_ahead_by_any_entry_or_exit() {
    let m = random_market(3, 0.0, 6, 700);
    let market = Calendar::new(&m.nifty);
    for (_, b) in &m.stocks {
        let cut = 600;
        let of = |b: &[DayBar]| {
            let p = Path::new(b, &market);
            entries::settle(vec![entries::scan(0, "X", &p, &market)], &market).into_iter().filter(|s| s.bar < cut as u32).map(|s| (s.entry, s.bar)).collect::<Vec<_>>()
        };
        let mut other = b.clone();
        other[cut..].iter_mut().for_each(|b| (b.open, b.high, b.low, b.close, b.volume) = (1.0, 1.0, 1.0, 1.0, 1.0));
        assert_eq!(of(b), of(&other));
        assert_eq!(of(b), of(&b[..cut]));
        let (p, q) = (Path::new(b, &market), Path::new(&other, &market));
        for buy in (300..590).step_by(37) {
            for (id, e) in EXITS {
                for (_, plan) in PLANS {
                    assert_eq!(trade::run(&p, buy, plan, e, true, cut - 1), trade::run(&q, buy, plan, e, true, cut - 1), "{id}");
                }
            }
        }
    }
}

// ---------------------------------------------------------------- the account

fn script(stock: u32, fills: &[(u32, f64, f64)], risk: f64) -> Script {
    Script { stock, moves: None, risk, fills: fills.to_vec(), within: Vec::new(), gone: None }
}

fn account(scripts: &[Script], closes: &[(u32, u32, Vec<f32>)], n: usize, idle: f64) -> Run {
    let closes: Closes = closes.iter().map(|c| (c.0, (c.1, c.2.clone()))).collect();
    let days: Vec<Day> = (0..n as i64).map(|d| 20_000 + d).collect();
    account::run(scripts, &closes, &days, 0, n - 1, Rules { capital: 1_000_000.0, risk: 1.0, idle }, Order::Strongest, &free())
}

#[test]
fn the_account_sizes_by_risk_and_adds_up() {
    // 1% of ₹10 lakh over a 10% stop: ₹1 lakh, 1,000 at 100. Sold at 120: ₹20,000 made.
    let r = account(&[script(1, &[(1, 0.01, 100.0), (3, -0.01, 120.0)], 10.0)], &[(1, 1, vec![110.0, 115.0, 120.0])], 5, 0.0);
    assert_eq!(r.equity.iter().map(|e| e.1.round()).collect::<Vec<_>>(), [1e6, 1.01e6, 1.015e6, 1.02e6, 1.02e6]);
    assert_eq!((r.trades, r.won, r.passed), (1, 1, 0));
    // A 4% stop would be a quarter of it: a fifth at the most.
    let r = account(&[script(1, &[(1, 0.01, 100.0)], 4.0)], &[(1, 1, vec![110.0])], 3, 0.0);
    near(r.equity[2].1, 1_020_000.0);
    near(r.invested, (0.0 + 2.0 * 220.0 / 1020.0) / 3.0 * 100.0);
    // Half sold, then the rest.
    let r = account(&[script(1, &[(0, 0.01, 100.0), (1, -0.005, 150.0), (2, -0.005, 130.0)], 10.0)], &[(1, 0, vec![100.0, 150.0, 130.0])], 4, 0.0);
    near(r.equity[3].1, 1_000_000.0 + 500.0 * 50.0 + 500.0 * 30.0);
    // Money added on later days is of the plan made at the start.
    let r = account(&[script(1, &[(0, 0.004, 100.0), (1, 0.003, 200.0)], 10.0)], &[(1, 0, vec![200.0, 200.0])], 2, 0.0);
    near(r.equity[1].1, 1_000_000.0 + 40_000.0);
    // Cash at 6% a year.
    near(account(&[], &[], 252, 6.0).equity[251].1, 1_000_000.0 * (1.0f64 + 0.06 / 252.0).powi(252));
    // A company gone: written out at its last close, its place free.
    let mut s = script(1, &[(0, 0.01, 100.0)], 10.0);
    s.gone = Some(1);
    let r = account(&[s], &[(1, 0, vec![100.0, 40.0])], 4, 0.0);
    assert_eq!((r.trades, r.won, r.equity[3].1.round()), (1, 0, 940_000.0));
}

#[test]
fn ten_places_go_to_the_strongest_and_a_stock_is_held_once() {
    let closes: Vec<(u32, u32, Vec<f32>)> = (0..13).map(|s| (s, 0, vec![100.0, if s == 12 { 200.0 } else { 100.0 }])).collect();
    let moves = |s: u32| Some(tradoor_engine::strength::Moves { pct: [0.0; 3], scaled: [s as f64; 3] });
    let mut list: Vec<Script> = (0..13).map(|s| Script { moves: moves(s), ..script(s, &[(0, 0.01, 100.0)], 15.0) }).collect();
    list.push(script(12, &[(1, 0.01, 200.0)], 15.0));
    let r = account(&list, &closes, 2, 0.0);
    assert_eq!(r.passed, 3);
    // The strongest, stock 12, is among them, and is not bought again on the second day.
    near(r.equity[1].1, 1_000_000.0 + 1_000_000.0 / 15.0);
    // Too little cash left passes a signal over: five of a fifth each.
    let list: Vec<Script> = (0..6).map(|s| script(s, &[(0, 0.01, 100.0)], 5.0)).collect();
    assert_eq!(account(&list, &closes, 2, 0.0).passed, 1);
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
    older: usize,
}

fn info(s: &str) -> StockInfo {
    StockInfo { symbol: s.into(), ticker: s.trim_end_matches("_NS").into(), sector: None, industry: None }
}

impl DataSource for Made_ {
    fn stocks(&self) -> Vec<StockInfo> {
        self.stocks.iter().map(|s| info(&s.0)).collect()
    }
    fn daily(&self, symbol: &str) -> Vec<DayBar> {
        let first = self.nifty[self.older].day;
        self.joined(symbol).into_iter().filter(|b| b.day >= first).collect()
    }
    fn index_daily(&self) -> Vec<DayBar> {
        self.nifty[self.older..].to_vec()
    }
    fn joined(&self, symbol: &str) -> Vec<DayBar> {
        self.stocks.iter().find(|s| s.0 == symbol).map(|s| s.1.clone()).unwrap_or_default()
    }
    fn index_joined(&self) -> Vec<DayBar> {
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
    Made_ { stocks, gone: Vec::new(), nifty, older: 0 }
}

fn answer(m: &Made_) -> PlansResult {
    let r = run(m, &RunConfig { mode: crate::config::Mode::Plans, ..RunConfig::default() }, &AtomicBool::new(false), &|_| {}).unwrap();
    r.plans.unwrap()
}

#[test]
fn a_planted_edge_is_found_and_holds_up() {
    let r = answer(&random_market(11, 0.0025, 150, 2_100));
    let c = r.choice.as_ref().unwrap();
    assert_eq!(c.verdict, "held", "{c:?}");
    assert!(c.nifty.gap > 0.0 && c.random.gap > 0.0 && c.tried > 40, "{c:?}");
    let trend = &r.entries[0];
    assert!(trend.spans.iter().any(|s| s.against.as_ref().unwrap().verdict == "up"), "{trend:?}");
    // The account of it beats the index's in the later part, and is told beside the others.
    assert_eq!(r.accounts.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["chosen", "plain", "control"]);
    assert!(r.accounts[0].later.figures.a_year > r.indices[0].later.as_ref().unwrap().a_year);
    assert!(r.accounts.iter().all(|a| a.later.trades > 0 && a.whole.luck_a_year[0] <= a.whole.luck_a_year[2] && (a.id != "control" || (a.whole.luck_a_year[0]..=a.whole.luck_a_year[2]).contains(&a.whole.figures.a_year)) && a.whole.invested <= 100.0));
    // The tables whole, and each trade in one place.
    assert_eq!((r.entries.len(), r.exits.len(), r.backs.len(), r.builds.len()), (5, 5, 8, 5));
    for (e, x) in r.entries.iter().zip(&r.exits) {
        assert!(x.rows.len() == EXITS.len() && x.rows.iter().all(|r| r.sum.n == e.n && r.against.is_some() == (e.id != "control" && r.id != "stop15")));
    }
    // It goes through the wire and back.
    let back: PlansResult = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
    assert_eq!((back.choice.unwrap().verdict, back.exits.len()), (c.verdict.clone(), 5));
}

#[test]
fn the_best_of_random_markets_does_not_hold_up() {
    for seed in 1..=8 {
        let r = answer(&random_market(seed, 0.0, 60, 2_100));
        let c = r.choice.unwrap();
        assert_ne!(c.verdict, "held", "{seed}: {c:?}");
        let clear = r.entries.iter().flat_map(|e| &e.spans).filter(|s| s.against.as_ref().is_some_and(|g| g.verdict == "up")).count();
        assert_eq!(clear, 0, "{seed}");
    }
}

#[test]
fn a_choice_uses_nothing_of_the_later_part() {
    let mut m = random_market(5, 0.001, 50, 1_800);
    let was = answer(&m);
    let split = crate::data::parse_day(&was.split).unwrap();
    // Every price of the later part turned round.
    for (_, b) in m.stocks.iter_mut() {
        let at = b[b.partition_point(|b| b.day < split) - 1].close;
        for x in b.iter_mut().filter(|b| b.day >= split) {
            (x.open, x.high, x.low, x.close) = (at * at / x.open, at * at / x.low, at * at / x.high, at * at / x.close);
        }
    }
    let now = answer(&m);
    let (a, b) = (was.choice.unwrap(), now.choice.unwrap());
    assert_eq!((&a.entry, &a.exit, &a.build, &a.learnt), (&b.entry, &b.exit, &b.build, &b.learnt));
    assert_ne!(a.later, b.later);
}

#[test]
fn histories_as_they_come_are_read_without_falling_over() {
    // 22 years: the index begins four years after some stocks; the store's own part is the last 2,000 sessions.
    let mut m = random_market(21, 0.001, 40, 5_600);
    m.nifty.drain(..1_000);
    m.older = 2_600;
    let end = m.nifty.last().unwrap().day;
    for (k, (_, b)) in m.stocks.iter_mut().enumerate() {
        match k % 8 {
            // Listed late, ended early, away for months, on days the index has none of.
            0 => drop(b.drain(..4_000)),
            1 => b.truncate(5_000),
            2 => drop(b.drain(4_200..4_350)),
            3 => b.iter_mut().skip(4_000).step_by(50).for_each(|b| b.day += 1),
            // Zeros, no numbers, a day twice.
            4 => b.iter_mut().step_by(97).for_each(|b| (b.open, b.volume) = (0.0, 0.0)),
            5 => b.iter_mut().step_by(89).for_each(|b| (b.close, b.high) = (f64::NAN, 0.0)),
            6 => b.iter_mut().step_by(83).for_each(|b| (b.low, b.volume) = (f64::NAN, f64::NAN)),
            _ => b.truncate(30),
        }
        b.sort_by_key(|b| b.day);
    }
    m.stocks.push(("NONE_NS".into(), Vec::new()));
    m.nifty.iter_mut().step_by(61).for_each(|b| b.open = 0.0);
    m.nifty.iter_mut().skip(7).step_by(307).for_each(|b| b.close = 0.0);
    let mut lost = random_market(22, 0.001, 6, 5_600).stocks;
    lost.iter_mut().for_each(|(s, b)| {
        s.insert(0, 'G');
        b.retain(|b| b.day < end - 900);
    });
    m.gone = lost;
    let r = answer(&m);
    assert_eq!((r.stocks, r.gone), (47, 6));
    assert!(r.entries.iter().any(|e| e.gone > 0) && r.entries[0].n > 0);
    let e = r.earlier.as_ref().unwrap();
    assert!(e.entries[0].n > 0 && e.to < r.from && e.entries[0].spans.iter().all(|s| s.against.is_none()));
    // Every figure is a number: one that is not is written as null, and does not come back as one.
    assert!(serde_json::from_str::<PlansResult>(&serde_json::to_string(&r).unwrap()).is_ok());
    // Too little of NIFTY: said, not run.
    m.older = m.nifty.len() - 300;
    assert!(matches!(run(&m, &RunConfig { mode: crate::config::Mode::Plans, ..RunConfig::default() }, &AtomicBool::new(false), &|_| {}), Err(RunError::NoData(_))));
    assert_eq!(run(&m, &RunConfig { mode: crate::config::Mode::Plans, ..RunConfig::default() }, &AtomicBool::new(true), &|_| {}).err(), Some(RunError::NoData("the test needs two and a half years of NIFTY 50's days, and this server has 299 sessions".into())));
}

#[test]
fn a_run_can_be_stopped() {
    let m = random_market(2, 0.0, 30, 900);
    let stop = AtomicBool::new(false);
    let out = run(&m, &RunConfig { mode: crate::config::Mode::Plans, ..RunConfig::default() }, &stop, &|p| {
        if p.phase == "exits" {
            stop.store(true, Ordering::Relaxed);
        }
    });
    assert_eq!(out.err(), Some(RunError::Cancelled));
}

mod mine;
mod setups;
mod track;
mod parts;
