//! Pocket Pivot Volume (sources/ppv.frost) on small hand-made daily bars: which
//! bar takes which colour, the highest-volume labels, Bull Snort, dry volume, the
//! table's up/down ratio and the projected volume of a live session.
use super::*;
use crate::compile::theme_ink_named;

const DAY: f64 = 86_400_000.0;
/// Monday 5 January 2026, 00:00 UTC.
const START: f64 = 1_767_571_200_000.0;

fn src() -> &'static str {
    include_str!("../sources/ppv.frost")
}

fn ink(name: &str) -> u32 {
    theme_ink_named(name).unwrap_or_else(|| panic!("no theme colour {name}"))
}

/// A theme colour at an opacity, as `alpha(…)` makes it.
fn faded(name: &str, opacity: f64) -> u32 {
    (ink(name) & !255) | (opacity * 255.0).round() as u32
}

/// The settings by name, every other at its default.
fn settings(set: &[(&str, f64)]) -> Vec<f64> {
    let d = describe(src()).unwrap();
    for (name, _) in set {
        assert!(d.inputs.iter().any(|i| i.name == *name), "no setting {name}");
    }
    d.inputs.iter().map(|i| set.iter().find(|(n, _)| *n == i.name).map_or(f64::NAN, |(_, v)| *v)).collect()
}

/// Daily bars from closes and volumes: each opens at the close before, its range a little wider.
struct Days {
    time: Vec<f64>,
    open: Vec<f64>,
    high: Vec<f64>,
    low: Vec<f64>,
    close: Vec<f64>,
    volume: Vec<f64>,
}

fn days(closes: &[f64], volumes: &[f64], step: f64) -> Days {
    let open: Vec<f64> = closes.iter().enumerate().map(|(i, c)| if i == 0 { *c } else { closes[i - 1] }).collect();
    Days {
        time: (0..closes.len()).map(|i| START + i as f64 * step).collect(),
        high: closes.iter().zip(&open).map(|(c, o)| c.max(*o) + 1.0).collect(),
        low: closes.iter().zip(&open).map(|(c, o)| c.min(*o) - 1.0).collect(),
        open,
        close: closes.to_vec(),
        volume: volumes.to_vec(),
    }
}

fn go(d: &Days, inputs: &[f64], others: &[Other]) -> Output {
    let bars = Bars { time: &d.time, open: &d.open, high: &d.high, low: &d.low, close: &d.close, volume: &d.volume, buy: &[], others };
    run(src(), inputs, &bars, 2).unwrap_or_else(|e| panic!("{e}"))
}

fn colours(out: &Output) -> Vec<u32> {
    out.plots.iter().find(|p| p.title == "Volume").unwrap().colors.clone().expect("coloured a bar each")
}

/// Milliseconds into a UTC day of a time in Mumbai: `ist(10.0, 52.5)` is 10:52:30 IST.
fn ist(h: f64, m: f64) -> f64 {
    ((h * 60.0 + m) - 330.0) * 60_000.0
}

/// The page's clock as it gives it: the time now on the newest bar alone.
fn clock(n: usize, now: f64) -> Vec<f64> {
    let mut c = vec![f64::NAN; n];
    c[n - 1] = now;
    c
}

fn noise() -> u32 {
    faded("themeneutral", 0.55)
}

/// Up and down alternating around 100, every volume 1,000: then the day to test.
fn base(n: usize) -> (Vec<f64>, Vec<f64>) {
    let closes = (0..n).map(|i| if i % 2 == 0 { 100.0 } else { 99.0 }).collect();
    (closes, vec![1_000.0; n])
}

