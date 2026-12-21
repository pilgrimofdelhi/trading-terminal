//! A plot's type, as TradingView's Style tab offers it: the same values drawn as a line, a step
//! line, an area, columns, a thin histogram, circles or crosses, joined across bars with no
//! value or broken there. The reader picks one per plot (`owner/plot=…,…,…,…,type`); left
//! alone, a plot draws as its study or script has it, by the chart's own code.

use crate::color::Color;
use crate::paint::Frame;
use tradoor_core::studies::Pattern;

/// Numbered as the page stores them (web/src/lib/study-style.ts `PLOT_TYPES`): 0 is the plot's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlotType {
    /// Joined across bars with no value.
    Line = 1,
    LineBreaks = 2,
    Step = 3,
    StepBreaks = 4,
    Area = 5,
    AreaBreaks = 6,
    /// Wide bars from the base, as the chart's volume.
    Columns = 7,
    /// Thin bars from the base, as wide as the plot's width.
    Histogram = 8,
    Circles = 9,
    Cross = 10,
    /// A step line with breaks, a diamond on each value.
    StepDiamonds = 11,
}

impl PlotType {
    pub fn from_code(code: &str) -> Option<Self> {
        Some(match code.trim() {
            "1" => Self::Line,
            "2" => Self::LineBreaks,
            "3" => Self::Step,
            "4" => Self::StepBreaks,
            "5" => Self::Area,
            "6" => Self::AreaBreaks,
            "7" => Self::Columns,
            "8" => Self::Histogram,
            "9" => Self::Circles,
            "10" => Self::Cross,
            "11" => Self::StepDiamonds,
            _ => return None,
        })
    }

    pub const fn code(self) -> u8 {
        self as u8
    }

    /// Bars standing on the base: the pane's range holds the base too.
    pub const fn is_bars(self) -> bool {
        matches!(self, Self::Columns | Self::Histogram)
    }

    /// Breaks where a bar has no value, rather than joining across it.
    const fn breaks(self) -> bool {
        matches!(self, Self::LineBreaks | Self::StepBreaks | Self::AreaBreaks | Self::StepDiamonds)
    }

    const fn step(self) -> bool {
        matches!(self, Self::Step | Self::StepBreaks | Self::StepDiamonds)
    }

    const fn area(self) -> bool {
        matches!(self, Self::Area | Self::AreaBreaks)
    }
}

/// Where and how a plot's values are drawn.
pub struct Plotting<'a> {
    /// A bar's middle.
    pub x: &'a dyn Fn(usize) -> f32,
    pub y: &'a dyn Fn(f64) -> f32,
    /// A bar's colour; None leaves the bar (and a line's stretch to it) out.
    pub ink: &'a dyn Fn(usize, f64) -> Option<Color>,
    /// Where an anchored line starts again: no line across it, whatever the type.
    pub turned: &'a dyn Fn(usize) -> bool,
    /// Where columns, histograms and areas stand: 0, kept within the pane.
    pub base: f32,
    /// A bar's room: a column is most of it.
    pub body: f32,
    pub width: f32,
    pub pattern: Pattern,
    /// A `clipspikes` scale's span: a bar past it stops at its edge.
    pub cut: Option<(f64, f64)>,
}

/// A line through `points` in its pattern.
pub(crate) fn stroke(f: &mut Frame, points: &[(f32, f32)], width: f32, color: Color, pattern: Pattern) {
    match pattern {
        Pattern::Solid => f.polyline(points, width, color),
        Pattern::Dashed => f.dashed_polyline(points, width, color, 6.0, 4.0),
        Pattern::Dotted => f.dashed_polyline(points, width, color, width.max(1.5), 3.0),
    }
}

