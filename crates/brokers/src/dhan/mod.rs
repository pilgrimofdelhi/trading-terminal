//! Dhan (feature `dhan`). Protocol facts: docs/brokers/dhan-api.md.
//!
//! [`Dhan`] implements `MarketData`: the instrument list ([`instruments`]),
//! the live feed ([`feed`], [`packets`]) and history ([`rest`]); and
//! `Account`, read only ([`account`]): funds, positions, holdings, the day's
//! order and trade books, by `GET` alone. `Orders` keeps its `Unsupported`
//! defaults: nothing here places, changes, converts or cancels an order.
//!
//! ```ignore
//! let config = DhanConfig::from_env(&data_dir)?;     // None: Dhan not set up
//! let dhan: Arc<dyn Adapter> = Arc::new(Dhan::new(config)?);
//! dhan.instruments().await?;                          // daily; resolve() reads it
//! let rx = dhan.events().unwrap();                    // the LiveHub's
//! dhan.set_wanted(&ids);                              // starts the feed
//! ```

pub mod account;
pub mod depth;
pub mod feed;
pub mod instruments;
pub mod packets;
pub mod rest;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use tokio::sync::mpsc;
use tradoor_core::{Candle, Interval};

use self::depth::{DepthConfig, DepthEvent, DepthFeed};
use self::feed::{Directory, Feed, FeedConfig, Target, feed_key};
use self::instruments::{FutureContract, Parsed, Store};
use self::rest::Rest;
use crate::caps::{Capabilities, HistorySpec};
use crate::config::{DhanConfig, TokenStore};
use crate::error::{BrokerError, Result};
use crate::traits::{Account, BoxFuture, Broker, MarketData, Orders};
use crate::types::{BookOrder, FeedEvent, Funds, Holding, Instrument, InstrumentId, Position, Secret, TokenInfo, Trade};

/// The broker id, in routes and paths.
pub const ID: &str = "dhan";

/// Events waiting in the feed's channel before ticks are dropped.
pub const CHANNEL: usize = 16_384;
/// Depth events waiting before book sides are dropped (a side replaces the last, so dropping one loses little).
pub const DEPTH_CHANNEL: usize = 4_096;

/// What Dhan does: live ticks, intraday history and the account, read only;
/// no orders. Figures from docs/brokers/dhan-api.md.
pub fn capabilities() -> Capabilities {
    Capabilities {
        live_ticks: true,
        // One connection carries 5,000 (Dhan allows five a user; one is used).
        max_live: feed::MAX_PER_CONNECTION,
        sub_batch: packets::MAX_PER_MESSAGE,
        history: Some(HistorySpec {
            // 1d from the daily endpoint, in one request whatever its span: the
            // terminal's daily bars are the bhavcopy's, the broker's only before them.
            intervals: vec![Interval::M1, Interval::M5, Interval::M15, Interval::H1, Interval::D1],
            max_days_per_request: rest::MAX_INTRADAY_DAYS as u32,
            // No limit known: the docs say "the last 5 years"; in practice 5m
            // bars begin on 2017-04-03, daily ones in 2002 (RELIANCE). 0: as far as it has.
            depth_days: 0,
            // Data APIs allow 5 a second; the `dhan` bucket gives the server 4
            // (half that for a while after a "too many").
            per_sec: 4.0,
        }),
        account_read: true,
        orders: false,
        order_kinds: Vec::new(),
        mtf: false,
        paper: false,
    }
}

/// The last instrument list, by market, and the day it is of (`YYYYMMDD`).
#[derive(Default)]
struct Index {
    by_market: HashMap<String, Instrument>,
    /// `NSE_EQ:2885` → `index:RELIANCE_NS`.
    by_id: HashMap<String, String>,
    /// The listed index futures the continuous markets (`index:NIFTY_FUT_NSEI`) pick from.
    futures: Vec<FutureContract>,
    day: Option<String>,
}

impl Index {
    /// A market's instrument at `now_ms`: a continuous future's is its front contract's.
    fn resolve_at(&self, market: &str, now_ms: i64) -> Option<Instrument> {
        match self.by_market.get(market) {
            Some(i) => Some(i.clone()),
            None => instruments::front(&self.futures, market, now_ms).map(FutureContract::instrument),
        }
    }
}

/// The Dhan adapter.
pub struct Dhan {
    caps: Capabilities,
    config: DhanConfig,
    tokens: Arc<TokenStore>,
    http: reqwest::Client,
    rest: Rest,
    store: Store,
    index: RwLock<Index>,
    directory: Directory,
    feed: Feed,
    receiver: Mutex<Option<mpsc::Receiver<FeedEvent>>>,
    /// The 20- and 200-level depth feeds (the server's heatmap), idle until asked.
    depth: DepthFeed,
    depth_receiver: Mutex<Option<mpsc::Receiver<DepthEvent>>>,
}

