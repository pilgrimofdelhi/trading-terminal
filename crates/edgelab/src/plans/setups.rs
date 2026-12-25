//! My entry and exit: the setups the owner buys, sold by his own exits (Edge
//! Lab → Run; docs/edgelab/my-entry-and-exit.md). The third study on the same
//! years, with trades, tables and a family of tests of its own.
//!
//! **Who.** The stocks of [`super::mine`]: liquid, the Screener's Trend template,
//! an RS rating of 80 or more. Every one, on every session; nothing is drawn.
//!
//! **Setups** ([`SETUPS`]), each read at a close: *near the 20-day* average after
//! having been well over it; *tight*, the Screener's Tight range in a daily range
//! that has shrunk; *a flag or base*, its Bull flag, High tight flag or Flat
//! base; its *VCP*; and the main one, named so before any result: any of those
//! compressions while near the 20-day.
//!
//! **A signal** is the first close of a setup, one in twenty sessions a stock.
//!
//! **Two ways in.** *Inside*: the next open. *Breakout*: a buy stop over the
//! setup's high ([`base`]) for ten sessions, taken back after a close under its low;
//! filled at that high, or the open if over it. Of a breakout's day the low may
//! have come before the buy, and daily bars do not say. It counts for the stop, and
//! beside that stands the same trade had it come before: a breakout is called better
//! only if it is so with the first, and worse only if it is so with the second.
//!
//! **Against** a random day of the same stocks: ten of them a session, by
//! chance, bought at the next open and sold the same way, those of the week of
//! each trade; for a stop at the setup's low, those with a stop as far away. That is
//! the question; NIFTY 50 comes second.
//!
//! **Judged** as the others, one family: every setup, way in and exit against the
//! random days; and of the main one alone, against NIFTY 50 and by the stop-outs
//! of its first five sessions.

use std::collections::HashMap;

use tradoor_screens::{self as screens, Bar, Ctx, Rule};

use super::account::{self, Rules, Script};
use super::entries::{self, Signal};
use super::mine::{self, From, Lists, Mine, Out, RATING, RISKS, Side, Sold, Torn, Why, YEAR, held};
use super::trade::{self, Calendar, EXITS, Exit, Kind, Path, exit_at};
use super::*;
use crate::building::buyable;

/// Changes with what the study works out.
pub const VERSION: u32 = 1;
/// The setups, in the order shown: the main one first.
pub const SETUPS: [&str; 5] = ["main", "near20", "tight", "flag", "vcp"];
pub const TRIGGERS: [&str; 2] = ["inside", "breakout"];
/// The exits: his plan by stop, his plan with the setup's own low for it, and two that beat chance in the study before.
pub const WAYS: [&str; 7] = ["day3", "day4", "day5", "day6", "low", "trail", "avg200"];
const STOPS: [f64; 4] = [3.0, 4.0, 5.0, 6.0];
const LOW: usize = 4;
pub(super) const TRAIL: Exit = Exit { stop: Some(15.0), kind: Kind::Trail(20.0) };
/// The setup's low is a stop only so far under the price paid, percent; it goes this part under the low.
const WIDEST: f64 = 10.0;
const UNDER: f64 = 0.001;
/// Sessions between two signals of a setup in a stock, and those a buy stop stands.
const GAP: usize = 20;
const STANDS: usize = 10;
/// Random days kept a session, and the place of theirs after the setups.
const PICKS: usize = 10;
pub(super) const RANDOM: u8 = SETUPS.len() as u8;
/// Stops followed from a random day besides his four: one of the seven is as far away as a setup's low.
const WIDER: [f64; 3] = [2.0, 8.0, 10.0];
/// Sessions whose high and low stand for a setup with no range of its own.
const RANGE: usize = 10;
/// The orders an account takes the signals in.
pub const ORDERS: u32 = 50;

// ------------------------------------------------------------------ the setups

fn rule(id: &str) -> Rule {
    screens::RULES.iter().find(|r| r.0 == id).map(|r| r.4).expect("a screen of that name")
}

/// The Screener's window of a stock at bar `i`. Its rating is asked for apart: here it only opens the rules that want one.
fn ctx(seen: &[Bar], i: usize) -> Ctx<'_> {
    Ctx { s: &seen[(i + 1).saturating_sub(screens::KEPT)..=i], rs: Some(99), bench: None, delivery: &[], fin: None }
}

