/// <reference lib="deno.ns" />
/// <reference lib="dom" />
import { assert, assertEquals } from 'jsr:@std/assert@1';
import { adviceOf, closePath, durationText, type HistoryRow, lastSpan, parseReport, pillText, regimeReport, runsOf, scaledQty, sizeText, stateOfRow } from './regime.ts';
import { PANEL_TITLE, PANEL_TYPES, newPanel, validate, indiaWorkspace, addPanel } from '../workspace/model.ts';

const DAY = 86_400_000;
const report = {
  status: 'ready',
  note: null,
  asOf: Date.UTC(2026, 11, 18),
  today: { state: 'choppy', label: 'Choppy', probs: { up: 0.2, choppy: 0.71, down: 0.09 }, days: 9, typicalDays: 24.5, switchWeek: 0.18, score: 56, multiplier: 0.6, headline: 'Choppy: 71% likely. Usually lasts ~5 weeks.' },
  history: [
    [Date.UTC(2026, 0, 1), 24000, 0.8, 0.15, 0.05],
    [Date.UTC(2026, 0, 2), 24100, 0.7, 0.2, 0.1],
    [Date.UTC(2026, 0, 5), 23800, 0.2, 0.7, 0.1],
    [Date.UTC(2026, 0, 6), 23000, 0.1, 0.2, 0.7],
    [Date.UTC(2026, 0, 7), 23100, 0.1, 0.3, 0.6],
    ['bad', 1, 2, 3, 4],
  ],
  validation: null,
  model: null,
  multipliers: { up: 1, choppy: 0.6, down: 0.3 },
};

Deno.test('the server’s report is read, bad rows dropped', () => {
  const r = parseReport(report)!;
  assertEquals(r.today?.state, 'choppy');
  assertEquals(r.history.length, 5);
  assertEquals(parseReport({ status: 'nope' }), null);
  assertEquals(parseReport(null), null);
  const short = parseReport({ status: 'short', note: 'needs more days', history: [] })!;
  assertEquals([short.today, short.note, short.multipliers.down], [null, 'needs more days', 0.3]);
});

Deno.test('plain words: the pill, the size line, the durations, the advice', () => {
  const t = parseReport(report)!.today!;
  assertEquals(pillText(t), 'Market: Choppy 71%');
  assertEquals(sizeText(t), 'Regime: Choppy → size ×\u00a00.6');
  assertEquals(durationText(3), '~3 days');
  assertEquals(durationText(30), '~6 weeks');
  assertEquals(durationText(126), '~6 months');
  for (const s of ['up', 'choppy', 'down'] as const) assertEquals(adviceOf(s, 0.6).length, 3);
  assert(adviceOf('down', 0.3).some((l) => l.includes('×\u00a00.3')));
});

Deno.test('a quantity scaled by the regime never rises and never drops under one share', () => {
  assertEquals(scaledQty(200, 0.6), 120);
  assertEquals(scaledQty(3, 0.3), 1);
  assertEquals(scaledQty(1, 0.3), 1);
  assertEquals(scaledQty(50, 1), 50);
  assertEquals(scaledQty(50, 1.5), 50, 'never more than the rules sized');
  assertEquals(scaledQty(0, 0.6), 0);
  assertEquals(scaledQty(NaN, 0.6), 0);
  assertEquals(scaledQty(50, NaN), 50, 'a multiplier not a number: unscaled');
});

Deno.test('the history band: runs of one state, the last two years, the line', () => {
  const rows = parseReport(report)!.history;
  assertEquals(rows.map(stateOfRow), ['up', 'up', 'choppy', 'down', 'down']);
  assertEquals(runsOf(rows), [
    { state: 'up', from: 0, to: 1 },
    { state: 'choppy', from: 2, to: 2 },
    { state: 'down', from: 3, to: 4 },
  ]);
  assertEquals(runsOf([]), []);
  const long: HistoryRow[] = Array.from({ length: 1000 }, (_, i) => [i * DAY, 100 + i, 1, 0, 0]);
  const span = lastSpan(long, 730);
  assertEquals(span.length, 731);
  assertEquals(span[0]![0], 269 * DAY);
  const p = closePath(rows, 100, 50);
  assertEquals([p.lo, p.hi], [23000, 24100]);
  assert(p.d.startsWith('M0.0 '));
  assertEquals(closePath(rows.slice(0, 1), 100, 50).d, '');
});

Deno.test('only the owner gets the report: anyone else is told nothing', async () => {
  const answer = (status: number, body: unknown) => () => Promise.resolve(new Response(JSON.stringify(body), { status }));
  assertEquals((await regimeReport(true, answer(401, { error: 'sign in' }) as typeof fetch)).kind, 'denied');
  assertEquals((await regimeReport(true, answer(403, { error: 'owner only' }) as typeof fetch)).kind, 'denied');
  const bad = await regimeReport(true, answer(400, { error: 'not built yet' }) as typeof fetch);
  assertEquals(bad, { kind: 'error', text: 'not built yet' });
  const ok = await regimeReport(true, answer(200, report) as typeof fetch);
  assertEquals(ok.kind === 'ok' && ok.report.today?.score, 56);
  // Kept a few minutes: asked again without `again`, the server is not asked.
  const kept = await regimeReport(false, (() => Promise.reject(new Error('asked'))) as typeof fetch);
  assertEquals(kept.kind, 'ok');
});

Deno.test('Market Regime is a panel of its own, kept in a saved layout', () => {
  assert(PANEL_TYPES.includes('regime'));
  assertEquals(PANEL_TITLE.regime, 'Market Regime');
  const doc = indiaWorkspace();
  const p = newPanel('regime');
  addPanel(doc, p, null, 'right');
  const back = validate(JSON.parse(JSON.stringify(doc)));
  assertEquals(back?.panels[p.id]?.type, 'regime');
});
