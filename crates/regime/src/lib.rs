//! The market regime gauge.
//!
//! - [`hmm`]: a Gaussian hidden Markov model with a diagonal covariance, fitted
//!   by Baum-Welch (EM) from several starts, the best likelihood kept.
//! - [`model`]: the daily inputs (NIFTY 50's return, volatility and 200-day
//!   average; the share of stocks above their 50- and 200-day averages, new
//!   highs less lows, advancers less decliners), the walk-forward refits (one
//!   at each month's end, on every day up to it), the forward-filtered
//!   probabilities only (never the smoothed ones, which look ahead), an
//!   out-of-sample check, and the report the page shows.
//!
//! The states are named by a fixed sort on their mean return less their
//! volatility, so the labels cannot swap from one fit to the next.

pub mod hmm;
pub mod model;

pub use hmm::{FitOptions, Hmm};
pub use model::{Day, Fit, Options, Report, build};
