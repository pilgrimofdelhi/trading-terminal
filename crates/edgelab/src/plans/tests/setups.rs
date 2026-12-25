//! My entry and exit by hand: each setup and both ways in on bars made for them, the signals' spacing, prices torn apart,
//! and markets where the setups lead somewhere and where they do not.

use tradoor_screens::Bar;

use super::super::mine::Why;
use super::super::setups::{self, SETUPS, SetupsResult, WAYS, base, breakout, exits, near20};
use super::*;

/// Days of a range of `range` percent about each close, opened at the close before; ₹1,000 crore a day.
fn ranged(closes: &[(f64, f64)]) -> Vec<DayBar> {
    let mut last = closes[0].0;
    closes
        .iter()
        .enumerate()
        .map(|(i, &(c, range))| {
            let o = std::mem::replace(&mut last, c);
            DayBar { day: 1000 + i as i64, open: o, high: o.max(c) * (1.0 + range / 200.0), low: o.min(c) * (1.0 - range / 200.0), close: c, volume: 1e10 / c }
        })
        .collect()
}

fn seen(b: &[DayBar]) -> Vec<Bar> {
    b.iter().map(|b| Bar { day: b.day, open: b.open, high: b.high, low: b.low, close: b.close, volume: b.volume }).collect()
}

fn market_of(b: &[DayBar]) -> Calendar {
    Calendar::new(&bars_from(b[0].day, &vec![1000.0; (b[b.len() - 1].day - b[0].day) as usize + 1]))
}

/// The high and low of a setup at the last bar.
fn at_end(b: &[DayBar], setup: usize) -> Option<(f64, f64)> {
    let market = market_of(b);
    base(&Path::new(b, &market), &seen(b), b.len() - 1, setup)
}

/// 300 days rising 0.2% each to `top`, their range 3%.
fn climb(top: f64) -> Vec<(f64, f64)> {
    (0..300).map(|i| (top * 1.002f64.powi(i - 299), 3.0)).collect()
}

#[test]
fn near_the_20_day_is_a_coming_back_to_it() {
    // Up 8% over the average in four days, then still while the average comes up to it.
    let mut c = climb(100.0);
    c.extend([102.0, 104.0, 106.0, 107.0].map(|v| (v, 3.0)));
    c.extend([(107.0, 3.0); 14]);
    let b = ranged(&c);
    let market = market_of(&b);
    let p = Path::new(&b, &market);
    let s = seen(&b);
    let avg = |i: usize| b[i - 19..=i].iter().map(|b| b.close).sum::<f64>() / 20.0;
    let adr = |i: usize| b[i - 19..=i].iter().map(|b| (b.high / b.low - 1.0) * 100.0).sum::<f64>() / 20.0;
    let by_hand = |i: usize| avg(i) > avg(i - 5) && ((b[i].close / avg(i) - 1.0) * 100.0).abs() <= adr(i) / 2.0 && (i - 15..i).any(|j| (b[j].close / avg(j) - 1.0) * 100.0 > adr(j));
    let found: Vec<usize> = (280..b.len()).filter(|&i| near20(&p, &s, i)).collect();
    assert_eq!(found, (280..b.len()).filter(|&i| by_hand(i)).collect::<Vec<_>>());
    // Not while it is well over it, and not on the plain climb, which never was.
    assert!(!found.is_empty() && found[0] > 306 && !found.contains(&303) && !found.contains(&290));
    // Its high and low: the last ten sessions'.
    let i = found[0];
    let ten = &b[i - 9..=i];
    assert_eq!(base(&p, &s, i, 1), Some((ten.iter().map(|b| b.high).fold(0.0, f64::max), ten.iter().map(|b| b.low).fold(f64::MAX, f64::min))));
    // An average that falls is none.
    let down = ranged(&(0..60).map(|i| (100.0 - i as f64 * 0.3, 3.0)).chain([(90.0, 3.0), (84.5, 3.0)]).collect::<Vec<_>>());
    assert!(!near20(&Path::new(&down, &market_of(&down)), &seen(&down), down.len() - 1));
}

#[test]
fn a_tight_range_must_have_shrunk() {
    let with = |range: f64| [climb(100.0), vec![(100.0, range); 11]].concat();
    let b = ranged(&with(1.0));
    let (high, low) = at_end(&b, 2).unwrap();
    near(high, 100.5);
    near(low, 99.5);
    // 0.8 of 3% is 2.4%: a day's range of 2.6% is tight in ten days, and not narrower than before.
    assert!(at_end(&ranged(&with(2.3)), 2).is_some() && at_end(&ranged(&with(2.6)), 2).is_none());
    // Too wide a ten days: 7%.
    let mut wide = with(1.0);
    wide[305].0 = 107.0;
    assert_eq!(at_end(&ranged(&wide), 2), None);
}

