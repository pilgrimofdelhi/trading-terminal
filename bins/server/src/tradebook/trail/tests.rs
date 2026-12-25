//! The trailing stop worked by hand: its level, what is said and when, and what he holds under it. Invented stocks only.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

use tradoor_engine::charges::ChargesModel;
use tradoor_screens::Bar;

use super::super::context::Event;
use super::super::holding::{Dhan, Lot, Open};
use super::*;
use crate::splits::{Action, Actions, Own};

/// A stock's closes, what the exchange adjusted them for and its notices.
#[derive(Clone, Default)]
struct Days(Vec<(i64, f64)>, Vec<Event>, Vec<(i64, String)>);

impl Prices for Days {
    fn find(&self, names: &[(String, String)]) -> Option<Found> {
        (names[0].0 == "AAA").then(|| Found { symbol: "AAA_NS".into(), sector: None, events: self.1.clone() })
    }
    fn purposes(&self, _: &str) -> Vec<(i64, String)> {
        self.2.clone()
    }
    fn bars(&self, _: &str) -> Vec<Bar> {
        self.0.iter().map(|&(day, c)| Bar { day, open: c, high: c, low: c, close: c, volume: 1.0 }).collect()
    }
    fn nifty(&self) -> HashMap<i64, f64> {
        HashMap::new()
    }
    fn regime(&self) -> BTreeMap<i64, u8> {
        BTreeMap::new()
    }
    fn charges(&self) -> ChargesModel {
        ChargesModel::default()
    }
    fn generation(&self) -> u64 {
        1
    }
}

fn day(s: &str) -> i64 {
    parse_day(s).unwrap()
}
/// Closes on the weekdays from Monday 2 November 2026.
fn week(closes: &[f64]) -> Vec<(i64, f64)> {
    let first = day("2026-11-02");
    closes.iter().enumerate().map(|(i, &c)| (first + (i / 5 * 7 + i % 5) as i64, c)).collect()
}
fn trail(avg: f64) -> Trail {
    Trail { first: 15.0, trail: 20.0, avg, since: "2026-11-02".into(), ..Trail::default() }
}
fn unlisted() -> Today {
    Arc::new(|_| None)
}
/// 18:00 in India on a day: its close is in.
fn evening(d: i64) -> i64 {
    d * 86_400_000 + 45_000_000
}
fn days(closes: Vec<(i64, f64)>) -> Days {
    Days(closes, Vec::new(), Vec::new())
}
/// Weekdays, but for one holiday.
fn trading(d: i64) -> bool {
    !matches!(d.rem_euclid(7), 2 | 3) && d != day("2026-11-10")
}
/// His tradebook's shares, each (day, how many, at).
fn book(lots: &[(&str, f64, f64)], entry: &str) -> Holdings {
    let lots: Vec<Lot> = lots.iter().map(|&(d, qty, price)| Lot { day: day(d), qty, price }).collect();
    let open = Open { key: KEY.into(), market: Some("AAA_NS".into()), entry: day(entry), lots, doubt: None, parked: false };
    Holdings { open: [(KEY.to_string(), open)].into(), book: Some(day("2026-11-20")), ..Holdings::default() }
}
fn dhan(d: &str, qty: f64, avg: f64) -> Holdings {
    let rows = if qty > 0.0 { vec![(Some("index:AAA_NS".to_string()), "INE111A01017".to_string(), qty, avg)] } else { Vec::new() };
    Holdings { dhan: Some(Dhan { day: day(d), rows }), ..Holdings::default() }
}
const KEY: &str = "INE111A01";

fn by<R>(prices: &Days, today: &Today, held: &Holdings, now: i64, f: impl FnOnce(&World) -> R) -> R {
    f(&World { prices, today, held, trading: &trading, now })
}
fn seen(all: &mut All, prices: &Days, today: &Today, held: &Holdings, now: i64) -> Vec<Say> {
    by(prices, today, held, now, |w| super::look(all, w))
}
/// A look whose message is taken at once.
fn look(all: &mut All, prices: &Days, today: &Today, now: i64) -> Vec<Say> {
    let out = seen(all, prices, today, &Holdings::default(), now);
    said(all, &out);
    out
}
fn row(t: Trail) -> Stop {
    Stop { price: 85.0, on: t.since.clone(), how: "trail".into(), symbol: "AAA".into(), isin: "INE111A01017".into(), trail: Some(t), ..Stop::default() }
}
/// Set now, as a page would, with an average of its own.
fn set(avg: f64, since: &str, terms: Option<&str>, prices: &Days, today: &Today, held: &Holdings, now: i64) -> All {
    let mut s = row(Trail { since: since.into(), terms: terms.map(Into::into), ..trail(avg) });
    by(prices, today, held, now, |w| begin(KEY, &mut s, None, w)).unwrap();
    BTreeMap::from([(KEY.to_string(), s)])
}
fn state(all: &All, prices: &Days, today: &Today, held: &Holdings, now: i64) -> State {
    by(prices, today, held, now, |w| update(KEY, &mut all[KEY].clone(), w))
}
fn at(all: &All, prices: &Days, today: &Today, held: &Holdings, now: i64) -> f64 {
    state(all, prices, today, held, now).walk.unwrap().level
}
fn mine(all: &All) -> &Trail {
    all[KEY].trail.as_ref().unwrap()
}
fn kinds(list: &[Say]) -> Vec<(&str, &str)> {
    list.iter().flat_map(|x| &x.notes).map(|n| (n.kind.as_str(), n.day.as_str())).collect()
}
fn level(avg: f64, closes: &[f64]) -> f64 {
    walk(&trail(avg), avg, &week(closes)).level
}

#[test]
fn the_level_is_the_higher_of_the_two_and_only_rises() {
    // Bought at 100: 85 until a close passes 106.25, 20% under which is 85.
    assert_eq!(level(100.0, &[]), 85.0);
    assert_eq!(level(100.0, &[100.0, 104.0, 106.0]), 85.0);
    assert_eq!(level(100.0, &[100.0, 110.0]), 88.0);
    assert_eq!(level(100.0, &[100.0, 110.0, 150.0, 130.0, 125.0]), 120.0, "the fall from 150 takes nothing back");
    let w = walk(&trail(100.0), 100.0, &week(&[100.0, 150.0, 121.0, 120.0, 119.0]));
    assert_eq!(w.high, Some((day("2026-11-03"), 150.0)));
    // At the level is under it.
    assert_eq!(w.sold, Some(Under { day: day("2026-11-05"), close: 120.0, level: 120.0 }));
    assert_eq!((w.crossed.len(), w.under), (1, true), "one crossing, however many closes under");
}

#[test]
fn closes_of_before_the_first_buy_are_no_matter() {
    let t = Trail { since: "2026-11-04".into(), ..trail(100.0) };
    assert_eq!(walk(&t, 100.0, &week(&[300.0, 300.0, 100.0, 105.0])).level, 85.0);
}

#[test]
fn a_new_buy_moves_the_first_stop_and_never_a_trail_past_it() {
    // 100 bought at 100, 100 more at 90: 95 each, a first stop of 80.75.
    assert_eq!(level(95.0, &[100.0, 90.0, 92.0]), 80.75, "lower than the 85 of before: the trail had not passed it");
    // The trail at 120 by then: the average going to 125 (more bought at 150) leaves 120, to 145 makes it 123.25.
    assert_eq!(level(125.0, &[100.0, 150.0, 140.0]), 120.0);
    assert_eq!(level(90.0, &[100.0, 150.0, 140.0]), 120.0);
    assert_eq!(level(145.0, &[100.0, 150.0, 140.0]), 123.25);
}

fn kept(t: Trail) -> All {
    let kept = t.from.clone();
    BTreeMap::from([(KEY.to_string(), row(Trail { kept, ..t }))])
}

