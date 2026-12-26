import { assert, assertAlmostEquals, assertEquals } from 'jsr:@std/assert@1';
import { cellOf, cellTip, colName, colOld, columns, DEFAULT_SEASON, fromNse, nseYear, firstYear, lastTradingDay, nextSort, num, ordinal, periodCache, ranks, rankTable, readSeason, sortRows, step, storedSeason, table, usable, yearsOf, type Series } from './sector-season.ts';
import { newPanel, validate, type SectorsPanelState } from '../workspace/model.ts';

/** A close as the server sends it: the day's UTC midnight (bins/server sector_season.rs). */
const at = (y: number, m: number, d: number): number => Date.UTC(y, m, d);
const NOW = Date.UTC(2026, 11, 15, 6);

/** A series with each year's last close, from its first close on 2 Jan of `from`. */
function yearly(name: string, from: number, closes: number[], first = 100): Series {
  const rows: [number, number][] = [[at(from, 0, 2), first]];
  closes.forEach((c, i) => rows.push([at(from + i, 11, 31), c]));
  return { name, market: `index:${name}`, closes: rows };
}

Deno.test('a year runs from the last close of the year before; this year is YTD from last year’s last close', () => {
  const s = yearly('A', 2024, [110, 121, 133.1]);
  const { cols, rows } = table([s], { unit: 'year', year: null }, NOW);
  assertEquals(cols.map((c) => c.label), ['2024', '2025', '2026 YTD']);
  // 2024 from its own first close (2 Jan, kept: within the year's first days), then 10% a year.
  assertAlmostEquals(rows[0]!.cells[0]!.v!, 0.1);
  assertAlmostEquals(rows[0]!.cells[1]!.v!, 0.1);
  assertAlmostEquals(rows[0]!.cells[2]!.v!, 0.1);
  assertEquals(rows[0]!.cells[2]!.p!.baseT, at(2025, 11, 31));
});

Deno.test('a series that began part way through a period is blank there, not nought', () => {
  // Begins 15 July 2024: 2024 is blank, 2025 is whole.
  const s: Series = { name: 'Late', market: 'index:LATE', closes: [[at(2024, 6, 15), 100], [at(2024, 6, 31), 104], [at(2024, 11, 31), 120], [at(2025, 11, 31), 150]] };
  const by = periodCache(s.closes, NOW);
  assert(!usable(by('year').get(2024)!));
  assertEquals(cellOf(by, { kind: 'period', unit: 'year', year: 2024, slot: 0, label: '', partial: false, id: '' }).v, null);
  assertAlmostEquals(cellOf(by, { kind: 'period', unit: 'year', year: 2025, slot: 0, label: '', partial: false, id: '' }).v!, 0.25);
  // Its first month (from 15 July) blank too; August on is whole.
  assertEquals(cellOf(by, { kind: 'period', unit: 'month', year: 2024, slot: 6, label: '', partial: false, id: '' }).v, null);
  // Years before any series began are not columns at all.
  assertEquals(firstYear([s], NOW), 2025);
  // Its months from August 2024 are whole: 2024 can be picked for its months (F16).
  assertEquals(yearsOf([s], NOW), [2026, 2025, 2024]);
  // Before the series, a blank.
  assertEquals(cellOf(by, { kind: 'period', unit: 'year', year: 2019, slot: 0, label: '', partial: false, id: '' }).v, null);
});

Deno.test('months and quarters on India’s calendar, with the year’s total last', () => {
  const s: Series = { name: 'M', market: 'index:M', closes: [[at(2025, 0, 1), 100], [at(2025, 0, 31), 110], [at(2025, 1, 28), 99], [at(2025, 2, 31), 108.9], [at(2025, 5, 30), 120]] };
  const { cols, rows } = table([s], { unit: 'month', year: 2025 }, NOW);
  assertEquals(cols.length, 13);
  assertEquals(cols[12]!.label, 'Year');
  const v = rows[0]!.cells.map((c) => c.v);
  assertAlmostEquals(v[0]!, 0.1);
  assertAlmostEquals(v[1]!, -0.1);
  assertAlmostEquals(v[2]!, 0.1);
  // April and May had no close: blank. June runs from March's last close.
  assertEquals([v[3], v[4]], [null, null]);
  assertAlmostEquals(v[5]!, 120 / 108.9 - 1);
  const q = table([s], { unit: 'quarter', year: 2025 }, NOW);
  assertEquals(q.cols.map((c) => c.label), ['Q1', 'Q2', 'Q3', 'Q4', 'Year']);
  assertAlmostEquals(q.rows[0]!.cells[0]!.v!, 0.089);
  // This year's columns: the running month marked, the total called YTD.
  const now = columns({ unit: 'month', year: 2026 }, 2020, NOW);
  assertEquals(now[11]!.kind === 'period' && now[11]!.partial, true);
  assertEquals(now[12]!.label, 'YTD');
});

