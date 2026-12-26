import { assert, assertEquals } from 'jsr:@std/assert@1';
import file from '../../scripts/mock-winners.json' with { type: 'json' };
import drawn from '../../scripts/mock-winner-stories.json' with { type: 'json' };
import { MODE_WORD, parseRun, progressFrac, progressTxt } from './edgelab.ts';
import { askWords, beside, type CaseRow, type Check, growthOf, growthTxt, GROUPS, headline, lines, linePath, listed, logTicks, notes, parseStory, placed, showOwn, showTrait, SIGNS, STAGES, type Story, ticks, TRAIT_IDS, TRAITS, VERDICTS, type WinnersResult } from './winners.ts';
import { winnersFileName, winnersText } from './winners-export.ts';

const R = file.result.winners as unknown as WinnersResult;
const S = Object.values(drawn) as unknown as Story[];
const text = (f: { text: string; values: (string | number)[] }) => f.text.replace(/\{(\d+)\}/g, (_, i) => String(f.values[Number(i)] ?? '??'));

Deno.test('every trait, stage and sign the server sends has its words, in its order', () => {
  assert(parseRun(file) !== null && MODE_WORD.winners === 'winners study');
  assertEquals(R.traits.map((t) => t.id), [...TRAIT_IDS]);
  assert(R.cases.every((c) => c.traits.length === TRAIT_IDS.length));
  // Groups stand together, in the page's order.
  assertEquals([...new Set(R.traits.map((t) => t.group))], GROUPS.map((g) => g.id));
  assertEquals(new Set(STAGES.flatMap((s) => s.ids)), new Set(R.stages.map((s) => s.id)));
  assertEquals(Object.keys(SIGNS), R.signs.map((s) => s.id));
  assert([...R.traits, ...R.signs].every((t) => t.apart.verdict in VERDICTS));
});

