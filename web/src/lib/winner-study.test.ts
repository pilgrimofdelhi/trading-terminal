import { assert, assertAlmostEquals, assertEquals } from 'jsr:@std/assert@1';
import mock from '../../scripts/mock-winner-study.json' with { type: 'json' };
import { DEFAULTS, keysOf } from './chart-options.ts';
import { themeInks, themeReader } from './inks.ts';
import { barOf, drawTrends, bullSnorts, growthsOf, loudBars, marksSnorts, pocketPivots, SNORT_INPUT, rgba, ribbonWords } from './trend-layer.ts';
import { limitOf, penOf, restOf, TREND_ITEMS, TREND_KEYS, trendColour } from './trend-options.ts';
import { studyCsv, studyFileName, studyText } from './winner-study-export.ts';
import { TRAIT_IDS, type TraitId } from './winners.ts';
import { behaviour, chartOf, lastFinished, type History, type ListedCase, marketRows, middle, NO_FILTER, readStudy, readTrends, type StockWeek, stocksOf, trendName, type TrendRow, weeksBetween } from './winner-study.ts';

const DAY = 86_400_000;
const FIRST = Date.parse('2021-01-08T00:00:00Z');
const iso = (t: number) => new Date(t).toISOString().slice(0, 10);
const friday = (i: number) => iso(FIRST + i * 7 * DAY);
/** Weeks closing at each of `closes`, over an average of 100. */
const weeks = (closes: number[]): StockWeek[] => closes.map((c, i) => ({ day: friday(i), price: [c, c + 1, c - 1, c], volume: 1, average: i < 2 ? null : 100, pivots: 0 }));
const row = (closes: number[], start: number, end: number | null, more: Partial<TrendRow> = {}): TrendRow => {
  const part = closes.slice(start, end === null ? undefined : end + 1);
  const top = start + part.indexOf(Math.max(...part));
  return { start: friday(start), end: end === null ? null : friday(end), ended: end === null ? 'open' : 'average', top: friday(top), rise: (closes[top]! / closes[start]! - 1) * 100, weeksToTop: top - start, weeks: (end ?? closes.length - 1) - start, back: end === null ? null : (closes[end]! / closes[top]! - 1) * 100, pivots: [0, 0], setup: null, case: null, ...more };
};
//           0   1   2   3   4    5    6   7   8    9    10   11   12   13   14   15   16   17  18  19  20   21
const C = [90, 90, 90, 95, 101, 105, 98, 97, 102, 110, 140, 130, 125, 126, 128, 129, 135, 150, 99, 98, 103, 108];
const H = { weeks: weeks(C), trends: [row(C, 4, 6), row(C, 8, 18), row(C, 20, null)] } as unknown as History;

Deno.test('a trend, a false start and one too early to tell, by the limit he sets', () => {
  const r = readTrends(H, 20, 7);
  assertEquals(r.trends.map((t) => [trendName(t), t.kind]), [['False start', 'false'], ['Trend 1', 'trend'], ['Too early to tell', 'early']]);
  // Under before the first trend: the weeks known, those of the false start's fall too; the start before counts.
  assertEquals(r.trends.map((t) => [t.under, t.underMore, t.falseBefore]), [[2, true, 0], [4, true, 1], [2, false, 0]]);
  assertEquals(r.stretches.map((s) => [s.kind, s.weeks]), [['under', 2], ['false', 2], ['under', 2], ['trend', 10], ['under', 2], ['early', 1]]);
  // Each begins where the one before it ends, and the last goes on.
  r.stretches.slice(1).forEach((s, i) => assertEquals(s.from, r.stretches[i]!.to));
  assertEquals(r.stretches.at(-1)!.to, null);
  // A lower limit makes trends of the others, a higher one none.
  assertEquals(readTrends(H, 3, 7).trends.map((t) => t.n), [1, 2, 3]);
  assertEquals(readTrends(H, 60, 7).trends.map((t) => t.kind), ['false', 'false', 'early']);
});

