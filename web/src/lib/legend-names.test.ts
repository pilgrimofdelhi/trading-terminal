/// <reference lib="deno.ns" />
import { assertEquals } from 'jsr:@std/assert@1';
import { bareName, namesOnly, ROW, withNamesOnly } from './legend-names.ts';
import { readStyles, renameOwner, withPlot } from './study-style.ts';

Deno.test('a name without its settings', () => {
  assertEquals(['RSI 14', 'Stochastics 80 20 3', 'EMA 12/25 ribbon', 'EMA Ribbon', '200'].map(bareName), ['RSI', 'Stochastics', 'EMA ribbon', 'EMA Ribbon', '200']);
});

Deno.test('names alone for a whole chart: both parts, kept only where the workspace differs', () => {
  const on = withNamesOnly({}, { background: '#000000' }, true);
  assertEquals(on, { background: '#000000', 'ui.legendInputs': '0', 'ui.legendValues': '0' });
  assertEquals([namesOnly({}, undefined), namesOnly({}, on)], [false, true]);
  assertEquals(withNamesOnly({}, on, false), { background: '#000000' });
  assertEquals(withNamesOnly({}, withNamesOnly({}, undefined, true), false), undefined);
  const off = { 'ui.legendInputs': '0', 'ui.legendValues': '0' };
  assertEquals(withNamesOnly(off, undefined, false), { 'ui.legendInputs': '1', 'ui.legendValues': '1' }, 'shown here where the workspace hides them');
});

Deno.test('one indicator’s choice is kept with its styles and follows a new length', () => {
  const styles = withPlot(undefined, 'rsi:14', ROW.values, { off: true });
  assertEquals(readStyles(renameOwner(styles, 'rsi:14', 'rsi:21')), { 'rsi:21/legendValues': ',,1' });
  assertEquals(withPlot(styles, 'rsi:14', ROW.values, { off: false }), {});
});
