//! `GET /api/live/ws`: live klines and trades for a signed-in browser.
//! In: `{"op":"sub"|"unsub","topics":[…]}`; out: `{"k":…}`, `{"t":…}`, `{"s":state}`.
//
// WP10: fill in.

use axum::Json;
use serde_json::Value;

use crate::api::ApiResult;
use crate::brokers::not_implemented;

pub async fn ws() -> ApiResult<Json<Value>> {
    Err(not_implemented("the live stream"))
}