#[test]
fn it_reads_as_a_built_in_with_its_settings_in_plain_words() {
    let d = describe(src()).unwrap_or_else(|e| panic!("{e}"));
    assert!(d.own_pane && !d.band && d.draws && !d.strategy, "in a pane of its own unless asked for the price chart");
    assert!(d.inputs.len() <= MAX_INPUTS);
    assert!(d.inputs.iter().all(|i| i.label.len() <= MAX_TITLE));
    // Settings are saved by place: the newest last, after Show on.
    let names: Vec<&str> = d.inputs.iter().map(|i| i.name.as_str()).collect();
    let at = names.iter().position(|n| *n == "showOn").unwrap();
    assert_eq!(names[at..at + 2], ["showOn", "spikes"]);
    // Then the marks and bar colours, the Style tab's, all after them.
    assert!(d.inputs[at + 2..].iter().all(|i| matches!(i.kind, InputKind::Mark | InputKind::Paint)));
    // Two stand where ticks were, so a tick saved there reads as the mark on or off.
    assert_eq!((names[5], d.inputs[5].kind), ("lowQInk", InputKind::Mark));
    assert_eq!((names[12], d.inputs[12].kind), ("snortInk", InputKind::Mark));
    assert_eq!(d.inputs[6].options, ["Latest only", "All"]);
}

/// Each mark and bar colour turned off in the Style tab, or given a colour of the reader's own.
#[test]
fn each_mark_and_bar_colour_follows_its_style_setting() {
    // A Bull Snort on the last day (3 × the average, closing at its high and up) that is also its HVE.
    let (mut c, mut v) = base(60);
    c[59] = 103.0;
    v[59] = 9_000.0;
    let d = days(&c, &v, DAY);
    let snorts = |o: &Output| o.labels.iter().filter(|l| l.text.contains("Bull Snort")).map(|l| l.color).collect::<Vec<_>>();
    let hves = |o: &Output| o.labels.iter().filter(|l| l.text.contains("HVE")).count();
    let out = go(&d, &settings(&[]), &[]);
    assert_eq!(snorts(&out), [ink("themespark")]);
    assert_eq!(hves(&out), 1);
    // A colour of one's own for Bull Snort; HVE off; the pocket pivot bar's colour off falls to the next that fits.
    let mine = f64::from(0x12_34_56_ffu32);
    let pivot = colours(&out)[59];
    let out = go(&d, &settings(&[("snortInk", mine), ("hveInk", off_value(ink("themehigh") as f64))]), &[]);
    assert_eq!(snorts(&out), [0x12_34_56_ff]);
    assert_eq!(hves(&out), 0);
    assert_eq!(pivot, ink("themesignal"));
    let out = go(&d, &settings(&[("pivotInk", 0.0)]), &[]);
    assert_eq!(colours(&out)[59], ink("themebull2"), "above average and up, once the pivot's colour is off");
    let out = go(&d, &settings(&[("otherInk", f64::from(0xaabb_ccffu32))]), &[]);
    assert_eq!(colours(&out)[10], 0xaabb_ccff, "every other bar in the colour picked");
}

#[test]
fn tall_spikes_are_clipped_by_default_and_shown_whole_when_asked() {
    let (c, v) = base(30);
    let d = days(&c, &v, DAY);
    assert!(go(&d, &settings(&[]), &[]).clip, "clipped unless asked");
    assert!(!go(&d, &settings(&[("spikes", 1.0)]), &[]).clip, "Show whole");
    // Either way, the bars and the labels keep the whole volume: only the scale is cut.
    let mut v = v;
    v[29] = 30_000.0;
    let d = days(&c, &v, DAY);
    let out = go(&d, &settings(&[]), &[]);
    let bars = &out.plots.iter().find(|p| p.title == "Volume").unwrap().values;
    assert_eq!(bars[29], 30_000.0);
    assert!(out.labels.iter().any(|l| l.x == 29.0 && l.text == "◆\nHVE: highest volume ever · 30K"), "{:?}", out.labels);
}

