//! Pocket Pivot Volume (sources/ppv.frost) checked bar for bar over long random daily
//! series (seeded, the same every run): its pocket pivots against Quality's own
//! `pocket_pivot` (crates/quality features.rs) and the "pocket-pivot" screen
//! (crates/screens), and its other flags against a plain Rust working of the
//! definitions in the script's header.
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

fn faded(name: &str, opacity: f64) -> u32 {
    (ink(name) & !255) | (opacity * 255.0).round() as u32
}

fn settings(set: &[(&str, f64)]) -> Vec<f64> {
    let d = describe(src()).unwrap();
    for (name, _) in set {
        assert!(d.inputs.iter().any(|i| i.name == *name), "no setting {name}");
    }
    d.inputs.iter().map(|i| set.iter().find(|(n, _)| *n == i.name).map_or(f64::NAN, |(_, v)| *v)).collect()
}

/// A daily series with the edges that matter: flat closes, equal volumes, silent days,
/// spikes, thin days, big moves and closes at the top of the range.
struct Series {
    time: Vec<f64>,
    open: Vec<f64>,
    high: Vec<f64>,
    low: Vec<f64>,
    close: Vec<f64>,
    volume: Vec<f64>,
}

fn series(seed: u64, n: usize) -> Series {
    let mut s = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut rnd = move || {
        s = s.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((s >> 11) as f64) / (1u64 << 53) as f64
    };
    let mut out = Series { time: Vec::new(), open: Vec::new(), high: Vec::new(), low: Vec::new(), close: Vec::new(), volume: Vec::new() };
    let mut c = 200.0 + 300.0 * rnd();
    let mut v_prev = 1_000_000.0;
    // Volume swells and fades over months, so years' highs and lows come round again.
    let period = 150.0 + 300.0 * rnd();
    for i in 0..n {
        // Fading over the years on odd seeds: new years' lows (Y) the more often.
        let fade = if seed % 2 == 1 { (-(i as f64) / 250.0).exp() } else { 1.0 };
        let swell = fade * (1.0 + 0.85 * (std::f64::consts::TAU * i as f64 / period).sin());
        let o = c;
        let r = rnd();
        c = if r < 0.08 {
            c // flat: neither up nor down
        } else if r < 0.12 {
            c * (1.0 + 0.06 + 0.04 * rnd()) // a big move up
        } else if r < 0.15 {
            c * (1.0 - 0.06 - 0.04 * rnd())
        } else {
            c * (1.0 + (rnd() - 0.5) * 0.05)
        };
        c = (c * 20.0).round() / 20.0;
        let (top, bottom) = (o.max(c), o.min(c));
        let (high, low) = if rnd() < 0.3 { (top, bottom - top * 0.02 * rnd()) } else { (top + top * 0.015 * rnd(), bottom - bottom * 0.015 * rnd()) };
        let r = rnd();
        let v = swell
            * if i > 0 && r < 0.05 {
            v_prev / swell // the same as the day before: equal is not more
        } else if r < 0.06 && seed % 2 == 0 {
            0.0 // a silent day (on even seeds: a year with one holds no Y)
        } else if r < 0.10 {
            (1_000_000.0 * (3.0 + 6.0 * rnd())).round() // a spike
        } else if r < 0.14 {
            (1_000_000.0 * 0.05 * (0.2 + rnd())).round() // dried up
        } else {
            (1_000_000.0 * (0.4 + 1.2 * rnd())).round()
        };
        let v = v.round();
        v_prev = v;
        out.time.push(START + i as f64 * DAY);
        out.open.push(o);
        out.high.push(high);
        out.low.push(low);
        out.close.push(c);
        out.volume.push(v);
    }
    out
}

fn go(d: &Series, inputs: &[f64]) -> Output {
    let bars = Bars { time: &d.time, open: &d.open, high: &d.high, low: &d.low, close: &d.close, volume: &d.volume, buy: &[], others: &[] };
    run(src(), inputs, &bars, 2).unwrap_or_else(|e| panic!("{e}"))
}

