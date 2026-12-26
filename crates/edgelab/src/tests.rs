//! The daily lists against the live screens' own output, and the momentum
//! portfolio on the synthetic market.

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;

use tradoor_core::Candle;

use crate::config::{Mode, RunConfig, ShortlistConfig};
use crate::data::Day;
use crate::prepare::Calendar;
use crate::synth::{Spec, SynthMarket, generate};

fn market() -> SynthMarket {
    generate(Spec { stocks: 30, days: 420, intraday_days: 120, ..Spec::default() })
}

#[test]
fn a_list_is_the_live_screens_output_as_of_the_close_before() {
    let m = market();
    let cfg = RunConfig { min_avg_value_cr: 0.0, min_price: 0.0, shortlist: ShortlistConfig { screens: vec!["top-picks".into(), "trend-template".into(), "gainers".into(), "ti65".into(), "inside-day".into()] }, ..RunConfig::default() };
    let cal = Calendar::new(m.nifty.iter().map(|b| b.day).collect());
    let p = cal.days.len() - 40;
    let lists = crate::lists::build(&m, &cfg, &m.stocks, &cal, p, p, false, &AtomicBool::new(false), &|_, _| {}).unwrap();
    // The live screens on the stocks' bars up to that close (the server's own call).
    let bars: Vec<Vec<tradoor_screens::Bar>> = m
        .stocks
        .iter()
        .map(|s| m.daily[&s.symbol].iter().filter(|b| b.day <= cal.days[p]).map(|b| tradoor_screens::Bar { day: b.day, open: b.open, high: b.high, low: b.low, close: b.close, volume: b.volume }).collect())
        .collect();
    let fins: Vec<Option<tradoor_screens::Fundamentals>> = m.stocks.iter().map(|s| m.quarters.get(&s.symbol).and_then(|q| crate::lists::fundamentals_on(q, cal.days[p], cfg.fundamentals_lag_days))).collect();
    let bench: HashMap<i64, f64> = m.nifty.iter().filter(|b| b.day <= cal.days[p]).map(|b| (b.day, b.close)).collect();
    // Each stock's sector's three months against NIFTY, from the day's stocks (as the server does).
    let n3 = {
        let c: Vec<f64> = m.nifty.iter().filter(|b| b.day <= cal.days[p]).map(|b| b.close).collect();
        (c[c.len() - 1] / c[c.len() - 64] - 1.0) * 100.0
    };
    let mut by_sector: HashMap<String, (f64, u32)> = HashMap::new();
    for (k, b) in bars.iter().enumerate() {
        let w = &b[b.len().saturating_sub(tradoor_screens::KEPT)..];
        if w.len() > 63 {
            let e = by_sector.entry(m.stocks[k].sector.clone().unwrap()).or_default();
            e.0 += (w[w.len() - 1].close / w[w.len() - 64].close - 1.0) * 100.0;
            e.1 += 1;
        }
    }
    let listed: Vec<tradoor_screens::Listed<'_>> = m
        .stocks
        .iter()
        .enumerate()
        .map(|(k, s)| tradoor_screens::Listed {
            market: s.symbol.clone(),
            ticker: s.ticker.clone(),
            name: None,
            bars: &bars[k][bars[k].len().saturating_sub(tradoor_screens::KEPT)..],
            delivery: &[],
            fin: fins[k].as_ref(),
            group: by_sector.get(s.sector.as_deref().unwrap()).map(|(a, n)| a / *n as f64 - n3),
            sector: None,
        })
        .collect();
    let live = tradoor_screens::run(&listed, Some(&bench));
    let mut checked = 0;
    for (k, id) in cfg.shortlist.screens.iter().enumerate() {
        let want: Vec<String> = live.iter().find(|s| s.id == id).unwrap().hits.iter().map(|h| h.market.clone()).collect();
        let got: Vec<String> = lists.by_day[p].as_ref().unwrap()[k].iter().map(|s| m.stocks[*s as usize].symbol.clone()).collect();
        if id == "top-picks" {
            assert_eq!(got[..want.len().min(got.len())], want[..], "Top Picks: the live 15 lead the whole list");
        } else {
            assert_eq!(got, want, "{id}: the same names in the same order");
        }
        checked += got.len();
    }
    assert!(checked > 20, "the lists are not all empty: {checked}");
    // Nothing after the close is read: tomorrow's bars changed, the list is the same.
    let mut later = m.clone();
    for bars in later.daily.values_mut() {
        for b in bars.iter_mut().filter(|b| b.day > cal.days[p]) {
            b.close *= 1.5;
            b.high *= 1.5;
            b.volume *= 9.0;
        }
    }
    for b in later.nifty.iter_mut().filter(|b| b.day > cal.days[p]) {
        b.close *= 0.5;
    }
    let again = crate::lists::build(&later, &cfg, &later.stocks, &cal, p, p, false, &AtomicBool::new(false), &|_, _| {}).unwrap();
    assert_eq!(again.by_day[p], lists.by_day[p]);
}

