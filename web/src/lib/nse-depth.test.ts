/// <reference lib="deno.ns" />
import { assert, assertEquals } from 'jsr:@std/assert@1';
import { isNseStock, readColumn, sizeOf } from './nse-depth.ts';
import { MID, ROWS } from './heatmap.ts';

Deno.test('the server streams NSE stocks’ books alone', () => {
  assert(isNseStock('index:RELIANCE_NS'));
  assert(isNseStock('index:M_M_NS'));
  for (const m of ['index:NIFTY_50_NSEI', 'index:RELIANCE_BO', 'binance-perp:BTCUSDT', 'index:reliance_ns']) assert(!isNseStock(m), m);
});

Deno.test('a kept size comes back as the codec keeps it: within a few percent', () => {
  assertEquals(sizeOf(0), 0);
  // crates/codec heat::quantize(500) = round(log2(1 + 500 × 100) × 16) = 250.
  const back = sizeOf(250);
  assert(Math.abs(back / 500 - 1) < 0.03, String(back));
  assert(Math.abs(sizeOf(1) - 0.000443) < 1e-5);
});

Deno.test('a d frame becomes a column: rows from o, the rest empty', () => {
  const c = readColumn({ s: 'RELIANCE_NS', T: 1_797_300_000_000, step: 0.2, mid: 1283.7, base: 6290, o: MID - 1, q: [250, 0, 250], b: 250, n: '200' })!;
  assertEquals([c.time, c.step, c.mid, c.base, c.levels], [1_797_300_000_000, 0.2, 1283.7, 6290, '200']);
  assertEquals(c.sizes.length, ROWS);
  assert(Math.abs(c.sizes[MID - 1]! - 500) < 15);
  assertEquals(c.sizes[MID], 0);
  assert(c.sizes[MID + 1]! > 0);
  assertEquals(c.bid, 0, 'never more than the middle row holds');
  assertEquals([...c.sizes].filter((v) => v > 0).length, 2);
  // Rows past the top are let go; nonsense is none.
  const top = readColumn({ T: 1, step: 1, mid: 1, base: 0, o: ROWS - 1, q: [10, 10, 10], b: 0 })!;
  assertEquals([...top.sizes].filter((v) => v > 0).length, 1);
  for (const bad of [null, 'x', { T: 1, step: 0, mid: 1, base: 0, q: [] }, { T: 1, step: 1, mid: 1, base: 0.5, q: [] }, { T: 1, step: 1, mid: 1, base: 0 }]) assertEquals(readColumn(bad), null);
});
