//! A stock's circuit limits for the chart's info box: `GET /api/circuit?market=`.
//!
//! Dhan's exact limits for the day where its instrument list has them
//! (crates/brokers dhan/instruments.rs: the detailed scrip master's
//! `SM_UPPER_LIMIT` / `SM_LOWER_LIMIT` / `SM_FREEZE_QTY`, read at about 08:30
//! IST), else the band NSE lists (`sec_list.csv`) on the bhavcopy's last
//! close, as the stock's health has it (bhavcopy.rs). Dhan's are used only
//! while they are the coming or running session's:
//!
//! - the list is of today (IST), and today has a session;
//! - the bhavcopy has no close of today yet (once it has, its band on that
//!   close is the next session's, and Dhan's list is still today's).
//!
//! Dhan's daily file does not follow a band NSE revises during the session,
//! and no per-stock market quote is asked (rate limits). Signed-in accounts
//! only, as the broker's other data.

use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{json, Value};
use tradoor_brokers::{IstDate, PriceLimits};

use crate::api::{ApiError, ApiResult, AppState};

/// What Dhan's list says of a market: the list's day (`YYYYMMDD`) and the limits.
pub struct DhanDay<'a> {
    pub day: &'a str,
    pub limits: PriceLimits,
}

/// What the bhavcopy says: its last close (day since the epoch, price) and NSE's band.
#[derive(Default)]
pub struct BhavDay<'a> {
    pub close: Option<(i64, f64)>,
    pub band: Option<&'a str>,
}

/// `YYYYMMDD` as a date.
fn date_of(day: &str) -> Option<IstDate> {
    if day.len() != 8 || !day.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    IstDate::from_ymd(day[..4].parse().ok()?, day[4..6].parse().ok()?, day[6..].parse().ok()?)
}

/// Why Dhan's limits are not used, or `None` when they are.
fn dhan_unusable(dhan: Option<&DhanDay<'_>>, bhav: &BhavDay<'_>, today: IstDate, session_today: bool) -> Option<&'static str> {
    let Some(d) = dhan else { return Some("no limits from the broker") };
    if date_of(d.day) != Some(today) {
        return Some("the broker's list is not today's");
    }
    if !session_today {
        return Some("no session today");
    }
    if bhav.close.is_some_and(|(day, _)| day >= today.0) {
        return Some("today's close is in: the band is the next session's");
    }
    None
}

/// The answer: Dhan's limits when [`dhan_unusable`] finds nothing against
/// them, else the bhavcopy's band on its close (`upper`/`lower` only for a
/// percent band; `"No Band"` stocks have none).
pub fn choose(dhan: Option<&DhanDay<'_>>, bhav: &BhavDay<'_>, today: IstDate, session_today: bool) -> Value {
    // The close the band is on: the one before today.
    let prev = bhav.close.filter(|(day, c)| *day < today.0 && *c > 0.0);
    match dhan_unusable(dhan, bhav, today, session_today) {
        None => {
            let d = dhan.expect("usable");
            json!({
                "source": "dhan",
                "upper": d.limits.upper,
                "lower": d.limits.lower,
                "freezeQty": d.limits.freeze_qty,
                "asOf": today.to_string(),
                "close": prev.map(|p| p.1),
            })
        }
        Some(why) => {
            let close = bhav.close.filter(|(_, c)| *c > 0.0);
            let pct = bhav.band.and_then(|b| b.trim().parse::<f64>().ok()).filter(|b| b.is_finite() && *b > 0.0);
            let (upper, lower) = match (close, pct) {
                (Some((_, c)), Some(b)) => (Some(c * (1.0 + b / 100.0)), Some(c * (1.0 - b / 100.0))),
                _ => (None, None),
            };
            json!({
                "source": "bhavcopy",
                "upper": upper,
                "lower": lower,
                "band": bhav.band,
                "asOf": close.map(|(day, _)| IstDate(day).to_string()),
                "close": close.map(|c| c.1),
                "why": why,
            })
        }
    }
}

#[derive(Deserialize)]
pub struct Ask {
    market: String,
}

