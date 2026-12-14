use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use tradoor_codec::manifest::{Manifest, PartitionInfo};
use tradoor_codec::partition::gunzip;
use tradoor_codec::{summarize, Period, TickCandles};
use tradoor_core::Interval;
use tradoor_venues::MarketRef;

use crate::{now_ms, sha256_hex, StoreError};

/// The bases history is kept at. Every chart timeframe folds from one of them.
/// Stored lengths. Minutes, hours and days for every market; five and fifteen
/// minutes and four hours too where the exchange keeps few bars of each
/// (Hyperliquid), so a chart at those lengths still reaches as far back as the
/// exchange served them.
pub const BASES: [Interval; 6] = [Interval::M1, Interval::M5, Interval::M15, Interval::H1, Interval::H4, Interval::D1];

/// A temporary name beside `path` that no other writer uses (this process's
/// id and a counter), hidden and not ending in `.tdc.gz`, so no reader lists
/// it as a partition and two writes at once never share one.
pub fn unique_tmp(path: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!(".{name}.{}.{}.tmp", std::process::id(), N.fetch_add(1, Ordering::Relaxed)))
}

#[derive(Clone, Debug)]
pub struct DataDir {
    root: PathBuf,
}

impl DataDir {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self { root: root.as_ref().to_path_buf() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn market_dir(&self, market: &MarketRef) -> PathBuf {
        self.root.join(market.venue.id()).join(&market.symbol)
    }

    pub fn path(&self, market: &MarketRef, base: Interval, period: Period) -> PathBuf {
        self.market_dir(market).join(base.as_str()).join(format!("{}.tdc.gz", period.name()))
    }

    pub fn manifest_path(&self, market: &MarketRef) -> PathBuf {
        self.market_dir(market).join("manifest.json")
    }

    pub fn exists(&self, market: &MarketRef, base: Interval, period: Period) -> bool {
        self.path(market, base, period).is_file()
    }

    pub fn modified(&self, market: &MarketRef, base: Interval, period: Period) -> Option<SystemTime> {
        fs::metadata(self.path(market, base, period)).ok()?.modified().ok()
    }

