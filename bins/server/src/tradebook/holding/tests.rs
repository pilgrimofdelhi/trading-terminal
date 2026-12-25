//! What is held, by the page's own cases (web lib/holding-cases.json), and Dhan's average over a split. Invented trades only.

use std::collections::HashMap;

use serde_json::Value;
use tradoor_engine::charges::ChargesModel;
use tradoor_screens::Bar;

use super::super::context::{Event, Found};
use super::*;

pub fn day(s: &str) -> i64 {
    parse_day(s).unwrap()
}

struct Case {
    events: Vec<Event>,
    bars: Vec<(i64, f64)>,
}

impl Prices for Case {
    fn find(&self, _: &[(String, String)]) -> Option<Found> {
        Some(Found { symbol: "AAA_NS".into(), sector: None, events: self.events.clone() })
    }
    fn bars(&self, _: &str) -> Vec<Bar> {
        self.bars.iter().map(|&(day, c)| Bar { day, open: c, high: c, low: c, close: c, volume: 1.0 }).collect()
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

#[test]
fn the_page_and_the_server_hold_the_same() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("../../../../../web/src/lib/holding-cases.json")).unwrap();
    assert!(cases.len() >= 13);
    for c in &cases {
        let name = c["name"].as_str().unwrap();
        let (symbol, isin) = (c["symbol"].as_str().unwrap_or("AAA"), c["isin"].as_str().unwrap_or("INE111A01017"));
        let trades = c["trades"].as_array().unwrap().iter().enumerate().map(|(i, t)| Trade {
            symbol: symbol.into(),
            isin: t[4].as_str().unwrap_or(isin).into(),
            date: t[0].as_str().unwrap().into(),
            time: format!("{}T10:00:00", t[0].as_str().unwrap()),
            exchange: "NSE".into(),
            buy: t[1].as_bool().unwrap(),
            qty: t[2].as_f64().unwrap(),
            price: t[3].as_f64().unwrap(),
            id: i.to_string(),
            order: format!("O{i}"),
            was: Vec::new(),
        });
        let kind = |k: &Value| match k.as_str().unwrap() { "split" => Kind::Split, "bonus" => Kind::Bonus, _ => Kind::Other };
        let events = c["events"].as_array().into_iter().flatten().map(|e| Event { day: day(e[0].as_str().unwrap()), factor: e[1].as_f64().unwrap(), kind: kind(&e[2]) }).collect();
        let jump = &c["jump"];
        let bars = jump[0].as_str().map(|d| vec![(day(d) - 1, 100.0), (day(d), 100.0 * jump[1].as_f64().unwrap())]).unwrap_or_default();
        let got = open_of(&Book { trades: trades.collect() }, &Case { events, bars }, |_, _| true);
        let want = &c["want"];
        if want.is_null() {
            assert!(got.is_empty(), "{name}: {got:?}");
            continue;
        }
        assert_eq!(got.len(), 1, "{name}");
        let o = &got[0];
        let (qty, cost) = o.lots.iter().fold((0.0, 0.0), |(q, c), l| (q + l.qty, c + l.qty * l.price));
        assert!((qty - want["qty"].as_f64().unwrap()).abs() < 1e-6 && (cost / qty - want["avg"].as_f64().unwrap()).abs() < 1e-6, "{name}: {o:?}");
        assert_eq!((day_str(o.lots[0].day), day_str(o.entry)), (want["since"].as_str().unwrap().into(), want["entry"].as_str().unwrap().into()), "{name}");
        assert_eq!((o.doubt, o.parked), (want["doubt"].as_str().map(|d| if d == "jump" { "jump" } else { "action" }), want["parked"] == true), "{name}");
    }
}

fn seen(qty: f64, avg: f64) -> Seen {
    Seen { qty, avg, day: "2026-11-04".into(), ..Seen::default() }
}
/// Dhan's answer over splits alone, at a price; its shares and average with it.
fn asked(was: Option<&Seen>, said: Option<(f64, f64)>, d: i64, trading: bool, splits: impl Fn(i64) -> f64, close: f64) -> Option<(Part, f64, f64)> {
    let p = dhan_today(was, said, d, trading, &Around { splits: &splits, rest: Vec::new(), close })?;
    let qty = p.lots.iter().map(|l| l.qty).sum::<f64>();
    let avg = p.lots.iter().map(|l| l.qty * l.price).sum::<f64>() / qty;
    Some((p, qty, avg))
}

#[test]
fn dhan_s_average_over_an_ex_date_whenever_dhan_gets_to_it() {
    let ex = day("2026-11-05");
    // 1:1 bonus on the 5th, after a rise of half: 1,000 paid, 1,500 then, 750 after.
    let since = |f: f64| move |d: i64| if d < ex { f } else { 1.0 };
    let was = seen(40.0, 1000.0);
    let at = |said: (f64, f64)| asked(Some(&was), Some(said), ex, true, since(0.5), 750.0).unwrap();
    let (late, qty, avg) = at((40.0, 1000.0));
    assert_eq!((qty, avg, late.unsure), (80.0, 500.0, false), "not adjusted yet");
    assert_eq!((late.seen.qty, late.seen.avg, late.seen.day.as_str()), (40.0, 1000.0, "2026-11-04"), "remembered as of before, or the bonus would be forgotten");
    // The next day still: the same.
    assert_eq!(asked(Some(&late.seen), Some((40.0, 1000.0)), ex + 1, true, since(0.5), 750.0).unwrap().2, 500.0);
    let (done, qty, avg) = at((80.0, 500.0));
    assert_eq!((qty, avg, done.seen.day.as_str()), (80.0, 500.0, "2026-11-05"));
    // More bought on the ex-date itself, at 750: on shares adjusted.
    let (more, _, avg) = at((90.0, (80.0 * 500.0 + 10.0 * 750.0) / 90.0));
    assert!((avg - 527.78).abs() < 0.01 && !more.unsure && more.lots.len() == 2, "{more:?}");
    // A 1:5 split, late.
    let (_, qty, avg) = asked(Some(&seen(10.0, 1200.0)), Some((10.0, 1200.0)), ex, true, since(0.2), 280.0).unwrap();
    assert_eq!((qty, avg), (50.0, 240.0));
    // Seen for the first time days after a split: as it says, and unsure.
    let (new, _, avg) = asked(None, Some((10.0, 1200.0)), ex + 2, true, since(0.2), 280.0).unwrap();
    assert_eq!((avg, new.unsure), (1200.0, true));
    assert!(!asked(None, Some((10.0, 1200.0)), ex + 2, true, |_| 1.0, 1200.0).unwrap().0.unsure);
}

