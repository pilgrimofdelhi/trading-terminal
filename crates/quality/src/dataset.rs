//! The events: every stock on a long-bias screener list, every day since
//! 2020, point in time.
//!
//! The lists are Edge Lab's (`tradoor_edgelab::lists::build`: the live screens'
//! own code over each day's bars up to its close, the backtest's liquidity
//! floor applied), each cut as the live page cuts it (200 names, 50 for the
//! day's gainers, Top Picks 15): the rows the owner would have seen. One
//! event = (stock, day, screen). Its features are as of the day's close
//! ([`crate::features`]); its label is the triple barrier from the next
//! session's open ([`crate::label`]).
//!
//! **Size.** A day lists a thousand names or more across 30-odd screens, so
//! six years make a couple of million events. When there are more than
//! `max_events`, whole stock-days are kept by a fixed hash at the highest rate
//! of ½, ¼, … that fits: the same data always keeps the same events, and a
//! stock-day keeps all its screens (their weights are shared anyway).
//!
//! The pass runs in segments of 250 sessions (the lists of a segment in memory,
//! never the whole history's), each stock's bars read once a segment.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use tradoor_edgelab::data::Quarter;
use tradoor_edgelab::lists::{self, fundamentals_on};
use tradoor_edgelab::prepare::Calendar;
use tradoor_edgelab::{DataSource, Day, RunConfig, StockInfo};

use crate::features::{self, F};
use crate::label::{self, Barrier, Exit};

/// The regime model's reading by day: P(uptrend) and the most likely state (0 down, 1 choppy, 2 up).
pub type Regime = HashMap<Day, (f64, u8)>;

/// A stock-day's figures and outcome.
type Figures = ([f32; F], Option<Label>);

/// A labelled outcome, compact.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Label {
    pub hit: bool,
    pub exit: Exit,
    /// The calendar session of the exit (the label window's end).
    pub end: u32,
    /// The forward 10-session return, percent.
    pub ret: f32,
    /// The trade's net R with Edge Lab's costs (none when it could not be sized).
    pub r: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// Index into [`Dataset::stocks`].
    pub stock: u32,
    /// Index into [`Dataset::days`]: the list's close.
    pub t: u32,
    /// Index into [`Dataset::screens`], and the place on the list (1 = first).
    pub screen: u16,
    pub rank: u16,
    pub x: [f32; F],
    pub y: Option<Label>,
}

#[derive(Clone, Debug, Default)]
pub struct Dataset {
    pub stocks: Vec<StockInfo>,
    pub screens: Vec<String>,
    /// The calendar (NIFTY 50's sessions).
    pub days: Vec<Day>,
    pub events: Vec<Event>,
    /// The share of stock-days kept (1 when all fit), and the events seen before it.
    pub keep_rate: f64,
    pub seen: usize,
}

/// What a build reads besides the data.
pub struct Build<'a> {
    /// The screens (`shortlist.screens`), the floor, the fundamentals' lag, the costs.
    pub cfg: &'a RunConfig,
    pub regime: &'a Regime,
    /// The first list day.
    pub from: Day,
    pub max_events: usize,
    pub barrier: Barrier,
}

/// Sessions a segment covers.
pub const SEGMENT: usize = 250;

/// How many of a screen's names the live page shows.
pub fn page_cut(id: &str) -> usize {
    match id {
        "top-picks" => tradoor_screens::TOP_PICKS,
        tradoor_edgelab::config::UNIVERSE_ROW => usize::MAX,
        _ => tradoor_screens::most_of(id),
    }
}

