//! Drawing tools: what each kind is, how it is styled, and how it is painted.

use tradoor_core::num::Within;
use tradoor_core::format::fixed;
use tradoor_core::format::{format_billions, format_compact, format_price};
use tradoor_core::studies::Group;
use tradoor_core::ChartTimeframe;

use crate::color::Color;
use crate::glyphs;
use crate::freehand;
use crate::geometry::{distance_to_drawing, distance_to_segment};
use crate::paint::{Align, Baseline, Frame, Rect, BOLD, FONT_SHIFT, ITALIC, WORD_FONTS};
use crate::scale::PriceScale;
use crate::theme::Theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DrawingKind {
    Path,
    Brush,
    Trendline,
    Horizontal,
    /// A time, top to bottom of the pane.
    Vertical,
    /// A horizontal and a vertical through one point.
    Cross,
    Ray,
    Rect,
    Fib,
    Text,
    Measure,
    Long,
    Short,
    Channel,
    /// A ring around one point, its label inside: a swing marked, as the
    /// Signal panel marks a pattern's drives.
    Circle,
    /// A circle from its centre out to a point on it.
    Disk,
    /// An ellipse in the box of two opposite corners.
    Ellipse,
    Triangle,
    /// A rectangle along any slope: one side's two ends, then how far it reaches.
    RotRect,
    /// From one end to the other through a third point.
    Arc,
    /// From one end to the other, bent towards a third point.
    Curve,
    /// From one end to the other, bent towards a third point and then a fourth.
    DCurve,
    /// The closes between two times fitted to a line, with bands two standard deviations out.
    Regression,
    /// A trendline and a level, the band between them.
    Flat,
    /// A trendline and a second line from a third point, its slope mirrored.
    Disjoint,
    /// A median line from a pivot through the middle of two swings, and a parallel through each.
    Pitchfork,
    /// A pitchfork from halfway up the pivot's swing.
    Schiff,
    /// A pitchfork from halfway along the pivot's swing.
    ModSchiff,
    /// A thick arrow from one point to another.
    Marker,
    /// An arrow under a bar, pointing up at it.
    MarkUp,
    /// An arrow over a bar, pointing down at it.
    MarkDown,
    /// The price at a point, in a tag pointing at it.
    PriceLabel,
    /// A line from a price out to a tag that reads it.
    PriceNote,
    /// A note in a box, with a line to what it is about.
    Callout,
    Flag,
    Pin,
    /// Fib levels of one move projected from a third point: where a trend may run to.
    FibExt,
    /// Vertical lines a Fibonacci number of the first span's bars on.
    FibTime,
    /// Rings round a point at the fib ratios of the distance to a second.
    FibCircles,
    /// Lines out from a point at the fib ratios of a move's rise and of its run.
    FibFan,
    /// A box cut at the Gann ratios both ways.
    GannBox,
    /// Lines out from a point at the Gann angles of a move: 1×1, 1×2, 2×1 and on.
    GannFan,
    /// A post with a note on it.
    Signpost,
    /// A note in a bubble.
    Comment,
    /// The volume-weighted average price from one bar on.
    AnchoredVwap,
    /// The volume traded at each price between two times.
    VolumeProfile,
    /// The volume traded at each price from one bar to the newest.
    AnchoredProfile,
    /// The bars between two times, copied faintly to a third point: a past move laid where it might repeat.
    BarsPattern,
    /// A harmonic pattern's five turns, X to D, its two legs' triangles filled and their ratios on dotted guides.
    Xabcd,
    /// A harmonic pattern measured from X: C as an extension of XA, D as a retracement of XC.
    Cypher,
    /// Seven turns: the shoulders and head with the troughs between, and a neckline through the troughs.
    HeadShoulders,
    /// Four turns, A to D, the two retracements' ratios on dotted guides.
    Abcd,
    /// Four turns narrowing, with a line through each side's two run on to where they meet.
    TrianglePattern,
    /// Seven turns: three drives with two retracements between, each drive's ratio to the last.
    ThreeDrives,
    /// An Elliott impulse: the start, then waves (1) to (5).
    Elliott5,
    /// An Elliott correction: the start, then (A), (B), (C).
    Elliott3,
    /// An Elliott triangle: the start, then (A) to (E).
    ElliottTri,
    /// An Elliott double combination: the start, then (W), (X), (Y).
    ElliottWxy,
    /// An Elliott triple combination: the start, then (W), (X), (Y), (X), (Z).
    ElliottWxyxz,
    /// Vertical lines one span apart, from the first point on.
    CyclicLines,
    /// Arcs a span wide, end to end along the first point's price, across the chart.
    TimeCycles,
    /// A sine wave: a crest at the first point, a trough at the second, across the chart.
    SineLine,
}

impl DrawingKind {
    pub const ALL: [DrawingKind; 62] = [
        Self::Path,
        Self::Brush,
        Self::Trendline,
        Self::Horizontal,
        Self::Vertical,
        Self::Cross,
        Self::Ray,
        Self::Rect,
        Self::Fib,
        Self::Text,
        Self::Measure,
        Self::Long,
        Self::Short,
        Self::Channel,
        Self::Circle,
        Self::Disk,
        Self::Ellipse,
        Self::Triangle,
        Self::RotRect,
        Self::Arc,
        Self::Curve,
        Self::DCurve,
        Self::Regression,
        Self::Flat,
        Self::Disjoint,
        Self::Pitchfork,
        Self::Schiff,
        Self::ModSchiff,
        Self::Marker,
        Self::MarkUp,
        Self::MarkDown,
        Self::PriceLabel,
        Self::PriceNote,
        Self::Callout,
        Self::Flag,
        Self::Pin,
        Self::FibExt,
        Self::FibTime,
        Self::FibCircles,
        Self::FibFan,
        Self::GannBox,
        Self::GannFan,
        Self::Signpost,
        Self::Comment,
        Self::AnchoredVwap,
        Self::VolumeProfile,
        Self::AnchoredProfile,
        Self::BarsPattern,
        Self::Xabcd,
        Self::Cypher,
        Self::HeadShoulders,
        Self::Abcd,
        Self::TrianglePattern,
        Self::ThreeDrives,
        Self::Elliott5,
        Self::Elliott3,
        Self::ElliottTri,
        Self::ElliottWxy,
        Self::ElliottWxyxz,
        Self::CyclicLines,
        Self::TimeCycles,
        Self::SineLine,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Path => "path",
            Self::Brush => "brush",
            Self::Trendline => "trendline",
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
            Self::Cross => "cross",
            Self::Ray => "ray",
            Self::Rect => "rect",
            Self::Fib => "fib",
            Self::Text => "text",
            Self::Measure => "measure",
            Self::Long => "long",
            Self::Short => "short",
            Self::Channel => "channel",
            Self::Circle => "circle",
            Self::Disk => "disk",
            Self::Ellipse => "ellipse",
            Self::Triangle => "triangle",
            Self::RotRect => "rotrect",
            Self::Arc => "arc",
            Self::Curve => "curve",
            Self::DCurve => "dcurve",
            Self::Regression => "regression",
            Self::Flat => "flat",
            Self::Disjoint => "disjoint",
            Self::Pitchfork => "pitchfork",
            Self::Schiff => "schiff",
            Self::ModSchiff => "mschiff",
            Self::Marker => "marker",
            Self::MarkUp => "markup",
            Self::MarkDown => "markdown",
            Self::PriceLabel => "pricelabel",
            Self::PriceNote => "pricenote",
            Self::Callout => "callout",
            Self::Flag => "flag",
            Self::Pin => "pin",
            Self::FibExt => "fibext",
            Self::FibTime => "fibtime",
            Self::FibCircles => "fibcircles",
            Self::FibFan => "fibfan",
            Self::GannBox => "gannbox",
            Self::GannFan => "gannfan",
            Self::Signpost => "signpost",
            Self::Comment => "comment",
            Self::AnchoredVwap => "avwap",
            Self::VolumeProfile => "vprofile",
            Self::AnchoredProfile => "avprofile",
            Self::BarsPattern => "barspattern",
            Self::Xabcd => "xabcd",
            Self::Cypher => "cypher",
            Self::HeadShoulders => "headshoulders",
            Self::Abcd => "abcd",
            Self::TrianglePattern => "tripattern",
            Self::ThreeDrives => "threedrives",
            Self::Elliott5 => "elliott5",
            Self::Elliott3 => "elliott3",
            Self::ElliottTri => "elliotttri",
            Self::ElliottWxy => "elliottwxy",
            Self::ElliottWxyxz => "elliottwxyxz",
            Self::CyclicLines => "cyclic",
            Self::TimeCycles => "timecycles",
            Self::SineLine => "sine",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    /// Anchors the kind takes — the minimum for a path or brush.
    pub fn arity(self) -> usize {
        match self {
            Self::Horizontal | Self::Vertical | Self::Cross | Self::Ray | Self::Text | Self::Circle | Self::MarkUp | Self::MarkDown | Self::PriceLabel | Self::Flag | Self::Pin | Self::Signpost | Self::Comment | Self::AnchoredVwap | Self::AnchoredProfile => 1,
            Self::Long | Self::Short | Self::Channel | Self::Triangle | Self::RotRect | Self::Arc | Self::Curve | Self::Flat | Self::Disjoint | Self::Pitchfork | Self::Schiff | Self::ModSchiff | Self::FibExt | Self::BarsPattern => 3,
            Self::DCurve => 4,
            k if k.is_pattern() => k.turn_labels().len(),
            _ => 2,
        }
    }

    /// A chart pattern or an Elliott wave: turns joined in order, each named.
    pub fn is_pattern(self) -> bool {
        matches!(self, Self::Xabcd | Self::Cypher | Self::HeadShoulders | Self::Abcd | Self::TrianglePattern | Self::ThreeDrives) || self.is_wave()
    }

    pub fn is_wave(self) -> bool {
        matches!(self, Self::Elliott5 | Self::Elliott3 | Self::ElliottTri | Self::ElliottWxy | Self::ElliottWxyxz)
    }

    /// A pattern's name for each of its turns, one a click; blank for those not named.
    pub fn turn_labels(self) -> &'static [&'static str] {
        match self {
            Self::Xabcd | Self::Cypher => &["X", "A", "B", "C", "D"],
            Self::HeadShoulders => &["", "Left Shoulder", "", "Head", "", "Right Shoulder", ""],
            Self::Abcd | Self::TrianglePattern => &["A", "B", "C", "D"],
            Self::ThreeDrives => &["", "", "", "", "", "", ""],
            Self::Elliott5 => &["", "(1)", "(2)", "(3)", "(4)", "(5)"],
            Self::Elliott3 => &["", "(A)", "(B)", "(C)"],
            Self::ElliottTri => &["", "(A)", "(B)", "(C)", "(D)", "(E)"],
            Self::ElliottWxy => &["", "(W)", "(X)", "(Y)"],
            Self::ElliottWxyxz => &["", "(W)", "(X)", "(Y)", "(X)", "(Z)"],
            _ => &[],
        }
    }

    pub fn open_ended(self) -> bool {
        matches!(self, Self::Path | Self::Brush)
    }

    pub fn is_position(self) -> bool {
        matches!(self, Self::Long | Self::Short)
    }

    /// Read off the candles — a position's prices, a VWAP or a profile of their
    /// volume, a copy of their bars — so drawn on the price pane only.
    pub fn on_candles(self) -> bool {
        matches!(self, Self::Long | Self::Short | Self::AnchoredVwap | Self::VolumeProfile | Self::AnchoredProfile | Self::BarsPattern)
    }
}

/// A fib's 24 levels before anyone changes them: the ratio in thousandths, then
/// the colour, its top byte 1 for the usual seven drawn. The page's table
/// (`drawing-options.ts`) is the same.
const FIB_DEFAULTS: [(u16, u32); 24] = [
    (0, 0x01_787b86),
    (236, 0x01_f23645),
    (382, 0x01_ff9800),
    (500, 0x01_4caf50),
    (618, 0x01_089981),
    (650, 0x00_ff9800),
    (786, 0x01_00bcd4),
    (1000, 0x01_787b86),
    (1272, 0x00_9c27b0),
    (1414, 0x00_f23645),
    (1618, 0x00_2962ff),
    (2000, 0x00_089981),
    (2272, 0x00_ff9800),
    (2414, 0x00_4caf50),
    (2618, 0x00_f23645),
    (3000, 0x00_00bcd4),
    (3272, 0x00_787b86),
    (3414, 0x00_2962ff),
    (3618, 0x00_9c27b0),
    (4000, 0x00_f23645),
    (4236, 0x00_e91e63),
    (4414, 0x00_9c27b0),
    (4618, 0x00_ff9800),
    (4764, 0x00_089981),
];

pub const FIB_LEVELS: [f64; 7] = [0.0, 0.236, 0.382, 0.5, 0.618, 0.786, 1.0];
pub const MAX_POINTS: usize = 2000;
/// A circle's radius on screen, whatever the zoom: it marks a bar, not a range.
const CIRCLE_PX: f32 = 11.0;
/// The narrowest a position box is drawn, so a fresh one is never a sliver.
const MIN_POSITION_WIDTH: f32 = 40.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    /// Epoch ms, on the candles' time axis.
    pub time: f64,
    pub price: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Dash {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

impl Dash {
    pub fn parse(s: &str) -> Self {
        match s {
            "dashed" => Self::Dashed,
            "dotted" => Self::Dotted,
            _ => Self::Solid,
        }
    }
}

/// One line of a fib or a channel: where it sits between the two main lines.
#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    pub value: f64,
    pub on: bool,
    pub color: Option<Color>,
    pub dash: Dash,
}

impl Level {
    /// `value,on,color,dash` lines joined by `|` — `0.5,1,#ff6d00,dashed|…`.
    pub fn parse_list(s: &str) -> Vec<Level> {
        s.split('|')
            .filter_map(|item| {
                let mut parts = item.split(',');
                let value = tradoor_core::format::parse_number(parts.next()?.trim()).filter(|v| v.is_finite())?;
                let on = parts.next().is_none_or(|p| p.trim() != "0");
                let color = parts.next().and_then(Color::parse);
                let dash = parts.next().map_or(Dash::Solid, |d| Dash::parse(d.trim()));
                Some(Level { value, on, color, dash })
            })
            .collect()
    }
}

/// A fib's own settings beyond its levels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FibStyle {
    /// The dashed line between its two ends, its width and dash.
    pub trend: bool,
    pub trend_width: f32,
    pub trend_dash: Dash,
    /// Measured from its second end: 0 there, 1 at the first.
    pub reverse: bool,
    /// What each level's label shows: its price, its ratio (as a percent or not).
    pub prices: bool,
    pub ratios: bool,
    pub percent: bool,
    /// Where the level labels sit: 0 left, 1 centre, 2 right; 0 above the line, 1 on it, 2 below.
    pub label_h: u8,
    pub label_v: u8,
    /// The drawing's text, and where it sits in the fib: across, then 0 top, 1 middle, 2 bottom.
    pub text: bool,
    pub text_h: u8,
    pub text_v: u8,
    /// Levels as ratios of the move's log prices, as a log scale shows them.
    pub log: bool,
}

impl Default for FibStyle {
    fn default() -> Self {
        Self { trend: true, trend_width: 1.0, trend_dash: Dash::Dashed, reverse: false, prices: true, ratios: true, percent: false, label_h: 0, label_v: 0, text: true, text_h: 1, text_v: 1, log: false }
    }
}

/// `left`/`top` 0, `center`/`middle` 1, `right`/`bottom` 2.
fn place(value: &str) -> u8 {
    match value.as_bytes().first() {
        Some(b'c' | b'm') => 1,
        Some(b'r' | b'b') => 2,
        _ => 0,
    }
}

/// One of a profile's lines: its POC, value area edges, or their developing
/// paths. `on,color,width,dash` — `1,#ffffff,1,solid`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineSpec {
    pub on: bool,
    pub color: Option<Color>,
    pub width: f32,
    pub dash: Dash,
}

impl LineSpec {
    pub fn parse(s: &str) -> Self {
        let mut parts = s.split(',').map(str::trim);
        let on = parts.next().is_none_or(|p| p != "0");
        let color = parts.next().and_then(Color::parse);
        let width = parts.next().and_then(tradoor_core::format::parse_number).filter(|w| *w > 0.0).map_or(1.0, |w| w.min(8.0) as f32);
        Self { on, color, width, dash: parts.next().map_or(Dash::Solid, Dash::parse) }
    }

    const fn off() -> Self {
        Self { on: false, color: None, width: 1.0, dash: Dash::Solid }
    }
}

/// What a profile's rows show: buying and selling side by side, the two
/// together, or the one less the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ProfileVolume {
    #[default]
    UpDown,
    Total,
    Delta,
}

/// A volume profile's inputs and look.
#[derive(Clone, Debug, PartialEq)]
pub struct ProfileStyle {
    /// Rows from the low to the high, or ticks a row when `by_ticks`.
    pub rows: u32,
    pub by_ticks: bool,
    pub volume: ProfileVolume,
    /// The share of the volume in the value area, 0 to 1.
    pub value_area: f64,
    /// The histogram drawn at all: off, the lines alone.
    pub bars: bool,
    /// Each row's figure by its bar.
    pub values: bool,
    pub values_color: Option<Color>,
    /// The longest row's length, a share of the box's width.
    pub width: f32,
    /// Rows grow from the box's right edge; `None`: as the kind has it.
    pub right: Option<bool>,
    pub up: Option<Color>,
    pub down: Option<Color>,
    pub va_up: Option<Color>,
    pub va_down: Option<Color>,
    pub poc: LineSpec,
    pub vah: LineSpec,
    pub val: LineSpec,
    pub dev_poc: LineSpec,
    pub dev_va: LineSpec,
    pub box_color: Option<Color>,
    /// The POC and value area's prices on the price scale; `None`: as the kind has it.
    pub scale_labels: Option<bool>,
}

impl Default for ProfileStyle {
    fn default() -> Self {
        Self {
            rows: 24,
            by_ticks: false,
            volume: ProfileVolume::UpDown,
            value_area: 0.7,
            bars: true,
            values: false,
            values_color: None,
            width: 0.3,
            right: None,
            up: None,
            down: None,
            va_up: None,
            va_down: None,
            poc: LineSpec { on: true, ..LineSpec::off() },
            vah: LineSpec::off(),
            val: LineSpec::off(),
            dev_poc: LineSpec::off(),
            dev_va: LineSpec::off(),
            box_color: None,
            scale_labels: None,
        }
    }
}

/// The pane below the candles a drawing is kept in: a built-in study's, by
/// its group (`pct` for RSI and Stoch RSI, `oi`…), or a script's own, by the
/// script's kind (`fx-tradoor.rsiribbon`) — the same whatever its settings or
/// its place among the chart's scripts, so the drawing finds its pane again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaneKey {
    Study(Group),
    Script(String),
}

/// The longest script kind a drawing keeps: `fx-` and a 64-character id, with room.
pub const PANE_KEY_MAX: usize = 80;

impl PaneKey {
    pub fn parse(value: &str) -> Option<Self> {
        let study = [Group::Pct, Group::Stoch, Group::Macd, Group::Atr, Group::Oi, Group::Delta, Group::Cvd, Group::Volume].into_iter().find(|g| g.as_str() == value);
        let script = || {
            let safe = value.len() > 3 && value.len() <= PANE_KEY_MAX && value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.' || b == b'_');
            (value.starts_with("fx-") && safe).then(|| Self::Script(value.to_string()))
        };
        study.map(Self::Study).or_else(script)
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Study(group) => group.as_str(),
            Self::Script(kind) => kind,
        }
    }
}

/// The letters of a drawing's text from `from` up to `to`, in a colour of their
/// own. Counted as the page counts them, in UTF-16 units of the text as typed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextRun {
    pub from: u32,
    pub to: u32,
    pub color: Color,
}

/// The most runs of colour one text keeps.
pub const MAX_RUNS: usize = 300;

impl TextRun {
    /// `from-to:#rrggbb` a run, `|` between them; those that make no sense left out.
    fn parse_list(value: &str) -> Vec<Self> {
        let run = |part: &str| {
            let (span, color) = part.split_once(':')?;
            let (from, to) = span.split_once('-')?;
            let run = Self { from: from.parse().ok()?, to: to.parse().ok()?, color: Color::parse(color)? };
            (run.to > run.from).then_some(run)
        };
        value.split('|').filter_map(run).take(MAX_RUNS).collect()
    }
}

/// How a drawing looks — every field optional, falling back to the theme and to
/// what suits its kind. Keys and values come from the page as strings.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct DrawingStyle {
    pub color: Option<Color>,
    pub width: Option<f32>,
    pub dash: Dash,
    pub fill: Option<Color>,
    pub fill_on: Option<bool>,
    pub extend_left: Option<bool>,
    pub extend_right: Option<bool>,
    pub left_arrow: bool,
    pub right_arrow: bool,
    pub text_color: Option<Color>,
    pub text_size: Option<f32>,
    pub text_bg: Option<Color>,
    /// Words in colours of their own, in a text, a callout, a comment and a
    /// signpost; the rest is in `text_color`.
    pub text_runs: Vec<TextRun>,
    /// Where its text sits, as TradingView's two "Text alignment" lists have it:
    /// across (`textV`: top 0, middle 1, bottom 2) and along (`textH`: left 0,
    /// center 1, right 2). `None` for a drawing saved before they were offered:
    /// its text stays where it always was (see [`text_place`]).
    pub text_v: Option<u8>,
    pub text_h: Option<u8>,
    pub bold: bool,
    pub italic: bool,
    /// The font its words are in, 1 + its place in [`WORD_FONTS`]; 0, the chart's.
    pub font: u8,
    /// Its text broken into lines to fit, as TradingView's "Text wrap": a box's
    /// at its inside width, any other's at `wrap_w` (px, [`WRAP_PX`] unset).
    pub wrap: bool,
    pub wrap_w: Option<f32>,
    pub middle: bool,
    pub price_labels: bool,
    /// A level's name at its right end, before its price, not at its left: the trading lines'.
    pub label_right: bool,
    /// A level drawn from the last bar on, not across the candles; its point's time is not read.
    pub from_last: bool,
    /// The page's own line that a drag takes hold of without its being picked first: one whose move is no trade.
    pub grab: bool,
    pub stats: bool,
    /// A trendline's angle on screen, from a level line at its first end.
    pub angle: bool,
    pub levels: Option<Vec<Level>>,
    pub level_labels: Option<bool>,
    pub fib: FibStyle,
    /// A measure of the price only (`p`) or the time only (`t`); both when unset.
    pub axis: Option<u8>,
    /// An arrow mark drawn at its bar rather than its price: under the low pointing up, over the high pointing down.
    pub at_bar: bool,
    // Positions.
    pub profit_fill: Option<Color>,
    pub stop_fill: Option<Color>,
    pub profit_line: Option<Color>,
    pub stop_line: Option<Color>,
    pub account: Option<f64>,
    pub risk: Option<f64>,
    pub risk_cash: bool,
    pub lot: Option<f64>,
    pub leverage: Option<f64>,
    /// Sized by its margin: moving the stop changes what it risks, not its size.
    pub by_margin: bool,
    pub margin: Option<f64>,
    pub qty_decimals: Option<usize>,
    /// A position's partial takes (`t`), partial cuts (`c`) and adds (`a`):
    /// each a price and a percent of the entry's size.
    pub legs: Vec<(u8, f64, f64)>,
    pub compact: bool,
    /// A position's figures stay up; otherwise they show on hover or selection.
    pub always_stats: bool,
    /// Shown but not picked up: the pointer passes through it.
    pub locked: bool,
    /// A brush stroke drawn smooth, its corners kept (unset: on), or point to
    /// point as the hand went.
    pub smooth: Option<bool>,
    /// The lower pane it is drawn in, on that pane's values; `None` in the price pane.
    pub pane: Option<PaneKey>,
    // Anchored VWAP.
    /// What of each bar is averaged, as the VWAP study numbers it: 0 (H+L+C)/3,
    /// then open, high, low, close, (H+L)/2, (O+H+L+C)/4, (H+L+C+C)/4.
    pub source: u8,
    /// Bands at a percent of the VWAP rather than at standard deviations.
    pub band_percent: bool,
    /// Up to three bands: a multiple each, whether drawn, its colour and dash.
    pub bands: Option<Vec<Level>>,
    pub profile: ProfileStyle,
}

