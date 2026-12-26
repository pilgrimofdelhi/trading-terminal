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

pub(crate) fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("stonky-edgelab-{name}-{}-{}", std::process::id(), now_ms()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

pub(crate) struct Gone(pub PathBuf);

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

pub(crate) fn auth() -> Auth {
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
pub(crate) fn real_shaped(dir: &Path, stocks: usize, days: usize) -> Arc<EdgeLab> {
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
            // A day of 4% or more now and then, the market's way as a rule.
            if (k * 31 + i * 17) % 61 == 0 {
                px *= if (common[i] > 0.0) == (i % 5 > 0) { 1.045 } else { 0.955 };
            }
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
    pages(dir, stocks, *dates.last().unwrap());
    let traded = dates[dates.len().saturating_sub(260)..].to_vec();
    let delivery: Delivery = Arc::new(move || (0..stocks).map(|k| (format!("CO{k}"), traded.iter().map(|d| (*d, 30.0 + ((d * 7 + k as i64 * 13) % 41) as f64, 1_000.0)).collect())).collect());
    let came: Came = Arc::new(meetings);
    let (a, b) = (nse.clone(), nse.clone());
    let companies = Arc::new(Companies {
        listed: Box::new(move || a.symbols().into_iter().filter(|s| s.2.starts_with("INE")).map(|s| s.0).collect()),
        gone: Box::new(move |cancel| b.gone(cancel).into_iter().map(|(t, b)| (t, b.into_iter().map(|b| DayBar { day: b.day, open: b.open, high: b.high, low: b.low, close: b.close, volume: b.volume }).collect())).collect()),
    });
    let (intraday, data) = (Intraday::open(dir), dir.to_path_buf());
    let source: Sources = Arc::new(move || {
        let listing: Listing = Arc::new(move || (0..stocks).map(|k| (format!("CO{k}_NS"), format!("CO{k}"))).collect());
        Arc::new(ServerSource::new(&data, intraday.clone(), &listing, Arc::new(|_: &str| Daily::default())).with_companies(companies.clone()).with_delivery(delivery.clone()).with_results(came.clone())) as Arc<dyn DataSource>
    });
    EdgeLab::open(dir, source, Arc::new(RunConfig::default)).unpaused()
}

/// Pages as screener.in's are kept: thirteen quarters and ten years to `last`, the last twelve months a column of the
/// years; one company in seven has none.
fn pages(dir: &Path, stocks: usize, last: i64) {
    use crate::results_days::{quarter_end_before, quarter_name};
    std::fs::create_dir_all(dir.join("financials")).unwrap();
    for k in (0..stocks).filter(|k| k % 7 != 6) {
        let back = |n: usize, by: usize| { let mut v = vec![]; let mut q = quarter_end_before(last - 50); while v.len() < n { if by == 1 || quarter_name(q).starts_with("Mar") { v.push(quarter_name(q)); } q = quarter_end_before(q); } v.reverse(); v };
        let line = |label: &str, n: usize, from: f64, step: f64| json!({ "label": label, "values": (0..n).map(|i| ((from * (1.0 + step * i as f64 + 0.15 * ((i * 5 + k * 3) as f64).sin())) * 10.0).round() / 10.0).collect::<Vec<_>>() });
        let (quarters, mut years) = (back(13, 1), back(10, 4));
        years.push("TTM".into());
        let step = (k % 9) as f64 / 100.0 - 0.01;
        let page = json!({ "ticker": format!("CO{k}"), "fetched_at": 0, "consolidated": true, "ratios": [], "tables": {
            "quarters": { "columns": quarters, "rows": [line("Sales", 13, 200.0, step), line("Net Profit", 13, 20.0, step * 1.5)] },
            "profit-loss": { "columns": years, "rows": [line("Sales", 11, 500.0, 0.1 + step), line("Net Profit", 11, 50.0, 0.1 + step)] },
        } });
        std::fs::write(dir.join("financials").join(format!("CO{k}.json")), page.to_string()).unwrap();
    }
}

/// Two companies in three told NSE of the meetings their results came out of.
fn meetings(ticker: &str) -> [Vec<crate::results_days::Candidate>; 2] {
    let k: i64 = ticker.trim_start_matches("CO").parse().unwrap_or(0);
    let mut q = crate::results_days::quarter_end_before(21_000);
    let mut out = Vec::new();
    while k % 3 != 0 && q > 17_000 {
        let day = q + 25 + (k + q) % 18;
        out.push(crate::results_days::Candidate { day, listed: Some(day - 7), text: "Financial Results".into() });
        q = crate::results_days::quarter_end_before(q);
    }
    [out, Vec::new()]
}

#[test]
fn the_winners_study_on_the_files_and_its_stories_the_owner_s_alone() {
    let dir = temp_dir("winners");
    let _gone = Gone(dir.clone());
    let lab = real_shaped(&dir, 120, 1_100);
    let cfg = RunConfig { mode: Mode::Winners, ..RunConfig::default() };
    let id = lab.start(cfg.clone()).unwrap();
    let v = finished(&lab, &id);
    assert_eq!(v["status"], "done", "{}", v["error"]);
    let w = &v["result"]["winners"];
    let cases = w["cases"].as_array().unwrap();
    assert!(cases.len() > 60 && w["score"]["winners"].as_u64() > Some(5) && w["withResults"][0].as_u64() > Some(30), "{}", w["score"]);
    assert_eq!((w["stocks"].as_u64(), w["gone"].as_u64(), v["variants"].as_array().map(Vec::len)), (Some(114), Some(12), Some(0)));
    assert_eq!(w["traits"].as_array().map(Vec::len), Some(31));
    for g in ["growth", "years", "price", "volume", "market"] {
        assert!(w["traits"].as_array().unwrap().iter().any(|t| t["group"] == g && t["known"][0].as_u64() > Some(0)), "{g}");
    }
    same_keys(&v, include_str!("../../../../web/scripts/mock-winners.json"));
    // The same days again: the answer there is.
    assert_eq!(lab.start(cfg).unwrap(), id);
    // A file of its own, a line a case, as private as the run.
    use std::os::unix::fs::PermissionsExt;
    let kept = dir.join(format!("edgelab/stories/{id}.jsonl"));
    assert_eq!((std::fs::metadata(&kept).unwrap().permissions().mode() & 0o777, std::fs::read_to_string(&kept).unwrap().lines().count()), (0o600, cases.len()));
    assert!(w.get("stories").is_none());
    let one: Value = serde_json::from_str(&lab.story(&id, 3).unwrap()).unwrap();
    assert_eq!((&one["symbol"], &one["days"][one["marks"][0].as_u64().unwrap() as usize]), (&cases[3]["symbol"], &cases[3]["start"]));
    // Results on their days, and those of a company with a page and meetings at real ones.
    let all: Vec<Value> = (0..cases.len()).map(|n| serde_json::from_str(&lab.story(&id, n).unwrap()).unwrap()).collect();
    let sources: std::collections::BTreeSet<&str> = all.iter().flat_map(|s| s["quarters"].as_array().unwrap()).map(|g| g["source"].as_str().unwrap()).collect();
    assert!(sources.contains("real") && sources.contains("lag"), "{sources:?}");
    // The page's mocks of them, by their places in its list.
    let mocks: serde_json::Map<String, Value> = serde_json::from_str(include_str!("../../../../web/scripts/mock-winner-stories.json")).unwrap();
    same_keys(&json!({ "s": all }), &json!({ "s": mocks.values().collect::<Vec<_>>() }).to_string());
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let app: axum::Router = axum::Router::new().nest("/api/edgelab", router(EdgeLabApi { lab: lab.clone(), auth: auth() }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let http = reqwest::Client::new();
        let get = |who: &'static str, p: String| http.get(format!("http://{addr}/api/edgelab/runs/{p}")).header("x-who", who).send();
        let story = format!("{id}/stories/3");
        assert_eq!([get("", story.clone()).await.unwrap().status(), get("other", story.clone()).await.unwrap().status()], [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN]);
        let r = get("owner", story).await.unwrap();
        assert!(r.status() == 200 && r.headers()["cache-control"].to_str().unwrap().starts_with("private"));
        assert_eq!(r.text().await.unwrap().parse::<Value>().unwrap(), one);
        for p in [format!("{id}/stories/{}", cases.len()), "..%2F..%2Fsecrets/stories/0".into(), "none/stories/0".into()] {
            assert_eq!(get("owner", p.clone()).await.unwrap().status(), StatusCode::NOT_FOUND, "{p}");
        }
    });
    assert!((lab.story(&id, 0).is_some(), lab.story(&id, cases.len() - 1).is_some(), lab.story(&id, cases.len())) == (true, true, None));
    // Only the newest studies' drawings are kept, their results all the same.
    let one = lab.load(&id).unwrap();
    for k in 0..KEEP_STORIES {
        let mut f = one.clone();
        (f.meta.id, f.meta.created_at) = (format!("20991202-1000{k:02}-bbbbbb"), one.meta.created_at - 1 - k as i64);
        lab.save(&f);
        lab.save_stories(&f.meta.id, &[]);
    }
    // One whose run is gone goes; what the study did not write stays.
    lab.save_stories("20991203-100000-cccccc", &[]);
    std::fs::write(dir.join("edgelab/stories/my notes.jsonl"), "").unwrap();
    lab.prune();
    assert!(std::fs::remove_file(dir.join("edgelab/stories/my notes.jsonl")).is_ok() && !dir.join("edgelab/stories/20991203-100000-cccccc.jsonl").exists());
    let drawn = std::fs::read_dir(dir.join("edgelab/stories")).unwrap().count();
    assert_eq!((drawn, lab.list().len(), kept.exists()), (KEEP_STORIES - 1, KEEP_STORIES + 1, true));
    // Gone with its run.
    assert!(lab.delete(&id).unwrap() && !kept.exists() && lab.story(&id, 3).is_none());
}

#[test]
fn figures_count_from_the_day_after_or_the_deadline() {
    use crate::results_days::Candidate;
    let d = |s: &str| tradoor_edgelab::data::parse_day(s).unwrap();
    // Volume by the day to February 2025: a spike on 9 August for June, one on 20 January for December.
    let volumes: Vec<(Day, f64)> = (d("2024-01-01")..d("2025-02-28")).filter(|x| (x + 3).rem_euclid(7) < 5).map(|x| (x, if x == d("2024-08-09") || x == d("2025-01-20") { 900.0 } else { 100.0 })).collect();
    let met = [Candidate { day: d("2024-11-08"), listed: Some(d("2024-11-01")), text: "Financial Results".into() }];
    let of = |upto: Day| results_known(&met, &[], &volumes.iter().copied().filter(|v| v.0 <= upto).collect::<Vec<_>>(), upto).into_iter().map(|r| (r.quarter, (r.day, r.known, r.estimated))).collect::<HashMap<_, _>>();
    let all = of(d("2025-02-27"));
    assert_eq!(all[&d("2024-09-30")], (d("2024-11-08"), d("2024-11-09"), false));
    assert_eq!(all[&d("2024-06-30")], (d("2024-08-09"), d("2024-08-15"), true));
    // Whatever day it is asked on, what is said to be known by then was so then.
    for x in (d("2024-06-01")..d("2025-02-27")).filter(|x| (x + 3).rem_euclid(7) < 5) {
        let then = of(x);
        let known = |l: &HashMap<Day, (Day, Day, bool)>| l.iter().filter(|(_, r)| r.1 <= x).map(|(q, r)| (*q, *r)).collect::<std::collections::BTreeMap<_, _>>();
        assert_eq!(known(&then), known(&all), "{}", day_str(x));
    }
    // Years: by the year's end, the last twelve months none.
    let c: crate::financials::Company = serde_json::from_value(json!({ "ticker": "X", "fetched_at": 0, "consolidated": true, "ratios": [], "tables": { "profit-loss": { "columns": ["Mar 2023", "Mar 2024", "TTM"], "rows": [{ "label": "Revenue", "values": [100.0, 120.0, 130.0] }, { "label": "Net Profit", "values": [10.0, null, 13.0] }] } } })).unwrap();
    assert_eq!(years_of(&c).unwrap().iter().map(|q| (day_str(q.end), q.sales, q.profit)).collect::<Vec<_>>(), [("2023-03-31".into(), Some(100.0), Some(10.0)), ("2024-03-31".into(), Some(120.0), None)]);
    assert_eq!(quarters_of(&c), None);
}

/// The study counts the market's breadth as the Breadth panel does, day by day.
#[test]
fn the_studys_breadth_is_the_breadth_panels() {
    use tradoor_edgelab::plans::{trade, winners::find};
    let m = generate(Spec { stocks: 40, days: 420, intraday_days: 0, ..Spec::default() });
    let market = trade::Calendar::new(&m.nifty);
    let mut tracker = crate::screens::Tracker::default();
    for d in &market.days {
        let rows: Vec<(usize, crate::screens::Bar)> = m.stocks.iter().enumerate().filter_map(|(k, s)| m.daily[&s.symbol].iter().find(|b| b.day == *d).map(|b| (k, crate::screens::Bar { day: b.day, open: b.open, high: b.high, low: b.low, close: b.close, volume: b.volume }))).collect();
        tracker.add_day(*d, &rows);
    }
    let tally = find::Tally::new(market.days.len(), std::iter::empty());
    for s in &m.stocks {
        find::scan(&trade::Path::new(&m.daily[&s.symbol], &market), &market, &[None, None], &tally);
    }
    let ours = find::Market::new(tally, &market);
    let part = |a: u32, of: u32| (of > 0).then(|| a as f64 / of as f64 * 100.0);
    assert_eq!(tracker.breadth.len(), market.days.len() - 1, "the first day has none before it");
    for b in &tracker.breadth {
        let i = market.at(b.day).unwrap();
        assert_eq!([ours.above[0][i], ours.above[1][i], ours.above[2][i]], [part(b.above20, b.of20), part(b.above50, b.of50), part(b.above200, b.of200)], "{}", day_str(b.day));
        assert_eq!([ours.up4[i], ours.down4[i], ours.highs[i], ours.lows[i]], [b.up4, b.down4, b.highs, b.lows], "{}", day_str(b.day));
    }
    assert!(tracker.breadth.iter().map(|b| b.up4 + b.highs).sum::<u32>() > 0 && tracker.breadth.last().unwrap().of200 > 0);
}

pub(crate) fn finished(lab: &Arc<EdgeLab>, id: &str) -> Value {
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
    // A small market may have no torn price among its trades, a short one no checklist: what one looks like is checked
    // against its shape.
    use tradoor_edgelab::plans::{mine::Torn, winners::{Check, Part}};
    let shapes = [("torn", serde_json::to_value(Torn::default())), ("checks", serde_json::to_value(Check::default())), ("byChecks", serde_json::to_value(Part::default()))].map(|(at, v)| (format!(".{at}[]."), v.unwrap()));
    let rare = |k: &&String| shapes.iter().any(|(at, _)| k.contains(at.as_str()));
    assert_eq!(a.symmetric_difference(&b).filter(|k| !rare(k)).collect::<Vec<_>>(), Vec::<&String>::new());
    for (at, shape) in &shapes {
        let mut want = std::collections::BTreeSet::new();
        keys(shape, String::new(), &mut want);
        let theirs: Vec<&str> = b.iter().filter_map(|k| k.split(at.as_str()).nth(1)).collect();
        assert!(theirs.is_empty() || theirs.iter().copied().eq(want.iter().map(|k| k.trim_start_matches('.'))), "{at} {theirs:?} {want:?}");
    }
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
    // Fewer for the page's own answer: `STUDY_STOCKS=260`.
    let stocks = std::env::var("STUDY_STOCKS").ok().and_then(|n| n.parse().ok()).unwrap_or(2_300);
    let lab = real_shaped(&dir, stocks, 2_000);
    let started = std::time::Instant::now();
    (lab.source)().gone(&AtomicBool::new(false));
    let left = started.elapsed();
    for (mode, file) in [(Mode::Parts, "PARTS_JSON"), (Mode::EntryPlan, "ENTRY_PLAN_JSON"), (Mode::Winners, "WINNERS_JSON"), (Mode::Momentum, "MOMENTUM_JSON")] {
        // The most memory from here on: making the market took its own.
        let _ = std::fs::write("/proc/self/clear_refs", "5");
        let started = std::time::Instant::now();
        let id = lab.start(RunConfig { mode, ..RunConfig::default() }).unwrap();
        let v = finished(&lab, &id);
        assert_eq!(v["status"], "done", "{}", v["error"]);
        let peak = std::fs::read_to_string("/proc/self/status").unwrap_or_default().lines().find(|l| l.starts_with("VmHWM")).unwrap_or_default().to_string();
        println!("{mode:?}, {stocks} stocks x 2,000 days: {:?}, reading those that left {left:?}; {peak}; {} bytes", started.elapsed(), v.to_string().len());
        if let Ok(path) = std::env::var(file) {
            std::fs::write(&path, v.to_string()).unwrap();
            // The Winners study's stories beside it.
            let _ = std::fs::copy(lab.stories(&id), format!("{path}l"));
        }
    }
}

mod tracking;
