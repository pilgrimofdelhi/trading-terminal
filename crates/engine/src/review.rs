//! The 15:00 review: carry an MIS position to MTF, or square it off at 15:15.
//!
//! Six checks, each reported:
//! - **mtf**: the stock is MTF-eligible.
//! - **rMultiple**: the trade is at least `carryMinR` (realised + open, at the
//!   review price) and its stop has not been hit (no stop filling, no exit or
//!   partial order working).
//! - **closeInRange**: the price is in the top `carryTopRangePct` of the day's
//!   range (a flat day fails).
//! - **noEvents**: no results or board meeting today or in the next
//!   `eventDays` trading days.
//! - **marketOk**: NIFTY 50 above its `marketSma`-day SMA of daily closes and
//!   not down more than `marketMaxDropPct` today (no data fails).
//! - **margin**: the server says margin is there, and total MTF value with
//!   this position stays within `mtfMaxCapitalX` × capital.
//!
//! Per-stock product override:
//! - `auto`: carry only if all six pass.
//! - `mis`: never carried.
//! - `swing`: the owner has said to hold it. An MTF-eligible swing stock is
//!   bought as MTF from the start ([`ItemProduct::entry_product`]), so it
//!   never comes here; one that is not eligible trades as MIS and is never
//!   carried (no MTF, no carry). Should a swing position come here anyway
//!   (say, the MTF list only had it after the entry), the judgement checks
//!   (R, close in range, events, market) are reported as warnings but do not
//!   block; what cannot be waived still must pass: MTF eligibility, the stop
//!   not hit / nothing working (there must be a position to carry), and
//!   margin with the MTF cap. The carry itself still re-stops at the day's
//!   low and trims to `riskPct` of capital.
//!
//! The decision is advice until `squareOff`: the owner can override it
//! ([`ReviewDecision::overridden`]); at `squareOff` the server then calls
//! [`crate::Position::carry`] (a sale of the intraday shares and a buy back
//! as MTF: a real broker cannot convert MIS to MTF) or [`crate::Position::exit`].

use serde::{Deserialize, Serialize};

use crate::entry::ItemProduct;
use crate::journal::JournalEvent;
use crate::position::Position;
use crate::price::rs;
use crate::settings::Settings;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewChecks {
    pub mtf: bool,
    pub r_multiple: bool,
    pub close_in_range: bool,
    pub no_events: bool,
    pub market_ok: bool,
    pub margin: bool,
}

impl ReviewChecks {
    pub fn all(&self) -> bool {
        self.mtf && self.r_multiple && self.close_in_range && self.no_events && self.market_ok && self.margin
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DecidedBy {
    #[default]
    Rules,
    Owner,
}

/// What the review needs beyond the position. Dates are `"YYYY-MM-DD"` (IST).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReviewInput<'a> {
    pub product: ItemProduct,
    pub mtf_eligible: bool,
    /// The price at review time.
    pub last: f64,
    pub day_high: f64,
    pub day_low: f64,
    pub today: &'a str,
    /// The trading days after today, in order (at least `eventDays` of them).
    pub next_trading_days: &'a [String],
    /// Results and board-meeting dates for this stock.
    pub event_dates: &'a [String],
    pub nifty_last: Option<f64>,
    /// NIFTY 50's SMA of `marketSma` daily closes ([`crate::Sma::last_of`]).
    pub nifty_sma: Option<f64>,
    pub nifty_prev_close: Option<f64>,
    /// The account has the margin to hold it as MTF.
    pub margin_ok: bool,
    /// Value of the MTF positions already held, rupees.
    pub mtf_value_others: f64,
}

/// `GET /api/trade/review` row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewDecision {
    pub position_id: String,
    pub market: String,
    pub carry: bool,
    pub checks: ReviewChecks,
    /// One plain sentence per check, then the product's say.
    pub reasons: Vec<String>,
    pub decided_by: DecidedBy,
    pub r_multiple: f64,
}

impl ReviewDecision {
    pub fn event(&self, now_ms: i64) -> JournalEvent {
        JournalEvent::Review {
            ts: now_ms,
            market: self.market.clone(),
            position_id: self.position_id.clone(),
            carry: self.carry,
            checks: self.checks,
            reasons: self.reasons.clone(),
            decided_by: self.decided_by,
        }
    }

