//! The screens on hand-made bars, and a snapshot of every screen's output taken before the rules moved here from the server.
use super::*;
use std::collections::HashMap;

/// Bars from closes, each day's range 1% either side, volume `v`.
fn bars(closes: &[f64], v: f64) -> Vec<Bar> {
    closes.iter().enumerate().map(|(i, &c)| Bar { day: i as i64, open: c, high: c * 1.01, low: c * 0.99, close: c, volume: v }).collect()
}

fn listed(bars: &[Bar]) -> Listed<'_> {
    Listed { market: "index:TEST_NS".into(), ticker: "TEST".into(), name: None, bars, delivery: &[], fin: None, group: None, sector: None }
}

fn hit(screens: &[Screen], id: &str) -> bool {
    screens.iter().find(|s| s.id == id).is_some_and(|s| !s.hits.is_empty())
}

#[test]
fn many_random_stocks_with_and_without_figures_never_panic() {
    // A cheap random walk, the same every run.
    let mut seed = 42u64;
    let mut rnd = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((seed >> 33) as f64) / f64::from(u32::MAX)
    };
    let all: Vec<Vec<Bar>> = (0..300)
        .map(|k| {
            let drift = (k as f64 - 150.0) / 100_000.0;
            let mut c = 100.0 + k as f64;
            (0..260)
                .map(|i| {
                    let o = c;
                    c *= 1.0 + drift * 20.0 + (rnd() - 0.5) * 0.012;
                    Bar { day: i, open: o, high: o.max(c) * (1.0 + rnd() * 0.01), low: o.min(c) * (1.0 - rnd() * 0.01), close: c, volume: 100_000.0 + rnd() * 900_000.0 }
                })
                .collect()
        })
        .collect();
    let fin = |k: usize| (!k.is_multiple_of(3)).then(|| Fundamentals { quarter: "Sep 2026".into(), sales_yoy: Some(k as f64 % 40.0), profit_yoy: Some(k as f64 % 90.0 - 10.0), profit_yoy_prev: (k.is_multiple_of(2)).then_some(5.0), profit_yoy_prev2: None, profit: Some(1.0), profit_year_ago: Some(-1.0), roe: Some(18.0), roce: None, pe: Some(30.0), debt_equity: Some(0.2) });
    let fins: Vec<Option<Fundamentals>> = (0..300).map(fin).collect();
    const DEL: [(i64, f64, f64); 2] = [(258, 40.0, 1.0), (259, 70.0, 2.0)];
    let stocks: Vec<Listed<'_>> = all
        .iter()
        .enumerate()
        .map(|(k, b)| Listed { market: format!("index:S{k}_NS"), ticker: format!("S{k}"), name: None, bars: b, delivery: if k % 5 == 0 { &DEL } else { &[] }, fin: fins[k].as_ref(), group: (!k.is_multiple_of(4)).then_some(k as f64 % 20.0 - 10.0), sector: None })
        .collect();
    let bench: HashMap<i64, f64> = (0..260).map(|d| (d, 100.0 + d as f64 * 0.05)).collect();
    let screens = run(&stocks, Some(&bench));
    let picks = screens.iter().find(|s| s.id == "top-picks").unwrap();
    assert!(!picks.hits.is_empty() && picks.hits.len() <= 15, "{}", picks.hits.len());
    assert!(picks.market.is_some());
    assert!(picks.hits.windows(2).all(|w| w[0].pick.as_ref().unwrap().score >= w[1].pick.as_ref().unwrap().score));
}

