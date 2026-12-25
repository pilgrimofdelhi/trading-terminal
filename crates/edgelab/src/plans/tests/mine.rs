//! His own way out by hand: each rule on bars made for it, the fills never better than the day gave, and the account that
//! sells in the day.

use super::super::mine::{self, Deal, Out, Sold, Why};
use super::*;

/// A bar after the 20 flat days, which are 100 each: open, high, low, close.
type Bar4 = [f64; 4];

fn days(of: &[Bar4]) -> Vec<DayBar> {
    let mut b = held(&vec![100.0; of.len()]);
    for (b, d) in b[BUY..].iter_mut().zip(of) {
        (b.open, b.high, b.low, b.close) = (d[0], d[1], d[2], d[3]);
    }
    b
}

const STOPS: [f64; 4] = [3.0, 5.0, 8.0, 15.0];

/// Bought at the open of `buy`.
fn from(p: &Path, buy: usize, stop: f64, last: usize) -> Sold {
    mine::sell_at(p, buy, p.bars[buy].open * (1.0 + p.slip(buy)), stop, last, true)
}

fn sell(b: &[DayBar], stop: f64) -> Sold {
    let market = flat(3000);
    from(&Path::new(b, &market), BUY, stop, b.len() - 1)
}

/// The sales: days after the buy, percent of the first shares, price.
fn sales(t: &Sold) -> Vec<(usize, f64, f64)> {
    let r = |v: f64| (v * 1e6).round() / 1e6;
    t.deals[1..].iter().map(|d| (d.fill.bar - BUY, r(-d.fill.units / t.deals[0].fill.units * 100.0), r(d.fill.price))).collect()
}

fn result(b: &[DayBar], t: &Sold, model: &ChargesModel) -> Out {
    let market = flat(3000);
    mine::outcome(&Path::new(b, &market), BUY, t, &market, model).unwrap()
}

