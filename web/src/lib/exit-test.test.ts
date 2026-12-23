import { assert, assertEquals } from 'jsr:@std/assert@1';
// @ts-ignore: a script, untyped
import { MOCK_EXITS, MOCK_WEEKLY_RSI } from '../../scripts/mock-exits.mjs';
import { exitFindings, type Exits, readExits, readStudy, type Report, type Results, RSI_VERDICT, rsiFindings, type RsiStudy, RULES, VERDICT } from './exit-test.ts';

const X = MOCK_EXITS as unknown as Exits;
const S = MOCK_WEEKLY_RSI as RsiStudy;
const said = (f: { text: string; values: (string | number)[] }[]) => f.map((x) => x.text.replace(/\{(\d)\}/g, (_, i) => String(x.values[Number(i)])));
const judged = (verdict: Report['verdict'], more: Partial<Results> = {}): Results => ({ ...X.net, rules: X.net.rules.map((r) => (r.id === 'yours' ? r : { ...r, verdict })), ...more });

Deno.test('an answer is read, and what is not one refused', () => {
  assertEquals([readExits(X), readStudy(S)], [X, S]);
  for (const bad of [null, [], {}, { positions: [] }, { ...X, net: {} }, 'x']) assertEquals(readExits(bad), null);
  for (const bad of [null, {}, { groups: {} }, []]) assertEquals(readStudy(bad), null);
  assertEquals(X.net.rules.map((r) => r.id), Object.keys(RULES) as Report['id'][], 'every rule has its words, in the server’s order');
  assert(X.net.rules.every((r) => r.id === 'yours' || r.verdict in VERDICT) && S.tests.every((t) => t.verdict in RSI_VERDICT));
});

Deno.test('no exit is called better where it could be luck', () => {
  const luck = said(exitFindings(X, judged('luck')));
  assert(luck[0]!.startsWith('None of these exits is clearly better') && !luck.some((l) => /clearly better than what you did, by|best/.test(l)), luck.join('\n'));
  const few = said(exitFindings(X, judged('few')));
  assert(few[0]!.startsWith('With 48 positions') && few[0]!.includes('no exit can be told from luck'));
  const some = said(exitFindings(X, X.net));
  assert(some[0]!.startsWith('15% stop loss: clearly better than what you did, by') && some[1] === 'Clearly worse than what you did: Weekly RSI at 80 a third time.', some.join('\n'));
  // Each plain stop's shake-outs, beside those down by half and what a stop costs.
  const eight = X.net.rules[2]!;
  assert(some[2]!.includes(`8% stop loss: ${eight.shaken} of ${eight.byStop}; 10% stop loss: `) && !some[2]!.includes('RSI'), some[2]);
  assert(some.at(-1)!.includes(`Of your positions, ${X.net.disasters} ended down by half or more`) && some.at(-1)!.includes('sells some that would have come back'));
  assert(!said(exitFindings(X, judged('luck', { disasters: 0 }))).some((l) => l.includes('down by half')));
  assertEquals(exitFindings({ ...X, positions: [] }, X.net), []);
});

Deno.test('the RSI idea is answered as it was tested', () => {
  const of = (more: Partial<RsiStudy>) => said(rsiFindings({ ...S, ...more }));
  const partly = of({});
  assert(partly[0]!.startsWith('Half of it holds') && partly[1] === 'What it did worse than: after a first time.', partly.join('\n'));
  assert(partly[2]!.includes('over 603 times') && partly[2]!.includes('−1.8 points'), partly[2]);
  assert(partly[3]!.includes('in 45% when RSI was at its lowest') && partly[3]!.includes('604 of 1790 first times'), partly[3]);
  assert(of({ verdict: 'yes' })[0]!.startsWith('Your observation holds here'));
  assert(of({ verdict: 'no' })[0]!.includes('does not hold clearly'));
  assertEquals(of({ verdict: 'few', short: true, weeks: 90 }).slice(0, 2), ['This server has 90 weeks of prices, under three years: too short a history to test this. The figures below are only what it has.', 'Too few second times to say whether prices stall after them.']);
});
