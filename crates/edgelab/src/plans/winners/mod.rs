//! Winners study (Edge Lab → Run; docs/edgelab/winners-study.md): what the
//! stocks that rose far had in common, beside stocks with the same setup that
//! went nowhere. The fifth look at the same years. Everything below was fixed
//! before a result was seen.
//!
//! **A case** is a trend: from the first weekly close back over the 30-week
//! average to the first under it again ([`find`]). Its *setup* is the first day in
//! it the Screener's Trend template, Flat base or VCP hits, at most 30% under the
//! 52-week high, with ₹10 crore traded a day. Its *top* is the highest close from
//! there to the end. One case a trend.
//!
//! **A winner** rose 50% or more from the next open after the setup, by some
//! close before the end. **A failure** ended without 15%. A trend still going can
//! be a winner already and never a failure; of it no top and no end is told.
//!
//! **Traits** ([`traits`]) are read at the setup from what was known that day, and
//! judged ([`judge`]) winners against failures. **Stages** show the same figures at
//! the start, the setup, halfway, the top and the end; the top is known only
//! afterwards. **Signs** set the eight weeks before a winner's top against the
//! ordinary weeks of its own rise, where only weakness can be one. **The checklist** is chosen on setups up to
//! the end of 2022, as they stood at the end of 2023, and then held against setups from
//! 2024 on. Setups of the last nine months are compared nowhere.
//!
//! Not a trade: no costs, no stop, nobody sells at a top.

use std::collections::{BTreeMap, BTreeSet};

use super::mine::{self, Torn, YEAR};
use super::trade;
use super::*;
use crate::data::parse_day;
use find::{KINDS, Market, Picked, Ratings, Scan, Tally, Week, averages, pick, seen_of, weeks};
use judge::{Apart, Judged, Point, SOME, STRETCHES, judge, judge_own, middle, settle, steady};
use traits::{EIGHT, PROFIT, SALES, SIGNS, STATES, Stock, TEN, TRAITS, on_year, reports};

pub mod find;
pub mod judge;
pub mod stock;
pub mod traits;

/// Changes with what the study works out.
pub const VERSION: u32 = 2;
/// A winner's least rise and a failure's most, percent.
pub const WINNER: f64 = 50.0;
pub const FAILURE: f64 = 15.0;
/// Months whose setups are drawn together.
const BLOCK: usize = 12;
/// Days a setup is given before it is compared: failures end sooner than winners get to 50%.
const YOUNG: i64 = 274;
/// The checklist is chosen on setups a year or more before this day, as they stood on it, and held against setups from it on.
const SPLIT: &str = "2024-01-01";
const BEFORE: i64 = 365;
/// Blocks those years must have: there are four of them.
const EARLY_BLOCKS: usize = 4;
/// The most the checklist asks, the most two of its traits may say the same, and the chance one gets on it at.
const LISTED: usize = 5;
const ALIKE: f64 = 0.6;
const LUCK: f64 = 0.10;
/// Setups on both sides of a cut-off later on, for it to be told whether it held; and how much more often it must win, like
/// for like as well ([`SOME`]).
const SIDES: usize = 30;
const HELD: f64 = 1.2;
/// What tells winners from failures on prices of pure chance too, by the way a rise is measured (judge.rs).
pub const BUILT: [&str; 2] = ["overAverage", "range"];
/// Weeks drawn before the start and after the end.
const DRAWN: [usize; 2] = [26, 13];
pub const STAGES: [&str; 5] = ["start", "setup", "halfway", "top", "end"];

// ------------------------------------------------------------------ the answer

/// A trait, winners beside failures.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TraitRow {
    pub id: String,
    pub group: String,
    /// The middle value, or of a yes or no the share, percent.
    pub winners: Option<f64>,
    pub failures: Option<f64>,
    /// With the figure.
    pub known: [usize; 2],
    /// Where one in ten of all is under and one in ten over: what the picture runs from and to.
    pub from: f64,
    pub to: f64,
    pub apart: Apart,
}

/// A figure at each stage of a winner's rise: the middle one, and of how many.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StageRow {
    pub id: String,
    pub at: Vec<Option<f64>>,
    pub known: Vec<usize>,
}

/// The eight weeks to a winner's top against the ordinary weeks of its own rise.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SignRow {
    pub id: String,
    pub top: Option<f64>,
    pub middle: Option<f64>,
    pub known: usize,
    pub apart: Apart,
}

/// Setups, and those that became winners so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rate {
    pub n: usize,
    pub won: usize,
}

impl Rate {
    fn of<'a>(words: impl Iterator<Item = &'a str>) -> Self {
        words.fold(Self::default(), |r, w| Self { n: r.n + 1, won: r.won + (w == "winner") as usize })
    }

    fn part(&self) -> f64 {
        self.won as f64 / self.n.max(1) as f64
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub id: String,
    /// At or over the cut-off, or under it.
    pub over: bool,
    pub cut: f64,
    /// Setups with it and without, before the split and from it on.
    pub before: [Rate; 2],
    pub after: [Rate; 2],
    /// `held`, `not` or `few`.
    pub verdict: String,
}