impl DrawingStyle {
    /// Read `(key, value)` pairs; unknown keys and unreadable values are skipped.
    pub fn from_pairs<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        let mut s = Self::default();
        for (key, value) in pairs {
            s.set(key, value);
        }
        s
    }

    pub fn set(&mut self, key: &str, value: &str) {
        let flag = || matches!(value, "1" | "true");
        let color = || Color::parse(value);
        let num = || tradoor_core::format::parse_number(value.trim()).filter(|v| v.is_finite());
        let size = || num().map(|v| v as f32).filter(|v| *v > 0.0);
        match key {
            "color" => self.color = color(),
            "width" => self.width = size().map(|w| w.min(8.0)),
            "dash" => self.dash = Dash::parse(value),
            "fill" => self.fill = color(),
            "fillOn" => self.fill_on = Some(flag()),
            "extendLeft" => self.extend_left = Some(flag()),
            "extendRight" => self.extend_right = Some(flag()),
            "leftArrow" => self.left_arrow = flag(),
            "rightArrow" => self.right_arrow = flag(),
            "textColor" => self.text_color = color(),
            "textSize" => self.text_size = size().map(|s| s.within(6.0, 40.0)),
            "textBg" => self.text_bg = color(),
            "textRuns" => self.text_runs = TextRun::parse_list(value),
            "middle" => self.middle = flag(),
            "priceLabels" => self.price_labels = flag(),
            "labelRight" => self.label_right = flag(),
            "fromLast" => self.from_last = flag(),
            "grab" => self.grab = flag(),
            "stats" => self.stats = flag(),
            "angle" => self.angle = flag(),
            "levels" => self.levels = Some(Level::parse_list(value)),
            "levelLabels" => self.level_labels = Some(flag()),
            "trendOn" => self.fib.trend = flag(),
            "trendWidth" => self.fib.trend_width = size().map_or(1.0, |w| w.min(8.0)),
            "trendDash" => self.fib.trend_dash = Dash::parse(value),
            "reverse" => self.fib.reverse = flag(),
            "showPrices" => self.fib.prices = flag(),
            "showLevels" => self.fib.ratios = flag(),
            "levelsAs" => self.fib.percent = value == "percent",
            "labelH" => self.fib.label_h = place(value),
            "labelV" => self.fib.label_v = place(value),
            "textOn" => self.fib.text = flag(),
            "textH" => (self.fib.text_h, self.text_h) = (place(value), Some(place(value))),
            "textV" => (self.fib.text_v, self.text_v) = (place(value), Some(place(value))),
            "bold" => self.bold = flag(),
            "italic" => self.italic = flag(),
            "textFont" => self.font = WORD_FONTS.iter().position(|f| *f == value).map_or(0, |i| i as u8 + 1),
            "wrap" => self.wrap = flag(),
            "smooth" => self.smooth = Some(flag()),
            "wrapW" => self.wrap_w = size().map(|w| w.within(20.0, 2000.0)),
            "logLevels" => self.fib.log = flag(),
            "axis" => self.axis = value.bytes().next(),
            "atBar" => self.at_bar = flag(),
            "profitFill" => self.profit_fill = color(),
            "stopFill" => self.stop_fill = color(),
            "profitLine" => self.profit_line = color(),
            "stopLine" => self.stop_line = color(),
            "account" => self.account = num().filter(|v| *v > 0.0),
            "risk" => self.risk = num().filter(|v| *v > 0.0),
            "riskUnit" => self.risk_cash = value != "%",
            "lot" => self.lot = num().filter(|v| *v > 0.0),
            "leverage" => self.leverage = num().filter(|v| *v > 0.0),
            "sizeBy" => self.by_margin = value == "margin",
            "margin" => self.margin = num().filter(|v| *v > 0.0),
            "qtyDecimals" => self.qty_decimals = num().map(|v| v.within(0.0, 10.0) as usize),
            "legs" => {
                self.legs = value
                    .split('|')
                    .filter_map(|part| {
                        let mut f = part.split(',').map(str::trim);
                        let kind = *f.next()?.as_bytes().first()?;
                        let price = tradoor_core::format::parse_number(f.next()?)?;
                        let percent = tradoor_core::format::parse_number(f.next()?)?;
                        (matches!(kind, b't' | b'c' | b'a') && price.is_finite() && percent > 0.0 && percent <= 1000.0).then_some((kind, price, percent))
                    })
                    .take(12)
                    .collect()
            }
            "compact" => self.compact = flag(),
            "alwaysStats" => self.always_stats = flag(),
            "locked" => self.locked = flag(),
            "source" => self.source = num().map_or(0, |v| v.within(0.0, 7.0) as u8),
            "bandMode" => self.band_percent = value == "pct",
            "bands" => self.bands = Some(Level::parse_list(value).into_iter().take(3).collect()),
            "rowsBy" => self.profile.by_ticks = value == "ticks",
            "rows" => self.profile.rows = num().map_or(24, |v| v.within(1.0, 1000.0) as u32),
            "volume" => {
                self.profile.volume = match value {
                    "total" => ProfileVolume::Total,
                    "delta" => ProfileVolume::Delta,
                    _ => ProfileVolume::UpDown,
                }
            }
            "valueArea" => self.profile.value_area = num().map_or(70.0, |v| v.within(1.0, 100.0)) / 100.0,
            "profileOn" => self.profile.bars = flag(),
            "values" => self.profile.values = flag(),
            "valuesColor" => self.profile.values_color = color(),
            "profileWidth" => self.profile.width = num().map_or(30.0, |v| v.within(1.0, 100.0)) as f32 / 100.0,
            "placement" => self.profile.right = Some(value == "right"),
            "upColor" => self.profile.up = color(),
            "downColor" => self.profile.down = color(),
            "vaUpColor" => self.profile.va_up = color(),
            "vaDownColor" => self.profile.va_down = color(),
            "poc" => self.profile.poc = LineSpec::parse(value),
            "vah" => self.profile.vah = LineSpec::parse(value),
            "val" => self.profile.val = LineSpec::parse(value),
            "devPoc" => self.profile.dev_poc = LineSpec::parse(value),
            "devVa" => self.profile.dev_va = LineSpec::parse(value),
            "boxColor" => self.profile.box_color = color(),
            "scaleLabels" => self.profile.scale_labels = Some(flag()),
            "pane" => self.pane = PaneKey::parse(value),
            _ => {}
        }
    }

    /// How wide and how large its words are, as `other`'s.
    pub fn sized_as(&mut self, other: &Self) {
        (self.wrap, self.wrap_w, self.text_size) = (other.wrap, other.wrap_w, other.text_size);
    }

    /// The face its words are written and measured in.
    fn face(&self) -> u8 {
        u8::from(self.bold) * BOLD | u8::from(self.italic) * ITALIC | self.font << FONT_SHIFT
    }

    /// The width its text wraps at, when it wraps and is not in a box.
    pub fn wrap_px(&self) -> Option<f32> {
        self.wrap.then(|| self.wrap_w.unwrap_or(WRAP_PX))
    }

    fn levels_for(&self, kind: DrawingKind) -> Vec<Level> {
        if let Some(levels) = &self.levels {
            return levels.clone();
        }
        // The usual defaults: a channel's quarter lines hidden and its middle
        // dashed; a fib's levels each in their own colour.
        let blue = Some(Color::hex(0x2962ff));
        let lvl = |value: f64, on: bool, color: Option<Color>, dash: Dash| Level { value, on, color, dash };
        match kind {
            DrawingKind::Channel => vec![
                lvl(-0.25, false, blue, Dash::Solid),
                lvl(0.0, true, None, Dash::Solid),
                lvl(0.25, false, blue, Dash::Solid),
                lvl(0.5, true, Some(Color::hex(0xff6d00)), Dash::Dashed),
                lvl(0.75, false, blue, Dash::Solid),
                lvl(1.0, true, None, Dash::Solid),
                lvl(1.25, false, blue, Dash::Solid),
            ],
            _ => FIB_DEFAULTS.iter().map(|&(v, c)| lvl(f64::from(v) / 1000.0, c >> 24 == 1, Some(Color::hex(c & 0xff_ffff)), Dash::Solid)).collect(),
        }
    }

    /// An anchored VWAP's three bands: the first drawn at one deviation, the
    /// others off until set.
    pub fn vwap_bands(&self) -> Vec<Level> {
        if let Some(bands) = &self.bands {
            return bands.clone();
        }
        [(1.0, true, 0x4caf50), (2.0, false, 0x808000), (3.0, false, 0x00897b)].into_iter().map(|(value, on, c)| Level { value, on, color: Some(Color::hex(c)), dash: Dash::Solid }).collect()
    }

    fn extends(&self, kind: DrawingKind) -> (bool, bool) {
        (self.extend_left.unwrap_or(false), self.extend_right.unwrap_or(matches!(kind, DrawingKind::Fib | DrawingKind::FibExt)))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DrawingShape {
    /// `None` while it is still being placed.
    pub id: Option<i64>,
    pub kind: DrawingKind,
    pub points: Vec<Anchor>,
    pub label: Option<String>,
    pub style: DrawingStyle,
    /// The timeframe it was drawn at: on a longer one its points stand on the
    /// bars holding their times. `None`: the chart's own.
    pub timeframe: Option<ChartTimeframe>,
}

impl DrawingShape {
    pub fn new(id: Option<i64>, kind: DrawingKind, points: Vec<Anchor>) -> Self {
        Self { id, kind, points, label: None, style: DrawingStyle::default(), timeframe: None }
    }
}

/// A drawing's own numbers use significant digits rather than the instrument's
/// precision: a measure's delta is derived, and seven decimals of it help nobody.
pub fn significant(value: f64) -> String {
    let abs = value.abs();
    if abs >= 1000.0 {
        fixed(value, 0)
    } else if abs >= 1.0 {
        fixed(value, 2)
    } else if abs == 0.0 {
        "0".into()
    } else {
        let decimals = (2 - abs.log10().floor() as i32).max(0) as usize;
        fixed(value, decimals)
    }
}

pub struct Placed<'a> {
    pub shape: &'a DrawingShape,
    pub points: Vec<(f32, f32)>,
    pub selected: bool,
    pub draft: bool,
    /// The pointer is over it.
    pub hovered: bool,
    /// Under the pointer and there to be dragged: its handles show, though it is not picked.
    pub ready: bool,
    /// Bars between the first two anchors, for the measure readout.
    pub bars: i64,
    pub scale: PriceScale,
    /// The instrument's price decimals: one tick is `10^-precision`.
    pub precision: usize,
    /// Prices counted in billions: labelled `1.75T`, `761.80B`.
    pub billions: bool,
    /// The last close, for a position's open P&L.
    pub last: Option<f64>,
    /// The plot of the pane it stands in.
    pub plot: Rect,
    /// A regression's fitted line and its bands, on screen: centre, upper and lower, each from its first time to its second.
    pub fit: Option<[(f32, f32); 6]>,
    /// What a drawing reads off the bars: an anchored VWAP's line, or a volume
    /// profile's rows as (top, bottom, length) with the point of control first.
    pub series: Vec<(f32, f32, f32)>,
    /// One bar's width on screen, for what draws bars.
    pub bar_px: f32,
    /// An anchored VWAP's bands, a bar each as its line has them: the upper
    /// and lower of each of three, NaN where a band is off.
    pub bands: Vec<[f32; 6]>,
    /// A volume profile, worked out.
    pub profile: Option<Profile>,
}

/// A volume profile's rows and levels, on screen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profile {
    /// Each row from the low up: its top and bottom on screen, then its buying and selling.
    pub rows: Vec<(f32, f32, f64, f64)>,
    pub poc: usize,
    /// The lowest and highest rows of the value area.
    pub va: (usize, usize),
    /// The box's left and right edges.
    pub x0: f32,
    pub x1: f32,
    /// The POC, the value area's high and its low as they stood at each bar: x, then the three on screen.
    pub developing: Vec<(f32, f32, f32, f32)>,
    /// The prices of the POC, the VAH and the VAL.
    pub levels: [f64; 3],
}

impl Profile {
    pub fn top(&self) -> f32 {
        self.rows.last().map_or(0.0, |r| r.0)
    }

    pub fn bottom(&self) -> f32 {
        self.rows.first().map_or(0.0, |r| r.1)
    }

    /// The middle of a row on screen.
    pub fn mid(&self, i: usize) -> f32 {
        self.rows.get(i).map_or(0.0, |r| (r.0 + r.1) / 2.0)
    }
}

impl Placed<'_> {
    fn y(&self, price: f64) -> f32 {
        self.scale.y(price) as f32
    }

    /// A fib's drawn levels, lowest ratio first: each with its height on screen
    /// and its price. An extension lays its first move off from its third point.
    fn fib_levels(&self) -> Vec<(Level, f32, f64)> {
        let style = &self.shape.style;
        let (Some(&a), Some(&b)) = (self.points.first(), self.points.get(1)) else { return Vec::new() };
        let ext = self.shape.kind == DrawingKind::FibExt;
        let o = if ext { self.points.get(2).copied().unwrap_or(a) } else { a };
        let (p0, p1) = (self.price(0), self.price(1));
        let op = if ext { self.price(2) } else { p0 };
        // Reversed: a retracement from its second end, an extension laid off the other way.
        let (from_y, from_p, rise_y, start, end) = match (style.fib.reverse, ext) {
            (false, _) => (o.1, op, b.1 - a.1, p0, p1),
            (true, false) => (b.1, p1, a.1 - b.1, p1, p0),
            (true, true) => (o.1, op, a.1 - b.1, p1, p0),
        };
        let priced = from_p.is_finite() && start.is_finite() && end.is_finite();
        let log = style.fib.log && priced && from_p > 0.0 && start > 0.0 && end > 0.0;
        let mut on: Vec<Level> = style.levels_for(self.shape.kind).into_iter().filter(|l| l.on).collect();
        tradoor_core::sort::insertion_sort_by(&mut on, |p, q| p.value < q.value);
        on.into_iter()
            .map(|l| {
                let price = if log { from_p * ((end / start).ln() * l.value).exp() } else { from_p + (end - start) * l.value };
                let y = if priced { self.y(price) } else { from_y + rise_y * l.value as f32 };
                (l, y, price)
            })
            .collect()
    }

    fn price(&self, i: usize) -> f64 {
        self.shape.points.get(i).map_or(f64::NAN, |p| p.price)
    }

    /// A channel's offset from its first line to its second, in price, and the
    /// price of level `f` at each end of the first line.
    /// The channel line `f` of the way from the main line to the third point's.
    /// Offset on screen, not in price, so the lines stay parallel as drawn on a
    /// log scale too.
    fn channel_line(&self, f: f64) -> Option<((f32, f32), (f32, f32))> {
        let (a, b, c) = (self.points.first()?, self.points.get(1)?, self.points.get(2)?);
        let t = if (b.0 - a.0).abs() > f32::EPSILON { (c.0 - a.0) / (b.0 - a.0) } else { 0.0 };
        let offset = (c.1 - (a.1 + (b.1 - a.1) * t)) * f as f32;
        Some(((a.0, a.1 + offset), (b.0, b.1 + offset)))
    }

    /// A position box: left and right edges, and the entry, stop and target rows.
    fn position_box(&self) -> Option<(f32, f32, f32, f32, f32)> {
        let (a, b, c) = (self.points.first()?, self.points.get(1)?, self.points.get(2)?);
        let left = a.0.min(b.0).min(c.0);
        let right = a.0.max(b.0).max(c.0).max(left + MIN_POSITION_WIDTH);
        Some((left, right, a.1, b.1, c.1))
    }
}

/// Where the grab handles sit. For most kinds these are the anchors; a position
/// has handles on its left edge for the three prices and one on the right for
/// its width. A zone has eight: its corners, then the middle of each side, left,
/// right, top and bottom as drawn from its two anchors. A channel has six: the
/// ends of its first line, the ends of its second, then the middle of each line.
pub fn handles(d: &Placed<'_>) -> Vec<(f32, f32)> {
    match d.shape.kind {
        DrawingKind::Brush => Vec::new(),
        // Its words' own frame has them (`note_grips`).
        DrawingKind::Text if text_box(d).is_some() => Vec::new(),
        DrawingKind::Long | DrawingKind::Short => match d.position_box() {
            Some((left, right, entry, stop, target)) => vec![(left, entry), (left, stop), (left, target), (right, entry)],
            None => d.points.clone(),
        },
        DrawingKind::Channel => match d.channel_line(1.0) {
            Some((p, q)) => {
                let (a, b) = (d.points[0], d.points[1]);
                vec![a, b, p, q, mid(a, b), mid(p, q)]
            }
            None => d.points.clone(),
        },
        DrawingKind::Rect if d.points.len() >= 2 => {
            let (a, b) = (d.points[0], d.points[1]);
            let (mx, my) = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            vec![a, b, (a.0, b.1), (b.0, a.1), (a.0, my), (b.0, my), (mx, a.1), (mx, b.1)]
        }
        _ => d.points.clone(),
    }
}

/// Steps around a circle: the turn of one step, as its cosine and sine, so a
/// round shape is traced by rotating rather than by the library's sin and cos.
const ROUND_STEPS: usize = 48;
const STEP_COS: f32 = 0.991_444_86;
const STEP_SIN: f32 = 0.130_526_19;

