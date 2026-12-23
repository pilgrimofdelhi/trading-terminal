import { assert, assertEquals } from 'jsr:@std/assert@1';
// @ts-ignore: a script, untyped
import { MOCK_EXITS, MOCK_TRENDS } from '../../scripts/mock-exits.mjs';
import { APART, buildFindings, type BuildReading, type Built, months, PLANS, readTrends, RETURN, RISK, trendFindings, type Trends } from './exit-trends.ts';

const T = MOCK_TRENDS as unknown as Trends;
const B = MOCK_EXITS.build as unknown as Built;
const said = (f: { text: string; values: (string | number)[] }[]) => f.map((x) => x.text.replace(/\{(\d)\}/g, (_, i) => String(x.values[Number(i)])));

Deno.test('an answer is read, and what is not one refused', () => {
  assertEquals(readTrends(T), T);
  for (const bad of [null, {}, [], { ...T, build: undefined }, { ...T, readings: [] }]) assertEquals(readTrends(bad), null);
  for (const r of [...T.build.readings, ...B.readings]) {
    assertEquals(r.plans.map((p) => p.id), Object.keys(PLANS) as (keyof typeof PLANS)[]);
    assert(r.plans.slice(1).every((p) => p.verdict && RETURN[p.verdict] && p.fallVerdict && RISK[p.fallVerdict]));
  }
  assert(T.rises.slice(1).every((r) => r.verdict && APART[r.verdict]));
  assertEquals([months(252), months(null)], [12, null]);
});

Deno.test('the lower risk and the lower return are named, and only where clear', () => {
  const r = B.readings[0]!;
  const out = said(buildFindings(r));
  assert(out[0]!.startsWith('Lower return than all on day one, clearly') && out[0]!.includes('Every day for 40 sessions (') && !out[0]!.includes('40%, then every day'), out[0]);
  assert(out[1]!.startsWith('Lower risk, clearly') && out[1]!.includes('40%, then days above your average ('), out[1]);
  assertEquals(out[2], 'So these were both the lower risk and the lower return: Every day for 40 sessions; 40%, more as it rises. Money kept back neither falls nor earns.');
  assert(out[3]!.startsWith('Buying every day did not even the price out downwards') && out[3]!.includes('2.5% above'), out[3]);
  const change = (c: Partial<BuildReading['plans'][number]>): BuildReading => ({ ...r, plans: r.plans.map((p) => (p.id === 'once' ? p : { ...p, ...c })) });
  assert(said(buildFindings(change({ verdict: 'luck', fallVerdict: 'luck' })))[0]!.includes('could be luck'));
  assert(said(buildFindings(change({ verdict: 'few', fallVerdict: 'few' })))[0]!.startsWith('With 37 cases'));
  assert(said(buildFindings(change({ cost: -3 }))).some((l) => l.startsWith('Buying every day did lower the price') && l.includes('3.0% below')));
  assertEquals(buildFindings({ ...r, plans: [] }), []);
});

Deno.test('the claim on uptrends is answered as it was tested', () => {
  const of = (...v: Trends['readings'][number]['verdict'][]) => said(trendFindings({ ...T, readings: T.readings.map((r, i) => ({ ...r, verdict: v[i]! })) }));
  assert(of('most', 'most')[0]!.startsWith('Your claim holds'));
  assert(of('fewer', 'fewer')[0]!.startsWith('Your claim does not hold'));
  assert(of('most', 'fewer')[0]!.startsWith('Your claim depends on'));
  assert(of('few', 'few')[0]!.startsWith('Too little history'));
  const out = of('fewer', 'unclear');
  assert(out[0]!.startsWith('Your claim is not settled') && out[1]!.includes('39% still ran after 12 months and 14% after 24') && out[1]!.includes('10.0 months'), out[1]);
  assert(out.some((l) => l.startsWith('A first stop under the start price') && l.includes('52%, 41% or 19%')) && out.at(-1)!.includes('clearly less'), out.join('\n'));
  assertEquals(said(trendFindings({ ...T, starts: 0 })).length, 1);
});