/// Top Picks over 20 trading days in a row, as each day's build runs it: how much of the
/// list turns over a day, and how much of the picks' scores comes from the slow parts
/// (earnings, a quarter's figures; sector, three months) against those the day moves.
/// The owner's "the list did not change" checked: the latest bar is read, the list moves,
/// but most of a score is slow, so a day replaces only a few of the 15.
#[test]
fn top_picks_follow_the_days_but_turn_over_slowly() {
    let mut seed = 7u64;
    // Uniform in [0, 1).
    let mut rnd = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    const DAYS: usize = 420;
    let all: Vec<Vec<Bar>> = (0..400)
        .map(|k| {
            let drift = (k as f64 % 40.0 - 15.0) / 20_000.0;
            let vol = 0.01 + (k % 7) as f64 * 0.004;
            let mut c = 100.0 + k as f64;
            (0..DAYS)
                .map(|i| {
                    let o = c;
                    c *= 1.0 + drift + (rnd() - 0.5) * 2.0 * vol;
                    let v = 200_000.0 * (0.5 + rnd()) * if c > o { 1.3 } else { 1.0 };
                    Bar { day: i as i64, open: o, high: o.max(c) * (1.0 + rnd() * vol * 0.5), low: o.min(c) * (1.0 - rnd() * vol * 0.5), close: c, volume: v }
                })
                .collect()
        })
        .collect();
    let fin = |k: usize| (!k.is_multiple_of(3)).then(|| Fundamentals { quarter: "Sep 2026".into(), sales_yoy: Some((k * 7 % 45) as f64), profit_yoy: Some((k * 13 % 110) as f64 - 5.0), profit_yoy_prev: Some(20.0), roe: (k.is_multiple_of(2)).then_some(18.0), roce: (k.is_multiple_of(4)).then_some(20.0), ..Default::default() });
    let fins: Vec<Option<Fundamentals>> = (0..400).map(fin).collect();
    let mut lists: Vec<Vec<String>> = Vec::new();
    let (mut slow, mut rs, mut fast) = (0.0, 0.0, 0.0);
    for end in DAYS - 20..=DAYS {
        let stocks: Vec<Listed<'_>> = all
            .iter()
            .enumerate()
            .map(|(k, b)| Listed { market: format!("index:S{k}_NS"), ticker: format!("S{k}"), name: None, bars: &b[end.saturating_sub(KEPT)..end], delivery: &[], fin: fins[k].as_ref(), group: Some((k % 11) as f64 - 4.0), sector: None })
            .collect();
        let screens = run(&stocks, None);
        let picks = &screens[0];
        assert_eq!(picks.id, "top-picks");
        assert_eq!(picks.hits.len(), 15, "enough leaders every day");
        for h in &picks.hits {
            let parts = &h.pick.as_ref().unwrap().parts;
            let part = |n: &str| parts.iter().find(|p| p.0 == n).unwrap().1;
            slow += part("Earnings") + part("Sector");
            rs += part("RS");
            fast += part("Setup") + part("Demand") + part("Screens");
        }
        lists.push(picks.hits.iter().map(|h| h.ticker.clone()).collect());
    }
    let kept: Vec<usize> = lists.windows(2).map(|w| w[1].iter().filter(|t| w[0].contains(t)).count()).collect();
    let total = slow + rs + fast;
    eprintln!(
        "top 15 kept from the day before: {kept:?} (mean {:.1}); score: earnings+sector {:.0}%, RS {:.0}%, setup+demand+screens {:.0}%; the list over 20 days kept {} of its first day's",
        kept.iter().sum::<usize>() as f64 / kept.len() as f64,
        slow / total * 100.0,
        rs / total * 100.0,
        fast / total * 100.0,
        lists[0].iter().filter(|t| lists.last().unwrap().contains(t)).count()
    );
    assert!(kept.iter().any(|&k| k < 15), "the list moves with the days: {kept:?}");
    assert!(lists.first() != lists.last(), "twenty days change it");
    assert!(kept.iter().sum::<usize>() as f64 / kept.len() as f64 >= 10.0, "but a day replaces only a few: {kept:?}");
}

/// Only the newest bar differs, and the picks follow it: a leader that closes
/// under its 50-day leaves, and a 5% day on volume lifts a stock's score.
#[test]
fn top_picks_read_the_newest_bar() {
    let closes: Vec<f64> = (0..300).map(|i| 100.0 * 1.003f64.powi(i)).collect();
    let base = bars(&closes, 200_000.0);
    let flat = bars(&vec![100.0; 300], 200_000.0);
    let run_with = |last: Bar| {
        let mut b = base.clone();
        let n = b.len();
        b[n - 1] = Bar { day: b[n - 1].day, ..last };
        let screens = run(&[Listed { market: "index:LEAD_NS".into(), ..listed(&b) }, Listed { market: "index:FLAT_NS".into(), ..listed(&flat) }], None);
        screens[0].hits.first().and_then(|h| h.pick.as_ref().map(|p| p.score))
    };
    let prev = base[base.len() - 2].close;
    let quiet = run_with(Bar { open: prev, high: prev * 1.005, low: prev * 0.995, close: prev * 1.001, volume: 200_000.0, ..base[0] }).expect("a pick on a quiet day");
    let burst = run_with(Bar { open: prev, high: prev * 1.05, low: prev, close: prev * 1.05, volume: 600_000.0, ..base[0] }).expect("a pick on a burst");
    assert!(burst > quiet, "the day's move counts: {quiet} then {burst}");
    assert_eq!(run_with(Bar { open: prev, high: prev, low: prev * 0.8, close: prev * 0.8, volume: 600_000.0, ..base[0] }), None, "a close under the 50-day leaves the list");
}

