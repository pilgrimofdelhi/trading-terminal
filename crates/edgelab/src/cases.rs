//! The shortlist mode's 5-min bars: read a chunk of sessions at a time, one
//! read per stock (its store files are decoded once for the chunk, not once
//! per day), kept compact (prices as f32 rounded back to the paisa, as the
//! server's own cache keeps them) and only for the stock-days some book
//! needs. A case is exactly what [`crate::run::load_case`] makes for the
//! universe mode: the same RVol baseline (the 30 sessions before), the same
//! trail warm-up (the 120 bars before).
//!
//! For the opening-range breakout each case also carries its opening range's
//! volume over the first 5, 15 and 30 minutes against the average of the same
//! window over the 14 sessions before (those with bars), and whether the range
//! closed up: what "in play" is ranked on, point in time.

use std::collections::HashMap;
use std::sync::Arc;

use tradoor_core::Candle;
use tradoor_core::time::MINUTE;
use tradoor_engine::Trail5m;

use crate::data::{DataSource, Day, session_open_ms};
use crate::run::{RVOL_LOOK_BACK, session_case, split_sessions};
use crate::sim::Case;

/// Sessions before a day whose opening ranges make its average.
pub const OR_LOOK_BACK: usize = 14;
/// The opening ranges kept: 5, 15 and 30 minutes.
pub const OR_MINUTES: [u32; 3] = [5, 15, 30];

/// One session's opening range figures.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OrStats {
    /// Volume in the first 5, 15, 30 minutes.
    pub vol: [f64; 3],
    /// The average of the same over the sessions before (none with fewer than 7 of them).
    pub avg: [Option<f64>; 3],
    /// The range closed above its open.
    pub up: [bool; 3],
}

impl OrStats {
    fn slot(minutes: u32) -> usize {
        OR_MINUTES.iter().position(|m| *m == minutes).unwrap_or(0)
    }

    /// The opening range's volume over its average.
    pub fn rvol(&self, minutes: u32) -> Option<f64> {
        let k = Self::slot(minutes);
        self.avg[k].filter(|a| *a > 0.0).map(|a| self.vol[k] / a)
    }

    pub fn up(&self, minutes: u32) -> bool {
        self.up[Self::slot(minutes)]
    }
}

/// A session's bars kept small.
#[derive(Clone, Debug)]
pub struct Compact {
    pub day: Day,
    /// Minutes from 09:15 IST of each bar's open, and its open, high, low, close, volume.
    bars: Vec<(i32, [f32; 5])>,
    rvol: Vec<f32>,
    trail0: Trail5m,
    pub or: Option<OrStats>,
}

fn round(x: f32) -> f64 {
    (x as f64 * 100.0).round() / 100.0
}

impl Compact {
    fn of(day: Day, bars: &[Candle], rvol: &[Option<f64>], trail0: Trail5m, or: Option<OrStats>) -> Self {
        let open = session_open_ms(day);
        Self {
            day,
            bars: bars.iter().map(|c| (((c.open_time - open) / MINUTE) as i32, [c.open as f32, c.high as f32, c.low as f32, c.close as f32, c.volume as f32])).collect(),
            rvol: rvol.iter().map(|r| r.map_or(f32::NAN, |r| r as f32)).collect(),
            trail0,
            or,
        }
    }

    /// The case a book trades.
    #[allow(clippy::too_many_arguments)]
    pub fn case(&self, cand: usize, stock: u32, symbol: Arc<str>, sector: Option<Arc<str>>, pdh: f64, atr: Option<f64>) -> Case {
        let open = session_open_ms(self.day);
        Case {
            cand,
            stock,
            symbol,
            sector,
            bars: self.bars.iter().map(|(m, v)| Candle { open_time: open + *m as i64 * MINUTE, open: round(v[0]), high: round(v[1]), low: round(v[2]), close: round(v[3]), volume: (v[4] as f64).round(), quote_volume: None, taker_buy: None }).collect(),
            rvol: self.rvol.iter().map(|r| (!r.is_nan()).then_some(*r as f64)).collect(),
            trail0: self.trail0.clone(),
            pdh,
            atr,
        }
    }
}

/// The opening range of `today` (sorted) and its average over `before` (oldest first).
pub fn or_stats(today: &[Candle], before: &[Vec<Candle>], day: Day) -> Option<OrStats> {
    let window = |bars: &[Candle], d: Day, m: u32| -> Option<(f64, f64, f64)> {
        let open = session_open_ms(d);
        let part: Vec<&Candle> = bars.iter().filter(|b| b.open_time >= open && b.open_time < open + m as i64 * MINUTE).collect();
        // A range needs every one of its 5-min bars.
        (part.len() == (m / 5) as usize).then(|| (part.iter().map(|b| b.volume.max(0.0)).sum(), part[0].open, part[part.len() - 1].close))
    };
    let mut st = OrStats::default();
    let mut any = false;
    for (k, &m) in OR_MINUTES.iter().enumerate() {
        let Some((v, o, c)) = window(today, day, m) else { continue };
        any = true;
        st.vol[k] = v;
        st.up[k] = c > o;
        let past: Vec<f64> = before.iter().rev().filter(|s| !s.is_empty()).take(OR_LOOK_BACK).filter_map(|s| window(s, crate::data::day_of_ms(s[0].open_time), m).map(|w| w.0)).collect();
        st.avg[k] = (past.len() >= OR_LOOK_BACK / 2).then(|| past.iter().sum::<f64>() / past.len() as f64);
    }
    any.then_some(st)
}