#[test]
fn a_crossing_is_told_once_and_again_only_after_a_recovery() {
    let closes = week(&[100.0, 150.0, 130.0, 119.0, 118.0, 117.0, 125.0, 118.0, 118.0]);
    let mut all = kept(Trail { from: "2026-11-03".into(), ..trail(100.0) });
    let mut said = Vec::new();
    for i in 2..closes.len() {
        let prices = days(closes[..=i].to_vec());
        // Looked at twice an evening, and through a weekend.
        for now in [evening(closes[i].0), evening(closes[i].0) + 3_600_000] {
            said.extend(look(&mut all, &prices, &unlisted(), now).into_iter().map(|t| (i, t.notes[0].close)));
        }
    }
    assert_eq!(said, [(3, 119.0), (7, 118.0)]);
    let s = &all["INE111A01"];
    assert_eq!(s.trail.as_ref().unwrap().told, ["2026-11-05", "2026-11-11"]);
    assert_eq!(s.price, 120.0, "its level, for a server that knows only fixed ones");
}

#[test]
fn days_missed_are_told_of_in_one_word_and_a_holiday_in_none() {
    let closes = week(&[100.0, 150.0, 119.0, 130.0, 118.0, 131.0]);
    let mut all = kept(Trail { from: "2026-11-03".into(), ..trail(100.0) });
    // Off from Tuesday to the Monday after: two crossings, and back over it since.
    let told = look(&mut all, &days(closes.clone()), &unlisted(), evening(day("2026-11-09")));
    assert_eq!(kinds(&told), [("under", "2026-11-04"), ("under", "2026-11-06")]);
    let text = words(&told);
    assert!(text.contains("AAA closed at 118.00 on 6 Nov 2026, under your trailing stop of 120.00. It had gone under it before in the days since the last word (1×).") && text.contains("Its last close, 131.00 on 9 Nov 2026, is back over it (120.00).") && text.ends_with("Nothing was sold and no order was sent."), "{text}");
    // Tuesday the 10th has no session: nothing new to look at.
    assert!(look(&mut all, &days(closes), &unlisted(), evening(day("2026-11-10"))).is_empty());
}

#[test]
fn the_day_s_own_close_counts_from_its_evening() {
    let closes = week(&[100.0, 150.0, 119.0]);
    let last = closes[2].0;
    let mut all = kept(Trail { from: "2026-11-03".into(), ..trail(100.0) });
    // 15:50: the broker's first take, before the closing price is NSE's.
    assert!(look(&mut all, &days(closes.clone()), &unlisted(), last * 86_400_000 + 37_200_000).is_empty());
    assert_eq!(look(&mut all, &days(closes), &unlisted(), last * 86_400_000 + 39_600_000).len(), 1, "16:30");
}

#[test]
fn a_corrected_close_is_taken_back_once_and_the_next_fall_told() {
    let now = |d: &str| evening(day(d));
    let first = |n: &[f64]| days(week(n));
    let mut all = kept(Trail { from: "2026-11-03".into(), ..trail(100.0) });
    assert_eq!(look(&mut all, &first(&[100.0, 150.0, 119.9]), &unlisted(), now("2026-11-04")).len(), 1);
    // The exchange's file says 120.10, over it.
    let back = look(&mut all, &first(&[100.0, 150.0, 120.1]), &unlisted(), now("2026-11-04"));
    assert_eq!(kinds(&back), [("over", "2026-11-04")]);
    assert!(words(&back).contains("Correction: AAA closed at 120.10 on 4 Nov 2026 by the final figures, over your trailing stop of 120.00"), "{}", words(&back));
    assert!(look(&mut all, &first(&[100.0, 150.0, 120.1]), &unlisted(), now("2026-11-04")).is_empty());
    assert_eq!(kinds(&look(&mut all, &first(&[100.0, 150.0, 120.1, 119.0]), &unlisted(), now("2026-11-05"))), [("under", "2026-11-05")]);
    // Corrected before anybody was told: nothing is said of either.
    let mut all = kept(Trail { from: "2026-11-03".into(), ..trail(100.0) });
    assert_eq!(seen(&mut all, &first(&[100.0, 150.0, 119.9]), &unlisted(), &Holdings::default(), now("2026-11-04")).len(), 1);
    assert!(look(&mut all, &first(&[100.0, 150.0, 120.1]), &unlisted(), now("2026-11-04")).is_empty());
    // The other way: a close corrected to under it is told, late.
    let mut all = kept(Trail { from: "2026-11-03".into(), ..trail(100.0) });
    assert!(look(&mut all, &first(&[100.0, 150.0, 120.1]), &unlisted(), now("2026-11-04")).is_empty());
    assert_eq!(look(&mut all, &first(&[100.0, 150.0, 119.9]), &unlisted(), now("2026-11-05")).len(), 1);
}

#[test]
fn set_under_water_it_says_so_once_and_waits_for_the_next_fall() {
    let closes = week(&[100.0, 84.0, 80.0, 83.0, 90.0, 84.0]);
    let prices = |n: usize| days(closes[..n].to_vec());
    let mut all = set(100.0, "2026-11-02", None, &prices(3), &unlisted(), &Holdings::default(), evening(day("2026-11-04")));
    assert!(mine(&all).known, "he was told in the box");
    assert!(look(&mut all, &prices(4), &unlisted(), evening(day("2026-11-05"))).is_empty());
    assert!(look(&mut all, &prices(5), &unlisted(), evening(day("2026-11-06"))).is_empty());
    assert_eq!(look(&mut all, &prices(6), &unlisted(), evening(day("2026-11-09"))).len(), 1);
}

#[test]
fn a_file_that_comes_after_the_stop_was_set_is_still_told() {
    // Set at 17:00 on Wednesday, the day's file in at 19:00: by the clock its close was in, and it was not.
    let wednesday = day("2026-11-04");
    let at_five = wednesday * 86_400_000 + 41_400_000;
    let before = days(week(&[100.0, 150.0]));
    let mut all = set(100.0, "2026-11-02", None, &before, &unlisted(), &Holdings::default(), at_five);
    assert_eq!(mine(&all).from, "2026-11-03");
    let after = days(week(&[100.0, 150.0, 119.0]));
    assert_eq!(kinds(&look(&mut all, &after, &unlisted(), evening(wednesday) + 3_600_000)), [("under", "2026-11-04")]);
}

#[test]
fn a_changed_average_loses_no_crossing_of_before_it() {
    let held = book(&[("2026-11-02", 100.0, 100.0)], "2026-11-02");
    let mut all = set(100.0, "2026-11-02", None, &days(week(&[100.0, 100.0])), &unlisted(), &held, evening(day("2026-11-03")));
    // 84 on Wednesday, under 85; that evening his file has 100 more bought at 60: 80 each, a first stop of 68, and 80 the trail.
    let more = book(&[("2026-11-02", 100.0, 100.0), ("2026-11-04", 100.0, 60.0)], "2026-11-02");
    let prices = days(week(&[100.0, 100.0, 84.0]));
    let told = seen(&mut all, &prices, &unlisted(), &more, evening(day("2026-11-04")));
    assert_eq!((kinds(&told), told[0].notes[0].level), (vec![("under", "2026-11-04")], 85.0));
    assert_eq!((mine(&all).avg, at(&all, &prices, &unlisted(), &more, evening(day("2026-11-04")))), (80.0, 80.0));
}

// ---------------------------------------------------------------- what he holds

