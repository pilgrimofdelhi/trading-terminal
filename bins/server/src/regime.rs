//! The market regime gauge, the server's side (crates/regime holds the model).
//!
//! After each NSE build of the stocks (bhavcopy.rs `analyse`), the breadth
//! counted day by day (screens.rs) and NIFTY 50's closes are read into the
//! model. Its monthly fits are kept in `regime-fit.json` beside the breadth, so
//! a daily build makes only a new month's fit; the report is kept in
//! `regime.json` and served, to the owner alone, at `GET /api/regime`.
//!
//! **Sizing.** With "Scale risk by market regime" on (the trade settings'
//! `regimeScale`), the trade service sizes entries by the regime [`in_force`]
//! at the decision: the latest report's most likely state, never a report of
//! a day whose close is still to come, and none at all (×1, logged once) when
//! the report is missing, unreadable, of too short a history, or more than
//! [`MAX_AGE_DAYS`] trading days old. `GET /api/regime` carries the same
//! answer as `sizing`, so the web's tickets size by what the server would.

use std::collections::HashMap;
use std::path::Path;

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, header};
use axum::response::{IntoResponse, Response};
use tradoor_brokers::{IstDate, NseClock};
use tradoor_core::time::DAY;
use tradoor_engine::{Regime, RegimeState};
use tradoor_regime::{Day, Fit, Options};

use crate::api::{ApiError, ApiResult, AppState};
use crate::bhavcopy::Exch;
use crate::brokers::{Caller, caller_of, owner_only};
use crate::live_market::{self, What};
use crate::screens::BreadthDay;

const FITS: &str = "regime-fit.json";
pub const REPORT: &str = "regime.json";
/// Moves when the model or its inputs change shape: the fits kept before it are not reused.
const FITS_VERSION: u32 = 1;

#[derive(serde::Serialize, serde::Deserialize)]
struct Kept {
    version: u32,
    fits: Vec<Fit>,
}

/// The model's days: each breadth day NIFTY 50 closed on, with its 52-week highs' next 20 days.
pub fn days_of(breadth: &[BreadthDay], hits: &[(i64, u32, f64)], nifty: &HashMap<i64, f64>) -> Vec<Day> {
    let hits: HashMap<i64, (u32, f64)> = hits.iter().map(|&(d, n, m)| (d, (n, m))).collect();
    breadth
        .iter()
        .filter_map(|b| {
            let close = *nifty.get(&b.day)?;
            Some(Day {
                day: b.day,
                nifty: close,
                stocks: b.stocks,
                advancing: b.advancing,
                declining: b.declining,
                above50: b.above50,
                of50: b.of50,
                above200: b.above200,
                of200: b.of200,
                highs: b.highs,
                lows: b.lows,
                hits: hits.get(&b.day).copied(),
            })
        })
        .collect()
}

/// The regime worked out again (the kept fits reused where their days are
/// unchanged), both files written, and the report as served. `None` (logged)
/// when NIFTY's closes are missing or a file cannot be written.
pub fn rebuild(dir: &Path, breadth: &[BreadthDay], hits: &[(i64, u32, f64)], nifty: Option<&HashMap<i64, f64>>) -> Option<Bytes> {
    let Some(nifty) = nifty else {
        tracing::info!("the market regime waits for NIFTY 50's closes");
        return None;
    };
    let started = std::time::Instant::now();
    let days = days_of(breadth, hits, nifty);
    let kept = kept_fits(dir);
    let (report, wf) = tradoor_regime::build(&days, &kept, &Options::default());
    let write = |name: &str, body: &[u8]| -> std::io::Result<()> {
        let tmp = dir.join(format!("{name}.tmp"));
        std::fs::write(&tmp, body)?;
        std::fs::rename(&tmp, dir.join(name))
    };
    let body = match serde_json::to_vec(&report) {
        Ok(b) => b,
        Err(e) => {
            tracing::warn!(error = %e, "the market regime could not be written out");
            return None;
        }
    };
    let fits = serde_json::to_vec(&Kept { version: FITS_VERSION, fits: wf.fits }).unwrap_or_default();
    if let Err(e) = write(FITS, &fits).and_then(|()| write(REPORT, &body)) {
        tracing::warn!(error = %e, "writing the market regime");
        return None;
    }
    let today = report.today.as_ref();
    tracing::info!(
        days = days.len(),
        status = report.status,
        state = today.map_or("-", |t| t.state),
        up = today.map(|t| t.probs.up),
        choppy = today.map(|t| t.probs.choppy),
        down = today.map(|t| t.probs.down),
        fits_made = wf.made,
        ms = started.elapsed().as_millis() as u64,
        "market regime built"
    );
    Some(body.into())
}

