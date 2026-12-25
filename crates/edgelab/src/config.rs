//! A run's configuration: the setup, its variants (filter sets), the period,
//! the rulebook settings (the Trade Plan's, by default) and the backtest's own
//! assumptions (slippage, liquidity, carry, the out-of-sample share).

use serde::{Deserialize, Serialize};
use tradoor_engine::Settings;
use tradoor_engine::charges::ChargesModel;

use crate::data::{Day, parse_day};

/// One filter a variant adds on top of its setup's rules. All are judged
/// point in time: with what was known before the bar or the day they decide.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Filter {
    /// The latest usable quarter's sales at least this much above the same quarter a year before.
    #[serde(rename_all = "camelCase")]
    SalesYoy { min_pct: f64 },
    /// The same for net profit (a year-ago profit of zero or less fails: growth is undefined).
    #[serde(rename_all = "camelCase")]
    ProfitYoy { min_pct: f64 },
    /// NIFTY 50's previous close above its `marketSma`-day average (the 15:00 review's market check).
    NiftyAboveSma,
    /// NIFTY 50 not down more than this at the trigger bar's close (from its 5-min bars; without them, at its open).
    #[serde(rename_all = "camelCase")]
    NiftyNotDown { max_drop_pct: f64 },
    /// At least this share of the universe above its 50-day average at the previous close.
    #[serde(rename_all = "camelCase")]
    Breadth { min_pct: f64 },
    /// The stock's 3-month return above NIFTY 50's; with `sectorLeading`, its sector's average too.
    #[serde(rename_all = "camelCase")]
    RelStrength { sector_leading: bool },
}

impl Filter {
    pub fn label(&self) -> String {
        match self {
            Filter::SalesYoy { min_pct } => format!("Sales YoY > {min_pct}%"),
            Filter::ProfitYoy { min_pct } => format!("Net profit YoY > {min_pct}%"),
            Filter::NiftyAboveSma => "NIFTY above its average".into(),
            Filter::NiftyNotDown { max_drop_pct } => format!("NIFTY not down > {max_drop_pct}%"),
            Filter::Breadth { min_pct } => format!("Breadth ≥ {min_pct}%"),
            Filter::RelStrength { sector_leading: true } => "RS > NIFTY, sector leading".into(),
            Filter::RelStrength { sector_leading: false } => "RS > NIFTY".into(),
        }
    }

    /// Whether it needs quarterly results (so companies without them are left out).
    pub fn needs_fundamentals(&self) -> bool {
        matches!(self, Filter::SalesYoy { .. } | Filter::ProfitYoy { .. })
    }

    fn check(&self) -> Result<(), String> {
        let ok = |v: f64, lo: f64, hi: f64| v.is_finite() && (lo..=hi).contains(&v);
        let fine = match self {
            Filter::SalesYoy { min_pct } | Filter::ProfitYoy { min_pct } => ok(*min_pct, -100.0, 10_000.0),
            Filter::NiftyNotDown { max_drop_pct } => ok(*max_drop_pct, 0.0, 100.0),
            Filter::Breadth { min_pct } => ok(*min_pct, 0.0, 100.0),
            Filter::NiftyAboveSma | Filter::RelStrength { .. } => true,
        };
        if fine { Ok(()) } else { Err(format!("filter {} is out of range", self.label())) }
    }
}

/// A setup with a set of filters: what one column of a comparison is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Variant {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub filters: Vec<Filter>,
}

impl Variant {
    pub fn needs_fundamentals(&self) -> bool {
        self.filters.iter().any(Filter::needs_fundamentals)
    }
}

/// The owner's three growth variants: (a) none, (b) sales, (c) sales and net profit.
pub fn growth_variants(min_pct: f64) -> Vec<Variant> {
    vec![
        Variant { id: "a".into(), label: "S1 (no growth filter)".into(), filters: vec![] },
        Variant { id: "b".into(), label: format!("S1 + sales YoY > {min_pct}%"), filters: vec![Filter::SalesYoy { min_pct }] },
        Variant { id: "c".into(), label: format!("S1 + growth (sales and profit YoY > {min_pct}%)"), filters: vec![Filter::SalesYoy { min_pct }, Filter::ProfitYoy { min_pct }] },
    ]
}

/// The most variants one run may compare.
pub const MAX_VARIANTS: usize = 6;

