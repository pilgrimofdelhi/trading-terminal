//! Paper tracking on the server's own kind of files: written once a day, whole; read back after a restart; the owner's alone.

use tradoor_brokers::clock::{IstDate, NseClock};

use super::super::tracking::{Settled, Tracking};
use super::*;

/// A lab whose market has these sessions, NIFTY 500 with NIFTY 50.
fn lab_with(dir: &Path, stocks: usize, days: usize) -> (Arc<EdgeLab>, Vec<Day>) {
    let lab = real_shaped(dir, stocks, days, 0);
    let nifty = (lab.source)().index_daily();
    let rows: Vec<(i64, [f64; 4], f64)> = nifty.iter().map(|b| (b.day * DAY, [b.open * 4.0, b.high * 4.0, b.low * 4.0, b.close * 4.0], 0.0)).collect();
    DataDir::new(dir.join("series")).merge_write(&MarketRef::new(Venue::Index, "NIFTY_500_NSEI").unwrap(), Interval::D1, &crate::bhavcopy::ticks_of(&rows).unwrap(), now_ms()).unwrap();
    (lab, nifty.iter().map(|b| b.day).collect())
}

/// The prices settled up to a day, by a build, both set by the test.
#[allow(clippy::type_complexity)]
fn prices() -> (Arc<Mutex<([u64; 2], Day)>>, Settled) {
    let at = Arc::new(Mutex::new(([1, 1], 0)));
    let read = at.clone();
    (at, Arc::new(move || Some(*read.lock().unwrap()).filter(|p| p.1 > 0)))
}

/// A track's folder opened anew, as after a restart.
fn opened(lab: &EdgeLab, settled: &Settled) -> Arc<Tracking> {
    let t = Arc::new(Tracking::open(&lab.dir, lab.source.clone(), lab.defaults.clone()));
    t.follow(settled.clone(), NseClock::new());
    t
}

