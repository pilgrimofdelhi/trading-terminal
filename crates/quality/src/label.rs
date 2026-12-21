//! The triple barrier (López de Prado, ch. 3), on daily bars.
//!
//! A setup is seen at a day's close (the screener list). The trade enters at
//! the **next session's open** O. With A the daily ATR(14) at the setup's close
//! (the live engine's ATR, on the 400 sessions up to it):
//!
//! - upper barrier `O + 2A`, lower barrier `O − A`, time barrier 10 sessions
//!   (the entry session and the nine after it);
//! - each session in turn: a **low at or under the lower barrier first** (a
//!   day's order is unknown, so the pessimistic reading: when one day spans both
//!   barriers, it is a loss), then a high at or over the upper barrier;
//! - **label 1** when the upper barrier is reached first, **0** otherwise: the
//!   lower barrier, or ten sessions without either. A setup that drifts up 1 ATR
//!   in ten sessions did not do what a breakout trader buys it for.
//!
//! ATR rather than the HAR σ: ATR is known for every stock on every day since
//! 2020 from the daily bars alone (the HAR forecast needs the 5-minute bars,
//! kept only lately), and the rulebook's stops are already in ATR.
//!
//! For the Quality filter's check the same trade is also priced as Edge Lab
//! prices a daily trade: in at the open plus slippage; out at the upper barrier
//! (or the open when a session gaps over it), at the lower barrier (or the open
//! when a session gaps under it), or at the tenth session's close, less
//! slippage; sized by the rulebook's risk (0.5% of capital on the 1 ATR to the
//! stop, at most 50% of capital), with the journal's charges (delivery when held
//! overnight, intraday when out the same day). R = net rupees over the risk.

use serde::{Deserialize, Serialize};
use tradoor_edgelab::data::day_str;
use tradoor_edgelab::{DayBar, RunConfig};
use tradoor_engine::charges::OrderFill;

/// The barriers.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Barrier {
    /// Multiples of ATR above and below the entry.
    pub up: f64,
    pub down: f64,
    /// Sessions, the entry's included.
    pub horizon: usize,
}

impl Default for Barrier {
    fn default() -> Self {
        Self { up: 2.0, down: 1.0, horizon: 10 }
    }
}

/// How a trade ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Exit {
    Upper,
    Lower,
    Time,
}

/// A labelled setup.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outcome {
    pub hit: bool,
    pub exit: Exit,
    /// Sessions held: 1 (out on the entry day) to the horizon.
    pub held: usize,
    /// The raw prices: the open bought, the barriers, the exit price (before slippage).
    pub entry: f64,
    pub upper: f64,
    pub lower: f64,
    pub exit_price: f64,
    /// The close of the last session of the horizon over the entry, less 1, percent
    /// (the forward 10-session return, whatever the barriers did).
    pub ret: f64,
}

/// The outcome of a setup seen at the close of `bars[i]`, with ATR `atr`.
/// `next_session` is the calendar's next trading day: the stock must trade on
/// it (else no entry). None until the whole horizon has traded.
pub fn label(bars: &[DayBar], i: usize, atr: f64, next_session: Option<i64>, b: &Barrier) -> Option<Outcome> {
    let first = bars.get(i + 1)?;
    if next_session != Some(first.day) || !(atr.is_finite() && atr > 0.0) || first.open.is_nan() || first.open <= 0.0 || b.horizon == 0 {
        return None;
    }
    let window = bars.get(i + 1..=i + b.horizon)?;
    let entry = first.open;
    let (upper, lower) = (entry + b.up * atr, entry - b.down * atr);
    let ret = (window[window.len() - 1].close / entry - 1.0) * 100.0;
    for (k, d) in window.iter().enumerate() {
        // A later session's open beyond a barrier: out at that open.
        if k > 0 && d.open <= lower {
            return Some(Outcome { hit: false, exit: Exit::Lower, held: k + 1, entry, upper, lower, exit_price: d.open, ret });
        }
        if k > 0 && d.open >= upper {
            return Some(Outcome { hit: true, exit: Exit::Upper, held: k + 1, entry, upper, lower, exit_price: d.open, ret });
        }
        if d.low <= lower {
            return Some(Outcome { hit: false, exit: Exit::Lower, held: k + 1, entry, upper, lower, exit_price: lower, ret });
        }
        if d.high >= upper {
            return Some(Outcome { hit: true, exit: Exit::Upper, held: k + 1, entry, upper, lower, exit_price: upper, ret });
        }
    }
    let last = window[window.len() - 1];
    Some(Outcome { hit: false, exit: Exit::Time, held: b.horizon, entry, upper, lower, exit_price: last.close, ret })
}

