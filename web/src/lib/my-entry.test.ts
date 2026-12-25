import { assert, assertEquals } from 'jsr:@std/assert@1';
import file from '../../scripts/mock-my-entry.json' with { type: 'json' };
import exitFile from '../../scripts/mock-my-exit.json' with { type: 'json' };
import { progressFrac } from './edgelab.ts';
import { answers, type EntryPlan, headline, notes, rowsOf, type SetupId, SETUPS, TRIGGERS, WAYS } from './my-entry.ts';
import { myEntryFileName, myEntryText } from './my-entry-export.ts';
import { changed, type ExitPlan } from './my-exit.ts';
import { exitPlanText } from './my-exit-export.ts';
import type { Word } from './swing-plans.ts';

const P = file.result.entryPlan as unknown as EntryPlan;
const X = exitFile.result.exitPlan as unknown as ExitPlan;
const text = (f: { text: string; values: (string | number)[] }) => f.text.replace(/\{(\d+)\}/g, (_, i) => String(f.values[Number(i)] ?? '??'));
function judged(main: (i: number) => Word): EntryPlan {
  const p = structuredClone(P);
  p.rows.filter((r) => r.setup === 'main').forEach((r, i) => (r.againstRandom.verdict = main(i)));
  return p;
}

Deno.test('every setup, way in and exit the server sends has its words and its place', () => {
  assertEquals(P.setups.map((s) => s.id), Object.keys(SETUPS) as SetupId[]);
  for (const s of Object.keys(SETUPS) as SetupId[]) for (const t of ['inside', 'breakout'] as const) assertEquals(rowsOf(P, s, t).map((r) => r.exit), Object.keys(WAYS) as (keyof typeof WAYS)[]);
  assert(P.rows[0]!.setup === 'main' && P.rows.every((r) => r.trigger in TRIGGERS));
});

Deno.test('the first line answers the question asked, for the main setup alone', () => {
  const of = (f: (i: number) => Word) => text(headline(judged(f)));
  assert(of(() => 'luck').includes('is not shown to beat buying the same strong stocks on a random day'));
  assert(of((i) => (i === 2 || i === 9 ? 'up' : 'luck')).includes('with 2 of 14 exits: bought at the next open (your plan, 5% stop) and bought on a breakout (your plan, 5% stop)') && of(() => 'up').includes('looked at three times'));
  assert(of(() => 'down').includes('clearly did worse') && of((i) => (i ? 'down' : 'up')).endsWith('nothing to count on.') && of(() => 'few').startsWith('Too few'));
  // Another setup's row, however good, is not in it.
  const other = judged(() => 'luck');
  other.rows.filter((r) => r.setup !== 'main').forEach((r) => (r.againstRandom.verdict = 'up'));
  assertEquals(text(headline(other)), of(() => 'luck'));
});

Deno.test('the answers say what was tested, the figures, and how often the years were looked at', () => {
  const said = answers(P).map((a) => text(a.say));
  assert(said.every((s) => !/\?\?|undefined|NaN/.test(s)), said.join('\n'));
  assert(said[0]!.includes('Every stock on NSE') && said[0]!.includes(P.setups[0]!.signals.toLocaleString('en-IN')));
  assert(said.at(-1)!.includes('third test on the same years'));
  assertEquals(answers({ ...P, setups: [] }), []);
  const none = structuredClone(P);
  none.rows.filter((r) => r.trigger === 'breakout').forEach((r) => (r.trades = 0));
  assert(answers(none).every((a) => !/\?\?|undefined|NaN/.test(text(a.say))));
});

Deno.test('the files hold every table, and name the days a price tore apart', () => {
  const width = (l: string) => l.replace(/"[^"]*"/g, '').split(',').length;
  const rows = (t: string, name: string) => t.split(`csv ${name}\n`)[1]!.split('\n```')[0]!.split('\n');
  const t = myEntryText(P, '2026-12-25 19:20', '1.0');
  assertEquals(myEntryFileName(P), `stonky-my-entry-and-exit-${P.to}.md`);
  assert(t.includes(text(headline(P))) && notes(P).every((n) => t.includes(n)) && !/undefined|NaN|\[object|\?\?/.test(t));
  assertEquals(['setups', 'results', 'endings', 'before_after', 'accounts', 'torn_prices'].map((n) => rows(t, n).length - 1), [5, 70, 70, 140, 56, P.torn.length]);
  for (const n of ['setups', 'results', 'endings', 'before_after', 'accounts', 'indices', 'torn_prices']) assert(rows(t, n).every((l) => width(l) === width(rows(t, n)[0]!)), n);
  assert(P.torn.length > 0 && t.includes(`${P.torn[0]!.symbol},${P.torn[0]!.day},`));
  const x = exitPlanText(X, '', '');
  assertEquals(rows(x, 'torn_prices').length - 1, X.torn!.length);
  assert(x.includes(text(changed(X))) && rows(x, 'exits')[0]!.includes('avg_pct_with_torn'));
});

Deno.test('my exit plan says what leaving the torn prices out changed, and an older answer still reads', () => {
  const moved = structuredClone(X);
  moved.rows.forEach((r) => (r.withTorn = r.all.ret));
  assertEquals(text(changed(moved)), 'The first version of this test kept such trades. Leaving them out changes no row’s average.');
  moved.rows[2]!.withTorn = moved.rows[2]!.all.ret - 0.31;
  assert(text(changed(moved)).includes('by up to 0.31 points: Your plan, 5% stop, from'));
  const old = structuredClone(X);
  delete old.torn;
  delete old.leftOut;
  old.rows.forEach((r) => delete r.withTorn);
  assert(!/undefined|NaN/.test(exitPlanText(old, '', '')) && !exitPlanText(old, '', '').includes('csv torn_prices'));
});

Deno.test('its steps run forward', () => {
  const at = (phase: string, done: number) => progressFrac({ phase, done, total: 10, day: null, trades: 0 });
  const all = ['delisted', 'setups', 'mysetups', 'myaccount'].flatMap((p) => [at(p, 0), at(p, 10)]);
  assert(all.every((v, i) => i === 0 || v >= all[i - 1]!) && all.at(-1) === 1);
});
