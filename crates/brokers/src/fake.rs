//! FakeBroker (feature `fake`): scripted instruments and history, and a channel
//! to push feed events through, for tests of this crate and of the server. It
//! reads no network. `Account` answers what is scripted with `with_account`
//! (`Unsupported` until then); `Orders` keeps its `Unsupported` defaults.

use std::collections::HashMap;
use std::sync::Mutex;

use tokio::sync::mpsc;
use tradoor_core::{Candle, Interval};

use crate::caps::{Capabilities, HistorySpec};
use crate::config::token_info;
use crate::error::{BrokerError, Result};
use crate::traits::{Account, BoxFuture, Broker, MarketData, Orders};
use crate::types::{BookOrder, FeedEvent, Funds, Holding, Instrument, InstrumentId, Position, Secret, TokenInfo, Trade};

/// How many events wait in the feed's channel before `push` waits.
pub const CHANNEL: usize = 4096;

pub struct FakeBroker {
    caps: Capabilities,
    instruments: Vec<Instrument>,
    history: HashMap<(InstrumentId, Interval), Vec<Candle>>,
    token: Mutex<TokenInfo>,
    wanted: Mutex<Vec<InstrumentId>>,
    sender: mpsc::Sender<FeedEvent>,
    receiver: Mutex<Option<mpsc::Receiver<FeedEvent>>>,
    /// Each history request, as asked: instrument, interval, from, to.
    calls: Mutex<Vec<(InstrumentId, Interval, i64, i64)>>,
    /// What `renew_token` answers, in order; the last repeats. Empty: `Unsupported`.
    renewals: Mutex<Vec<Result<TokenInfo>>>,
    renew_calls: Mutex<usize>,
    account: Mutex<Option<FakeAccount>>,
    /// Each account read, by name (`"funds"`, `"positions"`, …), in order.
    account_calls: Mutex<Vec<&'static str>>,
}

/// What the fake's `Account` answers. With `error` set, every read fails with it.
#[derive(Clone, Debug, Default)]
pub struct FakeAccount {
    pub funds: Funds,
    pub holdings: Vec<Holding>,
    pub positions: Vec<Position>,
    pub orders: Vec<BookOrder>,
    pub trades: Vec<Trade>,
    pub error: Option<BrokerError>,
}

impl Default for FakeBroker {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeBroker {
    /// No instruments, no history, a valid token with no expiry; live ticks and
    /// 1m/5m history in its capabilities.
    pub fn new() -> Self {
        let (sender, receiver) = mpsc::channel(CHANNEL);
        Self {
            caps: Capabilities {
                live_ticks: true,
                max_live: 1000,
                sub_batch: 100,
                history: Some(HistorySpec { intervals: vec![Interval::M1, Interval::M5], max_days_per_request: 90, depth_days: 365, per_sec: 100.0 }),
                ..Default::default()
            },
            instruments: Vec::new(),
            history: HashMap::new(),
            token: Mutex::new(TokenInfo { valid: true, expires_at: None }),
            wanted: Mutex::new(Vec::new()),
            sender,
            receiver: Mutex::new(Some(receiver)),
            calls: Mutex::new(Vec::new()),
            renewals: Mutex::new(Vec::new()),
            renew_calls: Mutex::new(0),
            account: Mutex::new(None),
            account_calls: Mutex::new(Vec::new()),
        }
    }

    /// The account its `Account` reads answer.
    pub fn with_account(self, account: FakeAccount) -> Self {
        self.set_account(account);
        self
    }

    /// Changes what the account reads answer from now on.
    pub fn set_account(&self, account: FakeAccount) {
        *self.account.lock().unwrap() = Some(account);
    }

    /// The account reads made so far, by name, in order.
    pub fn account_calls(&self) -> Vec<&'static str> {
        self.account_calls.lock().unwrap().clone()
    }

    fn read<T>(&self, what: &'static str, f: impl FnOnce(&FakeAccount) -> T) -> Result<T> {
        self.account_calls.lock().unwrap().push(what);
        let account = self.account.lock().unwrap();
        let a = account.as_ref().ok_or(BrokerError::Unsupported(what))?;
        match &a.error {
            Some(e) => Err(e.clone()),
            None => Ok(f(a)),
        }
    }

    /// What `renew_token` answers, in order, the last repeating. An `Ok` becomes the token in use.
    pub fn with_renewals(self, answers: Vec<Result<TokenInfo>>) -> Self {
        *self.renewals.lock().unwrap() = answers;
        self
    }

    /// How many times `renew_token` was called.
    pub fn renew_calls(&self) -> usize {
        *self.renew_calls.lock().unwrap()
    }

    pub fn with_caps(mut self, caps: Capabilities) -> Self {
        self.caps = caps;
        self
    }

    pub fn with_instruments(mut self, instruments: Vec<Instrument>) -> Self {
        self.instruments = instruments;
        self
    }

