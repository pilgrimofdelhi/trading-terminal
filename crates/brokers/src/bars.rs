//! TickAggregator: ticks to 1m bars, folded to 5m/15m/30m/1h/1d on IST anchors.
//!
//! One aggregator per market holds today's 1-minute bars, built from the feed:
//!
//! - A bar opens at the first tick of its minute; high, low and close follow
//!   the last traded price.
//! - Its volume is the rise in the tick's cumulative day volume. That count
//!   only rises: a smaller one (a stale packet, a replay after reconnecting)
//!   adds nothing and is not taken as the new level, so nothing is counted
//!   twice. A new IST day starts the count again from zero.
//! - The pre-open auction's volume (09:00–09:15 IST) is kept out of the
//!   bars: the highest cumulative count of the day's ticks from before the
//!   open is the [pre-open volume](TickAggregator::pre_open_volume), and the
//!   bars count from it. Whether a broker's REST 09:15 bar holds it is learnt
//!   elsewhere (bins/server `intraday.rs`). Without a tick from before the
//!   open (a start after 09:15) the pre-open volume is not known and the first
//!   tick counts its whole cumulative volume into its bar, unless the day was
//!   [seeded](TickAggregator::seed) with what is already known (after a
//!   restart mid-session, seed first, or the morning's volume lands in one bar).
//! - A tick more than [`MAX_AHEAD_MS`] ahead of the wall clock is refused by
//!   [`TickAggregator::ingest_at`]: one corrupt trade time would otherwise
//!   start a day still to come and leave today's ticks "past".
//! - Only ticks in the session count: 09:15:00 to 15:30:00 IST by default
//!   (a 15:30:00 print goes to the 15:29 bar). Pre-open and post-close ticks
//!   are ignored, but still tell the daily bar its open, high and low.
//! - A tick older than the latest bar does not move any price, but its volume
//!   (if its cumulative count is higher) is kept, in the latest bar.
//! - **Holes.** Minutes the feed did not see (a start after the open, a
//!   reconnect, a laptop asleep) leave no bar, and their volume lands in the
//!   next bar a tick makes (the cumulative count rose meanwhile). The first
//!   bar counted from a base the feed did not give (a blind start, or a
//!   [seed](TickAggregator::seed) without `cum`) also holds the pre-open's
//!   volume: it is the day's *lump*. [`TickAggregator::fill`] puts the
//!   broker's REST 1m bars into the holes, takes their volume back out of the
//!   bar after each hole, and, once REST has the lump's own minute, sets the
//!   lump to it, the rest kept as the [estimated pre-open](TickAggregator::pre_open_estimate).
//!
//! Folds to longer bars use `tradoor_core::timeframe::fold_at` with NSE's
//! 09:15 anchor, so 30m and 1h bars open at 09:15, 10:15… The daily bar takes
//! its open, high and low from the packet's day OHLC when there is one.
//!
//! **LTT.** Dhan's feed probably sends its last-trade time as an "IST-shifted
//! epoch": seconds since 1970-01-01 00:00 *IST*, 19,800 s ahead of the true
//! epoch (docs/brokers/dhan-api.md §5.3; unverified until the first live tick).
//! [`BarsConfig::ltt_is_ist_shifted`] (default `true`, the spec's best guess)
//! makes the aggregator subtract 5h30m from `Tick::ltt_ms` itself. An adapter
//! that already corrects its ticks must set it to `false`; exactly one of the
//! two may correct. [`detect_ltt_shift`] tells from a fresh tick and the wall
//! clock which it is.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tradoor_core::time::{DAY, MINUTE};
use tradoor_core::timeframe::fold_at;
use tradoor_core::{Candle, ChartTimeframe, Interval};

use crate::clock::{CLOSE_MIN, IST_OFFSET_MS, IstDate, NSE_ANCHOR_MS, OPEN_MIN};
use crate::types::Tick;

/// How far ahead of the wall clock a tick's time may be (clock skew).
pub const MAX_AHEAD_MS: i64 = 5 * MINUTE;

/// How far an IST-shifted LTT is ahead of the true one.
pub const LTT_IST_SHIFT_MS: i64 = IST_OFFSET_MS;

/// The true epoch of a feed LTT, given whether the feed shifts it to IST.
pub fn correct_ltt(ltt_ms: i64, ist_shifted: bool) -> i64 {
    if ist_shifted { ltt_ms - LTT_IST_SHIFT_MS } else { ltt_ms }
}

/// Whether a feed's LTT is IST-shifted, judged from one raw LTT and the wall
/// clock. Use a liquid instrument during the session: a fresh trade is within
/// seconds of now, true or shifted. `Some(true)` when the LTT is about 5h30m
/// ahead (no true trade time is in the future); `Some(false)` when it is within
/// a few minutes of now; `None` otherwise (an old trade proves nothing).
pub fn detect_ltt_shift(raw_ltt_ms: i64, now_ms: i64) -> Option<bool> {
    const SLACK: i64 = 5 * MINUTE;
    let ahead = raw_ltt_ms - now_ms;
    if (ahead - LTT_IST_SHIFT_MS).abs() <= SLACK {
        Some(true)
    } else if ahead.abs() <= SLACK {
        Some(false)
    } else {
        None
    }
}

/// An aggregator's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BarsConfig {
    /// Subtract 5h30m from every `Tick::ltt_ms` (see the module docs).
    pub ltt_is_ist_shifted: bool,
    /// The session, IST minutes: ticks from `open_min` to `close_min` (that
    /// instant included) count. A special session is set per day with
    /// [`TickAggregator::set_session`].
    pub open_min: u32,
    pub close_min: u32,
}

