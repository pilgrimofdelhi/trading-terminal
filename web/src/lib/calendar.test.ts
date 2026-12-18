import { assertEquals } from 'jsr:@std/assert';
import { dealCrores, nextResults, whenFrom } from './calendar.ts';

Deno.test('the next results meeting, and when it is', () => {
  const list = [
    { market: 'index:TCS_NS', ticker: 'TCS', at: Date.UTC(2026, 11, 16), purpose: 'Fund raising', results: false },
    { market: 'index:TCS_NS', ticker: 'TCS', at: Date.UTC(2026, 11, 18), purpose: 'Financial Results', results: true },
  ];
  const now = Date.UTC(2026, 11, 14, 6); // 11:30 in Mumbai, Monday
  assertEquals(nextResults(list, 'index:TCS_NS', now)?.at, Date.UTC(2026, 11, 18));
  assertEquals(whenFrom(Date.UTC(2026, 11, 18), now), 'Fri, 18 Dec · in 4 days');
  assertEquals(whenFrom(Date.UTC(2026, 11, 15), now).endsWith('tomorrow'), true);
  assertEquals(dealCrores({ qty: 1_000_000, price: 250 }), 25);
});

Deno.test('a meeting gone by is neither today nor the next one', () => {
  // 17 Dec, 10:00 in Mumbai; a list read on the 15th still holds the 15th and 16th.
  const now = Date.UTC(2026, 11, 17, 4, 30);
  assertEquals(whenFrom(Date.UTC(2026, 11, 16), now).endsWith('yesterday'), true);
  assertEquals(whenFrom(Date.UTC(2026, 11, 15), now).endsWith('2 days ago'), true);
  assertEquals(whenFrom(Date.UTC(2026, 11, 17), now).endsWith('today'), true);
  const list = [
    { market: 'index:TCS_NS', ticker: 'TCS', at: Date.UTC(2026, 11, 16), purpose: 'Financial Results', results: true },
    { market: 'index:TCS_NS', ticker: 'TCS', at: Date.UTC(2027, 0, 12), purpose: 'Financial Results', results: true },
  ];
  assertEquals(nextResults(list, 'index:TCS_NS', now)?.at, Date.UTC(2027, 0, 12));
});
