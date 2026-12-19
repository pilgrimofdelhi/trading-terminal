//! What the page shows of a stock's volatility, from its days and its model.

use serde::{Deserialize, Serialize};

use crate::estimate::{DayObs, daily_variances};
use crate::har::{Model, Sums, WINDOW};

/// Sessions in the year the percentile is read against.
pub const YEAR: usize = 252;

/// Where today's forecast sits in the stock's own last year.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// In its quietest quarter.
    Low,
    Normal,
    /// In its busiest quarter.
    High,
}

impl Level {
    pub fn of(percentile: f64) -> Level {
        if percentile < 25.0 {
            Level::Low
        } else if percentile > 75.0 {
            Level::High
        } else {
            Level::Normal
        }
    }
}

/// A stock's volatility outlook after a close, for the next session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outlook {
    /// The last session's day, and its close.
    pub day: i64,
    pub close: f64,
    /// The forecast σ of the next session's close-to-close move, a fraction (0.018 is 1.8%).
    pub sigma1: f64,
    /// Of the next five sessions' move in all (√5 × their mean daily σ).
    pub sigma5: f64,
    /// ±1σ of the next session in rupees: `close × sigma1`.
    pub band: f64,
    /// The last session's close-to-close return, and it as a multiple of the σ forecast for it.
    pub last_return: Option<f64>,
    pub last_move: Option<f64>,
    /// Where `sigma1` sits among the forecasts of the last year, 0 to 100.
    pub percentile: Option<f64>,
    pub level: Level,
    /// The last day's variance came from 5-minute bars (else from the daily range).
    pub measured: bool,
    /// The share of the model's slopes that are the stock's own (the rest the pool's).
    pub own: f64,
    /// Days of history the model read.
    pub days: usize,
}

/// A stock's days ready for fitting and forecasting: the daily variances and the closes beside them.
pub struct Prepared {
    pub day: Vec<i64>,
    pub var: Vec<f64>,
    pub measured: Vec<bool>,
    /// The close of each day, and of the day before it.
    pub close: Vec<f64>,
    pub prev_close: Vec<f64>,
}

impl Prepared {
    pub fn new(obs: &[DayObs]) -> Prepared {
        let vars = daily_variances(obs);
        let mut p = Prepared {
            day: Vec::with_capacity(vars.len()),
            var: Vec::new(),
            measured: Vec::new(),
            close: Vec::new(),
            prev_close: Vec::new(),
        };
        let mut i = 1;
        for d in vars {
            while i < obs.len() && obs[i].day < d.day {
                i += 1;
            }
            if i >= obs.len() || obs[i].day != d.day {
                continue;
            }
            p.day.push(d.day);
            p.var.push(d.var);
            p.measured.push(d.measured);
            p.close.push(obs[i].close);
            p.prev_close.push(obs[i - 1].close);
        }
        p
    }

    /// The sums for the next-day and five-day fits, over the last [`WINDOW`] days.
    pub fn sums(&self) -> (Sums, Sums) {
        let n = self.var.len();
        (
            Sums::of(&self.var, 1, n, WINDOW),
            Sums::of(&self.var, 5, n, WINDOW),
        )
    }

    /// The σ forecast for each day from the one before it, with the close it is
    /// around (the day before's): the last `n` days, plus the next session's
    /// (its day `None`: the caller knows the calendar).
    pub fn bands(&self, model: &Model, n: usize) -> Vec<(Option<i64>, f64, f64)> {
        let len = self.var.len();
        let mut out = Vec::new();
        for j in len.saturating_sub(n).max(1)..len {
            if let Some(f) = model.one.forecast(&self.var, j - 1) {
                out.push((Some(self.day[j]), f.sqrt(), self.prev_close[j]));
            }
        }
        if let Some(f) = len
            .checked_sub(1)
            .and_then(|t| model.one.forecast(&self.var, t))
        {
            out.push((None, f.sqrt(), self.close[len - 1]));
        }
        out
    }

