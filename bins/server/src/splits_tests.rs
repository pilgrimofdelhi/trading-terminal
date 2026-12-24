use super::*;
use tradoor_core::time::{days_from_civil, DAY, HOUR};

fn day(m: u32, d: u32) -> i64 {
    days_from_civil(2026, m, d)
}

/// A moment of a day in Mumbai.
fn ist(d: i64, h: i64, m: i64) -> i64 {
    d * DAY + h * HOUR + m * 60_000 - 19_800_000
}

fn act(day: i64, purpose: &str) -> Action {
    let (factor, words) = named(purpose).unwrap();
    Action { day, factor, words }
}

const SPLIT: &str = "FVSPLT FRM RS 10 TO RS 2";

#[test]
fn actions_are_named_as_a_trader_says_them() {
    let name = |p: &str| named(p).map(|(f, w)| ((f * 1e4).round() / 1e4, w));
    assert_eq!(name(SPLIT), Some((0.2, "1:5 split".into())));
    assert_eq!(name("BONUS 1:1"), Some((0.5, "1:1 bonus".into())));
    assert_eq!(name("BONUS 3:1"), Some((0.25, "3:1 bonus".into())));
    assert_eq!(name("BONUS 1:2"), Some((0.6667, "1:2 bonus".into())));
    assert_eq!(name("FV SPLT FRM RS 5 TO RS 2"), Some((0.4, "2:5 split".into())));
    assert_eq!(name("CONSOLIDATION FRM RE 1 TO RS 10"), Some((10.0, "10:1 consolidation".into())));
    assert_eq!(name("BONUS 1:1 AND FV SPLT FRM RS 10 TO RS 5"), Some((0.25, "1:1 bonus and 1:2 split".into())));
    for none in ["RIGHTS 1:4 @ PREMIUM RS 90/-", "DEMERGER", "SCHEME OF ARRANGEMENT", "DIVIDEND - RS 5 PER SHARE"] {
        assert_eq!(name(none), None, "{none}");
    }
}

#[test]
fn a_ratio_s_second_side_scales_the_other_way() {
    let get = |s: &str| match s {
        "A_NS" => Some(Actions { built: 10, done: vec![act(5, SPLIT)], ahead: vec![], last: 100.0 }),
        "B_NS" => Some(Actions { built: 9, done: vec![act(4, "BONUS 1:1")], ahead: vec![], last: 50.0 }),
        _ => None,
    };
    let of = |m: &str| of_legs(m, get).map(|a| a.done.iter().map(|x| (x.day, x.factor)).collect::<Vec<_>>());
    assert_eq!(of("index:A_NS/index:NIFTY_50_NSEI"), Some(vec![(5, 0.2)]));
    assert_eq!(of("index:A_NS/index:B_NS"), Some(vec![(4, 2.0), (5, 0.2)]));
    assert_eq!(of("index:NIFTY_50_NSEI"), None);
    assert_eq!(of("binance-perp:BTCUSDT"), None);
}

#[test]
fn a_page_s_prices_are_caught_up_once_and_an_ex_date_s_read_by_where_they_stand() {
    let a = Actions { built: 20, done: vec![act(18, SPLIT)], ahead: vec![act(21, "BONUS 1:1")], last: 270.0 };
    let mut p = [1350.0, 1400.0];
    let mut style = json!({ "legs": "t,1500,50|c,1300.5,25", "color": "#fff" });
    caught_up(&a, Some(17), &mut p, Some(&mut style));
    assert_eq!((p, style["legs"].as_str()), ([270.0, 280.0], Some("t,300,50|c,260.1,25")));
    // Of after it, or of a page that says nothing: as they are.
    caught_up(&a, Some(18), &mut p, None);
    caught_up(&a, None, &mut p, None);
    assert_eq!(p, [270.0, 280.0]);
    // On the bonus's ex-date, before its bars are built: a line on the old bars, and one at the day's price.
    assert_eq!((put_down(&a, &[272.0], 21), put_down(&a, &[136.0], 21), put_down(&a, &[136.0], 20)), (20, 21, 20));
}

