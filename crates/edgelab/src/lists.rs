//! Every chosen screen's list on every trading day (the setup quality's, in
//! crates/quality), **point in time**, from the live screens' own code
//! (`tradoor_screens::evaluate`, the function the server's screens page runs).
//!
//! The list for trading day D is the one the screens would have shown after
//! D−1's close: each stock's last [`tradoor_screens::KEPT`] daily bars up to
//! D−1 (only stocks that traded on D−1, as live), RS ratings ranked among
//! that day's liquid stocks, NIFTY's closes up to D−1, quarterly figures
//! usable by D−1 (the quarter's end + the lag), delivery up to D−1, and each
//! industry's (else sector's) three months against NIFTY from that day's
//! stocks. Nothing of D or later is read for the list. The whole list is
//! kept (the live page shows at most 200; Top Picks 15) in the screen's own
//! order, then the liquidity floor (20-day average traded value
//! and price, as of D−1) drops names too thin to trade.
//!
//! The pass runs in chunks of days (each stock's bars of the chunk and the
//! 400 sessions before it in memory, never the whole history), its days
//! spread over a few threads.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tradoor_core::Candle;
use tradoor_engine::Atr;
use tradoor_screens::{Bar, Fundamentals, Listed};

use crate::config::{RunConfig, UNIVERSE_ROW};
use crate::data::{DataSource, Day, DayBar, Quarter, StockInfo};
use crate::prepare::Calendar;

/// Sessions of daily bars a day's figures read (the ATR's 400, more than the screens' 260).
pub const LOOK_BACK: usize = 400;
/// Calendar days a chunk of the pass covers.
pub const CHUNK: usize = 120;

/// What is known of a stock on a list, as of the list's close.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Facts {
    /// Daily ATR(14) from the 400 sessions up to the close (as the live engine reads it).
    pub atr: Option<f64>,
    /// Its RS rating that day (1 to 99), as the screens rated it.
    pub rs: Option<u8>,
    /// Where its industry's (else sector's) three months against NIFTY ranked among the
    /// day's stocks', 0 (weakest) to 100 (strongest); none without a group or NIFTY.
    pub group_pct: Option<f64>,
}

/// The lists of one run.
#[derive(Clone, Debug, Default)]
pub struct Lists {
    /// The screens in the run's order (`universe` included when chosen).
    pub screens: Vec<String>,
    /// Per calendar day (by index): per screen, its stocks as of that day's close, best first;
    /// `None` outside the days the run trades on (and the day before its first).
    pub by_day: Vec<Option<Vec<Vec<u32>>>>,
    /// Per calendar day: the facts of every stock on some list, sorted by stock (a
    /// sorted vector, not a map: hundreds of names a day over years of days).
    pub facts: Vec<Vec<(u32, Facts)>>,
}

impl Lists {
    /// The facts of `stock` at calendar day `cal`'s close, if it was on a list.
    pub fn facts_on(&self, cal: usize, stock: u32) -> Option<&Facts> {
        let day = self.facts.get(cal)?;
        day.binary_search_by_key(&stock, |f| f.0).ok().map(|k| &day[k].1)
    }
}

fn bar(b: &DayBar) -> Bar {
    Bar { day: b.day, open: b.open, high: b.high, low: b.low, close: b.close, volume: b.volume }
}

/// The screens' figures known on `day`, from a company's quarters (oldest first):
/// growth on the same quarter a year before, for the latest usable quarter and
/// the two before it, as the server works them out of the page
/// (financials.rs), each quarter usable from its end + `lag` days. ROE, ROCE,
/// P/E and debt are not known historically: left out (none).
pub fn fundamentals_on(quarters: &[Quarter], day: Day, lag: i64) -> Option<Fundamentals> {
    let usable: Vec<&Quarter> = quarters.iter().filter(|q| q.end + lag <= day).collect();
    let l = usable.len().checked_sub(1)?;
    let end = usable[l].end;
    // The quarter `back` quarters before the latest (by date, 15 days' slack), or that one's year-ago one.
    let quarter = |back: usize| -> Option<usize> {
        if back == 0 {
            return Some(l);
        }
        let want = back as i64 * 91;
        usable[..l].iter().rposition(|q| (end - q.end - want).abs() <= 15)
    };
    let year_before = |i: usize| -> Option<usize> { usable[..i].iter().rposition(|q| (350..=380).contains(&(usable[i].end - q.end))) };
    let val = |f: fn(&Quarter) -> Option<f64>, i: Option<usize>| i.and_then(|i| f(usable[i]));
    let sales = |q: &Quarter| q.sales;
    let profit = |q: &Quarter| q.profit;
    let at = |f: fn(&Quarter) -> Option<f64>, back: usize| val(f, quarter(back));
    let ago = |f: fn(&Quarter) -> Option<f64>, back: usize| val(f, quarter(back).and_then(year_before));
    let yoy = |f: fn(&Quarter) -> Option<f64>, back: usize| match (at(f, back), ago(f, back)) {
        (Some(now), Some(then)) if then > 0.0 => Some((now / then - 1.0) * 100.0),
        _ => None,
    };
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (y, m, _) = tradoor_core::time::civil_from_days(end);
    Some(Fundamentals {
        quarter: format!("{} {y}", MONTHS[(m as usize).clamp(1, 12) - 1]),
        sales_yoy: yoy(sales, 0),
        profit_yoy: yoy(profit, 0),
        profit_yoy_prev: yoy(profit, 1),
        profit_yoy_prev2: yoy(profit, 2),
        profit: at(profit, 0),
        profit_year_ago: ago(profit, 0),
        roe: None,
        roce: None,
        pe: None,
        debt_equity: None,
    })
}

