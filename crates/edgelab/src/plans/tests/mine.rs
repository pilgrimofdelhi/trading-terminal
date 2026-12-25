//! My exit plan by hand: each rule on bars made for it, the fills never better than the day gave, the draws, the
//! account that sells in the day, and markets with an edge planted and with none.

use super::super::mine::{self, Deal, From, Mine, Out, STOPS, Sold, Way, Why, ways};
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

fn with(stop: f64, touch: bool, from: From) -> Mine {
    Mine { stop, touch, from }
}

fn his(stop: f64) -> Mine {
    with(stop, true, From::Buy)
}

fn sell(b: &[DayBar], m: Mine) -> Sold {
    let market = flat(3000);
    mine::sell(&Path::new(b, &market), BUY, m, b.len() - 1)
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
    let t = sell(&b, his(3.0));
    assert_eq!((sales(&t), t.why, t.left), (vec![(2, 100.0, r6(IN * 0.97 * OUT))], Why::Stop, 0.0));
    // Opened under it: the open, however far.
    let b = days(&[[100.0; 4], [90.0, 99.0, 88.0, 98.0], [98.0; 4]]);
    assert_eq!(sales(&sell(&b, his(3.0))), [(1, 100.0, r6(90.0 * OUT))]);
    // On the close: the first bar's close is over it, the second's under; sold at the open after.
    let b = days(&[[100.0, 100.0, 95.0, 99.0], [99.0, 99.0, 90.0, 96.0], [94.0, 99.0, 94.0, 99.0]]);
    assert_eq!(sales(&sell(&b, with(3.0, false, From::Buy))), [(2, 100.0, r6(94.0 * OUT))]);
    assert_eq!(sales(&sell(&b, his(3.0)))[0].0, 0);
}

#[test]
fn the_day_of_the_buy_counts() {
    let b = days(&[[100.0, 102.0, 96.0, 101.0], [101.0; 4]]);
    let t = sell(&b, his(3.0));
    let o = result(&b, &t, &free());
    assert_eq!((sales(&t)[0].0, t.why, o.wait, o.days), (0, Why::Stop, 0, 0.0));
    assert!((o.ret as f64 - (0.97 * OUT - 1.0) * 100.0).abs() < 1e-4, "{}", o.ret);
    // Its high counts as well.
    let b = days(&[[100.0, 141.0, 99.0, 139.0], [139.0; 4]]);
    assert_eq!(sales(&sell(&b, his(3.0)))[0], (0, 25.0, r6(IN * 1.4)));
}

#[test]
fn a_quarter_at_each_target_both_in_a_day_or_at_a_gap() {
    // +40% is 140.14, +50% is 150.15, off 100.1. One day for each, then the 50-day average.
    let run = [[100.0; 4], [100.0, 141.0, 100.0, 140.0], [140.0, 151.0, 140.0, 150.0], [150.0, 150.0, 100.0, 101.0], [103.0; 4]];
    let mut b = bars_from(1000, &[100.0; 65]);
    b[60..].iter_mut().zip(run).for_each(|(b, d)| (b.open, b.high, b.low, b.close) = (d[0], d[1], d[2], d[3]));
    let market = flat(3000);
    let t = mine::sell(&Path::new(&b, &market), 60, his(3.0), b.len() - 1);
    // Down to 101, under an average of 101.8: the half left goes at the open after, 103.
    let mut far = t.clone();
    far.deals.iter_mut().for_each(|d| d.fill.bar -= 60 - BUY);
    assert_eq!((sales(&far), t.why), (vec![(1, 25.0, r6(IN * 1.4)), (2, 25.0, r6(IN * 1.5)), (4, 50.0, r6(103.0 * OUT))], Why::Average));
    // Both in one day; a limit pays no slippage.
    let b = days(&[[100.0; 4], [100.0, 160.0, 100.0, 155.0], [155.0; 4]]);
    let t = sell(&b, his(3.0));
    assert_eq!(sales(&t), [(1, 25.0, r6(IN * 1.4)), (1, 25.0, r6(IN * 1.5))]);
    assert!(t.deals[1..].iter().all(|d| d.limit && d.within) && t.why == Why::Held && r6(t.left * IN) == 0.5);
    // Opened over the first: the open; the second in the day.
    let b = days(&[[100.0; 4], [145.0, 152.0, 144.0, 150.0], [150.0; 4]]);
    let t = sell(&b, his(3.0));
    assert_eq!(sales(&t), [(1, 25.0, 145.0), (1, 25.0, r6(IN * 1.5))]);
    assert_eq!([t.deals[1].within, t.deals[2].within], [false, true]);
}

