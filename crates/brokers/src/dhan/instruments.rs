//! Dhan's instrument list (CSV) to `Instrument`s, mapped to the terminal's markets.
//!
//! Either scrip master reads: the compact one (`SEM_*` columns) or the detailed
//! one (`EXCH_ID,…`, the default URL, which adds the ISIN). Columns are found by
//! name, never by place. docs/brokers/dhan-api.md §2.
//!
//! Kept:
//! - NSE and BSE equities: instrument `EQUITY`, exchange type `ES` (shares) or
//!   `ETF`. Without the type filter a ticker is not unique (`MOTHERSON` is a
//!   share and an NCD); where two rows still share a ticker the share wins.
//!   Markets are `index:{TICKER}_NS` / `_BO`, the ticker with anything not a
//!   letter or digit as `_` (`M&M` → `M_M_NS`), as bhavcopy.rs names them.
//! - NSE indices, as `index:{NAME}_NSEI`, the name as NSE's index file spells
//!   it (`NIFTY_50_NSEI`). Dhan's trading symbols differ (`NIFTY`,
//!   `BANKNIFTY`), so the name is its display name, with [`NSE_INDICES`]
//!   pinning the ones the terminal shows.
//! - BSE's SENSEX and BANKEX ([`BSE_INDICES`]), as `index:SENSEX` (the market
//!   the daily Sensex already had) and `index:BANKEX`. Other BSE indices are
//!   left out.
//! - Index futures, as continuous front-month markets ([`INDEX_FUTURES`]):
//!   `index:NIFTY_FUT_NSEI`, `index:BANKNIFTY_FUT_NSEI` (NSE_FNO),
//!   `index:SENSEX_FUT_BSEI`, `index:BANKEX_FUT_BSEI` (BSE_FNO). Every listed
//!   `FUTIDX` contract of those underlyings is kept apart ([`FutureContract`],
//!   [`Parsed::futures`]); which one a market stands for is asked with the
//!   time ([`front`]): the nearest unexpired, rolled to the next **at 15:30
//!   IST on the expiry date** (the close of the last session it trades). NSE's
//!   and BSE's index futures are monthly only (NIFTY, BANKNIFTY: the month's
//!   last Tuesday; SENSEX, BANKEX: its last Thursday, as the list gives them);
//!   weeklies are options only, so the nearest `FUTIDX` is the month's. The
//!   date is the list's own, so a holiday-shifted expiry rolls on its day.
//!
//! Tick sizes are in paise for tradables and rupees for indices; `Instrument`
//! carries rupees.
//!
//! The detailed file also gives each equity's price band for the day it is
//! published on (`SM_UPPER_LIMIT`, `SM_LOWER_LIMIT`, in rupees: the previous
//! close ± the band, rounded inward to the tick) and its freeze quantity
//! (`SM_FREEZE_QTY`, `-1` on BSE): kept as `Instrument::limits`. NSE can
//! revise a band during the session; the file does not follow that.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tradoor_core::time::{DAY, MINUTE, civil_from_days};

use crate::error::{BrokerError, Result};
use crate::types::{Instrument, InstrumentId, PriceLimits, Segment};

/// NSE indices the terminal shows: Dhan's trading symbol, its security id as
/// of 2026-12-14 (checked against the list at load), and the market's symbol.
pub const NSE_INDICES: [(&str, u32, &str); 12] = [
    ("NIFTY", 13, "NIFTY_50_NSEI"),
    ("BANKNIFTY", 25, "NIFTY_BANK_NSEI"),
    ("NIFTY SMALLCAP 100", 5, "NIFTY_SMALLCAP_100_NSEI"),
    ("INDIA VIX", 21, "INDIA_VIX_NSEI"),
    ("NIFTY MID100 FREE", 37, "NIFTY_MIDCAP_100_NSEI"),
    ("NIFTYIT", 29, "NIFTY_IT_NSEI"),
    ("FINNIFTY", 27, "NIFTY_FINANCIAL_SERVICES_NSEI"),
    ("MIDCPNIFTY", 442, "NIFTY_MIDCAP_SELECT_NSEI"),
    ("NIFTYNXT50", 38, "NIFTY_NEXT_50_NSEI"),
    ("NIFTYMCAP50", 20, "NIFTY_MIDCAP_50_NSEI"),
    ("NIFTY CONSR DURBL", 466, "NIFTY_CONSUMER_DURABLES_NSEI"),
    ("NIFTY TOTAL MKT", 443, "NIFTY_TOTAL_MARKET_NSEI"),
];

/// BSE indices the terminal shows: Dhan's trading symbol, its security id as
/// of 2026-12-15 (checked at load), and the market's symbol. SENSEX keeps the
/// name its daily (Yahoo) series has had.
pub const BSE_INDICES: [(&str, u32, &str); 2] = [("SENSEX", 51, "SENSEX"), ("BANKEX", 69, "BANKEX")];

/// Index futures made continuous front-month markets: exchange, underlying
/// (Dhan's `UNDERLYING_SYMBOL`, the trading symbol's part before its first
/// `-`), the market's symbol, and its name.
pub const INDEX_FUTURES: [(&str, &str, &str, &str); 4] = [
    ("NSE", "NIFTY", "NIFTY_FUT_NSEI", "NIFTY Futures (current month)"),
    ("NSE", "BANKNIFTY", "BANKNIFTY_FUT_NSEI", "BANK NIFTY Futures (current month)"),
    ("BSE", "SENSEX", "SENSEX_FUT_BSEI", "SENSEX Futures (current month)"),
    ("BSE", "BANKEX", "BANKEX_FUT_BSEI", "BANKEX Futures (current month)"),
];

/// A futures contract rolls to the next at this IST minute of its expiry date (15:30, the close).
pub const ROLL_MINUTE: i64 = 15 * 60 + 30;