/// Setups by some part of them: how many of the checklist they had, the market, a year, a kind of setup.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub id: String,
    pub before: Rate,
    pub after: Rate,
    pub failed: usize,
    pub going: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaseRow {
    pub symbol: String,
    /// As the chart has it (`RELIANCE_NS`); none for a company that has left.
    pub market: Option<String>,
    pub sector: Option<String>,
    /// Of [`KINDS`], those that hit on the day.
    pub setups: Vec<String>,
    pub start: String,
    pub setup: String,
    /// The next open.
    pub buy: String,
    pub top: String,
    pub end: Option<String>,
    /// `winner`, `failure`, `between` or `open`.
    pub outcome: String,
    /// `average`, a weekly close under it; `gone`, it stopped trading; `open`.
    pub ended: String,
    /// To the highest close, percent: from the next open after the setup, and from the start's close.
    pub rise: f64,
    pub rise_start: f64,
    /// From the top's close to the end's.
    pub back: Option<f64>,
    pub weeks: [f64; 3],
    /// Pocket pivots in the ten weeks to the setup, from it to the top, and in the eight weeks to the top.
    pub pivots: [usize; 3],
    /// In [`TRAITS`]' order.
    pub traits: Vec<Option<f64>>,
}

/// The market on the last session of a week; up and down 4% a day, the week's average.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MarketWeek {
    pub day: String,
    pub above20: Option<f64>,
    pub above50: Option<f64>,
    pub above200: Option<f64>,
    pub up4: f64,
    pub down4: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Score {
    pub stocks: usize,
    pub winners: usize,
    pub failures: usize,
    pub between: usize,
    /// Still going, winners aside; and the winners still going.
    pub open: usize,
    pub open_winners: usize,
    /// Setups that reached +25%, +50% and +100%.
    pub reached: [usize; 3],
    /// The middle winner whose trend is over: weeks from the setup to the top, its rise, and what went from the top to the end.
    pub weeks: Option<f64>,
    pub rise: Option<f64>,
    pub back: Option<f64>,
}

/// Trends that are no case, by why.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeftOut {
    pub trends: usize,
    pub no_setup: usize,
    pub far: usize,
    pub thin: usize,
    pub unbuyable: usize,
    pub torn: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WinnersResult {
    pub from: String,
    pub to: String,
    pub sessions: usize,
    pub stocks: usize,
    pub gone: usize,
    /// Companies with quarterly results kept, and yearly, of those with a case.
    pub with_results: [usize; 2],
    pub left: LeftOut,
    pub torn: Vec<Torn>,
    pub score: Score,
    /// Traits judged together; months that go together; up and down markets the cases fall in.
    pub tests: usize,
    pub block: usize,
    pub markets: usize,
    pub traits: Vec<TraitRow>,
    /// Winners whose trend is over, and those of them with ordinary weeks to hold the top against.
    pub finished: usize,
    pub long: usize,
    pub stages: Vec<StageRow>,
    pub signs: Vec<SignRow>,
    pub split: String,
    /// Setups of the year before the split: in neither part of the checklist.
    pub across: usize,
    /// Setups of the last nine months: in no comparison yet.
    #[serde(default)]
    pub young: usize,
    pub checks: Vec<Check>,
    /// By how many of the checklist a setup had, those with all its figures known.
    pub by_checks: Vec<Part>,
    pub all_checks: Part,
    pub by_market: Vec<Part>,
    pub by_year: Vec<Part>,
    pub by_setup: Vec<Part>,
    pub cases: Vec<CaseRow>,
    pub market: Vec<MarketWeek>,
    /// Each case drawn, in their order: kept beside the run, not in it.
    #[serde(skip)]
    pub stories: Vec<Story>,
}

/// Results on their day: growth on a year before, percent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Growth {
    pub day: String,
    pub end: String,
    pub sales: Option<f64>,
    pub profit: Option<f64>,
    /// `real`, `estimated` or `lag`: the day results are due.
    pub source: String,
}

/// One case's weeks, from half a year before its start to a quarter after its end.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Story {
    pub symbol: String,
    /// Each week's last day; open, high, low, close; volume; the 30-week average; pocket pivots in it.
    pub days: Vec<String>,
    pub prices: Vec<[f64; 4]>,
    pub volume: Vec<f64>,
    pub average: Vec<Option<f64>>,
    pub pivots: Vec<u8>,
    /// Weeks of these: the start, the setup, the top and the end.
    pub marks: [Option<usize>; 4],
    pub quarters: Vec<Growth>,
    pub years: Vec<Growth>,
}

// ------------------------------------------------------------------ one case

/// Kept to so many places: a file of thousands of cases is no place for sixteen.
fn to(v: f64, places: i32) -> f64 {
    let m = 10f64.powi(places);
    (v * m).round() / m
}