Deno.test('the average of all years: whole periods only, with how many years were up', () => {
  // March: +10% in 2023, −5% in 2024, +20% in 2025; March 2026 still running is left out.
  const closes: [number, number][] = [[at(2023, 0, 2), 100], [at(2023, 1, 28), 100], [at(2023, 2, 31), 110], [at(2024, 1, 29), 100], [at(2024, 2, 29), 95], [at(2025, 1, 28), 100], [at(2025, 2, 31), 120]];
  const now = Date.UTC(2026, 2, 10);
  closes.push([at(2026, 1, 27), 100], [at(2026, 2, 9), 150]);
  const by = periodCache(closes, now);
  const c = cellOf(by, { kind: 'avg', unit: 'month', slot: 2, label: 'Mar', id: '' });
  assertEquals([c.n, c.up, c.from, c.to], [3, 2, 2023, 2025]);
  assertAlmostEquals(c.v!, (0.1 - 0.05 + 0.2) / 3);
  // January 2023, the series' first month, is not a whole one: no January average at all.
  assertEquals(cellOf(by, { kind: 'avg', unit: 'month', slot: 0, label: 'Jan', id: '' }).v, null);
  const tip = cellTip('Nifty IT', { kind: 'avg', unit: 'month', slot: 2, label: 'Mar', id: '' }, c, 1, 14, 2);
  assert(tip.includes('Up in 2 of 3 years (67% of the time)'), tip);
  assert(tip.includes('Ranked 1st of 14 shown (2 hidden and not ranked)'), tip);
  assert(tip.includes('over 3 years (2023–2025)'), tip);
});

Deno.test('ranks: best first, ties share, blanks none; tint steps by fifths', () => {
  assertEquals(ranks([0.1, null, 0.3, 0.1, -0.2]), [2, null, 1, 2, 4]);
  assertEquals([1, 3, 4, 6, 8, 11, 14].map((r) => step(r, 14)), [4, 4, 3, 3, 2, 1, 0]);
  assertEquals(step(1, 1), 4);
  assertEquals(step(2, 2), 0);
  const rows = [yearly('A', 2024, [110, 100, 100]), yearly('B', 2024, [120, 100, 100]), yearly('C', 2025, [100, 100])].map((s) => table([s], { unit: 'year', year: null }, NOW, 2024).rows[0]!);
  const { rank, count } = rankTable(rows, 3);
  // C had not begun in 2024: two ranked there.
  assertEquals(count, [2, 3, 3]);
  assertEquals(rank.map((r) => r[0]), [2, 1, null]);
  // Hidden rows are not passed in, so they are not ranked.
  assertEquals(rankTable(rows.slice(1), 3).rank.map((r) => r[0]), [1, null]);
});

Deno.test('ordinals', () => {
  assertEquals([1, 2, 3, 4, 11, 12, 13, 21, 22, 23, 101, 111].map(ordinal), ['1st', '2nd', '3rd', '4th', '11th', '12th', '13th', '21st', '22nd', '23rd', '101st', '111th']);
});

