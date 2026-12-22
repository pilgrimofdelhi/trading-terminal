//! The trade journal from journal-line fixtures: what each kind of day makes
//! of a record, Dhan's round trips and their link, the stats by hand, the
//! filters, edits across rebuilds, the pictures, and the HTTP API's gate.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tradoor_brokers::IstDate;
use tradoor_core::Candle;

use super::record::TradeRecord;
use super::stats::{self, Filter};
use super::{AutoJournal, BarSource, EditBody};

const A: &str = "index:AAA_NS";
const B: &str = "index:BBB_NS";

fn mon() -> IstDate {
    "2026-12-14".parse().unwrap()
}

fn at(day: IstDate, h: u32, m: u32) -> i64 {
    day.at_minute(h * 60 + m)
}

fn temp_dir(name: &str) -> PathBuf {
    static N: AtomicI64 = AtomicI64::new(0);
    let d = std::env::temp_dir().join(format!("stonky-jr-{name}-{}-{}-{}", std::process::id(), tradoor_store::now_ms(), N.fetch_add(1, Ordering::SeqCst)));
    std::fs::create_dir_all(&d).unwrap();
    d
}

struct Rig {
    dir: PathBuf,
    now: Arc<AtomicI64>,
    j: Arc<AutoJournal>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[derive(Default)]
struct FakeBars(Mutex<Vec<Candle>>, Mutex<Vec<String>>);

impl BarSource for FakeBars {
    fn bars5(&self, symbol: &str, from: i64, to: i64) -> Vec<Candle> {
        self.1.lock().unwrap().push(symbol.to_string());
        self.0.lock().unwrap().iter().filter(|c| c.open_time >= from && c.open_time <= to).cloned().collect()
    }
}

fn rig(name: &str, bars: Option<Arc<FakeBars>>) -> Rig {
    let dir = temp_dir(name);
    let now = Arc::new(AtomicI64::new(at(mon(), 16, 0)));
    let n = now.clone();
    let j = AutoJournal::new(&dir, bars.map(|b| b as Arc<dyn BarSource>), Arc::new(move || n.load(Ordering::SeqCst)));
    Rig { dir, now, j }
}

fn append(path: &Path, lines: &[Value]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut text = std::fs::read_to_string(path).unwrap_or_default();
    for l in lines {
        text.push_str(&l.to_string());
        text.push('\n');
    }
    std::fs::write(path, text).unwrap();
}

impl Rig {
    fn paper(&self, day: IstDate, lines: &[Value]) {
        let (y, m, d) = day.ymd();
        append(&self.dir.join("trade/journal").join(format!("{y:04}{m:02}{d:02}.jsonl")), lines);
    }

    fn dhan(&self, day: IstDate, lines: &[Value]) {
        let (y, m, d) = day.ymd();
        append(&self.dir.join("account/trades").join(format!("{y:04}{m:02}{d:02}.jsonl")), lines);
    }

    fn records(&self) -> Vec<TradeRecord> {
        self.j.fresh().records.clone()
    }

