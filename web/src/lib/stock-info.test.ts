import { assert, assertEquals } from 'jsr:@std/assert';
import { bandOf, circuit, type CircuitAnswer, dhanCircuitFacts, facts, resultsFact, rupees, withCircuit } from './stock-info.ts';
import type { Health } from './holdings.ts';

Deno.test('circuit limits come from the band, none for F&O stocks', () => {
  assertEquals(circuit(100, '5'), { upper: 105, lower: 95, band: 5 });
  assertEquals(circuit(100, 'No Band'), null);
  assertEquals(circuit(100, null), null);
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

Deno.test('live: today’s circuit is worked from the close before, not the price now', () => {
  const h = { market: 'index:X_NS', close: 210, change: 5, sma200: null, high52: 0, low52: 0, atr: null, rs: null, template: false, vol_ratio: 2, band: '20' } as unknown as Health;
  const live = facts(h, true);
  assertEquals(live.find((f) => f.label === 'Circuit')?.value, '20% · 160.0 – 240.0');
  assert(live.find((f) => f.label === 'RVol')!.tip.includes('today’s volume so far'));
  assertEquals(facts(h).find((f) => f.label === 'Circuit')?.value, '20% · 168.0 – 252.0', 'after the close: the next session’s');
});

Deno.test('the results line reads the last reaction and the average size', () => {
  const f = resultsFact([{ kind: 'results', at: Date.UTC(2026, 7, 10), reaction: -4 }, { kind: 'order', at: 0 }, { kind: 'results', at: Date.UTC(2026, 10, 12), reaction: 6 }]);
  assertEquals(f?.value, '+6.0% (Nov 26) · avg ±5.0%');
  assertEquals(resultsFact([{ kind: 'order', at: 0 }]), null);
});

Deno.test('an estimated results day reads est., never as an announced one', () => {
  const f = resultsFact([{ kind: 'results', at: Date.UTC(2024, 10, 12), reaction: -10 }, { kind: 'results', at: Date.UTC(2024, 7, 9), reaction: 10, estimated: true }]);
  assertEquals(f?.value, '-10.0% (Nov 24) · avg ±10.0%', 'the last is NSE’s meeting');
  assert(f!.tip.includes('1 of these dates is an estimate (est.)'), f!.tip);
  const e = resultsFact([{ kind: 'results', at: Date.UTC(2024, 7, 9), reaction: 10, estimated: true }]);
  assertEquals(e?.value, '+10.0% (Aug 24 est.) · avg ±10.0%');
});

// RELIANCE on 2026-12-14, as Dhan's detailed scrip master gave it: Friday's close 1284.7 ± 10%, rounded inward to the tick.
const DHAN: CircuitAnswer = { source: 'dhan', upper: 1413.1, lower: 1156.3, freezeQty: 67662, asOf: '2026-12-14', close: 1284.7 };

Deno.test('Dhan’s circuit reads in rupees with its band and source', () => {
  const [row, ...rest] = dhanCircuitFacts(DHAN);
  assertEquals(row!.label, 'Circuit');
  assertEquals(row!.value, '1,413.10 – 1,156.30 (±10%) · Dhan');
  assert(row!.tip.includes('Dhan’s daily instrument list'), row!.tip);
  assert(row!.tip.includes('14 Dec'), row!.tip);
  assert(row!.tip.includes('67,662 shares'), row!.tip);
  assert(row!.tip.includes('revise the band during the session'), 'the intraday caveat');
  assertEquals(rest, [], 'no distance without a last price');
  assertEquals(rupees(123456.5), '1,23,456.50');
  assertEquals(dhanCircuitFacts({ ...DHAN, upper: 1512.4, lower: 1009.2, close: null })[0]!.value, '1,512.40 – 1,009.20 (±20%) · Dhan');
  // BSE: no freeze quantity.
  assert(!dhanCircuitFacts({ ...DHAN, freezeQty: null })[0]!.tip.toLowerCase().includes('freeze'));
});

Deno.test('bands come out whole where the ticks shaved them', () => {
  assertEquals(bandOf(1413.1, 1156.3, 1284.7), 10);
  // A 5% band on ₹3.37 is ₹3.53 – ₹3.21 at a 1-paisa tick: 4.75% each way.
  assertEquals(bandOf(3.53, 3.21, 3.37), 5);
  assertEquals(bandOf(100.5, 99.5, 100), 0.5);
  assertEquals(bandOf(5.1, 4.9), 2);
  assertEquals(bandOf(105, 95, 100), 5);
});

Deno.test('the distance to each limit from the last price', () => {
  const rows = dhanCircuitFacts(DHAN, 1300);
  assertEquals(rows[1]!.label, 'To circuit');
  assertEquals(rows[1]!.value, '▲ 8.7% · ▼ 11.1%');
  assertEquals(rows[1]!.tone, undefined);
  assertEquals(dhanCircuitFacts(DHAN, 1400)[1]!.tone, 'up', 'near the upper circuit');
  assertEquals(dhanCircuitFacts(DHAN, 1160)[1]!.tone, 'down', 'near the lower circuit');
  assertEquals(dhanCircuitFacts(DHAN, 1500).length, 1, 'a price outside the band (revised intraday) gives no distance');
});

Deno.test('the bhavcopy row stays when Dhan has nothing', () => {
  const h = { market: 'index:X_NS', close: 200, change: 1, ret1m: null, ret3m: null, ret6m: null, ret1y: null, sma50: null, sma200: null, rising200: null, high52: 0, low52: 0, atr: null, rs: null, template: false, vol_ratio: null, delivery: null, delivery_avg: null, adr: null, band: '20', mcap: 123456 } as Health;
  const base = facts(h);
  const fallback: CircuitAnswer = { source: 'bhavcopy', upper: 240, lower: 160, band: '20', asOf: '2026-12-11', close: 200, why: 'no limits from the broker' };
  assertEquals(withCircuit(base, fallback, 210), base);
  assertEquals(withCircuit(base, null, 210), base);
  assertEquals(dhanCircuitFacts({ ...DHAN, upper: null }), []);
  // Dhan's row in the bhavcopy's place, the distance after it.
  const got = withCircuit(base, DHAN, 1300).map((f) => f.label);
  assertEquals(got, ['M.Cap', 'Circuit', 'To circuit']);
  assertEquals(withCircuit(base, DHAN)[1]!.value, '1,413.10 – 1,156.30 (±10%) · Dhan');
  // An F&O stock ("No Band" on NSE's list) gets Dhan's band too, after M.Cap.
  const fno = facts({ ...h, band: null });
  assertEquals(withCircuit(fno, DHAN).map((f) => f.label), ['M.Cap', 'Circuit']);
});
