//! The stacked panes' heights, from their weights: the maths behind maximizing,
//! collapsing and restoring a pane, kept apart from the chart so it is tested alone.
//!
//! - A pane weighed at nothing (another maximized) has no height.
//! - Every other pane takes its share of the room, but never less than `min`:
//!   a collapsed pane (a weight of 0.1 beside the price pane's 3) keeps a row
//!   for its legend, wherever it stands in the stack.
//! - What the shares leave over or overrun (one pane held at `min`, or rounding)
//!   is taken up by the heaviest pane, so the stack fills `avail` exactly. The
//!   last pane used to take it, which left a collapsed pane at the foot of the
//!   chart lower than a legend row.

/// Each pane's height, top first, for `weights` in the same order.
pub fn pane_heights(weights: &[f64], avail: f32, min: f32) -> Vec<f32> {
    let total: f64 = weights.iter().filter(|w| **w > 0.0).sum();
    let mut heights: Vec<f32> = weights.iter().map(|w| if *w > 0.0 && total > 0.0 { ((f64::from(avail) * w / total) as f32).max(min) } else { 0.0 }).collect();
    // The heaviest pane, the first of equals: it gives or takes what the rest leave.
    let heaviest = weights.iter().enumerate().filter(|(_, w)| **w > 0.0).fold(None::<(usize, f64)>, |best, (i, w)| match best {
        Some((_, b)) if b >= *w => best,
        _ => Some((i, *w)),
    });
    if let Some((k, _)) = heaviest {
        let others: f32 = heights.iter().enumerate().filter(|(i, _)| *i != k).map(|(_, h)| *h).sum();
        // Too many panes for the room: the heaviest keeps `min`, and the stack runs past the foot.
        heights[k] = (avail - others).max(min.min(avail));
    }
    heights
}

#[cfg(test)]
mod tests {
    use super::pane_heights;

    const MIN: f32 = 40.0;

    fn close(a: &[f32], b: &[f32]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01)
    }

    #[test]
    fn restored_panes_share_the_room_by_weight() {
        let h = pane_heights(&[3.0, 1.0], 800.0, MIN);
        assert!(close(&h, &[600.0, 200.0]), "{h:?}");
        let h = pane_heights(&[3.0, 1.0, 1.0], 500.0, MIN);
        assert!(close(&h, &[300.0, 100.0, 100.0]), "{h:?}");
        assert_eq!(h.iter().sum::<f32>(), 500.0, "the stack fills the room exactly");
    }

    #[test]
    fn the_price_pane_maximized_takes_it_all_and_the_rest_have_none() {
        // What the page sends with the price pane maximized: price:50, every other at 0.
        let h = pane_heights(&[50.0, 0.0, 0.0], 700.0, MIN);
        assert_eq!(h, [700.0, 0.0, 0.0]);
    }

    #[test]
    fn a_lower_pane_maximized_takes_it_all_wherever_it_stands() {
        assert_eq!(pane_heights(&[0.0, 50.0, 0.0], 700.0, MIN), [0.0, 700.0, 0.0]);
        assert_eq!(pane_heights(&[0.0, 0.0, 50.0], 700.0, MIN), [0.0, 0.0, 700.0]);
    }

    #[test]
    fn a_collapsed_pane_keeps_a_legend_row_even_at_the_foot() {
        // RSI collapsed at the foot: 0.1 beside 3 is 26 px of 800, held at the legend's 40.
        let h = pane_heights(&[3.0, 0.1], 800.0, MIN);
        assert!(close(&h, &[760.0, 40.0]), "{h:?}");
        // In the middle: the heaviest gives up the room, not the pane below it.
        let h = pane_heights(&[3.0, 0.1, 1.0], 820.0, MIN);
        assert_eq!(h[1], 40.0);
        assert!((h[2] - 820.0 / 4.1).abs() < 0.01, "MACD keeps its own share: {h:?}");
        assert!((h.iter().sum::<f32>() - 820.0).abs() < 0.01);
    }

    #[test]
    fn every_pane_collapsed_but_one() {
        let h = pane_heights(&[3.0, 0.1, 0.1, 0.1], 600.0, MIN);
        assert!(close(&h, &[480.0, 40.0, 40.0, 40.0]), "{h:?}");
    }

    #[test]
    fn no_room_or_no_weight_never_panics() {
        assert_eq!(pane_heights(&[], 600.0, MIN), Vec::<f32>::new());
        assert_eq!(pane_heights(&[0.0, 0.0], 600.0, MIN), [0.0, 0.0]);
        // Too short for every pane's legend: none goes below zero.
        let h = pane_heights(&[3.0, 1.0, 1.0, 1.0], 100.0, MIN);
        assert!(h.iter().all(|x| *x >= 0.0), "{h:?}");
        assert_eq!(pane_heights(&[3.0], 20.0, MIN), [20.0]);
    }
}
