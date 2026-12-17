//! The day's risk book: open risk, the daily loss limit and its lock, MTF
//! value against its cap, and overnight gap exposure.
//!
//! - **Open risk** = Σ max(0, entry − stop) × qty over open positions. A stop
//!   at or above entry frees a position's risk; unrealised profit does not.
//! - **Daily loss** = the day's realised losses (every loss realised, charges
//!   and MTF interest included; the rulebook's "realised losses": a profit
//!   earlier in the day does not make room for more losses) plus Σ the same
//!   worst case at current stops. Once it reaches
//!   `dailyLossPct` of capital the book locks: no new entries for the rest of
//!   the day, even if stops later move up. A new entry is also refused if its
//!   risk would take the daily figure to the limit, so in practice the lock
//!   trips on losses beyond plan (slippage, gaps, a carry's wider stop).
//! - **MTF value** = Σ qty × last over MTF positions, against
//!   `mtfMaxCapitalX` × capital. **Gap exposure** = that value × `gapPct`%.
//!
//! One `RiskBook` per trading day: the server starts a fresh one each morning.

use serde::{Deserialize, Serialize};

use crate::position::{Position, Product};
use crate::price::{pct, rs};
use crate::settings::Settings;

/// Why an entry (or an order) was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BlockKind {
    /// Sizing came to no shares.
    ZeroQty,
    /// The stop could not be placed below the entry.
    BadStop,
    /// The daily loss limit was hit earlier today.
    Locked,
    /// This entry's risk would take the daily loss figure to its limit.
    DailyLoss,
    OpenRisk,
    MtfCap,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Blocked {
    pub kind: BlockKind,
    pub reason: String,
}

