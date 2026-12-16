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

import { ALL_AT_TARGET, addRow, draftOfPreset, draftProblem, exitWords, fallbackPresets, isPlainTarget, parseAt, specOf, tranchesOf, trailWords } from './exit-plan.ts';

const presets = fallbackPresets();
const pick = (id: string) => presets.find((p) => p.id === id)!;

Deno.test('all at target is the ticket’s target: no plan sent, all the shares at it', () => {
  assertEquals(isPlainTarget(ALL_AT_TARGET), true);
  assertEquals(specOf(ALL_AT_TARGET), null);
  const tr = tranchesOf(ALL_AT_TARGET, { entry: 1531.15, stop: 1489, qty: 118, target: 1657.6, tick: 0.05 });
  assertEquals(tr.map((t) => [t.price, t.qty, Math.round(t.reward)]), [[1657.6, 118, 14921]]);
  assertEquals(exitWords(ALL_AT_TARGET, tr, 118), { line: 'All at target', hint: 'Sells all 118 sh at target', total: 14921.1 });
  // With a trail beside it: a plan of the preset, the target from the order.
  const trailed = { ...ALL_AT_TARGET, trail: { kind: 'pct' as const, value: 1 } };
  assertEquals(specOf(trailed), { preset: 'allAtTarget', trail: { kind: 'pct', value: 1, afterFirstTarget: false } });
  assertEquals(exitWords(trailed, tr, 118).line, 'All at target · trail 1%');
});

Deno.test('thirds: two targets in R, breakeven, the rest on the rulebook’s trail; shares per tranche', () => {
  const d = draftOfPreset(pick('thirds'), ALL_AT_TARGET, null);
  const tr = tranchesOf(d, { entry: 199, stop: 196, qty: 90, target: null, tick: 0.05 });
  assertEquals(tr.map((t) => [t.n, t.price, t.qty, t.reward]), [[1, 203.5, 30, 135], [2, 208, 30, 270]]);
  assertEquals(exitWords(d, tr, 90), { line: '2 targets · trail EMA−ATR', hint: 'TP1 30 · TP2 30 · 30 sh trail', total: 405 });
  assertEquals(exitWords({ ...d, timeAt: '14:30' }, tr, 90).hint, 'TP1 30 · TP2 30 · 30 sh trail · out 14:30');
  assertEquals(specOf(d), { preset: 'thirds', targets: [{ r: 1.5, pct: 100 / 3 }, { r: 3, pct: 100 / 3 }], breakevenAfterTp1: true, trail: { kind: 'emaAtr', value: 1, ema: 24, afterFirstTarget: true } });
  // Too few shares: merged as the server merges them.
  assertEquals(tranchesOf(d, { entry: 199, stop: 196, qty: 1, target: null, tick: 0.05 }).map((t) => [t.of, t.qty]), [[[0, 1], 1]]);
});

Deno.test('custom: rows typed as price, R or %, added up to six, checked in the server’s words', () => {
  assertEquals(parseAt('1,595.40'), { kind: 'price', value: 1595.4 });
  assertEquals(parseAt('1.5r'), { kind: 'r', value: 1.5 });
  assertEquals(parseAt('+4%'), { kind: 'movePct', value: 4 });
  assertEquals(parseAt('abc'), null);
  let d = draftOfPreset(pick('custom'), ALL_AT_TARGET, 205);
  assertEquals(d.rows, [{ at: { kind: 'price', value: 205 }, pct: 50 }]);
  for (let i = 0; i < 8; i++) d = addRow(d);
  assertEquals(d.rows.length, 6);
  assertEquals(d.rows.map((r) => r.pct), [50, 25, 12.5, 6.25, 3.12, 3.13]);
  assertEquals(d.rows.slice(1).map((r) => r.at), [3, 4, 5, 6, 7].map((value) => ({ kind: 'r', value })));
  // After a price row at 2R: 3R next.
  assertEquals(addRow(draftOfPreset(pick('custom'), ALL_AT_TARGET, 205), 2).rows[1]!.at, { kind: 'r', value: 3 });
  const o = { entry: 199, stop: 196, tick: 0.05, intraday: true };
  assertEquals(draftProblem(d, o), null);
  assertEquals(draftProblem({ ...d, rows: [{ at: { kind: 'r', value: 1 }, pct: 60 }, { at: { kind: 'r', value: 2 }, pct: 50 }] }, o), 'Targets add up to 110% — max 100%');
  assertEquals(draftProblem({ ...d, rows: [{ at: { kind: 'price', value: 195 }, pct: 50 }] }, o), 'Target 1 (195.00) must be above the entry (199.00) for a buy');
  assertEquals(draftProblem({ ...d, rows: [{ at: { kind: 'r', value: 2 }, pct: 50 }, { at: { kind: 'r', value: 1 }, pct: 50 }] }, o), 'Targets must run in order away from the entry: target 2 (202.00) comes before target 1 (205.00)');
  assertEquals(draftProblem({ ...ALL_AT_TARGET, timeAt: '15:20' }, o), 'The time exit (15:20) must be before the 15:15 square-off for an intraday position');
  assertEquals(draftProblem({ ...ALL_AT_TARGET, timeAt: '15:20' }, { ...o, intraday: false }), null);
  // MTF sells in the session too: not at or after the 15:30 close (audit).
  assertEquals(draftProblem({ ...ALL_AT_TARGET, timeAt: '15:30' }, { ...o, intraday: false }), 'The time exit (15:30) must be before the 15:30 close: nothing sells after it');
  assertEquals(draftProblem({ ...ALL_AT_TARGET, timeAt: '20:00' }, { ...o, intraday: false }), 'The time exit (20:00) must be before the 15:30 close: nothing sells after it');
  assertEquals(trailWords({ kind: 'atr', value: 2 }), '2×ATR');
  // Back to all at target keeps a time exit, drops a trail that waited for a first target.
  assertEquals(draftOfPreset(pick('allAtTarget'), { ...draftOfPreset(pick('thirds'), ALL_AT_TARGET, null), timeAt: '14:30' }, 210), { ...ALL_AT_TARGET, timeAt: '14:30' });
});
