//! What is measured of a stock and the market on a day, from nothing after it.
//!
//! **Results** count from the day they were known ([`Report`]): the day after a
//! real results day; where that day is only an estimate, not before the last day
//! the law gives; where none is known, 60 days after a quarter and 120 after a
//! year. Quarters are held against the same quarter a year before, years against
//! the year before; the two never meet in one figure.

use tradoor_screens::{self as screens, Bar};

use super::super::mine::YEAR;
use super::super::trade::Path;
use super::find::{Market, Ratings, WEEKS, Week, ctx, rule, week_of};
use crate::data::{Day, Quarter, ResultsDay};

/// A trait at the setup.
pub struct Trait {
    pub id: &'static str,
    pub group: &'static str,
    /// Yes (100) or no (0): told by its share, not its middle.
    pub yes: bool,
    /// The round figures the checklist may cut it at.
    pub cuts: &'static [f64],
}

const fn t(id: &'static str, group: &'static str, cuts: &'static [f64]) -> Trait {
    Trait { id, group, yes: false, cuts }
}
const fn yes(id: &'static str, group: &'static str) -> Trait {
    Trait { id, group, yes: true, cuts: &[50.0] }
}
const GROWTH: &[f64] = &[0.0, 10.0, 15.0, 20.0, 25.0, 30.0, 40.0, 50.0];
const BREADTH: &[f64] = &[30.0, 40.0, 50.0, 60.0, 70.0];

pub const TRAITS: [Trait; 31] = [
    t("profitTwo", "growth", GROWTH),
    t("salesTwo", "growth", GROWTH),
    t("profitNow", "growth", GROWTH),
    t("salesNow", "growth", GROWTH),
    yes("profitFaster", "growth"),
    t("margin", "growth", &[-2.0, 0.0, 2.0]),
    t("profitYear", "years", GROWTH),
    t("salesYear", "years", GROWTH),
    yes("profitYearFaster", "years"),
    t("marginYear", "years", &[-2.0, 0.0, 2.0]),
    t("rating", "price", &[70.0, 80.0, 85.0, 90.0, 95.0]),
    t("underHigh", "price", &[3.0, 5.0, 10.0, 15.0, 20.0]),
    t("baseWeeks", "price", &[4.0, 6.0, 8.0, 12.0, 20.0, 26.0]),
    t("baseDepth", "price", &[10.0, 15.0, 20.0, 25.0, 30.0]),
    t("range", "price", &[2.5, 3.0, 3.5, 4.0, 5.0]),
    t("tight", "price", &[70.0, 80.0, 90.0, 100.0]),
    t("overAverage", "price", &[5.0, 10.0, 15.0, 20.0, 30.0]),
    t("sinceStart", "price", &[4.0, 8.0, 12.0, 26.0]),
    t("yearRise", "price", &[0.0, 25.0, 50.0, 75.0, 100.0]),
    t("sector", "price", &[0.0, 5.0, 10.0, 15.0]),
    t("pivots", "volume", &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]),
    t("snorts", "volume", &[1.0, 2.0]),
    t("upDown", "volume", &[1.0, 1.25, 1.5, 2.0]),
    t("delivery", "volume", &[35.0, 40.0, 45.0, 50.0, 60.0]),
    t("turnover", "volume", &[15.0, 25.0, 50.0, 100.0]),
    t("above20", "market", BREADTH),
    t("above50", "market", BREADTH),
    t("above200", "market", BREADTH),
    t("upDays", "market", &[40.0, 50.0, 60.0, 70.0]),
    t("newHighs", "market", &[50.0, 60.0, 70.0, 80.0, 90.0]),
    yes("nifty200", "market"),
];

/// At a stage of the rise.
pub const STATES: [&str; 17] = ["above20", "above50", "above200", "up4", "down4", "newHighs", "profit", "sales", "profitYear", "salesYear", "pivotsMonth", "upDown", "overAverage", "rating", "underHigh", "range", "sector"];
/// Over the eight weeks to a day: at the top, and in the ordinary weeks before.
pub const SIGNS: [&str; 11] = ["pivots", "snorts", "upDown", "eightWeeks", "overAverage", "rating", "range", "above20", "above50", "upDays", "newHighs"];

