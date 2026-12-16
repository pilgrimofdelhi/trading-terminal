//! tradoor-brokers — brokers behind one set of traits.
//!
//! A broker is market data first ([`MarketData`]: instruments, a live feed of
//! ticks, intraday history), then an account to read ([`Account`]) and orders
//! ([`Orders`]). Each adapter says what it can do in its [`Capabilities`]; what
//! it cannot do answers [`BrokerError::Unsupported`]. The server's LiveHub,
//! intraday store and RVol read the traits only, never an adapter.
//!
//! Adapters sit behind cargo features: `dhan` (default), and `fake` for tests.
//! This crate has no axum in it and places no orders.
//!
//! The design is docs/phase-a/design.md; Dhan's protocol facts are in
//! docs/brokers/dhan-api.md.
#![forbid(unsafe_code)]

pub mod bars;
pub mod caps;
pub mod clock;
pub mod config;
pub mod error;
pub mod order_model;
pub mod paper;
pub mod replay;
pub mod rvol;
pub mod traits;
pub mod types;

#[cfg(feature = "dhan")]
pub mod dhan;
#[cfg(feature = "dhan")]
pub use dhan::Dhan;
#[cfg(feature = "fake")]
pub mod fake;

pub use bars::{BarsConfig, TickAggregator};
pub use caps::{Capabilities, HistorySpec};
pub use clock::{IstDate, NseClock, SessionState};
pub use config::{DhanConfig, DhanUrls, TokenSource, TokenStore};
pub use error::{BrokerError, Result};
pub use rvol::{RvolBaseline, RvolReading};
pub use traits::{Account, Adapter, BoxFuture, Broker, MarketData, Orders, PriceSource};
pub use types::{
    BookOrder, Fill, FeedEvent, FeedStatus, Funds, Holding, Instrument, InstrumentId, OrderId, OrderKind, OrderModify, OrderRequest, OrderState, OrderStatus, Position, PositionSide,
    PriceLimits, Product, Secret, Segment, Side, Tick, TokenInfo, Trade,
};

/// Re-exported so adapters and callers name one `Candle` and one `Interval`.
pub use tradoor_core::{Candle, Interval};

/// Now, as epoch milliseconds UTC. Functions here take `now_ms` instead of
/// reading the clock, so they can be tested; callers pass this.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}