/// `values` from bar `i0` to `i1` drawn as `ty`.
pub fn paint(f: &mut Frame, ty: PlotType, values: &[Option<f64>], i0: usize, i1: usize, p: &Plotting) {
    if values.is_empty() || i0 >= values.len() {
        return;
    }
    let end = i1.min(values.len() - 1);
    match ty {
        PlotType::Columns | PlotType::Histogram => {
            let w = if ty == PlotType::Columns { (p.body * 0.7).max(1.0 / f.dpr) } else { p.width.max(1.0 / f.dpr) };
            for i in i0..=end {
                let Some(v) = values[i] else { continue };
                let Some(c) = (p.ink)(i, v) else { continue };
                let v = p.cut.map_or(v, |(lo, hi)| v.clamp(lo, hi));
                let (x, y) = (f.snap((p.x)(i)), (p.y)(v));
                f.crisp_rect(x - w / 2.0, y.min(p.base), w, (y - p.base).abs().max(1.0 / f.dpr), c);
            }
        }
        PlotType::Circles | PlotType::Cross => {
            let r = p.width.max(1.0) + 1.5;
            for i in i0..=end {
                let Some(v) = values[i] else { continue };
                let Some(c) = (p.ink)(i, v) else { continue };
                let (x, y) = ((p.x)(i), (p.y)(v));
                if ty == PlotType::Circles {
                    f.circle(x, y, r - 1.0, c);
                } else {
                    let w = p.width.clamp(1.0, 2.0);
                    f.line(x - r, y, x + r, y, w, c);
                    f.line(x, y - r, x, y + r, w, c);
                }
            }
        }
        _ => paint_line(f, ty, values, i0, end, p),
    }
}

/// A line, step line or area: each stretch in the colour of the bar it ends at, the stretches of one colour
/// in a row drawn as one so a dashed pattern runs on across them.
fn paint_line(f: &mut Frame, ty: PlotType, values: &[Option<f64>], i0: usize, end: usize, p: &Plotting) {
    let mut run: Vec<(f32, f32)> = Vec::new();
    let mut run_ink: Option<Color> = None;
    let flush = |f: &mut Frame, run: &mut Vec<(f32, f32)>, ink: Option<Color>| {
        if let Some(c) = ink
            && run.len() > 1
            && p.width > 0.0
        {
            stroke(f, run, p.width, c, p.pattern);
        }
        run.clear();
    };
    let mut prev: Option<(f32, f32)> = None;
    for i in i0..=end {
        let Some(v) = values[i] else {
            if ty.breaks() {
                flush(f, &mut run, run_ink);
                prev = None;
            }
            continue;
        };
        if (p.turned)(i) {
            flush(f, &mut run, run_ink);
            prev = None;
        }
        let point = ((p.x)(i), (p.y)(v));
        let ink = (p.ink)(i, v);
        if ty == PlotType::StepDiamonds
            && let Some(c) = ink
        {
            let r = p.width.max(1.0) + 2.0;
            let (x, y) = point;
            f.triangle((x - r, y), (x, y - r), (x + r, y), c);
            f.triangle((x - r, y), (x, y + r), (x + r, y), c);
        }
        if let Some(from) = prev {
            // The stretch in the later bar's colour; a different colour starts a new run.
            if ink != run_ink {
                let last = run.last().copied();
                flush(f, &mut run, run_ink);
                run.extend(last);
                run_ink = ink;
            }
            if run.is_empty() {
                run.push(from);
            }
            let corner = (point.0, from.1);
            if let Some(c) = ink.filter(|_| ty.area()) {
                let shade = area_shade(c);
                let (a, b) = if ty.step() { (corner, point) } else { (from, point) };
                shade_to(f, a, b, p.base, shade);
            }
            if ty.step() {
                run.push(corner);
            }
            run.push(point);
        } else {
            flush(f, &mut run, run_ink);
            run_ink = ink;
            run.push(point);
        }
        prev = Some(point);
    }
    flush(f, &mut run, run_ink);
}

/// An area's shade under its line: a seventh of a solid colour, a quarter of a see-through one (a solid
/// shade of a faint bar colour hid the line in it).
pub fn area_shade(c: Color) -> Color {
    if c.a == 255 { c.with_alpha(0x26) } else { c.faded(0x40) }
}