/// The sessions pocket pivots are counted over: ten weeks; and before a top, eight.
pub const TEN: usize = 50;
pub const EIGHT: usize = 40;
const MONTH: f64 = 21.0;
/// A base holds within this from high to low, percent.
const BASE: f64 = 25.0;
/// Days after its end a quarter's or a year's figures are taken to be known, no results day being kept; and the most
/// one is still the latest.
const YEAR_LAG: i64 = 120;
const FRESH: [i64; 2] = [200, 500];

/// A quarter's or a year's results.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub end: Day,
    /// From this day's close on they count.
    pub known: Day,
    /// The day they are drawn on, and what that is: `real`, `estimated` or `lag`.
    pub shown: Day,
    pub source: &'static str,
    pub sales: Option<f64>,
    pub profit: Option<f64>,
}

/// The figures with the days they came, oldest first. `lag`: of a quarter; a year has its own.
pub fn reports(of: &[Quarter], days: &[ResultsDay], lag: Option<i64>) -> Vec<Report> {
    let mut out: Vec<Report> = of
        .iter()
        .map(|q| {
            let late = q.end + lag.unwrap_or(YEAR_LAG);
            let (known, shown, source) = days.iter().find(|d| d.quarter == q.end).map_or((late, late, "lag"), |d| (d.known, d.day, if d.estimated { "estimated" } else { "real" }));
            Report { end: q.end, known: known.max(q.end + 1), shown, source, sales: q.sales, profit: q.profit }
        })
        .collect();
    out.sort_by_key(|r| r.end);
    out
}

type Of = fn(&Report) -> Option<f64>;
pub const SALES: Of = |r| r.sales;
pub const PROFIT: Of = |r| r.profit;

/// The one so many days before `i`.
fn before(l: &[&Report], i: usize, days: std::ops::RangeInclusive<i64>) -> Option<usize> {
    l[..i].iter().rposition(|r| days.contains(&(l[i].end - r.end)))
}

/// Growth on a year before, percent; none on a base that is no profit.
pub fn on_year(l: &[&Report], i: usize, f: Of) -> Option<f64> {
    let (now, then) = (f(l[i])?, f(l[before(l, i, 350..=380)?])?);
    (then > 0.0).then(|| (now / then - 1.0) * 100.0)
}

/// What a set of reports says on a day.
struct Known<'a> {
    l: Vec<&'a Report>,
    last: usize,
}

impl<'a> Known<'a> {
    fn on(of: &'a [Report], day: Day, fresh: i64) -> Option<Self> {
        let l: Vec<&Report> = of.iter().filter(|r| r.known <= day).collect();
        let last = l.len().checked_sub(1).filter(|i| day - l[*i].end <= fresh)?;
        Some(Self { l, last })
    }

    fn growth(&self, f: Of) -> Option<f64> {
        on_year(&self.l, self.last, f)
    }

    /// The last quarter and the one before together, on the same two a year before.
    fn two(&self, f: Of) -> Option<f64> {
        let (l, a) = (&self.l, self.last);
        let b = before(l, a, 80..=100)?;
        let then = f(l[before(l, a, 350..=380)?])? + f(l[before(l, b, 350..=380)?])?;
        (then > 0.0).then_some(((f(l[a])? + f(l[b])?) / then - 1.0) * 100.0)
    }

    /// Growing faster than the report `back` days before did.
    fn faster(&self, back: std::ops::RangeInclusive<i64>) -> Option<f64> {
        let b = before(&self.l, self.last, back)?;
        Some(flag(self.growth(PROFIT)? > on_year(&self.l, b, PROFIT)?))
    }

    /// Profit out of 100 of sales, points more than a year before.
    fn margin(&self) -> Option<f64> {
        let of = |r: &Report| Some(r.profit? / r.sales.filter(|s| *s > 0.0)? * 100.0);
        Some(of(self.l[self.last])? - of(self.l[before(&self.l, self.last, 350..=380)?])?)
    }
}

fn flag(yes: bool) -> f64 {
    if yes { 100.0 } else { 0.0 }
}

