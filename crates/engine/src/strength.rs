//! How strong each stock of a list is against the others: the Trade Plan's
//! "Keep strongest" and Edge Lab's test of it, by one definition.
//!
//! Charting every pair A/B and asking who outperforms whom is, over one
//! period, sorting by return: A/B rises exactly when A returned more than B.
//! A stock's share of the pairings it wins is then its percentile rank, and
//! over several periods the average of its ranks. So:
//!
//! - **Moves**: the log return over the last [`PERIODS`] (5, 21 and 63)
//!   trading days up to one close, each divided by the stock's own volatility
//!   (the standard deviation of its daily log returns over the same
//!   [`WINDOW`] of 63 days), so a stock that always swings widely does not
//!   lead for that alone.
//! - **Ranks**: per period, the share of the other stocks it beats, a tie
//!   counting half: 100 beats every one, 0 none.
//! - **Score**: the plain average of the three ranks, 0 to 100.
//! - **Order**: by score; equal scores by the 63-day rank, then the 21-day,
//!   then the 5-day, then the name, so the same closes give the same order.
//! - A stock without a close on the day, or with fewer than
//!   [`MIN_TRADED`] of the last 64 days traded, has no rank: it comes after
//!   every ranked one, in the list's own order.
//!
//! Closes must be adjusted for splits and bonuses, and none may be of a
//! session still trading: that is the caller's part.

use std::collections::BTreeMap;

use tradoor_core::Candle;

use crate::indicators::{Atr, Sma};

/// The returns ranked: a week, a month and three months of trading days.
pub const PERIODS: [usize; 3] = [5, 21, 63];
/// The daily returns a stock's volatility is measured over: the longest period, the same for every stock.
pub const WINDOW: usize = 63;
/// The closes read: the day itself and the [`WINDOW`] before it.
pub const SESSIONS: usize = WINDOW + 1;
/// The least of those days a stock must have traded on to be ranked (a missing day keeps the close before it).
pub const MIN_TRADED: usize = SESSIONS - 3;
/// A stock this many daily ATR(14)s or more above its 50-day average is stretched. A mark only: it ranks as any other.
pub const STRETCHED_ATRS: f64 = 7.0;

/// A stock's returns over [`PERIODS`] at one close.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moves {
    /// Plain returns, percent (to show).
    pub pct: [f64; 3],
    /// Log returns over the stock's daily volatility (ranked), to nine decimals.
    pub scaled: [f64; 3],
}

/// Why a stock has no rank.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unranked {
    /// It has no close on the day.
    NoClose,
    /// It traded on only this many of the last [`SESSIONS`] days.
    Short(usize),
}

/// The moves of a stock from its daily closes (day, close; oldest first) at the last of `sessions`
/// (trading days, oldest first; the last [`SESSIONS`] are read). Closes after that day are not read.
pub fn moves(sessions: &[i64], closes: &[(i64, f64)]) -> Result<Moves, Unranked> {
    let sessions = &sessions[sessions.len().saturating_sub(SESSIONS)..];
    let mut line: Vec<f64> = Vec::with_capacity(SESSIONS);
    let (mut traded, mut held, mut on_day) = (0, None, false);
    // From the first session, with the close before it held in case it did not trade that day.
    let mut i = sessions.first().map_or(0, |first| closes.partition_point(|c| c.0 < *first).saturating_sub(1));
    for &day in sessions {
        on_day = false;
        while let Some(&(d, c)) = closes.get(i).filter(|c| c.0 <= day) {
            if c.is_finite() && c > 0.0 {
                held = Some(c);
                on_day = d == day;
            }
            i += 1;
        }
        traded += on_day as usize;
        line.extend(held);
    }
    if !on_day {
        return Err(Unranked::NoClose);
    }
    if line.len() < SESSIONS || traded < MIN_TRADED {
        return Err(Unranked::Short(traded));
    }
    let daily: Vec<f64> = line.windows(2).map(|w| (w[1] / w[0]).ln()).collect();
    let mean = daily.iter().sum::<f64>() / daily.len() as f64;
    let vol = (daily.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (daily.len() - 1) as f64).sqrt();
    let last = line[SESSIONS - 1];
    let over = |n: usize| last / line[SESSIONS - 1 - n];
    Ok(Moves {
        pct: PERIODS.map(|n| (over(n) - 1.0) * 100.0),
        // Rounded so that two stocks with the same moves tie, whatever their prices.
        scaled: PERIODS.map(|n| if vol > 1e-9 { (over(n).ln() / vol * 1e9).round() / 1e9 } else { 0.0 }),
    })
}