/// The 20-day average rising over five sessions, the close within half a day's range of it, and one of the fifteen
/// closes before over a whole day's range above it.
pub fn near20(p: &Path, seen: &[Bar], i: usize) -> bool {
    let Some(line) = p.average(i, 20).filter(|a| i >= 5 && p.average(i - 5, 20).is_some_and(|b| *a > b)) else { return false };
    let over = |j: usize| Some(((seen[j].close / p.average(j, 20)? - 1.0) * 100.0, screens::adr(&seen[..=j], 20, 0)?));
    let near = (seen[i].close / line - 1.0).abs() * 100.0;
    screens::adr(&seen[..=i], 20, 0).is_some_and(|r| near <= r / 2.0) && (i.saturating_sub(15)..i).any(|j| over(j).is_some_and(|(o, r)| o > r))
}

/// The compressions a stock is in at bar `i`, each with its high and low: tight, flag or base, VCP.
fn compressed(seen: &[Bar], i: usize) -> [Option<(f64, f64)>; 3] {
    let c = ctx(seen, i);
    let s = c.s;
    let n = s.len();
    let last = |days: usize| (screens::highest(&s[n - days..]), screens::lowest(&s[n - days..]));
    let shrunk = || screens::adr(s, RANGE, 0).zip(screens::adr(s, 50, RANGE)).is_some_and(|(now, was)| now <= 0.8 * was);
    let tight = (rule("tight-range")(&c).is_some() && shrunk()).then(|| last(RANGE));
    // A flag hangs from its pole's high; its low is the flag's own.
    let flag = |gain: f64, pole: usize, days: (usize, usize), depth: f64| screens::flag(s, gain, pole, days, depth).map(|(_, days, _)| (s[n - 1 - days].high, screens::lowest(&s[n - days..])));
    let found = [
        rule("bull-flag")(&c).and_then(|_| flag(0.2, 25, (3, 15), 0.12)),
        rule("htf")(&c).and_then(|_| flag(0.9, 40, (10, 25), 0.25)),
        rule("flat-base")(&c).and_then(|_| screens::flat_base(s)).map(|(days, _)| last(days)),
    ];
    // Its pivot is the high of its 45 days; its low the last of its three ranges'.
    let vcp = rule("vcp")(&c).map(|_| (last(45).0, last(15).1));
    [tight, narrowest(found.into_iter().flatten()), vcp]
}

fn narrowest(of: impl Iterator<Item = (f64, f64)>) -> Option<(f64, f64)> {
    of.reduce(|a, b| if b.0 / b.1 < a.0 / a.1 { b } else { a })
}

/// The high and low of a setup at bar `i`, if the stock is in it. Of several compressions, the narrowest; near the 20-day
/// alone, and of a random day, its last ten sessions'.
pub fn base(p: &Path, seen: &[Bar], i: usize, setup: usize) -> Option<(f64, f64)> {
    let ten = || Some((screens::highest(&seen[i + 1 - RANGE..=i]), screens::lowest(&seen[i + 1 - RANGE..=i])));
    match setup {
        0 => narrowest(compressed(seen, i).into_iter().flatten()).filter(|_| near20(p, seen, i)),
        1 => ten().filter(|_| near20(p, seen, i)),
        2..=4 => compressed(seen, i)[setup - 2],
        _ => ten(),
    }
}

/// A buy stop over `high`, from the session after bar `i`: the bar it was filled on, its price, and whether that was during
/// the day and not at its open.
pub fn breakout(p: &Path, i: usize, high: f64, low: f64) -> Option<(usize, f64, bool)> {
    let bars = p.bars;
    (i + 1..bars.len())
        .take_while(|&j| p.at[j] <= p.at[i] + STANDS)
        // Taken back once a close was under the setup's low.
        .take_while(|&j| j == i + 1 || bars[j - 1].close >= low)
        .find(|&j| buyable(&bars[j], bars[j - 1].close) && bars[j].high > high)
        .map(|j| {
            let within = bars[j].open <= high;
            (j, bars[j].open.max(high) * (1.0 + p.slip(j)), within)
        })
}

/// What a stock gives the first pass: (session, bar, RS score, a bit a setup) where it is in shape, and its score by session.
#[derive(Default)]
pub(super) struct Seen {
    shape: Vec<(u32, u32, f32, u8)>,
    scores: Vec<(u32, f32)>,
    liquid: bool,
}

