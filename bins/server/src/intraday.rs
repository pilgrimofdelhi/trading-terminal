//! The intraday store: NSE stocks' and indices' 1m and 5m bars under
//! `{data}/series/index/{SYM}/{1m|5m}/`, and serving them with today's live
//! bars, folded on IST anchors (docs/phase-a/design.md, (c) and (d)).
//!
//! Written by the overnight backfill (`intraday_backfill.rs`, the broker's REST
//! history) and by LiveHub's flush of today's bars (`live.rs`), both through
//! `write`: a bar written again replaces the one kept (`DataDir::merge_write`).
//!
//! Served (`bars`) from the shortest base a length needs: 1m bars for a length
//! that is no whole number of five minutes, else 5m, a day kept only in 1m
//! folded to 5m. Today's bars come from the live provider LiveHub sets
//! (`set_live`): the stored bars keep their own but for the last of the day,
//! which may have been flushed half formed, and the live ones fill the rest.
//! Bars outside 09:15 to 15:30 IST are left out (Dhan gives indices a bar
//! at the time of the last tick, hours after the close).
//!
//! The pre-open auction: LiveHub's bars leave its volume out of the 09:15
//! bar (`TickAggregator::pre_open_volume`), and note it with that day's live
//! 09:15 5m bar (`note_opens`, `{data}/intraday/preopen/{YYYYMMDD}.json`).
//! Whether the broker's REST 09:15 bar holds it is not documented: when the
//! backfill writes a REST day that has a note, the two are compared
//! (`calibrate`) and the answer kept in `{data}/intraday/meta.json` as
//! `rest_0915_includes_preopen`, decided by the majority once three days
//! told (false until then). RVol adds the pre-open to today's count when it
//! is true, so today is counted as the baseline's days were.
//!
//! Corporate actions: the daily bars (bhavcopy.rs) are back-adjusted for
//! splits, bonuses and rights. Dhan's intraday history is adjusted in price
//! as of the day it is fetched (RELIANCE's 5m bars of 25 Oct 2024 are at
//! ~1330, its October 2024 bonus applied; dhan-api.md §3.3), its volumes not;
//! a day fetched before an ex-date cannot be anyway.
//! So each day's bars are scaled to agree with the daily bars: by `Adjust`
//! (`TRADOOR_INTRADAY_ADJUST`), `auto` by default, which compares the day's
//! last close with the adjusted daily close and takes the factor that brings
//! them together, `on` scales by every factor after the day as the daily bars
//! are, `off` never. Volumes (but under `off`) are scaled by every factor
//! after the day in either mode: the broker never adjusts them.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use anyhow::{anyhow, Context};
use tradoor_codec::{RawCandle, TickCandles};
use tradoor_core::time::{DAY, MINUTE};
use tradoor_core::timeframe::fold_at;
use tradoor_core::{Candle, ChartTimeframe, Interval};
use tradoor_store::{now_ms, DataDir};
use tradoor_venues::{MarketRef, Venue};
use serde::{Deserialize, Serialize};
use tradoor_brokers::IstDate;

/// Where NSE's session opens, ms after UTC midnight: 09:15 IST. Bars shorter
/// than a day count from it, so an hour opens at 09:15, 10:15…
pub const NSE_ANCHOR: i64 = 3 * 60 * MINUTE + 45 * MINUTE;
/// Where it closes: 15:30 IST.
const NSE_CLOSE: i64 = 10 * 60 * MINUTE;
/// About the minutes of a session, for how many days a number of bars takes.
const SESSION_MINUTES: i64 = 375;

/// Today's 1m bars of a market, oldest first, the last perhaps forming: what
/// LiveHub (WP9) builds from the broker's ticks.
pub trait LiveBars: Send + Sync {
    /// `symbol` as stored here: `RELIANCE_NS`, `NIFTY_50_NSEI`.
    fn today(&self, symbol: &str) -> Vec<Candle>;

    /// Since when the feed has watched `symbol` without a break (epoch ms):
    /// its bars from then on are whole. `None` when it is not streamed.
    fn watched_since(&self, _symbol: &str) -> Option<i64> {
        None
    }

    /// The broker's REST 1m bars of `day` opening before `cut` (whole
    /// minutes), for the minutes the feed did not see (`TickAggregator::fill`).
    /// Whether anything changed.
    fn fill(&self, _symbol: &str, _day: IstDate, _bars: &[Candle], _cut: i64) -> bool {
        false
    }
}

/// How stored bars are scaled for the corporate actions after their day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Adjust {
    /// By what brings the day's last close to the adjusted daily close: none
    /// where the broker had adjusted it, every factor where it had not.
    Auto,
    /// By every factor after the day, as the daily bars are: the broker's history taken as unadjusted.
    On,
    /// Never: the broker's history taken as adjusted.
    Off,
}

impl Adjust {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "auto" => Some(Self::Auto),
            "on" | "1" | "true" => Some(Self::On),
            "off" | "0" | "false" => Some(Self::Off),
            _ => None,
        }
    }
}

/// What the daily bars say of a stock, for adjusting its intraday ones.
#[derive(Default)]
pub struct Daily {
    /// Ex-dates (days since the epoch) and the factor older prices were scaled by, oldest first (`StockRef::actions`).
    pub actions: Vec<(i64, f64)>,
    /// The adjusted daily close by day since the epoch; wanted only where there are actions.
    pub closes: HashMap<i64, f64>,
}

pub struct Intraday {
    dir: DataDir,
    live: RwLock<Option<Arc<dyn LiveBars>>>,
    adjust: Adjust,
    /// `{data}/intraday`: the pre-open notes and `meta.json` (never served).
    meta: PathBuf,
    /// What is known of the broker's REST 09:15 bar; also guards the notes' files.
    calibration: Mutex<Calibration>,
    /// Held around every merge into the store: LiveHub's flush and the
    /// backfill both write, and a month's roll-up read by one while the other
    /// writes it would lose bars.
    writing: Mutex<()>,
}

