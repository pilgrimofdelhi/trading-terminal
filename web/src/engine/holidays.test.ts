/// <reference lib="deno.ns" />
/** NSE's calendar as the server gives it, read for the engine. */
import { assertEquals } from 'jsr:@std/assert@1';
import { readHolidays } from './holidays.ts';

const DAY = 86_400_000;

Deno.test("the server's special days come in ms after UTC midnight", () => {
  const day = Date.UTC(2026, 10, 8) / DAY;
  const got = readHolidays({ closed: [day + 2], special: [[day, 18 * 60, 19 * 60]] })!;
  assertEquals([...got.closed], [day + 2]);
  assertEquals([...got.special], [day, 12.5 * 3_600_000, 13.5 * 3_600_000]);
  assertEquals([null, {}, { closed: [1], special: [[1, 2]] }, { closed: ['x'], special: [] }].map(readHolidays), [null, null, null, null]);
});