#[test]
fn a_flag_hangs_from_its_pole_and_a_flat_base_is_its_weeks() {
    // Up 25% in ten days on heavy volume, six days 4% under the high on light.
    let mut c = climb(100.0);
    c.extend((1..=10).map(|i| (100.0 + 2.5 * i as f64, 1.0)));
    c.extend([(123.0, 1.0), (122.0, 1.0), (121.5, 1.0), (122.0, 1.0), (122.5, 1.0), (123.5, 1.0)]);
    let mut b = ranged(&c);
    b[300..310].iter_mut().for_each(|b| b.volume *= 3.0);
    let (high, low) = at_end(&b, 3).unwrap();
    // The pole's high day, and the lowest of the days after it.
    near(high, 125.0 * 1.005);
    near(low, 121.5 * 0.995);
    // Heavier in the flag than on the pole: none.
    b[310..].iter_mut().for_each(|b| b.volume *= 9.0);
    assert_eq!(at_end(&b, 3), None);
    // Six weeks within 10%, at the top of it: a flat base, and its own weeks' high and low.
    let mut c = climb(100.0);
    c.extend((0..30).map(|i| (if i % 2 == 0 { 100.0 } else { 94.0 }, 1.0)));
    c.push((99.0, 1.0));
    let (high, low) = at_end(&ranged(&c), 3).unwrap();
    // Its longest stretch within 15% reaches back to the climb's top, 1.5% over its last close.
    near(high, 101.5);
    assert!(low <= 94.0 * 0.995 && low > high * 0.85);
}

/// The last 45 days tightening from 12% to 7% to 3%, near the high, the last ten quiet.
fn vcp() -> Vec<DayBar> {
    let mut c: Vec<(f64, f64)> = (0..300).map(|i| (100.0 * 1.004f64.powi(i - 299), 2.0)).collect();
    let leg = |deep: f64| (0..15).map(move |i| (100.0 - deep * (1.0 - (i as f64 - 7.0).abs() / 7.0), 1.0));
    c.extend(leg(11.0).chain(leg(6.0)).chain(leg(2.0)));
    let mut b = ranged(&c);
    let n = b.len();
    b[n - 10..].iter_mut().for_each(|b| b.volume /= 3.0);
    b
}

#[test]
fn a_vcp_is_the_screener_s_with_its_pivot_and_last_low() {
    let b = vcp();
    let (high, low) = at_end(&b, 4).unwrap();
    let n = b.len();
    near(high, b[n - 45..].iter().map(|b| b.high).fold(0.0, f64::max));
    near(low, b[n - 15..].iter().map(|b| b.low).fold(f64::MAX, f64::min));
    // Volume that does not dry up: none.
    let mut loud = b.clone();
    loud[n - 10..].iter_mut().for_each(|b| b.volume *= 3.0);
    assert_eq!(at_end(&loud, 4), None);
}

#[test]
fn the_main_setup_is_a_compression_near_the_20_day_the_narrowest_of_them() {
    let b = vcp();
    let market = market_of(&b);
    let (p, s, i) = (Path::new(&b, &market), seen(&b), b.len() - 1);
    // The average rises through the last leg, but no close was well over it: a compression that is not near it by the rule.
    assert_eq!(base(&p, &s, i, 0).is_some(), near20(&p, &s, i));
    // Up 8% and then still: near the average as it catches up, and tight.
    let mut c = climb(100.0);
    c.extend([102.0, 104.0, 106.0, 107.0].map(|v| (v, 3.0)));
    c.extend([(107.0, 1.0); 20]);
    let b = ranged(&c);
    let market = market_of(&b);
    let (p, s) = (Path::new(&b, &market), seen(&b));
    let i = (300..b.len()).find(|&i| base(&p, &s, i, 0).is_some()).unwrap();
    let all: Vec<(f64, f64)> = (2..5).filter_map(|k| base(&p, &s, i, k)).collect();
    let (high, low) = base(&p, &s, i, 0).unwrap();
    assert!(near20(&p, &s, i) && all.contains(&(high, low)) && all.iter().all(|a| a.0 / a.1 >= high / low));
}

