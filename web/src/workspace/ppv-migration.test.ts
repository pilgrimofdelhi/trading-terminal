import { assertEquals } from 'jsr:@std/assert';
import { hasPpv, migratePpv, migratePpvStudy, PPV_MIGRATION } from './ppv-migration.ts';
import type { WorkspaceDoc } from './model.ts';

const ink = (id: number, alpha = 255) => 0x1_0000 + id * 256 + alpha;
const [QUIET, HIGH, LINE3, LINE4] = [30, 25, 21, 22];
// Pocket Pivot Volume's settings now (sources/ppv.frost), in order, and their defaults: a test of ppv.frost
// (crates/frost-script ppv_tests) holds the places of the quarter's mark and the highest-volume choice.
const NAMES = ['upBy', 'maLen', 'showMa', 'lookback', 'dryFrac', 'lowQInk', 'hvMode', ...Array.from({ length: 30 }, (_, i) => `s${i}`), 'hveInk', 'ipoInk', 'hvyInk', 'hvqInk', 'lowYInk', 'pivotInk'];
const DEFAULTS = NAMES.map((n, i) => ({ lowQInk: ink(QUIET), lowYInk: ink(QUIET), hveInk: ink(HIGH), ipoInk: ink(HIGH), hvyInk: ink(LINE4), hvqInk: ink(LINE3), pivotInk: ink(29) })[n] ?? i);
const off = (c: number) => -c - 1;
const go = (id: string) => migratePpvStudy(id, NAMES, DEFAULTS);

Deno.test('"Highest-volume marks: Off" saved before is each of its four marks off, "Latest only" kept', () => {
  const now = go('fx-tradoor.ppv:0:50:0:1:0.2:1:2').split(':').slice(1).map(Number);
  assertEquals(now[6], 0, 'Latest only');
  assertEquals(now.slice(37, 41), [off(ink(HIGH)), off(ink(HIGH)), off(ink(LINE4)), off(ink(LINE3))]);
  assertEquals(now.slice(7, 37), DEFAULTS.slice(7, 37), 'the settings between at their defaults');
  assertEquals(now[5], 1, 'the quarter’s tick on stays on');
  assertEquals(now.length, 41, 'nothing after the last it sets');
});

Deno.test('the Q and Y tick off saved before is both marks off', () => {
  const now = go('fx-tradoor.ppv:0:50:0:1:0.2:0').split(':').slice(1).map(Number);
  assertEquals(now[5], off(ink(QUIET)));
  assertEquals(now[41], off(ink(QUIET)), 'the year’s');
  assertEquals(now.slice(37, 41), DEFAULTS.slice(37, 41), 'the highest-volume marks as they were');
});

Deno.test('a study saved since, any other study and one with neither are left as they are', () => {
  for (const id of ['fx-tradoor.ppv', 'fx-tradoor.ppv:0:50:0:1:0.2:1:1', `fx-tradoor.ppv:0:50:0:1:0.2:${off(ink(QUIET))}:1`, 'fx-tradoor.emaribbon:0:0:0:0:0:0:2', 'ema:50']) assertEquals(go(id), id);
});

Deno.test('every chart’s studies, once; a workspace without the study needs no script read', () => {
  const chart = (studies: string) => ({ type: 'chart', studies, hidden: '', removed: '', studyStyles: { [`${studies}/Volume`]: { color: '#ff0000' } } });
  const d = { panels: { a: chart('fx-tradoor.ppv:0:50:0:1:0.2:1:2') }, desktops: [{ panels: { b: chart('ema:20') } }] } as unknown as WorkspaceDoc;
  assertEquals(hasPpv(d), true);
  migratePpv(d, NAMES, DEFAULTS);
  const p = d.panels.a as unknown as { studies: string; studyStyles: Record<string, unknown> };
  assertEquals(p.studies.split(':')[7], '0');
  assertEquals(Object.keys(p.studyStyles), [`${p.studies}/Volume`], 'its styles with it');
  assertEquals(d.migrations, [PPV_MIGRATION]);
  const again = p.studies;
  migratePpv(d, NAMES, DEFAULTS);
  assertEquals(p.studies, again);
  assertEquals(hasPpv({ panels: { b: chart('ema:20') }, desktops: [] } as unknown as WorkspaceDoc), false);
});
