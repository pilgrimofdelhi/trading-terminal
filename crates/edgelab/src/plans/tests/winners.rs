//! The Winners study: each definition by hand and against the live screens, nothing read ahead, results on their day, and
//! markets where a trait tells and where none does.

use std::collections::HashMap;

use super::super::winners::find::{self, near as within, trends, week_of, weeks};
use super::super::winners::judge::{Judged, Point, alike, judge, settle};
use super::super::winners::traits::{TRAITS, reports};
use super::super::winners::{CaseRow, WinnersResult, outcome, rise};
use super::*;
use crate::data::{Quarter, ResultsDay, parse_day};

fn unit(seed: u64) -> impl FnMut() -> f64 {
    let mut s = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    move || {
        s ^= s >> 12;
        s ^= s << 25;
        s ^= s >> 27;
        (s.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// A market with what the study reads besides prices.
struct Kept {
    m: Made_,
    delivery: HashMap<String, Vec<(Day, f64, f64)>>,
    quarters: HashMap<String, Vec<Quarter>>,
    years: HashMap<String, Vec<Quarter>>,
    came: Vec<ResultsDay>,
}

impl DataSource for Kept {
    fn stocks(&self) -> Vec<StockInfo> {
        self.m.stocks().into_iter().enumerate().map(|(i, s)| StockInfo { sector: Some(["Metals", "Banks", "Drugs"][i % 3].into()), ..s }).collect()
    }
    fn daily(&self, symbol: &str) -> Vec<DayBar> {
        self.m.daily(symbol)
    }
    fn index_daily(&self) -> Vec<DayBar> {
        self.m.index_daily()
    }
    fn gone(&self, c: &AtomicBool) -> Vec<(StockInfo, Vec<DayBar>)> {
        self.m.gone(c)
    }
    fn intraday(&self, _: &str, _: Day, _: Day) -> Vec<tradoor_core::Candle> {
        Vec::new()
    }
    fn index_intraday(&self, _: Day, _: Day) -> Vec<tradoor_core::Candle> {
        Vec::new()
    }
    fn quarters(&self, symbol: &str) -> Option<Vec<Quarter>> {
        self.quarters.get(symbol).cloned()
    }
    fn years(&self, symbol: &str) -> Option<Vec<Quarter>> {
        self.years.get(symbol).cloned()
    }
    fn results_days(&self, _: &str, _: &[DayBar]) -> Vec<ResultsDay> {
        self.came.clone()
    }
    fn delivery(&self) -> HashMap<String, Vec<(Day, f64, f64)>> {
        self.delivery.clone()
    }
    fn intraday_span(&self, _: &str) -> Option<(Day, Day)> {
        None
    }
}

/// Stocks with long runs up and down of `edge` a day, their volume by chance.
fn market(seed: u64, edge: f64, stocks: usize, days: usize) -> Kept {
    let mut m = random_market(seed, edge, stocks, days);
    let mut unit = unit(seed + 77);
    m.stocks.iter_mut().flat_map(|s| &mut s.1).for_each(|b| b.volume *= 0.3 + 2.0 * unit().powi(3));
    Kept { m, delivery: HashMap::new(), quarters: HashMap::new(), years: HashMap::new(), came: Vec::new() }
}

fn study(m: &dyn DataSource) -> WinnersResult {
    crate::run::run(m, &RunConfig { mode: crate::config::Mode::Winners, ..RunConfig::default() }, &AtomicBool::new(false), &|_| {}).unwrap().winners.unwrap()
}

fn d(s: &str) -> Day {
    parse_day(s).unwrap()
}

fn on(day: Day, close: f64) -> DayBar {
    DayBar { day, open: close, high: close, low: close, close, volume: 1.0 }
}

#[test]
fn a_week_is_its_last_close_and_counts_once_over() {
    // Monday 1 January 2024 on; a Friday with no session in the second week.
    let mut days: Vec<Day> = crate::synth::weekdays(d("2024-01-01"), 14);
    days.retain(|x| *x != d("2024-01-12"));
    let bars: Vec<DayBar> = days.iter().enumerate().map(|(i, x)| on(*x, 100.0 + i as f64)).collect();
    // The last session is Thursday 18 January: that week is still going on.
    let w = weeks(&bars, &days);
    assert_eq!(w.iter().map(|w| (w.first, w.last, w.close)).collect::<Vec<_>>(), [(0, 4, 104.0), (5, 8, 108.0)]);
    assert_eq!(days[w[1].known], d("2024-01-11"), "known from the market's last session of it");
    // Friday's close ends it.
    let more = [days.clone(), vec![d("2024-01-19")]].concat();
    let mut held = bars.clone();
    held.push(on(d("2024-01-19"), 120.0));
    assert_eq!(weeks(&held, &more).len(), 3);
    // A stock that did not trade on that Friday: its week is known when the market's is.
    assert_eq!(weeks(&bars, &more).last().map(|w| (w.last, w.close, more[w.known])), Some((12, 112.0, d("2024-01-19"))));
}

#[test]
fn a_trend_begins_over_the_average_after_a_week_under_it() {
    // An average of 100 all along, to tell by hand.
    let of = |closes: &[f64]| {
        let w: Vec<find::Week> = closes.iter().enumerate().map(|(i, c)| find::Week { id: i as i64, first: i, last: i, known: i, close: *c }).collect();
        trends(&w, &vec![Some(100.0); w.len()]).iter().map(|t| (t.start, t.end)).collect::<Vec<_>>()
    };
    // Over it from the first week known: no beginning was seen.
    assert_eq!(of(&[101.0, 102.0, 99.0, 98.0, 101.0, 103.0]), [(4, None)]);
    // On the line is neither over nor under.
    assert_eq!(of(&[99.0, 100.0, 101.0, 100.0, 102.0, 99.0, 101.0, 98.0]), [(2, Some(5)), (6, Some(7))]);
    // Thirty weeks before there is one.
    let w: Vec<find::Week> = (0..31).map(|i| find::Week { id: i, first: 0, last: 0, known: 0, close: i as f64 }).collect();
    let a = find::averages(&w);
    assert_eq!((a[28], a[29], a[30]), (None, Some(14.5), Some(15.5)));
}

#[test]
fn the_edges_are_on_the_side_they_were_said_to_be() {
    assert!(within(70.0, 100.0) && within(84.7 * 0.7, 84.7) && !within(69.99, 100.0));
    assert_eq!([(50.0, true), (50.0, false), (49.99, true), (49.99, false), (15.0, true), (14.99, true), (14.99, false), (-20.0, true)].map(|(r, over)| outcome(r, over)), ["winner", "winner", "between", "open", "between", "failure", "open", "failure"]);
    // From an open of 100, closes 150 and 115: just there. A high over it is no close.
    let bars = |top: f64| [on(1, 99.0), DayBar { open: 100.0, high: 180.0, ..on(2, 101.0) }, on(3, top), on(4, 90.0), on(5, 500.0)];
    assert_eq!((outcome(rise(&bars(150.0), 1, 3), true), outcome(rise(&bars(115.0), 1, 3), true)), ("winner", "between"));
    let odd = [DayBar { open: 71.3, ..on(1, 71.0) }, on(2, 71.3 * 1.5)];
    assert_eq!(outcome(rise(&odd, 0, 1), true), "winner");
}

/// What a case should be, worked out anew by the plainest means, its setup by the live screens themselves.
#[test]
fn every_case_is_what_the_live_screens_and_a_plain_count_say() {
    let k = market(5, 0.0035, 60, 760);
    let r = study(&k);
    assert!(r.cases.len() > 25 && r.score.winners > 3 && r.score.failures > 3, "{:?} {}", r.score, r.cases.len());
    let l = r.left;
    assert_eq!(l.trends, l.no_setup + l.far + l.thin + l.unbuyable + l.torn + r.cases.len());
    assert!(r.stories.len() == r.cases.len() && r.stories.iter().zip(&r.cases).all(|(s, c)| s.symbol == c.symbol && s.days[s.marks[0].unwrap()] == c.start));
    let days: Vec<Day> = k.m.nifty.iter().map(|b| b.day).collect();
    let all: Vec<Vec<tradoor_screens::Bar>> = k.m.stocks.iter().map(|s| find::seen_of(&s.1)).collect();
    let mut lists: HashMap<usize, Vec<Vec<usize>>> = HashMap::new();
    let mut hits = |stock: usize, i: usize| -> Vec<&'static str> {
        let of = lists.entry(i).or_insert_with(|| {
            let listed: Vec<tradoor_screens::Listed> = all.iter().map(|b| tradoor_screens::Listed { market: String::new(), ticker: String::new(), name: None, bars: &b[(i + 1).saturating_sub(tradoor_screens::KEPT)..=i], delivery: &[], fin: None, group: None, sector: None }).collect();
            let ev = tradoor_screens::evaluate(&listed, None);
            find::KINDS.map(|k| ev.lists[tradoor_screens::RULES.iter().position(|r| r.0 == k).unwrap()].iter().map(|f| f.stock).collect()).to_vec()
        });
        find::KINDS.iter().zip(of.iter()).filter(|(_, l)| l.contains(&stock)).map(|x| *x.0).collect()
    };
    for (c, _) in r.cases.iter().zip(0..40) {
        let stock = k.m.stocks.iter().position(|s| Some(&s.0) == c.market.as_ref()).unwrap();
        let b = &k.m.stocks[stock].1;
        let at = |s: &str| days.iter().position(|x| *x == d(s)).unwrap();
        // Closes of the weeks, Fridays here.
        let fridays: Vec<usize> = (0..days.len()).filter(|&i| (days[i] + 3).rem_euclid(7) == 4).collect();
        let week = |i: usize| fridays.iter().position(|f| *f == i).unwrap();
        let avg = |w: usize| fridays[w - 29..=w].iter().map(|&i| b[i].close).sum::<f64>() / 30.0;
        let (start, setup) = (at(&c.start), at(&c.setup));
        let w = week(start);
        assert!(b[start].close > avg(w) && b[fridays[w - 1]].close < avg(w - 1), "{c:?}");
        let end = (w + 1..fridays.len()).find(|&x| b[fridays[x]].close < avg(x)).map(|x| fridays[x]);
        assert_eq!(end.map(|e| day_str(days[e])), c.end);
        // The first day of the trend with all that is asked.
        let fits = |i: usize| b[i].close >= 0.7 * b[(i + 1).saturating_sub(252)..=i].iter().map(|b| b.high).fold(0.0, f64::max);
        for i in start.max(252)..setup {
            assert!(hits(stock, i).is_empty() || !fits(i), "{} had one on {}: {:?}", c.symbol, day_str(days[i]), hits(stock, i));
        }
        assert_eq!((hits(stock, setup), fits(setup)), (c.setups.iter().map(String::as_str).collect(), true));
        // Top and rise.
        let last = end.unwrap_or(b.len() - 1);
        let most = |from: usize| b[from..=last].iter().map(|b| b.close).fold(0.0, f64::max);
        near((b[at(&c.top)].close, most(setup)).0, most(setup));
        assert!((c.rise - (most(setup + 1) / b[setup + 1].open - 1.0) * 100.0).abs() < 0.006 && c.buy == day_str(days[setup + 1]));
        assert_eq!(c.outcome, outcome((most(setup + 1) / b[setup + 1].open - 1.0) * 100.0, end.is_some()));
        // Its pocket pivots, counted by the rule's own words.
        let pivot = |i: usize| {
            let vol = |i: usize| b[i].volume;
            let downs = (i - 10..i).filter(|&j| b[j].close < b[j - 1].close).map(vol).fold(0.0, f64::max);
            b[i].close > b[i - 1].close && vol(i) > downs && b[i].close > b[i - 49..=i].iter().map(|b| b.close).sum::<f64>() / 50.0
        };
        assert_eq!(c.pivots, [(setup - 49..=setup).filter(|&i| pivot(i)).count(), (setup + 1..=at(&c.top)).filter(|&i| pivot(i)).count(), (at(&c.top) - 39..=at(&c.top)).filter(|&i| pivot(i)).count()]);
    }
}

#[test]
fn a_trend_still_going_is_never_a_failure_and_a_company_that_left_ends_there() {
    let mut k = market(9, 0.0035, 90, 900);
    // A third of the stocks stop half way.
    let half = k.m.nifty[600].day;
    k.m.gone = k.m.stocks.drain(..30).map(|(s, mut b)| (s.replace("_NS", "#1"), { b.retain(|b| b.day < half); b })).collect();
    let r = study(&k);
    let of = |e: &str| r.cases.iter().filter(|c| c.ended == e).collect::<Vec<_>>();
    assert!(!of("open").is_empty() && of("open").iter().all(|c| c.end.is_none() && c.back.is_none() && matches!(c.outcome.as_str(), "winner" | "open") && (c.outcome == "winner") == (c.rise >= 50.0)));
    assert!(!of("gone").is_empty() && of("gone").iter().all(|c| c.market.is_none() && c.sector.is_none() && d(c.end.as_ref().unwrap()) < half));
    assert_eq!(r.score.open + r.score.open_winners, of("open").len());
    assert!(r.finished <= r.score.winners - r.score.open_winners);
    // A price nobody split for: that trend is out, counted and named.
    let c = r.cases.iter().find(|c| c.ended == "average" && c.market.is_some()).unwrap().clone();
    let from = d(&c.setup);
    let bars = &mut k.m.stocks.iter_mut().find(|s| Some(&s.0) == c.market.as_ref()).unwrap().1;
    bars.iter_mut().filter(|b| b.day > from).for_each(|b| (b.open, b.high, b.low, b.close, b.volume) = (b.open / 5.0, b.high / 5.0, b.low / 5.0, b.close / 5.0, b.volume * 5.0));
    let t = study(&k);
    assert!(t.left.torn >= 1 && t.torn.iter().any(|x| x.symbol == c.symbol) && !t.cases.iter().any(|x| x.symbol == c.symbol && x.setup == c.setup));
}

fn cut(k: &Kept, upto: Day) -> Kept {
    let to = |v: &[(String, Vec<DayBar>)]| v.iter().map(|(s, b)| (s.clone(), b.iter().filter(|b| b.day <= upto).copied().collect())).collect();
    Kept { m: Made_ { stocks: to(&k.m.stocks), gone: Vec::new(), nifty: k.m.nifty.iter().filter(|b| b.day <= upto).copied().collect() }, delivery: k.delivery.clone(), quarters: k.quarters.clone(), years: k.years.clone(), came: k.came.clone() }
}

fn results(k: &mut Kept, seed: u64) {
    let mut unit = unit(seed);
    let ends = |y: i64| ["03-31", "06-30", "09-30", "12-31"].map(|e| d(&format!("{y}-{e}")));
    for (s, _) in &k.m.stocks {
        let all: Vec<Quarter> = (2017..2024).flat_map(ends).map(|end| Quarter { end, sales: Some(100.0 + unit() * 50.0), profit: Some(10.0 + unit() * 10.0) }).collect();
        k.years.insert(s.clone(), all.iter().filter(|q| day_str(q.end).ends_with("03-31")).copied().collect());
        k.quarters.insert(s.clone(), all);
    }
    k.came = (2017..2024).flat_map(ends).enumerate().filter(|(i, _)| i % 3 > 0).map(|(i, quarter)| ResultsDay { quarter, day: quarter + 25, known: if i % 3 == 1 { quarter + 26 } else { quarter + 46 }, estimated: i % 3 == 2 }).collect();
}

#[test]
fn nothing_after_the_setup_is_in_its_traits() {
    let mut k = market(13, 0.0035, 70, 1_000);
    results(&mut k, 3);
    k.delivery = k.m.stocks.iter().map(|(s, b)| (s.clone(), b.iter().enumerate().map(|(i, b)| (b.day, 30.0 + (i % 37) as f64, 1.0)).collect())).collect();
    let whole = study(&k);
    // Every trait is there for some of them.
    for (i, t) in TRAITS.iter().enumerate() {
        assert!(whole.cases.iter().any(|c| c.traits[i].is_some()), "{}", t.id);
    }
    let mut same = 0;
    // A Tuesday, a Friday.
    for i in [702, 860] {
        let upto = k.m.nifty[i].day;
        let short = study(&cut(&k, upto));
        let key = |c: &CaseRow| (c.symbol.clone(), c.start.clone(), c.setup.clone(), c.setups.clone(), c.traits.clone());
        let known: Vec<_> = whole.cases.iter().filter(|c| d(&c.setup) < upto).map(key).collect();
        assert_eq!(short.cases.iter().map(key).collect::<Vec<_>>(), known, "as of {}", day_str(upto));
        same += known.len();
    }
    assert!(same > 60, "{same}");
}

#[test]
fn results_count_from_the_day_they_were_known_and_the_two_kinds_never_meet() {
    let q = |end: &str, v: f64| Quarter { end: d(end), sales: Some(v), profit: Some(v) };
    let end = d("2023-06-30");
    let real = ResultsDay { quarter: end, day: end + 30, known: end + 31, estimated: false };
    let told = |days: &[ResultsDay], lag| reports(&[q("2023-06-30", 1.0)], days, lag).pop().map(|r| (r.known - end, r.shown - end, r.source)).unwrap();
    assert_eq!(told(&[real], Some(60)), (31, 30, "real"));
    assert_eq!(told(&[ResultsDay { known: end + 46, estimated: true, ..real }], Some(60)), (46, 30, "estimated"));
    assert_eq!((told(&[], Some(60)), told(&[], None)), ((60, 60, "lag"), (120, 120, "lag")));
    // A quarter's end itself is never the day.
    assert_eq!(told(&[ResultsDay { known: end - 3, ..real }], Some(60)).0, 1);
    // Quarters alone: no yearly figure; years alone: no quarterly one, whatever they hold.
    let mut k = market(13, 0.0035, 40, 800);
    results(&mut k, 3);
    let place = |g: &str| TRAITS.iter().enumerate().filter(|(_, t)| t.group == g).map(|x| x.0).collect::<Vec<_>>();
    let known = |r: &WinnersResult, g: &str| r.cases.iter().map(|c| place(g).iter().filter(|&&i| c.traits[i].is_some()).count()).sum::<usize>();
    let years = std::mem::take(&mut k.years);
    let r = study(&k);
    assert!(known(&r, "growth") > 50 && known(&r, "years") == 0 && r.stories.iter().all(|s| s.years.is_empty()) && r.with_results[1] == 0);
    (k.years, k.quarters) = (years, HashMap::new());
    let r = study(&k);
    assert!(known(&r, "years") > 50 && known(&r, "growth") == 0 && r.stories.iter().all(|s| s.quarters.is_empty()));
    assert!(r.traits.iter().filter(|t| t.group == "growth").all(|t| t.known == [0, 0] && t.winners.is_none() && t.apart.pairs.is_none() && t.apart.verdict == "few"));
    // By hand: sales doubled on the year, the quarter before up by half; seen the day they are known, not the day before.
    let quarters = [q("2022-03-31", 100.0), q("2022-06-30", 100.0), q("2023-03-31", 150.0), q("2023-06-30", 200.0)];
    let l = reports(&quarters, &[real], Some(60));
    let all: Vec<_> = l.iter().collect();
    assert_eq!([2, 3].map(|i| super::super::winners::traits::on_year(&all, i, super::super::winners::traits::SALES)), [Some(50.0), Some(100.0)]);
    let loss = reports(&[q("2022-06-30", -5.0), q("2023-06-30", 5.0)], &[], Some(60));
    assert_eq!(super::super::winners::traits::on_year(&loss.iter().collect::<Vec<_>>(), 1, super::super::winners::traits::PROFIT), None, "no growth from a loss");
}

#[test]
fn a_growth_is_seen_from_its_day_on() {
    let mut k = market(13, 0.0035, 40, 800);
    let first = study(&k).cases.into_iter().find(|c| (6..60).contains(&(d(&c.setup) - d(&c.start)))).unwrap();
    let (setup, start) = (d(&first.setup), d(&first.start));
    let q = |end: Day, v: f64| Quarter { end, sales: Some(v), profit: Some(v) };
    let (a, b) = (start - 130, start - 40);
    k.quarters.insert(first.market.clone().unwrap(), vec![q(a - 365, 100.0), q(b - 365, 100.0), q(a, 120.0), q(b, 200.0)]);
    let mut with = |known: Day| {
        k.came = vec![ResultsDay { quarter: b, day: known - 1, known, estimated: false }];
        study(&k).cases.into_iter().find(|c| c.market == first.market && c.setup == first.setup).unwrap().traits
    };
    let at = |id: &str| TRAITS.iter().position(|t| t.id == id).unwrap();
    // Known at the start: both quarters together were up 60%; the last doubled, faster than the one before.
    let v = with(start);
    assert_eq!(["profitTwo", "profitNow", "profitFaster"].map(|i| v[at(i)]), [Some(60.0), Some(100.0), Some(100.0)]);
    // Known on the setup's day only: not at the start.
    let v = with(setup);
    assert_eq!(["profitTwo", "profitNow"].map(|i| v[at(i)]), [None, Some(100.0)]);
    // The day after: the quarter before is still the last.
    let v = with(setup + 1);
    assert_eq!(v[at("profitNow")], Some(20.0));
}

#[test]
fn pairs_by_hand() {
    // Winners 3, 5; failures 1, 3, 4: over in 1 + 1 of three and half a tie; 5 over all.
    let p = |won: bool, v: f64| -> Point { (1, won, v, 0) };
    let points = [p(true, 3.0), p(true, 5.0), p(false, 1.0), p(false, 3.0), p(false, 4.0)];
    let j = judge(&points, 3, None);
    near(j.apart.pairs.unwrap(), (1.0 + 0.5 + 3.0) / 6.0 * 100.0);
    assert_eq!((j.p, j.apart.verdict.as_str()), (None, "few"));
    assert_eq!(judge(&points[..2], 3, None).apart.pairs, None);
    near(alike(&[(1.0, 10.0), (2.0, 20.0), (3.0, 90.0)]), 1.0);
    near(alike(&[(1.0, 9.0), (2.0, 5.0), (3.0, 1.0)]), -1.0);
    assert_eq!(week_of(d("2024-01-01")), week_of(d("2024-01-07")));
}

/// Eight years of setups in crowds, more winners in some months than in others.
fn crowds(seed: u64, of: impl Fn(bool, f64, &mut dyn FnMut() -> f64) -> f64) -> Vec<Point> {
    let mut u = unit(seed);
    (0..96)
        .flat_map(|m| {
            let mood = u();
            (0..12).map(|_| { let won = u() < 0.2 + 0.6 * mood; (17_600 + m * 30 + (u() * 25.0) as i64, won, of(won, mood, &mut u), 0) }).collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn a_planted_trait_is_strong_a_mood_is_not_a_stock_s_and_noise_is_rarely_either() {
    let word = |j: Vec<Judged>| settle(j).into_iter().map(|a| a.verdict).collect::<Vec<_>>();
    let planted = judge(&crowds(1, |won, _, u| u() + if won { 0.4 } else { 0.0 }), 6, None);
    // The market's mood, worn by stocks: apart across weeks, not within them.
    let mood = judge(&crowds(2, |_, mood, u| mood + 0.05 * u()), 6, None);
    assert!(mood.apart.pairs.unwrap() > 60.0 && (mood.apart.same_week.unwrap() - 50.0).abs() < 5.0, "{:?}", mood.apart);
    let got = word(vec![planted, mood]);
    assert!(got[0] == "strong" && got[1] != "strong", "{got:?}");
    // Thirty-one traits of nothing, twenty times: figures of each case's own, and figures its month shares.
    let (mut strong, mut some) = (0, 0);
    for seed in 0..20 {
        let got = word((0..31).map(|k| judge(&crowds(1_000 + seed * 100 + k, |_, _, u| u()), 6, None)).collect());
        strong += got.iter().filter(|v| *v == "strong").count();
        some += got.iter().filter(|v| *v == "some").count();
    }
    assert!(strong == 0 && some <= 25, "{strong} strong, {some} some of 620");
}

#[test]
fn a_whole_market_finds_what_was_planted_and_little_else() {
    let mut k = market(31, 0.004, 260, 2_100);
    let none = study(&k);
    assert!(none.score.winners > 60 && none.score.failures > 60, "{:?}", none.score);
    // Stocks that will rise are taken home more: by chance alone in the first run.
    let mut u = unit(5);
    let mut day: HashMap<String, Vec<(Day, f64, f64)>> = HashMap::new();
    for c in &none.cases {
        let level = if c.outcome == "winner" { 55.0 } else { 45.0 } + (u() - 0.5) * 16.0;
        let at = d(&c.setup);
        day.entry(c.market.clone().unwrap()).or_default().extend(k.m.nifty.iter().filter(|b| b.day <= at && b.day > at - 28).map(|b| (b.day, level, 1.0)));
    }
    day.values_mut().for_each(|v| { v.sort_by_key(|x| x.0); v.dedup_by_key(|x| x.0); });
    k.delivery = day;
    let r = study(&k);
    let of = |r: &WinnersResult, id: &str| r.traits.iter().find(|t| t.id == id).unwrap().clone();
    let t = of(&r, "delivery");
    assert!(t.apart.verdict == "strong" && t.winners > t.failures && t.apart.pairs.unwrap() > 70.0, "{t:?}");
    // On the checklist, over a round figure, and held later: these cases do not know the date.
    let c = r.checks.iter().find(|c| c.id == "delivery").unwrap();
    assert!(c.over && (c.cut == 50.0 || c.cut == 45.0 || c.cut == 60.0) && c.before[0].n > 0, "{c:?}");
    assert_eq!(r.by_checks.iter().map(|p| p.before.n).sum::<usize>(), r.all_checks.before.n);
    // The rest did not change for it.
    assert!(none.cases.iter().zip(&r.cases).all(|(a, b)| a.rise == b.rise && a.setup == b.setup));
    assert_eq!(of(&none, "rating").known, of(&r, "rating").known);
    // Stages: of the winners that are over alone; and it reads back as it was written.
    assert!(r.finished <= r.score.winners && r.stages.iter().all(|s| s.known.iter().all(|k| *k <= r.finished)) && r.signs.iter().all(|s| s.known <= r.long));
    let back: WinnersResult = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
    assert_eq!((back.cases.len(), back.stories.len()), (r.cases.len(), 0));
    assert_eq!(r.by_market.iter().map(|p| p.before.n + p.after.n).sum::<usize>(), r.cases.len());
}

/// Prices of pure chance: what a stock did says nothing of what it will do, and the study must not say it does.
#[test]
fn a_market_of_chance_gives_few_strong_traits() {
    let (mut strong, mut judged) = (Vec::new(), 0);
    for seed in 41..=43 {
        let mut k = market(seed, 0.0, 200, 2_100);
        // Calm stocks and wild ones, in every other market.
        let mut u = unit(seed);
        for (_, b) in k.m.stocks.iter_mut().filter(|_| seed % 2 == 0) {
            let (first, wild) = (b[0].close, 0.5 + u());
            let to = |v: f64| first * (v / first).powf(wild);
            b.iter_mut().for_each(|b| (b.open, b.high, b.low, b.close, b.volume) = (to(b.open), to(b.high), to(b.low), to(b.close), b.volume * b.close / to(b.close)));
        }
        let r = study(&k);
        assert!(r.score.winners > 60 && r.score.failures > 60, "{:?}", r.score);
        judged += r.tests;
        // A top of chance has no sign before it, though it is the highest there was.
        assert!(r.signs.iter().all(|s| s.apart.verdict != "strong"), "{:?}", r.signs);
        assert_eq!(r.signs.iter().find(|s| s.id == "eightWeeks").unwrap().apart.verdict, "built");
        assert_eq!(r.traits.iter().find(|t| t.id == "overAverage").unwrap().apart.verdict, "built");
        strong.extend(r.traits.into_iter().filter(|t| t.apart.verdict == "strong").map(|t| (seed, t.id, t.winners, t.failures, t.apart)));
    }
    assert!(judged > 50 && strong.is_empty(), "{judged} judged: {strong:#?}");
}
