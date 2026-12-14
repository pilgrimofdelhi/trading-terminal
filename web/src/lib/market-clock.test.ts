import { assertEquals } from 'jsr:@std/assert';
import { sessionAt } from './market-clock.ts';

// 14 Dec 2026 is a Monday.
const ist = (h: number, m: number, day = 14) => Date.UTC(2026, 11, day, h, m) - 5.5 * 3_600_000;

Deno.test('NSE’s session by the Mumbai clock', () => {
  assertEquals(sessionAt(ist(9, 5)).state, 'pre-open');
  assertEquals(sessionAt(ist(11, 42)).state, 'open');
  assertEquals(sessionAt(ist(11, 42)).ist, '11:42');
  assertEquals(sessionAt(ist(15, 30)).state, 'closed');
  assertEquals(sessionAt(ist(15, 30)).next, 'Tue 09:15 · in 17h 45m');
  // Saturday evening: Monday morning.
  assertEquals(sessionAt(ist(20, 0, 19)).next, 'Mon 09:15 · in 37h 15m');
});

Deno.test('a holiday is closed, and the next opening skips it', () => {
  // Christmas 2026 is a Friday: closed, opening on Monday 28 December.
  const xmas = sessionAt(ist(11, 0, 25));
  assertEquals(xmas.state, 'closed');
  assertEquals(xmas.holiday, 'Christmas');
  assertEquals(sessionAt(ist(16, 0, 24)).next.slice(0, 9), 'Mon 09:15');
});