/// A figure's sureness to two places, its word already given.
fn tidy(a: Apart) -> Apart {
    let two = |v: Option<f64>| v.map(|v| to(v, 2));
    Apart { pairs: two(a.pairs), ci90: a.ci90.map(|c| c.map(|v| to(v, 2))), same_week: two(a.same_week), halves: a.halves.map(two), verdict: a.verdict }
}

fn rounded(v: Vec<Option<f64>>) -> Vec<Option<f64>> {
    v.into_iter().map(|v| v.filter(|v| v.is_finite()).map(|v| to(v, 2))).collect()
}

/// A price to the paisa, one under ₹10 finer.
fn price(v: f64) -> f64 {
    to(v, if v < 10.0 { 4 } else { 2 })
}

/// How far a trend went from a buy at the open of bar `buy`, by closes to bar `last`: percent.
pub fn rise(bars: &[DayBar], buy: usize, last: usize) -> f64 {
    (bars[buy..=last].iter().map(|b| b.close).fold(0.0, f64::max) / bars[buy].open - 1.0) * 100.0
}

/// What a case is, by its rise and whether its trend is over.
pub fn outcome(rise: f64, over: bool) -> &'static str {
    // Just 50% is a winner, just 15% no failure, whatever a division leaves behind.
    if rise >= WINNER - 1e-9 {
        "winner"
    } else if !over {
        "open"
    } else if rise < FAILURE - 1e-9 {
        "failure"
    } else {
        "between"
    }
}

struct Case {
    row: CaseRow,
    outcome: &'static str,
    /// Its rise unrounded.
    rise: f64,
    setup_day: Day,
    end_day: Option<Day>,
    /// The first close 50% over the price paid.
    won_day: Option<Day>,
    /// The market's session of the setup.
    at: usize,
    states: Option<Vec<Vec<Option<f64>>>>,
    /// The top's day; by sign what it was there, in the middle ordinary week, and how many of those it is over.
    signs: Option<(Day, Vec<Option<[f64; 3]>>)>,
    story: Story,
}

impl Case {
    /// Whether it had become a winner or failed by a day, by what was known before it; none: neither.
    fn by(&self, day: Day) -> &'static str {
        if self.won_day.is_some_and(|d| d < day) { "winner" } else { outcome(self.rise.min(WINNER - 1.0), self.end_day.is_some_and(|d| d < day)) }
    }

    /// What it is with all that came since.
    fn now(&self) -> &'static str {
        self.outcome
    }
}

enum Followed {
    Case(Box<Case>),
    Unbuyable,
    Torn(Day, f64),
}

fn growths(of: &[traits::Report], from: Day, to_day: Day) -> Vec<Growth> {
    let l: Vec<&traits::Report> = of.iter().collect();
    (0..l.len())
        .filter(|&i| (from..=to_day).contains(&l[i].shown))
        .map(|i| Growth { day: day_str(l[i].shown), end: day_str(l[i].end), sales: on_year(&l, i, SALES).map(|v| to(v, 1)), profit: on_year(&l, i, PROFIT).map(|v| to(v, 1)), source: l[i].source.into() })
        .filter(|g| g.sales.is_some() || g.profit.is_some())
        .collect()
}

