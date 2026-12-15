//! ReplayBroker: a past day's 1-minute bars played back as a live feed, on a
//! clock of its own, for testing the paper trading service end to end. A
//! development tool only: the server builds one solely when `TRADOOR_REPLAY`
//! names a folder of bars (bins/server `replay.rs`, docs/phase-c/replay.md),
//! never otherwise. It reads no network and places no orders.
//!
//! - **Ticks from bars** ([`synth_ticks`]): each 1m bar becomes four prints
//!   along a path through its range: open → high → low → close for a bar that
//!   closed up (or flat), open → low → high → close for one that closed down,
//!   at 0, 15, 30 and 45 s into the minute, with its volume split in four
//!   (the last print takes what rounding left). A print at 09:08 (the
//!   pre-open, cumulative volume 0) starts each day, so the aggregator counts
//!   the session's volume from zero, as it does live.
//! - **The clock** ([`ReplayClock`]): virtual time that runs `speed` times
//!   faster than the wall clock (300: a market minute in 0.2 s), can be
//!   paused, resumed, sped up or slowed, and jumps over the nights. Everything
//!   the replay drives (LiveHub, RVol, the trade service) reads it instead of
//!   the wall clock, so their timers (the entry window, 15:00, 15:15, the
//!   close) fire in market time.
//! - **The feed** ([`ReplayBroker::run`]): sends each print when the clock
//!   passes its time; after a day's last print it lets the clock run to
//!   `after_close_min` (past the close routine), then jumps to the next
//!   day's pre-open; after the last day it pauses (`done`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::mpsc;
use tradoor_core::time::MINUTE;
use tradoor_core::{Candle, Interval};

use crate::caps::Capabilities;
use crate::error::{BrokerError, Result};
use crate::traits::{BoxFuture, Broker, MarketData};
use crate::types::{FeedEvent, FeedStatus, Instrument, InstrumentId, Secret, Tick, TokenInfo};
use crate::IstDate;

/// Market milliseconds per wall-clock millisecond by default: a market minute in 0.2 s.
pub const DEFAULT_SPEED: f64 = 300.0;
/// The pre-open print, IST minute of the day (09:08).
const PRE_OPEN_MIN: u32 = 9 * 60 + 8;

#[derive(Debug)]
struct ClockState {
    /// Virtual time at `real`.
    virt: i64,
    real: Instant,
    speed: f64,
    paused: bool,
}

/// Virtual time: `speed` × the wall clock from where it was set, frozen while paused.
#[derive(Debug)]
pub struct ReplayClock {
    st: Mutex<ClockState>,
}

impl ReplayClock {
    pub fn new(start_ms: i64, speed: f64) -> Arc<Self> {
        Self::with(start_ms, speed, false)
    }

    /// Stopped at `start_ms` until [`Self::resume`].
    pub fn new_paused(start_ms: i64, speed: f64) -> Arc<Self> {
        Self::with(start_ms, speed, true)
    }