#[test]
fn a_pocket_pivot_is_an_up_day_on_more_volume_than_any_down_day_of_the_ten_before() {
    // Bars 0..=11, alternating; the down days (odd) of bars 1..=10 traded 1,000, bar 7 1,500.
    let (mut c, mut v) = base(12);
    v[7] = 1_500.0;
    c[11] = 101.0; // up from 99
    let inputs = settings(&[("maLen", 50.0)]);
    for (vol, pivot) in [(1_501.0, true), (1_500.0, false), (1_499.0, false)] {
        v[11] = vol;
        let out = go(&days(&c, &v, DAY), &inputs, &[]);
        assert_eq!(colours(&out)[11] == ink("themesignal"), pivot, "volume {vol}: equal is not more");
    }
    // A down day is never one, whatever it traded.
    let mut down = c.clone();
    down[11] = 98.0;
    v[11] = 10_000.0;
    assert_ne!(colours(&go(&days(&down, &v, DAY), &inputs, &[]))[11], ink("themesignal"));
    // The down day of eleven days before is outside the window: 1,200 beats the rest.
    let (mut c, mut v) = base(13);
    v[1] = 5_000.0; // bar 1 is down; the window of bar 12 is bars 2..=11
    c[12] = 101.0;
    v[12] = 1_200.0;
    assert_eq!(colours(&go(&days(&c, &v, DAY), &inputs, &[]))[12], ink("themesignal"));
    v[2] = 5_000.0;
    c[2] = 98.0; // now a down day inside it, larger
    c[3] = 99.0; // up from 98
    assert_ne!(colours(&go(&days(&c, &v, DAY), &inputs, &[]))[12], ink("themesignal"));
}

#[test]
fn no_down_day_in_the_window_takes_any_up_day_and_short_history_none() {
    // Rising every day: no down days at all.
    let c: Vec<f64> = (0..15).map(|i| 100.0 + i as f64).collect();
    let v = vec![1_000.0; 15];
    let out = go(&days(&c, &v, DAY), &settings(&[("maLen", 50.0)]), &[]);
    let k = colours(&out);
    // Bars 0..=10 lack ten days and the close before them.
    assert!(k[..=10].iter().all(|c| *c != ink("themesignal")), "too little history");
    assert!(k[11..].iter().all(|c| *c == ink("themesignal")));
    // Five days back: from bar 6.
    let five = go(&days(&c, &v, DAY), &settings(&[("maLen", 50.0), ("lookback", 0.0)]), &[]);
    assert_eq!(colours(&five).iter().position(|c| *c == ink("themesignal")), Some(6));
}

#[test]
fn loud_days_are_green_and_red_quiet_ones_grey_and_dried_up_ones_orange() {
    // Ten days of 1,000, then a loud down day, a loud up day (no pivot: a down day of 3,000 before), a dry one.
    let (mut c, mut v) = base(14);
    c[11] = 95.0;
    v[11] = 3_000.0;
    c[12] = 96.0;
    v[12] = 2_000.0;
    c[13] = 95.5;
    v[13] = 150.0;
    let out = go(&days(&c, &v, DAY), &settings(&[("maLen", 10.0), ("lowQInk", 0.0), ("lowYInk", 0.0)]), &[]);
    let k = colours(&out);
    assert_eq!(k[10], noise(), "an ordinary day");
    assert_eq!(k[11], ink("themebear2"));
    assert_eq!(k[12], ink("themebull2"));
    // 150 against an average of 1,045: at or under a fifth.
    assert_eq!(k[13], ink("themequiet"));
    // At a tenth it is not.
    let tenth = go(&days(&c, &v, DAY), &settings(&[("maLen", 10.0), ("lowQInk", 0.0), ("lowYInk", 0.0), ("dryFrac", 0.1)]), &[]);
    assert_eq!(colours(&tenth)[13], noise());
    // The average line hidden, its values kept for the legend.
    let ma = out.plots.iter().find(|p| p.title == "Volume MA").unwrap();
    assert!(ma.values[13].is_finite());
    assert!(ma.colors.as_ref().is_none_or(|c| c.iter().all(|c| *c == 0)) || ma.color == Some(0));
}