impl Default for BarsConfig {
    fn default() -> Self {
        Self { ltt_is_ist_shifted: true, open_min: OPEN_MIN, close_min: CLOSE_MIN }
    }
}

/// Why a tick changed no bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    /// No usable time or price.
    Invalid,
    /// Before the open or after the close.
    OutsideSession,
    /// From a day already gone.
    PastDay,
    /// Further ahead of the wall clock than `MAX_AHEAD_MS`.
    Future,
}

/// What a tick did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ingest {
    /// The bars changed; `closed` is the bar this tick's new minute closed.
    Updated { closed: Option<Candle> },
    Ignored(Skip),
}

/// Today's 1m bars of one market, from its ticks.
#[derive(Clone, Debug)]
pub struct TickAggregator {
    market: Arc<str>,
    cfg: BarsConfig,
    day: Option<IstDate>,
    /// The session of `day`, epoch ms, both ends included.
    window: (i64, i64),
    /// A special session set ahead for a day.
    special: Option<(IstDate, i64, i64)>,
    done: Vec<Candle>,
    forming: Option<Candle>,
    /// The highest cumulative volume counted into bars.
    counted: Option<u64>,
    /// The highest cumulative volume seen today, session or not.
    cum_seen: u64,
    /// The highest cumulative volume of today's ticks from before the open,
    /// when any came: the pre-open auction's.
    pre_open: Option<u64>,
    /// The pre-open's volume as `fill` worked it out from a lump, when no tick from before the open was seen.
    pre_open_est: Option<u64>,
    /// `counted` is not the feed's own count (none seen, or a seed's sum): the next counted tick's bar is the lump.
    blind: bool,
    /// The bar that took the volume counted from a blind base, until REST tells its own.
    lump: Option<i64>,
    day_ohl: Option<[f64; 3]>,
    prev_close: Option<f64>,
    atp: Option<f64>,
    ltp: Option<f64>,
    ltt: Option<i64>,
    seq: u64,
}

impl TickAggregator {
    pub fn new(market: Arc<str>, cfg: BarsConfig) -> Self {
        Self {
            market,
            cfg,
            day: None,
            window: (0, 0),
            special: None,
            done: Vec::new(),
            forming: None,
            counted: None,
            cum_seen: 0,
            pre_open: None,
            pre_open_est: None,
            blind: false,
            lump: None,
            day_ohl: None,
            prev_close: None,
            atp: None,
            ltp: None,
            ltt: None,
            seq: 0,
        }
    }

    pub fn market(&self) -> &Arc<str> {
        &self.market
    }

    pub fn config(&self) -> BarsConfig {
        self.cfg
    }

    /// The IST day the bars are of.
    pub fn day(&self) -> Option<IstDate> {
        self.day
    }

    /// Rises with every change to the bars, never resets (not even on a new
    /// day): a kline's `lastTradeId`.
    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// The last traded price and its time (true epoch ms), from in-session ticks.
    pub fn last(&self) -> Option<(f64, i64)> {
        self.ltp.zip(self.ltt)
    }

    /// The day's volume so far as the feed counts it (pre-open included).
    pub fn cum_volume(&self) -> u64 {
        self.cum_seen
    }

    /// The volume traded before the open (the pre-open auction), kept out of
    /// the bars; `None` when no tick from before the open was seen today.
    pub fn pre_open_volume(&self) -> Option<u64> {
        self.pre_open
    }

    /// The pre-open's volume as [`Self::fill`] worked it out (the lump's
    /// volume beyond REST's bar of its minute), when no tick from before the
    /// open was seen; `None` otherwise.
    pub fn pre_open_estimate(&self) -> Option<u64> {
        self.pre_open.is_none().then_some(self.pre_open_est).flatten()
    }

    pub fn prev_close(&self) -> Option<f64> {
        self.prev_close
    }

    /// The day's average traded price, when the feed sends it.
    pub fn atp(&self) -> Option<f64> {
        self.atp
    }

    /// The bar of the minute now trading.
    pub fn forming(&self) -> Option<&Candle> {
        self.forming.as_ref()
    }

    /// Today's closed 1m bars, oldest first.
    pub fn completed(&self) -> &[Candle] {
        &self.done
    }

    /// Today's 1m bars, the forming one last.
    pub fn bars(&self) -> Vec<Candle> {
        self.done.iter().copied().chain(self.forming).collect()
    }

    /// Give `date` a session of its own (Muhurat trading), epoch ms. Takes
    /// effect now if `date` is today's, else when its first tick comes.
    pub fn set_session(&mut self, date: IstDate, open_ms: i64, close_ms: i64) {
        self.special = Some((date, open_ms, close_ms));
        if self.day == Some(date) {
            self.window = (open_ms, close_ms);
        }
    }

    /// Start `date` from what is already known: its 1m bars so far (from the
    /// store or REST, oldest first) and, when known, the feed's cumulative
    /// volume they add up to. Without `cum`, their volumes' sum stands for it.
    /// Ticks then count only the volume after that.
    pub fn seed(&mut self, date: IstDate, bars: &[Candle], cum: Option<u64>) {
        self.start_day(date);
        let (open, close) = self.window;
        self.done = bars.iter().filter(|c| c.open_time >= open && c.open_time <= close).copied().collect();
        self.done.sort_by_key(|c| c.open_time);
        self.done.dedup_by_key(|c| c.open_time);
        let sum = self.done.iter().map(|c| c.volume.max(0.0)).sum::<f64>().round() as u64;
        self.blind = cum.is_none();
        let cum = cum.unwrap_or(sum);
        self.counted = Some(cum);
        self.cum_seen = cum;
        if let Some(last) = self.done.last() {
            self.ltp = Some(last.close);
            self.ltt = Some(last.open_time);
        }
        self.seq += 1;
    }

