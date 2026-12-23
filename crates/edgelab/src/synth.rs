//! A synthetic market, deterministic from a seed: weekday sessions of 5-min
//! bars (the daily bars are their aggregate, so the two always agree),
//! breakout days with heavy volume, NIFTY 50, and quarterly results with
//! three kinds of growth. For tests, the server's API tests and the
//! screenshots; never for a real decision.

use std::collections::HashMap;

use tradoor_core::Candle;
use tradoor_core::time::MINUTE;

use crate::data::{DataSource, Day, DayBar, Quarter, StockInfo, session_open_ms};

#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub stocks: usize,
    /// Weekday sessions of daily bars.
    pub days: usize,
    /// The last this many sessions also keep their 5-min bars.
    pub intraday_days: usize,
    pub start: Day,
    pub seed: u64,
    /// Stocks that lead and lag by turns (see [`Phases`]); none: every stock wanders on its own.
    pub phases: Option<Phases>,
}

/// Each stock drifts up for some months, then down, out of step with the rest: at any close about half lead the
/// others, and their returns so far say which.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phases {
    /// A leader's breakouts follow through and a laggard's fail: strength pays.
    Pay,
    /// Breakouts turn out the same whoever breaks out: strength is there to see and worth nothing.
    Nothing,
}

/// A phase's length in sessions, and its drift a 5-min bar.
const PHASE: usize = 110;
const PHASE_DRIFT: f64 = 0.000_04;

