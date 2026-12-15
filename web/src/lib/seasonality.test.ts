import { assert, assertAlmostEquals, assertEquals } from 'jsr:@std/assert@1';
import { byKey, cagr, clean, columnScale, DEFAULT_SSN, excess, inSpan, median, nextSort, pct, periods, readSsn, rowsOf, sortRows, stat, stdev, storedSsn, tipOf, tone, tzOf, whole, type Bar, type Period } from './seasonality.ts';
import { newPanel, validate, type SeasonalityPanelState, indiaWorkspace } from '../workspace/model.ts';

const IST = tzOf('index:RELIANCE_NS');
/** A daily bar of an NSE day: open at IST midnight, 18:30 UTC the day before. */
const nse = (y: number, m: number, d: number, close: number, hi = close, lo = close): Bar => [Date.UTC(y, m, d) - IST, close, hi, lo, close, 1];
const utc = (y: number, m: number, d: number, close: number): Bar => [Date.UTC(y, m, d), close, close, close, close, 1];
const NOW = Date.UTC(2026, 11, 15, 6);

Deno.test('NSE days are read on India’s calendar, the exchanges’ on UTC’s', () => {
  assertEquals(IST, 19_800_000);
  assertEquals(tzOf('binance-perp:BTCUSDT'), 0);
  // 1 Feb on NSE opens at 18:30 UTC on 31 Jan: still February's.
  const ps = periods([nse(2024, 0, 31, 100), nse(2024, 1, 1, 110)], 'month', IST, NOW);
  assertEquals(ps.map((p) => p.slot), [0, 1]);
  // Read on UTC it would be January's twice.
  assertEquals(periods([nse(2024, 0, 31, 100), nse(2024, 1, 1, 110)], 'month', 0, NOW).length, 1);
});

Deno.test('a month runs from the last close of the month before to its own last close', () => {
  const ps = periods([nse(2024, 0, 2, 100), nse(2024, 0, 31, 120), nse(2024, 1, 1, 118), nse(2024, 1, 29, 132), nse(2024, 2, 28, 99)], 'month', IST, NOW);
  assertEquals(ps.length, 3);
  // The first month from its own first close.
  assert(ps[0]!.first);
  assertAlmostEquals(ps[0]!.ret, 0.2);
  assertEquals([ps[0]!.base, ps[0]!.baseT], [100, nse(2024, 0, 2, 0)[0]]);
  // February: 120 → 132, 29 Feb in a leap year.
  assertAlmostEquals(ps[1]!.ret, 0.1);
  assertEquals(ps[1]!.baseT, nse(2024, 0, 31, 0)[0]);
  assertEquals(ps[1]!.lastT, nse(2024, 1, 29, 0)[0]);
  assertAlmostEquals(ps[2]!.ret, 99 / 132 - 1);
  assert(!ps[1]!.first && !ps[1]!.gap && !ps[1]!.partial);
});

Deno.test('the month running is partial; a month with no closes leaves a gap the next spans', () => {
  const ps = periods([utc(2026, 8, 30, 50), utc(2026, 10, 30, 60), utc(2026, 11, 1, 63)], 'month', 0, NOW);
  assertEquals(ps.map((p) => p.slot), [8, 10, 11]);
  // October missing: November runs from September's close.
  assert(ps[1]!.gap);
  assertAlmostEquals(ps[1]!.ret, 0.2);
  assert(ps[2]!.partial && !ps[1]!.partial);
  assertEquals([whole(ps[0]), whole(ps[1]), whole(ps[2])], [false, true, false]);
});

