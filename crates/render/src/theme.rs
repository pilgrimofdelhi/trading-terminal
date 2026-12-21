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

fn chroma(c: Color) -> f64 {
    f64::from(c.r.max(c.g).max(c.b)) / 255.0 - f64::from(c.r.min(c.g).min(c.b)) / 255.0
}

/// Whether a colour has a hue to speak of: white, black and greys (Crayons' white candles) have none.
fn hued(c: Color) -> bool {
    chroma(c) >= 0.12
}

/// Up and down as two ramps can be made of each and told apart. Each side keeps its own
/// candle's hue, a grey one (white or black candles) a ramp of greys; where one side is grey,
/// the other is made at least half saturated, so colour against grey reads at a glance. Both
/// grey, or both hued alike: TradingView's blue and red, as the Pine scripts have them.
fn told_apart(up: Color, down: Color) -> (Color, Color) {
    let vivid = |c: Color| {
        let (h, s, l) = hsl(c);
        if s >= 0.5 { c } else { from_hsl(h, 0.5, l) }
    };
    match (hued(up), hued(down)) {
        (true, true) if hue_gap(hsl(up).0, hsl(down).0) >= 0.5 => (up, down),
        (true, false) => (vivid(up), down),
        (false, true) => (up, vivid(down)),
        _ => (Color::hex(0x2962ff), Color::hex(0xf23645)),
    }
}

/// A 52-week climax's dot: the first of these hues a tenth of a turn and more from its own side's
/// ramp (the high's the up ramp, as it sits by the up shades), a twenty-fourth from the other's
/// and from the other dot (amber, else cyan or lime for a high; magenta, else orange or violet for
/// a low), so a dot is never taken for a ramp's shade: purple down candles take an orange low,
/// amber ones a cyan high.
fn climax_dots(up: Color, down: Color) -> (Color, Color) {
    let hue = |c: Color| hued(c).then(|| hsl(c).0);
    let pick = |from: [u32; 3], own: Option<f64>, other: [Option<f64>; 2]| {
        let clear = |c: Color| {
            let h = hsl(c).0;
            own.is_none_or(|o| hue_gap(h, o) >= 0.6) && other.iter().flatten().all(|o| hue_gap(h, *o) >= 0.25)
        };
        from.map(Color::hex).into_iter().find(|c| clear(*c)).unwrap_or(Color::hex(from[0]))
    };
    let high = pick([0xffb406, 0x00c2d6, 0xb6e000], hue(up), [hue(down), None]);
    (high, pick([0xda1ee7, 0xff6d00, 0x8c5cff], hue(down), [hue(up), Some(hsl(high).0)]))
}

/// Three marker colours (`signal`, `quiet`, `spark`): blue, orange and purple as TradingView's
/// volume scripts draw them, each the first of its list a fifteenth of a turn and more from the
/// up and down hues and from the markers before it, else the one of its list farthest from them
/// all, so a marked bar is never taken for an up or a down one: a blue down candle takes a cyan
/// signal, a brick one keeps its orange, an amber one a yellow or a further hue.
fn markers(up: Color, down: Color) -> [Color; 3] {
    let lists: [[u32; 3]; 3] = [[0x2962ff, 0x00b8d4, 0x7c4dff], [0xff9800, 0xffd600, 0xff6d00], [0xb04dff, 0xff4fd8, 0x00c2d6]];
    let mut taken: Vec<f64> = [up, down].into_iter().filter(|c| hued(*c)).map(|c| hsl(c).0).collect();
    lists.map(|from| {
        let gap = |c: Color| taken.iter().map(|t| hue_gap(hsl(c).0, *t)).fold(3.0, f64::min);
        let all = from.map(Color::hex);
        let c = all.into_iter().find(|c| gap(*c) >= 0.4).unwrap_or_else(|| all.into_iter().fold(all[0], |a, b| if gap(b) > gap(a) { b } else { a }));
        taken.push(hsl(c).0);
        c
    })
}

