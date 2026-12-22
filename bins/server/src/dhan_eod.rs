//! Dhan-first end of day: today's daily bar of every NSE stock and index from
//! the broker's market quote right after the close, a provisional day the
//! screens, breadth, sectors, health, RS and 52-week figures are built on at
//! once, instead of waiting for NSE's evening file (bhavcopy.rs).
//!
//! When: on a trading day, `FIRST_AFTER_MIN` (15) minutes after the close
//! (15:45 IST; a special session's close + 15), on the last traded prices, and once more
//! `FINAL_AFTER_MIN` (10) minutes after the post-close session ends (16:10
//! IST; a special session's close + 40): by then the closing price is NSE's
//! (the 15:00–15:30 VWAP; the post-close session trades at it) and Dhan's quote
//! has rolled its `close` over to it. A server asleep at the close takes the
//! day when it wakes, until the next session's pre-open. A holiday has no hours
//! (`NseClock`): nothing is asked.
//!
//! How: `/marketfeed/quote`, 1,000 instruments a request at one a second (the
//! `dhan-quote` bucket, shared with anything else quoting): ~3,000 stocks and
//! ~130 indices are four requests a take, eight a day; the daily history
//! endpoint has no bar for today until the next morning (docs/brokers/dhan-api.md
//! §3.5). A quote counts when its last trade is of the day (a stock also with
//! volume); fewer than `MIN_SHARE` of the stocks quoted so is no session (or
//! the broker's day not in yet): nothing is written, asked again later. Each
//! row keeps the last kept day's ISIN, series and name, and that day's close
//! as NSE's previous close, unadjusted as NSE's own files have it, so a split
//! or bonus going ex today is applied once by the bhavcopy's chain (from NSE's
//! PR files) and never on top of Dhan's own adjustment: today's prices are
//! today's, unadjusted. The bars are written as the day's provisional file
//! (`Bhavcopy::write_provisional`) and the stocks built again, NSE's indices
//! first (NIFTY 50 is the RS screens' benchmark).
//!
//! NSE's file, when it comes, replaces the provisional day (bhavcopy.rs
//! `fetch`): delivery, series and NSE's own close with it. Delivery % is NSE's
//! alone (sec_bhavdata_full): pending until then. A day NSE never publishes a
//! file for stays the broker's, still marked provisional (logged at each build).
//!
//! When Dhan is not set up, its token is refused, or a request fails, nothing
//! is written: the day comes from NSE's file as it always has. The status
//! (`status`, `/api/broker/status`'s `eod`) says what happened.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde::Serialize;
use tradoor_brokers::dhan::rest::Quote;
use tradoor_brokers::{BoxFuture, BrokerError, IstDate, NseClock};
use tradoor_core::time::{DAY, MINUTE};

use crate::bhavcopy::{Bhavcopy, EodQuote, Exch};
use crate::brokers::Brokers;
use crate::indices::Indices;

/// The first take: this many minutes after the close.
const FIRST_AFTER_MIN: u32 = 15;
/// The final take: this many minutes after the post-close session's end
/// (a special session, with none: the close + 25 stands for it).
const FINAL_AFTER_MIN: u32 = 10;
/// A special session's post-close stand-in, minutes after its close.
const NO_POST_CLOSE_MIN: u32 = 25;
/// The share of the last day's stocks the broker must quote as traded today for the day to be written.
pub const MIN_SHARE: f64 = 0.5;
/// How often the schedule is looked at.
const TICK: Duration = Duration::from_secs(30);
/// After a failed take, asked again after this (doubling, at most `RETRY_MAX_MS`).
const RETRY_MS: i64 = 2 * MINUTE;
const RETRY_MAX_MS: i64 = 15 * MINUTE;

