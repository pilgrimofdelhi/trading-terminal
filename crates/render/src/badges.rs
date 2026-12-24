//! Where a price axis's badges go: each at its price, none over another, and
//! the last price's always on its line.

/// The last price's badge: it stays where its price is.
pub const LAST: u8 = 1;
/// The countdown, against the last price's: under it, or over it at the pane's foot.
pub const UNDER: u8 = 2;

/// The badges' middles, `h` tall each, given where their prices stand and what
/// they hold to, between a pane's `top` and `bottom`. One that touches none
/// stays put. Those that would lie over the last price's, or over each other,
/// step away from it: up when over it, down when under, as their prices are.
/// NaN for one there is no room for at all.
pub fn spread(at: &[(f32, u8)], top: f32, bottom: f32, h: f32) -> Vec<f32> {
    let mut out: Vec<f32> = at.iter().map(|b| b.0).collect();
    let last = at.iter().position(|b| b.1 == LAST);
    let under = at.iter().position(|b| b.1 == UNDER);
    // The last price and its countdown, one block nothing enters.
    let block = match (last, under) {
        (Some(l), Some(u)) => {
            let y = at[l].0;
            out[u] = if y + h <= bottom { y + h } else { y - h };
            Some((y.min(out[u]), y.max(out[u]), y))
        }
        (Some(i), None) | (None, Some(i)) => Some((at[i].0, at[i].0, at[i].0)),
        (None, None) => None,
    };
    let mut rest: Vec<usize> = (0..at.len()).filter(|i| at[*i].1 == 0).collect();
    tradoor_core::sort::insertion_sort_by(&mut rest, |a, b| at[*a].0 < at[*b].0);
    let split = block.map_or(0, |(_, _, y)| rest.iter().take_while(|i| at[**i].0 < y).count());
    let (over, below) = rest.split_at(split);
    let (upper, lower) = block.map_or((bottom, top), |(a, b, _)| (a - h, b + h));
    if block.is_some() {
        // Over it: from it up, then back down from the pane's top where they ran out of it.
        let mut limit = upper;
        for i in over.iter().rev() {
            out[*i] = out[*i].min(limit);
            limit = out[*i] - h;
        }
        let mut least = top;
        for i in over {
            out[*i] = out[*i].max(least);
            least = out[*i] + h;
            if out[*i] > upper + 0.01 {
                out[*i] = f32::NAN;
            }
        }
    }
    // Under it, or all of them where the last price is out of sight: down, then back up from the pane's foot.
    let mut least = lower;
    for i in below {
        out[*i] = out[*i].max(least);
        least = out[*i] + h;
    }
    let mut limit = bottom;
    for i in below.iter().rev() {
        out[*i] = out[*i].min(limit);
        limit = out[*i] - h;
        if out[*i] < lower - 0.01 {
            out[*i] = f32::NAN;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apart(out: &[f32], h: f32) -> bool {
        let mut y: Vec<f32> = out.iter().copied().filter(|y| y.is_finite()).collect();
        y.sort_by(f32::total_cmp);
        y.windows(2).all(|w| w[1] - w[0] >= h - 0.01)
    }

    #[test]
    fn the_last_price_stays_on_its_line_and_the_rest_step_away() {
        // Three averages just over a price near the foot, its countdown with it.
        let out = spread(&[(560.0, LAST), (560.0, UNDER), (535.0, 0), (549.0, 0), (555.0, 0)], 0.0, 578.0, 17.0);
        assert_eq!(out, [560.0, 577.0, 509.0, 526.0, 543.0]);
        // Nearer the foot still, the countdown goes over it.
        let out = spread(&[(570.0, LAST), (570.0, UNDER), (560.0, 0)], 0.0, 578.0, 17.0);
        assert_eq!(out, [570.0, 553.0, 536.0]);
        // Alone, or clear of the others, a badge stands at its price.
        assert_eq!(spread(&[(3.0, 0), (100.0, LAST), (130.0, 0), (575.0, 0)], 0.0, 578.0, 17.0), [3.0, 100.0, 130.0, 575.0]);
        assert_eq!(spread(&[(570.0, 0), (572.0, 0)], 0.0, 578.0, 17.0), [561.0, 578.0], "no last price in sight");
    }

    #[test]
    fn whatever_the_prices_none_lies_over_another_and_the_last_never_goes() {
        let mut seed = 7u32;
        let mut next = |n: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) % n
        };
        for _ in 0..5_000 {
            let n = next(14) as usize;
            let mut at: Vec<(f32, u8)> = (0..n).map(|_| (next(301) as f32, 0)).collect();
            let last = next(3) > 0;
            if last {
                let y = next(301) as f32;
                at.extend([(y, LAST), (y, UNDER)]);
            }
            let out = spread(&at, 0.0, 300.0, 17.0);
            assert!(apart(&out, 17.0), "{at:?} {out:?}");
            assert!(out.iter().all(|y| y.is_nan() || (0.0..=300.0).contains(y)), "{at:?} {out:?}");
            if last {
                assert_eq!(out[n], at[n].0);
                assert!(out[n + 1].is_finite());
            }
            if at.len() <= 6 {
                assert!(last || out.iter().all(|y| y.is_finite()), "room for all: {at:?} {out:?}");
            }
        }
    }
}
