//! Sector seasonality (web panels/SectorSeason): how each sector did month by
//! month, quarter by quarter and year by year, for the Sectors panel's
//! Seasonality view. The server sends each series' closes thinned to what a
//! calendar return needs: its first close and every month's last close (IST
//! trading days, as the daily series are kept). The browser works the
//! returns, ranks and averages out (web lib/sector-season), as the stock
//! Seasonality panel does from the same closes.
//!
//! - `GET /api/sector-seasonality?source=nse|sector|industry|theme`: NSE's own
//!   sector indices (`ind_close_all`, as `NIFTY_BANK_NSEI`), or Stonky's
//!   equal-weight indices of its sectors, industries and themes (bhavcopy.rs
//!   `GroupIndices`, `SEC_*_SX`), with NIFTY 50 as the reference.
//! - `GET /api/sector-seasonality/stocks?market=index:SEC_HEALTHCARE_SX`: the
//!   stocks Stonky files under that group (assets/sectors), or, for an NSE
//!   index, under the group it matches (`NSE_SECTORS`): each with its closes
//!   thinned the same way.
//!
//! Public market data, as `/api/sectors` is: no owner's data here. Each answer
//! is kept until a new day's file is read, of the stocks or of the indices
//! (NIFTY 50 comes from the indices' file), or half an hour.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{json, Value};
use tradoor_core::time::civil_from_days;

use crate::api::{ApiError, ApiResult, AppState};
use crate::bhavcopy::{Bhavcopy, Exch};

const DAY_MS: i64 = 86_400_000;
const KEEP: Duration = Duration::from_secs(30 * 60);
/// Answers kept at most: the four sources and the groups' stock lists last asked.
const KEPT: usize = 48;
/// Bytes of answers kept at most (a big group's list is a few MB).
const KEPT_BYTES: usize = 64 << 20;
/// Stocks a list answers at most (the biggest group today has about 220): past it the
/// answer says how many there are (`total`, `capped`), so the list says it shows only some.
const MAX_STOCKS: usize = 800;
pub const NIFTY: &str = "NIFTY_50_NSEI";