Deno.test('sorting: by name, or a column best first then worst first, blanks last', () => {
  const r = (name: string, v: number | null) => ({ name, cells: [{ v }] });
  const rows = [r('b', 0.1), r('a', null), r('c', 0.3), r('d', -0.2)];
  const ids = ['y2025'];
  assertEquals(sortRows(rows, null, ids).map((x) => x.name), ['a', 'b', 'c', 'd']);
  assertEquals(sortRows(rows, { col: 'y2025', dir: 'desc' }, ids).map((x) => x.name), ['c', 'b', 'd', 'a']);
  assertEquals(sortRows(rows, { col: 'y2025', dir: 'asc' }, ids).map((x) => x.name), ['d', 'b', 'c', 'a']);
  assertEquals(sortRows(rows, { col: 'name', dir: 'desc' }, ids).map((x) => x.name), ['d', 'c', 'b', 'a']);
  // A column no longer shown: by name.
  assertEquals(sortRows(rows, { col: 'y2019', dir: 'desc' }, ids).map((x) => x.name), ['a', 'b', 'c', 'd']);
  assertEquals(nextSort(null, 's2'), { col: 's2', dir: 'desc' });
  assertEquals(nextSort({ col: 's2', dir: 'desc' }, 's2'), { col: 's2', dir: 'asc' });
  assertEquals(nextSort({ col: 's2', dir: 'asc' }, 's2'), null);
  assertEquals(nextSort(null, 'name'), { col: 'name', dir: 'asc' });
  assertEquals(nextSort({ col: 'name', dir: 'asc' }, 'name'), { col: 'name', dir: 'desc' });
});

Deno.test('settings read back checked, stored only where they differ', () => {
  assertEquals(readSeason(undefined), DEFAULT_SEASON);
  assertEquals(readSeason({ src: 'theme', unit: 'month', year: 2024, hidden: { theme: ['PSU', 'PSU', 7, ''], bogus: ['x'] }, sort: { col: 's3', dir: 'asc' } }), { src: 'theme', unit: 'month', year: 2024, hidden: { theme: ['PSU'] }, sort: { col: 's3', dir: 'asc' }, from: 'all' });
  assertEquals(readSeason({ src: 'nope', unit: 'week', year: 1.5, hidden: 'x', sort: { col: 99, dir: 'up' } }), DEFAULT_SEASON);
  assertEquals(storedSeason(DEFAULT_SEASON), {});
  assertEquals(storedSeason({ ...DEFAULT_SEASON, unit: 'quarter' }), { unit: 'quarter' });
});

Deno.test('a sectors panel keeps its seasonality view and settings through a layout save', () => {
  const p = newPanel('sectors') as SectorsPanelState;
  const raw = JSON.parse(JSON.stringify({ ...p, season: true, ss: { src: 'industry', hidden: { industry: ['Banks'] } } }));
  const doc = validate({ v: 1, name: 'x', root: { kind: 'tabs', id: 't', panels: [p.id], active: p.id }, panels: { [p.id]: raw }, links: {} });
  const back = doc!.panels[p.id] as SectorsPanelState;
  assertEquals(back.season, true);
  assertEquals(readSeason(back.ss).hidden, { industry: ['Banks'] });
  // Rotation and seasonality are one view at a time.
  const both = validate({ v: 1, name: 'x', root: { kind: 'tabs', id: 't', panels: [p.id], active: p.id }, panels: { [p.id]: { ...raw, rotation: true } }, links: {} })!.panels[p.id] as SectorsPanelState;
  assertEquals([both.season, both.rotation], [true, undefined]);
});

Deno.test('words', () => {
  assertEquals([num(0.1234), num(-0.03), num(0), num(-0.00001), num(null)], ['12.3', '−3.0', '0.0', '0.0', '']);
  assertEquals(colName({ kind: 'period', unit: 'month', year: 2025, slot: 2, label: 'Mar', partial: false, id: '' }), 'Mar 2025');
  assertEquals(colName({ kind: 'period', unit: 'year', year: 2026, slot: 0, label: '', partial: true, id: '' }), '2026 so far');
  assertEquals(colName({ kind: 'avg', unit: 'quarter', slot: 1, label: 'Q2', id: '' }), 'Q2, on average');
  const blank = cellTip('X', { kind: 'period', unit: 'year', year: 2019, slot: 0, label: '', partial: false, id: '' }, { v: null }, null, 3, 0);
  assert(blank.includes('No figure'));
});