#[test]
fn the_first_prices_of_an_ex_date_say_whether_it_is_one() {
    let (d, m) = (day(12, 21), "index:SEEN_NS");
    let a = Actions { built: d - 3, done: vec![], ahead: vec![act(d, SPLIT)], last: 1350.0 };
    let alert = |now: i64| for_alerts(&a, m, d - 10, IstDate::of_ms(now).0).len();
    assert_eq!(alert(ist(d - 1, 23, 59)), 0, "the night before");
    assert_eq!(alert(ist(d, 0, 1)), 1, "from the ex-date's first minute");
    // Friday's last price, still told before the open, is no sign that the split did not happen.
    assert!(!seen_today(m, &a, 1350.0, ist(d, 8, 0)));
    assert_eq!(alert(ist(d, 8, 0)), 1);
    assert!(seen_today(m, &a, 268.0, ist(d, 9, 15)));
    // Moved to another day: the price goes on as it was, and the alerts with it.
    assert!(!seen_today(m, &a, 1348.0, ist(d, 9, 20)));
    assert_eq!(alert(ist(d, 9, 20)), 0);
    // A stale first print corrected by the next.
    assert!(seen_today(m, &a, 268.0, ist(d, 9, 21)));
    assert_eq!(alert(ist(d, 9, 21)), 1);
    assert_eq!(since(&a, 1350.0, 268.0, ist(d, 9, 16)), 270.0);
    assert_eq!(since(&a, 266.0, 268.0, ist(d, 9, 16)), 266.0);
}

