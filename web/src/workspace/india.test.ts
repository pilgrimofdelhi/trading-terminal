import { assert, assertEquals } from 'jsr:@std/assert@1';
import { INDIA_MARKET, INDIA_WATCHLIST, indiaWorkspace, validate, type WatchlistPanelState } from './model.ts';
import { parseMarket } from '../lib/markets.ts';

Deno.test('the India layout opens an NSE stock daily, its watchlist kept as it is by validation', () => {
  const doc = indiaWorkspace();
  const panels = Object.values(doc.panels);
  assertEquals(panels.map((p) => p.type).sort(), ['alerts', 'breadth', 'chart', 'filings', 'financials', 'holdings', 'pulse', 'screener', 'sectors', 'watchlist']);
  const chart = panels.find((p) => p.type === 'chart')!;
  assertEquals([chart.market, chart.timeframe], [INDIA_MARKET, '1d']);
  for (const m of INDIA_WATCHLIST) if (!m.startsWith('#')) assert(parseMarket(m), `${m} is a market`);
  const again = validate(JSON.parse(JSON.stringify(doc)))!;
  const list = Object.values(again.panels).find((p) => p.type === 'watchlist') as WatchlistPanelState;
  assertEquals(list.markets, INDIA_WATCHLIST, 'nothing dropped on the way back in');
  assertEquals(again.links.green.market, INDIA_MARKET);
});

import { addIndiaIndices, INDIA_INDEX_ADDITIONS, INDIA_INDICES_MIGRATION } from './model.ts';
import { isBseIndex, sessionAnchor, symbolOf, venueLabel, NSE_SESSION_ANCHOR } from '../lib/markets.ts';
import { isNseLive } from '../venues/stonky/live.ts';
import { isNseStock, noIndianBook } from '../lib/nse-depth.ts';

const FUTS = ['index:NIFTY_FUT_NSEI', 'index:BANKNIFTY_FUT_NSEI', 'index:SENSEX', 'index:BANKEX', 'index:SENSEX_FUT_BSEI', 'index:BANKEX_FUT_BSEI'];

Deno.test("the India layout's indices list has the index futures, SENSEX and BANKEX", () => {
  assertEquals(INDIA_INDEX_ADDITIONS, FUTS);
  const section = INDIA_WATCHLIST.slice(1, INDIA_WATCHLIST.indexOf('#India large caps'));
  for (const m of FUTS) assert(section.includes(m), m);
  assertEquals(new Set(INDIA_WATCHLIST).size, INDIA_WATCHLIST.length, 'none twice');
  assertEquals(addIndiaIndices(INDIA_WATCHLIST), null, 'nothing to add to a new one');
});

Deno.test('the broker index markets join the end of an #Indices section once', () => {
  const old = ['#Indices', 'index:SENSEX', 'index:NIFTY_50_NSEI', '#Stocks', 'index:RELIANCE_NS'];
  assertEquals(addIndiaIndices(old), ['#Indices', 'index:SENSEX', 'index:NIFTY_50_NSEI', ...FUTS.filter((m) => m !== 'index:SENSEX'), '#Stocks', 'index:RELIANCE_NS']);
  assertEquals(addIndiaIndices(addIndiaIndices(old)!), null, 'idempotent');
  // The section last in the list; any case of its name.
  assertEquals(addIndiaIndices(['#indices ', 'index:NIFTY_50_NSEI'])!.slice(-6), FUTS);
});

Deno.test('a list of Indian indices without a section is one; other lists are left alone', () => {
  const bare = ['index:NIFTY_50_NSEI', 'index:NIFTY_BANK_NSEI', 'index:INDIA_VIX_NSEI', 'binance-perp:BTCUSDT'];
  assertEquals(addIndiaIndices(bare), [...bare, ...FUTS]);
  assertEquals(addIndiaIndices(['index:NIFTY_50_NSEI', 'index:NIFTY_BANK_NSEI', 'binance-perp:BTCUSDT', 'binance-perp:ETHUSDT']), null, 'not mostly indices');
  assertEquals(addIndiaIndices(['index:NIFTY_50_NSEI', 'index:NIFTY_BANK_NSEI']), null, 'two is no list of them');
  assertEquals(addIndiaIndices(['#Crypto', 'binance-perp:BTCUSDT']), null);
  assertEquals(addIndiaIndices([]), null);
});

