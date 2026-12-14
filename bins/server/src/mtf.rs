//! The MTF (margin trading) eligibility list: `GET /api/mtf` and
//! `POST /api/mtf/upload` (CSV).
//
// WP13: fill in.
#![allow(dead_code)]

use std::path::Path;
use std::sync::Arc;

use axum::Json;
use serde_json::Value;

use crate::api::ApiResult;
use crate::brokers::not_implemented;
use crate::dns::Doh;

/// The most an uploaded list may be.
pub const MAX_UPLOAD: usize = 4 * 1024 * 1024;

pub struct Mtf {}

impl Mtf {
    pub fn open(_data_dir: &Path, _doh: &Arc<Doh>) -> Arc<Self> {
        Arc::new(Self {})
    }
}

/// `GET /api/mtf`: `{asOf, source, stocks:{SYM:{leverage?}}}`.
pub async fn current() -> ApiResult<Json<Value>> {
    Err(not_implemented("the MTF list"))
}

/// `POST /api/mtf/upload`: a broker's MTF list as CSV.
pub async fn upload() -> ApiResult<Json<Value>> {
    Err(not_implemented("uploading the MTF list"))
}
