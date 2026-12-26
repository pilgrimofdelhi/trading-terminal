/**
 * The theme's indicator colours (crates/core studies `INDICATOR_INKS`): what a
 * built-in indicator draws in, by meaning rather than by value — the up and down
 * ramps, neutral, a set of lines, the strongest ink, a climax's dots, a zone and
 * a level. A theme sets any of them under `inkBull1` and the like (Settings,
 * Theme, Indicator colours); the rest are worked out from its background, its
 * studies' up and down and its study colours, here as crates/render theme.rs
 * `derive_inks` does, so Settings shows what the chart draws. A script names
 * them `themebull1` … `themespark`, and holds each as `0x0001IIAA` (its id and
 * opacity); `upcolor`, `downcolor`, `themetext` and `theme1`–`theme6` are 1 to 9.
 * Loaded with Settings and an indicator's settings alone.
 */
import { CHART_THEME, INK_THEME, studyTones, UI_THEME } from './theme';

/** Each colour's name after `theme` in a script, its theme key and its label, in id order from 10. */
export const INKS: readonly { name: string; key: string; label: string; tip: string }[] = [
  ['bull1', 'Up 1', 'The strongest up shade. It is pale on a dark chart and deep on a light one.'],
  ['bull2', 'Up 2', 'The up colour for lines, candles and ribbons'],
  ['bull3', 'Up 3', 'A softer up shade, for areas and the RSI Ribbon’s middle line'],
  ['bull4', 'Up 4', 'The softest up shade, for the slowest area in Trend Strength'],
  ['bear1', 'Down 1', 'The strongest down shade. It is pale on a dark chart and deep on a light one.'],
  ['bear2', 'Down 2', 'The down colour for lines, candles and ribbons'],
  ['bear3', 'Down 3', 'A softer down shade'],
  ['bear4', 'Down 4', 'The softest down shade'],
  ['neutral', 'Neutral', 'The neutral colour, for stretches where a ribbon is mixed'],
  ['line1', 'Line 1', 'The EMA Ribbon’s first average, and the second line in other indicators'],
  ['line2', 'Line 2', 'The EMA Ribbon’s second average'],
  ['line3', 'Line 3', 'The EMA Ribbon’s third average'],
  ['line4', 'Line 4', 'The EMA Ribbon’s fourth average, and the main line in most indicators'],
  ['line5', 'Line 5', 'The EMA Ribbon’s slowest average'],
  ['fore', 'Ink', 'The strongest line and text colour, for the RSI Ribbon’s EMA and the figures in the DPZ table'],
  ['high', 'Climax high', 'The dot at a 52-week high'],
  ['low', 'Climax low', 'The dot at a 52-week low'],
  ['zone', 'Zone', 'The fill inside a band, such as the RSI Ribbon’s neutral zone'],
  ['level', 'Level', 'Level lines, such as a zero line'],
  ['signal', 'Signal', 'Highlighted bars, such as the blue pivot days in Pocket Pivot Volume'],
  ['quiet', 'Quiet', 'A second marker colour, such as the orange dry-up days in Pocket Pivot Volume'],
  ['spark', 'Spark', 'A third marker colour, such as the purple Bull Snort in Pocket Pivot Volume'],
].map(([name, label, tip], i) => ({ name: name!, key: INK_THEME[i]!, label: label!, tip: tip! }));
const FIRST = 10;

type Rgb = [number, number, number];
const parse = (hex: string): Rgb => {
  const v = parseInt(hex.slice(1, 7), 16);
  return [(v >> 16) & 255, (v >> 8) & 255, v & 255];
};
const hex = (c: Rgb): string => `#${c.map((v) => v.toString(16).padStart(2, '0')).join('')}`;

function luminance(c: Rgb): number {
  const lin = (v: number) => {
    const x = v / 255;
    return x <= 0.04045 ? x / 12.92 : Math.exp(Math.log((x + 0.055) / 1.055) * 2.4);
  };
  return 0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2]);
}

