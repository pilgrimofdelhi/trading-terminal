/// <reference lib="deno.ns" />
/** An NSE stock's delivery for Frost Script's `delivery` and `delivered`: folded to the chart's bars, read only when a script asks. */
import { assertEquals } from 'jsr:@std/assert@1';
import { DELIVERY, deliveryOf, foldDelivery, type DeliveryRow } from './delivery.ts';
import { setIndexAuth } from './index-auth.ts';

const DAY = 86_400_000;
const H = 3_600_000;
/** 1 Dec 2026, a Tuesday, at UTC midnight: as the server dates a day. */
const D0 = Date.UTC(2026, 11, 1);

/** Six columns at `time`, as a script is given them. */
function fold(rows: DeliveryRow[], time: number[], barMs: number): number[][] {
  const t = Float64Array.from(time);
  const out = new Float64Array(6 * t.length).fill(Number.NaN);
  foldDelivery(rows, t, barMs, out, 0);
  return [0, 1, 2, 3, 4, 5].map((f) => [...out.slice(f * t.length, (f + 1) * t.length)]);
}

Deno.test('daily bars take their day, whether they open at UTC or Indian midnight; a day not given is na', () => {
  const rows: DeliveryRow[] = [[D0, 40, 1000], [D0 + DAY, 60, 3000], [D0 + 3 * DAY, 50, 2000]];
  const [o, , , c, v, b] = fold(rows, [D0, D0 + DAY, D0 + 2 * DAY, D0 + 3 * DAY], DAY);
  assertEquals([c[0], c[1], c[3]], [40, 60, 50]);
  assertEquals([o[1], v[1]], [60, 3000]);
  assertEquals([Number.isNaN(c[2]!), Number.isNaN(v[2]!), Number.isNaN(b[0]!)], [true, true, true]);
  const ist = 5.5 * H;
  assertEquals(fold(rows, [D0 - ist, D0 + DAY - ist], DAY)[3], [40, 60]);
  // Or at 09:15 there, after the server's UTC midnight: still that day's, not the day before's.
  assertEquals(fold(rows, [D0 + 3.75 * H, D0 + DAY + 3.75 * H], DAY)[3], [40, 60]);
});

Deno.test('a week takes the average percent and the sum of the shares of its days', () => {
  const rows: DeliveryRow[] = [[D0, 40, 1000], [D0 + DAY, 60, 3000], [D0 + 7 * DAY, 30, 500]];
  const [, , , c, v] = fold(rows, [D0 - DAY, D0 + 6 * DAY], 7 * DAY);
  assertEquals([c, v], [[50, 30], [4000, 500]]);
});

Deno.test('the forming month takes its 31st day too', () => {
  const jan = Date.UTC(2027, 0, 1);
  const rows: DeliveryRow[] = [[D0, 40, 1000], [jan + 29 * DAY, 50, 100], [jan + 30 * DAY, 70, 300]];
  const [, , , c, v] = fold(rows, [D0, jan], 30 * DAY);
  assertEquals([c, v], [[40, 60], [1000, 400]]);
});

Deno.test('bars shorter than a day each take their day’s figures, by India’s date; an older server’s rows have no shares', () => {
  const rows: DeliveryRow[] = [[D0, 40], [D0 + DAY, 60]];
  // 09:15 and 15:15 IST each day, and the next day's 09:15 before its file is out.
  const open = D0 + 3.75 * H;
  const [, , , c, v] = fold(rows, [open, open + 6 * H, open + DAY, open + DAY + 6 * H, open + 2 * DAY], 15 * 60_000);
  assertEquals(c.slice(0, 4), [40, 40, 60, 60]);
  assertEquals([Number.isNaN(c[4]!), v.every(Number.isNaN)], [true, true]);
});

/** A fetch that answers `rows` and notes each address and headers asked. */
function server(rows: unknown) {
  const asked: { url: string; headers: unknown }[] = [];
  const get = ((url: string, init?: RequestInit) => {
    asked.push({ url, headers: init?.headers });
    return Promise.resolve(new Response(JSON.stringify(rows)));
  }) as typeof fetch;
  return { asked, get };
}

Deno.test('only an NSE stock’s is asked for, with the signed-in headers', async () => {
  setIndexAuth({ 'x-tradoor-session': 's' });
  const { asked, get } = server([[D0, 40, 1000], 'junk', [D0 + DAY, 60, 3000]]);
  let due = 0;
  assertEquals(deliveryOf('index:RELIANCE_BO', DAY, () => due++, get), null);
  assertEquals(deliveryOf('binance-perp:BTCUSDT', DAY, () => due++, get), null);
  assertEquals(asked.length, 0, 'nothing asked for another market');
  const d = deliveryOf('index:M_M_NS', DAY, () => due++, get)!;
  await new Promise((r) => setTimeout(r, 0));
  d.stop();
  assertEquals(asked, [{ url: '/api/delivery?market=index%3AM_M_NS', headers: { 'x-tradoor-session': 's' } }]);
  assertEquals([d.rows.length, due], [2, 1]);
  setIndexAuth({});
});

Deno.test('asked for with the browser’s own fetch, which refuses to be called as a method of anything else', async () => {
  const real = globalThis.fetch;
  const asked: string[] = [];
  // As a browser's: called on anything but the global scope it throws "Illegal invocation".
  globalThis.fetch = function (this: unknown, input: RequestInfo | URL) {
    if (this !== undefined && this !== globalThis) throw new TypeError("Failed to execute 'fetch' on 'WorkerGlobalScope': Illegal invocation");
    asked.push(String(input));
    return Promise.resolve(new Response(JSON.stringify([[D0, 40, 1000]])));
  } as typeof fetch;
  try {
    let due = 0;
    const d = deliveryOf('index:RELIANCE_NS', DAY, () => due++)!;
    await new Promise((r) => setTimeout(r, 0));
    d.stop();
    assertEquals(asked, ['/api/delivery?market=index%3ARELIANCE_NS']);
    assertEquals([d.rows, due], [[[D0, 40, 1000]], 1]);
  } finally {
    globalThis.fetch = real;
  }
});

Deno.test('the volatility forecast’s bands are read the same way from their own path (expmove)', async () => {
  const { asked, get } = server([[D0, 1.8, 1000], [D0 + DAY, 2.1, 1010]]);
  let due = 0;
  const d = deliveryOf('index:RELIANCE_NS', DAY / 24, () => due++, get, '/api/vol/days')!;
  await new Promise((r) => setTimeout(r, 0));
  d.stop();
  assertEquals(asked.map((a) => a.url), ['/api/vol/days?market=index%3ARELIANCE_NS']);
  // An hour's bar of the second day: its σ as the price, the close it is around as the volume.
  const time = new Float64Array([D0 + DAY + 4 * 3_600_000]);
  const out = new Float64Array(6).fill(Number.NaN);
  d.columns(time, out, 0);
  assertEquals([out[3], out[4]], [2.1, 1010]);
});
