/// <reference lib="deno.ns" />
/// <reference lib="dom" />
import { assert, assertEquals } from 'jsr:@std/assert@1';
import { addDatedSection, datedName, isDatedSection, listDay, nextTradingDay, shortlistText, tradingDay, uniqueSectionName, WATCHLIST_MAX } from './screen-export.ts';
import { nseFinder, parseShortlist } from './trade.ts';

const day = (iso: string) => Date.parse(`${iso}T00:00:00Z`) / 86_400_000;
const at = (iso: string) => Date.parse(`${iso}T00:00:00Z`);

Deno.test('the copied tickers paste back into the Trade Plan as they were', () => {
  const text = shortlistText(['RELIANCE', 'M&M', 'BAJAJ-AUTO', 'm&m', ' TCS ', '', 'L&TFH']);
  assertEquals(text, 'RELIANCE, M&M, BAJAJ-AUTO, TCS, L&TFH');
  const find = nseFinder([
    { market: 'index:RELIANCE_NS', ticker: 'RELIANCE' },
    { market: 'index:M_M_NS', ticker: 'M&M' },
    { market: 'index:BAJAJ_AUTO_NS', ticker: 'BAJAJ-AUTO' },
    { market: 'index:TCS_NS', ticker: 'TCS' },
    { market: 'index:L_TFH_NS', ticker: 'L&TFH' },
  ]);
  assertEquals(parseShortlist(text, find), { markets: ['index:RELIANCE_NS', 'index:M_M_NS', 'index:BAJAJ_AUTO_NS', 'index:TCS_NS', 'index:L_TFH_NS'], unmatched: [] });
  assertEquals(shortlistText([]), '');
});

Deno.test('an end-of-day screen’s list is for the next trading day, past weekends and holidays', () => {
  assert(tradingDay(day('2026-12-15')) && !tradingDay(day('2026-12-19')) && !tradingDay(day('2026-12-25')));
  // Tuesday's Bhavcopy: Wednesday.
  assertEquals(datedName(listDay(at('2026-12-15'), false, at('2026-12-15')), 'Flags'), '16 Dec - Flags');
  // Friday's: Monday.
  assertEquals(datedName(listDay(at('2026-12-18'), false, at('2026-12-18')), 'Flags'), '21 Dec - Flags');
  // Thursday 24 Dec: Christmas Friday is a holiday, then the weekend.
  assertEquals(nextTradingDay(day('2026-12-24')), day('2026-12-28'));
  // Wednesday 30 Sep: 2 Oct (Gandhi Jayanti) is Friday; Thursday 1 Oct trades.
  assertEquals(nextTradingDay(day('2026-09-30')), day('2026-10-01'));
  assertEquals(nextTradingDay(day('2026-10-01')), day('2026-10-05'));
  // Across the year: 31 Dec 2026 is a Thursday.
  assertEquals(datedName(nextTradingDay(day('2026-12-31')), 'Top Picks'), '1 Jan - Top Picks');
});

Deno.test('a live screen’s list is for today, in Mumbai', () => {
  // 20:00 UTC on the 15th is 01:30 on the 16th in Mumbai.
  assertEquals(datedName(listDay(at('2026-12-14'), true, Date.parse('2026-12-15T20:00:00Z')), 'Flags'), '16 Dec - Flags');
  assertEquals(datedName(listDay(at('2026-12-14'), true, Date.parse('2026-12-15T05:00:00Z')), 'Flags'), '15 Dec - Flags');
});

Deno.test('a name is cut to a section’s and made unique with (2), (3)', () => {
  assertEquals(datedName(day('2026-12-16'), 'A very long screen name that goes on and on'), '16 Dec - A very long screen name that go');
  const items = ['#16 Dec - Flags', 'index:A_NS', '#16 Dec - Flags (2)'];
  assertEquals(uniqueSectionName(items, '16 Dec - Flags'), '16 Dec - Flags (3)');
  assertEquals(uniqueSectionName(items, '17 Dec - Flags'), '17 Dec - Flags');
  const long = 'x'.repeat(40);
  const n = uniqueSectionName([`#${long}`], long);
  assertEquals(n.length, 40);
  assert(n.endsWith(' (2)'));
  assert(isDatedSection('15 Dec - Flags') && !isDatedSection('Swing') && !isDatedSection('Dec 15'));
});

Deno.test('a saved screen is a new section at the end; a user’s own sections keep their stocks, earlier dated lists give theirs up', () => {
  const items = ['index:NIFTY_50_NSEI', '#Swing', 'index:A_NS', 'index:B_NS', '#15 Dec - Flags', 'index:C_NS', 'index:D_NS'];
  const r = addDatedSection(items, '16 Dec - Flags', ['index:A_NS', 'index:C_NS', 'index:E_NS', 'index:E_NS']);
  assertEquals(r.name, '16 Dec - Flags');
  assertEquals(r.items, ['index:NIFTY_50_NSEI', '#Swing', 'index:A_NS', 'index:B_NS', '#15 Dec - Flags', 'index:D_NS', '#16 Dec - Flags', 'index:C_NS', 'index:E_NS']);
  assertEquals([r.added, r.kept, r.dropped], [2, 1, 0]);
  // The same again: a second section, (2).
  const again = addDatedSection(r.items, '16 Dec - Flags', ['index:F_NS']);
  assertEquals(again.name, '16 Dec - Flags (2)');
  assertEquals(again.items.slice(-2), ['#16 Dec - Flags (2)', 'index:F_NS']);
  // A stock before any section stays there.
  assertEquals(addDatedSection(items, 'X', ['index:NIFTY_50_NSEI']).kept, 1);
});

Deno.test('a saved screen fills the watchlist to its limit, no further', () => {
  const items = Array.from({ length: WATCHLIST_MAX - 3 }, (_, i) => `index:S${i}_NS`);
  const r = addDatedSection(items, '16 Dec - Flags', ['index:N1_NS', 'index:N2_NS', 'index:N3_NS', 'index:N4_NS']);
  assertEquals(r.items.length, WATCHLIST_MAX);
  assertEquals([r.added, r.dropped], [2, 2]);
  const full = Array.from({ length: WATCHLIST_MAX }, (_, i) => `index:S${i}_NS`);
  const none = addDatedSection(full, 'X', ['index:N1_NS']);
  assertEquals([none.items.length, none.added, none.dropped], [WATCHLIST_MAX, 0, 1]);
});
