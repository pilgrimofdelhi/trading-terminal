/// <reference lib="deno.ns" />
/// <reference lib="dom" />
import { assert, assertEquals } from 'jsr:@std/assert@1';
import entry from '../../scripts/mock-my-entry.json' with { type: 'json' };
import parts from '../../scripts/mock-parts.json' with { type: 'json' };
import { edgeApi, linePaths, MODE_WORD, momentumWarnings, numIn, parseRun, parseRuns, parseSetups, pctTxt, progressFrac, progressTxt, rsTxt } from './edgelab.ts';
import { addPanel, type EdgeLabPanelState, indiaWorkspace, newPanel, PANEL_TITLE, PANEL_TYPES, validate } from '../workspace/model.ts';

Deno.test('fields and figures', () => {
  assertEquals([numIn('1,000', 0, 1e6), numIn('', 0, 1), numIn('x', 0, 1), numIn('5', 0, 1)], [1000, null, null, null]);
  assertEquals([rsTxt(4_30_000), rsTxt(-1_20_00_000), rsTxt(860, false), rsTxt(99_990), rsTxt(null)], ['+₹4.30L', '−₹1.20Cr', '₹860', '+₹1.00L', '–']);
  assertEquals([pctTxt(12.34, 1, true), pctTxt(-0.04), pctTxt(undefined)], ['+12.3%', '0.0%', '–']);
});

Deno.test('progress reads in words and as a share', () => {
  const at = (phase: string, done = 5, day: string | null = null) => ({ phase, done, total: 10, day });
  assertEquals(progressTxt(at('prepare')), 'Reading daily bars: 5 of 10 stocks');
  assertEquals(progressTxt(at('simulate', 5, '2025-01-06')), 'Simulating 2025-01-06: session 5 of 10');
  assertEquals([progressTxt(null), progressTxt(at('queued'))], ['Starting…', 'Queued…']);
  const all = ['prepare', 'simulate', 'done'].flatMap((p) => [progressFrac(at(p, 0)), progressFrac(at(p, 10))]);
  assert(all.every((v, i) => i === 0 || v >= all[i - 1]!) && all.at(-1) === 1 && progressFrac(null) === 0);
});

Deno.test('responses are checked before they are drawn', () => {
  assertEquals(parseRun({ id: 'x' }), null);
  assertEquals(parseRun({ id: 'x', status: 'done', config: {}, result: { setupName: 1 } }), null);
  assert(parseRun({ id: 'x', status: 'running', config: {}, result: null }) !== null);
  for (const f of [entry, parts]) assert(parseRun(f) !== null && MODE_WORD[f.mode as keyof typeof MODE_WORD]);
  assertEquals(parseRuns({ runs: [entry, { id: 'x' }] })?.length, 1);
  assert(parseSetups({ defaults: { settings: {} } }) !== null && parseSetups({ setups: [] }) === null);
});

Deno.test('the API names its troubles', async () => {
  const answer = (status: number, body: unknown): typeof fetch => (() => Promise.resolve(new Response(JSON.stringify(body), { status }))) as typeof fetch;
  const a = await edgeApi.runs(answer(401, { error: 'sign in' }));
  assert(!a.ok && a.trouble.text.includes('not signed in'));
  const b = await edgeApi.runs(answer(403, { error: 'no' }));
  assert(!b.ok && b.trouble.text.includes('Only the owner'));
  const c = await edgeApi.start({}, answer(409, { error: 'run x is still running: one at a time' }));
  assert(!c.ok && c.trouble.text === 'run x is still running: one at a time');
  const d = await edgeApi.start({}, answer(202, { id: '20261216-1' }));
  assert(d.ok && d.value === '20261216-1');
  let asked = '';
  const spy = ((url: string, init: RequestInit) => {
    asked = `${init.method} ${url}`;
    return Promise.resolve(new Response(null, { status: 204 }));
  }) as unknown as typeof fetch;
  const e = await edgeApi.remove('a/b', spy);
  assert(e.ok);
  assertEquals(asked, 'DELETE /api/edgelab/runs/a%2Fb');
});

Deno.test('the panel is a workspace panel that survives a reload', () => {
  assert(PANEL_TYPES.includes('edgelab'));
  assertEquals(PANEL_TITLE.edgelab, 'Edge Lab');
  const p = newPanel('edgelab') as EdgeLabPanelState;
  assertEquals(p.tab, 'run');
  const doc = indiaWorkspace();
  addPanel(doc, { ...p, tab: 'tracking' }, Object.keys(doc.panels)[0]!, 'right');
  const back = (tab: string) => (validate(JSON.parse(JSON.stringify({ ...doc, panels: { ...doc.panels, [p.id]: { ...p, tab } } })))!.panels[p.id] as EdgeLabPanelState).tab;
  // A layout kept on a tab there was opens on the first.
  assertEquals(['tracking', 'coverage', 'trades', 'today', 'nope'].map(back), ['tracking', 'coverage', 'run', 'run', 'run']);
});

Deno.test('equity lines share one log scale', () => {
  const { paths, lo, hi } = linePaths([[100, 200, 400], [100, 100, 100]], 100, 100);
  assertEquals([lo, hi], [100, 400]);
  assertEquals(paths[0], 'M0.0,100.0L50.0,50.0L100.0,0.0', 'doubling is the same height each time');
  assertEquals(paths[1], 'M0.0,100.0L50.0,100.0L100.0,100.0');
});

Deno.test('a momentum run shows its other warnings beside the survivorship banner', () => {
  const w = ['Survivorship: the universe is the stocks the store has bars for today.', 'NIFTY 200 is kept only from 2024-01-01: it does not cover the period\'s start, so it is left out rather than shown flat before its data.'];
  assertEquals(momentumWarnings(w), [w[1]]);
  assertEquals(momentumWarnings(undefined), []);
});
