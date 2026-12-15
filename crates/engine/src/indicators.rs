//! Incremental EMA, Wilder RMA/ATR and SMA: one value in, the latest out.
//!
//! They give exactly what tradoor-core's batch `ema`, `rma`, `atr` and `sma`
//! give (Pine semantics: EMA and RMA seeded with the SMA of the first `len`
//! values; ATR's first true range is high − low), so a live figure matches the
//! chart. The tests hold them to it. They serialize, so the server can keep
//! them across a restart.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};
use tradoor_core::Candle;

/// Exponential smoothing seeded with an SMA: [`Ema`] and [`Rma`] both.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Smooth {
    len: u32,
    alpha: f64,
    seed_sum: f64,
    seen: u32,
    value: Option<f64>,
}

impl Smooth {
    fn new(len: u32, alpha: f64) -> Self {
        assert!(len > 0, "a smoothing length must be at least 1");
        Self { len, alpha, seed_sum: 0.0, seen: 0, value: None }
    }

    fn update(&mut self, x: f64) -> Option<f64> {
        match self.value {
            Some(p) => self.value = Some(self.alpha * x + (1.0 - self.alpha) * p),
            None => {
                self.seed_sum += x;
                self.seen += 1;
                if self.seen == self.len {
                    self.value = Some(self.seed_sum / self.len as f64);
                }
            }
        }
        self.value
    }
}

/// `ta.ema`: alpha = 2/(len+1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Ema(Smooth);

impl Ema {
    pub fn new(len: u32) -> Self {
        Self(Smooth::new(len, 2.0 / (len as f64 + 1.0)))
    }

    pub fn update(&mut self, x: f64) -> Option<f64> {
        self.0.update(x)
    }

    /// `None` until `len` values have come in.
    pub fn value(&self) -> Option<f64> {
        self.0.value
    }
}

/// `ta.rma`, Wilder's smoothing: alpha = 1/len.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Rma(Smooth);

impl Rma {
    pub fn new(len: u32) -> Self {
        Self(Smooth::new(len, 1.0 / len as f64))
    }

    pub fn update(&mut self, x: f64) -> Option<f64> {
        self.0.update(x)
    }

    pub fn value(&self) -> Option<f64> {
        self.0.value
    }
}

/// Wilder's ATR: the RMA of true range. For 5-min bars and for daily bars alike.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Atr {
    rma: Rma,
    prev_close: Option<f64>,
}

impl Atr {
    pub fn new(len: u32) -> Self {
        Self { rma: Rma::new(len), prev_close: None }
    }

    /// Feed one completed bar.
    pub fn update(&mut self, bar: &Candle) -> Option<f64> {
        let tr = match self.prev_close {
            None => bar.high - bar.low,
            Some(pc) => (bar.high - bar.low).max((bar.high - pc).abs()).max((bar.low - pc).abs()),
        };
        self.prev_close = Some(bar.close);
        self.rma.update(tr)
    }

    pub fn value(&self) -> Option<f64> {
        self.rma.value()
    }

    /// The ATR after all of `bars`, oldest first: e.g. daily ATR(14) at the open.
    pub fn last_of(bars: &[Candle], len: u32) -> Option<f64> {
        let mut atr = Atr::new(len);
        bars.iter().fold(None, |_, b| atr.update(b))
    }
}

/// Simple moving average of the last `len` values, e.g. NIFTY 50's 50-day.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sma {
    len: u32,
    window: VecDeque<f64>,
}

impl Sma {
    pub fn new(len: u32) -> Self {
        assert!(len > 0, "an SMA length must be at least 1");
        Self { len, window: VecDeque::with_capacity(len as usize) }
    }

    pub fn update(&mut self, x: f64) -> Option<f64> {
        self.window.push_back(x);
        if self.window.len() > self.len as usize {
            self.window.pop_front();
        }
        self.value()
    }

    pub fn value(&self) -> Option<f64> {
        // Summed afresh rather than kept as a running sum, so float drift over a
        // long run cannot creep in; `len` is small.
        (self.window.len() == self.len as usize).then(|| self.window.iter().sum::<f64>() / self.len as f64)
    }

    /// The SMA of the last `len` of `values`, oldest first.
    pub fn last_of(values: &[f64], len: u32) -> Option<f64> {
        let mut sma = Sma::new(len);
        values.iter().fold(None, |_, &v| sma.update(v))
    }
}

/// The MIS trail's two 5-min inputs, EMA(trailEma) of closes and ATR(14),
/// fed one completed 5-min bar at a time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Trail5m {
    pub ema: Ema,
    pub atr: Atr,
}

/// The ATR length the rulebook uses everywhere.
pub const ATR_LEN: u32 = 14;

impl Trail5m {
    pub fn new(ema_len: u32) -> Self {
        Self { ema: Ema::new(ema_len), atr: Atr::new(ATR_LEN) }
    }

    /// Feed one completed 5-min bar; the trail level once both have warmed up.
    pub fn update(&mut self, bar: &Candle, atr_mult: f64) -> Option<f64> {
        self.ema.update(bar.close);
        self.atr.update(bar);
        self.level(atr_mult)
    }

