import { assert, assertEquals } from 'jsr:@std/assert@1';
import { INFO_PLACES, readInfoPrefs } from './info-fields.ts';
import { infoStyle, type ChartRoom } from './info-place.ts';

const room: ChartRoom = { width: 1000, height: 700, left: 0, right: 930, top: 0, bottom: 500, legend: { height: 120, rows: 300 }, table: null, foot: { left: 40, right: 24 } };
const px = (s: Record<string, string>, k: string) => parseFloat(s[k]!);

Deno.test('info box: the top right as it always was', () => {
  assertEquals(infoStyle('tr', room), { right: '78px', '--si-side': '78px', top: '34px', 'max-height': '460px' });
  assertEquals(infoStyle('tr', { ...room, table: 100 }).top, '106px', 'under a script’s table');
  assertEquals(infoStyle('tr', { ...room, width: 420, right: 350 }).top, '130px', 'under the legend on a narrow chart');
});

Deno.test('info box: each place stays in the price pane, clear of the legend and the foot', () => {
  for (const { value } of INFO_PLACES) {
    for (const r of [room, { ...room, top: 150, bottom: 690 }, { ...room, left: 70, right: 1000 }]) {
      const s = infoStyle(value, r);
      const tall = px(s, 'max-height');
      const top = s.top === 'auto' ? r.height - px(s, 'bottom') - tall : s.transform ? px(s, 'top') - tall / 2 : px(s, 'top');
      assert(top >= r.top + (value.endsWith('l') ? r.legend.height : 34) - 1 && top + tall <= r.bottom - 5, `${value}: ${JSON.stringify(s)}`);
      assertEquals([!!s.left, !!s.right], value.endsWith('l') ? [true, false] : [false, true]);
    }
  }
  assertEquals(infoStyle('bl', room).bottom, '246px', 'over the logo');
  assertEquals(infoStyle('tl', { ...room, left: 70 }).left, '78px', 'right of a price axis on the left');
  assert(!infoStyle('ml', { ...room, bottom: 260 }).transform, 'a low pane: from the top down');
});

Deno.test('info box: its place read back, anything else the usual', () => {
  assertEquals(readInfoPrefs({ hidden: ['ATR'], order: [], at: 'bl' }), { hidden: ['ATR'], order: [], at: 'bl' });
  assertEquals(readInfoPrefs({ hidden: [], order: [], at: 'middle' }), { hidden: [], order: [] });
});
