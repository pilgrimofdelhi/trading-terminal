/// <reference lib="deno.ns" />
/// <reference lib="dom" />
import { assert, assertEquals } from 'jsr:@std/assert@1';
import {
  effectiveRisk,
  fromUnit,
  parseRisk,
  parseStop,
  parseTargetR,
  pctAlong,
  priceRange,
  priceText,
  priceTicks,
  R_RANGE,
  regimeQty,
  riskRange,
  riskRs,
  riskText,
  rOf,
  sharePcts,
  sliderKey,
  snap,
  splitLots,
  stopAt,
  stopDistance,
  stopRange,
  stopText,
  stopTicks,
  tiltWeights,
  tiltWords,
  toUnit,
  vsLastWords,
} from './ticket-sliders.ts';
import { scaledQty } from './regime.ts';
import { sizeOf, rTarget } from './ticket-flow.ts';
import { draftLadder, entrySpecOf, exitsOf, gapQty, isExits, isLadder, ladderOf, rangeQty, riskEach, SINGLE, tiltedQtys } from './ladder.ts';

Deno.test('snap and keys: steps from the minimum, clamped; arrows, Shift ×5, PageUp/Down ×10, Home/End', () => {
  const r = { min: 0.1, max: 2, step: 0.05 };
  assertEquals(snap(0.52, r), 0.5);
  assertEquals(snap(0.53, r), 0.55);
  assertEquals(snap(5, r), 2);
  assertEquals(snap(-1, r), 0.1);
  assertEquals(sliderKey('ArrowRight', false, 0.5, r), 0.55);
  assertEquals(sliderKey('ArrowUp', true, 0.5, r), 0.75);
  assertEquals(sliderKey('ArrowLeft', true, 0.5, r), 0.25);
  assertEquals(sliderKey('ArrowDown', false, 0.1, r), 0.1, 'not below the minimum');
  assertEquals(sliderKey('PageUp', false, 0.5, r), 1);
  assertEquals(sliderKey('PageDown', false, 0.5, r), 0.1);
  assertEquals(sliderKey('Home', false, 0.5, r), 0.1);
  assertEquals(sliderKey('End', false, 0.5, r), 2);
  assertEquals(sliderKey('a', false, 0.5, r), null);
  assertEquals(Math.round(pctAlong(1.05, r) * 1e6) / 1e6, 50);
});

Deno.test('tick snapping: a price slider steps on the tick around the last price', () => {
  const r = priceRange(1510.05, 0.05);
  assertEquals(r, { min: 1434.5, max: 1585.6, step: 0.05 });
  assertEquals(snap(1500.03, r), 1500.05);
  assertEquals(snap(1500.02, r), 1500);
  const b = priceRange(1510.05, 0.05, 5, true);
  assertEquals(b.min, 1510.05, 'a breakout from the last price up');
  assertEquals(priceTicks(1000, priceRange(1000)).map((t) => t.label), ['−2%', '−1%', 'LTP', '+1%', '+2%']);
  assertEquals(priceTicks(1000, priceRange(1000, 0.05, 5, true)).map((t) => t.label), ['LTP', '+1%', '+2%']);
  assertEquals(vsLastWords(1505, 1510), '0.33% under the last price');
  assertEquals(vsLastWords(1510, 1510), 'at the last price');
  assertEquals(priceText('Limit price', 1505, 1510), 'Limit price ₹1,505.00, 0.33 percent under the last price');
});

Deno.test('risk ↔ quantity ↔ stop: the risk slider, its rupees, and the shares it sizes', () => {
  assertEquals(riskRange(0.5), { min: 0.1, max: 2, step: 0.05 });
  assertEquals(riskRange(3.2).max, 3.5, 'grows to the account setting');
  assertEquals(riskRs(0.5, 10_00_000), 5000);
  // 0.5% of ₹10L = ₹5,000; a ₹50 stop: 100 shares; a ₹40 stop: 125.
  const at = (stop: number) => sizeOf('pct', 0.5, { side: 'buy', entry: 1500, stop, capital: 10_00_000 }).qty;
  assertEquals(at(1450), 100);
  assertEquals(at(1460), 125);
  // The quantity's risk back: qty × the stop's distance.
  assertEquals(100 * stopDistance('buy', 1500, 1450)!, riskRs(0.5, 10_00_000));
  assertEquals(stopDistance('buy', 1500, 1510), null, 'a buy’s stop above the entry');
  assertEquals(stopDistance('sell', 1500, 1510), 10);
  assertEquals(parseRisk('0.75', 10_00_000), 0.75);
  assertEquals(parseRisk('1%', 10_00_000), 1);
  assertEquals(parseRisk('₹5,000', 10_00_000), 0.5);
  assertEquals(parseRisk('7500', 10_00_000), 0.75, '50 and up is rupees');
  assertEquals(parseRisk('x', 10_00_000), null);
  assertEquals(riskText(0.5, 4974), 'Risk 0.5 percent, ₹4,974');
});

