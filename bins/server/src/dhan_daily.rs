//! NSE stocks' and indices' daily bars before the bhavcopy's history, from the
//! broker's daily chart API (Dhan: RELIANCE from 2002, NIFTY 50 from 2006),
//! joined before the bhavcopy's days into one series (docs/brokers/dhan-api.md §3).
//!
//! Fetched once a market by the intraday backfill (`intraday_backfill.rs`,
//! its daily stage, before any 5m window): one request from 1990 up to a few
//! weeks past `TRADOOR_BHAVCOPY_FROM` (the overlap the join is measured on),
//! kept as the broker gave it, one file a market:
//! `{data}/dhan-daily/{SYMBOL}.tdc.gz` (the series codec, daily). The
//! bhavcopy stays authoritative from its first day on; these bars only go
//! before it.
//!
//! What the broker's daily bars are (checked against Dhan, December 2026):
//! prices are back-adjusted as of the day they are fetched, for splits,
//! bonuses and demergers alike (RELIANCE's 1:1 bonuses of September 2017 and
//! October 2024 leave no step: 25 Oct 2024 is 1327.85, NSE's 2655.70 halved;
//! TATASTEEL's 1:10 split of July 2022 and HDFCBANK's 1:2 of September 2019
//! the same), and rounded to the paisa; volumes are NOT adjusted (TATASTEEL
//! 5.3 M the day before its split, 137 M on it). The bhavcopy's prices are
//! adjusted for the splits and bonuses NSE's PR files name (bhavcopy.rs), and
//! its volumes by the inverse. So at the join (`join`):
//! - prices are scaled by the median, over the overlap days, of the
//!   bhavcopy's close over the broker's: what the broker adjusted that the
//!   bhavcopy does not (RELIANCE's 2023 demerger: ~1.1), or the other way;
//!   within 0.2% of 1, none;
//! - volumes by the overlap's median volume ratio, or exactly by the inverse
//!   of the known splits and bonuses after the join where that is near it.
//!   A split or bonus before the join leaves its step in the volumes (the
//!   broker's are raw and nothing here knows those actions).
//!
//! Each stock's join is checked (`audit`, after the backfill's daily stage)
//! and written to `{data}/dhan-daily/joins.json`: the ratios, how far the
//! overlap days disagree (past 3% is listed), the markets with no overlap
//! (not joined), and every day before the join that moved 40% or more,
//! named by the split or bonus ratio it looks like, for a look: the broker
//! adjusts its history, so such a move is a real one or an action it missed.
//!
//! The broker's data: joined only into a signed-in account's bars
//! (`indices.rs`), as its intraday bars are.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::Context;
use serde::Serialize;
use tradoor_codec::TickCandles;
use tradoor_core::time::DAY;
use tradoor_core::{Candle, Interval};

/// Days past the bhavcopy's first that the broker's daily bars are fetched to:
/// the overlap the join is measured on (about 30 sessions).
pub const OVERLAP_DAYS: i64 = 45;
/// The first day asked for: before any the broker has (Dhan's earliest is 2002).
pub const DAILY_FLOOR: (i64, u32, u32) = (1990, 1, 1);
/// A price ratio this near 1 is taken as 1: the broker's rounding to the paisa.
const SNAP_PRICE: f64 = 0.002;
/// A volume ratio this near the known actions' inverse (or 1) is taken as it.
const SNAP_VOLUME: f64 = 0.15;
/// Overlap days farther than this from the median ratio are reported.
pub const DISAGREE: f64 = 0.03;
/// A day's close this far from the last (0.6 or 1.4 times it) is reported.
const BIG_MOVE: f64 = 0.4;
/// Split and bonus ratios a big move is named by: older over newer price.
const LIKE: [(f64, &str); 12] = [
    (2.0, "1:1 bonus or 2-for-1 split"),
    (1.5, "1:2 bonus"),
    (3.0, "2:1 bonus or 3-for-1 split"),
    (4.0, "3:1 bonus or 4-for-1 split"),
    (5.0, "5-for-1 split"),
    (10.0, "10-for-1 split"),
    (4.0 / 3.0, "1:3 bonus"),
    (1.25, "1:4 bonus"),
    (2.5, "2-for-5 split"),
    (0.5, "1-for-2 consolidation"),
    (0.2, "1-for-5 consolidation"),
    (0.1, "1-for-10 consolidation"),
];