/// The API's segment names, as `InstrumentId`s start.
pub const NSE_EQ: &str = "NSE_EQ";
pub const NSE_FNO: &str = "NSE_FNO";
pub const BSE_FNO: &str = "BSE_FNO";
pub const BSE_EQ: &str = "BSE_EQ";
pub const IDX_I: &str = "IDX_I";

/// `"NSE_EQ:2885"`.
pub fn instrument_id(segment: &str, security_id: &str) -> InstrumentId {
    InstrumentId(format!("{segment}:{security_id}"))
}

/// An id's segment name and security id.
pub fn split_id(id: &InstrumentId) -> Option<(&str, &str)> {
    let (seg, sec) = id.as_str().split_once(':')?;
    (!seg.is_empty() && !sec.is_empty() && sec.bytes().all(|b| b.is_ascii_digit())).then_some((seg, sec))
}

/// A ticker or index name as a symbol here: upper case, anything not a letter
/// or digit as `_`, then the exchange's suffix (bhavcopy.rs's `symbol_of`).
pub fn symbol_of(name: &str, suffix: &str) -> Option<String> {
    let s: String = name.trim().to_ascii_uppercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    (!s.is_empty()).then(|| format!("{s}{suffix}"))
}

/// The columns read, by their name in either file.
struct Cols {
    exch: usize,
    segment: usize,
    id: usize,
    instrument: usize,
    symbol: usize,
    display: usize,
    lot: usize,
    tick: usize,
    kind: usize,
    isin: Option<usize>,
    /// `2026-12-29 14:30:00` (compact) or `2026-12-29` (detailed): derivatives'.
    expiry: Option<usize>,
    /// The detailed file's only.
    upper: Option<usize>,
    lower: Option<usize>,
    freeze: Option<usize>,
}

impl Cols {
    fn of(header: &str) -> Result<Self> {
        let cells = fields(header.trim_end_matches(['\r', '\n']));
        let names: Vec<&str> = cells.iter().map(|c| c.trim()).collect();
        let find = |either: &[&str]| names.iter().position(|n| either.contains(n));
        let need = |either: &[&str]| find(either).ok_or_else(|| BrokerError::Decode(format!("instrument list: no {} column", either[0])));
        Ok(Self {
            exch: need(&["SEM_EXM_EXCH_ID", "EXCH_ID"])?,
            segment: need(&["SEM_SEGMENT", "SEGMENT"])?,
            id: need(&["SEM_SMST_SECURITY_ID", "SECURITY_ID"])?,
            instrument: need(&["SEM_INSTRUMENT_NAME", "INSTRUMENT"])?,
            // The detailed file keeps the ticker in UNDERLYING_SYMBOL (SYMBOL_NAME is the company).
            symbol: need(&["SEM_TRADING_SYMBOL", "UNDERLYING_SYMBOL"])?,
            display: need(&["SEM_CUSTOM_SYMBOL", "DISPLAY_NAME"])?,
            lot: need(&["SEM_LOT_UNITS", "LOT_SIZE"])?,
            tick: need(&["SEM_TICK_SIZE", "TICK_SIZE"])?,
            kind: need(&["SEM_EXCH_INSTRUMENT_TYPE", "INSTRUMENT_TYPE"])?,
            isin: find(&["ISIN"]),
            expiry: find(&["SEM_EXPIRY_DATE", "SM_EXPIRY_DATE"]),
            upper: find(&["SM_UPPER_LIMIT"]),
            lower: find(&["SM_LOWER_LIMIT"]),
            freeze: find(&["SM_FREEZE_QTY"]),
        })
    }
}

/// A CSV line's fields: a field in double quotes may hold commas, and `""`
/// inside it is one quote. A line with no quote is split as it is, borrowed.
pub fn fields(line: &str) -> Vec<std::borrow::Cow<'_, str>> {
    use std::borrow::Cow;
    if !line.contains('"') {
        return line.split(',').map(Cow::Borrowed).collect();
    }
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(Cow::Owned(std::mem::take(&mut cur))),
            c => cur.push(c),
        }
    }
    out.push(Cow::Owned(cur));
    out
}

/// A row's price limits: both in rupees, upper above lower above nothing;
/// the freeze quantity where it is a positive count.
fn limits_of(upper: Option<f64>, lower: Option<f64>, freeze: Option<f64>) -> Option<PriceLimits> {
    let (upper, lower) = (upper?, lower?);
    if !(lower > 0.0 && upper > lower) {
        return None;
    }
    let freeze_qty = freeze.filter(|q| *q >= 1.0 && *q < u64::MAX as f64).map(|q| q.round() as u64);
    Some(PriceLimits { upper, lower, freeze_qty })
}

/// One listed index future: what [`front`] picks a continuous market's
/// contract from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FutureContract {
    /// The continuous market it can stand for: `index:NIFTY_FUT_NSEI`.
    pub market: String,
    /// `NSE_FNO:58875`.
    pub id: InstrumentId,
    /// `NIFTY-Dec2026-FUT`.
    pub ticker: String,
    /// The expiry date, `YYYY-MM-DD`.
    pub expiry: String,
    /// When it stops being the front month: 15:30 IST on the expiry date, epoch ms.
    pub roll_ms: i64,
    pub lot: u32,
    /// In rupees.
    pub tick: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<PriceLimits>,
}

impl FutureContract {
    /// The contract as the continuous market's instrument.
    pub fn instrument(&self) -> Instrument {
        let segment = if self.id.as_str().starts_with(BSE_FNO) { Segment::BseFno } else { Segment::NseFno };
        Instrument { id: self.id.clone(), market: self.market.clone(), segment, ticker: self.ticker.clone(), isin: None, tick: self.tick, lot: self.lot, limits: self.limits }
    }
}