Deno.test('σ units: a stop distance in %, ₹ and normal moves, and back; the stop on the tick, outward', () => {
  const entry = 1500;
  const sigma = 2; // a normal day: ₹30
  assertEquals(toUnit(45, 'rs', entry, sigma), 45);
  assertEquals(toUnit(45, 'pct', entry, sigma), 3);
  assertEquals(toUnit(45, 'sigma', entry, sigma), 1.5);
  assertEquals(toUnit(45, 'sigma', entry, null), null, 'no forecast, no × move');
  assertEquals(fromUnit(1.5, 'sigma', entry, sigma), 45);
  assertEquals(fromUnit(3, 'pct', entry, sigma), 45);
  for (const u of ['pct', 'rs', 'sigma'] as const) assertEquals(Math.round(fromUnit(toUnit(37.5, u, entry, sigma)!, u, entry, sigma)! * 1e6) / 1e6, 37.5);
  assertEquals(stopAt('buy', 1510.05, 47.57), 1462.45, 'a buy’s stop down to the tick');
  assertEquals(stopAt('sell', 1510.05, 47.57), 1557.65, 'a sell’s up');
  assertEquals(stopTicks('sigma', stopRange('sigma', entry, sigma)).map((t) => t.label), ['1×', '1.5×', '2×', '3×']);
  assertEquals(stopTicks('pct', stopRange('pct', entry, 2)).map((t) => t.label), ['2%', '4%', '6%', '8%'], 'four normal moves of 2%: 8% wide');
  assert(stopTicks('rs', stopRange('rs', entry, 2)).length <= 5);
  assertEquals(stopRange('pct', entry, null, 0.05, 9).max, 10.8, 'stretched to a farther stop');
  // The box: a value in the unit, or a price on the stop's side.
  const o = { side: 'buy' as const, entry: 1500, unit: 'pct' as const, sigmaPct: 2, tick: 0.05, max: 8 };
  assertEquals(parseStop('2', o), 1470);
  assertEquals(parseStop('1462', o), 1462, 'a price typed in the % box');
  assertEquals(parseStop('1.5', { ...o, unit: 'sigma' }), 1455);
  assertEquals(parseStop('1600', o), null, 'above a buy’s entry: neither');
  assertEquals(stopText(1.5, 'sigma', 1461.55), 'Stop 1.5 times a normal day’s move, at ₹1,461.55');
});

Deno.test('R-multiple targets: the price for an R and the R of a price, the box read as R or a price', () => {
  assertEquals(rTarget('buy', 1500, 1450, 2), 1600);
  assertEquals(rOf('buy', 1500, 1450, 1600), 2);
  assertEquals(rOf('sell', 1500, 1550, 1400), 2);
  assertEquals(rOf('buy', 1500, 1450, 1490), null);
  assertEquals(parseTargetR('2.5', { side: 'buy', entry: 1500, stop: 1450 }), 2.5);
  assertEquals(parseTargetR('2r', { side: 'buy', entry: 1500, stop: 1450 }), 2);
  assertEquals(parseTargetR('1650', { side: 'buy', entry: 1500, stop: 1450 }), 3, 'a price over the entry: its R');
  assertEquals(R_RANGE, { min: 0.5, max: 5, step: 0.1 });
});

