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
    by(prices, today, held, now, |w| begin(KEY, &mut s, w)).unwrap();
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
    assert_eq!(mine(&set(1200.0, "2026-11-02", Some("2026-11-04"), &after, &built, &none, evening(ex))).avg, 240.0);
    assert_eq!(mine(&set(240.0, "2026-11-02", Some("2026-11-05"), &after, &built, &none, evening(ex))).avg, 240.0);
    let mut s = row(trail(1200.0));
    let got = by(&after, &built, &none, evening(ex), |w| begin(KEY, &mut s, w));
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
    // It falls under any level: still nothing, however many days, until he keeps it.
    let fell = Days(week(&[174.0, 179.8, 176.9, 175.0, 120.0, 118.0]), events, notice);
    assert!(seen(&mut all, &fell, &unlisted(), &held, evening(day("2026-11-09"))).is_empty());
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
fn a_large_dividend_is_said_and_a_small_one_not() {
    let held = book(&[("2026-11-02", 50.0, 300.0)], "2026-11-02");
    let start = || set(300.0, "2026-11-02", None, &days(week(&[300.0, 300.0])), &unlisted(), &held, evening(day("2026-11-03")));
    let with = |purpose: &str| Days(week(&[300.0, 300.0, 240.0]), Vec::new(), vec![(day("2026-11-04"), purpose.to_string())]);
    let mut all = start();
    let told = seen(&mut all, &with("SPL DIV - RS 45 PER SH / INTDIV RS 9.50 PER SHARE"), &unlisted(), &held, evening(day("2026-11-04")));
    assert_eq!(kinds(&told), [("check", "2026-11-04")]);
    assert!(words(&told).contains("a dividend of 18% of its price"), "{}", words(&told));
    let mut all = start();
    assert_eq!(kinds(&seen(&mut all, &with("INTDIV - RS 3 PER SH"), &unlisted(), &held, evening(day("2026-11-04")))), [("under", "2026-11-04")], "240 is 20% under 300");
    assert_eq!(dividend("BONUS 1:1"), 0.0);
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
    assert_eq!(kinds(&waiting), [("under", "2026-11-04")]);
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
