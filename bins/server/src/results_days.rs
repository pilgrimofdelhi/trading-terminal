//! A stock's results days, one a quarter: the day its board approved the
//! quarter's financial results, for the chart's results marks and the
//! reactions (indices.rs `chart_events`, Stock 360, the info box).
//!
//! Real days first, from what is kept here:
//! - NSE's board meetings files (`bm` of each day's PR zip, about five years
//!   kept: bhavcopy.rs `results_meetings_of`): the meeting NSE listed to
//!   consider the results; where a meeting was listed again (re-scheduled),
//!   the latest listing's day;
//! - else the company's results filings (NSE's feeds and daily announcements
//!   files, BSE, screener.in): the earliest of the quarter's, and an "Outcome
//!   of Board Meeting" that says it approved financial results.
//!
//! Only where neither gives a quarter a day, an **estimate**: the trading day
//! with the largest volume spike (against its 20 days before) between the
//! quarter's end + 20 days and the regulatory deadline (45 days; 60 for the
//! March quarter, the year's audited results), or the first trading day after
//! it (results filed after the close on the last day trade the next), and
//! only a clear one: RVol at least 2, and at least 1.5 times any other day's
//! in the window. No clear spike, no estimate. An estimate is always marked
//! as one (`estimated`), never shown as an announced day.

use std::collections::BTreeMap;

use tradoor_core::time::{civil_from_days, days_from_civil};

/// The latest of a quarter's results days kept: later ones are another quarter's results filed late.
const LATEST_AFTER_END: i64 = 120;
/// The estimate's window opens this many days after the quarter's end.
const WINDOW_FROM: i64 = 20;
/// Days before a day whose average volume it is measured against.
const RVOL_DAYS: usize = 20;
/// The least RVol an estimate is made on.
const SPIKE_RVOL: f64 = 2.0;
/// How far above every other day of the window (bar the days next to it) the spike must be.
const CLEAR_BY: f64 = 1.5;
/// Quarters estimated: the last five years'.
const ESTIMATED_QUARTERS: usize = 20;

/// A quarter's results day.
#[derive(Clone, Debug, PartialEq)]
pub struct ResultsDay {
    /// Days since the epoch (Mumbai's day).
    pub day: i64,
    /// The quarter's last day.
    pub quarter: i64,
    pub estimated: bool,
    /// `nse-board-meeting`, `filing` or `volume-spike`.
    pub source: &'static str,
    /// What it rests on, in words.
    pub note: String,
}

/// A real day one source gives.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub day: i64,
    /// NSE's board meetings: the day it was listed. None for a filing.
    pub listed: Option<i64>,
    /// The words it came with (a period they name is read from them).
    pub text: String,
}

/// The last day of the quarter before `day` (31 Mar, 30 Jun, 30 Sep, 31 Dec).
pub fn quarter_end_before(day: i64) -> i64 {
    let (y, m, _) = civil_from_days(day);
    // The quarter `day` is in starts on the 1st of month 1, 4, 7 or 10: the day before it.
    let start = (m - 1) / 3 * 3 + 1;
    days_from_civil(y, start, 1) - 1
}

/// The day a quarter's results are due by: 45 days after it, 60 after March's.
pub fn deadline(quarter: i64) -> i64 {
    let (_, m, _) = civil_from_days(quarter);
    quarter + if m == 3 { 60 } else { 45 }
}

/// A quarter's name: `Sep 2024`.
pub fn quarter_name(quarter: i64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (y, m, _) = civil_from_days(quarter);
    format!("{} {y}", MONTHS[m as usize - 1])
}

