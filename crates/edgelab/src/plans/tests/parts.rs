//! Buying in parts by hand, stage by stage; one buy is My entry and exit's own trade; no stage risks more than one R; and
//! markets where the setups lead nowhere, and where they do.

use super::super::mine::{self, Why};
use super::super::parts::{self, ADDING, MAIN, PartsResult, Plan, WAYS, Walk, Way, losing, rally, rose, torn_in_rally, walk};
use super::super::setups;
use super::setups::coiled;
use super::*;

/// The plan bought at 100.1 on the first of these days.
fn go(b: &[DayBar], plan: &Plan) -> (Walk, Vec<(usize, f64, f64)>) {
    let market = flat(3000);
    let p = Path::new(b, &market);
    let w = walk(&p, BUY, b[BUY].open * 1.001, plan, b.len() - 1);
    // By day after the buy: the money that went in, or under 0 what came out, and the price.
    let deals = w.sold.deals.iter().map(|d| (d.fill.bar - BUY, d.fill.units * d.fill.price, d.fill.price)).collect();
    (w, deals)
}

fn of(closes: &[f64], plan: &Plan) -> (Walk, Vec<(usize, f64, f64)>) {
    go(&held(closes), plan)
}

fn way(id: &str) -> &'static Way {
    &WAYS.iter().find(|w| w.0 == id).unwrap().1
}

fn plan(id: &str) -> &'static Plan {
    match way(id) {
        Way::Parts(p) => p,
        Way::One(_) => panic!("{id} is one buy"),
    }
}

/// What a slice came to: in at `paid`, out at `price`, for so much money.
fn slice(money: f64, paid: f64, price: f64) -> f64 {
    money * (price / paid - 1.0)
}

fn ret(w: &Walk, b: &[DayBar]) -> f64 {
    let market = flat(3000);
    mine::outcome(&Path::new(b, &market), BUY, &w.sold, &market, &free()).unwrap().ret as f64
}

#[test]
fn the_first_part_alone_has_a_15_percent_stop() {
    // 85.085 is 15% under 100.1: 85.1 is not, 85.0 is; sold at the open after, 85.
    let b = held(&[100.0, 104.0, 90.0, 85.1, 85.0, 84.0]);
    let (w, d) = go(&b, &MAIN);
    assert_eq!((w.parts, w.sold.why, d.len(), d[1].0), (1, Why::Stop, 2, 5));
    near(d[0].1, 0.4);
    near(d[1].2, 85.0 * OUT);
    assert!((ret(&w, &b) - slice(40.0, IN, 85.0 * OUT)).abs() < 1e-4);
    // 0.4 of the plan at 15%: 6% of it, less than the 7% of the whole.
    near(w.risk, 0.06);
}

#[test]
fn two_parts_have_one_stop_7_percent_under_their_average() {
    // 105.105 is 5% over 100.1. Bought at the next open, 105.2; the average of 0.4 and 0.3.
    let p2 = 105.2 * 1.001;
    let average = 0.7 / (0.4 / IN + 0.3 / p2);
    let stop = average * 0.93;
    let b = held(&[100.0, 105.0, 105.2, 106.0, stop + 0.01, stop - 0.01, 90.0]);
    let (w, d) = go(&b, &MAIN);
    assert_eq!((w.parts, w.sold.why), (2, Why::Stop));
    assert_eq!(d.iter().map(|x| x.0).collect::<Vec<_>>(), [0, 3, 6]);
    near(d[1].1, 0.3);
    near(d[1].2, p2);
    near(d[2].2, (stop - 0.01) * OUT);
    // 0.049 of the plan now, after 0.06 with the first part alone.
    near(0.7 - (0.4 / IN + 0.3 / p2) * stop, 0.049);
    near(w.risk, 0.06);
    let out = (stop - 0.01) * OUT;
    assert!((ret(&w, &b) - slice(40.0, IN, out) - slice(30.0, p2, out)).abs() < 1e-4);
    // The one stop is under the first price here, and over the first part's own.
    assert!(stop < IN && stop > IN * 0.85);
}