Deno.test('quarters break at the end of March, June, September and December', () => {
  const bars = [nse(2023, 11, 29, 100), nse(2024, 2, 28, 110), nse(2024, 3, 1, 111), nse(2024, 5, 28, 99), nse(2024, 6, 1, 100), nse(2024, 8, 30, 120), nse(2024, 9, 1, 121), nse(2024, 11, 31, 132)];
  const q = periods(bars, 'quarter', IST, NOW).filter((p) => p.year === 2024);
  assertEquals(q.map((p) => p.slot), [0, 1, 2, 3]);
  assertAlmostEquals(q[0]!.ret, 0.1);
  assertAlmostEquals(q[1]!.ret, -0.1);
  assertAlmostEquals(q[2]!.ret, 120 / 99 - 1);
  assertAlmostEquals(q[3]!.ret, 0.1);
  // The quarters compound to the year.
  const y = periods(bars, 'year', IST, NOW).find((p) => p.year === 2024)!;
  assertAlmostEquals(q.reduce((a, p) => a * (1 + p.ret), 1) - 1, y.ret);
  assertAlmostEquals(y.ret, 0.32);
});

Deno.test('a split is no fall: the server’s back-adjusted closes run on', () => {
  // A 1:5 split on 15 May: the raw closes go 1000 → 205, the adjusted ones 200 → 205.
  const adjusted = [nse(2024, 3, 30, 190), nse(2024, 4, 14, 200), nse(2024, 4, 15, 205), nse(2024, 4, 31, 209)];
  const may = periods(adjusted, 'month', IST, NOW)[1]!;
  assertAlmostEquals(may.ret, 209 / 190 - 1);
  assert(may.ret > 0);
});

Deno.test('bars are put in order, once each, the unreadable dropped', () => {
  const rows = clean([nse(2024, 0, 3, 5), nse(2024, 0, 2, 4), nse(2024, 0, 3, 5), [Number.NaN, 1, 1, 1, 1], nse(2024, 0, 4, 0)]);
  assertEquals(rows.map((r) => r[4]), [4, 5]);
});

Deno.test('a period keeps its own high and low, to frame on a chart', () => {
  const p = periods([nse(2024, 0, 2, 100, 104, 97), nse(2024, 0, 3, 101, 109, 99)], 'month', IST, NOW)[0]!;
  assertEquals([p.high, p.low], [109, 97]);
});

/** Ten years of month-end closes: each January +2%, every other month −1%, from 2015. */
function decade(): Bar[] {
  const out: Bar[] = [];
  let c = 100;
  out.push(nse(2014, 11, 31, c));
  for (let y = 2015; y <= 2024; y++)
    for (let m = 0; m < 12; m++) {
      c *= m === 0 ? 1.02 : 0.99;
      out.push(nse(y, m, 28, c));
    }
  return out;
}

Deno.test('rows: newest year first, a cell a month, and the year’s total', () => {
  const rows = rowsOf(decade(), 'month', IST, NOW);
  assertEquals(rows.map((r) => r.year), [2024, 2023, 2022, 2021, 2020, 2019, 2018, 2017, 2016, 2015, 2014]);
  const r = rows[0]!;
  assertEquals(r.cells.length, 12);
  assertAlmostEquals(r.cells[0]!.ret, 0.02);
  assertAlmostEquals(r.total!.ret, 1.02 * 0.99 ** 11 - 1);
  // 2014 has its one December close: no months but that one.
  assertEquals(rows[10]!.cells.filter(Boolean).length, 1);
  assertEquals(rowsOf(decade(), 'year', IST, NOW)[0]!.cells, []);
});

Deno.test('the span keeps the last N years, all, or from–to either way round', () => {
  const rows = rowsOf(decade(), 'year', IST, NOW);
  assertEquals(inSpan(rows, 'last5', null, null).map((r) => r.year), [2024, 2023, 2022, 2021, 2020]);
  assertEquals(inSpan(rows, 'all', null, null).length, 11);
  assertEquals(inSpan(rows, 'custom', 2020, 2018).map((r) => r.year), [2020, 2019, 2018]);
  assertEquals(inSpan(rows, 'custom', 2023, null).map((r) => r.year), [2024, 2023]);
});

