//! The dip model's book: buy a pullback in a strong stock and hold it a few
//! sessions as delivery (CNC; MTF with interest when chosen), on daily bars.
//!
//! - **Signal**, at a close (the list's day): the stock on the book's list,
//!   above its 50-day average, and in a pullback: RSI(2) under the threshold
//!   (Connors) or N lower closes in a row.
//! - **Entry**, the next session: at its open plus slippage, or a buy limit
//!   X% under the signal close, filled if the day's low reaches it (at the
//!   open plus slippage, capped at the limit, when the open is already under
//!   it). Signals of one close are taken in the list's order.
//! - **Stop**: under the pullback's low (the last three sessions') or k daily
//!   ATRs under the entry. Its day is walked open, low, high, close: an open at
//!   or under the stop sells at the open (`gapOpen`), a low through it at the
//!   stop (`stop`), both less slippage; the entry day too, after the entry.
//! - **Exits at a close** (a close above its N-day average: `maExit`; held M
//!   sessions: `timeExit`) sell at the next session's open, less slippage:
//!   nobody can sell at a close they only know once it is printed.
//! - **Size and limits**: the rulebook's 0.5% risk, at most 50% of capital a
//!   trade; all positions' value at most the capital (CNC) or the MTF limit;
//!   open risk 2%; no new entries once the day's net realised loss and the open
//!   stops' worst case reach the daily limit; at most the day's trade limit.
//! - **Costs**: the journal's delivery charges (STT both sides, DP on the
//!   sale) on every fill; MTF interest a calendar night on the financed part.

use std::sync::Arc;

use tradoor_core::time::MINUTE;
use tradoor_engine::Settings;
use tradoor_engine::charges::OrderFill;
use tradoor_engine::price::{ceil_tick, floor_tick};

use crate::config::{DipEntry, DipStop, DipTrigger, Model, RunConfig, Stress, Variant};
use crate::data::{Day, DayBar, day_str, session_open_ms};
use crate::lists::Facts;
use crate::sim::{Counters, EntryMeta, EquityPoint, Leg, TradeRecord};

/// A stock on the book's list for the next session, with what was known at the close.
#[derive(Clone, Debug)]
pub struct DipCandidate<'a> {
    pub stock: u32,
    pub symbol: Arc<str>,
    pub sector: Option<Arc<str>>,
    /// Its place on the list (1 = the screen's best).
    pub rank: u32,
    pub facts: &'a Facts,
    pub meta: EntryMeta,
}

struct SwingPos {
    stock: u32,
    symbol: Arc<str>,
    sector: Option<Arc<str>>,
    entry: f64,
    qty: u32,
    stop: f64,
    initial_stop: f64,
    entry_ts: i64,
    held: u32,
    fills: Vec<OrderFill>,
    sells: Vec<Leg>,
    interest: f64,
    /// Rupees given up to slippage so far.
    slip_rs: f64,
    interest_day: Day,
    high: f64,
    low: f64,
    meta: EntryMeta,
    stop_basis: &'static str,
    /// Out at the next open, and why.
    exit_next: Option<&'static str>,
    last_close: f64,
}

/// One dip book over the whole run.
pub struct SwingSim {
    pub variant: Variant,
    cfg: Arc<RunConfig>,
    s: Settings,
    model: Model,
    open: Vec<SwingPos>,
    pub trades: Vec<TradeRecord>,
    pub equity: Vec<EquityPoint>,
    pub counters: Counters,
    realised_net: f64,
    seq: u64,
    /// The slippage multiple (the dip's days are already walked low first: the stop before anything better).
    stress: Stress,
}

/// Whether a stock's facts at a close make a dip for `model`.
pub fn is_dip(model: &Model, f: &Facts) -> bool {
    let Model::Dip { trigger, .. } = model else { return false };
    let pulled = match *trigger {
        DipTrigger::Rsi2 { below } => f.rsi2.is_some_and(|r| r < below),
        DipTrigger::DownDays { n } => f.down_days >= n,
    };
    pulled && f.sma50.is_some_and(|a| f.close > a)
}

impl SwingSim {
    pub fn new(variant: Variant, cfg: Arc<RunConfig>, model: Model) -> Self {
        let stress = cfg.stress;
        Self { variant, s: cfg.settings.clone(), cfg, model, open: Vec::new(), trades: Vec::new(), equity: Vec::new(), counters: Counters::default(), realised_net: 0.0, seq: 0, stress }
    }

    /// A column's own stress test, on top of the run's (the stricter of the two).
    pub fn with_stress(mut self, stress: Stress) -> Self {
        self.stress = self.cfg.stress.stricter(stress);
        self
    }

