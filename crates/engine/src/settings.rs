//! The owner's trade settings (`GET/PUT /api/trade/settings`), with the
//! defaults of docs/phase-c/design.md, and their validation.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A time of day in IST, as minutes after midnight; `"09:15"` in JSON.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HhMm(pub u32);

impl HhMm {
    pub const fn new(hour: u32, minute: u32) -> Self {
        Self(hour * 60 + minute)
    }

    pub fn minutes(self) -> u32 {
        self.0
    }

    /// Milliseconds after IST midnight.
    pub fn ms(self) -> i64 {
        self.0 as i64 * 60_000
    }

    /// `"HH:MM"`, 24-hour, two digits each.
    pub fn parse(s: &str) -> Option<Self> {
        let (h, m) = s.split_once(':')?;
        if h.len() != 2 || m.len() != 2 || !h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit()) {
            return None;
        }
        let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
        (h < 24 && m < 60).then_some(Self::new(h, m))
    }
}

impl fmt::Display for HhMm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}", self.0 / 60, self.0 % 60)
    }
}

impl Serialize for HhMm {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for HhMm {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        HhMm::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("expected a time as HH:MM, got {s:?}")))
    }
}

/// How the day's entries go: a ticket to confirm, straight to the (paper)
/// broker, or not at all. The manual order ticket works in every mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    #[default]
    Confirm,
    Auto,
    Off,
}

/// Percentages are in percent (`0.5` is 0.5%), times are IST.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// Rupees.
    pub capital: f64,
    /// Phase C trades the paper broker only: must be `true`.
    pub paper: bool,
    pub mode: Mode,
    /// Capital at risk per trade.
    pub risk_pct: f64,
    /// Notional per trade, as a percent of capital.
    pub max_notional_pct: f64,
    /// Σ (entry − stop) × qty over open positions.
    pub open_risk_pct: f64,
    /// Realised losses plus the worst case at current stops.
    pub daily_loss_pct: f64,
    pub entry_start: HhMm,
    /// No new entries after this.
    pub entry_end: HhMm,
    /// Time-of-day RVol at the trigger bar's close.
    pub rvol_min: f64,
    /// Skip an entry more than this far above the previous day's high.
    pub max_above_pdh_pct: f64,
    /// Re-entries per stock per day, each only after a stop-out.
    pub reentries: u32,
    /// The entry limit's distance above the last price.
    pub entry_limit_pct: f64,
    /// The stop is never closer than this below entry.
    pub min_stop_pct: f64,
    /// Multiple of daily ATR(14) below entry, one candidate for the stop.
    pub atr_stop_mult: f64,
    /// The SL-limit's limit, this far below its trigger.
    pub sl_limit_gap_pct: f64,
    /// Book the partial at this move above entry.
    pub partial_at_pct: f64,
    /// The share of the position booked then.
    pub partial_frac: f64,
    /// The 5-min EMA the MIS trail hangs from.
    pub trail_ema: u32,
    /// The trail is EMA − this × ATR(14) of the 5-min chart.
    pub trail_atr_mult: f64,
    pub review_at: HhMm,
    pub square_off: HhMm,
    /// Carry only at or above this R multiple.
    pub carry_min_r: f64,
    /// Carry only if the price is within this top part of the day's range.
    pub carry_top_range_pct: f64,
    /// Results or a board meeting within this many trading days blocks a carry.
    pub event_days: u32,
    /// NIFTY 50 must be above its simple average of this many daily closes.
    pub market_sma: u32,
    /// …and not down more than this today.
    pub market_max_drop_pct: f64,
    /// Total MTF value cap, as a multiple of capital.
    pub mtf_max_capital_x: f64,
    /// The gap the overnight exposure figure assumes.
    pub gap_pct: f64,
    /// An unconfirmed ticket expires after this (at most 600 s: a confirm is
    /// checked again against the price, but a ticket should not outlive its bar by much).
    pub ticket_ttl_sec: u32,
    /// "Scale risk by market regime": the risk's shares × the regime's
    /// multiplier (×1 uptrend, ×0.6 choppy, ×0.3 downtrend) on every entry the
    /// rules size: Auto mode's own, tickets, and the web's Size by risk. Off unless turned on.
    pub regime_scale: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            capital: 1_000_000.0,
            paper: true,
            mode: Mode::Confirm,
            risk_pct: 0.5,
            max_notional_pct: 50.0,
            open_risk_pct: 2.0,
            daily_loss_pct: 2.0,
            entry_start: HhMm::new(9, 15),
            entry_end: HhMm::new(14, 0),
            rvol_min: 2.0,
            max_above_pdh_pct: 3.0,
            reentries: 1,
            entry_limit_pct: 0.1,
            min_stop_pct: 1.0,
            atr_stop_mult: 0.5,
            sl_limit_gap_pct: 0.5,
            partial_at_pct: 4.0,
            partial_frac: 0.5,
            trail_ema: 24,
            trail_atr_mult: 1.0,
            review_at: HhMm::new(15, 0),
            square_off: HhMm::new(15, 15),
            carry_min_r: 1.0,
            carry_top_range_pct: 30.0,
            event_days: 3,
            market_sma: 50,
            market_max_drop_pct: 1.0,
            mtf_max_capital_x: 2.5,
            gap_pct: 5.0,
            ticket_ttl_sec: 120,
            regime_scale: false,
        }
    }
}

