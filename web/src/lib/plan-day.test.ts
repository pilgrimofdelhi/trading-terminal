import { assertEquals } from 'jsr:@std/assert@1';
import { dayLabel, daysBefore, planDays, shownDay } from './plan-day.ts';

/** A moment in Mumbai. */
const ist = (s: string) => Date.parse(`${s}:00+05:30`);

Deno.test('up to the close the list is for today, from it on for the next session', () => {
  assertEquals(planDays(ist('2026-12-23T00:05')), { days: ['2026-12-23', '2026-12-24'], first: '2026-12-23' });
  assertEquals(planDays(ist('2026-12-23T15:29')).first, '2026-12-23');
  assertEquals(planDays(ist('2026-12-23T15:30')).first, '2026-12-24');
  assertEquals(planDays(ist('2026-12-23T23:59')).first, '2026-12-24');
});

Deno.test('a list made in the evening is the one shown in the morning', () => {
  assertEquals(planDays(ist('2026-12-22T21:00')).first, planDays(ist('2026-12-23T09:00')).first);
});

Deno.test('Christmas and the weekend after it are passed over', () => {
  // Friday 25 December 2026 is a trading holiday.
  assertEquals(planDays(ist('2026-12-24T18:00')).first, '2026-12-28');
  assertEquals(planDays(ist('2026-12-25T11:00')), { days: ['2026-12-28'], first: '2026-12-28' });
  assertEquals(planDays(ist('2026-12-27T11:00')).first, '2026-12-28');
});

Deno.test('a day picked stays until the day shown first moves on', () => {
  const noon = planDays(ist('2026-12-23T12:00'));
  const picked = { day: '2026-12-24', first: noon.first };
  assertEquals(shownDay(noon, null), '2026-12-23');
  assertEquals(shownDay(noon, picked), '2026-12-24');
  const evening = planDays(ist('2026-12-23T18:00'));
  assertEquals(shownDay(evening, { day: '2026-12-23', first: evening.first }), '2026-12-23');
  assertEquals(shownDay(planDays(ist('2026-12-24T09:00')), { day: '2026-12-23', first: evening.first }), '2026-12-24');
});

Deno.test("the server's sessions come first, until they are of a day gone by", () => {
  // A special session on a Sunday the page's own calendar has closed.
  const sunday = { days: ['2026-12-27', '2026-12-28'], close: ist('2026-12-27T19:00') };
  assertEquals(planDays(ist('2026-12-27T18:30'), sunday), { days: sunday.days, first: '2026-12-27' });
  assertEquals(planDays(ist('2026-12-27T19:00'), sunday).first, '2026-12-28');
  assertEquals(planDays(ist('2026-12-26T18:00'), { days: ['2026-12-27'], close: null }).first, '2026-12-27');
  // Kept past midnight: yesterday's answer is not today's.
  assertEquals(planDays(ist('2026-12-23T00:05'), { days: ['2026-12-22', '2026-12-23'], close: ist('2026-12-22T15:30') }), { days: ['2026-12-23', '2026-12-24'], first: '2026-12-23' });
  assertEquals(planDays(ist('2026-12-23T00:05'), { days: ['2026-12-23'], close: null }).days, ['2026-12-23', '2026-12-24']);
});

Deno.test('days are named from today', () => {
  const now = ist('2026-12-23T18:00');
  assertEquals(dayLabel('2026-12-23', now), 'Today · Wed 23 Dec');
  assertEquals(dayLabel('2026-12-24', now), 'Tomorrow · Thu 24 Dec');
  assertEquals(dayLabel('2026-12-28', now), 'Mon 28 Dec');
});

Deno.test('earlier lists are looked for on trading days only, the latest first', () => {
  assertEquals(daysBefore('2026-12-29', 3), ['2026-12-28', '2026-12-24', '2026-12-23']);
});
