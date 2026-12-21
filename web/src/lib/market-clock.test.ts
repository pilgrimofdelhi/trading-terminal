import { assertEquals } from 'jsr:@std/assert';
import { NSE_HOLIDAYS, sessionAt } from './market-clock.ts';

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

Deno.test('2027: the brokers’ common dates until NSE’s circular', () => {
  const y2027 = Object.keys(NSE_HOLIDAYS).filter((d) => d.startsWith('2027-'));
  assertEquals(y2027.length, 10);
  assertEquals(NSE_HOLIDAYS['2027-10-29'], 'Diwali Laxmi Pujan');
  assertEquals(NSE_HOLIDAYS['2027-11-01'], undefined);
  // Thursday 28 Oct 2027 after the close: Diwali and the weekend skipped.
  const thu = Date.UTC(2027, 9, 28, 16, 0) - 5.5 * 3_600_000;
  assertEquals(sessionAt(thu).next.slice(0, 9), 'Mon 09:15');
  assertEquals(sessionAt(Date.UTC(2027, 5, 16, 11, 0) - 5.5 * 3_600_000).holiday, 'Muharram (tentative)');
});