Deno.test('a rest is the weeks between one new high and the next, and says when it is not over', () => {
  // The high of week 10 stood until 17: seven weeks.
  const rests = readTrends(H, 20, 7).trends[1]!.rests;
  assertEquals(rests.map((r) => [r.from, r.to, r.weeks, r.on]), [[friday(10), friday(17), 7, false]]);
  assertAlmostEquals(rests[0]!.depth, (125 / 140 - 1) * 100);
  assertEquals(readTrends(H, 20, 8).trends[1]!.rests, []);
  // After the top of one that ended is a fall, no rest; of one still going it is.
  const open = { ...H, weeks: weeks([...C, ...Array(8).fill(104)]) } as History;
  assertEquals(readTrends(open, 3, 7).trends[2]!.rests.map((r) => [r.weeks, r.on]), [[8, true]]);
});

Deno.test('how a stock behaves counts trends that ended, and the first weeks known may be over the average', () => {
  const b = behaviour(readTrends(H, 20, 7));
  assertEquals([b.trends, b.falses, b.early, b.ended, b.rests, b.weeksToTop, b.under?.weeks], [1, 1, 1, 1, 1, 9, 2]);
  assertAlmostEquals(b.rise!, (150 / 102 - 1) * 100);
  assertEquals(behaviour({ trends: [], stretches: [] }).rise, null);
  assertEquals([middle([3, 1, 2]), middle([4, 1, 2, 3]), middle([])], [2, 2.5, null]);
  const over = [100, 100, 120, 120, 90, 101, 130];
  const r = readTrends({ weeks: weeks(over), trends: [row(over, 5, null)] }, 20, 7);
  assertEquals(r.stretches.map((s) => [s.kind, s.weeks]), [['under', 1], ['trend', 1]]);
  assertEquals(weeksBetween('2021-01-01', '2021-03-05'), 9);
});

Deno.test('the list has a stock once, by its best trend of those asked for', () => {
  const c = (symbol: string, setup: string, rise: number, outcome: ListedCase['outcome'], sector = 'Steel'): ListedCase => ({ symbol, market: `${symbol}_NS`, sector, setups: ['vcp'], start: setup, setup, outcome, rise });
  const all = [c('AAA', '2020-05-01', 60, 'winner'), c('AAA', '2021-05-01', 200, 'winner'), c('AAA', '2022-05-01', 4, 'failure'), c('BBB', '2021-02-01', 80, 'winner', 'Paints'), c('CCC', '2021-02-01', 30, 'between')];
  const of = (f: object) => stocksOf(all, { ...NO_FILTER, ...f }).map((s) => [s.symbol, s.best.rise, s.trends]);
  assertEquals(of({}), [['AAA', 200, 3], ['BBB', 80, 1]]);
  assertEquals(of({ outcome: 'failure' }), [['AAA', 4, 1]]);
  assertEquals(of({ outcome: '' }).length, 3);
  assertEquals([of({ year: '2020' }), of({ sector: 'Paints' }), of({ text: 'steel' }), of({ kind: 'flat-base' })].map((l) => l.length), [1, 1, 1, 0]);
});

// ------------------------------------------------------------ drawn on the bars

/** The parts of a drawing, each with its own numbers: read as the engine reads them. */
function parts(d: { meta: string; values: Float64Array }, n: number): { row: string[]; values: number[] }[] {
  let at = 0;
  const take: Record<string, number> = { plot: n, volumes: n, rows: n, fill: n, candles: 6 * n, bg: n, line: 4, box: 4, label: 2, ribbon: 2, note: 3, pane: 0 };
  const out = d.meta.trimEnd().split('\n').map((l) => {
    const row = l.split('\t');
    const k = take[row[0]!]!;
    assert(k !== undefined, row[0]);
    const all = row[0] === 'plot' && row[6] === '1' ? 2 * k : row[0] === 'rows' ? k * row[1]!.split('\u001f').length : k;
    at += all;
    return { row, values: [...d.values.subarray(at - all, at)] };
  });
  assertEquals(at, d.values.length, 'every number has its part');
  return out;
}
const daily = Float64Array.from({ length: C.length * 5 }, (_, i) => FIRST - 4 * DAY + (Math.floor(i / 5) * 7 + (i % 5)) * DAY);
const theme = (n: string) => (n === 'background' ? '#ffffff' : '#112233');
const input = (look: Record<string, string>, time = daily, history = H) => ({ history: { ...history, quarters: [{ day: friday(12), end: '2021-03-31', sales: 20, profit: 2_500, source: 'real' as const }], years: [{ day: friday(5), end: '2020-03-31', sales: -8, profit: null, source: 'lag' as const }, { day: friday(13), end: '2021-03-31', sales: 1, profit: 1, source: 'lag' as const }] }, market: H.weeks.map((w, i) => ({ day: w.day, above20: 10 + i, above50: 20 + i, above200: null, up4: 30, down4: 12 })), time, high: time.map(() => 150), low: time.map(() => 90), close: time.map((_, i) => 100 + (i === 49 ? 1 : 0)), volume: time.map(() => 1), look, theme, tl: (s: string) => s });

