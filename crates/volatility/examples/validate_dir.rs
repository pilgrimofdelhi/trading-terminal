//! The out-of-sample test over a folder of bar files, as the replay fixture
//! keeps them (`{symbol, m5: [[sec, o, h, l, c, v]], daily: [[sec, o, h, l, c, v]]}`):
//!
//! `cargo run -p tradoor-volatility --example validate_dir -- DIR [TEST_DAYS] [MIN_TRAIN] [c2c]`
//!
//! Index files (`NIFTY…`) are left out: the forecast is for stocks.

use std::collections::BTreeMap;

use tradoor_volatility::DayObs;
use tradoor_volatility::estimate::realised_variance;
use tradoor_volatility::validate::{Config, validate};

const IST_MS: i64 = 19_800_000;
const DAY_MS: i64 = 86_400_000;

fn day_of(sec: f64) -> i64 {
    (sec as i64 * 1000 + IST_MS).div_euclid(DAY_MS)
}

fn rows(v: &serde_json::Value, key: &str) -> Vec<Vec<f64>> {
    v[key]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|r| {
                    r.as_array()
                        .map(|r| r.iter().filter_map(|x| x.as_f64()).collect())
                })
                .collect()
        })
        .unwrap_or_default()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = args.next().expect("a folder of bar files");
    let test_days: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(160);
    let min_train: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(120);
    let mut stocks = Vec::new();
    let mut names = Vec::new();
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .expect("readable")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    paths.sort();
    for path in paths {
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        if name.starts_with("NIFTY") {
            continue;
        }
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let mut five: BTreeMap<i64, Vec<(f64, f64)>> = BTreeMap::new();
        for r in rows(&v, "m5") {
            if r.len() >= 5 {
                five.entry(day_of(r[0])).or_default().push((r[1], r[4]));
            }
        }
        let obs: Vec<DayObs> = rows(&v, "daily")
            .into_iter()
            .filter(|r| r.len() >= 5)
            .map(|r| {
                let day = day_of(r[0]);
                DayObs {
                    day,
                    open: r[1],
                    high: r[2],
                    low: r[3],
                    close: r[4],
                    rv: five.get(&day).and_then(|b| realised_variance(b)),
                }
            })
            .collect();
        names.push(name);
        stocks.push(obs);
    }
    let close_to_close = args.next().is_some_and(|s| s == "c2c");
    let cfg = Config {
        test_days,
        min_train,
        close_to_close,
        ..Config::default()
    };
    let v = validate(&stocks, cfg).expect("enough history");
    println!("stocks: {} ({})", names.len(), names.join(" "));
    println!("{}", serde_json::to_string_pretty(&v).unwrap());
}
