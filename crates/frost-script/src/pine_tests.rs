//! The owner's four Pine v6 indicators as built-in scripts (sources/emaribbon,
//! dpz, rsiribbon, trendstrength): held to values worked out by hand, and to
//! Pine's own definitions written out as plain loops over the same bars.
use super::*;

const SOURCES: [(&str, &str); 4] = [
    ("emaribbon", include_str!("../sources/emaribbon.frost")),
    ("dpz", include_str!("../sources/dpz.frost")),
    ("rsiribbon", include_str!("../sources/rsiribbon.frost")),
    (
        "trendstrength",
        include_str!("../sources/trendstrength.frost"),
    ),
];

const DAY: f64 = 86_400_000.0;
const MINUTE: f64 = 60_000.0;
/// Monday 4 January 2027, 00:00 UTC: a daily bar's time, as an NSE day's is stamped.
const MONDAY: f64 = 1_798_934_400_000.0 + DAY;

fn src(name: &str) -> &'static str {
    SOURCES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, s)| *s)
        .unwrap()
}

/// Bars owned, to lend as `Bars`.
struct Owned {
    time: Vec<f64>,
    open: Vec<f64>,
    high: Vec<f64>,
    low: Vec<f64>,
    close: Vec<f64>,
    volume: Vec<f64>,
}

impl Owned {
    fn run(&self, name: &str, inputs: &[f64]) -> Output {
        let bars = Bars {
            time: &self.time,
            open: &self.open,
            high: &self.high,
            low: &self.low,
            close: &self.close,
            volume: &self.volume,
            buy: &[],
            others: &[],
        };
        run(src(name), inputs, &bars, 2).unwrap_or_else(|e| panic!("{name}: {e}"))
    }
}

/// Bars at these times through these closes, each opening at the close before.
fn bars_of(time: Vec<f64>, close: Vec<f64>) -> Owned {
    let open: Vec<f64> = (0..close.len())
        .map(|i| if i == 0 { close[0] } else { close[i - 1] })
        .collect();
    let high = open
        .iter()
        .zip(&close)
        .enumerate()
        .map(|(i, (o, c))| o.max(*c) + 1.0 + (i % 7) as f64 * 0.3)
        .collect();
    let low = open
        .iter()
        .zip(&close)
        .enumerate()
        .map(|(i, (o, c))| o.min(*c) - 1.0 - (i % 5) as f64 * 0.3)
        .collect();
    let volume = (0..close.len())
        .map(|i| 1_000.0 + ((i * 37) % 101) as f64 * 20.0)
        .collect();
    Owned {
        time,
        open,
        high,
        low,
        close,
        volume,
    }
}

/// A walk of `n` closes that trends up, down and sideways.
fn walk(n: usize) -> Vec<f64> {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut price = 1_000.0;
    (0..n)
        .map(|i| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let drift = [4.0, -5.0, 0.5][(i / 150) % 3];
            price = (price + drift + ((seed % 10_000) as f64 / 10_000.0 - 0.5) * 40.0).max(50.0);
            price
        })
        .collect()
}

/// Weekdays from MONDAY, one bar each.
fn days(n: usize) -> Vec<f64> {
    (0..)
        .map(|d| MONDAY + d as f64 * DAY)
        .filter(|t| ((t / DAY) as i64 + 3) % 7 < 5)
        .take(n)
        .collect()
}

/// An NSE session's hourly bars (09:15 to 15:15 IST: 03:45 to 09:45 UTC), seven a weekday.
fn hours(n_days: usize) -> Vec<f64> {
    days(n_days)
        .into_iter()
        .flat_map(|d| (0..7).map(move |h| d + 225.0 * MINUTE + h as f64 * 60.0 * MINUTE))
        .collect()
}

/// Pine's ta.ema: na until `len` values, seeded with their average; na values skipped.
fn pine_smooth(xs: &[f64], len: usize, alpha: f64) -> Vec<f64> {
    let (mut out, mut seen, mut sum, mut prev) = (vec![f64::NAN; xs.len()], 0, 0.0, f64::NAN);
    for (i, x) in xs.iter().enumerate() {
        if x.is_nan() {
            continue;
        }
        seen += 1;
        if seen < len {
            sum += x;
        } else if seen == len {
            prev = (sum + x) / len as f64;
            out[i] = prev;
        } else {
            prev = alpha * x + (1.0 - alpha) * prev;
            out[i] = prev;
        }
    }
    out
}

fn pine_ema(xs: &[f64], len: usize) -> Vec<f64> {
    pine_smooth(xs, len, 2.0 / (len as f64 + 1.0))
}