Deno.test('a day falls in the bar it was in, on daily and weekly bars', () => {
  assertEquals([barOf(daily, friday(0)), barOf(daily, friday(1)), barOf(daily, '2020-12-01'), barOf(daily, '2030-01-01')], [4, 9, -1, daily.length - 1]);
  const weekly = Float64Array.from(C, (_, i) => FIRST - 4 * DAY + i * 7 * DAY);
  assertEquals([barOf(weekly, friday(0)), barOf(weekly, friday(3))], [0, 3]);
  assertEquals(rgba('#11223380'), 0x11223380);
  assertEquals([rgba('#ffffff'), rgba('#ffffff', 0.5), rgba('nonsense')], [0xffffffff, 0xffffff80, 0x808080ff]);
});

Deno.test('lines, words and strips stand on their bars, each part off when it is', () => {
  const all = drawTrends(input({ trMovers: '1', trBreadthV: 'lines', trGrowthV: 'columns' }));
  assertEquals(all.map((d) => d.id), ['ws', 'ws-trBreadth', 'ws-trMovers', 'ws-trGrowth']);
  const main = parts(all[0]!, daily.length);
  const labels = main.filter((p) => p.row[0] === 'label').map((p) => [p.row[6], p.values[0]]);
  // Fridays: a week's fifth bar.
  assertEquals(labels, [['×', 24], ['Start 1', 44], ['End 1', 94], ['Start', 104], ['•\u001fPocket pivot', 49], ['Top', 89]]);
  // Its rest's words belong to the rest's own stretch: the engine leaves them out where they do not fit it.
  assertEquals(main.filter((p) => p.row[0] === 'note').map((p) => [p.row[3], ...p.values]), [['rest 7 wks, −11%\u001f7 wks, −11%', 54, 89, 125]]);
  assertEquals(main.filter((p) => p.row[0] === 'ribbon').map((p) => p.row[3]!.split('\u001f')[0]), ['under, 2 wks', '× +4%, 2 wks', 'under, 2 wks', 'Trend 1  +47%  10 wks', 'under, 2 wks', 'over, 1 wk: too early to tell']);
  // The average stands on each week's last bar, joined between, and is not known before its first.
  const avg = main.find((p) => p.row[0] === 'plot')!.values;
  assertEquals([avg[13], avg[14], avg[17], avg.at(-1)], [NaN, 100, 100, 100]);
  const breadth = parts(all[1]!, daily.length).filter((p) => p.row[0] === 'plot');
  assertEquals(breadth.map((p) => p.row[7]), ['50-day']);
  assertAlmostEquals(breadth[0]!.values[6]!, 20.4);
  // Its lines go through every strip.
  assert(all.slice(1).every((d) => parts(d, daily.length).filter((p) => p.row[0] === 'line' && p.values[0] === 44).length === 1));
  // A day's count on its own day; a longer bar, its days' average.
  const movers = (time: typeof daily, k: number) => parts(drawTrends({ ...input({ trMovers: '1', trBreadthV: 'lines' }, time), market: [0, 1, 7].map((d, i) => ({ day: iso(FIRST + (d - 4) * DAY), above20: 1, above50: 40 + i, above200: 1, up4: 10 * (i + 1), down4: 12 })) })[k]!, time.length).filter((p) => p.row[0] === 'plot').map((p) => p.values.slice(0, 6));
  const weekly = Float64Array.from({ length: C.length }, (_, i) => FIRST - 4 * DAY + i * 7 * DAY);
  assertEquals([movers(daily, 2)[0], movers(weekly, 2)[0]!.slice(0, 2), movers(weekly, 1)[0]!.slice(0, 2)], [[10, 20, NaN, NaN, NaN, 30], [15, 30], [41, 42]]);
  const growth = parts(all[3]!, daily.length);
  assertEquals(growth.filter((p) => p.row[0] === 'note').map((p) => p.row[3]), ['−8% yr\u001f−8%', '+20%', '>+999%']);
  assert(growth.filter((p) => p.row[0] === 'box').every((p) => Math.abs(p.values[3]!) <= 150));
  // Bars stand on nought, which the scale holds whatever is in view.
  assert(growth.some((p) => p.row[1] === 'level' && p.values.every((v) => v === 0)) && growth.filter((p) => p.row[0] === 'box').every((p) => p.values[1] === 0));
  const off = Object.fromEntries(TREND_ITEMS.map((i) => [i.key, '0']));
  assertEquals(drawTrends(input(off)).map((d) => [d.id, d.meta, d.values.length]), [['ws', 'pane\t0\n', 0]]);
  // Without words the marks stay.
  assertEquals(parts(drawTrends(input({ trWords: '0' }))[0]!, daily.length).filter((p) => p.row[0] === 'label').map((p) => p.row[6]).filter((w) => !w!.startsWith('•')), ['▾']);
});