Deno.test('what it says is whole, and never more than was found', () => {
  const all = [headline(R), ...lines(R)].map(text).concat(notes(R));
  assert(all.every((s) => !/\?\?|undefined|NaN|\{\d/.test(s)), all.join('\n'));
  assert(all.some((s) => s.includes('fifth study of the same years') && s.includes('not proof')));
  const with_ = (v: (i: number) => string): WinnersResult => ({ ...R, traits: R.traits.map((t, i) => ({ ...t, apart: { ...t.apart, pairs: i % 2 ? 62 : 38, verdict: v(i) as 'strong' } })) });
  assert(text(headline(with_(() => 'none'))).startsWith('No trait clearly set the winners apart'));
  assertEquals(text(headline(with_((i) => (i === 10 || i === 11 ? 'strong' : 'built')))), 'What clearly set winners apart at the setup, like for like: strength against other stocks (RS) (winners lower) and below the 52-week high (winners higher).');
  // What chance gives is said beside what was found, and which traits it favours.
  const some = lines(with_((i) => (i === 10 || i === 12 ? 'some' : 'none'))).map(text);
  assert(some[0]!.includes('one or two get this far on prices of pure chance, most often strength against other stocks (RS) and base length'), some[0]);
  assert(!lines(with_((i) => (i === 11 ? 'some' : 'none'))).map(text)[0]!.includes('most often'));
  assert(notes(R).some((n) => n.includes(`${R.young} setups of the last nine months`)) && notes(R).some((n) => n.includes('300 made-up markets')));
  assert(text(headline({ ...R, score: { ...R.score, winners: 0 } })).includes('nothing to compare'));
  assert(lines({ ...R, checks: [] }).map(text).some((s) => s.includes('no trait clear enough for a checklist')));
});

Deno.test('figures: what is not known is a dash, never nought', () => {
  assertEquals([showTrait('profitNow', null), showTrait('profitNow', 38.2), showTrait('profitNow', -6), showTrait('margin', 1.23), showTrait('upDown', 1.5), showTrait('baseWeeks', 1), showTrait('pivots', 4.1)], ['–', '+38%', '−6%', '+1.2 points', '1.50×', '1 week', '4.1']);
  assertEquals([showOwn('profitFaster', 100), showOwn('profitFaster', 0), showOwn('profitFaster', null), showTrait('profitFaster', 57), showOwn('pivots', 4)], ['Yes', 'No', '–', '57% of setups', '4']);
  // Growth on next to nothing has no size to tell; a price that rose so far has.
  assertEquals([showTrait('profitNow', 4_120), showTrait('salesYear', 999), showTrait('yearRise', 1_200), growthTxt(null), growthTxt(-40)], ['over +999%', '+999%', '+1200%', '–', '−40%']);
  const ask = (id: Check['id'], over: boolean, cut: number) => askWords({ id, over, cut });
  assertEquals([ask('underHigh', false, 10), ask('profitTwo', true, 25), ask('pivots', true, 3), ask('nifty200', true, 50), ask('nifty200', false, 50)], ['Below the 52-week high: under 10%', 'Profit growth, 2 quarters before the start: 25% or more', 'Pocket pivots in the 10 weeks before: 3 or more', 'NIFTY 50 over its 200-day average', 'Not: NIFTY 50 over its 200-day average']);
});

Deno.test('the list is filtered and sorted, each case keeping its place in the run', () => {
  const c = (symbol: string, setup: string, rise: number, outcome: string, sector: string | null = null) => ({ symbol, setup, rise, outcome, sector, setups: ['vcp'], weeks: [1, rise / 2, 1], top: setup }) as unknown as CaseRow;
  const l = [c('BETA', '2020-01-01', 60, 'winner', 'Metals'), c('ALPHA', '2021-01-01', 5, 'failure'), c('GAMMA', '2021-06-01', 90, 'winner')];
  const none = { text: '', outcome: '', kind: '', year: '' } as const;
  const of = (f: object, by: 'rise' | 'symbol' = 'rise', down = true) => listed(l, { ...none, ...f }, by, down).map((x) => x.n);
  assertEquals([of({}), of({}, 'symbol', false), of({ text: 'met' }), of({ outcome: 'winner' }), of({ year: '2021' }), of({ kind: 'flat-base' })], [[2, 0, 1], [1, 0, 2], [0], [2, 0], [2, 1], []]);
});

Deno.test('a story: results in their week, the market beside it, one kind of growth', () => {
  assert(S.length > 0 && S.every((s) => parseStory(s) && s.days.length === s.prices.length && s.days.length === s.pivots.length));
  assertEquals(parseStory({ days: 1 }), null);
  const days = ['2024-01-05', '2024-01-12', '2024-01-18'];
  const g = (day: string) => ({ day, end: '2023-12-31', sales: 1, profit: null, source: 'real' as const });
  assertEquals(placed({ days }, [g('2024-01-06'), g('2024-01-12'), g('2024-02-01')]).map((x) => x.at), [1, 1]);
  const m = (day: string) => ({ day, above20: 1, above50: 2, above200: null, up4: 3, down4: 4 });
  // The stock did not trade on the week's Friday; a week the market has none of is empty.
  assertEquals(beside(days, [m('2023-12-29'), m('2024-01-05'), m('2024-01-19')]).map((x) => x?.day ?? null), ['2024-01-05', null, '2024-01-19']);
  const s = { ...S[0]!, quarters: [g('2024-01-06')], years: [g('2024-01-08')] };
  assertEquals([growthOf(s).by, growthOf({ ...s, quarters: [] }).by, growthOf({ ...s, quarters: [], years: [] }).rows.length], ['quarter', 'year', 0]);
  assertEquals(linePath([1, null, 2, 3], (i) => i, (v) => v), 'M0.0,1.0M2.0,2.0L3.0,3.0');
  assertEquals([ticks(88, 190), ticks(0.4, 1.9)], [[100, 125, 150, 175], [0.5, 1, 1.5]]);
  assertEquals(logTicks(90, 2300), [100, 200, 500, 1000, 2000]);
});

Deno.test('the file has every setup and every figure, empty where not known', () => {
  const t = winnersText(R, '2026-12-25 20:00', '1');
  assertEquals(winnersFileName(R), `stonky-winners-study-${R.to}.md`);
  assert(!/undefined|NaN/.test(t));
  const rows = t.split('csv cases\n')[1]!.split('```')[0]!.trim().split('\n');
  assertEquals(rows.length, R.cases.length + 1);
  assert(TRAIT_IDS.every((id) => rows[0]!.includes(id)) && TRAIT_IDS.every((id) => TRAITS[id].name));
  assertEquals([progressTxt({ phase: 'winread', done: 5, total: 10, day: null }), progressFrac({ phase: 'winjudge', done: 1, total: 1, day: null })], ['Reading the setups: 5 of 10 stocks', 1]);
});
