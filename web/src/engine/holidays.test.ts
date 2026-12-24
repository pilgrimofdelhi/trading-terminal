import { assertEquals } from 'jsr:@std/assert@1';
import { holidays, read } from './holidays.ts';

const DAY = 86_400_000;

Deno.test('the built-in holidays are days since the epoch', () => {
  const list = [...holidays().closed];
  assertEquals(list.includes(Date.UTC(2026, 11, 25) / DAY), true, 'Christmas');
  assertEquals(list.includes(Date.UTC(2027, 0, 26) / DAY), true, 'Republic Day 2027');
  assertEquals(list.every(Number.isInteger), true);
});

Deno.test("the server's special days come in ms after UTC midnight", () => {
  const day = Date.UTC(2026, 10, 8) / DAY;
  const got = read({ closed: [day + 2], special: [[day, 18 * 60, 19 * 60]] })!;
  assertEquals([...got.closed], [day + 2]);
  assertEquals([...got.special], [day, 12.5 * 3_600_000, 13.5 * 3_600_000]);
  assertEquals([read(null), read({}), read({ closed: [1], special: [[1, 2]] }), read({ closed: ['x'], special: [] })], [null, null, null, null]);
});