#[test]
fn his_average_is_the_server_s_whatever_a_page_says() {
    // Two pages, one with an old file: 100 each says 100, the tradebook here 95.
    let held = book(&[("2026-11-02", 100.0, 100.0), ("2026-11-03", 100.0, 90.0)], "2026-11-02");
    let prices = days(week(&[100.0, 92.0]));
    let now = evening(day("2026-11-03"));
    for page in [100.0, 95.0, 19.0] {
        assert_eq!(at(&set(page, "2026-11-03", None, &prices, &unlisted(), &held, now), &prices, &unlisted(), &held, now), 80.75, "{page}");
    }
    // Dhan's beside them: 200 at 95 and 100 at 110 are 300 at 100.
    let two = Holdings { dhan: dhan("2026-11-03", 100.0, 110.0).dhan, ..book(&[("2026-11-02", 100.0, 100.0), ("2026-11-03", 100.0, 90.0)], "2026-11-02") };
    let all = set(1.0, "2026-11-03", None, &prices, &unlisted(), &two, now);
    assert_eq!((mine(&all).avg, mine(&all).since.as_str()), (100.0, "2026-11-02"));
    // In neither: the page's, and that is said.
    let all = set(100.0, "2026-11-02", None, &prices, &unlisted(), &Holdings::default(), now);
    assert_eq!(at(&all, &prices, &unlisted(), &Holdings::default(), now), 85.0);
    assert!(state(&all, &prices, &unlisted(), &Holdings::default(), now).note.unwrap().contains("not in your tradebook"));
    // The tradebook unreadable is not shares sold.
    let mut all = set(95.0, "2026-11-02", None, &prices, &unlisted(), &held, now);
    seen(&mut all, &prices, &unlisted(), &Holdings { broken: true, ..Holdings::default() }, now);
    assert!(!mine(&all).gone);
}

#[test]
fn a_part_sold_keeps_the_day_and_sold_out_it_sleeps() {
    let prices = days(week(&[100.0, 150.0, 118.0, 130.0]));
    let now = evening(day("2026-11-05"));
    let mut all = set(100.0, "2026-11-02", None, &prices, &unlisted(), &book(&[("2026-11-02", 100.0, 100.0), ("2026-11-04", 50.0, 118.0)], "2026-11-02"), now);
    seen(&mut all, &prices, &unlisted(), &book(&[("2026-11-04", 50.0, 118.0)], "2026-11-02"), now);
    assert_eq!((mine(&all).since.as_str(), mine(&all).avg, mine(&all).gone), ("2026-11-02", 118.0, false));
    // Sold out by the tradebook: at once, and nothing said after.
    let none = Holdings { book: Some(day("2026-11-05")), ..Holdings::default() };
    seen(&mut all, &prices, &unlisted(), &none, now);
    assert_eq!((mine(&all).gone, mine(&all).gone_on.as_str()), (true, "2026-11-05"));
    assert!(seen(&mut all, &days(week(&[100.0, 150.0, 118.0, 130.0, 60.0 * 1.5])), &unlisted(), &none, evening(day("2026-11-06"))).is_empty());
    // Bought again: another position, still asleep. The same one back (a file corrected), awake.
    seen(&mut all, &prices, &unlisted(), &book(&[("2026-11-05", 10.0, 130.0)], "2026-11-05"), now);
    assert!(mine(&all).gone);
    seen(&mut all, &prices, &unlisted(), &book(&[("2026-11-04", 50.0, 118.0)], "2026-11-02"), now);
    assert!(!mine(&all).gone);
}

#[test]
fn dhan_empty_for_a_day_puts_nothing_to_sleep() {
    let prices = days(week(&[100.0, 150.0, 130.0, 130.0, 130.0, 130.0]));
    let mut all = set(100.0, "2026-11-02", None, &prices, &unlisted(), &dhan("2026-11-04", 40.0, 100.0), evening(day("2026-11-04")));
    // DH-907 all Thursday; Friday it answers again.
    for h in [0, 3_600_000] {
        seen(&mut all, &prices, &unlisted(), &dhan("2026-11-05", 0.0, 0.0), evening(day("2026-11-05")) + h);
        assert!(!mine(&all).gone);
    }
    seen(&mut all, &prices, &unlisted(), &dhan("2026-11-06", 40.0, 100.0), evening(day("2026-11-06")));
    assert_eq!((mine(&all).gone, mine(&all).dhan.as_ref().unwrap().empty.clone()), (false, None));
    // Empty on Friday and on Monday: sold. The same shares back on Wednesday: awake; others: not.
    seen(&mut all, &prices, &unlisted(), &dhan("2026-11-06", 0.0, 0.0), evening(day("2026-11-06")));
    seen(&mut all, &prices, &unlisted(), &dhan("2026-11-09", 0.0, 0.0), evening(day("2026-11-09")));
    assert!(mine(&all).gone);
    let mut other = all.clone();
    seen(&mut other, &prices, &unlisted(), &dhan("2026-11-11", 15.0, 129.0), evening(day("2026-11-11")));
    assert!(mine(&other).gone);
    seen(&mut all, &prices, &unlisted(), &dhan("2026-11-11", 40.0, 100.0), evening(day("2026-11-11")));
    assert!(!mine(&all).gone);
}

// ---------------------------------------------------------------- splits

/// A stock before and after an action on Thursday 5 November: listed ahead that morning, in the bars by the evening.
fn over(factor: f64, last: f64) -> (i64, Today, Today) {
    let ex = day("2026-11-05");
    let action = Action { day: ex, factor, words: "1:5 split".into() };
    let listed = Actions { built: ex - 1, traded: ex - 1, ahead: vec![action.clone()], last, ..Actions::default() };
    let built = Actions { built: ex, traded: ex, done: vec![action], last: last * factor, ..Actions::default() };
    let of = |a: Actions, own: Own| -> Today { Arc::new(move |_| Some((a.clone(), own))) };
    (ex, of(listed, None), of(built, None))
}
fn bonus(factor: f64) -> Vec<Event> {
    vec![Event { day: day("2026-11-05"), factor, kind: Kind::Split }]
}

#[test]
fn a_split_scales_it_from_the_ex_date_s_morning() {
    // 1:5: 1,000 paid, 1,500 the highest close; the chart's bars scaled that evening.
    let (ex, listed, built) = over(0.2, 1400.0);
    let mut all = kept(Trail { from: "2026-11-04".into(), ..trail(1000.0) });
    let before = days(week(&[1000.0, 1500.0, 1400.0]));
    let none = Holdings::default();
    let morning = ex * 86_400_000 + 9_000_000;
    assert_eq!(at(&all, &before, &listed, &none, morning - 86_400_000), 1200.0);
    assert_eq!(at(&all, &before, &listed, &none, morning), 240.0, "before the open of the ex-date");
    assert!(look(&mut all, &before, &listed, morning).is_empty());
    let after = Days(week(&[200.0, 300.0, 280.0, 270.0]), bonus(0.2), Vec::new());
    assert_eq!(at(&all, &after, &built, &none, evening(ex)), 240.0);
    assert!(look(&mut all, &after, &built, evening(ex)).is_empty(), "a split is no fall");
    let fell = Days(week(&[200.0, 300.0, 280.0, 270.0, 239.0]), bonus(0.2), Vec::new());
    assert_eq!(look(&mut all, &fell, &built, evening(day("2026-11-06")))[0].notes[0].level, 240.0);
    assert_eq!((all[KEY].price * all[KEY].factor(&fell, &built, evening(day("2026-11-06")))).round(), 240.0);
}

