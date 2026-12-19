/**
 * The Screener picture's colours (lib/sheet-draw), every one the theme's: its
 * surface, text, border, up and down, and shades mixed from them in oklab as
 * CSS's `color-mix` does. The figures that sit on the cells' tints are moved
 * toward the text, as little as it takes, until they read at 4.5:1 on the
 * strongest tint; the tints themselves are never weakened. Nothing here touches
 * the page: tested on its own against every theme.
 */
import { contrast, hexRgb, luminance, mix, readable } from './contrast';
import { TINT_MOST } from './sheet-rows';

type Rgb = [number, number, number];

/** The sheet's colours, as `rgb(…)`. */
export interface Ink {
  surface: string;
  text: string;
  up: string;
  down: string;
  /** Labels and quiet figures: the text over the surface. */
  mute: string;
  /** Rows' hairlines. */
  rule: string;
  /** The column heads' rule: the border with a little of the text. */
  head: string;
  /** The column heads' words, and their row's ground. */
  headText: string;
  headFill: string;
  /** A logo's place when there is none. */
  well: string;
  /** The table's figures, readable on the strongest tint of their side: signed, quiet, and plain (RS). */
  upNum: string;
  downNum: string;
  muteNum: string;
  textNum: string;
}

export const rgb = (c: Rgb): string => `rgb(${c[0]},${c[1]},${c[2]})`;
const bytes = (css: string): Rgb => (css.startsWith('#') ? hexRgb(css) : (css.match(/\d+/g)!.slice(0, 3).map(Number) as Rgb));

export interface InkSource {
  surface: Rgb;
  text: Rgb;
  border: Rgb;
  up: Rgb;
  down: Rgb;
}

/** A cell's ground for strength `t` (lib/sheet-rows `heatOf`): up's or down's colour `share` into the surface. */
export function tint(ink: Pick<Ink, 'surface' | 'up' | 'down'>, t: number, share: number): string {
  return rgb(mix(bytes(t > 0 ? ink.up : ink.down), bytes(ink.surface), share));
}

const reads = (c: Rgb, grounds: Rgb[]) => grounds.every((g) => contrast(c, g) >= 4.5);

/**
 * `colour` as it reads on `grounds`: itself when it reads at 4.5:1 on each,
 * else moved toward `text` until it does; on a mid-grey page, where even the
 * text falls short on a light tint, on toward white (or black on a light page).
 */
function onTints(colour: Rgb, grounds: Rgb[], text: Rgb, surface: Rgb): string {
  const toText = bytes(readable(colour, grounds, text));
  if (reads(toText, grounds)) return rgb(toText);
  const far: Rgb = luminance(surface) > 0.18 ? [0, 0, 0] : [255, 255, 255];
  return rgb(bytes(readable(colour, grounds, far)));
}

/** The picture's colours from the theme's five. */
export function inkFrom({ surface, text, border, up, down }: InkSource): Ink {
  const mute = mix(text, surface, 0.55);
  const upMost = mix(up, surface, TINT_MOST);
  const downMost = mix(down, surface, TINT_MOST);
  return {
    surface: rgb(surface),
    text: rgb(text),
    up: rgb(up),
    down: rgb(down),
    mute: rgb(mute),
    rule: rgb(mix(border, surface, 0.75)),
    head: rgb(mix(border, text, 0.9)),
    headText: rgb(mix(text, surface, 0.8)),
    headFill: rgb(mix(text, surface, 0.04)),
    well: rgb(mix(text, surface, 0.08)),
    // A signed figure sits only on its own side's tint (a rise on up's); a quiet one on either.
    upNum: onTints(up, [surface, upMost], text, surface),
    downNum: onTints(down, [surface, downMost], text, surface),
    muteNum: onTints(mute, [surface, upMost, downMost], text, surface),
    textNum: onTints(text, [surface, upMost, downMost], text, surface),
  };
}

/** The lowest contrast of each kind of figure on the strongest tints, for the tests. */
export function worstOnTints(ink: Ink): { up: number; down: number; mute: number; text: number } {
  const [s, u, d] = [bytes(ink.surface), bytes(ink.up), bytes(ink.down)];
  const [upMost, downMost] = [mix(u, s, TINT_MOST), mix(d, s, TINT_MOST)];
  const on = (c: string, grounds: Rgb[]) => Math.min(...grounds.map((g) => contrast(bytes(c), g)));
  return {
    up: on(ink.upNum, [s, upMost]),
    down: on(ink.downNum, [s, downMost]),
    mute: on(ink.muteNum, [s, upMost, downMost]),
    text: on(ink.textNum, [upMost, downMost]),
  };
}