Deno.test('pocket pivots are the Pocket Pivot Volume indicator’s, on whatever bars the chart has', () => {
  // Down on 50, up on 40, over and over; then up on just as much, and on more.
  const close = Float64Array.from({ length: 24 }, (_, i) => 100 + (i % 2));
  const volume = close.map((_, i) => (i % 2 ? 40 : 50));
  [volume[5], volume[13], volume[17], volume[20]] = [60, 50, 51, 90];
  const marked = () => [...pocketPivots(close, volume)].flatMap((v, i) => (v ? [i] : []));
  // Bar 5 has too few before it; 21 and 23 come after a fall on 90.
  assertEquals(marked(), [17]);
  volume[20] = 50;
  volume[21] = 51;
  assertEquals(marked(), [17, 21]);
  // No bar of the ten fell: any that rose on volume.
  assertEquals([...pocketPivots(Float64Array.from({ length: 13 }, (_, i) => i), new Float64Array(13).fill(1))].slice(-2), [1, 1]);
  assertEquals(trendColour({}, TREND_ITEMS.find((i) => i.key === 'trPivot')!, themeReader({ background: '#ffffff', up: '#2962ff', down: '#f23645' })), themeInks(themeReader({ background: '#ffffff', up: '#2962ff', down: '#f23645' }))[19]);
});

Deno.test('Bull Snorts and loud volume are the indicator’s, and no snort is marked twice', () => {
  const n = 56;
  const close = Float64Array.from({ length: n }, (_, i) => 100 + (i % 2));
  const [high, low] = [close.map((c) => c + 1), close.map((c) => c - 1)];
  const volume = new Float64Array(n).fill(100);
  // 51: up on 4 times, closed at its high. 53: as loud, closed in the middle. 54: down on much. 55: up on the usual.
  [volume[51], volume[53], volume[54]] = [430, 500, 400];
  high[51] = close[51]!;
  const snorts = bullSnorts(high, low, close, volume);
  assertEquals([...snorts].flatMap((v, i) => (v ? [i] : [])), [51]);
  assertAlmostEquals(snorts[51]!, 430 / 106.6);
  assertEquals([...loudBars(close, volume)].flatMap((v, i) => (v ? [[i, v]] : [])), [[51, 1], [53, 1], [54, -1]]);
  const given = { ...input({}, daily.slice(0, n)), high, low, close, volume };
  const main = (look: Record<string, string>, more = {}) => parts(drawTrends({ ...given, look, ...more })[0]!, n);
  const squares = (ps: ReturnType<typeof main>) => ps.filter((p) => p.row[6]?.startsWith('■')).map((p) => p.values[0]);
  assertEquals([squares(main({})), squares(main({ trSnort: '0' })), squares(main({}, { snortsDrawn: true }))], [[51], [], []]);
  const bars = (look: Record<string, string>) => main(look).find((p) => p.row[0] === 'volumes')?.values;
  const colours = { trPivotC: '#0000ff', trLoudUpC: '#00ff00', trLoudDownC: '#ff0000' };
  assertEquals([51, 53, 54].map((i) => bars(colours)![i]), [0x0000ffff, 0x0000ffff, 0xff0000ff]);
  assertEquals([51, 53, 54].map((i) => bars({ ...colours, trPivot: '0' })![i]), [0x00ff00ff, 0x00ff00ff, 0xff0000ff]);
  assertEquals([bars({ trLoud: '0' }), bars({ ...colours, trLoudDown: '0' })![54] === bars(colours)![50]], [undefined, true]);
  // Its place among the indicator's settings: a test of ppv.frost (crates/frost-script ppv_tests) holds it.
  const set = (v: number) => `fx-tradoor.ppv:${[...new Array(SNORT_INPUT).fill(1), v, 3].join(':')}`;
  assertEquals([marksSnorts('ema:50,fx-tradoor.ppv', ''), marksSnorts(set(5), ''), marksSnorts(set(-5), ''), marksSnorts('fx-tradoor.ppv', 'volume,fx-tradoor.ppv'), marksSnorts('ema:50', '')], [true, true, false, false, false]);
});

