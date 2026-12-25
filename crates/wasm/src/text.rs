//! The text layer: a 2D canvas over the GPU one.

use std::cell::RefCell;
use tradoor_render::{glyphs, Align, Baseline, Color, Frame, Rect, TextCmd, BOLD, FONT_SHIFT, ITALIC, WORD_FONTS};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{OffscreenCanvas, OffscreenCanvasRenderingContext2d as Ctx, Path2d};

/// One filled path of the venue's mark, with the group transform it sits under.
struct MarkPath {
    path: Path2d,
    fill: String,
    tx: f64,
    ty: f64,
    scale: f64,
}

/// An exchange's mark: its paths, and the side of the square they are drawn in.
#[derive(Default)]
struct Mark {
    paths: Vec<MarkPath>,
    size: f64,
}

pub struct TextLayer {
    canvas: OffscreenCanvas,
    ctx: Ctx,
    /// Numbered as the page numbers exchanges; a liquidation names its mark by index.
    marks: Vec<Mark>,
    /// Every text in bold, as the theme asks.
    pub bold: bool,
}

/// The usual font.
const MONO: &str = "ui-monospace, SFMono-Regular, Menlo, Consolas, \"Liberation Mono\", monospace";

thread_local! {
    /// The CSS font family picked in Settings, for every canvas of this worker; empty, `MONO`.
    static FAMILY: RefCell<String> = const { RefCell::new(String::new()) };
    /// Those of the fonts words can be in, each by its place in `WORD_FONTS`; empty until a drawing asks for it.
    static WORDS: RefCell<[String; WORD_FONTS.len()]> = const { RefCell::new([const { String::new() }; WORD_FONTS.len()]) };
}

/// Write in `family` from here on (again once its face has loaded). One of its own is measured a
/// glyph at a time, as the chart comes to write each; `bold` when every text is.
pub fn set_family(family: Option<&str>, bold: bool) {
    if let Some(family) = family {
        FAMILY.with_borrow_mut(|f| *f = family.to_string());
    }
    let ctx = FAMILY
        .with_borrow(|f| !f.is_empty())
        .then(|| OffscreenCanvas::new(1, 1).ok()?.get_context("2d").ok()??.dyn_into::<Ctx>().ok())
        .flatten();
    glyphs::set(
        ctx.map(|ctx| -> glyphs::Measure {
            Box::new(move |c, bold| {
                ctx.set_font(&font(MEASURED_AT, bold));
                ctx.measure_text(c.encode_utf8(&mut [0; 4])).map_or(0.6, |m| m.width() as f32 / MEASURED_AT)
            })
        }),
        bold,
    );
}

/// The fonts words have of their own are measured from here on, `bold` when every text is; `font`: one of
/// them and its CSS family, again once its face has loaded.
pub fn set_words(font: Option<(&str, &str)>, bold: bool) {
    if let Some((at, stack)) = font.and_then(|(id, stack)| Some((WORD_FONTS.iter().position(|f| *f == id)?, stack))) {
        WORDS.with_borrow_mut(|w| w[at] = stack.to_string());
    }
    let ctx = WORDS
        .with_borrow(|w| w.iter().any(|f| !f.is_empty()))
        .then(|| OffscreenCanvas::new(1, 1).ok()?.get_context("2d").ok()??.dyn_into::<Ctx>().ok())
        .flatten();
    glyphs::set_words(ctx.map(|ctx| -> glyphs::WordMeasure {
        Box::new(move |c, face| {
            ctx.set_font(&face_font(MEASURED_AT, face | if bold { BOLD } else { 0 }));
            ctx.measure_text(c.encode_utf8(&mut [0; 4])).map_or(0.5, |m| m.width() as f32 / MEASURED_AT)
        })
    }));
}

/// Large, so that a glyph's width is not one rounded to a pixel.
const MEASURED_AT: f32 = 100.0;

fn font(size: f32, bold: bool) -> String {
    face_font(size, if bold { BOLD } else { 0 })
}

fn face_font(size: f32, face: u8) -> String {
    let own = usize::from(face >> FONT_SHIFT);
    let words = if own > 0 { WORDS.with_borrow(|w| w.get(own - 1).cloned()).unwrap_or_default() } else { String::new() };
    FAMILY.with_borrow(|family| format!("{}{}{}px {}", if face & ITALIC != 0 { "italic " } else { "" }, if face & BOLD != 0 { "bold " } else { "" }, tradoor_core::format::plain(f64::from(size)), if !words.is_empty() { &words } else if family.is_empty() { MONO } else { family }))
}

