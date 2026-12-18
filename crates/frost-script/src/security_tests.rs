//! `security(timeframe, value)`: Pine's `request.security(syminfo.tickerid, tf, value)` with
//! `lookahead_off`, on NSE's calendar: intraday candles from 09:15 IST, days by the trading
//! date, weeks from Monday, months by the calendar; a chart bar shows the last candle closed
//! by it, the newest bar the candle forming.
use super::*;

const DAY: f64 = 86_400_000.0;
const MINUTE: f64 = 60_000.0;
/// Monday 4 January 2027, 00:00 UTC.
const MONDAY: f64 = 1_798_934_400_000.0 + DAY;
/// 09:15 IST, as ms after UTC midnight.
const OPEN: f64 = 225.0 * MINUTE;

struct Owned {
    time: Vec<f64>,
    open: Vec<f64>,
    high: Vec<f64>,
    low: Vec<f64>,
    close: Vec<f64>,
    volume: Vec<f64>,
}

impl Owned {
    fn of(time: Vec<f64>, close: Vec<f64>) -> Self {
        let n = close.len();
        let open: Vec<f64> = (0..n).map(|i| if i == 0 { close[0] } else { close[i - 1] }).collect();
        let high = (0..n).map(|i| open[i].max(close[i]) + 1.0 + (i % 3) as f64).collect();
        let low = (0..n).map(|i| open[i].min(close[i]) - 1.0 - (i % 4) as f64).collect();
        let volume = (0..n).map(|i| 100.0 + i as f64).collect();
        Owned { time, open, high, low, close, volume }
    }

    fn bars<'a>(&'a self, others: &'a [Other<'a>]) -> Bars<'a> {
        Bars { time: &self.time, open: &self.open, high: &self.high, low: &self.low, close: &self.close, volume: &self.volume, buy: &[], others }
    }

    fn run(&self, src: &str) -> Output {
        run(src, &[], &self.bars(&[]), 2).unwrap_or_else(|e| panic!("{e}"))
    }
}

fn walk(n: usize) -> Vec<f64> {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut price = 500.0;
    (0..n)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            price = (price + ((seed % 10_000) as f64 / 10_000.0 - 0.48) * 12.0).max(20.0);
            price
        })
        .collect()
}

fn is_weekday(t: f64) -> bool {
    ((t / DAY) as i64 + 3) % 7 < 5
}

/// Weekdays from MONDAY, but `holidays` (days after MONDAY).
fn days(n: usize, holidays: &[i64]) -> Vec<f64> {
    (0..).map(|d: i64| (d, MONDAY + d as f64 * DAY)).filter(|(d, t)| is_weekday(*t) && !holidays.contains(d)).map(|(_, t)| t).take(n).collect()
}

/// NSE's 5-minute bars, 09:15 to 15:25 IST (75 a day), on these days.
fn five_minutes(days: &[f64]) -> Vec<f64> {
    days.iter().flat_map(|d| (0..75).map(move |k| d + OPEN + k as f64 * 5.0 * MINUTE)).collect()
}

fn plot<'a>(out: &'a Output, title: &str) -> &'a [f64] {
    &out.plots.iter().find(|p| p.title == title).unwrap_or_else(|| panic!("no {title}")).values
}

fn same(a: f64, b: f64) -> bool {
    (a.is_nan() && b.is_nan()) || (a - b).abs() < 1e-9 * (1.0 + b.abs())
}

/// Pine's ta.ema, seeded with the average of the first `len`.
fn pine_ema(xs: &[f64], len: usize) -> Vec<f64> {
    let a = 2.0 / (len as f64 + 1.0);
    let mut out = vec![f64::NAN; xs.len()];
    let mut prev = f64::NAN;
    for i in 0..xs.len() {
        if i + 1 == len {
            prev = xs[..len].iter().sum::<f64>() / len as f64;
        } else if i + 1 > len {
            prev = a * xs[i] + (1.0 - a) * prev;
        }
        out[i] = prev;
    }
    out
}

