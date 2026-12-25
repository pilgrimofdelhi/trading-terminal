//! A run's configuration: what it tests, and the figures the daily lists and
//! the costs are worked out with.

use serde::{Deserialize, Serialize};
use tradoor_engine::Settings;
use tradoor_engine::charges::ChargesModel;

use crate::data::{Day, parse_day};

/// What a run tests. Those tried and taken out are in docs/edgelab/what-was-tried.md.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    /// The owner's position in parts behind one stop ([`crate::plans::parts`]).
    #[default]
    Parts,
    /// The owner's setups with his exits ([`crate::plans::setups`]).
    EntryPlan,
    /// What far risers had in common ([`crate::plans::winners`]).
    Winners,
    /// A cross-sectional momentum portfolio on daily bars against NIFTY.
    Momentum,
}

/// The whole liquid universe as a list: every stock that passes the liquidity floor.
pub const UNIVERSE_ROW: &str = "universe";

/// Screens bearish by nature: offered, not chosen by default.
pub const BEARISH_SCREENS: [&str; 6] = ["losers", "low52", "death-cross", "burst4-down", "gap-down", "rsi-overbought"];

/// Screens that cannot be tested honestly: they read figures kept only as they are today.
pub const UNTESTABLE_SCREENS: [(&str, &str); 1] = [("quality", "ROE, ROCE and debt are kept only as screener.in shows them today, not as they were")];

/// Which screens' daily lists are worked out ([`crate::lists`]: the setup quality's).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ShortlistConfig {
    /// Screen ids (tradoor-screens' and `top-picks`), and `universe` for the whole liquid universe.
    pub screens: Vec<String>,
}

impl Default for ShortlistConfig {
    fn default() -> Self {
        Self { screens: default_screens() }
    }
}

/// Every long-bias screen that can be tested: the default rows.
pub fn default_screens() -> Vec<String> {
    let mut v = vec!["top-picks".to_string()];
    v.extend(tradoor_screens::RULES.iter().map(|r| r.0).filter(|id| !BEARISH_SCREENS.contains(id) && !UNTESTABLE_SCREENS.iter().any(|u| u.0 == *id)).map(str::to_string));
    v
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

/// The account the studies are traded as; everything else of them is fixed.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PlansConfig {
    pub capital: f64,
}

impl Default for PlansConfig {
    fn default() -> Self {
        Self { capital: 1_000_000.0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RunConfig {
    pub mode: Mode,
    pub shortlist: ShortlistConfig,
    /// The momentum portfolio's settings.
    pub momentum: MomentumConfig,
    pub plans: PlansConfig,
    /// `YYYY-MM-DD`, IST; none: the first (last) day the data allows.
    pub from: Option<String>,
    pub to: Option<String>,
    /// The rulebook's settings: the capital and risk the setup quality's costs are on.
    pub settings: Settings,
    /// Slippage on every market-like fill, per side, percent of price.
    pub slippage_pct: f64,
    /// Lists: 20-day average traded value (close × volume) at least this, ₹ crore.
    pub min_avg_value_cr: f64,
    /// Lists: previous close at least this, ₹.
    pub min_price: f64,
    /// A quarter's figures are usable this many days after the quarter ends.
    pub fundamentals_lag_days: i64,
    /// The charges (the journal's model, `{data}/journal/charges.json` over the defaults).
    pub charges: ChargesModel,
}

impl Default for RunConfig {
    fn default() -> Self {
        Self {
            mode: Mode::default(),
            shortlist: ShortlistConfig::default(),
            momentum: MomentumConfig::default(),
            plans: PlansConfig::default(),
            from: None,
            to: None,
            settings: Settings::default(),
            slippage_pct: 0.05,
            min_avg_value_cr: 10.0,
            min_price: 50.0,
            fundamentals_lag_days: 60,
            charges: ChargesModel::default(),
        }
    }
}

impl RunConfig {
    /// Every problem, one sentence each.
    pub fn validate(&self) -> Result<(), String> {
        let mut errs = Vec::new();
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
        range("plans.capital", self.plans.capital, 10_000.0, 1e12);
        if !(0..=365).contains(&self.fundamentals_lag_days) {
            errs.push(format!("fundamentalsLagDays must be 0 to 365 (got {})", self.fundamentals_lag_days));
        }
        if self.mode == Mode::Momentum {
            self.momentum.check(&mut errs);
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
        assert_eq!(serde_json::from_str::<RunConfig>(&serde_json::to_string(&c).unwrap()).unwrap(), c);
        // One kept by an older version, with all that was in it then.
        let old: RunConfig = serde_json::from_str(r#"{"mode": "entryPlan", "variants": [{"id": "a", "label": "S1"}], "carry": true, "shortlist": {"screens": ["vcp"], "models": [], "minTrades": 50}, "plans": {"capital": 500000, "riskPct": 1}}"#).unwrap();
        assert_eq!((old.mode, old.shortlist.screens.len(), old.plans.capital), (Mode::EntryPlan, 1, 500_000.0));
        assert!(serde_json::from_str::<RunConfig>(r#"{"mode": "shortlists"}"#).is_err());
    }

    #[test]
    fn bad_configs_say_why() {
        let mut c = RunConfig { from: Some("2025-13-01".into()), ..RunConfig::default() };
        assert!(c.validate().unwrap_err().contains("from"));
        c.from = Some("2025-02-01".into());
        c.to = Some("2025-01-01".into());
        assert!(c.validate().unwrap_err().contains("after"));
        c.to = None;
        c.plans.capital = 1.0;
        assert!(c.validate().unwrap_err().contains("capital"));
        c = RunConfig { mode: Mode::Momentum, ..RunConfig::default() };
        c.momentum.top_n = 200;
        assert!(c.validate().unwrap_err().contains("momentum"));
    }
}
