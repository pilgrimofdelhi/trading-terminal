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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RunConfig {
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
            setup: crate::setup::PDH_BREAKOUT.into(),
            variants: growth_variants(25.0),
            from: None,
            to: None,
            settings: Settings::default(),
            max_trades_per_day: 4,
            slippage_pct: 0.05,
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
        if !(1..=50).contains(&self.max_trades_per_day) {
            errs.push(format!("maxTradesPerDay must be 1 to 50 (got {})", self.max_trades_per_day));
        }
        if !(0..=365).contains(&self.fundamentals_lag_days) {
            errs.push(format!("fundamentalsLagDays must be 0 to 365 (got {})", self.fundamentals_lag_days));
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
}
