//! A trade record: one per paper position (built from the engine's journal
//! lines) or per round trip of fills (unmanaged paper orders, Dhan's trade
//! book; see `fifo`). Everything here is derived: rebuilding from the same
//! files gives the same records, and the owner's tags, notes and rating are
//! kept apart (`edits.json`) and laid over them.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tradoor_brokers::IstDate;

use super::charges::{orders_of, Charges, ChargesModel, OrderFill};
use super::fifo::Episode;

pub const PDH_BREAKOUT: &str = "PDH breakout";
pub const MANUAL: &str = "Manual";

/// A sale (or, for a short, a buy back) of part or all of a trade.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Leg {
    pub ts: i64,
    pub qty: f64,
    pub price: f64,
    /// The price asked for (the limit or the stop), when known.
    pub expected: Option<f64>,
    pub reason: String,
    #[serde(default)]
    pub gap: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StopStep {
    pub ts: i64,
    /// `initial`, `breakeven`, `trail`, `carry`, `overnight` or `manual`.
    pub why: String,
    pub from: Option<f64>,
    pub to: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub ts: i64,
    pub carry: bool,
    /// `{mtf, rMultiple, closeInRange, noEvents, marketOk, margin}`.
    pub checks: Value,
    pub reasons: Vec<String>,
    /// `rules` or `owner`.
    pub decided_by: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Carry {
    pub ts: i64,
    pub qty: f64,
    pub stop: f64,
    pub trim_qty: f64,
    /// The carry as a sale and a buy back (a real broker cannot convert MIS
    /// to MTF): intraday shares sold, at what price, the MTF buy back's price,
    /// and what the two cost against each other, (buy − sell) × qty, already
    /// in the trade's P&L. `None` for a carry from before (a conversion).
    #[serde(default)]
    pub sold: Option<f64>,
    #[serde(default)]
    pub sell_price: Option<f64>,
    #[serde(default)]
    pub buy_price: Option<f64>,
    #[serde(default)]
    pub switch_cost: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Moment {
    pub ts: i64,
    /// `signal`, `ticket`, `order`, `fill`, `stop`, `partial`, `exit`, `review`, `carry`, `interest`, `closed`, `note`, `plan` (an exit plan set).
    pub kind: String,
    pub text: String,
}

/// One execution of the trade, for its charges and the detail view.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FillRow {
    pub ts: i64,
    pub buy: bool,
    pub qty: f64,
    pub price: f64,
    /// The order it belongs to (one brokerage charge per order).
    pub order: String,
    /// `entry`, `stop`, `partial`, `exit` (paper positions) or `trade` (fills).
    pub role: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeRecord {
    pub id: String,
    /// `paper` or `dhan`.
    pub source: String,
    pub market: String,
    pub symbol: String,
    /// `PDH breakout` for the engine's entries, else `Manual`.
    pub template: String,
    /// `auto`, `ticket`, `manual`, `adopted` (a restart's reconcile) or `fills` (a round trip of fills).
    pub origin: String,
    /// `long` or `short`.
    pub side: String,
    /// The filter key: `mis`, `mis-mtf`, `mtf`, `cnc`, `mis-cnc`, `margin`.
    pub product: String,
    /// As shown: `MIS`, `MIS→MTF`, `MTF`, `CNC`…
    pub product_path: String,
    /// `open` or `closed`.
    pub status: String,
    pub entry_time: i64,
    /// `YYYY-MM-DD` (IST).
    pub entry_day: String,
    pub entry_price: Option<f64>,
    /// The entry order's limit.
    pub planned_entry: Option<f64>,
    /// What the entry cost against its limit, ₹ for the whole fill (positive: worse) and in bps.
    pub slippage_rs: Option<f64>,
    pub slippage_bps: Option<f64>,
    pub initial_stop: Option<f64>,
    /// `dayLow`, `minPct` or `atr`.
    pub stop_basis: Option<String>,
    pub qty: f64,
    pub risk_rs: Option<f64>,
    pub risk_pct: Option<f64>,
    pub partials: Vec<Leg>,
    pub stop_moves: Vec<StopStep>,
    pub exits: Vec<Leg>,
    pub exit_time: Option<i64>,
    pub exit_day: Option<String>,
    /// The average price of every sale (partials and exits).
    pub exit_price: Option<f64>,
    pub exit_reason: Option<String>,
    pub holding_ms: Option<i64>,
    pub pnl_gross: Option<f64>,
    pub charges: Charges,
    /// MTF interest charged while it was held.
    pub interest: f64,
    pub pnl_net: Option<f64>,
    pub r_multiple: Option<f64>,
    pub mae_r: Option<f64>,
    pub mfe_r: Option<f64>,
    pub mae_rs: Option<f64>,
    pub mfe_rs: Option<f64>,
    pub rvol: Option<f64>,
    pub pdh: Option<f64>,
    /// How far above PDH the entry was, %.
    pub above_pdh_pct: Option<f64>,
    pub entry_no: Option<u32>,
    pub review: Option<Review>,
    pub carried: bool,
    pub carry: Option<Carry>,
    /// Tags the record earns by itself (`re-entry`, `carried`, `partial`, `gap`, `kill`, `override`, `adopted`, `linked`).
    pub auto_tags: Vec<String>,
    pub tags: Vec<String>,
    pub notes: String,
    pub rating: Option<u8>,
    /// The other side's record: a Dhan trade and the paper position it matches.
    pub linked: Option<String>,
    pub timeline: Vec<Moment>,
    pub fills: Vec<FillRow>,
    /// Sized down by the market regime ("Scale risk by market regime" on): the
    /// regime at the decision, from the entry order's line (or the ticket's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regime: Option<tradoor_engine::RegimeApplied>,
}

impl TradeRecord {
    /// The day it is dated by: when it closed, or when it opened while open.
    pub fn day(&self) -> &str {
        self.exit_day.as_deref().unwrap_or(&self.entry_day)
    }

    pub fn is_closed(&self) -> bool {
        self.status == "closed"
    }

    /// Every tag, the owner's and its own.
    pub fn all_tags(&self) -> impl Iterator<Item = &String> {
        self.tags.iter().chain(self.auto_tags.iter())
    }

    fn note(&mut self, ts: i64, kind: &str, text: String) {
        self.timeline.push(Moment { ts, kind: kind.into(), text });
    }

    fn auto_tag(&mut self, t: &str) {
        if !self.auto_tags.iter().any(|x| x == t) {
            self.auto_tags.push(t.into());
        }
    }

    fn delivery(&self) -> bool {
        self.product != "mis"
    }

    /// The figures that follow from the rest: averages, holding time,
    /// charges and net P&L, ₹ MAE/MFE, slippage, distance above PDH, tags.
    pub fn finish(&mut self, model: &ChargesModel) {
        self.product_path = product_path(&self.product);
        let sold: Vec<&Leg> = self.partials.iter().chain(self.exits.iter()).collect();
        let q: f64 = sold.iter().map(|l| l.qty).sum();
        self.exit_price = (q > 0.0).then(|| sold.iter().map(|l| l.qty * l.price).sum::<f64>() / q);
        if self.is_closed() {
            self.holding_ms = self.exit_time.map(|x| (x - self.entry_time).max(0));
        }
        let orders = orders_of(self.fills.iter().map(|f| (f.order.as_str(), OrderFill { buy: f.buy, qty: f.qty, price: f.price, day: IstDate::of_ms(f.ts).to_string() })));
        self.charges = model.estimate(&orders, self.delivery());
        self.pnl_net = self.pnl_gross.map(|g| money(g - self.charges.total - self.interest));
        self.interest = money(self.interest);
        if let (Some(e), Some(p)) = (self.entry_price, self.planned_entry)
            && p > 0.0
        {
            let per = if self.side == "long" { e - p } else { p - e };
            self.slippage_rs = Some(money(per * self.qty));
            self.slippage_bps = Some(round1(per / p * 1e4));
        }
        if let (Some(e), Some(s)) = (self.entry_price, self.initial_stop)
            && self.risk_rs.is_none()
            && e > s
        {
            self.risk_rs = Some(money((e - s) * self.qty));
        }
        if let Some(risk) = self.risk_rs.filter(|r| *r > 0.0) {
            self.mae_rs = self.mae_r.map(|r| money(r * risk));
            self.mfe_rs = self.mfe_r.map(|r| money(r * risk));
            if self.r_multiple.is_none()
                && self.is_closed()
                && let Some(g) = self.pnl_gross
            {
                self.r_multiple = Some(round2(g / risk));
            }
        }
        if let (Some(e), Some(pdh)) = (self.entry_price, self.pdh)
            && pdh > 0.0
        {
            self.above_pdh_pct = Some(round2((e / pdh - 1.0) * 100.0));
        }
        if self.entry_no.is_some_and(|n| n >= 2) {
            self.auto_tag("re-entry");
        }
        if self.carried {
            self.auto_tag("carried");
        }
        if !self.partials.is_empty() && !self.partials.iter().all(|p| p.reason.starts_with("Carry trim")) {
            self.auto_tag("partial");
        }
        if self.exits.iter().any(|l| l.gap) || matches!(self.exit_reason.as_deref(), Some("stopGap" | "gapOpen")) {
            self.auto_tag("gap");
        }
        if self.exit_reason.as_deref() == Some("kill") {
            self.auto_tag("kill");
        }
        if self.review.as_ref().is_some_and(|r| r.decided_by == "owner") || self.stop_moves.iter().any(|m| m.why == "manual") || self.exit_reason.as_deref() == Some("manual") {
            self.auto_tag("override");
        }
        if self.origin == "adopted" {
            self.auto_tag("adopted");
        }
        if self.linked.is_some() {
            self.auto_tag("linked");
        }
        self.timeline.sort_by_key(|m| m.ts);
    }
}

pub fn money(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

pub fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// `1,23,456.50`: Indian grouping, two decimals.
pub fn inr(v: f64) -> String {
    let neg = v < 0.0;
    let s = format!("{:.2}", v.abs());
    let (int, dec) = s.split_once('.').unwrap_or((&s, "00"));
    let mut out = String::new();
    let n = int.len();
    for (i, c) in int.chars().enumerate() {
        let rem = n - i - 1;
        out.push(c);
        if rem == 3 || (rem > 3 && (rem - 3) % 2 == 0) {
            out.push(',');
        }
    }
    format!("{}{out}.{dec}", if neg { "−" } else { "" })
}

pub fn rs(v: f64) -> String {
    if v < 0.0 { format!("−₹{}", inr(-v)) } else { format!("₹{}", inr(v)) }
}

/// `SYMBOL` of `index:SYMBOL_NS`.
pub fn symbol_of(market: &str) -> String {
    let m = market.strip_prefix("index:").unwrap_or(market);
    m.strip_suffix("_NS").unwrap_or(m).to_string()
}

pub fn product_path(key: &str) -> String {
    match key {
        "mis" => "MIS",
        "mis-mtf" => "MIS→MTF",
        "mtf" => "MTF",
        "cnc" => "CNC",
        "mis-cnc" => "MIS→CNC",
        "margin" => "Margin",
        other => other,
    }
    .to_string()
}

/// The filter key of a broker product (`intraday`, `mtf`, `cnc`, `margin`).
pub fn product_key(p: &str) -> &'static str {
    match p {
        "intraday" => "mis",
        "mtf" => "mtf",
        "cnc" => "cnc",
        _ => "margin",
    }
}

fn exit_reason_text(r: &str) -> &str {
    match r {
        "stop" => "stop",
        "breakeven" => "breakeven stop",
        "trail" => "trail",
        "stopGap" => "gap through the stop",
        "gapOpen" => "opened below the stop",
        "target" => "target",
        "squareOff" => "square-off",
        "timeExit" => "time exit",
        "manual" => "manual exit",
        "kill" => "kill switch",
        "paperReset" => "paper reset",
        other => other,
    }
}

// ---------------------------------------------------------------- rule adherence

/// A decision of the rules or the owner that is no trade: kept for the stats' adherence table.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Adherence {
    pub ts: i64,
    pub day: String,
    pub market: String,
    /// `blocked`, `ticketRefused`, `ticketRejected`, `ticketExpired`, `ticketWithdrawn`, `entryCancelled`, `kill`.
    pub kind: String,
    /// For `blocked`: the rule (`openRisk`, `dailyLoss`…).
    pub rule: Option<String>,
    pub reason: String,
}

// ---------------------------------------------------------------- the paper builder

fn f(v: &Value, k: &str) -> Option<f64> {
    v.get(k)?.as_f64().filter(|x| x.is_finite())
}

fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k)?.as_str()
}

