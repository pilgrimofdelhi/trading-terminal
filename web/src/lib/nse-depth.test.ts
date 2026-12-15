/// <reference lib="deno.ns" />
import { assert, assertEquals } from 'jsr:@std/assert@1';
import { isNseStock, readColumn, sizeOf } from './nse-depth.ts';
import { MID, ROWS, viewRuns } from './heatmap.ts';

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

Deno.test('a d frame carries each side’s shares, bids first', () => {
  // MACPOWER as Dhan's app showed it: NSE's 4,221 bought, 6,352 sold; within the rows the bids the heavier.
  const frame = { T: 1, step: 0.3, mid: 2458.95, base: 8068, o: MID - 7, q: [250], b: 0, n: '200', tot: [4221, 6352], drawn: [2989, 818], x: [4221, 6352] };
  assertEquals(readColumn(frame)!.totals, { held: [4221, 6352], drawn: [2989, 818], exchange: [4221, 6352] });
  assertEquals(readColumn({ ...frame, x: null })!.totals, { held: [4221, 6352], drawn: [2989, 818] });
  // An older server's frame, or nonsense: none.
  assertEquals(readColumn({ ...frame, tot: undefined })!.totals, undefined);
  assertEquals(readColumn({ ...frame, drawn: [1, -2] })!.totals, undefined);
});

/**
 * The page's path for an NSE stock end to end, in the heatmap's own wasm: the server's `d`
 * frames read as the page reads them, put on a 1-minute tape as the worker puts them, and
 * drawn on a 5-minute chart of two sessions with the engine's runs of time (`viewRuns`):
 * the columns stand under the bars they were taken in, the night between takes no room, and
 * each row is at its price.
 */
