/// <reference lib="deno.ns" />
/** The markets a script reads: an index by its name, and a stock's own sector's index. */
import { assertEquals } from 'jsr:@std/assert@1';
import { sectorIndexOf } from './sector-index.ts';

Deno.test('a stock\'s sector index is the one of the sector listing it, asked of the server once an exchange', async () => {
  let asked = 0;
  const get = ((url: string) => {
    asked += 1;
    assertEquals(url, '/api/sectors?exchange=nse');
    const groups = [
      { kind: 'theme', name: 'Defence', markets: ['index:MACPOWER_NS'] },
      { kind: 'sector', name: 'Capital Goods', markets: ['index:MACPOWER_NS', 'index:BEL_NS'] },
      { kind: 'sector', name: 'Oil, Gas & Consumable Fuels', markets: ['index:RELIANCE_NS'] },
    ];
    return Promise.resolve(new Response(JSON.stringify({ groups })));
  }) as typeof fetch;
  assertEquals(await sectorIndexOf('index:MACPOWER_NS', get), 'index:SEC_CAPITAL_GOODS_SX', 'its sector, not its theme');
  assertEquals(await sectorIndexOf('index:RELIANCE_NS/index:NIFTY_50_NSEI', get), 'index:SEC_OIL_GAS_CONSUMABLE_FUELS_SX', 'a ratio\'s stock');
  assertEquals(await sectorIndexOf('index:UNLISTED_NS', get), null, 'in no sector');
  assertEquals(await sectorIndexOf('index:NIFTY_50_NSEI', get), null, 'an index is no stock');
  assertEquals(await sectorIndexOf('binance-perp:BTCUSDT', get), null);
  assertEquals(asked, 1, 'read once');
});
