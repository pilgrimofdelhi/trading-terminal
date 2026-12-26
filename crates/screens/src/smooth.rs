//! Smoothness: how cleanly a stock got here, 0 (whips up and down) to 100 (a
//! clean grind), from its own bars alone, so one stock's number never moves
//! because another's did. The same code for the screens (daily bars, on the
//! server) and for the chart's info box (the chart's own bars, whatever its
//! timeframe: crates/smooth-wasm). Not the textbook Choppiness Index (a
//! trend-or-range reading of a few weeks, low for every tight base), not the
//! ADR (a fast stock can be smooth), and nothing to do with the market
//! regime's "choppy".
//!
//! What is judged is the move under way, bottom to top: from the window's low
//! to now (a falling stock upside down, from its high). Three parts, 0 to 100:
//!
//! - Straightness (40%): R² of the log close against its own steady line, the
//!   mean of all of it and of it without its best week or so (a 50th of the
//!   window): one jump is no steady climb. 0.9 is full marks.
//! - Swings (30%): every pullback larger than [`SWING`] of the stock's typical
//!   bars (2.5 on a daily chart), their depths added up, against all the ground it covered upward:
//!   how many and how deep in one figure. 90% given back is nothing.
//! - Depth (30%): how far under its last high it stood, root mean square over
//!   every bar, in typical bars, for the time taken.
//!
//! The rest of the window weighs 15% once the move is 30% of the window long,
//! and more the shorter it is, or the less it has regained of the fall before
//! it: a three-week bounce, or a climb back out of a hole, is judged mostly on
//! the year around it. Every length is in bars and every size in the stock's
//! typical bar, so the measure is the same on 5-minute and on weekly bars.
//! How the marks were set: docs/design/smoothness.md.

use serde::{Deserialize, Serialize};

use crate::Bar;

const DAY: i64 = 86_400_000;
/// A pullback of this many typical bars is a swing, over a year of days; over a window of more
/// bars, or fewer, by the root of how many (a path of four times the bars wanders twice as far).
const SWING: f64 = 2.5;
/// Closes within a typical bar of the lowest (by the same root) are the low; the move starts at the last of them.
const LOW: f64 = 1.0;
/// The most the move under way weighs, and the share of the window it must last to.
const MOVE_WEIGHT: f64 = 0.85;
const MOVE_FULL: f64 = 0.3;
/// It weighs so much from half as far again as the fall before it, and nothing under three quarters of that fall.
const REGAINED: (f64, f64) = (0.75, 1.5);
/// Listed for less than this with too few days is new; for longer, rarely traded.
const NEW_DAYS: i64 = 200;
/// Between a close and the next open: no session trades 30% away (a circuit is 20% at
/// most), so it is a split or a demerger not adjusted for, and no move.
const RESTATED: f64 = 0.35;

/// A bar of any length, opened at `time` (epoch ms).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tick {
    pub time: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

/// The bars looked back over at a timeframe, and the fewest that give a number: about ten
/// NSE sessions of 5 minutes, three months of hours, a year of days, three of weeks, five of months.
pub fn look_back(bar_ms: i64) -> (usize, usize) {
    // Longest first: each row is the bars longer than its first figure.
    const LONGER: [(i64, (usize, usize)); 7] = [(14 * DAY, (60, 24)), (7 * DAY, (104, 40)), (3 * DAY, (156, 60)), (DAY, (200, 80)), (DAY - 1, (250, 100)), (30 * 60_000, (400, 160)), (5 * 60_000, (500, 200))];
    LONGER.iter().find(|(ms, _)| bar_ms > *ms).map_or((750, 300), |(_, n)| *n)
}

