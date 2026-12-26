//! Smoothness: how steadily a stock moved over the last year, 0 (whips up and
//! down) to 100 (a clean grind), from its adjusted daily bars alone, so one
//! stock's number never moves because another's did. Not the textbook
//! Choppiness Index (a trend-or-range reading of a few weeks, low for every
//! tight base) and not the ADR (a fast stock can be smooth). Nothing to do
//! with the market regime's "choppy" either.
//!
//! Three parts, each 0 to 100, of the log of the close over 365 days:
//!
//! - Straightness (35%): R² of the price against its own steady line; 0.9 is full marks.
//! - Pullbacks (40%): how far under its last high it stood, as a root mean
//!   square over every day, so deep and long ones count most. 3% costs nothing.
//! - Progress (25%): the ground made over the ground walked, in 5-day steps;
//!   0.4 is full marks.
//!
//! The best week is set aside for the first and the last: one jump in a flat
//! year is no steady climb. Days it could not be traded (one price all day,
//! as when locked at a circuit, or no trade) take 2 points a percent of the
//! days past the first 2%. A falling stock is measured the same way upside
//! down, and says so ([`Way`]). How the marks were set: docs/design/smoothness.md.

use serde::{Deserialize, Serialize};

use crate::Bar;

/// The windows, in calendar days, so a missing day is a gap and not a shorter year.
const YEAR_DAYS: i64 = 365;
const HALF_DAYS: i64 = 182;
/// Bars the year needs at least, and the half year.
const LEAST: usize = 120;
const LEAST_HALF: usize = 80;
/// Listed for less than this with too few bars is new; for longer, rarely traded.
const NEW_DAYS: i64 = 200;
/// Between a close and the next open: no session trades 30% away (a circuit is 20% at
/// most), so it is a split or a demerger not adjusted for, and no move.
const RESTATED: f64 = 0.35;
const WEEK: usize = 5;
/// Percent of the days untradeable past which the word says that alone.
const HARD: f64 = 10.0;

/// The number in a word: 75, 60, 40 and 20 are the edges, unless the days it could not be traded say more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Word {
    #[serde(rename = "Very smooth")]
    VerySmooth,
    Smooth,
    Average,
    Choppy,
    #[serde(rename = "Very choppy")]
    VeryChoppy,
    /// Untradeable on so many days (over [`HARD`] percent) that how it looks is beside the point.
    #[serde(rename = "Hard to trade")]
    Hard,
    /// No number: under half a year of days.
    #[serde(rename = "Too new")]
    New,
    /// No number: on too few of the days did it trade.
    #[serde(rename = "Rarely traded")]
    Rare,
}

impl Word {
    fn of(w: &Window) -> Self {
        match w.score {
            _ if w.stuck > HARD => Self::Hard,
            75.. => Self::VerySmooth,
            60.. => Self::Smooth,
            40.. => Self::Average,
            20.. => Self::Choppy,
            _ => Self::VeryChoppy,
        }
    }
}

/// Where it went: up or down by its steady line and by its ends alike, else sideways.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    Rising,
    Falling,
    Sideways,
}

/// A stock's smoothness over the year, its parts, and the same over six months.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Smoothness {
    /// 0 to 100, higher smoother; none for a stock too new or rarely traded.
    pub score: Option<u8>,
    pub word: Word,
    pub way: Way,
    /// The parts, 0 to 100 each.
    pub straight: u8,
    pub pullback: u8,
    pub progress: u8,
    /// How far under its last high it stood (over its last low, falling), in percent.
    pub dip: f64,
    /// Percent of the days it could not be traded: one price all day, or none.
    pub stuck: f64,
    /// The six months alone.
    pub six: Option<u8>,
    pub six_word: Option<Word>,
}

struct Window {
    score: u8,
    way: Way,
    straight: f64,
    pullback: f64,
    progress: f64,
    dip: f64,
    stuck: f64,
}

