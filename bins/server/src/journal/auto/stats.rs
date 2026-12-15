//! Filters and the statistics of a set of trade records (docs/phase-d/design.md).
//!
//! A closed trade with a known P&L counts. Win/loss is by **net** P&L (after
//! the estimated charges and MTF interest): a win is net > 0, a loss < 0, a
//! scratch exactly 0 (in the count, neither side). R figures use the trades
//! whose R is known (every paper trade; a Dhan trade only when linked to a
//! paper position's stop). A trade is dated by the day it closed.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{json, Value};
use tradoor_brokers::IstDate;
use tradoor_brokers::clock::IST_OFFSET_MS;

use super::record::{money, round2, Adherence, TradeRecord};

/// The query's filters; `None` is any.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub from: Option<IstDate>,
    pub to: Option<IstDate>,
    /// `paper` or `dhan` (`both` and empty are `None`).
    pub source: Option<String>,
    pub template: Option<String>,
    pub tag: Option<String>,
    pub product: Option<String>,
    pub symbol: Option<String>,
    /// `open` or `closed`.
    pub status: Option<String>,
}

fn some(v: Option<&String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty() && s != "all" && s != "both")
}

impl Filter {
    pub fn of_query(q: &std::collections::HashMap<String, String>) -> Result<Self, String> {
        let date = |k: &str| -> Result<Option<IstDate>, String> { some(q.get(k)).map(|d| d.parse::<IstDate>()).transpose() };
        Ok(Self {
            from: date("from")?,
            to: date("to")?,
            source: some(q.get("source")).map(|s| s.to_lowercase()),
            template: some(q.get("template")),
            tag: some(q.get("tag")),
            product: some(q.get("product")).map(|s| s.to_lowercase()),
            symbol: some(q.get("symbol")).map(|s| s.to_uppercase()),
            status: some(q.get("status")).map(|s| s.to_lowercase()),
        })
    }

    fn in_range(&self, day: &str) -> bool {
        let Ok(d) = day.parse::<IstDate>() else { return false };
        self.from.is_none_or(|f| d >= f) && self.to.is_none_or(|t| d <= t)
    }

    pub fn takes(&self, r: &TradeRecord) -> bool {
        self.in_range(r.day())
            && self.source.as_ref().is_none_or(|s| *s == r.source)
            && self.template.as_ref().is_none_or(|t| t.eq_ignore_ascii_case(&r.template))
            && self.tag.as_ref().is_none_or(|t| r.all_tags().any(|x| x.eq_ignore_ascii_case(t)))
            && self.product.as_ref().is_none_or(|p| *p == r.product)
            && self.symbol.as_ref().is_none_or(|s| r.symbol.eq_ignore_ascii_case(s))
            && self.status.as_ref().is_none_or(|s| *s == r.status)
    }

    /// The rule events of the paper account in range (and of the stock, when one is named).
    pub fn takes_rule(&self, a: &Adherence) -> bool {
        self.in_range(&a.day) && self.source.as_ref().is_none_or(|s| s == "paper") && self.symbol.as_ref().is_none_or(|s| super::record::symbol_of(&a.market).eq_ignore_ascii_case(s))
    }
}

/// A row of a breakdown table.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub key: String,
    pub trades: usize,
    pub wins: usize,
    pub losses: usize,
    pub win_rate: Option<f64>,
    pub gross_pnl: f64,
    pub net_pnl: f64,
    pub total_r: f64,
    /// The mean R of the trades whose R is known: the expectancy in R.
    pub avg_r: Option<f64>,
    pub profit_factor: Option<f64>,
}