/// The broker's daily bars, one file a market.
pub struct DhanDaily {
    dir: PathBuf,
    /// Moves with every write: the joined answers built on the last are stale.
    generation: AtomicU64,
    cache: Mutex<HashMap<String, Arc<Vec<Candle>>>>,
}

static HANDLE: OnceLock<Arc<DhanDaily>> = OnceLock::new();

/// The store, once opened (`open_global`).
pub fn handle() -> Option<Arc<DhanDaily>> {
    HANDLE.get().cloned()
}

/// Opens the store under `{data_dir}/dhan-daily/` for the whole server.
pub fn open_global(data_dir: &Path) -> Arc<DhanDaily> {
    HANDLE.get_or_init(|| DhanDaily::open(data_dir)).clone()
}

impl DhanDaily {
    pub fn open(data_dir: &Path) -> Arc<Self> {
        Arc::new(Self { dir: data_dir.join("dhan-daily"), generation: AtomicU64::new(0), cache: Mutex::new(HashMap::new()) })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    fn path(&self, symbol: &str) -> Option<PathBuf> {
        // Symbols are the series' own (`RELIANCE_NS`): letters, digits and `_`.
        symbol.chars().all(|c| c.is_ascii_alphanumeric() || c == '_').then(|| self.dir.join(format!("{symbol}.tdc.gz")))
    }

    /// Keeps `bars` (oldest first, one request's answer) as `symbol`'s, in
    /// place of what was kept. Returns the bars kept; none kept writes nothing.
    pub fn write(&self, symbol: &str, bars: &[Candle]) -> anyhow::Result<usize> {
        let path = self.path(symbol).with_context(|| format!("{symbol} is no symbol"))?;
        let mut by_day: BTreeMap<i64, &Candle> = BTreeMap::new();
        for c in bars.iter().filter(|c| c.close > 0.0 && c.open_time.rem_euclid(DAY) == 0) {
            by_day.insert(c.open_time, c);
        }
        if by_day.is_empty() {
            return Ok(0);
        }
        let rows: Vec<(i64, [f64; 4], f64)> = by_day.values().map(|c| (c.open_time, [c.open, c.high, c.low, c.close], c.volume)).collect();
        let bytes = crate::bhavcopy::ticks_of(&rows)?.encode_gz()?;
        std::fs::create_dir_all(&self.dir)?;
        let tmp = path.with_extension("gz.tmp");
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, &path)?;
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).remove(symbol);
        self.generation.fetch_add(1, Ordering::Relaxed);
        Ok(rows.len())
    }

    /// `symbol`'s bars as the broker gave them, oldest first; none kept, none.
    /// Whether any of `symbol`'s older days are kept (the backfill's cursors rebuilt from it).
    pub fn kept(&self, symbol: &str) -> bool {
        self.path(symbol).is_some_and(|p| p.exists())
    }

    pub fn read(&self, symbol: &str) -> Arc<Vec<Candle>> {
        if let Some(bars) = self.cache.lock().unwrap_or_else(|e| e.into_inner()).get(symbol) {
            return bars.clone();
        }
        let bars = Arc::new(
            self.path(symbol)
                .and_then(|p| std::fs::read(p).ok())
                .and_then(|b| TickCandles::decode_gz(&b).ok())
                .map(|t| t.to_candles())
                .unwrap_or_default(),
        );
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= 512 {
            cache.clear();
        }
        cache.insert(symbol.to_string(), bars.clone());
        bars
    }

    /// As `read`, without keeping what it reads: for a pass over every market
    /// (sector_season.rs), which would only push the charts' markets out of the cache.
    pub fn read_passing(&self, symbol: &str) -> Arc<Vec<Candle>> {
        if let Some(bars) = self.cache.lock().unwrap_or_else(|e| e.into_inner()).get(symbol) {
            return bars.clone();
        }
        Arc::new(self.path(symbol).and_then(|p| std::fs::read(p).ok()).and_then(|b| TickCandles::decode_gz(&b).ok()).map(|t| t.to_candles()).unwrap_or_default())
    }

    /// The markets kept, by symbol.
    pub fn symbols(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else { return Vec::new() };
        let mut out: Vec<String> = entries.flatten().filter_map(|e| e.file_name().to_str()?.strip_suffix(".tdc.gz").map(str::to_string)).collect();
        out.sort();
        out
    }

    /// Checks every kept market's join against the bhavcopy's bars (`first_bars`:
    /// a symbol's first bars, oldest first, and its known volume factor) and
    /// writes `joins.json`. Returns what it found.
    pub fn audit(&self, first_bars: impl Fn(&str) -> Option<(Vec<Candle>, Option<f64>)>) -> Audit {
        let mut audit = Audit::default();
        for symbol in self.symbols() {
            let older = self.read(&symbol);
            let Some((newer, vol)) = first_bars(&symbol) else { continue };
            audit.markets += 1;
            match join(&older, &newer, vol) {
                Some(j) => {
                    audit.joined += 1;
                    if j.report.spread > DISAGREE {
                        audit.disagree.push(JoinRow { symbol: symbol.clone(), report: j.report.clone() });
                    }
                    if j.report.ratio != 1.0 {
                        audit.scaled += 1;
                    }
                    audit.moves.extend(j.report.moves.iter().map(|m| (symbol.clone(), m.clone())));
                    audit.joins.push(JoinRow { symbol, report: j.report });
                }
                None if older.iter().any(|c| newer.first().is_some_and(|n| c.open_time < n.open_time)) => audit.no_overlap.push(symbol),
                None => {}
            }
        }
        let body = serde_json::json!({
            "markets": audit.markets,
            "joined": audit.joined,
            "scaled": audit.scaled,
            "noOverlap": audit.no_overlap,
            "disagree": audit.disagree,
            "bigMoves": audit.moves.iter().map(|(s, m)| serde_json::json!({ "symbol": s, "day": m.day, "move": m.change, "like": m.like })).collect::<Vec<_>>(),
            "joins": audit.joins,
        });
        let path = self.dir.join("joins.json");
        let tmp = self.dir.join("joins.json.tmp");
        if let Err(e) = serde_json::to_vec_pretty(&body).map_err(anyhow::Error::from).and_then(|b| Ok(std::fs::write(&tmp, b)?)).and_then(|()| Ok(std::fs::rename(&tmp, &path)?)) {
            tracing::warn!(error = format!("{e:#}"), "writing dhan-daily/joins.json");
        }
        audit
    }
}

