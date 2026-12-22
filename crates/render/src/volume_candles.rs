//! Volume candles: each candle's body as wide as its bar's volume against a
//! typical one, after TradingView's "Volume candles". A bar keeps its slot, so
//! the wicks, drawings and studies stand where they always did.
//!
//! A bar of typical volume is as wide as a plain candle or three quarters of its
//! slot, whichever is more, so the chart reads as usual; a quiet one is thinner, and a heavy one grows past its slot, behind
//! its neighbours, up to `MOST` slots (owner, 2026-12-22: on a small screen the
//! usual candles were too thin and the heavy ones hardly stood out).
//!
//! Typical is the median: one spike does not move it. Over the bars on the
//! chart (`Reference::Visible`), every body compares with the screen; over the
//! `n` bars up to each one (`Reference::Rolling`), a bar keeps its width
//! however the chart is scrolled.

/// The widest a body gets, in slots.
pub const MOST: f32 = 3.0;
/// The thinnest, as a share of a typical bar's body.
pub const LEAST: f32 = 0.4;
/// How fast a body widens with volume at 100% exaggeration: 3 times the typical volume is 2.2 times as wide.
pub const POWER: f64 = 0.7;
/// A typical bar's body, as a share of its slot, where a plain candle is thinner (a zoomed-out chart).
pub const USUAL: f32 = 0.75;

/// What a bar's volume is measured against.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reference {
    /// The bars on the chart.
    Visible,
    /// The bar and the `n - 1` before it.
    Rolling(usize),
}

impl Reference {
    /// From the chart's style value: 0 the visible bars, otherwise a window of that many bars (5 to 500).
    pub fn from_style(n: f64) -> Self {
        if n.is_finite() && n >= 1.0 { Reference::Rolling(n.round().clamp(5.0, 500.0) as usize) } else { Reference::Visible }
    }
}

/// The typical volume, a plain body's: the median of the volumes above zero.
/// None where no bar has a volume (an index), and the chart draws plain candles.
pub fn reference(volumes: impl IntoIterator<Item = f64>) -> Option<f64> {
    let mut v: Vec<f64> = volumes.into_iter().filter(|v| v.is_finite() && *v > 0.0).collect();
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    Some(v[(v.len() - 1) / 2])
}

/// How the bodies are sized, all in device pixels.
#[derive(Clone, Copy, Debug)]
pub struct Sizing {
    /// A bar's slot.
    pub slot: f32,
    /// A plain candle's body in it.
    pub plain: f32,
    /// Every body's size: 1 as is.
    pub size: f64,
    /// 1 as is, 4 (the most) heavy bars wider and quiet ones thinner by twice the power, 0.5 gentler.
    pub exaggeration: f64,
}

/// A body's width in device pixels: whole, and odd from three up so a one-pixel wick stands at its centre.
pub fn body_width(z: Sizing, volume: f64, typical: f64) -> f32 {
    let usual = z.plain.max(z.slot * USUAL) * z.size.clamp(0.5, 2.0) as f32;
    let max = (z.slot * MOST).floor().max(2.0);
    let min = (usual * LEAST).ceil().max(2.0).min(max);
    let times = if typical > 0.0 && volume.is_finite() && volume > 0.0 { (volume / typical).powf(POWER * z.exaggeration.clamp(0.25, 4.0).sqrt()) as f32 } else { 0.0 };
    let mut w = (usual * times).round().clamp(min, max);
    if w >= 3.0 && (w as i32) % 2 == 0 {
        w = if w - 1.0 >= min { w - 1.0 } else { w + 1.0 };
    }
    w
}

/// Every body's width in device pixels for bars `first..=last`, `volume(i)` a bar's
/// volume (None past the data). None where the bars have no volume to go by.
pub fn widths(first: usize, last: usize, z: Sizing, reference_kind: Reference, volume: impl Fn(usize) -> Option<f64>) -> Option<Vec<f32>> {
    if last < first {
        return None;
    }
    match reference_kind {
        Reference::Visible => {
            let r = reference((first..=last).filter_map(&volume))?;
            Some((first..=last).map(|i| body_width(z, volume(i).unwrap_or(0.0), r)).collect())
        }
        Reference::Rolling(n) => {
            // Nothing in the window anywhere on the chart: plain candles, as for an index.
            reference((first.saturating_sub(n - 1)..=last).filter_map(&volume))?;
            Some(
                (first..=last)
                    .map(|i| {
                        let r = reference((i.saturating_sub(n - 1)..=i).filter_map(&volume));
                        body_width(z, volume(i).unwrap_or(0.0), r.unwrap_or(0.0))
                    })
                    .collect(),
            )
        }
    }
}

