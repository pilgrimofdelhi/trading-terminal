/**
 * Seasonality: a market's returns by calendar month, quarter and year, worked
 * out from its daily closes (the server's NSE/BSE closes are already
 * back-adjusted for splits, bonuses and rights, so a split is no fall). Pure:
 * tested without a page (seasonality.test.ts); the panel is
 * panels/SeasonalityPanel, its data lib/seasonality-data.
 *
 * A period's return is its last close over the last close of the period
 * before it, less one. The first period has no close before it: its return
 * runs from its own first close (`first`). A period with none of the one
 * before it (a stock suspended for a month) runs from the last close there
 * was (`gap`). The period now running is `partial`. The summary leaves the
 * partial and first periods out: neither is a whole period.
 */

export type Unit = 'month' | 'quarter' | 'year';
export type StatId = 'avg' | 'median' | 'win' | 'best' | 'worst' | 'std';

const DAY = 86_400_000;
const YEAR_MS = 365.2425 * DAY;

/** A daily bar: `[time, open, high, low, close]` and after, as the candle APIs answer. */
export type Bar = readonly number[];

export const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'] as const;
export const QUARTERS = ['Q1', 'Q2', 'Q3', 'Q4'] as const;

/** Columns a row has for the unit, before its year's total. */
export const slots = (unit: Unit): number => (unit === 'month' ? 12 : unit === 'quarter' ? 4 : 0);
export const slotLabel = (unit: Unit, slot: number): string => (unit === 'month' ? MONTHS[slot]! : unit === 'quarter' ? QUARTERS[slot]! : '');

/**
 * Whose calendar a market's days are on: the Stonky server's (`index:`) are
 * India's, whose days open at IST midnight (18:30 UTC the day before); the
 * exchanges' are UTC's.
 */
export const tzOf = (market: string): number => (market.startsWith('index:') ? 19_800_000 : 0);

export interface Ym {
  year: number;
  month: number;
}
export const ymOf = (t: number, tz: number): Ym => {
  const d = new Date(t + tz);
  return { year: d.getUTCFullYear(), month: d.getUTCMonth() };
};

const slotOf = (unit: Unit, month: number): number => (unit === 'month' ? month : unit === 'quarter' ? Math.floor(month / 3) : 0);
const keyOf = (unit: Unit, year: number, slot: number): number => (unit === 'month' ? year * 12 + slot : unit === 'quarter' ? year * 4 + slot : year);

export interface Period {
  unit: Unit;
  year: number;
  /** Month 0–11, quarter 0–3, or 0 for a year. */
  slot: number;
  key: number;
  /** The close the return runs from, and when: the last close before the period, or its own first. */
  base: number;
  baseT: number;
  /** Its first and last day. */
  firstT: number;
  lastT: number;
  /** Its last close: the return runs to it. */
  close: number;
  /** The period's own highest high and lowest low, to frame it on a chart. */
  high: number;
  low: number;
  ret: number;
  /** Still running: today is in it. */
  partial: boolean;
  /** No close before it: from its own first close. */
  first: boolean;
  /** The period before it had no close: from the last one there was. */
  gap: boolean;
}

/** Daily bars in time order, one per day, with a close above nought. */
export function clean(bars: readonly Bar[]): Bar[] {
  const ok = bars.filter((b) => Number.isFinite(b[0]) && Number.isFinite(b[4]) && b[4]! > 0);
  ok.sort((a, b) => a[0]! - b[0]!);
  return ok.filter((b, i) => i === 0 || b[0] !== ok[i - 1]![0]);
}

