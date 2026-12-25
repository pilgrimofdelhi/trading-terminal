import { assert, assertEquals } from 'jsr:@std/assert@1';
import file from '../../scripts/mock-my-exit.json' with { type: 'json' };
import { progressFrac } from './edgelab.ts';
import { answers, type ExitPlan, headline, nameOf, notes, OTHERS, rowOf, rowsOf, STOPS, WHENS } from './my-exit.ts';
import { exitPlanFileName, exitPlanText } from './my-exit-export.ts';
import type { Gap, Word } from './swing-plans.ts';

const P = file.result.exitPlan as unknown as ExitPlan;
const text = (f: { text: string; values: (string | number)[] }) => f.text.replace(/\{(\d+)\}/g, (_, i) => String(f.values[Number(i)] ?? '??'));
/** The same answer with his four stops' verdicts as told, by stop. */
function judged(nifty: Word[], random: Word[]): ExitPlan {
  const p = structuredClone(P);
  [3, 4, 5, 6].forEach((s, i) => {
    const r = rowOf(p, `day${s}`)!;
    r.nifty.verdict = nifty[i]!;
    r.againstRandom.verdict = random[i]!;
  });
  return p;
}
const four = (w: Word): Word[] => [w, w, w, w];

Deno.test('every row the server sends has a name, and each table finds its own', () => {
  assert(P.rows.every((r) => nameOf(r.id) !== r.id), P.rows.map((r) => nameOf(r.id)).join(' | '));
  assertEquals(new Set(P.rows.map((r) => nameOf(r.id))).size, 30);
  assertEquals(rowsOf(P, STOPS.map((s) => `day${s}`)).length, 7);
  assertEquals(rowsOf(P, STOPS.map((s) => `close${s}`)).length, 7);
  for (const s of [3, 4, 5, 6]) assertEquals(rowsOf(P, Object.keys(WHENS).map((w) => `${w}${s}`)).length, 4);
  assertEquals(rowsOf(P, Object.keys(OTHERS)).length, 4);
});

Deno.test('the first line is good only for what beat both, and never calls it proof', () => {
  const of = (n: Word[], r: Word[]) => text(headline(judged(n, r)));
  assert(of(['luck', 'luck', 'up', 'up'], ['luck', 'luck', 'up', 'luck']).startsWith('With a stop of 5% your plan clearly beat both NIFTY 50 and random stocks') && of(four('up'), four('up')).includes('not proof'));
  assert(of(['up', 'up', 'luck', 'luck'], four('luck')).startsWith('With a stop of 3% and 4% your plan clearly beat NIFTY 50, but not random stocks'));
  assertEquals(of(four('down'), four('up')), 'With each of your four stops the plan clearly did worse than NIFTY 50.');
  assert(of(['down', 'luck', 'luck', 'luck'], four('luck')).endsWith('and with 3% it clearly did worse.'));
  assert(of(four('luck'), four('luck')).endsWith('could be luck.') && of(four('few'), four('few')).startsWith('Too few trades'));
  // No row is ever called the best.
  for (const w of ['up', 'down', 'luck'] as const) assert(!/\bbest (stop|row|exit|one)\b/i.test([headline(judged(four(w), four(w))), ...answers(judged(four(w), four(w)))].map((x) => text('say' in x ? x.say : x)).join(' ')));
});

Deno.test('the answers are the figures of the rows', () => {
  const said = answers(P).map((a) => text(a.say));
  assertEquals(said.length, 7);
  assert(said.every((s) => !/\?\?|undefined|NaN/.test(s)), said.join('\n'));
  assert(said[1]!.includes(`gave back ${Math.round(rowOf(P, 'avg200')!.back![0])}% of its best gain when sold under the 200-day`), said[1]);
  assert(said[2]!.includes('of 12 cases') && said[5]!.includes('risked 0.6% and 0.8% of the account and not 1%'), said[5]);
  assert(said[6]!.includes('already looked at once'));
  assert(text(answers({ ...P, looked: false }).at(-1)!.say).startsWith('All of these years were known'));
  const up = structuredClone(P);
  up.rows.forEach((r) => r.against200 && ((r.against200 as Gap).verdict = 'up'));
  assert(text(answers(up)[1]!.say).includes('clearly better than the 200-day with 4 of the 4 stops'));
  assertEquals(answers({ ...P, rows: [] }), []);
});

Deno.test('the file holds the answer, how it was tested and every table', () => {
  const t = exitPlanText(P, '2026-12-25 10:20', '1.0');
  assertEquals(exitPlanFileName(P), `stonky-my-exit-plan-${P.to}.md`);
  assert(t.includes(text(headline(P))) && notes(P).every((n) => t.includes(n)) && !/undefined|NaN|\[object|\?\?/.test(t));
  const rows = (name: string) => t.split(`csv ${name}\n`)[1]!.split('\n```')[0]!.split('\n');
  assertEquals(['exits', 'endings', 'before_after', 'accounts'].map((n) => rows(n).length - 1), [30, 30, 90, 32]);
  for (const n of ['exits', 'endings', 'before_after', 'accounts', 'indices']) {
    const width = (l: string) => l.replace(/"[^"]*"/g, '').split(',').length;
    assert(rows(n).every((l) => width(l) === width(rows(n)[0]!)), n);
  }
});

Deno.test('its steps run forward', () => {
  const at = (phase: string, done: number) => progressFrac({ phase, done, total: 10, day: null, trades: 0 });
  const all = ['delisted', 'draws', 'myexits', 'myaccount'].flatMap((p) => [at(p, 0), at(p, 10)]);
  assert(all.every((v, i) => i === 0 || v >= all[i - 1]!) && all.at(-1) === 1);
});