fn group(key: String, rs: &[&TradeRecord]) -> Group {
    let wins = rs.iter().filter(|r| net(r) > 0.0).count();
    let losses = rs.iter().filter(|r| net(r) < 0.0).count();
    let with_r: Vec<f64> = rs.iter().filter_map(|r| r.r_multiple).collect();
    let won: f64 = rs.iter().map(|r| net(r)).filter(|v| *v > 0.0).sum();
    let lost: f64 = rs.iter().map(|r| net(r)).filter(|v| *v < 0.0).sum();
    Group {
        key,
        trades: rs.len(),
        wins,
        losses,
        win_rate: (!rs.is_empty()).then(|| round2(wins as f64 / rs.len() as f64 * 100.0)),
        gross_pnl: money(rs.iter().filter_map(|r| r.pnl_gross).sum()),
        net_pnl: money(rs.iter().map(|r| net(r)).sum()),
        total_r: round2(with_r.iter().sum()),
        avg_r: mean(&with_r).map(round2),
        profit_factor: (lost < 0.0).then(|| round2(won / -lost)),
    }
}

fn net(r: &TradeRecord) -> f64 {
    r.pnl_net.unwrap_or(0.0)
}

fn mean(xs: &[f64]) -> Option<f64> {
    (!xs.is_empty()).then(|| xs.iter().sum::<f64>() / xs.len() as f64)
}

/// IST minutes after midnight.
fn minute_of(ms: i64) -> i64 {
    (ms + IST_OFFSET_MS).rem_euclid(86_400_000) / 60_000
}

/// The time-of-entry bucket: `09:15–10:00`, `10:00–11:00`, `11:00–12:00`, `12:00–14:00`, or `Other`.
pub fn bucket(ms: i64) -> &'static str {
    match minute_of(ms) {
        m if (555..600).contains(&m) => "09:15–10:00",
        m if (600..660).contains(&m) => "10:00–11:00",
        m if (660..720).contains(&m) => "11:00–12:00",
        m if (720..840).contains(&m) => "12:00–14:00",
        _ => "Other",
    }
}

pub const BUCKETS: [&str; 5] = ["09:15–10:00", "10:00–11:00", "11:00–12:00", "12:00–14:00", "Other"];
const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/// ISO week of an IST date: `2026-W51`.
pub fn iso_week(d: IstDate) -> String {
    // Monday = 0.
    let wd = (d.weekday() + 6) % 7;
    let thursday = d.add_days(3 - i64::from(wd));
    let (y, _, _) = thursday.ymd();
    let jan1 = IstDate::from_ymd(y, 1, 1).unwrap_or(thursday);
    let week = (thursday.0 - jan1.0) / 7 + 1;
    format!("{y:04}-W{week:02}")
}

fn breakdown<'a>(rs: &[&'a TradeRecord], keys: impl Fn(&'a TradeRecord) -> Vec<String>) -> Vec<Group> {
    let mut by: BTreeMap<String, Vec<&TradeRecord>> = BTreeMap::new();
    for r in rs {
        for k in keys(r) {
            by.entry(k).or_default().push(r);
        }
    }
    by.into_iter().map(|(k, v)| group(k, &v)).collect()
}

fn ordered(mut gs: Vec<Group>, order: &[&str]) -> Vec<Group> {
    gs.sort_by_key(|g| order.iter().position(|o| *o == g.key).unwrap_or(usize::MAX));
    gs
}

/// Max drawdown of a cumulative series from 0: the deepest fall from a peak.
pub fn max_drawdown(steps: impl IntoIterator<Item = f64>) -> f64 {
    let (mut cum, mut peak, mut dd) = (0.0f64, 0.0f64, 0.0f64);
    for s in steps {
        cum += s;
        peak = peak.max(cum);
        dd = dd.max(peak - cum);
    }
    dd
}

fn brief(r: &TradeRecord) -> Value {
    json!({ "id": r.id, "symbol": r.symbol, "day": r.day(), "pnlNet": r.pnl_net, "rMultiple": r.r_multiple })
}

const RULES: [(&str, &str); 6] = [
    ("zeroQty", "Size came to zero shares"),
    ("badStop", "No stop below the entry"),
    ("locked", "Daily loss limit already hit"),
    ("dailyLoss", "Would pass the daily loss limit"),
    ("openRisk", "Open risk limit"),
    ("mtfCap", "MTF value cap"),
];