fn follow(s: &Stock, info: (&str, Option<&StockInfo>), torn: &[(usize, f64)], trend: &find::Trend, hit: &find::Hit, gone: bool) -> Followed {
    let (p, bars, wk) = (s.p, s.p.bars, s.weeks);
    let start = &wk[trend.start];
    let last = trend.end.map_or(bars.len() - 1, |e| wk[e].last);
    let first = wk[(trend.start + 1).saturating_sub(find::WEEKS)].first.min((hit.bar + 1).saturating_sub(YEAR));
    if let Some((j, r)) = torn.iter().find(|(j, _)| *j > first && *j <= last) {
        return Followed::Torn(bars[*j].day, *r);
    }
    let Some(buy) = p.buy_after(hit.bar).filter(|b| *b <= last) else { return Followed::Unbuyable };
    let top = (hit.bar..=last).rev().max_by(|a, b| bars[*a].close.total_cmp(&bars[*b].close)).unwrap_or(hit.bar);
    let ended = if trend.end.is_some() { "average" } else if gone { "gone" } else { "open" };
    let rise = rise(bars, buy, last);
    let outcome = outcome(rise, ended != "open");
    let day = |i: usize| bars[i].day;
    let weeks_from = |a: usize, b: usize| to((day(b) - day(a)) as f64 / 7.0, 1);
    let finished = outcome == "winner" && ended == "average";
    let states = finished.then(|| [start.last, hit.bar, (hit.bar + top) / 2, top, last].map(|i| s.state(i)).to_vec());
    // The weeks' ends that share no session with the eight weeks to the top, nor with those to the setup.
    let ordinary: Vec<usize> = wk.iter().map(|w| w.last).filter(|&i| i >= hit.bar + EIGHT && i + EIGHT <= top).collect();
    let signs = (finished && !ordinary.is_empty()).then(|| {
        let all: Vec<Vec<Option<f64>>> = ordinary.iter().map(|&i| s.signs(i)).collect();
        let own = |(k, top): (usize, Option<f64>)| {
            let v: Vec<f64> = all.iter().filter_map(|a| a[k]).collect();
            let top = top.filter(|_| !v.is_empty())?;
            Some([top, judge::over_own(top, &v), median(v)])
        };
        (day(top), s.signs(top).into_iter().enumerate().map(own).collect())
    });
    let (a, b) = (trend.start.saturating_sub(DRAWN[0]), trend.end.map_or(wk.len() - 1, |e| (e + DRAWN[1]).min(wk.len() - 1)));
    let drawn = &wk[a..=b];
    // The week a bar is in; the one going on is not drawn.
    let mark = |i: usize| drawn.iter().position(|w| (w.first..=w.last).contains(&i));
    let symbol = info.0.split('#').next().unwrap_or(info.0).trim_end_matches("_NS").to_string();
    let story = Story {
        symbol: symbol.clone(),
        days: drawn.iter().map(|w| day_str(day(w.last))).collect(),
        prices: drawn.iter().map(|w| { let b = &bars[w.first..=w.last]; [b[0].open, b.iter().map(|b| b.high).fold(0.0, f64::max), b.iter().map(|b| b.low).fold(f64::MAX, f64::min), w.close].map(price) }).collect(),
        volume: drawn.iter().map(|w| bars[w.first..=w.last].iter().map(|b| b.volume).sum::<f64>().round()).collect(),
        average: s.average[a..=b].iter().map(|v| v.map(price)).collect(),
        pivots: drawn.iter().map(|w| s.count(&s.pivot, w.first, w.last) as u8).collect(),
        marks: [Some(trend.start - a), mark(hit.bar), mark(top).filter(|_| ended != "open"), trend.end.map(|e| e - a)],
        quarters: growths(&s.quarters, day(drawn[0].first), day(wk[b].last)),
        years: growths(&s.years, day(drawn[0].first), day(wk[b].last)),
    };
    let row = CaseRow {
        symbol,
        market: info.1.map(|i| i.symbol.clone()),
        sector: info.1.and_then(|i| i.sector.clone()),
        setups: KINDS.iter().enumerate().filter(|(k, _)| hit.bits >> k & 1 == 1).map(|(_, id)| id.to_string()).collect(),
        start: day_str(day(start.last)),
        setup: day_str(day(hit.bar)),
        buy: day_str(day(buy)),
        top: day_str(day(top)),
        end: (ended != "open").then(|| day_str(day(last))),
        outcome: outcome.into(),
        ended: ended.into(),
        rise: to(rise, 2),
        rise_start: to((bars[top].close / start.close - 1.0) * 100.0, 2),
        back: (ended != "open").then(|| to((bars[last].close / bars[top].close - 1.0) * 100.0, 2)),
        weeks: [weeks_from(start.last, top), weeks_from(hit.bar, top), weeks_from(top, last)],
        pivots: [((hit.bar + 1).saturating_sub(TEN), hit.bar), (hit.bar + 1, top), ((top + 1).saturating_sub(EIGHT), top)].map(|(a, b)| if a > b { 0 } else { s.count(&s.pivot, a, b) as usize }),
        traits: rounded(s.traits(start, hit.bar)),
    };
    let end_day = (ended != "open").then(|| day(last));
    Followed::Case(Box::new(Case { row, outcome, rise, setup_day: day(hit.bar), end_day, won_day: bars[buy..=last].iter().find(|b| (b.close / bars[buy].open - 1.0) * 100.0 >= WINNER - 1e-9).map(|b| b.day), at: p.at[hit.bar], states, signs, story }))
}

// ------------------------------------------------------------------ all of them

/// The market on each week that is over; `index`: a price of every session.
fn market_weeks(breadth: &Market, days: &[Day], index: &[DayBar]) -> Vec<MarketWeek> {
    let mut by_week: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    days.iter().enumerate().for_each(|(i, d)| by_week.entry(find::week_of(*d)).or_default().push(i));
    let known_weeks: BTreeSet<i64> = weeks(index, days).iter().map(|w: &Week| w.id).collect();
    by_week
        .into_iter()
        .filter(|(id, _)| known_weeks.contains(id))
        .map(|(_, at)| {
            let last = at[at.len() - 1];
            let a_day = |v: &[u32]| to(at.iter().map(|i| v[*i]).sum::<u32>() as f64 / at.len() as f64, 1);
            let [above20, above50, above200] = [0, 1, 2].map(|k| breadth.above[k][last].map(|v| to(v, 1)));
            MarketWeek { day: day_str(days[last]), above20, above50, above200, up4: a_day(&breadth.up4), down4: a_day(&breadth.down4) }
        })
        .collect()
}