fn evening(day: Day) -> i64 {
    IstDate(day).at_minute(20 * 60)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_track_is_written_once_a_day_and_read_back_after_a_restart() {
    use std::os::unix::fs::PermissionsExt;

    let dir = temp_dir("tracking");
    let _gone = Gone(dir.clone());
    let (lab, days) = lab_with(&dir, 80, 800);
    let (at, settled) = prices();
    let t = opened(&lab, &settled);
    let set = |build: u64, day: Day| *at.lock().unwrap() = ([build, 1], day);
    // Begun at noon of session 720, with prices up to the day before: nothing to write yet.
    set(1, days[719]);
    let id = t.start(IstDate(days[720]).at_minute(12 * 60), false, lab.track_need()).unwrap();
    assert_eq!(t.write_due(evening(days[720])), Ok(0));
    assert_eq!(t.start(evening(days[720]), false, lab.track_need()).unwrap_err().0, StatusCode::CONFLICT);
    let folder = lab.dir.join("tracks").join(&id);
    let written = || {
        let mut l: Vec<String> = std::fs::read_dir(folder.join("days")).into_iter().flatten().filter_map(|e| e.unwrap().file_name().into_string().ok()).filter(|n| n.ends_with(".json")).collect();
        l.sort();
        l
    };
    // That evening: the first day, on time; the same prices again, nothing.
    set(2, days[720]);
    assert_eq!((t.write_due(evening(days[720])), t.write_due(evening(days[720]))), (Ok(1), Ok(0)));
    assert_eq!(written(), [format!("{}.json", day_str(days[720]))]);
    let first = std::fs::read(folder.join("days").join(&written()[0])).unwrap();
    // The computer off for eight sessions: caught up in order, all but the last marked; what was written stays as it was.
    set(3, days[728]);
    assert_eq!(t.write_due(evening(days[728])), Ok(8));
    let v = t.view(&id).unwrap().unwrap();
    assert_eq!((v["sessions"].as_u64(), v["late"].as_u64(), v["from"].as_str()), (Some(9), Some(7), Some(day_str(days[720]).as_str())));
    assert_eq!(std::fs::read(folder.join("days").join(&written()[0])).unwrap(), first);
    assert_eq!(std::fs::metadata(folder.join("rules.json")).unwrap().permissions().mode() & 0o777, 0o600);
    // A restart, with a write cut short beside the days: the same track, and it goes on.
    std::fs::write(folder.join("days").join(format!(".{}.json.tmp-1", day_str(days[729]))), b"{\"version\":1,\"day\":").unwrap();
    let t = opened(&lab, &settled);
    let near = |a: &Value, b: &Value| (a["lines"][8]["main"].as_f64().unwrap() - b["lines"][8]["main"].as_f64().unwrap()).abs() < 1e-6;
    let again = t.view(&id).unwrap().unwrap();
    assert!(near(&again, &v));
    assert_eq!((again["open"].as_array().map(Vec::len), &again["tomorrow"], &again["day"]), (v["open"].as_array().map(Vec::len), &v["tomorrow"], &v["day"]));
    set(4, days[760]);
    assert_eq!(t.write_due(evening(days[760])), Ok(32));
    let v = t.view(&id).unwrap().unwrap();
    assert!(!v["open"].as_array().unwrap().is_empty() && v["every"]["signals"].as_u64() > Some(0), "{}", v["every"]);
    assert!(v["lines"][40]["nifty500"].is_f64() && v["verdict"].is_null());
    // Ended, and another begun: the old one is still read. None goes on by itself.
    let two = t.start(evening(days[760]), true, lab.track_need()).unwrap();
    assert!(t.view(&id).unwrap().unwrap()["endedAt"].is_i64() && t.view(&two).unwrap().unwrap()["day"].is_null());
    let list = t.list(evening(days[760]), lab.track_need());
    assert_eq!(list["tracks"].as_array().unwrap().iter().filter(|x| x["endedAt"].is_null()).map(|x| x["id"].as_str().unwrap()).collect::<Vec<_>>(), [two.as_str()]);
    // Begun after the close of a day: that day's close is its first.
    assert_eq!(t.write_due(evening(days[760])), Ok(1));
    t.end(&two, evening(days[760])).unwrap();
    set(5, days[770]);
    assert_eq!(t.write_due(evening(days[770])), Ok(0));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_day_that_cannot_be_read_or_whose_prices_change_is_not_gone_past() {
    let dir = temp_dir("tracking-bad");
    let _gone = Gone(dir.clone());
    let (lab, days) = lab_with(&dir, 30, 700);
    // The prices are built again between two days' writing.
    let calls = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let (c, last) = (calls.clone(), days[655]);
    let moving: Settled = Arc::new(move || Some(([c.fetch_add(1, Ordering::Relaxed) / 4, 0], last)));
    let t = opened(&lab, &moving);
    let id = t.start(evening(days[650]), false, lab.track_need()).unwrap();
    calls.store(0, Ordering::Relaxed);
    let e = t.write_due(evening(days[655])).unwrap_err();
    assert!(e.contains("built again"), "{e}");
    let folder = lab.dir.join("tracks").join(&id).join("days");
    let n = std::fs::read_dir(&folder).map_or(0, |d| d.count());
    assert!((1..6).contains(&n), "{n}");
    assert!(t.list(0, lab.track_need())["trouble"].is_string());
    // Then from where it stood.
    let (at, settled) = prices();
    *at.lock().unwrap() = ([9, 9], last);
    let t = opened(&lab, &settled);
    assert_eq!(t.write_due(evening(days[655])), Ok(6 - n));
    // A day's file spoilt: said, and nothing is written after it.
    std::fs::write(folder.join(format!("{}.json", day_str(days[652]))), b"{\"version\":1").unwrap();
    *at.lock().unwrap() = ([10, 9], days[660]);
    let t = opened(&lab, &settled);
    assert!(t.write_due(evening(days[660])).unwrap_err().contains(&day_str(days[652])));
    assert!(t.view(&id).is_err());
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 6);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_tracks_are_the_owner_s_alone() {
    let dir = temp_dir("tracking-api");
    let _gone = Gone(dir.clone());
    write_market(&dir, &small());
    let lab = lab_on(&dir);
    let app: axum::Router = axum::Router::new().nest("/api/edgelab", router(EdgeLabApi { lab: lab.clone(), auth: auth() }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = reqwest::Client::new();
    let ask = |method: reqwest::Method, path: &str, who: &'static str| http.request(method, format!("http://{addr}/api/edgelab{path}")).header("x-who", who).send();
    use reqwest::{Method, StatusCode as S};
    for (method, path) in [(Method::GET, "/tracks"), (Method::POST, "/tracks"), (Method::GET, "/tracks/x"), (Method::POST, "/tracks/x/end")] {
        assert_eq!(ask(method.clone(), path, "").await.unwrap().status(), S::UNAUTHORIZED, "{path}");
        assert_eq!(ask(method, path, "other").await.unwrap().status(), S::FORBIDDEN, "{path}");
    }
    assert!(!dir.join("edgelab/tracks").exists(), "nothing written for another account");
    let body = |r: reqwest::Response| async { r.text().await.unwrap().parse::<Value>().unwrap() };
    let v = body(ask(Method::GET, "/tracks", "owner").await.unwrap()).await;
    // No study here to work the time out from.
    assert_eq!((v["tracks"].as_array().map(Vec::len), v["need"]["months"].as_u64(), v["need"]["sees"].is_null()), (Some(0), Some(36), true));
    let r = ask(Method::POST, "/tracks", "owner").await.unwrap();
    assert_eq!(r.status(), S::CREATED);
    let id = body(r).await["id"].as_str().unwrap().to_string();
    assert_eq!(ask(Method::POST, "/tracks", "owner").await.unwrap().status(), S::CONFLICT);
    let v = body(ask(Method::GET, &format!("/tracks/{id}"), "owner").await.unwrap()).await;
    assert_eq!((v["from"].as_str(), v["sessions"].as_u64()), (Some(day_str(NseClock::ist_date(now_ms()).0).as_str()), Some(0)));
    assert_eq!(ask(Method::GET, "/tracks/..%2F..%2Fruns", "owner").await.unwrap().status(), S::NOT_FOUND);
    assert_eq!(ask(Method::POST, &format!("/tracks/{id}/end"), "owner").await.unwrap().status(), S::NO_CONTENT);
    assert!(body(ask(Method::GET, "/tracks", "owner").await.unwrap()).await["tracks"][0]["endedAt"].is_i64());
}

/// The page's mock is a track as sent here.
#[test]
fn the_page_s_mock_has_the_shape_sent() {
    let mock: Value = serde_json::from_str(include_str!("../../../../../web/scripts/mock-track.json")).unwrap();
    let mut view = mock.clone();
    view.as_object_mut().unwrap().remove("endedAt");
    let ours: tradoor_edgelab::plans::track::View = serde_json::from_value(view.clone()).unwrap();
    assert_eq!(serde_json::to_value(&ours).unwrap(), view);
    assert!(!ours.open.is_empty() && !ours.own.is_empty() && !ours.tomorrow.is_empty() && !ours.sold.is_empty() && !ours.notes.is_empty());
}

/// How long an evening and a year caught up take on the whole market, and a track for the page: `TRACK_JSON=/some/file`,
/// as `time_the_swing_plans`.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn time_the_tracking() {
    let dir = temp_dir("tracking-time");
    let _gone = Gone(dir.clone());
    let (lab, days) = lab_with(&dir, 2_300, 2_000);
    let id = lab.start(RunConfig { mode: Mode::EntryPlan, ..RunConfig::default() }).unwrap();
    assert_eq!(finished(&lab, &id)["status"], "done");
    let need = lab.track_need();
    println!("{need:?}");
    let (at, settled) = prices();
    let t = opened(&lab, &settled);
    let id = t.start(evening(days[1_400]), false, need).unwrap();
    for (from, to) in [(1_400, 1_401), (1_401, 1_600), (1_600, 1_601), (1_601, 1_899), (1_899, 1_900)] {
        *at.lock().unwrap() = ([to as u64, 0], days[to]);
        let _ = std::fs::write("/proc/self/clear_refs", "5");
        let started = std::time::Instant::now();
        let n = t.write_due(evening(days[to])).unwrap();
        let took = started.elapsed();
        let peak = std::fs::read_to_string("/proc/self/status").unwrap_or_default().lines().find(|l| l.starts_with("VmHWM")).unwrap_or_default().to_string();
        println!("sessions {from} to {to}: {n} in {took:?}; {peak}");
    }
    let started = std::time::Instant::now();
    let t = opened(&lab, &settled);
    let v = t.view(&id).unwrap().unwrap();
    println!("read and shown in {:?}, {} bytes", started.elapsed(), v.to_string().len());
    let sizes: Vec<u64> = std::fs::read_dir(lab.dir.join("tracks").join(&id).join("days")).unwrap().map(|e| e.unwrap().metadata().unwrap().len()).collect();
    println!("{} days, {} bytes a day, {} the largest", sizes.len(), sizes.iter().sum::<u64>() / sizes.len() as u64, sizes.iter().max().unwrap());
    if let Ok(path) = std::env::var("TRACK_JSON") {
        std::fs::write(path, v.to_string()).unwrap();
    }
}
