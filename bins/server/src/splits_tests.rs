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
        "A_NS" => Some(Actions { built: 10, done: vec![act(5, SPLIT)], last: 100.0, ..Actions::default() }),
        "B_NS" => Some(Actions { built: 9, done: vec![act(4, "BONUS 1:1")], last: 50.0, ..Actions::default() }),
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
    let a = Actions { built: 20, done: vec![act(18, SPLIT)], ahead: vec![act(21, "BONUS 1:1")], last: 270.0, ..Actions::default() };
    let mut p = [1350.0, 1400.0];
    let mut style = json!({ "legs": "t,1500,50|c,1300.5,25", "color": "#fff" });
    caught_up(&a, Some(17), &mut p, Some(&mut style));
    assert_eq!((p, style["legs"].as_str()), ([270.0, 280.0], Some("t,300,50|c,260.1,25")));
    // Of after it, or of a page that says nothing: as they are.
    caught_up(&a, Some(18), &mut p, None);
    caught_up(&a, None, &mut p, None);
    assert_eq!(p, [270.0, 280.0]);
    // On the bonus's ex-date, before its bars are built: a line on the old bars, and one at the day's price.
    assert_eq!((put_down(&a, &[272.0], 21).basis, put_down(&a, &[136.0], 21).basis, put_down(&a, &[136.0], 20).basis), (20, 21, 20));
}

