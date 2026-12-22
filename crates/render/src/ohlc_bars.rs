//! Bars, the traditional chart: a stem from the low to the high, a tick to the
//! left at the open and one to the right at the close (an HLC bar leaves the
//! open's out). With no body to fill they leave room for what lies among them.
//!
//! Volume bars: the stem as thick as the bar's volume against a typical one, as
//! volume candles are wide. The ticks keep their size: longer on heavy days, they
//! would reach into the bars beside them and read as those bars' own.

use crate::volume_candles::{reference, Reference, POWER};

/// A bar's parts in device pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub stem: f32,
    /// How far a tick's end stands from the bar's middle; the stem's own edge where the slot has no room for one.
    pub reach: f32,
    /// A tick's height.
    pub tick: f32,
}

/// Odd from three up, so a stem has a middle.
fn odd(w: f32) -> f32 {
    if w >= 3.0 && (w as i32) % 2 == 0 { w - 1.0 } else { w }
}

/// A bar in a slot of `slot`, `thin` the least a stroke may be; `times` its volume over a typical one
/// for a volume bar, with the size and exaggeration volume candles have.
pub fn shape(slot: f32, thin: f32, volume: Option<(f64, f64, f64)>) -> Shape {
    let plain = odd((slot * 0.22).round()).max(thin);
    let stem = match volume {
        None => plain,
        Some((times, size, exaggeration)) => {
            let times = if times.is_finite() && times > 0.0 { times.powf(POWER * exaggeration.clamp(0.25, 4.0).sqrt()) as f32 } else { 0.0 };
            // Never into the next bar's stem; zoomed far out, a heavy one three strokes all the same.
            let most = (slot * 0.9).floor().max(3.0 * thin);
            odd((plain.max(slot * 0.33) * size.clamp(0.5, 2.0) as f32 * times).round().clamp(thin, most))
        }
    };
    let room = slot >= 3.0 * thin;
    let reach = if room { (stem / 2.0 + (slot * 0.25).max(thin)).max((slot * 0.48).floor()) } else { stem / 2.0 };
    Shape { stem, reach, tick: plain }
}

/// Bars `first..=last`'s volumes over the typical one (`volume_candles::reference`). None with no volume to go by.
pub fn times(first: usize, last: usize, kind: Reference, volume: impl Fn(usize) -> Option<f64>) -> Option<Vec<f64>> {
    if last < first {
        return None;
    }
    let over = |i: usize, typical: Option<f64>| typical.map_or(0.0, |t| volume(i).unwrap_or(0.0) / t);
    match kind {
        Reference::Visible => {
            let r = reference((first..=last).filter_map(&volume))?;
            Some((first..=last).map(|i| over(i, Some(r))).collect())
        }
        Reference::Rolling(n) => {
            reference((first.saturating_sub(n - 1)..=last).filter_map(&volume))?;
            Some((first..=last).map(|i| over(i, reference((i.saturating_sub(n - 1)..=i).filter_map(&volume)))).collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_is_a_stem_with_ticks_and_grows_with_its_slot() {
        assert_eq!(shape(6.0, 1.0, None), Shape { stem: 1.0, reach: 2.0, tick: 1.0 });
        assert_eq!(shape(9.0, 1.0, None), Shape { stem: 2.0, reach: 4.0, tick: 2.0 });
        assert_eq!(shape(20.0, 1.0, None), Shape { stem: 3.0, reach: 9.0, tick: 3.0 });
        // No room for ticks: the stem alone.
        assert_eq!(shape(2.0, 1.0, None).reach, 0.5);
        for k in 2..400 {
            let s = shape(k as f32 / 2.0, 1.0, None);
            assert!(s.reach * 2.0 <= (k as f32 / 2.0).max(1.0), "within its slot: {s:?}");
        }
    }

    #[test]
    fn a_volume_bar_is_as_thick_as_its_volume_and_stays_off_the_next() {
        let of = |slot: f32, times: f64| shape(slot, 1.0, Some((times, 1.0, 1.0)));
        assert!(of(20.0, 0.2).stem < of(20.0, 1.0).stem && of(20.0, 1.0).stem < of(20.0, 3.0).stem, "{:?}", of(20.0, 3.0));
        assert_eq!(of(20.0, 1e9).stem, 17.0, "nine tenths of its slot at the most");
        assert_eq!(of(20.0, 3.0).tick, shape(20.0, 1.0, None).tick, "the ticks as they were");
        assert_eq!(of(20.0, 0.0).stem, 1.0, "never nothing");
        assert!(of(2.0, 5.0).stem > of(2.0, 1.0).stem, "told apart zoomed far out too");
        for t in [0.0, 0.5, 1.0, 4.0, 1e6, f64::NAN] {
            for slot in [4.0, 6.0, 11.0, 40.0] {
                let s = of(slot, t);
                assert!(s.stem < slot && s.reach < slot * 0.75 && s.reach > s.stem / 2.0, "{slot} {t}: {s:?}");
            }
        }
        assert!(shape(20.0, 1.0, Some((3.0, 1.5, 1.0))).stem > of(20.0, 3.0).stem, "size");
        assert!(shape(20.0, 1.0, Some((2.0, 1.0, 4.0))).stem > of(20.0, 2.0).stem, "exaggeration");
    }

    #[test]
    fn volumes_are_over_the_typical_one_and_none_without_volume() {
        let v = [10.0, 10.0, 30.0, 5.0, 10.0];
        assert_eq!(times(0, 4, Reference::Visible, |i| v.get(i).copied()), Some(vec![1.0, 1.0, 3.0, 0.5, 1.0]));
        assert_eq!(times(0, 4, Reference::Visible, |_| Some(0.0)), None);
        assert_eq!(times(3, 2, Reference::Visible, |_| Some(1.0)), None);
        let all = times(0, 4, Reference::Rolling(5), |i| v.get(i).copied()).unwrap();
        assert_eq!(times(3, 4, Reference::Rolling(5), |i| v.get(i).copied()).unwrap(), all[3..]);
    }
}