pub(super) fn scan(p: &Path, market: &Calendar) -> Seen {
    let mut out = Seen::default();
    let bars = p.bars;
    let seen: Vec<Bar> = bars.iter().map(|b| Bar { day: b.day, open: b.open, high: b.high, low: b.low, close: b.close, volume: b.volume }).collect();
    for i in YEAR..bars.len() {
        let at = p.at[i];
        if market.days.get(at) != Some(&bars[i].day) {
            continue;
        }
        let score = screens::liquid(&seen[i - 19..=i]).then(|| screens::rs_score(&seen[i - YEAR..=i])).flatten().map(|s| s as f32);
        out.scores.extend(score.map(|s| (at as u32, s)));
        if !entries::liquid(p, i) {
            continue;
        }
        out.liquid = true;
        if let Some(s) = score.filter(|_| at >= WARMUP - 1 && mine::in_shape(p, &seen, i)) {
            let near = near20(p, &seen, i);
            let [tight, flag, vcp] = compressed(&seen, i).map(|c| c.is_some());
            let bits = [near && (tight || flag || vcp), near, tight, flag, vcp];
            out.shape.push((at as u32, i as u32, s, bits.iter().enumerate().map(|(k, b)| (*b as u8) << k).sum()));
        }
    }
    out
}

/// The signals of every setup, and the random days beside them (as [`RANDOM`]); stock-days in shape and rated; stocks ever liquid.
pub(super) fn settle(scans: Vec<Seen>, names: &[String], market: &Calendar) -> (Vec<Signal>, usize, usize) {
    let Found { mut signals, pools, days, liquid } = found(scans, names, market);
    for (at, pool) in pools.into_iter().enumerate() {
        signals.extend(pool.into_iter().take(PICKS).map(|(_, stock, bar)| Signal::at(stock, RANDOM, bar, market.days[at])));
    }
    signals.sort_by_key(|s| (s.stock, s.bar, s.entry));
    (signals, days, liquid)
}

pub(super) struct Found {
    pub signals: Vec<Signal>,
    /// By session, the stocks in shape and rated on it: their draw, themselves and their bar, by the draw.
    pub pools: Vec<Vec<(u64, u32, u32)>>,
    days: usize,
    liquid: usize,
}

/// The setups' signals, and every strong stock's day.
pub(super) fn found(scans: Vec<Seen>, names: &[String], market: &Calendar) -> Found {
    let n = market.days.len();
    let mut scores: Vec<Vec<f64>> = vec![Vec::new(); n];
    scans.iter().flat_map(|s| &s.scores).for_each(|(at, s)| scores[*at as usize].push(*s as f64));
    scores.iter_mut().for_each(|v| v.sort_by(f64::total_cmp));
    let liquid = scans.iter().filter(|s| s.liquid).count();
    let mut days = 0;
    let mut signals = Vec::new();
    let mut pools: Vec<Vec<(u64, u32, u32)>> = vec![Vec::new(); n];
    for (stock, s) in scans.into_iter().enumerate() {
        // By setup: the bar it was last in it on, and the session of its last signal.
        let mut was: [Option<u32>; SETUPS.len()] = Default::default();
        let mut last: [Option<u32>; SETUPS.len()] = Default::default();
        for (at, bar, score, bits) in s.shape {
            if screens::rate(&scores[at as usize], score as f64) < RATING {
                continue;
            }
            for k in (0..SETUPS.len()).filter(|k| bits >> k & 1 == 1) {
                let first = was[k].is_none_or(|b| b + 1 != bar);
                was[k] = Some(bar);
                if first && at as usize >= WARMUP && last[k].is_none_or(|l| at - l >= GAP as u32) {
                    last[k] = Some(at);
                    signals.push(Signal::at(stock as u32, k as u8, bar, market.days[at as usize]));
                }
            }
            if at as usize >= WARMUP {
                days += 1;
                pools[at as usize].push((entries::draw(&names[stock], at as usize), stock as u32, bar));
            }
        }
    }
    pools.iter_mut().for_each(|p| p.sort_unstable());
    Found { signals, pools, days, liquid }
}

// ------------------------------------------------------------------ the answer

