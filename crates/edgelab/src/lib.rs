//! Edge Lab: what the owner's ideas would have made on the history this server
//! keeps, costs included, and one of them followed on days to come. Pure logic
//! over a data source: no I/O of its own, no clock, no broker.
//!
//! - [`run::run`]: a configuration ([`RunConfig`]) in, a [`RunResult`] out: buying
//!   in parts, my entry and exit ([`plans`]) or the momentum portfolio
//!   ([`momentum`]). Those tried and taken out: docs/edgelab/what-was-tried.md.
//! - [`plans::track`]: paper tracking, forward only.
//! - [`exits`], [`building`], [`uptrends`], [`rsi_weeks`]: Holdings → Analytics' exit test.
//! - [`lists`]: the live screens' lists day by day, for the setup quality (crates/quality).
//! - [`stats`]: the resampling, and the correction for many looks.
//! - [`synth`]: a synthetic market for tests.
#![forbid(unsafe_code)]

pub mod building;
pub mod config;
pub mod data;
pub mod exits;
pub mod lists;
pub mod momentum;
pub mod plans;
pub mod prepare;
pub mod rsi_weeks;
pub mod run;
pub mod stats;
pub mod synth;
pub mod uptrends;

pub use config::RunConfig;
pub use data::{DataSource, Day, DayBar, Quarter, StockInfo};
pub use run::{Progress, RunError, RunResult, run};

#[cfg(test)]
mod tests;
