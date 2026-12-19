import { assertEquals } from 'jsr:@std/assert';
import { defaultInfoPrefs } from './info-fields.ts';
import { moveField, setShown } from './info-field-edits.ts';
import { stock360Facts, stock360Parts } from './stock360-fields.ts';

const row = (label: string) => ({ label, value: '1', tip: '' });
const labels = (rows: { label: string }[]) => rows.map((r) => r.label);
// Stock 360's Key facts: the box's facts, financial figures and results move.
const facts = ['M.Cap', 'Circuit', 'RS', 'RVol', 'Delivery', 'ADR', 'ATR', '52w high', '52w low', 'Trend', 'P/E', 'ROE · ROCE', 'Qtr YoY', 'Debt/Equity', 'Promoters', 'Results move'].map(row);

Deno.test('Stock 360 with no choice made shows every fact and header piece', () => {
  assertEquals(stock360Facts(facts, undefined), facts);
  assertEquals(stock360Parts(), { mtf: true, sector: true, mcap: true, circuit: true, range52: true, nextResults: true });
});

Deno.test('a field hidden in the info box leaves Stock 360 too', () => {
  const p = setShown(defaultInfoPrefs(), 'RVol', false);
  assertEquals(labels(stock360Facts(facts, p)), labels(facts).filter((l) => l !== 'RVol'));
  // The header's pieces go with their own fields only.
  assertEquals(stock360Parts(p), stock360Parts());
});

Deno.test('the info box’s order is Stock 360’s order', () => {
  const p = moveField(moveField(defaultInfoPrefs(), 'ATR', -1), 'ATR', -1);
  assertEquals(labels(stock360Facts(facts, p)).slice(0, 7), ['M.Cap', 'Circuit', 'RS', 'RVol', 'ATR', 'Delivery', 'ADR']);
});

Deno.test('the header pieces follow the fields they repeat', () => {
  let p = defaultInfoPrefs();
  for (const f of ['mtf', 'sector', 'M.Cap', 'Circuit', 'Next results']) p = setShown(p, f, false);
  assertEquals(stock360Parts(p), { mtf: false, sector: false, mcap: false, circuit: false, range52: true, nextResults: false });
  // The 52-week range stays while either end is on.
  p = setShown(p, '52w high', false);
  assertEquals(stock360Parts(p).range52, true);
  p = setShown(p, '52w low', false);
  assertEquals(stock360Parts(p).range52, false);
});