#[test]
fn a_page_left_open_over_a_split_changes_nothing() {
    // The tradebook here: 10 at 1,200, 50 at 240 once the split is in the bars. No page is asked.
    let (ex, listed, built) = over(0.2, 1400.0);
    let (old, new) = (book(&[("2026-11-02", 10.0, 1200.0)], "2026-11-02"), book(&[("2026-11-02", 50.0, 240.0)], "2026-11-02"));
    let before = days(week(&[1200.0, 1300.0, 1400.0]));
    let after = Days(week(&[240.0, 260.0, 280.0, 270.0]), bonus(0.2), Vec::new());
    let mut all = set(1200.0, "2026-11-02", None, &before, &listed, &old, evening(ex - 1));
    let morning = ex * 86_400_000 + 9_000_000;
    assert!(seen(&mut all, &before, &listed, &old, morning).is_empty());
    assert_eq!(at(&all, &before, &listed, &old, morning), 224.0);
    assert!(seen(&mut all, &after, &built, &new, evening(ex)).is_empty());
    assert_eq!(at(&all, &after, &built, &new, evening(ex)), 224.0, "20% under 280, over 204");
    // Kept again on that page, which still has 1,200: the server's own.
    let again = set(1200.0, "2026-11-02", Some("2026-11-04"), &after, &built, &new, evening(ex));
    assert_eq!((mine(&again).avg, at(&again, &after, &built, &new, evening(ex))), (240.0, 224.0));
}

#[test]
fn where_only_the_page_knows_it_says_of_which_day_s_shares() {
    let (ex, _, built) = over(0.2, 1400.0);
    let after = Days(week(&[240.0, 260.0, 280.0, 270.0]), bonus(0.2), Vec::new());
    let none = Holdings::default();
    for (avg, of) in [(1200.0, "2026-11-04"), (240.0, "2026-11-05")] {
        let st = state(&set(avg, "2026-11-02", Some(of), &after, &built, &none, evening(ex)), &after, &built, &none, evening(ex));
        assert_eq!((st.avg, st.walk.unwrap().level), (240.0, 224.0));
    }
    let mut s = row(trail(1200.0));
    let got = by(&after, &built, &none, evening(ex), |w| begin(KEY, &mut s, None, w));
    assert!(got.unwrap_err().contains("load it again"), "a page of before says nothing of the day");
}

#[test]
fn a_bonus_after_a_rise_of_half_with_dhan_late() {
    // 1,000 paid, 1,500 the close before; 1:1 on the 5th: 500 paid, 750. The old look at it took 1,000 for a price of after.
    let (ex, listed, built) = over(0.5, 1500.0);
    let before = days(week(&[1000.0, 1200.0, 1500.0]));
    let mut all = set(1000.0, "2026-11-02", None, &before, &listed, &dhan("2026-11-04", 40.0, 1000.0), evening(ex - 1));
    assert_eq!(at(&all, &before, &listed, &dhan("2026-11-04", 40.0, 1000.0), evening(ex - 1)), 1200.0);
    let after = Days(week(&[500.0, 600.0, 750.0, 740.0, 745.0]), bonus(0.5), Vec::new());
    for (d, held) in [("2026-11-05", dhan("2026-11-05", 40.0, 1000.0)), ("2026-11-06", dhan("2026-11-06", 40.0, 1000.0)), ("2026-11-06", dhan("2026-11-06", 80.0, 500.0))] {
        assert!(seen(&mut all, &after, &built, &held, evening(day(d))).is_empty());
        let st = state(&all, &after, &built, &held, evening(day(d)));
        assert_eq!((st.avg, st.walk.unwrap().level), (500.0, 600.0), "{d}");
    }
}

// ---------------------------------------------------------------- odd days

#[test]
fn a_demerger_the_exchange_adjusts_for_holds_the_word_back() {
    // 300 paid; on the 5th half the business goes, 0.58: the bars of before scaled, his cost not.
    let ex = day("2026-11-05");
    let events = vec![Event { day: ex, factor: 0.58, kind: Kind::Other }];
    let notice = vec![(ex, "DEMERGER".to_string())];
    let held = book(&[("2026-11-02", 50.0, 300.0)], "2026-11-02");
    let before = days(week(&[300.0, 310.0, 305.0]));
    let mut all = set(300.0, "2026-11-02", None, &before, &unlisted(), &held, evening(ex - 1));
    let after = Days(week(&[174.0, 179.8, 176.9, 175.0]), events.clone(), notice.clone());
    let told = seen(&mut all, &after, &unlisted(), &held, evening(ex));
    assert_eq!(kinds(&told), [("check", "2026-11-05")]);
    let text = words(&told);
    assert!(text.contains("AAA: price adjusted or unusual on 5 Nov 2026 (a demerger). Check this stop: it is on hold"), "{text}");
    said(&mut all, &told);
    // It falls under the adjusted level, the lower of the two: told, on hold or not, and once.
    let fell = Days(week(&[174.0, 179.8, 176.9, 175.0, 120.0, 118.0]), events, notice);
    let told = seen(&mut all, &fell, &unlisted(), &held, evening(day("2026-11-09")));
    assert_eq!((kinds(&told), told[0].notes[0].level), (vec![("under", "2026-11-06")], 147.9));
    assert!(words(&told).contains("whether its odd price was an adjustment or a real fall"), "{}", words(&told));
    said(&mut all, &told);
    assert!(state(&all, &fell, &unlisted(), &held, evening(day("2026-11-09"))).odd.is_some());
    by(&fell, &unlisted(), &held, evening(day("2026-11-09")), |w| settle(KEY, all.get_mut(KEY).unwrap(), false, w));
    // 174 less 15% is 147.90; 179.80 less 20% is 143.84. Under it as he kept it, and that he saw.
    let st = state(&all, &fell, &unlisted(), &held, evening(day("2026-11-09")));
    assert_eq!((st.odd, st.walk.unwrap().level, mine(&all).known), (None, 147.9, true));
    assert!(seen(&mut all, &fell, &unlisted(), &held, evening(day("2026-11-09"))).is_empty());
}

#[test]
fn a_fall_nobody_explains_is_asked_about_and_settled_either_way() {
    // 50% in a day, and nothing recorded: a split the exchange's list has not, or a crash.
    let held = book(&[("2026-11-02", 50.0, 300.0)], "2026-11-02");
    let prices = days(week(&[300.0, 320.0, 160.0, 158.0]));
    let now = evening(day("2026-11-05"));
    let start = || set(300.0, "2026-11-02", None, &days(week(&[300.0, 320.0])), &unlisted(), &held, evening(day("2026-11-03")));
    let mut all = start();
    let told = seen(&mut all, &prices, &unlisted(), &held, now);
    assert_eq!(kinds(&told), [("check", "2026-11-04")]);
    assert!(words(&told).contains("it closed 50% lower in a day"));
    // An adjustment: 150 paid, 160 the highest close.
    let mut adjusted = all.clone();
    by(&prices, &unlisted(), &held, now, |w| settle(KEY, adjusted.get_mut(KEY).unwrap(), false, w));
    let st = state(&adjusted, &prices, &unlisted(), &held, now);
    assert_eq!((st.odd, st.walk.as_ref().unwrap().level, st.walk.unwrap().under), (None, 128.0, false));
    // A real fall: 256 it is, and under it he knows.
    by(&prices, &unlisted(), &held, now, |w| settle(KEY, all.get_mut(KEY).unwrap(), true, w));
    let st = state(&all, &prices, &unlisted(), &held, now);
    assert_eq!((st.odd, st.walk.unwrap().level, mine(&all).known), (None, 256.0, true));
    // Kept again in the box instead: seen too, as it stands.
    let again = set(300.0, "2026-11-02", None, &prices, &unlisted(), &held, now);
    assert_eq!(state(&again, &prices, &unlisted(), &held, now).odd, None);
    // A crossing of before the odd day is told all the same.
    let mut all = start();
    let told = seen(&mut all, &days(week(&[300.0, 320.0, 250.0, 125.0])), &unlisted(), &held, now);
    assert_eq!(kinds(&told), [("under", "2026-11-04"), ("check", "2026-11-05")]);
}

