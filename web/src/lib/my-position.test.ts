import { assert, assertEquals, assertAlmostEquals } from 'jsr:@std/assert@1';
import { averageLabel, gainOf, ifAdded, MINE_DEFAULTS, mineShapes, positionOf, stopFacts, stopLabel } from './my-position.ts';
import { readStops, stopKey } from './my-stops.ts';
import { type OpenRound, roundsOf } from './trade-analytics.ts';
import type { Context } from './trade-context.ts';
import type { Trade } from './tradebook.ts';

// Every trade here is invented, and each answer worked out by hand.
let id = 0;
const t = (date: string, buy: boolean, qty: number, price: number, isin = 'INE901Z01019'): Trade => ({ symbol: 'ZENFORGE', isin, date, time: `${date}T10:00:00`, exchange: 'NSE', buy, qty, price, id: String((id += 1)), order: `O${id}` });
const open = (trades: Trade[], context: Context | null = null): OpenRound => roundsOf(trades, context).open[0]!;
const INKS = { avg: '#5ab6ff', stop: '#ffc247', buy: '#888888', back: '#0f0f0fd9' };

Deno.test('my position: after a part sale, the first bought are the first sold', () => {
  // 100 at 100 and 100 at 130; 150 sold: 50 of the second left, costing 130 each.
  const { position: p } = positionOf(open([t('2026-10-01', true, 100, 100), t('2026-10-20', true, 100, 130), t('2026-11-05', false, 150, 150)]), null);
  assertEquals([p!.qty, p!.avg, p!.cost], [50, 130, 6_500]);
  assertEquals(p!.lots, [{ date: '2026-10-20', qty: 50, price: 130 }]);
  assertEquals(gainOf(p!, 143), { rs: 650, pct: 10.000000000000009 });
  // At 117, 13 a share: 650 lost, 10% under the average; from a price of 130, 10% lower too.
  const s = stopFacts(p!, 117, 130);
  assertEquals([s.rs, s.locks, s.hit], [-650, false, false]);
  assertAlmostEquals(s.fromAvg, -10);
  assertAlmostEquals(s.fromNow!, -10);
});

Deno.test('my position: a split since the buy makes more shares of a lower cost', () => {
  const context: Context = { left: 0, stocks: { INE901Z01: { events: [['2026-10-15', 0.2, 'split']], days: {} } } };
  // 20 at 1,000, then 1 into 5: 100 at 200.
  const o = open([t('2026-10-01', true, 20, 1_000)], context);
  assertEquals([o.qty, o.cost, o.doubt], [100, 20_000, null]);
  const { position: p } = positionOf(o, null);
  assertEquals([p!.avg, p!.lots[0]!.price, p!.lots[0]!.qty], [200, 200, 100]);
});

Deno.test('my position: two brokers’ shares add up, each named, once', () => {
  // Zerodha 50 at 130 (6,500); Dhan 30 at 150 (4,500): 80 for 11,000, 137.50 each.
  const { position: p } = positionOf(open([t('2026-10-20', true, 50, 130)]), { qty: 30, avg: 150 });
  assertEquals(p!.parts, [{ broker: 'Zerodha', qty: 50, cost: 6_500 }, { broker: 'Dhan', qty: 30, cost: 4_500 }]);
  assertEquals([p!.qty, p!.avg], [80, 137.5]);
  // Nothing held in either: nothing.
  assertEquals(positionOf(null, null), { position: null, why: null });
  assertEquals(positionOf(null, { qty: 0, avg: 150 }).position, null);
});

Deno.test('my position: parked cash and a cost not known are left out, with why', () => {
  const o = open([t('2026-10-20', true, 50, 130)]);
  assert(positionOf({ ...o, parked: true }, null).why!.includes('parked'));
  const doubted = positionOf({ ...o, doubt: 'action' }, { qty: 30, avg: 150 });
  assertEquals([doubted.position!.qty, doubted.position!.parts.length], [30, 1], 'Dhan’s own still shown');
  assert(doubted.why!.includes('rights issue'));
});