Deno.test('a saved layout is migrated once: what is removed afterwards stays removed', () => {
  const doc = JSON.parse(JSON.stringify(indiaWorkspace()));
  delete doc.migrations;
  const list = Object.values(doc.panels as Record<string, WatchlistPanelState>).find((p) => p.type === 'watchlist')!;
  list.markets = ['#Indices', 'index:SENSEX', 'index:NIFTY_50_NSEI', '#Crypto', 'binance-perp:BTCUSDT'];
  for (const d of doc.desktops) if (d.panels) d.panels[list.id] = list;
  const once = validate(doc)!;
  const after = (Object.values(once.panels).find((p) => p.type === 'watchlist') as WatchlistPanelState).markets;
  assertEquals(after.slice(0, 8), ['#Indices', 'index:SENSEX', 'index:NIFTY_50_NSEI', ...FUTS.filter((m) => m !== 'index:SENSEX')]);
  assertEquals(after.filter((m) => m === 'index:BANKEX').length, 1, 'each once, the desktop sharing the panel too');
  assertEquals(once.migrations, [INDIA_INDICES_MIGRATION]);
  // The reader takes one out: the next load leaves it out.
  const edited = JSON.parse(JSON.stringify(once));
  const l2 = Object.values(edited.panels as Record<string, WatchlistPanelState>).find((p) => p.type === 'watchlist')!;
  l2.markets = l2.markets.filter((m) => m !== 'index:BANKEX');
  const again = validate(edited)!;
  assert(!(Object.values(again.panels).find((p) => p.type === 'watchlist') as WatchlistPanelState).markets.includes('index:BANKEX'));
  assertEquals(again.migrations, [INDIA_INDICES_MIGRATION]);
});

Deno.test('the index futures and BSE indices read as Indian markets', () => {
  assertEquals(symbolOf('index:NIFTY_FUT_NSEI'), 'NIFTY FUT');
  assertEquals(symbolOf('index:SENSEX_FUT_BSEI'), 'SENSEX FUT');
  assertEquals([venueLabel('index:NIFTY_FUT_NSEI'), venueLabel('index:BANKEX'), venueLabel('index:SENSEX_FUT_BSEI'), venueLabel('index:SENSEX')], ['NSE', 'BSE', 'BSE', 'BSE']);
  for (const m of FUTS) {
    assert(parseMarket(m), m);
    assertEquals(sessionAnchor(m), NSE_SESSION_ANCHOR, m);
    assert(isNseLive(m.slice(6)), `${m} streams live`);
  }
  assert(isBseIndex('index:BANKEX') && !isBseIndex('index:NIFTY_FUT_NSEI'));
  // The heatmap: NSE's futures have Dhan's book; BSE's none.
  assert(isNseStock('index:NIFTY_FUT_NSEI') && isNseStock('index:BANKNIFTY_FUT_NSEI') && isNseStock('index:RELIANCE_NS'));
  assert(!isNseStock('index:NIFTY_50_NSEI') && !isNseStock('index:SENSEX_FUT_BSEI'));
  assert(noIndianBook('index:SENSEX_FUT_BSEI') && noIndianBook('index:BANKEX') && !noIndianBook('index:NIFTY_FUT_NSEI'));
});

import { rank } from '../lib/symbol-rank.ts';
import type { Product } from '../lib/api.ts';

Deno.test('the search finds the index futures as traders type them', () => {
  // As bins/server index_futures.rs lists them: the search base is the underlying and FUT run together.
  const p = (symbol: string, base: string, name: string): Product => ({ market: `index:${symbol}`, venue: 'index', symbol, base, quote: 'INR', kind: 'index', name, class: 'index', priceDecimals: 2, quoteVolume24h: null, lastPrice: null, changePct: null });
  const products = [
    p('NIFTY_50_NSEI', 'NIFTY 50', 'NIFTY 50 · NSE index, daily'),
    p('NIFTY_BANK_NSEI', 'NIFTY BANK', 'NIFTY BANK · NSE index, daily'),
    p('SENSEX', 'SENSEX', 'BSE Sensex, India, daily'),
    p('NIFTY_FUT_NSEI', 'NIFTYFUT', 'NIFTY Futures (current month) · NIFTY-Dec2026-FUT, expires 2026-12-29'),
    p('BANKNIFTY_FUT_NSEI', 'BANKNIFTYFUT', 'BANK NIFTY Futures (current month)'),
    p('SENSEX_FUT_BSEI', 'SENSEXFUT', 'SENSEX Futures (current month)'),
    p('BANKEX_FUT_BSEI', 'BANKEXFUT', 'BANKEX Futures (current month)'),
    p('BANKEX', 'BANKEX', 'BSE BANKEX, India'),
  ];
  const first = (q: string) => rank(products, q, 'all', null)[0]?.symbol;
  assertEquals(first('NIFTY FUT'), 'NIFTY_FUT_NSEI');
  assertEquals(first('NIFTYFUT'), 'NIFTY_FUT_NSEI');
  assertEquals(first('nifty fut'), 'NIFTY_FUT_NSEI');
  assertEquals(first('BANKNIFTY FUT'), 'BANKNIFTY_FUT_NSEI');
  assertEquals(first('SENSEX FUT'), 'SENSEX_FUT_BSEI');
  assertEquals(first('BANKEX FUT'), 'BANKEX_FUT_BSEI');
  assertEquals(first('BANKEX'), 'BANKEX');
  assertEquals(first('NIFTY'), 'NIFTY_50_NSEI', 'the index still leads its own name');
  assertEquals(first('BANKNIFTY'), 'NIFTY_BANK_NSEI');
  assertEquals(first('SENSEX'), 'SENSEX');
});