/// Every problem found, one plain sentence each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsError(pub Vec<String>);

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.join("; "))
    }
}

impl std::error::Error for SettingsError {}

/// The longest a ticket may wait for the owner, seconds.
pub const MAX_TICKET_TTL_SEC: u32 = 600;

/// The regular session, IST.
const OPEN: HhMm = HhMm::new(9, 15);
const CLOSE: HhMm = HhMm::new(15, 30);

impl Settings {
    /// Checks every field and how the times sit together.
    pub fn validate(&self) -> Result<(), SettingsError> {
        let mut errs = Vec::new();
        let mut range = |name: &str, v: f64, lo: f64, lo_incl: bool, hi: f64| {
            let above = if lo_incl { v >= lo } else { v > lo };
            if !v.is_finite() || !above || v > hi {
                let lo_s = if lo_incl { format!("at least {lo}") } else { format!("more than {lo}") };
                errs.push(format!("{name} must be {lo_s} and at most {hi} (got {v})"));
            }
        };
        range("capital", self.capital, 0.0, false, 1e12);
        range("riskPct", self.risk_pct, 0.0, false, 5.0);
        range("maxNotionalPct", self.max_notional_pct, 0.0, false, 500.0);
        range("openRiskPct", self.open_risk_pct, 0.0, false, 20.0);
        range("dailyLossPct", self.daily_loss_pct, 0.0, false, 20.0);
        range("rvolMin", self.rvol_min, 0.0, true, 100.0);
        range("maxAbovePdhPct", self.max_above_pdh_pct, 0.0, true, 20.0);
        range("entryLimitPct", self.entry_limit_pct, 0.0, true, 5.0);
        range("minStopPct", self.min_stop_pct, 0.0, false, 20.0);
        range("atrStopMult", self.atr_stop_mult, 0.0, true, 10.0);
        range("slLimitGapPct", self.sl_limit_gap_pct, 0.0, false, 10.0);
        range("partialAtPct", self.partial_at_pct, 0.0, false, 100.0);
        range("partialFrac", self.partial_frac, 0.0, false, 1.0);
        range("trailAtrMult", self.trail_atr_mult, 0.0, true, 10.0);
        range("carryMinR", self.carry_min_r, -10.0, true, 100.0);
        range("carryTopRangePct", self.carry_top_range_pct, 0.0, false, 100.0);
        range("marketMaxDropPct", self.market_max_drop_pct, 0.0, true, 100.0);
        range("mtfMaxCapitalX", self.mtf_max_capital_x, 0.0, true, 10.0);
        range("gapPct", self.gap_pct, 0.0, false, 100.0);
        if !self.paper {
            errs.push("paper must be true: Phase C trades the paper broker only".into());
        }
        if self.open_risk_pct.is_finite() && self.risk_pct.is_finite() && self.open_risk_pct < self.risk_pct {
            errs.push(format!("openRiskPct ({}) must be at least riskPct ({})", self.open_risk_pct, self.risk_pct));
        }
        if !(1..=500).contains(&self.trail_ema) {
            errs.push(format!("trailEma must be 1 to 500 (got {})", self.trail_ema));
        }
        if !(1..=400).contains(&self.market_sma) {
            errs.push(format!("marketSma must be 1 to 400 (got {})", self.market_sma));
        }
        if self.reentries > 10 {
            errs.push(format!("reentries must be at most 10 (got {})", self.reentries));
        }
        if self.event_days > 30 {
            errs.push(format!("eventDays must be at most 30 (got {})", self.event_days));
        }
        if !(1..=MAX_TICKET_TTL_SEC).contains(&self.ticket_ttl_sec) {
            errs.push(format!("ticketTtlSec must be 1 to {MAX_TICKET_TTL_SEC} (got {})", self.ticket_ttl_sec));
        }
        let times = [("entryStart", self.entry_start), ("entryEnd", self.entry_end), ("reviewAt", self.review_at), ("squareOff", self.square_off)];
        for (name, t) in times {
            if t < OPEN || t > CLOSE {
                errs.push(format!("{name} ({t}) must be within the session, {OPEN} to {CLOSE}"));
            }
        }
        if self.entry_start >= self.entry_end {
            errs.push(format!("entryStart ({}) must be before entryEnd ({})", self.entry_start, self.entry_end));
        }
        if self.entry_end > self.review_at {
            errs.push(format!("entryEnd ({}) must not be after reviewAt ({})", self.entry_end, self.review_at));
        }
        if self.review_at >= self.square_off {
            errs.push(format!("reviewAt ({}) must be before squareOff ({})", self.review_at, self.square_off));
        }
        if errs.is_empty() { Ok(()) } else { Err(SettingsError(errs)) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_match_the_design() {
        let s = Settings::default();
        s.validate().unwrap();
        let json = serde_json::to_value(&s).unwrap();
        let want = serde_json::json!({
            "capital": 1000000.0, "paper": true, "mode": "confirm",
            "riskPct": 0.5, "maxNotionalPct": 50.0, "openRiskPct": 2.0, "dailyLossPct": 2.0,
            "entryStart": "09:15", "entryEnd": "14:00", "rvolMin": 2.0, "maxAbovePdhPct": 3.0, "reentries": 1,
            "entryLimitPct": 0.1, "minStopPct": 1.0, "atrStopMult": 0.5, "slLimitGapPct": 0.5,
            "partialAtPct": 4.0, "partialFrac": 0.5, "trailEma": 24, "trailAtrMult": 1.0,
            "reviewAt": "15:00", "squareOff": "15:15", "carryMinR": 1.0, "carryTopRangePct": 30.0, "eventDays": 3,
            "marketSma": 50, "marketMaxDropPct": 1.0, "mtfMaxCapitalX": 2.5, "gapPct": 5.0, "ticketTtlSec": 120, "regimeScale": false
        });
        assert_eq!(json, want);
    }

    #[test]
    fn reads_the_design_json_with_integers_and_fills_missing_fields() {
        let s: Settings = serde_json::from_str(r#"{"capital": 500000, "mode": "auto", "entryEnd": "13:30", "rvolMin": 3}"#).unwrap();
        assert_eq!(s.capital, 500_000.0);
        assert_eq!(s.mode, Mode::Auto);
        assert_eq!(s.entry_end, HhMm::new(13, 30));
        assert_eq!(s.rvol_min, 3.0);
        assert_eq!(s.risk_pct, 0.5);
        s.validate().unwrap();
    }

    #[test]
    fn bad_times_are_refused_when_read() {
        for bad in ["9:15", "24:00", "09:60", "0915", "ab:cd", ""] {
            let json = format!(r#"{{"entryStart": "{bad}"}}"#);
            assert!(serde_json::from_str::<Settings>(&json).is_err(), "{bad}");
        }
    }

    #[test]
    fn validation_names_each_problem() {
        type Edit = fn(&mut Settings);
        let cases: &[(Edit, &str)] = &[
            (|s| s.capital = 0.0, "capital"),
            (|s| s.capital = f64::NAN, "capital"),
            (|s| s.paper = false, "paper"),
            (|s| s.risk_pct = 0.0, "riskPct"),
            (|s| s.open_risk_pct = 0.25, "openRiskPct (0.25) must be at least riskPct"),
            (|s| s.partial_frac = 1.5, "partialFrac"),
            (|s| s.partial_frac = 0.0, "partialFrac"),
            (|s| s.min_stop_pct = 0.0, "minStopPct"),
            (|s| s.sl_limit_gap_pct = 0.0, "slLimitGapPct"),
            (|s| s.trail_ema = 0, "trailEma"),
            (|s| s.market_sma = 0, "marketSma"),
            (|s| s.ticket_ttl_sec = 0, "ticketTtlSec"),
            (|s| s.ticket_ttl_sec = 601, "ticketTtlSec must be 1 to 600"),
            (|s| s.entry_start = HhMm::new(9, 0), "entryStart (09:00) must be within the session"),
            (|s| s.entry_end = HhMm::new(9, 15), "entryStart (09:15) must be before entryEnd"),
            (|s| s.entry_end = HhMm::new(15, 5), "entryEnd (15:05) must not be after reviewAt"),
            (|s| s.square_off = HhMm::new(15, 0), "reviewAt (15:00) must be before squareOff"),
            (|s| s.square_off = HhMm::new(15, 45), "squareOff (15:45) must be within the session"),
        ];
        for (edit, want) in cases {
            let mut s = Settings::default();
            edit(&mut s);
            let err = s.validate().unwrap_err();
            assert!(err.to_string().contains(want), "{want:?} not in {err}");
        }
    }

    #[test]
    fn hhmm_round_trips() {
        let t = HhMm::parse("14:00").unwrap();
        assert_eq!(t, HhMm::new(14, 0));
        assert_eq!(t.minutes(), 840);
        assert_eq!(t.ms(), 840 * 60_000);
        assert_eq!(t.to_string(), "14:00");
        assert_eq!(serde_json::to_string(&HhMm::new(9, 5)).unwrap(), r#""09:05""#);
    }
}
