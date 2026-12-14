//! Dhan (feature `dhan`). Protocol facts: docs/brokers/dhan-api.md.
//
// WP6: the adapter (`Dhan`, implementing `MarketData`, `Account` and `Orders`
// with `Orders` left `Unsupported`) goes here.

pub mod feed;
pub mod instruments;
pub mod packets;
pub mod rest;

use tradoor_core::Interval;

use crate::caps::{Capabilities, HistorySpec};

/// The broker id, in routes and paths.
pub const ID: &str = "dhan";

/// What Dhan does in Phase A: live ticks and intraday history; no account,
/// no orders. WP4-6 confirm the figures against docs/brokers/dhan-api.md.
pub fn capabilities() -> Capabilities {
    Capabilities {
        live_ticks: true,
        // 5,000 instruments a connection, up to five connections.
        max_live: 5000,
        sub_batch: 100,
        history: Some(HistorySpec {
            intervals: vec![Interval::M1, Interval::M5, Interval::M15, Interval::H1],
            max_days_per_request: 90,
            depth_days: 5 * 365,
            per_sec: 2.0,
        }),
        account_read: false,
        orders: false,
        order_kinds: Vec::new(),
        mtf: false,
        paper: false,
    }
}