/// What a run tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    /// A setup and its variants on every liquid stock (the first Edge Lab).
    #[default]
    Universe,
    /// Every screen chosen as a daily shortlist, point in time, crossed with every entry model chosen: each pair its own book.
    Shortlists,
    /// A cross-sectional momentum portfolio on daily bars against NIFTY.
    Momentum,
    /// Entries, exits and ways to build a swing position on every company ([`crate::plans`]).
    Plans,
    /// The owner's own exit on strong stocks in an uptrend ([`crate::plans::mine`]).
    ExitPlan,
    /// The owner's setups with his exits ([`crate::plans::setups`]).
    EntryPlan,
    /// The owner's position in parts behind one stop ([`crate::plans::parts`]).
    Parts,
}

/// Where an opening-range breakout's stop goes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum OrbStop {
    /// The opening range's low.
    OrLow,
    /// A fraction of the daily ATR(14) below the entry (Zarattini, Barbon & Aziz use 10%).
    #[serde(rename_all = "camelCase")]
    AtrFrac { frac: f64 },
}

/// What makes a dip in a strong stock.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DipTrigger {
    /// This many lower closes in a row.
    DownDays { n: u32 },
    /// RSI(2) of the closes under this (Connors).
    Rsi2 { below: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DipEntry {
    /// At the next session's open.
    Open,
    /// A buy limit this many percent under the signal day's close, for the next session only.
    LimitBelow { pct: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DipStop {
    /// Under the lowest low of the last three sessions up to the signal.
    PullbackLow,
    /// This many daily ATR(14) under the entry.
    Atr { mult: f64 },
}

/// An entry model: how a stock on a list gets in. Each runs with every shortlist chosen (or the whole universe).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Model {
    /// S1, the rulebook's: a 5-min close above the previous day's high with RVol ≥ 2, its stop and size.
    Pdh,
    /// An opening-range breakout on the stocks in play (Zarattini, Barbon & Aziz 2024).
    #[serde(rename_all = "camelCase")]
    Orb {
        /// The opening range: the first 5, 15 or 30 minutes.
        minutes: u32,
        /// In play: the list's this many with the highest opening-range volume against its 14-session average.
        top_k: u32,
        /// Only when the opening range closed up.
        require_up: bool,
        stop: OrbStop,
    },
    /// Buy the dip in a strong stock: a pullback above the 50-day average, held a few days as delivery.
    #[serde(rename_all = "camelCase")]
    Dip {
        trigger: DipTrigger,
        entry: DipEntry,
        stop: DipStop,
        /// Out at the next open after a close above this many days' average close.
        exit_ma: u32,
        /// Out at the next open after this many sessions held.
        max_days: u32,
        /// Bought on margin (MTF, interest charged) instead of cash (CNC).
        mtf: bool,
    },
}

/// How an intraday model's trade comes off (the dip model has its own exits).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ExitVariant {
    /// 50% at +4%, the stop to breakeven, the rest on the 5-min EMA − ATR trail; 15:15 square-off.
    Rulebook,
    /// Only the stop, then the 15:15 square-off.
    HoldClose,
    /// The 5-min EMA − ATR trail from the entry, no partial, no breakeven.
    TrailOnly,
    /// The same trail, further away: EMA − this many 5-min ATRs.
    #[serde(rename_all = "camelCase")]
    WideTrail { atr_mult: f64 },
}

impl ExitVariant {
    pub fn id(&self) -> String {
        match self {
            ExitVariant::Rulebook => "rb".into(),
            ExitVariant::HoldClose => "close".into(),
            ExitVariant::TrailOnly => "trail".into(),
            ExitVariant::WideTrail { atr_mult } => format!("wide{}", (atr_mult * 10.0).round() as i64),
        }
    }

    pub fn label(&self) -> String {
        match self {
            ExitVariant::Rulebook => "rulebook exits".into(),
            ExitVariant::HoldClose => "hold to close".into(),
            ExitVariant::TrailOnly => "trail only".into(),
            ExitVariant::WideTrail { atr_mult } => format!("wide trail {atr_mult}×ATR"),
        }
    }
}

impl Model {
    pub fn is_intraday(&self) -> bool {
        !matches!(self, Model::Dip { .. })
    }

    pub fn check(&self) -> Result<(), String> {
        let ok = |v: f64, lo: f64, hi: f64| v.is_finite() && (lo..=hi).contains(&v);
        match *self {
            Model::Pdh => Ok(()),
            Model::Orb { minutes, top_k, stop, .. } => {
                if !matches!(minutes, 5 | 15 | 30) {
                    return Err("the opening range is 5, 15 or 30 minutes".into());
                }
                if !(1..=200).contains(&top_k) {
                    return Err("stocks in play: 1 to 200".into());
                }
                if let OrbStop::AtrFrac { frac } = stop
                    && !ok(frac, 0.01, 3.0)
                {
                    return Err("the ORB stop's ATR fraction must be 0.01 to 3".into());
                }
                Ok(())
            }
            Model::Dip { trigger, entry, stop, exit_ma, max_days, .. } => {
                match trigger {
                    DipTrigger::DownDays { n } if !(1..=10).contains(&n) => return Err("down days: 1 to 10".into()),
                    DipTrigger::Rsi2 { below } if !ok(below, 1.0, 50.0) => return Err("RSI(2) threshold: 1 to 50".into()),
                    _ => {}
                }
                if let DipEntry::LimitBelow { pct } = entry
                    && !ok(pct, 0.0, 10.0)
                {
                    return Err("the dip's limit: 0% to 10% under the close".into());
                }
                if let DipStop::Atr { mult } = stop
                    && !ok(mult, 0.2, 10.0)
                {
                    return Err("the dip's stop: 0.2 to 10 ATR".into());
                }
                if !(2..=50).contains(&exit_ma) || !(1..=60).contains(&max_days) {
                    return Err("the dip's exit average 2 to 50 days, its time stop 1 to 60 sessions".into());
                }
                Ok(())
            }
        }
    }
}

/// How an intraday bar that reaches both the stop and something better is resolved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FillRule {
    /// The bar's colour decides its path: up (or flat) bars open → low → high → close, down bars
    /// open → high → low → close. On the entry bar of an up bar the low is taken to come before
    /// the buy-stop's trigger, so it cannot stop the new trade out.
    #[default]
    Default,
    /// Pessimistic: every intraday bar is walked open → (a buy-stop's trigger, when the bar
    /// reaches it) → low → high → close. A stop within the bar's range goes before any target,
    /// and the entry bar's low is taken to come after the entry.
    StopFirst,
}