/// NSE's sector indices shown, by name with every character but letters and
/// digits dropped (`NIFTYOILGAS`), as `ind_close_all` names them over the
/// years; the name shown; and the Stonky groups (kind, name) whose stocks
/// stand for its members: NSE's own lists of members are not read.
pub const NSE_SECTORS: &[(&[&str], &str, &[(&str, &str)])] = &[
    (&["NIFTYAUTO"], "Nifty Auto", &[("sector", "Automobile and Auto Components")]),
    (&["NIFTYBANK"], "Nifty Bank", &[("theme", "Banks")]),
    (&["NIFTYCAPITALMARKETS"], "Nifty Capital Markets", &[("theme", "Capital Markets")]),
    (&["NIFTYCHEMICALS"], "Nifty Chemicals", &[("sector", "Chemicals")]),
    (&["NIFTYCOMMODITIES"], "Nifty Commodities", &[]),
    (&["NIFTYCONSUMERDURABLES"], "Nifty Consumer Durables", &[("sector", "Consumer Durables")]),
    (&["NIFTYCPSE"], "Nifty CPSE", &[("theme", "PSU")]),
    (&["NIFTYENERGY"], "Nifty Energy", &[("sector", "Oil, Gas & Consumable Fuels"), ("sector", "Power")]),
    (&["NIFTYEVNEWAGEAUTOMOTIVE"], "Nifty EV & New Age Automotive", &[("theme", "EV & Batteries")]),
    (&["NIFTYFINANCIALSERVICES", "NIFTYFINSERVICE"], "Nifty Financial Services", &[("sector", "Financial Services")]),
    (&["NIFTYFMCG"], "Nifty FMCG", &[("sector", "Fast Moving Consumer Goods")]),
    (&["NIFTYHEALTHCAREINDEX", "NIFTYHEALTHCARE"], "Nifty Healthcare", &[("sector", "Healthcare")]),
    (&["NIFTYHOUSING"], "Nifty Housing", &[("theme", "Housing & Building Materials")]),
    (&["NIFTYINDIACONSUMPTION", "NIFTYCONSUMPTION"], "Nifty India Consumption", &[]),
    (&["NIFTYINDIADEFENCE"], "Nifty India Defence", &[("theme", "Defence")]),
    (&["NIFTYINDIADIGITAL"], "Nifty India Digital", &[("theme", "Fintech & New-age Internet")]),
    (&["NIFTYINDIAMANUFACTURING"], "Nifty India Manufacturing", &[]),
    (&["NIFTYINDIARAILWAYSPSU"], "Nifty India Railways PSU", &[("theme", "Railways")]),
    (&["NIFTYINDIATOURISM"], "Nifty India Tourism", &[("theme", "Travel & Hospitality")]),
    (&["NIFTYINFRASTRUCTURE", "NIFTYINFRA"], "Nifty Infrastructure", &[("theme", "Infrastructure")]),
    (&["NIFTYIT"], "Nifty IT", &[("sector", "Information Technology")]),
    (&["NIFTYMEDIA"], "Nifty Media", &[("sector", "Media, Entertainment & Publication")]),
    (&["NIFTYMETAL"], "Nifty Metal", &[("sector", "Metals & Mining")]),
    (&["NIFTYMNC"], "Nifty MNC", &[]),
    (&["NIFTYOILGAS"], "Nifty Oil & Gas", &[("theme", "Oil & Gas")]),
    (&["NIFTYPHARMA"], "Nifty Pharma", &[("industry", "Pharmaceuticals")]),
    (&["NIFTYPRIVATEBANK"], "Nifty Private Bank", &[("industry", "Private Sector Bank")]),
    (&["NIFTYPSE"], "Nifty PSE", &[("theme", "PSU")]),
    (&["NIFTYPSUBANK"], "Nifty PSU Bank", &[("theme", "PSU Banks")]),
    (&["NIFTYREALTY"], "Nifty Realty", &[("sector", "Realty")]),
    (&["NIFTYSERVICESSECTOR"], "Nifty Services Sector", &[]),
    (&["NIFTYTRANSPORTATIONLOGISTICS"], "Nifty Transportation & Logistics", &[("theme", "Logistics")]),
];

/// A name with only its letters and digits, upper case: `Nifty Oil & Gas` is `NIFTYOILGAS`.
pub fn squash(name: &str) -> String {
    name.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect()
}

/// The NSE sector index a listed index's ticker is, if one shown.
fn nse_sector(ticker: &str) -> Option<&'static (&'static [&'static str], &'static str, &'static [(&'static str, &'static str)])> {
    let key = squash(ticker);
    NSE_SECTORS.iter().find(|(keys, _, _)| keys.contains(&key.as_str()))
}

/// Daily closes (days since the epoch, oldest first) thinned to what a
/// calendar return needs: the first close and each month's last. Closes not
/// above nought are left out. As `[ms, close]`, the close trimmed (`trim`).
pub fn month_closes(days: &[(i64, f64)]) -> Vec<(i64, f64)> {
    let ok: Vec<(i64, f64)> = days.iter().copied().filter(|(_, c)| c.is_finite() && *c > 0.0).collect();
    let mut out: Vec<(i64, f64)> = Vec::new();
    for (i, &(day, close)) in ok.iter().enumerate() {
        let (y, m, _) = civil_from_days(day);
        let last_of_month = ok.get(i + 1).map_or(true, |&(next, _)| {
            let (ny, nm, _) = civil_from_days(next);
            (ny, nm) != (y, m)
        });
        if i == 0 || last_of_month {
            out.push((day * DAY_MS, trim(close)));
        }
    }
    out
}