Deno.test('my position: a stop above the average locks a gain in', () => {
  const p = { qty: 50, cost: 6_500, avg: 130 };
  const s = stopFacts(p, 143, 160);
  assertEquals([s.rs, s.locks], [650, true]);
  assertEquals(stopLabel(p as never, 143, 160, false), 'Stop · +₹650 · +10.0%');
  assertEquals(stopLabel(p as never, 117, 130, false), 'Stop · −₹650 · −10.0%');
  // The price under it already.
  assert(stopLabel(p as never, 117, 110, false).endsWith('price is under it'));
});

Deno.test('my position: amounts hidden, no rupees and no shares are written', () => {
  const p = positionOf(open([t('2026-10-20', true, 50, 130)]), null).position!;
  assertEquals(averageLabel(p, 143, false), 'Avg · ₹6,500 · +10.0%');
  const said = [averageLabel(p, 143, true), stopLabel(p, 117, 143, true), stopLabel(p, 140, 143, true), ...mineShapes(p, 117, 143, { mineHide: '1', mineBuys: '1' }, INKS).map((s) => s.label ?? '')];
  for (const s of said) assert(!/₹|\b50\b/.test(s), s);
});

Deno.test('my position: its lines run from the last candle on, and only the stop is dragged unpicked', () => {
  const p = positionOf(open([t('2026-10-20', true, 50, 130)]), null).position!;
  const lines = mineShapes(p, 117, 143, { mineBuys: '1' }, INKS);
  assertEquals(lines.map((l) => [l.style.fromLast, l.style.grab === '1']), [[true, false], [true, false], [true, true]]);
});

Deno.test('my position: adding, in shares or rupees', () => {
  const p = positionOf(open([t('2026-10-20', true, 50, 130)]), null).position!;
  // 50 more at 150: 100 for 14,000, 140 each; at a stop of 126, 1,400 lost.
  const a = ifAdded(p, { shares: 50 }, 150, 126)!;
  assertEquals([a.qty, a.avg, a.spent, a.stop!.rs], [100, 140, 7_500, -1_400]);
  // 10,000 rupees at 150 buys 66 whole shares, not 66.67.
  assertEquals(ifAdded(p, { rupees: 10_000 }, 150, null)!.shares, 66);
  assertEquals(ifAdded(p, { rupees: 10_000 }, 150, null)!.stop, null);
  assertEquals([ifAdded(p, { shares: 0 }, 150, null), ifAdded(p, { shares: 5 }, 0, null), ifAdded(p, { rupees: 100 }, 150, null)], [null, null, null]);
});

Deno.test('my position: its lines, each with a switch', () => {
  const p = positionOf(open([t('2026-10-20', true, 50, 130)]), null).position!;
  const names = (look: Record<string, string>, stop: number | null = 117) => mineShapes(p, stop, 143, look, INKS).map((s) => s.label!.split(' · ')[0]);
  assertEquals(names({}), ['Avg', 'Stop'], 'the buys are not drawn until asked for');
  assertEquals(names({ mineBuys: '1' }).length, 3);
  assertEquals(names({ mineAvg: '0' }), ['Stop']);
  assertEquals(names({ mineStop: '0' }), ['Avg']);
  assertEquals(names({}, null), ['Avg']);
  assertEquals(names({ mine: '0', mineBuys: '1' }), []);
  assertEquals(mineShapes(null, 117, 143, {}, INKS), [], 'gone once nothing is held');
  assertEquals(MINE_DEFAULTS.minePics, '0');
});

Deno.test('planned stops: kept by the company, whatever ISIN a split gives it', () => {
  const of = new Map([['index:ZENFORGE_NS', 'INE901Z01019'], ['index:ZENFORGE_BO', 'INE901Z01027'], ['index:FUND_NS', 'INF732E01037']]);
  const isins = { of } as never;
  assertEquals(['index:ZENFORGE_NS', 'index:ZENFORGE_BO', 'index:FUND_NS', 'index:NEW_NS'].map((m) => stopKey(m, isins)), ['INE901Z01', 'INE901Z01', 'INF732E01037', 'index:NEW_NS']);
  const got = readStops({ A: { price: 90, now: 18, on: '2026-10-01', alert: 7, moved: true }, B: { price: 0 }, C: null, D: { price: '12' } });
  assertEquals(Object.keys(got), ['A', 'D']);
  assertEquals([got.A!.now, got.A!.alert, got.A!.moved, got.D!.now], [18, 7, true, 12]);
  assertEquals(readStops('nonsense'), {});
});