/// A stress test of the fills: the fill rule and a multiple of the run's slippage.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Stress {
    pub fill: FillRule,
    /// The run's `slippagePct` times this, on every fill that carries slippage (1 to 5).
    pub slippage_mult: f64,
}

impl Default for Stress {
    fn default() -> Self {
        Self { fill: FillRule::Default, slippage_mult: 1.0 }
    }
}

impl Stress {
    /// No stress: the default fills and the run's own slippage.
    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }

    /// The stricter of two: stop first when either says so, the larger slippage multiple.
    pub fn stricter(self, other: Stress) -> Stress {
        Stress { fill: if self.fill == FillRule::StopFirst || other.fill == FillRule::StopFirst { FillRule::StopFirst } else { FillRule::Default }, slippage_mult: self.slippage_mult.max(other.slippage_mult) }
    }

    /// In words (`stop first · 2× slippage`); none when there is no stress.
    pub fn label(&self) -> Option<String> {
        let mut parts = Vec::new();
        if self.fill == FillRule::StopFirst {
            parts.push("stop first".to_string());
        }
        if (self.slippage_mult - 1.0).abs() > 1e-9 {
            parts.push(format!("{}× slippage", self.slippage_mult));
        }
        (!parts.is_empty()).then(|| parts.join(" · "))
    }

    fn check(&self) -> Result<(), String> {
        if self.slippage_mult.is_finite() && (1.0..=5.0).contains(&self.slippage_mult) { Ok(()) } else { Err(format!("the slippage multiple must be 1 to 5 (got {})", self.slippage_mult)) }
    }
}

/// An entry model as a column family of the matrix: its id, a label, and the exits it runs with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSpec {
    pub id: String,
    pub label: String,
    pub model: Model,
    /// Intraday models: one column per exit (none: the rulebook's). The dip model ignores them.
    #[serde(default)]
    pub exits: Vec<ExitVariant>,
    /// This column family's own stress test (the run's applies too: the stricter of the two).
    #[serde(default, skip_serializing_if = "Stress::is_none")]
    pub stress: Stress,
}