/// A market's day as LiveHub saw its open: the pre-open auction's volume and
/// its live 09:15 5m bar's (the pre-open left out), once that bar closed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenNote {
    pub pre_open: u64,
    pub open5m: Option<f64>,
}

/// `{data}/intraday/meta.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Calibration {
    /// Whether the broker's REST 09:15 5m bar counts the pre-open auction's
    /// volume; `None` until learnt.
    pub rest_0915_includes_preopen: Option<bool>,
    /// Days whose REST bar matched the live bar with the pre-open, and without.
    #[serde(default)]
    pub with: u32,
    #[serde(default)]
    pub without: u32,
}

/// Days of comparison before `rest_0915_includes_preopen` is decided.
const CALIBRATION_DAYS: u32 = 3;
/// Pre-open notes kept this many days.
const NOTE_DAYS: i64 = 10;

/// What one day says: `Some(true)` when the REST 09:15 bar (`rest`) matches
/// the live one (`live`, pre-open left out) with the pre-open (`pre`) added,
/// `Some(false)` without it, `None` when the pre-open is too small to tell or
/// neither matches.
pub fn open_vote(rest: f64, live: f64, pre: f64) -> Option<bool> {
    if !(pre > 0.0 && rest.is_finite() && live.is_finite()) {
        return None;
    }
    let (with, without) = ((rest - (live + pre)).abs(), (rest - live).abs());
    (with.min(without) <= pre / 2.0).then_some(with < without)
}

/// The lengths served from intraday bars: a whole number of minutes, shorter than a day.
pub fn timeframe(interval: &str) -> Option<ChartTimeframe> {
    let tf = ChartTimeframe::parse(interval)?;
    let ms = tf.approx_ms();
    ((MINUTE..DAY).contains(&ms) && ms % MINUTE == 0).then_some(tf)
}

/// Whether a symbol is one whose intraday bars are kept: NSE's stocks and
/// indices, and from the broker BSE's SENSEX and BANKEX and the index futures
/// (`NIFTY_FUT_NSEI`, `SENSEX_FUT_BSEI`; index_futures.rs).
pub fn serves(symbol: &str) -> bool {
    symbol.ends_with("_NS") || symbol.ends_with("_NSEI") || symbol.ends_with("_BSEI") || matches!(symbol, "SENSEX" | "BANKEX")
}

impl Intraday {
    /// The store under `{data_dir}/series`, adjusting as `TRADOOR_INTRADAY_ADJUST` says.
    pub fn open(data_dir: &Path) -> Arc<Self> {
        let adjust = std::env::var("TRADOOR_INTRADAY_ADJUST").ok().map_or(Some(Adjust::Auto), |v| Adjust::parse(&v)).unwrap_or_else(|| {
            tracing::warn!("TRADOOR_INTRADAY_ADJUST is auto, on or off: auto it is");
            Adjust::Auto
        });
        Self::with_adjust(data_dir, adjust)
    }