#[test]
fn a_large_dividend_takes_the_level_down_and_a_small_one_not() {
    let held = book(&[("2026-11-02", 50.0, 300.0)], "2026-11-02");
    let start = || set(300.0, "2026-11-02", None, &days(week(&[300.0, 300.0])), &unlisted(), &held, evening(day("2026-11-03")));
    let with = |purpose: &str| Days(week(&[300.0, 300.0, 240.0]), Vec::new(), vec![(day("2026-11-04"), purpose.to_string())]);
    let mut all = start();
    // 54.50 of 300 paid out: 255 and 240 become 208.67, and 240 is over it. No hold, and the page says why.
    let large = with("SPL DIV - RS 45 PER SH / INTDIV RS 9.50 PER SHARE");
    let now = evening(day("2026-11-04"));
    assert!(seen(&mut all, &large, &unlisted(), &held, now).is_empty());
    let st = state(&all, &large, &unlisted(), &held, now);
    assert_eq!((st.odd, st.walk.unwrap().level, st.scaled), (None, 208.68, true));
    assert_eq!(st.note.unwrap(), "the level is 18% lower for the dividend of 4 Nov 2026, which you were paid");
    // Worded twice: one dividend.
    let twice = Days(large.0.clone(), Vec::new(), vec![(day("2026-11-04"), "INTDIV - RS 30 PER SH".into()), (day("2026-11-04"), "INTERIM DIVIDEND - RS 30 PER SHARE".into())]);
    assert_eq!(at(&all, &twice, &unlisted(), &held, evening(day("2026-11-05"))), 229.5);
    let mut all = start();
    assert_eq!(kinds(&seen(&mut all, &with("INTDIV - RS 3 PER SH"), &unlisted(), &held, evening(day("2026-11-04")))), [("under", "2026-11-04")], "240 is 20% under 300");
}

/// The reviewer's: 1,000 paid, 0.6 goes with a business on Monday the 9th, and it falls on under its level later.
fn demerged(closes: &[f64]) -> Days {
    let ex = day("2026-11-09");
    Days(week(closes), vec![Event { day: ex, factor: 0.6, kind: Kind::Other }], vec![(ex, "DEMERGER".into())])
}

#[test]
fn a_demerger_is_no_close_under_a_stop_set_days_or_weeks_before() {
    let in_book = || book(&[("2026-11-02", 50.0, 1000.0)], "2026-11-02");
    let held = in_book();
    let mine_at_dhan = |d: &str| dhan(d, 50.0, 1000.0);
    let raw = [1000.0, 1030.0, 1040.0, 1020.0, 1010.0];
    let after: Vec<f64> = raw.iter().map(|c| c * 0.6).chain([610.0]).collect();
    for on in ["2026-11-03", "2026-11-04", "2026-11-06"] {
        for by_dhan in [false, true] {
            let at_set = if by_dhan { mine_at_dhan(on) } else { in_book() };
            let n = week(&raw).iter().filter(|c| c.0 <= day(on)).count();
            let mut all = set(1000.0, "2026-11-02", None, &days(week(&raw[..n])), &unlisted(), &at_set, evening(day(on)));
            let now = evening(day("2026-11-09"));
            let holds = if by_dhan { mine_at_dhan("2026-11-09") } else { in_book() };
            let told = seen(&mut all, &demerged(&after), &unlisted(), &holds, now);
            assert_eq!(kinds(&told), [("check", "2026-11-09")], "set on {on}, by Dhan {by_dhan}");
            assert_eq!(at(&all, &demerged(&after), &unlisted(), &holds, now), 510.0);
        }
    }
    // Weeks before: set on 3 November, the demerger on the 30th.
    let ex = day("2026-11-30");
    let mut long: Vec<f64> = vec![1000.0; 20];
    let mut all = set(1000.0, "2026-11-02", None, &days(week(&long[..2])), &unlisted(), &held, evening(day("2026-11-03")));
    assert!(look(&mut all, &days(week(&long)), &unlisted(), evening(ex - 3)).is_empty());
    long = vec![600.0; 21];
    let prices = Days(week(&long), vec![Event { day: ex, factor: 0.6, kind: Kind::Other }], Vec::new());
    assert_eq!(kinds(&seen(&mut all, &prices, &unlisted(), &held, evening(ex))), [("check", "2026-11-30")]);
}

#[test]
fn after_a_demerger_dhan_s_shares_and_a_page_s_go_by_the_exchange_until_dhan_says_another() {
    let raw = [1000.0, 1030.0, 1040.0, 1020.0, 1010.0];
    let mut closes: Vec<f64> = raw.iter().map(|c| c * 0.6).chain([610.0]).collect();
    let monday = evening(day("2026-11-09"));
    for by_dhan in [true, false] {
        let mine_at = |d: &str, avg: f64| if by_dhan { dhan(d, 50.0, avg) } else { Holdings::default() };
        let mut all = set(1000.0, "2026-11-02", Some("2026-11-03"), &days(week(&raw[..2])), &unlisted(), &mine_at("2026-11-03", 1000.0), evening(day("2026-11-03")));
        let first = seen(&mut all, &demerged(&closes), &unlisted(), &mine_at("2026-11-09", 1000.0), monday);
        said(&mut all, &first);
        by(&demerged(&closes), &unlisted(), &mine_at("2026-11-09", 1000.0), monday, |w| settle(KEY, all.get_mut(KEY).unwrap(), false, w));
        let st = state(&all, &demerged(&closes), &unlisted(), &mine_at("2026-11-09", 1000.0), monday);
        assert_eq!((st.avg, st.walk.as_ref().unwrap().level, st.walk.unwrap().under, mine(&all).known), (600.0, 510.0, false, false), "by Dhan {by_dhan}");
        // Kept again in the box as well: Dhan's shares are the ones of before.
        if by_dhan {
            let mut s = row(Trail { since: "2026-11-02".into(), ..trail(1000.0) });
            by(&demerged(&closes), &unlisted(), &mine_at("2026-11-09", 1000.0), monday, |w| begin(KEY, &mut s, Some(&all[KEY]), w)).unwrap();
            assert_eq!(s.trail.unwrap().avg, 600.0);
        }
        closes.push(400.0);
        let mut fell = all.clone();
        assert_eq!(kinds(&seen(&mut fell, &demerged(&closes), &unlisted(), &mine_at("2026-11-10", 1000.0), evening(day("2026-11-10")))), [("under", "2026-11-10")]);
        closes.pop();
        if by_dhan {
            // Dhan gets to it, by a figure of its own.
            seen(&mut all, &demerged(&closes), &unlisted(), &dhan("2026-11-11", 50.0, 620.0), evening(day("2026-11-11")));
            assert_eq!(state(&all, &demerged(&closes), &unlisted(), &dhan("2026-11-12", 50.0, 620.0), evening(day("2026-11-12"))).avg, 620.0);
        }
    }
}

#[test]
fn a_split_recorded_a_day_late_is_applied_once() {
    let ex = day("2026-11-05");
    let old = book(&[("2026-11-02", 10.0, 1000.0)], "2026-11-02");
    let new = book(&[("2026-11-02", 50.0, 200.0)], "2026-11-02");
    let mut all = set(1000.0, "2026-11-02", None, &days(week(&[1000.0, 1010.0])), &unlisted(), &old, evening(ex - 2));
    let bare = days(week(&[1000.0, 1010.0, 1005.0, 201.0]));
    let told = seen(&mut all, &bare, &unlisted(), &old, evening(ex));
    assert_eq!(kinds(&told), [("check", "2026-11-05")]);
    said(&mut all, &told);
    by(&bare, &unlisted(), &old, evening(ex), |w| settle(KEY, all.get_mut(KEY).unwrap(), false, w));
    assert_eq!(at(&all, &bare, &unlisted(), &old, evening(ex)), 170.0);
    // The exchange's file has it the evening after.
    let (_, _, built) = over(0.2, 1005.0);
    let file = Days(week(&[200.0, 202.0, 201.0, 201.0, 199.0]), bonus(0.2), Vec::new());
    assert!(seen(&mut all, &file, &built, &new, evening(ex + 1)).is_empty());
    let st = state(&all, &file, &built, &new, evening(ex + 1));
    assert_eq!((st.avg, st.walk.unwrap().level, st.odd), (200.0, 170.0, None));
}

