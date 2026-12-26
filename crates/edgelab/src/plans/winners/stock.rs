//! One stock's whole history by the study's own definitions, for the Winner Study
//! module: every trend over the 30-week average, not only those with a setup, each
//! with its setup if it had one, its weeks, and the days of its pocket pivots.
//!
//! The same code as the study's: [`find::scan`] and [`find::pick`] say where the
//! trends and setups are, [`super::follow`] what became of one. What only the whole
//! market tells, the ratings and the breadth, is worked out once a day ([`Days`]).
//!
//! **Read up to a day** (`until`): nothing after it is given to any of it, so a chart
//! that must not know the future cannot.

use super::*;

/// What the whole market tells, by session: kept a day.
#[derive(Serialize, Deserialize)]
pub struct Days {
    pub version: u32,
    /// The source's ([`DataSource::stamp`]).
    pub stamp: String,
    /// NIFTY 50's days: the sessions.
    index: Vec<DayBar>,
    ratings: Ratings,
    market: Market,
}

/// Every company read once: some twenty seconds of a whole market.
pub fn days(src: &dyn DataSource, cancel: &AtomicBool) -> Result<Days, RunError> {
    let stamp = src.stamp().unwrap_or_default();
    let (stocks, _) = everyone(src, cancel, &|_, _, _| {})?;
    let infos = src.companies().into_iter().map(|s| (s.symbol.clone(), s)).collect();
    let (_, ratings, market) = survey(&stocks, &infos, cancel, &|_| {})?;
    Ok(Days { version: VERSION, stamp, index: src.index_daily(), ratings, market })
}

impl Days {
    /// The market on each session to `until`: the very figures a setup's day is read with.
    pub fn sessions(&self, until: Option<Day>) -> Vec<MarketDay> {
        let m = &self.market;
        let above = |k: usize, i: usize| m.above[k][i].map(|v| to(v, 1));
        Calendar::new(&upto(&self.index, until)).days.iter().enumerate().map(|(i, d)| MarketDay(day_str(*d), above(0, i), above(1, i), above(2, i), m.up4[i], m.down4[i])).collect()
    }

    pub fn last(&self) -> Option<Day> {
        self.index.last().map(|b| b.day)
    }
}

/// A session: the shares of stocks over their 20, 50 and 200-day averages, percent; stocks up, and down, 4% or more.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MarketDay(pub String, pub Option<f64>, pub Option<f64>, pub Option<f64>, pub u32, pub u32);

/// A week that is over: its last day; open, high, low, close; volume; the 30-week average; pocket pivots in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StockWeek {
    pub day: String,
    pub price: [f64; 4],
    pub volume: f64,
    pub average: Option<f64>,
    pub pivots: u8,
}