/// The fits kept in `dir`, for [`reading`].
pub fn kept_fits(dir: &Path) -> Vec<Fit> {
    std::fs::read(dir.join(FITS)).ok().and_then(|b| serde_json::from_slice::<Kept>(&b).ok()).filter(|k| k.version == FITS_VERSION).map(|k| k.fits).unwrap_or_default()
}

/// The report of days whose last is still being traded (live_market.rs): the kept
/// fits read it, none is made, and nothing is written. `None` without NIFTY's
/// closes, or where the fits do not make a reading.
pub fn reading(breadth: &[BreadthDay], hits: &[(i64, u32, f64)], nifty: Option<&HashMap<i64, f64>>, fits: &[Fit]) -> Option<Bytes> {
    let days = days_of(breadth, hits, nifty?);
    let (report, _) = tradoor_regime::build(&days, fits, &Options { frozen: true, ..Options::default() });
    (report.status == "ready").then(|| serde_json::to_vec(&report).ok().map(Bytes::from)).flatten()
}

// ---------------------------------------------------------------- sizing

/// The oldest a report may be, in trading days after its day, to size by.
pub const MAX_AGE_DAYS: u32 = 3;

/// What sizing needs of a report: read once per report (the history is skipped over).
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Head {
    pub status: String,
    pub as_of: Option<i64>,
    pub today: Option<HeadToday>,
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub struct HeadToday {
    pub state: String,
    pub probs: HeadProbs,
    pub multiplier: f64,
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub struct HeadProbs {
    pub up: f64,
    pub choppy: f64,
    pub down: f64,
}

impl Head {
    pub fn parse(body: &[u8]) -> Option<Self> {
        serde_json::from_slice(body).ok()
    }
}

/// Why no regime sizes trades now: the size is then the rules' own (×1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotInForce {
    /// Not built yet.
    Missing,
    /// Too short a history for the model.
    Short,
    /// Not a report this server reads.
    Unreadable,
    /// Of a day whose close has not come yet at the decision (a replay's past).
    Future,
    /// More than [`MAX_AGE_DAYS`] trading days old.
    Stale { days: u32 },
}

impl NotInForce {
    /// A word for the logs (no figures of the owner's).
    pub fn kind(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Short => "short",
            Self::Unreadable => "unreadable",
            Self::Future => "future",
            Self::Stale { .. } => "stale",
        }
    }

    /// In plain words, for the page.
    pub fn words(self) -> String {
        let tail = "trades are sized as usual (×1)";
        match self {
            Self::Missing => format!("The market regime is not built yet: {tail}."),
            Self::Short => format!("The market regime needs more history first: {tail}."),
            Self::Unreadable => format!("The market regime could not be read: {tail}."),
            Self::Future => format!("The market regime is of a later day than now: {tail}."),
            Self::Stale { days } => format!("The market regime is {days} trading days old: {tail} until it is built again."),
        }
    }
}

