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
    /// An index future on NSE (`NSE_FNO`): a continuous front-month market.
    NseFno,
    /// An index future on BSE (`BSE_FNO`).
    BseFno,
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
    /// The exchange's total quantity resting to buy and to sell, every level
    /// (Dhan's quote: `total_buy_qty`, `total_sell_qty`), where the packet carries it.
    pub book_qty: Option<[u64; 2]>,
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
    /// Intraday (MIS); a broker's cover and bracket orders read as this.
    Intraday,
    /// Carry-forward derivatives (Dhan's `MARGIN`). Read from the account only.
    Margin,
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

/// Cash, in rupees, as the broker reports it (Dhan's `/fundlimit`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Funds {
    /// What may be spent now.
    pub available: f64,
    /// Margin in use.
    pub used: f64,
    /// Margin from pledged holdings.
    pub collateral: f64,
    pub withdrawable: f64,
    /// The limit the day started with.
    pub sod_limit: f64,
    /// Sale proceeds still to come.
    pub receivable: f64,
    /// Held back for a payout asked for.
    pub blocked_payout: f64,
}

/// Which way a position leans, as the broker reports it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PositionSide {
    Long,
    Short,
    /// Flat: bought and sold the same today.
    #[default]
    Closed,
}

/// Shares held in the demat account (and those on their way, T1), read from
/// the broker. Quantities are whole shares.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Holding {
    /// The terminal's market (`index:RELIANCE_NS`); `None` when the broker's
    /// id is not one the instrument list knows.
    pub market: Option<String>,
    /// The exchange's trading symbol, `RELIANCE`.
    pub symbol: String,
    /// `NSE`, `BSE`, or `ALL` (held, tradable on both).
    pub exchange: String,
    pub isin: Option<String>,
    /// Everything held (Dhan's `totalQty`).
    pub qty: i64,
    /// In the demat account.
    pub dp_qty: i64,
    /// Bought, not yet delivered.
    pub t1_qty: i64,
    /// Held under margin trading (MTF), and of that not yet delivered.
    pub mtf_qty: i64,
    pub mtf_t1_qty: i64,
    /// May be sold now.
    pub available_qty: i64,
    /// Pledged as collateral.
    pub collateral_qty: i64,
    /// Average cost a share.
    pub avg_price: f64,
    /// The broker's last price, where it gives one.
    pub ltp: Option<f64>,
}

/// A position of the day, open or closed, read from the broker.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Position {
    /// The terminal's market; `None` when the instrument list does not know it.
    pub market: Option<String>,
    pub symbol: String,
    /// `NSE`, `BSE`, …
    pub exchange: String,
    pub product: Product,
    pub side: PositionSide,
    /// Net quantity: negative when short.
    pub qty: i64,
    pub buy_qty: i64,
    pub sell_qty: i64,
    pub buy_avg: f64,
    pub sell_avg: f64,
    /// The position's cost a share (Dhan's `costPrice`).
    pub avg_price: f64,
    pub realised: f64,
    /// The broker's figure, at its last price.
    pub unrealised: f64,
    /// Brought from an earlier day, in part or whole.
    pub carry_forward: bool,
    /// The carried part, net (bought less sold before today).
    pub carry_qty: i64,
    /// Today's buying and selling: quantities and values in rupees.
    pub day_buy_qty: i64,
    pub day_sell_qty: i64,
    pub day_buy_value: f64,
    pub day_sell_value: f64,
}

impl Position {
    /// A position of `qty` at `avg_price`, everything else empty: for
    /// brokers that know no more (the paper broker) and for tests.
    pub fn simple(market: impl Into<String>, product: Product, qty: i64, avg_price: f64, realised: f64) -> Self {
        let market = market.into();
        let symbol = market.trim_start_matches("index:").to_string();
        let side = match qty {
            q if q > 0 => PositionSide::Long,
            q if q < 0 => PositionSide::Short,
            _ => PositionSide::Closed,
        };
        let (buy_qty, sell_qty) = if qty >= 0 { (qty, 0) } else { (0, -qty) };
        Self {
            market: Some(market),
            symbol,
            exchange: "NSE".into(),
            product,
            side,
            qty,
            buy_qty,
            sell_qty,
            buy_avg: if qty > 0 { avg_price } else { 0.0 },
            sell_avg: if qty < 0 { avg_price } else { 0.0 },
            avg_price,
            realised,
            unrealised: 0.0,
            carry_forward: false,
            carry_qty: 0,
            day_buy_qty: buy_qty,
            day_sell_qty: sell_qty,
            day_buy_value: buy_qty as f64 * avg_price,
            day_sell_value: sell_qty as f64 * avg_price,
        }
    }
}

/// An order of the day as the broker's order book has it (any platform's:
/// the broker's app and web too), read only.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookOrder {
    pub id: String,
    pub market: Option<String>,
    pub symbol: String,
    pub exchange: String,
    pub side: Side,
    pub qty: i64,
    pub filled_qty: i64,
    pub remaining_qty: i64,
    pub price: f64,
    pub trigger_price: f64,
    pub avg_price: f64,
    /// `None` for a kind not mapped here.
    pub kind: Option<OrderKind>,
    pub product: Product,
    /// `DAY`, `IOC`, … as the broker says it.
    pub validity: String,
    /// Lower case: `pending` (in transit), `open`, `partial`, `traded`,
    /// `cancelled`, `rejected`, `expired`, `triggered`, `closed`, or the
    /// broker's own word, lower-cased.
    pub status: String,
    /// Placed and last changed, epoch ms.
    pub time_ms: Option<i64>,
    pub updated_ms: Option<i64>,
    /// Why it was rejected, in the broker's words.
    pub error: Option<String>,
    /// The placer's tag (Dhan's `correlationId`).
    pub tag: Option<String>,
}

/// One execution of the day, read from the broker's trade book.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Trade {
    /// The exchange's trade id: unique per execution.
    pub id: String,
    pub order_id: String,
    pub market: Option<String>,
    pub symbol: String,
    pub exchange: String,
    pub side: Side,
    pub qty: i64,
    pub price: f64,
    pub product: Product,
    /// Epoch ms; `None` when the broker gave no time it could be read from.
    pub time_ms: Option<i64>,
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
