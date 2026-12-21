import { assertEquals } from 'jsr:@std/assert';
import { isStyleKind, pickedColour, styleOf, styleRows, styleValue } from './study-marks.ts';
import type { StudyParam } from '../engine/protocol.ts';

const ink = (id: number, alpha = 255) => 0x1_0000 + id * 256 + alpha;
const param = (name: string, kind: StudyParam['kind'], d: number, options: string[] = []): StudyParam => ({ name, default: d, min: -4_294_967_296, max: 4_294_967_295, step: 1, kind, options });

Deno.test('on, a mark is its colour; off, below 0 with its colour kept (crates/frost-script off_value)', () => {
  assertEquals(styleValue(ink(25)), { colour: ink(25), on: true });
  assertEquals(styleOf(ink(25), false), -ink(25) - 1);
  assertEquals(styleValue(styleOf(0x112233ff, false)), { colour: 0x112233ff, on: false });
  assertEquals(styleValue(styleOf(0, false)), { colour: 0, on: false }, 'a colour of 0 off is still told from on');
  assertEquals([isStyleKind('mark'), isStyleKind('paint'), isStyleKind('colour'), isStyleKind(undefined)], [true, true, false, false]);
});

Deno.test('a colour picked keeps the opacity it had where the picker gives none', () => {
  assertEquals(pickedColour('#ff0000', ink(18, 140)), 0xff00008c);
  assertEquals(pickedColour('#00ff0080', 0xffffffff), 0x00ff0080);
});

Deno.test('the Style tab: the marks with their shapes, then the colours, as the script orders them', () => {
  const params = [param('len', 'number', 10), param('pivot', 'paint', ink(29)), param('hvq', 'mark', ink(21), ['▲']), param('snort', 'mark', ink(31), ['■']), param('hve', 'mark', ink(25), ['◆'])];
  const values = [10, ink(29), styleOf(ink(21), false), 0x123456ff, Number.NaN];
  const rows = styleRows(params, values, { hve: 'HVE: highest volume ever' }, ['hve', 'hvq', 'snort']);
  assertEquals(rows.map((r) => [r.name, r.shape, r.on, r.own]), [['hve', '◆', true, false], ['hvq', '▲', false, false], ['snort', '■', true, true], ['pivot', null, true, false]]);
  assertEquals(rows[0]!.label, 'HVE: highest volume ever');
  assertEquals(rows[1]!.colour, ink(21), 'off, its colour kept');
  assertEquals(rows.find((r) => r.name === 'len'), undefined, 'a number is the Inputs tab’s');
  // Written order where none is given: marks first.
  assertEquals(styleRows(params, values).map((r) => r.name), ['hvq', 'snort', 'hve', 'pivot']);
});
