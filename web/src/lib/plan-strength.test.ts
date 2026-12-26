import { assert, assertEquals } from 'jsr:@std/assert@1';
import { keepAll, keepNumber, keepStrongest, keptText, loadStrength, nextSort, parseStrength, sorted, strengthTip } from './plan-strength.ts';
import type { PlanEntry } from './trade.ts';

const row = (market: string, order: number, score: number | null) => ({ market, order, ...(score === null ? { unranked: 'Too little history: traded on 30 of the last 64 trading days' } : { score, ranks: [score, score, score], returns: [1.04, -2, 30], atrs: 8.2, stretched: market === 'B' }) });
const S = parseStrength({ date: '2026-12-23', asOf: '2026-12-22', expected: '2026-12-22', ranked: 3, rows: [row('A', 3, 0), row('NEW', 4, null), row('B', 1, 100), row('C', 2, 50)] })!;
const entry = (market: string, benched = false): PlanEntry => ({ market, mode: market === 'A' ? 'auto' : 'inherit', product: 'swing', benched });

Deno.test('keep strongest: the rest benched, modes as they were, whoever sat there before', () => {
  const list = [entry('A'), entry('NEW'), entry('B', true), entry('C'), entry('LATE'), entry('LATER', true)];
  const got = keepStrongest(list, S, 2);
  assertEquals(got.map((i) => i.benched), [true, true, false, false, false, true], 'one the ranking has not seen stays as it is');
  assertEquals(got.map(({ benched: _, ...i }) => i), list.map(({ benched: _, ...i }) => i), 'only the bench moves');
  // Room for one more goes to the last ranked, then to the one with no rank.
  assertEquals(keepStrongest(list.slice(0, 4), S, 3).filter((i) => i.benched).map((i) => i.market), ['NEW']);
  assert(keepStrongest(list.slice(0, 4), S, 4).every((i) => !i.benched));
  assert(keepAll(got).every((i) => !i.benched) && list[2]!.benched, 'the list given is not touched');
  assertEquals(keptText(keepStrongest(list.slice(0, 4), S, 2), S), 'Kept the strongest 2 of 4; 2 on the bench. 1 has no rank and comes last: point at the – in Strength for why.');
  assert(keptText(keepAll(list.slice(0, 4)), S).startsWith('The list has only 4: all kept.'));
});

Deno.test('sorted by strength either way, those with no rank last, then as the list was made', () => {
  const list = ['A', 'NEW', 'B', 'C'].map((m) => entry(m));
  const of = (by: 'list' | 'strongest' | 'weakest') => sorted(list, S, by).map((i) => i.market).join();
  assertEquals([of('list'), of('strongest'), of('weakest')], ['A,NEW,B,C', 'B,C,A,NEW', 'A,C,B,NEW']);
  assertEquals(sorted(list, null, 'strongest').length, 4);
  assertEquals([nextSort('list'), nextSort('strongest'), nextSort('weakest')], ['strongest', 'weakest', 'list']);
});

Deno.test('the number kept: whole, 1 to 200', () => {
  assertEquals(['30', ' 7 ', '200', '0', '201', '', '3.5', 'all', '-1'].map(keepNumber), [30, 7, 200, null, null, null, null, null, null]);
});

Deno.test('a row says its ranks, its moves, its close, and why it has none', () => {
  const by = (m: string) => S.rows.find((r) => r.market === m)!;
  const tip = strengthTip(by('B'), S);
  assert(tip.startsWith('Ranked 1 of 3, with a score of 100. It beats 100% of the list over 1 week, 100% over 1 month and 100% over 3 months'), tip);
  assert(tip.includes('Its price moved +1.0%, −2.0% and +30.0% over those periods.') && tip.includes('stretched 8.2 daily ATRs') && tip.endsWith('Based on the close of Tue 22 Dec.'), tip);
  assert(!strengthTip(by('C'), S).includes('stretched'));
  assert(strengthTip(by('NEW'), S).startsWith('Too little history: traded on 30 of the last 64'));
});

Deno.test('one request for the whole list; a server without it says so', async () => {
  const asked: string[] = [];
  const f = ((u: string) => (asked.push(u), Promise.resolve(new Response('', { status: 404 })))) as unknown as typeof fetch;
  const got = await loadStrength('2026-12-23', f);
  assertEquals(asked, ['/api/trade/strength?date=2026-12-23']);
  assert(!got.ok && got.trouble.text.includes('update Stonky'));
  assertEquals(parseStrength({}), null);
});
