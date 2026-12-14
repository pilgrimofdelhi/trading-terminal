import { assert, assertEquals } from 'jsr:@std/assert';
import { average, quadrant, rotation, weekly } from './rotation.ts';

const DAY = 86_400_000;
// Weekdays from Monday 5 Jan 2026.
const days = (n: number) => Array.from({ length: n * 7 }, (_, i) => Date.UTC(2026, 0, 5) + i * DAY).filter((t) => new Date(t).getUTCDay() % 6 !== 0);

Deno.test('a week is its last day', () => {
  const d = days(2);
  assertEquals(weekly(d.map((t, i) => [t, i])).map((r) => r[1]), [4, 9]);
});

Deno.test('a group beating NIFTY more and more leads; one falling behind lags', () => {
  const d = days(60);
  const nifty = d.map((t) => [t, 100] as const);
  const leader = d.map((t, i) => [t, 100 * 1.002 ** (i * i / 50)] as const);
  const laggard = d.map((t, i) => [t, 100 * 0.998 ** (i * i / 50)] as const);
  const lead = rotation(leader, nifty);
  const lag = rotation(laggard, nifty);
  assertEquals(lead.length, 5);
  assertEquals(quadrant(lead[lead.length - 1]!), 'Leading');
  assertEquals(quadrant(lag[lag.length - 1]!), 'Lagging');
  assert(lead.every((p, i) => i === 0 || p.at > lead[i - 1]!.at));
});

Deno.test('against the groups’ own average, one beats it and one trails it, whatever the market did', () => {
  const d = days(60);
  // Both fall against NIFTY, one far less than the other.
  const a = d.map((t, i) => [t, 100 * 0.999 ** i * 1.002 ** (i * i / 50)] as const);
  const b = d.map((t, i) => [t, 100 * 0.999 ** i * 0.998 ** (i * i / 50)] as const);
  const avg = average([a, b]);
  assertEquals(avg.length, d.length);
  assertEquals(quadrant(rotation(a, avg).at(-1)!), 'Leading');
  assertEquals(quadrant(rotation(b, avg).at(-1)!), 'Lagging');
});