/// How often a setup came, and what became of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    pub id: String,
    pub signals: usize,
    pub stocks: usize,
    /// Trades: bought at the next open; over the high within ten sessions.
    pub inside: usize,
    pub breakout: usize,
    /// How far the setup's low is under the price paid, percent: the middle, inside and on a breakout; and those over 10%.
    pub distance: [Option<f64>; 2],
    pub too_wide: [usize; 2],
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub setup: String,
    pub trigger: String,
    pub exit: String,
    pub trades: usize,
    pub all: Side,
    pub before: Side,
    pub after: Side,
    /// The random days of the same stocks in the same weeks, sold the same way: each trade's week counted once for it.
    pub random: Side,
    pub gain: Option<f64>,
    pub loss: Option<f64>,
    pub median: f64,
    pub worst: f64,
    pub days: f64,
    pub cost: f64,
    /// Percent: sold by the first stop; in the first five sessions; and of the stop-outs a year old, over +40% within it. Then the same of the random days.
    pub stopped: f64,
    pub soon: f64,
    pub missed: Option<f64>,
    pub random_soon: f64,
    pub random_missed: Option<f64>,
    pub hit40: f64,
    /// Had been 20% up or more and ended at a loss, percent; and of those 20% up and sold, the part of the best gain gone, the middle one.
    pub round: f64,
    pub back: Option<f64>,
    /// Breakouts bought during the day and stopped on it by its low, percent: that may have come before the buy. The average result and
    /// the stop-outs in five sessions had it been so each time.
    pub unsure: f64,
    pub kind_ret: Option<f64>,
    pub kind_soon: Option<f64>,
    pub open: f64,
    /// For each year in the market, over the random days; the main setup's, over NIFTY 50 as well.
    pub against_random: Gap,
    pub nifty: Option<Gap>,
    /// The main setup with a tight stop: stopped in five sessions, points of 100 more than the random days (under 0: fewer).
    pub sooner: Option<Gap>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub trigger: String,
    pub exit: String,
    pub risk: f64,
    /// The part of the account in one position and what its stop risks, percent: the middle signal's.
    pub size: f64,
    pub taken: f64,
    pub whole: Lists,
    pub later: Lists,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupsResult {
    pub from: String,
    pub to: String,
    pub split: String,
    pub looked: bool,
    pub sessions: usize,
    pub stocks: usize,
    pub gone: usize,
    pub liquid: usize,
    /// Days a stock was in shape, all stocks together; and the random ones of them kept and bought.
    pub shape_days: usize,
    pub random_days: usize,
    pub setups: Vec<Setup>,
    pub left_out: usize,
    pub torn: Vec<Torn>,
    pub capital: f64,
    pub orders: u32,
    /// Tests counted together.
    pub tests: usize,
    pub rows: Vec<Row>,
    pub accounts: Vec<Account>,
    pub indices: Vec<IndexRow>,
}

// ------------------------------------------------------------------ the run

/// A signal bought one way: what each exit made of it (none for a low too far away).
pub(super) struct Trade {
    pub day: Day,
    /// Bought during the day and not at its open.
    pub within: bool,
    /// The setup's low under the price paid, percent.
    pub low: f64,
    pub outs: [Option<Out>; WAYS.len()],
    /// His stops' again, bought during the day, if the day's low came before.
    pub kind: Option<[Option<Out>; LOW + 1]>,
    /// A random day's with [`WIDER`].
    pub wider: Vec<Out>,
    pub scripts: Vec<Option<Script>>,
    pub torn: Option<(Day, f64)>,
}

impl Trade {
    /// An exit's outcome if the low of a day bought in came before the buy; the same where there is no such doubt.
    fn kindly(&self, k: usize) -> Option<&Out> {
        self.kind.as_ref().and_then(|kind| kind.get(k)?.as_ref()).or(self.outs[k].as_ref())
    }
}

/// Of two answers to one question, by what a day's low did, what both agree on: no better than the worse of them, no worse
/// than the better; the figures told are the harder one's.
fn sure(hard: Judged, kind: Option<Judged>) -> Judged {
    let Some(kind) = kind else { return hard };
    let (low, high) = if hard.gap.gap <= kind.gap.gap { (&hard, &kind) } else { (&kind, &hard) };
    let p = hard.p.map(|_| if low.gap.gap > 0.0 { low.p } else if high.gap.gap < 0.0 { high.p } else { Some(1.0) }).and_then(|p| p);
    // Which way is as the one that decided it; its halves with it.
    let halves = if low.gap.gap > 0.0 { low.gap.halves } else { high.gap.halves };
    Judged { p, p_up: hard.p_up, gap: Gap { halves, ..hard.gap } }
}

struct Followed {
    stock: u32,
    entry: u8,
    ways: [Option<Trade>; 2],
}

