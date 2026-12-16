//! Setups: how a stock gets in. A setup says, from what is known before the
//! open, whether a stock could trigger today (a cheap prefilter on daily
//! bars) and, at each completed 5-min bar, whether it does. Stops, sizing,
//! risk and exits are the rulebook's for every setup (tradoor-engine), so a
//! new setup is only these two answers.

use serde::Serialize;
use tradoor_core::Candle;
use tradoor_engine::entry::{self, EntryEval, EntryInput};
use tradoor_engine::Settings;

use crate::config::{Filter, Variant, growth_variants};

/// What is known of a stock before a session opens, and the session's own
/// daily bar for the prefilter only (an upper bound on what can happen: the
/// prefilter may only drop days on which the setup cannot trigger).
#[derive(Clone, Copy, Debug)]
pub struct DayCtx {
    pub pdh: f64,
    pub prev_low: f64,
    pub prev_close: f64,
    /// The session's own high and low (prefilter only).
    pub high: f64,
    pub low: f64,
}

pub trait Setup: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn describe(&self) -> &'static str;
    /// Could it trigger today? Must never drop a day it would trigger on.
    fn could_trigger(&self, s: &Settings, d: &DayCtx) -> bool;
    /// At a completed 5-min bar.
    fn on_bar(&self, s: &Settings, input: &EntryInput, bar: &Candle) -> EntryEval;
}

pub const PDH_BREAKOUT: &str = "pdh-breakout";

/// S1, the rulebook's entry: a 5-min close above the previous day's high
/// with time-of-day RVol ≥ `rvolMin`, inside the window, not more than
/// `maxAbovePdhPct` above PDH; one re-entry after a stop-out
/// (`tradoor_engine::entry::evaluate_bar`, the live engine's own function).
pub struct PdhBreakout;

impl Setup for PdhBreakout {
    fn id(&self) -> &'static str {
        PDH_BREAKOUT
    }

    fn name(&self) -> &'static str {
        "S1 · PDH breakout"
    }

    fn describe(&self) -> &'static str {
        "The rulebook's entry: price crosses the previous day's high, a 5-min candle closes above it with time-of-day RVol ≥ 2, 09:15–14:00, not more than 3% above PDH. Stop, size, partial at +4%, breakeven, 5-min trail and the 15:15 square-off are the live engine's."
    }

    fn could_trigger(&self, s: &Settings, d: &DayCtx) -> bool {
        // A 5-min close above PDH needs the day's high above it; an entry within
        // maxAbovePdhPct needs some price below PDH × (1 + max).
        d.pdh > 0.0 && d.high > d.pdh && d.low < d.pdh * (1.0 + s.max_above_pdh_pct / 100.0)
    }

    fn on_bar(&self, s: &Settings, input: &EntryInput, bar: &Candle) -> EntryEval {
        entry::evaluate_bar(s, input, bar)
    }
}

pub static SETUPS: [&dyn Setup; 1] = [&PdhBreakout];

pub fn setup_of(id: &str) -> Option<&'static dyn Setup> {
    SETUPS.iter().copied().find(|s| s.id() == id)
}

/// `GET /api/edgelab/setups`: each setup, the filters a variant may add and the presets.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub presets: Vec<Variant>,
}

pub fn catalogue() -> serde_json::Value {
    let setups: Vec<SetupInfo> = SETUPS.iter().map(|s| SetupInfo { id: s.id(), name: s.name(), description: s.describe(), presets: growth_variants(25.0) }).collect();
    let filters = [
        Filter::SalesYoy { min_pct: 25.0 },
        Filter::ProfitYoy { min_pct: 25.0 },
        Filter::NiftyAboveSma,
        Filter::NiftyNotDown { max_drop_pct: 1.0 },
        Filter::Breadth { min_pct: 50.0 },
        Filter::RelStrength { sector_leading: true },
    ];
    serde_json::json!({
        "setups": setups,
        "filters": filters.iter().map(|f| serde_json::json!({ "filter": f, "label": f.label(), "fundamentals": f.needs_fundamentals() })).collect::<Vec<_>>(),
    })
}
