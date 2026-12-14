import { assertEquals } from 'jsr:@std/assert';
import { breadthSeries, linePath } from './breadth-series.ts';

Deno.test('breadth series read the server’s days, old ones without the new counts as gaps', () => {
  const s = breadthSeries([
    { day: 1, highs: 10, lows: 4, above50: 50, of50: 100, above200: 30, of200: 60 },
    { day: 2, highs: 3, lows: 9, above50: 60, of50: 100, above200: 30, of200: 60, above20: 20, of20: 80, near_high: 15, near_low: 5, of52: 50 },
  ]);
  assertEquals(s.above50, [50, 60]);
  assertEquals(s.above200, [50, 50]);
  assertEquals(s.above20, [null, 25]);
  assertEquals(s.netHighs, [6, -6]);
  assertEquals(s.nearHigh, [null, 30]);
});

Deno.test('a line skips its gaps', () => {
  assertEquals(linePath([0, null, 100], 10, 10, 0, 100), 'M0.0,10.0 M10.0,0.0');
  assertEquals(linePath([50, 100], 10, 10, 0, 100), 'M0.0,5.0 L10.0,0.0');
});
