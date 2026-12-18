import { assertEquals } from 'jsr:@std/assert';
import { migrateStudy } from './ink-migration.ts';

const ink = (id: number, alpha = 255) => 0x1_0000 + id * 256 + alpha;

Deno.test('an old default colour follows the theme now; one the reader set stays theirs', () => {
  // EMA Ribbon on W, EMA 1 in its old orange, EMA 2 set by hand to pink.
  const old = ['fx-tradoor.emaribbon', 1, 1, 10, 21, 30, 50, 100, 4, 1, 1, 1, 1, 1, 1, 0xff9800ff, 0xe91e63ff, 0x00bcd4ff, 0x2962ffff, 0xff, 0x2166f0ff, 0xf23645ff, 0x787b86ff, 90].join(':');
  const now = migrateStudy(old).split(':');
  assertEquals(now[2], '2000001', 'W, as a timeframe');
  assertEquals(Number(now[15]), ink(19), 'Line 1');
  assertEquals(Number(now[16]), 0xe91e63ff, 'its own pink kept');
  assertEquals(Number(now[19]), ink(23), 'Pine\'s black: Line 5');
  assertEquals(Number(now[20]), ink(11), 'Up 2');
});

Deno.test('Trend Strength loses its Dark and Light setting; DPZ and RSI Ribbon their D/W/M choice', () => {
  assertEquals(migrateStudy(['fx-tradoor.trendstrength', 1, 21, 30, 50, 100, 5, 1, 0xffb406ff, 0xda1ee7ff].join(':')), ['fx-tradoor.trendstrength', 21, 30, 50, 100, 5, 1, ink(25), ink(26)].join(':'));
  assertEquals(migrateStudy('fx-tradoor.dpz:0').split(':')[1], '0', 'Chart');
  assertEquals(migrateStudy('fx-tradoor.dpz:1').split(':')[1], '1000001', 'D');
  assertEquals(migrateStudy('fx-tradoor.rsiindex:1'), 'fx-tradoor.rsiindex:1', 'another is left as it is');
  assertEquals(migrateStudy('fx-tradoor.emaribbon'), 'fx-tradoor.emaribbon', 'its defaults: nothing to do');
  assertEquals(migrateStudy('ema:50'), 'ema:50');
});
