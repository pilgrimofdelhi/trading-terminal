/// <reference lib="deno.ns" />
import { assertEquals } from 'jsr:@std/assert@1';
import { csvCells, makeResolver, mergeItems, parseWatchText, resolveEntries, toCsv, toTradingView, tvSymbol } from './watch-io.ts';

/** What the catalogue knows, as the app reads it. */
const KNOWN = [
  { market: 'index:RELIANCE_NS', name: 'Reliance Industries' },
  { market: 'index:M_M_NS', name: 'Mahindra & Mahindra' },
  { market: 'index:BAJAJ_AUTO_NS', name: 'Bajaj Auto' },
  { market: 'index:HDFCBANK_NS', name: 'HDFC Bank' },
  { market: 'index:KAYNES_NS', name: 'Kaynes Technology' },
  { market: 'index:VEEFIN_BO', name: 'Veefin Solutions' },
  { market: 'index:RELIANCE_BO', name: 'Reliance Industries' },
  { market: 'index:NIFTY_50_NSEI', name: 'NIFTY 50' },
  { market: 'index:NIFTY_BANK_NSEI', name: 'NIFTY BANK' },
  { market: 'index:NIFTY_IT_NSEI', name: 'NIFTY IT' },
  { market: 'index:INDIA_VIX_NSEI', name: 'INDIA VIX' },
  { market: 'index:NIFTY_FUT_NSEI', name: 'NIFTY FUT' },
  { market: 'index:SENSEX', name: 'SENSEX' },
  { market: 'binance-perp:BTCUSDT' },
  { market: 'binance-spot:BTCUSDT' },
  { market: 'bybit-perp:XPLUSDT' },
];
const find = makeResolver(KNOWN);
const ticker = (m: string) => ({ 'index:M_M_NS': 'M&M', 'index:BAJAJ_AUTO_NS': 'BAJAJ-AUTO' })[m] ?? m.slice(6).replace(/_(NS|BO)$/, '');

Deno.test('symbols as other apps write them find their market: NSE first, then BSE, indices by alias', () => {
  const cases: [string, string | null][] = [
    ['NSE:RELIANCE', 'index:RELIANCE_NS'],
    ['RELIANCE', 'index:RELIANCE_NS'],
    ['reliance.ns', 'index:RELIANCE_NS'],
    ['RELIANCE-EQ', 'index:RELIANCE_NS'],
    ['NSE_EQ:RELIANCE', 'index:RELIANCE_NS'],
    ['BSE:RELIANCE', 'index:RELIANCE_BO'],
    ['RELIANCE.BO', 'index:RELIANCE_BO'],
    ['VEEFIN', 'index:VEEFIN_BO'],
    ['NSE:VEEFIN', null],
    ['NSE:M&M', 'index:M_M_NS'],
    ['BAJAJ-AUTO', 'index:BAJAJ_AUTO_NS'],
    ['NSE:NIFTY', 'index:NIFTY_50_NSEI'],
    ['NIFTY 50', 'index:NIFTY_50_NSEI'],
    ['BANKNIFTY', 'index:NIFTY_BANK_NSEI'],
    ['NSE:CNXIT', 'index:NIFTY_IT_NSEI'],
    ['INDIAVIX', 'index:INDIA_VIX_NSEI'],
    ['NSE:NIFTY1!', 'index:NIFTY_FUT_NSEI'],
    ['BSE:SENSEX', 'index:SENSEX'],
    ['BINANCE:BTCUSDT.P', 'binance-perp:BTCUSDT'],
    ['BINANCE:BTCUSDT', 'binance-spot:BTCUSDT'],
    ['BYBIT:XPLUSDT', 'bybit-perp:XPLUSDT'],
    ['binance-perp:BTCUSDT', 'binance-perp:BTCUSDT'],
    ['NASDAQ:AAPL', null],
    ['ZZZZ', null],
  ];
  for (const [written, market] of cases) assertEquals(find(written), market, written);
});

Deno.test('TradingView’s export, one line, sections and all', () => {
  const tv = '###INDICES,NSE:NIFTY,BSE:SENSEX,###Breakouts,NSE:RELIANCE,NSE:M&M,NASDAQ:AAPL,###Crypto,BINANCE:BTCUSDT.P';
  const got = resolveEntries(parseWatchText(tv), find);
  assertEquals(got.items, ['#INDICES', 'index:NIFTY_50_NSEI', 'index:SENSEX', '#Breakouts', 'index:RELIANCE_NS', 'index:M_M_NS', '#Crypto', 'binance-perp:BTCUSDT']);
  assertEquals(got.matched, 5);
  assertEquals(got.unmatched, ['NASDAQ:AAPL']);
});

