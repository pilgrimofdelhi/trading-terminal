import { assert, assertEquals } from 'jsr:@std/assert@1';
import file from '../../scripts/mock-parts.json' with { type: 'json' };
import { progressFrac } from './edgelab.ts';
import { answers, headline, inR, notes, type PartsResult, PLANS, rallyWords, rowOf } from './parts.ts';
import { partsFileName, partsText } from './parts-export.ts';
import type { Word } from './swing-plans.ts';

const P = file.result.parts as unknown as PartsResult;
const text = (f: { text: string; values: (string | number)[] }) => f.text.replace(/\{(\d+)\}/g, (_, i) => String(f.values[Number(i)] ?? '??'));
function judged(r: Word, money: Word): PartsResult {
  const p = structuredClone(P);
  const main = rowOf(p, 'main')!;
  main.byR!.verdict = r;
  main.byMoney!.verdict = money;
  return p;
}

Deno.test('every plan the server sends has its words, in their order', () => {
  assertEquals(P.rows.map((r) => r.id), Object.keys(PLANS) as (keyof typeof PLANS)[]);
  assertEquals(P.accounts.map((a) => a.id), P.rows.map((r) => r.id));
});

Deno.test('the first line tells an edge from a larger bet', () => {
  const of = (r: Word, m: Word) => text(headline(judged(r, m)));
  assert(of('up', 'up').startsWith('Yes, in these years') && of('up', 'up').includes('not proof: this is the fourth look'));
  assert(of('up', 'luck').startsWith('Only as a larger bet') && of('up', 'luck').includes('could be luck'));
  assert(of('up', 'down').startsWith('Only as a larger bet') && of('up', 'down').includes('clearly made less'));
  assert(of('luck', 'up').startsWith('Not shown') && of('down', 'luck').startsWith('No:') && of('few', 'few').startsWith('Too few'));
  // Another plan's row, however good, is not in it.
  const p = judged('luck', 'luck');
  p.rows.slice(1).forEach((r) => r.byR && (r.byR.verdict = 'up'));
  assertEquals(text(headline(p)), of('luck', 'luck'));
});

Deno.test('a 50% rally is called normal only where most made it', () => {
  const p = structuredClone(P);
  p.rallies[0]!.share = [31.4, 34, 45, 60];
  assert(text(rallyWords(p)).startsWith('A 50% rise before a 7% stop is not the normal case: 31 of 100'));
  p.rallies[0]!.share[0] = 52;
  assert(text(rallyWords(p)).startsWith('A 50% rise before the stop is what most'));
  p.rallies[0]!.known = [0, 0, 0, 0];
  assert(text(rallyWords(p)).includes('cannot be told'));
});

Deno.test('the answers hold the figures and nothing undone', () => {
  const said = answers(P).map((a) => text(a.say));
  assert(said.every((s) => !/\?\?|undefined|NaN/.test(s)), said.join('\n'));
  assert(said.some((s) => s.includes(inR(P.rows[0]!.firstPart))) && said.at(-1)!.includes('fourth test on the same years'));
  assert(said.some((s) => s.includes('is no edge by itself')));
  const none = structuredClone(P);
  none.rows.forEach((r) => ((r.trades = 0), (r.turned = null), (r.back = null)));
  assertEquals(answers(none).length, 1);
  assertEquals([inR(1.234), inR(-0.5), inR(0.001), inR(null)], ['+1.23R', '−0.50R', '0.00R', '–']);
});

Deno.test('the file holds every table, each line as wide as its head', () => {
  const t = partsText(P, '2026-12-25 21:20', '1.0');
  const rows = (name: string) => t.split(`csv ${name}\n`)[1]!.split('\n```')[0]!.split('\n');
  const width = (l: string) => l.replace(/"[^"]*"/g, '').split(',').length;
  assertEquals(partsFileName(P), `stonky-buying-in-parts-${P.to}.md`);
  assertEquals(['results', 'parts', 'rallies', 'before_after', 'accounts', 'equal_fall', 'equal_invested', 'torn_prices'].map((n) => rows(n).length - 1), [10, 10, 2, 20, 20, 6, 6, P.torn.length]);
  for (const n of ['results', 'parts', 'rallies', 'before_after', 'accounts', 'equal_fall', 'indices', 'torn_prices']) assert(rows(n).every((l) => width(l) === width(rows(n)[0]!)), n);
  assert(t.includes(text(headline(P))) && notes(P).every((n) => t.includes(n)) && !/undefined|NaN|\[object|\?\?/.test(t));
});

Deno.test('its steps run forward', () => {
  const at = (phase: string, done: number) => progressFrac({ phase, done, total: 10, day: null, trades: 0 });
  const all = ['delisted', 'setups', 'parts', 'myaccount'].flatMap((p) => [at(p, 0), at(p, 10)]);
  assert(all.every((v, i) => i === 0 || v >= all[i - 1]!) && all.at(-1) === 1);
});
