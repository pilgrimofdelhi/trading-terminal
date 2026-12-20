import { assert, assertAlmostEquals, assertEquals } from 'jsr:@std/assert@1';
import { cellOf, cellTip, colName, columns, DEFAULT_SEASON, firstYear, nextSort, num, ordinal, periodCache, ranks, rankTable, readSeason, sortRows, step, storedSeason, table, usable, yearsOf, type Series } from './sector-season.ts';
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
  assertEquals(cellOf(by, { kind: 'period', unit: 'year', year: 2024, slot: 0, label: '', partial: false }).v, null);
  assertAlmostEquals(cellOf(by, { kind: 'period', unit: 'year', year: 2025, slot: 0, label: '', partial: false }).v!, 0.25);
  // Its first month (from 15 July) blank too; August on is whole.
  assertEquals(cellOf(by, { kind: 'period', unit: 'month', year: 2024, slot: 6, label: '', partial: false }).v, null);
  // Years before any series began are not columns at all.
  assertEquals(firstYear([s], NOW), 2025);
  assertEquals(yearsOf([s], NOW), [2026, 2025]);
  // Before the series, a blank.
  assertEquals(cellOf(by, { kind: 'period', unit: 'year', year: 2019, slot: 0, label: '', partial: false }).v, null);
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
  const c = cellOf(by, { kind: 'avg', unit: 'month', slot: 2, label: 'Mar' });
  assertEquals([c.n, c.up, c.from, c.to], [3, 2, 2023, 2025]);
  assertAlmostEquals(c.v!, (0.1 - 0.05 + 0.2) / 3);
  // January 2023, the series' first month, is not a whole one: no January average at all.
  assertEquals(cellOf(by, { kind: 'avg', unit: 'month', slot: 0, label: 'Jan' }).v, null);
  const tip = cellTip('Nifty IT', { kind: 'avg', unit: 'month', slot: 2, label: 'Mar' }, c, 1, 14, 2);
  assert(tip.includes('Up in 2 of 3 years (67% of the time)'), tip);
  assert(tip.includes('1st of 14 shown (2 hidden, not ranked)'), tip);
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
  assertEquals(sortRows(rows, null).map((x) => x.name), ['a', 'b', 'c', 'd']);
  assertEquals(sortRows(rows, { col: 0, dir: 'desc' }).map((x) => x.name), ['c', 'b', 'd', 'a']);
  assertEquals(sortRows(rows, { col: 0, dir: 'asc' }).map((x) => x.name), ['d', 'b', 'c', 'a']);
  assertEquals(sortRows(rows, { col: -1, dir: 'desc' }).map((x) => x.name), ['d', 'c', 'b', 'a']);
  assertEquals(nextSort(null, 2), { col: 2, dir: 'desc' });
  assertEquals(nextSort({ col: 2, dir: 'desc' }, 2), { col: 2, dir: 'asc' });
  assertEquals(nextSort({ col: 2, dir: 'asc' }, 2), null);
  assertEquals(nextSort(null, -1), { col: -1, dir: 'asc' });
  assertEquals(nextSort({ col: -1, dir: 'asc' }, -1), { col: -1, dir: 'desc' });
});

Deno.test('settings read back checked, stored only where they differ', () => {
  assertEquals(readSeason(undefined), DEFAULT_SEASON);
  assertEquals(readSeason({ src: 'theme', unit: 'month', year: 2024, hidden: { theme: ['PSU', 'PSU', 7, ''], bogus: ['x'] }, sort: { col: 3, dir: 'asc' } }), { src: 'theme', unit: 'month', year: 2024, hidden: { theme: ['PSU'] }, sort: { col: 3, dir: 'asc' } });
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
  assertEquals(colName({ kind: 'period', unit: 'month', year: 2025, slot: 2, label: 'Mar', partial: false }), 'Mar 2025');
  assertEquals(colName({ kind: 'period', unit: 'year', year: 2026, slot: 0, label: '', partial: true }), '2026 so far');
  assertEquals(colName({ kind: 'avg', unit: 'quarter', slot: 1, label: 'Q2' }), 'Q2, on average');
  const blank = cellTip('X', { kind: 'period', unit: 'year', year: 2019, slot: 0, label: '', partial: false }, { v: null }, null, 3, 0);
  assert(blank.includes('No figure'));
});

Deno.test('the average of all years leaves out a month that ran from an earlier month’s close (no closes the month before)', () => {
  // June +10% in 2023 and 2025; 2024 has no closes in April and May (a stock suspended, an index not published),
  // so its June runs from March's close: a three-month move, not June's.
  const closes: [number, number][] = [[at(2023, 0, 2), 100], [at(2023, 4, 31), 100], [at(2023, 5, 30), 110], [at(2024, 2, 29), 100], [at(2024, 5, 28), 160], [at(2025, 4, 30), 100], [at(2025, 5, 30), 110]];
  const by = periodCache(closes, NOW);
  assert(by('month').get(2024 * 12 + 5)!.gap);
  const c = cellOf(by, { kind: 'avg', unit: 'month', slot: 5, label: 'Jun' });
  assertEquals([c.n, c.up, c.from, c.to], [2, 2, 2023, 2025]);
  assertAlmostEquals(c.v!, 0.1);
  // June 2024's own cell is still shown, saying what it ran from.
  const jun = cellOf(by, { kind: 'period', unit: 'month', year: 2024, slot: 5, label: 'Jun', partial: false });
  assertAlmostEquals(jun.v!, 0.6);
  assert(cellTip('X', { kind: 'period', unit: 'month', year: 2024, slot: 5, label: 'Jun', partial: false }, jun, 1, 3, 0).includes('No closes in the period before'));
});

Deno.test('the years chooser works the first year out once, not once a year', () => {
  let reads = 0;
  const s = yearly('A', 2016, [110, 121, 133.1, 140, 150, 160, 170, 180, 190, 200, 210]);
  const counted: Series = { ...s, closes: new Proxy(s.closes, { get: (t, k, r) => (k === 'map' && reads++, Reflect.get(t, k, r)) }) };
  assertEquals(yearsOf([counted], NOW).length, 11);
  assert(reads <= 2, `${reads} passes over the closes`);
});