fn r6(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

#[test]
fn a_stop_fills_at_its_price_in_the_day_or_at_a_gap_s_open() {
    // Bought at 100.1: 3% under is 97.097. Touched on the third day: sold there less slippage, not at the close.
    let b = days(&[[100.0, 101.0, 99.0, 100.0], [100.0, 101.0, 97.1, 100.0], [100.0, 100.0, 95.0, 99.0], [99.0; 4]]);
    let t = sell(&b, 3.0);
    assert_eq!((sales(&t), t.why, t.left), (vec![(2, 100.0, r6(IN * 0.97 * OUT))], Why::Stop, 0.0));
    // Opened under it: the open, however far.
    let b = days(&[[100.0; 4], [90.0, 99.0, 88.0, 98.0], [98.0; 4]]);
    assert_eq!(sales(&sell(&b, 3.0)), [(1, 100.0, r6(90.0 * OUT))]);
}

#[test]
fn the_day_of_the_buy_counts() {
    let b = days(&[[100.0, 102.0, 96.0, 101.0], [101.0; 4]]);
    let t = sell(&b, 3.0);
    let o = result(&b, &t, &free());
    assert_eq!((sales(&t)[0].0, t.why, o.wait, o.days), (0, Why::Stop, 0, 0.0));
    assert!((o.ret as f64 - (0.97 * OUT - 1.0) * 100.0).abs() < 1e-4, "{}", o.ret);
    // Its high counts as well.
    let b = days(&[[100.0, 141.0, 99.0, 139.0], [139.0; 4]]);
    assert_eq!(sales(&sell(&b, 3.0))[0], (0, 25.0, r6(IN * 1.4)));
}

#[test]
fn a_quarter_at_each_target_both_in_a_day_or_at_a_gap() {
    // +40% is 140.14, +50% is 150.15, off 100.1. One day for each, then the 50-day average.
    let run = [[100.0; 4], [100.0, 141.0, 100.0, 140.0], [140.0, 151.0, 140.0, 150.0], [150.0, 150.0, 100.0, 101.0], [103.0; 4]];
    let mut b = bars_from(1000, &[100.0; 65]);
    b[60..].iter_mut().zip(run).for_each(|(b, d)| (b.open, b.high, b.low, b.close) = (d[0], d[1], d[2], d[3]));
    let market = flat(3000);
    let t = from(&Path::new(&b, &market), 60, 3.0, b.len() - 1);
    // Down to 101, under an average of 101.8: the half left goes at the open after, 103.
    let mut far = t.clone();
    far.deals.iter_mut().for_each(|d| d.fill.bar -= 60 - BUY);
    assert_eq!((sales(&far), t.why), (vec![(1, 25.0, r6(IN * 1.4)), (2, 25.0, r6(IN * 1.5)), (4, 50.0, r6(103.0 * OUT))], Why::Average));
    // Both in one day; a limit pays no slippage.
    let b = days(&[[100.0; 4], [100.0, 160.0, 100.0, 155.0], [155.0; 4]]);
    let t = sell(&b, 3.0);
    assert_eq!(sales(&t), [(1, 25.0, r6(IN * 1.4)), (1, 25.0, r6(IN * 1.5))]);
    assert!(t.deals[1..].iter().all(|d| d.limit && d.within) && t.why == Why::Held && r6(t.left * IN) == 0.5);
    // Opened over the first: the open; the second in the day.
    let b = days(&[[100.0; 4], [145.0, 152.0, 144.0, 150.0], [150.0; 4]]);
    let t = sell(&b, 3.0);
    assert_eq!(sales(&t), [(1, 25.0, 145.0), (1, 25.0, r6(IN * 1.5))]);
    assert_eq!([t.deals[1].within, t.deals[2].within], [false, true]);
}

#[test]
fn a_bar_with_both_is_the_stop_s_unless_the_open_decided() {
    let b = days(&[[100.0; 4], [100.0, 145.0, 90.0, 120.0], [120.0; 4]]);
    let t = sell(&b, 5.0);
    assert_eq!((sales(&t), t.why), (vec![(1, 100.0, r6(IN * 0.95 * OUT))], Why::Stop));
    // Opened over the first target, then fell to the stop: the quarter was sold before; the second target is not known to have been.
    let b = days(&[[100.0; 4], [142.0, 151.0, 90.0, 120.0], [120.0; 4]]);
    let t = sell(&b, 5.0);
    assert_eq!(sales(&t), [(1, 25.0, 142.0), (1, 75.0, r6(IN * 0.95 * OUT))]);
    // The stop stays where it was after a target: the rest goes at the first price's.
    let b = days(&[[100.0; 4], [100.0, 141.0, 100.0, 140.0], [130.0, 130.0, 94.0, 110.0], [110.0; 4]]);
    assert_eq!(sales(&sell(&b, 5.0))[1], (2, 75.0, r6(IN * 0.95 * OUT)));
}

#[test]
fn a_stock_locked_down_is_sold_when_it_can_be() {
    // Gapped to the lower limit and locked two days, a day without trades, then open: wherever that is.
    let mut b = days(&[[100.0; 4], [80.0; 4], [64.0; 4], [64.0; 4], [70.0, 99.0, 69.0, 98.0], [98.0; 4]]);
    b[BUY + 3].volume = 0.0;
    let t = sell(&b, 4.0);
    assert_eq!((sales(&t), t.why), (vec![(4, 100.0, r6(70.0 * OUT))], Why::Stop));
    // Locked to the end: still held, at the last close.
    let t = sell(&b[..BUY + 3], 4.0);
    assert_eq!((t.deals.len(), t.why, t.end - BUY), (1, Why::Held, 2));
}

#[test]
fn a_close_under_the_fifty_day_average_sells_from_the_buy_on() {
    let long: Vec<f64> = vec![100.0; 60];
    let go = |b: &[DayBar]| {
        let market = flat(3000);
        let t = from(&Path::new(b, &market), 60, 15.0, b.len() - 1);
        (t.why, t.end)
    };
    // 80 days at 100, a rise to 112 in the day, back under the average: 99 on a close.
    let b = |high: f64| {
        let mut b = bars_from(1000, &[&long[..], &[100.0, 112.0, 99.0, 98.5, 98.5]].concat());
        b[61].high = high;
        (b[62].open, b[62].high) = (105.0, 105.0);
        b
    };
    assert_eq!(go(&b(112.0)), (Why::Early, 63));
    // A close under it on the day bought is enough.
    let mut c = bars_from(1000, &[&long[..], &[98.0, 97.0]].concat());
    c[60].open = 100.0;
    assert_eq!(go(&c), (Why::Early, 61));
    // After +40% it is no longer an early sale.
    assert_eq!(go(&b(145.0)).0, Why::Average);
}

#[test]
fn a_split_s_prices_are_its_adjusted_ones() {
    // The same bars at a fifth: the same trades, in percent.
    let b = days(&[[100.0; 4], [100.0, 141.0, 100.0, 140.0], [140.0, 151.0, 140.0, 150.0], [150.0, 150.0, 90.0, 104.0], [103.0; 4]]);
    let mut fifth = b.clone();
    fifth.iter_mut().for_each(|b| (b.open, b.high, b.low, b.close, b.volume) = (b.open / 5.0, b.high / 5.0, b.low / 5.0, b.close / 5.0, b.volume * 5.0));
    for m in STOPS {
        let (a, z) = (result(&b, &sell(&b, m), &free()), result(&fifth, &sell(&fifth, m), &free()));
        assert!((a.ret - z.ret).abs() < 1e-4 && a.why == z.why);
    }
}

#[test]
fn a_result_s_cost_best_gain_and_what_came_after() {
    // Up to 130 in the day, sold by the stop at 5% under: best +29.87%, all of it and more given back.
    let mut b = days(&vec![[100.0; 4]; 300]);
    (b[BUY + 1].high, b[BUY + 2].low) = (130.0, 90.0);
    b[BUY + 2 + 252].high = 141.0;
    let t = sell(&b, 5.0);
    let o = result(&b, &t, &free());
    near(o.best as f64, ((130.0f64 / IN - 1.0) * 100.0) as f32 as f64);
    assert_eq!((o.later, o.wait), (Some(true), 2));
    // A day later is out of the year.
    (b[BUY + 254].high, b[BUY + 255].high) = (100.0, 141.0);
    assert_eq!(result(&b, &t, &free()).later, Some(false));
    // Not a year old: not known.
    let market = flat(BUY + 200);
    assert_eq!(mine::outcome(&Path::new(&b[..BUY + 200], &market), BUY, &t, &market, &free()).unwrap().later, None);
    // Bought 0.1% over the open and sold 0.1% under the stop: that, and nothing else, is the cost without charges.
    assert!((o.cost as f64 - (0.1 / 1.001 + 0.95 * 0.1)).abs() < 1e-4, "{}", o.cost);
    let dear = result(&b, &t, &ChargesModel { delivery_brokerage_pct: 1.0, delivery_brokerage_cap: 20.0, ..free() });
    assert!((dear.cost - o.cost - (o.ret - dear.ret)).abs() < 1e-4 && dear.cost > o.cost);
    // The high of the day the stop took it is not known to have come before.
    let b = days(&[[100.0; 4], [100.0, 139.0, 90.0, 95.0], [95.0; 4]]);
    assert_eq!(result(&b, &sell(&b, 5.0), &free()).best, 0.0);
}

/// Every sale of a random market could have been made: a stop or a market sale no higher than the open or the stop, a
/// target at its price or a better open that the day reached; nothing sold twice, nothing after the end.
#[test]
fn no_fill_is_better_than_the_day_gave() {
    let m = random_market(7, 0.002, 12, 900);
    let market = Calendar::new(&m.nifty);
    let mut seen = [0usize; 3];
    for (_, b) in &m.stocks {
        let p = Path::new(b, &market);
        for buy in (300..860).step_by(13) {
            for rule in STOPS {
                let id = rule;
                let t = from(&p, buy, rule, b.len() - 1);
                let paid = t.deals[0].fill.price;
                let stop = paid * (1.0 - rule / 100.0);
                let mut left = t.deals[0].fill.units;
                assert!(paid > b[buy].open);
                for (k, Deal { fill, limit, within }) in t.deals.iter().enumerate().skip(1) {
                    let day = &b[fill.bar];
                    let goal = paid * if (left / t.deals[0].fill.units - 1.0).abs() < 1e-9 { 1.4 } else { 1.5 };
                    if *limit {
                        assert!(if *within { (fill.price - goal).abs() < 1e-9 && day.high >= goal } else { fill.price == day.open && day.open >= goal }, "{id}");
                        seen[0] += 1;
                    } else {
                        assert!(k == t.deals.len() - 1 && fill.price < day.open.min(if *within { stop } else { f64::MAX }), "{id}");
                        assert!(!*within || day.low <= stop);
                        seen[1 + *within as usize] += 1;
                    }
                    left += fill.units;
                    assert!(left > -1e-12 && fill.bar <= t.end);
                }
                assert!((left - t.left).abs() < 1e-12);
                // Read no further than told.
                let cut = (buy + 40).min(b.len() - 1);
                let mut other = b.clone();
                other[cut + 1..].iter_mut().for_each(|b| (b.open, b.high, b.low, b.close) = (1.0, 1.0, 1.0, 1.0));
                assert_eq!(from(&p, buy, rule, cut), from(&Path::new(&other, &market), buy, rule, cut));
            }
        }
    }
    assert!(seen.iter().all(|n| *n > 50), "{seen:?}");
}

#[test]
fn the_account_sells_in_the_day_and_uses_the_money_the_next() {
    // Bought and stopped on one day; a second stock the same morning has no use of that money.
    let day = |s: Script, within: &[bool]| Script { within: within.to_vec(), ..s };
    let closes: Vec<(u32, u32, Vec<f32>)> = (1..=7).map(|s| (s, 0, vec![100.0; 4])).collect();
    let first = day(script(1, &[(1, 0.01, 100.0), (1, -0.01, 95.0)], 5.0), &[false, true]);
    let r = account(std::slice::from_ref(&first), &closes, 4);
    // 20% of ten lakh, 5% of it lost.
    assert_eq!((r.trades, r.won, r.equity[1].1.round(), r.equity[3].1.round()), (1, 0, 990_000.0, 990_000.0));
    let mut list = vec![first];
    list.extend((2..=6).map(|s| day(script(s, &[(1, 0.01, 100.0)], 5.0), &[false])));
    list.push(day(script(7, &[(2, 0.01, 100.0)], 5.0), &[false]));
    let r = account(&list, &closes, 4);
    // Five of a fifth each fill the first morning; the sixth waits for no one; the money of the first is there on the second.
    assert_eq!((r.trades, r.passed), (1, 1));
    // A quarter at a target in the day, the rest at a later open.
    let s = day(script(1, &[(0, 0.01, 100.0), (1, -0.0025, 140.0), (2, -0.0075, 120.0)], 10.0), &[false, true, false]);
    let r = account(&[s], &[(1, 0, vec![100.0, 130.0, 120.0])], 4);
    near(r.equity[1].1, 1_000_000.0 + 250.0 * 40.0 + 750.0 * 30.0);
    near(r.equity[3].1, 1_000_000.0 + 250.0 * 40.0 + 750.0 * 20.0);
}