/// The number in a word: 75, 60, 45 and 25 are the edges, unless the bars it could not be traded in say more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Word {
    #[serde(rename = "Very smooth")]
    VerySmooth,
    Smooth,
    Average,
    Choppy,
    #[serde(rename = "Very choppy")]
    VeryChoppy,
    /// Untradeable so often that how it looks is beside the point.
    #[serde(rename = "Hard to trade")]
    Hard,
    /// No number: listed too lately for enough days.
    #[serde(rename = "Too new")]
    New,
    /// No number: on too few of the days did it trade.
    #[serde(rename = "Rarely traded")]
    Rare,
    /// No number: too few bars of a timeframe other than the day.
    #[serde(rename = "Too few bars")]
    Few,
}

/// Where it went over the window: up or down by its steady line and by its ends alike, else sideways.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    Rising,
    Falling,
    Sideways,
}

/// How smooth it is, and what that is made of.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Smoothness {
    /// 0 to 100, higher smoother; none where there are too few bars.
    pub score: Option<u8>,
    pub word: Word,
    pub way: Way,
    /// The three parts, 0 to 100 each, as weighed into the score.
    pub straight: u8,
    pub swings: u8,
    pub depth: u8,
    /// The move under way: since when (epoch ms: its low, or a falling stock's high; the window's first bar
    /// where the rest of it weighs more), how far in percent,
    pub since: i64,
    pub moved: f64,
    /// how many swings against it, and how deep they typically were, in percent.
    pub count: u16,
    pub deep: f64,
    /// Percent the rest of the window weighs: more, the shorter the move and the less of its fall it regained.
    pub rest: u8,
    /// The window: its first bar, and how many.
    pub from: i64,
    pub bars: u16,
    /// Percent of the bars it could not be traded in: one price throughout, or none.
    pub stuck: f64,
}

/// The slope of `y` by least squares, and R².
fn line(y: &[f64]) -> (f64, f64) {
    let n = y.len() as f64;
    let (mt, my) = ((n - 1.0) / 2.0, y.iter().sum::<f64>() / n);
    let (mut tt, mut ty, mut yy) = (0.0, 0.0, 0.0);
    for (i, y) in y.iter().enumerate() {
        let (t, v) = (i as f64 - mt, y - my);
        tt += t * t;
        ty += t * v;
        yy += v * v;
    }
    if tt <= 0.0 || yy <= 1e-12 { (0.0, 0.0) } else { (ty / tt, ty * ty / (tt * yy)) }
}

/// The three parts of an upward path, and its swings: how many, and their depths added up.
struct Parts {
    straight: f64,
    swings: f64,
    depth: f64,
    count: usize,
    given: f64,
}

/// `y`: log closes, turned so that the move is up. `bar`: the typical bar. `swing`: how deep a pullback is one. `best`: the bars of the best stretch set aside.
fn parts(y: &[f64], bar: f64, swing: f64, best: usize) -> Parts {
    let n = y.len();
    let up = |(slope, r2): (f64, f64)| if slope > 0.0 { r2 } else { 0.0 };
    let whole = up(line(y));
    let without = (0..n.saturating_sub(best)).max_by(|&a, &b| (y[a + best] - y[a]).total_cmp(&(y[b + best] - y[b]))).map_or(whole, |k| {
        let jump = y[k + best] - y[k];
        up(line(&(0..n).map(|i| if i <= k { y[i] } else if i < k + best { y[k] } else { y[i] - jump }).collect::<Vec<_>>()))
    });

    // The swings, zigzag: a pullback counts once it is deep enough, and ends with a bounce as large.
    let (mut high, mut low, mut falling) = (y[0], y[0], false);
    let (mut count, mut given) = (0, 0.0);
    let (mut top, mut under) = (y[0], 0.0);
    for &v in y {
        if falling {
            low = low.min(v);
            if v - low >= swing {
                given += high - low;
                (high, falling) = (v, false);
            }
        } else {
            high = high.max(v);
            if high - v >= swing {
                count += 1;
                (low, falling) = (v, true);
            }
        }
        top = top.max(v);
        under += (top - v) * (top - v);
    }
    if falling {
        given += high - low;
    }
    let made = (y[n - 1] - y[0]).max(0.0);
    let back = if made + given > 0.0 { given / (made + given) } else { 1.0 };
    let typical = (under / n as f64).sqrt() / bar / (n as f64).sqrt() * 10.0;
    Parts {
        straight: ((whole + without) / 2.0 / 0.9).min(1.0) * 100.0,
        swings: (1.0 - back / 0.9).max(0.0) * 100.0,
        depth: (-(typical - 0.8).max(0.0) / 1.6).exp() * 100.0,
        count,
        given,
    }
}

