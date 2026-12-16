/// <reference lib="deno.ns" />
/// <reference lib="dom" />
import { assertEquals } from 'jsr:@std/assert@1';
import {
  breakoutLimit,
  defaultBuffer,
  draftLadder,
  type EntryDraft,
  entryGoLabel,
  entryProblem,
  entrySentence,
  entrySpecOf,
  exitsOf,
  fromLevels,
  gapPrices,
  gapQty,
  isExits,
  isLadder,
  ladderAround,
  ladderLine,
  ladderOf,
  ladderQty,
  ladderRisk,
  ladderWords,
  type LadderPlan,
  levelAbove,
  rangeQty,
  rewardEach,
  riskEach,
  type RungExit,
  SINGLE,
} from './ladder.ts';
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
  assertEquals(isLadder(ladderOf(100, 90, 21, 100, 'equal')), false);
  assertEquals(isLadder(ladderOf(100, 90, 20, 100, 'equal')), true);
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
  assertEquals(entrySpecOf({ ...SINGLE, mode: 'ladder', input: 'range', from: 195, to: 199, rungs: 5 }), { type: 'ladder', from: 199, to: 195, rungs: 5, distribution: 'equal', rungStop: { mode: 'pct', value: 1 } });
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
  // It buys at or above the level: the stop-loss goes under the level (audit).
  assertEquals(entryProblem(bo, { ...o, stop: 200.5 }), 'The stop-loss (200.50) must be below the breakout level (200.00): the buy fills at or above the level');
  assertEquals(entryProblem({ ...bo, on: 'close5m' }, { ...o, stop: 200 }), 'The stop-loss (200.00) must be below the breakout level (200.00): the buy fills at or above the level');
  assertEquals(entryProblem(bo, { ...o, stop: 199.5 }), null);
  // A ladder: each rung's own stop and target, from its own buy.
  const lad: EntryDraft = { ...SINGLE, mode: 'ladder', input: 'range', from: 199, to: 195, rungs: 5 };
  assertEquals(entryProblem(lad, o), null);
  assertEquals(entryProblem({ ...lad, stopMode: 'same', stopValue: 196 }, o), 'Rung 4’s stop (196.00) must be below its buy (196.00)');
  assertEquals(entryProblem({ ...lad, targetMode: 'same', targetValue: 198 }, o), 'Rung 1’s target (198.00) must be above its buy (199.00)');
  assertEquals(entryProblem({ ...lad, targetMode: 'pct', targetValue: null }, o), 'Enter each rung’s target, or pick no target');
  assertEquals(entryProblem({ ...lad, stopValue: null }, o), 'Enter each rung’s stop-loss');
  assertEquals(entryProblem(lad, { ...o, product: 'delivery' }), 'A ladder needs MIS or MTF, with a stop-loss');
  assertEquals(entryProblem(lad, { ...o, side: 'sell' }), 'Breakouts and ladders are paper buys');
  const gap: EntryDraft = { ...SINGLE, mode: 'ladder', start: 199, gap: 0.5, rungs: 4, rungQty: null };
  assertEquals(entryProblem(gap, o), 'Enter the shares per rung');
  assertEquals(entryProblem({ ...gap, rungQty: 10 }, o), null);
  assertEquals(entryProblem({ ...gap, rungQty: 10, start: null }, o), 'A ladder needs its start price');
  // A rung at or over the last price buys now, at about the last price: its stop goes under that too (audit, as the server).
  const over: EntryDraft = { ...gap, start: 205, gap: 1, gapUnit: 'rs', rungs: 2, rungQty: 10 };
  assertEquals(entryProblem(over, { ...o, last: 200, qty: 20 }), 'Rung 1 (205.00) is at or above the last price (200.00), so it buys now at about 200.00: its stop (202.95) must be below that');
  assertEquals(entryProblem({ ...over, stopValue: 3 }, { ...o, last: 200, qty: 20 }), null);
  assertEquals(problemField('Rung 1 (205.00) is at or above the last price (200.00), so it buys now at about 200.00: its stop (202.95) must be below that'), 'stopLoss');
  // Each shown under its own field.
  assertEquals(problemField('Enter the breakout level'), 'price');
  assertEquals(problemField('The buffer must be from 0 to 2% of the level'), 'price');
  assertEquals(problemField('The stop-loss must be below the ladder’s lowest buy (195.00)'), 'stopLoss');
  assertEquals(problemField('The target must be above the ladder’s top buy (199.00)'), 'target');
  assertEquals(problemField('A ladder needs at least 2 lots (2 shares)'), 'price');
  assertEquals(problemField('Rung 5’s stop (196.00) must be below its buy (195.00)'), 'stopLoss');
  assertEquals(problemField('Rung 1’s target (198.00) must be above its buy (199.00)'), 'target');
  assertEquals(problemField('Enter the shares per rung'), 'qty');
  assertEquals(problemField('The gap is under a tick: every rung is the same price'), 'price');
});