Deno.test('the breadth in one: a score, rows of heat, or a word; the 4% movers as one figure', () => {
  const n = 12;
  const time = Float64Array.from({ length: n }, (_, i) => FIRST + i * DAY);
  const days = (f: (i: number) => [number | null, number | null, number | null, number, number]) => Array.from({ length: n }, (_, i) => { const [above20, above50, above200, up4, down4] = f(i); return { day: iso(FIRST + i * DAY), above20, above50, above200, up4, down4 }; });
  const flat = new Float64Array(n).fill(100);
  const strip = (look: Record<string, string>, f: Parameters<typeof days>[0], id: string) => parts(drawTrends({ ...input({}, time), high: flat, low: flat, close: flat, volume: flat, market: days(f), look: { trGoodC: '#0000ff', trPoorC: '#ff0000', trFalse: '0', trStart: '0', trEnd: '0', ...look } }).find((d) => d.id === id)!, n);
  // A score is the three's average, drawn from 50; none before all three are known.
  const score = strip({}, (i) => (i ? [90, 60, i < 6 ? 60 : 0] : [90, 60, null]) .concat([0, 0]) as never, 'ws-trBreadth').find((p) => p.row[0] === 'candles')!;
  const col = (k: number, i: number) => score.values[k * n + i];
  assertEquals([col(3, 0), col(0, 1), col(3, 1), col(4, 1), col(3, 6), col(1, 6), col(4, 5)], [NaN, 50, 70, 0x0000ffff, 50, 50, 0x0000ffff]);
  // Rows: the 20-day on top, pale by the half.
  const heat = strip({ trBreadthV: 'heat' }, () => [15, 50, 85, 0, 0], 'ws-trBreadth');
  const rows = heat.find((p) => p.row[0] === 'rows')!;
  assertEquals([rows.row[1], rows.values[0], rows.values[n], rows.values[2 * n]], ['20-day\u001f50-day\u001f200-day', 0xff0000ff, 0x0000ff00, 0x0000ffff]);
  assertEquals(heat.filter((p) => p.row[0] === 'plot').map((p) => [p.row[7], p.values[0]]), [['20-day', 15], ['50-day', 50], ['200-day', 85]]);
  // A word a stretch, one after the other to the last bar.
  const phases = strip({ trBreadthV: 'phase' }, (i) => [[60, 40, 60, 40][Math.floor(i / 3)]!, 50, i < 6 ? 50 : 49, 0, 0], 'ws-trBreadth').filter((p) => p.row[0] === 'ribbon');
  assertEquals(phases.map((p) => [p.row[3]!.split('\u001f')[0], p.row[4], ...p.values]), [['Strong', '0/1', 0, 3], ['Pullback', '0/1', 3, 6], ['Recovering', '0/1', 6, 9], ['Weak', '0/1', 9, 12]]);
  // One figure: up less down, by the day or over ten days.
  const net = (look: Record<string, string>) => strip({ trMovers: '1', ...look }, (i) => [1, 1, 1, i, 2], 'ws-trMovers');
  const cols = net({ trMoversV: 'columns' }).find((p) => p.row[0] === 'candles')!.values;
  assertEquals([cols[3 * n], cols[4 * n], cols[3 * n + 5], cols[4 * n + 5]], [-2, 0xff0000ff, 3, 0x0000ffff]);
  // Rows of heat: those up, those down, and the difference; the heaviest day in all of its colour.
  const busy = net({ trMoversV: 'heat' });
  const cells = busy.find((p) => p.row[0] === 'rows')!;
  assertEquals([cells.row[1], cells.values[11], cells.values[n], cells.values[2 * n], cells.values[2 * n + 11]], ['Up 4%\u001fDown 4%\u001fDelta', 0x0000ffff, 0xff0000ff, 0xff000039, 0x0000ffff]);
  assertEquals(busy.filter((p) => p.row[0] === 'plot').map((p) => p.values[11]), [11, 2, 9]);
  // The difference alone, or all three, over ten days: none before there are ten, the others by the day still.
  const heat10 = (v: string) => net({ trMoversV: v }).filter((p) => p.row[0] === 'plot').map((p) => [p.row[7], ...p.values.slice(8, 11)]);
  assertEquals(heat10('heatDelta'), [['Up 4%', 8, 9, 10], ['Down 4%', 2, 2, 2], ['Delta, 10 days', NaN, 2.5, 3.5]]);
  assertEquals(heat10('heatAll'), [['Up, 10 days', NaN, 4.5, 5.5], ['Down, 10 days', NaN, 2, 2], ['Delta, 10 days', NaN, 2.5, 3.5]]);
  const line = net({ trMoversV: 'line' });
  assertEquals(line.filter((p) => p.row[0] === 'plot')[1]!.values.slice(8, 11), [NaN, 2.5, 3.5]);
  assertEquals(line.find((p) => p.row[0] === 'fill')!.row.slice(1, 5), ['0', '1', '0', '1']);
});