/// The quarter end a text names after "ended": "period ended September 30, 2024",
/// "PERIOD ENDED: 30-Jun-2024", "quarter ended 31st March 2025". None where it names none.
pub fn period_ended(text: &str) -> Option<i64> {
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let lower = text.to_ascii_lowercase();
    let at = lower.find("ended")? + "ended".len();
    let words: Vec<String> = lower[at..]
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '-' | '/' | ':' | '.'))
        .filter(|w| !w.is_empty())
        .take(3)
        .map(|w| w.trim_end_matches("st").trim_end_matches("nd").trim_end_matches("rd").trim_end_matches("th").to_string())
        .collect();
    let [a, b, c] = words.as_slice() else { return None };
    let month = |w: &str| MONTHS.iter().position(|m| w.starts_with(m)).map(|i| i as u32 + 1);
    let (d, m) = match (a.parse::<u32>(), month(a)) {
        (Ok(d), _) => (d, month(b)?),
        (_, Some(m)) => (b.parse().ok()?, m),
        _ => return None,
    };
    let y: i64 = c.parse().ok()?;
    if !(1..=31).contains(&d) || !(1990..2200).contains(&y) || m % 3 != 0 {
        return None;
    }
    let day = days_from_civil(y, m, d);
    // A quarter's last day only.
    (quarter_end_before(day + 1) == day).then_some(day)
}

/// Whether a filing marks the day results came out: a results filing, or a board
/// meeting's outcome that approved them; not a newspaper copy, a clarification or a delay.
pub fn is_results_filing(category: &str, subject: &str, text: &str) -> bool {
    let words = format!("{subject} {text}").to_ascii_lowercase();
    if ["newspaper", "clarification", "delay", "non-submission", "reply to"].iter().any(|w| words.contains(w)) {
        return false;
    }
    match category {
        "results" => true,
        "board" => subject.to_ascii_lowercase().contains("outcome") && words.contains("financial result"),
        _ => false,
    }
}

/// What is kept here of a ticker's results days: NSE's board meetings, and of its announcements (day, subject, summary)
/// those that say results came out.
pub fn candidates(meetings: &[crate::bhavcopy::ResultsMeeting], announced: &[(i64, String, String)]) -> [Vec<Candidate>; 2] {
    [
        meetings.iter().map(|m| Candidate { day: m.day, listed: Some(m.listed), text: m.purpose.clone() }).collect(),
        announced.iter().filter(|(_, subject, text)| is_results_filing(crate::filings::category_of(subject, text), subject, text)).map(|(day, subject, text)| Candidate { day: *day, listed: None, text: format!("{subject} {text}") }).collect(),
    ]
}

/// The quarter a real day is of: the period its words name, else the quarter before
/// it; none where the day is too long after it (a late filing of an old quarter).
fn quarter_of(c: &Candidate) -> Option<i64> {
    let q = period_ended(&c.text).unwrap_or_else(|| quarter_end_before(c.day));
    (c.day > q && c.day - q <= LATEST_AFTER_END).then_some(q)
}

/// The real results day of each quarter, up to `today`: NSE's board meeting (the
/// latest listing of the quarter's), else the quarter's earliest results filing.
pub fn real_days(meetings: &[Candidate], filings: &[Candidate], today: i64) -> BTreeMap<i64, ResultsDay> {
    let mut out: BTreeMap<i64, ResultsDay> = BTreeMap::new();
    let mut listed_at: BTreeMap<i64, (i64, i64)> = BTreeMap::new();
    for m in meetings.iter().filter(|m| m.day <= today) {
        let Some(q) = quarter_of(m) else { continue };
        let key = (m.listed.unwrap_or(i64::MIN), m.day);
        if listed_at.get(&q).is_some_and(|&had| had >= key) {
            continue;
        }
        listed_at.insert(q, key);
        out.insert(q, ResultsDay { day: m.day, quarter: q, estimated: false, source: "nse-board-meeting", note: format!("NSE's board meeting: {}", m.text.trim()) });
    }
    for f in filings.iter().filter(|f| f.day <= today) {
        let Some(q) = quarter_of(f) else { continue };
        match out.get(&q) {
            Some(had) if had.source == "nse-board-meeting" || had.day <= f.day => {}
            _ => {
                out.insert(q, ResultsDay { day: f.day, quarter: q, estimated: false, source: "filing", note: format!("Results filed: {}", f.text.trim()) });
            }
        }
    }
    out
}