Deno.test('the button and the review say the whole entry', () => {
  const l = ladderOf(1520, 1480, 5, 100, 'equal') as LadderPlan;
  const lad: EntryDraft = { ...SINGLE, mode: 'ladder', input: 'range', from: 1520, to: 1480, rungs: 5 };
  assertEquals(entryGoLabel(lad, 100, 'MACPOWER', l), 'Buy 100 MACPOWER · 5-rung ladder');
  assertEquals(entryGoLabel({ ...SINGLE, mode: 'breakout', level: 1520 }, 118, 'MACPOWER', null), 'Buy 118 MACPOWER · above ₹1,520.00');
  assertEquals(
    entrySentence({ ...lad, targetMode: 'pct', targetValue: 2 }, { qty: 100, symbol: 'MACPOWER', product: 'intraday', stop: null, target: null, l }),
    'Buy 100 MACPOWER in 5 independent limit buys ₹1,520.00 → ₹1,480.00 (equal) · Intraday · today · each rung’s own stop-loss 1% under its buy · its own target 2% over its buy',
  );
  const g = draftLadder({ ...SINGLE, mode: 'ladder', start: 1500, gap: 0.1, rungs: 10, rungQty: 50, stopMode: 'rs', stopValue: 7.5 }, 0) as LadderPlan;
  assertEquals(
    entrySentence({ ...SINGLE, mode: 'ladder', start: 1500, gap: 0.1, rungs: 10, rungQty: 50, stopMode: 'rs', stopValue: 7.5 }, { qty: 500, symbol: 'X', product: 'mtf', stop: null, target: null, l: g }),
    'Buy 500 X in 10 independent limit buys ₹1,500.00 → ₹1,486.50 (0.1% apart) · MTF · today · each rung’s own stop-loss ₹7.50 under its buy · no target',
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

// ---------------------------------------------------------------- independent rungs: the gap input, each rung's stop and target

// The same numbers as crates/engine ladder.rs's tests: the ticket shows what the server places.
Deno.test('a gap ladder goes down from the start on the tick, as the server', () => {
  const p = (r: ReturnType<typeof gapPrices>) => ('prices' in r ? r.prices : r.error);
  assertEquals(p(gapPrices(1500, 0.1, 'pct', 10)), [1500, 1498.5, 1497, 1495.5, 1494, 1492.5, 1491, 1489.5, 1488, 1486.5]);
  assertEquals(p(gapPrices(211.35, 0.13, 'pct', 4)), [211.35, 211.1, 210.8, 210.55]);
  assertEquals(p(gapPrices(100, 0.5, 'rs', 3)), [100, 99.5, 99]);
  assertEquals(p(gapPrices(500, 0.05, 'pct', 20)).length, 20);
  assertEquals(p(gapPrices(500, 0.05, 'pct', 21)), 'A ladder has 2 to 20 rungs');
  // Closer than a tick: merged, with the server's warning.
  const m = gapPrices(100, 0.01, 'pct', 10);
  assertEquals(m, { prices: [100, 99.95, 99.9], warnings: ['Rungs closer than a tick merged: 3 rungs'] });
  assertEquals(p(gapPrices(100, 0.01, 'pct', 2)), 'The gap is under a tick: every rung is the same price');
  assertEquals(p(gapPrices(100, 60, 'pct', 3)), 'The gap is too wide: the lowest rung would be at or under zero');
  assertEquals(p(gapPrices(100, 0, 'pct', 3)), 'The gap between rungs must be above zero');
  assertEquals(pq(fromLevels([{ price: 99, qty: 10 }, { price: 100.02, qty: 20 }])), [[100, 20], [99, 10]]);
  assertEquals(pq(fromLevels([{ price: 100, qty: 10 }, { price: 100.01, qty: 10 }])), 'Two rungs are at the same price');
});

Deno.test('each rung’s stop and target come from its own buy, as the server', () => {
  const l = draftLadder({ ...SINGLE, mode: 'ladder', start: 1500, gap: 0.1, rungs: 3, rungQty: 50 }, 0) as LadderPlan;
  const e = exitsOf(l, { mode: 'pct', value: 0.5 }, { mode: 'pct', value: 1 }) as RungExit[];
  assertEquals(e.map((x) => x.stop), [1492.5, 1491, 1489.5]);
  assertEquals(e.map((x) => x.target), [1515, 1513.5, 1512]);
  assertEquals(riskEach(l, e), 50 * 7.5 * 3);
  assertEquals(rewardEach(l, e), 50 * (15 + 15 + 15));
  assertEquals((exitsOf(l, { mode: 'rs', value: 3 }, null) as RungExit[]).map((x) => x.stop), [1497, 1495.5, 1494]);
  assertEquals(exitsOf(l, { mode: 'same', value: 1497 }, null), { error: 'Rung 3’s stop (1497.00) must be below its buy (1497.00)' });
  assertEquals(isExits(exitsOf(l, { mode: 'pct', value: 0 }, null)), false);
  // The preview line the owner asked for.
  const ten = draftLadder({ ...SINGLE, mode: 'ladder', start: 1500, gap: 0.1, rungs: 10, rungQty: 50 }, 0) as LadderPlan;
  const ex = exitsOf(ten, { mode: 'rs', value: 7.5 }, null) as RungExit[];
  assertEquals(ladderLine(ten, { ...SINGLE, mode: 'ladder', start: 1500, gap: 0.1, rungs: 10 }, ex), '10 buys ₹1,500 → ₹1,486.50 · 0.1% apart · 500 sh · risk ₹3,750');
});

Deno.test('same qty on or off: the list of rungs, and what is sent', () => {
  const d: EntryDraft = { ...SINGLE, mode: 'ladder', start: 199, gap: 1, gapUnit: 'rs', rungs: 3, rungQty: 10 };
  assertEquals(entrySpecOf(d), { type: 'ladder', start: 199, gap: 1, gapUnit: 'rs', count: 3, qtys: [10, 10, 10], rungStop: { mode: 'pct', value: 1 } });
  // Off: the shares rung by rung (from the one quantity); a price edited sends the rungs as listed.
  const off: EntryDraft = { ...d, sameQty: false, edits: [undefined as never, { qty: 30 }] };
  assertEquals(pq(draftLadder(off, 0)), [[199, 10], [198, 30], [197, 10]]);
  assertEquals(entrySpecOf({ ...off, targetMode: 'rs', targetValue: 2 }), { type: 'ladder', start: 199, gap: 1, gapUnit: 'rs', count: 3, qtys: [10, 30, 10], rungStop: { mode: 'pct', value: 1 }, rungTarget: { mode: 'rs', value: 2 } });
  const moved: EntryDraft = { ...off, edits: [{}, { qty: 30 }, { price: 195 }] };
  assertEquals(entrySpecOf(moved), { type: 'ladder', levels: [{ price: 199, qty: 10 }, { price: 198, qty: 30 }, { price: 195, qty: 10 }], rungStop: { mode: 'pct', value: 1 } });
  // On again, the edits are not used.
  assertEquals(pq(draftLadder({ ...moved, sameQty: true }, 0)), [[199, 10], [198, 10], [197, 10]]);
  assertEquals(pq(draftLadder({ ...d, rungQty: null }, 0)), 'Enter the shares per rung');
});

Deno.test('sized by risk: the shares per rung every rung filled and stopped out at its own stop', () => {
  const d: EntryDraft = { ...SINGLE, mode: 'ladder', start: 1500, gap: 0.1, rungs: 10, stopMode: 'rs', stopValue: 7.5 };
  // ₹7.50 a share on every rung: ₹3,750 is 50 a rung.
  assertEquals(gapQty(3750, d), 50);
  assertEquals(gapQty(3749, d), 49);
  assertEquals(gapQty(3750, d, { lot: 25 }), 50);
  assertEquals(gapQty(3750, d, { maxNotional: 1493.25 * 10 * 20 }), 20);
  assertEquals(gapQty(3750, { ...d, stopValue: null }), 0);
  const r: EntryDraft = { ...SINGLE, mode: 'ladder', input: 'range', from: 1520, to: 1480, rungs: 5, stopMode: 'same', stopValue: 1470 };
  assertEquals(rangeQty(3000, r), 100);
});
