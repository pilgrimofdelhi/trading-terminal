//! The overnight intraday history download: the turnover universe's 5m bars,
//! resumable, within the broker's allowance.
//
// WP11: fill in.

use std::path::Path;
use std::sync::Arc;

use crate::brokers::Brokers;
use crate::indices::Indices;
use crate::intraday::Intraday;

/// Stocks kept in intraday history by default (`TRADOOR_INTRADAY_UNIVERSE`).
pub const DEFAULT_UNIVERSE: usize = 1500;

/// Starts the nightly backfill when a broker serves history; nothing otherwise.
pub fn start(_brokers: &Arc<Brokers>, _intraday: &Arc<Intraday>, _indices: &Arc<Indices>, _data_dir: &Path, _universe: usize) {}