#[test]
fn top_picks_score_a_growing_leader_and_skip_the_rest() {
    let mut closes: Vec<f64> = (0..300).map(|i| 100.0 * 1.004f64.powi(i)).collect();
    let last = *closes.last().unwrap() * 1.05;
    closes.push(last);
    let mut b = bars(&closes, 200_000.0);
    let n = b.len();
    b[n - 1].volume = 600_000.0;
    b[n - 1].high = last;
    let flat = bars(&vec![100.0; 301], 200_000.0);
    let fin = Fundamentals { quarter: "Sep 2026".into(), sales_yoy: Some(30.0), profit_yoy: Some(60.0), profit_yoy_prev: Some(40.0), roe: Some(20.0), roce: Some(22.0), ..Default::default() };
    let leader = Listed { fin: Some(&fin), group: Some(8.0), ..listed(&b) };
    let screens = run(&[leader, Listed { market: "index:FLAT_NS".into(), ..listed(&flat) }], None);
    let picks = screens.iter().find(|s| s.id == "top-picks").unwrap();
    assert_eq!(picks.hits.len(), 1, "the flat one is no pick");
    let p = picks.hits[0].pick.as_ref().unwrap();
    assert!(p.score > 50.0, "{p:?}");
    assert!(p.tags.contains(&"Burst".to_string()), "{p:?}");
    assert!(p.stop < picks.hits[0].close && p.risk > 0.0);
    assert!(p.why.starts_with("Profit +60% · Sales +30% (Sep 2026)"));
    assert!(hit(&screens, "earnings-growth") && !hit(&screens, "earnings-acceleration"), "two quarters known, not three");
}

#[test]
fn a_steady_riser_passes_the_trend_template_and_a_burst_is_seen() {
    let mut closes: Vec<f64> = (0..300).map(|i| 100.0 * 1.004f64.powi(i)).collect();
    // A 5% day on rising volume, closing at its high.
    let last = *closes.last().unwrap() * 1.05;
    closes.push(last);
    let mut b = bars(&closes, 200_000.0);
    let n = b.len();
    b[n - 1].volume = 600_000.0;
    b[n - 1].high = last;
    let weak = bars(&vec![100.0; 301], 200_000.0);
    let screens = run(&[listed(&b), Listed { market: "index:FLAT_NS".into(), ..listed(&weak) }], None);
    assert!(hit(&screens, "burst4"), "4% on more volume, at the high");
    assert!(hit(&screens, "trend-template"), "a steady riser, RS above the flat one");
    assert!(hit(&screens, "vol25-above-50"), "3× volume above the 50-day");
    let tt = screens.iter().find(|s| s.id == "trend-template").unwrap();
    assert_eq!(tt.hits.len(), 1, "not the flat one");
    assert!(!hit(&screens, "burst4-down"));
}

#[test]
fn beating_nifty_and_an_rs_line_at_its_high() {
    // NIFTY flat; one stock rising, one flat with it.
    let riser: Vec<f64> = (0..300).map(|i| 100.0 * 1.003f64.powi(i)).collect();
    let (up, flat) = (bars(&riser, 200_000.0), bars(&vec![100.0; 300], 200_000.0));
    let bench: HashMap<i64, f64> = (0..300).map(|d| (d, 20_000.0)).collect();
    let screens = run(&[listed(&up), Listed { market: "index:FLAT_NS".into(), ..listed(&flat) }], Some(&bench));
    let of = |id: &str| screens.iter().find(|s| s.id == id).unwrap().hits.iter().map(|h| h.market.clone()).collect::<Vec<_>>();
    assert_eq!(of("strongest-vs-nifty"), ["index:TEST_NS"], "only the one beating NIFTY");
    assert_eq!(of("rs-new-high"), ["index:TEST_NS"]);
    assert!(of("rs-leads-price").is_empty(), "the price is at its high too");
    assert!(run(&[listed(&up)], None).iter().find(|s| s.id == "rs-new-high").unwrap().hits.is_empty(), "no NIFTY, no RS line");
}