/// What a case is, of those looked at.
type Word<'a> = dyn Fn(&Case) -> Option<&'static str> + 'a;

/// The traits' rows, judged together. `word`: what a case is, of those to be compared.
fn judged(cases: &[Case], word: &Word, markets: usize, least: usize) -> Vec<(Vec<Point>, Judged)> {
    let of: Vec<(&Case, bool)> = cases.iter().filter_map(|c| Some((c, word(c).filter(|w| matches!(*w, "winner" | "failure"))? == "winner"))).collect();
    let place = |id: &str| TRAITS.iter().position(|t| t.id == id).expect("a trait of that name");
    let [over, range] = BUILT.map(place);
    let kinds = judge::kinds(&of.iter().map(|(c, _)| (c.row.traits[over].unwrap_or(0.0), c.row.traits[range].unwrap_or(0.0))).collect::<Vec<_>>());
    TRAITS
        .iter()
        .enumerate()
        .map(|(k, t)| {
            // The two that make the kinds are not held to them.
            let kind = |i: usize| if BUILT.contains(&t.id) { 0 } else { kinds[i] };
            let points: Vec<Point> = of.iter().enumerate().filter_map(|(i, (c, won))| Some((c.setup_day, *won, c.row.traits[k]?, kind(i)))).collect();
            let j = judge(&points, BLOCK, (t.group == "market").then_some(markets), least);
            (points, j)
        })
        .collect()
}

fn rows(all: Vec<(Vec<Point>, Judged)>) -> Vec<TraitRow> {
    let (points, judged): (Vec<Vec<Point>>, Vec<Judged>) = all.into_iter().unzip();
    TRAITS
        .iter()
        .zip(points)
        .zip(settle(judged))
        .map(|((t, points), mut apart)| {
            if BUILT.contains(&t.id) && matches!(apart.verdict.as_str(), "strong" | "some") {
                apart.verdict = "built".into();
            }
            let of = |won: bool| points.iter().filter(|p| p.1 == won).map(|p| p.2).collect::<Vec<f64>>();
            let told = |v: Vec<f64>| if t.yes { (!v.is_empty()).then(|| mean(v.into_iter())) } else { middle(v) };
            let every: Vec<f64> = points.iter().map(|p| p.2).collect();
            let known = [of(true).len(), of(false).len()];
            let (from, until) = if t.yes { (0.0, 100.0) } else { (mine::at(&every, 0.1), mine::at(&every, 0.9)) };
            TraitRow { id: t.id.into(), group: t.group.into(), winners: told(of(true)).map(|v| to(v, 2)), failures: told(of(false)).map(|v| to(v, 2)), known, from, to: until, apart: tidy(apart) }
        })
        .collect()
}

fn meets(v: f64, over: bool, cut: f64) -> bool {
    (v >= cut) == over
}

/// What is asked of a setup: chosen on `early` alone, the surest first, none that says what one before it does.
fn choose(early: &[(Vec<Point>, Judged)], cases: &[Case], word: &Word) -> Vec<(usize, bool, f64)> {
    let mut sure: Vec<(f64, usize)> = early.iter().enumerate().filter_map(|(k, (_, j))| Some((j.p?, k)).filter(|(p, _)| *p < LUCK && !BUILT.contains(&TRAITS[k].id) && j.apart.pairs.is_some_and(|p| (p - 50.0).abs() >= SOME) && steady(&j.apart))).collect();
    sure.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut out: Vec<(usize, bool, f64)> = Vec::new();
    for (_, k) in sure {
        if out.len() == LISTED {
            break;
        }
        let same = |o: &(usize, bool, f64)| {
            let both: Vec<(f64, f64)> = cases.iter().filter(|c| word(c).is_some()).filter_map(|c| Some((c.row.traits[k]?, c.row.traits[o.0]?))).collect();
            both.len() >= 10 && judge::alike(&both).abs() > ALIKE
        };
        if out.iter().any(same) {
            continue;
        }
        let points = &early[k].0;
        let over = early[k].1.apart.pairs.is_some_and(|p| p > 50.0);
        let part = |won: bool, cut: f64| { let of = points.iter().filter(|p| p.1 == won); share(of.clone().filter(|p| meets(p.2, over, cut)).count(), of.count()) };
        // Of the round figures that leave a fair part on either side, the one that tells winners from failures best.
        let best = TRAITS[k]
            .cuts
            .iter()
            .filter(|&&cut| (15.0..=85.0).contains(&share(points.iter().filter(|p| meets(p.2, over, cut)).count(), points.len())))
            .map(|&cut| (part(true, cut) - part(false, cut), cut))
            .reduce(|a, b| if b.0 > a.0 { b } else { a });
        // Among all the setups, those between as well, it must have won so much more often there too.
        let won = |yes: bool, cut: f64| Rate::of(cases.iter().filter(|c| c.row.traits[k].is_some_and(|v| meets(v, over, cut) == yes)).filter_map(word)).part();
        if let Some((_, cut)) = best.filter(|b| b.0 > 0.0 && won(true, b.1) >= won(false, b.1) * HELD) {
            out.push((k, over, cut));
        }
    }
    out
}