/// A ranked stock's figures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rank {
    /// 0 to 100: the average of `ranks`.
    pub score: f64,
    /// The share of the other ranked stocks it beats over each of [`PERIODS`], percent (a tie is half a win).
    pub ranks: [f64; 3],
}

/// A list ranked: `ranks` and `order` are by the list's positions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ranked {
    /// None for a stock with no rank.
    pub ranks: Vec<Option<Rank>>,
    /// Each stock's place, 1 the strongest; those with no rank after all the others, in the list's order.
    pub order: Vec<usize>,
    /// How many have a rank.
    pub ranked: usize,
}

/// Ranks a list: each stock's name (the last tie-break) and its moves, where it has them.
pub fn rank<K: Ord>(list: &[(K, Option<Moves>)]) -> Ranked {
    let with: Vec<(usize, Moves)> = list.iter().enumerate().filter_map(|(i, (_, m))| Some((i, (*m)?))).collect();
    let n = with.len();
    let sorted: [Vec<f64>; 3] = std::array::from_fn(|p| {
        let mut v: Vec<f64> = with.iter().map(|(_, m)| m.scaled[p]).collect();
        v.sort_by(f64::total_cmp);
        v
    });
    // Half-wins in whole numbers (two a win, one a tie), so equal scores are equal.
    let points: Vec<[usize; 3]> = with
        .iter()
        .map(|(_, m)| {
            std::array::from_fn(|p| {
                let below = sorted[p].partition_point(|v| *v < m.scaled[p]);
                let not_above = sorted[p].partition_point(|v| *v <= m.scaled[p]);
                below + not_above - 1
            })
        })
        .collect();
    let share = |points: f64| if n > 1 { points * 50.0 / (n - 1) as f64 } else { 50.0 };
    let mut out = Ranked { ranks: vec![None; list.len()], order: vec![0; list.len()], ranked: n };
    let mut by: Vec<usize> = (0..n).collect();
    by.sort_by_key(|&k| {
        let [week, month, quarter] = points[k];
        (std::cmp::Reverse((week + month + quarter, quarter, month, week)), &list[with[k].0].0)
    });
    for (place, &k) in by.iter().enumerate() {
        let i = with[k].0;
        out.order[i] = place + 1;
        out.ranks[i] = Some(Rank { score: share(points[k].iter().sum::<usize>() as f64 / 3.0), ranks: points[k].map(|p| share(p as f64)) });
    }
    let mut next = n;
    for o in out.order.iter_mut().filter(|o| **o == 0) {
        next += 1;
        *o = next;
    }
    out
}

impl Ranked {
    /// The `n` strongest, as positions in the list's own order; one with no rank only when there is room left.
    pub fn strongest(&self, n: usize) -> Vec<usize> {
        (0..self.order.len()).filter(|&i| self.order[i] <= n).collect()
    }

    /// The `n` weakest of those with a rank, as positions in the list's own order: too little history is not weakness.
    pub fn weakest(&self, n: usize) -> Vec<usize> {
        (0..self.order.len()).filter(|&i| self.order[i] <= self.ranked && self.order[i] + n > self.ranked).collect()
    }
}

/// The latest sessions that may be passed over for one every stock has.
const LATE: usize = 5;

