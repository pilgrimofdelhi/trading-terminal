import { assert, assertEquals } from 'jsr:@std/assert';
import { moveText, stopVerdict, suggestedStop, todayTimes, type VolRow } from './vol.ts';
import { volFact } from './vol-fact.ts';

const row: VolRow = { market: 'index:RELIANCE_NS', day: 0, next: null, close: 1000, sigma1: 2, sigma5: 4.6, band: 20, lastReturn: 1, lastMove: 0.5, percentile: 50, level: 'normal', source: '5-min' };

Deno.test('a stop is read against a normal day’s move at the entry', () => {
  // A normal day at 1,000 is ±₹20.
  assertEquals(stopVerdict(1000, 988, row)?.tone, 'warn');
  assertEquals(stopVerdict(1000, 988, row)?.words, 'Your stop is 0.6× a normal day’s move: likely to be hit by noise');
  assertEquals(stopVerdict(1000, 970, row)?.words, 'Your stop is 1.5× a normal day’s move: reasonable');
  assertEquals(stopVerdict(1000, 940, row)?.words, 'Your stop is 3.0× a normal day’s move: wide');
  // A short's stop above.
  assertEquals(stopVerdict(1000, 1030, row)?.tone, 'ok');
  assertEquals(stopVerdict(0, 10, row), null);
});

Deno.test('a stop on the wrong side of the entry gets no verdict', () => {
  // A sell's stop 1.5 normal moves under the entry is no stop at all: never "reasonable".
  assertEquals(stopVerdict(1000, 970, row, 'sell'), null);
  assertEquals(stopVerdict(1000, 1030, row, 'buy'), null);
  assertEquals(stopVerdict(1000, 1000, row, 'buy'), null);
  assertEquals(stopVerdict(1000, 1030, row, 'sell')?.words, 'Your stop is 1.5× a normal day’s move: reasonable');
  assertEquals(stopVerdict(1000, 970, row, 'buy')?.words, 'Your stop is 1.5× a normal day’s move: reasonable');
});

Deno.test('the suggested stop is k normal moves from the entry, on the far side', () => {
  assertEquals(suggestedStop(1000, row, 1.5, 'buy'), 970);
  assertEquals(suggestedStop(1000, row, 1.5, 'sell'), 1030);
});

Deno.test('plain words: the move, today’s move and the info box row', () => {
  assertEquals(moveText(row), '±₹20.00 (2.0%)');
  assertEquals(moveText(row, 2500), '±₹50.00 (2.0%)');
  assert(Math.abs(todayTimes(1040, row)! - Math.log(1.04) / 0.02) < 1e-12);
  assertEquals(todayTimes(null, row), null);
  const f = volFact(row);
  assertEquals([f.label, f.value], ['Exp. move', '±2.0% · ₹20.00']);
  assert(f.tip.includes('usual'));
});