/// The sectors a stock is read among. An industry and a sector may have one name: the screens read the industry's, else the
/// sector's.
fn groups_of(info: Option<&StockInfo>) -> [Option<String>; 2] {
    [info.and_then(|s| s.industry.as_ref()).map(|g| format!("i:{g}")), info.and_then(|s| s.sector.as_ref()).map(|g| format!("s:{g}"))]
}

/// Every company once: its trends, and of all of them the ratings and the market by session.
fn survey(stocks: &Stocks, infos: &std::collections::HashMap<String, StockInfo>, cancel: &AtomicBool, report: &dyn Fn(usize)) -> Result<(Vec<Scan>, Ratings, Market), RunError> {
    let (market, sessions) = (&stocks.market, stocks.market.days.len());
    let groups: BTreeSet<String> = stocks.names.iter().flat_map(|n| groups_of(infos.get(n)).into_iter().flatten()).collect();
    let tally = Tally::new(sessions, groups.into_iter());
    let scans: Vec<Scan> = each(stocks.names.len(), cancel, report, |i| {
        let bars = (stocks.bars)(i);
        find::scan(&Path::new(&bars, market), market, &groups_of(infos.get(&stocks.names[i])), &tally)
    })?;
    let ratings = Ratings::new(sessions, &scans);
    Ok((scans, ratings, Market::new(tally, market)))
}

/// All that is read of one stock, for `with`: the days its price tore apart, and whether it stopped trading.
#[allow(clippy::too_many_arguments)]
fn read<T>(src: &dyn DataSource, name: &str, info: Option<&StockInfo>, bars: &[DayBar], market: &Calendar, breadth: &Market, ratings: &Ratings, delivery: &[(Day, f64, f64)], lag: i64, with: impl FnOnce(&Stock, &[(usize, f64)], bool) -> T) -> T {
    let days = &market.days;
    let p = Path::new(bars, market);
    let (seen, wk) = (seen_of(bars), weeks(bars, days));
    let average = averages(&wk);
    // A company that has left: its ticker may be another's by now, and no page of its results is kept.
    let kept = |of: &dyn Fn(&str) -> Option<Vec<crate::data::Quarter>>| info.and_then(|s| of(&s.symbol)).unwrap_or_default();
    let (quarters, years) = (kept(&|s| src.quarters(s)), kept(&|s| src.years(s)));
    let results = if quarters.is_empty() && years.is_empty() { Vec::new() } else { src.results_days(name, bars) };
    let (pivot, snort) = traits::marks(&seen);
    let sector = groups_of(info).iter().flatten().find_map(|g| breadth.groups.get(g)).map(Vec::as_slice);
    let s = Stock { p: &p, seen: &seen, weeks: &wk, average: &average, pivot, snort, quarters: reports(&quarters, &results, Some(lag)), years: reports(&years, &results, None), delivery, sector, market: breadth, ratings };
    let gone = days.last().is_some_and(|l| bars.last().is_some_and(|b| l - b.day > FRESH));
    with(&s, &trade::torn(bars), gone)
}