fn his(p: &Path, buy: usize, paid: f64, stop: f64, low: bool) -> Sold {
    mine::sell_at(p, buy, paid, Mine { stop, touch: true, from: From::Buy }, p.bars.len() - 1, low)
}

/// His plan from a buy at `paid` on bar `buy`, by stop and with the setup's `low` for one; how far that is. `counts`:
/// whether the day's own low does.
pub(super) fn plans(p: &Path, buy: usize, paid: f64, low: f64, counts: bool) -> (f64, [Option<Sold>; LOW + 1]) {
    let far = (1.0 - low * (1.0 - UNDER) / paid) * 100.0;
    let own = (far > 0.0 && far <= WIDEST).then(|| his(p, buy, paid, far, counts));
    let [a, b, c, d] = STOPS.map(|s| Some(his(p, buy, paid, s, counts)));
    (far, [a, b, c, d, own])
}

/// Every exit from that buy.
pub(super) fn exits(p: &Path, buy: usize, paid: f64, low: f64) -> (f64, [Option<Sold>; WAYS.len()]) {
    let last = p.bars.len() - 1;
    let (far, [a, b, c, d, own]) = plans(p, buy, paid, low, true);
    (far, [a, b, c, d, own, Some(mine::closes(p, buy, paid, TRAIL, last)), Some(mine::closes(p, buy, paid, EXITS[exit_at("avg200")].1, last))])
}

pub(super) fn week(day: Day) -> i64 {
    (day + 3).div_euclid(7)
}

/// The random days of a week by exit: sums of [over, held, stopped soon] and how many, and their averages for the table.
type Sums = ([f64; 7], usize);
/// A trade and the random days beside it as a test's four sums.
type Beside<'a> = dyn Fn(&Out, Option<&Sums>) -> Option<[f64; 4]> + 'a;
type Pool = [Sums; WAYS.len() + WIDER.len()];

/// Where in a pool a trade's own exit is: a setup's low by the stop nearest to it.
fn beside(k: usize, far: f64) -> usize {
    if k != LOW {
        return k;
    }
    let all = STOPS.iter().copied().enumerate().chain(WIDER.iter().copied().enumerate().map(|(i, s)| (WAYS.len() + i, s)));
    all.min_by(|a, b| (a.1 - far).abs().total_cmp(&(b.1 - far).abs())).map_or(0, |x| x.0)
}

fn pools(all: &[Followed]) -> HashMap<i64, Pool> {
    let mut out: HashMap<i64, Pool> = HashMap::new();
    for t in all.iter().filter(|f| f.entry == RANDOM).filter_map(|f| f.ways[0].as_ref()).filter(|t| t.torn.is_none()) {
        let pool = out.entry(week(t.day)).or_default();
        for (k, o) in t.outs.iter().copied().chain(t.wider.iter().copied().map(Some)).enumerate() {
            let Some(o) = o.filter(|_| k != LOW) else { continue };
            let o = &o;
            let (stop, known) = (o.why == Why::Stop, o.why == Why::Stop && o.later.is_some());
            let v = [o.over as f64, held(o), (stop && o.wait < 5) as u8 as f64, o.ret as f64, (o.ret > 0.0) as u8 as f64, known as u8 as f64, (known && o.later == Some(true)) as u8 as f64];
            pool[k].0.iter_mut().zip(v).for_each(|(a, b)| *a += b);
            pool[k].1 += 1;
        }
    }
    out
}

