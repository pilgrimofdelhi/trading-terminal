//! Time-of-day relative volume, and `GET /api/rvol?markets=`.
//
// WP12: fill in.
#![allow(dead_code)]

use std::path::Path;
use std::sync::Arc;

use axum::Json;
use serde_json::Value;

use crate::api::ApiResult;
use crate::brokers::not_implemented;
use crate::intraday::Intraday;
use crate::live::LiveHub;

pub struct Rvol {}

impl Rvol {
    pub fn start(_live: Option<Arc<LiveHub>>, _intraday: &Arc<Intraday>, _data_dir: &Path) -> Arc<Self> {
        Arc::new(Self {})
    }
}

/// `GET /api/rvol?markets=`: `{asOf, rows:{SYM:{rvol, cumVol, expected, slot, days}}}`.
pub async fn rows() -> ApiResult<Json<Value>> {
    Err(not_implemented("relative volume"))
}
