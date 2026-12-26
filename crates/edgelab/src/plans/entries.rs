//! A close something was seen on, whether a stock trades enough to be read, and
//! the number chance is made of.
//!
//! There is no floor on a stock's price: the prices here are adjusted for later
//! splits, and a floor on them would leave out just the stocks that rose enough
//! to be split.

use super::trade::Path;
use crate::data::Day;

/// The least traded a day, ₹.
const VALUE: f64 = 1e8;

/// A close a setup was seen on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Signal {
    pub stock: u32,
    pub entry: u8,
    /// The stock's bar, and its day.
    pub bar: u32,
    pub day: Day,
}

impl Signal {
    pub(super) fn at(stock: u32, entry: u8, bar: u32, day: Day) -> Self {
        Self { stock, entry, bar, day }
    }
}

pub fn liquid(p: &Path, i: usize) -> bool {
    p.value(i).is_some_and(|v| v >= VALUE)
}

/// A number for a stock on a session, the same every run, that nothing about the stock shows in.
pub(super) fn draw(symbol: &str, session: usize) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in symbol.bytes().chain((session as u64).to_le_bytes()) {
        h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
    }
    h ^= h >> 32;
    h = h.wrapping_mul(0xd6e8_feb8_6659_fd93);
    h ^ (h >> 32)
}