Deno.test('TradingView’s text one symbol a line, and a plain list with names after the tickers', () => {
  const lines = 'NSE:KAYNES\nNSE:HDFCBANK\n\n###Later\nNSE:RELIANCE\r\n';
  assertEquals(resolveEntries(parseWatchText(lines), find).items, ['index:KAYNES_NS', 'index:HDFCBANK_NS', '#Later', 'index:RELIANCE_NS']);
  const plain = 'RELIANCE Reliance Industries\nHDFCBANK\nKAYNES, M&M';
  assertEquals(resolveEntries(parseWatchText(plain), find).items, ['index:RELIANCE_NS', 'index:HDFCBANK_NS', 'index:KAYNES_NS', 'index:M_M_NS']);
  assertEquals(resolveEntries(parseWatchText('RELIANCE, RELIANCE, NSE:RELIANCE'), find).items, ['index:RELIANCE_NS'], 'each once');
});

Deno.test('our CSV comes back exactly: sections, flags and notes', () => {
  const items = ['#Swing', 'index:RELIANCE_NS', 'index:M_M_NS', '#Crypto', 'binance-perp:BTCUSDT'];
  const csv = toCsv(items, { 'index:M_M_NS': 'red' }, { 'index:M_M_NS': 'Break of 3,000, "on volume"' }, ticker);
  assertEquals(csv.split('\n')[0], 'symbol,section,flag,note,market');
  assertEquals(csv.split('\n')[2], 'NSE:M&M,Swing,red,"Break of 3,000, ""on volume""",index:M_M_NS');
  const back = resolveEntries(parseWatchText(csv), find);
  assertEquals(back.items, items);
  assertEquals(back.flags, { 'index:M_M_NS': 'red' });
  assertEquals(back.notes, { 'index:M_M_NS': 'Break of 3,000, "on volume"' });
});

Deno.test('a broker’s CSV: the symbol column found by name, or by what it holds', () => {
  // Kite's holdings export: Instrument is the ticker.
  const kite = 'Instrument,Qty.,Avg. cost,LTP,Cur. val,P&L,Net chg.,Day chg.\nRELIANCE,10,1400.5,1452.3,14523,517,3.7,0.4\n"M&M",5,2900,3010,15050,550,3.8,1.1\nGOLDBEES,100,60,62,6200,200,3.3,0.2\n';
  const k = resolveEntries(parseWatchText(kite, (s) => find(s) !== null), find);
  assertEquals(k.items, ['index:RELIANCE_NS', 'index:M_M_NS']);
  assertEquals(k.unmatched, ['GOLDBEES']);
  // Dhan's: a Name column before the symbol, and the exchange beside it.
  const dhan = 'Name,Symbol,Exchange,LTP\nReliance Industries Ltd,RELIANCE,NSE,1452.3\nVeefin Solutions,VEEFIN,BSE,412\n';
  const d = resolveEntries(parseWatchText(dhan, (s) => find(s) !== null), find);
  assertEquals(d.items, ['index:RELIANCE_NS', 'index:VEEFIN_BO']);
  // Semicolons, a byte-order mark, a tradingsymbol column.
  const semi = '﻿tradingsymbol;exchange\nKAYNES;NSE\n';
  assertEquals(resolveEntries(parseWatchText(semi), find).items, ['index:KAYNES_NS']);
});

Deno.test('a CSV line’s cells', () => {
  assertEquals(csvCells('a, "b, c" ,"d ""e"""'), ['a', 'b, c', 'd "e"']);
  assertEquals(csvCells('x;y', ';'), ['x', 'y']);
});

Deno.test('out to TradingView, and imported items added to a list', () => {
  assertEquals(tvSymbol('index:M_M_NS', ticker), 'NSE:M&M');
  assertEquals(tvSymbol('index:VEEFIN_BO', ticker), 'BSE:VEEFIN');
  assertEquals(tvSymbol('index:NIFTY_BANK_NSEI', ticker), 'NSE:BANKNIFTY');
  assertEquals(tvSymbol('index:NIFTY_FUT_NSEI', ticker), 'NSE:NIFTY1!');
  assertEquals(tvSymbol('binance-perp:BTCUSDT', ticker), 'BINANCE:BTCUSDT.P');
  assertEquals(tvSymbol('bybit-spot:ETHUSDT', ticker), 'BYBIT:ETHUSDT');
  const items = ['index:SENSEX', '#Swing', 'index:BAJAJ_AUTO_NS', 'binance-spot:BTCUSDT'];
  const text = toTradingView(items, ticker);
  assertEquals(text, 'BSE:SENSEX,###Swing,NSE:BAJAJ-AUTO,BINANCE:BTCUSDT');
  assertEquals(resolveEntries(parseWatchText(text), find).items, items, 'and back');
  assertEquals(mergeItems(['index:A_NS', '#Swing', 'index:B_NS'], ['index:C_NS', '#Swing', 'index:B_NS', 'index:D_NS', '#New', 'index:E_NS']), ['index:A_NS', 'index:C_NS', '#Swing', 'index:B_NS', 'index:D_NS', '#New', 'index:E_NS']);
});