impl Default for Spec {
    fn default() -> Self {
        Self { stocks: 24, days: 240, intraday_days: 150, start: crate::data::parse_day("2024-01-01").unwrap_or(0), seed: 42, phases: None }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SynthMarket {
    pub stocks: Vec<StockInfo>,
    pub daily: HashMap<String, Vec<DayBar>>,
    pub intraday: HashMap<String, Vec<Candle>>,
    pub quarters: HashMap<String, Vec<Quarter>>,
    pub nifty: Vec<DayBar>,
    pub nifty5: Vec<Candle>,
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// A standard normal draw (Box–Muller).
    fn normal(&mut self) -> f64 {
        let (u, v) = (self.unit().max(1e-12), self.unit());
        (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
    }
}

const SECTORS: [&str; 5] = ["Capital Goods", "Healthcare", "Information Technology", "Financial Services", "Automobile"];

/// Weekdays from `start`, `n` of them.
pub fn weekdays(start: Day, n: usize) -> Vec<Day> {
    // 1970-01-01 was a Thursday: day 0 → weekday 4 (Mon = 1 … Sun = 7).
    (start..).filter(|d| (d.rem_euclid(7) + 3) % 7 < 5).take(n).collect()
}

/// The U of intraday volume: heavy at the open and the close.
fn u_shape(i: usize) -> f64 {
    let x = i as f64 / 74.0;
    0.6 + 2.2 * (x - 0.5).powi(2) * 4.0 / 2.2
}

/// One session's 5-min bars from `open`, drifting by `drift(i)` a bar.
fn session(rng: &mut Rng, day: Day, open: f64, vol_bar: f64, base_volume: f64, drift: &dyn Fn(usize) -> f64, volume_x: &dyn Fn(usize) -> f64) -> Vec<Candle> {
    let t0 = session_open_ms(day);
    let mut px = open;
    (0..75)
        .map(|i| {
            let o = px;
            let c = (o * (1.0 + drift(i) + vol_bar * rng.normal())).max(1.0);
            let wig = o.max(c) * vol_bar * 0.6 * rng.unit();
            let wig_l = o.min(c) * vol_bar * 0.6 * rng.unit();
            px = c;
            let round = |x: f64| (x * 20.0).round() / 20.0;
            let (o, c) = (round(o), round(c));
            Candle {
                open_time: t0 + i as i64 * 5 * MINUTE,
                open: o,
                high: round(o.max(c) + wig).max(o.max(c)),
                low: round(o.min(c) - wig_l).min(o.min(c)),
                close: c,
                volume: (base_volume * u_shape(i) * volume_x(i) * (0.7 + 0.6 * rng.unit())).round(),
                quote_volume: None,
                taker_buy: None,
            }
        })
        .collect()
}

fn aggregate(day: Day, bars: &[Candle]) -> DayBar {
    DayBar {
        day,
        open: bars[0].open,
        high: bars.iter().map(|b| b.high).fold(f64::MIN, f64::max),
        low: bars.iter().map(|b| b.low).fold(f64::MAX, f64::min),
        close: bars[bars.len() - 1].close,
        volume: bars.iter().map(|b| b.volume).sum(),
    }
}

/// The last day of the quarter a day is in.
fn quarter_end(day: Day) -> Day {
    let (y, m, _) = tradoor_core::time::civil_from_days(day);
    let qm = ((m - 1) / 3 + 1) * 3;
    let (ny, nm) = if qm == 12 { (y + 1, 1) } else { (y, qm + 1) };
    tradoor_core::time::days_from_civil(ny, nm, 1) - 1
}

pub fn generate(spec: Spec) -> SynthMarket {
    let mut rng = Rng(spec.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let days = weekdays(spec.start, spec.days);
    let keep_from = days.len().saturating_sub(spec.intraday_days);
    let mut m = SynthMarket::default();
    // NIFTY: a gentle uptrend with a correction in the middle third.
    let mut close = 21_000.0;
    for (k, &d) in days.iter().enumerate() {
        let third = k * 3 / days.len().max(1);
        let drift = if third == 1 { -0.00004 } else { 0.00005 };
        let nifty_open = close * (1.0 + 0.002 * rng.normal());
        let bars = session(&mut rng, d, nifty_open, 0.0009, 0.0, &|_| drift, &|_| 1.0);
        close = bars[74].close;
        m.nifty.push(aggregate(d, &bars));
        if k >= keep_from {
            m.nifty5.extend(bars);
        }
    }
    for s in 0..spec.stocks {
        let ticker = format!("STK{:02}", s + 1);
        let symbol = format!("{ticker}_NS");
        // Kind: 0 strong growth, 1 sales only, 2 weak; every 8th stock has no results kept.
        let kind = s % 3;
        let follow = [0.40, 0.33, 0.27][kind];
        let base_volume = 20_000.0 + 4_000.0 * (s % 7) as f64;
        let mut close = 150.0 + 37.0 * s as f64 + 200.0 * rng.unit();
        let vol_bar = 0.0016 + 0.0004 * rng.unit();
        let mut daily = Vec::with_capacity(days.len());
        let mut intraday = Vec::new();
        let mut prev_high = close * 1.01;
        for (k, &d) in days.iter().enumerate() {
            let leads = ((k + s * 47) / PHASE).is_multiple_of(2);
            let (follow, lean) = match spec.phases {
                None => (follow, 0.0),
                Some(p) => (if p == Phases::Nothing { 0.45 } else if leads { 0.8 } else { 0.1 }, if leads { PHASE_DRIFT } else { -PHASE_DRIFT }),
            };
            let breakout = k > 40 && rng.unit() < 0.07;
            let open = close * (1.0 + 0.003 * rng.normal());
            let bars = if breakout {
                let gap = (prev_high / open - 1.0).max(0.0);
                let up = gap + 0.004 + 0.004 * rng.unit();
                let cross_by = 6 + (rng.next() % 30) as usize;
                let wins = rng.unit() < follow;
                let after = if wins { 0.035 + 0.04 * rng.unit() } else { -0.03 - 0.02 * rng.unit() };
                let rest = (75 - cross_by) as f64;
                session(&mut rng, d, open, vol_bar, base_volume, &move |i| if i < cross_by { up / cross_by as f64 } else { after / rest }, &move |i| if i <= cross_by + 6 { 4.0 } else { 2.2 })
            } else {
                let drift = lean + 0.00003 * rng.normal();
                session(&mut rng, d, open, vol_bar, base_volume, &move |_| drift, &|_| 1.0)
            };
            let day = aggregate(d, &bars);
            close = day.close;
            prev_high = day.high;
            daily.push(day);
            if k >= keep_from {
                intraday.extend(bars);
            }
        }
        if s % 8 != 7 {
            let last_q = quarter_end(quarter_end(*days.last().unwrap_or(&spec.start)) - 100);
            let mut ends = Vec::new();
            let mut e = last_q;
            for _ in 0..13 {
                ends.push(e);
                e = quarter_end(e - 100);
            }
            ends.reverse();
            let (sg, pg) = [(0.085, 0.10), (0.075, 0.0), (0.01, 0.005)][kind];
            let (mut sales, mut profit) = (500.0 + 50.0 * s as f64, 50.0 + 5.0 * s as f64);
            let mut q = Vec::new();
            for end in ends {
                q.push(Quarter { end, sales: Some((sales * 10.0f64).round() / 10.0), profit: Some((profit * 10.0f64).round() / 10.0) });
                sales *= 1.0 + sg + 0.01 * rng.normal();
                profit *= 1.0 + pg + 0.02 * rng.normal();
            }
            m.quarters.insert(symbol.clone(), q);
        }
        m.stocks.push(StockInfo { symbol: symbol.clone(), ticker, sector: Some(SECTORS[s % SECTORS.len()].to_string()), industry: None });
        m.daily.insert(symbol.clone(), daily);
        m.intraday.insert(symbol, intraday);
    }
    m
}

fn slice(bars: &[Candle], from: Day, to: Day) -> Vec<Candle> {
    let (a, b) = (session_open_ms(from) - 4 * 60 * MINUTE, session_open_ms(to) + 8 * 60 * MINUTE);
    let i = bars.partition_point(|c| c.open_time < a);
    let j = bars.partition_point(|c| c.open_time < b);
    bars[i..j].to_vec()
}

impl DataSource for SynthMarket {
    fn stocks(&self) -> Vec<StockInfo> {
        self.stocks.clone()
    }

    fn daily(&self, symbol: &str) -> Vec<DayBar> {
        self.daily.get(symbol).cloned().unwrap_or_default()
    }

    fn index_daily(&self) -> Vec<DayBar> {
        self.nifty.clone()
    }

    fn intraday(&self, symbol: &str, from: Day, to: Day) -> Vec<Candle> {
        self.intraday.get(symbol).map(|b| slice(b, from, to)).unwrap_or_default()
    }

    fn index_intraday(&self, from: Day, to: Day) -> Vec<Candle> {
        slice(&self.nifty5, from, to)
    }

    fn quarters(&self, symbol: &str) -> Option<Vec<Quarter>> {
        self.quarters.get(symbol).cloned()
    }

    fn intraday_span(&self, symbol: &str) -> Option<(Day, Day)> {
        let b = self.intraday.get(symbol)?;
        Some((crate::data::day_of_ms(b.first()?.open_time), crate::data::day_of_ms(b.last()?.open_time)))
    }
}