/// Pine's ta.rsi: Wilder's averages of the rises and falls, seeded with their first `len`.
fn pine_rsi(xs: &[f64], len: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; xs.len()];
    let (mut up, mut down) = (0.0, 0.0);
    for i in 1..xs.len() {
        let d = xs[i] - xs[i - 1];
        let (u, w) = (d.max(0.0), (-d).max(0.0));
        if i < len {
            up += u;
            down += w;
            continue;
        }
        if i == len {
            up = (up + u) / len as f64;
            down = (down + w) / len as f64;
        } else {
            up = (up * (len as f64 - 1.0) + u) / len as f64;
            down = (down * (len as f64 - 1.0) + w) / len as f64;
        }
        out[i] = if down == 0.0 { 100.0 } else { 100.0 - 100.0 / (1.0 + up / down) };
    }
    out
}

#[test]
fn an_hour_of_nse_five_minute_bars_runs_from_09_15_and_the_last_is_cut_at_15_30() {
    let time = five_minutes(&days(2, &[]));
    let bars = Owned::of(time.clone(), walk(time.len()));
    let out = bars.run("plot(security(\"60\", time), \"start\")\nplot(security(\"60\", volume), \"volume\")\nplot(security(\"1h\", close), \"close\")");
    let (start, volume, close) = (plot(&out, "start"), plot(&out, "volume"), plot(&out, "close"));
    let ist = |i: usize| ((time[i] + 330.0 * MINUTE) % DAY / MINUTE) as i64;
    let at = |i: usize| ((start[i] + 330.0 * MINUTE) % DAY / MINUTE) as i64;
    // Each hour's last bar (10:10, 11:10 … 15:10, and 15:25) shows that hour; its open at 09:15, 10:15 … 15:15.
    let mut ends = Vec::new();
    for i in 0..time.len() - 1 {
        let last = i + 1 == time.len() || ist(i + 1) == 9 * 60 + 15 || (ist(i + 1) - 15).rem_euclid(60) == 0;
        if last {
            ends.push(i);
            assert_eq!(ist(i) - at(i), if ist(i) == 15 * 60 + 25 { 10 } else { 55 }, "bar at {}:{:02}", ist(i) / 60, ist(i) % 60);
        }
    }
    assert_eq!(ends.len(), 13, "seven hours a day, the first day's and six of the second's closed before its last bar");
    let first: Vec<i64> = ends[..7].iter().map(|i| at(*i)).collect();
    assert_eq!(first, [555, 615, 675, 735, 795, 855, 915], "09:15, 10:15, 11:15, 12:15, 13:15, 14:15, 15:15");
    // 15:15 to 15:30: three bars, 15:15, 15:20 and 15:25.
    let cut = ends[6];
    assert_eq!(volume[cut], bars.volume[cut - 2..=cut].iter().sum::<f64>());
    assert_eq!(volume[ends[0]], bars.volume[..12].iter().sum::<f64>(), "09:15 to 10:15: twelve bars");
    // Before an hour's last bar, the hour before's close: on the first day's 10:15 bar, 09:15's.
    assert_eq!(close[12], bars.close[11]);
    assert_eq!(close[13], bars.close[11]);
    assert!(close[..11].iter().all(|v| v.is_nan()), "no hour closed yet");
}