/// An EMA written out as a plain loop over the bars, apart from `pine_smooth`: na until the
/// first `len` values (na ones skipped), seeded with their average, then 2/(len+1) of each new one.
fn plain_ema(xs: &[f64], len: usize) -> Vec<f64> {
    let k = 2.0 / (len as f64 + 1.0);
    let first = xs.iter().position(|x| !x.is_nan()).unwrap_or(xs.len());
    let mut out = vec![f64::NAN; xs.len()];
    if first + len > xs.len() {
        return out;
    }
    let mut e = xs[first..first + len].iter().sum::<f64>() / len as f64;
    out[first + len - 1] = e;
    for i in first + len..xs.len() {
        e = k * xs[i] + (1.0 - k) * e;
        out[i] = e;
    }
    out
}

/// Pine's ta.rsi: Wilder's (ta.rma) averages of the rises and falls.
fn pine_rsi(xs: &[f64], len: usize) -> Vec<f64> {
    let change: Vec<f64> = (0..xs.len())
        .map(|i| if i == 0 { f64::NAN } else { xs[i] - xs[i - 1] })
        .collect();
    let up = pine_smooth(
        &change
            .iter()
            .map(|d| if d.is_nan() { f64::NAN } else { d.max(0.0) })
            .collect::<Vec<_>>(),
        len,
        1.0 / len as f64,
    );
    let down = pine_smooth(
        &change
            .iter()
            .map(|d| if d.is_nan() { f64::NAN } else { (-d).max(0.0) })
            .collect::<Vec<_>>(),
        len,
        1.0 / len as f64,
    );
    up.iter()
        .zip(&down)
        .map(|(u, d)| {
            if u.is_nan() || d.is_nan() {
                f64::NAN
            } else if *d == 0.0 {
                100.0
            } else if *u == 0.0 {
                0.0
            } else {
                100.0 - 100.0 / (1.0 + u / d)
            }
        })
        .collect()
}

/// Pine's ta.highest or ta.lowest: of the last `len` values, this one's included; na until there are `len`.
fn pine_extreme(xs: &[f64], len: usize, max: bool) -> Vec<f64> {
    (0..xs.len())
        .map(|i| {
            if i + 1 < len {
                return f64::NAN;
            }
            let w = &xs[i + 1 - len..=i];
            if w.iter().any(|v| v.is_nan()) {
                return f64::NAN;
            }
            w.iter()
                .copied()
                .fold(if max { f64::MIN } else { f64::MAX }, |a, b| {
                    if max { a.max(b) } else { a.min(b) }
                })
        })
        .collect()
}

fn line<'a>(out: &'a Output, title: &str) -> &'a Plot {
    out.plots
        .iter()
        .find(|p| p.title == title)
        .unwrap_or_else(|| panic!("no line {title}"))
}

fn close_to(name: &str, got: &[f64], want: &[f64], tol: f64) {
    assert_eq!(got.len(), want.len(), "{name}");
    let mut compared = 0;
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        if w.is_nan() {
            assert!(g.is_nan(), "{name}: bar {i} is {g}, Pine's na");
        } else {
            assert!(
                (g - w).abs() <= tol * w.abs().max(1.0),
                "{name}: bar {i} is {g}, Pine's {w}"
            );
            compared += 1;
        }
    }
    assert!(compared > 0, "{name}: nothing compared");
}

fn rgb(c: u32) -> u32 {
    c >> 8
}

/// A theme colour by its name, opaque.
fn tok(name: &str) -> u32 {
    compile::theme_ink_named(name).unwrap_or_else(|| panic!("no {name}"))
}

fn cell_text(out: &Output, col: u8, row: u8) -> String {
    out.table
        .as_ref()
        .and_then(|t| t.cells.iter().find(|c| c.col == col && c.row == row))
        .map(|c| c.text.clone())
        .unwrap_or_default()
}

#[test]
fn each_compiles_with_its_pine_settings() {
    for (name, s) in SOURCES {
        let d = describe(s).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(d.inputs.len() <= 32, "{name}: {} settings", d.inputs.len());
    }
    let d = describe(src("emaribbon")).unwrap();
    let defaults: Vec<f64> = d.inputs.iter().take(8).map(|i| i.default).collect();
    assert_eq!(
        defaults,
        [0.0, 1_000_001.0, 10.0, 21.0, 30.0, 50.0, 100.0, 4.0],
        "Pine's lengths and smoothing"
    );
    assert!(!d.own_pane);
    assert!(
        describe(src("rsiribbon")).unwrap().own_pane
            && describe(src("trendstrength")).unwrap().own_pane
            && !describe(src("dpz")).unwrap().own_pane
    );
    assert_eq!(
        describe(src("trendstrength")).unwrap().alerts,
        6,
        "its six alertconditions"
    );
}