/// The day of a clear volume spike in a quarter's results window, and its RVol;
/// none where the window has no clear one or is not over yet. `bars`: day and
/// volume, oldest first. Each day's RVol reads only it and the 20 days before it.
pub fn estimate(bars: &[(i64, f64)], quarter: i64) -> Option<(i64, f64)> {
    let (from, due) = (quarter + WINDOW_FROM, deadline(quarter));
    // The window: from its opening to the deadline, and the first trading day after it.
    let start = bars.partition_point(|b| b.0 < from);
    let past_due = bars.partition_point(|b| b.0 <= due);
    // The window not over (no trading day after the deadline yet): no estimate while it can still change.
    if past_due >= bars.len() {
        return None;
    }
    let end = past_due + 1;
    let rvol = |i: usize| -> Option<f64> {
        let before = &bars[i.checked_sub(RVOL_DAYS)?..i];
        let avg = before.iter().map(|b| b.1).sum::<f64>() / RVOL_DAYS as f64;
        (avg > 0.0 && bars[i].1.is_finite()).then(|| bars[i].1 / avg)
    };
    let read: Vec<(usize, f64)> = (start..end).filter_map(|i| Some((i, rvol(i)?))).collect();
    let &(top, top_rvol) = read.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    if top_rvol < SPIKE_RVOL {
        return None;
    }
    // The days next to it are the same news trading on (or leaking): not a rival.
    let rival = read.iter().filter(|(i, _)| i.abs_diff(top) > 1).map(|r| r.1).fold(0.0, f64::max);
    (top_rvol >= CLEAR_BY * rival).then_some((bars[top].0, top_rvol))
}

