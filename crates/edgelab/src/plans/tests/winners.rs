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
    let j = judge(&points, 3, None, 5);
    near(j.apart.pairs.unwrap(), (1.0 + 0.5 + 3.0) / 6.0 * 100.0);
    assert_eq!((j.p, j.apart.verdict.as_str()), (None, "few"));
    assert_eq!(judge(&points[..2], 3, None, 5).apart.pairs, None);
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
    let planted = judge(&crowds(1, |won, _, u| u() + if won { 0.4 } else { 0.0 }), 6, None, 5);
    // The market's mood, worn by stocks: apart across weeks, not within them.
    let mood = judge(&crowds(2, |_, mood, u| mood + 0.05 * u()), 6, None, 5);
    assert!(mood.apart.pairs.unwrap() > 60.0 && (mood.apart.same_week.unwrap() - 50.0).abs() < 5.0, "{:?}", mood.apart);
    let got = word(vec![planted, mood]);
    assert!(got[0] == "strong" && got[1] != "strong", "{got:?}");
    // Thirty-one traits of nothing, twenty times: figures of each case's own, and figures its month shares.
    let (mut strong, mut some) = (0, 0);
    for seed in 0..20 {
        let got = word((0..31).map(|k| judge(&crowds(1_000 + seed * 100 + k, |_, _, u| u()), 6, None, 5)).collect());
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
    assert_eq!(r.by_market.iter().map(|p| p.before.n + p.after.n).sum::<usize>(), r.cases.len() - r.young);
    assert_eq!(r.by_year.iter().map(|p| p.before.n + p.after.n).sum::<usize>(), r.cases.len());
}

