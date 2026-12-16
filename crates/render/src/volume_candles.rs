//! Volume candles: each candle's body as wide as its bar's volume against a
//! reference, TradingView's "Volume candles". A bar keeps its slot, so the
//! wicks, drawings and studies stand where they always did; only the body
//! widens on a heavy day and thins on a quiet one.
//!
//! The reference is a high volume, not the highest: the 90th percentile, so
//! one spike does not thin every other candle to a hair. Over the bars on the
//! chart (`Reference::Visible`), every body compares with the screen; over the
//! `n` bars up to each one (`Reference::Rolling`), a bar keeps its width
//! however the chart is scrolled.

/// How high a volume the widest body stands for: this share of the bars are at or under it.
pub const PERCENTILE: f64 = 0.9;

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

/// The volume the widest body stands for: the `PERCENTILE` of the volumes
/// given, nearest rank, of those above zero. None where no bar has a volume
/// (an index), and the chart draws plain candles.
pub fn reference(volumes: impl IntoIterator<Item = f64>) -> Option<f64> {
    let mut v: Vec<f64> = volumes.into_iter().filter(|v| v.is_finite() && *v > 0.0).collect();
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let rank = ((PERCENTILE * v.len() as f64).ceil() as usize).clamp(1, v.len());
    Some(v[rank - 1])
}

/// A body's share of the widest: the volume over the reference, raised to the
/// exaggeration (1 as is, 2 the quiet bars thinner still, 0.5 gentler), at most 1.
pub fn share(volume: f64, reference: f64, exaggeration: f64) -> f64 {
    if reference.is_nan() || reference <= 0.0 || !volume.is_finite() || volume <= 0.0 {
        return 0.0;
    }
    (volume / reference).min(1.0).powf(exaggeration.clamp(0.25, 4.0))
}

/// The narrowest and widest a body may be in a slot, in device pixels: all but
/// a sliver of the slot (6%, a pixel at the least), so two heavy days side by
/// side stay two bodies; at least two pixels or 15% of it, so a quiet bar still has a body.
pub fn bounds(slot_dev: f32) -> (f32, f32) {
    let max = (slot_dev * 0.94).min(slot_dev - 1.0).floor().max(1.0);
    let min = (slot_dev * 0.15 - 1e-3).ceil().max(2.0).min(max);
    (min, max)
}

/// A body's width in device pixels: its share of the room between the bounds,
/// whole pixels, and odd from three up so a one-pixel wick stands at its centre.
pub fn body_width(slot_dev: f32, volume: f64, reference: f64, exaggeration: f64) -> f32 {
    let (min, max) = bounds(slot_dev);
    let mut w: f32 = (min + (max - min) * share(volume, reference, exaggeration) as f32).round().clamp(min, max);
    if w >= 3.0 && (w as i32) % 2 == 0 {
        w = if w - 1.0 >= min { w - 1.0 } else { (w + 1.0).min(max) };
    }
    w
}

