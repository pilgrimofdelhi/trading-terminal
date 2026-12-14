import { assertEquals } from 'jsr:@std/assert';
import { dealCrores, nextResults, whenFrom } from './calendar.ts';

Deno.test('the next results meeting, and when it is', () => {
  const list = [
    { market: 'index:TCS_NS', ticker: 'TCS', at: Date.UTC(2026, 11, 16), purpose: 'Fund raising', results: false },
    { market: 'index:TCS_NS', ticker: 'TCS', at: Date.UTC(2026, 11, 18), purpose: 'Financial Results', results: true },
  ];
  assertEquals(nextResults(list, 'index:TCS_NS')?.at, Date.UTC(2026, 11, 18));
  const now = Date.UTC(2026, 11, 14, 6); // 11:30 in Mumbai, Monday
  assertEquals(whenFrom(Date.UTC(2026, 11, 18), now), 'Fri, 18 Dec · in 4 days');
  assertEquals(whenFrom(Date.UTC(2026, 11, 15), now).endsWith('tomorrow'), true);
  assertEquals(dealCrores({ qty: 1_000_000, price: 250 }), 25);
});