    /// Bars served for `id` at `interval`, in any order.
    pub fn with_history(mut self, id: InstrumentId, interval: Interval, mut candles: Vec<Candle>) -> Self {
        candles.sort_by_key(|c| c.open_time);
        self.history.insert((id, interval), candles);
        self
    }

    pub fn with_token(self, info: TokenInfo) -> Self {
        *self.token.lock().unwrap() = info;
        self
    }

    /// A sender for the feed's events, to script ticks and state changes.
    pub fn sender(&self) -> mpsc::Sender<FeedEvent> {
        self.sender.clone()
    }

    /// Sends one feed event; waits while the channel is full.
    pub async fn push(&self, event: FeedEvent) {
        let _ = self.sender.send(event).await;
    }

    /// What the last `set_wanted` asked for.
    pub fn wanted(&self) -> Vec<InstrumentId> {
        self.wanted.lock().unwrap().clone()
    }

    /// The history requests made so far.
    pub fn history_calls(&self) -> Vec<(InstrumentId, Interval, i64, i64)> {
        self.calls.lock().unwrap().clone()
    }
}

impl Broker for FakeBroker {
    fn id(&self) -> &'static str {
        "fake"
    }

    fn caps(&self) -> &Capabilities {
        &self.caps
    }

    fn token(&self) -> TokenInfo {
        *self.token.lock().unwrap()
    }

    fn set_token(&self, token: Secret) -> Result<TokenInfo> {
        let info = token_info(&token, crate::now_ms());
        if !info.valid {
            return Err(BrokerError::Config("that access token is not valid".into()));
        }
        *self.token.lock().unwrap() = info;
        Ok(info)
    }

    fn renew_token(&self) -> BoxFuture<'_, Result<TokenInfo>> {
        Box::pin(async move {
            *self.renew_calls.lock().unwrap() += 1;
            let answer = {
                let mut answers = self.renewals.lock().unwrap();
                match answers.len() {
                    0 => Err(BrokerError::Unsupported("renewing the token")),
                    1 => answers[0].clone(),
                    _ => answers.remove(0),
                }
            };
            if let Ok(info) = &answer {
                *self.token.lock().unwrap() = *info;
            }
            answer
        })
    }
}

impl MarketData for FakeBroker {
    fn instruments(&self) -> BoxFuture<'_, Result<Vec<Instrument>>> {
        Box::pin(async move { Ok(self.instruments.clone()) })
    }

    fn resolve(&self, market: &str) -> Option<Instrument> {
        self.instruments.iter().find(|i| i.market == market).cloned()
    }

    fn set_wanted(&self, ids: &[InstrumentId]) {
        *self.wanted.lock().unwrap() = ids.to_vec();
    }

    fn events(&self) -> Option<mpsc::Receiver<FeedEvent>> {
        self.receiver.lock().unwrap().take()
    }

    fn history<'a>(&'a self, instrument: &'a Instrument, interval: Interval, from_ms: i64, to_ms: i64) -> BoxFuture<'a, Result<Vec<Candle>>> {
        Box::pin(async move {
            self.calls.lock().unwrap().push((instrument.id.clone(), interval, from_ms, to_ms));
            if !self.caps.history.as_ref().is_some_and(|h| h.serves(interval)) {
                return Err(BrokerError::Unsupported("this interval"));
            }
            let Some(bars) = self.history.get(&(instrument.id.clone(), interval)) else {
                return Err(BrokerError::NotFound(instrument.id.to_string()));
            };
            Ok(bars.iter().filter(|c| c.open_time >= from_ms && c.open_time < to_ms).copied().collect())
        })
    }
}