#[test]
fn three_parts_risk_one_r_and_the_trailing_stop_takes_over() {
    let (p2, p3) = (106.0 * 1.001, 111.0 * 1.001);
    let average = 1.0 / (0.4 / IN + 0.3 / p2 + 0.3 / p3);
    // The stop is about 98; from a high close of 150 the trailing one is 120: 121 holds, 120 does not.
    let b = held(&[100.0, 106.0, 111.0, 115.0, 130.0, 150.0, 121.0, 120.0, 118.0]);
    let (w, d) = go(&b, &MAIN);
    assert_eq!((w.parts, w.sold.why, d.iter().map(|x| x.0).collect::<Vec<_>>()), (3, Why::Other, vec![0, 2, 3, 8]));
    near(d[2].2, p3);
    near(w.risk, 0.07);
    assert!((ret(&w, &b) - slice(40.0, IN, 120.0 * OUT) - slice(30.0, p2, 120.0 * OUT) - slice(30.0, p3, 120.0 * OUT)).abs() < 1e-4);
    // Stopped after the third: under the average less 7%, however high the first price was not.
    let stop = average * 0.93;
    let (w, d) = of(&[100.0, 106.0, 111.0, 112.0, stop - 0.05, 97.0], &MAIN);
    assert_eq!((w.parts, w.sold.why, d[3].0), (3, Why::Stop, 5));
    // A gap through it: sold at that open, whatever it is, and more than one R is gone.
    let mut b = held(&[100.0, 106.0, 111.0, 112.0, stop - 0.05, 80.0]);
    b[BUY + 5].open = 80.0;
    let (w, d) = go(&b, &MAIN);
    near(d[3].2, 80.0 * OUT);
    assert!(ret(&w, &b) < -20.0);
    // Both asked for by one close: both bought.
    let (w, d) = of(&[100.0, 111.0, 112.0], &MAIN);
    assert_eq!((w.parts, d[1].0, d[2].0), (3, 2, 2));
}

#[test]
fn a_part_too_far_from_its_stop_or_too_late_is_not_bought() {
    // Up 18% in a day: with the second part the stop would be 15.6% under it; and later, back at +8%, it is bought.
    let (w, d) = of(&[100.0, 118.0, 118.0, 108.0, 108.0, 108.0], &MAIN);
    assert_eq!((w.parts, d[1].0), (2, 4));
    // Asked for at 106, opened at 130: not at that price.
    let mut b = held(&[100.0, 106.0, 130.0, 131.0]);
    b[BUY + 2].open = 130.0;
    assert_eq!(go(&b, &MAIN).0.parts, 1);
    // Opened under the stop there would be: not bought either.
    let mut b = held(&[100.0, 106.0, 95.0, 95.0]);
    b[BUY + 2].open = 86.0;
    assert_eq!(go(&b, &MAIN).0.parts, 1);
    // Locked up all day: at the next close that asks for it, not on that day.
    let mut b = held(&[100.0, 106.0, 107.0, 107.0, 107.0]);
    (b[BUY + 2].open, b[BUY + 2].high, b[BUY + 2].low) = (107.0, 107.0, 107.0);
    let (w, d) = go(&b, &MAIN);
    assert_eq!((w.parts, d[1].0), (2, 3));
    // The close of the 60th session after the buy may ask, the next no more.
    let late = |n: usize| of(&[vec![100.0; n], vec![106.0; 3]].concat(), &MAIN).0.parts;
    assert_eq!([late(ADDING), late(ADDING + 1)], [2, 1]);
    // And once the trailing stop is the higher one, none: 20% under 125 is over 7% under any average here.
    assert_eq!(of(&[100.0, 104.0, 125.0, 106.0, 107.0, 107.0], &MAIN).0.parts, 1);
}

#[test]
fn it_is_known_when_no_part_can_come_any_more() {
    let over = |c: &[f64], plan: &Plan| of(c, plan).0.over.map(|j| j - BUY);
    // Nothing happens: the 60th close may still ask, and does not.
    assert_eq!(over(&vec![100.0; ADDING + 10], &MAIN), Some(ADDING));
    assert_eq!(over(&vec![100.0; ADDING], &MAIN), None);
    // Asked for by that very close: known the day after.
    assert_eq!(over(&[vec![100.0; ADDING], vec![106.0; 4]].concat(), &MAIN), Some(ADDING + 1));
    // The last part bought on the third day; or stopped.
    assert_eq!(over(&[100.0, 106.0, 111.0, 112.0, 112.0], &MAIN), Some(3));
    assert_eq!(over(&[100.0, 104.0, 84.0, 84.0], &MAIN), Some(2));
    // One bought, the other still to come.
    assert_eq!(over(&[100.0, 106.0, 106.0, 107.0], &MAIN), None);
    // Too high for the first time at 123.8: the trailing stop, 99, is then over any stop a part of 30% could have (at a
    // price of 116.5 that is 15% under it). Under that it may yet come back and be bought.
    assert_eq!(over(&[100.0, 104.0, 118.0, 123.0, 125.0, 108.0], &MAIN), Some(4));
    let (w, _) = of(&[100.0, 104.0, 122.0, 115.0, 115.0], &MAIN);
    assert_eq!((w.over, w.parts), (Some(BUY + 4), 3));
}

