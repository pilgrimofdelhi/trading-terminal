//! The shortlist mode: every chosen screen is a daily shortlist (point in
//! time, [`crate::lists`]) and every chosen entry model trades each list as
//! its own book: the matrix's pairs ([`crate::matrix`]).
//!
//! 1. **Lists**: each screen's list for every session, from the previous close.
//! 2. **Daily facts**: the S1 candidates ([`crate::prepare::prepare_with`],
//!    only stocks on some list) and the dip's signals.
//! 3. **Sessions**, in order, read a chunk of sessions at a time
//!    ([`crate::cases`]): the 5-min bars of the stock-days a book needs (S1:
//!    on its list and able to trigger; ORB: on its list, every one, to rank
//!    who is in play). Every book then trades the session over its own list:
//!    intraday books side by side on a few threads (each book is independent),
//!    the dip books on daily bars.
//! 4. Each pair's result (trades, breakdowns, equity, in- and out-of-sample),
//!    then the matrix with the multiple-testing correction.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::cases::{self, Compact};
use crate::config::{ListRow, Model, ModelSpec, Part, RunConfig, ShortlistConfig, Stress, UNIVERSE_ROW, Variant};
use crate::data::{DataSource, Day, DayBar, day_str};
use crate::lists::{self, Lists};
use crate::matrix::{self, ColInfo, RowInfo};
use crate::prepare::{Calendar, Candidate, prepare_with};
use crate::run::{DataUsed, Progress, RunError, RunResult, VariantResult, market_day, notes, result_from, warnings};
use crate::setup::{PDH_BREAKOUT, setup_of};
use crate::sim::{Case, EntryMeta, VariantSim};
use crate::stats;
use crate::strongest::{self, Books, Draft};
use crate::swing::{DipCandidate, SwingSim, is_dip};

/// Sessions read at 5-min in one go.
pub const CASE_CHUNK: usize = 42;
/// ORB: a stock is in play only with its opening range's volume above its average.
pub const MIN_OR_RVOL: f64 = 1.0;

#[allow(clippy::large_enum_variant)]
enum Kind {
    Intra(Box<VariantSim>),
    Swing(SwingSim),
}

struct Book {
    row: usize,
    col: usize,
    model: Model,
    kind: Kind,
    watched: usize,
}

/// A screen's name and group, for the matrix's rows.
pub fn screen_name(id: &str) -> (String, String) {
    match id {
        "top-picks" => ("Top Picks".into(), "Best".into()),
        UNIVERSE_ROW => ("Whole liquid universe".into(), "Universe".into()),
        _ => tradoor_screens::RULES.iter().find(|r| r.0 == id).map_or((id.to_string(), String::new()), |r| (r.2.to_string(), r.1.to_string())),
    }
}

/// A row's name and group: the screen's, with the part of its list it trades.
fn row_name(sl: &ShortlistConfig, row: &ListRow) -> (String, String) {
    let (name, group) = screen_name(&sl.screens[row.screen]);
    let n = sl.strongest.unwrap_or(0);
    match row.part {
        Part::Whole => (name, group),
        Part::Strongest => (format!("{name} · strongest {n}"), group),
        Part::Weakest => (format!("{name} · weakest {n}"), group),
    }
}

/// The columns: each model with each of its exits, and the stress test its books run with
/// (the run's `stress` and the model's own, the stricter).
pub fn columns(models: &[ModelSpec], stress: Stress) -> Vec<(ColInfo, Model, Option<crate::config::ExitVariant>, Stress)> {
    let mut out = Vec::new();
    for m in models {
        let st = stress.stricter(m.stress);
        for (id, exit) in m.columns() {
            let label = match exit {
                Some(e) => format!("{} · {}", m.label, e.label()),
                None => m.label.clone(),
            };
            out.push((ColInfo { id, model: m.label.clone(), exit: exit.map(|e| e.label()), label, stress: st.label() }, m.model, exit, st));
        }
    }
    out
}