impl Dhan {
    /// The adapter, with the instrument list last saved (so `resolve` answers
    /// at once) and the feed idle until `set_wanted`. Call inside a Tokio
    /// runtime, or the feed starts at the first `set_wanted` made in one.
    pub fn new(config: DhanConfig) -> Result<Self> {
        let feed = FeedConfig::new(config.urls.feed.clone(), config.client_id.clone());
        Self::with_feed(config, feed)
    }

    /// [`Dhan::new`] with the feed's settings given (tests shorten its waits).
    pub fn with_feed(config: DhanConfig, feed: FeedConfig) -> Result<Self> {
        let depth = DepthConfig::new(config.client_id.clone());
        Self::with_feeds(config, feed, depth)
    }

    /// [`Dhan::with_feed`] with the depth feeds' settings given too.
    pub fn with_feeds(config: DhanConfig, feed: FeedConfig, depth: DepthConfig) -> Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .connect_timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| BrokerError::Config(format!("http client: {e}")))?;
        let tokens = Arc::new(config.tokens());
        let rest = Rest::new(http.clone(), config.urls.rest.clone(), tokens.clone(), config.client_id.clone());
        let store = Store::new(&config.dir);
        let directory: Directory = Arc::default();
        let (tx, rx) = mpsc::channel(CHANNEL);
        let feed = Feed::new(feed, tokens.clone(), directory.clone(), tx);
        let (depth_tx, depth_rx) = mpsc::channel(DEPTH_CHANNEL);
        let depth = DepthFeed::new(depth, tokens.clone(), directory.clone(), depth_tx);
        let dhan = Self {
            caps: capabilities(),
            config,
            tokens,
            http,
            rest,
            store,
            index: RwLock::default(),
            directory,
            feed,
            receiver: Mutex::new(Some(rx)),
            depth,
            depth_receiver: Mutex::new(Some(depth_rx)),
        };
        if let Some((day, parsed)) = dhan.store.load_parsed() {
            tracing::info!(day, instruments = parsed.instruments.len(), futures = parsed.futures.len(), "Dhan: instrument list read from disk");
            dhan.install(&day, parsed);
        }
        Ok(dhan)
    }

    /// The depth feeds: what the 20- and 200-level connections carry.
    pub fn depth(&self) -> &DepthFeed {
        &self.depth
    }

    /// The depth feeds' events, taken once (the server's depth book).
    pub fn depth_events(&self) -> Option<mpsc::Receiver<DepthEvent>> {
        self.depth_receiver.lock().ok()?.take()
    }

    /// The REST client, for the market quote and single requests.
    pub fn rest(&self) -> &Rest {
        &self.rest
    }

    pub fn config(&self) -> &DhanConfig {
        &self.config
    }

    /// Where the token in use came from: pasted and saved, or the environment.
    pub fn token_source(&self) -> crate::config::TokenSource {
        self.tokens.source()
    }

    /// Renews the token in use ([`Rest::renew_token`]) and keeps the new one
    /// when it is a JWT for this client id that runs out later than the old:
    /// saved as a pasted one is (`TokenStore::save`: 0600, written whole), so
    /// REST uses it at once. A connected feed is left alone and takes the new
    /// token at its next connection; one waiting after a refused token
    /// connects with it now ([`Feed::token_renewed`]). Logs the new expiry,
    /// never the token.
    pub async fn renew(&self) -> Result<TokenInfo> {
        let sent = self.tokens.current();
        let before = self.tokens.info(crate::now_ms());
        let renewal = self.rest.renew_token().await?;
        // A token set while the request was out (pasted, or renewed by another
        // caller) is newer than the one renewed: it is kept, not overwritten.
        if self.tokens.current().map(|t| t.expose().to_string()) != sent.map(|t| t.expose().to_string()) {
            return Err(BrokerError::Config("a new token was set while renewing; the renewal was not kept".into()));
        }
        if renewal.client_matches == Some(false) {
            return Err(BrokerError::Config("Dhan's renewal answer names another client id than the one this server is set up with; the token was not changed".into()));
        }
        let now = crate::now_ms();
        let after = crate::config::token_info(&renewal.token, now);
        if let (Some(old), Some(new)) = (before.expires_at, after.expires_at)
            && new <= old
        {
            return Err(BrokerError::Config("the renewed token does not run out later than the one in use; it was not kept".into()));
        }
        // Refused unless a JWT, unexpired, and (when it names one) for this client id.
        let info = self.tokens.save(renewal.token, now)?;
        if let (Some(listed), Some(exp)) = (renewal.expiry_time, info.expires_at)
            && (listed - exp).abs() > 10 * 60_000
        {
            // `expiryTime` is read as IST; a large gap says that reading is wrong. The JWT's `exp` is used.
            tracing::debug!(listed, exp, "Dhan: the renewal's expiryTime and the token's exp differ");
        }
        self.feed.token_renewed();
        self.depth.token_renewed();
        Ok(info)
    }

    fn install(&self, day: &str, parsed: Parsed) {
        let Parsed { instruments: list, futures } = parsed;
        let mut directory = HashMap::with_capacity(list.len() + futures.len());
        // Every listed contract feeds its continuous market: the one streamed is the front one.
        for (id, market, tick) in list.iter().map(|i| (&i.id, &i.market, i.tick)).chain(futures.iter().map(|c| (&c.id, &c.market, c.tick))) {
            if let Some(key) = feed_key(id) {
                directory.insert(key, Target { market: Arc::from(market.as_str()), tick });
            }
        }
        if let Ok(mut d) = self.directory.write() {
            *d = directory;
        }
        if let Ok(mut idx) = self.index.write() {
            idx.by_id = list.iter().map(|i| (i.id.0.clone(), i.market.clone())).collect();
            idx.by_market = list.into_iter().map(|i| (i.market.clone(), i)).collect();
            idx.futures = futures;
            idx.day = Some(day.to_string());
        }
    }

    /// Today's list and its day: from disk when today's is saved, else
    /// downloaded, parsed and saved; the last saved one when the download fails.
    async fn load_instruments(&self) -> Result<(String, Parsed)> {
        let day = instruments::list_day(crate::now_ms());
        if let Some(parsed) = self.store.load_parsed().filter(|(d, _)| *d == day).map(|(_, p)| p) {
            // Saved before price limits or index futures were kept: read again from the day's raw list.
            if (!parsed.instruments.iter().any(|i| i.limits.is_some()) || parsed.futures.is_empty())
                && let Ok(again) = self.store.parse_raw_all(&day)
                && (again.instruments.iter().any(|i| i.limits.is_some()) || !again.futures.is_empty())
            {
                return Ok((day, again));
            }
            return Ok((day, parsed));
        }
        match self.download(&day).await {
            Ok(parsed) => Ok((day, parsed)),
            Err(e) => match self.store.load_parsed() {
                Some((saved, list)) => {
                    tracing::warn!(error = %e, saved, "Dhan: instrument list download failed; using the last saved");
                    Ok((saved, list))
                }
                None => Err(e),
            },
        }
    }

    /// The terminal's market of an account row: by segment and security id
    /// from the instrument list, else, for an equity, by its trading symbol
    /// (`index:{SYMBOL}_NS` / `_BO`) when the list has that market. `None`
    /// when neither knows it.
    pub fn market_of(&self, segment: &str, security_id: &str, symbol: &str) -> Option<String> {
        let idx = self.index.read().ok()?;
        if let Some(m) = idx.by_id.get(&format!("{segment}:{security_id}")) {
            return Some(m.clone());
        }
        let suffix = match segment {
            instruments::NSE_EQ => "_NS",
            instruments::BSE_EQ => "_BO",
            _ => return None,
        };
        let market = format!("index:{}", instruments::symbol_of(symbol, suffix)?);
        idx.by_market.contains_key(&market).then_some(market)
    }

    /// The contract a continuous futures market (`index:NIFTY_FUT_NSEI`)
    /// stands for now: its symbol, expiry, lot. `None` for any other market.
    pub fn front_contract(&self, market: &str) -> Option<FutureContract> {
        self.front_contract_at(market, crate::now_ms())
    }

    /// [`Dhan::front_contract`] at `now_ms`.
    pub fn front_contract_at(&self, market: &str, now_ms: i64) -> Option<FutureContract> {
        instruments::front(&self.index.read().ok()?.futures, market, now_ms).cloned()
    }

    /// [`MarketData::resolve`] at `now_ms` (a continuous future's contract depends on it).
    pub fn resolve_at(&self, market: &str, now_ms: i64) -> Option<Instrument> {
        self.index.read().ok()?.resolve_at(market, now_ms)
    }

    async fn download(&self, day: &str) -> Result<Parsed> {
        let url = &self.config.urls.instruments;
        let resp = self.http.get(url).timeout(Duration::from_secs(300)).send().await.map_err(|e| BrokerError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        if status != 200 {
            return Err(BrokerError::Upstream { status, code: String::new(), msg: "instrument list".into() });
        }
        let raw = resp.bytes().await.map_err(|e| BrokerError::Network(e.to_string()))?;
        let store = self.store.clone();
        let day = day.to_string();
        tokio::task::spawn_blocking(move || {
            let parsed = instruments::parse_all(&String::from_utf8_lossy(&raw))?;
            if parsed.instruments.is_empty() {
                return Err(BrokerError::Decode("instrument list: nothing the terminal trades".into()));
            }
            if let Err(e) = store.save_parsed(&day, &raw, &parsed) {
                tracing::warn!(error = %e, "Dhan: instrument list not saved");
            }
            tracing::info!(day, instruments = parsed.instruments.len(), futures = parsed.futures.len(), "Dhan: instrument list downloaded");
            Ok(parsed)
        })
        .await
        .map_err(|e| BrokerError::Decode(format!("instrument list: {e}")))?
    }
}