/// The header's definitions, worked out plainly bar by bar (every setting at its default).
struct Want {
    ppv: Vec<bool>,
    loud_up: Vec<bool>,
    loud_down: Vec<bool>,
    dry: Vec<bool>,
    low_q: Vec<bool>,
    low_y: Vec<bool>,
    hve: Vec<bool>,
    hvy: Vec<bool>,
    hvq: Vec<bool>,
    snort: Vec<bool>,
    /// The day's move in percent where it is power volume.
    power: Vec<Option<f64>>,
}

fn mean(xs: &[f64]) -> f64 {
    xs.iter().sum::<f64>() / xs.len() as f64
}

fn want(d: &Series, look: usize) -> Want {
    let (c, v) = (&d.close, &d.volume);
    let n = c.len();
    let up = |i: usize| i > 0 && c[i] > c[i - 1];
    let down = |i: usize| i > 0 && c[i] < c[i - 1];
    let avg = |i: usize, len: usize| (i + 1 >= len).then(|| mean(&v[i + 1 - len..=i]));
    let most = |from: usize, to: usize| v[from..to].iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let least = |from: usize, to: usize| v[from..to].iter().copied().fold(f64::INFINITY, f64::min);
    let mut w = Want { ppv: vec![], loud_up: vec![], loud_down: vec![], dry: vec![], low_q: vec![], low_y: vec![], hve: vec![], hvy: vec![], hvq: vec![], snort: vec![], power: vec![] };
    let mut ever = 0.0f64;
    for i in 0..n {
        // An up day on more volume than any down day of the `look` days before; none down: any volume.
        let most_down = (i.saturating_sub(look)..i).filter(|&k| down(k)).map(|k| v[k]).fold(0.0, f64::max);
        w.ppv.push(up(i) && i > look && v[i] > most_down);
        let ma = avg(i, 50);
        w.loud_up.push(ma.is_some_and(|a| v[i] > a) && up(i));
        w.loud_down.push(ma.is_some_and(|a| v[i] > a) && down(i));
        w.dry.push(v[i] > 0.0 && ma.is_some_and(|a| v[i] <= a * 0.2));
        w.low_q.push(v[i] > 0.0 && i >= 62 && v[i] < least(i - 62, i));
        w.low_y.push(v[i] > 0.0 && i >= 251 && v[i] < least(i - 251, i));
        let hve = v[i] > ever;
        ever = ever.max(v[i]);
        let hvy = !hve && i >= 252 && v[i] > most(i - 252, i);
        w.hvq.push(!hve && !hvy && i >= 63 && v[i] > most(i - 63, i));
        w.hve.push(hve);
        w.hvy.push(hvy);
        let range = d.high[i] - d.low[i];
        w.snort.push(i > 0 && avg(i, 50).is_some_and(|a| v[i] >= 3.0 * a) && range > 0.0 && c[i] >= d.low[i] + 0.65 * range && c[i] > c[i - 1]);
        let mv = if i > 0 { (c[i] / c[i - 1] - 1.0) * 100.0 } else { f64::NAN };
        w.power.push((v[i] > 500_000.0 && mv.abs() >= 5.0).then_some(mv));
    }
    w
}

fn quality_bars(d: &Series) -> Vec<tradoor_edgelab::data::DayBar> {
    (0..d.close.len()).map(|i| tradoor_edgelab::data::DayBar { day: i as i64, open: d.open[i], high: d.high[i], low: d.low[i], close: d.close[i], volume: d.volume[i] }).collect()
}

fn screen_bars(d: &Series) -> Vec<tradoor_screens::Bar> {
    (0..d.close.len()).map(|i| tradoor_screens::Bar { day: i as i64, open: d.open[i], high: d.high[i], low: d.low[i], close: d.close[i], volume: d.volume[i] }).collect()
}

fn kinds(out: &Output, at: &[&str]) -> Vec<(usize, String)> {
    // Each a mark under its bar on the price chart: a shape, then its kind before ":" (or " ·") and the details.
    assert!(out.labels.iter().all(|l| l.place == 5 && l.text.lines().count() == 2), "{:?}", out.labels.first());
    let kind = |t: &str| t.lines().nth(1).unwrap_or("").split([':', '·']).next().unwrap_or("").trim().to_string();
    let mut k: Vec<(usize, String)> = out.labels.iter().map(|l| (l.x as usize, kind(&l.text))).filter(|(_, t)| at.contains(&t.as_str())).collect();
    k.sort();
    k
}

