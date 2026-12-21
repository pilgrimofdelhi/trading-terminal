//! An honest out-of-sample test of the HAR forecast against the two a trader
//! would otherwise use: ATR(14) and the 20-day standard deviation.
//!
//! - **The test.** The last [`Config::test_days`] sessions of the calendar are
//!   forecast one day ahead. The HAR is refitted every [`Config::refit_every`]
//!   sessions (weekly) on the [`Config::window`] days before the refit, each
//!   stock shrunk toward the pool fitted over the same days: nothing from the
//!   refit day on is seen.
//! - **The others.** ATR(14) (Wilder's) as a share of the close, squared, and
//!   the mean of the last 20 squared close-to-close log returns. ATR is a
//!   range, not a σ, so it is scaled by the constant that serves it best
//!   (`mean(v / f)`, QLIKE's own optimum), worked out on the training days
//!   before the test: so is the 20-day σ in a second row, the first left as a
//!   trader reads it.
//! - **The losses**, on the next day's variance (the same measure the HAR
//!   fits: 5-minute realised plus overnight, the scaled range where there are
//!   no 5-minute bars): QLIKE, `v/f − ln(v/f) − 1`, which is robust to a noisy
//!   measure of the truth (Patton 2011) and punishes a forecast too low more
//!   than one too high, as a stop placed too tight is punished; and MSE on
//!   the variance in %² (dominated by the wildest days).
//! - **Significance**: a Diebold–Mariano t-statistic on the daily
//!   cross-sectional mean loss difference, Newey–West with 5 lags; positive
//!   means the HAR's loss is lower.

use serde::{Deserialize, Serialize};

use crate::estimate::DayObs;
use crate::har::{KAPPA, Model, Sums, WINDOW, model, pooled};
use crate::outlook::Prepared;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    /// Sessions at the end of the calendar forecast out of sample.
    pub test_days: usize,
    /// Days a stock needs before the test to be in it.
    pub min_train: usize,
    pub window: usize,
    pub refit_every: usize,
    pub kappa: f64,
    /// Score against the next day's squared close-to-close return instead of
    /// the HAR's own measure: a noisier truth, but one no forecast is built
    /// on, so the HAR gets no home advantage (days that closed unchanged are
    /// left out: QLIKE needs a variance above 0).
    #[serde(default)]
    pub close_to_close: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            test_days: 250,
            min_train: 250,
            window: WINDOW,
            refit_every: 5,
            kappa: KAPPA,
            close_to_close: false,
        }
    }
}

/// One forecast's scores.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Score {
    pub name: String,
    /// Mean QLIKE and MSE (variance in %², squared) over every stock-day.
    pub qlike: f64,
    pub mse: f64,
    /// The share of stocks whose mean QLIKE the HAR beats (none for the HAR's own row).
    pub har_beats: Option<f64>,
    /// Diebold–Mariano t on QLIKE, this against the HAR: positive when the HAR's loss is lower.
    pub dm_t: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Validation {
    pub config: Config,
    /// The first and last day forecast.
    pub from: i64,
    pub to: i64,
    pub stocks: usize,
    pub stock_days: usize,
    /// The share of the forecast days whose truth came from 5-minute bars (else the daily range).
    pub measured: f64,
    /// The constants ATR and the 20-day σ were scaled by.
    pub atr_scale: f64,
    pub sd_scale: f64,
    /// HAR first, then ATR(14) scaled, 20-day σ, 20-day σ scaled.
    pub scores: Vec<Score>,
    /// The HAR has the lowest mean QLIKE of them all.
    pub har_wins: bool,
}

const MODELS: usize = 4;
const NAMES: [&str; MODELS] = [
    "HAR (this forecast)",
    "ATR(14), scaled",
    "20-day σ",
    "20-day σ, scaled",
];

pub fn qlike(v: f64, f: f64) -> f64 {
    let r = v / f;
    r - r.ln() - 1.0
}

/// A stock's days with what the benchmarks read on each.
struct Stock {
    p: Prepared,
    /// (ATR14 / close)² on each day, where 14 true ranges are known.
    atr: Vec<Option<f64>>,
    /// The mean of the last 20 squared close-to-close log returns on each day.
    sd: Vec<Option<f64>>,
}