/// The space between a line's stretch from `a` to `b` and the base, in two triangles (or four where it
/// crosses the base, so none of it is shaded twice).
fn shade_to(f: &mut Frame, a: (f32, f32), b: (f32, f32), base: f32, color: Color) {
    let (d0, d1) = (a.1 - base, b.1 - base);
    if d0 * d1 < 0.0 {
        let t = d0 / (d0 - d1);
        let m = (a.0 + t * (b.0 - a.0), base);
        f.triangle(a, (a.0, base), m, color);
        f.triangle(m, b, (b.0, base), color);
    } else {
        f.triangle(a, b, (a.0, base), color);
        f.triangle(b, (b.0, base), (a.0, base), color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INK: Color = Color { r: 10, g: 20, b: 30, a: 255 };

    fn frame() -> Frame {
        let mut f = Frame::default();
        f.begin(400.0, 200.0, 1.0, Color::rgba(0x0000_00ff));
        f
    }

    /// Bars 10 px apart from x = 10, a value v at y = 100 − v, the base at 100.
    fn plotting<'a>(x: &'a dyn Fn(usize) -> f32, y: &'a dyn Fn(f64) -> f32, ink: &'a dyn Fn(usize, f64) -> Option<Color>, turned: &'a dyn Fn(usize) -> bool) -> Plotting<'a> {
        Plotting { x, y, ink, turned, base: 100.0, body: 10.0, width: 2.0, pattern: Pattern::Solid, cut: None }
    }

    fn inked(f: &Frame, c: Color) -> Vec<(f32, f32)> {
        f.colors.chunks(4).zip(f.positions.chunks(2)).filter(|(k, _)| *k == [c.r, c.g, c.b, c.a]).map(|(_, p)| (p[0], p[1])).collect()
    }

    /// Whether a triangle in `c` reaches from x = `a` to x = `b`: a stroke or shade across that stretch.
    fn spans(f: &Frame, c: Color, a: f32, b: f32) -> bool {
        let xs = inked(f, c);
        xs.chunks(3).any(|t| t.iter().map(|p| p.0).fold(f32::MAX, f32::min) <= a + 1.0 && t.iter().map(|p| p.0).fold(f32::MIN, f32::max) >= b - 1.0)
    }

    fn draw(ty: PlotType, values: &[Option<f64>]) -> Frame {
        let mut f = frame();
        let (x, y) = (|i: usize| 10.0 + 10.0 * i as f32, |v: f64| 100.0 - v as f32);
        let (ink, turned) = (|_: usize, _: f64| Some(INK), |_: usize| false);
        paint(&mut f, ty, values, 0, values.len() - 1, &plotting(&x, &y, &ink, &turned));
        f
    }

    #[test]
    fn codes_read_back_and_anything_else_is_the_plots_own() {
        for code in 1..=11u8 {
            assert_eq!(PlotType::from_code(&code.to_string()).map(PlotType::code), Some(code));
        }
        for other in ["", "0", "12", "x", "-1"] {
            assert_eq!(PlotType::from_code(other), None);
        }
    }

    #[test]
    fn columns_stand_on_the_base_and_reach_their_value() {
        let f = draw(PlotType::Columns, &[Some(40.0), Some(-20.0), None, Some(10.0)]);
        let pts = inked(&f, INK);
        // Three columns, two triangles each; none at the bar with no value.
        assert_eq!(pts.len(), 3 * 6);
        let at = |x0: f32| pts.iter().filter(|p| (p.0 - x0).abs() <= 4.0).map(|p| p.1).fold((f32::MAX, f32::MIN), |(lo, hi), y| (lo.min(y), hi.max(y)));
        assert_eq!(at(10.0), (60.0, 100.0), "from the base up to 40");
        assert_eq!(at(20.0), (100.0, 120.0), "from the base down to −20");
        assert!(pts.iter().all(|p| (p.0 - 40.0).abs() > 4.0 || (p.0 - 50.0).abs() > 4.0));
        // Most of the bar's room wide: 7 of 10 px.
        let w = pts.iter().filter(|p| p.0 < 15.0).map(|p| p.0).fold(f32::MIN, f32::max) - pts.iter().filter(|p| p.0 < 15.0).map(|p| p.0).fold(f32::MAX, f32::min);
        assert_eq!(w, 7.0);
    }

    #[test]
    fn a_histogram_is_as_thin_as_its_width_and_a_cut_bar_stops_at_the_cut() {
        let mut f = frame();
        let (x, y) = (|i: usize| 10.0 + 10.0 * i as f32, |v: f64| 100.0 - v as f32);
        let (ink, turned) = (|_: usize, _: f64| Some(INK), |_: usize| false);
        let p = Plotting { cut: Some((0.0, 50.0)), ..plotting(&x, &y, &ink, &turned) };
        paint(&mut f, PlotType::Histogram, &[Some(90.0)], 0, 0, &p);
        let pts = inked(&f, INK);
        let (l, r) = pts.iter().fold((f32::MAX, f32::MIN), |(l, r), p| (l.min(p.0), r.max(p.0)));
        assert_eq!(r - l, 2.0, "two px: its width");
        assert_eq!(pts.iter().map(|p| p.1).fold(f32::MAX, f32::min), 50.0, "cut at 50");
    }

    #[test]
    fn a_line_joins_across_a_gap_and_one_with_breaks_does_not() {
        let values = [Some(10.0), Some(20.0), None, Some(30.0), Some(40.0)];
        let (joined, broken) = (draw(PlotType::Line, &values), draw(PlotType::LineBreaks, &values));
        assert!(spans(&joined, INK, 20.0, 40.0), "joined across the gap");
        assert!(!spans(&broken, INK, 20.0, 40.0) && !spans(&broken, INK, 20.0, 30.0), "broken at the gap");
        assert!(spans(&broken, INK, 40.0, 50.0) && spans(&broken, INK, 10.0, 20.0), "drawn either side of it");
    }

    #[test]
    fn a_step_line_holds_each_value_to_the_next_bar() {
        let f = draw(PlotType::Step, &[Some(10.0), Some(30.0)]);
        let pts = inked(&f, INK);
        // Flat at y = 90 from x 10 to 20, then up to y = 70 at x = 20: no slanted stretch.
        assert!(pts.iter().any(|p| (p.0 - 20.0).abs() < 1.5 && (p.1 - 90.0).abs() < 1.5), "the corner");
        assert!(!pts.iter().any(|p| p.0 > 12.0 && p.0 < 18.0 && p.1 < 85.0), "no slant between the bars");
    }

    #[test]
    fn an_area_shades_down_to_the_base_in_a_paler_colour_and_breaks_at_a_gap() {
        let f = draw(PlotType::AreaBreaks, &[Some(20.0), Some(20.0), None, Some(20.0), Some(20.0)]);
        let shade = inked(&f, area_shade(INK));
        assert!(!shade.is_empty() && shade.iter().all(|p| p.1 >= 80.0 && p.1 <= 100.0), "from the line to the base");
        assert!(shade.iter().any(|p| p.1 == 100.0), "reaching the base");
        assert!(!spans(&f, area_shade(INK), 20.0, 40.0), "none across the gap");
        let joined = draw(PlotType::Area, &[Some(20.0), Some(20.0), None, Some(20.0)]);
        assert!(spans(&joined, area_shade(INK), 20.0, 40.0), "joined, it shades across");
        // An area across the base: shaded either side of it, not over it twice.
        let crossing = inked(&draw(PlotType::Area, &[Some(20.0), Some(-20.0)]), area_shade(INK));
        assert_eq!(area_shade(Color::rgba(0x1020_3080)).a, 0x20, "a quarter of a faint colour");
        assert_eq!(crossing.len(), 6);
    }

    #[test]
    fn circles_and_crosses_mark_each_value_alone() {
        let circles = inked(&draw(PlotType::Circles, &[Some(10.0), None, Some(30.0)]), INK);
        assert!(circles.iter().all(|p| (p.0 - 10.0).abs() <= 4.0 || (p.0 - 30.0).abs() <= 4.0), "about each value, nothing between");
        assert!(circles.iter().any(|p| (p.0 - 30.0).abs() <= 4.0 && (p.1 - 70.0).abs() <= 4.0));
        let crosses = inked(&draw(PlotType::Cross, &[Some(10.0), Some(30.0)]), INK);
        assert!(!crosses.is_empty() && crosses.iter().all(|p| (p.0 - 10.0).abs() <= 4.0 || (p.0 - 20.0).abs() <= 4.0));
    }

    #[test]
    fn a_bar_with_no_colour_is_left_out_and_each_stretch_takes_its_later_bars() {
        let mut f = frame();
        let other = Color::rgba(0x9988_77ff);
        let (x, y) = (|i: usize| 10.0 + 10.0 * i as f32, |v: f64| 100.0 - v as f32);
        let ink = |i: usize, _: f64| match i {
            1 => None,
            3 => Some(other),
            _ => Some(INK),
        };
        let turned = |_: usize| false;
        paint(&mut f, PlotType::Line, &[Some(10.0), Some(10.0), Some(10.0), Some(10.0)], 0, 3, &plotting(&x, &y, &ink, &turned));
        assert!(!spans(&f, INK, 10.0, 20.0), "the stretch to bar 1 is not drawn");
        assert!(spans(&f, INK, 20.0, 30.0), "the stretch to bar 2 is");
        assert!(spans(&f, other, 30.0, 40.0) && !spans(&f, other, 20.0, 30.0) && !spans(&f, INK, 30.0, 40.0), "bar 3's stretch in its colour alone");
    }
}