fn ts(v: &Value) -> i64 {
    v.get("ts").and_then(Value::as_i64).unwrap_or(0)
}

/// The engine's records from the journal lines, in the order written.
#[derive(Default)]
pub struct PaperBuilder {
    pub records: Vec<TradeRecord>,
    by_pos: HashMap<String, usize>,
    signal: HashMap<String, Value>,
    ticket: HashMap<String, Value>,
    entry_order: HashMap<String, Value>,
    /// The reason of the partial and the exit ordered, by position, for the fill that follows.
    partial_why: HashMap<String, String>,
    /// When a position's last plan target was reached (its tranches on one order share it).
    tranche_at: HashMap<String, i64>,
    exit_why: HashMap<String, (String, bool)>,
    pub adherence: Vec<Adherence>,
    /// The paper account's capital, when a line told it (risk %), and each position's at its entry.
    capital: Option<f64>,
    capital_at: HashMap<String, f64>,
    /// Engine sells by (market, ts): what of a broker-level `paperFill` the positions account for.
    engine_sells: HashMap<(String, i64), f64>,
    /// Fills of no managed position: built into round trips (`fifo`).
    pub unmanaged: Vec<super::fifo::RawFill>,
    seq: u64,
}

impl PaperBuilder {
    fn rec(&mut self, pos: &str) -> Option<&mut TradeRecord> {
        let i = *self.by_pos.get(pos)?;
        self.records.get_mut(i)
    }