    /// The owner's call (`POST /api/trade/review/{positionId}`).
    pub fn overridden(&self, carry: bool) -> Self {
        let mut d = self.clone();
        d.carry = carry;
        d.decided_by = DecidedBy::Owner;
        d.reasons.push(format!("The owner chose to {}", if carry { "carry it" } else { "square it off" }));
        d
    }
}

pub fn review(p: &Position, i: &ReviewInput, s: &Settings) -> ReviewDecision {
    let mut reasons = Vec::new();
    let mut checks = ReviewChecks { mtf: i.mtf_eligible, ..ReviewChecks::default() };
    reasons.push(if checks.mtf { "MTF-eligible".to_string() } else { "Not MTF-eligible".to_string() });

    let r = p.r_multiple_at(i.last);
    let working = p.stop_triggered || p.exit.is_some() || p.partial.is_some();
    let stop_ok = p.is_open() && !working;
    checks.r_multiple = stop_ok && r >= s.carry_min_r - 1e-9;
    reasons.push(if !p.is_open() {
        "The position is closed".to_string()
    } else if working {
        "Its stop was hit or a sell order is working".to_string()
    } else if checks.r_multiple {
        format!("{r:+.2}R, at least {}R", s.carry_min_r)
    } else {
        format!("{r:+.2}R, below {}R", s.carry_min_r)
    });

    let range = i.day_high - i.day_low;
    if range > 0.0 {
        let from_top = (i.day_high - i.last) / range * 100.0;
        checks.close_in_range = from_top <= s.carry_top_range_pct + 1e-9;
        let verdict = if checks.close_in_range { "within" } else { "outside" };
        reasons.push(format!("Price {from_top:.0}% of the day's range below the high, {verdict} the top {}%", s.carry_top_range_pct));
    } else {
        reasons.push("The day has no range to judge the close by".to_string());
    }

    let window: Vec<&str> = std::iter::once(i.today).chain(i.next_trading_days.iter().take(s.event_days as usize).map(String::as_str)).collect();
    let hit = i.event_dates.iter().filter(|d| window.contains(&d.as_str())).min();
    checks.no_events = hit.is_none();
    let through = window.last().copied().unwrap_or(i.today);
    reasons.push(match hit {
        None => format!("No results or board meeting through {through}"),
        Some(d) => format!("Results or board meeting on {d}"),
    });

    match (i.nifty_last, i.nifty_sma, i.nifty_prev_close) {
        (Some(last), Some(sma), Some(prev)) if prev > 0.0 => {
            let change = (last / prev - 1.0) * 100.0;
            let above = last > sma;
            let not_down = change > -s.market_max_drop_pct;
            checks.market_ok = above && not_down;
            let side = if above { "above" } else { "not above" };
            let drop = if not_down { String::new() } else { format!(", down more than {}%", s.market_max_drop_pct) };
            reasons.push(format!("NIFTY 50 {} {side} its {}-day average {}, {change:+.2}% today{drop}", rs(last), s.market_sma, rs(sma)));
        }
        _ => reasons.push("No NIFTY 50 data to judge the market by".to_string()),
    }

    let total = i.mtf_value_others + p.qty as f64 * i.last;
    let cap = s.mtf_max_capital_x * s.capital;
    let within = total <= cap + 1e-6;
    checks.margin = i.margin_ok && within;
    reasons.push(if !i.margin_ok {
        "Not enough margin to hold it as MTF".to_string()
    } else if within {
        format!("Margin OK; MTF total {} within {}× capital ({})", rs(total), s.mtf_max_capital_x, rs(cap))
    } else {
        format!("MTF total {} would pass {}× capital ({})", rs(total), s.mtf_max_capital_x, rs(cap))
    });

    let carry = match i.product {
        ItemProduct::Auto => checks.all(),
        ItemProduct::Mis => {
            reasons.push("Set to MIS only: never carried".to_string());
            false
        }
        ItemProduct::Swing => {
            let ok = checks.mtf && stop_ok && checks.margin;
            let waived = !(checks.r_multiple && checks.close_in_range && checks.no_events && checks.market_ok);
            if ok && waived {
                reasons.push("Set to swing: carried despite the failed R, range, event or market checks".to_string());
            } else if !ok {
                reasons.push("Set to swing, but it cannot be carried without MTF, an intact stop and margin".to_string());
            }
            ok
        }
    };
    ReviewDecision { position_id: p.id.clone(), market: p.market.clone(), carry, checks, reasons, decided_by: DecidedBy::Rules, r_multiple: r }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Action;
    use crate::position::tests::pos;
    use crate::position::Product;

    fn days() -> Vec<String> {
        ["2026-12-15", "2026-12-16", "2026-12-17", "2026-12-18"].iter().map(|s| s.to_string()).collect()
    }

    /// Entry 100, stop 98 (R = 2), 1000 shares; at 103: +1.5R. Day 97–104: 1/7 = 14% below the high.
    fn input<'a>(next: &'a [String], events: &'a [String]) -> ReviewInput<'a> {
        ReviewInput {
            product: ItemProduct::Auto,
            mtf_eligible: true,
            last: 103.0,
            day_high: 104.0,
            day_low: 97.0,
            today: "2026-12-14",
            next_trading_days: next,
            event_dates: events,
            nifty_last: Some(23_500.0),
            nifty_sma: Some(23_100.0),
            nifty_prev_close: Some(23_400.0),
            margin_ok: true,
            mtf_value_others: 0.0,
        }
    }

    fn position() -> Position {
        let mut p = pos(100.0, 98.0, 1000);
        p.ltp = 103.0;
        p
    }

    #[test]
    fn all_pass_carries() {
        let (next, ev) = (days(), vec![]);
        let d = review(&position(), &input(&next, &ev), &Settings::default());
        assert!(d.carry, "{:?}", d.reasons);
        assert!(d.checks.all());
        assert_eq!(d.r_multiple, 1.5);
        assert_eq!(
            d.reasons,
            [
                "MTF-eligible",
                "+1.50R, at least 1R",
                "Price 14% of the day's range below the high, within the top 30%",
                "No results or board meeting through 2026-12-17",
                "NIFTY 50 23500.00 above its 50-day average 23100.00, +0.43% today",
                "Margin OK; MTF total 103000.00 within 2.5× capital (2500000.00)",
            ]
        );
    }

    #[test]
    fn each_check_fails_alone() {
        let s = Settings::default();
        let next = days();
        let ev_in = vec!["2026-12-17".to_string()];
        let ev_out = vec!["2026-12-18".to_string()];
        let ev_today = vec!["2026-12-14".to_string()];
        type Edit = fn(&mut ReviewInput, &mut Position);
        type Check = fn(&ReviewChecks) -> bool;
        let cases: &[(Edit, Check, &str)] = &[
            (|i, _| i.mtf_eligible = false, |c| c.mtf, "Not MTF-eligible"),
            // 101.9 → +0.95R.
            (|i, _| i.last = 101.9, |c| c.r_multiple, "+0.95R, below 1R"),
            (|_, p| p.stop_triggered = true, |c| c.r_multiple, "Its stop was hit"),
            (|_, p| p.exit = Some(crate::position::PendingExit { reason: crate::position::ExitReason::Manual, qty: 1, limit: 1.0, gap: false }), |c| c.r_multiple, "sell order is working"),
            // High 110, low 97: 103 is 54% below the high.
            (|i, _| i.day_high = 110.0, |c| c.close_in_range, "54% of the day's range below the high, outside the top 30%"),
            (|i, _| (i.day_high, i.day_low) = (103.0, 103.0), |c| c.close_in_range, "no range"),
            (|i, _| i.nifty_last = Some(23_000.0), |c| c.market_ok, "not above its 50-day average"),
            // 23,400 → 23,150: −1.07%, still above the SMA.
            (|i, _| i.nifty_last = Some(23_150.0), |c| c.market_ok, "-1.07% today, down more than 1%"),
            (|i, _| i.nifty_sma = None, |c| c.market_ok, "No NIFTY 50 data"),
            (|i, _| i.margin_ok = false, |c| c.margin, "Not enough margin"),
            // 24,00,000 held + 1,03,000 > 25,00,000.
            (|i, _| i.mtf_value_others = 2_400_000.0, |c| c.margin, "would pass 2.5× capital"),
        ];
        for (k, (edit, check, frag)) in cases.iter().enumerate() {
            let ev: Vec<String> = vec![];
            let mut i = input(&next, &ev);
            let mut p = position();
            edit(&mut i, &mut p);
            let d = review(&p, &i, &s);
            assert!(!check(&d.checks), "case {k}: {:?}", d.checks);
            assert!(!d.carry, "case {k}");
            let c = d.checks;
            assert_eq!([c.mtf, c.r_multiple, c.close_in_range, c.no_events, c.market_ok, c.margin].iter().filter(|b| !**b).count(), 1, "case {k}: only one fails: {:?}", d.checks);
            assert!(d.reasons.iter().any(|r| r.contains(frag)), "case {k}: {frag:?} not in {:?}", d.reasons);
        }
        // Events: inside the 3-day window, today, and just outside it.
        for (ev, pass, frag) in [(&ev_in, false, "Results or board meeting on 2026-12-17"), (&ev_today, false, "on 2026-12-14"), (&ev_out, true, "through 2026-12-17")] {
            let d = review(&position(), &input(&next, ev), &s);
            assert_eq!((d.checks.no_events, d.carry), (pass, pass), "{ev:?}");
            assert!(d.reasons.iter().any(|r| r.contains(frag)), "{frag:?} not in {:?}", d.reasons);
        }
    }

    #[test]
    fn mis_never_carries() {
        let (next, ev) = (days(), vec![]);
        let i = ReviewInput { product: ItemProduct::Mis, ..input(&next, &ev) };
        let d = review(&position(), &i, &Settings::default());
        assert!(d.checks.all());
        assert!(!d.carry);
        assert_eq!(d.reasons.last().unwrap(), "Set to MIS only: never carried");
    }

    #[test]
    fn swing_waives_judgement_checks_but_not_mtf_stop_or_margin() {
        let s = Settings::default();
        let next = days();
        let ev = vec!["2026-12-15".to_string()];
        // Weak R, weak close, an event, a weak market: swing still carries.
        let i = ReviewInput { product: ItemProduct::Swing, last: 100.5, day_high: 110.0, nifty_last: Some(22_000.0), ..input(&next, &ev) };
        let d = review(&position(), &i, &s);
        assert!(!d.checks.r_multiple && !d.checks.close_in_range && !d.checks.no_events && !d.checks.market_ok);
        assert!(d.carry);
        assert!(d.reasons.last().unwrap().starts_with("Set to swing: carried despite"));
        // But not without MTF, with the stop hit, or without margin.
        let edits: [fn(&mut ReviewInput, &mut Position); 3] = [|i, _| i.mtf_eligible = false, |_, p| p.stop_triggered = true, |i, _| i.margin_ok = false];
        for edit in edits {
            let mut i2 = i;
            let mut p = position();
            edit(&mut i2, &mut p);
            let d = review(&p, &i2, &s);
            assert!(!d.carry);
            assert!(d.reasons.last().unwrap().contains("cannot be carried"));
        }
    }

    #[test]
    fn owner_override_and_journal() {
        let (next, ev) = (days(), vec![]);
        let i = ReviewInput { mtf_eligible: false, ..input(&next, &ev) };
        let d = review(&position(), &i, &Settings::default());
        assert!(!d.carry);
        let o = d.overridden(true);
        assert!(o.carry);
        assert_eq!(o.decided_by, DecidedBy::Owner);
        assert_eq!(o.reasons.last().unwrap(), "The owner chose to carry it");
        let line = o.event(42).to_line();
        assert!(line.starts_with(r#"{"type":"review","ts":42,"market":"index:X_NS","positionId":"p1","carry":true,"checks":{"mtf":false,"rMultiple":true"#), "{line}");
        assert!(line.ends_with(r#""decidedBy":"owner"}"#), "{line}");
    }

    #[test]
    fn review_then_carry_trims_to_half_a_percent() {
        // Capital 10L: carried risk cap 5,000. Entry 100, 3000 shares, day low 97 → 3 × 3000 = 9,000.
        let s = Settings::default();
        let (next, ev) = (days(), vec![]);
        let mut p = pos(100.0, 98.0, 3000);
        p.ltp = 103.0;
        let d = review(&p, &input(&next, &ev), &s);
        assert!(d.carry, "{:?}", d.reasons);
        let out = p.carry(97.0, 1, &s);
        // keep ⌊5000/3⌋ = 1666 of the 3000 sold; the 1334 trimmed are not bought back.
        assert!(matches!(&out.actions[..], [Action::SwitchToMtf { sell_qty: 3000, keep_qty: 1666, stop, .. }] if *stop == 97.0));
        let out = p.switched_to_mtf(3000, 102.9, 1666, 103.0, 97.0, 2, &s);
        assert!(matches!(&out.actions[..], [Action::ModifyStop { qty: 1666, trigger, .. }] if *trigger == 97.0));
        assert_eq!(p.qty, 1666);
        assert_eq!(p.product, Product::Mtf);
        assert!((p.open_risk() - 4998.0).abs() < 1e-9);
    }
}
