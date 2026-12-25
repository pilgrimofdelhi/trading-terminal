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
    let defaults: Defaults = Arc::new(|| RunConfig::default());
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
    write_market(&dir, &generate(Spec { stocks: 10, days: 330, intraday_days: 90, ..Spec::default() }));
    let lab = lab_on(&dir);
    let app: axum::Router = axum::Router::new().nest("/api/edgelab", router(EdgeLabApi { lab: lab.clone(), auth: auth() }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = reqwest::Client::new();
    let url = |p: &str| format!("http://{addr}/api/edgelab{p}");
    for p in ["/setups", "/coverage", "/runs", "/runs/x"] {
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
    assert_eq!((setups["defaults"]["settings"]["riskPct"].clone(), setups["defaults"]["momentum"]["topN"].clone()), (json!(0.5), json!(25)));
    let cov = get(url("/coverage")).await;
    assert_eq!((cov["stocks"].clone(), cov["intraday"]["stocks"].clone()), (json!(10), json!(10)));
    assert_eq!(cov["financials"]["stocks"], 9, "every 8th synthetic company has no results");
    let start = |body: &'static str| {
        let (http, to) = (http.clone(), url("/runs"));
        async move {
            let r = http.post(to).header("x-who", "owner").body(body).send().await.unwrap();
            (r.status(), r.text().await.unwrap())
        }
    };
    // A test that was, none named, and a bad config: each says so.
    for (body, why) in [(r#"{"mode": "shortlists"}"#, "no longer offered"), (r#"{"mode": "universe"}"#, "no longer offered"), (r#"{"mode": "plans"}"#, "no longer offered"), (r#"{"mode": "exitPlan"}"#, "no longer offered"), ("{}", "say which test"), (r#"{"mode": "momentum", "momentum": {"topN": 400}}"#, "momentum")] {
        let (status, said) = start(body).await;
        assert_eq!(status, reqwest::StatusCode::BAD_REQUEST, "{body}");
        assert!(said.contains(why), "{body}: {said}");
    }
    assert!(!dir.join("edgelab/runs").exists());
    // A run, with the settings merged field by field.
    let (status, said) = start(r#"{"mode": "momentum", "momentum": {"universe": 40, "topN": 8, "months": 1}, "settings": {"riskPct": 0.4}}"#).await;
    assert_eq!(status, reqwest::StatusCode::ACCEPTED, "{said}");
    let id = said.parse::<Value>().unwrap()["id"].as_str().unwrap().to_string();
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
    // Two scores with and without the regime filter, NIFTY as the benchmark.
    let mo = &done["result"]["momentum"];
    assert_eq!((mo["portfolios"].as_array().map(Vec::len), mo["benchmarks"][0]["id"].as_str(), done["variants"].as_array().map(Vec::len)), (Some(4), Some("nifty50"), Some(4)));
    assert_eq!(done["variants"][0]["aYear"], mo["portfolios"][0]["metrics"]["cagrPct"]);
    let list = get(url("/runs")).await;
    assert_eq!(list["runs"][0]["id"], id.as_str());
    assert!(list["runs"][0].get("result").is_none(), "the list leaves results out");
    // Private files.
    assert_eq!(std::fs::metadata(dir.join("edgelab")).unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(std::fs::metadata(dir.join(format!("edgelab/runs/{id}.json"))).unwrap().permissions().mode() & 0o777, 0o600);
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
    write_market(&dir, &generate(Spec { stocks: 40, days: 700, intraday_days: 5, ..Spec::default() }));
    let lab = lab_on(&dir);
    let cfg = RunConfig { mode: Mode::EntryPlan, ..RunConfig::default() };
    let a = lab.start(cfg.clone()).unwrap();
    let busy = lab.start(cfg).unwrap_err();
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
        Vec::new()
    }
    fn daily(&self, _: &str) -> Vec<DayBar> {
        Vec::new()
    }
    fn index_daily(&self) -> Vec<DayBar> {
        panic!("boom: a corrupt store file")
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

/// Writes a momentum run's and the coverage's responses for the page's screenshots:
/// `EDGELAB_SNAPSHOT=/some/dir cargo test -p tradoor-server edgelab::tests::snapshot -- --ignored`.
#[test]
#[ignore]
fn snapshot() {
    let out = PathBuf::from(std::env::var("EDGELAB_SNAPSHOT").expect("EDGELAB_SNAPSHOT"));
    std::fs::create_dir_all(&out).unwrap();
    let m = generate(Spec { stocks: 36, days: 420, intraday_days: 330, ..Spec::default() });
    let cfg = RunConfig::default();
    std::fs::write(out.join("setups.json"), json!({ "defaults": cfg }).to_string()).unwrap();
    std::fs::write(out.join("coverage.json"), coverage(&m, &cfg).to_string()).unwrap();
    // A longer daily history.
    let long = generate(Spec { stocks: 120, days: 1500, intraday_days: 0, seed: 7, ..Spec::default() });
    let mc = RunConfig { mode: Mode::Momentum, momentum: tradoor_edgelab::config::MomentumConfig { universe: 80, top_n: 15, ..Default::default() }, ..cfg };
    let r = tradoor_edgelab::run(&long, &mc, &std::sync::atomic::AtomicBool::new(false), &|_| {}).unwrap();
    let f = RunFile { meta: meta_of("20261217-071500-c3d4e5", "done", now_ms(), &mc, Some(&r), None), config: mc, result: Some(r) };
    std::fs::write(out.join("mom-run.json"), serde_json::to_string(&f).unwrap()).unwrap();
}

/// Runs of tests taken out since: left on the disk, not listed, not counted, in nobody's way; and one of a test that stayed,
/// as an older Stonky wrote it, is read.
#[test]
fn old_runs_are_left_alone_and_those_of_a_kept_test_are_read() {
    let dir = temp_dir("old");
    let _gone = Gone(dir.clone());
    let lab = lab_on(&dir);
    let runs = dir.join("edgelab/runs");
    std::fs::create_dir_all(runs.join("20261201-100000-aaaaaa.pairs")).unwrap();
    std::fs::write(runs.join("20261201-100000-aaaaaa.pairs/vcp~pdh.rb.json"), "{}").unwrap();
    let old = |id: &str, mode: Option<&str>, status: &str| {
        let mut v = json!({ "id": id, "status": status, "createdAt": 1, "finishedAt": 2, "from": null, "to": null, "carry": false, "variants": [{ "id": "a", "label": "S1", "trades": 3, "expectancyR": 0.1, "verdict": "edge" }], "error": null, "config": { "variants": [], "bootstrap": 2000 }, "result": { "setup": "x", "variants": [] } });
        if let Some(m) = mode {
            v["mode"] = json!(m);
            v["config"]["mode"] = json!(m);
        }
        std::fs::write(runs.join(format!("{id}.json")), v.to_string()).unwrap();
    };
    old("20261201-100000-aaaaaa", Some("shortlists"), "done");
    old("20261201-100001-aaaaaa", None, "running");
    old("20261201-100002-aaaaaa", Some("plans"), "done");
    old("20261201-100003-aaaaaa", Some("exitPlan"), "failed");
    std::fs::write(runs.join("20261201-100004-aaaaaa.json"), "{half").unwrap();
    // The page's own mock of my entry and exit, with what such a file had besides.
    let mut kept: Value = serde_json::from_str(include_str!("../../../../web/scripts/mock-my-entry.json")).unwrap();
    kept["carry"] = json!(false);
    for v in kept["variants"].as_array_mut().unwrap() {
        let was = v.as_object_mut().unwrap().remove("aYear").unwrap();
        (v["expectancyR"], v["verdict"]) = (was, json!(""));
    }
    kept["result"]["variants"] = json!([]);
    kept["result"]["data"]["noIntraday"] = json!(0);
    kept["config"]["variants"] = json!([{ "id": "a", "label": "S1", "filters": [] }]);
    kept["config"]["plans"]["riskPct"] = json!(1.0);
    std::fs::write(runs.join(format!("{}.json", kept["id"].as_str().unwrap())), kept.to_string()).unwrap();
    let lab = {
        drop(lab);
        lab_on(&dir)
    };
    assert_eq!(lab.list().into_iter().map(|m| (m.id, m.mode, m.variants.len())).collect::<Vec<_>>(), [(kept["id"].as_str().unwrap().to_string(), Mode::EntryPlan, 2)]);
    assert!(lab.get("20261201-100002-aaaaaa").is_none());
    // Tracking works its time out from it.
    assert!(lab.track_need().studied.is_some());
    // Many more runs: the kept ones are pruned to their number, the old ones stay.
    let one = lab.load(kept["id"].as_str().unwrap()).unwrap();
    for k in 0..KEEP + 5 {
        let mut f = one.clone();
        (f.meta.id, f.meta.created_at) = (format!("20261202-1000{k:02}-bbbbbb"), 10 + k as i64);
        lab.save(&f);
    }
    lab.prune();
    assert_eq!(lab.list().len(), KEEP);
    assert_eq!(std::fs::read_dir(&runs).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().starts_with("20261201")).count(), 6);
}

/// A market as the server really holds it, not as a test would like it: NSE's own daily files (raw prices, splits by
/// their previous close, a rename, funds, new listings, companies that left, halts) read by the Bhavcopy.
fn real_shaped(dir: &Path, stocks: usize, days: usize) -> Arc<EdgeLab> {
    use crate::bhavcopy::{Bhavcopy, Exch};
    const MONTHS: [&str; 12] = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];
    let first = tradoor_core::time::days_from_civil(2018, 1, 1);
    let dates: Vec<i64> = (first..).filter(|d| (d + 3).rem_euclid(7) < 5).take(days).collect();
    let mut s = 0x1234_5678_9abc_def1u64;
    let mut unit = move || {
        s ^= s >> 12;
        s ^= s << 25;
        s ^= s >> 27;
        (s.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    };
    let common: Vec<f64> = (0..dates.len()).map(|_| 0.0005 + (unit() - 0.5) * 0.02).collect();
    let series = DataDir::new(dir.join("series"));
    let paise = |v: f64| ((v * 100.0).round() / 100.0).max(0.05);
    let mut files: Vec<String> = dates.iter().map(|_| "SYMBOL,SERIES,OPEN,HIGH,LOW,CLOSE,LAST,PREVCLOSE,TOTTRDQTY,TOTTRDVAL,TIMESTAMP,TOTALTRADES,ISIN,\n".to_string()).collect();
    // NIFTY; one day of it with no open.
    let mut px = 2_000.0;
    let nifty: Vec<(i64, [f64; 4], f64)> = dates.iter().zip(&common).enumerate().map(|(i, (d, r))| {
        let open = px;
        px *= 1.0 + r;
        (d * DAY, [if i == 30 { 0.0 } else { open }, open.max(px), open.min(px), px], 0.0)
    }).collect();
    series.merge_write(&MarketRef::new(Venue::Index, NIFTY).unwrap(), Interval::D1, &crate::bhavcopy::ticks_of(&nifty).unwrap(), now_ms()).unwrap();
    for k in 0..stocks {
        let kind = k % 20;
        // Listed later, or gone early (one in ten each).
        let from = if kind < 2 { (unit() * days as f64 * 0.6) as usize } else { 0 };
        let to = if kind == 2 || kind == 3 { (days as f64 * (0.4 + 0.5 * unit())) as usize } else { dates.len() };
        let split = (kind == 4).then(|| (days as f64 * (0.3 + 0.6 * unit())) as usize);
        let traded = 10f64.powf(6.5 + unit() * 3.5);
        let (mut px, mut up, mut rest) = (50.0 + unit() * 900.0, unit() > 0.5, (unit() * 300.0) as usize);
        for i in from..to {
            if rest == 0 {
                (up, rest) = (!up, 100 + (unit() * 300.0) as usize);
            }
            rest -= 1;
            let mut prev = paise(px);
            if split == Some(i) {
                px /= 5.0;
                prev = paise(px);
            }
            // Split in ten and nobody told: the previous close in the file is the old one.
            if kind == 8 && k % 160 == 8 && i == days * 3 / 4 {
                px /= 10.0;
            }
            let open = px * (1.0 + (unit() - 0.5) * 0.01);
            px = (px * (1.0 + common[i] + if up { 0.0012 } else { -0.0012 } + (unit() - 0.5) * 0.05)).max(1.0);
            // Away for two months.
            if kind == 5 && (days / 2..days / 2 + 40).contains(&i) {
                continue;
            }
            let (open, close) = (paise(open), paise(px));
            let locked = unit() < 0.004;
            let (open, high, low) = if locked { (close, close, close) } else { (open, paise(open.max(close) * 1.01), paise(open.min(close) * 0.99)) };
            let volume = (traded / close * (0.5 + unit())).round();
            let (y, m, d) = tradoor_core::time::civil_from_days(dates[i]);
            let isin = if kind == 6 { format!("INF{k:06}1011") } else { format!("INE{k:06}1011") };
            let name = if kind == 7 && i < days / 2 { format!("OLD{k}") } else { format!("CO{k}") };
            use std::fmt::Write;
            let _ = writeln!(files[i], "{name},EQ,{open},{high},{low},{close},{close},{prev},{volume},{},{d:02}-{}-{y},100,{isin},", close * volume, MONTHS[m as usize - 1]);
        }
    }
    let nse = Arc::new(Bhavcopy::open(dir, Exch::Nse, "2018-01-01").unwrap());
    for (d, text) in dates.iter().zip(&files) {
        crate::bhavcopy::tests::put_day(&nse, *d, text);
    }
    crate::bhavcopy::tests::build(&nse);
    let (a, b) = (nse.clone(), nse.clone());
    let companies = Arc::new(Companies {
        listed: Box::new(move || a.symbols().into_iter().filter(|s| s.2.starts_with("INE")).map(|s| s.0).collect()),
        gone: Box::new(move |cancel| b.gone(cancel).into_iter().map(|(t, b)| (t, b.into_iter().map(|b| DayBar { day: b.day, open: b.open, high: b.high, low: b.low, close: b.close, volume: b.volume }).collect())).collect()),
    });
    let (intraday, data) = (Intraday::open(dir), dir.to_path_buf());
    let source: Sources = Arc::new(move || {
        let listing: Listing = Arc::new(HashMap::new);
        Arc::new(ServerSource::new(&data, intraday.clone(), &listing, Arc::new(|_: &str| Daily::default())).with_companies(companies.clone())) as Arc<dyn DataSource>
    });
    EdgeLab::open(dir, source, Arc::new(RunConfig::default)).unpaused()
}

fn finished(lab: &Arc<EdgeLab>, id: &str) -> Value {
    for _ in 0..60_000 {
        let v = lab.get(id).unwrap();
        // Its progress goes a moment after it is saved as done.
        if v["status"] != "running" && v.get("progress").is_none() {
            return v;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("still running")
}

/// Every key in a JSON value by its path, a list's items as one.
fn keys(v: &Value, at: String, out: &mut std::collections::BTreeSet<String>) {
    match v {
        Value::Object(m) => m.iter().for_each(|(k, v)| {
            let at = format!("{at}.{k}");
            out.insert(at.clone());
            keys(v, at, out);
        }),
        Value::Array(l) => l.iter().for_each(|v| keys(v, format!("{at}[]"), out)),
        _ => {}
    }
}

fn same_keys(ours: &Value, mock: &str) {
    let [a, b] = [ours, &serde_json::from_str(mock).unwrap()].map(|v| {
        let mut out = std::collections::BTreeSet::new();
        keys(v, String::new(), &mut out);
        out
    });
    // A small market may have no torn price among its trades: what one looks like is checked against its shape.
    let torn = |k: &&String| k.contains(".torn[].");
    assert_eq!(a.symmetric_difference(&b).filter(|k| !torn(k)).collect::<Vec<_>>(), Vec::<&String>::new());
    let shape = serde_json::to_value(tradoor_edgelab::plans::mine::Torn::default()).unwrap();
    let theirs: Vec<&str> = b.iter().filter(torn).filter_map(|k| k.split(".torn[].").nth(1)).collect();
    assert!(theirs.is_empty() || theirs == shape.as_object().unwrap().keys().map(String::as_str).collect::<Vec<_>>(), "{theirs:?}");
}

#[test]
fn the_studies_on_the_files_as_the_server_keeps_them() {
    let dir = temp_dir("plans");
    let _gone = Gone(dir.clone());
    let lab = real_shaped(&dir, 100, 1_000);
    let cfg = RunConfig { mode: Mode::EntryPlan, ..RunConfig::default() };
    let both = lab.start(cfg.clone()).unwrap();
    let v = finished(&lab, &both);
    assert_eq!(v["status"], "done", "{}", v["error"]);
    let p = &v["result"]["entryPlan"];
    // One in twenty is a fund; two in twenty have left, and are read with the rest.
    assert_eq!((p["rows"].as_array().map(Vec::len), p["accounts"].as_array().map(Vec::len), p["stocks"].as_u64(), p["gone"].as_u64()), (Some(70), Some(28), Some(95), Some(10)));
    assert_eq!((p["from"].as_str(), p["sessions"].as_u64()), (Some("2018-01-01"), Some(1_000)));
    assert!(p["setups"].as_array().unwrap().iter().map(|s| s["signals"].as_u64().unwrap()).sum::<u64>() > 0, "{}", p["setups"]);
    assert_eq!(v["variants"].as_array().map(Vec::len), Some(2));
    same_keys(&v, include_str!("../../../../web/scripts/mock-my-entry.json"));
    // The same days again: the answer there is. Buying in parts is one of its own.
    assert_eq!(lab.start(cfg.clone()).unwrap(), both);
    let parts = lab.start(RunConfig { mode: Mode::Parts, ..RunConfig::default() }).unwrap();
    let v = finished(&lab, &parts);
    assert_eq!(v["status"], "done", "{}", v["error"]);
    let p = &v["result"]["parts"];
    assert_eq!((p["rows"].as_array().map(Vec::len), p["accounts"].as_array().map(Vec::len), p["stocks"].as_u64()), (Some(10), Some(10), Some(95)));
    assert_eq!((v["variants"].as_array().map(Vec::len), lab.start(RunConfig { mode: Mode::Parts, ..RunConfig::default() }).unwrap()), (Some(3), parts));
    same_keys(&v, include_str!("../../../../web/scripts/mock-parts.json"));
    // Another account: worked out anew.
    let mut other = cfg;
    other.plans.capital = 2_000_000.0;
    let again = lab.start(other).unwrap();
    assert_ne!(again, both);
    assert!(lab.cancel(&again));
    assert_eq!(finished(&lab, &again)["status"], "cancelled");
}

/// How long the whole market takes from its files, and its answer for the page: `PARTS_JSON=/some/file cargo test --release
/// -p tradoor-server time_the_studies -- --ignored --nocapture`.
#[test]
#[ignore]
fn time_the_studies() {
    let dir = temp_dir("plans-time");
    let _gone = Gone(dir.clone());
    let lab = real_shaped(&dir, 2_300, 2_000);
    let started = std::time::Instant::now();
    (lab.source)().gone(&AtomicBool::new(false));
    let left = started.elapsed();
    for (mode, file) in [(Mode::Parts, "PARTS_JSON"), (Mode::EntryPlan, "ENTRY_PLAN_JSON"), (Mode::Momentum, "MOMENTUM_JSON")] {
        // The most memory from here on: making the market took its own.
        let _ = std::fs::write("/proc/self/clear_refs", "5");
        let started = std::time::Instant::now();
        let id = lab.start(RunConfig { mode, ..RunConfig::default() }).unwrap();
        let v = finished(&lab, &id);
        assert_eq!(v["status"], "done", "{}", v["error"]);
        let peak = std::fs::read_to_string("/proc/self/status").unwrap_or_default().lines().find(|l| l.starts_with("VmHWM")).unwrap_or_default().to_string();
        println!("{mode:?}, 2,300 stocks x 2,000 days: {:?}, reading those that left {left:?}; {peak}; {} bytes", started.elapsed(), v.to_string().len());
        if let Ok(path) = std::env::var(file) {
            std::fs::write(path, v.to_string()).unwrap();
        }
    }
}

mod tracking;
