/// <reference lib="deno.ns" />
import { assert, assertEquals } from 'jsr:@std/assert@1';
import { csvCell, dateLine, extremeOf, factsOf, fileName, fromExtreme, handleText, heatOf, inOrder, median, paginate, price, sheetCsv, signed, tintShare, tone, type SheetRow } from './sheet-rows.ts';

const row = (over: Partial<SheetRow>): SheetRow => ({
  market: 'index:AAA_NS',
  ticker: 'AAA',
  name: 'Aaa Ltd',
  close: 100,
  change: 1,
  mcap: 1234.5,
  rs: 80,
  rvol: 1.5,
  delivery: 40,
  dayHigh: 101,
  dayLow: 99,
  ath: 120,
  high52: 110,
  low52: 60,
  ret1m: 5,
  ret3m: 10,
  closes: [90, 95, 100],
  quarter: 'Sep 2026',
  salesYoy: 20,
  profitYoy: 30,
  pe: 25,
  roe: 15,
  ...over,
});

Deno.test('each list is measured from its own extreme', () => {
  assertEquals([extremeOf('high52'), extremeOf('low52'), extremeOf('losers'), extremeOf('vcp'), extremeOf('top-picks')], ['high52', 'low52', 'low52', 'ath', 'ath']);
});

Deno.test('the distance from the extreme, and a stock at it', () => {
  const r = row({});
  assertEquals(fromExtreme(r, 'ath').pct!.toFixed(4), (-100 / 6).toFixed(4), '100 against a high of 120');
  assertEquals(fromExtreme(r, 'ath').at, false);
  // The high made on the newest day: at it, though the close is under it.
  const top = row({ dayHigh: 120, close: 118 });
  assertEquals(fromExtreme(top, 'ath').at, true);
  assert(fromExtreme(top, 'ath').pct! < 0);
  assertEquals(fromExtreme(row({ dayHigh: 110 }), 'high52').at, true);
  // From the low: above it, positive; at it when the newest day touched it.
  assertEquals(fromExtreme(r, 'low52').pct!.toFixed(2), '66.67');
  assertEquals(fromExtreme(row({ dayLow: 60 }), 'low52').at, true);
  assertEquals(fromExtreme(row({ ath: null }), 'ath'), { at: false, pct: null }, 'no days kept: nothing made up');
});

Deno.test('medians, and the facts over the whole list', () => {
  assertEquals(median([3, 1, 2]), 2);
  assertEquals(median([4, 1, 3, 2]), 2.5, 'the mean of the two middle ones');
  assertEquals(median([null, undefined, NaN]), null);
  const rows = [row({ dayHigh: 120, ret1m: 4, ret3m: 12, rs: 90 }), row({ ret1m: -2, ret3m: null, rs: 70 }), row({ ret1m: 0, ret3m: -4, rs: null })];
  assertEquals(factsOf(rows, 'ath'), {
    stocks: 3,
    atExtreme: 1,
    upMonth: 1,
    median3m: 4,
    medianRs: 80,
  });
});

Deno.test('the panel’s order, its filter kept', () => {
  const rows = [row({ market: 'a' }), row({ market: 'b' }), row({ market: 'c' })];
  assertEquals(
    inOrder(rows, ['c', 'a', 'x']).map((r) => r.market),
    ['c', 'a'],
  );
});

Deno.test('a long list in pages as even as can be', () => {
  const n = (k: number) => Array.from({ length: k }, (_, i) => i);
  assertEquals(paginate(n(0)), []);
  assertEquals(
    paginate(n(25)).map((p) => p.length),
    [25],
  );
  assertEquals(
    paginate(n(26)).map((p) => p.length),
    [13, 13],
  );
  assertEquals(
    paginate(n(80)).map((p) => p.length),
    [20, 20, 20, 20],
  );
  assertEquals(
    paginate(n(51)).map((p) => p.length),
    [17, 17, 17],
  );
  assertEquals(paginate(n(200)).flat(), n(200), 'every row once, in order');
});