#[test]
fn weeks_start_monday_and_months_by_the_calendar_whatever_the_holidays() {
    // A holiday on Monday 11 January (day 7), and on Friday 29 January (day 25), the month's last weekday.
    let time = days(60, &[7, 25]);
    let close = walk(time.len());
    let bars = Owned::of(time.clone(), close.clone());
    let out = bars.run("plot(security(\"W\", close), \"week\")\nplot(security(\"M\", close), \"month\")\nplot(security(\"W\", time), \"weekstart\")");
    let (week, month, start) = (plot(&out, "week"), plot(&out, "month"), plot(&out, "weekstart"));
    let n = time.len();
    let wk = |t: f64| ((t / DAY) as i64 - 4).div_euclid(7);
    for i in 0..n - 1 {
        let last = wk(time[i + 1]) != wk(time[i]);
        if last {
            assert_eq!(week[i], close[i], "a week's last day shows its own close");
            assert_eq!(start[i], MONDAY + (wk(time[i]) - wk(MONDAY)) as f64 * 7.0 * DAY, "its week opens on Monday, holiday or not");
        } else {
            let before = (0..i).rev().find(|j| wk(time[*j]) != wk(time[i]));
            let want = before.map_or(f64::NAN, |j| close[j]);
            assert!(same(week[i], want), "day {i}: the week before's close, {want}, not {}", week[i]);
        }
    }
    // The second week starts on Tuesday 12 January; it shows the first week's close until Friday.
    let tuesday = time.iter().position(|t| *t == MONDAY + 8.0 * DAY).unwrap();
    assert_eq!(week[tuesday], close[tuesday - 1]);
    // January's last trading day is Thursday 28th: it shows January's close; February's days, January's.
    let thursday = time.iter().position(|t| *t == MONDAY + 24.0 * DAY).unwrap();
    assert_eq!(month[thursday], close[thursday]);
    assert!(month[..thursday].iter().all(|v| v.is_nan()));
    assert_eq!(month[thursday + 1], close[thursday], "1 February");
    assert!(time[thursday + 1] == MONDAY + 28.0 * DAY);
}

#[test]
fn the_newest_bar_shows_the_candle_forming() {
    // Two weeks and Wednesday of a third: Monday and Tuesday show the second week's close, Wednesday, the newest, its own so far.
    let time = days(13, &[]);
    let close = walk(13);
    let bars = Owned::of(time, close.clone());
    let out = bars.run("plot(security(\"W\", close), \"week\")\nplot(security(\"W\", high), \"high\")");
    let week = plot(&out, "week");
    assert_eq!(week[10], close[9]);
    assert_eq!(week[11], close[9]);
    assert_eq!(week[12], close[12], "the week forming, so far");
    assert_eq!(plot(&out, "high")[12], bars.high[10..=12].iter().copied().fold(f64::MIN, f64::max));
}

#[test]
fn ema_and_rsi_on_weekly_candles_are_pine_s() {
    let time = days(400, &[3, 40, 41, 117, 200]);
    let close = walk(time.len());
    let bars = Owned::of(time.clone(), close.clone());
    let out = bars.run("plot(security(\"W\", ema(close, 10)), \"ema\")\nplot(security(\"W\", rsi(close, 14)), \"rsi\")");
    // The weekly candles' closes, by hand.
    let wk = |t: f64| ((t / DAY) as i64 - 4).div_euclid(7);
    let mut closes = Vec::new();
    let mut of = Vec::new();
    for i in 0..time.len() {
        if i > 0 && wk(time[i]) == wk(time[i - 1]) {
            *closes.last_mut().unwrap() = close[i];
        } else {
            closes.push(close[i]);
        }
        of.push(closes.len() - 1);
    }
    let (ema, rsi) = (pine_ema(&closes, 10), pine_rsi(&closes, 14));
    let n = time.len();
    for i in 0..n {
        let last = i + 1 == n || of[i + 1] != of[i];
        let g = if last { Some(of[i]) } else { of[i].checked_sub(1) };
        let (we, wr) = g.map_or((f64::NAN, f64::NAN), |g| (ema[g], rsi[g]));
        assert!(same(plot(&out, "ema")[i], we), "bar {i}: ema {} not {we}", plot(&out, "ema")[i]);
        assert!(same(plot(&out, "rsi")[i], wr), "bar {i}: rsi {} not {wr}", plot(&out, "rsi")[i]);
    }
    assert!(plot(&out, "rsi")[n - 1].is_finite());
}

