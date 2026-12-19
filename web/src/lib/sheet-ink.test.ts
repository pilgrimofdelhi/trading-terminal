/// <reference lib="deno.ns" />
import { assert, assertEquals } from 'jsr:@std/assert@1';
import { hexRgb, readableTokens } from './contrast.ts';
import { inkFrom, tint, worstOnTints } from './sheet-ink.ts';
import { THEMES } from './themes.ts';
import { UI_THEME } from './theme.ts';

/** A theme's five colours as the page has them: up and down already made readable on the panels (App). */
function sourceOf(t: (typeof THEMES)[number]) {
  const v = (k: string) => t.colors[`ui.${k}`] ?? UI_THEME.find((x) => x.name === `ui.${k}`)!.value;
  const tokens = readableTokens({ primary: v('primary'), bg: v('bg'), surface: v('surface'), text: v('text'), bull: v('bull'), bear: v('bear'), light: t.colors['ui.scheme'] === 'light' });
  return { surface: hexRgb(v('surface')), text: hexRgb(v('text')), border: hexRgb(v('border')), up: hexRgb(tokens['--bull']!), down: hexRgb(tokens['--bear']!) };
}

Deno.test('every theme: the figures read at 4.5:1 on the strongest tints of the picture', () => {
  for (const t of THEMES) {
    const w = worstOnTints(inkFrom(sourceOf(t)));
    for (const [k, c] of Object.entries(w)) assert(c >= 4.5, `${t.name}: ${k} is ${c.toFixed(2)}:1`);
  }
});

Deno.test('a colour that already reads is kept; one that does not is moved toward the text', () => {
  const stonky = inkFrom(sourceOf(THEMES.find((t) => t.id === 'tradoor-dark')!));
  assertEquals(stonky.upNum, stonky.up, 'lime reads on its tint');
  assertEquals(stonky.textNum, stonky.text);
  // Red at 3.9:1 on its strongest tint: lighter, toward the near-white text.
  const [r, g, b] = stonky.downNum.match(/\d+/g)!.map(Number);
  assert(r === 255 && g! > 77 && b! > 95, stonky.downNum);
});

Deno.test('tints are the theme’s up and down mixed into its surface', () => {
  const ink = inkFrom({ surface: [255, 255, 255], text: [0, 0, 0], border: [200, 200, 200], up: [0, 0, 255], down: [255, 0, 0] });
  assertEquals(tint(ink, 1, 0), ink.surface);
  assertEquals(tint(ink, 1, 1), ink.up);
  assertEquals(tint(ink, -0.2, 1), ink.down);
  const [r, g, b] = tint(ink, 0.5, 0.19).match(/\d+/g)!.map(Number);
  assert(b! > r! && b! > g! && r! > 200, `a light blue: ${r},${g},${b}`);
});