Deno.test('growth is a cell a report with its figure, or pairs of columns of one width', () => {
  const g = (look: Record<string, string>) => parts(drawTrends(input({ trGoodC: '#0000ff', trPoorC: '#ff0000', ...look })).find((d) => d.id === 'ws-trGrowth')!, daily.length);
  const cells = g({}).filter((p) => p.row[0] === 'ribbon');
  // Sales over profit: the year before quarters are kept, then the quarter; a figure not known has no cell.
  assertEquals(cells.map((p) => [p.row[3]!.split('\u001f')[0], p.row[4], ...p.values]), [['−8% yr', '0/2', 29, 64], ['+20%', '0/2', 64, daily.length], ['>+999%', '1/2', 64, daily.length]]);
  assertEquals(g({ trSales: '0' }).filter((p) => p.row[0] === 'ribbon').map((p) => p.row[4]), ['0/1']);
  const wide = g({ trGrowthV: 'columns' }).filter((p) => p.row[0] === 'box').map((p) => Math.round((p.values[2]! - p.values[0]!) * 100));
  assert(wide.length === 3, String(wide));
});

Deno.test('bars that begin after a trend did, or end before it, draw what is in them alone', () => {
  const late = daily.slice(60);
  const main = parts(drawTrends(input({}, late))[0]!, late.length);
  assertEquals(main.filter((p) => p.row[0] === 'label').map((p) => p.row[6]).filter((w) => !w!.startsWith('•')), ['End 1', 'Start', 'Top']);
  assert(main.every((p) => !['line', 'box', 'ribbon', 'label'].includes(p.row[0]!) || p.values[0]! >= 0));
  // Bars that stop in the first trend: what came after stands nowhere, not on the last of them.
  const early = daily.slice(0, 60);
  const cut = parts(drawTrends(input({}, early))[0]!, early.length);
  assertEquals(cut.filter((p) => p.row[0] === 'label').map((p) => p.row[6]).filter((w) => !w!.startsWith('•')), ['×', 'Start 1']);
  assert(cut.every((p) => p.row[0] !== 'line' || p.values[0]! < 60));
  assertEquals(drawTrends(input({}, new Float64Array(0))), []);
});