    fn adhere(&mut self, v: &Value, kind: &str, rule: Option<String>, reason: String) {
        let t = ts(v);
        self.adherence.push(Adherence { ts: t, day: IstDate::of_ms(t).to_string(), market: s(v, "market").unwrap_or_default().to_string(), kind: kind.into(), rule, reason });
    }

    /// One journal line.
    pub fn line(&mut self, v: &Value) {
        let Some(kind) = s(v, "type") else { return };
        let t = ts(v);
        let market = s(v, "market").unwrap_or_default().to_string();
        let pos = s(v, "positionId").unwrap_or_default().to_string();
        match kind {
            "signal" => {
                self.signal.insert(market, v.clone());
            }
            "ticket" => {
                if let (Some(rs_), Some(pct)) = (f(v, "riskRs"), f(v, "riskPct"))
                    && pct > 0.0
                {
                    self.capital = Some(rs_ / pct * 100.0);
                }
                self.ticket.insert(market, v.clone());
            }
            "entryOrder" => {
                if let (Some(rs_), Some(pct)) = (f(v, "riskRs"), f(v, "riskPct"))
                    && pct > 0.0
                {
                    self.capital = Some(rs_ / pct * 100.0);
                }
                self.entry_order.insert(pos, v.clone());
            }
            "paperReset" => {
                self.capital = f(v, "capital").or(self.capital);
                // Anything still open in the account it replaced ended with it.
                for r in self.records.iter_mut().filter(|r| r.source == "paper" && r.status == "open") {
                    r.status = "closed".into();
                    r.exit_time = Some(t);
                    r.exit_day = Some(IstDate::of_ms(t).to_string());
                    r.exit_reason = Some("paperReset".into());
                    r.note(t, "closed", "Paper account reset".into());
                }
            }
            "fill" => self.fill(v, &market, &pos, t),
            "stopMove" => {
                let why = s(v, "why").unwrap_or("manual").to_string();
                let (from, to) = (f(v, "from"), f(v, "to").unwrap_or(0.0));
                if let Some(r) = self.rec(&pos) {
                    if why == "initial" && r.initial_stop.is_none() {
                        r.initial_stop = Some(to);
                    }
                    let text = match from {
                        Some(fr) => format!("Stop {} → {} ({why})", inr(fr), inr(to)),
                        None => format!("Stop {} ({why})", inr(to)),
                    };
                    r.stop_moves.push(StopStep { ts: t, why, from, to });
                    r.note(t, "stop", text);
                }
            }
            "partial" => {
                let reason = s(v, "reason").unwrap_or("Partial").to_string();
                let (qty, limit) = (f(v, "qty").unwrap_or(0.0), f(v, "limit").unwrap_or(0.0));
                if let Some(r) = self.rec(&pos) {
                    r.note(t, "partial", format!("Partial ordered: {qty} at {} — {reason}", inr(limit)));
                }
                self.partial_why.insert(pos, reason);
            }
            // An exit plan's target reached (manual orders): its sale is a tranche, "Target 1" (or "Targets 1+2" on one order).
            "tranche" => {
                let n = v.get("target").and_then(Value::as_u64).unwrap_or(0);
                let (qty, limit, price) = (f(v, "qty").unwrap_or(0.0), f(v, "limit").unwrap_or(0.0), f(v, "price").unwrap_or(0.0));
                // Targets reached on one price go as one order: "Targets 1+2".
                let reason = match self.partial_why.get(&pos) {
                    Some(w) if w.starts_with("Target") && self.tranche_at.get(&pos) == Some(&t) => format!("{}+{n}", w.replacen("Target ", "Targets ", 1)),
                    _ => format!("Target {n}"),
                };
                self.tranche_at.insert(pos.clone(), t);
                if let Some(r) = self.rec(&pos) {
                    r.note(t, "partial", format!("Target {n} ({}) reached: {qty} ordered at {}", inr(price), inr(limit)));
                }
                self.partial_why.insert(pos, reason);
            }
            "planSet" => {
                let targets = v.get("targets").and_then(Value::as_array).map(|a| a.iter().map(|x| format!("{} at {}", f(x, "qty").unwrap_or(0.0), inr(f(x, "price").unwrap_or(0.0)))).collect::<Vec<_>>().join(", ")).unwrap_or_default();
                let trail = v.get("trail").and_then(|x| s(x, "kind")).map(|k| format!(", trail {k}")).unwrap_or_default();
                let be = if v.get("breakevenAfterTp1").and_then(Value::as_bool).unwrap_or(false) { ", breakeven after target 1" } else { "" };
                if let Some(r) = self.rec(&pos) {
                    r.note(t, "plan", format!("Exit plan: {}{be}{trail}", if targets.is_empty() { "no targets".into() } else { targets }));
                }
            }
            "exit" => {
                let reason = s(v, "reason").unwrap_or("manual").to_string();
                let gap = v.get("gap").and_then(Value::as_bool).unwrap_or(false);
                if f(v, "limit").is_none() {
                    // After a stop's fill: names the sale just recorded.
                    if let Some(r) = self.rec(&pos)
                        && let Some(l) = r.exits.last_mut()
                        && l.ts == t
                    {
                        l.reason = reason;
                    }
                    return;
                }
                let qty = f(v, "qty").unwrap_or(0.0);
                if let Some(r) = self.rec(&pos) {
                    r.note(t, "exit", format!("Exit ordered: {qty} at {} — {}", inr(f(v, "limit").unwrap_or(0.0)), exit_reason_text(&reason)));
                }
                self.exit_why.insert(pos, (reason, gap));
            }
            "closed" => {
                let reason = s(v, "reason").unwrap_or_default().to_string();
                if let Some(r) = self.rec(&pos) {
                    r.status = "closed".into();
                    r.exit_time = Some(t);
                    r.exit_day = Some(IstDate::of_ms(t).to_string());
                    r.pnl_gross = f(v, "pnl");
                    r.r_multiple = f(v, "rMultiple").map(round2);
                    r.mae_r = f(v, "maeR").map(round2);
                    r.mfe_r = f(v, "mfeR").map(round2);
                    if s(v, "product") == Some("mtf") && r.product == "mis" {
                        r.product = "mis-mtf".into();
                    }
                    let text = format!("Closed: {} · {}", r.pnl_gross.map(rs).unwrap_or_default(), r.r_multiple.map(|x| format!("{x:+.2}R")).unwrap_or_default());
                    r.exit_reason = Some(reason);
                    r.note(t, "closed", text);
                }
            }
            "review" => {
                let carry = v.get("carry").and_then(Value::as_bool).unwrap_or(false);
                let reasons: Vec<String> = v.get("reasons").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
                let by = s(v, "decidedBy").unwrap_or("rules").to_string();
                if by == "owner" {
                    self.adhere(v, "override", None, format!("Carry review decided by the owner: {}", if carry { "carry" } else { "no carry" }));
                }
                if let Some(r) = self.rec(&pos) {
                    let text = format!("15:00 review: {} ({}){}", if carry { "carry to MTF" } else { "square off" }, if by == "owner" { "owner" } else { "rules" }, if reasons.is_empty() { String::new() } else { format!(" — {}", reasons.join("; ")) });
                    r.review = Some(Review { ts: t, carry, checks: v.get("checks").cloned().unwrap_or(Value::Null), reasons, decided_by: by });
                    r.note(t, "review", text);
                }
            }
            "carry" => {
                let c = Carry {
                    ts: t,
                    qty: f(v, "qty").unwrap_or(0.0),
                    stop: f(v, "stop").unwrap_or(0.0),
                    trim_qty: f(v, "trimQty").unwrap_or(0.0),
                    sold: f(v, "sold"),
                    sell_price: f(v, "sellPrice"),
                    buy_price: f(v, "buyPrice"),
                    switch_cost: f(v, "switchCost"),
                };
                let trim_why = self.partial_why.remove(&pos);
                if let Some(r) = self.rec(&pos) {
                    r.carried = true;
                    if r.product == "mis" {
                        r.product = "mis-mtf".into();
                    }
                    let trimmed = if c.trim_qty > 0.0 { format!(", {} trimmed", c.trim_qty) } else { String::new() };
                    match (c.sold, c.sell_price, c.buy_price) {
                        (Some(sold), Some(sp), Some(bp)) => {
                            // Both legs are this trade's: the sale (the trim among it) and the MTF buy back.
                            let n = r.fills.len();
                            r.fills.push(FillRow { ts: t, buy: false, qty: sold, price: sp, order: format!("{pos}:carry-sell:{n}"), role: "carry-sell".into() });
                            r.fills.push(FillRow { ts: t, buy: true, qty: c.qty, price: bp, order: format!("{pos}:carry-buy:{n}"), role: "carry-buy".into() });
                            if c.trim_qty > 0.0 {
                                r.partials.push(Leg { ts: t, qty: c.trim_qty, price: sp, expected: None, reason: trim_why.unwrap_or_else(|| "Carry trim".into()), gap: false });
                            }
                            let cost = c.switch_cost.unwrap_or((bp - sp) * c.qty);
                            r.note(t, "carry", format!("Carried MIS→MTF: sold {sold} intraday at {}, bought {} back as MTF at {} (switch cost {}), overnight stop {}{trimmed}", inr(sp), c.qty, inr(bp), rs(cost), inr(c.stop)));
                        }
                        _ => r.note(t, "carry", format!("Carried to MTF: {} shares, overnight stop {}{trimmed}", c.qty, inr(c.stop))),
                    }
                    r.carry = Some(c);
                }
            }
            "carryFailed" => {
                if let Some(r) = self.rec(&pos) {
                    r.note(t, "carry", format!("Carry failed: {}", s(v, "reason").unwrap_or_default()));
                }
            }
            "mtfInterest" => self.interest(v, t),
            "reconciled" => {
                if let Some(q) = f(v, "adopted") {
                    self.adopt(v, &market, &pos, t, q);
                } else if let (Some(q), Some(r)) = (f(v, "cut"), self.rec(&pos)) {
                    r.note(t, "note", format!("Restart: cut by {q} to agree with the paper broker"));
                }
            }
            "blocked" => {
                let rule = s(v, "kind").map(str::to_string);
                self.adhere(v, "blocked", rule, s(v, "reason").unwrap_or_default().to_string());
            }
            "ticketRefused" => self.adhere(v, "ticketRefused", None, s(v, "reason").unwrap_or_default().to_string()),
            "ticketRejected" => self.adhere(v, "ticketRejected", None, "Rejected by the owner".into()),
            "ticketExpired" => self.adhere(v, "ticketExpired", None, "Expired unconfirmed".into()),
            "ticketWithdrawn" => self.adhere(v, "ticketWithdrawn", None, "Benched by the owner".into()),
            "entryCancelled" => self.adhere(v, "entryCancelled", None, if v.get("benched").and_then(Value::as_bool).unwrap_or(false) { "Benched by the owner".into() } else if v.get("late").and_then(Value::as_bool).unwrap_or(false) { "The entry did not fill in time".into() } else { "The entry order ended unfilled".into() }),
            "kill" => self.adhere(v, "kill", None, "Kill switch".into()),
            "paperFill" => self.paper_fill(v, &market, t),
            _ => {}
        }
    }