#[test]
fn the_lowest_volume_of_a_quarter_is_marked_q_once_the_day_has_closed() {
    // To a Friday, 13 March 2026.
    let n = 68;
    let (c, mut v) = base(n);
    v[66] = 400.0;
    let out = go(&days(&c, &v, DAY), &settings(&[("maLen", 20.0), ("dryFrac", 0.1)]), &[]);
    assert_eq!(colours(&out)[66], ink("themequiet"));
    let q: Vec<_> = out.labels.iter().filter(|l| l.text.starts_with("▼\nQ:")).collect();
    assert_eq!(q.len(), 1);
    // Under its candle on the price chart, an orange ▼; the volume when the pointer is on it.
    assert_eq!((q[0].x, q[0].place, q[0].color, q[0].text.as_str()), (66.0, 5, ink("themequiet"), "▼\nQ: lowest volume in a quarter · 400"));
    // The newest day, still trading (NSE open): orange, but no mark yet.
    v[n - 1] = 300.0;
    let clock = clock(n, START + (n - 1) as f64 * DAY + ist(11.0, 0.0));
    let nan = vec![f64::NAN; n];
    let given = [Other { market: "clock", open: &nan, high: &nan, low: &nan, close: &clock, volume: &nan, buy: &[] }];
    let live = go(&days(&c, &v, DAY), &settings(&[("maLen", 20.0), ("dryFrac", 0.1)]), &given);
    assert_eq!(colours(&live)[n - 1], ink("themequiet"));
    assert!(live.labels.iter().all(|l| l.x != (n - 1) as f64));
    // Closed: marked.
    let closed = go(&days(&c, &v, DAY), &settings(&[("maLen", 20.0), ("dryFrac", 0.1)]), &[]);
    assert!(closed.labels.iter().any(|l| l.x == (n - 1) as f64 && l.text.starts_with("▼\nQ:")));
}

#[test]
fn highest_volume_labels_on_daily_bars_the_first_day_an_ipo() {
    // The listing day trades most; then 70 quiet days, one of 1,500 at 40, one of 1,800 at 69.
    let n = 70;
    let (c, mut v) = base(n);
    v[0] = 50_000.0;
    v[40] = 1_500.0;
    v[69] = 1_800.0;
    let out = go(&days(&c, &v, DAY), &settings(&[]), &[]);
    let hv = |o: &Output| o.labels.iter().filter(|l| l.text.contains("\nIPO") || l.text.contains("\nHV")).map(|l| (l.x, l.text.clone())).collect::<Vec<_>>();
    // 69 beats the 63 days before it (40 among them): HVQ; 40 had only 40 days before it.
    assert_eq!(hv(&out), vec![(0.0, "●\nIPO: the listing day · 50K".to_string()), (69.0, "▲\nHVQ: highest volume in a quarter · 1.8K".to_string())]);
    // Under the candles on the price chart, each kind its own colour.
    let ipo = out.labels.iter().find(|l| l.x == 0.0).unwrap();
    let hvq = out.labels.iter().find(|l| l.x == 69.0).unwrap();
    assert_eq!((ipo.place, ipo.color, hvq.place, hvq.color), (5, ink("themehigh"), 5, ink("themeline3")));
    // With the volume as % of the average too, and not the listing.
    let more = go(&days(&c, &v, DAY), &settings(&[("hvVolume", 0.0), ("hvPct", 1.0), ("ipoFirst", 0.0)]), &[]);
    // The first day has no average yet; 1,800 is 175% of 1,026 (days 20 to 69).
    assert_eq!(hv(&more), vec![(0.0, "◆\nHVE: highest volume ever".to_string()), (69.0, "▲\nHVQ: highest volume in a quarter (175% of avg)".to_string())]);
    // Every one, not the latest alone: each day that beat all before it is an HVE.
    let rising: Vec<f64> = (0..5).map(|i| 1_000.0 + i as f64).collect();
    let all = go(&days(&[100.0, 101.0, 102.0, 103.0, 104.0], &rising, DAY), &settings(&[("hvMode", 1.0)]), &[]);
    assert_eq!(all.labels.iter().filter(|l| l.text.contains("\nHVE") || l.text.contains("\nIPO")).count(), 5);
    let latest = go(&days(&[100.0, 101.0, 102.0, 103.0, 104.0], &rising, DAY), &settings(&[]), &[]);
    let kept: Vec<f64> = latest.labels.iter().map(|l| l.x).collect();
    assert_eq!(kept, vec![4.0]);
    // Indian lakh and crore.
    let big = go(&days(&[100.0, 101.0], &[1_250_000.0, 25_000_000.0], DAY), &settings(&[("hvMode", 1.0)]), &[]);
    let t: Vec<&str> = big.labels.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(t, vec!["●\nIPO: the listing day · 12.5 L", "◆\nHVE: highest volume ever · 2.5 Cr"]);
    let intl = go(&days(&[100.0, 101.0], &[1_250_000.0, 25_000_000.0], DAY), &settings(&[("hvMode", 1.0), ("numbers", 1.0)]), &[]);
    assert_eq!(intl.labels.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), vec!["●\nIPO: the listing day · 1.25M", "◆\nHVE: highest volume ever · 25M"]);
    // Not on an hourly chart.
    let hourly = go(&days(&c, &v, DAY / 24.0), &settings(&[]), &[]);
    assert!(hourly.labels.iter().all(|l| !l.text.contains("\nHV") && !l.text.contains("\nIPO")));
}

