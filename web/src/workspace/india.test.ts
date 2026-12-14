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
