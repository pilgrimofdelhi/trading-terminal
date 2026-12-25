//! A planned stop kept, brought through a split, and the owner's alone. Invented stocks only.

use std::collections::HashMap;

use tradoor_engine::charges::ChargesModel;
use tradoor_screens::Bar;

use super::super::context::{Event, Found};
use super::*;

struct Made(Vec<Event>);

impl Prices for Made {
    fn find(&self, names: &[(String, String)]) -> Option<Found> {
        (names[0].0 == "AAA").then(|| Found { symbol: "AAA_NS".into(), sector: None, events: self.0.clone() })
    }
    fn bars(&self, _: &str) -> Vec<Bar> {
        Vec::new()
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

fn stop(price: f64, on: &str) -> Stop {
    Stop { price, on: on.into(), how: "10%".into(), symbol: "AAA".into(), isin: "INE111A01017".into(), alert: Some(7), ..Stop::default() }
}

/// No tradebook, no broker, every day a trading day.
fn nobody() -> Sources {
    Sources { book: Arc::new(|| Ok(Arc::default())), dhan: Arc::new(|| None), trading: Arc::new(|_| true) }
}

/// No splits but the context's own.
fn unlisted() -> Today {
    Arc::new(|_| None)
}

fn temp() -> PathBuf {
    let d = std::env::temp_dir().join(format!("stonky-stops-{}-{}", std::process::id(), tradoor_store::now_ms()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_stop_is_brought_through_the_splits_after_it() {
    let day = |s: &str| parse_day(s).unwrap();
    let made = Made(vec![
        Event { day: day("2026-03-10"), factor: 0.5, kind: Kind::Bonus },
        Event { day: day("2026-06-10"), factor: 0.2, kind: Kind::Split },
        Event { day: day("2026-08-10"), factor: 0.9, kind: Kind::Other },
    ]);
    let held = Holdings::default();
    let w = World { prices: &made, today: &unlisted(), held: &held, trading: &|_| true, now: day("2026-09-01") * 86_400_000 };
    let now = |on: &str| { let v = told("K", &stop(1000.0, on), &w); (v["now"].as_f64().unwrap(), v["moved"].as_bool().unwrap()) };
    // Before both: 1,000 is 500 after the bonus, 100 after the split.
    assert_eq!(now("2026-03-09"), (100.0, true));
    assert_eq!(now("2026-03-10"), (200.0, true), "set on the ex-date: its price then already");
    assert_eq!(now("2026-06-10"), (1000.0, true));
    assert_eq!(now("2026-08-10"), (1000.0, false));
    // As set, it is kept as set.
    assert_eq!(told("K", &stop(1000.0, "2026-03-09"), &w)["price"], 1000.0);
    let other = Stop { symbol: "ZZZ".into(), ..stop(1000.0, "2026-01-01") };
    assert_eq!(told("K", &other, &w)["now"], 1000.0, "a stock with no days here");
}

#[test]
fn kept_across_restarts_private_and_never_over_a_file_that_cannot_be_read() {
    let d = temp();
    let s = Stops::new(&d);
    assert!(s.all().unwrap().is_empty());
    s.set("INE111A01", Some(stop(90.5, "2026-12-24"))).unwrap();
    s.set("index:BBB_NS", Some(stop(10.0, "2026-12-24"))).unwrap();
    let again = Stops::new(&d);
    assert_eq!(again.all().unwrap()["INE111A01"], stop(90.5, "2026-12-24"));
    assert_eq!(again.set("index:BBB_NS", None).unwrap().len(), 1);
    let file = d.join("journal").join("stops.json");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    std::fs::write(&file, b"{broken").unwrap();
    assert!(again.all().is_err() && again.set("A", Some(stop(1.0, ""))).is_err());
    assert_eq!(std::fs::read(&file).unwrap(), b"{broken");
    std::fs::remove_dir_all(d).unwrap();
}

#[tokio::test]
async fn the_api_is_the_owner_s_alone_and_takes_only_a_stop() {
    use crate::brokers::Caller;
    let d = temp().join("api");
    let auth: Auth = Arc::new(|h: HeaderMap| -> tradoor_brokers::BoxFuture<'static, (Caller, Option<String>)> {
        let who = h.get("x-who").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        Box::pin(async move {
            match who.as_str() {
                "owner" => (Caller::Owner, Some("owner-account-0000".to_string())),
                "other" => (Caller::Account, Some("other-account-0000".to_string())),
                _ => (Caller::Anonymous, None),
            }
        })
    });
    let app: Router = Router::new().nest("/api", router(StopsApi { stops: Stops::new(&d), prices: Arc::new(Made(Vec::new())), today: unlisted(), auth, linked: Arc::new(|_| Box::pin(async { true })), sources: nobody() }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/api/stops", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = reqwest::Client::new();
    let one = format!("{url}/INE111A01");
    let body = json!({ "price": 90.5, "how": "10%", "symbol": "AAA", "isin": "INE111A01017", "alert": null }).to_string();
    for (who, status) in [("", 401), ("other", 403)] {
        assert_eq!(http.get(&url).header("x-who", who).send().await.unwrap().status().as_u16(), status);
        assert_eq!(http.put(&one).header("x-who", who).body(body.clone()).send().await.unwrap().status().as_u16(), status);
        assert_eq!(http.delete(&one).header("x-who", who).send().await.unwrap().status().as_u16(), status);
    }
    assert!(!d.join("journal").exists(), "nothing written for anyone else");
    for bad in ["{}", r#"{"price": 0}"#, r#"{"price": -5}"#, r#"{"price": "x"}"#, "nonsense"] {
        assert_eq!(http.put(&one).header("x-who", "owner").body(bad).send().await.unwrap().status().as_u16(), 400, "{bad}");
    }
    assert_eq!(http.put(format!("{url}/a%2Fb")).header("x-who", "owner").body(body.clone()).send().await.unwrap().status().as_u16(), 400);
    let res = http.put(&one).header("x-who", "owner").body(body).send().await.unwrap();
    assert_eq!((res.status().as_u16(), res.headers()["cache-control"].to_str().unwrap()), (200, "private, no-store"));
    let v: Value = serde_json::from_str(&http.get(&url).header("x-who", "owner").send().await.unwrap().text().await.unwrap()).unwrap();
    let s = &v["stops"]["INE111A01"];
    assert_eq!((s["price"].as_f64(), s["now"].as_f64(), s["on"].as_str().map(str::len)), (Some(90.5), Some(90.5), Some(10)));
    // What one would be: the owner's alone, and nothing is kept of it.
    let ask = json!({ "stops": { "INE222A01": { "price": 1.0, "how": "trail", "symbol": "AAA", "isin": "INE111A01017", "trail": { "first": 15, "trail": 20, "avg": 100.0, "since": "2026-01-05" } }, "INE555A01": { "price": 5.0 } } }).to_string();
    for (who, status) in [("", 401), ("other", 403)] {
        assert_eq!(http.post(format!("{url}/preview")).header("x-who", who).body(ask.clone()).send().await.unwrap().status().as_u16(), status);
    }
    let res = http.post(format!("{url}/preview")).header("x-who", "owner").body(ask).send().await.unwrap();
    assert_eq!((res.status().as_u16(), res.headers()["cache-control"].to_str().unwrap()), (200, "private, no-store"));
    let v: Value = serde_json::from_str(&res.text().await.unwrap()).unwrap();
    assert_eq!((v["would"].as_object().unwrap().len(), v["would"]["INE222A01"]["now"].as_f64(), &v["stops"]["INE222A01"]), (1, Some(85.0), &Value::Null));
    // Several at once, one of them trailing, and what he holds of it: the owner's alone too.
    let trail = json!({ "price": 1.0, "how": "trail", "symbol": "AAA", "isin": "INE111A01017", "trail": { "first": 15, "trail": 20, "avg": 100.0, "since": "2026-01-05" } });
    let many = json!({ "stops": { "INE222A01": trail, "INE333A01": null } }).to_string();
    let held = format!("{url}/held");
    for (who, status) in [("", 401), ("other", 403)] {
        assert_eq!(http.put(&url).header("x-who", who).body(many.clone()).send().await.unwrap().status().as_u16(), status);
        assert_eq!(http.put(&held).header("x-who", who).body("{}").send().await.unwrap().status().as_u16(), status);
    }
    for bad in ["{}", r#"{"stops": 5}"#, r#"{"stops": {"a/b": null}}"#, r#"{"stops": {"A": {"price": 1, "trail": {"first": 15, "trail": 200, "avg": 5}}}}"#, r#"{"stops": {"A": {"price": 1, "trail": {"first": 0, "trail": 20, "avg": 5}}}}"#] {
        assert_eq!(http.put(&url).header("x-who", "owner").body(bad).send().await.unwrap().status().as_u16(), 400, "{bad}");
    }
    let read = |t: String| serde_json::from_str::<Value>(&t).unwrap();
    let v = read(http.put(&url).header("x-who", "owner").body(many).send().await.unwrap().text().await.unwrap());
    let t = &v["stops"]["INE222A01"];
    assert_eq!((t["now"].as_f64(), t["trail"]["since"].as_str(), &v["tells"]), (Some(85.0), Some("2026-01-05"), &json!(true)));
    assert_eq!(v["set"], json!(["INE222A01"]));
    // A page of before that says what it finds held changes nothing.
    let v = read(http.put(&held).header("x-who", "owner").body(r#"{"held": {"INE222A01": {"avg": 5.0}}}"#).send().await.unwrap().text().await.unwrap());
    assert_eq!(v["stops"]["INE222A01"]["now"], 85.0);
    let made = v["stops"]["INE222A01"]["made"].as_i64().unwrap();
    // Only where there is none: one set in another tab since the list was made stands.
    let two = json!({ "onlyNew": true, "stops": { "INE222A01": { "price": 1.0 }, "INE444A01": { "price": 7.0 } } }).to_string();
    let v = read(http.put(&url).header("x-who", "owner").body(two).send().await.unwrap().text().await.unwrap());
    assert_eq!((&v["set"], &v["stops"]["INE222A01"]["now"], &v["stops"]["INE444A01"]["now"]), (&json!(["INE444A01"]), &json!(85.0), &json!(7.0)));
    let made4 = v["stops"]["INE444A01"]["made"].as_i64().unwrap();
    // Undo: the one changed since stays.
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    http.put(format!("{url}/INE222A01")).header("x-who", "owner").body(r#"{"price": 50, "alert": 9}"#).send().await.unwrap();
    let back = json!({ "made": { "INE222A01": made, "INE444A01": made4, "INE999A01": 1 } }).to_string();
    for (who, status) in [("", 401), ("other", 403)] {
        assert_eq!(http.post(format!("{url}/undo")).header("x-who", who).body(back.clone()).send().await.unwrap().status().as_u16(), status);
        assert_eq!(http.post(format!("{url}/INE222A01/checked")).header("x-who", who).body(r#"{"real": true}"#).send().await.unwrap().status().as_u16(), status);
    }
    let v = read(http.post(format!("{url}/undo")).header("x-who", "owner").body(back).send().await.unwrap().text().await.unwrap());
    assert_eq!((&v["undone"], &v["stops"]["INE222A01"]["now"], &v["stops"]["INE444A01"]), (&json!(["INE444A01"]), &json!(50.0), &Value::Null));
    assert_eq!(http.post(format!("{url}/INE222A01/checked")).header("x-who", "owner").body(r#"{"real": true}"#).send().await.unwrap().status().as_u16(), 400, "a fixed one has nothing to check");
    http.put(&url).header("x-who", "owner").body(r#"{"stops": {"INE222A01": null}}"#).send().await.unwrap();
    let v: Value = serde_json::from_str(&http.delete(&one).header("x-who", "owner").send().await.unwrap().text().await.unwrap()).unwrap();
    assert!(v["stops"].as_object().unwrap().is_empty());
    std::fs::remove_dir_all(d.parent().unwrap()).unwrap();
}

#[test]
fn a_stop_and_its_alert_are_at_one_price_over_an_ex_date() {
    let ex = parse_day("2026-12-24").unwrap();
    let split = Action { day: ex, factor: 0.2, words: "1:5 split".into() };
    let listed = Actions { built: ex - 1, traded: ex - 1, ahead: vec![split.clone()], last: 1350.0, ..Actions::default() };
    let built = Actions { built: ex, traded: ex, done: vec![split.clone()], last: 268.0, ..Actions::default() };
    let off = Actions { built: ex, traded: ex, missed: vec![split], last: 1348.0, ..Actions::default() };
    let made = Made(Vec::new());
    let by = |a: &Actions, own: Own| -> Today { let a = a.clone(); Arc::new(move |_| Some((a.clone(), own))) };
    let (morning, evening) = (ex * 86_400_000 + 9_000_000, ex * 86_400_000 + 50_000_000);
    let none = by(&listed, None);
    let set = |price: f64, was: Option<f64>, at: f64, before: Option<&Stop>| put_down(stop(price, ""), &Said { was, at_price: Some(at) }, before, &made, &none, morning);
    // Kept the day before at 1,300; seen before the open, on a chart still at 1,350, as 260.
    let first = stop(1300.0, "2026-12-20");
    assert_eq!(now_of(&first, &made, &none, morning), 260.0);
    for (what, s, now, back) in [
        ("as it was", first.clone(), 260.0, 1300.0),
        ("the box shows 260: 200 typed over it is 200", set(200.0, Some(260.0), 1350.0, Some(&first)), 200.0, 1000.0),
        ("a page of yesterday shows 1,300: 1,250 typed over it", set(1250.0, Some(1300.0), 1350.0, Some(&first)), 250.0, 1250.0),
        ("kept again unchanged", set(260.0, Some(260.0), 1350.0, Some(&first)), 260.0, 1300.0),
        ("a first stop, from the chart at 1,350", set(1300.0, None, 1350.0, None), 260.0, 1300.0),
    ] {
        assert_eq!(now_of(&s, &made, &none, morning), now, "{what}");
        assert_eq!(now_of(&s, &made, &by(&listed, Some((268.0, 266.0))), morning), now, "{what}, traded");
        assert_eq!(now_of(&s, &made, &by(&built, None), evening), now, "{what}, built");
        assert_eq!(now_of(&s, &made, &by(&off, None), evening), back, "{what}, and it did not happen");
        // Its alert, set at what the stop was answered as: the same from then on.
        let (a, own) = none("AAA_NS").unwrap();
        let alert = splits::today_s(&a, own, ex, now, Some(1350.0));
        for (day, after) in [(by(&listed, Some((268.0, 266.0))), now), (by(&built, None), now), (by(&off, None), back)] {
            let (a, own) = day("AAA_NS").unwrap();
            assert_eq!(splits::carried(&a, own, ex, now, alert.basis, &alert.base), after, "{what}: its alert");
        }
    }
}