    /// EMA − `atr_mult` × ATR.
    pub fn level(&self, atr_mult: f64) -> Option<f64> {
        Some(self.ema.value()? - atr_mult * self.atr.value()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tradoor_core::indicators;

    fn bar(o: f64, h: f64, l: f64, c: f64) -> Candle {
        Candle { open: o, high: h, low: l, close: c, ..Candle::default() }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    fn closes(n: usize) -> Vec<f64> {
        (0..n).map(|i| 100.0 + (i as f64 * 0.7).sin() * 5.0 + i as f64 * 0.1).collect()
    }

    fn candles(n: usize) -> Vec<Candle> {
        closes(n).iter().enumerate().map(|(i, &c)| bar(c - 0.3, c + 1.0 + (i % 3) as f64 * 0.2, c - 0.8 - (i % 4) as f64 * 0.1, c)).collect()
    }

    #[test]
    fn ema_hand_computed() {
        // EMA(3): seed = (1+2+3)/3 = 2; alpha 0.5: then (4+2)/2 = 3, (5+3)/2 = 4, (2+4)/2 = 3.
        let mut e = Ema::new(3);
        let got: Vec<_> = [1.0, 2.0, 3.0, 4.0, 5.0, 2.0].iter().map(|&x| e.update(x)).collect();
        assert_eq!(got, vec![None, None, Some(2.0), Some(3.0), Some(4.0), Some(3.0)]);
    }

    #[test]
    fn rma_hand_computed() {
        // RMA(2): seed (2+4)/2 = 3; alpha 0.5: (6+3)/2 = 4.5.
        let mut r = Rma::new(2);
        assert_eq!(r.update(2.0), None);
        assert_eq!(r.update(4.0), Some(3.0));
        assert_eq!(r.update(6.0), Some(4.5));
    }

    #[test]
    fn atr_hand_computed() {
        // ATR(2). TR1 = 12−9 = 3 (no previous close); TR2 = max(11−10, |11−11|, |10−11|) = 1
        // → seed 2; TR3 = max(14−12, |14−10.5|, |12−10.5|) = 3.5 → (3.5 + 2)/2 = 2.75.
        let mut a = Atr::new(2);
        assert_eq!(a.update(&bar(10.0, 12.0, 9.0, 11.0)), None);
        assert_eq!(a.update(&bar(11.0, 11.0, 10.0, 10.5)), Some(2.0));
        assert_eq!(a.update(&bar(12.0, 14.0, 12.0, 13.0)), Some(2.75));
    }

    #[test]
    fn sma_hand_computed() {
        let mut s = Sma::new(3);
        let got: Vec<_> = [1.0, 2.0, 3.0, 4.0, 10.0].iter().map(|&x| s.update(x)).collect();
        assert_eq!(got, vec![None, None, Some(2.0), Some(3.0), Some(17.0 / 3.0)]);
        assert_eq!(Sma::last_of(&[1.0, 2.0, 3.0, 4.0, 10.0], 3), Some(17.0 / 3.0));
        assert_eq!(Sma::last_of(&[1.0, 2.0], 3), None);
    }

    #[test]
    fn match_tradoor_core_batch_indicators() {
        let xs = closes(200);
        let src: Vec<Option<f64>> = xs.iter().copied().map(Some).collect();
        let cs = candles(200);
        for len in [1u32, 5, 14, 24, 50] {
            let (be, br, bs) = (indicators::ema(&src, len as usize), indicators::rma(&src, len as usize), indicators::sma(&src, len as usize));
            let ba = indicators::atr(&cs, len as usize);
            let (mut e, mut r, mut s, mut a) = (Ema::new(len), Rma::new(len), Sma::new(len), Atr::new(len));
            for i in 0..xs.len() {
                let pairs = [(e.update(xs[i]), be[i]), (r.update(xs[i]), br[i]), (s.update(xs[i]), bs[i]), (a.update(&cs[i]), ba[i])];
                for (k, (inc, batch)) in pairs.into_iter().enumerate() {
                    match (inc, batch) {
                        (None, None) => {}
                        (Some(x), Some(y)) => assert!((x - y).abs() < 1e-9, "len {len} bar {i} indicator {k}: {x} vs {y}"),
                        other => panic!("len {len} bar {i} indicator {k}: warm-up differs {other:?}"),
                    }
                }
            }
        }
        assert!(close(Atr::last_of(&cs, 14).unwrap(), indicators::atr(&cs, 14)[199].unwrap()));
    }

    #[test]
    fn trail_is_ema_less_atr_multiple() {
        let mut t = Trail5m::new(3);
        // Closes 10, 11, 12 → EMA(3) seed 11. ATR(14) not warm yet.
        for c in [10.0, 11.0, 12.0] {
            assert_eq!(t.update(&bar(c, c + 0.5, c - 0.5, c), 1.0), None);
        }
        assert_eq!(t.ema.value(), Some(11.0));
        let mut t = Trail5m::new(2);
        t.atr = Atr::new(2);
        // Bars (h,l,c): (11,9,10) TR 2; (12,10,11) TR max(2, 2, 0) = 2 → ATR 2. EMA(2) seed 10.5.
        assert_eq!(t.update(&bar(10.0, 11.0, 9.0, 10.0), 1.0), None);
        assert_eq!(t.update(&bar(10.0, 12.0, 10.0, 11.0), 1.0), Some(8.5));
        assert_eq!(t.level(0.5), Some(9.5));
    }

    #[test]
    fn serialize_and_resume() {
        let mut e = Ema::new(3);
        e.update(1.0);
        e.update(2.0);
        let mut back: Ema = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert_eq!(back.update(3.0), Some(2.0));
    }
}