    pub fn with_adjust(data_dir: &Path, adjust: Adjust) -> Arc<Self> {
        let meta = data_dir.join("intraday");
        let calibration = std::fs::read(meta.join("meta.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Arc::new(Self { dir: DataDir::new(data_dir.join("series")), live: RwLock::new(None), adjust, meta, calibration: Mutex::new(calibration), writing: Mutex::new(()) })
    }

    /// Whether the broker's REST 09:15 bar holds the pre-open auction's
    /// volume, as learnt (`calibrate`); false until it is.
    pub fn rest_0915_includes_preopen(&self) -> bool {
        self.calibration.lock().unwrap_or_else(|e| e.into_inner()).rest_0915_includes_preopen.unwrap_or(false)
    }

    #[cfg(test)]
    pub fn set_rest_0915_includes_preopen(&self, v: bool) {
        self.calibration.lock().unwrap_or_else(|e| e.into_inner()).rest_0915_includes_preopen = Some(v);
    }

    #[cfg(test)]
    pub fn calibration(&self) -> Calibration {
        self.calibration.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn notes_path(&self, day: IstDate) -> PathBuf {
        let (y, m, d) = day.ymd();
        self.meta.join("preopen").join(format!("{y:04}{m:02}{d:02}.json"))
    }

    fn read_notes(&self, day: IstDate) -> BTreeMap<String, OpenNote> {
        std::fs::read(self.notes_path(day)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn write_json(path: &Path, value: &impl Serialize) -> anyhow::Result<()> {
        let dir = path.parent().ok_or_else(|| anyhow!("no folder"))?;
        std::fs::create_dir_all(dir)?;
        let tmp = tradoor_brokers::config::unique_tmp(path);
        std::fs::write(&tmp, serde_json::to_vec(value)?)?;
        std::fs::rename(&tmp, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })?;
        Ok(())
    }

    /// Keep LiveHub's notes of `day`'s open (a note's 09:15 bar, once known,
    /// is kept over one without), and drop the notes of days long gone.
    pub fn note_opens(&self, day: IstDate, notes: &[(String, OpenNote)]) -> anyhow::Result<()> {
        if notes.is_empty() {
            return Ok(());
        }
        let _guard = self.calibration.lock().unwrap_or_else(|e| e.into_inner());
        let mut kept = self.read_notes(day);
        for (symbol, note) in notes {
            let e = kept.entry(symbol.clone()).or_default();
            e.pre_open = note.pre_open;
            e.open5m = note.open5m.or(e.open5m);
        }
        Self::write_json(&self.notes_path(day), &kept)?;
        if let Ok(list) = std::fs::read_dir(self.meta.join("preopen")) {
            for f in list.flatten() {
                let name = f.file_name().to_string_lossy().into_owned();
                let old = name.strip_suffix(".json").and_then(|d| format!("{}-{}-{}", d.get(..4)?, d.get(4..6)?, d.get(6..)?).parse::<IstDate>().ok()).is_some_and(|d| d.0 < day.0 - NOTE_DAYS);
                if old {
                    let _ = std::fs::remove_file(f.path());
                }
            }
        }
        Ok(())
    }

    /// LiveHub's note of `symbol`'s open on `day`, if it made one.
    pub fn open_note(&self, symbol: &str, day: IstDate) -> Option<OpenNote> {
        let _guard = self.calibration.lock().unwrap_or_else(|e| e.into_inner());
        self.read_notes(day).remove(symbol)
    }

    /// Compare the broker's REST 5m bars of `symbol` with LiveHub's notes of
    /// the same days' opens: each day with a note and a 09:15 bar is a vote
    /// on `rest_0915_includes_preopen` (logged), counted once, its note then
    /// dropped. Decided by the majority once `CALIBRATION_DAYS` voted.
    pub fn calibrate(&self, symbol: &str, rest: &[Candle]) {
        let opens: Vec<(IstDate, f64)> = rest.iter().filter(|c| c.open_time.rem_euclid(DAY) == NSE_ANCHOR).map(|c| (IstDate::of_ms(c.open_time), c.volume)).collect();
        if opens.is_empty() {
            return;
        }
        let mut cal = self.calibration.lock().unwrap_or_else(|e| e.into_inner());
        let before = cal.clone();
        for (day, rest_vol) in opens {
            let mut notes = self.read_notes(day);
            let Some(OpenNote { pre_open, open5m: Some(live) }) = notes.get(symbol).copied() else { continue };
            let vote = open_vote(rest_vol, live, pre_open as f64);
            tracing::info!(symbol, %day, rest = rest_vol, live, pre_open, vote = ?vote, "REST 09:15 bar compared with the live one (true: it holds the pre-open)");
            match vote {
                Some(true) => cal.with += 1,
                Some(false) => cal.without += 1,
                None => {}
            }
            notes.remove(symbol);
            if let Err(e) = Self::write_json(&self.notes_path(day), &notes) {
                tracing::warn!(error = format!("{e:#}"), "dropping a used pre-open note");
            }
        }
        if cal.with + cal.without >= CALIBRATION_DAYS && cal.with != cal.without {
            cal.rest_0915_includes_preopen = Some(cal.with > cal.without);
        }
        if *cal != before {
            if cal.rest_0915_includes_preopen != before.rest_0915_includes_preopen {
                tracing::info!(includes = ?cal.rest_0915_includes_preopen, with = cal.with, without = cal.without, "learnt whether REST's 09:15 bar holds the pre-open");
            }
            if let Err(e) = Self::write_json(&self.meta.join("meta.json"), &*cal) {
                tracing::warn!(error = format!("{e:#}"), "keeping intraday/meta.json");
            }
        }
    }

    /// Today's bars from now on come from `live` (LiveHub, once its feed is up).
    #[allow(dead_code)] // set from WP9 on
    pub fn set_live(&self, live: Arc<dyn LiveBars>) {
        *self.live.write().unwrap_or_else(|e| e.into_inner()) = Some(live);
    }

    fn market(symbol: &str) -> anyhow::Result<MarketRef> {
        MarketRef::new(Venue::Index, symbol).ok_or_else(|| anyhow!("{symbol} is no symbol"))
    }

    /// Keep `candles` of `base` (1m or 5m), unadjusted as the broker gave them:
    /// each replaces a kept bar of its open time. Bars outside the session or
    /// off the base's boundaries are left out. Returns the bars kept.
    #[allow(dead_code)] // written from WP9 and WP11 on
    pub fn write(&self, symbol: &str, base: Interval, candles: &[Candle]) -> anyhow::Result<usize> {
        self.write_at(symbol, base, candles, now_ms())
    }

    #[allow(dead_code)] // as `write`
    pub fn write_at(&self, symbol: &str, base: Interval, candles: &[Candle], now: i64) -> anyhow::Result<usize> {
        if !matches!(base, Interval::M1 | Interval::M5) {
            return Err(anyhow!("intraday bars are kept at 1m and 5m, not {}", base.as_str()));
        }
        let market = Self::market(symbol)?;
        let mut kept: BTreeMap<i64, &Candle> = BTreeMap::new();
        for c in candles.iter().filter(|c| in_session(c.open_time) && base.align(c.open_time) == c.open_time) {
            kept.insert(c.open_time, c);
        }
        if kept.is_empty() {
            return Ok(0);
        }
        let text: Vec<[String; 5]> = kept
            .values()
            .map(|c| {
                let (o, cl) = (c.open, c.close);
                let px = |v: f64| format!("{v:.2}");
                [px(o), px(c.high.max(o).max(cl)), px(c.low.min(o).min(cl)), px(cl), format!("{:.0}", c.volume.max(0.0))]
            })
            .collect();
        let raw: Vec<RawCandle<'_>> = kept
            .keys()
            .zip(&text)
            .map(|(&t, [open, high, low, close, volume])| RawCandle { open_time: t, open, high, low, close, volume, quote_volume: None, taker_buy_volume: None, trades: None })
            .collect();
        let ticks = TickCandles::from_raw(base, &raw)?;
        let _one_at_a_time = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(first) = self.dir.merge_write(&market, base, &ticks, now) {
            // A file that cannot be read (cut short by a crash or a full disk) would refuse every
            // write and every read of this market for good: set it aside and write again. Its
            // days are fetched again by the backfill, as nothing on disk covers them now.
            let aside = self.set_aside_unreadable(&market, base);
            if aside == 0 {
                return Err(anyhow::Error::new(first).context(format!("keeping {symbol}'s {} bars", base.as_str())));
            }
            tracing::warn!(symbol, base = base.as_str(), files = aside, error = %first, "intraday bars: unreadable files set aside (.unreadable), written again");
            self.dir.merge_write(&market, base, &ticks, now).with_context(|| format!("keeping {symbol}'s {} bars", base.as_str()))?;
        }
        Ok(raw.len())
    }

    /// Renames every file of `market`'s `base` that does not read to `….unreadable`; how many.
    fn set_aside_unreadable(&self, market: &MarketRef, base: Interval) -> usize {
        let Ok(periods) = self.dir.periods(market, base) else { return 0 };
        let mut n = 0;
        for p in periods {
            if self.dir.read(market, base, p).is_err() {
                let path = self.dir.path(market, base, p);
                let to = path.with_extension("gz.unreadable");
                if std::fs::rename(&path, &to).is_ok() {
                    n += 1;
                }
            }
        }
        n
    }

    /// The kept bars of `base` with `from <= open time < to`, as written: unadjusted, no live ones.
    pub fn read(&self, symbol: &str, base: Interval, from: i64, to: i64) -> anyhow::Result<Vec<Candle>> {
        let market = Self::market(symbol)?;
        Ok(self.dir.read_range(&market, base, from, to)?.map(|t| t.to_candles()).unwrap_or_default())
    }

    /// Bars as read straight from a store file, kept to the session and
    /// adjusted for `daily`'s corporate actions as a chart's are (Edge Lab's read).
    pub fn adjusted(&self, bars: Vec<Candle>, daily: &Daily) -> Vec<Candle> {
        adjust(bars.into_iter().filter(|c| in_session(c.open_time)).collect(), daily, self.adjust)
    }

    /// The first and last kept bars' open times of `base`, if any are kept.
    pub fn span(&self, symbol: &str, base: Interval) -> Option<(i64, i64)> {
        let market = Self::market(symbol).ok()?;
        let periods = self.dir.periods(&market, base).ok()?;
        let first = self.dir.read(&market, base, *periods.first()?).ok()??.open_time.first().copied()?;
        let last = periods.iter().rev().find_map(|p| self.dir.read(&market, base, *p).ok().flatten().and_then(|t| t.open_time.iter().max().copied()))?;
        Some((first, last.max(first)))
    }

    /// The IST days (days since the epoch, oldest first) with a kept bar of `base`:
    /// what the backfill rebuilds its cursors from when they are lost. One file a
    /// period read, a market at a time.
    pub fn days(&self, symbol: &str, base: Interval) -> Vec<i64> {
        let Ok(market) = Self::market(symbol) else { return Vec::new() };
        let Ok(periods) = self.dir.periods(&market, base) else { return Vec::new() };
        let mut days: Vec<i64> = periods.into_iter().filter_map(|p| self.dir.read(&market, base, p).ok().flatten()).flat_map(|t| t.open_time.into_iter().map(|ms| IstDate::of_ms(ms).0)).collect();
        days.sort_unstable();
        days.dedup();
        days
    }

    /// The first kept bar's open time of `base`, if any is kept.
    pub fn first(&self, symbol: &str, base: Interval) -> Option<i64> {
        let market = Self::market(symbol).ok()?;
        let first = *self.dir.periods(&market, base).ok()?.first()?;
        self.dir.read(&market, base, first).ok()??.open_time.first().copied()
    }

    /// Since when the live feed has watched `symbol` without a break; `None` when it is not streamed.
    pub fn watched_since(&self, symbol: &str) -> Option<i64> {
        let live = self.live.read().unwrap_or_else(|e| e.into_inner()).clone();
        live.and_then(|l| l.watched_since(symbol))
    }

    /// Today's REST bars into the live feed's holes (`LiveBars::fill`).
    pub fn fill_live(&self, symbol: &str, day: IstDate, bars: &[Candle], cut: i64) -> bool {
        let live = self.live.read().unwrap_or_else(|e| e.into_inner()).clone();
        live.is_some_and(|l| l.fill(symbol, day, bars, cut))
    }

    fn live_today(&self, symbol: &str) -> Vec<Candle> {
        let live = self.live.read().unwrap_or_else(|e| e.into_inner()).clone();
        live.map(|l| l.today(symbol)).unwrap_or_default()
    }

    /// A market's bars of `tf` as a chart asks: from `start` on (the first
    /// `limit`) when it is given, else the last `limit` up to `end`; the
    /// forming bar with them, adjusted for `daily`'s corporate actions. Empty
    /// when none are kept.
    pub fn bars(&self, symbol: &str, tf: ChartTimeframe, start: Option<i64>, end: Option<i64>, limit: usize, daily: &Daily) -> Vec<Candle> {
        let limit = limit.max(1);
        // Times far out of range would overflow the window's sums.
        let (start, end) = (start.map(|s| s.clamp(0, i64::MAX / 4)), end.map(|e| e.clamp(0, i64::MAX / 4)));
        let minutes = (tf.approx_ms() / MINUTE).max(1);
        let base = if minutes % 5 == 0 { Interval::M5 } else { Interval::M1 };
        let now = now_ms();
        let live = self.live_today(symbol);
        let earliest = [Interval::M1, Interval::M5].into_iter().filter_map(|b| self.first(symbol, b)).chain(live.first().map(|c| c.open_time)).min();
        let Some(earliest) = earliest else { return Vec::new() };
        let latest = live.last().map_or(now, |c| c.open_time.max(now)) + DAY;
        // Calendar days that hold `limit` bars, weekends and holidays counted, grown until enough are read.
        let per_day = (SESSION_MINUTES / minutes).max(1) as usize;
        let mut span = ((limit / per_day + 2) as i64 * 7 / 5 + 7) * DAY;
        loop {
            let (from, to) = match start {
                Some(s) => {
                    let from = tf.align_at(s, NSE_ANCHOR);
                    (from, end.map_or(from + span, |e| (e + 1).min(from + span)))
                }
                None => {
                    let to = end.map_or(latest, |e| e + 1);
                    (tf.align_at(to - span, NSE_ANCHOR), to)
                }
            };
            let bars = fold_at(&self.collect(symbol, base, from, to, &live, daily), tf, i64::MAX, NSE_ANCHOR);
            let mut bars: Vec<Candle> = bars.into_iter().filter(|c| start.is_none_or(|s| c.open_time >= s) && end.is_none_or(|e| c.open_time <= e)).collect();
            let exhausted = match start {
                Some(_) => to >= latest || end.is_some_and(|e| to > e),
                None => from <= earliest,
            };
            if bars.len() >= limit || exhausted {
                if start.is_some() {
                    bars.truncate(limit);
                } else if bars.len() > limit {
                    bars.drain(..bars.len() - limit);
                }
                return bars;
            }
            span *= 2;
        }
    }

    /// The bars of `base` in `[from, to)`: stored, a 5m day kept only in 1m
    /// folded from it, today's live ones over them, in session, adjusted.
    fn collect(&self, symbol: &str, base: Interval, from: i64, to: i64, live: &[Candle], daily: &Daily) -> Vec<Candle> {
        let read = |b: Interval| self.read(symbol, b, from, to).unwrap_or_else(|e| {
            tracing::warn!(error = format!("{e:#}"), symbol, base = b.as_str(), "reading intraday bars");
            Vec::new()
        });
        let mut by_time: BTreeMap<i64, Candle> = BTreeMap::new();
        if base == Interval::M5 {
            let fives = read(Interval::M5);
            let days: std::collections::HashSet<i64> = fives.iter().map(|c| c.open_time.div_euclid(DAY)).collect();
            by_time.extend(fives.into_iter().map(|c| (c.open_time, c)));
            // Days kept only in minutes (a shortlisted stock, a chart opened on demand).
            let ones = read(Interval::M1);
            let ones: Vec<Candle> = ones.into_iter().filter(|c| !days.contains(&c.open_time.div_euclid(DAY))).collect();
            by_time.extend(fold_at(&ones, ChartTimeframe::M5, i64::MAX, NSE_ANCHOR).into_iter().map(|c| (c.open_time, c)));
        } else {
            by_time.extend(read(Interval::M1).into_iter().map(|c| (c.open_time, c)));
        }
        let live: Vec<Candle> = live.iter().filter(|c| c.open_time >= from && c.open_time < to).cloned().collect();
        let live = if base == Interval::M5 { fold_at(&live, ChartTimeframe::M5, i64::MAX, NSE_ANCHOR) } else { live };
        union_live(&mut by_time, live);
        let bars: Vec<Candle> = by_time.into_values().filter(|c| in_session(c.open_time)).collect();
        adjust(bars, daily, self.adjust)
    }
}

/// Today's live bars over the stored ones: the stored keep their own up to
/// their last of the day, which LiveHub may have flushed half formed; from it
/// on, and wherever none is stored, the live ones.
fn union_live(stored: &mut BTreeMap<i64, Candle>, live: Vec<Candle>) {
    let Some(day) = live.first().map(|c| c.open_time.div_euclid(DAY) * DAY) else { return };
    let cut = stored.range(day..day + DAY).next_back().map_or(i64::MIN, |(t, _)| *t);
    for c in live {
        if c.open_time >= cut || !stored.contains_key(&c.open_time) {
            stored.insert(c.open_time, c);
        }
    }
}

/// Whether a bar opens inside NSE's session, 09:15 to 15:30 IST.
fn in_session(open_time: i64) -> bool {
    (NSE_ANCHOR..NSE_CLOSE).contains(&open_time.rem_euclid(DAY))
}

/// Each day's bars scaled as `scale_of` says: prices by the factor; volumes
/// by the inverse of every factor after the day, whatever the prices took:
/// the broker adjusts prices as of the day it is fetched, never volumes
/// (dhan-api.md §3.3), so a day fetched after a split has its prices
/// adjusted and its volume raw.
fn adjust(mut bars: Vec<Candle>, daily: &Daily, mode: Adjust) -> Vec<Candle> {
    if daily.actions.is_empty() || mode == Adjust::Off {
        return bars;
    }
    let mut i = 0;
    while i < bars.len() {
        let day = bars[i].open_time.div_euclid(DAY);
        let end = i + bars[i..].iter().take_while(|c| c.open_time.div_euclid(DAY) == day).count();
        let f = scale_of(day, bars[end - 1].close, daily, mode);
        let v: f64 = daily.actions.iter().filter(|(d, _)| *d > day).map(|(_, f)| *f).product();
        let v = if v.is_finite() && v > 0.0 { v } else { 1.0 };
        if f != 1.0 || v != 1.0 {
            for c in &mut bars[i..end] {
                c.open *= f;
                c.high *= f;
                c.low *= f;
                c.close *= f;
                c.volume /= v;
                c.quote_volume = None;
            }
        }
        i = end;
    }
    bars
}

/// What a day's bars are scaled by. Unadjusted, every factor after the day,
/// as the daily bars are. In `Auto` the broker may have adjusted for some of
/// them already (those before the day it was fetched): of the factors after
/// the day, a suffix is still to apply, and the one that brings the day's last
/// close nearest the adjusted daily close is taken. Without a daily close to
/// compare, every factor.
fn scale_of(day: i64, last_close: f64, daily: &Daily, mode: Adjust) -> f64 {
    let after: Vec<f64> = daily.actions.iter().filter(|(d, _)| *d > day).map(|(_, f)| *f).collect();
    let full: f64 = after.iter().product();
    match mode {
        Adjust::Off => 1.0,
        _ if after.is_empty() => 1.0,
        Adjust::On => full,
        Adjust::Auto => {
            let Some(&close) = daily.closes.get(&day).filter(|c| **c > 0.0) else { return full };
            if last_close <= 0.0 {
                return full;
            }
            let wanted = (close / last_close).ln();
            (0..=after.len()).map(|i| after[i..].iter().product::<f64>()).min_by(|a, b| (a.ln() - wanted).abs().total_cmp(&(b.ln() - wanted).abs())).unwrap_or(full)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tradoor_core::time::{iso_minute, parse_iso};

    struct Temp(std::path::PathBuf);

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn store(name: &str, adjust: Adjust) -> (Temp, Arc<Intraday>) {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!("tradoor-intraday-{name}-{}-{}-{}", std::process::id(), now_ms(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        (Temp(root.clone()), Intraday::with_adjust(&root, adjust))
    }

    fn t(s: &str) -> i64 {
        parse_iso(s).unwrap()
    }

    #[test]
    fn writes_at_once_from_many_threads_all_land() {
        let (_dir, s) = store("race", Adjust::Off);
        // The live flush and the backfill writing a closed month at once: each rolls the days into one file.
        let days: Vec<String> = (1..=12).map(|d| format!("2026-11-{d:02}")).collect();
        std::thread::scope(|scope| {
            for d in &days {
                let s = s.clone();
                scope.spawn(move || s.write_at("RELIANCE_NS", Interval::M5, &session(d, Interval::M5, 100.0), t("2026-12-20T12:00Z")).unwrap());
            }
        });
        let kept = s.read("RELIANCE_NS", Interval::M5, 0, i64::MAX).unwrap();
        assert_eq!(kept.len(), days.len() * 75, "every day's bars kept");
    }

    #[test]
    fn a_file_cut_short_is_set_aside_and_the_write_goes_through() {
        let (dir, s) = store("cut", Adjust::Off);
        let now = t("2026-12-20T12:00Z");
        s.write_at("MOQUALITY_NS", Interval::M5, &session("2026-11-03", Interval::M5, 100.0), now).unwrap();
        // The file cut short, as a crash or a full disk leaves it.
        let file = walk(&dir.0).into_iter().find(|p| p.to_string_lossy().ends_with(".tdc.gz")).expect("a file written");
        let bytes = std::fs::read(&file).unwrap();
        std::fs::write(&file, &bytes[..bytes.len() / 2]).unwrap();
        assert!(s.read("MOQUALITY_NS", Interval::M5, 0, i64::MAX).is_err(), "unreadable before");
        // The next write is not refused for good: the bad file is set aside, the new bars kept.
        s.write_at("MOQUALITY_NS", Interval::M5, &session("2026-11-04", Interval::M5, 101.0), now).unwrap();
        assert_eq!(s.read("MOQUALITY_NS", Interval::M5, 0, i64::MAX).unwrap().len(), 75, "the new day reads");
        assert!(walk(&dir.0).iter().any(|p| p.to_string_lossy().ends_with(".unreadable")), "the cut file kept aside");
    }

    fn walk(root: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() { out.extend(walk(&p)) } else { out.push(p) }
        }
        out
    }

    #[test]
    fn a_day_votes_on_whether_rest_holds_the_pre_open() {
        assert_eq!(open_vote(1_500.0, 1_000.0, 500.0), Some(true));
        assert_eq!(open_vote(1_020.0, 1_000.0, 500.0), Some(false));
        assert_eq!(open_vote(1_480.0, 1_000.0, 500.0), Some(true), "near enough");
        assert_eq!(open_vote(5_000.0, 1_000.0, 500.0), None, "neither");
        assert_eq!(open_vote(1_000.0, 1_000.0, 0.0), None, "no pre-open, nothing to tell");
    }

    #[test]
    fn the_rest_open_bar_is_calibrated_against_the_live_notes() {
        let (dir, s) = store("calibrate", Adjust::Off);
        assert!(!s.rest_0915_includes_preopen(), "false until learnt");
        let days = ["2026-12-07", "2026-12-08", "2026-12-09", "2026-12-10"];
        for d in days {
            let day: IstDate = d.parse().unwrap();
            s.note_opens(day, &[("RELIANCE_NS".into(), OpenNote { pre_open: 500, open5m: None })]).unwrap();
            s.note_opens(day, &[("RELIANCE_NS".into(), OpenNote { pre_open: 500, open5m: Some(1_000.0) })]).unwrap();
            assert_eq!(s.open_note("RELIANCE_NS", day), Some(OpenNote { pre_open: 500, open5m: Some(1_000.0) }));
        }
        // REST's bars hold the pre-open on two days: not yet three.
        for d in &days[..2] {
            s.calibrate("RELIANCE_NS", &[bar(t(d) + NSE_ANCHOR, 100.0, 1_500.0), bar(t(d) + NSE_ANCHOR + 5 * MINUTE, 100.0, 900.0)]);
        }
        assert_eq!(s.calibration().rest_0915_includes_preopen, None);
        // The same day again counts once: its note is gone.
        s.calibrate("RELIANCE_NS", &[bar(t(days[0]) + NSE_ANCHOR, 100.0, 1_500.0)]);
        assert_eq!((s.calibration().with, s.calibration().without), (2, 0));
        s.calibrate("RELIANCE_NS", &[bar(t(days[2]) + NSE_ANCHOR, 100.0, 1_510.0)]);
        assert!(s.rest_0915_includes_preopen());
        // Kept: a restart reads it back from the folder /data never serves.
        let again = Intraday::with_adjust(&dir.0, Adjust::Off);
        assert!(again.rest_0915_includes_preopen());
        assert!(dir.0.join("intraday/meta.json").is_file());
        assert!(!crate::api::public_data_path("/intraday/meta.json"));
        // A day without the pre-open, then the majority still says with.
        again.calibrate("RELIANCE_NS", &[bar(t(days[3]) + NSE_ANCHOR, 100.0, 1_000.0)]);
        assert_eq!((again.calibration().with, again.calibration().without), (3, 1));
        assert!(again.rest_0915_includes_preopen());
    }

    fn bar(at: i64, close: f64, volume: f64) -> Candle {
        Candle { open_time: at, open: close, high: close + 1.0, low: close - 1.0, close, volume, quote_volume: None, taker_buy: None }
    }

    /// A whole session of `base` bars on `day` (`YYYY-MM-DD`), closing at `close`, volume 10 each.
    fn session(day: &str, base: Interval, close: f64) -> Vec<Candle> {
        let open = t(day) + NSE_ANCHOR;
        let step = base.ms().unwrap();
        (0..(SESSION_MINUTES * MINUTE / step)).map(|i| bar(open + i * step, close, 10.0)).collect()
    }

    /// Bar open times as IST clock times.
    fn ist(bars: &[Candle]) -> Vec<String> {
        bars.iter().map(|c| iso_minute(c.open_time + 330 * MINUTE)[11..].to_string()).collect()
    }

    struct Fake(Vec<Candle>);

    impl LiveBars for Fake {
        fn today(&self, symbol: &str) -> Vec<Candle> {
            if symbol == "RELIANCE_NS" { self.0.clone() } else { Vec::new() }
        }
    }

    #[test]
    fn five_minutes_fold_to_fifteen_and_hours_from_09_15() {
        let (_tmp, s) = store("fold", Adjust::Auto);
        s.write("RELIANCE_NS", Interval::M5, &session("2026-12-11", Interval::M5, 100.0)).unwrap();
        let daily = Daily::default();
        let all = |tf| s.bars("RELIANCE_NS", tf, None, None, 1000, &daily);
        let fifteen = all(ChartTimeframe::M15);
        assert_eq!(fifteen.len(), 25);
        assert_eq!(ist(&fifteen)[..2], ["09:15", "09:30"]);
        assert_eq!(fifteen[0].volume, 30.0);
        let hours = all(ChartTimeframe::H1);
        assert_eq!(ist(&hours), ["09:15", "10:15", "11:15", "12:15", "13:15", "14:15", "15:15"]);
        assert_eq!(hours[0].volume, 120.0);
        assert_eq!(hours[6].volume, 30.0, "the last hour is the quarter to the close");
        assert_eq!(ist(&all(ChartTimeframe::H4)), ["09:15", "13:15"]);
        assert_eq!(all(timeframe("5m").unwrap()).len(), 75);
        assert!(all(ChartTimeframe::M1).is_empty(), "no minutes are kept");
        assert!(s.bars("TCS_NS", ChartTimeframe::M15, None, None, 100, &daily).is_empty(), "nothing kept, nothing served");
    }

    #[test]
    fn limits_starts_and_ends_cut_as_the_daily_path_does() {
        let (_tmp, s) = store("range", Adjust::Auto);
        for day in ["2026-12-08", "2026-12-09", "2026-12-10", "2026-12-11"] {
            s.write("RELIANCE_NS", Interval::M5, &session(day, Interval::M5, 100.0)).unwrap();
        }
        let daily = Daily::default();
        let last = s.bars("RELIANCE_NS", ChartTimeframe::H1, None, None, 10, &daily);
        assert_eq!(last.len(), 10);
        assert_eq!(last.last().unwrap().open_time, t("2026-12-11T09:45Z"));
        let from = s.bars("RELIANCE_NS", ChartTimeframe::H1, Some(t("2026-12-09T00:00Z")), None, 3, &daily);
        assert_eq!(from.iter().map(|c| c.open_time).collect::<Vec<_>>(), [t("2026-12-09T03:45Z"), t("2026-12-09T04:45Z"), t("2026-12-09T05:45Z")]);
        let upto = s.bars("RELIANCE_NS", ChartTimeframe::H1, None, Some(t("2026-12-09T23:00Z")), 500, &daily);
        assert_eq!(upto.len(), 14, "two sessions of seven hours");
        // A long history reached by growing the window.
        let many = s.bars("RELIANCE_NS", ChartTimeframe::M5, None, None, 300, &daily);
        assert_eq!(many.len(), 300);
        assert_eq!(s.bars("RELIANCE_NS", ChartTimeframe::M5, Some(i64::MIN), Some(i64::MAX), 5, &daily).len(), 5, "far times are taken as the ends");
    }

    #[test]
    fn minutes_fill_days_with_no_five_minutes_and_serve_one_minute() {
        let (_tmp, s) = store("bases", Adjust::Auto);
        s.write("RELIANCE_NS", Interval::M5, &session("2026-12-10", Interval::M5, 100.0)).unwrap();
        s.write("RELIANCE_NS", Interval::M1, &session("2026-12-11", Interval::M1, 200.0)).unwrap();
        let daily = Daily::default();
        let hours = s.bars("RELIANCE_NS", ChartTimeframe::H1, None, None, 100, &daily);
        assert_eq!(hours.len(), 14);
        assert_eq!(hours[7].close, 200.0);
        assert_eq!(hours[7].volume, 600.0);
        let minutes = s.bars("RELIANCE_NS", ChartTimeframe::M1, None, None, 1000, &daily);
        assert_eq!(minutes.len(), 375, "only the day kept in minutes");
        let threes = s.bars("RELIANCE_NS", timeframe("3m").unwrap(), None, None, 1000, &daily);
        assert_eq!(threes.len(), 125);
    }

    #[test]
    fn bars_outside_the_session_are_left_out() {
        let (_tmp, s) = store("session", Adjust::Auto);
        let mut bars = session("2026-12-11", Interval::M5, 100.0);
        // Dhan's index bar at the last tick, 19:45 IST.
        bars.push(bar(t("2026-12-11T14:15Z"), 100.0, 0.0));
        assert_eq!(s.write("NIFTY_50_NSEI", Interval::M5, &bars).unwrap(), 75);
        assert_eq!(s.read("NIFTY_50_NSEI", Interval::M5, 0, i64::MAX).unwrap().len(), 75);
        assert!(s.write("NIFTY_50_NSEI", Interval::H1, &bars).is_err());
    }

    #[test]
    fn todays_live_bars_join_the_stored_ones() {
        let (_tmp, s) = store("live", Adjust::Auto);
        let today = &iso_minute(now_ms())[..10];
        let open = t(today) + NSE_ANCHOR;
        // Flushed: the first ten minutes, the last of them half formed.
        let mut flushed: Vec<Candle> = (0..10).map(|i| bar(open + i * MINUTE, 100.0, 5.0)).collect();
        flushed[9].close = 101.0;
        s.write_at("RELIANCE_NS", Interval::M1, &flushed, now_ms()).unwrap();
        // Live: twelve minutes, its own figures.
        let live: Vec<Candle> = (0..12).map(|i| bar(open + i * MINUTE, 110.0, 7.0)).collect();
        s.set_live(Arc::new(Fake(live)));
        let daily = Daily::default();
        let minutes = s.bars("RELIANCE_NS", ChartTimeframe::M1, None, None, 100, &daily);
        assert_eq!(minutes.len(), 12);
        assert_eq!(minutes[0].close, 100.0, "the stored keep their own");
        assert_eq!(minutes[9].close, 110.0, "the stored last one, half formed, is the live one");
        assert_eq!(minutes[11].close, 110.0, "the live fill what was not flushed");
        let fives = s.bars("RELIANCE_NS", ChartTimeframe::M5, None, None, 100, &daily);
        assert_eq!(fives.len(), 3, "the minutes fold to fives, the forming one with them");
        assert_eq!(fives[2].volume, 14.0);
        // Nothing stored at all: the live alone.
        assert_eq!(s.bars("RELIANCE_NS", ChartTimeframe::M15, None, None, 100, &daily).len(), 1);
    }

    #[test]
    fn a_split_scales_the_days_before_it() {
        let split = t("2026-12-10").div_euclid(DAY);
        // Unadjusted: 200 before a two-for-one split, 100 from its ex-date.
        let write = |s: &Intraday| {
            s.write("RELIANCE_NS", Interval::M5, &session("2026-12-09", Interval::M5, 200.0)).unwrap();
            s.write("RELIANCE_NS", Interval::M5, &session("2026-12-10", Interval::M5, 100.0)).unwrap();
        };
        // The daily bars, adjusted: 100 on both days.
        let daily = Daily { actions: vec![(split, 0.5)], closes: HashMap::from([(split - 1, 100.0), (split, 100.0)]) };
        for mode in [Adjust::Auto, Adjust::On] {
            let (_tmp, s) = store("split", mode);
            write(&s);
            let hours = s.bars("RELIANCE_NS", ChartTimeframe::H1, None, None, 100, &daily);
            assert_eq!(hours[0].close, 100.0, "{mode:?}: the day before the split halves");
            assert_eq!(hours[0].volume, 240.0, "{mode:?}: and its volume doubles");
            assert_eq!(hours[7].close, 100.0, "{mode:?}: the ex-date stands");
        }
        let (_tmp, s) = store("split-off", Adjust::Off);
        write(&s);
        assert_eq!(s.bars("RELIANCE_NS", ChartTimeframe::H1, None, None, 100, &daily)[0].close, 200.0);
        // The broker's history adjusted already: auto leaves its prices, on would halve them again.
        let (_tmp, s) = store("split-adjusted", Adjust::Auto);
        s.write("RELIANCE_NS", Interval::M5, &session("2026-12-09", Interval::M5, 100.0)).unwrap();
        let hours = s.bars("RELIANCE_NS", ChartTimeframe::H1, None, None, 100, &daily);
        assert_eq!(hours[0].close, 100.0);
        // Dhan never adjusts volumes (dhan-api.md §3.3): they double all the same, or the
        // day before a split trades half the shares of the days after it (RVol's baseline).
        assert_eq!(hours[0].volume, 240.0, "a price-adjusted day's volume still scales");
    }

    #[test]
    fn auto_takes_the_factors_the_broker_had_not_applied() {
        // Two actions after the day: a bonus (0.5) applied by the broker when fetched, a split (0.2) after.
        let daily = Daily { actions: vec![(10, 0.5), (20, 0.2)], closes: HashMap::from([(5, 10.0)]) };
        assert_eq!(scale_of(5, 100.0, &daily, Adjust::Auto), 0.1, "fetched raw: both");
        assert!((scale_of(5, 50.0, &daily, Adjust::Auto) - 0.2).abs() < 1e-12, "fetched after the bonus: the split only");
        assert_eq!(scale_of(5, 10.2, &daily, Adjust::Auto), 1.0, "fetched after both: none");
        assert_eq!(scale_of(5, 100.0, &Daily { closes: HashMap::new(), ..daily }, Adjust::Auto), 0.1 * 1.0, "no daily close: every factor");
    }

    #[test]
    fn lengths_served() {
        for ok in ["1m", "3m", "5m", "15m", "30m", "1h", "2h", "4h"] {
            assert!(timeframe(ok).is_some(), "{ok}");
        }
        for no in ["1d", "1w", "1M", "30s", "nope"] {
            assert!(timeframe(no).is_none(), "{no}");
        }
        assert!(serves("RELIANCE_NS") && serves("NIFTY_50_NSEI") && !serves("RELIANCE_BO") && !serves("SEC_BANKS_SX"));
        assert_eq!(Adjust::parse("OFF"), Some(Adjust::Off));
        assert_eq!(Adjust::parse("maybe"), None);
    }
}
