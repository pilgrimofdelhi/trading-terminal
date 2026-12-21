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
  assertEquals(parseRisk('7500 rs', 10_00_000), 0.75, 'rupees when marked');
  assertEquals(parseRisk('Rs. 7,500', 10_00_000), 0.75);
  assertEquals(parseRisk('', 10_00_000), null);
  assert(typeof parseRisk('x', 10_00_000) === 'string', 'not a figure: said, not taken');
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
  assert(typeof parseStop('1600', o) === 'string', 'above a buy’s entry: neither, and said');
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

// Review fixes: a typed figure is never guessed into a bigger size or a far-off stop (docs/design/order-ticket.md v8.1).
Deno.test('risk box: a plain figure is a percent; over the slider’s most or under its least it is refused, never clamped', () => {
  const cap = 10_00_000;
  // Was: 7500 read as ₹7,500 (0.75%), and 20 read as 20% and taken, sizing ten times up.
  const big = parseRisk('5000', cap);
  assert(typeof big === 'string' && /over the 2% most/.test(big) && /₹5,000/.test(big), String(big));
  assert(typeof parseRisk('20', cap) === 'string', '20% is over the 2% most');
  assert(typeof parseRisk('2.5%', cap) === 'string');
  assertEquals(parseRisk('2', cap), 2, 'the most itself is taken');
  const r = parseRisk('₹50,000', cap);
  assert(typeof r === 'string' && /5% of capital/.test(r), 'rupees over the most: said in percent, not taken');
  assert(typeof parseRisk('₹50', cap) === 'string', '₹50 is under the 0.1% least: refused, not snapped up to 0.1%');
  assertEquals(parseRisk('3', cap, riskRange(3.2)), 3, 'an account allowing 3.5% takes 3');
  assert(typeof parseRisk('₹5000', 0) === 'string', 'rupees with no capital: refused');
  assert(typeof parseRisk('₹1%', cap) === 'string', 'two marks: refused');
});

Deno.test('stop box: a figure over the slider’s end is not read as a far price; two readings are asked about', () => {
  const o = { side: 'buy' as const, entry: 1500, unit: 'pct' as const, sigmaPct: 2, tick: 0.05 };
  // Was: 6 in the % box (max 5) put a buy's stop at ₹6, ₹1,494 away.
  assertEquals(parseStop('6', o), 1410, '6 is 6%');
  assertEquals(parseStop('6%', o), 1410);
  assertEquals(parseStop('₹1462', o), 1462, 'marked as a price');
  assertEquals(parseStop('1.5x', o), 1455, 'marked as normal moves, in the % box');
  assert(typeof parseStop('40', o) === 'string', '40% is past the 30% farthest; ₹40 is ₹1,460 away: neither');
  assert(typeof parseStop('₹6', o) === 'string', 'a price ₹1,494 away: refused');
  // Rupees: entry ₹1,500 in the ₹ box: 30 is a distance, 1462 a price (no figure can be both there).
  assertEquals(parseStop('30', { ...o, unit: 'rs' }), 1470);
  assertEquals(parseStop('1462', { ...o, unit: 'rs' }), 1462);
  // A ₹20 stock: 18 in the % box could be 18% (₹16.40) or ₹18: asked, not guessed.
  const both = parseStop('18', { ...o, entry: 20 });
  assert(typeof both === 'string' && /₹18/.test(both) && /18%/.test(both), String(both));
  assertEquals(parseStop('18%', { ...o, entry: 20 }), 16.4);
  assertEquals(parseStop('₹18', { ...o, entry: 20 }), 18);
  // A sell's stop above: 1530 a price, 2 a percent; 1470 (under a sell) neither reading as a price.
  const s = { ...o, side: 'sell' as const };
  assertEquals(parseStop('1530', s), 1530);
  assertEquals(parseStop('2', s), 1530);
  assert(typeof parseStop('1470', s) === 'string');
  // No forecast: × refused with words.
  assert(typeof parseStop('1.5×', { ...o, sigmaPct: null }) === 'string');
  assert(typeof parseStop('2', { ...o, entry: null }) === 'string', 'no entry yet');
});

Deno.test('target box: R or a price; a figure that could be both is asked about', () => {
  const b = { side: 'buy' as const, entry: 1500, stop: 1450 };
  assertEquals(parseTargetR('6', b), 6, 'six R (₹6 is under a buy)');
  assertEquals(parseTargetR('₹1650', b), 3);
  // A sell at ₹1,500, stop ₹1,550: 6 was read as a ₹6 target (about 30R).
  const s = { side: 'sell' as const, entry: 1500, stop: 1550 };
  const six = parseTargetR('6', s);
  assert(typeof six === 'string', 'could be 6R or ₹6: asked');
  assertEquals(parseTargetR('6r', s), 6);
  assertEquals(parseTargetR('1400', s), 2);
  assert(typeof parseTargetR('₹1650', { ...b, stop: null }) === 'string', 'a price with no stop: no R');
  assert(typeof parseTargetR('25r', b) === 'string', 'over 20R');
});

Deno.test('price slider: stretched to a price set outside ±5%, so a key steps from it', () => {
  const r = priceRange(1500, 0.05, 5, false, 1200);
  assertEquals(r.min, 1200);
  assertEquals(sliderKey('ArrowRight', false, 1200, r), 1200.05, 'one tick from the limit, not a jump to ₹1,425');
  assertEquals(priceRange(1500, 0.05, 5, false, 1500).min, 1425);
});