/// Needs a Postgres at DATABASE_URL with the schema applied; run with
/// `cargo test -p tradoor-server splits -- --ignored`.
#[tokio::test]
#[ignore = "needs a Postgres at DATABASE_URL"]
async fn rows_are_carried_over_a_split_once_and_back_when_it_is_taken_back() {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = deadpool_postgres::Config { url: Some(url), ..Default::default() }.create_pool(Some(deadpool_postgres::Runtime::Tokio1), tokio_postgres::NoTls).unwrap();
    let client = pool.get().await.unwrap();
    const OWNER: &str = "zz-test-splits";
    let market = "index:ZZSPLIT_NS";
    for t in ["drawing", "alert_log", "alert"] {
        client.execute(&format!("DELETE FROM {t} WHERE owner = $1"), &[&OWNER]).await.unwrap();
    }
    let ex = day(11, 20);
    let split = act(ex, SPLIT);
    let line = async |price: f64, time: i64, style: Value, basis: Option<i64>, created: i64| -> i64 {
        client
            .query_one(
                "INSERT INTO drawing (owner, market, timeframe, kind, points, style, basis_day, created_at) VALUES ($1, $2, '1d', 'horizontal', $3, $4, $5, to_timestamp($6::int8)) RETURNING id",
                &[&OWNER, &market, &json!([{ "time": time * DAY, "price": price }]), &style, &basis, &(created * 86_400 + 43_200)],
            )
            .await
            .unwrap()
            .get(0)
    };
    let read = async |id: i64| -> (f64, Value, bool, bool) {
        let r = client.query_one("SELECT points, style, splits, original FROM drawing WHERE id = $1", &[&id]).await.unwrap();
        (r.get::<_, Value>(0)[0]["price"].as_f64().unwrap(), r.get(1), r.get::<_, Option<Value>>(2).is_some(), r.get::<_, Option<Value>>(3).is_some())
    };
    let before = line(1351.37, day(11, 2), json!({ "legs": "t,1500,50" }), Some(day(11, 5)), day(11, 5)).await;
    let after = line(270.0, day(11, 2), json!({}), Some(day(11, 23)), day(11, 24)).await;
    let on_rsi = line(70.0, day(11, 2), json!({ "pane": "pct" }), Some(day(11, 5)), day(11, 5)).await;
    // Of before the stamps: one as drawn then, one moved since onto the bars after the split.
    let old = line(1340.0, day(11, 2), json!({}), None, day(11, 5)).await;
    let moved = line(268.0, day(11, 2), json!({}), None, day(11, 5)).await;
    let closes = || vec![(day(11, 2), 270.0), (day(11, 5), 272.0), (ex, 268.0)];

    let none = Actions { built: day(11, 19), done: vec![], ahead: vec![split.clone()], last: 1350.0 };
    drawings(&client, OWNER, market, None, &none, closes).await.unwrap();
    assert_eq!(read(before).await.0, 1351.37, "its bars are not scaled yet, nor is it");

    let done = Actions { built: day(11, 24), done: vec![split.clone()], ahead: vec![], last: 268.0 };
    // Twice, as after a restart: once is all it does.
    for _ in 0..2 {
        drawings(&client, OWNER, market, None, &done, closes).await.unwrap();
        assert_eq!(read(before).await, (270.274, json!({ "legs": "t,300,50" }), true, true));
        assert_eq!(read(after).await, (270.0, json!({}), false, false), "drawn after it");
        assert_eq!(read(on_rsi).await.0, 70.0, "an RSI's line is no price");
        assert_eq!(read(old).await.0, 268.0);
        assert_eq!(read(moved).await, (268.0, json!({}), false, false), "already on the bars as they are");
    }
    // A bonus later: worked out from what was drawn, not from what it was scaled to.
    let two = Actions { built: day(12, 20), done: vec![split.clone(), act(day(12, 15), "BONUS 1:2")], ahead: vec![], last: 180.0 };
    drawings(&client, OWNER, market, None, &two, closes).await.unwrap();
    assert_eq!(read(before).await.0, 180.182667);
    // The exchange's file corrected: the bonus gone, then the split a day later, then neither.
    drawings(&client, OWNER, market, None, &done, closes).await.unwrap();
    assert_eq!(read(before).await.0, 270.274);
    let later = Actions { done: vec![Action { day: ex + 1, ..split.clone() }], ..done.clone() };
    drawings(&client, OWNER, market, None, &later, closes).await.unwrap();
    assert_eq!(read(before).await.0, 270.274);
    drawings(&client, OWNER, market, None, &Actions { done: vec![], ..done.clone() }, closes).await.unwrap();
    assert_eq!(read(before).await, (1351.37, json!({ "legs": "t,1500,50" }), false, false), "as it was drawn, to the last figure");

    // ---- alerts
    let alert = async |condition: &str, price: f64, start: f64, repeat: bool, basis: Option<i64>| -> i64 {
        client
            .query_one("INSERT INTO alert (owner, market, condition, price, start_price, created_at, repeat, basis_day) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id", &[&OWNER, &market, &condition, &price, &start, &ist(day(11, 5), 12, 0), &repeat, &basis])
            .await
            .unwrap()
            .get(0)
    };
    let level = async |id: i64| -> (f64, Option<f64>, Value) {
        let r = client.query_one("SELECT price, start_price, splits FROM alert WHERE id = $1", &[&id]).await.unwrap();
        (r.get(0), r.get(1), r.get::<_, Option<Value>>(2).unwrap_or_default())
    };
    let under = alert("crossing_down", 1300.0, 1350.0, false, Some(day(11, 5))).await;
    let unstamped = alert("less", 1290.0, 1350.0, true, None).await;
    let carry = async |a: &Actions, now: i64| {
        let a = a.clone();
        alerts(&client, OWNER, None, now, move |_| Some(a.clone()), |_| closes()).await.unwrap();
    };
    carry(&none, ist(ex - 1, 15, 0)).await;
    assert_eq!(level(under).await.0, 1300.0, "the day before");
    for now in [ist(ex, 8, 59), ist(ex, 9, 15), ist(ex, 15, 45)] {
        carry(&none, now).await;
        let (price, start, splits) = level(under).await;
        assert_eq!((price, start), (260.0, Some(270.0)), "before the day's first price, and once");
        assert_eq!(splits[0]["words"], "1:5 split");
        assert_eq!(level(unstamped).await.0, 258.0);
        // The day's price, 268, is over both levels: neither is met, though it is far under 1,300.
        assert!(!crate::alert_watch::fires("crossing_down", price, Some(since(&none, 1350.0, 268.0, now)), 268.0));
        assert!(!crate::alert_watch::fires("less", 258.0, None, 268.0));
        // And it is met when the price does come to it.
        assert!(crate::alert_watch::fires("crossing_down", price, Some(262.0), 259.0));
    }
    // The evening's build finds the same action done: nothing changes.
    carry(&done, ist(day(11, 24), 20, 0)).await;
    assert_eq!((level(under).await.0, level(unstamped).await.0), (260.0, 258.0));
    // The build found no such split in the prices: the alert is back where it was set.
    carry(&Actions { done: vec![], ..done.clone() }, ist(day(11, 24), 20, 0)).await;
    assert_eq!(level(under).await, (1300.0, Some(1350.0), Value::Null));
    for t in ["drawing", "alert"] {
        client.execute(&format!("DELETE FROM {t} WHERE owner = $1"), &[&OWNER]).await.unwrap();
    }
}