#[test]
fn ema_ribbon_by_hand() {
    // EMA(3) of 10 12 11 15 14 18 17 20: 11 (the first three's average), 13, 13.5, 15.75, 16.375, 18.1875;
    // then EMA(2) of that: 12 (the first two's average), then 2/3 of each and 1/3 of the one before.
    let k = bars_of(
        days(8),
        vec![10.0, 12.0, 11.0, 15.0, 14.0, 18.0, 17.0, 20.0],
    );
    let out = k.run("emaribbon", &[0.0, 0.0, 3.0, 21.0, 30.0, 50.0, 100.0, 2.0]);
    let e1 = &line(&out, "EMA 1").values;
    assert!(
        e1[..3].iter().all(|v| v.is_nan()),
        "na until both averages have their first"
    );
    for (got, want) in
        e1[3..]
            .iter()
            .zip([12.0, 13.0, 14.833_333_333, 15.861_111_111, 17.412_037_037])
    {
        assert!((got - want).abs() < 1e-8, "{got} against {want}");
    }
}

#[test]
fn ema_ribbon_is_pines_smoothed_emas_and_its_shade_reads_their_order() {
    let close = walk(700);
    let k = bars_of(days(700), close.clone());
    let out = k.run("emaribbon", &[]);
    let lines: Vec<Vec<f64>> = [10, 21, 30, 50, 100]
        .iter()
        .map(|len| pine_ema(&pine_ema(&close, *len), 4))
        .collect();
    for (k, want) in lines.iter().enumerate() {
        close_to(
            &format!("EMA {}", k + 1),
            &line(&out, &format!("EMA {}", k + 1)).values,
            want,
            1e-9,
        );
    }
    assert_eq!(line(&out, "EMA 5").color, Some(tok("themeline5")), "Pine's black: the theme's line 5, its strongest ink");
    assert_eq!(line(&out, "EMA 1").color, Some(tok("themeline1")));
    assert_eq!(out.fills.len(), 3);
    let colours = out.fills[0].colors.as_ref().expect("a shade a bar");
    let (mut bull, mut bear, mut flat) = (0, 0, 0);
    for i in 0..close.len() {
        let e: Vec<f64> = lines.iter().map(|l| l[i]).collect();
        let want = if e[0] > e[1] && e[1] > e[2] && e[2] > e[3] {
            bull += 1;
            rgb(tok("themebull2"))
        } else if e[0] < e[1] && e[1] < e[2] && e[2] < e[3] {
            bear += 1;
            rgb(tok("themebear2"))
        } else {
            flat += 1;
            rgb(tok("themeneutral"))
        };
        assert_eq!(rgb(colours[i]), want, "bar {i}");
        assert!((25..=26).contains(&(colours[i] & 255)), "transparency 90");
    }
    assert!(bull > 50 && bear > 50 && flat > 50, "{bull} {bear} {flat}");
    // Off, no shade at all.
    let bare = k.run(
        "emaribbon",
        &[
            0.0, 0.0, 10.0, 21.0, 30.0, 50.0, 100.0, 4.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0,
        ],
    );
    assert!(
        bare.fills
            .iter()
            .all(|f| f.color == 0 && f.colors.is_none())
    );
}

#[test]
fn ema_ribbon_on_a_day_s_candles_is_pine_s_of_daily_closes() {
    let close = walk(7 * 300);
    let k = bars_of(hours(300), close.clone());
    let out = k.run("emaribbon", &[1.0, 1_000_001.0]);
    let e1 = &line(&out, "EMA 1").values;
    // Each day's close is its last hour's.
    let daily: Vec<f64> = close.chunks(7).map(|d| d[6]).collect();
    let inner = pine_ema(&daily, 10);
    let outer = pine_ema(&inner, 4);
    for (d, want) in outer.iter().enumerate() {
        let got = e1[d * 7 + 6];
        if want.is_nan() {
            assert!(got.is_nan(), "day {d}");
        } else {
            assert!(
                (got - want).abs() < 1e-9 * want.abs(),
                "day {d}: {got} against {want}"
            );
        }
    }
    // Inside a day, the day before's, closed (Pine's lookahead off on past bars); on the newest
    // bar, the day so far weighed onto the days before it, as on a live bar.
    let (d, h) = (200, 2);
    assert_eq!(e1[d * 7 + h], outer[d - 1]);
    let (a, b) = (2.0 / 11.0, 2.0 / 5.0);
    let short = bars_of(k.time[..d * 7 + h + 1].to_vec(), close[..d * 7 + h + 1].to_vec());
    let now = short.run("emaribbon", &[1.0, 1_000_001.0]);
    let x = close[d * 7 + h];
    let inner_now = a * x + (1.0 - a) * inner[d - 1];
    let want = b * inner_now + (1.0 - b) * outer[d - 1];
    let got = *line(&now, "EMA 1").values.last().unwrap();
    assert!((got - want).abs() < 1e-9 * want, "{got} against {want}");
    assert_eq!(out.title.as_deref(), Some("EMA Ribbon · D"));
}

