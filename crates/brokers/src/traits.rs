//! The traits the server reads brokers through. All are object safe: the
//! server holds `Arc<dyn Adapter>` and upcasts to the part it needs.

use tokio::sync::mpsc;
use tradoor_core::{Candle, Interval};

use crate::caps::Capabilities;
use crate::error::{BrokerError, Result};
use crate::types::{BookOrder, FeedEvent, Funds, Holding, Instrument, InstrumentId, OrderId, OrderModify, OrderRequest, OrderState, Position, Secret, TokenInfo, Trade};

/// A boxed future, so the traits stay object safe.
pub type BoxFuture<'a, T> = futures_util::future::BoxFuture<'a, T>;

fn unsupported<'a, T: Send + 'a>(what: &'static str) -> BoxFuture<'a, Result<T>> {
    Box::pin(async move { Err(BrokerError::Unsupported(what)) })
}

/// Any broker: who it is, what it can do, and its access token.
pub trait Broker: Send + Sync {
    /// Short and stable, used in routes and paths: `"dhan"`.
    fn id(&self) -> &'static str;
    fn caps(&self) -> &Capabilities;
    /// What is known of the token in use, never the token.
    fn token(&self) -> TokenInfo;
    /// A new token (pasted daily). Saved where the adapter keeps it; a feed
    /// down for `AuthExpired` reconnects with it.
    fn set_token(&self, token: Secret) -> Result<TokenInfo>;
    /// Trades the token in use, while still valid, for a fresh one from the
    /// broker, saved and used from now on as a pasted one is. `Unsupported`
    /// by default.
    fn renew_token(&self) -> BoxFuture<'_, Result<TokenInfo>> {
        unsupported("renewing the token")
    }
}

/// Instruments, a live feed and intraday history.
pub trait MarketData: Broker {
    /// Every instrument the broker lists. Fetched about once a day.
    fn instruments(&self) -> BoxFuture<'_, Result<Vec<Instrument>>>;
    /// The instrument of a terminal market (`"index:RELIANCE_NS"`), from the
    /// list last fetched.
    fn resolve(&self, market: &str) -> Option<Instrument>;
    /// The day (`YYYYMMDD`, IST) of the list `resolve` reads, where the
    /// broker's list is a daily one: its instruments' `limits` are that day's.
    fn list_day(&self) -> Option<String> {
        None
    }
    /// The instruments the feed should stream, all of them, replacing the last
    /// set. The adapter subscribes the difference, and everything again after
    /// a reconnect.
    fn set_wanted(&self, ids: &[InstrumentId]);
    /// The feed's ticks and state. Taken once, by the LiveHub: `None` after.
    fn events(&self) -> Option<mpsc::Receiver<FeedEvent>>;
    /// Bars of `interval` opening in `[from_ms, to_ms)`, oldest first. The
    /// adapter splits a window wider than one request may ask.
    fn history<'a>(&'a self, instrument: &'a Instrument, interval: Interval, from_ms: i64, to_ms: i64) -> BoxFuture<'a, Result<Vec<Candle>>>;
}

/// The account, read only (Phase B): nothing here changes anything at the
/// broker. Every method defaults to `Unsupported`.
pub trait Account: Broker {
    fn funds(&self) -> BoxFuture<'_, Result<Funds>> {
        unsupported("funds")
    }
    fn holdings(&self) -> BoxFuture<'_, Result<Vec<Holding>>> {
        unsupported("holdings")
    }
    fn positions(&self) -> BoxFuture<'_, Result<Vec<Position>>> {
        unsupported("positions")
    }
    /// The day's order book, every platform's orders.
    fn orders_today(&self) -> BoxFuture<'_, Result<Vec<BookOrder>>> {
        unsupported("orders")
    }
    /// The day's trade book.
    fn trades_today(&self) -> BoxFuture<'_, Result<Vec<Trade>>> {
        unsupported("trades")
    }
}

/// Orders. Every method defaults to `Unsupported`; Dhan keeps the defaults
/// until Phase E, and only the paper broker fills anything before then.
pub trait Orders: Broker {
    fn place(&self, _order: OrderRequest) -> BoxFuture<'_, Result<OrderState>> {
        unsupported("placing orders")
    }
    fn modify<'a>(&'a self, _id: &'a OrderId, _change: OrderModify) -> BoxFuture<'a, Result<OrderState>> {
        unsupported("modifying orders")
    }
    fn cancel<'a>(&'a self, _id: &'a OrderId) -> BoxFuture<'a, Result<OrderState>> {
        unsupported("cancelling orders")
    }
    fn status<'a>(&'a self, _id: &'a OrderId) -> BoxFuture<'a, Result<OrderState>> {
        unsupported("order status")
    }
}

/// A whole adapter, as the server holds it: `Arc<dyn Adapter>` upcasts to
/// `Arc<dyn MarketData>`, `Arc<dyn Account>` or `Arc<dyn Orders>`.
pub trait Adapter: MarketData + Account + Orders {}

impl<T: MarketData + Account + Orders + ?Sized> Adapter for T {}

/// The last price of a market and its time (epoch ms). The LiveHub implements
/// it; the paper broker fills against it.
pub trait PriceSource: Send + Sync {
    fn last(&self, market: &str) -> Option<(f64, i64)>;
}