/// A stock-day's fixed place in [0, 1): the hash that decides what is kept.
pub fn keep_hash(stock: u32, day: Day) -> f64 {
    let mut z = (u64::from(stock) << 32) ^ (day as u64) ^ 0x9E37_79B9_7F4A_7C15;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

fn calendar_of(src: &dyn DataSource, stocks: &[StockInfo]) -> Calendar {
    let mut days: Vec<Day> = src.index_daily().iter().map(|b| b.day).collect();
    if days.is_empty() {
        for s in stocks {
            days.extend(src.daily(&s.symbol).iter().map(|b| b.day));
        }
    }
    Calendar::new(days)
}

struct Pass<'a> {
    src: &'a dyn DataSource,
    b: &'a Build<'a>,
    stocks: &'a [StockInfo],
    cal: &'a Calendar,
    quarters: HashMap<u32, Option<Vec<Quarter>>>,
}

impl Pass<'_> {
    /// The events of calendar days `first..=last`; `labelled`: only those with an outcome.
    fn segment(&mut self, first: usize, last: usize, labelled: bool, keep: f64, cancel: &AtomicBool) -> Option<(Vec<Event>, usize)> {
        let cfg = self.b.cfg;
        let lists = lists::build(self.src, cfg, self.stocks, self.cal, first, last, true, cancel, &|_, _| {})?;
        // Per stock: (day, screen, rank) of each listing, and per stock-day the screens it is on.
        let mut by_stock: HashMap<u32, Vec<(usize, u16, u16)>> = HashMap::new();
        let mut on: HashMap<(u32, usize), u16> = HashMap::new();
        let mut seen = 0;
        for p in first..=last {
            let Some(day_lists) = lists.by_day[p].as_ref() else { continue };
            for (k, list) in day_lists.iter().enumerate() {
                for (rank, &s) in list.iter().take(page_cut(&lists.screens[k])).enumerate() {
                    seen += 1;
                    *on.entry((s, p)).or_default() += 1;
                    if keep_hash(s, self.cal.days[p]) < keep {
                        by_stock.entry(s).or_default().push((p, k as u16, (rank + 1).min(u16::MAX as usize) as u16));
                    }
                }
            }
        }
        let mut out = Vec::new();
        let mut ids: Vec<u32> = by_stock.keys().copied().collect();
        ids.sort_unstable();
        for s in ids {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let items = &by_stock[&s];
            let info = &self.stocks[s as usize];
            let bars = self.src.daily(&info.symbol);
            let blend = features::har_blend(&bars);
            let quarters = self.quarters.entry(s).or_insert_with(|| self.src.quarters(&info.symbol)).clone();
            // Each stock-day's figures once, shared by its screens.
            let mut cache: HashMap<usize, Option<Figures>> = HashMap::new();
            for &(p, screen, rank) in items {
                let day = self.cal.days[p];
                let got = cache.entry(p).or_insert_with(|| {
                    let i = bars.partition_point(|b| b.day < day);
                    if bars.get(i).is_none_or(|b| b.day != day) {
                        return None;
                    }
                    let facts = lists.facts_on(p, s);
                    let atr = facts.and_then(|f| f.atr);
                    let mut x = features::bar_features(&bars, &blend, i, atr);
                    x[features::RS] = facts.and_then(|f| f.rs).map_or(f32::NAN, f32::from);
                    x[features::GROUP] = facts.and_then(|f| f.group_pct).map_or(f32::NAN, |g| g as f32);
                    if let Some(f) = quarters.as_deref().and_then(|q| fundamentals_on(q, day, cfg.fundamentals_lag_days)) {
                        x[features::SALES] = f.sales_yoy.map_or(f32::NAN, |v| v as f32);
                        x[features::PROFIT] = f.profit_yoy.map_or(f32::NAN, |v| v as f32);
                    }
                    if let Some(&(up, state)) = self.b.regime.get(&day) {
                        x[features::P_UP] = up as f32;
                        x[features::STATE] = f32::from(state);
                    }
                    x[features::SCREENS] = f32::from(on.get(&(s, p)).copied().unwrap_or(1));
                    let y = atr.and_then(|a| label::label(&bars, i, a, self.cal.days.get(p + 1).copied(), &self.b.barrier)).map(|o| {
                        let exit_day = bars[i + o.held].day;
                        let end = self.cal.days.partition_point(|d| *d < exit_day).min(self.cal.days.len() - 1) as u32;
                        Label { hit: o.hit, exit: o.exit, end, ret: o.ret as f32, r: label::net_r(&o, cfg, bars[i + 1].day, exit_day).map(|r| r as f32) }
                    });
                    Some((x, y))
                });
                let Some((x, y)) = got else { continue };
                if labelled && y.is_none() {
                    continue;
                }
                out.push(Event { stock: s, t: p as u32, screen, rank, x: *x, y: *y });
            }
        }
        Some((out, seen))
    }
}