    fn with(start_ms: i64, speed: f64, paused: bool) -> Arc<Self> {
        Arc::new(Self { st: Mutex::new(ClockState { virt: start_ms, real: Instant::now(), speed: speed.max(0.0), paused }) })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ClockState> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn at(st: &ClockState, real: Instant) -> i64 {
        if st.paused { st.virt } else { st.virt + (real.duration_since(st.real).as_secs_f64() * 1000.0 * st.speed) as i64 }
    }

    /// Now, virtual epoch milliseconds UTC.
    pub fn now(&self) -> i64 {
        let st = self.lock();
        Self::at(&st, Instant::now())
    }

    /// Re-anchors at now with a change applied.
    fn change(&self, f: impl FnOnce(&mut ClockState)) {
        let mut st = self.lock();
        let real = Instant::now();
        st.virt = Self::at(&st, real);
        st.real = real;
        f(&mut st);
    }

    pub fn pause(&self) {
        self.change(|s| s.paused = true);
    }

    pub fn resume(&self) {
        self.change(|s| s.paused = false);
    }

    pub fn set_speed(&self, speed: f64) {
        if speed.is_finite() && speed >= 0.0 {
            self.change(|s| s.speed = speed);
        }
    }

    /// Moves to `ms` if that is ahead (time never runs back).
    pub fn jump_to(&self, ms: i64) {
        self.change(|s| s.virt = s.virt.max(ms));
    }

    pub fn paused(&self) -> bool {
        self.lock().paused
    }

    pub fn speed(&self) -> f64 {
        self.lock().speed
    }
}

/// One market of the replay: how the broker lists it, its days' 1m bars and
/// the close before each day.
#[derive(Clone, Debug)]
pub struct ReplayMarket {
    pub instrument: Instrument,
    /// Each replayed day's 1m bars (09:15–15:29 IST), by day.
    pub days: HashMap<IstDate, Vec<Candle>>,
    /// The close before each replayed day (`Tick::prev_close`).
    pub prev_close: HashMap<IstDate, f64>,
}

/// The four prints of 1m bars (see the module docs), and a pre-open print
/// first, cumulative volume from 0. `bars` are one day's, oldest first.
pub fn synth_ticks(market: &Arc<str>, bars: &[Candle], prev_close: Option<f64>) -> Vec<Tick> {
    let mut out = Vec::with_capacity(bars.len() * 4 + 1);
    let Some(first) = bars.first() else { return out };
    let day = IstDate::of_ms(first.open_time);
    let tick = |ltp: f64, ltt_ms: i64, ltq: u32, cum: u64, seq: u64| Tick { market: market.clone(), ltp, ltq, ltt_ms, cum_volume: cum, day_ohl: None, prev_close, atp: None, seq, book_qty: None };
    out.push(tick(first.open, day.at_minute(PRE_OPEN_MIN), 0, 0, 0));
    let mut cum: u64 = 0;
    for c in bars {
        let path = if c.close >= c.open { [c.open, c.high, c.low, c.close] } else { [c.open, c.low, c.high, c.close] };
        let vol = c.volume.max(0.0).round() as u64;
        let part = vol / 4;
        for (k, price) in path.into_iter().enumerate() {
            let q = if k == 3 { vol - part * 3 } else { part };
            cum += q;
            let seq = out.len() as u64;
            out.push(tick(price, c.open_time + k as i64 * 15_000, q.min(u32::MAX as u64) as u32, cum, seq));
        }
    }
    out
}

/// What the feed is doing, for `GET /api/replay`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReplayProgress {
    pub day: Option<IstDate>,
    pub sent: usize,
    pub total: usize,
    pub done: bool,
}

/// The replayed days as a [`MarketData`] adapter: instruments, a feed, no history.
pub struct ReplayBroker {
    caps: Capabilities,
    markets: Vec<ReplayMarket>,
    days: Vec<IstDate>,
    clock: Arc<ReplayClock>,
    sender: mpsc::Sender<FeedEvent>,
    receiver: Mutex<Option<mpsc::Receiver<FeedEvent>>>,
    progress: Mutex<ReplayProgress>,
}

impl ReplayBroker {
    /// `days` in order; every market's bars of those days.
    pub fn new(markets: Vec<ReplayMarket>, mut days: Vec<IstDate>, clock: Arc<ReplayClock>) -> Arc<Self> {
        days.sort();
        days.dedup();
        let (sender, receiver) = mpsc::channel(65_536);
        let caps = Capabilities { live_ticks: true, max_live: 10_000, sub_batch: 1000, ..Default::default() };
        Arc::new(Self { caps, markets, days, clock, sender, receiver: Mutex::new(Some(receiver)), progress: Mutex::default() })
    }

    pub fn clock(&self) -> &Arc<ReplayClock> {
        &self.clock
    }

    pub fn days(&self) -> &[IstDate] {
        &self.days
    }