#[test]
fn every_fifty_trades_looked_at_for_losses_in_a_row_are_fifty() {
    let row = |n: usize| vec![-1.0; n];
    // 60 trades: a last group of the ten over would never have seen a run of twelve that began before it.
    let l = [vec![1.0; 48], row(12)].concat();
    assert_eq!(losing(&l), [median(vec![2.0, 12.0]), 12.0]);
    assert_eq!([losing(&row(7)), losing(&row(50)), losing(&row(130)), losing(&[])], [[7.0; 2], [50.0; 2], [50.0; 2], [0.0; 2]]);
}

#[test]
fn a_dip_that_holds_is_bought_and_never_lowers_the_stop() {
    // Up to 104, well over its average, and back to it a little under the price paid.
    let mut c = vec![100.0; 1];
    c.extend([104.0, 104.5, 104.0, 102.0]);
    c.extend([100.6, 99.0, 99.0]);
    let (w, d) = of(&c, plan("dip"));
    assert_eq!(w.parts, 2, "{d:?}");
    assert!(d[1].2 < 101.0 * 1.001);
    // 0.7 bought; the stop 7% under their average, over the 15% one it was before.
    let average = 0.7 / (0.4 / IN + 0.3 / d[1].2);
    near(w.risk, 0.06);
    assert!(average * 0.93 > IN * 0.85);
    // Never away from the average since the buy: no dip.
    assert_eq!(of(&[100.0; 30], plan("dip")).0.parts, 1);
    // Down 7% from the first price is no dip that holds.
    assert_eq!(of(&[100.0, 104.0, 104.5, 93.0, 93.0, 93.0], plan("dip")).0.parts, 1);
}

#[test]
fn half_tighter_and_idle_by_hand() {
    let (p2, p3) = (106.0 * 1.001, 111.0 * 1.001);
    let average = 1.0 / (0.4 / IN + 0.3 / p2 + 0.3 / p3);
    // Half at +50% over the average, a limit in the day without slippage; the rest trails.
    let b = held(&[100.0, 106.0, 111.0, 140.0, 170.0, 136.0, 130.0]);
    let (w, d) = go(&b, plan("half"));
    assert_eq!(d.iter().map(|x| x.0).collect::<Vec<_>>(), [0, 2, 3, 4, 6]);
    near(d[3].2, average * 1.5);
    assert!(w.sold.deals[3].limit && w.sold.deals[3].within);
    near(d[3].1 / d[3].2, d[4].1 / d[4].2);
    // Twice the average seen: 15% under the high of 220 is 187; the plan itself holds to 176.
    let c = [100.0, 106.0, 111.0, 150.0, 220.0, 187.0, 186.0];
    assert_eq!((of(&c, plan("tighter")).0.sold.end - BUY, of(&c, &MAIN).0.sold.left > 0.0), (6, true));
    // On the 60th session after the buy under +5%: sold at the next open. One at +5% then is kept, also when it is under it later.
    let still = |last: f64| of(&[vec![100.0; ADDING], vec![last, 100.0, 100.0, 100.0]].concat(), plan("idle")).0.sold;
    assert_eq!((still(100.0).end - BUY, still(100.0).left, still(106.0).left > 0.0), (ADDING + 1, 0.0, true));
}

#[test]
fn a_50_percent_rise_before_a_fall() {
    let market = flat(3000);
    let of = |c: &[f64]| rally(&Path::new(&held(c), &market), BUY, 100.0, 3_000);
    // Down 8% first, then up by half: not before 7 or 8%, but before 15%; and it did rise.
    assert_eq!(of(&[100.0, 92.0, 150.0]), [Some(false), Some(false), Some(true), Some(true)]);
    assert_eq!(of(&[100.0, 149.9, 120.0]), [Some(false); 4], "its last day, and the 24 months over since");
    assert_eq!(rally(&Path::new(&held(&[100.0, 80.0, 150.0]), &market), BUY, 100.0, 500), [None; 4], "24 months are not over");
    let mut long = vec![100.0; 504];
    long.push(150.0);
    assert_eq!(of(&long), [Some(false); 4], "24 months are over");
}

pub(super) fn parts_of(m: &Made_) -> PartsResult {
    crate::run::run(m, &RunConfig { mode: crate::config::Mode::Parts, ..RunConfig::default() }, &AtomicBool::new(false), &|_| {}).unwrap().parts.unwrap()
}