impl Broker for Dhan {
    fn id(&self) -> &'static str {
        ID
    }

    fn caps(&self) -> &Capabilities {
        &self.caps
    }

    fn token(&self) -> TokenInfo {
        self.tokens.info(crate::now_ms())
    }

    fn set_token(&self, token: Secret) -> Result<TokenInfo> {
        let info = self.tokens.save(token, crate::now_ms())?;
        self.feed.token_changed();
        self.depth.token_changed();
        Ok(info)
    }

    fn renew_token(&self) -> BoxFuture<'_, Result<TokenInfo>> {
        Box::pin(self.renew())
    }
}

impl MarketData for Dhan {
    fn instruments(&self) -> BoxFuture<'_, Result<Vec<Instrument>>> {
        Box::pin(async move {
            let (day, parsed) = self.load_instruments().await?;
            let mut list = parsed.instruments.clone();
            // The continuous futures markets, as their front contracts now.
            let now = crate::now_ms();
            list.extend(instruments::INDEX_FUTURES.iter().filter_map(|(_, _, m, _)| instruments::front(&parsed.futures, &format!("index:{m}"), now).map(FutureContract::instrument)));
            self.install(&day, parsed);
            Ok(list)
        })
    }

    /// A continuous futures market's is its front contract's at this moment
    /// (rolled at 15:30 IST on the expiry date; `instruments::front`).
    fn resolve(&self, market: &str) -> Option<Instrument> {
        self.resolve_at(market, crate::now_ms())
    }

    fn list_day(&self) -> Option<String> {
        self.index.read().ok()?.day.clone()
    }

    fn set_wanted(&self, ids: &[InstrumentId]) {
        self.feed.set_wanted(ids);
    }

    fn events(&self) -> Option<mpsc::Receiver<FeedEvent>> {
        self.receiver.lock().ok()?.take()
    }

    fn history<'a>(&'a self, instrument: &'a Instrument, interval: Interval, from_ms: i64, to_ms: i64) -> BoxFuture<'a, Result<Vec<Candle>>> {
        Box::pin(self.rest.history(instrument, interval, from_ms, to_ms))
    }
}

