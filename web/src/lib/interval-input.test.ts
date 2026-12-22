/// <reference lib="deno.ns" />
import { assertEquals } from 'jsr:@std/assert@1';
import { readInterval } from './interval-input.ts';

Deno.test('interval: typed as on TradingView', () => {
  const read = (t: string) => readInterval(t)?.timeframe ?? null;
  for (const [typed, tf] of [['15', '15m'], ['60', '1h'], ['240', '4h'], ['1440', '1d'], ['1D', '1d'], ['d', '1d'], ['1W', '1w'], ['3M', '3M'], ['3m', '3m'], ['4H', '4h'], ['30s', '30s']] as const) assertEquals(read(typed), tf, typed);
  for (const bad of ['', '0', 'x', '1.5', '5q', 'D1']) assertEquals(read(bad), null, bad);
});