/// The points a shape is drawn through on screen, and whether it closes back on
/// its first: a circle and an ellipse traced around, a triangle and a turned
/// rectangle by their corners, an arc and the curves sampled along.
pub fn outline(kind: DrawingKind, p: &[(f32, f32)]) -> Option<(Vec<(f32, f32)>, bool)> {
    let (a, b) = (*p.first()?, *p.get(1)?);
    let round = |c: (f32, f32), rx: f32, ry: f32| {
        let (mut x, mut y) = (1.0f32, 0.0f32);
        let mut pts = Vec::with_capacity(ROUND_STEPS);
        for _ in 0..ROUND_STEPS {
            pts.push((c.0 + x * rx, c.1 + y * ry));
            (x, y) = (x * STEP_COS - y * STEP_SIN, x * STEP_SIN + y * STEP_COS);
        }
        pts
    };
    let sample = |f: &dyn Fn(f32) -> (f32, f32)| (0..=32).map(|i| f(i as f32 / 32.0)).collect::<Vec<_>>();
    Some(match kind {
        DrawingKind::Disk => {
            let r = (b.0 - a.0).hypot(b.1 - a.1);
            (round(a, r, r), true)
        }
        DrawingKind::Ellipse => (round(mid(a, b), (b.0 - a.0).abs() / 2.0, (b.1 - a.1).abs() / 2.0), true),
        DrawingKind::Triangle => (vec![a, b, *p.get(2)?], true),
        DrawingKind::RotRect => {
            let c = *p.get(2)?;
            let len = (b.0 - a.0).hypot(b.1 - a.1);
            if len < f32::EPSILON {
                return None;
            }
            let n = (-(b.1 - a.1) / len, (b.0 - a.0) / len);
            let h = (c.0 - a.0) * n.0 + (c.1 - a.1) * n.1;
            (vec![a, b, (b.0 + n.0 * h, b.1 + n.1 * h), (a.0 + n.0 * h, a.1 + n.1 * h)], true)
        }
        DrawingKind::Arc | DrawingKind::Curve | DrawingKind::DCurve => {
            let c = *p.get(2)?;
            // An arc passes through its third point halfway; a curve only leans towards it.
            let k = if kind == DrawingKind::Arc { (2.0 * c.0 - (a.0 + b.0) / 2.0, 2.0 * c.1 - (a.1 + b.1) / 2.0) } else { c };
            let pts = match p.get(3) {
                Some(&k2) if kind == DrawingKind::DCurve => sample(&|t| {
                    let u = 1.0 - t;
                    let (w0, w1, w2, w3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                    (w0 * a.0 + w1 * k.0 + w2 * k2.0 + w3 * b.0, w0 * a.1 + w1 * k.1 + w2 * k2.1 + w3 * b.1)
                }),
                _ => sample(&|t| {
                    let u = 1.0 - t;
                    (u * u * a.0 + 2.0 * u * t * k.0 + t * t * b.0, u * u * a.1 + 2.0 * u * t * k.1 + t * t * b.1)
                }),
            };
            (pts, false)
        }
        _ => return None,
    })
}

/// A channel's or a pitchfork's lines on screen, the main one first, and the
/// band filled between its outer lines as four corners.
pub type Figure = (Vec<((f32, f32), (f32, f32))>, Option<[(f32, f32); 4]>);

pub fn figure(d: &Placed<'_>) -> Option<Figure> {
    let p = &d.points;
    let (a, b) = (*p.first()?, *p.get(1)?);
    let kind = d.shape.kind;
    if kind == DrawingKind::Regression {
        let f = d.fit?;
        return Some((vec![(f[0], f[1]), (f[2], f[3]), (f[4], f[5])], Some([f[2], f[3], f[5], f[4]])));
    }
    // Out from `a` through `to`, as far as the plot's edge the way it runs.
    let ray = |to: (f32, f32)| {
        let (dx, dy) = (to.0 - a.0, to.1 - a.1);
        let edge = if dx >= 0.0 { d.plot.right() } else { d.plot.x };
        let t = if dx.abs() > 0.5 { ((edge - a.0) / dx).max(1.0) } else { 1.0 };
        (a, (a.0 + dx * t, a.1 + dy * t))
    };
    match kind {
        DrawingKind::FibFan => {
            let mut lines: Vec<_> = FAN_RATIOS.iter().map(|r| ray((b.0, a.1 + (b.1 - a.1) * r))).collect();
            lines.extend(FAN_RATIOS.iter().map(|r| ray((a.0 + (b.0 - a.0) * r, b.1))));
            lines.insert(0, ray(b));
            return Some((lines, None));
        }
        DrawingKind::GannFan => {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let mut lines = vec![ray(b)];
            for r in [2.0f32, 3.0, 4.0, 8.0] {
                lines.push(ray((a.0 + dx, a.1 + dy * r)));
                lines.push(ray((a.0 + dx * r, a.1 + dy)));
            }
            return Some((lines, None));
        }
        DrawingKind::GannBox => {
            let corners = [a, (b.0, a.1), b, (a.0, b.1)];
            let mut lines = vec![(a, b), (corners[1], corners[3])];
            for r in [0.0f32, 0.25, 0.382, 0.5, 0.618, 0.75, 1.0] {
                let (x, y) = (a.0 + (b.0 - a.0) * r, a.1 + (b.1 - a.1) * r);
                lines.push(((x, a.1), (x, b.1)));
                lines.push(((a.0, y), (b.0, y)));
            }
            return Some((lines, Some(corners)));
        }
        _ => {}
    }
    let c = *p.get(2)?;
    Some(match kind {
        DrawingKind::Flat => (vec![(a, b), ((a.0, c.1), (b.0, c.1))], Some([a, b, (b.0, c.1), (a.0, c.1)])),
        DrawingKind::Disjoint => {
            let end = (c.0 + (b.0 - a.0), c.1 - (b.1 - a.1));
            (vec![(a, b), (c, end)], Some([a, b, end, c]))
        }
        _ => {
            // Where the median starts: the pivot, or halfway up or along its swing.
            let pivot = match kind {
                DrawingKind::Schiff => (a.0, (a.1 + b.1) / 2.0),
                DrawingKind::ModSchiff => mid(a, b),
                _ => a,
            };
            let m = mid(b, c);
            let (dx, dy) = (m.0 - pivot.0, m.1 - pivot.1);
            // Out to the plot's right edge, or as far again as it came where it runs left.
            let reach = |from: (f32, f32)| {
                let t = if dx > 0.5 { ((d.plot.right() - from.0) / dx).max(1.0) } else { 2.0 };
                (from.0 + dx * t, from.1 + dy * t)
            };
            let (eb, ec) = (reach(b), reach(c));
            (vec![(pivot, reach(pivot)), (b, eb), (c, ec), (b, c)], Some([b, eb, ec, c]))
        }
    })
}

/// A fib fan's cuts of its move's rise and of its run.
const FAN_RATIOS: [f32; 4] = [0.382, 0.5, 0.618, 0.786];
/// A fib circle's rings, as parts of the distance to its second point.
const RING_RATIOS: [f32; 6] = [0.382, 0.5, 0.618, 1.0, 1.618, 2.618];

/// A dotted guide across a pattern, and the ratio it reads: price moves `i`→`j` over `k`→`l`.
type Guide = ((f32, f32), (f32, f32), Option<[usize; 4]>);

/// A pattern's ratio guides, by its turns: from, to, then the ratio's `i`, `j`, `k`, `l`.
fn ratio_guides(kind: DrawingKind) -> &'static [[u8; 6]] {
    match kind {
        DrawingKind::Xabcd => &[[0, 2, 1, 2, 0, 1], [1, 3, 2, 3, 1, 2], [2, 4, 3, 4, 2, 3], [0, 4, 1, 4, 0, 1]],
        DrawingKind::Cypher => &[[0, 2, 1, 2, 0, 1], [1, 3, 3, 0, 1, 0], [0, 4, 3, 4, 3, 0]],
        DrawingKind::Abcd => &[[0, 2, 1, 2, 0, 1], [1, 3, 2, 3, 1, 2]],
        DrawingKind::ThreeDrives => &[[1, 3, 3, 2, 1, 2], [3, 5, 5, 4, 3, 4]],
        _ => &[],
    }
}

/// A pattern's guides on screen, those whose turns are placed: the harmonic
/// ratios, a head and shoulders' neckline, a triangle's two sides.
fn guides(kind: DrawingKind, p: &[(f32, f32)], plot: Rect) -> Vec<Guide> {
    let n = p.len();
    let mut out: Vec<Guide> = Vec::new();
    for g in ratio_guides(kind) {
        let [i, j, k, l, m, o] = g.map(usize::from);
        if i.max(j) < n {
            out.push((p[i], p[j], Some([k, l, m, o])));
        }
    }
    // The line through turns `i` and `j`, at `x`.
    let at = |i: usize, j: usize, x: f32| (x, p[i].1 + slope(p[i], p[j]) * (x - p[i].0));
    if kind == DrawingKind::HeadShoulders && n >= 5 {
        let (x0, x1) = (p[0].0.min(p[n - 1].0), p[0].0.max(p[n - 1].0));
        out.push((at(2, 4, x0), at(2, 4, x1), None));
    } else if kind == DrawingKind::TrianglePattern && n >= 4 {
        // On to where the sides meet if they close ahead, but no further than the plot.
        let far = p.iter().map(|q| q.0).fold(f32::MIN, f32::max);
        let (s0, s1) = (slope(p[0], p[2]), slope(p[1], p[3]));
        let meet = if (s0 - s1).abs() > 1e-6 { ((p[1].1 - s1 * p[1].0) - (p[0].1 - s0 * p[0].0)) / (s0 - s1) } else { far };
        let x = if meet > far { meet.min(plot.right()) } else { far };
        out.push((p[0], at(0, 2, x), None));
        out.push((p[1], at(1, 3, x), None));
    }
    out
}

fn slope(a: (f32, f32), b: (f32, f32)) -> f32 {
    if (b.0 - a.0).abs() < f32::EPSILON { 0.0 } else { (b.1 - a.1) / (b.0 - a.0) }
}

/// The triangles a pattern fills, by its turns: a harmonic's two legs, a head and shoulders' head.
fn pattern_fills(kind: DrawingKind) -> &'static [[usize; 3]] {
    match kind {
        DrawingKind::Xabcd | DrawingKind::Cypher => &[[0, 1, 2], [2, 3, 4]],
        DrawingKind::HeadShoulders => &[[2, 3, 4]],
        _ => &[],
    }
}

/// A turn stands above its neighbours: its name goes over it, else under.
fn is_peak(p: &[(f32, f32)], i: usize) -> bool {
    let before = i.checked_sub(1).and_then(|j| p.get(j));
    let after = p.get(i + 1);
    match (before, after) {
        (Some(b), Some(a)) => p[i].1 <= (a.1 + b.1) / 2.0,
        (Some(q), None) | (None, Some(q)) => p[i].1 <= q.1,
        _ => true,
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_pattern(frame: &mut Frame, d: &Placed<'_>, plot: Rect, color: Color, width: f32, dash: Dash, fill: Option<Color>, font: f32) {
    let kind = d.shape.kind;
    let p = &d.points;
    let style = &d.shape.style;
    if let Some(fill) = fill.filter(|_| !kind.is_wave()) {
        for t in pattern_fills(kind).iter().filter(|t| t[2] < p.len()) {
            frame.triangle(p[t[0]], p[t[1]], p[t[2]], fill);
        }
    }
    let ink = color.contrast_text();
    let price = |i: usize| d.shape.points.get(i).map_or(f64::NAN, |a| a.price);
    for (a, b, ratio) in guides(kind, p, plot) {
        // A ratio's guide in fine dots; a neckline or a triangle's side, which is read, dashed.
        match ratio {
            Some(_) => stroke(frame, a, b, 1.0, color.with_alpha(200), Dash::Dotted),
            None => stroke(frame, a, b, width.min(1.5), color, Dash::Dashed),
        }
        if let Some([i, j, k, l]) = ratio {
            let r = (price(i) - price(j)).abs() / (price(k) - price(l)).abs();
            if r.is_finite() {
                let m = mid(a, b);
                frame.text(m.0, m.1, fixed(r, 3), style.text_color.unwrap_or(ink), Align::Center, Baseline::Middle, font, Some(color), Some(plot));
            }
        }
    }
    let wave = kind.is_wave();
    // One pen for the line and its heads: a see-through one no darker where they meet.
    frame.pen(color.a < 255, |frame| {
        if d.draft || dash != Dash::Solid {
            for w in p.windows(2) {
                stroke(frame, w[0], w[1], width, color, dash);
            }
        } else {
            frame.stroke(p, width, color);
        }
        if wave {
            end_arrows(frame, p, style, width, color, false);
        }
    });
    for (i, name) in kind.turn_labels().iter().enumerate().filter(|(i, n)| *i < p.len() && !n.is_empty()) {
        let up = is_peak(p, i);
        let (x, y) = p[i];
        let y = y + if up { -6.0 } else { 6.0 };
        let baseline = if up { Baseline::Bottom } else { Baseline::Top };
        if wave {
            frame.text(x, y, *name, style.text_color.unwrap_or(color), Align::Center, baseline, font, None, Some(plot));
        } else {
            frame.text(x, y, *name, style.text_color.unwrap_or(ink), Align::Center, baseline, font, Some(color), Some(plot));
        }
    }
}

fn pattern_distance(d: &Placed<'_>, cursor: (f32, f32), plot: Rect) -> f32 {
    let p = &d.points;
    let kind = d.shape.kind;
    let lines = p.windows(2).map(|w| distance_to_segment(cursor, w[0], w[1]));
    let guide = guides(kind, p, plot).into_iter().map(|(a, b, _)| distance_to_segment(cursor, a, b));
    let near = lines.chain(guide).fold(f32::INFINITY, f32::min);
    let inside = d.shape.style.fill_on.unwrap_or(true) && !kind.is_wave() && pattern_fills(kind).iter().any(|t| t[2] < p.len() && inside_convex(&[p[t[0]], p[t[1]], p[t[2]]], cursor));
    if inside { 0.0 } else { near }
}

/// The steps `n` for which `x0 + n·step` falls on the plot, from `min` on, at most `cap` of them.
fn steps_on(x0: f32, step: f32, plot: Rect, min: Option<f32>, cap: usize) -> impl Iterator<Item = f32> {
    let (t0, t1) = ((plot.x - x0) / step, (plot.right() - x0) / step);
    let (lo, hi) = (t0.min(t1).ceil(), t0.max(t1).floor());
    let lo = min.map_or(lo, |m| lo.max(m));
    let count = if step.abs() < 0.5 || !(hi >= lo) { 0 } else { ((hi - lo) as usize + 1).min(cap) };
    (0..count).map(move |i| lo + i as f32)
}

/// Cyclic lines' times on screen: one span apart from the first point, the way the second lies.
fn cycle_xs(a: (f32, f32), b: (f32, f32), plot: Rect) -> Vec<f32> {
    let step = b.0 - a.0;
    if step.abs() < 2.0 {
        return vec![a.0, b.0];
    }
    steps_on(a.0, step, plot, Some(0.0), 2000).map(|n| a.0 + n * step).collect()
}

/// Time cycles' arcs on screen, end to end across the plot: each a span wide
/// on the first point's price, as tall as the second stands from it (half a
/// span if level with it), bulging its way.
fn time_arcs(a: (f32, f32), b: (f32, f32), plot: Rect) -> Vec<Vec<(f32, f32)>> {
    let span = (b.0 - a.0).abs();
    if span < 4.0 {
        return Vec::new();
    }
    let rx = span / 2.0;
    let rise = b.1 - a.1;
    let ry = if rise.abs() > 4.0 { rise } else { -rx };
    // Arcs whose middles lie within half a span of the plot.
    let wide = Rect { x: plot.x - span, w: plot.w + 2.0 * span, ..plot };
    steps_on(a.0 + rx, span, wide, None, 1000)
        .map(|n| {
            let cx = a.0 + rx + n * span;
            let (mut x, mut y) = (1.0f32, 0.0f32);
            let mut arc = Vec::with_capacity(ROUND_STEPS / 2 + 1);
            for _ in 0..=ROUND_STEPS / 2 {
                arc.push((cx + x * rx, a.1 + y * ry));
                (x, y) = (x * STEP_COS - y * STEP_SIN, x * STEP_SIN + y * STEP_COS);
            }
            arc
        })
        .collect()
}

/// A sine line's points on screen across the plot: a crest at the first
/// point, a trough at the second, sixteen samples to each half wave, turned by
/// rotation rather than the library's cosine.
fn sine_points(a: (f32, f32), b: (f32, f32), plot: Rect) -> Vec<(f32, f32)> {
    let half = (b.0 - a.0).abs();
    let dx = half / 16.0;
    let period = 2.0 * half;
    let k = ((plot.x - a.0) / period).floor();
    let x0 = a.0 + k * period;
    let steps = ((plot.right() - x0) / dx).ceil();
    if half < 2.0 || !(steps < 8192.0) {
        return vec![a, b];
    }
    let (mid_y, amp) = ((a.1 + b.1) / 2.0, (a.1 - b.1) / 2.0);
    const C: f32 = 0.980_785_28;
    const S: f32 = 0.195_090_32;
    let (mut c, mut s) = (1.0f32, 0.0f32);
    (0..=steps as usize)
        .map(|i| {
            let pt = (x0 + i as f32 * dx, mid_y + amp * c);
            (c, s) = (c * C - s * S, c * S + s * C);
            pt
        })
        .collect()
}

fn polyline_distance(pts: &[(f32, f32)], cursor: (f32, f32)) -> f32 {
    pts.windows(2).map(|w| distance_to_segment(cursor, w[0], w[1])).fold(f32::INFINITY, f32::min)
}

/// A fib time zone's lines: the Fibonacci numbers of its first span on from
/// its start, as far as the plot reaches.
fn fib_times(x0: f32, span: f32, plot: Rect) -> impl Iterator<Item = (u32, f32)> {
    [0u32, 1, 2, 3, 5, 8, 13, 21, 34, 55, 89, 144, 233].into_iter().map(move |n| (n, x0 + span * n as f32)).take_while(move |(n, x)| *n == 0 || (span.abs() > 0.5 && *x >= plot.x && *x <= plot.right()))
}

fn centre(pts: &[(f32, f32)]) -> (f32, f32) {
    let n = pts.len().max(1) as f32;
    (pts.iter().map(|p| p.0).sum::<f32>() / n, pts.iter().map(|p| p.1).sum::<f32>() / n)
}

/// Inside a convex outline: on the same side of every edge.
fn inside_convex(pts: &[(f32, f32)], q: (f32, f32)) -> bool {
    let n = pts.len();
    let (mut pos, mut neg) = (false, false);
    for i in 0..n {
        let (p, r) = (pts[i], pts[(i + 1) % n]);
        let cross = (r.0 - p.0) * (q.1 - p.1) - (r.1 - p.1) * (q.0 - p.0);
        pos |= cross > 0.0;
        neg |= cross < 0.0;
    }
    !(pos && neg)
}

/// The angle of a rise over a run, in degrees, -90 to 90: a few multiplies
/// rather than the library's arctangent, which costs the engine more than its
/// worth here; within 0.1° of it.
fn angle_degrees(rise: f32, run: f32) -> f32 {
    if run.abs() < f32::EPSILON {
        return if rise >= 0.0 { 90.0 } else { -90.0 };
    }
    let z = rise / run;
    let atan = |z: f32| core::f32::consts::FRAC_PI_4 * z - z * (z.abs() - 1.0) * (0.2447 + 0.0663 * z.abs());
    let r = if z.abs() <= 1.0 { atan(z) } else { z.signum() * core::f32::consts::FRAC_PI_2 - atan(1.0 / z) };
    r * (180.0 / core::f32::consts::PI)
}

/// The handles drawn as squares: those that move a side or a whole line rather than a corner or an end.
fn square_handle(kind: DrawingKind, i: usize) -> bool {
    match kind {
        DrawingKind::Rect => i >= 4,
        DrawingKind::Channel => i >= 4,
        _ => false,
    }
}

fn mid(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}

/// Where a drawing's own text goes: its anchor, how it lines up there, which
/// way it runs, and whether it stands on its line, in a gap cut from it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextPlace {
    pub x: f32,
    pub y: f32,
    pub align: Align,
    pub baseline: Baseline,
    pub dir: (f32, f32),
    pub cut: bool,
}

/// The width text wraps at when wrapping is on and none is set.
pub const WRAP_PX: f32 = 240.0;
/// How far apart a block's lines are, past their size: the text layer's
/// background is as tall, so a block's backgrounds meet.
pub const LINE_GAP: f32 = 4.0;

/// Whether a word may go on to the next line after `c`, `next` following it: where a browser lets it, so that
/// a text typed over the chart (web components/ChartTyping) breaks where it is then drawn. A minus stays with its number.
fn breaks_after(prev: Option<char>, c: char, next: char) -> bool {
    // Past the Latin signs all but the dashes and quotes (whether a letter truly is one takes kilobytes of tables).
    let letter = |c: char| c.is_ascii_alphabetic() || (c > '\u{bf}' && !matches!(c, '\u{2000}'..='\u{206f}'));
    match c {
        '-' => letter(next) || matches!(next, '-' | '(' | '+' | '_' | '$') || (next.is_ascii_digit() && prev.is_some_and(|p| letter(p) || p.is_ascii_digit())),
        '?' | '…' | '—' | '–' => letter(next) || next.is_ascii_digit(),
        _ => false,
    }
}

/// `text` in lines no wider than `max_px`, measured as the text layer draws
/// it ([`words_px`]): broken at spaces and after hyphens, a word longer
/// than the width broken inside it, the lines already written kept. Spaces
/// stay as typed, but for those a line is broken at.
pub fn wrap_lines(text: &str, max_px: f32, size: f32, face: impl Into<u8>) -> Vec<String> {
    let face = face.into();
    // A hair over, so a width of a whole number of glyphs holds them all.
    let share = glyph_px(size, face & BOLD != 0);
    let fits = |line: &str, more: &str| match glyphs::px(more, size, face) {
        Some(w) => glyphs::px(line, size, face).unwrap_or(0.0) + w <= max_px + 1e-3,
        None => line.chars().count() + more.chars().count() <= ((max_px / share + 1e-3).floor() as usize).max(1),
    };
    let blank = |c: &char| matches!(c, ' ' | '\t' | '\r');
    let mut out = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        let mut chars = para.chars().peekable();
        let mut first = true;
        loop {
            // The blanks, then what holds together after them.
            let mut more = String::new();
            while chars.next_if(blank).is_some() {
                more.push(' ');
            }
            let gap = more.len();
            let mut prev = None;
            while let Some(c) = chars.next_if(|c| !blank(c)) {
                more.push(c);
                if chars.peek().is_some_and(|next| breaks_after(prev, c, *next)) {
                    break;
                }
                prev = Some(c);
            }
            let (blanks, word) = more.split_at(gap);
            if word.is_empty() {
                break;
            }
            if fits(&line, &more) {
                line.push_str(blanks);
            } else {
                if std::mem::take(&mut first) {
                    line.push_str(blanks);
                }
                if !line.is_empty() {
                    out.push(std::mem::take(&mut line));
                }
            }
            first = false;
            // A word too long for a line: as much of it as fits, a line each.
            for c in word.chars() {
                if !line.is_empty() && !fits(&line, c.encode_utf8(&mut [0; 4])) {
                    out.push(std::mem::take(&mut line));
                }
                line.push(c);
            }
        }
        out.push(line);
    }
    out
}

/// Lines of text as one block about `(x, y)`, each lined up there by `align`
/// and run along `dir`, stacked across it as `baseline` says: a block whose
/// last line sits on its anchor (bottom) grows up, one whose first does
/// (top) grows down, and a middle one is centred on it.
#[allow(clippy::too_many_arguments)]
pub fn text_block(frame: &mut Frame, x: f32, y: f32, lines: &[String], color: Color, align: Align, baseline: Baseline, size: f32, bg: Option<Color>, clip: Option<Rect>, dir: (f32, f32), face: u8) {
    let step = size + LINE_GAP;
    let n = lines.len() as f32;
    // Down the text's own face: a level line's is down the screen.
    let down = (-dir.1, dir.0);
    for (i, line) in lines.iter().enumerate() {
        let k = match baseline {
            Baseline::Bottom => i as f32 - (n - 1.0),
            Baseline::Top => i as f32,
            Baseline::Middle => i as f32 - (n - 1.0) / 2.0,
        } * step;
        frame.text(x + down.0 * k, y + down.1 * k, line.as_str(), color, align, baseline, size, bg, clip);
        frame.restyle_last(dir, face);
    }
}

/// The last `n` texts added, which are `text` as [`wrap_lines`] or its own line
/// breaks cut it, with the colours of its `runs`: only colours, so its lines
/// stay as they are and where they are. A letter is found again by walking the
/// two together: between lines and words only blanks were dropped.
fn ink_words(frame: &mut Frame, n: usize, text: &str, runs: &[TextRun]) {
    if runs.is_empty() {
        return;
    }
    let first = frame.texts.len().saturating_sub(n);
    let mut from = 0u32;
    let mut source = text.chars().map(|c| {
        let at = from;
        from += c.len_utf16() as u32;
        (at, c)
    });
    for line in &mut frame.texts[first..] {
        let own = line.color;
        let mut inks: Vec<(usize, Color)> = Vec::new();
        for (i, c) in line.text.char_indices() {
            // A tab between words is a space in a wrapped line.
            let Some((at, _)) = source.find(|&(_, s)| s == c || (c == ' ' && matches!(s, '\t' | '\r'))) else { break };
            let color = runs.iter().rev().find(|r| r.from <= at && at < r.to).map_or(own, |r| r.color);
            let end = i + c.len_utf8();
            match inks.last_mut() {
                Some(last) if last.1 == color => last.0 = end,
                _ => inks.push((end, color)),
            }
        }
        // Written from the right, a line's pieces do not follow one another across: it stays one colour.
        let leftward = line.text.chars().any(|c| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}'));
        if !leftward && inks.iter().any(|i| i.1 != own) {
            line.inks = inks;
        }
    }
}

/// Text in from a line's visible end, and off the line itself.
const TEXT_PAD: f32 = 6.0;
const TEXT_GAP: f32 = 3.0;

/// The text alignment a kind has before any is chosen: where its text always
/// sat (top left for a level, a ray and a box; over a line's middle; in a
/// shape's middle), and for a vertical line, near its top on its right.
pub fn text_default(kind: DrawingKind) -> (u8, u8) {
    use DrawingKind as K;
    match kind {
        K::Vertical => (0, 2),
        K::Trendline | K::Channel | K::Regression | K::Flat | K::Disjoint | K::Pitchfork | K::Schiff | K::ModSchiff | K::FibFan | K::GannBox | K::GannFan => (0, 1),
        K::Disk | K::Ellipse | K::Triangle | K::RotRect | K::Arc | K::Curve | K::DCurve | K::Marker => (1, 1),
        _ => (0, 0),
    }
}