#[test]
fn a_bar_with_both_is_the_stop_s_and_counted_unless_the_open_decided() {
    let b = days(&[[100.0; 4], [100.0, 145.0, 90.0, 120.0], [120.0; 4]]);
    let t = sell(&b, his(5.0));
    assert_eq!((sales(&t), t.both, t.why), (vec![(1, 100.0, r6(IN * 0.95 * OUT))], 1, Why::Stop));
    // Opened over the first target, then fell to the stop: the quarter was sold before; the second target is not known to have been.
    let b = days(&[[100.0; 4], [142.0, 151.0, 90.0, 120.0], [120.0; 4]]);
    let t = sell(&b, his(5.0));
    assert_eq!((sales(&t), t.both), (vec![(1, 25.0, 142.0), (1, 75.0, r6(IN * 0.95 * OUT))], 1));
    // The stop stays where it was after a target: the rest goes at the first price's.
    let b = days(&[[100.0; 4], [100.0, 141.0, 100.0, 140.0], [130.0, 130.0, 94.0, 110.0], [110.0; 4]]);
    assert_eq!(sales(&sell(&b, his(5.0)))[1], (2, 75.0, r6(IN * 0.95 * OUT)));
}

#[test]
fn a_stock_locked_down_is_sold_when_it_can_be() {
    // Gapped to the lower limit and locked two days, a day without trades, then open: wherever that is.
    let mut b = days(&[[100.0; 4], [80.0; 4], [64.0; 4], [64.0; 4], [70.0, 99.0, 69.0, 98.0], [98.0; 4]]);
    b[BUY + 3].volume = 0.0;
    let t = sell(&b, his(4.0));
    assert_eq!((sales(&t), t.why), (vec![(4, 100.0, r6(70.0 * OUT))], Why::Stop));
    // Locked to the end: still held, at the last close.
    let t = sell(&b[..BUY + 3], his(4.0));
    assert_eq!((t.deals.len(), t.why, t.end - BUY), (1, Why::Held, 2));
    // Locked down over the stop: nothing asked for.
    assert_eq!(sell(&days(&[[100.0; 4], [97.0; 4], [97.0; 4]]), with(4.0, true, From::Targets)).why, Why::Held);
}

#[test]
fn the_fifty_day_rule_begins_when_told() {
    let long: Vec<f64> = vec![100.0; 60];
    // 80 days at 100, a rise to 115 in the day, back under the average: 99 on a close.
    let b = |high: f64| {
        let mut b = bars_from(1000, &[&long[..], &[100.0, 112.0, 99.0, 98.5, 98.5]].concat());
        b[61].high = high;
        (b[62].open, b[62].high) = (105.0, 105.0);
        b
    };
    let go = |b: &[DayBar], from: From| {
        let market = flat(3000);
        let t = mine::sell(&Path::new(b, &market), 60, with(15.0, true, from), b.len() - 1);
        (t.why, t.end)
    };
    let of = |high: f64| [From::Buy, From::Up(10.0), From::Up(20.0), From::Targets].map(|f| go(&b(high), f));
    let (sold, not) = ((Why::Early, 63), (Why::Held, 64));
    assert_eq!(of(112.0), [sold, sold, not, not]);
    assert_eq!(of(120.2), [sold, sold, sold, not]);
    assert_eq!(of(110.0), [sold, not, not, not], "110.11 is 10% over the price paid");
    // From the buy on: a close under it on the day bought is enough.
    let mut c = bars_from(1000, &[&long[..], &[98.0, 97.0]].concat());
    c[60].open = 100.0;
    assert_eq!(go(&c, From::Buy), (Why::Early, 61));
    // After +40% it is no longer an early sale.
    let mut c = b(145.0);
    c[62].close = 99.0;
    assert_eq!(go(&c, From::Buy).0, Why::Average);
    assert_eq!(go(&c, From::Targets).0, Why::Held);
    c[61].high = 151.0;
    assert_eq!(go(&c, From::Targets), (Why::Average, 63));
}