#[test]
fn rsi_is_wilder_s_by_hand() {
    // Wilder's own example: the first RSI(14) from fifteen closes, and the next ones.
    let close = vec![
        44.34, 44.09, 44.15, 43.61, 44.33, 44.83, 45.10, 45.42, 45.84, 46.08, 45.89, 46.03, 45.61,
        46.28, 46.28, 46.00, 46.03, 46.41, 46.22, 45.64, 46.21,
    ];
    let k = bars_of(days(close.len()), close);
    // No smoothing of the source or the RSI.
    let out = k.run(
        "rsiribbon",
        &[9.0, 14.0, 20.0, 50.0, 0.0, 2.0, 0.0, 2.0, 0.0, 2.0],
    );
    let rsi = &line(&out, "RSI 2").values;
    assert!(rsi[13].is_nan(), "fourteen changes first");
    for (got, want) in rsi[14..].iter().zip([
        70.4641, 66.2496, 66.4809, 69.3469, 66.2947, 57.9150, 62.8807,
    ]) {
        assert!(
            (got + 50.0 - want).abs() < 1e-4,
            "{} against {want}",
            got + 50.0
        );
    }
}

#[test]
fn rsi_ribbon_is_pine_s_and_marks_its_52_week_climaxes() {
    let close = walk(900);
    let k = bars_of(days(900), close.clone());
    let out = k.run("rsiribbon", &[]);
    let src = pine_ema(&close, 2);
    let rsi2 = pine_rsi(&src, 14);
    let rsi2s = pine_ema(&rsi2, 2);
    let norm = |xs: &[f64]| xs.iter().map(|v| v - 50.0).collect::<Vec<_>>();
    close_to(
        "RSI 1",
        &line(&out, "RSI 1").values,
        &norm(&pine_ema(&pine_rsi(&src, 9), 2)),
        1e-9,
    );
    close_to("RSI 2", &line(&out, "RSI 2").values, &norm(&rsi2s), 1e-9);
    close_to(
        "RSI 3",
        &line(&out, "RSI 3").values,
        &norm(&pine_ema(&pine_rsi(&src, 20), 2)),
        1e-9,
    );
    // The EMA of the RSI, not smoothed again (None).
    let ema = norm(&pine_ema(&rsi2, 50));
    close_to("EMA", &line(&out, "EMA").values, &ema, 1e-9);
    assert_eq!(line(&out, "RSI 2 area").style, PlotStyle::Area);
    // The dots: where the smoothed RSI 2 is the highest or lowest of 252 bars, this one's included.
    let (hi, lo) = (
        pine_extreme(&rsi2s, 252, true),
        pine_extreme(&rsi2s, 252, false),
    );
    let dots_high = &line(&out, "52W high").values;
    let dots_low = &line(&out, "52W low").values;
    let mut marked = 0;
    for i in 0..close.len() {
        let (h, l) = (rsi2s[i] == hi[i], rsi2s[i] == lo[i]);
        assert_eq!(!dots_high[i].is_nan(), h, "bar {i}");
        assert_eq!(!dots_low[i].is_nan(), l, "bar {i}");
        if h {
            assert!((dots_high[i] - (rsi2s[i] - 50.0 + 2.5)).abs() < 1e-9);
            marked += 1;
        }
        if l {
            marked += 1;
        }
    }
    assert!(marked > 3, "{marked} climaxes");
    assert!(
        dots_high[..252].iter().all(|v| v.is_nan()),
        "not before 252 bars"
    );
    // A line's colour: bull above 0 and its EMA, bear below both, neutral between.
    let r1 = &line(&out, "RSI 1");
    let c1 = r1.colors.as_ref().expect("bar by bar");
    for i in 300..close.len() {
        let (v, e) = (r1.values[i], ema[i]);
        let want = if v > 0.0 && v > e {
            rgb(tok("themebull2"))
        } else if v < 0.0 && v < e {
            rgb(tok("themebear2"))
        } else {
            rgb(tok("themeneutral"))
        };
        assert_eq!(rgb(c1[i]), want, "bar {i}");
    }
    let fill = out
        .fills
        .iter()
        .find(|f| f.upper == 0)
        .expect("RSI 1 to RSI 2");
    assert_eq!(
        fill.colors.as_ref().map(|c| rgb(c[400])),
        Some(rgb(c1[400])),
        "in RSI 1's colour"
    );
    assert!(
        out.labels.last().is_some_and(|l| l.text == "TF → D"),
        "the timeframe it is worked out on"
    );
}