    fn record(&self, id: &str) -> TradeRecord {
        self.records().into_iter().find(|r| r.id == id).unwrap_or_else(|| panic!("no {id} in {:?}", self.records().iter().map(|r| r.id.clone()).collect::<Vec<_>>()))
    }
}

// ---------------------------------------------------------------- fixtures

/// A confirmed ticket's trade: entry 1818 @ 101.60 (limit 101.75), stop 99 (day low),
/// half booked at +4%, breakeven, trailed, the rest out on the trail stop.
fn full_day(day: IstDate, pos: &str) -> Vec<Value> {
    let t = |h, m| at(day, h, m);
    vec![
        json!({"type":"signal","ts":t(10,5),"market":A,"pdh":100.0,"close":101.5,"last":101.6,"rvol":2.5,"entryNo":1,"reason":"5-min close above PDH"}),
        json!({"type":"ticket","ts":t(10,5),"market":A,"qty":1818,"entryLimit":101.75,"stop":99.0,"slLimit":98.5,"riskRs":4999.5,"riskPct":0.49995,"notional":184981.5,"stopBasis":"dayLow","cap":"risk"}),
        json!({"type":"entryOrder","ts":t(10,6),"market":A,"positionId":pos,"origin":"ticket","entryNo":1,"qty":1818,"limit":101.75,"stop":99.0,"stopBasis":"dayLow","riskRs":4999.5,"riskPct":0.49995,"product":"intraday","pdh":100.0,"rvol":2.5}),
        json!({"type":"fill","ts":t(10,6),"market":A,"positionId":pos,"role":"entry","buy":true,"qty":1818,"price":101.6,"expected":101.75,"slippage":-0.15}),
        json!({"type":"stopMove","ts":t(10,6),"market":A,"positionId":pos,"why":"initial","from":null,"to":99.0,"slLimit":98.5}),
        json!({"type":"partial","ts":t(10,20),"market":A,"positionId":pos,"qty":909,"limit":105.6,"at":105.7,"reason":"+4% from entry 101.60"}),
        json!({"type":"stopMove","ts":t(10,20),"market":A,"positionId":pos,"why":"breakeven","from":99.0,"to":101.6,"slLimit":101.1}),
        json!({"type":"fill","ts":t(10,21),"market":A,"positionId":pos,"role":"partial","buy":false,"qty":909,"price":105.7,"expected":105.6,"slippage":-0.1}),
        json!({"type":"stopMove","ts":t(11,30),"market":A,"positionId":pos,"why":"trail","from":101.6,"to":106.0,"slLimit":105.5}),
        json!({"type":"fill","ts":t(12,10),"market":A,"positionId":pos,"role":"stop","buy":false,"qty":909,"price":105.95,"expected":106.0,"slippage":0.05}),
        json!({"type":"exit","ts":t(12,10),"market":A,"positionId":pos,"reason":"trail","qty":909,"limit":null,"at":105.95,"gap":false}),
        // P&L: 909 × 4.10 + 909 × 4.35 = 7681.05; R per share 2.60 → 7681.05 / (1818 × 2.6) = 1.625.
        json!({"type":"closed","ts":t(12,10),"market":A,"positionId":pos,"reason":"trail","pnl":7681.05,"rMultiple":1.625,"maeR":0.2,"mfeR":2.1,"product":"intraday"}),
    ]
}

/// A manual entry stopped out: 100 @ 200, stop 198, out at 197.9.
fn stopped(day: IstDate, pos: &str, market: &str, origin: &str, entry_no: u32, h: u32) -> Vec<Value> {
    let t = |m| at(day, h, m);
    vec![
        json!({"type":"entryOrder","ts":t(0),"market":market,"positionId":pos,"origin":origin,"entryNo":entry_no,"qty":100,"limit":200.0,"stop":198.0,"stopBasis":"minPct","riskRs":200.0,"riskPct":0.02,"product":"intraday","pdh":199.0,"rvol":3.0}),
        json!({"type":"fill","ts":t(0),"market":market,"positionId":pos,"role":"entry","buy":true,"qty":100,"price":200.0,"expected":200.0,"slippage":0.0}),
        json!({"type":"stopMove","ts":t(0),"market":market,"positionId":pos,"why":"initial","from":null,"to":198.0,"slLimit":197.0}),
        json!({"type":"fill","ts":t(20),"market":market,"positionId":pos,"role":"stop","buy":false,"qty":100,"price":197.9,"expected":198.0,"slippage":0.1}),
        json!({"type":"exit","ts":t(20),"market":market,"positionId":pos,"reason":"stop","qty":100,"limit":null,"at":197.9,"gap":false}),
        json!({"type":"closed","ts":t(20),"market":market,"positionId":pos,"reason":"stop","pnl":-210.0,"rMultiple":-1.05,"maeR":1.05,"mfeR":0.3,"product":"intraday"}),
    ]
}

// ---------------------------------------------------------------- paper records

#[test]
fn a_regime_sized_entry_says_so_in_its_record() {
    let r = rig("regime", None);
    let pos = "20261214-AAA-1";
    let mut lines = full_day(mon(), pos);
    lines[2]["regime"] = json!({"state": "choppy", "probability": 0.71, "multiplier": 0.6, "fullQty": 3030});
    r.paper(mon(), &lines);
    let rec = r.record(&format!("paper-{pos}"));
    let g = rec.regime.expect("the regime is kept");
    assert_eq!((g.state, g.multiplier, g.full_qty), (tradoor_engine::RegimeState::Choppy, 0.6, Some(3030)));
    let note = rec.timeline.iter().find(|m| m.kind == "regime").expect("a timeline line");
    assert_eq!(note.text, "Regime: Choppy ×0.6: 1818 shares instead of 3030 (71% likely)");
    let v = serde_json::to_value(&rec).unwrap();
    assert_eq!(v["regime"]["state"], "choppy");
    // A record of no regime has no such field.
    let r = rig("no-regime", None);
    r.paper(mon(), &full_day(mon(), pos));
    let rec = r.record(&format!("paper-{pos}"));
    assert!(rec.regime.is_none());
    assert!(serde_json::to_value(&rec).unwrap().get("regime").is_none());
}


#[test]
fn a_full_day_makes_one_complete_record() {
    let r = rig("full", None);
    r.paper(mon(), &full_day(mon(), "20261214-AAA-1"));
    let rec = r.record("paper-20261214-AAA-1");
    assert_eq!((rec.source.as_str(), rec.template.as_str(), rec.origin.as_str(), rec.product_path.as_str(), rec.side.as_str(), rec.status.as_str()), ("paper", "PDH breakout", "ticket", "MIS", "long", "closed"));
    assert_eq!((rec.symbol.as_str(), rec.entry_day.as_str(), rec.qty, rec.entry_price, rec.planned_entry), ("AAA", "2026-12-14", 1818.0, Some(101.6), Some(101.75)));
    // Filled 0.15 under the limit: −₹272.70, −14.7 bps.
    assert_eq!((rec.slippage_rs, rec.slippage_bps), (Some(-272.7), Some(-14.7)));
    assert_eq!((rec.initial_stop, rec.stop_basis.as_deref()), (Some(99.0), Some("dayLow")));
    // Risk (101.6 − 99) × 1818 = 4726.80; capital from the ticket 4999.5 / 0.49995% = 10 lakh.
    assert_eq!((rec.risk_rs, rec.risk_pct), (Some(4726.8), Some(0.47)));
    assert_eq!(rec.partials.len(), 1);
    assert_eq!((rec.partials[0].qty, rec.partials[0].price, rec.partials[0].reason.as_str()), (909.0, 105.7, "+4% from entry 101.60"));
    assert_eq!(rec.stop_moves.iter().map(|m| m.why.as_str()).collect::<Vec<_>>(), ["initial", "breakeven", "trail"]);
    assert_eq!(rec.exits.len(), 1);
    assert_eq!((rec.exits[0].reason.as_str(), rec.exit_reason.as_deref()), ("trail", Some("trail")));
    assert_eq!(rec.exit_price, Some((105.7 + 105.95) / 2.0));
    assert_eq!(rec.holding_ms, Some(124 * 60_000));
    assert_eq!((rec.pnl_gross, rec.r_multiple, rec.mae_r, rec.mfe_r), (Some(7681.05), Some(1.63), Some(0.2), Some(2.1)));
    // ₹ MAE/MFE: R × risk.
    assert_eq!((rec.mae_rs, rec.mfe_rs), (Some(945.36), Some(9926.28)));
    assert_eq!((rec.rvol, rec.pdh, rec.above_pdh_pct, rec.entry_no), (Some(2.5), Some(100.0), Some(1.6), Some(1)));
    // Intraday charges on three orders; net = gross − charges.
    assert!(rec.charges.total > 0.0 && rec.charges.stt > 0.0 && rec.charges.dp == 0.0, "{:?}", rec.charges);
    assert_eq!(rec.pnl_net, Some(super::record::money(7681.05 - rec.charges.total)));
    assert_eq!(rec.auto_tags, ["partial"]);
    let kinds: Vec<&str> = rec.timeline.iter().map(|m| m.kind.as_str()).collect();
    assert_eq!(kinds.first(), Some(&"signal"));
    assert!(kinds.ends_with(&["fill", "closed"]), "{kinds:?}");
    for want in ["ticket", "order", "stop", "partial"] {
        assert!(kinds.contains(&want), "{want} in {kinds:?}");
    }
    assert!(rec.timeline.windows(2).all(|w| w[0].ts <= w[1].ts), "in time order");
}

#[test]
fn a_stop_out_and_its_re_entry_are_two_records() {
    let r = rig("reentry", None);
    let mut lines = stopped(mon(), "20261214-BBB-1", B, "auto", 1, 10);
    lines.extend(stopped(mon(), "20261214-BBB-2", B, "auto", 2, 11));
    r.paper(mon(), &lines);
    let first = r.record("paper-20261214-BBB-1");
    let second = r.record("paper-20261214-BBB-2");
    assert_eq!((first.exit_reason.as_deref(), first.r_multiple, first.template.as_str()), (Some("stop"), Some(-1.05), "PDH breakout"));
    assert!(!first.auto_tags.contains(&"re-entry".to_string()));
    assert!(second.auto_tags.contains(&"re-entry".to_string()), "{:?}", second.auto_tags);
    assert_eq!(second.entry_no, Some(2));
}

#[test]
fn a_manual_trade_and_an_unmanaged_round_trip() {
    let r = rig("manual", None);
    let mut lines = stopped(mon(), "20261214-BBB-1", B, "manual", 1, 10);
    // A CNC buy and its sale: no managed position.
    lines.push(json!({"type":"paperFill","ts":at(mon(),11,0),"market":A,"orderId":"p9","side":"buy","qty":10,"price":100.0,"product":"cnc","manual":true,"realised":null}));
    lines.push(json!({"type":"paperFill","ts":at(mon(),14,0),"market":A,"orderId":"p10","side":"sell","qty":10,"price":103.0,"product":"cnc","manual":true,"realised":30.0}));
    r.paper(mon(), &lines);
    let m = r.record("paper-20261214-BBB-1");
    assert_eq!((m.template.as_str(), m.origin.as_str()), ("Manual", "manual"));
    let u = r.record("paper-m-20261214-AAA-1");
    assert_eq!((u.source.as_str(), u.template.as_str(), u.product_path.as_str(), u.pnl_gross, u.status.as_str()), ("paper", "Manual", "CNC", Some(30.0), "closed"));
    assert!(u.r_multiple.is_none(), "no stop, no R");
    // Delivery: STT on both sides and a DP charge.
    assert_eq!(u.charges.dp, 12.5);
}

#[test]
fn an_older_journal_without_entry_orders_still_knows_the_rules_made_it() {
    let r = rig("legacy", None);
    let lines: Vec<Value> = full_day(mon(), "20261214-AAA-1").into_iter().filter(|l| l["type"] != "entryOrder").collect();
    r.paper(mon(), &lines);
    let rec = r.record("paper-20261214-AAA-1");
    assert_eq!((rec.template.as_str(), rec.origin.as_str(), rec.rvol), ("PDH breakout", "auto", Some(2.5)));
    // A fill whose limit no ticket had: manual.
    let r2 = rig("legacy2", None);
    let lines: Vec<Value> = stopped(mon(), "20261214-BBB-1", B, "manual", 1, 10).into_iter().filter(|l| l["type"] != "entryOrder").collect();
    r2.paper(mon(), &lines);
    assert_eq!(r2.record("paper-20261214-BBB-1").template, "Manual");
}

#[test]
fn a_carry_to_mtf_over_two_days_with_interest() {
    let r = rig("carry", None);
    let tue = mon().add_days(1);
    let wed = mon().add_days(2);
    let pos = "20261214-AAA-1";
    let mut day1: Vec<Value> = full_day(mon(), pos).into_iter().take(8).collect();
    day1.extend([
        json!({"type":"review","ts":at(mon(),15,0),"market":A,"positionId":pos,"carry":true,"checks":{"mtf":true,"rMultiple":true,"closeInRange":true,"noEvents":true,"marketOk":true,"margin":true},"reasons":[],"decidedBy":"rules"}),
        json!({"type":"carry","ts":at(mon(),15,0),"market":A,"positionId":pos,"qty":909,"stop":103.0,"trimQty":0,"carriedRisk":0.0}),
        json!({"type":"stopMove","ts":at(mon(),15,0),"market":A,"positionId":pos,"why":"carry","from":101.6,"to":103.0,"slLimit":102.5}),
        json!({"type":"mtfInterest","ts":at(mon(),15,31),"charged":30.0,"items":[{"market":A,"positionId":pos,"charged":30.0}]}),
    ]);
    r.paper(mon(), &day1);
    r.paper(tue, &[
        json!({"type":"stopMove","ts":at(tue,9,15),"market":A,"positionId":pos,"why":"overnight","from":103.0,"to":104.0,"slLimit":103.5}),
        // An older line: the day's total alone, shared by the open MTF positions.
        json!({"type":"mtfInterest","ts":at(tue,15,31),"charged":31.5}),
    ]);
    r.paper(wed, &[
        json!({"type":"fill","ts":at(wed,10,0),"market":A,"positionId":pos,"role":"stop","buy":false,"qty":909,"price":110.0,"expected":110.0,"slippage":0.0}),
        json!({"type":"exit","ts":at(wed,10,0),"market":A,"positionId":pos,"reason":"stop","qty":909,"limit":null,"at":110.0,"gap":false}),
        json!({"type":"closed","ts":at(wed,10,0),"market":A,"positionId":pos,"reason":"stop","pnl":11454.0,"rMultiple":2.42,"maeR":0.2,"mfeR":3.4,"product":"mtf"}),
    ]);
    let rec = r.record(&format!("paper-{pos}"));
    assert_eq!((rec.product.as_str(), rec.product_path.as_str(), rec.carried), ("mis-mtf", "MIS→MTF", true));
    assert_eq!((rec.entry_day.as_str(), rec.exit_day.as_deref(), rec.day()), ("2026-12-14", Some("2026-12-16"), "2026-12-16"));
    assert_eq!(rec.interest, 61.5);
    assert!(rec.review.as_ref().is_some_and(|v| v.carry && v.decided_by == "rules"));
    assert_eq!(rec.carry.as_ref().map(|c| (c.qty, c.stop)), Some((909.0, 103.0)));
    assert!(rec.holding_ms.unwrap() > 86_400_000);
    // Delivery charges: STT both sides, one DP charge (one day of sales after the carry… and the partial's).
    assert!(rec.charges.dp > 0.0);
    assert_eq!(rec.pnl_net, Some(super::record::money(11454.0 - rec.charges.total - 61.5)));
    assert!(rec.auto_tags.contains(&"carried".to_string()));
    assert!(rec.timeline.iter().any(|m| m.kind == "interest"));
}

/// The carry as a sale and a buy back (Dhan cannot convert MIS to MTF): both
/// legs are the trade's fills, the trim a partial, the switch's cost told.
#[test]
fn a_carry_by_sale_and_buy_back_is_one_trade_with_both_legs() {
    let r = rig("switch", None);
    let tue = mon().add_days(1);
    let pos = "20261214-AAA-1";
    let mut day1: Vec<Value> = full_day(mon(), pos).into_iter().take(5).collect();
    day1.extend([
        json!({"type":"review","ts":at(mon(),15,0),"market":A,"positionId":pos,"carry":true,"checks":{"mtf":true,"rMultiple":true,"closeInRange":true,"noEvents":true,"marketOk":true,"margin":true},"reasons":[],"decidedBy":"rules"}),
        json!({"type":"partial","ts":at(mon(),15,15),"market":A,"positionId":pos,"qty":318,"limit":104.4,"at":104.4,"reason":"Carry trim: ₹4,726.80 carried risk over 0.5% of capital (₹5,000)"}),
        json!({"type":"carry","ts":at(mon(),15,15),"market":A,"positionId":pos,"qty":1500,"stop":99.0,"trimQty":318,"carriedRisk":3900.0,"sold":1818,"sellPrice":104.4,"buyPrice":104.6,"switchCost":300.0}),
        json!({"type":"stopMove","ts":at(mon(),15,15),"market":A,"positionId":pos,"why":"carry","from":99.0,"to":99.0,"slLimit":98.5}),
    ]);
    r.paper(mon(), &day1);
    r.paper(tue, &[
        json!({"type":"partial","ts":at(tue,10,0),"market":A,"positionId":pos,"qty":750,"limit":105.6,"at":105.7,"reason":"+4% from entry 101.60"}),
        json!({"type":"fill","ts":at(tue,10,1),"market":A,"positionId":pos,"role":"partial","buy":false,"qty":750,"price":105.7,"expected":105.6,"slippage":-0.1}),
        json!({"type":"exit","ts":at(tue,11,0),"market":A,"positionId":pos,"reason":"manual","qty":750,"limit":106.0,"at":106.0,"gap":false}),
        json!({"type":"fill","ts":at(tue,11,0),"market":A,"positionId":pos,"role":"exit","buy":false,"qty":750,"price":106.0,"expected":106.0,"slippage":0.0}),
        json!({"type":"closed","ts":at(tue,11,0),"market":A,"positionId":pos,"reason":"manual","pnl":7000.0,"rMultiple":1.48,"maeR":0.1,"mfeR":1.8,"product":"mtf"}),
    ]);
    let rec = r.record(&format!("paper-{pos}"));
    assert_eq!((rec.product.as_str(), rec.product_path.as_str(), rec.carried, rec.status.as_str()), ("mis-mtf", "MIS→MTF", true, "closed"));
    let c = rec.carry.clone().unwrap();
    assert_eq!((c.qty, c.trim_qty, c.sold, c.sell_price, c.buy_price, c.switch_cost), (1500.0, 318.0, Some(1818.0), Some(104.4), Some(104.6), Some(300.0)));
    let fills: Vec<(&str, bool, f64, f64)> = rec.fills.iter().map(|f| (f.role.as_str(), f.buy, f.qty, f.price)).collect();
    assert_eq!(fills, [("entry", true, 1818.0, 101.6), ("carry-sell", false, 1818.0, 104.4), ("carry-buy", true, 1500.0, 104.6), ("partial", false, 750.0, 105.7), ("exit", false, 750.0, 106.0)]);
    // The trim is a partial leg of its own reason; the later +4% partial keeps its own.
    let legs: Vec<(f64, &str)> = rec.partials.iter().map(|l| (l.qty, l.reason.as_str())).collect();
    assert_eq!(legs, [(318.0, "Carry trim: ₹4,726.80 carried risk over 0.5% of capital (₹5,000)"), (750.0, "+4% from entry 101.60")]);
    // Only "carried": a carry trim is not the trade's own partial… but the later one is.
    assert!(rec.auto_tags.contains(&"carried".to_string()) && rec.auto_tags.contains(&"partial".to_string()));
    assert!(rec.timeline.iter().any(|m| m.text == "Carried MIS→MTF: sold 1818 intraday at 104.40, bought 1500 back as MTF at 104.60 (switch cost ₹300.00), overnight stop 99.00, 318 trimmed"), "{:?}", rec.timeline);
    // Four orders' brokerage at least (entry, sale, buy back, two sells): every leg charged.
    assert!(rec.charges.brokerage > 0.0 && rec.pnl_net.unwrap() < 7000.0);
}

#[test]
fn a_paper_reset_in_between_ends_what_was_open_and_its_closing_fills_are_not_trades_twice() {
    let r = rig("reset", None);
    let pos = "20261214-AAA-1";
    // An older journal: a position the reset ended with no `closed` of its own.
    let mut lines: Vec<Value> = full_day(mon(), pos).into_iter().take(5).collect();
    lines.push(json!({"type":"paperReset","ts":at(mon(),11,0),"at":at(mon(),11,0),"capital":500000.0,"forced":true}));
    // After it: a position closed by a forced reset (the engine's lines and the broker-level fill, same moment).
    lines.extend(stopped(mon(), "20261214-BBB-5", B, "manual", 1, 12).into_iter().take(3));
    let ts = at(mon(), 13, 0);
    lines.extend([
        json!({"type":"exit","ts":ts,"market":B,"positionId":"20261214-BBB-5","reason":"manual","qty":100,"limit":201.0,"at":201.0,"gap":false}),
        json!({"type":"fill","ts":ts,"market":B,"positionId":"20261214-BBB-5","role":"exit","buy":false,"qty":100,"price":201.0,"expected":201.0,"slippage":0.0}),
        json!({"type":"closed","ts":ts,"market":B,"positionId":"20261214-BBB-5","reason":"manual","pnl":100.0,"rMultiple":0.5,"maeR":0.0,"mfeR":0.6,"product":"intraday"}),
        json!({"type":"paperFill","ts":ts,"market":B,"orderId":"r1","side":"sell","qty":100,"price":201.0,"product":"intraday","reset":true}),
        json!({"type":"paperReset","ts":ts + 1,"at":ts + 1,"capital":400000.0,"forced":true}),
    ]);
    r.paper(mon(), &lines);
    let recs = r.records();
    assert_eq!(recs.len(), 2, "no round trip from the reset's fill: {:?}", recs.iter().map(|r| &r.id).collect::<Vec<_>>());
    let a = r.record(&format!("paper-{pos}"));
    assert_eq!((a.status.as_str(), a.exit_reason.as_deref(), a.pnl_gross), ("closed", Some("paperReset"), None));
    let b = r.record("paper-20261214-BBB-5");
    assert_eq!((b.exit_reason.as_deref(), b.pnl_gross), (Some("manual"), Some(100.0)));
    // Risk % against the capital its order was sized on (its entry order's), not the later reset's.
    assert_eq!(b.risk_pct, Some(0.02));
    assert!(b.auto_tags.contains(&"override".to_string()));
}

#[test]
fn rule_events_are_kept_for_adherence() {
    let r = rig("rules", None);
    let t = at(mon(), 10, 0);
    r.paper(mon(), &[
        json!({"type":"blocked","ts":t,"market":A,"kind":"openRisk","reason":"Open risk would be 2.1%"}),
        json!({"type":"blocked","ts":t,"market":B,"kind":"openRisk","reason":"Open risk would be 2.2%"}),
        json!({"type":"blocked","ts":t,"market":B,"kind":"dailyLoss","reason":"Daily loss"}),
        json!({"type":"ticketRejected","ts":t,"market":A,"ticketId":"t1"}),
        json!({"type":"ticketExpired","ts":t,"market":A,"ticketId":"t2"}),
        json!({"type":"ticketRefused","ts":t,"market":A,"ticketId":"t3","reason":"Past the entry window"}),
        json!({"type":"entryCancelled","ts":t,"market":A,"positionId":"x","late":true}),
        json!({"type":"kill","ts":t}),
        json!({"type":"kill","ts":t + 1}),
    ]);
    let book = r.j.fresh();
    let rules: Vec<_> = book.adherence.iter().collect();
    let s = stats::stats(&[], &rules);
    let a = &s["adherence"];
    assert_eq!((a["blocked"].clone(), a["ticketsRejected"].clone(), a["ticketsExpired"].clone(), a["ticketsRefused"].clone(), a["entriesCancelled"].clone(), a["killDays"].clone()), (json!(3), json!(1), json!(1), json!(1), json!(1), json!(1)));
    assert_eq!(a["blockedBy"][0], json!({"key": "openRisk", "label": "Open risk limit", "count": 2}));
    // A symbol filter keeps that stock's.
    let f = Filter { symbol: Some("BBB".into()), ..Filter::default() };
    assert_eq!(book.adherence.iter().filter(|x| f.takes_rule(x)).count(), 2);
    // Dhan alone: no paper rules.
    let f = Filter { source: Some("dhan".into()), ..Filter::default() };
    assert_eq!(book.adherence.iter().filter(|x| f.takes_rule(x)).count(), 0);
}

#[test]
fn a_rebuild_is_idempotent() {
    let r = rig("idem", None);
    r.paper(mon(), &full_day(mon(), "20261214-AAA-1"));
    let one = r.j.build().records;
    let two = r.j.build().records;
    assert_eq!(one, two);
    assert_eq!(one.len(), 1);
}

// ---------------------------------------------------------------- Dhan

#[allow(clippy::too_many_arguments)]
fn dhan_line(id: &str, order: &str, ts: i64, side: &str, qty: i64, price: f64, product: &str, symbol: &str) -> Value {
    json!({"broker":"dhan","id":id,"orderId":order,"market":format!("index:{symbol}_NS"),"symbol":symbol,"exchange":"NSE","side":side,"qty":qty,"price":price,"product":product,"time":ts,"seen":ts + 5000})
}

#[test]
fn dhan_round_trips_link_to_the_paper_position_they_match() {
    let r = rig("dhan", None);
    r.paper(mon(), &full_day(mon(), "20261214-AAA-1"));
    r.dhan(mon(), &[
        dhan_line("x1", "o1", at(mon(), 10, 7), "buy", 50, 101.8, "intraday", "AAA"),
        dhan_line("x2", "o2", at(mon(), 12, 11), "sell", 30, 105.0, "intraday", "AAA"),
        dhan_line("x3", "o3", at(mon(), 12, 12), "sell", 20, 106.0, "intraday", "AAA"),
        // Seen twice (two polls): once.
        dhan_line("x3", "o3", at(mon(), 12, 12), "sell", 20, 106.0, "intraday", "AAA"),
        // An old holding sold: no entry known.
        dhan_line("x4", "o4", at(mon(), 13, 0), "sell", 5, 400.0, "cnc", "CCC"),
    ]);
    let d = r.record("dhan-20261214-AAA-1");
    assert_eq!((d.source.as_str(), d.qty, d.status.as_str(), d.product_path.as_str()), ("dhan", 50.0, "closed", "MIS"));
    // 30 × 3.2 + 20 × 4.2 = 180.
    assert_eq!(d.pnl_gross, Some(180.0));
    assert_eq!(d.linked.as_deref(), Some("paper-20261214-AAA-1"));
    assert_eq!(r.record("paper-20261214-AAA-1").linked.as_deref(), Some("dhan-20261214-AAA-1"));
    // The paper stop gives it a risk: (101.8 − 99) × 50 = 140, R = 180 / 140.
    assert_eq!((d.template.as_str(), d.initial_stop, d.risk_rs, d.r_multiple), ("PDH breakout", Some(99.0), Some(140.0), Some(1.29)));
    assert!(d.auto_tags.contains(&"linked".to_string()));
    let o = r.record("dhan-20261214-CCC-1");
    assert_eq!((o.pnl_gross, o.entry_price, o.status.as_str()), (None, None, "closed"));
    // A trade with no P&L counts nowhere in the stats.
    let book = r.j.fresh();
    let dh: Vec<&TradeRecord> = book.records.iter().filter(|x| x.source == "dhan").collect();
    assert_eq!(stats::stats(&dh, &[])["summary"]["trades"], 1);
}

#[test]
fn a_dhan_intraday_buy_carried_to_mtf_and_sold_days_later() {
    let r = rig("dhan-carry", None);
    let wed = mon().add_days(2);
    r.dhan(mon(), &[dhan_line("y1", "o1", at(mon(), 10, 0), "buy", 10, 500.0, "intraday", "DDD")]);
    r.dhan(wed, &[dhan_line("y2", "o2", at(wed, 11, 0), "sell", 10, 520.0, "mtf", "DDD")]);
    let d = r.record("dhan-20261214-DDD-1");
    assert_eq!((d.product_path.as_str(), d.carried, d.pnl_gross, d.exit_day.as_deref()), ("MIS→MTF", true, Some(200.0), Some("2026-12-16")));
    assert!(d.r_multiple.is_none(), "no stop known");
}

// ---------------------------------------------------------------- stats by hand

fn closed(id: &str, day: &str, h: u32, net: f64, r: Option<f64>) -> TradeRecord {
    let d: IstDate = day.parse().unwrap();
    TradeRecord {
        id: id.into(),
        source: "paper".into(),
        symbol: "AAA".into(),
        template: "PDH breakout".into(),
        product: "mis".into(),
        product_path: "MIS".into(),
        status: "closed".into(),
        entry_time: at(d, h, 0),
        entry_day: day.into(),
        exit_time: Some(at(d, h, 30)),
        exit_day: Some(day.into()),
        holding_ms: Some(30 * 60_000),
        pnl_gross: Some(net + 10.0),
        pnl_net: Some(net),
        r_multiple: r,
        mae_r: r.map(|_| 0.5),
        mfe_r: r.map(|_| 1.5),
        ..TradeRecord::default()
    }
}

#[test]
fn stats_by_hand() {
    // Net: +300 (2R), −100 (−1R), +150 (1R), −200 (−2R), 0 (0R, a scratch).
    let mut rs = vec![
        closed("a", "2026-12-14", 9, 300.0, Some(2.0)),
        closed("b", "2026-12-14", 10, -100.0, Some(-1.0)),
        closed("c", "2026-12-15", 11, 150.0, Some(1.0)),
        closed("d", "2026-12-16", 12, -200.0, Some(-2.0)),
        closed("e", "2026-12-21", 13, 0.0, Some(0.0)),
    ];
    rs[0].auto_tags = vec!["partial".into()];
    rs[2].carried = true;
    rs[2].tags = vec!["A+".into()];
    let mut open = closed("f", "2026-12-21", 10, 0.0, None);
    open.status = "open".into();
    rs.push(open);
    let refs: Vec<&TradeRecord> = rs.iter().collect();
    let s = stats::stats(&refs, &[]);
    let m = &s["summary"];
    assert_eq!((m["trades"].clone(), m["open"].clone(), m["wins"].clone(), m["losses"].clone(), m["scratches"].clone()), (json!(5), json!(1), json!(2), json!(2), json!(1)));
    assert_eq!(m["winRate"], 40.0);
    assert_eq!((m["avgWinRs"].clone(), m["avgLossRs"].clone(), m["avgWinR"].clone(), m["avgLossR"].clone()), (json!(225.0), json!(-150.0), json!(1.5), json!(-1.5)));
    // Expectancy: mean R 0/5 = 0; mean ₹ 150/5 = 30. Profit factor 450 / 300.
    assert_eq!((m["expectancyR"].clone(), m["expectancyRs"].clone(), m["profitFactor"].clone()), (json!(0.0), json!(30.0), json!(1.5)));
    assert_eq!((m["netPnl"].clone(), m["grossPnl"].clone(), m["totalR"].clone()), (json!(150.0), json!(200.0), json!(0.0)));
    // Curve ₹: 300, 200, 350, 150, 150 → deepest fall 350 → 150 = 200. R: 2, 1, 2, 0, 0 → 2.
    assert_eq!((m["maxDrawdownRs"].clone(), m["maxDrawdownR"].clone()), (json!(200.0), json!(2.0)));
    assert_eq!((m["best"]["id"].clone(), m["worst"]["id"].clone()), (json!("a"), json!("d")));
    assert_eq!((m["avgHoldingMs"].clone(), m["avgMaeR"].clone(), m["avgMfeR"].clone()), (json!(1_800_000), json!(0.5), json!(1.5)));
    assert_eq!((m["partialPct"].clone(), m["carriedPct"].clone()), (json!(20.0), json!(20.0)));
    assert_eq!((m["carried"]["trades"].clone(), m["carried"]["netPnl"].clone()), (json!(1), json!(150.0)));
    let eq = s["equity"].as_array().unwrap();
    assert_eq!(eq.iter().map(|p| p["cumNet"].as_f64().unwrap()).collect::<Vec<_>>(), [300.0, 200.0, 350.0, 150.0, 150.0]);
    assert_eq!(eq.iter().map(|p| p["cumR"].as_f64().unwrap()).collect::<Vec<_>>(), [2.0, 1.0, 2.0, 0.0, 0.0]);
    // Days newest first; weeks: W51 (a–d) and W52 (e).
    assert_eq!(s["daily"][0]["key"], "2026-12-21");
    assert_eq!((s["daily"][3]["key"].clone(), s["daily"][3]["trades"].clone(), s["daily"][3]["netPnl"].clone()), (json!("2026-12-14"), json!(2), json!(200.0)));
    assert_eq!((s["weekly"][1]["key"].clone(), s["weekly"][1]["trades"].clone(), s["weekly"][1]["netPnl"].clone(), s["weekly"][1]["winRate"].clone()), (json!("2026-W51"), json!(4), json!(150.0), json!(50.0)));
    // Buckets in order of the day: 09:15 (a at 09:00 is before the session: Other).
    let buckets: Vec<&str> = s["byTimeBucket"].as_array().unwrap().iter().map(|g| g["key"].as_str().unwrap()).collect();
    assert_eq!(buckets, ["10:00–11:00", "11:00–12:00", "12:00–14:00", "Other"]);
    let wd: Vec<&str> = s["byWeekday"].as_array().unwrap().iter().map(|g| g["key"].as_str().unwrap()).collect();
    assert_eq!(wd, ["Mon", "Tue", "Wed"]);
    assert_eq!(s["byWeekday"][0]["trades"], 3, "two Mondays' trades");
    let tags: Vec<&str> = s["byTag"].as_array().unwrap().iter().map(|g| g["key"].as_str().unwrap()).collect();
    assert_eq!(tags, ["A+", "partial"]);
    assert_eq!(s["byTemplate"][0]["profitFactor"], 1.5);
}

#[test]
fn an_empty_range_has_plain_zeros() {
    let s = stats::stats(&[], &[]);
    assert_eq!((s["summary"]["trades"].clone(), s["summary"]["winRate"].clone(), s["summary"]["profitFactor"].clone(), s["summary"]["netPnl"].clone()), (json!(0), Value::Null, Value::Null, json!(0.0)));
    assert!(s["equity"].as_array().unwrap().is_empty());
}

#[test]
fn filters() {
    let mut a = closed("a", "2026-12-14", 10, 100.0, Some(1.0));
    a.tags = vec!["FOMO".into()];
    let mut b = closed("b", "2026-12-16", 10, 100.0, Some(1.0));
    b.source = "dhan".into();
    b.template = "Manual".into();
    b.product = "mis-mtf".into();
    b.symbol = "BBB".into();
    let take = |q: &[(&str, &str)]| -> Vec<String> {
        let q = q.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let f = Filter::of_query(&q).unwrap();
        [&a, &b].into_iter().filter(|r| f.takes(r)).map(|r| r.id.clone()).collect()
    };
    assert_eq!(take(&[]), ["a", "b"]);
    assert_eq!(take(&[("from", "2026-12-15")]), ["b"]);
    assert_eq!(take(&[("to", "2026-12-14")]), ["a"]);
    assert_eq!(take(&[("source", "both")]), ["a", "b"]);
    assert_eq!(take(&[("source", "dhan")]), ["b"]);
    assert_eq!(take(&[("template", "manual")]), ["b"]);
    assert_eq!(take(&[("tag", "fomo")]), ["a"]);
    assert_eq!(take(&[("product", "mis-mtf")]), ["b"]);
    assert_eq!(take(&[("symbol", "bbb")]), ["b"]);
    assert_eq!(take(&[("status", "open")]), Vec::<String>::new());
    let bad: std::collections::HashMap<String, String> = [("from".to_string(), "yesterday".to_string())].into();
    assert!(Filter::of_query(&bad).is_err());
}

// ---------------------------------------------------------------- edits, pictures

#[test]
fn edits_persist_across_rebuilds_and_restarts() {
    let r = rig("edits", None);
    r.paper(mon(), &full_day(mon(), "20261214-AAA-1"));
    let id = "paper-20261214-AAA-1";
    let got = r.j.edit(id, EditBody { tags: Some(vec![" A+ setup ".into(), "a+ setup".into(), "fomo".into()]), notes: Some("Chased it.\n".into()), rating: Some(Some(4)) }).unwrap();
    assert_eq!((got.tags.clone(), got.notes.as_str(), got.rating), (vec!["A+ setup".to_string(), "fomo".to_string()], "Chased it.", Some(4)));
    // New lines (a rebuild) keep them.
    r.paper(mon(), &stopped(mon(), "20261214-BBB-1", B, "manual", 1, 13));
    assert_eq!(r.records().len(), 2);
    assert_eq!(r.record(id).tags, ["A+ setup", "fomo"]);
    // A fresh service on the same folder (a restart) too.
    let again = AutoJournal::new(&r.dir, None, Arc::new(|| 0));
    assert_eq!(again.fresh().get(id).unwrap().rating, Some(4));
    // A field left out stays; rating 0 clears.
    let got = r.j.edit(id, EditBody { rating: Some(Some(0)), ..EditBody::default() }).unwrap();
    assert_eq!((got.rating, got.tags.len()), (None, 2));
    // Refused: unknown trade, a 6, too many tags, too long a tag.
    assert_eq!(r.j.edit("nope", EditBody::default()).unwrap_err().0, 404);
    assert_eq!(r.j.edit(id, EditBody { rating: Some(Some(6)), ..EditBody::default() }).unwrap_err().0, 400);
    assert_eq!(r.j.edit(id, EditBody { tags: Some((0..21).map(|i| format!("t{i}")).collect()), ..EditBody::default() }).unwrap_err().0, 400);
    assert_eq!(r.j.edit(id, EditBody { tags: Some(vec!["x".repeat(33)]), ..EditBody::default() }).unwrap_err().0, 400);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(r.dir.join("journal/edits.json")).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(r.dir.join("journal")).unwrap().permissions().mode() & 0o777, 0o700);
    }
}