/// Where quotes come from: Dhan's REST, or a test's.
pub trait QuoteSource: Send + Sync {
    /// The broker's instrument id of a symbol (`RELIANCE_NS`, `NIFTY_50_NSEI`).
    fn resolve(&self, symbol: &str) -> Option<tradoor_brokers::types::InstrumentId>;
    fn quotes<'a>(&'a self, ids: &'a [tradoor_brokers::types::InstrumentId]) -> BoxFuture<'a, Result<HashMap<tradoor_brokers::types::InstrumentId, Quote>, BrokerError>>;
    /// What is known of the token in use, where the source has one.
    fn token(&self) -> Option<tradoor_brokers::types::TokenInfo> {
        None
    }
}

/// Dhan's, through the brokers set up (live_market.rs quotes through it too).
pub(crate) struct DhanQuotes(pub(crate) Arc<Brokers>);

impl QuoteSource for DhanQuotes {
    fn resolve(&self, symbol: &str) -> Option<tradoor_brokers::types::InstrumentId> {
        self.0.market_data()?.resolve(&format!("index:{symbol}")).map(|i| i.id)
    }

    fn quotes<'a>(&'a self, ids: &'a [tradoor_brokers::types::InstrumentId]) -> BoxFuture<'a, Result<HashMap<tradoor_brokers::types::InstrumentId, Quote>, BrokerError>> {
        Box::pin(async move {
            let dhan = self.0.dhan_adapter().ok_or(BrokerError::Unsupported("market quotes"))?;
            dhan.rest().quote(ids).await
        })
    }

    fn token(&self) -> Option<tradoor_brokers::types::TokenInfo> {
        self.0.dhan.as_ref().map(|d| d.adapter.token())
    }
}

/// Which take of the day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stage {
    /// After the close: the closing session's price may not be in every quote yet.
    First,
    /// After the post-close session: the close as NSE has it.
    Final,
}

/// What the last take did: `/api/broker/status`'s `eod`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EodStatus {
    /// The day taken or being taken (UTC midnight, epoch ms).
    pub day: Option<i64>,
    pub stage: Option<Stage>,
    /// When the last take was written, epoch ms.
    pub at: Option<i64>,
    /// Stocks and indices written.
    pub stocks: usize,
    pub indices: usize,
    /// `written`, `no-session` (too few quotes of the day), `token-refused`, `failed`, `official` (NSE's file is in).
    pub state: Option<&'static str>,
    pub error: Option<String>,
}

type Now = Box<dyn Fn() -> i64 + Send + Sync>;

pub struct Eod {
    clock: NseClock,
    /// NSE's indices first, then its stocks.
    books: Vec<Arc<Bhavcopy>>,
    source: Arc<dyn QuoteSource>,
    now: Now,
    status: Mutex<EodStatus>,
    /// The day and stage last written, and when a failed take may be tried again.
    done: Mutex<Done>,
}

/// The day and stage last written, when a failed take may be tried again, and the failures in a row.
type Done = (Option<(i64, Stage)>, i64, u32);

static HANDLE: OnceLock<Arc<Eod>> = OnceLock::new();

/// Starts the takes when Dhan and NSE's stocks are both set up; nothing otherwise.
pub fn start(brokers: &Arc<Brokers>, indices: &Arc<Indices>) -> Option<Arc<Eod>> {
    brokers.dhan.as_ref()?;
    let nse = indices.exchange(Exch::Nse)?.clone();
    let mut books: Vec<Arc<Bhavcopy>> = indices.exchange(Exch::NseIndex).cloned().into_iter().collect();
    books.push(nse);
    let eod = Arc::new(Eod::new(brokers.clock.clone(), books, Arc::new(DhanQuotes(brokers.clone())), Box::new(tradoor_brokers::now_ms)));
    if HANDLE.set(eod.clone()).is_err() {
        return None;
    }
    tokio::spawn(eod.clone().run());
    Some(eod)
}

/// The takes' status, when started.
pub fn status() -> Option<EodStatus> {
    HANDLE.get().map(|e| e.status())
}

impl Eod {
    #[cfg(test)]
    pub(crate) fn for_test(clock: NseClock, books: Vec<Arc<Bhavcopy>>, source: Arc<dyn QuoteSource>, now: Now) -> Self {
        Self::new(clock, books, source, now)
    }