/// Prices of pure chance: what a stock did says nothing of what it will do, and the study must not say it does.
#[test]
fn a_market_of_chance_gives_few_strong_traits() {
    let (mut strong, mut judged) = (Vec::new(), 0);
    for seed in 41..=42 {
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
    assert!(judged > 34 && strong.is_empty(), "{judged} judged: {strong:#?}");
}

/// A market of chance as markets come: one drift all along; quiet months and wild ones, for all stocks at once; calm stocks
/// and wild ones; holidays; volume that swells with the day's move. Nothing in it tells what comes next.
fn clustered(seed: u64, stocks: usize, days: usize) -> Kept {
    let mut u = unit(seed.wrapping_mul(7_919) + 5);
    let mut normal = move || (0..12).map(|_| u()).sum::<f64>() - 6.0;
    let mut dates = crate::synth::weekdays(d("2018-01-01"), days + days / 18);
    // About one weekday in twenty.
    dates.retain(|x| (x * 2_654_435_761).rem_euclid(1_000) >= 50);
    dates.truncate(days);
    // The market's own swing a day, wandering slowly about 1.3%.
    let mut heat = 0.0;
    let market: Vec<(f64, f64)> = dates.iter().map(|_| { heat = 0.99 * heat + 0.1 * normal(); let s = 0.013 * f64::exp(heat); (0.0005 + s * normal(), f64::exp(heat)) }).collect();
    let bars = |of: &mut dyn FnMut(usize) -> (f64, f64), price: f64, traded: f64| -> Vec<DayBar> {
        let mut px = price;
        dates.iter().enumerate().map(|(i, day)| {
            let (r, swing) = of(i);
            let open = px;
            px *= f64::exp(r - swing * swing / 2.0);
            let wick = swing * 0.5;
            DayBar { day: *day, open, high: open.max(px) * (1.0 + wick), low: open.min(px) * (1.0 - wick), close: px, volume: traded / px * (0.5 + (r / swing).abs()) }
        }).collect()
    };
    let nifty = bars(&mut |i| (market[i].0, 0.013 * market[i].1), 10_000.0, 1e10);
    let stocks = (0..stocks).map(|k| {
        let own = 0.008 + 0.022 * ((k * 37 % 101) as f64 / 100.0);
        let beta = 0.6 + 0.9 * ((k * 53 % 97) as f64 / 96.0);
        let price = 100.0 + (k * 71 % 900) as f64;
        let list = bars(&mut |i| { let s = own * market[i].1; (beta * market[i].0 + s * normal(), s) }, price, 1e9);
        (format!("S{k}_NS"), list)
    }).collect();
    Kept { m: Made_ { stocks, gone: Vec::new(), nifty }, delivery: HashMap::new(), quarters: HashMap::new(), years: HashMap::new(), came: Vec::new() }
}

/// The harder kind of chance: crowds of setups that win or fail together. With blocks as long as a trade
/// each of these three has a Strong.
#[test]
fn a_market_of_crowds_and_chance_gives_none_either() {
    for seed in [2, 4, 15] {
        let r = study(&clustered(seed, 150, 1_900));
        assert!(r.score.winners > 100 && r.score.failures > 100 && r.block == 12, "{:?}", r.score);
        let strong: Vec<_> = r.traits.iter().filter(|t| t.apart.verdict == "strong").map(|t| &t.id).collect();
        assert!(strong.is_empty(), "{seed}: {strong:?}");
        assert!(r.signs.iter().all(|s| s.apart.pairs.is_none_or(|p| p <= 50.0) || !matches!(s.apart.verdict.as_str(), "strong" | "some")), "only weakness is a sign");
    }
}

#[test]
fn the_checklist_is_chosen_on_what_was_known_before_the_split() {
    let k = clustered(3, 150, 2_000);
    let whole = study(&k);
    // The same market as it stood on the split's eve: the same points, the same rates before.
    let then = study(&cut(&k, d("2023-12-31")));
    assert!(!whole.checks.is_empty() && whole.all_checks.before.n > 100 && whole.all_checks.after.n > 50, "{:?}", whole.checks);
    let of = |r: &WinnersResult| r.checks.iter().map(|c| (c.id.clone(), c.over, c.cut, c.before)).collect::<Vec<_>>();
    assert_eq!(of(&whole), of(&then));
    assert_eq!((whole.all_checks.before, whole.by_checks.iter().map(|p| p.before).collect::<Vec<_>>()), (then.all_checks.before, then.by_checks.iter().map(|p| p.before).collect()));
    assert!(then.checks.iter().all(|c| c.after[0].n + c.after[1].n == 0 && c.verdict == "few"));
    // Those of every setup by the end of 2022, still going or not: winners are not lost for having gone on.
    let early: Vec<&CaseRow> = whole.cases.iter().filter(|c| c.setup.as_str() < "2023-01-01").collect();
    let points: Vec<usize> = whole.checks.iter().map(|c| TRAITS.iter().position(|t| t.id == c.id).unwrap()).collect();
    assert_eq!(whole.all_checks.before.n, early.iter().filter(|c| points.iter().all(|k| c.traits[*k].is_some())).count());
    assert_eq!(whole.across, whole.cases.iter().filter(|c| c.setup.starts_with("2023")).count());
}

#[test]
fn the_newest_setups_are_listed_and_not_compared() {
    let r = study(&clustered(3, 150, 2_000));
    let from = d(&r.to) - 274;
    let (old, new): (Vec<&CaseRow>, Vec<&CaseRow>) = r.cases.iter().partition(|c| d(&c.setup) <= from);
    assert!(new.len() > 5 && r.young == new.len(), "{}", new.len());
    let high = r.traits.iter().find(|t| t.id == "underHigh").unwrap();
    assert_eq!(r.score.reached[1], r.score.winners);
    assert_eq!(high.known, ["winner", "failure"].map(|o| old.iter().filter(|c| c.outcome == o).count()));
    assert_eq!(r.stories.len(), r.cases.len());
    let after = old.iter().filter(|c| c.setup.as_str() >= "2024-01-01").count();
    assert!(r.checks.iter().all(|c| c.after[0].n + c.after[1].n <= after));
}

/// How often chance alone is called something, by trait: `NULLS=100 cargo test --release -p tradoor-edgelab
/// how_often_chance -- --ignored --nocapture`; and with `PLANT=1`, how often a trait 61 of 100 pairs apart is found.
#[test]
#[ignore]
fn how_often_chance_is_called_something() {
    let of = |name: &str, or: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let (runs, plant) = (of("NULLS", 100), of("PLANT", 0) == 1);
    let next = std::sync::atomic::AtomicU64::new(0);
    let all: std::sync::Mutex<Vec<(u64, WinnersResult)>> = Default::default();
    std::thread::scope(|s| {
        for _ in 0..2 {
            s.spawn(|| loop {
                let seed = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if seed >= runs {
                    break;
                }
                let mut k = clustered(seed + 1, 320, 2_200);
                let mut r = study(&k);
                if plant {
                    let mut u = unit(seed + 900);
                    let mut normal = move || (0..12).map(|_| u()).sum::<f64>() - 6.0;
                    let moods: Vec<f64> = (0..200).map(|_| normal()).collect();
                    let mut day: HashMap<String, Vec<(Day, f64, f64)>> = HashMap::new();
                    for c in &r.cases {
                        let at = d(&c.setup);
                        let level = 50.0 + 8.0 * (if c.outcome == "winner" { 0.42 } else { 0.0 } + 0.9 * normal() + 0.44 * moods[((at - 17_000) / 30) as usize]);
                        day.entry(c.market.clone().unwrap()).or_default().extend(k.m.nifty.iter().filter(|b| b.day <= at && b.day > at - 28).map(|b| (b.day, level, 1.0)));
                    }
                    day.values_mut().for_each(|v| { v.sort_by_key(|x| x.0); v.dedup_by_key(|x| x.0); });
                    k.delivery = day;
                    r = study(&k);
                }
                r.cases.clear();
                r.stories.clear();
                all.lock().unwrap().push((seed, r));
            });
        }
    });
    let all = all.into_inner().unwrap();
    let count = |of: &dyn Fn(&WinnersResult) -> usize| all.iter().map(|r| of(&r.1)).sum::<usize>();
    let word = |t: &str, w: &str| all.iter().filter(|r| r.1.traits.iter().any(|x| x.id == t && x.apart.verdict == w)).count();
    println!("{runs} markets, planted {plant}; winners {} failures {} a market; block {:?}", count(&|r| r.score.winners) / all.len(), count(&|r| r.score.failures) / all.len(), all[0].1.block);
    println!("with a false Strong: {}", all.iter().filter(|r| r.1.traits.iter().any(|t| t.apart.verdict == "strong" && t.id != "delivery")).count());
    println!("Some a market: {:.2} of {:.1} judged", count(&|r| r.traits.iter().filter(|t| t.apart.verdict == "some").count()) as f64 / all.len() as f64, count(&|r| r.tests) as f64 / all.len() as f64);
    for t in &TRAITS {
        let (s, m) = (word(t.id, "strong"), word(t.id, "some"));
        if s + m > 0 {
            println!("  {}: strong {s}, some {m}, built {}", t.id, word(t.id, "built"));
        }
    }
    for id in super::super::winners::traits::SIGNS {
        let of = |w: &str| all.iter().filter(|r| r.1.signs.iter().any(|x| x.id == id && x.apart.verdict == w)).count();
        println!("  sign {id}: strong {}, some {}, built {}", of("strong"), of("some"), of("built"));
    }
    println!("checklist points {}, held {}, not {}, few {}; markets with one held {}", count(&|r| r.checks.len()), count(&|r| r.checks.iter().filter(|c| c.verdict == "held").count()), count(&|r| r.checks.iter().filter(|c| c.verdict == "not").count()), count(&|r| r.checks.iter().filter(|c| c.verdict == "few").count()), all.iter().filter(|r| r.1.checks.iter().any(|c| c.verdict == "held")).count());
    let rate = |of: &dyn Fn(&WinnersResult) -> [usize; 2]| { let (n, w) = all.iter().fold((0, 0), |t, r| { let x = of(&r.1); (t.0 + x[0], t.1 + x[1]) }); w as f64 / n.max(1) as f64 * 100.0 };
    println!("winners before {:.0}%, after {:.0}%", rate(&|r| [r.all_checks.before.n, r.all_checks.before.won]), rate(&|r| [r.all_checks.after.n, r.all_checks.after.won]));
}

#[test]
fn a_rating_by_its_steps_is_the_screens_own() {
    let mut u = unit(3);
    for n in [0, 1, 2, 3, 50, 98, 99, 100, 197, 1_237] {
        // Some alike, as closes' ratios can be.
        let scores: Vec<f32> = (0..n).map(|_| ((u() * 400.0).round() / 100.0) as f32).collect();
        let mut sorted: Vec<f64> = scores.iter().map(|s| *s as f64).collect();
        sorted.sort_by(f64::total_cmp);
        let of: find::Ratings = serde_json::from_value(serde_json::json!([find::Ratings::steps(scores)])).unwrap();
        for k in -5..=410 {
            let score = (k as f64 / 100.0) as f32 as f64;
            assert_eq!(of.of(0, score), tradoor_screens::rate(&sorted, score), "{n} {score}");
        }
    }
}

/// The module's trends of a stock are the study's cases, field by field: one source of what a trend, a setup and a top are.
#[test]
fn a_stock_s_history_has_the_study_s_own_cases_and_reads_nothing_ahead() {
    use super::super::winners::stock;
    let mut k = market(13, 0.0035, 60, 900);
    results(&mut k, 3);
    k.delivery = k.m.stocks.iter().map(|(s, b)| (s.clone(), b.iter().enumerate().map(|(i, b)| (b.day, 30.0 + (i % 37) as f64, 1.0)).collect())).collect();
    let r = study(&k);
    let days = stock::days(&k, &AtomicBool::new(false)).unwrap();
    // As it is kept and read back.
    let days: stock::Days = serde_json::from_str(&serde_json::to_string(&days).unwrap()).unwrap();
    let infos = k.stocks();
    let of = |s: &StockInfo, until| stock::history(&k, &days, &s.symbol, Some(s), 60, until).unwrap();
    let mut cases: Vec<CaseRow> = Vec::new();
    let (mut shorter, mut early) = (0, 0);
    let upto = k.m.nifty[702].day;
    let short = cut(&k, upto);
    let short_days = stock::days(&short, &AtomicBool::new(false)).unwrap();
    for s in &infos {
        let h = of(s, None);
        assert_eq!(h.weeks.last().map(|w| d(&w.day) <= d(&h.to)), Some(true));
        // Every trend begins over the average after a week under it, and the next one after it ended.
        for (a, b) in h.trends.iter().zip(h.trends.iter().skip(1)) {
            assert!(a.end.as_ref().is_some_and(|e| d(e) < d(&b.start)));
        }
        for t in &h.trends {
            let w = h.weeks.iter().position(|w| w.day == t.start).unwrap();
            assert!(h.weeks[w].price[3] > h.weeks[w].average.unwrap() && h.weeks[w - 1].price[3] < h.weeks[w - 1].average.unwrap());
            assert!(t.end.is_none() == (t.ended == "open") && t.rise >= 0.0 && (t.setup.is_some() || t.case.is_none()));
            if let (Some(c), Some(s)) = (&t.case, &t.setup) {
                assert!(c.start == t.start && c.end == t.end && c.setup == s.day && c.setups == s.kinds && c.traits == s.traits && c.rise_start <= t.rise);
            }
            early += (t.setup.is_none() && d(&t.start) < k.m.nifty[200].day) as usize;
        }
        cases.extend(h.trends.into_iter().filter_map(|t| t.case));
        // Results stand on the day they count from, not on an estimated one before it.
        let counted: Vec<String> = reports(&k.quarters[&s.symbol], &k.came, Some(60)).iter().map(|r| day_str(r.known)).collect();
        assert!(!h.quarters.is_empty() && h.quarters.iter().any(|g| g.source == "estimated") && h.quarters.iter().all(|g| counted.contains(&g.day)));
        // As of a day: what a market that ended on it says, its results and figures as well.
        let (then, there) = (of(s, Some(upto)), stock::history(&short, &short_days, &s.symbol, Some(s), 60, None).unwrap());
        assert_eq!(then, there);
        assert!(then.weeks.iter().all(|w| d(&w.day) <= upto) && then.quarters.iter().all(|g| d(&g.day) <= upto));
        shorter += then.trends.len();
    }
    assert!(shorter > 40 && early > 0, "{shorter} {early}");
    assert_eq!(days.sessions(Some(upto)), short_days.sessions(None));
    let key = |c: &CaseRow| (c.setup.clone(), c.symbol.clone());
    cases.sort_by_key(key);
    let mut theirs = r.cases.clone();
    theirs.sort_by_key(key);
    assert_eq!(cases, theirs);
    // The breadth by the day is the study's by the week, on a week's last, and a case's figures on its setup's.
    let by_day: HashMap<String, stock::MarketDay> = days.sessions(None).into_iter().map(|d| (d.0.clone(), d)).collect();
    assert!(r.market.iter().all(|w| (w.above20, w.above50, w.above200) == (by_day[&w.day].1, by_day[&w.day].2, by_day[&w.day].3)));
    let trait_of = |id: &str| TRAITS.iter().position(|t| t.id == id).unwrap();
    for c in &cases {
        let d = &by_day[&c.setup];
        for (id, day) in [("above20", d.1), ("above50", d.2), ("above200", d.3)] {
            assert!(c.traits[trait_of(id)].is_none_or(|v| (v - day.unwrap()).abs() < 0.06), "{id} {} {:?}", c.setup, c.traits[trait_of(id)]);
        }
    }
    assert!(stock::history(&k, &days, "NOBODY_NS", None, 60, None).is_none());
}