/// What `audit` found.
#[derive(Default, Debug)]
pub struct Audit {
    pub markets: usize,
    pub joined: usize,
    /// Joins whose prices were scaled (the ratio not 1).
    pub scaled: usize,
    pub no_overlap: Vec<String>,
    pub disagree: Vec<JoinRow>,
    pub moves: Vec<(String, Move)>,
    joins: Vec<JoinRow>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JoinRow {
    pub symbol: String,
    #[serde(flatten)]
    pub report: JoinReport,
}

/// How one market's broker bars were joined before the bhavcopy's.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JoinReport {
    /// The bhavcopy's first day, `YYYY-MM-DD`.
    pub join: String,
    /// The broker's first day.
    pub first: String,
    /// Bars before the join.
    pub bars: usize,
    /// Overlap days compared.
    pub overlap: usize,
    /// Older prices scaled by this.
    pub ratio: f64,
    /// Older volumes scaled by this.
    pub volume: f64,
    /// The farthest an overlap day's ratio was from `ratio`, as a share.
    pub spread: f64,
    /// Days before the join that moved 40% or more.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub moves: Vec<Move>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Move {
    pub day: String,
    /// The close over the last close, less 1.
    pub change: f64,
    /// The split or bonus it looks like, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub like: Option<&'static str>,
}

/// The broker's bars before the newer series, scaled to it, and how.
#[derive(Debug)]
pub struct Joined {
    pub bars: Vec<Candle>,
    pub report: JoinReport,
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 })
}

fn day_text(ms: i64) -> String {
    let (y, m, d) = tradoor_core::time::civil_from_days(ms.div_euclid(DAY));
    format!("{y:04}-{m:02}-{d:02}")
}

/// What a move of `r` (close over last close) looks like, older over newer.
fn like(r: f64) -> Option<&'static str> {
    let older_over_newer = 1.0 / r;
    LIKE.iter().find(|(k, _)| (older_over_newer / k - 1.0).abs() < 0.03).map(|(_, name)| *name)
}