#[test]
fn the_page_s_candles_are_taken_over_the_chart_s_and_asked_for() {
    let time = five_minutes(&days(3, &[]));
    let close = walk(time.len());
    let bars = Owned::of(time.clone(), close);
    let src = "plot(security(\"D\", close), \"day\")";
    let out = bars.run(src);
    assert_eq!(out.wanted, ["frame:1d"], "the day's own candles asked for");
    // The exchange's days: the first two closed at their closing price, not the last trade.
    let days = days(3, &[]);
    let t = [days[0], days[1], f64::NAN];
    let official = [111.0, 222.0, f64::NAN];
    let o = [100.0, 200.0, f64::NAN];
    let v = [1.0, 2.0, f64::NAN];
    let given = [Other { market: "frame:1d", open: &o, high: &official, low: &o, close: &official, volume: &v, buy: &t }];
    let out = run(src, &[], &bars.bars(&given), 2).unwrap();
    assert_eq!(out.read, ["frame:1d"]);
    let day = plot(&out, "day");
    assert_eq!(day[74], 111.0, "the first day's last bar: its official close");
    assert_eq!(day[75], 111.0);
    assert_eq!(day[149], 222.0);
    assert_eq!(day[time.len() - 1], bars.close[time.len() - 1], "today, forming, from the chart's bars");
    assert_eq!(day[time.len() - 2], 222.0);
}

#[test]
fn a_shorter_timeframe_is_the_chart_s_own_with_a_note() {
    let time = days(30, &[]);
    let bars = Owned::of(time, walk(30));
    let out = bars.run("plot(security(\"60\", ema(close, 3)), \"e\")\nplot(ema(close, 3), \"own\")\nplot(security(\"D\", close[1]), \"d\")");
    assert!(plot(&out, "e").iter().zip(plot(&out, "own")).all(|(a, b)| same(*a, *b)));
    assert_eq!(plot(&out, "d")[5], bars.close[4], "the chart's own timeframe: as any value is");
    assert_eq!(out.notes, ["1h is shorter than the chart's timeframe: worked out on the chart's own bars"]);
    assert!(out.wanted.is_empty());
}

#[test]
fn a_timeframe_setting_reads_as_its_text() {
    let time = days(30, &[]);
    let bars = Owned::of(time, walk(30));
    let src = "input tf = timeframe(\"D\") \"Timeframe\"\ntitle(\"x \" + tf)\nplot(security(tf, close), \"c\")";
    let d = describe(src).unwrap();
    assert_eq!(d.inputs[0].kind, InputKind::Timeframe);
    assert_eq!(d.inputs[0].default, 1_000_001.0);
    let out = run(src, &[2_000_001.0], &bars.bars(&[]), 2).unwrap();
    assert_eq!(out.title.as_deref(), Some("x W"));
    let out = run(src, &[0.0], &bars.bars(&[]), 2).unwrap();
    assert_eq!(out.title.as_deref(), Some("x "));
    assert!(plot(&out, "c").iter().zip(&bars.close).all(|(a, b)| same(*a, *b)));
}

#[test]
fn security_works_from_its_own_values_alone() {
    let err = |src: &str| describe(src).unwrap_err().message;
    assert!(err("x = close * 2\nplot(security(\"D\", x), \"a\")").contains("worked out on the chart's bars"));
    assert!(err("plot(security(\"D\", close(\"bybit-perp\")), \"a\")").contains("inside security"));
    assert!(err("plot(security(\"D\", security(\"W\", close)), \"a\")").contains("one timeframe at a time"));
    assert!(err("plot(security(\"1y\", close), \"a\")").contains("not a timeframe"));
    // A function's own state, worked out over the candles.
    let src = "input len = 3\nfn twice(v) {\n  state n = 0\n  n = n + 1\n  return v * 2 + n * 0\n}\nplot(security(\"W\", twice(sma(close, len))), \"a\")";
    assert!(describe(src).is_ok());
}