/// Every labelled event from `from` on, in time order (then stock, screen).
pub fn build(src: &dyn DataSource, b: &Build<'_>, cancel: &AtomicBool, tick: &dyn Fn(usize, usize)) -> Option<Dataset> {
    let stocks = src.stocks();
    let cal = calendar_of(src, &stocks);
    let n = cal.days.len();
    let mut ds = Dataset { screens: b.cfg.shortlist.screens.clone(), days: cal.days.clone(), keep_rate: 1.0, ..Dataset::default() };
    let first = cal.days.partition_point(|d| *d < b.from);
    if n == 0 || first >= n {
        ds.stocks = stocks;
        return Some(ds);
    }
    let mut pass = Pass { src, b, stocks: &stocks, cal: &cal, quarters: HashMap::new() };
    let mut keep = 1.0;
    let mut p = first;
    while p < n {
        let q = (p + SEGMENT - 1).min(n - 1);
        let (mut evs, seen) = pass.segment(p, q, true, keep, cancel)?;
        ds.seen += seen;
        ds.events.append(&mut evs);
        // Over the cap: halve the rate and drop what no longer passes.
        while ds.events.len() > b.max_events.max(1) {
            keep /= 2.0;
            ds.events.retain(|e| keep_hash(e.stock, cal.days[e.t as usize]) < keep);
        }
        tick(q + 1 - first, n - first);
        p = q + 1;
    }
    ds.events.sort_by_key(|e| (e.t, e.stock, e.screen));
    ds.keep_rate = keep;
    drop(pass);
    ds.stocks = stocks;
    Some(ds)
}

