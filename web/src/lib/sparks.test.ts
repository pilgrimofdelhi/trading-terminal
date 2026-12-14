import { assertEquals } from 'jsr:@std/assert';
import { sparkOf, sparkPath } from './sparks.ts';

Deno.test('a spark is drawn low to high across its box', () => {
  assertEquals(sparkPath([1, 3, 2], 10, 10), 'M0.0,9.0 L5.0,1.0 L10.0,5.0');
  assertEquals(sparkPath([1], 10, 10), '');
});

Deno.test('only Indian markets are asked for', async () => {
  assertEquals(await sparkOf('binance-perp:BTCUSDT'), []);
  assertEquals(await sparkOf('index:RELIANCE_NS/index:NIFTY_50_NSEI'), []);
});
