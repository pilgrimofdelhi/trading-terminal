//! What every broker speaks: instruments, ticks, feed state, token state and
//! the shape of an order. Nothing here talks to a broker.

use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// A broker's own name for an instrument, e.g. Dhan's `"NSE_EQ:2885"`
/// (exchange segment and security id). Only its adapter reads inside it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct InstrumentId(pub String);

impl InstrumentId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for InstrumentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for InstrumentId {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

/// Where an instrument trades. BSE-only stocks get no live feed in Phase A.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Segment {
    NseEq,
    BseEq,
    Index,
}

/// One tradable thing as a broker lists it, tied to the market the terminal
/// already knows it by.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Instrument {
    pub id: InstrumentId,
    /// The terminal's market, e.g. `"index:RELIANCE_NS"`.
    pub market: String,
    pub segment: Segment,
    /// The exchange's trading symbol, e.g. `"RELIANCE"`.
    pub ticker: String,
    pub isin: Option<String>,
    /// Tick size, in rupees.
    pub tick: f64,
    pub lot: u32,
    /// The day's price band (circuit limits) where the broker's list gives it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<PriceLimits>,
}

/// A stock's price limits for one session, in rupees, as a broker's daily
/// list gives them (Dhan's `SM_UPPER_LIMIT`, `SM_LOWER_LIMIT`, `SM_FREEZE_QTY`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceLimits {
    pub upper: f64,
    pub lower: f64,
    /// The largest quantity one order may ask; `None` where none is set (BSE's `-1`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freeze_qty: Option<u64>,
}

/// One trade print (or quote update) from a live feed.
#[derive(Clone, Debug, PartialEq)]
pub struct Tick {
    /// The terminal's market, shared between ticks of one instrument.
    pub market: Arc<str>,
    /// Last traded price.
    pub ltp: f64,
    /// Last traded quantity.
    pub ltq: u32,
    /// Last trade time, epoch milliseconds UTC.
    pub ltt_ms: i64,
    /// The day's volume so far; a bar's volume is the difference between ticks.
    pub cum_volume: u64,
    /// The day's open, high and low, where the packet carries them.
    pub day_ohl: Option<[f64; 3]>,
    pub prev_close: Option<f64>,
    /// Average traded price of the day.
    pub atp: Option<f64>,
    /// Rising per market within a connection: a kline's `lastTradeId`.
    pub seq: u64,
}

/// What a live feed sends.
#[derive(Clone, Debug, PartialEq)]
pub enum FeedEvent {
    Tick(Tick),
    Status(FeedStatus),
}

/// The state of a broker's live feed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum FeedStatus {
    Connecting,
    #[serde(rename_all = "camelCase")]
    Live { subscribed: usize },
    #[serde(rename_all = "camelCase")]
    Down { reason: String, retry_in_ms: i64 },
    /// The token was refused or ran out: nothing more until a new one is set.
    AuthExpired,
}

/// What is known of a broker's access token, without the token.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenInfo {
    /// There is a token and it has not run out.
    pub valid: bool,
    /// When it runs out, epoch milliseconds UTC, when that can be read.
    pub expires_at: Option<i64>,
}

impl TokenInfo {
    /// No token at all.
    pub const NONE: TokenInfo = TokenInfo { valid: false, expires_at: None };

    /// Whether it runs out within `within_ms` of `now_ms` (or already has).
    pub fn expires_within(&self, now_ms: i64, within_ms: i64) -> bool {
        !self.valid || self.expires_at.is_some_and(|at| at - now_ms <= within_ms)
    }
}

/// A credential: shown as `***` by `Debug` and never serialized, so it cannot
/// end up in a log or an answer by accident. Read it with [`Secret::expose`].
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(***)")
    }
}

impl From<String> for Secret {
    fn from(s: String) -> Self {
        Self(s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    Buy,
    Sell,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OrderKind {
    Market,
    Limit,
    /// Stop-loss limit: a limit order placed once `trigger` trades.
    Sl,
    /// Stop-loss market.
    SlM,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Product {
    /// Delivery.
    Cnc,
    Intraday,
    /// Margin trading facility.
    Mtf,
}

/// An order to place. Nothing in Phase A places one with a broker: Dhan's
/// [`crate::Orders`] answers `Unsupported`; the paper broker fills them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderRequest {
    pub market: String,
    pub side: Side,
    pub qty: u32,
    pub kind: OrderKind,
    pub product: Product,
    /// For `Limit` and `Sl`.
    pub price: Option<f64>,
    /// For `Sl` and `SlM`.
    pub trigger: Option<f64>,
    /// The caller's idempotency key: the same tag twice is one order.
    pub tag: String,
}

/// A change to a resting order; `None` keeps what it was.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderModify {
    pub qty: Option<u32>,
    pub kind: Option<OrderKind>,
    pub price: Option<f64>,
    pub trigger: Option<f64>,
}

/// A broker's id for an order.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OrderId(pub String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OrderStatus {
    Pending,
    Open,
    PartiallyFilled,
    Filled,
    Cancelled,
    Rejected,
}

/// An order as the broker has it now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderState {
    pub id: OrderId,
    pub request: OrderRequest,
    pub status: OrderStatus,
    pub filled_qty: u32,
    pub avg_price: Option<f64>,
    /// The broker's reason, for a rejection.
    pub message: Option<String>,
    pub updated_ms: i64,
}

/// One execution.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fill {
    pub order_id: OrderId,
    pub market: String,
    pub side: Side,
    pub qty: u32,
    pub price: f64,
    pub time_ms: i64,
}

/// Cash, in rupees. Phase B fills in what the broker reports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Funds {
    pub available: f64,
    pub used: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Holding {
    pub market: String,
    pub qty: u32,
    pub avg_price: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Position {
    pub market: String,
    pub product: Product,
    /// Negative when short.
    pub qty: i64,
    pub avg_price: f64,
    pub realised: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_never_shows_in_debug() {
        let s = Secret::new("eyJhbGciOi.very-secret.sig");
        let shown = format!("{s:?} {:?}", Some(&s));
        assert!(!shown.contains("secret.sig"), "{shown}");
        assert_eq!(s.expose(), "eyJhbGciOi.very-secret.sig");
    }

    #[test]
    fn feed_status_serializes_with_a_state_tag() {
        let v = serde_json::to_value(FeedStatus::Down { reason: "eof".into(), retry_in_ms: 2000 }).unwrap();
        assert_eq!(v, serde_json::json!({ "state": "down", "reason": "eof", "retryInMs": 2000 }));
        let v = serde_json::to_value(FeedStatus::Live { subscribed: 3 }).unwrap();
        assert_eq!(v, serde_json::json!({ "state": "live", "subscribed": 3 }));
    }

    #[test]
    fn token_info_says_when_it_runs_out() {
        let t = TokenInfo { valid: true, expires_at: Some(10_000) };
        assert!(!t.expires_within(0, 5_000));
        assert!(t.expires_within(6_000, 5_000));
        assert!(TokenInfo::NONE.expires_within(0, 0));
        assert_eq!(serde_json::to_value(t).unwrap(), serde_json::json!({ "valid": true, "expiresAt": 10_000 }));
    }
}
