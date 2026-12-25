//! The trading calendar.

use std::collections::HashMap;

use crate::data::Day;

/// The trading days, from NIFTY 50's bars (or every stock's, when NIFTY has none).
#[derive(Clone, Debug, Default)]
pub struct Calendar {
    pub days: Vec<Day>,
    index: HashMap<Day, usize>,
}

impl Calendar {
    pub fn new(mut days: Vec<Day>) -> Self {
        days.sort_unstable();
        days.dedup();
        let index = days.iter().enumerate().map(|(i, d)| (*d, i)).collect();
        Self { days, index }
    }

    pub fn pos(&self, day: Day) -> Option<usize> {
        self.index.get(&day).copied()
    }
}