impl ModelSpec {
    /// The columns: (column id, the exit; none for the dip).
    pub fn columns(&self) -> Vec<(String, Option<ExitVariant>)> {
        if !self.model.is_intraday() {
            return vec![(self.id.clone(), None)];
        }
        let exits = if self.exits.is_empty() { vec![ExitVariant::Rulebook] } else { self.exits.clone() };
        exits.into_iter().map(|e| (format!("{}.{}", self.id, e.id()), Some(e))).collect()
    }
}

/// The paper-like ORB: 5-minute range, the 20 most in play, a stop 10% of ATR under the entry.
pub const ORB_PAPER: Model = Model::Orb { minutes: 5, top_k: 20, require_up: true, stop: OrbStop::AtrFrac { frac: 0.1 } };
/// The same ORB with the stop under the opening range's low: wider, so costs weigh less on each R.
pub const ORB_RANGE_LOW: Model = Model::Orb { minutes: 5, top_k: 20, require_up: true, stop: OrbStop::OrLow };
/// The dip by default: RSI(2) under 10 above the 50-day, bought at the open, 2 ATR stop, out above the 5-day average or after 10 sessions.
pub const DIP_DEFAULT: Model = Model::Dip { trigger: DipTrigger::Rsi2 { below: 10.0 }, entry: DipEntry::Open, stop: DipStop::Atr { mult: 2.0 }, exit_ma: 5, max_days: 10, mtf: false };

/// The entry models offered, each with its exits (the panel's presets).
pub fn model_presets() -> Vec<ModelSpec> {
    let all_exits = vec![ExitVariant::Rulebook, ExitVariant::HoldClose, ExitVariant::TrailOnly, ExitVariant::WideTrail { atr_mult: 2.0 }];
    let orb_exits = vec![ExitVariant::HoldClose, ExitVariant::Rulebook];
    let orb = |id: &str, label: &str, fill: FillRule, slippage_mult: f64| ModelSpec { id: id.into(), label: label.into(), model: ORB_PAPER, exits: orb_exits.clone(), stress: Stress { fill, slippage_mult } };
    vec![
        ModelSpec { id: "pdh".into(), label: "S1 · PDH breakout".into(), model: Model::Pdh, exits: all_exits.clone(), stress: Stress::default() },
        orb("orb5", "ORB 5m · in play", FillRule::Default, 1.0),
        ModelSpec { id: "orb5low".into(), label: "ORB 5m · range-low stop".into(), model: ORB_RANGE_LOW, exits: orb_exits.clone(), stress: Stress::default() },
        ModelSpec { id: "dip".into(), label: "Dip in a strong stock".into(), model: DIP_DEFAULT, exits: vec![], stress: Stress::default() },
        // The stress tests of the paper's ORB, offered beside it (not chosen by default).
        orb("orb5sf", "ORB 5m · in play · stop first", FillRule::StopFirst, 1.0),
        orb("orb5x2", "ORB 5m · in play · 2× slippage", FillRule::Default, 2.0),
        orb("orb5sfx2", "ORB 5m · in play · stop first, 2× slippage", FillRule::StopFirst, 2.0),
    ]
}

/// The presets chosen by default: those with no stress test of their own.
pub fn default_models() -> Vec<ModelSpec> {
    model_presets().into_iter().filter(|m| m.stress.is_none()).collect()
}

/// The whole liquid universe as a row of the matrix (a list of every stock that passes the liquidity floor).
pub const UNIVERSE_ROW: &str = "universe";

/// Screens bearish by nature: offered, not chosen by default.
pub const BEARISH_SCREENS: [&str; 6] = ["losers", "low52", "death-cross", "burst4-down", "gap-down", "rsi-overbought"];

/// Screens that cannot be tested honestly: they read figures kept only as they are today.
pub const UNTESTABLE_SCREENS: [(&str, &str); 1] = [("quality", "ROE, ROCE and debt are kept only as screener.in shows them today, not as they were")];