/// The statistics of `records` (already filtered) and the rule events in range.
pub fn stats(records: &[&TradeRecord], rules: &[&Adherence]) -> Value {
    let open = records.iter().filter(|r| !r.is_closed()).count();
    let mut closed: Vec<&TradeRecord> = records.iter().copied().filter(|r| r.is_closed() && r.pnl_net.is_some()).collect();
    closed.sort_by_key(|r| (r.exit_time.unwrap_or(r.entry_time), r.id.clone()));
    let all = group("all".into(), &closed);
    let wins: Vec<&TradeRecord> = closed.iter().copied().filter(|r| net(r) > 0.0).collect();
    let losses: Vec<&TradeRecord> = closed.iter().copied().filter(|r| net(r) < 0.0).collect();
    let avg = |xs: &[&TradeRecord], f: &dyn Fn(&TradeRecord) -> Option<f64>| mean(&xs.iter().filter_map(|r| f(r)).collect::<Vec<_>>()).map(round2);
    let carried: Vec<&TradeRecord> = closed.iter().copied().filter(|r| r.carried).collect();
    let pct = |n: usize| (!closed.is_empty()).then(|| round2(n as f64 / closed.len() as f64 * 100.0));
    let best = closed.iter().max_by(|a, b| net(a).total_cmp(&net(b)));
    let worst = closed.iter().min_by(|a, b| net(a).total_cmp(&net(b)));
    let holding: Vec<f64> = closed.iter().filter_map(|r| r.holding_ms.map(|h| h as f64)).collect();

    let (mut cum_r, mut cum_net) = (0.0, 0.0);
    let equity: Vec<Value> = closed
        .iter()
        .map(|r| {
            cum_r += r.r_multiple.unwrap_or(0.0);
            cum_net += net(r);
            json!({ "ts": r.exit_time, "id": r.id, "symbol": r.symbol, "r": r.r_multiple, "net": r.pnl_net, "cumR": round2(cum_r), "cumNet": money(cum_net) })
        })
        .collect();

    let summary = json!({
        "trades": closed.len(),
        "open": open,
        "wins": all.wins,
        "losses": all.losses,
        "scratches": closed.len() - all.wins - all.losses,
        "winRate": all.win_rate,
        "avgWinRs": avg(&wins, &|r| r.pnl_net).map(money),
        "avgLossRs": avg(&losses, &|r| r.pnl_net).map(money),
        "avgWinR": avg(&wins, &|r| r.r_multiple),
        "avgLossR": avg(&losses, &|r| r.r_multiple),
        "expectancyR": all.avg_r,
        "expectancyRs": avg(&closed, &|r| r.pnl_net).map(money),
        "profitFactor": all.profit_factor,
        "grossPnl": all.gross_pnl,
        "charges": money(closed.iter().map(|r| r.charges.total).sum()),
        "interest": money(closed.iter().map(|r| r.interest).sum()),
        "netPnl": all.net_pnl,
        "totalR": all.total_r,
        "rTrades": closed.iter().filter(|r| r.r_multiple.is_some()).count(),
        "maxDrawdownRs": money(max_drawdown(closed.iter().map(|r| net(r)))),
        "maxDrawdownR": round2(max_drawdown(closed.iter().map(|r| r.r_multiple.unwrap_or(0.0)))),
        "best": best.map(|r| brief(r)),
        "worst": worst.map(|r| brief(r)),
        "avgHoldingMs": mean(&holding).map(|h| h.round() as i64),
        "avgMaeR": avg(&closed, &|r| r.mae_r),
        "avgMfeR": avg(&closed, &|r| r.mfe_r),
        "partialPct": pct(closed.iter().filter(|r| r.auto_tags.iter().any(|t| t == "partial")).count()),
        "carriedPct": pct(carried.len()),
        "carried": group("carried".into(), &carried),
    });

    let by_kind = |kind: &str| rules.iter().filter(|a| a.kind == kind).count();
    let blocked: Vec<&&Adherence> = rules.iter().filter(|a| a.kind == "blocked").collect();
    let mut by_rule: BTreeMap<String, usize> = BTreeMap::new();
    for b in &blocked {
        *by_rule.entry(b.rule.clone().unwrap_or_else(|| "other".into())).or_default() += 1;
    }
    let mut by_rule: Vec<Value> = by_rule
        .into_iter()
        .map(|(k, n)| {
            let label = RULES.iter().find(|(r, _)| *r == k).map_or(k.as_str(), |(_, l)| *l).to_string();
            json!({ "key": k, "label": label, "count": n })
        })
        .collect();
    by_rule.sort_by_key(|v| std::cmp::Reverse(v["count"].as_u64().unwrap_or(0)));
    let mut kill_days: Vec<&str> = rules.iter().filter(|a| a.kind == "kill").map(|a| a.day.as_str()).collect();
    kill_days.dedup();
    let manual_stops: usize = closed.iter().chain(records.iter().filter(|r| !r.is_closed())).map(|r| r.stop_moves.iter().filter(|m| m.why == "manual").count()).sum();
    let manual_exits = records.iter().filter(|r| r.exit_reason.as_deref() == Some("manual")).count();
    let adherence = json!({
        "blocked": blocked.len(),
        "blockedBy": by_rule,
        "ticketsRejected": by_kind("ticketRejected"),
        "ticketsExpired": by_kind("ticketExpired"),
        "ticketsRefused": by_kind("ticketRefused"),
        "entriesCancelled": by_kind("entryCancelled"),
        "ownerOverrides": by_kind("override"),
        "manualStopMoves": manual_stops,
        "manualExits": manual_exits,
        "manualTrades": records.iter().filter(|r| r.template == super::record::MANUAL).count(),
        "killDays": kill_days.len(),
    });

    json!({
        "summary": summary,
        "equity": equity,
        "daily": breakdown(&closed, |r| vec![r.day().to_string()]).into_iter().rev().collect::<Vec<_>>(),
        "weekly": breakdown(&closed, |r| vec![r.day().parse::<IstDate>().map(iso_week).unwrap_or_default()]).into_iter().rev().collect::<Vec<_>>(),
        "byTemplate": breakdown(&closed, |r| vec![r.template.clone()]),
        "byTag": breakdown(&closed, |r| r.all_tags().cloned().collect()),
        "byProduct": breakdown(&closed, |r| vec![r.product_path.clone()]),
        "byTimeBucket": ordered(breakdown(&closed, |r| vec![bucket(r.entry_time).to_string()]), &BUCKETS),
        "byWeekday": ordered(breakdown(&closed, |r| vec![WEEKDAYS[IstDate::of_ms(r.entry_time).weekday() as usize].to_string()]), &WEEKDAYS[1..]),
        "bySymbol": breakdown(&closed, |r| vec![r.symbol.clone()]),
        "bySource": breakdown(&closed, |r| vec![r.source.clone()]),
        "adherence": adherence,
    })
}