#[test]
fn on_hold_it_is_said_again_each_week_and_a_fall_under_both_is_told() {
    let held = book(&[("2026-11-02", 50.0, 300.0)], "2026-11-02");
    let mut closes = vec![300.0, 300.0, 150.0];
    let mut all = set(300.0, "2026-11-02", None, &days(week(&closes[..2])), &unlisted(), &held, evening(day("2026-11-03")));
    let mut told = Vec::new();
    // 255 by a real fall, 127.50 by an adjustment: 140 is under the one, 120 under both.
    for (i, c) in [150.0, 140.0, 140.0, 140.0, 140.0, 140.0, 140.0, 140.0, 140.0, 120.0, 119.0].into_iter().enumerate() {
        closes.truncate(2 + i);
        closes.push(c);
        let prices = days(week(&closes));
        let now = evening(prices.0.last().unwrap().0);
        let out = seen(&mut all, &prices, &unlisted(), &held, now);
        told.extend(out.iter().flat_map(|x| &x.notes).map(|n| (n.kind.clone(), day_str(day_of_ms(now)))));
        if i == 5 {
            assert!(words(&out).contains("Still on hold"), "{}", words(&out));
        }
        said(&mut all, &out);
    }
    let told: Vec<(&str, &str)> = told.iter().map(|(k, d)| (k.as_str(), d.as_str())).collect();
    assert_eq!(told, [("check", "2026-11-04"), ("check", "2026-11-11"), ("under", "2026-11-17"), ("check", "2026-11-18")]);
}

#[test]
fn woken_under_its_level_it_says_so_once() {
    let held = book(&[("2026-11-02", 50.0, 100.0)], "2026-11-02");
    let none = Holdings { book: Some(day("2026-11-04")), ..Holdings::default() };
    let c = [100.0, 100.0, 100.0, 84.0, 83.0, 82.0];
    let prices = |n: usize| days(week(&c[..n]));
    let mut all = set(100.0, "2026-11-02", None, &prices(2), &unlisted(), &held, evening(day("2026-11-03")));
    seen(&mut all, &prices(3), &unlisted(), &none, evening(day("2026-11-04")));
    assert!(mine(&all).gone);
    assert!(seen(&mut all, &prices(4), &unlisted(), &none, evening(day("2026-11-05"))).is_empty());
    let told = seen(&mut all, &prices(5), &unlisted(), &held, evening(day("2026-11-06")));
    assert_eq!(kinds(&told), [("under", "2026-11-06")]);
    assert!(words(&told).contains("It was asleep, and is at work again"), "{}", words(&told));
    said(&mut all, &told);
    assert!(seen(&mut all, &prices(6), &unlisted(), &held, evening(day("2026-11-09"))).is_empty());
}

#[test]
fn a_stop_set_on_dhan_s_shares_days_after_a_split_asks_him_to_look() {
    let (ex, _, built) = over(0.2, 1400.0);
    let after = Days(week(&[240.0, 260.0, 280.0, 270.0, 271.0, 272.0]), bonus(0.2), Vec::new());
    let mine_at = dhan("2026-11-06", 10.0, 1200.0);
    let mut all = set(1200.0, "2026-11-02", Some("2026-11-06"), &after, &built, &mine_at, evening(ex + 1));
    let asks = |all: &All, held: &Holdings, d: &str| state(all, &after, &built, held, evening(day(d))).note.is_some_and(|n| n.contains("check it"));
    assert!(asks(&all, &mine_at, "2026-11-06"));
    seen(&mut all, &after, &built, &dhan("2026-11-09", 10.0, 1200.0), evening(day("2026-11-09")));
    assert!(asks(&all, &dhan("2026-11-09", 10.0, 1200.0), "2026-11-09"), "still, the day after");
    // Dhan's figure moves: it is of now.
    seen(&mut all, &after, &built, &dhan("2026-11-10", 50.0, 240.0), evening(day("2026-11-10")));
    assert!(!asks(&all, &dhan("2026-11-10", 50.0, 240.0), "2026-11-10"));
}

#[test]
fn prices_that_stop_are_told_of_once_on_the_third_trading_day() {
    let held = book(&[("2026-11-02", 50.0, 100.0)], "2026-11-02");
    let prices = days(week(&[100.0, 101.0, 102.0]));
    let mut all = set(100.0, "2026-11-02", None, &prices, &unlisted(), &held, evening(day("2026-11-04")));
    let mut told = Vec::new();
    // Missing: 5, 6, 9, (the 10th is a holiday), 11.
    for d in day("2026-11-05")..day("2026-11-20") {
        let out = seen(&mut all, &prices, &unlisted(), &held, evening(d));
        told.extend(out.iter().flat_map(|x| &x.notes).map(|n| (n.kind.clone(), day_str(d))));
        assert!(out.is_empty() || words(&out).contains("AAA: your trailing stop is not being checked since 4 Nov 2026"), "{}", words(&out));
        said(&mut all, &out);
    }
    assert_eq!(told, [("silent".to_string(), "2026-11-10".to_string())]);
}

