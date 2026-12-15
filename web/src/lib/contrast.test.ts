/// <reference lib="deno.ns" />
import { assert, assertEquals } from 'jsr:@std/assert@1';
import { contrast, hexRgb, luminance, mix, parseColour, readable, readableTokens } from './contrast.ts';
import { THEMES } from './themes.ts';
import { UI_THEME } from './theme.ts';

Deno.test('contrast is WCAG’s: black on white 21, a colour on itself 1', () => {
  assertEquals(Math.round(contrast('#000000', '#ffffff')), 21);
  assertEquals(contrast('#777777', '#777777'), 1);
  assert(Math.abs(contrast('#767676', '#ffffff') - 4.54) < 0.01);
});

Deno.test('mixing in oklab matches the ends', () => {
  assertEquals(mix(hexRgb('#ff0000'), hexRgb('#0000ff'), 1), [255, 0, 0]);
  assertEquals(mix(hexRgb('#ff0000'), hexRgb('#0000ff'), 0), [0, 0, 255]);
});

Deno.test('a colour that already reads is kept; one that does not is moved just past the bar', () => {
  assertEquals(readable('#aafd35', [hexRgb('#0f0f0f')], [255, 255, 255]), '#aafd35');
  const moved = readable('#2d9c4a', [hexRgb('#ffffff')], [0, 0, 0]);
  assert(contrast(moved, '#ffffff') >= 4.5);
  assert(contrast(moved, '#ffffff') < 5.2, 'no further than it takes');
});

Deno.test('the engine’s colours are read in any of its forms', () => {
  assertEquals(parseColour('#7fb2ff'), [127, 178, 255]);
  assertEquals(parseColour('#7fb2ffcc'), [127, 178, 255]);
  assertEquals(parseColour('rgba(127, 178, 255, 0.5)'), [127, 178, 255]);
  assertEquals(parseColour('var(--x)'), null);
});

Deno.test('every theme’s text colours read at 4.5:1 on its panels and on a hovered or picked row', () => {
  for (const t of THEMES) {
    const v = (k: string) => t.colors[`ui.${k}`] ?? UI_THEME.find((x) => x.name === `ui.${k}`)!.value;
    const tokens = readableTokens({ primary: v('primary'), bg: v('bg'), surface: v('surface'), text: v('text'), bull: v('bull'), bear: v('bear'), light: t.colors['ui.scheme'] === 'light' });
    const surface = hexRgb(v('surface'));
    const text = hexRgb(v('text'));
    const grounds = [hexRgb(v('bg')), surface, mix(surface, text, 0.96), mix(surface, text, 0.92)];
    for (const [k, c] of Object.entries(tokens))
      for (const g of grounds) assert(contrast(c, g) >= 4.5, `${t.name}: ${k} ${c} is ${contrast(c, g).toFixed(2)}:1`);
  }
});

Deno.test('Stonky keeps its own accent, up and down', () => {
  const t = readableTokens({ primary: '#f7f7f7', bg: '#080808', surface: '#0f0f0f', text: '#e6e6e6', bull: '#aafd35', bear: '#ff4d5f', light: false });
  assertEquals([t['--primary'], t['--bull'], t['--bear']], ['#f7f7f7', '#aafd35', '#ff4d5f']);
});

Deno.test('black and white read alike at the luminance styles.css’s --bw switches at, and one of them always reads', () => {
  // --bw: white text below 0.1791 luminance, black above; there the two meet at about 4.58:1.
  const y = 0.1791;
  assert(Math.abs((1.05 / (y + 0.05)) - ((y + 0.05) / 0.05)) < 0.01);
  for (let v = 0; v < 256; v += 5)
    for (const c of [[v, v, v], [v, 255 - v, 128], [255, v, 0]] as [number, number, number][]) {
      const best = luminance(c) < y ? contrast(c, [255, 255, 255]) : contrast(c, [0, 0, 0]);
      assert(best >= 4.5, `${c} reads at ${best.toFixed(2)}:1`);
    }
});