    fn start_day(&mut self, date: IstDate) {
        let window = match self.special {
            Some((d, open, close)) if d == date => (open, close),
            _ => (date.at_minute(self.cfg.open_min), date.at_minute(self.cfg.close_min)),
        };
        let (seq, special) = (self.seq, self.special.filter(|(d, ..)| *d >= date));
        *self = Self::new(self.market.clone(), self.cfg);
        self.day = Some(date);
        self.window = window;
        self.special = special;
        self.seq = seq;
    }

    /// Take one tick, refusing one more than `MAX_AHEAD_MS` ahead of `now_ms`
    /// (the wall clock): what the live feed's ticks go through.
    pub fn ingest_at(&mut self, tick: &Tick, now_ms: i64) -> Ingest {
        let t = correct_ltt(tick.ltt_ms, self.cfg.ltt_is_ist_shifted);
        if t > now_ms.saturating_add(MAX_AHEAD_MS) {
            return Ingest::Ignored(Skip::Future);
        }
        self.ingest(tick)
    }

    /// Take one tick, whatever its time (replays and tests; the live feed's go
    /// through [`Self::ingest_at`]).
    pub fn ingest(&mut self, tick: &Tick) -> Ingest {
        let t = correct_ltt(tick.ltt_ms, self.cfg.ltt_is_ist_shifted);
        if tick.ltt_ms <= 0 || !tick.ltp.is_finite() || tick.ltp <= 0.0 {
            return Ingest::Ignored(Skip::Invalid);
        }
        let date = IstDate::of_ms(t);
        match self.day {
            Some(day) if date < day => return Ingest::Ignored(Skip::PastDay),
            Some(day) if date == day => {}
            _ => self.start_day(date),
        }
        if let Some(pc) = tick.prev_close.filter(|p| p.is_finite() && *p > 0.0) {
            self.prev_close = Some(pc);
        }
        if let Some(ohl) = tick.day_ohl.filter(|o| o.iter().all(|v| v.is_finite() && *v > 0.0)) {
            self.day_ohl = Some(ohl);
        }
        if let Some(atp) = tick.atp.filter(|p| p.is_finite() && *p > 0.0) {
            self.atp = Some(atp);
        }
        self.cum_seen = self.cum_seen.max(tick.cum_volume);
        let (open, close) = self.window;
        if t < open && self.counted.is_none() {
            self.pre_open = Some(self.pre_open.unwrap_or(0).max(tick.cum_volume));
        }
        if t < open || t > close {
            return Ingest::Ignored(Skip::OutsideSession);
        }
        if self.counted.is_none() {
            // The first in-session tick: count from the pre-open's volume.
            self.counted = self.pre_open;
            self.blind = self.pre_open.is_none();
        }

        let minute = t.div_euclid(MINUTE).min((close - 1).div_euclid(MINUTE)) * MINUTE;
        let volume = match self.counted {
            Some(c) if tick.cum_volume <= c => 0,
            c => {
                self.counted = Some(tick.cum_volume);
                tick.cum_volume - c.unwrap_or(0)
            }
        } as f64;
        let price = tick.ltp;
        let latest = self.forming.or(self.done.last().copied()).map(|c| c.open_time);
        self.seq += 1;
        let lump = std::mem::take(&mut self.blind) && volume > 0.0;

        if latest.is_some_and(|at| minute < at) || (self.forming.is_none() && latest == Some(minute)) {
            // Late: its price is history, its volume is not.
            let bar = self.forming.as_mut().or(self.done.last_mut()).expect("a latest bar");
            add_volume(bar, volume, price);
            if lump {
                self.lump = Some(bar.open_time);
            }
            return Ingest::Updated { closed: None };
        }
        if lump {
            self.lump = Some(minute);
        }
        self.ltp = Some(price);
        self.ltt = Some(self.ltt.map_or(t, |l| l.max(t)));
        match self.forming.as_mut() {
            Some(bar) if bar.open_time == minute => {
                bar.high = bar.high.max(price);
                bar.low = bar.low.min(price);
                bar.close = price;
                add_volume(bar, volume, price);
                Ingest::Updated { closed: None }
            }
            _ => {
                let closed = self.forming.take();
                self.done.extend(closed);
                self.forming = Some(Candle { open_time: minute, open: price, high: price, low: price, close: price, volume, quote_volume: Some(volume * price), taker_buy: None });
                Ingest::Updated { closed }
            }
        }
    }

