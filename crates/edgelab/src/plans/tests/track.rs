//! Paper tracking: day by day it is the study's own trades and account; it reads nothing ahead; the days caught up are the
//! days on time; and what comes over a stock while it is held: a split, a correction, a new name, a torn price, its end.

use super::super::account::{self, Order};
use super::super::entries;
use super::super::setups::{self, WAYS};
use super::super::track::{self, DayRecord, Desk, Key, LISTS, Need, Rules, State, VERSION, View, catch_up};
use super::setups::coiled;
use super::*;
use crate::data::parse_day;

const FROM: usize = 900;

fn rules(m: &Made_, from: usize) -> Rules {
    Rules { version: VERSION, id: "t".into(), started_at: 0, from: day_str(m.nifty[from].day), capital: 1_000_000.0, charges: ChargesModel::default(), need: Need { months: 600, trades: 30, ..Need::default() } }
}

/// The market as it stood after a session.
fn upto(m: &Made_, session: usize) -> Made_ {
    let day = m.nifty[session].day;
    let cut = |b: &[DayBar]| b.iter().filter(|b| b.day <= day).copied().collect::<Vec<_>>();
    Made_ { stocks: m.stocks.iter().map(|(n, b)| (n.clone(), cut(b))).filter(|s| !s.1.is_empty()).collect(), gone: Vec::new(), nifty: cut(&m.nifty), older: m.older }
}

/// Everything up to a session caught up at once; the days it wrote.
fn go(m: &Made_, r: &Rules, s: &mut State, session: usize) -> Vec<DayRecord> {
    let mut out = Vec::new();
    let clock = |_: Day, next: Option<Day>| (0, next.is_some());
    catch_up(m, r, s, m.nifty[session].day, &AtomicBool::new(false), Desk { clock: &clock, keep: &mut |d| { out.push(d.clone()); Ok(()) } }).unwrap();
    out
}

fn seen_by(m: &Made_, r: &Rules, days: &[DayRecord]) -> View {
    track::view(r, &State::of(r, days.iter()), &m.nifty)
}

fn close_to(a: f64, b: f64, what: &str) {
    assert!((a - b).abs() <= 1e-7 * a.abs().max(1.0), "{what}: {a} is not {b}");
}

