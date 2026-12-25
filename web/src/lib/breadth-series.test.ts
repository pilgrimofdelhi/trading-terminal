import { assertEquals } from 'jsr:@std/assert';
import { breadthSeries, linePath, shownDays } from './breadth-series.ts';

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

Deno.test('advancers less decliners add up day by day', () => {
  const day = (advancing: number, declining: number) => ({ day: 1, highs: 0, lows: 0, above50: 0, of50: 1, above200: 0, of200: 1, advancing, declining });
  assertEquals(breadthSeries([day(700, 300), day(200, 900), day(500, 500)]).adLine, [400, -300, -300]);
});

Deno.test('dragged back in time, but not past the first day or the last', () => {
  const days = [1, 2, 3, 4, 5, 6];
  assertEquals(shownDays(days, 4, 0), { days: [3, 4, 5, 6], back: 0, most: 2 });
  assertEquals(shownDays(days, 4, 1.4).days, [2, 3, 4, 5]);
  assertEquals(shownDays(days, 4, 9), { days: [1, 2, 3, 4], back: 2, most: 2 });
  assertEquals(shownDays(days, 60, 3), { days, back: 0, most: 0 });
  assertEquals(shownDays(days, 4, -3).back, 0);
});