/// The last [`SESSIONS`] trading days of a list, oldest first, from its stocks' own days: a day counts when
/// at least half of the stocks kept by then traded on it. The last is the one close the list is ranked at: a
/// day that more than one in twenty of those that traded the session before have no bar of (its file still
/// coming in) is left for the session before, where they do. A stock that has stopped trading so holds a short
/// list back one session at most.
pub fn sessions_of(stocks: &[Vec<i64>]) -> Vec<i64> {
    let mut on: BTreeMap<i64, usize> = BTreeMap::new();
    for d in stocks.iter().flatten() {
        *on.entry(*d).or_default() += 1;
    }
    let mut starts: Vec<i64> = stocks.iter().filter_map(|d| d.first().copied()).collect();
    starts.sort_unstable();
    let mut out: Vec<i64> = on.iter().rev().filter(|(d, n)| **n * 2 >= starts.partition_point(|s| s <= d)).map(|(d, _)| *d).take(SESSIONS + LATE).collect();
    out.reverse();
    for _ in 0..LATE {
        let [.., before, last] = out[..] else { break };
        let traded = stocks.iter().filter(|d| d.contains(&before));
        let (n, both) = traded.fold((0, 0), |(n, both), d| (n + 1, both + d.contains(&last) as usize));
        if both * 20 >= n * 19 {
            break;
        }
        out.pop();
    }
    out.drain(..out.len().saturating_sub(SESSIONS));
    out
}