const SEEDS: [u64; 6] = [1, 7, 42, 2026, 31_337, 900_001];
const BARS: usize = 1300;

#[test]
fn pocket_pivots_agree_with_quality_bar_for_bar_and_with_the_screen_on_its_last_bar() {
    let (mut pivots, mut screened) = (0, 0);
    for seed in SEEDS {
        let d = series(seed, BARS);
        let out = go(&d, &settings(&[("hveInk", 0.0), ("ipoInk", 0.0), ("hvyInk", 0.0), ("hvqInk", 0.0)]));
        let colours = out.plots.iter().find(|p| p.title == "Volume").unwrap().colors.clone().unwrap();
        let ours: Vec<bool> = colours.iter().map(|c| *c == ink("themesignal")).collect();
        let qb = quality_bars(&d);
        for j in 0..BARS {
            assert_eq!(ours[j], tradoor_quality::features::pocket_pivot(&qb, j), "seed {seed}, bar {j}: the script against Quality");
        }
        pivots += ours.iter().filter(|p| **p).count();
        // The screen adds a close above the 50-day average, on the day screened.
        let sb = screen_bars(&d);
        for j in (60..BARS).step_by(3) {
            let part = &sb[..=j];
            let listed = tradoor_screens::Listed { market: "index:TEST_NS".into(), ticker: "TEST".into(), name: None, bars: part, delivery: &[], fin: None, group: None, sector: None };
            if !tradoor_screens::liquid(part) {
                continue;
            }
            let hit = tradoor_screens::run(&[listed], None).iter().find(|s| s.id == "pocket-pivot").is_some_and(|s| !s.hits.is_empty());
            let above = d.close[j] > mean(&d.close[j - 49..=j]);
            assert_eq!(hit, ours[j] && above, "seed {seed}, bar {j}: the script against the screen");
            screened += usize::from(hit);
        }
    }
    assert!(pivots > 60 && screened > 10, "the series hold pocket pivots to compare: {pivots}, {screened} screened");
}

/// Every flag of `d` as the script draws it against the header's working; how often each was met:
/// pocket pivots, above average, dry, Y, Bull Snort, power, HVY, HVE.
fn check(d: &Series, tag: &str) -> [usize; 8] {
    let (signal, bull, bear, quiet, noise) = (ink("themesignal"), ink("themebull2"), ink("themebear2"), ink("themequiet"), faded("themeneutral", 0.55));
    let n = d.close.len();
    let mut seen = [0usize; 8];
    // The bars' colours, Q and Y, Bull Snort's square and its shade, power volume's.
    for (choice, look) in [(0.0, 5), (1.0, 10), (2.0, 20)] {
        let w = want(d, look);
        let out = go(d, &settings(&[("lookback", choice), ("hveInk", 0.0), ("ipoInk", 0.0), ("hvyInk", 0.0), ("hvqInk", 0.0), ("snortBg", 1.0), ("showPower", 1.0), ("showOn", 0.0)]));
        let colours = out.plots.iter().find(|p| p.title == "Volume").unwrap().colors.clone().unwrap();
        for i in 0..n {
            let expect = if w.ppv[i] {
                signal
            } else if w.loud_up[i] {
                bull
            } else if w.loud_down[i] {
                bear
            } else if w.dry[i] || w.low_q[i] || w.low_y[i] {
                quiet
            } else {
                noise
            };
            assert_eq!(colours[i], expect, "{tag}, {look} days, bar {i}");
        }
        if look != 10 {
            continue;
        }
        let qy: Vec<(usize, String)> = (0..n).filter(|&i| w.low_q[i] || w.low_y[i]).map(|i| (i, if w.low_y[i] { "Y" } else { "Q" }.to_string())).collect();
        assert_eq!(kinds(&out, &["Q", "Y"]), qy, "{tag}: Q and Y");
        let snorts: Vec<(usize, String)> = (0..n).filter(|&i| w.snort[i]).map(|i| (i, "Bull Snort".to_string())).collect();
        assert_eq!(kinds(&out, &["Bull Snort"]), snorts, "{tag}: Bull Snort");
        let (shade, power) = (&out.backgrounds[0], &out.backgrounds[1]);
        for i in 0..n {
            assert_eq!(shade[i], if w.snort[i] { faded("themespark", 0.05) } else { 0 }, "{tag}, bar {i}: Bull Snort's shade");
            let p = w.power[i].map_or(0, |mv| if mv > 0.0 { faded("themebull1", 0.07) } else { faded("themebear1", 0.07) });
            assert_eq!(power[i], p, "{tag}, bar {i}: power volume");
        }
        seen[0] += w.ppv.iter().filter(|x| **x).count();
        seen[1] += w.loud_up.iter().chain(&w.loud_down).filter(|x| **x).count();
        seen[2] += w.dry.iter().filter(|x| **x).count();
        seen[3] += qy.iter().filter(|q| q.1 == "Y").count();
        seen[4] += snorts.len();
        seen[5] += w.power.iter().flatten().count();
    }
    // Every highest-volume label: the listing day IPO, then HVE, HVY and HVQ.
    let w = want(d, 10);
    let out = go(d, &settings(&[("hvMode", 1.0), ("lowQInk", 0.0), ("lowYInk", 0.0), ("snortInk", 0.0)]));
    let hv: Vec<(usize, String)> = (0..n)
        .filter(|&i| w.hve[i] || w.hvy[i] || w.hvq[i])
        .map(|i| (i, if w.hve[i] { if i == 0 { "IPO" } else { "HVE" } } else if w.hvy[i] { "HVY" } else { "HVQ" }.to_string()))
        .collect();
    assert!(hv.len() < MAX_LABELS);
    assert_eq!(kinds(&out, &["IPO", "HVE", "HVY", "HVQ"]), hv, "{tag}: highest-volume labels");
    seen[6] += hv.iter().filter(|h| h.1 == "HVY").count();
    seen[7] += hv.iter().filter(|h| h.1 == "HVE").count();
    seen
}