Deno.test('years stand in for quarters only before the first of those', () => {
  assertEquals(growthsOf(input({}).history).map((g) => [g.day, g.yearly]), [[friday(5), true], [friday(12), false]]);
  assertEquals(ribbonWords({ kind: 'under', from: '', to: null, weeks: 43, trend: null }, (s) => s), ['under, 43 wks', 'under', '']);
});

Deno.test('every part has its keys, defaults and the theme’s colour until one is picked', () => {
  assert(TREND_KEYS.every((k) => /^tr/.test(k)) && new Set(TREND_KEYS).size === TREND_KEYS.length);
  assertEquals(keysOf('trends'), TREND_KEYS);
  assertEquals(DEFAULTS.trends, '0', 'off on an ordinary chart');
  assertEquals([limitOf({}), limitOf({ trLimit: '900' }), limitOf({ trLimit: '' }), restOf({ trRest: '9.4' }), restOf({ trRest: 'x' })], [20, 200, 20, 9, 7]);
  assertEquals(penOf({}, 'trOver', () => '#00ff00'), { colour: '#00ff0017', width: 1, line: 0 });
  assertEquals(penOf({ trStartC: '#abcdef80', trStartW: '3', trStartS: '2' }, 'trStart', theme), { colour: '#abcdef80', width: 3, line: 2 });
});

// ------------------------------------------------------------ what is kept, and what goes out

Deno.test('what the panel kept is read with every value checked', () => {
  const d = readStudy(undefined, 'binance-perp:BTCUSDT');
  assertEquals([d.mode, d.market, d.pick, d.list, d.facts, d.table, d.chart.timeframe], ['whole', '', null, true, true, true, '1d']);
  assertEquals(d.chart.chartTheme, { trends: '1', trades: '0', mine: '0', events: '0' });
  assertEquals(readStudy({}, 'index:AAA_NS').market, 'index:AAA_NS');
  const odd = readStudy({ mode: 'x', market: 'index:EYE_12_NSEI', pick: 'soon', list: false, filter: { outcome: 'rich', kind: 'vcp', text: 7, year: '2021' }, chart: { timeframe: '5m', studies: 4, log: false, chartTheme: { trends: '0', trStartC: '#ff0000', x: 5 } } }, 'index:AAA_NS');
  assertEquals([odd.mode, odd.market, odd.pick, odd.list, odd.filter], ['whole', 'index:AAA_NS', null, false, { text: '', outcome: 'both', kind: 'vcp', year: '2021', sector: '' }]);
  assertEquals([odd.chart.timeframe, odd.chart.studies, odd.chart.log, odd.chart.chartTheme], ['5m', '', false, { trends: '1', trStartC: '#ff0000' }]);
  assertEquals(['1w', '3d', '1M', 'soon', 7].map((timeframe) => readStudy({ chart: { timeframe } }, '').chart.timeframe), ['1w', '3d', '1M', '1d', '1d']);
  const again = readStudy(JSON.parse(JSON.stringify({ ...odd, chart: chartOf({ ...odd.chart, id: 'x', market: 'y' }) })), '');
  assertEquals(again, odd);
});