/// Runs the shortlist mode.
pub fn run(src: &dyn DataSource, cfg: &RunConfig, cancel: &AtomicBool, progress: &dyn Fn(Progress)) -> Result<RunResult, RunError> {
    let sl = &cfg.shortlist;
    let rows = sl.rows();
    let cols = columns(&sl.models, cfg.stress);
    let any_pdh = cols.iter().any(|c| c.1 == Model::Pdh);
    let any_orb = cols.iter().any(|c| matches!(c.1, Model::Orb { .. }));
    let any_intraday = any_pdh || any_orb;
    let any_dip = cols.iter().any(|c| matches!(c.1, Model::Dip { .. }));
    let stocks = src.stocks();
    let nifty = src.index_daily();
    let calendar = if nifty.is_empty() {
        let mut days = Vec::new();
        for st in &stocks {
            days.extend(src.daily(&st.symbol).iter().map(|b| b.day));
        }
        Calendar::new(days)
    } else {
        Calendar::new(nifty.iter().map(|b| b.day).collect())
    };
    if calendar.days.is_empty() {
        return Err(RunError::NoData("no daily bars: nothing to test on".into()));
    }
    let cal = &calendar.days;
    // The period: the configured one; within the 5-min bars kept when an intraday model is chosen.
    let spans: Vec<Option<(Day, Day)>> = stocks.iter().map(|s| src.intraday_span(&s.symbol)).collect();
    let (i_from, i_to) = (spans.iter().flatten().map(|s| s.0).min(), spans.iter().flatten().map(|s| s.1).max());
    let (mut start, mut end) = (cal[(cal.len() - 1).min(260)], cal[cal.len() - 1]);
    if any_intraday {
        let (Some(a), Some(b)) = (i_from, i_to) else { return Err(RunError::NoData("no 5-min bars kept for any stock: the intraday models need them".into())) };
        let k = cal.iter().position(|d| *d >= a).unwrap_or(cal.len() - 1);
        start = start.max(cal[(k + 10).min(cal.len() - 1)]);
        end = end.min(b);
    }
    start = cfg.from_day().map_or(start, |f| f.max(start));
    end = cfg.to_day().map_or(end, |t| t.min(end));
    let days: Vec<(usize, Day)> = cal.iter().copied().enumerate().filter(|(_, d)| *d >= start && *d <= end).collect();
    let (Some(&(first, _)), Some(&(last, _))) = (days.first(), days.last()) else {
        return Err(RunError::NoData(format!("no trading days in the period ({} to {})", day_str(start), day_str(end))));
    };
    // 1. The lists, from the close before the first session to the one before the last.
    let lists = lists::build(src, cfg, &stocks, &calendar, first.saturating_sub(1), last.saturating_sub(1).max(first.saturating_sub(1)), any_orb || any_dip, cancel, &|done, total| progress(Progress { phase: "lists".into(), done, total, ..Progress::default() }))
        .ok_or(RunError::Cancelled)?;
    // 2. S1's candidates: stocks on some list that day.
    let setup = setup_of(PDH_BREAKOUT).ok_or_else(|| RunError::Invalid("no S1".into()))?;
    let keep = |stock: u32, ci: usize| lists.on_any(ci, stock);
    let p = prepare_with(src, cfg, setup, Some(&keep), cancel, &|done, total| {
        if done.is_multiple_of(25) || done == total {
            progress(Progress { phase: "prepare".into(), done, total, ..Progress::default() })
        }
    })
    .ok_or(RunError::Cancelled)?;
    let cand_at: HashMap<(u32, Day), usize> = if any_pdh { p.candidates.iter().enumerate().map(|(i, c)| ((c.stock, c.day), i)).collect() } else { HashMap::new() };
    // The books: every screen with every column.
    let cfg_arc = Arc::new(cfg.clone());
    let mut books: Vec<Book> = Vec::new();
    for (row, list) in rows.iter().enumerate() {
        for (col, (info, model, exit, stress)) in cols.iter().enumerate() {
            let pair = format!("{}~{}", list.id, info.id);
            let variant = Variant { id: pair.clone(), label: format!("{} · {}", row_name(sl, list).0, info.label), filters: vec![] };
            let kind = match exit {
                Some(e) => Kind::Intra(Box::new(VariantSim::new(variant, cfg_arc.clone(), setup).with_model(*model, *e, sl.screens[list.screen] != UNIVERSE_ROW).with_stress(*stress))),
                None => Kind::Swing(SwingSim::new(variant, cfg_arc.clone(), *model).with_stress(*stress)),
            };
            books.push(Book { row, col, model: *model, kind, watched: 0 });
        }
    }
    let mut used = DataUsed { prep: p.counts.clone(), intraday_from: i_from.map(day_str), intraday_to: i_to.map(day_str), fundamentals_from: p.fundamentals_from.map(day_str), ..DataUsed::default() };
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 4).saturating_sub(1).max(1);
    let trail_ema = cfg.settings.trail_ema;
    let mut store = cases::Store::default();
    let mut daily_cache: HashMap<u32, Arc<Vec<DayBar>>> = HashMap::new();
    let total = days.len();
    for (k, &(cal_i, day)) in days.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(RunError::Cancelled);
        }
        // 3. A chunk's 5-min bars, read once per stock.
        if any_intraday && k % CASE_CHUNK == 0 {
            let mut wanted: HashMap<u32, Vec<usize>> = HashMap::new();
            for &(ci, d) in &days[k..(k + CASE_CHUNK).min(days.len())] {
                let covered = |s: u32| p.intraday[s as usize].is_some_and(|(a, b)| d >= a && d <= b);
                let mut want: HashSet<u32> = HashSet::new();
                if any_pdh {
                    let lo = p.candidates.partition_point(|c| c.day < d);
                    want.extend(p.candidates[lo..].iter().take_while(|c| c.day == d).map(|c| c.stock));
                }
                if any_orb {
                    for kk in 0..rows.len() {
                        want.extend(lists.for_trading(ci, kk).iter().copied().filter(|s| covered(*s)));
                    }
                }
                for s in want {
                    wanted.entry(s).or_default().push(ci);
                }
            }
            store = cases::load(src, &p.symbols, cal, &wanted, trail_ema, any_orb);
            used.no_intraday += store.no_intraday;
            used.no_baseline += store.no_baseline;
        }
        // The session's cases: each needed stock once, shared by the books.
        let in_play: Vec<Option<Vec<(u32, f64)>>> = books
            .iter()
            .map(|b| match b.model {
                Model::Orb { minutes, top_k, .. } => {
                    let mut ranked: Vec<(u32, f64)> = lists.for_trading(cal_i, b.row).iter().filter_map(|s| store.cases.get(&(*s, day)).and_then(|c| c.or).and_then(|o| o.rvol(minutes)).map(|r| (*s, r))).collect();
                    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
                    ranked.truncate(top_k as usize);
                    ranked.retain(|r| r.1 > MIN_OR_RVOL);
                    Some(ranked)
                }
                _ => None,
            })
            .collect();
        let mut need: Vec<u32> = Vec::new();
        if any_pdh {
            let lo = p.candidates.partition_point(|c| c.day < day);
            need.extend(p.candidates[lo..].iter().take_while(|c| c.day == day).map(|c| c.stock));
        }
        for ip in in_play.iter().flatten() {
            need.extend(ip.iter().map(|x| x.0));
        }
        need.sort_unstable();
        need.dedup();
        let day_cases: Vec<Case> = need
            .iter()
            .filter_map(|&s| {
                let c: &Compact = store.cases.get(&(s, day))?;
                let cand = cand_at.get(&(s, day)).map(|&i| &p.candidates[i]);
                let facts = lists.facts_for_trading(cal_i, s);
                let (pdh, atr) = match cand {
                    Some(c) => (c.pdh, c.atr),
                    None => (facts.map_or(0.0, |f| f.high), facts.and_then(|f| f.atr)),
                };
                Some(c.case(cand_at.get(&(s, day)).copied().unwrap_or(usize::MAX), s, p.symbols[s as usize].clone(), p.sectors[s as usize].clone(), pdh, atr))
            })
            .collect();
        used.cases += day_cases.len();
        let case_of: HashMap<u32, usize> = day_cases.iter().enumerate().map(|(i, c)| (c.stock, i)).collect();
        let held: HashSet<u32> = books
            .iter()
            .flat_map(|b| match &b.kind {
                Kind::Intra(s) => s.held_stocks(),
                Kind::Swing(_) => Vec::new(),
            })
            .collect();
        let m = market_day(src, &p, cfg, cal_i, day, &held);
        used.nifty_intraday_days += !m.nifty_bars.is_empty() as usize;
        let base_meta = |cand: Option<&Candidate>| EntryMeta {
            nifty_above_sma: m.nifty_above_sma,
            breadth: m.breadth,
            rs3m: cand.and_then(|c| c.rs3m),
            sales_yoy: cand.and_then(|c| c.growth.sales_yoy),
            profit_yoy: cand.and_then(|c| c.growth.profit_yoy),
            ..EntryMeta::default()
        };
        // The intraday books, side by side.
        {
            #[allow(clippy::type_complexity)]
            let mut intra: Vec<(&mut Book, &Option<Vec<(u32, f64)>>)> = books.iter_mut().zip(&in_play).filter(|(b, _)| matches!(b.kind, Kind::Intra(_))).collect();
            let per = intra.len().div_ceil(workers).max(1);
            std::thread::scope(|scope| {
                for part in intra.chunks_mut(per) {
                    let (lists, day_cases, case_of, cand_at, p, m, base_meta) = (&lists, &day_cases, &case_of, &cand_at, &p, &m, &base_meta);
                    scope.spawn(move || {
                        for (b, ip) in part.iter_mut() {
                            let Kind::Intra(sim) = &mut b.kind else { continue };
                            let mine: Vec<(&Case, EntryMeta)> = match ip {
                                Some(ranked) => {
                                    let order: HashMap<u32, usize> = lists.for_trading(cal_i, b.row).iter().enumerate().map(|(i, s)| (*s, i)).collect();
                                    let mut v: Vec<(&Case, EntryMeta)> = ranked
                                        .iter()
                                        .filter_map(|&(s, r)| {
                                            let c = &day_cases[*case_of.get(&s)?];
                                            let cand = cand_at.get(&(s, day)).map(|&i| &p.candidates[i]);
                                            Some((c, EntryMeta { rank: order.get(&s).map(|i| *i as u32 + 1), or_rvol: Some(r), ..base_meta(cand) }))
                                        })
                                        .collect();
                                    v.sort_by_key(|x| x.1.rank.unwrap_or(u32::MAX));
                                    v
                                }
                                None => lists
                                    .for_trading(cal_i, b.row)
                                    .iter()
                                    .enumerate()
                                    .filter_map(|(i, &s)| {
                                        let ci = *cand_at.get(&(s, day))?;
                                        let c = &day_cases[*case_of.get(&s)?];
                                        Some((c, EntryMeta { rank: Some(i as u32 + 1), ..base_meta(Some(&p.candidates[ci])) }))
                                    })
                                    .collect(),
                            };
                            b.watched += mine.len();
                            sim.run_day(m, &mine);
                        }
                    });
                }
            });
        }
        // The dip books, on daily bars.
        if any_dip {
            let mut want: HashSet<u32> = books.iter().flat_map(|b| if let Kind::Swing(s) = &b.kind { s.held_stocks() } else { Vec::new() }).collect();
            let mut cands_by_book: Vec<Vec<DipCandidate<'_>>> = Vec::new();
            for b in &books {
                let mut v = Vec::new();
                if matches!(b.kind, Kind::Swing(_)) {
                    for (i, &s) in lists.for_trading(cal_i, b.row).iter().enumerate() {
                        if let Some(f) = lists.facts_for_trading(cal_i, s).filter(|f| is_dip(&b.model, f) && f.next.is_some()) {
                            v.push(DipCandidate { stock: s, symbol: p.symbols[s as usize].clone(), sector: p.sectors[s as usize].clone(), rank: i as u32 + 1, facts: f, meta: base_meta(None) });
                            want.insert(s);
                        }
                    }
                }
                cands_by_book.push(v);
            }
            for s in &want {
                daily_cache.entry(*s).or_insert_with(|| Arc::new(src.daily(&p.symbols[*s as usize])));
            }
            let bar_of = |s: u32| -> Option<(DayBar, Vec<f64>)> {
                let bars = daily_cache.get(&s)?;
                let i = bars.partition_point(|b| b.day < day);
                let b = *bars.get(i).filter(|b| b.day == day)?;
                Some((b, bars[(i + 1).saturating_sub(60)..=i].iter().map(|x| x.close).collect()))
            };
            for (b, cands) in books.iter_mut().zip(&cands_by_book) {
                if let Kind::Swing(sim) = &mut b.kind {
                    b.watched += cands.len();
                    sim.run_day(day, &bar_of, cands);
                }
            }
            // Keep only what is still held.
            let held: HashSet<u32> = books.iter().flat_map(|b| if let Kind::Swing(s) = &b.kind { s.held_stocks() } else { Vec::new() }).collect();
            daily_cache.retain(|s, _| held.contains(s));
        }
        progress(Progress {
            phase: "simulate".into(),
            done: k + 1,
            total,
            day: Some(day_str(day)),
            trades: books
                .iter()
                .map(|b| match &b.kind {
                    Kind::Intra(s) => s.trades.len(),
                    Kind::Swing(s) => s.trades.len(),
                })
                .sum(),
        });
    }
    let last_day = days[days.len() - 1].1;
    for &(ci, _) in &days {
        let (l, w) = p.liquid.get(ci).copied().unwrap_or_default();
        used.liquid_stock_days += l as usize;
        used.liquid_with_intraday += w as usize;
    }
    let all_days: Vec<Day> = days.iter().map(|d| d.1).collect();
    let mut results: Vec<VariantResult> = Vec::new();
    let mut at = Vec::new();
    for b in books {
        let r = match b.kind {
            Kind::Intra(mut s) => {
                s.finish(last_day);
                result_from(&s.variant, &s.trades, &s.equity, &s.counters, cfg, &all_days, start, b.watched, 0)
            }
            Kind::Swing(mut s) => {
                s.finish(last_day);
                result_from(&s.variant, &s.trades, &s.equity, &s.counters, cfg, &all_days, start, b.watched, 0)
            }
        };
        results.push(r);
        at.push((b.row, b.col));
    }
    // Whether strength ordered the trades: each pair's three books over the days its list was pruned.
    let strength = sl.strongest.map(|keep| {
        let pruned: Vec<HashSet<Day>> = (0..sl.screens.len()).map(|s| days.iter().filter(|(ci, _)| lists.was_pruned(*ci, s)).map(|d| d.1).collect()).collect();
        let mut books = Vec::new();
        for (k, r) in rows.iter().enumerate().filter(|(_, r)| r.part == Part::Whole) {
            let list_days = days.iter().filter(|(ci, _)| !lists.for_trading(*ci, k).is_empty()).count();
            for c in 0..cols.len() {
                let of = |row: usize| strongest::on_days(&results[row * cols.len() + c].trades, &pruned[r.screen]);
                // The rows of a screen are together: the whole list, its strongest, its weakest.
                books.push(Books { row: k, col: c, days: pruned[r.screen].len(), list_days, whole: of(k), strongest: of(k + 1), weakest: of(k + 2) });
            }
        }
        Draft::new(&books, keep, sl.min_trades, cfg.settings.capital, &all_days, stats::split_day(&all_days, cfg.oos_fraction), cfg.bootstrap)
    });
    let extra = strength.as_ref().map(Draft::p_values).unwrap_or_default();
    let rows: Vec<RowInfo> = rows
        .iter()
        .enumerate()
        .map(|(k, r)| {
            let (name, group) = row_name(sl, r);
            let (d, n) = lists.stats.get(k).copied().unwrap_or_default();
            let of = sl.strongest.map(|_| (sl.screens[r.screen].clone(), r.part));
            RowInfo { id: r.id.clone(), name, group, days_with_names: d, avg_names: if d > 0 { n as f64 / d as f64 } else { 0.0 }, screen: of.as_ref().map(|o| o.0.clone()), part: of.map(|o| o.1) }
        })
        .collect();
    let (mut matrix, passed) = matrix::build_with(rows, cols.into_iter().map(|c| c.0).collect(), &mut results, &at, sl.min_trades, sl.family_alpha, &extra);
    matrix.strength = strength.map(|d| d.finish(&passed, &matrix::family(matrix.judged, extra.len())));
    let mut w = if any_intraday { warnings(&RunConfig { variants: vec![], ..cfg.clone() }, &used, &[], &[]) } else { Vec::new() };
    w.push(format!(
        "{} pairs tested ({} with at least {} trades): at the usual 90% interval about {:.0} of them would look like an edge by luck alone. Verdicts here use Holm's correction across the judged pairs and need the out-of-sample part to agree.",
        matrix.pairs, matrix.judged, matrix.min_trades, matrix.expected_false
    ));
    progress(Progress { phase: "done".into(), done: total, total, ..Progress::default() });
    Ok(RunResult {
        mode: crate::config::Mode::Shortlists,
        setup: "shortlists".into(),
        setup_name: "Shortlists × entry models".into(),
        from: Some(day_str(days[0].1)),
        to: Some(day_str(last_day)),
        days: days.len(),
        data: used,
        variants: results,
        notes: shortlist_notes(cfg),
        warnings: w,
        matrix: Some(matrix),
        momentum: None,
        plans: None,
        exit_plan: None,
        entry_plan: None,
        parts: None,
    })
}