impl TextLayer {
    pub fn new(canvas: OffscreenCanvas) -> Result<Self, JsValue> {
        let ctx: Ctx = canvas.get_context("2d")?.ok_or("2D canvas is not available")?.dyn_into()?;
        Ok(Self { canvas, ctx, marks: Vec::new(), bold: false })
    }

    /// Exchange `index`'s mark, one path a line as `tx|ty|scale|fill|d`. An
    /// empty spec clears it, and a path the browser cannot parse is left out.
    pub fn set_mark(&mut self, index: u8, box_size: f32, spec: &str) {
        let index = usize::from(index);
        if self.marks.len() <= index {
            self.marks.resize_with(index + 1, Mark::default);
        }
        let paths = spec
            .lines()
            .filter_map(|line| {
                let mut parts = line.splitn(5, '|');
                let tx = tradoor_core::format::parse_number(parts.next()?)?;
                let ty = tradoor_core::format::parse_number(parts.next()?)?;
                let scale = tradoor_core::format::parse_number(parts.next()?)?;
                let fill = parts.next()?.to_string();
                let path = Path2d::new_with_path_string(parts.next()?).ok()?;
                Some(MarkPath { path, fill, tx, ty, scale })
            })
            .collect();
        self.marks[index] = Mark { paths, size: f64::from(box_size).max(1.0) };
    }

    /// The exchange marks on the liquidation feed's rows.
    fn draw_marks(&self, frame: &Frame) {
        let ctx = &self.ctx;
        for icon in &frame.icons {
            let Some(mark) = self.marks.get(usize::from(icon.mark)).filter(|m| !m.paths.is_empty()) else { continue };
            ctx.save();
            if let Some(c) = icon.clip {
                ctx.begin_path();
                ctx.rect(f64::from(c.x), f64::from(c.y), f64::from(c.w), f64::from(c.h));
                ctx.clip();
            }
            ctx.set_global_alpha(f64::from(icon.alpha) / 255.0);
            let size = f64::from(icon.size);
            let _ = ctx.translate(f64::from(icon.x) - size / 2.0, f64::from(icon.y) - size / 2.0);
            let _ = ctx.scale(size / mark.size, size / mark.size);
            for p in &mark.paths {
                ctx.save();
                let _ = ctx.translate(p.tx, p.ty);
                let _ = ctx.scale(p.scale, p.scale);
                ctx.set_fill_style_str(&p.fill);
                ctx.fill_with_path_2d(&p.path);
                ctx.restore();
            }
            ctx.restore();
        }
        ctx.set_global_alpha(1.0);
    }

    /// A figure's width: the unit every label is sized in (`tradoor_render::glyphs`).
    pub fn char_width(&self, size: f32) -> f32 {
        self.ctx.set_font(&font(size, self.bold));
        self.ctx.measure_text("0").map_or(size * 0.6, |m| m.width() as f32)
    }

    pub fn draw(&mut self, frame: &Frame) {
        self.begin(frame, true);
        self.texts(frame);
        self.draw_marks(frame);
    }

    /// A frame of its own on this canvas — the liquidation feed's, over the
    /// chart: its shapes filled here rather than on the GPU, then its text and
    /// marks. Not `clear`ed, it goes over what the canvas holds, for a picture.
    pub fn draw_layer(&mut self, frame: &Frame, clear: bool) {
        self.begin(frame, clear);
        crate::gl::fill_triangles(&self.ctx, frame);
        self.texts(frame);
        self.draw_marks(frame);
    }

    /// The canvas at the frame's size and scale, and wiped if `clear`.
    fn begin(&self, frame: &Frame, clear: bool) {
        let (w, h) = ((frame.width * frame.dpr).round().max(1.0) as u32, (frame.height * frame.dpr).round().max(1.0) as u32);
        if self.canvas.width() != w {
            self.canvas.set_width(w);
        }
        if self.canvas.height() != h {
            self.canvas.set_height(h);
        }
        let dpr = f64::from(frame.dpr);
        let _ = self.ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
        if clear {
            self.ctx.clear_rect(0.0, 0.0, f64::from(frame.width), f64::from(frame.height));
        }
    }