    fn fill(&mut self, v: &Value, market: &str, pos: &str, t: i64) {
        let role = s(v, "role").unwrap_or("entry").to_string();
        let buy = v.get("buy").and_then(Value::as_bool).unwrap_or(role == "entry");
        let (qty, price) = (f(v, "qty").unwrap_or(0.0), f(v, "price").unwrap_or(0.0));
        let expected = f(v, "expected");
        if !buy {
            *self.engine_sells.entry((market.to_string(), t)).or_default() += qty;
        }
        if role == "entry" {
            if let Some(r) = self.rec(pos) {
                // A second fill of the entry: the average moves.
                let q = r.qty + qty;
                r.entry_price = r.entry_price.map(|e| (e * r.qty + price * qty) / q);
                r.qty = q;
                r.fills.push(FillRow { ts: t, buy: true, qty, price, order: format!("{pos}:entry"), role });
                return;
            }
            self.open(market, pos, t, qty, price, expected);
            return;
        }
        let partial_why = (role == "partial").then(|| self.partial_why.remove(pos)).flatten();
        let exit_why = (role == "exit").then(|| self.exit_why.get(pos).cloned()).flatten();
        let Some(r) = self.rec(pos) else { return };
        let n = r.fills.len();
        r.fills.push(FillRow { ts: t, buy: false, qty, price, order: format!("{pos}:{role}:{n}"), role: role.clone() });
        let slip = expected.map(|e| format!(" (asked {})", inr(e))).unwrap_or_default();
        match role.as_str() {
            "partial" => {
                // A plan's target: "Target 1", the tranche it sold.
                let reason = partial_why.unwrap_or_else(|| "Partial".into());
                let what = if reason.starts_with("Target") { reason.to_lowercase() } else { "partial".into() };
                r.note(t, "fill", format!("Sold {qty} at {}{slip} — {what}", inr(price)));
                r.partials.push(Leg { ts: t, qty, price, expected, reason, gap: false });
            }
            "stop" => {
                r.note(t, "fill", format!("Sold {qty} at {}{slip} — stop", inr(price)));
                r.exits.push(Leg { ts: t, qty, price, expected, reason: "stop".into(), gap: false });
            }
            _ => {
                let (reason, gap) = exit_why.unwrap_or_else(|| ("manual".into(), false));
                r.note(t, "fill", format!("Sold {qty} at {}{slip} — {}", inr(price), exit_reason_text(&reason)));
                r.exits.push(Leg { ts: t, qty, price, expected, reason, gap });
            }
        }
    }

