//! How much of NSE's bhavcopy Dhan's real instrument list maps. Needs the files:
//!
//! ```sh
//! curl -o /tmp/scrip.csv https://images.dhan.co/api-data/api-scrip-master-detailed.csv
//! # NSE's UDiFF bhavcopy (BhavCopy_NSE_CM_0_0_0_YYYYMMDD_F_0000.csv), unzipped
//! TRADOOR_DHAN_SCRIP_MASTER=/tmp/scrip.csv TRADOOR_NSE_BHAVCOPY=/tmp/bhav.csv \
//!   cargo test -p tradoor-brokers --test dhan_mapping -- --ignored --nocapture
//! ```
#![cfg(feature = "dhan")]

use std::collections::HashMap;

use tradoor_brokers::dhan::instruments::{parse, symbol_of};

#[test]
#[ignore = "needs the real scrip master and a bhavcopy; see the file's doc"]
fn the_bhavcopys_nse_stocks_map() {
    let scrip = std::fs::read_to_string(std::env::var("TRADOOR_DHAN_SCRIP_MASTER").expect("TRADOOR_DHAN_SCRIP_MASTER")).unwrap();
    let bhav = std::fs::read_to_string(std::env::var("TRADOOR_NSE_BHAVCOPY").expect("TRADOOR_NSE_BHAVCOPY")).unwrap();
    let list = parse(&scrip).unwrap();
    let by_market: HashMap<&str, &str> = list.iter().map(|i| (i.market.as_str(), i.id.as_str())).collect();

    let mut lines = bhav.lines();
    let head: Vec<&str> = lines.next().unwrap().split(',').collect();
    let col = |n: &str| head.iter().position(|h| *h == n).unwrap();
    let (sym, series, token) = (col("TckrSymb"), col("SctySrs"), col("FinInstrmId"));
    // The series bhavcopy.rs keeps.
    let kept = ["EQ", "BE", "BZ", "SM", "ST"];
    let (mut total, mut mapped, mut same_id) = (0, 0, 0);
    let mut missing = Vec::new();
    for line in lines {
        let f: Vec<&str> = line.split(',').collect();
        if f.len() <= sym || !kept.contains(&f[series]) {
            continue;
        }
        total += 1;
        let market = format!("index:{}", symbol_of(f[sym], "_NS").unwrap());
        match by_market.get(market.as_str()) {
            Some(id) => {
                mapped += 1;
                same_id += usize::from(id.strip_prefix("NSE_EQ:") == Some(f[token]));
            }
            None => missing.push(f[sym].to_string()),
        }
    }
    let share = mapped as f64 / total as f64;
    println!("{mapped} of {total} NSE tickers map ({:.2}%); {same_id} with the bhavcopy's own token; missing: {:?}", share * 100.0, &missing[..missing.len().min(30)]);
    assert!(share >= 0.95, "{share}");
}