/// Every body's width in device pixels for bars `first..=last`, `volume(i)` a bar's
/// volume (None past the data). None where the bars have no volume to go by.
pub fn widths(first: usize, last: usize, slot_dev: f32, reference_kind: Reference, exaggeration: f64, volume: impl Fn(usize) -> Option<f64>) -> Option<Vec<f32>> {
    if last < first {
        return None;
    }
    match reference_kind {
        Reference::Visible => {
            let r = reference((first..=last).filter_map(&volume))?;
            Some((first..=last).map(|i| body_width(slot_dev, volume(i).unwrap_or(0.0), r, exaggeration)).collect())
        }
        Reference::Rolling(n) => {
            // Nothing in the window anywhere on the chart: plain candles, as for an index.
            reference((first.saturating_sub(n - 1)..=last).filter_map(&volume))?;
            Some(
                (first..=last)
                    .map(|i| match reference((i.saturating_sub(n - 1)..=i).filter_map(&volume)) {
                        Some(r) => body_width(slot_dev, volume(i).unwrap_or(0.0), r, exaggeration),
                        None => bounds(slot_dev).0,
                    })
                    .collect(),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reference_is_a_high_volume_not_the_highest() {
        // A hundred bars of 1 to 100: the 90th percentile is 90, and a spike of 10 000 in place of the 100 leaves it there.
        assert_eq!(reference((1..=100).map(f64::from)), Some(90.0));
        assert_eq!(reference((1..=99).map(f64::from).chain([10_000.0])), Some(90.0));
        assert_eq!(reference([5.0]), Some(5.0), "one bar is its own reference");
        assert_eq!(reference([0.0, 0.0, f64::NAN]), None, "no volume at all: an index");
        assert_eq!(reference([0.0, 0.0, 7.0]), Some(7.0), "bars without volume do not pull it down");
    }

    #[test]
    fn a_share_is_the_volume_over_the_reference_held_to_one() {
        assert_eq!(share(45.0, 90.0, 1.0), 0.5);
        assert_eq!(share(900.0, 90.0, 1.0), 1.0, "a spike is as wide as a body gets");
        assert_eq!(share(0.0, 90.0, 1.0), 0.0);
        assert_eq!(share(45.0, 0.0, 1.0), 0.0);
        assert_eq!(share(45.0, 90.0, 2.0), 0.25, "exaggerated: the quiet bars thinner");
        assert!((share(45.0, 90.0, 0.5) - 0.5f64.sqrt()).abs() < 1e-12);
    }

    #[test]
    fn bodies_stay_within_the_slot_and_never_vanish() {
        // A 20px slot: 3px at the least (15%), 18px at the most (94%), and odd: 17.
        assert_eq!(bounds(20.0), (3.0, 18.0));
        assert_eq!(body_width(20.0, 0.0, 100.0, 1.0), 3.0);
        assert_eq!(body_width(20.0, 1e9, 100.0, 1.0), 17.0);
        assert_eq!(body_width(20.0, 50.0, 100.0, 1.0), 11.0);
        // A wide slot keeps a gap of more than a pixel between heavy days.
        assert_eq!(bounds(100.0), (15.0, 94.0));
        // A narrow slot: the least is two pixels, never more than the most.
        assert_eq!(bounds(4.0), (2.0, 3.0));
        assert_eq!(bounds(2.0), (1.0, 1.0));
        for v in [0.0, 1.0, 30.0, 99.0, 1e12] {
            for slot in [3.0, 6.0, 11.0, 40.0, 80.0] {
                let w = body_width(slot, v, 100.0, 1.0);
                let (min, max) = bounds(slot);
                assert!(w >= min.min(max) && w <= max, "slot {slot}, volume {v}: {w}");
                assert!(w < 3.0 || w as i32 % 2 == 1, "odd, for a centred wick: {w}");
            }
        }
        // Wider with more volume, never narrower.
        let ws: Vec<f32> = (0..=100).map(|v| body_width(40.0, f64::from(v), 100.0, 1.0)).collect();
        assert!(ws.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn the_visible_reference_compares_the_screen_and_the_rolling_one_holds_while_scrolling() {
        // The 90th percentile of these is 90: the spike of 500 does not set the scale.
        let vols = [10.0, 20.0, 30.0, 40.0, 500.0, 50.0, 60.0, 70.0, 80.0, 90.0];
        let volume = |i: usize| vols.get(i).copied();
        let w = widths(0, 9, 30.0, Reference::Visible, 1.0, volume).unwrap();
        assert_eq!(w[4], 27.0, "the spike is as wide as a slot allows");
        assert_eq!(w[9], 27.0, "at the reference: the widest too");
        assert!(w[0] < w[1] && w[1] < w[3] && w[3] < w[9], "{w:?}");
        // Rolling: a bar's width is the same whichever bars are on the screen.
        let all = widths(0, 9, 30.0, Reference::Rolling(5), 1.0, volume).unwrap();
        let part = widths(6, 9, 30.0, Reference::Rolling(5), 1.0, volume).unwrap();
        assert_eq!(&all[6..], &part[..]);
        // Bars past the data have no volume: the least width.
        let past = widths(8, 11, 30.0, Reference::Visible, 1.0, volume).unwrap();
        assert_eq!(past[3], bounds(30.0).0);
    }

    #[test]
    fn no_volume_falls_back_to_plain_candles() {
        assert_eq!(widths(0, 9, 30.0, Reference::Visible, 1.0, |_| Some(0.0)), None);
        assert_eq!(widths(0, 9, 30.0, Reference::Rolling(50), 1.0, |_| Some(0.0)), None);
        assert_eq!(widths(5, 4, 30.0, Reference::Visible, 1.0, |_| Some(1.0)), None);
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