fn stock(obs: &[DayObs]) -> Stock {
    let p = Prepared::new(obs);
    // ATR and returns over the daily bars, then read on the prepared days.
    let mut atr_by_day = std::collections::HashMap::new();
    let mut sd_by_day = std::collections::HashMap::new();
    let (mut atr, mut trs, mut r2): (Option<f64>, Vec<f64>, Vec<f64>) =
        (None, Vec::new(), Vec::new());
    for w in obs.windows(2) {
        let (prev, o) = (&w[0], &w[1]);
        let tr = (o.high - o.low)
            .max((o.high - prev.close).abs())
            .max((o.low - prev.close).abs());
        trs.push(tr);
        atr = match atr {
            Some(a) => Some((a * 13.0 + tr) / 14.0),
            None if trs.len() == 14 => Some(trs.iter().sum::<f64>() / 14.0),
            None => None,
        };
        if let Some(a) = atr.filter(|_| o.close > 0.0) {
            atr_by_day.insert(o.day, (a / o.close).powi(2));
        }
        if prev.close > 0.0 && o.close > 0.0 {
            r2.push((o.close / prev.close).ln().powi(2));
            if r2.len() >= 20 {
                sd_by_day.insert(o.day, r2[r2.len() - 20..].iter().sum::<f64>() / 20.0);
            }
        }
    }
    let atr = p
        .day
        .iter()
        .map(|d| atr_by_day.get(d).copied().filter(|v| *v > 0.0))
        .collect();
    let sd = p
        .day
        .iter()
        .map(|d| sd_by_day.get(d).copied().filter(|v| *v > 0.0))
        .collect();
    Stock { p, atr, sd }
}

/// Newey–West t of a series' mean, `lags` lags.
fn nw_t(d: &[f64], lags: usize) -> Option<f64> {
    let n = d.len();
    if n < 20 {
        return None;
    }
    let m = d.iter().sum::<f64>() / n as f64;
    let gamma = |k: usize| (k..n).map(|i| (d[i] - m) * (d[i - k] - m)).sum::<f64>() / n as f64;
    let mut var = gamma(0);
    for k in 1..=lags.min(n - 1) {
        var += 2.0 * (1.0 - k as f64 / (lags + 1) as f64) * gamma(k);
    }
    (var > 0.0).then(|| m / (var / n as f64).sqrt())
}

