/**
 * Sector seasonality: how each sector, industry, theme or NSE sector index
 * did by calendar year, quarter and month, and how it ranked against the
 * others in each column (the Sectors panel's Seasonality view,
 * panels/SectorSeason). The server sends each series' first close and every
 * month's last (bins/server sector_season.rs); the returns are worked out
 * here with the stock Seasonality's own period maths (lib/seasonality), on
 * India's calendar: a year's return runs from the last close of the year
 * before (YTD from last year's last close). A period is whole once the data
 * reaches its last trading day, or a later period has closes: not by the wall
 * clock, so a late file does not make a month half read look whole.
 *
 * NSE's own files start in 2018 (`nseFrom`); to the owner the server sends
 * older closes too, from Dhan's daily bars: a cell whose return runs from
 * before then is `old`. In the average of all years, the month or quarter
 * running now is shown beside the average (`now`), never in it. Pure: tested
 * in sector-season.test.ts.
 */
import { holidayOn } from './market-clock';
import { MONTHS, periods, QUARTERS, whole, type Period, type Unit } from './seasonality';

export type Source = 'nse' | 'sector' | 'industry' | 'theme';
export const SOURCES: readonly Source[] = ['nse', 'sector', 'industry', 'theme'];

/** A series as the server sends it: its closes `[ms, close]`, and the Stonky groups whose stocks stand for its members. */
export interface Series {
  name: string;
  market: string;
  closes: [number, number][];
  groups?: [string, string][];
}

/** India's days open at IST midnight: the server's `index:` days are on its calendar. */
export const TZ = 19_800_000;
const DAY = 86_400_000;

/** A column of the table. */
export type Col =
  /** A calendar period: a year, or a month or quarter of one (`unit` year: the year's total). */
  | { kind: 'period'; unit: Unit; year: number; slot: number; label: string; partial: boolean; id: string }
  /** A month's or quarter's average over every whole year. */
  | { kind: 'avg'; unit: Unit; slot: number; label: string; id: string };

/** A cell: its return (a fraction), and for an average how many years and how many up. */
export interface Cell {
  v: number | null;
  p?: Period;
  n?: number;
  up?: number;
  from?: number;
  to?: number;
  /** A period's: it starts before NSE's own files (its closes Dhan's). An average's: how many of its years do. */
  old?: number;
  /** An average's: the month or quarter running now, so far (left out of the average). */
  now?: Period;
}

export interface TableRow {
  name: string;
  market: string;
  groups: [string, string][];
  cells: Cell[];
}

/** What the table shows: a unit, and for months and quarters a year or the average of all (null). */
export interface View {
  unit: Unit;
  year: number | null;
}

const asBars = (closes: readonly (readonly number[])[]) => closes.map(([t, c]) => [t!, c!, c!, c!, c!]);

const startOf = (unit: Unit, year: number, slot: number): number => Date.UTC(year, unit === 'month' ? slot : unit === 'quarter' ? slot * 3 : 0, 1);

/**
 * Whether a period is shown. A series' first period runs from its own first
 * close, not the close before it: shown only when that close is within the
 * period's first few days (a year from 2 January), else blank, so a series
 * that began in July is not ranked on half a year.
 */
export function usable(p: Period): boolean {
  if (!p.first) return true;
  return p.firstT + TZ - startOf(p.unit, p.year, p.slot) < 6 * DAY;
}

/** The current year on India's calendar. */
export const yearNow = (now: number): number => new Date(now + TZ).getUTCFullYear();

const endMonth = (unit: Unit, slot: number) => (unit === 'month' ? slot : unit === 'quarter' ? slot * 3 + 2 : 11);

/**
 * A period's last NSE trading day (days since the epoch, India's calendar):
 * its last weekday that is not a holiday NSE lists. Holidays are listed only
 * from 2026: before then a holiday at a period's end keeps it running until
 * the next period's first close.
 */
export function lastTradingDay(unit: Unit, year: number, slot: number, holiday: (day: number) => unknown = holidayOn): number {
  let day = Date.UTC(year, endMonth(unit, slot) + 1, 0) / DAY;
  for (let i = 0; i < 14; i++, day--) {
    const wd = new Date(day * DAY).getUTCDay();
    if (wd !== 0 && wd !== 6 && !holiday(day)) break;
  }
  return day;
}

/** The day (days since the epoch, India's calendar) of a server's `asOf`. */
const dayOf = (t: number) => Math.floor((t + TZ) / DAY);