/// A close to four decimals, or, under one rupee (a penny stock's old close back-adjusted for
/// later splits and bonuses can be a fraction of a paisa), to six significant figures.
fn trim(close: f64) -> f64 {
    let decimals = if close >= 1.0 { 4 } else { (5 - close.log10().floor() as i32).clamp(4, 15) };
    let scale = 10f64.powi(decimals);
    (close * scale).round() / scale
}

fn closes_json(rows: &[(i64, f64)]) -> Value {
    Value::Array(rows.iter().map(|&(t, c)| json!([t, c])).collect())
}

#[derive(Deserialize)]
pub struct SourceAsk {
    source: Option<String>,
}

#[derive(Deserialize)]
pub struct StocksAsk {
    market: String,
}

/// The newest day read of the stocks' file and of the indices' file: an answer is
/// worked out again once either moves on.
type Stamp = (Option<i64>, Option<i64>);
type Kept = Mutex<HashMap<String, (Stamp, Instant, Bytes)>>;

fn kept() -> &'static Kept {
    static KEPT_ANSWERS: std::sync::OnceLock<Kept> = std::sync::OnceLock::new();
    KEPT_ANSWERS.get_or_init(Kept::default)
}

/// The newest days of both files: a series answer's NIFTY 50 row is the indices', its
/// sectors' rows may be the stocks'.
fn stamp(state: &AppState) -> Stamp {
    (store(state, Exch::Nse).and_then(|b| b.newest_day()), store(state, Exch::NseIndex).and_then(|b| b.newest_day()))
}

/// The answer kept for `key` while the files' newest days are the same and it is fresh; else worked out again (off the async threads).
async fn cached(key: String, newest: Stamp, work: impl FnOnce() -> Result<Value, ApiError> + Send + 'static) -> ApiResult<Response> {
    if let Some((day, at, body)) = kept().lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        if *day == newest && at.elapsed() < KEEP {
            return Ok(answer(body.clone()));
        }
    }
    let value = tokio::task::spawn_blocking(work).await.map_err(|e| ApiError(axum::http::StatusCode::INTERNAL_SERVER_ERROR, format!("sector seasonality: {e}")))??;
    let body = Bytes::from(serde_json::to_vec(&value).map_err(|e| ApiError(axum::http::StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?);
    let mut map = kept().lock().unwrap_or_else(|e| e.into_inner());
    if map.len() >= KEPT || map.values().map(|(_, _, b)| b.len()).sum::<usize>() + body.len() > KEPT_BYTES {
        map.clear();
    }
    map.insert(key, (newest, Instant::now(), body.clone()));
    Ok(answer(body))
}

fn answer(body: Bytes) -> Response {
    ([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "public, max-age=300")], body).into_response()
}

fn store(state: &AppState, exch: Exch) -> Option<Arc<Bhavcopy>> {
    state.indices.exchange(exch).cloned()
}