const S = Object.values(mock.stocks).map((s) => s.history) as unknown as History[];
Deno.test('the server’s own answer reads whole, and its file has every trend, with notes only when asked', () => {
  for (const h of S) {
    const read = readTrends(h, 20, 7);
    assertEquals(read.trends.length, h.trends.length);
    assert(read.trends.every((t) => !t.setup || t.setup.traits.length === TRAIT_IDS.length));
    // Stretches cover the weeks from the first average on without a gap or an overlap.
    read.stretches.slice(1).forEach((s, i) => assertEquals(s.from, read.stretches[i]!.to));
    const given = { history: h, read, limit: 20, rest: 7, notes: null };
    const text = studyText(given, '2026-12-26 09:00', '1.0');
    assert(!/undefined|NaN|\[object|My notes/.test(text), text.match(/.*(undefined|NaN|\[object|My notes).*/)?.[0]);
    const block = text.split('```csv trends\n')[1]!.split('```')[0]!.trim().split('\n');
    assertEquals(block.length, h.trends.length + 1);
    const csv = studyCsv(given).trim().split('\n');
    assertEquals([csv.length, new Set(csv.map((l) => l.replace(/"[^"]*"/g, '').split(',').length)).size], [h.trends.length + 1, 1]);
    const mine = studyText({ ...given, notes: { tags: ['leader'], note: 'one\ntwo', trends: { '2020-01-03': { tags: [], note: 'late' } } } }, '', '');
    assert(mine.includes('- The stock: leader. one / two') && mine.includes('- Trend begun 2020-01-03: late'));
  }
  assertEquals(studyFileName({ symbol: 'M&M', to: '2026-12-24' } as History, 'csv'), 'stonky-deep-dive-M_M-2026-12-24.csv');
});

Deno.test('a card’s figures of a setup’s day are the strips’ on that day', () => {
  const days = marketRows(mock.market.days)!;
  const at = (id: TraitId) => TRAIT_IDS.indexOf(id);
  let checked = 0;
  for (const { history, bars } of Object.values(mock.stocks)) {
    const h = history as unknown as History;
    const time = Float64Array.from(bars, (b) => b[0]!);
    const strips = drawTrends({ history: h, market: days, time, high: time, low: time, close: time, volume: time, look: { tr20: '1', tr200: '1', trBreadthV: 'lines', trGrowthV: 'columns' }, theme, tl: (s) => s });
    const plots = (id: string) => parts(strips.find((s) => s.id === id)!, time.length).filter((p) => p.row[0] === 'plot');
    const [breadth, growth] = [plots('ws-trBreadth'), plots('ws-trGrowth')];
    for (const t of h.trends.filter((t) => t.setup)) {
      const i = barOf(time, t.setup!.day);
      const same = (name: string, of: typeof breadth, ids: TraitId[]) => {
        const v = of.find((p) => p.row[7] === name)!.values[i]!;
        const card = ids.map((id) => t.setup!.traits[at(id)]).find((x) => x !== null && x !== undefined);
        if (card === undefined) return;
        assertAlmostEquals(v, Math.max(-150, Math.min(150, card)), 0.11, `${h.symbol} ${t.setup!.day} ${name}`);
        checked += 1;
      };
      same('20-day', breadth, ['above20']);
      same('50-day', breadth, ['above50']);
      same('200-day', breadth, ['above200']);
      same('Sales', growth, ['salesNow', 'salesYear']);
      same('Profit', growth, ['profitNow', 'profitYear']);
    }
  }
  assert(checked > 25, `${checked}`);
});

Deno.test('a disguised chart tells neither its name nor what came of it', () => {
  for (const t of mock.train) {
    const text = JSON.stringify(t.card);
    assert(!/winner|failure|outcome|_NS"|"(sector|industry)":"/.test(text));
    assertEquals(t.card.history.weeks.at(-1)!.day <= t.card.history.to, true);
    assertEquals(new Date(t.bars.at(-1)![0]!).toISOString().slice(0, 10), t.card.history.to);
  }
});

Deno.test('a replay knows the last day that is over where it stands, whatever the bars', () => {
  const at = (t: string) => lastFinished(Date.parse(t));
  // Daily bars, open at midnight UTC: the last one shown is the day itself; over a weekend, the days between.
  assertEquals([at('2024-06-01T00:00:00Z'), at('2024-06-03T00:00:00Z')], ['2024-05-31', '2024-06-02']);
  // 11:00 in India on 31 May; at that day's close; the next morning's first bar, at 09:15.
  assertEquals([at('2024-05-31T05:30:00Z'), at('2024-05-31T10:00:00Z'), at('2024-06-03T03:45:00Z')], ['2024-05-30', '2024-05-30', '2024-06-02']);
  // Weekly bars, open on Mondays; and a cursor on a Thursday, in the middle of one.
  assertEquals([at('2024-06-03T00:00:00Z'), at('2024-05-30T00:00:00Z')], ['2024-06-02', '2024-05-29']);
  // Late evening in London is the next day in India.
  assertEquals(at('2024-05-31T19:00:00Z'), '2024-05-31');
});