    fn new(clock: NseClock, books: Vec<Arc<Bhavcopy>>, source: Arc<dyn QuoteSource>, now: Now) -> Self {
        Self { clock, books, source, now, status: Mutex::new(EodStatus::default()), done: Mutex::new((None, 0, 0)) }
    }

    pub fn status(&self) -> EodStatus {
        self.status.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn stocks(&self) -> Option<&Arc<Bhavcopy>> {
        self.books.iter().find(|b| b.exchange() == Exch::Nse)
    }

    /// The take due at `now`: the day (days since the epoch) and its stage. The last
    /// trading day whose close is 15 minutes past, until the next session's pre-open,
    /// NSE's file of it not kept.
    pub(crate) fn due(&self, now: i64) -> Option<(i64, Stage)> {
        let today = IstDate::of_ms(now);
        let date = [Some(today), self.clock.prev_trading_day(today)].into_iter().flatten().find(|&d| self.clock.hours(d).is_some_and(|h| now >= d.at_minute(h.close.0 + FIRST_AFTER_MIN)))?;
        let h = self.clock.hours(date)?;
        let next = self.clock.next_trading_day(date).and_then(|n| self.clock.hours(n).map(|nh| n.at_minute(nh.pre_open.map_or(nh.open.0.saturating_sub(15), |p| p.0))));
        if next.is_some_and(|n| now >= n) {
            return None;
        }
        if self.stocks().is_none_or(|b| b.has_official(date.0)) {
            return None;
        }
        let final_at = date.at_minute(h.post_close_end.map_or(h.close.0 + NO_POST_CLOSE_MIN, |e| e.0) + FINAL_AFTER_MIN);
        let stage = if now >= final_at { Stage::Final } else { Stage::First };
        let done = self.done.lock().unwrap_or_else(|e| e.into_inner()).0;
        (done.is_none_or(|(d, s)| d != date.0 || s < stage)).then_some((date.0, stage))
    }

    async fn run(self: Arc<Self>) {
        loop {
            let now = (self.now)();
            let retry_at = self.done.lock().unwrap_or_else(|e| e.into_inner()).1;
            if let Some((day, stage)) = self.due(now).filter(|_| now >= retry_at) {
                self.take(day, stage).await;
            }
            tokio::time::sleep(TICK).await;
        }
    }

    /// One take of `day`: quotes of every stock and index the last day kept has,
    /// written as the day's provisional bars and built.
    pub(crate) async fn take(&self, day: i64, stage: Stage) {
        let now = (self.now)();
        let set = |state: &'static str, error: Option<String>| {
            let mut s = self.status.lock().unwrap_or_else(|e| e.into_inner());
            s.day = Some(day * DAY);
            s.stage = Some(stage);
            s.state = Some(state);
            s.error = error;
        };
        let fail = |n_retry: bool| {
            let mut d = self.done.lock().unwrap_or_else(|e| e.into_inner());
            d.2 = if n_retry { d.2 + 1 } else { 0 };
            d.1 = now + (RETRY_MS << d.2.min(4)).min(RETRY_MAX_MS);
        };
        // Every book's symbols, their ids, one request list.
        let wanted: Vec<Vec<String>> = self.books.iter().map(|b| b.eod_symbols(day)).collect();
        let mut by_id: HashMap<tradoor_brokers::types::InstrumentId, (usize, String)> = HashMap::new();
        for (i, list) in wanted.iter().enumerate() {
            for s in list {
                if let Some(id) = self.source.resolve(s) {
                    by_id.insert(id, (i, s.clone()));
                }
            }
        }
        if by_id.is_empty() {
            set("failed", Some("the broker's instrument list resolves none of the stocks yet".into()));
            fail(true);
            return;
        }
        let ids: Vec<_> = by_id.keys().cloned().collect();
        let quotes = match self.source.quotes(&ids).await {
            Ok(q) => q,
            Err(e @ BrokerError::Auth { .. }) => {
                tracing::warn!(day = day, error = %e, "Dhan end of day: the token was refused; NSE's file will be the day");
                set("token-refused", Some(e.to_string()));
                fail(true);
                return;
            }
            Err(e) => {
                tracing::warn!(day = day, error = %e, "Dhan end of day: quotes failed; asked again shortly");
                set("failed", Some(e.to_string()));
                fail(true);
                return;
            }
        };
        let mut by_book: Vec<HashMap<String, EodQuote>> = vec![HashMap::new(); self.books.len()];
        for (id, q) in &quotes {
            let Some((i, symbol)) = by_id.get(id) else { continue };
            let of_day = q.last_trade.is_some_and(|t| IstDate::of_ms(t).0 == day);
            let index = self.books[*i].exchange() == Exch::NseIndex;
            // The first take may come before Dhan's `close` is today's: it can still be yesterday's, unlike
            // the close kept (a demerger, a rights issue, a provisional yesterday). The last price is taken then.
            if of_day && (index || q.volume > 0.0) {
                by_book[*i].insert(symbol.clone(), EodQuote { open: q.open, high: q.high, low: q.low, close: if stage == Stage::Final { q.close } else { 0.0 }, ltp: q.ltp, volume: q.volume });
            }
        }
        let (mut stocks, mut indices) = (0, 0);
        for (b, q) in self.books.iter().zip(&by_book) {
            let book = b.clone();
            let q = q.clone();
            let written = tokio::task::spawn_blocking(move || book.write_provisional(day, &q, now, MIN_SHARE)).await.unwrap_or_else(|e| Err(anyhow::anyhow!("{e}")));
            match written {
                Ok(Some(n)) => {
                    if let Err(e) = b.rebuild_now().await {
                        tracing::warn!(error = format!("{e:#}"), "Dhan end of day: building the provisional day");
                    }
                    if b.exchange() == Exch::NseIndex { indices = n } else { stocks = n }
                }
                Ok(None) => {}
                Err(e) => tracing::warn!(error = format!("{e:#}"), "Dhan end of day: writing the provisional day"),
            }
        }
        if stocks == 0 {
            let official = self.stocks().is_some_and(|b| b.has_official(day));
            set(if official { "official" } else { "no-session" }, None);
            if official {
                *self.done.lock().unwrap_or_else(|e| e.into_inner()) = (Some((day, Stage::Final)), 0, 0);
            } else {
                // Dhan's day not in yet, or no session: asked again later; the final take is the last word.
                fail(true);
                if stage == Stage::Final {
                    self.done.lock().unwrap_or_else(|e| e.into_inner()).0 = Some((day, Stage::Final));
                }
            }
            return;
        }
        tracing::info!(day = day, ?stage, stocks, indices, "Dhan end of day: today's provisional bars built");
        {
            let mut s = self.status.lock().unwrap_or_else(|e| e.into_inner());
            *s = EodStatus { day: Some(day * DAY), stage: Some(stage), at: Some(now), stocks, indices, state: Some("written"), error: None };
        }
        *self.done.lock().unwrap_or_else(|e| e.into_inner()) = (Some((day, stage)), 0, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
    use tradoor_brokers::types::InstrumentId;

    struct Fake {
        answer: Mutex<Result<HashMap<InstrumentId, Quote>, BrokerError>>,
        asked: AtomicUsize,
    }

    impl QuoteSource for Fake {
        fn resolve(&self, symbol: &str) -> Option<InstrumentId> {
            Some(InstrumentId::new(format!("X:{symbol}")))
        }
        fn quotes<'a>(&'a self, _ids: &'a [InstrumentId]) -> BoxFuture<'a, Result<HashMap<InstrumentId, Quote>, BrokerError>> {
            self.asked.fetch_add(1, Ordering::Relaxed);
            let a = self.answer.lock().unwrap().clone();
            Box::pin(async move { a })
        }
    }

    fn ist(y: i64, m: u32, d: u32, h: u32, min: u32) -> i64 {
        IstDate::from_ymd(y, m, d).unwrap().at_minute(h * 60 + min)
    }

    struct Rig {
        eod: Eod,
        root: std::path::PathBuf,
        nse: Arc<Bhavcopy>,
        fake: Arc<Fake>,
        now: Arc<AtomicI64>,
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    const HEAD: &str = "SYMBOL,SERIES,OPEN,HIGH,LOW,CLOSE,LAST,PREVCLOSE,TOTTRDQTY,TOTTRDVAL,TIMESTAMP,TOTALTRADES,ISIN,\n";

    /// NSE's stocks with Friday 11 Dec 2026's file kept: ACME and BETA.
    fn rig(name: &str, now: i64) -> Rig {
        static N: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!("tradoor-eod-{name}-{}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed), tradoor_brokers::now_ms()));
        let nse = Arc::new(Bhavcopy::open(&root, Exch::Nse, "2026-12-01").unwrap());
        crate::bhavcopy::tests::keep_day(&nse, IstDate::from_ymd(2026, 12, 11).unwrap().0, &format!("{HEAD}ACME,EQ,100,110,95,105,105,100,10000000,1,x,1,INE1,\nBETA,EQ,50,52,49,51,51,50,10000000,1,x,1,INE2,\n"));
        let fake = Arc::new(Fake { answer: Mutex::new(Ok(HashMap::new())), asked: AtomicUsize::new(0) });
        let clock = Arc::new(AtomicI64::new(now));
        let c = clock.clone();
        let eod = Eod::new(NseClock::new(), vec![nse.clone()], fake.clone(), Box::new(move || c.load(Ordering::Relaxed)));
        Rig { eod, root, nse, fake, now: clock }
    }

    fn quote(o: f64, h: f64, l: f64, close: f64, ltp: f64, v: f64, at: i64) -> Quote {
        Quote { ltp, open: o, high: h, low: l, close, volume: v, average: 0.0, last_trade: Some(at) }
    }

    #[test]
    fn takes_come_after_the_close_and_stop_at_the_next_pre_open() {
        let r = rig("due", ist(2026, 12, 14, 15, 30));
        let mon = IstDate::from_ymd(2026, 12, 14).unwrap().0;
        assert_eq!(r.eod.due(ist(2026, 12, 14, 15, 44)), None, "not before 15:45");
        assert_eq!(r.eod.due(ist(2026, 12, 14, 15, 45)), Some((mon, Stage::First)));
        assert_eq!(r.eod.due(ist(2026, 12, 14, 16, 10)), Some((mon, Stage::Final)));
        // Asleep at the close: taken on waking, until Tuesday's pre-open.
        assert_eq!(r.eod.due(ist(2026, 12, 15, 2, 0)), Some((mon, Stage::Final)));
        assert_eq!(r.eod.due(ist(2026, 12, 15, 9, 0)), None);
        // A Sunday and a holiday (Christmas) have no session: nothing past Friday's.
        assert_eq!(r.eod.due(ist(2026, 12, 13, 17, 0)), None, "Friday's file is kept");
        assert_eq!(r.eod.due(ist(2026, 12, 25, 17, 0)).map(|d| d.0), Some(IstDate::from_ymd(2026, 12, 24).unwrap().0), "Christmas: the 24th's, till the 28th's pre-open");
        *r.eod.done.lock().unwrap() = (Some((mon, Stage::First)), 0, 0);
        assert_eq!(r.eod.due(ist(2026, 12, 14, 15, 50)), None, "the first take done");
        assert_eq!(r.eod.due(ist(2026, 12, 14, 16, 10)), Some((mon, Stage::Final)), "the final still due");
        // NSE's file in: nothing more.
        crate::bhavcopy::tests::keep_day(&r.nse, mon, &format!("{HEAD}ACME,EQ,105,106,100,101,101,105,900,1,x,1,INE1,\n"));
        assert_eq!(r.eod.due(ist(2026, 12, 14, 19, 30)), None);
    }

    #[tokio::test]
    async fn a_take_writes_the_provisional_day_and_nse_s_file_replaces_it() {
        let r = rig("take", ist(2026, 12, 14, 16, 10));
        let mon = IstDate::from_ymd(2026, 12, 14).unwrap().0;
        let at = ist(2026, 12, 14, 15, 59);
        *r.fake.answer.lock().unwrap() = Ok([
            (InstrumentId::new("X:ACME_NS"), quote(106.0, 112.0, 104.0, 111.0, 111.5, 20_000_000.0, at)),
            // Not rolled over yet: the close is Friday's, the last price is today's.
            (InstrumentId::new("X:BETA_NS"), quote(51.0, 53.0, 50.0, 51.0, 52.5, 20_000_000.0, at)),
        ]
        .into_iter()
        .collect());
        r.eod.take(mon, Stage::Final).await;
        let st = r.eod.status();
        assert_eq!((st.state, st.stocks), (Some("written"), 2));
        assert_eq!(r.nse.provisional_note(mon).unwrap().at, r.now.load(Ordering::Relaxed));
        assert_eq!(r.nse.newest_day(), Some(mon));
        let bars = r.nse.bars("ACME_NS", tradoor_core::Interval::D1, None, None, 5);
        assert_eq!(bars.last().map(|c| (c.open_time, c.close, c.volume)), Some((mon * DAY, 111.0, 20_000_000.0)));
        assert_eq!(r.nse.bars("BETA_NS", tradoor_core::Interval::D1, None, None, 5).last().map(|c| c.close), Some(52.5), "the last price where the close had not rolled over");
        let screens: serde_json::Value = serde_json::from_slice(&r.nse.screens().unwrap()).unwrap();
        assert_eq!((screens["provisional"]["source"].as_str(), screens["asOf"].as_i64()), (Some("dhan"), Some(mon * DAY)));
        let breadth: serde_json::Value = serde_json::from_slice(&r.nse.breadth().unwrap()).unwrap();
        let days = breadth["days"].as_array().unwrap().len();
        let last = |b: &serde_json::Value| (b["days"].as_array().unwrap().last().unwrap()["day"].as_i64(), b["days"].as_array().unwrap().last().unwrap()["stocks"].as_i64());
        assert_eq!(last(&breadth), (Some(mon), Some(2)), "the provisional day counted: {breadth}");
        assert!(breadth["provisional"].is_object());
        // NSE's file comes: the day is NSE's, once (no day twice in the breadth), provisional no more.
        crate::bhavcopy::tests::keep_official(&r.nse, mon, &format!("{HEAD}ACME,EQ,106,112,104,110.8,110.8,105,21000000,1,x,1,INE1,\nBETA,EQ,51,53,50,52.4,52.4,51,21000000,1,x,1,INE2,\n")).await;
        assert!(r.nse.provisional_note(mon).is_none());
        assert_eq!(r.nse.bars("ACME_NS", tradoor_core::Interval::D1, None, None, 5).last().map(|c| (c.close, c.volume)), Some((110.8, 21_000_000.0)));
        let breadth: serde_json::Value = serde_json::from_slice(&r.nse.breadth().unwrap()).unwrap();
        assert_eq!(breadth["days"].as_array().unwrap().len(), days, "the day replaced, not added");
        assert_eq!(last(&breadth), (Some(mon), Some(2)), "its stocks counted once");
        assert!(breadth["provisional"].is_null());
        // The screens built again on NSE's file: the same day, NSE's now, a newer build.
        let official: serde_json::Value = serde_json::from_slice(&r.nse.screens().unwrap()).unwrap();
        assert_eq!((official["asOf"].as_i64(), official["provisional"].is_null()), (Some(mon * DAY), true), "{official}");
        assert!(official["builtAt"].as_i64() >= screens["builtAt"].as_i64() && screens["builtAt"].as_i64().is_some(), "built at, each build");
        assert_eq!(r.eod.due(ist(2026, 12, 14, 20, 0)), None);
    }

    #[tokio::test]
    async fn the_first_take_never_saves_yesterday_s_close_as_today_s() {
        let r = rig("first-close", ist(2026, 12, 14, 15, 45));
        let mon = IstDate::from_ymd(2026, 12, 14).unwrap().0;
        let at = ist(2026, 12, 14, 15, 29);
        // Dhan's close is Friday's still, and not the 51 kept (NSE adjusted it): today's last price is 52.5.
        *r.fake.answer.lock().unwrap() = Ok([
            (InstrumentId::new("X:ACME_NS"), quote(106.0, 112.0, 104.0, 111.0, 111.5, 20_000_000.0, at)),
            (InstrumentId::new("X:BETA_NS"), quote(51.0, 53.0, 50.0, 50.4, 52.5, 20_000_000.0, at)),
        ]
        .into_iter()
        .collect());
        r.eod.take(mon, Stage::First).await;
        let close = |s: &str| r.nse.bars(s, tradoor_core::Interval::D1, None, None, 5).last().map(|c| c.close);
        assert_eq!((close("ACME_NS"), close("BETA_NS")), (Some(111.5), Some(52.5)));
        // The final take has the official closes.
        r.now.store(ist(2026, 12, 14, 16, 10), Ordering::Relaxed);
        *r.fake.answer.lock().unwrap() = Ok([
            (InstrumentId::new("X:ACME_NS"), quote(106.0, 112.0, 104.0, 111.0, 111.5, 20_000_000.0, at)),
            (InstrumentId::new("X:BETA_NS"), quote(51.0, 53.0, 50.0, 52.4, 52.5, 20_000_000.0, at)),
        ]
        .into_iter()
        .collect());
        r.eod.take(mon, Stage::Final).await;
        assert_eq!((close("ACME_NS"), close("BETA_NS")), (Some(111.0), Some(52.4)));
    }

    #[tokio::test]
    async fn without_the_broker_s_day_nothing_is_written() {
        let r = rig("fallback", ist(2026, 12, 14, 16, 10));
        let mon = IstDate::from_ymd(2026, 12, 14).unwrap().0;
        // The token refused: NSE's file will be the day.
        *r.fake.answer.lock().unwrap() = Err(BrokerError::Auth { expired: false });
        r.eod.take(mon, Stage::Final).await;
        assert_eq!(r.eod.status().state, Some("token-refused"));
        assert!(r.nse.provisional_note(mon).is_none() && r.nse.newest_day() != Some(mon));
        assert!(r.eod.done.lock().unwrap().1 > r.now.load(Ordering::Relaxed), "asked again later");
        // Friday's quotes still (an unscheduled holiday, or the day not in yet): no session written.
        let friday = ist(2026, 12, 11, 15, 59);
        *r.fake.answer.lock().unwrap() = Ok([(InstrumentId::new("X:ACME_NS"), quote(100.0, 110.0, 95.0, 105.0, 105.0, 1000.0, friday))].into_iter().collect());
        r.eod.take(mon, Stage::First).await;
        assert_eq!(r.eod.status().state, Some("no-session"));
        assert!(r.nse.provisional_note(mon).is_none());
        // Part of the answer: the stocks quoted as traded today (one of two is `MIN_SHARE`).
        let at = ist(2026, 12, 14, 15, 59);
        *r.fake.answer.lock().unwrap() = Ok([(InstrumentId::new("X:ACME_NS"), quote(106.0, 112.0, 104.0, 111.0, 111.0, 2000.0, at)), (InstrumentId::new("X:BETA_NS"), quote(51.0, 53.0, 50.0, 52.0, 52.0, 0.0, at))].into_iter().collect());
        r.eod.take(mon, Stage::Final).await;
        assert_eq!((r.eod.status().state, r.eod.status().stocks), (Some("written"), 1), "a partial answer: the stocks quoted; BETA untraded");
        assert!(r.nse.bars("BETA_NS", tradoor_core::Interval::D1, None, None, 5).last().is_some_and(|c| c.open_time < mon * DAY));
        // A failure of Dhan's: nothing new written, the day as it was.
        *r.fake.answer.lock().unwrap() = Err(BrokerError::Upstream { status: 500, code: String::new(), msg: "down".into() });
        r.eod.take(mon, Stage::Final).await;
        assert_eq!(r.eod.status().state, Some("failed"));
        assert_eq!(r.nse.provisional_note(mon).map(|n| n.rows), Some(1));
    }
}
