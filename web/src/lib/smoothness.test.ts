import { assert, assertEquals } from 'jsr:@std/assert';
import type { Health } from './holdings.ts';
import { facts } from './stock-info.ts';
import { keeps, OFF, readFilter, type Smoothness, smoothText, smoothTip, smoothTone } from './smoothness.ts';

const of = (over: Partial<Smoothness> = {}): Smoothness => ({ score: 78, word: 'Smooth', way: 'rising', straight: 78, pullback: 73, progress: 80, dip: 5.4, stuck: 0, six: 53, six_word: 'Average', ...over });
const fresh = of({ score: null, word: 'Too new', way: 'sideways', six: null, six_word: null });

Deno.test('the word, the number, and where it went when that is not up', () => {
  assertEquals(smoothText(of()), 'Smooth · 78');
  assertEquals(smoothText(of({ way: 'falling' })), 'Smooth, falling · 78');
  assertEquals(smoothText(fresh), '— · too new');
  assertEquals([smoothTone(of()), smoothTone(of({ way: 'falling' })), smoothTone(of({ word: 'Choppy' })), smoothTone(fresh), smoothTone(null)], ['up', undefined, 'down', undefined, undefined], 'a smooth fall is not green');
});

Deno.test('the tooltip gives the parts and the six months, and says when it could not be traded', () => {
  const tip = smoothTip(of());
  for (const part of ['straightness 78', 'pullbacks 73', '5% under its last high', 'progress 80', 'Last 6 months: Average · 53']) assert(tip.includes(part), part);
  assert(!tip.includes('could not be traded') && smoothTip(of({ stuck: 28 })).includes('could not be traded on 28% of the days'));
  assert(smoothTip(of({ way: 'falling' })).includes('over its last low'));
  assert(smoothTip(fresh).includes('six months'));
});

Deno.test('the info box has the row after ATR, and none from a server that sends none', () => {
  const h = { market: 'index:X_NS', close: 200, change: 1, sma200: null, high52: 210, low52: 100, atr: 6, rs: null, template: false, vol_ratio: null, adr: 3, smooth: of() } as unknown as Health;
  assertEquals(facts(h).map((f) => f.label), ['ADR', 'ATR', 'Smoothness', '52w high', '52w low']);
  assert(!facts({ ...h, smooth: undefined }).some((f) => f.label === 'Smoothness'));
});

Deno.test('the filter is off until asked for, then keeps smooth risers alone', () => {
  assert([of({ word: 'Very choppy', score: 3 }), of({ way: 'falling' }), fresh, undefined].every((s) => keeps(OFF, s)));
  const hide = { ...OFF, hide: true };
  assertEquals([of(), of({ word: 'Average', score: 45 }), fresh, undefined].map((s) => keeps(hide, s)), [true, true, true, true]);
  assertEquals([of({ word: 'Choppy', score: 39 }), of({ way: 'falling' }), of({ way: 'sideways' }), of({ word: 'Hard to trade' }), { ...fresh, word: 'Rarely traded' }].map((s) => keeps(hide, s)), [false, false, false, false, false]);
  assertEquals([of(), of({ score: 59 }), fresh].map((s) => keeps({ ...OFF, min: 60 }, s)), [true, false, false], 'no figure is not enough of one');
  assertEquals([of(), of({ six: 70 }), of({ six: null })].map((s) => keeps({ ...OFF, min6: 60 }, s)), [false, true, false]);
  for (const raw of [null, 'x', { hide: 1, min: 'a', min6: 900 }]) assertEquals(readFilter(raw), OFF);
});
