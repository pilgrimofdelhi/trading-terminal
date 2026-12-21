//! A script's marks and colours as settings (`mark("◆", themehigh)`, `color(themesignal)`): what the
//! settings dialog's Style tab shows, each on or off and in its colour, and what the script reads.
use super::*;
use crate::compile::theme_ink_named;

fn ink(name: &str) -> f64 {
    f64::from(theme_ink_named(name).unwrap())
}

const SRC: &str = r#"
input len = 3 min 1 max 10 "Length"
input up = mark("▲", themehigh) "Up day"
input upBar = color(themesignal) "Up bar"
input plain = color(#ff000080) "Plain"
histogram(volume, "Volume", close > open ? upBar : na)
if not isna(up) and close > open {
  label(bar, 0, "▲\nUp", up, place = belowbar)
}
"#;

fn bars() -> [Vec<f64>; 6] {
    let n = 4;
    let time = (0..n).map(|i| 1_767_571_200_000.0 + i as f64 * 86_400_000.0).collect();
    let open = vec![10.0, 11.0, 12.0, 11.0];
    let close = vec![11.0, 12.0, 11.0, 13.0];
    let high = vec![12.0, 13.0, 13.0, 14.0];
    let low = vec![9.0, 10.0, 10.0, 10.0];
    [time, open, high, low, close, vec![100.0; n]]
}

fn go(src: &str, inputs: &[f64]) -> Output {
    let [time, open, high, low, close, volume] = bars();
    let b = Bars { time: &time, open: &open, high: &high, low: &low, close: &close, volume: &volume, buy: &[], others: &[] };
    run(src, inputs, &b, 2).unwrap()
}

#[test]
fn marks_and_colours_are_settings_of_their_own_kind_with_a_shape() {
    let d = describe(SRC).unwrap();
    let up = &d.inputs[1];
    assert_eq!((up.kind, up.label.as_str(), up.options.clone(), up.default), (InputKind::Mark, "Up day", vec!["▲".to_string()], ink("themehigh")));
    let bar = &d.inputs[2];
    assert_eq!((bar.kind, bar.options.len(), bar.default), (InputKind::Paint, 0, ink("themesignal")));
    assert_eq!(d.inputs[3].default, f64::from(0xff00_0080u32));
}

#[test]
fn on_the_script_reads_the_colour_picked_and_off_it_reads_na() {
    let out = go(SRC, &[]);
    assert_eq!(out.labels.len(), 3, "a mark on each up day");
    assert!(out.labels.iter().all(|l| f64::from(l.color) == ink("themehigh")));
    let picked = f64::from(0x1122_33ffu32);
    let out = go(SRC, &[f64::NAN, picked, f64::NAN]);
    assert!(out.labels.iter().all(|l| l.color == 0x1122_33ff), "the colour picked");
    // Off: no mark drawn, the bars it painted in no colour; the colour kept to come back to.
    let out = go(SRC, &[f64::NAN, off_value(picked), off_value(ink("themesignal"))]);
    assert!(out.labels.is_empty());
    assert!(out.plots[0].colors.as_ref().unwrap().iter().all(|c| *c == 0));
    let d = describe(SRC).unwrap();
    assert_eq!(style_value(off_value(picked)), (picked, false));
    assert_eq!(style_value(d.inputs[1].default), (ink("themehigh"), true));
}

#[test]
fn a_tick_saved_before_a_setting_was_a_mark_reads_as_on_or_off_in_its_own_colour() {
    // A script that once had `input showUp = true` where its mark now stands: the 1 or 0 saved for it.
    let on = go(SRC, &[f64::NAN, 1.0]);
    assert!(on.labels.iter().all(|l| f64::from(l.color) == ink("themehigh")) && !on.labels.is_empty());
    assert!(go(SRC, &[f64::NAN, 0.0]).labels.is_empty());
    // Anything that is no colour takes the default.
    assert_eq!(go(SRC, &[f64::NAN, 5e10]).labels.len(), 3);
}

#[test]
fn a_mark_takes_one_of_the_shapes_and_a_colour() {
    for (bad, says) in [
        ("input m = mark(\"x\", red)", "a mark's shape is one of ■ ● ▲ ▼ ◆"),
        ("input m = mark(red)", "a shape and its colour"),
        ("input m = color(red, blue)", "the colour it starts with"),
        ("input m = color(close)", "a colour"),
        ("input m = mark(\"■\", 1 / 0)", "a colour"),
    ] {
        let e = describe(bad).unwrap_err();
        assert!(e.message.contains(says), "{bad}: {}", e.message);
    }
}

#[test]
fn every_built_in_mark_names_a_shape_its_labels_draw() {
    // Pocket Pivot Volume's marks, each drawn with the shape its setting shows.
    let src = include_str!("../sources/ppv.frost");
    let d = describe(src).unwrap();
    let marks: Vec<_> = d.inputs.iter().filter(|i| i.kind == InputKind::Mark).collect();
    assert_eq!(marks.len(), 7);
    for m in marks {
        assert!(src.contains(&format!("\"{}\\n", m.options[0])), "{} draws {}", m.name, m.options[0]);
        assert!(m.label.chars().count() <= MAX_TITLE);
    }
    assert_eq!(d.inputs.iter().filter(|i| i.kind == InputKind::Paint).count(), 5);
    assert!(d.inputs.len() <= MAX_INPUTS);
}

/// The Style tab lists Pocket Pivot Volume's marks and colours in the order web lib/study-marks.ts
/// `STYLE_ORDER` gives: every one of them, and none it does not have.
#[test]
fn the_style_tab_orders_every_ppv_mark_and_colour() {
    let web = include_str!("../../../web/src/lib/study-marks.ts");
    let line = web.lines().find(|l| l.trim_start().starts_with("'fx-tradoor.ppv':")).expect("ordered");
    let mut listed: Vec<&str> = line.split('\'').skip(3).step_by(2).collect();
    let d = describe(include_str!("../sources/ppv.frost")).unwrap();
    let mut ours: Vec<&str> = d.inputs.iter().filter(|i| matches!(i.kind, InputKind::Mark | InputKind::Paint)).map(|i| i.name.as_str()).collect();
    listed.sort_unstable();
    ours.sort_unstable();
    assert_eq!(listed, ours);
}

/// The reference's example (web/public/doc.html, Settings) as written there.
#[test]
fn the_reference_example_runs() {
    let src = r#"
input upMark = mark("▲", themebull2) "Breakout"
input upBar = color(themesignal) "Breakout bar"
if not isna(upMark) and crossover(close, high[1]) {
  label(bar, 0, "▲\nBreakout", upMark, place = belowbar)
}
histogram(volume, "Volume", close > open ? upBar : na)
"#;
    let doc = include_str!("../../../web/public/doc.html");
    assert!(doc.contains("input upMark = mark(\"▲\", themebull2) \"Breakout\"") && doc.contains("histogram(volume, \"Volume\", close > open ? upBar : na)"));
    let out = go(src, &[]);
    assert!(out.plots[0].colors.as_ref().unwrap().iter().any(|c| f64::from(*c) == ink("themesignal")));
    assert!(go(src, &[f64::NAN, 0.0]).plots[0].colors.as_ref().unwrap().iter().all(|c| *c == 0), "the bar colour off");
}

/// Other built-ins' colours that are not a single line's (a line's colour is its plot's row in Style):
/// the EMA Ribbon's shading, FVG's blocks, Delivery %'s bars, the expected move's band.
#[test]
fn other_built_ins_list_their_shading_and_bar_colours_in_style() {
    for (src, names) in [
        (include_str!("../sources/emaribbon.frost"), &["bullColor", "bearColor", "neutralColor"][..]),
        (include_str!("../sources/fvg.frost"), &["bullColor", "bearColor"][..]),
        (include_str!("../sources/delivery.frost"), &["hot", "usual"][..]),
        (include_str!("../sources/expmove.frost"), &["shade"][..]),
    ] {
        let d = describe(src).unwrap();
        let paints: Vec<&str> = d.inputs.iter().filter(|i| i.kind == InputKind::Paint).map(|i| i.name.as_str()).collect();
        assert_eq!(paints, names);
    }
    // The ribbon's rising shade turned off: no stretch of it in that colour; the others still shaded.
    let n = 400;
    let time: Vec<f64> = (0..n).map(|i| 1_767_571_200_000.0 + i as f64 * 86_400_000.0).collect();
    let close: Vec<f64> = (0..n).map(|i| 100.0 + 20.0 * (i as f64 / 40.0).sin() + i as f64 * 0.05).collect();
    let (high, low): (Vec<f64>, Vec<f64>) = close.iter().map(|c| (c + 1.0, c - 1.0)).unzip();
    let b = Bars { time: &time, open: &close, high: &high, low: &low, close: &close, volume: &vec![1.0; n], buy: &[], others: &[] };
    let src = include_str!("../sources/emaribbon.frost");
    let at = describe(src).unwrap().inputs.iter().position(|i| i.name == "bullColor").unwrap();
    let shades = |inputs: &[f64]| -> Vec<u32> { run(src, inputs, &b, 2).unwrap().fills.iter().flat_map(|f| f.colors.clone().unwrap_or_default()).collect() };
    let bull = |c: &u32| (*c >> 8) == (theme_ink_named("themebull2").unwrap() >> 8);
    assert!(shades(&[]).iter().any(bull));
    let mut off = vec![f64::NAN; at + 1];
    off[at] = 0.0;
    let now = shades(&off);
    assert!(!now.iter().any(bull) && now.iter().any(|c| *c != 0));
}
