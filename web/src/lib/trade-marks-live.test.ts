/// <reference lib="deno.ns" />
/// <reference lib="dom" />
import { assertEquals } from 'jsr:@std/assert@1';

// Signed in with paper fills and no tradebook. Invented, all.
const asked: string[] = [];
let fills: unknown[] = [];
// deno-lint-ignore no-explicit-any
const g = globalThis as any;
g.document ??= { hidden: false, addEventListener() {}, removeEventListener() {} };
g.fetch = async (url: string) => {
  asked.push(url.split('?')[0]!);
  if (url.startsWith('/api/isins')) return Response.json({ nse: { INE000A01011: 'AAA_NS' }, bse: { INE000A01011: 'AAA1_BO' } });
  if (url.startsWith('/api/journal/fills')) return Response.json({ fills });
  return Response.json({ trades: [], trouble: null });
};

Deno.test({ name: 'paper fills alone ask for the list of stocks, and none ask for nothing', sanitizeOps: false, sanitizeResources: false, fn: async () => {
  const { watchTrades } = await import('./trade-marks-live.ts');
  const settle = () => new Promise((r) => setTimeout(r, 50));
  watchTrades('index:BBB_NS')();
  const stop = watchTrades('index:CCC_NS');
  await settle();
  assertEquals(asked.filter((u) => u === '/api/isins').length, 0);
  stop();
  fills = [{ time: 1_700_000_000_000, side: 'buy', qty: 5, price: 10, order: 'a', source: 'paper', market: 'index:AAA_NS' }];
  const end = watchTrades('index:AAA_NS');
  await settle();
  assertEquals(asked.filter((u) => u === '/api/isins').length, 1);
  end();
} });
