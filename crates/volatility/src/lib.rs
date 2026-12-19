//! Volatility forecasts for NSE stocks: how far a stock normally moves in a
//! day, worked out each evening for the next session.
//!
//! - [`estimate`]: each day's variance. The **realised variance** of the
//!   session from its 5-minute bars (the sum of the squared 5-minute log
//!   returns: the first bar's open to its close, then close to close), plus
//!   the **overnight** return squared (the open against the day before's
//!   close), so a day's variance covers close to close as a trader holding
//!   overnight lives it. A day with too few 5-minute bars (fewer than
//!   [`estimate::MIN_BARS`] of the session's 75) falls back to the
//!   **Garman–Klass** range estimator of the daily bar, plus the same
//!   overnight term, scaled to the stock's own 5-minute days where it has
//!   enough of both ([`estimate::range_scale`]).
//! - [`har`]: the **HAR** model (Corsi 2009) in logs. Tomorrow's log variance
//!   is a line in today's, the last week's and the last month's (5 and 22
//!   sessions): `ln v[t+h] = b0 + bd ln v[t] + bw ln mean5 + bm ln mean22`,
//!   fitted by least squares per stock on a rolling window (about two years),
//!   one fit for the next day and one for the mean of the next five. The log
//!   form keeps a single wild day from steering the fit, and the forecast is
//!   brought back to a variance with the lognormal correction
//!   `exp(fit + s²/2)`. A stock with a short history is **shrunk** toward a
//!   fit pooled over the liquid stocks: its slopes weigh `n / (n + κ)` of its
//!   own, the rest the pool's, and its intercept is set so the model's mean
//!   is the stock's own mean.
//! - [`outlook`]: what the page shows: the forecast 1- and 5-day σ, the ±1σ
//!   band in rupees, the last day's move as a multiple of the forecast for
//!   it, and where today's forecast sits in its own last year.
//! - [`validate`]: an honest out-of-sample comparison against ATR(14) and the
//!   20-day standard deviation, on QLIKE and MSE.
//!
//! Pure maths: no I/O, no clock.

pub mod estimate;
pub mod har;
pub mod outlook;
pub mod validate;

pub use estimate::{DayObs, DayVar};
pub use har::{HarFit, Sums};
pub use outlook::{Level, Outlook};
pub use validate::{Config, Validation};