    /// A text at its anchor in pieces of their own colours, each where it stands in the whole line.
    fn inked(&self, t: &TextCmd, x: f64, y: f64) {
        let ctx = &self.ctx;
        let width = |text: &str| ctx.measure_text(text).map_or(0.0, |m| m.width());
        let left = match t.align {
            Align::Left => x,
            Align::Center => x - width(&t.text) / 2.0,
            Align::Right => x - width(&t.text),
        };
        ctx.set_text_align("left");
        let mut from = 0;
        for &(end, color) in &t.inks {
            let (Some(piece), Some(so_far)) = (t.text.get(from..end), t.text.get(..end)) else { return };
            ctx.set_fill_style_str(&color.css());
            // Back from its end: a letter drawn closer to the one before it (kerned) stays so.
            let _ = ctx.fill_text(piece, left + if from == 0 { 0.0 } else { width(so_far) - width(piece) }, y);
            from = end;
        }
    }

    /// The frame's text. A canvas's state is costly to change — a font is parsed
    /// again each time it is set, and a clip is a save, a path and a restore — so
    /// texts in a row under the same clip share it, and a font, alignment or
    /// colour is set only when it is not the one already in place.
    fn texts(&self, frame: &Frame) {
        let ctx = &self.ctx;
        let mut clip: Option<Rect> = None;
        // What the canvas holds now; none where a restore may have put back another.
        let mut size: Option<(f32, u8)> = None;
        let mut align: Option<Align> = None;
        let mut baseline: Option<Baseline> = None;
        let mut color: Option<Color> = None;
        for t in &frame.texts {
            if t.clip != clip {
                if clip.is_some() {
                    ctx.restore();
                    (size, align, baseline, color) = (None, None, None, None);
                }
                if let Some(c) = t.clip {
                    ctx.save();
                    ctx.begin_path();
                    ctx.rect(f64::from(c.x), f64::from(c.y), f64::from(c.w), f64::from(c.h));
                    ctx.clip();
                }
                clip = t.clip;
            }
            let face = t.face | if self.bold { BOLD } else { 0 };
            if size != Some((t.size, face)) {
                ctx.set_font(&face_font(t.size, face));
                size = Some((t.size, face));
            }
            if align != Some(t.align) {
                ctx.set_text_align(match t.align {
                    Align::Left => "left",
                    Align::Center => "center",
                    Align::Right => "right",
                });
                align = Some(t.align);
            }
            if baseline != Some(t.baseline) {
                ctx.set_text_baseline(match t.baseline {
                    Baseline::Top => "top",
                    Baseline::Middle => "middle",
                    Baseline::Bottom => "bottom",
                });
                baseline = Some(t.baseline);
            }
            // Turned text is drawn about its anchor, the canvas turned under it: a
            // save and restore keep the font, alignment and colour set before.
            let turned = t.dir != (1.0, 0.0);
            let (x, y) = if turned {
                ctx.save();
                let (c, s) = (f64::from(t.dir.0), f64::from(t.dir.1));
                let _ = ctx.transform(c, s, -s, c, f64::from(t.x), f64::from(t.y));
                (0.0, 0.0)
            } else {
                (f64::from(t.x), f64::from(t.y))
            };
            if let Some(bg) = t.background {
                let width = ctx.measure_text(&t.text).map_or(0.0, |m| m.width());
                let left = match t.align {
                    Align::Left => x,
                    Align::Center => x - width / 2.0,
                    Align::Right => x - width,
                };
                let height = f64::from(t.size) + 4.0;
                let top = match t.baseline {
                    Baseline::Top => y - 2.0,
                    Baseline::Middle => y - height / 2.0,
                    Baseline::Bottom => y - height + 2.0,
                };
                ctx.set_fill_style_str(&bg.css());
                ctx.fill_rect(left - 3.0, top, width + 6.0, height);
                color = Some(bg);
            }
            if !t.inks.is_empty() {
                self.inked(t, x, y);
                (align, color) = (None, None);
            } else {
                if color != Some(t.color) {
                    ctx.set_fill_style_str(&t.color.css());
                    color = Some(t.color);
                }
                let _ = ctx.fill_text(&t.text, x, y);
            }
            if turned {
                ctx.restore();
                // The fill set inside is undone with the turn.
                color = None;
            }
        }
        if clip.is_some() {
            ctx.restore();
        }
    }
}