impl Blocked {
    pub fn new(kind: BlockKind, reason: impl Into<String>) -> Self {
        Self { kind, reason: reason.into() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GapLoss {
    pub pct: f64,
    pub rs: f64,
}

/// `GET /api/trade/risk`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RiskSnapshot {
    pub capital: f64,
    pub open_risk: f64,
    pub open_risk_pct: f64,
    /// Net realised P&L today (negative is a loss).
    pub daily_realised: f64,
    /// Realised loss plus the worst case at current stops, rupees.
    pub daily_worst: f64,
    /// `daily_worst` as a percent of capital.
    pub daily_loss_pct: f64,
    pub locked: bool,
    pub lock_reason: Option<String>,
    pub mtf_value: f64,
    pub mtf_capital_x: f64,
    pub gap_loss: GapLoss,
}

/// Tolerance on rupee comparisons against limits.
const RS_EPS: f64 = 1e-6;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RiskBook {
    /// Net realised P&L today.
    pub realised: f64,
    /// Today's realised losses alone (rupees, positive): every loss realised, charges
    /// included, with no profit set against it. The daily loss limit counts these
    /// (the rulebook: "realised losses plus the worst case at current stops").
    #[serde(default)]
    pub losses: f64,
    /// Set once the daily loss limit is hit; stays for the day.
    pub lock: Option<String>,
}

/// Σ max(0, entry − stop) × qty over open positions.
pub fn open_risk(positions: &[Position]) -> f64 {
    positions.iter().map(Position::open_risk).sum()
}

/// Σ qty × last over open MTF positions.
pub fn mtf_value(positions: &[Position]) -> f64 {
    positions.iter().filter(|p| p.is_open() && p.product == Product::Mtf).map(|p| p.qty as f64 * p.ltp).sum()
}

/// Whether `add_value` more MTF fits under `mtfMaxCapitalX` × capital.
pub fn mtf_room(s: &Settings, positions: &[Position], add_value: f64) -> bool {
    mtf_value(positions) + add_value <= s.mtf_max_capital_x * s.capital + RS_EPS
}

impl RiskBook {
    pub fn new() -> Self {
        Self::default()
    }

    /// A fill's realised P&L ([`crate::Outcome::realised`]).
    pub fn add_realised(&mut self, pnl: f64) {
        if !pnl.is_finite() {
            return;
        }
        self.realised += pnl;
        if pnl < 0.0 {
            self.losses -= pnl;
        }
    }

    /// Realised losses (no profit set against them) plus the worst case at current stops, rupees.
    pub fn daily_worst(&self, positions: &[Position]) -> f64 {
        self.realised_losses() + open_risk(positions)
    }

    /// Today's realised losses; a book kept before `losses` was (no field) reads its net loss.
    pub fn realised_losses(&self) -> f64 {
        self.losses.max(-self.realised).max(0.0)
    }

    /// Locks the book if the daily loss figure has reached its limit; true if locked.
    pub fn update_lock(&mut self, s: &Settings, positions: &[Position]) -> bool {
        if self.lock.is_none() {
            // Locks once the figure goes past the limit (a full book of trades whose
            // stops add up to exactly the limit is allowed), or once realised
            // losses alone reach it.
            let worst = self.daily_worst(positions);
            let limit = pct(s.capital, s.daily_loss_pct);
            if worst > limit + RS_EPS || self.realised_losses() >= limit - RS_EPS {
                self.lock = Some(format!(
                    "Daily loss limit hit: {} ({:.2}% of capital) past {}%; no new entries today",
                    rs(worst),
                    worst / s.capital * 100.0,
                    s.daily_loss_pct
                ));
            }
        }
        self.lock.is_some()
    }

    /// The figures for the risk bar; locks the book if the limit is reached.
    pub fn snapshot(&mut self, s: &Settings, positions: &[Position]) -> RiskSnapshot {
        let locked = self.update_lock(s, positions);
        let open = open_risk(positions);
        let worst = self.daily_worst(positions);
        let mtf = mtf_value(positions);
        RiskSnapshot {
            capital: s.capital,
            open_risk: open,
            open_risk_pct: open / s.capital * 100.0,
            daily_realised: self.realised,
            daily_worst: worst,
            daily_loss_pct: worst / s.capital * 100.0,
            locked,
            lock_reason: self.lock.clone(),
            mtf_value: mtf,
            mtf_capital_x: mtf / s.capital,
            gap_loss: GapLoss { pct: s.gap_pct, rs: pct(mtf, s.gap_pct) },
        }
    }

    /// Whether a new entry risking `new_risk` rupees may go in.
    pub fn check_entry(&mut self, s: &Settings, positions: &[Position], new_risk: f64) -> Result<(), Blocked> {
        if self.update_lock(s, positions) {
            return Err(Blocked::new(BlockKind::Locked, self.lock.clone().unwrap_or_default()));
        }
        let open = open_risk(positions);
        let cap = pct(s.capital, s.open_risk_pct);
        if open + new_risk > cap + RS_EPS {
            return Err(Blocked::new(
                BlockKind::OpenRisk,
                format!("Open risk would be {} ({:.2}% of capital), over the {}% limit: {} open + {} new", rs(open + new_risk), (open + new_risk) / s.capital * 100.0, s.open_risk_pct, rs(open), rs(new_risk)),
            ));
        }
        let worst = self.daily_worst(positions) + new_risk;
        let limit = pct(s.capital, s.daily_loss_pct);
        if worst > limit + RS_EPS {
            return Err(Blocked::new(
                BlockKind::DailyLoss,
                format!("If this trade and every open one hit their stops, today's loss would be {} ({:.2}%), over the {}% daily limit", rs(worst), worst / s.capital * 100.0, s.daily_loss_pct),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::position::tests::pos;

    #[test]
    fn open_risk_counts_only_stops_below_entry() {
        // (entry, stop, qty) → risk
        let a = pos(100.0, 99.0, 1000); // 1,000
        let b = pos(200.0, 200.0, 50); // breakeven: 0
        let c = pos(50.0, 52.0, 100); // stop above entry: 0, not −200
        let mut d = pos(80.0, 79.0, 500);
        d.ltp = 90.0; // unrealised profit frees nothing: 500
        let ps = [a, b, c, d];
        assert_eq!(open_risk(&ps), 1500.0);
        let mut closed = pos(100.0, 90.0, 10);
        closed.status = crate::position::PositionStatus::Closed;
        assert_eq!(open_risk(&[closed]), 0.0);
    }

    #[test]
    fn open_risk_blocks_beyond_two_percent() {
        let s = Settings::default(); // capital 10L: open risk cap 20,000, daily 20,000
        let mut book = RiskBook::new();
        // 3 open at 5,000 each = 15,000; a fourth 5,000 fills both limits exactly: allowed.
        let ps = [pos(100.0, 99.0, 5000), pos(100.0, 99.0, 5000), pos(100.0, 99.0, 5000)];
        assert!(book.check_entry(&s, &ps, 5000.0).is_ok());
        assert_eq!(book.check_entry(&s, &ps, 5000.01).unwrap_err().kind, BlockKind::OpenRisk);
        // A bigger daily limit leaves the open-risk cap to bite the same way.
        let s2 = Settings { daily_loss_pct: 5.0, ..Settings::default() };
        let err = book.check_entry(&s2, &ps, 5000.01).unwrap_err();
        assert_eq!(err.kind, BlockKind::OpenRisk);
        assert!(err.reason.contains("over the 2% limit"), "{}", err.reason);
        assert!(book.check_entry(&s2, &ps, 5000.0).is_ok());
        assert!(book.lock.is_none());
    }

    #[test]
    fn breakeven_frees_risk_for_a_new_entry() {
        let s = Settings::default();
        let mut book = RiskBook::new();
        // Four trades at 0.5% each fill the 2% exactly: the fourth is allowed.
        let ps3 = vec![pos(100.0, 99.0, 5000), pos(100.0, 99.0, 5000), pos(100.0, 99.0, 5000)];
        assert!(book.check_entry(&s, &ps3, 5000.0).is_ok());
        // With a realised loss on the day, the same fourth goes past the limit.
        book.add_realised(-1000.0);
        let mut ps = ps3;
        assert_eq!(book.check_entry(&s, &ps, 5000.0).unwrap_err().kind, BlockKind::DailyLoss);
        ps[0].stop = 100.0;
        assert!(book.check_entry(&s, &ps, 5000.0).is_ok());
    }

    #[test]
    fn daily_loss_locks_for_the_rest_of_the_day() {
        let s = Settings::default();
        let mut book = RiskBook::new();
        book.add_realised(-10_000.0);
        book.add_realised(2_000.0); // losses 10,000 (net −8,000)
        let exact = vec![pos(100.0, 98.0, 5000)]; // worst 10,000 → 20,000 = exactly 2%: not past it
        assert!(!book.snapshot(&s, &exact).locked);
        let mut ps = vec![pos(100.0, 97.8, 5000)]; // worst 11,000 → 21,000 = 2.1%
        let snap = book.snapshot(&s, &ps);
        assert!(snap.locked);
        assert!((snap.daily_worst - 21_000.0).abs() < 1e-6);
        assert_eq!(snap.daily_realised, -8_000.0);
        assert!(snap.lock_reason.as_deref().unwrap().starts_with("Daily loss limit hit: 21000.00 (2.10% of capital)"));
        // The stop moves to breakeven: the figure drops, the lock stays.
        ps[0].stop = 100.0;
        let err = book.check_entry(&s, &ps, 100.0).unwrap_err();
        assert_eq!(err.kind, BlockKind::Locked);
        assert!(book.snapshot(&s, &ps).locked);
    }

    #[test]
    fn realised_profit_creates_no_room_and_offsets_no_loss() {
        let s = Settings::default();
        let mut book = RiskBook::new();
        book.add_realised(30_000.0);
        let ps = [pos(100.0, 99.0, 5000)];
        // Profit does not create room: worst = 0 + 5,000.
        assert_eq!(book.daily_worst(&ps), 5000.0);
        let snap = book.snapshot(&s, &ps);
        assert!(!snap.locked);
        assert_eq!(snap.open_risk, 5000.0);
        assert_eq!(snap.open_risk_pct, 0.5);
        // TC-10: a morning's profit does not offset the afternoon's losses.
        book.add_realised(-15_000.0);
        assert_eq!(book.daily_worst(&ps), 20_000.0, "15,000 lost + 5,000 at the stop, the 30,000 earned aside");
        assert_eq!(book.check_entry(&s, &ps, 1.0).unwrap_err().kind, BlockKind::DailyLoss);
        book.add_realised(-5_000.0);
        assert!(book.update_lock(&s, &[]), "20,000 of losses lock the day though the day is +10,000 net");
    }

    #[test]
    fn under_the_limit_does_not_lock() {
        let s = Settings::default();
        let mut book = RiskBook::new();
        book.add_realised(-14_999.0);
        assert!(book.check_entry(&s, &[], 5000.0).is_ok());
        assert!(book.check_entry(&s, &[], 5001.0).is_ok(), "exactly the limit");
        assert_eq!(book.check_entry(&s, &[], 5002.0).unwrap_err().kind, BlockKind::DailyLoss);
        assert!(!book.update_lock(&s, &[]));
        book.add_realised(-5001.0);
        assert!(book.update_lock(&s, &[]));
    }

    #[test]
    fn mtf_value_cap_and_gap_exposure() {
        let s = Settings::default();
        let mut a = pos(100.0, 95.0, 10_000);
        a.product = Product::Mtf;
        a.ltp = 110.0; // 11,00,000
        let mut b = pos(500.0, 490.0, 1000);
        b.product = Product::Mtf;
        b.ltp = 500.0; // 5,00,000
        let c = pos(200.0, 198.0, 1000); // MIS: not counted
        let ps = [a, b, c];
        assert_eq!(mtf_value(&ps), 1_600_000.0);
        let snap = RiskBook::new().snapshot(&s, &ps);
        assert_eq!(snap.mtf_capital_x, 1.6);
        assert_eq!(snap.gap_loss, GapLoss { pct: 5.0, rs: 80_000.0 });
        assert!(mtf_room(&s, &ps, 900_000.0));
        assert!(!mtf_room(&s, &ps, 900_001.0));
    }
}
