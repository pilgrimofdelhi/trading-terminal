//! Entry evaluation for one plan item: on each completed 5-min bar (which can
//! signal) and on each tick (which only says waiting, armed or skipped).
//!
//! The rules (rulebook, Entry): inside `entryStart`–`entryEnd` (a bar counts at
//! its close, so the 13:55 bar closing at 14:00 is in and the 14:00 bar is
//! not); a 5-min close above the previous day's high (gap-ups allowed); RVol at
//! that bar's close ≥ `rvolMin`; not when the entry limit would be more than
//! `maxAbovePdhPct` above PDH; a re-entry only after a stop-out, at most
//! `reentries` of them.
//!
//! "Too far above PDH" is a skip for that bar, not for the day: if the price
//! comes back within the band and a bar closes above PDH with RVol, it signals.

use serde::{Deserialize, Serialize};
use tradoor_core::Candle;
use tradoor_core::time::MINUTE;

use crate::journal::JournalEvent;
use crate::price::{ceil_tick, ist_ms_of_day, rs};
use crate::settings::{Mode, Settings};

/// A plan item's state, as `GET /api/trade/plan` shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ItemStatus {
    Waiting,
    /// Price above PDH, no qualifying 5-min close yet.
    Armed,
    Ticket,
    InTrade,
    Done,
    Skipped,
    /// A risk limit stopped it.
    Blocked,
}

/// A plan item's product override.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ItemProduct {
    /// The 15:00 review decides.
    #[default]
    Auto,
    /// Never carried.
    Mis,
    /// Carried unless it cannot be (see [`crate::review`]).
    Swing,
}

/// A plan item's mode override.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ItemMode {
    #[default]
    Inherit,
    Confirm,
    Auto,
    Off,
}

impl ItemMode {
    pub fn effective(self, s: &Settings) -> Mode {
        match self {
            ItemMode::Inherit => s.mode,
            ItemMode::Confirm => Mode::Confirm,
            ItemMode::Auto => Mode::Auto,
            ItemMode::Off => Mode::Off,
        }
    }
}

/// What is known of a plan item at the moment of evaluation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EntryInput<'a> {
    pub market: &'a str,
    /// The previous day's high.
    pub pdh: f64,
    /// Last traded price.
    pub last: f64,
    /// Today's low so far.
    pub day_low: f64,
    /// Daily ATR(14) as of yesterday's close.
    pub atr_daily: Option<f64>,
    /// Time-of-day RVol at the bar's close (or now, on a tick).
    pub rvol: Option<f64>,
    /// Entries already taken in this stock today.
    pub entries_today: u32,
    /// Whether today's previous trade in it ended at its stop.
    pub last_stopped_out: bool,
    /// The instrument's tick size, to price the entry limit.
    pub tick: f64,
}

/// A qualifying bar: go to sizing ([`crate::sizing::prepare_entry`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntrySignal {
    pub market: String,
    /// The trigger bar's close time, epoch ms UTC.
    pub at: i64,
    pub pdh: f64,
    pub close: f64,
    pub last: f64,
    pub rvol: f64,
    pub day_low: f64,
    pub atr_daily: Option<f64>,
    /// The limit the entry goes in at: last + `entryLimitPct`, up to a tick.
    pub entry_limit: f64,
    /// 1 for the first entry, 2 for the first re-entry, …
    pub entry_no: u32,
    pub reason: String,
}