fn row(setup: usize, trigger: usize, k: usize, of: &[&Trade], pools: &HashMap<i64, Pool>, split: Day) -> Row {
    let trades: Vec<(&Trade, &Out)> = of.iter().filter_map(|t| Some((*t, t.outs[k].as_ref()?))).collect();
    let n = trades.len();
    let mut row = Row { setup: SETUPS[setup].into(), trigger: TRIGGERS[trigger].into(), exit: WAYS[k].into(), trades: n, ..Row::default() };
    if n == 0 {
        return row;
    }
    let some = |f: &dyn Fn(&(&Trade, &Out)) -> bool| share(trades.iter().filter(|t| f(t)).count(), n);
    let (gains, losses): (Vec<f64>, Vec<f64>) = trades.iter().map(|t| t.1.ret as f64).partition(|r| *r > 0.0);
    let avg = |v: Vec<f64>| (!v.is_empty()).then(|| mean(v.into_iter()));
    let later: Vec<bool> = trades.iter().filter(|t| t.1.why == Why::Stop).filter_map(|t| t.1.later).collect();
    let up: Vec<&Out> = trades.iter().map(|t| t.1).filter(|o| o.last.is_some() && o.best as f64 >= mine::BIG).collect();
    let back: Vec<f64> = up.iter().filter_map(|o| Some((1.0 - o.last? as f64 / o.best as f64) * 100.0)).collect();
    // The random days, each trade's week weighing as often as it has trades.
    let mut sums = ([0.0; 7], 0.0);
    for pool in trades.iter().filter_map(|t| Some(&pools.get(&week(t.0.day))?[beside(k, t.0.low)])).filter(|p| p.1 > 0) {
        sums.0.iter_mut().zip(pool.0).for_each(|(a, b)| *a += b / pool.1 as f64);
        sums.1 += 1.0;
    }
    let (s, w) = (sums.0, f64::max(sums.1, 1.0));
    row.random = Side { n: sums.1, won: s[4] / w * 100.0, ret: s[3] / w, over: s[0] / w, a_year: if s[1] > 0.0 { s[0] / s[1] * 365.0 } else { 0.0 } };
    row.random_soon = s[2] / w * 100.0;
    row.random_missed = (s[5] > 0.0).then(|| s[6] / s[5] * 100.0);
    row.all = mine::side_of(trades.iter().map(|t| t.1), 1);
    row.before = mine::side_of(trades.iter().filter(|t| t.0.day < split).map(|t| t.1), 1);
    row.after = mine::side_of(trades.iter().filter(|t| t.0.day >= split).map(|t| t.1), 1);
    (row.gain, row.loss) = (avg(gains), avg(losses));
    row.median = median(trades.iter().map(|t| t.1.ret as f64).collect());
    row.worst = trades.iter().map(|t| t.1.ret as f64).fold(f64::INFINITY, f64::min);
    row.days = mean(trades.iter().map(|t| t.1.days as f64));
    row.cost = mean(trades.iter().map(|t| t.1.cost as f64));
    row.stopped = some(&|t| t.1.why == Why::Stop);
    row.soon = some(&|t| t.1.why == Why::Stop && t.1.wait < 5);
    row.missed = (!later.is_empty()).then(|| share(later.iter().filter(|l| **l).count(), later.len()));
    row.hit40 = some(&|t| t.1.best as f64 >= mine::TARGETS[0] - 1e-4);
    row.round = share(up.iter().filter(|o| o.ret < 0.0).count(), n);
    row.back = (!back.is_empty()).then(|| median(back));
    row.unsure = some(&|t| t.0.within && t.1.why == Why::Stop && t.1.wait == 0);
    if trigger == 1 && k <= LOW {
        let kind: Vec<&Out> = trades.iter().filter_map(|t| t.0.kindly(k)).collect();
        row.kind_ret = Some(mean(kind.iter().map(|o| o.ret as f64)));
        row.kind_soon = Some(share(kind.iter().filter(|o| o.why == Why::Stop && o.wait < 5).count(), kind.len()));
    }
    row.open = some(&|t| t.1.why == Why::Held);
    row
}

/// Every row, the main setup's first, with the family's verdicts; and how many tests that was.
fn rows(all: &[Followed], split: Day) -> (Vec<Row>, usize) {
    let pools = pools(all);
    let mut out = Vec::new();
    let mut tests: Vec<Judged> = Vec::new();
    for setup in 0..SETUPS.len() {
        for trigger in 0..TRIGGERS.len() {
            let of: Vec<&Trade> = all.iter().filter(|f| f.entry as usize == setup).filter_map(|f| f.ways[trigger].as_ref()).filter(|t| t.torn.is_none()).collect();
            for k in 0..WAYS.len() {
                out.push(row(setup, trigger, k, &of, &pools, split));
                let mine: Vec<(&Trade, &Out)> = of.iter().filter_map(|t| Some((*t, t.outs[k].as_ref()?))).collect();
                let block = block_of(mine.iter().map(|t| t.1.days as f64));
                let doubt = trigger == 1 && k <= LOW;
                // A test as the low counts, and where that is in doubt as it does not.
                let mut test = |scale: f64, f: &Beside| {
                    let with = |kind: bool| {
                        let cases: Vec<Case> = mine
                            .iter()
                            .filter_map(|(t, o)| {
                                let o = if kind { t.kindly(k)? } else { o };
                                Some((t.day, f(o, pools.get(&week(t.day)).map(|p| &p[beside(k, t.low)]).filter(|p| p.1 > 0))?))
                            })
                            .collect();
                        judge(&cases, block, scale)
                    };
                    tests.push(sure(with(false), doubt.then(|| with(true))));
                };
                test(365.0, &|o, p| p.map(|(s, n)| [o.over as f64, held(o), s[0] / *n as f64, s[1] / *n as f64]));
                if setup == 0 {
                    test(365.0, &|o, _| Some([o.over as f64, held(o), 0.0, 0.0]));
                    if k < LOW {
                        test(100.0, &|o, p| p.map(|(s, n)| [(o.why == Why::Stop && o.wait < 5) as u8 as f64, 1.0, s[2] / *n as f64, 1.0]));
                    }
                }
            }
        }
    }
    let n = tests.len();
    let mut said = super::settle(tests).into_iter();
    for (i, r) in out.iter_mut().enumerate() {
        r.against_random = said.next().unwrap_or_default();
        if r.setup == SETUPS[0] {
            r.nifty = said.next();
            r.sooner = if i % WAYS.len() < LOW { said.next() } else { None };
        }
    }
    (out, n)
}