#[test]
fn a_flag_hangs_from_its_pole() {
    // Flat, then 30% up in 10 days on heavy volume, then a quiet 5-day dip of 5%.
    let mut closes = vec![100.0; 60];
    closes.extend((1..=10).map(|i| 100.0 * (1.0 + 0.03 * f64::from(i))));
    closes.extend([128.0, 126.0, 125.0, 126.0, 128.5]);
    let mut b = bars(&closes, 100_000.0);
    for bar in &mut b[60..70] {
        bar.volume = 400_000.0;
    }
    let (rise, days, fall) = flag(&b, 0.2, 25, (3, 15), 0.12).expect("a bull flag");
    assert!(rise > 0.25 && days == 5 && fall < 0.06, "{rise} {days} {fall}");
    assert!(flag(&b, 0.9, 40, (10, 25), 0.25).is_none(), "not a high tight flag");
}

#[test]
fn delivery_screens_read_the_last_day() {
    let mut closes = vec![100.0; 60];
    closes.push(103.0);
    let mut b = bars(&closes, 200_000.0);
    let n = b.len();
    b[n - 1].volume = 400_000.0;
    let mut l = listed(&b);
    let del: Vec<(i64, f64, f64)> = (0..n as i64).map(|d| (d, if d == n as i64 - 1 { 70.0 } else { 30.0 }, if d == n as i64 - 1 { 280_000.0 } else { 60_000.0 })).collect();
    l.delivery = &del;
    let screens = run(&[l], None);
    assert!(hit(&screens, "high-delivery-up"), "70% delivered, up 3% on 2× volume");
    assert!(hit(&screens, "delivery-spike"), "4.7× the shares delivered");
}

#[test]
fn rsi_reads_a_fall_as_oversold() {
    let falling: Vec<f64> = (0..40).map(|i| 100.0 - f64::from(i)).collect();
    assert!(rsi(&bars(&falling, 1.0)).unwrap() < 5.0);
}


/// A deterministic market for the screens' snapshot: 160 stocks of 300 days, with
/// figures, delivery, groups and NIFTY, varied enough that every screen finds something.
#[allow(clippy::type_complexity)]
fn golden_market() -> (Vec<Vec<Bar>>, Vec<Option<Fundamentals>>, Vec<Vec<(i64, f64, f64)>>, HashMap<i64, f64>) {
    let mut seed = 0x9e37_79b9u64;
    let mut rnd = move || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let days = 300usize;
    let mut all = Vec::new();
    let mut fins = Vec::new();
    let mut dels = Vec::new();
    for k in 0..160usize {
        let drift = (k as f64 % 23.0 - 9.0) / 4000.0;
        let vol = 0.008 + (k % 9) as f64 * 0.003;
        let mut c = 40.0 + k as f64 * 3.0;
        let mut bars = Vec::with_capacity(days);
        for i in 0..days {
            let o = c * (1.0 + (rnd() - 0.5) * vol * 0.6);
            let burst = (k + i) % 37 == 0;
            c = o * (1.0 + drift + (rnd() - 0.5) * 2.0 * vol + if burst { 0.05 } else { 0.0 });
            let v = (150_000.0 + 50_000.0 * (k % 5) as f64) * (0.4 + rnd()) * if burst { 3.0 } else { 1.0 };
            let h = o.max(c) * (1.0 + rnd() * vol * 0.5);
            let l = o.min(c) * (1.0 - rnd() * vol * 0.5);
            bars.push(Bar { day: 19_000 + i as i64, open: (o * 100.0).round() / 100.0, high: (h * 100.0).round() / 100.0, low: (l * 100.0).round() / 100.0, close: (c * 100.0).round() / 100.0, volume: v.round() });
        }
        all.push(bars);
        fins.push((!k.is_multiple_of(4)).then(|| Fundamentals {
            quarter: "Sep 2026".into(),
            sales_yoy: Some((k * 7 % 60) as f64 - 10.0),
            profit_yoy: Some((k * 13 % 120) as f64 - 20.0),
            profit_yoy_prev: (!k.is_multiple_of(3)).then_some((k * 5 % 50) as f64),
            profit_yoy_prev2: (!k.is_multiple_of(5)).then_some((k * 3 % 30) as f64),
            profit: Some((k % 7) as f64 - 2.0),
            profit_year_ago: Some((k % 5) as f64 - 2.5),
            roe: Some((k % 30) as f64),
            roce: Some((k % 28) as f64),
            pe: Some(25.0),
            debt_equity: (!k.is_multiple_of(6)).then_some((k % 10) as f64 / 10.0),
        }));
        dels.push(if k % 3 == 0 { (250..300).map(|i| (19_000 + i as i64, 20.0 + ((k + i) % 70) as f64, 10_000.0 * (1 + (k + i) % 9) as f64)).collect() } else { Vec::new() });
    }
    let bench: HashMap<i64, f64> = (0..days).map(|i| (19_000 + i as i64, 20_000.0 * (1.0 + 0.0004 * i as f64 + 0.01 * ((i as f64) / 9.0).sin()))).collect();
    (all, fins, dels, bench)
}

