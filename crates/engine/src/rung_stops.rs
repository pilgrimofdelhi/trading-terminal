//! One stop order per filled rung of a scale-in ladder (docs/design/entries.md).
//!
//! A ladder's rungs are entry orders of one position. Each rung that fills
//! gets its own stop order at the position's one stop price, for exactly that
//! rung's shares; an unfilled rung has none. The server keeps a [`RungLot`]
//! per filled rung (in fill order) and asks [`split`] how the position's stop
//! quantity is shared out among them. Pure: no orders here.
//!
//! The rule when the stop must cover fewer shares than are held (a target
//! about to sell, the owner's partial exit) and when shares are sold outside
//! a rung's own stop: **last in, first out**. The most recently filled rung's
//! shares are the latest bought, so its stop is cut (and its shares counted
//! sold) first; the earliest rung keeps its stop longest.

use serde::{Deserialize, Serialize};

/// A filled rung's shares: how many it bought and how many are still held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RungLot {
    /// The rung (1 is the ladder's top).
    pub rung: u32,
    /// Shares the rung bought.
    pub filled: u32,
    /// Of those, still held.
    pub held: u32,
}

/// Shares still held over every lot.
pub fn held(lots: &[RungLot]) -> u32 {
    lots.iter().map(|l| l.held).sum()
}

/// A rung's fill: a new lot, last; or, for a rung already filled in part, its lot grows.
pub fn add_fill(lots: &mut Vec<RungLot>, rung: u32, qty: u32) {
    if qty == 0 {
        return;
    }
    match lots.iter_mut().find(|l| l.rung == rung) {
        Some(l) => {
            l.filled += qty;
            l.held += qty;
        }
        None => lots.push(RungLot {
            rung,
            filled: qty,
            held: qty,
        }),
    }
}

/// `qty` shares sold outside a rung's own stop (a target, an exit, a cut):
/// taken from the most recently filled lot first. Answers what no lot held.
pub fn sell_lifo(lots: &mut [RungLot], qty: u32) -> u32 {
    let mut left = qty;
    for l in lots.iter_mut().rev() {
        let q = left.min(l.held);
        l.held -= q;
        left -= q;
        if left == 0 {
            break;
        }
    }
    left
}

/// Rung `rung`'s own stop sold `qty`: from its lot; anything over what it
/// held (never, normally) from the others, last in first out.
pub fn sold_by_stop(lots: &mut [RungLot], rung: u32, qty: u32) -> u32 {
    let mut left = qty;
    if let Some(l) = lots.iter_mut().find(|l| l.rung == rung) {
        let q = left.min(l.held);
        l.held -= q;
        left -= q;
    }
    sell_lifo(lots, left)
}

/// The lots brought down to `held` shares (what the position holds now), last in first out.
pub fn fit(lots: &mut [RungLot], held_now: u32) {
    let over = held(lots).saturating_sub(held_now);
    sell_lifo(lots, over);
}

/// The stop quantity `qty` shared out as one stop per lot, in fill order:
/// `(rung, shares)` for each lot still holding shares. Each lot's stop covers
/// at most what it holds; when `qty` is less than is held, the most recently
/// filled lots are cut first (to 0: no stop for that rung). Never more than
/// is held in all.
pub fn split(lots: &[RungLot], qty: u32) -> Vec<(u32, u32)> {
    let mut left = qty;
    lots.iter()
        .filter(|l| l.held > 0)
        .map(|l| {
            let q = left.min(l.held);
            left -= q;
            (l.rung, q)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lots(v: &[(u32, u32)]) -> Vec<RungLot> {
        let mut out = Vec::new();
        for &(rung, q) in v {
            add_fill(&mut out, rung, q);
        }
        out
    }

    fn held_of(l: &[RungLot]) -> Vec<(u32, u32)> {
        l.iter().map(|x| (x.rung, x.held)).collect()
    }

    #[test]
    fn each_fill_is_a_lot_in_fill_order_and_a_part_fill_grows_its_own() {
        let mut l = lots(&[(1, 20), (3, 20)]);
        add_fill(&mut l, 2, 10);
        add_fill(&mut l, 2, 10);
        add_fill(&mut l, 4, 0);
        assert_eq!(held_of(&l), [(1, 20), (3, 20), (2, 20)]);
        assert_eq!(l[2].filled, 20);
        assert_eq!(held(&l), 60);
    }

    #[test]
    fn the_stop_is_one_order_per_lot_cut_last_in_first_out() {
        let l = lots(&[(1, 20), (2, 20), (3, 20)]);
        assert_eq!(split(&l, 60), [(1, 20), (2, 20), (3, 20)]);
        // A target is to sell 30: the stops cover the other 30, the latest rung's cut first.
        assert_eq!(split(&l, 30), [(1, 20), (2, 10), (3, 0)]);
        assert_eq!(split(&l, 0), [(1, 0), (2, 0), (3, 0)]);
        // Never more than is held.
        assert_eq!(split(&l, 90), [(1, 20), (2, 20), (3, 20)]);
    }

    #[test]
    fn sales_come_off_the_latest_lot_and_a_rung_s_stop_off_its_own() {
        let mut l = lots(&[(1, 20), (2, 20), (3, 20)]);
        assert_eq!(sell_lifo(&mut l, 30), 0);
        assert_eq!(held_of(&l), [(1, 20), (2, 10), (3, 0)]);
        // A lot with nothing held has no stop.
        assert_eq!(split(&l, 30), [(1, 20), (2, 10)]);
        assert_eq!(sold_by_stop(&mut l, 1, 20), 0);
        assert_eq!(held_of(&l), [(1, 0), (2, 10), (3, 0)]);
        assert_eq!(sold_by_stop(&mut l, 2, 15), 5);
        assert_eq!(held(&l), 0);
    }

    #[test]
    fn fit_brings_the_lots_down_to_what_is_held() {
        let mut l = lots(&[(1, 20), (2, 20), (3, 20)]);
        fit(&mut l, 45);
        assert_eq!(held_of(&l), [(1, 20), (2, 20), (3, 5)]);
        fit(&mut l, 50);
        assert_eq!(held(&l), 45, "fit never adds shares");
        fit(&mut l, 0);
        assert_eq!(held(&l), 0);
    }
}
