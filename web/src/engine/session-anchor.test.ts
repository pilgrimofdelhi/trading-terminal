/// <reference lib="deno.ns" />
import { assertEquals } from 'jsr:@std/assert@1';
import { bar_start, fold_candles, initSync, LiveFeedEngine } from '../wasm/pkg/tradoor_wasm.js';
import { NSE_SESSION_ANCHOR, sessionAnchor } from '../lib/markets.ts';

initSync({ module: await Deno.readFile(new URL('../wasm/pkg/tradoor_wasm_bg.wasm', import.meta.url)) });

const MIN = 60_000;
const t = (iso: string) => Date.parse(iso);
const hhmm = (ms: number) => new Date(ms).toISOString().slice(11, 16);

Deno.test('NSE stocks and indices count their bars from 09:15 IST; crypto from the epoch', () => {
  for (const m of ['index:RELIANCE_NS', 'index:M_M_NS', 'index:VEEFIN_BO', 'index:NIFTY_50_NSEI', 'index:RELIANCE_NS/index:NIFTY_50_NSEI']) {
    assertEquals(sessionAnchor(m), NSE_SESSION_ANCHOR, m);
  }
  for (const m of ['binance-perp:BTCUSDT', 'binance-spot:ETHUSDT', 'index:SPX', 'index:SEC_BANKS_SX', 'index:RELIANCE_NS/binance-perp:BTCUSDT', 'nowhere']) {
    assertEquals(sessionAnchor(m), 0, m);
  }
  assertEquals(hhmm(NSE_SESSION_ANCHOR), '03:45');
});

Deno.test('an NSE hour opens at quarter past, a crypto one on the hour', () => {
  const at = t('2026-09-14T04:50:00Z'); // 10:20 IST
  assertEquals(hhmm(bar_start('1h', at, NSE_SESSION_ANCHOR)), '04:45');
  assertEquals(hhmm(bar_start('30m', at, NSE_SESSION_ANCHOR)), '04:45');
  assertEquals(hhmm(bar_start('30m', t('2026-09-14T04:14:00Z'), NSE_SESSION_ANCHOR)), '03:45');
  assertEquals(hhmm(bar_start('4h', at, NSE_SESSION_ANCHOR)), '03:45');
  assertEquals(hhmm(bar_start('5m', at, NSE_SESSION_ANCHOR)), '04:50');
  assertEquals(bar_start('1d', at, NSE_SESSION_ANCHOR), t('2026-09-14T00:00:00Z'));
  assertEquals(hhmm(bar_start('1h', at)), '04:00', 'left out, the anchor is 0');
  assertEquals(bar_start('1h', at, 0), bar_start('1h', at));
});

Deno.test('a session of NSE minutes folds into hours from 09:15 IST', () => {
  const n = 375;
  const time = Float64Array.from({ length: n }, (_, i) => t('2026-09-14T03:45:00Z') + i * MIN);
  const ones = new Float64Array(n).fill(1);
  const fold = (anchor?: number) => fold_candles('1h', time, ones, ones, ones, ones, ones, new Float64Array(0), t('2026-09-15T00:00:00Z'), anchor) as unknown as { time: Float64Array; volume: Float64Array };
  const nse = fold(NSE_SESSION_ANCHOR);
  assertEquals([...nse.time].map(hhmm), ['03:45', '04:45', '05:45', '06:45', '07:45', '08:45', '09:45']);
  assertEquals([...nse.volume], [60, 60, 60, 60, 60, 60, 15]);
  assertEquals([...fold().time].map(hhmm), ['03:00', '04:00', '05:00', '06:00', '07:00', '08:00', '09:00'], 'without one, hours on the hour as before');
});

Deno.test('the forming NSE hour rolls over at quarter past', () => {
  const feed = new LiveFeedEngine('1h', NSE_SESSION_ANCHOR);
  feed.apply_kline(t('2026-09-14T04:45:00Z'), 100, 100, 100, 100, 1, 1, false);
  feed.apply_trade(t('2026-09-14T05:44:59Z'), 101, 1, 2);
  assertEquals(hhmm((feed.bar() as { time: number }).time), '04:45');
  feed.apply_trade(t('2026-09-14T05:45:00Z'), 102, 1, 3);
  assertEquals(hhmm((feed.bar() as { time: number }).time), '05:45');
  feed.free();
});