/// The test over these stocks' days (each oldest first). `None` when no stock
/// has the history it needs.
pub fn validate(stocks: &[Vec<DayObs>], cfg: Config) -> Option<Validation> {
    let stocks: Vec<Stock> = stocks.iter().map(|o| stock(o)).collect();
    let mut calendar: Vec<i64> = stocks
        .iter()
        .flat_map(|s| s.p.day.iter().copied())
        .collect();
    calendar.sort_unstable();
    calendar.dedup();
    let test = &calendar[calendar.len().saturating_sub(cfg.test_days)..];
    let start = *test.first()?;
    let refits: Vec<i64> = test
        .iter()
        .step_by(cfg.refit_every.max(1))
        .copied()
        .collect();
    let in_test: Vec<usize> = (0..stocks.len())
        .filter(|&i| {
            stocks[i].p.day.partition_point(|&d| d < start) >= cfg.min_train
                && stocks[i].p.day.last().is_some_and(|&d| d >= start)
        })
        .collect();
    if in_test.is_empty() {
        return None;
    }

    // The benchmarks' scales, from the training days alone.
    let (mut atr_ratio, mut sd_ratio) = ((0.0, 0usize), (0.0, 0usize));
    for &i in &in_test {
        let s = &stocks[i];
        for t in 0..s.p.day.len().saturating_sub(1) {
            if s.p.day[t + 1] >= start {
                break;
            }
            let v = if cfg.close_to_close {
                (s.p.close[t + 1] / s.p.prev_close[t + 1]).ln().powi(2)
            } else {
                s.p.var[t + 1]
            };
            if v < 1e-10 {
                continue;
            }
            if let Some(a) = s.atr[t] {
                atr_ratio.0 += v / a;
                atr_ratio.1 += 1;
            }
            if let Some(q) = s.sd[t] {
                sd_ratio.0 += v / q;
                sd_ratio.1 += 1;
            }
        }
    }
    let atr_scale = if atr_ratio.1 > 0 {
        atr_ratio.0 / atr_ratio.1 as f64
    } else {
        1.0
    };
    let sd_scale = if sd_ratio.1 > 0 {
        sd_ratio.0 / sd_ratio.1 as f64
    } else {
        1.0
    };

    // The fits at each refit: every stock's own, shrunk toward the pool of that day.
    let fits: Vec<Vec<Option<Model>>> = refits
        .iter()
        .map(|&r| {
            let sums: Vec<(Sums, Sums)> = in_test
                .iter()
                .map(|&i| {
                    let p = &stocks[i].p;
                    let end = p.day.partition_point(|&d| d < r);
                    (
                        Sums::of(&p.var, 1, end, cfg.window),
                        Sums::of(&p.var, 5, end, cfg.window),
                    )
                })
                .collect();
            match pooled(&sums) {
                Some(pool) => sums.iter().map(|s| model(s, &pool, cfg.kappa)).collect(),
                None => vec![None; in_test.len()],
            }
        })
        .collect();

    // Losses: per stock (for the share it beats) and per day across stocks (for the t).
    let mut per_stock: Vec<[(f64, f64, usize); MODELS]> =
        vec![[(0.0, 0.0, 0); MODELS]; in_test.len()];
    let mut per_day: std::collections::BTreeMap<i64, ([f64; MODELS], usize)> =
        std::collections::BTreeMap::new();
    let (mut stock_days, mut measured) = (0usize, 0usize);
    for (k, &i) in in_test.iter().enumerate() {
        let s = &stocks[i];
        let first = s.p.day.partition_point(|&d| d < start).max(1);
        for j in first..s.p.day.len() {
            let day = s.p.day[j];
            let r = refits.partition_point(|&d| d <= day);
            let Some(m) = r.checked_sub(1).and_then(|r| fits[r][k].as_ref()) else {
                continue;
            };
            let t = j - 1;
            let (Some(har), Some(atr), Some(sd)) = (m.one.forecast(&s.p.var, t), s.atr[t], s.sd[t])
            else {
                continue;
            };
            let f = [har, atr * atr_scale, sd, sd * sd_scale];
            let v = if cfg.close_to_close {
                (s.p.close[j] / s.p.prev_close[j]).ln().powi(2)
            } else {
                s.p.var[j]
            };
            if !(v >= 1e-10) {
                continue;
            }
            stock_days += 1;
            measured += usize::from(s.p.measured[j]);
            let e = per_day.entry(day).or_insert(([0.0; MODELS], 0));
            e.1 += 1;
            for (mi, f) in f.iter().enumerate() {
                let q = qlike(v, *f);
                let sq = ((v - f) * 1e4).powi(2);
                per_stock[k][mi].0 += q;
                per_stock[k][mi].1 += sq;
                per_stock[k][mi].2 += 1;
                e.0[mi] += q;
            }
        }
    }
    if stock_days == 0 {
        return None;
    }
    let total = |mi: usize, which: usize| {
        per_stock
            .iter()
            .map(|s| if which == 0 { s[mi].0 } else { s[mi].1 })
            .sum::<f64>()
            / stock_days as f64
    };
    let counted: Vec<&[(f64, f64, usize); MODELS]> =
        per_stock.iter().filter(|s| s[0].2 > 0).collect();
    let scores: Vec<Score> = (0..MODELS)
        .map(|mi| {
            let (har_beats, dm_t) = if mi == 0 {
                (None, None)
            } else {
                let beats = counted
                    .iter()
                    .filter(|s| s[0].0 / (s[0].2 as f64) < s[mi].0 / (s[mi].2 as f64))
                    .count() as f64
                    / counted.len().max(1) as f64;
                let d: Vec<f64> = per_day
                    .values()
                    .map(|(l, n)| (l[mi] - l[0]) / *n as f64)
                    .collect();
                (Some(beats), nw_t(&d, 5))
            };
            Score {
                name: NAMES[mi].to_string(),
                qlike: total(mi, 0),
                mse: total(mi, 1),
                har_beats,
                dm_t,
            }
        })
        .collect();
    let har_wins = scores[1..].iter().all(|s| s.qlike > scores[0].qlike);
    Some(Validation {
        config: cfg,
        from: start,
        to: *test.last()?,
        stocks: counted.len(),
        stock_days,
        measured: measured as f64 / stock_days as f64,
        atr_scale,
        sd_scale,
        scores,
        har_wins,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::har::tests::{Rng, simulate};

    /// Daily bars whose true daily variance follows `v` (a log-HAR path), with 5-minute RV measured with noise.
    fn bars_of(v: &[f64], seed: u64) -> Vec<DayObs> {
        let mut rng = Rng(seed);
        let mut close: f64 = 500.0;
        let mut out = vec![DayObs {
            day: 0,
            open: close,
            high: close,
            low: close,
            close,
            rv: None,
        }];
        for (d, &var) in v.iter().enumerate() {
            let sigma = var.sqrt();
            // A tenth of the variance overnight, the rest in the session.
            let open = close * (0.1f64.sqrt() * sigma * rng.normal()).exp();
            let session = 0.9f64.sqrt() * sigma;
            let c = open * (session * rng.normal()).exp();
            let wiggle = (session * 0.5 * rng.normal().abs()).exp();
            let rv = 0.9 * var * (0.3 * rng.normal()).exp() / (0.045f64).exp();
            out.push(DayObs {
                day: d as i64 + 1,
                open,
                high: open.max(c) * wiggle,
                low: open.min(c) / wiggle,
                close: c,
                rv: Some(rv),
            });
            close = c;
        }
        out
    }

    #[test]
    fn qlike_is_least_at_the_truth() {
        assert_eq!(qlike(2.0, 2.0), 0.0);
        assert!(
            qlike(2.0, 1.0) > qlike(2.0, 4.0),
            "a forecast too low costs more than one as far too high"
        );
        assert!(qlike(2.0, 1.9) > 0.0);
    }

    #[test]
    fn newey_west_t_of_a_clear_mean_is_large() {
        let mut rng = Rng(11);
        let d: Vec<f64> = (0..500).map(|_| 0.5 + rng.normal()).collect();
        assert!(nw_t(&d, 5).unwrap() > 6.0);
        let z: Vec<f64> = (0..500).map(|_| rng.normal()).collect();
        assert!(nw_t(&z, 5).unwrap().abs() < 3.5);
    }

    #[test]
    fn on_a_har_world_the_har_beats_atr_and_the_20_day_sigma_out_of_sample() {
        let beta = [-0.42, 0.35, 0.35, 0.25];
        let stocks: Vec<Vec<DayObs>> = (0..12)
            .map(|s| bars_of(&simulate(beta, 0.45, 800, 100 + s), 900 + s))
            .collect();
        let v = validate(&stocks, Config::default()).unwrap();
        assert_eq!(v.stocks, 12);
        assert!(v.stock_days > 2500);
        assert!(v.measured > 0.99);
        assert!(v.har_wins, "{:#?}", v.scores);
        // Clearly, day after day.
        assert!(
            v.scores[1].dm_t.unwrap() > 2.0 && v.scores[2].dm_t.unwrap() > 2.0,
            "{:#?}",
            v.scores
        );
        assert!(v.scores[1].har_beats.unwrap() > 0.7);
        // Against the squared close-to-close return, a truth no forecast is built on, it still wins.
        let c = validate(
            &stocks,
            Config {
                close_to_close: true,
                ..Config::default()
            },
        )
        .unwrap();
        assert!(c.har_wins, "{:#?}", c.scores);
        println!(
            "synthetic, own measure: {}",
            serde_json::to_string(&v.scores).unwrap()
        );
        println!(
            "synthetic, close to close: {}",
            serde_json::to_string(&c.scores).unwrap()
        );
    }

    #[test]
    fn a_stock_without_the_training_history_is_left_out() {
        let beta = [-0.42, 0.35, 0.35, 0.25];
        let long = bars_of(&simulate(beta, 0.45, 600, 5), 6);
        let short = long[long.len() - 300..].to_vec();
        let v = validate(&[long, short], Config::default()).unwrap();
        assert_eq!(v.stocks, 1);
        assert!(validate(&[], Config::default()).is_none());
    }
}