/// How smooth `all` is at its last bar, each `bar_ms` long, oldest first; none without a bar.
/// Reads the last [`look_back`] bars and nothing older.
pub fn measure(all: &[Tick], bar_ms: i64) -> Option<Smoothness> {
    let (window, least) = look_back(bar_ms);
    let good: Vec<&Tick> = all.iter().filter(|b| b.close > 0.0 && b.open > 0.0).collect();
    let (oldest, last) = (good.first()?.time, good.last()?.time);
    let w = &good[good.len().saturating_sub(window)..];
    let n = w.len();
    if n < least {
        let word = if bar_ms != DAY { Word::Few } else if last - oldest < NEW_DAYS * DAY { Word::New } else { Word::Rare };
        return Some(Smoothness { score: None, word, way: Way::Sideways, straight: 0, swings: 0, depth: 0, since: w[0].time, moved: 0.0, count: 0, deep: 0.0, rest: 0, from: w[0].time, bars: n as u16, stuck: 0.0 });
    }
    let intraday = bar_ms < DAY;
    // Each bar's gap from the close before: a restatement of the price, or a night (or a weekend) no one traded through.
    let gap = |i: usize| (w[i].open / w[i - 1].close).ln();
    let night = |i: usize| intraday && w[i].time - w[i - 1].time > bar_ms * 3 / 2;
    let mut ranges: Vec<f64> = (1..n)
        .map(|i| {
            let before = if gap(i).abs() > RESTATED || night(i) { w[i].open } else { w[i - 1].close };
            (w[i].high.max(before) / w[i].low.min(before)).ln()
        })
        .collect();
    ranges.sort_by(f64::total_cmp);
    let bar = ranges[ranges.len() / 2].max(1e-6);
    // The log close as it stands, and as it was traded: a night counts as one typical bar at most.
    let (mut off, mut nights) = (0.0, 0.0);
    let (mut shown, mut traded) = (Vec::with_capacity(n), Vec::with_capacity(n));
    for (i, b) in w.iter().enumerate() {
        if i > 0 {
            let g = gap(i);
            if g.abs() > RESTATED {
                off += g;
            } else if night(i) {
                nights += g - g.clamp(-bar, bar);
            }
        }
        let y = b.close.ln() - off;
        shown.push(y);
        traded.push(y - nights);
    }
    let ((slope, _), net) = (line(&shown), shown[n - 1] - shown[0]);
    let way = match (slope > 0.0 && net > 0.0, slope < 0.0 && net < 0.0) {
        (true, _) => Way::Rising,
        (_, true) => Way::Falling,
        _ => Way::Sideways,
    };
    if way == Way::Falling {
        shown.iter_mut().chain(&mut traded).for_each(|y| *y = -*y);
    }

    let reach = bar * (window as f64 / 250.0).sqrt();
    let floor = shown.iter().copied().fold(f64::MAX, f64::min) + LOW * reach;
    let start = shown.iter().rposition(|y| *y <= floor)?;
    let best = (window / 50).max(1);
    let whole = parts(&traded, bar, SWING * reach, best);
    // Under a dozen bars there is no move to judge yet.
    let long = n - 1 - start;
    let now = (long >= 12).then(|| parts(&traded[start..], bar, SWING * reach, best));
    let fall = shown[..=start].iter().copied().fold(f64::MIN, f64::max) - shown[start];
    let regained = if fall > 0.0 { (((shown[n - 1] - shown[start]) / fall - REGAINED.0) / (REGAINED.1 - REGAINED.0)).clamp(0.0, 1.0) } else { 1.0 };
    let weight = if now.is_some() { MOVE_WEIGHT * (long as f64 / (MOVE_FULL * window as f64)).min(1.0) * regained } else { 0.0 };
    let mixed = |f: fn(&Parts) -> f64| weight * now.as_ref().map_or(0.0, f) + (1.0 - weight) * f(&whole);
    let (straight, swings, depth) = (mixed(|p| p.straight), mixed(|p| p.swings), mixed(|p| p.depth));

    // One price all bar long. A day with none at all shows only against the calendar: NSE is open about 94 of a hundred weekdays.
    let any = w.iter().any(|b| b.volume > 0.0);
    let one_price = w.iter().filter(|b| (any && b.volume <= 0.0) || b.high - b.low <= b.close * 1e-9).count() as f64;
    let due = if bar_ms == DAY { (((last - w[0].time) / DAY + 1) as f64 * 5.0 / 7.0 * 0.94).max(n as f64) } else { n as f64 };
    let stuck = (one_price + due - n as f64) / due * 100.0;
    // Quiet minutes of one price are ordinary in a small stock; days are not.
    let (free, hard) = if intraday { (20.0, 40.0) } else { (5.0, 10.0) };
    let score = (0.4 * straight + 0.3 * swings + 0.3 * depth - 2.0 * (stuck - free).max(0.0)).clamp(0.0, 100.0).round() as u8;

    let one = |v: f64| (v * 10.0).round() / 10.0;
    let sign = if way == Way::Falling { -1.0 } else { 1.0 };
    // Told of the move where it weighs the most, else of the whole window.
    let (told, start) = now.filter(|_| weight >= 0.5).map_or((whole, 0), |p| (p, start));
    let (count, given) = (told.count, told.given);
    Some(Smoothness {
        score: Some(score),
        word: match score {
            _ if stuck > hard => Word::Hard,
            75.. => Word::VerySmooth,
            60.. => Word::Smooth,
            45.. => Word::Average,
            25.. => Word::Choppy,
            _ => Word::VeryChoppy,
        },
        way,
        straight: straight.round() as u8,
        swings: swings.round() as u8,
        depth: depth.round() as u8,
        since: w[start].time,
        moved: one((((shown[n - 1] - shown[start]) * sign).exp() - 1.0) * 100.0),
        count: count as u16,
        deep: one(if count == 0 { 0.0 } else { (1.0 - (-given / count as f64).exp()) * 100.0 }),
        rest: ((1.0 - weight) * 100.0).round() as u8,
        from: w[0].time,
        bars: n as u16,
        stuck: one(stuck),
    })
}

