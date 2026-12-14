/// <reference lib="deno.ns" />
import { assertEquals } from 'jsr:@std/assert@1';
import { leverageText, marginPct, mtfChip, mtfOf, parseMtf, tickerSymbol } from './mtf.ts';

const body = {
  asOf: '2026-12-14',
  source: 'dhan',
  count: 3,
  stocks: { 'M&M': { leverage: 4.35, symbol: 'M_M_NS' }, 'BAJAJ-AUTO': { leverage: 4.55 }, RELIANCE: {}, BAD: 'x' },
};

Deno.test('the server’s list is read by market', () => {
  const list = parseMtf(body);
  assertEquals(list.asOf, '2026-12-14');
  assertEquals(list.source, 'dhan');
  assertEquals(list.byMarket.get('index:M_M_NS'), { ticker: 'M&M', leverage: 4.35 });
  assertEquals(list.byMarket.get('index:BAJAJ_AUTO_NS'), { ticker: 'BAJAJ-AUTO', leverage: 4.55 }, 'no symbol: made from the ticker');
  assertEquals(list.byMarket.get('index:RELIANCE_NS'), { ticker: 'RELIANCE', leverage: null });
  assertEquals(list.byMarket.get('index:BAD_NS'), { ticker: 'BAD', leverage: null });
  assertEquals(list.count, 4);
});

Deno.test('an empty or broken answer is an empty list', () => {
  assertEquals(parseMtf({ asOf: null, source: null, count: 0, stocks: {} }).count, 0);
  assertEquals(parseMtf(null), { asOf: null, source: null, count: 0, byMarket: new Map() });
  assertEquals(parseMtf({ stocks: 'nope' }).count, 0);
});

Deno.test('tickers become the app’s symbols as the server makes them', () => {
  assertEquals(tickerSymbol('M&M'), 'M_M_NS');
  assertEquals(tickerSymbol('BAJAJ-AUTO'), 'BAJAJ_AUTO_NS');
  assertEquals(tickerSymbol('3mindia'), '3MINDIA_NS');
});

Deno.test('the badge speaks of NSE stocks only, and only with a list', () => {
  const list = parseMtf(body);
  assertEquals(mtfOf(list, 'index:M_M_NS'), { on: true, leverage: 4.35 });
  assertEquals(mtfOf(list, 'index:YESBANK_NS'), { on: false, leverage: null });
  assertEquals(mtfOf(list, 'index:RELIANCE_BO'), null, 'a BSE market');
  assertEquals(mtfOf(list, 'binance:BTCUSDT'), null);
  assertEquals(mtfOf(parseMtf({}), 'index:M_M_NS'), null, 'no list on the server');
  assertEquals(mtfOf(undefined, 'index:M_M_NS'), null);
});

Deno.test('the chip’s words', () => {
  const list = parseMtf(body);
  assertEquals(leverageText(4.545455), '4.5×');
  assertEquals(leverageText(5), '5×');
  assertEquals(leverageText(3.333333), '3.3×');
  assertEquals(marginPct(4.545455), 22);
  assertEquals(mtfChip({ on: true, leverage: 4.35 }, list).text, 'MTF ✓ 4.4×');
  assertEquals(mtfChip({ on: true, leverage: null }, list).text, 'MTF ✓');
  assertEquals(mtfChip({ on: false, leverage: null }, list).text, 'MTF ✗');
  assertEquals(mtfChip({ on: false, leverage: null }, list).tip.includes('Dhan’s MTF list of 2026-12-14'), true);
});