    fn slip(&self) -> f64 {
        self.cfg.slippage_pct / 100.0 * self.stress.slippage_mult
    }

    fn mtf(&self) -> bool {
        matches!(self.model, Model::Dip { mtf: true, .. })
    }

    /// The stocks held now (their daily bars are needed tomorrow).
    pub fn held_stocks(&self) -> Vec<u32> {
        self.open.iter().map(|p| p.stock).collect()
    }

    /// Sells position `i` at `at` less slippage.
    fn sell(&mut self, i: usize, at: f64, ts: i64, reason: &'static str) {
        let price = at * (1.0 - self.slip());
        let mut p = self.open.remove(i);
        p.slip_rs += (at - price) * p.qty as f64;
        p.fills.push(OrderFill { buy: false, qty: p.qty as f64, price, day: day_str(crate::data::day_of_ms(ts)) });
        p.sells.push(Leg { ts, qty: p.qty, price, kind: "exit".into() });
        p.low = p.low.min(price);
        p.high = p.high.max(price);
        let charges = self.cfg.charges.estimate(&p.fills, true).total;
        let gross = (price - p.entry) * p.qty as f64;
        let net = gross - charges - p.interest;
        let risk = (p.entry - p.initial_stop) * p.qty as f64;
        let r = |x: f64| if risk > 0.0 { x / risk } else { 0.0 };
        let rps = p.entry - p.initial_stop;
        let t = TradeRecord {
            id: p.symbol.to_string(),
            symbol: p.symbol.to_string(),
            sector: p.sector.as_deref().map(str::to_string),
            day: day_str(crate::data::day_of_ms(p.entry_ts)),
            entry_ts: p.entry_ts,
            entry_price: p.entry,
            qty: p.qty,
            initial_stop: p.initial_stop,
            stop_basis: p.stop_basis.into(),
            risk_rs: risk,
            exit_ts: ts,
            exit_day: day_str(crate::data::day_of_ms(ts)),
            exit_price: price,
            exit_reason: reason.into(),
            partial: false,
            carried: false,
            hold_min: (ts - p.entry_ts) as f64 / MINUTE as f64,
            gross,
            charges,
            interest: p.interest,
            slippage: (p.slip_rs * 100.0).round() / 100.0,
            net,
            r: r(net),
            r_gross: r(gross),
            mae_r: if rps > 0.0 { (p.low - p.entry) / rps } else { 0.0 },
            mfe_r: if rps > 0.0 { (p.high - p.entry) / rps } else { 0.0 },
            legs: p.sells,
            meta: p.meta,
        };
        self.realised_net += t.net;
        self.trades.push(TradeRecord { id: format!("{}-{}", self.variant.id, self.trades.len() + 1), ..t });
    }

