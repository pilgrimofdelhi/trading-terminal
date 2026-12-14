//! The intraday store: 1m and 5m bars under `{data}/series/index/{SYM}/`, and
//! serving them with today's live bars, folded on IST anchors.
//
// WP7: fill in; indices.rs routes `_NS` intraday candles here.
#![allow(dead_code)]

use std::path::Path;
use std::sync::Arc;

pub struct Intraday {}

impl Intraday {
    pub fn open(_data_dir: &Path) -> Arc<Self> {
        Arc::new(Self {})
    }
}