/** Whether the data, read to `asOf`, reaches a period's last trading day. */
const doneBy = (asOf: number, unit: Unit, year: number, slot: number) => dayOf(asOf) >= lastTradingDay(unit, year, slot);

/**
 * The periods of a series by unit, worked once. `asOf`: the newest day the
 * server read (else the series' own last close). A period is still running
 * (`partial`) unless the data reaches its last trading day or a later period
 * has closes.
 */
export function periodsOf(closes: readonly (readonly number[])[], unit: Unit, now: number, asOf?: number | null): Map<number, Period> {
  const out = new Map<number, Period>();
  const ps = periods(asBars(closes), unit, TZ, now);
  const newest = asOf ?? ps.at(-1)?.lastT;
  ps.forEach((p, i) => {
    p.partial = i === ps.length - 1 && newest !== undefined && !doneBy(newest, unit, p.year, p.slot);
    out.set(p.key, p);
  });
  return out;
}

const keyOf = (unit: Unit, year: number, slot: number) => (unit === 'month' ? year * 12 + slot : unit === 'quarter' ? year * 4 + slot : year);
const slotLabels = (unit: Unit): readonly string[] => (unit === 'month' ? MONTHS : unit === 'quarter' ? QUARTERS : []);

/**
 * The columns of a view, years from `first` to now. A column is still running
 * (`partial`) until the data, read to `asOf`, reaches its last trading day;
 * without `asOf`, the period today is in. `id`: what a sort keeps, the same
 * column whatever the year (`y2025`, `ytd` this year's, `s3` a month or
 * quarter, `total` a year's).
 */
export function columns(view: View, first: number, now: number, asOf?: number | null): Col[] {
  const cur = yearNow(now);
  const nowMonth = new Date(now + TZ).getUTCMonth();
  const running = (unit: Unit, year: number, slot: number) => (asOf == null ? year === cur && (unit === 'year' || slot === (unit === 'month' ? nowMonth : Math.floor(nowMonth / 3))) : !doneBy(asOf, unit, year, slot));
  if (view.unit === 'year') {
    const out: Col[] = [];
    for (let y = first; y <= cur; y++) {
      const partial = running('year', y, 0);
      out.push({ kind: 'period', unit: 'year', year: y, slot: 0, label: partial ? `${y} YTD` : String(y), partial, id: y === cur ? 'ytd' : `y${y}` });
    }
    return out;
  }
  const labels = slotLabels(view.unit);
  if (view.year === null) return labels.map((label, slot) => ({ kind: 'avg', unit: view.unit, slot, label, id: `s${slot}` }));
  const y = view.year;
  const cols: Col[] = labels.map((label, slot) => ({ kind: 'period', unit: view.unit, year: y, slot, label, partial: running(view.unit, y, slot), id: `s${slot}` }));
  const partial = running('year', y, 0);
  cols.push({ kind: 'period', unit: 'year', year: y, slot: 0, label: partial ? 'YTD' : 'Year', partial, id: 'total' });
  return cols;
}

/**
 * A series' cell in a column. `nseFrom`: when NSE's own files start (the
 * server's `nseFrom`); a return from a close before it is `old`.
 */
export function cellOf(by: (unit: Unit) => Map<number, Period>, col: Col, nseFrom?: number | null): Cell {
  // A period that starts before NSE's files: its closes are Dhan's (as `colOld` marks its column).
  const isOld = (p: Period) => nseFrom != null && startOf(p.unit, p.year, p.slot) < nseFrom;
  if (col.kind === 'period') {
    const p = by(col.unit).get(keyOf(col.unit, col.year, col.slot));
    return p && usable(p) ? { v: p.ret, p, ...(isOld(p) ? { old: 1 } : {}) } : { v: null };
  }
  // Whole periods, each over its own month or quarter: one that ran from an earlier one's close
  // (none the period before: a stock suspended, an index not published) is a longer move, left out.
  // The one running now is never in the average: shown beside it.
  const xs: Period[] = [];
  let now: Period | undefined;
  for (const p of by(col.unit).values()) {
    if (p.slot !== col.slot) continue;
    if (whole(p) && !p.gap) xs.push(p);
    else if (p.partial && usable(p)) now = p;
  }
  const extra = now ? { now } : {};
  if (!xs.length) return { v: null, ...extra };
  const v = xs.reduce((a, p) => a + p.ret, 0) / xs.length;
  const old = xs.filter(isOld).length;
  return { v, n: xs.length, up: xs.filter((p) => p.ret > 0).length, from: Math.min(...xs.map((p) => p.year)), to: Math.max(...xs.map((p) => p.year)), ...(old ? { old } : {}), ...extra };
}