/// The shortlist mode's assumptions, in plain words, after the common ones.
pub fn shortlist_notes(cfg: &RunConfig) -> Vec<String> {
    let mut n = notes(cfg);
    n.extend([
        "Lists: each screen's whole list (the live page shows at most 200, Top Picks 15) as the server's own screens code would have built it after the previous close: bars, RS ratings, NIFTY, delivery and quarterly figures up to that close only.".to_string(),
        format!("A list's names under the backtest's liquidity floor (₹{} cr a day, ₹{}) are not traded: too thin for the slippage assumed.", cfg.min_avg_value_cr, cfg.min_price),
        "Figures the screens read are rebuilt point in time from the quarterly results (growth on the same quarter a year before). ROE, ROCE, P/E and debt are known only as they are today, so they are left out: the Quality screen is not tested and Top Picks' earnings part lacks its ROE/ROCE points (5 of 100). The quarters are as screener.in shows them now (a restated quarter is read as restated, not as first reported), and industries and sectors are today's classification.".to_string(),
        "Delivery is kept only for the last year or so of NSE's files: before that the delivery screens find nothing, and Top Picks' delivery point is never given.".to_string(),
        "Each screen × entry model is its own book with the rulebook's limits (risk per trade, open risk, daily loss, trades a day, notional); same-time signals go by the list's order.".to_string(),
        ("ORB: an opening range of the first 5, 15 or 30 minutes; in play: the list's names with the highest opening-range volume over its 14-session average (above 1×), the top K; a buy-stop a tick above the range's high from the range's close to the entry window's end, filled at the trigger (or a gap's open) plus slippage; the day's limits checked when it triggers. Stops at the range's low or a fraction of daily ATR under the fill, not floored at 1%.").to_string(),
        "Dip: signal at a close, entry the next session (open or a limit), delivery charges, held days on daily bars low before high, exits decided at a close sold at the next open.".to_string(),
        "Expectancy is in R, each model's own risk a share: a tight stop (ORB's 10% of ATR is often 0.2-0.3% of the price) makes the same rupees of costs and slippage many more R, and the 50% notional cap then sizes the trade under the 0.5% risk. Compare the rupees a trade too, not only R across columns.".to_string(),
        "Exits other than S1's own rulebook path run as the engine's exit plans (the rulebook preset, stop only, or the 5-min EMA − ATR trail from the entry); the 15:00 carry is modelled only for S1 with its rulebook exits.".to_string(),
    ]);
    if let Some(k) = cfg.shortlist.strongest {
        n.push(format!(
            "Strongest and weakest {k}: each day's list (after the liquidity floor) ranked against itself as the Trade Plan's \"Keep strongest\" does: the average of a name's percentile ranks over 5, 21 and 63 trading days' returns, each over its own volatility, from closes up to the day before. Same-time signals still go by the list's own order. A name with too little history has no rank: it is among the strongest only when there is room, never among the weakest. They are compared, each with the whole list too, only on days whose list had more than {k} ranked names; on a list shorter than {} a name can be in both, which makes any gap look smaller. Sessions are resampled in blocks as long as nine in ten of the trades were held. The drawdowns there are of realised P&L.",
            2 * k
        ));
    }
    n
}