/** Every period with a close, oldest first. `now` marks the one running. */
export function periods(bars: readonly Bar[], unit: Unit, tz: number, now: number): Period[] {
  const rows = clean(bars);
  const at = ymOf(now, tz);
  const nowKey = keyOf(unit, at.year, slotOf(unit, at.month));
  const out: Period[] = [];
  let prev: Period | null = null;
  for (let i = 0; i < rows.length; ) {
    const { year, month } = ymOf(rows[i]![0]!, tz);
    const slot = slotOf(unit, month);
    const key = keyOf(unit, year, slot);
    let j = i;
    let high = -Infinity;
    let low = Infinity;
    while (j < rows.length) {
      const ym = ymOf(rows[j]![0]!, tz);
      if (keyOf(unit, ym.year, slotOf(unit, ym.month)) !== key) break;
      const r = rows[j]!;
      const c = r[4]!;
      high = Math.max(high, Number.isFinite(r[2]) ? r[2]! : c, c);
      low = Math.min(low, Number.isFinite(r[3]) && r[3]! > 0 ? r[3]! : c, c);
      j++;
    }
    const firstRow = rows[i]!;
    const lastRow = rows[j - 1]!;
    const base = prev ? prev.close : firstRow[4]!;
    const p: Period = {
      unit,
      year,
      slot,
      key,
      base,
      baseT: prev ? prev.lastT : firstRow[0]!,
      firstT: firstRow[0]!,
      lastT: lastRow[0]!,
      close: lastRow[4]!,
      high,
      low,
      ret: lastRow[4]! / base - 1,
      partial: key === nowKey,
      first: !prev,
      gap: !!prev && prev.key !== key - 1,
    };
    out.push(p);
    prev = p;
    i = j;
  }
  return out;
}

/** Whole periods: the summary's, neither the first nor the one running. */
export const whole = (p: Period | null | undefined): p is Period => !!p && !p.partial && !p.first;

export interface Row {
  year: number;
  /** One per month or quarter; null where it had no close. Empty for years. */
  cells: (Period | null)[];
  /** The calendar year's return. */
  total: Period | null;
}

/** A row a year, newest first, from `unit`'s periods and the years'. */
export function rowsOf(bars: readonly Bar[], unit: Unit, tz: number, now: number): Row[] {
  const years = periods(bars, 'year', tz, now);
  const parts = unit === 'year' ? [] : periods(bars, unit, tz, now);
  const n = slots(unit);
  const byYear = new Map<number, Row>();
  for (const y of years) byYear.set(y.year, { year: y.year, cells: Array.from({ length: n }, () => null), total: y });
  for (const p of parts) byYear.get(p.year)!.cells[p.slot] = p;
  return [...byYear.values()].sort((a, b) => b.year - a.year);
}

/** How many years back: the last N there are, every one, or from–to. */
export type Span = 'last5' | 'last10' | 'last15' | 'all' | 'custom';

/** The rows the span keeps (rows newest first). */
export function inSpan(rows: readonly Row[], span: Span, from: number | null, to: number | null): Row[] {
  if (span === 'all') return [...rows];
  if (span === 'custom') {
    let lo = from ?? -Infinity;
    let hi = to ?? Infinity;
    if (lo > hi) [lo, hi] = [hi, lo];
    return rows.filter((r) => r.year >= lo && r.year <= hi);
  }
  const n = span === 'last5' ? 5 : span === 'last10' ? 10 : 15;
  return rows.slice(0, n);
}

// ---------------------------------------------------------------- the summary

export const STATS: readonly { id: StatId; label: string; short: string; tip: string }[] = [
  { id: 'avg', label: 'Average', short: 'Avg', tip: 'The average return of the full periods in this column' },
  { id: 'median', label: 'Median', short: 'Med', tip: 'The median return. Half the periods did better and half did worse.' },
  { id: 'win', label: 'Win rate', short: 'Win%', tip: 'Share of full periods that closed higher' },
  { id: 'best', label: 'Best', short: 'Best', tip: 'The highest return in this column' },
  { id: 'worst', label: 'Worst', short: 'Wrst', tip: 'The lowest return in this column' },
  { id: 'std', label: 'Std dev', short: 'SD', tip: 'How widely the returns vary, measured by sample standard deviation' },
];
export const DEFAULT_STATS: StatId[] = ['avg', 'win'];

export function median(xs: readonly number[]): number | null {
  if (!xs.length) return null;
  const s = [...xs].sort((a, b) => a - b);
  const m = s.length >> 1;
  return s.length % 2 ? s[m]! : (s[m - 1]! + s[m]!) / 2;
}

/** The sample standard deviation; none under two values. */
export function stdev(xs: readonly number[]): number | null {
  if (xs.length < 2) return null;
  const mean = xs.reduce((a, b) => a + b, 0) / xs.length;
  return Math.sqrt(xs.reduce((a, b) => a + (b - mean) ** 2, 0) / (xs.length - 1));
}

/** A summary figure of returns (fractions); the win rate as a fraction of the periods. None without values. */
export function stat(id: StatId, xs: readonly number[]): number | null {
  if (!xs.length) return null;
  switch (id) {
    case 'avg':
      return xs.reduce((a, b) => a + b, 0) / xs.length;
    case 'median':
      return median(xs);
    case 'win':
      return xs.filter((x) => x > 0).length / xs.length;
    case 'best':
      return Math.max(...xs);
    case 'worst':
      return Math.min(...xs);
    case 'std':
      return stdev(xs);
  }
}