/// The shortlist mode's choices.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ShortlistConfig {
    /// Screen ids (tradoor-screens' and `top-picks`), and `universe` for the whole liquid universe.
    pub screens: Vec<String>,
    pub models: Vec<ModelSpec>,
    /// A pair needs this many trades before it can be judged.
    pub min_trades: usize,
    /// The family's error rate for Holm's correction, one-sided (0.05 matches a 90% two-sided interval's lower bound).
    pub family_alpha: f64,
    /// The Trade Plan's "Keep strongest" tested: each screen also runs as this many of its day's strongest names
    /// and as its weakest, by the same score ([`tradoor_engine::strength`]). Old runs: none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strongest: Option<u32>,
}

impl Default for ShortlistConfig {
    fn default() -> Self {
        Self { screens: default_screens(), models: default_models(), min_trades: 50, family_alpha: 0.05, strongest: None }
    }
}

/// The part of a screen's list a row trades.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Part {
    #[default]
    Whole,
    Strongest,
    Weakest,
}

/// A row of the matrix: a screen's list, whole or pruned by strength.
#[derive(Clone, Debug, PartialEq)]
pub struct ListRow {
    /// The screen's id; `{screen}-top30`, `{screen}-low30` when pruned.
    pub id: String,
    /// The screen, by its place in the run's.
    pub screen: usize,
    pub part: Part,
}

impl ShortlistConfig {
    /// The matrix's rows: each screen, and with `strongest` its strongest and weakest beside it.
    pub fn rows(&self) -> Vec<ListRow> {
        let mut out = Vec::new();
        for (screen, id) in self.screens.iter().enumerate() {
            out.push(ListRow { id: id.clone(), screen, part: Part::Whole });
            if let Some(n) = self.strongest {
                out.push(ListRow { id: format!("{id}-top{n}"), screen, part: Part::Strongest });
                out.push(ListRow { id: format!("{id}-low{n}"), screen, part: Part::Weakest });
            }
        }
        out
    }
}

/// Every long-bias screen that can be tested: the default rows.
pub fn default_screens() -> Vec<String> {
    let mut v = vec!["top-picks".to_string()];
    v.extend(tradoor_screens::RULES.iter().map(|r| r.0).filter(|id| !BEARISH_SCREENS.contains(id) && !UNTESTABLE_SCREENS.iter().any(|u| u.0 == *id)).map(str::to_string));
    v
}

/// Every screen a run may choose: Top Picks, the rules, the universe.
pub fn known_screen(id: &str) -> bool {
    id == "top-picks" || id == UNIVERSE_ROW || tradoor_screens::RULES.iter().any(|r| r.0 == id)
}

/// How momentum scores a stock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MomentumScore {
    /// The 12-month return skipping the latest month (Jegadeesh & Titman).
    #[default]
    TwelveOne,
    /// The 6- and 12-month returns over the year's volatility, z-scored and averaged (the Nifty200 Momentum 30 way).
    VolAdjusted,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MomentumConfig {
    pub scores: Vec<MomentumScore>,
    /// Rebalance every this many months, on the month's last session (traded at the next open).
    pub months: u32,
    /// The universe: this many stocks by 6-month average traded value at each rebalance.
    pub universe: usize,
    /// Hold this many, equal weight.
    pub top_n: usize,
    /// A holding is kept while it ranks within this multiple of `topN`.
    pub buffer: f64,
    /// Also run each score with the regime filter: NIFTY above its 200-day average at the rebalance, else cash.
    pub regime: bool,
    /// Slippage a side, percent.
    pub slippage_pct: f64,
    /// The risk-free rate for Sharpe and Sortino, percent a year.
    pub rf_pct: f64,
}

impl Default for MomentumConfig {
    fn default() -> Self {
        Self { scores: vec![MomentumScore::TwelveOne, MomentumScore::VolAdjusted], months: 1, universe: 300, top_n: 25, buffer: 1.5, regime: true, slippage_pct: 0.1, rf_pct: 6.0 }
    }
}

impl MomentumConfig {
    fn check(&self, errs: &mut Vec<String>) {
        if self.scores.is_empty() || self.scores.len() > 2 {
            errs.push("momentum: one or both scores".into());
        }
        if !(1..=12).contains(&self.months) {
            errs.push("momentum: rebalance every 1 to 12 months".into());
        }
        if !(20..=3000).contains(&self.universe) || !(5..=100).contains(&self.top_n) || self.top_n * 2 > self.universe {
            errs.push("momentum: a universe of 20 to 3000, top 5 to 100, and the universe at least twice the top".into());
        }
        if !(self.buffer.is_finite() && (1.0..=3.0).contains(&self.buffer)) {
            errs.push("momentum: the buffer is 1 to 3 times the top".into());
        }
        if !(self.slippage_pct.is_finite() && (0.0..=2.0).contains(&self.slippage_pct)) || !(self.rf_pct.is_finite() && (0.0..=20.0).contains(&self.rf_pct)) {
            errs.push("momentum: slippage 0% to 2%, risk-free 0% to 20%".into());
        }
    }
}