Deno.test('leg allocation: the split sums to the lots and the percents to 100, at least a lot each', () => {
  for (const n of [2, 3, 7, 10, 20]) {
    for (const tilt of [-1, -0.4, 0, 0.3, 1]) {
      const w = tiltWeights(n, tilt);
      assert(w.every((x) => x > 0), 'never a leg of no weight');
      for (const lots of [n, n + 1, 3 * n + 2, 97]) {
        const got = splitLots(lots, w);
        assertEquals(got.reduce((a, b) => a + b, 0), lots);
        assert(got.every((g) => g >= 1));
        assertEquals(sharePcts(got).reduce((a, b) => a + b, 0), 100);
      }
    }
  }
  assertEquals(splitLots(10, tiltWeights(5, 0)), [2, 2, 2, 2, 2]);
  const lower = splitLots(30, tiltWeights(5, 1));
  assert(lower[4]! > lower[0]!, 'more at the bottom');
  assertEquals(splitLots(2, [1, 1, 1]), [0, 0, 0], 'fewer lots than legs');
  assertEquals(sharePcts([1, 1, 1]), [34, 33, 33]);
  assertEquals(tiltWords(0), 'even');
  assertEquals(tiltWords(0.6), 'more at the bottom (lower prices)');
  assertEquals(tiltWords(-0.2), 'a little more at the top');
});

Deno.test('leg allocation in the ladder: a tilted gap ladder sends its split, sized within the risk; a range sends its legs’ shares', () => {
  const gap = { ...SINGLE, mode: 'ladder' as const, input: 'gap' as const, start: 1000, gap: 1, gapUnit: 'pct' as const, rungs: 4, rungQty: 10, tilt: 1 };
  const l = draftLadder(gap, 0);
  assert(isLadder(l));
  assertEquals(l.rungs.reduce((a, r) => a + r.qty, 0), 40, 'the legs’ shares in all: each × legs');
  assert(l.rungs[3]!.qty > l.rungs[0]!.qty);
  assertEquals(tiltedQtys(10, 4, 1), l.rungs.map((r) => r.qty));
  const spec = entrySpecOf(gap);
  assertEquals(spec && 'qtys' in spec ? spec.qtys : null, l.rungs.map((r) => r.qty));
  // Sized by risk: the split's loss, every leg stopped, within the budget.
  const each = gapQty(5000, gap);
  const sized = draftLadder({ ...gap, rungQty: each }, 0);
  assert(isLadder(sized));
  const ex = exitsOf(sized, { mode: 'pct', value: 1 }, null, 0.05);
  assert(isExits(ex) && riskEach(sized, ex) <= 5000);
  const more = draftLadder({ ...gap, rungQty: each + 1 }, 0);
  assert(isLadder(more));
  const ex2 = exitsOf(more, { mode: 'pct', value: 1 }, null, 0.05);
  assert(isExits(ex2) && riskEach(more, ex2) > 5000 - 400, 'near the most the budget allows');
  // A range tilted: its ends and each leg's shares, as ladderOf splits them.
  const range = { ...SINGLE, mode: 'ladder' as const, input: 'range' as const, from: 1000, to: 960, rungs: 5, tilt: -0.5 };
  const want = ladderOf(1000, 960, 5, 100, 'equal', 1, 0.05, -0.5);
  assert(isLadder(want));
  assertEquals(entrySpecOf(range, 0.05, 1, 100), { type: 'ladder', from: 1000, to: 960, rungs: 5, distribution: 'equal', qtys: want.rungs.map((r) => r.qty), rungStop: { mode: 'pct', value: 1 } });
  assert(want.rungs[0]!.qty > want.rungs[4]!.qty, 'more at the top');
  assert(rangeQty(3000, range) > 0);
  // Even: as before (the server splits by its distribution).
  assertEquals(entrySpecOf({ ...range, tilt: 0 }, 0.05, 1, 100), { type: 'ladder', from: 1000, to: 960, rungs: 5, distribution: 'equal', rungStop: { mode: 'pct', value: 1 } });
});

Deno.test('regime scaling: the ticket’s shares are the Trade Plan helper’s, and the risk it shows', () => {
  for (const [q, m] of [[118, 0.6], [103, 0.3], [1, 0.3], [50, 1], [7, 0.5]] as const) {
    assertEquals(regimeQty(q, m), m < 1 ? scaledQty(q, m) : q);
  }
  assertEquals(regimeQty(118, null), 118, 'no regime: unchanged');
  assertEquals(regimeQty(118, 0.6), 70);
  assertEquals(effectiveRisk(0.5, 0.6), 0.3);
  assertEquals(effectiveRisk(0.5, 1.4), 0.5, 'never above the risk asked');
});