/// A stock, and all that is read of it.
pub struct Stock<'a> {
    pub p: &'a Path<'a>,
    pub seen: &'a [Bar],
    pub weeks: &'a [Week],
    pub average: &'a [Option<f64>],
    /// By bar: a pocket pivot, a Bull Snort.
    pub pivot: Vec<bool>,
    pub snort: Vec<bool>,
    pub quarters: Vec<Report>,
    pub years: Vec<Report>,
    pub delivery: &'a [(Day, f64, f64)],
    pub sector: Option<&'a [Option<f32>]>,
    pub market: &'a Market,
    pub ratings: &'a Ratings,
}

/// The Screener's Pocket pivot and Bull Snort, day by day.
pub fn marks(seen: &[Bar]) -> (Vec<bool>, Vec<bool>) {
    let pivot = rule("pocket-pivot");
    (0..seen.len()).map(|i| (i >= 50 && pivot(&ctx(seen, i)).is_some(), screens::bull_snort(seen, i).is_some())).unzip()
}

/// The part of the last `n` sessions to `at` with more stocks up 4% than down, percent.
fn up_days(m: &Market, at: usize, n: usize) -> Option<f64> {
    let from = (at + 1).checked_sub(n)?;
    Some((from..=at).filter(|&i| m.up4[i] > m.down4[i]).count() as f64 / n as f64 * 100.0)
}

fn new_highs(m: &Market, at: usize, n: usize) -> Option<f64> {
    let from = (at + 1).checked_sub(n)?;
    let (h, l) = (m.highs[from..=at].iter().sum::<u32>(), m.lows[from..=at].iter().sum::<u32>());
    (h + l > 0).then(|| h as f64 / (h + l) as f64 * 100.0)
}

