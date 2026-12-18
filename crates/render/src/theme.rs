//! Every colour the chart draws with. The defaults are rsalianto's trading-chart
//! palette; a workspace can override any of them by name.

use crate::color::Color;

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub background: Color,
    pub text: Color,
    pub border: Color,
    /// Muted sage and clay, so the ribbon behind them is the brightest thing on the
    /// pane and "which side of the ribbon are we on" reads first.
    pub bull: Color,
    pub bear: Color,
    pub candle_alpha: u8,
    pub volume_alpha: u8,
    pub ribbon_fast: Color,
    pub ribbon_slow: Color,
    pub ribbon_fill_alpha: u8,
    pub crosshair: Color,
    pub label_background: Color,
    pub countdown_background: Color,
    pub countdown_text: Color,
    pub study_palette: [Color; 6],
    /// Drawings are the reader's opinion and get a hue no computed series uses.
    pub drawing: Color,
    pub drawing_selected: Color,
    /// Price alert lines and their axis tags.
    pub alert: Color,
    pub drawing_fill: Color,
    pub handle: Color,
    pub risk: Color,
    pub risk_fill: Color,
    pub reward: Color,
    pub reward_fill: Color,
    /// TPO blocks inside the value area, outside it, and the point of control's
    /// row and line; every other TPO colour is worked out from these and the candles'.
    pub tpo: Color,
    pub tpo_outside: Color,
    pub tpo_poc: Color,
    /// A study's up and down: the candles' as the page sends them, or the
    /// page's own where the candles' are lost on the chart (white on white).
    pub study_up: Color,
    pub study_down: Color,
    /// A measure's rise and fall: the studies' up and down, made by the page to
    /// stand out from the chart's background. `None` until the page sends them.
    pub measure_up: Option<Color>,
    pub measure_down: Option<Color>,
    pub font_px: f32,
    /// The chart's text in bold: axis, badges, legends drawn on the chart, footprint numbers.
    pub font_bold: bool,
    /// The indicators' colours (`tradoor_core::studies::INDICATOR_INKS`) a theme sets, by their place.
    pub inks: [Option<Color>; INKS],
    /// Each as drawn: the theme's own where it sets one, else worked out (`derive_inks`).
    pub ink_colors: [Color; INKS],
}

/// How many indicator colours a theme has.
pub const INKS: usize = tradoor_core::studies::INDICATOR_INKS.len();

impl Default for Theme {
    fn default() -> Self {
        Self {
            background: Color::hex(0x0f0f0f),
            text: Color::hex(0x7c847d),
            border: Color::hex(0x232823),
            bull: Color::hex(0xa4c588),
            bear: Color::hex(0xd97161),
            candle_alpha: 0xcc,
            volume_alpha: 0x40,
            ribbon_fast: Color::hex(0xaafd35),
            ribbon_slow: Color::hex(0xff293a),
            ribbon_fill_alpha: 51,
            crosshair: Color::hex(0x7c847d),
            label_background: Color::hex(0x2a2f2a),
            countdown_background: Color::hex(0x2a2f2a),
            countdown_text: Color::hex(0xd7ded7),
            study_palette: [Color::hex(0x7fb2ff), Color::hex(0xc58fff), Color::hex(0xffd166), Color::hex(0x4ecdc4), Color::hex(0xff8fab), Color::hex(0x9ae66e)],
            drawing: Color::hex(0xff5fd2),
            drawing_selected: Color::hex(0xffa8e6),
            alert: Color::hex(0x22ab94),
            drawing_fill: Color::hex(0xff5fd2).with_alpha(26),
            handle: Color::hex(0xffffff),
            risk: Color::hex(0xd97161),
            risk_fill: Color::hex(0xd97161).with_alpha(36),
            reward: Color::hex(0xa4c588),
            reward_fill: Color::hex(0xa4c588).with_alpha(36),
            tpo: Color::hex(0x5f9f3a),
            tpo_outside: Color::hex(0x858c86),
            tpo_poc: Color::hex(0xe6f5d3),
            study_up: Color::hex(0xa4c588),
            study_down: Color::hex(0xd97161),
            measure_up: None,
            measure_down: None,
            font_px: 11.0,
            font_bold: false,
            inks: [None; INKS],
            ink_colors: [Color::TRANSPARENT; INKS],
        }
        .with_inks()
    }
}