#[test]
fn every_flag_is_as_the_header_defines_it_over_long_random_series() {
    let mut seen = [0usize; 8];
    for seed in SEEDS {
        let got = check(&series(seed, BARS), &format!("seed {seed}"));
        seen.iter_mut().zip(got).for_each(|(s, g)| *s += g);
    }
    assert!(seen.iter().all(|s| *s > 3), "every flag is met in the series: {seen:?}");
}

/// Quiet bars, up and down by turns, every volume 1,000,000 but those given.
fn planted(n: usize, at: &[(usize, f64)]) -> Series {
    let close: Vec<f64> = (0..n).map(|i| if i % 2 == 0 { 100.0 } else { 100.5 }).collect();
    let mut volume = vec![1_000_000.0; n];
    for (i, v) in at {
        volume[*i] = *v;
    }
    Series {
        time: (0..n).map(|i| START + i as f64 * DAY).collect(),
        open: close.clone(),
        high: close.iter().map(|c| c + 1.0).collect(),
        low: close.iter().map(|c| c - 1.0).collect(),
        close,
        volume,
    }
}

/// Each window ends where the header says: an extreme exactly its length back still counts,
/// one a day further back no longer does. Random bars seldom put one just there.
#[test]
fn each_window_ends_where_the_header_says() {
    let n = 700;
    // (what, extreme planted, its volume, the day tested, its volume): each tested just in the
    // window and just out of it.
    let cases: [(&str, usize, f64, usize, f64); 4] = [("quarter's low", 300, 500_000.0, 62, 600_000.0), ("year's low", 300, 500_000.0, 251, 600_000.0), ("quarter's high", 300, 9_000_000.0, 63, 8_000_000.0), ("year's high", 300, 9_000_000.0, 252, 8_000_000.0)];
    for (what, at, v, back, tested) in cases {
        // The listing day's volume above all: no HVE after it.
        for gap in [back, back + 1] {
            let d = planted(n, &[(0, 20_000_000.0), (at, v), (at + gap, tested)]);
            check(&d, &format!("{what}, {gap} days after"));
        }
        // The first bar each may be met on, and the bar before it.
        for first in [back, back - 1] {
            let low = v < 1_000_000.0;
            let d = planted(n, &[(0, if low { 1_000_000.0 } else { 20_000_000.0 }), (first, tested)]);
            check(&d, &format!("{what}, on bar {first}"));
        }
    }
}