#[test]
fn rsi_ribbon_on_a_week_s_candles_is_pine_s_of_weekly_closes() {
    let close = walk(5 * 160);
    let k = bars_of(days(5 * 160), close.clone());
    let out = k.run(
        "rsiribbon",
        &[
            9.0, 14.0, 20.0, 50.0, 0.0, 2.0, 0.0, 2.0, 0.0, 2.0, f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN,
            f64::NAN, f64::NAN, f64::NAN, 1.0, f64::NAN, f64::NAN, 5.0, -5.0, 20.0, -20.0, 2_000_001.0,
        ],
    );
    let weekly: Vec<f64> = close.chunks(5).map(|w| w[4]).collect();
    let want = pine_rsi(&weekly, 14);
    let rsi = &line(&out, "RSI 2").values;
    // On a week's last day, that week's; on the days before it, the week before's.
    for (w, want) in want.iter().enumerate().filter(|(_, v)| !v.is_nan()) {
        if (w + 1) * 5 + 3 < close.len() - 1 {
            assert_eq!(rsi[w * 5 + 4], rsi[(w + 1) * 5 + 3]);
        }
        let got = rsi[w * 5 + 4] + 50.0;
        assert!(
            (got - want).abs() < 1e-9 * want.max(1.0),
            "week {w}: {got} against {want}"
        );
    }
    assert!(out.labels.last().is_some_and(|l| l.text == "TF → W"));
}

#[test]
fn dpz_holds_each_bearish_turn_s_zone_and_colours_the_candles() {
    let close = walk(600);
    let k = bars_of(days(600), close.clone());
    let out = k.run("dpz", &[]);
    let (ema20, ema21, rsi9, rsi14) = (
        pine_ema(&close, 20),
        pine_ema(&close, 21),
        pine_rsi(&close, 9),
        pine_rsi(&close, 14),
    );
    let (mut zone_high, mut zone_low, mut turns) = (f64::NAN, f64::NAN, 0);
    let bars = out.bar_colors.as_ref().expect("candles coloured");
    let fill = out.fills[0].colors.as_ref().expect("a shade a bar");
    for i in 0..close.len() {
        let before = i > 0 && close[i - 1] < ema20[i - 1] && rsi9[i - 1] < 50.0;
        if close[i] < ema20[i] && rsi9[i] < 50.0 && !before {
            (zone_high, zone_low) = (k.high[i], k.low[i]);
            turns += 1;
        }
        let high = line(&out, "DPZ High line").values[i];
        assert!(
            high == zone_high || (high.is_nan() && zone_high.is_nan()),
            "bar {i}"
        );
        let low = line(&out, "DPZ Low line").values[i];
        assert!(
            low == zone_low || (low.is_nan() && zone_low.is_nan()),
            "bar {i}"
        );
        let candle = if rsi14[i] > 50.0 && close[i] > ema21[i] {
            rgb(tok("themebull2"))
        } else if rsi14[i] < 50.0 && close[i] < ema21[i] {
            rgb(tok("themebear2"))
        } else {
            0
        };
        assert_eq!(rgb(bars[i]), candle, "bar {i}");
        assert_eq!(
            rgb(fill[i]),
            if close[i] > zone_high {
                rgb(tok("themebull2"))
            } else {
                rgb(tok("themebear2"))
            },
            "bar {i}"
        );
        assert_eq!(fill[i] & 255, 77, "transparency 70");
    }
    assert!(turns > 5, "{turns} turns");
    let n = close.len() - 1;
    assert_eq!(cell_text(&out, 0, 0), "RSI");
    assert_eq!(cell_text(&out, 1, 0), format!("{}", rsi14[n].round()));
    // A day's chart: each bar a session of its own, its VWAP its close; the change from the day before.
    assert_eq!(cell_text(&out, 1, 1), format!("{}", close[n].round()));
    let change = (close[n] / close[n - 1] - 1.0) * 100.0;
    assert_eq!(
        cell_text(&out, 1, 2),
        format!("{}{:.2}%", if change > 0.0 { "+" } else { "" }, change)
    );
    assert_eq!(cell_text(&out, 1, 3), format!("{:.2}", zone_high));
    assert_eq!(cell_text(&out, 1, 4), format!("{:.2}", zone_low));
}