/// The order to draw the bodies in: the widest first, so a heavy bar lies behind its neighbours.
pub fn order(widths: &[f32]) -> Vec<usize> {
    let mut o: Vec<usize> = (0..widths.len()).collect();
    o.sort_by(|a, b| widths[*b].total_cmp(&widths[*a]).then(a.cmp(b)));
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn z(slot: f32, plain: f32) -> Sizing {
        Sizing { slot, plain, size: 1.0, exaggeration: 1.0 }
    }

    #[test]
    fn typical_is_the_median_and_a_spike_leaves_it() {
        assert_eq!(reference((1..=99).map(f64::from)), Some(50.0));
        assert_eq!(reference((1..=98).map(f64::from).chain([10_000.0])), Some(50.0));
        assert_eq!(reference([5.0]), Some(5.0));
        assert_eq!(reference([0.0, 0.0, f64::NAN]), None, "no volume at all: an index");
        assert_eq!(reference([0.0, 0.0, 7.0]), Some(7.0), "bars without volume do not pull it down");
    }

    #[test]
    fn a_typical_bar_is_a_plain_candle_and_a_heavy_one_much_wider() {
        let s = z(20.0, 15.0);
        assert_eq!(body_width(s, 100.0, 100.0), 15.0, "as a plain candle");
        assert_eq!(body_width(s, 300.0, 100.0), 31.0, "three times the volume: past its slot");
        assert_eq!(body_width(s, 1e9, 100.0), 59.0, "three slots at the most");
        assert!(body_width(s, 50.0, 100.0) < 15.0 && body_width(s, 50.0, 100.0) >= 9.0);
        assert_eq!(body_width(s, 0.0, 100.0), 7.0, "never a hair");
        // Zoomed out, a plain body is half its slot: a typical one here is wider.
        assert_eq!(body_width(z(6.0, 3.0), 100.0, 100.0), 5.0);
        // Size moves them all; exaggeration spreads them and leaves the typical bar.
        assert!(body_width(Sizing { size: 1.5, ..s }, 100.0, 100.0) > 20.0);
        let more = Sizing { exaggeration: 2.0, ..s };
        assert_eq!(body_width(more, 100.0, 100.0), 15.0);
        assert!(body_width(more, 200.0, 100.0) > body_width(s, 200.0, 100.0) && body_width(more, 50.0, 100.0) < body_width(s, 50.0, 100.0));
        for v in [0.0, 1.0, 30.0, 99.0, 1e12, f64::NAN] {
            for (slot, plain) in [(3.0, 2.0), (6.0, 5.0), (11.0, 9.0), (80.0, 63.0)] {
                let w = body_width(z(slot, plain), v, 100.0);
                assert!(w >= 2.0 && w <= slot * MOST, "slot {slot}, volume {v}: {w}");
                assert!(w < 3.0 || w as i32 % 2 == 1, "odd, for a centred wick: {w}");
            }
        }
        // Wider with more volume, never narrower.
        let ws: Vec<f32> = (0..=400).map(|v| body_width(s, f64::from(v), 100.0)).collect();
        assert!(ws.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn the_visible_reference_compares_the_screen_and_the_rolling_one_holds_while_scrolling() {
        let vols = [10.0, 20.0, 30.0, 40.0, 500.0, 50.0, 60.0, 70.0, 80.0, 90.0];
        let volume = |i: usize| vols.get(i).copied();
        let s = z(30.0, 23.0);
        let w = widths(0, 9, s, Reference::Visible, volume).unwrap();
        assert!(w[0] < w[2] && w[2] < w[5] && w[5] < w[9] && w[9] < w[4], "{w:?}");
        let all = widths(0, 9, s, Reference::Rolling(5), volume).unwrap();
        let part = widths(6, 9, s, Reference::Rolling(5), volume).unwrap();
        assert_eq!(&all[6..], &part[..]);
        // Bars past the data have no volume: the least width.
        assert_eq!(widths(8, 11, s, Reference::Visible, volume).unwrap()[3], body_width(s, 0.0, 1.0));
        assert_eq!(order(&w)[0], 4, "the spike drawn first, behind the rest");
    }

    #[test]
    fn no_volume_falls_back_to_plain_candles() {
        let s = z(30.0, 23.0);
        assert_eq!(widths(0, 9, s, Reference::Visible, |_| Some(0.0)), None);
        assert_eq!(widths(0, 9, s, Reference::Rolling(50), |_| Some(0.0)), None);
        assert_eq!(widths(5, 4, s, Reference::Visible, |_| Some(1.0)), None);
    }

    #[test]
    fn the_style_value_picks_the_reference() {
        assert_eq!(Reference::from_style(0.0), Reference::Visible);
        assert_eq!(Reference::from_style(50.0), Reference::Rolling(50));
        assert_eq!(Reference::from_style(2.0), Reference::Rolling(5));
        assert_eq!(Reference::from_style(1e6), Reference::Rolling(500));
        assert_eq!(Reference::from_style(f64::NAN), Reference::Visible);
    }
}