/// What of a segment lies in `r`, cut at its edges (Liang–Barsky); `None` off it.
pub fn clip_segment(p: (f32, f32), q: (f32, f32), r: Rect) -> Option<((f32, f32), (f32, f32))> {
    let (dx, dy) = (q.0 - p.0, q.1 - p.1);
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (den, num) in [(-dx, p.0 - r.x), (dx, r.right() - p.0), (-dy, p.1 - r.y), (dy, r.bottom() - p.1)] {
        if den == 0.0 {
            if num < 0.0 {
                return None;
            }
        } else if den < 0.0 {
            t0 = t0.max(num / den);
        } else {
            t1 = t1.min(num / den);
        }
    }
    (t0 <= t1).then(|| ((p.0 + t0 * dx, p.1 + t0 * dy), (p.0 + t1 * dx, p.1 + t1 * dy)))
}

/// Text along a line from `p` to `q`, turned to its slope as TradingView turns
/// it, and never upside down: it reads left to right, or bottom to top on an
/// upright line. Across (`v`): over it, on it, under it. Along (`h`): in from
/// the left end of what of it shows, at that part's middle, or in from its
/// right end. Only the part on the plot counts, so the text stays on screen
/// while the line runs off it; nothing where none of it shows.
pub fn along_line(p: (f32, f32), q: (f32, f32), v: u8, h: u8, plot: Rect) -> Option<TextPlace> {
    let (p, q) = clip_segment(p, q, plot)?;
    let (dx, dy) = (q.0 - p.0, q.1 - p.1);
    let len = dx.hypot(dy);
    let (p, q, u) = match len {
        l if l < 1e-3 => (p, q, (1.0, 0.0)),
        l if dx < -1e-4 * l || (dx.abs() <= 1e-4 * l && dy > 0.0) => (q, p, (-dx / l, -dy / l)),
        l => (p, q, (dx / l, dy / l)),
    };
    let pad = TEXT_PAD.min(len / 2.0);
    let (at, align) = match h {
        1 => (mid(p, q), Align::Center),
        2 => ((q.0 - u.0 * pad, q.1 - u.1 * pad), Align::Right),
        _ => ((p.0 + u.0 * pad, p.1 + u.1 * pad), Align::Left),
    };
    // The side the text's top faces: up the screen on a level line.
    let n = (u.1, -u.0);
    let (off, baseline) = match v {
        1 => (0.0, Baseline::Middle),
        2 => (-TEXT_GAP, Baseline::Top),
        _ => (TEXT_GAP, Baseline::Bottom),
    };
    Some(TextPlace { x: at.0 + n.0 * off, y: at.1 + n.1 * off, align, baseline, dir: u, cut: v == 1 })
}

/// A vertical line's text, upright and reading up it as TradingView has it:
/// top, middle or bottom (`v`) choose where along the line, left, center or
/// right (`h`) which side of it, or on it.
pub fn up_line(x: f32, v: u8, h: u8, plot: Rect) -> Option<TextPlace> {
    along_line((x, plot.bottom()), (x, plot.y), h, 2 - v.min(2), plot)
}

/// Text inside a box, in from the chosen edges, or at `centre` for the
/// middle. Only the part of the box on the plot counts, so the text stays in
/// sight while the box runs off it.
#[allow(clippy::too_many_arguments)]
pub fn in_box(l: f32, t: f32, r: f32, b: f32, centre: (f32, f32), v: u8, h: u8, plot: Rect) -> Option<TextPlace> {
    let (l, t, r, b) = (l.max(plot.x), t.max(plot.y), r.min(plot.right()), b.min(plot.bottom()));
    if l > r || t > b {
        return None;
    }
    let (x, align) = match h {
        1 => (centre.0.within(l, r), Align::Center),
        2 => (r - 4.0, Align::Right),
        _ => (l + 4.0, Align::Left),
    };
    let (y, baseline) = match v {
        1 => (centre.1.within(t, b), Baseline::Middle),
        2 => (b - 3.0, Baseline::Bottom),
        _ => (t + 3.0, Baseline::Top),
    };
    Some(TextPlace { x, y, align, baseline, dir: (1.0, 0.0), cut: false })
}

/// A segment carried out to the plot's edges on the sides asked for.
fn extend(a: (f32, f32), b: (f32, f32), plot: Rect, left: bool, right: bool) -> ((f32, f32), (f32, f32)) {
    let dx = b.0 - a.0;
    if dx.abs() < f32::EPSILON {
        return (a, b);
    }
    let slope = (b.1 - a.1) / dx;
    let at = |x: f32| (x, a.1 + (x - a.0) * slope);
    let (l, r) = if a.0 <= b.0 { (a, b) } else { (b, a) };
    (if left { at(plot.x) } else { l }, if right { at(plot.right()) } else { r })
}

fn stroke(frame: &mut Frame, a: (f32, f32), b: (f32, f32), width: f32, color: Color, dash: Dash) {
    match dash {
        Dash::Dashed => frame.smooth_dashed_line(a.0, a.1, b.0, b.1, width, color, 6.0, 4.0),
        Dash::Dotted => frame.smooth_dashed_line(a.0, a.1, b.0, b.1, width, color, width.max(1.5), 3.0),
        Dash::Solid if a.1 == b.1 => frame.hline(a.0, b.0, a.1, width, color),
        // Its ends round, as a pen leaves them.
        Dash::Solid => frame.stroke(&[a, b], width, color),
    }
}

/// A line through many points, in its dash.
fn trace(frame: &mut Frame, points: &[(f32, f32)], width: f32, color: Color, dash: Dash) {
    match dash {
        Dash::Solid => frame.polyline(points, width, color),
        Dash::Dashed => frame.dashed_polyline(points, width, color, 6.0, 4.0),
        Dash::Dotted => frame.dashed_polyline(points, width, color, width.max(1.5), 3.0),
    }
}

/// A profile's lines as it has them, with the colour each falls back to: the
/// POC, the value area's high, its low. `(spec, price, y, colour)`.
fn profile_lines(d: &Placed<'_>, pr: &Profile, color: Color) -> [(LineSpec, f64, f32, Color); 3] {
    let p = &d.shape.style.profile;
    let (vah, val) = (pr.rows.get(pr.va.1).map_or(0.0, |r| r.0), pr.rows.get(pr.va.0).map_or(0.0, |r| r.1));
    [(p.poc, pr.levels[0], pr.mid(pr.poc), color), (p.vah, pr.levels[1], vah, color.with_alpha(170)), (p.val, pr.levels[2], val, color.with_alpha(170))]
}

/// What a profile puts on the price scale: the price and colour of each of its lines drawn.
pub fn profile_tags(d: &Placed<'_>, theme: &Theme) -> Vec<(f64, Color)> {
    let Some(pr) = &d.profile else { return Vec::new() };
    let style = &d.shape.style;
    if !style.profile.scale_labels.unwrap_or(d.shape.kind == DrawingKind::AnchoredProfile) || style.pane.is_some() {
        return Vec::new();
    }
    let color = style.color.unwrap_or(theme.drawing);
    profile_lines(d, pr, color).into_iter().filter(|l| l.0.on).map(|(spec, price, _, c)| (price, spec.color.unwrap_or(c))).collect()
}

/// A volume profile: its box, its rows from the box's left or right edge
/// (buying and selling side by side, together, or one less the other), the
/// value area's rows the stronger, then its lines.
fn paint_profile(frame: &mut Frame, d: &Placed<'_>, plot: Rect, theme: &Theme, color: Color, font: f32) {
    let Some(pr) = &d.profile else { return };
    let p = &d.shape.style.profile;
    let (x0, x1, top, bottom) = (pr.x0, pr.x1, pr.top(), pr.bottom());
    let box_color = p.box_color.unwrap_or(color.with_alpha(14));
    if box_color.a > 0 {
        frame.rect(x0, top, x1 - x0, bottom - top, box_color);
    }
    if d.selected || d.hovered || d.draft {
        for (a, b) in [((x0, top), (x1, top)), ((x1, top), (x1, bottom)), ((x1, bottom), (x0, bottom)), ((x0, bottom), (x0, top))] {
            stroke(frame, a, b, 1.0, color.with_alpha(120), Dash::Dotted);
        }
    }
    let anchored = d.shape.kind == DrawingKind::AnchoredProfile;
    let right = p.right.unwrap_or(anchored);
    // An anchored profile runs to now: its rows stand against the price scale, in the room past the
    // newest bar, not over the bars it counts.
    let edge = if anchored && right { plot.right() } else { x1 };
    if p.bars {
        let reach = (x1 - x0) * p.width;
        let delta = p.volume == ProfileVolume::Delta;
        let most = pr.rows.iter().map(|r| if delta { (r.2 - r.3).abs() } else { r.2 + r.3 }).fold(0.0, f64::max);
        let (up, down) = (p.up.unwrap_or(theme.study_up.with_alpha(90)), p.down.unwrap_or(theme.study_down.with_alpha(90)));
        let (va_up, va_down) = (p.va_up.unwrap_or(theme.study_up.with_alpha(190)), p.va_down.unwrap_or(theme.study_down.with_alpha(190)));
        let size = font.min(11.0);
        for (i, &(t, b, buy, sell)) in pr.rows.iter().enumerate().filter(|_| most > 0.0) {
            let (cu, cd) = if i >= pr.va.0 && i <= pr.va.1 { (va_up, va_down) } else { (up, down) };
            // A pixel between rows while there is room for one, so each stands apart.
            let h = (b - t - if b - t > 3.0 { 1.0 } else { 0.0 }).max(1.0);
            let len = |v: f64| (v / most) as f32 * reach;
            let (parts, figure) = match p.volume {
                ProfileVolume::UpDown => ([(len(buy), cu), (len(sell), cd)], buy + sell),
                ProfileVolume::Total => ([(len(buy + sell), cu), (0.0, cd)], buy + sell),
                ProfileVolume::Delta => ([(len((buy - sell).abs()), if buy >= sell { cu } else { cd }), (0.0, cd)], buy - sell),
            };
            let mut at = 0.0;
            for (w, c) in parts.into_iter().filter(|(w, _)| *w > 0.0) {
                frame.rect(if right { edge - at - w } else { x0 + at }, t, w, h, c);
                at += w;
            }
            if p.values && b - t >= size {
                let text = format_compact(figure);
                let tone = p.values_color.unwrap_or(theme.text);
                if right {
                    frame.text(edge - at - 3.0, (t + b) / 2.0, text, tone, Align::Right, Baseline::Middle, size, None, Some(plot));
                } else {
                    frame.text(x0 + at + 3.0, (t + b) / 2.0, text, tone, Align::Left, Baseline::Middle, size, None, Some(plot));
                }
            }
        }
    }
    let end = if anchored || d.shape.style.extend_right.unwrap_or(false) { plot.right() } else { x1 };
    for (spec, _, y, c) in profile_lines(d, pr, color).into_iter().filter(|l| l.0.on) {
        stroke(frame, (x0, y), (end, y), spec.width, spec.color.unwrap_or(c), spec.dash);
    }
    // As they stood bar by bar: steps, each level held until the next bar moves it.
    let steps = |pick: &dyn Fn(&(f32, f32, f32, f32)) -> f32| {
        let mut out: Vec<(f32, f32)> = Vec::with_capacity(pr.developing.len() * 2);
        for q in &pr.developing {
            if let Some(&(_, y)) = out.last() {
                out.push((q.0, y));
            }
            out.push((q.0, pick(q)));
        }
        out
    };
    if p.dev_poc.on {
        trace(frame, &steps(&|q| q.1), p.dev_poc.width, p.dev_poc.color.unwrap_or(color.with_alpha(160)), p.dev_poc.dash);
    }
    if p.dev_va.on {
        let c = p.dev_va.color.unwrap_or(color.with_alpha(160));
        trace(frame, &steps(&|q| q.2), p.dev_va.width, c, p.dev_va.dash);
        trace(frame, &steps(&|q| q.3), p.dev_va.width, c, p.dev_va.dash);
    }
}

/// How long an arrowhead's wings are for a line `width` across.
fn head_size(width: f32) -> f32 {
    5.0 + width * 2.5
}

/// An open arrowhead at `tip`, pointing away from `from`: two wings 35° off
/// the line, drawn as the line is — its width, its colour, round at the tip
/// and the wings' ends. A see-through line's goes in the same pen as the line.
fn arrow(frame: &mut Frame, from: (f32, f32), tip: (f32, f32), width: f32, color: Color) {
    let (dx, dy) = (tip.0 - from.0, tip.1 - from.1);
    let len = dx.hypot(dy);
    if len < 1.0 {
        return;
    }
    let (ux, uy) = (dx / len, dy / len);
    let size = head_size(width);
    // cos and sin of 35°.
    let (back, side) = (size * 0.819, size * 0.574);
    let wing = |s: f32| (tip.0 - ux * back - uy * side * s, tip.1 - uy * back + ux * side * s);
    frame.stroke(&[wing(1.0), tip, wing(-1.0)], width, color);
}

/// The way a line runs at its end: from a point far enough back along it that a
/// freehand stroke's last jitter does not turn the head.
fn end_dir(pts: &[(f32, f32)], reach: f32) -> Option<((f32, f32), (f32, f32))> {
    let tip = *pts.last()?;
    let mut back = None;
    for &p in pts.iter().rev().skip(1) {
        if (p.0 - tip.0).hypot(p.1 - tip.1) >= 1.0 {
            back = Some(p);
        }
        if back.is_some() && (p.0 - tip.0).hypot(p.1 - tip.1) >= reach {
            break;
        }
    }
    back.map(|b| (b, tip))
}

/// An arrow marker's neck, where its body meets its head, and its barbs, a little further back: how far along
/// it they are and how far out to a side, as parts of its length. All of it grows with its length.
const NECK: (f32, f32) = (0.775, 0.075);
const BARB: (f32, f32) = (0.745, 0.154);

/// The arrow marker from `a` to its tip at `b`, widening from a point: its tail, a side's neck and barb, its
/// tip, and the other side's barb and neck.
fn marker_outline(a: (f32, f32), b: (f32, f32)) -> [(f32, f32); 6] {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let at = |(along, out): (f32, f32), side: f32| (a.0 + dx * along - dy * out * side, a.1 + dy * along + dx * out * side);
    [a, at(NECK, 1.0), at(BARB, 1.0), b, at(BARB, -1.0), at(NECK, -1.0)]
}

/// Where an arrow marker's words go, and whether that is on it: turned along it and never upside down, on the
/// broad part of its body where they fit there, else over it. An alignment chosen puts them there instead.
fn marker_text(a: (f32, f32), b: (f32, f32), lines: &[String], size: f32, style: &DrawingStyle, plot: Rect) -> Option<(TextPlace, bool)> {
    let len = (b.0 - a.0).hypot(b.1 - a.1);
    let w = lines.iter().map(|l| words_px(l, size, style.face())).fold(0.0, f32::max);
    let high = lines.len() as f32 * (size + LINE_GAP);
    let chosen = style.text_v.is_some() || style.text_h.is_some();
    // From where the body is as thick as the words are high, to where the head narrows to that.
    let from = high * NECK.0 / (2.0 * NECK.1);
    let to = len - high * (1.0 - BARB.0) / (2.0 * BARB.1);
    let fits = to - from >= w + 4.0;
    if fits && !chosen {
        let k = (from + to) / 2.0 / len;
        let at = (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k);
        let on = along_line(a, b, 1, 1, Rect { x: -1e6, y: -1e6, w: 2e6, h: 2e6 })?;
        return Some((TextPlace { x: at.0, y: at.1, ..on }, true));
    }
    let (v, h) = if chosen { (style.text_v.unwrap_or(1), style.text_h.unwrap_or(1)) } else { (0, 1) };
    let mut at = along_line(a, b, v, h, plot)?;
    if v == 1 {
        return Some((at, true));
    }
    // Clear of the body, and of the head where they reach it.
    let reach = if h == 1 { 0.5 + w / 2.0 / len } else { 1.0 };
    let out = len * if reach > BARB.0 { BARB.1 } else { NECK.1 * reach / NECK.0 };
    let side = if v == 0 { out } else { -out };
    at.x += at.dir.1 * side;
    at.y -= at.dir.0 * side;
    Some((at, false))
}

/// A see-through colour as it looks on `under`.
fn over(c: Color, under: Color) -> Color {
    let k = f32::from(c.a) / 255.0;
    let mix = |a: u8, b: u8| (f32::from(a) * k + f32::from(b) * (1.0 - k)).round() as u8;
    Color { r: mix(c.r, under.r), g: mix(c.g, under.g), b: mix(c.b, under.b), a: 255 }
}

/// The heads a line's ends ask for: its first point's (left) and its last's (right).
fn end_arrows(frame: &mut Frame, pts: &[(f32, f32)], style: &DrawingStyle, width: f32, color: Color, solid: bool) {
    let reach = head_size(width);
    let ends = [(style.left_arrow, pts.iter().rev().copied().collect::<Vec<_>>()), (style.right_arrow, pts.to_vec())];
    for (on, run) in ends {
        let Some((from, tip)) = on.then(|| end_dir(&run, reach)).flatten() else { continue };
        if solid {
            // A head of its own past the stroke's end, as wide again as the stroke.
            let (dx, dy) = (tip.0 - from.0, tip.1 - from.1);
            let len = dx.hypot(dy);
            let (ux, uy) = (dx / len, dy / len);
            let half = width;
            let point = (tip.0 + ux * width * 1.6, tip.1 + uy * width * 1.6);
            // Its corners a little round, as a marker's tip is.
            frame.rounded_triangle((tip.0 - uy * half, tip.1 + ux * half), (tip.0 + uy * half, tip.1 - ux * half), point, (width * 0.15).min(2.0), color);
        } else {
            arrow(frame, from, tip, width, color);
        }
    }
}

fn pct(from: f64, to: f64) -> f64 {
    if from == 0.0 {
        0.0
    } else {
        (to - from) / from * 100.0
    }
}

/// A stretch of time as a measure reads it: its two largest units, `3d 4h`,
/// `2h 15m`, `45m`, `30s`; nothing for none.
pub fn span_text(ms: f64) -> String {
    let secs = (ms / 1000.0).round() as i64;
    if secs <= 0 {
        return String::new();
    }
    let units = [(86_400, "d"), (3_600, "h"), (60, "m"), (1, "s")];
    let mut left = secs;
    let mut parts = Vec::new();
    for (size, name) in units {
        if left >= size && parts.len() < 2 {
            parts.push(format!("{}{name}", left / size));
            left %= size;
        } else if !parts.is_empty() {
            break;
        }
    }
    parts.join(" ")
}

fn qty_text(qty: f64, decimals: Option<usize>) -> String {
    match decimals {
        Some(d) => fixed(qty, d),
        None => significant(qty),
    }
}

/// A written note's words as they are laid out: a text's, a callout's, a comment's or a signpost's.
/// What it is painted by, and what the page lays its caret by while they are typed on the chart.
pub struct NoteWords {
    /// Where its first line stands, by `align` and `baseline`; the others under it, [`LINE_GAP`] past `size` apart.
    pub x: f32,
    pub y: f32,
    pub align: Align,
    pub baseline: Baseline,
    pub size: f32,
    pub lines: Vec<String>,
}

pub fn note_words(d: &Placed<'_>, theme: &Theme) -> Option<NoteWords> {
    let style = &d.shape.style;
    let (a, b) = (*d.points.first()?, d.points.get(1));
    let ((x, y), align, baseline, usual) = match d.shape.kind {
        DrawingKind::Text => ((a.0 + 6.0, a.1 - 2.0), Align::Left, Baseline::Bottom, theme.font_px + 1.0),
        DrawingKind::Callout => (*b?, Align::Left, Baseline::Middle, theme.font_px - 1.0),
        DrawingKind::Comment => ((a.0, a.1 - 10.0), Align::Left, Baseline::Bottom, theme.font_px - 1.0),
        DrawingKind::Signpost => ((a.0, a.1 - 30.0), Align::Center, Baseline::Bottom, theme.font_px - 1.0),
        _ => return None,
    };
    let size = style.text_size.unwrap_or(usual);
    let text = d.shape.label.as_deref().unwrap_or_default();
    let lines = match style.wrap_px() {
        Some(w) => wrap_lines(text, w, size, style.face()),
        None => text.split('\n').map(String::from).collect(),
    };
    // One that sits on its anchor grows up from it.
    let up = if baseline == Baseline::Bottom { (lines.len() as f32 - 1.0) * (size + LINE_GAP) } else { 0.0 };
    Some(NoteWords { x, y: y - up, align, baseline, size, lines })
}

/// A note's words in `color`, those with a colour of their own in it, each line on `bg`.
fn write_note(frame: &mut Frame, d: &Placed<'_>, theme: &Theme, color: Color, bg: Option<Color>) {
    let Some(words) = note_words(d, theme) else { return };
    let (style, text) = (&d.shape.style, d.shape.label.as_deref().unwrap_or_default());
    // Nothing written: a text is nothing at all, a callout only its line; the others keep their empty box.
    if text.is_empty() && (d.shape.kind == DrawingKind::Text || d.shape.label.is_none() && d.shape.kind == DrawingKind::Callout) {
        return;
    }
    let face = style.face();
    for (i, line) in words.lines.iter().enumerate() {
        frame.text(words.x, words.y + i as f32 * (words.size + LINE_GAP), line.as_str(), color, words.align, words.baseline, words.size, bg, Some(d.plot));
        frame.restyle_last((1.0, 0.0), face);
    }
    ink_words(frame, words.lines.len(), text, &style.text_runs);
}