Deno.test('summary: average, median, win rate, best, worst and the sample std dev', () => {
  const xs = [0.1, -0.05, 0.02, 0.07];
  assertAlmostEquals(stat('avg', xs)!, 0.035);
  assertAlmostEquals(stat('median', xs)!, 0.045);
  assertEquals(median([3, 1, 2]), 2);
  assertEquals(stat('win', xs), 0.75);
  assertEquals(stat('best', xs), 0.1);
  assertEquals(stat('worst', xs), -0.05);
  assertAlmostEquals(stat('std', xs)!, Math.sqrt(((0.065 ** 2) + (0.085 ** 2) + (0.015 ** 2) + (0.035 ** 2)) / 3));
  assertEquals(stdev([1]), null);
  assertEquals(stat('avg', []), null);
  assertEquals(stat('win', [0, 0]), 0, 'flat is no win');
});

Deno.test('CAGR runs from the close before the first year shown to the last close', () => {
  const rows = rowsOf(decade(), 'year', IST, NOW);
  const ten = inSpan(rows, 'custom', 2015, 2024);
  const g = cagr(ten)!;
  const total = 1.02 ** 10 * 0.99 ** 110;
  const years = (nse(2024, 11, 28, 0)[0]! - nse(2014, 11, 31, 0)[0]!) / (365.2425 * 86_400_000);
  assertAlmostEquals(g.value, total ** (1 / years) - 1, 1e-12);
  assertEquals([g.from, g.to], [2015, 2024]);
  assertAlmostEquals(g.years, years);
  // Doubling over two years: 41.4% a year.
  const two = rowsOf([utc(2020, 11, 31, 100), utc(2021, 11, 31, 150), utc(2022, 11, 31, 200)], 'year', 0, NOW);
  assertAlmostEquals(cagr(two.filter((r) => r.year > 2020))!.value, Math.SQRT2 - 1, 0.002);
  assertEquals(cagr([]), null);
});

Deno.test('excess: the return less the benchmark’s over the same period', () => {
  const own = periods([nse(2024, 0, 31, 100), nse(2024, 1, 28, 110), nse(2024, 2, 28, 121)], 'month', IST, NOW);
  const nifty = byKey(periods([nse(2024, 0, 31, 1000), nse(2024, 1, 28, 1050)], 'month', IST, NOW));
  assertAlmostEquals(excess(own[1], nifty)!, 0.05);
  assertEquals(excess(own[2], nifty), null, 'no NIFTY close in March');
  assertEquals(excess(own[1], null), null);
  assert(tipOf(own[1]!, IST, String, nifty).includes('excess +5.00 pts'));
});

Deno.test('sorting: highest first, then lowest, then newest year again; the missing last', () => {
  const rows = rowsOf(decade(), 'month', IST, NOW).slice(0, 4);
  rows[1]!.cells[3] = null;
  rows[2]!.cells[3] = { ...rows[2]!.cells[3]!, ret: 0.5 };
  rows[3]!.cells[3] = { ...rows[3]!.cells[3]!, ret: -0.5 };
  const v = (p: Period | null) => p?.ret ?? null;
  let s = nextSort(null, 'month', 3);
  assertEquals(s, { unit: 'month', col: 3, dir: 'desc' });
  assertEquals(sortRows(rows, s, 'month', v).map((r) => r.year), [2022, 2024, 2021, 2023]);
  s = nextSort(s, 'month', 3);
  assertEquals(sortRows(rows, s, 'month', v).map((r) => r.year), [2021, 2024, 2022, 2023]);
  s = nextSort(s, 'month', 3);
  assertEquals(s, null);
  assertEquals(sortRows([...rows].reverse(), s, 'month', v).map((r) => r.year), [2024, 2023, 2022, 2021]);
  // Another column starts again at highest first; a sort of another view is not this one's.
  assertEquals(nextSort({ unit: 'month', col: 3, dir: 'asc' }, 'month', -1), { unit: 'month', col: -1, dir: 'desc' });
  assertEquals(sortRows(rows, { unit: 'quarter', col: 0, dir: 'asc' }, 'month', v).map((r) => r.year), [2024, 2023, 2022, 2021]);
});

