//! How wide words are in the chart's font.
//!
//! The usual font is monospace: every glyph is as wide as the next, a text is as wide as it has
//! characters, and nothing here is asked. A font picked in Settings may be proportional; the backend
//! then lends a measure (`set`), and every label, box and wrapped line is sized by its own glyphs.
//! One font for the whole terminal, so one here for every chart of a worker.

use std::cell::RefCell;

/// A glyph's width as a share of the font's size, regular or bold.
pub type Measure = Box<dyn Fn(char, bool) -> f32>;

struct Face {
    measure: Measure,
    /// Every text bold, as the theme asks.
    bold: bool,
    /// The plain Latin glyphs' widths by code, regular then bold, `NAN` until one is written; then the others met.
    latin: [f32; 256],
    others: Vec<(char, bool, f32)>,
}

impl Face {
    fn em(&mut self, text: &str, bold: bool) -> f32 {
        let bold = bold || self.bold;
        text.chars().map(|c| self.glyph(c, bold)).sum()
    }

    fn glyph(&mut self, c: char, bold: bool) -> f32 {
        if c.is_ascii() {
            let slot = &mut self.latin[c as usize + if bold { 128 } else { 0 }];
            if slot.is_nan() {
                *slot = (self.measure)(c, bold);
            }
            return *slot;
        }
        if let Some(known) = self.others.iter().find(|o| (o.0, o.1) == (c, bold)) {
            return known.2;
        }
        let w = (self.measure)(c, bold);
        self.others.push((c, bold, w));
        w
    }
}

thread_local! {
    static FACE: RefCell<Option<Face>> = const { RefCell::new(None) };
}

/// The font's glyphs measured by `measure` from here on, or (none) the monospace one again.
pub fn set(measure: Option<Measure>, bold: bool) {
    FACE.with_borrow_mut(|f| *f = measure.map(|measure| Face { measure, bold, latin: [f32::NAN; 256], others: Vec::new() }));
}

/// `text`'s width in the font's figures, the unit a chart's `char_width` is one of: `count`, its characters, in monospace.
pub fn cells_or(text: &str, count: usize) -> f32 {
    FACE.with_borrow_mut(|f| match f {
        Some(f) => f.em(text, false) / f.em("0", false).max(0.1),
        None => count as f32,
    })
}

/// The same, a character counting one in monospace.
pub fn cells(text: &str) -> f32 {
    cells_or(text, text.chars().count())
}

/// `text`'s width in pixels at `size`; none in monospace, where the caller's own share a character stands.
pub fn px(text: &str, size: f32, bold: bool) -> Option<f32> {
    FACE.with_borrow_mut(|f| f.as_mut().map(|f| f.em(text, bold) * size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_its_glyphs_wide_and_its_count_in_monospace() {
        assert_eq!((cells("iiW"), cells_or("₹1", "₹1".len()), px("ab", 10.0, false)), (3.0, 4.0, None));
        set(Some(Box::new(|c, bold| if c == 'i' { 0.25 } else { 0.5 } + if bold { 0.1 } else { 0.0 })), false);
        assert_eq!((cells("ii0"), cells_or("₹1", 9)), (2.0, 2.0));
        assert!((px("i0", 10.0, false).unwrap() - 7.5).abs() < 1e-4 && (px("i0", 10.0, true).unwrap() - 9.5).abs() < 1e-4);
        // Bold throughout, a regular text is drawn bold too.
        set(Some(Box::new(|_, bold| if bold { 0.6 } else { 0.5 })), true);
        assert!((px("00", 10.0, false).unwrap() - 12.0).abs() < 1e-4);
        set(None, false);
        assert_eq!(cells("iiW"), 3.0);
    }
}