/// [`measure`] over a stock's daily bars: what the screens show.
pub fn smoothness(bars: &[Bar]) -> Option<Smoothness> {
    let ticks: Vec<Tick> = bars.iter().map(|b| Tick { time: b.day * DAY, open: b.open, high: b.high, low: b.low, close: b.close, volume: b.volume }).collect();
    measure(&ticks, DAY)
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

    fn moves(n: usize, drift: f64, wobble: f64) -> Vec<f64> {
        noise(n).iter().map(|v| drift + v * wobble).collect()
    }

    /// A stock swung `size` either way every `half` days, on `drift`.
    fn swings(n: usize, drift: f64, size: f64, half: usize) -> Vec<f64> {
        (0..n).map(|i| drift + if (i / half).is_multiple_of(2) { size } else { -size } / half as f64).collect()
    }

    fn of(m: &[f64]) -> Smoothness {
        smoothness(&bars(m)).unwrap()
    }

    fn score(m: &[f64]) -> u8 {
        of(m).score.unwrap()
    }

    #[test]
    fn a_grind_up_is_smooth_and_a_whipsaw_is_not() {
        let s = of(&moves(260, 0.003, 0.012));
        assert_eq!((s.word, s.way, s.count), (Word::VerySmooth, Way::Rising, 0), "{s:?}");
        let s = of(&swings(260, 0.0015, 0.35, 15));
        assert!(s.score.unwrap() < 45 && s.count >= 6 && s.deep > 20.0, "{s:?}");
        // The owner's own: 75, 18, 65, 25, 72 within a couple of years.
        let legs = [(75.0f64, 18.0f64), (18.0, 65.0), (65.0, 25.0), (25.0, 72.0)];
        let whip = |days: usize| of(&legs.iter().flat_map(|(a, b)| noise(days).into_iter().map(move |v| (b / a).ln() / days as f64 + v * 0.03)).collect::<Vec<_>>());
        for days in [62, 80, 100, 120] {
            assert_eq!(whip(days).word, Word::VeryChoppy, "{days} {:?}", whip(days));
        }
    }

    #[test]
    fn more_swings_and_deeper_ones_are_choppier() {
        // The same climb with one, three and six pullbacks of 12%, then with three of 25%.
        let with = |n: usize, deep: f64| {
            let mut m = moves(250, 0.003, 0.006);
            for k in 0..n {
                let at = 120 + 100 * k / n;
                (0..6).for_each(|i| m[at + i] -= deep / 6.0);
                (6..12).for_each(|i| m[at + i] += deep / 6.0);
            }
            of(&m)
        };
        let (one, three, six, deep) = (with(1, 0.12), with(3, 0.12), with(6, 0.12), with(3, 0.25));
        assert_eq!((one.count, three.count, six.count, deep.count), (1, 3, 6, 3));
        assert!(one.score > three.score && three.score > six.score && three.score > deep.score, "{one:?} {three:?} {six:?} {deep:?}");
        assert!((three.deep - 11.0).abs() < 3.0, "{three:?}");
    }

    #[test]
    fn a_fast_stock_can_be_smooth() {
        // The slow one's moves three times over: the same shape, the same number.
        let (slow, fast): (Vec<f64>, Vec<f64>) = moves(260, 0.002, 0.008).iter().map(|v| (*v, v * 3.0)).unzip();
        let scale = |m: &[f64], k: f64| bars(m).into_iter().map(|b| Bar { high: b.open.max(b.close) * (0.01 * k).exp(), low: b.open.min(b.close) * (-0.01 * k).exp(), ..b }).collect::<Vec<_>>();
        let (slow, fast) = (smoothness(&scale(&slow, 1.0)).unwrap(), smoothness(&scale(&fast, 3.0)).unwrap());
        assert_eq!((slow.score, slow.word), (fast.score, Word::VerySmooth));
    }

    #[test]
    fn the_move_is_judged_from_its_low_not_the_fall_before() {
        // A choppy fall for a quarter of the year, then a clean rise.
        let m: Vec<f64> = swings(60, -0.008, 0.12, 8).into_iter().chain(moves(190, 0.004, 0.012)).collect();
        let b = bars(&m);
        let s = smoothness(&b).unwrap();
        assert!(s.score.unwrap() >= 75 && s.rest < 40, "{s:?}");
        assert!((s.since / DAY - b[59].day).abs() <= 12, "since its low: {s:?}");
        // Three weeks off the low of a choppy year is no smooth stock yet, and less so than fifteen.
        let bounce = |days: usize| score(&swings(250 - days, -0.001, 0.2, 12).into_iter().chain(moves(days, 0.012, 0.006)).collect::<Vec<_>>());
        assert!(bounce(15) < 45 && bounce(15) < bounce(75), "{} {}", bounce(15), bounce(75));
        // Up a long way, then a third off its high: the fall counts too.
        let off: Vec<f64> = moves(200, 0.004, 0.012).into_iter().chain(moves(50, -0.008, 0.012)).collect();
        assert!(score(&off) + 25 < score(&moves(250, 0.004, 0.012)), "{:?}", of(&off));
    }

    #[test]
    fn a_smooth_fall_says_falling() {
        let s = of(&moves(260, -0.003, 0.012));
        assert_eq!((s.word, s.way), (Word::VerySmooth, Way::Falling), "{s:?}");
        assert!(s.moved < -30.0, "{s:?}");
    }

    #[test]
    fn a_calm_base_after_the_rise_stays_smooth() {
        let m: Vec<f64> = noise(260).iter().enumerate().map(|(i, v)| if i < 200 { 0.004 + v * 0.012 } else { v * 0.006 }).collect();
        assert!(score(&m) >= 70, "{:?}", of(&m));
    }

    #[test]
    fn one_jump_in_a_flat_year_is_no_smooth_climb() {
        let mut m = moves(260, 0.0, 0.008);
        m[130] = 0.33;
        assert!(score(&m) < 75, "{:?}", of(&m));
    }

    #[test]
    fn locked_at_the_circuit_day_after_day_is_hard_to_trade() {
        let mut b = bars(&vec![0.0198; 260]);
        assert_eq!(smoothness(&b).unwrap().score, Some(100), "as if it traded");
        for b in &mut b {
            (b.open, b.high, b.low) = (b.close, b.close, b.close);
        }
        let s = smoothness(&b).unwrap();
        assert_eq!((s.score, s.stuck, s.word), (Some(0), 100.0, Word::Hard));
        // An index with no volume of its own is not stuck.
        let quiet: Vec<Bar> = bars(&moves(260, 0.003, 0.012)).into_iter().map(|b| Bar { volume: 0.0, ..b }).collect();
        assert_eq!(smoothness(&quiet).unwrap().stuck, 0.0);
    }

    #[test]
    fn a_thin_stock_has_no_number_or_says_so() {
        let b = bars(&moves(260, 0.003, 0.012));
        // A trade one day in three: too few days for a number, and not new.
        let rare: Vec<Bar> = b.iter().step_by(3).copied().collect();
        assert_eq!(smoothness(&rare).map(|s| (s.score, s.word)), Some((None, Word::Rare)));
        let some: Vec<Bar> = b.iter().enumerate().filter(|(i, _)| i % 4 != 0).map(|(_, b)| *b).collect();
        assert_eq!(smoothness(&some).unwrap().word, Word::Hard, "one day in four missing");
        // A day or two missing changes next to nothing.
        let two: Vec<Bar> = b.iter().enumerate().filter(|(i, _)| ![90, 170].contains(i)).map(|(_, b)| *b).collect();
        assert!(smoothness(&two).unwrap().score.unwrap().abs_diff(smoothness(&b).unwrap().score.unwrap()) <= 2);
    }

    #[test]
    fn a_split_not_adjusted_for_is_no_crash() {
        let b = bars(&moves(260, 0.003, 0.012));
        let split: Vec<Bar> = b.iter().enumerate().map(|(i, b)| if i < 150 { Bar { open: b.open * 5.0, high: b.high * 5.0, low: b.low * 5.0, close: b.close * 5.0, ..*b } } else { *b }).collect();
        let (s, was) = (smoothness(&split).unwrap(), smoothness(&b).unwrap());
        assert_eq!((s.way, s.word, s.count), (was.way, was.word, was.count), "{s:?}");
    }

    #[test]
    fn a_new_stock_has_no_number_yet() {
        let b = bars(&moves(260, 0.003, 0.012));
        let s = smoothness(&b[..99]).unwrap();
        assert_eq!((s.score, s.word, s.bars), (None, Word::New, 99));
        assert!(smoothness(&b[..100]).unwrap().score.is_some());
        assert_eq!(smoothness(&[]), None);
        // One price all its life: a number, and nothing divided by nothing.
        assert_eq!(of(&[0.0; 260]).way, Way::Sideways);
    }

    #[test]
    fn it_reads_its_window_and_nothing_older_or_later() {
        let b = bars(&moves(400, 0.003, 0.012));
        let at = smoothness(&b[..300]);
        assert_eq!(smoothness(&b[50..300]), at, "the last 250 days");
        let mut before = b[..300].to_vec();
        before[..50].iter_mut().for_each(|x| (x.open, x.high, x.low, x.close) = (1.0, 900.0, 0.5, 700.0));
        assert_eq!(smoothness(&before), at);
        // A replay at day 300 says what day 300 said: a bar after it is never in the slice given.
        assert_ne!(smoothness(&b), at);
    }

    /// The same path as 5-minute bars of NSE's 75-bar sessions, and as weeks.
    #[test]
    fn every_timeframe_is_measured_the_same_way() {
        let m = moves(1000, 0.002, 0.003);
        let ticks = |ms: i64, session: usize| -> Vec<Tick> {
            let mut p = 100.0f64;
            m.iter()
                .enumerate()
                .map(|(i, v)| {
                    let open = p;
                    p *= v.exp();
                    let time = i.checked_div(session).map_or(i as i64 * ms, |day| day as i64 * DAY + (i % session) as i64 * ms);
                    Tick { time, open, high: open.max(p) * 1.002, low: open.min(p) * 0.998, close: p, volume: 10.0 }
                })
                .collect()
        };
        for (ms, session, bars) in [(300_000, 75, 750), (300_000, 0, 750), (3_600_000, 7, 400), (DAY, 0, 250), (7 * DAY, 0, 156), (30 * DAY, 0, 60)] {
            let s = measure(&ticks(ms, session), ms).unwrap();
            assert!(s.score.unwrap() >= 75 && s.bars == bars && s.way == Way::Rising, "{ms}: {s:?}");
        }
        let read = [60_000, 300_000, 900_000, 3_600_000, 14_400_000, DAY, 2 * DAY, 3 * DAY, 7 * DAY, 14 * DAY, 30 * DAY].map(|ms| look_back(ms).0);
        assert_eq!(read, [750, 750, 500, 400, 400, 250, 200, 200, 156, 104, 60]);
        assert_eq!(measure(&ticks(7 * DAY, 0)[..40], 7 * DAY).map(|s| (s.score, s.word)), Some((None, Word::Few)));
    }

    #[test]
    fn a_night_s_gap_is_one_bar_s_move_not_a_swing() {
        // Ten sessions of a calm rise, each opening 2% under the close before it and made up in the first bar's minutes.
        let calm = moves(750, 0.0004, 0.0015);
        let build = |gap: f64, night: i64| -> Vec<Tick> {
            let mut p = 100.0f64;
            calm.iter()
                .enumerate()
                .map(|(i, v)| {
                    if i > 0 && i % 75 == 0 {
                        p *= f64::exp(if (i / 75) % 2 == 0 { gap } else { -gap });
                    }
                    let open = p;
                    p *= v.exp();
                    Tick { time: (i / 75) as i64 * night + (i % 75) as i64 * 300_000, open, high: open.max(p) * 1.001, low: open.min(p) * 0.999, close: p, volume: 10.0 }
                })
                .collect()
        };
        let (gapped, none) = (measure(&build(0.02, DAY), 300_000).unwrap(), measure(&build(0.0, DAY), 300_000).unwrap());
        assert_eq!(gapped.count, none.count, "{gapped:?}");
        // The same jumps while it trades round the clock are its own swings.
        let own = measure(&build(0.02, 75 * 300_000), 300_000).unwrap();
        assert!(own.count > gapped.count && own.score < gapped.score, "{own:?}");
    }
}
