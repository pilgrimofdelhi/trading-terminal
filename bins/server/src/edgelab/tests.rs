//! Edge Lab's service and API on a synthetic data folder written in the
//! stores' own formats.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::http::HeaderMap;
use serde_json::{json, Value};
use tradoor_brokers::BoxFuture;
use tradoor_core::Interval;
use tradoor_edgelab::synth::{generate, Spec, SynthMarket};
use tradoor_edgelab::{DataSource, RunConfig};
use tradoor_store::DataDir;
use tradoor_venues::{MarketRef, Venue};

use super::*;
use crate::brokers::Caller;
use crate::trade::api::Auth;

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("stonky-edgelab-{name}-{}-{}", std::process::id(), now_ms()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

struct Gone(PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `m` written as the server keeps it: daily bars, 5-min bars and screener pages.
pub fn write_market(dir: &Path, m: &SynthMarket) {
    let series = DataDir::new(dir.join("series"));
    let intraday = Intraday::open(dir);
    let daily = |symbol: &str, bars: &[DayBar]| {
        let rows: Vec<(i64, [f64; 4], f64)> = bars.iter().map(|b| (b.day * DAY, [b.open, b.high, b.low, b.close], b.volume)).collect();
        let ticks = crate::bhavcopy::ticks_of(&rows).unwrap();
        series.merge_write(&MarketRef::new(Venue::Index, symbol).unwrap(), Interval::D1, &ticks, now_ms()).unwrap();
    };
    daily(NIFTY, &m.nifty);
    intraday.write(NIFTY, Interval::M5, &m.nifty5).unwrap();
    for st in &m.stocks {
        daily(&st.symbol, &m.daily[&st.symbol]);
        intraday.write(&st.symbol, Interval::M5, &m.intraday[&st.symbol]).unwrap();
        if let Some(q) = m.quarters.get(&st.symbol) {
            const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            let cols: Vec<String> = q.iter().map(|x| {
                let (y, mo, _) = tradoor_core::time::civil_from_days(x.end);
                format!("{} {y}", MONTHS[mo as usize - 1])
            }).collect();
            let page = json!({
                "ticker": st.ticker, "fetched_at": 0, "consolidated": true, "ratios": [],
                "tables": { "quarters": { "columns": cols, "rows": [
                    { "label": "Sales", "values": q.iter().map(|x| x.sales).collect::<Vec<_>>() },
                    { "label": "Net Profit", "values": q.iter().map(|x| x.profit).collect::<Vec<_>>() },
                ] } },
            });
            std::fs::create_dir_all(dir.join("financials")).unwrap();
            std::fs::write(dir.join("financials").join(format!("{}.json", st.ticker)), page.to_string()).unwrap();
        }
    }
}

fn lab_on(dir: &Path) -> Arc<EdgeLab> {
    let intraday = Intraday::open(dir);
    let d = dir.to_path_buf();
    let source: Sources = Arc::new(move || {
        let listing: Listing = Arc::new(HashMap::new);
        Arc::new(ServerSource::new(&d, intraday.clone(), &listing, Arc::new(|_: &str| Daily::default()))) as Arc<dyn DataSource>
    });
    let defaults: Defaults = Arc::new(|| RunConfig { bootstrap: 200, ..RunConfig::default() });
    EdgeLab::open(dir, source, defaults).unpaused()
}

fn small() -> SynthMarket {
    generate(Spec { stocks: 10, days: 150, intraday_days: 90, ..Spec::default() })
}

#[test]
fn the_server_s_stores_read_back_as_the_synthetic_market() {
    let dir = temp_dir("source");
    let _gone = Gone(dir.clone());
    let m = small();
    write_market(&dir, &m);
    let lab = lab_on(&dir);
    let src = (lab.source)();
    let stocks = src.stocks();
    assert_eq!(stocks.len(), 10, "NIFTY (_NSEI) is not a stock");
    let sym = &stocks[0].symbol;
    assert_eq!(src.daily(sym).len(), 150);
    assert_eq!(src.daily(sym)[10], m.daily[sym][10]);
    let span = src.intraday_span(sym).unwrap();
    let days: Vec<Day> = m.daily[sym].iter().map(|b| b.day).collect();
    assert_eq!(span, (days[60], days[149]));
    let five = src.intraday(sym, days[100], days[101]);
    assert_eq!(five.len(), 150);
    assert_eq!(five[0], m.intraday[sym].iter().find(|c| tradoor_edgelab::data::day_of_ms(c.open_time) == days[100]).copied().unwrap());
    assert_eq!(src.quarters(sym), m.quarters.get(sym).cloned());
    assert_eq!(src.index_daily().len(), 150);
}

fn auth() -> Auth {
    Arc::new(|h: HeaderMap| -> BoxFuture<'static, (Caller, Option<String>)> {
        let who = h.get("x-who").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        Box::pin(async move {
            match who.as_str() {
                "owner" => (Caller::Owner, Some("owner-account-0000".to_string())),
                "other" => (Caller::Account, Some("other-account-0000".to_string())),
                _ => (Caller::Anonymous, None),
            }
        })
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn the_api_is_the_owner_s_and_a_run_goes_from_start_to_results() {
    use std::os::unix::fs::PermissionsExt;

    let dir = temp_dir("api");
    let _gone = Gone(dir.clone());
    write_market(&dir, &small());
    let lab = lab_on(&dir);
    let app: axum::Router = axum::Router::new().nest("/api/edgelab", router(EdgeLabApi { lab: lab.clone(), auth: auth() }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = reqwest::Client::new();
    let url = |p: &str| format!("http://{addr}/api/edgelab{p}");
    for p in ["/setups", "/coverage", "/runs", "/runs/x", "/today"] {
        assert_eq!(http.get(url(p)).send().await.unwrap().status(), reqwest::StatusCode::UNAUTHORIZED, "{p}");
        assert_eq!(http.get(url(p)).header("x-who", "other").send().await.unwrap().status(), reqwest::StatusCode::FORBIDDEN, "{p}");
    }
    assert_eq!(http.post(url("/runs")).header("x-who", "other").body("{}").send().await.unwrap().status(), reqwest::StatusCode::FORBIDDEN);
    assert!(!dir.join("edgelab/runs").exists(), "nothing written for another account");
    let get = |p: String| {
        let http = http.clone();
        async move { http.get(p).header("x-who", "owner").send().await.unwrap().text().await.unwrap().parse::<Value>().unwrap() }
    };
    let setups = get(url("/setups")).await;
    assert_eq!(setups["setups"][0]["id"], "pdh-breakout");
    assert_eq!(setups["defaults"]["settings"]["riskPct"], 0.5);
    let cov = get(url("/coverage")).await;
    assert_eq!((cov["stocks"].clone(), cov["intraday"]["stocks"].clone()), (json!(10), json!(10)));
    assert_eq!(cov["financials"]["stocks"], 9, "every 8th synthetic company has no results");
    // A bad config says why.
    let res = http.post(url("/runs")).header("x-who", "owner").body(r#"{"variants": []}"#).send().await.unwrap();
    assert_eq!(res.status(), reqwest::StatusCode::BAD_REQUEST);
    // A run, with the settings merged field by field.
    let res = http.post(url("/runs")).header("x-who", "owner").body(r#"{"settings": {"riskPct": 0.4}, "carry": true}"#).send().await.unwrap();
    assert_eq!(res.status(), reqwest::StatusCode::ACCEPTED);
    let id = res.text().await.unwrap().parse::<Value>().unwrap()["id"].as_str().unwrap().to_string();
    let mut done = Value::Null;
    for _ in 0..600 {
        let v = get(url(&format!("/runs/{id}"))).await;
        if v["status"] != "running" {
            done = v;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(done["status"], "done", "{}", done["error"]);
    assert_eq!(done["config"]["settings"]["riskPct"], 0.4);
    assert_eq!(done["config"]["settings"]["capital"], 1_000_000.0);
    assert_eq!(done["result"]["variants"].as_array().unwrap().len(), 3);
    assert!(done["result"]["variants"][0]["summary"]["trades"].as_u64().unwrap() > 0);
    let list = get(url("/runs")).await;
    assert_eq!(list["runs"][0]["id"], id.as_str());
    assert!(list["runs"][0].get("result").is_none(), "the list leaves results out");
    // Private files.
    assert_eq!(std::fs::metadata(dir.join("edgelab")).unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(std::fs::metadata(dir.join(format!("edgelab/runs/{id}.json"))).unwrap().permissions().mode() & 0o777, 0o600);
    // Today's list, with the run's tested figures for the same variant.
    let today = get(url("/today?variant=a")).await;
    assert!(today["list"]["asOf"].is_string());
    assert_eq!(today["tested"]["runId"], id.as_str());
    assert_eq!(http.get(url("/today?variant=z")).header("x-who", "owner").send().await.unwrap().status(), reqwest::StatusCode::BAD_REQUEST);
    // Not running: no cancel; delete, then it is gone.
    assert_eq!(http.post(url(&format!("/runs/{id}/cancel"))).header("x-who", "owner").send().await.unwrap().status(), reqwest::StatusCode::CONFLICT);
    assert_eq!(http.delete(url(&format!("/runs/{id}"))).header("x-who", "owner").send().await.unwrap().status(), reqwest::StatusCode::NO_CONTENT);
    assert_eq!(http.get(url(&format!("/runs/{id}"))).header("x-who", "owner").send().await.unwrap().status(), reqwest::StatusCode::NOT_FOUND);
    assert_eq!(http.get(url("/runs/..%2Fsecrets")).header("x-who", "owner").send().await.unwrap().status(), reqwest::StatusCode::NOT_FOUND);
}

#[test]
fn one_run_at_a_time_a_cancel_and_a_restart_mid_run() {
    let dir = temp_dir("one");
    let _gone = Gone(dir.clone());
    write_market(&dir, &small());
    let lab = lab_on(&dir);
    let a = lab.start(RunConfig::default()).unwrap();
    let busy = lab.start(RunConfig::default()).unwrap_err();
    assert_eq!(busy.0, StatusCode::CONFLICT);
    assert!(lab.cancel(&a));
    assert!(lab.delete(&a).is_err() || !lab.running(), "a running run cannot be deleted");
    for _ in 0..400 {
        if !lab.running() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!lab.running());
    assert_eq!(lab.get(&a).unwrap()["status"], "cancelled");
    // A file left "running" by a stop is failed when the server opens again.
    let mut f = lab.load(&a).unwrap();
    f.meta.status = "running".into();
    lab.save(&f);
    let again = lab_on(&dir);
    let v = again.get(&a).unwrap();
    assert_eq!(v["status"], "failed");
    assert!(v["error"].as_str().unwrap().contains("restarted"));
}

/// A data source that fails the way a bug would.
struct Boom;

impl DataSource for Boom {
    fn stocks(&self) -> Vec<StockInfo> {
        panic!("boom: a corrupt store file")
    }
    fn daily(&self, _: &str) -> Vec<DayBar> {
        Vec::new()
    }
    fn index_daily(&self) -> Vec<DayBar> {
        Vec::new()
    }
    fn intraday(&self, _: &str, _: Day, _: Day) -> Vec<Candle> {
        Vec::new()
    }
    fn index_intraday(&self, _: Day, _: Day) -> Vec<Candle> {
        Vec::new()
    }
    fn quarters(&self, _: &str) -> Option<Vec<Quarter>> {
        None
    }
    fn intraday_span(&self, _: &str) -> Option<(Day, Day)> {
        None
    }
}

#[test]
fn a_run_that_panics_fails_and_frees_the_lab() {
    let dir = temp_dir("boom");
    let _gone = Gone(dir.clone());
    let source: Sources = Arc::new(|| Arc::new(Boom) as Arc<dyn DataSource>);
    let defaults: Defaults = Arc::new(RunConfig::default);
    let lab = EdgeLab::open(&dir, source, defaults).unpaused();
    let a = lab.start(RunConfig::default()).unwrap();
    for _ in 0..400 {
        if !lab.running() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!lab.running(), "the job is given back");
    let v = lab.get(&a).unwrap();
    assert_eq!(v["status"], "failed");
    assert!(v["error"].as_str().unwrap().contains("boom"), "{v}");
    // And the next run may start.
    let b = lab.start(RunConfig::default()).unwrap();
    assert_ne!(a, b);
    for _ in 0..400 {
        if !lab.running() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // The list reads metas alone, newest first.
    let ids: Vec<String> = lab.list().into_iter().map(|m| m.id).collect();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&a) && ids.contains(&b));
}

#[cfg(target_os = "linux")]
#[test]
fn the_run_thread_yields_to_everything_else() {
    let nice = std::thread::spawn(|| {
        assert!(lower_priority());
        // SAFETY: reads the calling thread's own priority.
        unsafe {
            *libc::__errno_location() = 0;
            libc::getpriority(libc::PRIO_PROCESS, libc::syscall(libc::SYS_gettid) as libc::id_t)
        }
    })
    .join()
    .unwrap();
    assert_eq!(nice, 19);
    // Only that thread: this one is as it was.
    let mine = unsafe { libc::getpriority(libc::PRIO_PROCESS, libc::syscall(libc::SYS_gettid) as libc::id_t) };
    assert_ne!(mine, 19);
}

/// Writes a synthetic market and a finished comparison run's responses for
/// the page's screenshots: `EDGELAB_SNAPSHOT=/some/dir cargo test -p tradoor-server edgelab::tests::snapshot -- --ignored`.
#[test]
#[ignore]
fn snapshot() {
    let out = PathBuf::from(std::env::var("EDGELAB_SNAPSHOT").expect("EDGELAB_SNAPSHOT"));
    std::fs::create_dir_all(&out).unwrap();
    let m = generate(Spec { stocks: 36, days: 420, intraday_days: 330, ..Spec::default() });
    let cfg = RunConfig { carry: false, ..RunConfig::default() };
    let r = tradoor_edgelab::run(&m, &cfg, &std::sync::atomic::AtomicBool::new(false), &|_| {}).unwrap();
    let file = RunFile { meta: meta_of("20261216-231500-a1b2c3", "done", now_ms(), &cfg, Some(&r), None), config: cfg.clone(), result: Some(r) };
    std::fs::write(out.join("run.json"), serde_json::to_string(&file).unwrap()).unwrap();
    std::fs::write(out.join("runs.json"), serde_json::to_string(&json!({ "runs": [file.meta] })).unwrap()).unwrap();
    let mut setups = tradoor_edgelab::setup::catalogue();
    setups["defaults"] = serde_json::to_value(&cfg).unwrap();
    std::fs::write(out.join("setups.json"), setups.to_string()).unwrap();
    std::fs::write(out.join("coverage.json"), coverage(&m, &cfg).to_string()).unwrap();
    let v = tradoor_edgelab::growth_variants(25.0).remove(0);
    let list = tradoor_edgelab::today(&m, &RunConfig { near_pdh_pct: 3.0, ..cfg.clone() }, &v);
    let found = file.result.as_ref().unwrap().variants[0].clone();
    let tested = json!({ "runId": file.meta.id, "finishedAt": file.meta.finished_at, "from": found.from, "to": found.to, "summary": found.summary, "outSample": found.out_sample, "verdict": found.verdict });
    std::fs::write(out.join("today.json"), json!({ "list": list, "tested": tested }).to_string()).unwrap();
    // A shortlist run: the matrix, one pair's file, today's passing pairs.
    let mut screens = tradoor_edgelab::config::default_screens();
    screens.push("universe".into());
    let sl = RunConfig { mode: Mode::Shortlists, bootstrap: 1000, shortlist: tradoor_edgelab::config::ShortlistConfig { screens, min_trades: 30, ..Default::default() }, ..cfg.clone() };
    let mut r = tradoor_edgelab::run(&m, &sl, &std::sync::atomic::AtomicBool::new(false), &|_| {}).unwrap();
    let pairs = std::mem::take(&mut r.variants);
    let best = pairs.iter().filter(|p| p.summary.trades >= 30).max_by(|a, b| a.summary.expectancy_r.total_cmp(&b.summary.expectancy_r)).cloned().unwrap_or_else(|| pairs[0].clone());
    let f = RunFile { meta: meta_of("20261217-061500-b2c3d4", "done", now_ms(), &sl, Some(&r), None), config: sl.clone(), result: Some(r) };
    std::fs::write(out.join("sl-run.json"), serde_json::to_string(&f).unwrap()).unwrap();
    std::fs::write(out.join("pair.json"), serde_json::to_string(&best).unwrap()).unwrap();
    std::fs::write(out.join("today-pairs.json"), today_pairs_of(&f, &m, &cfg).to_string()).unwrap();
    // A momentum run on a longer daily history.
    let long = generate(Spec { stocks: 120, days: 1500, intraday_days: 0, seed: 7, ..Spec::default() });
    let mc = RunConfig { mode: Mode::Momentum, momentum: tradoor_edgelab::config::MomentumConfig { universe: 80, top_n: 15, ..Default::default() }, ..cfg.clone() };
    let r = tradoor_edgelab::run(&long, &mc, &std::sync::atomic::AtomicBool::new(false), &|_| {}).unwrap();
    let mf = RunFile { meta: meta_of("20261217-071500-c3d4e5", "done", now_ms(), &mc, Some(&r), None), config: mc, result: Some(r) };
    std::fs::write(out.join("mom-run.json"), serde_json::to_string(&mf).unwrap()).unwrap();
    std::fs::write(out.join("runs.json"), serde_json::to_string(&json!({ "runs": [f.meta, mf.meta, file.meta] })).unwrap()).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn shortlist_and_momentum_runs_through_the_api() {
    let dir = temp_dir("modes");
    let _gone = Gone(dir.clone());
    write_market(&dir, &generate(Spec { stocks: 16, days: 330, intraday_days: 90, ..Spec::default() }));
    let lab = lab_on(&dir);
    let app: axum::Router = axum::Router::new().nest("/api/edgelab", router(EdgeLabApi { lab: lab.clone(), auth: auth() }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = reqwest::Client::new();
    let url = |p: &str| format!("http://{addr}/api/edgelab{p}");
    for p in ["/runs/x/pairs/gainers~pdh.rb", "/today/pairs"] {
        assert_eq!(http.get(url(p)).send().await.unwrap().status(), reqwest::StatusCode::UNAUTHORIZED, "{p}");
        assert_eq!(http.get(url(p)).header("x-who", "other").send().await.unwrap().status(), reqwest::StatusCode::FORBIDDEN, "{p}");
    }
    let get = |p: String| {
        let http = http.clone();
        async move { http.get(p).header("x-who", "owner").send().await.unwrap().text().await.unwrap().parse::<Value>().unwrap() }
    };
    let setups = get(url("/setups")).await;
    assert!(setups["screens"].as_array().unwrap().iter().any(|s| s["id"] == "trend-template" && s["default"] == true));
    assert!(setups["screens"].as_array().unwrap().iter().any(|s| s["id"] == "losers" && s["default"] == false && s["bearish"] == true));
    assert!(setups["screens"].as_array().unwrap().iter().any(|s| s["id"] == "quality" && s["untestable"].is_string()));
    // The four presets, and three stress tests of the paper's ORB (offered, not run by default).
    assert_eq!(setups["models"].as_array().unwrap().len(), 7);
    assert_eq!(setups["models"].as_array().unwrap().iter().filter(|m| m.get("stress").is_some()).map(|m| m["id"].as_str().unwrap()).collect::<Vec<_>>(), ["orb5sf", "orb5x2", "orb5sfx2"]);
    assert!(setups["defaults"]["shortlist"]["models"].as_array().unwrap().iter().all(|m| m.get("stress").is_none()));
    assert!(setups["models"].as_array().unwrap().iter().any(|m| m["id"] == "orb5low" && m["model"]["stop"]["kind"] == "orLow"));
    let wait = |id: String| {
        let get = get.clone();
        let url = url.clone();
        async move {
            for _ in 0..1200 {
                let v = get(url(&format!("/runs/{id}"))).await;
                if v["status"] != "running" {
                    return v;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Value::Null
        }
    };
    // An untestable screen is refused with the reason.
    let res = http.post(url("/runs")).header("x-who", "owner").body(r#"{"mode": "shortlists", "shortlist": {"screens": ["quality"]}}"#).send().await.unwrap();
    assert_eq!(res.status(), reqwest::StatusCode::BAD_REQUEST);
    assert!(res.text().await.unwrap().contains("cannot be tested"));
    // The run's stress (2× slippage) and a column's own (stop first): both kept with the run and named on the columns.
    let body = json!({ "mode": "shortlists", "bootstrap": 200, "stress": { "fill": "default", "slippageMult": 2 }, "shortlist": { "screens": ["gainers", "inside-day"], "minTrades": 10, "models": [
        { "id": "pdh", "label": "S1", "model": { "kind": "pdh" }, "exits": [{ "kind": "rulebook" }, { "kind": "holdClose" }], "stress": { "fill": "stopFirst", "slippageMult": 1 } },
        { "id": "dip", "label": "Dip", "model": tradoor_edgelab::config::DIP_DEFAULT },
    ] } });
    let res = http.post(url("/runs")).header("x-who", "owner").body(body.to_string()).send().await.unwrap();
    assert_eq!(res.status(), reqwest::StatusCode::ACCEPTED);
    let id = res.text().await.unwrap().parse::<Value>().unwrap()["id"].as_str().unwrap().to_string();
    let done = wait(id.clone()).await;
    assert_eq!(done["status"], "done", "{}", done["error"]);
    assert_eq!(done["mode"], "shortlists");
    assert_eq!(done["pairs"], 6);
    let mx = &done["result"]["matrix"];
    assert_eq!((mx["rows"].as_array().unwrap().len(), mx["cols"].as_array().unwrap().len(), mx["cells"].as_array().unwrap().len()), (2, 3, 6));
    assert_eq!(done["result"]["variants"].as_array().unwrap().len(), 0, "the pairs live in their own files");
    assert_eq!(done["config"]["stress"], json!({ "fill": "default", "slippageMult": 2.0 }));
    assert_eq!(mx["cols"].as_array().unwrap().iter().map(|c| c["stress"].clone()).collect::<Vec<_>>(), [json!("stop first · 2× slippage"), json!("stop first · 2× slippage"), json!("2× slippage")]);
    assert!(done["result"]["notes"].as_array().unwrap().iter().any(|n| n.as_str().unwrap().contains("2× the 0.05% set")));
    // A pair's full result, the same verdict as its cell.
    let cell = &mx["cells"][0];
    let pair = get(url(&format!("/runs/{id}/pairs/{}", cell["pair"].as_str().unwrap()))).await;
    assert_eq!(pair["id"], cell["pair"]);
    assert_eq!(pair["verdict"], cell["verdict"]);
    assert!(pair["trades"].is_array());
    assert_eq!(http.get(url(&format!("/runs/{id}/pairs/..%2F..%2Fx"))).header("x-who", "owner").send().await.unwrap().status(), reqwest::StatusCode::NOT_FOUND);
    // Today: the newest shortlist run and its passing pairs (none need pass on synthetic data).
    let today = get(url("/today/pairs")).await;
    assert_eq!(today["run"]["id"], id.as_str());
    assert!(today["pairs"].is_array());
    // Momentum: two scores with and without the regime filter, NIFTY as the benchmark.
    let res = http.post(url("/runs")).header("x-who", "owner").body(r#"{"mode": "momentum", "momentum": {"universe": 20, "topN": 5}}"#).send().await.unwrap();
    assert_eq!(res.status(), reqwest::StatusCode::ACCEPTED);
    let mid = res.text().await.unwrap().parse::<Value>().unwrap()["id"].as_str().unwrap().to_string();
    let done = wait(mid.clone()).await;
    assert_eq!(done["status"], "done", "{}", done["error"]);
    let mo = &done["result"]["momentum"];
    assert_eq!(mo["portfolios"].as_array().unwrap().len(), 4);
    assert_eq!(mo["benchmarks"][0]["id"], "nifty50");
    // Deleting a shortlist run takes its pairs with it.
    assert!(dir.join(format!("edgelab/runs/{id}.pairs")).is_dir());
    assert_eq!(http.delete(url(&format!("/runs/{id}"))).header("x-who", "owner").send().await.unwrap().status(), reqwest::StatusCode::NO_CONTENT);
    assert!(!dir.join(format!("edgelab/runs/{id}.pairs")).exists());
}

/// A run that tested the strongest names: its report is in the file, and a passing "strongest" pair's names for
/// the next session are the strongest of its screen's list at the latest close.
#[test]
fn a_strongest_pair_s_names_today_are_the_strongest_of_its_list() {
    use tradoor_edgelab::config::{ExitVariant, Model, ModelSpec, ShortlistConfig, Stress};
    let m = generate(Spec { stocks: 40, days: 400, intraday_days: 280, phases: Some(tradoor_edgelab::synth::Phases::Pay), ..Spec::default() });
    let models = vec![ModelSpec { id: "pdh".into(), label: "S1".into(), model: Model::Pdh, exits: vec![ExitVariant::HoldClose], stress: Stress::default() }];
    let shortlist = ShortlistConfig { screens: vec!["universe".into()], models, min_trades: 20, strongest: Some(9), ..Default::default() };
    let cfg = RunConfig { mode: Mode::Shortlists, bootstrap: 200, shortlist, ..RunConfig::default() };
    let r = tradoor_edgelab::run(&m, &cfg, &std::sync::atomic::AtomicBool::new(false), &|_| {}).unwrap();
    assert!(r.variants.iter().all(|v| pair_file(&v.id).is_some()));
    let f = RunFile { meta: meta_of("20261217-061500-b2c3d4", "done", now_ms(), &cfg, Some(&r), None), config: cfg.clone(), result: Some(r) };
    let v = serde_json::to_value(&f).unwrap();
    assert_eq!((v["config"]["shortlist"]["strongest"].clone(), v["result"]["matrix"]["strength"]["keep"].clone()), (json!(9), json!(9)));
    assert_eq!((v["result"]["matrix"]["rows"][1]["part"].clone(), v["result"]["matrix"]["rows"][1]["screen"].clone()), (json!("strongest"), json!("universe")));
    let today = today_pairs_of(&f, &m, &RunConfig::default());
    let names = |id: &str| today["pairs"].as_array().unwrap().iter().find(|p| p["pair"] == id).map(|p| p["names"].as_array().unwrap().len());
    assert_eq!((names("universe-top9~pdh.close"), names("universe~pdh.close")), (Some(9), Some(40)), "{today}");
}
