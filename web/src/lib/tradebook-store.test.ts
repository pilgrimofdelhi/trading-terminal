/// <reference lib="deno.ns" />
/// <reference lib="dom" />
/** The tradebook the page reads, against a server played here: invented trades only. */
import { assert, assertEquals, assertStringIncludes } from 'jsr:@std/assert@1';
import * as store from './tradebook-store.ts';
import { mergeTrades, type Trade, tradeOf, type TradeRow, rowOf } from './tradebook.ts';

const HEAD = 'symbol,isin,trade_date,exchange,segment,series,trade_type,auction,quantity,price,trade_id,order_id,order_execution_time\n';
const line = (id: number, date = '2026-05-04') => `AAA,INE000A01011,${date},NSE,EQ,EQ,buy,false,10,100,${id},O${id},${date}T10:00:00\n`;
const file = (name: string, text: string) => new File([text], name, { type: 'text/csv' });

/** A server that answers as told: `status` for every question, or `fail` on the next POST. */
const server = { trades: [] as Trade[], status: 200, dropPosts: false, posts: 0 };
// deno-lint-ignore no-explicit-any
(globalThis as any).fetch = async (url: string, init?: RequestInit) => {
  if (url.startsWith('/api/isins')) return Response.json({ nse: { INE000A01011: 'AAA_NS' }, bse: {} });
  if (server.status !== 200) return Response.json({ error: 'no' }, { status: server.status });
  if (init?.method === 'DELETE') server.trades = [];
  if (init?.method === 'POST') {
    server.posts += 1;
    if (server.dropPosts) throw new TypeError('gone');
    const rows = (JSON.parse(init.body as string).trades as TradeRow[]).map(tradeOf);
    const before = server.trades.length;
    server.trades = mergeTrades(server.trades, rows);
    const added = server.trades.length - before;
    return Response.json({ read: rows.length, added, already: rows.length - added, changed: 0, rejected: 0, total: server.trades.length });
  }
  return Response.json({ trades: server.trades.map(rowOf), trouble: null });
};

/** The store, read as a page that loads does. */
const page = async () => {
  await store.loadTradebook(true);
  return store;
};
const KEY = 'tradoor:tradebook';
const old = [['AAA', 'INE000A01011', '2025-05-04', '2025-05-04T10:00:00', 'NSE', true, 10, 100, '1']];

Deno.test({ name: 'the tradebook store', sanitizeResources: false, sanitizeOps: false, fn: async (t) => {
  await t.step('trades a browser kept go up once, and leave it only when the server has them', async () => {
    localStorage.setItem(KEY, JSON.stringify(old));
    server.dropPosts = true;
    const cut = await page();
    assertEquals([cut.tradebook().length, server.trades.length], [1, 0], 'cut short: shown, still here');
    assert(localStorage.getItem(KEY), 'and not removed');
    assertStringIncludes(cut.tradebookKept().trouble!, 'still here');
    server.dropPosts = false;
    const next = await page();
    assertEquals([next.tradebookKept().where, next.tradebook().length, server.trades.length, localStorage.getItem(KEY)], ['server', 1, 1, null]);
    const posts = server.posts;
    await page();
    assertEquals(server.posts, posts, 'nothing more to send');
  });

  await t.step('many files, each its own line, a bad one stopping none', async () => {
    const s = await page();
    const got = await s.importTradebooks([
      file('a.csv', HEAD + line(1) + line(2)),
      file('holdings.csv', '"Instrument","Qty.","Avg. cost","LTP"\n"AAA",5,10,11\n'),
      file('b.csv', HEAD + line(2) + line(3) + 'NIFTYFUT,,2026-05-04,NSE,FO,,buy,false,50,100,9,9,2026-05-04T10:00:00\nZZZ,,2026-05-04,NSE,EQ,EQ,buy,false,1,1,12,12,2026-05-04T10:00:00\n'),
    ]);
    assertEquals(got.map((r) => [r.name, r.ok]), [['a.csv', true], ['holdings.csv', false], ['b.csv', true]]);
    assertEquals(got[0]!.text, '2 trades read: 2 new.');
    assertStringIncludes(got[1]!.text, 'This is the holdings file');
    assertEquals(got[2]!.text, '3 trades read: 2 new, 1 already here. 1 trade on 1 stock with no chart here. 1 futures, options or other non-share row skipped.');
    assertEquals(s.tradebook().length, 5);
    assertEquals(s.yearsOf(s.tradebook()), [{ fy: 'FY2026-27', trades: 4 }, { fy: 'FY2025-26', trades: 1 }]);
    server.dropPosts = true;
    assertEquals((await s.importTradebooks([file('c.csv', HEAD + line(7))])).map((r) => [r.ok, r.text]), [[false, 'Not imported: the server did not answer. Nothing was added; try again.']]);
    server.dropPosts = false;
    assertEquals(await s.forgetTradebook(), null);
    assertEquals([s.tradebook().length, server.trades.length], [0, 0]);
  });

  await t.step('signed out or not the owner: kept in the browser, and there after a reload', async () => {
    for (const status of [401, 403, 404]) {
      localStorage.removeItem(KEY);
      server.status = status;
      const s = await page();
      assertEquals(s.tradebookKept().where, 'browser');
      assertEquals((await s.importTradebooks([file('a.csv', HEAD + line(1) + line(2)), file('a again.csv', HEAD + line(1) + line(2))])).map((r) => r.text), ['2 trades read: 2 new.', '2 trades read: none new, 2 already here.']);
      const again = await page();
        assertEquals([again.tradebook().length, server.trades.length], [2, 0]);
    }
  });

  await t.step('a server that is away: what this browser has, and said; asked again next time', async () => {
    server.status = 502;
    const s = await page();
    assertEquals([s.tradebookKept().where, s.tradebook().length], ['unknown', 2]);
    assert(s.tradebookKept().trouble);
    server.status = 200;
    await s.loadTradebook();
    assertEquals([s.tradebookKept().where, s.tradebook().length, localStorage.getItem(KEY)], ['server', 2, null]);
  });

  await t.step('a year with no trades is named between two that have them', async () => {
    const { yearsOf } = await page();
    const d = (date: string) => ({ date }) as Trade;
    assertEquals(yearsOf([d('2026-05-04'), d('2024-03-31')]).map((y) => [y.fy, y.trades]), [['FY2026-27', 1], ['FY2025-26', 0], ['FY2024-25', 0], ['FY2023-24', 1]]);
  });
} });