#[test]
#[allow(clippy::type_complexity)]
fn a_track_is_the_study_s_own_trades_and_account() {
    let m = coiled(21, 0.004, 0.006, 90, 1_300);
    let r = rules(&m, FROM);
    let days = go(&m, &r, &mut State::new(&r), 1_299);
    assert_eq!(days.len(), 400);
    // The study's functions over the whole of the same bars, with all that came after in hand.
    let market = Calendar::new(&m.nifty);
    let names: Vec<String> = m.stocks.iter().map(|s| s.0.clone()).collect();
    let found = setups::found(m.stocks.iter().map(|(_, b)| setups::scan(&Path::new(b, &market), &market)).collect(), &names, &market);
    let mut trades: BTreeMap<Key, (f64, Option<(String, f64, f64)>)> = BTreeMap::new();
    let mut scripts: [Vec<((u32, u64), Script)>; 2] = Default::default();
    let first = m.nifty[FROM].day;
    for x in found.signals.iter().filter(|x| x.entry == 0 && x.day >= first) {
        let bars = &m.stocks[x.stock as usize].1;
        let p = Path::new(bars, &market);
        let Some(buy) = p.buy_after(x.bar as usize) else { continue };
        let paid = bars[buy].open * (1.0 + p.slip(buy));
        let (_, all) = setups::exits(&p, buy, paid, paid * 0.95);
        for (k, id) in ["trail", "day5"].iter().enumerate() {
            let sold = all[WAYS.iter().position(|w| w == id).unwrap()].as_ref().unwrap();
            let out = super::super::mine::outcome(&p, buy, sold, &market, &r.charges).unwrap();
            let end = (sold.left <= 0.0).then(|| (day_str(bars[sold.end].day), out.ret as f64, out.over as f64));
            trades.insert(Key { stock: names[x.stock as usize].clone(), day: day_str(bars[buy].day), own: k == 1 }, (paid, end));
            let script = Script { stock: x.stock, moves: None, risk: [15.0, 5.0][k], fills: sold.deals.iter().map(|d| (p.at[d.fill.bar] as u32, d.fill.units, d.fill.price)).collect(), within: sold.deals.iter().map(|d| d.within).collect(), gone: None };
            scripts[k].push(((p.at[buy] as u32, entries::draw(&names[x.stock as usize], x.day as usize)), script));
        }
    }
    let bought: BTreeMap<Key, f64> = days.iter().flat_map(|d| &d.bought).filter(|b| b.main).map(|b| (b.key.clone(), b.paid)).collect();
    assert!(bought.len() > 80, "{}", bought.len());
    assert_eq!(bought.keys().collect::<Vec<_>>(), trades.keys().collect::<Vec<_>>());
    let mut ended = 0;
    for (key, (paid, end)) in &trades {
        close_to(bought[key], *paid, "paid");
        let last = days.iter().flat_map(|d| d.sold.iter().map(move |s| (&d.day, s))).find(|(_, s)| s.key == *key && s.came.is_some());
        assert_eq!(last.map(|l| l.0), end.as_ref().map(|e| &e.0), "{key:?}");
        if let (Some((_, s)), Some((_, ret, over))) = (last, end) {
            ended += 1;
            assert!((s.came.unwrap().ret - ret).abs() < 1e-4 && (s.came.unwrap().over - over).abs() < 1e-4, "{key:?}");
        }
    }
    assert!(ended > 40, "{ended}");
    // The accounts, to the paisa, every evening.
    for (k, mut list) in scripts.into_iter().enumerate() {
        list.sort_by_key(|x| x.0);
        let list: Vec<Script> = list.into_iter().map(|x| x.1).collect();
        let closes: Closes = list.iter().map(|s| s.stock).collect::<std::collections::BTreeSet<_>>().into_iter().map(|s| (s, (0, m.stocks[s as usize].1.iter().map(|b| b.close as f32).collect()))).collect();
        let run = account::run(&list, &closes, &market.days, FROM, 1_299, Rules_ { capital: r.capital, risk: 1.0, idle: 0.0 }, Order::Given, &r.charges);
        for (d, (day, equity)) in days.iter().zip(&run.equity) {
            assert_eq!(d.day, day_str(*day));
            // The study keeps closes to seven figures.
            assert!((d.books[k].equity / equity - 1.0).abs() < 1e-6, "book {k} on {}: {} is not {equity}", d.day, d.books[k].equity);
        }
        let passed: usize = days.iter().map(|d| d.books[k].passed.len()).sum();
        assert_eq!(passed, run.passed);
        assert!(passed > 0, "more signals than places at some time");
    }
    // The books never hold more than ten, nor buy without the cash.
    let s = seen_by(&m, &r, &days);
    assert!(s.open.len() <= 10 && s.cash >= 0.0 && !s.sold.is_empty() && s.lines.len() == 400, "{} {} {}", s.open.len(), s.cash, s.sold.len());
    assert_eq!(s.every.bought, bought.len() / 2);
}
use super::super::account::Rules as Rules_;

#[test]
fn evening_by_evening_as_caught_up_and_nothing_read_ahead() {
    let m = coiled(22, 0.0, 0.006, 50, 1_000);
    let r = rules(&m, 700);
    let mut s = State::new(&r);
    let mut each = Vec::new();
    for at in 700..745 {
        // Only the prices there were that evening.
        each.extend(go(&upto(&m, at), &r, &mut s, at));
    }
    let once = go(&m, &r, &mut State::new(&r), 744);
    assert_eq!((each.len(), once.len()), (45, 45));
    for (a, b) in each.iter().zip(&once) {
        assert_eq!(&DayRecord { late: b.late, ..a.clone() }, b, "{}", b.day);
    }
    // Marked: all but the last, which was on time.
    assert_eq!(once.iter().filter(|d| d.late).count(), 44);
    assert!(each.iter().any(|d| !d.seen.is_empty()) && each.iter().any(|d| !d.bought.is_empty()));
    // What the days add up to is the state, and a day done is not done again.
    assert_eq!(State::of(&r, each.iter()), s);
    assert!(go(&m, &r, &mut s, 744).is_empty());
    // Nothing before the start, and a holiday is no day.
    assert_eq!(once[0].day, r.from);
    assert!(once[0].bought.is_empty(), "the first buys are the next morning's");
    let holiday = Rules { from: day_str(m.nifty[699].day + 1), ..r.clone() };
    assert_eq!(track::due(&holiday, &State::new(&holiday), &m.nifty, m.nifty[701].day).len(), track::due(&r, &State::new(&r), &m.nifty, m.nifty[701].day).len());
    // Each list draws as many as there are signals, never one twice.
    for d in &once {
        for l in 0..LISTS as u8 {
            assert!(d.drawn.iter().filter(|x| x.1.contains(&l)).count() <= d.seen.len());
        }
    }
}

