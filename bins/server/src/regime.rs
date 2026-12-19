//! The market regime gauge, the server's side (crates/regime holds the model).
//!
//! After each NSE build of the stocks (bhavcopy.rs `analyse`), the breadth
//! counted day by day (screens.rs) and NIFTY 50's closes are read into the
//! model. Its monthly fits are kept in `regime-fit.json` beside the breadth, so
//! a daily build makes only a new month's fit; the report is kept in
//! `regime.json` and served, to the owner alone, at `GET /api/regime`.

use std::collections::HashMap;
use std::path::Path;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, header};
use axum::response::{IntoResponse, Response};
use tradoor_regime::{Day, Fit, Options};

use crate::api::{ApiError, ApiResult, AppState};
use crate::brokers::{Caller, caller_of, owner_only};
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
    let kept: Vec<Fit> = std::fs::read(dir.join(FITS)).ok().and_then(|b| serde_json::from_slice::<Kept>(&b).ok()).filter(|k| k.version == FITS_VERSION).map(|k| k.fits).unwrap_or_default();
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

/// The report, to the owner alone: it sits beside their trade plan.
pub fn answer(caller: Caller, account: Option<&str>, body: Option<Bytes>) -> ApiResult<Response> {
    owner_only(caller, account, "see the market regime")?;
    let body = body.ok_or_else(|| ApiError::bad_request("the market regime is not built yet: the history is still being read"))?;
    Ok(([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "private, max-age=300")], body).into_response())
}

/// `GET /api/regime`: today's regime and every out-of-sample day's, the owner's only.
pub async fn get(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    let (caller, account) = caller_of(&state, &headers).await;
    answer(caller, account.as_deref(), state.indices.nse_stocks().and_then(|s| s.regime()))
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
        assert_eq!(answer(Caller::Anonymous, None, body()).unwrap_err().0, StatusCode::UNAUTHORIZED);
        assert_eq!(answer(Caller::Account, Some("someone"), body()).unwrap_err().0, StatusCode::FORBIDDEN);
        assert_eq!(answer(Caller::Owner, None, body()).unwrap_err().0, StatusCode::UNAUTHORIZED, "the owner with no account is no one");
        let ok = answer(Caller::Owner, Some("owner"), body()).unwrap();
        assert_eq!(ok.status(), StatusCode::OK);
        assert!(ok.headers()[header::CACHE_CONTROL].to_str().unwrap().starts_with("private"), "never kept by a shared cache");
        assert_eq!(answer(Caller::Owner, Some("owner"), None).unwrap_err().0, StatusCode::BAD_REQUEST, "not built yet");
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
}
