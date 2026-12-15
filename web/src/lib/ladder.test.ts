/// <reference lib="deno.ns" />
/// <reference lib="dom" />
import { assertEquals } from 'jsr:@std/assert@1';
import { breakoutLimit, defaultBuffer, ladderAround, levelAbove, entryGoLabel, entryProblem, entrySentence, entrySpecOf, isLadder, ladderOf, ladderQty, ladderRisk, ladderWords, type LadderPlan, SINGLE } from './ladder.ts';
import { problemField } from './ticket-flow.ts';

const pq = (l: ReturnType<typeof ladderOf>) => (isLadder(l) ? l.rungs.map((r) => [r.price, r.qty]) : l.error);

// The same cases as crates/engine ladder.rs: the ticket shows what the server places.
Deno.test('equal rungs are evenly spaced with the same shares, top first', () => {
  const l = ladderOf(1520, 1480, 5, 100, 'equal');
  assertEquals(pq(l), [[1520, 20], [1510, 20], [1500, 20], [1490, 20], [1480, 20]]);
  assertEquals(pq(ladderOf(1480, 1520, 5, 100, 'equal')), pq(l));
  assertEquals((l as LadderPlan).avg, 1500);
  assertEquals(ladderRisk(l as LadderPlan, 1470), 3000);
  assertEquals(ladderWords(l as LadderPlan), '5 buys ₹1,520–1,480 · avg ₹1,500 · 100 sh');
});

Deno.test('the rounding goes to the better prices; weighted puts more lower', () => {
  assertEquals(pq(ladderOf(1520, 1480, 3, 10, 'equal')), [[1520, 3], [1500, 3], [1480, 4]]);
  assertEquals(pq(ladderOf(110, 100, 4, 100, 'weighted')), [[110, 11], [106.65, 20], [103.35, 30], [100, 39]]);
  assertEquals(pq(ladderOf(199, 195, 5, 50, 'weighted')), [[199, 4], [198, 7], [197, 10], [196, 13], [195, 16]]);
});

Deno.test('whole lots, at least one a rung: merged when too few, refused when fewer than two', () => {
  const l = ladderOf(200, 190, 4, 75, 'equal', 25);
  assertEquals(pq(l), [[200, 25], [195, 25], [190, 25]]);
  assertEquals((l as LadderPlan).warnings, ['Too few shares for 4 rungs: 3 rungs of 25']);
  assertEquals(pq(ladderOf(200, 190, 4, 1, 'equal')), 'A ladder needs at least 2 lots (2 shares)');
  assertEquals(pq(ladderOf(200, 190, 4, 30, 'equal', 25)), 'The quantity must be whole lots of 25');
  const close = ladderOf(100.1, 100, 5, 10, 'equal');
  assertEquals(pq(close), [[100.1, 3], [100.05, 3], [100, 4]]);
  assertEquals((close as LadderPlan).warnings, ['The prices are 2 ticks apart: 3 rungs']);
  assertEquals(isLadder(ladderOf(100, 100, 3, 10, 'equal')), false);
  assertEquals(isLadder(ladderOf(100, 90, 11, 100, 'equal')), false);
});

Deno.test('sized by risk on the ladder: every rung filled loses at most the budget', () => {
  // ₹3,000 at a 1,470 stop over 1,520…1,480: the average 1,500 risks 30 a share → 100.
  assertEquals(ladderQty(3000, { from: 1520, to: 1480, rungs: 5, dist: 'equal', stop: 1470 }), 100);
  // Weighted toward the lower prices: more shares for the same rupees.
  const w = ladderQty(3000, { from: 1520, to: 1480, rungs: 5, dist: 'weighted', stop: 1470 });
  const l = ladderOf(1520, 1480, 5, w, 'weighted') as LadderPlan;
  assertEquals(w > 100 && ladderRisk(l, 1470) <= 3000, true);
  assertEquals(ladderRisk(ladderOf(1520, 1480, 5, w + 1, 'weighted') as LadderPlan, 1470) > 3000, true);
  // Lots, a cap, and a stop inside the ladder.
  assertEquals(ladderQty(3000, { from: 1520, to: 1480, rungs: 5, dist: 'equal', stop: 1470, lot: 25 }) % 25, 0);
  assertEquals(ladderQty(3000, { from: 1520, to: 1480, rungs: 5, dist: 'equal', stop: 1470, maxQty: 40 }), 40);
  assertEquals(ladderQty(3000, { from: 1520, to: 1480, rungs: 5, dist: 'equal', stop: 1490 }), 0);
});