Deno.test('the average of all years leaves out a month that ran from an earlier month’s close (no closes the month before)', () => {
  // June +10% in 2023 and 2025; 2024 has no closes in April and May (a stock suspended, an index not published),
  // so its June runs from March's close: a three-month move, not June's.
  const closes: [number, number][] = [[at(2023, 0, 2), 100], [at(2023, 4, 31), 100], [at(2023, 5, 30), 110], [at(2024, 2, 29), 100], [at(2024, 5, 28), 160], [at(2025, 4, 30), 100], [at(2025, 5, 30), 110]];
  const by = periodCache(closes, NOW);
  assert(by('month').get(2024 * 12 + 5)!.gap);
  const c = cellOf(by, { kind: 'avg', unit: 'month', slot: 5, label: 'Jun', id: '' });
  assertEquals([c.n, c.up, c.from, c.to], [2, 2, 2023, 2025]);
  assertAlmostEquals(c.v!, 0.1);
  // June 2024's own cell is still shown, saying what it ran from.
  const jun = cellOf(by, { kind: 'period', unit: 'month', year: 2024, slot: 5, label: 'Jun', partial: false, id: '' });
  assertAlmostEquals(jun.v!, 0.6);
  assert(cellTip('X', { kind: 'period', unit: 'month', year: 2024, slot: 5, label: 'Jun', partial: false, id: '' }, jun, 1, 3, 0).includes('There is no price data for the period before'));
});

Deno.test('the years chooser works the first year out once, not once a year', () => {
  let reads = 0;
  const s = yearly('A', 2016, [110, 121, 133.1, 140, 150, 160, 170, 180, 190, 200, 210]);
  const counted: Series = { ...s, closes: new Proxy(s.closes, { get: (t, k, r) => (k === 'map' && reads++, Reflect.get(t, k, r)) }) };
  assertEquals(yearsOf([counted], NOW).length, 11);
  assert(reads <= 2, `${reads} passes over the closes`);
});

Deno.test('F15: a month is whole only once the data reaches its last trading day, not by the wall clock', () => {
  // Today 5 Dec 2026, but the newest file read is 20 Nov: November is not over in the data.
  const now = Date.UTC(2026, 11, 5, 6);
  const closes: [number, number][] = [[at(2026, 0, 1), 100], [at(2026, 8, 30), 100], [at(2026, 9, 30), 110], [at(2026, 10, 20), 121]];
  const by = periodCache(closes, now, at(2026, 10, 20));
  assert(!by('month').get(2026 * 12 + 9)!.partial, 'October: a later month has data');
  assert(by('month').get(2026 * 12 + 10)!.partial, 'November: data only to the 20th');
  assert(by('quarter').get(2026 * 4 + 3)!.partial);
  // November is left out of November's average.
  assertEquals(cellOf(by, { kind: 'avg', unit: 'month', slot: 10, label: 'Nov', id: '' }).v, null);
  // Its column says it is still running; October's does not.
  const cols = columns({ unit: 'month', year: 2026 }, 2020, now, at(2026, 10, 20));
  assertEquals([cols[9]!.kind === 'period' && cols[9]!.partial, cols[10]!.kind === 'period' && cols[10]!.partial], [false, true]);
  // Data to the month's last trading day (30 Nov 2026 is a Monday): whole.
  assert(!periodCache([...closes, [at(2026, 10, 30), 125]], now, at(2026, 10, 30))('month').get(2026 * 12 + 10)!.partial);
});

Deno.test('F15: a year whose 31 December is a holiday or a weekend is whole on its last trading day', () => {
  // 31 Dec 2027 is a Friday; say it is a holiday: the 30th is the year's last trading day.
  const holiday = (day: number) => day === at(2027, 11, 31) / 86_400_000;
  assertEquals(lastTradingDay('year', 2027, 0, holiday), at(2027, 11, 30) / 86_400_000);
  assertEquals(lastTradingDay('year', 2027, 0, () => false), at(2027, 11, 31) / 86_400_000);
  // 31 Dec 2028 is a Sunday: the 29th, a Friday.
  assertEquals(lastTradingDay('month', 2028, 11, () => false), at(2028, 11, 29) / 86_400_000);
  assertEquals(lastTradingDay('quarter', 2028, 3, () => false), at(2028, 11, 29) / 86_400_000);
  // On 2 Jan 2029 with no January file yet, 2028 is whole: its data reaches the 29th.
  const now = Date.UTC(2029, 0, 2, 6);
  const closes: [number, number][] = [[at(2027, 0, 1), 100], [at(2027, 11, 31), 110], [at(2028, 11, 29), 121]];
  const y = periodCache(closes, now, at(2028, 11, 29))('year').get(2028)!;
  assert(!y.partial);
  const cols = columns({ unit: 'year', year: null }, 2027, now, at(2028, 11, 29));
  assertEquals(cols.map((c) => [c.label, c.kind === 'period' && c.partial]), [['2027', false], ['2028', false], ['2029 YTD', true]]);
});

