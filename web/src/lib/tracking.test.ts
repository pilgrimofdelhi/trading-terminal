import { assert, assertEquals } from 'jsr:@std/assert@1';
import file from '../../scripts/mock-track.json' with { type: 'json' };
import { facts, headline, needWords, noteWords, parseTrack, parseTracks, pathsOf, PLACES, RULES, span, type Track, trackApi, WHY } from './tracking.ts';
import { trackFileName, trackText } from './tracking-export.ts';

const T = file as unknown as Track;
const text = (f: { text: string; values: (string | number)[] }) => f.text.replace(/\{(\d+)\}/g, (_, i) => String(f.values[Number(i)] ?? '??'));
const verdict = (v: 'up' | 'down' | 'luck', gap: number): Track => ({ ...T, verdict: { gap, ci90: [gap - 1, gap + 1], halves: [gap, gap], verdict: v } });

Deno.test('no verdict before its time, however good the figures', () => {
  const said = text(headline({ ...T, lines: T.lines.map((l) => ({ ...l, main: 9e6 })) }));
  assert(said.startsWith('Too early to tell:') && !/beat|better|ahead/.test(said));
  assert(!facts(T).some((f) => /beat|better|clearly/.test(text(f))));
  assert(text(headline({ ...T, day: null })).startsWith('Begun.'));
  assert(text(headline(verdict('up', 12.34))).includes('clearly beat') && text(headline(verdict('up', 12.34))).includes('12.3 points'));
  assert(text(headline(verdict('down', -8))).includes('clearly did worse') && text(headline(verdict('down', -8))).includes('by 8.0 points'));
  assert(text(headline(verdict('luck', 3))).includes('could be luck'));
});

Deno.test('how long it needs, in words, with a study and without', () => {
  assertEquals([12, 23, 24, 30, 36, 55].map(span), ['12 months', '23 months', '2 years', '2½ years', '3 years', '4½ years']);
  assert(text(needWords(T.need)).includes('It will say nothing before 4½ years') && text(needWords(T.need)).includes('8 times in 10'));
  const none = text(needWords({ months: 36, trades: 100, sees: null, spread: null, years: null, studied: null }));
  assert(none.includes('3 years and 100 signals') && none.includes('My entry and exit'));
});

Deno.test('every word a track can need is there', () => {
  for (const r of T.sold) assert(WHY[r.why], r.why);
  for (const r of T.tomorrow) assert(PLACES[r.place], r.place);
  for (const kind of ['revised', 'scaled', 'renamed', 'torn', 'gone', 'lapsed'] as const) assert(!/\?\?|undefined|NaN/.test(text(noteWords({ kind, stock: 'ABC', day: '2026-12-25', figure: null, to: null }))));
  assert(facts(T).every((f) => !/\?\?|undefined|NaN/.test(text(f))) && facts({ ...T, lines: [] }).length === 0);
});

Deno.test('the lines begin at the money and stay in the picture', () => {
  const p = pathsOf(T.lines, T.capital, 800, 180);
  for (const l of [p.main, p.own, p.middle, p.nifty50, p.nifty500, p.band]) {
    assert(!/NaN|Infinity/.test(l));
    assert([...l.matchAll(/,(-?[\d.]+)/g)].every((m) => Number(m[1]) >= 0 && Number(m[1]) <= 180));
  }
  assertEquals(new Set([p.main, p.own, p.middle, p.nifty50].map((l) => l.split('L')[0])).size, 1);
  assert(!/NaN/.test(pathsOf(T.lines.slice(0, 1).map((l) => ({ ...l, main: T.capital, own: T.capital, lists: [T.capital, T.capital, T.capital] as [number, number, number], nifty50: null, nifty500: null })), T.capital, 800, 180).main));
});

Deno.test('the file holds the rules, the time needed and every table', () => {
  const t = trackText(T, '2026-12-25 20:00', '1.0');
  const rows = (name: string) => t.split(`csv ${name}\n`)[1]!.split('\n```')[0]!.split('\n');
  assertEquals(trackFileName(T), `stonky-tracking-${T.day}.md`);
  assertEquals(['open', 'own_plan_open', 'tomorrow', 'sold', 'days'].map((n) => rows(n).length - 1), [T.open.length, T.own.length, T.tomorrow.length, T.sold.length, T.lines.length]);
  assert(RULES.every((r) => t.includes(r)) && t.includes(text(headline(T))) && t.includes(text(needWords(T.need))) && t.includes('no order was placed'));
  assert(!/undefined|NaN|\[object|\?\?/.test(t));
  assert(!/undefined|NaN/.test(trackText({ ...T, day: null, open: [], own: [], tomorrow: [], sold: [], lines: [], notes: [], every: { signals: 0, bought: 0, closed: 0, ret: null, drawn: 0, drawnRet: null } }, '', '')));
});

Deno.test('answers that are no track are turned away, and the requests are as the server has them', async () => {
  assert(parseTrack(file) && !parseTrack({ id: 'x' }) && !parseTracks({}) && parseTracks({ tracks: [], need: T.need }));
  const asked: string[] = [];
  const f = ((url: string, init: RequestInit) => (asked.push(`${init.method} ${url} ${init.body ?? ''}`), Promise.resolve(new Response('{"id":"a-1"}')))) as unknown as typeof fetch;
  assertEquals(await trackApi.start(true, f), { ok: true, value: 'a-1' });
  await trackApi.end('a/1', f);
  assertEquals(asked, ['POST /api/edgelab/tracks {"replace":true}', 'POST /api/edgelab/tracks/a%2F1/end ']);
});