#[test]
fn a_bull_snort_is_three_times_the_average_closing_high_and_up() {
    let (mut c, mut v) = base(12);
    // Bar 11: up from 99 to 101, its range set by hand below.
    c[11] = 101.0;
    v[11] = 3_000.0;
    let mut d = days(&c, &v, DAY);
    d.low[11] = 98.0;
    d.high[11] = 101.5; // close at 86% of the range
    let inputs = settings(&[("snortLen", 10.0), ("snortBg", 1.0)]);
    let out = go(&d, &inputs, &[]);
    let snorts = |o: &Output| o.labels.iter().filter(|l| l.text.starts_with("■\nBull Snort")).map(|l| l.x).collect::<Vec<_>>();
    // 3,000 against an average of 1,200 (its own day in it): 2.5×, not enough.
    assert!(snorts(&out).is_empty());
    d.volume[11] = 6_000.0; // average 1,500: 4×
    let out = go(&d, &inputs, &[]);
    assert_eq!(snorts(&out), vec![11.0]);
    // A purple square under the candle on the price chart; how many times the average, on it.
    let snort = out.labels.iter().find(|l| l.x == 11.0).unwrap();
    assert_eq!((snort.color, snort.place, snort.text.as_str()), (ink("themespark"), 5, "■\nBull Snort · 4× avg"));
    // In its own pane, where it starts: full strength; across the whole price chart, half.
    assert!(out.backgrounds.iter().any(|b| b[11] == faded("themespark", 0.1)));
    let band = go(&d, &settings(&[("snortLen", 10.0), ("snortBg", 1.0), ("showOn", 0.0)]), &[]);
    assert!(band.backgrounds.iter().any(|b| b[11] == faded("themespark", 0.05)));
    // Closing low in its range: none.
    d.high[11] = 106.0; // close at 38%
    assert!(snorts(&go(&d, &inputs, &[])).is_empty());
}

#[test]
fn power_volume_shades_a_big_move_on_big_volume() {
    let mut c = vec![100.0; 6];
    c[4] = 106.0;
    c[5] = 99.0;
    let v = vec![600_000.0; 6];
    // Off unless asked.
    assert!(go(&days(&c, &v, DAY), &settings(&[]), &[]).backgrounds.iter().all(|b| b.iter().all(|c| *c == 0)));
    let out = go(&days(&c, &v, DAY), &settings(&[("showPower", 1.0), ("showOn", 0.0)]), &[]);
    let bg = out.backgrounds.iter().find(|b| b.iter().any(|c| *c != 0)).expect("a band");
    assert_eq!(bg[4], faded("themebull1", 0.07), "faint across the price chart");
    assert_eq!(bg[5], faded("themebear1", 0.07));
    assert_eq!(bg[3], 0);
    let own = go(&days(&c, &v, DAY), &settings(&[("showPower", 1.0)]), &[]);
    let bg = own.backgrounds.iter().find(|b| b.iter().any(|c| *c != 0)).expect("a band");
    assert_eq!((bg[4], bg[5]), (faded("themebull1", 0.14), faded("themebear1", 0.14)), "in its own pane");
    let ups = go(&days(&c, &v, DAY), &settings(&[("showPower", 1.0), ("powerDown", 0.0)]), &[]);
    assert!(ups.backgrounds.iter().all(|b| b[5] == 0));
}

