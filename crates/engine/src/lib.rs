//! tradoor-engine — Stonky's trade rules (docs/trading-rulebook.md) as pure logic.
//!
//! Everything here is deterministic: no I/O, no async, no clock and no broker.
//! Time comes in as epoch milliseconds UTC (`now_ms`), prices and indicator
//! values come in as numbers, and what should happen comes out as data:
//! [`Action`]s for the server to carry out on the paper broker and
//! [`JournalEvent`]s for it to append to the day's journal. The design is
//! docs/phase-c/design.md.
//!
//! The order the server calls things in:
//!
//! - **Settings.** [`Settings::validate`] on every `PUT /api/trade/settings`.
//! - **Each tick** of a plan item with no open position: [`entry::evaluate_tick`]
//!   for its `waiting`/`armed`/`skipped` status (never a signal).
//! - **Each completed 5-min bar** of a plan item: [`entry::evaluate_bar`]; on an
//!   [`EntrySignal`], [`sizing::prepare_entry`] sizes it and runs the risk book's
//!   checks, giving an [`OrderPlan`] (a ticket, or [`OrderPlan::place_action`]
//!   in auto mode) or a [`Blocked`] reason.
//! - **The entry fill:** [`Position::open`] (places the broker-side SL-limit).
//! - **Each tick** of an open position: [`Position::on_tick`] (stop hit and gap
//!   handling, the partial and the move to breakeven).
//! - **Each completed 5-min bar** of an open position: update its
//!   [`indicators::Trail5m`], then [`Position::on_bar`] with the trail level.
//! - **An exit plan** asked for with a manual order ([`exit_plan`]):
//!   [`ExitPlanSpec::expanded`] and [`ExitPlanSpec::plan`] when it is asked
//!   for, [`Position::attach_plan`] at the entry fill; [`Position::on_tick`]
//!   and [`Position::on_bar`] then run its targets, breakeven and trail in
//!   place of the rulebook's partial and trail, and [`Position::on_time`]
//!   (each second) its time of day.
//! - **Each fill** of a stop, partial or exit order: [`Position::on_fill`], then
//!   [`RiskBook::add_realised`] with the outcome's realised P&L.
//! - **`reviewAt` (15:00):** [`review::review`] per open MIS position; on carry,
//!   [`Position::carry`]. **`squareOff` (15:15):** [`Position::exit`] with
//!   [`ExitReason::SquareOff`] for every MIS position not carried. A carry
//!   asks for [`Action::SwitchToMtf`] (sell the intraday shares, buy the kept
//!   ones back as MTF); its two fills go to [`Position::switched_to_mtf`].
//! - **A swing item's entry** is bought as MTF when the stock is MTF-eligible
//!   ([`ItemProduct::entry_product`]), sized at its MTF leverage.
//! - **Each new session's open:** [`Position::on_session_open`] for every MTF
//!   position (re-places the day's stop, or exits on a gap below it).
//! - **Any time:** [`RiskBook::snapshot`] for `GET /api/trade/risk`.
#![forbid(unsafe_code)]

pub mod action;
pub mod charges;
pub mod entry;
pub mod exit_plan;
pub mod indicators;
pub mod journal;
pub mod ladder;
pub mod position;
pub mod price;
pub mod review;
pub mod risk;
pub mod rung_stops;
pub mod settings;
pub mod sizing;
pub mod strength;

pub use action::{Action, OrderRole, Outcome};
pub use entry::{EntryEval, EntryInput, EntrySignal, ItemMode, ItemProduct, ItemStatus};
pub use exit_plan::{Dir, ExitPlan, ExitPlanSpec, PlanContext, Preset, TargetSpec, TimeExitSpec, TrailKind, TrailSpec};
pub use indicators::{Atr, Ema, Rma, Sma, Trail5m};
pub use journal::{JournalEvent, PlanTarget, StopMoveWhy};
pub use position::{ExitReason, PendingExit, Position, PositionStatus, Product};
pub use review::{DecidedBy, ReviewChecks, ReviewDecision, ReviewInput};
pub use risk::{BlockKind, Blocked, GapLoss, RiskBook, RiskSnapshot};
pub use settings::{HhMm, Mode, Settings, SettingsError};
pub use sizing::{OrderPlan, Regime, RegimeApplied, RegimeState, SizeCap, SizingInput, StopBasis, regime_qty};