    /// One session. `bar_of(stock)`: the session's daily bar and the closes up
    /// to it (for the exit average), for held stocks; `cands`: the list's dips
    /// signalled at the previous close, best first.
    pub fn run_day(&mut self, day: Day, bar_of: &dyn Fn(u32) -> Option<(DayBar, Vec<f64>)>, cands: &[DipCandidate<'_>]) {
        let Model::Dip { entry, stop, exit_ma, max_days, .. } = self.model else { return };
        self.counters.days += 1;
        if !cands.is_empty() {
            self.counters.days_with_candidates += 1;
        }
        let open_ts = session_open_ms(day);
        let slip = self.slip();
        let mut realised_today = 0.0;
        // Mornings: interest, exits decided at yesterday's close, gaps and stops.
        let mut i = 0;
        while i < self.open.len() {
            let Some((bar, _)) = bar_of(self.open[i].stock) else {
                i += 1;
                continue;
            };
            if self.mtf() {
                let nights = (day - self.open[i].interest_day).max(0);
                let financed = self.open[i].qty as f64 * self.open[i].entry * (1.0 - 1.0 / self.cfg.mtf_leverage.max(1.0));
                let charge = financed * self.cfg.mtf_interest_pa / 100.0 / 365.0 * nights as f64;
                self.open[i].interest += charge;
                self.open[i].interest_day = day;
                realised_today -= charge;
            }
            let before = self.realised_net;
            if let Some(why) = self.open[i].exit_next {
                self.sell(i, bar.open, open_ts, why);
            } else if bar.open <= self.open[i].stop {
                self.sell(i, bar.open, open_ts, "gapOpen");
            } else if bar.low <= self.open[i].stop {
                let st = self.open[i].stop;
                self.sell(i, st, open_ts + 2 * 60 * MINUTE, "stop");
            } else {
                let p = &mut self.open[i];
                p.high = p.high.max(bar.high);
                p.low = p.low.min(bar.low);
                i += 1;
                continue;
            }
            realised_today += self.realised_net - before;
        }
        // Entries, best of the list first.
        let tick = self.cfg.tick;
        let mut entries = 0u32;
        let cap_value = if self.mtf() { self.s.capital * self.cfg.mtf_leverage.min(self.s.mtf_max_capital_x.max(1.0)) } else { self.s.capital };
        for c in cands {
            self.counters.signals += 1;
            if self.open.iter().any(|p| p.stock == c.stock) {
                continue;
            }
            let Some(next) = c.facts.next else { continue };
            let (px, ts) = match entry {
                DipEntry::Open => (next.open * (1.0 + slip), open_ts),
                DipEntry::LimitBelow { pct } => {
                    let limit = floor_tick(c.facts.close * (1.0 - pct / 100.0), tick);
                    if next.open <= limit {
                        ((next.open * (1.0 + slip)).min(limit), open_ts)
                    } else if next.low <= limit {
                        (limit, open_ts + 60 * MINUTE)
                    } else {
                        self.counters.unfilled += 1;
                        continue;
                    }
                }
            };
            let (st, basis) = match stop {
                DipStop::PullbackLow => (floor_tick(c.facts.low3 - tick, tick), "pullbackLow"),
                DipStop::Atr { mult } => match c.facts.atr {
                    Some(a) => (floor_tick(px - mult * a, tick), "atrMult"),
                    None => continue,
                },
            };
            let rps = px - st;
            if !(st > 0.0 && rps > 0.0) {
                *self.counters.blocked.entry("badStop".into()).or_default() += 1;
                continue;
            }
            if entries >= self.cfg.max_trades_per_day {
                self.counters.max_trades += 1;
                continue;
            }
            let open_risk: f64 = self.open.iter().map(|p| ((p.entry - p.stop) * p.qty as f64).max(0.0)).sum();
            let value: f64 = self.open.iter().map(|p| p.qty as f64 * p.last_close).sum();
            let by_risk = (self.s.capital * self.s.risk_pct / 100.0 / rps).floor();
            let by_notional = (self.s.capital * self.s.max_notional_pct / 100.0 / px).floor();
            let by_cash = ((cap_value - value).max(0.0) / px).floor();
            let qty = by_risk.min(by_notional).min(by_cash);
            if qty < 1.0 {
                *self.counters.blocked.entry("zeroQty".into()).or_default() += 1;
                continue;
            }
            let qty = qty as u32;
            let risk = qty as f64 * rps;
            if open_risk + risk > self.s.capital * self.s.open_risk_pct / 100.0 + 1e-6 {
                *self.counters.blocked.entry("openRisk".into()).or_default() += 1;
                continue;
            }
            if (-realised_today).max(0.0) + open_risk + risk > self.s.capital * self.s.daily_loss_pct / 100.0 + 1e-6 {
                *self.counters.blocked.entry("dailyLoss".into()).or_default() += 1;
                continue;
            }
            entries += 1;
            self.counters.entries += 1;
            self.seq += 1;
            let st = st.min(ceil_tick(px, tick) - tick);
            self.open.push(SwingPos {
                stock: c.stock,
                symbol: c.symbol.clone(),
                sector: c.sector.clone(),
                entry: px,
                qty,
                stop: st,
                initial_stop: st,
                entry_ts: ts,
                held: 0,
                fills: vec![OrderFill { buy: true, qty: qty as f64, price: px, day: day_str(day) }],
                sells: Vec::new(),
                interest: 0.0,
                slip_rs: (px - next.open).max(0.0) * qty as f64,
                interest_day: day,
                high: px,
                low: px,
                meta: EntryMeta { rank: Some(c.rank), entry_no: 1, ..c.meta.clone() },
                stop_basis: basis,
                exit_next: None,
                last_close: next.close,
            });
            // The entry day's own path after the entry: its low before its high.
            let k = self.open.len() - 1;
            let before = self.realised_net;
            if next.low <= st {
                self.sell(k, st, ts + 2 * 60 * MINUTE, "stop");
            } else {
                let p = &mut self.open[k];
                p.high = p.high.max(next.high);
                p.low = p.low.min(next.low);
            }
            realised_today += self.realised_net - before;
        }
        // The close: what to sell at the next open.
        for p in &mut self.open {
            let Some((bar, closes)) = bar_of(p.stock) else { continue };
            p.held += 1;
            p.last_close = bar.close;
            let n = exit_ma as usize;
            let ma = (closes.len() >= n).then(|| closes[closes.len() - n..].iter().sum::<f64>() / n as f64);
            if ma.is_some_and(|a| bar.close > a) {
                p.exit_next = Some("maExit");
            } else if p.held >= max_days {
                p.exit_next = Some("timeExit");
            }
        }
        let open_value: f64 = self.open.iter().map(|p| (p.last_close - p.entry) * p.qty as f64 - p.interest).sum();
        self.equity.push(EquityPoint { day, equity: self.s.capital + self.realised_net + open_value, open: self.open.len() as u32, entries });
    }

    /// At the run's end: what is still held goes at its last close.
    pub fn finish(&mut self, last_day: Day) {
        let ts = session_open_ms(last_day) + 6 * 60 * MINUTE;
        while !self.open.is_empty() {
            let px = self.open[0].last_close;
            self.sell(0, px, ts, "endOfData");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DIP_DEFAULT;
    use crate::data::parse_day;

    fn d(i: i64) -> Day {
        parse_day("2024-06-03").unwrap() + i
    }

    fn bar(day: Day, o: f64, h: f64, l: f64, c: f64) -> DayBar {
        DayBar { day, open: o, high: h, low: l, close: c, volume: 1e6 }
    }

    fn book(model: Model) -> SwingSim {
        let cfg = RunConfig { slippage_pct: 0.0, max_trades_per_day: 10, ..RunConfig::default() };
        SwingSim::new(Variant { id: "x".into(), label: "x".into(), filters: vec![] }, Arc::new(cfg), model)
    }

    fn facts(close: f64, next: DayBar) -> Facts {
        Facts { close, high: close + 1.0, atr: Some(4.0), rsi2: Some(5.0), sma50: Some(90.0), down_days: 3, low3: 97.0, next: Some(next), ..Facts::default() }
    }

    fn cand(f: &Facts) -> DipCandidate<'_> {
        DipCandidate { stock: 1, symbol: Arc::from("A_NS"), sector: None, rank: 1, facts: f, meta: EntryMeta::default() }
    }

    #[test]
    fn a_dip_is_a_pullback_above_the_50_day() {
        let f = facts(100.0, bar(d(1), 100.0, 101.0, 99.0, 100.0));
        assert!(is_dip(&DIP_DEFAULT, &f));
        assert!(!is_dip(&DIP_DEFAULT, &Facts { rsi2: Some(30.0), ..f }));
        assert!(!is_dip(&DIP_DEFAULT, &Facts { sma50: Some(120.0), ..f }));
        let three = Model::Dip { trigger: DipTrigger::DownDays { n: 3 }, entry: DipEntry::Open, stop: DipStop::Atr { mult: 2.0 }, exit_ma: 5, max_days: 10, mtf: false };
        assert!(is_dip(&three, &Facts { rsi2: None, ..f }));
        assert!(!is_dip(&three, &Facts { down_days: 2, ..f }));
    }

    #[test]
    fn bought_at_the_open_sold_at_the_open_after_a_close_over_the_5_day() {
        let mut b = book(DIP_DEFAULT);
        let next = bar(d(1), 100.0, 103.0, 99.0, 101.0);
        let f = facts(99.0, next);
        // Day 1: in at 100, stop 100 − 2×4 = 92; the close 101 over its 5-day average (98.6): out tomorrow.
        b.run_day(d(1), &|_| Some((next, vec![97.0, 98.0, 98.0, 99.0, 101.0])), &[cand(&f)]);
        assert_eq!(b.open.len(), 1);
        assert_eq!((b.open[0].entry, b.open[0].stop, b.open[0].exit_next), (100.0, 92.0, Some("maExit")));
        // Size: 0.5% of ₹10L = ₹5,000 over ₹8 of risk = 625 shares, under the 50% notional cap.
        assert_eq!(b.open[0].qty, 625);
        b.run_day(d(2), &|_| Some((bar(d(2), 102.0, 104.0, 101.0, 103.0), vec![])), &[]);
        let t = &b.trades[0];
        assert_eq!((t.exit_reason.as_str(), t.exit_price, t.qty), ("maExit", 102.0, 625));
        assert!((t.gross - 1250.0).abs() < 1e-9);
        // Delivery charges: STT on both sides at least.
        assert!(t.charges > (100.0 + 102.0) * 625.0 * 0.001 * 0.99, "{}", t.charges);
        assert!((t.r - t.net / 5000.0).abs() < 1e-9);
    }

    #[test]
    fn the_low_comes_before_the_high_and_a_gap_sells_at_the_open() {
        // Entry day: open 100, low 91 under the 92 stop: out at the stop the same day, whatever the high did.
        let mut b = book(DIP_DEFAULT);
        let next = bar(d(1), 100.0, 110.0, 91.0, 108.0);
        let f = facts(99.0, next);
        b.run_day(d(1), &|_| Some((next, vec![108.0])), &[cand(&f)]);
        assert_eq!(b.trades.len(), 1);
        assert_eq!((b.trades[0].exit_reason.as_str(), b.trades[0].exit_price), ("stop", 92.0));
        // Held, then the next open gaps under the stop: sold at that open.
        let mut b = book(DIP_DEFAULT);
        let next = bar(d(1), 100.0, 101.0, 99.0, 99.5);
        let f = facts(99.0, next);
        b.run_day(d(1), &|_| Some((next, vec![100.0; 5])), &[cand(&f)]);
        assert!(b.open[0].exit_next.is_none(), "99.5 is under its 5-day average");
        b.run_day(d(2), &|_| Some((bar(d(2), 90.0, 95.0, 88.0, 94.0), vec![])), &[]);
        assert_eq!((b.trades[0].exit_reason.as_str(), b.trades[0].exit_price), ("gapOpen", 90.0));
        assert!(b.trades[0].r < -1.0);
    }

    #[test]
    fn a_limit_under_the_close_and_a_time_stop() {
        let m = Model::Dip { trigger: DipTrigger::Rsi2 { below: 10.0 }, entry: DipEntry::LimitBelow { pct: 2.0 }, stop: DipStop::Atr { mult: 2.0 }, exit_ma: 5, max_days: 2, mtf: false };
        // Limit 98 (2% under 100): the day's low 97.5 reaches it.
        let mut b = book(m);
        let next = bar(d(1), 99.5, 100.0, 97.5, 99.0);
        let f = facts(100.0, next);
        b.run_day(d(1), &|_| Some((next, vec![100.0; 5])), &[cand(&f)]);
        assert_eq!(b.open[0].entry, 98.0);
        b.run_day(d(2), &|_| Some((bar(d(2), 99.0, 99.5, 98.5, 99.0), vec![100.0; 5])), &[]);
        assert_eq!(b.open[0].exit_next, Some("timeExit"), "two sessions held");
        b.run_day(d(3), &|_| Some((bar(d(3), 99.2, 99.5, 98.5, 99.0), vec![])), &[]);
        assert_eq!((b.trades[0].exit_reason.as_str(), b.trades[0].exit_price), ("timeExit", 99.2));
        // Not reached: no trade.
        let mut b = book(m);
        let next = bar(d(1), 99.5, 100.0, 98.5, 99.0);
        let f = facts(100.0, next);
        b.run_day(d(1), &|_| Some((next, vec![])), &[cand(&f)]);
        assert_eq!((b.open.len(), b.counters.unfilled), (0, 1));
    }

    #[test]
    fn cash_and_open_risk_cap_the_book() {
        // Five dips a day, each risking 0.5% (625 shares at 100, ₹62,500): the 2% open risk lets four in.
        let mut b = book(DIP_DEFAULT);
        let next = bar(d(1), 100.0, 101.0, 99.0, 99.5);
        let fs: Vec<Facts> = (0..5).map(|_| facts(99.0, next)).collect();
        let cs: Vec<DipCandidate<'_>> = fs.iter().enumerate().map(|(k, f)| DipCandidate { stock: k as u32, symbol: Arc::from(format!("S{k}_NS").as_str()), rank: k as u32 + 1, ..cand(f) }).collect();
        b.run_day(d(1), &|_| Some((next, vec![100.0; 5])), &cs);
        assert_eq!(b.open.iter().map(|p| p.stock).collect::<Vec<_>>(), [0, 1, 2, 3], "best ranked first");
        assert_eq!(b.counters.blocked.get("openRisk"), Some(&1));
        // Dear shares and a tight stop: each trade is capped at half the capital, so cash takes two.
        let mut b = book(DIP_DEFAULT);
        let next = bar(d(1), 1000.0, 1001.0, 999.0, 1000.5);
        let fs: Vec<Facts> = (0..5).map(|_| Facts { atr: Some(2.0), ..facts(999.0, next) }).collect();
        let cs: Vec<DipCandidate<'_>> = fs.iter().enumerate().map(|(k, f)| DipCandidate { stock: k as u32, symbol: Arc::from(format!("S{k}_NS").as_str()), rank: k as u32 + 1, ..cand(f) }).collect();
        b.run_day(d(1), &|_| Some((next, vec![1000.0; 5])), &cs);
        assert_eq!(b.open.len(), 2);
        assert_eq!(b.open[0].qty, 500);
        assert_eq!(b.counters.blocked.get("zeroQty"), Some(&3));
    }
}