/// Every quarter's results day: the real ones, and estimates for the last five
/// years' quarters that have none (the window over, the bars covering it).
/// A company that files half-yearly (its real days in March's and September's
/// quarters only) gets no estimate for the other two.
pub fn merged(real: BTreeMap<i64, ResultsDay>, bars: &[(i64, f64)], today: i64) -> Vec<ResultsDay> {
    let mut out = real;
    let months: std::collections::HashSet<u32> = out.values().map(|r| civil_from_days(r.quarter).1).collect();
    let half_yearly = out.len() >= 2 && months.iter().all(|m| *m == 3 || *m == 9);
    if let Some(first) = bars.first().map(|b| b.0) {
        let mut q = quarter_end_before(today);
        for _ in 0..ESTIMATED_QUARTERS {
            let month = civil_from_days(q).1;
            if q + WINDOW_FROM - (RVOL_DAYS as i64 * 7 / 5) < first {
                break;
            }
            if !out.contains_key(&q) && !(half_yearly && (month == 6 || month == 12)) {
                if let Some((day, rvol)) = estimate(bars, q) {
                    let note = format!(
                        "Estimated: no announced results day is kept for the quarter ended {}. This is the day with the largest volume spike ({rvol:.1}× its 20-day average) between {} and {} days after the quarter, the results deadline. Not an announced date.",
                        quarter_name(q),
                        WINDOW_FROM,
                        deadline(q) - q
                    );
                    out.insert(q, ResultsDay { day, quarter: q, estimated: true, source: "volume-spike", note });
                }
            }
            q = quarter_end_before(q);
        }
    }
    out.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i64, m: u32, day: u32) -> i64 {
        days_from_civil(y, m, day)
    }

    /// Weekdays from `from` to `to`, a volume of 100 each, with `spikes` (day, volume) set.
    fn bars(from: i64, to: i64, spikes: &[(i64, f64)]) -> Vec<(i64, f64)> {
        (from..=to).filter(|x| (x + 3).rem_euclid(7) < 5).map(|x| (x, spikes.iter().find(|s| s.0 == x).map_or(100.0, |s| s.1))).collect()
    }

    #[test]
    fn quarters_and_deadlines() {
        assert_eq!(quarter_end_before(d(2024, 11, 12)), d(2024, 9, 30));
        assert_eq!(quarter_end_before(d(2024, 10, 1)), d(2024, 9, 30));
        assert_eq!(quarter_end_before(d(2024, 9, 30)), d(2024, 6, 30));
        assert_eq!(quarter_end_before(d(2025, 2, 3)), d(2024, 12, 31));
        assert_eq!(deadline(d(2024, 9, 30)), d(2024, 11, 14));
        assert_eq!(deadline(d(2025, 3, 31)), d(2025, 5, 30), "the year's audited results: 60 days");
        assert_eq!(quarter_name(d(2024, 9, 30)), "Sep 2024");
    }

    #[test]
    fn periods_read_from_nse_s_words() {
        assert_eq!(period_ended("To consider and approve the Unaudited financial results for the period ended September 30, 2024"), Some(d(2024, 9, 30)));
        assert_eq!(period_ended("RELATING TO:First Quarter |PERIOD:Quarterly |PERIOD ENDED: 30-Jun-2024"), Some(d(2024, 6, 30)));
        assert_eq!(period_ended("for the quarter and year ended 31st March, 2025"), Some(d(2025, 3, 31)));
        assert_eq!(period_ended("the period ended Jun 30, 2024 and Fund Raising"), Some(d(2024, 6, 30)));
        assert_eq!(period_ended("financial results for the quarter"), None);
        assert_eq!(period_ended("ended 15 August 2024"), None, "no quarter's end");
    }

    #[test]
    fn which_filings_mark_results() {
        assert!(is_results_filing("results", "Financial results: First Quarter, period ended 30-Jun-2024", ""));
        assert!(is_results_filing("board", "Outcome of Board Meeting", "Approved the unaudited financial results for the quarter ended September 30, 2024"));
        assert!(!is_results_filing("board", "Board Meeting Intimation", "To consider financial results"), "an intimation is not the day");
        assert!(!is_results_filing("results", "Clarification - Financial Results", ""));
        assert!(!is_results_filing("results", "Reasons for Delayed/Non-submission of Financial Results", ""));
        assert!(!is_results_filing("order", "Bagging/Receiving of orders", "financial results"));
    }

    #[test]
    fn nse_s_meeting_wins_and_a_re_scheduled_one_replaces_it() {
        let today = d(2025, 1, 1);
        let meet = |listed: i64, day: i64| Candidate { day, listed: Some(listed), text: "Financial Results for the period ended September 30, 2024".into() };
        let file = |day: i64, text: &str| Candidate { day, listed: None, text: text.into() };
        // Listed for the 14th, then re-scheduled to the 25th; a filing on the 26th.
        let real = real_days(&[meet(d(2024, 11, 5), d(2024, 11, 14)), meet(d(2024, 11, 14), d(2024, 11, 25))], &[file(d(2024, 11, 26), "results")], today);
        let q = &real[&d(2024, 9, 30)];
        assert_eq!((q.day, q.source, q.estimated), (d(2024, 11, 25), "nse-board-meeting", false));
        // No meeting for June's: the earliest filing of the quarter.
        let real = real_days(&[], &[file(d(2024, 8, 14), "results"), file(d(2024, 8, 9), "results")], today);
        assert_eq!(real[&d(2024, 6, 30)].day, d(2024, 8, 9));
        // A filing of a long-gone period: no results day of now.
        let real = real_days(&[], &[file(d(2024, 11, 3), "PERIOD ENDED: 30-Jun-2023")], today);
        assert!(real.is_empty());
        // A meeting yet to come is no results day gone by.
        assert!(real_days(&[meet(d(2024, 12, 20), d(2025, 1, 10))], &[], today).is_empty());
    }

    #[test]
    fn the_estimate_finds_the_clear_spike_in_the_window() {
        let q = d(2024, 9, 30);
        // A spike of 5× on 12 Nov (43 days on); the day after trades 2×.
        let b = bars(d(2024, 7, 1), d(2024, 12, 31), &[(d(2024, 11, 12), 500.0), (d(2024, 11, 13), 200.0)]);
        let (day, rvol) = estimate(&b, q).unwrap();
        assert_eq!(day, d(2024, 11, 12));
        assert!((rvol - 5.0).abs() < 1e-9);
        // The first trading day after the deadline (Thu 14 Nov) counts: results after the close on the last day.
        let b = bars(d(2024, 7, 1), d(2024, 12, 31), &[(d(2024, 11, 15), 400.0)]);
        assert_eq!(estimate(&b, q).map(|e| e.0), Some(d(2024, 11, 15)));
    }

    #[test]
    fn the_estimate_keeps_to_the_window() {
        let q = d(2024, 9, 30);
        // Spikes before quarter + 20 and after the deadline: none.
        let b = bars(d(2024, 7, 1), d(2024, 12, 31), &[(d(2024, 10, 15), 900.0), (d(2024, 11, 25), 900.0)]);
        assert_eq!(estimate(&b, q), None);
        // March's quarter: 60 days, to 30 May.
        let b = bars(d(2025, 1, 1), d(2025, 7, 31), &[(d(2025, 5, 28), 600.0)]);
        assert_eq!(estimate(&b, d(2025, 3, 31)).map(|e| e.0), Some(d(2025, 5, 28)));
        // The window not over yet: none, whatever it holds so far.
        let b = bars(d(2024, 7, 1), d(2024, 11, 13), &[(d(2024, 11, 12), 900.0)]);
        assert_eq!(estimate(&b, q), None);
    }

    #[test]
    fn no_clear_spike_no_estimate() {
        let q = d(2024, 9, 30);
        // Under 2×.
        assert_eq!(estimate(&bars(d(2024, 7, 1), d(2024, 12, 31), &[(d(2024, 11, 12), 190.0)]), q), None);
        // Two spikes of a size, days apart: which is the results day is not clear.
        assert_eq!(estimate(&bars(d(2024, 7, 1), d(2024, 12, 31), &[(d(2024, 10, 28), 400.0), (d(2024, 11, 12), 450.0)]), q), None);
        // No volume at all.
        assert_eq!(estimate(&bars(d(2024, 7, 1), d(2024, 12, 31), &[]).iter().map(|b| (b.0, 0.0)).collect::<Vec<_>>(), q), None);
    }

    #[test]
    fn real_days_win_over_estimates() {
        let today = d(2025, 1, 20);
        let b = bars(d(2024, 1, 1), d(2025, 1, 17), &[(d(2024, 8, 9), 500.0), (d(2024, 11, 12), 500.0), (d(2024, 11, 5), 100.0)]);
        // NSE's meeting for September's quarter is on the 8th, not the spike's 12th.
        let real = real_days(&[Candidate { day: d(2024, 11, 8), listed: Some(d(2024, 10, 31)), text: "Financial Results".into() }], &[], today);
        let all = merged(real, &b, today);
        let sep = all.iter().find(|r| r.quarter == d(2024, 9, 30)).unwrap();
        assert_eq!((sep.day, sep.estimated), (d(2024, 11, 8), false));
        let jun = all.iter().find(|r| r.quarter == d(2024, 6, 30)).unwrap();
        assert_eq!((jun.day, jun.estimated, jun.source), (d(2024, 8, 9), true, "volume-spike"));
        assert!(jun.note.contains("Estimated") && jun.note.contains("Not an announced date"));
        // December's window is not over on 20 Jan: none.
        assert!(all.iter().all(|r| r.quarter != d(2024, 12, 31)));
        // Oldest first, a quarter each.
        assert!(all.windows(2).all(|w| w[0].quarter < w[1].quarter));
    }

    #[test]
    fn a_half_yearly_filer_gets_no_quarter_estimates() {
        let today = d(2025, 1, 20);
        let b = bars(d(2023, 1, 1), d(2025, 1, 17), &[(d(2024, 8, 9), 500.0)]);
        let meet = |day: i64| Candidate { day, listed: Some(day - 7), text: "Financial Results".into() };
        let real = real_days(&[meet(d(2024, 5, 20)), meet(d(2024, 11, 10))], &[], today);
        assert!(merged(real, &b, today).iter().all(|r| !r.estimated), "June's spike is not taken for results it does not file");
    }
}
