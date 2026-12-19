//! tradoor-quality — the setup-quality score: how often setups like this one
//! worked before.
//!
//! - [`dataset`]: every stock on a long-bias screener list, every day since
//!   2020, point in time from Edge Lab's lists; one event per (stock, day, screen).
//! - [`label`]: the triple barrier from the next session's open: +2 ATR before
//!   −1 ATR within 10 sessions (the low first when a day spans both).
//! - [`features`]: RS, relative volume, pocket pivots, base tightness, the
//!   52-week high, the averages, growth, industry strength, the market regime,
//!   volatility, the gap, the screens it is on, the screen's own record.
//! - [`gbdt`]: small deterministic gradient-boosted trees (histogram splits,
//!   logloss, weights, missing values) with per-feature contributions.
//! - [`cv`]: uniqueness weights and purged, embargoed walk-forward folds.
//! - [`calibrate`]: isotonic calibration, AUC, the reliability table.
//! - [`model`]: training, the honest check (AUC, lift, the Quality filter with
//!   Edge Lab's costs, a verdict in plain words) and scoring.
//! - [`explain`]: a score's reasons in plain words.
//!
//! The design and how to read it: docs/design/setup-quality.md.
#![forbid(unsafe_code)]

pub mod calibrate;
pub mod cv;
pub mod dataset;
pub mod explain;
pub mod features;
pub mod gbdt;
pub mod label;
pub mod model;

pub use dataset::{Build, Dataset, Event, Regime};
pub use model::{Model, Options, Report, Scored, VERSION, train};