/// Read only: `GET` alone, counted in the `dhan-account` bucket.
impl Account for Dhan {
    fn funds(&self) -> BoxFuture<'_, Result<Funds>> {
        Box::pin(async move { account::funds(&self.rest.get("/fundlimit").await?) })
    }

    /// An empty list, also when Dhan answers `DH-907` for none.
    fn holdings(&self) -> BoxFuture<'_, Result<Vec<Holding>>> {
        Box::pin(async move {
            match self.rest.get("/holdings").await {
                Ok(body) => account::holdings(&body, &|seg, id, sym| self.market_of(seg, id, sym)),
                Err(BrokerError::Upstream { code, .. }) if code == rest::NO_DATA => Ok(Vec::new()),
                Err(e) => Err(e),
            }
        })
    }

    fn positions(&self) -> BoxFuture<'_, Result<Vec<Position>>> {
        Box::pin(async move { account::positions(&self.rest.get("/positions").await?, &|seg, id, sym| self.market_of(seg, id, sym)) })
    }

    fn orders_today(&self) -> BoxFuture<'_, Result<Vec<BookOrder>>> {
        Box::pin(async move { account::orders(&self.rest.get("/orders").await?, &|seg, id, sym| self.market_of(seg, id, sym)) })
    }

    fn trades_today(&self) -> BoxFuture<'_, Result<Vec<Trade>>> {
        Box::pin(async move { account::trades(&self.rest.get("/trades").await?, &|seg, id, sym| self.market_of(seg, id, sym)) })
    }
}

impl Orders for Dhan {}