/// Joins `older` (the broker's daily bars, oldest first) before `newer` (the
/// bhavcopy's first bars, oldest first, through the overlap): `older`'s bars
/// before `newer`'s first, prices scaled by the overlap's median close ratio
/// (1 within 0.2%), volumes by its median volume ratio, or exactly
/// `volume_known` (the inverse of the known splits and bonuses after the
/// join) where it is within 15% of that. `None` when there is nothing before
/// `newer` or no overlap day to measure on.
pub fn join(older: &[Candle], newer: &[Candle], volume_known: Option<f64>) -> Option<Joined> {
    let first = newer.first()?.open_time;
    let before = older.partition_point(|c| c.open_time < first);
    if before == 0 {
        return None;
    }
    let by_day: HashMap<i64, &Candle> = newer.iter().map(|c| (c.open_time, c)).collect();
    let (mut prices, mut volumes) = (Vec::new(), Vec::new());
    let mut newer_volume = false;
    for o in &older[before..] {
        let Some(n) = by_day.get(&o.open_time) else { continue };
        if o.close > 0.0 && n.close > 0.0 {
            prices.push(n.close / o.close);
        }
        newer_volume |= n.volume > 0.0;
        if o.volume > 0.0 && n.volume > 0.0 {
            volumes.push(n.volume / o.volume);
        }
    }
    let overlap = prices.len();
    let mut ratio = median(prices.clone())?;
    if (ratio - 1.0).abs() < SNAP_PRICE {
        ratio = 1.0;
    }
    let spread = prices.iter().map(|r| (r / ratio - 1.0).abs()).fold(0.0, f64::max);
    let volume = match median(volumes) {
        None if !newer_volume => 0.0,
        None => volume_known.unwrap_or(1.0),
        Some(v) => match volume_known {
            Some(k) if (v / k - 1.0).abs() < SNAP_VOLUME => k,
            _ if (v - 1.0).abs() < SNAP_VOLUME => 1.0,
            _ => v,
        },
    };
    let bars: Vec<Candle> = older[..before]
        .iter()
        .map(|c| Candle { open: c.open * ratio, high: c.high * ratio, low: c.low * ratio, close: c.close * ratio, volume: (c.volume * volume).round(), ..*c })
        .collect();
    let mut moves = Vec::new();
    let closes: Vec<(i64, f64)> = bars.iter().map(|c| (c.open_time, c.close)).chain(newer.first().map(|c| (c.open_time, c.close))).collect();
    for w in closes.windows(2) {
        let (prev, (t, c)) = (w[0].1, w[1]);
        if prev <= 0.0 {
            continue;
        }
        let r = c / prev;
        if r <= 1.0 - BIG_MOVE || r >= 1.0 + BIG_MOVE {
            moves.push(Move { day: day_text(t), change: r - 1.0, like: like(r) });
        }
    }
    let report = JoinReport { join: day_text(first), first: day_text(bars[0].open_time), bars: bars.len(), overlap, ratio, volume, spread, moves };
    Some(Joined { bars, report })
}

/// The inverse of the splits and bonuses after `first` (`actions`: day since
/// the epoch and the factor older prices were scaled by): what the bhavcopy's
/// volumes are of the raw ones there. `None` when there are none.
pub fn volume_known(actions: &[(i64, f64)], first: i64) -> Option<f64> {
    let after: Vec<f64> = actions.iter().filter(|(d, _)| d * DAY > first).map(|(_, f)| *f).collect();
    (!after.is_empty()).then(|| 1.0 / after.iter().product::<f64>()).filter(|v| v.is_finite() && *v > 0.0)
}

/// `[from, to)` of the daily request: from 1990 to `OVERLAP_DAYS` past the
/// bhavcopy's first day (UTC midnights, as the bars' days are).
pub fn window(bhav_first_day: i64) -> (i64, i64) {
    let (y, m, d) = DAILY_FLOOR;
    (tradoor_core::time::days_from_civil(y, m, d) * DAY, (bhav_first_day + OVERLAP_DAYS) * DAY)
}

