//! The chart: data, view, interaction, and the frame that draws them.


use std::cell::RefCell;
use std::rc::Rc;

use tradoor_core::num::Within;
use crate::plots::{stroke, PlotType};
use tradoor_core::chart::{engine_series_with, EngineSeries};
use tradoor_core::indicators::Series;
use tradoor_core::format::{format_billions, format_compact, format_countdown, format_price, format_turnover, price_precision};
use tradoor_core::live::LiveBar;
use tradoor_core::indicators::profile::value_area;
use tradoor_core::indicators::bar_delta;
use tradoor_core::studies::{anchor_period, compute_study_with, idle_study, open_interest_live, parse_studies, ComputedStudy, Group, LineStyle, LineType, Pattern, StudyFill, StudyInputs, StudyKind, StudySpec, Tone, source_price, FROM_EDGE, RIGHT_EDGE};
use tradoor_core::time::DAY;
use tradoor_core::{Calendar, Candle, ChartTimeframe, Interval};
use tradoor_core::timeframe::Source;

use crate::color::Color;
use crate::drawings::{self, Anchor, Dash, DrawingKind, DrawingShape, DrawingStyle, Grip, NoteSize, PaneKey, Placed, Profile, MAX_POINTS};
use crate::footprint;
use crate::glyphs;
use crate::geometry::{logical_to_time, ribbon_runs, time_to_logical, visible_slice, RibbonRun};
use crate::paint::{Align, Baseline, Frame, Rect};
use crate::scale::{PriceScale, ScaleMode, TimeScale, MIN_BAR_SPACING};
use crate::tpo;
use crate::trades::{marks_of, TradeFill, TradeMark, TradeStyle};
use crate::ohlc_bars;
use crate::volume_candles;
use crate::theme::Theme;
use crate::ticks;

mod slots;
#[cfg(test)]
mod edges;

/// A height of a script's shape at least this is as many pixels under its pane's top; at most minus this, over its foot.
/// No market's price is near it. The page's own drawings count from it (web/src/lib/trend-layer.ts `TOP`).
const FROM_TOP: f64 = 1e15;
/// A note's letters, of the chart's.
const NOTE_SIZE: f32 = 0.9;
/// How tall a script's ribbon stands along the top of its pane.
const RIBBON_PX: f32 = 19.0;

const TIME_AXIS_HEIGHT: f32 = 22.0;
const MIN_AXIS_WIDTH: f32 = 56.0;
const MIN_PANE_HEIGHT: f32 = 40.0;
const SEPARATOR_GRAB: f32 = 4.0;
/// A finger takes the footprint table's top edge from further off.
const TABLE_EDGE_TOUCH: f32 = 12.0;
/// A chart opens on this many bars: all of them at once makes every candle a
/// hairline, which shows the trend and nothing about any setup.
const DEFAULT_VISIBLE_BARS: f64 = 150.0;
/// Fewer bars than this open spaced as if there were this many: a few candles, not slivers.
const FEW_BARS: f64 = 30.0;
/// The most bars a chart of 15 minutes or shorter shows at once, zoomed all
/// the way out — its draw distance. A frame costs what the bars on screen
/// cost, and a minute chart zoomed out to half a pixel a bar drew 4,800 of
/// them, three times as many as at this. Longer charts zoom out to `MIN_BAR_SPACING`.
const MAX_SHOWN_SHORT_BARS: f64 = 1_500.0;
const SHORT_BAR_MS: i64 = 15 * 60_000;
const RIGHT_MARGIN_BARS: f64 = 2.0;
/// The Stonky logo's height on the chart, in CSS pixels; the page draws it (`Legend::mark`).
const MARK: f32 = 26.0;

/// Whether a study's figures move with the forming bar. VWAP levels read their
/// own hourly and daily bars; volume delta waits for a bar's buyers, which only
/// a closed one reports.
fn reads_bars(kind: StudyKind) -> bool {
    !matches!(kind, StudyKind::VwapLevels | StudyKind::VolumeDelta | StudyKind::VisibleProfile | StudyKind::LiqLevels | StudyKind::Flow | StudyKind::Formula)
}

/// The bars a study is worked out over: the closed ones and the forming one,
/// but closed alone for volume delta, and for open interest, which folds the
/// forming bar in itself.
fn study_bars<'a>(kind: StudyKind, closed: &'a [Candle], bars: &'a [Candle]) -> &'a [Candle] {
    if matches!(kind, StudyKind::OpenInterest | StudyKind::VolumeDelta) { closed } else { bars }
}

/// How often, at most, a tick within the forming bar moves the indicators:
/// with months of minutes held, the ribbon alone takes milliseconds.
const SETTLE_MS: i64 = 100;

/// The bars a study is first worked out over on a tick, doubled until they
/// agree with the whole; from half of all the bars on, it is the whole.
const TAIL: usize = 512;

/// `part`, a series worked out over the bars from `from` on, over `whole` from
/// its middle on — where it agrees with `whole` there, so that the bars before
/// were enough to settle it. Averages that carry all of history converge on the
/// whole's figures; one anchored further back than the part reaches does not.
fn splice(whole: &mut Series, part: &Series, from: usize) -> bool {
    let mid = part.len() / 2;
    let near = |(a, b): (&Option<f64>, &Option<f64>)| match (a, b) {
        (Some(a), Some(b)) => (a - b).abs() <= 1e-9 * a.abs().max(b.abs()),
        (a, b) => a == b,
    };
    if whole.len() != from + part.len() || !whole[from + mid..].iter().zip(&part[mid..]).take(8).all(near) {
        return false;
    }
    whole[from + mid..].copy_from_slice(&part[mid..]);
    true
}

/// Where the logo stands: bottom left of the price pane, where it has room —
/// above `bottom`, the footprint's stats table where it is shown.
fn mark_at(plot: Rect, bottom: f32) -> Option<(f32, f32)> {
    (plot.w >= 160.0 && bottom - plot.y >= 110.0).then(|| (plot.x + 12.0, bottom - 12.0 - MARK))
}

/// How many bars past the last one a key level still in force runs, unless its settings say otherwise.
const LEVEL_AHEAD_BARS: f64 = 8.0;
const CLICK_SLOP: f32 = 5.0;
/// A fingertip rolls further than a mouse moves in a click: past five pixels a
/// tap read as a slide, and a tool's point was not placed.
const TAP_SLOP: f32 = 12.0;
/// Shapes at this id and under are the page's own (positions, orders, a pattern), not the reader's drawings.
const PAGE_SHAPES: i64 = -1_000_000;
/// What shows at least of a level drawn from the last bar on, however near that is to the axis: enough to take hold of.
const FROM_LAST_PX: f32 = 72.0;
/// A drawing over more than this share of its pane is moved only once picked, so the chart can still be panned.
const GRAB_COVER: f32 = 0.35;
/// How near an anchor handle counts as grabbing it.
const HANDLE_HIT: f32 = 9.0;
/// And of a finger's.
const HANDLE_TOUCH: f32 = 15.0;
/// How near a grip of a note's frame takes hold of it: short of its words, which move it. A finger's reach is longer.
const GRIP_HIT: f32 = 8.0;
const GRIP_TOUCH: f32 = 12.0;
/// How far a drag must move vertically before it takes an autoscaled pane's
/// price axis over, so a sideways pan with a shaky hand keeps autoscale.
const VERTICAL_PAN_SLOP: f32 = 24.0;
const HIT_TOLERANCE: f32 = 8.0;
/// A weak magnet takes a bar's open, high, low or close within this many pixels.
const MAGNET_PX: f32 = 14.0;
/// How large a flow mark is drawn, by how hard its minute ran.
const FLOW_MIN_RADIUS: f32 = 4.0;
const FLOW_MAX_RADIUS: f32 = 10.0;
/// How near an alert's line the pointer must be to take it. A hairline is hard
/// to hit, so the grab reaches further than the line is drawn.
const ALERT_HIT_PX: f32 = 7.0;
/// And a finger held on one, broader than a pointer and covering what it aims at.
const ALERT_HOLD_PX: f32 = 16.0;

/// The magnet: anchors placed or dragged land on a bar's open, high,
/// low or close — when near one (weak, elsewhere on a whole tick) or always
/// (strong) — and on the bar's own time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Magnet {
    Off,
    Weak,
    Strong,
}
const BRUSH_SAMPLE: f32 = 3.0;
/// How far (px) a brush stroke kept thinned may stray from the one drawn.
const BRUSH_THIN: f32 = 0.5;
/// How long a liquidation stays in the feed before it is gone.
const LIQUIDATION_TTL: i64 = 5_000;
/// A new hit slides the stack up over this long, and fades in as it arrives.
const LIQUIDATION_ENTER: i64 = 260;
/// The fade at the end of a hit's five seconds.
const LIQUIDATION_FADE: i64 = 900;
/// Rows of the feed that fit before the chart starts disappearing behind it.
const LIQUIDATION_ROWS: usize = 10;
/// Pings held at once; older ones drop off even before their time is up.
const MAX_LIQUIDATIONS: usize = 400;
/// Ask for older history once fewer than this many bars remain off the left edge.
const HISTORY_MARGIN_BARS: f64 = 80.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The last anchor landed; the page saves it. A `text` drawing still needs its label.
    /// `pane`: the lower pane it was drawn in, `None` for the price pane.
    DrawingCreated { kind: DrawingKind, points: Vec<Anchor>, pane: Option<PaneKey> },
    /// A tool that reads the candles (a position, an anchored VWAP, a volume
    /// profile, a bars pattern) was started in an indicator's pane: nothing is
    /// drawn, and the page says it goes on the price pane.
    CandlesOnly(DrawingKind),
    SelectionChanged(Option<i64>),
    DeleteRequested(i64),
    /// Moved or reshaped by hand; the page saves its new anchors.
    DrawingChanged { id: i64, points: Vec<Anchor> },
    /// Several drawings moved as one, or a `copy` of each dragged out of them (the ones it was taken
    /// from stay): the page saves the anchors. `nudged`: by an arrow key, more of which may follow.
    DrawingsMoved { list: Vec<(i64, Vec<Anchor>)>, copy: bool, nudged: bool },
    /// The drawings picked besides the selected one.
    AlsoPicked(Vec<i64>),
    /// A note's frame was dragged by a side or a corner: the width its words wrap at (none: they do not)
    /// and their size, and its anchors, which keep the rest of it in place.
    NoteSized { id: i64, points: Vec<Anchor>, wrap: Option<f32>, size: f32 },
    /// Double-clicked; the page opens its label for editing.
    EditRequested(i64),
    /// A tool finished or was cancelled; the palette falls back to select.
    ToolFinished,
    /// The view is near the oldest bar held.
    NeedHistory { before: i64 },
    PaneWeightsChanged(String),
    /// The footprint's table was dragged: how tall a row of it now stands.
    FootprintTableChanged(f32),
    /// Every pane follows the bars on screen again, or one stopped doing so.
    AutoScaleChanged(bool),
    /// A price alert's line was dragged to a new price.
    AlertMoved { id: i64, price: f64 },
}

/// A minute whose taker flow ran hard one way, marked where it traded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowMark {
    pub at: i64,
    pub price: f64,
    /// Net dollars: buyers took more above zero, sellers below.
    pub usd: f64,
}

/// A day a stock's chart marks along the foot of its price pane: a corporate
/// action read from its prices, or an announcement, by `kind` (see `EVENT_KINDS`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EventMark {
    pub at: i64,
    pub kind: u8,
}

/// Each kind's letter and colour: a split or bonus, an order won, results, a
/// board meeting, a dividend, a bonus or split announced.
const EVENT_KINDS: [(&str, u32); 7] = [("S", 0xb57cff), ("O", 0x26c281), ("R", 0x4c8dff), ("B", 0x8a8f98), ("D", 0xf0b429), ("B", 0xff8a65), ("$", 0x2dd4bf)];
const EVENT_R: f32 = 6.5;
/// The kinds named on a tag rather than lettered: split and bonus (a dividend is a `D` disc).
const EVENT_WORDS: [Option<&str>; 7] = [Some("Split"), None, None, None, None, Some("Bonus"), Some("Deal")];

/// An active price alert, drawn as a level across the price pane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AlertLine {
    pub id: i64,
    pub price: f64,
    /// Its own colour, opacity and all; the theme's alert colour when none.
    pub color: Option<Color>,
    pub dash: Dash,
    pub width: f32,
}

impl AlertLine {
    /// A level as alerts are drawn unless styled: the theme's colour, dashed, a pixel wide.
    pub fn at(id: i64, price: f64) -> Self {
        Self { id, price, color: None, dash: Dash::Dashed, width: 1.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    Default,
    Crosshair,
    Pointer,
    Grabbing,
    Move,
    ColResize,
    RowResize,
    NsResize,
    NwseResize,
    NeswResize,
}

impl Cursor {
    pub fn css(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Crosshair => "crosshair",
            Self::Pointer => "pointer",
            Self::Grabbing => "grabbing",
            Self::Move => "move",
            Self::ColResize => "ew-resize",
            Self::RowResize => "row-resize",
            Self::NsResize => "ns-resize",
            Self::NwseResize => "nwse-resize",
            Self::NeswResize => "nesw-resize",
        }
    }
}

/// The page's pane buttons (`.pane-tools`, web): 3 px under a pane's top, a row 21 px
/// tall, up to five buttons (about 120 px) left of the plot's right edge.
const PANE_TOOLS_ROW: f32 = 28.0;
const PANE_TOOLS_WIDTH: f32 = 124.0;

/// A script table laid out on its pane (`Chart::table_box`).
struct TableBox {
    left: f32,
    top: f32,
    widths: Vec<f32>,
    row_h: f32,
    size: f32,
}

/// The OHLC readout for the bar under the pointer, or the newest bar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Legend {
    pub index: Option<usize>,
    pub time: i64,
    pub ohlc: String,
    pub change: String,
    pub up: bool,
    pub volume: String,
    /// `(studyId:lineKey, formatted value)`.
    pub values: Vec<(String, String)>,
    /// The pointer over the price pane: its y and the price there, for the
    /// page's add-alert button on the price axis.
    pub cursor: Option<(f32, f64)>,
    /// Where the price axis starts.
    pub axis_x: f32,
    /// Where the bar under the pointer stands, for a line the page holds on it.
    pub bar_x: Option<f32>,
    /// The alert line under the pointer, and its y.
    pub alert: Option<(i64, f32)>,
    /// A line the page drew that a drag acts on (an order system's), under the pointer, and its y.
    pub live: Option<(i64, f32)>,
    /// The flow mark under the pointer: which one, and where it sits.
    pub flow: Option<(usize, f32, f32)>,
    /// The event mark under the pointer: which one, and where it sits.
    pub event: Option<(usize, f32, f32)>,
    /// The footprint cell under the pointer, as the screen groups it, for the
    /// page to hang its reading on.
    pub footprint: Option<FootprintCell>,
    /// The TPO profile under the pointer, for the page's menu on it.
    pub tpo: Option<tpo::Hover>,
    /// The Stonky mark's top left and its inks, where the page draws it over a
    /// live chart (`set_page_mark`).
    pub mark: Option<(f32, f32, Color, Color)>,
    /// Each pane below the price pane, by its group, and where its top stands:
    /// for the page to list a pane's studies at its own top. True for a strip
    /// under the candles, inside the price pane: no pane to move, fold or maximize.
    pub panes: Vec<(&'static str, f32, bool)>,
    /// The bottom of a script's table at the price pane's top right: the page's info box starts under it.
    pub table: Option<f32>,
}

/// One footprint row under the pointer: its bar, the prices it covers, what
/// was bought and sold there, and where it sits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FootprintCell {
    pub time: i64,
    pub price: f64,
    pub step: f64,
    pub buy: f64,
    pub sell: f64,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StudyMeta {
    pub id: String,
    pub label: String,
    pub group: &'static str,
    pub hidden: bool,
    /// `(studyId:lineKey, label, colour, width)` as they draw now, the reader's
    /// style applied. A width of 0 is not stroked: it only carries values for
    /// the legend and the axis. Last, what it draws as by its own (`plots::PlotType`'s code), 0 where
    /// it has no choice of type: a level, a tag, a line drawn as nothing.
    pub lines: Vec<(String, String, Color, f32, u8)>,
    /// A script's fills: `(studyId:fillKey, what it shades between, colour)`, each with a row to turn it off or colour it.
    pub fills: Vec<(String, String, Color)>,
    pub stats: Vec<(String, String)>,
}

/// What a line draws as by its own, as a plot type: None where it has no choice of one.
fn own_type(line: &tradoor_core::studies::StudyLine) -> Option<PlotType> {
    match (line.kind, line.style) {
        (LineType::Histogram, _) => Some(PlotType::Columns),
        _ if line.level => None,
        (LineType::Line, LineStyle::None | LineStyle::Tag) => None,
        _ if line.dots => Some(PlotType::Circles),
        _ if line.area => Some(PlotType::AreaBreaks),
        (LineType::Line, LineStyle::Step) => Some(PlotType::StepBreaks),
        (LineType::Line, _) => Some(PlotType::LineBreaks),
    }
}

/// The exchanges' marks as the page numbers them (web/src/lib/mark-order.ts MARK_ORDER): a script's
/// line named after one wears its mark on the axis.
const MARK_NAMES: [&str; 26] = ["binance", "bybit", "okx", "bitget", "gate", "htx", "bitfinex", "aster", "lighter", "kraken", "deribit", "hyperliquid", "coinbase", "bitstamp", "bingx", "blofin", "bitunix", "upbit", "bithumb", "kucoin", "cryptocom", "hashkey", "mexc", "woofi", "nado", "poloniex"];

/// The shade between two lines over one bar's stretch, from `u0` and `l0` to `u1` and `l1`:
/// where they cross on the way, two triangles meeting there, so none of it is shaded twice.
fn shade_stretch(f: &mut Frame, (u0, l0): ((f32, f32), (f32, f32)), (u1, l1): ((f32, f32), (f32, f32)), color: Color) {
    let (d0, d1) = (u0.1 - l0.1, u1.1 - l1.1);
    if d0 * d1 < 0.0 {
        let t = d0 / (d0 - d1);
        let p = (u0.0 + t * (u1.0 - u0.0), u0.1 + t * (u1.1 - u0.1));
        f.triangle(u0, l0, p, color);
        f.triangle(p, u1, l1, color);
    } else {
        f.band(&[u0, u1], &[l0, l1], color);
    }
}

/// Where `clipspikes` cuts a script's scale: 1.2 × the 95th percentile of its values' size in view
/// (the nearest rank), so one bar of 30 × the rest no longer squeezes them into slivers. Under 20
/// values the 95th is the largest, and nothing is cut; nor where most are 0 (a thin market's
/// volume), which would cut every bar to nothing. `None` with no value at all.
fn spike_cut(values: &[f64]) -> Option<f64> {
    let mut size: Vec<f64> = values.iter().filter(|v| v.is_finite()).map(|v| v.abs()).collect();
    if size.is_empty() {
        return None;
    }
    size.sort_by(f64::total_cmp);
    let most = size[(size.len() * 95).div_ceil(100).max(1) - 1];
    let largest = size[size.len() - 1];
    Some(if most > 0.0 { (most * SPIKE_ROOM).min(largest) } else { largest })
}


/// How far over the 95th percentile a `clipspikes` scale reaches: the bars just under it whole, with room.
const SPIKE_ROOM: f64 = 1.2;

/// A script's mark under or over a bar on the price chart (`Chart::bar_marks`): its middle, size, and what it says.
struct BarMark {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    size: f32,
    shape: Option<BarShape>,
    glyph: String,
    detail: String,
    color: Color,
    /// One of the reader's own trades (`Chart::trade_marks_on`).
    trade: Option<TradeLook>,
}

impl BarMark {
    /// The middle of a trade's tag: at the end of its box towards its candle, its figures beyond.
    fn tag_y(&self) -> f32 {
        self.trade.as_ref().map_or(self.y, |k| if k.buy { self.y - (self.h - k.side) / 2.0 } else { self.y + (self.h - k.side) / 2.0 })
    }
}

/// How a trade's mark is drawn, past what every bar mark has.
struct TradeLook {
    buy: bool,
    /// On paper: outlined, never filled as a real one is.
    paper: bool,
    /// The letter on its round tag; none for an arrow.
    letter: Option<&'static str>,
    /// How wide and high the tag or the arrow is.
    side: f32,
    /// Another tag lies over most of it: its letter would show through.
    covered: bool,
    /// Its figures are written by it.
    words: bool,
    /// The candle's end it belongs to: a line runs to it where the mark stands off.
    from: f32,
}

/// A trade's arrow, and how far a label's point reaches towards its candle.
const TRADE_ARROW: f32 = 9.0;

/// The shapes a bar mark's symbol is drawn as, crisp at any size; any other text is written.
#[derive(Clone, Copy, Debug, PartialEq)]
enum BarShape {
    Square,
    Circle,
    Up,
    Down,
    Diamond,
}

fn bar_shape(glyph: &str) -> Option<BarShape> {
    match glyph.trim() {
        "■" | "▪" => Some(BarShape::Square),
        "●" | "•" => Some(BarShape::Circle),
        "▲" => Some(BarShape::Up),
        "▼" => Some(BarShape::Down),
        "◆" => Some(BarShape::Diamond),
        _ => None,
    }
}

/// The trades' marks, and the bars they were worked out for: how many, the first and last, the timeframe and the session.
type TradesOn = ((usize, i64, i64, ChartTimeframe, i64), Rc<Vec<TradeMark>>);

/// The bar mark under (x, y), a few pixels' slack about it: the nearest.
fn bar_mark_at(marks: &[BarMark], x: f32, y: f32) -> Option<usize> {
    marks
        .iter()
        .enumerate()
        .filter(|(_, m)| (m.x - x).abs() <= m.w / 2.0 + 3.0 && (m.y - y).abs() <= m.h / 2.0 + 3.0)
        .min_by(|a, b| (a.1.x - x).hypot(a.1.y - y).total_cmp(&(b.1.x - x).hypot(b.1.y - y)))
        .map(|(k, _)| k)
}

/// Where a label above a point (`up`) or under one stands so it overprints none already drawn: moved past
/// one it would cover. `sideways`, a label held in a pane's strip (`clipspikes`): beside it, on its own
/// point's side, while that fits in the pane. Otherwise up from it for a label above (down when the pane's
/// top is in the way), down for one under. A few moves at most; still covering one then, it stays where it got to.
fn keep_off(taken: &[(f32, f32, f32, f32)], (mut left, mut top, w, h): (f32, f32, f32, f32), up: bool, sideways: bool, plot: Rect) -> (f32, f32) {
    for _ in 0..8 {
        let Some(&(ol, ot, ow, oh)) = taken.iter().find(|(ol, ot, ow, oh)| left < ol + ow + 1.0 && *ol < left + w + 1.0 && top < ot + oh + 1.0 && *ot < top + h + 1.0) else { break };
        let side = if left + w / 2.0 >= ol + ow / 2.0 { ol + ow + 2.0 } else { ol - w - 2.0 };
        if sideways && side >= plot.x + 2.0 && side + w <= plot.right() - 2.0 {
            left = side;
            continue;
        }
        let (above, below) = (ot - h - 2.0, ot + oh + 2.0);
        let fits = |y: f32| y >= plot.y + 1.0 && y + h <= plot.bottom() - 1.0;
        top = match (up, fits(above), fits(below)) {
            (true, true, _) | (false, true, false) => above,
            (_, _, true) => below,
            _ => break,
        };
    }
    (left, top)
}

/// Volume by price over the bars on screen.
struct VisibleProfile {
    low: f64,
    step: f64,
    up: Vec<f64>,
    down: Vec<f64>,
    total: Vec<f64>,
    poc: usize,
    /// The rows holding the value area, lowest and highest.
    area: (usize, usize),
}

impl VisibleProfile {
    /// The middle of the point of control's row, or an edge of the value area.
    fn level(&self, key: &str) -> Option<f64> {
        match key {
            "poc" => Some(self.low + self.step * (self.poc as f64 + 0.5)),
            "vah" => Some(self.low + self.step * (self.area.1 + 1) as f64),
            "val" => Some(self.low + self.step * self.area.0 as f64),
            _ => None,
        }
    }
}

/// The server's estimated liquidations by price: dollars a row, rows `step`
/// apart from `low`, all exchanges summed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiqLadder {
    pub low: f64,
    pub step: f64,
    pub long: Vec<f64>,
    pub short: Vec<f64>,
}

/// What the reader changed of how a study or layer draws, per chart: a plot's
/// colour, width and whether it shows, and the numbers a layer takes.
#[derive(Clone, Debug, Default, PartialEq)]
struct Styles(Vec<(String, String, PlotStyle)>);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct PlotStyle {
    color: Option<Color>,
    width: Option<f32>,
    off: bool,
    pattern: Option<Pattern>,
    /// What the reader picked to draw it as, where not its own.
    kind: Option<PlotType>,
    number: Option<f64>,
}

impl Styles {
    /// `owner/plot=colour,width,off,pattern,type` (`plots::PlotType`'s code) or `owner/plot=number`, by `;`. What does
    /// not read is left at its default: a setting from a newer page must not
    /// break an older engine.
    fn parse(raw: &str) -> Self {
        let mut out = Vec::new();
        for record in raw.split(';') {
            let Some((owner, value)) = record.split_once('=') else { continue };
            let Some((owner, plot)) = owner.split_once('/') else { continue };
            let mut parts = value.split(',');
            let first = parts.next().unwrap_or_default();
            let style = match parts.next() {
                Some(width) => PlotStyle { color: Color::parse(first), width: tradoor_core::format::parse_number(width).map(|w| w as f32).filter(|w| (0.5..=8.0).contains(w)), off: parts.next() == Some("1"),
                    pattern: match parts.next() {
                        Some("0") => Some(Pattern::Solid),
                        Some("1") => Some(Pattern::Dashed),
                        Some("2") => Some(Pattern::Dotted),
                        _ => None,
                    },
                    kind: parts.next().and_then(PlotType::from_code),
                    number: None,
                },
                None => PlotStyle { number: tradoor_core::format::parse_number(first).filter(|n| n.is_finite()), ..PlotStyle::default() },
            };
            out.push((owner.to_string(), plot.to_string(), style));
        }
        Self(out)
    }

    fn of(&self, owner: &str, plot: &str) -> PlotStyle {
        self.0.iter().find(|(o, p, _)| o == owner && p == plot).map_or_else(PlotStyle::default, |e| e.2)
    }

    fn color(&self, owner: &str, plot: &str, default: Color) -> Color {
        self.of(owner, plot).color.unwrap_or(default)
    }

    fn number(&self, owner: &str, key: &str, default: f64) -> f64 {
        self.of(owner, key).number.unwrap_or(default)
    }

    /// The ribbon's fast and slow lengths, and the long average's.
    fn lengths(&self) -> (usize, usize, usize) {
        let length = |owner, key, default| self.number(owner, key, default).within(2.0, 1000.0) as usize;
        (length("ribbon", "fast", 12.0), length("ribbon", "slow", 25.0), length("ema200", "length", 200.0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PaneState {
    weight: f64,
    auto: bool,
    margins: (f64, f64),
    manual: Option<(f64, f64)>,
}

impl PaneState {
    fn default_for(group: Group) -> Self {
        match group {
            Group::Price => Self { weight: 3.0, auto: true, margins: (0.2, 0.1), manual: None },
            _ => Self { weight: 1.0, auto: true, margins: (0.08, 0.08), manual: None },
        }
    }
}

/// Each pane's state. A short list rather than a tree map, as a tree weighs
/// several kB of wasm for each type it holds.
#[derive(Clone, Debug, Default)]
struct PaneStates(Vec<(Group, PaneState)>);

impl PaneStates {
    fn get(&self, group: &Group) -> Option<&PaneState> {
        self.0.iter().find(|e| e.0 == *group).map(|e| &e.1)
    }

    fn get_mut(&mut self, group: &Group) -> Option<&mut PaneState> {
        self.0.iter_mut().find(|e| e.0 == *group).map(|e| &mut e.1)
    }

    /// The group's, made with its defaults if it has none.
    fn entry(&mut self, group: Group) -> &mut PaneState {
        let at = self.0.iter().position(|e| e.0 == group).unwrap_or_else(|| {
            self.0.push((group, PaneState::default_for(group)));
            self.0.len() - 1
        });
        &mut self.0[at].1
    }

    fn insert(&mut self, group: Group, state: PaneState) {
        *self.entry(group) = state;
    }

    fn iter_mut(&mut self) -> impl Iterator<Item = (&Group, &mut PaneState)> {
        self.0.iter_mut().map(|e| (&e.0, &mut e.1))
    }

    fn values_mut(&mut self) -> impl Iterator<Item = &mut PaneState> {
        self.0.iter_mut().map(|e| &mut e.1)
    }

    fn values(&self) -> impl Iterator<Item = &PaneState> {
        self.0.iter().map(|e| &e.1)
    }
}

impl std::ops::Index<&Group> for PaneStates {
    type Output = PaneState;
    fn index(&self, group: &Group) -> &PaneState {
        self.get(group).expect("every pane has a state")
    }
}

/// Hidden layer and study ids: a handful.
#[derive(Clone, Debug, Default)]
struct Hidden(Vec<String>);

impl Hidden {
    fn contains(&self, id: &str) -> bool {
        self.0.iter().any(|h| h == id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PaneView {
    group: Group,
    plot: Rect,
    scale: PriceScale,
    /// A script's overlay: laid over the foot of the candle pane rather than stacked under it.
    over: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    None,
    /// Pressed on a plot. It is a click until it moves past the slop, then a pan;
    /// `price_pan` once the pane's price follows the pointer too.
    Press { start: (f32, f32), last_x: f32, last_y: f32, pane: usize, panning: bool, price_pan: bool },
    PriceAxis { pane: usize, last_y: f32 },
    TimeAxis { last_x: f32 },
    /// The line over pane `lower`, held `grab` below (or above) it: it stands under the pointer
    /// as far as the panes either side can give, and comes back with it from past them.
    Separator { lower: Group, grab: f32 },
    /// The footprint table's top edge, held `grab` below or above where it stands.
    Table { grab: f32 },
    Brush { last: (f32, f32) },
    /// Moving a whole drawing, or one of its anchors.
    /// `copy`: a copy of it is what moves, and the drawing itself stays (Ctrl or Cmd held at the press).
    Shape { id: i64, start: (f32, f32), last: (f32, f32), moved: bool, copy: bool },
    /// Ctrl or Cmd dragged over the bare chart: every drawing the box touches is picked.
    Marquee { start: (f32, f32), last: (f32, f32) },
    Anchor { id: i64, index: usize, moved: bool },
    /// Dragging a side or a corner of a note's frame, as it was at `start`.
    Note { id: i64, grip: Grip, start: (f32, f32), was: NoteSize, moved: bool },
    /// Moving a price alert's level.
    Alert { id: i64, moved: bool },
    /// A finger held still: the crosshair follows it and nothing pans, and with
    /// a tool armed, lifting it places the next anchor where it was aimed.
    Held,
    /// Pressed with a tool armed: a drag places its next anchors in one gesture.
    Draw { kind: DrawingKind, start: Anchor, start_px: (f32, f32), moved: bool },
    /// A finger on a chart whose crosshair is pinned: the crosshair moves by the
    /// finger's motion, not to the finger, and a tap is the crosshair's.
    Nudge { start: (f32, f32), last: (f32, f32), moved: bool },
}

/// The pointer over a side or a corner of a note's frame.
fn grip_cursor(grip: Grip) -> Cursor {
    match grip.x * grip.y {
        0 => Cursor::ColResize,
        1 => Cursor::NwseResize,
        _ => Cursor::NeswResize,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Zone {
    Plot(usize),
    PriceAxis(usize),
    TimeAxis,
    Separator(usize),
    Outside,
}

/// A position closed out by the exchange, drawn as a ping beside the candles.
#[derive(Clone, Copy, Debug)]
struct Liquidation {
    usd: f64,
    /// A long was liquidated — someone was sold out of the market.
    long: bool,
    /// Which exchange's mark the row carries, as the text layer numbers them.
    mark: u8,
    /// When it reached us, for the fade.
    at: i64,
}

/// The most profiles a TPO chart opens on — the current one and the ones before
/// it, to be read against one another; fewer when square blocks would not fit.
const TPO_OPENING_SESSIONS: usize = 14;
/// The price pane's room above TPO profiles — clear of the legend, as a footprint
/// keeps — and below them, as a share of its height.
const TPO_MARGINS: (f64, f64) = (0.1, 0.05);
/// Profiles shown before the price pane is laid out to fit them square.
const TPO_FALLBACK_SESSIONS: usize = 8;
/// The fewest profiles a TPO chart opens on: a week of a daily chart.
const TPO_FEWEST_SESSIONS: usize = 6;
/// The fewest columns of room right of the last profile.
const TPO_RIGHT_COLUMNS: f64 = 6.0;
/// A TPO chart zooms out much further than candles: a week of 15-minute
/// brackets is 672 bars, and a profile is read by its shape, not its bars.
const TPO_MIN_SPACING: f64 = 0.05;

#[derive(Clone, Copy, Debug)]
struct Bar {
    time: i64,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
    volume: f64,
    live: bool,
}

pub struct Chart {
    theme: Theme,
    char_width: f32,
    width: f32,
    height: f32,
    dpr: f32,
    timeframe: ChartTimeframe,
    candles: Vec<Candle>,
    /// The daily bars behind them, when the chart's own bars are longer.
    days: Vec<Candle>,
    /// Hourly and daily bars for VWAP levels, which reach further back than the chart's own.
    level_bars: [Vec<Candle>; 2],
    times: Vec<f64>,
    live: Option<LiveBar>,
    /// The closed bars and the forming one after them: what the indicators read,
    /// so their lines run to the last candle drawn and move with it.
    bars: Vec<Candle>,
    /// The forming bar moved since the indicators last read it. They are worked
    /// out again as it is drawn, not once a trade, and within one bar at most
    /// every `SETTLE_MS`.
    live_stale: bool,
    settled_at: i64,
    /// The forming bar the studies were last worked out with, by open time.
    studied_live: Option<i64>,
    /// How many of the last bars each study is worked out over on a tick
    /// within the forming bar; see `TAIL`.
    tails: Vec<usize>,
    liquidations: Vec<Liquidation>,
    /// Added to a time before it is written on the axis: the reader's time zone.
    utc_offset: i64,
    /// Where the market's session opens, ms after UTC midnight: intraday bars
    /// count from it (`ChartTimeframe::align_at`). 0 for markets that never close.
    session_anchor: i64,
    /// An Indian stock's price steps (`on_tick`).
    stock_ticks: bool,
    /// The market's hours, for the bars still to come (see `next_open`).
    calendar: Calendar,
    /// When the bars after the newest open, as far as any has been asked for.
    ahead: RefCell<Vec<f64>>,
    /// How long the session runs from the anchor on a weekday, ms; 0 for a
    /// market that never closes. The countdown counts to the bell, not past it.
    session_len: i64,
    /// `Some(period)` draws TPO profiles, one a period, in place of candles.
    tpo: Option<tpo::Period>,
    tpo_settings: tpo::Settings,
    /// Profiles expanded, merged and split by hand.
    tpo_edits: tpo::Edits,
    tpo_profiles: Option<tpo::Profiles>,
    /// Volume candles side by side: each bar's slot.
    slots: volume_candles::Slots,
    /// Volume by price inside each bar, as the page fetched it, oldest first.
    footprint: Vec<footprint::Bar>,
    /// The finest price a footprint row covers, the same for every bar on screen.
    footprint_grid: f64,
    /// Whether the rows are fitted to the zoom, grouping the grid as it needs;
    /// otherwise each covers the grid as the reader set it.
    footprint_fitted: bool,
    /// A bar replay is under way.
    replay: bool,
    /// A bar's time, and where on the plot the next layout puts it back.
    view_pin: Option<(i64, f64)>,
    /// Pixels a column and columns right of the newest bar the next opening
    /// takes in place of a screenful of bars: a saved or default view.
    view_wanted: Option<(f64, f64)>,
    /// The reader's own default view, which a double-click on the time axis goes to.
    view_default: Option<(f64, f64)>,
    /// Whether those columns stand in for the candles.
    footprint_shown: bool,
    /// How a level reads, and what else a column carries.
    footprint_options: footprint::Options,
    /// How tall a row of the footprint's table stands.
    footprint_table_row: f32,
    /// The highest and lowest price of every bar held, worked out once the bars change.
    extent: Option<(f64, f64)>,
    precision: usize,
    precision_override: Option<usize>,
    /// Prices counted in billions, written `1.75T` and `761.80B`: the market-cap indices.
    billions: bool,
    engine: EngineSeries,
    ribbon: Vec<RibbonRun>,
    study_specs: Vec<StudySpec>,
    styles: Styles,
    /// The visible profile's point of control and value area edges as last drawn,
    /// for the legend: working the rows out twice a frame is a waste.
    profile_levels: std::cell::Cell<Option<[Option<f64>; 3]>>,
    /// Summed open interest from the server, as `(time, [o, h, l, c])` steps.
    open_interest: Vec<(i64, [f64; 4])>,
    /// The liquidation levels study's ladder, from the server.
    liq_levels: LiqLadder,
    studies: Vec<ComputedStudy>,
    /// The reader's formulas, worked out by the page's formula module and drawn as studies are.
    formulas: Vec<ComputedStudy>,
    hidden: Hidden,
    log_scale: bool,
    /// The price axis written in percent from the first bar in view, its scale regular.
    percent_scale: bool,
    /// The price pane upside down.
    invert_scale: bool,
    /// The price scale at the left edge: drawn as usual, then the sides swapped.
    axis_left: bool,
    /// The lower panes' order, top first, as the last weights named them; one not named goes after.
    pane_order: Vec<Group>,
    /// Stoch RSI in a pane of its own rather than in RSI's.
    pct_apart: bool,
    time: TimeScale,
    view_ready: bool,
    /// A span of time asked to fill the plot, framed again as bars arrive — a
    /// market opens on a few bars and fills in behind them — until the reader
    /// moves the view or another is asked for.
    span: Option<(i64, i64)>,
    /// The page draws the mark over a live chart, to move it; a capture paints its own.
    page_mark: bool,
    pane_state: PaneStates,
    panes: Vec<PaneView>,
    axis_width: f32,
    crosshair: Option<(f32, f32)>,
    /// Another chart's crosshair time, in a layout that keeps them in step:
    /// its vertical line and time label, where this chart has no crosshair of its own.
    linked_cross: Option<i64>,
    alerts: Vec<AlertLine>,
    /// The alert a click picked: only it is moved by a drag with a mouse, so a
    /// press that only grazes a line on its way to pan leaves the line be.
    selected_alert: Option<i64>,
    /// Minutes whose flow ran hard, oldest first, as the page sent them.
    flow: Vec<FlowMark>,
    event_marks: Vec<EventMark>,
    /// The reader's own fills on this market, how they are drawn, and their marks as last worked out for the bars held.
    trades: Vec<TradeFill>,
    trade_style: TradeStyle,
    trade_marks: RefCell<Option<TradesOn>>,
    /// Another market's candles are on the way; these are the last one's.
    loading: bool,
    drag: Drag,
    drawings: Vec<DrawingShape>,
    selected: Option<i64>,
    /// What the press under way took hold of without its being picked: a drawing, and which of its
    /// handles. A drag moves it (and picks it); a click only picks it.
    grab: Option<(i64, Option<usize>)>,
    tool: Option<DrawingKind>,
    /// The style a new drawing of the armed tool gets, so its draft looks the part.
    tool_style: DrawingStyle,
    /// Shift held: lines being drawn or reshaped stay level.
    shift: bool,
    /// Where drawing anchors are pulled: nowhere, a bar's price when near it, or always.
    magnet: Magnet,
    /// Ctrl held: a weak magnet for as long as it is, when the magnet is off.
    ctrl: bool,
    /// The drawings picked besides `selected`: moved, copied and deleted with it.
    also: Vec<i64>,
    /// The drawings a copy is being dragged out of, as they stand, painted under it. Kept until the page
    /// sends its list with the copies in it, so that neither blinks.
    originals: Vec<DrawingShape>,
    /// The press under way is a finger's, not a mouse's.
    touch_input: bool,
    /// A tap showed the crosshair on a touch screen: it stays until the next tap.
    pinned: bool,
    placed: Vec<Anchor>,
    /// Where on the screen each of a brush stroke's `placed` points was taken, for thinning it when done.
    brush_px: Vec<(f32, f32)>,
    draft: Option<DrawingShape>,
    /// The pane the drawing being placed is in: its first anchor's.
    draw_pane: usize,
    events: Vec<Event>,
    history_asked: Option<i64>,
    message: Option<String>,
    dirty: bool,
    last_second: i64,
    /// When the liquidation feed was last drawn, for a hit that has settled or gone since.
    feed_at: i64,
    feed_dirty: bool,
    cursor: Cursor,
    frame: Frame,
    /// The liquidation feed, on a layer of its own over the chart: a hit sliding
    /// in or fading redraws a few rows, not every candle and study under them.
    feed: Frame,
}

impl Chart {
    pub fn new(timeframe: ChartTimeframe) -> Self {
        Self {
            theme: Theme::default(),
            char_width: 6.6,
            width: 0.0,
            height: 0.0,
            dpr: 1.0,
            timeframe,
            candles: Vec::new(),
            times: Vec::new(),
            live: None,
            bars: Vec::new(),
            live_stale: false,
            settled_at: 0,
            studied_live: None,
            tails: Vec::new(),
            liquidations: Vec::new(),
            utc_offset: 0,
            session_anchor: 0,
            stock_ticks: false,
            calendar: Calendar::default(),
            ahead: RefCell::default(),
            session_len: 0,
            tpo: None,
            tpo_settings: tpo::Settings::default(),
            tpo_edits: tpo::Edits::default(),
            tpo_profiles: None,
            slots: volume_candles::Slots::default(),
            footprint: Vec::new(),
            footprint_grid: 0.0,
            footprint_fitted: true,
            replay: false,
            view_pin: None,
            view_wanted: None,
            view_default: None,
            footprint_shown: false,
            footprint_options: footprint::Options::default(),
            footprint_table_row: footprint::TABLE_ROW,
            extent: None,
            precision: 2,
            precision_override: None,
            billions: false,
            engine: engine_series_with(&[], Styles::default().lengths()),
            ribbon: Vec::new(),
            study_specs: Vec::new(),
            styles: Styles::default(),
            profile_levels: std::cell::Cell::new(None),
            days: Vec::new(),
            level_bars: [Vec::new(), Vec::new()],
            open_interest: Vec::new(),
            liq_levels: LiqLadder::default(),
            studies: Vec::new(),
            formulas: Vec::new(),
            hidden: Hidden::default(),
            log_scale: false,
            percent_scale: false,
            invert_scale: false,
            axis_left: false,
            pane_order: Vec::new(),
            pct_apart: false,
            time: TimeScale::new(),
            view_ready: false,
            span: None,
            page_mark: false,
            pane_state: PaneStates::default(),
            panes: Vec::new(),
            axis_width: MIN_AXIS_WIDTH,
            crosshair: None,
            linked_cross: None,
            alerts: Vec::new(),
            flow: Vec::new(),
            event_marks: Vec::new(),
            trades: Vec::new(),
            trade_style: TradeStyle::default(),
            trade_marks: RefCell::new(None),
            loading: false,
            drag: Drag::None,
            drawings: Vec::new(),
            tool_style: DrawingStyle::default(),
            shift: false,
            magnet: Magnet::Off,
            ctrl: false,
            also: Vec::new(),
            originals: Vec::new(),
            touch_input: false,
            pinned: false,
            selected: None,
            grab: None,
            selected_alert: None,
            tool: None,
            placed: Vec::new(),
            brush_px: Vec::new(),
            draw_pane: 0,
            draft: None,
            events: Vec::new(),
            history_asked: None,
            message: None,
            dirty: true,
            last_second: 0,
            feed_at: 0,
            feed_dirty: false,
            cursor: Cursor::Crosshair,
            frame: Frame::default(),
            feed: Frame::default(),
        }
    }

    /// Mark the chart for one more paint, when something it does not own changed.
    pub fn touch(&mut self) {
        self.dirty = true;
    }

    // ------------------------------------------------------------------ inputs

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    pub fn set_theme_value(&mut self, key: &str, value: &str) -> bool {
        let ok = self.theme.set(key, value);
        self.dirty |= ok;
        ok
    }

    /// Whether the page draws the mark over this chart (`Legend::mark`) rather than the frame.
    pub fn set_page_mark(&mut self, on: bool) {
        if on != self.page_mark {
            self.page_mark = on;
            self.touch();
        }
    }

    /// The width of one figure of the axis font, measured by the backend: what every label box is
    /// sized by, a character each in monospace, else by its glyphs ([`glyphs`]).
    pub fn set_char_width(&mut self, width: f32) {
        if width > 1.0 {
            self.char_width = width;
            self.touch();
        }
    }

    pub fn resize(&mut self, width: f32, height: f32, dpr: f32) {
        self.width = width.max(0.0);
        self.height = height.max(0.0);
        self.dpr = dpr.max(0.5);
        // The feed's layer is sized as it is drawn: a new size draws it again too.
        self.feed_dirty = true;
        self.touch();
    }

    /// Waiting on another market's candles: what is drawn is the market just
    /// left, dimmed, rather than an empty chart — the wait is the same, but the
    /// eye keeps its place.
    pub fn set_loading(&mut self, loading: bool) {
        if self.loading != loading {
            self.loading = loading;
            self.touch();
        }
    }

    /// Shown in place of the chart while there are no bars.
    pub fn set_message(&mut self, message: Option<String>) {
        self.message = message;
        self.touch();
    }

    pub fn timeframe(&self) -> ChartTimeframe {
        self.timeframe
    }

    pub fn set_timeframe(&mut self, timeframe: ChartTimeframe) {
        if timeframe != self.timeframe {
            self.timeframe = timeframe;
            self.view_ready = false;
            self.live = None;
            self.sync_bars();
            self.ahead.get_mut().clear();
            self.live_stale = true;
            self.placed.clear();
            self.draft = None;
            // The old bars' footprint would stand between the new candles until
            // the page's fetch for these lands.
            self.footprint.clear();
            self.touch();
        }
    }

    /// Replace the closed bars. Older bars prepended keep the view where it is:
    /// the right offset is measured from the newest bar, which has not moved.
    pub fn set_candles(&mut self, candles: Vec<Candle>) {
        let old_first = self.candles.first().map(|c| c.open_time);
        self.candles = candles;
        self.extent = None;
        self.times = self.candles.iter().map(|c| c.open_time as f64).collect();
        self.ahead.get_mut().clear();
        self.calendar.weekdays = self.shut_at_weekends();
        if let (Some(live), Some(last)) = (self.live, self.candles.last()) {
            if live.open_time <= last.open_time {
                self.live = None;
            }
        }
        if self.candles.first().map(|c| c.open_time) != old_first {
            self.history_asked = None;
        }
        self.precision = price_precision(self.candles.iter().rev().take(2000).flat_map(|c| [c.open, c.high, c.low, c.close]));
        self.bars.clone_from(&self.candles);
        self.sync_bars();
        self.refresh_engine();
        self.studies = self.compute_studies(&self.study_specs);
        self.studied_live = self.live.map(|l| l.open_time);
        self.live_stale = false;
        if self.candles.is_empty() {
            self.view_ready = false;
            // Another market on its way: the last one's footprint is not its.
            self.footprint.clear();
        }
        if let Some((from, to)) = self.span {
            self.frame_span(from, to);
        }
        self.touch();
    }

    fn refresh_engine(&mut self) {
        self.engine = engine_series_with(&self.bars, self.styles.lengths());
        self.ribbon = ribbon_runs(&self.engine.ema12, &self.engine.ema25);
    }

    /// How the reader has the studies and layers drawn; see `Styles::parse`.
    pub fn set_styles(&mut self, raw: &str) {
        let styles = Styles::parse(raw);
        if styles == self.styles {
            return;
        }
        let lengths = styles.lengths() != self.styles.lengths();
        self.styles = styles;
        if lengths {
            self.refresh_engine();
        }
        self.feed_dirty = true;
        self.touch();
    }

    /// The daily bars the chart's own were folded from, for the levels that open
    /// inside a longer bar. Empty where the chart's bars are a day or shorter.
    pub fn set_days(&mut self, days: Vec<Candle>) {
        if self.days == days {
            return;
        }
        self.days = days;
        self.refresh_studies(StudyKind::KeyLevels);
        self.touch();
    }

    /// VWAP levels' hourly bars, or with `daily` their daily ones.
    pub fn set_level_bars(&mut self, daily: bool, bars: Vec<Candle>) {
        let held = &mut self.level_bars[usize::from(daily)];
        if *held != bars {
            *held = bars;
            self.refresh_studies(StudyKind::VwapLevels);
            self.touch();
        }
    }

    pub fn candles(&self) -> &[Candle] {
        &self.candles
    }

    /// The forming bar, drawn after the closed ones. The indicators read it too,
    /// as the bar it is so far: their last values move with it until it closes.
    pub fn set_live(&mut self, live: Option<LiveBar>) {
        let live = live.filter(|l| self.candles.last().is_none_or(|c| l.open_time > c.open_time));
        if live != self.live {
            // A trade at a price the bar has already seen moves its volume alone:
            // with no volume drawn and no study to read it, nothing on screen
            // changes and nothing is redrawn.
            let unseen = live.zip(self.live).is_some_and(|(a, b)| a.open_time == b.open_time && (a.open, a.high, a.low, a.close) == (b.open, b.high, b.low, b.close))
                && self.hidden.contains("volume")
                && self.styles.number("price", "volBody", 0.0) != 1.0
                && self.tpo().is_none()
                && !self.footprint_shown
                && self.studies.iter().all(|s| self.hidden.contains(&s.id));
            self.live = live;
            self.sync_bars();
            if unseen {
                return;
            }
            self.live_stale = true;
            self.touch();
        }
    }

    /// The forming bar as a candle after the closed ones, or none.
    fn sync_bars(&mut self) {
        self.bars.truncate(self.candles.len());
        let newest = self.times.last().copied();
        self.times.truncate(self.candles.len());
        if let Some(l) = self.live {
            self.times.push(l.open_time as f64);
            self.bars.push(Candle { open_time: l.open_time, open: l.open, high: l.high, low: l.low, close: l.close, volume: l.volume, quote_volume: None, taker_buy: None });
        }
        if self.times.last().copied() != newest {
            self.ahead.get_mut().clear();
        }
    }

    /// The indicators worked out again with the forming bar as it now stands.
    /// A bar just opened has them all worked out whole. A tick within it moves
    /// the last figures alone: the closed bars stand, and working months of
    /// minutes out again on every trade was more than a frame has. So each is
    /// worked out over the last bars only, as few as agree with the whole.
    fn settle_live(&mut self, now: i64) {
        let same_bar = self.live.is_some() && self.live.map(|l| l.open_time) == self.studied_live;
        if !self.live_stale || same_bar && now - self.settled_at < SETTLE_MS {
            return;
        }
        self.live_stale = false;
        self.settled_at = now;
        self.studied_live = self.live.map(|l| l.open_time);
        let n = self.bars.len();
        // From bar 0 is the whole.
        let from = |tail: usize| if tail * 2 < n { n - tail } else { 0 };
        // The ribbon and the long average are worked out whole: three averages
        // over the bars held are cheap, and nothing while neither is drawn.
        if !(same_bar && self.hidden.contains("ribbon") && self.hidden.contains("ema200")) {
            self.refresh_engine();
        }
        self.tails.resize(self.studies.len(), TAIL);
        let inputs = StudyInputs { open_interest: &self.open_interest, live: self.live.map(|l| (l.open_time, l.close)), days: &self.days, hourly: &self.level_bars[0], daily: &self.level_bars[1] };
        for ((spec, study), kept) in self.study_specs.iter().zip(self.studies.iter_mut()).zip(self.tails.iter_mut()) {
            let oi = spec.kind == StudyKind::OpenInterest;
            // Sessions, levels and swings stand as the bar opened.
            let drawn = !(study.boxes.is_empty() && study.segments.is_empty() && study.markers.is_empty());
            if self.hidden.contains(&study.id) || !reads_bars(spec.kind) || same_bar && (drawn || oi && open_interest_live(spec, study, &self.candles, &inputs)) {
                continue;
            }
            // CVD is a sum from its anchor, which the last bars alone never agree on, and its
            // candles are no line to splice: one pass over the bars is all it costs.
            let mut tail = if same_bar && !oi && spec.kind != StudyKind::Cvd { *kept } else { n };
            loop {
                let at = from(tail);
                let part = compute_study_with(spec, if at == 0 { study_bars(spec.kind, &self.candles, &self.bars) } else { &self.bars[at..] }, &inputs);
                if at == 0 {
                    *study = part;
                } else if !(part.lines.len() == study.lines.len() && study.lines.iter_mut().zip(&part.lines).all(|(w, p)| splice(&mut w.values, &p.values, at))) {
                    tail *= 2;
                    continue;
                }
                break;
            }
            if same_bar && !oi {
                *kept = tail;
            }
        }
    }

    /// The liquidation levels study's ladder.
    pub fn set_liq_levels(&mut self, ladder: LiqLadder) {
        self.liq_levels = ladder;
        self.touch();
    }

    /// Summed open interest, `(time, [open, high, low, close])` steps oldest first.
    pub fn set_open_interest(&mut self, steps: Vec<(i64, [f64; 4])>) {
        self.open_interest = steps;
        self.refresh_studies(StudyKind::OpenInterest);
        self.touch();
    }

    /// Recompute the shown studies of one kind, after what they read changed.
    fn refresh_studies(&mut self, kind: StudyKind) {
        if !self.study_specs.iter().any(|s| s.kind == kind) {
            return;
        }
        let inputs = StudyInputs { open_interest: &self.open_interest, live: self.live.map(|l| (l.open_time, l.close)), days: &self.days, hourly: &self.level_bars[0], daily: &self.level_bars[1] };
        for (spec, study) in self.study_specs.iter().zip(self.studies.iter_mut()) {
            if spec.kind == kind && !self.hidden.contains(&study.id) {
                *study = compute_study_with(spec, study_bars(kind, &self.candles, &self.bars), &inputs);
            }
        }
    }

    fn study_inputs(&self) -> StudyInputs<'_> {
        StudyInputs { open_interest: &self.open_interest, live: self.live.map(|l| (l.open_time, l.close)), days: &self.days, hourly: &self.level_bars[0], daily: &self.level_bars[1] }
    }

    /// Every study worked out but the hidden ones, which wait until shown.
    fn compute_studies(&self, specs: &[StudySpec]) -> Vec<ComputedStudy> {
        let inputs = self.study_inputs();
        specs.iter().map(|s| if self.hidden.contains(&s.id()) { idle_study(s) } else { compute_study_with(s, study_bars(s.kind, &self.candles, &self.bars), &inputs) }).collect()
    }

    /// One liquidation, to ping beside the candles until it fades.
    /// A hit for the feed: what it cost, which side was closed out, and which
    /// exchange it happened on. Where and when it traded do not place it — the
    /// feed stacks hits in the order they arrive.
    pub fn push_liquidation(&mut self, usd: f64, long: bool, mark: u8, at: i64) {
        if !(usd.is_finite() && usd > 0.0) {
            return;
        }
        self.liquidations.retain(|l| at - l.at < LIQUIDATION_TTL);
        if self.liquidations.len() >= MAX_LIQUIDATIONS {
            self.liquidations.remove(0);
        }
        self.liquidations.push(Liquidation { usd, long, mark, at });
        self.feed_dirty = true;
    }

    pub fn clear_liquidations(&mut self) {
        self.liquidations.clear();
        self.feed_dirty = true;
    }

    /// A script's lines, fills, marks, shapes and table, as the formula module gave them
    /// (crates/frost-script-wasm): a part a line, tab-separated, whole numbers only, and the
    /// values each part has after it, in the same order. With `live`, worked out
    /// over the forming bar too, one value more a series. Values for other bars
    /// than these — the window moved since — are let go.
    pub fn set_formula(&mut self, id: &str, label: &str, meta: &str, values: &[f64], live: bool) {
        use tradoor_core::studies::{ArtBox, ArtCell, ArtLabel, ArtLine, ArtNote, ArtRibbon, FormulaArt, StudyLine, StudyMarker, FORMULA_FILLS, FORMULA_LINES, FORMULA_MARKS, FORMULA_PANES};
        let n = self.candles.len() + usize::from(live);
        let place = self.formulas.iter().position(|s| s.id == id).unwrap_or(self.formulas.len());
        let mut study = ComputedStudy {
            id: id.to_string(),
            kind: StudyKind::Formula,
            label: label.to_string(),
            group: Group::Price,
            params: Vec::new(),
            lines: Vec::new(),
            fills: Vec::new(),
            boxes: Vec::new(),
            segments: Vec::new(),
            markers: Vec::new(),
            stats: Vec::new(),
            candles: Vec::new(),
            art: None,
        };
        let mut art = FormulaArt::default();
        let mut at = 0usize;
        let mut take = |count: usize| -> Option<&[f64]> {
            let part = values.get(at..at + count);
            at += count;
            part
        };
        let int = |s: &str| s.parse::<u32>().unwrap_or(0);
        let small = |s: &str| s.parse::<u8>().unwrap_or(0);
        let colours = |xs: &[f64]| -> Vec<u32> { xs.iter().map(|v| if *v >= 0.0 && *v <= 4_294_967_295.0 { *v as u32 } else { 0 }).collect() };
        let text = |s: &str| s.replace('\u{1f}', "\n");
        let mut marks = 0;
        for row in meta.lines() {
            let f: Vec<&str> = row.split('\t').collect();
            match f.as_slice() {
                ["pane", own] => study.group = if *own == "1" { self.own_pane(id, place) } else { Group::Price },
                ["plot", kind, color, width, style, offset, per_bar, title] => {
                    let Some(series) = take(n) else { return };
                    let series = series.to_vec();
                    let bar_rgba = if *per_bar == "1" {
                        let Some(c) = take(n) else { return };
                        Some(colours(c))
                    } else {
                        None
                    };
                    // Moved by its offset: to the right runs on into the space ahead of the newest bar.
                    let shift = offset.trim_start_matches('-').parse::<usize>().unwrap_or(0).min(500);
                    let ahead = !offset.starts_with('-');
                    let moved = |xs: Vec<Option<f64>>| -> Vec<Option<f64>> {
                        if shift == 0 {
                            xs
                        } else if ahead {
                            std::iter::repeat_n(None, shift).chain(xs).collect()
                        } else {
                            xs.into_iter().skip(shift).chain(std::iter::repeat_n(None, shift)).collect()
                        }
                    };
                    let moved_colours = |xs: Vec<u32>| -> Vec<u32> {
                        if shift == 0 {
                            xs
                        } else if ahead {
                            std::iter::repeat_n(0, shift).chain(xs).collect()
                        } else {
                            xs.into_iter().skip(shift).chain(std::iter::repeat_n(0, shift)).collect()
                        }
                    };
                    let key = FORMULA_LINES[study.lines.len() % FORMULA_LINES.len()];
                    let style = small(style);
                    let line = StudyLine {
                        key,
                        label: (*title).to_string(),
                        kind: if *kind == "histogram" { LineType::Histogram } else { LineType::Line },
                        values: moved(series.iter().map(|v| (!v.is_nan()).then_some(*v)).collect()),
                        style: if style == 3 { LineStyle::Step } else { LineStyle::Solid },
                        pattern: match style {
                            1 => Pattern::Dashed,
                            2 => Pattern::Dotted,
                            _ => Pattern::Solid,
                        },
                        color: None,
                        // Tenths: a whole number, as no float is read in the engine.
                        width: int(width) as f32 / 10.0,
                        badge: *kind == "line" && style != 4,
                        rgba: color.parse::<u32>().ok(),
                        bar_rgba: bar_rgba.map(moved_colours),
                        dots: style == 4,
                        area: style == 5,
                        level: *kind == "level",
                    };
                    study.lines.push(line);
                }
                ["candles", ohlc, colored, wicks, borders, title] => {
                    let mut columns = [&[][..]; 4];
                    for c in &mut columns {
                        let Some(xs) = take(n) else { return };
                        *c = xs;
                    }
                    study.candles = (0..n).map(|i| Some([columns[0][i], columns[1][i], columns[2][i], columns[3][i]]).filter(|b| b.iter().all(|v| v.is_finite()))).collect();
                    for (given, into) in [(colored, &mut art.candle_colors), (wicks, &mut art.wick_colors), (borders, &mut art.border_colors)] {
                        if *given == "1" {
                            let Some(c) = take(n) else { return };
                            *into = colours(c);
                        }
                    }
                    art.ohlc = *ohlc == "1";
                    // Its close as a line not drawn: the legend's value and the badge on the scale.
                    study.lines.push(StudyLine {
                        key: FORMULA_LINES[study.lines.len() % FORMULA_LINES.len()],
                        label: (*title).to_string(),
                        kind: LineType::Line,
                        values: columns[3].iter().map(|v| v.is_finite().then_some(*v)).collect(),
                        style: LineStyle::None,
                        pattern: Pattern::Solid,
                        color: None,
                        width: 1.0,
                        badge: true,
                        rgba: None,
                        bar_rgba: None,
                        dots: false,
                        area: false,
                        level: false,
                    });
                }
                ["fill", upper, lower, color, rest @ ..] => {
                    // Coloured bar by bar: a colour a bar follows, taken whether or not its lines are known.
                    let bar_rgba = if rest.first() == Some(&"1") {
                        let Some(c) = take(n) else { return };
                        Some(colours(c))
                    } else {
                        None
                    };
                    let (Ok(a), Ok(b)) = (upper.parse::<usize>(), lower.parse::<usize>()) else { continue };
                    let (Some(a), Some(b)) = (FORMULA_LINES.get(a), FORMULA_LINES.get(b)) else { continue };
                    let key = FORMULA_FILLS[study.fills.len() % FORMULA_FILLS.len()];
                    study.fills.push(StudyFill { upper: a, lower: b, key, color: "", crossed_key: key, crossed_color: "", rgba: int(color), bar_rgba });
                }
                ["mark", above, color, text] => {
                    let Some(hits) = take(n) else { return };
                    // Its style by its place among the script's marks, not by how often those before it hit.
                    let plot = FORMULA_MARKS[marks.min(FORMULA_MARKS.len() - 1)];
                    marks += 1;
                    let tone = Tone::Rgba(int(color));
                    for (i, hit) in hits.iter().enumerate() {
                        // The forming bar's too, past the closed ones, now that formulas run over it.
                        let Some(time) = self.bar(i).map(|b| b.time) else { continue };
                        if *hit != 0.0 {
                            study.markers.push(StudyMarker { time, above: *above == "1", text: (*text).to_string(), tone, plot, hollow: false, price: None });
                        }
                    }
                }
                ["bg"] => {
                    let Some(c) = take(n) else { return };
                    art.backgrounds.push(colours(c));
                }
                ["bars"] => {
                    let Some(c) = take(n) else { return };
                    art.bar_colors = colours(c);
                }
                ["rows", names] => {
                    for name in names.split('\u{1f}') {
                        let Some(c) = take(n) else { return };
                        art.rows.push((name.to_string(), colours(c)));
                    }
                }
                ["volumes"] => {
                    let Some(c) = take(n) else { return };
                    art.volume_colors = colours(c);
                }
                ["line", color, width, style, extend] => {
                    let Some(&[x1, y1, x2, y2]) = take(4) else { return };
                    art.lines.push(ArtLine { x1, y1, x2, y2, color: int(color), width: int(width) as f32 / 10.0, style: small(style), extend: small(extend) });
                }
                ["label", color, text_color, place, size, plain, words] => {
                    let Some(&[x, y]) = take(2) else { return };
                    art.labels.push(ArtLabel { x, y, text: text(words), color: int(color), text_color: int(text_color), place: small(place), size: small(size), plain: *plain == "1" });
                }
                ["box", fill, border, width] => {
                    let Some(&[x1, y1, x2, y2]) = take(4) else { return };
                    art.boxes.push(ArtBox { x1, y1, x2, y2, fill: int(fill), border: int(border), width: int(width) as f32 / 10.0 });
                }
                ["ribbon", fill, ink, words, rest @ ..] => {
                    let Some(&[from, to]) = take(2) else { return };
                    art.ribbon.push(ArtRibbon { from, to, row: rest.first().and_then(|r| r.split_once('/')).map(|(k, of)| (small(k), small(of).max(1))), fill: int(fill), text_color: int(ink), texts: words.split('\u{1f}').map(str::to_string).collect() });
                }
                ["note", above, color, words] => {
                    let Some(&[from, to, y]) = take(3) else { return };
                    art.notes.push(ArtNote { from, to, y, above: *above == "1", color: int(color), texts: words.split('\u{1f}').map(str::to_string).collect() });
                }
                ["table", down, across] => art.table = Some((small(down), small(across))),
                ["overlay", height, gap] => art.overlay = Some((int(height).min(80) as f32 / 100.0, int(gap).min(50) as f32 / 100.0)),
                ["band"] => art.band = true,
                ["clip"] => art.clip = true,
                ["cell", col, row, color, background, words] => art.cells.push(ArtCell { col: small(col), row: small(row), text: text(words), color: int(color), background: int(background) }),
                ["error", line, _, message] => study.stats.push(("Error", if *line == "0" { (*message).to_string() } else { format!("line {line}: {message}") })),
                _ => {}
            }
        }
        if art != FormulaArt::default() {
            study.art = Some(Box::new(art));
        }
        if place < self.formulas.len() {
            self.formulas[place] = study;
        } else if self.formulas.len() < FORMULA_PANES.len() {
            self.formulas.push(study);
        }
        self.touch();
    }

    /// The pane of its own a formula at `place` stands in: the one it has, else its place's, or the first no other has.
    /// Those before it may have gone since the others took theirs.
    fn own_pane(&self, id: &str, place: usize) -> Group {
        let most = tradoor_core::studies::FORMULA_PANES.len();
        let taken = |g: Group| self.formulas.iter().any(|s| s.id != id && s.group == g);
        let had = self.formulas.iter().find(|s| s.id == id).map(|s| s.group).filter(|g| matches!(g, Group::Formula(_)) && !taken(*g));
        had.or_else(|| std::iter::once(place % most).chain(0..most).map(|k| Group::Formula(k as u8)).find(|g| !taken(*g))).unwrap_or(Group::Formula((place % most) as u8))
    }

    /// The formulas still on the chart, by id: the rest are let go.
    pub fn keep_formulas(&mut self, ids: &str) {
        let before = self.formulas.len();
        self.formulas.retain(|s| ids.split(',').any(|id| id == s.id));
        if self.formulas.len() != before {
            self.touch();
        }
    }

    /// `ema:50,rsi:14`.
    pub fn set_studies(&mut self, raw: &str) {
        let specs = parse_studies(raw, 12);
        if specs != self.study_specs {
            self.studies = self.compute_studies(&specs);
            self.study_specs = specs;
            self.tails.clear();
            self.studied_live = self.live.map(|l| l.open_time);
            self.touch();
        }
    }

    /// Hidden layer ids: `ribbon`, `ema200`, `volume`, or a study id.
    pub fn set_hidden(&mut self, raw: &str) {
        let was = std::mem::replace(&mut self.hidden, Hidden(raw.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect()));
        // A study shown again is worked out now; one hidden lets its figures go.
        let inputs = StudyInputs { open_interest: &self.open_interest, live: self.live.map(|l| (l.open_time, l.close)), days: &self.days, hourly: &self.level_bars[0], daily: &self.level_bars[1] };
        for (spec, study) in self.study_specs.iter().zip(self.studies.iter_mut()) {
            match (was.contains(&study.id), self.hidden.contains(&study.id)) {
                (true, false) => *study = compute_study_with(spec, study_bars(spec.kind, &self.candles, &self.bars), &inputs),
                (false, true) => *study = idle_study(spec),
                _ => {}
            }
        }
        self.touch();
    }

    /// The reader's time zone, as minutes east of UTC. Only intraday times move:
    /// a daily bar is the exchange's UTC day, and naming it by a local date would
    /// put it on the wrong day for half the world.
    pub fn set_utc_offset(&mut self, minutes: i32) {
        let offset = i64::from(minutes.clamp(-14 * 60, 14 * 60)) * 60_000;
        if offset != self.utc_offset {
            self.utc_offset = offset;
            self.touch();
        }
    }

    /// Where the market's session opens, ms after UTC midnight, for the
    /// countdown and the empty slots past the last bar to agree with the bars.
    pub fn set_session_anchor(&mut self, anchor: i64) {
        if anchor != self.session_anchor {
            self.session_anchor = anchor;
            self.calendar.anchor = anchor;
            self.ahead.get_mut().clear();
            self.touch();
        }
    }

    /// How long the market's session runs from its anchor on a weekday (NSE:
    /// 6h15m); 0, the default, for a market that never closes.
    pub fn set_session_len(&mut self, len: i64) {
        let len = len.clamp(0, DAY);
        if len != self.session_len {
            self.session_len = len;
            self.calendar.len = len;
            self.ahead.get_mut().clear();
            self.touch();
        }
    }

    /// When the forming bar stops taking trades, for the countdown: its period's
    /// end, or for a market with a session, the bell that ends its last trading
    /// day inside that period — a stock's daily bar closes at 15:30, not at
    /// midnight. None while such a market is shut: nothing is counting down.
    fn countdown_end(&self, now: i64) -> Option<i64> {
        let end = self.timeframe.end_at(self.timeframe.align_at(now, self.session_anchor), self.session_anchor);
        self.calendar.stops(now, end)
    }

    /// `t` as the axis writes it.
    fn shown_time(&self, t: i64) -> i64 {
        if self.timeframe.source().interval.ms().is_some_and(|ms| ms < DAY) { t + self.utc_offset } else { t }
    }

    /// Draws each `raw` session — `1d`, `1w`, `1M` — as a TPO profile of the
    /// chart's own bars in place of candles; empty draws candles again. The
    /// choice is kept across timeframes, but only takes effect while the session
    /// is longer than the bars: a 1D chart has no brackets to stack into a day.
    pub fn set_tpo(&mut self, raw: &str) {
        let period = tpo::Period::parse(raw);
        if period != self.tpo {
            self.tpo = period;
            self.tpo_profiles = None;
            // Profiles and candles are read at different distances: open each afresh.
            self.view_ready = false;
            self.touch();
        }
    }

    /// The period profiles are drawn by now, if any.
    pub fn tpo(&self) -> Option<tpo::Period> {
        self.tpo.filter(|p| p.fits(self.timeframe))
    }

    /// TPO options as `key=value;key=value`, over the defaults.
    pub fn set_tpo_settings(&mut self, raw: &str) {
        let settings = tpo::Settings::parse(raw);
        if settings != self.tpo_settings {
            self.tpo_settings = settings;
            self.touch();
        }
    }

    /// Profiles expanded, merged and split by hand, as `e=t,t;m=t;s=t`.
    pub fn set_tpo_edits(&mut self, raw: &str) {
        let edits = tpo::Edits::parse(raw);
        if edits != self.tpo_edits {
            self.tpo_edits = edits;
            self.touch();
        }
    }

    /// The active price alerts of this market.
    pub fn set_alerts(&mut self, alerts: Vec<AlertLine>) {
        // A line being dragged keeps the price under the pointer until it is let go.
        if let Drag::Alert { id, .. } = self.drag {
            if let Some(held) = self.alerts.iter().find(|a| a.id == id).copied() {
                self.alerts = alerts.into_iter().map(|a| if a.id == id { held } else { a }).collect();
                self.touch();
                return;
            }
        }
        if self.selected_alert.is_some_and(|id| !alerts.iter().any(|a| a.id == id)) {
            self.selected_alert = None;
        }
        if self.alerts != alerts {
            self.alerts = alerts;
            self.touch();
        }
    }

    /// Pick an alert, or none: a drawing picked is let go, as only one thing is picked at a time.
    fn pick_alert(&mut self, id: Option<i64>) {
        if id.is_some() {
            self.select(None);
        }
        if self.selected_alert != id {
            self.selected_alert = id;
            self.touch();
        }
    }

    /// Volume by price inside each bar: what the page fetched of what the
    /// server recorded, its minutes folded into the bars on screen.
    pub fn set_footprint(&mut self, bars: Vec<footprint::Bar>, grid: f64, fitted: bool) {
        if self.footprint != bars || self.footprint_grid != grid || self.footprint_fitted != fitted {
            self.footprint = bars;
            self.footprint_grid = grid;
            self.footprint_fitted = fitted;
            self.touch();
        }
    }

    /// Whether footprint columns stand in for the candles now.
    fn footprint_drawn(&self) -> bool {
        self.tpo().is_none() && self.footprint_shown && !self.footprint.is_empty()
    }

    /// How tall the footprint's table stands on a plot `plot_h` tall: nothing with it off.
    fn footprint_table(&self, plot_h: f32) -> f32 {
        if self.footprint_options.stats { footprint::table_height(self.footprint_table_row, plot_h) } else { 0.0 }
    }

    /// Where the footprint's table starts, when one is drawn.
    fn table_top(&self) -> Option<f32> {
        let pane = self.panes.first()?;
        (self.footprint_drawn() && self.footprint_options.stats).then(|| pane.plot.bottom() - self.footprint_table(pane.plot.h))
    }

    /// Whether `y` is on the top edge of the footprint's table, which drags.
    fn on_table_edge(&self, y: f32) -> bool {
        let grab = if self.touch_input { TABLE_EDGE_TOUCH } else { SEPARATOR_GRAB };
        self.table_top().is_some_and(|top| (y - top).abs() <= grab)
    }

    /// The price one footprint row covers on this pane as it is zoomed: read at
    /// the middle of the plot, so every bar and the pointer agree on it.
    fn footprint_step(&self, pane: &PaneView) -> f64 {
        let y = |p: f64| pane.scale.y(p) as f32;
        let middle = pane.scale.price(f64::from(pane.plot.y + pane.plot.h / 2.0));
        footprint::row_step(&y, middle, self.footprint_grid, self.footprint_fitted)
    }

    /// Whether those columns are drawn at all: a chart style, as TPO is. Turned
    /// on, the bars widen to where a cell can carry its number, the newest held
    /// where it is: a footprint zoomed out is stripes nobody can read.
    pub fn set_footprint_shown(&mut self, shown: bool) {
        if self.footprint_shown != shown {
            self.footprint_shown = shown;
            if shown && self.view_ready && self.time.width > 0.0 && self.time.bar_spacing < footprint::READABLE_SPACING {
                self.time.zoom_at(self.time.width, footprint::READABLE_SPACING / self.time.bar_spacing);
            }
            self.touch();
        }
    }

    /// How a level reads — `split`, `delta`, `total`, `cluster`, `ladder` —
    /// and what else a column carries, as `mode;va;stats;profile;tableRow`.
    pub fn set_footprint_options(&mut self, raw: &str) {
        let mut parts = raw.split(';');
        let on = |part: Option<&str>| part != Some("0");
        let options = footprint::Options {
            mode: footprint::Mode::parse(parts.next().unwrap_or_default()),
            value_area: on(parts.next()),
            stats: on(parts.next()),
            profile: on(parts.next()),
        };
        let row = parts.next().and_then(tradoor_core::format::parse_number).map_or(footprint::TABLE_ROW, |v| footprint::table_row(v as f32));
        if self.footprint_options != options || self.footprint_table_row != row {
            self.footprint_options = options;
            self.footprint_table_row = row;
            self.touch();
        }
    }

    /// The minutes whose flow ran hard, to mark on the candles. Oldest first.
    pub fn set_events(&mut self, marks: Vec<EventMark>) {
        if self.event_marks != marks {
            self.event_marks = marks;
            self.touch();
        }
    }

    /// The reader's own buys and sells on this market (Chart settings → Trades): none draws none.
    pub fn set_trades(&mut self, fills: Vec<TradeFill>, style: TradeStyle) {
        if self.trades != fills || self.trade_style != style {
            self.trades = fills;
            self.trade_style = style;
            self.trade_marks.replace(None);
            self.touch();
        }
    }

    /// The trades' marks on the bars held: worked out again only when the bars change.
    fn trades_on_bars(&self) -> Rc<Vec<TradeMark>> {
        let key = (self.total_bars(), self.times.first().map_or(0, |t| *t as i64), self.times.last().map_or(0, |t| *t as i64), self.timeframe, self.session_anchor);
        if let Some((k, marks)) = &*self.trade_marks.borrow()
            && *k == key
        {
            return marks.clone();
        }
        let marks = Rc::new(marks_of(&self.trades, &self.times, self.timeframe, self.session_anchor));
        self.trade_marks.replace(Some((key, marks.clone())));
        marks
    }

    /// The reader's trades as marks: a buy under its candle, a sell over it, a round tag with its letter (or an
    /// arrow), and the figures asked for beyond it unless the next one's would touch them (by how far apart their bars stand,
    /// so it holds while the chart is moved). Each clear of the candles it stands over, of the scripts' marks in `out`, and of the event discs.
    fn trade_marks_on(&self, price: &PaneView, out: &mut Vec<BarMark>) {
        let marks = self.trades_on_bars();
        if marks.is_empty() {
            return;
        }
        let (t, style, plot) = (&self.theme, &self.trade_style, price.plot);
        let spacing = self.time.bar_spacing.max(0.5) as f32;
        let size = (t.font_px - 1.0).max(8.0);
        // A little smaller where the bars are close, so that a run of tags hides less.
        let side = if style.arrows { TRADE_ARROW } else { (t.font_px * 2.0).clamp(20.0, 30.0) * (spacing / 8.0).clamp(0.75, 1.0) }.round();
        let labels: Vec<(String, f32)> = marks
            .iter()
            .map(|m| {
                let text = m.figures(style);
                let w = glyphs::cells(&text) * self.char_width * size / t.font_px + 4.0;
                (text, w)
            })
            .collect();
        let fits = |i: usize| {
            let clear = |j: &usize| marks[*j].bar == marks[i].bar || marks[*j].buy != marks[i].buy || (self.time.x(marks[*j].bar as f64) - self.time.x(marks[i].bar as f64)).abs() as f32 >= (labels[i].1 + labels[*j].1) / 2.0 + 3.0;
            // By bar, four a bar at most: the nearest on the same side stands within a few places either way.
            !labels[i].0.is_empty() && (i.saturating_sub(7)..(i + 8).min(marks.len())).all(|j| clear(&j))
        };
        let widest = labels.iter().map(|(_, w)| *w).fold(side, f32::max);
        // Bars side by side by volume: a quiet one is a part of a column.
        let narrow = spacing * if self.spaced() { volume_candles::SLOT_LEAST as f32 } else { 1.0 };
        let (i0, i1) = self.visible_indices(f64::from((widest / 2.0 / narrow).ceil()) + 1.0);
        let scripts = out.len();
        let discs: Vec<(f32, f32)> = self.event_places(price).into_iter().map(|(_, x, y)| (x, y - EVENT_R - 1.0)).collect();
        for (i, m) in marks.iter().enumerate().filter(|(_, m)| m.bar >= i0 && m.bar <= i1) {
            let words = fits(i);
            let (w, h) = if words { (labels[i].1.round().max(side), side + (size * 1.25).round()) } else { (side, side) };
            let x = self.time.x(m.bar as f64) as f32;
            let reach = ((w / 2.0 + 1.0) / narrow).ceil().min(24.0) as usize;
            let edge = |i: usize| {
                let b = self.bar(i)?;
                let (a, z) = (price.scale.y(b.high) as f32, price.scale.y(b.low) as f32);
                Some(if m.buy { a.max(z) } else { a.min(z) })
            };
            let Some(own) = edge(m.bar).filter(|y| y.is_finite()) else { continue };
            // Past the candles within its width; but by its own where that is far off (a steep run, an opening gap):
            // a mark away from its candle reads as a trade at another price.
            let mut far = own;
            for j in m.bar.saturating_sub(reach)..=m.bar + reach {
                if let Some(y) = edge(j).filter(|_| (self.time.x(j as f64) as f32 - x).abs() <= w / 2.0 + spacing / 2.0) {
                    far = if m.buy { far.max(y) } else { far.min(y) };
                }
            }
            if (far - own).abs() > 1.5 * h {
                far = own;
            }
            let mut top = if m.buy { far + 3.0 } else { far - 3.0 - h };
            for _ in 0..out.len() {
                // Tags crowded together may lie over each other sideways: a pile of them would leave its candles.
                let hit = out.iter().enumerate().find(|(k, o)| {
                    let near = if *k >= scripts && !words { 1.0 } else { (o.w + w) / 2.0 + 1.0 };
                    (o.x - x).abs() < near && top < o.y + o.h / 2.0 + 1.0 && o.y - o.h / 2.0 < top + h + 1.0
                });
                let Some((_, o)) = hit else { break };
                top = if m.buy { o.y + o.h / 2.0 + 2.0 } else { o.y - o.h / 2.0 - 2.0 - h };
            }
            // A candle at the pane's edge: over the event discs at its foot, and inside the pane, on the candle if it must.
            if own >= plot.y && own <= plot.bottom() {
                let foot = discs.iter().filter(|(dx, _)| (dx - x).abs() < w / 2.0 + EVENT_R + 1.0).map(|(_, y)| *y).fold(plot.bottom() - 1.0, f32::min);
                top = if m.buy { top.min(foot - h) } else { top.max(plot.y + 2.0) };
            }
            let color = if m.buy { style.buy.unwrap_or(t.bull) } else { style.sell.unwrap_or(t.bear) }.with_alpha(255);
            let look = TradeLook { buy: m.buy, paper: m.paper, letter: (!style.arrows).then(|| m.letter()), side, covered: false, words, from: own };
            out.push(BarMark { x, y: top + h / 2.0, w, h, size, shape: None, glyph: labels[i].0.clone(), detail: m.detail(style), color, trade: Some(look) });
        }
        // Painted in order, a tag over the ones before it; the letters are all painted after.
        for k in scripts..out.len() {
            let under = out[k + 1..].iter().take(24).any(|o| (o.x - out[k].x).hypot(o.tag_y() - out[k].tag_y()) < side * 0.5);
            if let Some(look) = out[k].trade.as_mut() {
                look.covered = under;
            }
        }
    }

    /// A trade's mark: a round tag with its letter, or an arrow; filled, or on paper outlined. Its figures are on
    /// the far side from its candle.
    fn paint_trade_mark(&self, f: &mut Frame, m: &BarMark, k: &TradeLook, plot: Rect) {
        let t = &self.theme;
        let ink = m.color.readable_on(t.background);
        let (r, mid) = (k.side / 2.0, m.tag_y());
        let (top, bottom) = (mid - r, mid + r);
        // Its candle further off than the gap it keeps: a line to it.
        let (near, away) = if k.buy { (top, top - k.from) } else { (bottom, k.from - bottom) };
        if away > 7.0 {
            f.vline(m.x, k.from.min(near) + 2.0, k.from.max(near) - 2.0, 1.0, ink.faded(170));
        }
        // Its edge in the background's colour: apart from the candles, and from a tag it lies over.
        if let Some(letter) = k.letter {
            f.circle(m.x, mid, r, if k.paper { ink } else { t.background });
            f.circle(m.x, mid, r - 1.4, if k.paper { t.background } else { ink });
            if !k.covered {
                f.text(m.x, mid + 0.5, letter, if k.paper { ink } else { ink.letter_ink() }, Align::Center, Baseline::Middle, (k.side * 0.6).round(), None, Some(plot));
                f.restyle_last((1.0, 0.0), crate::paint::BOLD);
            }
        } else {
            let (tip, base) = if k.buy { (top, bottom) } else { (bottom, top) };
            let (a, b, c) = ((m.x - r, base), (m.x + r, base), (m.x, tip));
            f.triangle(a, b, c, if k.paper { t.background } else { ink });
            f.stroke(&[a, b, c, a], if k.paper { 1.3 } else { 1.0 }, if k.paper { ink } else { t.background });
        }
        if k.words {
            let y = if k.buy { (bottom + m.y + m.h / 2.0) / 2.0 } else { (top + m.y - m.h / 2.0) / 2.0 };
            f.text(m.x, y, m.glyph.clone(), ink, Align::Center, Baseline::Middle, m.size, None, Some(plot));
        }
    }

    /// Where each event mark sits: on the bar it fell in (the last opening at
    /// or before it), at the foot of the price pane, those of one bar stacked
    /// upwards. A mark off the bars held is left out. A mark is a day's (its
    /// `at` that day's UTC midnight), so on bars shorter than a day it goes on
    /// the first bar of that day, where there is one: the last before midnight
    /// is the day before's.
    fn event_places(&self, pane: &PaneView) -> Vec<(usize, f32, f32)> {
        let mut out = Vec::new();
        let mut stacked: Vec<(usize, usize)> = Vec::new();
        for (i, e) in self.event_marks.iter().enumerate() {
            let at = e.at as f64;
            let after = self.times.partition_point(|t| *t <= at);
            let first_of_day = self.times.get(after).filter(|t| e.at.rem_euclid(DAY) == 0 && **t - at < DAY as f64).map(|_| after);
            let bar = match first_of_day {
                // A bar opening at the mark's own instant (a daily bar) is the one.
                Some(first) if after == 0 || self.times[after - 1] != at => first,
                _ if after == 0 => continue,
                // Of a day to come: on its slot in the space ahead, or the next where the market is shut.
                _ if after == self.times.len() && e.at >= self.timeframe.end_at(self.newest_time(), self.session_anchor) => match self.slot_of_day(e.at) {
                    Some(slot) if self.time.x(slot as f64) < f64::from(pane.plot.w) => slot,
                    _ => continue,
                },
                _ => after - 1,
            };
            let n = stacked.iter().find(|(b, _)| *b == bar).map_or(0, |(_, n)| *n);
            match stacked.iter_mut().find(|(b, _)| *b == bar) {
                Some(entry) => entry.1 += 1,
                None => stacked.push((bar, 1)),
            }
            let x = self.time.x(bar as f64) as f32;
            let y = pane.plot.bottom() - EVENT_R - 3.0 - n as f32 * (2.0 * EVENT_R + 2.0);
            if x.is_finite() {
                out.push((i, x, y));
            }
        }
        out
    }

    /// The event mark under (x, y), and where it sits — for the page's card.
    pub fn event_at(&self, x: f32, y: f32) -> Option<(usize, f32, f32)> {
        let pane = self.panes.first()?;
        if x < 0.0 || x >= pane.plot.w || y < pane.plot.y || y > pane.plot.bottom() {
            return None;
        }
        self.event_places(pane).into_iter().filter(|(_, mx, my)| (mx - x).hypot(my - y) <= EVENT_R + 3.0).min_by(|a, b| (a.1 - x).hypot(a.2 - y).total_cmp(&(b.1 - x).hypot(b.2 - y)))
    }

    pub fn set_flow(&mut self, marks: Vec<FlowMark>) {
        if self.flow != marks {
            self.flow = marks;
            self.touch();
        }
    }

    /// The footprint cell under (x, y): its bar, its level, and where the row
    /// sits — so a reader can put the pointer on a cell and be told what made
    /// it, which is the whole use of the numbers being too small to print.
    pub fn footprint_at(&self, x: f32, y: f32) -> Option<FootprintCell> {
        if !self.footprint_drawn() {
            return None;
        }
        let pane = self.panes.first()?;
        if x < 0.0 || x >= pane.plot.w || y < pane.plot.y || y > pane.plot.bottom() {
            return None;
        }
        if self.table_top().is_some_and(|top| y >= top) {
            return None;
        }
        let step = self.footprint_step(pane);
        let price = pane.scale.price(f64::from(y));
        let newest = self.newest_time();
        for bar in self.footprint.iter().filter(|bar| bar.time <= newest) {
            let Some(logical) = self.logical_of(bar.time as f64) else { continue };
            let s = footprint::slot(self.time.x(logical) as f32, self.time.bar_spacing as f32);
            if x < s.left || x > s.left + s.width {
                continue;
            }
            let rows = footprint::grouped(bar, step);
            let &(at, buy, sell) = rows.levels.iter().find(|(p, _, _)| price >= *p && price < *p + step)?;
            return Some(FootprintCell { time: bar.time, price: at, step, buy, sell, x: s.cells + s.cells_width, y: pane.scale.y(at + step / 2.0) as f32 });
        }
        None
    }

    /// Whether the reader asked for the marks: they are a study like any
    /// other, added from the indicator list and hidden with its eye.
    fn flow_shown(&self) -> bool {
        self.studies.iter().any(|s| s.kind == StudyKind::Flow && !self.hidden.contains(&s.id))
    }

    /// The flow mark under (x, y), and where it sits — for the page's label.
    fn flow_style(&self, mark: &FlowMark) -> PlotStyle {
        self.styles.of("flow", if mark.usd > 0.0 { "bought" } else { "sold" })
    }

    pub fn flow_at(&self, x: f32, y: f32) -> Option<(usize, f32, f32)> {
        if !self.flow_shown() {
            return None;
        }
        let pane = self.panes.first()?;
        if x < 0.0 || x >= pane.plot.w || y < pane.plot.y || y > pane.plot.bottom() {
            return None;
        }
        self.flow
            .iter()
            .enumerate()
            .filter(|(_, mark)| !self.flow_style(mark).off)
            .filter_map(|(i, mark)| {
                let (mx, my) = self.flow_xy(mark, pane)?;
                let reach = self.flow_radius(mark) + 5.0;
                ((mx - x).hypot(my - y) <= reach).then_some((i, mx, my))
            })
            .min_by(|a, b| (a.1 - x).hypot(a.2 - y).total_cmp(&(b.1 - x).hypot(b.2 - y)))
    }

    /// Where a mark sits, or nothing when its minute is off the chart.
    fn flow_xy(&self, mark: &FlowMark, pane: &PaneView) -> Option<(f32, f32)> {
        let logical = self.logical_of(mark.at as f64)?;
        let x = self.time.x(logical) as f32;
        let y = pane.scale.y(mark.price) as f32;
        (x.is_finite() && y.is_finite()).then_some((x, y))
    }

    /// How big a mark is drawn: by how many times the smallest it ran — about
    /// the reader's size, since every mark crossed it — two pixels more each
    /// time it doubles. Measured against the biggest instead, one wild minute
    /// left every other mark a speck.
    fn flow_radius(&self, mark: &FlowMark) -> f32 {
        let least = self.flow.iter().map(|m| m.usd.abs()).filter(|u| *u > 0.0).fold(f64::INFINITY, f64::min);
        // Doublings counted by halving, the last in part: no logarithm to carry in the wasm.
        let (mut ratio, mut doublings) = (mark.usd.abs() / least, 0.0f32);
        while ratio >= 2.0 && doublings < 3.0 {
            ratio /= 2.0;
            doublings += 1.0;
        }
        if ratio.is_finite() && doublings < 3.0 {
            doublings += (ratio as f32 - 1.0).max(0.0);
        }
        (FLOW_MIN_RADIUS + 2.0 * doublings).min(FLOW_MAX_RADIUS)
    }

    /// The alert line within a few pixels of (x, y) on the price pane.
    pub fn alert_at(&self, x: f32, y: f32) -> Option<(i64, f32)> {
        self.alert_within(x, y, ALERT_HIT_PX)
    }

    fn alert_within(&self, x: f32, y: f32, reach: f32) -> Option<(i64, f32)> {
        let pane = self.panes.first()?;
        if x < 0.0 || x >= pane.plot.w || y < pane.plot.y || y > pane.plot.bottom() {
            return None;
        }
        self.alerts
            .iter()
            .map(|a| (a.id, pane.scale.y(a.price) as f32))
            .filter(|(_, ay)| (ay - y).abs() <= reach)
            .min_by(|a, b| (a.1 - y).abs().total_cmp(&(b.1 - y).abs()))
    }

    /// The alert whose price badge on the axis is at (x, y): the label is a
    /// handle too.
    fn alert_badge_at(&self, x: f32, y: f32) -> Option<i64> {
        let pane = self.panes.first()?;
        if x < pane.plot.w || y < pane.plot.y || y > pane.plot.bottom() {
            return None;
        }
        let reach = (self.theme.font_px + 6.0) / 2.0;
        self.alerts
            .iter()
            .map(|a| (a.id, pane.scale.y(a.price) as f32))
            .filter(|(_, ay)| (ay - y).abs() <= reach)
            .min_by(|a, b| (a.1 - y).abs().total_cmp(&(b.1 - y).abs()))
            .map(|(id, _)| id)
    }

    /// The alert the pointer is on, by its line or by its badge, and its y.
    /// The price at a height in the main pane, NaN when there is no pane.
    pub fn price_at_y(&self, y: f32) -> f64 {
        self.panes.first().map_or(f64::NAN, |p| p.scale.price(f64::from(y)))
    }

    /// The page's own line under the pointer (a negative id, not locked), and where it is drawn.
    fn live_at(&self, x: f32, y: f32) -> Option<(i64, f32)> {
        let id = self.drawing_at(x, y).filter(|id| *id < 0)?;
        let shape = self.drawings.iter().find(|d| d.id == Some(id))?;
        Some((id, self.place(shape, false)?.points.first()?.1))
    }

    pub fn alert_handle_at(&self, x: f32, y: f32) -> Option<(i64, f32)> {
        self.alert_at(x, y).or_else(|| {
            let id = self.alert_badge_at(x, y)?;
            let pane = self.panes.first()?;
            let a = self.alerts.iter().find(|a| a.id == id)?;
            Some((id, pane.scale.y(a.price) as f32))
        })
    }

    /// Soft edges on slanted drawing lines — for a GPU surface; see `Frame::smooth`.
    pub fn set_smooth_lines(&mut self, on: bool) {
        if self.frame.smooth != on {
            self.frame.smooth = on;
            self.touch();
        }
    }

    /// The price axis in percent from the first bar in view; a logarithmic scale gives way to it.
    pub fn set_percent_scale(&mut self, percent: bool) {
        if percent != self.percent_scale {
            self.percent_scale = percent;
            self.touch();
        }
    }

    pub fn set_invert_scale(&mut self, invert: bool) {
        if invert != self.invert_scale {
            self.invert_scale = invert;
            self.touch();
        }
    }

    pub fn set_axis_left(&mut self, left: bool) {
        if left != self.axis_left {
            self.axis_left = left;
            self.touch();
            self.feed_dirty = true;
        }
    }

    /// A pointer's x on the page as the chart lays itself out, the scale on the right.
    pub fn chart_x(&self, x: f32) -> f32 {
        let split = self.plot_width();
        if !self.axis_left {
            x
        } else if x < self.width - split {
            x + split
        } else {
            x - (self.width - split)
        }
    }

    /// The other way: where an x the chart laid out stands on the page.
    fn page_x(&self, x: f32) -> f32 {
        let split = self.plot_width();
        if !self.axis_left {
            x
        } else if x < split {
            x + self.width - split
        } else {
            x - split
        }
    }

    pub fn set_log_scale(&mut self, log: bool) {
        if log != self.log_scale {
            self.log_scale = log;
            // A manual range is kept in the old mode's space and means nothing in the new one.
            let was = self.auto_scale();
            self.pane_state.insert(Group::Price, PaneState { weight: self.weight(Group::Price), ..PaneState::default_for(Group::Price) });
            self.note_auto(was);
            self.touch();
        }
    }

    pub fn log_scale(&self) -> bool {
        self.log_scale
    }

    /// The exchange's tick decimals, when known; otherwise read off the prices.
    pub fn set_price_decimals(&mut self, decimals: Option<usize>) {
        self.precision_override = decimals.map(|d| d.clamp(0, 10));
        self.touch();
    }

    /// Whether the market is an Indian stock, quoted in the exchanges' price steps (`on_tick`).
    pub fn set_stock_ticks(&mut self, on: bool) {
        self.stock_ticks = on;
    }

    /// The nearest price the market can trade at: an Indian stock's in NSE's steps, which grow with
    /// its price (since April 2025; BSE's are the same), any other's in its last decimal.
    fn on_tick(&self, price: f64) -> f64 {
        const STEPS: [(f64, f64); 5] = [(250.0, 100.0), (1_000.0, 20.0), (5_000.0, 10.0), (10_000.0, 2.0), (20_000.0, 1.0)];
        let a_unit = if self.stock_ticks { STEPS.iter().find(|s| price < s.0).map_or(0.2, |s| s.1) } else { 10f64.powi(self.precision() as i32) };
        (price * a_unit).round() / a_unit
    }

    /// The leftmost bar in view, as an index into the bars held: how far back
    /// the reader is, for the page to know when older bars can be let go.
    pub fn visible_from(&self) -> f64 {
        self.time.visible().0
    }

    pub fn precision(&self) -> usize {
        self.precision_override.unwrap_or(self.precision)
    }

    pub fn set_price_billions(&mut self, billions: bool) {
        self.billions = billions;
        self.extent = None;
        self.touch();
    }

    /// A price of the instrument's as its axis writes it, `step` apart from the next label or 0.
    fn price_text(&self, v: f64, step: f64) -> String {
        if self.billions { format_billions(v, step) } else { format_price(v, Some(self.precision())) }
    }

    fn weight(&self, group: Group) -> f64 {
        self.pane_state.get(&group).map_or(PaneState::default_for(group).weight, |s| s.weight)
    }

    /// `price:3,pct:1` — pane heights as relative weights.
    pub fn set_pane_weights(&mut self, raw: &str) {
        let mut order = Vec::new();
        for (key, weight) in raw.split(',').filter_map(|p| p.split_once(':')) {
            let group = match key.trim() {
                "price" => Group::Price,
                "pct" => Group::Pct,
                "stoch" => Group::Stoch,
                "macd" => Group::Macd,
                "atr" => Group::Atr,
                "delta" => Group::Delta,
                "cvd" => Group::Cvd,
                "vol" => Group::Volume,
                "oi" => Group::Oi,
                fx => match tradoor_core::studies::FORMULA_PANES.iter().position(|p| *p == fx) {
                    Some(n) => Group::Formula(n as u8),
                    None => continue,
                },
            };
            order.push(group);
            if let Some(w) = tradoor_core::format::parse_number(weight.trim()) {
                self.pane_state.entry(group).weight = if w <= 0.0 { 0.0 } else { w.within(0.1, 50.0) };
            }
        }
        if !order.is_empty() {
            self.pane_order = order;
        }
        self.touch();
    }

    pub fn pane_weights(&self) -> String {
        self.stacked().iter().map(|(g, ..)| format!("{}:{}", g.as_str(), tradoor_core::format::fixed(self.weight(*g), 3))).collect::<Vec<_>>().join(",")
    }

    pub fn set_drawings(&mut self, mut shapes: Vec<DrawingShape>) {
        // A drawing the page has just saved comes back under the server's id in place of its
        // temporary one (a small negative): picked or held under the pointer, it stays so under
        // the new id, where the pointer has it rather than where it was first sent from.
        let held = match self.drag {
            Drag::Shape { id, .. } | Drag::Anchor { id, .. } | Drag::Note { id, .. } => Some(id),
            _ => None,
        };
        if let Some(old) = held.or(self.selected).filter(|id| (-1_000_000..0).contains(id) && !shapes.iter().any(|s| s.id == Some(*id))) {
            let mut fresh = shapes.iter_mut().filter(|s| s.id.is_some_and(|id| id >= 0 && !self.drawings.iter().any(|d| d.id == Some(id))));
            if let (Some(new), None) = (fresh.next(), fresh.next()) {
                let to = new.id.unwrap_or(old);
                if held == Some(old) {
                    if let Some(d) = self.drawings.iter().find(|d| d.id == Some(old)) {
                        new.points = d.points.clone();
                        if matches!(self.drag, Drag::Note { .. }) {
                            new.style.sized_as(&d.style);
                        }
                    }
                }
                if self.selected == Some(old) {
                    self.selected = Some(to);
                }
                if let Drag::Shape { id, .. } | Drag::Anchor { id, .. } | Drag::Note { id, .. } = &mut self.drag {
                    if *id == old {
                        *id = to;
                    }
                }
            }
        }
        if self.selected.is_some_and(|id| !shapes.iter().any(|s| s.id == Some(id))) {
            self.selected = None;
        }
        self.also.retain(|id| shapes.iter().any(|s| s.id == Some(*id)));
        if !matches!(self.drag, Drag::Shape { copy: true, .. }) {
            self.originals.clear();
        }
        // One being dragged stays under the pointer: the page sends the list again for anything on it (a position's
        // line with every price), with this one still where the drag began.
        let dragged = match self.drag {
            Drag::Shape { id, moved: true, .. } => self.together(id),
            Drag::Anchor { id, moved: true, .. } | Drag::Note { id, moved: true, .. } => vec![id],
            _ => Vec::new(),
        };
        for id in dragged {
            if let (Some(d), Some(new)) = (self.drawings.iter().find(|d| d.id == Some(id)), shapes.iter_mut().find(|s| s.id == Some(id))) {
                if d.points.len() == new.points.len() {
                    new.points = d.points.clone();
                }
                if matches!(self.drag, Drag::Note { .. }) {
                    new.style.sized_as(&d.style);
                }
            }
        }
        self.drawings = shapes;
        self.touch();
    }

    /// The drawings picked besides the selected one, from the page.
    pub fn set_also(&mut self, ids: Vec<i64>) {
        self.also = ids;
        self.touch();
    }

    fn is_picked(&self, id: i64) -> bool {
        self.selected == Some(id) || self.also.contains(&id)
    }

    /// What moves with a drawing: every one picked when it is among them, else it alone.
    fn together(&self, id: i64) -> Vec<i64> {
        if self.also.is_empty() || !self.is_picked(id) {
            return vec![id];
        }
        self.selected.into_iter().chain(self.also.iter().copied()).collect()
    }

    fn pick_also(&mut self, ids: Vec<i64>) {
        if self.also != ids {
            self.also = ids;
            self.events.push(Event::AlsoPicked(self.also.clone()));
            self.touch();
        }
    }

    /// Ctrl or Cmd + click: one more drawing picked, or let go of.
    fn toggle_pick(&mut self, id: i64) {
        let mut also = self.also.clone();
        if self.selected == Some(id) {
            let next = (!also.is_empty()).then(|| also.remove(0));
            self.select(next);
            self.pick_also(also);
        } else if let Some(at) = also.iter().position(|a| *a == id) {
            also.remove(at);
            self.pick_also(also);
        } else if self.selected.is_some_and(|s| s > PAGE_SHAPES) {
            also.push(id);
            self.pick_also(also);
        } else {
            self.select(Some(id));
        }
    }

    /// The reader's drawings a box touches, in the order they are painted.
    fn drawings_in(&self, a: (f32, f32), b: (f32, f32)) -> Vec<i64> {
        const STEP: f32 = 10.0;
        let (x0, y0, x1, y1) = (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1));
        let (nx, ny) = (((x1 - x0) / STEP).ceil().max(1.0) as usize, ((y1 - y0) / STEP).ceil().max(1.0) as usize);
        let (w, h) = ((x1 - x0) / nx as f32, (y1 - y0) / ny as f32);
        self.drawings
            .iter()
            .filter(|d| !d.style.locked)
            .filter_map(|d| Some((d.id.filter(|id| *id > PAGE_SHAPES)?, self.place(d, false)?)))
            .filter(|(_, placed)| {
                (0..nx * ny).any(|k| {
                    let p = (x0 + (k % nx) as f32 * w + w / 2.0, y0 + (k / nx) as f32 * h + h / 2.0);
                    placed.plot.contains(p.0, p.1) && drawings::distance(placed, p, placed.plot) <= w.max(h) / 2.0
                })
            })
            .map(|(id, _)| id)
            .collect()
    }

    /// The anchors of each, for the page to save.
    fn moved_list(&self, ids: &[i64]) -> Vec<(i64, Vec<Anchor>)> {
        ids.iter().filter_map(|id| self.drawings.iter().find(|d| d.id == Some(*id)).map(|d| (*id, d.points.clone()))).collect()
    }

    /// A copy's drag given up: what it was taken from as it stood.
    fn drop_copy(&mut self) {
        for o in std::mem::take(&mut self.originals) {
            if let Some(d) = self.drawings.iter_mut().find(|d| d.id == o.id) {
                d.points = o.points;
            }
        }
    }

    pub fn set_selected(&mut self, id: Option<i64>) {
        self.selected = id;
        // A drawing picked from the page lets a picked alert go. The page also
        // echoes a drawing let go, which an alert just picked must outlive.
        if id.is_some() {
            self.selected_alert = None;
        }
        self.touch();
    }

    pub fn selected(&self) -> Option<i64> {
        self.selected
    }

    pub fn set_tool(&mut self, tool: Option<DrawingKind>) {
        self.set_tool_styled(tool, DrawingStyle::default());
    }

    pub fn set_tool_styled(&mut self, tool: Option<DrawingKind>, style: DrawingStyle) {
        self.tool = tool;
        self.tool_style = style;
        self.placed.clear();
        self.draft = None;
        self.drag = Drag::None;
        self.touch();
    }

    pub fn set_shift(&mut self, shift: bool) {
        self.shift = shift;
    }

    pub fn set_ctrl(&mut self, ctrl: bool) {
        self.ctrl = ctrl;
    }

    pub fn set_touch(&mut self, touch: bool) {
        self.touch_input = touch;
        self.pinned &= touch;
    }

    /// The magnet in force: the chosen one; while Ctrl is held a weak one over none, and none over either.
    fn magnet_now(&self) -> Magnet {
        match self.magnet {
            Magnet::Off if self.ctrl => Magnet::Weak,
            _ if self.ctrl => Magnet::Off,
            m => m,
        }
    }

    pub fn set_magnet(&mut self, magnet: Magnet) {
        self.magnet = magnet;
    }

    pub fn tool(&self) -> Option<DrawingKind> {
        self.tool
    }

    /// Back to the opening view: the last bars, and every axis autoscaling.
    /// A bar replay is under way: the newest bar shown is no bar closing on the clock.
    pub fn set_replay(&mut self, on: bool) {
        if self.replay != on {
            self.replay = on;
            self.touch();
        }
    }

    /// When the bar nearest `x` opened, for a replay to start from.
    pub fn bar_time_at(&self, x: f32) -> Option<i64> {
        self.bar(self.time.nearest_bar(f64::from(x))?).map(|b| b.time)
    }

    /// The newest bar's index, then where the bars in view (and one either
    /// side) start a run of time: `[newest, bar, open time, …]`, the first bar
    /// in view's first, then every bar
    /// that does not open `bar_ms` after the one before — a stock's night,
    /// weekend or holiday. Something drawn by time (the order book heatmap)
    /// lines up with the candles through the hours a market is shut from these.
    pub fn time_runs(&self, bar_ms: i64) -> Vec<f64> {
        /// More than this many runs in view are cut short: the rest go on by time.
        const MOST: usize = 2_000;
        let n = self.total_bars();
        if n == 0 || bar_ms <= 0 {
            return Vec::new();
        }
        let (a, b) = self.time.visible();
        let last = (n - 1) as f64;
        let (from, to) = ((a.floor() - 1.0).clamp(0.0, last) as usize, (b.ceil() + 1.0).clamp(0.0, last) as usize);
        let mut out = vec![last];
        let mut before: Option<i64> = None;
        for i in from..=to {
            let Some(bar) = self.bar(i) else { break };
            if before.is_none_or(|t| bar.time - t != bar_ms) {
                if out.len() > 2 * MOST {
                    break;
                }
                out.extend([i as f64, bar.time as f64]);
            }
            before = Some(bar.time);
        }
        out
    }

    /// Holds the bar at `time` where it stands on screen through the changes to
    /// come. Put back at the next layout, by which a TPO chart's warp is settled too.
    pub fn pin_view(&mut self, time: i64) {
        if self.view_pin.is_none() {
            self.view_pin = self.logical_of(time as f64).map(|logical| (time, self.time.x(logical)));
            self.touch();
        }
    }

    /// Columns free right of the newest bar; below zero, it is scrolled off the plot.
    pub fn right_room(&self) -> f64 {
        self.time.room()
    }

    /// When the newest bar shown opened: past it nothing has a candle to stand on.
    fn newest_time(&self) -> i64 {
        self.total_bars().checked_sub(1).and_then(|i| self.bar(i)).map_or(i64::MAX, |b| b.time)
    }

    /// Back at the newest bars, at the zoom they are being read at.
    pub fn show_newest(&mut self) {
        self.span = None;
        self.settle_bars();
        self.time.set_room(self.right_bars());
        self.time.clamp();
        self.view_ready = true;
        self.touch();
    }

    /// Pixels a column: the zoom, the same however wide the plot.
    pub fn bar_spacing(&self) -> f64 {
        self.time.bar_spacing
    }

    /// Zoom and right offset as saved; held for the opening while there are no bars.
    /// None given (NaN), nothing held: the chart opens as it would.
    pub fn set_view(&mut self, spacing: f64, right: f64) {
        if !(spacing > 0.0 && right.is_finite()) {
            self.view_wanted = None;
            return;
        }
        self.span = None;
        if self.view_ready && self.time.bars > 0 {
            self.settle_bars();
            self.time.bar_spacing = spacing.within(self.time.min_spacing, self.time.max_spacing());
            self.time.set_room(right);
            self.time.clamp();
        } else {
            self.view_wanted = Some((spacing, right));
        }
        self.touch();
    }

    /// The view a double-click on the time axis goes to; none for the opening one.
    pub fn set_view_default(&mut self, view: Option<(f64, f64)>) {
        self.view_default = view.filter(|(s, r)| *s > 0.0 && r.is_finite());
    }

    pub fn reset_view(&mut self) {
        self.span = None;
        self.view_ready = false;
        self.view_wanted = None;
        let was = self.auto_scale();
        for (group, state) in self.pane_state.iter_mut() {
            *state = PaneState { weight: state.weight, ..PaneState::default_for(*group) };
        }
        self.note_auto(was);
        self.touch();
    }

    /// Zoom to the last `days` of bars (all of them for `None`), counted from the
    /// candles so a gap in the tape cannot stretch the view past the data.
    pub fn show_range(&mut self, days: Option<f64>) {
        self.span = None;
        let n = self.candles.len();
        if n == 0 {
            return;
        }
        let bars = self.range_bars(days);
        self.settle_bars();
        self.time.show_last(bars as f64 + if self.live.is_some() { 1.0 } else { 0.0 }, self.right_bars());
        self.view_ready = true;
        let was = self.auto_scale();
        if let Some(state) = self.pane_state.get_mut(&Group::Price) {
            state.auto = true;
            state.manual = None;
        }
        self.note_auto(was);
        self.touch();
    }

    /// How many of the last closed bars a range of `days` covers (all of them for none).
    fn range_bars(&self, days: Option<f64>) -> usize {
        let n = self.candles.len();
        match days {
            None => n,
            // A market with a session counts 1D and 5D in its trading days: 1D on
            // a stock's 5m chart is today's session, not the last 24 hours, which
            // were half of yesterday's too.
            Some(d) if self.session_len > 0 && (1.0..7.0).contains(&d) && self.timeframe.source().interval.ms().is_some_and(|ms| ms < DAY) => {
                let day = |t: i64| (t - self.session_anchor.rem_euclid(DAY)).div_euclid(DAY);
                let (mut days, mut last, mut count) = (0, None, 0usize);
                for c in self.candles.iter().rev() {
                    let this = day(c.open_time);
                    if last != Some(this) {
                        days += 1;
                        last = Some(this);
                        if f64::from(days) > d.floor() {
                            break;
                        }
                    }
                    count += 1;
                }
                count.max(8.min(n))
            }
            Some(d) => {
                let from = self.candles[n - 1].open_time as f64 - d * DAY as f64;
                self.candles.iter().rev().take_while(|c| c.open_time as f64 >= from).count().max(8.min(n))
            }
        }
    }

    /// The bars from `from` to `to` (ms) fill the plot, a few bars of room either
    /// side: journal trades drawn where they went (web journal/picture.ts).
    pub fn show_span(&mut self, from: i64, to: i64) {
        self.span = Some((from, to));
        self.frame_span(from, to);
    }

    fn frame_span(&mut self, from: i64, to: i64) {
        let (Some(a), Some(b)) = (self.logical_of(from as f64), self.logical_of(to as f64)) else { return };
        // Asked for as the bars arrive, before a frame has counted them.
        self.settle_bars();
        self.time.show_between(a, b, 3.0);
        self.view_ready = true;
        let was = self.auto_scale();
        if let Some(state) = self.pane_state.get_mut(&Group::Price) {
            state.auto = true;
            state.manual = None;
        }
        self.note_auto(was);
        self.touch();
    }

    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    pub fn cursor(&self) -> Cursor {
        self.cursor
    }

    /// Something changed, or the countdown needs its next second.
    pub fn needs_render(&self, now: i64) -> bool {
        self.dirty || (!self.candles.is_empty() && now.div_euclid(1000) != self.last_second) || self.live_stale && now - self.settled_at >= SETTLE_MS
    }

    /// A liquidation ping is sliding in or fading, or has just gone: the feed's
    /// layer is drawn again, and the chart under it is not.
    pub fn needs_feed(&self, now: i64) -> bool {
        // A hit moves only as it arrives and as it fades: between, it stands, and the feed rests.
        let moving = |l: &Liquidation| {
            let (was, age) = (self.feed_at - l.at, now - l.at);
            let passed = |at: i64| was < at && age >= at;
            age < LIQUIDATION_ENTER || (LIQUIDATION_TTL - LIQUIDATION_FADE..LIQUIDATION_TTL).contains(&age) || passed(LIQUIDATION_ENTER) || passed(LIQUIDATION_TTL)
        };
        self.feed_dirty || self.liquidations.iter().any(moving)
    }

    // ------------------------------------------------------------------ layout

    /// The pane a study draws in: its own group's, but Stoch RSI's apart from RSI's when the reader parts them.
    fn pane_group(&self, s: &ComputedStudy) -> Group {
        if self.pct_apart && s.kind == StudyKind::StochRsi { Group::Stoch } else { s.group }
    }

    /// The scripts drawn over the candle pane's foot, by pane: each one's height and the gap above it, as shares of the pane.
    /// Taller together than most of the pane, each is shortened alike, so the candles keep room.
    /// A volume band (`pane volume`) first, lowest, at the foot: as tall as the chart's own volume bars, a sliver over it.
    fn overlays(&self) -> Vec<(Group, f32, f32)> {
        let band = self.volume_share();
        let arts = || self.visible_studies().filter_map(|(_, s)| Some((s.group, s.art.as_ref()?)));
        let mut list: Vec<(Group, f32, f32)> = arts().filter(|(_, a)| a.band).map(|(g, _)| (g, band, 0.02)).chain(arts().filter(|(_, a)| !a.band).filter_map(|(g, a)| a.overlay.map(|(h, gap)| (g, h, gap)))).collect();
        let tall: f32 = list.iter().map(|o| o.1).sum();
        if tall > 0.85 {
            list.iter_mut().for_each(|o| o.1 *= 0.85 / tall);
        }
        list
    }

    /// The share of the price pane the chart's own volume bars take (Settings, Volume height): a volume band's too.
    fn volume_share(&self) -> f32 {
        self.styles.number("volume", "height", 18.0).within(5.0, 60.0) as f32 / 100.0
    }

    /// Whether `group` is a script's volume band, drawn along the price pane's foot (`pane volume`).
    fn is_band(&self, group: Group) -> bool {
        self.visible_studies().any(|(_, s)| s.group == group && s.art.as_ref().is_some_and(|a| a.band))
    }

    /// The share of the candle pane the overlays take, stacked, and the widest gap above them; nine tenths at most.
    fn overlay_room(overlays: &[(Group, f32, f32)]) -> f32 {
        (overlays.iter().map(|o| o.1).sum::<f32>() + overlays.iter().map(|o| o.2).fold(0.0, f32::max)).min(0.9)
    }

    /// RSI and Stoch RSI in one pane, or each in its own.
    pub fn set_pct_apart(&mut self, apart: bool) {
        if self.pct_apart != apart {
            self.pct_apart = apart;
            self.touch();
        }
    }

    fn visible_studies(&self) -> impl Iterator<Item = (usize, &ComputedStudy)> {
        self.studies.iter().chain(&self.formulas).filter(|s| !self.hidden.contains(&s.id)).enumerate()
    }

    /// What a percentage scale counts from: the close of the first bar in view.
    fn percent_base(&self) -> Option<f64> {
        if !self.percent_scale {
            return None;
        }
        let n = self.total_bars();
        let first = self.time.visible().0.ceil().within(0.0, n.saturating_sub(1) as f64) as usize;
        self.bar(first).map(|b| b.close).filter(|c| c.is_finite() && *c > 0.0)
    }

    /// A price as a percentage scale writes it: `+2.50%`, `0.00%`, `-1.25%`.
    fn percent_text(base: f64, v: f64) -> String {
        let pct = (v / base - 1.0) * 100.0;
        let pct = if pct.abs() < 0.005 { 0.0 } else { pct };
        if pct > 0.0 { format!("+{pct:.2}%") } else { format!("{pct:.2}%") }
    }

    /// Where a pane's axis labels and grid lines go: round values about the chart's
    /// `tickGap` apart (50 pixels unless set), the price pane's in whole ticks of the
    /// market, or in round percentages from the first bar in view on a percentage scale.
    fn axis_ticks(&self, pane: &PaneView) -> Vec<f64> {
        let gap = self.styles.number("chart", "tickGap", 50.0).within(30.0, 120.0);
        if self.unscaled(pane.group) {
            return Vec::new();
        }
        if pane.group != Group::Price {
            return ticks::price_ticks(&pane.scale, gap, 0.0);
        }
        if let Some(base) = self.percent_base().filter(|_| pane.scale.mode == ScaleMode::Normal) {
            let (a, b) = (pane.scale.price(pane.scale.top), pane.scale.price(pane.scale.top + pane.scale.height));
            let (lo, hi) = ((a.min(b) / base - 1.0) * 100.0, (a.max(b) / base - 1.0) * 100.0);
            let px = pane.scale.height.abs() / (hi - lo).max(f64::MIN_POSITIVE);
            return ticks::linear_ticks(lo, hi, px, gap, 0.01).into_iter().map(|pct| base * (1.0 + pct / 100.0)).collect();
        }
        let unit = if self.billions { 0.0 } else { 10f64.powi(-(self.precision() as i32)) };
        ticks::price_ticks(&pane.scale, gap, unit)
    }

    fn total_bars(&self) -> usize {
        self.candles.len() + usize::from(self.live.is_some())
    }

    fn bar(&self, i: usize) -> Option<Bar> {
        if let Some(c) = self.candles.get(i) {
            return Some(Bar { time: c.open_time, open: c.open, high: c.high, low: c.low, close: c.close, volume: c.volume, live: false });
        }
        self.live.filter(|_| i == self.candles.len()).map(|l| Bar { time: l.open_time, open: l.open, high: l.high, low: l.low, close: l.close, volume: l.volume, live: true })
    }

    /// Empty bars right of the last: the reader's (Settings), else two.
    fn right_bars(&self) -> f64 {
        self.styles.number("chart", "rightBars", RIGHT_MARGIN_BARS).within(0.0, 500.0)
    }

    /// The stacked panes, top first, as the screen shows them.
    /// Each pane's group and top, top first, the overlays after: `panes` holds all but the price pane in screen order.
    fn stacked(&self) -> Vec<(Group, f32, bool)> {
        let mut out = Vec::with_capacity(self.panes.len());
        let at = self.panes.first().map_or(0.0, |p| p.plot.y);
        for pass in 0..3 {
            for (i, p) in self.panes.iter().enumerate() {
                let here = match pass {
                    0 => i > 0 && !p.over && p.plot.y < at,
                    1 => i == 0 || (!p.over && p.plot.y >= at),
                    _ => p.over,
                };
                if here {
                    out.push((p.group, p.plot.y, p.over));
                }
            }
        }
        out
    }

    fn plot_width(&self) -> f32 {
        self.panes.first().map_or((self.width - self.axis_width).max(10.0), |p| p.plot.w)
    }

    fn time_axis_top(&self) -> f32 {
        (self.height - TIME_AXIS_HEIGHT).max(20.0)
    }

    fn layout(&mut self) {
        let overlays = self.overlays();
        let mut groups = vec![Group::Price];
        for (_, s) in self.visible_studies() {
            let g = self.pane_group(s);
            if !groups.contains(&g) && !overlays.iter().any(|o| o.0 == g) {
                groups.push(g);
            }
        }
        // The panes in the reader's order, top first, the price pane among them (first unless named):
        // an insertion sort, as std's weighs in wasm. Laid out so, then the price pane taken to the
        // front of `panes`, where the rest of the chart looks for it.
        let rank = |g: &Group| self.pane_order.iter().position(|o| o == g).unwrap_or(if *g == Group::Price { 0 } else { usize::MAX });
        for i in 1..groups.len() {
            let mut j = i;
            while j > 0 && rank(&groups[j]) < rank(&groups[j - 1]) {
                groups.swap(j, j - 1);
                j -= 1;
            }
        }
        for (g, ..) in &overlays {
            self.pane_state.entry(*g);
        }
        for g in &groups {
            self.pane_state.entry(*g);
        }

        // The highest and lowest of every bar held, for the axis's width: found when the bars change, not each frame.
        let (hi, lo) = *self.extent.get_or_insert_with(|| self.candles.iter().fold((f64::NEG_INFINITY, f64::INFINITY), |(h, l), c| (h.max(c.high), l.min(c.low))));
        let widest = [self.price_text(hi, 0.0), self.price_text(lo, 0.0), "100.00".to_string()].iter().map(|s| glyphs::cells_or(s, s.len())).fold(0.0, f32::max);
        self.axis_width = (widest * self.char_width + 18.0).max(MIN_AXIS_WIDTH).min(self.width * 0.45);
        let plot_w = (self.width - self.axis_width).max(10.0);
        let avail = self.time_axis_top();

        let mut panes = Vec::with_capacity(groups.len());
        // Each pane's share (crate::panes): one weighed at nothing (another maximized) has no height.
        let heights = crate::panes::pane_heights(&groups.iter().map(|g| self.weight(*g)).collect::<Vec<_>>(), avail, MIN_PANE_HEIGHT);
        let mut y = 0.0f32;
        for (g, h) in groups.iter().zip(heights) {
            let state = self.pane_state[g];
            let mode = if *g == Group::Price && self.log_scale && !self.percent_scale { ScaleMode::Log } else { ScaleMode::Normal };
            let mut margins = state.margins;
            if *g == Group::Price {
                // The reader's room above and below the bars, in percent of the pane.
                let pct = |key, now: f64| self.styles.number("chart", key, now * 100.0).within(0.0, 45.0) / 100.0;
                margins = (pct("marginTop", margins.0), pct("marginBottom", margins.1));
            }
            if *g == Group::Price && self.tpo().is_some() {
                // Profiles are read by their shape: every pixel of height is another row.
                margins = (margins.0.min(TPO_MARGINS.0), margins.1.min(TPO_MARGINS.1));
            }
            // And under a script's ribbon, with room for a high's own label.
            if *g == Group::Price && self.visible_studies().any(|(_, s)| s.group == Group::Price && s.art.as_ref().is_some_and(|a| !a.ribbon.is_empty())) {
                margins.0 = margins.0.max(f64::from(RIBBON_PX + 8.0) / f64::from(h.max(1.0))).min(0.4);
            }
            // The candles keep above the overlays and the gap over them.
            if *g == Group::Price && !overlays.is_empty() {
                margins.1 = margins.1.max(f64::from(Self::overlay_room(&overlays)));
            }
            if *g == Group::Price && self.footprint_drawn() {
                // Every pixel of height is another row a bar can be read in.
                margins.0 = margins.0.min(0.1);
                // The footprint's table stands along the price pane's foot: the bars keep above it,
                // with a row's room besides, since a bar's lowest row reaches down past its low.
                if self.footprint_options.stats {
                    margins.1 = margins.1.max(f64::from(self.footprint_table(h.max(1.0)) + 24.0) / f64::from(h.max(1.0)));
                }
            }
            let scale = PriceScale { invert: *g == Group::Price && self.invert_scale, ..PriceScale::new(mode, f64::from(y), f64::from(h.max(1.0)), margins) };
            panes.push(PaneView { group: *g, plot: Rect { x: 0.0, y, w: plot_w, h }, scale, over: false });
            y += h;
        }
        if let Some(k) = panes.iter().position(|p| p.group == Group::Price) {
            panes[..=k].rotate_right(1);
        }
        // Each overlay along the candle pane's foot, after the stacked panes so their order holds.
        // Several stack up from the foot, the first lowest: perpetuals under spot, as two are read.
        let price = panes[0].plot;
        let mut floor = price.bottom();
        for (g, height, _) in &overlays {
            let h = (price.h * height).max(1.0);
            floor -= h;
            // A volume band's bars stand on its foot, as the chart's own do.
            let mut margins = self.pane_state[g].margins;
            if self.is_band(*g) {
                margins.1 = 0.0;
            }
            panes.push(PaneView { group: *g, plot: Rect { x: 0.0, y: floor, w: plot_w, h }, scale: PriceScale::new(ScaleMode::Normal, f64::from(floor), f64::from(h), margins), over: true });
        }

        self.time.width = f64::from(plot_w);
        self.settle_bars();
        let short = self.timeframe.source().interval.ms().is_some_and(|ms| ms * i64::from(self.timeframe.source().group) <= SHORT_BAR_MS);
        self.time.min_spacing = if self.tpo().is_some() {
            TPO_MIN_SPACING
        } else if short {
            MIN_BAR_SPACING.max(f64::from(plot_w) / MAX_SHOWN_SHORT_BARS)
        } else {
            MIN_BAR_SPACING
        };
        // Zoomed out past a floor raised since — a wider plot, a shorter timeframe — it holds.
        self.time.bar_spacing = self.time.bar_spacing.max(self.time.min_spacing);
        let opening = !self.view_ready && self.time.bars > 0;
        // A view saved or set as default: a TPO chart takes it as candles do, and skips its own fit.
        let wanted = if opening { self.view_wanted.take() } else { None };
        if opening {
            match wanted {
                Some((spacing, right)) => {
                    self.time.bar_spacing = spacing.within(self.time.min_spacing, self.time.max_spacing());
                    self.time.set_room(right);
                    self.time.clamp();
                }
                None => {
                    let (bars, margin) = self.opening_bars();
                    self.time.show_last(bars, margin);
                }
            }
            self.view_ready = true;
            // New bars or a reset view: a price range set by hand for the old
            // view would leave the new candles off screen.
            let was = self.auto_scale();
            for state in self.pane_state.values_mut() {
                state.auto = true;
                state.manual = None;
            }
            self.note_auto(was);
        } else {
            self.time.clamp();
            // Bars and warp settled: the bar held goes back where it stood.
            if let Some((time, x)) = self.view_pin.take() {
                if let Some(logical) = self.logical_of(time as f64) {
                    self.time.right_offset += (self.time.x(logical) - x) / self.time.bar_spacing;
                    self.time.clamp();
                }
            }
        }

        // A TPO chart opens on square blocks: the fewest of the newest
        // profiles — a week's worth or more — whose prices fit at a row as tall as
        // a column is wide.
        if let (true, Some(profiles)) = (opening && wanted.is_none() && self.tpo().is_some(), self.tpo_profiles.as_ref()) {
            let tall = panes[0].scale.height * (1.0 - panes[0].scale.margins.0 - panes[0].scale.margins.1);
            let margin = self.opening_bars().1;
            let (mut hi, mut lo, mut columns) = (f64::NEG_INFINITY, f64::INFINITY, margin);
            let mut best: Option<(f64, usize)> = None;
            for (n, p) in profiles.list.iter().rev().enumerate().take(TPO_OPENING_SESSIONS) {
                hi = hi.max(p.session.high);
                lo = lo.min(p.session.low);
                columns += p.columns;
                if n + 1 < TPO_FEWEST_SESSIONS.min(profiles.list.len()) {
                    continue;
                }
                // How much taller than the pane the prices are, at square rows.
                let spacing = self.time.width / columns;
                let over = (hi - lo) / (tall * profiles.row_size / spacing);
                if best.is_none_or(|(b, _)| over < b) {
                    best = Some((over, p.first));
                }
                if over <= 1.0 {
                    break;
                }
            }
            if let Some((_, first)) = best {
                self.time.show_last((self.time.bars - first) as f64, margin);
            }
        }
        self.fit_panes(&mut panes);
        self.panes = panes;
    }

    /// Volume candles drawn side by side, each bar's slot as wide as its volume asks for (`price/volBody`), unless the
    /// reader has them overlap (`price/volOverlap`). Not under what stands in for the candles.
    fn spaced(&self) -> bool {
        self.styles.number("price", "volBody", 0.0) == 1.0 && self.styles.number("price", "volOverlap", 0.0) != 1.0 && self.tpo().is_none() && !self.footprint_shown
    }

    /// How hard volume widens (`price/volExag`, %): 1 as is.
    fn exaggeration(&self) -> f64 {
        self.styles.number("price", "volExag", 100.0).within(25.0, 400.0) / 100.0
    }

    /// The time scale told how many bars there are and how wide each stands.
    fn settle_bars(&mut self) {
        let bars = self.total_bars();
        if !self.spaced() {
            self.time.bars = bars;
            let warp = self.tpo_profiles.as_ref().filter(|_| self.tpo().is_some()).map(|p| p.warp.clone()).unwrap_or_default();
            self.time.set_warp(warp);
            return;
        }
        let reference = volume_candles::Reference::from_style(self.styles.number("price", "volRef", 0.0));
        let volumes = self.candles.iter().map(|c| c.volume).chain(self.live.map(|l| l.volume)).collect();
        self.slots.refresh(volumes, reference, self.exaggeration());
        if self.time.bars == bars {
            // The live one grown: it grows to the left, the plot's edge where it was.
            if self.time.warp != self.slots.warp {
                self.time.set_warp(self.slots.warp.clone());
            }
            return;
        }
        // Bars added, before the first or after the last: seen as far from the newest one as before.
        let room = self.time.room();
        self.time.bars = bars;
        self.time.warp.clone_from(&self.slots.warp);
        self.time.set_room(room);
        self.time.clamp();
    }

    /// Bar `i`'s slot in device pixels.
    fn slot_dev(&self, i: usize, dpr: f32) -> f32 {
        self.time.slot(i) as f32 * dpr
    }

    /// Each pane's price range: its own if set by hand, else what is on screen.
    fn fit_panes(&self, panes: &mut [PaneView]) {
        let (i0, i1) = self.visible_indices(0.0);
        for pane in panes {
            let state = self.pane_state[&pane.group];
            // `clipspikes`: the labels are kept inside the pane as it is, not given room by widening its scale;
            // those under a point (Pocket Pivot Volume's Bull Snort) in a strip of their own along its foot.
            let clips = self.clips(pane.group);
            if clips {
                let share = |strip: Option<f32>, was: f64| strip.map_or(was, |px| was.max(f64::from(px) / pane.scale.height.max(1.0)).min(0.3));
                pane.scale.margins = (share(self.label_strip(pane.group, 0), pane.scale.margins.0), share(self.label_strip(pane.group, 1), pane.scale.margins.1));
            }
            match (state.auto, state.manual) {
                (false, Some(range)) => pane.scale.range = range,
                _ => {
                    let (mut lo, mut hi) = self.pane_extent(pane.group, i0, i1);
                    // A script's bars from 0 up with no label under them (Pocket Pivot Volume, cut or whole):
                    // standing on the pane's foot, as the chart's own volume does, every pixel of the pane theirs.
                    if matches!(pane.group, Group::Formula(_)) && pane.scale.mode == ScaleMode::Normal && lo >= 0.0 && self.label_strip(pane.group, 1).is_none() && self.has_histogram(pane.group) {
                        pane.scale.margins.1 = 0.0;
                    }
                    if matches!(pane.group, Group::Formula(_)) && pane.scale.mode == ScaleMode::Normal && !clips {
                        (lo, hi) = self.label_room(pane, i0, i1, lo, hi);
                    }
                    // TPO blocks stay square: the range is never so tight that a row
                    // would stand taller than a column is wide.
                    if let Some(span) = self.tpo_square_span(pane).filter(|span| hi - lo < *span) {
                        let mid = (lo + hi) / 2.0;
                        (lo, hi) = (mid - span / 2.0, mid + span / 2.0);
                    }
                    pane.scale.fit(lo, hi);
                }
            }
        }
    }

    /// A script's own pane widened so the labels it places above or below a point in view fit
    /// whole inside it: Pocket Pivot Volume's HVE over the tallest bar, its Bull Snort under 0.
    /// Sized as `paint_art` draws them; a label that would need over half the pane is left be.
    fn label_room(&self, pane: &PaneView, i0: usize, i1: usize, lo: f64, hi: f64) -> (f64, f64) {
        let t = &self.theme;
        let tall = pane.scale.height * (1.0 - pane.scale.margins.0 - pane.scale.margins.1);
        if tall <= 0.0 || hi <= lo {
            return (lo, hi);
        }
        let arts = || self.visible_studies().filter(|(_, s)| self.pane_group(s) == pane.group).filter_map(|(_, s)| s.art.as_ref());
        // Each label's point, whether above it, and the share of the pane it needs.
        let notes = arts().flat_map(|a| &a.notes).filter(|n| n.to >= i0 as f64 && n.from <= i1 as f64).map(|n| (n.y, n.above, f64::from(t.font_px * NOTE_SIZE * 1.3 + 6.0) / tall));
        let wants: Vec<(f64, bool, f64)> = arts()
            .flat_map(|a| &a.labels)
            .filter(|l| l.place <= 1 && l.x >= i0 as f64 && l.x <= i1 as f64 && l.y.abs() < FROM_TOP)
            .map(|l| {
                let size = t.font_px * [0.8, 0.9, 1.0, 1.25][usize::from(l.size.min(3))];
                (l.y, l.place == 0, f64::from(l.text.split('\n').count() as f32 * size * 1.3 + 6.0 + 7.0 + 2.0) / tall)
            })
            .chain(notes)
            .filter(|w| w.2 < 0.5)
            .collect();
        // Room above moves the room below and back: a few rounds settle both.
        let (mut top, mut bottom) = (hi, lo);
        for _ in 0..if wants.is_empty() { 0 } else { 12 } {
            for &(y, above, need) in &wants {
                // The span over which the label's height is `need` of the pane, its point kept where it is.
                if above {
                    top = top.max((y - need * bottom) / (1.0 - need));
                } else {
                    bottom = bottom.min((y - need * top) / (1.0 - need));
                }
            }
        }
        (bottom, top)
    }

    /// Whether a study in this pane draws a histogram, shown.
    fn has_histogram(&self, group: Group) -> bool {
        self.visible_studies().any(|(_, s)| self.pane_group(s) == group && s.lines.iter().any(|l| self.on_zero(&s.id, l, group) && !self.styles.of(&s.id, l.key).off))
    }

    /// Whether a script in this pane asks for `clipspikes`.
    fn clips(&self, group: Group) -> bool {
        self.visible_studies().any(|(_, s)| self.pane_group(s) == group && s.art.as_ref().is_some_and(|a| a.clip))
    }

    /// The strip a `clipspikes` pane keeps along its top (`place` 0) or foot (1) for the labels its scripts put
    /// above or under a point (kept inside the pane, those past the bars stand in it): the tallest of them, box
    /// and padding as `paint_art` draws it, whether in view or not, so the bars do not jump as the chart is moved.
    fn label_strip(&self, group: Group, place: u8) -> Option<f32> {
        self.visible_studies()
            .filter(|(_, s)| self.pane_group(s) == group)
            .filter_map(|(_, s)| s.art.as_ref())
            .flat_map(|a| a.labels.iter().filter(move |l| l.place == place))
            .map(|l| l.text.split('\n').count() as f32 * self.theme.font_px * [0.8, 0.9, 1.0, 1.25][usize::from(l.size.min(3))] * 1.3 + 6.0 + 3.0)
            .reduce(f32::max)
    }

    /// The marks scripts put under a bar's low or over its high on the price chart (`label(…, place = belowbar)`,
    /// `abovebar`), from whatever pane they draw in, on the bars in view: each clear of every candle it would
    /// stand over (its own and its neighbours'), those of one bar, or of bars too close together, stacked away
    /// from the candles without covering each other. Script by script, in the order each placed them.
    fn bar_marks(&self, price: &PaneView) -> Vec<BarMark> {
        let t = &self.theme;
        let (i0, i1) = self.visible_indices(1.0);
        let spacing = self.time.bar_spacing.max(0.5) as f32;
        let narrow = spacing * if self.spaced() { volume_candles::SLOT_LEAST as f32 } else { 1.0 };
        let mut out: Vec<BarMark> = Vec::new();
        for (_, study) in self.visible_studies() {
            let Some(art) = study.art.as_ref() else { continue };
            for l in art.labels.iter().filter(|l| l.place >= 5 && l.x.is_finite()) {
                let i = l.x.round();
                if i < i0 as f64 || i > i1 as f64 {
                    continue;
                }
                let i = i as usize;
                let Some(bar) = self.bar(i) else { continue };
                let size = t.font_px * [0.8, 0.9, 1.0, 1.25][usize::from(l.size.min(3))];
                let (glyph, detail) = l.text.split_once('\n').unwrap_or((l.text.as_str(), ""));
                let shape = bar_shape(glyph);
                // The small dot and square, a mark to be seen past.
                let side = (size * 0.85).max(6.0) * if matches!(glyph.trim(), "•" | "▪") { 0.62 } else { 1.0 };
                // A diamond's box a little larger: as much ink as a square's.
                let (w, h) = if shape == Some(BarShape::Diamond) { (side + 3.0, side + 3.0) } else if shape.is_some() { (side, side) } else { (glyphs::cells(glyph) * self.char_width * size / t.font_px, size * 1.2) };
                let below = l.place == 5;
                let x = self.time.x(i as f64) as f32;
                // Past the candles within its width: its own bar's and its neighbours' lows (or highs).
                let reach = ((w / 2.0 + 1.0) / narrow).ceil().min(if self.spaced() { 24.0 } else { 8.0 }) as usize;
                let edge = |b: &Bar| {
                    let (a, z) = (price.scale.y(b.high) as f32, price.scale.y(b.low) as f32);
                    if below { a.max(z) } else { a.min(z) }
                };
                let mut from = edge(&bar);
                for j in i.saturating_sub(reach)..=i + reach {
                    if let Some(b) = self.bar(j).filter(|_| ((self.time.x(j as f64) as f32) - x).abs() <= w / 2.0 + spacing / 2.0) {
                        from = if below { from.max(edge(&b)) } else { from.min(edge(&b)) };
                    }
                }
                let mut top = if below { from + 3.0 } else { from - 3.0 - h };
                // Off every mark already placed: past it, away from the candles.
                for _ in 0..out.len() {
                    let Some(m) = out.iter().find(|m| (m.x - x).abs() < (m.w + w) / 2.0 + 1.0 && top < m.y + m.h / 2.0 + 1.0 && m.y - m.h / 2.0 < top + h + 1.0) else { break };
                    top = if below { m.y + m.h / 2.0 + 2.0 } else { m.y - m.h / 2.0 - 2.0 - h };
                }
                let color = if l.color != 0 { self.ink(l.color) } else if l.text_color != 0 { self.ink(l.text_color) } else { t.text };
                out.push(BarMark { x, y: top + h / 2.0, w, h, size, shape, glyph: glyph.to_string(), detail: detail.to_string(), color, trade: None });
            }
        }
        self.trade_marks_on(price, &mut out);
        out
    }

    /// The scripts' bar marks on the price chart.
    fn paint_bar_marks(&self, f: &mut Frame, price: &PaneView, marks: &[BarMark]) {
        if marks.is_empty() {
            return;
        }
        f.clip(Some(price.plot));
        for m in marks {
            if let Some(look) = &m.trade {
                self.paint_trade_mark(f, m, look, price.plot);
                continue;
            }
            let (x, y, r) = (m.x, m.y, m.w / 2.0);
            match m.shape {
                Some(BarShape::Square) => f.rect(x - r, y - r, m.w, m.h, m.color),
                Some(BarShape::Circle) => f.circle(x, y, r, m.color),
                Some(BarShape::Up) => f.triangle((x - r, y + r), (x + r, y + r), (x, y - r), m.color),
                Some(BarShape::Down) => f.triangle((x - r, y - r), (x + r, y - r), (x, y + r), m.color),
                Some(BarShape::Diamond) => {
                    f.triangle((x - r, y), (x + r, y), (x, y - r), m.color);
                    f.triangle((x - r, y), (x + r, y), (x, y + r), m.color);
                }
                None => f.text(x, y, m.glyph.clone(), m.color, Align::Center, Baseline::Middle, m.size, None, Some(price.plot)),
            }
        }
    }

    /// The words of the bar mark under the pointer, beside it, over everything else on the price chart.
    fn paint_bar_mark_tip(&self, f: &mut Frame, price: &PaneView) {
        let Some((px, py)) = self.crosshair.filter(|_| self.tool.is_none() && matches!(self.drag, Drag::None)) else { return };
        let marks = self.bar_marks(price);
        let Some(m) = bar_mark_at(&marks, px, py).map(|k| &marks[k]).filter(|m| !m.detail.is_empty()) else { return };
        let t = &self.theme;
        f.clip(Some(price.plot));
        let size = t.font_px - 1.0;
        let lines: Vec<&str> = m.detail.split('\n').collect();
        let widest = lines.iter().map(|l| glyphs::cells(l)).fold(0.0, f32::max);
        let (w, h, lead) = (widest * self.char_width * size / t.font_px + 16.0, lines.len() as f32 * size * 1.35 + 8.0, size * 1.35);
        let plot = price.plot;
        // To its left, clear of what the page lays over the chart's right side (the info box, tables); to its
        // right near the left edge.
        let left = if m.x - m.w / 2.0 - 8.0 - w >= plot.x + 2.0 { m.x - m.w / 2.0 - 8.0 - w } else { (m.x + m.w / 2.0 + 8.0).min(plot.right() - w - 2.0) };
        let top = (m.y - h / 2.0).within(plot.y + 2.0, (plot.bottom() - h - 2.0).max(plot.y + 2.0));
        f.rect(left, top, w, h, t.label_background);
        f.rect(left, top, 3.0, h, m.color);
        for (k, line) in lines.iter().enumerate() {
            f.text(left + 9.0, top + 4.0 + lead * (k as f32 + 0.5), (*line).to_string(), t.text, Align::Left, Baseline::Middle, size, None, Some(plot));
        }
    }

    /// The price span that makes a TPO row as tall as a column is wide, on the price pane.
    fn tpo_square_span(&self, pane: &PaneView) -> Option<f64> {
        let profiles = self.tpo_profiles.as_ref().filter(|_| self.tpo().is_some())?;
        let scale = &pane.scale;
        let tall = scale.height * (1.0 - scale.margins.0 - scale.margins.1);
        (pane.group == Group::Price && scale.mode == ScaleMode::Normal && self.time.bar_spacing > 0.0).then(|| tall * profiles.row_size / self.time.bar_spacing)
    }

    /// Bar indices overlapping the plot, widened by `extra` bars each side.
    fn visible_indices(&self, extra: f64) -> (usize, usize) {
        let n = self.total_bars();
        if n == 0 {
            return (0, 0);
        }
        let (from, to) = self.time.visible();
        let i0 = (from.floor() - extra).within(0.0, (n - 1) as f64) as usize;
        let i1 = (to.ceil() + extra).within(0.0, (n - 1) as f64) as usize;
        (i0, i1)
    }

    fn pane_extent(&self, group: Group, i0: usize, i1: usize) -> (f64, f64) {
        if matches!(group, Group::Pct | Group::Stoch) {
            return (0.0, 100.0);
        }
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        // On a log scale nothing at or under zero has a place, and a value near it takes the pane: a band there (a stock up
        // many times in a few bars) would squeeze the candles into a strip under its top. Under a third of the lowest low, it is let run off.
        let log = group == Group::Price && self.log_scale && !self.percent_scale;
        let low = if log { (i0..=i1).filter_map(|i| self.bar(i)).map(|b| b.low).filter(|v| *v > 0.0).fold(f64::INFINITY, f64::min) } else { 0.0 };
        let least = if low.is_finite() { low / 3.0 } else { 0.0 };
        let mut take = |v: f64| {
            if v.is_finite() && (!log || v > 0.0 && v >= least) {
                lo = lo.min(v);
                hi = hi.max(v);
            }
        };
        // Indicators stop at the last closed bar; a series that runs into the forming one reaches it.
        let series = |values: &[Option<f64>], take: &mut dyn FnMut(f64)| {
            let end = i1.min(values.len().saturating_sub(1));
            for v in values.get(i0..=end).into_iter().flatten().flatten() {
                take(*v);
            }
        };
        if group == Group::Price {
            for i in i0..=i1 {
                if let Some(b) = self.bar(i) {
                    take(b.high);
                    take(b.low);
                }
            }
            // As TPO profiles and footprint columns do not draw the averages, the range
            // does not hold them either: an EMA 200 far off squeezed every row there was.
            let averages = self.tpo().is_none() && !self.footprint_drawn();
            if averages && !self.hidden.contains("ribbon") {
                series(&self.engine.ema12, &mut take);
                series(&self.engine.ema25, &mut take);
            }
        }
        // VWAP levels are labels at the edge: a year's, far off, would squeeze the bars.
        for (_, study) in self.visible_studies().filter(|(_, s)| self.pane_group(s) == group && s.kind != StudyKind::VwapLevels) {
            // `clipspikes`: its values gathered, and their span cut at what most of them reach.
            let clip = study.art.as_ref().is_some_and(|a| a.clip);
            let mut own = Vec::new();
            let mut keep = |v: f64| if clip { own.push(v) } else { take(v) };
            for line in study.lines.iter().filter(|l| !self.styles.of(&study.id, l.key).off) {
                series(&line.values, &mut keep);
                if self.on_zero(&study.id, line, group) {
                    keep(0.0);
                }
            }
            for bar in study.candles.get(i0..=i1.min(study.candles.len().saturating_sub(1))).into_iter().flatten().flatten() {
                keep(bar[1]);
                keep(bar[2]);
            }
            if let Some(cut) = spike_cut(&own) {
                for v in &own {
                    take(v.clamp(-cut, cut));
                }
            }
        }
        if lo > hi { (0.0, 1.0) } else { (lo, hi) }
    }

    // ------------------------------------------------------------------ render

    pub fn render(&mut self, now: i64) -> &Frame {
        self.dirty = false;
        self.settle_live(now);
        self.last_second = now.div_euclid(1000);
        let mut frame = std::mem::take(&mut self.frame);
        frame.begin(self.width, self.height, self.dpr, self.theme.background);
        // A background in two colours: the theme's at the top, fading to this one at the foot.
        let fade = self.styles.of("chart", "gradient");
        if let Some(bottom) = fade.color.filter(|_| !fade.off) {
            frame.gradient_rect(0.0, 0.0, self.width, self.height, self.theme.background, bottom);
        }
        if self.width >= 40.0 && self.height >= 60.0 {
            // Profiles first: the time scale is warped to their widths.
            self.refresh_tpo();
            self.layout();
            if self.total_bars() == 0 {
                let message = self.message.clone().unwrap_or_else(|| "Loading…".to_string());
                frame.text(self.width / 2.0, self.height / 2.0, message, self.theme.text, Align::Center, Baseline::Middle, self.theme.font_px, None, None);
            } else {
                self.paint(&mut frame, now);
                self.request_history_if_near_start();
                // The market just left, held until the next one's candles land.
                if self.loading {
                    frame.clip(None);
                    frame.rect(0.0, 0.0, self.width, self.height, self.theme.background.with_alpha(170));
                    frame.text(self.width / 2.0, self.height / 2.0, "Loading…".to_string(), self.theme.text, Align::Center, Baseline::Middle, self.theme.font_px, None, None);
                }
            }
        }
        if self.axis_left {
            frame.swap_sides(self.plot_width());
        }
        self.frame = frame;
        &self.frame
    }

    /// The liquidation feed's layer, over the chart as last drawn: hits land
    /// above the volume and ride up and out. Empty while there is no chart to
    /// stand on, or the chart is between markets.
    pub fn render_feed(&mut self, now: i64) -> &Frame {
        self.feed_at = now;
        self.feed_dirty = false;
        let mut f = std::mem::take(&mut self.feed);
        f.begin(self.width, self.height, self.dpr, self.theme.background);
        if self.width >= 40.0 && self.height >= 60.0 && self.total_bars() > 0 && !self.loading && !self.panes.is_empty() && !self.hidden.contains("liquidations") {
            self.paint_feed(&mut f, now);
        }
        if self.axis_left {
            f.swap_sides(self.plot_width());
        }
        self.feed = f;
        &self.feed
    }

    fn paint_feed(&self, f: &mut Frame, now: i64) {
        let t = &self.theme;
        let price = self.panes[0];
        let plot_w = price.plot.w;
        f.clip(Some(price.plot));
        let size = t.font_px + 1.0;
        let mark = (size + 4.0).round();
        let row = mark + 4.0;
        // Glyphs scale with the size, from the axis font's width.
        let glyph = self.char_width * size / t.font_px;
        // At the foot of the pane, where the volume is shortest and the
        // candles are not: the feed rises from there rather than sitting
        // among the bodies.
        let foot = price.plot.bottom() - 4.0;
        // The newest hit pushes the whole stack up as it arrives, rather
        // than snapping a row taller between one frame and the next.
        let smallest = self.styles.number("liquidations", "min", 0.0);
        let shift = match self.liquidations.iter().rfind(|l| l.usd >= smallest) {
            Some(l) if now - l.at < LIQUIDATION_ENTER => row * (1.0 - (now - l.at).max(0) as f32 / LIQUIDATION_ENTER as f32),
            _ => 0.0,
        };
        // White or black candles on a chart of the same: the text takes the
        // background's contrast colour rather than vanish into it.
        let (long, short) = (self.styles.color("liquidations", "long", t.bear).readable_on(t.background), self.styles.color("liquidations", "short", t.bull).readable_on(t.background));
        for (slot, l) in self.liquidations.iter().rev().filter(|l| l.usd >= smallest).take(LIQUIDATION_ROWS).enumerate() {
            let age = (now - l.at).max(0);
            if age >= LIQUIDATION_TTL {
                break;
            }
            let y = foot - slot as f32 * row + shift;
            if y - row < price.plot.y {
                break;
            }
            // Full strength in the middle of its life: it arrives with the
            // stack and leaves by fading where it stands.
            let fade = (age as f32 / LIQUIDATION_ENTER as f32).min((LIQUIDATION_TTL - age) as f32 / LIQUIDATION_FADE as f32).within(0.0, 1.0);
            // A long liquidated is forced selling, so it takes the bear colour.
            let base = if l.long { long } else { short };
            let alpha = (40.0 + 200.0 * fade) as u8;
            let text = format!("{} ${}", if l.long { "LONG" } else { "SHORT" }, format_turnover(l.usd));
            let width = mark + 4.0 + glyphs::cells_or(&text, text.len()) * glyph;
            let left = (plot_w - width - 8.0).max(0.0);
            f.rect(left - 4.0, y - row + 1.0, width + 8.0, row - 1.0, t.background.with_alpha((190.0 * fade) as u8));
            f.icon(left + mark / 2.0, y - row / 2.0, mark, alpha, l.mark, Some(price.plot));
            f.text(left + mark + 4.0, y - row / 2.0, text, base.faded(alpha), Align::Left, Baseline::Middle, size, None, Some(price.plot));
        }
    }

    /// Bars the chart opens on, and the room right of the last: a screenful of
    /// candles, or the last few TPO sessions with space for the current one to grow.
    fn opening_bars(&self) -> (f64, f64) {
        if self.footprint_shown && self.tpo().is_none() && self.time.width > 0.0 {
            return ((self.time.width / footprint::READABLE_SPACING).max(3.0), self.right_bars());
        }
        let n = self.total_bars();
        // A few bars (a young market, a 36M chart) open as candles, not slivers.
        let (Some(_), Some(profiles)) = (self.tpo(), self.tpo_profiles.as_ref()) else { return (DEFAULT_VISIBLE_BARS.min((n as f64).max(FEW_BARS)), self.right_bars()) };
        let from = profiles.list.len().saturating_sub(TPO_FALLBACK_SESSIONS);
        let first = profiles.list.get(from).map_or(0, |p| p.first);
        // Room for the current profile to widen, and for its lines to be read.
        let room = profiles.list.last().map_or(0.0, |p| p.widest as f64 * 0.5).max(TPO_RIGHT_COLUMNS);
        ((n - first).max(1) as f64, room)
    }

    /// Profiles for every split in the loaded bars, rebuilt only when a bar or
    /// an option they are built from changes.
    fn refresh_tpo(&mut self) {
        let Some(period) = self.tpo() else {
            self.tpo_profiles = None;
            return;
        };
        let bars: Vec<Candle> = (0..self.total_bars())
            .filter_map(|i| self.bar(i))
            .map(|b| Candle { open_time: b.time, open: b.open, high: b.high, low: b.low, close: b.close, volume: b.volume, quote_volume: None, taker_buy: None })
            .collect();
        if self.tpo_profiles.as_ref().is_some_and(|p| p.fresh(period, &bars, &self.footprint, &self.tpo_settings, &self.tpo_edits)) {
            return;
        }
        let tick = tpo::infer_tick(&bars, self.precision());
        self.tpo_profiles = tpo::build(&bars, period, tick, &self.footprint, &self.tpo_settings, &self.tpo_edits);
    }

    /// The profile under the pointer, by position, while the pointer is over the price pane.
    fn tpo_hovered(&self) -> Option<(usize, usize)> {
        let (x, y) = self.crosshair?;
        let pane = self.panes.first()?;
        let profiles = self.tpo_profiles.as_ref().filter(|_| self.tpo().is_some())?;
        if !(x >= 0.0 && x < pane.plot.w && y >= pane.plot.y && y <= pane.plot.bottom()) {
            return None;
        }
        let bar = self.time.logical(f64::from(x)).round();
        let bar = (bar >= 0.0).then_some(bar as usize)?;
        profiles.at_bar(bar).map(|k| (k, bar))
    }

    fn request_history_if_near_start(&mut self) {
        let Some(first) = self.candles.first().map(|c| c.open_time) else { return };
        if self.history_asked != Some(first) && self.time.visible().0 < HISTORY_MARGIN_BARS {
            self.history_asked = Some(first);
            self.events.push(Event::NeedHistory { before: first });
        }
    }

    /// The last price line's rising and falling colours, as the reader set them, else the theme's:
    /// what a study coloured `bull` or `bear` draws in.
    fn rising_falling(&self) -> (Color, Color) {
        let t = &self.theme;
        let pick = |key, theme: Color| self.styles.of("price", key).color.unwrap_or(theme).with_alpha(255).readable_on(t.background);
        (pick("lastUp", t.bull), pick("lastDown", t.bear))
    }

    /// A study's colour by name: `bull` and `bear` the last price line's, and `bull1f`, `bear1f` a shade of them.
    fn named_color(&self, name: &str) -> Option<Color> {
        let (rising, falling) = self.rising_falling();
        let base = match name.get(..4) {
            Some("bull") => rising,
            Some("bear") => falling,
            _ => return Color::parse(name),
        };
        Some(if name.len() > 4 { base.with_alpha(0x1f) } else { base })
    }

    fn line_color(&self, owner: &str, line: &tradoor_core::studies::StudyLine, study_index: usize, line_index: usize) -> Color {
        self.styles
            .of(owner, line.key)
            .color
            // A script's line named na is drawn in nothing: it is there for its figures.
            .or_else(|| line.rgba.map(|c| self.ink(c)))
            .or_else(|| line.color.and_then(|c| self.named_color(c)))
            .unwrap_or(self.theme.study_palette[(study_index + line_index) % self.theme.study_palette.len()])
    }

    /// The type the reader picked for a line, where it is not the line's own: None draws it as its study has it.
    fn picked_type(&self, owner: &str, line: &tradoor_core::studies::StudyLine) -> Option<PlotType> {
        let own = own_type(line)?;
        self.styles.of(owner, line.key).kind.filter(|k| *k != own)
    }

    /// Whether a line stands as bars on 0, so its pane's range holds 0: a histogram, or a line made
    /// columns or a histogram. Not on the price pane, where 0 would squeeze the candles to nothing.
    fn on_zero(&self, owner: &str, line: &tradoor_core::studies::StudyLine, group: Group) -> bool {
        match self.picked_type(owner, line) {
            Some(k) => k.is_bars() && group != Group::Price,
            None => line.kind == LineType::Histogram,
        }
    }

    /// A fill's row on the Style tab: the plots it shades between.
    fn fill_label(&self, study: &ComputedStudy, fill: &StudyFill) -> String {
        let name = |key: &str| study.lines.iter().find(|l| l.key == key).map_or_else(|| key.to_string(), |l| l.label.clone());
        format!("Fill: {} to {}", name(fill.upper), name(fill.lower))
    }

    /// A fill's colour as it shades now: the reader's, else the script's (its newest bar's, bar by bar).
    fn fill_color(&self, study: &ComputedStudy, fill: &StudyFill) -> Color {
        if let Some(c) = self.styles.of(&study.id, fill.key).color {
            return c;
        }
        let script = match fill.bar_rgba.as_deref() {
            Some(bars) => bars.iter().rev().copied().find(|c| *c != 0).unwrap_or(0),
            None => fill.rgba,
        };
        if script != 0 { self.ink(script).shade() } else { self.named_color(fill.color).unwrap_or(self.theme.text) }
    }

    /// The colour a line's legend value and axis tag are shown in: what it is
    /// drawn in at its last value. A script's line coloured bar by bar takes
    /// that bar's, `upcolor` and `downcolor` the theme's; a histogram with no
    /// colour named is the theme's up or down by the value's sign.
    fn shown_color(&self, owner: &str, line: &tradoor_core::studies::StudyLine, study_index: usize, line_index: usize) -> Color {
        let own = self.styles.of(owner, line.key).color;
        // Its figures in the theme's text where the line itself is drawn in nothing.
        if own.is_none() && line.rgba == Some(0) {
            return self.theme.text;
        }
        let named = line.rgba.filter(|c| *c != 0).is_some() || line.color.is_some();
        if own.is_some() || named {
            return self.line_color(owner, line, study_index, line_index);
        }
        let last = line.values.iter().enumerate().rev().find_map(|(i, v)| v.map(|v| (i, v)));
        if let (Some(bars), Some((i, _))) = (line.bar_rgba.as_deref(), last)
            && let Some(c) = bars.get(i).copied().filter(|c| *c != 0)
        {
            return self.ink(c).with_alpha(255);
        }
        match (line.kind, last) {
            (LineType::Histogram, Some((_, v))) if v >= 0.0 => self.styles.color(owner, "histogram", self.theme.study_up).with_alpha(255),
            (LineType::Histogram, Some(_)) => self.styles.color(owner, "histogramDown", self.theme.study_down).with_alpha(255),
            _ => self.line_color(owner, line, study_index, line_index),
        }
    }

    /// The colour the page gives the chart's own volume at bar `i`, where it does.
    fn volume_rgba(&self, i: usize) -> Option<Color> {
        self.formulas.iter().filter(|s| !self.hidden.contains(&s.id)).filter_map(|s| s.art.as_ref()?.volume_colors.get(i).copied()).filter(|c| *c != 0).last().map(|c| self.ink(c))
    }

    /// A script's colour for candle `i`, where one colours them.
    fn bar_rgba(&self, i: usize) -> Option<Color> {
        self.formulas.iter().filter(|s| !self.hidden.contains(&s.id)).filter_map(|s| s.art.as_ref()?.bar_colors.get(i).copied()).filter(|c| *c != 0).last().map(|c| self.ink(c))
    }

    /// Where a pane is free under its own heading: its top and height; the whole of one too low for both.
    fn under_heading(pane: &PaneView) -> (f32, f32) {
        let head = if pane.plot.h > 48.0 { RIBBON_PX + 1.0 } else { 0.0 };
        (pane.plot.y + head, (pane.plot.h - head).max(0.0))
    }

    /// Whether a pane is filled with colour by name, its height no figure: nothing is written on its scale.
    fn unscaled(&self, group: Group) -> bool {
        self.visible_studies().any(|(_, s)| s.group == group && group != Group::Price && s.art.as_ref().is_some_and(|a| !a.rows.is_empty() || a.ribbon.iter().any(|r| r.row.is_some())))
    }

    /// What a script shades behind its bars, in its own pane (a volume band's, the whole price pane): runs of a colour as one box each.
    fn paint_backgrounds(&self, f: &mut Frame, i0: usize, i1: usize) {
        for study in self.formulas.iter().filter(|s| !self.hidden.contains(&s.id)) {
            let Some(art) = study.art.as_ref() else { continue };
            let Some(pane) = self.panes.iter().find(|p| if art.band { p.group == Group::Price } else { p.group == study.group }) else { continue };
            f.clip(Some(pane.plot));
            let (top, tall) = Self::under_heading(pane);
            let each = tall / art.rows.len().max(1) as f32;
            let rows = art.rows.iter().enumerate().map(|(k, (_, c))| (c, top + each * k as f32, each - 1.0, true));
            for (colours, y, h, exact) in art.backgrounds.iter().map(|c| (c, pane.plot.y, pane.plot.h, false)).chain(rows) {
                let mut i = i0;
                while i <= i1.min(colours.len().saturating_sub(1)) && !colours.is_empty() {
                    let c = colours[i];
                    let mut j = i;
                    while j < i1.min(colours.len() - 1) && colours[j + 1] == c {
                        j += 1;
                    }
                    if c != 0 {
                        let (x0, x1) = (self.time.edge_x(i as f64) as f32, self.time.edge_x(j as f64 + 1.0) as f32);
                        f.rect(x0, y, x1 - x0, h, if exact { self.ink(c) } else { self.ink(c).shade() });
                    }
                    i = j + 1;
                }
            }
        }
    }

    /// A script's shapes and table, in its pane: lines, boxes, then labels over them, then the table over all.
    fn paint_art(&self, f: &mut Frame, pane: &PaneView, art: &tradoor_core::studies::FormulaArt) {
        let t = &self.theme;
        // A place counted from the right edge (`rightedge`) is worked out here, so it holds as the chart is zoomed.
        let x = |l: f64| if l > FROM_EDGE { (self.time.width - (RIGHT_EDGE - l) * self.time.bar_spacing) as f32 } else { self.time.x(l) as f32 };
        // As a place is counted from the right edge, a height can be from the pane's top or foot, in pixels.
        let y = |p: f64| if p >= FROM_TOP { pane.plot.y + (p - FROM_TOP) as f32 } else if p <= -FROM_TOP { pane.plot.bottom() + (p + FROM_TOP) as f32 } else { pane.scale.y(p) as f32 };
        let newest = self.candles.len() as f64 - 1.0;
        // Each stretch as wide as its time, its words in the middle of what is in view of it.
        let ribbon = |f: &mut Frame, r: &tradoor_core::studies::ArtRibbon, y: f32, h: f32| {
            let (x0, x1) = (x(r.from).max(pane.plot.x), x(r.to).min(pane.plot.right()));
            if x1 <= x0 {
                return;
            }
            f.rect(x0, y, x1 - x0, h, self.ink(r.fill));
            let size = t.font_px * 0.95;
            if let Some(text) = r.texts.iter().find(|s| glyphs::cells(s) * self.char_width * size / t.font_px + 8.0 <= x1 - x0) {
                let ink = if r.text_color != 0 { self.ink(r.text_color) } else { self.ink(r.fill).over(t.background).ink() };
                f.text((x0 + x1) / 2.0, y + h / 2.0, text.clone(), ink, Align::Center, Baseline::Middle, size, None, Some(pane.plot));
            }
        };
        // Those as high as the pane go under all else in it.
        let (head, tall) = Self::under_heading(pane);
        for r in &art.ribbon {
            let Some((k, of)) = r.row else { continue };
            let each = tall / f32::from(of);
            ribbon(f, r, head + each * f32::from(k), if of > 1 { each - 1.0 } else { each });
        }
        for b in &art.boxes {
            let (x0, x1, y0, y1) = (x(b.x1).min(x(b.x2)), x(b.x1).max(x(b.x2)), y(b.y1).min(y(b.y2)), y(b.y1).max(y(b.y2)));
            if b.fill != 0 {
                f.rect(x0, y0, x1 - x0, y1 - y0, self.ink(b.fill));
            }
            if b.border != 0 {
                f.stroke_rect(x0, y0, x1 - x0, y1 - y0, b.width, self.ink(b.border));
            }
        }
        for l in &art.lines {
            if l.color == 0 {
                continue;
            }
            let (mut a, mut b) = ((x(l.x1), y(l.y1)), (x(l.x2), y(l.y2)));
            // Extended to past the pane's edge, along its own direction.
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = (dx * dx + dy * dy).sqrt();
            if l.extend != 0 && len > 0.0 {
                let far = (pane.plot.w + pane.plot.h) * 2.0 / len;
                if l.extend & 1 != 0 {
                    a = (a.0 - dx * far, a.1 - dy * far);
                }
                if l.extend & 2 != 0 {
                    b = (b.0 + dx * far, b.1 + dy * far);
                }
            }
            let color = self.ink(l.color);
            match l.style {
                1 => f.dashed_line(a.0, a.1, b.0, b.1, l.width, color, 6.0, 4.0),
                2 => f.dashed_line(a.0, a.1, b.0, b.1, l.width, color, l.width.max(1.5), 3.0),
                _ => f.line(a.0, a.1, b.0, b.1, l.width, color),
            }
        }
        for r in art.ribbon.iter().filter(|r| r.row.is_none()) {
            ribbon(f, r, pane.plot.y, RIBBON_PX);
        }
        // A row's name at its newest end, on the pane's own ground.
        for (k, (name, _)) in art.rows.iter().enumerate() {
            let each = tall / art.rows.len() as f32;
            let size = t.font_px * 0.85;
            let w = glyphs::cells(name) * self.char_width * size / t.font_px + 8.0;
            if each >= size + 2.0 && !name.is_empty() {
                let (left, y) = (pane.plot.right() - w - 2.0, head + each * (k as f32 + 0.5) - 0.5);
                f.rect(left, y - size * 0.65, w, size * 1.3, t.background.with_alpha(215));
                f.text(left + w / 2.0, y, name.clone(), t.text, Align::Center, Baseline::Middle, size, None, Some(pane.plot));
            }
        }
        // `clipspikes`: a point past the scale stands at its edge, where its bar is cut.
        let span = (pane.scale.untransform(pane.scale.range.0), pane.scale.untransform(pane.scale.range.1));
        let pin = |p: f64| if art.clip && !pane.scale.invert && p.abs() < FROM_TOP { p.clamp(span.0, span.1) } else { p };
        // Labels above or under a point already drawn, so the next keeps off them.
        let mut taken: Vec<(f32, f32, f32, f32)> = Vec::new();
        // Those under or over a bar on the price chart are `bar_marks`'.
        for l in art.labels.iter().filter(|l| l.place < 5) {
            let size = t.font_px * [0.8, 0.9, 1.0, 1.25][usize::from(l.size.min(3))];
            let lines: Vec<&str> = l.text.split('\n').collect();
            let widest = lines.iter().map(|s| glyphs::cells(s)).fold(0.0, f32::max);
            let (pad_x, pad_y, gap, leading) = (5.0, 3.0, 7.0, size * 1.3);
            let (w, h) = (widest * self.char_width * size / t.font_px + pad_x * 2.0, lines.len() as f32 * leading + pad_y * 2.0);
            let (px, py) = (x(l.x), y(pin(l.y)));
            let (mut left, mut top) = match l.place {
                0 => (px - w / 2.0, py - gap - h),
                1 => (px - w / 2.0, py + gap),
                2 => (px - gap - w, py - h / 2.0),
                3 => (px + gap, py - h / 2.0),
                _ => (px - w / 2.0, py - h / 2.0),
            };
            // Kept whole in the pane, moved along: one at a bar in view, and one at the newest bar or
            // past it, which would run off the right edge (the chart keeps little room after its bars).
            let plot = pane.plot;
            let ahead = l.x >= newest;
            let was = left;
            if (ahead || (px >= plot.x && px <= plot.x + plot.w)) && w + 4.0 < plot.w {
                left = left.min(plot.x + plot.w - w - 2.0).max(plot.x + 2.0);
            }
            let moved = left != was;
            let natural = top;
            let mut held = false;
            let mut shifted = false;
            if l.place <= 1 && px + w / 2.0 >= plot.x && px - w / 2.0 <= plot.right() {
                // In a `clipspikes` pane, whole inside it; one that reaches into the strip along its top
                // (over a cut bar, or a bar nearly as tall) stands in the strip, clear of the bars' tops.
                if art.clip && h + 2.0 < plot.h {
                    if l.place == 0 && top < pane.scale.y(span.1) as f32 && pane.scale.y(span.1) as f32 >= plot.y + h + 2.0 {
                        top = plot.y + 1.0;
                    }
                    top = top.within(plot.y + 1.0, plot.bottom() - h - 1.0);
                    held = top != natural;
                }
                let at = (left, top);
                (left, top) = keep_off(&taken, (left, top, w, h), l.place == 0, held, plot);
                shifted = (left, top) != at;
                taken.push((left, top, w, h));
            }
            // Its point still under (or over) it where it was not moved off it: the pointer is drawn.
            let lifted = shifted || if l.place == 0 { top + h > py - 2.0 } else { top < py + 2.0 };
            let boxed = !l.plain && l.color != 0;
            if boxed {
                let fill = self.ink(l.color);
                // Moved over the bars, it keeps them from showing through its words.
                if (shifted || held) && art.clip {
                    f.rect(left, top, w, h, t.background.with_alpha(220));
                }
                f.rect(left, top, w, h, fill);
                // A point from the box to its price, while the box stands where it points from.
                match l.place {
                    0 if !lifted => f.triangle((px - 4.0, top + h), (px + 4.0, top + h), (px, py - 2.0), fill),
                    1 if !lifted => f.triangle((px - 4.0, top), (px + 4.0, top), (px, py + 2.0), fill),
                    2 if !moved => f.triangle((left + w, py - 4.0), (left + w, py + 4.0), (px - 2.0, py), fill),
                    3 if !moved => f.triangle((left, py - 4.0), (left, py + 4.0), (px + 2.0, py), fill),
                    _ => {}
                }
            }
            let ink = if l.text_color != 0 {
                self.ink(l.text_color)
            } else if boxed {
                self.ink(l.color).ink()
            } else if l.color != 0 {
                self.ink(l.color)
            } else {
                t.text
            };
            for (k, line) in lines.iter().enumerate() {
                f.text(left + w / 2.0, top + pad_y + leading * (k as f32 + 0.5), (*line).to_string(), ink, Align::Center, Baseline::Middle, size, None, Some(pane.plot));
            }
        }
        // Words that fit their stretch and stand clear of the labels, on the pane's own ground: the rest are left out.
        for n in &art.notes {
            let (x0, x1) = (x(n.from).max(pane.plot.x), x(n.to).min(pane.plot.right()));
            let size = t.font_px * NOTE_SIZE;
            let wide = |s: &String| glyphs::cells(s) * self.char_width * size / t.font_px + 6.0;
            let Some(text) = n.texts.iter().find(|s| wide(s) <= x1 - x0) else { continue };
            let (w, h) = (wide(text), size * 1.3 + 2.0);
            let left = (x0 + x1 - w) / 2.0;
            let top = (if n.above { y(n.y) - h - 2.0 } else { y(n.y) + 2.0 }).within(pane.plot.y + 1.0, (pane.plot.bottom() - h - 1.0).max(pane.plot.y + 1.0));
            if taken.iter().any(|(ol, ot, ow, oh)| left < ol + ow && *ol < left + w && top < ot + oh && *ot < top + h) {
                continue;
            }
            taken.push((left, top, w, h));
            f.rect(left, top, w, h, t.background.with_alpha(215));
            f.text(left + w / 2.0, top + h / 2.0, text.clone(), self.ink(n.color), Align::Center, Baseline::Middle, size, None, Some(pane.plot));
        }
        // A volume band's table stands on the price pane, as its backgrounds lie there.
        let home = if art.band { self.panes[0] } else { *pane };
        if let Some(TableBox { left, top, widths, row_h, size }) = self.table_box(&home, art) {
            let plot = home.plot;
            f.clip(Some(plot));
            let tw = widths.iter().sum::<f32>();
            let rows = art.cells.iter().map(|c| usize::from(c.row) + 1).max().unwrap_or(0);
            f.rect(left, top, tw, rows as f32 * row_h, t.label_background.with_alpha(230));
            for c in &art.cells {
                let cx = left + widths[..usize::from(c.col)].iter().sum::<f32>();
                let cy = top + f32::from(c.row) * row_h;
                let w = widths[usize::from(c.col)];
                if c.background != 0 {
                    f.rect(cx, cy, w, row_h, self.ink(c.background));
                }
                let ink = if c.color != 0 { self.ink(c.color) } else if c.background != 0 { self.ink(c.background).over(t.label_background).ink() } else { t.text };
                f.text(cx + 7.0, cy + row_h / 2.0, c.text.clone(), ink, Align::Left, Baseline::Middle, size, None, Some(plot));
            }
            f.clip(Some(pane.plot));
        }
    }

    /// Whether the page puts its pane buttons (`.pane-tools`, web) at this pane's top right:
    /// every pane of its own under the candles, and the price pane once there is one.
    /// A strip inside the price pane has none.
    fn has_pane_tools(&self, pane: &PaneView) -> bool {
        let first = self.panes.first().is_some_and(|p| p.group == pane.group);
        !pane.over && (!first || self.panes.iter().any(|p| !p.over && p.group != pane.group))
    }

    /// Where a script's table stands on its pane, and its columns: `None` with no table or no cells.
    /// A table at the top whose right edge reaches the pane buttons' corner starts under
    /// their row, so they never cover its text (Trend Strength's state, DPZ's figures).
    fn table_box(&self, pane: &PaneView, art: &tradoor_core::studies::FormulaArt) -> Option<TableBox> {
        let (down, across) = art.table?;
        if art.cells.is_empty() {
            return None;
        }
        let t = &self.theme;
        let size = t.font_px - 1.0;
        let cols = art.cells.iter().map(|c| usize::from(c.col) + 1).max().unwrap_or(0);
        let rows = art.cells.iter().map(|c| usize::from(c.row) + 1).max().unwrap_or(0);
        let mut widths = vec![0f32; cols];
        for c in &art.cells {
            let w = glyphs::cells(&c.text) * self.char_width * size / t.font_px + 14.0;
            widths[usize::from(c.col)] = widths[usize::from(c.col)].max(w);
        }
        let (row_h, margin) = (size * 1.6, 8.0);
        let (tw, th) = (widths.iter().sum::<f32>(), rows as f32 * row_h);
        let plot = pane.plot;
        let left = match across {
            0 => plot.x + margin,
            1 => plot.x + (plot.w - tw) / 2.0,
            _ => plot.right() - tw - margin,
        };
        let under_tools = left + tw > plot.right() - PANE_TOOLS_WIDTH && self.has_pane_tools(pane);
        let top = match down {
            0 if under_tools => plot.y + PANE_TOOLS_ROW,
            0 => plot.y + margin,
            1 => plot.y + (plot.h - th) / 2.0,
            _ => plot.bottom() - th - margin,
        };
        Some(TableBox { left, top, widths, row_h, size })
    }

    /// The bottom of the lowest script table at the price pane's top right, where the
    /// page's info box must start below it; `None` with no table there.
    fn price_table_bottom(&self) -> Option<f32> {
        let pane = self.panes.first()?;
        self.visible_studies()
            .filter_map(|(_, s)| Some((self.pane_group(s), s.art.as_ref()?)))
            .filter(|(g, art)| *g == pane.group || art.band)
            .map(|(_, art)| art)
            .filter(|art| matches!(art.table, Some((0, 2))))
            .filter_map(|art| {
                let b = self.table_box(pane, art)?;
                let rows = art.cells.iter().map(|c| usize::from(c.row) + 1).max().unwrap_or(0);
                Some(b.top + rows as f32 * b.row_h)
            })
            .reduce(f32::max)
    }

    /// A line coloured bar by bar: each stretch in the colour of the bar it ends at.
    #[allow(clippy::too_many_arguments)]
    fn paint_coloured(&self, f: &mut Frame, scale: &PriceScale, values: &[Option<f64>], colours: &[u32], i0: usize, i1: usize, width: f32, pattern: Pattern) {
        let end = i1.min(values.len().saturating_sub(1));
        let mut prev: Option<(f32, f32)> = None;
        for i in i0..=end {
            let Some(v) = values[i] else {
                prev = None;
                continue;
            };
            let p = (self.time.x(i as f64) as f32, scale.y(v) as f32);
            let c = colours.get(i).copied().unwrap_or(0);
            if let Some(a) = prev
                && c != 0
            {
                stroke(f, &[a, p], width, self.ink(c), pattern);
            }
            prev = Some(p);
        }
    }

    /// A script's colour bar by bar: `upcolor` and `downcolor` (1 and 2) are the theme's own,
    /// `themetext` (3) its text and `theme1` to `theme6` (4 to 9) its study colours.
    /// From 10 the theme's indicator colours, each with the opacity `alpha(…)` gave it (`tradoor_core::studies::theme_ink`).
    fn ink(&self, c: u32) -> Color {
        match tradoor_core::studies::ink_of(c) {
            Some((id, alpha)) => self.theme.ink_by_id(id).faded(alpha as u8),
            None => Color::rgba(c),
        }
    }

    fn paint(&self, f: &mut Frame, now: i64) {
        let t = &self.theme;
        let n = self.total_bars();
        let (i0, i1) = self.visible_indices(1.0);
        let (from, to) = self.time.visible();
        let price = self.panes[0];
        let plot_w = price.plot.w;
        let avail = self.time_axis_top();

        // The time axis's labels, where they fall: a grid's upright lines stand on them too.
        let tpo = self.tpo().is_some() && self.tpo_profiles.is_some();
        let mut candidates = Vec::new();
        for i in (i0..=i1).filter(|_| !tpo) {
            let Some(b) = self.bar(i) else { continue };
            let x = self.time.x(i as f64) as f32;
            if (0.0..plot_w).contains(&x) {
                let prev = i.checked_sub(1).and_then(|j| self.bar(j)).map(|pb| self.shown_time(pb.time));
                let shown = self.shown_time(b.time);
                candidates.push((ticks::boundary_weight(prev, shown), x, shown));
            }
        }
        // On past the last bar to the scale, in the timeframe's steps: the axis and the grid run on into the room there.
        if let Some(last) = self.bar(n.saturating_sub(1)).filter(|_| !tpo) {
            let (mut t, mut i) = (last.time, n);
            loop {
                let x = self.time.x(i as f64) as f32;
                let next = self.next_open(t);
                if x >= plot_w || next <= t {
                    break;
                }
                if x >= 0.0 {
                    let (prev, shown) = (self.shown_time(t), self.shown_time(next));
                    candidates.push((ticks::boundary_weight(Some(prev), shown), x, shown));
                }
                (t, i) = (next, i + 1);
            }
        }
        let time_marks = ticks::pick_time_labels(&candidates, self.char_width * 6.0 + 22.0);

        // ---- the grid, under everything, where the chart asks for one: a line at each price and time label
        let grid = self.styles.of("chart", "grid");
        if grid.width.is_some() && !grid.off {
            let color = grid.color.unwrap_or(t.border);
            // Which lines: 0 both, 1 the level ones alone, 2 the upright ones alone.
            let axes = self.styles.number("chart", "gridAxes", 0.0);
            for pane in self.panes.iter().filter(|p| !p.over && axes != 2.0) {
                f.clip(Some(pane.plot));
                for v in self.axis_ticks(pane) {
                    f.hline(0.0, plot_w, pane.scale.y(v) as f32, 1.0, color);
                }
            }
            f.clip(None);
            for (x, _) in time_marks.iter().filter(|_| axes != 1.0) {
                f.vline(*x, 0.0, avail, 1.0, color);
            }
        }

        // ---- guides under everything in the lower panes
        let guides = self.styles.of("pct", "guides");
        for pane in self.panes.iter().filter(|p| matches!(p.group, Group::Pct | Group::Stoch) && !guides.off) {
            f.clip(Some(pane.plot));
            for level in [self.styles.number("pct", "lower", 20.0), self.styles.number("pct", "upper", 80.0)] {
                let y = pane.scale.y(level) as f32;
                f.dashed_line(0.0, y, plot_w, y, guides.width.unwrap_or(1.0), guides.color.unwrap_or(t.border), 4.0, 4.0);
            }
        }

        // ---- price pane: the ribbon under the candles, volume at the foot, and
        // the mark over the volume — the bars sit where it does and would bury it
        f.clip(Some(price.plot));
        let foot = !tpo && self.footprint_drawn();
        let mut tpo_tags = Vec::new();
        if let (true, Some(profiles)) = (tpo, self.tpo_profiles.as_ref()) {
            let bars: Vec<Candle> = (0..n).filter_map(|i| self.bar(i)).map(|b| Candle { open_time: b.time, open: b.open, high: b.high, low: b.low, close: b.close, volume: b.volume, quote_volume: None, taker_buy: None }).collect();
            let edge_x = |e: f64| self.time.edge_x(e) as f32;
            let y = |p: f64| price.scale.y(p) as f32;
            let hovered = self.tpo_hovered().filter(|_| self.tool.is_none() && matches!(self.drag, Drag::None)).map(|(k, _)| k);
            let view = tpo::View { plot: price.plot, column: self.time.bar_spacing as f32, char_width: self.char_width, theme: t, edge_x: &edge_x, y: &y, bars: &bars, hovered, decimals: self.precision() };
            tpo_tags = tpo::paint(f, &view, profiles, &self.tpo_settings);
        }
        let ribbon_style = |bullish: bool| self.styles.of("ribbon", if bullish { "bull" } else { "bear" });
        self.paint_backgrounds(f, i0, i1);
        f.clip(Some(price.plot));
        if !tpo && !foot && !self.hidden.contains("ribbon") {
            for run in self.ribbon.iter().filter(|run| !ribbon_style(run.bullish).off) {
                let pts = visible_slice(&run.points, from - 1.0, to + 1.0);
                if pts.len() < 2 {
                    continue;
                }
                let upper: Vec<(f32, f32)> = pts.iter().map(|p| (self.time.x(p.logical) as f32, price.scale.y(p.fast) as f32)).collect();
                let lower: Vec<(f32, f32)> = pts.iter().map(|p| (self.time.x(p.logical) as f32, price.scale.y(p.slow) as f32)).collect();
                let color = if run.bullish { t.ribbon_fast } else { t.ribbon_slow };
                f.band(&upper, &lower, ribbon_style(run.bullish).color.unwrap_or(color.with_alpha(t.ribbon_fill_alpha)));
            }
        }
        let dpr = f.dpr;
        let (body_dev, wick) = candle_widths(self.time.bar_spacing, dpr);
        let body = body_dev / dpr;
        // A script's volume band (Pocket Pivot Volume) stands where these bars would: they give way to it.
        let banded = self.visible_studies().any(|(_, s)| s.art.as_ref().is_some_and(|a| a.band));
        if !tpo && !foot && !self.hidden.contains("volume") && !banded {
            let seen: Vec<f64> = (i0..=i1).filter_map(|i| self.bar(i)).map(|b| b.volume).collect();
            // Coloured by the page, every bar is there to be read: one of 30 × the usual is cut, as a script's `clipspikes`.
            let coloured = self.formulas.iter().any(|s| !self.hidden.contains(&s.id) && s.art.as_ref().is_some_and(|a| !a.volume_colors.is_empty()));
            let max_vol = if coloured { spike_cut(&seen).unwrap_or(0.0) } else { seen.iter().copied().fold(0.0, f64::max) };
            if max_vol > 0.0 {
                let share = self.volume_share();
                // Standing on the overlays, where a script lies along the foot.
                let floor = price.plot.bottom() - price.plot.h * self.overlays().iter().map(|o| o.1).sum::<f32>();
                let (top, h) = (floor - price.plot.h * share, price.plot.h * share);
                let (up, down) = (self.styles.color("volume", "up", t.study_up.with_alpha(t.volume_alpha)), self.styles.color("volume", "down", t.study_down.with_alpha(t.volume_alpha)));
                // Drawn as another type where the reader picked one: each bar in its up or down colour still, whole
                // for a line (a faint line is lost among the candles), as it is for bars.
                let picked = self.styles.of("volume", "bars");
                let column = self.column(dpr);
                let by_volume = picked.kind.filter(|k| *k == PlotType::VolumeColumns).and_then(|_| self.volume_columns(i0, i1, dpr)).or_else(|| self.slot_columns(i0, i1, dpr));
                {
                    let ty = picked.kind.unwrap_or(PlotType::Columns);
                    let values: Vec<Option<f64>> = (0..=i1).map(|i| self.bar(i).map(|b| b.volume)).collect();
                    let ink = |i: usize, _: f64| {
                        let b = self.bar(i)?;
                        if let Some(c) = self.volume_rgba(i) {
                            return Some(c);
                        }
                        let c = if b.close >= b.open { up } else { down };
                        Some(if ty.is_bars() { c } else { c.with_alpha(255) })
                    };
                    let (x, y, turned) = (|i: usize| self.time.x(i as f64) as f32, |v: f64| top + h * (1.0 - (v / max_vol) as f32), |_: usize| false);
                    let plotting = crate::plots::Plotting { x: &x, y: &y, ink: &ink, turned: &turned, base: floor, column, by_volume: by_volume.as_deref(), apart: self.spaced(), ground: t.background, width: picked.width.unwrap_or(1.5), pattern: picked.pattern.unwrap_or(Pattern::Solid), cut: coloured.then_some((0.0, max_vol)) };
                    crate::plots::paint(f, ty, &values, i0, i1, &plotting);
                }
            }
        }
        // A line through the closes in place of the candles, where the chart asks for one.
        let line = self.styles.of("price", "line");
        let as_line = !tpo && !foot && line.width.is_some() && !line.off;
        let mut closes = Vec::new();
        // The candles' parts as the chart's settings have them: a body, borders and wicks each with
        // their up and down colours, any of them off; up against the bar before, where asked.
        let part = |key: &str| self.styles.of("price", key);
        let (body_style, wick_up, wick_down, border_up, border_down) = (part("body"), part("wickUp"), part("wickDown"), part("borderUp"), part("borderDown"));
        let by_previous = self.styles.number("price", "prev", 0.0) == 1.0;
        // Their colours whole rather than a little faint: on white, faint is washed out.
        let solid = self.styles.number("price", "solid", 0.0) == 1.0;
        // Hollow: rising candles drawn as their outline alone, falling ones filled.
        let hollow = self.styles.number("price", "hollow", 0.0) == 1.0;
        // What the line goes through: 0 the closes, 1 opens, 2 highs, 3 lows, 4 (H+L)/2, 5 (H+L+C)/3, 6 (O+H+L+C)/4.
        let source = self.styles.number("price", "lineSource", 0.0);
        let bordered = border_up.width.is_some() && !border_up.off;
        // Volume candles: each body as wide as its bar's volume against a typical one (`price/volBody`), over
        // the visible bars or (`volRef`) the last N; `volSize` (%) sizes them all, `volExag` (%) spreads them. None: plain candles.
        // Side by side, each fills its slot as a plain candle does.
        let apart = !as_line && self.spaced();
        let vol_widths = apart.then(|| (i0..=i1).map(|i| candle_widths(self.time.slot(i), dpr).0).collect()).or_else(|| (!as_line && !tpo && !foot && body_dev >= 2.0 && self.styles.number("price", "volBody", 0.0) == 1.0)
            .then(|| {
                let reference = volume_candles::Reference::from_style(self.styles.number("price", "volRef", 0.0));
                let exaggeration = self.exaggeration();
                let size = self.styles.number("price", "volSize", 100.0).within(50.0, 200.0) / 100.0;
                let sizing = volume_candles::Sizing { slot: self.time.bar_spacing as f32 * dpr, plain: body_dev, size, exaggeration };
                volume_candles::widths(i0, i1, sizing, reference, |i| self.bar(i).map(|b| b.volume))
            })
            .flatten());
        // Bars in place of the candles (`price/bars`): each its open's tick left out where asked (`barHlc`), as thick
        // as its volume where asked (`barVol`), by the reference, size and exaggeration volume candles have.
        let as_bars = !as_line && !tpo && !foot && self.styles.number("price", "bars", 0.0) == 1.0;
        let hlc = self.styles.number("price", "barHlc", 0.0) == 1.0;
        let bar_times = (as_bars && self.styles.number("price", "barVol", 0.0) == 1.0)
            .then(|| ohlc_bars::times(i0, i1, volume_candles::Reference::from_style(self.styles.number("price", "volRef", 0.0)), |i| self.bar(i).map(|b| b.volume)))
            .flatten();
        let bar_size = self.styles.number("price", "volSize", 100.0).within(50.0, 200.0) / 100.0;
        let bar_exag = self.exaggeration();
        // A bar past each edge too, so the line runs off the plot rather than stopping short of it.
        // Volume candles go widest first: a heavy one lies behind the neighbours it reaches over.
        let drawn: Vec<usize> = match &vol_widths {
            Some(w) if !apart => volume_candles::order(w).into_iter().map(|k| i0 + k).collect(),
            None if tpo || foot => Vec::new(),
            _ => (i0.saturating_sub(usize::from(as_line))..=i1 + usize::from(as_line)).collect(),
        };
        // The bodies wider than their slot so far: middle, half width, top, bottom.
        let mut wide: Vec<[f32; 4]> = Vec::new();
        for i in drawn {
            let Some(b) = self.bar(i) else { continue };
            let s = &price.scale;
            let x = f.snap(self.time.x(i as f64) as f32);
            if as_line {
                let v = match source as i32 {
                    1 => b.open,
                    2 => b.high,
                    3 => b.low,
                    4 => (b.high + b.low) / 2.0,
                    5 => (b.high + b.low + b.close) / 3.0,
                    6 => (b.open + b.high + b.low + b.close) / 4.0,
                    _ => b.close,
                };
                closes.push((x, s.y(v) as f32));
                continue;
            }
            // The bar before a forming one is the newest closed: either way, a candle held.
            let before = if by_previous { i.checked_sub(1).and_then(|j| self.candles.get(j)) } else { None };
            let up = b.close >= before.map_or(b.open, |p| p.close);
            let base = self.bar_rgba(i).unwrap_or(if up { t.bull } else { t.bear });
            // The forming one as whole as the rest: the last on the right says enough.
            let alpha = if solid { 0xff } else { t.candle_alpha };
            let fill = base.with_alpha(alpha);
            let tone = |up_style: PlotStyle, down_style: PlotStyle| if up { up_style } else { down_style }.color.map_or(fill, |c| c.with_alpha(alpha));
            let wick_color = tone(wick_up, wick_down);
            let (yh, yl, yo, yc) = (s.y(b.high) as f32, s.y(b.low) as f32, s.y(b.open) as f32, s.y(b.close) as f32);
            // On an inverted scale the high lies below the low: the wicks run from the body's ends either way.
            let (yh, yl) = (yh.min(yl), yh.max(yl));
            let (top, bottom) = (yo.min(yc), yo.max(yc));
            if as_bars {
                let volume = bar_times.as_ref().and_then(|v| v.get(i.wrapping_sub(i0))).map(|v| (*v, bar_size, bar_exag));
                let shape = ohlc_bars::shape(self.time.bar_spacing as f32 * dpr, wick * dpr, volume);
                let (stem, reach, tick) = (shape.stem / dpr, shape.reach / dpr, shape.tick / dpr);
                // Strokes and no fill: readable on the chart whatever the candles' colours.
                let ink = fill.readable_on(t.background);
                let left = f.across(x, stem).0;
                f.crisp_rect(left, yh, stem, (yl - yh).max(1.0 / dpr), ink);
                // A tick at the bar's end stays within it.
                let at = |y: f32| (y - tick / 2.0).max(yh).min((yl - tick).max(yh));
                if reach > stem / 2.0 {
                    // Whole pixels, the same either side of the stem.
                    let arm = ((reach - stem / 2.0) * dpr).round() / dpr;
                    if !hlc {
                        f.crisp_rect(left - arm, at(yo), arm, tick, ink);
                    }
                    f.crisp_rect(left + stem, at(yc), arm, tick, ink);
                }
                continue;
            }
            let own = vol_widths.as_ref().and_then(|w| w.get(i.wrapping_sub(i0)).copied());
            if own.unwrap_or(body_dev) < 2.0 {
                // Too thin for a body: one line, in the outline's colour or the wick's where the
                // candles have them, and readable on the chart: white candles on white vanished.
                let thin = if bordered { tone(border_up, border_down) } else if !wick_up.off { wick_color } else { fill };
                f.vline(x, yh, yl, wick, thin.readable_on(t.background));
                continue;
            }
            let h = (bottom - top).max(1.0 / dpr);
            let (body, wick) = matched(own.unwrap_or(body_dev), (wick * dpr).round());
            let (body, wick) = (body / dpr, wick / dpr);
            let left = f.across(x, body).0;
            // Over a heavy neighbour's body, a candle keeps a hair of background round it: two of one colour still read as two.
            for [wx, half, wt, wb] in &wide {
                for (reach, from, to) in [(wick / 2.0, yh, yl), (body / 2.0, top, top + h)] {
                    let (l, r) = ((x - reach - 1.0).max(wx - half), (x + reach + 1.0).min(wx + half));
                    let (a, z) = ((from - 1.0).max(*wt), (to + 1.0).min(*wb));
                    if r > l && z > a {
                        f.rect(l, a, r - l, z - a, t.background);
                    }
                }
            }
            if vol_widths.is_some() && !apart && body > self.time.bar_spacing as f32 {
                wide.push([x, body / 2.0, top, top + h]);
            }
            if !wick_up.off {
                if top - yh > 0.0 {
                    f.vline(x, yh, top, wick, wick_color);
                }
                if yl - bottom > 0.0 {
                    f.vline(x, bottom, yl, wick, wick_color);
                }
            }
            let open = hollow && up;
            if !body_style.off && !open {
                f.crisp_rect(left, top, body, h, fill);
            }
            if bordered || open {
                f.inner_rect(left, top, body, h, 1.0 / dpr, if bordered { tone(border_up, border_down) } else { base });
            }
        }
        let line_color = line.color.unwrap_or(Color::hex(0x2962ff));
        // An area: the line's colour, faint, filled down to the foot of the pane.
        let area = self.styles.of("price", "area");
        if as_line && area.width.is_some() && !area.off {
            let shade = area.color.unwrap_or(line_color).with_alpha(0x38);
            let foot = price.plot.bottom();
            for w in closes.windows(2) {
                let ((x0, y0), (x1, y1)) = (w[0], w[1]);
                f.triangle((x0, y0), (x1, y1), (x0, foot), shade);
                f.triangle((x1, y1), (x1, foot), (x0, foot), shade);
            }
        }
        f.polyline(&closes, line.width.unwrap_or(2.0), line_color);
        if foot {
            // A thin candle at the left of every slot, the cells beside it: a
            // bar the server never recorded still says where it went.
            for i in i0..=i1 {
                let Some(b) = self.bar(i) else { continue };
                let s = footprint::slot(self.time.x(i as f64) as f32, self.time.bar_spacing as f32);
                if s.candle_width <= 0.0 {
                    continue;
                }
                let sc = &price.scale;
                let color = if b.close >= b.open { t.bull } else { t.bear };
                let (yh, yl, yo, yc) = (sc.y(b.high) as f32, sc.y(b.low) as f32, sc.y(b.open) as f32, sc.y(b.close) as f32);
                let x = f.snap(s.candle);
                f.vline(x, yh, yl, 1.0, color);
                f.crisp_rect(x - s.candle_width / 2.0, yo.min(yc), s.candle_width, (yo - yc).abs().max(1.0), color);
            }
            let x = |l: f64| self.time.x(l) as f32;
            let y = |p: f64| price.scale.y(p) as f32;
            let view = footprint::View { plot: price.plot, bar_spacing: self.time.bar_spacing as f32, table: self.footprint_table(price.plot.h), char_width: self.char_width, theme: t, x: &x, y: &y };
            // Each column at the place its own time sits, so a minute the
            // server never recorded leaves a gap rather than shifting the rest.
            let newest = self.newest_time();
            let placed: Vec<(f64, &footprint::Bar)> =
                self.footprint.iter().filter(|bar| bar.time <= newest).filter_map(|bar| self.logical_of(bar.time as f64).map(|l| (l, bar))).collect();
            footprint::paint(f, &view, &placed, self.footprint_options, self.footprint_step(&price));
            // Its top edge lights up when it is about to be taken, or is held.
            if let Some(top) = self.table_top().filter(|_| matches!(self.drag, Drag::Table { .. }) || self.crosshair.is_some_and(|(x, y)| x < price.plot.w && self.tool.is_none() && self.on_table_edge(y))) {
                f.hline(price.plot.x, price.plot.right(), top, 1.0, t.text.with_alpha(170));
            }
        }
        // The long EMA is worked out still, for what reads it, but no longer drawn: an EMA study of 200 is.

        // ---- studies, each in its pane
        // Scripts' marks by the bars, then his own trades, which stand over all words.
        let marks = self.bar_marks(&price);
        let (scripts, own) = marks.split_at(marks.partition_point(|m| m.trade.is_none()));
        let mut marked = false;
        for (index, study) in self.visible_studies() {
            let Some(pane) = self.panes.iter().find(|p| p.group == self.pane_group(study)) else { continue };
            f.clip(Some(pane.plot));
            if study.kind == StudyKind::Cvd {
                let zero = self.styles.of(&study.id, "zero");
                if !zero.off {
                    let y = pane.scale.y(0.0) as f32;
                    let ink = zero.color.unwrap_or(self.theme.text.with_alpha(0x66));
                    let width = zero.width.unwrap_or(1.0);
                    match zero.pattern.unwrap_or(Pattern::Dashed) {
                        Pattern::Solid => f.hline(0.0, pane.plot.w, y, width, ink),
                        Pattern::Dashed => f.dashed_line(0.0, y, pane.plot.w, y, width, ink, 4.0, 4.0),
                        Pattern::Dotted => f.dashed_line(0.0, y, pane.plot.w, y, width, ink, 1.0, 3.0),
                    }
                }
            }
            self.paint_study_candles(f, &pane.scale, &study.candles, i0, i1, body, &study.id, study.art.as_deref());
            // A line can run past the last bar: to what is on screen, not to the bars.
            let far = (to.ceil() + 1.0).max(0.0) as usize;
            for fill in &study.fills {
                self.paint_fill(f, &pane.scale, study, fill, i0, far);
            }
            self.paint_boxes(f, &pane, study);
            if study.kind == StudyKind::VisibleProfile {
                self.paint_visible_profile(f, &pane, study);
            }
            if study.kind == StudyKind::LiqLevels {
                self.paint_liq_levels(f, &pane, study);
            }
            let mut tags = Vec::new();
            for (li, line) in study.lines.iter().enumerate() {
                let own = self.styles.of(&study.id, line.key);
                // Drawn as the reader picked: a line as columns, a histogram as a line.
                if let Some(ty) = self.picked_type(&study.id, line).filter(|_| !own.off) {
                    self.paint_typed(f, pane, study, line, (index, li), ty, (i0, far));
                    continue;
                }
                match (line.kind, line.style) {
                    _ if own.off => {}
                    (LineType::Histogram, _) => {
                        // A formula's histogram in the colour it names, or bar by bar; else above zero and below in the theme's.
                        // `upcolor` and `downcolor` (1 and 2) are the theme's own: as no colour at all.
                        let own_colour = (study.kind == StudyKind::Formula).then(|| own.color.or_else(|| line.rgba.filter(|c| *c > 2).map(|c| self.ink(c))).or_else(|| line.color.and_then(Color::parse))).flatten();
                        let bars = line.bar_rgba.as_deref().filter(|_| own.color.is_none());
                        let cut = study.art.as_ref().is_some_and(|a| a.clip && !pane.scale.invert).then(|| (pane.scale.untransform(pane.scale.range.0), pane.scale.untransform(pane.scale.range.1)));
                        self.paint_histogram(f, &pane.scale, &line.values, i0, i1, &study.id, own_colour, bars, cut);
                    }
                    (LineType::Line, LineStyle::None) => {}
                    // Pine's area: shaded to 0 and its line along the edge, each stretch in its later bar's colour,
                    // drawn in its place among the lines so a later one covers it.
                    (LineType::Line, _) if line.area => {
                        let color = self.line_color(&study.id, line, index, li);
                        let bars = line.bar_rgba.as_deref().filter(|_| own.color.is_none());
                        let zero = pane.scale.y(0.0) as f32;
                        let width = own.width.unwrap_or(line.width);
                        let end = far.min(line.values.len().saturating_sub(1));
                        let mut prev: Option<(f32, f32)> = None;
                        for i in i0..=end {
                            let Some(v) = line.values.get(i).copied().flatten() else {
                                prev = None;
                                continue;
                            };
                            let p = (self.time.x(i as f64) as f32, pane.scale.y(v) as f32);
                            let c = bars.map_or(color, |b| b.get(i).copied().filter(|c| *c != 0).map_or(Color::rgba(0), |c| self.ink(c)));
                            if let Some(a) = prev
                                && c.a > 0
                            {
                                shade_stretch(f, (a, (a.0, zero)), (p, (p.0, zero)), c);
                                if width > 0.0 {
                                    stroke(f, &[a, p], width, c, own.pattern.unwrap_or(line.pattern));
                                }
                            }
                            prev = Some(p);
                        }
                    }
                    (LineType::Line, _) if line.dots => {
                        let color = self.line_color(&study.id, line, index, li);
                        for (i, v) in line.values.iter().enumerate().take(far.saturating_add(1)).skip(i0) {
                            let Some(v) = v else { continue };
                            let c = line.bar_rgba.as_ref().filter(|_| own.color.is_none()).and_then(|b| b.get(i).copied()).map_or(color, |c| self.ink(c));
                            if c.a > 0 {
                                f.circle(self.time.x(i as f64) as f32, pane.scale.y(*v) as f32, own.width.unwrap_or(line.width).max(1.0) + 0.5, c);
                            }
                        }
                    }
                    (LineType::Line, _) if line.bar_rgba.is_some() && own.color.is_none() => {
                        let colours = line.bar_rgba.as_deref().unwrap_or(&[]);
                        self.paint_coloured(f, &pane.scale, &line.values, colours, i0, far, own.width.unwrap_or(line.width), own.pattern.unwrap_or(line.pattern));
                    }
                    (LineType::Line, LineStyle::Tag) => tags.extend(line.values.iter().rev().flatten().next().map(|v| (pane.scale.y(*v) as f32, line.label.clone(), self.line_color(&study.id, line, index, li)))),
                    (LineType::Line, style) => self.paint_series(f, &pane.scale, &line.values, i0, far, self.line_color(&study.id, line, index, li), own.width.unwrap_or(line.width), style, own.pattern.unwrap_or(line.pattern)),
                }
            }
            self.paint_tags(f, &pane, tags);
            let last = self.candles.len().saturating_sub(1) as f64;
            let ahead = self.styles.number(&study.id, "ahead", LEVEL_AHEAD_BARS).within(0.0, 500.0).round();
            for seg in &study.segments {
                let own = self.styles.of(&study.id, seg.key);
                if own.off {
                    continue;
                }
                let (Some(l0), Some(l1)) = (self.logical_of(seg.from as f64), self.logical_of(seg.to as f64)) else { continue };
                let (x0, mut x1) = (self.time.x(l0) as f32, self.time.x(l1) as f32);
                // A level still in force runs on into the space ahead, as far as its label still fits.
                if l1 >= last && ahead > 0.0 {
                    let label = glyphs::cells_or(seg.label, seg.label.len()) * self.char_width * (t.font_px - 1.0) / t.font_px;
                    x1 = x1.max((self.time.x(last + ahead) as f32).min(plot_w - label - 9.0));
                }
                if x1 < 0.0 || x0 > plot_w {
                    continue;
                }
                let y = pane.scale.y(seg.price) as f32;
                let color = own.color.or_else(|| Color::parse(seg.color)).unwrap_or(t.text);
                f.hline(x0, x1, y, own.width.unwrap_or(1.0), color);
                f.text(x1 + 5.0, y - 3.0, seg.label, color, Align::Left, Baseline::Bottom, t.font_px - 1.0, None, Some(pane.plot));
            }
            for m in &study.markers {
                let own = self.styles.of(&study.id, m.plot);
                let Ok(i) = self.candles.binary_search_by_key(&m.time, |c| c.open_time) else { continue };
                if own.off || i < i0 || i > i1 {
                    continue;
                }
                let c = &self.candles[i];
                let x = self.time.x(i as f64) as f32;
                let color = own.color.unwrap_or(match m.tone {
                    Tone::Bull => t.study_up,
                    Tone::Bear => t.study_down,
                    Tone::Neutral => t.text,
                    Tone::Ink(ink) => self.named_color(ink).unwrap_or(t.text),
                    Tone::Rgba(v) => self.ink(v),
                });
                // On a price of its own: a dot there, and its text in a box of its colour beyond it.
                if let Some(price) = m.price {
                    let y = pane.scale.y(price) as f32;
                    f.circle(x, y, 3.5, color);
                    let size = t.font_px - 1.0;
                    let (w, h) = (glyphs::cells(&m.text) * self.char_width * size / t.font_px + 10.0, size + 6.0);
                    let top = if m.above { y - 6.0 - h } else { y + 6.0 };
                    f.rect(x - w / 2.0, top, w, h, color);
                    f.text(x, top + h / 2.0, m.text.clone(), color.ink(), Align::Center, Baseline::Middle, size, None, Some(pane.plot));
                    continue;
                }
                let radius = if m.text.is_empty() { 5.0 } else { 2.5 };
                let y = if m.above { pane.scale.y(c.high) as f32 - 3.0 - 2.0 * radius } else { pane.scale.y(c.low) as f32 + 3.0 + 2.0 * radius };
                if m.hollow {
                    f.ring(x, y, radius, 1.5, color);
                } else {
                    f.circle(x, y, radius, color);
                }
                if !m.text.is_empty() {
                    let (gap, baseline) = if m.above { (-5.0, Baseline::Bottom) } else { (5.0, Baseline::Top) };
                    f.text(x, y + gap, m.text.clone(), color, Align::Center, baseline, t.font_px - 1.0, None, Some(pane.plot));
                }
            }
            if let Some(art) = study.art.as_ref() {
                // The bars' marks go under words that stand by a bar: SETUP is read through no dot.
                if !marked && pane.group == Group::Price && art.labels.iter().any(|l| l.place < 5) {
                    marked = true;
                    self.paint_bar_marks(f, &price, scripts);
                }
                self.paint_art(f, &pane, art);
            }
        }

        // ---- flow marks: a minute that ran hard one way, where it traded
        if self.flow_shown() && !self.flow.is_empty() {
            let hovered = self.crosshair.filter(|_| self.tool.is_none()).and_then(|(x, y)| self.flow_at(x, y)).map(|(i, _, _)| i);
            for (i, mark) in self.flow.iter().enumerate() {
                let Some((x, y)) = self.flow_xy(mark, &price) else { continue };
                if x < -FLOW_MAX_RADIUS || x > plot_w + FLOW_MAX_RADIUS {
                    continue;
                }
                let own = self.flow_style(mark);
                if own.off {
                    continue;
                }
                let base = own.color.unwrap_or(if mark.usd > 0.0 { t.study_up } else { t.study_down });
                let on = hovered == Some(i);
                let r = self.flow_radius(mark);
                // A clear body and a crisp edge: a faint disc alone sank into the candles under it.
                f.circle(x, y, r, base.faded(if on { 200 } else { 115 }));
                f.ring(x, y, r - 0.5, 1.0, base.faded(235));
                if on {
                    f.ring(x, y, r + 2.5, 1.0, base);
                }
            }
        }

        // ---- scripts' marks under and over the bars, from whatever pane they draw in
        if !marked {
            self.paint_bar_marks(f, &price, scripts);
        }
        self.paint_bar_marks(f, &price, own);

        // ---- event marks: an announcement or a corporate action, a lettered disc at the foot
        if !self.event_marks.is_empty() {
            let hovered = self.crosshair.filter(|_| self.tool.is_none()).and_then(|(x, y)| self.event_at(x, y)).map(|(i, _, _)| i);
            f.clip(Some(price.plot));
            for (i, x, y) in self.event_places(&price) {
                if x < -EVENT_R || x > plot_w + EVENT_R {
                    continue;
                }
                let kind = usize::from(self.event_marks[i].kind).min(EVENT_KINDS.len() - 1);
                let (letter, rgb) = EVENT_KINDS[kind];
                let ink = Color::hex(rgb);
                let on = hovered == Some(i);
                // A corporate action is named on a tag; an announcement is a lettered disc.
                if let Some(word) = EVENT_WORDS[kind] {
                    let px = (t.font_px - 2.0).max(8.0);
                    let w = glyphs::px(word, px, false).unwrap_or(word.chars().count() as f32 * px * 0.62) + 8.0;
                    let h = EVENT_R * 2.0;
                    f.rect(x - w / 2.0, y - h / 2.0, w, h, ink.faded(if on { 255 } else { 220 }));
                    f.text(x, y + 0.5, word, Color::hex(0x0b0d0b), Align::Center, Baseline::Middle, px, None, Some(price.plot));
                    if on {
                        f.rect(x - w / 2.0, y + h / 2.0 + 1.0, w, 1.0, ink);
                    }
                    continue;
                }
                f.circle(x, y, EVENT_R, ink.faded(if on { 255 } else { 215 }));
                f.text(x, y + 0.5, letter, Color::hex(0x0b0d0b), Align::Center, Baseline::Middle, (t.font_px - 2.0).max(8.0), None, Some(price.plot));
                if on {
                    f.ring(x, y, EVENT_R + 2.0, 1.0, ink);
                }
            }
        }

        // ---- ribbon crosses, last price, drawings
        f.clip(Some(price.plot));
        if !tpo && !self.hidden.contains("ribbon") && !self.styles.of("ribbon", "marks").off {
            let (rising, falling) = (self.styles.color("ribbon", "bull", t.ribbon_fast).with_alpha(255), self.styles.color("ribbon", "bear", t.ribbon_slow).with_alpha(255));
            for cross in self.engine.crosses.iter().filter(|c| c.index >= i0 && c.index <= i1) {
                // A cross on the forming bar is past the closed candles: its bar is the live one.
                let Some(c) = self.bar(cross.index) else { continue };
                let x = self.time.x(cross.index as f64) as f32;
                if cross.bull {
                    let tip = price.scale.y(c.low) as f32 + 6.0;
                    f.triangle((x, tip), (x - 5.0, tip + 8.0), (x + 5.0, tip + 8.0), rising);
                    f.text(x, tip + 10.0, "Bull", rising, Align::Center, Baseline::Top, t.font_px - 1.0, None, Some(price.plot));
                } else {
                    let tip = price.scale.y(c.high) as f32 - 6.0;
                    f.triangle((x, tip), (x - 5.0, tip - 8.0), (x + 5.0, tip - 8.0), falling);
                    f.text(x, tip - 10.0, "Bear", falling, Align::Center, Baseline::Bottom, t.font_px - 1.0, None, Some(price.plot));
                }
            }
        }
        let last = self.bar(n - 1).expect("n > 0");
        // The candle's colour, or the theme's own for the last price; readable on the chart
        // either way: white candles on a white chart left both line and badge unseen.
        let (last_up, last_down, last_line) = (self.styles.of("price", "lastUp"), self.styles.of("price", "lastDown"), self.styles.of("price", "lastLine"));
        let last_color = if last.close >= last.open { last_up.color.unwrap_or(t.bull) } else { last_down.color.unwrap_or(t.bear) }.with_alpha(255).readable_on(t.background);
        let last_y = price.scale.y(last.close) as f32;
        if !last_line.off {
            f.dashed_line(0.0, last_y, plot_w, last_y, 1.0, last_color, 2.0, 2.0);
        }

        // The drawing under the pointer, for what shows only on hover.
        let hovered = self.crosshair.filter(|_| self.tool.is_none()).and_then(|(x, y)| self.drawing_at(x, y));
        // And whether a drag from here would move it: its handles then show, as if picked.
        let ready = self.crosshair.filter(|(x, y)| matches!(self.drag, Drag::None | Drag::Press { panning: false, .. }) && matches!(self.zone(*x, *y), Zone::Plot(_))).and_then(|(x, y)| self.grab_at(x, y)).map(|(id, _)| id);
        let mut drawing_tags = Vec::new();
        for mut placed in self.originals.iter().chain(&self.drawings).map(|d| (d, false)).chain(self.draft.iter().map(|d| (d, true))).filter_map(|(d, draft)| self.place(d, draft)) {
            placed.hovered = placed.shape.id.is_some() && placed.shape.id == hovered;
            placed.ready = placed.shape.id.is_some() && placed.shape.id == ready;
            f.clip(Some(placed.plot));
            drawings::paint(f, &placed, placed.plot, t);
            drawing_tags.extend(drawings::profile_tags(&placed, t));
        }
        if let Drag::Marquee { start, last } = self.drag {
            f.clip(None);
            let (x, y) = (start.0.min(last.0).max(0.0), start.1.min(last.1).max(0.0));
            let (w, h) = (start.0.max(last.0).min(plot_w) - x, start.1.max(last.1).min(self.time_axis_top()) - y);
            f.rect(x, y, w, h, t.drawing_selected.faded(28));
            f.stroke_rect(x, y, w, h, 1.0, t.drawing_selected);
        }
        f.clip(Some(price.plot));

        // Price alerts: a level in its own style (dashed unless set otherwise),
        // solid while the pointer holds it, with a ring by the axis. The ring and the badge keep the colour whole,
        // however faint the line, so the level can always be found and read.
        let held_alert = match self.drag {
            Drag::Alert { id, .. } => Some(id),
            _ => self.crosshair.filter(|_| self.tool.is_none()).and_then(|(x, y)| self.alert_handle_at(x, y)).map(|(id, _)| id),
        };
        for a in &self.alerts {
            let y = f.snap(price.scale.y(a.price) as f32);
            let color = a.color.unwrap_or(t.alert);
            let picked = self.selected_alert == Some(a.id);
            match a.dash {
                _ if held_alert == Some(a.id) || picked => f.hline(0.0, plot_w, y, a.width, color),
                Dash::Solid => f.hline(0.0, plot_w, y, a.width, color),
                Dash::Dashed => f.dashed_line(0.0, y, plot_w, y, a.width, color, 4.0, 3.0),
                Dash::Dotted => f.dashed_line(0.0, y, plot_w, y, a.width, color, a.width.max(1.5), 3.0),
            }
            // Picked, the ring fills: it can be dragged now.
            f.circle(plot_w - 10.0, y, if picked { 5.5 } else { 4.5 }, color.with_alpha(255));
            if !picked {
                f.circle(plot_w - 10.0, y, 3.0, t.background);
            }
        }

        // ---- crosshair
        let hover = self.crosshair.filter(|(x, y)| *x >= 0.0 && *x < plot_w && *y >= 0.0 && *y < avail && !matches!(self.drag, Drag::Separator { .. } | Drag::Table { .. }));
        // With the magnet on, the crosshair stands where an anchor would land:
        // on the bar's open, high, low or close — always when
        // strong, when near one when weak (or Ctrl held), else on a whole tick.
        let snapped = hover.and_then(|(x, y)| self.point_in(0, x, y).filter(|_| self.magnet_now() != Magnet::Off && self.pane_at(y) == Some(0))).map(|a| a.price);
        let hover = hover.map(|(x, y)| (x, snapped.map_or(y, |p| price.scale.y(p) as f32)));
        // Another chart's crosshair, in a layout keeping them in step, stands where this one's is not.
        let hover_slot = match hover {
            Some((x, _)) => self.slot_at(x),
            None => self.linked_slot(),
        };
        f.clip(None);
        if let Some(slot) = hover_slot {
            // Dashed unless the chart asks for solid or dotted lines, or thicker ones.
            let style = self.styles.of("chart", "crosshair");
            let width = style.width.unwrap_or(1.0);
            let (dash, gap) = match style.pattern {
                Some(Pattern::Solid) => (0.0, 0.0),
                Some(Pattern::Dotted) => (width.max(1.5), 3.0),
                _ => (4.0, 4.0),
            };
            let line = |f: &mut Frame, x0: f32, y0: f32, x1: f32, y1: f32| {
                if dash == 0.0 {
                    if x0 == x1 { f.vline(x0, y0, y1, width, t.crosshair) } else { f.hline(x0, x1, y0, width, t.crosshair) }
                } else {
                    f.dashed_line(x0, y0, x1, y1, width, t.crosshair, dash, gap);
                }
            };
            let x = f.snap(self.time.x(slot as f64) as f32);
            line(f, x, 0.0, x, avail);
            if let Some((_, cy)) = hover.filter(|(_, cy)| self.pane_at(*cy).is_some()) {
                line(f, 0.0, cy, plot_w, cy);
            }
        }

        // ---- the words of a script's bar mark under the pointer, over the crosshair
        self.paint_bar_mark_tip(f, &price);
        f.clip(None);

        // ---- chrome
        f.vline(plot_w, 0.0, avail, 1.0, t.border);
        f.hline(0.0, self.width, avail, 1.0, t.border);
        // Between panes: the borders' colour unless the reader set one, or none.
        let sep = self.styles.of("chart", "separator");
        for pane in self.panes.iter().filter(|p| !p.over && p.plot.y > 0.5 && !sep.off) {
            f.hline(0.0, self.width, pane.plot.y, sep.width.unwrap_or(1.0), sep.color.unwrap_or(t.border));
        }

        // ---- badges: last values, countdown, crosshair price — placed first so
        // tick labels can step out of their way
        let font = t.font_px;
        let badge_h = font + 6.0;
        struct Badge {
            pane: usize,
            y: f32,
            text: String,
            bg: Color,
            fg: Color,
            /// An exchange's mark before the text: a script's line named after the exchange.
            mark: Option<u8>,
            /// `badges::spread`'s: the last price, its countdown, or neither.
            hold: u8,
        }
        let mut badges: Vec<Badge> = Vec::new();
        let p = self.precision();
        // The last price's tag and the countdown under it, each off where the chart says so.
        let last_badge = !self.styles.of("price", "lastBadge").off;
        if last_badge {
            badges.push(Badge { pane: 0, y: last_y, text: self.price_text(last.close, 0.0), bg: last_color, fg: last_color.contrast_text(), mark: None, hold: crate::badges::LAST });
        }
        if let Some(close_at) = (!self.replay && !self.styles.of("chart", "countdown").off).then(|| self.countdown_end(now)).flatten() {
            badges.push(Badge { pane: 0, y: last_y, text: format_countdown(close_at - now), bg: t.countdown_background, fg: t.countdown_text, mark: None, hold: crate::badges::UNDER });
        }
        for tag in &tpo_tags {
            badges.push(Badge { pane: 0, y: price.scale.y(tag.price) as f32, text: self.price_text(tag.price, 0.0), bg: tag.color.with_alpha(255), fg: tag.color.with_alpha(255).contrast_text(), mark: None, hold: 0 });
        }
        for (level, color) in drawing_tags {
            let bg = color.with_alpha(255);
            badges.push(Badge { pane: 0, y: price.scale.y(level) as f32, text: self.price_text(level, 0.0), bg, fg: bg.contrast_text(), mark: None, hold: 0 });
        }
        for a in &self.alerts {
            let bg = a.color.unwrap_or(t.alert).with_alpha(255);
            badges.push(Badge { pane: 0, y: price.scale.y(a.price) as f32, text: self.price_text(a.price, 0.0), bg, fg: bg.contrast_text(), mark: None, hold: 0 });
        }
        let last_value = |values: &[Option<f64>]| values.iter().rev().flatten().next().copied();
        // A study's "scale" style off keeps all its values off the axis.
        // A volume band's values are read off the legend, as the chart's own volume is: none on the price axis.
        for (index, study) in self.visible_studies().filter(|(_, s)| !self.styles.of(&s.id, "scale").off && !s.art.as_ref().is_some_and(|a| a.band)) {
            let Some(pane_index) = self.panes.iter().position(|pn| pn.group == self.pane_group(study)) else { continue };
            let pane = self.panes[pane_index];
            // A pane another's maximize hid shows no value on the axis.
            if pane.plot.h <= 0.0 || self.unscaled(pane.group) {
                continue;
            }
            for (li, line) in study.lines.iter().enumerate().filter(|(_, l)| l.kind == LineType::Line && l.badge && !self.styles.of(&study.id, l.key).off) {
                if let Some(v) = last_value(&line.values) {
                    // Candles take the colour of the last one, as the price badge does.
                    let given = study.art.as_ref().and_then(|a| a.candle_colors.iter().rev().find(|c| **c != 0)).map(|c| self.ink(*c));
                    let color = match study.candles.iter().rev().flatten().next() {
                        Some(_) if given.is_some() => given.unwrap_or(t.study_up),
                        Some(b) if b[3] >= b[0] => self.styles.color(&study.id, "up", t.study_up),
                        Some(_) => self.styles.color(&study.id, "down", t.study_down),
                        None => self.shown_color(&study.id, line, index, li),
                    };
                    let mark = study.art.as_ref().and(MARK_NAMES.iter().position(|m| line.label.eq_ignore_ascii_case(m))).map(|m| m as u8);
                    badges.push(Badge { pane: pane_index, y: pane.scale.y(v) as f32, text: self.format_value(study.group, v), bg: color, fg: color.contrast_text(), mark, hold: 0 });
                }
            }
        }
        // Each in its pane, the last price's where it is and the rest clear of it and of each other.
        badges.retain(|b| b.y >= self.panes[b.pane].plot.y && b.y <= self.panes[b.pane].plot.bottom());
        for (pane, view) in self.panes.iter().enumerate() {
            let mine: Vec<usize> = (0..badges.len()).filter(|i| badges[*i].pane == pane).collect();
            let at: Vec<(f32, u8)> = mine.iter().map(|i| (badges[*i].y, badges[*i].hold)).collect();
            for (i, y) in mine.iter().zip(crate::badges::spread(&at, view.plot.y, view.plot.bottom(), badge_h)) {
                badges[*i].y = y;
            }
        }
        badges.retain(|b| b.y.is_finite());
        let crosshair_price = hover.and_then(|(_, cy)| self.pane_at(cy).map(|i| (i, cy)));

        // ---- price tick labels, skipping any a badge sits on
        // An overlay's scale is read off its badges: ticks would sit among the candle pane's,
        // and the candle pane's are not written where an overlay lies, which holds no candles.
        let overlaid = self.panes.iter().filter(|p| p.over).map(|p| p.plot.y).fold(f32::INFINITY, f32::min);
        let covered = |pi: usize, y: f32| badges.iter().any(|b| b.pane == pi && (b.y - y).abs() < badge_h) || crosshair_price.is_some_and(|(i, cy)| i == pi && (cy - y).abs() < badge_h);
        // RSI's guides are labelled where they are drawn, but under a badge, which writes there.
        let guide_labels: Vec<(usize, f64, f32)> = self
            .panes
            .iter()
            .enumerate()
            .filter(|(_, p)| matches!(p.group, Group::Pct | Group::Stoch) && !p.over && p.plot.h > 0.0 && !guides.off)
            .flat_map(|(pi, p)| [("lower", 20.0), ("upper", 80.0)].map(|(key, usual)| self.styles.number("pct", key, usual)).map(|level| (pi, level, p.scale.y(level) as f32)))
            .filter(|&(pi, _, y)| y >= self.panes[pi].plot.y && y <= self.panes[pi].plot.bottom() && !covered(pi, y))
            .collect();
        for (pi, pane) in self.panes.iter().enumerate().filter(|(_, p)| !p.over && p.plot.h > 0.0) {
            let axis = Rect { x: plot_w, y: pane.plot.y, w: self.axis_width, h: pane.plot.h };
            // A label every 35 to 70 pixels, as dense as the badges between them allow.
            let ticks = self.axis_ticks(pane);
            let percent = self.percent_base().filter(|_| pane.group == Group::Price && pane.scale.mode == ScaleMode::Normal);
            let decimals = match pane.group {
                Group::Price => p,
                Group::Pct | Group::Stoch => 2,
                _ => ticks::step_decimals(&ticks).max(2),
            };
            let step = if ticks.len() > 1 { (ticks[1] - ticks[0]).abs() } else { 0.0 };
            let label = |v: f64| if let Some(base) = percent { Self::percent_text(base, v) } else if pane.group == Group::Price && self.billions { format_billions(v, step) } else if matches!(pane.group, Group::Oi | Group::Delta | Group::Cvd | Group::Volume) || matches!(pane.group, Group::Formula(_)) && v.abs() >= 1e4 { format_compact(v) } else { format_price(v, Some(decimals)) };
            for v in ticks {
                let y = pane.scale.y(v) as f32;
                let on_guide = guide_labels.iter().any(|g| g.0 == pi && (g.2 - y).abs() < badge_h);
                if y < pane.plot.y + 6.0 || y > pane.plot.bottom() - 6.0 || (pi == 0 && y > overlaid - 6.0) || on_guide || covered(pi, y) {
                    continue;
                }
                f.text(plot_w + 6.0, y, label(v), t.text, Align::Left, Baseline::Middle, font, None, Some(axis));
            }
            for &(_, level, y) in guide_labels.iter().filter(|g| g.0 == pi) {
                f.crisp_rect(plot_w + 1.0, y - badge_h / 2.0, self.axis_width - 1.0, badge_h, t.border);
                f.text(plot_w + 6.0, y, format_price(level, Some(2)), t.text, Align::Left, Baseline::Middle, font, None, Some(axis));
            }
        }
        for badge in &badges {
            let pane = self.panes[badge.pane];
            if badge.y < pane.plot.y || badge.y > pane.plot.bottom() {
                continue;
            }
            let mut axis = Rect { x: plot_w, y: pane.plot.y, w: self.axis_width, h: pane.plot.h };
            // The crosshair's price is drawn over every badge, and text lies above every
            // box: a badge's text stops at the crosshair's, so none shows through it,
            // and one the crosshair covers the middle of shows none.
            if let Some((_, cy)) = crosshair_price.filter(|(i, _)| *i == badge.pane) {
                let bottom = axis.bottom();
                if (badge.y - cy).abs() < badge_h / 2.0 {
                    axis.h = 0.0;
                } else if badge.y < cy {
                    axis.h = (cy - badge_h / 2.0 - axis.y).max(0.0);
                } else {
                    axis.y = axis.y.max(cy + badge_h / 2.0);
                    axis.h = (bottom - axis.y).max(0.0);
                }
            }
            f.crisp_rect(plot_w + 1.0, badge.y - badge_h / 2.0, self.axis_width - 1.0, badge_h, badge.bg);
            let mut x = plot_w + 6.0;
            if let Some(mark) = badge.mark {
                f.icon(plot_w + 3.0 + font / 2.0, badge.y, font, 255, mark, Some(axis));
                x += font;
            }
            f.text(x, badge.y, badge.text.clone(), badge.fg, Align::Left, Baseline::Middle, font, None, Some(axis));
        }
        if let Some((pi, cy)) = crosshair_price {
            let pane = self.panes[pi];
            f.crisp_rect(plot_w + 1.0, cy - badge_h / 2.0, self.axis_width - 1.0, badge_h, t.label_background);
            let value = snapped.filter(|_| pi == 0).unwrap_or_else(|| pane.scale.price(f64::from(cy)));
            let text = match self.percent_base().filter(|_| pi == 0) {
                Some(base) => Self::percent_text(base, value),
                None => self.format_value(pane.group, value),
            };
            f.text(plot_w + 6.0, cy, text, t.countdown_text.readable_on(t.label_background), Align::Left, Baseline::Middle, font, None, None);
        }

        // ---- time labels
        let time_axis = Rect { x: 0.0, y: avail, w: plot_w, h: TIME_AXIS_HEIGHT };
        let cross_label = hover_slot.and_then(|slot| Some((slot, self.slot_time(slot)?))).map(|(slot, time)| {
            let monthly = self.timeframe.source().interval == Interval::Mo1;
            let text = ticks::crosshair_label(self.shown_time(time), self.timeframe.source().interval.ms(), monthly);
            let w = glyphs::cells_or(&text, text.len()) * self.char_width + 12.0;
            (self.time.x(slot as f64) as f32, text, w)
        });
        // Under profiles, each one's day where it starts.
        if let (true, Some(profiles), Some(period)) = (tpo, self.tpo_profiles.as_ref(), self.tpo()) {
            let gap = self.char_width * 11.0;
            let mut last_right = f32::NEG_INFINITY;
            for profile in &profiles.list {
                let x = self.time.edge_x(profile.first as f64) as f32;
                let text = tpo::axis_label(period, self.shown_time(profile.start));
                let w = glyphs::cells_or(&text, text.len()) * self.char_width;
                if x < -w || x > plot_w || x < last_right + self.char_width * 2.0 {
                    continue;
                }
                if cross_label.as_ref().is_some_and(|(cx, _, cw)| (x + w / 2.0 - cx).abs() < (w + cw) / 2.0) {
                    continue;
                }
                last_right = x + w.max(gap);
                f.text(x, avail + TIME_AXIS_HEIGHT / 2.0, text, t.text, Align::Left, Baseline::Middle, font, None, Some(time_axis));
            }
        }
        for (x, label) in time_marks {
            if cross_label.as_ref().is_some_and(|(cx, _, w)| (cx - x).abs() < w / 2.0 + self.char_width * 3.0) {
                continue;
            }
            f.text(x, avail + TIME_AXIS_HEIGHT / 2.0, label, t.text, Align::Center, Baseline::Middle, font, None, Some(time_axis));
        }
        if let Some((x, text, w)) = cross_label {
            let left = (x - w / 2.0).within(0.0, (plot_w - w).max(0.0));
            f.crisp_rect(left, avail + 1.0, w, TIME_AXIS_HEIGHT - 2.0, t.label_background);
            f.text(left + w / 2.0, avail + TIME_AXIS_HEIGHT / 2.0, text, t.countdown_text.readable_on(t.label_background), Align::Center, Baseline::Middle, font, None, None);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_series(&self, f: &mut Frame, scale: &PriceScale, values: &[Option<f64>], i0: usize, i1: usize, color: Color, width: f32, style: LineStyle, pattern: Pattern) {
        if values.is_empty() {
            return;
        }
        let end = i1.min(values.len() - 1);
        let mut pts: Vec<(f32, f32)> = Vec::new();
        for i in i0..=end {
            match values[i] {
                Some(v) => {
                    if self.turned(style, i) {
                        stroke(f, &pts, width, color, pattern);
                        pts.clear();
                    }
                    let (x, y) = (self.time.x(i as f64) as f32, scale.y(v) as f32);
                    if let (LineStyle::Step, Some(&(_, py))) = (style, pts.last()) {
                        pts.push((x, py));
                    }
                    pts.push((x, y));
                }
                None => {
                    stroke(f, &pts, width, color, pattern);
                    pts.clear();
                }
            }
        }
        stroke(f, &pts, width, color, pattern);
    }

    /// Whether an anchored line starts again at bar `i`.
    fn turned(&self, style: LineStyle, i: usize) -> bool {
        let LineStyle::Anchored(anchor, shift) = style else { return false };
        // Where its values came from, before they were moved.
        let Some(i) = i.checked_add_signed(-shift) else { return false };
        i > 0 && i < self.candles.len() && anchor_period(self.candles[i - 1].open_time, anchor) != anchor_period(self.candles[i].open_time, anchor)
    }

    /// A level the line only names: a short stub and its label beside the newest
    /// bar, kept on the pane when there is no room to its right.
    /// A study's tags, right of the newest bar: a short stub at each price and the
    /// labels in a column beside them, top to bottom. A label is let down a little
    /// past one above it; where it would stand further from its own price than
    /// that, the two are named together, as `qVAL | pwVWAP`.
    fn paint_tags(&self, f: &mut Frame, pane: &PaneView, mut tags: Vec<(f32, String, Color)>) {
        tradoor_core::sort::insertion_sort_by(&mut tags, |a, b| a.0 < b.0);
        let font = self.theme.font_px - 1.0;
        let (stub, line) = (14.0, font + 1.0);
        let mut labels: Vec<(f32, String, Color)> = Vec::new();
        for (y, label, color) in &tags {
            match labels.last_mut() {
                Some(above) if *y < above.0 + line / 2.0 => {
                    above.1 += " | ";
                    above.1 += label;
                }
                _ => labels.push((labels.last().map_or(*y, |above| y.max(above.0 + line)), label.clone(), *color)),
            }
        }
        let wide = |label: &str| glyphs::cells_or(label, label.len()) * self.char_width * font / self.theme.font_px;
        let widest = labels.iter().map(|l| wide(&l.1)).fold(0.0, f32::max);
        // One column past the newest bar, drawn back over the bars where the edge is near.
        let newest = self.time.x(self.total_bars().saturating_sub(1) as f64) as f32;
        let x = (newest + 10.0).min(pane.plot.w - stub - widest - 7.0);
        for (y, _, color) in tags {
            f.dashed_line(x, y, x + stub, y, 1.0, color, 2.0, 2.0);
        }
        let backing = self.theme.background.with_alpha(210);
        for (y, label, color) in labels {
            f.rect(x + stub + 1.0, y - font / 2.0 - 1.0, wide(&label) + 4.0, font + 2.0, backing);
            f.text(x + stub + 3.0, y, label, color, Align::Left, Baseline::Middle, font, None, Some(pane.plot));
        }
    }

    /// The shade between two of a study's lines, breaking where either has no
    /// value and changing colour where they cross.
    #[allow(clippy::too_many_arguments)]
    fn paint_fill(&self, f: &mut Frame, scale: &PriceScale, study: &ComputedStudy, fill: &StudyFill, i0: usize, far: usize) {
        let values = |key: &str| study.lines.iter().find(|l| l.key == key).map(|l| l.values.as_slice());
        let anchored = study.lines.iter().find(|l| l.key == fill.upper).map_or(LineStyle::Solid, |l| l.style);
        let (Some(a), Some(b)) = (values(fill.upper), values(fill.lower)) else { return };
        // Only a forming bar, as on a coin listed this month: no lines yet.
        if a.is_empty() || b.is_empty() {
            return;
        }
        // A script's colour bar by bar: each stretch between two bars in the later's, as Pine's.
        if let Some(bars) = fill.bar_rgba.as_deref() {
            let own = self.styles.of(&study.id, fill.key);
            if own.off {
                return;
            }
            let mut prev = None;
            for i in i0..=far.min(a.len().min(b.len()) - 1) {
                let (Some(x), Some(y)) = (a[i], b[i]) else {
                    prev = None;
                    continue;
                };
                let px = self.time.x(i as f64) as f32;
                let point = ((px, scale.y(x) as f32), (px, scale.y(y) as f32));
                let c = bars.get(i).copied().unwrap_or(0);
                if let Some(from) = prev
                    && c != 0
                    && !self.turned(anchored, i)
                {
                    shade_stretch(f, from, point, own.color.unwrap_or_else(|| self.ink(c).shade()));
                }
                prev = Some(point);
            }
            return;
        }
        // A script's fill in `upcolor` or `downcolor` takes the other where its lines cross: a lead and a lag.
        let crossed = match fill.rgba {
            1 => 2,
            2 => 1,
            c => c,
        };
        let paint = |key: &str, color: &str, rgba: u32| {
            let own = self.styles.of(&study.id, key);
            if own.off { None } else { own.color.or_else(|| (rgba != 0).then(|| self.ink(rgba).shade())).or_else(|| self.named_color(color)) }
        };
        let (over, under) = (paint(fill.key, fill.color, fill.rgba), paint(fill.crossed_key, fill.crossed_color, crossed));
        let (mut top, mut bottom) = (Vec::new(), Vec::new());
        let mut above = true;
        let flush = |f: &mut Frame, top: &mut Vec<(f32, f32)>, bottom: &mut Vec<(f32, f32)>, above: bool| {
            if let Some(color) = if above { over } else { under } {
                f.band(top, bottom, color);
            }
            top.clear();
            bottom.clear();
        };
        for i in i0..=far.min(a.len().min(b.len()) - 1) {
            let (Some(x), Some(y)) = (a[i], b[i]) else {
                flush(f, &mut top, &mut bottom, above);
                continue;
            };
            let px = self.time.x(i as f64) as f32;
            let point = ((px, scale.y(x) as f32), (px, scale.y(y) as f32));
            if self.turned(anchored, i) {
                flush(f, &mut top, &mut bottom, above);
            }
            if (x >= y) != above && !top.is_empty() {
                // The stretch where they cross goes with what follows it.
                let joined = (top.last().copied(), bottom.last().copied());
                flush(f, &mut top, &mut bottom, above);
                top.extend(joined.0);
                bottom.extend(joined.1);
            }
            above = x >= y;
            top.push(point.0);
            bottom.push(point.1);
        }
        flush(f, &mut top, &mut bottom, above);
    }

    /// A study's stretches of time: a tinted box over the bars, with its name.
    fn paint_boxes(&self, f: &mut Frame, pane: &PaneView, study: &ComputedStudy) {
        for b in &study.boxes {
            let own = self.styles.of(&study.id, b.key);
            let (Some(l0), Some(l1)) = (self.logical_of(b.from as f64), self.logical_of(b.to as f64)) else { continue };
            let (x0, x1) = (self.time.edge_x(l0) as f32, self.time.edge_x(l1 + 1.0) as f32);
            if own.off || x1 < 0.0 || x0 > pane.plot.w {
                continue;
            }
            let (top, bottom) = (pane.scale.y(b.top) as f32, pane.scale.y(b.bottom) as f32);
            let color = own.color.or_else(|| Color::parse(b.color)).unwrap_or(self.theme.text);
            f.rect(x0, top, x1 - x0, bottom - top, color.faded(0x1c));
            f.stroke_rect(x0, top, x1 - x0, bottom - top, 1.0, color.faded(0x90));
            f.text(x0 + 3.0, top - 2.0, b.label, color, Align::Left, Baseline::Bottom, self.theme.font_px - 1.0, None, Some(pane.plot));
        }
    }

    /// Volume by price over the bars on screen, each bar's spread evenly across
    /// the rows its range covers, and split by whether it closed up or down.
    fn visible_profile(&self, study: &ComputedStudy) -> Option<VisibleProfile> {
        let rows = study.params.first().map_or(24, |r| *r as usize).max(1);
        let (from, to) = self.time.visible();
        let (i0, i1) = (from.ceil().max(0.0) as usize, (to.floor().max(0.0) as usize).min(self.total_bars().checked_sub(1)?));
        let bars = || (i0..=i1).filter_map(|i| self.bar(i));
        let (low, high) = bars().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), b| (l.min(b.low), h.max(b.high)));
        if !(high > low) {
            return None;
        }
        let step = (high - low) / rows as f64;
        let (mut up, mut down) = (vec![0.0; rows], vec![0.0; rows]);
        let row = |price: f64| (((price - low) / step) as usize).min(rows - 1);
        for b in bars() {
            // A bar with its low over its high still lands somewhere.
            let first = row(b.low);
            let last = row(b.high).max(first);
            let share = b.volume / (last - first + 1) as f64;
            let side = if b.close >= b.open { &mut up } else { &mut down };
            for v in &mut side[first..=last] {
                *v += share;
            }
        }
        let total: Vec<f64> = up.iter().zip(&down).map(|(a, b)| a + b).collect();
        let poc = (0..rows).max_by(|a, b| total[*a].total_cmp(&total[*b]))?;
        if total[poc] <= 0.0 {
            return None;
        }
        let area = value_area(&total, poc, study.params.get(1).map_or(0.7, |p| p / 100.0));
        Some(VisibleProfile { low, step, up, down, total, poc, area })
    }

    /// The profile against an edge of the pane, its value area stronger, its
    /// point of control and value area edges across the whole of it.
    fn paint_visible_profile(&self, f: &mut Frame, pane: &PaneView, study: &ComputedStudy) {
        let Some(p) = self.visible_profile(study) else {
            self.profile_levels.set(None);
            return;
        };
        self.profile_levels.set(Some([p.level("poc"), p.level("vah"), p.level("val")]));
        let t = &self.theme;
        let id = study.id.as_str();
        let longest = p.total[p.poc];
        let room = pane.plot.w * study.params.get(2).map_or(30.0, |w| *w as f32) / 100.0;
        let left_side = study.params.get(3).is_some_and(|s| *s == 1.0);
        let (up, down) = (self.styles.of(id, "up"), self.styles.of(id, "down"));
        let (up_ink, down_ink) = (up.color.unwrap_or(t.bull), down.color.unwrap_or(t.bear));
        for r in 0..p.total.len() {
            let (top, bottom) = (pane.scale.y(p.low + p.step * (r + 1) as f64) as f32, pane.scale.y(p.low + p.step * r as f64) as f32);
            let alpha = if r >= p.area.0 && r <= p.area.1 { 0x90 } else { 0x38 };
            let (a, b) = (room * (p.up[r] / longest) as f32, room * (p.down[r] / longest) as f32);
            let height = (bottom - top - 1.0).max(1.0);
            let at = |along: f32, len: f32| if left_side { along } else { pane.plot.w - along - len };
            if !up.off {
                f.rect(at(0.0, a), top, a, height, up_ink.faded(alpha));
            }
            if !down.off {
                f.rect(at(a, b), top, b, height, down_ink.faded(alpha));
            }
        }
        let poc = self.styles.of(id, "poc");
        if !poc.off {
            let y = pane.scale.y(p.level("poc").unwrap_or(0.0)) as f32;
            f.hline(0.0, pane.plot.w, y, poc.width.unwrap_or(1.0), poc.color.unwrap_or(t.tpo_poc));
        }
        let edges = self.styles.of(id, "va");
        if !edges.off {
            for key in ["vah", "val"] {
                let y = pane.scale.y(p.level(key).unwrap_or(0.0)) as f32;
                f.dashed_line(0.0, y, pane.plot.w, y, edges.width.unwrap_or(1.0), edges.color.unwrap_or(t.text), 4.0, 4.0);
            }
        }
    }

    /// The server's liquidation ladder against an edge of the pane, folded into
    /// rows three pixels tall: longs in the bear colour, shorts in the bull, the
    /// larger clusters stronger and longer.
    fn paint_liq_levels(&self, f: &mut Frame, pane: &PaneView, study: &ComputedStudy) {
        const ROW_PX: f32 = 3.0;
        let l = &self.liq_levels;
        let n = l.long.len().min(l.short.len());
        if n == 0 || !(l.step > 0.0) || pane.plot.h < ROW_PX {
            return;
        }
        let rows = (pane.plot.h / ROW_PX) as usize + 1;
        let (mut long, mut short) = (vec![0.0; rows], vec![0.0; rows]);
        // Only the server's rows on screen: from the pane's top price down to its bottom.
        let (top, bottom) = (pane.scale.price(0.0), pane.scale.price(pane.plot.h as f64));
        let row_of = |price: f64| (price - l.low) / l.step;
        let (r0, r1) = (row_of(bottom.min(top)).floor().max(0.0) as usize, (row_of(bottom.max(top)).ceil().max(0.0) as usize).min(n));
        for r in r0..r1 {
            let y = pane.scale.y(l.low + l.step * (r as f64 + 0.5)) as f32;
            if !(0.0..pane.plot.h).contains(&y) {
                continue;
            }
            let bin = (y / ROW_PX) as usize;
            long[bin] += l.long[r];
            short[bin] += l.short[r];
        }
        let largest = long.iter().chain(&short).fold(0.0f64, |m, v| m.max(*v));
        if largest <= 0.0 {
            return;
        }
        let t = &self.theme;
        let id = study.id.as_str();
        let room = pane.plot.w * study.params.get(1).map_or(25.0, |w| *w as f32) / 100.0;
        let left_side = study.params.get(2).is_some_and(|s| *s == 1.0);
        let (lo, sh) = (self.styles.of(id, "long"), self.styles.of(id, "short"));
        // The page's up and down, not the candles': those can be white on a white chart.
        let (long_ink, short_ink) = (lo.color.unwrap_or(t.study_down), sh.color.unwrap_or(t.study_up));
        for bin in 0..rows {
            let mut along = 0.0;
            for (v, ink, off) in [(long[bin], long_ink, lo.off), (short[bin], short_ink, sh.off)] {
                if off || v <= 0.0 {
                    continue;
                }
                let share = v / largest;
                let len = (room * share as f32).max(1.0);
                let alpha = (0x30 as f64 + 0xb0 as f64 * share.sqrt()) as u8;
                let x = if left_side { along } else { pane.plot.w - along - len };
                f.rect(x, bin as f32 * ROW_PX, len, ROW_PX - 0.5, ink.faded(alpha));
                along += len;
            }
        }
    }

    /// A study's own candles — open interest, a script's — in its pane, coloured by whether
    /// they rose, or bar by bar as a script says; as bars, a tick left for the open and right for the close.
    #[allow(clippy::too_many_arguments)]
    fn paint_study_candles(&self, f: &mut Frame, scale: &PriceScale, bars: &[Option<[f64; 4]>], i0: usize, i1: usize, body: f32, owner: &str, art: Option<&tradoor_core::studies::FormulaArt>) {
        let t = &self.theme;
        let wick = f.dpr.floor().max(1.0) / f.dpr;
        // The candles' colours, but one lost on the chart (white candles on white) a soft grey instead.
        let seen = |c: Color| if c.readable_on(t.background) == c { c } else if t.background.r as u16 + t.background.g as u16 + t.background.b as u16 > 384 { Color::hex(0xb2b5be) } else { Color::hex(0x5d606b) };
        let (up, down) = (self.styles.color(owner, "up", seen(t.bull)), self.styles.color(owner, "down", seen(t.bear)));
        let given = |list: Option<&Vec<u32>>, i: usize| list.filter(|l| !l.is_empty()).map(|l| l.get(i).copied().unwrap_or(0));
        let (ohlc, bodies, wicks, borders) = match art {
            Some(a) => (a.ohlc, Some(&a.candle_colors), Some(&a.wick_colors), Some(&a.border_colors)),
            None => (false, None, None, None),
        };
        // Most studies have no candles: an empty list must not be indexed at all.
        for (i, bar) in bars.iter().enumerate().take(i1.saturating_add(1)).skip(i0) {
            let Some([o, h, l, c]) = *bar else { continue };
            // A colour of na from the script: no candle on that bar.
            let color = match given(bodies, i) {
                Some(0) => continue,
                Some(rgba) => self.ink(rgba),
                None if c >= o => up,
                None => down,
            };
            let wick_color = match given(wicks, i) {
                Some(rgba) => self.ink(rgba),
                None => color,
            };
            let x = f.snap(self.time.x(i as f64) as f32);
            let (yh, yl, yo, yc) = (scale.y(h) as f32, scale.y(l) as f32, scale.y(o) as f32, scale.y(c) as f32);
            if ohlc {
                let (arm, w) = ((body / 2.0).max(1.0), (body / 6.0).within(wick, 3.0).round());
                f.vline(x, yh, yl, w, color);
                f.hline(x - arm, x, f.snap(yo), w, color);
                f.hline(x, x + arm, f.snap(yc), w, color);
                continue;
            }
            let (top, bottom) = (yo.min(yc), yo.max(yc));
            let (whole, wick) = matched((body * f.dpr).round(), (wick * f.dpr).round());
            let (whole, wick) = (whole / f.dpr, wick / f.dpr);
            let left = f.across(x, whole).0;
            if wick_color.a > 0 {
                f.vline(x, yh, yl, wick, wick_color);
            }
            if body >= 2.0 {
                f.crisp_rect(left, top, whole, (bottom - top).max(1.0 / f.dpr), color);
                if let Some(rgba) = given(borders, i).filter(|c| *c != 0) {
                    f.inner_rect(left, top, whole, (bottom - top).max(1.0 / f.dpr), wick, self.ink(rgba));
                }
            }
        }
    }

    /// A histogram's colours above 0 and below: the one it is given, else the theme's up and down as the reader set them.
    fn histogram_inks(&self, owner: &str, color: Option<Color>) -> (Color, Color) {
        match color {
            Some(c) => (c.with_alpha(0x99), c.with_alpha(0x99)),
            None => (self.styles.color(owner, "histogram", self.theme.study_up.with_alpha(0x80)), self.styles.color(owner, "histogramDown", self.theme.study_down.with_alpha(0x80))),
        }
    }

    /// A column's width on this chart, in page pixels.
    fn column(&self, dpr: f32) -> f32 {
        crate::plots::column_width(self.time.bar_spacing as f32 * dpr) / dpr
    }

    /// Bars `i0..=i1`'s columns filling their slots but for a gap, in page pixels, where the bars stand side by
    /// side by volume; none where every slot is the same.
    fn slot_columns(&self, i0: usize, i1: usize, dpr: f32) -> Option<Vec<f32>> {
        self.spaced().then(|| (i0..=i1).map(|i| crate::plots::column_width(self.slot_dev(i, dpr)) / dpr).collect())
    }

    /// Bars `i0..=i1`'s columns as wide as their volume, in page pixels: a typical bar's a plain column.
    /// Under volume candles side by side, the candles' own slots.
    fn volume_columns(&self, i0: usize, i1: usize, dpr: f32) -> Option<Vec<f32>> {
        if self.spaced() {
            return self.slot_columns(i0, i1, dpr);
        }
        let slot = self.time.bar_spacing as f32 * dpr;
        let sizing = volume_candles::Sizing { slot, plain: crate::plots::column_width(slot), size: 1.0, exaggeration: 1.0 };
        let widths = volume_candles::widths(i0, i1, sizing, volume_candles::Reference::Visible, |i| self.bar(i).map(|b| b.volume))?;
        Some(widths.into_iter().map(|w| w / dpr).collect())
    }

    /// A study's line drawn as the type the reader picked for it (`plots::paint`), in the colours it has:
    /// bar by bar where its study colours it so, a histogram's above 0 and below.
    #[allow(clippy::too_many_arguments)]
    fn paint_typed(&self, f: &mut Frame, pane: &PaneView, study: &ComputedStudy, line: &tradoor_core::studies::StudyLine, (index, li): (usize, usize), ty: PlotType, (i0, i1): (usize, usize)) {
        let own = self.styles.of(&study.id, line.key);
        let scale = &pane.scale;
        let bars = line.bar_rgba.as_deref().filter(|_| own.color.is_none());
        let histogram = line.kind == LineType::Histogram;
        // A formula's histogram in the colour it names; `upcolor` and `downcolor` (1 and 2) as none, the theme's own.
        let named = (histogram && study.kind == StudyKind::Formula).then(|| own.color.or_else(|| line.rgba.filter(|c| *c > 2).map(|c| self.ink(c))).or_else(|| line.color.and_then(Color::parse))).flatten();
        let (above, below) = self.histogram_inks(&study.id, named);
        let color = self.line_color(&study.id, line, index, li);
        let ink = |i: usize, v: f64| -> Option<Color> {
            match bars.and_then(|b| b.get(i).copied()) {
                Some(0) => None,
                Some(1) if histogram => Some(above),
                Some(2) if histogram => Some(below),
                Some(c) => Some(self.ink(c)),
                None if !histogram => Some(color),
                None => Some(if v >= 0.0 { above } else { below }),
            }
        };
        let zero = scale.y(0.0) as f32;
        let base = if zero.is_finite() { zero.clamp(pane.plot.y - 1.0, pane.plot.bottom() + 1.0) } else { pane.plot.bottom() };
        let cut = study.art.as_ref().is_some_and(|a| a.clip && !scale.invert).then(|| (scale.untransform(scale.range.0), scale.untransform(scale.range.1)));
        let (x, y, turned) = (|i: usize| self.time.x(i as f64) as f32, |v: f64| scale.y(v) as f32, |i: usize| self.turned(line.style, i));
        let by_volume = (ty == PlotType::VolumeColumns).then(|| self.volume_columns(i0, i1, f.dpr)).flatten().or_else(|| self.slot_columns(i0, i1, f.dpr));
        let plotting = crate::plots::Plotting { x: &x, y: &y, ink: &ink, turned: &turned, base, column: self.column(f.dpr), by_volume: by_volume.as_deref(), apart: self.spaced(), ground: self.theme.background, width: own.width.unwrap_or(line.width), pattern: own.pattern.unwrap_or(line.pattern), cut };
        crate::plots::paint(f, ty, &line.values, i0, i1, &plotting);
    }

    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    /// `cut`, a `clipspikes` scale's span: a bar past it stops at its edge, unmarked; its figure is still its own.
    fn paint_histogram(&self, f: &mut Frame, scale: &PriceScale, values: &[Option<f64>], i0: usize, i1: usize, owner: &str, color: Option<Color>, bars: Option<&[u32]>, cut: Option<(f64, f64)>) {
        let zero = scale.y(0.0) as f32;
        let (even, own) = (self.column(f.dpr), self.slot_columns(i0, i1, f.dpr));
        let (above, below) = self.histogram_inks(owner, color);
        for (i, v) in values.iter().enumerate().take(i1.saturating_add(1)).skip(i0) {
            let Some(v) = *v else { continue };
            let y = scale.y(v) as f32;
            let x = f.snap(self.time.x(i as f64) as f32);
            let w = own.as_ref().and_then(|w| w.get(i - i0).copied()).unwrap_or(even);
            let ink = match bars.and_then(|b| b.get(i).copied()) {
                Some(0) => continue,
                Some(1) => above,
                Some(2) => below,
                Some(c) => self.ink(c),
                None if v >= 0.0 => above,
                None => below,
            };
            let over = cut.filter(|(lo, hi)| v > *hi || v < *lo).map(|(lo, hi)| scale.y(v.clamp(lo, hi)) as f32);
            let y = over.unwrap_or(y);
            // A cut bar simply reaches the pane's edge, no mark (owner, 2026-12-21: the break read as a stray
            // square); its own figure is in the legend and on hover.
            f.crisp_rect(x - w / 2.0, y.min(zero), w, (y - zero).abs().max(1.0 / f.dpr), ink);
        }
    }

    /// Where a drawing's point stands on the bars. On a timeframe longer than
    /// the one it was drawn at, on the middle of the bar holding its time: an entry at 08:00 on the 4H stands on that day's
    /// bar on the 1D, not a third of a bar past it. At its own timeframe and
    /// shorter ones, where it was put; and before the first bar and past the
    /// newest, between bar positions, so a box drawn out into the future keeps
    /// its length.
    fn drawing_logical(&self, shape: &DrawingShape, time: f64) -> Option<f64> {
        let logical = self.logical_of(time)?;
        let longer = shape.timeframe.is_some_and(|tf| bar_span(tf) < bar_span(self.timeframe));
        let newest = self.bar(self.total_bars().checked_sub(1)?)?.time;
        let held = self.times.first().is_some_and(|first| time >= *first) && time < self.timeframe.end_at(newest, self.session_anchor) as f64;
        Some(if longer && held { logical.floor() } else { logical })
    }

    /// The pane a drawing stands in, when it is on the chart: its study's or its
    /// script's, gone with it and back when it is.
    fn pane_of(&self, shape: &DrawingShape) -> Option<usize> {
        let group = match &shape.style.pane {
            None => return Some(0),
            Some(PaneKey::Study(group)) => *group,
            Some(PaneKey::Script(kind)) => self.formulas.iter().find(|s| matches!(s.group, Group::Formula(_)) && s.id.split(':').next() == Some(kind.as_str()))?.group,
        };
        self.panes.iter().position(|p| p.group == group && !p.over)
    }

    /// The key a drawing placed in pane `index` is kept by: none for the price pane;
    /// a script's pane by the script, not by its place among the chart's scripts.
    fn group_of(&self, index: usize) -> Option<PaneKey> {
        let group = self.panes.get(index).filter(|p| index > 0 && !p.over)?.group;
        match group {
            Group::Formula(_) => self.formulas.iter().find(|s| s.group == group).and_then(|s| s.id.split(':').next()).and_then(PaneKey::parse),
            _ => Some(PaneKey::Study(group)),
        }
    }

    fn created(&mut self, kind: DrawingKind, points: Vec<Anchor>) {
        let pane = self.group_of(self.draw_pane);
        self.events.push(Event::DrawingCreated { kind, points, pane });
    }

    /// The drawing being placed, in its pane, as the tool's style has it.
    fn draft_of(&self, kind: DrawingKind, points: Vec<Anchor>) -> DrawingShape {
        DrawingShape { style: DrawingStyle { pane: self.group_of(self.draw_pane), ..self.tool_style.clone() }, ..DrawingShape::new(None, kind, points) }
    }

    fn place<'a>(&self, shape: &'a DrawingShape, draft: bool) -> Option<Placed<'a>> {
        let index = self.pane_of(shape)?;
        let pane = self.panes.get(index)?;
        let mut points = Vec::with_capacity(shape.points.len());
        for a in &shape.points {
            let x = self.time.x(self.drawing_logical(shape, a.time)?) as f32;
            let y = pane.scale.y(a.price) as f32;
            if !(x.is_finite() && y.is_finite()) {
                return None;
            }
            points.push((x, y));
        }
        if shape.style.from_last && shape.kind == DrawingKind::Horizontal {
            // From the last bar to the axis; none once that bar is scrolled off to the right.
            let x = self.time.x(self.total_bars().checked_sub(1)? as f64) as f32;
            if x > pane.plot.right() {
                return None;
            }
            points.first_mut()?.0 = x.min(pane.plot.right() - FROM_LAST_PX).max(pane.plot.x);
        }
        let bars = match (shape.points.first(), shape.points.get(1)) {
            (Some(a), Some(b)) => (self.drawing_logical(shape, b.time)? - self.drawing_logical(shape, a.time)?).round() as i64,
            _ => 0,
        };
        let last = self.candles.last().map(|c| c.close);
        // A lower pane's values read to two places, as its axis has them.
        let precision = if index == 0 { self.precision() } else { 2 };
        // A fill's arrow at its bar: a little under the low, or over the high, whatever its price.
        if shape.style.at_bar && index == 0 && matches!(shape.kind, DrawingKind::MarkUp | DrawingKind::MarkDown) {
            let bar = shape.points.first().and_then(|a| self.drawing_logical(shape, a.time)).and_then(|l| self.bar(l.round().max(0.0) as usize));
            if let (Some(b), Some(p)) = (bar, points.first_mut()) {
                p.1 = if shape.kind == DrawingKind::MarkUp { pane.scale.y(b.low) as f32 + 4.0 } else { pane.scale.y(b.high) as f32 - 4.0 };
            }
        }
        let fit = if shape.kind == DrawingKind::Regression && shape.points.len() >= 2 { self.regression(shape, &pane.scale) } else { None };
        let (series, bands) = match shape.kind {
            DrawingKind::AnchoredVwap => self.anchored_vwap(shape, &pane.scale),
            DrawingKind::BarsPattern if shape.points.len() >= 3 => (self.bars_pattern(shape, &pane.scale), Vec::new()),
            _ => (Vec::new(), Vec::new()),
        };
        let profile = match shape.kind {
            DrawingKind::VolumeProfile if shape.points.len() >= 2 => self.volume_profile(shape, &pane.scale),
            DrawingKind::AnchoredProfile => self.volume_profile(shape, &pane.scale),
            _ => None,
        };
        let bar_px = self.time.bar_spacing as f32;
        Some(Placed { shape, points, selected: !draft && shape.id.is_some_and(|id| self.is_picked(id)), draft, hovered: false, ready: false, bars, scale: pane.scale, precision, last, plot: pane.plot, fit, series, bar_px, bands, profile, billions: index == 0 && self.billions })
    }

    /// A bars pattern's copy: each bar between its first two times, moved on as
    /// many bars as the third point is from the first and shifted so the first
    /// bar opens at the third point's price; a ratio under a log scale.
    fn bars_pattern(&self, shape: &DrawingShape, scale: &PriceScale) -> Vec<(f32, f32, f32)> {
        const MOST: usize = 500;
        let (Some(la), Some(lb), Some(lc)) = (self.drawing_logical(shape, shape.points[0].time), self.drawing_logical(shape, shape.points[1].time), self.drawing_logical(shape, shape.points[2].time)) else { return Vec::new() };
        let last = self.total_bars().saturating_sub(1) as f64;
        let (i0, i1) = (la.min(lb).round().max(0.0) as usize, la.max(lb).round().min(last) as usize);
        let Some(first) = self.bar(i0) else { return Vec::new() };
        let shift = scale.transform(shape.points[2].price) - scale.transform(first.open);
        let at = |p: f64| scale.y(scale.untransform(scale.transform(p) + shift)) as f32;
        let mut out = Vec::new();
        for (k, i) in (i0..=i1).take(MOST).enumerate() {
            let Some(b) = self.bar(i) else { break };
            let x = self.time.x(lc.round() + k as f64) as f32;
            out.push((x, at(b.high), at(b.low)));
            out.push((x, at(b.open), at(b.close)));
        }
        out
    }

    /// The VWAP from the anchor's bar to the newest, a point a bar, and its
    /// bands beside it, drawn only where the chart shows them: the sums still
    /// start at the anchor. Bands at multiples of the volume-weighted deviation
    /// of price around it, or at percents of it, as the VWAP study draws them.
    fn anchored_vwap(&self, shape: &DrawingShape, scale: &PriceScale) -> (Vec<(f32, f32, f32)>, Vec<[f32; 6]>) {
        let Some(n) = self.total_bars().checked_sub(1) else { return (Vec::new(), Vec::new()) };
        let Some(at) = self.drawing_logical(shape, shape.points[0].time) else { return (Vec::new(), Vec::new()) };
        let style = &shape.style;
        let multiples: Vec<Option<f64>> = style.vwap_bands().iter().map(|l| Some(l.value.abs()).filter(|_| l.on)).collect();
        let first = at.round().max(0.0) as usize;
        let (from, to) = (self.time.logical(0.0).floor().max(0.0) as usize, (self.time.logical(f64::from(self.width)).ceil().max(0.0) as usize).min(n));
        let (mut pv, mut squares, mut v) = (0.0, 0.0, 0.0);
        let (mut out, mut bands) = (Vec::new(), Vec::new());
        for i in first..=to {
            let Some(b) = self.bar(i) else { break };
            let x = source_price(usize::from(style.source), [b.open, b.high, b.low, b.close, b.volume]);
            pv += x * b.volume;
            squares += x * x * b.volume;
            v += b.volume;
            if i + 1 >= from && v > 0.0 {
                let mid = pv / v;
                let dev = (squares / v - mid * mid).max(0.0).sqrt();
                let y = |k: f64| scale.y(if style.band_percent { mid * (1.0 + k / 100.0) } else { mid + k * dev }) as f32;
                let mut row = [f32::NAN; 6];
                for (j, k) in multiples.iter().enumerate().take(3) {
                    if let Some(k) = k {
                        (row[2 * j], row[2 * j + 1]) = (y(*k), y(-*k));
                    }
                }
                out.push((self.time.x(i as f64) as f32, scale.y(mid) as f32, 0.0));
                bands.push(row);
            }
        }
        (out, bands)
    }

    /// The volume traded between a profile's two times, or from its anchor to
    /// the newest bar, in rows of price: each bar's spread evenly over its range
    /// and split into buying and selling by its taker flow, or by where it
    /// closed in its range where the exchange gives none. With the POC and value
    /// area of the whole, and as they stood at each bar when those are drawn.
    fn volume_profile(&self, shape: &DrawingShape, scale: &PriceScale) -> Option<Profile> {
        const MOST_ROWS: usize = 1000;
        let style = &shape.style.profile;
        let last = self.total_bars().checked_sub(1)?;
        let la = self.drawing_logical(shape, shape.points[0].time)?;
        let lb = match shape.points.get(1) {
            Some(p) if shape.kind == DrawingKind::VolumeProfile => self.drawing_logical(shape, p.time)?,
            _ => last as f64,
        };
        let (i0, i1) = (la.min(lb).ceil().max(0.0) as usize, (la.max(lb).floor().max(0.0) as usize).min(last));
        let bars: Vec<(Bar, f64)> = (i0..=i1)
            .filter_map(|i| {
                let b = self.bar(i)?;
                let taker = self.candles.get(i).and_then(|c| c.taker_buy).filter(|_| !b.live);
                Some((b, bar_delta(b.volume, taker, b.high, b.low, b.close).0))
            })
            .collect();
        let lo = bars.iter().map(|b| b.0.low).reduce(f64::min)?;
        let hi = bars.iter().map(|b| b.0.high).reduce(f64::max)?;
        if !(hi > lo) {
            return None;
        }
        let (lo, step) = if style.by_ticks {
            let tick = 10f64.powi(-(self.precision() as i32)) * f64::from(style.rows);
            let step = tick.max((hi - lo) / MOST_ROWS as f64);
            ((lo / step).floor() * step, step)
        } else {
            (lo, (hi - lo) / f64::from(style.rows))
        };
        let rows = (((hi - lo) / step).ceil() as usize).clamp(1, MOST_ROWS);
        let (mut buy, mut sell, mut total) = (vec![0.0f64; rows], vec![0.0f64; rows], vec![0.0f64; rows]);
        let row_of = |p: f64| (((p - lo) / step).floor().max(0.0) as usize).min(rows - 1);
        let developing = style.dev_poc.on || style.dev_va.on;
        let mid_y = |r: usize| scale.y(lo + step * (r as f64 + 0.5)) as f32;
        let mut path = Vec::new();
        for (k, (b, delta)) in bars.iter().enumerate() {
            let bought = if b.volume > 0.0 { ((b.volume + delta) / 2.0).within(0.0, b.volume) / b.volume } else { 0.0 };
            let (r0, r1) = (row_of(b.low), row_of(b.high));
            let span = b.high - b.low;
            for r in r0..=r1 {
                let share = if span > 0.0 { ((b.high.min(lo + step * (r + 1) as f64) - b.low.max(lo + step * r as f64)).max(0.0)) / span } else { 1.0 };
                let v = b.volume * share;
                buy[r] += v * bought;
                sell[r] += v * (1.0 - bought);
                total[r] += v;
            }
            if developing {
                let poc = (0..rows).fold(0, |m, r| if total[r] > total[m] { r } else { m });
                let (va_lo, va_hi) = value_area(&total, poc, style.value_area);
                path.push((self.time.x((i0 + k) as f64) as f32, mid_y(poc), scale.y(lo + step * (va_hi + 1) as f64) as f32, scale.y(lo + step * va_lo as f64) as f32));
            }
        }
        if total.iter().all(|v| *v <= 0.0) {
            return None;
        }
        let poc = (0..rows).fold(0, |m, r| if total[r] > total[m] { r } else { m });
        let va = value_area(&total, poc, style.value_area);
        let (x0, x1) = (self.time.x(la) as f32, self.time.x(lb) as f32);
        Some(Profile {
            rows: (0..rows).map(|r| (scale.y(lo + step * (r + 1) as f64) as f32, scale.y(lo + step * r as f64) as f32, buy[r], sell[r])).collect(),
            poc,
            va,
            x0: x0.min(x1),
            x1: x0.max(x1),
            developing: path,
            levels: [lo + step * (poc as f64 + 0.5), lo + step * (va.1 + 1) as f64, lo + step * va.0 as f64],
        })
    }

    /// The closes between a regression's two times fitted to a line, and the
    /// bands two standard deviations of what is left either side, on screen.
    fn regression(&self, shape: &DrawingShape, scale: &PriceScale) -> Option<[(f32, f32); 6]> {
        let la = self.drawing_logical(shape, shape.points[0].time)?;
        let lb = self.drawing_logical(shape, shape.points[1].time)?;
        let (lo, hi) = (la.min(lb), la.max(lb));
        let last = self.total_bars().checked_sub(1)? as f64;
        let (i0, i1) = (lo.ceil().max(0.0) as usize, hi.floor().min(last) as usize);
        if i1 <= i0 {
            return None;
        }
        let (mut n, mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for i in i0..=i1 {
            let y = self.bar(i)?.close;
            let x = i as f64;
            n += 1.0;
            sx += x;
            sy += y;
            sxx += x * x;
            sxy += x * y;
        }
        let den = n * sxx - sx * sx;
        let slope = if den.abs() > f64::EPSILON { (n * sxy - sx * sy) / den } else { 0.0 };
        let at = |x: f64| (sy - slope * sx) / n + slope * x;
        let var = (i0..=i1).filter_map(|i| self.bar(i).map(|b| (b.close - at(i as f64)).powi(2))).sum::<f64>() / n;
        let dev = 2.0 * var.sqrt();
        let (xa, xb) = (self.time.x(la) as f32, self.time.x(lb) as f32);
        let pt = |x: f32, logical: f64, off: f64| (x, scale.y(at(logical) + off) as f32);
        Some([pt(xa, la, 0.0), pt(xb, lb, 0.0), pt(xa, la, dev), pt(xb, lb, dev), pt(xa, la, -dev), pt(xb, lb, -dev)])
    }

    // ------------------------------------------------------------------ legend

    pub fn legend(&self) -> Legend {
        let n = self.total_bars();
        let Some(pane) = self.panes.first() else { return Legend::default() };
        if n == 0 {
            return Legend::default();
        }
        let hovered = self.crosshair.filter(|(x, y)| *x >= 0.0 && *x < pane.plot.w && *y >= 0.0 && *y < self.time_axis_top()).and_then(|(x, _)| self.time.nearest_bar(f64::from(x)));
        let index = hovered.unwrap_or(n - 1);
        let Some(b) = self.bar(index) else { return Legend::default() };
        let fp = |v: f64| self.price_text(v, 0.0);
        let diff = b.close - b.open;
        let pct = if b.open == 0.0 { 0.0 } else { diff / b.open * 100.0 };
        let sign = if diff > 0.0 { "+" } else { "" };
        // Indicators stop at the last closed bar; hovering the forming one reads that.
        let at = index.min(self.candles.len().saturating_sub(1));
        let values = self
            .visible_studies()
            .flat_map(|(_, s)| {
                let levels = if s.kind == StudyKind::VisibleProfile { self.profile_levels.get() } else { None };
                s.lines.iter().map(move |l| {
                    // A series that runs into the forming bar is read there.
                    let i = if l.values.len() > self.candles.len() { index } else { at };
                    let value = levels.map_or_else(|| l.values.get(i).copied().flatten(), |p| ["poc", "vah", "val"].iter().position(|k| *k == l.key).and_then(|at| p[at]));
                    (format!("{}:{}", s.id, l.key), value.map_or("—".to_string(), |v| self.format_value(s.group, v)))
                })
            })
            .collect();
        Legend {
            index: Some(index),
            time: b.time,
            ohlc: format!("O{}  H{}  L{}  C{}", fp(b.open), fp(b.high), fp(b.low), fp(b.close)),
            change: format!("{sign}{} ({sign}{}%)", fp(diff), tradoor_core::format::fixed(pct, 2)),
            up: diff >= 0.0,
            volume: format!("Vol {}", format_turnover(b.volume)),
            values,
            cursor: self
                .crosshair
                .filter(|(x, y)| matches!(self.drag, Drag::None) && *x >= 0.0 && *x < pane.plot.w && *y >= pane.plot.y && *y <= pane.plot.bottom())
                .map(|(_, y)| (y, pane.scale.price(f64::from(y)))),
            axis_x: pane.plot.w,
            bar_x: hovered.map(|i| self.page_x(self.time.x(i as f64) as f32)),
            alert: self.crosshair.filter(|_| self.tool.is_none() && matches!(self.drag, Drag::None)).and_then(|(x, y)| self.alert_handle_at(x, y)),
            live: self.crosshair.filter(|_| self.tool.is_none() && matches!(self.drag, Drag::None)).and_then(|(x, y)| self.live_at(x, y)),
            flow: self.crosshair.filter(|_| self.tool.is_none() && matches!(self.drag, Drag::None)).and_then(|(x, y)| self.flow_at(x, y)).map(|(i, x, y)| (i, self.page_x(x), y)),
            event: self.crosshair.filter(|_| self.tool.is_none() && matches!(self.drag, Drag::None)).and_then(|(x, y)| self.event_at(x, y)).map(|(i, x, y)| (i, self.page_x(x), y)),
            footprint: self.crosshair.filter(|_| self.tool.is_none() && matches!(self.drag, Drag::None)).and_then(|(x, y)| self.footprint_at(x, y)).map(|c| FootprintCell { x: self.page_x(c.x), ..c }),
            tpo: self
                .tpo_hovered()
                .filter(|_| self.tool.is_none())
                .and_then(|(k, bar)| tpo::hover(self.tpo_profiles.as_ref()?, &self.tpo_settings, k, self.bar(bar).map(|b| (bar, b.time)))),
            mark: mark_at(pane.plot, self.table_top().unwrap_or(pane.plot.bottom())).filter(|_| self.page_mark).map(|(x, y)| (self.page_x(x), y, self.theme.ribbon_fast, self.theme.bear)),
            // A volume band is no strip of its own: its legend row stands with the price pane's.
            panes: self.stacked().into_iter().filter(|(g, _, over)| !(*over && self.is_band(*g))).map(|(g, y, over)| (g.as_str(), y, over)).collect(),
            table: self.price_table_bottom(),
        }
    }

    /// A study's figure as its pane labels it: the instrument's decimals for
    /// price, two for the rest, and `5.327M` for open interest.
    fn format_value(&self, group: Group, v: f64) -> String {
        match group {
            Group::Price => self.price_text(v, 0.0),
            Group::Oi | Group::Delta | Group::Cvd | Group::Volume => format_compact(v),
            // A formula's own pane holds whatever it works out: decimals by its size, read with no logarithm.
            // Ten thousand and up as 85.34K, 420.8M, 1.49B: a CVD in dollars runs to ten digits.
            Group::Formula(_) if v.abs() >= 1e4 => format_compact(v),
            Group::Formula(_) => {
                let a = v.abs();
                format_price(v, Some(if a >= 100.0 { 2 } else if a >= 1.0 { 3 } else if a >= 0.01 { 4 } else { 6 }))
            }
            _ => format_price(v, Some(2)),
        }
    }

    pub fn studies_meta(&self) -> Vec<StudyMeta> {
        let mut visible = 0usize;
        let mut metas: Vec<StudyMeta> = self
            .studies
            .iter()
            .zip(&self.study_specs)
            .map(|(s, spec)| {
                let hidden = self.hidden.contains(&s.id);
                let index = visible;
                if !hidden {
                    visible += 1;
                }
                // A hidden study holds no lines; its settings still list them, from no bars at all.
                let unread = hidden.then(|| compute_study_with(spec, &[], &StudyInputs::default()));
                let lines = unread.as_ref().map_or(&s.lines, |u| &u.lines);
                StudyMeta {
                    id: s.id.clone(),
                    label: s.label.clone(),
                    group: self.pane_group(s).as_str(),
                    hidden,
                    lines: lines
                        .iter()
                        .enumerate()
                        .map(|(li, l)| (format!("{}:{}", s.id, l.key), l.label.clone(), self.line_color(&s.id, l, index, li), if l.style == LineStyle::None { 0.0 } else { self.styles.of(&s.id, l.key).width.unwrap_or(l.width) }, own_type(l).map_or(0, PlotType::code)))
                        .collect(),
                    fills: Vec::new(),
                    stats: s.stats.iter().map(|(k, v)| (k.to_string(), v.clone())).collect(),
                }
            })
            .collect();
        // The formulas after the studies, as the chart draws them.
        for s in &self.formulas {
            let hidden = self.hidden.contains(&s.id);
            let index = visible;
            if !hidden {
                visible += 1;
            }
            metas.push(StudyMeta {
                id: s.id.clone(),
                label: s.label.clone(),
                group: s.group.as_str(),
                hidden,
                lines: s.lines.iter().enumerate().map(|(li, l)| (format!("{}:{}", s.id, l.key), l.label.clone(), self.shown_color(&s.id, l, index, li), self.styles.of(&s.id, l.key).width.unwrap_or(l.width), own_type(l).map_or(0, PlotType::code))).collect(),
                fills: s.fills.iter().map(|fill| (format!("{}:{}", s.id, fill.key), self.fill_label(s, fill), self.fill_color(s, fill))).collect(),
                stats: s.stats.iter().map(|(k, v)| (k.to_string(), v.clone())).collect(),
            });
        }
        metas
    }

    // ------------------------------------------------------------------ interaction

    fn pane_at(&self, y: f32) -> Option<usize> {
        self.panes.iter().position(|p| !p.over && y >= p.plot.y && y < p.plot.bottom())
    }

    fn zone(&self, x: f32, y: f32) -> Zone {
        if self.panes.is_empty() || x < 0.0 || y < 0.0 || x > self.width || y > self.height {
            return Zone::Outside;
        }
        // A line between two panes with height: none at the foot of a maximized pane, over the ones it hid.
        let grab = if self.touch_input { TABLE_EDGE_TOUCH } else { SEPARATOR_GRAB };
        if let Some(i) = (0..self.panes.len()).find(|&i| self.pane_over(i).is_some() && (y - self.panes[i].plot.y).abs() <= grab) {
            return Zone::Separator(i);
        }
        let plot_w = self.plot_width();
        if y >= self.time_axis_top() {
            return if x < plot_w { Zone::TimeAxis } else { Zone::Outside };
        }
        match self.pane_at(y) {
            Some(p) if x < plot_w => Zone::Plot(p),
            Some(p) => Zone::PriceAxis(p),
            None => Zone::Outside,
        }
    }

    fn anchor_at(&self, x: f32, y: f32) -> Option<Anchor> {
        self.anchor_in(self.draw_pane, x, y)
    }

    fn anchor_in(&self, pane: usize, x: f32, y: f32) -> Option<Anchor> {
        let pane = self.panes.get(pane)?;
        let time = self.time_of(self.time.logical(f64::from(x)))?;
        let price = pane.scale.price(f64::from(y));
        (time.is_finite() && price.is_finite()).then_some(Anchor { time, price })
    }

    /// An anchor where the pointer is, pulled by the magnet when it is on.
    fn point_at(&self, x: f32, y: f32) -> Option<Anchor> {
        self.point_in(self.draw_pane, x, y)
    }

    fn point_in(&self, pane: usize, x: f32, y: f32) -> Option<Anchor> {
        let raw = self.anchor_in(pane, x, y)?;
        let magnet = self.magnet_now();
        if magnet == Magnet::Off {
            return Some(raw);
        }
        // A lower pane has no candles to hold on to: its indicator's values at the bar instead.
        if pane > 0 {
            let view = self.panes.get(pane)?;
            let slot = self.time.logical(f64::from(x)).round();
            let i = slot.max(0.0) as usize;
            let Some(bar) = self.bar(i).filter(|_| slot >= 0.0) else { return Some(raw) };
            let distance = |v: f64| (view.scale.y(v) as f32 - y).abs();
            let values = self.studies.iter().chain(&self.formulas).filter(|s| s.group == view.group).flat_map(|s| s.lines.iter().filter_map(|l| l.values.get(i).copied().flatten()));
            let Some(nearest) = values.filter(|v| v.is_finite()).min_by(|a, b| distance(*a).total_cmp(&distance(*b))) else { return Some(raw) };
            return Some(if magnet == Magnet::Strong || distance(nearest) <= MAGNET_PX { Anchor { time: bar.time as f64, price: nearest } } else { raw });
        }
        let pane = self.panes.first()?;
        let on_tick = Anchor { price: self.on_tick(raw.price), ..raw };
        let n = self.total_bars();
        let slot = self.time.logical(f64::from(x)).round();
        // Past the last bar there is no candle to hold on to: a whole tick is all.
        if n == 0 || slot < 0.0 || slot > (n - 1) as f64 {
            return Some(on_tick);
        }
        let Some(bar) = self.bar(slot as usize) else { return Some(on_tick) };
        let distance = |p: f64| (pane.scale.y(p) as f32 - y).abs();
        let nearest = [bar.open, bar.high, bar.low, bar.close].into_iter().min_by(|a, b| distance(*a).total_cmp(&distance(*b))).unwrap_or(raw.price);
        let price = if magnet == Magnet::Strong || distance(nearest) <= MAGNET_PX { nearest } else { on_tick.price };
        Some(Anchor { time: bar.time as f64, price })
    }

    /// The handle nearest (`x`, `y`) of those within reach: a small box's stand within one's reach together.
    fn nearest_handle(&self, placed: &Placed, x: f32, y: f32) -> Option<usize> {
        let reach = if self.touch_input { HANDLE_TOUCH } else { HANDLE_HIT };
        let far = |p: &(f32, f32)| (p.0 - x).hypot(p.1 - y);
        drawings::handles(placed).iter().map(far).enumerate().filter(|(_, d)| *d <= reach).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
    }

    /// An anchor handle of the selected drawing under the pointer.
    fn handle_at(&self, x: f32, y: f32) -> Option<(i64, usize)> {
        let id = self.selected.filter(|_| self.also.is_empty())?;
        let shape = self.drawings.iter().find(|d| d.id == Some(id)).filter(|d| d.kind != DrawingKind::Brush && !d.style.locked)?;
        let placed = self.place(shape, false)?;
        let hit = self.nearest_handle(&placed, x, y)?;
        Some((id, hit))
    }

    /// What a handle does, as its arrows say it: a box's side goes sideways, its top and foot up and down, a corner
    /// slantwise; a position's stop and target up and down, its end sideways. Any other is `usual`.
    fn handle_cursor(&self, id: i64, index: usize, usual: Cursor) -> Cursor {
        let Some(placed) = self.drawings.iter().find(|d| d.id == Some(id)).and_then(|d| self.place(d, false)) else { return usual };
        match (placed.shape.kind, index) {
            (DrawingKind::Rect, 4 | 5) => Cursor::ColResize,
            (DrawingKind::Rect, 6 | 7) => Cursor::NsResize,
            (DrawingKind::Rect, _) => {
                let at = drawings::handles(&placed);
                match (at.get(index), at.get(index ^ 1)) {
                    (Some(a), Some(b)) if (a.0 - b.0) * (a.1 - b.1) < 0.0 => Cursor::NeswResize,
                    _ => Cursor::NwseResize,
                }
            }
            (DrawingKind::Long | DrawingKind::Short, 1 | 2) => Cursor::NsResize,
            (DrawingKind::Long | DrawingKind::Short, 3) => Cursor::ColResize,
            _ => usual,
        }
    }

    /// A side or a corner of the picked note's frame under the pointer, the nearest: a short one's stand close together.
    fn grip_at(&self, x: f32, y: f32) -> Option<(i64, Grip, NoteSize)> {
        let id = self.selected.filter(|_| self.tool.is_none() && self.also.is_empty())?;
        let shape = self.drawings.iter().find(|d| d.id == Some(id) && !d.style.locked)?;
        let placed = self.place(shape, false)?;
        let reach = if self.touch_input { GRIP_TOUCH } else { GRIP_HIT };
        let far = |p: (f32, f32)| (p.0 - x).hypot(p.1 - y);
        let (grip, _) = drawings::note_grips(&placed).into_iter().filter(|(_, p)| far(*p) <= reach).min_by(|a, b| far(a.1).total_cmp(&far(b.1)))?;
        Some((id, grip, drawings::note_size(&placed, grip)?))
    }

    /// A note with `grip` of its frame dragged from `start` to (`x`, `y`). A text keeps the other side and, but for
    /// its upper corners, its top where they were; the others hang on what they point at.
    fn size_note(&mut self, id: i64, grip: Grip, was: NoteSize, start: (f32, f32), (x, y): (f32, f32)) {
        let Some(i) = self.drawings.iter().position(|d| d.id == Some(id)) else { return };
        let (wrap, size) = was.dragged(grip, x - start.0, y - start.1, self.drawings[i].kind == DrawingKind::Signpost);
        let style = &mut self.drawings[i].style;
        (style.wrap, style.wrap_w, style.text_size) = (wrap.is_some(), wrap.or(style.wrap_w), Some(size));
        if self.drawings[i].kind == DrawingKind::Text {
            if let Some((now, foot)) = self.place(&self.drawings[i], false).and_then(|p| Some((drawings::note_size(&p, grip)?, p.plot.bottom() - 8.0))) {
                let (a, b) = (was.frame, now.frame);
                let dx = if grip.x < 0 { a.2 - b.2 } else { a.0 - b.0 };
                // Down from its top, but not out of its pane: from there up.
                let dy = if grip.y < 0 { a.3 - b.3 } else { (a.1 - b.1).min((foot - b.3).max(a.3 - b.3)) };
                self.move_shape(id, (b.0, b.1), (b.0 + dx, b.1 + dy));
            }
        }
        self.touch();
    }

    /// A text has one point: taken by it or by its words, it moves as a whole, free of the magnet.
    fn is_text(&self, id: i64) -> bool {
        self.drawings.iter().any(|d| d.id == Some(id) && d.kind == DrawingKind::Text)
    }

    /// The drawing a drag from here moves without its being picked first, as in TradingView: the one
    /// under the pointer, and the handle of it there. Not for a finger, which pans past drawings
    /// and picks with a tap; not the page's own shapes (an order's or a position's lines, whose move is a
    /// trade: `PAGE_SHAPES`) but one that says so (`grab`: a stop only planned), nor one covering much of its pane, past which the chart could not be panned.
    fn grab_at(&self, x: f32, y: f32) -> Option<(i64, Option<usize>)> {
        if self.tool.is_some() || self.touch_input || self.alert_at(x, y).is_some() {
            return None;
        }
        let id = self.drawing_at(x, y).filter(|id| !self.is_picked(*id))?;
        let shape = self.drawings.iter().find(|d| d.id == Some(id)).filter(|d| id > PAGE_SHAPES || d.style.grab)?;
        let placed = self.place(shape, false)?;
        let handle = self.nearest_handle(&placed, x, y).filter(|_| !matches!(shape.kind, DrawingKind::Brush | DrawingKind::Text));
        if handle.is_none() {
            const GRID: (usize, usize) = (12, 8);
            let at = |i: usize, n: usize, from: f32, len: f32| from + len * (i as f32 + 0.5) / n as f32;
            let p = placed.plot;
            let covered = (0..GRID.0 * GRID.1).filter(|k| drawings::distance(&placed, (at(k % GRID.0, GRID.0, p.x, p.w), at(k / GRID.0, GRID.1, p.y, p.h)), p) <= HIT_TOLERANCE).count();
            if covered as f32 > (GRID.0 * GRID.1) as f32 * GRAB_COVER {
                return None;
            }
        }
        Some((id, handle))
    }

    fn select(&mut self, id: Option<i64>) {
        if id.is_some() {
            self.selected_alert = None;
        }
        self.pick_also(Vec::new());
        if self.selected != id {
            self.selected = id;
            self.events.push(Event::SelectionChanged(id));
            self.touch();
        }
    }

    fn move_anchor(&mut self, id: i64, index: usize, x: f32, y: f32) {
        self.draw_pane = self.drawings.iter().find(|d| d.id == Some(id)).and_then(|d| self.pane_of(d)).unwrap_or(0);
        let Some(mut anchor) = self.point_at(x, y) else { return };
        // Shift keeps a line level, upright or at 45 degrees from its other end, and a box square.
        if let Some(d) = self.drawings.iter().find(|d| d.id == Some(id)).filter(|d| self.shift && index < 2 && d.points.len() >= 2) {
            let other = d.points[1 - index];
            match d.kind {
                DrawingKind::Fib | DrawingKind::Measure => anchor.price = other.price,
                DrawingKind::Trendline | DrawingKind::Channel => anchor = self.true_to(other, anchor, false),
                DrawingKind::Rect | DrawingKind::Ellipse => anchor = self.true_to(other, anchor, true),
                _ => {}
            }
        }
        // A channel's handles past its first line's ends work on screen, where its lines are parallel.
        let channel = self.drawings.iter().find(|d| d.id == Some(id)).filter(|d| d.kind == DrawingKind::Channel && d.points.len() == 3 && (2..=4).contains(&index));
        if let Some(placed) = channel.and_then(|d| self.place(d, false)) {
            let (a, b) = (placed.points[0], placed.points[1]);
            if index == 4 {
                // The first line's middle: that line moves, parallel; the second stays.
                self.move_points(id, &[0, 1], mid_point(a, b), (x, y));
                return;
            }
            // An end of the second line: the channel's end moves along the first line to it, and the second line to its height.
            let end = if index == 2 { a } else { b };
            let along = if (b.0 - a.0).abs() > f32::EPSILON { a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0) } else { end.1 };
            let Some(on_line) = self.anchor_in(self.draw_pane, x, along) else { return };
            if let Some(shape) = self.drawings.iter_mut().find(|d| d.id == Some(id)) {
                shape.points[index - 2] = on_line;
                shape.points[2] = anchor;
            }
            self.touch();
            return;
        }
        if let Some(shape) = self.drawings.iter_mut().find(|d| d.id == Some(id)) {
            if shape.kind == DrawingKind::Rect && shape.points.len() >= 2 {
                // Corners take both a time and a price; the sides' middles one of them.
                let p = &mut shape.points;
                match index {
                    0 => p[0] = anchor,
                    1 => p[1] = anchor,
                    2 => (p[0].time, p[1].price) = (anchor.time, anchor.price),
                    3 => (p[1].time, p[0].price) = (anchor.time, anchor.price),
                    4 => p[0].time = anchor.time,
                    5 => p[1].time = anchor.time,
                    6 => p[0].price = anchor.price,
                    _ => p[1].price = anchor.price,
                }
            } else if shape.kind == DrawingKind::Channel && index == 5 && shape.points.len() == 3 {
                // The second line's middle sets how far it runs from the first.
                shape.points[2] = anchor;
            } else if shape.kind.is_position() && shape.points.len() == 3 {
                // Left-edge handles set the three prices, the right one the width.
                let p = &mut shape.points;
                let mut left = p.iter().map(|a| a.time).fold(f64::INFINITY, f64::min);
                let mut right = p.iter().map(|a| a.time).fold(f64::NEG_INFINITY, f64::max);
                match index {
                    0 => {
                        p[0].price = anchor.price;
                        if anchor.time < right {
                            left = anchor.time;
                        }
                    }
                    1 => p[1].price = anchor.price,
                    2 => p[2].price = anchor.price,
                    _ if anchor.time > left => right = anchor.time,
                    _ => {}
                }
                p[0].time = left;
                p[1].time = right;
                p[2].time = right;
            } else {
                if let Some(point) = shape.points.get_mut(index) {
                    *point = anchor;
                }
            }
        }
        self.touch();
    }

    /// With Shift held, the next anchor of a line sits level with the one before, straight above it or at
    /// 45 degrees to it, and a rectangle is a square, an ellipse a circle.
    fn constrain(&self, kind: DrawingKind, before: &[Anchor], mut a: Anchor) -> Anchor {
        if let Some(prev) = before.last().filter(|_| self.shift) {
            match kind {
                DrawingKind::Fib | DrawingKind::Measure => a.price = prev.price,
                DrawingKind::Trendline | DrawingKind::Path => a = self.true_to(*prev, a, false),
                DrawingKind::Channel if before.len() == 1 => a = self.true_to(*prev, a, false),
                DrawingKind::Rect | DrawingKind::Ellipse if before.len() == 1 => a = self.true_to(*prev, a, true),
                _ => {}
            }
        }
        a
    }

    /// Shift's hold on `a`, on screen: level with, straight above or at 45 degrees to `from`, whichever is
    /// nearest; or, `square`, as far up or down from it as along. It stays on its bar.
    fn true_to(&self, from: Anchor, a: Anchor, square: bool) -> Anchor {
        let Some(scale) = self.panes.get(self.draw_pane).map(|p| p.scale) else { return a };
        let x = |t: f64| self.logical_of(t).map(|l| self.time.x(l));
        let (Some(x0), Some(x1)) = (x(from.time), x(a.time)) else { return a };
        let (y0, y1) = (scale.y(from.price), scale.y(a.price));
        let (dx, dy) = (x1 - x0, y1 - y0);
        let steps = if square { 1 } else { (dy.abs().atan2(dx.abs()) / std::f64::consts::FRAC_PI_4).round() as i32 };
        match steps {
            0 => Anchor { price: from.price, ..a },
            1 => Anchor { price: scale.price(y0 + dx.abs().copysign(dy)), ..a },
            _ => Anchor { time: from.time, ..a },
        }
    }

    /// Where a drawing dragged from `start` goes: with Shift, only along or only up and down.
    fn straight(&self, start: (f32, f32), to: (f32, f32)) -> (f32, f32) {
        match self.shift {
            true if (to.0 - start.0).abs() >= (to.1 - start.1).abs() => (to.0, start.1),
            true => (start.0, to.1),
            false => to,
        }
    }

    /// Shift a whole drawing by a pointer move: along the bars, and by the same
    /// distance on the price axis — a ratio under a log scale.
    fn move_shape(&mut self, id: i64, from: (f32, f32), to: (f32, f32)) {
        self.move_points(id, &[], from, to);
    }

    /// `move_shape` for some of a drawing's anchors only; none named moves them all.
    fn move_points(&mut self, id: i64, only: &[usize], from: (f32, f32), to: (f32, f32)) {
        // The bars gone over, which need not be as wide as each other.
        let bars = self.time.logical(f64::from(to.0)) - self.time.logical(f64::from(from.0));
        self.shift_points(id, only, bars, (from.1, to.1));
    }

    /// `move_points` by some bars, and the price axis between two heights.
    fn shift_points(&mut self, id: i64, only: &[usize], bars: f64, (from, to): (f32, f32)) {
        let Some(index) = self.drawings.iter().position(|d| d.id == Some(id)) else { return };
        let Some(pane) = self.pane_of(&self.drawings[index]).and_then(|p| self.panes.get(p)).copied() else { return };
        let scale = pane.scale;
        let rise = scale.transform(scale.price(f64::from(to))) - scale.transform(scale.price(f64::from(from)));
        let moved: Vec<Anchor> = self.drawings[index]
            .points
            .iter()
            .enumerate()
            .map(|(i, p)| {
                if !only.is_empty() && !only.contains(&i) {
                    return *p;
                }
                Anchor {
                    time: self.logical_of(p.time).and_then(|l| self.time_of(l + bars)).unwrap_or(p.time),
                    price: scale.untransform(scale.transform(p.price) + rise),
                }
            })
            .collect();
        self.drawings[index].points = moved;
        self.touch();
    }

    fn drawing_at(&self, x: f32, y: f32) -> Option<i64> {
        self.drawing_near(x, y, false)
    }

    /// A written note's words and the plot they are cut off at, both where the page has them:
    /// what lays the caret over them while they are typed. None while its place is not on the chart.
    pub fn note_spot(&self, id: i64) -> Option<(drawings::NoteWords, Rect)> {
        let placed = self.place(self.drawings.iter().find(|d| d.id == Some(id))?, false)?;
        let mut words = drawings::note_words(&placed, &self.theme)?;
        // The scale on the left moves the whole plot over; a place scrolled off it goes with it.
        let by = self.page_x(placed.plot.x) - placed.plot.x;
        words.x += by;
        Some((words, Rect { x: placed.plot.x + by, ..placed.plot }))
    }

    /// The box round a drawing as it stands on the page, as much of it as its pane shows: what its toolbar and settings
    /// open beside. None while none of it is in sight.
    pub fn drawing_box(&self, id: i64) -> Option<Rect> {
        let placed = self.place(self.drawings.iter().find(|d| d.id == Some(id))?, false)?;
        let mut at = drawings::handles(&placed);
        at.extend(drawings::note_grips(&placed).into_iter().map(|(_, p)| p));
        if at.is_empty() {
            at.clone_from(&placed.points);
        }
        let over = |pick: fn(&(f32, f32)) -> f32| at.iter().map(pick).fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
        let ((left, right), (top, foot), plot) = (over(|p| p.0), over(|p| p.1), placed.plot);
        if !(right >= plot.x && left <= plot.right() && foot >= plot.y && top <= plot.bottom()) {
            return None;
        }
        let (left, right, top, foot) = (left.max(plot.x), right.min(plot.right()), top.max(plot.y), foot.min(plot.bottom()));
        Some(Rect { x: left + self.page_x(plot.x) - plot.x, y: top, w: right - left, h: foot - top })
    }

    /// The reader's own drawing under a right-click, a locked one too: its menu unlocks it.
    pub fn drawing_menu_at(&self, x: f32, y: f32) -> Option<i64> {
        if self.tool.is_some() || !matches!(self.zone(x, y), Zone::Plot(_)) {
            return None;
        }
        self.drawing_near(x, y, true).filter(|id| *id >= 0)
    }

    fn drawing_near(&self, x: f32, y: f32, locked: bool) -> Option<i64> {
        let (mut best, mut best_distance) = (None, HIT_TOLERANCE);
        for d in &self.drawings {
            let Some(placed) = self.place(d, false) else { continue };
            // Only where it is drawn: a line in a lower pane is not caught over the candles.
            if (placed.shape.style.locked && !(locked && d.id.is_some_and(|id| id >= 0))) || !placed.plot.contains(x, y) {
                continue;
            }
            let distance = drawings::distance(&placed, (x, y), placed.plot);
            // `<=`: later drawings are painted on top, so the visible one wins a tie.
            if distance <= best_distance {
                best_distance = distance;
                best = d.id;
            }
        }
        best
    }

    fn cursor_for(&self, x: f32, y: f32) -> Cursor {
        if self.tool.is_some() {
            return Cursor::Crosshair;
        }
        match self.drag {
            Drag::Press { panning: true, .. } => Cursor::Grabbing,
            Drag::Anchor { id, index, .. } => self.handle_cursor(id, index, Cursor::Move),
            Drag::Shape { .. } => Cursor::Move,
            Drag::Note { grip, .. } => grip_cursor(grip),
            Drag::Alert { .. } => Cursor::NsResize,
            Drag::Held => Cursor::Crosshair,
            Drag::PriceAxis { .. } => Cursor::NsResize,
            Drag::TimeAxis { .. } => Cursor::ColResize,
            Drag::Separator { .. } | Drag::Table { .. } => Cursor::RowResize,
            _ => match self.zone(x, y) {
                Zone::Separator(_) => Cursor::RowResize,
                Zone::Plot(0) if self.on_table_edge(y) => Cursor::RowResize,
                Zone::PriceAxis(0) if self.alert_badge_at(x, y).is_some_and(|id| self.selected_alert != Some(id)) && !self.touch_input => Cursor::Pointer,
                Zone::PriceAxis(_) => Cursor::NsResize,
                Zone::TimeAxis => Cursor::ColResize,
                Zone::Plot(_) if let Some((_, grip, _)) = self.grip_at(x, y) => grip_cursor(grip),
                Zone::Plot(_) if let Some((id, index)) = self.handle_at(x, y) => self.handle_cursor(id, index, Cursor::Pointer),
                Zone::Plot(0) if let Some((id, _)) = self.alert_at(x, y) => {
                    if self.selected_alert == Some(id) {
                        Cursor::NsResize
                    } else {
                        Cursor::Pointer
                    }
                }
                Zone::Plot(_) if let Some((id, handle)) = self.grab_at(x, y) => handle.map_or(Cursor::Move, |i| self.handle_cursor(id, i, Cursor::Pointer)),
                Zone::Plot(_) => match self.drawing_at(x, y) {
                    Some(id) if self.is_picked(id) => Cursor::Move,
                    Some(_) => Cursor::Pointer,
                    None => Cursor::Crosshair,
                },
                Zone::Outside => Cursor::Default,
            },
        }
    }

    fn draft_with(&mut self, kind: DrawingKind, extra: Option<Anchor>) {
        let mut points = self.placed.clone();
        points.extend(extra.map(|a| self.constrain(kind, &self.placed, a)));
        self.draft = Some(self.draft_of(kind, points));
    }

    /// How far a press may move and still be a tap: further for a finger.
    fn slop(&self) -> f32 {
        if self.touch_input { TAP_SLOP } else { CLICK_SLOP }
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) {
        // A pinned crosshair goes by the finger's motion, once it is more than a tap's.
        if let Drag::Nudge { start, last, moved } = self.drag {
            if !moved && (x - start.0).hypot(y - start.1) <= self.slop() {
                return;
            }
            let (cx, cy) = self.crosshair.unwrap_or(start);
            let to = ((cx + x - last.0).max(0.0).min(self.plot_width() - 1.0), (cy + y - last.1).max(0.0).min(self.time_axis_top() - 1.0));
            self.drag = Drag::None;
            self.pointer_move(to.0, to.1);
            self.drag = Drag::Nudge { start, last: (x, y), moved: true };
            return;
        }
        // A finger sliding the chart moves the chart: its crosshair comes with a tap, or under a finger held still.
        if !(self.touch_input && !self.pinned && matches!(self.drag, Drag::Press { .. })) {
            self.crosshair = Some((x, y));
        }
        match self.drag {
            Drag::Press { start, last_x, last_y, pane, panning, price_pan } => {
                let held = self.grab.filter(|_| !panning && self.tool.is_none() && (x - start.0).hypot(y - start.1) > self.slop());
                if let Some((id, handle)) = held {
                    self.grab = None;
                    self.select(Some(id));
                    self.drag = if let Some(index) = handle {
                        self.move_anchor(id, index, x, y);
                        Drag::Anchor { id, index, moved: true }
                    } else {
                        let to = self.straight(start, (x, y));
                        self.move_shape(id, start, to);
                        Drag::Shape { id, start, last: to, moved: true, copy: false }
                    };
                } else if self.tool.is_none() && (panning || (x - start.0).hypot(y - start.1) > self.slop()) {
                    self.time.pan(f64::from(x - last_x));
                    // Price follows too: at once on a pane already scaled by hand,
                    // and on an autoscaled one when the drag is clearly vertical.
                    let follow = price_pan || !self.pane_auto(pane) || (y - start.1).abs() > VERTICAL_PAN_SLOP;
                    if follow {
                        // The first step covers the whole drag so far, keeping the
                        // grabbed price under the pointer.
                        self.pan_price(pane, if price_pan { y - last_y } else { y - start.1 });
                    }
                    self.drag = Drag::Press { start, last_x: x, last_y: y, pane, panning: true, price_pan: follow };
                }
            }
            Drag::PriceAxis { pane, last_y } => {
                self.zoom_price(pane, (f64::from(y - last_y) * 0.004).exp());
                self.drag = Drag::PriceAxis { pane, last_y: y };
            }
            Drag::TimeAxis { last_x } => {
                // Pulling the dates left stretches the bars, pushing them right
                // squeezes them.
                let at = self.zoom_anchor(self.plot_width());
                self.time.zoom_at(at, (f64::from(last_x - x) * 0.01).exp());
                self.drag = Drag::TimeAxis { last_x: x };
            }
            Drag::Separator { lower, grab } => self.resize_panes(lower, y - grab),
            // The crosshair, set above, is all a held finger moves.
            Drag::Table { grab } => {
                if let Some(pane) = self.panes.first() {
                    self.footprint_table_row = footprint::table_row_for(pane.plot.bottom() - (y - grab), pane.plot.h);
                    self.touch();
                }
            }
            Drag::Held | Drag::Nudge { .. } => {}
            Drag::Alert { id, .. } => {
                if let Some(pane) = self.panes.first() {
                    let step = 10f64.powi(-(self.precision() as i32));
                    let price = (pane.scale.price(f64::from(y)) / step).round() * step;
                    if let Some(a) = self.alerts.iter_mut().find(|a| a.id == id) {
                        a.price = price;
                    }
                }
                self.drag = Drag::Alert { id, moved: true };
            }
            Drag::Anchor { id, index, .. } => {
                self.move_anchor(id, index, x, y);
                self.drag = Drag::Anchor { id, index, moved: true };
            }
            Drag::Note { id, grip, start, was, moved } => {
                if moved || (x - start.0).hypot(y - start.1) > self.slop() {
                    self.size_note(id, grip, was, start, (x, y));
                    self.drag = Drag::Note { id, grip, start, was, moved: true };
                }
            }
            Drag::Shape { id, start, last, moved, copy } => {
                // One about to be copied, or among several, waits for a real drag: a click on it means something else.
                let waits = !moved && (copy || !self.also.is_empty()) && (x - start.0).hypot(y - start.1) <= self.slop();
                if !waits {
                    if copy && !moved {
                        if !self.is_picked(id) {
                            self.select(Some(id));
                        }
                        let ids = self.together(id);
                        self.originals = self.drawings.iter().filter(|d| d.id.is_some_and(|i| ids.contains(&i))).cloned().collect();
                    }
                    let to = self.straight(start, (x, y));
                    for each in self.together(id) {
                        self.move_shape(each, last, to);
                    }
                    self.drag = Drag::Shape { id, start, last: to, moved: true, copy };
                }
            }
            Drag::Marquee { start, .. } => self.drag = Drag::Marquee { start, last: (x, y) },
            Drag::Draw { kind, start, start_px, moved } => {
                let moved = moved || (x - start_px.0).hypot(y - start_px.1) > self.slop();
                if moved {
                    if let Some(end) = self.point_at(x, y) {
                        let mut points = self.placed.clone();
                        points.push(start);
                        let end = self.constrain(kind, &points, end);
                        points.push(end);
                        self.draft = Some(self.draft_of(kind, points));
                    }
                }
                self.drag = Drag::Draw { kind, start, start_px, moved };
            }
            Drag::Brush { last } => {
                if (x - last.0).hypot(y - last.1) >= BRUSH_SAMPLE && self.placed.len() < MAX_POINTS {
                    if let Some(a) = self.anchor_at(x, y) {
                        self.placed.push(a);
                        self.brush_px.push((x, y));
                        self.draft_with(DrawingKind::Brush, None);
                        self.drag = Drag::Brush { last: (x, y) };
                    }
                }
            }
            Drag::None => {}
        }
        if let Some(tool) = self.tool.filter(|t| *t != DrawingKind::Brush && !self.placed.is_empty() && !matches!(self.drag, Drag::Draw { .. })) {
            if let Some(a) = self.point_at(x, y) {
                self.draft_with(tool, Some(a));
            }
        }
        self.cursor = self.cursor_for(x, y);
        self.touch();
    }

    pub fn pointer_down(&mut self, x: f32, y: f32, button: u16) {
        if button != 0 {
            return;
        }
        self.span = None;
        self.grab = None;
        if self.pinned && self.tool != Some(DrawingKind::Brush) && matches!(self.zone(x, y), Zone::Plot(_)) {
            self.drag = Drag::Nudge { start: (x, y), last: (x, y), moved: false };
            return;
        }
        let free = self.tool.is_none();
        // A finger passing over an alert on its way to scale or pan is not
        // taking hold of it: on a touch screen the alert waits for a hold.
        let grab_alerts = !self.touch_input;
        self.drag = match self.zone(x, y) {
            Zone::Separator(i) if free => Drag::Separator { lower: self.panes[i].group, grab: y - self.panes[i].plot.y },
            Zone::Plot(0) if free && self.on_table_edge(y) => Drag::Table { grab: y - self.table_top().unwrap_or(y) },
            // An alert's badge on the axis picks the alert, and moves it once
            // picked; the bare axis scales.
            Zone::PriceAxis(0) if free => match self.alert_badge_at(x, y).filter(|_| grab_alerts) {
                Some(id) if self.selected_alert == Some(id) => Drag::Alert { id, moved: false },
                Some(id) => {
                    self.pick_alert(Some(id));
                    Drag::None
                }
                None => Drag::PriceAxis { pane: 0, last_y: y },
            },
            Zone::PriceAxis(p) if free => Drag::PriceAxis { pane: p, last_y: y },
            Zone::TimeAxis if free => Drag::TimeAxis { last_x: x },
            // Drawn in whichever pane it starts in: the candles', or a study's on its values.
            Zone::Plot(p) if self.tool == Some(DrawingKind::Brush) => {
                self.draw_pane = p;
                match self.anchor_at(x, y) {
                    Some(a) => {
                        self.placed = vec![a];
                        self.brush_px = vec![(x, y)];
                        self.draft_with(DrawingKind::Brush, None);
                        Drag::Brush { last: (x, y) }
                    }
                    None => Drag::None,
                }
            }
            // A handle of the selected drawing reshapes it and anywhere else on
            // it moves it. Any other drawing under the pointer is taken hold of
            // too (`grab_at`): a drag moves it at once, a click picks it. One that
            // covers much of the pane, or is an order's, is only picked by a click,
            // and a drag that starts on it pans, as on bare chart. An alert's
            // line likewise: picked by a click, and only then dragged — a line
            // across the chart is easily caught by a press meant for the chart.
            Zone::Plot(p) if free => {
                if let Some((id, grip, was)) = self.grip_at(x, y) {
                    Drag::Note { id, grip, start: (x, y), was, moved: false }
                } else if let Some((id, index)) = self.handle_at(x, y).filter(|(id, _)| !self.is_text(*id)) {
                    Drag::Anchor { id, index, moved: false }
                } else if let Some((id, _)) = self.alert_at(x, y).filter(|(id, _)| p == 0 && grab_alerts && self.selected_alert == Some(*id)) {
                    Drag::Alert { id, moved: false }
                } else if let Some(id) = self.drawing_at(x, y).filter(|id| self.ctrl && *id > PAGE_SHAPES) {
                    // Ctrl or Cmd: dragged, a copy comes off it; clicked, one more is picked.
                    Drag::Shape { id, start: (x, y), last: (x, y), moved: false, copy: true }
                } else if let Some(id) = self.drawing_at(x, y).filter(|id| self.is_picked(*id)) {
                    Drag::Shape { id, start: (x, y), last: (x, y), moved: false, copy: false }
                } else if self.ctrl && !self.touch_input && self.drawing_at(x, y).is_none() && self.alert_at(x, y).is_none() {
                    Drag::Marquee { start: (x, y), last: (x, y) }
                } else {
                    self.grab = self.grab_at(x, y);
                    Drag::Press { start: (x, y), last_x: x, last_y: y, pane: p, panning: false, price_pan: false }
                }
            }
            // A tool that reads the candles, started in an indicator's pane: said, not drawn.
            Zone::Plot(p) if p > 0 && self.placed.is_empty() && self.tool.is_some_and(|t| t.on_candles()) => {
                self.events.extend(self.tool.map(Event::CandlesOnly));
                Drag::None
            }
            // With a tool armed, a drag places its anchors in one gesture, in the pane it starts in.
            Zone::Plot(p) if !matches!(self.tool, Some(DrawingKind::Text | DrawingKind::Path | DrawingKind::Long | DrawingKind::Short)) => {
                if self.placed.is_empty() {
                    self.draw_pane = p;
                }
                match (self.tool, self.point_at(x, y)) {
                    (Some(kind), Some(start)) => Drag::Draw { kind, start, start_px: (x, y), moved: false },
                    _ => Drag::None,
                }
            }
            Zone::Plot(p) => Drag::Press { start: (x, y), last_x: x, last_y: y, pane: p, panning: false, price_pan: false },
            _ => Drag::None,
        };
        self.cursor = self.cursor_for(x, y);
        self.touch();
    }

    /// A finger held still where it went down — the page times it, as only the
    /// page knows how long a press has lasted. On a phone a press is how the
    /// chart is panned, so the crosshair waits for a hold; held on an alert's line or badge, the finger takes
    /// the alert instead, which a passing one no longer does. With a tool
    /// armed, the finger then aims and lifting it places the anchor.
    pub fn pointer_hold(&mut self, x: f32, y: f32) {
        match self.drag {
            Drag::Press { panning: false, pane, .. } if self.tool.is_none() => {
                self.drag = match self.alert_within(x, y, ALERT_HOLD_PX).filter(|_| pane == 0) {
                    Some((id, _)) => Drag::Alert { id, moved: false },
                    None => Drag::Held,
                };
            }
            Drag::PriceAxis { pane: 0, .. } if self.tool.is_none() => match self.alert_badge_at(x, y) {
                Some(id) => self.drag = Drag::Alert { id, moved: false },
                None => return,
            },
            Drag::Draw { moved: false, .. } => self.drag = Drag::Held,
            _ => return,
        }
        self.crosshair = Some((x, y));
        self.cursor = self.cursor_for(x, y);
        self.touch();
    }

    pub fn pointer_up(&mut self, x: f32, y: f32) {
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Press { start, panning: false, .. } if (x - start.0).hypot(y - start.1) <= self.slop() => {
                if !self.pin(x, y) {
                    self.click(x, y);
                }
            }
            Drag::Held if self.tool.is_some() => self.click(x, y),
            // A tap with the crosshair up: a tool's next anchor where it stands, or the crosshair put away.
            Drag::Nudge { moved: false, .. } => match (self.tool, self.crosshair) {
                (Some(_), Some((cx, cy))) => self.click(cx, cy),
                _ => {
                    self.pinned = false;
                    self.crosshair = None;
                }
            },
            Drag::Brush { .. } => {
                let mut points = std::mem::take(&mut self.placed);
                let px = std::mem::take(&mut self.brush_px);
                self.draft = None;
                // Kept with only the points that shape it: none it drawn more than half a
                // pixel from where it was. Those kept are where the hand put them.
                if px.len() == points.len() {
                    points = crate::freehand::thin(&px, BRUSH_THIN).into_iter().map(|i| points[i]).collect();
                }
                // A press with no movement is a dot, not a stroke.
                if points.len() >= DrawingKind::Brush.arity() {
                    self.created(DrawingKind::Brush, points);
                    self.finish_tool();
                }
            }
            Drag::Alert { id, moved: true } => {
                if let Some(a) = self.alerts.iter().find(|a| a.id == id) {
                    self.events.push(Event::AlertMoved { id, price: a.price });
                }
            }
            Drag::Note { id, moved: true, .. } => {
                if let Some(shape) = self.drawings.iter().find(|d| d.id == Some(id)) {
                    self.events.push(Event::NoteSized { id, points: shape.points.clone(), wrap: shape.style.wrap_px(), size: shape.style.text_size.unwrap_or(12.0) });
                }
            }
            Drag::Shape { id, moved: false, copy: true, .. } => self.toggle_pick(id),
            // A click on one of several picked: it alone.
            Drag::Shape { id, moved: false, .. } if !self.also.is_empty() => self.select(Some(id)),
            Drag::Shape { id, moved: true, copy, .. } if copy || self.together(id).len() > 1 => {
                let list = self.moved_list(&self.together(id));
                self.events.push(Event::DrawingsMoved { list, copy, nudged: false });
            }
            Drag::Marquee { start, .. } => {
                if (x - start.0).hypot(y - start.1) <= self.slop() {
                    self.click(x, y);
                } else {
                    let mut ids = self.drawings_in(start, (x, y));
                    let first = (!ids.is_empty()).then(|| ids.remove(0));
                    self.select(first);
                    self.pick_also(ids);
                }
            }
            Drag::Anchor { id, moved: true, .. } | Drag::Shape { id, moved: true, .. } => {
                if let Some(shape) = self.drawings.iter().find(|d| d.id == Some(id)) {
                    self.events.push(Event::DrawingChanged { id, points: shape.points.clone() });
                }
            }
            Drag::Draw { kind, start, start_px, moved } => {
                if !moved || (x - start_px.0).hypot(y - start_px.1) <= self.slop() {
                    if !self.pin(x, y) {
                        self.click(x, y);
                    }
                } else if let Some(end) = self.point_at(x, y) {
                    let mut points = std::mem::take(&mut self.placed);
                    if kind.arity() == 1 {
                        points.push(end);
                    } else {
                        points.push(start);
                        let end = self.constrain(kind, &points, end);
                        points.push(end);
                    }
                    if points.len() >= kind.arity() {
                        self.created(kind, points);
                        self.finish_tool();
                    } else {
                        self.placed = points;
                        self.draft_with(kind, Some(end));
                    }
                }
            }
            Drag::Separator { .. } => self.events.push(Event::PaneWeightsChanged(self.pane_weights())),
            Drag::Table { .. } => self.events.push(Event::FootprintTableChanged(self.footprint_table_row)),
            _ => {}
        }
        self.cursor = self.cursor_for(x, y);
        self.touch();
    }

    pub fn pointer_leave(&mut self) {
        // A finger lifting leaves too: a pinned crosshair stays for it.
        if !self.pinned {
            self.crosshair = None;
        }
        // A line or the table's edge let go off the chart (the press cancelled) stays where it was
        // left, and the page is told, as on a release: else the page's weights put it back later.
        match self.drag {
            Drag::Separator { .. } => self.events.push(Event::PaneWeightsChanged(self.pane_weights())),
            Drag::Table { .. } => self.events.push(Event::FootprintTableChanged(self.footprint_table_row)),
            _ => {}
        }
        if matches!(self.drag, Drag::Shape { copy: true, moved: true, .. }) {
            self.drop_copy();
        }
        if !matches!(self.drag, Drag::Brush { .. }) {
            self.drag = Drag::None;
        }
        self.touch();
    }

    // ------------------------------------------------------------ in step with others

    /// The open time of the slot under this chart's own crosshair, for the
    /// other charts of a layout that keeps crosshairs in step.
    pub fn crosshair_time(&self) -> Option<i64> {
        let (x, _) = self.crosshair?;
        self.slot_time(self.slot_at(x)?)
    }

    /// Another chart's crosshair time, or none once it has left that chart.
    pub fn set_linked_crosshair(&mut self, time: Option<i64>) {
        if self.linked_cross != time {
            self.linked_cross = time;
            self.touch();
        }
    }

    /// The slot holding the linked crosshair's time — the bar it falls in at
    /// this chart's timeframe — when it is on screen.
    fn linked_slot(&self) -> Option<i64> {
        let slot = self.logical_of(self.linked_cross? as f64)?.floor() as i64;
        let x = self.time.x(slot as f64);
        (x >= 0.0 && x < f64::from(self.plot_width())).then_some(slot)
    }

    /// The time at the plot's right edge, for a layout that keeps the charts'
    /// time in step.
    pub fn edge_time(&self) -> Option<i64> {
        Some(self.time_of(self.time.visible().1)?.round() as i64)
    }

    /// Scrolls so the plot's right edge is at `time`, as another chart of the
    /// layout is, each chart keeping its own zoom.
    pub fn set_edge_time(&mut self, time: i64) {
        let Some(right) = self.logical_of(time as f64) else { return };
        self.time.end_at(right);
        self.time.clamp();
        self.view_ready = true;
        self.touch();
    }

    /// A finger's tap where nothing takes it: the crosshair shown there and kept.
    /// A finger then moves it by its motion, so it never
    /// covers the point, a tap with a tool places the next anchor where the
    /// crosshair stands, and a tap without one puts it away. A tap on a drawing
    /// or an alert picks it instead, and one with either picked puts it down —
    /// pinning the crosshair then, a picked position could never be let go of
    /// on a phone. The brush draws under the finger.
    fn pin(&mut self, x: f32, y: f32) -> bool {
        let takes = match self.tool {
            Some(tool) => tool != DrawingKind::Brush,
            None => self.selected.is_none() && self.selected_alert.is_none() && self.drawing_at(x, y).is_none() && self.alert_at(x, y).is_none(),
        };
        if !self.touch_input || self.pinned || !takes || !matches!(self.zone(x, y), Zone::Plot(_)) {
            return false;
        }
        self.pinned = true;
        self.crosshair = Some((x, y));
        true
    }

    fn finish_tool(&mut self) {
        self.tool = None;
        self.placed.clear();
        self.draft = None;
        self.events.push(Event::ToolFinished);
    }

    fn click(&mut self, x: f32, y: f32) {
        let zone = self.zone(x, y);
        let on_price = zone == Zone::Plot(0);
        match self.tool {
            None => match self.alert_at(x, y).filter(|_| on_price) {
                Some((id, _)) => self.pick_alert(Some(id)),
                None => {
                    self.pick_alert(None);
                    self.select(if matches!(zone, Zone::Plot(_)) { self.drawing_at(x, y) } else { None });
                }
            },
            Some(DrawingKind::Brush) => {}
            Some(tool) => {
                let Zone::Plot(p) = zone else { return };
                // A position is priced, a VWAP or a profile reads the candles: on the price pane only.
                if tool.on_candles() && p > 0 {
                    if self.placed.is_empty() {
                        self.events.push(Event::CandlesOnly(tool));
                    }
                    return;
                }
                if self.placed.is_empty() {
                    self.draw_pane = p;
                }
                let Some(anchor) = self.point_at(x, y) else { return };
                if tool.is_position() {
                    self.place_position(tool, x, y);
                    return;
                }
                let anchor = self.constrain(tool, &self.placed, anchor);
                self.placed.push(anchor);
                if tool.open_ended() || self.placed.len() < tool.arity() {
                    // The draft repeats the newest anchor so it has something to
                    // rubber-band from before the pointer moves.
                    self.draft_with(tool, Some(anchor));
                    return;
                }
                let points = std::mem::take(&mut self.placed);
                self.created(tool, points);
                self.finish_tool();
            }
        }
    }

    /// A position lands whole on one click: the entry where
    /// clicked, stop and target an equal distance either side, some bars wide.
    fn place_position(&mut self, tool: DrawingKind, x: f32, y: f32) {
        let reach = 60.0;
        let (up, down) = (y - reach, y + reach);
        let (stop_y, target_y) = if tool == DrawingKind::Long { (down, up) } else { (up, down) };
        let right = x + ((self.time.bar_spacing * 20.0) as f32).max(120.0);
        let (Some(entry), Some(stop), Some(target), Some(edge)) = (self.point_at(x, y), self.anchor_at(x, stop_y), self.anchor_at(x, target_y), self.anchor_at(right, y)) else { return };
        // On the instrument's ticks, as a trader would type them.
        let tick = |p: f64| self.on_tick(p);
        let points = vec![Anchor { price: tick(entry.price), ..entry }, Anchor { time: edge.time, price: tick(stop.price) }, Anchor { time: edge.time, price: tick(target.price) }];
        self.placed.clear();
        self.created(tool, points);
        self.finish_tool();
    }

    fn finish_path(&mut self) -> bool {
        // A double-click reports both clicks first, so the last anchor arrives twice.
        let mut points = std::mem::take(&mut self.placed);
        points.dedup_by(|a, b| a.time == b.time && a.price == b.price);
        if points.len() < DrawingKind::Path.arity() {
            self.placed = points;
            return false;
        }
        self.created(DrawingKind::Path, points);
        self.finish_tool();
        true
    }

    pub fn double_click(&mut self, x: f32, y: f32) {
        if self.tool == Some(DrawingKind::Path) {
            self.finish_path();
        } else {
            match self.zone(x, y) {
                Zone::PriceAxis(p) => {
                    if let Some(pane) = self.panes.get(p) {
                        let group = pane.group;
                        let was = self.auto_scale();
                        self.pane_state.insert(group, PaneState { weight: self.weight(group), ..PaneState::default_for(group) });
                        self.note_auto(was);
                    }
                }
                Zone::TimeAxis => {
                    self.view_ready = false;
                    self.view_wanted = self.view_default;
                }
                // Reopens a note's text; other kinds have their settings. In a lower pane too.
                Zone::Plot(_) => {
                    if let Some(id) = self.drawing_at(x, y) {
                        self.select(Some(id));
                        self.events.push(Event::EditRequested(id));
                    }
                }
                _ => {}
            }
        }
        self.touch();
    }

    /// Returns whether the wheel was used, so the page knows not to scroll.
    pub fn wheel(&mut self, x: f32, y: f32, dx: f32, dy: f32) -> bool {
        self.wheel_from(x, y, dx, dy, false)
    }

    /// `wheel` with Ctrl or Cmd: the bars under the pointer stay there, not the newest.
    pub fn wheel_focused(&mut self, x: f32, y: f32, dx: f32, dy: f32) -> bool {
        self.wheel_from(x, y, dx, dy, true)
    }

    fn wheel_from(&mut self, x: f32, y: f32, dx: f32, dy: f32, focused: bool) -> bool {
        if self.tool.is_some() {
            return false;
        }
        self.span = None;
        let used = match self.zone(x, y) {
            Zone::PriceAxis(p) => {
                // The same scaling as dragging the axis, without a limit: scrolling
                // up narrows the range, down widens it. Autoscale turns off.
                self.zoom_price(p, (f64::from(dy) * 0.002).exp());
                true
            }
            Zone::Plot(_) | Zone::TimeAxis => {
                if dx.abs() > dy.abs() {
                    self.time.pan(f64::from(-dx));
                } else {
                    let at = if focused { f64::from(x) } else { self.zoom_anchor(x) };
                    self.time.zoom_at(at, (-f64::from(dy) * 0.002).exp());
                }
                true
            }
            _ => false,
        };
        if used {
            self.touch();
        }
        used
    }

    /// The picked drawings a bar along or a pixel up or down, by an arrow key; false with none picked.
    fn nudge(&mut self, bars: f64, dy: f32) -> bool {
        let Some(id) = self.selected.filter(|id| *id > PAGE_SHAPES) else { return false };
        let ids: Vec<i64> = self.together(id).into_iter().filter(|id| self.drawings.iter().any(|d| d.id == Some(*id) && !d.style.locked)).collect();
        for id in &ids {
            let y = self.drawings.iter().find(|d| d.id == Some(*id)).and_then(|d| self.pane_of(d)).and_then(|p| self.panes.get(p)).map_or(0.0, |p| p.plot.y + p.plot.h / 2.0);
            self.shift_points(*id, &[], bars, (y, y + dy));
        }
        let list = self.moved_list(&ids);
        if !list.is_empty() {
            self.events.push(Event::DrawingsMoved { list, copy: false, nudged: true });
        }
        true
    }

    /// The view along by some bars, older ones for more than zero.
    fn step_bars(&mut self, bars: f64) -> bool {
        self.span = None;
        let right = self.time.visible().1;
        self.time.end_at(right - bars);
        self.time.clamp();
        true
    }

    /// The view along by a quarter of the plot, or a bar where that is more: older bars for 1, newer for -1.
    fn step_quarter(&mut self, way: f64) -> bool {
        self.span = None;
        self.time.pan(way * (f64::from(self.plot_width()) / 4.0).max(self.time.bar_spacing));
        true
    }

    /// Escape, Enter, Delete and the arrows (with `Ctrl+` before them), when they mean something to the chart. Returns
    /// whether the key was used, so an unused Escape can still navigate.
    pub fn key(&mut self, key: &str) -> bool {
        let used = match key {
            "Escape" if !self.placed.is_empty() => {
                self.placed.clear();
                self.draft = None;
                true
            }
            "Escape" if self.tool.is_some() => {
                self.finish_tool();
                true
            }
            "Escape" if self.selected.is_some() => {
                self.select(None);
                true
            }
            "Escape" if self.selected_alert.is_some() => {
                self.selected_alert = None;
                self.touch();
                true
            }
            "Enter" if self.tool == Some(DrawingKind::Path) => self.finish_path(),
            "ArrowLeft" => self.nudge(-1.0, 0.0) || self.step_bars(1.0),
            "ArrowRight" => self.nudge(1.0, 0.0) || self.step_bars(-1.0),
            "ArrowUp" => self.nudge(0.0, -1.0),
            "ArrowDown" => self.nudge(0.0, 1.0),
            "Ctrl+ArrowLeft" => self.step_quarter(1.0),
            "Ctrl+ArrowRight" => self.step_quarter(-1.0),
            "Ctrl+ArrowUp" | "Ctrl+ArrowDown" => {
                self.span = None;
                let at = self.zoom_anchor(self.plot_width());
                self.time.zoom_at(at, if key == "Ctrl+ArrowUp" { 1.25 } else { 0.8 });
                true
            }
            "Delete" | "Backspace" => match self.selected {
                Some(id) => {
                    self.events.push(Event::DeleteRequested(id));
                    true
                }
                None => false,
            },
            _ => false,
        };
        if used {
            self.touch();
        }
        used
    }

    /// Whether every pane's price axis follows the bars on screen.
    pub fn auto_scale(&self) -> bool {
        self.pane_state.values().all(|s| s.auto)
    }

    /// Every pane back to following the bars on screen, keeping heights and margins.
    pub fn set_auto_scale(&mut self) {
        let was = self.auto_scale();
        for state in self.pane_state.values_mut() {
            state.auto = true;
            state.manual = None;
        }
        self.note_auto(was);
        self.touch();
    }

    fn note_auto(&mut self, was: bool) {
        let now = self.auto_scale();
        if now != was {
            self.events.push(Event::AutoScaleChanged(now));
        }
    }

    fn pane_auto(&self, pane: usize) -> bool {
        self.panes.get(pane).is_none_or(|v| self.pane_state.get(&v.group).is_none_or(|s| s.auto))
    }

    /// A range set by hand: the pane stops following the bars on screen.
    fn set_manual(&mut self, pane: usize, change: impl FnOnce(&mut PriceScale)) {
        let Some(view) = self.panes.get_mut(pane) else { return };
        change(&mut view.scale);
        let (range, group) = (view.scale.range, view.group);
        let was = self.auto_scale();
        let state = self.pane_state.entry(group);
        state.auto = false;
        state.manual = Some(range);
        self.note_auto(was);
        self.touch();
    }

    /// Where a zoom holds still: the newest bar while it is on screen, so zooming
    /// out brings in history and zooming in keeps the space after it the same
    /// width; scrolled back, the pointer.
    fn zoom_anchor(&self, pointer_x: f32) -> f64 {
        let plot_w = f64::from(self.plot_width());
        let newest = self.time.x(self.time.bars.saturating_sub(1) as f64);
        if self.time.bars > 0 && (0.0..=plot_w).contains(&newest) { newest } else { f64::from(pointer_x).within(0.0, plot_w) }
    }

    /// The bar slot under `x` — past either end of the data too, so the crosshair
    /// follows the pointer into the space after the newest bar. Always one whose
    /// centre is on the plot.
    fn slot_at(&self, x: f32) -> Option<i64> {
        if self.time.bars == 0 {
            return None;
        }
        let mut slot = self.time.logical(f64::from(x)).round() as i64;
        if self.time.x(slot as f64) >= f64::from(self.plot_width()) {
            slot -= 1;
        }
        if self.time.x(slot as f64) < 0.0 {
            slot += 1;
        }
        Some(slot)
    }

    /// A slot's open time: the bar's own, or projected along the calendar past the data.
    fn slot_time(&self, slot: i64) -> Option<i64> {
        let n = self.total_bars() as i64;
        if n == 0 {
            return None;
        }
        if (0..n).contains(&slot) {
            return self.bar(slot as usize).map(|b| b.time);
        }
        if slot >= n {
            return self.time_of(slot as f64).map(|t| t.round() as i64);
        }
        let first = self.bar(0)?.time;
        let step = self.bar(1).map_or(self.timeframe.end_at(first, self.session_anchor) - first, |b| b.time - first);
        Some(self.timeframe.align_at(first + slot * step, self.session_anchor))
    }

    fn zoom_price(&mut self, pane: usize, factor: f64) {
        let Some(group) = self.panes.get(pane).map(|v| v.group) else { return };
        // Never narrower than a few price steps — past that the axis runs out of
        // float precision and every candle becomes a full-height stripe — and
        // never wider than a thousand times the prices on it.
        let decimals = if group == Group::Price { self.precision() } else { 2 };
        let unit = 10f64.powi(-(decimals as i32));
        self.set_manual(pane, |scale| {
            let (lo, hi) = scale.range;
            let mid = scale.untransform((lo + hi) / 2.0).abs();
            let (min_span, max_span) = match scale.mode {
                ScaleMode::Normal => (unit * 4.0, (mid + (hi - lo)).max(unit) * 1000.0),
                ScaleMode::Log => (unit * 4.0 / mid.max(unit), 20.0),
            };
            scale.zoom(factor, min_span, max_span);
        });
    }

    fn pan_price(&mut self, pane: usize, dy: f32) {
        self.set_manual(pane, |scale| scale.pan(f64::from(dy)));
    }

    /// The pane on screen just above stacked pane `lower`, when both have height: the line between them drags.
    fn pane_over(&self, lower: usize) -> Option<usize> {
        let b = self.panes.get(lower).filter(|b| !b.over && b.plot.h > 0.0 && b.plot.y > 0.5)?;
        self.panes.iter().position(|p| !p.over && p.plot.h > 0.0 && (p.plot.bottom() - b.plot.y).abs() < 0.5)
    }

    /// The line over pane `lower` taken to `to`: it and the pane above it, on screen, trade height,
    /// neither going under `MIN_PANE_HEIGHT` (the line stops there however far the pointer goes).
    ///
    /// Every stacked pane is then weighed at the height it stands at, the weights' sum kept: laid
    /// out again (crate::panes) they come back at those heights to the pixel. Moving the two
    /// weights alone, as a share of every pane's weight, let the line wander off the pointer: the
    /// sum counted the volume bands along the price pane's foot, which have no share of the
    /// height, and a pane held at its legend's height, or the pane taking up the rounding, laid out
    /// otherwise than its weight said.
    fn resize_panes(&mut self, lower: Group, to: f32) {
        let Some(lower) = self.panes.iter().position(|p| p.group == lower && !p.over) else { return };
        let Some(upper) = self.pane_over(lower) else { return };
        let (a, b) = (self.panes[upper].plot, self.panes[lower].plot);
        // A pane already shorter than the least (too many for the room) is not made shorter still.
        let lo = a.y + MIN_PANE_HEIGHT.min(a.h);
        let hi = b.bottom() - MIN_PANE_HEIGHT.min(b.h);
        let at = to.max(lo).min(hi.max(lo));
        if (at - b.y).abs() < 0.01 {
            return;
        }
        self.panes[upper].plot.h = at - a.y;
        self.panes[lower].plot.y = at;
        self.panes[lower].plot.h = b.bottom() - at;
        let stacked: Vec<(Group, f32)> = self.panes.iter().filter(|p| !p.over && p.plot.h > 0.0).map(|p| (p.group, p.plot.h)).collect();
        let total: f64 = stacked.iter().map(|(g, _)| self.weight(*g)).sum();
        let room: f64 = stacked.iter().map(|(_, h)| f64::from(*h)).sum();
        if total > 0.0 && room > 0.0 {
            for (group, h) in stacked {
                self.pane_state.entry(group).weight = f64::from(h) / room * total;
            }
        }
        self.touch();
    }
}

/// A candle body in device pixels, odd once it is wide enough so the wick sits on
/// its centre, and the wick in CSS pixels: one pixel at any zoom — a wick that thickens with the body reads as a second body.
/// About how long a bar of `tf` lasts — a month as thirty days — to tell a longer timeframe from a shorter.
fn mid_point(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}

fn bar_span(tf: ChartTimeframe) -> i64 {
    let Source { interval, group } = tf.source();
    interval.ms().unwrap_or(30 * DAY) * i64::from(group)
}

/// A body and its wick in device pixels, the two both odd or both even, so the wick
/// stands on the body's middle: a wick two pixels wide never does on an odd body.
fn matched(body: f32, wick: f32) -> (f32, f32) {
    if body <= wick || (body - wick) as i32 % 2 == 0 {
        (body, wick)
    } else if body - 1.0 > wick {
        (body - 1.0, wick)
    } else {
        (body, (wick - 1.0).max(1.0))
    }
}

fn candle_widths(bar_spacing: f64, dpr: f32) -> (f32, f32) {
    let mut body = (bar_spacing as f32 * dpr * 0.8).floor().max(1.0);
    if body >= 3.0 && (body as i32) % 2 == 0 {
        body -= 1.0;
    }
    (body, dpr.floor().max(1.0) / dpr)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tradoor_core::time::HOUR;
    use crate::paint::{BOLD, ITALIC};

    fn candles(n: usize) -> Vec<Candle> {
        (0..n)
            .map(|i| {
                let p = 100.0 + (i as f64 / 7.0).sin() * 10.0 + i as f64 * 0.05;
                Candle { open_time: 1_700_000_000_000 - 1_700_000_000_000 % HOUR + i as i64 * HOUR, open: p - 0.5, high: p + 1.5, low: p - 2.0, close: p + 0.5, volume: 10.0 + i as f64, quote_volume: None, taker_buy: None }
            })
            .collect()
    }

    #[test]
    fn odd_candles_draw_without_a_panic_or_nan_written() {
        for bad in [f64::NAN, f64::INFINITY, -1.0, 0.0, 1e300] {
            let mut list = candles(300);
            list[150].close = bad;
            list[151].high = bad;
            list[152].low = bad;
            list[153].volume = bad;
            for log in [false, true] {
                let mut c = Chart::new(ChartTimeframe::H1);
                c.resize(1000.0, 600.0, 1.0);
                c.set_studies("ema:20,sma:50,rsi:14,atr:14,vwap,bb:20:2,macd:12:26:9");
                c.set_candles(list.clone());
                c.set_log_scale(log);
                c.render(1_800_000_000_000);
                c.pointer_move(500.0, 300.0);
                c.wheel(500.0, 300.0, 0.0, 120.0);
                c.render(1_800_000_000_000);
                let texts: Vec<String> = c.render(1_800_000_000_000).texts.iter().map(|t| t.text.clone()).collect();
                assert!(!texts.iter().any(|t| t.contains("NaN") || t.contains("inf")), "{bad} {log}: {texts:?}");
            }
        }
        // Bars out of order, two at one time, and a canvas of no size.
        let mut list = candles(50);
        list.swap(10, 20);
        list[30].open_time = list[29].open_time;
        let mut c = Chart::new(ChartTimeframe::H1);
        c.resize(1000.0, 600.0, 1.0);
        c.set_studies("ema:20,vwap");
        c.set_candles(list);
        c.render(1_800_000_000_000);
        c.pointer_move(500.0, 300.0);
        c.render(1_800_000_000_000);
        let mut c = Chart::new(ChartTimeframe::H1);
        c.resize(0.0, 0.0, 0.0);
        c.set_candles(candles(10));
        c.render(1_800_000_000_000);
        c.resize(f32::NAN, 10.0, 1.0);
        c.render(1_800_000_000_000);
    }

    #[test]
    fn a_trade_that_moves_only_hidden_volume_draws_nothing_and_the_view_says_where_it_starts() {
        let mut c = chart();
        let forming = candles(500)[499].open_time + HOUR;
        let tick = |close: f64, volume: f64| Some(LiveBar { open_time: forming, open: 130.0, high: 131.0, low: 129.0, close, volume, closed: false });
        c.set_live(tick(130.0, 1.0));
        c.render(1_800_000_000_000);
        c.set_live(tick(130.0, 2.0));
        assert!(c.needs_render(1_800_000_000_000), "volume is drawn");
        c.set_hidden("volume");
        c.render(1_800_000_000_000);
        c.set_live(tick(130.0, 3.0));
        assert!(!c.needs_render(1_800_000_000_000), "hidden, a volume-only trade changes nothing on screen");
        assert_eq!(c.live.map(|l| l.volume), Some(3.0), "though it is kept");
        c.set_live(tick(130.5, 4.0));
        assert!(c.needs_render(1_800_000_000_000), "a new price is drawn");
        let from = c.visible_from();
        assert!(from > 0.0 && from < 500.0, "the view starts inside the bars held: {from}");
    }

    #[test]
    fn a_hidden_study_waits_until_shown_and_a_tick_moves_open_interest_as_the_whole_would() {
        let mut c = chart();
        let bars = candles(500);
        let first = bars[0].open_time;
        let steps: Vec<(i64, [f64; 4])> = (0..520).map(|i| (first + i * HOUR, [1000.0 + i as f64, 1010.0 + i as f64, 990.0, 1005.0 + i as f64])).collect();
        c.set_open_interest(steps);
        c.set_hidden("oi:255:1:0,stochrsi:14:14:3:3");
        c.set_studies("oi:255:1:0,stochrsi:14:14:3:3");
        assert!(c.studies.iter().all(|s| s.lines.is_empty()), "hidden studies are not worked out");
        let forming = bars[499].open_time + HOUR;
        let tick = |close: f64| LiveBar { open_time: forming, open: 130.0, high: 131.0, low: 129.0, close, volume: 1.0, closed: false };
        c.set_live(Some(tick(130.0)));
        c.set_hidden("stochrsi:14:14:3:3");
        assert!(!c.studies[0].lines.is_empty() && c.studies[1].lines.is_empty(), "shown again, worked out at once");
        c.set_live(Some(tick(132.5)));
        c.settle_live(i64::MAX);
        let ticked = c.studies[0].clone();
        c.refresh_studies(StudyKind::OpenInterest);
        assert_eq!(ticked.candles, c.studies[0].candles, "the forming bar alone, as the whole would have it");
        assert_eq!(ticked.lines.last().map(|l| l.values.clone()), c.studies[0].lines.last().map(|l| l.values.clone()));
        // The steps from the forming bar's open on, 500 to 519, in dollars at its last price.
        assert_eq!(c.studies[0].candles.last().copied().flatten(), Some([1500.0 * 132.5, 1529.0 * 132.5, 990.0 * 132.5, 1524.0 * 132.5]));
    }

    #[test]
    fn study_candles_lost_on_the_chart_turn_grey() {
        let mut c = chart();
        for (key, value) in [("background", "#FFFFFF"), ("bull", "#FFFFFF"), ("bear", "#000000")] {
            assert!(c.theme.set(key, value));
        }
        c.set_hidden("ribbon,ema200,volume,liquidations");
        let bars = candles(300);
        let first = bars[0].open_time;
        // Rising and falling by turns.
        let steps: Vec<(i64, [f64; 4])> = (0..300).map(|i| (first + i * HOUR, if i % 2 == 0 { [1000.0, 1012.0, 995.0, 1010.0] } else { [1010.0, 1015.0, 990.0, 1000.0] })).collect();
        c.set_open_interest(steps);
        c.set_studies("oi:255:1:0");
        let frame = c.render(1_800_000_000_000).clone();
        let rgb = |color: Color| frame.colors.chunks(4).filter(|p| p[..3] == [color.r, color.g, color.b]).count();
        assert!(rgb(Color::hex(0xb2b5be)) > 0, "white rising candles drawn grey");
        // Black on white is readable, so falling candles keep it. (The frame's black was the
        // removed corner mark's, not a candle's: asserted on the rule itself instead.)
        assert_eq!(Color::hex(0x000000).readable_on(Color::hex(0xFFFFFF)), Color::hex(0x000000), "black falling candles stay black");
    }

    #[test]
    fn a_plot_takes_the_colour_and_width_the_reader_set_and_can_be_turned_off() {
        let mut c = chart();
        c.set_hidden("ribbon,ema200,volume,liquidations");
        c.set_studies("ema:20,rsi:14");
        let red = Color::hex(0xff0000);
        let painted_now = |c: &mut Chart, color: Color| {
            let frame = c.render(1_800_000_000_000).clone();
            frame.colors.chunks(4).filter(|p| *p == [color.r, color.g, color.b, color.a]).count()
        };
        assert_eq!(painted_now(&mut c, red), 0);
        let default = c.studies_meta()[0].lines[0].2;
        assert!(painted_now(&mut c, default) > 0, "the palette's colour, until it is changed");

        c.set_styles("ema:20/ema=#ff0000,,");
        let thin = painted_now(&mut c, red);
        assert!(thin > 0, "the reader's colour");
        assert_eq!(painted_now(&mut c, default), 0, "and not the palette's");
        let meta = c.studies_meta();
        assert_eq!(meta[0].lines[0].2, red, "the legend reads the colour it draws in");

        c.set_styles("ema:20/ema=#ff0000,3,");
        assert!(painted_now(&mut c, red) > thin, "a wider line covers more");
        assert_eq!(c.studies_meta()[0].lines[0].3, 3.0);

        // Off: not drawn, no badge and out of the range.
        c.set_styles("ema:20/ema=#ff0000,3,1");
        assert_eq!(painted_now(&mut c, red), 0);
        assert_eq!(c.studies_meta()[0].lines[0].0, "ema:20:ema", "its settings still list it");

        // A hidden study lists its plots for its settings, its figures unread.
        c.set_hidden("ribbon,ema200,volume,liquidations,rsi:14");
        let meta = c.studies_meta();
        assert!(c.studies[1].lines.is_empty(), "nothing worked out");
        assert_eq!(meta[1].lines.iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["rsi:14:rsi"]);
    }

    #[test]
    fn a_vwap_starts_each_session_with_no_line_across_the_turn() {
        let mut c = chart();
        c.set_hidden("ribbon,ema200,volume,liquidations");
        c.set_studies("vwap:0:0:0:0");
        c.set_styles("vwap:0:0:0:0/vwap=#ff0000,1,,0");
        let frame = c.render(1_800_000_000_000).clone();
        let red = [255u8, 0, 0, 255];
        let xs: Vec<f32> = frame.positions.chunks(2).zip(frame.colors.chunks(4)).filter(|(_, p)| *p == red).map(|(xy, _)| xy[0]).collect();
        assert!(!xs.is_empty());
        let spacing = c.time.bar_spacing as f32;
        let mut sorted = xs.clone();
        sorted.sort_by(f32::total_cmp);
        assert!(sorted.windows(2).any(|w| w[1] - w[0] > spacing * 0.9), "a bar's width with nothing in it, where the day turned");
    }

    /// How many vertices of a colour a frame holds.
    fn inked(c: &mut Chart, color: Color) -> usize {
        let frame = c.render(1_800_000_000_000).clone();
        frame.colors.chunks(4).filter(|p| *p == [color.r, color.g, color.b, color.a]).count()
    }

    #[test]
    fn a_few_bars_open_as_candles_and_a_bar_years_long_counts_down_in_years() {
        let mut c = Chart::new(ChartTimeframe::H1);
        c.resize(1000.0, 600.0, 1.0);
        c.set_candles(candles(3));
        c.render(1_800_000_000_000);
        let wide = c.time.bar_spacing;
        let mut d = chart();
        d.render(1_800_000_000_000);
        assert!(wide > 4.0 * d.time.bar_spacing, "{wide} against {}", d.time.bar_spacing);
        let countdowns = |c: &mut Chart| c.render(1_800_000_000_000).texts.iter().filter(|t| t.text.contains(':') || t.text.ends_with('h')).count();
        assert!(countdowns(&mut d) > 0);
        let mut e = Chart::new(ChartTimeframe::parse("120M").unwrap());
        e.resize(1000.0, 600.0, 1.0);
        e.set_candles(candles(3));
        let texts: Vec<String> = e.render(1_800_000_000_000).texts.iter().map(|t| t.text.clone()).collect();
        assert!(texts.iter().any(|t| t.ends_with('y')), "{texts:?}");
    }

    #[test]
    fn only_a_forming_bar_draws_without_a_panic() {
        let mut c = Chart::new(ChartTimeframe::Mo1);
        c.resize(1000.0, 600.0, 1.0);
        c.set_studies("bb,keltner,ichimoku,macd,volumedelta,vpvr,sessions,moon,vwap");
        c.set_live(Some(LiveBar { open_time: 1_800_000_000_000, open: 10.0, high: 12.0, low: 9.0, close: 11.0, volume: 5.0, closed: false }));
        c.render(1_800_000_000_000);
        // And a bar whose low stands over its high.
        c.set_live(Some(LiveBar { open_time: 1_800_000_000_000, open: 10.0, high: 9.0, low: 12.0, close: 11.0, volume: 5.0, closed: false }));
        c.render(1_800_000_000_000);
    }

    #[test]
    fn a_colours_opacity_carries_through_where_a_study_sets_its_own() {
        let mut c = chart();
        c.set_hidden("ribbon,ema200,volume,liquidations");
        c.set_studies("sessions");
        c.set_styles("sessions/london=#00aaff80,,");
        assert!(inked(&mut c, Color::hex(0x00aaff).with_alpha(0x0e)) > 0, "half of the box's own tint");
    }

    #[test]
    fn a_channel_is_shaded_between_its_lines_until_it_is_turned_off() {
        let mut c = chart();
        c.set_hidden("ribbon,ema200,volume,liquidations");
        c.set_studies("bb");
        c.set_styles("bb:20:2/fill=#123456ff,,");
        let ink = Color::hex(0x123456);
        assert!(inked(&mut c, ink) > 0, "the reader's shade");
        c.set_styles("bb:20:2/fill=#123456ff,,1");
        assert_eq!(inked(&mut c, ink), 0, "off");
    }

    #[test]
    fn the_cloud_is_drawn_past_the_last_bar_in_two_colours() {
        let mut c = chart();
        c.set_hidden("ribbon,ema200,volume,liquidations");
        c.set_studies("ichimoku");
        let (up, down) = (Color::hex(0x00ff01), Color::hex(0xff0002));
        c.set_styles("ichimoku:9:26:52:26/cloudUp=#00ff01ff,,;ichimoku:9:26:52:26/cloudDown=#ff0002ff,,;ichimoku:9:26:52:26/leadA=#00ff03ff,,");
        // The prices swing, so span A runs above span B and below it.
        assert!(inked(&mut c, up) > 0 && inked(&mut c, down) > 0);
        // Scrolled so what lies ahead of the bars is on screen.
        let last = c.total_bars() as f64 - 1.0;
        let lead = Color::hex(0x00ff03);
        let frame = c.render(1_800_000_000_000).clone();
        let last_x = c.time.x(last) as f32;
        let beyond = frame.positions.chunks(2).zip(frame.colors.chunks(4)).filter(|(_, p)| *p == [lead.r, lead.g, lead.b, lead.a]).filter(|(xy, _)| xy[0] > last_x).count();
        assert!(beyond > 0, "the leading span runs past the last bar");
    }

    #[test]
    fn sessions_are_boxed_and_moons_marked_in_the_readers_colours() {
        let mut c = chart();
        c.set_hidden("ribbon,ema200,volume,liquidations");
        c.set_studies("sessions");
        let ink = Color::hex(0x00aaff);
        c.set_styles("sessions/london=#00aaff,,");
        assert!(inked(&mut c, ink.with_alpha(0x1c)) > 0, "London tinted");
        c.set_styles("sessions/london=#00aaff,,1");
        assert_eq!(inked(&mut c, ink.with_alpha(0x1c)), 0, "and gone when turned off");

        // A hundred days: phases on screen whatever the view.
        let t0 = c.candles()[0].open_time;
        let days: Vec<Candle> = candles(100).into_iter().enumerate().map(|(i, bar)| Candle { open_time: t0 + i as i64 * 24 * HOUR, ..bar }).collect();
        c.set_candles(days);
        c.set_studies("moon");
        c.set_styles("moon/full=#00aaff,,;moon/new=#00aaff,,");
        assert!(inked(&mut c, ink) > 0);
        c.set_styles("moon/full=#00aaff,,1;moon/new=#00aaff,,1");
        assert_eq!(inked(&mut c, ink), 0);
    }

    #[test]
    fn the_visible_range_profile_sums_the_bars_on_screen() {
        let mut c = chart();
        c.set_hidden("ribbon,ema200,volume,liquidations");
        c.set_studies("vpvr:10:70:30:0");
        let study = c.studies[0].clone();
        assert_eq!(study.label, "VPVR 10");
        let profile = c.visible_profile(&study).expect("bars on screen");
        assert_eq!(profile.total.len(), 10);
        let (from, to) = c.time.visible();
        let shown: f64 = (from.ceil() as usize..=(to.floor() as usize).min(c.total_bars() - 1)).filter_map(|i| c.bar(i)).map(|b| b.volume).sum();
        assert!((profile.total.iter().sum::<f64>() - shown).abs() < 1e-6, "every bar on screen and none other");
        assert!(profile.total[profile.poc] >= *profile.total.iter().max_by(|a, b| a.total_cmp(b)).unwrap());
        assert!(profile.area.0 <= profile.poc && profile.poc <= profile.area.1);
        let (val, poc, vah) = (profile.level("val").unwrap(), profile.level("poc").unwrap(), profile.level("vah").unwrap());
        assert!(val <= poc && poc <= vah);

        // Against the edge, in the reader's colours; the legend reads its levels.
        c.set_styles("vpvr:10:70:30:0/up=#00aaff,,;vpvr:10:70:30:0/down=#00aaff,,");
        let ink = Color::hex(0x00aaff);
        let frame = c.render(1_800_000_000_000).clone();
        let w = c.panes[0].plot.w;
        let xs: Vec<f32> = frame.positions.chunks(2).zip(frame.colors.chunks(4)).filter(|(_, p)| *p == [ink.r, ink.g, ink.b, 0x90] || *p == [ink.r, ink.g, ink.b, 0x38]).map(|(xy, _)| xy[0]).collect();
        assert!(!xs.is_empty() && xs.iter().all(|x| *x >= w * 0.69 && *x <= w + 0.01), "no wider than its share of the pane");
        c.pointer_move(500.0, 200.0);
        let legend = c.legend();
        assert!(legend.values.iter().any(|(id, v)| id == "vpvr:10:70:30:0:poc" && v != "—"));
    }

    #[test]
    fn liquidation_levels_sit_against_the_edge_longs_below_shorts_above() {
        let mut c = chart();
        c.set_hidden("ribbon,ema200,volume,liquidations");
        c.set_studies("liqmap:1:25:0:0");
        assert_eq!(c.studies[0].label, "Liq Levels 1d");
        c.set_styles("liqmap:1:25:0:0/long=#00aaff,,;liqmap:1:25:0:0/short=#ff00aa,,");
        c.render(1_800_000_000_000);
        // A ladder over the pane's prices: a long cluster a quarter up, a short one three quarters up.
        let scale = &c.panes[0].scale;
        let (bottom, top) = (scale.price(c.panes[0].plot.h as f64), scale.price(0.0));
        let step = (top - bottom) / 100.0;
        let (mut long, mut short) = (vec![0.0; 100], vec![0.0; 100]);
        long[25] = 2e6;
        long[24] = 1e6;
        short[75] = 4e6;
        c.set_liq_levels(LiqLadder { low: bottom, step, long, short });
        let frame = c.render(1_800_000_000_001).clone();
        let w = c.panes[0].plot.w;
        let at = |rgb: [u8; 3]| -> Vec<(f32, f32)> {
            frame.positions.chunks(2).zip(frame.colors.chunks(4)).filter(|(_, p)| p[..3] == rgb).map(|(xy, _)| (xy[0], xy[1])).collect()
        };
        let (longs, shorts) = (at([0x00, 0xaa, 0xff]), at([0xff, 0x00, 0xaa]));
        assert!(!longs.is_empty() && !shorts.is_empty());
        assert!(longs.iter().chain(&shorts).all(|(x, _)| *x >= w * 0.74 && *x <= w + 0.01), "no wider than its share of the pane");
        assert!(longs.iter().map(|p| p.1).fold(f32::INFINITY, f32::min) > shorts.iter().map(|p| p.1).fold(0.0, f32::max), "longs below the shorts");
        // The largest cluster reaches the full width.
        assert!(shorts.iter().any(|(x, _)| (*x - w * 0.75).abs() < 1.0));
    }

    #[test]
    fn volume_delta_has_a_pane_of_its_own_and_reads_the_exchanges_buyers() {
        let mut c = Chart::new(ChartTimeframe::H1);
        c.resize(1000.0, 600.0, 1.0);
        let mut bars = candles(300);
        for (i, bar) in bars.iter_mut().enumerate() {
            bar.taker_buy = Some(if i % 2 == 0 { bar.volume } else { 0.0 });
        }
        c.set_candles(bars);
        c.set_studies("volumedelta");
        c.render(1_800_000_000_000);
        assert_eq!(c.panes.iter().map(|p| p.group).collect::<Vec<_>>(), [Group::Price, Group::Delta]);
        let (above, below) = (c.theme.bull.with_alpha(0x80), c.theme.bear.with_alpha(0x80));
        assert!(inked(&mut c, above) > 0 && inked(&mut c, below) > 0);
        assert!(c.studies[0].stats.is_empty(), "nothing estimated");
    }

    #[test]
    fn a_span_of_time_fills_the_plot_and_a_position_carries_its_label_over_it() {
        let mut c = chart();
        // Asked for the moment new bars arrive, before any frame has counted them.
        c.set_candles(candles(800));
        let (from, to) = (c.times[100] as i64, c.times[140] as i64);
        c.show_span(from, to);
        c.render(1_800_000_000_000);
        let plot_w = c.panes[0].plot.w as f64;
        let (x0, x1) = (c.time.x(100.0), c.time.x(140.0));
        assert!(x0 > 0.0 && x1 < plot_w, "both ends on screen: {x0}, {x1} of {plot_w}");
        assert!((x0 + x1 - plot_w).abs() < c.time.bar_spacing * 2.0, "centred");
        assert!(x1 - x0 > plot_w * 0.8, "filling the plot");
        // More bars come in behind the first few a market opens on: still framed.
        c.set_candles(candles(1200));
        c.render(1_800_000_000_000);
        assert!((c.time.x(100.0) - x0).abs() < 1.0 && (c.time.x(140.0) - x1).abs() < 1.0, "framed again as the bars came");
        // Until the reader takes the view: then it is theirs.
        c.wheel(400.0, 200.0, 0.0, -120.0);
        c.set_candles(candles(1300));
        c.render(1_800_000_000_000);
        assert!((c.time.x(100.0) - x0).abs() > 5.0, "not framed again once the reader zoomed: {} against {x0}", c.time.x(100.0));
        c.set_candles(candles(800));
        c.render(1_800_000_000_000);
        c.show_span(from, to);
        c.render(1_800_000_000_000);

        let price = c.candles[120].close;
        let mut long = DrawingShape::new(
            Some(4),
            DrawingKind::Long,
            vec![Anchor { time: c.times[110], price }, Anchor { time: c.times[110], price: price * 0.99 }, Anchor { time: c.times[125], price: price * 1.02 }],
        );
        long.label = Some("#1 Long · Won +2.00R".into());
        c.set_drawings(vec![long]);
        let frame = c.render(1_800_000_000_000).clone();
        let tag = frame.texts.iter().find(|t| t.text == "#1 Long · Won +2.00R").expect("the label is drawn");
        let top = c.panes[0].scale.y(price * 1.02) as f32;
        assert!(tag.y < top && tag.y > top - 12.0, "just over the box, at {} for a top at {top}", tag.y);
        assert!((tag.x - c.time.x(110.0) as f32).abs() < c.time.bar_spacing as f32, "from its left edge");
    }

    #[test]
    fn a_key_level_in_force_runs_on_past_the_last_bar_while_its_label_fits() {
        let mut c = chart();
        c.set_hidden("ribbon,ema200,volume,liquidations");
        c.set_studies("keylevels");
        let id = c.studies[0].id.clone();
        c.set_styles(&format!("{id}/wo=#ff0000,1,,0"));
        // The plot's own red: the price axis carries the level's tag in it too.
        let reach = |c: &mut Chart| {
            let frame = c.render(1_800_000_000_000).clone();
            let plot_w = c.panes[0].plot.w;
            frame.positions.chunks(2).zip(frame.colors.chunks(4)).filter(|(xy, p)| *p == [255u8, 0, 0, 255] && xy[0] < plot_w).map(|(xy, _)| xy[0]).fold(f32::MIN, f32::max)
        };
        let last = (c.times.len() - 1) as f64;

        // With room ahead, eight bars on.
        c.time.right_offset = 20.0;
        let far = reach(&mut c);
        let ahead = c.time.x(last + LEVEL_AHEAD_BARS) as f32;
        assert!((far - ahead).abs() < 2.0, "ends at {far}, eight bars on is {ahead}");

        // A length of its own, and none at all: then it stops at the last bar.
        c.time.right_offset = 40.0;
        c.set_styles(&format!("{id}/wo=#ff0000,1,,0;{id}/ahead=20"));
        let twenty = c.time.x(last + 20.0) as f32;
        assert!((reach(&mut c) - twenty).abs() < 2.0, "twenty bars on is {twenty}");
        c.set_styles(&format!("{id}/wo=#ff0000,1,,0;{id}/ahead=0"));
        let at_last = c.time.x(last) as f32;
        assert!((reach(&mut c) - at_last).abs() < 2.0, "stops at the last bar, {at_last}");
        c.set_styles(&format!("{id}/wo=#ff0000,1,,0"));

        // With the last bar near the edge, only as far as leaves its label on screen.
        c.time.right_offset = 2.0;
        let near = reach(&mut c);
        let plot_w = c.panes[0].plot.w;
        assert!(near > c.time.x(last) as f32 && near < plot_w - 2.0 * c.char_width, "ends at {near} of {plot_w}");
    }

    #[test]
    fn a_vwap_is_dotted_shaded_by_session_and_names_the_last_ones_levels() {
        let mut c = chart();
        c.set_hidden("ribbon,ema200,volume,liquidations");
        c.set_studies("vwap");
        let id = "vwap:0:1:0:0";
        let red = [255u8, 0, 0, 255];
        let segments = |c: &mut Chart, style: String| {
            c.set_styles(&style);
            let frame = c.render(1_800_000_000_000).clone();
            frame.colors.chunks(4).filter(|p| *p == red).count()
        };
        let dotted = segments(&mut c, format!("{id}/vwap=#ff0000,1,"));
        let solid = segments(&mut c, format!("{id}/vwap=#ff0000,1,,0"));
        assert!(dotted > solid * 2, "dots by default, {dotted} vertices against {solid}, and a solid line when asked");
        assert!(segments(&mut c, format!("{id}/vwap=#ff0000,1,,1")) < dotted, "dashes are longer than dots");

        // The shade stops at the turn of each session, with no slant across it.
        let blue = [0u8, 0, 255, 255];
        c.set_styles(&format!("{id}/fill1=#0000ff,,"));
        let frame = c.render(1_800_000_000_000).clone();
        let xs: Vec<f32> = frame.positions.chunks(2).zip(frame.colors.chunks(4)).filter(|(_, p)| *p == blue).map(|(xy, _)| xy[0]).collect();
        let spacing = c.time.bar_spacing as f32;
        let mut sorted = xs.clone();
        sorted.sort_by(f32::total_cmp);
        assert!(!sorted.is_empty() && sorted.windows(2).any(|w| w[1] - w[0] > spacing * 0.9), "a gap where the day turned");

        // Each previous level labelled beside the newest bar.
        let frame = c.render(1_800_000_000_000).clone();
        let labels: Vec<&str> = frame.texts.iter().map(|t| t.text.as_str()).filter(|t| t.starts_with("pD")).collect();
        assert_eq!(labels, ["pDVAH", "pDVWAP", "pDVAL"]);
        let w = c.panes[0].plot.w;
        assert!(frame.texts.iter().filter(|t| t.text.starts_with("pD")).all(|t| t.x > 0.0 && t.x < w), "on the pane");
        c.set_styles(&format!("{id}/prevVwap=,,1"));
        let frame = c.render(1_800_000_000_000).clone();
        assert_eq!(frame.texts.iter().filter(|t| t.text.starts_with("pD")).count(), 2, "and each can be turned off");
    }

    #[test]
    fn a_layer_takes_its_lengths_and_colours_from_the_reader() {
        let mut c = chart();
        let standard = c.engine.ema200.clone();
        c.set_styles("ema200/length=50;ribbon/fast=5;ribbon/slow=9");
        assert_ne!(c.engine.ema200, standard, "worked out again at once");
        let shorter = c.engine.ema200.clone();
        assert_ne!(c.engine.ema12, engine_series_with(c.candles(), Styles::default().lengths()).ema12, "the ribbon too");
        c.set_candles(candles(500));
        assert_eq!(c.engine.ema200, shorter, "and kept when the bars change");

        // Volume in its own colour and height.
        let blue = Color::hex(0x0000ff).with_alpha(0x80);
        let top_of_blue = |c: &mut Chart| {
            let frame = c.render(1_800_000_000_000).clone();
            frame.positions.chunks(2).zip(frame.colors.chunks(4)).filter(|(_, p)| *p == [blue.r, blue.g, blue.b, blue.a]).map(|(xy, _)| xy[1]).fold(f32::MAX, f32::min)
        };
        c.set_styles("volume/up=#0000ff80,,;volume/down=#0000ff80,,;volume/height=40");
        let tall = top_of_blue(&mut c);
        c.set_styles("volume/up=#0000ff80,,;volume/down=#0000ff80,,;volume/height=10");
        assert!(tall < f32::MAX && top_of_blue(&mut c) > tall, "shorter at a tenth of the pane than at two fifths");

        // A number that does not read, or is out of bounds, falls back or is held in.
        assert_eq!(Styles::parse("ema200/length=x").lengths().2, 200);
        assert_eq!(Styles::parse("ema200/length=1").lengths().2, 2);
        assert_eq!(Styles::parse("nonsense;=;a=b").0.len(), 0);
    }

    #[test]
    fn the_liquidation_feed_keeps_to_the_size_and_colours_the_reader_set() {
        let mut c = chart();
        let now = 1_800_000_000_000;
        c.push_liquidation(2_000_000.0, true, 0, now);
        c.push_liquidation(500.0, false, 0, now);
        let ink = Color::hex(0x3388dd);
        c.set_styles("liquidations/long=#3388dd,,;liquidations/short=#3388dd,,");
        c.pointer_leave();
        let seen = |c: &mut Chart, at: i64| {
            let frame = c.render_feed(at);
            frame.texts.iter().filter(|t| t.color.r == ink.r && t.color.g == ink.g && t.color.b == ink.b).count()
        };
        assert_eq!(seen(&mut c, now + 2_000), 2);
        c.set_styles("liquidations/long=#3388dd,,;liquidations/short=#3388dd,,;liquidations/min=1000");
        assert_eq!(seen(&mut c, now + 2_000), 1, "the small one is left out");
        // A colour the chart's background would swallow takes its contrast text.
        c.set_styles("liquidations/long=#0d100e,,");
        let frame = c.render_feed(now + 2_000);
        assert!(frame.texts.iter().filter(|t| t.text.starts_with("LONG")).all(|t| t.color.r > 200), "light text on the dark chart");
    }

    fn chart() -> Chart {
        let mut c = Chart::new(ChartTimeframe::H1);
        c.resize(1000.0, 600.0, 1.0);
        c.set_candles(candles(500));
        c.render(1_800_000_000_000);
        c
    }

    fn click(c: &mut Chart, x: f32, y: f32) {
        c.pointer_down(x, y, 0);
        c.pointer_up(x, y);
    }

    /// Vertices painted in exactly `color`.
    fn painted(frame: &Frame, color: Color) -> usize {
        frame.colors.chunks(4).filter(|c| *c == [color.r, color.g, color.b, color.a]).count()
    }

    #[test]
    fn tpo_style_draws_each_session_as_a_profile_in_place_of_candles() {
        let mut c = chart();
        let t = Theme::default();
        let candle = t.bull.with_alpha(t.candle_alpha);
        assert!(painted(c.render(1_800_000_000_000), candle) > 0, "candles first");

        c.set_tpo("1d");
        assert_eq!(c.tpo(), Some(tpo::Period::Day));
        let frame = c.render(1_800_000_000_000);
        assert_eq!(painted(frame, candle), 0, "no candle bodies under the profiles");
        assert!(painted(frame, t.tpo_poc) > 0, "the point of control's line carries on to the next profile, in the theme's colour");
        let labels: Vec<&str> = frame.texts.iter().map(|t| t.text.as_str()).collect();
        assert!(["POC", "VAH", "VAL"].iter().all(|name| labels.contains(name)), "levels are named as traders name them: {labels:?}");
        assert!(labels.iter().any(|l| l.len() == 9 && l.contains('/')), "each profile's day under it, like Fri 13/02");

        let cache = c.tpo_profiles.as_ref().expect("profiles were built");
        // 500 hourly bars are 21 days: the first and last partial, all of them drawn.
        assert!(cache.list.len() >= 20, "a profile per day, {} of them", cache.list.len());
        for profile in &cache.list {
            let brackets: usize = profile.session.rows.iter().map(|r| r.periods.len()).max().unwrap_or(0);
            assert!(brackets <= 24, "a day holds at most 24 hourly brackets in a row, not {brackets}");
        }
        // Side by side: each profile starts where the one before it ends its columns.
        for pair in cache.list.windows(2) {
            let (a, b) = (c.time.edge_x(pair[0].first as f64), c.time.edge_x(pair[1].first as f64));
            assert!((b - a - pair[0].columns * c.time.bar_spacing).abs() < 1e-6, "{a} then {b}");
        }

        c.set_tpo("");
        assert!(painted(c.render(1_800_000_000_000), candle) > 0, "and candles again");
    }

    #[test]
    fn tpo_blocks_carry_their_letters_once_zoomed_in() {
        let mut c = chart();
        c.set_tpo("1d");
        let letters = |c: &mut Chart| c.render(1_800_000_000_000).texts.iter().filter(|t| t.text.len() == 1 && t.text.bytes().all(|b| b.is_ascii_alphabetic())).count();
        assert_eq!(letters(&mut c), 0, "too small to read zoomed out");
        c.time.bar_spacing = 40.0;
        c.set_tpo_settings("rowTicks=3000;letters=1");
        let zoomed = letters(&mut c);
        assert!(zoomed > 0, "a letter in each block zoomed in");
        c.set_tpo_settings("rowTicks=3000;letters=0");
        assert_eq!(letters(&mut c), 0, "and none once turned off");
    }

    #[test]
    fn a_tpo_session_must_be_longer_than_the_bars_it_stacks() {
        let mut c = chart();
        c.set_tpo("1h");
        assert_eq!(c.tpo(), None, "an hourly session of hourly bars has nothing to stack");
        c.set_tpo("nonsense");
        assert_eq!(c.tpo(), None);
        c.set_tpo("1w");
        assert_eq!(c.tpo(), Some(tpo::Period::Week));

        // Kept across a timeframe it cannot be drawn on, and back when it can.
        c.set_timeframe(ChartTimeframe::W1);
        assert_eq!(c.tpo(), None, "a weekly chart has no brackets to stack into a week");
        c.set_timeframe(ChartTimeframe::H1);
        assert_eq!(c.tpo(), Some(tpo::Period::Week));

        // A session is hours long: hourly brackets at the longest.
        c.set_tpo("london");
        assert_eq!(c.tpo(), Some(tpo::Period::London));
        c.set_timeframe(ChartTimeframe::H4);
        assert_eq!(c.tpo(), None);
    }

    #[test]
    fn a_tpo_chart_opens_on_square_blocks_and_keeps_them_while_auto_scaled() {
        let mut c = chart();
        c.set_tpo("1d");
        c.render(1_800_000_000_000);
        let row = c.tpo_profiles.as_ref().unwrap().row_size;
        let scale = c.panes[0].scale;
        let tall = (scale.y(1_000.0) - scale.y(1_000.0 + row)).abs();
        let wide = c.time.bar_spacing;
        assert!(tall <= wide * 1.001, "a row no taller than a column is wide: {tall} × {wide}");
        // Zoomed in, the range opens up with it, so rows grow as columns do.
        c.wheel(c.time.width as f32 / 2.0, 100.0, 0.0, -120.0);
        c.render(1_800_000_000_000);
        let scale = c.panes[0].scale;
        assert!((scale.y(1_000.0) - scale.y(1_000.0 + row)).abs() <= c.time.bar_spacing * 1.001);
    }

    #[test]
    fn hovering_a_profile_names_it_for_the_page_and_boxes_it() {
        let mut c = chart();
        c.set_tpo("1d");
        c.render(1_800_000_000_000);
        let profiles = c.tpo_profiles.as_ref().unwrap();
        let k = profiles.list.len() - 2;
        let (first, start) = (profiles.list[k].first, profiles.list[k].start);
        let x = c.time.edge_x(first as f64) as f32 + 2.0;
        let y = c.panes[0].scale.y(profiles.list[k].session.poc) as f32;
        c.pointer_move(x, y);
        let hover = c.legend().tpo.expect("a profile under the pointer");
        assert_eq!((hover.start, hover.expanded, hover.merged), (start, false, false));
        assert!(hover.prev.is_some() && hover.next.is_some());
        assert_eq!(hover.prices[0].0, "POC");

        c.set_tpo_edits(&format!("e={start}"));
        c.render(1_800_000_000_000);
        let profile = &c.tpo_profiles.as_ref().unwrap().list[k];
        assert!(profile.expanded && profile.columns >= profile.session.periods.len() as f64, "expanded, a column a bracket");
    }

    #[test]
    fn the_current_tpo_session_grows_with_the_live_bar() {
        let mut c = chart();
        c.set_tpo("1d");
        c.render(1_800_000_000_000);
        let before = c.tpo_profiles.as_ref().unwrap().list.last().unwrap().session.periods.len();
        let last = *c.candles().last().unwrap();
        c.set_live(Some(LiveBar { open_time: last.open_time + HOUR, open: last.close, high: last.close + 5.0, low: last.close - 5.0, close: last.close, volume: 1.0, closed: false }));
        c.render(1_800_000_000_000);
        let session = &c.tpo_profiles.as_ref().unwrap().list.last().unwrap().session;
        // The live hour opens a bracket in the current day, or starts the next day.
        assert!(session.periods.len() == before + 1 || session.periods.len() == 1, "the forming bracket is part of the profile");
        assert_eq!(*session.periods.last().unwrap(), last.open_time + HOUR);
    }

    #[test]
    fn a_new_timeframe_drops_the_old_bars_footprint() {
        let mut c = chart();
        let bar = footprint::Bar { time: c.candles()[10].open_time, levels: vec![(100.0, 1.0, 2.0)], ..footprint::Bar::default() };
        c.set_footprint(vec![bar], 1.0, true);
        c.set_timeframe(ChartTimeframe::H4);
        assert!(c.footprint.is_empty(), "an hour's columns would stand between four-hour candles");
    }

    #[test]
    fn wicks_stay_one_pixel_at_any_zoom() {
        for dpr in [1.0, 1.5, 2.0, 3.0] {
            let (_, thin) = candle_widths(2.0, dpr);
            let (body, wide) = candle_widths(2000.0, dpr);
            assert_eq!(thin, wide, "dpr {dpr}");
            assert!((wide * dpr - dpr.floor().max(1.0)).abs() < 1e-6, "one CSS pixel on dpr {dpr}");
            assert!(body > 40.0 && body as i32 % 2 == 1);
        }
    }

    #[test]
    fn an_inverted_chart_keeps_its_wicks() {
        let mut c = chart();
        let upright = c.render(1_800_000_000_000).vertex_count();
        c.set_invert_scale(true);
        assert_eq!(c.render(1_800_000_000_000).vertex_count(), upright, "every wick drawn upside down too");
    }

    #[test]
    fn a_grid_is_drawn_under_the_bars_only_when_asked_for() {
        let mut c = chart();
        let cyan = Color::hex(0x00ffff);
        let lines = |c: &mut Chart| c.render(1_800_000_000_000).colors.chunks(4).filter(|v| v[..3] == [cyan.r, cyan.g, cyan.b]).count();
        assert_eq!(lines(&mut c), 0, "none by default");
        c.set_styles("chart/grid=#00ffff,1");
        let on = lines(&mut c);
        assert!(on >= 4 * 12, "a line at each price and time label: {on} vertices");
        c.set_styles("chart/grid=#00ffff,1,1");
        assert_eq!(lines(&mut c), 0, "switched off");
        c.set_styles("chart/grid=#00ffff,1;chart/gridAxes=1");
        let level = lines(&mut c);
        c.set_styles("chart/grid=#00ffff,1;chart/gridAxes=2");
        let upright = lines(&mut c);
        assert!(level > 0 && upright > 0 && level + upright == on, "levels {level} and uprights {upright} make the whole grid {on}");
    }

    #[test]
    fn a_background_can_fade_to_a_second_colour() {
        let mut c = chart();
        let foot = Color::hex(0x102030);
        let has = |c: &mut Chart| c.render(1_800_000_000_000).colors.chunks(4).any(|v| v[..3] == [foot.r, foot.g, foot.b]);
        assert!(!has(&mut c));
        c.set_styles("chart/gradient=#102030,1");
        assert!(has(&mut c));
        c.set_styles("chart/gradient=#102030,1,1");
        assert!(!has(&mut c), "switched off");
    }

    #[test]
    fn candles_take_a_body_borders_and_wicks_each_with_colours_of_their_own() {
        let mut c = chart();
        c.set_studies("");
        let has = |c: &mut Chart, color: Color| c.render(1_800_000_000_000).colors.chunks(4).any(|v| v[..3] == [color.r, color.g, color.b]);
        let count = |c: &mut Chart| c.render(1_800_000_000_000).vertex_count();
        let plain = count(&mut c);
        let (wick, border) = (Color::hex(0x00ff00), Color::hex(0x0000ff));
        assert!(!has(&mut c, wick) && !has(&mut c, border));
        c.set_styles("price/wickUp=#00ff00,1;price/wickDown=#00ff00,1");
        assert!(has(&mut c, wick), "wicks in their own colour");
        c.set_styles("price/borderUp=#0000ff,1;price/borderDown=#0000ff,1");
        assert!(has(&mut c, border) && count(&mut c) > plain, "borders round every body");
        c.set_styles("price/body=,1,1");
        assert!(count(&mut c) < plain, "no bodies");
        // Against the bar before: one that opens above the last close and falls, but not below it, is up.
        let mut d = Chart::new(ChartTimeframe::H1);
        d.resize(400.0, 300.0, 1.0);
        let bar = |i: i64, open: f64, close: f64| Candle { open_time: 1_700_000_000_000 + i * 3_600_000, open, high: open.max(close) + 1.0, low: open.min(close) - 1.0, close, volume: 1.0, quote_volume: None, taker_buy: None };
        d.set_candles(vec![bar(0, 99.0, 100.0), bar(1, 110.0, 105.0)]);
        d.set_studies("");
        d.set_styles("price/body=,1,1");
        let theme = Theme::default();
        let bodies = |d: &mut Chart, color: Color| d.render(1_800_000_000_000).colors.chunks(4).filter(|v| v[..3] == [color.r, color.g, color.b]).count();
        d.set_styles("");
        let (up_own, down_own) = (bodies(&mut d, theme.bull), bodies(&mut d, theme.bear));
        d.set_styles("price/prev=1");
        let (up_prev, down_prev) = (bodies(&mut d, theme.bull), bodies(&mut d, theme.bear));
        assert!(up_prev > up_own && down_prev < down_own, "the falling bar is up against the close before it");
    }

    #[test]
    fn a_line_chart_draws_the_closes_in_place_of_the_candles() {
        let mut c = chart();
        c.set_studies("");
        let blue = Color::hex(0x2962ff);
        let has = |frame: &Frame, color: Color| frame.colors.chunks(4).any(|v| v[..3] == [color.r, color.g, color.b]);
        let (candles, blue_before) = {
            let f = c.render(1_800_000_000_000);
            (f.vertex_count(), has(f, blue))
        };
        assert!(!blue_before);
        c.set_styles("price/line=,2");
        let f = c.render(1_800_000_000_000);
        assert!(has(f, blue), "the line, in its own colour");
        assert!(f.vertex_count() < candles, "no bodies and wicks");
        c.set_styles("price/line=#ff0000,3");
        assert!(has(c.render(1_800_000_000_000), Color::hex(0xff0000)));
        c.set_styles("");
        assert_eq!(c.render(1_800_000_000_000).vertex_count(), candles, "candles again");
    }

    #[test]
    fn empty_chart_says_so() {
        let mut c = Chart::new(ChartTimeframe::D1);
        c.resize(800.0, 400.0, 2.0);
        c.set_message(Some("no data".into()));
        let frame = c.render(0);
        assert_eq!(frame.texts.len(), 1);
        assert_eq!(frame.texts[0].text, "no data");
    }

    #[test]
    fn a_chart_draws_candles_axes_and_badges() {
        let mut c = chart();
        let frame = c.render(1_800_000_000_000);
        assert!(frame.vertex_count() > 150 * 6, "candles, wicks and volume");
        assert!(frame.texts.iter().any(|t| t.text.contains(':')), "time labels");
        assert!(frame.positions.iter().all(|v| v.is_finite()));
        assert_eq!(frame.colors.len(), frame.positions.len() * 2);
        let legend = c.legend();
        assert_eq!(legend.index, Some(499));
        assert!(legend.ohlc.starts_with('O'));
    }

    #[test]
    fn wheel_zoom_holds_the_newest_bar_or_else_the_bar_under_the_pointer() {
        let mut c = chart();
        let newest = (c.time.bars - 1) as f64;
        let x = c.time.x(newest);
        assert!(c.wheel(400.0, 200.0, 0.0, 240.0));
        assert!((c.time.x(newest) - x).abs() < 1e-6, "zooming out keeps the newest bar where it was");

        c.time.pan(100.0 * c.time.bar_spacing);
        assert!(c.time.right_offset < 0.0);
        let before = c.time.logical(400.0);
        assert!(c.wheel(400.0, 200.0, 0.0, -120.0));
        assert!((c.time.logical(400.0) - before).abs() < 1e-6);
    }

    #[test]
    fn zooming_in_goes_on_until_two_bars_fill_the_plot() {
        let mut c = chart();
        let newest = (c.time.bars - 1) as f64;
        let x = c.time.x(newest);
        for _ in 0..40 {
            c.wheel(300.0, 200.0, 0.0, -240.0);
            c.render(1_800_000_000_000);
        }
        assert!((c.time.bar_spacing - c.time.max_spacing()).abs() < 1e-6);
        assert!(c.time.bar_spacing > 400.0, "well past the old 80px stop");
        assert!((c.time.x(newest) - x).abs() < 1e-3, "the newest bar holds still");
    }

    #[test]
    fn dragging_the_dates_left_stretches_the_bars_and_right_squeezes_them() {
        let mut c = chart();
        let y = c.time_axis_top() + TIME_AXIS_HEIGHT / 2.0;
        let x = c.plot_width() / 2.0;
        let before = c.time.bar_spacing;

        c.pointer_down(x, y, 0);
        c.pointer_move(x - 60.0, y);
        c.pointer_up(x - 60.0, y);
        let stretched = c.time.bar_spacing;
        assert!(stretched > before, "left: bars wider, {before} to {stretched}");

        c.pointer_down(x, y, 0);
        c.pointer_move(x + 120.0, y);
        c.pointer_up(x + 120.0, y);
        assert!(c.time.bar_spacing < stretched, "right: bars narrower");
    }

    #[test]
    fn wheel_on_the_price_axis_zooms_price_without_a_limit() {
        let mut c = chart();
        let (lo, hi) = c.panes[0].scale.range;
        let axis_x = c.plot_width() + 10.0;
        for _ in 0..40 {
            assert!(c.wheel(axis_x, 200.0, 0.0, -240.0));
            c.render(1_800_000_000_000);
        }
        let (a, b) = c.panes[0].scale.range;
        assert!((b - a) < (hi - lo) * 0.01, "scrolled in to under a hundredth of the range");
        assert!(!c.auto_scale());
        for _ in 0..80 {
            c.wheel(axis_x, 200.0, 0.0, 240.0);
            c.render(1_800_000_000_000);
        }
        let (a, b) = c.panes[0].scale.range;
        assert!((b - a) > (hi - lo) * 10.0, "and out past ten times it");
    }

    #[test]
    fn price_zoom_stops_before_the_axis_loses_precision() {
        let mut c = chart();
        let axis_x = c.plot_width() + 10.0;
        for _ in 0..2000 {
            c.wheel(axis_x, 200.0, 0.0, -2400.0);
        }
        let texts = c.render(1_800_000_000_000).texts.clone();
        let (price, plot_w) = (c.panes[0], c.plot_width());
        let (lo, hi) = price.scale.range;
        let unit = 10f64.powi(-(c.precision() as i32));
        assert!(hi - lo >= unit * 4.0 * (1.0 - 1e-9), "span {} below four price steps", hi - lo);
        let labels = texts.iter().filter(|t| t.x > plot_w && t.y > price.plot.y && t.y < price.plot.bottom()).count();
        assert!(labels >= 3, "price labels still drawn, found {labels}");
        assert!(c.frame.positions.iter().all(|v| v.is_finite()));

        for _ in 0..2000 {
            c.wheel(axis_x, 200.0, 0.0, 2400.0);
        }
        c.render(1_800_000_000_000);
        let (lo, hi) = c.panes[0].scale.range;
        assert!(lo.is_finite() && hi.is_finite() && hi > lo);
        assert!(c.frame.positions.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn intraday_times_are_written_in_the_readers_time_zone() {
        let mut c = chart();
        let newest = c.time.bars - 1;
        let bar = c.candles()[newest].open_time;
        let x = c.time.x(newest as f64) as f32;

        c.set_utc_offset(7 * 60);
        c.pointer_move(x, 200.0);
        let shifted = ticks::crosshair_label(bar + 7 * HOUR, Some(HOUR), false);
        assert!(c.render(1_800_000_000_000).texts.iter().any(|t| t.text == shifted), "the crosshair reads {shifted} in UTC+7");

        // A day is the exchange's UTC day wherever it is read.
        c.set_timeframe(ChartTimeframe::D1);
        assert_eq!(c.shown_time(bar), bar);
    }

    #[test]
    fn the_crosshair_follows_the_pointer_past_the_newest_bar() {
        let mut c = chart();
        let newest = c.time.bars - 1;
        let px = (c.time.x(newest as f64) + 2.0 * c.time.bar_spacing) as f32;
        c.pointer_move(px, 200.0);
        assert_eq!(c.slot_at(px), Some(newest as i64 + 2));
        let projected = c.candles().last().unwrap().open_time + 2 * HOUR;
        assert_eq!(c.slot_time(newest as i64 + 2), Some(projected));
        let label = ticks::crosshair_label(projected, Some(HOUR), false);
        assert!(c.render(1_800_000_000_000).texts.iter().any(|t| t.text == label), "the time label shows the projected slot");
        assert_eq!(c.legend().index, Some(newest), "the legend keeps the newest bar");
    }

    #[test]
    fn the_marks_are_numbered_as_the_page_sends_them() {
        let page = include_str!("../../../web/src/lib/mark-order.ts");
        let line = page.lines().find(|l| l.starts_with("export const MARK_ORDER")).expect("MARK_ORDER");
        let list = &line[line.find("= [").map(|i| i + 3).unwrap_or(0)..line.rfind(']').unwrap_or(0)];
        let names: Vec<&str> = list.split(',').map(|s| s.trim().trim_matches('\'')).collect();
        assert_eq!(names, MARK_NAMES);
    }

    #[test]
    fn the_price_axis_has_a_label_every_thirty_five_to_seventy_pixels_and_none_on_an_overlay() {
        let mut c = chart();
        let labels = |c: &mut Chart| {
            let plot_w = c.plot_width();
            let price = c.panes[0].plot;
            let frame = c.render(1_800_000_000_000);
            // Tick labels are in the theme's text colour; a badge's, in one that reads on its box.
            let text = Theme::default().text;
            let mut ys: Vec<f32> = frame.texts.iter().filter(|t| (t.x - (plot_w + 6.0)).abs() < 0.5 && t.color == text && t.y < price.bottom()).map(|t| t.y).collect();
            ys.sort_by(f32::total_cmp);
            ys
        };
        let ys = labels(&mut c);
        assert!(ys.len() >= 6, "{ys:?}");
        let gaps: Vec<f32> = ys.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps.iter().all(|g| *g >= 34.0), "{gaps:?}");
        assert!(gaps.iter().filter(|g| **g > 72.0).count() <= 2, "only where a badge took one out: {gaps:?}");
        let n = c.candles().len();
        let values: Vec<f64> = (0..n).map(|i| i as f64).collect();
        c.set_formula("fx-a", "Perp", "pane\t1\noverlay\t30\t5\nplot\tline\t-\t15\t0\t0\t0\tBybit\n", &values, false);
        c.render(1_800_000_000_000);
        let band = c.panes.iter().find(|p| p.over).copied().expect("the overlay");
        assert!(labels(&mut c).iter().all(|y| *y < band.plot.y), "no price written beside the overlay");
    }

    /// The tick labels written beside the price pane, top first.
    fn axis_texts(c: &mut Chart) -> Vec<String> {
        c.render(1_800_000_000_000);
        let plot_w = c.plot_width();
        let bottom = c.panes[0].plot.bottom();
        let text = Theme::default().text;
        let frame = c.render(1_800_000_000_000);
        let mut labels: Vec<(f32, String)> = frame.texts.iter().filter(|t| (t.x - (plot_w + 6.0)).abs() < 0.5 && t.color == text && t.y < bottom).map(|t| (t.y, t.text.clone())).collect();
        labels.sort_by(|a, b| a.0.total_cmp(&b.0));
        labels.into_iter().map(|l| l.1).collect()
    }

    /// A RELIANCE-like daily chart: ₹1,150 to ₹1,420, on the owner's scale, regular and logarithmic.
    #[test]
    fn a_stock_around_twelve_hundred_reads_every_fifty_rupees_on_either_scale() {
        for log in [false, true] {
            let mut c = Chart::new(ChartTimeframe::H1);
            c.resize(900.0, 420.0, 1.0);
            let bars: Vec<Candle> = candles(300).into_iter().enumerate().map(|(i, b)| {
                let p = 1_285.0 + (i as f64 / 23.0).sin() * 120.0;
                Candle { open: p - 4.0, high: p + 15.0, low: p - 15.0, close: p + 4.0, ..b }
            }).collect();
            c.set_candles(bars);
            c.set_price_decimals(Some(2));
            c.set_log_scale(log);
            let labels = axis_texts(&mut c);
            assert!(labels.len() >= 6, "log {log}: {labels:?}");
            let values: Vec<f64> = labels.iter().map(|l| l.replace(',', "").parse().unwrap()).collect();
            assert!(values.windows(2).all(|w| (w[0] - w[1] - 50.0).abs() < 1e-9 || (w[0] - w[1] - 100.0).abs() < 1e-9), "every fifty, or a hundred where a badge took one: log {log}: {labels:?}");
            assert!(values.iter().all(|v| v % 50.0 == 0.0), "{labels:?}");
        }
    }

    #[test]
    fn a_percentage_scale_writes_round_percentages_from_the_first_bar_in_view() {
        let mut c = chart();
        c.set_percent_scale(true);
        let labels = axis_texts(&mut c);
        assert!(labels.len() >= 5 && labels.iter().all(|l| l.ends_with('%')), "{labels:?}");
        let pct: Vec<f64> = labels.iter().map(|l| l.trim_end_matches('%').parse().unwrap()).collect();
        let step = pct[0] - pct[1];
        assert!(step > 0.0 && pct.windows(2).all(|w| ((w[0] - w[1]) / step).fract().abs() < 1e-6), "round steps: {labels:?}");
        assert!(labels.iter().any(|l| l.starts_with('+')) || labels.iter().any(|l| l.starts_with('-')), "{labels:?}");
        c.set_percent_scale(false);
        assert!(axis_texts(&mut c).iter().all(|l| !l.ends_with('%')));
    }

    #[test]
    fn the_chart_sets_how_dense_its_price_labels_are() {
        let mut c = chart();
        let normal = axis_texts(&mut c).len();
        c.set_styles("chart/tickGap=32");
        let dense = axis_texts(&mut c).len();
        c.set_styles("chart/tickGap=120");
        let sparse = axis_texts(&mut c).len();
        assert!(dense > normal && sparse < normal, "{dense} {normal} {sparse}");
    }

    #[test]
    fn the_chart_settings_hide_the_last_price_tag_and_countdown_and_hollow_the_rising_candles() {
        let mut c = chart();
        let now = 1_800_000_000_000;
        let tags = |c: &mut Chart| {
            let plot_w = c.plot_width();
            let text = Theme::default().text;
            c.render(now).texts.iter().filter(|t| t.x >= plot_w && t.color != text).count()
        };
        let both = tags(&mut c);
        c.set_styles("price/lastBadge=,1,1");
        assert_eq!(tags(&mut c), both - 1, "the last price's tag gone");
        c.set_styles("price/lastBadge=,1,1;chart/countdown=,1,1");
        assert_eq!(tags(&mut c), both - 2, "and the countdown");
        let t = Theme::default();
        let filled = painted(c.render(now), t.bull.with_alpha(t.candle_alpha));
        c.set_styles("price/hollow=1");
        let hollow = painted(c.render(now), t.bull.with_alpha(t.candle_alpha));
        assert!(hollow < filled && hollow > 0, "rising candles outlined, not filled: {hollow} of {filled}");
    }

    #[test]
    fn the_forming_candle_is_as_solid_as_a_closed_one_and_so_is_its_volume() {
        let bars = candles(500);
        let next = Candle { open_time: bars[499].open_time + HOUR, open: 100.0, high: 140.0, low: 90.0, close: 130.0, ..bars[499] };
        let form = LiveBar { open_time: next.open_time, open: next.open, high: next.high, low: next.low, close: next.close, volume: next.volume, closed: false };
        for styles in ["", "price/solid=1", "price/volBody=1", "price/bars=1"] {
            let drawn = |closed: bool| {
                let mut c = chart();
                c.set_styles(styles);
                let mut all = candles(500);
                if closed { all.push(next) }
                c.set_candles(all);
                if !closed { c.set_live(Some(form)) }
                let f = c.render(1_800_000_000_000);
                let mut inks: Vec<[u8; 4]> = f.colors.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect();
                inks.sort_unstable();
                inks.dedup();
                inks
            };
            assert_eq!(drawn(false), drawn(true), "{styles}: no ink of its own");
        }
    }

    /// 500 bars, a heavy one every seventh and a run of them at the end, as volume candles side by side.
    fn side_by_side() -> (Chart, Vec<Candle>) {
        let mut bars = candles(500);
        for (i, b) in bars.iter_mut().enumerate() {
            b.volume = if i > 490 { 3_000.0 } else if i % 7 == 0 { 500.0 } else { 20.0 + (i % 5) as f64 * 25.0 };
        }
        let mut c = chart();
        c.set_candles(bars.clone());
        c.set_styles("price/volBody=1");
        c.render(1_800_000_000_000);
        (c, bars)
    }

    #[test]
    fn volume_candles_side_by_side_never_cover_each_other_at_any_zoom() {
        for dpr in [1.0, 2.0] {
            let (mut c, _) = side_by_side();
            c.resize(1000.0, 600.0, dpr);
            for spacing in [0.8, 1.5, 2.4, 3.0, 4.7, 6.0, 11.3, 20.0, 47.0] {
                c.time.bar_spacing = spacing;
                c.render(1_800_000_000_000);
                let (i0, i1) = c.visible_indices(0.0);
                let columns = c.slot_columns(i0, i1, dpr).expect("side by side");
                for i in i0..i1 {
                    let apart = c.time.x(i as f64 + 1.0) - c.time.x(i as f64);
                    let bodies = f64::from(candle_widths(c.time.slot(i), dpr).0 + candle_widths(c.time.slot(i + 1), dpr).0) / 2.0 / f64::from(dpr);
                    let bars = f64::from(columns[i - i0] + columns[i + 1 - i0]) / 2.0;
                    // A bar narrower than a pixel is still drawn as one.
                    let thin = c.time.slot(i).min(c.time.slot(i + 1)) * f64::from(dpr) < 2.0;
                    assert!(thin || (bodies <= apart && bars <= apart), "spacing {spacing}, bar {i}: {bodies} {bars} in {apart}");
                }
                assert!(c.time.slot(497) > 3.0 * c.time.slot(481), "a heavy bar is wide");
            }
        }
    }

    #[test]
    fn side_by_side_the_view_holds_while_the_live_bar_grows_and_older_bars_come() {
        let now = 1_800_000_000_000;
        let (mut c, bars) = side_by_side();
        let live = |v: f64| Some(LiveBar { open_time: bars[499].open_time + HOUR, open: 125.0, high: 126.0, low: 124.0, close: 125.5, volume: v, closed: false });
        c.set_live(live(10.0));
        c.render(now);
        let edge = c.time.edge_x(501.0);
        let (room, width, before) = (c.right_room(), c.time.slot(500), c.time.x(480.0));
        assert!((room - RIGHT_MARGIN_BARS).abs() < 1e-6, "{room}");
        c.set_live(live(4_000.0));
        c.render(now);
        assert!(c.time.slot(500) > width * 3.0, "volume alone widens it");
        assert!((c.time.edge_x(501.0) - edge).abs() < 1e-6 && c.time.x(480.0) < before, "to the left, the space after it kept");
        // Scrolled back, nothing moves.
        c.time.pan(900.0);
        c.render(now);
        let held = c.time.x(400.0);
        c.set_live(live(9_000.0));
        c.render(now);
        assert!((c.time.x(400.0) - held).abs() < 1e-6);
        // 300 older bars before the first.
        let mut more: Vec<Candle> = (0..300).map(|i| Candle { open_time: bars[0].open_time - (300 - i) * HOUR, volume: 40.0 + (i % 9) as f64, ..bars[0].clone() }).collect();
        more.extend(bars);
        c.set_candles(more);
        c.render(now);
        assert!((c.time.x(700.0) - held).abs() < 1e-6, "older bars leave the view where it was");
        // Overlapping, and as plain candles: every bar one column again.
        c.set_styles("price/volBody=1;price/volOverlap=1");
        c.render(now);
        assert!(c.time.warp.is_empty());
    }

    #[test]
    fn side_by_side_drawings_and_steps_go_by_bars_not_pixels() {
        let (mut c, bars) = side_by_side();
        let at = |i: usize| bars[i].open_time as f64;
        c.set_drawings(vec![DrawingShape::new(Some(7), DrawingKind::Trendline, vec![Anchor { time: at(470), price: 120.0 }, Anchor { time: at(492), price: 125.0 }])]);
        c.render(1_800_000_000_000);
        let (from, to) = (c.time.x(485.0) as f32, c.time.x(495.0) as f32);
        c.move_shape(7, (from, 200.0), (to, 200.0));
        let moved = |c: &Chart, k: usize| time_to_logical(&c.times, c.drawings.iter().find(|d| d.id == Some(7)).unwrap().points[k].time).unwrap();
        assert!((moved(&c, 0) - 480.0).abs() < 0.01 && (moved(&c, 1) - 502.0).abs() < 0.01, "ten bars along, as the pointer went");
        let end = c.time.visible().1;
        c.step_bars(1.0);
        assert!((c.time.visible().1 - (end - 1.0)).abs() < 1e-6, "one bar, however wide");
        let time = c.edge_time().unwrap();
        c.step_bars(20.0);
        c.set_edge_time(time);
        assert_eq!(c.edge_time(), Some(time));
        // An index, with no volume to go by: plain candles.
        let mut flat = bars;
        for b in &mut flat {
            b.volume = 0.0;
        }
        c.set_candles(flat);
        c.render(1_800_000_000_000);
        assert!((c.time.slot(3) - c.time.slot(497)).abs() < 1e-9);
    }

    #[test]
    fn overlapping_volume_candles_widen_the_bodies_by_volume_within_their_slots_and_fall_back_without_volume() {
        let now = 1_800_000_000_000;
        let t = Theme::default();
        // The bodies' widths: the candles' fill in rects wider than a wick, six vertices apiece.
        let bodies = |c: &mut Chart| -> Vec<f32> {
            let f = c.render(now);
            let fills = [t.bull.with_alpha(t.candle_alpha), t.bear.with_alpha(t.candle_alpha)].map(|c| [c.r, c.g, c.b, c.a]);
            (0..f.colors.len() / 24)
                .filter(|q| fills.iter().any(|c| f.colors[q * 24..q * 24 + 4] == c[..]))
                .map(|q| {
                    let xs: Vec<f32> = (0..6).map(|v| f.positions[(q * 6 + v) * 2]).collect();
                    xs.iter().copied().fold(f32::MIN, f32::max) - xs.iter().copied().fold(f32::MAX, f32::min)
                })
                .filter(|w| *w > 1.5)
                .collect()
        };
        let mut c = chart();
        // Quiet days and heavy ones: a spike every seventh bar.
        let mut bars = candles(500);
        for (i, b) in bars.iter_mut().enumerate() {
            b.volume = if i % 7 == 0 { 500.0 } else { 20.0 + (i % 5) as f64 * 25.0 };
        }
        c.set_candles(bars);
        c.time.bar_spacing = 20.0;
        let plain = bodies(&mut c);
        // One width, give or take the pixel a body snaps to.
        assert!(!plain.is_empty() && plain.iter().all(|w| (w - plain[0]).abs() <= 1.0), "plain candles: one width {plain:?}");
        let x_before = c.time.x(450.0);
        c.set_styles("price/volBody=1;price/volOverlap=1");
        let wide = bodies(&mut c);
        assert_eq!(c.time.x(450.0), x_before, "every bar keeps its slot");
        assert!(wide.iter().all(|w| *w <= 60.0 && *w >= 2.0), "three slots at the most: {wide:?}");
        let (lo, hi) = (wide.iter().copied().fold(f32::MAX, f32::min), wide.iter().copied().fold(f32::MIN, f32::max));
        assert!(hi > 20.0 && lo < plain[0], "a heavy day past its slot, a quiet one thinner: {lo}..{hi}");
        // A rolling reference and an exaggeration both change the picture.
        c.set_styles("price/volBody=1;price/volOverlap=1;price/volRef=20");
        assert_ne!(bodies(&mut c), wide);
        c.set_styles("price/volBody=1;price/volOverlap=1;price/volExag=200");
        assert_ne!(bodies(&mut c), wide);
        c.set_styles("price/volBody=1;price/volOverlap=1;price/volSize=150");
        assert_ne!(bodies(&mut c), wide);
        // An index: no volume at all, plain candles.
        let mut flat = candles(500);
        for b in &mut flat {
            b.volume = 0.0;
        }
        c.set_candles(flat);
        c.set_styles("price/volBody=1;price/volOverlap=1");
        let none = bodies(&mut c);
        assert!(!none.is_empty() && none.iter().all(|w| (w - plain[0]).abs() <= 1.0), "plain candles without volume");
    }

    #[test]
    fn bars_are_a_stem_and_two_ticks_an_hlc_one_without_the_opens_and_thicker_by_volume() {
        let mut c = chart();
        let mut bars = candles(500);
        for (i, b) in bars.iter_mut().enumerate() {
            // Wide open and close, so no two parts share an edge.
            (b.open, b.close) = (b.low + 0.5, b.high - 0.5);
            b.volume = if i % 7 == 0 { 900.0 } else { 100.0 };
        }
        c.set_candles(bars);
        c.time.bar_spacing = 20.0;
        c.set_hidden("volume");
        let up = c.theme.bull.with_alpha(c.theme.candle_alpha).readable_on(c.theme.background);
        // Each quad in the bars' colour: its width and height.
        let quads = |c: &mut Chart| -> Vec<(f32, f32)> {
            let f = c.render(1_800_000_000_000);
            f.colors
                .chunks(24)
                .zip(f.positions.chunks(12))
                .filter(|(k, _)| k.chunks(4).all(|v| v == [up.r, up.g, up.b, up.a]))
                .map(|(_, p)| {
                    let (xs, ys): (Vec<f32>, Vec<f32>) = p.chunks(2).map(|v| (v[0], v[1])).unzip();
                    let span = |v: &[f32]| v.iter().copied().fold(f32::MIN, f32::max) - v.iter().copied().fold(f32::MAX, f32::min);
                    (span(&xs), span(&ys))
                })
                .collect()
        };
        c.set_styles("price/bars=1");
        let ohlc = quads(&mut c);
        let stems = |q: &[(f32, f32)]| q.iter().filter(|(w, h)| h > w).map(|q| q.0).collect::<Vec<_>>();
        let ticks = |q: &[(f32, f32)]| q.iter().filter(|(w, h)| w > h).count();
        assert!(stems(&ohlc).len() > 10 && stems(&ohlc).iter().all(|w| *w == 3.0), "{ohlc:?}");
        // The bars cut by the plot's edges may lose a tick.
        assert!(ticks(&ohlc).abs_diff(2 * stems(&ohlc).len()) <= 2, "an open's and a close's each");
        c.set_styles("price/bars=1;price/barHlc=1");
        let hlc = quads(&mut c);
        assert!(ticks(&hlc).abs_diff(stems(&hlc).len()) <= 2, "the close's alone");
        c.set_styles("price/bars=1;price/barVol=1");
        let vol = stems(&quads(&mut c));
        let (lo, hi) = (vol.iter().copied().fold(f32::MAX, f32::min), vol.iter().copied().fold(f32::MIN, f32::max));
        assert!(hi >= 2.0 * lo && hi < 20.0, "thick on heavy days: {lo}..{hi}");
        // Without volume, plain bars; as a line, no bars.
        let mut flat = c.candles.clone();
        flat.iter_mut().for_each(|b| b.volume = 0.0);
        c.set_candles(flat);
        assert!(stems(&quads(&mut c)).iter().all(|w| *w == 3.0));
        c.set_styles("price/bars=1;price/line=#2962ff,2");
        assert!(quads(&mut c).is_empty());
    }

    #[test]
    fn a_line_goes_through_the_price_it_is_asked_for_and_fills_under_it_as_an_area() {
        let mut c = chart();
        let now = 1_800_000_000_000;
        c.set_styles("price/line=#2962ff,2");
        let closes = c.render(now).positions.clone();
        c.set_styles("price/line=#2962ff,2;price/lineSource=2");
        assert_ne!(c.render(now).positions, closes, "through the highs");
        c.set_styles("price/line=#2962ff,2;price/area=,1");
        let shade = Color::hex(0x2962ff).with_alpha(0x38);
        assert!(painted(c.render(now), shade) > 0, "the area under it");
    }

    #[test]
    fn two_overlays_stack_up_from_the_foot() {
        let mut c = chart();
        let n = c.candles().len();
        let stacked = { c.render(1_800_000_000_000); c.panes.len() };
        let values: Vec<f64> = (0..n).map(|i| i as f64).collect();
        c.set_formula("fx-a", "Perp", "pane\t1\noverlay\t30\t5\nplot\tline\t-\t15\t0\t0\t0\tBybit\n", &values, false);
        c.set_formula("fx-b", "Spot", "pane\t1\noverlay\t20\t10\nplot\tline\t-\t15\t0\t0\t0\tBybit\n", &values, false);
        c.render(1_800_000_000_000);
        let (price, first, second) = (c.panes[0], c.panes[stacked], c.panes[stacked + 1]);
        assert!(first.over && second.over && first.group != second.group);
        assert!((first.plot.bottom() - price.plot.bottom()).abs() < 0.5 && (second.plot.bottom() - first.plot.y).abs() < 0.5, "the second on top of the first");
        assert!((price.scale.margins.1 - 0.6).abs() < 1e-6, "both, and the wider gap: {}", price.scale.margins.1);
        // Taller together than the pane holds: shortened alike.
        c.set_formula("fx-b", "Spot", "pane\t1\noverlay\t80\t10\nplot\tline\t-\t15\t0\t0\t0\tBybit\n", &values, false);
        c.render(1_800_000_000_000);
        assert!(c.panes[stacked + 1].plot.y > c.panes[0].plot.y + c.panes[0].plot.h * 0.1, "never past the top");
    }

    #[test]
    fn an_overlay_lies_along_the_candles_foot_the_candles_kept_above_it() {
        let mut c = chart();
        let n = c.candles().len();
        let stacked = { c.render(1_800_000_000_000); c.panes.len() };
        // Two lines named after exchanges, a big dollar figure each.
        let mut values: Vec<f64> = (0..n).map(|i| -4.2e8 + i as f64).collect();
        values.extend((0..n).map(|i| 1.3e8 - i as f64));
        let meta = "pane\t1\noverlay\t30\t5\nplot\tline\t-\t15\t0\t0\t0\tBinance\nplot\tline\t-\t15\t0\t0\t0\tTotal\n";
        c.set_formula("fx-tradoor.cvdaggregated", "CVD Aggregated", meta, &values, false);
        let frame = c.render(1_800_000_000_000);
        let (texts, icons) = (frame.texts.iter().map(|t| t.text.clone()).collect::<Vec<_>>(), frame.icons.iter().map(|i| i.mark).collect::<Vec<_>>());
        assert_eq!(c.panes.len(), stacked + 1);
        let (price, band) = (c.panes[0], c.panes[stacked]);
        assert!(band.over && band.group == Group::Formula(0));
        assert!((band.plot.bottom() - price.plot.bottom()).abs() < 0.5 && (band.plot.h - price.plot.h * 0.3).abs() < 0.5, "the foot of the candle pane, 30% of it");
        assert!(price.scale.margins.1 >= 0.35 - 1e-9, "the candles keep above it and the 5% gap");
        let (i0, i1) = c.visible_indices(0.0);
        let lowest = c.candles()[i0..=i1.min(n - 1)].iter().map(|k| k.low).fold(f64::INFINITY, f64::min);
        assert!((price.scale.y(lowest) as f32) < band.plot.y, "no candle reaches into it");
        assert_eq!(c.pane_at(band.plot.y + 2.0), Some(0), "the pointer over it is on the candles");
        assert!(texts.iter().any(|t| t == "-420.0M") && texts.iter().any(|t| t.ends_with('M') && t.starts_with("130")), "K, M and B: {texts:?}");
        assert_eq!(icons, [0], "Binance's mark on its badge, none on the total's");
        // Sent to a pane of its own, it stacks again.
        c.set_formula("fx-tradoor.cvdaggregated", "CVD Aggregated", "pane\t1\nplot\tline\t-\t15\t0\t0\t0\tBinance\nplot\tline\t-\t15\t0\t0\t0\tTotal\n", &values, false);
        c.render(1_800_000_000_000);
        assert!(c.panes.iter().all(|p| !p.over) && c.panes.len() == stacked + 1);
    }

    #[test]
    fn the_page_colours_the_charts_own_volume_bar_by_bar() {
        let mut c = chart();
        let n = c.candles().len();
        let of = |c: &mut Chart, k: [u8; 4]| c.render(1_800_000_000_000).colors.chunks(4).filter(|v| *v == k).count();
        let (up, down) = (c.theme.study_up.with_alpha(c.theme.volume_alpha), c.theme.study_down.with_alpha(c.theme.volume_alpha));
        let own = |c: &mut Chart| of(c, [up.r, up.g, up.b, up.a]) + of(c, [down.r, down.g, down.b, down.a]);
        let before = own(&mut c);
        // The last bar but one; 0 leaves the others as they are.
        let values: Vec<f64> = (0..n).map(|i| if i == n - 2 { f64::from(0x1234_56ff_u32) } else { 0.0 }).collect();
        c.set_formula("ws", "Trends", "pane\t0\nvolumes\n", &values, false);
        let one = of(&mut c, [0x12, 0x34, 0x56, 0xff]);
        assert!(one > 0 && own(&mut c) == before - one, "{one} of {before}");
        c.set_hidden("ws");
        assert_eq!(own(&mut c), before, "hidden, the volume is its own again");
    }

    #[test]
    fn a_script_s_words_by_a_bar_stand_over_the_marks_under_it() {
        let mut c = chart();
        let i = (c.candles().len() - 5) as f64;
        let low = c.candles()[i as usize].low;
        c.set_formula("ws", "Trends", "pane\t0\nlabel\t287454207\t0\t5\t1\t0\t●\nlabel\t1432778751\t0\t1\t1\t0\tSETUP\n", &[i, 0.0, i, low], false);
        let frame = c.render(1_800_000_000_000);
        let at = |k: [u8; 4]| frame.colors.chunks(4).enumerate().filter(move |(_, v)| *v == k).map(|(n, _)| n).collect::<Vec<_>>();
        let (dot, words) = (at([0x11, 0x22, 0x33, 0xff]), at([0x55, 0x66, 0x77, 0xff]));
        assert!(!dot.is_empty() && dot.last() < words.first(), "{:?} {:?}", dot.last(), words.first());
    }

    #[test]
    fn a_pane_of_coloured_rows_or_a_word_a_stretch_has_no_scale() {
        let mut c = chart();
        let n = c.candles().len();
        let (blue, red) = (0x0102_03ff_u32, 0x0405_06ff_u32);
        // Two rows of a colour each, and a figure for the legend alone.
        let values: Vec<f64> = [f64::from(blue), f64::from(red), 63.0].iter().flat_map(|v| vec![*v; n]).collect();
        c.set_formula("ws-trBreadth", "Heat", "pane\t1\nrows\t20-day\u{1f}50-day\nplot\tline\t255\t0\t0\t0\t0\t20-day\n", &values, false);
        let frame = c.render(1_800_000_000_000).clone();
        let pane = *c.panes.iter().find(|p| p.group != Group::Price && matches!(p.group, Group::Formula(_))).unwrap();
        let ys = |f: &Frame, k: [u8; 4]| f.colors.chunks(4).zip(f.positions.chunks(2)).filter(|(v, _)| *v == k).map(|(_, p)| p[1]).fold((f32::MAX, f32::MIN), |(a, b), y| (a.min(y), b.max(y)));
        let (top, foot) = (ys(&frame, [1, 2, 3, 255]), ys(&frame, [4, 5, 6, 255]));
        assert!(top.0 >= pane.plot.y && top.1 <= foot.0 + 1.0 && foot.1 <= pane.plot.bottom() + 1.0 && foot.1 > foot.0, "{top:?} over {foot:?}");
        assert!(frame.texts.iter().any(|t| t.text == "20-day") && frame.texts.iter().any(|t| t.text == "50-day"));
        let on_scale = |f: &Frame| f.texts.iter().filter(|t| t.y > pane.plot.y && t.y < pane.plot.bottom() && t.text.parse::<f64>().is_ok()).count();
        assert_eq!(on_scale(&frame), 0, "no figure on its scale");
        c.set_formula("ws-trBreadth", "Phase", "pane\t1\nribbon\t16909311\t0\tStrong\u{1f}\t0/1\n", &[0.0, n as f64], false);
        let frame = c.render(1_800_000_000_000).clone();
        let band = ys(&frame, [1, 2, 3, 255]);
        assert!(band.1 - band.0 > pane.plot.h / 2.0 && frame.texts.iter().any(|t| t.text == "Strong") && on_scale(&frame) == 0, "{band:?}");
    }

    #[test]
    fn a_volume_band_stands_where_the_charts_own_volume_does_and_takes_its_place() {
        let mut c = chart();
        let n = c.candles().len();
        let stacked = c.panes.len();
        // The chart's own volume bars: vertices in their colour, at the price pane's foot.
        let own_volume = |c: &mut Chart| {
            let up = c.theme.study_up.with_alpha(c.theme.volume_alpha);
            let frame = c.render(1_800_000_000_000);
            frame.colors.chunks(4).filter(|k| *k == [up.r, up.g, up.b, up.a]).count()
        };
        assert!(own_volume(&mut c) > 0, "the chart's own volume to start with");
        let price_range = c.panes[0].scale.range;
        // Pocket Pivot Volume as ppv.frost sends it: millions of shares a bar, a label over one,
        // a faint band behind another, a table at the top left and an average line.
        let shade = 0x2962_ff1f_u32;
        let mut values: Vec<f64> = (0..n).map(|i| 4.0e6 + (i % 9) as f64 * 1.0e6).collect();
        values.extend(vec![4_321_000.0; n]);
        values.extend((0..n).map(|i| if i == n - 3 { f64::from(shade) } else { 0.0 }));
        values.extend([(n - 1) as f64, 12.0e6]);
        let meta = "pane\t1\nplot\thistogram\t-\t15\t0\t0\t0\tVolume\nplot\tline\t-\t15\t0\t0\t0\tVolume MA\nbg\nlabel\t0\t0\t0\t0\t0\tHVE\u{1f}1.2 Cr\ntable\t0\t0\ncell\t0\t0\t0\t0\tRVol\nband\n";
        c.set_formula("fx-tradoor.ppv", "Pocket Pivot Volume", meta, &values, false);
        assert_eq!(own_volume(&mut c), 0, "the chart's own volume bars give way: not drawn twice");
        let frame = c.render(1_800_000_000_000).clone();
        assert_eq!(c.panes.len(), stacked + 1, "no pane of its own");
        let (price, band) = (c.panes[0], c.panes[stacked]);
        assert!(band.over && matches!(band.group, Group::Formula(_)));
        assert!((band.plot.bottom() - price.plot.bottom()).abs() < 0.5 && (band.plot.h - price.plot.h * 0.18).abs() < 0.5, "the foot of the price pane, the volume's 18%");
        assert!(price.scale.margins.1 >= 0.2 - 1e-9, "the candles keep above it");
        assert_eq!(band.scale.margins.1, 0.0, "its bars stand on the foot");
        assert!(price.scale.range.1 < 1.0e5 && (price.scale.range.1 - price_range.1).abs() < (price_range.1 - price_range.0), "millions of shares leave the price scale be");
        // The label over the tallest bar fits in the band, on its scale.
        assert!(band.scale.range.1 > 12.0e6 && band.scale.y(12.0e6) as f32 > band.plot.y + 20.0, "room for HVE over the bar: {:?}", band.scale.range);
        // Its table at the price pane's top left, its band across the whole price pane.
        let cell = frame.texts.iter().find(|t| t.text == "RVol").expect("the table");
        assert!(cell.y < price.plot.y + 40.0 && cell.x < 60.0, "on the price pane's top left: {}, {}", cell.x, cell.y);
        let ink = c.ink(shade).shade();
        let ys: Vec<f32> = frame.colors.chunks(4).zip(frame.positions.chunks(2)).filter(|(k, _)| *k == [ink.r, ink.g, ink.b, ink.a]).map(|(_, p)| p[1]).collect();
        assert!(ys.iter().any(|y| (*y - price.plot.y).abs() < 0.5) && ys.iter().any(|y| (*y - price.plot.bottom()).abs() < 0.5), "the background top to foot");
        // Nothing of it on the price axis; its figures in the price pane's legend.
        assert!(!frame.texts.iter().any(|t| t.text.contains("4.32M")), "no badge");
        let legend = c.legend();
        assert!(!legend.panes.iter().any(|p| p.0 == band.group.as_str()), "no strip of its own to list it at");
        assert!(legend.values.iter().any(|(k, v)| k.starts_with("fx-tradoor.ppv:") && v.contains("4.32")), "{:?}", legend.values);
        // Hidden, the chart's own volume is back; the reader's hidden layers are as they were.
        c.set_hidden("fx-tradoor.ppv");
        assert!(own_volume(&mut c) > 0);
        assert!(c.panes.iter().all(|p| !p.over));
        c.set_hidden("");
        assert_eq!(own_volume(&mut c), 0);
        // In a pane of its own (the "Show on" setting), the volume is drawn again.
        c.set_formula("fx-tradoor.ppv", "Pocket Pivot Volume", &meta.replace("band\n", ""), &values, false);
        assert!(own_volume(&mut c) > 0);
        assert!(c.panes.iter().all(|p| !p.over) && c.panes.len() == stacked + 1);
    }

    #[test]
    fn a_formulas_candles_and_bars_draw_in_its_pane_in_the_colours_it_gives() {
        let mut c = chart();
        let n = c.candles().len();
        let (green, gray) = (0x26a6_9aff_u32, 0x7878_78ff_u32);
        let mut values = Vec::new();
        for shift in [0.0, 10.0, -10.0, 5.0] {
            values.extend((0..n).map(|i| if i == 2 { f64::NAN } else { 100.0 + i as f64 + shift }));
        }
        // Bodies: none on bar 4, green on the rest; wicks gray.
        values.extend((0..n).map(|i| if i == 4 { 0.0 } else { f64::from(green) }));
        values.extend(vec![f64::from(gray); n]);
        c.set_formula("fx-k", "Mine", "pane\t1\ncandles\t0\t1\t1\t0\tShifted\n", &values, false);
        let study = c.formulas.iter().find(|s| s.id == "fx-k").expect("kept");
        assert_eq!(study.candles.len(), n);
        assert_eq!(study.candles[1], Some([101.0, 111.0, 91.0, 106.0]));
        assert_eq!(study.candles[2], None, "a value missing: no candle");
        assert_eq!((study.lines.len(), study.lines[0].label.as_str(), study.lines[0].style, study.lines[0].values[1]), (1, "Shifted", LineStyle::None, Some(106.0)));
        let art = study.art.as_ref().expect("its colours");
        assert!(!art.ohlc && art.candle_colors[4] == 0 && art.wick_colors[0] == gray && art.border_colors.is_empty());
        let candles = c.render(1_800_000_000_000).positions.len();
        c.set_formula("fx-k", "Mine", "pane\t1\ncandles\t1\t0\t0\t0\tBars\n", &values[..4 * n], false);
        assert!(c.formulas[0].art.as_ref().is_some_and(|a| a.ohlc));
        let bars = c.render(1_800_000_000_000).positions.len();
        c.set_formula("fx-k", "Mine", "pane\t1\nplot\tline\t0\t15\t0\t0\t0\tNone\n", &values[..n], false);
        let none = c.render(1_800_000_000_000).positions.len();
        assert!(candles > none && bars > none, "{candles} and {bars} against {none}");
    }

    #[test]
    fn a_formula_keeps_a_style_for_each_line_fill_and_mark_it_may_draw() {
        let mut c = chart();
        let n = c.candles().len();
        // As many as a script may draw: 32 lines and its candles, 16 fills, the last between lines 31 and 32, and 16 marks.
        let (mut meta, mut values) = (String::from("pane\t1\n"), Vec::new());
        for k in 0..32 {
            meta += &format!("plot\tline\t-\t15\t0\t0\t0\tLine {k}\n");
            values.extend((0..n).map(|i| (i + k) as f64));
        }
        meta += "candles\t0\t0\t0\t0\tCandles\n";
        values.extend((0..4 * n).map(|i| 100.0 + (i % n) as f64));
        for k in 0..16 {
            meta += &format!("fill\t{}\t{}\t0\n", 2 * k, 2 * k + 1);
        }
        // The first mark hits on every bar; the others keep their own styles all the same.
        for k in 0..16 {
            meta += &format!("mark\t1\t0\tMark {k}\n");
            values.extend((0..n).map(|i| if k == 0 || i == k { 1.0 } else { 0.0 }));
        }
        c.set_formula("fx-many", "Many", &meta, &values, false);
        let study = c.formulas.iter().find(|s| s.id == "fx-many").expect("kept");
        let distinct = |keys: Vec<&str>| keys.into_iter().collect::<std::collections::HashSet<_>>().len();
        assert_eq!((study.lines.len(), distinct(study.lines.iter().map(|l| l.key).collect())), (33, 33), "a style each, the candles' close too");
        assert_eq!(study.fills.len(), 16, "a fill between lines past the 16th is drawn");
        assert_eq!((study.fills[15].upper, study.fills[15].lower), ("p30", "p31"));
        assert_eq!(distinct(study.fills.iter().map(|f| f.key).collect()), 16);
        let mark = |text: &str| study.markers.iter().find(|m| m.text == text).map(|m| m.plot);
        assert_eq!((mark("Mark 0"), mark("Mark 1"), mark("Mark 15")), (Some("m0"), Some("m1"), Some("m15")));
    }

    #[test]
    fn a_script_pane_makes_room_for_its_labels_above_and_below() {
        let mut c = chart();
        let n = c.candles().len();
        let values: Vec<f64> = (0..n).map(|i| 100.0 + (i % 7) as f64).collect();
        let hist = "pane\t1\nplot\thistogram\t-\t15\t0\t0\t0\tVolume\n";
        let range = |c: &mut Chart| {
            c.render(1_800_000_000_000);
            let pane = c.panes.iter().find(|p| matches!(p.group, Group::Formula(_))).expect("its pane");
            pane.scale.range
        };
        c.set_formula("fx-v", "Vol", hist, &values, false);
        let (lo, hi) = range(&mut c);
        // A label over the tallest bar in view, and a square under 0.
        let last = (n - 1) as f64;
        let labels = format!("{hist}label\t0\t0\t0\t0\t0\tHVE\u{1f}12.5 L\nlabel\t0\t0\t1\t0\t1\t■\n");
        let mut with = values.clone();
        with.extend([last, 106.0, last, 0.0]);
        c.set_formula("fx-v", "Vol", &labels, &with, false);
        let (lo2, hi2) = range(&mut c);
        assert!(hi2 > hi + 1.0 && lo2 < lo, "room above and below: {lo}..{hi} became {lo2}..{hi2}");
        let pane = *c.panes.iter().find(|p| matches!(p.group, Group::Formula(_))).unwrap();
        let tall = pane.scale.height * (1.0 - pane.scale.margins.0 - pane.scale.margins.1);
        assert!((hi2 - 106.0) / (hi2 - lo2) * tall >= 2.0 * c.theme.font_px as f64 * 0.8 * 1.3 + 13.0, "two lines over the bar fit");
        assert!((0.0 - lo2) / (hi2 - lo2) * tall >= c.theme.font_px as f64 * 0.8 * 1.3 + 13.0, "the square under 0 fits");
    }

    #[test]
    fn a_spike_cut_is_most_values_reach_and_a_little_more() {
        // A hundred days of 2 to 5 lakh, and one of 30 × the usual: cut near the 95th percentile.
        let mut v: Vec<f64> = (0..100).map(|i| 200_000.0 + (i % 4) as f64 * 100_000.0).collect();
        v[50] = 11_000_000.0;
        let cut = spike_cut(&v).unwrap();
        assert!((cut - 500_000.0 * SPIKE_ROOM).abs() < 1.0, "{cut}");
        // Even, nothing is cut: the largest is under 1.2 × the 95th.
        let flat: Vec<f64> = (0..100).map(|i| 1_000.0 + (i % 10) as f64).collect();
        assert_eq!(spike_cut(&flat), Some(1_009.0));
        // Under 20 values the 95th percentile is the largest: a spike among few is shown whole.
        assert_eq!(spike_cut(&[1.0, 2.0, 3.0, 300.0]), Some(300.0));
        // Not a number is left out; all 0 cuts at 0, as the whole of it; none is none.
        assert_eq!(spike_cut(&[f64::NAN, 5.0, f64::INFINITY, 4.0]), Some(5.0));
        assert_eq!(spike_cut(&[0.0; 40]), Some(0.0));
        assert_eq!(spike_cut(&[]), None);
        assert_eq!(spike_cut(&[f64::NAN]), None);
        // A thin market, 0 most days: not every bar cut to nothing.
        let mut thin = vec![0.0; 100];
        thin[10] = 500.0;
        thin[20] = 900.0;
        assert_eq!(spike_cut(&thin), Some(900.0));
        // Below 0 counts by its size: a histogram either side of 0.
        let both: Vec<f64> = (0..100).map(|i| if i % 2 == 0 { 10.0 } else { -10.0 }).chain([-1_000.0]).collect();
        assert!((spike_cut(&both).unwrap() - 12.0).abs() < 1e-9);
    }

    /// Pocket Pivot Volume as it sends itself: bars of 2 to 5 lakh, one of 30 × in view, with its
    /// HVE label over it and HVY over the bar after, and a Bull Snort square under 0 on another.
    fn spiked(c: &mut Chart, extra: &str) -> (PaneView, Frame) {
        let n = c.candles().len();
        let mut values: Vec<f64> = (0..n).map(|i| 200_000.0 + (i % 4) as f64 * 100_000.0).collect();
        values[n - 40] = 11_000_000.0;
        values[n - 39] = 6_000_000.0;
        let (spike, next) = ((n - 40) as f64, (n - 39) as f64);
        values.extend([spike, 11_000_000.0, next, 6_000_000.0, (n - 30) as f64, 0.0]);
        let meta = format!(
            "pane\t1\nplot\thistogram\t-\t15\t0\t0\t0\tVolume\nlabel\t522133279\t0\t0\t0\t0\tHVE\u{1f}1.1 Cr\nlabel\t522133279\t0\t0\t0\t0\tHVY\u{1f}60.15 L\nlabel\t0\t0\t1\t0\t1\t■\n{extra}");
        c.set_formula("fx-tradoor.ppv", "Pocket Pivot Volume", &meta, &values, false);
        let frame = c.render(1_800_000_000_000).clone();
        (*c.panes.iter().find(|p| matches!(p.group, Group::Formula(_))).expect("its pane"), frame)
    }

    #[test]
    fn clipped_spikes_leave_the_other_bars_tall_and_stop_at_the_edge_unmarked() {
        let mut c = chart();
        let (whole, _) = spiked(&mut c, "");
        let (pane, frame) = spiked(&mut c, "clip\n");
        let tall = |p: &PaneView, v: f64| (p.scale.y(0.0) - p.scale.y(v)) / p.plot.h as f64;
        // Shown whole, a usual bar of 3.5 lakh is a sliver; cut, it stands a quarter of the pane or more.
        assert!(tall(&whole, 350_000.0) < 0.05, "{}", tall(&whole, 350_000.0));
        assert!(tall(&pane, 350_000.0) >= 0.25, "{}: {:?}", tall(&pane, 350_000.0), pane.scale.range);
        assert!(pane.scale.range.1 < 1_000_000.0 && pane.scale.range.1 >= 500_000.0, "{:?}", pane.scale.range);
        // The labels do not widen it: the scale is what the bars ask for alone, strips besides for the
        // labels over the cut bars and the square under 0.
        assert!(pane.scale.range.1 <= 500_000.0 * SPIKE_ROOM + 1.0 && pane.scale.range.0 >= -1.0, "{:?}", pane.scale.range);
        assert!(pane.scale.margins.1 > 0.08 && (pane.scale.y(0.0) as f32) + 18.0 <= pane.plot.bottom(), "a strip for the square under 0");
        let two = 2.0 * c.theme.font_px * 0.8 * 1.3 + 6.0;
        assert!(pane.scale.y(pane.scale.range.1) as f32 >= pane.plot.y + two, "a strip for two lines over the cut bars");
        // The cut bar stops at the scale's top, with no break across it.
        let top = pane.scale.y(pane.scale.range.1) as f32;
        let bg = c.theme.background;
        let breaks: Vec<f32> = frame.colors.chunks(4).zip(frame.positions.chunks(2)).filter(|(k, _)| *k == [bg.r, bg.g, bg.b, bg.a]).map(|(_, p)| p[1]).filter(|y| *y > pane.plot.y && *y < pane.plot.bottom()).collect();
        assert!(!breaks.iter().any(|y| *y > top && *y < top + 12.0), "no break under the cut top {top}: {breaks:?}");
        // Labels inside the pane, the square in its strip; HVE and HVY on neighbouring bars kept apart.
        let at = |t: &str| frame.texts.iter().find(|x| x.text == t).unwrap_or_else(|| panic!("no {t}")).y;
        for t in ["HVE", "1.1 Cr", "HVY", "60.15 L", "■"] {
            assert!(at(t) > pane.plot.y && at(t) < pane.plot.bottom(), "{t} at {} in {:?}", at(t), pane.plot);
        }
        assert!(at("■") > pane.scale.y(0.0) as f32, "the square under the bars");
        // HVE and HVY over neighbouring cut bars: side by side in the strip, HVY to the right, its bar's side.
        let text = |t: &str| frame.texts.iter().find(|x| x.text == t).unwrap();
        let (e, y) = (text("1.1 Cr"), text("60.15 L"));
        assert!((e.y - y.y).abs() < 0.5 && y.x - e.x >= 7.0 * c.char_width * 0.8, "HVE at {}, {} and HVY at {}, {} overprint", e.x, e.y, y.x, y.y);
        assert!(at("HVE") < pane.scale.y(pane.scale.range.1) as f32, "over the bars, in the strip");
    }

    #[test]
    fn clipped_spikes_in_the_volume_band_leave_its_bars_tall_and_its_labels_inside() {
        let mut c = chart();
        let (band, frame) = spiked(&mut c, "band\nclip\n");
        assert!(band.over, "along the price pane's foot");
        let tall = (band.scale.y(0.0) - band.scale.y(350_000.0)) / band.plot.h as f64;
        assert!(tall >= 0.25, "{tall}: {:?}", band.scale.range);
        for t in ["HVE", "HVY", "■"] {
            let y = frame.texts.iter().find(|x| x.text == t).unwrap_or_else(|| panic!("no {t}")).y;
            assert!(y > band.plot.y && y < band.plot.bottom(), "{t} at {y} in {:?}", band.plot);
        }
    }

    /// Pocket Pivot Volume as it sends itself now: its bars (2 to 5 lakh, a spike of 30 ×) cut at what most
    /// reach, and its marks under the candles on the price chart: a Bull Snort ■ and an HVE ◆ on one bar,
    /// a Q ▼ on the next. Each in a colour no candle has, so its vertices can be found.
    const SNORT: u32 = 0xa1b2_c3ff;
    const HVE: u32 = 0xc3a1_b2ff;
    const LOW_Q: u32 = 0xb2c3_a1ff;
    fn marked(c: &mut Chart, extra: &str) -> (PaneView, Frame, usize) {
        let n = c.candles().len();
        let mut values: Vec<f64> = (0..n).map(|i| 200_000.0 + (i % 4) as f64 * 100_000.0).collect();
        values[n - 40] = 11_000_000.0;
        let at = n - 30;
        values.extend([at as f64, 0.0, at as f64, 0.0, (at + 1) as f64, 0.0]);
        let meta = format!(
            "pane\t1\nplot\thistogram\t-\t15\t0\t0\t0\tVolume\nclip\n{extra}label\t{SNORT}\t0\t5\t0\t1\t■\u{1f}Bull Snort · 4× avg\nlabel\t{HVE}\t0\t5\t0\t1\t◆\u{1f}HVE: highest volume ever · 1.1 Cr\nlabel\t{LOW_Q}\t0\t5\t0\t1\t▼\u{1f}Q: lowest volume in a quarter · 400\n"
        );
        c.set_formula("fx-tradoor.ppv", "Pocket Pivot Volume", &meta, &values, false);
        let frame = c.render(1_800_000_000_000).clone();
        let pane = *c.panes.iter().find(|p| p.group != Group::Price).expect("its pane");
        (pane, frame, at)
    }

    /// The box round the vertices painted in `color`: left, top, right, bottom.
    fn bounds(frame: &Frame, color: u32) -> Option<(f32, f32, f32, f32)> {
        let k = Color::rgba(color);
        let pts: Vec<(f32, f32)> = frame.colors.chunks(4).zip(frame.positions.chunks(2)).filter(|(c, _)| *c == [k.r, k.g, k.b, k.a]).map(|(_, p)| (p[0], p[1])).collect();
        (!pts.is_empty()).then(|| pts.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |(l, t, r, b), (x, y)| (l.min(*x), t.min(*y), r.max(*x), b.max(*y))))
    }

    #[test]
    fn a_clipped_volume_pane_stands_on_its_foot_and_its_marks_go_under_the_candles() {
        let mut c = chart();
        let (pane, frame, at) = marked(&mut c, "");
        // 0 on the pane's foot: no strip, no margin under the bars, the cut at the top alone.
        assert!(!pane.over);
        assert!((pane.scale.y(0.0) as f32 - pane.plot.bottom()).abs() < 0.5, "0 at {} and the foot at {}", pane.scale.y(0.0), pane.plot.bottom());
        assert_eq!(pane.scale.margins.1, 0.0);
        let tall = (pane.scale.y(0.0) - pane.scale.y(350_000.0)) / pane.plot.h as f64;
        assert!(tall >= 0.4, "a usual bar {tall} of the pane");
        // Nothing of the script's drawn in its pane besides the bars: no mark, no words.
        for k in [SNORT, HVE, LOW_Q] {
            let (_, top, _, bottom) = bounds(&frame, k).expect("drawn");
            let price = c.panes[0].plot;
            assert!(top >= price.y && bottom <= price.bottom(), "{k:x} in the price pane: {top}..{bottom} of {price:?}");
        }
        assert!(!frame.texts.iter().any(|t| t.text.contains("HVE") || t.text.contains("Snort")), "no words until pointed at");
        // Under the candles: below the low of its bar and of each bar its width spans.
        let price = c.panes[0];
        let lowest = |i: usize, half: f32| {
            let x = c.time.x(i as f64) as f32;
            (i.saturating_sub(8)..i + 9).filter(|j| ((c.time.x(*j as f64) as f32) - x).abs() <= half + c.time.bar_spacing as f32 / 2.0).filter_map(|j| c.bar(j)).map(|b| price.scale.y(b.low) as f32).fold(f32::MIN, f32::max)
        };
        let boxes: Vec<(f32, f32, f32, f32)> = [SNORT, HVE, LOW_Q].iter().map(|k| bounds(&frame, *k).unwrap()).collect();
        for (k, b) in boxes.iter().enumerate() {
            let i = if k < 2 { at } else { at + 1 };
            assert!(b.1 > lowest(i, (b.2 - b.0) / 2.0), "mark {k} at {b:?} over a candle (low {})", lowest(i, (b.2 - b.0) / 2.0));
        }
        // The two of one bar stacked downward, the snort first; none covering another.
        assert!(boxes[1].1 >= boxes[0].3, "HVE under the snort: {:?} {:?}", boxes[0], boxes[1]);
        for a in 0..3 {
            for b in a + 1..3 {
                let (p, q) = (boxes[a], boxes[b]);
                assert!(p.2 <= q.0 || q.2 <= p.0 || p.3 <= q.1 || q.3 <= p.1, "{a} and {b} overlap: {p:?} {q:?}");
            }
        }
        // The pointer on the HVE mark: its words beside it, inside the price pane.
        let hve = boxes[1];
        c.pointer_move((hve.0 + hve.2) / 2.0, (hve.1 + hve.3) / 2.0);
        let frame = c.render(1_800_000_000_000).clone();
        let said = frame.texts.iter().find(|t| t.text == "HVE: highest volume ever · 1.1 Cr").expect("its words");
        // Beside it: to its left, clear of what the page lays over the right side, or to its right near the left edge.
        assert!((said.x > hve.2 || said.x < hve.0) && said.y > price.plot.y && said.y < price.plot.bottom(), "at {}, {}", said.x, said.y);
        assert!(!frame.texts.iter().any(|t| t.text.contains("Snort")), "the one pointed at alone");
    }

    #[test]
    fn a_script_s_bars_from_0_stand_on_its_foot_shown_whole_too_but_not_with_a_label_under_them() {
        let mut c = chart();
        let n = c.candles().len();
        let bars: Vec<f64> = (0..n).map(|i| 100.0 + (i % 5) as f64).collect();
        c.set_formula("fx-a", "A", "pane\t1\nplot\thistogram\t-\t15\t0\t0\t0\tV\n", &bars, false);
        c.render(1_800_000_000_000);
        let pane = *c.panes.iter().find(|p| p.group != Group::Price).unwrap();
        assert!((pane.scale.y(0.0) as f32 - pane.plot.bottom()).abs() < 0.5, "on the foot");
        // A label under a point keeps its room under 0; a line about 0, its margin.
        let mut with: Vec<f64> = bars.clone();
        with.extend([(n - 5) as f64, 0.0]);
        c.set_formula("fx-a", "A", "pane\t1\nplot\thistogram\t-\t15\t0\t0\t0\tV\nlabel\t0\t0\t1\t0\t1\t■\n", &with, false);
        c.render(1_800_000_000_000);
        let pane = *c.panes.iter().find(|p| p.group != Group::Price).unwrap();
        assert!(pane.scale.y(0.0) as f32 + 10.0 < pane.plot.bottom(), "room for the label under 0");
        let line: Vec<f64> = (0..n).map(|i| 100.0 + (i % 5) as f64).collect();
        c.set_formula("fx-a", "A", "pane\t1\nplot\tline\t-\t15\t0\t0\t0\tL\n", &line, false);
        c.render(1_800_000_000_000);
        let pane = *c.panes.iter().find(|p| p.group != Group::Price).unwrap();
        assert!(pane.scale.margins.1 > 0.0, "a line keeps its margin");
    }

    #[test]
    fn a_volume_band_s_marks_go_under_the_candles_too() {
        let mut c = chart();
        let (band, frame, _) = marked(&mut c, "band\n");
        assert!(band.over, "along the price pane's foot");
        assert!((band.scale.y(0.0) as f32 - band.plot.bottom()).abs() < 0.5);
        let price = c.panes[0].plot;
        for k in [SNORT, HVE, LOW_Q] {
            let (_, top, _, bottom) = bounds(&frame, k).expect("drawn");
            assert!(top >= price.y && bottom <= price.bottom(), "{k:x}: {top}..{bottom}");
        }
        // Hidden, it takes its marks with it.
        c.set_hidden("fx-tradoor.ppv");
        let frame = c.render(1_800_000_000_000).clone();
        assert!(bounds(&frame, SNORT).is_none());
    }

    #[test]
    fn labels_above_neighbouring_points_keep_off_each_other() {
        let plot = Rect { x: 0.0, y: 0.0, w: 400.0, h: 200.0 };
        // Room above: moved up past it.
        assert_eq!(keep_off(&[(100.0, 100.0, 40.0, 30.0)], (120.0, 100.0, 40.0, 30.0), true, false, plot), (120.0, 68.0));
        // At the pane's top: moved down past it instead.
        assert_eq!(keep_off(&[(100.0, 1.0, 40.0, 30.0)], (120.0, 1.0, 40.0, 30.0), true, false, plot), (120.0, 33.0));
        // Under a point: down past it.
        assert_eq!(keep_off(&[(100.0, 50.0, 40.0, 30.0)], (120.0, 50.0, 40.0, 30.0), false, false, plot), (120.0, 82.0));
        // Apart already: where it is.
        assert_eq!(keep_off(&[(100.0, 50.0, 40.0, 30.0)], (200.0, 50.0, 40.0, 30.0), true, false, plot), (200.0, 50.0));
        // Two in the way: past both.
        assert_eq!(keep_off(&[(100.0, 100.0, 40.0, 30.0), (100.0, 68.0, 40.0, 30.0)], (110.0, 100.0, 40.0, 30.0), true, false, plot), (110.0, 36.0));
        // Held in a strip: beside it, on its own point's side; at the pane's edge, the other way round it.
        assert_eq!(keep_off(&[(100.0, 1.0, 40.0, 30.0)], (120.0, 1.0, 40.0, 30.0), true, true, plot), (142.0, 1.0));
        assert_eq!(keep_off(&[(100.0, 1.0, 40.0, 30.0)], (90.0, 1.0, 40.0, 30.0), true, true, plot), (58.0, 1.0));
        assert_eq!(keep_off(&[(2.0, 1.0, 40.0, 30.0)], (0.0, 1.0, 40.0, 30.0), true, true, plot), (0.0, 33.0));
    }

    #[test]
    fn a_table_at_the_top_right_starts_under_the_pane_buttons() {
        let mut c = chart();
        let n = c.candles().len();
        let values: Vec<f64> = (0..n).map(|i| i as f64).collect();
        let table = |pane: &str, place: &str| format!("{pane}plot\tline\t-\t15\t0\t0\t0\tA\ntable\t{place}\ncell\t0\t0\t0\t0\tBullish Momentum Accelerating\n");
        // On the price pane alone there are no pane buttons: the table keeps its corner.
        c.set_formula("fx-dpz", "DPZ", &table("", "0\t2"), &values, false);
        c.render(1_800_000_000_000);
        let top = |c: &Chart, id: &str| {
            let s = c.formulas.iter().find(|s| s.id == id).expect("kept");
            let pane = c.panes.iter().find(|p| p.group == c.pane_group(s)).copied().expect("its pane");
            (c.table_box(&pane, s.art.as_ref().expect("art")).expect("a table").top - pane.plot.y, pane)
        };
        assert_eq!(top(&c, "fx-dpz").0, 8.0);
        let alone = c.legend().table.expect("the price pane's table");
        // A pane of its own under the candles: both panes have buttons, and each table clears them.
        c.set_formula("fx-trend", "Trend Strength", &table("pane\t1\n", "0\t2"), &values, false);
        c.render(1_800_000_000_000);
        let (lower, pane) = top(&c, "fx-trend");
        assert!(pane.plot.y > 100.0, "its own pane, under the price pane");
        assert_eq!(lower, PANE_TOOLS_ROW);
        assert_eq!(top(&c, "fx-dpz").0, PANE_TOOLS_ROW);
        // The page's info box goes under the price pane's table.
        assert!((c.legend().table.expect("still there") - alone - (PANE_TOOLS_ROW - 8.0)).abs() < 0.01);
        // At the top left, or the bottom right, nothing moves.
        c.set_formula("fx-trend", "Trend Strength", &table("pane\t1\n", "0\t0"), &values, false);
        c.render(1_800_000_000_000);
        assert_eq!(top(&c, "fx-trend").0, 8.0);
        c.set_formula("fx-trend", "Trend Strength", &table("pane\t1\n", "2\t2"), &values, false);
        c.render(1_800_000_000_000);
        let (bottom, pane) = top(&c, "fx-trend");
        assert!(bottom > pane.plot.h / 2.0, "at the bottom");
    }

    #[test]
    fn a_ribbon_stands_along_the_top_over_the_bars_and_a_height_can_count_from_the_top_or_the_foot() {
        use tradoor_core::studies::FORMULA_PANES;
        let mut c = chart();
        let n = c.candles().len();
        let (green, grey) = (0x0899_81ff_u32, 0x8888_88ff_u32);
        let draw = |c: &mut Chart, from: f64, ribbon: bool| {
            let mut values = vec![from, n as f64 + 5.0, n as f64 - 3.0, FROM_TOP + 30.0, n as f64 - 3.0, -FROM_TOP - 10.0];
            let mut meta = String::new();
            if ribbon {
                meta.push_str(&format!("ribbon\t{green}\t0\tTREND 1 with a great many words that never fit\x1fT1\n"));
            } else {
                values.drain(..2);
            }
            meta.push_str(&format!("line\t{grey}\t20\t0\t0\n"));
            c.set_formula("ws", "Trends", &meta, &values, false);
            c.render(1_800_000_000_000);
            let text = c.render(1_800_000_000_000).texts.iter().filter(|t| t.text.starts_with('T') && t.y < RIBBON_PX).map(|t| t.text.clone()).collect::<Vec<_>>();
            (c.panes[0], text)
        };
        let (plain, none) = draw(&mut c, 0.0, false);
        assert!(none.is_empty());
        let top_of = |c: &Chart, pane: &PaneView| (c.candles().iter().map(|b| b.high).fold(0.0, f64::max), pane.scale).1.y(c.candles().iter().map(|b| b.high).fold(0.0, f64::max));
        let (pane, words) = draw(&mut c, n as f64 - 6.0, true);
        assert_eq!(words, ["T1"], "the longest that fits");
        assert!(top_of(&c, &pane) >= f64::from(pane.plot.y + RIBBON_PX), "the bars keep under it");
        assert!(top_of(&c, &pane) >= top_of(&c, &plain) - 1e-6);
        // The heights are no prices: the scale is as without them.
        assert!(pane.scale.price(0.0).is_finite() && pane.scale.price(0.0) < 1e9);
        // As many as the panes named for them, each in its own.
        for k in 0..FORMULA_PANES.len() + 2 {
            c.set_formula(&format!("s{k}"), "One", "pane\t1\n", &[], false);
        }
        let groups: std::collections::BTreeSet<_> = c.formulas.iter().map(|s| format!("{:?}", s.group)).collect();
        assert_eq!((c.formulas.len(), groups.len()), (FORMULA_PANES.len(), FORMULA_PANES.len()));
    }

    #[test]
    fn a_script_set_anew_beside_others_keeps_to_a_pane_no_other_has() {
        let mut c = chart();
        let own = |c: &mut Chart, id: &str| c.set_formula(id, id, "pane\t1\n", &[], false);
        for id in ["rsi:14", "ws-a", "ws-b"] {
            own(&mut c, id);
        }
        // Its settings changed: a new id in place of the old, as the page has it.
        for id in ["rsi:21", "rsi:9"] {
            c.keep_formulas(&format!("{id},ws-a,ws-b"));
            own(&mut c, id);
            let groups: std::collections::BTreeSet<_> = c.formulas.iter().map(|s| format!("{:?}", s.group)).collect();
            assert_eq!((c.formulas.len(), groups.len()), (3, 3), "{groups:?}");
        }
        let was = c.formulas.iter().find(|s| s.id == "ws-b").unwrap().group;
        c.keep_formulas("ws-b");
        own(&mut c, "ws-b");
        assert_eq!(c.formulas[0].group, was, "drawn again, it stays where it is");
    }

    #[test]
    fn a_fill_of_no_colour_shades_nothing() {
        let mut c = chart();
        let n = c.candles().len();
        let low = c.candles().iter().map(|b| b.low).fold(f64::MAX, f64::min);
        let values: Vec<f64> = std::iter::repeat_n(low, n).chain(std::iter::repeat_n(low * 1.05, n)).collect();
        let draw = |c: &mut Chart, colour: u32| {
            c.set_formula("fx-r", "Ribbon", &format!("pane\t0\nplot\tline\t0\t10\t0\t0\t0\tA\nplot\tline\t0\t10\t0\t0\t0\tB\nfill\t0\t1\t{colour}\t0\n"), &values, false);
            c.render(1_800_000_000_000).colors.len()
        };
        c.set_formula("fx-r", "Ribbon", "pane\t0\nplot\tline\t0\t10\t0\t0\t0\tA\nplot\tline\t0\t10\t0\t0\t0\tB\n", &values, false);
        let bare = c.render(1_800_000_000_000).colors.len();
        assert_eq!(draw(&mut c, 0), bare, "na: not the usual blue");
        assert!(draw(&mut c, 0x0899_8133) > bare);
    }

    #[test]
    fn a_note_is_written_where_it_fits_its_stretch_and_no_label_is_in_the_way() {
        let mut c = chart();
        let n = c.candles().len() as f64;
        let draw = |c: &mut Chart, width: f64, label: bool| {
            let mut meta = "pane\t1\nplot\tline\t4278190335\t0\t0\t0\t0\tA\nnote\t1\t4278190335\trest 10 wks, -8%\x1f10 wks\n".to_string();
            let mut values: Vec<f64> = (0..n as usize).map(|i| (i % 7) as f64).collect();
            values.extend([n - 3.0 - width, n - 3.0, 3.0]);
            if label {
                meta.push_str("label\t4278190335\t0\t0\t1\t0\tSETUP\n");
                values.extend([n - 3.0 - width / 2.0, 3.0]);
            }
            c.set_formula("ws", "Trends", &meta, &values, false);
            c.render(1_800_000_000_000).texts.iter().map(|t| t.text.clone()).filter(|t| t.contains("wks")).collect::<Vec<_>>()
        };
        c.time.bar_spacing = 6.0;
        assert_eq!(draw(&mut c, 40.0, false), ["rest 10 wks, -8%"]);
        assert_eq!(draw(&mut c, 9.0, false), ["10 wks"], "the longest that fits");
        assert!(draw(&mut c, 3.0, false).is_empty() && draw(&mut c, 40.0, true).is_empty());
    }

    #[test]
    fn a_formula_draws_as_a_study_in_a_pane_of_its_own() {
        let mut c = chart();
        let n = c.candles().len();
        let (blue, red) = (0x2962_ffff_u32, 0xff4d_5fff_u32);
        let mut values: Vec<f64> = (0..n).map(|i| i as f64).collect();
        values.extend(vec![f64::NAN; n]);
        let mut hits = vec![0.0; n];
        hits[n - 5] = 1.0;
        values.extend(hits);
        // A line, a label and a box, each its points; a background a colour a bar.
        values.extend([1.0, 100.0, 5.0, 110.0, 3.0, 105.0, 2.0, 90.0, 6.0, 95.0]);
        values.extend((0..n).map(|i| if i % 2 == 0 { f64::from(red) } else { 0.0 }));
        let meta = format!(
            "pane\t1\nplot\tline\t{blue}\t15\t0\t0\t0\tA\nplot\thistogram\t-\t15\t0\t0\t0\tB\nfill\t0\t1\t{blue}\nmark\t1\t{red}\tSell\nline\t{blue}\t20\t1\t2\nlabel\t{red}\t0\t0\t1\t0\tHH\x1f+2%\nbox\t{blue}\t{red}\t10\nbg\ntable\t2\t0\ncell\t1\t0\t{red}\t0\tAvg rise\n"
        );
        c.set_formula("fx-abc:14", "Mine 14", &meta, &values, false);
        let study = c.formulas.iter().find(|s| s.id == "fx-abc:14").expect("kept");
        assert_eq!((study.group, study.lines.len(), study.fills.len(), study.markers.len()), (Group::Formula(0), 2, 1, 1));
        assert_eq!(study.lines[0].rgba, Some(blue));
        assert_eq!(study.lines[1].rgba, None, "a histogram with no colour named takes the theme's, by sign");
        assert_eq!(study.lines[0].values[3], Some(3.0));
        assert!(study.markers[0].above && study.markers[0].text == "Sell" && study.markers[0].tone == Tone::Rgba(red));
        let art = study.art.as_ref().expect("its shapes");
        assert_eq!((art.lines.len(), art.labels.len(), art.boxes.len(), art.backgrounds.len(), art.cells.len()), (1, 1, 1, 1, 1));
        assert_eq!((art.lines[0].width, art.lines[0].style, art.lines[0].extend), (2.0, 1, 2));
        assert_eq!(art.labels[0].text, "HH\n+2%", "a label keeps its line breaks");
        assert_eq!((art.table, art.cells[0].text.as_str()), (Some((2, 0)), "Avg rise"));
        assert!(c.studies_meta().iter().any(|m| m.id == "fx-abc:14" && m.group == "fx0" && m.lines.len() == 2));
        let frame = c.render(1_800_000_000_000);
        assert!(frame.texts.iter().any(|t| t.text == "HH") && frame.texts.iter().any(|t| t.text == "+2%"), "the label's two lines");
        assert!(frame.texts.iter().any(|t| t.text == "Avg rise"), "the table");
        assert!(c.panes.iter().any(|p| p.group == Group::Formula(0)), "drawn below the chart");
        // Values for other bars than the chart's are let go; an error is said in the legend.
        c.set_formula("fx-abc:14", "Mine 14", &meta, &values[..10], false);
        assert_eq!(c.formulas[0].lines.len(), 2, "the last good lines stand");
        c.set_formula("fx-bad", "Bad", "error\t3\t5\tema(value, length)\n", &[], false);
        assert_eq!(c.formulas[1].stats, vec![("Error", "line 3: ema(value, length)".to_string())]);
        c.keep_formulas("fx-bad");
        assert!(c.formulas.iter().all(|s| s.id != "fx-abc:14"));
    }

    #[test]
    fn an_area_and_a_fill_take_their_colour_bar_by_bar_in_their_order() {
        let mut c = chart();
        let n = c.candles().len();
        let (blue, red, pale, dark) = (0x2962_ff80_u32, 0xff00_0080_u32, 0xbbd9_fbff_u32, 0x1848_ccff_u32);
        // An area above 0 and below it, in blue and red by its sign; a later, smaller one over it.
        let wave: Vec<f64> = (0..n).map(|i| if (i / 20) % 2 == 0 { 3.0 } else { -3.0 }).collect();
        let mut values = wave.clone();
        values.extend(wave.iter().map(|v| f64::from(if *v >= 0.0 { pale } else { red })));
        values.extend(wave.iter().map(|v| v / 3.0));
        values.extend(wave.iter().map(|_| f64::from(dark)));
        // Two lines, the space between them shaded blue on even bars' stretches, none on the odd.
        values.extend((0..n).map(|_| 10.0));
        values.extend((0..n).map(|_| 8.0));
        values.extend((0..n).map(|i| if i % 2 == 0 { f64::from(blue) } else { 0.0 }));
        let meta = "pane\t1\nplot\tline\t-\t0\t5\t0\t1\tFast\nplot\tline\t-\t0\t5\t0\t1\tSlow\nplot\tline\t-\t15\t0\t0\t0\tTop\nplot\tline\t-\t15\t0\t0\t0\tBottom\nfill\t2\t3\t0\t1\n";
        let meta = meta.replace("plot\tline\t-\t15\t0\t0\t0\tTop", &format!("plot\tline\t{blue}\t15\t0\t0\t0\tTop")).replace("plot\tline\t-\t15\t0\t0\t0\tBottom", &format!("plot\tline\t{blue}\t15\t0\t0\t0\tBottom"));
        c.set_formula("fx-area", "Area", &meta, &values, false);
        let study = c.formulas.iter().find(|s| s.id == "fx-area").expect("kept");
        assert!(study.lines[0].area && study.lines[1].area && !study.lines[2].area);
        assert_eq!(study.fills[0].bar_rgba.as_ref().map(|b| (b[0], b[1])), Some((blue, 0)));
        let frame = c.render(1_800_000_000_000);
        let (pale, dark, red) = (Color::rgba(pale), Color::rgba(dark), Color::rgba(red));
        assert!(painted(&frame, pale) > 0 && painted(&frame, dark) > 0 && painted(&frame, red) > 0, "each area's colours, in its own order");
        assert!(painted(&frame, Color::rgba(blue)) > 0, "the fill, bar by bar");
        // The later area is drawn after the earlier, over it.
        let first = |k: Color| frame.colors.chunks(4).position(|p| *p == [k.r, k.g, k.b, k.a]);
        assert!(first(pale) < first(dark), "the slower one over the faster");
    }

    #[test]
    fn a_line_in_upcolor_and_downcolor_is_drawn_in_the_theme_s() {
        let mut c = chart();
        let n = c.candles().len();
        let mut values: Vec<f64> = (0..n).map(|i| 1.0 + (i % 3) as f64).collect();
        values.extend((0..n).map(|i| if i % 2 == 0 { 1.0 } else { 2.0 }));
        c.set_formula("fx-ls", "Long/Short", "pane\t1\nplot\tline\t-\t15\t0\t0\t1\tLong/Short\n", &values, false);
        let (bull, bear) = (c.theme.bull, c.theme.bear);
        let frame = c.render(1_800_000_000_000);
        let has = |k: Color| frame.colors.chunks(4).any(|p| *p == [k.r, k.g, k.b, k.a]);
        assert!(has(bull) && has(bear), "both of the theme's colours, not nothing");
        // Its legend and axis tag in the colour of its last bar, not a palette colour.
        let last = if (n - 1) % 2 == 0 { bull } else { bear };
        let meta = c.studies_meta().into_iter().find(|m| m.id == "fx-ls").expect("listed");
        assert_eq!(meta.lines[0].2, last.with_alpha(255));
        // A histogram with no colour named, by the sign of its last value.
        let mut values: Vec<f64> = vec![1.0; n];
        values[n - 1] = -1.0;
        c.set_formula("fx-h", "H", "pane\t1\nplot\thistogram\t-\t15\t0\t0\t0\tH\n", &values, false);
        let meta = c.studies_meta().into_iter().find(|m| m.id == "fx-h").expect("listed");
        assert_eq!(meta.lines[0].2, bear.with_alpha(255));
    }

    #[test]
    fn a_script_names_the_theme_s_text_and_study_colours_and_an_upcolor_fill_turns_where_its_lines_cross() {
        let mut c = chart();
        let n = c.candles().len();
        // The stock ahead of its index, then behind it for the last 40 bars.
        let mut values: Vec<f64> = (0..n).map(|i| if i < n - 40 { 2.0 } else { 0.0 }).collect();
        values.extend(std::iter::repeat_n(1.0, n));
        c.set_formula("fx-rs", "RS", "pane\t1\nplot\tline\t4\t15\t0\t0\t0\tStock\nplot\tline\t3\t15\t0\t0\t0\tIndex\nfill\t0\t1\t1\n", &values, false);
        let meta = c.studies_meta().into_iter().find(|m| m.id == "fx-rs").expect("listed");
        assert_eq!((meta.lines[0].2, meta.lines[1].2), (c.theme.study_palette[0], c.theme.text), "theme1 and themetext, as the theme has them");
        c.theme.study_palette[0] = Color::hex(0x1c3fd1);
        c.theme.text = Color::hex(0x3c4150);
        let meta = c.studies_meta().into_iter().find(|m| m.id == "fx-rs").expect("listed");
        assert_eq!((meta.lines[0].2, meta.lines[1].2), (Color::hex(0x1c3fd1), Color::hex(0x3c4150)), "another theme's, the script unchanged");
        let (up, down) = (c.theme.study_up.shade(), c.theme.study_down.shade());
        let frame = c.render(1_800_000_000_000);
        let has = |k: Color| frame.colors.chunks(4).any(|p| *p == [k.r, k.g, k.b, k.a]);
        assert!(has(up), "the lead in the theme's up");
        assert!(has(down), "the lag in its down, where the lines cross");
        assert!(has(Color::hex(0x1c3fd1)) && has(Color::hex(0x3c4150)), "the lines in the theme's colours");
        // A line named na is drawn in nothing, its figures in the theme's text.
        let n = c.candles().len();
        c.set_formula("fx-na", "Na", "pane\t1\nplot\tline\t0\t15\t0\t0\t0\tLead\n", &vec![1.0; n], false);
        assert_eq!(c.line_color("fx-na", &c.formulas[1].lines[0], 0, 0).a, 0);
        let meta = c.studies_meta().into_iter().find(|m| m.id == "fx-na").expect("listed");
        assert_eq!(meta.lines[0].2, c.theme.text);
    }

    #[test]
    fn a_script_colours_its_candles_and_moves_a_line_by_its_offset() {
        let mut c = chart();
        let n = c.candles().len();
        let mut values: Vec<f64> = (0..n).map(|i| i as f64).collect();
        values.extend((0..n).map(|_| f64::from(0xffeb_3bff_u32)));
        let meta = "plot\tline\t4278190335\t15\t0\t26\t0\tLead\nbars\n";
        c.set_formula("fx-lead", "Lead", meta, &values, false);
        let study = &c.formulas[0];
        assert_eq!(study.lines[0].values.len(), n + 26, "on into the space ahead of the newest bar");
        assert_eq!((study.lines[0].values[25], study.lines[0].values[26]), (None, Some(0.0)));
        assert_eq!(c.bar_rgba(3), Some(Color::rgba(0xffeb_3bff)));
    }

    #[test]
    fn the_crosshair_price_stands_over_the_badges_it_covers() {
        let mut c = chart();
        let now = 1_800_000_000_000;
        let frame = c.render(now);
        let countdown = frame.texts.iter().find(|t| t.text.contains(':') && t.x > 900.0).expect("a countdown badge on the axis").clone();
        let badge_h = c.theme.font_px + 6.0;
        let clip = |c: &mut Chart, y: f32| {
            c.pointer_move(500.0, y);
            c.render(now).texts.iter().find(|t| t.text == countdown.text).and_then(|t| t.clip).expect("drawn, clipped to the axis")
        };
        assert_eq!(clip(&mut c, countdown.y - 4.0).h, 0.0, "its middle covered, the badge shows no text");
        let cut = clip(&mut c, countdown.y - 12.0);
        assert!((cut.y - (countdown.y - 12.0 + badge_h / 2.0)).abs() < 0.01, "an edge covered, its text stops where the crosshair's label ends");
        // Off the badges, they are whole.
        c.pointer_move(500.0, 100.0);
        let frame = c.render(now);
        let text = frame.texts.iter().find(|t| t.text == countdown.text).unwrap();
        assert!(text.clip.unwrap().contains(text.x, text.y + 6.0) && text.clip.unwrap().contains(text.x, text.y - 6.0));
    }

    #[test]
    fn another_charts_crosshair_stands_on_the_bar_holding_its_time() {
        let mut c = chart();
        let bar = c.candles()[480].open_time;
        let label = ticks::crosshair_label(bar, Some(HOUR), false);
        let shows = |c: &mut Chart, text: &str| c.render(1_800_000_000_000).texts.iter().any(|t| t.text == text);
        // Half an hour in: a minute chart's crosshair lands in this hour.
        c.set_linked_crosshair(Some(bar + HOUR / 2));
        assert!(shows(&mut c, &label), "its time label, at the bar holding it");
        c.pointer_move(100.0, 200.0);
        let own = ticks::crosshair_label(c.crosshair_time().unwrap(), Some(HOUR), false);
        assert!(shows(&mut c, &own) && !shows(&mut c, &label), "the chart's own crosshair takes its place");
        c.pointer_leave();
        assert!(shows(&mut c, &label), "and gives it back on leaving");
        c.set_linked_crosshair(None);
        assert!(!shows(&mut c, &label), "gone once the other chart's is");
    }

    #[test]
    fn another_charts_edge_time_scrolls_this_one_to_it_at_its_own_zoom() {
        let mut c = chart();
        let spacing = c.time.bar_spacing;
        let to = c.candles()[400].open_time;
        c.set_edge_time(to);
        c.render(1_800_000_000_000);
        let edge = c.edge_time().unwrap();
        assert!((edge - to).abs() <= HOUR, "the right edge at {edge}, asked {to}");
        assert_eq!(c.time.bar_spacing, spacing, "the zoom is its own");
        // Further back than the bars go, it stops a few bars in, as a drag does.
        c.set_edge_time(c.candles()[0].open_time - 1_000 * HOUR);
        assert!(c.time.visible().1 > 0.0, "some bars still on screen");
    }

    #[test]
    fn dragging_up_or_down_moves_price_and_turns_autoscale_off() {
        let mut c = chart();
        let grabbed = c.panes[0].scale.price(200.0);
        c.pointer_down(500.0, 200.0, 0);
        c.pointer_move(505.0, 204.0);
        c.pointer_move(510.0, 210.0);
        assert!(c.auto_scale(), "a sideways pan keeps autoscale");
        c.pointer_move(510.0, 260.0);
        c.pointer_up(510.0, 260.0);
        assert!(!c.auto_scale());
        assert!((c.panes[0].scale.price(260.0) - grabbed).abs() < 1e-6, "the grabbed price stays under the pointer");
        assert!(c.take_events().contains(&Event::AutoScaleChanged(false)));
        let range = c.panes[0].scale.range;
        c.render(1_800_000_000_000);
        assert_eq!(c.panes[0].scale.range, range, "a range set by hand survives a frame");

        c.set_auto_scale();
        assert!(c.auto_scale());
        assert_eq!(c.take_events(), vec![Event::AutoScaleChanged(true)]);

        c.pointer_down(500.0, 200.0, 0);
        c.pointer_move(500.0, 300.0);
        c.pointer_up(500.0, 300.0);
        assert!(!c.auto_scale());
        c.set_candles(Vec::new());
        c.render(1_800_000_000_000);
        c.set_candles(candles(300));
        c.render(1_800_000_000_000);
        assert!(c.auto_scale(), "new bars start autoscaled");
    }

    #[test]
    fn dragging_the_plot_pans() {
        let mut c = chart();
        let offset = c.time.right_offset;
        c.pointer_down(500.0, 200.0, 0);
        c.pointer_move(520.0, 200.0);
        c.pointer_move(600.0, 200.0);
        c.pointer_up(600.0, 200.0);
        assert!(c.time.right_offset < offset, "dragging right reveals older bars");
        assert!(c.take_events().iter().all(|e| !matches!(e, Event::SelectionChanged(_))), "a pan is not a click");
    }

    #[test]
    fn two_clicks_place_a_trendline_at_the_prices_clicked() {
        let mut c = chart();
        c.set_tool(Some(DrawingKind::Trendline));
        click(&mut c, 300.0, 200.0);
        c.pointer_move(500.0, 150.0);
        click(&mut c, 500.0, 150.0);
        let events = c.take_events();
        let Event::DrawingCreated { kind, points, .. } = &events[0] else { panic!("{events:?}") };
        assert_eq!((*kind, points.len()), (DrawingKind::Trendline, 2));
        assert!((c.panes[0].scale.y(points[1].price) - 150.0).abs() < 1e-6);
        assert_eq!(events[1], Event::ToolFinished);
        assert_eq!(c.tool(), None);
    }

    #[test]
    fn a_ribbon_cross_on_the_forming_bar_is_drawn_not_a_crash() {
        let mut c = Chart::new(ChartTimeframe::H1);
        c.resize(1000.0, 600.0, 1.0);
        // Falling for a long while: the fast line under the slow one.
        let bars: Vec<Candle> = (0..300).map(|i| {
            let p = 1000.0 - i as f64;
            Candle { open_time: 1_700_000_000_000 - 1_700_000_000_000 % HOUR + i as i64 * HOUR, open: p + 0.5, high: p + 1.0, low: p - 1.0, close: p, volume: 1.0, quote_volume: None, taker_buy: None }
        }).collect();
        let forming = bars[299].open_time + HOUR;
        c.set_candles(bars);
        c.render(1_800_000_000_000);
        // Then the forming bar leaps: the fast line crosses up on it, past the closed candles.
        c.set_live(Some(LiveBar { open_time: forming, open: 701.0, high: 2000.0, low: 700.0, close: 2000.0, volume: 1.0, closed: false }));
        c.settle_live(i64::MAX);
        assert!(c.engine.crosses.iter().any(|x| x.index == 300), "the cross is on the forming bar: {:?}", c.engine.crosses.iter().map(|x| x.index).collect::<Vec<_>>());
        c.render(1_800_000_000_000);
    }

    #[test]
    fn drawing_text_sits_where_its_alignment_puts_it_and_older_drawings_keep_theirs() {
        let mut c = chart();
        let scale = c.panes[0].scale;
        let price = |y: f32| scale.price(f64::from(y));
        let (a, b) = (Anchor { time: c.times[400], price: price(200.0) }, Anchor { time: c.times[450], price: price(150.0) });
        let (xa, xb) = (c.time.x(400.0) as f32, c.time.x(450.0) as f32);
        let found = |c: &mut Chart, text: &str| c.render(1_800_000_000_000).texts.iter().find(|t| t.text == text).cloned().expect(text);
        // A trendline saved before there was an alignment: level, over its middle, as always.
        let mut old = DrawingShape::new(Some(1), DrawingKind::Trendline, vec![a, b]);
        old.label = Some("old".into());
        c.set_drawings(vec![old.clone()]);
        let t = found(&mut c, "old");
        assert_eq!((t.dir, t.align, t.baseline, t.face), ((1.0, 0.0), Align::Center, Baseline::Bottom, 0));
        assert!((t.x - (xa + xb) / 2.0).abs() < 0.5 && (t.y - 171.0).abs() < 0.5, "{t:?}");
        // Aligned: turned along it, bold and italic.
        old.style = DrawingStyle::from_pairs([("textV", "middle"), ("textH", "right"), ("bold", "1"), ("italic", "1")]);
        c.set_drawings(vec![old]);
        let t = found(&mut c, "old");
        assert!(t.dir.0 > 0.0 && t.dir.1 < 0.0, "up the line: {:?}", t.dir);
        assert_eq!((t.align, t.baseline, t.face), (Align::Right, Baseline::Middle, BOLD | ITALIC));
        assert!(t.x < xb && t.x > xb - 8.0, "in from its right end: {t:?}");
        assert_eq!(t.background, Some(Theme::default().background), "in a gap cut from the line");

        // A horizontal ray: "Previous ATH" over it at the right edge.
        let mut ray = DrawingShape::new(Some(2), DrawingKind::Ray, vec![a]);
        ray.label = Some("Previous ATH".into());
        c.set_drawings(vec![ray.clone()]);
        let t = found(&mut c, "Previous ATH");
        assert_eq!((t.x, t.y, t.align), (xa + 6.0, 197.0, Align::Left), "an older ray's text, where it always was");
        ray.style = DrawingStyle::from_pairs([("textV", "top"), ("textH", "right"), ("bold", "1")]);
        c.set_drawings(vec![ray]);
        let plot = c.panes[0].plot;
        let t = found(&mut c, "Previous ATH");
        assert_eq!((t.x, t.y, t.align, t.baseline, t.face), (plot.right() - 6.0, 197.0, Align::Right, Baseline::Bottom, BOLD));

        // A vertical line: upright text by it.
        let mut v = DrawingShape::new(Some(3), DrawingKind::Vertical, vec![a]);
        v.label = Some("Budget".into());
        v.style = DrawingStyle::from_pairs([("textV", "top")]);
        c.set_drawings(vec![v]);
        let t = found(&mut c, "Budget");
        assert_eq!((t.dir, t.x, t.y, t.align), ((0.0, -1.0), xa + 3.0, plot.y + 6.0, Align::Right), "near the top, on its right");

        // A rectangle half off the top: its text stays in sight.
        let mut r = DrawingShape::new(Some(4), DrawingKind::Rect, vec![Anchor { time: a.time, price: price(-200.0) }, b]);
        r.label = Some("zone".into());
        c.set_drawings(vec![r]);
        let t = found(&mut c, "zone");
        assert_eq!((t.x, t.y, t.align, t.baseline), (xa + 4.0, plot.y + 3.0, Align::Left, Baseline::Top));
    }

    #[test]
    fn a_trading_line_is_named_and_priced_at_its_right_end() {
        let mut c = chart();
        let price = c.panes[0].scale.price(180.0);
        let mut line = DrawingShape::new(Some(-2_000_000), DrawingKind::Horizontal, vec![Anchor { time: c.times[10], price }]);
        line.label = Some("Long 0.01 · +$2.10 (+0.30%) ≈ −".into());
        line.style = DrawingStyle::from_pairs([("labelRight", "1"), ("priceLabels", "1"), ("dash", "dashed"), ("live", "entry"), ("textBg", "#000000")]);
        c.set_drawings(vec![line]);
        let frame = c.render(1_800_000_000_000).clone();
        let t = frame.texts.iter().find(|t| t.text.starts_with("Long 0.01")).expect("the line's label");
        assert!(t.align == Align::Right && t.text.ends_with(&format_price(price, Some(c.precision()))), "named and priced as one, at the right: {:?}", t.text);
    }

    #[test]
    fn a_level_from_the_last_bar_keeps_off_the_candles_and_is_dragged_unpicked_only_if_it_says_so() {
        let mut c = chart();
        let price = c.panes[0].scale.price(180.0);
        let of = |c: &Chart, grab: bool| {
            let mut line = DrawingShape::new(Some(-6_000_000), DrawingKind::Horizontal, vec![Anchor { time: c.times[10], price }]);
            line.style = DrawingStyle::from_pairs([("fromLast", "1"), ("color", "#010203"), ("grab", if grab { "1" } else { "0" })]);
            line
        };
        c.set_drawings(vec![of(&c, false)]);
        c.render(1_800_000_000_000);
        let (last, right) = (c.time.x((c.total_bars() - 1) as f64) as f32, c.panes[0].plot.right());
        let from = last.min(right - FROM_LAST_PX);
        assert_eq!(c.place(&c.drawings[0], false).unwrap().points[0], (from, 180.0));
        assert!(c.drawing_at(from - 60.0, 180.0).is_none() && c.drawing_at(from + 30.0, 180.0).is_some(), "only where it is drawn");
        // One whose move is a trade is picked first.
        assert_eq!(c.grab_at(from + 30.0, 180.0), None);
        c.set_drawings(vec![of(&c, true)]);
        c.take_events();
        c.pointer_down(from + 30.0, 180.0, 0);
        c.pointer_move(from + 30.0, 195.0);
        c.pointer_move(from + 30.0, 210.0);
        c.pointer_up(from + 30.0, 210.0);
        let want = c.panes[0].scale.price(210.0);
        assert!(c.take_events().iter().any(|e| matches!(e, Event::DrawingChanged { id: -6_000_000, points, .. } if (points[0].price - want).abs() < 1e-6)), "dragged at once, to where it was let go");
        // Taken by its very start too, where its handle is.
        c.set_selected(None);
        c.set_drawings(vec![of(&c, true)]);
        assert!(c.grab_at(from + 1.0, 180.0).is_some());
        // The last bar off to the right: no line over older ones.
        c.time.pan(5_000.0);
        assert!(c.place(&c.drawings[0], false).is_none());
    }

    #[test]
    fn a_boxs_handles_show_the_way_they_go() {
        let mut c = chart();
        let at = |c: &Chart, bar: usize, y: f32| Anchor { time: c.times[bar], price: c.panes[0].scale.price(f64::from(y)) };
        // Drawn up from its lower left corner.
        let (a, b) = (at(&c, 470, 320.0), at(&c, 490, 200.0));
        c.set_drawings(vec![DrawingShape::new(Some(4), DrawingKind::Rect, vec![a, b])]);
        c.render(1_800_000_000_000);
        let spots = drawings::handles(&c.place(&c.drawings[0], false).unwrap());
        for picked in [None, Some(4)] {
            c.set_selected(picked);
            let seen: Vec<Cursor> = spots.iter().map(|p| c.cursor_for(p.0, p.1)).collect();
            assert_eq!(seen, [Cursor::NeswResize, Cursor::NeswResize, Cursor::NwseResize, Cursor::NwseResize, Cursor::ColResize, Cursor::ColResize, Cursor::NsResize, Cursor::NsResize]);
        }
        // The same while it is dragged; its middle still moves the whole.
        let (x, y) = spots[5];
        c.pointer_down(x, y, 0);
        c.pointer_move(x + 20.0, y + 4.0);
        assert_eq!(c.cursor_for(x + 20.0, y + 4.0), Cursor::ColResize);
        c.pointer_up(x + 20.0, y + 4.0);
    }

    #[test]
    fn a_drawings_box_is_what_shows_of_it() {
        let mut c = chart();
        let at = |c: &Chart, bar: usize, y: f32| Anchor { time: c.times[bar], price: c.panes[0].scale.price(f64::from(y)) };
        let (a, b) = (at(&c, 470, 300.0), at(&c, 490, 200.0));
        let mut note = DrawingShape::new(Some(5), DrawingKind::Text, vec![a]);
        note.label = Some("Breaking out".into());
        c.set_drawings(vec![DrawingShape::new(Some(4), DrawingKind::Trendline, vec![a, b]), note]);
        c.render(1_800_000_000_000);
        let line = c.drawing_box(4).unwrap();
        assert!((line.y - 200.0).abs() < 1.0 && (line.h - 100.0).abs() < 1.0 && line.w > 10.0, "{line:?}");
        let words = c.drawing_box(5).unwrap();
        assert!(words.w > 40.0 && words.h > 8.0 && words.bottom() <= 312.0, "round its words: {words:?}");
        assert!(c.drawing_box(9).is_none());
        c.time.pan(-50_000.0);
        assert!(c.drawing_box(4).is_none() && c.drawing_box(5).is_none(), "scrolled away");
    }

    #[test]
    fn clicking_a_level_selects_it_and_delete_asks_to_remove_it() {
        let mut c = chart();
        let price = c.panes[0].scale.price(180.0);
        c.set_drawings(vec![DrawingShape::new(Some(7), DrawingKind::Horizontal, vec![Anchor { time: c.times[10], price }])]);
        c.render(1_800_000_000_000);
        click(&mut c, 50.0, 183.0);
        assert_eq!(c.take_events(), vec![Event::SelectionChanged(Some(7))]);
        assert!(c.key("Delete"));
        assert_eq!(c.take_events(), vec![Event::DeleteRequested(7)]);
        assert!(c.key("Escape"));
        assert!(!c.key("Escape"), "nothing left to cancel");
    }

    #[test]
    fn a_right_click_finds_the_readers_drawing_locked_or_not() {
        let mut c = chart();
        let price = c.panes[0].scale.price(180.0);
        let mut level = DrawingShape::new(Some(7), DrawingKind::Horizontal, vec![Anchor { time: c.times[10], price }]);
        level.style.set("locked", "true");
        let mut page = DrawingShape::new(Some(-5), DrawingKind::Horizontal, vec![Anchor { time: c.times[10], price: c.panes[0].scale.price(300.0) }]);
        page.style.set("locked", "true");
        c.set_drawings(vec![level, page]);
        c.render(1_800_000_000_000);
        assert_eq!(c.drawing_at(50.0, 183.0), None, "a locked one is not picked");
        assert_eq!(c.drawing_menu_at(50.0, 183.0), Some(7), "but its menu opens");
        assert_eq!(c.drawing_menu_at(50.0, 300.0), None, "the page's own lines have none");
        assert_eq!(c.drawing_menu_at(50.0, 240.0), None);
    }

    #[test]
    fn a_circle_is_picked_by_its_ring_and_a_locked_drawing_not_at_all() {
        let mut c = chart();
        let price = c.panes[0].scale.price(180.0);
        let mut circle = DrawingShape::new(Some(3), DrawingKind::Circle, vec![Anchor { time: c.times[400], price }]);
        circle.label = Some("1".into());
        c.set_drawings(vec![circle.clone()]);
        c.render(1_800_000_000_000);
        let (x, y) = c.place(&c.drawings[0], false).unwrap().points[0];
        click(&mut c, x + 11.0, y);
        assert_eq!(c.take_events(), vec![Event::SelectionChanged(Some(3))], "on its ring");
        assert!(c.key("Escape"));
        c.take_events();
        circle.style.locked = true;
        c.set_drawings(vec![circle]);
        c.render(1_800_000_000_000);
        click(&mut c, x + 11.0, y);
        assert!(!c.take_events().iter().any(|e| matches!(e, Event::SelectionChanged(Some(_)))), "a locked one is only shown");
    }

    #[test]
    fn the_liquidation_feed_stacks_the_newest_hit_at_the_foot() {
        let mut c = chart();
        let now = 1_800_000_000_000;
        let quiet = c.render(now).vertex_count();
        assert_eq!(c.render_feed(now).vertex_count(), 0, "no hit, nothing on the feed's layer");

        c.push_liquidation(2_000_000.0, true, 0, now);
        assert!(!c.needs_render(now + 100), "a hit leaves the chart under it as it was drawn");
        assert!(c.needs_feed(now + 100), "and slides in on a layer of its own");
        let frame = c.render_feed(now + 100);
        let (texts, icons) = (frame.texts.clone(), frame.icons.len());
        assert!(frame.vertex_count() > 0, "the hit is drawn");
        assert!(texts.iter().any(|t| t.text == "LONG $2.0M"), "says which side was closed out, and how big it was");
        assert_eq!(icons, 1, "with the venue's mark beside the figure");
        assert_eq!(c.render(now + 100).vertex_count(), quiet, "and none of it is drawn with the chart");
        assert!(c.needs_feed(now + 400), "it moves to where it settles");
        c.render_feed(now + 400);
        assert!(!c.needs_feed(now + 900), "where it stands, and the feed rests");
        c.render_feed(now + 4_050);
        assert!(c.needs_feed(now + 4_150), "until it fades");

        // Out of the candles' way: at the foot of the pane, inside it.
        let pane = c.panes[0].plot;
        let row = texts.iter().find(|t| t.text == "LONG $2.0M").unwrap();
        assert!(row.y < pane.bottom(), "the feed stays inside the pane");
        assert!(row.y > pane.y + pane.h * 0.9, "and sits at its foot");

        // A second hit, on another exchange, takes the foot and pushes the first up a row.
        c.push_liquidation(4_000.0, false, 1, now + 1_000);
        let frame = c.render_feed(now + 1_400);
        let marks: Vec<u8> = frame.icons.iter().map(|i| i.mark).collect();
        assert_eq!(marks, [1, 0], "each row carries its own exchange's mark, newest first");
        let ys: Vec<(String, f32)> = frame.texts.iter().filter(|t| t.text.contains('$')).map(|t| (t.text.clone(), t.y)).collect();
        assert_eq!(ys.len(), 2, "both hits are in the feed");
        let newest = ys.iter().find(|(text, _)| text == "SHORT $4K").unwrap().1;
        let older = ys.iter().find(|(text, _)| text == "LONG $2.0M").unwrap().1;
        assert!(newest > older, "the newest hit is at the foot and the older one has risen");

        assert!(c.needs_feed(now + 1_000 + LIQUIDATION_TTL), "gone, they are cleared once more");
        assert_eq!(c.render_feed(now + 1_000 + LIQUIDATION_TTL).vertex_count(), 0, "five seconds and they are gone");
        assert!(!c.needs_feed(now + 1_000 + LIQUIDATION_TTL), "and the feed rests again");

        c.push_liquidation(900.0, false, 0, now);
        c.set_hidden("liquidations");
        assert_eq!(c.render_feed(now + 100).vertex_count(), 0, "the layer can be switched off");
    }

    #[test]
    fn the_feed_stops_before_it_covers_the_chart() {
        let mut c = chart();
        let now = 1_800_000_000_000;

        for i in 0..20 {
            c.push_liquidation(1_000.0 * f64::from(i + 1), true, 0, now);
        }
        c.render(now);
        let frame = c.render_feed(now + 300);
        let rows = frame.texts.iter().filter(|t| t.text.contains('$')).count();
        assert!(rows <= LIQUIDATION_ROWS, "at most {LIQUIDATION_ROWS} rows, not {rows}");
        assert_eq!(rows, frame.icons.len(), "every row carries its mark");
        // The newest hits are the ones kept.
        assert!(frame.texts.iter().any(|t| t.text == "LONG $20K"), "the newest hit is in the feed");
        assert!(!frame.texts.iter().any(|t| t.text == "LONG $1K"), "the oldest has been pushed out");
    }

    #[test]
    fn a_point_drawn_at_a_shorter_timeframe_stands_on_the_bar_holding_it() {
        // A day chart and an hour chart over the same days.
        let base = 1_700_006_400_000 - 1_700_006_400_000 % DAY;
        let days: Vec<Candle> = candles(60).into_iter().enumerate().map(|(i, c)| Candle { open_time: base + i as i64 * DAY, ..c }).collect();
        let mut d = Chart::new(ChartTimeframe::D1);
        d.resize(1_000.0, 600.0, 1.0);
        d.set_candles(days);
        d.render(1_800_000_000_000);
        // A long entered at 08:00 on day 50, out at 20:00 on day 51, drawn on the 4H.
        let (from, to) = ((base + 50 * DAY + 8 * HOUR) as f64, (base + 51 * DAY + 20 * HOUR) as f64);
        let mut long = DrawingShape::new(Some(1), DrawingKind::Long, vec![Anchor { time: from, price: 100.0 }, Anchor { time: from, price: 95.0 }, Anchor { time: to, price: 110.0 }]);
        long.timeframe = Some(ChartTimeframe::H4);
        let xs = |c: &Chart, s: &DrawingShape| c.place(s, false).unwrap().points.iter().map(|p| p.0).collect::<Vec<f32>>();
        let on_day = xs(&d, &long);
        assert!((on_day[0] - d.time.x(50.0) as f32).abs() < 0.01, "on day 50's bar, not a third of a bar past it");
        assert!((on_day[2] - d.time.x(51.0) as f32).abs() < 0.01, "and out on day 51's");

        // At its own timeframe, and at shorter ones, where it was put.
        long.timeframe = Some(ChartTimeframe::D1);
        assert!((xs(&d, &long)[0] - d.time.x(50.0 + 8.0 / 24.0) as f32).abs() < 0.01, "drawn on the day chart, between bars as it was put");
        long.timeframe = None;
        assert!((xs(&d, &long)[0] - d.time.x(50.0 + 8.0 / 24.0) as f32).abs() < 0.01, "a shape with no timeframe is the chart's own");

        // Past the newest bar it runs on, so a box into the future keeps its length.
        long.timeframe = Some(ChartTimeframe::H4);
        long.points[2].time = (base + 63 * DAY + 12 * HOUR) as f64;
        assert!((xs(&d, &long)[2] - d.time.x(63.5) as f32).abs() < 0.01);
    }

    #[test]
    fn a_channel_reaching_far_off_screen_costs_what_shows_of_it() {
        let mut c = Chart::new(ChartTimeframe::H1);
        c.resize(1_000.0, 600.0, 1.0);
        let bars = candles(6_000);
        let (first, last) = (bars[0].open_time as f64, bars[5_999].open_time as f64);
        c.set_candles(bars);
        let now = 1_800_000_000_000;
        let bare = c.render(now).vertex_count();
        // Six thousand bars long at the opening zoom: some 40,000 pixels, its middle line dashed.
        let price = c.panes[0].scale.price(300.0);
        c.set_drawings(vec![DrawingShape::new(Some(1), DrawingKind::Channel, vec![Anchor { time: first, price }, Anchor { time: last, price }, Anchor { time: first, price: price * 0.98 }])]);
        let drawn = c.render(now).vertex_count() - bare;
        assert!(drawn > 0, "the channel is drawn");
        assert!(drawn < 3_000, "and only what shows of it: {drawn} vertices");
    }

    #[test]
    fn a_minute_chart_zooms_out_no_further_than_its_draw_distance() {
        let shown = |tf: ChartTimeframe| {
            let mut c = Chart::new(tf);
            c.resize(2_400.0, 600.0, 1.0);
            c.set_candles(candles(6_000));
            c.render(1_800_000_000_000);
            for _ in 0..60 {
                c.wheel(1_000.0, 200.0, 0.0, 400.0);
            }
            c.render(1_800_000_000_000);
            c.time.width / c.time.bar_spacing
        };
        assert!((shown(ChartTimeframe::M1) - MAX_SHOWN_SHORT_BARS).abs() < 1.0, "a minute chart stops at {MAX_SHOWN_SHORT_BARS} bars");
        assert!((shown(ChartTimeframe::M15) - MAX_SHOWN_SHORT_BARS).abs() < 1.0, "and a 15-minute one");
        assert!(shown(ChartTimeframe::H1) > 4_000.0, "an hour chart goes on to half a pixel a bar");

        // Zoomed out before the floor came up, it is brought in to it.
        let mut c = Chart::new(ChartTimeframe::M1);
        c.resize(2_400.0, 600.0, 1.0);
        c.set_candles(candles(6_000));
        c.render(1_800_000_000_000);
        c.time.bar_spacing = MIN_BAR_SPACING;
        c.render(1_800_000_000_000);
        assert!((c.time.width / c.time.bar_spacing - MAX_SHOWN_SHORT_BARS).abs() < 1.0);
    }

    #[test]
    fn a_saved_view_opens_at_its_zoom_whatever_the_width_and_a_default_on_the_time_axis() {
        let now = 1_800_000_000_000;
        let mut c = Chart::new(ChartTimeframe::H1);
        c.resize(1_200.0, 600.0, 1.0);
        c.set_view(12.0, 5.0);
        c.set_candles(candles(2_000));
        c.render(now);
        assert_eq!((c.time.bar_spacing, c.time.right_offset), (12.0, 5.0), "a saved view is what the chart opens on");
        c.resize(600.0, 600.0, 1.0);
        c.render(now);
        assert_eq!(c.time.bar_spacing, 12.0, "candles keep their width when the plot narrows");

        c.set_view_default(Some((20.0, 8.0)));
        c.wheel(300.0, 200.0, 0.0, 300.0);
        c.render(now);
        let y = (1..600).rev().map(|y| y as f32).find(|y| c.zone(100.0, *y) == Zone::TimeAxis).expect("a time axis");
        c.double_click(100.0, y);
        c.render(now);
        assert_eq!((c.time.bar_spacing, c.time.right_offset), (20.0, 8.0), "a double-click on the time axis goes to the default");

        c.reset_view();
        c.render(now);
        assert_ne!(c.time.bar_spacing, 20.0, "Reset view is the app's own opening");
    }

    #[test]
    fn a_tpo_chart_opens_at_a_view_given_for_it_and_at_its_own_fit_without_one() {
        let now = 1_800_000_000_000;
        let mut c = Chart::new(ChartTimeframe::M30);
        c.resize(1_200.0, 600.0, 1.0);
        c.set_candles(candles(2_000));
        c.render(now);
        c.set_tpo("1d");
        c.set_view(30.0, 4.0);
        c.render(now);
        assert_eq!((c.time.bar_spacing, (c.right_room() * 1e6).round() / 1e6), (30.0, 4.0), "profiles open at the view kept for them");
        c.set_tpo("");
        c.set_view(f64::NAN, f64::NAN);
        c.render(now);
        c.set_tpo("1d");
        c.set_view(f64::NAN, f64::NAN);
        c.render(now);
        assert_ne!(c.time.bar_spacing, 30.0, "none kept: the square fit");
    }

    #[test]
    fn a_wrapped_text_is_drawn_in_lines_and_picked_and_dragged_by_any_of_them() {
        let mut c = chart();
        let at = Anchor { time: c.times[400], price: c.panes[0].scale.price(200.0) };
        let x = c.time.x(400.0) as f32;
        let mut note = DrawingShape::new(Some(5), DrawingKind::Text, vec![at]);
        note.label = Some("Previous ATH breakout above the range".into());
        // Size 14: a glyph 8.4 px, so 160 px holds 19 characters.
        note.style = DrawingStyle::from_pairs([("textSize", "14"), ("wrap", "1"), ("wrapW", "160")]);
        c.set_drawings(vec![note.clone()]);
        let lines: Vec<(String, f32, f32)> = c.render(1_800_000_000_000).texts.iter().filter(|t| t.size == 14.0).map(|t| (t.text.clone(), t.x, t.y)).collect();
        let (x0, y0) = (x + 6.0, 198.0);
        assert_eq!(lines, [("Previous ATH".into(), x0, y0 - 36.0), ("breakout above the".into(), x0, y0 - 18.0), ("range".into(), x0, y0)], "up from its anchor, its last line on it");
        // "above", on the second line: well over the one line it was.
        let (wx, wy) = (x0 + 11.5 * 8.4, y0 - 18.0 - 7.0);
        assert_eq!(c.drawing_at(wx, wy), Some(5), "its second line is its body");
        assert_eq!(c.drawing_at(x0 + 18.0 * 8.4 + 30.0, y0 - 7.0), None, "no wider than its longest line");
        assert_eq!(c.drawing_at(x0 + 4.0 * 8.4, y0 - 36.0 - 7.0), Some(5), "its first line too");
        click(&mut c, wx, wy);
        assert_eq!(c.take_events(), vec![Event::SelectionChanged(Some(5))]);
        c.pointer_down(wx, wy, 0);
        c.pointer_move(wx + 100.0, wy + 40.0);
        c.pointer_up(wx + 100.0, wy + 40.0);
        let Some(Event::DrawingChanged { id: 5, points }) = c.take_events().into_iter().find(|e| matches!(e, Event::DrawingChanged { .. })) else { panic!("no move") };
        assert!(points[0].time > at.time && points[0].price < at.price, "moved right and down: {points:?}");

        // Unwrapped, one line, and the second line's place is nothing.
        note.style = DrawingStyle::from_pairs([("textSize", "14")]);
        c.set_drawings(vec![note]);
        assert_eq!(c.render(1_800_000_000_000).texts.iter().filter(|t| t.size == 14.0).count(), 1);
        assert_eq!(c.drawing_at(wx, wy - 18.0), None);
    }

    #[test]
    fn a_note_s_spot_is_where_its_words_are_drawn_the_scale_on_either_side() {
        let mut c = chart();
        let price = |c: &Chart, y: f64| c.panes[0].scale.price(y);
        let points = vec![Anchor { time: c.times[400], price: price(&c, 300.0) }, Anchor { time: c.times[420], price: price(&c, 200.0) }];
        for kind in [DrawingKind::Text, DrawingKind::Callout, DrawingKind::Comment, DrawingKind::Signpost] {
            for left in [false, true] {
                c.set_axis_left(left);
                let mut note = DrawingShape::new(Some(5), kind, points.clone());
                note.label = Some("Up from here\nor not".into());
                note.style = DrawingStyle::from_pairs([("textSize", "17")]);
                c.set_drawings(vec![note]);
                let drawn: Vec<(String, f32, f32, Align, Baseline)> = c.render(1_800_000_000_000).texts.iter().filter(|t| t.size == 17.0).map(|t| (t.text.clone(), t.x, t.y, t.align, t.baseline)).collect();
                let (words, plot) = c.note_spot(5).expect("on the chart");
                assert_eq!(plot.x > c.panes[0].plot.x, left);
                let spot: Vec<_> = words.lines.iter().enumerate().map(|(i, l)| (l.clone(), words.x, words.y + i as f32 * 21.0, words.align, words.baseline)).collect();
                assert_eq!((drawn.len(), &drawn), (2, &spot), "{kind:?}");
            }
        }
        assert!(c.note_spot(6).is_none(), "no such drawing");
        c.set_drawings(vec![DrawingShape::new(Some(5), DrawingKind::Trendline, points)]);
        assert!(c.note_spot(5).is_none(), "nothing written");
    }

    #[test]
    fn a_wrapped_comment_and_signpost_grow_up_from_their_foot_and_are_picked_there() {
        let mut c = chart();
        let at = Anchor { time: c.times[400], price: c.panes[0].scale.price(300.0) };
        let x = c.time.x(400.0) as f32;
        for kind in [DrawingKind::Comment, DrawingKind::Signpost] {
            let mut d = DrawingShape::new(Some(6), kind, vec![at]);
            d.label = Some("one two three four five six".into());
            // Size 10: a glyph 6 px, so 60 px holds 10 characters.
            d.style = DrawingStyle::from_pairs([("textSize", "10"), ("wrap", "1"), ("wrapW", "60")]);
            c.set_drawings(vec![d]);
            let texts: Vec<_> = c.render(1_800_000_000_000).texts.iter().filter(|t| t.size == 10.0 && t.background.is_some()).cloned().collect();
            assert_eq!(texts.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(), ["one two", "three four", "five six"], "{kind:?}");
            let foot = if kind == DrawingKind::Comment { 290.0 } else { 270.0 };
            assert_eq!(texts.iter().map(|t| t.y).collect::<Vec<_>>(), [foot - 28.0, foot - 14.0, foot]);
            let mid = if kind == DrawingKind::Comment { x + 15.0 } else { x };
            assert_eq!(c.drawing_at(mid, foot - 28.0 - 5.0), Some(6), "{kind:?}: its top line is its body");
        }
    }

    #[test]
    fn a_rectangle_wraps_its_text_to_its_inside_at_each_alignment() {
        let mut c = chart();
        let scale = c.panes[0].scale;
        let (xl, xr) = (c.time.x(400.0) as f32, c.time.x(420.0) as f32);
        let corners = vec![Anchor { time: c.times[400], price: scale.price(100.0) }, Anchor { time: c.times[420], price: scale.price(300.0) }];
        let words = "Demand zone where buyers stepped in twice before the breakout";
        let fit = (xr - xl - 8.0) / 6.0;
        for (h, x) in [("left", xl + 4.0), ("center", (xl + xr) / 2.0), ("right", xr - 4.0)] {
            let mut r = DrawingShape::new(Some(7), DrawingKind::Rect, vec![corners[0], corners[1]]);
            r.label = Some(words.into());
            r.style = DrawingStyle::from_pairs([("textSize", "10"), ("italic", "1"), ("textV", "top"), ("textH", h), ("wrap", "1")]);
            c.set_drawings(vec![r]);
            let lines: Vec<_> = c.render(1_800_000_000_000).texts.iter().filter(|t| t.face == ITALIC).cloned().collect();
            assert!(lines.len() >= 3, "{h}: {lines:?}");
            assert_eq!(lines.iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join(" "), words, "every word, in order");
            for (i, t) in lines.iter().enumerate() {
                assert!(t.text.chars().count() as f32 <= fit, "{h}: {:?} is wider than the box's inside", t.text);
                assert_eq!((t.x, t.y, t.baseline), (x, 103.0 + 14.0 * i as f32, Baseline::Top), "{h}: down from its top, each line lined up on its own");
            }
            assert!(lines.iter().all(|t| t.align == [Align::Left, Align::Center, Align::Right][["left", "center", "right"].iter().position(|a| *a == h).unwrap()]));
        }
        // Wrap off: one line, as before.
        let mut r = DrawingShape::new(Some(7), DrawingKind::Rect, corners);
        r.label = Some(words.into());
        r.style = DrawingStyle::from_pairs([("textSize", "10")]);
        c.set_drawings(vec![r]);
        assert_eq!(c.render(1_800_000_000_000).texts.iter().filter(|t| t.text == words).count(), 1);
    }

    #[test]
    fn a_horizontal_ray_s_wrapped_text_stacks_up_from_over_it() {
        let mut c = chart();
        let at = Anchor { time: c.times[400], price: c.panes[0].scale.price(200.0) };
        let plot = c.panes[0].plot;
        let mut ray = DrawingShape::new(Some(8), DrawingKind::Ray, vec![at]);
        ray.label = Some("Previous ATH, sellers waited here".into());
        ray.style = DrawingStyle::from_pairs([("textSize", "10"), ("italic", "1"), ("textV", "top"), ("textH", "right"), ("wrap", "1"), ("wrapW", "120")]);
        c.set_drawings(vec![ray.clone()]);
        let lines: Vec<_> = c.render(1_800_000_000_000).texts.iter().filter(|t| t.face == ITALIC).map(|t| (t.text.clone(), t.x, t.y, t.align)).collect();
        let r = plot.right() - 6.0;
        assert_eq!(lines, [("Previous ATH,".into(), r, 183.0, Align::Right), ("sellers waited here".into(), r, 197.0, Align::Right)]);
        // Under it, the block grows down.
        ray.style = DrawingStyle::from_pairs([("textSize", "10"), ("italic", "1"), ("textV", "bottom"), ("textH", "left"), ("wrap", "1"), ("wrapW", "120")]);
        c.set_drawings(vec![ray]);
        let ys: Vec<f32> = c.render(1_800_000_000_000).texts.iter().filter(|t| t.face == ITALIC).map(|t| t.y).collect();
        assert_eq!(ys, [203.0, 217.0]);
    }

    #[test]
    fn a_sloped_line_s_wrapped_text_wraps_along_it() {
        let mut c = chart();
        let scale = c.panes[0].scale;
        let (a, b) = (Anchor { time: c.times[380], price: scale.price(300.0) }, Anchor { time: c.times[460], price: scale.price(150.0) });
        let mut t = DrawingShape::new(Some(9), DrawingKind::Trendline, vec![a, b]);
        t.label = Some("a long note that runs along the line".into());
        t.style = DrawingStyle::from_pairs([("textSize", "10"), ("italic", "1"), ("textV", "top"), ("textH", "center"), ("wrap", "1"), ("wrapW", "90")]);
        c.set_drawings(vec![t]);
        let lines: Vec<_> = c.render(1_800_000_000_000).texts.iter().filter(|t| t.face == ITALIC).cloned().collect();
        assert!(lines.len() >= 3 && lines.iter().all(|l| l.text.chars().count() <= 15), "{lines:?}");
        let dir = lines[0].dir;
        assert!(dir.0 > 0.0 && dir.1 < 0.0 && lines.iter().all(|l| l.dir == dir), "turned to the line");
        // Each line a step across the line from the next: down its own face, not down the screen.
        let (dx, dy) = (lines[1].x - lines[0].x, lines[1].y - lines[0].y);
        assert!((dx - -dir.1 * 14.0).abs() < 0.01 && (dy - dir.0 * 14.0).abs() < 0.01, "({dx}, {dy}) for {dir:?}");
    }

    /// A chart's price axis, crosshair tag and time label in the font `measure` gives, all it draws besides.
    fn drawn_in(measure: Option<glyphs::Measure>) -> (f32, String) {
        let mut c = chart();
        glyphs::set(measure, false);
        c.set_char_width(6.6);
        c.pointer_move(300.0, 200.0);
        let f = c.render(1_800_000_000_000);
        let all = format!("{:?}", f.texts);
        let w = c.axis_width;
        glyphs::set(None, false);
        (w, all)
    }

    #[test]
    fn a_font_of_even_glyphs_draws_the_chart_as_the_monospace_does_and_a_proportional_one_fits_its_own() {
        let mono = drawn_in(None);
        let even = drawn_in(Some(Box::new(|_, _| 0.5)));
        assert!((mono.0 - even.0).abs() < 1e-3);
        assert_eq!(mono.1, even.1, "the same texts in the same places");
        // Points and commas half a figure wide, as a sans has them: the axis no wider than its prices.
        let sans = drawn_in(Some(Box::new(|c, _| if matches!(c, '.' | ',') { 0.3 } else { 0.6 })));
        assert!(sans.0 <= mono.0);
        // Its words by their own width, whatever their count.
        glyphs::set(Some(Box::new(|c, _| if c == 'i' { 0.3 } else { 0.6 })), false);
        assert_eq!((glyphs::cells("iiii"), glyphs::cells("0000")), (2.0, 4.0));
        let mut c = chart();
        let mut note = DrawingShape::new(Some(5), DrawingKind::Text, vec![Anchor { time: c.times[400], price: c.panes[0].scale.price(200.0) }]);
        note.label = Some("iiiiiiiiii".into());
        note.style = DrawingStyle::from_pairs([("textSize", "20")]);
        c.set_drawings(vec![note]);
        c.render(1_800_000_000_000);
        // Ten of six pixels: picked on them, and not where the monospace's twelve would end.
        let x = c.time.x(400.0) as f32 + 6.0;
        assert_eq!((c.drawing_at(x + 55.0, 188.0), c.drawing_at(x + 95.0, 188.0)), (Some(5), None));
        glyphs::set(None, false);
    }

    #[test]
    fn a_text_is_picked_by_its_words_and_dragged_anywhere_unless_locked() {
        let mut c = chart();
        let at = Anchor { time: c.times[400], price: c.panes[0].scale.price(200.0) };
        let x = c.time.x(400.0) as f32;
        let mut note = DrawingShape::new(Some(5), DrawingKind::Text, vec![at]);
        note.label = Some("Previous ATH breakout".into());
        note.style = DrawingStyle::from_pairs([("textSize", "14")]);
        c.set_drawings(vec![note.clone()]);
        c.render(1_800_000_000_000);
        // On the words' far end, well past the anchor: what stopped it being picked before.
        let (wx, wy) = (x + 6.0 + 18.0 * 14.0 * 0.6, 193.0);
        assert_eq!(c.drawing_at(wx, wy), Some(5), "its words are its body");
        assert_eq!(c.drawing_at(wx + 60.0, wy), None, "past them, nothing");
        assert_eq!(c.drawing_at(x + 40.0, 230.0), None, "under it, nothing");
        click(&mut c, wx, wy);
        assert_eq!(c.take_events(), vec![Event::SelectionChanged(Some(5))]);
        c.pointer_down(wx, wy, 0);
        c.pointer_move(wx + 100.0, wy + 40.0);
        c.pointer_up(wx + 100.0, wy + 40.0);
        let Some(Event::DrawingChanged { id: 5, points }) = c.take_events().into_iter().find(|e| matches!(e, Event::DrawingChanged { .. })) else { panic!("no move") };
        assert!(points[0].time > at.time && points[0].price < at.price, "moved right and down: {points:?}");

        // Locked, it is not picked, so not moved.
        note.style = DrawingStyle::from_pairs([("textSize", "14"), ("locked", "1")]);
        c.set_drawings(vec![note]);
        c.render(1_800_000_000_000);
        assert_eq!(c.drawing_at(wx, wy), None);
    }

    #[test]
    fn a_text_dragged_stays_under_the_pointer_whatever_the_page_sends_and_no_magnet_takes_it() {
        for by_handle in [false, true] {
            let mut c = chart();
            c.set_magnet(Magnet::Strong);
            let at = Anchor { time: c.times[400], price: c.panes[0].scale.price(200.0) };
            let x = c.time.x(400.0) as f32;
            let mut note = DrawingShape::new(Some(5), DrawingKind::Text, vec![at]);
            note.label = Some("Breakout".into());
            note.style = DrawingStyle::from_pairs([("textSize", "14")]);
            c.set_drawings(vec![note.clone()]);
            c.render(1_800_000_000_000);
            let (px, py) = if by_handle { (x, 200.0) } else { (x + 30.0, 193.0) };
            c.select(Some(5));
            c.pointer_down(px, py, 0);
            for i in 1..=10 {
                c.pointer_move(px + 6.0 * i as f32, py - 9.0 * i as f32);
                // A price ticks: the page sends the list as it had it.
                c.set_drawings(vec![note.clone()]);
                let p = c.drawings[0].points[0];
                let y = c.panes[0].scale.y(p.price) as f32;
                assert!((y - (200.0 - 9.0 * i as f32)).abs() < 0.5, "step {i}, by handle {by_handle}: at {y}");
            }
            c.pointer_up(px + 60.0, py - 90.0);
            let Some(Event::DrawingChanged { id: 5, points }) = c.take_events().into_iter().find(|e| matches!(e, Event::DrawingChanged { .. })) else { panic!("no move") };
            assert!((c.panes[0].scale.y(points[0].price) as f32 - 110.0).abs() < 0.5, "dropped where it was let go");
            // Let go, the page's list is its own again (an undo moves it back).
            c.set_drawings(vec![note.clone()]);
            assert_eq!(c.drawings[0].points[0].price, at.price);
        }
    }

    #[test]
    fn a_text_is_as_wide_as_its_side_is_dragged_and_as_large_as_its_corner() {
        let mut c = chart();
        let at = Anchor { time: c.times[400], price: c.panes[0].scale.price(300.0) };
        let mut note = DrawingShape::new(Some(5), DrawingKind::Text, vec![at]);
        note.label = Some("Breakout above the prior swing high on rising volume".into());
        note.style = DrawingStyle::from_pairs([("textSize", "14")]);
        c.set_drawings(vec![note.clone()]);
        c.render(1_800_000_000_000);
        let frame = |c: &Chart| drawings::note_frame(&c.place(&c.drawings[0], false).unwrap()).unwrap();
        let near = |a: f32, b: f32| (a - b).abs() < 1.6;
        let (l, t, r, b) = frame(&c);
        // Not picked, a press there is not the frame's.
        assert!(c.grip_at(r, (t + b) / 2.0).is_none());
        c.select(Some(5));
        assert_eq!(c.cursor_for(r, (t + b) / 2.0), Cursor::ColResize);
        assert_eq!(c.cursor_for((l + r) / 2.0, (t + b) / 2.0), Cursor::Move, "by its words it moves");
        let drag = |c: &mut Chart, from: (f32, f32), to: (f32, f32)| {
            c.pointer_move(from.0, from.1);
            c.pointer_down(from.0, from.1, 0);
            for i in 1..=5 {
                let k = i as f32 / 5.0;
                c.pointer_move(from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k);
                // What the page sends meanwhile does not put it back.
                c.set_drawings(vec![note.clone()]);
            }
            c.pointer_up(to.0, to.1);
            c.take_events().into_iter().find_map(|e| if let Event::NoteSized { id: 5, points, wrap, size } = e { Some((points, wrap, size)) } else { None }).expect("sized")
        };
        // Its right side in: it wraps there, its top and left where they were.
        let (points, wrap, size) = drag(&mut c, (r, (t + b) / 2.0), (r - 200.0, (t + b) / 2.0));
        let now = frame(&c);
        assert!(near(now.0, l) && near(now.1, t) && near(now.2, r - 200.0) && now.3 > b + 14.0, "{now:?} of {:?}", (l, t, r, b));
        assert_eq!((size, points.len()), (14.0, 1));
        assert!(wrap.is_some_and(|w| near(w, r - l - 16.0 - 200.0)), "{wrap:?}");
        // Its lower right corner out: larger letters, the same lines, its upper left corner where it was.
        let (l, t, r, b) = now;
        let drag = |c: &mut Chart, from: (f32, f32), to: (f32, f32)| {
            c.pointer_down(from.0, from.1, 0);
            c.pointer_move(to.0, to.1);
            c.pointer_up(to.0, to.1);
            c.take_events().into_iter().find_map(|e| if let Event::NoteSized { size, .. } = e { Some(size) } else { None }).expect("sized")
        };
        let size = drag(&mut c, (r, b), (r + (r - l) / 2.0, b + (b - t) / 2.0));
        let now = frame(&c);
        assert!(size > 19.0 && size < 23.0 && near(now.0, l) && near(now.1, t) && now.2 > r + 50.0, "{size}, {now:?}");
        // Its left side: the right one stands.
        let (l, t, r, b) = now;
        drag(&mut c, (l, (t + b) / 2.0), (l + 60.0, (t + b) / 2.0));
        let now = frame(&c);
        assert!(near(now.2, r) && near(now.0, l + 60.0) && near(now.1, t), "{now:?}");
        // By the foot of its pane it grows up; running off the right, its side is still in reach.
        let foot = c.panes[0].plot.bottom();
        let right = c.panes[0].plot.right();
        let mut low = c.drawings[0].clone();
        low.points = vec![Anchor { time: c.times[400], price: c.panes[0].scale.price(f64::from(foot) - 12.0) }];
        low.label = Some("Breakout above the prior swing high ".repeat(8));
        low.style = DrawingStyle::from_pairs([("textSize", "14")]);
        c.set_drawings(vec![low]);
        let (_, t, r, b) = frame(&c);
        assert!(r < right, "{r} of {right}");
        drag(&mut c, (r, (t + b) / 2.0), (r - 100.0, (t + b) / 2.0));
        let now = frame(&c);
        assert!(near(now.2, r - 100.0) && now.3 <= foot && now.1 < t - 14.0, "{now:?}");
        // Locked, it has none.
        c.drawings[0].style.locked = true;
        assert!(c.grip_at(now.2, (now.1 + now.3) / 2.0).is_none());
    }

    #[test]
    fn a_callout_a_comment_and_a_signpost_widen_where_they_stand() {
        for kind in [DrawingKind::Callout, DrawingKind::Comment, DrawingKind::Signpost] {
            let mut c = chart();
            let at = |i: usize, y: f64| Anchor { time: c.times[i], price: c.panes[0].scale.price(y) };
            let points = if kind == DrawingKind::Callout { vec![at(390, 300.0), at(400, 200.0)] } else { vec![at(400, 300.0)] };
            let mut note = DrawingShape::new(Some(5), kind, points.clone());
            note.label = Some("Breakout above the prior swing high".into());
            note.style = DrawingStyle::from_pairs([("textSize", "14")]);
            c.set_drawings(vec![note]);
            c.render(1_800_000_000_000);
            c.select(Some(5));
            let frame = |c: &Chart| drawings::note_frame(&c.place(&c.drawings[0], false).unwrap()).unwrap();
            let (l, t, r, b) = frame(&c);
            c.pointer_down(r, (t + b) / 2.0, 0);
            c.pointer_move(r - 60.0, (t + b) / 2.0);
            c.pointer_up(r - 60.0, (t + b) / 2.0);
            let now = frame(&c);
            // A signpost stays centred on its post.
            let left = if kind == DrawingKind::Signpost { l + 60.0 } else { l };
            assert!((now.2 - (r - 60.0)).abs() < 1.6 && (now.0 - left).abs() < 1.6 && now.3 - now.1 > b - t + 14.0, "{kind:?}: {now:?} of {:?}", (l, t, r, b));
            assert_eq!(c.drawings[0].points, points, "{kind:?} points where it did");
            assert!(c.take_events().iter().any(|e| matches!(e, Event::NoteSized { id: 5, wrap: Some(_), .. })));
        }
    }

    #[test]
    fn a_drawing_moves_by_dragging_it_and_reshapes_by_its_handles() {
        let mut c = chart();
        let (a, b) = (Anchor { time: c.times[400], price: c.panes[0].scale.price(200.0) }, Anchor { time: c.times[450], price: c.panes[0].scale.price(150.0) });
        c.set_drawings(vec![DrawingShape::new(Some(3), DrawingKind::Trendline, vec![a, b])]);
        c.render(1_800_000_000_000);

        let (mx, my) = ((c.time.x(400.0) + c.time.x(450.0)) as f32 / 2.0, 175.0);
        // Not chosen yet, it is taken hold of all the same: one drag picks and moves it, the chart still.
        let offset = c.time.right_offset;
        c.pointer_move(mx, my);
        assert_eq!(c.cursor_for(mx, my), Cursor::Move);
        c.pointer_down(mx, my, 0);
        assert_eq!(c.selected, None, "a press alone picks nothing");
        c.pointer_move(mx, my + 20.0);
        c.pointer_move(mx, my + 40.0);
        c.pointer_up(mx, my + 40.0);
        let events = c.take_events();
        assert!(events.contains(&Event::SelectionChanged(Some(3))) && c.time.right_offset == offset);
        let Some(Event::DrawingChanged { id, points }) = events.into_iter().find(|e| matches!(e, Event::DrawingChanged { .. })) else { panic!("no change event") };
        assert_eq!(id, 3);
        assert!(points[0].price < a.price && points[1].price < b.price, "dragging down lowers both ends");
        assert!((points[0].time - a.time).abs() < 1.0, "a straight-down drag keeps the times");
        c.render(1_800_000_000_000);
        let ends = c.place(&c.drawings[0], false).unwrap().points;
        assert!((ends[0].1 - 240.0).abs() < 1.5, "all of the way, the first pixels too: {ends:?}");

        c.render(1_800_000_000_000);
        let handle = c.place(&c.drawings[0], false).unwrap().points[1];
        c.pointer_down(handle.0, handle.1, 0);
        c.pointer_move(handle.0, handle.1 - 30.0);
        c.pointer_up(handle.0, handle.1 - 30.0);
        let Some(Event::DrawingChanged { points: reshaped, .. }) = c.take_events().into_iter().find(|e| matches!(e, Event::DrawingChanged { .. })) else { panic!("no change event") };
        assert_eq!(reshaped[0], points[0], "the other end stays put");
        assert!(reshaped[1].price > points[1].price, "the grabbed end rose");
    }

    #[test]
    fn a_drag_takes_an_unpicked_drawing_but_not_an_orders_a_huge_one_or_under_a_finger() {
        let at = |c: &Chart, i: usize, y: f64| Anchor { time: c.times[i], price: c.panes[0].scale.price(y) };
        // A chart each, as a pan moves everything: whether a drag from (x, y) down 30 px moved the shape made on it.
        let moved = |touch: bool, x: Option<f32>, y: f32, make: &dyn Fn(&Chart) -> DrawingShape| {
            let mut c = chart();
            let before = make(&c);
            c.set_drawings(vec![before.clone()]);
            c.touch_input = touch;
            c.render(1_800_000_000_000);
            let x = x.unwrap_or(c.time.x(425.0) as f32);
            c.pointer_down(x, y, 0);
            c.pointer_move(x, y + 30.0);
            c.pointer_up(x, y + 30.0);
            let told = c.take_events().iter().any(|e| matches!(e, Event::DrawingChanged { .. }));
            assert_eq!(told, c.drawings[0].points != before.points);
            (told, c.drawings[0].points[0] == before.points[0])
        };
        let line = |id: i64, locked: &'static str| {
            move |c: &Chart| {
                let mut d = DrawingShape::new(Some(id), DrawingKind::Trendline, vec![at(c, 400, 200.0), at(c, 450, 150.0)]);
                d.style = DrawingStyle::from_pairs([("locked", locked)]);
                d
            }
        };
        let boxed = |a: usize, b: usize, y0: f64, y1: f64| move |c: &Chart| DrawingShape::new(Some(3), DrawingKind::Rect, vec![at(c, a, y0), at(c, b, y1)]);
        assert_eq!(moved(false, None, 175.0, &line(3, "0")), (true, false), "moved whole");
        let end = chart().time.x(450.0) as f32;
        assert_eq!(moved(false, Some(end), 150.0, &line(3, "0")), (true, true), "by its end, reshaped: the other stays");
        assert!(!moved(true, None, 175.0, &line(3, "0")).0, "a finger pans past it");
        assert!(!moved(false, None, 175.0, &line(-2_000_000, "0")).0, "an order's line is picked first: moving it is a trade");
        assert!(!moved(false, None, 175.0, &line(3, "1")).0, "locked: never");
        assert!(moved(false, None, 175.0, &boxed(420, 435, 200.0, 150.0)).0, "a box, by its inside");
        let c = chart();
        let first = c.time.logical(0.0).ceil() as usize + 1;
        assert!(!moved(false, None, 175.0, &boxed(first, c.times.len() - 2, 1.0, 1_000.0)).0, "one over most of the pane: the chart pans");
        // A click still only picks, and the handles show under the pointer.
        let mut c = chart();
        c.set_drawings(vec![line(3, "0")(&c)]);
        let mx = c.time.x(425.0) as f32;
        let mut drawn = |y: f32| { c.pointer_move(mx, y); c.render(1_800_000_000_000).positions.len() };
        assert!(drawn(175.0) > drawn(235.0));
        let before = c.drawings[0].points.clone();
        click(&mut c, mx, 175.0);
        assert_eq!((c.selected, &c.drawings[0].points), (Some(3), &before));
    }

    #[test]
    fn a_tool_can_be_dragged_to_place_a_drawing_in_one_gesture() {
        let mut c = chart();
        c.set_tool(Some(DrawingKind::Rect));
        c.pointer_down(300.0, 200.0, 0);
        c.pointer_move(360.0, 230.0);
        assert!(c.draft.is_some(), "the rectangle follows the pointer while dragging");
        c.pointer_move(420.0, 260.0);
        c.pointer_up(420.0, 260.0);
        let events = c.take_events();
        let Some(Event::DrawingCreated { kind, points, .. }) = events.first().cloned() else { panic!("{events:?}") };
        assert_eq!((kind, points.len()), (DrawingKind::Rect, 2));
        assert_eq!(c.tool(), None, "and the tool is done");
    }

    #[test]
    fn studies_without_candles_draw_when_the_first_bar_is_in_view() {
        // A study pane with the whole history on screen: its first bar is index 0.
        let mut c = chart();
        c.set_studies("rsi:14,oi");
        c.set_open_interest(vec![(c.candles[0].open_time, [1.0, 2.0, 0.5, 1.5])]);
        c.show_range(None);
        let _ = c.render(0);
        c.set_candles(c.candles[..3].to_vec());
        let _ = c.render(0);
    }

    #[test]
    fn the_magnet_pulls_anchors_onto_a_bars_prices() {
        let mut c = chart();
        let _ = c.render(0);
        let i = c.candles.len() - 10;
        let bar = c.candles[i];
        let x = c.time.x(i as f64) as f32 + 1.0;
        let y_close = c.panes[0].scale.y(bar.close) as f32;
        c.set_magnet(Magnet::Weak);
        let near = c.point_at(x, y_close + 3.0).unwrap();
        assert_eq!((near.time, near.price), (bar.open_time as f64, bar.close), "a weak magnet takes the close three pixels off");
        let far_y = c.panes[0].scale.y(bar.high) as f32 - 80.0;
        let far = c.point_at(x, far_y).unwrap();
        assert!(far.price > bar.high, "far from the bar a weak magnet leaves the price");
        let ticks = 10f64.powi(c.precision() as i32);
        assert_eq!(far.price, (far.price * ticks).round() / ticks, "on a whole tick");
        c.set_magnet(Magnet::Strong);
        assert_eq!(c.point_at(x, far_y).unwrap().price, bar.high, "a strong magnet always takes the nearest");
        c.set_magnet(Magnet::Off);
        assert_eq!(c.point_at(x, far_y), c.anchor_at(x, far_y));
        // Ctrl held over no magnet: a weak one while it is.
        c.set_ctrl(true);
        assert_eq!(c.point_at(x, y_close + 3.0).unwrap().price, bar.close);
        c.set_ctrl(false);
        assert_ne!(c.point_at(x, y_close + 3.0).unwrap().price, bar.close);
        // And over one that is on: none.
        c.set_magnet(Magnet::Strong);
        c.set_ctrl(true);
        assert_ne!(c.point_at(x, y_close + 3.0).unwrap().price, bar.close);
        c.set_ctrl(false);
        c.set_magnet(Magnet::Off);

        // The crosshair stands where the anchor would: its price tag reads the high, not the pointer's price.
        let tag = |c: &mut Chart, y: f32| {
            c.pointer_move(x, y);
            let frame = c.render(0).clone();
            frame.texts.iter().any(|t| t.text == c.format_value(Group::Price, bar.high))
        };
        let near_high = c.panes[0].scale.y(bar.high) as f32 + 3.0;
        c.set_magnet(Magnet::Strong);
        assert!(tag(&mut c, far_y), "strong: on the high from far off");
        c.set_magnet(Magnet::Weak);
        assert!(!tag(&mut c, far_y), "weak: free far from the bar");
        assert!(tag(&mut c, near_high), "weak: on the high three pixels off");
        c.set_magnet(Magnet::Off);
        assert!(!tag(&mut c, near_high), "off: where the pointer is");
    }

    #[test]
    fn ctrl_drags_a_copy_off_a_drawing_and_leaves_it() {
        let mut c = chart();
        let at = |i: usize, y: f64| Anchor { time: c.times[i], price: c.panes[0].scale.price(y) };
        let (a, b) = (at(400, 200.0), at(450, 150.0));
        let mut note = DrawingShape::new(Some(4), DrawingKind::Text, vec![at(400, 300.0)]);
        note.label = Some("Breakout".into());
        c.set_drawings(vec![DrawingShape::new(Some(3), DrawingKind::Trendline, vec![a, b]), note]);
        c.render(1_800_000_000_000);
        let note_at = {
            let (l, t, r, b) = drawings::note_frame(&c.place(&c.drawings[1], false).unwrap()).unwrap();
            ((l + r) / 2.0, (t + b) / 2.0)
        };
        let line_at = ((c.time.x(400.0) + c.time.x(450.0)) as f32 / 2.0, 175.0);
        let moved = |c: &mut Chart| c.take_events().into_iter().find_map(|e| if let Event::DrawingsMoved { list, copy, .. } = e { Some((list, copy)) } else { None });
        for (id, (x, y)) in [(3, line_at), (4, note_at)] {
            let before = c.drawings.iter().find(|d| d.id == Some(id)).unwrap().clone();
            c.set_ctrl(true);
            c.pointer_down(x, y, 0);
            c.pointer_move(x + 30.0, y + 20.0);
            c.pointer_move(x + 40.0, y + 40.0);
            assert_eq!(c.originals, vec![before.clone()], "it stays, painted under its copy");
            // The page's list again, half way (a price moved): the copy stays under the pointer.
            c.set_drawings(c.drawings.iter().cloned().map(|d| if d.id == Some(id) { before.clone() } else { d }).collect());
            assert_ne!(c.drawings.iter().find(|d| d.id == Some(id)).unwrap().points, before.points);
            c.pointer_up(x + 40.0, y + 40.0);
            c.set_ctrl(false);
            let (list, copy) = moved(&mut c).expect("a copy");
            assert!(copy && list.len() == 1 && list[0].0 == id && list[0].1[0].price < before.points[0].price, "{list:?}");
            // The page answers with the copy in its list.
            let mut all: Vec<_> = c.drawings.iter().cloned().map(|d| if d.id == Some(id) { before.clone() } else { d }).collect();
            all.push(DrawingShape { id: Some(id + 10), points: list[0].1.clone(), ..before.clone() });
            c.set_drawings(all);
            assert!(c.originals.is_empty());
            c.set_drawings(c.drawings.iter().filter(|d| d.id != Some(id + 10)).cloned().collect());
            c.select(None);
        }
        // Let go off the chart: no copy, and the drawing where it was.
        let before = c.drawings[0].points.clone();
        c.set_ctrl(true);
        c.pointer_down(line_at.0, line_at.1, 0);
        c.pointer_move(line_at.0, line_at.1 + 50.0);
        c.pointer_leave();
        assert_eq!(c.drawings[0].points, before);
        assert!(c.originals.is_empty() && moved(&mut c).is_none());
    }

    #[test]
    fn ctrl_picks_several_drawings_which_then_move_and_go_together() {
        let mut c = chart();
        let at = |i: usize, y: f64| Anchor { time: c.times[i], price: c.panes[0].scale.price(y) };
        let line = |id: i64, y: f64| DrawingShape::new(Some(id), DrawingKind::Trendline, vec![at(400, y), at(450, y)]);
        let lines = vec![line(1, 100.0), line(2, 160.0), line(3, 220.0)];
        c.set_drawings(lines);
        c.render(1_800_000_000_000);
        let x = (c.time.x(400.0) + c.time.x(450.0)) as f32 / 2.0;
        c.set_ctrl(true);
        click(&mut c, x, 100.0);
        click(&mut c, x, 160.0);
        assert_eq!((c.selected, c.also.clone()), (Some(1), vec![2]));
        click(&mut c, x, 100.0);
        assert_eq!((c.selected, c.also.clone()), (Some(2), vec![]), "clicked again, let go of");
        // A box over the lower two.
        let (l, r) = (c.time.x(395.0) as f32, c.time.x(455.0) as f32);
        c.pointer_down(l, 130.0, 0);
        c.pointer_move(r, 250.0);
        c.render(1_800_000_000_000);
        c.pointer_up(r, 250.0);
        assert_eq!((c.selected, c.also.clone()), (Some(2), vec![3]));
        c.set_ctrl(false);
        c.take_events();
        // Either dragged takes both, and with Shift only up or down.
        let was = c.drawings.clone();
        c.pointer_down(x, 220.0, 0);
        c.set_shift(true);
        c.pointer_move(x + 6.0, 250.0);
        c.pointer_up(x + 6.0, 250.0);
        c.set_shift(false);
        let Some(Event::DrawingsMoved { list, copy: false, nudged: false }) = c.take_events().into_iter().next() else { panic!("not moved") };
        assert_eq!(list.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [2, 3]);
        assert!(c.drawings[0] == was[0] && c.drawings[1].points[0].price < was[1].points[0].price && (c.drawings[1].points[0].time - was[1].points[0].time).abs() < 1.0);
        // An arrow key takes both a bar along; a click on one leaves it alone picked.
        assert!(c.key("ArrowRight"));
        assert!(matches!(c.take_events().as_slice(), [Event::DrawingsMoved { list, nudged: true, .. }] if list.len() == 2 && list[0].1[0].time > was[1].points[0].time));
        c.pointer_down(x, 250.0, 0);
        c.pointer_up(x, 250.0);
        assert_eq!((c.selected, c.also.clone()), (Some(3), vec![]));
        assert!(c.key("Escape") && c.selected.is_none());
    }

    #[test]
    fn the_arrows_scroll_and_zoom_with_nothing_picked() {
        let mut c = chart();
        let (right, spacing) = (c.time.right_offset, c.time.bar_spacing);
        assert!(c.key("ArrowLeft") && (right - c.time.right_offset - 1.0).abs() < 1e-6, "a bar back");
        assert!(c.key("ArrowRight") && (right - c.time.right_offset).abs() < 1e-6);
        assert!(c.key("Ctrl+ArrowLeft") && right - c.time.right_offset > 2.0);
        assert!(c.key("Ctrl+ArrowUp") && c.time.bar_spacing > spacing);
        assert!(!c.key("ArrowUp"), "the watchlist's");
        // Ctrl + wheel: the bar under the pointer stays there.
        let at = c.time.logical(200.0);
        c.wheel_focused(200.0, 200.0, 0.0, -100.0);
        assert!((c.time.logical(200.0) - at).abs() < 0.01);
    }

    #[test]
    fn shift_keeps_a_line_level_or_at_45_degrees_and_a_box_square() {
        for (kind, to) in [(DrawingKind::Trendline, (420.0, 280.0)), (DrawingKind::Rect, (420.0, 230.0))] {
            let mut c = chart();
            c.set_tool(Some(kind));
            c.set_shift(true);
            click(&mut c, 300.0, 200.0);
            click(&mut c, to.0, to.1);
            let events = c.take_events();
            let Some(Event::DrawingCreated { points, .. }) = events.first() else { panic!("{events:?}") };
            let p = c.place(&DrawingShape::new(None, kind, points.clone()), false).unwrap().points;
            assert!(((p[1].0 - p[0].0) - (p[1].1 - p[0].1)).abs() < 1.0, "{kind:?}: {p:?}");
        }
        let mut c = chart();
        c.set_tool(Some(DrawingKind::Trendline));
        c.set_shift(true);
        c.pointer_down(300.0, 200.0, 0);
        c.pointer_up(300.0, 200.0);
        c.pointer_down(420.0, 230.0, 0);
        c.pointer_up(420.0, 230.0);
        let events = c.take_events();
        let Some(Event::DrawingCreated { points, .. }) = events.first() else { panic!("{events:?}") };
        assert_eq!(points[0].price, points[1].price, "the second end sits at the first one's price");
        assert!(points[1].time > points[0].time);
    }

    #[test]
    fn a_position_lands_whole_on_one_click_and_its_handles_set_prices() {
        let mut c = chart();
        c.set_tool(Some(DrawingKind::Long));
        c.pointer_down(300.0, 200.0, 0);
        c.pointer_up(300.0, 200.0);
        let events = c.take_events();
        let Some(Event::DrawingCreated { kind, points, .. }) = events.first().cloned() else { panic!("{events:?}") };
        assert_eq!(kind, DrawingKind::Long);
        let (entry, stop, target) = (points[0], points[1], points[2]);
        assert!(stop.price < entry.price && target.price > entry.price, "a long's stop is below and its target above");
        assert_eq!(stop.time, target.time, "the right edge is one time");
        assert!(stop.time > entry.time);

        c.set_drawings(vec![DrawingShape::new(Some(9), DrawingKind::Long, points)]);
        c.set_selected(Some(9));
        let placed = c.place(&c.drawings[0], false).unwrap();
        let handles = drawings::handles(&placed);
        assert_eq!(handles.len(), 4);
        // The stop handle sits on the left edge and moves only the stop.
        let (hx, hy) = handles[1];
        c.pointer_down(hx, hy, 0);
        c.pointer_move(hx + 50.0, hy + 20.0);
        c.pointer_up(hx + 50.0, hy + 20.0);
        let shape = &c.drawings[0];
        assert!(shape.points[1].price < stop.price);
        assert_eq!((shape.points[0], shape.points[2].price), (entry, target.price));
        assert_eq!(shape.points[1].time, stop.time, "a price handle leaves the width alone");
    }

    #[test]
    fn a_positions_figures_show_on_hover_and_selection_only() {
        let mut c = chart();
        c.set_tool(Some(DrawingKind::Long));
        c.pointer_down(300.0, 200.0, 0);
        c.pointer_up(300.0, 200.0);
        let Some(Event::DrawingCreated { points, .. }) = c.take_events().into_iter().next() else { panic!() };
        c.set_drawings(vec![DrawingShape::new(Some(5), DrawingKind::Long, points)]);
        let figures = |c: &mut Chart| c.render(0).texts.iter().any(|t| t.text.starts_with("Target"));
        c.pointer_move(50.0, 400.0);
        assert!(!figures(&mut c), "hidden away from it");
        c.pointer_move(310.0, 190.0);
        assert!(figures(&mut c), "shown under the pointer");
        c.pointer_move(50.0, 400.0);
        c.set_selected(Some(5));
        assert!(figures(&mut c), "shown while selected");
        c.set_selected(None);
        c.drawings[0].style = DrawingStyle::from_pairs([("alwaysStats", "1")]);
        assert!(figures(&mut c), "or always, when asked");
    }

    #[test]
    fn a_position_held_before_the_server_answers_stays_held_under_its_saved_id() {
        let mut c = chart();
        c.set_tool(Some(DrawingKind::Long));
        c.pointer_down(300.0, 200.0, 0);
        c.pointer_up(300.0, 200.0);
        let Some(Event::DrawingCreated { points, .. }) = c.take_events().into_iter().next() else { panic!() };
        // The page shows it under a temporary id at once; it is picked and dragged.
        c.set_drawings(vec![DrawingShape::new(Some(-1), DrawingKind::Long, points.clone())]);
        c.set_selected(Some(-1));
        c.render(0);
        c.pointer_move(310.0, 190.0);
        c.pointer_down(310.0, 190.0, 0);
        c.pointer_move(360.0, 170.0);
        // The server answers mid-drag: the same drawing, saved where it was placed.
        c.set_drawings(vec![DrawingShape::new(Some(42), DrawingKind::Long, points.clone())]);
        assert_eq!(c.selected(), Some(42), "still picked");
        assert_ne!(c.drawings[0].points, points, "where the pointer has it, not back where it was placed");
        c.pointer_move(400.0, 160.0);
        c.pointer_up(400.0, 160.0);
        let moved = c.take_events().into_iter().find_map(|e| match e {
            Event::DrawingChanged { id, points } => Some((id, points)),
            _ => None,
        });
        let (id, moved) = moved.expect("the move is told");
        assert_eq!(id, 42);
        assert!(moved[0].time > points[0].time && moved[0].price > points[0].price, "{moved:?}");
    }

    #[test]
    fn a_channel_is_picked_between_its_lines_and_offsets_by_its_third_point() {
        let mut c = chart();
        let a = c.anchor_at(200.0, 200.0).unwrap();
        let b = c.anchor_at(400.0, 150.0).unwrap();
        let third = c.anchor_at(300.0, 275.0).unwrap();
        c.set_drawings(vec![DrawingShape::new(Some(4), DrawingKind::Channel, vec![a, b, third])]);
        let placed = c.place(&c.drawings[0], false).unwrap();
        let handles = drawings::handles(&placed);
        // Six handles; the last rides the middle of the parallel line: 100px below the first.
        assert_eq!(handles.len(), 6);
        assert!((handles[5].0 - 300.0).abs() < 1.0 && (handles[5].1 - 275.0).abs() < 1.0, "{handles:?}");
        assert!((handles[2].0 - 200.0).abs() < 1.0 && (handles[2].1 - 300.0).abs() < 1.0, "the second line's left end: {handles:?}");
        assert_eq!(c.drawing_at(300.0, 230.0), Some(4), "inside the band");
        assert_eq!(c.drawing_at(300.0, 330.0), None, "outside it");
    }

    #[test]
    fn a_channel_stays_parallel_on_a_log_scale() {
        let mut c = chart();
        c.set_log_scale(true);
        c.render(1_800_000_000_000);
        // Across most of the pane's prices, where log and linear part ways most.
        let a = c.anchor_at(200.0, 520.0).unwrap();
        let b = c.anchor_at(400.0, 60.0).unwrap();
        let third = c.anchor_at(300.0, 390.0).unwrap();
        c.set_drawings(vec![DrawingShape::new(Some(4), DrawingKind::Channel, vec![a, b, third])]);
        let placed = c.place(&c.drawings[0], false).unwrap();
        let handles = drawings::handles(&placed);
        // 100px below the main line at both ends, so its middle is at the third point.
        assert!((handles[5].0 - 300.0).abs() < 0.5 && (handles[5].1 - 390.0).abs() < 0.5, "{handles:?}");
    }

    #[test]
    fn a_trend_angle_reads_its_angle_on_screen() {
        let mut c = chart();
        let a = c.anchor_at(200.0, 300.0).unwrap();
        let b = c.anchor_at(300.0, 200.0).unwrap();
        let mut d = DrawingShape::new(Some(8), DrawingKind::Trendline, vec![a, b]);
        d.style = DrawingStyle::from_pairs([("angle", "1")]);
        c.set_drawings(vec![d]);
        let texts: Vec<String> = c.render(0).texts.iter().map(|t| t.text.clone()).filter(|t| t.ends_with('°')).collect();
        assert_eq!(texts, vec!["45.0°".to_string()]);
    }

    #[test]
    fn a_vertical_line_and_a_crossline_are_caught_along_their_lines() {
        let mut c = chart();
        let p = c.anchor_at(300.0, 200.0).unwrap();
        c.set_drawings(vec![DrawingShape::new(Some(1), DrawingKind::Vertical, vec![p]), DrawingShape::new(Some(2), DrawingKind::Cross, vec![c.anchor_at(500.0, 120.0).unwrap()])]);
        assert_eq!(c.drawing_at(301.0, 420.0), Some(1), "anywhere down the vertical");
        assert_eq!(c.drawing_at(100.0, 121.0), Some(2), "along the crossline's level");
        assert_eq!(c.drawing_at(499.0, 400.0), Some(2), "and its time");
        assert_eq!(c.drawing_at(400.0, 300.0), None);
    }

    #[test]
    fn a_regression_fits_the_closes_between_its_times() {
        let mut c = chart();
        let (a, b) = (c.anchor_at(150.0, 200.0).unwrap(), c.anchor_at(450.0, 200.0).unwrap());
        c.set_drawings(vec![DrawingShape::new(Some(9), DrawingKind::Regression, vec![a, b])]);
        let placed = c.place(&c.drawings[0], false).unwrap();
        let f = placed.fit.expect("bars between its times");
        assert!((f[0].0 - 150.0).abs() < 1.0 && (f[1].0 - 450.0).abs() < 1.0, "from its first time to its second: {f:?}");
        // The bands either side of the line by the same distance on a linear scale.
        assert!(((f[2].1 - f[0].1) + (f[4].1 - f[0].1)).abs() < 0.5 && f[2].1 < f[0].1, "{f:?}");
        assert_eq!(c.drawing_at((f[0].0 + f[1].0) / 2.0, (f[0].1 + f[1].1) / 2.0), Some(9));
    }

    #[test]
    fn a_pitchfork_runs_its_median_through_the_middle_of_its_swings() {
        let mut c = chart();
        let pts = vec![c.anchor_at(100.0, 300.0).unwrap(), c.anchor_at(200.0, 150.0).unwrap(), c.anchor_at(250.0, 250.0).unwrap()];
        c.set_drawings(vec![DrawingShape::new(Some(3), DrawingKind::Pitchfork, pts)]);
        let placed = c.place(&c.drawings[0], false).unwrap();
        let (lines, band) = drawings::figure(&placed).unwrap();
        let (p, q) = lines[0];
        // The middle of the swings, (225, 200), sits on the median.
        let t = (225.0 - p.0) / (q.0 - p.0);
        assert!((p.1 + (q.1 - p.1) * t - 200.0).abs() < 1.0, "{lines:?}");
        assert!((q.0 - placed.plot.right()).abs() < 1.0, "out to the plot's edge");
        assert!(band.is_some());
    }

    #[test]
    fn a_price_in_billions_reads_as_trillions_on_the_axis_and_the_last_price() {
        let mut c = chart();
        // TOTAL's own size: 1,500 to 1,950 billion.
        c.set_candles(candles(500).into_iter().map(|k| Candle { open: k.open * 15.0, high: k.high * 15.0, low: k.low * 15.0, close: k.close * 15.0, ..k }).collect());
        assert!(!c.render(1_800_000_000_000).texts.iter().any(|t| t.text.ends_with('T')), "no unit until it is asked for");
        c.set_price_billions(true);
        let last = c.candles().last().unwrap().close;
        let texts = &c.render(1_800_000_000_000).texts;
        assert!(texts.iter().any(|t| t.text == format_billions(last, 0.0)), "the last price as {}", format_billions(last, 0.0));
        assert!(texts.iter().filter(|t| t.text.ends_with('T')).count() > 3, "the axis in trillions");
    }

    #[test]
    fn marks_are_caught_where_they_are_drawn_and_a_tag_reads_its_price() {
        let mut c = chart();
        let up = c.anchor_at(200.0, 300.0).unwrap();
        let tag = c.anchor_at(400.0, 200.0).unwrap();
        c.set_drawings(vec![DrawingShape::new(Some(1), DrawingKind::MarkUp, vec![up]), DrawingShape::new(Some(2), DrawingKind::PriceLabel, vec![tag])]);
        assert_eq!(c.drawing_at(200.0, 315.0), Some(1), "the arrow sits under its bar");
        assert_eq!(c.drawing_at(400.0, 188.0), Some(2), "the tag sits over its price");
        assert_eq!(c.drawing_at(300.0, 250.0), None);
        let price = format_price(tag.price, Some(c.precision()));
        assert!(c.render(0).texts.iter().any(|t| t.text == price), "{price} on the tag");
    }

    #[test]
    fn a_fib_extension_lays_its_move_off_from_its_third_point_and_time_zones_count_bars() {
        let mut c = chart();
        let pts = vec![c.anchor_at(100.0, 300.0).unwrap(), c.anchor_at(200.0, 200.0).unwrap(), c.anchor_at(250.0, 260.0).unwrap()];
        let mut ext = DrawingShape::new(Some(4), DrawingKind::FibExt, pts);
        ext.style = DrawingStyle::from_pairs([("levels", "1,1")]);
        let zones = DrawingShape::new(Some(5), DrawingKind::FibTime, vec![c.anchor_at(100.0, 400.0).unwrap(), c.anchor_at(120.0, 400.0).unwrap()]);
        c.set_drawings(vec![ext, zones]);
        // The 100% level: the first move's 100px rise, from the third point at 260.
        assert_eq!(c.drawing_at(300.0, 160.0), Some(4));
        assert_eq!(c.drawing_at(300.0, 200.0), None, "not at the move's own end");
        // Zones at 0, 1, 2, 3, 5, 8 spans: 100, 120, 140, 160, 200, 260.
        assert_eq!(c.drawing_at(260.0, 450.0), Some(5));
        assert_eq!(c.drawing_at(230.0, 450.0), None, "between the 5th and the 8th");
    }

    #[test]
    fn an_anchored_vwap_runs_from_its_bar_with_its_first_band_on() {
        let mut c = chart();
        let anchor = c.anchor_at(200.0, 300.0).unwrap();
        let mut wide = DrawingShape::new(Some(2), DrawingKind::AnchoredVwap, vec![anchor]);
        wide.style = DrawingStyle::from_pairs([("bands", "1,1|2,1|3,0"), ("bandMode", "pct"), ("source", "4")]);
        c.set_drawings(vec![DrawingShape::new(Some(1), DrawingKind::AnchoredVwap, vec![anchor]), wide]);
        let vwap = c.place(&c.drawings[0], false).unwrap();
        assert!(vwap.series.len() > 2 && (vwap.series[0].0 - 200.0).abs() < c.time.bar_spacing as f32, "from its bar: {:?}", vwap.series.first());
        assert_eq!(vwap.bands.len(), vwap.series.len());
        let last = vwap.bands.last().unwrap();
        assert!(last[0] <= vwap.series.last().unwrap().1 && last[1] >= vwap.series.last().unwrap().1, "the first band either side: {last:?}");
        assert!(last[2].is_nan() && last[4].is_nan(), "the others off");
        let wide = c.place(&c.drawings[1], false).unwrap();
        let (mid, row) = (wide.series.last().unwrap().1, wide.bands.last().unwrap());
        let one = c.panes[0].scale.price(f64::from(mid)) * 0.01;
        assert!((c.panes[0].scale.price(f64::from(row[0])) - c.panes[0].scale.price(f64::from(mid)) - one).abs() < one * 0.05, "a percent out");
        assert!(row[2] < row[0] && row[5].is_nan(), "the second wider, the third off: {row:?}");
    }

    #[test]
    fn a_profile_counts_its_rows_its_value_area_and_its_delta() {
        let mut c = chart();
        let (a, b) = (c.anchor_at(150.0, 300.0).unwrap(), c.anchor_at(450.0, 300.0).unwrap());
        let mut fine = DrawingShape::new(Some(3), DrawingKind::VolumeProfile, vec![a, b]);
        fine.style = DrawingStyle::from_pairs([("rows", "200"), ("volume", "delta"), ("valueArea", "50"), ("devPoc", "1")]);
        c.set_drawings(vec![DrawingShape::new(Some(2), DrawingKind::VolumeProfile, vec![a, b]), fine, DrawingShape::new(Some(4), DrawingKind::AnchoredProfile, vec![a])]);
        let profile = c.place(&c.drawings[0], false).unwrap().profile.unwrap();
        assert_eq!(profile.rows.len(), 24);
        let total = |r: &(f32, f32, f64, f64)| r.2 + r.3;
        assert!(profile.rows.iter().all(|r| total(r) <= total(&profile.rows[profile.poc]) + 1e-9), "the point of control is the busiest row");
        assert!(profile.va.0 <= profile.poc && profile.poc <= profile.va.1);
        assert!((profile.x0 - 150.0).abs() < 1.0 && (profile.x1 - 450.0).abs() < 1.0);
        assert!(profile.rows[0].0 < profile.rows[0].1 && profile.rows[1].1 <= profile.rows[0].1, "low rows first, each top above its bottom");
        assert!(profile.developing.is_empty(), "worked out only when drawn");
        let fine = c.place(&c.drawings[1], false).unwrap().profile.unwrap();
        assert_eq!(fine.rows.len(), 200, "thinner rows when asked for more");
        assert!(!fine.developing.is_empty());
        let (whole, va) = (fine.rows.iter().map(total).sum::<f64>(), fine.rows[fine.va.0..=fine.va.1].iter().map(total).sum::<f64>());
        assert!(va >= whole * 0.5 && va < whole * 0.9, "half the volume in the value area: {va} of {whole}");
        let anchored = c.place(&c.drawings[2], false).unwrap().profile.unwrap();
        assert!((anchored.x0 - 150.0).abs() < 1.0 && anchored.x1 > 450.0, "from its anchor to the newest bar");
        let theme = Theme::default();
        assert!(drawings::profile_tags(&c.place(&c.drawings[0], false).unwrap(), &theme).is_empty(), "a fixed range one keeps off it unless asked");
        let right = c.panes[0].plot.right();
        c.set_drawings(vec![c.drawings[2].clone()]);
        let tags = drawings::profile_tags(&c.place(&c.drawings[0], false).unwrap(), &theme);
        assert_eq!(tags.len(), 1, "its POC on the price scale");
        assert_eq!(c.drawing_at(right - 3.0, anchored.mid(anchored.poc)), Some(4), "its rows stand against the price scale");
    }

    #[test]
    fn a_bars_pattern_copies_its_range_to_its_third_point() {
        let mut c = chart();
        let pts = vec![c.anchor_at(150.0, 300.0).unwrap(), c.anchor_at(250.0, 300.0).unwrap(), c.anchor_at(400.0, 220.0).unwrap()];
        c.set_drawings(vec![DrawingShape::new(Some(7), DrawingKind::BarsPattern, pts.clone())]);
        let placed = c.place(&c.drawings[0], false).unwrap();
        let (la, lb) = (c.drawing_logical(&c.drawings[0], pts[0].time).unwrap(), c.drawing_logical(&c.drawings[0], pts[1].time).unwrap());
        assert_eq!(placed.series.len(), 2 * ((lb.round() - la.round()) as usize + 1), "a wick and a body for each bar in the range");
        assert!((placed.series[0].0 - placed.points[2].0).abs() < c.time.bar_spacing as f32, "the copy starts at the third point's bar");
        assert!((placed.series[1].1 - 220.0).abs() < 1.0, "its first bar opens at the third point's price: {:?}", placed.series[1]);
    }

    #[test]
    fn a_fills_arrow_sits_under_its_bar_whatever_its_price() {
        let mut c = chart();
        let at = c.anchor_at(300.0, 100.0).unwrap();
        let mut up = DrawingShape::new(Some(-5), DrawingKind::MarkUp, vec![at]);
        up.style = DrawingStyle::from_pairs([("atBar", "1")]);
        c.set_drawings(vec![up]);
        let placed = c.place(&c.drawings[0], false).unwrap();
        let bar = c.bar(c.drawing_logical(&c.drawings[0], at.time).unwrap().round() as usize).unwrap();
        assert!((placed.points[0].1 - (c.panes[0].scale.y(bar.low) as f32 + 4.0)).abs() < 0.5, "under the low: {:?}", placed.points[0]);
    }

    #[test]
    fn a_zone_has_eight_handles_and_a_side_moves_alone() {
        let mut c = chart();
        let a = c.anchor_at(200.0, 200.0).unwrap();
        let b = c.anchor_at(400.0, 300.0).unwrap();
        c.set_drawings(vec![DrawingShape::new(Some(6), DrawingKind::Rect, vec![a, b])]);
        c.set_selected(Some(6));
        let handles = drawings::handles(&c.place(&c.drawings[0], false).unwrap());
        assert_eq!(handles.len(), 8);
        assert!((handles[6].0 - 300.0).abs() < 1.0 && (handles[6].1 - 200.0).abs() < 1.0, "the top's middle: {handles:?}");
        // The top's middle, dragged up: the top moves, the sides stay.
        c.pointer_down(300.0, 200.0, 0);
        c.pointer_move(330.0, 150.0);
        c.pointer_up(330.0, 150.0);
        let placed = c.place(&c.drawings[0], false).unwrap();
        let (p, q) = (placed.points[0], placed.points[1]);
        assert!((p.1 - 150.0).abs() < 1.0 && (q.1 - 300.0).abs() < 1.0, "{p:?} {q:?}");
        assert!((p.0 - 200.0).abs() < 1.0 && (q.0 - 400.0).abs() < 1.0, "{p:?} {q:?}");
        // The bottom-left corner, dragged: the left side and the bottom.
        c.pointer_down(200.0, 300.0, 0);
        c.pointer_move(180.0, 340.0);
        c.pointer_up(180.0, 340.0);
        let placed = c.place(&c.drawings[0], false).unwrap();
        let (p, q) = (placed.points[0], placed.points[1]);
        assert!((p.0 - 180.0).abs() < 6.0 && (q.1 - 340.0).abs() < 1.0 && (p.1 - 150.0).abs() < 1.0, "{p:?} {q:?}");
    }

    #[test]
    fn a_channel_line_moves_by_its_middle_and_its_second_line_by_its_ends() {
        let mut c = chart();
        let a = c.anchor_at(200.0, 200.0).unwrap();
        let b = c.anchor_at(400.0, 150.0).unwrap();
        let third = c.anchor_at(300.0, 275.0).unwrap();
        c.set_drawings(vec![DrawingShape::new(Some(4), DrawingKind::Channel, vec![a, b, third])]);
        c.set_selected(Some(4));
        // The first line's middle, dragged down 20px: that line moves, the second stays.
        c.pointer_down(300.0, 175.0, 0);
        c.pointer_move(300.0, 195.0);
        c.pointer_up(300.0, 195.0);
        let placed = c.place(&c.drawings[0], false).unwrap();
        let handles = drawings::handles(&placed);
        assert!((handles[0].1 - 220.0).abs() < 1.0 && (handles[1].1 - 170.0).abs() < 1.0, "{handles:?}");
        assert!((handles[5].1 - 275.0).abs() < 1.0, "the second line stays: {handles:?}");
        // The second line's right end, dragged out to the right: the channel is longer, its slope the same.
        c.pointer_down(handles[3].0, handles[3].1, 0);
        c.pointer_move(450.0, handles[3].1);
        c.pointer_up(450.0, handles[3].1);
        let placed = c.place(&c.drawings[0], false).unwrap();
        let after = drawings::handles(&placed);
        let slope = |p: (f32, f32), q: (f32, f32)| (q.1 - p.1) / (q.0 - p.0);
        assert!((after[1].0 - handles[1].0 - 50.0).abs() < 6.0, "{after:?}");
        assert!((slope(after[0], after[1]) - slope(handles[0], handles[1])).abs() < 0.02, "{after:?}");
    }

    #[test]
    fn an_alert_line_is_found_under_the_pointer_and_dragged_to_a_new_price() {
        let mut c = chart();
        let level = c.anchor_at(300.0, 200.0).unwrap().price;
        c.set_alerts(vec![AlertLine::at(9, level)]);
        c.render(1_800_000_000_000);
        assert_eq!(c.alert_at(300.0, 202.0).map(|(id, _)| id), Some(9));
        assert_eq!(c.alert_at(300.0, 220.0), None);
        c.pointer_move(300.0, 200.0);
        assert_eq!(c.legend().alert.map(|(id, _)| id), Some(9), "the page is told which one is hovered");

        // Not picked yet, a drag that starts on it pans instead of moving it.
        c.pointer_down(300.0, 200.0, 0);
        c.pointer_move(300.0, 260.0);
        c.pointer_up(300.0, 260.0);
        assert!(!c.take_events().iter().any(|e| matches!(e, Event::AlertMoved { .. })), "a press that grazes the line leaves it be");
        let level_y = c.panes[0].scale.y(level) as f32;
        click(&mut c, 300.0, level_y);
        assert_eq!(c.selected_alert, Some(9), "a click picks it");

        c.pointer_down(300.0, level_y, 0);
        c.pointer_move(300.0, level_y + 60.0);
        // A refresh from the page mid-drag does not snap it back.
        c.set_alerts(vec![AlertLine::at(9, level)]);
        c.pointer_up(300.0, level_y + 60.0);
        let moved = c.take_events().into_iter().find_map(|e| match e {
            Event::AlertMoved { id: 9, price } => Some(price),
            _ => None,
        });
        let expected = c.anchor_at(300.0, level_y + 60.0).unwrap().price;
        assert!(moved.is_some_and(|p| (p - expected).abs() < 0.01 * expected.abs()), "{moved:?} vs {expected}");
        assert!(moved.unwrap() < level, "dragged down is lower");
        click(&mut c, 300.0, 40.0);
        assert_eq!(c.selected_alert, None, "a click elsewhere lets it go");
        let level_y = c.panes[0].scale.y(c.alerts[0].price) as f32;
        click(&mut c, 300.0, level_y);
        c.set_selected(None);
        assert_eq!(c.selected_alert, Some(9), "the page echoing no drawing picked does not let it go");
        assert!(c.key("Escape"));
        assert_eq!(c.selected_alert, None, "Escape does");
    }

    #[test]
    fn an_alert_is_dragged_by_its_badge_on_the_price_axis_too() {
        let mut c = chart();
        let level = c.anchor_at(300.0, 200.0).unwrap().price;
        c.set_alerts(vec![AlertLine::at(9, level)]);
        c.render(1_800_000_000_000);
        let axis_x = c.plot_width() + 10.0;
        assert_eq!(c.alert_handle_at(axis_x, 203.0).map(|(id, _)| id), Some(9), "the badge is a handle");
        assert_eq!(c.alert_handle_at(axis_x, 260.0), None, "the bare axis is not");

        // The first press on the badge picks the alert, the next moves it.
        c.pointer_down(axis_x, 200.0, 0);
        c.pointer_move(axis_x, 150.0);
        c.pointer_up(axis_x, 150.0);
        assert!(!c.take_events().iter().any(|e| matches!(e, Event::AlertMoved { .. })));
        assert_eq!(c.selected_alert, Some(9));
        c.pointer_down(axis_x, 200.0, 0);
        c.pointer_move(axis_x, 150.0);
        c.pointer_up(axis_x, 150.0);
        let moved = c.take_events().into_iter().find_map(|e| match e {
            Event::AlertMoved { id: 9, price } => Some(price),
            _ => None,
        });
        assert!(moved.is_some_and(|p| p > level), "dragged up is higher, not a price scale zoom: {moved:?}");
        assert!(c.auto_scale(), "the scale was not touched");
    }

    #[test]
    fn an_alert_line_is_drawn_in_its_own_style() {
        let mut c = chart();
        let level = c.anchor_at(300.0, 200.0).unwrap().price;
        let t = c.theme.clone();
        let count = |c: &mut Chart, color: Color| c.render(1_800_000_000_000).colors.chunks(4).filter(|p| *p == [color.r, color.g, color.b, color.a]).count();

        c.set_alerts(vec![AlertLine::at(9, level)]);
        assert!(count(&mut c, t.alert) > 0, "unstyled, in the theme's colour as before");

        let faint = Color::hex(0xf23645).with_alpha(0x60);
        c.set_alerts(vec![AlertLine { color: Some(faint), dash: Dash::Solid, width: 2.0, ..AlertLine::at(9, level) }]);
        assert!(count(&mut c, faint) > 0, "the line in its colour, at its opacity");
        assert!(count(&mut c, faint.with_alpha(255)) > 0, "its ring and badge in the colour whole, to be found and read");
        assert_eq!(count(&mut c, t.alert), 0, "and nothing left in the theme's");
    }

    #[test]
    fn a_finger_scaling_or_panning_past_an_alert_leaves_it_where_it_is() {
        let mut c = chart();
        let level = c.anchor_at(300.0, 200.0).unwrap().price;
        c.set_alerts(vec![AlertLine::at(9, level)]);
        c.render(1_800_000_000_000);
        c.set_touch(true);
        let axis_x = c.plot_width() + 10.0;

        // On its badge, the drag a phone scales prices with.
        c.pointer_down(axis_x, 200.0, 0);
        c.pointer_move(axis_x, 150.0);
        c.pointer_up(axis_x, 150.0);
        // And across its line, the drag that pans.
        c.pointer_down(300.0, 201.0, 0);
        c.pointer_move(300.0, 260.0);
        c.pointer_up(300.0, 260.0);
        assert!(!c.take_events().iter().any(|e| matches!(e, Event::AlertMoved { .. })), "neither moved the alert");
        assert!(!c.auto_scale(), "the axis drag scaled prices instead");

        // Held, the line is taken — from a little further than a pointer reaches.
        c.pointer_down(300.0, c.panes[0].scale.y(level) as f32 + 12.0, 0);
        c.pointer_hold(300.0, c.panes[0].scale.y(level) as f32 + 12.0);
        c.pointer_move(300.0, 100.0);
        c.pointer_up(300.0, 100.0);
        let moved = c.take_events().into_iter().find_map(|e| match e {
            Event::AlertMoved { id: 9, price } => Some(price),
            _ => None,
        });
        assert!(moved.is_some_and(|p| p > level), "{moved:?}");
    }

    #[test]
    fn a_fingertip_that_rolls_a_little_still_taps_a_point_down() {
        let mut c = chart();
        c.render(1_800_000_000_000);
        c.set_touch(true);
        c.set_tool(Some(DrawingKind::Trendline));
        // Each tap wobbles some nine pixels between touch and lift, as a thumb does.
        let tap = |c: &mut Chart, x: f32, y: f32| {
            c.pointer_down(x, y, 0);
            c.pointer_move(x + 6.0, y + 7.0);
            c.pointer_up(x + 6.0, y + 7.0);
        };
        tap(&mut c, 200.0, 200.0); // the crosshair
        tap(&mut c, 200.0, 200.0); // the first point
        c.pointer_down(100.0, 300.0, 0); // slid to aim the second
        c.pointer_move(160.0, 260.0);
        c.pointer_up(160.0, 260.0);
        tap(&mut c, 160.0, 260.0); // the second point
        // Read as a drag, the first tap alone drew a stub a few pixels long and put the tool down.
        let lines: Vec<_> = c.take_events().into_iter().filter_map(|e| match e {
            Event::DrawingCreated { kind: DrawingKind::Trendline, points, .. } => Some(points),
            _ => None,
        }).collect();
        assert_eq!(lines.len(), 1, "one line");
        let y = |p: &Anchor| c.panes[0].scale.y(p.price) as f32;
        assert!((y(&lines[0][1]) - y(&lines[0][0])).abs() > 30.0, "from the first point to the aimed second, not a stub");
    }

    #[test]
    fn drawings_go_in_a_study_pane_on_its_values() {
        let mut c = chart();
        c.set_studies("rsi:14");
        c.render(1_800_000_000_000);
        let (price, rsi) = (c.panes[0], c.panes[1]);
        assert_eq!(rsi.group, Group::Pct);
        let (top, bottom) = (rsi.plot.y + rsi.plot.h * 0.2, rsi.plot.y + rsi.plot.h * 0.8);

        // A line dragged across the RSI pane is the RSI pane's, on its own values.
        c.set_tool(Some(DrawingKind::Trendline));
        c.pointer_down(300.0, bottom, 0);
        c.pointer_move(360.0, (top + bottom) / 2.0);
        c.pointer_move(420.0, top);
        c.pointer_up(420.0, top);
        let Some(Event::DrawingCreated { kind: DrawingKind::Trendline, points, pane }) = c.take_events().into_iter().find(|e| matches!(e, Event::DrawingCreated { .. })) else { panic!("drawn") };
        assert_eq!(pane, Some(PaneKey::Study(Group::Pct)));
        let value = |y: f32| rsi.scale.price(f64::from(y));
        assert!((points[0].price - value(bottom)).abs() < 1e-6 && (points[1].price - value(top)).abs() < 1e-6, "its values, not prices");

        // Kept, it stands in that pane, is caught there and nowhere over the candles.
        let mut shape = DrawingShape::new(Some(7), DrawingKind::Trendline, points.clone());
        shape.style.set("pane", "pct");
        c.set_drawings(vec![shape]);
        c.render(1_800_000_000_000);
        let placed = c.place(&c.drawings[0], false).expect("placed");
        assert_eq!(placed.plot, rsi.plot);
        assert!((placed.points[0].1 - bottom).abs() < 0.5 && (placed.points[1].1 - top).abs() < 0.5);
        let middle = ((placed.points[0].0 + placed.points[1].0) / 2.0, (placed.points[0].1 + placed.points[1].1) / 2.0);
        assert_eq!(c.drawing_at(middle.0, middle.1), Some(7), "caught on its line");
        let over_candles = price.plot.y + price.plot.h / 2.0;
        assert_eq!(c.drawing_at(middle.0, over_candles), None);
        // A click there picks it, and its handle drags it within the pane.
        c.set_tool(None);
        c.pointer_down(middle.0, middle.1, 0);
        c.pointer_up(middle.0, middle.1);
        assert_eq!(c.selected, Some(7));

        // A brush likewise; a position, which is priced, is not placed there.
        c.set_tool(Some(DrawingKind::Brush));
        c.pointer_down(200.0, bottom, 0);
        for i in 1..20 {
            c.pointer_move(200.0 + i as f32 * 5.0, bottom - i as f32);
        }
        c.pointer_up(300.0, bottom - 20.0);
        assert!(c.take_events().iter().any(|e| matches!(e, Event::DrawingCreated { kind: DrawingKind::Brush, pane: Some(PaneKey::Study(Group::Pct)), .. })));
        c.set_tool(Some(DrawingKind::Long));
        c.pointer_down(300.0, bottom, 0);
        c.pointer_up(300.0, bottom);
        assert!(!c.take_events().iter().any(|e| matches!(e, Event::DrawingCreated { .. })));

        // The study gone, so is its drawing: it comes back with it.
        c.set_studies("");
        c.render(1_800_000_000_000);
        assert!(c.place(&c.drawings[0], false).is_none());
    }

    #[test]
    fn drawings_go_in_a_script_pane_kept_by_the_script() {
        let mut c = chart();
        let n = c.candles.len();
        // A line from 20 to 80 and back, in a pane of its own, after an overlay script.
        let values: Vec<f64> = (0..n).map(|i| 20.0 + 60.0 * ((i % 40) as f64 / 40.0)).collect();
        let own = "pane\t1\nplot\tline\t-\t15\t0\t0\t0\tRSI\n";
        c.set_formula("fx-over:1", "Over", "pane\t0\nplot\tline\t-\t15\t0\t0\t0\tA\n", &vec![100.0; n], false);
        c.set_formula("fx-tradoor.rsiribbon:14:2", "RSI Ribbon", own, &values, false);
        c.render(1_800_000_000_000);
        let index = c.panes.iter().position(|p| p.group == Group::Formula(1)).expect("its pane");
        let pane = c.panes[index];
        let (top, bottom) = (pane.plot.y + pane.plot.h * 0.2, pane.plot.y + pane.plot.h * 0.8);

        // A line drawn across it is the script's, on its values.
        c.set_tool(Some(DrawingKind::Trendline));
        c.pointer_down(300.0, bottom, 0);
        c.pointer_move(360.0, (top + bottom) / 2.0);
        c.pointer_move(420.0, top);
        c.pointer_up(420.0, top);
        let Some(Event::DrawingCreated { points, pane: key, .. }) = c.take_events().into_iter().find(|e| matches!(e, Event::DrawingCreated { .. })) else { panic!("drawn") };
        assert_eq!(key, Some(PaneKey::Script("fx-tradoor.rsiribbon".into())), "by the script, not its settings or place");
        assert!((points[0].price - pane.scale.price(f64::from(bottom))).abs() < 1e-6);
        // A horizontal line clicked there likewise.
        c.set_tool(Some(DrawingKind::Horizontal));
        click(&mut c, 500.0, top);
        assert!(c.take_events().iter().any(|e| matches!(e, Event::DrawingCreated { kind: DrawingKind::Horizontal, pane: Some(PaneKey::Script(k)), .. } if k == "fx-tradoor.rsiribbon")));

        // Kept, as the page saves it, it stands in that pane and is picked and dragged there.
        let mut shape = DrawingShape::new(Some(9), DrawingKind::Trendline, points.clone());
        shape.style.set("pane", key.as_ref().unwrap().as_str());
        c.set_drawings(vec![shape]);
        c.render(1_800_000_000_000);
        let placed = c.place(&c.drawings[0], false).expect("placed");
        assert_eq!(placed.plot, pane.plot);
        assert!((placed.points[0].1 - bottom).abs() < 0.5 && (placed.points[1].1 - top).abs() < 0.5);
        let middle = ((placed.points[0].0 + placed.points[1].0) / 2.0, (placed.points[0].1 + placed.points[1].1) / 2.0);
        c.set_tool(None);
        click(&mut c, middle.0, middle.1);
        assert_eq!(c.selected, Some(9), "picked on its line");
        c.take_events();
        c.pointer_down(middle.0, middle.1, 0);
        c.pointer_move(middle.0 + 20.0, middle.1 + 10.0);
        c.pointer_up(middle.0 + 20.0, middle.1 + 10.0);
        let Some(Event::DrawingChanged { id: 9, points: moved }) = c.take_events().into_iter().find(|e| matches!(e, Event::DrawingChanged { .. })) else { panic!("dragged") };
        let dv = pane.scale.price(f64::from(middle.1 + 10.0)) - pane.scale.price(f64::from(middle.1));
        assert!((moved[0].price - points[0].price - dv).abs() < 0.5, "moved on the pane's values");

        // The overlay gone and the script's settings changed: its pane moved among the scripts, the drawing with it.
        c.keep_formulas("fx-tradoor.rsiribbon:14:2");
        c.set_formula("fx-tradoor.rsiribbon:21:2", "RSI Ribbon", own, &values, false);
        c.keep_formulas("fx-tradoor.rsiribbon:21:2");
        c.render(1_800_000_000_000);
        let now = *c.panes.iter().find(|p| matches!(p.group, Group::Formula(_))).expect("its pane");
        assert_eq!(c.place(&c.drawings[0], false).expect("still placed").plot, now.plot);
        // The script removed, its drawing is hidden, not on the candles; back with it.
        c.keep_formulas("");
        c.render(1_800_000_000_000);
        assert!(c.place(&c.drawings[0], false).is_none());
        c.set_formula("fx-tradoor.rsiribbon:21:2", "RSI Ribbon", own, &values, false);
        c.render(1_800_000_000_000);
        assert!(c.place(&c.drawings[0], false).is_some());

        // The magnet holds to the script's value at the bar, not to a candle.
        let x = c.time.x(300.0) as f32;
        let at = c.panes.iter().position(|p| matches!(p.group, Group::Formula(_))).unwrap();
        let v = values[300];
        let y = c.panes[at].scale.y(v) as f32;
        c.set_magnet(Magnet::Weak);
        assert!((c.point_in(at, x, y + 3.0).unwrap().price - v).abs() < 1e-9, "held to the line");
        assert_ne!(c.point_in(at, x, y + 40.0).unwrap().price, v, "a weak magnet lets go further off");
        c.set_magnet(Magnet::Off);
        assert_ne!(c.point_in(at, x, y + 3.0).unwrap().price, v);

        // A tool that reads the candles is not drawn there, and says so.
        for tool in [DrawingKind::AnchoredVwap, DrawingKind::Long, DrawingKind::VolumeProfile] {
            c.set_tool(Some(tool));
            c.pointer_down(300.0, (top + bottom) / 2.0, 0);
            c.pointer_move(360.0, top);
            c.pointer_up(360.0, top);
            let events = c.take_events();
            assert!(events.contains(&Event::CandlesOnly(tool)), "{tool:?}");
            assert!(!events.iter().any(|e| matches!(e, Event::DrawingCreated { .. })), "{tool:?}");
        }
    }

    #[test]
    fn pane_keys_read_as_saved() {
        assert_eq!(PaneKey::parse("pct"), Some(PaneKey::Study(Group::Pct)));
        assert_eq!(PaneKey::parse("vol"), Some(PaneKey::Study(Group::Volume)));
        assert_eq!(PaneKey::parse("fx-tradoor.trendstrength"), Some(PaneKey::Script("fx-tradoor.trendstrength".into())));
        // An older drawing's `fx0` (a script's place, which moves) or `price` is the price pane's, as it was.
        for old in ["fx0", "price", "", "fx-", "fx-a b", "fx-<x>", "rsi"] {
            assert_eq!(PaneKey::parse(old), None, "{old}");
        }
        assert_eq!(PaneKey::parse(&format!("fx-{}", "a".repeat(drawings::PANE_KEY_MAX))), None, "bounded");
        let mut style = DrawingStyle::default();
        style.set("pane", "fx-abc123");
        assert_eq!(style.pane.as_ref().map(PaneKey::as_str), Some("fx-abc123"));
    }

    #[test]
    fn a_finger_sliding_the_chart_shows_no_crosshair_and_a_mouse_dragging_does() {
        for touch in [true, false] {
            let mut c = chart();
            c.render(1_800_000_000_000);
            c.set_touch(touch);
            let before = c.time.right_offset;
            c.pointer_down(400.0, 300.0, 0);
            for i in 1..=10 {
                c.pointer_move(400.0 + i as f32 * 12.0, 300.0);
            }
            assert_ne!(c.time.right_offset, before, "it pans");
            assert_eq!(c.crosshair.is_some(), !touch, "touch {touch}");
            c.pointer_up(520.0, 300.0);
        }
    }

    #[test]
    fn a_tap_pins_the_crosshair_a_finger_moves_it_and_a_tool_places_there() {
        let mut c = chart();
        c.render(1_800_000_000_000);
        c.set_touch(true);
        let tap = |c: &mut Chart, x: f32, y: f32| {
            c.pointer_down(x, y, 0);
            c.pointer_up(x, y);
            c.pointer_leave();
        };
        tap(&mut c, 300.0, 200.0);
        assert_eq!(c.crosshair, Some((300.0, 200.0)), "shown where tapped, and kept when the finger lifts");

        // A finger anywhere moves it by its motion; the chart does not pan.
        let before = c.time.right_offset;
        c.pointer_down(500.0, 300.0, 0);
        c.pointer_move(520.0, 290.0);
        c.pointer_move(540.0, 280.0);
        c.pointer_up(540.0, 280.0);
        c.pointer_leave();
        assert_eq!(c.crosshair, Some((340.0, 180.0)));
        assert_eq!(c.time.right_offset, before);

        tap(&mut c, 600.0, 300.0);
        assert_eq!(c.crosshair, None, "the next tap puts it away");

        // With a tool: the first tap shows it, a tap places an anchor where it stands, not under the finger.
        c.set_tool(Some(DrawingKind::Trendline));
        tap(&mut c, 300.0, 200.0);
        assert!(c.placed.is_empty() && c.crosshair == Some((300.0, 200.0)));
        tap(&mut c, 700.0, 350.0);
        let first = c.anchor_at(300.0, 200.0).unwrap();
        assert_eq!(c.placed, vec![first], "placed at the crosshair");
        c.pointer_down(700.0, 350.0, 0);
        c.pointer_move(760.0, 330.0);
        c.pointer_up(760.0, 330.0);
        tap(&mut c, 100.0, 100.0);
        let events = c.take_events();
        let Some(Event::DrawingCreated { points, .. }) = events.iter().find(|e| matches!(e, Event::DrawingCreated { .. })) else { panic!("{events:?}") };
        assert_eq!(points[1], c.anchor_at(360.0, 180.0).unwrap());

        // A drawing picked by a tap is put down by the next tap beside it, not pinned under the crosshair.
        let (a, b) = (c.anchor_at(300.0, 150.0).unwrap(), c.anchor_at(500.0, 250.0).unwrap());
        c.set_drawings(vec![DrawingShape::new(Some(9), DrawingKind::Trendline, vec![a, b])]);
        c.render(1_800_000_000_000);
        if c.crosshair.is_some() {
            tap(&mut c, 650.0, 380.0);
        }
        assert_eq!(c.crosshair, None, "the line drawn last left the crosshair up: a tap put it away");
        tap(&mut c, 400.0, 200.0);
        assert_eq!((c.selected, c.crosshair), (Some(9), None), "picked, no crosshair");
        tap(&mut c, 650.0, 380.0);
        assert_eq!((c.selected, c.crosshair), (None, None), "put down by a tap beside it");
        tap(&mut c, 650.0, 380.0);
        assert_eq!(c.crosshair, Some((650.0, 380.0)), "and the next tap shows the crosshair again");
        tap(&mut c, 650.0, 380.0);

        // A mouse again: no pinned crosshair.
        c.set_touch(false);
        c.pointer_leave();
        assert_eq!(c.crosshair, None);
    }

    #[test]
    fn a_held_finger_is_a_crosshair_and_with_a_tool_it_aims() {
        let mut c = chart();
        c.set_touch(true);
        let before = c.time.right_offset;
        c.pointer_down(400.0, 300.0, 0);
        c.pointer_hold(400.0, 300.0);
        c.pointer_move(250.0, 180.0);
        assert_eq!(c.time.right_offset, before, "a held finger does not pan");
        assert_eq!(c.crosshair, Some((250.0, 180.0)), "the crosshair goes with it");
        c.pointer_up(250.0, 180.0);
        assert_eq!(c.crosshair, Some((250.0, 180.0)), "and stays where it was let go, to be read");
        assert!(c.drawings.is_empty() && c.take_events().is_empty(), "with no tool, nothing is placed");

        c.set_tool(Some(DrawingKind::Trendline));
        let aim = |c: &mut Chart, from: (f32, f32), to: (f32, f32)| {
            c.pointer_down(from.0, from.1, 0);
            c.pointer_hold(from.0, from.1);
            c.pointer_move(to.0, to.1);
            c.pointer_up(to.0, to.1);
        };
        aim(&mut c, (300.0, 300.0), (320.0, 250.0));
        aim(&mut c, (500.0, 300.0), (540.0, 200.0));
        let points = c.take_events().into_iter().find_map(|e| match e {
            Event::DrawingCreated { kind: DrawingKind::Trendline, points, .. } => Some(points),
            _ => None,
        });
        let points = points.expect("two holds placed a trend line");
        let first = c.anchor_at(320.0, 250.0).unwrap();
        assert!((points[0].price - first.price).abs() < 1e-6 * first.price.abs(), "anchored where the finger was lifted, not where it went down");
    }

    #[test]
    fn the_legend_reads_the_price_under_the_pointer() {
        let mut c = chart();
        c.pointer_move(300.0, 150.0);
        let l = c.legend();
        let (y, price) = l.cursor.unwrap();
        assert_eq!(y, 150.0);
        assert!((price - c.anchor_at(300.0, 150.0).unwrap().price).abs() < 1e-6);
        assert!(l.axis_x > 900.0);
    }

    #[test]
    fn a_path_finishes_on_enter_and_the_brush_on_release() {
        let mut c = chart();
        c.set_tool(Some(DrawingKind::Path));
        for x in [200.0, 300.0, 400.0] {
            click(&mut c, x, 200.0);
        }
        assert!(c.key("Enter"));
        assert!(matches!(&c.take_events()[0], Event::DrawingCreated { kind: DrawingKind::Path, points, .. } if points.len() == 3));

        c.set_tool(Some(DrawingKind::Brush));
        c.pointer_down(100.0, 100.0, 0);
        for i in 1..20 {
            c.pointer_move(100.0 + i as f32 * 5.0, 100.0 + i as f32);
        }
        c.pointer_up(200.0, 120.0);
        // A straight stroke is kept as its two ends, where the hand put them.
        let (start, end) = (c.anchor_in(0, 100.0, 100.0).unwrap(), c.anchor_in(0, 195.0, 119.0).unwrap());
        assert!(matches!(&c.take_events()[0], Event::DrawingCreated { kind: DrawingKind::Brush, points, .. } if points == &vec![start, end]), "kept as its ends");
    }

    #[test]
    fn a_brush_stroke_is_drawn_smooth_unless_turned_off() {
        let mut c = chart();
        c.set_tool(Some(DrawingKind::Brush));
        // A level stroke, the hand 1.5px above and below it by turns.
        let at = |i: usize| (100.0 + i as f32 * 4.0, 150.0 + if i % 2 == 0 { 1.5 } else { -1.5 });
        c.pointer_down(at(0).0, at(0).1, 0);
        for i in 1..60 {
            c.pointer_move(at(i).0, at(i).1);
        }
        c.pointer_up(at(59).0, at(59).1);
        let Event::DrawingCreated { points, .. } = c.take_events().remove(0) else { panic!("no stroke") };
        let mut shape = DrawingShape { id: Some(1), kind: DrawingKind::Brush, points, label: None, style: DrawingStyle::from_pairs([("color", "#ff00ff")]), timeframe: None };
        let mut drawn = |shape: &DrawingShape| {
            c.set_drawings(vec![shape.clone()]);
            let f = c.render(0);
            f.positions.chunks(2).zip(f.colors.chunks(4)).filter(|(_, k)| k == &[255, 0, 255, 255]).map(|(p, _)| (p[0], p[1])).collect::<Vec<_>>()
        };
        let smooth = drawn(&shape);
        shape.style.smooth = Some(false);
        let raw = drawn(&shape);
        assert!(!smooth.is_empty() && !raw.is_empty());
        // Away from its ends: raw, its edges zig-zag with the hand; smooth, they run level, half its width off.
        let off = |pts: &[(f32, f32)]| pts.iter().filter(|p| p.0 > 120.0 && p.0 < 320.0).map(|p| (p.1 - 150.0).abs()).fold(0.0f32, f32::max);
        assert!(off(&smooth) < 1.4 && off(&raw) > 2.2, "smooth strays {} from its middle, raw {}", off(&smooth), off(&raw));
    }

    #[test]
    fn a_brush_stroke_is_kept_thinned_to_its_shape() {
        let mut c = chart();
        c.set_tool(Some(DrawingKind::Brush));
        let at = |i: usize| (100.0 + i as f32 * 4.0, 150.0 + 30.0 * (i as f32 / 6.0).sin() + if i % 2 == 0 { 0.3 } else { -0.3 });
        c.pointer_down(at(0).0, at(0).1, 0);
        let mut drawn = vec![c.anchor_in(0, at(0).0, at(0).1).unwrap()];
        for i in 1..80 {
            c.pointer_move(at(i).0, at(i).1);
            drawn.push(c.anchor_in(0, at(i).0, at(i).1).unwrap());
        }
        c.pointer_up(at(79).0, at(79).1);
        let Event::DrawingCreated { kind: DrawingKind::Brush, points, .. } = &c.take_events()[0] else { panic!("no stroke") };
        assert!(points.len() > 8 && points.len() < 60, "{} of 80 kept", points.len());
        assert_eq!((points[0], *points.last().unwrap()), (drawn[0], drawn[79]), "its ends kept");
        // Each kept point is one the hand put down, exactly.
        assert!(points.iter().all(|p| drawn.contains(p)));
    }

    #[test]
    fn the_footprint_cell_under_the_pointer_is_the_one_the_price_falls_in() {
        let mut c = chart();
        // A recent bar: turned on, the footprint widens the bars and keeps the newest in view.
        let i = c.candles().len() - 3;
        let bar = c.candles()[i];
        // Levels on the grid, as the server records them: whole multiples of a row.
        let base = (bar.low / 0.5).floor() * 0.5;
        let levels = vec![(base, 1.0, 2.0), (base + 0.5, 3.0, 0.5), (base + 1.0, 0.25, 4.0)];
        // Rows as the reader set them, half a dollar each, so the test knows where they are.
        c.set_footprint(vec![footprint::Bar { time: bar.open_time, levels, ..Default::default() }], 0.5, false);
        c.set_footprint_options("delta;1;0;1");
        c.render(1_800_000_000_000);
        assert_eq!(c.footprint_at(10.0, 10.0), None, "nothing is drawn until the style is chosen");

        c.set_footprint_shown(true);
        c.render(1_800_000_000_000);
        assert!(c.time.bar_spacing >= footprint::READABLE_SPACING - 0.01, "the bars widened to where a cell can be read: {}", c.time.bar_spacing);
        let pane = c.panes[0];
        let x = c.time.x(i as f64) as f32;
        // The middle of the lowest row, and the middle of the one above it.
        let low = pane.scale.y(base + 0.25) as f32;
        let up = pane.scale.y(base + 0.75) as f32;
        assert_eq!(c.footprint_at(x, low).map(|cell| (cell.buy, cell.sell)), Some((1.0, 2.0)));
        assert_eq!(c.footprint_at(x, up).map(|cell| (cell.buy, cell.sell)), Some((3.0, 0.5)));
        assert_eq!(c.footprint_at(x - 400.0, low), None, "and a bar away from it is not it");
    }

    #[test]
    fn fitted_footprint_rows_join_as_the_chart_zooms_out() {
        let mut c = chart();
        let bar = c.candles()[400];
        let levels: Vec<(f64, f64, f64)> = (0..40).map(|i| (bar.low + f64::from(i) * 0.01, 1.0, 1.0)).collect();
        c.set_footprint(vec![footprint::Bar { time: bar.open_time, levels, ..Default::default() }], 0.01, true);
        c.set_footprint_shown(true);
        c.render(1_800_000_000_000);
        let pane = c.panes[0];
        let step = c.footprint_step(&pane);
        let middle = pane.scale.price(f64::from(pane.plot.y + pane.plot.h / 2.0));
        let tall = (pane.scale.y(middle) - pane.scale.y(middle + step)).abs();
        assert!(tall >= 16.0, "a row stands tall enough for its number: {tall}px for {step}");
        let finer = step / 2.0;
        assert!(step <= 0.01 || (pane.scale.y(middle) - pane.scale.y(middle + finer)).abs() < 16.0 * 1.01, "and is the finest round grouping that does");
    }

    #[test]
    fn a_minute_that_ran_hard_is_marked_where_it_traded_and_found_under_the_pointer() {
        let mut c = chart();
        let bar = c.candles()[400];
        let (green, red) = (FlowMark { at: bar.open_time, price: bar.close, usd: 5_000_000.0 }, FlowMark { at: c.candles()[402].open_time, price: c.candles()[402].close, usd: -1_000_000.0 });
        c.set_flow(vec![green, red]);
        let t = c.theme.clone();
        let painted_now = |c: &mut Chart| {
            let frame = c.render(1_800_000_000_000).clone();
            move |color: Color| frame.colors.chunks(4).filter(|p| *p == [color.r, color.g, color.b, color.a]).count()
        };
        assert_eq!(painted_now(&mut c)(t.bull.with_alpha(115)), 0, "nothing is marked until the study is added");
        assert_eq!(c.flow_at(0.0, 0.0), None, "and nothing is found under the pointer either");

        c.set_studies("flow");
        let painted = painted_now(&mut c);
        assert!(painted(t.bull.with_alpha(115)) > 0, "the buyers' minute is green");
        assert!(painted(t.bear.with_alpha(115)) > 0, "the sellers' minute is red");
        assert!(painted(t.bull.with_alpha(235)) > 0, "with an edge that reads against the candles");

        // The bigger flow draws the bigger dot, and the pointer finds it.
        let pane = c.panes[0];
        let (x, y) = c.flow_xy(&green, &pane).unwrap();
        assert!(c.flow_radius(&green) > c.flow_radius(&red));
        assert_eq!(c.flow_radius(&red), FLOW_MIN_RADIUS, "the smallest is drawn smallest");
        assert_eq!(c.flow_radius(&green), 8.5, "five times it: two doublings and a quarter of the third");
        c.set_flow(vec![green, red, FlowMark { usd: 40_000_000.0, ..green }]);
        assert_eq!(c.flow_radius(&FlowMark { usd: 40_000_000.0, ..green }), FLOW_MAX_RADIUS, "past three doublings it grows no more");
        c.set_flow(vec![green, red]);
        assert_eq!(c.flow_at(x + 1.0, y + 1.0).map(|(i, _, _)| i), Some(0));
        assert_eq!(c.flow_at(x, y + 40.0), None, "nowhere near it");
        c.pointer_move(x, y);
        assert_eq!(c.legend().flow.map(|(i, _, _)| i), Some(0), "the page is told which one is hovered");
        assert!(painted(t.bull.with_alpha(200)) == 0, "and it brightens only once drawn again");
        assert!(c.render(1_800_000_000_000).colors.chunks(4).any(|p| *p == [t.bull.r, t.bull.g, t.bull.b, 200]));
    }

    #[test]
    fn the_market_just_left_is_held_dimmed_while_the_next_one_loads() {
        let mut c = chart();
        let bright = c.render(1_800_000_000_000).clone();
        c.set_loading(true);
        let dim = c.render(1_800_000_000_000).clone();
        assert!(dim.positions.len() > bright.positions.len(), "the candles are still drawn, with a veil over them");
        let scrim = c.theme.background.with_alpha(170);
        assert!(dim.colors.chunks(4).any(|p| *p == [scrim.r, scrim.g, scrim.b, scrim.a]), "the veil is the background, half there");
        assert!(dim.texts.iter().any(|t| t.text == "Loading…"));

        c.set_loading(false);
        assert_eq!(c.render(1_800_000_000_000).positions.len(), bright.positions.len(), "and lifts when the candles land");
    }

    #[test]
    fn the_logo_stands_bottom_left_of_the_price_pane_where_the_page_draws_it() {
        let mut c = chart();
        c.set_page_mark(true);
        c.render(1_800_000_000_000);
        let price = c.panes[0].plot;
        let (x, y, _, _) = c.legend().mark.expect("the page is told where");
        assert_eq!((x, y), (c.page_x(price.x + 12.0), price.bottom() - 12.0 - MARK));
        c.set_page_mark(false);
        c.render(1_800_000_000_000);
        assert_eq!(c.legend().mark, None, "not where the page does not draw it");
    }

    #[test]
    fn events_stand_on_their_bars_at_the_foot_and_stack() {
        let mut c = chart();
        c.render(1_800_000_000_000);
        let held: Vec<i64> = c.candles().iter().map(|k| k.open_time).collect();
        let (a, b) = (held[held.len() - 6], held[held.len() - 5]);
        c.set_events(vec![EventMark { at: a, kind: 1 }, EventMark { at: a + 1, kind: 2 }, EventMark { at: b, kind: 0 }, EventMark { at: 0, kind: 3 }]);
        c.render(1_800_000_000_000);
        let pane = &c.panes[0];
        let places = c.event_places(pane);
        assert_eq!(places.len(), 3, "not the one before every bar");
        assert_eq!(places[0].1, places[1].1, "two of a bar on one x");
        assert!(places[1].2 < places[0].2, "the second above the first");
        assert!(places[2].1 > places[0].1 && places[2].2 == places[0].2, "the next bar's at the foot again");
        let (_, x, y) = places[2];
        c.pointer_move(x, y);
        assert_eq!(c.legend().event.map(|(i, _, _)| i), Some(2), "the page is told which one is under the pointer");
    }

    /// Daily bars from Mon 14 Sep 2026, a slow climb.
    fn daily_chart(bars: i64) -> (Chart, i64) {
        let day0 = 1_789_344_000_000;
        let mut c = Chart::new(ChartTimeframe::D1);
        c.resize(1000.0, 600.0, 1.0);
        c.set_candles((0..bars).map(|k| { let p = 100.0 + k as f64 * 0.2; Candle { open_time: day0 + k * DAY, open: p, high: p + 2.0, low: p - 2.0, close: p + 1.0, volume: 1.0, quote_volume: None, taker_buy: None } }).collect());
        c.render(day0 + bars * DAY);
        (c, day0)
    }

    /// A fill at 10:00 IST of the `day`th bar.
    fn traded(day0: i64, day: i64, buy: bool, paper: bool) -> TradeFill {
        TradeFill { at: day0 + day * DAY + 16_200_000, dated: false, buy, paper, qty: 50.0, price: 100.0 + day as f64, order: (day * 4) as u32 + u32::from(buy) }
    }

    #[test]
    fn trades_are_round_tags_under_a_buy_and_over_a_sale_paper_in_outline_and_told_on_hover() {
        let (mut c, day0) = daily_chart(60);
        let now = day0 + 60 * DAY;
        c.set_trades(vec![traded(day0, 30, true, false), traded(day0, 30, false, false), traded(day0, 50, true, true)], TradeStyle::default());
        let f = c.render(now).clone();
        let words: Vec<&str> = f.texts.iter().filter(|t| t.text == "B" || t.text == "S").map(|t| t.text.as_str()).collect();
        assert_eq!(words, ["B", "S", "B"]);
        let marks = c.bar_marks(&c.panes[0]);
        let price = &c.panes[0];
        let y = |v: f64| price.scale.y(v) as f32;
        let bar = c.bar(30).unwrap();
        assert!(marks[0].y - marks[0].h / 2.0 > y(bar.low) && marks[1].y + marks[1].h / 2.0 < y(bar.high), "the buy under its candle, the sale over it");
        assert_eq!((marks[0].x, marks[0].color, marks[1].color), (c.time.x(30.0) as f32, c.theme.bull, c.theme.bear));
        // Paper: its words in the colour, not on it.
        let of = |i: usize| f.texts.iter().filter(|t| t.text == "B").nth(i).unwrap().color;
        assert_eq!((of(0), of(1)), (c.theme.bull.letter_ink(), c.theme.bull.readable_on(c.theme.background)));
        // Hovered: when and at what price, never how much; and paper said to be paper.
        let (real, paper) = ((marks[0].x, marks[0].y), (marks[2].x, marks[2].y));
        c.pointer_move(real.0, real.1);
        let texts = |c: &mut Chart| c.render(now).texts.iter().map(|t| t.text.clone()).collect::<Vec<_>>();
        let said = texts(&mut c);
        assert!(said.contains(&"14 Oct 2026, 10:00 IST".to_string()) && said.contains(&"Price 130.00".to_string()) && !said.iter().any(|t| t.contains("Quantity")), "{said:?}");
        c.pointer_move(paper.0, paper.1);
        assert!(texts(&mut c).contains(&"Paper buy (not real)".to_string()));
        // The reader's colours, and the figures asked for.
        let green = Color::hex(0x00c853);
        c.set_trades(vec![traded(day0, 30, true, false)], TradeStyle { price: true, qty: true, buy: Some(green), ..TradeStyle::default() });
        c.pointer_leave();
        assert!(texts(&mut c).contains(&"50 @ 130.00".to_string()));
        assert_eq!(c.bar_marks(&c.panes[0])[0].color, green);
        c.set_trades(Vec::new(), TradeStyle::default());
        assert!(!texts(&mut c).iter().any(|t| t == "B" || t.contains('@')), "off: none");
    }

    #[test]
    fn crowded_trades_drop_their_figures_before_they_touch() {
        let (mut c, day0) = daily_chart(400);
        let now = day0 + 400 * DAY;
        // A buy each second day of two months, and one alone much earlier.
        let fills: Vec<TradeFill> = std::iter::once(300).chain((340..400).step_by(2)).map(|d| traded(day0, d, true, false)).collect();
        c.set_trades(fills, TradeStyle { price: true, ..TradeStyle::default() });
        let look = |c: &Chart| c.bar_marks(&c.panes[0]).iter().filter_map(|m| m.trade.as_ref().map(|k| (m.x, m.w, k.words))).collect::<Vec<_>>();
        c.set_view(40.0, 2.0);
        c.render(now);
        assert!(look(&c).iter().all(|k| k.2) && look(&c).len() > 5, "zoomed in: figures");
        c.set_view(6.0, 2.0);
        c.render(now);
        let far = look(&c);
        assert_eq!((far[0].2, far[1..].iter().any(|k| k.2)), (true, false), "crowded ones are tags alone, the one by itself keeps its price");
        for w in far.windows(2) {
            assert!(!w[0].2 || !w[1].2 || w[1].0 - w[0].0 > (w[0].1 + w[1].1) / 2.0, "no two labels touch");
        }
        // Side by side, closer than half a tag: the letter of the uppermost alone.
        c.set_trades((340..344).map(|d| traded(day0, d, true, false)).collect(), TradeStyle::default());
        assert_eq!(c.render(now).texts.iter().filter(|t| t.text == "B").count(), 1);
        // Arrows alone, asked for.
        c.set_trades(vec![traded(day0, 300, true, false)], TradeStyle { arrows: true, ..TradeStyle::default() });
        c.render(now);
        assert!(c.bar_marks(&c.panes[0])[0].trade.as_ref().is_some_and(|k| k.letter.is_none()));
    }

    #[test]
    fn a_trade_keeps_off_the_event_discs_and_inside_the_pane() {
        let (mut c, day0) = daily_chart(60);
        let now = day0 + 60 * DAY;
        c.set_styles("chart/marginBottom=0;chart/marginTop=0");
        c.set_events(vec![EventMark { at: day0, kind: 2 }, EventMark { at: day0, kind: 4 }]);
        c.set_trades(vec![traded(day0, 0, true, false), traded(day0, 59, false, false)], TradeStyle::default());
        c.set_view(14.0, 2.0);
        c.render(now);
        let price = &c.panes[0];
        let marks = c.bar_marks(price);
        let disc = c.event_places(price).into_iter().map(|(_, _, y)| y - EVENT_R).fold(f32::MAX, f32::min);
        assert!(marks[0].y + marks[0].h / 2.0 <= disc, "above the lowest candle's discs");
        assert!(marks[1].y - marks[1].h / 2.0 >= price.plot.y, "inside the pane");
    }

    #[test]
    fn a_trade_waits_for_its_forming_bar() {
        let (mut c, day0) = daily_chart(20);
        c.set_trades(vec![traded(day0, 20, true, false)], TradeStyle::default());
        c.render(day0 + 20 * DAY);
        assert!(c.bar_marks(&c.panes[0]).is_empty());
        c.set_live(Some(LiveBar { open_time: day0 + 20 * DAY, open: 104.0, high: 105.0, low: 103.0, close: 104.0, volume: 1.0, closed: false }));
        c.render(day0 + 20 * DAY);
        assert_eq!(c.bar_marks(&c.panes[0]).len(), 1);
    }

    #[test]
    fn a_days_event_stands_on_that_days_first_bar_of_an_indian_session() {
        // Three NSE sessions of 15m bars, 09:15 to 15:30 IST (03:45 to 10:00 UTC), Mon 14 to Wed 16 Sep 2026.
        let day0 = 1_789_344_000_000; // 2026-09-14T00:00Z
        let mut bars = Vec::new();
        for d in 0..3 {
            for k in 0..25 {
                let t = day0 + d * DAY + 13_500_000 + k * 900_000;
                bars.push(Candle { open_time: t, open: 100.0, high: 101.0, low: 99.0, close: 100.0, volume: 1.0, quote_volume: None, taker_buy: None });
            }
        }
        let mut c = Chart::new(ChartTimeframe::parse("15m").unwrap());
        c.resize(1000.0, 600.0, 1.0);
        c.set_session_anchor(13_500_000);
        c.set_session_len(22_500_000);
        c.set_candles(bars.clone());
        c.render(day0 + 3 * DAY);
        // Results on Tuesday, Thursday's meeting to come, and the 19th's, two sessions past the room ahead.
        c.set_events(vec![EventMark { at: day0 + DAY, kind: 2 }, EventMark { at: day0 + 3 * DAY, kind: 3 }, EventMark { at: day0 + 5 * DAY, kind: 3 }]);
        c.render(day0 + 3 * DAY);
        let places = c.event_places(&c.panes[0]);
        let x_of = |i: usize| c.time.x(i as f64) as f32;
        assert_eq!(places[0].1, x_of(25), "Tuesday's 09:15 bar, not Monday's 15:15");
        assert_eq!((places.len(), places[1].1), (2, x_of(75)), "a day to come on its first slot, never on the newest bar");
        // On daily bars, the day's own bar.
        let mut d = Chart::new(ChartTimeframe::parse("1d").unwrap());
        d.resize(1000.0, 600.0, 1.0);
        d.set_candles((0..3).map(|k| Candle { open_time: day0 + k * DAY, ..bars[0] }).collect());
        d.set_events(vec![EventMark { at: day0 + DAY, kind: 2 }]);
        d.render(day0 + 3 * DAY);
        assert_eq!(d.event_places(&d.panes[0])[0].1, d.time.x(1.0) as f32);
    }

    #[test]
    fn a_stocks_one_and_five_day_ranges_are_its_trading_days() {
        let day0 = 1_789_344_000_000; // Monday 2026-09-14T00:00Z
        // Mon to Fri and the next Monday: six sessions of 75 five-minute bars.
        let days = [0, 1, 2, 3, 4, 7];
        let bars: Vec<Candle> = days
            .iter()
            .flat_map(|d| (0..75).map(move |k| Candle { open_time: day0 + d * DAY + 13_500_000 + k * 300_000, open: 1.0, high: 2.0, low: 0.5, close: 1.5, volume: 1.0, quote_volume: None, taker_buy: None }))
            .collect();
        let shown = |anchored: bool, days: f64| {
            let mut c = Chart::new(ChartTimeframe::parse("5m").unwrap());
            c.resize(1000.0, 600.0, 1.0);
            if anchored {
                c.set_session_anchor(13_500_000);
                c.set_session_len(22_500_000);
            }
            c.set_candles(bars.clone());
            c.range_bars(Some(days))
        };
        assert_eq!(shown(true, 1.0), 75, "today's session alone");
        assert_eq!(shown(true, 5.0), 375, "five sessions over the weekend");
        assert_eq!(shown(false, 5.0), 3 * 75 + 1, "a market with no session: five calendar days, three sessions");
    }

    #[test]
    fn an_indian_markets_countdown_runs_to_the_bell_and_stops_while_it_is_shut() {
        let day0 = 1_789_344_000_000; // Monday 2026-09-14T00:00Z
        let open = day0 + 13_500_000; // 09:15 IST
        let len = 22_500_000; // to 15:30 IST
        let mut c = Chart::new(ChartTimeframe::parse("1d").unwrap());
        c.set_session_anchor(13_500_000);
        assert_eq!(c.countdown_end(open + HOUR), Some(day0 + DAY), "no session told: the day's end as before");
        c.set_session_len(len);
        assert_eq!(c.countdown_end(open + HOUR), Some(open + len), "a daily bar closes at 15:30");
        assert_eq!(c.countdown_end(open + len + 1), None, "after the bell nothing counts down");
        assert_eq!(c.countdown_end(open - 1), None, "nor before the open");
        assert_eq!(c.countdown_end(open + 5 * DAY + HOUR), None, "nor on a Saturday");
        let mut h = Chart::new(ChartTimeframe::parse("1h").unwrap());
        h.set_session_anchor(13_500_000);
        h.set_session_len(len);
        assert_eq!(h.countdown_end(open + HOUR / 2), Some(open + HOUR), "an hour inside the session as before");
        assert_eq!(h.countdown_end(open + 6 * HOUR + 1), Some(open + len), "the last hour ends at the bell, not at 16:15");
        let mut w = Chart::new(ChartTimeframe::parse("1w").unwrap());
        w.set_session_anchor(13_500_000);
        w.set_session_len(len);
        assert_eq!(w.countdown_end(open + HOUR), Some(open + 4 * DAY + len), "a week ends with Friday's bell");
    }

    #[test]
    fn stoch_rsi_parts_from_rsi_into_a_pane_of_its_own_and_back() {
        let mut c = chart();
        c.set_studies("rsi:14,stochrsi:14:14:3:3");
        c.render(1_800_000_000_000);
        assert_eq!(c.panes.iter().map(|p| p.group).collect::<Vec<_>>(), [Group::Price, Group::Pct]);
        c.set_pct_apart(true);
        c.render(1_800_000_000_000);
        assert_eq!(c.panes.iter().map(|p| p.group).collect::<Vec<_>>(), [Group::Price, Group::Pct, Group::Stoch]);
        let meta = c.studies_meta();
        assert_eq!(meta.iter().map(|m| m.group).collect::<Vec<_>>(), ["pct", "stoch"], "the page lists each in its own pane");
        let panes = c.legend().panes;
        assert_eq!(panes.iter().map(|p| p.0).collect::<Vec<_>>(), ["price", "pct", "stoch"]);
        assert!(panes[1].1 < panes[2].1, "each pane's top, in order down the chart");
        assert_eq!(c.pane_extent(Group::Stoch, 0, 10), (0.0, 100.0), "on the same scale as RSI's");
        c.set_pct_apart(false);
        c.render(1_800_000_000_000);
        assert_eq!(c.panes.len(), 2);
    }

    #[test]
    fn a_pane_can_stand_above_the_price_pane_and_its_line_still_drags() {
        let mut c = chart();
        c.set_studies("rsi:14");
        c.set_pane_weights("pct:1,price:3");
        c.render(1_800_000_000_000);
        assert_eq!(c.panes[0].group, Group::Price, "the price pane stays first in the list");
        assert_eq!(c.panes[1].plot.y, 0.0, "RSI on top");
        assert_eq!(c.panes[0].plot.y, c.panes[1].plot.bottom());
        assert_eq!(c.legend().panes.iter().map(|p| p.0).collect::<Vec<_>>(), ["pct", "price"]);
        assert!(c.pane_weights().starts_with("pct:"), "saved in the screen's order");
        let (y, before) = (c.panes[0].plot.y, c.panes[1].plot.h);
        c.pointer_down(300.0, y, 0);
        c.pointer_move(300.0, y + 30.0);
        c.pointer_up(300.0, y + 30.0);
        c.render(1_800_000_000_000);
        assert!((c.panes[1].plot.h - (before + 30.0)).abs() < 2.0, "RSI grew down into the price pane");
    }

    #[test]
    fn a_pane_weighed_at_nothing_has_no_height_and_another_fills_the_chart() {
        let mut c = chart();
        c.set_studies("rsi:14");
        c.set_pane_weights("price:0,pct:50");
        c.render(1_800_000_000_000);
        assert_eq!(c.panes[0].plot.h, 0.0, "the price pane folded away");
        assert_eq!(c.panes[1].plot.h, c.time_axis_top(), "RSI the whole chart");
        c.set_pane_weights("price:3,pct:1");
        c.render(1_800_000_000_000);
        assert!(c.panes[0].plot.h > c.panes[1].plot.h, "back as it was");
    }

    #[test]
    fn the_price_pane_maximized_hides_the_lower_panes_but_their_studies_keep_running() {
        let mut c = chart();
        c.set_studies("rsi:14,macd:12:26:9");
        c.set_pane_weights("price:50,pct:0,macd:0");
        c.render(1_800_000_000_000);
        assert_eq!(c.panes[0].plot.h, c.time_axis_top(), "the candles fill the chart");
        assert!(c.panes[1..].iter().filter(|p| !p.over).all(|p| p.plot.h == 0.0), "RSI and MACD have no height");
        let legend = c.legend();
        assert!(legend.values.iter().any(|(id, _)| id == "rsi:14:rsi"), "RSI still computed, its value there for the legend");
        assert!(legend.values.iter().any(|(id, _)| id.starts_with("macd:")), "MACD too");
        c.set_pane_weights("price:3,pct:1,macd:1");
        c.render(1_800_000_000_000);
        assert!(c.panes.iter().all(|p| p.plot.h > 0.0), "restored: every pane back");
    }

    #[test]
    fn studies_open_their_own_panes() {
        let mut c = chart();
        c.set_studies("rsi:14,stochrsi,macd,ema:50");
        c.render(1_800_000_000_000);
        assert_eq!(c.panes.iter().map(|p| p.group).collect::<Vec<_>>(), [Group::Price, Group::Pct, Group::Macd]);
        let meta = c.studies_meta();
        assert_eq!(meta.len(), 4);
        assert_eq!(meta[2].lines.len(), 3);
        c.set_hidden("macd:12:26:9");
        c.render(1_800_000_000_000);
        assert_eq!(c.panes.len(), 2);
        assert!(c.legend().values.iter().any(|(id, _)| id == "rsi:14:rsi"));
    }

    #[test]
    fn scrolling_back_asks_for_history_once() {
        let mut c = chart();
        assert!(c.take_events().is_empty());
        c.time.pan(1e9);
        c.render(1_800_000_000_000);
        c.render(1_800_000_000_000);
        let asks = c.take_events().into_iter().filter(|e| matches!(e, Event::NeedHistory { .. })).count();
        assert_eq!(asks, 1);
    }

    #[test]
    fn log_scale_and_live_bar() {
        let mut c = chart();
        c.set_log_scale(true);
        let last = *c.candles().last().unwrap();
        c.set_live(Some(LiveBar { open_time: last.open_time + HOUR, open: 120.0, high: 125.0, low: 119.0, close: 124.0, volume: 3.0, closed: false }));
        let frame = c.render(1_800_000_000_000);
        assert!(frame.vertex_count() > 0);
        assert!(c.panes[0].scale.y(125.0) < c.panes[0].scale.y(119.0));
        assert_eq!(c.legend().index, Some(500));
        c.set_live(Some(LiveBar { open_time: last.open_time, open: 1.0, high: 1.0, low: 1.0, close: 1.0, volume: 1.0, closed: false }));
        assert!(c.live.is_none(), "a bar that is already stored is not forming");
    }

    #[test]
    fn cvd_runs_to_the_forming_bar_in_its_own_pane_and_each_tick_moves_its_candle() {
        const T: i64 = 1_800_000_000_000;
        let mut c = chart();
        c.set_studies("volumedelta,cvd:0:1:5");
        c.render(T - 1);
        assert_eq!(c.panes.iter().map(|p| p.group).collect::<Vec<_>>(), [Group::Price, Group::Delta, Group::Cvd]);
        let n = c.candles().len();
        let last = *c.candles().last().unwrap();
        let tick = |close: f64| LiveBar { open_time: last.open_time + HOUR, open: 120.0, high: 130.0, low: 110.0, close, volume: 10.0, closed: false };
        let whole = |c: &Chart| compute_study_with(&c.study_specs[1], &c.bars, &c.study_inputs());
        for (at, close) in [(T, 130.0), (T + 1, 110.0), (T + SETTLE_MS, 110.0)] {
            c.set_live(Some(tick(close)));
            c.render(at);
        }
        let cvd = &c.studies[1];
        assert_eq!(cvd.candles.len(), n + 1, "the forming bar has its candle");
        let [open, _, _, close] = cvd.candles[n].unwrap();
        assert!((close - open + 10.0).abs() < 1e-9, "closed at the low, all sold: {open} to {close}");
        let fresh = whole(&c);
        assert_eq!(cvd.candles, fresh.candles, "as the whole would have it");
        assert_eq!(cvd.lines.iter().map(|l| &l.values).collect::<Vec<_>>(), fresh.lines.iter().map(|l| &l.values).collect::<Vec<_>>());
        assert!(c.legend().values.iter().any(|(k, v)| k == "cvd:0:1:5:cvd" && v != "—"));
    }

    #[test]
    fn the_indicators_run_to_the_forming_bar_and_move_with_it() {
        const T: i64 = 1_800_000_000_000;
        let mut c = chart();
        c.set_studies("sma:3,bb:20:2");
        let n = c.candles().len();
        let last = *c.candles().last().unwrap();
        let closes: Vec<f64> = c.candles()[n - 2..].iter().map(|b| b.close).collect();
        let tick = |close: f64| LiveBar { open_time: last.open_time + HOUR, open: close, high: close, low: close, close, volume: 1.0, closed: false };
        c.set_live(Some(tick(200.0)));
        c.render(T);
        let sma = |c: &Chart| c.studies[0].lines[0].values.clone();
        assert_eq!(sma(&c).len(), n + 1);
        let near = |v: Option<f64>, want: f64| v.is_some_and(|v| (v - want).abs() < 1e-9);
        assert!(near(sma(&c)[n], (closes[0] + closes[1] + 200.0) / 3.0));
        assert_eq!(c.engine.ema12.len(), n + 1, "the ribbon too");
        c.set_live(Some(tick(230.0)));
        assert_eq!(c.studies[0].lines[0].values.len(), n + 1);
        c.render(T + 50);
        assert!(near(sma(&c)[n], (closes[0] + closes[1] + 200.0) / 3.0), "not yet: a tick within the bar waits its turn");
        assert!(!c.needs_render(T + 60) && c.needs_render(T + 100));
        c.render(T + 100);
        assert!(near(sma(&c)[n], (closes[0] + closes[1] + 230.0) / 3.0), "a tick within the bar moves it");
        assert!(c.studies[1].lines.iter().all(|l| l.values.len() == n + 1));
        c.set_live(None);
        c.render(T + 200);
        assert_eq!(sma(&c).len(), n, "gone with the forming bar");
    }

    #[test]
    fn a_tick_within_the_bar_works_the_last_bars_out_as_the_whole_would() {
        let mut c = Chart::new(ChartTimeframe::H1);
        c.resize(1000.0, 600.0, 1.0);
        c.set_candles(candles(6000));
        c.set_studies("ema:200,sma:50,bb:20:2,rsi:14,stochrsi:14:14:3:3,macd:12:26:9,atr:14,keltner:20:2:10,ichimoku:9:26:52:26,vwap:0:1:2:3");
        let last = *c.candles().last().unwrap();
        let tick = |close: f64| LiveBar { open_time: last.open_time + HOUR, open: 400.0, high: 420.0, low: 380.0, close, volume: 50.0, closed: false };
        c.set_live(Some(tick(400.0)));
        c.render(0);
        for (k, close) in [410.0, 385.5, 419.0].into_iter().enumerate() {
            c.set_live(Some(tick(close)));
            c.render(1_000 * (k as i64 + 1));
            assert!(c.tails.iter().any(|t| *t < 6000 / 2), "worked out over the last bars");
            let inputs = c.study_inputs();
            for (spec, study) in c.study_specs.iter().zip(&c.studies) {
                let whole = compute_study_with(spec, &c.bars, &inputs);
                for (a, b) in study.lines.iter().zip(&whole.lines) {
                    assert_eq!(a.values.len(), b.values.len());
                    for (x, y) in a.values.iter().zip(&b.values) {
                        assert!(x.zip(*y).map_or(x == y, |(x, y)| (x - y).abs() <= 1e-6 * x.abs().max(1.0)), "{} {}: {x:?} against {y:?}", study.id, a.key);
                    }
                }
            }
            let whole = engine_series_with(&c.bars, c.styles.lengths());
            assert!((c.engine.ema200.last().unwrap().unwrap() - whole.ema200.last().unwrap().unwrap()).abs() < 1e-6);
            assert_eq!(c.engine.crosses, whole.crosses);
        }
    }

    #[test]
    fn a_pinned_bar_stands_where_it_stood_as_the_bars_after_it_go() {
        let mut c = chart();
        c.render(1_800_000_000_000);
        let i = c.candles().len() - 25;
        let x = c.time.x(i as f64);
        assert!((0.0..c.time.width).contains(&x), "on the plot to begin with");
        c.pin_view(c.candles()[i].open_time);
        c.set_candles(c.candles()[..=i].to_vec());
        c.render(1_800_000_000_000);
        assert!((c.time.x(i as f64) - x).abs() < 0.01, "held at {x}");
        assert!(c.right_room() > 20.0, "the bars gone leave their room");
    }

    #[test]
    fn back_at_the_newest_bars_the_zoom_stays() {
        let mut c = chart();
        c.render(1_800_000_000_000);
        c.time.pan(600.0);
        let spacing = c.time.bar_spacing;
        c.show_newest();
        c.render(1_800_000_000_000);
        assert_eq!(c.right_room(), RIGHT_MARGIN_BARS);
        assert_eq!(c.time.bar_spacing, spacing);
    }

    #[test]
    fn a_bar_is_found_by_where_it_stands() {
        let mut c = chart();
        c.render(1_800_000_000_000);
        let i = c.candles().len() - 10;
        assert_eq!(c.bar_time_at(c.time.x(i as f64) as f32), Some(c.candles()[i].open_time));
        c.pointer_move(c.time.x(i as f64) as f32, 100.0);
        assert_eq!(c.legend().bar_x.map(f64::from).map(f64::round), Some(c.time.x(i as f64).round()));
        c.pointer_leave();
        assert_eq!(c.legend().bar_x, None, "no line with no pointer");
    }

    #[test]
    fn time_runs_start_where_the_bars_skip_hours() {
        let mut c = chart();
        assert_eq!(c.time_runs(HOUR).len(), 3, "hourly bars without a gap are one run");
        assert_eq!(c.time_runs(HOUR)[0], 499.0, "the newest bar first");
        // An NSE-like day: 7 hourly bars, then the next day's 18 hours on.
        let day0 = 1_700_000_000_000 - 1_700_000_000_000 % HOUR;
        let bars: Vec<Candle> = (0..40)
            .map(|i| {
                let (d, h) = (i / 7, i % 7);
                Candle { open_time: day0 + d * 24 * HOUR + h * HOUR, open: 100.0, high: 101.0, low: 99.0, close: 100.5, volume: 1.0, quote_volume: None, taker_buy: None }
            })
            .collect();
        c.set_candles(bars.clone());
        c.show_newest();
        c.render(1_800_000_000_000);
        let runs = c.time_runs(HOUR);
        assert_eq!(runs[0], 39.0);
        let runs = &runs[1..];
        assert!(runs.len() >= 4 && runs.len().is_multiple_of(2));
        for pair in runs.chunks(2).skip(1) {
            let i = pair[0] as usize;
            assert_eq!(i % 7, 0, "each later run starts a day: {runs:?}");
            assert_eq!(pair[1], bars[i].open_time as f64);
        }
        assert!(c.time_runs(0).is_empty());
    }

    #[test]
    fn a_footprint_bar_past_the_newest_candle_is_not_read() {
        let mut c = chart();
        c.set_footprint_shown(true);
        let n = c.candles().len();
        let last = c.candles()[n - 1];
        let level = last.close.floor();
        let levels = vec![(level, 1.0, 2.0)];
        let bar = |time: i64| footprint::Bar { time, levels: levels.clone(), ..Default::default() };
        c.set_footprint(vec![bar(last.open_time), bar(last.open_time + HOUR)], 1.0, false);
        c.render(1_800_000_000_000);
        let y = c.panes[0].scale.y(level + 0.5) as f32;
        assert!(c.footprint_at(c.time.x((n - 1) as f64) as f32, y).is_some(), "the newest bar's own");
        assert_eq!(c.footprint_at(c.time.x(n as f64) as f32, y), None, "no candle under this one yet");
    }

    #[test]
    fn separators_resize_panes() {
        let mut c = chart();
        c.set_studies("rsi:14");
        c.render(1_800_000_000_000);
        let y = c.panes[1].plot.y;
        let before = c.panes[1].plot.h;
        c.pointer_down(300.0, y, 0);
        c.pointer_move(300.0, y - 40.0);
        c.pointer_up(300.0, y - 40.0);
        c.render(1_800_000_000_000);
        assert!((c.panes[1].plot.h - (before + 40.0)).abs() < 2.0);
        assert!(c.take_events().iter().any(|e| matches!(e, Event::PaneWeightsChanged(_))));
    }

    /// The stacked panes' tops and heights, top first, as laid out.
    fn stack(c: &Chart) -> Vec<(f32, f32)> {
        let mut v: Vec<(f32, f32)> = c.panes.iter().filter(|p| !p.over).map(|p| (p.plot.y, p.plot.h)).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v
    }

    fn same(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
    }

    /// A chart with three panes under the price pane, as the owner's (RS, RSI Ribbon, Trend Strength…).
    fn four_panes() -> Chart {
        let mut c = chart();
        c.set_studies("rsi:14,macd:12:26:9,atr:14");
        c.render(1_800_000_000_000);
        assert_eq!(stack(&c).len(), 4);
        c
    }

    #[test]
    fn a_separator_stays_under_the_pointer_past_its_neighbours_and_back() {
        // Owner, 2026-12-21: "when I try to resize the indicator panes it starts glitching". A quick
        // flick past the next line was refused whole, yet the next step counted from where the
        // pointer had got to: the line stuck short of its stop, then ran off away from the pointer.
        let mut c = four_panes();
        let before = stack(&c);
        let (y, x) = (before[2].0, 300.0);
        c.pointer_down(x, y + 2.0, 0);
        for to in [-30.0, -400.0, -400.0, -200.0, -100.0, -30.0, -12.0] {
            c.pointer_move(x, y + 2.0 + to);
            c.render(1_800_000_000_000);
            let now = stack(&c);
            let stop = before[1].0 + MIN_PANE_HEIGHT;
            let want = (y + to).max(stop);
            assert!((now[2].0 - want).abs() < 0.01, "the line at {want} for the pointer at {to}: {now:?}");
            assert!(now[1].1 >= MIN_PANE_HEIGHT - 0.01, "the pane above keeps its least height: {now:?}");
            assert!(same(now[3], before[3]), "the panes not either side of it stay put");
            assert!(same(now[0], before[0]));
        }
        c.pointer_up(x, y - 10.0);
        c.render(1_800_000_000_000);
        assert!((stack(&c)[2].0 - (y - 12.0)).abs() < 0.01, "left where it was let go: {:?}", stack(&c));
        assert!(c.take_events().iter().any(|e| matches!(e, Event::PaneWeightsChanged(_))));
    }

    #[test]
    fn the_price_pane_line_stops_at_the_price_pane_s_least_height() {
        let mut c = four_panes();
        let y = stack(&c)[1].0;
        c.pointer_down(300.0, y, 0);
        c.pointer_move(300.0, -500.0);
        c.render(1_800_000_000_000);
        assert!((c.panes[0].plot.h - MIN_PANE_HEIGHT).abs() < 0.01, "the candles keep a legend's row: {:?}", stack(&c));
        c.pointer_move(300.0, y - 20.0);
        c.render(1_800_000_000_000);
        assert!((stack(&c)[1].0 - (y - 20.0)).abs() < 0.01, "and come back with the pointer: {:?}", stack(&c));
    }

    #[test]
    fn a_separator_dragged_moves_only_its_two_panes_with_a_volume_band_on_the_price_pane() {
        // Pocket Pivot Volume along the price pane's foot: an overlay with a weight but no share of the
        // height. Counted with the rest, each step grew the dragged pair's weights, and the panes not
        // touched shrank under the pointer.
        let mut c = four_panes();
        let n = c.candles().len();
        let values: Vec<f64> = (0..n).map(|i| 4.0e6 + (i % 9) as f64 * 1.0e6).collect();
        c.set_formula("fx-tradoor.ppv", "Pocket Pivot Volume", "pane\t1\nplot\thistogram\t-\t15\t0\t0\t0\tVolume\nband\n", &values, false);
        c.render(1_800_000_000_000);
        assert!(c.panes.iter().any(|p| p.over), "a band over the price pane");
        let before = stack(&c);
        let y = before[2].0;
        c.pointer_down(300.0, y, 0);
        for k in 1..=30 {
            c.pointer_move(300.0, y - k as f32);
            c.render(1_800_000_000_000);
        }
        let now = stack(&c);
        assert!((now[2].0 - (y - 30.0)).abs() < 0.01, "{now:?}");
        assert!(same(now[0], before[0]), "the price pane as it was");
        assert!(same(now[3], before[3]), "the pane below as it was");
        c.pointer_up(300.0, y - 30.0);
        // Saved and sent back, as the page does: the same layout.
        let saved = c.take_events().into_iter().find_map(|e| if let Event::PaneWeightsChanged(w) = e { Some(w) } else { None }).expect("saved");
        c.set_pane_weights(&saved);
        c.render(1_800_000_000_000);
        let back = stack(&c);
        assert!(back.iter().zip(&now).all(|(a, b)| (a.0 - b.0).abs() < 0.2 && (a.1 - b.1).abs() < 0.2), "{now:?} → {back:?} from {saved}");
    }

    #[test]
    fn a_folded_pane_beside_the_dragged_line_lays_out_where_it_was_left() {
        // A pane folded to its legend's row (0.1 beside the price pane's 3) stands taller than its
        // weight says; the line moved by weights alone landed away from the pointer.
        let mut c = four_panes();
        c.set_pane_weights("price:3,pct:0.1,macd:1,atr:1");
        c.render(1_800_000_000_000);
        let before = stack(&c);
        assert!((before[1].1 - MIN_PANE_HEIGHT).abs() < 0.01, "{before:?}");
        let y = before[2].0;
        c.pointer_down(300.0, y, 0);
        for k in 1..=40 {
            c.pointer_move(300.0, y + k as f32);
            c.render(1_800_000_000_000);
            let now = stack(&c);
            assert!((now[2].0 - (y + k as f32)).abs() < 0.01, "step {k}: {now:?}");
            assert!(same(now[0], before[0]), "step {k}: the price pane stays put");
        }
        c.pointer_up(300.0, y + 40.0);
    }

    #[test]
    fn a_line_let_go_off_the_chart_is_saved_where_it_was_left() {
        let mut c = four_panes();
        let y = stack(&c)[2].0;
        c.pointer_down(300.0, y, 0);
        c.pointer_move(300.0, y - 20.0);
        c.pointer_leave();
        assert!(c.take_events().iter().any(|e| matches!(e, Event::PaneWeightsChanged(_))), "the page is told");
    }

    #[test]
    fn no_line_to_drag_at_the_foot_of_a_maximized_pane() {
        let mut c = four_panes();
        c.set_pane_weights("price:50,pct:0,macd:0,atr:0");
        c.render(1_800_000_000_000);
        let foot = c.time_axis_top();
        assert!(!matches!(c.zone(300.0, foot - 1.0), Zone::Separator(_)), "the hidden panes have no line");
        assert!(!matches!(c.zone(300.0, 1.0), Zone::Separator(_)));
    }

    #[test]
    fn the_footprint_table_is_as_tall_as_its_top_edge_is_dragged() {
        let mut c = chart();
        let i = c.candles().len() - 2;
        let bar = c.candles()[i];
        c.set_footprint(vec![footprint::Bar { time: bar.open_time, levels: vec![(bar.low, 1.0, 2.0)], ..Default::default() }], 0.5, false);
        c.set_footprint_options("delta;1;1;1");
        c.set_footprint_shown(true);
        c.render(1_800_000_000_000);
        let pane = c.panes[0];
        let top = c.table_top().expect("a table");
        assert_eq!(pane.plot.bottom() - top, footprint::table_height(footprint::TABLE_ROW, pane.plot.h));

        c.pointer_down(300.0, top, 0);
        c.pointer_move(300.0, top - 30.0);
        c.pointer_up(300.0, top - 30.0);
        c.render(1_800_000_000_000);
        let taller = c.table_top().expect("a table");
        assert!((top - taller - 30.0).abs() < 0.01, "the edge follows the pointer: {top} to {taller}");
        let row = c.take_events().iter().find_map(|e| if let Event::FootprintTableChanged(row) = e { Some(*row) } else { None }).expect("the page is told");
        assert_eq!(row, c.footprint_table_row);

        // What the page saved comes back as it left, and a chart saved before this has the default.
        c.set_footprint_options(&format!("delta;1;1;1;{row}"));
        assert_eq!(c.footprint_table_row, row);
        c.set_footprint_options("delta;1;1;1");
        assert_eq!(c.footprint_table_row, footprint::TABLE_ROW);

        // It stops at half the plot, however far it is pulled.
        c.render(1_800_000_000_000);
        let top = c.table_top().expect("a table");
        c.pointer_down(300.0, top, 0);
        c.pointer_move(300.0, pane.plot.y);
        c.pointer_up(300.0, pane.plot.y);
        c.render(1_800_000_000_000);
        assert!(pane.plot.bottom() - c.table_top().expect("a table") <= pane.plot.h * 0.5 + 0.01);

        // A press well clear of the edge is a press on the chart.
        let top = c.table_top().expect("a table");
        c.pointer_down(300.0, top - 60.0, 0);
        assert!(!matches!(c.drag, Drag::Table { .. }));
        c.pointer_up(300.0, top - 60.0);

        // With a drawing tool armed the edge is chart too: the tool's next point goes there.
        c.set_tool(Some(DrawingKind::Horizontal));
        c.pointer_down(300.0, top, 0);
        assert!(!matches!(c.drag, Drag::Table { .. }));
    }

    #[test]
    fn a_plot_type_is_read_from_the_fifth_field_and_older_styles_read_as_before() {
        assert_eq!(Styles::parse("fx-a/p0=,,,,7").of("fx-a", "p0").kind, Some(PlotType::Columns));
        assert_eq!(Styles::parse("fx-a/p0=#ff0000,2,1,1,3").of("fx-a", "p0"), PlotStyle { color: Color::parse("#ff0000"), width: Some(2.0), off: true, pattern: Some(Pattern::Dashed), kind: Some(PlotType::Step), number: None });
        // Saved before there were types: as they were, the plot's own type.
        let old = Styles::parse("rsi:14/rsi=#ff0000,2,,1;ema:20/ema=#00ff00,1.5");
        assert_eq!(old.of("rsi:14", "rsi").kind, None);
        assert_eq!(old.of("rsi:14", "rsi").pattern, Some(Pattern::Dashed));
        assert_eq!(old.of("ema:20", "ema").width, Some(1.5));
        // A type from a newer page this engine does not know: its own.
        assert_eq!(Styles::parse("a/b=,,,,99").of("a", "b").kind, None);
    }

    /// A script in a pane of its own with one line of `values` in `ink` (`plot(…)`, `style` its own: 0 a line, 5 an area), styled as `styles`.
    fn typed(c: &mut Chart, values: &[f64], ink: u32, kind: &str, style: u8, styles: &str) -> (PaneView, Frame) {
        c.set_formula("fx-t", "T", &format!("pane\t1\nplot\t{kind}\t{ink}\t20\t{style}\t0\t0\tT\n"), values, false);
        c.set_styles(styles);
        let frame = c.render(1_800_000_000_000).clone();
        (*c.panes.iter().find(|p| matches!(p.group, Group::Formula(_))).expect("its pane"), frame)
    }

    #[test]
    fn a_line_picked_as_columns_stands_on_zero_and_left_alone_draws_as_before() {
        let mut c = chart();
        let n = c.candles().len();
        const INK: u32 = 0x1a2b_3cff;
        let values: Vec<f64> = (0..n).map(|i| 50.0 + (i % 7) as f64).collect();
        let (own, before) = typed(&mut c, &values, INK, "line", 0, "");
        assert!(own.scale.range.0 > 40.0, "a line's range is its values': {:?}", own.scale.range);
        // Its own type picked again changes nothing: the plot's own drawing, vertex for vertex.
        let (_, same) = typed(&mut c, &values, INK, "line", 0, "fx-t/p0=,,,,2");
        assert_eq!(before.positions, same.positions);
        let (pane, frame) = typed(&mut c, &values, INK, "line", 0, "fx-t/p0=,,,,7");
        assert!(pane.scale.range.0 <= 0.0, "columns hold 0 in the range: {:?}", pane.scale.range);
        let b = bounds(&frame, INK).expect("drawn in its colour");
        let zero = pane.scale.y(0.0) as f32;
        assert!((b.3 - zero).abs() <= 1.0, "down to 0 at {zero}: {b:?}");
        assert!(painted(&frame, Color::rgba(INK)) > painted(&before, Color::rgba(INK)) / 2, "a column a bar");
    }

    #[test]
    fn a_histogram_picked_as_a_line_or_an_area_keeps_its_bar_colours() {
        let mut c = chart();
        let n = c.candles().len();
        let (up, down) = (0x11aa_22ff_u32, 0xaa11_22ff_u32);
        let mut values: Vec<f64> = (0..n).map(|i| 100.0 + (i % 5) as f64 * 10.0).collect();
        values.extend((0..n).map(|i| f64::from(if i % 2 == 0 { up } else { down })));
        let meta = "pane\t1\nplot\thistogram\t-\t20\t0\t0\t1\tVolume\n";
        c.set_formula("fx-v", "V", meta, &values, false);
        let columns = c.render(1_800_000_000_000).clone();
        let bars = painted(&columns, Color::rgba(up));
        assert!(bars > 0);
        c.set_styles("fx-v/p0=,,,,1");
        let line = c.render(1_800_000_000_000).clone();
        assert!(painted(&line, Color::rgba(up)) > 0 && painted(&line, Color::rgba(down)) > 0, "each stretch in its bar's colour");
        let pane = *c.panes.iter().find(|p| matches!(p.group, Group::Formula(_))).unwrap();
        assert!(pane.scale.range.0 > 50.0, "a line no longer holds 0: {:?}", pane.scale.range);
        c.set_styles("fx-v/p0=,,,,5");
        let area = c.render(1_800_000_000_000).clone();
        assert!(painted(&area, crate::plots::area_shade(Color::rgba(up))) > 0, "shaded under the line, faint");
        // The legend and settings still say what it draws as by its own: columns.
        let meta = c.studies_meta().into_iter().find(|m| m.id == "fx-v").unwrap();
        assert_eq!(meta.lines[0].4, PlotType::Columns.code());
    }

    #[test]
    fn the_settings_learn_each_plot_s_own_type_and_a_script_s_fills() {
        let mut c = chart();
        let n = c.candles().len();
        let values: Vec<f64> = (0..n * 6).map(|i| (i % 9) as f64).collect();
        let meta = "pane\t1\nplot\tline\t-\t20\t0\t0\t0\tA\nplot\tline\t-\t20\t5\t0\t0\tB\nplot\tline\t-\t20\t4\t0\t0\tDots\nplot\tline\t-\t20\t3\t0\t0\tSteps\nplot\thistogram\t-\t20\t0\t0\t0\tH\nplot\tlevel\t-\t10\t0\t0\t0\tZero\nfill\t0\t1\t522133279\n";
        c.set_formula("fx-m", "M", meta, &values, false);
        let m = c.studies_meta().into_iter().find(|m| m.id == "fx-m").unwrap();
        let codes: Vec<u8> = m.lines.iter().map(|l| l.4).collect();
        assert_eq!(codes, [2, 6, 9, 4, 7, 0], "line, area, circles, step line (with breaks), columns, a level none");
        assert_eq!(m.fills.len(), 1);
        assert_eq!((m.fills[0].0.as_str(), m.fills[0].1.as_str()), ("fx-m:f0", "Fill: A to B"));
        // Its colour as it shades; the reader's once set.
        assert_eq!(m.fills[0].2, Color::rgba(522133279).shade());
        c.set_styles("fx-m/f0=#ff000033,,");
        assert_eq!(c.studies_meta().into_iter().find(|m| m.id == "fx-m").unwrap().fills[0].2, Color::parse("#ff000033").unwrap());
        // Off: not shaded at all.
        let fill = Color::rgba(522133279).shade();
        c.set_styles("");
        assert!(painted(&c.render(1_800_000_000_000).clone(), fill) > 0);
        c.set_styles("fx-m/f0=,,1");
        assert_eq!(painted(&c.render(1_800_000_000_000).clone(), fill), 0, "a fill turned off shades nothing");
    }

    #[test]
    fn the_chart_s_volume_drawn_as_a_line_keeps_its_up_and_down_colours() {
        let mut c = chart();
        // The test's candles all close up: the up colour throughout, a picked one to tell it by.
        let up = Color::rgba(0x12_34_56_80);
        c.set_styles("volume/up=#12345680,");
        let bars = c.render(1_800_000_000_000).clone();
        assert!(painted(&bars, up) > 0, "as bars to start with");
        c.set_styles("volume/up=#12345680,;volume/bars=,2,,,1");
        let line = c.render(1_800_000_000_000).clone();
        assert_eq!(painted(&line, up), 0, "no bars");
        assert!(painted(&line, up.with_alpha(255)) > 0, "a line in the up colour, whole");
        c.set_styles("volume/up=#12345680,;volume/bars=,,,,5");
        assert!(painted(&c.render(1_800_000_000_000).clone(), crate::plots::area_shade(up.with_alpha(255))) > 0, "an area, shaded faint");
        c.set_styles("volume/up=#12345680,");
        let bars = c.render(1_800_000_000_000).clone();
        // Columns are its own: as bars.
        c.set_styles("volume/up=#12345680,;volume/bars=,,,,7");
        assert_eq!(c.render(1_800_000_000_000).positions, bars.positions);
    }
}