#[test]
fn a_notice_s_rupees_are_read_by_name() {
    use Named::*;
    for (words, want) in [
        ("SPL DIV - RS 45 PER SH / INTDIV RS 9.50 PER SHARE", vec![(Special, 45.0), (Interim, 9.5)]),
        ("INT DIV+SPL DIV RS 10+RS 5", vec![(Interim, 10.0), (Special, 5.0)]),
        ("DIV - RE 0.75 PER SH", vec![(Plain, 0.75)]),
        ("Interim Dividend - Rs. - 18.0000", vec![(Interim, 18.0)]),
        ("FINAL DIVIDEND - RS 5 PER SHARE OF RS 10 EACH", vec![(Final, 5.0)]),
        ("DIVIDEND - RS 7/- PER SHARE AND BONUS 1:1", vec![(Plain, 7.0)]),
        ("FACE VALUE SPLIT (SUB-DIVISION) - FROM RS 10/- PER SHARE TO RS 2/- PER SHARE", vec![]),
        ("FV SPLT FRM RS 10 TO RS 2 / DIV - RS 4 PER SH", vec![(Plain, 4.0)]),
        ("DIV - RS 4 PER SH / FV SPLT FRM RS 10 TO RS 2", vec![(Plain, 4.0)]),
        // As NSE shortens them.
        ("INTDV/SPDV RS 19 & RS 10", vec![(Interim, 19.0), (Special, 10.0)]),
        ("INTDV/SPDV RS14.5&RS10.5", vec![(Interim, 14.5), (Special, 10.5)]),
        ("AGM/DIV/SPDV - RS 4 & 8", vec![(Plain, 4.0), (Special, 8.0)]),
        ("AGM/DV-RS.2.50 PER SHARE", vec![(Plain, 2.5)]),
        ("DIV RS 4/- PER SH AND 8/- PER SH", vec![(Plain, 4.0), (Plain, 8.0)]),
        ("INTERIM DIVIDEND OF RS 5", vec![(Interim, 5.0)]),
        ("DIVIDEND OF RS 5 PER SHARE OF RS 10", vec![(Plain, 5.0)]),
        ("DIVIDEND - FINAL RS 5", vec![(Final, 5.0)]),
        ("FINAL + SPL DIV RS 10 + RS 5", vec![(Final, 10.0), (Special, 5.0)]),
        ("INTDIV-RE.1", vec![(Interim, 1.0)]),
        ("DIV RE.50 PER SH", vec![(Plain, 0.5)]),
        ("DIV RS .75", vec![(Plain, 0.75)]),
        ("DIV/BONUS 1:1 - RS 5", vec![(Plain, 5.0)]),
        // Beside a dividend, and alone: a split's, a bonus's or a rights issue's numbers.
        ("DIV RS 5 & 1:1 BONUS", vec![(Plain, 5.0)]),
        ("DIV RS 5 & 2 BONUS SHARES", vec![(Plain, 5.0)]),
        ("DIV RS 5 & BONUS NCRPS OF RS 10", vec![(Plain, 5.0)]),
        ("DV RS 5/FV SPLT FRM RS 10 TO RE.1", vec![(Plain, 5.0)]),
        ("DIV/RGHTS 1:5 PRM RS 218", vec![]),
        ("DIVIDEND 50%", vec![]),
        ("SUB-DIV FRM RS 10 TO RS 2", vec![]),
        ("SUBDIVISION FROM RS.10 TO RE.1", vec![]),
        ("FV SPLIT RS 10 TO RS 5 & BONUS 1:1", vec![]),
        ("BONUS 1:1 AND FV SPLT FRM RS 10 TO RS 5", vec![]),
        ("CONSOLIDATION FRM RE 1 TO RS 10", vec![]),
        ("BONUS DEBENTURES RS 10", vec![]),
        ("DIV-RS2.50PERSH & 3PERSH", vec![(Plain, 2.5), (Plain, 3.0)]),
        ("DIVRS5", vec![(Plain, 5.0)]),
        ("DIV-RS 4/FVSPLT RS 10 TO RS 2", vec![(Plain, 4.0)]),
        ("FVSPLT FRM RS 10 TO RS 2", vec![]),
        ("CNSLDATNRE1 TO RS10", vec![]),
        ("RIGHTS97:1000@PRMRS140/-", vec![]),
        ("DEMERGER", vec![]),
        ("BONUS 1:1", vec![]),
        ("RGHTS 119:758 PRM RS 218", vec![]),
    ] {
        assert_eq!(dividends(words), want, "{words}");
    }
}

#[test]
fn a_dividend_announced_again_is_one_and_two_true_ones_are_two() {
    let on = |list: &[(&str, &str)]| paid_out(&list.iter().map(|(d, w)| (day(d), w.to_string())).collect::<Vec<_>>()).into_iter().map(|(d, sum)| (day_str(d), sum)).collect::<Vec<_>>();
    let is = |list: &[(&str, &str)], want: &[(&str, f64)]| assert_eq!(on(list), want.iter().map(|(d, s)| (d.to_string(), *s)).collect::<Vec<_>>(), "{list:?}");
    let d = "2026-11-04";
    // Amended, a day apart or not; in other words; both together and apart.
    is(&[(d, "INTDIV - RS 30 PER SH"), (d, "INTDIV - RS 33 PER SH")], &[(d, 33.0)]);
    is(&[(d, "INTDIV - RS 30 PER SH"), ("2026-11-05", "DIVIDEND - RS 33 PER SHARE")], &[("2026-11-05", 33.0)]);
    is(&[(d, "DIV - RS 50 PER SH"), (d, "FINAL DIV RS 30"), (d, "SPL DIV RS 20")], &[(d, 50.0)]);
    is(&[(d, "DIV - RS 50 PER SH"), (d, "DIV - RS 30 PER SH"), (d, "SPL DIV RS 20")], &[(d, 50.0)]);
    is(&[(d, "FINAL DIV RS 30 / SPL DIV RS 20"), (d, "FINAL DIV RS 30"), (d, "SPL DIV RS 20")], &[(d, 50.0)]);
    // Put off nine days, and once more.
    is(&[(d, "INTDIV - RS 30 PER SH"), ("2026-11-13", "INTDIV - RS 30 PER SH")], &[("2026-11-13", 30.0)]);
    is(&[(d, "INTDIV - RS 30 PER SH"), ("2026-11-13", "INTDIV - RS 30 PER SH"), ("2026-12-20", "INTDIV - RS 30 PER SH")], &[("2026-12-20", 30.0)]);
    // Amended and then put off; and one put off to near another.
    is(&[(d, "INTDIV - RS 30 PER SH"), (d, "INTDIV - RS 33 PER SH"), ("2026-11-13", "INTDIV - RS 33 PER SH")], &[("2026-11-13", 33.0)]);
    is(&[(d, "INTDIV - RS 90 PER SH"), ("2026-11-06", "INTDIV - RS 5 PER SH"), ("2026-11-20", "INTDIV - RS 5 PER SH")], &[(d, 90.0), ("2026-11-20", 5.0)]);
    // Two true ones: apart on one day, weeks apart by another name or amount, a quarter apart by the same.
    is(&[(d, "DIV - RS 30 PER SH"), (d, "SPL DIV - RS 20 PER SH")], &[(d, 50.0)]);
    is(&[(d, "INTDIV - RS 12 PER SH"), (d, "FINAL DIV - RS 20 PER SH")], &[(d, 32.0)]);
    is(&[(d, "INTDIV - RS 30 PER SH"), ("2026-11-25", "DIV - RS 30 PER SH")], &[(d, 30.0), ("2026-11-25", 30.0)]);
    is(&[(d, "INTDIV - RS 30 PER SH"), ("2026-11-25", "INTDIV - RS 12 PER SH")], &[(d, 30.0), ("2026-11-25", 12.0)]);
    is(&[(d, "INTDIV - RS 30 PER SH"), ("2027-02-03", "INTDIV - RS 30 PER SH")], &[(d, 30.0), ("2027-02-03", 30.0)]);
    // The reviewer's: 300 paid and closed at, 30 amended to 33, the first stop 255 less 11%.
    let held = book(&[("2026-11-02", 50.0, 300.0)], "2026-11-02");
    let all = set(300.0, "2026-11-02", None, &days(week(&[300.0, 300.0])), &unlisted(), &held, evening(day("2026-11-03")));
    let with = Days(week(&[300.0, 300.0, 267.0]), Vec::new(), vec![(day(d), "INTDIV - RS 30 PER SH".into()), (day(d), "INTDIV - RS 33 PER SH".into())]);
    assert_eq!(at(&all, &with, &unlisted(), &held, evening(day(d))), 226.95);
}

