import { assertEquals } from 'jsr:@std/assert@1';
import type { Position } from './holdings.ts';
import { ifAdded, type MyPosition, stopLabel } from './my-position.ts';
import { readStops } from './my-stops.ts';
import { checksOf } from './stop-checks.ts';
import { type Close, lastIn, levelOf, oddFall, walkTrail } from './trail.ts';
import { roundsOf } from './trade-analytics.ts';
import type { Context, EventKind } from './trade-context.ts';
import type { Trade } from './tradebook.ts';
import CASES from './holding-cases.json' with { type: 'json' };

// Invented closes from Monday 2 November 2026, weekdays; the server's tests (bins/server tradebook/trail) hold the same.
const week = (...closes: number[]): Close[] => closes.map((c, i) => [new Date(Date.UTC(2026, 10, 2 + Math.floor(i / 5) * 7 + (i % 5))).toISOString().slice(0, 10), c]);
const rule = (avg: number, since = '2026-11-02') => ({ first: 15, trail: 20, avg, since });
const level = (avg: number, ...closes: number[]) => walkTrail(rule(avg), week(...closes)).level;

Deno.test('trailing stop: the higher of the two, and only up', () => {
  assertEquals([level(100), level(100, 100, 104, 106), level(100, 100, 110), level(100, 100, 110, 150, 130, 125)], [85, 85, 88, 120]);
  const w = walkTrail(rule(100), week(100, 150, 121, 120, 119));
  assertEquals(w.high, { day: '2026-11-03', price: 150 });
  assertEquals(w.sold, { day: '2026-11-05', price: 120 });
  assertEquals(w.close, { day: '2026-11-06', price: 119, under: true });
});

Deno.test('trailing stop: closes of before the first buy are no matter', () => {
  assertEquals(walkTrail(rule(100, '2026-11-04'), week(300, 300, 100, 105)).level, 85);
});

Deno.test('trailing stop: buying more moves the first stop, never a trail past it', () => {
  assertEquals([level(95, 100, 90, 92), level(125, 100, 150, 140), level(90, 100, 150, 140), level(145, 100, 150, 140)], [80.75, 120, 120, 123.25]);
  assertEquals(levelOf({ first: 15, trail: 20, avg: 1442 }, 0), 1225.7);
  const p: MyPosition = { parts: [], qty: 100, cost: 10_000, avg: 100, since: null, lots: [] };
  // 100 more at 90: 95 each, 80.75.
  const a = ifAdded(p, { shares: 100 }, 90, (avg) => levelOf({ first: 15, trail: 20, avg }, 100))!;
  assertEquals([a.avg, a.stop!.rs], [95, 80.75 * 200 - 19_000]);
  assertEquals(stopLabel(p, 85, 100, false, 'trail'), 'Trail · −₹1,500 · −15.0%');
  assertEquals(stopLabel(p, 85, 100, true, 'trail'), 'Trail · −15.0%');
});

Deno.test('trailing stop: today’s close is in from 16:30 in India', () => {
  assertEquals(lastIn(Date.UTC(2026, 10, 4, 10, 59)), '2026-11-03');
  assertEquals(lastIn(Date.UTC(2026, 10, 4, 11, 0)), '2026-11-04');
});

Deno.test('trailing stop: rows of before read as they did', () => {
  const got = readStops({ A: { price: 90, now: 90, on: '2026-10-01' }, B: { price: 1, now: 85, how: 'trail', trail: { first: 15, trail: 20, avg: 100, since: '2026-11-02', high: { day: '2026-11-03', price: 100 } }, close: { day: '2026-11-05', price: 84, under: true } } });
  assertEquals([got.A!.trail, got.A!.close, got.B!.now, got.B!.trail!.gone, got.B!.close!.under], [undefined, undefined, 85, false, true]);
});

Deno.test('holdings’ checks: no stop, closed under it, too much at risk', () => {
  const row = (market: string, planned: boolean, stop: number, close: number, risk: number) => ({ market, planned, stop, risk, health: { close } }) as unknown as Position;
  const rows = [row('A', false, 92, 100, 5_000), row('B', true, 90, 85, 0), row('C', true, 90, 100, 1_100), row('D', true, 90, 100, 1_000)];
  const got = checksOf(rows, (m) => (m === 'C' ? true : null), 100_000, 1);
  // B by the price here, C by the server's word of its last close; C loses 1.1%, D just the 1%.
  assertEquals(got, { none: ['A'], look: [], under: ['B', 'C'], risk: ['C'] });
  // One asleep has no stop at work, and is not one that never had any.
  const why = checksOf(rows, () => null, 100_000, 1, (m) => (m === 'A' ? 'asleep' : m === 'D' ? 'late' : null));
  assertEquals([why.none, why.look], [[], ['A', 'D']]);
  assertEquals(checksOf(rows, () => null, 0, 1).risk, []);
});

Deno.test('what is held: the page by the server’s own cases', () => {
  type Case = { name: string; symbol?: string; isin?: string; trades: [string, boolean, number, number, string?][]; events?: [string, number, EventKind][]; jump?: [string, number]; want: { qty: number; avg: number; since: string; entry: string; doubt?: string; parked?: boolean } | null };
  for (const c of CASES as unknown as Case[]) {
    const isin = c.isin ?? 'INE111A01017';
    const trades = c.trades.map(([date, buy, qty, price, other], i): Trade => ({ symbol: c.symbol ?? 'AAA', isin: other ?? isin, date, time: `${date}T10:00:00`, exchange: 'NSE', buy, qty, price, id: String(i), order: `O${i}` }));
    const events = [...(c.events ?? []), ...(c.jump ? [[c.jump[0], c.jump[1], 'jump'] as [string, number, EventKind]] : [])];
    const context: Context = { left: 0, stocks: { [isin.startsWith('INE') ? isin.slice(0, 9) : isin]: { market: 'index:AAA_NS', events, days: {} } } };
    const [o, ...more] = roundsOf(trades, context).open;
    if (!c.want) {
      assertEquals(o, undefined, c.name);
      continue;
    }
    assertEquals(more.length, 0, c.name);
    const round = (v: number) => Math.round(v * 1e6) / 1e6;
    assertEquals([round(o!.qty), round(o!.cost / o!.qty), o!.lots[0]!.date, o!.entry, o!.doubt, o!.parked], [c.want.qty, c.want.avg, c.want.since, c.want.entry, c.want.doubt ?? null, c.want.parked ?? false], c.name);
  }
});

Deno.test('trailing stop: a fall no day’s trading makes is found', () => {
  assertEquals(oddFall(week(300, 320, 160, 158), '2026-11-02'), { day: '2026-11-04', factor: 0.5 });
  assertEquals(oddFall(week(300, 320, 160, 158), '2026-11-04'), null, 'looked at already');
  assertEquals(oddFall(week(300, 240, 200), '2026-11-02'), null, 'two bad days are two bad days');
});

Deno.test('trailing stop: how one stands is read from the server', () => {
  const got = readStops({ A: { price: 85, now: 85, made: 7, trail: { first: 15, trail: 20, avg: 100, since: '2026-11-02', gone: false, checked: '2026-11-05', odd: { day: '2026-11-04', words: 'a demerger', asks: false }, late: null, note: 'x', waits: true } } }).A!;
  assertEquals([got.made, got.trail!.odd, got.trail!.checked, got.trail!.late, got.trail!.note, got.trail!.waits], [7, { day: '2026-11-04', words: 'a demerger', asks: false }, '2026-11-05', '', 'x', true]);
});
