//! How wide words are in the chart's font.
//!
//! The usual font is monospace: every glyph is as wide as the next, a text is as wide as it has
//! characters, and nothing here is asked. A font picked in Settings may be proportional; the backend
//! then lends a measure (`set`), and every label, box and wrapped line is sized by its own glyphs.
//! One font for the whole terminal, so one here for every chart of a worker.

use std::cell::RefCell;

use crate::{BOLD, FONT_SHIFT, ITALIC};

/// A glyph's width as a share of the font's size, regular or bold.
pub type Measure = Box<dyn Fn(char, bool) -> f32>;

/// The same in a font of the words' own, its face as a text's is written ([`crate::TextCmd`]).
pub type WordMeasure = Box<dyn Fn(char, u8) -> f32>;

#[derive(Default)]
struct Words {
    measure: Option<WordMeasure>,
    known: Vec<(char, u8, f32)>,
}

impl Words {
    fn em(&mut self, text: &str, face: u8) -> f32 {
        // Without a measure, about what a plain font's letters are.
        let Some(measure) = &self.measure else { return text.chars().count() as f32 * 0.5 };
        let known = &mut self.known;
        text.chars()
            .map(|c| {
                if let Some(k) = known.iter().find(|k| (k.0, k.1) == (c, face)) {
                    return k.2;
                }
                let w = measure(c, face);
                known.push((c, face, w));
                w
            })
            .sum()
    }
}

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
    static WORDS: RefCell<Words> = const { RefCell::new(Words { measure: None, known: Vec::new() }) };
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
/// `face`: bold, and the font words have of their own ([`crate::FONT_SHIFT`]), which is never monospace.
pub fn px(text: &str, size: f32, face: impl Into<u8>) -> Option<f32> {
    let face = face.into();
    if face >> FONT_SHIFT != 0 {
        return Some(WORDS.with_borrow_mut(|w| w.em(text, face & !ITALIC)) * size);
    }
    FACE.with_borrow_mut(|f| f.as_mut().map(|f| f.em(text, face & BOLD != 0) * size))
}

/// The fonts words have of their own, measured by `measure`: a glyph in a face, as a share of its size.
pub fn set_words(measure: Option<WordMeasure>) {
    WORDS.with_borrow_mut(|w| *w = Words { measure, known: Vec::new() });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_in_a_font_of_their_own_are_measured_in_it() {
        let jost = 1 << FONT_SHIFT;
        assert_eq!(px("abcd", 10.0, jost), Some(20.0), "not measured yet");
        set_words(Some(Box::new(|c, face| if c == 'i' { 0.2 } else { 0.4 } + f32::from(face & BOLD) * 0.1 + f32::from(face >> FONT_SHIFT) * 0.01)));
        let near = |got: Option<f32>, want: f32| assert!((got.unwrap() - want).abs() < 1e-4, "{got:?} for {want}");
        near(px("ai", 10.0, jost), 6.2);
        near(px("ai", 10.0, jost | ITALIC), 6.2);
        near(px("ai", 10.0, jost | BOLD), 8.2);
        near(px("ai", 10.0, 2 << FONT_SHIFT), 6.4);
        assert_eq!(px("ai", 10.0, 0), None, "the chart's own is monospace still");
        set_words(None);
    }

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
