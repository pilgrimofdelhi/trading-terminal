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
    Stop { price, on: on.into(), how: "10%".into(), symbol: "AAA".into(), isin: "INE111A01017".into(), alert: Some(7) }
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
    let now = |on: &str| { let v = told(&stop(1000.0, on), &made); (v["now"].as_f64().unwrap(), v["moved"].as_bool().unwrap()) };
    // Before both: 1,000 is 500 after the bonus, 100 after the split.
    assert_eq!(now("2026-03-09"), (100.0, true));
    assert_eq!(now("2026-03-10"), (200.0, true), "set on the ex-date: its price then already");
    assert_eq!(now("2026-06-10"), (1000.0, true));
    assert_eq!(now("2026-08-10"), (1000.0, false));
    // As set, it is kept as set.
    assert_eq!(told(&stop(1000.0, "2026-03-09"), &made)["price"], 1000.0);
    let other = Stop { symbol: "ZZZ".into(), ..stop(1000.0, "2026-01-01") };
    assert_eq!(told(&other, &made)["now"], 1000.0, "a stock with no days here");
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
    let app: Router = Router::new().nest("/api", router(StopsApi { stops: Stops::new(&d), prices: Arc::new(Made(Vec::new())), auth }));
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
    let v: Value = serde_json::from_str(&http.delete(&one).header("x-who", "owner").send().await.unwrap().text().await.unwrap()).unwrap();
    assert!(v["stops"].as_object().unwrap().is_empty());
    std::fs::remove_dir_all(d.parent().unwrap()).unwrap();
}
