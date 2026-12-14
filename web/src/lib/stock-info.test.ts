import { assert, assertEquals } from 'jsr:@std/assert';
import { circuit, deliveryBars, deliveryDrawing, facts, resultsFact } from './stock-info.ts';
import type { Health } from './holdings.ts';

const DAY = 86_400_000;

Deno.test('circuit limits come from the band, none for F&O stocks', () => {
  assertEquals(circuit(100, '5'), { upper: 105, lower: 95, band: 5 });
  assertEquals(circuit(100, 'No Band'), null);
  assertEquals(circuit(100, null), null);
});

Deno.test('delivery lines up with daily and weekly bars', () => {
  const rows: [number, number][] = [[0, 40], [DAY, 60], [2 * DAY, 50], [7 * DAY, 30]];
  const daily = deliveryBars([0, DAY, 2 * DAY, 3 * DAY], rows);
  assertEquals([...daily.pct].slice(0, 3), [40, 60, 50]);
  assert(Number.isNaN(daily.pct[3]!), 'no file that day');
  assertEquals(daily.avg[2], 50);
  const weekly = deliveryBars([0, 7 * DAY], rows, 7 * DAY);
  assertEquals([...weekly.pct], [50, 30]);
});

Deno.test('the drawing holds a histogram, its colours and the average', () => {
  const d = deliveryDrawing([0, DAY], [[0, 40], [DAY, 90]]);
  assertEquals(d.values.length, 6);
  assert(d.meta.startsWith('pane\t1\nplot\thistogram'));
  assert(d.values[3] !== d.values[2], 'a high day is coloured apart');
});

Deno.test('facts read a stock’s health', () => {
  const h = { market: 'index:X_NS', close: 200, change: 1, ret1m: null, ret3m: null, ret6m: null, ret1y: null, sma50: 190, sma200: 150, rising200: true, high52: 210, low52: 100, atr: 6, rs: 85, template: true, vol_ratio: 2, delivery: 55, delivery_avg: 40, adr: 3.2, band: '20', mcap: 123456 } as Health;
  const got = Object.fromEntries(facts(h).map((f) => [f.label, f.value]));
  assertEquals(got.Circuit, '20% · 160.0 – 240.0');
  assertEquals(got.RS, '85');
  assertEquals(got.RVol, '2.0×');
  assertEquals(got.Trend, 'Stage 2 ✓');
  assertEquals(got['M.Cap'], '₹1.23 L Cr · Large');
});

Deno.test('the results line reads the last reaction and the average size', () => {
  const f = resultsFact([{ kind: 'results', at: Date.UTC(2026, 7, 10), reaction: -4 }, { kind: 'order', at: 0 }, { kind: 'results', at: Date.UTC(2026, 10, 12), reaction: 6 }]);
  assertEquals(f?.value, '+6.0% (Nov 26) · avg ±5.0%');
  assertEquals(resultsFact([{ kind: 'order', at: 0 }]), null);
});