/// `GET /api/circuit?market=index:RELIANCE_NS`: `{source:"dhan", upper, lower,
/// freezeQty, asOf, close}` or `{source:"bhavcopy", upper, lower, band, asOf,
/// close, why}`. A signed-in account's only.
pub async fn limits(State(state): State<AppState>, headers: HeaderMap, Query(ask): Query<Ask>) -> ApiResult<Response> {
    if crate::brokers::account_of(&state, &headers).is_none() {
        return Err(ApiError(StatusCode::UNAUTHORIZED, "sign in to see the broker's circuit limits".into()));
    }
    let symbol = ask.market.strip_prefix("index:").unwrap_or(&ask.market).to_string();
    let stocks = state.indices.stock(&symbol).cloned().ok_or_else(|| ApiError::bad_request("circuit limits are read for Indian stocks"))?;
    let md = state.brokers.market_data();
    let now = tradoor_store::now_ms();
    let today = IstDate::of_ms(now);
    let session_today = state.brokers.clock.is_trading_day(today);
    let market = format!("index:{symbol}");
    let body = tokio::task::spawn_blocking(move || {
        let ticker = stocks.stock_of(&symbol).map(|s| s.ticker);
        let band = ticker.as_deref().and_then(|t| stocks.band_of(t));
        let close = stocks.daily_closes(&symbol).last().copied();
        let day = md.as_ref().and_then(|m| m.list_day());
        let limits = md.as_ref().and_then(|m| m.resolve(&market)).and_then(|i| i.limits);
        let dhan = day.as_deref().zip(limits).map(|(day, limits)| DhanDay { day, limits });
        choose(dhan.as_ref(), &BhavDay { close, band: band.as_deref() }, today, session_today)
    })
    .await
    .map_err(|e| ApiError::from(anyhow::anyhow!("circuit: {e}")))?;
    Ok(([(header::CACHE_CONTROL, "private, max-age=300"), (header::VARY, "x-tradoor-session")], axum::Json(body)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELIANCE: PriceLimits = PriceLimits { upper: 1413.1, lower: 1156.3, freeze_qty: Some(67662) };

    fn day(y: i64, m: u32, d: u32) -> IstDate {
        IstDate::from_ymd(y, m, d).unwrap()
    }

    #[test]
    fn dhans_limits_stand_for_todays_session() {
        let today = day(2026, 12, 14);
        let dhan = DhanDay { day: "20261214", limits: RELIANCE };
        // Friday's close, the last before Monday the 14th.
        let bhav = BhavDay { close: Some((day(2026, 12, 11).0, 1284.7)), band: Some("No Band") };
        let got = choose(Some(&dhan), &bhav, today, true);
        assert_eq!(got["source"], "dhan");
        assert_eq!((got["upper"].as_f64(), got["lower"].as_f64(), got["freezeQty"].as_u64()), (Some(1413.1), Some(1156.3), Some(67662)));
        assert_eq!(got["asOf"], "2026-12-14");
        assert_eq!(got["close"].as_f64(), Some(1284.7));
        // BSE's freeze quantity is none.
        let bse = DhanDay { day: "20261214", limits: PriceLimits { freeze_qty: None, ..RELIANCE } };
        assert!(choose(Some(&bse), &bhav, today, true)["freezeQty"].is_null());
    }

    #[test]
    fn the_bhavcopy_stands_in_without_the_broker() {
        let today = day(2026, 12, 14);
        let bhav = BhavDay { close: Some((day(2026, 12, 11).0, 200.0)), band: Some("20") };
        let got = choose(None, &bhav, today, true);
        assert_eq!(got["source"], "bhavcopy");
        assert_eq!((got["upper"].as_f64(), got["lower"].as_f64()), (Some(240.0), Some(160.0)));
        assert_eq!((got["band"].as_str(), got["asOf"].as_str()), (Some("20"), Some("2026-12-11")));
        assert_eq!(got["why"], "no limits from the broker");
        // An F&O stock's "No Band": no limits, the band told.
        let fno = choose(None, &BhavDay { close: Some((day(2026, 12, 11).0, 1284.7)), band: Some("No Band") }, today, true);
        assert!(fno["upper"].is_null() && fno["lower"].is_null());
        assert_eq!(fno["band"], "No Band");
        // Nothing at all (a BSE-only stock with no band, nor a list).
        let none = choose(None, &BhavDay::default(), today, true);
        assert_eq!(none["source"], "bhavcopy");
        assert!(none["upper"].is_null() && none["asOf"].is_null());
    }

    #[test]
    fn a_stale_list_falls_back() {
        let today = day(2026, 12, 14);
        let bhav = BhavDay { close: Some((day(2026, 12, 11).0, 200.0)), band: Some("10") };
        // Friday's list read on Monday before 08:30 IST: Friday's limits.
        let old = DhanDay { day: "20261211", limits: RELIANCE };
        let got = choose(Some(&old), &bhav, today, true);
        assert_eq!((got["source"].as_str(), got["why"].as_str()), (Some("bhavcopy"), Some("the broker's list is not today's")));
        assert!((got["upper"].as_f64().unwrap() - 220.0).abs() < 1e-9);
        // An unreadable day is no day.
        assert_eq!(choose(Some(&DhanDay { day: "garbage!", limits: RELIANCE }), &bhav, today, true)["source"], "bhavcopy");
        // Today's list on a day with no session (a weekend, a holiday).
        let sat = day(2026, 12, 19);
        let weekend = choose(Some(&DhanDay { day: "20261219", limits: RELIANCE }), &bhav, sat, false);
        assert_eq!(weekend["why"], "no session today");
    }

    #[test]
    fn todays_close_moves_on_to_the_next_session() {
        let today = day(2026, 12, 14);
        let dhan = DhanDay { day: "20261214", limits: RELIANCE };
        // The evening's bhavcopy has the 14th's close: Dhan's list is the 14th's band.
        let bhav = BhavDay { close: Some((today.0, 1300.0)), band: Some("10") };
        let got = choose(Some(&dhan), &bhav, today, true);
        assert_eq!(got["source"], "bhavcopy");
        assert_eq!(got["asOf"], "2026-12-14");
        assert!((got["upper"].as_f64().unwrap() - 1430.0).abs() < 1e-9);
    }

    #[test]
    fn days_read() {
        assert_eq!(date_of("20261214"), Some(day(2026, 12, 14)));
        assert_eq!(date_of("20261332"), None);
        assert_eq!(date_of("2026-12-1"), None);
    }
}