/// The first day a list hit with all that a setup asks for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetupDay {
    pub day: String,
    pub kinds: Vec<String>,
    /// In [`TRAITS`]' order.
    pub traits: Vec<Option<f64>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrendRow {
    /// The week's last day it began on, and the one it ended on.
    pub start: String,
    pub end: Option<String>,
    /// `average`, `gone` or `open`, as a case's.
    pub ended: String,
    /// The highest close from the start to the end, or so far; what it is over the start's close, percent; weeks to it.
    pub top: String,
    pub rise: f64,
    pub weeks_to_top: f64,
    /// Weeks from the start to the end, or to the last day.
    pub weeks: f64,
    /// From the top's close to the end's.
    pub back: Option<f64>,
    /// Pocket pivots in the ten weeks to the start, and from it to the top.
    pub pivots: [usize; 2],
    pub setup: Option<SetupDay>,
    /// What the study makes of it, where it had a setup that could be bought: the very row of its list.
    pub case: Option<CaseRow>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct History {
    pub symbol: String,
    pub sector: Option<String>,
    pub industry: Option<String>,
    pub from: String,
    /// Its last day.
    pub to: String,
    pub weeks: Vec<StockWeek>,
    pub trends: Vec<TrendRow>,
    /// Days of pocket pivots, as the chart's Pocket Pivot Volume indicator marks them (`own_pivots`).
    pub pivots: Vec<String>,
    pub quarters: Vec<Growth>,
    pub years: Vec<Growth>,
    /// Its figures on the last day, while a trend is on.
    pub now: Option<Vec<Option<f64>>>,
    /// Days its price tore apart overnight: a trend across one is not to be read.
    pub torn: Vec<String>,
}

fn upto(bars: &[DayBar], until: Option<Day>) -> Vec<DayBar> {
    bars.iter().filter(|b| until.is_none_or(|u| b.day <= u)).copied().collect()
}

/// `symbol`'s history, to `until` if given; none where it has no day.
pub fn history(src: &dyn DataSource, days: &Days, symbol: &str, info: Option<&StockInfo>, lag: i64, until: Option<Day>) -> Option<History> {
    let bars = trade::clean(upto(&src.daily(symbol), until));
    let market = Calendar::new(&upto(&days.index, until));
    let (first, last_bar) = (bars.first()?.day, bars.len() - 1);
    let end_of = bars[last_bar].day;
    let delivery = src.delivery_of(symbol);
    Some(read(src, symbol, info, &bars, &market, &days.market, &days.ratings, &delivery, lag, |s, torn, gone| {
        let wk = s.weeks;
        let scan = find::scan(s.p, &market, &[None, None], &Tally::new(market.days.len(), std::iter::empty()));
        let day = |i: usize| bars[i].day;
        let pivots = own_pivots(&bars);
        let weeks_from = |a: usize, b: usize| to((day(b) - day(a)) as f64 / 7.0, 1);
        let trends = find::trends(wk, s.average)
            .iter()
            .map(|t| {
                let start = &wk[t.start];
                let last = t.end.map_or(last_bar, |e| wk[e].last);
                // The first of the highest, as a case's.
                let top = (start.last..=last).rev().max_by(|a, b| bars[*a].close.total_cmp(&bars[*b].close)).unwrap_or(start.last);
                let ended = if t.end.is_some() { "average" } else if gone { "gone" } else { "open" };
                // One over before there was a year to read is not in the scan: no setup could be.
                let hit = scan.trends.iter().find(|(x, _)| x.start == t.start).and_then(|(_, hits)| if let Picked::Setup(h) = pick(hits, &days.ratings) { Some(h) } else { None });
                let case = hit.and_then(|h| match follow(s, (symbol, info), torn, t, &h, gone) { Followed::Case(c) => Some(c.row), _ => None });
                let count = |a: usize, b: usize| if a > b { 0 } else { s.count(&pivots, a, b) as usize };
                TrendRow {
                    start: day_str(day(start.last)),
                    end: (ended != "open").then(|| day_str(day(last))),
                    ended: ended.into(),
                    top: day_str(day(top)),
                    rise: to((bars[top].close / start.close - 1.0) * 100.0, 2),
                    weeks_to_top: weeks_from(start.last, top),
                    weeks: weeks_from(start.last, last),
                    back: (ended != "open").then(|| to((bars[last].close / bars[top].close - 1.0) * 100.0, 2)),
                    pivots: [count((start.last + 1).saturating_sub(TEN), start.last), count(start.last + 1, top)],
                    setup: hit.map(|h| SetupDay { day: day_str(day(h.bar)), kinds: KINDS.iter().enumerate().filter(|(k, _)| h.bits >> k & 1 == 1).map(|(_, id)| id.to_string()).collect(), traits: rounded(s.traits(start, h.bar)) }),
                    case,
                }
            })
            .collect::<Vec<_>>();
        let on = find::trends(wk, s.average).last().filter(|t| t.end.is_none()).map(|t| wk[t.start]);
        // Results stand on the day they count from, as in a setup's figures: later than an estimated day of theirs.
        let known = |of: &[traits::Report]| growths(&of.iter().filter(|r| until.is_none_or(|u| r.known <= u)).map(|r| traits::Report { shown: r.known, ..r.clone() }).collect::<Vec<_>>(), first, end_of);
        History {
            symbol: symbol.trim_end_matches("_NS").trim_end_matches("_BO").to_string(),
            sector: info.and_then(|i| i.sector.clone()),
            industry: info.and_then(|i| i.industry.clone()),
            from: day_str(first),
            to: day_str(end_of),
            weeks: wk
                .iter()
                .zip(s.average)
                .map(|(w, a)| {
                    let b = &bars[w.first..=w.last];
                    StockWeek { day: day_str(day(w.last)), price: [b[0].open, b.iter().map(|b| b.high).fold(0.0, f64::max), b.iter().map(|b| b.low).fold(f64::MAX, f64::min), w.close].map(price), volume: b.iter().map(|b| b.volume).sum::<f64>().round(), average: a.map(price), pivots: s.count(&pivots, w.first, w.last) as u8 }
                })
                .collect(),
            trends,
            pivots: pivots.iter().enumerate().filter(|(_, p)| **p).map(|(i, _)| day_str(day(i))).collect(),
            quarters: known(&s.quarters),
            years: known(&s.years),
            now: on.map(|w| rounded(s.traits(&w, last_bar))),
            torn: torn.iter().map(|(i, _)| day_str(day(*i))).collect(),
        }
    }))
}

/// Which days are pocket pivots to the chart's Pocket Pivot Volume indicator: closed up on more volume than any
/// down day of the ten before. The Screener's rule, a setup's figure, asks for a close over the 50-day average too.
fn own_pivots(bars: &[DayBar]) -> Vec<bool> {
    (0..bars.len())
        .map(|i| {
            let down = |k: &usize| bars[*k].close < bars[k - 1].close;
            i >= 11 && bars[i].close > bars[i - 1].close && bars[i].volume > (i - 10..i).filter(down).map(|k| bars[k].volume).fold(0.0, f64::max)
        })
        .collect()
}