    /// Written to a temporary name and renamed into place, so a reader never sees
    /// half a file and a crash never leaves one behind under the real name.
    pub fn write(&self, market: &MarketRef, base: Interval, period: Period, ticks: &TickCandles) -> Result<(), StoreError> {
        let path = self.path(market, base, period);
        fs::create_dir_all(path.parent().expect("partition paths have a parent"))?;
        let tmp = unique_tmp(&path);
        fs::write(&tmp, ticks.lean().encode_gz()?)?;
        fs::rename(&tmp, &path).inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })?;
        Ok(())
    }

    pub fn read(&self, market: &MarketRef, base: Interval, period: Period) -> Result<Option<TickCandles>, StoreError> {
        match fs::read(self.path(market, base, period)) {
            Ok(bytes) => Ok(Some(TickCandles::decode_gz(&bytes)?)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn remove(&self, market: &MarketRef, base: Interval, period: Period) -> Result<(), StoreError> {
        match fs::remove_file(self.path(market, base, period)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    /// Periods on disk for one base, oldest first.
    pub fn periods(&self, market: &MarketRef, base: Interval) -> Result<Vec<Period>, StoreError> {
        let dir = self.market_dir(market).join(base.as_str());
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.into()),
        };
        let mut out: Vec<Period> = entries
            .filter_map(Result::ok)
            .filter_map(|e| e.file_name().to_str()?.strip_suffix(".tdc.gz").and_then(Period::parse))
            .collect();
        out.sort_by_key(|p| (p.start(), p.tier()));
        Ok(out)
    }

    /// The kept bars of one base with `from <= open_time < to`, from every file
    /// that reaches into the range; `None` when no file does.
    pub fn read_range(&self, market: &MarketRef, base: Interval, from: i64, to: i64) -> Result<Option<TickCandles>, StoreError> {
        let mut periods: Vec<Period> = self.periods(market, base)?.into_iter().filter(|p| p.start() < to && p.end() > from).collect();
        // A finer file is the newer write where two overlap: it goes last and wins.
        periods.sort_by_key(|p| (std::cmp::Reverse(p.tier()), p.start()));
        let mut parts = Vec::new();
        for p in periods {
            if let Some(t) = self.read(market, base, p)? {
                parts.push(t.slice(from, to));
            }
        }
        Ok(TickCandles::merge(&parts)?.filter(|t| !t.is_empty()))
    }

    /// Merge `new` bars of one base into its files by open time, a new bar
    /// replacing a kept one of the same time, each into the file
    /// `Period::for_bar` puts it in as of `now`. Loose files the tiering has
    /// since outgrown (the days of a closed month, the months of a closed year
    /// where the base rolls up to years) are folded into the coarser file and
    /// removed, whether or not `new` touches them. Returns the files written.
    pub fn merge_write(&self, market: &MarketRef, base: Interval, new: &TickCandles, now: i64) -> Result<Vec<Period>, StoreError> {
        if new.interval != base {
            return Err(tradoor_codec::CodecError::MixedIntervals.into());
        }
        let on_disk = self.periods(market, base)?;
        // Every file to write: where the new bars go, and where outgrown files roll to.
        let mut targets: Vec<Period> = new.open_time.iter().map(|&t| Period::for_bar(base, t, now)).collect();
        targets.extend(on_disk.iter().map(|p| Period::for_bar(base, p.start(), now)).zip(&on_disk).filter(|(to, from)| to != *from).map(|(to, _)| to));
        targets.sort_by_key(|p| (p.start(), p.tier()));
        targets.dedup();
        let mut written = Vec::new();
        for target in targets {
            // The file itself first, then the finer ones inside it (newer writes), then the new bars.
            let mut inside: Vec<Period> = on_disk.iter().copied().filter(|p| *p != target && p.tier() < target.tier() && p.start() >= target.start() && p.end() <= target.end()).collect();
            inside.sort_by_key(|p| (std::cmp::Reverse(p.tier()), p.start()));
            let mut parts = Vec::new();
            for p in std::iter::once(target).chain(inside.iter().copied()) {
                if let Some(t) = self.read(market, base, p)? {
                    parts.push(t);
                }
            }
            let fresh = new.slice(target.start(), target.end());
            if !fresh.is_empty() {
                parts.push(fresh);
            }
            let Some(merged) = TickCandles::merge(&parts)? else { continue };
            if !merged.is_empty() {
                self.write(market, base, target, &merged)?;
                written.push(target);
            }
            for p in inside {
                self.remove(market, base, p)?;
            }
        }
        Ok(written)
    }

    /// Every market with a directory under the data root.
    pub fn markets(&self) -> Result<Vec<MarketRef>, StoreError> {
        let mut out = Vec::new();
        for venue in fs::read_dir(&self.root).into_iter().flatten().filter_map(Result::ok) {
            for symbol in fs::read_dir(venue.path()).into_iter().flatten().filter_map(Result::ok) {
                let (Some(v), Some(s)) = (venue.file_name().to_str().map(str::to_string), symbol.file_name().to_str().map(str::to_string)) else { continue };
                if let Some(m) = MarketRef::parse(&format!("{v}:{s}")) {
                    out.push(m);
                }
            }
        }
        out.sort();
        Ok(out)
    }

    /// Rebuild `manifest.json` from what is actually on disk.
    pub fn write_manifest(&self, market: &MarketRef) -> Result<Manifest, StoreError> {
        let mut bases = BTreeMap::new();
        for base in BASES {
            let mut list = Vec::new();
            for period in self.periods(market, base)? {
                let bytes = fs::read(self.path(market, base, period))?;
                let summary = summarize(&gunzip(&bytes)?)?;
                list.push(PartitionInfo {
                    period: period.name(),
                    rows: summary.rows,
                    bytes: bytes.len() as u64,
                    first_open: summary.first_open,
                    last_open: summary.last_open,
                    sha256: sha256_hex(&bytes),
                });
            }
            if !list.is_empty() {
                bases.insert(base.as_str().to_string(), list);
            }
        }
        let manifest = Manifest { market: market.to_string(), updated_at: now_ms(), bases };
        let path = self.manifest_path(market);
        fs::create_dir_all(path.parent().expect("manifest has a parent"))?;
        let tmp = unique_tmp(&path);
        fs::write(&tmp, serde_json::to_vec(&manifest)?)?;
        fs::rename(&tmp, &path).inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })?;
        Ok(manifest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tradoor_core::time::{parse_iso, HOUR, MINUTE};
    use tradoor_venues::Venue;

    struct Temp(PathBuf);

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn temp(name: &str) -> (Temp, DataDir) {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!("tradoor-store-{name}-{}-{}-{}", std::process::id(), now_ms(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        (Temp(root.clone()), DataDir::new(root))
    }

    fn t(s: &str) -> i64 {
        parse_iso(s).unwrap()
    }

    /// Bars of `base` at the times given, each closing at `close`.
    fn bars(base: Interval, times: &[i64], close: i64) -> TickCandles {
        let mut out = TickCandles { price_scale: 2, ..TickCandles::empty(base) };
        for &at in times {
            out.open_time.push(at);
            out.open.push(close);
            out.high.push(close);
            out.low.push(close);
            out.close.push(close);
            out.volume.push(1);
        }
        out
    }

    fn market() -> MarketRef {
        MarketRef::new(Venue::Index, "RELIANCE_NS").unwrap()
    }

    #[test]
    fn temporary_names_are_unique_and_never_partitions() {
        let (_tmp, dir) = temp("names");
        let path = dir.path(&market(), Interval::M5, Period::for_bar(Interval::M5, t("2026-12-14T04:00Z"), t("2026-12-14T05:00Z")));
        let (a, b) = (unique_tmp(&path), unique_tmp(&path));
        assert_ne!(a, b);
        assert!(!a.to_string_lossy().ends_with(".tdc.gz") && a.parent() == path.parent());
        dir.write(&market(), Interval::M5, Period::for_bar(Interval::M5, t("2026-12-14T04:00Z"), t("2026-12-14T05:00Z")), &bars(Interval::M5, &[t("2026-12-14T04:00Z")], 100)).unwrap();
        let left: Vec<_> = fs::read_dir(path.parent().unwrap()).unwrap().filter_map(Result::ok).map(|e| e.file_name()).collect();
        assert_eq!(left.len(), 1, "no temporary file left: {left:?}");
    }

    #[test]
    fn new_bars_win_and_old_ones_stay() {
        let (_tmp, dir) = temp("merge");
        let m = market();
        let now = t("2026-12-14T12:00Z");
        let day = t("2026-12-14T03:45Z");
        dir.merge_write(&m, Interval::M5, &bars(Interval::M5, &[day, day + 5 * MINUTE, day + 10 * MINUTE], 100), now).unwrap();
        let written = dir.merge_write(&m, Interval::M5, &bars(Interval::M5, &[day + 10 * MINUTE, day + 15 * MINUTE], 200), now).unwrap();
        assert_eq!(written, [Period::Day(2026, 12, 14)]);
        let got = dir.read_range(&m, Interval::M5, day, day + HOUR).unwrap().unwrap();
        assert_eq!(got.open_time, [day, day + 5 * MINUTE, day + 10 * MINUTE, day + 15 * MINUTE]);
        assert_eq!(got.close, [100, 100, 200, 200], "the newer write wins its bars, the older keeps the rest");
    }

    #[test]
    fn loose_days_roll_into_their_month_and_year() {
        let (_tmp, dir) = temp("roll");
        let m = market();
        let (a, b) = (t("2026-11-02T03:45Z"), t("2026-11-03T03:45Z"));
        // Written in November: each day its own file.
        dir.merge_write(&m, Interval::M1, &bars(Interval::M1, &[a], 1), t("2026-11-02T12:00Z")).unwrap();
        dir.merge_write(&m, Interval::M1, &bars(Interval::M1, &[b], 2), t("2026-11-03T12:00Z")).unwrap();
        assert_eq!(dir.periods(&m, Interval::M1).unwrap(), [Period::Day(2026, 11, 2), Period::Day(2026, 11, 3)]);
        // December's first write rolls November's days into a month file.
        let dec = t("2026-12-01T03:45Z");
        dir.merge_write(&m, Interval::M1, &bars(Interval::M1, &[dec], 3), t("2026-12-01T12:00Z")).unwrap();
        assert_eq!(dir.periods(&m, Interval::M1).unwrap(), [Period::Month(2026, 11), Period::Day(2026, 12, 1)]);
        let all = dir.read_range(&m, Interval::M1, 0, i64::MAX).unwrap().unwrap();
        assert_eq!(all.open_time, [a, b, dec]);
        assert_eq!(all.close, [1, 2, 3]);

        // Five minutes roll on to a year once it closes, with nothing new to write.
        dir.merge_write(&m, Interval::M5, &bars(Interval::M5, &[a, dec], 4), t("2026-12-01T12:00Z")).unwrap();
        assert_eq!(dir.periods(&m, Interval::M5).unwrap(), [Period::Month(2026, 11), Period::Day(2026, 12, 1)]);
        let written = dir.merge_write(&m, Interval::M5, &TickCandles::empty(Interval::M5), t("2027-01-02T00:00Z")).unwrap();
        assert_eq!(written, [Period::Year(2026)]);
        assert_eq!(dir.periods(&m, Interval::M5).unwrap(), [Period::Year(2026)]);
        assert_eq!(dir.read_range(&m, Interval::M5, 0, i64::MAX).unwrap().unwrap().open_time, [a, dec]);
    }

    #[test]
    fn a_late_bar_of_a_closed_month_goes_into_its_month_file() {
        let (_tmp, dir) = temp("late");
        let m = market();
        let (a, b) = (t("2026-11-02T03:45Z"), t("2026-11-02T03:46Z"));
        dir.merge_write(&m, Interval::M1, &bars(Interval::M1, &[a], 1), t("2026-12-05T00:00Z")).unwrap();
        dir.merge_write(&m, Interval::M1, &bars(Interval::M1, &[a, b], 5), t("2026-12-05T00:00Z")).unwrap();
        assert_eq!(dir.periods(&m, Interval::M1).unwrap(), [Period::Month(2026, 11)]);
        assert_eq!(dir.read_range(&m, Interval::M1, a, b + 1).unwrap().unwrap().close, [5, 5]);
        assert!(dir.read_range(&m, Interval::M1, 0, a).unwrap().is_none(), "nothing before the first bar");
        assert!(dir.merge_write(&m, Interval::M5, &bars(Interval::M1, &[a], 1), 0).is_err(), "bars of another base are refused");
    }
}