Deno.test('colour: a column’s scale is its 90th percentile; strength is clamped to ±1', () => {
  assertEquals(columnScale([0.01, -0.02, 0.03, -0.04, 0.05, 0.06, 0.07, 0.08, 0.09, 0.5]), 0.09);
  assertEquals(columnScale([0.01, -0.02, 0.03, -0.04, 0.05, 0.06, 0.07, 0.08, 0.09, 0.1, 0.11, 0.12, 0.13, 0.14, 0.15, 0.16, 0.17, 0.18, 0.19, 2]), 0.18);
  assertEquals(columnScale([]), 0);
  assertEquals(tone(0.05, 0.1), 0.5);
  assertEquals(tone(-0.5, 0.1), -1);
  assertEquals(tone(null, 0.1), 0);
  assertEquals(tone(0.01, 0), 1);
});

Deno.test('settings: stored ones checked value by value, the defaults left out when storing', () => {
  assertEquals(readSsn(undefined), DEFAULT_SSN);
  assertEquals(readSsn({ span: 'nope', clamp: 1e9, decimals: 7, stats: ['std', 'x', 'avg'], sort: { unit: 'month', col: 12, dir: 'asc' }, values: 'off', bench: 'yes' }), { ...DEFAULT_SSN, stats: ['avg', 'std'], values: 'off' });
  const s = readSsn({ span: 'custom', from: 2012, to: 2020, scale: 'fixed', clamp: 5, decimals: 2, sort: { unit: 'quarter', col: -1, dir: 'desc' }, current: false, bench: true, stats: [] });
  assertEquals(s, { span: 'custom', from: 2012, to: 2020, scale: 'fixed', clamp: 5, values: 'auto', decimals: 2, stats: [], sort: { unit: 'quarter', col: -1, dir: 'desc' }, current: false, bench: true });
  assertEquals(readSsn(storedSsn(s)), s);
  assertEquals(storedSsn(DEFAULT_SSN), {});
  assertEquals(storedSsn({ ...DEFAULT_SSN, decimals: 0 }), { decimals: 0 });
});

Deno.test('the panel and its settings come back from a stored workspace', () => {
  const doc = indiaWorkspace();
  const p = { ...(newPanel('seasonality', { link: 'green', market: 'index:RELIANCE_NS', timeframe: '1d' }) as SeasonalityPanelState), view: 'quarter' as const, ssn: { span: 'all', bench: true } };
  assertEquals(newPanel('seasonality').type, 'seasonality');
  assertEquals((newPanel('seasonality') as SeasonalityPanelState).view, 'month');
  doc.panels[p.id] = p;
  (doc.root as { children: { kind: string; panels?: string[] }[] }).children.find((c) => c.kind === 'tabs')!.panels!.push(p.id);
  const again = validate(JSON.parse(JSON.stringify(doc)))!.panels[p.id] as SeasonalityPanelState;
  assertEquals([again.type, again.view, readSsn(again.ssn).span, readSsn(again.ssn).bench], ['seasonality', 'quarter', 'all', true]);
  const bad = validate(JSON.parse(JSON.stringify({ ...doc, panels: { ...doc.panels, [p.id]: { ...p, view: 'decade', ssn: 'x'.repeat(10) } } })))!.panels[p.id] as SeasonalityPanelState;
  assertEquals([bad.view, bad.ssn], ['month', undefined]);
});

Deno.test('words: signed per cents with a true minus, and a tip naming the period', () => {
  assertEquals(pct(0.0234), '+2.3%');
  assertEquals(pct(-0.008, 2), '−0.80%');
  assertEquals(pct(0.00001), '0.0%');
  assertEquals(pct(null), '–');
  const p = periods([nse(2024, 1, 29, 100), nse(2024, 2, 1, 101), nse(2024, 2, 28, 105)], 'month', IST, NOW)[1]!;
  const tip = tipOf(p, IST, (v) => v.toFixed(2), null);
  assert(tip.startsWith('Mar 2024 · 1 Mar 2024 – 28 Mar 2024'), tip);
  assert(tip.includes('Close 100.00 (29 Feb 2024) → 105.00'), tip);
  assert(tip.includes('Return +5.00%'), tip);
});