    fn open(&mut self, market: &str, pos: &str, t: i64, qty: f64, price: f64, expected: Option<f64>) {
        let order = self.entry_order.remove(pos);
        let day = IstDate::of_ms(t);
        let same_day = |x: &Value| IstDate::of_ms(ts(x)) == day && ts(x) <= t;
        // Before `entryOrder` was journalled: a ticket of the stock that day, of the fill's limit, says the rules made it.
        let origin = match order.as_ref().and_then(|o| s(o, "origin")) {
            Some(o) => o.to_string(),
            None => match self.ticket.get(market).filter(|x| same_day(x) && t - ts(x) <= 20 * 60_000) {
                Some(tk) if expected.zip(f(tk, "entryLimit")).is_some_and(|(e, l)| (e - l).abs() < 1e-6) => "auto".into(),
                _ => "manual".into(),
            },
        };
        let engine = origin == "auto" || origin == "ticket";
        let signal = self.signal.get(market).filter(|x| engine && same_day(x)).cloned();
        let ticket = self.ticket.get(market).filter(|x| engine && same_day(x)).cloned();
        let product = match order.as_ref().and_then(|o| s(o, "product")) {
            Some("mtf") => "mtf",
            _ => "mis",
        };
        let mut r = TradeRecord {
            id: format!("paper-{pos}"),
            source: "paper".into(),
            market: market.to_string(),
            symbol: symbol_of(market),
            template: if engine { PDH_BREAKOUT } else { MANUAL }.into(),
            origin: origin.clone(),
            side: "long".into(),
            product: product.into(),
            status: "open".into(),
            entry_time: t,
            entry_day: day.to_string(),
            entry_price: Some(price),
            planned_entry: expected.or_else(|| order.as_ref().and_then(|o| f(o, "limit"))),
            qty,
            stop_basis: order.as_ref().and_then(|o| s(o, "stopBasis")).or_else(|| ticket.as_ref().and_then(|x| s(x, "stopBasis"))).map(str::to_string),
            rvol: order.as_ref().and_then(|o| f(o, "rvol")).or_else(|| signal.as_ref().and_then(|x| f(x, "rvol"))),
            pdh: order.as_ref().and_then(|o| f(o, "pdh")).or_else(|| signal.as_ref().and_then(|x| f(x, "pdh"))),
            entry_no: order.as_ref().and_then(|o| o.get("entryNo")?.as_u64()).or_else(|| signal.as_ref().and_then(|x| x.get("entryNo")?.as_u64())).map(|n| n as u32),
            regime: order.as_ref().and_then(|o| o.get("regime")).or_else(|| ticket.as_ref().and_then(|x| x.get("regime"))).and_then(|v| serde_json::from_value(v.clone()).ok()),
            ..TradeRecord::default()
        };
        if let Some(sg) = &signal {
            r.note(ts(sg), "signal", format!("Signal: 5-min close {} above PDH {}, RVol {:.1}× — {}", inr(f(sg, "close").unwrap_or(0.0)), inr(f(sg, "pdh").unwrap_or(0.0)), f(sg, "rvol").unwrap_or(0.0), s(sg, "reason").unwrap_or_default()));
        }
        if let Some(tk) = &ticket {
            r.note(ts(tk), "ticket", format!("Ticket: {} at {}, stop {} ({}), risk {} ({:.2}%)", f(tk, "qty").unwrap_or(0.0), inr(f(tk, "entryLimit").unwrap_or(0.0)), inr(f(tk, "stop").unwrap_or(0.0)), s(tk, "stopBasis").unwrap_or("–"), rs(f(tk, "riskRs").unwrap_or(0.0)), f(tk, "riskPct").unwrap_or(0.0)));
        }
        if let Some(o) = &order {
            let how = match origin.as_str() {
                "auto" => "placed by the rules (auto)",
                "ticket" => "ticket confirmed",
                _ => "manual order",
            };
            r.note(ts(o), "order", format!("Entry order: {} at {}, stop {} — {how}", f(o, "qty").unwrap_or(0.0), inr(f(o, "limit").unwrap_or(0.0)), inr(f(o, "stop").unwrap_or(0.0))));
        }
        if let Some(g) = r.regime {
            let of = g.full_qty.filter(|&n| n as f64 != qty).map(|n| format!(": {qty} shares instead of {n}")).unwrap_or_default();
            r.note(order.as_ref().map_or(t, ts), "regime", format!("{}{of} ({:.0}% likely)", g.words(), g.probability * 100.0));
        }
        let slip = expected.map(|e| format!(" (limit {}, {} a share)", inr(e), rs(price - e))).unwrap_or_default();
        r.note(t, "fill", format!("Bought {qty} at {}{slip}", inr(price)));
        r.fills.push(FillRow { ts: t, buy: true, qty, price, order: format!("{pos}:entry"), role: "entry".into() });
        if let Some(c) = self.capital {
            self.capital_at.insert(r.id.clone(), c);
        }
        self.by_pos.insert(pos.to_string(), self.records.len());
        self.records.push(r);
    }