Deno.test('a breakout buys up to the buffer over its level', () => {
  assertEquals(defaultBuffer(1520), 1.55);
  assertEquals(defaultBuffer(100), 0.15);
  assertEquals(breakoutLimit({ level: 1520, buffer: null }), 1521.55);
  assertEquals(breakoutLimit({ level: 200, buffer: 0.5 }), 200.5);
  assertEquals(breakoutLimit({ level: null, buffer: 1 }), null);
  const d = { ...SINGLE, mode: 'breakout' as const, level: 200, buffer: 0.5 };
  assertEquals(entrySpecOf(d), { type: 'breakout', level: 200, buffer: 0.5, on: 'touch', validity: 'day' });
  assertEquals(entrySpecOf({ ...SINGLE, mode: 'ladder', from: 195, to: 199 }), { type: 'ladder', from: 199, to: 195, rungs: 5, distribution: 'equal' });
  assertEquals(entrySpecOf(SINGLE), null);
});

Deno.test('entry problems in plain words, under the entry, the stop or the target', () => {
  const o = { last: 199, stop: 196, target: null, product: 'intraday', qty: 30, side: 'buy' as const, paper: true };
  const bo = { ...SINGLE, mode: 'breakout' as const, level: 200 };
  assertEquals(entryProblem(bo, o), null);
  assertEquals(entryProblem({ ...bo, level: 198 }, o), 'The price is already above the level: buy on a 5-min close, or with a limit');
  assertEquals(entryProblem({ ...bo, level: 198, on: 'close5m' }, o), null);
  assertEquals(entryProblem({ ...bo, validity: 'gtc' }, o), 'Until cancelled is for CNC or MTF: an intraday breakout ends with the day');
  assertEquals(entryProblem({ ...bo, buffer: 10 }, o), 'The buffer must be from 0 to 2% of the level');
  assertEquals(entryProblem({ ...bo, level: null }, o), 'Enter the breakout level');
  const lad = { ...SINGLE, mode: 'ladder' as const, from: 199, to: 195 };
  assertEquals(entryProblem(lad, { ...o, stop: 193 }), null);
  assertEquals(entryProblem(lad, o), 'The stop-loss must be below the ladder’s lowest buy (195.00)');
  assertEquals(entryProblem(lad, { ...o, stop: 193, target: 198 }), 'The target must be above the ladder’s top buy (199.00)');
  assertEquals(entryProblem(lad, { ...o, stop: 193, product: 'delivery' }), 'A ladder needs MIS or MTF, with a stop-loss');
  assertEquals(entryProblem(lad, { ...o, stop: 193, side: 'sell' }), 'Breakouts and ladders are paper buys');
  // Each shown under its own field.
  assertEquals(problemField('Enter the breakout level'), 'price');
  assertEquals(problemField('The buffer must be from 0 to 2% of the level'), 'price');
  assertEquals(problemField('The stop-loss must be below the ladder’s lowest buy (195.00)'), 'stopLoss');
  assertEquals(problemField('The target must be above the ladder’s top buy (199.00)'), 'target');
  assertEquals(problemField('A ladder needs at least 2 lots (2 shares)'), 'price');
});

Deno.test('the button and the review say the whole entry', () => {
  const l = ladderOf(1520, 1480, 5, 100, 'equal') as LadderPlan;
  const lad = { ...SINGLE, mode: 'ladder' as const, from: 1520, to: 1480 };
  assertEquals(entryGoLabel(lad, 100, 'MACPOWER', l), 'Buy 100 MACPOWER · 5-rung ladder');
  assertEquals(entryGoLabel({ ...SINGLE, mode: 'breakout', level: 1520 }, 118, 'MACPOWER', null), 'Buy 118 MACPOWER · above ₹1,520.00');
  assertEquals(
    entrySentence(lad, { qty: 100, symbol: 'MACPOWER', product: 'intraday', stop: 1470, target: 1560, l }),
    'Buy 100 MACPOWER in 5 limit buys ₹1,520.00–₹1,480.00 (equal), avg ₹1,500.00 if all fill · Intraday · today · one stop-loss ₹1,470.00 on the shares filled · target ₹1,560.00',
  );
  assertEquals(
    entrySentence({ ...SINGLE, mode: 'breakout', level: 1520, on: 'close5m', validity: 'gtc' }, { qty: 118, symbol: 'MACPOWER', product: 'mtf', stop: 1490, target: null, l: null }),
    'Buy 118 MACPOWER once a 5-min bar closes above ₹1,520.00: then a limit at ₹1,521.55 · MTF · until cancelled · stop-loss ₹1,490.00',
  );
});

Deno.test('a new breakout or ladder starts from the price, on round rupees', () => {
  assertEquals(levelAbove(1510.05), 1518);
  assertEquals(levelAbove(84.3), 84.75);
  assertEquals(ladderAround(1510.05), { from: 1510, to: 1479 });
  assertEquals(ladderAround(84.3), { from: 84.3, to: 82.6 });
});