    /// Put the broker's REST 1m bars of the day (those opening before `cut`,
    /// whole minutes) into the minutes the feed did not see. A bar inside or
    /// before what the feed saw goes into its hole and its volume comes out of
    /// the next bar the feed made (which counted it); bars after the latest
    /// are appended and their volume taken as counted. Once REST has the
    /// lump's minute, the lump is set to it and the rest is the
    /// [estimated pre-open](Self::pre_open_estimate). Minutes the feed saw
    /// keep their own bars. On a day not started, it is seeded with them.
    /// Returns whether anything changed. Idempotent.
    pub fn fill(&mut self, date: IstDate, rest: &[Candle], cut: i64) -> bool {
        match self.day {
            Some(day) if day > date => return false,
            Some(day) if day == date => {}
            _ => self.start_day(date),
        }
        let (open, close) = self.window;
        let mut rest: Vec<Candle> = rest.iter().filter(|c| c.open_time >= open && c.open_time < close && c.open_time + MINUTE <= cut && c.open_time % MINUTE == 0).copied().collect();
        rest.sort_by_key(|c| c.open_time);
        rest.dedup_by_key(|c| c.open_time);
        if rest.is_empty() {
            return false;
        }
        let mut changed = false;
        // The forming bar of a minute REST has whole, and later minutes too: the feed has moved on from it.
        if let Some(f) = self.forming.filter(|f| rest.last().is_some_and(|r| r.open_time > f.open_time)) {
            self.done.push(f);
            self.forming = None;
            changed = true;
        }
        let latest = self.forming.or(self.done.last().copied()).map(|c| c.open_time);
        let fed: Vec<i64> = self.bars().iter().map(|c| c.open_time).collect();
        // Volume to take out of each feed bar, by its open time; and the volume of the bars after the latest.
        let mut owed: std::collections::BTreeMap<i64, f64> = std::collections::BTreeMap::new();
        let mut after = 0.0;
        let mut added = Vec::new();
        for c in rest.iter().filter(|c| fed.binary_search(&c.open_time).is_err()) {
            let v = c.volume.max(0.0);
            match fed.iter().find(|t| **t > c.open_time) {
                Some(next) => *owed.entry(*next).or_default() += v,
                None => after += v,
            }
            added.push(*c);
        }
        for (t, v) in owed {
            if let Some(bar) = self.done.iter_mut().chain(self.forming.as_mut()).find(|b| b.open_time == t) {
                take_volume(bar, v);
            }
        }
        if let Some(tail) = added.last().copied().filter(|c| latest.is_none_or(|l| c.open_time > l)) {
            // Counted from now on: their volume, on top of what the feed counted (nothing yet: a blind base).
            let base = self.counted.or(self.pre_open);
            self.blind |= base.is_none();
            self.counted = Some(base.unwrap_or(0) + after.round() as u64);
            self.cum_seen = self.cum_seen.max(self.counted.unwrap_or(0));
            if self.ltt.is_none_or(|l| l < tail.open_time) {
                self.ltp = Some(tail.close);
                self.ltt = Some(tail.open_time);
            }
        }
        if !added.is_empty() {
            changed = true;
            self.done.extend(added);
            self.done.sort_by_key(|c| c.open_time);
        }
        if let Some(at) = self.lump
            && let Some(r) = rest.iter().find(|c| c.open_time == at)
        {
            if let Some(bar) = self.done.iter_mut().chain(self.forming.as_mut()).find(|b| b.open_time == at) {
                let extra = bar.volume - r.volume.max(0.0);
                if extra > 0.0 {
                    take_volume(bar, extra);
                    self.pre_open_est = Some(self.pre_open_est.unwrap_or(0) + extra.round() as u64);
                }
            }
            self.lump = None;
            changed = true;
        }
        if changed {
            self.seq += 1;
        }
        changed
    }

    /// Close the forming bar once `now_ms` is `grace_ms` past its minute, for
    /// a market that has stopped trading. Returns the bar it closed.
    pub fn close_due(&mut self, now_ms: i64, grace_ms: i64) -> Option<Candle> {
        let bar = self.forming.filter(|b| now_ms >= b.open_time + MINUTE + grace_ms)?;
        self.forming = None;
        self.done.push(bar);
        self.seq += 1;
        Some(bar)
    }

    /// Today's daily bar: `open_time` is UTC midnight of the IST date, as the
    /// bhavcopy's. Open, high and low from the feed's day OHLC when it sent
    /// one (widened by the bars), else from the bars; close is the last
    /// in-session price; volume the feed's cumulative count.
    pub fn daily(&self) -> Option<Candle> {
        let day = self.day?;
        let bars = self.bars();
        let close = self.ltp.or(bars.last().map(|c| c.close))?;
        let (open, mut high, mut low) = match (self.day_ohl, bars.first()) {
            (Some([o, h, l]), _) => (o, h, l),
            (None, Some(first)) => (first.open, first.high, first.low),
            (None, None) => (close, close, close),
        };
        for c in &bars {
            high = high.max(c.high);
            low = low.min(c.low);
        }
        high = high.max(close);
        low = low.min(close);
        let volume = (self.cum_seen as f64).max(bars.iter().map(|c| c.volume).sum());
        let quote_volume = self.atp.map(|p| p * volume);
        Some(Candle { open_time: day.utc_midnight_ms(), open, high, low, close, volume, quote_volume, taker_buy: None })
    }

    /// Today's bars at `tf`, the forming one included (last, still moving).
    /// Intraday timeframes fold the 1m bars on NSE's 09:15 anchor; a day or
    /// longer is [`Self::daily`]; seconds are not kept.
    pub fn fold(&self, tf: ChartTimeframe) -> Vec<Candle> {
        if tf.source().interval == Interval::S1 {
            return Vec::new();
        }
        if tf.approx_ms() >= DAY {
            return self.daily().into_iter().collect();
        }
        fold_at(&self.bars(), tf, i64::MAX, NSE_ANCHOR_MS)
    }
}

/// Takes `volume` out of a bar (no lower than none), its turnover in proportion.
fn take_volume(bar: &mut Candle, volume: f64) {
    let was = bar.volume;
    bar.volume = (was - volume).max(0.0);
    bar.quote_volume = bar.quote_volume.map(|q| if was > 0.0 { q * bar.volume / was } else { 0.0 });
}