/// `GET /api/sector-seasonality?source=nse|sector|industry|theme`.
pub async fn series(State(state): State<AppState>, Query(ask): Query<SourceAsk>) -> ApiResult<Response> {
    let source = ask.source.unwrap_or_else(|| "nse".into());
    if !["nse", "sector", "industry", "theme"].contains(&source.as_str()) {
        return Err(ApiError::bad_request("source: nse, sector, industry or theme"));
    }
    let indices = store(&state, Exch::NseIndex);
    let stocks = store(&state, Exch::Nse);
    let from = if source == "nse" { indices.clone() } else { stocks.clone() };
    let Some(from) = from else {
        return Err(ApiError::bad_request("this server does not read NSE's Bhavcopy (TRADOOR_BHAVCOPY)"));
    };
    let newest = from.newest_day();
    let nifty_newest = indices.as_ref().and_then(|b| b.newest_day());
    cached(format!("series:{source}"), stamp(&state), move || {
        let nifty = indices.as_ref().map(|b| month_closes(&b.daily_closes(NIFTY))).unwrap_or_default();
        let mut out: Vec<Value> = Vec::new();
        if source == "nse" {
            let mut seen = std::collections::HashSet::new();
            for (symbol, ticker, _) in from.listed_stocks() {
                let Some((_, name, groups)) = nse_sector(&ticker) else { continue };
                // One series a sector index, whichever of its names was read.
                if !seen.insert(*name) {
                    continue;
                }
                let closes = month_closes(&from.daily_closes(&symbol));
                if closes.is_empty() {
                    continue;
                }
                let groups: Vec<Value> = groups.iter().map(|(k, n)| json!([k, n])).collect();
                out.push(json!({ "name": name, "market": format!("index:{symbol}"), "closes": closes_json(&closes), "groups": groups }));
            }
        } else {
            for (symbol, name) in from.groups_of(&source) {
                let closes = month_closes(&from.daily_closes(&symbol));
                if closes.is_empty() {
                    continue;
                }
                out.push(json!({ "name": name, "market": format!("index:{symbol}"), "closes": closes_json(&closes), "groups": [[source, name]] }));
            }
        }
        out.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
        Ok(json!({
            "source": source,
            "asOf": newest.map(|d| d * DAY_MS),
            "niftyAsOf": nifty_newest.map(|d| d * DAY_MS),
            "nifty": { "name": "Nifty 50", "market": format!("index:{NIFTY}"), "closes": closes_json(&nifty) },
            "series": out,
        }))
    })
    .await
}

/// The Stonky groups whose stocks stand for a series' members: its own, or an NSE index's match.
fn groups_for(market: &str, stocks: &Bhavcopy, indices: Option<&Bhavcopy>) -> Option<(String, Vec<(String, String)>)> {
    let symbol = market.strip_prefix("index:")?;
    if symbol.ends_with("_SX") {
        for kind in ["sector", "industry", "theme"] {
            if let Some((_, name)) = stocks.groups_of(kind).into_iter().find(|(s, _)| s == symbol) {
                return Some((name.clone(), vec![(kind.to_string(), name)]));
            }
        }
        return None;
    }
    let (_, ticker, _) = indices?.listed_stocks().into_iter().find(|(s, _, _)| s == symbol)?;
    let (_, name, groups) = nse_sector(&ticker)?;
    Some((name.to_string(), groups.iter().map(|(k, n)| (k.to_string(), n.to_string())).collect()))
}

/// Whether a stock of this class is in any of the groups.
fn in_groups(class: &crate::sectors::Class, groups: &[(String, String)]) -> bool {
    groups.iter().any(|(kind, name)| match kind.as_str() {
        "sector" => class.sector.as_deref() == Some(name),
        "industry" => class.industry.as_deref() == Some(name),
        _ => class.themes.iter().any(|t| t == name),
    })
}

/// The members' rows (those with none left out) up to `cap`, how many members there are,
/// and whether some were left out for the cap: never cut without saying so.
fn up_to<T>(members: Vec<T>, cap: usize, mut row: impl FnMut(T) -> Option<Value>) -> (Vec<Value>, usize, bool) {
    let total = members.len();
    let mut out = Vec::new();
    let mut capped = false;
    for m in members {
        if out.len() >= cap {
            capped = true;
            break;
        }
        out.extend(row(m));
    }
    (out, total, capped)
}

