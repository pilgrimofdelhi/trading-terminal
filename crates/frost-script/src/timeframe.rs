//! Another timeframe's candles, as Pine's `request.security(syminfo.tickerid, tf, expr)` reads
//! them with `barmerge.lookahead_off`: the timeframe a setting or a text names, its candles
//! anchored as TradingView anchors NSE's (intraday ones from the session's open, 09:15 IST, the
//! day's last cut short at its close, 15:30; days by the trading date; weeks from Monday;
//! months by the calendar), and each chart bar given the value of the last candle closed by it.
//!
//! A timeframe is held by a script as a number (a setting's value) and read as a text:
//! - 0 is the chart's own, the text "";
//! - 1 to 99,999 are minutes, "45m", "1h", "4h" (an hour is 60 of them, as Pine's "60");
//! - 1,000,000 + n are n days, "D", "2D"; 2,000,000 + n weeks, "W"; 3,000,000 + n months, "M", "3M".
use tradoor_core::time::DAY;
use tradoor_core::ChartTimeframe;

const NA: f64 = f64::NAN;
const DAYS: f64 = 1_000_000.0;
const WEEKS: f64 = 2_000_000.0;
const MONTHS: f64 = 3_000_000.0;
/// The most minutes a timeframe is counted in: past a day, it is days.
const MAX_MINUTES: u32 = 99_999;

/// A timeframe's number from its text, as Pine and the chart write one: "", "Chart", "5", "45",
/// "60", "1H", "4h", "45m", "D", "1D", "2D", "W", "1W", "M", "3M", "12M". None for anything else.
pub fn code(text: &str) -> Option<f64> {
    let t = text.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("chart") {
        return Some(0.0);
    }
    let bytes = t.as_bytes();
    let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    if digits > 5 {
        return None;
    }
    let n = bytes[..digits].iter().fold(0u32, |n, d| n * 10 + u32::from(d - b'0'));
    let n = if digits == 0 { 1 } else { n };
    if n == 0 {
        return None;
    }
    let minutes = |m: u32| {
        if m % 1_440 == 0 {
            Some(DAYS + f64::from(m / 1_440))
        } else if m <= MAX_MINUTES {
            Some(f64::from(m))
        } else {
            None
        }
    };
    match &bytes[digits..] {
        [] if digits > 0 => minutes(n),
        [b'm'] | [b'M', b'I', b'N'] => minutes(n),
        [b'h' | b'H'] => minutes(n.checked_mul(60)?),
        [b'd' | b'D'] if n <= 999 => Some(DAYS + f64::from(n)),
        [b'w' | b'W'] if n <= 999 => Some(WEEKS + f64::from(n)),
        [b'M'] if n <= 999 => Some(MONTHS + f64::from(n)),
        _ => None,
    }
}

/// A timeframe's text from its number: "" for the chart's own, "45m", "1h", "D", "2D", "W", "M".
pub fn text(code: f64) -> Option<String> {
    if !code.is_finite() || code < 0.0 || code.fract() != 0.0 {
        return None;
    }
    let c = code as u32;
    let unit = |n: u32, u: &str| if n == 1 { u.to_string() } else { format!("{n}{u}") };
    Some(match c {
        0 => String::new(),
        1..=MAX_MINUTES if c % 1_440 == 0 => unit(c / 1_440, "D"),
        1..=MAX_MINUTES if c % 60 == 0 => format!("{}h", c / 60),
        1..=MAX_MINUTES => format!("{c}m"),
        1_000_001..=1_000_999 => unit(c - 1_000_000, "D"),
        2_000_001..=2_000_999 => unit(c - 2_000_000, "W"),
        3_000_001..=3_000_999 => unit(c - 3_000_000, "M"),
        _ => return None,
    })
}

/// The chart's timeframe a text names, for its candles' boundaries: None for the chart's own or
/// for no timeframe at all (told apart by `code`).
pub fn chart_tf(text: &str) -> Option<ChartTimeframe> {
    let c = code(text)? as u32;
    let name = match c {
        0 => return None,
        1..=MAX_MINUTES if c % 60 == 0 => format!("{}h", c / 60),
        1..=MAX_MINUTES => format!("{c}m"),
        1_000_001..=1_000_999 => format!("{}d", c - 1_000_000),
        2_000_001..=2_000_999 => format!("{}w", c - 2_000_000),
        _ => format!("{}M", c - 3_000_000),
    };
    ChartTimeframe::parse(&name)
}

/// Where the session opens, ms after UTC midnight: the time of day the most days' first bar
/// opens at (the earliest where as many do), so a day joined late or a special evening session
/// moves nothing. NSE's 5-minute bars give 03:45 UTC, 09:15 IST; a market open round the clock, 0.
pub fn session_open(time: &[f64]) -> i64 {
    let mut firsts: Vec<i64> = Vec::new();
    let mut day = i64::MIN;
    for t in time.iter().filter(|t| t.is_finite()) {
        let t = *t as i64;
        if t.div_euclid(DAY) != day {
            day = t.div_euclid(DAY);
            firsts.push(t.rem_euclid(DAY));
        }
    }
    tradoor_core::sort::insertion_sort_by(&mut firsts, |a, b| a < b);
    let (mut best, mut most, mut i) = (0, 0, 0);
    while i < firsts.len() {
        let j = i + firsts[i..].iter().take_while(|x| **x == firsts[i]).count();
        if j - i > most {
            (best, most) = (firsts[i], j - i);
        }
        i = j;
    }
    best
}