/// The trade's net result in R, with Edge Lab's slippage, sizing and charges.
/// `entry_day` and `exit_day` are the sessions in and out.
pub fn net_r(o: &Outcome, cfg: &RunConfig, entry_day: i64, exit_day: i64) -> Option<f64> {
    let slip = cfg.slippage_pct / 100.0;
    let buy = o.entry * (1.0 + slip);
    // Never sells below the stop's own price less slippage, nor above what was there.
    let sell = o.exit_price * (1.0 - slip);
    let per_share_risk = buy - o.lower;
    if per_share_risk.is_nan() || per_share_risk <= 0.0 {
        return None;
    }
    let s = &cfg.settings;
    let by_risk = (s.capital * s.risk_pct / 100.0 / per_share_risk).floor();
    let by_notional = (s.capital * s.max_notional_pct / 100.0 / buy).floor();
    let qty = by_risk.min(by_notional);
    if qty < 1.0 {
        return None;
    }
    let fills = [OrderFill { buy: true, qty, price: buy, day: day_str(entry_day) }, OrderFill { buy: false, qty, price: sell, day: day_str(exit_day) }];
    let charges = cfg.charges.estimate(&fills, exit_day != entry_day).total;
    let net = (sell - buy) * qty - charges;
    Some(net / (per_share_risk * qty))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(day: i64, open: f64, high: f64, low: f64, close: f64) -> DayBar {
        DayBar { day, open, high, low, close, volume: 1e6 }
    }

    /// A setup at day 0's close; then the given sessions; ATR 2 (entry 100: barriers 104 and 98).
    fn bars(rest: &[(f64, f64, f64, f64)]) -> Vec<DayBar> {
        let mut v = vec![b(0, 99.0, 100.0, 98.0, 99.5)];
        v.extend(rest.iter().enumerate().map(|(k, &(o, h, l, c))| b(k as i64 + 1, o, h, l, c)));
        v
    }

    fn flat(n: usize) -> Vec<(f64, f64, f64, f64)> {
        vec![(100.0, 101.0, 99.0, 100.0); n]
    }

    #[test]
    fn upper_first_is_a_one() {
        let mut s = flat(10);
        s[3] = (100.0, 104.5, 99.5, 104.0);
        let o = label(&bars(&s), 0, 2.0, Some(1), &Barrier::default()).unwrap();
        assert_eq!((o.hit, o.exit, o.held, o.entry, o.upper, o.lower, o.exit_price), (true, Exit::Upper, 4, 100.0, 104.0, 98.0, 104.0));
        assert!((o.ret - 0.0).abs() < 1e-12, "the forward return reads the 10th close: {}", o.ret);
    }

    #[test]
    fn both_in_one_day_is_a_loss_and_lower_first_is_a_zero() {
        let mut s = flat(10);
        s[2] = (100.0, 105.0, 97.0, 104.0);
        let o = label(&bars(&s), 0, 2.0, Some(1), &Barrier::default()).unwrap();
        assert_eq!((o.hit, o.exit, o.held, o.exit_price), (false, Exit::Lower, 3, 98.0), "the low first: pessimistic");
        // On the entry day itself too.
        let mut s = flat(10);
        s[0] = (100.0, 104.0, 98.0, 101.0);
        let o = label(&bars(&s), 0, 2.0, Some(1), &Barrier::default()).unwrap();
        assert_eq!((o.hit, o.held), (false, 1));
    }

    #[test]
    fn gaps_fill_at_the_open_and_time_runs_out() {
        let mut s = flat(10);
        s[4] = (96.0, 97.0, 95.0, 96.5);
        let o = label(&bars(&s), 0, 2.0, Some(1), &Barrier::default()).unwrap();
        assert_eq!((o.exit, o.exit_price), (Exit::Lower, 96.0), "a gap under the stop sells at the open");
        let mut s = flat(10);
        s[4] = (106.0, 107.0, 105.0, 106.0);
        let o = label(&bars(&s), 0, 2.0, Some(1), &Barrier::default()).unwrap();
        assert_eq!((o.hit, o.exit_price), (true, 106.0));
        let mut s = flat(10);
        s[9].3 = 103.0;
        let o = label(&bars(&s), 0, 2.0, Some(1), &Barrier::default()).unwrap();
        assert_eq!((o.hit, o.exit, o.held, o.exit_price), (false, Exit::Time, 10, 103.0), "up 1.5 ATR in ten sessions is not a hit");
        assert!((o.ret - 3.0).abs() < 1e-9);
    }

    #[test]
    fn no_label_without_the_next_session_or_the_whole_horizon() {
        let s = flat(10);
        assert!(label(&bars(&s), 0, 2.0, Some(2), &Barrier::default()).is_none(), "it did not trade on the next session");
        assert!(label(&bars(&s[..9]), 0, 2.0, Some(1), &Barrier::default()).is_none(), "the horizon has not passed");
        assert!(label(&bars(&s), 0, 0.0, Some(1), &Barrier::default()).is_none());
        // Bars after the horizon change nothing.
        let mut longer = s.clone();
        longer.extend(vec![(200.0, 300.0, 1.0, 250.0); 5]);
        assert_eq!(label(&bars(&s), 0, 2.0, Some(1), &Barrier::default()), label(&bars(&longer), 0, 2.0, Some(1), &Barrier::default()));
    }

    #[test]
    fn net_r_pays_costs() {
        let cfg = RunConfig::default();
        let mut s = flat(10);
        s[3] = (100.0, 104.5, 99.5, 104.0);
        let o = label(&bars(&s), 0, 2.0, Some(1), &Barrier::default()).unwrap();
        let r = net_r(&o, &cfg, 1, 4).unwrap();
        assert!(r < 2.0 && r > 1.7, "a 2 ATR win less slippage and charges: {r}");
        let mut s = flat(10);
        s[3] = (100.0, 100.5, 97.0, 98.0);
        let o = label(&bars(&s), 0, 2.0, Some(1), &Barrier::default()).unwrap();
        let r = net_r(&o, &cfg, 1, 4).unwrap();
        assert!(r < -1.0 && r > -1.2, "a full stop is a bit worse than -1R: {r}");
    }
}