/// The indicator colours a theme does not set, from its background, its studies' up and down
/// and its study colours, in `INDICATOR_INKS` order. Each line stands 3:1 from the background
/// (WCAG's for graphics), the strongest ink 7:1, the neutral greys 2.5:1. The up and down ramps
/// are the candles' own hues (`told_apart`) and stand 3, 2.4, 1.7 and 1.3:1, as areas laid over
/// each other are told apart from each other more than from the background: on a dark chart
/// they run pale to deep, on a light one deep to pale, so the first always stands out most, as
/// TradingView's "Dark" and "Light" sets for Trend Strength do. Where a ramp is grey, neutral
/// steps back (2.5:1 from a nearer grey) to stay quieter than it. The lines are the theme's study
/// colours, always in the same order; the climax dots keep clear of the ramps' hues.
/// `web/src/lib/inks.ts` works out the same, held to the same numbers (inks-vectors.json).
pub fn derive_inks(bg: Color, up: Color, down: Color, palette: &[Color; 6]) -> [Color; INKS] {
    let (up, down) = told_apart(up, down);
    let dark = luminance(bg) < 0.179;
    let ramp: [(f64, f64); 4] = if dark { [(0.86, 3.0), (0.74, 2.4), (0.60, 1.7), (0.42, 1.3)] } else { [(0.30, 3.0), (0.42, 2.4), (0.58, 1.7), (0.76, 1.3)] };
    let (white, black) = (Color::hex(0xffffff), Color::hex(0x000000));
    let toward = if dark { white } else { black };
    let neutral = mix(bg, toward, if hued(up) && hued(down) { 0.45 } else { 0.3 });
    let neutral = standing(neutral, hsl(neutral).2, bg, 2.5, dark);
    let fore = mix(bg, toward, 0.85);
    let fore = standing(fore, hsl(fore).2, bg, 7.0, dark);
    let line = |c: Color| standing(c, hsl(c).2, bg, 3.0, dark);
    let mut out = [neutral; INKS];
    for (k, (l, min)) in ramp.iter().enumerate() {
        out[k] = standing(up, *l, bg, *min, dark);
        out[4 + k] = standing(down, *l, bg, *min, dark);
    }
    let (high, low) = climax_dots(up, down);
    out[8] = neutral;
    out[9] = line(palette[2]);
    out[10] = line(palette[5]);
    out[11] = line(palette[3]);
    out[12] = line(palette[0]);
    out[13] = fore;
    out[14] = fore;
    out[15] = line(high);
    out[16] = line(low);
    out[17] = neutral;
    out[18] = neutral;
    for (k, m) in markers(up, down).into_iter().enumerate() {
        out[19 + k] = line(m);
    }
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
        // Stonky's own, as the page works them out (web/src/lib/inks.test.ts reads the same vectors).
        assert_eq!(Theme::default().ink_colors.map(hex).join(" "), "#dae8cf #bbd4a6 #96bc76 #689046 #f1cbc5 #e59f94 #d76b5b #ad3b2a #7b7b7b #ffd166 #9ae66e #4ecdc4 #7fb2ff #dbdbdb #dbdbdb #ffb406 #da1ee7 #7b7b7b #7b7b7b #2962ff #ff9800 #b04dff");
        let mut t = Theme::default();
        assert!(t.set("inkBull1", "#123456"));
        assert_eq!(t.ink_by_id(10), Color::hex(0x123456));
        assert!(t.set("inkBull1", ""), "empty: worked out again");
        assert_eq!(t.ink_by_id(10), Theme::default().ink_by_id(10));
        assert!(!t.set("inkSideways", "#123456"));
        assert!(t.set("background", "#ffffff"));
        assert_ne!(t.ink_by_id(10), Theme::default().ink_by_id(10), "a light chart's ramp is its own");
    }

    /// Every theme's inputs and some edge cases, and what both this and web/src/lib/inks.ts work out from them.
    fn vectors() -> Vec<(Vec<Color>, String)> {
        include_str!("inks-vectors.json")
            .split('"')
            .skip(1)
            .step_by(2)
            .map(|row| {
                let (given, want) = row.split_once(" = ").expect("given = wanted");
                (given.split(' ').map(|c| Color::parse(c).unwrap()).collect(), want.to_string())
            })
            .collect()
    }

    #[test]
    fn the_page_and_the_chart_work_the_same_colours_out() {
        let rows = vectors();
        assert!(rows.len() >= 26);
        for (given, want) in rows {
            let palette: [Color; 6] = given[3..9].try_into().unwrap();
            assert_eq!(derive_inks(given[0], given[1], given[2], &palette).map(hex).join(" "), want, "from {}", given.iter().map(|c| hex(*c)).collect::<Vec<_>>().join(" "));
        }
    }

    #[test]
    fn each_ramp_is_its_candles_hue_and_a_grey_candle_a_grey_ramp() {
        let classic = ["#2962ff", "#9c27b0", "#ff9800", "#00bcd4", "#e91e63", "#4caf50"].map(|c| Color::parse(c).unwrap());
        let hue_of = |c: Color| hsl(c).0;
        // Cobalt Night: white over blue. Up is a ramp of greys, not some other theme's green.
        let c = derive_inks(Color::hex(0x000000), Color::hex(0xffffff), Color::hex(0x4f86f7), &classic);
        assert!(c[..4].iter().all(|g| g.r == g.g && g.g == g.b), "greys: {}", c[..4].iter().map(|c| hex(*c)).collect::<Vec<_>>().join(" "));
        assert!(c[4..8].iter().all(|b| hue_gap(hue_of(*b), hue_of(Color::hex(0x4f86f7))) < 0.1), "the candles' blue");
        // Neutral stays quieter than the grey ramp's first three shades.
        assert!(c[..3].iter().all(|g| contrast(*g, Color::hex(0)) > contrast(c[8], Color::hex(0)) + 1.0));
        // A greyish blue beside a grey is made at least half saturated, its hue kept.
        let (_, down) = told_apart(Color::hex(0xf7f7f7), Color::hex(0x8396b1));
        assert!(hsl(down).1 >= 0.49 && hue_gap(hue_of(down), hue_of(Color::hex(0x8396b1))) < 0.05);
        // Both grey: TradingView's blue and red.
        assert_eq!(told_apart(Color::hex(0x808080), Color::hex(0x010101)), (Color::hex(0x2962ff), Color::hex(0xf23645)));
        // The dots keep clear of the ramps: amber down candles, a cyan high; purple ones, an orange low.
        assert_eq!(climax_dots(Color::hex(0xffffff), Color::hex(0xf57c00)).0, Color::hex(0x00c2d6));
        assert_eq!(climax_dots(Color::hex(0x6c6c7a), Color::hex(0x673ab7)).1, Color::hex(0xff6d00));
        assert_eq!(climax_dots(Color::hex(0x089981), Color::hex(0xf23645)), (Color::hex(0xffb406), Color::hex(0xda1ee7)), "TradingView's, where they are clear");
        // The markers: blue, orange and purple where clear of up and down, else a hue that is.
        assert_eq!(markers(Color::hex(0x089981), Color::hex(0xf23645)), [0x2962ff, 0xff9800, 0xb04dff].map(Color::hex));
        assert_eq!(markers(Color::hex(0xffffff), Color::hex(0x4f86f7))[0], Color::hex(0x00b8d4), "blue down candles: a cyan signal");
        assert_eq!(markers(Color::hex(0xffffff), Color::hex(0xf57c00))[1], Color::hex(0xffd600), "amber down candles: a yellow dry-up");
        assert_eq!(markers(Color::hex(0x6c6c7a), Color::hex(0x673ab7))[2], Color::hex(0xff4fd8), "purple down candles: a pink snort");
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
