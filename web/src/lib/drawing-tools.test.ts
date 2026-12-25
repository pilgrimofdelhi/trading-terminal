import { assert, assertEquals } from 'jsr:@std/assert';
import { GROUPS, SHEET_GROUPS, shownKind } from './drawing-tools.ts';
import { engineKind, factoryStyle, LOCAL_TOOLS, RULER } from './drawing-style.ts';

Deno.test('the rail: lines from the trendline, fib, then long, short and the measure as buttons of their own', () => {
  const heads = GROUPS.map((g) => g.kinds[0]);
  assertEquals(heads.slice(0, 4), ['trendline', 'fib', 'long', RULER]);
  assertEquals(GROUPS[2].kinds, ['long', 'short'], 'long and short share one button');
  for (const lone of [RULER]) assertEquals(GROUPS.find((g) => g.kinds.includes(lone))!.kinds, [lone], `${lone} is a button, not in a list`);
  const all = GROUPS.flatMap((g) => g.kinds);
  assertEquals(new Set(all).size, all.length, 'a tool in one group only');
  assert(all.includes('measure') && all.includes('channel'), 'the saved range and the channel are still in their lists');
});

Deno.test('the lines button shows the trendline unless another line is armed; other groups the one last picked', () => {
  const lines = GROUPS[0]!;
  const fibs = GROUPS[1]!;
  assertEquals(shownKind(lines, '', 'channel'), 'trendline', 'a channel picked last week is not what the button shows');
  assertEquals(shownKind(lines, 'channel', 'channel'), 'channel', 'while armed, the button shows it');
  assertEquals(shownKind(lines, 'fib', undefined), 'trendline');
  assertEquals(shownKind(fibs, '', 'gannbox'), 'gannbox');
  assertEquals(shownKind(fibs, '', 'trendline'), 'fib', 'a pick from another group is no pick of this one');
  assertEquals(shownKind(fibs, 'fibext', 'gannbox'), 'fibext');
});

Deno.test('the rail in three sorts: lines and measures, marks, analysis; the pitchforks in one list with fib and Gann', () => {
  assertEquals(GROUPS.filter((g) => g.gap).map((g) => g.name), ['Shapes', 'Patterns']);
  assert(['fib', 'gannbox', 'pitchfork'].every((k) => GROUPS[1]!.kinds.includes(k) && GROUPS[1]!.heads?.[k]));
  assert(GROUPS.every((g) => Object.keys(g.heads ?? {}).every((k) => g.kinds.includes(k))));
});

Deno.test('a phone’s sheet has every tool once, the lone buttons together where the first stands', () => {
  assertEquals(SHEET_GROUPS.flatMap((g) => g.kinds), GROUPS.flatMap((g) => g.kinds));
  assertEquals(SHEET_GROUPS[2], { name: 'Long and short position', kinds: ['long', 'short'] });
  assertEquals(SHEET_GROUPS[3], { name: 'Measure', kinds: [RULER] });
  assert(SHEET_GROUPS.every((g) => g.kinds.length > 1 || g.name === 'Measure'));
});

Deno.test('the measure is the engine’s measure, keeps no colour of its own and needs no server', () => {
  assertEquals(engineKind(RULER), 'measure');
  assertEquals(factoryStyle(RULER), {});
  assert(LOCAL_TOOLS.has(RULER) && !LOCAL_TOOLS.has('measure'));
});
