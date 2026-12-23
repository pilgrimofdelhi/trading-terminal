//! tradoor-edgelab — Edge Lab: does a setup make money after costs, on
//! history, with the rules the live engine trades by?
//!
//! A run replays the trading rulebook's setups (docs/trading-rulebook.md) over
//! the daily and 5-min bars a [`DataSource`] holds. Nothing about the rules is
//! re-implemented here: the entry is `tradoor_engine::entry::evaluate_bar`,
//! sizing and the risk book's limits are `tradoor_engine::sizing` and
//! `tradoor_engine::risk`, every position is a `tradoor_engine::Position`
//! (stop, +4% partial, breakeven, 5-min trail, the 15:00 review's carry and
//! MTF mornings) and costs are the journal's `tradoor_engine::charges`. What
//! this crate adds is the market a live session would have seen, a broker that
//! fills the engine's orders against historical bars ([`sim`]), and the
//! statistics ([`stats`]). The design, its assumptions and its biases are in
//! docs/edgelab/design.md.
//!
//! - [`run::run`]: a configuration ([`RunConfig`]) in, a [`RunResult`] out.
//! - [`today::today`]: the A+ list for the next session.
//! - [`synth`]: a synthetic market for tests.
#![forbid(unsafe_code)]

pub mod cases;
pub mod config;
pub mod data;
pub mod building;
pub mod exits;
pub mod fundamentals;
pub mod lists;
pub mod matrix;
pub mod momentum;
pub mod plans;
pub mod prepare;
pub mod rsi_weeks;
pub mod uptrends;
pub mod run;
pub mod setup;
pub mod shortlist;
pub mod sim;
pub mod stats;
pub mod strongest;
pub mod swing;
pub mod synth;
pub mod today;

pub use config::{Filter, RunConfig, Variant, growth_variants};
pub use data::{DataSource, Day, DayBar, Quarter, StockInfo};
pub use run::{Progress, RunError, RunResult, VariantResult, run};
pub use today::{TodayList, today};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_v2;