#[test]
fn the_day_s_own_trades_are_read_from_the_bars_kept_and_no_other_day_s() {
    let dir = std::env::temp_dir().join(format!("stonky-splits-{}", std::process::id()));
    let intraday = crate::intraday::Intraday::open(&dir);
    let d = day(12, 21);
    let bar = |day: i64, k: i64, open: f64, close: f64| tradoor_core::Candle { open_time: day * DAY + 13_500_000 + k * 300_000, open, high: open.max(close), low: open.min(close), close, volume: 10.0, quote_volume: None, taker_buy: None };
    intraday.write_at("ACME_NS", Interval::M5, &[bar(d - 3, 74, 1349.0, 1350.0)], ist(d, 9, 30)).unwrap();
    assert_eq!(kept_today(&intraday, "index:ACME_NS", IstDate(d)), None, "yesterday's are no word of today");
    intraday.write_at("ACME_NS", Interval::M5, &[bar(d, 0, 268.0, 270.0), bar(d, 1, 270.0, 272.0)], ist(d, 9, 30)).unwrap();
    assert_eq!(kept_today(&intraday, "index:ACME_NS", IstDate(d)), Some((268.0, 272.0)));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A stock at 1,350 with a 1:5 split listed for `d`, not built yet.
fn listed(d: i64) -> Actions {
    Actions { built: d - 1, traded: d - 1, ahead: vec![act(d, SPLIT)], last: 1350.0, ..Actions::default() }
}

#[test]
fn whether_a_split_is_in_is_read_from_the_server_s_own_trades() {
    let d = day(12, 21);
    let a = listed(d);
    assert_eq!(seen(&a, None, d - 1), Seen::Nothing, "the day before");
    assert_eq!(seen(&a, None, d), Seen::Waiting);
    assert_eq!(seen(&a, Some((268.0, 285.0)), d), Seen::Yes);
    assert_eq!(seen(&a, Some((1348.0, 1290.0)), d), Seen::No(1348.0), "put off");
    // A first print of yesterday's price, then the day's: it is said, and taken as listed.
    assert_eq!(seen(&a, Some((1350.0, 268.0)), d), Seen::Unclear(1350.0));
    // A small bonus on a day of a fall: 1:10 is a twelfth, and so is the fall.
    let small = Actions { ahead: vec![act(d, "BONUS 1:10")], ..listed(d) };
    assert_eq!(seen(&small, Some((1290.0, 1290.0)), d), Seen::Unclear(1290.0));
    assert_eq!(in_force(&a, Seen::Waiting, d).len(), 1);
    assert_eq!(in_force(&a, Seen::No(1348.0), d).len(), 0);
}

#[test]
fn a_page_s_price_fires_nothing_near_a_split_but_what_the_server_s_trades_bear_out() {
    let d = day(12, 21);
    let a = listed(d);
    let own = Some((268.0, 270.0));
    // Yesterday's 1,350 still on the page, before the open and after it.
    assert!(!holds(&a, None, d, "greater", 280.0, None, 1350.0) && !holds(&a, own, d, "greater", 280.0, None, 1350.0));
    // The day's first price, come to from yesterday's: no fall; and a true cross.
    assert!(!holds(&a, own, d, "crossing_down", 260.0, Some(1350.0), 268.0));
    assert!(holds(&a, own, d, "crossing_down", 260.0, Some(262.0), 259.0));
    assert!(holds(&a, own, d, "greater", 280.0, Some(278.0), 285.0));
    // A gap up over a level from yesterday's close.
    assert!(holds(&a, own, d, "crossing_up", 280.0, Some(1350.0), 285.0));
    // Put off: the level is as it was, and met as any.
    assert!(holds(&a, Some((1348.0, 1340.0)), d, "less", 1345.0, None, 1340.0));
    // Long after it, a page is taken at its word.
    let done = Actions { built: d + 20, traded: d + 20, done: vec![act(d, SPLIT)], last: 280.0, ..Actions::default() };
    assert!(holds(&done, None, d + 20, "greater", 290.0, Some(1.0), 291.0));
}

#[test]
fn an_alert_is_set_in_the_terms_of_the_price_it_was_set_from() {
    let d = day(12, 21);
    let a = listed(d);
    let put = |own: Own, price: f64, shown: Option<f64>| {
        let p = set(&a, own, d, price, shown);
        (p.basis, p.base.len(), p.doubt.map(|d| d["kind"].as_str().unwrap().to_string()))
    };
    // Before the open, the chart at 1,350: "less than 1,300" is of those shares.
    assert_eq!(put(None, 1300.0, Some(1350.0)), (d - 1, 0, None));
    // After it, at 268: of today's.
    assert_eq!(put(Some((268.0, 268.0)), 260.0, Some(268.0)), (d, 1, None));
    // A chart left open since yesterday, dragged on after the open.
    assert_eq!(put(Some((268.0, 268.0)), 1300.0, Some(1350.0)), (d - 1, 0, None));
    // He knew of the split and typed today's price under yesterday's chart: as typed, and he is told.
    assert_eq!(put(None, 265.0, Some(1350.0)), (d, 1, Some("typed".into())));
    // A page that does not say what it showed.
    assert_eq!(put(None, 1300.0, None), (d, 1, Some("typed".into())));
    assert_eq!(put(None, 262.0, None), (d, 1, None));
    // Put off: nothing is in, nothing to ask.
    assert_eq!(put(Some((1348.0, 1348.0)), 1300.0, Some(1348.0)), (d, 0, None));
}

#[test]
fn an_alert_is_edited_in_the_terms_of_the_price_it_was_shown_at() {
    let d = day(12, 21);
    let a = listed(d);
    // Set at 1,300 before; 260 since midnight; the chart beside it still at 1,350.
    let kept = |now: f64, first: Option<f64>| Kept { now, first, basis: Some(d - 9), base: Vec::new(), since: vec![act(d, SPLIT)], start: Some(270.0) };
    let edit = |price: f64, was: Option<f64>| edited(&a, None, d, price, was, &kept(260.0, Some(1300.0)), Some(1350.0));
    let now = |p: Put, price: f64| carried(&a, None, d, price, p.basis, &p.base);
    assert_eq!(now(edit(200.0, Some(260.0)).unwrap(), 200.0), 200.0, "200 typed over 260 is 200, not 40");
    assert_eq!(edit(200.0, Some(260.0)).unwrap().start, Some(270.0), "and it was set from 270");
    assert!(edit(260.0, Some(260.0)).is_none(), "its message alone was changed");
    // A page of yesterday's, whose form still showed 1,300.
    assert!(edit(1300.0, Some(1300.0)).is_none());
    let old = edit(1250.0, Some(1300.0)).unwrap();
    assert_eq!((now(old.clone(), 1250.0), old.start), (250.0, Some(1350.0)));
    // A price of before typed over one of after: taken as shown, and said.
    let odd = edit(1290.0, Some(260.0)).unwrap();
    assert_eq!((now(odd.clone(), 1290.0), odd.doubt.unwrap()["kind"].clone()), (1290.0, json!("typed")));
    // Long after a 1:4 bonus: 500 is 400, and is put back to 500.
    let bonus = act(d, "BONUS 1:4");
    let done = Actions { built: d + 9, traded: d + 9, done: vec![bonus.clone()], last: 480.0, ..Actions::default() };
    let was = Kept { now: 400.0, first: Some(500.0), basis: Some(d - 9), base: Vec::new(), since: vec![bonus], start: Some(450.0) };
    let put = edited(&done, None, d + 9, 500.0, Some(400.0), &was, Some(480.0)).unwrap();
    assert_eq!((carried(&done, None, d + 9, 500.0, put.basis, &put.base), put.doubt), (500.0, None));
}

#[test]
fn a_drawing_moved_in_time_or_in_its_legs_is_not_as_it_was_made() {
    let first = json!({ "points": [{ "time": 1, "price": 1350.0 }], "legs": "t,1500,50" });
    let made = |time: i64, price: f64, legs: &str| as_made(&json!([{ "time": time, "price": price }]), &json!({ "legs": legs, "color": "#fff" }), &first, 0.2);
    assert!(made(1, 270.0, "t,300,50") && made(1, 270.0, "t,300.00, 50"));
    assert!(!made(2, 270.0, "t,300,50") && !made(1, 271.0, "t,300,50") && !made(1, 270.0, "t,310,50") && !made(1, 270.0, "c,300,50") && !made(1, 270.0, ""));
}

#[test]
fn an_old_line_is_carried_only_where_it_stood_on_the_bars_of_then() {
    // A 1:1 bonus since; the bars of then, at 1,350, are at 675 now.
    let of = |prices: &[f64]| terms_of(&prices.iter().map(|p| (*p, 675.0)).collect::<Vec<_>>(), 0.5);
    assert_eq!(of(&[1340.0]), Terms::Old);
    assert_eq!(of(&[675.0]), Terms::New, "or a support at half the price of then: left be, and unstamped");
    assert_eq!(of(&[950.0]), Terms::Unclear);
    assert_eq!(of(&[]), Terms::Unclear);
    assert_eq!(terms_of(&[(1340.0, 0.0)], 0.5), Terms::Unclear);
}

#[test]
fn a_plain_ratio_is_a_split_s_and_a_demerger_s_is_not() {
    assert_eq!(plain_ratio(0.2).as_deref(), Some("1:5 split or bonus"));
    assert_eq!(plain_ratio(0.5004).as_deref(), Some("1:2 split or bonus"));
    assert_eq!((plain_ratio(0.83), plain_ratio(0.47)), (None, None));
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

    let at = |built: i64, done: Vec<Action>, last: f64| Actions { built, traded: built, done, last, ..Actions::default() };
    let none = Actions { ahead: vec![split.clone()], ..at(day(11, 19), vec![], 1350.0) };
    let half = line(675.0, day(11, 2), json!({}), None, day(11, 5)).await;
    drawings(&client, OWNER, market, None, &none, closes).await.unwrap();
    assert_eq!(read(before).await.0, 1351.37, "its bars are not scaled yet, nor is it");

    let done = at(day(11, 24), vec![split.clone()], 268.0);
    // Twice, as after a restart: once is all it does.
    for _ in 0..2 {
        drawings(&client, OWNER, market, None, &done, closes).await.unwrap();
        assert_eq!(read(before).await, (270.274, json!({ "legs": "t,300,50" }), true, true));
        assert_eq!(read(after).await, (270.0, json!({}), false, false), "drawn after it");
        assert_eq!(read(on_rsi).await.0, 70.0, "an RSI's line is no price");
        assert_eq!(read(old).await.0, 268.0);
        assert_eq!(read(moved).await, (268.0, json!({}), false, false), "already on the bars as they are");
        assert_eq!(read(half).await, (675.0, json!({}), false, false), "near neither: left be");
    }
    let stamp = async |id: i64| -> Option<i64> { client.query_one("SELECT basis_day FROM drawing WHERE id = $1", &[&id]).await.unwrap().get(0) };
    assert_eq!((stamp(moved).await, stamp(half).await), (None, None), "undecided, and looked at again");
    // A bonus later: worked out from what was drawn, not from what it was scaled to.
    let bonus = act(day(12, 15), "BONUS 1:2");
    let two = at(day(12, 20), vec![split.clone(), bonus.clone()], 180.0);
    drawings(&client, OWNER, market, None, &two, closes).await.unwrap();
    assert_eq!(read(before).await.0, 180.182667);
    // The exchange's file corrected: the bonus gone, then the split a day later, then neither.
    drawings(&client, OWNER, market, None, &done, closes).await.unwrap();
    assert_eq!(read(before).await.0, 270.274);
    drawings(&client, OWNER, market, None, &at(day(11, 24), vec![Action { day: ex + 1, ..split.clone() }], 268.0), closes).await.unwrap();
    assert_eq!(read(before).await.0, 270.274);
    // Moved by an older Stonky, which leaves the stamps: the next action goes by where it was put.
    client.execute("UPDATE drawing SET points = $2 WHERE id = $1", &[&before, &json!([{ "time": day(11, 2) * DAY, "price": 271.5 }])]).await.unwrap();
    drawings(&client, OWNER, market, None, &done, closes).await.unwrap();
    assert_eq!((read(before).await.0, read(before).await.3), (271.5, false));
    let kept: Value = client.query_one("SELECT history FROM drawing WHERE id = $1", &[&before]).await.unwrap().get(0);
    assert_eq!(kept[0]["original"]["points"][0]["price"], 1351.37, "what was first drawn is not lost");
    drawings(&client, OWNER, market, None, &two, || vec![(day(11, 2), 180.0)]).await.unwrap();
    assert_eq!(read(before).await.0, 181.0, "scaled by the bonus alone");
    drawings(&client, OWNER, market, None, &done, closes).await.unwrap();
    // The split taken back: what was put down after it is carried back over it too, and stays so.
    for built in [day(11, 24), day(11, 24) + 90] {
        drawings(&client, OWNER, market, None, &at(built, vec![], 1350.0), closes).await.unwrap();
        assert_eq!((read(before).await.0, read(old).await.0), (1357.5, 1340.0));
    }

    // ---- alerts
    let alert = async |condition: &str, price: f64, start: Option<f64>, basis: Option<i64>| -> i64 {
        client
            .query_one("INSERT INTO alert (owner, market, condition, price, start_price, created_at, basis_day) VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id", &[&OWNER, &market, &condition, &price, &start, &ist(day(11, 5), 12, 0), &basis])
            .await
            .unwrap()
            .get(0)
    };
    let level = async |id: i64| -> f64 { client.query_one("SELECT price FROM alert WHERE id = $1", &[&id]).await.unwrap().get(0) };
    let doubt = async |id: i64| -> String { client.query_one("SELECT COALESCE(doubt->>'kind', '') FROM alert WHERE id = $1", &[&id]).await.unwrap().get(0) };
    let (known, unstamped) = (alert("greater", 1400.0, Some(1350.0), Some(day(11, 5))).await, alert("less", 1290.0, Some(1360.0), None).await);
    let carry = async |a: &Actions, own: Own, now: i64| {
        let a = a.clone();
        alerts(&client, OWNER, None, now, move |_| Some((a.clone(), own)), |_| closes()).await.unwrap();
    };
    carry(&none, None, ist(ex - 1, 15, 0)).await;
    assert_eq!(level(known).await, 1400.0, "the day before");
    carry(&none, None, ist(ex, 0, 1)).await;
    assert_eq!((level(known).await, level(unstamped).await), (280.0, 258.0), "before the day's first price");
    // Put off: its first trade is as yesterday's, and every alert is back, on the next look; and in again should it trade so.
    carry(&none, Some((1348.0, 1351.0)), ist(ex, 9, 20)).await;
    assert_eq!((level(known).await, level(unstamped).await), (1400.0, 1290.0));
    for now in [ist(ex, 9, 21), ist(ex, 9, 50)] {
        carry(&none, Some((268.0, 285.0)), now).await;
        assert_eq!(level(known).await, 280.0, "285 meets it, whatever a page holds");
    }
    // It did not trade that day at all: it waits for the day it does.
    let untraded = Actions { built: ex, ..none.clone() };
    carry(&untraded, None, ist(ex, 21, 0)).await;
    assert_eq!(level(known).await, 280.0);
    // Rows of before the stamps, met only now.
    let (since, unsaid) = (alert("less", 250.0, Some(270.0), None).await, alert("less", 700.0, None, None).await);
    // The build finds it done: nothing more. One set from 270 was of after it; one that says nothing is asked about, not decided.
    carry(&done, None, ist(day(11, 24), 20, 0)).await;
    assert_eq!((level(known).await, level(unstamped).await, level(since).await, level(unsaid).await), (280.0, 258.0, 250.0, 700.0));
    assert_eq!((doubt(known).await, doubt(since).await, doubt(unsaid).await), (String::new(), String::new(), "old".into()));
    // Edited by an older Stonky, then a bonus.
    client.execute("UPDATE alert SET price = 300, start_price = 268 WHERE id = $1", &[&known]).await.unwrap();
    carry(&done, None, ist(day(11, 25), 9, 0)).await;
    carry(&at(day(12, 20), vec![split.clone(), act(day(12, 15), "BONUS 1:1")], 150.0), None, ist(day(12, 20), 20, 0)).await;
    assert_eq!(level(known).await, 150.0);
    // Both taken back: from 300 of after the split to 1,500 of before it.
    carry(&at(day(12, 20), vec![], 1350.0), None, ist(day(12, 21), 9, 0)).await;
    assert_eq!((level(known).await, level(unstamped).await), (1500.0, 1290.0));
    for t in ["drawing", "alert"] {
        client.execute(&format!("DELETE FROM {t} WHERE owner = $1"), &[&OWNER]).await.unwrap();
    }
}