/// The cases of one chunk, by (stock, day).
#[derive(Default)]
pub struct Store {
    pub cases: HashMap<(u32, Day), Compact>,
    pub no_intraday: usize,
    pub no_baseline: usize,
}

/// Reads `wanted` (stock → the calendar indices of its days in the chunk),
/// one read per stock from 30 sessions before its first day to its last.
pub fn load(src: &dyn DataSource, symbols: &[Arc<str>], calendar: &[Day], wanted: &HashMap<u32, Vec<usize>>, trail_ema: u32, with_or: bool) -> Store {
    let mut store = Store::default();
    let mut stocks: Vec<&u32> = wanted.keys().collect();
    stocks.sort_unstable();
    for &stock in stocks {
        let idx = &wanted[&stock];
        let (Some(&lo), Some(&hi)) = (idx.iter().min(), idx.iter().max()) else { continue };
        let bars = src.intraday(&symbols[stock as usize], calendar[lo.saturating_sub(RVOL_LOOK_BACK)], calendar[hi]);
        // By IST day once, then each wanted day's case from its own slice of sessions.
        let mut by_day: HashMap<Day, Vec<Candle>> = HashMap::new();
        for b in bars {
            by_day.entry(crate::data::day_of_ms(b.open_time)).or_default().push(b);
        }
        for &c in idx {
            let day = calendar[c];
            let before: Vec<Day> = calendar[c.saturating_sub(RVOL_LOOK_BACK)..c].to_vec();
            let mut flat: Vec<Candle> = by_day.get(&day).cloned().unwrap_or_default();
            for d in &before {
                if let Some(v) = by_day.get(d) {
                    flat.extend_from_slice(v);
                }
            }
            let (today, sessions) = split_sessions(flat, &before, day);
            let or = if with_or { or_stats(&today, &sessions, day) } else { None };
            match session_case(today.clone(), &sessions, trail_ema) {
                Ok((bars, rv, trail0)) => {
                    store.cases.insert((stock, day), Compact::of(day, &bars, &rv, trail0, or));
                }
                Err("noBaseline") => store.no_baseline += 1,
                Err(_) => store.no_intraday += 1,
            }
        }
    }
    store
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(day: Day, slot: i64, o: f64, c: f64, v: f64) -> Candle {
        Candle { open_time: session_open_ms(day) + slot * 5 * MINUTE, open: o, high: o.max(c) + 0.5, low: o.min(c) - 0.5, close: c, volume: v, quote_volume: None, taker_buy: None }
    }

    #[test]
    fn the_opening_range_against_its_own_history() {
        // 14 sessions with 1,000 shares a bar, then a day with 5,000 in each of its first three bars.
        let before: Vec<Vec<Candle>> = (0..14).map(|d| (0..75).map(|s| bar(100 + d, s, 10.0, 10.0, 1000.0)).collect()).collect();
        let today: Vec<Candle> = (0..75).map(|s| bar(120, s, 10.0, if s < 3 { 10.0 + s as f64 * 0.1 + 0.1 } else { 10.0 }, if s < 3 { 5000.0 } else { 1000.0 })).collect();
        let st = or_stats(&today, &before, 120).unwrap();
        assert_eq!(st.vol, [5000.0, 15000.0, 18000.0]);
        assert_eq!(st.avg, [Some(1000.0), Some(3000.0), Some(6000.0)]);
        assert_eq!(st.rvol(5), Some(5.0));
        assert_eq!(st.rvol(15), Some(5.0));
        assert_eq!(st.rvol(30), Some(3.0));
        assert!(st.up(5) && st.up(15) && !st.up(30));
        // Too little history: no average, no rank.
        assert_eq!(or_stats(&today, &before[..5], 120).unwrap().rvol(5), None);
    }

    #[test]
    fn a_case_reads_back_as_it_was_kept() {
        let r = |x: f64| (x * 100.0).round() / 100.0;
        let bars: Vec<Candle> = (0..75).map(|s| bar(120, s, 1234.55, 1234.6 + s as f64 * 0.05, 1000.0 + s as f64)).map(|c| Candle { open: r(c.open), high: r(c.high), low: r(c.low), close: r(c.close), ..c }).collect();
        let k = Compact::of(120, &bars, &vec![Some(2.5); 75], Trail5m::new(24), None);
        let c = k.case(0, 1, Arc::from("A_NS"), None, 1200.0, Some(20.0));
        assert_eq!(c.bars, bars);
        assert_eq!(c.rvol[3], Some(2.5));
    }
}