#[test]
/// Every screen's output on [`golden_market`], byte for byte as the rules gave it while
/// they lived in the server (bins/server/src/screens.rs, before this crate): its pretty
/// JSON's FNV-1a hash and length. A change to any rule, key, note or cut fails here.
fn the_live_output_is_what_it_was_before_the_move() {
    let (all, fins, dels, bench) = golden_market();
    let stocks: Vec<Listed<'_>> = all
        .iter()
        .enumerate()
        .map(|(k, b)| Listed { market: format!("index:S{k}_NS"), ticker: format!("S{k}"), name: Some(format!("Stock {k}")), bars: &b[b.len() - KEPT..], delivery: &dels[k], fin: fins[k].as_ref(), group: (k % 4 != 1).then_some((k % 13) as f64 - 6.0), sector: None })
        .collect();
    // Screens added since are left out: the ones that moved must not have changed.
    let added = ["bull-snort", "bull-snort-quiet"];
    let mut out: Vec<Screen> = run(&stocks, Some(&bench)).into_iter().filter(|s| !added.contains(&s.id)).collect();
    // Smoothness, added since, is beside each hit: it neither drops nor moves one.
    for hit in out.iter_mut().flat_map(|s| &mut s.hits) {
        assert!(hit.smooth.take().is_some(), "{} has none", hit.ticker);
    }
    let json = serde_json::to_string_pretty(&out).unwrap();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in json.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    let counts: Vec<(&str, usize)> = out.iter().map(|s| (s.id, s.hits.len())).collect();
    assert_eq!(counts.iter().find(|c| c.0 == "trend-template"), Some(&("trend-template", 46)), "{counts:?}");
    assert_eq!((json.len(), format!("{h:#x}")), (279_142, "0x4e6a253163bc3598".to_string()), "{counts:?}");
}

#[test]
fn a_pocket_pivot_weighs_every_down_day_of_the_ten_before() {
    // Rising, above its 50-day average; a heavy down day exactly 10 sessions before today.
    let mut closes: Vec<f64> = (0..70).map(|i| 100.0 + i as f64 * 0.5).collect();
    let n = closes.len();
    closes[n - 11] = closes[n - 12] - 1.0;
    let mut b = bars(&closes, 100_000.0);
    b[n - 11].volume = 300_000.0;
    b[n - 1].volume = 200_000.0;
    assert!(!hit(&run(&[listed(&b)], None), "pocket-pivot"), "less volume than the down day 10 sessions back");
    // The same heavy down day 11 sessions back is outside the window.
    let mut closes2: Vec<f64> = (0..70).map(|i| 100.0 + i as f64 * 0.5).collect();
    closes2[n - 12] = closes2[n - 13] - 1.0;
    let mut b2 = bars(&closes2, 100_000.0);
    b2[n - 12].volume = 300_000.0;
    b2[n - 1].volume = 200_000.0;
    assert!(hit(&run(&[listed(&b2)], None), "pocket-pivot"), "the down day 11 sessions back no longer counts");
}

/// 130 quiet days about 100 on 100,000 shares, then a Bull Snort: up 6%, closing at the high, on `times` the volume.
fn snorting(times: f64) -> Vec<Bar> {
    let closes: Vec<f64> = (0..130).map(|i| 100.0 + if i % 2 == 0 { 1.0 } else { -1.0 }).collect();
    let mut b = bars(&closes, 100_000.0);
    b.push(Bar { day: 130, open: 100.0, high: 106.0, low: 99.0, close: 106.0, volume: 100_000.0 * times });
    b
}

fn then(b: &mut Vec<Bar>, close: f64) {
    let day = b.len() as i64;
    b.push(Bar { day, open: close, high: close * 1.01, low: close * 0.99, close, volume: 120_000.0 });
}