Deno.test('a stock’s columns stand under their bars and at their prices', async () => {
  const { instance } = await WebAssembly.instantiate(await Deno.readFile(new URL('../wasm/heatmap/heatmap.wasm', import.meta.url)), {});
  // deno-lint-ignore no-explicit-any
  const x = instance.exports as any;
  const mem = () => x.memory.buffer as ArrayBuffer;
  const [BAR, MS] = [300_000, 60_000];
  // 09:15 IST (03:45 UTC) on two days in a row; yesterday's 75 bars, today's 40.
  const day = (d: number) => Date.UTC(2026, 11, 14 + d, 3, 45);
  const [d0, d1] = [day(0), day(1)];
  const tn = d1 + 39 * BAR;
  const step = 0.5;
  const tape = x.tape_new(MS);
  // Shares as the server keeps them (crates/codec heat `quantize`).
  const kept = (size: number) => (size > 0 ? Math.round(Math.log2(1 + size * 100) * 16) : 0);
  // RELIANCE-like rows: a wall of 5,000 at 4,100.00–4,100.50, the rest 100 a row near the mid.
  for (const start of [d0, d1]) {
    for (let t = start; t < Math.min(start + 375 * MS, tn + BAR); t += MS) {
      const base = Math.floor(4064 / step) - MID;
      const q = Array.from({ length: ROWS }, (_, r) => kept((base + r) * step === 4100 ? 5_000 : Math.abs(r - MID) < 20 ? 100 : 0));
      const c = readColumn({ s: 'RELIANCE_NS', T: t, step, mid: 4064.1, base, o: 0, q, b: kept(100), n: '20' })!;
      new Float32Array(mem(), x.heat_input(), ROWS).set(c.sizes);
      x.tape_put(tape, c.time, c.step, c.base, c.mid, c.bid);
    }
  }
  const chart = x.chart_new(tape);
  new Uint32Array(mem(), x.heat_lut(), 256 * 3).set(Uint32Array.from({ length: 256 * 3 }, (_, i) => i + 1));
  x.chart_colormap(chart);
  x.chart_set(chart, 0, 0, 1, 0, 1, 1, 0);
  while (x.chart_sync(chart) > 0);
  // The engine's view: bars 40 to 114 across 850 px, 10 bars of room; then the newest bar's index and the runs.
  const [w, from, room] = [850, 40, 10];
  const view = [from, room, d0 + 40 * BAR, tn, 4110, 4064, 4018, w, 1000, 114, 39, d0 + 39 * BAR, 75, d1];
  const runs = viewRuns(view)!;
  assertEquals(runs.runs, 2);
  const at = x.heat_bytes(runs.bytes.length);
  new Uint8Array(mem(), at, runs.bytes.length).set(runs.bytes);
  assertEquals(x.chart_view(chart, ...view.slice(0, 9), BAR, 0, runs.runs), 1);
  const barX = (i: number) => ((i - 0.5 - from) * w) / (114 + room + 0.5 - from);
  const n = x.chart_heat_ops(chart);
  const ops = Array.from({ length: n }, (_, i) => Array.from(new Float64Array(mem(), x.heat_out() + i * 64, 8)));
  const right = Math.max(...ops.map((o) => o[4]! + o[6]!));
  assert(Math.abs(right - barX(115)) < 1e-6, `the newest column ends with the newest bar: ${right} vs ${barX(115)}`);
  const night = barX(75);
  assert(ops.every((o) => o[4]! + o[6]! <= night + 1e-6 || o[4]! >= night - 1e-6), 'no copy across the night');
  // Each row at its price: the wall's row spans 4,100.00 to 4,100.50 on the price axis (y 0 is 4,110, y 1000 is 4,018).
  const y = (p: number) => ((4110 - p) / 92) * 1000;
  assert(x.chart_hover(chart, barX(100), y(4100.25), 3) === 1);
  const hover = Array.from(new Float64Array(mem(), x.heat_out(), 3 * 9 + 2 * 3 + 3));
  // 3 times, span, 3 prices (highest first), step, 9 sizes: the middle cell is the wall, at 4,100.00.
  assertEquals(hover[4 + 1], 4100);
  assertEquals(hover[7], step);
  assert(Math.abs(hover[8 + 4]! - 5_000) < 120, `the wall's shares: ${hover[8 + 4]}`);
  // The book now: its cells at their prices, the wall's bar the longest.
  const p = x.chart_profile_ops(chart);
  const book = Array.from({ length: p }, (_, i) => Array.from(new Float64Array(mem(), x.heat_out() + i * 56, 7)));
  const wall = book.reduce((a, b) => (b[2]! > a[2]! ? b : a));
  // Its top at 4,100.50 and its foot at 4,100.00 (a pixel short, to part it from the next).
  assert(Math.abs(wall[1]! - y(4100.5)) < 1e-6, `the wall's bar from 4,100.50: ${wall}`);
  assert(Math.abs(wall[1]! + wall[3]! + 1 - y(4100)) < 1e-6, `down to 4,100.00: ${wall}`);
});

Deno.test('a book’s source: NSE’s futures have Dhan’s book, BSE’s none, an index nothing', async () => {
  const { bookSource, isIndexFuture } = await import('./markets.ts');
  const cases: [string, ReturnType<typeof bookSource>][] = [
    ['index:RELIANCE_NS', 'nse'],
    ['index:NIFTY_FUT_NSEI', 'nse'],
    ['index:BANKNIFTY_FUT_NSEI', 'nse'],
    ['index:SENSEX_FUT_BSEI', 'bse'],
    ['index:BANKEX_FUT_BSEI', 'bse'],
    ['index:RELIANCE_BO', 'bse'],
    ['index:NIFTY_50_NSEI', 'index'],
    ['index:NIFTY_BANK_NSEI', 'index'],
    ['index:SENSEX', 'index'],
    ['index:BANKEX', 'index'],
    ['index:SEC_CAPITAL_GOODS_SX', 'index'],
    ['index:BTC_D', 'index'],
    ['binance-perp:BTCUSDT', null],
  ];
  for (const [m, want] of cases) assertEquals(bookSource(m), want, m);
  for (const m of ['index:NIFTY_FUT_NSEI', 'index:BANKNIFTY_FUT_NSEI', 'index:SENSEX_FUT_BSEI', 'index:BANKEX_FUT_BSEI']) assert(isIndexFuture(m), m);
  for (const m of ['index:NIFTY_50_NSEI', 'index:SENSEX', 'index:RELIANCE_NS', 'index:FUT_NS']) assert(!isIndexFuture(m), m);
});