/// `GET /api/sector-seasonality/stocks?market=index:SEC_HEALTHCARE_SX`.
pub async fn stocks(State(state): State<AppState>, Query(ask): Query<StocksAsk>) -> ApiResult<Response> {
    if ask.market.len() > 80 {
        return Err(ApiError::bad_request("market: too long"));
    }
    let Some(stocks) = store(&state, Exch::Nse) else {
        return Err(ApiError::bad_request("this server does not read NSE's Bhavcopy (TRADOOR_BHAVCOPY)"));
    };
    let indices = store(&state, Exch::NseIndex);
    let Some((name, groups)) = groups_for(&ask.market, &stocks, indices.as_deref()) else {
        return Err(ApiError::not_found("no such sector, industry, theme or NSE sector index"));
    };
    let newest = stocks.newest_day();
    let market = ask.market.clone();
    cached(format!("stocks:{market}"), stamp(&state), move || {
        let map = crate::sectors::Map::get();
        let members = if groups.is_empty() { Vec::new() } else { stocks.listed_stocks().into_iter().filter(|(_, ticker, _)| in_groups(&map.class_of(ticker), &groups)).collect() };
        let (out, total, capped) = up_to(members, MAX_STOCKS, |(symbol, ticker, company)| {
            let closes = month_closes(&stocks.daily_closes(&symbol));
            (!closes.is_empty()).then(|| json!({ "market": format!("index:{symbol}"), "ticker": ticker, "name": company, "closes": closes_json(&closes) }))
        });
        let groups: Vec<Value> = groups.iter().map(|(k, n)| json!([k, n])).collect();
        Ok(json!({ "market": market, "name": name, "groups": groups, "asOf": newest.map(|d| d * DAY_MS), "total": total, "capped": capped, "stocks": out }))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tradoor_core::time::days_from_civil;

    fn d(y: i64, m: u32, day: u32) -> i64 {
        days_from_civil(y, m, day)
    }

    #[test]
    fn a_months_last_close_and_the_first_are_kept() {
        let days = vec![(d(2024, 1, 2), 100.0), (d(2024, 1, 3), 101.0), (d(2024, 1, 31), 102.0), (d(2024, 2, 1), 103.0), (d(2024, 2, 29), 104.5), (d(2024, 3, 1), 105.0)];
        let got = month_closes(&days);
        assert_eq!(got, vec![(d(2024, 1, 2) * DAY_MS, 100.0), (d(2024, 1, 31) * DAY_MS, 102.0), (d(2024, 2, 29) * DAY_MS, 104.5), (d(2024, 3, 1) * DAY_MS, 105.0)]);
    }

    #[test]
    fn a_lone_first_day_is_both_and_kept_once() {
        let days = vec![(d(2024, 1, 31), 100.0), (d(2024, 2, 1), 101.0)];
        assert_eq!(month_closes(&days), vec![(d(2024, 1, 31) * DAY_MS, 100.0), (d(2024, 2, 1) * DAY_MS, 101.0)]);
        assert!(month_closes(&[]).is_empty());
    }

    #[test]
    fn bad_closes_are_left_out() {
        let days = vec![(d(2024, 1, 2), 0.0), (d(2024, 1, 3), f64::NAN), (d(2024, 1, 4), 50.0), (d(2024, 1, 31), -1.0)];
        assert_eq!(month_closes(&days), vec![(d(2024, 1, 4) * DAY_MS, 50.0)]);
    }

    /// A penny stock's old closes, back-adjusted for later splits and bonuses, can be a
    /// fraction of a paisa: sent to a few significant figures, not four decimals, else its
    /// returns are wrong (or its close nought, dropped).
    #[test]
    fn tiny_adjusted_closes_keep_their_figures() {
        let days = vec![(d(2016, 1, 4), 0.000_123_4), (d(2016, 1, 29), 0.000_180_2), (d(2016, 2, 29), 0.000_04)];
        let got = month_closes(&days);
        assert_eq!(got.len(), 3);
        let ret = got[1].1 / got[0].1 - 1.0;
        assert!((ret - (0.000_180_2 / 0.000_123_4 - 1.0)).abs() < 1e-4, "{got:?}");
        assert!(got.iter().all(|(_, c)| *c > 0.0), "{got:?}");
        // Ordinary closes as before: to four decimals.
        assert_eq!(month_closes(&[(d(2024, 1, 2), 22_123.456_78)])[0].1, 22_123.4568);
    }

    #[test]
    fn nse_names_over_the_years_are_one_sector() {
        assert_eq!(nse_sector("Nifty Oil & Gas").map(|s| s.1), Some("Nifty Oil & Gas"));
        assert_eq!(nse_sector("NIFTY FIN SERVICE").map(|s| s.1), Some("Nifty Financial Services"));
        assert_eq!(nse_sector("Nifty Healthcare Index").map(|s| s.1), Some("Nifty Healthcare"));
        assert!(nse_sector("Nifty 50").is_none());
        assert!(nse_sector("Nifty Midcap 100").is_none());
    }

    /// Every Stonky group an NSE index points to is one the sector files name.
    #[test]
    fn nse_matches_name_real_groups() {
        let csv = |s: &str| s.lines().skip(1).map(str::to_string).collect::<Vec<_>>();
        let sectors = csv(include_str!("../../../assets/sectors/industry-sectors.csv"));
        let themes = csv(include_str!("../../../assets/sectors/themes.csv"));
        for (_, nse, groups) in NSE_SECTORS {
            for (kind, name) in *groups {
                let found = match *kind {
                    "sector" => sectors.iter().any(|l| l.ends_with(&format!(",{name}")) || l.ends_with(&format!(",\"{name}\""))),
                    "industry" => sectors.iter().any(|l| l.starts_with(&format!("{name},"))),
                    _ => themes.iter().any(|l| l.starts_with(&format!("{name},"))),
                };
                assert!(found, "{nse}: no {kind} named {name}");
            }
        }
    }

    /// A group bigger than the cap is not cut silently: the answer says it was, and of how many.
    #[test]
    fn a_list_past_the_cap_says_so() {
        let (out, total, capped) = up_to((0..10).collect(), 4, |i| (i != 1).then(|| json!(i)));
        assert_eq!((out, total, capped), (vec![json!(0), json!(2), json!(3), json!(4)], 10, true));
        // Under the cap, nothing left out for it, though a stock without closes is.
        let (out, total, capped) = up_to((0..3).collect(), 4, |i| (i != 1).then(|| json!(i)));
        assert_eq!((out.len(), total, capped), (2, 3, false));
        // Exactly the cap: not capped.
        assert!(!up_to((0..4).collect(), 4, |i| Some(json!(i))).2);
    }

    /// The NIFTY 50 row comes from the indices' file: a new one read is a new answer, even
    /// while the stocks' newest day is the same (a sectors answer was kept half an hour).
    #[tokio::test]
    async fn a_new_index_day_is_a_new_answer() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static WORKED: AtomicUsize = AtomicUsize::new(0);
        let work = || {
            WORKED.fetch_add(1, Ordering::SeqCst);
            Ok(json!(1))
        };
        let key = "test:a-new-index-day".to_string();
        cached(key.clone(), (Some(100), Some(99)), work).await.unwrap();
        cached(key.clone(), (Some(100), Some(99)), work).await.unwrap();
        assert_eq!(WORKED.load(Ordering::SeqCst), 1);
        cached(key.clone(), (Some(100), Some(100)), work).await.unwrap();
        assert_eq!(WORKED.load(Ordering::SeqCst), 2);
        cached(key, (Some(101), Some(100)), work).await.unwrap();
        assert_eq!(WORKED.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn a_stock_is_in_a_group_by_its_class() {
        let c = crate::sectors::Class { industry: Some("Private Sector Bank".into()), sector: Some("Financial Services".into()), themes: vec!["Banks".into()] };
        assert!(in_groups(&c, &[("industry".into(), "Private Sector Bank".into())]));
        assert!(in_groups(&c, &[("theme".into(), "PSU".into()), ("theme".into(), "Banks".into())]));
        assert!(in_groups(&c, &[("sector".into(), "Financial Services".into())]));
        assert!(!in_groups(&c, &[("sector".into(), "Healthcare".into())]));
        assert!(!in_groups(&c, &[]));
    }
}
