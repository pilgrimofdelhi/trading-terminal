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
    Seen { qty, avg, day: "2026-11-04".into(), empty: None }
}

#[test]
fn dhan_s_average_over_an_ex_date_whenever_dhan_gets_to_it() {
    let ex = day("2026-11-05");
    // 1:1 bonus on the 5th, after a rise of half: 1,000 paid, 1,500 then, 750 after.
    let since = |f: f64| move |d: i64| if d < ex { f } else { 1.0 };
    let was = seen(40.0, 1000.0);
    let at = |said: (f64, f64)| dhan_today(Some(&was), Some(said), ex, true, since(0.5)).unwrap();
    let late = at((40.0, 1000.0));
    assert_eq!((late.qty, late.avg, late.unsure), (80.0, 500.0, false), "not adjusted yet");
    assert_eq!(late.seen, was, "remembered as of before, or the bonus would be forgotten");
    // The next day still: the same.
    assert_eq!(dhan_today(Some(&late.seen), Some((40.0, 1000.0)), ex + 1, true, since(0.5)).unwrap().avg, 500.0);
    let done = at((80.0, 500.0));
    assert_eq!((done.qty, done.avg, done.seen.day.as_str()), (80.0, 500.0, "2026-11-05"));
    // More bought on the ex-date itself, at 750: on shares adjusted, and on those not.
    let more = at((90.0, (80.0 * 500.0 + 10.0 * 750.0) / 90.0));
    assert!((more.avg - 527.78).abs() < 0.01 && !more.unsure);
    // A 1:5 split, late.
    let split = dhan_today(Some(&seen(10.0, 1200.0)), Some((10.0, 1200.0)), ex, true, since(0.2)).unwrap();
    assert_eq!((split.qty, split.avg), (50.0, 240.0));
    // Seen for the first time days after a split: as it says, and unsure.
    let new = dhan_today(None, Some((10.0, 1200.0)), ex + 2, true, since(0.2)).unwrap();
    assert_eq!((new.avg, new.unsure), (1200.0, true));
    assert!(!dhan_today(None, Some((10.0, 1200.0)), ex + 2, true, |_| 1.0).unwrap().unsure);
}

#[test]
fn an_empty_answer_is_believed_on_the_second_trading_day() {
    let one = |_: i64| 1.0;
    let was = seen(40.0, 1000.0);
    let first = dhan_today(Some(&was), None, day("2026-11-05"), true, one).unwrap();
    assert_eq!((first.qty, first.seen.empty.as_deref()), (40.0, Some("2026-11-05")));
    // Again and again that day, then a weekend.
    assert!(dhan_today(Some(&first.seen), None, day("2026-11-05"), true, one).is_some());
    assert!(dhan_today(Some(&first.seen), None, day("2026-11-07"), false, one).is_some());
    // An answer with the shares in it wipes it out.
    assert_eq!(dhan_today(Some(&first.seen), Some((40.0, 1000.0)), day("2026-11-06"), true, one).unwrap().seen.empty, None);
    assert_eq!(dhan_today(Some(&first.seen), None, day("2026-11-06"), true, one), None);
    assert_eq!(dhan_today(None, None, day("2026-11-06"), true, one), None);
}