#[test]
fn a_trade_s_bars_are_kept_once_its_day_is_over() {
    let src = Arc::new(FakeBars::default());
    let bar = |h: u32, m: u32, c: f64| Candle { open_time: at(mon(), h, m), open: c, high: c + 1.0, low: c - 1.0, close: c, volume: 100.0, ..Candle::default() };
    *src.0.lock().unwrap() = vec![bar(9, 10, 1.0), bar(9, 15, 100.0), bar(10, 5, 101.0), bar(15, 25, 106.0), bar(15, 35, 2.0)];
    let r = rig("bars", Some(src.clone()));
    r.paper(mon(), &full_day(mon(), "20261214-AAA-1"));
    let rec = r.record("paper-20261214-AAA-1");
    // During the day: read, not kept.
    r.now.store(at(mon(), 13, 0), Ordering::SeqCst);
    assert_eq!(r.j.bars(&rec).len(), 3, "09:15 to 15:30 only");
    assert_eq!(src.1.lock().unwrap().last().map(String::as_str), Some("AAA_NS"), "the store's symbol");
    assert!(!r.dir.join("journal/bars/paper-20261214-AAA-1.json").exists());
    // After the close: kept, and read back from the file even when the store has changed.
    r.now.store(at(mon(), 16, 0), Ordering::SeqCst);
    assert_eq!(r.j.bars(&rec).len(), 3);
    assert!(r.dir.join("journal/bars/paper-20261214-AAA-1.json").exists());
    src.0.lock().unwrap().clear();
    let kept = r.j.bars(&rec);
    assert_eq!((kept.len(), kept[0].open_time, kept[0].close), (3, at(mon(), 9, 15), 100.0));
    // The background round: a trade the store has nothing for is tried once, not every round.
    r.paper(mon(), &stopped(mon(), "20261214-BBB-1", B, "manual", 1, 13));
    let book = r.j.fresh();
    let asked = src.1.lock().unwrap().len();
    assert_eq!(r.j.keep_bars(&book), 0);
    assert_eq!(src.1.lock().unwrap().len(), asked + 1, "BBB asked once; AAA's picture is kept");
    assert_eq!(r.j.keep_bars(&book), 0);
    assert_eq!(src.1.lock().unwrap().len(), asked + 1, "not again");
}