#[test]
fn a_buy_stop_is_filled_over_the_high_while_the_setup_stands() {
    // A setup of 98 to 102 on the last flat day.
    let of = |days: &[[f64; 4]]| {
        let mut b = held(&vec![100.0; days.len()]);
        for (b, d) in b[BUY..].iter_mut().zip(days) {
            (b.open, b.high, b.low, b.close) = (d[0], d[1], d[2], d[3]);
        }
        let market = flat(3000);
        breakout(&Path::new(&b, &market), BUY - 1, 102.0, 98.0).map(|(j, paid, within)| (j - BUY, (paid * 1e6).round() / 1e6, within))
    };
    let quiet = [100.0, 101.0, 99.0, 100.0];
    // Touched is not over; over is: at the high, with slippage, during the day.
    assert_eq!(of(&[[100.0, 102.0, 99.0, 101.0], [101.0, 102.5, 100.0, 102.0]]), Some((1, 102.102, true)));
    // Opened over it: the open.
    assert_eq!(of(&[quiet, [104.0, 105.0, 103.0, 104.0]]), Some((1, 104.104, false)));
    // A close under the low takes it back; a low under it does not.
    assert_eq!(of(&[[100.0, 100.0, 97.0, 97.5], [98.0, 103.0, 98.0, 103.0]]), None);
    assert_eq!(of(&[[100.0, 100.0, 97.0, 98.0], [98.0, 103.0, 98.0, 103.0]]), Some((1, 102.102, true)));
    // The tenth session still, the eleventh no more.
    let late = |n: usize| of(&[vec![quiet; n], vec![[100.0, 103.0, 100.0, 103.0]]].concat());
    assert_eq!([late(9).map(|x| x.0), late(10).map(|x| x.0)], [Some(9), None]);
    // Locked up all day over it: not bought; the next day, at its open.
    assert_eq!(of(&[[105.0; 4], [107.0, 108.0, 106.0, 107.0]]), Some((1, 107.107, false)));
}

#[test]
fn a_breakout_s_day_counts_for_the_stop_and_the_setup_s_low_is_one() {
    // Bought at 102.102 in the day; 3% under is 99.04, and the day's low 98.5 may have come before: stopped all the same.
    let mut b = held(&vec![103.0; 80]);
    (b[BUY].open, b[BUY].high, b[BUY].low) = (100.0, 104.0, 98.5);
    let market = flat(3000);
    let p = Path::new(&b, &market);
    let (far, sold) = exits(&p, BUY, 102.102, 98.0);
    near(far, (1.0 - 98.0 * 0.999 / 102.102) * 100.0);
    let of = |id: &str| sold[WAYS.iter().position(|w| *w == id).unwrap()].as_ref().unwrap();
    assert_eq!((of("day3").why, of("day3").end - BUY), (Why::Stop, 0));
    near(of("day3").deals[1].fill.price, 102.102 * 0.97 * OUT);
    near(of("day3").deals[0].fill.price, 102.102);
    // Had the low come before the buy: only a close there is a stop, and the close was 103.
    let (_, kind) = setups::plans(&p, BUY, 102.102, 98.0, false);
    assert!(kind[0].as_ref().unwrap().why != Why::Stop);
    let mut closed = b.clone();
    closed[BUY].close = 98.9;
    let (_, kind) = setups::plans(&Path::new(&closed, &market), BUY, 102.102, 98.0, false);
    assert_eq!((kind[0].as_ref().unwrap().why, kind[0].as_ref().unwrap().end - BUY), (Why::Stop, 0));
    // 3.5% under is 98.53: 4% is not touched, nor the setup's low, 97.902.
    assert!(of("day4").why != Why::Stop && of("low").why != Why::Stop && of("trail").deals[0].fill.price == 102.102);
    // The low at 97.8 is.
    b[BUY + 5].low = 97.8;
    let p = Path::new(&b, &market);
    let (_, sold) = exits(&p, BUY, 102.102, 98.0);
    assert_eq!((sold[4].as_ref().unwrap().why, sold[4].as_ref().unwrap().end - BUY), (Why::Stop, 5));
    near(sold[4].as_ref().unwrap().deals[1].fill.price, 98.0 * 0.999 * OUT);
    // Over 10% away it is no stop.
    let (far, sold) = exits(&p, BUY, 102.102, 91.0);
    assert!(far > 10.0 && sold[4].is_none() && sold[0].is_some());
}