    fn adopt(&mut self, v: &Value, market: &str, pos: &str, t: i64, qty: f64) {
        if self.by_pos.contains_key(pos) {
            return;
        }
        let product = if s(v, "product") == Some("mtf") { "mtf" } else { "mis" };
        let mut r = TradeRecord {
            id: format!("paper-{pos}"),
            source: "paper".into(),
            market: market.to_string(),
            symbol: symbol_of(market),
            template: MANUAL.into(),
            origin: "adopted".into(),
            side: "long".into(),
            product: product.into(),
            status: "open".into(),
            entry_time: t,
            entry_day: IstDate::of_ms(t).to_string(),
            entry_price: f(v, "entry"),
            initial_stop: f(v, "stop"),
            qty,
            ..TradeRecord::default()
        };
        r.note(t, "note", format!("Restart: {qty} shares the paper broker held became a managed position"));
        if let Some(e) = r.entry_price {
            r.fills.push(FillRow { ts: t, buy: true, qty, price: e, order: format!("{pos}:entry"), role: "entry".into() });
        }
        self.by_pos.insert(pos.to_string(), self.records.len());
        self.records.push(r);
    }

    fn interest(&mut self, v: &Value, t: i64) {
        let items = v.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
        let mut placed = 0.0;
        for it in &items {
            let c = f(it, "charged").unwrap_or(0.0);
            if let Some(pos) = s(it, "positionId")
                && let Some(r) = self.rec(pos)
            {
                r.interest += c;
                r.note(t, "interest", format!("MTF interest {}", rs(c)));
                placed += c;
            }
        }
        if !items.is_empty() {
            return;
        }
        // An older line, the day's total alone: shared by the open MTF positions' value.
        let total = f(v, "charged").unwrap_or(0.0) - placed;
        let open: Vec<usize> = self.records.iter().enumerate().filter(|(_, r)| r.source == "paper" && r.status == "open" && r.product != "mis").map(|(i, _)| i).collect();
        let value: f64 = open.iter().map(|&i| self.records[i].qty * self.records[i].entry_price.unwrap_or(0.0)).sum();
        if value <= 0.0 {
            return;
        }
        for i in open {
            let r = &mut self.records[i];
            let c = total * r.qty * r.entry_price.unwrap_or(0.0) / value;
            r.interest += c;
            r.note(t, "interest", format!("MTF interest {} (share of the day's)", rs(c)));
        }
    }