fn cell<'a>(out: &'a Output, name: &str) -> &'a str {
    let t = out.table.as_ref().expect("a table");
    let at = t.cells.iter().find(|c| c.text == name).unwrap_or_else(|| panic!("no {name}"));
    &t.cells.iter().find(|c| c.row == at.row && c.col == at.col + 1).unwrap().text
}

#[test]
fn the_table_gives_relative_volume_turnover_and_the_up_down_ratio() {
    // Five up days of 2,000 and five down of 1,000 at ₹100, then today: up, 3,000.
    let c: Vec<f64> = (0..11).map(|i| if i % 2 == 0 { 100.0 } else { 99.0 }).collect();
    let v: Vec<f64> = (0..11).map(|i| if i == 10 { 3_000.0 } else if i % 2 == 0 { 2_000.0 } else { 1_000.0 }).collect();
    let out = go(&days(&c, &v, DAY), &settings(&[("maLen", 10.0), ("udLen", 10.0), ("turnLen", 0.0)]), &[]);
    // The ten days before today averaged 1,500.
    assert_eq!(cell(&out, "RVol"), "2×");
    // Bars 1..=10: up days 2, 4, 6, 8 (2,000) and 10 (3,000), down days 1, 3, 5, 7, 9.
    assert_eq!(cell(&out, "U/D vol 10d"), "2.2");
    assert_eq!(cell(&out, "Turnover ₹ Cr"), "0.03");
    let pct = go(&days(&c, &v, DAY), &settings(&[("maLen", 10.0), ("rvolAs", 1.0)]), &[]);
    assert_eq!(cell(&pct, "RVol"), "200%");
    let buzz = go(&days(&c, &v, DAY), &settings(&[("maLen", 10.0), ("rvolAs", 2.0)]), &[]);
    assert_eq!(cell(&buzz, "RVol"), "+100%");
    // No projection while NSE is shut.
    assert!(out.table.as_ref().unwrap().cells.iter().all(|c| c.text != "Proj. vol"));
    // Across: names in row 0, figures in row 1.
    let across = go(&days(&c, &v, DAY), &settings(&[("maLen", 10.0), ("tableAcross", 1.0)]), &[]);
    let t = across.table.unwrap();
    let rvol = t.cells.iter().find(|c| c.text == "RVol").unwrap();
    assert_eq!((rvol.col, rvol.row), (0, 0));
    assert!(t.cells.iter().any(|c| c.col == 0 && c.row == 1 && c.text == "2×"));
}