fn add_volume(bar: &mut Candle, volume: f64, price: f64) {
    bar.volume += volume;
    bar.quote_volume = Some(bar.quote_volume.unwrap_or(0.0) + volume * price);
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON: IstDate = IstDate(20_801); // 2026-12-14

    fn at(h: u32, m: u32, s: i64) -> i64 {
        MON.at_minute(h * 60 + m) + s * 1000
    }

    fn tick(ms: i64, ltp: f64, cum: u64) -> Tick {
        Tick { market: Arc::from("index:RELIANCE_NS"), ltp, ltq: 1, ltt_ms: ms, cum_volume: cum, day_ohl: None, prev_close: None, atp: None, seq: 0, book_qty: None }
    }

    fn agg() -> TickAggregator {
        TickAggregator::new(Arc::from("index:RELIANCE_NS"), BarsConfig { ltt_is_ist_shifted: false, ..BarsConfig::default() })
    }

    fn ohlcv(c: &Candle) -> (f64, f64, f64, f64, f64) {
        (c.open, c.high, c.low, c.close, c.volume)
    }

    #[test]
    fn the_monday_constant_is_right() {
        assert_eq!(MON, "2026-12-14".parse().unwrap());
    }

    #[test]
    fn a_minute_rolls_over_into_a_new_bar() {
        let mut a = agg();
        assert_eq!(a.ingest(&tick(at(9, 15, 0), 100.0, 1_000)), Ingest::Updated { closed: None });
        a.ingest(&tick(at(9, 15, 20), 102.0, 1_300));
        a.ingest(&tick(at(9, 15, 40), 99.0, 1_350));
        a.ingest(&tick(at(9, 15, 59), 101.0, 1_400));
        let Ingest::Updated { closed: Some(bar) } = a.ingest(&tick(at(9, 16, 5), 101.5, 1_450)) else { panic!("closed") };
        assert_eq!(bar.open_time, at(9, 15, 0));
        // No tick from before the open: the first counts its whole cumulative volume.
        assert_eq!(ohlcv(&bar), (100.0, 102.0, 99.0, 101.0, 1_400.0));
        assert_eq!(a.pre_open_volume(), None);
        assert_eq!(a.completed().len(), 1);
        assert_eq!(ohlcv(a.forming().unwrap()), (101.5, 101.5, 101.5, 101.5, 50.0));
        assert_eq!(a.bars().len(), 2);
        assert_eq!(a.last(), Some((101.5, at(9, 16, 5))));
        // A minute with no ticks leaves no bar.
        a.ingest(&tick(at(9, 18, 0), 103.0, 1_500));
        assert_eq!(a.bars().iter().map(|c| c.open_time).collect::<Vec<_>>(), [at(9, 15, 0), at(9, 16, 0), at(9, 18, 0)]);
    }

    #[test]
    fn cumulative_volume_only_ever_adds() {
        let mut a = agg();
        a.ingest(&tick(at(10, 0, 0), 100.0, 5_000));
        a.ingest(&tick(at(10, 0, 10), 100.0, 5_200));
        // A smaller count (a replay, a glitch) adds nothing, and is not the new level…
        a.ingest(&tick(at(10, 0, 20), 100.5, 4_000));
        assert_eq!(a.forming().unwrap().volume, 5_200.0);
        // …so the next real count adds only what is new.
        a.ingest(&tick(at(10, 0, 30), 100.5, 5_300));
        assert_eq!(a.forming().unwrap().volume, 5_300.0);
        // An index has no volume: zero all day.
        let mut idx = agg();
        idx.ingest(&tick(at(10, 0, 0), 25_000.0, 0));
        idx.ingest(&tick(at(10, 0, 1), 25_001.0, 0));
        assert_eq!(idx.forming().unwrap().volume, 0.0);
    }

    #[test]
    fn a_late_tick_moves_no_price_but_keeps_its_volume() {
        let mut a = agg();
        a.ingest(&tick(at(9, 20, 0), 100.0, 1_000));
        a.ingest(&tick(at(9, 21, 0), 101.0, 1_100));
        // From 09:20, arriving after 09:21 began, with trades not seen before.
        assert_eq!(a.ingest(&tick(at(9, 20, 30), 90.0, 1_150)), Ingest::Updated { closed: None });
        let bars = a.bars();
        assert_eq!(ohlcv(&bars[0]), (100.0, 100.0, 100.0, 100.0, 1_000.0));
        assert_eq!(ohlcv(&bars[1]), (101.0, 101.0, 101.0, 101.0, 150.0));
        assert_eq!(a.last(), Some((101.0, at(9, 21, 0))));
        // Late after the forming bar was closed by the clock: into the last bar.
        a.close_due(at(9, 22, 5), 2_000);
        a.ingest(&tick(at(9, 21, 50), 80.0, 1_170));
        assert_eq!(ohlcv(a.completed().last().unwrap()), (101.0, 101.0, 101.0, 101.0, 170.0));
    }

    #[test]
    fn pre_open_and_post_close_ticks_are_left_out() {
        let mut a = agg();
        let mut pre = tick(at(9, 8, 0), 98.0, 700);
        pre.day_ohl = Some([98.0, 98.0, 98.0]);
        assert_eq!(a.ingest(&pre), Ingest::Ignored(Skip::OutsideSession));
        assert!(a.bars().is_empty());
        // The auction's volume stays out of the 09:15 bar, kept apart.
        a.ingest(&tick(at(9, 15, 0), 99.0, 900));
        assert_eq!(a.forming().unwrap().volume, 200.0);
        assert_eq!(a.pre_open_volume(), Some(700));
        // 15:30:00 itself is the last instant: into the 15:29 bar.
        a.ingest(&tick(at(15, 30, 0), 100.0, 2_000));
        assert_eq!(a.forming().unwrap().open_time, at(15, 29, 0));
        assert_eq!(a.ingest(&tick(at(15, 30, 1), 100.0, 2_100)), Ingest::Ignored(Skip::OutsideSession));
        assert_eq!(a.ingest(&tick(at(15, 45, 0), 100.0, 2_500)), Ingest::Ignored(Skip::OutsideSession));
        assert_eq!(a.forming().unwrap().volume, 1_100.0);
        assert_eq!(a.bars().iter().map(|c| c.volume).sum::<f64>(), 1_300.0, "the session's bars: the day less the pre-open");
        // The feed's count still says the day's whole volume.
        assert_eq!(a.cum_volume(), 2_500);
        assert_eq!(a.ingest(&tick(0, 100.0, 1)), Ingest::Ignored(Skip::Invalid));
        assert_eq!(a.ingest(&tick(at(10, 0, 0), f64::NAN, 1)), Ingest::Ignored(Skip::Invalid));
    }

    #[test]
    fn the_pre_open_is_the_last_count_before_the_open() {
        let mut a = agg();
        // Order entry with no trade yet, then the auction's match.
        a.ingest(&tick(at(9, 2, 0), 98.0, 0));
        assert_eq!(a.pre_open_volume(), Some(0));
        a.ingest(&tick(at(9, 8, 0), 98.5, 5_000));
        a.ingest(&tick(at(9, 8, 1), 98.5, 4_000));
        assert_eq!(a.pre_open_volume(), Some(5_000), "the highest count, not the last packet's");
        a.ingest(&tick(at(9, 15, 2), 99.0, 5_300));
        a.ingest(&tick(at(9, 16, 0), 99.5, 5_400));
        assert_eq!(a.bars().iter().map(|c| c.volume).collect::<Vec<_>>(), [300.0, 100.0]);
        // A late pre-open packet after the open changes nothing.
        a.ingest(&tick(at(9, 9, 0), 98.0, 5_100));
        assert_eq!(a.pre_open_volume(), Some(5_000));
        assert_eq!(a.daily().unwrap().volume, 5_400.0, "the day's bar keeps the whole count");
        // The next day starts unknown again.
        a.ingest(&tick(at(9, 15, 0) + DAY, 100.0, 50));
        assert_eq!(a.pre_open_volume(), None);
    }

    /// The auditor's: one tick with a time far ahead (u32::MAX seconds) once
    /// started 2106 and left every tick of today "past".
    #[test]
    fn a_tick_from_the_future_is_refused() {
        let mut a = agg();
        let now = at(10, 1, 0);
        assert!(matches!(a.ingest_at(&tick(at(10, 0, 0), 100.0, 10), now), Ingest::Updated { .. }));
        assert_eq!(a.ingest_at(&tick(u32::MAX as i64 * 1000, 100.0, 20), now), Ingest::Ignored(Skip::Future));
        assert_eq!(a.ingest_at(&tick(now + MAX_AHEAD_MS + 1, 100.0, 20), now), Ingest::Ignored(Skip::Future));
        assert_eq!(a.day(), Some(MON));
        assert!(matches!(a.ingest_at(&tick(at(10, 1, 0), 101.0, 30), now), Ingest::Updated { .. }));
        assert!(matches!(a.ingest_at(&tick(now + MAX_AHEAD_MS, 101.0, 40), now), Ingest::Updated { .. }), "within the skew allowed");
        assert_eq!(a.bars().len(), 3);
    }

    #[test]
    fn a_new_day_starts_over_and_an_old_one_is_ignored() {
        let mut a = agg();
        a.ingest(&tick(at(15, 0, 0), 100.0, 9_000));
        let seq = a.seq();
        let tue = at(9, 15, 0) + DAY;
        a.ingest(&tick(tue, 105.0, 300));
        assert_eq!(a.day(), Some(MON.add_days(1)));
        assert_eq!(a.bars().len(), 1);
        assert_eq!(a.forming().unwrap().volume, 300.0);
        assert!(a.seq() > seq);
        assert_eq!(a.ingest(&tick(at(15, 1, 0), 100.0, 9_100)), Ingest::Ignored(Skip::PastDay));
    }

    #[test]
    fn seq_rises_with_every_change() {
        let mut a = agg();
        let mut last = a.seq();
        for (i, ms) in [at(9, 15, 0), at(9, 15, 1), at(9, 16, 0), at(9, 15, 30)].into_iter().enumerate() {
            a.ingest(&tick(ms, 100.0, 100 * (i as u64 + 1)));
            assert!(a.seq() > last);
            last = a.seq();
        }
        a.ingest(&tick(at(9, 0, 0), 100.0, 1));
        assert_eq!(a.seq(), last, "an ignored tick changes nothing");
        assert!(a.close_due(at(9, 17, 0), 1_000).is_none());
        assert!(a.close_due(at(9, 17, 1), 1_000).is_some());
        assert!(a.seq() > last);
    }

    #[test]
    fn folds_open_on_the_ist_session_anchor() {
        let mut a = agg();
        // A tick every minute 09:15–11:44, price = minute index, 10 shares each.
        for i in 0..150_i64 {
            a.ingest(&tick(at(9, 15, 0) + i * MINUTE, 100.0 + i as f64, 10 * (i as u64 + 1)));
        }
        let h1 = a.fold(ChartTimeframe::H1);
        assert_eq!(h1.iter().map(|c| c.open_time).collect::<Vec<_>>(), [at(9, 15, 0), at(10, 15, 0), at(11, 15, 0)]);
        assert_eq!(ohlcv(&h1[0]), (100.0, 159.0, 100.0, 159.0, 600.0));
        // The last hour is still forming, and is kept.
        assert_eq!(ohlcv(&h1[2]), (220.0, 249.0, 220.0, 249.0, 300.0));
        let m30 = a.fold(ChartTimeframe::M30);
        assert_eq!(m30.len(), 5);
        assert_eq!(m30[1].open_time, at(9, 45, 0));
        let m5 = a.fold(ChartTimeframe::M5);
        assert_eq!(m5.len(), 30);
        assert_eq!(m5[0].volume, 50.0);
        assert_eq!(a.fold(ChartTimeframe::M15)[0].open_time, at(9, 15, 0));
        assert!(a.fold(ChartTimeframe::S5).is_empty());
        let d = a.fold(ChartTimeframe::D1);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].open_time, MON.utc_midnight_ms());
    }

    #[test]
    fn the_daily_bar_takes_the_packets_day_ohlc() {
        let mut a = agg();
        assert!(a.daily().is_none());
        let mut t = tick(at(10, 0, 0), 101.0, 50_000);
        t.day_ohl = Some([98.0, 104.0, 97.0]);
        t.atp = Some(100.0);
        a.ingest(&t);
        a.ingest(&tick(at(10, 1, 0), 105.0, 51_000));
        let d = a.daily().unwrap();
        assert_eq!(d.open_time, MON.utc_midnight_ms());
        // High widened by the bars past the packet's; volume the feed's count.
        assert_eq!(ohlcv(&d), (98.0, 105.0, 97.0, 105.0, 51_000.0));
        assert_eq!(d.quote_volume, Some(5_100_000.0));
        // Without day OHLC, the bars.
        let mut b = agg();
        b.ingest(&tick(at(9, 15, 0), 50.0, 10));
        b.ingest(&tick(at(9, 20, 0), 48.0, 20));
        b.ingest(&tick(at(9, 25, 0), 49.0, 30));
        assert_eq!(ohlcv(&b.daily().unwrap()), (50.0, 50.0, 48.0, 49.0, 30.0));
    }

    #[test]
    fn a_seeded_day_counts_only_volume_after_the_seed() {
        let mut a = agg();
        let bar = |m: u32, v: f64| Candle { open_time: at(9, m, 0), open: 10.0, high: 11.0, low: 9.0, close: 10.5, volume: v, quote_volume: None, taker_buy: None };
        a.seed(MON, &[bar(16, 200.0), bar(15, 100.0)], Some(350));
        assert_eq!(a.completed().len(), 2);
        assert_eq!(a.completed()[0].open_time, at(9, 15, 0));
        a.ingest(&tick(at(9, 17, 3), 10.6, 400));
        assert_eq!(a.forming().unwrap().volume, 50.0);
        // Without a count, the bars' sum stands for it.
        let mut b = agg();
        b.seed(MON, &[bar(15, 100.0), bar(16, 200.0)], None);
        b.ingest(&tick(at(9, 17, 3), 10.6, 400));
        assert_eq!(b.forming().unwrap().volume, 100.0);
    }

    fn rest_bar(h: u32, m: u32, v: f64) -> Candle {
        Candle { open_time: at(h, m, 0), open: 10.0, high: 11.0, low: 9.0, close: 10.5, volume: v, quote_volume: None, taker_buy: None }
    }

    #[test]
    fn a_late_start_is_filled_from_rest_without_counting_twice() {
        // Started at 09:40: no pre-open seen; the first tick counts the whole day so far (pre-open 700, 25 minutes of 100).
        let mut a = agg();
        a.ingest(&tick(at(9, 40, 10), 10.6, 700 + 2_500 + 30));
        a.ingest(&tick(at(9, 40, 50), 10.7, 700 + 2_500 + 100));
        a.ingest(&tick(at(9, 41, 5), 10.8, 700 + 2_500 + 100 + 40));
        assert_eq!(a.bars()[0].volume, 3_300.0, "the lump");
        // REST at 09:41:20: 09:15–09:40 whole; 09:41 forming, left out.
        let rest: Vec<Candle> = (15..=41).map(|m| rest_bar(9, m, 100.0)).collect();
        assert!(a.fill(MON, &rest, at(9, 41, 0)));
        let bars = a.bars();
        assert_eq!(bars.len(), 27, "09:15–09:41");
        assert_eq!(bars[0].open_time, at(9, 15, 0));
        assert_eq!(bars[24].volume, 100.0, "09:39 from REST");
        assert_eq!(ohlcv(&bars[25]), (10.6, 10.7, 10.6, 10.7, 100.0), "09:40: the feed's prices, REST's volume");
        assert_eq!(bars[26].volume, 40.0, "09:41 the feed's, still forming");
        assert_eq!(a.pre_open_estimate(), Some(700), "what the lump held beyond the minute");
        assert_eq!(a.pre_open_volume(), None, "seen: none");
        let sum: f64 = bars.iter().map(|c| c.volume).sum();
        assert_eq!(sum + 700.0, (700 + 2_500 + 100 + 40) as f64, "every unit once: the feed's count");
        // Again: nothing changes.
        let seq = a.seq();
        assert!(!a.fill(MON, &rest, at(9, 42, 0)));
        assert_eq!(a.seq(), seq);
        // The next ticks count on from the feed's count.
        a.ingest(&tick(at(9, 42, 0), 10.9, 700 + 2_500 + 100 + 40 + 60));
        assert_eq!(a.forming().unwrap().volume, 60.0);
    }

    #[test]
    fn a_fill_before_the_lump_minute_is_whole_waits_for_it() {
        let mut a = agg();
        a.ingest(&tick(at(9, 40, 10), 10.6, 3_230));
        let rest: Vec<Candle> = (15..=40).map(|m| rest_bar(9, m, 100.0)).collect();
        // At 09:40:30 the 09:40 bar is not whole: the hole filled, the lump kept.
        assert!(a.fill(MON, &rest, at(9, 40, 0)));
        assert_eq!(a.bars().len(), 26);
        assert_eq!(a.bars()[25].volume, 730.0, "the pre-open and 09:40 so far");
        assert_eq!(a.pre_open_estimate(), None);
        // A minute later: the lump set to REST's minute.
        assert!(a.fill(MON, &rest, at(9, 41, 0)));
        assert_eq!(a.bars()[25].volume, 100.0);
        assert_eq!(a.pre_open_estimate(), Some(630));
    }

    #[test]
    fn a_hole_mid_session_is_filled_and_the_bar_after_it_gives_its_volume_back() {
        let mut a = agg();
        a.ingest(&tick(at(9, 8, 0), 10.0, 500));
        a.ingest(&tick(at(9, 15, 5), 10.0, 600));
        a.ingest(&tick(at(9, 16, 5), 10.1, 700));
        // The laptop slept 09:17–09:29: the first tick after counts all of it.
        a.ingest(&tick(at(9, 30, 5), 10.2, 700 + 13 * 50 + 20));
        assert_eq!(a.bars()[2].volume, 670.0);
        let rest: Vec<Candle> = (15..=30).map(|m| rest_bar(9, m, if m < 17 { 999.0 } else { 50.0 })).collect();
        assert!(a.fill(MON, &rest, at(9, 30, 0)), "09:30 not whole: only the hole");
        let bars = a.bars();
        assert_eq!(bars.len(), 16);
        assert_eq!((bars[0].volume, bars[1].volume), (100.0, 100.0), "minutes the feed saw keep their own");
        assert_eq!(bars[15].volume, 20.0, "09:30 gave the hole's volume back");
        assert_eq!(a.pre_open_estimate(), None, "the pre-open was seen: no lump");
        assert_eq!(bars.iter().map(|c| c.volume).sum::<f64>(), (700 + 13 * 50 + 20 - 500) as f64);
    }

    #[test]
    fn a_day_not_started_is_seeded_and_a_quiet_feed_appended() {
        // Nothing streamed yet: REST's bars are the day, the first tick's count beyond them the lump.
        let mut a = agg();
        assert!(a.fill(MON, &[rest_bar(9, 15, 100.0), rest_bar(9, 16, 100.0)], at(9, 17, 0)));
        assert_eq!((a.day(), a.bars().len(), a.last()), (Some(MON), 2, Some((10.5, at(9, 16, 0)))));
        a.ingest(&tick(at(9, 17, 10), 10.6, 900));
        assert_eq!(a.forming().unwrap().volume, 700.0);
        // Feed quiet since 09:17, REST has to 09:20: appended, counted.
        let mut b = agg();
        b.ingest(&tick(at(9, 8, 0), 10.0, 500));
        b.ingest(&tick(at(9, 15, 5), 10.0, 600));
        assert!(b.fill(MON, &[rest_bar(9, 15, 100.0), rest_bar(9, 16, 30.0), rest_bar(9, 17, 70.0)], at(9, 18, 0)));
        assert_eq!(b.bars().iter().map(|c| c.volume).collect::<Vec<_>>(), [100.0, 30.0, 70.0]);
        assert!(b.forming().is_none(), "the 09:15 bar closed: REST went past it");
        b.ingest(&tick(at(9, 18, 5), 10.0, 750));
        assert_eq!(b.forming().unwrap().volume, 50.0, "only what came after REST's bars");
        // Another day's bars, or none whole, change nothing.
        assert!(!b.fill(MON.add_days(-1), &[rest_bar(9, 15, 1.0)], at(9, 18, 0)));
        assert!(!b.fill(MON, &[rest_bar(9, 19, 1.0)], at(9, 19, 30)));
    }

    #[test]
    fn a_seed_without_a_count_makes_the_next_bar_the_lump() {
        let mut a = agg();
        a.seed(MON, &[rest_bar(9, 15, 100.0), rest_bar(9, 16, 100.0)], None);
        // Restarted at 09:30: the feed's count holds the pre-open (400) and 09:17–09:30.
        a.ingest(&tick(at(9, 30, 5), 10.6, 200 + 400 + 13 * 10 + 5));
        let rest: Vec<Candle> = (15..=30).map(|m| rest_bar(9, m, if m < 17 { 100.0 } else { 10.0 })).collect();
        assert!(a.fill(MON, &rest, at(9, 31, 0)));
        assert_eq!(a.bars().len(), 16);
        assert_eq!(a.bars()[15].volume, 10.0);
        assert_eq!(a.pre_open_estimate(), Some(395));
    }

    #[test]
    fn a_special_session_moves_the_gate() {
        let mut a = agg();
        let muhurat: IstDate = "2026-11-08".parse().unwrap();
        a.set_session(muhurat, muhurat.at_minute(18 * 60), muhurat.at_minute(19 * 60));
        assert_eq!(a.ingest(&tick(muhurat.at_minute(10 * 60), 100.0, 10)), Ingest::Ignored(Skip::OutsideSession));
        assert!(matches!(a.ingest(&tick(muhurat.at_minute(18 * 60 + 5), 100.0, 20)), Ingest::Updated { .. }));
        // The next day is a regular one again.
        a.ingest(&tick(muhurat.add_days(1).at_minute(OPEN_MIN), 100.0, 5));
        assert_eq!(a.ingest(&tick(muhurat.add_days(1).at_minute(18 * 60 + 5), 100.0, 9)), Ingest::Ignored(Skip::OutsideSession));
    }

    #[test]
    fn ist_shifted_ltt_is_corrected() {
        let mut a = TickAggregator::new(Arc::from("x"), BarsConfig::default());
        assert!(a.config().ltt_is_ist_shifted);
        // 10:00 IST written as if IST were UTC: 5h30m ahead.
        a.ingest(&tick(at(10, 0, 0) + LTT_IST_SHIFT_MS, 100.0, 1));
        assert_eq!(a.forming().unwrap().open_time, at(10, 0, 0));
        assert_eq!(correct_ltt(1_000, false), 1_000);
        let now = at(11, 0, 0);
        assert_eq!(detect_ltt_shift(now - 2_000 + LTT_IST_SHIFT_MS, now), Some(true));
        assert_eq!(detect_ltt_shift(now - 2_000, now), Some(false));
        assert_eq!(detect_ltt_shift(now - 3 * 3_600_000, now), None);
    }
}