/// A market's daily series: `days` (the bhavcopy's, adjusted), the broker's
/// before them joined on where `older` has any.
pub fn joined_days(days: &TickCandles, older: &[Candle], volume_known: impl FnOnce(i64) -> Option<f64>) -> Option<TickCandles> {
    if older.is_empty() || days.interval != Interval::D1 {
        return None;
    }
    let head = days.slice(i64::MIN, days.open_time.first()? + 2 * OVERLAP_DAYS * DAY).to_candles();
    let j = join(older, &head, volume_known(head.first()?.open_time))?;
    let rows: Vec<(i64, [f64; 4], f64)> = j.bars.iter().map(|c| (c.open_time, [c.open, c.high, c.low, c.close], c.volume)).collect();
    let older = crate::bhavcopy::ticks_of(&rows).ok()?;
    TickCandles::merge(&[older, days.clone()]).ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tradoor_core::time::days_from_civil;

    fn day(y: i64, m: u32, d: u32) -> i64 {
        days_from_civil(y, m, d) * DAY
    }

    fn bar(t: i64, close: f64, volume: f64) -> Candle {
        Candle { open_time: t, open: close, high: close * 1.01, low: close * 0.99, close, volume, ..Default::default() }
    }

    /// RELIANCE (NSE_EQ 2885) from Dhan's daily chart API, 28 Aug to 19 Sep 2017:
    /// smooth through the 1:1 bonus (ex-date 7 Sep 2017), already adjusted.
    const RELIANCE_2017: &str = include_str!("../../../crates/brokers/tests/fixtures/dhan/daily-reliance-20170828-20170919.json");
    /// 22 Oct to 4 Nov 2024: smooth through the 1:1 bonus of 28 Oct 2024 (25 Oct: 1327.85 = NSE's 2655.70 / 2).
    const RELIANCE_2024: &str = include_str!("../../../crates/brokers/tests/fixtures/dhan/daily-reliance-20241022-20241104.json");
    /// TATASTEEL (3499), 25 to 29 Jul 2022: prices adjusted for its 1:10 split (28 Jul), volumes not.
    const TATASTEEL_2022: &str = include_str!("../../../crates/brokers/tests/fixtures/dhan/daily-tatasteel-20220725-20220729.json");

    fn read(body: &str) -> Vec<Candle> {
        let v: serde_json::Value = serde_json::from_str(body).unwrap();
        let col = |k: &str| v[k].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect::<Vec<f64>>();
        let (t, o, h, l, c, vol) = (col("timestamp"), col("open"), col("high"), col("low"), col("close"), col("volume"));
        // Dhan's daily timestamps are 00:00 IST: the UTC midnight of that date, as kept.
        (0..t.len()).map(|i| Candle { open_time: ((t[i] as i64) * 1000 + 330 * 60_000).div_euclid(DAY) * DAY, open: o[i], high: h[i], low: l[i], close: c[i], volume: vol[i], ..Default::default() }).collect()
    }

    #[test]
    fn dhan_s_daily_history_is_adjusted_in_price_not_in_volume() {
        let rel = read(RELIANCE_2017);
        assert_eq!(rel.len(), 17);
        assert_eq!(rel[0].open_time, day(2017, 8, 28));
        let worst = rel.windows(2).map(|w| (w[1].close / w[0].close - 1.0).abs()).fold(0.0, f64::max);
        assert!(worst < 0.05, "no step at the 2017 bonus: {worst}");
        let rel = read(RELIANCE_2024);
        let oct25 = rel.iter().find(|c| c.open_time == day(2024, 10, 25)).unwrap();
        assert_eq!(oct25.close, 1327.85, "NSE's 2655.70, halved");
        let tata = read(TATASTEEL_2022);
        let (before, on) = (&tata[2], &tata[3]);
        assert_eq!((before.open_time, on.open_time), (day(2022, 7, 27), day(2022, 7, 28)));
        assert!((on.close / before.close - 1.0).abs() < 0.06, "prices adjusted for the 1:10 split");
        assert!(on.volume / before.volume > 20.0, "volumes not: {} then {}", before.volume, on.volume);
    }

    #[test]
    fn the_join_scales_the_older_bars_to_the_newer_at_their_overlap() {
        // The broker's bars: 10 days before the join at 100, then 5 overlap days at 100.
        let older: Vec<Candle> = (0..15).map(|i| bar(i * DAY, 100.0, 1_000.0)).collect();
        // The bhavcopy's from day 10, 10% higher (a demerger the broker adjusted for), volumes halved (a later 1:1 bonus).
        let newer: Vec<Candle> = (10..20).map(|i| bar(i * DAY, 110.0, 500.0)).collect();
        let j = join(&older, &newer, Some(0.5)).unwrap();
        assert_eq!(j.bars.len(), 10, "only the days before the join");
        assert!(j.bars.iter().all(|c| c.open_time < 10 * DAY));
        assert!((j.report.ratio - 1.1).abs() < 1e-9);
        assert_eq!(j.report.volume, 0.5, "the known bonus's inverse");
        assert_eq!(j.report.overlap, 5);
        assert!((j.bars[9].close - 110.0).abs() < 1e-9, "seamless: the last older close meets the first newer");
        assert_eq!(j.bars[0].volume, 500.0);
        assert!(j.report.moves.is_empty());
        assert_eq!(j.report.join, "1970-01-11");

        // A rounding difference is no adjustment.
        let newer: Vec<Candle> = (10..20).map(|i| bar(i * DAY, 100.1, 1_000.0)).collect();
        let j = join(&older, &newer, None).unwrap();
        assert_eq!((j.report.ratio, j.report.volume), (1.0, 1.0));
        assert_eq!(j.bars[0].close, 100.0);

        // No overlap: no join. Nothing before: none.
        assert!(join(&older[..10], &newer, None).is_none());
        assert!(join(&older[10..], &newer, None).is_none());
        // The bhavcopy with no volume (an index): none before either.
        let newer: Vec<Candle> = (10..20).map(|i| bar(i * DAY, 100.0, 0.0)).collect();
        assert_eq!(join(&older, &newer, None).unwrap().bars[0].volume, 0.0);
    }

    #[test]
    fn overlap_days_that_disagree_and_big_moves_are_reported() {
        let mut older: Vec<Candle> = (0..15).map(|i| bar(i * DAY, if i < 5 { 200.0 } else { 100.0 }, 1_000.0)).collect();
        older[12].close = 120.0;
        let newer: Vec<Candle> = (10..20).map(|i| bar(i * DAY, 100.0, 1_000.0)).collect();
        let j = join(&older, &newer, None).unwrap();
        assert_eq!(j.report.ratio, 1.0);
        assert!((j.report.spread - (1.0 - 100.0 / 120.0)).abs() < 1e-9, "{}", j.report.spread);
        assert_eq!(j.report.moves, vec![Move { day: "1970-01-06".into(), change: -0.5, like: Some("1:1 bonus or 2-for-1 split") }]);
    }

    #[test]
    fn known_actions_give_the_volume_factor() {
        assert_eq!(volume_known(&[(5, 0.5), (20, 0.2)], 10 * DAY), Some(5.0));
        assert_eq!(volume_known(&[(5, 0.5), (20, 0.2)], 1), Some(1.0 / (0.5 * 0.2)));
        assert_eq!(volume_known(&[(5, 0.5)], 10 * DAY), None);
    }

    #[test]
    fn kept_bars_read_back_and_join_into_the_days() {
        let dir = std::env::temp_dir().join(format!("tradoor-dhan-daily-{}-{}", std::process::id(), tradoor_store::now_ms()));
        let store = DhanDaily::open(&dir);
        let older: Vec<Candle> = (0..15).map(|i| bar(i * DAY, 100.0, 1_000.0)).collect();
        assert_eq!(store.write("RELIANCE_NS", &older).unwrap(), 15);
        assert_eq!(store.write("../x", &older).ok(), None);
        assert_eq!(store.write("EMPTY_NS", &[]).unwrap(), 0);
        assert_eq!(store.symbols(), vec!["RELIANCE_NS".to_string()]);
        let g = store.generation();
        let back = store.read("RELIANCE_NS");
        assert_eq!(back.len(), 15);
        assert_eq!((back[3].open_time, back[3].close, back[3].volume), (3 * DAY, 100.0, 1_000.0));

        let rows: Vec<(i64, [f64; 4], f64)> = (10..20).map(|i| (i * DAY, [110.0, 111.0, 109.0, 110.0], 500.0)).collect();
        let days = crate::bhavcopy::ticks_of(&rows).unwrap();
        let all = joined_days(&days, &back, |_| Some(0.5)).unwrap().to_candles();
        assert_eq!(all.len(), 20);
        assert_eq!((all[0].open_time, all[0].close, all[0].volume), (0, 110.0, 500.0));
        assert_eq!(all[10].close, 110.0);
        assert_eq!(all.windows(2).filter(|w| w[1].open_time <= w[0].open_time).count(), 0);

        let audit = store.audit(|s| (s == "RELIANCE_NS").then(|| (days.to_candles(), Some(0.5))));
        assert_eq!((audit.markets, audit.joined, audit.scaled), (1, 1, 1));
        let file: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("dhan-daily/joins.json")).unwrap()).unwrap();
        assert_eq!(file["joins"][0]["symbol"], "RELIANCE_NS");
        assert!((file["joins"][0]["ratio"].as_f64().unwrap() - 1.1).abs() < 1e-9);
        store.write("RELIANCE_NS", &older[..5]).unwrap();
        assert!(store.generation() > g);
        assert_eq!(store.read("RELIANCE_NS").len(), 5, "a write replaces the kept bars");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
