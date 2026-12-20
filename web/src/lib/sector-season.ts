/**
 * Sector seasonality: how each sector, industry, theme or NSE sector index
 * did by calendar year, quarter and month, and how it ranked against the
 * others in each column (the Sectors panel's Seasonality view,
 * panels/SectorSeason). The server sends each series' first close and every
 * month's last (bins/server sector_season.rs); the returns are worked out
 * here with the stock Seasonality's own period maths (lib/seasonality), on
 * India's calendar: a year's return runs from the last close of the year
 * before (YTD from last year's last close). Pure: tested in
 * sector-season.test.ts.
 */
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
  | { kind: 'period'; unit: Unit; year: number; slot: number; label: string; partial: boolean }
  /** A month's or quarter's average over every whole year. */
  | { kind: 'avg'; unit: Unit; slot: number; label: string };

/** A cell: its return (a fraction), and for an average how many years and how many up. */
export interface Cell {
  v: number | null;
  p?: Period;
  n?: number;
  up?: number;
  from?: number;
  to?: number;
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

/** The periods of a series by unit, worked once. */
export function periodsOf(closes: readonly (readonly number[])[], unit: Unit, now: number): Map<number, Period> {
  const out = new Map<number, Period>();
  for (const p of periods(asBars(closes), unit, TZ, now)) out.set(p.key, p);
  return out;
}

const keyOf = (unit: Unit, year: number, slot: number) => (unit === 'month' ? year * 12 + slot : unit === 'quarter' ? year * 4 + slot : year);
const slotLabels = (unit: Unit): readonly string[] => (unit === 'month' ? MONTHS : unit === 'quarter' ? QUARTERS : []);

/** The columns of a view, years from `first` to now. */
export function columns(view: View, first: number, now: number): Col[] {
  const cur = yearNow(now);
  const nowMonth = new Date(now + TZ).getUTCMonth();
  if (view.unit === 'year') {
    const out: Col[] = [];
    for (let y = first; y <= cur; y++) out.push({ kind: 'period', unit: 'year', year: y, slot: 0, label: y === cur ? `${y} YTD` : String(y), partial: y === cur });
    return out;
  }
  const labels = slotLabels(view.unit);
  if (view.year === null) return labels.map((label, slot) => ({ kind: 'avg', unit: view.unit, slot, label }));
  const y = view.year;
  const nowSlot = view.unit === 'month' ? nowMonth : Math.floor(nowMonth / 3);
  const cols: Col[] = labels.map((label, slot) => ({ kind: 'period', unit: view.unit, year: y, slot, label, partial: y === cur && slot === nowSlot }));
  cols.push({ kind: 'period', unit: 'year', year: y, slot: 0, label: y === cur ? 'YTD' : 'Year', partial: y === cur });
  return cols;
}

/** A series' cell in a column. */
export function cellOf(by: (unit: Unit) => Map<number, Period>, col: Col): Cell {
  if (col.kind === 'period') {
    const p = by(col.unit).get(keyOf(col.unit, col.year, col.slot));
    return p && usable(p) ? { v: p.ret, p } : { v: null };
  }
  // Whole periods, each over its own month or quarter: one that ran from an earlier one's close
  // (none the period before: a stock suspended, an index not published) is a longer move, left out.
  const xs: Period[] = [];
  for (const p of by(col.unit).values()) if (p.slot === col.slot && whole(p) && !p.gap) xs.push(p);
  if (!xs.length) return { v: null };
  const v = xs.reduce((a, p) => a + p.ret, 0) / xs.length;
  return { v, n: xs.length, up: xs.filter((p) => p.ret > 0).length, from: Math.min(...xs.map((p) => p.year)), to: Math.max(...xs.map((p) => p.year)) };
}

/** A series' periods, each unit worked out the first time it is asked for. */
export function periodCache(closes: readonly (readonly number[])[], now: number): (unit: Unit) => Map<number, Period> {
  const kept = new Map<Unit, Map<number, Period>>();
  return (unit) => {
    let m = kept.get(unit);
    if (!m) kept.set(unit, (m = periodsOf(closes, unit, now)));
    return m;
  };
}

/** The first year any series has a shown yearly return. */
export function firstYear(series: readonly Series[], now: number): number {
  let first = yearNow(now);
  for (const s of series) {
    for (const p of periodsOf(s.closes, 'year', now).values()) {
      if (usable(p)) {
        first = Math.min(first, p.year);
        break;
      }
    }
  }
  return first;
}

/** The years a series list has closes in, newest first: for the year chooser. */
export function yearsOf(series: readonly Series[], now: number): number[] {
  const out: number[] = [];
  const first = firstYear(series, now);
  for (let y = yearNow(now); y >= first; y--) out.push(y);
  return out;
}

/** The table: a row a series, a cell a column. */
export function table(series: readonly Series[], view: View, now: number, first = firstYear(series, now)): { cols: Col[]; rows: TableRow[] } {
  const cols = columns(view, first, now);
  const rows = series.map((s) => {
    const by = periodCache(s.closes, now);
    return { name: s.name, market: s.market, groups: s.groups ?? [], cells: cols.map((c) => cellOf(by, c)) };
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

/** By name, or by a column's value (-1: name). */
export interface Sort {
  col: number;
  dir: 'asc' | 'desc';
}

/** A header clicked: a column best first, then worst first, then back to by name. The name: A–Z, then Z–A. */
export function nextSort(cur: Sort | null, col: number): Sort | null {
  if (col < 0) return cur?.col === -1 && cur.dir === 'asc' ? { col: -1, dir: 'desc' } : { col: -1, dir: 'asc' };
  if (!cur || cur.col !== col) return { col, dir: 'desc' };
  return cur.dir === 'desc' ? { col, dir: 'asc' } : null;
}

/** Rows in the order asked; blanks last whichever way; ties by name. */
export function sortRows<R extends { name: string; cells: Cell[] }>(rows: readonly R[], sort: Sort | null): R[] {
  const byName = (a: R, b: R) => a.name.localeCompare(b.name);
  const out = [...rows];
  if (!sort) return out.sort(byName);
  if (sort.col < 0) return out.sort((a, b) => (sort.dir === 'asc' ? byName(a, b) : byName(b, a)));
  return out.sort((a, b) => {
    const x = a.cells[sort.col]?.v ?? null;
    const y = b.cells[sort.col]?.v ?? null;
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
}

export const DEFAULT_SEASON: SeasonSettings = { src: 'nse', unit: 'year', year: null, hidden: {}, sort: null };

/** Names hidden at most per source, and their length: what a layout stores stays small. */
const HIDDEN_MAX = 300;

/** Stored settings, every value checked: what is missing or wrong is the default. */
export function readSeason(raw: unknown): SeasonSettings {
  const s: SeasonSettings = { ...DEFAULT_SEASON, hidden: {} };
  if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) return s;
  const r = raw as Record<string, unknown>;
  if (SOURCES.includes(r.src as Source)) s.src = r.src as Source;
  if (r.unit === 'month' || r.unit === 'quarter') s.unit = r.unit;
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
  if (sort && typeof sort === 'object' && Number.isInteger(sort.col) && (sort.col as number) >= -1 && (sort.col as number) < 64 && (sort.dir === 'asc' || sort.dir === 'desc')) s.sort = { col: sort.col as number, dir: sort.dir };
  return s;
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

/** A column's name in words: `2024`, `Mar 2025`, `Q2 2026 (so far)`, `March, on average`. */
export function colName(col: Col): string {
  const long = col.unit === 'month' ? ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'][col.slot]! : `${QUARTERS[col.slot]}`;
  if (col.kind === 'avg') return `${long}, on average`;
  const base = col.unit === 'year' ? String(col.year) : `${col.unit === 'month' ? MONTHS[col.slot] : QUARTERS[col.slot]} ${col.year}`;
  return col.partial ? `${base} so far` : base;
}

/** A cell's tooltip: what the number is, its rank among the rows shown, and an average's years up. */
export function cellTip(name: string, col: Col, cell: Cell, rank: number | null, count: number, hidden: number): string {
  const head = `${name} · ${colName(col)}`;
  if (cell.v === null) return `${head}\nNo figure: the series had not started yet (or began part way through)`;
  const lines = [head];
  if (col.kind === 'avg') {
    lines.push(`Average ${signed(cell.v, 2)} a ${col.unit === 'month' ? 'month' : 'quarter'} over ${cell.n} year${cell.n === 1 ? '' : 's'} (${cell.from}–${cell.to})`);
    lines.push(`Up in ${cell.up} of ${cell.n} years (${Math.round(((cell.up ?? 0) / (cell.n || 1)) * 100)}% of the time)`);
  } else if (cell.p) {
    const p = cell.p;
    lines.push(`Price return ${signed(cell.v, 2)}`);
    lines.push(`From ${p.first ? 'its first close' : 'the close'} of ${dayText(p.baseT)} to ${dayText(p.lastT)}${col.partial ? ' (still running)' : ''}`);
    if (p.gap) lines.push('No closes in the period before: this runs from the last close there was, and is left out of the averages');
  }
  if (rank !== null) lines.push(`${ordinal(rank)} of ${count} shown${hidden ? ` (${hidden} hidden, not ranked)` : ''}`);
  return lines.join('\n');
}