/// A market, its track to a session, and a stock the main account holds then with what it was bought for.
fn holding(at: usize) -> (Made_, Rules, State, Vec<DayRecord>, String) {
    let m = coiled(21, 0.004, 0.006, 90, 1_300);
    let r = rules(&m, FROM);
    let mut s = State::new(&r);
    let days = go(&upto(&m, at), &r, &mut s, at);
    let v = track::view(&r, &s, &m.nifty);
    // Held yet some sessions on.
    let later = seen_by(&m, &r, &go(&m, &r, &mut State::new(&r), at + 15));
    let name = v.open.iter().find(|o| later.open.iter().any(|l| l.symbol == o.symbol && l.bought == o.bought)).unwrap().symbol.clone();
    (m, r, s, days, format!("{name}_NS"))
}

fn stock<'a>(m: &'a mut Made_, name: &str) -> &'a mut Vec<DayBar> {
    &mut m.stocks.iter_mut().find(|s| s.0 == name).unwrap().1
}

fn times(b: &mut DayBar, f: f64) {
    (b.open, b.high, b.low, b.close, b.volume) = (b.open * f, b.high * f, b.low * f, b.close * f, b.volume / f);
}

#[test]
fn a_split_and_a_new_name_change_no_result() {
    let (mut m, r, s, _, name) = holding(1_000);
    let plain = {
        let mut s = s.clone();
        go(&m, &r, &mut s, 1_010);
        track::view(&r, &s, &m.nifty)
    };
    // 1:5, and known: every price of it, the past's too, is a fifth from here on. And it has a new name.
    stock(&mut m, &name).iter_mut().for_each(|b| times(b, 0.2));
    m.stocks.iter_mut().find(|x| x.0 == name).unwrap().0 = "NEWNAME_NS".into();
    let mut after = s.clone();
    let days = go(&m, &r, &mut after, 1_001);
    assert_eq!(days[0].scaled.len(), 1);
    assert!((days[0].scaled[0].1 - 0.2).abs() < 1e-9 && days[0].renamed == [(name.clone(), "NEWNAME_NS".to_string())]);
    assert!(days[0].notes.iter().any(|n| n.kind == "scaled") && days[0].notes.iter().any(|n| n.kind == "renamed"));
    go(&m, &r, &mut after, 1_010);
    let v = track::view(&r, &after, &m.nifty);
    let old = plain.open.iter().find(|o| format!("{}_NS", o.symbol) == name).unwrap();
    let new = v.open.iter().find(|o| o.symbol == "NEWNAME").unwrap();
    close_to(new.paid, old.paid / 5.0, "paid");
    close_to(new.level, old.level / 5.0, "level");
    close_to(new.worth, old.worth, "worth");
    close_to(new.ret, old.ret, "ret");
}

#[test]
fn a_corrected_bar_is_told_and_changes_nothing() {
    let (mut m, r, s, _, name) = holding(1_000);
    let plain = {
        let mut s = s.clone();
        go(&m, &r, &mut s, 1_010);
        track::view(&r, &s, &m.nifty)
    };
    // Three days ago it closed half as high, says a file of today: under any stop.
    times(&mut stock(&mut m, &name)[997], 0.5);
    let mut after = s;
    let days = go(&m, &r, &mut after, 1_010);
    let told: Vec<_> = days.iter().flat_map(|d| &d.notes).filter(|n| n.kind == "revised").collect();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!((told[0].figure.unwrap() + 50.0).abs() < 1e-6 && told[0].day == day_str(m.nifty[997].day));
    let v = track::view(&r, &after, &m.nifty);
    let of = |v: &View| v.open.iter().find(|o| format!("{}_NS", o.symbol) == name).cloned().unwrap();
    assert_eq!(of(&v), of(&plain));
}