/// A timeframe's candles, oldest first, and the start each is keyed by.
#[derive(Default)]
pub struct Candles {
    pub key: Vec<i64>,
    pub time: Vec<f64>,
    pub open: Vec<f64>,
    pub high: Vec<f64>,
    pub low: Vec<f64>,
    pub close: Vec<f64>,
    pub volume: Vec<f64>,
}

impl Candles {
    fn push(&mut self, key: i64, c: [f64; 5]) {
        self.key.push(key);
        self.time.push(key as f64);
        self.open.push(c[0]);
        self.high.push(c[1]);
        self.low.push(c[2]);
        self.close.push(c[3]);
        self.volume.push(c[4]);
    }

    pub fn len(&self) -> usize {
        self.key.len()
    }

    /// The candles the page fetched, closed ones each (`time` NaN past the last), and after the
    /// last of them those the chart's own bars make, `keys` each bar's start: the one forming
    /// among them. A candle the page has is taken over the chart's: its close is the exchange's
    /// own (NSE's day closes at its closing price, not the last trade).
    pub fn build(tf: ChartTimeframe, anchor: i64, fetched: Option<[&[f64]; 6]>, keys: &[i64], bars: [&[f64]; 5]) -> Candles {
        let mut out = Candles::default();
        if let Some([time, open, high, low, close, volume]) = fetched {
            let at = |xs: &[f64], i: usize| xs.get(i).copied().unwrap_or(NA);
            for (i, t) in time.iter().enumerate().filter(|(_, t)| t.is_finite()) {
                let key = tf.align_at(*t as i64, anchor);
                // Oldest first, one a period: a repeat or a step back is not a candle.
                if out.key.last().is_some_and(|k| *k >= key) || at(close, i).is_nan() {
                    continue;
                }
                out.push(key, [at(open, i), at(high, i), at(low, i), at(close, i), at(volume, i)]);
            }
        }
        let after = out.key.last().copied().unwrap_or(i64::MIN);
        let [open, high, low, close, volume] = bars;
        let mut c = [NA; 5];
        let mut key = i64::MIN;
        for (i, k) in keys.iter().enumerate() {
            if *k <= after {
                continue;
            }
            let at = |xs: &[f64]| xs.get(i).copied().unwrap_or(NA);
            if *k != key {
                if !c[3].is_nan() {
                    out.push(key, c);
                }
                key = *k;
                c = [NA; 5];
            }
            if at(close).is_nan() {
                continue;
            }
            if c[3].is_nan() {
                c = [at(open), at(high), at(low), at(close), 0.0];
            }
            c[1] = c[1].max(at(high));
            c[2] = c[2].min(at(low));
            c[3] = at(close);
            c[4] += if at(volume).is_nan() { 0.0 } else { at(volume) };
        }
        if !c[3].is_nan() {
            out.push(key, c);
        }
        out
    }
}

/// Each chart bar's value, from `values` a candle each: Pine's `lookahead_off`. A bar before the
/// last of its candle's period shows the candle before, closed; the period's last bar shows its
/// own, now closed; and the newest bar, the one forming, shows the candle forming, so far. A
/// period with no candle shows the last one before it. Nothing is ever read from a candle that
/// has not closed by the bar it is shown on, but the newest.
pub fn merge(keys: &[i64], candles: &[i64], values: &[f64]) -> Vec<f64> {
    let n = keys.len();
    let mut out = vec![NA; n];
    for (i, k) in keys.iter().enumerate() {
        let after = candles.partition_point(|c| c <= k);
        let Some(g) = after.checked_sub(1) else { continue };
        let last = i + 1 == n || keys[i + 1] != *k;
        out[i] = if candles[g] != *k || last { values.get(g).copied().unwrap_or(NA) } else { g.checked_sub(1).and_then(|h| values.get(h)).copied().unwrap_or(NA) };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timeframe_reads_as_pine_and_the_chart_write_it() {
        for (t, want) in [("", ""), ("Chart", ""), ("1", "1m"), ("45", "45m"), ("60", "1h"), ("1H", "1h"), ("240", "4h"), ("4h", "4h"), ("45m", "45m"), ("D", "D"), ("1D", "D"), ("2D", "2D"), ("1440", "D"), ("W", "W"), ("1W", "W"), ("M", "M"), ("3M", "3M"), ("12M", "12M")] {
            assert_eq!(code(t).and_then(text).as_deref(), Some(want), "{t}");
        }
        for t in ["0", "x", "1y", "D1", "1000000"] {
            assert_eq!(code(t), None, "{t}");
        }
        assert_eq!(chart_tf("60").map(|t| t.name()).as_deref(), Some("1h"));
        assert_eq!(chart_tf("45").map(|t| t.name()).as_deref(), Some("45m"));
        assert_eq!(chart_tf("D").map(|t| t.name()).as_deref(), Some("1d"));
        assert_eq!(chart_tf("W").map(|t| t.name()).as_deref(), Some("1w"));
        assert_eq!(chart_tf("M").map(|t| t.name()).as_deref(), Some("1M"));
        assert_eq!(chart_tf("3h").map(|t| t.name()).as_deref(), Some("3h"));
    }

    #[test]
    fn lookahead_off_steps_on_each_periods_last_bar() {
        // Three periods of three bars each, the last one forming (two bars so far).
        let keys = [0, 0, 0, 1, 1, 1, 2, 2];
        let got = merge(&keys, &[0, 1, 2], &[10.0, 11.0, 12.0]);
        let want = [f64::NAN, f64::NAN, 10.0, 10.0, 10.0, 11.0, 11.0, 12.0];
        for (g, w) in got.iter().zip(want) {
            assert!((g.is_nan() && w.is_nan()) || *g == w, "{got:?}");
        }
    }
}