/// The account the swing plans are traded as; everything else of that test is fixed.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PlansConfig {
    pub capital: f64,
    /// Percent of the account lost if a position's first exit is hit.
    pub risk_pct: f64,
}

impl Default for PlansConfig {
    fn default() -> Self {
        Self { capital: 1_000_000.0, risk_pct: 1.0 }
    }
}

impl PlansConfig {
    fn check(&self, errs: &mut Vec<String>) {
        if !(10_000.0..=1e12).contains(&self.capital) || !(0.1..=5.0).contains(&self.risk_pct) {
            errs.push("swing plans: capital from ₹10,000, and 0.1% to 5% risked a position".into());
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RunConfig {
    /// What the run tests; old runs (no mode) are the universe mode.
    pub mode: Mode,
    /// The shortlist mode's screens and entry models.
    pub shortlist: ShortlistConfig,
    /// The momentum portfolio's settings.
    pub momentum: MomentumConfig,
    /// The swing plans' account.
    pub plans: PlansConfig,
    /// A setup's id ([`crate::setup::SETUPS`]).
    pub setup: String,
    /// Run side by side over the same data; at least one.
    pub variants: Vec<Variant>,
    /// `YYYY-MM-DD`, IST; none: the first (last) day the data allows.
    pub from: Option<String>,
    pub to: Option<String>,
    /// The rulebook's settings: capital, risk, stops, exits, review.
    pub settings: Settings,
    /// Entries a day, the whole book (the owner's limit).
    pub max_trades_per_day: u32,
    /// Slippage on every market-like fill, per side, percent of price.
    pub slippage_pct: f64,
    /// The stress test of every book's fills (the fill rule, a multiple of `slippagePct`); a
    /// shortlist model's own stress applies on top of it (the stricter of the two). Old runs: none.
    pub stress: Stress,
    /// Universe: 20-day average traded value (close × volume) at least this, ₹ crore.
    pub min_avg_value_cr: f64,
    /// Universe: previous close at least this, ₹.
    pub min_price: f64,
    /// The price step orders are rounded to.
    pub tick: f64,
    /// Model the 15:00 review's carry to MTF (with the MTF trail on daily bars).
    pub carry: bool,
    /// Whether every stock counts as MTF-eligible (the historical list is not kept).
    pub assume_mtf_eligible: bool,
    pub mis_leverage: f64,
    pub mtf_leverage: f64,
    /// MTF interest a year on the financed part, percent (the paper broker's 15.49%).
    pub mtf_interest_pa: f64,
    /// A quarter's figures are usable this many days after the quarter ends.
    pub fundamentals_lag_days: i64,
    /// The latest share of the period held out as out-of-sample, 0 to 0.9.
    pub oos_fraction: f64,
    /// Bootstrap resamples for the expectancy's confidence interval.
    pub bootstrap: u32,
    /// The charges (the journal's model, `{data}/journal/charges.json` over the defaults).
    pub charges: ChargesModel,
    /// Today's list: a stock is "near" when its close is within this under its trigger.
    pub near_pdh_pct: f64,
}

impl Default for RunConfig {
    fn default() -> Self {
        Self {
            mode: Mode::Universe,
            shortlist: ShortlistConfig::default(),
            momentum: MomentumConfig::default(),
            plans: PlansConfig::default(),
            setup: crate::setup::PDH_BREAKOUT.into(),
            variants: growth_variants(25.0),
            from: None,
            to: None,
            settings: Settings::default(),
            max_trades_per_day: 4,
            slippage_pct: 0.05,
            stress: Stress::default(),
            min_avg_value_cr: 10.0,
            min_price: 50.0,
            tick: 0.05,
            carry: false,
            assume_mtf_eligible: true,
            mis_leverage: 5.0,
            mtf_leverage: 4.0,
            mtf_interest_pa: 15.49,
            fundamentals_lag_days: 60,
            oos_fraction: 0.3,
            bootstrap: 2000,
            charges: ChargesModel::default(),
            near_pdh_pct: 2.0,
        }
    }
}

impl RunConfig {
    /// Every problem, one sentence each.
    pub fn validate(&self) -> Result<(), String> {
        let mut errs = Vec::new();
        if crate::setup::setup_of(&self.setup).is_none() {
            errs.push(format!("no setup called {:?}", self.setup));
        }
        if self.variants.is_empty() || self.variants.len() > MAX_VARIANTS {
            errs.push(format!("1 to {MAX_VARIANTS} variants, not {}", self.variants.len()));
        }
        let mut ids = std::collections::HashSet::new();
        for v in &self.variants {
            if v.id.is_empty() || v.id.len() > 16 || !v.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') || !ids.insert(v.id.clone()) {
                errs.push(format!("variant id {:?} must be 1 to 16 letters, digits or dashes, and unique", v.id));
            }
            if v.label.len() > 80 || v.filters.len() > 8 {
                errs.push(format!("variant {:?}: a label of at most 80 characters and at most 8 filters", v.id));
            }
            for f in &v.filters {
                if let Err(e) = f.check() {
                    errs.push(e);
                }
            }
        }
        let from = self.from.as_deref().map(|d| parse_day(d).ok_or_else(|| format!("from {d:?} is no YYYY-MM-DD date")));
        let to = self.to.as_deref().map(|d| parse_day(d).ok_or_else(|| format!("to {d:?} is no YYYY-MM-DD date")));
        for r in [&from, &to] {
            if let Some(Err(e)) = r {
                errs.push(e.clone());
            }
        }
        if let (Some(Ok(a)), Some(Ok(b))) = (&from, &to)
            && a > b
        {
            errs.push("from must not be after to".into());
        }
        if let Err(e) = self.settings.validate() {
            errs.push(e.to_string());
        }
        let mut range = |name: &str, v: f64, lo: f64, hi: f64| {
            if !(v.is_finite() && (lo..=hi).contains(&v)) {
                errs.push(format!("{name} must be {lo} to {hi} (got {v})"));
            }
        };
        range("slippagePct", self.slippage_pct, 0.0, 2.0);
        range("minAvgValueCr", self.min_avg_value_cr, 0.0, 100_000.0);
        range("minPrice", self.min_price, 0.0, 1_000_000.0);
        range("tick", self.tick, 0.0001, 10.0);
        range("misLeverage", self.mis_leverage, 1.0, 20.0);
        range("mtfLeverage", self.mtf_leverage, 1.0, 20.0);
        range("mtfInterestPa", self.mtf_interest_pa, 0.0, 50.0);
        range("oosFraction", self.oos_fraction, 0.0, 0.9);
        range("nearPdhPct", self.near_pdh_pct, 0.0, 20.0);
        if let Err(e) = self.stress.check() {
            errs.push(e);
        }
        if !(1..=50).contains(&self.max_trades_per_day) {
            errs.push(format!("maxTradesPerDay must be 1 to 50 (got {})", self.max_trades_per_day));
        }
        if !(0..=365).contains(&self.fundamentals_lag_days) {
            errs.push(format!("fundamentalsLagDays must be 0 to 365 (got {})", self.fundamentals_lag_days));
        }
        match self.mode {
            Mode::Universe => {}
            Mode::Shortlists => {
                let sl = &self.shortlist;
                if sl.screens.is_empty() || sl.screens.len() > 60 {
                    errs.push(format!("1 to 60 screens, not {}", sl.screens.len()));
                }
                let mut seen = std::collections::HashSet::new();
                for id in &sl.screens {
                    if !seen.insert(id.as_str()) {
                        // Twice the same row: two books with one pair id, one file overwriting the other.
                        errs.push(format!("the screen {id:?} is chosen twice"));
                    } else if !known_screen(id) {
                        errs.push(format!("no screen called {id:?}"));
                    } else if let Some((_, why)) = UNTESTABLE_SCREENS.iter().find(|u| u.0 == id) {
                        errs.push(format!("the {id} screen cannot be tested: {why}"));
                    }
                }
                if sl.models.is_empty() || sl.models.len() > 8 {
                    errs.push(format!("1 to 8 entry models, not {}", sl.models.len()));
                }
                let mut ids = std::collections::HashSet::new();
                for m in &sl.models {
                    if m.id.is_empty() || m.id.len() > 16 || !m.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') || !ids.insert(m.id.clone()) {
                        errs.push(format!("model id {:?} must be 1 to 16 letters, digits or dashes, and unique", m.id));
                    }
                    if m.label.len() > 80 || m.exits.len() > 6 {
                        errs.push(format!("model {:?}: a label of at most 80 characters and at most 6 exits", m.id));
                    }
                    if let Err(e) = m.model.check() {
                        errs.push(format!("model {:?}: {e}", m.id));
                    }
                    if let Err(e) = m.stress.check() {
                        errs.push(format!("model {:?}: {e}", m.id));
                    }
                    for e in &m.exits {
                        if let ExitVariant::WideTrail { atr_mult } = e
                            && !(atr_mult.is_finite() && (0.2..=10.0).contains(atr_mult))
                        {
                            errs.push("a wide trail's ATR multiple must be 0.2 to 10".into());
                        }
                    }
                }
                if sl.strongest.is_some_and(|n| !(1..=200).contains(&n)) {
                    errs.push("strongest: keep 1 to 200 names".into());
                }
                let pairs: usize = sl.rows().len() * sl.models.iter().map(|m| m.columns().len()).sum::<usize>();
                if pairs > 600 {
                    errs.push(format!("at most 600 screen × model pairs in one run, not {pairs}{}", if sl.strongest.is_some() { " (the strongest and the weakest of each list are pairs of their own)" } else { "" }));
                }
                if !(10..=10_000).contains(&sl.min_trades) {
                    errs.push("minTrades must be 10 to 10000".into());
                }
                if !(sl.family_alpha.is_finite() && (0.001..=0.2).contains(&sl.family_alpha)) {
                    errs.push("familyAlpha must be 0.001 to 0.2".into());
                }
            }
            Mode::Momentum => self.momentum.check(&mut errs),
            Mode::Plans | Mode::ExitPlan | Mode::EntryPlan | Mode::Parts => self.plans.check(&mut errs),
        }
        if self.bootstrap > 20_000 {
            errs.push(format!("bootstrap must be at most 20000 (got {})", self.bootstrap));
        }
        if errs.is_empty() { Ok(()) } else { Err(errs.join("; ")) }
    }

    pub fn from_day(&self) -> Option<Day> {
        self.from.as_deref().and_then(parse_day)
    }

    pub fn to_day(&self) -> Option<Day> {
        self.to.as_deref().and_then(parse_day)
    }

    /// The liquidity floor in rupees.
    pub fn min_avg_value(&self) -> f64 {
        self.min_avg_value_cr * 1e7
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_read_back() {
        let c = RunConfig::default();
        c.validate().unwrap();
        let json = serde_json::to_string(&c).unwrap();
        let back: RunConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back, c);
        let partial: RunConfig = serde_json::from_str(r#"{"from": "2024-01-01", "variants": [{"id": "x", "label": "X", "filters": [{"kind": "salesYoy", "minPct": 30}, {"kind": "niftyAboveSma"}]}]}"#).unwrap();
        partial.validate().unwrap();
        assert_eq!(partial.variants[0].filters[0], Filter::SalesYoy { min_pct: 30.0 });
        assert!(partial.variants[0].needs_fundamentals());
    }

    #[test]
    fn bad_configs_say_why() {
        let mut c = RunConfig { variants: vec![], ..RunConfig::default() };
        assert!(c.validate().unwrap_err().contains("variants"));
        c.variants = growth_variants(25.0);
        c.from = Some("2025-13-01".into());
        assert!(c.validate().unwrap_err().contains("from"));
        c.from = Some("2025-02-01".into());
        c.to = Some("2025-01-01".into());
        assert!(c.validate().unwrap_err().contains("after"));
        c.to = None;
        c.variants[1].id = "a".into();
        assert!(c.validate().unwrap_err().contains("unique"));
    }

    #[test]
    fn a_screen_chosen_twice_is_refused() {
        let mut c = RunConfig { mode: Mode::Shortlists, ..RunConfig::default() };
        c.validate().unwrap();
        c.shortlist.screens = vec!["top-picks".into(), "top-picks".into()];
        assert!(c.validate().unwrap_err().contains("twice"));
    }
}
