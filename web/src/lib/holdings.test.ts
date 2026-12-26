import { assert, assertAlmostEquals, assertEquals, assertThrows } from 'jsr:@std/assert@1';
import { loadHoldings, marketOfHolding, mergeHoldings, parseHoldings, saveHoldings, positions, summarise, type Health } from './holdings.ts';

const ZERODHA = `"Instrument","Qty.","Avg. cost","LTP","Invested","Cur. val","P&L","Net chg.","Day chg.",""
"CELLECOR-SM",3000,58.05,31.1,174150,93300,-80850,-46.43,4.89,""
"M&M",10,2000,2100,20000,21000,1000,5,1,""
"NIFTYBEES",1505,266.33,295.96,400825.82,445419.8,44593.98,11.13,0.65,""
"MODISONLTD",650,292.78,0,190305,0,0,0,0,""
`;

const health = (market: string, close: number, more: Partial<Health> = {}): Health => ({
  market,
  close,
  change: 0,
  ret1m: 1,
  ret3m: 3,
  ret6m: 6,
  ret1y: 12,
  sma50: close * 0.95,
  sma200: close * 0.9,
  rising200: true,
  high52: close * 1.1,
  low52: close * 0.5,
  atr: close * 0.02,
  rs: 50,
  template: false,
  vol_ratio: 1,
  ...more,
});

Deno.test("Zerodha's holdings file reads, and each holding is named as the server names its stock", () => {
  const list = parseHoldings(ZERODHA);
  assertEquals(list.length, 4);
  assertEquals(list[0], { instrument: 'CELLECOR-SM', qty: 3000, avg: 58.05 });
  assertEquals(list.map((h) => marketOfHolding(h.instrument)), ['index:CELLECOR_NS', 'index:M_M_NS', 'index:NIFTYBEES_NS', 'index:MODISONLTD_NS']);
  assertThrows(() => parseHoldings('a,b\n1,2'));
});

Deno.test('positions weigh, flag and risk what is held', () => {
  const list = parseHoldings(ZERODHA);
  const map = new Map([
    ['index:CELLECOR_NS', health('index:CELLECOR_NS', 31.1, { sma200: 50, change: 4.89 })],
    ['index:M_M_NS', health('index:M_M_NS', 2100, { template: true })],
    ['index:NIFTYBEES_NS', health('index:NIFTYBEES_NS', 295.96)],
  ]);
  const rows = positions(list, map, 'cost8');
  const [cell, mm, bees, modison] = rows as [(typeof rows)[0], (typeof rows)[0], (typeof rows)[0], (typeof rows)[0]];
  assertEquals([cell.trend, mm.trend, bees.trend, modison.trend], ['weak', 'strong', 'up', 'unknown']);
  assert(cell.flags.some((f) => f.includes('200-day')), 'a loss under the 200-day wants a look');
  assert(modison.flags.some((f) => f.includes('No price')));
  assert(bees.flags.some((f) => f.includes('of your portfolio')), 'NIFTYBEES is most of it');
  assertEquals(cell.risk, 0, 'already under its stop: nothing more to lose to it');
  assertEquals(Math.round(mm.risk), Math.round((2100 - 2000 * 0.92) * 10));
  const s = summarise(rows);
  assertEquals(Math.round(s.value), Math.round(3000 * 31.1 + 10 * 2100 + 1505 * 295.96), 'the unpriced one left out');
  assert(s.day > 0 && Math.abs(s.returns['1Y']! - 12) < 1e-9);
  // Each sold at its stop (CELLECOR is already under its stop: at today's price).
  const paid = (h: { qty: number; avg: number }) => h.qty * h.avg;
  const expected = 3000 * 31.1 - paid(cell.holding) + 10 * 2000 * 0.92 - paid(mm.holding) + 1505 * bees.holding.avg * 0.92 - paid(bees.holding);
  assertEquals(Math.round(s.atStops), Math.round(expected));
});

Deno.test('the new stops: 6% under cost, 6% under the price, the 20-day average', () => {
  const list = parseHoldings(ZERODHA);
  const map = new Map([['index:M_M_NS', health('index:M_M_NS', 2100, { sma20: 2050 })]]);
  const at = (rule: Parameters<typeof positions>[2]) => positions(list, map, rule)[1]!.stop;
  assertEquals(at('cost6'), 2000 * 0.94);
  assertEquals(at('ltp6'), 2100 * 0.94);
  assertEquals(at('sma20'), 2050);
});

