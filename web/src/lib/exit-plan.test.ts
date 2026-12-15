/// <reference lib="deno.ns" />
/// <reference lib="dom" />
import { assertEquals } from 'jsr:@std/assert@1';
import { reward, sharesProblem, splitShares, targetPrice } from './exit-plan.ts';
import { parsePositions } from './trade.ts';

const third = 100 / 3;

Deno.test('targets resolve as the server does: R from the stop, on the tick away from the entry', () => {
  assertEquals(targetPrice({ r: 1.5, pct: third }, 199, 196, 0.05), 203.5);
  assertEquals(targetPrice({ r: 3, pct: third }, 199, 196, 0.05), 208);
  assertEquals(targetPrice({ movePct: 4, pct: 50 }, 100, 98, 0.05), 104);
  assertEquals(targetPrice({ price: 107.33, pct: 100 }, 100, 98, 0.05), 107.35);
  // A short's targets below the entry, rounded down.
  assertEquals(targetPrice({ r: 1.5, pct: third }, 100, 102, 0.05, false), 97);
});

Deno.test('reward per target in rupees', () => {
  assertEquals(reward(199, 203.5, 30), 135);
  assertEquals(reward(199, 208, 30), 270);
  assertEquals(reward(100, 97, 30, false), 90);
});

Deno.test('shares split like the server: whole lots, at least one, merged when too few', () => {
  const qtys = (q: number, p: number[], lot = 1) => splitShares(q, p, lot).map((x) => x.qty);
  assertEquals(qtys(100, [100]), [100]);
  assertEquals(qtys(10, [third, third]), [3, 3]);
  assertEquals(qtys(9, [third, third]), [3, 3]);
  assertEquals(qtys(3, [50, 50]), [1, 2]);
  assertEquals(qtys(1, [third, third]), [1]);
  assertEquals(splitShares(1, [third, third])[0].of, [0, 1]);
  assertEquals(qtys(3, [10, 10, 10, 70]), [1, 1, 1]);
  assertEquals(qtys(7, [25, 25, 50]), [1, 1, 5]);
  assertEquals(qtys(100, [third, third], 25), [25, 25]);
});

Deno.test('targets over 100% are refused in the server\'s words', () => {
  assertEquals(sharesProblem([{ price: 1, pct: 60 }, { price: 2, pct: 60 }]), 'Targets add up to 120% — max 100%');
  assertEquals(sharesProblem([{ price: 1, pct: 50 }]), null);
});

Deno.test('a position carries its exit plan only when it has one', () => {
  const base = { id: 'p1', market: 'index:BBB_NS', qty: 60, entry: 199, stop: 199, status: 'open', target: null };
  assertEquals('exitPlan' in parsePositions([base])[0]!, false);
  const plan = { preset: null, dir: 'long', targets: [{ target: 1, price: 203.5, qty: 30, status: 'done', rewardRs: 135 }], heldQty: 60, trailQty: 30, warnings: [] };
  assertEquals(parsePositions([{ ...base, exitPlan: plan }])[0]!.exitPlan?.targets[0]?.rewardRs, 135);
});
