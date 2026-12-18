//! Point-in-time growth: what the quarterly results said on a given day.
//!
//! A quarter's figures count from its end + `lag` days (60 by default: Indian
//! listed companies must file within 45 days of a quarter's end, 60 of the
//! year's; we do not keep the real filing dates, so the conservative bound is
//! used). On a day, the latest usable quarter is compared with the quarter
//! ending about a year before it (350 to 380 days earlier, so a missing column
//! never pairs the wrong quarters). Growth is undefined when the year-ago
//! figure is zero or negative (a loss turning into a profit is not "+x%").

use serde::{Deserialize, Serialize};

use crate::data::{Day, Quarter};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Growth {
    /// The quarter used, its last day.
    pub quarter_end: Option<Day>,
    pub sales_yoy: Option<f64>,
    pub profit_yoy: Option<f64>,
}

fn yoy(now: Option<f64>, then: Option<f64>) -> Option<f64> {
    match (now, then) {
        (Some(n), Some(t)) if t > 0.0 && n.is_finite() => Some((n / t - 1.0) * 100.0),
        _ => None,
    }
}

/// The growth known on `day` from `quarters` (oldest first).
pub fn growth_on(quarters: &[Quarter], day: Day, lag: i64) -> Growth {
    let Some(i) = quarters.iter().rposition(|q| q.end + lag <= day) else { return Growth::default() };
    let q = quarters[i];
    let year_ago = quarters[..i].iter().rev().find(|p| (350..=380).contains(&(q.end - p.end)));
    Growth { quarter_end: Some(q.end), sales_yoy: year_ago.and_then(|p| yoy(q.sales, p.sales)), profit_yoy: year_ago.and_then(|p| yoy(q.profit, p.profit)) }
}

/// The first day any growth figure is usable from `quarters`: the earliest
/// quarter that has a year-ago partner, plus the lag.
pub fn first_usable(quarters: &[Quarter], lag: i64) -> Option<Day> {
    quarters.iter().enumerate().find(|(i, q)| quarters[..*i].iter().any(|p| (350..=380).contains(&(q.end - p.end)))).map(|(_, q)| q.end + lag)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::parse_day;

    fn q(end: &str, sales: f64, profit: f64) -> Quarter {
        Quarter { end: parse_day(end).unwrap(), sales: Some(sales), profit: Some(profit) }
    }

    fn quarters() -> Vec<Quarter> {
        vec![
            q("2023-03-31", 100.0, 10.0),
            q("2023-06-30", 100.0, 10.0),
            q("2023-09-30", 100.0, 10.0),
            q("2023-12-31", 100.0, -5.0),
            q("2024-03-31", 130.0, 15.0),
            q("2024-06-30", 120.0, 11.0),
            q("2024-09-30", 150.0, 20.0),
            q("2024-12-31", 160.0, 8.0),
        ]
    }

    #[test]
    fn only_quarters_known_by_the_day_count() {
        let qs = quarters();
        let d = |s: &str| parse_day(s).unwrap();
        // Mar 2024 results are usable from 30 May 2024 (31 Mar + 60 days), not a day before.
        let before = growth_on(&qs, d("2024-05-29"), 60);
        assert_eq!(before.quarter_end, Some(d("2023-12-31")));
        // Dec 2023 against Dec 2022, which is not kept: no figure, not a wrong one.
        assert_eq!((before.sales_yoy, before.profit_yoy), (None, None));
        let on = growth_on(&qs, d("2024-05-30"), 60);
        assert_eq!(on.quarter_end, Some(d("2024-03-31")));
        assert_eq!(on.sales_yoy.map(|v| v.round()), Some(30.0));
        assert_eq!(on.profit_yoy.map(|v| v.round()), Some(50.0));
        // Dec 2024 against Dec 2023's loss: profit growth undefined, sales +60%.
        let late = growth_on(&qs, d("2025-06-01"), 60);
        assert_eq!((late.sales_yoy.map(|v| v.round()), late.profit_yoy), (Some(60.0), None));
        // Nothing usable before the first quarter's lag.
        assert_eq!(growth_on(&qs, d("2023-04-01"), 60), Growth::default());
        assert_eq!(first_usable(&qs, 60), Some(d("2024-03-31") + 60));
    }

    #[test]
    fn a_missing_column_never_pairs_the_wrong_quarters() {
        let mut qs = quarters();
        qs.remove(1); // Jun 2023 gone
        let d = |s: &str| parse_day(s).unwrap();
        let g = growth_on(&qs, d("2024-09-01"), 60);
        assert_eq!(g.quarter_end, Some(d("2024-06-30")));
        assert_eq!(g.sales_yoy, None, "Jun 2024 has no Jun 2023 to compare with");
    }
}