#[test]
fn one_buy_is_my_entry_and_exit_s_own_and_no_stage_risks_more_than_one_r() {
    let m = coiled(21, 0.004, 0.006, 70, 1_300);
    let r = parts_of(&m);
    let both = crate::run::run(&m, &RunConfig { mode: crate::config::Mode::EntryPlan, ..RunConfig::default() }, &AtomicBool::new(false), &|_| {}).unwrap().entry_plan.unwrap();
    let theirs = both.rows.iter().find(|x| (x.setup.as_str(), x.trigger.as_str(), x.exit.as_str()) == ("main", "inside", "trail")).unwrap();
    let ours = &r.rows[1];
    assert_eq!((ours.id.as_str(), ours.trades, r.signals), ("one15", theirs.trades, both.setups[0].signals));
    near(ours.all.r * 15.0, theirs.all.ret);
    near(ours.all.ret, theirs.all.ret);
    near(ours.all.won, theirs.all.won);
    assert!((ours.all.a_year - theirs.all.a_year).abs() < 1e-3, "{} {}", ours.all.a_year, theirs.all.a_year);
    near(ours.random.r * 15.0, theirs.random.ret);
    let account = |a: &str| both.accounts.iter().find(|x| x.trigger == "inside" && x.exit == a && x.risk == 1.0).unwrap();
    assert_eq!(r.loose[1].whole, account("trail").whole);
    // The same plan in one part, sold as one buy is: the walk is the study's own function to the last figure.
    let market = Calendar::new(&m.nifty);
    const WHOLE: &[(f64, parts::When)] = &[(1.0, parts::When::Open)];
    let one = Plan { parts: WHOLE, first: 15.0, whole: 15.0, ..MAIN };
    let mut n = 0;
    for (_, b) in &m.stocks {
        let p = Path::new(b, &market);
        for buy in (300..b.len()).step_by(37) {
            let paid = b[buy].open * (1.0 + p.slip(buy));
            let last = b.len() - 1;
            assert_eq!(walk(&p, buy, paid, &one, last).sold, mine::closes(&p, buy, paid, setups::TRAIL, last));
            // Whatever comes, no stage of any plan stands to lose more than the whole's stop; and nothing is read ahead.
            for (id, way) in &WAYS {
                let Way::Parts(plan) = way else { continue };
                let w = walk(&p, buy, paid, plan, last);
                assert!(w.risk <= plan.whole / 100.0 + 1e-9, "{id}: {}", w.risk);
                // Said to be over, none came later.
                assert!(w.over.is_none_or(|o| w.sold.deals.iter().all(|d| d.fill.units < 0.0 || d.fill.bar <= o)), "{id}");
                let put: f64 = w.sold.deals.iter().map(|d| (d.fill.units * d.fill.price).max(0.0)).sum();
                assert!(put <= 1.0 + 1e-9 && w.parts <= plan.parts.len());
                let cut = (buy + 25).min(last);
                let early = walk(&Path::new(&b[..=cut], &market), buy, paid, plan, cut);
                let same: Vec<_> = w.sold.deals.iter().filter(|d| d.fill.bar <= cut).collect();
                assert!(early.sold.deals.iter().zip(&same).all(|(a, b)| a.fill.bar == b.fill.bar && (a.fill.price / b.fill.price - 1.0).abs() < 1e-9) && early.sold.deals.len() == same.len(), "{id}");
                n += (w.parts > 1) as usize;
            }
        }
    }
    assert!(n > 100, "{n}");
    // The answer holds together.
    assert_eq!((r.rows.len(), r.accounts.len(), r.loose.len(), r.equal.len(), r.tests), (WAYS.len(), WAYS.len(), WAYS.len(), 2, 2 * 9 + 2 + 6));
    for x in &r.rows {
        assert!((x.parts.iter().sum::<f64>() - 100.0).abs() < 1e-6 && x.risk <= 1.0 + 1e-6, "{} {:?} {}", x.id, x.parts, x.risk);
        assert!((x.first_part + x.added - x.all.r).abs() < 1e-5 && (x.before.n + x.after.n) as usize == x.trades);
        assert!(x.reached[0] >= x.reached[1] && x.reached[1] >= x.reached[2] && x.reached.iter().zip(x.ended).all(|(a, b)| *a >= b));
        assert_eq!((x.by_r.is_some(), x.nifty.is_some()), (x.id != "one15", ["main", "one15", "one7"].contains(&x.id.as_str())));
    }
    near(r.rows[0].first_risk, 6.0 / 7.0);
    // Kept for: what was planned is bought, in every row; and where it is not, it is told.
    for a in r.accounts.iter().chain(r.equal.iter().flat_map(|e| &e.accounts)) {
        assert!((a.first_bought - 100.0).abs() < 1e-6 && a.later_bought.is_none_or(|l| (l - 100.0).abs() < 1e-6), "{} {} {:?}", a.id, a.first_bought, a.later_bought);
        assert!(a.short <= a.passed && a.later_bought.is_some() != a.id.starts_with("one"));
    }
    assert!(r.loose.iter().all(|a| a.first_bought <= 100.0 + 1e-6));
    for e in &r.equal {
        assert_eq!(e.accounts.len(), 3);
        for a in &e.accounts {
            let v = if e.by == "fall" { a.whole.fall[1] } else { a.whole.invested };
            assert!(a.risk <= 1.0 && (v / e.level - 1.0).abs() < 0.1, "{} {}: {v} is not {}", e.by, a.id, e.level);
        }
    }
}

