/**
 * Readable shades for whatever colours a theme picks. The page's greys, its
 * accent, up, down, amber and blue are all drawn as text on the panels, and on
 * a hovered or picked row (--surface-3) as well: a theme's own colour that
 * falls under WCAG's 4.5:1 there is moved, as little as it takes, towards the
 * text's side (lighter on a dark page, darker on a light one). App sets the
 * results on the page as CSS variables; styles.css holds the same for Stonky.
 */

export type Rgb = [number, number, number];

export function hexRgb(hex: string): Rgb {
  const h = hex.replace('#', '');
  const full = h.length === 3 ? [...h].map((c) => c + c).join('') : h.slice(0, 6);
  const n = parseInt(full, 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

/** A colour as the engine or a theme writes it: #rgb, #rrggbb(aa) or rgb(a)(); null for anything else. */
export function parseColour(css: string): Rgb | null {
  const s = css.trim();
  if (/^#([0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$/i.test(s)) return hexRgb(s);
  const m = s.match(/^rgba?\(\s*([\d.]+)[\s,]+([\d.]+)[\s,]+([\d.]+)/i);
  return m ? [Number(m[1]), Number(m[2]), Number(m[3])] : null;
}

const hexOf = (c: Rgb): string => `#${c.map((v) => Math.round(Math.min(255, Math.max(0, v))).toString(16).padStart(2, '0')).join('')}`;

const lin = (v: number): number => {
  const c = v / 255;
  return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
};
const gam = (v: number): number => 255 * (v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055);

/** WCAG relative luminance. */
export function luminance(c: Rgb): number {
  return 0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2]);
}

/** WCAG contrast ratio, 1 to 21. */
export function contrast(a: Rgb | string, b: Rgb | string): number {
  const la = luminance(typeof a === 'string' ? hexRgb(a) : a);
  const lb = luminance(typeof b === 'string' ? hexRgb(b) : b);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

type Lab = [number, number, number];

function toLab(c: Rgb): Lab {
  const r = lin(c[0]);
  const g = lin(c[1]);
  const b = lin(c[2]);
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return [0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s, 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s, 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s];
}

function fromLab([L, A, B]: Lab): Rgb {
  const l = (L + 0.3963377774 * A + 0.2158037573 * B) ** 3;
  const m = (L - 0.1055613458 * A - 0.0638541728 * B) ** 3;
  const s = (L - 0.0894841775 * A - 1.291485548 * B) ** 3;
  return [gam(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s), gam(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s), gam(-0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s)];
}

/** CSS `color-mix(in oklab, a p, b)`, p from 0 to 1. */
export function mix(a: Rgb, b: Rgb, p: number): Rgb {
  const x = toLab(a);
  const y = toLab(b);
  return fromLab([x[0] * p + y[0] * (1 - p), x[1] * p + y[1] * (1 - p), x[2] * p + y[2] * (1 - p)]).map((v) => Math.round(Math.min(255, Math.max(0, v)))) as Rgb;
}

/** The least share of `text` in a mix with `surface` that reads at `bar` on every one of `on`, no less than `floor`. */
function share(text: Rgb, surface: Rgb, on: Rgb[], bar: number, floor: number): number {
  for (let p = floor; p < 1; p += 0.01) if (on.every((o) => contrast(mix(text, surface, p), o) >= bar)) return p;
  return 1;
}

/** `colour`, its lightness moved towards `toward` until it reads at `bar` on each of `on`; unchanged when it already does. */
export function readable(colour: string | Rgb, on: Rgb[], toward: Rgb, bar = 4.5): string {
  const c = typeof colour === 'string' ? hexRgb(colour) : colour;
  if (on.every((o) => contrast(c, o) >= bar)) return hexOf(c);
  const lab = toLab(c);
  const goal = toLab(toward)[0];
  for (let t = 0.02; t <= 1.0001; t += 0.02) {
    // Lightness first, the hue kept; the chroma eases off near the end so the colour stays in gamut.
    const L = lab[0] + (goal - lab[0]) * t;
    const keep = t < 0.6 ? 1 : 1 - (t - 0.6) * 1.5;
    const out = fromLab([L, lab[1] * keep, lab[2] * keep]).map((v) => Math.round(Math.min(255, Math.max(0, v)))) as Rgb;
    if (on.every((o) => contrast(out, o) >= bar)) return hexOf(out);
  }
  return hexOf(toward);
}

/** A measure's up and down on the chart (`studyTones`), each moved until its box and arrows
 *  read at 3:1 on the chart's background (WCAG 1.4.11): towards white on a dark chart, black on a
 *  light one. Its label sits on the colour in near-black or near-white, whichever reads (the engine's `ink`). */
export function measureTones(up: string, down: string, background: string): [string, string] {
  const bg = hexRgb(background);
  const toward: Rgb = luminance(bg) > 0.18 ? [0, 0, 0] : [255, 255, 255];
  return [readable(up, [bg], toward, 3), readable(down, [bg], toward, 3)];
}

export interface PageColours {
  primary: string;
  bg: string;
  surface: string;
  text: string;
  bull: string;
  bear: string;
  light: boolean;
}

/** The page's CSS variables that keep every text readable on these colours. */
export function readableTokens(c: PageColours): Record<string, string> {
  const text = hexRgb(c.text);
  const surface = hexRgb(c.surface);
  const bg = hexRgb(c.bg);
  // What text sits on: the page, the panels, a hovered row and a picked one (styles.css mixes the last two).
  const grounds = [bg, surface, mix(surface, text, 0.96), mix(surface, text, 0.92)];
  // Faint (--dim) reads at 4.5:1 on all of them; secondary (--muted) half way from there to the text.
  const dim = share(text, surface, grounds, 4.5, c.light ? 0.58 : 0.33);
  const muted = Math.max(c.light ? 0.75 : 0.55, dim + (1 - dim) * 0.45);
  const toward = c.light ? ([0, 0, 0] as Rgb) : ([255, 255, 255] as Rgb);
  return {
    '--muted': hexOf(mix(text, surface, muted)),
    '--dim': hexOf(mix(text, surface, dim)),
    // Read on the page's colour too, so the page's colour reads on them where they fill a picked button.
    '--primary': readable(c.primary, grounds, toward),
    '--bull': readable(c.bull, grounds, toward),
    '--bear': readable(c.bear, grounds, toward),
    '--warn': readable('#ffc247', grounds, toward),
    '--info': readable('#5ab6ff', grounds, toward),
    '--alert': readable('#22ab94', grounds, toward),
    // The link groups' colours, on the tabs and the symbol bars.
    '--link-green': readable('#aafd35', grounds, toward),
    '--link-blue': readable('#5ab6ff', grounds, toward),
    '--link-red': readable('#ff5f6d', grounds, toward),
    '--link-yellow': readable('#ffc247', grounds, toward),
  };
}