    /// A paper fill of no managed position (a manual or CNC order, the
    /// broker's square-off or a reset's close): what the positions do not
    /// account for becomes a fill of a round trip.
    fn paper_fill(&mut self, v: &Value, market: &str, t: i64) {
        let buy = s(v, "side") == Some("buy");
        let qty = f(v, "qty").unwrap_or(0.0);
        let engine = if buy { 0.0 } else { self.engine_sells.get(&(market.to_string(), t)).copied().unwrap_or(0.0) };
        let left = qty - engine;
        if left <= 1e-9 {
            return;
        }
        self.seq += 1;
        let order = s(v, "orderId").map(str::to_string).unwrap_or_else(|| format!("pf{}", self.seq));
        self.unmanaged.push(super::fifo::RawFill {
            ts: t,
            market: market.to_string(),
            symbol: symbol_of(market),
            buy,
            qty: left,
            price: f(v, "price").unwrap_or(0.0),
            product: s(v, "product").unwrap_or("intraday").to_string(),
            order,
        });
    }

    /// Risk % of each record, now that the capital is known; and the records.
    pub fn finish(mut self) -> (Vec<TradeRecord>, Vec<Adherence>, Vec<super::fifo::RawFill>) {
        for r in &mut self.records {
            if let (Some(e), Some(st)) = (r.entry_price, r.initial_stop)
                && e > st
            {
                let risk = money((e - st) * r.qty);
                r.risk_rs = Some(risk);
                r.risk_pct = self.capital_at.get(&r.id).copied().or(self.capital).filter(|c| *c > 0.0).map(|c| round2(risk / c * 100.0));
            }
        }
        (self.records, self.adherence, self.unmanaged)
    }
}