/// The contract `market` stands for at `now_ms`: of its contracts not rolled
/// yet (`roll_ms > now_ms`), the one expiring first.
pub fn front<'a>(futures: &'a [FutureContract], market: &str, now_ms: i64) -> Option<&'a FutureContract> {
    futures.iter().filter(|c| c.market == market && c.roll_ms > now_ms).min_by_key(|c| (c.roll_ms, c.id.as_str()))
}

/// The day number of a `YYYY-MM-DD…` date.
fn day_of(text: &str) -> Option<i64> {
    let d = text.trim().get(..10)?;
    let (y, m, dd) = (d.get(..4)?.parse::<i64>().ok()?, d.get(5..7)?.parse::<u32>().ok()?, d.get(8..10)?.parse::<u32>().ok()?);
    (d.as_bytes()[4] == b'-' && d.as_bytes()[7] == b'-' && (1..=12).contains(&m) && (1..=31).contains(&dd) && y > 1900).then(|| tradoor_core::time::days_from_civil(y, m, dd))
}

/// A continuous future's ticker: `NIFTY-Dec2026-FUT`, as Dhan's compact list spells it.
fn future_ticker(underlying: &str, day: i64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (y, m, _) = civil_from_days(day);
    format!("{underlying}-{}{y}-FUT", MONTHS[(m - 1) as usize])
}

/// A scrip master read: the terminal's instruments, and the index futures
/// its continuous markets are made of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parsed {
    pub instruments: Vec<Instrument>,
    pub futures: Vec<FutureContract>,
}

/// The terminal's instruments in a scrip master, in file order.
pub fn parse(text: &str) -> Result<Vec<Instrument>> {
    parse_all(text).map(|p| p.instruments)
}

/// [`parse`], with the index futures ([`INDEX_FUTURES`]) too, in file order.
pub fn parse_all(text: &str) -> Result<Parsed> {
    let mut lines = text.lines();
    let cols = Cols::of(lines.next().ok_or_else(|| BrokerError::Decode("instrument list is empty".into()))?)?;
    let want = [cols.exch, cols.segment, cols.id, cols.instrument, cols.symbol, cols.display, cols.lot, cols.tick, cols.kind].into_iter().chain(cols.isin).max().unwrap_or(0);

    // (market) -> index in `out`, so a share replaces an ETF or a later row of one ticker.
    let mut by_market: HashMap<String, (usize, bool)> = HashMap::new();
    let mut out: Vec<Instrument> = Vec::new();
    let pinned: HashMap<&str, (u32, &str)> = NSE_INDICES.iter().map(|(sym, id, m)| (*sym, (*id, *m))).collect();
    let bse_pinned: HashMap<&str, (u32, &str)> = BSE_INDICES.iter().map(|(sym, id, m)| (*sym, (*id, *m))).collect();
    let mut futures: Vec<FutureContract> = Vec::new();

    for line in lines {
        let cells = fields(line.trim_end_matches('\r'));
        let f: Vec<&str> = cells.iter().map(AsRef::as_ref).collect();
        if f.len() <= want {
            continue;
        }
        let (exch, seg, id, instr, symbol, kind) = (f[cols.exch], f[cols.segment], f[cols.id].trim(), f[cols.instrument], f[cols.symbol].trim(), f[cols.kind]);
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) || symbol.is_empty() {
            continue;
        }
        let num = |i: usize| f[i].trim().parse::<f64>().ok().filter(|v| v.is_finite());
        let isin = cols.isin.map(|i| f[i].trim()).filter(|s| s.len() == 12).map(str::to_string);
        let opt = |c: Option<usize>| c.filter(|&i| i < f.len()).and_then(num);
        let (segment, api_seg, market, tick, is_share) = match (exch, seg, instr) {
            ("NSE" | "BSE", "E", "EQUITY") if kind == "ES" || kind == "ETF" => {
                let (segment, api_seg, suffix) = if exch == "NSE" { (Segment::NseEq, NSE_EQ, "_NS") } else { (Segment::BseEq, BSE_EQ, "_BO") };
                let Some(sym) = symbol_of(symbol, suffix) else { continue };
                // Paise.
                (segment, api_seg, sym, num(cols.tick).map_or(0.05, |p| p / 100.0), kind == "ES")
            }
            ("NSE", "I", "INDEX") => {
                let sym = match pinned.get(symbol) {
                    Some((expected, m)) => {
                        if id.parse::<u32>().ok() != Some(*expected) {
                            tracing::warn!(symbol, id, expected, "Dhan's security id of an NSE index changed");
                        }
                        m.to_string()
                    }
                    None => match symbol_of(f[cols.display], "_NSEI") {
                        Some(s) => s,
                        None => continue,
                    },
                };
                // Rupees.
                (Segment::Index, IDX_I, sym, num(cols.tick).unwrap_or(0.05), true)
            }
            ("BSE", "I", "INDEX") => {
                let Some((expected, m)) = bse_pinned.get(symbol) else { continue };
                if id.parse::<u32>().ok() != Some(*expected) {
                    tracing::warn!(symbol, id, expected, "Dhan's security id of a BSE index changed");
                }
                (Segment::Index, IDX_I, m.to_string(), num(cols.tick).unwrap_or(0.01), true)
            }
            ("NSE" | "BSE", "D", "FUTIDX") => {
                let underlying = symbol.split('-').next().unwrap_or(symbol).trim();
                let Some((_, _, m, _)) = INDEX_FUTURES.iter().find(|(x, u, _, _)| *x == exch && *u == underlying) else { continue };
                let Some(day) = cols.expiry.filter(|&i| i < f.len()).and_then(|i| day_of(f[i])) else { continue };
                let api_seg = if exch == "NSE" { NSE_FNO } else { BSE_FNO };
                futures.push(FutureContract {
                    market: format!("index:{m}"),
                    id: instrument_id(api_seg, id),
                    ticker: future_ticker(underlying, day),
                    expiry: rest_date(day),
                    roll_ms: day * DAY + ROLL_MINUTE * MINUTE - 330 * MINUTE,
                    lot: num(cols.lot).map_or(1, |l| l.round().clamp(1.0, u32::MAX as f64) as u32),
                    // Paise.
                    tick: num(cols.tick).map_or(0.05, |p| p / 100.0),
                    limits: limits_of(opt(cols.upper), opt(cols.lower), opt(cols.freeze)),
                });
                continue;
            }
            _ => continue,
        };
        let market = format!("index:{market}");
        let lot = num(cols.lot).map_or(1, |l| l.round().clamp(1.0, u32::MAX as f64) as u32);
        let limits = if segment == Segment::Index { None } else { limits_of(opt(cols.upper), opt(cols.lower), opt(cols.freeze)) };
        let inst = Instrument { id: instrument_id(api_seg, id), market: market.clone(), segment, ticker: symbol.to_string(), isin, tick, lot, limits };
        match by_market.get(&market) {
            // A pinned index wins over another index named the same way.
            Some(&(at, was_share)) => {
                let pinned_now = segment == Segment::Index && pinned.contains_key(symbol);
                if (is_share && !was_share) || pinned_now {
                    out[at] = inst;
                    by_market.insert(market, (at, is_share));
                }
            }
            None => {
                by_market.insert(market, (out.len(), is_share));
                out.push(inst);
            }
        }
    }
    Ok(Parsed { instruments: out, futures })
}

