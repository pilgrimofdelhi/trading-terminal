//! A run: a configuration in, a result out, by what it tests.

use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

use crate::config::{Mode, RunConfig};
use crate::data::DataSource;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// `prepare`, `simulate` and `done` of the momentum portfolio; the studies' `delisted`, `setups`, `mysetups`, `parts`
    /// and `myaccount`; the Winners study's `winfind`, `winread` and `winjudge`.
    pub phase: String,
    pub done: usize,
    pub total: usize,
    /// The day being simulated.
    pub day: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DataUsed {
    /// Companies read.
    pub stocks: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunResult {
    pub mode: Mode,
    pub setup: String,
    pub setup_name: String,
    pub from: Option<String>,
    pub to: Option<String>,
    pub days: usize,
    pub data: DataUsed,
    /// The assumptions this run made, in plain words.
    pub notes: Vec<String>,
    /// What makes this run's figures less trustworthy than they look (shown above the results).
    #[serde(default)]
    pub warnings: Vec<String>,
    /// The momentum mode's portfolios and benchmark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub momentum: Option<crate::momentum::MomentumResult>,
    /// My entry and exit's answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_plan: Option<crate::plans::setups::SetupsResult>,
    /// The Winners study's answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub winners: Option<crate::plans::winners::WinnersResult>,
    /// Buying in parts's answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<crate::plans::parts::PartsResult>,
}

#[derive(Debug, PartialEq)]
pub enum RunError {
    Cancelled,
    Invalid(String),
    NoData(String),
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunError::Cancelled => f.write_str("cancelled"),
            RunError::Invalid(e) | RunError::NoData(e) => f.write_str(e),
        }
    }
}

/// Runs `cfg` over `src` in its mode. `progress` is called often; `cancel` is read between stocks and sessions.
pub fn run(src: &dyn DataSource, cfg: &RunConfig, cancel: &AtomicBool, progress: &dyn Fn(Progress)) -> Result<RunResult, RunError> {
    cfg.validate().map_err(RunError::Invalid)?;
    match cfg.mode {
        Mode::Parts => crate::plans::parts::run(src, cfg, cancel, progress),
        Mode::EntryPlan => crate::plans::setups::run(src, cfg, cancel, progress),
        Mode::Winners => crate::plans::winners::run(src, cfg, cancel, progress),
        Mode::Momentum => crate::momentum::run(src, cfg, cancel, progress),
    }
}