#[test]
fn a_dividend_read_otherwise_is_no_fall() {
    let held = book(&[("2026-11-02", 50.0, 300.0)], "2026-11-02");
    let paid = |list: &[(&str, &str)]| list.iter().map(|(d, w)| (day(d), w.to_string())).collect::<Vec<_>>();
    let c = [300.0, 300.0, 250.0, 248.0, 249.0];
    let with = |n: usize, list: &[(&str, &str)]| Days(week(&c[..n]), Vec::new(), paid(list));
    let start = || set(300.0, "2026-11-02", None, &with(2, &[]), &unlisted(), &held, evening(day("2026-11-03")));
    let one = [("2026-11-04", "INTDIV - RS 30 PER SH")];
    // 255 less a tenth is 229.50: 250 and 248 are over it.
    let mut all = start();
    for (n, d) in [(3, "2026-11-04"), (4, "2026-11-05")] {
        assert!(look(&mut all, &with(n, &one), &unlisted(), evening(day(d))).is_empty());
    }
    let settled = all.clone();
    // Put off to the 13th: 255 again, and both under it. The notice changed, not the price.
    let later = [one[0], ("2026-11-13", "INTDIV - RS 30 PER SH")];
    assert!(look(&mut all, &with(4, &later), &unlisted(), evening(day("2026-11-05"))).is_empty());
    let st = state(&all, &with(4, &later), &unlisted(), &held, evening(day("2026-11-05")));
    assert!(st.walk.is_some_and(|w| w.level == 255.0 && w.under));
    assert!(look(&mut all, &with(5, &later), &unlisted(), evening(day("2026-11-06"))).is_empty(), "nor the day after: it was noted");
    // A close not looked at before is told, though the notice changed that same evening.
    let mut all = settled.clone();
    let rose = |n: usize, list| Days(week(&[300.0, 300.0, 256.0, 257.0, 249.0][..n]), Vec::new(), paid(list));
    let mut over = start();
    for (n, d) in [(3, "2026-11-04"), (4, "2026-11-05")] {
        assert!(look(&mut over, &rose(n, &one), &unlisted(), evening(day(d))).is_empty());
    }
    assert_eq!(kinds(&look(&mut over, &rose(5, &later), &unlisted(), evening(day("2026-11-06")))), [("under", "2026-11-06")]);
    // And a close corrected to under it by either reading.
    let corrected = Days(week(&[300.0, 300.0, 250.0, 200.0]), Vec::new(), paid(&[]));
    assert_eq!(kinds(&look(&mut all, &corrected, &unlisted(), evening(day("2026-11-05")))), [("under", "2026-11-05")]);
    // Or a new close so, the evening the notice changed.
    let mut all = settled.clone();
    let fell = Days(week(&[300.0, 300.0, 250.0, 248.0, 200.0]), Vec::new(), paid(&later));
    assert_eq!(kinds(&look(&mut all, &fell, &unlisted(), evening(day("2026-11-06")))), [("under", "2026-11-06")]);
    assert!(look(&mut all, &fell, &unlisted(), evening(day("2026-11-07"))).is_empty(), "once");
    // One added late, over what was told: taken back as before.
    let mut all = start();
    assert_eq!(kinds(&look(&mut all, &with(3, &[]), &unlisted(), evening(day("2026-11-04")))), [("under", "2026-11-04")]);
    assert_eq!(kinds(&look(&mut all, &with(4, &one), &unlisted(), evening(day("2026-11-05")))), [("over", "2026-11-04")]);
}

// ---------------------------------------------------------------- when it does not work, and the telling

#[test]
fn a_check_that_stopped_says_why() {
    let held = Holdings::default();
    let prices = days(week(&[100.0, 110.0, 108.0]));
    let all = kept(Trail { from: "2026-11-03".into(), ..trail(100.0) });
    let late = |d: &str, h: i64| state(&all, &prices, &unlisted(), &held, day(d) * 86_400_000 + h * 3_600_000).late;
    // Wednesday's close held; Thursday morning and evening nothing is missed yet, on Friday Thursday's is.
    assert_eq!((late("2026-11-05", 4), late("2026-11-05", 14)), (None, None));
    assert_eq!(late("2026-11-06", 4).unwrap(), "its prices of 5 Nov 2026 have not come: the last here are of 4 Nov 2026");
    let mut gone = all.clone();
    gone.get_mut(KEY).unwrap().symbol = "BBB".into();
    assert!(state(&gone, &prices, &unlisted(), &held, evening(day("2026-11-06"))).late.unwrap().contains("not among those"));
    assert_eq!(state(&all, &days(Vec::new()), &unlisted(), &held, evening(day("2026-11-06"))).late.unwrap(), "there are no prices of it here");
    let mut all = all;
    look(&mut all, &prices, &unlisted(), evening(day("2026-11-06")));
    assert_eq!(mine(&all).checked, "2026-11-04");
}

#[test]
fn a_tradebook_far_behind_is_said_with_the_close() {
    let mut held = book(&[("2026-11-02", 100.0, 100.0)], "2026-11-02");
    let mut told = |last: &str| {
        held.book = Some(day(last));
        let mut all = set(100.0, "2026-11-02", None, &days(week(&[100.0; 10])), &unlisted(), &held, evening(day("2026-11-13")));
        let mut closes = [100.0; 11];
        closes[10] = 84.0;
        words(&seen(&mut all, &days(week(&closes)), &unlisted(), &held, evening(day("2026-11-16"))))
    };
    // Monday the 16th: 6, 9, 11, 12 and 13 are five trading days; with the 5th, six.
    assert!(!told("2026-11-05").contains("tradebook"));
    assert!(told("2026-11-04").contains("By your tradebook up to 4 Nov 2026: what you sold after it is not known here."));
}

#[tokio::test]
async fn a_message_nobody_took_is_sent_again_after_a_restart_too() {
    let d = std::env::temp_dir().join(format!("stonky-trail-{}-{}", std::process::id(), tradoor_store::now_ms()));
    let stops = Stops::new(&d);
    let mut all = kept(Trail { from: "2026-11-03".into(), ..trail(100.0) });
    let prices = days(week(&[100.0, 150.0, 119.0]));
    let now = evening(day("2026-11-04"));
    let waiting = seen(&mut all, &prices, &unlisted(), &Holdings::default(), now);
    stops.change(|x| *x = all.clone()).unwrap();
    let tried = Arc::new(Mutex::new((0, false)));
    let t = tried.clone();
    let sender: Sender = Arc::new(move |_| { let mut x = t.lock().unwrap(); x.0 += 1; let ok = x.1; Box::pin(async move { ok }) });
    let mut tries = Tries::default();
    send(&stops, waiting.clone(), &sender, &mut tries, now).await;
    // Not before its time; then again, waiting longer each time.
    for (minutes, count) in [(4, 1), (5, 2), (14, 2), (15, 3), (34, 3), (35, 4)] {
        send(&stops, waiting.clone(), &sender, &mut tries, now + minutes * 60_000).await;
        assert_eq!(tried.lock().unwrap().0, count, "{minutes} minutes on");
    }
    // The server started afresh: what waits is on the disk, and a look a week on finds it with nothing new crossed.
    let stops = Stops::new(&d);
    let mut kept_all = stops.all().unwrap();
    let waiting = seen(&mut kept_all, &prices, &unlisted(), &Holdings::default(), now + 7 * 86_400_000);
    // And that no price has come for the week.
    assert_eq!(kinds(&waiting), [("under", "2026-11-04"), ("silent", "2026-11-04")]);
    stops.change(|x| *x = kept_all.clone()).unwrap();
    tried.lock().unwrap().1 = true;
    send(&stops, waiting, &sender, &mut Tries::default(), now + 7 * 86_400_000).await;
    let mut after = stops.all().unwrap();
    assert!(mine(&after).tell.is_empty() && mine(&after).told == ["2026-11-04"]);
    assert!(seen(&mut after, &prices, &unlisted(), &Holdings::default(), now + 7 * 86_400_000).is_empty(), "told once");
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn rows_of_before_read_as_they_did_and_a_server_of_before_reads_the_new() {
    let old = r#"{"INE1":{"price":90.5,"on":"2026-12-01","how":"10%","symbol":"AAA","isin":"INE111A01017","alert":7}}"#;
    let all: All = serde_json::from_str(old).unwrap();
    assert!(all["INE1"].trail.is_none());
    assert_eq!(serde_json::to_string(&all).unwrap(), old, "written as it was: no new word in it");
    // The struct of before, unknown words passed over.
    #[derive(Deserialize)]
    struct Before {
        price: f64,
        on: String,
    }
    let new = serde_json::to_string(&kept(Trail { from: "2026-11-03".into(), ..trail(100.0) })).unwrap();
    let read: BTreeMap<String, Before> = serde_json::from_str(&new).unwrap();
    assert_eq!((read["INE111A01"].price, read["INE111A01"].on.as_str()), (85.0, "2026-11-02"));
}

mod histories;