pub fn paint(frame: &mut Frame, d: &Placed<'_>, plot: Rect, theme: &Theme) {
    let Some(&a) = d.points.first() else { return };
    let style = &d.shape.style;
    let kind = d.shape.kind;
    let base = style.color.unwrap_or(theme.drawing);
    let color = if d.selected && style.color.is_none() { theme.drawing_selected } else { base };
    let width = style.width.unwrap_or(1.5) + if d.selected { 0.5 } else { 0.0 };
    let dash = if d.draft && style.dash == Dash::Solid { Dash::Dashed } else { style.dash };
    let font = style.text_size.unwrap_or(theme.font_px - 1.0);
    let text_color = style.text_color.unwrap_or(color);
    let fill = if style.fill_on.unwrap_or(true) { Some(style.fill.unwrap_or(base.with_alpha(26))) } else { None };
    let prices: Vec<f64> = d.shape.points.iter().map(|p| p.price).collect();
    let fp = |v: f64| if d.billions { format_billions(v, 0.0) } else { format_price(v, Some(d.precision)) };
    let face = style.face();
    // Wrapped, its text in lines no wider than a line's width or a box's inside;
    // unwrapped, one line as it always was.
    let line_w = style.wrap_px();
    let inner = |l: f32, r: f32| style.wrap.then(|| (r.min(plot.right()) - l.max(plot.x) - 8.0).max(1.0));
    let wrapped = |text: &str, w: Option<f32>, size: f32| match w {
        Some(w) => wrap_lines(text, w, size, style.face()),
        None => vec![text.to_string()],
    };
    let label = |frame: &mut Frame, x: f32, y: f32, text: String, align: Align, baseline: Baseline| {
        text_block(frame, x, y, &wrapped(&text, line_w, font), text_color, align, baseline, font, style.text_bg, Some(plot), (1.0, 0.0), face);
    };
    // Its text where its alignment puts it; a drawing saved before there was one
    // to choose has neither set, and some kinds then keep their text as it was.
    let aligned = style.text_v.is_some() || style.text_h.is_some();
    let (tv, th) = {
        let (v, h) = text_default(kind);
        (style.text_v.unwrap_or(v), style.text_h.unwrap_or(h))
    };
    let put_w = |frame: &mut Frame, at: Option<TextPlace>, text: &str, w: Option<f32>| {
        let Some(at) = at else { return };
        // On its line, it stands in a gap cut from the line, as TradingView draws it.
        let bg = if at.cut { style.text_bg.or(Some(theme.background)) } else { style.text_bg };
        text_block(frame, at.x, at.y, &wrapped(text, w, font), text_color, at.align, at.baseline, font, bg, Some(plot), at.dir, face);
    };
    let put = |frame: &mut Frame, at: Option<TextPlace>, text: &str| put_w(frame, at, text, line_w);
    let (b, c) = (d.points.get(1).copied(), d.points.get(2).copied());
    let (ext_left, ext_right) = style.extends(kind);

    match (kind, b, c) {
        (DrawingKind::Path | DrawingKind::Brush, _, _) => {
            let brush = kind == DrawingKind::Brush;
            let w = if brush { width + 0.5 } else { width };
            // A brush stroke as the hand meant it: smooth, its corners kept (see `freehand`).
            let smoothed = (brush && style.smooth.unwrap_or(true)).then(|| freehand::smooth(&d.points));
            let pts = smoothed.as_deref().unwrap_or(&d.points);
            // One pen for the stroke and its heads: a highlighter's see-through colour is as
            // light where they meet and where the stroke crosses itself as anywhere.
            frame.pen(color.a < 255, |frame| {
                if brush && style.dash == Dash::Solid {
                    // Solid while it is drawn too: a dashed brush stroke reads as broken.
                    frame.stroke(pts, w, color);
                } else if brush {
                    trace(frame, pts, w, color, dash);
                } else if d.draft || dash != Dash::Solid {
                    for pair in pts.windows(2) {
                        stroke(frame, pair[0], pair[1], w, color, dash);
                    }
                } else {
                    frame.stroke(pts, w, color);
                }
                // A highlighter's broad, see-through stroke ends in a solid head past its end, not
                // one laid over it; a brush or a path's in two strokes, as a trendline's.
                end_arrows(frame, pts, style, w, color, brush && w > 4.0);
            });
        }
        // Marks at one point: an arrow at a bar, a flag, a pin, a price's tag.
        (DrawingKind::MarkUp | DrawingKind::MarkDown | DrawingKind::Flag | DrawingKind::Pin | DrawingKind::PriceLabel, _, _) => {
            let (x, y) = a;
            match kind {
                // A fill's arrow at its bar: slim, a fine stem under a small head, out of the candles' way.
                DrawingKind::MarkUp | DrawingKind::MarkDown if style.at_bar => {
                    let c = style.color.unwrap_or(if kind == DrawingKind::MarkUp { theme.study_up } else { theme.study_down });
                    let s = if kind == DrawingKind::MarkUp { 1.0 } else { -1.0 };
                    frame.triangle((x, y), (x - 4.5, y + 7.0 * s), (x + 4.5, y + 7.0 * s), c);
                    stroke(frame, (x, y + 6.0 * s), (x, y + 16.0 * s), 1.5, c, Dash::Solid);
                }
                DrawingKind::MarkUp | DrawingKind::MarkDown => {
                    let c = style.color.unwrap_or(if kind == DrawingKind::MarkUp { theme.study_up } else { theme.study_down });
                    let s = if kind == DrawingKind::MarkUp { 1.0 } else { -1.0 };
                    frame.triangle((x, y), (x - 8.0, y + 10.0 * s), (x + 8.0, y + 10.0 * s), c);
                    frame.rect(x - 3.0, if s > 0.0 { y + 10.0 } else { y - 22.0 }, 6.0, 12.0, c);
                }
                DrawingKind::Flag => {
                    stroke(frame, (x, y), (x, y - 26.0), 1.5, color, Dash::Solid);
                    frame.triangle((x, y - 26.0), (x + 16.0, y - 21.0), (x, y - 16.0), color);
                }
                DrawingKind::Pin => {
                    frame.triangle((x - 5.5, y - 13.0), (x + 5.5, y - 13.0), (x, y), color);
                    frame.circle(x, y - 16.0, 7.0, color);
                    frame.circle(x, y - 16.0, 2.5, theme.background);
                }
                _ => {
                    frame.triangle((x - 5.0, y - 9.0), (x + 5.0, y - 9.0), (x, y - 2.0), color);
                    frame.text(x, y - 9.0, fp(prices[0]), color.contrast_text(), Align::Center, Baseline::Bottom, font, Some(color), Some(plot));
                }
            }
            if let (Some(text), false) = (&d.shape.label, kind == DrawingKind::PriceLabel) {
                label(frame, x + 12.0, y - 16.0, text.clone(), Align::Left, Baseline::Middle);
            }
        }
        // A level, a time, or both through one point.
        (DrawingKind::Horizontal | DrawingKind::Cross | DrawingKind::Vertical, _, _) => {
            if kind != DrawingKind::Vertical {
                let from = if style.from_last { a.0 } else { plot.x };
                stroke(frame, (from, a.1), (plot.right(), a.1), width, color, dash);
            }
            if kind != DrawingKind::Horizontal {
                stroke(frame, (a.0, plot.y), (a.0, plot.bottom()), width, color, dash);
            }
            if style.label_right && kind == DrawingKind::Horizontal {
                // Name and price as one, at the right end, by the price axis.
                let text = match (&d.shape.label, style.price_labels) {
                    (Some(t), true) if !t.is_empty() => format!("{t}  {}", fp(prices[0])),
                    (Some(t), false) => t.clone(),
                    (_, true) => fp(prices[0]),
                    _ => String::new(),
                };
                if !text.is_empty() {
                    label(frame, plot.right() - 6.0, a.1 - 3.0, text, Align::Right, Baseline::Bottom);
                }
            } else {
                match (&d.shape.label, kind) {
                    (Some(text), DrawingKind::Vertical) if aligned => put(frame, up_line(a.0, tv, th, plot), text),
                    // An older vertical line's text, by the pane's left edge at its point.
                    (Some(text), DrawingKind::Vertical) => label(frame, plot.x + 6.0, a.1 - 3.0, text.clone(), Align::Left, Baseline::Bottom),
                    (Some(text), _) => put(frame, along_line((plot.x, a.1), (plot.right(), a.1), tv, th, plot), text),
                    _ => {}
                }
                if style.price_labels {
                    frame.text(plot.right() - 4.0, a.1 - 2.0, fp(prices[0]), text_color, Align::Right, Baseline::Bottom, font, None, Some(plot));
                }
            }
        }
        (DrawingKind::Ray, _, _) => {
            stroke(frame, a, (plot.right(), a.1), width, color, dash);
            if let Some(text) = &d.shape.label {
                // Along what shows of it, from its origin (or the pane's edge) to the right.
                put(frame, along_line(a, (plot.right().max(a.0), a.1), tv, th, plot), text);
            }
            if style.price_labels {
                frame.text(a.0 + 6.0, a.1 + 2.0, fp(prices[0]), text_color, Align::Left, Baseline::Top, font, None, Some(plot));
            }
        }
        (DrawingKind::Circle, _, _) => {
            if let Some(fill) = fill {
                frame.circle(a.0, a.1, CIRCLE_PX, fill);
            }
            frame.ring(a.0, a.1, CIRCLE_PX, width, color);
            if let Some(text) = &d.shape.label {
                frame.text(a.0, a.1, text.clone(), text_color, Align::Center, Baseline::Middle, font, None, Some(plot));
            }
        }
        (DrawingKind::Text, _, _) => {
            if d.draft {
                frame.vline(a.0, a.1 - 4.0, a.1 + 4.0, width, color);
            }
            // Up from its anchor, its last line on it.
            write_note(frame, d, theme, style.text_color.unwrap_or(color), style.text_bg);
        }
        (DrawingKind::Rect, Some(b), _) => {
            if let Some(fill) = fill {
                frame.rect(a.0.min(b.0), a.1.min(b.1), (b.0 - a.0).abs(), (b.1 - a.1).abs(), fill);
            }
            let (l, r, t, btm) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1));
            let (l2, r2) = (if ext_left { plot.x } else { l }, if ext_right { plot.right() } else { r });
            stroke(frame, (l2, t), (r2, t), width, color, dash);
            stroke(frame, (l2, btm), (r2, btm), width, color, dash);
            stroke(frame, (l, t), (l, btm), width, color, dash);
            stroke(frame, (r, t), (r, btm), width, color, dash);
            if style.middle {
                stroke(frame, (l2, (t + btm) / 2.0), (r2, (t + btm) / 2.0), width.min(1.0), color, Dash::Dashed);
            }
            if let Some(text) = &d.shape.label {
                put_w(frame, in_box(l, t, r, btm, mid((l, t), (r, btm)), tv, th, plot), text, inner(l, r));
            }
        }
        (DrawingKind::Fib | DrawingKind::FibExt, Some(b), _) => {
            let o = if kind == DrawingKind::FibExt { c.unwrap_or(a) } else { a };
            let fib = style.fib;
            let (left, right) = (a.0.min(b.0).min(o.0), a.0.max(b.0).max(o.0));
            let (x0, x1) = (if ext_left { plot.x } else { left }, if ext_right { plot.right() } else { right });
            let on = d.fib_levels();
            if let Some(fill) = fill.filter(|_| style.fill_on == Some(true)) {
                for pair in on.windows(2) {
                    let (y0, y1) = (pair[0].1, pair[1].1);
                    frame.rect(x0, y0.min(y1), x1 - x0, (y1 - y0).abs(), pair[0].0.color.unwrap_or(fill).with_alpha(fill.a));
                }
            }
            if fib.trend && !d.draft {
                let tc = if style.color.is_some() { color } else { color.with_alpha(110) };
                stroke(frame, a, b, fib.trend_width, tc, fib.trend_dash);
                if kind == DrawingKind::FibExt {
                    stroke(frame, b, o, fib.trend_width, tc, fib.trend_dash);
                }
            }
            let across = |h: u8| match h {
                1 => ((x0 + x1) / 2.0, Align::Center),
                2 => (x1 - 4.0, Align::Right),
                _ => (x0 + 4.0, Align::Left),
            };
            let (lx, lalign) = across(fib.label_h);
            let (dy, lbase) = match fib.label_v {
                1 => (0.0, Baseline::Middle),
                2 => (2.0, Baseline::Top),
                _ => (-2.0, Baseline::Bottom),
            };
            let labels = style.level_labels.unwrap_or(true);
            for (level, y, price) in &on {
                let c = level.color.unwrap_or(if level.value == 0.0 || level.value == 1.0 { color } else { color.with_alpha(180) });
                stroke(frame, (x0, *y), (x1, *y), width, c, if d.draft { Dash::Dashed } else { level.dash });
                if !labels || !(fib.ratios || fib.prices) {
                    continue;
                }
                let mut text = String::new();
                if fib.ratios {
                    text = trim_level(if fib.percent { level.value * 100.0 } else { level.value });
                    if fib.percent {
                        text.push('%');
                    }
                }
                if fib.prices {
                    let p = fp(*price);
                    if text.is_empty() {
                        text = p;
                    } else {
                        text.push_str("  (");
                        text.push_str(&p);
                        text.push(')');
                    }
                }
                frame.text(lx, y + dy, text, style.text_color.unwrap_or(c), lalign, lbase, font, None, Some(plot));
            }
            if let (true, Some(text), Some(first), Some(last)) = (fib.text, d.shape.label.as_ref().filter(|t| !t.is_empty()), on.first(), on.last()) {
                let (top, bottom) = (first.1.min(last.1), first.1.max(last.1));
                let (tx, talign) = across(fib.text_h);
                let (ty, tbase) = match fib.text_v {
                    0 => (top - 4.0, Baseline::Bottom),
                    2 => (bottom + 4.0, Baseline::Top),
                    _ => ((top + bottom) / 2.0, Baseline::Middle),
                };
                // Wrapped, across the levels' width.
                text_block(frame, tx, ty, &wrapped(text, inner(x0, x1), font), text_color, talign, tbase, font, style.text_bg, Some(plot), (1.0, 0.0), face);
            }
        }
        (DrawingKind::FibTime, Some(b), _) => {
            let span = b.0 - a.0;
            for (n, x) in fib_times(a.0, span, plot) {
                stroke(frame, (x, plot.y), (x, plot.bottom()), width.min(1.5), color, if n == 0 { Dash::Solid } else { dash });
                frame.text(x + 3.0, plot.y + 3.0, fixed(f64::from(n), 0), text_color, Align::Left, Baseline::Top, font, None, Some(plot));
            }
        }
        (k, Some(_), _) if k.is_pattern() => paint_pattern(frame, d, plot, color, width, dash, fill, font),
        (DrawingKind::CyclicLines, Some(b), _) => {
            for (i, x) in cycle_xs(a, b, plot).into_iter().enumerate() {
                stroke(frame, (x, plot.y), (x, plot.bottom()), width, color, if i == 0 { Dash::Solid } else { dash });
            }
        }
        (DrawingKind::TimeCycles, Some(b), _) => {
            let arcs = time_arcs(a, b, plot);
            for arc in &arcs {
                if let Some(fill) = fill {
                    let m = ((arc[0].0 + arc[arc.len() - 1].0) / 2.0, a.1);
                    for w in arc.windows(2) {
                        frame.triangle(m, w[0], w[1], fill);
                    }
                }
                trace(frame, arc, width, color, dash);
            }
            if arcs.is_empty() {
                stroke(frame, a, b, width, color, Dash::Dashed);
            }
        }
        (DrawingKind::SineLine, Some(b), _) => trace(frame, &sine_points(a, b, plot), width, color, dash),
        (DrawingKind::Measure, Some(b), _) => {
            let up = prices[1] >= prices[0];
            // The theme's up and down, as the page made them stand out from its chart.
            let (rise, fall) = theme.measure_tones();
            let tone = style.color.unwrap_or(if up { rise } else { fall });
            frame.rect(a.0.min(b.0), a.1.min(b.1), (b.0 - a.0).abs(), (b.1 - a.1).abs(), style.fill.unwrap_or(tone.with_alpha(40)));
            let mid_y = (a.1 + b.1) / 2.0;
            let mid_x = (a.0 + b.0) / 2.0;
            // A price range has only its rise, a date range only its run.
            let (time, price) = (style.axis != Some(b'p'), style.axis != Some(b't'));
            if time {
                stroke(frame, (a.0, mid_y), (b.0, mid_y), 1.0, tone, Dash::Solid);
                arrow(frame, (a.0, mid_y), (b.0, mid_y), 1.0, tone);
            }
            if price {
                stroke(frame, (mid_x, a.1), (mid_x, b.1), 1.0, tone, Dash::Solid);
                arrow(frame, (mid_x, a.1), (mid_x, b.1), 1.0, tone);
            }
            let (from, to) = (prices[0], prices[1]);
            let sign = if up { "+" } else { "" };
            let bars = d.bars.abs();
            let ticks = ((to - from) / 10f64.powi(-(d.precision as i32))).round();
            let times = (d.shape.points.first().map(|p| p.time), d.shape.points.get(1).map(|p| p.time));
            let span = match times {
                (Some(t0), Some(t1)) => span_text((t1 - t0).abs()),
                _ => String::new(),
            };
            let bar_text = format!("{bars} bar{}{}{span}", if bars == 1 { "" } else { "s" }, if span.is_empty() { "" } else { ", " });
            let text = match (time, price) {
                (false, _) => format!("{sign}{} ({sign}{}%) {sign}{}", fp(to - from), fixed(pct(from, to), 2), fixed(ticks, 0)),
                (_, false) => bar_text,
                _ => format!("{sign}{} ({sign}{}%) {sign}{}, {bar_text}", fp(to - from), fixed(pct(from, to), 2), fixed(ticks, 0)),
            };
            let y = if up { a.1.min(b.1) - 6.0 } else { a.1.max(b.1) + 6.0 };
            frame.text(mid_x, y, text, tone.ink(), Align::Center, if up { Baseline::Bottom } else { Baseline::Top }, font, Some(tone), Some(plot));
            if let Some(text) = &d.shape.label {
                let (l, t, r, btm) = (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1));
                put_w(frame, in_box(l, t, r, btm, (mid_x, mid_y), tv, th, plot), text, inner(l, r));
            }
        }
        (DrawingKind::Long | DrawingKind::Short, Some(_), Some(_)) => paint_position(frame, d, plot, theme, font),
        (DrawingKind::Channel, Some(b), None) => stroke(frame, a, b, width, color, dash),
        (DrawingKind::Channel, Some(_), Some(_)) => {
            let levels = style.levels_for(kind);
            let line = |f: f64| d.channel_line(f).map(|(p, q)| extend(p, q, plot, ext_left, ext_right));
            if let (Some(fill), Some((p0, q0)), Some((p1, q1))) = (fill, line(0.0), line(1.0)) {
                // Two triangles: the band between the main lines.
                frame.triangle(p0, q0, q1, fill);
                frame.triangle(p0, q1, p1, fill);
            }
            for level in levels.iter().filter(|l| l.on || l.value == 0.0 || l.value == 1.0) {
                let Some((p, q)) = line(level.value) else { continue };
                let main = level.value == 0.0 || level.value == 1.0;
                let c = level.color.unwrap_or(if main { color } else { theme.drawing_selected.with_alpha(200) });
                stroke(frame, p, q, if main { width } else { width.min(1.5) }, c, if d.draft { Dash::Dashed } else { level.dash });
            }
            match (&d.shape.label, line(0.0), line(1.0), line(0.5)) {
                // Over the upper main line, on the middle one, or under the lower,
                // along what shows of it.
                (Some(text), Some(m0), Some(m1), Some(half)) if aligned => {
                    let (upper, lower) = if m0.0 .1 + m0.1 .1 <= m1.0 .1 + m1.1 .1 { (m0, m1) } else { (m1, m0) };
                    let (p, q) = match tv {
                        0 => upper,
                        1 => half,
                        _ => lower,
                    };
                    put(frame, along_line(p, q, tv, th, plot), text);
                }
                (Some(text), _, Some((p, q)), _) => label(frame, (p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0 - 4.0, text.clone(), Align::Center, Baseline::Bottom),
                _ => {}
            }
        }
        (DrawingKind::Marker, Some(b), _) => {
            let len = (b.0 - a.0).hypot(b.1 - a.1);
            if len > 1.0 {
                let [tail, n1, h1, tip, h2, n2] = marker_outline(a, b);
                let see_through = color.a < 255;
                frame.pen(see_through, |frame| {
                    for (p, q, r) in [(tail, n1, n2), (n1, tip, n2), (n1, h1, tip), (n2, tip, h2)] {
                        frame.triangle(p, q, r, color);
                    }
                });
                // Its edge drawn over it: its corners round, and on a see-through one a rim a little deeper.
                frame.pen(see_through, |frame| frame.stroke(&[tail, n1, h1, tip, h2, n2, tail], (len * 0.012).clamp(1.0, 5.0), color));
                if let Some(text) = d.shape.label.as_deref().filter(|t| !t.trim().is_empty()) {
                    let lines = match line_w {
                        Some(w) => wrap_lines(text, w, font, style.face()),
                        None => text.split('\n').map(String::from).collect(),
                    };
                    let at = marker_text(a, b, &lines, font, style, plot);
                    if let Some((at, inside)) = at {
                        let ink = style.text_color.unwrap_or(if inside { over(color, theme.background).contrast_text() } else { color.with_alpha(255) });
                        text_block(frame, at.x, at.y, &lines, ink, at.align, at.baseline, font, style.text_bg, Some(plot), at.dir, face);
                    }
                }
            }
        }
        (DrawingKind::PriceNote | DrawingKind::Callout, Some(b), _) => {
            stroke(frame, a, b, width.min(1.5), color, dash);
            frame.circle(a.0, a.1, 2.5, color);
            if kind == DrawingKind::PriceNote {
                frame.text(b.0, b.1, fp(prices[0]), color.contrast_text(), Align::Center, Baseline::Middle, font, Some(color), Some(plot));
            } else {
                // A line of the note each, stacked down from where the box was put.
                write_note(frame, d, theme, style.text_color.unwrap_or(color.contrast_text()), Some(style.text_bg.unwrap_or(color)));
            }
        }
        (DrawingKind::AnchoredVwap, _, _) => {
            let line: Vec<(f32, f32)> = d.series.iter().map(|p| (p.0, p.1)).collect();
            let bands = style.vwap_bands();
            let edge = |j: usize| -> Vec<(f32, f32)> { line.iter().zip(&d.bands).map(|(p, b)| (p.0, b[j])).filter(|p| p.1.is_finite()).collect() };
            // The bands' backgrounds first, each over the one outside it, so the middle is the deepest.
            if let Some(fill) = fill {
                for j in (0..3).rev().filter(|j| bands.get(*j).is_some_and(|b| b.on)) {
                    frame.band(&edge(2 * j), &edge(2 * j + 1), fill);
                }
            }
            for (j, band) in bands.iter().enumerate().take(3).filter(|(_, b)| b.on) {
                for k in [2 * j, 2 * j + 1] {
                    trace(frame, &edge(k), width.min(1.5), band.color.unwrap_or(color), band.dash);
                }
            }
            trace(frame, &line, width, color, dash);
            if let Some(end) = line.last() {
                frame.text(end.0 + 4.0, end.1, "VWAP", text_color, Align::Left, Baseline::Middle, font, None, Some(plot));
            }
            // The anchor on the line itself: the VWAP of its own bar.
            let at = line.first().copied().unwrap_or(a);
            frame.circle(at.0, at.1, 3.0, color);
        }
        (DrawingKind::BarsPattern, Some(b), _) => {
            // The copied range marked where it was taken from; the copy, a wick and a body a bar, where it was put.
            let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
            stroke(frame, (x0, a.1), (x1, a.1), 1.0, color.with_alpha(110), Dash::Dotted);
            let body = (d.bar_px * 0.6).max(1.0);
            for pair in d.series.chunks(2) {
                if let [(x, high, low), (_, open, close)] = pair {
                    let up = close <= open;
                    let tone = if up { theme.study_up } else { theme.study_down }.with_alpha(120);
                    frame.rect(x - 0.5, *high, 1.0, (low - high).max(1.0), tone);
                    frame.rect(x - body / 2.0, open.min(*close), body, (open - close).abs().max(1.0), tone);
                }
            }
        }
        (DrawingKind::VolumeProfile | DrawingKind::AnchoredProfile, _, _) => paint_profile(frame, d, plot, theme, color, font),
        (DrawingKind::FibCircles, Some(b), _) => {
            let r = (b.0 - a.0).hypot(b.1 - a.1);
            stroke(frame, a, b, 1.0, color.with_alpha(110), Dash::Dashed);
            for k in RING_RATIOS {
                if let Some((mut ring, _)) = outline(DrawingKind::Disk, &[a, (a.0 + r * k, a.1)]) {
                    ring.push(ring[0]);
                    frame.polyline(&ring, width.min(1.5), if k == 1.0 { color } else { color.with_alpha(170) });
                }
                frame.text(a.0 + r * k + 3.0, a.1 - 2.0, trim_level(f64::from(k)), text_color, Align::Left, Baseline::Bottom, font, None, Some(plot));
            }
        }
        (DrawingKind::Signpost | DrawingKind::Comment, _, _) => {
            let (x, y) = a;
            let (bg, fg) = (style.text_bg.unwrap_or(color), style.text_color.unwrap_or(color.contrast_text()));
            if kind == DrawingKind::Signpost {
                stroke(frame, (x, y), (x, y - 30.0), 1.5, color, Dash::Solid);
                frame.circle(x, y, 3.0, color);
            } else {
                frame.triangle((x, y), (x + 4.0, y - 10.0), (x + 12.0, y - 10.0), bg);
            }
            // Its lines grow up from where it points.
            write_note(frame, d, theme, fg, Some(bg));
        }
        (DrawingKind::Regression | DrawingKind::Flat | DrawingKind::Disjoint | DrawingKind::Pitchfork | DrawingKind::Schiff | DrawingKind::ModSchiff | DrawingKind::FibFan | DrawingKind::GannBox | DrawingKind::GannFan, Some(_), _) if figure(d).is_some() => {
            let Some((lines, band)) = figure(d) else { return };
            if let (Some(q), Some(fill)) = (band, fill) {
                frame.triangle(q[0], q[1], q[2], fill);
                frame.triangle(q[0], q[2], q[3], fill);
            }
            for (i, (p, q)) in lines.iter().enumerate() {
                // The first is the main line; the rest are its guides, a touch lighter.
                stroke(frame, *p, *q, if i == 0 { width } else { width.min(1.5) }, color, dash);
            }
            match (&d.shape.label, lines.first()) {
                (Some(text), Some(&(p, q))) if aligned => put(frame, along_line(p, q, tv, th, plot), text),
                (Some(text), Some((p, q))) => label(frame, (p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0 - 4.0, text.clone(), Align::Center, Baseline::Bottom),
                _ => {}
            }
        }
        (DrawingKind::Disk | DrawingKind::Ellipse | DrawingKind::Triangle | DrawingKind::RotRect | DrawingKind::Arc | DrawingKind::Curve | DrawingKind::DCurve, Some(b), _) if outline(kind, &d.points).is_some() => {
            let Some((pts, closed)) = outline(kind, &d.points) else { return };
            if let (true, Some(fill)) = (closed, fill) {
                // Every closed shape here is convex: a fan from its middle fills it.
                let m = centre(&pts);
                for i in 0..pts.len() {
                    frame.triangle(m, pts[i], pts[(i + 1) % pts.len()], fill);
                }
            }
            let mut line = pts.clone();
            if closed {
                line.push(pts[0]);
            }
            frame.pen(color.a < 255, |frame| {
                if d.draft || dash != Dash::Solid {
                    for w in line.windows(2) {
                        stroke(frame, w[0], w[1], width, color, dash);
                    }
                } else {
                    frame.stroke(&line, width, color);
                }
                if !closed {
                    end_arrows(frame, &pts, style, width, color, false);
                }
            });
            if let Some(text) = &d.shape.label {
                // In the box around it; its middle the shape's own, as it always was.
                let at = if closed { centre(&pts) } else { mid(a, b) };
                let (l, r) = pts.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(l, r), p| (l.min(p.0), r.max(p.0)));
                let (t, btm) = pts.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(t, b), p| (t.min(p.1), b.max(p.1)));
                put_w(frame, in_box(l, t, r, btm, at, tv, th, plot), text, inner(l, r));
            }
        }
        (_, Some(b), _) => {
            // Trendline.
            let (p, q) = extend(a, b, plot, ext_left, ext_right);
            frame.pen(color.a < 255, |frame| {
                stroke(frame, p, q, width, color, dash);
                if style.left_arrow {
                    arrow(frame, b, a, width, color);
                }
                if style.right_arrow {
                    arrow(frame, a, b, width, color);
                }
            });
            if style.middle {
                let m = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
                frame.circle(m.0, m.1, 3.0 + width / 2.0, color);
            }
            if style.angle && (b.0 - a.0).hypot(b.1 - a.1) > 1.0 {
                // A level line out from the first end, the side the line runs, and the angle between them.
                let side = if b.0 >= a.0 { 1.0 } else { -1.0 };
                stroke(frame, a, (a.0 + 48.0 * side, a.1), width.min(1.0), color, Dash::Dashed);
                let deg = angle_degrees(a.1 - b.1, (b.0 - a.0) * side);
                let at = (a.0 + 54.0 * side, a.1 + if deg >= 0.0 { -2.0 } else { 2.0 });
                frame.text(at.0, at.1, format!("{}°", fixed(f64::from(deg), 1)), text_color, if side > 0.0 { Align::Left } else { Align::Right }, if deg >= 0.0 { Baseline::Bottom } else { Baseline::Top }, font, None, Some(plot));
            }
            if style.price_labels {
                for (i, pt) in [a, b].iter().enumerate() {
                    let above = pt.1 <= [a, b][1 - i].1;
                    frame.text(pt.0, pt.1 + if above { -6.0 } else { 6.0 }, fp(prices[i]), color.contrast_text(), Align::Center, if above { Baseline::Bottom } else { Baseline::Top }, font, Some(color), Some(plot));
                }
            }
            match &d.shape.label {
                Some(text) if aligned => put(frame, along_line(p, q, tv, th, plot), text),
                // An older line's text, level over the middle of its two points.
                Some(text) => label(frame, (a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0 - 4.0, text.clone(), Align::Center, Baseline::Bottom),
                None => {}
            }
            if style.stats && !d.draft {
                let (from, to) = (prices[0], prices[1]);
                let sign = if to >= from { "+" } else { "" };
                let bars = d.bars.abs();
                let text = format!("{sign}{} ({sign}{}%), {bars} bar{}", fp(to - from), fixed(pct(from, to), 2), if bars == 1 { "" } else { "s" });
                let right = if b.0 >= a.0 { b } else { a };
                frame.text(right.0 + 8.0, right.1, text, text_color, Align::Left, Baseline::Middle, font, Some(theme.background.with_alpha(210)), Some(plot));
            }
        }
        _ => {}
    }

    if d.selected || d.ready {
        if let Some((l, t, r, b)) = note_frame(d) {
            frame.stroke_rect(l, t, r - l, b - t, 1.0, theme.drawing_selected);
        }
        if d.selected && !style.locked {
            for (grip, (x, y)) in note_grips(d) {
                if grip.y == 0 {
                    frame.rect(x - 4.5, y - 4.5, 9.0, 9.0, theme.drawing_selected);
                    frame.rect(x - 3.0, y - 3.0, 6.0, 6.0, theme.handle);
                } else {
                    frame.circle(x, y, 5.0, theme.drawing_selected);
                    frame.circle(x, y, 3.5, theme.handle);
                }
            }
        }
        for (i, p) in handles(d).into_iter().enumerate() {
            if square_handle(d.shape.kind, i) {
                frame.rect(p.0 - 4.5, p.1 - 4.5, 9.0, 9.0, theme.drawing_selected);
                frame.rect(p.0 - 3.0, p.1 - 3.0, 6.0, 6.0, theme.handle);
            } else {
                frame.circle(p.0, p.1, 5.0, theme.drawing_selected);
                frame.circle(p.0, p.1, 3.5, theme.handle);
            }
        }
    }
}