#[test]
fn the_projected_volume_is_so_far_over_the_share_of_the_session_gone() {
    let c: Vec<f64> = (0..11).map(|i| if i % 2 == 0 { 100.0 } else { 99.0 }).collect();
    let mut v = vec![1_500.0; 11];
    v[10] = 600.0;
    let n = c.len();
    let last = START + (n - 1) as f64 * DAY; // Thursday 15 January 2026
    let nan = vec![f64::NAN; n];
    // Bars stamped at midnight UTC, or at midnight IST (the evening before in UTC): the same day.
    let at_stamped = |ms: f64, shift: f64| {
        let clock = clock(n, ms);
        let given = [Other { market: "clock", open: &nan, high: &nan, low: &nan, close: &clock, volume: &nan, buy: &[] }];
        let mut d = days(&c, &v, DAY);
        d.time.iter_mut().for_each(|t| *t -= shift);
        let out = go(&d, &settings(&[("maLen", 10.0)]), &given);
        assert_eq!(out.wanted, Vec::<String>::new());
        let t = out.table.unwrap();
        let figure = |name: &str| t.cells.iter().position(|c| c.text == name).map(|i| t.cells[i + 1].text.clone());
        (figure("Proj. vol"), figure("Proj. RVol"))
    };
    let at = |ms: f64| at_stamped(ms, 0.0);
    // 10:52:30 IST: 97.5 of the session's 375 minutes, 0.26; 600 / 0.26 is 2,307.7, over the 1,500 of the ten days before.
    assert_eq!(at(last + ist(10.0, 52.5)), (Some("2.3K".into()), Some("1.54×".into())));
    assert_eq!(at_stamped(last + ist(10.0, 52.5), 19_800_000.0), at(last + ist(10.0, 52.5)));
    assert_eq!(at(last + ist(15.0, 29.0)).0, Some("602".into()), "374 of 375 minutes: about what it has");
    // Shut: before 09:15, from 15:30, another day's bar (yesterday's bar seen today, or a holiday: no bar of its own).
    for ms in [last + ist(9.0, 10.0), last + ist(15.0, 30.0), last + DAY + ist(11.0, 0.0)] {
        assert_eq!(at(ms), (None, None), "at {ms}");
    }
    // Asked of the page as a market is; na on a market the page gives no clock (any but an Indian stock).
    let asked = go(&days(&c, &v, DAY), &settings(&[("maLen", 10.0)]), &[]);
    assert_eq!(asked.wanted, vec!["clock".to_string()]);
    // Not on a weekly chart.
    let clock = clock(n, START + 7.0 * (n - 1) as f64 * DAY + ist(11.0, 0.0));
    let given = [Other { market: "clock", open: &nan, high: &nan, low: &nan, close: &clock, volume: &nan, buy: &[] }];
    let weekly = go(&days(&c, &v, 7.0 * DAY), &settings(&[("maLen", 10.0)]), &given);
    assert!(weekly.table.unwrap().cells.iter().all(|c| c.text != "Proj. vol"));
}

#[test]
fn candles_take_the_pivot_colour_when_asked() {
    let (mut c, mut v) = base(12);
    c[11] = 101.0;
    v[11] = 5_000.0;
    let off = go(&days(&c, &v, DAY), &settings(&[]), &[]);
    assert!(off.bar_colors.as_ref().is_none_or(|b| b.iter().all(|c| *c == 0)));
    let on = go(&days(&c, &v, DAY), &settings(&[("paint", 1.0)]), &[]);
    let b = on.bar_colors.unwrap();
    assert_eq!(b[11], ink("themesignal"));
    assert!(b[..11].iter().all(|c| *c == 0));
}

#[test]
fn twenty_years_of_days_run_within_the_steps() {
    let n = 5_000;
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % 10_000) as f64 / 10_000.0
    };
    let mut price = 500.0;
    let mut c = Vec::with_capacity(n);
    let mut v = Vec::with_capacity(n);
    for _ in 0..n {
        price *= 1.0 + (next() - 0.5) * 0.06;
        c.push(price);
        v.push(100_000.0 + next() * next() * 3_000_000.0);
    }
    let out = go(&days(&c, &v, DAY), &settings(&[("hvMode", 1.0), ("snortBg", 1.0), ("paint", 2.0)]), &[]);
    assert!(out.labels.len() <= MAX_LABELS);
    let k = colours(&out);
    assert!(k.iter().any(|c| *c == ink("themesignal")) && k.iter().any(|c| *c == noise()));
}

/// Every setting has a tooltip in plain words in the picker's list (web lib/formula-sources.ts
/// `hints`), and every tooltip a setting.
#[test]
fn every_setting_has_its_tooltip() {
    let web = include_str!("../../../web/src/lib/formula-sources.ts");
    let start = web.find("'tradoor.ppv': {").expect("registered");
    let block = &web[start..];
    let hints = &block[block.find("hints: {").unwrap()..block.find("\n    },").unwrap()];
    let keys: Vec<&str> = hints.lines().skip(1).filter_map(|l| l.trim().split_once(':').map(|(k, _)| k)).collect();
    let names: Vec<String> = describe(src()).unwrap().inputs.into_iter().map(|i| i.name).collect();
    assert_eq!(keys, names);
}