/** WCAG's contrast ratio, 1 to 21. */
export function contrastOf(a: string, b: string): number {
  const [x, y] = [luminance(parse(a)), luminance(parse(b))];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

function hsl(c: Rgb): [number, number, number] {
  const [r, g, b] = c.map((v) => v / 255) as Rgb;
  const [max, min] = [Math.max(r, g, b), Math.min(r, g, b)];
  const l = (max + min) / 2;
  const d = max - min;
  if (d === 0) return [0, 0, l];
  const s = d / (1 - Math.abs(2 * l - 1));
  const h = max === r ? ((((g - b) / d) % 6) + 6) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return [h, s, l];
}

function fromHsl(h: number, s: number, l: number): Rgb {
  l = Math.min(1, Math.max(0, l));
  const c = (1 - Math.abs(2 * l - 1)) * Math.min(1, Math.max(0, s));
  const x = c * (1 - Math.abs((h % 2) - 1));
  const sector = Math.trunc(h);
  const [r, g, b] = sector === 0 ? [c, x, 0] : sector === 1 ? [x, c, 0] : sector === 2 ? [0, c, x] : sector === 3 ? [0, x, c] : sector === 4 ? [x, 0, c] : [c, 0, x];
  const m = l - c / 2;
  const ch = (v: number) => Math.min(255, Math.max(0, Math.round((v + m) * 255)));
  return [ch(r), ch(g), ch(b)];
}

const mix = (a: Rgb, b: Rgb, t: number): Rgb => [0, 1, 2].map((i) => Math.round(a[i]! + (b[i]! - a[i]!) * t)) as Rgb;

function standing(c: Rgb, l: number, bg: Rgb, min: number, dark: boolean): Rgb {
  const [h, s] = hsl(c);
  let out = fromHsl(h, s, l);
  for (let k = 0; k < 50 && contrastOf(hex(out), hex(bg)) < min; k += 1) {
    l = dark ? Math.min(1, l + 0.02) : Math.max(0, l - 0.02);
    out = fromHsl(h, s, l);
  }
  return out;
}

const hueGap = (a: number, b: number) => {
  const d = Math.abs(a - b) % 6;
  return Math.min(d, 6 - d);
};

const chroma = (c: Rgb) => Math.max(...c) / 255 - Math.min(...c) / 255;
const hued = (c: Rgb) => chroma(c) >= 0.12;

/** Up and down as two ramps can be told apart, each its candle's hue: crates/render `told_apart`. */
function toldApart(up: Rgb, down: Rgb): [Rgb, Rgb] {
  const vivid = (c: Rgb): Rgb => {
    const [h, s, l] = hsl(c);
    return s >= 0.5 ? c : fromHsl(h, 0.5, l);
  };
  const [cu, cd] = [hued(up), hued(down)];
  if (cu && cd && hueGap(hsl(up)[0], hsl(down)[0]) >= 0.5) return [up, down];
  if (cu && !cd) return [vivid(up), down];
  if (!cu && cd) return [up, vivid(down)];
  return [[41, 98, 255], [242, 54, 69]];
}

/** A 52-week climax's dots, clear of the ramps' hues: crates/render `climax_dots`. */
function climaxDots(up: Rgb, down: Rgb): [Rgb, Rgb] {
  const hue = (c: Rgb) => (hued(c) ? hsl(c)[0] : null);
  const pick = (from: number[], own: number | null, other: (number | null)[]): Rgb => {
    const all = from.map((v): Rgb => [(v >> 16) & 255, (v >> 8) & 255, v & 255]);
    const clear = (c: Rgb) => (own === null || hueGap(hsl(c)[0], own) >= 0.6) && other.every((o) => o === null || hueGap(hsl(c)[0], o) >= 0.25);
    return all.find(clear) ?? all[0]!;
  };
  const high = pick([0xffb406, 0x00c2d6, 0xb6e000], hue(up), [hue(down)]);
  return [high, pick([0xda1ee7, 0xff6d00, 0x8c5cff], hue(down), [hue(up), hsl(high)[0]])];
}

/** Three marker colours clear of the up and down hues and of each other: crates/render `markers`. */
function markers(up: Rgb, down: Rgb): Rgb[] {
  const lists = [[0x2962ff, 0x00b8d4, 0x7c4dff], [0xff9800, 0xffd600, 0xff6d00], [0xb04dff, 0xff4fd8, 0x00c2d6]];
  const taken = [up, down].filter(hued).map((c) => hsl(c)[0]);
  return lists.map((from) => {
    const gap = (c: Rgb) => taken.reduce((m, t) => Math.min(m, hueGap(hsl(c)[0], t)), 3);
    const all = from.map((v): Rgb => [(v >> 16) & 255, (v >> 8) & 255, v & 255]);
    const c = all.find((x) => gap(x) >= 0.4) ?? all.reduce((a, b) => (gap(b) > gap(a) ? b : a), all[0]!);
    taken.push(hsl(c)[0]);
    return c;
  });
}

/** Each indicator colour a theme does not set, from its background, up, down and study colours: crates/render `derive_inks`. */
export function deriveInks(background: string, upColour: string, downColour: string, palette: readonly string[]): string[] {
  const [up, down] = toldApart(parse(upColour), parse(downColour));
  const bg = parse(background);
  const dark = luminance(bg) < 0.179;
  const ramp: [number, number][] = dark ? [[0.86, 3], [0.74, 2.4], [0.6, 1.7], [0.42, 1.3]] : [[0.3, 3], [0.42, 2.4], [0.58, 1.7], [0.76, 1.3]];
  const toward: Rgb = dark ? [255, 255, 255] : [0, 0, 0];
  const grey = mix(bg, toward, hued(up) && hued(down) ? 0.45 : 0.3);
  const neutral = standing(grey, hsl(grey)[2], bg, 2.5, dark);
  const ink = mix(bg, toward, 0.85);
  const fore = standing(ink, hsl(ink)[2], bg, 7, dark);
  const line = (c: Rgb) => standing(c, hsl(c)[2], bg, 3, dark);
  const p = palette.map(parse);
  const [high, low] = climaxDots(up, down);
  const out: Rgb[] = [
    ...ramp.map(([l, min]) => standing(up, l, bg, min, dark)),
    ...ramp.map(([l, min]) => standing(down, l, bg, min, dark)),
    neutral,
    line(p[2]!),
    line(p[5]!),
    line(p[3]!),
    line(p[0]!),
    fore,
    fore,
    line(high),
    line(low),
    neutral,
    neutral,
    ...markers(up, down).map(line),
  ];
  return out.map(hex);
}

/** A theme's colour by name, as the page holds the workspace's (or a chart's) theme. */
export type ThemeRead = (name: string) => string;

/** A theme's value, the default where it sets none. */
export const themeReader =
  (theme: Readonly<Record<string, string | undefined>>): ThemeRead =>
  (name) =>
    theme[name] ?? CHART_THEME.find((t) => t.name === name)?.value ?? UI_THEME.find((t) => t.name === name)?.value ?? '';

/** Every indicator colour of a theme as the chart draws it: the theme's own where set, else worked out. */
export function themeInks(get: ThemeRead): string[] {
  const [up, down] = studyTones(get);
  const derived = deriveInks(get('background'), up, down, [0, 1, 2, 3, 4, 5].map((i) => get(`study${i}`)));
  return INKS.map((ink, i) => (/^#[0-9a-f]{6}/i.test(get(ink.key)) ? get(ink.key).slice(0, 7) : derived[i]!));
}

/** A script's theme colour (`0x0001IIAA`, or 1 to 9): its id and opacity, else null for a colour of its own. */
export function inkOf(code: number): { id: number; alpha: number } | null {
  if (code >= 1 && code <= 9 && Number.isInteger(code)) return { id: code, alpha: 255 };
  if (Math.floor(code / 65536) === 1 && ((code >> 8) & 255) >= 1) return { id: (code >> 8) & 255, alpha: code & 255 };
  return null;
}

/** What a script's colour is drawn in, `#rrggbb` and its opacity as two hex digits: a theme's as this theme has it. */
export function drawnAs(code: number, get: ThemeRead): string {
  const ink = inkOf(code);
  if (!ink) return `#${(Math.floor(code / 256) >>> 0).toString(16).padStart(6, '0')}${(code & 255).toString(16).padStart(2, '0')}`;
  const [up, down] = studyTones(get);
  const base = ink.id === 1 ? up : ink.id === 2 ? down : ink.id === 3 ? get('text') : ink.id <= 9 ? get(`study${ink.id - 4}`) : (themeInks(get)[ink.id - FIRST] ?? get('text'));
  return `${base.slice(0, 7)}${ink.alpha.toString(16).padStart(2, '0')}`;
}

/** The theme's name for a script's colour, where it is one: `Up 2`, `Text`. */
export function inkLabel(code: number): string | null {
  const ink = inkOf(code);
  if (!ink) return null;
  return ink.id === 1 ? 'Up' : ink.id === 2 ? 'Down' : ink.id === 3 ? 'Text' : ink.id <= 9 ? `Study ${ink.id - 3}` : (INKS[ink.id - FIRST]?.label ?? null);
}
