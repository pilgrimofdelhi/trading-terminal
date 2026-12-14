//! What a broker can do, so the server plans around it instead of asking and failing.

use serde::{Serialize, Serializer};
use tradoor_core::Interval;

use crate::types::OrderKind;

/// A broker's abilities and limits.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    /// It streams ticks.
    pub live_ticks: bool,
    /// Instruments it streams at once, over all its connections.
    pub max_live: usize,
    /// Instruments one subscribe message may carry.
    pub sub_batch: usize,
    /// Its intraday history; absent when it serves none.
    pub history: Option<HistorySpec>,
    /// Funds, holdings, positions and the day's orders can be read.
    pub account_read: bool,
    /// Orders can be placed through it.
    pub orders: bool,
    pub order_kinds: Vec<OrderKind>,
    /// It lists which stocks take margin trading (MTF).
    pub mtf: bool,
    /// It is the paper broker: nothing it does reaches an exchange.
    pub paper: bool,
}

/// What intraday history a broker serves.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistorySpec {
    #[serde(serialize_with = "interval_names")]
    pub intervals: Vec<Interval>,
    /// The widest window one request may ask; adapters chunk longer ones.
    pub max_days_per_request: u32,
    /// How far back it goes.
    pub depth_days: u32,
    /// Requests a second it allows for history.
    pub per_sec: f64,
}

impl HistorySpec {
    pub fn serves(&self, interval: Interval) -> bool {
        self.intervals.contains(&interval)
    }
}

fn interval_names<S: Serializer>(intervals: &[Interval], s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(intervals.iter().map(|i| i.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intervals_serialize_by_their_names() {
        let caps = Capabilities {
            live_ticks: true,
            max_live: 1000,
            sub_batch: 100,
            history: Some(HistorySpec { intervals: vec![Interval::M1, Interval::M5], max_days_per_request: 90, depth_days: 365, per_sec: 2.0 }),
            ..Default::default()
        };
        let v = serde_json::to_value(&caps).unwrap();
        assert_eq!(v["history"]["intervals"], serde_json::json!(["1m", "5m"]));
        assert_eq!(v["maxLive"], 1000);
        assert_eq!(v["orders"], false);
        assert!(caps.history.unwrap().serves(Interval::M5));
    }
}
