//! What a chart does at its edges: pixels that are no whole number, badges with
//! no room, prices no log scale holds.

use super::*;
use tradoor_core::time::utc;

const NOW: i64 = 1_800_000_000_000;

fn chart(n: usize, price: impl Fn(usize) -> f64) -> Chart {
    let mut c = Chart::new(ChartTimeframe::D1);
    c.resize(1000.0, 600.0, 1.0);
    c.set_candles((0..n).map(|i| {
        let p = price(i);
        let up = i % 3 != 0;
        Candle { open_time: utc(2025, 0, 1) + i as i64 * DAY, open: if up { p * 0.99 } else { p * 1.01 }, high: p * 1.03, low: p * 0.97, close: p, volume: 1e5 + (i % 7) as f64 * 3e4, quote_volume: None, taker_buy: None }
    }).collect());
    c.render(NOW);
    c
}

/// The rectangles drawn in `ink`, in device pixels: left, top, right, bottom.
fn quads(f: &Frame, ink: Color) -> Vec<[f32; 4]> {
    f.positions
        .chunks_exact(12)
        .zip(f.colors.chunks_exact(24))
        .filter(|(_, c)| c[..3] == [ink.r, ink.g, ink.b])
        .map(|(p, _)| [p[0], p[1], p[2], p[5]].map(|v| v * f.dpr))
        .collect()
}

const RATIOS: [f32; 9] = [1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.2, 2.5, 3.0];