Deno.test('F16: a history starting mid-year can pick that year for its months', () => {
  const s: Series = { name: 'Apr', market: 'index:APR', closes: [[at(2024, 3, 1), 100], [at(2024, 3, 30), 104], [at(2024, 4, 31), 110], [at(2024, 11, 31), 120], [at(2025, 11, 31), 150]] };
  assertEquals(firstYear([s], NOW), 2025);
  assertEquals(yearsOf([s], NOW), [2026, 2025, 2024]);
});

Deno.test('F17: the years view sorts by a year, not a column position, and keeps it into a new year', () => {
  const s = [yearly('A', 2024, [110, 100, 130]), yearly('B', 2024, [120, 90, 100])];
  const sort = { col: 'y2025', dir: 'desc' as const };
  const dec = table(s, { unit: 'year', year: null }, NOW);
  assertEquals(sortRows(dec.rows, sort, dec.cols.map((c) => c.id)).map((r) => r.name), ['A', 'B']);
  // On 1 Jan 2027 a column is added at the right: 2025 is still 2025.
  const jan = table(s, { unit: 'year', year: null }, Date.UTC(2027, 0, 1, 6));
  assertEquals(jan.cols.map((c) => c.id), ['y2024', 'y2025', 'y2026', 'ytd']);
  assertEquals(sortRows(jan.rows, sort, jan.cols.map((c) => c.id)).map((r) => r.name), ['A', 'B']);
  // YTD follows the running year.
  assertEquals(dec.cols.at(-1)!.id, 'ytd');
  // Old settings (a column position): in months and quarters the same column; in years dropped.
  assertEquals(readSeason({ unit: 'month', sort: { col: 3, dir: 'asc' } }).sort, { col: 's3', dir: 'asc' });
  assertEquals(readSeason({ unit: 'quarter', sort: { col: 4, dir: 'asc' } }).sort, { col: 'total', dir: 'asc' });
  assertEquals(readSeason({ sort: { col: 1, dir: 'asc' } }).sort, null);
  assertEquals(readSeason({ sort: { col: -1, dir: 'desc' } }).sort, { col: 'name', dir: 'desc' });
  assertEquals(readSeason({ sort: { col: 'y1850x', dir: 'desc' } }).sort, null);
  assertEquals(readSeason({ sort: { col: 'y2024', dir: 'desc' } }).sort, { col: 'y2024', dir: 'desc' });
});

/** Month ends from December 2015, +2% every December, +1% every other month, to 19 Dec 2026 (December so far +1.5%). */
function monthly(): [number, number][] {
  const out: [number, number][] = [[at(2015, 11, 31), 100]];
  let c = 100;
  for (let y = 2016; y <= 2026; y++) {
    for (let m = 0; m < 12; m++) {
      if (y === 2026 && m === 11) {
        out.push([at(2026, 11, 19), c * 1.015]);
        break;
      }
      c *= m === 11 ? 1.02 : 1.01;
      out.push([at(y, m + 1, 0), c]);
    }
  }
  return out;
}
const NSE_FROM = at(2018, 0, 1);
const DEC = { kind: 'avg' as const, unit: 'month' as const, slot: 11, label: 'Dec', id: 's11' };
const NOW19 = Date.UTC(2026, 11, 21, 6);