#[test]
fn a_torn_price_sets_the_trade_aside_and_an_ended_stock_is_written_out() {
    let (m, r, s, first, name) = holding(1_000);
    let held = track::view(&r, &s, &m.nifty).open.iter().find(|o| format!("{}_NS", o.symbol) == name).cloned().unwrap();
    // In ten with nobody told.
    let mut torn = upto(&m, 1_010);
    stock(&mut torn, &name)[1_001..].iter_mut().for_each(|b| times(b, 0.1));
    let mut after = s.clone();
    let days = go(&torn, &r, &mut after, 1_010);
    let v = track::view(&r, &after, &torn.nifty);
    let out = v.sold.iter().find(|x| x.symbol == held.symbol && x.bought == held.bought).unwrap();
    assert_eq!((out.why.as_str(), out.sold.as_str(), out.price), ("torn", days[0].day.as_str(), held.now));
    // Its money is back at the last close, and it is no trade of the question's.
    close_to(out.gain, held.gain, "gain");
    assert!(days[0].notes.iter().any(|n| n.kind == "torn" && n.figure.unwrap() < -80.0));
    let all: Vec<DayRecord> = first.iter().chain(&days).cloned().collect();
    let mains: std::collections::BTreeSet<&Key> = all.iter().flat_map(|d| &d.bought).filter(|b| b.main && !b.key.own).map(|b| &b.key).collect();
    let over: Vec<&track::Sale> = all.iter().flat_map(|d| &d.sold).filter(|x| x.came.is_some() && mains.contains(&x.key)).collect();
    assert!(over.iter().any(|x| x.why == "torn"));
    assert_eq!(State::of(&r, all.iter()).closed(), over.iter().filter(|x| x.why != "torn").count());
    // Its last day was the 1,000th session: held at that close for ten days, then written out at it.
    let mut ended = upto(&m, 1_020);
    stock(&mut ended, &name).truncate(1_001);
    let mut after = s;
    let days = go(&ended, &r, &mut after, 1_020);
    let sale = days.iter().flat_map(|d| d.sold.iter().map(move |x| (d, x))).find(|(_, x)| x.key.stock == name && !x.key.own && x.key.day == held.bought).unwrap();
    assert_eq!((sale.1.why.as_str(), sale.1.price), ("gone", held.now));
    let wait = parse_day(&sale.0.day).unwrap() - ended.nifty[1_000].day;
    assert!((11..=15).contains(&wait), "{wait}");
    assert!(sale.0.books[0].ops.iter().any(|o| o.stock == name && o.units < 0.0 && o.charge == 0.0));
}

#[test]
fn the_time_it_needs_comes_of_the_study_s_spread() {
    use super::super::setups::{Row, SetupsResult};
    let row = |ci: [f64; 2], days: f64| Row { setup: "main".into(), trigger: "inside".into(), exit: "trail".into(), trades: 2_400, days, against_random: Gap { ci90: Some(ci), ..Gap::default() }, ..Row::default() };
    // 378 of 1,512 sessions are its run-up: six of eight years.
    let study = |ci: [f64; 2], days: f64| SetupsResult { from: "2018-01-01".into(), to: "2026-01-01".into(), sessions: 1_512, rows: vec![row(ci, days)], ..SetupsResult::default() };
    // A standard error of 4 points over six years: for 10 points, 6 × (2.8 × 4 / 10)² = 7.53 years.
    let n = Need::of(Some(&study([-6.58, 6.58], 152.0)));
    assert_eq!(n.months, 91);
    assert!((n.spread.unwrap() - 4.0).abs() < 1e-9 && (n.years.unwrap() - 6.0).abs() < 0.01 && (n.sees.unwrap() - 10.0).abs() < 0.1);
    // 2,400 in 72 months, those of the last five not over.
    assert_eq!(n.trades, 2_866);
    // However steady, five times a trade's length; and a year at the least.
    assert_eq!((Need::of(Some(&study([-0.5, 0.5], 152.0))).months, Need::of(Some(&study([-0.5, 0.5], 30.0))).months), (25, 15));
    assert_eq!((Need::of(None).months, Need::of(None).sees), (36, None));
}

#[test]
fn the_verdict_is_said_once_when_the_time_is_over_and_not_before() {
    let m = coiled(23, 0.0, 0.0, 60, 1_700);
    let r = Rules { need: Need { months: 30, trades: 40, ..Need::default() }, ..rules(&m, 500) };
    let days = go(&m, &r, &mut State::new(&r), 1_699);
    let said: Vec<&DayRecord> = days.iter().filter(|d| d.verdict.is_some()).collect();
    assert_eq!(said.len(), 1);
    assert!(parse_day(&said[0].day).unwrap() - parse_day(&r.from).unwrap() >= 913);
    // The setups lead nowhere here.
    assert_eq!(said[0].verdict.as_ref().unwrap().verdict, "luck");
    let v = seen_by(&m, &r, &days);
    assert_eq!(v.verdict, said[0].verdict);
    let early = seen_by(&m, &r, &days[..200]);
    assert!(early.verdict.is_none() && early.months < 30.0);
    // Rules of another version are read, and not gone on with.
    let old = Rules { version: VERSION + 1, ..r };
    let clock = |_: Day, _: Option<Day>| (0, false);
    assert!(catch_up(&m, &old, &mut State::new(&old), m.nifty[1_699].day, &AtomicBool::new(false), Desk { clock: &clock, keep: &mut |_| Ok(()) }).is_err());
    assert!(!seen_by(&m, &old, &days[..50]).current);
}
