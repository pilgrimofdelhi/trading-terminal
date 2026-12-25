import { assert, assertEquals } from 'jsr:@std/assert@1';
import file from '../../scripts/mock-plans.json' with { type: 'json' };
import { progressFrac, progressTxt } from './edgelab.ts';
import { answers, BUILDS, CHECKED, ENTRIES, EXITS, type Gap, headline, notes, suggestions, type SwingPlans, type Word } from './swing-plans.ts';
import { plansFileName, plansText } from './swing-plans-export.ts';

const P = file.result.plans as unknown as SwingPlans;
const text = (f: { text: string; values: (string | number)[] }) => f.text.replace(/\{(\d)\}/g, (_, i) => String(f.values[Number(i)]));
/** The same run with every verdict one word: what is said when nothing, or everything, is clear. */
function judged(w: Word, choice: 'held' | 'luck' | 'no' | 'few'): SwingPlans {
  const p = structuredClone(P);
  const set = (g: Gap | null | undefined) => g && (g.verdict = w);
  p.entries.forEach((e) => e.spans.forEach((s) => set(s.against)));
  [...p.exits, ...p.builds].forEach((s) => s.rows.forEach((r) => (set(r.against), set(r.fallAgainst))));
  p.backs.forEach((b) => set(b.against));
  p.choice!.verdict = choice;
  return p;
}

Deno.test('every name the server uses has its words', () => {
  assert(P.entries.every((e) => e.id in ENTRIES) && P.exits.every((s) => s.rows.every((r) => r.id in EXITS)) && P.builds.every((s) => s.rows.every((r) => r.id in BUILDS)));
  assertEquals(P.exits[0]!.rows.map((r) => r.id), Object.keys(EXITS));
});

Deno.test('where nothing holds up the first line says so, and nothing is suggested', () => {
  const luck = judged('luck', 'no');
  luck.choice!.nifty.gap = -2;
  luck.choice!.random.gap = 1;
  assertEquals(text(headline(luck)), `Nothing here held up. The plan that looked best before 7 Mar 2023 did no better afterwards than NIFTY 50.`);
  assertEquals(suggestions(luck), []);
  const said = answers(luck).map((a) => text(a.say));
  assertEquals(said.length, 5);
  assert(said[0]!.startsWith('None of the four did clearly better than random') && said[1]!.startsWith('None of the thirteen others') && said[2]!.includes('could be luck') && said[3]!.startsWith('No clear difference'), said.join('\n'));
  assert(text(headline(judged('luck', 'luck'))).startsWith('Nothing here is proven.') && text(headline(judged('few', 'few'))).startsWith('Too little history'));
  assert(text(headline({ ...P, choice: null })).startsWith('Too little history') && answers({ ...P, choice: null, accounts: [] })[4]!.say.text.startsWith('No plan could be chosen'));
});

Deno.test('what is clear is said with its figure, one way or the other, and four lines at most', () => {
  for (const [w, choice] of [['up', 'held'], ['down', 'no']] as const) {
    const p = judged(w, choice);
    const hints = suggestions(p).map(text);
    assert(hints.length === 4 && hints.every((h) => /\d/.test(h) && !h.includes('{') && !h.includes('undefined')), hints.join('\n'));
    assert(answers(p).every((a) => !/\{\d\}|undefined|NaN/.test(text(a.say))));
  }
  assert(text(suggestions(judged('up', 'held'))[0]!).startsWith('Try the plan that held up, small at first: buy a new uptrend'));
  // Clear trade by trade, but an account that made less than the index is no plan to try.
  const poor = judged('luck', 'held');
  poor.accounts[0]!.later.aYear = poor.indices[0]!.later!.aYear - 1;
  assertEquals(suggestions(poor), []);
  // Clear in one case of eight is not a rule.
  const once = judged('luck', 'no');
  once.backs[0]!.against.verdict = 'up';
  assertEquals(suggestions(once), []);
  assert(text(answers(once)[2]!.say).includes('clearly better in 1 of 8 cases'));
  assert(text(answers(judged('down', 'no'))[3]!.say).includes('made clearly less than one lump sum after 4 of 4 entries'));
});

Deno.test('the file holds the answer, what was done and every table', () => {
  const t = plansText(P, '2026-12-23 18:20', '1.0');
  assertEquals(plansFileName(P), `stonky-swing-plans-${P.to}.md`);
  assert(t.startsWith('# Swing plans') && t.includes(text(headline(P))) && notes(P).every((n) => t.includes(n)));
  const rows = (name: string) => t.split(`csv ${name}\n`)[1]!.split('\n```')[0]!.split('\n').slice(1);
  assertEquals([rows('entries').length, rows('exits').length, rows('buying_back').length, rows('building').length, rows('accounts').length, rows('choice_checked').length], [30, 70, 8, 25, 8, 2]);
  assertEquals(CHECKED.down, 'Not ahead');
  assert(!rows('choice_checked').some((r) => JSON.stringify(r).includes('Clearly worse')));
  assert(!/undefined|NaN|\[object/.test(t));
  // Each row as wide as its head.
  for (const block of t.split('```csv ').slice(1)) {
    const [head, ...lines] = block.split('\n```')[0]!.split('\n').slice(1);
    const width = (l: string) => l.replace(/"[^"]*"/g, '').split(',').length;
    assert(lines.every((l) => width(l) === width(head!)), head);
  }
  assert(plansText({ ...P, choice: null, accounts: [], earlier: null }, '', '').includes('Too little history'));
});

Deno.test('its progress runs forward through its own steps', () => {
  const at = (phase: string, done: number) => progressFrac({ phase, done, total: 10, day: null, trades: 0 });
  const all = ['delisted', 'entries', 'exits', 'building', 'account', 'earlier'].flatMap((p) => [at(p, 0), at(p, 10)]);
  assert(all.every((v, i) => i === 0 || v >= all[i - 1]!) && all.at(-1) === 1, all.join(' '));
  assertEquals(progressTxt({ phase: 'entries', done: 3, total: 9, day: null, trades: 0 }), 'Finding the entries: 3 of 9 stocks');
});