/**
 * The compound yearly growth over the years shown: from the close before the
 * oldest year (or its first) to the newest year's last close, over the time
 * between them. Rows newest first.
 */
export function cagr(rows: readonly Row[]): { value: number; from: number; to: number; years: number } | null {
  const ys = rows.map((r) => r.total).filter((p): p is Period => !!p).sort((a, b) => a.year - b.year);
  const first = ys[0];
  const last = ys[ys.length - 1];
  if (!first || !last) return null;
  const years = (last.lastT - first.baseT) / YEAR_MS;
  if (!(years > 0.05) || !(first.base > 0)) return null;
  return { value: (last.close / first.base) ** (1 / years) - 1, from: first.year, to: last.year, years };
}

// ---------------------------------------------------------------- against a benchmark

/** The benchmark's periods by key, to read each cell's excess return against. */
export const byKey = (ps: readonly Period[]): Map<number, Period> => new Map(ps.map((p) => [p.key, p]));

/** A period's return less the benchmark's over the same period, in fraction points; none where it has none. */
export function excess(p: Period | null | undefined, bench: Map<number, Period> | null): number | null {
  if (!p || !bench) return null;
  const b = bench.get(p.key);
  return b ? p.ret - b.ret : null;
}

// ---------------------------------------------------------------- sorting

/** By a column: a month's or quarter's slot, or -1 for the year's total. */
export interface Sort {
  unit: Unit;
  col: number;
  dir: 'asc' | 'desc';
}

/** A column header clicked: highest first, then lowest first, then back to newest year first. */
export function nextSort(cur: Sort | null, unit: Unit, col: number): Sort | null {
  if (!cur || cur.unit !== unit || cur.col !== col) return { unit, col, dir: 'desc' };
  return cur.dir === 'desc' ? { unit, col, dir: 'asc' } : null;
}

/** The rows in the order asked: by the column's value (missing ones last), or newest year first. */
export function sortRows(rows: readonly Row[], sort: Sort | null, unit: Unit, value: (p: Period | null) => number | null): Row[] {
  const out = [...rows];
  if (!sort || sort.unit !== unit) return out.sort((a, b) => b.year - a.year);
  const v = (r: Row) => value(sort.col < 0 ? r.total : (r.cells[sort.col] ?? null));
  return out.sort((a, b) => {
    const x = v(a);
    const y = v(b);
    if (x == null || y == null) return x == null && y == null ? b.year - a.year : x == null ? 1 : -1;
    return (sort.dir === 'asc' ? x - y : y - x) || b.year - a.year;
  });
}

// ---------------------------------------------------------------- colour

/** How a period's length stretches the fixed scale: returns spread as the square root of time. */
export const stretch = (unit: Unit): number => Math.sqrt(unit === 'month' ? 1 : unit === 'quarter' ? 3 : 12);

/** The |return| a column's colours reach full strength at: its 90th percentile, so one wild month does not wash out the rest. */
export function columnScale(xs: readonly number[]): number {
  const a = xs.map(Math.abs).filter(Number.isFinite).sort((p, q) => p - q);
  if (!a.length) return 0;
  return a[Math.min(a.length - 1, Math.floor(0.9 * (a.length - 1) + 0.5))]!;
}

/** A value's strength against a scale, signed, in [-1, 1]. */
export function tone(v: number | null, scale: number): number {
  if (v == null || !Number.isFinite(v) || v === 0) return 0;
  if (!(scale > 0)) return Math.sign(v);
  return Math.max(-1, Math.min(1, v / scale));
}

// ---------------------------------------------------------------- settings

export interface SsnSettings {
  span: Span;
  from: number | null;
  to: number | null;
  /** Colours per column, against its own spread, or against one fixed ±clamp % a month. */
  scale: 'column' | 'fixed';
  /** The fixed scale, ±% a month: a quarter's and a year's stretch by √ of their months. */
  clamp: number;
  /** Values written in the cells, or colours only; auto drops them in a narrow panel. */
  values: 'auto' | 'on' | 'off';
  decimals: 0 | 1 | 2;
  stats: StatId[];
  sort: Sort | null;
  /** The period running outlined. */
  current: boolean;
  /** Returns less NIFTY 50's over the same period. */
  bench: boolean;
}