// ---------------------------------------------------------------- the HTTP API

#[tokio::test]
async fn the_api_is_the_owner_s_alone_and_exports_csv() {
    use axum::http::HeaderMap;
    use tradoor_brokers::BoxFuture;

    use super::api::{router, JournalApi};
    use crate::brokers::Caller;
    use crate::trade::api::Auth;

    let r = rig("http", None);
    r.paper(mon(), &full_day(mon(), "20261214-AAA-1"));
    r.paper(mon(), &stopped(mon(), "20261214-BBB-1", B, "manual", 1, 13));
    let auth: Auth = Arc::new(|h: HeaderMap| -> BoxFuture<'static, (Caller, Option<String>)> {
        let who = h.get("x-who").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        Box::pin(async move {
            match who.as_str() {
                "owner" => (Caller::Owner, Some("owner-account-0000".to_string())),
                "other" => (Caller::Account, Some("other-account-0000".to_string())),
                _ => (Caller::Anonymous, None),
            }
        })
    });
    let app: axum::Router = axum::Router::new().nest("/api", router(JournalApi { journal: r.j.clone(), auth }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = reqwest::Client::new();
    let url = |p: &str| format!("http://{addr}/api/journal{p}");
    for p in ["/trades", "/trades/paper-20261214-AAA-1", "/fills?market=index:AAA_NS", "/stats", "/export.csv"] {
        assert_eq!(http.get(url(p)).send().await.unwrap().status(), reqwest::StatusCode::UNAUTHORIZED, "{p}");
        assert_eq!(http.get(url(p)).header("x-who", "other").send().await.unwrap().status(), reqwest::StatusCode::FORBIDDEN, "{p}");
        assert_eq!(http.get(url(p)).header("x-who", "owner").send().await.unwrap().status(), reqwest::StatusCode::OK, "{p}");
    }
    let patch = |who: &'static str, body: Value| http.patch(url("/trades/paper-20261214-AAA-1")).header("x-who", who).header("content-type", "application/json").body(body.to_string()).send();
    assert_eq!(patch("other", json!({"notes": "x"})).await.unwrap().status(), reqwest::StatusCode::FORBIDDEN);
    assert!(!r.dir.join("journal/edits.json").exists(), "nothing written for another account");
    // The list: newest first, paged, without the heavy parts.
    let v: Value = http.get(url("/trades?limit=1")).header("x-who", "owner").send().await.unwrap().text().await.unwrap().parse().unwrap();
    assert_eq!((v["total"].clone(), v["trades"].as_array().unwrap().len(), v["trades"][0]["id"].clone()), (json!(2), 1, json!("paper-20261214-BBB-1")));
    assert!(v["trades"][0].get("timeline").is_none() && v["trades"][0]["partialCount"] == 0);
    assert!(v["options"]["templates"].as_array().unwrap().contains(&json!("Manual")));
    let v: Value = http.get(url("/trades?limit=1&page=2&template=PDH%20breakout")).header("x-who", "owner").send().await.unwrap().text().await.unwrap().parse().unwrap();
    assert_eq!((v["total"].clone(), v["trades"].as_array().unwrap().len()), (json!(1), 0));
    // Each execution on one stock, the same on BSE's chart; no other stock's.
    let ask = |m: &str| http.get(url(&format!("/fills?market={m}"))).header("x-who", "owner").send();
    let res = ask("index:AAA_NS").await.unwrap();
    assert_eq!(res.headers()["cache-control"], "private, no-store");
    let v: Value = res.text().await.unwrap().parse().unwrap();
    let rec = r.record("paper-20261214-AAA-1");
    let got = v["fills"].as_array().unwrap();
    assert_eq!(got.len(), rec.fills.len());
    assert_eq!((got[0]["time"].as_i64(), got[0]["side"].as_str(), got[0]["price"].as_f64(), got[0]["source"].as_str()), (Some(rec.fills[0].ts), Some("buy"), Some(rec.fills[0].price), Some("paper")));
    assert!(got.iter().any(|f| f["side"] == "sell") && got.iter().all(|f| f["market"] == rec.market.as_str()));
    let bse: Value = ask("index:aaa_BO").await.unwrap().text().await.unwrap().parse().unwrap();
    assert_eq!(bse, v);
    let none: Value = ask("index:AA_NS").await.unwrap().text().await.unwrap().parse().unwrap();
    assert_eq!(none["fills"], json!([]));
    assert_eq!(ask("").await.unwrap().status(), reqwest::StatusCode::BAD_REQUEST);
    // The detail has the timeline and the bars.
    let v: Value = http.get(url("/trades/paper-20261214-AAA-1")).header("x-who", "owner").send().await.unwrap().text().await.unwrap().parse().unwrap();
    assert!(v["timeline"].as_array().unwrap().len() > 5 && v["bars"].is_array());
    assert_eq!(http.get(url("/trades/nope")).header("x-who", "owner").send().await.unwrap().status(), reqwest::StatusCode::NOT_FOUND);
    // An edit, and bad ones.
    let res = patch("owner", json!({"tags": ["breakout"], "rating": 5})).await.unwrap();
    assert_eq!(res.status(), reqwest::StatusCode::OK);
    let v: Value = res.text().await.unwrap().parse().unwrap();
    assert_eq!((v["tags"].clone(), v["rating"].clone()), (json!(["breakout"]), json!(5)));
    assert_eq!(patch("owner", json!({"rating": 9})).await.unwrap().status(), reqwest::StatusCode::BAD_REQUEST);
    assert_eq!(patch("owner", json!({"colour": "red"})).await.unwrap().status(), reqwest::StatusCode::BAD_REQUEST);
    // The stats, filtered by the new tag.
    let v: Value = http.get(url("/stats?tag=breakout&from=2026-12-14&to=2026-12-14")).header("x-who", "owner").send().await.unwrap().text().await.unwrap().parse().unwrap();
    assert_eq!((v["summary"]["trades"].clone(), v["range"]["from"].clone()), (json!(1), json!("2026-12-14")));
    assert!(v["chargesModel"]["sttDeliveryPct"].is_number());
    assert_eq!(http.get(url("/stats?from=soon")).header("x-who", "owner").send().await.unwrap().status(), reqwest::StatusCode::BAD_REQUEST);
    // CSV: a header and a row per trade, as an attachment.
    let res = http.get(url("/export.csv?from=2026-12-14&to=2026-12-14")).header("x-who", "owner").send().await.unwrap();
    assert!(res.headers()["content-type"].to_str().unwrap().starts_with("text/csv"));
    assert_eq!(res.headers()["content-disposition"], "attachment; filename=\"stonky-journal-2026-12-14-2026-12-14.csv\"");
    let text = res.text().await.unwrap();
    let rows: Vec<&str> = text.lines().collect();
    assert_eq!(rows.len(), 3);
    assert!(rows[0].starts_with("id,source,entry_day,"));
    let header: Vec<&str> = rows[0].split(',').collect();
    let row: Vec<&str> = rows.iter().find(|l| l.starts_with("paper-20261214-AAA-1")).unwrap().split(',').collect();
    let col = |name: &str| row[header.iter().position(|h| *h == name).unwrap()];
    assert_eq!((col("template"), col("tags"), col("rating"), col("r"), col("entry_time_ist")), ("PDH breakout", "breakout;partial", "5", "1.63", "2026-12-14 10:06"));
}