/// The regime that sizes a decision at `now`: the report's most likely
/// state, if the report is of a day already closed at `now` and at most
/// [`MAX_AGE_DAYS`] trading days before it.
pub fn in_force(head: Option<&Head>, now: i64, clock: &NseClock) -> Result<Regime, NotInForce> {
    let head = head.ok_or(NotInForce::Missing)?;
    if head.status == "short" {
        return Err(NotInForce::Short);
    }
    let (Some(as_of), Some(t)) = (head.as_of, head.today.as_ref()) else { return Err(NotInForce::Unreadable) };
    let state = RegimeState::parse(&t.state).ok_or(NotInForce::Unreadable)?;
    let probability = match state {
        RegimeState::Up => t.probs.up,
        RegimeState::Choppy => t.probs.choppy,
        RegimeState::Down => t.probs.down,
    };
    if head.status != "ready" || !(t.multiplier.is_finite() && t.multiplier > 0.0 && t.multiplier <= 1.0) || !(0.0..=1.0).contains(&probability) {
        return Err(NotInForce::Unreadable);
    }
    let day = IstDate(as_of.div_euclid(DAY));
    let today = IstDate::of_ms(now);
    // Its day's close must be in: today's only once today's session has closed.
    if day > today || (day == today && !clock.session_close_ms(today).is_some_and(|c| now >= c)) {
        return Err(NotInForce::Future);
    }
    // Trading days after its day, today included: 1 on the morning after (a year's look at most).
    let span = (today.0 - day.0).clamp(0, 400);
    let days = (1..=span).filter(|&i| clock.is_trading_day(day.add_days(i))).count() as u32;
    if days > MAX_AGE_DAYS {
        return Err(NotInForce::Stale { days });
    }
    Ok(Regime { state, probability, multiplier: t.multiplier })
}

/// `sizing`, as `GET /api/regime` carries it: the regime in force now, or why none is.
pub fn sizing_json(r: Result<Regime, NotInForce>) -> serde_json::Value {
    match r {
        Ok(r) => serde_json::json!({ "regime": r, "note": null }),
        Err(why) => serde_json::json!({ "regime": null, "note": why.words() }),
    }
}

/// The report, to the owner alone: it sits beside their trade plan.
pub fn answer(caller: Caller, account: Option<&str>, body: Option<Bytes>, sizing: Option<&serde_json::Value>) -> ApiResult<Response> {
    owner_only(caller, account, "see the market regime")?;
    let body = body.ok_or_else(|| ApiError::bad_request("the market regime is not built yet: the history is still being read"))?;
    let body = match sizing {
        Some(s) => crate::live_market::with_field(&body, "sizing", s),
        None => body,
    };
    Ok(([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "private, max-age=300")], body).into_response())
}

/// `GET /api/regime`: today's regime and every out-of-sample day's, the owner's only,
/// with the regime the trade service sizes by now (`sizing`). With `live=1` today's so far
/// in the last day's place where it is read (live_market.rs); `sizing` stays the last close's.
pub async fn get(State(state): State<AppState>, Query(ask): Query<Ask>, headers: HeaderMap) -> ApiResult<Response> {
    let (caller, account) = caller_of(&state, &headers).await;
    let asked = ask.live.as_deref() == Some("1");
    let live = if asked { live_market::answer(caller, Exch::Nse, What::Regime) } else { None };
    let body = live.or_else(|| state.indices.nse_stocks().and_then(|s| s.regime()));
    let sizing = (caller == Caller::Owner && body.is_some()).then(|| sizing_json(state.trade.regime_in_force()));
    let r = answer(caller, account.as_deref(), body, sizing.as_ref())?;
    Ok(if asked { live_market::unkept(r) } else { r })
}

#[derive(serde::Deserialize)]
pub struct Ask {
    live: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;

    fn breadth(days: usize) -> (Vec<BreadthDay>, HashMap<i64, f64>) {
        let mut b = Vec::new();
        let mut nifty = HashMap::new();
        let mut close = 10_000.0;
        for i in 0..days as i64 {
            let day = 17_532 + i;
            // Three months up, then one down, and again.
            let up = (i / 21) % 4 != 3;
            close *= if up { 1.003 } else { 0.992 } * (1.0 + 0.004 * ((i * 7919) % 13 - 6) as f64 / 6.0);
            nifty.insert(day, close);
            let share = if up { 0.65 } else { 0.3 };
            b.push(BreadthDay {
                day,
                stocks: 1000,
                advancing: (share * 1000.0) as u32,
                declining: 1000 - (share * 1000.0) as u32,
                above50: (share * 900.0) as u32 + (i % 7) as u32,
                of50: 900,
                above200: (share * 800.0) as u32 + (i % 5) as u32,
                of200: 800,
                highs: if up { 40 + (i % 9) as u32 } else { 3 },
                lows: if up { 4 } else { 30 + (i % 11) as u32 },
                ..Default::default()
            });
        }
        (b, nifty)
    }