#[test]
fn dpz_s_vwap_starts_again_each_session() {
    let close = walk(7 * 40);
    let k = bars_of(hours(40), close.clone());
    let out = k.run("dpz", &[]);
    let last_day = close.len() - 7..close.len();
    let (pv, v) = last_day.clone().fold((0.0, 0.0), |(pv, v), i| {
        (pv + close[i] * k.volume[i], v + k.volume[i])
    });
    assert_eq!(cell_text(&out, 1, 1), format!("{}", (pv / v).round()));
    // The change from the day before's close, the last hour of that day.
    let change = (close[close.len() - 1] / close[close.len() - 8] - 1.0) * 100.0;
    assert_eq!(
        cell_text(&out, 1, 2),
        format!("{}{:.2}%", if change > 0.0 { "+" } else { "" }, change)
    );
}

#[test]
fn trend_strength_is_pine_s_slopes_with_its_state_and_climaxes() {
    let close = walk(900);
    let k = bars_of(days(900), close.clone());
    let out = k.run("trendstrength", &[]);
    let smooth: Vec<Vec<f64>> = [21, 30, 50, 100]
        .iter()
        .map(|len| {
            let e = pine_ema(&close, *len);
            let norm: Vec<f64> = (0..e.len())
                .map(|i| {
                    if i == 0 {
                        f64::NAN
                    } else {
                        (e[i] - e[i - 1]) / e[i] * 100.0
                    }
                })
                .collect();
            pine_ema(&norm, 5)
        })
        .collect();
    let bulls = ["themebull1", "themebull2", "themebull3", "themebull4"].map(|t| rgb(tok(t)));
    let bears = ["themebear1", "themebear2", "themebear3", "themebear4"].map(|t| rgb(tok(t)));
    for (k, s) in smooth.iter().enumerate() {
        let p = line(&out, &format!("EMA {}", k + 1));
        close_to(&p.title, &p.values, s, 1e-9);
        assert_eq!(p.style, PlotStyle::Area);
        let c = p.colors.as_ref().expect("by its sign");
        for i in 200..close.len() {
            assert_eq!(
                rgb(c[i]),
                if s[i] >= 0.0 { bulls[k] } else { bears[k] },
                "{} bar {i}",
                p.title
            );
        }
    }
    let avg: Vec<f64> = (0..close.len())
        .map(|i| smooth.iter().map(|s| s[i]).sum::<f64>() / 4.0)
        .collect();
    let (hi, lo) = (
        pine_extreme(&avg, 252, true),
        pine_extreme(&avg, 252, false),
    );
    let dots = &line(&out, "52W high").values;
    let mut marked = 0;
    for i in 0..close.len() {
        assert_eq!(!dots[i].is_nan(), avg[i] == hi[i], "bar {i}");
        assert_eq!(
            !line(&out, "52W low").values[i].is_nan(),
            avg[i] == lo[i],
            "bar {i}"
        );
        marked += usize::from(avg[i] == hi[i]) + usize::from(avg[i] == lo[i]);
    }
    assert!(marked > 3);
    // The EMA of the average slope, a line over the areas in the theme's foreground, as RSI Ribbon's of its RSI.
    let ema = line(&out, "EMA");
    close_to("EMA", &ema.values, &plain_ema(&avg, 50), 1e-9);
    assert_eq!((ema.style, ema.color.map(rgb), ema.width), (PlotStyle::Line, Some(rgb(tok("themefore"))), 2.0));
    let at = |t: &str| out.plots.iter().position(|p| p.title == t).unwrap();
    assert!(at("EMA") > at("EMA 4") && at("EMA") < at("52W high"), "drawn over the areas, under the dots");
    // Its settings after the timeframe, so a chart saved before them takes their defaults.
    let names: Vec<String> = describe(src("trendstrength")).unwrap().inputs.into_iter().map(|i| i.name).collect();
    assert_eq!(names[8..], ["resolution", "ema_len", "ema_smooth_type", "ema_smooth_len", "show_ema", "ema_color"]);
    // Smoothed again by an SMA of 3, and taken away.
    let nan = f64::NAN;
    let sma = k.run("trendstrength", &[21.0, 30.0, 50.0, 100.0, 5.0, 1.0, nan, nan, 0.0, 20.0, 2.0, 3.0, 1.0]);
    let e20 = plain_ema(&avg, 20);
    let want: Vec<f64> = (0..e20.len()).map(|i| if i < 2 { nan } else { (e20[i] + e20[i - 1] + e20[i - 2]) / 3.0 }).collect();
    close_to("EMA smoothed", &line(&sma, "EMA").values, &want, 1e-9);
    let off = k.run("trendstrength", &[21.0, 30.0, 50.0, 100.0, 5.0, 1.0, nan, nan, 0.0, 50.0, 0.0, 2.0, 0.0]);
    assert!(line(&off, "EMA").values.iter().all(|v| v.is_nan()), "Show EMA off");
    assert!(line(&off, "EMA 1").values.iter().zip(&line(&out, "EMA 1").values).all(|(a, b)| a.to_bits() == b.to_bits()));
    // The state on the last fifth bar, as Pine's table is set.
    let n = close.len() - 1;
    let at = n - n % 5;
    let delta = avg[at]
        - if avg[at - 1].is_nan() {
            0.0
        } else {
            avg[at - 1]
        };
    let want = match (avg[at] >= 0.0, delta >= 0.0) {
        (true, true) => "Bullish Momentum Accelerating",
        (true, false) => "Bullish Momentum Fading",
        (false, true) => "Bearish Momentum Weakening",
        (false, false) => "Bearish Momentum Strengthening",
    };
    assert_eq!(cell_text(&out, 0, 0), want);
    // Six alerts: the 52-week climaxes where the dots are, and a change of state each.
    assert_eq!(out.alerts.len(), 6);
    let hits = |k: usize| {
        out.marks[out.alerts[k].mark]
            .hits
            .iter()
            .filter(|h| **h)
            .count()
    };
    assert_eq!(hits(0) + hits(1), marked);
    assert!((2..6).all(|k| hits(k) > 0));
}

