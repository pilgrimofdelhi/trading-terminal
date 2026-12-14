//! LiveHub: the broker's feed made into today's bars and last prices, and the
//! planner choosing which markets stream (docs/phase-a/design.md, (c)).
//
// WP9: fill in. Until then there is no hub and nothing streams.
#![allow(dead_code)]

use std::sync::Arc;

use crate::brokers::Brokers;
use crate::indices::Indices;
use crate::intraday::Intraday;
use crate::notify::Notifier;

/// Markets streamed at once by default (`TRADOOR_LIVE_MAX`).
pub const DEFAULT_MAX: usize = 1000;

pub struct LiveHub {}

impl LiveHub {
    /// The hub, when a broker with a live feed is set up; `max` caps the
    /// markets streamed (`min(max, caps.max_live)`).
    pub fn start(_brokers: &Arc<Brokers>, _intraday: &Arc<Intraday>, _indices: &Arc<Indices>, _work: deadpool_postgres::Pool, _notify: Option<Arc<Notifier>>, _max: usize) -> Option<Arc<Self>> {
        None
    }
}