/// A stock's figures over time: each change with the day it became known.
fn fundamentals_timeline(quarters: &[Quarter], lag: i64) -> Vec<(Day, Fundamentals)> {
    let mut out: Vec<(Day, Fundamentals)> = Vec::new();
    let mut days: Vec<Day> = quarters.iter().map(|q| q.end + lag).collect();
    days.sort_unstable();
    days.dedup();
    for d in days {
        if let Some(f) = fundamentals_on(quarters, d, lag) {
            out.push((d, f));
        }
    }
    out
}

/// Every worker's output, in order. A worker that panicked fails the whole
/// pass (the run reports it) instead of leaving its days without a list, which
/// would read as quiet days and bias every pair.
fn join_all<T>(handles: Vec<std::thread::ScopedJoinHandle<'_, Vec<T>>>) -> Vec<T> {
    let mut out = Vec::new();
    for h in handles {
        match h.join() {
            Ok(v) => out.extend(v),
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }
    out
}

/// Every chosen screen's list for each calendar day in `[first, last]` (by
/// index), and the facts of the stocks on them (`facts`: whether any model needs them).
#[allow(clippy::too_many_arguments)]
pub fn build(src: &dyn DataSource, cfg: &RunConfig, stocks: &[StockInfo], calendar: &Calendar, first: usize, last: usize, facts: bool, cancel: &AtomicBool, tick: &dyn Fn(usize, usize)) -> Option<Lists> {
    let screens = cfg.shortlist.screens.clone();
    let n_cal = calendar.days.len();
    let mut out = Lists {
        screens: screens.clone(),
        by_day: vec![None; n_cal],
        facts: vec![Vec::new(); n_cal],
    };
    if first > last || last >= n_cal {
        return Some(out);
    }
    // Which rule each screen is (top picks: usize::MAX; the universe: usize::MAX - 1).
    let which: Vec<usize> = screens
        .iter()
        .map(|id| if id == "top-picks" { usize::MAX } else if id == UNIVERSE_ROW { usize::MAX - 1 } else { tradoor_screens::RULES.iter().position(|r| r.0 == id).unwrap_or(usize::MAX - 2) })
        .collect();
    let lag = cfg.fundamentals_lag_days;
    // Once per run: figures, delivery, NIFTY's closes.
    let fins: Vec<Vec<(Day, Fundamentals)>> = stocks.iter().map(|s| src.quarters(&s.symbol).map(|q| fundamentals_timeline(&q, lag)).unwrap_or_default()).collect();
    let delivery: Vec<Vec<(i64, f64, f64)>> = {
        let all = src.delivery();
        stocks.iter().map(|s| all.get(&s.symbol).cloned().unwrap_or_default()).collect()
    };
    let nifty = src.index_daily();
    let bench: HashMap<i64, f64> = nifty.iter().map(|b| (b.day, b.close)).collect();
    let nifty_close: Vec<Option<f64>> = {
        let mut v = vec![None; n_cal];
        for b in &nifty {
            if let Some(i) = calendar.pos(b.day) {
                v[i] = Some(b.close);
            }
        }
        v
    };
    let industries: Vec<Option<Arc<str>>> = stocks.iter().map(|s| s.industry.as_deref().map(Arc::from)).collect();
    let sectors: Vec<Option<Arc<str>>> = stocks.iter().map(|s| s.sector.as_deref().map(Arc::from)).collect();
    let min_value = cfg.min_avg_value();
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 4).saturating_sub(1).max(1);
    let total = last + 1 - first;
    let mut c0 = first;
    while c0 <= last {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let c1 = (c0 + CHUNK - 1).min(last);
        // Each stock's bars of the chunk, the look-back before it, and the day after it.
        let (d0, d1) = (calendar.days[c0], calendar.days[(c1 + 1).min(n_cal - 1)]);
        let chunk: Vec<Vec<DayBar>> = stocks
            .iter()
            .map(|s| {
                let all = src.daily(&s.symbol);
                let i = all.partition_point(|b| b.day < d0);
                let j = all.partition_point(|b| b.day <= d1);
                all[i.saturating_sub(LOOK_BACK)..j].to_vec()
            })
            .collect();
        let shots: Vec<Vec<Bar>> = chunk.iter().map(|b| b.iter().map(bar).collect()).collect();
        let days: Vec<usize> = (c0..=c1).collect();
        #[allow(clippy::type_complexity)]
        let results: Vec<(usize, Vec<Vec<u32>>, Vec<(u32, Facts)>)> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..workers)
                .map(|w| {
                    let days = &days;
                    let (chunk, shots, fins, delivery, bench, industries, sectors, which, nifty_close) = (&chunk, &shots, &fins, &delivery, &bench, &industries, &sectors, &which, &nifty_close);
                    scope.spawn(move || {
                        let mut out = Vec::new();
                        for &p in days.iter().skip(w).step_by(workers) {
                            if cancel.load(Ordering::Relaxed) {
                                break;
                            }
                            let day = calendar.days[p];
                            // The stocks that traded on the day, with their bars up to it.
                            let mut ids: Vec<u32> = Vec::new();
                            let mut listed: Vec<Listed<'_>> = Vec::new();
                            let mut at: Vec<usize> = Vec::new();
                            let mut group_acc: HashMap<(bool, Arc<str>), (f64, u32)> = HashMap::new();
                            let mut ret3m: Vec<Option<f64>> = Vec::new();
                            for (si, bars) in chunk.iter().enumerate() {
                                let i = bars.partition_point(|b| b.day < day);
                                if bars.get(i).is_none_or(|b| b.day != day) {
                                    continue;
                                }
                                let from = (i + 1).saturating_sub(tradoor_screens::KEPT);
                                let window = &shots[si][from..=i];
                                let f = fins[si].partition_point(|(d, _)| *d <= day).checked_sub(1).map(|k| &fins[si][k].1);
                                let dl = &delivery[si];
                                let dj = dl.partition_point(|d| d.0 <= day);
                                let n = window.len();
                                let r3 = (n > 63).then(|| (window[n - 1].close / window[n - 1 - 63].close - 1.0) * 100.0);
                                if let Some(r) = r3 {
                                    for (is_ind, g) in [(true, &industries[si]), (false, &sectors[si])] {
                                        if let Some(g) = g {
                                            let e = group_acc.entry((is_ind, g.clone())).or_default();
                                            e.0 += r;
                                            e.1 += 1;
                                        }
                                    }
                                }
                                ret3m.push(r3);
                                ids.push(si as u32);
                                at.push(i);
                                listed.push(Listed { market: String::new(), ticker: String::new(), name: None, bars: window, delivery: &dl[dj.saturating_sub(40)..dj], fin: f, group: None, sector: None });
                            }
                            // Each stock's industry's (else sector's) three months against NIFTY, from the day's stocks.
                            let nifty3m = nifty_close.get(p).copied().flatten().zip(p.checked_sub(63).and_then(|q| nifty_close[q])).map(|(a, b)| (a / b - 1.0) * 100.0);
                            if let Some(n3) = nifty3m {
                                for (k, &si) in ids.iter().enumerate() {
                                    let si = si as usize;
                                    let g = |is_ind: bool, name: &Option<Arc<str>>| name.as_ref().and_then(|g| group_acc.get(&(is_ind, g.clone()))).map(|(s, c)| s / *c as f64 - n3);
                                    listed[k].group = g(true, &industries[si]).or_else(|| g(false, &sectors[si]));
                                }
                            }
                            let ev = tradoor_screens::evaluate(&listed, Some(bench));
                            // The backtest's floor, as of the day's close: 20-day average traded value and price.
                            let floor: Vec<bool> = ids
                                .iter()
                                .zip(&at)
                                .map(|(&si, &i)| {
                                    let bars = &chunk[si as usize];
                                    let avg = if i + 1 >= 20 { bars[i + 1 - 20..=i].iter().map(|b| b.close * b.volume).sum::<f64>() / 20.0 } else { 0.0 };
                                    avg >= min_value && bars[i].close >= cfg.min_price
                                })
                                .collect();
                            let lists: Vec<Vec<u32>> = which
                                .iter()
                                .map(|&w| {
                                    let local: Vec<usize> = match w {
                                        usize::MAX => ev.picks.iter().map(|p| p.0).collect(),
                                        x if x == usize::MAX - 1 => (0..ids.len()).collect(),
                                        x if x < ev.lists.len() => ev.lists[x].iter().map(|f| f.stock).collect(),
                                        _ => Vec::new(),
                                    };
                                    local.into_iter().filter(|&k| floor[k]).map(|k| ids[k]).collect()
                                })
                                .collect();
                            let mut fx: Vec<(u32, Facts)> = Vec::new();
                            if facts {
                                // Each group's strength placed among the day's stocks with one.
                                let mut groups: Vec<f64> = listed.iter().filter_map(|l| l.group).collect();
                                groups.sort_by(f64::total_cmp);
                                let pct = |g: f64| if groups.len() < 2 { 50.0 } else { groups.partition_point(|v| *v < g) as f64 * 100.0 / (groups.len() - 1) as f64 };
                                let mut need: Vec<u32> = lists.iter().flatten().copied().collect();
                                need.sort_unstable();
                                need.dedup();
                                fx = need
                                    .into_iter()
                                    .map(|si| {
                                        let k = ids.binary_search(&si).unwrap_or(0);
                                        let bars = &chunk[si as usize][(at[k] + 1).saturating_sub(LOOK_BACK)..=at[k]];
                                        let atr = Atr::last_of(&bars.iter().map(DayBar::candle).collect::<Vec<Candle>>(), 14);
                                        (si, Facts { atr, rs: ev.rs.get(k).copied().flatten(), group_pct: listed[k].group.map(|g| pct(g).min(100.0)) })
                                    })
                                    .collect();
                            }
                            out.push((p, lists, fx));
                        }
                        out
                    })
                })
                .collect();
            join_all(handles)
        });
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        for (p, lists, fx) in results {
            out.by_day[p] = Some(lists);
            out.facts[p] = fx;
        }
        tick(c1 + 1 - first, total);
        c0 = c1 + 1;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::parse_day;

    fn q(end: &str, sales: f64, profit: f64) -> Quarter {
        Quarter { end: parse_day(end).unwrap(), sales: Some(sales), profit: Some(profit) }
    }

    #[test]
    fn figures_are_those_known_on_the_day() {
        let qs = vec![
            q("2023-03-31", 100.0, 10.0),
            q("2023-06-30", 100.0, 10.0),
            q("2023-09-30", 100.0, 10.0),
            q("2023-12-31", 100.0, -5.0),
            q("2024-03-31", 130.0, 15.0),
            q("2024-06-30", 120.0, 12.0),
            q("2024-09-30", 150.0, 20.0),
        ];
        let d = |s: &str| parse_day(s).unwrap();
        // Mar 2024 usable from 30 May 2024 (lag 60): before it, Dec 2023 against nothing.
        let before = fundamentals_on(&qs, d("2024-05-29"), 60).unwrap();
        assert_eq!((before.quarter.as_str(), before.sales_yoy), ("Dec 2023", None));
        let on = fundamentals_on(&qs, d("2024-05-30"), 60).unwrap();
        assert_eq!(on.quarter, "Mar 2024");
        assert_eq!(on.sales_yoy.map(f64::round), Some(30.0));
        assert_eq!(on.profit_yoy.map(f64::round), Some(50.0));
        // Sep 2024: profit +100% on Sep 2023; the quarter before (Jun 2024) +20% on Jun 2023; Mar +50%.
        let late = fundamentals_on(&qs, d("2024-12-01"), 60).unwrap();
        assert_eq!(late.quarter, "Sep 2024");
        assert_eq!((late.profit_yoy.map(f64::round), late.profit_yoy_prev.map(f64::round), late.profit_yoy_prev2.map(f64::round)), (Some(100.0), Some(20.0), Some(50.0)));
        assert_eq!((late.profit, late.profit_year_ago), (Some(20.0), Some(10.0)));
        assert_eq!((late.roe, late.roce, late.debt_equity), (None, None, None), "not known historically");
        assert!(fundamentals_on(&qs, d("2023-04-01"), 60).is_none());
    }

    #[test]
    fn facts_are_read_by_stock() {
        let f = |c: f64| Facts { atr: Some(c), ..Facts::default() };
        let lists = Lists { facts: vec![vec![(2, f(20.0)), (7, f(70.0)), (9, f(90.0))], vec![]], ..Lists::default() };
        assert_eq!(lists.facts_on(0, 7).and_then(|x| x.atr), Some(70.0));
        assert!(lists.facts_on(0, 3).is_none() && lists.facts_on(5, 2).is_none());
    }

    #[test]
    fn a_worker_that_panics_fails_the_pass() {
        let caught = std::panic::catch_unwind(|| {
            std::thread::scope(|scope| {
                let hs = vec![scope.spawn(|| vec![1, 2]), scope.spawn(|| -> Vec<i32> { panic!("bad file") })];
                join_all(hs)
            })
        });
        assert!(caught.is_err(), "a lost worker's days must not vanish quietly");
        let ok = std::thread::scope(|scope| join_all(vec![scope.spawn(|| vec![1, 2]), scope.spawn(|| vec![3])]));
        assert_eq!(ok, [1, 2, 3]);
    }
}