/** Whether a column's period starts before NSE's own files (`nseFrom`): its figures are from Dhan's daily bars. */
export const colOld = (col: Col, nseFrom: number | null | undefined): boolean => col.kind === 'period' && nseFrom != null && startOf(col.unit, col.year, col.slot) < nseFrom;

/**
 * Closes from NSE's own files on (`nseFrom`): the History chooser's "From
 * 2018". The last close before stays, as the base the first month and year
 * run from (with month ends only, NSE's first day itself is not among them):
 * 2018 shows, as it does from NSE's files alone.
 */
export function fromNse(closes: [number, number][], nseFrom: number | null | undefined): [number, number][] {
  if (nseFrom == null) return closes;
  const i = closes.findIndex(([t]) => t >= nseFrom);
  return i < 0 ? closes.slice(-1) : closes.slice(Math.max(0, i - 1));
}

/** The year NSE's own files start in, from the server's `nseFrom`. */
export const nseYear = (nseFrom: number): number => new Date(nseFrom + TZ).getUTCFullYear();

/** A series' periods, each unit worked out the first time it is asked for. */
export function periodCache(closes: readonly (readonly number[])[], now: number, asOf?: number | null): (unit: Unit) => Map<number, Period> {
  const kept = new Map<Unit, Map<number, Period>>();
  return (unit) => {
    let m = kept.get(unit);
    if (!m) kept.set(unit, (m = periodsOf(closes, unit, now, asOf)));
    return m;
  };
}

/** The first year any series has a shown return over `unit` (a whole year's, or any month's). */
function firstOf(series: readonly Series[], now: number, unit: Unit): number {
  let first = yearNow(now);
  for (const s of series) {
    for (const p of periodsOf(s.closes, unit, now).values()) {
      if (usable(p)) {
        first = Math.min(first, p.year);
        break;
      }
    }
  }
  return first;
}

/** The first year any series has a shown yearly return: the years view's first column. */
export const firstYear = (series: readonly Series[], now: number): number => firstOf(series, now, 'year');

/** The years any series has a shown month in, newest first: for the year chooser (a history from April has that year's months). */
export function yearsOf(series: readonly Series[], now: number): number[] {
  const out: number[] = [];
  const first = firstOf(series, now, 'month');
  for (let y = yearNow(now); y >= first; y--) out.push(y);
  return out;
}

/** The table: a row a series, a cell a column. `asOf`: the newest day the server read; `nseFrom`: when NSE's own files start. */
export function table(series: readonly Series[], view: View, now: number, first = firstYear(series, now), asOf?: number | null, nseFrom?: number | null): { cols: Col[]; rows: TableRow[] } {
  const cols = columns(view, first, now, asOf);
  const rows = series.map((s) => {
    const by = periodCache(s.closes, now, asOf);
    return { name: s.name, market: s.market, groups: s.groups ?? [], cells: cols.map((c) => cellOf(by, c, nseFrom)) };
  });
  return { cols, rows };
}

// ---------------------------------------------------------------- ranks

/** Each value's rank, best (highest) first: 1, 2, 2, 4 for ties; none for none. */
export function ranks(values: readonly (number | null)[]): (number | null)[] {
  return values.map((v) => (v === null || !Number.isFinite(v) ? null : 1 + values.filter((w) => w !== null && Number.isFinite(w) && w > v).length));
}

/** How many tint steps: fifths of the ranks. */
export const STEPS = 5;

/** A rank's tint step: STEPS − 1 the best fifth, 0 the worst fifth. */
export function step(rank: number, count: number): number {
  if (count <= 1) return STEPS - 1;
  const q = (rank - 1) / (count - 1);
  return Math.max(0, Math.min(STEPS - 1, STEPS - 1 - Math.floor(q * STEPS - 1e-9)));
}

/** The ranks of the rows shown, column by column. */
export function rankTable(rows: readonly TableRow[], ncols: number): { rank: (number | null)[][]; count: number[] } {
  const rank: (number | null)[][] = rows.map(() => []);
  const count: number[] = [];
  for (let c = 0; c < ncols; c++) {
    const vs = rows.map((r) => r.cells[c]?.v ?? null);
    const rs = ranks(vs);
    count.push(vs.filter((v) => v !== null).length);
    rs.forEach((r, i) => (rank[i]![c] = r));
  }
  return { rank, count };
}

/** `1st`, `2nd`, `3rd`, `11th`, `22nd`. */
export function ordinal(n: number): string {
  const t = n % 100;
  if (t >= 11 && t <= 13) return `${n}th`;
  return `${n}${['th', 'st', 'nd', 'rd'][n % 10] ?? 'th'}`;
}

