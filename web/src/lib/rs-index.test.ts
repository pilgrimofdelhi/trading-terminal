/// <reference lib="deno.ns" />
import { assert, assertEquals } from 'jsr:@std/assert@1';
import { legendShows, rsChoice } from './rs-index.ts';

Deno.test('the RS indicator reads its index and chart type from its id, its legend its chart type\'s lines alone', () => {
  assertEquals(rsChoice('fx-tradoor.rsindex'), { index: 0, type: 0 });
  assertEquals(rsChoice('fx-tradoor.rsindex:1:2:1'), { index: 1, type: 2 });
  assertEquals(rsChoice('fx-tradoor.rsindex:9:-1'), { index: 0, type: 0 }, 'out of its choices: the first');
  assert(legendShows('fx-tradoor.rsindex', 'RS') && !legendShows('fx-tradoor.rsindex', 'Stock %'));
  assert(legendShows('fx-tradoor.rsindex:0:2', 'Index %') && !legendShows('fx-tradoor.rsindex:0:2', 'RS new high'));
  assert(legendShows('rsi:14', 'Stock %'), 'any other study as it was');
});

Deno.test('the RSI Ribbon gives its lines\' figures, not its levels\'', () => {
  assert(legendShows('fx-tradoor.rsiribbon:9', 'RSI 1') && !legendShows('fx-tradoor.rsiribbon:9', 'Neutral upper') && !legendShows('fx-tradoor.rsiribbon', 'RSI 2 area'));
  assert(legendShows('ema:50', 'Zero'), 'others as they were');
});