/// `YYYY-MM-DD` of a day number.
fn rest_date(day: i64) -> String {
    let (y, m, d) = civil_from_days(day);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The day a list fetched at `now_ms` is the list of, `YYYYMMDD`: the IST date,
/// counted from 08:30 IST, as Dhan publishes the day's file at about 08:20.
pub fn list_day(now_ms: i64) -> String {
    let ist = now_ms + 330 * MINUTE - (8 * 60 + 30) * MINUTE;
    let (y, m, d) = civil_from_days(ist.div_euclid(DAY));
    format!("{y:04}{m:02}{d:02}")
}

/// `instruments.json`: the parsed list and the day it is of.
#[derive(Serialize, Deserialize)]
struct Saved {
    day: String,
    instruments: Vec<Instrument>,
    /// Absent from a list saved before index futures were kept.
    #[serde(default)]
    futures: Vec<FutureContract>,
}

/// Where the lists are kept: `{data}/brokers/dhan`.
#[derive(Clone, Debug)]
pub struct Store {
    dir: PathBuf,
}

/// How many raw lists to keep.
const KEEP_RAW: usize = 7;

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn json(&self) -> PathBuf {
        self.dir.join("instruments.json")
    }

    fn raw_dir(&self) -> PathBuf {
        self.dir.join("instruments")
    }

    /// The raw list of `day`: `instruments/{day}.csv.gz`.
    pub fn raw_path(&self, day: &str) -> PathBuf {
        self.raw_dir().join(format!("{day}.csv.gz"))
    }

    /// The last parsed list saved, and its day.
    pub fn load(&self) -> Option<(String, Vec<Instrument>)> {
        self.load_parsed().map(|(day, p)| (day, p.instruments))
    }

    /// The last list saved, futures and all, and its day.
    pub fn load_parsed(&self) -> Option<(String, Parsed)> {
        let bytes = std::fs::read(self.json()).ok()?;
        match serde_json::from_slice::<Saved>(&bytes) {
            Ok(s) => Some((s.day, Parsed { instruments: s.instruments, futures: s.futures })),
            Err(e) => {
                tracing::warn!(error = %e, "instruments.json unreadable; ignored");
                None
            }
        }
    }

    /// The parsed list of `day`, when that is the one saved.
    pub fn load_day(&self, day: &str) -> Option<Vec<Instrument>> {
        self.load().filter(|(d, _)| d == day).map(|(_, list)| list)
    }

    /// Reads the raw list of `day` back, parsed.
    pub fn parse_raw(&self, day: &str) -> Result<Vec<Instrument>> {
        self.parse_raw_all(day).map(|p| p.instruments)
    }

    /// [`Store::parse_raw`], futures and all.
    pub fn parse_raw_all(&self, day: &str) -> Result<Parsed> {
        let mut text = String::new();
        let f = std::fs::File::open(self.raw_path(day)).map_err(|e| BrokerError::Config(format!("instrument list: {e}")))?;
        flate2::read::GzDecoder::new(f).read_to_string(&mut text).map_err(|e| BrokerError::Decode(format!("instrument list: {e}")))?;
        parse_all(&text)
    }

    /// Saves the day's raw list (gzipped) and its parse, and drops raw lists
    /// past the last [`KEEP_RAW`].
    pub fn save(&self, day: &str, raw: &[u8], instruments: &[Instrument]) -> Result<()> {
        self.save_parsed(day, raw, &Parsed { instruments: instruments.to_vec(), futures: Vec::new() })
    }

    /// [`Store::save`], the index futures kept too.
    pub fn save_parsed(&self, day: &str, raw: &[u8], parsed: &Parsed) -> Result<()> {
        let io = |e: std::io::Error| BrokerError::Config(format!("saving the instrument list: {e}"));
        std::fs::create_dir_all(self.raw_dir()).map_err(io)?;
        let raw_path = self.raw_path(day);
        let tmp = raw_path.with_extension("gz.tmp");
        {
            let mut gz = flate2::write::GzEncoder::new(std::fs::File::create(&tmp).map_err(io)?, flate2::Compression::default());
            gz.write_all(raw).map_err(io)?;
            gz.finish().map_err(io)?.sync_all().map_err(io)?;
        }
        std::fs::rename(&tmp, &raw_path).map_err(io)?;

        let body = serde_json::to_vec(&Saved { day: day.to_string(), instruments: parsed.instruments.clone(), futures: parsed.futures.clone() }).map_err(|e| BrokerError::Config(e.to_string()))?;
        let tmp = self.json().with_extension("json.tmp");
        std::fs::write(&tmp, body).map_err(io)?;
        std::fs::rename(&tmp, self.json()).map_err(io)?;

        let mut raws: Vec<PathBuf> = std::fs::read_dir(self.raw_dir()).map_err(io)?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.to_string_lossy().ends_with(".csv.gz")).collect();
        raws.sort();
        let drop = raws.len().saturating_sub(KEEP_RAW);
        for old in &raws[..drop] {
            let _ = std::fs::remove_file(old);
        }
        Ok(())
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    const COMPACT: &str = include_str!("../../tests/fixtures/dhan/scrip-master-compact.csv");
    const DETAILED: &str = include_str!("../../tests/fixtures/dhan/scrip-master-detailed.csv");

    fn by_market(list: &[Instrument]) -> HashMap<&str, &Instrument> {
        list.iter().map(|i| (i.market.as_str(), i)).collect()
    }

    #[test]
    fn quoted_fields_keep_their_commas() {
        assert_eq!(fields("a,b,,c"), ["a", "b", "", "c"]);
        assert_eq!(fields(r#"1,"FOO, BAR LTD","say ""hi""",x"#), ["1", "FOO, BAR LTD", r#"say "hi""#, "x"]);
        assert_eq!(fields(r#""""#), [""]);
    }

    /// The auditor's: a company name with a comma in it once shifted every
    /// later column, and the stock was dropped.
    #[test]
    fn a_quoted_comma_in_a_name_keeps_the_stock() {
        let head = "EXCH_ID,SEGMENT,SECURITY_ID,ISIN,INSTRUMENT,UNDERLYING_SECURITY_ID,UNDERLYING_SYMBOL,SYMBOL_NAME,DISPLAY_NAME,INSTRUMENT_TYPE,SERIES,LOT_SIZE,SM_EXPIRY_DATE,STRIKE_PRICE,OPTION_TYPE,TICK_SIZE";
        let ok = "NSE,E,2885,INE002A01018,EQUITY,,RELIANCE,RELIANCE INDUSTRIES LTD,Reliance Industries,ES,EQ,1.0,,,,10.0000";
        let comma = "NSE,E,9999,INE999A01018,EQUITY,,FOOCO,\"FOO, BAR LTD\",Foo Bar,ES,EQ,1.0,,,,5.0000";
        let list = parse(&format!("{head}\n{ok}\n{comma}\n")).unwrap();
        let m = by_market(&list);
        let foo = m.get("index:FOOCO_NS").expect("kept");
        assert_eq!((foo.id.0.as_str(), foo.tick, foo.isin.as_deref()), ("NSE_EQ:9999", 0.05, Some("INE999A01018")));
        assert!(m.contains_key("index:RELIANCE_NS"));
    }

    #[test]
    fn symbols_match_the_bhavcopy() {
        assert_eq!(symbol_of("M&M", "_NS").as_deref(), Some("M_M_NS"));
        assert_eq!(symbol_of("BAJAJ-AUTO", "_NS").as_deref(), Some("BAJAJ_AUTO_NS"));
        assert_eq!(symbol_of("Nifty Bank", "_NSEI").as_deref(), Some("NIFTY_BANK_NSEI"));
        assert_eq!(symbol_of(" ", "_NS"), None);
    }

    #[test]
    fn ids_split() {
        let id = instrument_id(NSE_EQ, "2885");
        assert_eq!(id.as_str(), "NSE_EQ:2885");
        assert_eq!(split_id(&id), Some(("NSE_EQ", "2885")));
        assert_eq!(split_id(&InstrumentId::new("NSE_EQ:")), None);
        assert_eq!(split_id(&InstrumentId::new("2885")), None);
        assert_eq!(split_id(&InstrumentId::new("NSE_EQ:12a")), None);
    }

    #[test]
    fn the_compact_list_maps_stocks_and_indices() {
        let list = parse(COMPACT).unwrap();
        let m = by_market(&list);
        let rel = m["index:RELIANCE_NS"];
        assert_eq!((rel.id.as_str(), rel.segment, rel.ticker.as_str(), rel.tick, rel.lot), ("NSE_EQ:2885", Segment::NseEq, "RELIANCE", 0.1, 1));
        assert_eq!(rel.isin, None, "the compact list has no ISIN");
        assert_eq!(m["index:M_M_NS"].id.as_str(), "NSE_EQ:2031");
        assert_eq!(m["index:BAJAJ_AUTO_NS"].id.as_str(), "NSE_EQ:16669");
        assert_eq!(m["index:BAJAJ_AUTO_NS"].tick, 1.0);
        assert_eq!(m["index:RELIANCE_BO"].id.as_str(), "BSE_EQ:500325");
        assert_eq!(m["index:RELIANCE_BO"].segment, Segment::BseEq);
        assert_eq!(m["index:RELIANCE_BO"].tick, 0.05);
        assert_eq!(m["index:M_M_BO"].id.as_str(), "BSE_EQ:500520");
        // A share wins over the NCD and the warrant that share its ticker.
        assert_eq!(m["index:MOTHERSON_NS"].id.as_str(), "NSE_EQ:4204");
        assert_eq!(m["index:ELECTCAST_NS"].id.as_str(), "NSE_EQ:928");
        assert!(list.iter().all(|i| i.id.as_str() != "NSE_EQ:25510" && i.id.as_str() != "NSE_EQ:18116"));
        // Trade-for-trade (BE) and SME stocks are shares too; ETFs are kept.
        assert!(list.iter().any(|i| i.ticker == "NIFTYBEES" && i.market == "index:NIFTYBEES_NS"));
        // Indices, by the names the terminal uses.
        for (market, id) in [
            ("index:NIFTY_50_NSEI", "IDX_I:13"),
            ("index:NIFTY_BANK_NSEI", "IDX_I:25"),
            ("index:NIFTY_SMALLCAP_100_NSEI", "IDX_I:5"),
            ("index:INDIA_VIX_NSEI", "IDX_I:21"),
            ("index:NIFTY_MIDCAP_100_NSEI", "IDX_I:37"),
            ("index:NIFTY_IT_NSEI", "IDX_I:29"),
            ("index:NIFTY_FINANCIAL_SERVICES_NSEI", "IDX_I:27"),
        ] {
            let i = m.get(market).unwrap_or_else(|| panic!("{market}"));
            assert_eq!((i.id.as_str(), i.segment), (id, Segment::Index), "{market}");
            assert_eq!(i.tick, 0.05, "index ticks are in rupees");
        }
        assert_eq!(m["index:NIFTY_50_NSEI"].ticker, "NIFTY");
        // Unpinned indices by their display name.
        assert_eq!(m["index:NIFTY_SMALLCAP_250_NSEI"].id.as_str(), "IDX_I:3");
        // BSE's two indices; no other BSE index, no derivatives, nothing doubled.
        assert_eq!((m["index:SENSEX"].id.as_str(), m["index:SENSEX"].segment, m["index:SENSEX"].tick), ("IDX_I:51", Segment::Index, 0.01));
        assert_eq!(m["index:BANKEX"].id.as_str(), "IDX_I:69");
        assert!(list.iter().all(|i| i.ticker != "BSEDSI"));
        assert!(list.iter().all(|i| !matches!(i.segment, Segment::NseFno | Segment::BseFno)));
        assert!(list.iter().all(|i| !i.ticker.contains("-FUT") && !i.ticker.contains("-CE")));
        assert_eq!(m.len(), list.len(), "one instrument a market");
    }

    #[test]
    fn the_detailed_list_reads_the_same_and_adds_isins() {
        let list = parse(DETAILED).unwrap();
        let m = by_market(&list);
        let rel = m["index:RELIANCE_NS"];
        assert_eq!((rel.id.as_str(), rel.tick, rel.isin.as_deref()), ("NSE_EQ:2885", 0.1, Some("INE002A01018")));
        assert_eq!(m["index:M_M_NS"].id.as_str(), "NSE_EQ:2031");
        assert_eq!(m["index:MOTHERSON_NS"].id.as_str(), "NSE_EQ:4204");
        assert_eq!(m["index:NIFTY_50_NSEI"].isin, None, "an index's ISIN is NA");
        assert_eq!(m["index:INDIA_VIX_NSEI"].id.as_str(), "IDX_I:21");
        // Every id agrees with the compact file's.
        let compact = parse(COMPACT).unwrap();
        let cm = by_market(&compact);
        for i in &list {
            if let Some(c) = cm.get(i.market.as_str()) {
                assert_eq!((&c.id, c.tick, c.lot), (&i.id, i.tick, i.lot), "{}", i.market);
            }
        }
    }

    #[test]
    fn the_detailed_list_keeps_each_equitys_price_limits() {
        let list = parse(DETAILED).unwrap();
        let m = by_market(&list);
        let lim = |market: &str| m[market].limits.unwrap_or_else(|| panic!("{market} has limits"));
        assert_eq!(lim("index:RELIANCE_NS"), PriceLimits { upper: 1413.1, lower: 1156.3, freeze_qty: Some(67662) });
        assert_eq!(lim("index:M_M_NS"), PriceLimits { upper: 3828.0, lower: 3132.0, freeze_qty: Some(28601) });
        assert_eq!(lim("index:NIFTYBEES_NS"), PriceLimits { upper: 325.55, lower: 266.37, freeze_qty: Some(337759) });
        // The share's, not the NCD's (120000 / 80000) that shares its ticker.
        assert_eq!(lim("index:MOTHERSON_NS"), PriceLimits { upper: 186.17, lower: 152.33, freeze_qty: Some(580494) });
        // BSE's own limits; its freeze quantity is -1: none.
        assert_eq!(lim("index:RELIANCE_BO"), PriceLimits { upper: 1410.4, lower: 1154.0, freeze_qty: None });
        assert_eq!(m["index:NIFTY_50_NSEI"].limits, None, "an index has no band");
        assert!(parse(COMPACT).unwrap().iter().all(|i| i.limits.is_none()), "the compact list has no limits");
    }

    /// The fixture's file was read on 2026-12-14 (after the close); RELIANCE's
    /// last daily close before it, Friday the 11th's, is 1284.7. Its limits are
    /// that close ± 10%, rounded inward to the 0.10 tick: the 14th's session's
    /// band, in rupees, not the next one's.
    #[test]
    fn the_limits_are_the_days_band_on_the_previous_close() {
        #[derive(Deserialize)]
        struct Daily {
            close: Vec<f64>,
            timestamp: Vec<f64>,
        }
        let daily: Daily = serde_json::from_str(include_str!("../../tests/fixtures/dhan/daily-reliance-20261201-20261212.json")).unwrap();
        let (prev, at) = (*daily.close.last().unwrap(), *daily.timestamp.last().unwrap() as i64 * 1000);
        // Daily bars open at 00:00 IST: 18:30 UTC the day before.
        assert_eq!(list_day(at + 330 * MINUTE + 9 * 60 * MINUTE), "20261211");
        let rel = parse(DETAILED).unwrap().into_iter().find(|i| i.market == "index:RELIANCE_NS").unwrap().limits.unwrap();
        let tick = 0.1;
        assert!((rel.upper - (prev * 1.10 / tick).floor() * tick).abs() < 1e-6, "{} on {prev}", rel.upper);
        assert!((rel.lower - (prev * 0.90 / tick).ceil() * tick).abs() < 1e-6, "{} on {prev}", rel.lower);
    }

    #[test]
    fn odd_limits_are_left_out() {
        assert_eq!(limits_of(Some(110.0), Some(90.0), Some(-1.0)), Some(PriceLimits { upper: 110.0, lower: 90.0, freeze_qty: None }));
        assert_eq!(limits_of(Some(110.0), Some(90.0), Some(500.0)).and_then(|l| l.freeze_qty), Some(500));
        assert_eq!(limits_of(Some(0.0), Some(0.0), Some(1.0)), None, "an index's zeros");
        assert_eq!(limits_of(Some(90.0), Some(110.0), None), None, "upside down");
        assert_eq!(limits_of(None, Some(90.0), None), None);
        // A row cut short of the limit columns keeps the stock, without limits.
        let head = "EXCH_ID,SEGMENT,SECURITY_ID,ISIN,INSTRUMENT,UNDERLYING_SECURITY_ID,UNDERLYING_SYMBOL,SYMBOL_NAME,DISPLAY_NAME,INSTRUMENT_TYPE,SERIES,LOT_SIZE,SM_EXPIRY_DATE,STRIKE_PRICE,OPTION_TYPE,TICK_SIZE,SM_UPPER_LIMIT,SM_LOWER_LIMIT,SM_FREEZE_QTY";
        let list = parse(&format!("{head}\nNSE,E,2885,INE002A01018,EQUITY,,RELIANCE,RELIANCE INDUSTRIES LTD,Reliance Industries,ES,EQ,1.0,,,,10.0000\nNSE,E,1,INE000A01018,EQUITY,,TINY,TINY LTD,Tiny,ES,BE,1.0,,,,1.0000,5.25,4.75,-1\n")).unwrap();
        let m = by_market(&list);
        assert_eq!(m["index:RELIANCE_NS"].limits, None);
        assert_eq!(m["index:TINY_NS"].limits, Some(PriceLimits { upper: 5.25, lower: 4.75, freeze_qty: None }));
    }

    #[test]
    fn a_list_saved_before_limits_were_kept_still_reads() {
        let old = r#"{"day":"20261211","instruments":[{"id":"NSE_EQ:2885","market":"index:RELIANCE_NS","segment":"nseEq","ticker":"RELIANCE","isin":null,"tick":0.1,"lot":1}]}"#;
        let saved: Saved = serde_json::from_str(old).unwrap();
        assert_eq!(saved.instruments[0].limits, None);
        let list = parse(DETAILED).unwrap();
        let back: Saved = serde_json::from_slice(&serde_json::to_vec(&Saved { day: "20261214".into(), instruments: list.clone(), futures: Vec::new() }).unwrap()).unwrap();
        assert_eq!(back.instruments, list, "limits survive the save");
    }

    fn ist(y: i64, m: u32, d: u32, h: i64, min: i64) -> i64 {
        tradoor_core::time::days_from_civil(y, m, d) * DAY + (h * 60 + min - 330) * MINUTE
    }

    #[test]
    fn index_futures_are_kept_by_underlying_from_either_list() {
        for text in [COMPACT, DETAILED] {
            let p = parse_all(text).unwrap();
            let of = |market: &str| p.futures.iter().filter(|c| c.market == market).map(|c| (c.id.as_str(), c.ticker.as_str(), c.expiry.as_str())).collect::<Vec<_>>();
            let nifty = of("index:NIFTY_FUT_NSEI");
            assert!(nifty.contains(&("NSE_FNO:58875", "NIFTY-Dec2026-FUT", "2026-12-29")), "{nifty:?}");
            assert!(nifty.contains(&("NSE_FNO:54749", "NIFTY-Jan2027-FUT", "2027-01-25")));
            assert!(of("index:BANKNIFTY_FUT_NSEI").contains(&("NSE_FNO:58872", "BANKNIFTY-Dec2026-FUT", "2026-12-29")));
            // SENSEX50's and FINNIFTY's are not SENSEX's or NIFTY's.
            assert_eq!(of("index:SENSEX_FUT_BSEI")[..2], [("BSE_FNO:1145756", "SENSEX-Dec2026-FUT", "2026-12-31"), ("BSE_FNO:1172959", "SENSEX-Jan2027-FUT", "2027-01-28")]);
            assert_eq!(of("index:BANKEX_FUT_BSEI")[0], ("BSE_FNO:1147517", "BANKEX-Dec2026-FUT", "2026-12-31"));
            assert!(p.futures.iter().all(|c| !c.ticker.starts_with("FINNIFTY") && !c.ticker.starts_with("SENSEX50")));
            let dec = p.futures.iter().find(|c| c.id.as_str() == "NSE_FNO:58875").unwrap();
            assert_eq!((dec.lot, dec.tick, dec.roll_ms), (65, 0.1, ist(2026, 12, 29, 15, 30)), "ticks in paise; rolls at the close");
            let i = dec.instrument();
            assert_eq!((i.market.as_str(), i.segment, i.id.as_str()), ("index:NIFTY_FUT_NSEI", Segment::NseFno, "NSE_FNO:58875"));
            let bse = p.futures.iter().find(|c| c.id.as_str() == "BSE_FNO:1145756").unwrap();
            assert_eq!((bse.instrument().segment, bse.lot, bse.tick), (Segment::BseFno, 20, 0.05));
        }
        let detailed = parse_all(DETAILED).unwrap();
        let dec = detailed.futures.iter().find(|c| c.id.as_str() == "NSE_FNO:58875").unwrap();
        assert_eq!(dec.limits, Some(PriceLimits { upper: 28526.0, lower: 23339.6, freeze_qty: Some(1756) }));
        // Options are not futures.
        assert!(detailed.futures.iter().chain(parse_all(COMPACT).unwrap().futures.iter()).all(|c| c.id.as_str() != "NSE_FNO:35028"));
    }

    #[test]
    fn the_front_month_is_the_nearest_unexpired_and_rolls_at_the_close_of_expiry_day() {
        let p = parse_all(COMPACT).unwrap();
        let at = |market: &str, t: i64| front(&p.futures, market, t).map(|c| c.ticker.as_str());
        let nifty = "index:NIFTY_FUT_NSEI";
        assert_eq!(at(nifty, ist(2026, 12, 15, 10, 0)), Some("NIFTY-Dec2026-FUT"));
        // Expiry day: the expiring contract until 15:30 IST, then the next.
        assert_eq!(at(nifty, ist(2026, 12, 29, 15, 29)), Some("NIFTY-Dec2026-FUT"));
        assert_eq!(at(nifty, ist(2026, 12, 29, 15, 30)), Some("NIFTY-Jan2027-FUT"));
        // Jan's expires on Monday the 25th (the 26th is a holiday): the list's date, not a rule's.
        assert_eq!(at(nifty, ist(2027, 1, 25, 15, 30)), Some("NIFTY-Feb2027-FUT"));
        assert_eq!(at(nifty, ist(2027, 2, 23, 15, 30)), None, "none listed past the last");
        assert_eq!(at("index:BANKNIFTY_FUT_NSEI", ist(2026, 12, 30, 9, 15)), Some("BANKNIFTY-Jan2027-FUT"));
        assert_eq!(at("index:SENSEX_FUT_BSEI", ist(2026, 12, 29, 16, 0)), Some("SENSEX-Dec2026-FUT"), "BSE's expire on the 31st");
        assert_eq!(at("index:BANKEX_FUT_BSEI", ist(2026, 12, 31, 15, 30)), Some("BANKEX-Jan2027-FUT"));
        assert_eq!(at("index:NIFTY_50_NSEI", ist(2026, 12, 15, 10, 0)), None);
    }

    #[test]
    fn futures_markets_are_symbols_the_app_takes() {
        let markets: Vec<String> = NSE_INDICES.iter().map(|(_, _, m)| m.to_string()).chain(BSE_INDICES.iter().map(|(_, _, m)| m.to_string())).collect();
        for (_, _, m, name) in INDEX_FUTURES {
            assert!(m.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'), "{m}");
            assert!(m.ends_with("_NSEI") || m.ends_with("_BSEI"), "{m}: kept in intraday history by its suffix");
            assert!(!markets.contains(&m.to_string()), "{m} is no index's");
            assert!(name.contains("Futures"));
        }
        assert_eq!(day_of("2026-12-29 14:30:00"), Some(tradoor_core::time::days_from_civil(2026, 12, 29)));
        assert_eq!((day_of("0001-01-01"), day_of(""), day_of("2026/12/29")), (None, None, None));
    }

    #[test]
    fn a_list_saved_before_futures_were_kept_reads_with_none() {
        let dir = std::env::temp_dir().join(format!("tradoor-dhan-futures-{}-{}", std::process::id(), crate::now_ms()));
        let store = Store::new(&dir);
        let p = parse_all(COMPACT).unwrap();
        store.save("20261214", COMPACT.as_bytes(), &p.instruments).unwrap();
        assert!(store.load_parsed().unwrap().1.futures.is_empty());
        assert_eq!(store.parse_raw_all("20261214").unwrap(), p, "the raw list gives them back");
        store.save_parsed("20261215", COMPACT.as_bytes(), &p).unwrap();
        assert_eq!(store.load_parsed().unwrap(), ("20261215".to_string(), p));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_list_without_its_columns_is_refused() {
        assert!(matches!(parse("A,B,C\n1,2,3"), Err(BrokerError::Decode(_))));
        assert!(matches!(parse(""), Err(BrokerError::Decode(_))));
    }

    #[test]
    fn a_days_list_counts_from_half_past_eight_ist() {
        // 2026-12-14 03:00 UTC = 08:30 IST: the 14th's list.
        let t = tradoor_core::time::days_from_civil(2026, 12, 14) * DAY + 3 * 60 * MINUTE;
        assert_eq!(list_day(t), "20261214");
        assert_eq!(list_day(t - MINUTE), "20261213", "before 08:30 IST: the day before's");
    }

    #[test]
    fn saved_lists_read_back() {
        let dir = std::env::temp_dir().join(format!("tradoor-dhan-instruments-{}-{}", std::process::id(), crate::now_ms()));
        let store = Store::new(&dir);
        assert!(store.load().is_none());
        let list = parse(COMPACT).unwrap();
        for day in 1..=9 {
            store.save(&format!("202612{day:02}"), COMPACT.as_bytes(), &list).unwrap();
        }
        assert_eq!(store.load_day("20261209"), Some(list.clone()));
        assert_eq!(store.load_day("20261208"), None, "only the last day's parse is kept");
        assert_eq!(store.parse_raw("20261209").unwrap(), list);
        let raws = std::fs::read_dir(dir.join("instruments")).unwrap().count();
        assert_eq!(raws, KEEP_RAW);
        assert!(!store.raw_path("20261201").exists(), "the oldest raw lists are dropped");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
