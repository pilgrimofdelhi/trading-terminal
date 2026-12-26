//! Smoothness of a chart's own bars, in the page, for the info box
//! (web/src/lib/smooth-bars.ts): the screens' measure itself
//! (`tradoor_screens::measure`), so the daily chart and the Screener say the
//! same. A module of its own rather than part of the chart engine, loaded with
//! the first box that shows it; bytes in, numbers out, nothing imported.
//!
//! ```text
//! sm_alloc(len) -> ptr            room for `len` numbers, then
//! sm_measure(bars, n, bar_ms)     over `n` bars given as six columns of `n` numbers:
//!     -> ptr                      time, open, high, low, close, volume; the answer as
//!                                 [`FIELDS`] numbers, or 0 without a bar
//! sm_look_back(bar_ms) -> n       the most bars it reads
//! sm_free(ptr, len)
//! ```
use std::cell::RefCell;

use tradoor_screens::{Smoothness, Tick, Way, Word, look_back, measure};

/// Score (-1 for none), word, way, the three parts, since, moved, count, deep, rest, from, bars, stuck.
pub const FIELDS: usize = 14;

thread_local! {
    static OUT: RefCell<[f64; FIELDS]> = const { RefCell::new([0.0; FIELDS]) };
}

/// A word's and a way's place in the page's lists (lib/smooth-bars).
pub const WORDS: [Word; 9] = [Word::VerySmooth, Word::Smooth, Word::Average, Word::Choppy, Word::VeryChoppy, Word::Hard, Word::New, Word::Rare, Word::Few];
pub const WAYS: [Way; 3] = [Way::Rising, Way::Falling, Way::Sideways];

pub fn numbers(s: &Smoothness) -> [f64; FIELDS] {
    [
        s.score.map_or(-1.0, f64::from),
        WORDS.iter().position(|w| *w == s.word).unwrap_or(0) as f64,
        WAYS.iter().position(|w| *w == s.way).unwrap_or(0) as f64,
        s.straight.into(),
        s.swings.into(),
        s.depth.into(),
        s.since as f64,
        s.moved,
        s.count.into(),
        s.deep,
        s.rest.into(),
        s.from as f64,
        s.bars.into(),
        s.stuck,
    ]
}

/// Bars off six columns of `n`.
pub fn ticks(f: &[f64], n: usize) -> Vec<Tick> {
    let col = |k: usize, i: usize| f[k * n + i];
    (0..n).map(|i| Tick { time: col(0, i) as i64, open: col(1, i), high: col(2, i), low: col(3, i), close: col(4, i), volume: col(5, i) }).collect()
}

/// Room for `len` numbers; freed with `sm_free`.
#[unsafe(no_mangle)]
pub extern "C" fn sm_alloc(len: usize) -> *mut f64 {
    let mut v = Vec::<f64>::with_capacity(len.max(1));
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `ptr` came from `sm_alloc(len)` and is freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sm_free(ptr: *mut f64, len: usize) {
    if !ptr.is_null() {
        drop(unsafe { Vec::<f64>::from_raw_parts(ptr, 0, len.max(1)) });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn sm_look_back(bar_ms: f64) -> usize {
    look_back(bar_ms as i64).0
}

/// # Safety
/// `bars` holds six times `n` numbers, from `sm_alloc`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sm_measure(bars: *const f64, n: usize, bar_ms: f64) -> *const f64 {
    let f = if n == 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(bars, n * 6) } };
    let Some(s) = measure(&ticks(f, n), bar_ms as i64) else { return std::ptr::null() };
    OUT.with_borrow_mut(|o| {
        *o = numbers(&s);
        o.as_ptr()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tradoor_screens::{Bar, smoothness};

    #[test]
    fn the_daily_chart_says_what_the_screens_say() {
        // A stock's days as the server screens them, and as the chart hands them over: columns, more of them, in ms.
        let mut p = 100.0f64;
        let days: Vec<Bar> = (0..700i64)
            .filter(|i| i % 7 < 5)
            .map(|i| {
                let open = p;
                p *= 1.0 + 0.002 + ((i * 37 % 41) as f64 - 20.0) * 0.0015;
                Bar { day: 20_000 + i, open, high: open.max(p) * 1.006, low: open.min(p) * 0.993, close: p, volume: 1e5 }
            })
            .collect();
        let n = days.len();
        let col = |f: fn(&Bar) -> f64| days.iter().map(f).collect::<Vec<_>>();
        let cols = [col(|b| b.day as f64 * 86_400_000.0), col(|b| b.open), col(|b| b.high), col(|b| b.low), col(|b| b.close), col(|b| b.volume)].concat();
        let out = unsafe { std::slice::from_raw_parts(sm_measure(cols.as_ptr(), n, 86_400_000.0), FIELDS) };
        let screened = smoothness(&days[n - tradoor_screens::KEPT..]).unwrap();
        assert!(screened.score.is_some());
        assert_eq!(out, numbers(&screened));
        assert!(sm_look_back(86_400_000.0) <= tradoor_screens::KEPT, "the server keeps as many days as are read");
    }

    #[test]
    fn no_bars_no_answer() {
        assert!(unsafe { sm_measure(std::ptr::null(), 0, 86_400_000.0) }.is_null());
        let p = sm_alloc(12);
        unsafe { sm_free(p, 12) };
    }
}