Deno.test('Both: a stock held at both brokers is one row, its quantity added and its cost averaged by quantity', () => {
  const dhan = [{ instrument: 'M_M', qty: 10, avg: 2000, isin: 'INE101A01026' }, { instrument: 'TCS', qty: 5, avg: 3000 }];
  const zerodha = [{ instrument: 'M&M', qty: 30, avg: 1800 }, { instrument: 'CELLECOR-SM', qty: 100, avg: 50 }];
  const all = mergeHoldings(dhan, zerodha);
  assertEquals(all.map((h) => h.instrument), ['M_M', 'TCS', 'CELLECOR-SM'], 'Dhan’s name where Dhan holds it');
  const mm = all[0]!;
  assertEquals(mm.qty, 40);
  assertEquals(mm.avg, (10 * 2000 + 30 * 1800) / 40, 'weighted by quantity, not a plain mean');
  assertEquals(mm.isin, 'INE101A01026');
  assertEquals(mm.legs.map((l) => [l.broker, l.holding.qty, l.holding.avg]), [['dhan', 10, 2000], ['zerodha', 30, 1800]], 'each broker’s part kept');
  assertEquals(all[1]!.legs.map((l) => l.broker), ['dhan'], 'only at Dhan');
  assertEquals(all[2]!.legs.map((l) => l.broker), ['zerodha'], 'only at Zerodha');
  assertEquals([mergeHoldings([], zerodha).length, mergeHoldings(dhan, []).length, mergeHoldings([], []).length], [2, 2, 0], 'one source missing: the other alone');
});

Deno.test('Both: ISINs match across names; two different ISINs stay two rows', () => {
  const csv = parseHoldings('Symbol,ISIN,Quantity Available,Average Price\nZOMATO,INE758T01015,100,150\nPARTLY,INE000A01020,5,100\n');
  assertEquals(csv[0], { instrument: 'ZOMATO', qty: 100, avg: 150, isin: 'INE758T01015' }, 'the ISIN column read where the file has one');
  // Renamed: the broker says ETERNAL, the older file ZOMATO; the ISIN is the same.
  const dhan = [{ instrument: 'ETERNAL', qty: 50, avg: 240, isin: 'INE758T01015' }, { instrument: 'PARTLY', qty: 5, avg: 90, isin: 'IN9000A01011' }];
  const all = mergeHoldings(dhan, csv);
  assertEquals(all.length, 3);
  assertEquals([all[0]!.instrument, all[0]!.qty, all[0]!.avg], ['ETERNAL', 150, (50 * 240 + 100 * 150) / 150]);
  assertEquals(all.filter((h) => h.instrument === 'PARTLY').length, 2, 'same name, different ISINs: different stocks');
  // A series suffix does not hide the same stock when either side has no ISIN.
  assertEquals(mergeHoldings([{ instrument: 'CELLECOR', qty: 1, avg: 60, isin: 'INE0XYZ01010' }], [{ instrument: 'CELLECOR-SM', qty: 3, avg: 56 }]).map((h) => [h.qty, h.avg]), [[4, 57]]);
});

Deno.test('Both: the totals and stops of the combined list are the two brokers’ added', () => {
  const dhan = [{ instrument: 'M_M', qty: 10, avg: 2000 }, { instrument: 'NIFTYBEES', qty: 100, avg: 250 }];
  const zerodha = parseHoldings(ZERODHA);
  const map = new Map([
    ['index:CELLECOR_NS', health('index:CELLECOR_NS', 31.1, { change: 4.89 })],
    ['index:M_M_NS', health('index:M_M_NS', 2100, { change: 1 })],
    ['index:NIFTYBEES_NS', health('index:NIFTYBEES_NS', 295.96, { change: -0.5 })],
  ]);
  const one = summarise(positions(mergeHoldings(dhan, zerodha), map, 'cost8'));
  const [d, z] = [summarise(positions(dhan, map, 'cost8')), summarise(positions(zerodha, map, 'cost8'))];
  for (const k of ['invested', 'value', 'pnl', 'day', 'risk', 'atStops'] as const) assertAlmostEquals(one[k], d[k] + z[k], 1e-6, k);
  const rows = positions(mergeHoldings(dhan, zerodha), map, 'cost8');
  const mm = rows.find((r) => r.market === 'index:M_M_NS')!;
  assertEquals([mm.holding.qty, mm.invested, mm.value], [20, 40000, 42000], 'invested and worth from the combined position');
  assertAlmostEquals(rows.reduce((a, r) => a + r.weight, 0), 100, 1e-9);
});

Deno.test('the ISIN of a holding is kept in this browser with it', () => {
  const kept = new Map<string, string>();
  const g = globalThis as { localStorage?: unknown };
  const before = g.localStorage;
  g.localStorage = { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => void kept.set(k, v), removeItem: (k: string) => void kept.delete(k) };
  try {
    saveHoldings([{ instrument: 'ZOMATO', qty: 1, avg: 2, isin: 'INE758T01015' }, { instrument: 'TCS', qty: 1, avg: 2 }]);
    assertEquals(loadHoldings(), [{ instrument: 'ZOMATO', qty: 1, avg: 2, isin: 'INE758T01015' }, { instrument: 'TCS', qty: 1, avg: 2 }]);
  } finally {
    g.localStorage = before;
  }
});