// ---------------------------------------------------------------- sorting

/** By name (`name`), or by a column's value, the column by its `id` (`y2025`, `ytd`, `s3`, `total`): not its place, which moves each new year. */
export interface Sort {
  col: string;
  dir: 'asc' | 'desc';
}

/** A column's id as a sort keeps it. */
const SORT_ID = /^(name|ytd|total|y\d{4}|s\d{1,2})$/;

/** A header clicked (`name`, or a column's id): a column best first, then worst first, then back to by name. The name: A–Z, then Z–A. */
export function nextSort(cur: Sort | null, col: string): Sort | null {
  if (col === 'name') return cur?.col === 'name' && cur.dir === 'asc' ? { col, dir: 'desc' } : { col, dir: 'asc' };
  if (!cur || cur.col !== col) return { col, dir: 'desc' };
  return cur.dir === 'desc' ? { col, dir: 'asc' } : null;
}

/** Rows in the order asked; blanks last whichever way; ties by name. `ids`: the columns' ids, in the cells' order; a column not shown sorts by name. */
export function sortRows<R extends { name: string; cells: Cell[] }>(rows: readonly R[], sort: Sort | null, ids: readonly string[]): R[] {
  const byName = (a: R, b: R) => a.name.localeCompare(b.name);
  const out = [...rows];
  const c = sort ? ids.indexOf(sort.col) : -1;
  if (!sort || (sort.col !== 'name' && c < 0)) return out.sort(byName);
  if (sort.col === 'name') return out.sort((a, b) => (sort.dir === 'asc' ? byName(a, b) : byName(b, a)));
  return out.sort((a, b) => {
    const x = a.cells[c]?.v ?? null;
    const y = b.cells[c]?.v ?? null;
    if (x === null || y === null) return x === null && y === null ? byName(a, b) : x === null ? 1 : -1;
    return (sort.dir === 'asc' ? x - y : y - x) || byName(a, b);
  });
}

// ---------------------------------------------------------------- settings

export interface SeasonSettings {
  src: Source;
  unit: Unit;
  /** Months and quarters: a year, or null for the average of all years. */
  year: number | null;
  /** The rows hidden, by name, per source. */
  hidden: Partial<Record<Source, string[]>>;
  sort: Sort | null;
  /** Every year there are closes for (`all`: Dhan's older ones too, to the owner), or only from NSE's own files (`nse`, 2018 on). */
  from: 'all' | 'nse';
}

export const DEFAULT_SEASON: SeasonSettings = { src: 'nse', unit: 'year', year: null, hidden: {}, sort: null, from: 'all' };

/** Names hidden at most per source, and their length: what a layout stores stays small. */
const HIDDEN_MAX = 300;

/** Stored settings, every value checked: what is missing or wrong is the default. */
export function readSeason(raw: unknown): SeasonSettings {
  const s: SeasonSettings = { ...DEFAULT_SEASON, hidden: {} };
  if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) return s;
  const r = raw as Record<string, unknown>;
  if (SOURCES.includes(r.src as Source)) s.src = r.src as Source;
  if (r.unit === 'month' || r.unit === 'quarter') s.unit = r.unit;
  if (r.from === 'nse') s.from = 'nse';
  if (Number.isInteger(r.year) && (r.year as number) >= 1990 && (r.year as number) <= 2200) s.year = r.year as number;
  if (r.hidden && typeof r.hidden === 'object' && !Array.isArray(r.hidden)) {
    for (const src of SOURCES) {
      const list = (r.hidden as Record<string, unknown>)[src];
      if (Array.isArray(list)) {
        const names = list.filter((n): n is string => typeof n === 'string' && n.length > 0 && n.length <= 120).slice(0, HIDDEN_MAX);
        if (names.length) s.hidden[src] = [...new Set(names)];
      }
    }
  }
  const sort = r.sort as Record<string, unknown> | null | undefined;
  if (sort && typeof sort === 'object' && (sort.dir === 'asc' || sort.dir === 'desc')) {
    const col = typeof sort.col === 'string' ? (SORT_ID.test(sort.col) ? sort.col : null) : oldSortCol(sort.col, s.unit);
    if (col) s.sort = { col, dir: sort.dir };
  }
  return s;
}

/**
 * A sort stored by an older Stonky, as a column's place: the name's (−1); in
 * months and quarters a place is the same column whatever the year; in years
 * it is not (a new year moves them), so it is dropped.
 */
