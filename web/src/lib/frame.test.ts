import { assert, assertEquals } from 'jsr:@std/assert@1';
import { BACKGROUNDS, coloursOf, FAMILIES, known } from './frame-backgrounds.ts';
import { DARK_INK, FRAME_DEFAULTS, FRAME_MAX_PIXELS, FRAME_MAX_SIDE, frameLayout, inkFor, LIGHT_INK, READS, readChoice, type Rgb, SHAPES, titleOf } from './frame-layout.ts';

const both = { title: true, name: true };
const none = { title: false, name: false };
const look = (more = {}) => ({ ...FRAME_DEFAULTS, ...more });

Deno.test('frames: the picture is whole, at its own size, in every shape, with its words clear of it', () => {
  for (const [w, h] of [[3840, 2039], [3840, 5200], [1200, 700], [5000, 900]] as const) {
    for (const { id, ratio } of SHAPES) for (const pad of [0, 7, 20]) for (const bar of [false, true]) for (const has of [none, both]) {
      const l = frameLayout(w, h, look({ shape: id, pad, padY: 20 - pad, bar }), has);
      const at = `${w}×${h} ${id} ${pad} ${bar}`;
      assertEquals([l.w, l.h, l.scale], [w, h, 1], at);
      for (const v of [l.x, l.y, l.width, l.height]) assert(Number.isInteger(v), `${at}: whole pixels, or 4K would blur`);
      assert(l.x >= 0 && l.x + w <= l.width && l.y - l.bar >= 0 && l.y + h <= l.height, `${at}: nothing cut off`);
      if (ratio) assert(Math.abs(l.width / l.height - ratio) < 0.002, `${at}: ${l.width / l.height}`);
      if (l.title) assert(l.title.y - l.title.size * 0.6 >= 0 && l.title.y + l.title.size * 0.8 <= l.y - l.bar, `${at}: the title is over the card`);
      if (l.name) assert(l.name.y - l.name.size * 0.8 >= l.y + h && l.name.y + l.name.size * 0.6 <= l.height, `${at}: the name is under it`);
    }
  }
});

Deno.test('frames: the same room on every side of a picture in its own shape', () => {
  // 1,600 × 900 is 1,200 a side as a square: 7% is 84.
  const l = frameLayout(1600, 900, look(), none);
  assertEquals([l.x, l.y, l.width, l.height], [84, 84, 1768, 1068]);
  assertEquals(frameLayout(1600, 900, look({ pad: 0 }), none).width, 1600);
  // Each way by itself: 10% left and right is 120, 2% over and under 24.
  const apart = frameLayout(1600, 900, look({ pad: 10, padY: 2 }), none);
  assertEquals([apart.x, apart.y, apart.width, apart.height], [120, 24, 1840, 948]);
  assertEquals(readChoice({ pad: 12 }, known).padY, 12, 'one kept from before is both');
});

Deno.test('frames: past what a canvas takes, the whole is made smaller', () => {
  const l = frameLayout(9000, 4400, look({ shape: '9:16' }), both);
  assert(l.scale < 1);
  assert(l.width * l.scale * l.height * l.scale <= FRAME_MAX_PIXELS * 1.0001 && l.height * l.scale <= FRAME_MAX_SIDE + 1);
});

Deno.test('frames: the words read on anything', () => {
  const grey = (v: number): Rgb => [v, v, v];
  assertEquals(inkFor([grey(10), grey(60)]).ink, LIGHT_INK);
  assertEquals(inkFor([grey(230), grey(190)]).ink, DARK_INK);
  assertEquals(inkFor([grey(10)]).plate, null, 'no plate where none is needed');
  for (const mix of [[grey(0), grey(255)], [grey(118)], [[255, 0, 0], [0, 0, 255], [255, 255, 0]] as Rgb[]]) {
    const got = inkFor(mix);
    assert(got.contrast >= READS, JSON.stringify(got));
  }
});

Deno.test('frames: what was chosen is remembered, and nonsense is as it comes', () => {
  assertEquals(readChoice(null, known), FRAME_DEFAULTS);
  assertEquals(FRAME_DEFAULTS.on, false, 'no frame until one is chosen');
  const kept = look({ on: true, bg: 'waves', shape: '4:5', pad: 12, padY: 3, radius: 80, shadow: 0, bar: true, title: true, name: true, plain: '#abcdef', workspaceWords: 'Morning' });
  assertEquals(readChoice(JSON.parse(JSON.stringify(kept)), known), kept);
  assertEquals(readChoice({ on: 'yes', bg: 'gone', shape: '3:2', pad: 900, radius: -4, plain: 'red', chartWords: 'x'.repeat(200) }, known), look({ pad: 30, padY: 30, radius: 0, chartWords: 'x'.repeat(80) }));
});

Deno.test('frames: words written for one stock are not put on another', () => {
  const mac = { kind: 'chart', symbol: 'ZENFORGE', detail: 'D · NSE' } as const;
  const c = look({ title: true, chartWords: 'Breaking out', chartFor: 'ZENFORGE' });
  assertEquals(titleOf(c, mac), { text: 'Breaking out', detail: '' });
  assertEquals(titleOf(c, { ...mac, symbol: 'ARUNDIA' }), { text: 'ARUNDIA', detail: 'D · NSE' });
  assertEquals(titleOf(look({ title: true }), { kind: 'workspace', symbol: '', detail: '' }), null);
  assertEquals(titleOf(look(), mac), null);
});

Deno.test('frames: twenty backgrounds, each its own', () => {
  assertEquals(BACKGROUNDS.length, 33);
  assertEquals(new Set(BACKGROUNDS.map((b) => b.id)).size, 33);
  assertEquals(new Set(BACKGROUNDS.map((b) => b.label)).size, 33);
  assert(FAMILIES.every((f) => BACKGROUNDS.filter((b) => b.family === f).length >= 3), 'every group has something to choose from');
});

Deno.test('frames: a chart’s colours are its background and its two candles', () => {
  const px = (n: number, ...c: number[]) => Array.from({ length: n }, () => [...c, 255]).flat();
  const got = coloursOf([...px(900, 15, 15, 15), ...px(60, 20, 180, 90), ...px(40, 230, 60, 70)]);
  assertEquals(got.length, 3);
  assert(parseInt(got[0]!.slice(1, 3), 16) < 24);
  assertEquals(got.slice(1), ['#14b45a', '#e63c46']);
  assertEquals(coloursOf(px(10, 255, 255, 255)).length, 1, 'a grey picture has only its background');
});