#[test]
fn a_bull_snort_is_the_one_the_chart_marks() {
    let on = |b: &[Bar]| hit(&run(&[listed(b)], None), "bull-snort");
    assert!(on(&snorting(4.0)));
    // The day itself is in the average, as on the chart: 3× the days before is 2.9× the average.
    assert!(!on(&snorting(3.0)) && on(&snorting(3.2)));
    let mut low = snorting(4.0);
    low[130].close = 103.0; // 57% of the way up its range
    assert!(!on(&low), "closing under the top 35%");
    let mut down = snorting(4.0);
    down[129].close = 107.0;
    assert!(!on(&down), "not above the day before");
    let mut next = snorting(4.0);
    then(&mut next, 107.0);
    assert!(!on(&next), "its own day only");
}

#[test]
fn a_bull_snort_out_of_three_quiet_months_stays_five_sessions_while_it_holds() {
    let note = |b: &[Bar]| run(&[listed(b)], None).into_iter().find(|s| s.id == "bull-snort-quiet").and_then(|s| s.hits.into_iter().next()).map(|h| h.note);
    let mut b = snorting(4.0);
    assert!(note(&b).unwrap().contains("today"), "{:?}", note(&b));
    for ago in 1..SNORT_KEPT {
        then(&mut b, 106.0);
        assert!(note(&b).unwrap().contains(&format!("{ago} session")), "{:?}", note(&b));
    }
    then(&mut b, 106.0);
    assert_eq!(note(&b), None, "the sixth session");
    let mut lost = snorting(4.0);
    then(&mut lost, 98.0);
    assert_eq!(note(&lost), None, "closed under the snort's low");
    // One two months before: not the first in three months.
    let mut again = snorting(4.0);
    again[90] = Bar { day: 90, open: 100.0, high: 105.0, low: 99.0, close: 105.0, volume: 500_000.0 };
    assert_eq!(note(&again), None);
    // The same more than a quarter before does not count.
    let mut old = snorting(4.0);
    old[60] = Bar { day: 60, open: 100.0, high: 105.0, low: 99.0, close: 105.0, volume: 500_000.0 };
    assert!(note(&old).is_some());
    // A stock already trending: not quiet, though it snorts.
    let mut run_up = snorting(4.0);
    for (i, x) in run_up.iter_mut().enumerate().take(130) {
        let c = 60.0 + i as f64 * 0.3;
        (x.open, x.high, x.low, x.close) = (c, c * 1.01, c * 0.99, c);
    }
    assert!(hit(&run(&[listed(&run_up)], None), "bull-snort") && note(&run_up).is_none());
    // Listed under a quarter and its 50 days ago: no claim made.
    assert_eq!(note(&snorting(4.0)[80..]), None);
}

/// `EARLY` against the rules themselves: each day of [`golden_market`] once as it ended and
/// once young: the same prices so far, a fifth of the volume, a range no wider than its open
/// to its last. A stock in a screen on the young day alone was there because of its youth.
#[test]
fn only_the_early_screens_are_met_by_a_young_day() {
    let (all, _, _, bench) = golden_market();
    let mut dropped: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for n in 262..=300 {
        let full: Vec<&[Bar]> = all.iter().map(|b| &b[..n]).collect();
        let young: Vec<Vec<Bar>> = full
            .iter()
            .map(|b| {
                let mut b = b.to_vec();
                let l = b.last_mut().unwrap();
                (l.high, l.low, l.volume) = (l.open.max(l.close), l.open.min(l.close), l.volume * 0.2);
                b
            })
            .collect();
        let hits = |bars: &[&[Bar]]| {
            let stocks: Vec<Listed<'_>> = bars.iter().map(|b| listed(b)).collect();
            evaluate(&stocks, Some(&bench)).lists.iter().map(|l| l.iter().map(|f| f.stock).collect::<Vec<_>>()).collect::<Vec<_>>()
        };
        let (at_close, so_far) = (hits(&full), hits(&young.iter().map(Vec::as_slice).collect::<Vec<_>>()));
        for ((&(id, ..), a), b) in RULES.iter().zip(&at_close).zip(&so_far) {
            *dropped.entry(id).or_default() += b.iter().filter(|s| !a.contains(s)).count();
        }
    }
    dropped.retain(|_, n| *n > 0);
    for id in dropped.keys() {
        assert!(EARLY.contains(id), "{id} is met by a young day: {dropped:?}");
    }
    for id in EARLY {
        assert!(*id == "top-picks" || RULES.iter().any(|r| r.0 == *id), "{id} is no screen");
    }
}
