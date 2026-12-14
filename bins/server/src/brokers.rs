//! Brokers: their settings and tokens, and `/api/broker/*`.
//!
//! A broker is set up by its environment (`TRADOOR_DHAN_CLIENT_ID`, and a
//! token in `TRADOOR_DHAN_ACCESS_TOKEN` or pasted in the UI); without it the
//! server runs as it always has. Neither the token nor the client id is ever
//! logged or answered. See docs/phase-a/design.md.
//
// WP9: the Dhan adapter (WP6) joins `Dhan` here, `PUT /api/broker/{id}/token`
// saves through `TokenStore::save`, and the status gains the feed's state,
// subscribed/max and backfill progress.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::{json, Value};
use tradoor_brokers::{dhan, DhanConfig, TokenStore};

use crate::api::{ApiError, ApiResult, AppState};

/// The most a token's body may be: a JWT is well under 2 KB.
pub const MAX_TOKEN: usize = 8 * 1024;

/// Every broker the server knows, set up or not.
pub struct Brokers {
    /// Absent when no Dhan client id was given.
    pub dhan: Option<Dhan>,
}

pub struct Dhan {
    #[allow(dead_code)] // read by the adapter, from WP6 on
    pub config: DhanConfig,
    pub tokens: TokenStore,
}

impl Brokers {
    pub fn new(dhan: Option<DhanConfig>) -> Arc<Self> {
        let dhan = dhan.map(|config| {
            let tokens = config.tokens();
            let info = tokens.info(tradoor_brokers::now_ms());
            tracing::info!(source = ?tokens.source(), valid = info.valid, expires_at = info.expires_at, "dhan configured");
            Dhan { config, tokens }
        });
        Arc::new(Self { dhan })
    }

    /// The adapter serving market data, once one is built (WP9 fills this in);
    /// the backfill polls it.
    pub fn market_data(&self) -> Option<Arc<dyn tradoor_brokers::MarketData>> {
        None
    }

    /// No broker at all.
    #[cfg(test)]
    pub fn none() -> Arc<Self> {
        Arc::new(Self { dhan: None })
    }

    pub fn status(&self, now_ms: i64) -> Value {
        let dhan = match &self.dhan {
            Some(d) => json!({
                "id": dhan::ID,
                "name": "Dhan",
                "configured": true,
                "token": d.tokens.info(now_ms),
                "tokenSource": d.tokens.source(),
                "caps": dhan::capabilities(),
                // WP9: the feed's state, subscribed/max and backfill progress.
                "feed": Value::Null,
                "subscribed": 0,
                "max": 0,
                "backfill": Value::Null,
            }),
            None => json!({ "id": dhan::ID, "name": "Dhan", "configured": false }),
        };
        json!({ "brokers": [dhan] })
    }
}

/// An answer for what a later work package fills in.
pub fn not_implemented(what: &str) -> ApiError {
    ApiError(StatusCode::NOT_IMPLEMENTED, format!("{what} is not implemented yet"))
}

/// `GET /api/broker/status`: each broker, whether it is set up, its token's
/// validity and expiry, and what it can do. Never the token or client id.
pub async fn status(State(state): State<AppState>) -> Json<Value> {
    Json(state.brokers.status(tradoor_brokers::now_ms()))
}

/// `PUT /api/broker/{id}/token`: the day's token, pasted. WP9.
pub async fn set_token(Path(_id): Path<String>) -> ApiResult<Json<Value>> {
    Err(not_implemented("setting a broker token"))
}

/// `GET /api/nse/session`: NSE's state now, its next open and close, holidays. WP2/WP9.
pub async fn nse_session() -> ApiResult<Json<Value>> {
    Err(not_implemented("the NSE session"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_without_a_broker_says_so() {
        let v = Brokers::none().status(0);
        assert_eq!(v, json!({ "brokers": [{ "id": "dhan", "name": "Dhan", "configured": false }] }));
    }

    #[test]
    fn status_shows_no_secrets() {
        let dir = std::env::temp_dir().join(format!("tradoor-server-brokers-{}", std::process::id()));
        let config = DhanConfig::new("CLIENT-1100", "not-a-jwt-SECRET", &dir).unwrap();
        let v = Brokers::new(Some(config)).status(0);
        let text = v.to_string();
        assert!(!text.contains("CLIENT-1100") && !text.contains("SECRET"), "{text}");
        let d = &v["brokers"][0];
        assert_eq!(d["configured"], true);
        assert_eq!(d["token"], json!({ "valid": false, "expiresAt": null }));
        assert_eq!(d["tokenSource"], "env");
        assert_eq!(d["caps"]["liveTicks"], true);
        assert_eq!(d["caps"]["orders"], false);
    }
}
