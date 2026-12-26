import { assert, assertEquals } from 'jsr:@std/assert';
import { defaultInfoPrefs, isShown, readInfoPrefs } from './info-fields.ts';
import { shownFacts } from './stock-info.ts';
import { allOff, FIELDS, HEAD, isDefault, moveField, rowOrder, setShown, settingsOrder, showAll } from './info-field-edits.ts';
import { indiaWorkspace, validate } from '../workspace/model.ts';

const row = (label: string) => ({ label, value: '1', tip: '' });
const labels = (rows: { label: string }[]) => rows.map((r) => r.label);
const box = ['M.Cap', 'Circuit', 'RS', 'RVol', 'Delivery', 'ADR', 'ATR', '52w high', '52w low', 'Trend', 'P/E', 'Next results'].map(row);
const KEYS = FIELDS.map(([k]) => k);

Deno.test('the default shows every field, in the box’s own order', () => {
  const p = defaultInfoPrefs();
  assert(isDefault(p) && !allOff(p));
  assert(KEYS.every((k) => isShown(p, k)));
  assertEquals(shownFacts(box, p), box);
  assertEquals(settingsOrder(p), KEYS);
});

Deno.test('every row the box can show has a field in the settings, in the box’s order', () => {
  // The box's own labels (lib/stock-info facts, dhanCircuitFacts; lib/vol volFact, placed after ATR and Smoothness by components/StockInfoBox;
  // lib/financials keyFigures; resultsFact; Next results).
  const known = ['M.Cap', 'Circuit', 'To circuit', 'RS', 'RVol', 'Delivery', 'ADR', 'ATR', 'Smoothness', 'Exp. move', '52w high', '52w low', 'Trend', 'P/E', 'ROE · ROCE', 'Qtr YoY', 'Debt/Equity', 'Promoters', 'Results move', 'Next results'];
  assertEquals(KEYS, [...HEAD, ...known]);
});

Deno.test('a layout from before there was a choice, or a broken one, reads as every field on', () => {
  for (const raw of [undefined, null, 'RVol', 7, [], {}, { hidden: 'RVol' }, { hidden: [1, null, 'x'.repeat(30)], order: {} }]) assertEquals(readInfoPrefs(raw), defaultInfoPrefs(), String(JSON.stringify(raw)));
  const back = validate(JSON.parse(JSON.stringify(indiaWorkspace())))!;
  assertEquals(back.infoBox, undefined, 'nothing stored: every field');
});

Deno.test('a stored choice comes back through the workspace', () => {
  const doc = { ...indiaWorkspace(), infoBox: { hidden: ['RVol', 'sector', 7], order: ['RS', 'M.Cap'] } };
  const back = validate(JSON.parse(JSON.stringify(doc)))!;
  assertEquals(back.infoBox, { hidden: ['RVol', 'sector'], order: ['RS', 'M.Cap'] });
});

Deno.test('hidden fields leave the box with no gap, the rest in order; a row it does not know stays', () => {
  const p = setShown(setShown(defaultInfoPrefs(), 'RVol', false), 'sector', false);
  assert(!isShown(p, 'RVol') && !isShown(p, 'sector') && isShown(p, 'RS'));
  assertEquals(p.hidden, ['sector', 'RVol'], 'in the box’s order');
  assertEquals(labels(shownFacts([...box, row('Something new')], p)), ['M.Cap', 'Circuit', 'RS', 'Delivery', 'ADR', 'ATR', '52w high', '52w low', 'Trend', 'P/E', 'Next results', 'Something new']);
  assertEquals(setShown(p, 'RVol', true).hidden, ['sector']);
  assertEquals(showAll(p), defaultInfoPrefs());
});

Deno.test('every field off hides the box; one back on shows it', () => {
  let p = defaultInfoPrefs();
  for (const k of KEYS) p = setShown(p, k, false);
  assert(allOff(p));
  assertEquals(shownFacts(box, p), []);
  assert(!allOff(setShown(p, 'Trend', true)));
  assertEquals(labels(shownFacts(box, setShown(p, 'Trend', true))), ['Trend']);
});

Deno.test('rows move up and down, header fields and edges stay, back in place is the default', () => {
  const p = moveField(defaultInfoPrefs(), 'RVol', -1);
  assertEquals(rowOrder(p).slice(0, 5), ['M.Cap', 'Circuit', 'To circuit', 'RVol', 'RS']);
  assertEquals(labels(shownFacts(box, p)).slice(0, 4), ['M.Cap', 'Circuit', 'RVol', 'RS']);
  assertEquals(labels(shownFacts([...box, row('Something new')], p)).at(-1), 'Something new', 'a row added later goes after the placed ones');
  assertEquals(settingsOrder(p).slice(0, 2), ['sector', 'mtf'], 'the header keeps its place');
  assertEquals(moveField(p, 'sector', 1), p);
  assertEquals(moveField(defaultInfoPrefs(), 'M.Cap', -1), defaultInfoPrefs());
  assertEquals(moveField(defaultInfoPrefs(), 'Next results', 1), defaultInfoPrefs());
  assert(isDefault(moveField(p, 'RVol', 1)), 'moved back: nothing stored');
});

Deno.test('an order chosen before the box had Smoothness: the row stands after ATR, in the box and its settings', () => {
  const old = { hidden: [], order: ['ATR', ...KEYS.filter((k) => ![...HEAD, 'ATR', 'Smoothness'].includes(k))] };
  const rows = [...box.slice(0, 7), row('Smoothness'), ...box.slice(7)];
  assertEquals(labels(shownFacts(rows, old)).slice(0, 3), ['ATR', 'Smoothness', 'M.Cap']);
  assertEquals(rowOrder(old).slice(0, 3), ['ATR', 'Smoothness', 'M.Cap']);
  // Moved once, it is kept where it was put.
  assertEquals(rowOrder(moveField(old, 'Smoothness', -1)).slice(0, 2), ['Smoothness', 'ATR']);
});