Deno.test('the date as a sentence, EOD or the time', () => {
  const asOf = Date.UTC(2026, 11, 18);
  assertEquals(dateLine({ asOf }), 'Friday 18 December 2026 / EOD');
  assertEquals(dateLine({ asOf, live: true, builtAt: Date.UTC(2026, 11, 18, 9, 2) }), 'Friday 18 December 2026 / 14:32 IST');
  assertEquals(dateLine({ asOf, live: true }), 'Friday 18 December 2026 / EOD', 'live with no time: the day alone');
});

Deno.test('files named for the screen, the day and the page', () => {
  const asOf = Date.UTC(2026, 11, 18);
  assertEquals(fileName('52-week high', asOf, 'png'), '52-week-high-2026-12-18.png');
  assertEquals(fileName('VCP (volatility contraction)', asOf, 'png', 2, 3), 'vcp-volatility-contraction-2026-12-18-2-of-3.png');
  assertEquals(fileName('★ Top Picks', asOf, 'csv'), 'top-picks-2026-12-18.csv');
});

Deno.test('numbers as the picture shows them', () => {
  assertEquals([signed(4.12, 1), signed(-11.84, 1), signed(-0.04, 1), signed(null, 1), signed(1234.5, 0)], ['+4.1', '\u221211.8', '0.0', '–', '+1,235']);
  assertEquals([tone(0.04, 1), tone(-3, 0), tone(2, 0), tone(null, 0)], [null, 'down', 'up', null]);
  assertEquals([price(123456.7), price(45.678), price(null)], ['1,23,457', '45.68', '–']);
  assertEquals(handleText('tradingwick_'), '@tradingwick_');
  assertEquals(handleText(' @tradingwick_ '), '@tradingwick_');
  assertEquals(handleText('Stonky charts'), 'Stonky charts');
});

Deno.test('CSV cells are escaped, and formulas kept as text', () => {
  assertEquals(csvCell('M&M, Ltd'), '"M&M, Ltd"');
  assertEquals(csvCell('say "hi"'), '"say ""hi"""');
  assertEquals(csvCell('a\nb'), '"a\nb"');
  assertEquals(csvCell('=HYPERLINK("x")'), `"'=HYPERLINK(""x"")"`);
  assertEquals(csvCell('-1+2'), "'-1+2");
  assertEquals([csvCell(-12.5), csvCell(null), csvCell(NaN), csvCell(1 / 3)], ['-12.5', '', '', '0.3333']);
  const csv = sheetCsv([row({ name: 'Bajaj, Auto', mcap: 123456.78 })], 'ath');
  const [head, line] = csv.split('\r\n');
  assert(head!.startsWith('#,Stock,Symbol,Price,Market cap (Rs cr),From ATH %,At ATH,1M %,3M %,Sales YoY %,Profit YoY %'));
  assertEquals(line, '1,"Bajaj, Auto",AAA,100,123456.78,-16.67,no,5,10,20,30,Sep 2026,80,1.5,25,15,110,60,120,40,1,,,,,index:AAA_NS');
  const smooth = { score: 72, word: 'Smooth', way: 'falling' as const, straight: 95, swings: 57, depth: 81, since: 0, moved: -20, count: 3, deep: 9.7, rest: 15, from: 0, bars: 250, stuck: 0 };
  assert(sheetCsv([row({ smooth })], 'ath').includes(',72,"Smooth, falling",3,9.7,index:AAA_NS'));
  // With setup quality shown on the Screener: a Quality % column after RVol, empty for a stock without one.
  const [qHead, qLine] = sheetCsv([row({ name: 'Bajaj, Auto', mcap: 123456.78 })], 'ath', { 'index:AAA_NS': 41.5 }).split('\r\n');
  assert(qHead!.includes(',RS,RVol x,Quality %,P/E,'));
  assert(qLine!.includes(',80,1.5,41.5,25,'));
  const [, none] = sheetCsv([row({})], 'ath', {}).split('\r\n');
  assert(none!.includes(',1.5,,25,'));
});

const near = (a: number, b: number) => Math.abs(a - b) < 1e-9;