#[test]
fn a_wick_stands_on_its_body_s_middle_at_every_ratio_and_zoom() {
    let (wick, up, down) = (Color::hex(0x010203), Color::hex(0x040506), Color::hex(0x070809));
    for kind in ["", ";price/hollow=1", ";price/volBody=1", ";price/volBody=1;price/volOverlap=1", ";price/borderUp=#040506,1;price/borderDown=#070809,1"] {
        for dpr in RATIOS {
            let mut c = chart(300, |i| 1000.0 + (i as f64 / 9.0).sin() * 60.0);
            c.set_theme_value("bull", "#040506");
            c.set_theme_value("bear", "#070809");
            c.set_hidden("volume,ribbon");
            c.set_styles(&format!("price/wickUp=#010203,1;price/wickDown=#010203,1;price/solid=1;price/lastLine=#ffffff,1,1;price/lastBadge=#ffffff,1,1{kind}"));
            c.resize(1000.3, 600.0, dpr);
            for spacing in [2.6, 4.0, 5.3, 7.1, 9.0, 12.7, 20.0] {
                c.set_view(spacing, 3.0);
                let f = c.render(NOW).clone();
                let bodies: Vec<[f32; 4]> = [up, down].iter().flat_map(|k| quads(&f, *k)).collect();
                let wicks = quads(&f, wick);
                assert!(wicks.len() > 50, "{kind} {dpr} {spacing}");
                for q in bodies.iter().chain(&wicks) {
                    assert!((q[0] - q[0].round()).abs() < 0.01 && (q[2] - q[2].round()).abs() < 0.01, "{kind} {dpr} {spacing}: off the pixels {q:?}");
                }
                for w in &wicks {
                    // Its body starts where the wick ends, or ends where it starts; an outline's sides are bodies of their own.
                    let touching = bodies.iter().filter(|b| b[0] <= w[0] + 0.01 && b[2] >= w[2] - 0.01 && ((b[1] - w[3]).abs() < 1.1 || (b[3] - w[1]).abs() < 1.1));
                    for b in touching.filter(|b| b[2] - b[0] > w[2] - w[0] + 0.5) {
                        let (left, right) = ((w[0] - b[0]).round(), (b[2] - w[2]).round());
                        // Two pixels of body and one of wick have no middle.
                        assert!(left == right || (b[2] - b[0]).round() == 2.0 || kind.contains("Overlap") && (left - right).abs() > 1.0, "{kind} ratio {dpr}, {spacing} a bar: {left} left of the wick, {right} right; {b:?} {w:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn equal_lines_are_equally_thick_wherever_they_fall() {
    for dpr in RATIOS {
        for width in [1.0, 1.5, 2.0, 3.0] {
            let mut f = Frame::default();
            f.begin(1000.0, 600.0, dpr, Color::hex(0));
            for k in 0..400 {
                f.hline(0.0, 900.0, 3.0 + k as f32 * 1.37, width, Color::hex(0xffffff));
                f.vline(3.0 + k as f32 * 2.13, 0.0, 500.0, width, Color::hex(0xffffff));
                f.hline(0.0, 900.0, f.snap(3.0 + k as f32 * 1.37), width, Color::hex(0xffffff));
            }
            let thick: std::collections::BTreeSet<i32> = quads(&f, Color::hex(0xffffff)).iter().map(|q| (q[2] - q[0]).min(q[3] - q[1])).map(|t| (t * 100.0).round() as i32).collect();
            assert_eq!(thick.len(), 1, "ratio {dpr}, {width} wide: {thick:?}");
            assert_eq!(thick.first().unwrap() % 100, 0, "whole pixels");
        }
    }
}

#[test]
fn a_bar_s_two_ticks_reach_as_far_at_every_ratio() {
    for dpr in RATIOS {
        for spacing in [6.0, 9.0, 13.3] {
            let mut c = chart(300, |i| 1000.0 + (i as f64 / 9.0).sin() * 60.0);
            c.set_theme_value("bull", "#e0e0e6");
            c.set_theme_value("bear", "#e0e0e6");
            c.set_hidden("volume,ribbon");
            c.set_styles("price/bars=1;price/solid=1;price/lastLine=#ffffff,1,1;price/lastBadge=#ffffff,1,1");
            c.resize(1000.0, 600.0, dpr);
            c.set_view(spacing, 3.0);
            let q = quads(c.render(NOW), Color::hex(0xe0e0e6));
            for b in q.chunks_exact(3) {
                let (stem, open, close) = (b[0], b[1], b[2]);
                assert_eq!(((stem[0] - open[0]).round(), open[2].round()), ((close[2] - stem[2]).round(), stem[0].round()), "ratio {dpr}: {b:?}");
            }
        }
    }
}

#[test]
fn a_band_under_zero_leaves_a_log_scale_to_the_candles() {
    // Twelve times over in twenty bars: the lower Bollinger band goes under zero.
    let mut c = chart(60, |i| if i < 36 { 20.0 } else { 20.0 * 12f64.powf((i - 35) as f64 / 20.0) });
    c.set_log_scale(true);
    c.set_studies("bb:20:2");
    c.render(NOW);
    assert!(c.studies[0].lines.iter().any(|l| l.values.iter().flatten().any(|v| *v < 0.0)), "a band is under zero");
    let s = c.panes[0].scale;
    let tall = (s.y(20.0) - s.y(20.0 * 12f64.powf(1.2))).abs();
    assert!(tall > 200.0, "the candles fill {tall} of {}", c.panes[0].plot.h);
    c.set_log_scale(false);
    c.render(NOW);
    assert!(c.panes[0].scale.price(c.panes[0].scale.top + c.panes[0].scale.height) < 0.0, "on a plain one the band is held as ever");
}

#[test]
fn the_guides_are_labelled_as_set_and_clear_of_ticks_and_badges() {
    let mut c = chart(200, |i| 1000.0 + (i % 2) as f64 * 9.0);
    c.set_studies("rsi:14");
    let texts = |c: &mut Chart| {
        c.render(NOW);
        let (pw, top, foot) = (c.plot_width(), c.panes[1].plot.y, c.panes[1].plot.bottom());
        c.render(NOW).texts.iter().filter(|t| t.x > pw && t.y >= top && t.y <= foot).map(|t| (t.text.clone(), t.y)).collect::<Vec<_>>()
    };
    c.set_styles("pct/lower=30;pct/upper=70");
    let named: Vec<String> = texts(&mut c).into_iter().map(|t| t.0).collect();
    assert!(named.iter().any(|t| t == "30.00") && named.iter().any(|t| t == "70.00"), "{named:?}");
    assert!(!named.iter().any(|t| t == "20.00" || t == "80.00"), "{named:?}");
    for h in 300..950 {
        c.resize(1000.0, h as f32, 1.0);
        let mut at: Vec<f32> = texts(&mut c).into_iter().map(|t| t.1).collect();
        at.sort_by(f32::total_cmp);
        assert!(at.windows(2).all(|w| w[1] - w[0] >= c.theme.font_px), "{h} tall: {at:?}");
    }
}

#[test]
fn the_last_price_is_always_on_the_axis() {
    // Falling to its low, three averages just over it.
    let mut c = chart(200, |i| 1400.0 - i as f64 * 2.0);
    c.set_studies("ema:5,ema:10,ema:20");
    c.set_styles("chart/marginBottom=0");
    c.render(NOW);
    let last = c.bar(199).unwrap().close;
    let y = c.panes[0].scale.y(last) as f32;
    let text = format_price(last, Some(c.precision()));
    let pw = c.plot_width();
    let ink = c.theme().text;
    let at: Vec<f32> = c.render(NOW).texts.iter().filter(|t| t.x > pw && t.text == text && t.color != ink).map(|t| t.y).collect();
    assert_eq!(at, [y]);
    // Two alerts just over it leave it there.
    c.set_alerts(vec![AlertLine::at(1, last + 2.0), AlertLine::at(2, last + 1.0)]);
    let at: Vec<f32> = c.render(NOW).texts.iter().filter(|t| t.x > pw && t.text == text && t.color != ink).map(|t| t.y).collect();
    assert_eq!(at, [y]);
}

#[test]
fn a_stock_s_drawings_land_on_its_price_steps() {
    let mut c = chart(200, |_| 1000.0);
    c.set_stock_ticks(true);
    for (price, wanted) in [(99.987, 99.99), (612.37, 612.35), (1234.56, 1234.6), (7321.3, 7321.5), (15_000.4, 15_000.0), (131_242.0, 131_240.0)] {
        assert!((c.on_tick(price) - wanted).abs() < 1e-6, "{price}: {}", c.on_tick(price));
    }
    c.set_stock_ticks(false);
    assert!((c.on_tick(1234.567) - 1234.57).abs() < 1e-9, "a coin's to its last decimal");
}

#[test]
fn a_small_box_is_taken_by_the_handle_pressed() {
    let mut c = chart(200, |i| 1000.0 + i as f64);
    let (a, b) = (c.candles()[189].clone(), c.candles()[191].clone());
    c.set_drawings(vec![DrawingShape::new(Some(1), DrawingKind::Rect, vec![Anchor { time: a.open_time as f64, price: a.close + 6.0 }, Anchor { time: b.open_time as f64, price: a.close }])]);
    c.set_selected(Some(1));
    c.render(NOW);
    let handles = drawings::handles(&c.place(&c.drawings[0], false).unwrap());
    let reach = handles.iter().map(|h| h.0).fold(f32::MIN, f32::max) - handles.iter().map(|h| h.0).fold(f32::MAX, f32::min);
    assert!(reach < 2.0 * HANDLE_HIT, "a box within two handles' reach: {reach}");
    for (i, h) in handles.iter().enumerate() {
        assert_eq!(c.handle_at(h.0, h.1), Some((1, i)));
    }
    let far = (handles[1].0 + 12.0, handles[1].1);
    assert_eq!(c.handle_at(far.0, far.1), None);
    c.set_touch(true);
    assert_eq!(c.handle_at(far.0, far.1).map(|h| h.0), Some(1), "a finger reaches further");
}