export const DEFAULT_SSN: SsnSettings = { span: 'last10', from: null, to: null, scale: 'column', clamp: 8, values: 'auto', decimals: 1, stats: [...DEFAULT_STATS], sort: null, current: true, bench: false };

const UNITS: readonly Unit[] = ['month', 'quarter', 'year'];
const SPANS: readonly Span[] = ['last5', 'last10', 'last15', 'all', 'custom'];
const isYear = (v: unknown): v is number => Number.isInteger(v) && (v as number) >= 1900 && (v as number) <= 2200;

/** Stored settings, every value checked: what is missing or wrong is the default. */
export function readSsn(raw: unknown): SsnSettings {
  const s: SsnSettings = { ...DEFAULT_SSN, stats: [...DEFAULT_STATS] };
  if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) return s;
  const r = raw as Record<string, unknown>;
  if (SPANS.includes(r.span as Span)) s.span = r.span as Span;
  if (isYear(r.from)) s.from = r.from;
  if (isYear(r.to)) s.to = r.to;
  if (r.scale === 'fixed') s.scale = 'fixed';
  const clamp = Number(r.clamp);
  if (Number.isFinite(clamp) && clamp >= 0.5 && clamp <= 100) s.clamp = clamp;
  if (r.values === 'on' || r.values === 'off') s.values = r.values;
  if (r.decimals === 0 || r.decimals === 2) s.decimals = r.decimals;
  if (Array.isArray(r.stats)) s.stats = STATS.map((x) => x.id).filter((id) => (r.stats as unknown[]).includes(id));
  const sort = r.sort as Record<string, unknown> | null | undefined;
  if (sort && typeof sort === 'object' && UNITS.includes(sort.unit as Unit) && Number.isInteger(sort.col) && (sort.dir === 'asc' || sort.dir === 'desc')) {
    const col = sort.col as number;
    if (col >= -1 && col < slots(sort.unit as Unit)) s.sort = { unit: sort.unit as Unit, col, dir: sort.dir };
  }
  if (r.current === false) s.current = false;
  if (r.bench === true) s.bench = true;
  return s;
}

/** Only what differs from the defaults, to store. */
export function storedSsn(s: SsnSettings): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const k of Object.keys(DEFAULT_SSN) as (keyof SsnSettings)[]) {
    if (JSON.stringify(s[k]) !== JSON.stringify(DEFAULT_SSN[k])) out[k] = s[k];
  }
  return out;
}

// ---------------------------------------------------------------- words

/** `+2.4%`, `−0.8%`: a return (a fraction) as a signed per cent. */
export function pct(v: number | null | undefined, decimals = 1): string {
  if (v == null || !Number.isFinite(v)) return '–';
  const x = v * 100;
  const s = Math.abs(x).toFixed(decimals);
  if (Number(s) === 0) return `${(0).toFixed(decimals)}%`;
  return `${x > 0 ? '+' : '−'}${s}%`;
}

const dayText = (t: number, tz: number) => new Date(t + tz).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' });
export const periodName = (p: Pick<Period, 'unit' | 'year' | 'slot'>): string => (p.unit === 'year' ? String(p.year) : `${slotLabel(p.unit, p.slot)} ${p.year}`);

/** A cell's tooltip: the period, its closes, its return, and against NIFTY where asked. */
export function tipOf(p: Period, tz: number, price: (v: number) => string, bench: Map<number, Period> | null): string {
  const lines = [`${periodName(p)} · ${dayText(p.firstT, tz)} – ${dayText(p.lastT, tz)}`];
  lines.push(`Close ${price(p.base)} (${dayText(p.baseT, tz)}${p.first ? ', the first close' : ''}) → ${price(p.close)}`);
  lines.push(`Return ${pct(p.ret, 2)}`);
  if (bench) {
    const b = bench.get(p.key);
    lines.push(b ? `NIFTY 50 ${pct(b.ret, 2)} · excess ${pct(p.ret - b.ret, 2).replace('%', ' pts')}` : 'NIFTY 50: no price data for this period');
  }
  if (p.partial) lines.push('Period still in progress, shown up to the last close');
  if (p.first) lines.push('First period on record. It starts at the first close and is left out of the summary.');
  if (p.gap) lines.push('There is no price data for the period before, so this starts from the last available close');
  return lines.join('\n');
}