    pub fn progress(&self) -> ReplayProgress {
        self.progress.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// One day's prints of every market, in time order.
    pub fn day_ticks(&self, day: IstDate) -> Vec<Tick> {
        let mut all: Vec<Tick> = self
            .markets
            .iter()
            .filter_map(|m| {
                let bars = m.days.get(&day)?;
                Some(synth_ticks(&Arc::from(m.instrument.market.as_str()), bars, m.prev_close.get(&day).copied()))
            })
            .flatten()
            .collect();
        all.sort_by_key(|t| t.ltt_ms);
        all
    }

    /// Plays every day: each print when the clock reaches it; after a day's
    /// last one the clock runs on to `after_close_min` (IST minute), `day_end`
    /// is awaited with the clock paused (the server keeps the day's bars:
    /// its own flush runs on wall-clock timers that a replayed day is too
    /// short for), then it jumps to the next day's pre-open; after the last
    /// day it pauses.
    pub async fn run<F>(self: Arc<Self>, after_close_min: u32, day_end: impl Fn(IstDate) -> F)
    where
        F: std::future::Future<Output = ()>,
    {
        let _ = self.sender.send(FeedEvent::Status(FeedStatus::Live { subscribed: self.markets.len() })).await;
        for (i, &day) in self.days.iter().enumerate() {
            let ticks = self.day_ticks(day);
            if let Some(first) = ticks.first() {
                self.clock.jump_to(first.ltt_ms - MINUTE);
            }
            {
                let mut p = self.progress.lock().unwrap_or_else(|e| e.into_inner());
                *p = ReplayProgress { day: Some(day), sent: 0, total: ticks.len(), done: false };
            }
            let mut sent = 0;
            while sent < ticks.len() {
                let now = self.clock.now();
                let mut batch = 0;
                while sent < ticks.len() && ticks[sent].ltt_ms <= now && batch < 2_000 {
                    if self.sender.send(FeedEvent::Tick(ticks[sent].clone())).await.is_err() {
                        return;
                    }
                    sent += 1;
                    batch += 1;
                }
                self.progress.lock().unwrap_or_else(|e| e.into_inner()).sent = sent;
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            let end = day.at_minute(after_close_min);
            while self.clock.now() < end {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            let running = !self.clock.paused();
            self.clock.pause();
            day_end(day).await;
            if running {
                self.clock.resume();
            }
            if let Some(next) = self.days.get(i + 1) {
                self.clock.jump_to(next.at_minute(PRE_OPEN_MIN - 3));
            }
        }
        self.clock.pause();
        self.progress.lock().unwrap_or_else(|e| e.into_inner()).done = true;
    }
}

impl Broker for ReplayBroker {
    fn id(&self) -> &'static str {
        "replay"
    }

    fn caps(&self) -> &Capabilities {
        &self.caps
    }

    fn token(&self) -> TokenInfo {
        TokenInfo { valid: true, expires_at: None }
    }

    fn set_token(&self, _token: Secret) -> Result<TokenInfo> {
        Err(BrokerError::Unsupported("a token for the replay"))
    }
}

impl MarketData for ReplayBroker {
    fn instruments(&self) -> BoxFuture<'_, Result<Vec<Instrument>>> {
        let list = self.markets.iter().map(|m| m.instrument.clone()).collect();
        Box::pin(async move { Ok(list) })
    }

    fn resolve(&self, market: &str) -> Option<Instrument> {
        self.markets.iter().find(|m| m.instrument.market == market).map(|m| m.instrument.clone())
    }

    /// Every market streams, wanted or not.
    fn set_wanted(&self, _ids: &[InstrumentId]) {}

    fn events(&self) -> Option<mpsc::Receiver<FeedEvent>> {
        self.receiver.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    fn history<'a>(&'a self, _instrument: &'a Instrument, _interval: Interval, _from_ms: i64, _to_ms: i64) -> BoxFuture<'a, Result<Vec<Candle>>> {
        Box::pin(async move { Err(BrokerError::Unsupported("history from the replay")) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Segment;

    fn day() -> IstDate {
        "2026-12-14".parse().unwrap()
    }

    fn bar(min: u32, o: f64, h: f64, l: f64, c: f64, v: f64) -> Candle {
        Candle { open_time: day().at_minute(min), open: o, high: h, low: l, close: c, volume: v, ..Candle::default() }
    }

    #[test]
    fn a_bar_is_four_prints_along_its_path_and_its_volume_split() {
        let m: Arc<str> = Arc::from("index:A_NS");
        let bars = [bar(555, 100.0, 101.0, 99.5, 100.5, 1003.0), bar(556, 100.5, 100.9, 99.0, 99.2, 400.0)];
        let t = synth_ticks(&m, &bars, Some(98.0));
        let got: Vec<(i64, f64, u64)> = t.iter().map(|x| ((x.ltt_ms - day().at_minute(555)) / 1000, x.ltp, x.cum_volume)).collect();
        assert_eq!(
            got,
            [
                // The pre-open print: 09:08, no volume.
                (-420, 100.0, 0),
                // Up bar: O → H → L → C; 1003 = 250 × 3 + 253.
                (0, 100.0, 250),
                (15, 101.0, 500),
                (30, 99.5, 750),
                (45, 100.5, 1003),
                // Down bar: O → L → H → C.
                (60, 100.5, 1103),
                (75, 99.0, 1203),
                (90, 100.9, 1303),
                (105, 99.2, 1403),
            ]
        );
        assert!(t.iter().all(|x| x.prev_close == Some(98.0)));
        assert!(synth_ticks(&m, &[], None).is_empty());
    }

    #[test]
    fn prints_make_the_bars_back() {
        let m: Arc<str> = Arc::from("index:A_NS");
        let bars = [bar(555, 100.0, 101.0, 99.5, 100.5, 1003.0), bar(556, 100.5, 100.9, 99.0, 99.2, 400.0), bar(557, 99.2, 99.4, 99.1, 99.3, 8.0)];
        let mut agg = crate::TickAggregator::new(m.clone(), crate::BarsConfig { ltt_is_ist_shifted: false, ..Default::default() });
        for t in synth_ticks(&m, &bars, None) {
            agg.ingest(&t);
        }
        let got = agg.fold(tradoor_core::ChartTimeframe::M1);
        for (g, w) in got.iter().zip(bars.iter()) {
            assert_eq!((g.open_time, g.open, g.high, g.low, g.close, g.volume), (w.open_time, w.open, w.high, w.low, w.close, w.volume));
        }
    }

    #[test]
    fn the_clock_runs_pauses_and_jumps_forward_only() {
        let c = ReplayClock::new(1_000_000, 1000.0);
        std::thread::sleep(Duration::from_millis(20));
        let a = c.now();
        assert!(a >= 1_000_000 + 20_000, "{a}");
        c.pause();
        let p = c.now();
        std::thread::sleep(Duration::from_millis(10));
        assert_eq!(c.now(), p);
        c.jump_to(p - 5_000);
        assert_eq!(c.now(), p, "never back");
        c.jump_to(p + 60_000);
        assert_eq!(c.now(), p + 60_000);
        c.set_speed(0.0);
        c.resume();
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(c.now(), p + 60_000);
        assert!(!c.paused());
    }

    #[tokio::test]
    async fn the_feed_plays_each_day_then_pauses() {
        let inst = Instrument { id: InstrumentId::new("NSE_EQ:1"), market: "index:A_NS".into(), segment: Segment::NseEq, ticker: "A".into(), isin: None, tick: 0.05, lot: 1, limits: None };
        let d2 = day().add_days(1);
        let mut days = HashMap::new();
        days.insert(day(), vec![bar(555, 100.0, 101.0, 99.5, 100.5, 40.0)]);
        days.insert(d2, vec![Candle { open_time: d2.at_minute(555), ..bar(555, 101.0, 102.0, 100.0, 101.5, 40.0) }]);
        let m = ReplayMarket { instrument: inst, days, prev_close: HashMap::new() };
        // Very fast: a market day in well under a second.
        let clock = ReplayClock::new(day().at_minute(9 * 60), 200_000.0);
        let b = ReplayBroker::new(vec![m], vec![d2, day()], clock.clone());
        assert!(b.resolve("index:A_NS").is_some() && b.resolve("index:B_NS").is_none());
        let mut rx = b.events().unwrap();
        assert!(b.events().is_none(), "taken once");
        let ended = Arc::new(Mutex::new(Vec::new()));
        let e = ended.clone();
        tokio::spawn(b.clone().run(15 * 60 + 40, move |d| {
            e.lock().unwrap().push(d);
            async {}
        }));
        let mut prints = Vec::new();
        while let Some(ev) = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await.unwrap() {
            if let FeedEvent::Tick(t) = ev {
                prints.push(t.ltt_ms);
                if prints.len() == 10 {
                    break;
                }
            }
        }
        assert_eq!(prints.len(), 10);
        assert!(prints.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(IstDate::of_ms(prints[9]), d2);
        for _ in 0..100 {
            if b.progress().done {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(b.progress().done && clock.paused());
        assert_eq!(*ended.lock().unwrap(), [day(), d2], "each day's end told, in order");
        assert!(clock.now() >= d2.at_minute(15 * 60 + 40));
    }
}