/// Stocks in steady uptrends that go quiet for twelve days in every thirty and run for the ten after: by `edge` a day more
/// than the rest of the time. `lean`: how far good years and bad ones of a stock are apart; at 0 its strength is chance.
pub(super) fn coiled(seed: u64, edge: f64, lean: f64, stocks: usize, days: usize) -> Made_ {
    let far = lean;
    let mut m = random_market(seed, 0.0, 0, days);
    let mut s = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut unit = move || {
        s ^= s >> 12;
        s ^= s << 25;
        s ^= s >> 27;
        (s.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    };
    let moves: Vec<f64> = m.nifty.windows(2).map(|w| w[1].close / w[0].close).collect();
    m.stocks = (0..stocks)
        .map(|k| {
            let (mut px, shift) = (100.0 + unit() * 400.0, (unit() * 30.0) as usize);
            // Good years and bad ones, so that a fifth is stronger than the rest.
            let (mut lean, mut rest) = (0.0, 0);
            let bars = m
                .nifty
                .iter()
                .enumerate()
                .map(|(i, n)| {
                    if rest == 0 {
                        (lean, rest) = ((unit() - 0.45) * far, 150 + (unit() * 300.0) as usize);
                    }
                    rest -= 1;
                    let phase = (i + shift) % 30;
                    let (wide, push) = if phase < 12 { (0.002, 0.0) } else if phase < 22 { (0.006, edge) } else { (0.006, 0.0) };
                    px *= if i > 0 { moves[i - 1] } else { 1.0 } * (1.0 + lean);
                    let (open, mut high, mut low) = (px, px, px);
                    for _ in 0..30 {
                        px *= 1.0 + push / 30.0 + (unit() - 0.5) * wide;
                        (high, low) = (high.max(px), low.min(px));
                    }
                    DayBar { day: n.day, open, high, low, close: px, volume: 1e10 / px }
                })
                .collect();
            (format!("S{k}_NS"), bars)
        })
        .collect();
    m.nifty.iter_mut().for_each(|b| b.open = b.close);
    m
}

fn both_of(m: &Made_) -> SetupsResult {
    crate::run::run(m, &RunConfig { mode: crate::config::Mode::EntryPlan, ..RunConfig::default() }, &AtomicBool::new(false), &|_| {}).unwrap().entry_plan.unwrap()
}

fn row<'a>(r: &'a SetupsResult, setup: &str, trigger: &str, exit: &str) -> &'a setups::Row {
    r.rows.iter().find(|x| (x.setup.as_str(), x.trigger.as_str(), x.exit.as_str()) == (setup, trigger, exit)).unwrap()
}

#[test]
fn signals_are_first_closes_twenty_sessions_apart_and_read_nothing_ahead() {
    let m = coiled(3, 0.0, 0.006, 60, 1_400);
    let market = Calendar::new(&m.nifty);
    let names: Vec<String> = m.stocks.iter().map(|s| s.0.clone()).collect();
    let of = |upto: usize| {
        let market = Calendar::new(&m.nifty[..upto]);
        setups::settle(m.stocks.iter().map(|(_, b)| setups::scan(&Path::new(&b[..upto], &market), &market)).collect(), &names, &market).0
    };
    let all = of(1_400);
    let mut last: std::collections::HashMap<(u32, u8), usize> = Default::default();
    let mut counts = [0; 6];
    for s in &all {
        counts[s.entry as usize] += 1;
        if s.entry == 5 {
            continue;
        }
        let b = &m.stocks[s.stock as usize].1;
        let (p, seen, i) = (Path::new(b, &market), seen(b), s.bar as usize);
        assert!(base(&p, &seen, i, s.entry as usize).is_some(), "in the setup");
        let before = base(&p, &seen, i - 1, s.entry as usize).is_some();
        let shaped = tradoor_screens::trend_template(&seen[i - 252..i]);
        // The day before: not in it, or not among the strong stocks that day.
        if before && shaped {
            assert!(!all.iter().any(|o| o.stock == s.stock && o.entry == 5 && o.bar as usize == i - 1), "a first close");
        }
        if let Some(was) = last.insert((s.stock, s.entry), i) {
            assert!(i - was >= 20);
        }
    }
    assert!(counts[..4].iter().all(|n| *n > 0), "{counts:?}");
    let cut = m.nifty[1_000].day;
    let key = |l: &[Signal]| l.iter().filter(|s| s.day < cut).map(|s| (s.stock, s.bar, s.entry)).collect::<Vec<_>>();
    assert_eq!(key(&all), key(&of(1_001)));
}

