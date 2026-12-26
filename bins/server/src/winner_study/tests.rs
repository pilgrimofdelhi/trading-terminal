//! The Winner Study's server side on a market made up in the stores' own formats.

use std::time::Duration;

use tradoor_edgelab::RunConfig;
use tradoor_edgelab::config::Mode;

use super::*;
use crate::edgelab::tests::{Gone, auth, finished, real_shaped, temp_dir};

fn study_on(dir: &Path, lab: &Arc<EdgeLab>) -> Arc<WinnerStudy> {
    WinnerStudy::open(dir, lab.sources(), lab.clone())
}

/// Waits for the market's days, as a page asking again does.
fn ready(s: &Arc<WinnerStudy>) -> Arc<Days> {
    for _ in 0..3_000 {
        if let (Some(d), true) = s.market_days((s.source)().as_ref()) {
            return d;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("the market's days never came")
}

fn stock_of(s: &Arc<WinnerStudy>, symbol: &str) -> Value {
    match s.stock(symbol, None) {
        Ok(b) => serde_json::from_slice(&b).unwrap(),
        Err(e) => panic!("{symbol}: {}", e.map_or("not in yet".into(), |e| e.1)),
    }
}

#[test]
fn a_stock_s_trends_are_the_study_s_and_no_study_is_needed() {
    let dir = temp_dir("wstudy");
    let _gone = Gone(dir.clone());
    let lab = real_shaped(&dir, 90, 900);
    let s = study_on(&dir, &lab);
    // The first asker is told to wait, and the list is empty without a run.
    assert!(matches!(s.stock("CO1_NS", None), Err(None)));
    assert_eq!(s.list(), json!({ "run": null, "cases": [] }));
    let days = ready(&s);
    let one = stock_of(&s, "CO20_NS");
    assert!(one["fresh"] == true && one["trends"].as_array().unwrap().len() > 1 && one["weeks"].as_array().unwrap().len() > 100);
    assert!(matches!(s.stock("NOBODY_NS", None), Err(Some(e)) if e.0 == StatusCode::NOT_FOUND));
    // As it stood on a day, for a replay: nothing of what came after.
    let day = one["trends"][1]["start"].as_str().unwrap().to_string();
    let then: Value = serde_json::from_slice(&s.stock("CO20_NS", parse_day(&day)).ok().unwrap()).unwrap();
    assert_eq!((then["to"].as_str(), then["trends"].as_array().unwrap().len(), then["trends"][1]["ended"].as_str()), (Some(day.as_str()), 2, Some("open")));
    // Kept: another server of the same folder has them at once.
    let again = study_on(&dir, &lab);
    assert!(again.market_days((again.source)().as_ref()).1 && stock_of(&again, "CO20_NS") == one);
    // The study's own cases, stock by stock.
    let id = lab.start(RunConfig { mode: Mode::Winners, ..RunConfig::default() }).unwrap();
    assert_eq!(finished(&lab, &id)["status"], "done");
    let w = lab.winners_of(&id).unwrap();
    let mut checked = 0;
    for symbol in w.cases.iter().filter_map(|c| c.market.clone()).collect::<std::collections::BTreeSet<_>>() {
        let ours: Vec<CaseRow> = stock_of(&s, &symbol)["trends"].as_array().unwrap().iter().filter(|t| !t["case"].is_null()).map(|t| serde_json::from_value(t["case"].clone()).unwrap()).collect();
        let theirs: Vec<CaseRow> = w.cases.iter().filter(|c| c.market.as_ref() == Some(&symbol)).cloned().collect();
        assert_eq!(ours, theirs, "{symbol}");
        checked += ours.len();
    }
    assert!(checked > 40, "{checked}");
    assert_eq!(days.sessions(None).last().map(|d| d.0.clone()), w.market.last().map(|m| m.day.clone()).max(Some(w.to.clone())));
    let list = s.list();
    assert_eq!((list["run"].as_str(), list["cases"].as_array().map(Vec::len), list["gone"].as_u64()), (Some(id.as_str()), Some(w.cases.iter().filter(|c| c.market.is_some()).count()), Some(w.cases.iter().filter(|c| c.market.is_none()).count() as u64)));
}

#[test]
fn a_chart_to_train_on_says_nothing_of_what_it_is_or_what_came() {
    let dir = temp_dir("eye");
    let _gone = Gone(dir.clone());
    let lab = real_shaped(&dir, 90, 1_100);
    let s = study_on(&dir, &lab);
    // No study: no set, and no error.
    assert!(matches!(s.card(), Ok(None)));
    let id = lab.start(RunConfig { mode: Mode::Winners, ..RunConfig::default() }).unwrap();
    assert_eq!(finished(&lab, &id)["status"], "done");
    ready(&s);
    let w = lab.winners_of(&id).unwrap();
    let card = || s.card().ok().flatten().unwrap();
    let mut won = [0, 0];
    for n in 0..12 {
        let c = card();
        let t: Training = s.read("training.json").unwrap();
        let (market, setup) = t.set[n].clone();
        let case = w.cases.iter().find(|c| c.market.as_ref() == Some(&market) && c.setup == setup).unwrap();
        let text = c.body.to_string();
        let name = market.trim_end_matches("_NS");
        for word in [market.as_str(), &format!("\"{name}\""), "winner", "failure", "outcome", "\"rise_start\"", "2018-", "2019-", "2020-", "2021-", "2022-"] {
            assert!(!text.contains(word), "{word} is told");
        }
        assert_eq!((c.body["n"].as_u64(), c.body["over"].as_bool()), (Some(n as u64 + 1), Some(false)));
        // The last bar is the setup's: 100, and no bar, week or result after it.
        let rows = |interval: &str| s.eye_bars(&c.symbol, interval, None, None, 5_000).unwrap();
        let (days, weeks) = (rows("1d"), rows("1w"));
        let last = days.as_array().unwrap().last().unwrap().clone();
        assert_eq!(last[4], 100.0);
        let day = |v: &Value| parse_day(v.as_str().unwrap()).unwrap();
        let end = last[0].as_f64().unwrap() as i64 / DAY;
        assert_eq!(day(&c.body["setup"]), end);
        assert!(c.body["market"].as_array().unwrap().iter().all(|d| day(&d[0]) <= end) && c.body["history"]["weeks"].as_array().unwrap().iter().chain(c.body["history"]["quarters"].as_array().unwrap()).all(|w| day(&w["day"]) <= end));
        // Weekdays are kept, and a week is its days'.
        assert_eq!((day(&c.body["setup"]) - parse_day(&setup).unwrap()).rem_euclid(7), 0);
        let (sum, of) = (|v: &Value| v.as_array().unwrap().iter().map(|r| r[5].as_f64().unwrap()).sum::<f64>(), weeks.as_array().unwrap());
        assert!((sum(&days) - sum(&weeks)).abs() < 1.0 && of.last().unwrap()[4] == 100.0 && of.iter().all(|r| (r[0].as_f64().unwrap() as i64 / DAY + 3).rem_euclid(7) == 0));
        // Paged as any market's.
        assert_eq!(s.eye_bars(&c.symbol, "1d", None, Some(of[of.len() / 2][0].as_f64().unwrap() as i64), 7).unwrap().as_array().unwrap().len(), 7);
        // Another name, or the last chart's, is no chart.
        assert!(s.eye_bars("EYE_00000000_NSEI", "1d", None, None, 10).is_none());
        if n == 0 {
            s.more().unwrap();
            let later = card();
            assert!(later.symbol != c.symbol && s.eye_bars(&c.symbol, "1d", None, None, 10).is_none());
            let grown = later.bars.len() - c.bars.len();
            assert!((1..=5).contains(&grown) && later.bars[..c.bars.len()] == c.bars[..], "{grown}");
            assert_eq!(later.body["weeks"], 1);
            // Read again after a restart: the same.
            assert_eq!(study_on(&dir, &lab).card().ok().flatten().unwrap().symbol, later.symbol);
        }
        let said = if n % 3 == 0 { Some("skip") } else if n == 1 { None } else { Some("buy") };
        assert_eq!(s.answer(&c.symbol.replace("EYE_", "EYE_0"), None, vec![]).unwrap_err().0, StatusCode::CONFLICT, "another tab's");
        let a = s.answer(&card().symbol, said.map(str::to_string), vec!["tight base".into(), "Tight Base".into()]).unwrap();
        assert_eq!((a["market"].as_str().map(str::to_string), a["case"]["outcome"].as_str(), a["answer"]["reasons"].clone()), (Some(format!("index:{market}")), Some(case.outcome.as_str()), json!(["tight base"])));
        if let Some(k) = said {
            won[(k == "skip") as usize] += (case.outcome == "winner") as usize;
        }
    }
    let score = card().body["score"].clone();
    assert_eq!((score["done"].as_u64(), score["shown"].as_u64(), score["buys"].as_u64(), score["skips"].as_u64()), (Some(11), Some(1), Some(7), Some(4)));
    assert_eq!((score["buysWon"].as_u64(), score["skipsWon"].as_u64()), (Some(won[0] as u64), Some(won[1] as u64)));
    let judged = w.cases.iter().filter(|c| c.market.is_some() && matches!(c.outcome.as_str(), "winner" | "failure"));
    let share = judged.clone().filter(|c| c.outcome == "winner").count() as f64 / judged.count() as f64 * 100.0;
    assert_eq!(score["mix"].as_f64(), Some(share.round()));
    for _ in 0..MOST_WEEKS {
        s.more().unwrap();
    }
    assert_eq!(s.more().unwrap_err().0, StatusCode::CONFLICT);
    // One whose prices are gone is passed over, and the set goes on with the next.
    let mut t: Training = s.read("training.json").unwrap();
    let (at, next) = (t.done.len(), t.set[t.done.len()].clone());
    t.set.insert(at, ("LEFT_NS".into(), "2020-01-01".into()));
    s.save(&t).unwrap();
    assert_eq!((card().body["n"].as_u64(), s.read::<Training>("training.json").unwrap().set[at].clone()), (Some(at as u64 + 1), next));
    // A new set begins from nothing.
    s.set(true).unwrap();
    assert_eq!((card().body["n"].as_u64(), card().body["score"]["done"].as_u64()), (Some(1), Some(0)));
}

#[test]
fn notes_are_kept_by_stock_and_trend_and_never_written_over_when_damaged() {
    let dir = temp_dir("wnotes");
    let _gone = Gone(dir.clone());
    let lab = real_shaped(&dir, 5, 300);
    let s = study_on(&dir, &lab);
    let tags = |l: &[&str]| l.iter().map(|t| t.to_string()).collect::<Vec<_>>();
    s.put_note("CO1_NS", None, tags(&["leader", " leader ", "", "tight\u{7} base"]), "  first line\nsecond\u{0} ").unwrap();
    s.put_note("CO1_NS", Some("2019-05-03"), tags(&["leader"]), "a slow start").unwrap();
    s.put_note("CO2_NS", None, tags(&["early"]), "").unwrap();
    let v = study_on(&dir, &lab).notes_of("CO1_NS").unwrap();
    assert_eq!(v, json!({ "note": { "tags": ["leader", "tight base"], "note": "first line\nsecond", "trends": { "2019-05-03": { "tags": ["leader"], "note": "a slow start" } } }, "tags": ["leader", "early", "tight base"] }));
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(dir.join("winner-study/notes.json")).unwrap().permissions().mode() & 0o777, 0o600);
    // Emptied, it is gone; the rest stays.
    s.put_note("CO1_NS", Some("2019-05-03"), vec![], "").unwrap();
    s.put_note("CO2_NS", None, vec![], " ").unwrap();
    assert_eq!(s.all_notes().unwrap().keys().collect::<Vec<_>>(), ["CO1_NS"]);
    assert_eq!(s.put_note("CO1_NS", None, vec!["x".repeat(99); 1], &"n".repeat(9_000)).unwrap()["note"]["note"].as_str().map(str::len), Some(4_000));
    std::fs::write(dir.join("winner-study/notes.json"), "{half").unwrap();
    assert!(s.notes_of("CO1_NS").is_err() && s.put_note("CO1_NS", None, vec![], "new").is_err());
    assert_eq!(std::fs::read_to_string(dir.join("winner-study/notes.json")).unwrap(), "{half");
}

#[tokio::test(flavor = "multi_thread")]
async fn all_of_it_is_the_owner_s_alone_and_kept_by_no_shared_cache() {
    let dir = temp_dir("wapi");
    let _gone = Gone(dir.clone());
    let d = dir.clone();
    let (lab, s) = tokio::task::spawn_blocking(move || { let lab = real_shaped(&d, 40, 700); let s = study_on(&d, &lab); (lab, s) }).await.unwrap();
    let app: Router = Router::new().nest("/api/winner-study", router(WinnerStudyApi { study: s.clone(), auth: auth() }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = reqwest::Client::new();
    let ask = |method: &str, who: &'static str, path: &str, body: &'static str| http.request(method.parse().unwrap(), format!("http://{addr}/api/winner-study{path}")).header("x-who", who).header("content-type", "application/json").body(body).send();
    let written = r#"{"market": "index:CO1_NS", "tags": ["a"]}"#;
    for (method, path, body) in [("GET", "/stock?market=index:CO1_NS", ""), ("GET", "/market", ""), ("GET", "/cases", ""), ("GET", "/notes?market=index:CO1_NS", ""), ("PUT", "/notes", written), ("GET", "/train", ""), ("POST", "/train/more", ""), ("POST", "/train/answer", r#"{"symbol": "x", "said": "buy"}"#), ("POST", "/train/new", "")] {
        assert_eq!([ask(method, "", path, body).await.unwrap().status(), ask(method, "other", path, body).await.unwrap().status()], [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN], "{method} {path}");
    }
    assert!(!dir.join("winner-study").exists(), "nothing written, nothing begun for another account");
    assert_eq!(ask("GET", "owner", "/stock?market=index:CO1_NS", "").await.unwrap().status(), StatusCode::ACCEPTED);
    let s2 = s.clone();
    tokio::task::spawn_blocking(move || ready(&s2)).await.unwrap();
    for (method, path, body, status) in [("GET", "/stock?market=index:CO1_NS", "", 200), ("GET", "/market", "", 200), ("GET", "/cases", "", 200), ("PUT", "/notes", written, 200), ("GET", "/notes?market=index:CO1_NS", "", 200), ("GET", "/train", "", 200), ("GET", "/stock?market=index:CO1_NS&until=x", "", 400), ("GET", "/stock?market=binance-perp:BTCUSDT", "", 400), ("GET", "/stock?market=index:../../x", "", 400), ("GET", "/stock?market=index:EYE_00000000_NSEI", "", 400), ("PUT", "/notes", r#"{"market": "index:CO1_NS", "trend": "x"}"#, 400), ("POST", "/train/answer", r#"{"symbol": "x", "said": "sell"}"#, 400)] {
        let r = ask(method, "owner", path, body).await.unwrap();
        assert_eq!(r.status().as_u16(), status, "{method} {path}");
        assert!(status != 200 || r.headers()["cache-control"].to_str().unwrap().starts_with("private"), "{path}");
    }
    drop(lab);
}

/// How long one stock takes with the market's days in: `cargo test --release -p tradoor-server time_one_stock -- --ignored --nocapture`.
#[test]
#[ignore]
fn time_one_stock() {
    let dir = temp_dir("wtime");
    let _gone = Gone(dir.clone());
    let lab = real_shaped(&dir, 800, 2_200);
    let s = study_on(&dir, &lab);
    let started = std::time::Instant::now();
    ready(&s);
    println!("the market's days: {:?}, {} bytes kept", started.elapsed(), std::fs::metadata(dir.join("winner-study/market.json")).unwrap().len());
    let again = study_on(&dir, &lab);
    let started = std::time::Instant::now();
    again.market_days((again.source)().as_ref());
    println!("read back: {:?}", started.elapsed());
    let mut took: Vec<(Duration, usize)> = (20..60).map(|k| { let t = std::time::Instant::now(); let b = s.stock(&format!("CO{k}_NS"), None).map(|b| b.len()).unwrap_or(0); (t.elapsed(), b) }).collect();
    took.sort();
    println!("a stock: middle {:?}, slowest {:?}", took[took.len() / 2], took[took.len() - 1]);
    let t = std::time::Instant::now();
    let _ = s.stock("CO30_NS", None);
    println!("again: {:?}", t.elapsed());
}

/// Answers on an invented market for the page's own checks (web/scripts/mock-winner-study.json): written to `WSTUDY_JSON`.
#[test]
#[ignore]
fn write_the_page_s_answers() {
    let Ok(path) = std::env::var("WSTUDY_JSON") else { return };
    let dir = temp_dir("wmock");
    let _gone = Gone(dir.clone());
    let lab = real_shaped(&dir, 120, 1_500);
    let s = study_on(&dir, &lab);
    let id = lab.start(RunConfig { mode: Mode::Winners, ..RunConfig::default() }).unwrap();
    assert_eq!(finished(&lab, &id)["status"], "done");
    let days = ready(&s);
    let list = s.list();
    let src = (s.source)();
    let bars = |symbol: &str| json!(src.daily(symbol).iter().map(|b| json!([b.day * DAY, b.open, b.high, b.low, b.close, b.volume])).collect::<Vec<_>>());
    // Those with the most to look at.
    let mut by: Vec<(usize, String)> = Vec::new();
    for symbol in list["cases"].as_array().unwrap().iter().filter_map(|c| c["market"].as_str()).collect::<std::collections::BTreeSet<_>>() {
        let v = stock_of(&s, symbol);
        let rich = v["trends"].as_array().unwrap().iter().filter(|t| t["rise"].as_f64() > Some(40.0)).count() * 3 + v["quarters"].as_array().unwrap().len();
        by.push((rich, symbol.to_string()));
    }
    by.sort_by(|a, b| b.cmp(a));
    let picked: Vec<String> = by.iter().take(2).map(|b| b.1.clone()).collect();
    let card = || s.card().ok().flatten().unwrap();
    let eye = |c: &Card| s.eye_bars(&c.symbol, "1d", None, None, 9_999).unwrap();
    let first = card();
    let first_bars = eye(&first);
    s.more().unwrap();
    let more = card();
    let more_bars = eye(&more);
    let answer = s.answer(&more.symbol, Some("buy".into()), vec!["tight base".into()]).unwrap();
    let answered = symbol_of(answer["market"].as_str().unwrap()).unwrap().to_string();
    let next = card();
    let stocks: serde_json::Map<String, Value> = picked.iter().chain([&answered]).map(|m| (m.clone(), json!({ "history": stock_of(&s, m), "bars": bars(m) }))).collect();
    let v = json!({ "cases": list, "market": { "days": days.sessions(None) }, "stocks": stocks, "train": [{ "card": first.body, "bars": first_bars }, { "card": more.body, "bars": more_bars }, { "card": next.body, "bars": eye(&next) }], "answer": answer });
    std::fs::write(&path, v.to_string()).unwrap();
    println!("{picked:?} {answered} {} bytes", v.to_string().len());
}
