/// <reference lib="deno.ns" />
/// <reference lib="dom" />
/** Indian stocks' alerts over a split's ex-date: no price before it is weighed against one after. */
import { assertEquals } from 'jsr:@std/assert@1';
import { fires } from './alert-rules.ts';
import { carried, istDay } from './carried.ts';

Deno.test("on a split's ex-date the price before is read in the day's shares", () => {
  const splits = [{ day: 20_808, factor: 0.2 }];
  assertEquals(istDay(Date.UTC(2026, 11, 20, 18, 30)), 20_808, "Monday starts at Mumbai's midnight");
  assertEquals(istDay(Date.UTC(2026, 11, 20, 18, 29)), 20_807);
  // Friday's 1,350 is 270; the day's first price, 268, is no fall through 260 (1,300 before).
  assertEquals(carried(1_350, 268, splits, 20_808), 270);
  assertEquals(fires('crossing_down', 260, carried(1_350, 268, splits, 20_808), 268), false);
  // A gap up over a level is still one: 1,350 is under 280, not over it.
  assertEquals(fires('crossing_up', 280, carried(1_350, 285, splits, 20_808), 285), true);
  // Later that day, and on any other, a price is what it is.
  assertEquals(carried(266, 268, splits, 20_808), 266);
  assertEquals(carried(1_350, 1_340, splits, 20_807), 1_350);
  assertEquals(carried(null, 268, splits, 20_808), null);
  assertEquals(carried(100, 101, null, 20_808), 100);
});