impl Theme {
    /// Its indicator colours worked out again, after a change.
    fn with_inks(mut self) -> Self {
        self.refresh_inks();
        self
    }

    fn refresh_inks(&mut self) {
        let derived = derive_inks(self.background, self.study_up, self.study_down, &self.study_palette);
        for (i, c) in self.ink_colors.iter_mut().enumerate() {
            *c = self.inks[i].unwrap_or(derived[i]);
        }
    }

    /// A script's theme colour by its id: 1 and 2 the studies' up and down, 3 the text, 4 to 9
    /// the study colours, from 10 the indicator colours (`tradoor_core::studies::INDICATOR_INKS`).
    pub fn ink_by_id(&self, id: u32) -> Color {
        match id {
            1 => self.study_up,
            2 => self.study_down,
            3 => self.text,
            4..=9 => self.study_palette[(id - 4) as usize % self.study_palette.len()],
            id => self.ink_colors.get(id.wrapping_sub(tradoor_core::studies::FIRST_INK) as usize).copied().unwrap_or(self.text),
        }
    }

    /// A measure's rise and fall: the page's, else the studies' up and down.
    pub fn measure_tones(&self) -> (Color, Color) {
        (self.measure_up.unwrap_or(self.study_up), self.measure_down.unwrap_or(self.study_down))
    }

    /// Set one entry by the name a workspace stores it under. Returns false for an
    /// unknown name or an unparseable value, leaving the theme unchanged.
    pub fn set(&mut self, key: &str, value: &str) -> bool {
        let done = self.set_one(key, value);
        if done {
            self.refresh_inks();
        }
        done
    }

    fn set_one(&mut self, key: &str, value: &str) -> bool {
        // An indicator colour: `inkBull1` and the like, empty to work it out from the theme again.
        if let Some(name) = key.strip_prefix("ink") {
            let Some(i) = tradoor_core::studies::INDICATOR_INKS.iter().position(|n| name.get(..1) == Some(&n[..1].to_ascii_uppercase()) && name.get(1..) == n.get(1..)) else { return false };
            if value.trim().is_empty() {
                self.inks[i] = None;
                return true;
            }
            return Color::parse(value).map(|c| self.inks[i] = Some(c)).is_some();
        }
        if let Some(i) = key.strip_prefix("study").and_then(|n| n.parse::<usize>().ok()) {
            return match (self.study_palette.get_mut(i), Color::parse(value)) {
                (Some(slot), Some(c)) => {
                    *slot = c;
                    true
                }
                _ => false,
            };
        }
        if key == "fontBold" {
            self.font_bold = value == "1";
            return true;
        }
        if key == "fontPx" {
            return tradoor_core::format::parse_number(value).map(|v| v as f32).filter(|v| (8.0..=20.0).contains(v)).map(|v| self.font_px = v).is_some();
        }
        let Some(color) = Color::parse(value) else { return false };
        let measure = match key {
            "measureUp" => Some(&mut self.measure_up),
            "measureDown" => Some(&mut self.measure_down),
            _ => None,
        };
        if let Some(slot) = measure {
            *slot = Some(color);
            return true;
        }
        let slot = match key {
            "background" => &mut self.background,
            "text" => &mut self.text,
            "border" => &mut self.border,
            "bull" => &mut self.bull,
            "bear" => &mut self.bear,
            "studyUp" => &mut self.study_up,
            "studyDown" => &mut self.study_down,
            "ribbonFast" => &mut self.ribbon_fast,
            "ribbonSlow" => &mut self.ribbon_slow,
            "crosshair" => &mut self.crosshair,
            "labelBackground" => &mut self.label_background,
            "drawing" => &mut self.drawing,
            "drawingSelected" => &mut self.drawing_selected,
            "alert" => &mut self.alert,
            "tpo" => &mut self.tpo,
            "tpoOutside" => &mut self.tpo_outside,
            "tpoPoc" => &mut self.tpo_poc,
            _ => return false,
        };
        *slot = color;
        true
    }
}