    /// The outlook after the last day.
    pub fn outlook(&self, model: &Model) -> Option<Outlook> {
        let t = self.var.len().checked_sub(1)?;
        let f1 = model.one.forecast(&self.var, t)?;
        let f5 = model.five.forecast(&self.var, t)?;
        let sigma1 = f1.sqrt();
        let close = self.close[t];
        let last_return = (self.prev_close[t] > 0.0).then(|| close / self.prev_close[t] - 1.0);
        let last_move = match (
            t.checked_sub(1)
                .and_then(|s| model.one.forecast(&self.var, s)),
            last_return,
        ) {
            (Some(f), Some(r)) => Some((1.0 + r).ln().abs() / f.sqrt()),
            _ => None,
        };
        // The last year's forecasts, today's among them.
        let past: Vec<f64> = (t.saturating_sub(YEAR - 1)..=t)
            .filter_map(|s| model.one.forecast(&self.var, s))
            .collect();
        let percentile = (past.len() >= 60).then(|| {
            100.0 * past.iter().filter(|&&f| f < f1).count() as f64 / (past.len() - 1).max(1) as f64
        });
        Some(Outlook {
            day: self.day[t],
            close,
            sigma1,
            sigma5: (5.0 * f5).sqrt(),
            band: close * sigma1,
            last_return,
            last_move,
            percentile,
            level: percentile.map_or(Level::Normal, Level::of),
            measured: self.measured[t],
            own: model.own,
            days: self.var.len(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::har::tests::Rng;
    use crate::har::{model, pooled};

    /// A random walk with a daily σ that doubles halfway through, as daily bars with 5-minute RV.
    fn walk(n: usize, seed: u64) -> Vec<DayObs> {
        let mut rng = Rng(seed);
        let mut close: f64 = 1000.0;
        (0..n as i64)
            .map(|d| {
                let sigma = if (d as usize) < n / 2 { 0.01 } else { 0.02 };
                let open = close * (1.0 + 0.2 * sigma * rng.normal());
                let c = open * (1.0 + sigma * rng.normal());
                let (hi, lo) = (
                    open.max(c) * (1.0 + 0.3 * sigma),
                    open.min(c) * (1.0 - 0.3 * sigma),
                );
                close = c;
                DayObs {
                    day: d,
                    open,
                    high: hi,
                    low: lo,
                    close: c,
                    rv: Some(sigma * sigma),
                }
            })
            .collect()
    }

    #[test]
    fn the_outlook_follows_the_regime_and_reads_its_band_in_rupees() {
        let obs = walk(600, 3);
        let p = Prepared::new(&obs);
        let sums = p.sums();
        let pool = pooled(&[sums]).unwrap();
        let m = model(&sums, &pool, 250.0).unwrap();
        let o = p.outlook(&m).unwrap();
        // σ ≈ √(2%² + the overnight 0.4%² ) ≈ 2.04%.
        assert!((o.sigma1 - 0.0204).abs() < 0.002, "sigma1 {}", o.sigma1);
        assert!((o.band - o.close * o.sigma1).abs() < 1e-9);
        assert!(o.sigma5 > o.sigma1 * 2.0 && o.sigma5 < o.sigma1 * 2.5);
        // The year is all in the 2% regime: nothing stands out.
        assert!(o.last_move.unwrap() < 5.0);
        assert!(o.percentile.is_some());
        // The bands: the last 20 days and the next session's.
        let b = p.bands(&m, 20);
        assert_eq!(b.len(), 21);
        assert_eq!(b.last().unwrap().0, None);
        assert_eq!(b.last().unwrap().2, o.close);
    }

    #[test]
    fn levels_read_the_percentile() {
        assert_eq!(Level::of(10.0), Level::Low);
        assert_eq!(Level::of(50.0), Level::Normal);
        assert_eq!(Level::of(90.0), Level::High);
    }
}