Deno.test('the average of all years shows the month running now beside it, never in it', () => {
  const by = periodCache(monthly(), NOW19, at(2026, 11, 19));
  const c = cellOf(by, DEC);
  assertEquals([c.n, c.up, c.from, c.to], [10, 10, 2016, 2025], 'December 2026 is not in the average');
  assertAlmostEquals(c.v!, 0.02);
  assertAlmostEquals(c.now!.ret, 0.015);
  assertEquals(c.now!.lastT, at(2026, 11, 19));
  const tip = cellTip('IT', { ...DEC }, c, 2, 9, 0);
  assert(tip.includes('IT: +1.5% so far this December (to 19 Dec). The December average is +2.0%, up in 10 of 10 years.'), tip);
  assert(tip.includes('without the current one until it ends'), tip);
  // Other months: no "now".
  assertEquals(cellOf(by, { ...DEC, slot: 10, label: 'Nov', id: 's10' }).now, undefined);
  // Quarters alike: Q4 so far is October and November's +1% each and December's +1.5%.
  const q = cellOf(by, { kind: 'avg', unit: 'quarter', slot: 3, label: 'Q4', id: 's3' });
  assertAlmostEquals(q.now!.ret, 1.01 * 1.01 * 1.015 - 1);
  assertEquals(q.n, 10);
  assert(cellTip('IT', { kind: 'avg', unit: 'quarter', slot: 3, label: 'Q4', id: 's3' }, q, null, 0, 0).includes('so far this Q4'));
  // December whole in the data (its last trading day read): in the average, no "now".
  const done = [...monthly().slice(0, -1), [at(2026, 11, 31), 0] as [number, number]];
  done[done.length - 1]![1] = done[done.length - 2]![1] * 1.02;
  const whole = cellOf(periodCache(done, Date.UTC(2027, 0, 1, 6), at(2026, 11, 31)), DEC);
  assertEquals([whole.n, whole.now], [11, undefined]);
  // A series with no whole December yet: a blank average, the month so far still said.
  const young = cellOf(periodCache([[at(2026, 10, 30), 100], [at(2026, 11, 19), 103]], NOW19, at(2026, 11, 19)), DEC);
  assertEquals(young.v, null);
  assertAlmostEquals(young.now!.ret, 0.03);
  assert(cellTip('New', DEC, young, null, 0, 0).includes('There is no full December to average yet'));
});

Deno.test('years before NSE’s own files (Dhan’s) are marked, and can be left out', () => {
  const closes = monthly();
  const by = periodCache(closes, NOW19, at(2026, 11, 19));
  const year = (y: number) => ({ kind: 'period' as const, unit: 'year' as const, year: y, slot: 0, label: String(y), partial: false, id: `y${y}` });
  assertEquals(cellOf(by, year(2017), NSE_FROM).old, 1);
  assertEquals(cellOf(by, year(2018), NSE_FROM).old, undefined, '2018 is NSE’s, though it runs from Dhan’s last close of 2017');
  assertEquals(cellOf(by, year(2017)).old, undefined, 'not marked unless asked');
  assertEquals([colOld(year(2017), NSE_FROM), colOld(year(2018), NSE_FROM), colOld(DEC, NSE_FROM), colOld(year(2017), null)], [true, false, false, false]);
  assert(cellTip('IT', year(2017), cellOf(by, year(2017), NSE_FROM), 1, 3, 0).includes('Uses Dhan’s daily bars'));
  // An average says how many of its years are Dhan's.
  const avg = cellOf(by, DEC, NSE_FROM);
  assertEquals(avg.old, 2);
  assert(cellTip('IT', DEC, avg, 1, 3, 0).includes('2 of the 10 years use Dhan’s daily bars'));
  // "From 2018": the closes before left out but the last (2018's base): 2018 is the first year, December 2017 blank.
  const cut = fromNse(closes, NSE_FROM);
  assertEquals([cut[0]![0], cut[1]![0]], [at(2017, 11, 31), at(2018, 0, 31)]);
  assertEquals(firstYear([{ name: 'IT', market: 'index:X', closes: cut }], NOW19), 2018);
  assertEquals(yearsOf([{ name: 'IT', market: 'index:X', closes: cut }], NOW19).at(-1), 2018);
  const byCut = periodCache(cut, NOW19, at(2026, 11, 19));
  assertAlmostEquals(cellOf(byCut, year(2018)).v!, 1.01 ** 11 * 1.02 - 1);
  assertEquals(cellOf(byCut, DEC).n, 8, 'Decembers 2018 to 2025');
  assertEquals(fromNse(closes, null), closes);
  assertEquals(fromNse([[at(2016, 0, 1), 1], [at(2017, 0, 1), 2]], NSE_FROM), [[at(2017, 0, 1), 2]]);
  assertEquals(nseYear(NSE_FROM), 2018);
  // The chooser kept with the layout; anything else is All.
  assertEquals(readSeason({ from: 'nse' }).from, 'nse');
  assertEquals(readSeason({ from: 'x' }).from, 'all');
  assertEquals(storedSeason({ ...DEFAULT_SEASON, from: 'nse' }), { from: 'nse' });
  assertEquals(storedSeason(DEFAULT_SEASON), {});
});