impl EntrySignal {
    pub fn event(&self) -> JournalEvent {
        JournalEvent::Signal {
            ts: self.at,
            market: self.market.clone(),
            pdh: self.pdh,
            close: self.close,
            last: self.last,
            rvol: self.rvol,
            entry_no: self.entry_no,
            reason: self.reason.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum EntryEval {
    Status { status: ItemStatus, reason: String },
    Signal(EntrySignal),
}

impl EntryEval {
    fn status(status: ItemStatus, reason: impl Into<String>) -> Self {
        EntryEval::Status { status, reason: reason.into() }
    }

    /// The status to show; a signal reads as `ticket` until the server knows better.
    pub fn item_status(&self) -> ItemStatus {
        match self {
            EntryEval::Status { status, .. } => *status,
            EntryEval::Signal(_) => ItemStatus::Ticket,
        }
    }

    pub fn reason(&self) -> &str {
        match self {
            EntryEval::Status { reason, .. } => reason,
            EntryEval::Signal(sig) => &sig.reason,
        }
    }

    pub fn signal(&self) -> Option<&EntrySignal> {
        match self {
            EntryEval::Signal(sig) => Some(sig),
            EntryEval::Status { .. } => None,
        }
    }
}

/// How far `x` is above `pdh`, in percent.
fn above_pct(x: f64, pdh: f64) -> f64 {
    (x / pdh - 1.0) * 100.0
}

/// How far `x` is below `pdh`, in percent.
fn below_pct(x: f64, pdh: f64) -> f64 {
    (1.0 - x / pdh) * 100.0
}

/// The checks a bar and a tick share: entries left, the window, a PDH.
fn gate(s: &Settings, i: &EntryInput, at_ms: i64) -> Option<EntryEval> {
    if i.entries_today > s.reentries {
        let n = s.reentries + 1;
        return Some(EntryEval::status(ItemStatus::Done, format!("All {n} entr{} for today used", if n == 1 { "y" } else { "ies" })));
    }
    if i.entries_today > 0 && !i.last_stopped_out {
        return Some(EntryEval::status(ItemStatus::Done, "Re-entry only after a stop-out; the last trade was not stopped"));
    }
    let tod = ist_ms_of_day(at_ms);
    if tod < s.entry_start.ms() {
        return Some(EntryEval::status(ItemStatus::Waiting, format!("Entries open at {}", s.entry_start)));
    }
    if tod > s.entry_end.ms() {
        return Some(EntryEval::status(ItemStatus::Skipped, format!("No new entries after {}", s.entry_end)));
    }
    if !(i.pdh.is_finite() && i.pdh > 0.0) {
        return Some(EntryEval::status(ItemStatus::Waiting, "No previous day's high yet"));
    }
    if !(i.last.is_finite() && i.last > 0.0) {
        return Some(EntryEval::status(ItemStatus::Waiting, "No last price yet"));
    }
    None
}

fn entry_limit(s: &Settings, i: &EntryInput) -> f64 {
    ceil_tick(i.last * (1.0 + s.entry_limit_pct / 100.0), i.tick)
}

/// Too far above PDH to chase, if so.
fn too_far(s: &Settings, i: &EntryInput, limit: f64) -> Option<EntryEval> {
    let away = above_pct(limit, i.pdh);
    (limit > i.pdh * (1.0 + s.max_above_pdh_pct / 100.0) + 1e-9)
        .then(|| EntryEval::status(ItemStatus::Skipped, format!("Entry {} is {away:.2}% above PDH {} (max {}%)", rs(limit), rs(i.pdh), s.max_above_pdh_pct)))
}

/// On a completed 5-min bar (`bar.open_time` its start; it closed 5 minutes later).
pub fn evaluate_bar(s: &Settings, i: &EntryInput, bar: &Candle) -> EntryEval {
    let closed_at = bar.open_time + 5 * MINUTE;
    if let Some(ev) = gate(s, i, closed_at) {
        return ev;
    }
    if bar.close <= i.pdh {
        return if i.last > i.pdh {
            EntryEval::status(ItemStatus::Armed, format!("Above PDH {}; the 5-min bar closed at {}, not above it", rs(i.pdh), rs(bar.close)))
        } else {
            EntryEval::status(ItemStatus::Waiting, format!("{:.2}% below PDH {}", below_pct(i.last, i.pdh), rs(i.pdh)))
        };
    }
    let rvol = match i.rvol {
        Some(r) if r.is_finite() && r >= s.rvol_min => r,
        Some(r) => return EntryEval::status(ItemStatus::Armed, format!("5-min close {} above PDH {}, but RVol {r:.2} < {}", rs(bar.close), rs(i.pdh), s.rvol_min)),
        None => return EntryEval::status(ItemStatus::Armed, format!("5-min close {} above PDH {}, but no RVol yet", rs(bar.close), rs(i.pdh))),
    };
    let limit = entry_limit(s, i);
    if let Some(ev) = too_far(s, i, limit) {
        return ev;
    }
    let entry_no = i.entries_today + 1;
    let again = if entry_no > 1 { format!(" (re-entry {} after a stop-out)", entry_no - 1) } else { String::new() };
    EntryEval::Signal(EntrySignal {
        market: i.market.to_string(),
        at: closed_at,
        pdh: i.pdh,
        close: bar.close,
        last: i.last,
        rvol,
        day_low: i.day_low,
        atr_daily: i.atr_daily,
        entry_limit: limit,
        entry_no,
        reason: format!("5-min close {} above PDH {} with RVol {rvol:.2}{again}", rs(bar.close), rs(i.pdh)),
    })
}

/// On a tick: never a signal, only the status to show.
pub fn evaluate_tick(s: &Settings, i: &EntryInput, now_ms: i64) -> EntryEval {
    if let Some(ev) = gate(s, i, now_ms) {
        return ev;
    }
    if i.last <= i.pdh {
        return EntryEval::status(ItemStatus::Waiting, format!("{:.2}% below PDH {}", below_pct(i.last, i.pdh), rs(i.pdh)));
    }
    if let Some(ev) = too_far(s, i, entry_limit(s, i)) {
        return ev;
    }
    EntryEval::status(ItemStatus::Armed, format!("Above PDH {}; waiting for a 5-min close above it", rs(i.pdh)))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// 2026-12-14 at `h:m` IST, epoch ms UTC.
    pub fn at(h: i64, m: i64) -> i64 {
        1_797_206_400_000 - 19_800_000 + (h * 60 + m) * 60_000
    }

    fn bar_at(h: i64, m: i64, close: f64) -> Candle {
        Candle { open_time: at(h, m), open: close - 1.0, high: close + 1.0, low: close - 2.0, close, ..Candle::default() }
    }

    fn input() -> EntryInput<'static> {
        EntryInput { market: "index:RELIANCE_NS", pdh: 1000.0, last: 1005.0, day_low: 990.0, atr_daily: Some(30.0), rvol: Some(2.5), entries_today: 0, last_stopped_out: false, tick: 0.05 }
    }

    #[test]
    fn bar_rules_table() {
        let s = Settings::default();
        type Edit = fn(&mut EntryInput);
        /// Edit, bar time, bar close, status (`None`: a signal), reason fragment.
        type Case = (Edit, (i64, i64), f64, Option<ItemStatus>, &'static str);
        let cases: &[Case] = &[
            (|_| {}, (10, 0), 1004.0, None, "5-min close 1004.00 above PDH 1000.00 with RVol 2.50"),
            // The 09:15 bar closes at 09:20: inside the window.
            (|_| {}, (9, 15), 1004.0, None, "above PDH"),
            // The 13:55 bar closes at 14:00 exactly: still in.
            (|_| {}, (13, 55), 1004.0, None, "above PDH"),
            // The 14:00 bar closes at 14:05: out.
            (|_| {}, (14, 0), 1004.0, Some(ItemStatus::Skipped), "No new entries after 14:00"),
            (|_| {}, (9, 5), 1004.0, Some(ItemStatus::Waiting), "Entries open at 09:15"),
            (|_| {}, (10, 0), 1000.0, Some(ItemStatus::Armed), "closed at 1000.00, not above it"),
            (|i| i.last = 995.0, (10, 0), 999.0, Some(ItemStatus::Waiting), "0.50% below PDH"),
            (|i| i.rvol = Some(1.99), (10, 0), 1004.0, Some(ItemStatus::Armed), "RVol 1.99 < 2"),
            (|i| i.rvol = Some(2.0), (10, 0), 1004.0, None, "RVol 2.00"),
            (|i| i.rvol = None, (10, 0), 1004.0, Some(ItemStatus::Armed), "no RVol yet"),
            (|i| i.pdh = 0.0, (10, 0), 1004.0, Some(ItemStatus::Waiting), "No previous day's high"),
            // Gap-up: last 1029.97 → limit 1030.99997 → 1031.00 (> 1030): skipped.
            (|i| i.last = 1029.97, (9, 15), 1029.0, Some(ItemStatus::Skipped), "Entry 1031.00 is 3.10% above PDH 1000.00 (max 3%)"),
            // last 1028.95 → limit 1029.98 rounded up to 1030.00: exactly 3%, allowed.
            (|i| i.last = 1028.95, (9, 15), 1029.0, None, "above PDH"),
            // Re-entries.
            (|i| i.entries_today = 1, (11, 0), 1004.0, Some(ItemStatus::Done), "Re-entry only after a stop-out"),
            (|i| (i.entries_today, i.last_stopped_out) = (1, true), (11, 0), 1004.0, None, "(re-entry 1 after a stop-out)"),
            (|i| (i.entries_today, i.last_stopped_out) = (2, true), (11, 0), 1004.0, Some(ItemStatus::Done), "All 2 entries for today used"),
        ];
        for (k, (edit, (h, m), close, want, frag)) in cases.iter().enumerate() {
            let mut i = input();
            edit(&mut i);
            let ev = evaluate_bar(&s, &i, &bar_at(*h, *m, *close));
            match (want, &ev) {
                (None, EntryEval::Signal(sig)) => {
                    assert_eq!(sig.at, at(*h, *m) + 5 * 60_000, "case {k}");
                    assert_eq!(sig.entry_no, i.entries_today + 1);
                }
                (Some(st), EntryEval::Status { status, .. }) => assert_eq!(status, st, "case {k}: {ev:?}"),
                _ => panic!("case {k}: want {want:?}, got {ev:?}"),
            }
            assert!(ev.reason().contains(frag), "case {k}: {frag:?} not in {:?}", ev.reason());
        }
    }

    #[test]
    fn signal_carries_the_entry_limit_rounded_up_to_a_tick() {
        let s = Settings::default();
        let i = EntryInput { last: 1234.56, pdh: 1230.0, ..input() };
        let sig = evaluate_bar(&s, &i, &bar_at(10, 0, 1234.0)).signal().cloned().unwrap();
        // 1234.56 × 1.001 = 1235.79456 → 1235.80.
        assert_eq!(sig.entry_limit, 1235.80);
        assert_eq!(sig.day_low, 990.0);
        assert_eq!(sig.atr_daily, Some(30.0));
    }

    #[test]
    fn only_one_reentry_with_zero_reentries_setting() {
        let s = Settings { reentries: 0, ..Settings::default() };
        let i = EntryInput { entries_today: 1, last_stopped_out: true, ..input() };
        let ev = evaluate_bar(&s, &i, &bar_at(10, 0, 1004.0));
        assert_eq!(ev.item_status(), ItemStatus::Done);
        assert_eq!(ev.reason(), "All 1 entry for today used");
    }

    #[test]
    fn tick_rules_table() {
        let s = Settings::default();
        type Edit = fn(&mut EntryInput);
        let cases: &[(Edit, (i64, i64), ItemStatus, &str)] = &[
            (|_| {}, (10, 0), ItemStatus::Armed, "Above PDH 1000.00; waiting for a 5-min close above it"),
            (|i| i.last = 990.0, (10, 0), ItemStatus::Waiting, "1.00% below PDH"),
            (|i| i.last = 1000.0, (10, 0), ItemStatus::Waiting, "0.00% below PDH"),
            (|i| i.last = 1040.0, (10, 0), ItemStatus::Skipped, "above PDH 1000.00 (max 3%)"),
            (|_| {}, (9, 14), ItemStatus::Waiting, "Entries open at 09:15"),
            (|_| {}, (9, 15), ItemStatus::Armed, "Above PDH"),
            (|_| {}, (14, 0), ItemStatus::Armed, "Above PDH"),
            (|_| {}, (14, 1), ItemStatus::Skipped, "No new entries after 14:00"),
            (|i| i.entries_today = 1, (10, 0), ItemStatus::Done, "Re-entry only after a stop-out"),
        ];
        for (k, (edit, (h, m), want, frag)) in cases.iter().enumerate() {
            let mut i = input();
            edit(&mut i);
            let ev = evaluate_tick(&s, &i, at(*h, *m));
            assert_eq!(ev.item_status(), *want, "case {k}: {ev:?}");
            assert!(ev.reason().contains(frag), "case {k}: {frag:?} not in {:?}", ev.reason());
        }
        // 14:00:30 is after 14:00.
        assert_eq!(evaluate_tick(&s, &input(), at(14, 0) + 30_000).item_status(), ItemStatus::Skipped);
    }

    #[test]
    fn item_mode_inherits() {
        let s = Settings { mode: Mode::Auto, ..Settings::default() };
        assert_eq!(ItemMode::Inherit.effective(&s), Mode::Auto);
        assert_eq!(ItemMode::Off.effective(&s), Mode::Off);
        assert_eq!(ItemMode::Confirm.effective(&s), Mode::Confirm);
        assert_eq!(serde_json::to_string(&ItemStatus::InTrade).unwrap(), r#""in-trade""#);
    }
}