#[test]
fn where_the_setups_lead_nowhere_no_plan_is_called_better_than_one_buy_for_its_money() {
    for seed in 1..=2 {
        let r = parts_of(&coiled(seed, 0.0, 0.0, 130, 2_000));
        assert!(r.rows[0].trades > 100);
        for x in &r.rows {
            assert_ne!(x.by_money.as_ref().map(|g| g.verdict.as_str()), Some("up"), "{seed} {}: {:?}", x.id, x.by_money);
            assert_ne!(x.by_r.as_ref().map(|g| g.verdict.as_str()), Some("up"), "{seed} {}: {:?}", x.id, x.by_r);
        }
    }
}

#[test]
fn random_days_count_by_the_week_of_the_buys() {
    // Three buys in one week and one in another; its random days: one of two rose, and none of eight.
    let monday = 20_003;
    let buys = [(monday, true), (monday + 1, false), (monday + 2, true), (monday + 14, true)];
    let mut random = vec![(monday, true), (monday + 3, false)];
    random.extend([(monday + 15, false); 8]);
    // A week without a buy is not asked for.
    random.extend([(monday + 70, true); 50]);
    near(rose(&buys, None), 75.0);
    near(rose(&buys, Some(&random)), (3.0 * 0.5 + 0.0) / 4.0 * 100.0);
    near(rose(&buys, Some(&[])), 0.0);
}

#[test]
fn the_50_percent_count_leaves_out_what_tore_after_the_sale() {
    let clean = coiled(21, 0.004, 0.006, 70, 1_300);
    let before = parts_of(&clean).rallies;
    assert!(before[0].known[0] > 20 && before.iter().all(|r| r.left_out == 0));
    // One stock splits one for ten unsaid on a day near the end of what its early buys read: whatever was sold by then.
    let mut m = coiled(21, 0.004, 0.006, 70, 1_300);
    for (_, b) in m.stocks.iter_mut().take(20) {
        let n = b.len();
        for d in &mut b[n - 330..] {
            (d.open, d.high, d.low, d.close, d.volume) = (d.open / 10.0, d.high / 10.0, d.low / 10.0, d.close / 10.0, d.volume * 10.0);
        }
    }
    let r = parts_of(&m);
    assert!(r.rallies[0].left_out > 0 && r.rallies[0].known[0] + r.rallies[0].left_out <= r.signals, "{:?}", r.rallies[0]);
    // Each buy counted before is counted or left out now.
    for (now, before) in r.rallies.iter().zip(&before) {
        assert!(now.left_out > 0 && now.known[0] < before.known[0], "{now:?}");
    }
    assert_eq!(r.rallies[0].known[0] + r.rallies[0].left_out, before[0].known[0]);
    // Stopped on the third day, and torn 400 sessions after the buy: the trade stands, the count does not have it.
    let market = flat(3000);
    let mut c = vec![100.0, 80.0, 80.0];
    c.extend([80.0; 397]);
    let of = |after: usize| {
        let mut b = held(&[c.clone(), vec![80.0; after], vec![8.0; 20]].concat());
        b[BUY + 400 + after].open = 8.0;
        let p = Path::new(&b, &market);
        let torn = trade::torn(p.bars);
        let sold = walk(&p, BUY, 100.0, &MAIN, b.len() - 1).sold.end;
        (torn.len(), mine::torn_in(&torn, BUY - 1, sold).is_some(), torn_in_rally(&p, &torn, BUY - 1, BUY))
    };
    assert_eq!([of(0), of(103), of(104)], [(1, false, true), (1, false, true), (1, false, false)], "504 sessions are read");
}
