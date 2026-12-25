//! The trailing stop worked by hand: its level, and the one word a crossing gets. Invented stocks only.

use std::collections::{BTreeMap, HashMap};

use tradoor_engine::charges::ChargesModel;
use tradoor_screens::Bar;

use super::super::context::Found;
use super::*;
use crate::splits::{Action, Actions, Own};

struct Days(Vec<(i64, f64)>);

impl Prices for Days {
    fn find(&self, names: &[(String, String)]) -> Option<Found> {
        (names[0].0 == "AAA").then(|| Found { symbol: "AAA_NS".into(), sector: None, events: Vec::new() })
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
    Trail { first: 15.0, trail: 20.0, avg, since: "2026-11-02".into(), from: String::new(), known: false, told: Vec::new(), gone: false }
}
fn unlisted() -> Today {
    Arc::new(|_| None)
}
/// 18:00 in India on a day: its close is in.
fn evening(d: i64) -> i64 {
    d * 86_400_000 + 45_000_000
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
    let on = t.since.clone();
    BTreeMap::from([("INE111A01".to_string(), Stop { price: 85.0, on, how: "trail".into(), symbol: "AAA".into(), isin: "INE111A01017".into(), alert: None, base: Vec::new(), trail: Some(t) })])
}

#[test]
fn a_crossing_is_told_once_and_again_only_after_a_recovery() {
    let closes = week(&[100.0, 150.0, 130.0, 119.0, 118.0, 117.0, 125.0, 118.0, 118.0]);
    let mut all = kept(Trail { from: "2026-11-03".into(), ..trail(100.0) });
    let mut said = Vec::new();
    for i in 2..closes.len() {
        let prices = Days(closes[..=i].to_vec());
        // Looked at twice an evening, and through a weekend.
        for now in [evening(closes[i].0), evening(closes[i].0) + 3_600_000] {
            said.extend(look(&mut all, &prices, &unlisted(), now).into_iter().map(|t| (i, t.crossed.close)));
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
    let told = look(&mut all, &Days(closes.clone()), &unlisted(), evening(day("2026-11-09")));
    assert_eq!(told.len(), 1);
    assert_eq!((told[0].crossed.close, told[0].earlier, told[0].under), (118.0, 1, false));
    let text = words(&told);
    assert!(text.contains("AAA closed at 118.00 on 6 Nov 2026, under your trailing stop of 120.00.") && text.contains("Its last close, 131.00 on 9 Nov 2026, is back over it (120.00).") && text.ends_with("Nothing was sold and no order was sent."), "{text}");
    // Tuesday the 10th has no session: nothing new to look at.
    assert!(look(&mut all, &Days(closes), &unlisted(), evening(day("2026-11-10"))).is_empty());
}

#[test]
fn the_day_s_own_close_counts_from_its_evening() {
    let closes = week(&[100.0, 150.0, 119.0]);
    let last = closes[2].0;
    let mut all = kept(Trail { from: "2026-11-03".into(), ..trail(100.0) });
    // 15:50: the broker's first take, before the closing price is NSE's.
    assert!(look(&mut all, &Days(closes.clone()), &unlisted(), last * 86_400_000 + 37_200_000).is_empty());
    assert_eq!(look(&mut all, &Days(closes), &unlisted(), last * 86_400_000 + 39_600_000).len(), 1, "16:30");
}

#[test]
fn a_corrected_close_is_not_told_twice() {
    let now = |d: &str| evening(day(d));
    let mut all = kept(Trail { from: "2026-11-03".into(), ..trail(100.0) });
    assert_eq!(look(&mut all, &Days(week(&[100.0, 150.0, 119.9])), &unlisted(), now("2026-11-04")).len(), 1);
    // The exchange's file says 120.10, over it; the next close is under.
    assert!(look(&mut all, &Days(week(&[100.0, 150.0, 120.1])), &unlisted(), now("2026-11-04")).is_empty());
    assert!(look(&mut all, &Days(week(&[100.0, 150.0, 120.1, 119.0])), &unlisted(), now("2026-11-05")).is_empty(), "the same fall");
    // The other way: a close corrected to under it is told, late.
    let mut all = kept(Trail { from: "2026-11-03".into(), ..trail(100.0) });
    assert!(look(&mut all, &Days(week(&[100.0, 150.0, 120.1])), &unlisted(), now("2026-11-04")).is_empty());
    assert_eq!(look(&mut all, &Days(week(&[100.0, 150.0, 119.9])), &unlisted(), now("2026-11-05")).len(), 1);
}

#[test]
fn set_under_water_it_says_so_once_and_waits_for_the_next_fall() {
    let mut s = kept(trail(100.0)).remove("INE111A01").unwrap();
    let all_closes = week(&[100.0, 84.0, 80.0, 83.0, 90.0, 84.0]);
    begun(&mut s, &Days(all_closes[..3].to_vec()), &unlisted(), evening(day("2026-11-04")), None);
    assert!(s.trail.as_ref().unwrap().known, "he was told in the box");
    let mut all = BTreeMap::from([("INE111A01".to_string(), s)]);
    let prices = |n: usize| Days(all_closes[..n].to_vec());
    assert!(look(&mut all, &prices(4), &unlisted(), evening(day("2026-11-05"))).is_empty());
    assert!(look(&mut all, &prices(5), &unlisted(), evening(day("2026-11-06"))).is_empty());
    assert_eq!(look(&mut all, &prices(6), &unlisted(), evening(day("2026-11-09"))).len(), 1);
}

#[test]
fn sold_out_it_sleeps_and_says_nothing() {
    let mut all = kept(Trail { from: "2026-11-03".into(), gone: true, ..trail(100.0) });
    assert!(look(&mut all, &Days(week(&[100.0, 150.0, 90.0])), &unlisted(), evening(day("2026-11-04"))).is_empty());
}

#[test]
fn a_split_scales_it_from_the_ex_date_s_morning() {
    // 1:5 on 5 November: 1,000 paid, 1,500 the highest close; the chart's bars scaled that evening.
    let ex = day("2026-11-05");
    let split = Action { day: ex, factor: 0.2, words: "1:5 split".into() };
    let listed = Actions { built: ex - 1, traded: ex - 1, ahead: vec![split.clone()], last: 1400.0, ..Actions::default() };
    let built = Actions { built: ex, traded: ex, done: vec![split], last: 270.0, ..Actions::default() };
    let by = |a: &Actions, own: Own| -> Today { let a = a.clone(); Arc::new(move |_| Some((a.clone(), own))) };
    let mut all = kept(Trail { from: "2026-11-04".into(), ..trail(1000.0) });
    let before = Days(week(&[1000.0, 1500.0, 1400.0]));
    let level = |all: &All, p: &Days, today: &Today, now: i64| {
        let s = &all["INE111A01"];
        walk(s.trail.as_ref().unwrap(), s.trail.as_ref().unwrap().avg * s.factor(p, today, now), &closes("AAA_NS", p, today, now)).level
    };
    let morning = ex * 86_400_000 + 9_000_000;
    assert_eq!(level(&all, &before, &by(&listed, None), morning - 86_400_000), 1200.0);
    assert_eq!(level(&all, &before, &by(&listed, None), morning), 240.0, "before the open of the ex-date");
    assert!(look(&mut all, &before, &by(&listed, None), morning).is_empty());
    let after = Days(week(&[200.0, 300.0, 280.0, 270.0]));
    assert_eq!(level(&all, &after, &by(&built, None), evening(ex)), 240.0);
    assert!(look(&mut all, &after, &by(&built, None), evening(ex)).is_empty(), "a split is no fall");
    let fell = Days(week(&[200.0, 300.0, 280.0, 270.0, 239.0]));
    assert_eq!(look(&mut all, &fell, &by(&built, None), evening(day("2026-11-06")))[0].level, 240.0);
    // As set, 1,000 stays; its row's price is in the same terms.
    assert_eq!((all["INE111A01"].price * 0.2).round(), 240.0);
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