impl Stock<'_> {
    pub fn count(&self, of: &[bool], from: usize, to: usize) -> f64 {
        of[from.min(to + 1)..=to].iter().filter(|v| **v).count() as f64
    }

    /// Of the `n` bars to `i`.
    fn last(&self, of: &[bool], i: usize, n: usize) -> Option<f64> {
        (i + 1 >= n + 50).then(|| self.count(of, i + 1 - n, i))
    }

    fn rating(&self, i: usize) -> Option<f64> {
        let from = i.checked_sub(YEAR)?;
        screens::rs_score(&self.seen[from..=i]).map(|s| self.ratings.of(self.p.at[i], s) as f64)
    }

    fn year(&self, i: usize) -> &[Bar] {
        &self.seen[(i + 1).saturating_sub(YEAR)..=i]
    }

    fn under_high(&self, i: usize) -> f64 {
        (1.0 - self.seen[i].close / screens::highest(self.year(i))) * 100.0
    }

    /// The close over the average of the 30 weeks to it, this one so far, percent.
    pub fn over_average(&self, i: usize) -> Option<f64> {
        let done = self.weeks.partition_point(|w| w.id < week_of(self.seen[i].day));
        let from = done.checked_sub(WEEKS - 1)?;
        let c = self.seen[i].close;
        Some((c / ((self.weeks[from..done].iter().map(|w| w.close).sum::<f64>() + c) / WEEKS as f64) - 1.0) * 100.0)
    }

    /// Volume on days up over volume on days down, `n` days.
    fn up_down(&self, i: usize, n: usize) -> Option<f64> {
        let (mut up, mut down) = (0.0, 0.0);
        for w in self.seen[i.checked_sub(n)?..=i].windows(2) {
            if w[1].close > w[0].close { up += w[1].volume } else if w[1].close < w[0].close { down += w[1].volume }
        }
        (down > 0.0).then(|| up / down)
    }

    fn sector(&self, i: usize) -> Option<f64> {
        self.sector?.get(self.p.at[i])?.map(f64::from)
    }

    /// The traits on bar `i`; `start`: the week its trend began.
    pub fn traits(&self, start: &Week, i: usize) -> Vec<Option<f64>> {
        let (s, at, m) = (self.seen, self.p.at[i], self.market);
        let day = s[i].day;
        let at_start = Known::on(&self.quarters, s[start.last].day, FRESH[0]);
        let (now, year) = (Known::on(&self.quarters, day, FRESH[0]), Known::on(&self.years, day, FRESH[1]));
        let window = &s[(i + 1).saturating_sub(screens::KEPT)..=i];
        let base = {
            let (mut high, mut low, mut n) = (f64::MIN, f64::MAX, 0);
            for b in self.year(i).iter().rev() {
                (high, low) = (high.max(b.high), low.min(b.low));
                if (1.0 - low / high) * 100.0 > BASE {
                    break;
                }
                n += 1;
            }
            n as f64 / 5.0
        };
        let ten = &s[(i + 1).saturating_sub(TEN)..=i];
        let delivery: Vec<f64> = self.delivery.iter().filter(|d| d.0 <= day && d.0 > day - 28).map(|d| d.1).collect();
        let out = vec![
            at_start.as_ref().and_then(|k| k.two(PROFIT)),
            at_start.as_ref().and_then(|k| k.two(SALES)),
            now.as_ref().and_then(|k| k.growth(PROFIT)),
            now.as_ref().and_then(|k| k.growth(SALES)),
            now.as_ref().and_then(|k| k.faster(80..=100)),
            now.as_ref().and_then(|k| k.margin()),
            year.as_ref().and_then(|k| k.growth(PROFIT)),
            year.as_ref().and_then(|k| k.growth(SALES)),
            year.as_ref().and_then(|k| k.faster(350..=380)),
            year.as_ref().and_then(|k| k.margin()),
            self.rating(i),
            Some(self.under_high(i)),
            Some(base),
            Some((1.0 - screens::lowest(ten) / screens::highest(ten)) * 100.0),
            screens::adr(window, 20, 0),
            screens::adr(window, 10, 0).zip(screens::adr(window, 50, 10)).filter(|a| a.1 > 0.0).map(|(a, b)| a / b * 100.0),
            self.over_average(i),
            Some((week_of(day) - start.id) as f64),
            i.checked_sub(YEAR).map(|b| (s[i].close / s[b].close - 1.0) * 100.0),
            self.sector(i),
            self.last(&self.pivot, i, TEN),
            self.last(&self.snort, i, TEN),
            self.up_down(i, TEN),
            (delivery.len() >= 10).then(|| delivery.iter().sum::<f64>() / delivery.len() as f64),
            self.p.value(i).map(|v| v / 1e7),
            m.above[0][at],
            m.above[1][at],
            m.above[2][at],
            up_days(m, at, 20),
            new_highs(m, at, 20),
            m.nifty200[at].map(flag),
        ];
        debug_assert_eq!(out.len(), TRAITS.len());
        out
    }

    /// [`STATES`] on bar `i`.
    pub fn state(&self, i: usize) -> Vec<Option<f64>> {
        let (s, at, m) = (self.seen, self.p.at[i], self.market);
        let day = s[i].day;
        let (now, year) = (Known::on(&self.quarters, day, FRESH[0]), Known::on(&self.years, day, FRESH[1]));
        let five = |v: &[u32]| (at >= 4).then(|| v[at - 4..=at].iter().sum::<u32>() as f64 / 5.0);
        let window = &s[(i + 1).saturating_sub(screens::KEPT)..=i];
        vec![
            m.above[0][at],
            m.above[1][at],
            m.above[2][at],
            five(&m.up4),
            five(&m.down4),
            new_highs(m, at, 20),
            now.as_ref().and_then(|k| k.growth(PROFIT)),
            now.as_ref().and_then(|k| k.growth(SALES)),
            year.as_ref().and_then(|k| k.growth(PROFIT)),
            year.as_ref().and_then(|k| k.growth(SALES)),
            self.last(&self.pivot, i, TEN).map(|n| n / TEN as f64 * MONTH),
            self.up_down(i, TEN),
            self.over_average(i),
            self.rating(i),
            Some(self.under_high(i)),
            screens::adr(window, 20, 0),
            self.sector(i),
        ]
    }

    /// [`SIGNS`] over the eight weeks to bar `i`.
    pub fn signs(&self, i: usize) -> Vec<Option<f64>> {
        let (s, at, m) = (self.seen, self.p.at[i], self.market);
        vec![
            self.last(&self.pivot, i, EIGHT),
            self.last(&self.snort, i, EIGHT),
            self.up_down(i, EIGHT),
            i.checked_sub(EIGHT).map(|b| (s[i].close / s[b].close - 1.0) * 100.0),
            self.over_average(i),
            self.rating(i),
            screens::adr(&s[..=i], EIGHT, 0),
            m.above[0][at],
            m.above[1][at],
            up_days(m, at, EIGHT),
            new_highs(m, at, EIGHT),
        ]
    }
}