#[test]
fn trend_strength_on_a_week_s_candles_is_trend_strength_run_on_weekly_candles() {
    // 800 weeks of days, the newest a Friday: the newest bar's week is closed.
    let close = walk(5 * 800);
    let k = bars_of(days(5 * 800), close.clone());
    let w = [21.0, 30.0, 50.0, 100.0, 5.0, 1.0, f64::NAN, f64::NAN, 2_000_001.0];
    let out = k.run("trendstrength", &w);
    // The same script on the weeks' own candles, the chart's timeframe.
    let weekly = bars_of(
        (0..800).map(|i| MONDAY + i as f64 * 7.0 * DAY).collect(),
        close.chunks(5).map(|d| d[4]).collect(),
    );
    let on_weeks = weekly.run("trendstrength", &[]);
    assert_eq!(out.title.as_deref(), Some("Trend Strength · W"));
    let n = close.len();
    for t in ["EMA 1", "EMA 2", "EMA 3", "EMA 4", "EMA"] {
        let (day, week) = (&line(&out, t).values, &line(&on_weeks, t).values);
        for (i, got) in day.iter().enumerate() {
            // Lookahead off: a week's value from its last day, the week before's until then.
            let want = if i % 5 == 4 { week[i / 5] } else if i >= 5 { week[i / 5 - 1] } else { f64::NAN };
            assert!(
                (got.is_nan() && want.is_nan()) || (got - want).abs() <= 1e-12 * want.abs().max(1.0),
                "{t} day {i}: {got} against the week's {want}"
            );
        }
        assert_eq!(
            line(&out, t).colors.as_ref().map(|c| c[n - 1]),
            line(&on_weeks, t).colors.as_ref().map(|c| c[799]),
            "{t}: the newest bar in the week's colour"
        );
    }
    // A dot and an alert once a week, on the day the week's value first shows: its last.
    let mut marked = 0;
    for t in ["52W high", "52W low"] {
        let (day, week) = (&line(&out, t).values, &line(&on_weeks, t).values);
        for (i, got) in day.iter().enumerate() {
            let want = if i % 5 == 4 { week[i / 5] } else { f64::NAN };
            assert!(
                (got.is_nan() && want.is_nan()) || (got - want).abs() <= 1e-12 * want.abs().max(1.0),
                "{t} day {i}: {got} against the week's {want}"
            );
            marked += usize::from(!got.is_nan());
        }
    }
    assert!(marked > 3, "some 52-week climaxes");
    let hits = |o: &Output, k: usize| -> Vec<usize> {
        o.marks[o.alerts[k].mark].hits.iter().enumerate().filter(|(_, h)| **h).map(|(i, _)| i).collect()
    };
    for a in 0..6 {
        let on_days = hits(&out, a);
        let want: Vec<usize> = hits(&on_weeks, a).iter().map(|w| w * 5 + 4).filter(|i| *i > 4).collect();
        assert_eq!(on_days.into_iter().filter(|i| *i > 4).collect::<Vec<_>>(), want, "alert {a}: on each week's last day");
    }
    assert!((2..6).all(|a| !hits(&out, a).is_empty()));
    // The state in the corner: the weeks' own, set on every fifth week.
    assert_eq!(cell_text(&out, 0, 0), cell_text(&on_weeks, 0, 0));
    // On the chart's own timeframe, as before: a day's run is unchanged by the setting at its default.
    let plain = k.run("trendstrength", &[]);
    let chart = k.run("trendstrength", &[21.0, 30.0, 50.0, 100.0, 5.0, 1.0, f64::NAN, f64::NAN, 0.0]);
    assert_eq!(line(&plain, "EMA 4").values.len(), line(&chart, "EMA 4").values.len());
    assert!(line(&plain, "EMA 4").values.iter().zip(&line(&chart, "EMA 4").values).all(|(a, b)| a.to_bits() == b.to_bits()));
    assert_eq!(plain.title.as_deref(), Some("Trend Strength"));
}