/// `0.618` rather than `0.6180000`, `1` rather than `1.0`.
fn trim_level(v: f64) -> String {
    let s = fixed(v, 3);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The coins a position's entry buys (bins/server journal, `coins_of`): what its
/// margin buys at its leverage, or what its risk buys over its stop.
fn position_coins(style: &DrawingStyle, entry: f64, stop: f64) -> f64 {
    let risk_per = (entry - stop).abs();
    if style.by_margin {
        if entry > 0.0 { style.margin.unwrap_or(100.0) * style.leverage.unwrap_or(1.0) / entry } else { 0.0 }
    } else if risk_per > 0.0 {
        let risk = if style.risk_cash { style.risk.unwrap_or(10.0) } else { style.account.unwrap_or(1000.0) * style.risk.unwrap_or(1.0) / 100.0 };
        risk / risk_per
    } else {
        0.0
    }
}

/// The long and short position: a target box and a stop box either
/// side of the entry, with the quantity it holds and what that makes.
fn paint_position(frame: &mut Frame, d: &Placed<'_>, plot: Rect, theme: &Theme, font: f32) {
    let Some((left, right, entry_y, stop_y, target_y)) = d.position_box() else { return };
    let style = &d.shape.style;
    let long = d.shape.kind == DrawingKind::Long;
    let (entry, stop, target) = (d.price(0), d.price(1), d.price(2));
    let profit_line = style.profit_line.unwrap_or(theme.reward);
    let stop_line = style.stop_line.unwrap_or(theme.risk);
    let profit_fill = style.profit_fill.unwrap_or(profit_line.with_alpha(56));
    let stop_fill = style.stop_fill.unwrap_or(stop_line.with_alpha(56));
    let w = right - left;

    frame.rect(left, target_y.min(entry_y), w, (target_y - entry_y).abs(), profit_fill);
    frame.rect(left, stop_y.min(entry_y), w, (stop_y - entry_y).abs(), stop_fill);
    let entry_line = style.color.unwrap_or(Color::hex(0x9598a1));
    frame.hline(left, right, entry_y, 1.0, entry_line);
    if d.selected {
        frame.hline(left, right, target_y, 1.0, profit_line);
        frame.hline(left, right, stop_y, 1.0, stop_line);
    }
    // Its name over the box, or under it where the top is off the plot: a journal
    // trade drawn where it went says which and how it did (web journal/picture.ts).
    if let Some(text) = &d.shape.label {
        let (top, bottom) = (target_y.min(stop_y), target_y.max(stop_y));
        let (y, baseline) = if top - font - 6.0 < plot.y { (bottom + 4.0, Baseline::Top) } else { (top - 4.0, Baseline::Bottom) };
        frame.text(left, y, text.clone(), theme.text, Align::Left, baseline, font, None, Some(plot));
    }
    // Its legs, those its prices allow (bins/server journal, `legs_of`): a
    // dashed line each across the box, named once the figures are up.
    let between = |p: f64, a: f64, b: f64| p > a.min(b) && p < a.max(b);
    let legs: Vec<(u8, f64, f64)> = style
        .legs
        .iter()
        .copied()
        .filter(|&(k, p, _)| match k {
            b't' => between(p, entry, target),
            b'c' => between(p, entry, stop),
            _ => between(p, stop, target) && p != entry,
        })
        .collect();
    let figures = style.always_stats || d.selected || d.hovered || d.draft;
    for &(k, p, percent) in &legs {
        let (color, name) = match k {
            b't' => (profit_line, "TP"),
            b'c' => (stop_line, "SL"),
            _ => (entry_line, "Add"),
        };
        let y = d.y(p);
        frame.dashed_line(left, y, right, y, 1.0, color, 4.0, 3.0);
        if figures {
            frame.text(right - 4.0, y - 2.0, format!("{name} {}%", trim_level(percent)), color, Align::Right, Baseline::Bottom, font, None, Some(plot));
        }
    }
    // The figures come up under the pointer, or once selected.
    if !figures {
        return;
    }

    let tick = 10f64.powi(-(d.precision as i32));
    let risk_per = (entry - stop).abs();
    let reward_per = (target - entry).abs();
    let lot = style.lot.unwrap_or(1.0);
    let qty = position_coins(style, entry, stop) / lot;
    let rr = if risk_per > 0.0 { reward_per / risk_per } else { 0.0 };
    let fp = |v: f64| if d.billions { format_billions(v, 0.0) } else { format_price(v, Some(d.precision)) };
    let cx = left + w / 2.0;
    let text = style.text_color;
    let tag = |frame: &mut Frame, y: f32, s: String, bg: Color, baseline: Baseline| {
        frame.text(cx, y, s, text.unwrap_or(bg.contrast_text()), Align::Center, baseline, font, Some(bg), Some(plot));
    };
    let line = |name: &str, price: f64, amount: f64| {
        let move_pct = pct(entry, price).abs();
        let ticks = ((price - entry).abs() / tick).round();
        if style.compact {
            format!("{} ({}%) {}", fp(price), fixed(move_pct, 2), significant(amount))
        } else {
            format!("{name}: {} ({}%) {}, Amount: {}", fp(price), fixed(move_pct, 2), fixed(ticks, 0), significant(amount))
        }
    };
    let target_above = target_y <= entry_y;
    // What running to the target makes and to the stop loses, the legs on the way filled.
    let dir = if long { 1.0 } else { -1.0 };
    let made = |end: f64| run_to(entry, end, qty * lot, &legs, dir).abs();
    tag(frame, target_y + if target_above { -5.0 } else { 5.0 }, line("Target", target, made(target)), profit_line, if target_above { Baseline::Bottom } else { Baseline::Top });
    tag(frame, stop_y + if target_above { 5.0 } else { -5.0 }, line("Stop", stop, made(stop)), stop_line, if target_above { Baseline::Top } else { Baseline::Bottom });

    let qty = qty_text(qty, style.qty_decimals);
    let (first, second) = match d.last.filter(|_| !d.draft) {
        Some(last) if !style.compact => {
            let pnl = (last - entry) * if long { 1.0 } else { -1.0 } * lot;
            let q = tradoor_core::format::parse_number(&qty).unwrap_or(0.0);
            (format!("Open P&L: {}, Qty: {qty}", significant(pnl * q)), format!("Risk/Reward Ratio: {}", fixed(rr, 2)))
        }
        _ if style.compact => (qty.clone(), fixed(rr, 2)),
        _ => (format!("Qty: {qty}"), format!("Risk/Reward Ratio: {}", fixed(rr, 2))),
    };
    let grey = Color::hex(0x9598a1);
    let (up, down) = if target_above { (Baseline::Top, Baseline::Top) } else { (Baseline::Bottom, Baseline::Bottom) };
    let row = font + 5.0;
    if target_above {
        tag(frame, entry_y + 4.0, first, grey, up);
        tag(frame, entry_y + 4.0 + row, second, grey, up);
    } else {
        tag(frame, entry_y - 4.0 - row, first, grey, down);
        tag(frame, entry_y - 4.0, second, grey, down);
    }
}

/// What a position of `qty` coins makes running from its entry to `end`, the
/// legs on the way filled, against their average entry: all of it closed by
/// then, so the order they fill in does not count — but for takes and cuts
/// asking more than was bought, scaled down to it. (Unsorted: a sort here is
/// kilobytes of engine.)
fn run_to(entry: f64, end: f64, qty: f64, legs: &[(u8, f64, f64)], dir: f64) -> f64 {
    let (mut bought, mut cost, mut out, mut proceeds) = (qty, entry * qty, 0.0, 0.0);
    for &(kind, price, percent) in legs.iter().filter(|l| (l.1 - entry) * (end - entry) > 0.0) {
        let q = percent / 100.0 * qty;
        if kind == b'a' {
            bought += q;
            cost += price * q;
        } else {
            out += q;
            proceeds += price * q;
        }
    }
    if out > bought {
        proceeds *= bought / out;
        out = bought;
    }
    proceeds += end * (bought - out);
    (proceeds - cost) * dir
}

/// How wide `text` is drawn at `size`: its glyphs in a font that was measured,
/// [`glyph_px`] a character in the usual monospace.
pub fn words_px(text: &str, size: f32, face: impl Into<u8>) -> f32 {
    let face = face.into();
    glyphs::px(text, size, face).unwrap_or_else(|| text.chars().count() as f32 * glyph_px(size, face & BOLD != 0))
}

/// A monospace glyph's width for its size: the usual font is a monospace
/// stack, about 0.6 of its size wide, a touch more in bold.
pub fn glyph_px(size: f32, bold: bool) -> f32 {
    size * if bold { 0.64 } else { 0.6 }
}

/// Where a text drawing's words are on screen, as `paint` lays them out:
/// `(left, top, right, bottom)`, with their background's padding. For the
/// text, a callout, a comment and a signpost; `None` with nothing written.
pub fn text_box(d: &Placed<'_>) -> Option<(f32, f32, f32, f32)> {
    note_box(d, false).map(|(b, _)| b)
}

/// `text_box`, and how wide its lines run; `full`: to the width they wrap at, which few of them reach.
fn note_box(d: &Placed<'_>, full: bool) -> Option<((f32, f32, f32, f32), f32)> {
    let text = d.shape.label.as_deref().filter(|t| !t.trim().is_empty())?;
    let style = &d.shape.style;
    let (x, y) = *d.points.first()?;
    // Wrapped as `paint` wraps them, or as written.
    let lines = |size: f32| -> Vec<String> {
        match style.wrap_px() {
            Some(w) => wrap_lines(text, w, size, style.face()),
            None => text.split('\n').map(String::from).collect(),
        }
    };
    let least = style.wrap_px().filter(|_| full).unwrap_or(0.0);
    let block = |size: f32| {
        let l = lines(size);
        (l.len() as f32, l.iter().map(|l| words_px(l, size, style.face())).fold(least, f32::max))
    };
    match d.shape.kind {
        DrawingKind::Text => {
            let size = style.text_size.unwrap_or(12.0);
            let (n, w) = block(size);
            Some(((x, y - 2.0 - (n - 1.0) * (size + LINE_GAP) - size, x + 6.0 + w, y + 2.0), w))
        }
        DrawingKind::Callout => {
            let (bx, by) = *d.points.get(1)?;
            let size = style.text_size.unwrap_or(10.0);
            let (n, w) = block(size);
            Some(((bx - 3.0, by - size / 2.0 - 2.0, bx + w + 3.0, by + (n - 1.0) * (size + LINE_GAP) + size / 2.0 + 2.0), w))
        }
        DrawingKind::Comment | DrawingKind::Signpost => {
            // Its lines, up from its foot.
            let size = style.text_size.unwrap_or(10.0);
            let (n, w) = block(size);
            let (left, bottom) = if d.shape.kind == DrawingKind::Comment { (x, y - 10.0) } else { (x - w / 2.0, y - 30.0) };
            Some(((left - 3.0, bottom - (n - 1.0) * (size + LINE_GAP) - size - 4.0, left + w + 3.0, bottom), w))
        }
        _ => None,
    }
}

/// How far out of its words a note's frame stands, so that they can still be taken hold of between its grips.
const FRAME_PAD: f32 = 5.0;

/// How far a note's frame runs off the plot's right edge, where enough of it is on the plot to take hold of.
fn off_plot(d: &Placed<'_>, l: f32, r: f32) -> f32 {
    let edge = d.plot.right() - FRAME_PAD;
    if l + 40.0 < edge { (r + FRAME_PAD - edge).max(0.0) } else { 0.0 }
}

/// The frame round a picked note's words: as wide as they wrap, its right side in reach where they run off the plot.
pub fn note_frame(d: &Placed<'_>) -> Option<(f32, f32, f32, f32)> {
    note_box(d, true).map(|((l, t, r, b), _)| (l - FRAME_PAD, t - FRAME_PAD, r + FRAME_PAD - off_plot(d, l, r), b + FRAME_PAD))
}

/// A side (`y` 0) or a corner of a note's frame: left or right of it, over or under it (−1, 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grip {
    pub x: i8,
    pub y: i8,
}

/// Where a note's frame is taken hold of: a side sets how wide its lines run, a corner how large its letters are.
/// A callout's and a comment's left side stands where it was put.
pub fn note_grips(d: &Placed<'_>) -> Vec<(Grip, (f32, f32))> {
    let Some((l, t, r, b)) = note_frame(d) else { return Vec::new() };
    let sides: &[i8] = if matches!(d.shape.kind, DrawingKind::Callout | DrawingKind::Comment) { &[1] } else { &[-1, 1] };
    let at = |x: i8, y: i8| (if x < 0 { l } else { r }, match y { 0 => (t + b) / 2.0, 1 => b, _ => t });
    sides.iter().flat_map(|x| [0, -1, 1].map(|y| (Grip { x: *x, y }, at(*x, y)))).collect()
}

/// A note as a grip of it was taken hold of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteSize {
    /// Its words' box, how wide its lines run, whether they wrap there, and its letters' size.
    pub frame: (f32, f32, f32, f32),
    pub width: f32,
    pub wrap: bool,
    pub size: f32,
}

/// The least and the most a note's letters are dragged to.
const NOTE_LETTERS: (f32, f32) = (8.0, 200.0);

pub fn note_size(d: &Placed<'_>, grip: Grip) -> Option<NoteSize> {
    let (frame, width) = note_box(d, true)?;
    // Taken by a right side brought in to the plot's edge, it is as wide as that to begin with.
    let width = if grip == (Grip { x: 1, y: 0 }) { width - off_plot(d, frame.0, frame.2) } else { width };
    let size = d.shape.style.text_size.unwrap_or(if d.shape.kind == DrawingKind::Text { 12.0 } else { 10.0 });
    Some(NoteSize { frame, width, wrap: d.shape.style.wrap, size })
}

impl NoteSize {
    /// The width to wrap at (none: a line as long as it is written) and the letters' size with `grip`
    /// dragged by (`dx`, `dy`). `centred`: it widens to both sides at once.
    pub fn dragged(&self, grip: Grip, dx: f32, dy: f32, centred: bool) -> (Option<f32>, f32) {
        let out = f32::from(grip.x) * dx * if centred { 2.0 } else { 1.0 };
        if grip.y == 0 {
            return (Some((self.width + out).within((self.size * 2.0).max(20.0), 2000.0).round()), self.size);
        }
        // Along the frame's own diagonal, so that either way the pointer goes counts.
        let (w, h) = (self.frame.2 - self.frame.0, self.frame.3 - self.frame.1);
        let along = (out * w + f32::from(grip.y) * dy * h) / (w * w + h * h);
        let size = (self.size * (1.0 + along)).within(NOTE_LETTERS.0, NOTE_LETTERS.1).round();
        (self.wrap.then(|| (self.width * size / self.size).within(20.0, 2000.0).round()), size)
    }
}