/// The slope of `y` on `t` by least squares, and R².
fn line(t: &[f64], y: &[f64]) -> (f64, f64) {
    let n = t.len() as f64;
    let (mt, my) = (t.iter().sum::<f64>() / n, y.iter().sum::<f64>() / n);
    let (mut tt, mut ty, mut yy) = (0.0, 0.0, 0.0);
    for (t, y) in t.iter().zip(y) {
        tt += (t - mt) * (t - mt);
        ty += (t - mt) * (y - my);
        yy += (y - my) * (y - my);
    }
    if tt <= 0.0 || yy <= 1e-12 { (0.0, 0.0) } else { (ty / tt, ty * ty / (tt * yy)) }
}

/// The last `days` of `bars`, if at least `least` of them traded.
fn window(bars: &[Bar], days: i64, least: usize) -> Option<Window> {
    let end = bars.last()?.day;
    let w: Vec<&Bar> = bars[bars.partition_point(|b| b.day <= end - days)..].iter().filter(|b| b.close > 0.0 && b.open > 0.0).collect();
    let n = w.len();
    if n < least.max(WEEK + 2) {
        return None;
    }
    let t: Vec<f64> = w.iter().map(|b| (b.day - w[0].day) as f64).collect();
    // The log of the close, a restatement of the price taken out.
    let mut off = 0.0;
    let y: Vec<f64> = (0..n)
        .map(|i| {
            if i > 0 {
                let gap = (w[i].open / w[i - 1].close).ln();
                if gap.abs() > RESTATED {
                    off += gap;
                }
            }
            w[i].close.ln() - off
        })
        .collect();
    let (slope, _) = line(&t, &y);
    let sign = if slope < 0.0 { -1.0 } else { 1.0 };
    let net = y[n - 1] - y[0];
    let way = match (slope > 0.0 && net > 0.0, slope < 0.0 && net < 0.0) {
        (true, _) => Way::Rising,
        (_, true) => Way::Falling,
        _ => Way::Sideways,
    };

    // Pullbacks, against the way it went.
    let mut top = f64::MIN;
    let mut under = 0.0;
    for v in &y {
        top = top.max(v * sign);
        under += (top - v * sign).powi(2);
    }
    let under = (under / n as f64).sqrt();

    // The same path without its best week.
    let week = |v: &[f64], i: usize| v[i + WEEK] - v[i];
    let best = (0..n - WEEK).max_by(|&a, &b| (week(&y, a) * sign).total_cmp(&(week(&y, b) * sign)))?;
    let jump = week(&y, best);
    let calm: Vec<f64> = (0..n).map(|i| if i <= best { y[i] } else if i < best + WEEK { y[best] } else { y[i] - jump }).collect();
    let (calm_slope, r2) = line(&t, &calm);
    let r2 = if calm_slope * sign > 0.0 { r2 } else { 0.0 };
    let walked = (0..n - WEEK).map(|i| week(&calm, i).abs()).sum::<f64>() / WEEK as f64;
    let made = if walked > 1e-9 { ((calm[n - 1] - calm[0]) * sign / walked).max(0.0) } else { 0.0 };

    // A shorter time has shallower pullbacks and less walked: held to the year's yardstick.
    let span = t[n - 1] + 1.0;
    let share = (span / YEAR_DAYS as f64).min(1.0).sqrt();
    let straight = (r2 / 0.9 * 100.0).min(100.0);
    let pullback = 100.0 * (-(under / share - 0.03).max(0.0) / 0.12).exp();
    let progress = (made * share / 0.4 * 100.0).min(100.0);

    // NSE is open about 94 of a hundred weekdays.
    let sessions = (span * 5.0 / 7.0 * 0.94).max(n as f64);
    let one_price = w.iter().filter(|b| b.volume <= 0.0 || b.high - b.low <= b.close * 1e-9).count() as f64;
    let stuck = (one_price + sessions - n as f64) / sessions * 100.0;
    let score = (0.35 * straight + 0.40 * pullback + 0.25 * progress - 2.0 * (stuck - 2.0).max(0.0)).clamp(0.0, 100.0);
    Some(Window { score: score.round() as u8, way, straight, pullback, progress, dip: (1.0 - (-under).exp()) * 100.0, stuck })
}