// ---------------------------------------------------------------- CSV

const COLUMNS: [&str; 41] = [
    "id", "source", "entry_day", "entry_time_ist", "exit_time_ist", "symbol", "template", "origin", "product", "side", "status", "qty", "planned_entry", "entry", "slippage_rs", "slippage_bps", "initial_stop", "stop_basis", "risk_rs", "risk_pct", "exit", "exit_reason", "holding_min", "pnl_gross", "charges", "mtf_interest", "pnl_net", "r", "mae_r", "mfe_r", "mae_rs", "mfe_rs", "rvol", "above_pdh_pct", "partial", "carried", "review_carry", "decided_by", "tags", "rating", "notes",
];

pub(crate) fn ist_time(ms: Option<i64>) -> String {
    let Some(ms) = ms else { return String::new() };
    let m = minute_of(ms);
    format!("{} {:02}:{:02}", IstDate::of_ms(ms), m / 60, m % 60)
}

/// A text cell: quoted when it must be, and never read as a formula by a spreadsheet.
pub(crate) fn text(s: &str) -> String {
    let s = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{s}") } else { s.to_string() };
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
}

fn num(v: Option<f64>) -> String {
    v.map(|x| format!("{}", round2(x))).unwrap_or_default()
}

pub fn csv(records: &[&TradeRecord]) -> String {
    let mut out = COLUMNS.join(",");
    out.push('\n');
    for r in records {
        let row: Vec<String> = vec![
            text(&r.id),
            r.source.clone(),
            r.entry_day.clone(),
            ist_time(Some(r.entry_time)),
            ist_time(r.exit_time),
            text(&r.symbol),
            text(&r.template),
            r.origin.clone(),
            text(&r.product_path),
            r.side.clone(),
            r.status.clone(),
            num(Some(r.qty)),
            num(r.planned_entry),
            num(r.entry_price),
            num(r.slippage_rs),
            num(r.slippage_bps),
            num(r.initial_stop),
            r.stop_basis.clone().unwrap_or_default(),
            num(r.risk_rs),
            num(r.risk_pct),
            num(r.exit_price),
            r.exit_reason.clone().unwrap_or_default(),
            r.holding_ms.map(|h| (h / 60_000).to_string()).unwrap_or_default(),
            num(r.pnl_gross),
            num(Some(r.charges.total)),
            num(Some(r.interest)),
            num(r.pnl_net),
            num(r.r_multiple),
            num(r.mae_r),
            num(r.mfe_r),
            num(r.mae_rs),
            num(r.mfe_rs),
            num(r.rvol),
            num(r.above_pdh_pct),
            (!r.partials.is_empty()).to_string(),
            r.carried.to_string(),
            r.review.as_ref().map(|v| v.carry.to_string()).unwrap_or_default(),
            r.review.as_ref().map(|v| v.decided_by.clone()).unwrap_or_default(),
            text(&r.all_tags().cloned().collect::<Vec<_>>().join(";")),
            r.rating.map(|x| x.to_string()).unwrap_or_default(),
            text(&r.notes),
        ];
        out.push_str(&row.join(","));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_weeks() {
        let d = |s: &str| s.parse::<IstDate>().unwrap();
        assert_eq!(iso_week(d("2026-12-14")), "2026-W51");
        assert_eq!(iso_week(d("2026-01-01")), "2026-W01");
        assert_eq!(iso_week(d("2027-01-01")), "2026-W53");
        assert_eq!(iso_week(d("2024-12-30")), "2025-W01");
    }

    #[test]
    fn buckets_by_ist_time() {
        let at = |h: u32, m: u32| "2026-12-14".parse::<IstDate>().unwrap().at_minute(h * 60 + m);
        assert_eq!(bucket(at(9, 15)), "09:15–10:00");
        assert_eq!(bucket(at(9, 59)), "09:15–10:00");
        assert_eq!(bucket(at(10, 0)), "10:00–11:00");
        assert_eq!(bucket(at(12, 30)), "12:00–14:00");
        assert_eq!(bucket(at(14, 0)), "Other");
        assert_eq!(bucket(at(9, 10)), "Other");
    }

    #[test]
    fn drawdown_by_hand() {
        // 0 → 100 → 50 → 150 → 20 → 60: deepest fall 150 → 20 = 130.
        assert_eq!(max_drawdown([100.0, -50.0, 100.0, -130.0, 40.0]), 130.0);
        // Down from the start counts from 0.
        assert_eq!(max_drawdown([-30.0, 10.0]), 30.0);
        assert_eq!(max_drawdown([]), 0.0);
    }

    #[test]
    fn csv_cells_are_quoted_and_never_formulas() {
        assert_eq!(text("a,b"), "\"a,b\"");
        assert_eq!(text("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(text("=HYPERLINK(1)"), "'=HYPERLINK(1)");
        assert_eq!(text("-lost it"), "'-lost it");
        assert_eq!(text("plain"), "plain");
    }
}
