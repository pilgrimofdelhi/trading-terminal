import { assert, assertEquals } from 'jsr:@std/assert@1';
import { DEFAULTS, find, FINDS, keysOf, SWITCHES, TAB_KEYS, TABS } from './chart-options.ts';
import { eventKind, eventShown } from './chart-events.ts';

Deno.test('chart settings: each saved key is set on one tab, and each has a usual value or a colour', () => {
  const all = Object.values(TAB_KEYS).flat();
  assertEquals(new Set(all).size, all.length, 'no key on two tabs');
  for (const k of Object.keys(DEFAULTS)) assert(all.includes(k), `${k} is on no tab`);
  for (const s of SWITCHES) assert(all.includes(s.key), `${s.key} has details on a tab`);
  assert(TABS.length <= 8);
  assertEquals(keysOf('scales').length, 4);
});

Deno.test('chart settings: nothing new is off a chart saved before', () => {
  // As drawn before there were switches for them.
  for (const k of ['events', 'evResults', 'evActions', 'evNews', 'evDeals']) assertEquals(DEFAULTS[k], '1');
  assertEquals(DEFAULTS.crossOff, '0');
  for (const kind of ['split', 'order', 'results', 'board', 'dividend', 'bonus', 'deal', 'one not known']) assert(eventShown(kind, {}));
});

Deno.test('chart settings: a search finds a setting by its old names too', () => {
  const tabs = (t: string) => find(t).map((f) => `${f.tab}/${f.label}`);
  assertEquals(tabs(''), []);
  assert(tabs('status line').includes('labels/Bar figures'));
  assertEquals(tabs('hide rupees'), ['trades/Amounts']);
  assert(tabs('GRID').includes('look/Grid'));
  assertEquals(tabs('nothing like it'), []);
  assertEquals(new Set(FINDS.map((f) => f.label)).size, FINDS.length);
});

Deno.test('event marks: a group off hides its kinds, and the engine’s numbers stay', () => {
  assertEquals(['split', 'order', 'results', 'board', 'dividend', 'bonus', 'deal', '?'].map(eventKind), [0, 1, 2, 3, 4, 5, 6, 3]);
  const shown = (look: Record<string, string>) => ['split', 'order', 'results', 'board', 'dividend', 'bonus', 'deal'].filter((k) => eventShown(k, look));
  assertEquals(shown({ evActions: '0' }), ['order', 'results', 'board', 'deal']);
  assertEquals(shown({ evNews: '0', evDeals: '0' }), ['split', 'results', 'dividend', 'bonus']);
  assertEquals(shown({ events: '0' }), []);
});
