//! The trade journal: Stonky's automatic journal of paper and Dhan trades
//! (`auto`, Phase D), which the top bar's **Journal** opens.
//!
//! The chart-drawn crypto journal that lived here before (every long or short
//! position drawn on a chart kept as a trade, trades added by hand, the weekly
//! reviews) is gone, its tables (`journal_trade`, `journal_review`) dropped by
//! V65 (docs/phase-d/design.md, "Top bar and journal").

/// Stonky's automatic trade journal of paper and Dhan trades (Phase D).
pub mod auto;
