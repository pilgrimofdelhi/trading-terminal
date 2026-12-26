/// <reference lib="deno.ns" />
import { assertEquals } from 'jsr:@std/assert@1';
import { dropOwner, infoSet, infoShown, numberOf, plotStyle, readStyles, renameOwner, replaceStudy, serializeStyles, withLayer, withNumber, withoutLayer, withPlot } from './study-style.ts';

Deno.test('a removed layer stays undrawn and comes back drawn, its settings gone', () => {
  const chart = { hidden: 'ema200,rsi:14', removed: '', studyStyles: { 'ribbon/fast': '9', 'ema200/length': '100' } };
  const off = withoutLayer(chart, 'ribbon');
  assertEquals(off, { hidden: 'ema200,rsi:14,ribbon', removed: 'ribbon', studyStyles: { 'ema200/length': '100' } });
  assertEquals(withLayer(off, 'ribbon'), { hidden: 'ema200,rsi:14', removed: '' });
  // A layer already hidden is listed once, and comes back shown.
  const hiddenFirst = withoutLayer(off, 'ema200');
  assertEquals(hiddenFirst.hidden, 'rsi:14,ribbon,ema200');
  assertEquals(hiddenFirst.removed, 'ribbon,ema200');
  assertEquals(withLayer(hiddenFirst, 'ema200'), { hidden: 'rsi:14,ribbon', removed: 'ribbon' });
});

Deno.test('a plot left at its defaults stores nothing', () => {
  let s = withPlot({}, 'ema:50', 'ema', { color: '#ff0000' });
  assertEquals(s, { 'ema:50/ema': '#ff0000,,' });
  s = withPlot(s, 'ema:50', 'ema', { width: '2', off: true });
  assertEquals(plotStyle(s, 'ema:50', 'ema'), { color: '#ff0000', width: '2', off: true, pattern: '', type: '' });
  s = withPlot(s, 'ema:50', 'ema', { pattern: '2' });
  assertEquals(s, { 'ema:50/ema': '#ff0000,2,1,2' });
  assertEquals(plotStyle(s, 'ema:50', 'ema').pattern, '2');
  s = withPlot(s, 'ema:50', 'ema', { color: '', width: '', off: false, pattern: '' });
  assertEquals(s, {});
  assertEquals(plotStyle(undefined, 'ema:50', 'ema'), { color: '', width: '', off: false, pattern: '', type: '' });
});

Deno.test('a plot type is kept after the pattern, and a chart saved before types reads as its own', () => {
  let s = withPlot({}, 'fx-a', 'p0', { type: '7' });
  assertEquals(s, { 'fx-a/p0': ',,,,7' });
  assertEquals(plotStyle(s, 'fx-a', 'p0').type, '7');
  s = withPlot(s, 'fx-a', 'p0', { pattern: '1', color: '#ff0000' });
  assertEquals(s, { 'fx-a/p0': '#ff0000,,,1,7' });
  // Stored, read back and sent to the engine as it was.
  assertEquals(readStyles(s), s);
  assertEquals(serializeStyles(s), 'fx-a/p0=#ff0000,,,1,7');
  s = withPlot(s, 'fx-a', 'p0', { type: '' });
  assertEquals(s, { 'fx-a/p0': '#ff0000,,,1' }, 'back to its own type: as an older chart has it');
  assertEquals(withPlot(s, 'fx-a', 'p0', { color: '', pattern: '' }), {});
  // An older chart's styles: no type, each the plot's own.
  for (const old of ['#ff0000,,', '#ff0000,2,1,2', ',1.5,']) assertEquals(plotStyle({ 'ema:50/ema': old }, 'ema:50', 'ema').type, '');
});

Deno.test('a number back at its default is forgotten', () => {
  let s = withNumber({}, 'ribbon', 'fast', 9, 12);
  assertEquals(numberOf(s, 'ribbon', 'fast', 12), 9);
  s = withNumber(s, 'ribbon', 'fast', 12, 12);
  assertEquals(s, {});
  assertEquals(numberOf(s, 'ribbon', 'fast', 12), 12);
  assertEquals(numberOf({ 'ribbon/fast': 'x' }, 'ribbon', 'fast', 12), 12);
});

Deno.test('styles follow a study to its new parameters and go with it', () => {
  const s = { 'ema:50/ema': '#ff0000,,', 'ema:500/ema': '#00ff00,,', 'pct/upper': '70' };
  assertEquals(renameOwner(s, 'ema:50', 'ema:21'), { 'ema:21/ema': '#ff0000,,', 'ema:500/ema': '#00ff00,,', 'pct/upper': '70' });
  assertEquals(dropOwner(s, 'ema:50'), { 'ema:500/ema': '#00ff00,,', 'pct/upper': '70' });
  assertEquals(replaceStudy({ studies: 'rsi:14,ema:50', hidden: 'ribbon,ema:50', studyStyles: s }, 'ema:50', 'ema:21'), { studies: 'rsi:14,ema:21', hidden: 'ribbon,ema:21', studyStyles: renameOwner(s, 'ema:50', 'ema:21') });
});

Deno.test('the engine reads key=value by semicolon', () => {
  assertEquals(serializeStyles({ 'ema:50/ema': '#ff0000,2,1', 'ribbon/fast': '9' }), 'ema:50/ema=#ff0000,2,1;ribbon/fast=9');
  assertEquals(serializeStyles(undefined), '');
});

Deno.test('a stored chart keeps only what can be a style', () => {
  assertEquals(readStyles(null), {});
  assertEquals(readStyles(['x']), {});
  assertEquals(readStyles({ 'bb:20:2.5/upper': '#fff,1.5,', 'ribbon/fast': '9', 'no slash': '1', 'a/b': 3, 'c/d': 'x;y=z' }), { 'bb:20:2.5/upper': '#fff,1.5,', 'ribbon/fast': '9' });
});

Deno.test('a Frost Script keeps its style when the chart is read back', () => {
  const styles = { 'fx-k3j9x2m0q7pa:50/p0': ',3,,1', 'fx-k3j9x2m0q7pa:20:1:4294967295:1767225600000/p1': '#ff0000,2,,' };
  assertEquals(readStyles(styles), styles);
});

Deno.test('the info box stands on a stock’s chart unless shut, on any other only once turned on', () => {
  assertEquals([undefined, true, false].map((infoShut) => [infoShown({ infoShut }, true), infoShown({ infoShut }, false)]), [[true, false], [false, false], [true, true]]);
  for (const stock of [true, false]) for (const on of [true, false]) assertEquals(infoShown(infoSet(on, stock), stock), on);
  assertEquals([infoSet(true, true), infoSet(false, false)], [{ infoShut: undefined }, { infoShut: undefined }], 'what the market has anyway is not kept');
});