#[test]
fn setups_that_lead_somewhere_are_found() {
    let r = both_of(&coiled(11, 0.012, 0.006, 200, 2_100));
    assert_eq!(r.rows.len(), SETUPS.len() * 2 * WAYS.len());
    assert_eq!((r.rows[0].setup.as_str(), r.setups[0].id.as_str(), r.tests), ("main", "main", 70 + 14 + 8));
    for x in &r.rows {
        assert_eq!((x.nifty.is_some(), x.sooner.is_some()), (x.setup == "main", x.setup == "main" && x.exit.starts_with("day")));
        assert!((x.before.n + x.after.n - x.all.n).abs() < 1e-9 && x.random.n <= x.trades as f64);
        assert!(x.trigger == "breakout" || x.unsure == 0.0);
        assert_eq!(x.kind_ret.is_some(), x.trigger == "breakout" && !matches!(x.exit.as_str(), "trail" | "avg200"));
        assert!(x.kind_soon.is_none_or(|k| k <= x.soon + 1e-9));
    }
    let up = r.rows.iter().filter(|x| x.setup == "tight" && x.against_random.verdict == "up").count();
    assert!(up >= 8, "{up} {:?}", r.rows.iter().filter(|x| x.setup == "tight").map(|x| (&x.trigger, &x.exit, &x.against_random)).collect::<Vec<_>>());
    // The low's row has only those within 10%.
    for (w, t) in setups::TRIGGERS.iter().enumerate() {
        let s = &r.setups[2];
        assert_eq!(row(&r, "tight", t, "low").trades + s.too_wide[w], row(&r, "tight", t, "day3").trades);
        assert!(s.distance[w].unwrap() > 0.0);
    }
    assert_eq!(r.accounts.len(), 2 * WAYS.len() * 2);
    assert!((r.accounts[0].size, r.accounts[0].taken) == (20.0, 0.6) && r.accounts.iter().all(|a| a.taken <= a.risk + 1e-9 && a.size <= 20.0));
}

#[test]
fn setups_that_lead_nowhere_are_called_luck() {
    for seed in 1..=3 {
        let r = both_of(&coiled(seed, 0.0, 0.0, 160, 2_100));
        // Neither better nor worse: not even a breakout's tight stops, which its day's low alone makes look so.
        let good: Vec<_> = r.rows.iter().filter(|x| matches!(x.against_random.verdict.as_str(), "up" | "down")).map(|x| (&x.setup, &x.trigger, &x.exit, x.against_random.gap)).collect();
        assert!(good.is_empty(), "{seed}: {good:?}");
        assert!(r.setups[0].inside > 100, "{:?}", r.setups);
    }
}

#[test]
fn prices_torn_apart_are_found_left_out_and_told() {
    let b = held(&[100.0, 59.0, 59.0, 99.0, 100.0]);
    let mut t = b.clone();
    // Opened at 61 after 100: no; 59: yes; and 99 after 59: two thirds up and more.
    (t[BUY + 1].open, t[BUY + 3].open) = (59.0, 99.0);
    assert_eq!(trade::torn(&t).iter().map(|x| x.0 - BUY).collect::<Vec<_>>(), [1, 3]);
    t[BUY + 1].open = 61.0;
    assert_eq!(trade::torn(&t).iter().map(|x| x.0 - BUY).collect::<Vec<_>>(), [3]);
    assert!(trade::torn(&b).is_empty(), "a fall in the day is a fall");
    // One stock in ten split with nobody told: each study leaves its trades out, names the day, and the rest are as they were.
    let mut m = coiled(5, 0.0, 0.006, 80, 1_800);
    let clean = [both_of(&m).left_out, super::mine::mine_of(&m).left_out];
    assert_eq!(clean, [0, 0]);
    for (_, b) in m.stocks.iter_mut().step_by(10) {
        b[1_200..].iter_mut().for_each(|b| (b.open, b.high, b.low, b.close, b.volume) = (b.open / 80.0, b.high / 80.0, b.low / 80.0, b.close / 80.0, b.volume * 80.0));
    }
    let day = day_str(m.nifty[1_200].day);
    let (r, x) = (both_of(&m), super::mine::mine_of(&m));
    for (left, torn) in [(r.left_out, &r.torn), (x.left_out, &x.torn)] {
        assert!(left > 0 && !torn.is_empty() && torn.iter().all(|t| t.day == day && (t.change + 98.75).abs() < 0.5 && !t.symbol.contains("_NS")), "{torn:?}");
        assert_eq!(torn.iter().map(|t| t.trades).sum::<usize>(), left);
    }
    assert!(r.rows.iter().all(|r| r.worst > -90.0) && x.rows.iter().all(|r| r.worst > -90.0));
    // What the first version told, beside it.
    assert!(x.rows.iter().any(|r| r.with_torn < r.all.ret - 0.05));
    assert!(super::mine::mine_of(&coiled(5, 0.0, 0.006, 80, 1_800)).rows.iter().all(|r| (r.with_torn - r.all.ret).abs() < 1e-9));
}