function oldSortCol(col: unknown, unit: Unit): string | null {
  if (col === -1) return 'name';
  if (!Number.isInteger(col) || unit === 'year') return null;
  const n = col as number;
  const slots = unit === 'month' ? 12 : 4;
  return n >= 0 && n < slots ? `s${n}` : n === slots ? 'total' : null;
}

/** Only what differs from the defaults, to store. */
export function storedSeason(s: SeasonSettings): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const k of Object.keys(DEFAULT_SEASON) as (keyof SeasonSettings)[]) {
    if (JSON.stringify(s[k]) !== JSON.stringify(DEFAULT_SEASON[k])) out[k] = s[k];
  }
  return out;
}

// ---------------------------------------------------------------- words

/** `+12.4`, `−3.0`: a return (a fraction) as signed per cent, without the sign of per cent (the table's head says %). */
export function num(v: number | null | undefined, decimals = 1): string {
  if (v == null || !Number.isFinite(v)) return '';
  const x = v * 100;
  const s = Math.abs(x).toFixed(decimals);
  if (Number(s) === 0) return (0).toFixed(decimals);
  return `${x < 0 ? '−' : ''}${s}`;
}

const signed = (v: number, d = 1) => `${v > 0 ? '+' : v < 0 ? '−' : ''}${Math.abs(v * 100).toFixed(d)}%`;
const dayText = (t: number) => new Date(t + TZ).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' });
const dayMonth = (t: number) => new Date(t + TZ).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', timeZone: 'UTC' });
const LONG_MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'];
const periodWord = (unit: Unit, slot: number) => (unit === 'month' ? LONG_MONTHS[slot]! : QUARTERS[slot]!);

/** The running month's or quarter's line: `+1.8% so far this December (to 19 Dec)`. */
export const nowText = (p: Period): string => `${signed(p.ret)} so far this ${periodWord(p.unit, p.slot)} (to ${dayMonth(p.lastT)})`;

/** A column's name in words: `2024`, `Mar 2025`, `Q2 2026 (so far)`, `March, on average`. */
export function colName(col: Col): string {
  const long = periodWord(col.unit, col.slot);
  if (col.kind === 'avg') return `${long}, on average`;
  const base = col.unit === 'year' ? String(col.year) : `${col.unit === 'month' ? MONTHS[col.slot] : QUARTERS[col.slot]} ${col.year}`;
  return col.partial ? `${base} so far` : base;
}

/** A cell's tooltip: what the number is, its rank among the rows shown, and an average's years up. */
export function cellTip(name: string, col: Col, cell: Cell, rank: number | null, count: number, hidden: number): string {
  const head = `${name} · ${colName(col)}`;
  const word = col.kind === 'avg' ? periodWord(col.unit, col.slot) : '';
  if (cell.v === null) {
    if (cell.now) return `${head}\n${name}: ${nowText(cell.now)}. There is no full ${word} to average yet.`;
    return `${head}\nNo figure, because the data starts later or partway through this period`;
  }
  const lines = [head];
  if (col.kind === 'avg') {
    const n = cell.n ?? 0;
    if (cell.now) lines.push(`${name}: ${nowText(cell.now)}. The ${word} average is ${signed(cell.v)}, up in ${cell.up} of ${n} year${n === 1 ? '' : 's'}.`);
    lines.push(`Average ${signed(cell.v, 2)} a ${col.unit === 'month' ? 'month' : 'quarter'} over ${n} year${n === 1 ? '' : 's'} (${cell.from}–${cell.to})${cell.now ? ', without the current one until it ends' : ''}`);
    lines.push(`Up in ${cell.up} of ${n} years (${Math.round(((cell.up ?? 0) / (n || 1)) * 100)}% of the time)`);
    if (cell.old) lines.push(`${cell.old} of the ${n} years use Dhan’s daily bars, from before NSE’s own files start`);
  } else if (cell.p) {
    const p = cell.p;
    lines.push(`Price return ${signed(cell.v, 2)}`);
    lines.push(`From ${p.first ? 'the first close,' : 'the close of'} ${dayText(p.baseT)} to ${dayText(p.lastT)}${col.partial ? ' (still in progress)' : ''}`);
    if (cell.old) lines.push('Uses Dhan’s daily bars, from before NSE’s own files start');
    if (p.gap) lines.push('There is no price data for the period before, so this starts from the last available close. It is left out of the averages.');
  }
  if (rank !== null) lines.push(`Ranked ${ordinal(rank)} of ${count} shown${hidden ? ` (${hidden} hidden and not ranked)` : ''}`);
  return lines.join('\n');
}