#[test]
fn a_momentum_run_against_nifty() {
    let m = generate(Spec { stocks: 60, days: 700, intraday_days: 0, ..Spec::default() });
    let cfg = RunConfig { mode: Mode::Momentum, momentum: crate::config::MomentumConfig { universe: 40, top_n: 8, ..Default::default() }, ..RunConfig::default() };
    cfg.validate().unwrap();
    let r = crate::run(&m, &cfg, &AtomicBool::new(false), &|_| {}).unwrap();
    let mo = r.momentum.as_ref().unwrap();
    assert_eq!(mo.portfolios.len(), 4, "two scores, with and without the regime filter");
    assert_eq!(mo.benchmarks.len(), 1, "NIFTY 50; no NIFTY 200 kept");
    let n = mo.benchmarks[0].curve.len();
    for p in &mo.portfolios {
        assert_eq!(p.curve.len(), n);
        assert!(p.rebalances >= 15, "{}", p.rebalances);
        assert!(p.metrics.turnover_pct.unwrap() > 0.0 && p.metrics.costs.unwrap() > 0.0);
        assert!(p.avg_names <= 8.0);
        assert!(!p.years.is_empty() && p.years.iter().all(|y| y.bench_pct.is_some()));
    }
    // Before the first rebalance's next open nothing is held: the first point is the capital.
    assert_eq!(mo.portfolios[0].curve[0].1, cfg.settings.capital);
    assert!(r.warnings[0].starts_with("Survivorship"));
    let again = crate::run(&m, &cfg, &AtomicBool::new(false), &|_| {}).unwrap();
    assert_eq!(again, r);
}

/// The synthetic market with some sessions' stock bars taken away, and a NIFTY 200 kept from late in it.
struct Gappy {
    m: SynthMarket,
    gone: std::collections::HashSet<Day>,
    n200_from: Option<Day>,
}

impl crate::data::DataSource for Gappy {
    fn stocks(&self) -> Vec<crate::data::StockInfo> {
        self.m.stocks()
    }
    fn daily(&self, symbol: &str) -> Vec<crate::data::DayBar> {
        self.m.daily(symbol).into_iter().filter(|b| !self.gone.contains(&b.day)).collect()
    }
    fn index_daily(&self) -> Vec<crate::data::DayBar> {
        self.m.index_daily()
    }
    fn intraday(&self, symbol: &str, from: Day, to: Day) -> Vec<Candle> {
        self.m.intraday(symbol, from, to)
    }
    fn index_intraday(&self, from: Day, to: Day) -> Vec<Candle> {
        self.m.index_intraday(from, to)
    }
    fn quarters(&self, symbol: &str) -> Option<Vec<crate::data::Quarter>> {
        self.m.quarters(symbol)
    }
    fn intraday_span(&self, symbol: &str) -> Option<(Day, Day)> {
        self.m.intraday_span(symbol)
    }
    fn benchmark_daily(&self, name: &str) -> Vec<crate::data::DayBar> {
        match (name, self.n200_from) {
            ("NIFTY_200_NSEI", Some(f)) => self.m.index_daily().into_iter().filter(|b| b.day >= f).collect(),
            _ => Vec::new(),
        }
    }
}

#[test]
fn momentum_buys_at_the_next_open_when_the_first_is_missing() {
    use crate::data::DataSource;
    let m = generate(Spec { stocks: 60, days: 700, intraday_days: 0, ..Spec::default() });
    // Every month's first session has no stock bars: each rebalance's own open is missing.
    let cal: Vec<Day> = m.index_daily().iter().map(|b| b.day).collect();
    let month = |d: Day| tradoor_core::time::civil_from_days(d).1;
    let gone: std::collections::HashSet<Day> = cal.windows(2).filter(|w| month(w[0]) != month(w[1])).map(|w| w[1]).collect();
    let late = cal[cal.len() - 100];
    let src = Gappy { m, gone, n200_from: Some(late) };
    let cfg = RunConfig { mode: Mode::Momentum, momentum: crate::config::MomentumConfig { universe: 40, top_n: 8, regime: false, ..Default::default() }, ..RunConfig::default() };
    let r = crate::run(&src, &cfg, &AtomicBool::new(false), &|_| {}).unwrap();
    let mo = r.momentum.as_ref().unwrap();
    for p in &mo.portfolios {
        // Bought a session late, not left in cash for the whole month (or for ever).
        assert!(p.curve.iter().any(|c| (c.1 - cfg.settings.capital).abs() > 1.0), "{} never invested", p.id);
        assert!(p.metrics.costs.unwrap() > 0.0);
    }
    // NIFTY 200 kept only for the last 100 sessions: left out, said so, not drawn flat before.
    assert_eq!(mo.benchmarks.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), ["nifty50"]);
    assert!(r.warnings.iter().any(|w| w.starts_with("NIFTY 200 is kept only from")), "{:?}", r.warnings);
}