/// The newest close's events (no outcome yet): what the Screener shows today.
pub fn latest(src: &dyn DataSource, b: &Build<'_>) -> Option<Dataset> {
    let stocks = src.stocks();
    let cal = calendar_of(src, &stocks);
    let last = cal.days.len().checked_sub(1)?;
    let mut pass = Pass { src, b, stocks: &stocks, cal: &cal, quarters: HashMap::new() };
    let (events, seen) = pass.segment(last, last, false, 1.0, &AtomicBool::new(false))?;
    drop(pass);
    Some(Dataset { stocks, screens: b.cfg.shortlist.screens.clone(), days: cal.days.clone(), events, keep_rate: 1.0, seen })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tradoor_edgelab::synth::{Spec, generate};

    pub fn market(stocks: usize, days: usize) -> tradoor_edgelab::synth::SynthMarket {
        generate(Spec { stocks, days, intraday_days: 5, ..Spec::default() })
    }

    pub fn cfg() -> RunConfig {
        RunConfig { min_avg_value_cr: 0.0, min_price: 0.0, ..RunConfig::default() }
    }

    #[test]
    fn events_are_the_page_lists_with_their_outcomes() {
        let m = market(30, 420);
        let cfg = cfg();
        let regime = Regime::new();
        let from = m.nifty[300].day;
        let b = Build { cfg: &cfg, regime: &regime, from, max_events: 1_000_000, barrier: Barrier::default() };
        let ds = build(&m, &b, &AtomicBool::new(false), &|_, _| {}).unwrap();
        assert!(ds.events.len() > 100, "{}", ds.events.len());
        assert_eq!(ds.keep_rate, 1.0);
        let last = ds.days.len() - 1;
        for e in &ds.events {
            let y = e.y.unwrap();
            assert!(ds.days[e.t as usize] >= from);
            assert!(y.end > e.t && y.end as usize <= last && y.end - e.t <= 10 + 2, "a window of ten sessions at most");
            assert!(e.x[features::SCREENS] >= 1.0);
        }
        // No outcome yet for the last ten sessions' lists.
        assert!(ds.events.iter().all(|e| (e.t as usize) + 10 <= last));
        // The same data, the same events.
        let again = build(&m, &b, &AtomicBool::new(false), &|_, _| {}).unwrap();
        assert_eq!(format!("{:?}", ds.events), format!("{:?}", again.events), "NaN-safe: compared as printed");
        // Sorted in time.
        assert!(ds.events.windows(2).all(|w| (w[0].t, w[0].stock, w[0].screen) <= (w[1].t, w[1].stock, w[1].screen)));
    }

    #[test]
    fn a_cap_keeps_whole_stock_days_by_hash() {
        let m = market(30, 380);
        let cfg = cfg();
        let regime = Regime::new();
        let from = m.nifty[300].day;
        let all = build(&m, &Build { cfg: &cfg, regime: &regime, from, max_events: 1_000_000, barrier: Barrier::default() }, &AtomicBool::new(false), &|_, _| {}).unwrap();
        let cap = all.events.len() / 3;
        let some = build(&m, &Build { cfg: &cfg, regime: &regime, from, max_events: cap, barrier: Barrier::default() }, &AtomicBool::new(false), &|_, _| {}).unwrap();
        assert!(some.events.len() <= cap && some.keep_rate < 1.0);
        let expect: Vec<&Event> = all.events.iter().filter(|e| keep_hash(e.stock, all.days[e.t as usize]) < some.keep_rate).collect();
        assert_eq!(format!("{:?}", some.events.iter().collect::<Vec<_>>()), format!("{expect:?}"), "exactly the stock-days under the rate");
    }

    #[test]
    fn a_days_figures_are_the_same_with_the_future_cut_off() {
        let m = market(24, 380);
        let cfg = cfg();
        let regime = Regime::new();
        let p = 340;
        let day = m.nifty[p].day;
        let b = Build { cfg: &cfg, regime: &regime, from: day, max_events: 100_000, barrier: Barrier::default() };
        let full = build(&m, &b, &AtomicBool::new(false), &|_, _| {}).unwrap();
        // The market as it stood at that close: nothing after it.
        let mut cut = m.clone();
        cut.nifty.retain(|x| x.day <= day);
        for bars in cut.daily.values_mut() {
            bars.retain(|x| x.day <= day);
        }
        let then = latest(&cut, &b).unwrap();
        let at: Vec<&Event> = full.events.iter().filter(|e| full.days[e.t as usize] == day).collect();
        assert!(!at.is_empty());
        let key = |e: &Event| (e.stock, e.screen, e.rank, format!("{:?}", e.x));
        let mut a: Vec<_> = at.iter().map(|e| key(e)).collect();
        let mut c: Vec<_> = then.events.iter().map(key).collect();
        a.sort();
        c.sort();
        // Every labelled event of that day is on the cut-off market's list with the same figures.
        assert!(a.iter().all(|k| c.contains(k)), "a figure read the future");
    }

    #[test]
    fn the_regime_is_read_by_day_and_latest_has_no_outcome() {
        let m = market(24, 360);
        let cfg = cfg();
        let mut regime = Regime::new();
        for b in &m.nifty {
            regime.insert(b.day, (0.8, 2));
        }
        let b = Build { cfg: &cfg, regime: &regime, from: m.nifty[340].day, max_events: 100_000, barrier: Barrier::default() };
        let ds = build(&m, &b, &AtomicBool::new(false), &|_, _| {}).unwrap();
        assert!(ds.events.iter().all(|e| e.x[features::P_UP] == 0.8 && e.x[features::STATE] == 2.0));
        let today = latest(&m, &b).unwrap();
        assert!(!today.events.is_empty());
        assert!(today.events.iter().all(|e| e.y.is_none() && e.t as usize == today.days.len() - 1));
    }
}
