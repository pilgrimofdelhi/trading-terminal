//! tradoor-render — the chart, independent of how it reaches the screen.
//!
//! `Chart` owns the data, the view (time and price scales, panes), the drawing
//! tools and every pointer interaction, and produces a `Frame`: triangles in CSS
//! pixels, drawn in order by a GPU layer, and text drawn over them by a 2D
//! canvas. Nothing here touches a browser API, so all of it is unit-tested; the
//! WASM crate is only the backend that uploads a frame.
#![forbid(unsafe_code)]

pub(crate) mod badges;
pub mod chart;
pub mod color;
pub mod drawings;
pub mod flat;
pub mod footprint;
pub mod freehand;
pub mod geometry;
pub mod glyphs;
pub mod ohlc_bars;
pub mod paint;
pub mod panes;
pub mod plots;
pub mod scale;
pub mod theme;
mod ticks;
pub mod tpo;
pub mod trades;
pub mod volume_candles;

pub use chart::{Chart, Cursor, Event, Legend, Magnet, StudyMeta};
pub use color::Color;
pub use drawings::{Anchor, Dash, DrawingKind, DrawingShape, DrawingStyle, Level, PaneKey};
pub use paint::{Align, Baseline, Batch, Frame, IconCmd, Rect, TextCmd, BOLD, FONT_SHIFT, ITALIC, WORD_FONTS};
pub use theme::Theme;