pub fn run(src: &dyn DataSource, cfg: &RunConfig, cancel: &AtomicBool, progress: &dyn Fn(Progress)) -> Result<RunResult, RunError> {
    let tell = |phase: &str, done: usize, total: usize| progress(Progress { phase: phase.into(), done, total, ..Progress::default() });
    let (stocks, left) = everyone(src, cancel, &tell)?;
    let market = stocks.market.clone();
    let days = &market.days;
    let sessions = days.len();
    let n = stocks.names.len();
    let scans = each(n, cancel, &|d| tell("setups", d, n), |i| {
        let bars = (stocks.bars)(i);
        scan(&Path::new(&bars, &market), &market)
    })?;
    let (signals, shape_days, liquid) = settle(scans, &stocks.names, &market);
    let look = Look::of(stocks, signals, liquid);
    let followed = look.bought(cancel, "mysetups", &tell, |_| true, |p, s, buy| {
        let seen: Vec<Bar> = p.bars[..=s.bar as usize].iter().map(|b| Bar { day: b.day, open: b.open, high: b.high, low: b.low, close: b.close, volume: b.volume }).collect();
        let i = s.bar as usize;
        let (high, low) = base(p, &seen, i, s.entry as usize)?;
        let (torn, gone) = (trade::torn(p.bars), look.gone(p));
        let follow = |buy: usize, paid: f64, within: bool| {
            let (far, sold) = exits(p, buy, paid, low);
            let end = sold.iter().flatten().map(|t| t.end).max().unwrap_or(buy);
            let told = |t: &Sold| {
                let mut o = mine::outcome(p, buy, t, &market, &cfg.charges)?;
                mine::torn_after(p, &torn, t.end, &mut o);
                Some(o)
            };
            let mut outs: [Option<Out>; WAYS.len()] = Default::default();
            for (o, t) in outs.iter_mut().zip(&sold) {
                *o = match t {
                    Some(t) => Some(told(t)?),
                    None => None,
                };
            }
            let kind = within.then(|| plans(p, buy, paid, low, false).1.map(|t| t.as_ref().and_then(told)));
            let wider = if s.entry == RANDOM { WIDER.iter().map(|w| told(&his(p, buy, paid, *w, true))).collect::<Option<Vec<Out>>>()? } else { Vec::new() };
            let script = |k: usize, t: &Sold| Script {
                stock: s.stock,
                moves: None,
                risk: if k < LOW { STOPS[k] } else if k == LOW { far } else { 15.0 },
                fills: t.deals.iter().map(|d| (p.at[d.fill.bar] as u32, d.fill.units, d.fill.price)).collect(),
                within: t.deals.iter().map(|d| d.within).collect(),
                gone: (gone && t.left > 0.0).then(|| p.at[t.end] as u32),
            };
            let scripts = if s.entry == 0 { sold.iter().enumerate().map(|(k, t)| t.as_ref().map(|t| script(k, t))).collect() } else { Vec::new() };
            Some(Trade { day: p.bars[buy].day, within, low: far, outs, kind, wider, scripts, torn: mine::torn_in(&torn, i, end).map(|(j, r)| (p.bars[j].day, r)) })
        };
        let inside = follow(buy, p.bars[buy].open * (1.0 + p.slip(buy)), false);
        let over = if s.entry == RANDOM { None } else { breakout(p, i, high, low).and_then(|(j, paid, within)| follow(j, paid, within)) };
        Some(Followed { stock: s.stock, entry: s.entry, ways: [inside, over] })
    })?;
    let (split_at, looked) = mine::later_part(days);
    let split = days[split_at];
    let (rows, tests) = rows(&followed, split);
    let setups = SETUPS
        .iter()
        .enumerate()
        .map(|(k, id)| {
            let of: Vec<&Followed> = followed.iter().filter(|f| f.entry as usize == k).collect();
            let kept = |w: usize| of.iter().filter_map(move |f| f.ways[w].as_ref()).filter(|t| t.torn.is_none());
            let far = |w: usize| kept(w).map(|t| t.low).collect::<Vec<f64>>();
            Setup {
                id: id.to_string(),
                signals: look.signals.iter().filter(|s| s.entry as usize == k).count(),
                stocks: of.iter().map(|f| f.stock).collect::<std::collections::HashSet<_>>().len(),
                inside: kept(0).count(),
                breakout: kept(1).count(),
                distance: [0, 1].map(|w| Some(far(w)).filter(|v| !v.is_empty()).map(median)),
                too_wide: [0, 1].map(|w| kept(w).filter(|t| t.outs[LOW].is_none()).count()),
            }
        })
        .collect();
    let torn_trades: Vec<(u32, Day, f64)> = followed.iter().filter(|f| f.entry != RANDOM).flat_map(|f| f.ways.iter().flatten().filter_map(|t| t.torn.map(|(d, r)| (f.stock, d, r)))).collect();

    // The main setup as an account: many orders of the same signals, as there are more of them than places.
    let closes = closes_of(&look, cancel, &tell, |s| s.entry == 0)?;
    let capital = cfg.plans.capital;
    let indices = indices(src, days, capital, split_at);
    let nifty = |later: bool| indices.iter().find(|i| i.id == "nifty50").and_then(|i| if later { i.later.as_ref() } else { i.whole.as_ref() }).map(|f| f.a_year);
    let mut accounts = Vec::new();
    for (trigger, way) in TRIGGERS.iter().enumerate() {
        for (k, exit) in WAYS.iter().enumerate() {
            tell("myaccount", trigger * WAYS.len() + k, TRIGGERS.len() * WAYS.len());
            let mut scripts: Vec<Script> = followed.iter().filter(|f| f.entry == 0).filter_map(|f| f.ways[trigger].as_ref()).filter(|t| t.torn.is_none()).filter_map(|t| t.scripts[k].clone()).collect();
            scripts.sort_by_key(|s| (s.fills[0].0, s.stock));
            for risk in RISKS {
                if cancel.load(Ordering::Relaxed) {
                    return Err(RunError::Cancelled);
                }
                let size = |s: &Script| (risk / s.risk * 100.0).min(account::MOST);
                let middle = |f: &dyn Fn(&Script) -> f64| median(scripts.iter().map(f).collect());
                let over = |from: usize, index: Option<f64>| mine::orders_of(&scripts, ORDERS, &closes, days, from, Rules { capital, risk, idle: 0.0 }, index, &cfg.charges);
                accounts.push(Account { trigger: way.to_string(), exit: exit.to_string(), risk, size: middle(&size), taken: middle(&|s| size(s) * s.risk / 100.0), whole: over(WARMUP, nifty(false)), later: over(split_at, nifty(true)) });
            }
        }
    }
    tell("done", 1, 1);
    let result = SetupsResult {
        from: day_str(days[0]),
        to: day_str(days[sessions - 1]),
        split: day_str(split),
        looked,
        sessions,
        stocks: n,
        gone: left,
        liquid,
        shape_days,
        random_days: followed.iter().filter(|f| f.entry == RANDOM && f.ways[0].as_ref().is_some_and(|t| t.torn.is_none())).count(),
        setups,
        left_out: torn_trades.len(),
        torn: mine::torn_list(&look.stocks.names, torn_trades.into_iter()),
        capital,
        orders: ORDERS,
        tests,
        rows,
        accounts,
        indices,
    };
    Ok(RunResult {
        mode: crate::config::Mode::EntryPlan,
        setup: "my-entry-and-exit".into(),
        setup_name: "My entry and exit".into(),
        from: Some(result.from.clone()),
        to: Some(result.to.clone()),
        days: sessions,
        data: DataUsed { prep: crate::prepare::PrepCounts { stocks: n, ..Default::default() }, ..DataUsed::default() },
        entry_plan: Some(result),
        ..RunResult::default()
    })
}