// ---------------------------------------------------------------- indicator colours, worked out

/// WCAG's relative luminance.
fn luminance(c: Color) -> f64 {
    let linear = |c: u8| {
        let v = f64::from(c) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { (((v + 0.055) / 1.055).ln() * 2.4).exp() }
    };
    0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
}

/// WCAG's contrast ratio, 1 to 21.
pub fn contrast(a: Color, b: Color) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Hue (0 to 6), saturation and lightness (0 to 1).
fn hsl(c: Color) -> (f64, f64, f64) {
    let [r, g, b] = [c.r, c.g, c.b].map(|v| f64::from(v) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d == 0.0 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r { ((g - b) / d).rem_euclid(6.0) } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    (h, s, l)
}

fn from_hsl(h: f64, s: f64, l: f64) -> Color {
    let l = l.clamp(0.0, 1.0);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s.clamp(0.0, 1.0);
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let ch = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color { r: ch(r), g: ch(g), b: ch(b), a: 255 }
}

fn mix(a: Color, b: Color, t: f64) -> Color {
    let ch = |x: u8, y: u8| (f64::from(x) + (f64::from(y) - f64::from(x)) * t).round() as u8;
    Color { r: ch(a.r, b.r), g: ch(a.g, b.g), b: ch(a.b, b.b), a: 255 }
}

/// `c` at lightness `l`, then lighter (on a dark chart) or darker until it stands `min` apart from `bg`.
fn standing(c: Color, l: f64, bg: Color, min: f64, dark: bool) -> Color {
    let (h, s, _) = hsl(c);
    let mut l = l;
    let mut out = from_hsl(h, s, l);
    for _ in 0..50 {
        if contrast(out, bg) >= min {
            break;
        }
        l = if dark { (l + 0.02).min(1.0) } else { (l - 0.02).max(0.0) };
        out = from_hsl(h, s, l);
    }
    out
}

/// How far apart two hues are, in sixths of a turn (0 to 3).
fn hue_gap(a: f64, b: f64) -> f64 {
    let d = (a - b).abs() % 6.0;
    d.min(6.0 - d)
}

/// Up and down as a ramp can be made of each and told apart: a grey side (white or black
/// candles) takes TradingView's blue or green for up, its red or orange for down, whichever
/// is further in hue from the other side; both grey, blue and red, as the Pine scripts have them.
fn told_apart(up: Color, down: Color) -> (Color, Color) {
    let chroma = |c: Color| f64::from(c.r.max(c.g).max(c.b)) / 255.0 - f64::from(c.r.min(c.g).min(c.b)) / 255.0;
    let (ups, downs) = ([Color::hex(0x2962ff), Color::hex(0x4caf50)], [Color::hex(0xf23645), Color::hex(0xff9800)]);
    let furthest = |from: Color, pick: [Color; 2]| if hue_gap(hsl(pick[0]).0, hsl(from).0) >= hue_gap(hsl(pick[1]).0, hsl(from).0) { pick[0] } else { pick[1] };
    match (chroma(up) >= 0.12, chroma(down) >= 0.12) {
        (true, true) if hue_gap(hsl(up).0, hsl(down).0) >= 0.5 => (up, down),
        (true, false) => (up, furthest(up, downs)),
        (false, true) => (furthest(down, ups), down),
        _ => (ups[0], downs[0]),
    }
}

/// The indicator colours a theme does not set, from its background, its studies' up and down
/// and its study colours, in `INDICATOR_INKS` order. Each line stands 3:1 from the background
/// (WCAG's for graphics), the strongest ink 7:1, the neutral greys 2.5:1. The up and down ramps
/// stand 3, 2.4, 1.7 and 1.3:1, as areas laid over each other are told apart from each other
/// more than from the background: on a dark chart they run pale to deep, on a light one deep to
/// pale, so the first always stands out most, as TradingView's "Dark" and "Light" sets for
/// Trend Strength do. Up and down too alike to tell apart (`told_apart`) take TradingView's.
/// `web/src/lib/inks.ts` works out the same.
pub fn derive_inks(bg: Color, up: Color, down: Color, palette: &[Color; 6]) -> [Color; INKS] {
    let (up, down) = told_apart(up, down);
    let dark = luminance(bg) < 0.179;
    let ramp: [(f64, f64); 4] = if dark { [(0.86, 3.0), (0.74, 2.4), (0.60, 1.7), (0.42, 1.3)] } else { [(0.30, 3.0), (0.42, 2.4), (0.58, 1.7), (0.76, 1.3)] };
    let (white, black) = (Color::hex(0xffffff), Color::hex(0x000000));
    let toward = if dark { white } else { black };
    let neutral = mix(bg, toward, 0.45);
    let neutral = standing(neutral, hsl(neutral).2, bg, 2.5, dark);
    let fore = mix(bg, toward, 0.85);
    let fore = standing(fore, hsl(fore).2, bg, 7.0, dark);
    let line = |c: Color| standing(c, hsl(c).2, bg, 3.0, dark);
    let mut out = [neutral; INKS];
    for (k, (l, min)) in ramp.iter().enumerate() {
        out[k] = standing(up, *l, bg, *min, dark);
        out[4 + k] = standing(down, *l, bg, *min, dark);
    }
    out[8] = neutral;
    out[9] = line(palette[2]);
    out[10] = line(palette[5]);
    out[11] = line(palette[3]);
    out[12] = line(palette[0]);
    out[13] = fore;
    out[14] = fore;
    out[15] = line(Color::hex(0xffb406));
    out[16] = line(Color::hex(0xda1ee7));
    out[17] = neutral;
    out[18] = neutral;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(c: Color) -> String {
        format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
    }

    /// A light chart: TradingView's white, its teal and red, the classic study colours.
    fn light() -> Theme {
        let mut t = Theme::default();
        for (k, v) in [("background", "#ffffff"), ("studyUp", "#089981"), ("studyDown", "#f23645"), ("study0", "#2962ff"), ("study1", "#9c27b0"), ("study2", "#ff9800"), ("study3", "#00bcd4"), ("study4", "#e91e63"), ("study5", "#4caf50")] {
            assert!(t.set(k, v));
        }
        t
    }

    #[test]
    fn indicator_colours_are_worked_out_to_stand_out_and_a_theme_may_set_its_own() {
        for t in [Theme::default(), light()] {
            let c = t.ink_colors;
            for (i, ink) in c.iter().enumerate() {
                let min = match tradoor_core::studies::INDICATOR_INKS[i] {
                    "bull2" | "bear2" => 2.4,
                    "bull3" | "bear3" => 1.7,
                    "bull4" | "bear4" => 1.3,
                    "neutral" | "zone" | "level" => 2.5,
                    "fore" | "line5" => 7.0,
                    _ => 3.0,
                };
                assert!(contrast(*ink, t.background) >= min, "{} {} on {}", tradoor_core::studies::INDICATOR_INKS[i], hex(*ink), hex(t.background));
            }
        }
        // The same numbers web/src/lib/inks.test.ts holds the page's working to.
        assert_eq!(Theme::default().ink_colors.map(hex).join(" "), "#dae8cf #bbd4a6 #96bc76 #689046 #f1cbc5 #e59f94 #d76b5b #ad3b2a #7b7b7b #ffd166 #9ae66e #4ecdc4 #7fb2ff #dbdbdb #dbdbdb #ffb406 #da1ee7 #7b7b7b #7b7b7b");
        assert_eq!(light().ink_colors.map(hex).join(" "), "#08917b #0ab89b #0cdfbc #6ef7e1 #900914 #c90d1c #f23645 #f88c95 #8c8c8c #d68000 #49a84d #00a1b5 #2962ff #262626 #262626 #be8400 #da1ee7 #8c8c8c #8c8c8c");
        // Grey candles: TradingView's blue and red; white up over blue down: its green for up.
        let classic = ["#2962ff", "#9c27b0", "#ff9800", "#00bcd4", "#e91e63", "#4caf50"].map(|c| Color::parse(c).unwrap());
        let hexes = |bg, up, down| derive_inks(Color::parse(bg).unwrap(), Color::parse(up).unwrap(), Color::parse(down).unwrap(), &classic).map(hex).join(" ");
        assert_eq!(hexes("#4a4a4a", "#808080", "#010101"), "#b8cbff #7a9eff #3369ff #0044ff #fbbcc1 #f7828c #f33f4e #c90d1c #9b9b9b #ff9800 #4caf50 #00bcd4 #7096ff #e9e9e9 #e9e9e9 #ffb406 #e55fee #9b9b9b #9b9b9b");
        assert_eq!(hexes("#000000", "#ffffff", "#4f86f7"), "#cde9ce #a3d7a5 #71c174 #419544 #bbd0fc #80a8f9 #3c79f6 #0949cd #737373 #ff9800 #4caf50 #00bcd4 #2962ff #d9d9d9 #d9d9d9 #ffb406 #da1ee7 #737373 #737373");
        let mut t = Theme::default();
        assert!(t.set("inkBull1", "#123456"));
        assert_eq!(t.ink_by_id(10), Color::hex(0x123456));
        assert!(t.set("inkBull1", ""), "empty: worked out again");
        assert_eq!(t.ink_by_id(10), Theme::default().ink_by_id(10));
        assert!(!t.set("inkSideways", "#123456"));
        assert!(t.set("background", "#ffffff"));
        assert_ne!(t.ink_by_id(10), Theme::default().ink_by_id(10), "a light chart's ramp is its own");
    }

    #[test]
    fn a_study_takes_the_up_and_down_the_page_sends() {
        let mut t = Theme::default();
        assert_eq!((t.study_up, t.study_down), (t.bull, t.bear));
        assert!(t.set("studyUp", "#3fb68b") && t.set("studyDown", "#f0616d"));
        assert_eq!((t.study_up, t.study_down), (Color::hex(0x3fb68b), Color::hex(0xf0616d)));
    }

    #[test]
    fn a_measure_takes_the_studies_colours_until_the_page_sends_its_own() {
        let mut t = Theme::default();
        assert_eq!(t.measure_tones(), (t.study_up, t.study_down));
        assert!(t.set("studyUp", "#3fb68b"));
        assert_eq!(t.measure_tones().0, Color::hex(0x3fb68b));
        assert!(t.set("measureUp", "#1e7a5a") && t.set("measureDown", "#b02a37"));
        assert_eq!(t.measure_tones(), (Color::hex(0x1e7a5a), Color::hex(0xb02a37)));
        assert!(!t.set("measureSideways", "#ffffff"));
    }

    #[test]
    fn bold_text_is_a_switch_and_the_font_size_has_bounds() {
        let mut t = Theme::default();
        assert!(!t.font_bold);
        assert!(t.set("fontBold", "1") && t.font_bold);
        assert!(t.set("fontBold", "0") && !t.font_bold);
        assert!(t.set("fontPx", "14") && t.font_px == 14.0);
        assert!(!t.set("fontPx", "40"), "past 20 px is refused");
        assert_eq!(t.font_px, 14.0);
    }
}