#[test]
fn a_split_s_prices_are_its_adjusted_ones() {
    // The same bars at a fifth: the same trades, in percent.
    let b = days(&[[100.0; 4], [100.0, 141.0, 100.0, 140.0], [140.0, 151.0, 140.0, 150.0], [150.0, 150.0, 90.0, 104.0], [103.0; 4]]);
    let mut fifth = b.clone();
    fifth.iter_mut().for_each(|b| (b.open, b.high, b.low, b.close, b.volume) = (b.open / 5.0, b.high / 5.0, b.low / 5.0, b.close / 5.0, b.volume * 5.0));
    for (_, w) in ways() {
        let Way::Mine(m) = w else { continue };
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
    let t = sell(&b, with(5.0, true, From::Targets));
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
    assert_eq!(result(&b, &sell(&b, his(5.0)), &free()).best, 0.0);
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
            for (id, w) in ways() {
                let Way::Mine(rule) = w else { continue };
                let t = mine::sell(&p, buy, rule, b.len() - 1);
                let paid = t.deals[0].fill.price;
                let stop = paid * (1.0 - rule.stop / 100.0);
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
                assert_eq!(mine::sell(&p, buy, rule, cut), mine::sell(&Path::new(&other, &market), buy, rule, cut));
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
    let r = account(std::slice::from_ref(&first), &closes, 4, 0.0);
    // 20% of ten lakh, 5% of it lost.
    assert_eq!((r.trades, r.won, r.equity[1].1.round(), r.equity[3].1.round()), (1, 0, 990_000.0, 990_000.0));
    let mut list = vec![first];
    list.extend((2..=6).map(|s| day(script(s, &[(1, 0.01, 100.0)], 5.0), &[false])));
    list.push(day(script(7, &[(2, 0.01, 100.0)], 5.0), &[false]));
    let r = account(&list, &closes, 4, 0.0);
    // Five of a fifth each fill the first morning; the sixth waits for no one; the money of the first is there on the second.
    assert_eq!((r.trades, r.passed), (1, 1));
    // A quarter at a target in the day, the rest at a later open.
    let s = day(script(1, &[(0, 0.01, 100.0), (1, -0.0025, 140.0), (2, -0.0075, 120.0)], 10.0), &[false, true, false]);
    let r = account(&[s], &[(1, 0, vec![100.0, 130.0, 120.0])], 4, 0.0);
    near(r.equity[1].1, 1_000_000.0 + 250.0 * 40.0 + 750.0 * 30.0);
    near(r.equity[3].1, 1_000_000.0 + 250.0 * 40.0 + 750.0 * 20.0);
}

#[test]
fn only_strong_stocks_in_an_uptrend_are_drawn_once_a_year_each() {
    let m = random_market(9, 0.003, 60, 1_500);
    let market = Calendar::new(&m.nifty);
    let seen = |upto: usize| m.stocks.iter().map(|(_, b)| mine::scan(&Path::new(&b[..upto], &market), &market)).collect::<Vec<_>>();
    let d = mine::draw(seen(1_500), &market);
    assert!(d.draws.len() > 500);
    let mut last: std::collections::HashMap<(u32, u8, u32), i64> = Default::default();
    for x in &d.draws {
        for (place, entry) in [(Some(x.strong), 0u8), (x.random, 1)] {
            let Some(place) = place else { continue };
            let s = d.signals[place as usize];
            let b = &m.stocks[s.stock as usize].1;
            let i = s.bar as usize;
            assert_eq!((s.entry, s.day), (entry, b[i].day));
            let at = market.at(s.day).unwrap() as i64;
            if let Some(was) = last.insert((x.list, entry, s.stock), at) {
                assert!(at - was >= 252);
            }
            if entry == 0 {
                let avg = |n: usize| b[i + 1 - n..=i].iter().map(|b| b.close).sum::<f64>() / n as f64;
                let top = b[i + 1 - 252..=i].iter().map(|b| b.high).fold(0.0, f64::max);
                assert!(b[i].close > avg(50) && avg(50) > avg(200) && b[i].close >= 0.75 * top);
            }
        }
    }
    // The strongest fifth and no more, and nothing of a later day in it.
    let all: usize = seen(1_500).iter().map(|s| s.liquid.len()).sum();
    assert!(d.signals.iter().filter(|s| s.entry == 0).count() < all / 5);
    let early = mine::draw(seen(1_000), &Calendar::new(&m.nifty[..1_000]));
    let day = |d: &mine::Drawn, k: usize| (d.draws[k].list, d.signals[d.draws[k].strong as usize].day, d.signals[d.draws[k].strong as usize].stock);
    let n = d.draws.iter().take_while(|x| x.list == 0 && d.signals[x.strong as usize].day < m.nifty[998].day).count();
    assert!(n > 20 && (0..n).all(|k| day(&d, k) == day(&early, k)));
}

pub(super) fn mine_of(m: &Made_) -> mine::MineResult {
    run(m, crate::config::Mode::ExitPlan)
}

fn run(m: &Made_, mode: crate::config::Mode) -> mine::MineResult {
    crate::run::run(m, &RunConfig { mode, ..RunConfig::default() }, &AtomicBool::new(false), &|_| {}).unwrap().exit_plan.unwrap()
}

#[test]
fn a_planted_edge_is_found() {
    let r = mine_of(&random_market(11, 0.0035, 150, 2_100));
    let names: Vec<String> = ways().into_iter().map(|w| w.0).collect();
    assert_eq!(r.rows.iter().map(|x| x.id.clone()).collect::<Vec<_>>(), names);
    let of = |id: &str| r.rows.iter().find(|x| x.id == id).unwrap();
    // Long runs up: the strong go on. Every exit earns over NIFTY, and the 50-day average over random stocks.
    assert!(r.rows.iter().all(|x| x.nifty.verdict == "up"));
    let up = |id: &str| of(id).against_random.verdict == "up";
    assert!(up("avg50") && ["from10_3", "from10_4", "from10_5", "from10_6"].into_iter().all(up));
    // Runs that end for good: the 50-day rule from the start is better than one that waits for +50%, stop by stop.
    assert!(r.rows.iter().filter(|x| x.id.starts_with("after50")).all(|x| x.against_plan.as_ref().is_some_and(|g| g.verdict == "down")));
    // A wider stop is touched less; every figure is of the same trades.
    let his: Vec<&mine::Row> = r.rows[..STOPS.len()].iter().collect();
    assert!(his.windows(2).all(|w| w[0].stopped >= w[1].stopped && w[0].trades == w[1].trades && w[0].all.n == w[1].all.n));
    for x in &r.rows {
        assert!((x.before.n + x.after.n - x.all.n).abs() < 1e-9 && x.lists[0] <= x.all.ret && x.all.ret <= x.lists[1]);
        assert!(x.soon <= x.stopped && x.hit50 <= x.hit40 && x.round <= x.big && x.cost > 0.0);
        assert_eq!((x.early.is_some(), x.against200.is_none(), x.against_plan.is_some()), (!["avg200", "avg50", "trail20", "time12"].contains(&x.id.as_str()), x.id == "avg200", x.id.starts_with("from") || x.id.starts_with("after")));
    }
    // The account: a fifth at the most decides the size of the tight stops.
    let a = |id: &str, risk: f64| r.accounts.iter().find(|a| a.id == id && a.risk == risk).unwrap();
    assert_eq!((a("day3", 1.0).size, a("day3", 1.0).taken, a("day3", 1.0).capped), (20.0, 0.6, true));
    assert_eq!((a("day5", 1.0).size, a("day5", 1.0).capped, a("day6", 1.0).capped), (20.0, false, false));
    assert!((a("day4", 0.5).taken - 0.5).abs() < 1e-9 && r.accounts.len() == 16);
    assert!(r.accounts.iter().all(|a| a.whole.a_year[0] <= a.whole.a_year[1] && a.whole.worst_fall >= a.whole.fall[2] && a.lost.is_none_or(|l| l > a.taken * 0.99)));
}

/// Stocks that move with a market and by chance alone, each day's range walked in sixty steps: a day that touches a stop
/// does so on a price that was there.
fn walked(seed: u64, stocks: usize, days: usize) -> Made_ {
    const STEPS: usize = 60;
    let mut m = random_market(seed, 0.0, 0, days);
    let mut s = seed.wrapping_mul(0x2545_f491_4f6c_dd1d) | 1;
    let mut unit = move || {
        s ^= s >> 12;
        s ^= s << 25;
        s ^= s >> 27;
        (s.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    };
    let moves: Vec<f64> = m.nifty.windows(2).map(|w| w[1].close / w[0].close).collect();
    m.stocks = (0..stocks)
        .map(|k| {
            let mut px = 100.0 + unit() * 400.0;
            let bars = m.nifty.iter().enumerate().map(|(i, n)| {
                // The market's own move is overnight.
                px *= if i > 0 { moves[i - 1] } else { 1.0 };
                let (open, mut high, mut low) = (px, px, px);
                for _ in 0..STEPS {
                    px *= 1.0 + (unit() - 0.5) * 0.009;
                    (high, low) = (high.max(px), low.min(px));
                }
                DayBar { day: n.day, open, high, low, close: px, volume: 1e10 / px }
            });
            (format!("S{k}_NS"), bars.collect())
        })
        .collect();
    // NIFTY's day is its night too: what is bought at an open is set against it from there.
    m.nifty.iter_mut().for_each(|b| b.open = b.close);
    m
}

#[test]
fn chance_is_called_luck_and_its_costs_are_a_loss() {
    let mut gross = Vec::new();
    for seed in 1..=3 {
        let r = mine_of(&walked(seed, 120, 2_100));
        let good: Vec<&str> = r.rows.iter().flat_map(|x| [&x.nifty, &x.against_random].map(|g| (x, g))).filter(|(_, g)| g.verdict == "up").map(|(x, _)| x.id.as_str()).collect();
        assert!(good.is_empty(), "{seed}: {good:?}");
        gross.push(r.rows[..mine::HIS].iter().map(|x| [x.all.over, x.cost]).collect::<Vec<_>>());
    }
    // Nothing to earn: over NIFTY his four stops lose, and what they lose is what they cost.
    for k in 0..mine::HIS {
        let of = |i: usize| gross.iter().map(|g| g[k][i]).sum::<f64>() / gross.len() as f64;
        assert!(of(0) < 0.0 && (of(0) + of(1)).abs() < 0.25, "{k} {gross:?}");
    }
}

#[test]
fn companies_gone_and_histories_with_holes_are_read() {
    let mut m = random_market(21, 0.002, 60, 2_000);
    let end = m.nifty.last().unwrap().day;
    let mut lost = random_market(22, 0.002, 20, 2_000).stocks;
    lost.iter_mut().for_each(|(s, b)| {
        s.insert(0, 'G');
        b.retain(|b| b.day < end - 500);
    });
    m.gone = lost;
    for (k, (_, b)) in m.stocks.iter_mut().enumerate() {
        match k % 6 {
            0 => drop(b.drain(..900)),
            1 => drop(b.drain(1_100..1_180)),
            2 => b.iter_mut().step_by(97).for_each(|b| (b.open, b.volume) = (0.0, 0.0)),
            3 => b.iter_mut().step_by(89).for_each(|b| (b.close, b.high) = (f64::NAN, 0.0)),
            4 => b.iter_mut().skip(1_000).step_by(50).for_each(|b| b.day += 1),
            _ => {}
        }
        b.sort_by_key(|b| b.day);
    }
    let r = mine_of(&m);
    assert_eq!((r.stocks, r.gone, r.looked), (80, 20, true));
    assert!(r.split.as_str() >= "2024-01-01" && r.rows[0].before.n > 0.0 && r.rows[0].after.n > 0.0);
    // Every figure a number: null would not read back as one.
    assert!(serde_json::from_str::<mine::MineResult>(&serde_json::to_string(&r).unwrap()).is_ok());
    // A stock that stops trading with a trade open is valued at its last close.
    let b = days(&[[100.0; 4], [101.0, 102.0, 100.5, 101.0]]);
    let t = sell(&b, his(3.0));
    let o = result(&b, &t, &free());
    assert_eq!((t.why, o.last), (Why::Held, None));
    assert!((o.ret as f64 - (101.0 / IN - 1.0) * 100.0).abs() < 1e-4);
}