#[test]
fn trend_strength_takes_the_theme_s_ramps_and_its_box_reads_on_any() {
    // No Dark and Light setting: the theme's ramps are pale to deep on a dark chart, deep to pale on a light one.
    let d = describe(src("trendstrength")).unwrap();
    assert_eq!(d.inputs[0].name, "ema1_len");
    let k = bars_of(days(400), walk(400));
    let out = k.run("trendstrength", &[]);
    let cell = &out.table.as_ref().unwrap().cells[0];
    assert_eq!(cell.color, 0, "its text whichever of dark and light reads on its box");
    assert!([1, 2].contains(&cell.background) || cell.background >> 16 == 1, "the theme's up or down: {:x}", cell.background);
}

#[test]
fn an_area_and_a_fill_coloured_bar_by_bar() {
    let k = bars_of(days(10), (0..10).map(|i| 100.0 + i as f64).collect());
    let bars = Bars {
        time: &k.time,
        open: &k.open,
        high: &k.high,
        low: &k.low,
        close: &k.close,
        volume: &k.volume,
        buy: &[],
        others: &[],
    };
    let out = run("plot(close - 104, \"A\", close > 104 ? blue : red, 2, area)\nplot(close, \"B\", na)\nplot(open, \"C\", na)\nfill(\"B\", \"C\", close > 104 ? alpha(blue, 0.5) : na)\nfill(\"B\", \"C\", alpha(red, 0.2))", &[], &bars, 2).unwrap();
    assert_eq!(out.plots[0].style, PlotStyle::Area);
    assert_eq!(
        out.fills[0].colors.as_ref().map(|c| (c[0], c[9])),
        Some((0, 0x2962_ff80))
    );
    assert_eq!(
        (out.fills[0].color, out.fills[1].colors.as_ref()),
        (0, None),
        "the same on every bar: one colour"
    );
    assert_eq!(out.fills[1].color, 0xff4d_5f33);
}

#[test]
fn each_runs_within_its_steps_on_a_long_chart() {
    let n = 20_000;
    let k = bars_of(
        (0..n)
            .map(|i| MONDAY + 225.0 * MINUTE + i as f64 * MINUTE)
            .collect(),
        walk(n),
    );
    for (name, _) in SOURCES {
        k.run(name, &[]);
    }
    // A day's chart with every custom timeframe on.
    let d = bars_of(days(5_000), walk(5_000));
    d.run("emaribbon", &[1.0, 2.0]);
    d.run("dpz", &[3.0]);
    d.run("trendstrength", &[21.0, 30.0, 50.0, 100.0, 5.0, 1.0, f64::NAN, f64::NAN, 2_000_001.0]);
    // Trend Strength's alerts, as the server weighs one at a close over a year and more of bars.
    let bars = Bars {
        time: &d.time,
        open: &d.open,
        high: &d.high,
        low: &d.low,
        close: &d.close,
        volume: &d.volume,
        buy: &[],
        others: &[],
    };
    run_alerts(src("trendstrength"), &[], &bars, 2, ALERT_STEPS).expect("within an alert's steps");
}