/// How far a point is from a box; none inside it.
fn box_distance(p: (f32, f32), (l, t, r, b): (f32, f32, f32, f32)) -> f32 {
    let dx = (l - p.0).max(p.0 - r).max(0.0);
    let dy = (t - p.1).max(p.1 - b).max(0.0);
    dx.hypot(dy)
}

/// How far the inside of a filled box counts as being from it, in pixels: near enough to pick (`HIT_TOLERANCE`),
/// further than a line drawn over it that the pointer is on.
const INSIDE: f32 = 4.0;

/// How far the pointer is from a drawing, in pixels — zero inside a filled
/// shape that is picked by its body.
pub fn distance(d: &Placed<'_>, cursor: (f32, f32), plot: Rect) -> f32 {
    let style = &d.shape.style;
    let kind = d.shape.kind;
    let (ext_left, ext_right) = style.extends(kind);
    match kind {
        DrawingKind::Horizontal if style.from_last => d.points.first().map_or(f32::INFINITY, |a| distance_to_segment(cursor, *a, (plot.right(), a.1))),
        DrawingKind::Long | DrawingKind::Short => match d.position_box() {
            Some((left, right, _, stop, target)) => {
                let (top, bottom) = (stop.min(target), stop.max(target));
                if cursor.0 >= left && cursor.0 <= right && cursor.1 >= top && cursor.1 <= bottom {
                    0.0
                } else {
                    let dx = (left - cursor.0).max(cursor.0 - right).max(0.0);
                    let dy = (top - cursor.1).max(cursor.1 - bottom).max(0.0);
                    dx.hypot(dy)
                }
            }
            None => f32::INFINITY,
        },
        DrawingKind::Channel if d.points.len() >= 3 => {
            let levels = style.levels_for(kind);
            let line = |f: f64| d.channel_line(f).map(|(p, q)| extend(p, q, plot, ext_left, ext_right));
            let mut best = levels
                .iter()
                .filter(|l| l.on || l.value == 0.0 || l.value == 1.0)
                .filter_map(|l| line(l.value))
                .map(|(p, q)| distance_to_segment(cursor, p, q))
                .fold(f32::INFINITY, f32::min);
            if let (true, Some((p0, q0)), Some((p1, _))) = (style.fill_on.unwrap_or(true), line(0.0), line(1.0)) {
                let span = q0.0 - p0.0;
                if span.abs() > f32::EPSILON && (cursor.0 - p0.0) / span >= 0.0 && (cursor.0 - p0.0) / span <= 1.0 {
                    let t = (cursor.0 - p0.0) / span;
                    let y0 = p0.1 + (q0.1 - p0.1) * t;
                    let y1 = y0 + (p1.1 - p0.1);
                    if cursor.1 >= y0.min(y1) && cursor.1 <= y0.max(y1) {
                        best = 0.0;
                    }
                }
            }
            best
        }
        k if k.is_pattern() => pattern_distance(d, cursor, plot),
        DrawingKind::CyclicLines if d.points.len() >= 2 => cycle_xs(d.points[0], d.points[1], plot).into_iter().map(|x| (cursor.0 - x).abs()).fold(f32::INFINITY, f32::min),
        DrawingKind::TimeCycles if d.points.len() >= 2 => time_arcs(d.points[0], d.points[1], plot).iter().map(|arc| polyline_distance(arc, cursor)).fold(distance_to_segment(cursor, d.points[0], d.points[1]), f32::min),
        DrawingKind::SineLine if d.points.len() >= 2 => polyline_distance(&sine_points(d.points[0], d.points[1], plot), cursor),
        DrawingKind::FibTime if d.points.len() >= 2 => {
            let (a, b) = (d.points[0], d.points[1]);
            fib_times(a.0, b.0 - a.0, plot).map(|(_, x)| (cursor.0 - x).abs()).fold(f32::INFINITY, f32::min)
        }
        DrawingKind::Fib | DrawingKind::FibExt if d.points.len() >= 2 => {
            let (a, b) = (d.points[0], d.points[1]);
            let o = if kind == DrawingKind::FibExt { d.points.get(2).copied().unwrap_or(a) } else { a };
            let (left, right) = (a.0.min(b.0).min(o.0), a.0.max(b.0).max(o.0));
            let (x0, x1) = (if ext_left { plot.x } else { left }, if ext_right { plot.right() } else { right });
            if cursor.0 < x0 - 4.0 || cursor.0 > x1 + 4.0 {
                return f32::INFINITY;
            }
            d.fib_levels().iter().map(|(_, y, _)| (cursor.1 - y).abs()).fold(f32::INFINITY, f32::min)
        }
        DrawingKind::Trendline if d.points.len() >= 2 => {
            let (p, q) = extend(d.points[0], d.points[1], plot, ext_left, ext_right);
            distance_to_segment(cursor, p, q)
        }
        DrawingKind::Disk | DrawingKind::Ellipse | DrawingKind::Triangle | DrawingKind::RotRect | DrawingKind::Arc | DrawingKind::Curve | DrawingKind::DCurve => match outline(kind, &d.points) {
            Some((pts, closed)) => {
                let n = pts.len();
                let edges = if closed { n } else { n - 1 };
                let near = (0..edges).map(|i| distance_to_segment(cursor, pts[i], pts[(i + 1) % n])).fold(f32::INFINITY, f32::min);
                if closed && style.fill_on.unwrap_or(true) && inside_convex(&pts, cursor) { 0.0 } else { near }
            }
            None => f32::INFINITY,
        },
        DrawingKind::BarsPattern => d.series.chunks(2).filter_map(|p| p.first()).map(|&(x, h, l)| if cursor.1 >= h && cursor.1 <= l { (cursor.0 - x).abs() } else { f32::INFINITY }).fold(f32::INFINITY, f32::min).min(d.points.iter().map(|p| (cursor.0 - p.0).hypot(cursor.1 - p.1)).fold(f32::INFINITY, f32::min)),
        DrawingKind::AnchoredVwap => d.series.windows(2).map(|w| distance_to_segment(cursor, (w[0].0, w[0].1), (w[1].0, w[1].1))).fold(((cursor.0 - d.points[0].0).hypot(cursor.1 - d.points[0].1) - 4.0).max(0.0), f32::min),
        DrawingKind::VolumeProfile | DrawingKind::AnchoredProfile => match &d.profile {
            Some(pr) => {
                // An anchored one's rows stand against the price scale: picked up there too.
                let x1 = if kind == DrawingKind::AnchoredProfile && style.profile.right.unwrap_or(true) { plot.right() } else { pr.x1 };
                let (x0, t, b) = (pr.x0, pr.top(), pr.bottom());
                let near = d.points.first().map_or(f32::INFINITY, |p| (cursor.0 - p.0).hypot(cursor.1 - p.1));
                if cursor.0 >= x0 && cursor.0 <= x1 && cursor.1 >= t && cursor.1 <= b { 0.0 } else { near.min(distance_to_segment(cursor, (x0, t), (x0, b))).min(distance_to_segment(cursor, (x1, t), (x1, b))) }
            }
            None => d.points.iter().map(|p| (cursor.0 - p.0).hypot(cursor.1 - p.1)).fold(f32::INFINITY, f32::min),
        },
        DrawingKind::FibCircles if d.points.len() >= 2 => {
            let (a, b) = (d.points[0], d.points[1]);
            let (r, at) = ((b.0 - a.0).hypot(b.1 - a.1), (cursor.0 - a.0).hypot(cursor.1 - a.1));
            RING_RATIOS.iter().map(|k| (at - r * k).abs()).fold(f32::INFINITY, f32::min)
        }
        DrawingKind::Signpost | DrawingKind::Comment => {
            let (x, y) = d.points[0];
            let body = text_box(d).map_or(f32::INFINITY, |b| box_distance(cursor, b));
            ((cursor.0 - x).hypot(cursor.1 - (y - 22.0)) - 18.0).max(0.0).min(body)
        }
        // Its words, as wide and as many lines as they are drawn, and its anchor.
        DrawingKind::Text => {
            let (x, y) = d.points[0];
            text_box(d).map_or(f32::INFINITY, |b| box_distance(cursor, b)).min((cursor.0 - x).hypot(cursor.1 - y))
        }
        DrawingKind::Regression | DrawingKind::Flat | DrawingKind::Disjoint | DrawingKind::Pitchfork | DrawingKind::Schiff | DrawingKind::ModSchiff | DrawingKind::FibFan | DrawingKind::GannBox | DrawingKind::GannFan => match figure(d) {
            Some((lines, band)) => {
                let near = lines.iter().map(|(p, q)| distance_to_segment(cursor, *p, *q)).fold(f32::INFINITY, f32::min);
                match band {
                    Some(q) if style.fill_on.unwrap_or(true) && (inside_convex(&[q[0], q[1], q[2]], cursor) || inside_convex(&[q[0], q[2], q[3]], cursor)) => 0.0,
                    _ => near,
                }
            }
            None => f32::INFINITY,
        },
        DrawingKind::MarkUp | DrawingKind::MarkDown | DrawingKind::Flag | DrawingKind::Pin | DrawingKind::PriceLabel => {
            let (x, y) = d.points[0];
            let at = match kind {
                DrawingKind::MarkUp => (x, y + 11.0),
                DrawingKind::MarkDown => (x, y - 11.0),
                DrawingKind::Flag => (x + 6.0, y - 18.0),
                _ => (x, y - 14.0),
            };
            ((cursor.0 - at.0).hypot(cursor.1 - at.1) - 12.0).max(0.0)
        }
        DrawingKind::Marker if d.points.len() >= 2 => {
            let o = marker_outline(d.points[0], d.points[1]);
            let edges = || o.iter().zip(o.iter().cycle().skip(1));
            // Inside where a line from the pointer to the right crosses its edge an odd number of times.
            let crossed = edges().filter(|(p, q)| (p.1 > cursor.1) != (q.1 > cursor.1) && cursor.0 < p.0 + (cursor.1 - p.1) / (q.1 - p.1) * (q.0 - p.0)).count();
            if crossed % 2 == 1 { 0.0 } else { edges().map(|(p, q)| distance_to_segment(cursor, *p, *q)).fold(f32::INFINITY, f32::min) }
        }
        DrawingKind::PriceNote | DrawingKind::Callout if d.points.len() >= 2 => {
            let (a, b) = (d.points[0], d.points[1]);
            let tag = ((cursor.0 - b.0).hypot(cursor.1 - b.1) - 16.0).max(0.0);
            let tag = tag.min(text_box(d).map_or(f32::INFINITY, |bx| box_distance(cursor, bx)));
            distance_to_segment(cursor, a, b).min(tag)
        }
        // A filled box by its inside too, as TradingView's: after anything whose own line is nearer.
        DrawingKind::Rect if d.points.len() >= 2 => {
            let edge = distance_to_drawing(kind, &d.points, cursor, &FIB_LEVELS);
            let (a, b) = (d.points[0], d.points[1]);
            let inside = cursor.0 >= a.0.min(b.0) && cursor.0 <= a.0.max(b.0) && cursor.1 >= a.1.min(b.1) && cursor.1 <= a.1.max(b.1);
            if inside && style.fill_on.unwrap_or(true) { edge.min(INSIDE) } else { edge }
        }
        DrawingKind::Vertical => (cursor.0 - d.points[0].0).abs(),
        DrawingKind::Cross => (cursor.0 - d.points[0].0).abs().min((cursor.1 - d.points[0].1).abs()),
        DrawingKind::Circle => ((cursor.0 - d.points[0].0).hypot(cursor.1 - d.points[0].1) - CIRCLE_PX).max(0.0),
        _ => distance_to_drawing(kind, &d.points, cursor, &FIB_LEVELS),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_arrow_head_follows_the_stroke_not_its_last_jitter() {
        // A freehand stroke heading right, its last step a pixel's wobble upward.
        let pts = [(0.0, 50.0), (20.0, 50.0), (40.0, 50.0), (40.5, 49.6)];
        let (from, tip) = super::end_dir(&pts, 10.0).unwrap();
        assert_eq!(tip, (40.5, 49.6));
        assert!((tip.0 - from.0) >= 10.0 && (tip.1 - from.1).abs() < 1.0);
        // A single point has no way to run.
        assert!(super::end_dir(&[(1.0, 1.0)], 10.0).is_none());
        assert!(super::end_dir(&[(1.0, 1.0), (1.2, 1.1)], 10.0).is_none());
    }

    use super::*;
    use crate::paint::TextCmd;

    const PLOT: Rect = Rect { x: 0.0, y: 0.0, w: 400.0, h: 300.0 };

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn text_runs_along_a_slanted_line_over_on_or_under_it() {
        // Up and to the right at 45°: the text turned to it, reading left to right.
        let (p, q) = ((100.0, 200.0), (200.0, 100.0));
        let r = std::f32::consts::FRAC_1_SQRT_2;
        let top = along_line(p, q, 0, 1, PLOT).unwrap();
        assert!(near(top.dir.0, r) && near(top.dir.1, -r), "{:?}", top.dir);
        assert_eq!((top.align, top.baseline, top.cut), (Align::Center, Baseline::Bottom, false));
        // The middle, three pixels off it on the side the text's top faces: up and left.
        assert!(near(top.x, 150.0 - TEXT_GAP * r) && near(top.y, 150.0 - TEXT_GAP * r), "{top:?}");
        let on = along_line(p, q, 1, 1, PLOT).unwrap();
        assert!(near(on.x, 150.0) && near(on.y, 150.0) && on.cut && on.baseline == Baseline::Middle, "on the line, in a gap cut from it");
        let under = along_line(p, q, 2, 1, PLOT).unwrap();
        assert!(near(under.x, 150.0 + TEXT_GAP * r) && under.baseline == Baseline::Top);
        // Left and right: in from each end, wherever the line was drawn from.
        let left = along_line(q, p, 0, 0, PLOT).unwrap();
        assert!(near(left.dir.0, r) && near(left.dir.1, -r), "drawn right to left, read left to right");
        assert!(near(left.x, 100.0 + (TEXT_PAD - TEXT_GAP) * r) && left.align == Align::Left, "{left:?}");
        let right = along_line(p, q, 0, 2, PLOT).unwrap();
        assert!(near(right.x, 200.0 - TEXT_PAD * r - TEXT_GAP * r) && right.align == Align::Right, "{right:?}");
        // A level line's text is not turned at all.
        assert_eq!(along_line((10.0, 50.0), (90.0, 50.0), 0, 0, PLOT).unwrap().dir, (1.0, 0.0));
    }

    #[test]
    fn an_extended_line_s_text_sits_on_the_part_that_shows() {
        // From far off the left to far off the right, level at y 100: its middle is the plot's.
        let c = along_line((-5_000.0, 100.0), (9_000.0, 100.0), 0, 1, PLOT).unwrap();
        assert!(near(c.x, 200.0) && near(c.y, 97.0), "{c:?}");
        let l = along_line((-5_000.0, 100.0), (9_000.0, 100.0), 0, 0, PLOT).unwrap();
        assert!(near(l.x, TEXT_PAD), "in from the plot's left edge, not the line's: {l:?}");
        assert_eq!(along_line((-50.0, -10.0), (-5.0, -40.0), 0, 1, PLOT), None, "none of it shows");
        assert_eq!(clip_segment((-100.0, 150.0), (500.0, 150.0), PLOT), Some(((0.0, 150.0), (400.0, 150.0))));
    }

    #[test]
    fn a_horizontal_ray_s_text_runs_from_its_origin_to_the_right_edge() {
        let (a, y) = (100.0, 120.0);
        let at = |v, h| along_line((a, y), (PLOT.right(), y), v, h, PLOT).unwrap();
        let tl = at(0, 0);
        assert_eq!((tl.x, tl.y, tl.align, tl.baseline), (a + 6.0, y - 3.0, Align::Left, Baseline::Bottom), "where a ray's text always sat");
        assert_eq!((at(0, 1).x, at(0, 1).align), ((a + PLOT.right()) / 2.0, Align::Center));
        assert_eq!((at(0, 2).x, at(0, 2).align), (PLOT.right() - 6.0, Align::Right));
        assert_eq!((at(2, 2).y, at(2, 2).baseline), (y + 3.0, Baseline::Top));
        // Its origin scrolled off the left: from the plot's edge.
        let off = along_line((-300.0, y), (PLOT.right(), y), 0, 0, PLOT).unwrap();
        assert_eq!(off.x, 6.0);
    }

    #[test]
    fn an_arrow_marker_widens_with_its_length_and_is_held_by_its_body() {
        let wide = |len: f32| {
            let o = marker_outline((0.0, 0.0), (len, 0.0));
            (o[2].1 - o[4].1).abs()
        };
        assert!((wide(400.0) - 4.0 * wide(100.0)).abs() < 0.01 && wide(100.0) > 30.0, "four times as long, four times as wide");
        let o = marker_outline((10.0, 10.0), (110.0, 60.0));
        assert_eq!((o[0], o[3]), ((10.0, 10.0), (110.0, 60.0)), "from the first point, its tip at the second");
    }

    #[test]
    fn an_arrow_marker_s_words_are_on_it_where_they_fit_and_over_it_where_not() {
        let style = DrawingStyle::default();
        let words = ["Buy zone".to_string()];
        let at = |a, b| marker_text(a, b, &words, 14.0, &style, PLOT).unwrap();
        let (on, inside) = at((20.0, 200.0), (380.0, 200.0));
        assert!(inside && on.y == 200.0 && on.x > 200.0 && on.x < 330.0, "on the broad part of its body");
        // Pointing left, still read from left to right.
        let (back, inside) = at((380.0, 200.0), (20.0, 200.0));
        assert!(inside && back.dir.0 > 0.99 && back.x < 200.0);
        let (over, inside) = at((100.0, 200.0), (160.0, 200.0));
        assert!(!inside && over.y < 200.0 - 60.0 * BARB.1, "a short one's words are clear of it");
        let below = DrawingStyle::from_pairs([("textV", "bottom")]);
        assert!(marker_text((20.0, 200.0), (380.0, 200.0), &words, 14.0, &below, PLOT).is_some_and(|(p, inside)| !inside && p.y > 200.0));
    }

    #[test]
    fn a_rectangle_s_text_takes_nine_places_inside_it() {
        let (l, t, r, b) = (100.0, 50.0, 300.0, 250.0);
        let mut seen = Vec::new();
        for v in 0..3u8 {
            for h in 0..3u8 {
                let p = in_box(l, t, r, b, (200.0, 150.0), v, h, PLOT).unwrap();
                let x = [l + 4.0, 200.0, r - 4.0][usize::from(h)];
                let y = [t + 3.0, 150.0, b - 3.0][usize::from(v)];
                assert_eq!((p.x, p.y), (x, y), "{v}/{h}");
                assert_eq!(p.align, [Align::Left, Align::Center, Align::Right][usize::from(h)]);
                assert_eq!(p.baseline, [Baseline::Top, Baseline::Middle, Baseline::Bottom][usize::from(v)]);
                assert!(p.x >= l && p.x <= r && p.y >= t && p.y <= b, "inside");
                seen.push((p.x as i32, p.y as i32));
            }
        }
        seen.dedup();
        assert_eq!(seen.len(), 9);
        // Half off the top left of the plot: the text in the part that shows.
        let p = in_box(-100.0, -80.0, 200.0, 100.0, (50.0, 10.0), 0, 0, PLOT).unwrap();
        assert_eq!((p.x, p.y), (4.0, 3.0));
        let m = in_box(-100.0, -80.0, 200.0, 100.0, (50.0, 10.0), 1, 1, PLOT).unwrap();
        assert_eq!((m.x, m.y), (50.0, 10.0));
        assert_eq!(in_box(500.0, 10.0, 600.0, 50.0, (550.0, 30.0), 0, 0, PLOT), None, "off the plot");
    }

    #[test]
    fn a_vertical_line_s_text_reads_up_it() {
        let x = 150.0;
        let top_right = up_line(x, 0, 2, PLOT).unwrap();
        assert_eq!(top_right.dir, (0.0, -1.0), "upright, reading bottom to top");
        // Near the top, ending there, on the line's right.
        assert_eq!((top_right.x, top_right.y, top_right.align, top_right.baseline), (x + 3.0, PLOT.y + 6.0, Align::Right, Baseline::Top));
        let bottom_left = up_line(x, 2, 0, PLOT).unwrap();
        assert_eq!((bottom_left.x, bottom_left.y, bottom_left.align, bottom_left.baseline), (x - 3.0, PLOT.bottom() - 6.0, Align::Left, Baseline::Bottom));
        let middle = up_line(x, 1, 1, PLOT).unwrap();
        assert_eq!((middle.x, middle.y, middle.align, middle.cut), (x, 150.0, Align::Center, true));
        assert_eq!(up_line(-20.0, 0, 2, PLOT), None, "scrolled off");
    }

    fn wrap(text: &str, px: f32) -> Vec<String> {
        wrap_lines(text, px, 10.0, false)
    }

    #[test]
    fn text_wraps_at_spaces_to_fit_its_width() {
        // Size 10: a glyph 6 px, so 60 px holds 10 characters.
        assert_eq!(wrap("the quick brown fox jumps", 60.0), ["the quick", "brown fox", "jumps"]);
        assert_eq!(wrap("exactly10c fits", 60.0), ["exactly10c", "fits"], "a line as wide as the width fits");
        assert_eq!(wrap("short", 60.0), ["short"]);
        assert_eq!(wrap("", 60.0), [""]);
    }

    #[test]
    fn wrapped_text_breaks_where_the_field_it_is_typed_in_does() {
        assert_eq!(wrap("a  lot   of    spaces", 600.0), ["a  lot   of    spaces"], "spaces as typed");
        assert_eq!(wrap("  in\nfour  words   here  ", 60.0), ["  in", "four", "words", "here"], "but those a line breaks at");
        assert_eq!(wrap("a\n\nb", 60.0), ["a", "", "b"]);
        // After a hyphen, not before a number it is the minus of.
        assert_eq!(wrap("a risk-reward of 1-2", 60.0), ["a risk-", "reward of", "1-2"]);
        assert_eq!(wrap("falling -5555", 60.0), ["falling", "-5555"]);
        assert_eq!(wrap("2024-2025-2026", 60.0), ["2024-2025-", "2026"]);
        assert_eq!(wrap("so…wait", 40.0), ["so…", "wait"]);
    }

    #[test]
    fn a_word_longer_than_the_width_breaks_inside_it() {
        assert_eq!(wrap("abcdefghijklmnopqrstuvwxyz", 60.0), ["abcdefghij", "klmnopqrst", "uvwxyz"]);
        assert_eq!(wrap("hi abcdefghijklmno x", 60.0), ["hi", "abcdefghij", "klmno x"], "the rest of it starts the next line");
        // Narrower than a glyph: a character a line, never none.
        assert_eq!(wrap("abc", 2.0), ["a", "b", "c"]);
    }

    #[test]
    fn the_lines_already_written_are_kept() {
        assert_eq!(wrap("one two\n\nthree", 600.0), ["one two", "", "three"]);
        assert_eq!(wrap("one two three\r\nfour", 48.0), ["one two", "three", "four"]);
    }

    type Pieces = Vec<(String, Option<Color>)>;
    /// The pieces of each line of `text` with `runs`, and what is not painted by them: the lines themselves.
    fn inked(kind: DrawingKind, text: &str, pairs: &[(&str, &str)]) -> Vec<Pieces> {
        let mut shape = DrawingShape::new(Some(1), kind, vec![Anchor { time: 0.0, price: 1.0 }; 2]);
        shape.label = Some(text.into());
        shape.style = DrawingStyle::from_pairs([("textSize", "10"), ("textColor", "#111111")].into_iter().chain(pairs.iter().copied()));
        let draw = |shape: &DrawingShape| {
            let mut f = Frame::default();
            f.begin(400.0, 300.0, 1.0, Color::hex(0));
            let placed = Placed { shape, points: vec![(50.0, 90.0), (60.0, 40.0)], selected: false, draft: false, hovered: false, ready: false, bars: 0, scale: PriceScale::new(crate::scale::ScaleMode::Normal, 0.0, 300.0, (0.0, 0.0)), precision: 2, billions: false, last: None, plot: PLOT, fit: None, series: vec![], bar_px: 5.0, bands: vec![], profile: None };
            paint(&mut f, &placed, PLOT, &Theme::default());
            f.texts
        };
        let texts = draw(&shape);
        shape.style.text_runs.clear();
        let plain = draw(&shape);
        let bare = |t: &TextCmd| TextCmd { inks: vec![], ..t.clone() };
        assert_eq!(texts.iter().map(bare).collect::<Vec<_>>(), plain, "its colours change nothing else");
        assert!(plain.iter().all(|t| t.inks.is_empty()));
        texts
            .iter()
            .map(|t| {
                let mut from = 0;
                let out = t.inks.iter().map(|&(end, c)| (t.text[std::mem::replace(&mut from, end)..end].to_string(), (c != t.color).then_some(c))).collect();
                assert!(t.inks.is_empty() || from == t.text.len(), "every letter is in a piece");
                out
            })
            .collect()
    }

    #[test]
    fn words_in_colours_of_their_own_keep_them_across_breaks_wraps_and_long_letters() {
        let (red, blue) = (Color::hex(0xff0000), Color::hex(0x0000ff));
        let p = |t: &str, c: Option<Color>| (t.to_string(), c);
        // As typed, a colour over the break and one word.
        let lines = inked(DrawingKind::Text, "up 40%\nwait for it", &[("textRuns", "3-11:#ff0000|16-18:#0000ff")]);
        assert_eq!(lines, [vec![p("up ", None), p("40%", Some(red))], vec![p("wait", Some(red)), p(" for ", None), p("it", Some(blue))]]);
        // Wrapped at 10 letters: the blanks dropped at a line's end count.
        let wrap = [("wrap", "1"), ("wrapW", "60")];
        let lines = inked(DrawingKind::Text, "  one   two three\tfour", &[wrap[0], wrap[1], ("textRuns", "8-17:#ff0000|18-22:#0000ff")]);
        assert_eq!(lines, [vec![], vec![p("two three", Some(red))], vec![p("four", Some(blue))]]);
        // A word broken inside it.
        let lines = inked(DrawingKind::Text, "abcdefghijklmno", &[wrap[0], wrap[1], ("textRuns", "8-12:#ff0000")]);
        assert_eq!(lines, [vec![p("abcdefgh", None), p("ij", Some(red))], vec![p("kl", Some(red)), p("mno", None)]]);
        // ₹ is one unit and three bytes, the rocket two and four, नमस्ते six and eighteen.
        let text = "₹5 🚀 नमस्ते ok";
        let at = |s: &str| text[..text.find(s).unwrap()].encode_utf16().count();
        let runs = format!("0-1:#ff0000|{}-{}:#0000ff|{}-{}:#ff0000", at("🚀"), at("🚀") + 2, at("नमस्ते"), at(" ok"));
        let lines = inked(DrawingKind::Text, text, &[("textRuns", &runs)]);
        assert_eq!(lines, [vec![p("₹", Some(red)), p("5 ", None), p("🚀", Some(blue)), p(" ", None), p("नमस्ते", Some(red)), p(" ok", None)]]);
        // A callout, a comment and a signpost the same.
        for kind in [DrawingKind::Callout, DrawingKind::Comment, DrawingKind::Signpost] {
            let lines = inked(kind, "one two three", &[wrap[0], wrap[1], ("textRuns", "4-9:#ff0000")]);
            assert_eq!(lines, [vec![p("one ", None), p("two", Some(red))], vec![p("t", Some(red)), p("hree", None)]], "{kind:?}");
        }
        // Hebrew runs the other way: one colour.
        assert_eq!(inked(DrawingKind::Text, "שלום abc", &[("textRuns", "5-8:#ff0000")]), [vec![]]);
    }

    #[test]
    fn runs_that_make_no_sense_are_left_out_and_none_reaches_past_the_text() {
        let runs = |v: &str| DrawingStyle::from_pairs([("textRuns", v)]).text_runs;
        assert_eq!(runs(""), []);
        assert_eq!(runs("|||:|-:|5|5-|a-b:#ff0000|3-1:#ff0000|2-2:#ff0000|-1-4:#ff0000|0-99999999999:#ff0000|0-2|0-2:red;|0-2:"), []);
        assert_eq!(runs("x|1-3:#ff0000|"), [TextRun { from: 1, to: 3, color: Color::hex(0xff0000) }]);
        assert_eq!(runs(&"0-1:#ff0000|".repeat(5000)).len(), MAX_RUNS);
        let red = Some(Color::hex(0xff0000));
        assert_eq!(inked(DrawingKind::Text, "ab", &[("textRuns", "1-4000000000:#ff0000|50-60:#00ff00")]), [vec![("a".to_string(), None), ("b".to_string(), red)]]);
        assert_eq!(inked(DrawingKind::Text, "ab", &[("textRuns", "7-9:#ff0000")]), [vec![]]);
        // Half of a rocket: the letter goes by where it begins.
        assert_eq!(inked(DrawingKind::Text, "🚀a", &[("textRuns", "1-3:#ff0000")]), [vec![("🚀".to_string(), None), ("a".to_string(), red)]]);
        assert_eq!(inked(DrawingKind::Text, "", &[("textRuns", "0-3:#ff0000")]), Vec::<Pieces>::new());
    }

    #[test]
    fn bold_text_is_wider_so_wraps_sooner() {
        // 63 px: 10 glyphs of 6, but only 9 of 6.4.
        assert_eq!(wrap_lines("abcde fghi", 63.0, 10.0, false), ["abcde fghi"]);
        assert_eq!(wrap_lines("abcde fghi", 63.0, 10.0, true), ["abcde", "fghi"]);
        assert!(near(glyph_px(10.0, false), 6.0) && near(glyph_px(10.0, true), 6.4));
        // A width a whole number of glyphs holds them all, rounding aside.
        assert_eq!(wrap_lines("abcde fghi", 64.0, 10.0, true), ["abcde fghi"]);
    }

    #[test]
    fn words_have_a_font_of_their_own() {
        let of = |pairs: &[(&str, &str)]| DrawingStyle::from_pairs(pairs.iter().copied());
        assert_eq!((of(&[("textFont", "jost")]).face(), of(&[("textFont", "caveat"), ("bold", "1")]).face()), (1 << FONT_SHIFT, 5 << FONT_SHIFT | BOLD));
        assert_eq!((of(&[("textFont", "")]).face(), of(&[("textFont", "comic")]).face(), of(&[]).face()), (0, 0, 0));
        // Narrower letters than the chart's monospace: more of them to a line.
        assert_eq!(wrap_lines("abcde fghi", 55.0, 10.0, 0), ["abcde", "fghi"]);
        assert_eq!(wrap_lines("abcde fghi", 55.0, 10.0, 1 << FONT_SHIFT), ["abcde fghi"]);
    }

    #[test]
    fn in_a_proportional_font_words_wrap_by_their_own_glyphs() {
        let place = |text: &str| words_px(text, 10.0, false);
        let mono = (place("illii"), place("WWWWW"), wrap("illi illi WWWW", 60.0));
        assert_eq!((mono.0, mono.1), (30.0, 30.0));
        // An i a quarter of its size wide, a W all of it.
        glyphs::set(Some(Box::new(|c, _| match c { 'i' | 'l' | ' ' => 0.25, _ => 1.0 })), false);
        let own = (place("illii"), place("WWWWW"), wrap("illi illi WWWW", 60.0), wrap("WWWWWWWi", 60.0));
        glyphs::set(None, false);
        assert_eq!((own.0, own.1), (12.5, 50.0));
        assert_eq!(own.2, ["illi illi", "WWWW"], "22.5 px, and 65 with the next word");
        assert_eq!(own.3, ["WWWWWW", "Wi"], "a long word broken where it stops fitting");
        assert_eq!((place("illii"), place("WWWWW"), wrap("illi illi WWWW", 60.0)), mono, "the monospace back");
    }

    #[test]
    fn wrap_reads_from_its_keys_and_is_off_unset() {
        assert_eq!(DrawingStyle::default().wrap_px(), None, "a drawing saved before: unwrapped");
        assert_eq!(DrawingStyle::from_pairs([("wrapW", "160")]).wrap_px(), None, "a width alone wraps nothing");
        assert_eq!(DrawingStyle::from_pairs([("wrap", "1")]).wrap_px(), Some(WRAP_PX));
        // A brush stroke smooth unless turned off.
        assert_eq!((DrawingStyle::default().smooth, DrawingStyle::from_pairs([("smooth", "0")]).smooth), (None, Some(false)));
        assert_eq!(DrawingStyle::from_pairs([("wrap", "true"), ("wrapW", "160")]).wrap_px(), Some(160.0));
        assert_eq!(DrawingStyle::from_pairs([("wrap", "1"), ("wrapW", "1")]).wrap_px(), Some(20.0), "kept to a usable width");
        assert_eq!(DrawingStyle::from_pairs([("wrap", "1"), ("wrapW", "nope")]).wrap_px(), Some(WRAP_PX));
    }

    #[test]
    fn a_block_s_lines_stack_by_its_baseline_and_line_up_by_its_align() {
        let lines: Vec<String> = ["one", "two", "three"].map(String::from).to_vec();
        let at = |baseline, dir: (f32, f32)| {
            let mut f = Frame::default();
            text_block(&mut f, 100.0, 100.0, &lines, Color::hex(0xffffff), Align::Right, baseline, 10.0, None, None, dir, BOLD);
            f.texts.iter().map(|t| (t.x, t.y, t.align, t.baseline, t.dir, t.face)).collect::<Vec<_>>()
        };
        let ys = |v: Vec<(f32, f32, Align, Baseline, (f32, f32), u8)>| v.iter().map(|t| t.1).collect::<Vec<_>>();
        // Over a line: its last line on the anchor, the block growing up.
        assert_eq!(ys(at(Baseline::Bottom, (1.0, 0.0))), [72.0, 86.0, 100.0]);
        // Under a line, or at a box's top: its first on the anchor, growing down.
        assert_eq!(ys(at(Baseline::Top, (1.0, 0.0))), [100.0, 114.0, 128.0]);
        assert_eq!(ys(at(Baseline::Middle, (1.0, 0.0))), [86.0, 100.0, 114.0], "centred on it");
        // Each line lined up on the anchor by itself: right, here, at x 100.
        assert!(at(Baseline::Top, (1.0, 0.0)).iter().all(|t| t.0 == 100.0 && t.2 == Align::Right && t.5 == BOLD));
        // Upright text reading up a vertical line stacks across it: its lines to the right.
        let up = at(Baseline::Top, (0.0, -1.0));
        assert_eq!(up.iter().map(|t| (t.0, t.1)).collect::<Vec<_>>(), [(100.0, 100.0), (114.0, 100.0), (128.0, 100.0)]);
        assert!(up.iter().all(|t| t.4 == (0.0, -1.0)));
        // Along a 45° rise, a line below is down and to the right of the one above.
        let r = std::f32::consts::FRAC_1_SQRT_2;
        let slant = at(Baseline::Top, (r, -r));
        assert!(near(slant[1].0 - slant[0].0, 14.0 * r) && near(slant[1].1 - slant[0].1, 14.0 * r), "{slant:?}");
    }

    #[test]
    fn text_alignment_reads_from_its_keys_and_older_drawings_have_none() {
        let old = DrawingStyle::from_pairs([("color", "#ff0000"), ("textSize", "14")]);
        assert_eq!((old.text_v, old.text_h, old.bold, old.italic), (None, None, false, false), "a drawing saved before: as it was");
        let s = DrawingStyle::from_pairs([("textV", "top"), ("textH", "right"), ("bold", "1"), ("italic", "true")]);
        assert_eq!((s.text_v, s.text_h, s.bold, s.italic), (Some(0), Some(2), true, true));
        let s = DrawingStyle::from_pairs([("textV", "middle"), ("textH", "center"), ("bold", "0")]);
        assert_eq!((s.text_v, s.text_h, s.bold, s.fib.text_v, s.fib.text_h), (Some(1), Some(1), false, 1, 1), "a fib reads the same keys");
        assert_eq!(text_default(DrawingKind::Ray), (0, 0));
        assert_eq!(text_default(DrawingKind::Trendline), (0, 1));
        assert_eq!(text_default(DrawingKind::Vertical), (0, 2));
        assert_eq!(text_default(DrawingKind::Ellipse), (1, 1));
    }

    #[test]
    fn a_positions_legs_change_what_its_target_and_stop_come_to() {
        let s = DrawingStyle::from_pairs([("legs", "t,110,50|a,95,100|x,1,1|c,96")]);
        assert_eq!(s.legs, vec![(b't', 110.0, 50.0), (b'a', 95.0, 100.0)]);
        assert_eq!(run_to(100.0, 120.0, 2.0, &[], 1.0), 40.0);
        assert_eq!(run_to(100.0, 120.0, 2.0, &s.legs, 1.0), 30.0, "half taken at 110, half run to 120; the add is not on the way");
        assert_eq!(run_to(100.0, 90.0, 2.0, &s.legs, 1.0), -30.0, "two more coins at 95, all four stopped at 90");
        assert_eq!(run_to(100.0, 90.0, 1.0, &[(b'c', 95.0, 50.0)], -1.0), 7.5, "a short gains as it falls");
    }

    #[test]
    fn a_measure_reads_its_span_in_its_two_largest_units() {
        let (m, h, d) = (60_000.0, 3_600_000.0, 86_400_000.0);
        assert_eq!(span_text(0.0), "");
        assert_eq!(span_text(30_000.0), "30s");
        assert_eq!(span_text(45.0 * m), "45m");
        assert_eq!(span_text(2.0 * h + 15.0 * m), "2h 15m");
        assert_eq!(span_text(3.0 * d + 4.0 * h + 5.0 * m), "3d 4h");
        assert_eq!(span_text(3.0 * d + 5.0 * m), "3d", "a unit left empty ends it: 3d, not 3d 5m");
        assert_eq!(span_text(400.0 * d), "400d");
    }

    #[test]
    fn an_angle_is_near_the_library_s() {
        for (rise, run) in [(1.0, 1.0), (1.0, 3.0), (-2.0, 1.0), (5.0, 0.2), (0.0, 1.0), (-0.3, 4.0)] {
            let exact = (rise as f32).atan2(run).to_degrees();
            assert!((angle_degrees(rise, run) - exact).abs() < 0.1, "{rise}/{run}: {} vs {exact}", angle_degrees(rise, run));
        }
        assert_eq!(angle_degrees(3.0, 0.0), 90.0);
    }

    #[test]
    fn shapes_are_traced_where_they_are_drawn() {
        let (pts, closed) = outline(DrawingKind::Disk, &[(100.0, 100.0), (150.0, 100.0)]).unwrap();
        assert!(closed && pts.len() == ROUND_STEPS);
        assert!(pts.iter().all(|p| ((p.0 - 100.0).hypot(p.1 - 100.0) - 50.0).abs() < 0.05), "every point 50px out, after 48 turns too");
        let (pts, _) = outline(DrawingKind::Ellipse, &[(0.0, 0.0), (200.0, 100.0)]).unwrap();
        assert!((pts[0].0 - 200.0).abs() < 0.01 && (pts[0].1 - 50.0).abs() < 0.01, "{:?}", pts[0]);
        assert!((pts[12].0 - 100.0).abs() < 0.05 && (pts[12].1 - 100.0).abs() < 0.05, "a quarter round: {:?}", pts[12]);
        let (pts, _) = outline(DrawingKind::RotRect, &[(0.0, 0.0), (100.0, 0.0), (50.0, 30.0)]).unwrap();
        assert_eq!(pts[2], (100.0, 30.0));
        let (pts, closed) = outline(DrawingKind::Arc, &[(0.0, 0.0), (100.0, 0.0), (50.0, 40.0)]).unwrap();
        assert!(!closed && (pts[16].0 - 50.0).abs() < 0.01 && (pts[16].1 - 40.0).abs() < 0.01, "through its third point: {:?}", pts[16]);
        assert!(inside_convex(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)], (5.0, 5.0)));
        assert!(!inside_convex(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)], (15.0, 5.0)));
    }

    #[test]
    fn patterns_and_cycles_are_laid_out() {
        assert_eq!(DrawingKind::Xabcd.arity(), 5);
        assert_eq!(DrawingKind::HeadShoulders.arity(), 7);
        assert_eq!(DrawingKind::Elliott5.arity(), 6);
        assert_eq!(DrawingKind::ElliottWxy.arity(), 4);
        assert_eq!(DrawingKind::SineLine.arity(), 2);
        let plot = Rect { x: 0.0, y: 0.0, w: 400.0, h: 300.0 };
        let zig = [(10.0, 200.0), (60.0, 100.0), (110.0, 150.0), (160.0, 80.0), (210.0, 130.0)];
        assert!(is_peak(&zig, 1) && !is_peak(&zig, 2) && !is_peak(&zig, 0));
        assert_eq!(guides(DrawingKind::Xabcd, &zig, plot).len(), 4);
        assert_eq!(guides(DrawingKind::Xabcd, &zig[..3], plot).len(), 1, "only the guides whose turns are placed");
        let tri = [(0.0, 100.0), (50.0, 200.0), (100.0, 120.0), (150.0, 180.0)];
        let sides = guides(DrawingKind::TrianglePattern, &tri, plot);
        assert!((sides[0].1.0 - sides[1].1.0).abs() < 0.01 && (sides[0].1.1 - sides[1].1.1).abs() < 0.5, "the sides meet: {sides:?}");
        assert_eq!(cycle_xs((100.0, 0.0), (150.0, 0.0), plot), vec![100.0, 150.0, 200.0, 250.0, 300.0, 350.0, 400.0]);
        let arcs = time_arcs((100.0, 200.0), (140.0, 200.0), plot);
        assert!(arcs.len() >= 10 && arcs.iter().any(|a| (a[0].0 - 140.0).abs() < 0.01 && (a[12].1 - 180.0).abs() < 0.1), "a semicircle 20 up");
        let wave = sine_points((100.0, 50.0), (140.0, 150.0), plot);
        let near = |x: f32| wave.iter().min_by(|p, q| (p.0 - x).abs().total_cmp(&(q.0 - x).abs())).unwrap().1;
        assert!((near(100.0) - 50.0).abs() < 0.5 && (near(140.0) - 150.0).abs() < 0.5 && (near(340.0) - 50.0).abs() < 1.0, "crest, trough, crest again");
        assert!(wave.first().unwrap().0 <= 0.0 && wave.last().unwrap().0 >= 400.0);
    }

    #[test]
    fn kinds_and_significant_digits() {
        for k in DrawingKind::ALL {
            assert_eq!(DrawingKind::parse(k.as_str()), Some(k));
            assert!(k.arity() >= 1);
        }
        assert_eq!(significant(77_123.4), "77123");
        assert_eq!(significant(12.345), "12.35");
        assert_eq!(significant(0.000012345), "0.0000123");
        assert_eq!(significant(-0.5), "-0.500");
    }

    #[test]
    fn styles_read_from_strings() {
        let margin = DrawingStyle::from_pairs([("sizeBy", "margin"), ("margin", "200"), ("leverage", "5")]);
        assert_eq!(position_coins(&margin, 100.0, 90.0), position_coins(&margin, 100.0, 50.0), "the stop moves what it risks, not its size");
        assert_eq!(position_coins(&margin, 100.0, 90.0), 10.0);
        assert_eq!(position_coins(&DrawingStyle::from_pairs([("riskUnit", "cash"), ("risk", "20")]), 100.0, 90.0), 2.0, "its risk over its stop");
        let s = DrawingStyle::from_pairs([("color", "#ff0000"), ("width", "3"), ("dash", "dotted"), ("extendRight", "1"), ("levels", "0,1|0.5,0,#00ff00,dashed|bad"), ("riskUnit", "cash"), ("nope", "x")]);
        assert_eq!(s.color, Some(Color::hex(0xff0000)));
        assert_eq!((s.width, s.dash, s.extend_right, s.risk_cash), (Some(3.0), Dash::Dotted, Some(true), true));
        let levels = s.levels.unwrap();
        assert_eq!(levels.len(), 2);
        assert_eq!(levels[1], Level { value: 0.5, on: false, color: Some(Color::hex(0x00ff00)), dash: Dash::Dashed });
        let f = DrawingStyle::from_pairs([("trendOn", "0"), ("trendDash", "dotted"), ("reverse", "1"), ("levelsAs", "percent"), ("labelH", "right"), ("labelV", "middle"), ("textV", "bottom"), ("logLevels", "1")]).fib;
        assert_eq!((f.trend, f.trend_dash, f.reverse, f.percent, f.label_h, f.label_v, f.text_h, f.text_v, f.log), (false, Dash::Dotted, true, true, 2, 1, 1, 2, true));
        assert_eq!(DrawingStyle::default().levels_for(DrawingKind::Fib).len(), 24);
        assert_eq!(trim_level(0.618), "0.618");
        assert_eq!(trim_level(1.0), "1");
    }
}