/// A name on a list for the next session: its symbol, ticker, place, and the facts at the close.
pub type ListName = (String, String, u32, Option<crate::lists::Facts>);

/// Every row's list (a screen's, or its strongest or weakest names) for the session after the latest close, for the Today tab.
#[allow(clippy::type_complexity)]
pub fn latest_lists(src: &dyn DataSource, cfg: &RunConfig) -> Option<(Day, Vec<(String, Vec<ListName>)>)> {
    let stocks = src.stocks();
    let nifty = src.index_daily();
    let mut days: Vec<Day> = nifty.iter().map(|b| b.day).collect();
    if days.is_empty() {
        for st in &stocks {
            days.extend(src.daily(&st.symbol).iter().map(|b| b.day));
        }
    }
    let calendar = Calendar::new(days);
    let last = calendar.days.len().checked_sub(1)?;
    let lists: Lists = lists::build(src, cfg, &stocks, &calendar, last, last, true, &AtomicBool::new(false), &|_, _| {})?;
    let today = lists.by_day[last].as_ref()?;
    let names = |l: &Vec<u32>| -> Vec<ListName> { l.iter().enumerate().map(|(i, s)| (stocks[*s as usize].symbol.clone(), stocks[*s as usize].ticker.clone(), i as u32 + 1, lists.facts_on(last, *s).copied())).collect() };
    Some((calendar.days[last], lists.screens.iter().cloned().zip(today.iter().map(names)).collect()))
}