pub fn run(src: &dyn DataSource, cfg: &RunConfig, cancel: &AtomicBool, progress: &dyn Fn(Progress)) -> Result<RunResult, RunError> {
    let tell = |phase: &str, done: usize, total: usize| progress(Progress { phase: phase.into(), done, total, ..Progress::default() });
    let (stocks, left_companies) = everyone(src, cancel, &tell)?;
    let market = &stocks.market;
    let (days, n) = (&market.days, stocks.names.len());
    let sessions = days.len();
    let infos: std::collections::HashMap<String, StockInfo> = src.companies().into_iter().map(|s| (s.symbol.clone(), s)).collect();
    let (scans, ratings, breadth) = survey(&stocks, &infos, cancel, &|d| tell("winfind", d, n))?;
    let mut left = LeftOut::default();
    let mut found: Vec<(usize, Vec<(find::Trend, find::Hit)>)> = Vec::new();
    for (i, scan) in scans.into_iter().enumerate() {
        let mut mine = Vec::new();
        for (trend, hits) in scan.trends {
            left.trends += 1;
            match pick(&hits, &ratings) {
                Picked::None => left.no_setup += 1,
                Picked::Far => left.far += 1,
                Picked::Thin => left.thin += 1,
                Picked::Setup(h) => mine.push((trend, h)),
            }
        }
        if !mine.is_empty() {
            found.push((i, mine));
        }
    }
    let delivery = src.delivery();
    let followed = each(found.len(), cancel, &|d| tell("winread", d, found.len()), |k| {
        let (i, trends) = &found[k];
        let (name, bars) = (&stocks.names[*i], (stocks.bars)(*i));
        read(src, name, infos.get(name), &bars, market, &breadth, &ratings, delivery.get(name).map_or(&[], Vec::as_slice), cfg.fundamentals_lag_days, |s, torn, gone| {
            let all: Vec<Followed> = trends.iter().map(|(t, h)| follow(s, (name, infos.get(name)), torn, t, h, gone)).collect();
            (*i as u32, [!s.quarters.is_empty(), !s.years.is_empty()], all)
        })
    })?;
    tell("winjudge", 0, 1);
    let mut cases: Vec<Case> = Vec::new();
    let mut torn: Vec<(u32, Day, f64)> = Vec::new();
    let mut with_results = [0; 2];
    for (stock, results, all) in followed {
        (0..2).for_each(|k| with_results[k] += results[k] as usize);
        for f in all {
            match f {
                Followed::Case(c) => cases.push(*c),
                Followed::Unbuyable => left.unbuyable += 1,
                Followed::Torn(day, r) => torn.push((stock, day, r)),
            }
        }
    }
    left.torn = torn.len();
    cases.sort_by(|a, b| a.setup_day.cmp(&b.setup_day).then_with(|| a.row.symbol.cmp(&b.row.symbol)));

    let is = |c: &Case, o: &str| c.row.outcome == o;
    let periods = breadth.periods();
    let split = parse_day(SPLIT).unwrap_or(0);
    let newest = days[sessions - 1];
    // What a case is called where it is compared: with all that came since, but for the newest; before the split, as it
    // stood then.
    let ripe = |c: &Case| c.setup_day <= newest - YOUNG;
    let all = |c: &Case| ripe(c).then(|| c.now());
    let early = |c: &Case| (c.setup_day < split - BEFORE).then(|| c.by(split));
    let late = |c: &Case| (c.setup_day >= split && ripe(c)).then(|| c.now());
    let markets = |word: &Word| cases.iter().filter(|c| matches!(word(c), Some("winner" | "failure"))).map(|c| periods[c.at]).collect::<BTreeSet<_>>().len();
    let all_markets = markets(&all);
    let trait_rows = rows(judged(&cases, &all, all_markets, STRETCHES));
    if cancel.load(Ordering::Relaxed) {
        return Err(RunError::Cancelled);
    }

    // The checklist: chosen on the early setups alone.
    let chosen = choose(&judged(&cases, &early, markets(&early), EARLY_BLOCKS), &cases, &early);
    let since = if chosen.is_empty() { Vec::new() } else { judged(&cases, &late, markets(&late), STRETCHES) };
    let checks: Vec<Check> = chosen
        .iter()
        .map(|&(k, over, cut)| {
            let side = |yes: bool| cases.iter().filter(move |c| c.row.traits[k].is_some_and(|v| meets(v, over, cut) == yes));
            let before = [true, false].map(|yes| Rate::of(side(yes).filter_map(early)));
            let after = [true, false].map(|yes| Rate::of(side(yes).filter_map(late)));
            let verdict = if after.iter().any(|r| r.n < SIDES) || after[0].won + after[1].won < SIDES { "few" } else if after[0].part() >= after[1].part() * HELD && since[k].1.apart.pairs.is_some_and(|p| (p - 50.0) * if over { 1.0 } else { -1.0 } >= SOME) { "held" } else { "not" };
            Check { id: TRAITS[k].id.into(), over, cut, before, after, verdict: verdict.into() }
        })
        .collect();
    let count = |c: &Case| chosen.iter().map(|&(k, over, cut)| c.row.traits[k].map(|v| meets(v, over, cut) as usize)).sum::<Option<usize>>();
    let part = |id: &str, before: &Word, after: &Word, keep: &dyn Fn(&Case) -> bool| {
        let [before, after] = [before, after].map(|w| cases.iter().filter(|c| keep(c)).filter_map(w).collect::<Vec<_>>());
        let of = |o: &str| before.iter().chain(&after).filter(|w| **w == o).count();
        Part { id: id.into(), before: Rate::of(before.iter().copied()), after: Rate::of(after.iter().copied()), failed: of("failure"), going: of("open") }
    };
    let listed = |id: &str, keep: &dyn Fn(&Case) -> bool| part(id, &early, &late, keep);
    let by_checks = if chosen.is_empty() { Vec::new() } else { (0..=chosen.len()).map(|k| listed(&k.to_string(), &|c| count(c) == Some(k))).collect() };
    let all_checks = listed("all", &|c| count(c).is_some());
    // The setups before the split and from it on, as they are now; by year every one, else but for the newest.
    let every = |id: &str, keep: &dyn Fn(&Case) -> bool| part(id, &|c| (c.setup_day < split).then(|| c.now()), &|c| (c.setup_day >= split).then(|| c.now()), keep);
    let above = |c: &Case| breadth.above[1][c.at];
    let by_market = [("weak", 0.0, 30.0), ("mixed", 30.0, 50.0), ("good", 50.0, 70.0), ("hot", 70.0, 101.0)].iter().map(|&(id, lo, hi)| every(id, &|c| ripe(c) && above(c).is_some_and(|v| (lo..hi).contains(&v)))).collect();
    let year = |c: &Case| c.row.setup[..4].to_string();
    let by_year = cases.iter().map(year).collect::<BTreeSet<_>>().into_iter().map(|y| every(&y, &|c| year(c) == y)).collect();
    let by_setup = KINDS.iter().map(|k| every(k, &|c| ripe(c) && c.row.setups.iter().any(|s| s == k))).collect();

    // Winners whose trend is over: their stages, and the weeks before their tops.
    let states: Vec<&Vec<Vec<Option<f64>>>> = cases.iter().filter_map(|c| c.states.as_ref()).collect();
    let stages = STATES
        .iter()
        .enumerate()
        .map(|(k, id)| {
            let of = |stage: usize| states.iter().filter_map(|s| s[stage][k]).collect::<Vec<f64>>();
            StageRow { id: id.to_string(), at: (0..STAGES.len()).map(|g| middle(of(g)).map(|v| to(v, 2))).collect(), known: (0..STAGES.len()).map(|g| of(g).len()).collect() }
        })
        .collect();
    let tops: Vec<_> = cases.iter().filter_map(|c| c.signs.as_ref()).collect();
    let own: Vec<Vec<(Day, [f64; 3])>> = (0..SIGNS.len()).map(|k| tops.iter().filter_map(|(d, s)| Some((*d, s[k]?))).collect()).collect();
    let told_own = settle(own.iter().map(|p| judge_own(&p.iter().map(|x| (x.0, x.1[1])).collect::<Vec<_>>(), BLOCK)).collect());
    let signs = SIGNS
        .iter()
        .zip(own)
        .zip(told_own)
        .map(|((id, p), mut apart)| {
            // The top is the highest close there was: strength before it is so on prices of chance too, and no sign.
            if apart.pairs.is_some_and(|p| p > 50.0) && matches!(apart.verdict.as_str(), "strong" | "some") {
                apart.verdict = "built".into();
            }
            let of = |k: usize| middle(p.iter().map(|x| x.1[k]).collect()).map(|v| to(v, 2));
            SignRow { id: id.to_string(), top: of(0), middle: of(2), known: p.len(), apart: tidy(apart) }
        })
        .collect();
    let over: Vec<&Case> = cases.iter().filter(|c| c.states.is_some()).collect();
    let told = |f: &dyn Fn(&CaseRow) -> Option<f64>| middle(over.iter().filter_map(|c| f(&c.row)).collect());
    let how = |o: &str| cases.iter().filter(|c| is(c, o)).count();
    let score = Score {
        stocks: cases.iter().map(|c| (&c.row.symbol, &c.row.market)).collect::<BTreeSet<_>>().len(),
        winners: how("winner"),
        failures: how("failure"),
        between: how("between"),
        open: how("open"),
        open_winners: cases.iter().filter(|c| is(c, "winner") && c.row.ended == "open").count(),
        reached: [25.0, 50.0, 100.0].map(|r| cases.iter().filter(|c| c.rise >= r - 1e-9).count()),
        weeks: told(&|r| Some(r.weeks[1])).map(|v| to(v, 1)),
        rise: told(&|r| Some(r.rise)),
        back: told(&|r| r.back),
    };
    let market_weeks = market_weeks(&breadth, days, &src.index_daily());
    let torn_days = mine::torn_list(&stocks.names, torn.into_iter());
    let result = WinnersResult {
        from: day_str(days[0]),
        to: day_str(days[sessions - 1]),
        sessions,
        stocks: n,
        gone: left_companies,
        with_results,
        left,
        torn: torn_days,
        score,
        tests: trait_rows.iter().filter(|r| r.apart.verdict != "few").count(),
        block: BLOCK,
        markets: all_markets,
        traits: trait_rows,
        finished: over.len(),
        long: tops.len(),
        stages,
        signs,
        split: SPLIT.into(),
        across: cases.iter().filter(|c| (split - BEFORE..split).contains(&c.setup_day)).count(),
        young: cases.iter().filter(|c| !ripe(c)).count(),
        checks,
        by_checks,
        all_checks,
        by_market,
        by_year,
        by_setup,
        market: market_weeks,
        stories: Vec::new(),
        cases: Vec::new(),
    };
    let (rows, stories) = cases.into_iter().map(|c| (c.row, c.story)).unzip();
    let result = WinnersResult { cases: rows, stories, ..result };
    tell("done", 1, 1);
    Ok(RunResult {
        mode: crate::config::Mode::Winners,
        setup: "winners-study".into(),
        setup_name: "Winners study".into(),
        from: Some(result.from.clone()),
        to: Some(result.to.clone()),
        days: sessions,
        data: DataUsed { stocks: n },
        winners: Some(result),
        ..RunResult::default()
    })
}