/// How many daily ATR(14)s the last close is above its 50-day average (negative under it); none before 50 days.
pub fn atrs_above_50d(bars: &[Candle]) -> Option<f64> {
    let last = bars.last()?.close;
    let closes: Vec<f64> = bars[bars.len().checked_sub(50)?..].iter().map(|b| b.close).collect();
    let atr = Atr::last_of(bars, crate::indicators::ATR_LEN).filter(|a| *a > 0.0)?;
    Some((last - Sma::last_of(&closes, 50)?) / atr)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAYS: i64 = SESSIONS as i64;

    fn sessions() -> Vec<i64> {
        (0..DAYS).collect()
    }

    /// Closes on every session from daily log returns `r(day)`, day 1 to 63, from `start`.
    fn closes(start: f64, r: impl Fn(i64) -> f64) -> Vec<(i64, f64)> {
        let mut lp = start.ln();
        (0..DAYS)
            .map(|d| {
                lp += if d > 0 { r(d) } else { 0.0 };
                (d, lp.exp())
            })
            .collect()
    }

    fn of(scaled: [f64; 3]) -> Option<Moves> {
        Some(Moves { pct: [0.0; 3], scaled })
    }

    #[test]
    fn a_return_is_sized_by_the_stock_s_own_volatility() {
        // +2% and −1% by turns, 63 days from +2%: 32 up, 31 down.
        let up_down = |x: f64| closes(100.0, move |d| if d % 2 == 1 { 0.02 * x } else { -0.01 * x });
        let m = moves(&sessions(), &up_down(1.0)).unwrap();
        // The mean is (0.64 − 0.31) / 63; each day is 0.03 apart, so the variance is 0.03² × 32 × 31 / 63 / 62.
        let vol = (0.03f64.powi(2) * 32.0 * 31.0 / 63.0 / 62.0).sqrt();
        // The last five days are +, −, +, −, +: 0.04; the last 21, eleven up and ten down: 0.12; all of it: 0.33.
        for (k, lr) in [0.04, 0.12, 0.33].into_iter().enumerate() {
            assert!((m.scaled[k] - lr / vol).abs() < 1e-6, "{k}: {} against {}", m.scaled[k], lr / vol);
            assert!((m.pct[k] - (f64::exp(lr) - 1.0) * 100.0).abs() < 1e-9);
        }
        // The same path swinging twice as wide returned more, and is no stronger.
        let wide = moves(&sessions(), &up_down(2.0)).unwrap();
        assert!(wide.pct[2] > 1.9 * m.pct[2]);
        assert_eq!(wide.scaled, m.scaled);
        // Nor is it at another price.
        let dear: Vec<(i64, f64)> = up_down(1.0).into_iter().map(|(d, c)| (d, c * 37.3)).collect();
        assert_eq!(moves(&sessions(), &dear).unwrap().scaled, m.scaled);
        // A stock that never moved is level, not a division by zero.
        assert_eq!(moves(&sessions(), &closes(50.0, |_| 0.0)).unwrap().scaled, [0.0; 3]);
    }

    #[test]
    fn only_the_closes_up_to_the_day_are_read() {
        let base = closes(100.0, |d| if d % 3 == 0 { -0.01 } else { 0.01 });
        let m = moves(&sessions(), &base).unwrap();
        let mut later = base.clone();
        later.extend([(DAYS, 500.0), (DAYS + 1, 1.0)]);
        assert_eq!(moves(&sessions(), &later).unwrap(), m);
        // Nor any before the window.
        let mut earlier = vec![(-9, 1.0), (-1, 900.0)];
        earlier.extend(base);
        assert_eq!(moves(&sessions(), &earlier).unwrap(), m);
    }

    #[test]
    fn too_little_history_has_no_rank() {
        let all = closes(100.0, |d| if d % 2 == 0 { -0.01 } else { 0.012 });
        assert_eq!(moves(&sessions(), &all[..all.len() - 1]), Err(Unranked::NoClose), "not traded on the day");
        assert_eq!(moves(&sessions(), &all[34..]), Err(Unranked::Short(30)), "listed 30 days ago");
        assert_eq!(moves(&sessions(), &all[1..]), Err(Unranked::Short(63)), "one day short of the first close");
        assert_eq!(moves(&sessions(), &[]), Err(Unranked::NoClose));
        assert_eq!(moves(&sessions()[1..], &all), Err(Unranked::Short(63)), "too few trading days known");
        // Three days missing keep the close before them; a fourth is too many.
        let without = |gone: &[i64]| all.iter().copied().filter(|c| !gone.contains(&c.0)).collect::<Vec<_>>();
        assert!(moves(&sessions(), &without(&[10, 11, 30])).is_ok());
        assert_eq!(moves(&sessions(), &without(&[10, 11, 30, 31])), Err(Unranked::Short(60)));
        // The first day's may be the close before it; a price of nothing is no close.
        let mut late = without(&[0]);
        late.insert(0, (-1, 100.0));
        assert_eq!(moves(&sessions(), &late).unwrap().scaled, moves(&sessions(), &all).unwrap().scaled);
        let mut bad = all.clone();
        bad[63].1 = 0.0;
        assert_eq!(moves(&sessions(), &bad), Err(Unranked::NoClose));
    }

    #[test]
    fn ranks_by_hand_are_the_round_robin() {
        // Weeks: a > b = c > d. Months: d > c > b > a. Quarters: b > a > c > d.
        let list = [("a", of([4.0, 1.0, 3.0])), ("b", of([2.0, 2.0, 4.0])), ("c", of([2.0, 3.0, 2.0])), ("d", of([1.0, 4.0, 1.0]))];
        let r = rank(&list);
        let ranks = |i: usize| r.ranks[i].unwrap().ranks.map(f64::round);
        // Of three pairings a week: a wins 3; b and c win one and tie one; d none.
        assert_eq!((ranks(0), ranks(1), ranks(2), ranks(3)), ([100.0, 0.0, 67.0], [50.0, 33.0, 100.0], [50.0, 67.0, 33.0], [0.0, 100.0, 0.0]));
        let score = |i: usize| r.ranks[i].unwrap().score;
        assert!((score(0) - (100.0 + 0.0 + 200.0 / 3.0) / 3.0).abs() < 1e-9);
        assert!((score(1) - (50.0 + 100.0 / 3.0 + 100.0) / 3.0).abs() < 1e-9);
        assert_eq!(r.order, [2, 1, 3, 4]);
        // The same as playing every pairing out.
        for (i, (_, m)) in list.iter().enumerate() {
            let m = m.unwrap().scaled;
            let mut won = 0.0;
            for (j, (_, o)) in list.iter().enumerate().filter(|(j, _)| *j != i) {
                let o = o.unwrap().scaled;
                won += (0..3).map(|p| if m[p] > o[p] { 1.0 } else if m[p] == o[p] { 0.5 } else { 0.0 }).sum::<f64>();
                assert_ne!(i, j);
            }
            assert!((score(i) - won / 9.0 * 100.0).abs() < 1e-9);
        }
    }

    #[test]
    fn ties_are_settled_the_same_way_every_time() {
        // Equal scores: the longer period first, then the name; whatever the list's order.
        let list = [("z", of([1.0, 1.0, 1.0])), ("m", of([1.0, 1.0, 1.0])), ("q", of([2.0, 1.0, 0.0])), ("b", of([0.0, 1.0, 2.0]))];
        let r = rank(&list);
        assert!(r.ranks.iter().all(|x| x.unwrap().score == 50.0));
        assert_eq!(r.order, [3, 2, 4, 1], "b by its quarter, then m and z by name, then q");
        let mut turned = list;
        turned.reverse();
        assert_eq!(rank(&turned).order, [1, 4, 2, 3]);
        assert_eq!(rank(&[("one", of([9.0; 3]))]).ranks[0].unwrap().score, 50.0, "nothing to beat");
        assert_eq!(rank::<&str>(&[]), Ranked::default());
    }

    #[test]
    fn those_without_a_rank_come_last_and_are_never_lost() {
        let list = [("new", None), ("weak", of([0.0; 3])), ("ipo", None), ("strong", of([1.0; 3])), ("mid", of([0.5; 3]))];
        let r = rank(&list);
        assert_eq!((r.order.clone(), r.ranked), (vec![4, 3, 5, 1, 2], 3));
        assert!(r.ranks[0].is_none() && r.ranks[2].is_none());
        assert_eq!(r.ranks[4].unwrap().score, 50.0, "ranked among the three with a rank");
        assert_eq!((r.strongest(2), r.weakest(2)), (vec![3, 4], vec![1, 4]), "in the list's order");
        // Room left goes to those with no rank, in the list's order; the weakest are ranked ones only.
        assert_eq!((r.strongest(4), r.weakest(4)), (vec![0, 1, 3, 4], vec![1, 3, 4]));
        assert_eq!(r.strongest(9).len(), 5);
        assert!(r.strongest(0).is_empty() && r.weakest(0).is_empty());
    }

    #[test]
    fn the_trading_days_are_what_most_of_the_list_traded() {
        let full: Vec<i64> = (0..100).collect();
        let but = |gone: &[i64]| full.iter().copied().filter(|d| !gone.contains(d)).collect::<Vec<_>>();
        // One stock has a bar of day 100 already: it does not set the close.
        let mut early = full.clone();
        early.push(100);
        let s = sessions_of(&[full.clone(), full.clone(), early, but(&[50])]);
        assert_eq!((s.len(), s.last(), s.first()), (SESSIONS, Some(&99), Some(&36)));
        assert!(s.contains(&50));
        // Day 99 in for three of four: all four are ranked at 98.
        let s = sessions_of(&[full.clone(), but(&[99]), full.clone(), full.clone()]);
        assert_eq!((s.len(), s.last()), (SESSIONS, Some(&98)));
        // One stopped trading days ago, or one in twenty lacks the day: the rest are not held back.
        assert_eq!(sessions_of(&[full.clone(), but(&[98, 99]), full.clone()]).last(), Some(&99));
        let mut twenty = vec![full.clone(); 19];
        twenty.push(but(&[99]));
        assert_eq!(sessions_of(&twenty).last(), Some(&99));
        // Stocks listed lately do not take the older days away.
        let young: Vec<i64> = (90..100).collect();
        assert_eq!(sessions_of(&[full.clone(), young.clone(), young.clone(), young]).len(), SESSIONS);
        assert!(sessions_of(&[]).is_empty());
    }

    #[test]
    fn stretched_is_counted_in_daily_atrs() {
        let bar = |d: i64, c: f64| Candle { open_time: d * 86_400_000, open: c, high: c + 1.0, low: c - 1.0, close: c, volume: 1.0, quote_volume: None, taker_buy: None };
        // Flat at 100 with a range of 2 a day: ATR 2, and on its average.
        let flat: Vec<Candle> = (0..60).map(|d| bar(d, 100.0)).collect();
        assert_eq!(atrs_above_50d(&flat), Some(0.0));
        assert_eq!(atrs_above_50d(&flat[..49]), None);
        // Then a jump to 120: the average is 100.4, and Wilder's ATR takes a fourteenth of the 21 true range.
        let mut up = flat;
        up.push(bar(60, 120.0));
        let atr = (2.0 * 13.0 + 21.0) / 14.0;
        assert!((atrs_above_50d(&up).unwrap() - 19.6 / atr).abs() < 1e-9);
    }
}