/// A record of a round trip of fills (`fifo::Episode`).
pub fn of_episode(ep: &Episode, id: String, source: &str) -> TradeRecord {
    let first = ep.fills.first().map(|(f, _)| f.ts).unwrap_or(0);
    let opening: Vec<&super::fifo::RawFill> = ep.fills.iter().filter(|(_, o)| *o).map(|(f, _)| f).collect();
    let q: f64 = opening.iter().map(|f| f.qty).sum();
    let entry = (q > 0.0).then(|| opening.iter().map(|f| f.qty * f.price).sum::<f64>() / q);
    let key = match (&ep.converted_from, product_key(&ep.product)) {
        (Some(_), "mtf") => "mis-mtf",
        (Some(_), "cnc") => "mis-cnc",
        (_, k) => k,
    };
    let mut r = TradeRecord {
        id,
        source: source.into(),
        market: ep.market.clone(),
        symbol: ep.symbol.clone(),
        template: MANUAL.into(),
        origin: "fills".into(),
        side: if ep.long { "long" } else { "short" }.into(),
        product: key.into(),
        carried: ep.converted_from.is_some(),
        status: if ep.closed { "closed" } else { "open" }.into(),
        entry_time: first,
        entry_day: IstDate::of_ms(first).to_string(),
        entry_price: entry,
        qty: q,
        pnl_gross: (!ep.orphan).then_some(money(ep.realised)),
        ..TradeRecord::default()
    };
    for (fl, opening) in &ep.fills {
        let verb = if fl.buy { "Bought" } else { "Sold" };
        r.note(fl.ts, "fill", format!("{verb} {} at {} ({})", fl.qty, inr(fl.price), product_path(product_key(&fl.product))));
        r.fills.push(FillRow { ts: fl.ts, buy: fl.buy, qty: fl.qty, price: fl.price, order: fl.order.clone(), role: if *opening { "entry".into() } else { "exit".into() } });
        if !opening {
            r.exits.push(Leg { ts: fl.ts, qty: fl.qty, price: fl.price, expected: None, reason: "fill".into(), gap: false });
        }
    }
    if ep.orphan {
        r.note(first, "note", "Sold shares bought before the journal began: no entry known".into());
    }
    if ep.converted_from.is_some() {
        r.note(first, "carry", format!("Carried: converted from MIS to {}", product_path(product_key(&ep.product))));
    }
    if ep.closed {
        let last = ep.fills.last().map(|(f, _)| f.ts).unwrap_or(first);
        r.exit_time = Some(last);
        r.exit_day = Some(IstDate::of_ms(last).to_string());
        r.exit_reason = Some("fill".into());
        if let Some(g) = r.pnl_gross {
            r.note(last, "closed", format!("Closed: {}", rs(g)));
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indian_grouping() {
        assert_eq!(inr(0.0), "0.00");
        assert_eq!(inr(999.5), "999.50");
        assert_eq!(inr(1000.0), "1,000.00");
        assert_eq!(inr(123456.0), "1,23,456.00");
        assert_eq!(inr(12345678.9), "1,23,45,678.90");
        assert_eq!(rs(-4560.5), "−₹4,560.50");
    }
}