#[test]
fn dhan_s_buys_keep_their_days_until_it_changes_the_average_itself() {
    // 100 at 1,000; a demerger of 0.6 on the 5th, 100 more at 600: 800 by Dhan, 600 in truth. Half sold leaves both.
    let ex = day("2026-11-05");
    let others = move |d: i64| if d < ex { 0.6 } else { 1.0 };
    let ask = |was: &Seen, said, d| dhan_today(Some(was), Some(said), d, true, &Around { splits: &|_| 1.0, rest: vec![Moved { day: ex, factor: 0.6, dividend: false, filed: true }], close: 600.0 }).unwrap();
    let true_avg = |p: &Part| p.lots.iter().map(|l| l.qty * l.price * others(l.day)).sum::<f64>() / p.lots.iter().map(|l| l.qty).sum::<f64>();
    let held = ask(&seen(100.0, 1000.0), (100.0, 1000.0), ex);
    assert_eq!(true_avg(&held), 600.0);
    let more = ask(&held.seen, (200.0, 800.0), ex + 1);
    assert_eq!((more.lots.len(), true_avg(&more)), (2, 600.0));
    assert_eq!(true_avg(&ask(&more.seen, (100.0, 800.0), ex + 4)), 600.0);
    // The first ones sold, and it says so by its average.
    assert_eq!(true_avg(&ask(&more.seen, (100.0, 600.0), ex + 4)), 600.0);
    // It gets to it: its own figure, scaled no more.
    let own = ask(&more.seen, (200.0, 610.0), ex + 5);
    assert_eq!((own.seen.taken.len(), true_avg(&own).round()), (1, 610.0));
}

/// The owner's way of buying: a share a day into many. A demerger comes along that Dhan never takes off its average.
#[test]
fn a_daily_sip_of_one_share_into_many_is_counted() {
    for start in [500.0, 499.0, 2_000.0] {
        let (first, ex) = (day("2026-01-05"), day("2026-03-02"));
        let close = |d: i64| if d < ex { 2_000.0 + (d - first) as f64 * 4.0 } else { 1_350.0 + (d - ex) as f64 * 4.0 };
        let gone = Moved { day: ex, factor: 0.6, dividend: false, filed: false };
        // As Dhan says it, and as it is.
        let (mut qty, mut paid, mut cost) = (start, start * 1_600.0, start * 1_600.0);
        let mut seen: Option<Seen> = None;
        for d in first..first + 170 {
            if matches!(d.rem_euclid(7), 2 | 3) {
                continue;
            }
            if d == ex {
                cost *= 0.6;
            }
            if d > first {
                qty += 1.0;
                paid += close(d);
                cost += close(d);
            }
            let rest = if d >= ex { vec![gone] } else { Vec::new() };
            // To the paisa, as Dhan gives it.
            let said = (qty, (paid / qty * 100.0).round() / 100.0);
            let p = dhan_today(seen.as_ref(), Some(said), d, true, &Around { splits: &|_| 1.0, rest, close: close(d) }).unwrap();
            let held = p.lots.iter().map(|l| l.qty).sum::<f64>();
            let avg = p.lots.iter().map(|l| l.qty * l.price * if d >= ex && l.day < ex { 0.6 } else { 1.0 }).sum::<f64>() / held;
            assert!((held - qty).abs() < 1e-6 && (avg / (cost / qty) - 1.0).abs() < 0.005, "{} on {}: {held} at {avg:.2}, for {qty} at {:.2}", start, day_str(d), cost / qty);
            seen = Some(p.seen);
        }
    }
}

#[test]
fn an_empty_answer_is_believed_on_the_second_trading_day() {
    let one = |_: i64| 1.0;
    let was = seen(40.0, 1000.0);
    let first = asked(Some(&was), None, day("2026-11-05"), true, one, 1000.0).unwrap();
    assert_eq!((first.1, first.0.seen.empty.as_deref()), (40.0, Some("2026-11-05")));
    // Again and again that day, then a weekend.
    assert!(asked(Some(&first.0.seen), None, day("2026-11-05"), true, one, 1000.0).is_some());
    assert!(asked(Some(&first.0.seen), None, day("2026-11-07"), false, one, 1000.0).is_some());
    // An answer with the shares in it wipes it out.
    assert_eq!(asked(Some(&first.0.seen), Some((40.0, 1000.0)), day("2026-11-06"), true, one, 1000.0).unwrap().0.seen.empty, None);
    assert_eq!(asked(Some(&first.0.seen), None, day("2026-11-06"), true, one, 1000.0), None);
    assert_eq!(asked(None, None, day("2026-11-06"), true, one, 1000.0), None);
}
