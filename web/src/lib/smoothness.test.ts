import { assert, assertEquals } from 'jsr:@std/assert';
import type { Health } from './holdings.ts';
import { measure, type SmoothWasm } from './smooth-bars.ts';
import { facts, smoothFact } from './stock-info.ts';
import { keeps, OFF, readFilter, type Smoothness, smoothText, smoothTip, smoothTone } from './smoothness.ts';

const DAY = 86_400_000;
const of = (over: Partial<Smoothness> = {}): Smoothness => ({ score: 72, word: 'Smooth', way: 'rising', straight: 95, swings: 57, depth: 81, since: Date.UTC(2026, 2, 12), moved: 83.4, count: 3, deep: 9.7, rest: 15, from: Date.UTC(2025, 11, 24), bars: 250, stuck: 0, ...over });
const fresh = of({ score: null, word: 'Too new', way: 'sideways', bars: 60 });

Deno.test('the word, the number, the timeframe, and where it went when that is not up', () => {
  assertEquals(smoothText(of()), 'Smooth · 72 · D');
  assertEquals(smoothText(of({ way: 'falling' }), '1w'), 'Smooth, falling · 72 · W');
  assertEquals(smoothText(of(), '5m'), 'Smooth · 72 · 5m');
  assertEquals(smoothText(of({ score: null, word: 'Too few bars' }), '1w'), '— · too few bars · W');
  assertEquals([smoothTone(of()), smoothTone(of({ way: 'falling' })), smoothTone(of({ word: 'Choppy' })), smoothTone(fresh), smoothTone(null)], ['up', undefined, 'down', undefined, undefined], 'a smooth fall is not green');
});

Deno.test('the tooltip tells the move, its swings and how far back it read', () => {
  const tip = smoothTip(of());
  for (const part of ['on the daily chart', 'Up 83% since its low on 12 Mar 2026', '3 swings against the move, typically 9.7% deep', 'Straightness 95', 'Swings 57', 'Depth 81', '250 bars since 24 Dec 2025', 'before the current move carry 15% weight']) assert(tip.includes(part), part);
  assert(!tip.includes('could not be traded') && smoothTip(of({ stuck: 28 })).includes('could not be traded in 28%'));
  const fell = smoothTip(of({ way: 'falling', moved: -8, count: 1 }), '1h', () => 'then', true);
  for (const part of ['on the 1h chart', 'Down 8.0% since its high on then', '1 bounce against the move, 9.7% high', 'overnight gap']) assert(fell.includes(part), part);
  assert(smoothTip(of({ rest: 80, moved: -3 })).includes('Down 3.0% since 12 Mar 2026') && smoothTip(of({ count: 0 })).includes('no real swing'));
  assert(smoothTip(fresh).includes('only 60 bars'));
});

Deno.test('the info box has the row after ATR: the stock’s days, or the chart’s own', () => {
  const h = { market: 'index:X_NS', close: 200, change: 1, sma200: null, high52: 210, low52: 100, atr: 6, rs: null, template: false, vol_ratio: null, adr: 3, smooth: of() } as unknown as Health;
  assertEquals(facts(h).map((f) => f.label), ['ADR', 'ATR', 'Smoothness', '52w high', '52w low']);
  assertEquals(facts(h, false, smoothFact(of({ score: 31, word: 'Choppy' }), '5m')).find((f) => f.label === 'Smoothness')!.value, 'Choppy · 31 · 5m');
  assert(![facts({ ...h, smooth: undefined }), facts(h, false, null)].flat().some((f) => f.label === 'Smoothness'));
});

Deno.test('the filter is off until asked for, then keeps smooth risers alone', () => {
  assert([of({ word: 'Very choppy', score: 3 }), of({ way: 'falling' }), fresh, undefined].every((s) => keeps(OFF, s)));
  const hide = { ...OFF, hide: true };
  assertEquals([of(), of({ word: 'Average', score: 45 }), fresh, undefined].map((s) => keeps(hide, s)), [true, true, true, true]);
  assertEquals([of({ word: 'Choppy', score: 44 }), of({ way: 'falling' }), of({ way: 'sideways' }), of({ word: 'Hard to trade' }), { ...fresh, word: 'Rarely traded' }].map((s) => keeps(hide, s)), [false, false, false, false, false]);
  assertEquals([of(), of({ score: 59 }), fresh, of({ word: 'Hard to trade', score: 70 })].map((s) => keeps({ ...OFF, min: 60 }, s)), [true, false, false, false], 'no figure is not enough of one');
  for (const raw of [null, 'x', { hide: 1, min: 'a', min6: 60, six: true }]) assertEquals(readFilter(raw), OFF, 'the six months, once here, are gone');
});

Deno.test('a chart’s bars measured by the module: any timeframe, and no bar after those given', async () => {
  const { instance } = await WebAssembly.instantiate(await Deno.readFile(new URL('../wasm/smooth/smooth.wasm', import.meta.url)), {});
  const x = instance.exports as unknown as SmoothWasm;
  const bars = (n: number, barMs: number) => {
    const close = Float64Array.from({ length: n }, (_, i) => 100 * Math.exp(0.004 * i + 0.01 * Math.sin(i * 1.7)));
    const open = Float64Array.from({ length: n }, (_, i) => close[Math.max(0, i - 1)]!);
    const time = Float64Array.from({ length: n }, (_, i) => Date.UTC(2020, 0, 6) + i * barMs);
    return { barMs, time, open, close, high: Float64Array.from(close, (c, i) => Math.max(c, open[i]!) * 1.01), low: Float64Array.from(close, (c, i) => Math.min(c, open[i]!) * 0.99), volume: new Float64Array(n).fill(1000) };
  };
  for (const [barMs, read] of [[300_000, 750], [3_600_000, 400], [DAY, 250], [7 * DAY, 156]] as const) {
    const s = measure(x, bars(1500, barMs))!;
    assertEquals([s.word, s.way, s.bars, s.count], ['Very smooth', 'rising', read, 0], `${barMs}`);
    assertEquals(s.from, Date.UTC(2020, 0, 6) + (1500 - read) * barMs);
  }
  // A replay hands over the bars up to its cursor: the same as if the rest had never been.
  const all = bars(900, DAY);
  const cut = Object.fromEntries(Object.entries(all).map(([k, v]) => [k, typeof v === 'number' ? v : v.subarray(0, 600)])) as typeof all;
  const was = measure(x, cut)!;
  all.close.fill(1, 600);
  assertEquals(measure(x, cut), was);
  assertEquals(measure(x, bars(30, 7 * DAY))!.word, 'Too few bars');
  assertEquals(measure(x, bars(0, DAY)), null);
});