/// The smoothness of a stock at its last bar; none without a bar.
pub fn smoothness(bars: &[Bar]) -> Option<Smoothness> {
    let (first, last) = (bars.first()?, bars.last()?);
    let half = window(bars, HALF_DAYS, LEAST_HALF).filter(|_| last.day - first.day >= HALF_DAYS - 7);
    let one = |v: f64| (v * 10.0).round() / 10.0;
    let round = |v: f64| v.round() as u8;
    Some(match window(bars, YEAR_DAYS, LEAST) {
        Some(w) => Smoothness {
            score: Some(w.score),
            word: Word::of(&w),
            way: w.way,
            straight: round(w.straight),
            pullback: round(w.pullback),
            progress: round(w.progress),
            dip: one(w.dip),
            stuck: one(w.stuck),
            six: half.as_ref().map(|w| w.score),
            six_word: half.as_ref().map(Word::of),
        },
        None => Smoothness {
            score: None,
            word: if last.day - first.day < NEW_DAYS { Word::New } else { Word::Rare },
            way: Way::Sideways,
            straight: 0,
            pullback: 0,
            progress: 0,
            dip: 0.0,
            stuck: 0.0,
            six: None,
            six_word: None,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Weekdays from daily log moves: a bar 1% either side of the close.
    fn bars(moves: &[f64]) -> Vec<Bar> {
        let (mut day, mut p) = (3, 100.0f64);
        moves
            .iter()
            .map(|m| {
                day += if (day + 1) % 7 < 5 { 1 } else { 3 };
                let open = p;
                p *= m.exp();
                Bar { day, open, high: p.max(open) * 1.01, low: p.min(open) * 0.99, close: p, volume: 1e6 }
            })
            .collect()
    }

    /// Even noise of -1 to 1, the same each run.
    fn noise(n: usize) -> Vec<f64> {
        let mut s = 7u64;
        (0..n)
            .map(|_| {
                s = s.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                (s >> 40) as f64 / (1u64 << 23) as f64 - 1.0
            })
            .collect()
    }

    fn moves(drift: f64, wobble: f64) -> Vec<f64> {
        noise(260).iter().map(|v| drift + v * wobble).collect()
    }

    /// A stock swung `size` either way every `half` days, on `drift`.
    fn swings(drift: f64, size: f64, half: usize) -> Vec<f64> {
        (0..260).map(|i| drift + if (i / half).is_multiple_of(2) { size } else { -size } / half as f64).collect()
    }

    fn of(m: &[f64]) -> Smoothness {
        smoothness(&bars(m)).unwrap()
    }

    #[test]
    fn a_grind_up_is_smooth_a_whipsaw_to_the_same_place_is_not() {
        let (smooth, choppy) = (of(&moves(0.003, 0.012)), of(&swings(0.0015, 0.35, 15)));
        assert_eq!((smooth.word, smooth.way), (Word::VerySmooth, Way::Rising), "{smooth:?}");
        assert!(choppy.score.unwrap() < 40 && choppy.way == Way::Rising, "{choppy:?}");
        // The owner's own: 75, 18, 65, 25, 72 within a couple of years.
        let legs = [(75.0f64, 18.0f64), (18.0, 65.0), (65.0, 25.0), (25.0, 72.0)];
        let whip: Vec<f64> = legs.iter().flat_map(|(a, b)| std::iter::repeat_n((b / a).ln() / 65.0, 65)).collect();
        assert_eq!(of(&whip).word, Word::VeryChoppy, "{:?}", of(&whip));
    }

    #[test]
    fn a_fast_stock_can_be_smooth() {
        // Twice the daily swing of the slow one, and twice the climb.
        let s = of(&moves(0.007, 0.03));
        assert!(s.score.unwrap() >= 60, "{s:?}");
    }

    #[test]
    fn a_smooth_fall_says_falling() {
        let s = of(&moves(-0.003, 0.012));
        assert_eq!((s.word, s.way), (Word::VerySmooth, Way::Falling), "{s:?}");
    }

    #[test]
    fn a_calm_base_after_the_rise_stays_smooth() {
        let m: Vec<f64> = noise(260).iter().enumerate().map(|(i, v)| if i < 200 { 0.004 + v * 0.012 } else { v * 0.006 }).collect();
        assert!(of(&m).score.unwrap() >= 70, "{:?}", of(&m));
    }

    #[test]
    fn one_jump_in_a_flat_year_is_no_smooth_climb() {
        let mut m = moves(0.0, 0.008);
        m[130] = 0.33;
        let s = of(&m);
        assert!(s.score.unwrap() < 60, "{s:?}");
    }

    #[test]
    fn locked_at_the_circuit_day_after_day_is_not_smooth() {
        let mut b = bars(&vec![0.0198; 260]);
        assert_eq!(smoothness(&b).unwrap().score, Some(100), "as if it traded");
        for b in &mut b {
            (b.open, b.high, b.low) = (b.close, b.close, b.close);
        }
        let s = smoothness(&b).unwrap();
        assert_eq!((s.score, s.stuck, s.word), (Some(0), 100.0, Word::Hard));
    }

    #[test]
    fn a_thin_stock_has_no_number_or_a_low_one() {
        let b = bars(&moves(0.003, 0.012));
        // A trade one day in three: too few days for a number, and not new.
        let rare: Vec<Bar> = b.iter().step_by(3).copied().collect();
        assert_eq!(smoothness(&rare).map(|s| (s.score, s.word)), Some((None, Word::Rare)));
        // One day in four missing: a number, the missing days against it.
        let some: Vec<Bar> = b.iter().enumerate().filter(|(i, _)| i % 4 != 0).map(|(_, b)| *b).collect();
        let (all, some) = (smoothness(&b).unwrap(), smoothness(&some).unwrap());
        assert!(some.stuck > 15.0 && some.score.unwrap() + 20 < all.score.unwrap(), "{some:?}");
        // A day or two missing changes next to nothing.
        let two: Vec<Bar> = b.iter().enumerate().filter(|(i, _)| ![90, 170].contains(i)).map(|(_, b)| *b).collect();
        assert!(smoothness(&two).unwrap().score.unwrap().abs_diff(all.score.unwrap()) <= 2);
    }

    #[test]
    fn a_split_not_adjusted_for_is_no_crash() {
        let b = bars(&moves(0.003, 0.012));
        let split: Vec<Bar> = b.iter().enumerate().map(|(i, b)| if i < 150 { Bar { open: b.open * 5.0, high: b.high * 5.0, low: b.low * 5.0, close: b.close * 5.0, ..*b } } else { *b }).collect();
        let (s, was) = (smoothness(&split).unwrap(), smoothness(&b).unwrap());
        assert_eq!((s.way, s.word), (was.way, was.word), "{s:?}");
    }

    #[test]
    fn a_new_stock_has_no_number_yet() {
        let b = bars(&moves(0.003, 0.012));
        let s = smoothness(&b[..100]).unwrap();
        assert_eq!((s.score, s.six, s.word), (None, None, Word::New));
        let s = smoothness(&b[..140]).unwrap();
        assert!(s.score.is_some() && s.six.is_some());
        assert_eq!(smoothness(&[]), None);
        // One price all its life: a number, and nothing divided by nothing.
        assert_eq!(of(&[0.0; 260]).way, Way::Sideways);
    }

    #[test]
    fn it_reads_its_own_last_year_and_nothing_older() {
        let m = moves(0.003, 0.012);
        let b = bars(&m);
        let at = smoothness(&b);
        let mut before = b.clone();
        // Everything over a year old thrown about: the same number.
        for x in before.iter_mut().filter(|x| x.day <= b[259].day - 365) {
            (x.open, x.high, x.low, x.close) = (1.0, 900.0, 0.5, 700.0);
        }
        assert_eq!(smoothness(&before), at);
        // The six months tell the last half from the first.
        let turned: Vec<f64> = swings(0.003, 0.35, 15)[..130].iter().chain(&m[130..]).copied().collect();
        let s = of(&turned);
        assert!(s.six.unwrap() > s.score.unwrap() + 20, "{s:?}");
    }
}
