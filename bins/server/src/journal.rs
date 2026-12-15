//! The trade journal: Stonky's automatic journal of paper and Dhan trades
//! (`auto`, Phase D), which the top bar's **Journal** opens.
//!
//! The chart-drawn crypto journal that lived here before — every long or short
//! position drawn on a chart kept as a trade and walked against exchange
//! minutes, trades added by hand, the training account's round trips, the
//! weekly reviews — is retired: nothing writes to it or reads it any more. Its
//! tables (`journal_trade`, `journal_review`) are left as they were, so no
//! one's data is lost; what is left here reads them out once, as CSV, to the
//! browser account that owns the rows (docs/phase-d/design.md, "Top bar and
//! journal", says how to drop them later).

/// Stonky's automatic trade journal of paper and Dhan trades (Phase D).
pub mod auto;

use axum::extract::{Path, State};
use axum::http::{header, HeaderMap};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};

use crate::api::{owner, ApiError, ApiResult, AppState};
use auto::stats::{ist_time, text};

/// `GET /api/journal/legacy`: how much of the retired journal this browser's
/// account still has stored, so the new journal offers the export only then.
pub async fn legacy(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let owner = owner(&headers)?;
    let client = state.pool.get().await?;
    let row = client
        .query_one("SELECT (SELECT count(*) FROM journal_trade WHERE owner = $1), (SELECT count(*) FROM journal_review WHERE owner = $1)", &[&owner])
        .await?;
    Ok(Json(json!({ "trades": row.get::<_, i64>(0), "reviews": row.get::<_, i64>(1) })))
}

const TRADE_COLUMNS: [&str; 22] = [
    "id", "market", "side", "timeframe", "drawn_ist", "entry", "stop", "target", "risk", "qty", "leverage", "status", "opened_ist", "closed_ist", "exit", "fees", "strategy", "notes", "legs", "fills", "drawing_id", "synced_from",
];

fn num(v: Option<f64>) -> String {
    v.filter(|x| x.is_finite()).map(|x| x.to_string()).unwrap_or_default()
}

fn trades_csv(rows: &[tokio_postgres::Row]) -> String {
    let mut out = TRADE_COLUMNS.join(",");
    out.push('\n');
    for r in rows {
        // Where a synced one came from, `venue:network`; the account in it is left out.
        let synced = r.get::<_, Option<String>>(21).map(|s| s.split(':').take(2).collect::<Vec<_>>().join(":")).unwrap_or_default();
        let cells = [
            r.get::<_, i64>(0).to_string(),
            text(&r.get::<_, String>(1)),
            text(&r.get::<_, String>(2)),
            text(&r.get::<_, String>(3)),
            ist_time(Some(r.get::<_, i64>(4))),
            num(Some(r.get(5))),
            num(Some(r.get(6))),
            num(Some(r.get(7))),
            num(Some(r.get(8))),
            num(Some(r.get(9))),
            num(Some(r.get(10))),
            text(&r.get::<_, String>(11)),
            ist_time(r.get(12)),
            ist_time(r.get(13)),
            num(r.get(14)),
            num(Some(r.get(15))),
            text(&r.get::<_, String>(16)),
            text(&r.get::<_, String>(17)),
            text(&r.get::<_, Value>(18).to_string()),
            text(&r.get::<_, Value>(19).to_string()),
            r.get::<_, Option<i64>>(20).map(|d| d.to_string()).unwrap_or_default(),
            text(&synced),
        ];
        out.push_str(&cells.join(","));
        out.push('\n');
    }
    out
}

fn reviews_csv(rows: &[tokio_postgres::Row]) -> String {
    let keys = ["q1", "q2", "q3", "q4", "q5", "q6", "q7", "q8", "q9"];
    let mut out = String::from("week,saved_ist");
    for k in keys {
        out.push(',');
        out.push_str(k);
    }
    out.push('\n');
    for r in rows {
        let answers: Value = r.get(1);
        out.push_str(&text(&r.get::<_, String>(0)));
        out.push(',');
        out.push_str(&ist_time(Some(r.get::<_, i64>(2))));
        for k in keys {
            out.push(',');
            out.push_str(&text(answers.get(k).and_then(Value::as_str).unwrap_or_default()));
        }
        out.push('\n');
    }
    out
}

/// `GET /api/journal/legacy/{trades.csv | reviews.csv}`: the retired journal's
/// rows of this browser's account, as a spreadsheet; times in IST.
pub async fn legacy_csv(State(state): State<AppState>, headers: HeaderMap, Path(file): Path<String>) -> ApiResult<Response> {
    let owner = owner(&headers)?;
    let client = state.pool.get().await?;
    let body = match file.as_str() {
        "trades.csv" => {
            let rows = client
                .query(
                    "SELECT id, market, side, timeframe, start_at, entry, stop, target, risk, qty, leverage, status, opened_at, closed_at, exit, fees, strategy, notes, legs, fills, drawing_id, source
                     FROM journal_trade WHERE owner = $1 ORDER BY start_at, id",
                    &[&owner],
                )
                .await?;
            trades_csv(&rows)
        }
        "reviews.csv" => {
            let rows = client.query("SELECT week, answers, saved_at FROM journal_review WHERE owner = $1 ORDER BY week", &[&owner]).await?;
            reviews_csv(&rows)
        }
        _ => return Err(ApiError::not_found("the old journal exports trades.csv and reviews.csv")),
    };
    let name = format!("stonky-old-journal-{file}");
    Ok(([(header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()), (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")), (header::CACHE_CONTROL, "no-store".to_string())], body).into_response())
}