impl Account for FakeBroker {
    fn funds(&self) -> BoxFuture<'_, Result<Funds>> {
        Box::pin(async move { self.read("funds", |a| a.funds) })
    }
    fn holdings(&self) -> BoxFuture<'_, Result<Vec<Holding>>> {
        Box::pin(async move { self.read("holdings", |a| a.holdings.clone()) })
    }
    fn positions(&self) -> BoxFuture<'_, Result<Vec<Position>>> {
        Box::pin(async move { self.read("positions", |a| a.positions.clone()) })
    }
    fn orders_today(&self) -> BoxFuture<'_, Result<Vec<BookOrder>>> {
        Box::pin(async move { self.read("orders", |a| a.orders.clone()) })
    }
    fn trades_today(&self) -> BoxFuture<'_, Result<Vec<Trade>>> {
        Box::pin(async move { self.read("trades", |a| a.trades.clone()) })
    }
}
impl Orders for FakeBroker {}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::traits::Adapter;
    use crate::types::{FeedStatus, OrderId, OrderKind, OrderRequest, Product, Segment, Side, Tick};

    fn reliance() -> Instrument {
        Instrument {
            id: InstrumentId::new("NSE_EQ:2885"),
            market: "index:RELIANCE_NS".into(),
            segment: Segment::NseEq,
            ticker: "RELIANCE".into(),
            isin: Some("INE002A01018".into()),
            tick: 0.1,
            lot: 1,
            limits: None,
        }
    }

    fn bar(open_time: i64) -> Candle {
        Candle { open_time, open: 1.0, high: 2.0, low: 0.5, close: 1.5, volume: 10.0, ..Default::default() }
    }

    fn broker() -> Arc<dyn Adapter> {
        Arc::new(FakeBroker::new().with_instruments(vec![reliance()]).with_history(reliance().id, Interval::M5, vec![bar(600_000), bar(0), bar(300_000)]))
    }

    #[tokio::test]
    async fn market_data_through_the_trait_object() {
        let b = broker();
        let md: Arc<dyn MarketData> = b.clone();
        assert_eq!(md.id(), "fake");
        assert!(md.caps().live_ticks);
        assert_eq!(md.instruments().await.unwrap(), vec![reliance()]);
        assert_eq!(md.resolve("index:RELIANCE_NS").map(|i| i.ticker), Some("RELIANCE".into()));
        assert!(md.resolve("index:NOPE_NS").is_none());

        let r = reliance();
        let bars = md.history(&r, Interval::M5, 0, 600_000).await.unwrap();
        assert_eq!(bars.iter().map(|c| c.open_time).collect::<Vec<_>>(), vec![0, 300_000], "oldest first, `to` excluded");
        assert_eq!(md.history(&r, Interval::H1, 0, 1).await, Err(BrokerError::Unsupported("this interval")));
        let mut other = reliance();
        other.id = InstrumentId::new("NSE_EQ:1");
        assert!(matches!(md.history(&other, Interval::M5, 0, 1).await, Err(BrokerError::NotFound(_))));
    }

    #[tokio::test]
    async fn the_feed_is_taken_once_and_carries_what_is_pushed() {
        let fake = Arc::new(FakeBroker::new());
        let md: Arc<dyn MarketData> = fake.clone();
        let mut rx = md.events().expect("first take");
        assert!(md.events().is_none(), "taken once");

        md.set_wanted(&[InstrumentId::new("NSE_EQ:2885"), InstrumentId::new("IDX_I:13")]);
        assert_eq!(fake.wanted().len(), 2);

        fake.push(FeedEvent::Status(FeedStatus::Live { subscribed: 2 })).await;
        let tick = Tick { market: "index:RELIANCE_NS".into(), ltp: 1400.5, ltq: 10, ltt_ms: 1, cum_volume: 10, day_ohl: None, prev_close: None, atp: None, seq: 1, book_qty: None };
        fake.sender().send(FeedEvent::Tick(tick.clone())).await.unwrap();
        assert_eq!(rx.recv().await, Some(FeedEvent::Status(FeedStatus::Live { subscribed: 2 })));
        assert_eq!(rx.recv().await, Some(FeedEvent::Tick(tick)));
    }

    #[tokio::test]
    async fn the_account_answers_what_is_scripted() {
        let fake = Arc::new(FakeBroker::new().with_account(FakeAccount { funds: Funds { available: 5.0, ..Funds::default() }, ..FakeAccount::default() }));
        let account: Arc<dyn Account> = fake.clone();
        assert_eq!(account.funds().await.unwrap().available, 5.0);
        assert!(account.positions().await.unwrap().is_empty());
        fake.set_account(FakeAccount { error: Some(BrokerError::Auth { expired: true }), ..FakeAccount::default() });
        assert_eq!(account.trades_today().await, Err(BrokerError::Auth { expired: true }));
        assert_eq!(fake.account_calls(), vec!["funds", "positions", "trades"]);
    }

    #[tokio::test]
    async fn account_and_orders_are_unsupported() {
        let b = broker();
        let account: Arc<dyn Account> = b.clone();
        assert_eq!(account.funds().await, Err(BrokerError::Unsupported("funds")));
        assert!(matches!(account.positions().await, Err(BrokerError::Unsupported(_))));
        let orders: Arc<dyn Orders> = b.clone();
        let req = OrderRequest { market: "index:RELIANCE_NS".into(), side: Side::Buy, qty: 1, kind: OrderKind::Market, product: Product::Cnc, price: None, trigger: None, tag: "t1".into() };
        assert!(matches!(orders.place(req).await, Err(BrokerError::Unsupported(_))));
        assert!(matches!(orders.cancel(&OrderId("1".into())).await, Err(BrokerError::Unsupported(_))));
    }

    #[test]
    fn a_token_is_taken_only_when_valid() {
        let b = FakeBroker::new().with_token(TokenInfo::NONE);
        assert!(!b.token().valid);
        assert!(b.set_token(Secret::new("junk")).is_err());
        let good = crate::config::tests::jwt(&format!(r#"{{"exp":{}}}"#, crate::now_ms() / 1000 + 3600));
        let info = b.set_token(Secret::new(good)).unwrap();
        assert!(info.valid && info.expires_at.is_some());
        assert_eq!(b.token(), info);
    }
}