Deno.test('tints: each column on its own scale, clamped to ±1', () => {
  const r = row({ ret1m: 10, ret3m: -70, salesYoy: 25, profitYoy: 140, rs: 85, rvol: 2.5 });
  assert(near(heatOf(r, 'ret1m', 'ath'), 0.5), '10% a month of 20');
  assertEquals(heatOf(r, 'ret3m', 'ath'), -1, '−70% in three months clamped');
  assert(near(heatOf(r, 'salesYoy', 'ath'), 0.5), '25% of 50');
  assertEquals(heatOf(r, 'profitYoy', 'ath'), 1, '140% clamped');
  assert(near(heatOf(r, 'rs', 'ath'), 0.5), 'RS 85: (85 − 70) / 30');
  assert(near(heatOf(row({ rs: 40 }), 'rs', 'ath'), -1));
  assertEquals(heatOf(row({ rs: 20 }), 'rs', 'ath'), -1, 'RS under 40 clamped');
  assert(near(heatOf(r, 'rvol', 'ath'), 0.5), 'RVol 2.5: (2.5 − 1.5) / 2');
  assertEquals(heatOf(row({ rvol: 1.99 }), 'rvol', 'ath'), 0, 'under 2× no tint');
  assert(near(heatOf(row({ rvol: 2 }), 'rvol', 'ath'), 0.25), 'from 2× a tint');
  assertEquals(heatOf(row({ rvol: 9 }), 'rvol', 'ath'), 1);
});

Deno.test('tints: none for a figure not known, nor for zero', () => {
  const r = row({ ret1m: null, ret3m: Number.NaN, salesYoy: null, profitYoy: null, rs: null, rvol: null, close: null });
  for (const c of ['ret1m', 'ret3m', 'salesYoy', 'profitYoy', 'rs', 'rvol', 'extreme'] as const) assertEquals(heatOf(r, c, 'ath'), 0, c);
  assertEquals(heatOf(row({ ret1m: 0 }), 'ret1m', 'ath'), 0);
  assertEquals(tintShare(0), 0);
  assertEquals(tintShare(Number.NaN), 0);
});

Deno.test('tints: the share of colour, 6% to 32%', () => {
  assert(near(tintShare(1), 0.32));
  assert(near(tintShare(-1), 0.32));
  assert(near(tintShare(0.5), 0.19));
  assert(near(tintShare(-3), 0.32), 'clamped');
  assert(near(tintShare(0.001), 0.06026));
});

Deno.test('tints: under a high, at it the strongest; further off, the weaker side', () => {
  // ATH 120, 52-week high 110; the day's high under both unless set.
  const at = row({ dayHigh: 120, close: 118 });
  assertEquals(heatOf(at, 'extreme', 'ath'), 1);
  assertEquals(heatOf(row({ close: 117 }), 'extreme', 'ath'), 0.5, '2.5% under: within 3%');
  assertEquals(heatOf(row({ close: 112 }), 'extreme', 'ath'), 0, '6.7% under: within 8%, no tint');
  assertEquals(heatOf(row({ close: 100 }), 'extreme', 'ath'), -0.35, '16.7% under');
  assertEquals(heatOf(row({ close: 108 }), 'extreme', 'high52'), 0.5, 'from the 52-week high');
  assertEquals(heatOf(row({ close: 100 }), 'extreme', 'high52'), -0.35, '9.1% under the 52-week high');
});

Deno.test('tints: over the 52-week low, mirrored — at the low the weakest, well off it the stronger side', () => {
  // The 52-week low 60; the day's low over it unless set.
  assertEquals(heatOf(row({ close: 61, dayLow: 60 }), 'extreme', 'low52'), -1, 'at the low');
  assertEquals(heatOf(row({ close: 61, dayLow: 60.5 }), 'extreme', 'low52'), -0.5, '1.7% over: within 3%');
  assertEquals(heatOf(row({ close: 63, dayLow: 62 }), 'extreme', 'low52'), 0, '5% over: within 8%, no tint');
  assertEquals(heatOf(row({ close: 80, dayLow: 79 }), 'extreme', 'low52'), 0.35, '33% over the low');
  assertEquals(heatOf(row({ close: 80, low52: null }), 'extreme', 'low52'), 0, 'no low known');
});