    #[test]
    fn only_the_owner_sees_the_regime() {
        let body = || Some(Bytes::from_static(br#"{"status":"ready"}"#));
        assert_eq!(answer(Caller::Anonymous, None, body(), None).unwrap_err().0, StatusCode::UNAUTHORIZED);
        assert_eq!(answer(Caller::Account, Some("someone"), body(), None).unwrap_err().0, StatusCode::FORBIDDEN);
        assert_eq!(answer(Caller::Owner, None, body(), None).unwrap_err().0, StatusCode::UNAUTHORIZED, "the owner with no account is no one");
        let ok = answer(Caller::Owner, Some("owner"), body(), None).unwrap();
        assert_eq!(ok.status(), StatusCode::OK);
        assert!(ok.headers()[header::CACHE_CONTROL].to_str().unwrap().starts_with("private"), "never kept by a shared cache");
        assert_eq!(answer(Caller::Owner, Some("owner"), None, None).unwrap_err().0, StatusCode::BAD_REQUEST, "not built yet");
    }

    #[test]
    fn days_join_nifty_and_the_highs_check() {
        let (b, mut nifty) = breadth(5);
        nifty.remove(&b[2].day);
        let days = days_of(&b, &[(b[1].day, 7, 2.5)], &nifty);
        assert_eq!(days.len(), 4, "a day NIFTY did not close on is left out");
        assert_eq!(days[1].hits, Some((7, 2.5)));
        assert_eq!(days[0].hits, None);
    }

    #[test]
    fn rebuilt_written_and_its_fits_kept() {
        let dir = std::env::temp_dir().join(format!("tradoor-regime-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(rebuild(&dir, &[], &[], None).is_none(), "no NIFTY, no regime");
        let (b, nifty) = breadth(700);
        let body = rebuild(&dir, &b, &[], Some(&nifty)).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["status"], "ready", "{v}");
        assert!(v["today"]["probs"]["up"].is_number());
        assert_eq!(std::fs::read(dir.join(REPORT)).unwrap(), body.to_vec());
        let kept: Kept = serde_json::from_slice(&std::fs::read(dir.join(FITS)).unwrap()).unwrap();
        assert!(!kept.fits.is_empty());
        // Built again on the same days: the same answer, from the kept fits.
        assert_eq!(rebuild(&dir, &b, &[], Some(&nifty)).unwrap(), body);
        // Fits of another version are not trusted.
        std::fs::write(dir.join(FITS), br#"{"version":0,"fits":[]}"#).unwrap();
        assert_eq!(rebuild(&dir, &b, &[], Some(&nifty)).unwrap(), body);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // 2026-12-14 is a Monday; the 25th (Christmas) is an NSE holiday.
    fn day(y: i64, m: u32, d: u32) -> IstDate {
        IstDate::from_ymd(y, m, d).unwrap()
    }

    fn head(as_of: IstDate, state: &str, mult: f64) -> Head {
        let body = format!(r#"{{"status":"ready","note":null,"asOf":{},"today":{{"state":"{state}","label":"x","probs":{{"up":0.2,"choppy":0.7,"down":0.1}},"days":3,"typicalDays":9.0,"switchWeek":0.2,"score":55,"multiplier":{mult},"headline":"h"}},"history":[[1,2.0,0.1,0.2,0.7]],"validation":null,"model":null,"multipliers":{{"up":1.0,"choppy":0.6,"down":0.3}}}}"#, as_of.utc_midnight_ms());
        Head::parse(body.as_bytes()).unwrap()
    }

    #[test]
    fn the_regime_in_force_is_the_latest_closed_days_and_not_stale() {
        let clock = NseClock::new();
        let fri = day(2026, 12, 18);
        let mon_morning = day(2026, 12, 21).at_minute(10 * 60);
        let r = in_force(Some(&head(fri, "choppy", 0.6)), mon_morning, &clock).unwrap();
        assert_eq!(r, Regime { state: RegimeState::Choppy, probability: 0.7, multiplier: 0.6 }, "Friday's report on Monday: one trading day old");
        // Three trading days old still sizes; four is stale (Mon→Thu 24th).
        assert!(in_force(Some(&head(fri, "choppy", 0.6)), day(2026, 12, 23).at_minute(600), &clock).is_ok());
        assert_eq!(in_force(Some(&head(fri, "choppy", 0.6)), day(2026, 12, 24).at_minute(600), &clock), Err(NotInForce::Stale { days: 4 }));
        // Christmas is no trading day: Monday the 21st's report is still 3 days old on Saturday the 26th... and 4 on the 28th.
        let mon = day(2026, 12, 21);
        assert!(in_force(Some(&head(mon, "up", 1.0)), day(2026, 12, 26).at_minute(600), &clock).is_ok());
        assert!(matches!(in_force(Some(&head(mon, "up", 1.0)), day(2026, 12, 28).at_minute(600), &clock), Err(NotInForce::Stale { .. })));
        // A long-gone report says how old it is.
        assert!(matches!(in_force(Some(&head(day(2026, 10, 1), "up", 1.0)), mon_morning, &clock), Err(NotInForce::Stale { days }) if days > 40));
    }

    #[test]
    fn never_a_report_of_a_day_not_yet_closed() {
        let clock = NseClock::new();
        let mon = day(2026, 12, 21);
        // Today's report during today's session (a replay of the past, or a clock off): not in force.
        assert_eq!(in_force(Some(&head(mon, "down", 0.3)), mon.at_minute(11 * 60), &clock), Err(NotInForce::Future));
        // After today's close it is today's.
        assert!(in_force(Some(&head(mon, "down", 0.3)), mon.at_minute(16 * 60), &clock).is_ok());
        // A later day's: never.
        assert_eq!(in_force(Some(&head(day(2026, 12, 22), "down", 0.3)), mon.at_minute(16 * 60), &clock), Err(NotInForce::Future));
    }

    #[test]
    fn missing_short_or_odd_reports_size_at_one() {
        let clock = NseClock::new();
        let now = day(2026, 12, 21).at_minute(600);
        assert_eq!(in_force(None, now, &clock), Err(NotInForce::Missing));
        let short = Head::parse(br#"{"status":"short","note":"needs 200 more days","asOf":1,"today":null,"history":[],"validation":null,"model":null,"multipliers":{"up":1,"choppy":0.6,"down":0.3}}"#).unwrap();
        assert_eq!(in_force(Some(&short), now, &clock), Err(NotInForce::Short));
        let fri = day(2026, 12, 18);
        for (state, m) in [("sideways", 0.6), ("up", 1.5), ("up", 0.0), ("down", -0.3)] {
            assert_eq!(in_force(Some(&head(fri, state, m)), now, &clock), Err(NotInForce::Unreadable), "{state} {m}");
        }
        assert!(Head::parse(b"not json").is_none());
        for why in [NotInForce::Missing, NotInForce::Short, NotInForce::Unreadable, NotInForce::Future, NotInForce::Stale { days: 5 }] {
            assert!(why.words().contains("(×1)"), "{why:?}");
        }
    }

    #[test]
    fn the_answer_carries_the_sizing() {
        let body = Some(Bytes::from_static(br#"{"status":"ready","today":null}"#));
        let fri = day(2026, 12, 18);
        let s = sizing_json(in_force(Some(&head(fri, "choppy", 0.6)), day(2026, 12, 21).at_minute(600), &NseClock::new()));
        let ok = answer(Caller::Owner, Some("owner"), body, Some(&s)).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&futures_body(ok)).unwrap();
        assert_eq!(v["sizing"]["regime"], serde_json::json!({"state": "choppy", "probability": 0.7, "multiplier": 0.6}));
        assert_eq!(v["status"], "ready");
        let none = sizing_json(Err(NotInForce::Stale { days: 6 }));
        assert_eq!(none["regime"], serde_json::Value::Null);
        assert!(none["note"].as_str().unwrap().contains("6 trading days old"));
    }

    fn futures_body(r: Response) -> Vec<u8> {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        rt.block_on(async { axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap().to_vec() })
    }
}
