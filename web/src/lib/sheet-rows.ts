/**
 * A Screener list made ready to share (lib/sheet-draw draws it, the CSV is
 * written here): the rows the server answers for a screen
 * (`/api/screens/export`, bins/server screen_export.rs) in the order the panel
 * shows them, how far each is from the extreme the screen is about, the line
 * of facts under the title, the pages a long list is cut into, and the CSV.
 * Nothing here draws or fetches: all of it is tested on its own.
 */

import type { Smoothness } from './smoothness';

/** One stock as the server answers it: null where a figure is not known. */
export interface SheetRow {
  market: string;
  ticker: string;
  name: string | null;
  close: number | null;
  change: number | null;
  /** Market cap, crores of rupees. */
  mcap: number | null;
  rs: number | null;
  rvol: number | null;
  delivery: number | null;
  /** How cleanly it got here, of daily bars; servers before it was added send none. */
  smooth?: Smoothness | null;
  /** The newest day's range: a stock that made its high (or low) that day. */
  dayHigh: number | null;
  dayLow: number | null;
  /** The highest high of every day kept, and the 52-week range. */
  ath: number | null;
  high52: number | null;
  low52: number | null;
  ret1m: number | null;
  ret3m: number | null;
  /** The last month's closes, oldest first: the sparkline. */
  closes: number[];
  quarter: string | null;
  salesYoy: number | null;
  profitYoy: number | null;
  pe: number | null;
  roe: number | null;
}

export interface SheetAnswer {
  exchange: string;
  /** The trading day the screens ran on, UTC midnight. */
  asOf: number;
  builtAt?: number;
  live?: boolean;
  screen: { id: string; name: string; group?: string };
  rows: SheetRow[];
}

/** The extreme a list is measured from. */
export type Extreme = 'ath' | 'high52' | 'low52';

/** Lists about falling stocks: measured from the 52-week low. */
const FROM_LOW = new Set(['low52', 'losers', 'burst4-down', 'gap-down', 'death-cross', 'rsi-oversold']);

/** What a screen's "From" column and its fact are about: the 52-week high or low for those lists, else the all-time high. */
export function extremeOf(screen: string): Extreme {
  if (screen === 'high52') return 'high52';
  return FROM_LOW.has(screen) ? 'low52' : 'ath';
}

/** The column's head, the word for a stock at the extreme, and the fact. */
export const EXTREMES: Record<Extreme, { column: string; at: string; fact: string; csv: string }> = {
  ath: {
    column: 'From ATH %',
    at: 'ATH',
    fact: 'at an all-time high',
    csv: 'ATH',
  },
  high52: {
    column: 'From 52W high %',
    at: 'High',
    fact: 'at a 52-week high',
    csv: '52W high',
  },
  low52: {
    column: 'From 52W low %',
    at: 'Low',
    fact: 'at a 52-week low',
    csv: '52W low',
  },
};

const fin = (v: number | null | undefined): v is number => typeof v === 'number' && Number.isFinite(v);

/**
 * How far the close is from the extreme, in percent (below a high, negative;
 * above a low, positive), and whether the stock is at it: its newest day
 * reached it (the high made, or the low, that day).
 */
export function fromExtreme(row: SheetRow, ext: Extreme): { at: boolean; pct: number | null } {
  const ref = ext === 'ath' ? row.ath : ext === 'high52' ? row.high52 : row.low52;
  if (!fin(ref) || ref <= 0 || !fin(row.close)) return { at: false, pct: null };
  const pct = (row.close / ref - 1) * 100;
  const at = ext === 'low52' ? fin(row.dayLow) && row.dayLow <= ref * (1 + 1e-9) : fin(row.dayHigh) && row.dayHigh >= ref * (1 - 1e-9);
  return { at, pct };
}

/** The middle value, the mean of the two middle ones for an even count; null for none. */
export function median(values: readonly (number | null | undefined)[]): number | null {
  const xs = values.filter(fin).sort((a, b) => a - b);
  if (xs.length === 0) return null;
  const mid = xs.length >> 1;
  return xs.length % 2 ? xs[mid]! : (xs[mid - 1]! + xs[mid]!) / 2;
}

export interface Facts {
  stocks: number;
  atExtreme: number;
  upMonth: number;
  median3m: number | null;
  medianRs: number | null;
}

/** The line under the title, over the whole list. */
export function factsOf(rows: readonly SheetRow[], ext: Extreme): Facts {
  return {
    stocks: rows.length,
    atExtreme: rows.filter((r) => fromExtreme(r, ext).at).length,
    upMonth: rows.filter((r) => fin(r.ret1m) && r.ret1m > 0).length,
    median3m: median(rows.map((r) => r.ret3m)),
    medianRs: median(rows.map((r) => r.rs)),
  };
}

/** The server's rows in the order the panel shows `markets`, those it does not show left out. */
export function inOrder(rows: readonly SheetRow[], markets: readonly string[]): SheetRow[] {
  const by = new Map(rows.map((r) => [r.market, r]));
  return markets.map((m) => by.get(m)).filter((r): r is SheetRow => !!r);
}

/** Rows a picture holds at most. */
export const PER_PAGE = 25;

/** A list cut into pages of `per` at most, as even as can be: 26 rows are two of 13, not 25 and 1. */
export function paginate<T>(rows: readonly T[], per = PER_PAGE): T[][] {
  if (rows.length === 0) return [];
  const pages = Math.ceil(rows.length / per);
  const size = Math.ceil(rows.length / pages);
  return Array.from({ length: pages }, (_, i) => rows.slice(i * size, (i + 1) * size));
}

const WEEKDAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'];
const IST_MS = 5.5 * 3_600_000;

/** `Friday 18 December 2026 / EOD`; a list worked out from live prices says when, in Mumbai's time: `… / 14:35 IST`. */
export function dateLine(a: Pick<SheetAnswer, 'asOf' | 'builtAt' | 'live'>): string {
  const d = new Date(a.asOf);
  const day = `${WEEKDAYS[d.getUTCDay()]} ${d.getUTCDate()} ${MONTHS[d.getUTCMonth()]} ${d.getUTCFullYear()}`;
  if (a.live && a.builtAt) {
    const t = new Date(a.builtAt + IST_MS);
    return `${day} / ${String(t.getUTCHours()).padStart(2, '0')}:${String(t.getUTCMinutes()).padStart(2, '0')} IST`;
  }
  return `${day} / EOD`;
}

// ------------------------------------------------------------------ the cells' tints

/** The columns the picture tints: price, market cap and the sparkline never are. */
export type HeatColumn = 'ret1m' | 'ret3m' | 'salesYoy' | 'profitYoy' | 'extreme' | 'rs' | 'rvol';

const clamp1 = (t: number): number => Math.max(-1, Math.min(1, t));

/**
 * How strong a cell is, from -1 (strongly weak: the down colour) to 1
 * (strongly strong: the up colour); 0 for no tint, and for a figure not known.
 * Returns run on ±20% a month and ±35% in three; sales growth on ±50% and
 * profit's on ±70% a year; RS around 70 (100 is 1, 40 is -1); relative volume
 * only from 2× (2× is 0.25, 3.5× and more 1).
 *
 * From the extreme: under a high (ATH or the 52-week), at it is 1, within 3%
 * 0.5, within 8% nothing, further -0.35. Over the 52-week low, the lists of
 * falling stocks, the same steps mirrored: at the low is -1 (as its "Low" is
 * the down colour), within 3% over it -0.5, within 8% nothing, further 0.35 —
 * the up colour always the stronger side, as the legend says.
 */
export function heatOf(r: SheetRow, col: HeatColumn, ext: Extreme): number {
  const of = (v: number | null, scale: number) => (fin(v) ? clamp1(v / scale) : 0);
  switch (col) {
    case 'ret1m':
      return of(r.ret1m, 20);
    case 'ret3m':
      return of(r.ret3m, 35);
    case 'salesYoy':
      return of(r.salesYoy, 50);
    case 'profitYoy':
      return of(r.profitYoy, 70);
    case 'rs':
      return fin(r.rs) ? clamp1((r.rs - 70) / 30) : 0;
    case 'rvol':
      return fin(r.rvol) && r.rvol >= 2 ? clamp1((r.rvol - 1.5) / 2) : 0;
    case 'extreme': {
      const x = fromExtreme(r, ext);
      const sign = ext === 'low52' ? -1 : 1;
      if (x.at) return sign;
      if (x.pct === null) return 0;
      // How far from the extreme, in percent: under a high, or over a low.
      const away = sign * -x.pct;
      return away < 3 ? sign * 0.5 : away < 8 ? 0 : sign * -0.35;
    }
  }
}

/** The share of up's or down's colour mixed into the surface for a cell of strength `t`: none at 0, 6% to 32%. */
export function tintShare(t: number): number {
  return t === 0 || !Number.isFinite(t) ? 0 : 0.06 + Math.min(1, Math.abs(t)) * 0.26;
}

/** The strongest tint's share: the colours on it are checked to read at 4.5:1. */
export const TINT_MOST = 0.32;

/** A file's name: the screen's, the day's and the page's, `52-week-high-2026-12-18-2-of-3.png`. */
export function fileName(screen: string, asOf: number, ext: 'png' | 'csv', page?: number, pages?: number): string {
  const slug =
    screen
      .toLowerCase()
      .normalize('NFKD')
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-+|-+$/g, '')
      .slice(0, 60) || 'screen';
  const day = new Date(asOf).toISOString().slice(0, 10);
  const part = pages && pages > 1 && page ? `-${page}-of-${pages}` : '';
  return `${slug}-${day}${part}.${ext}`;
}

/** The handle as shown: a bare Twitter name gets its @. */
export function handleText(raw: string | null | undefined): string {
  const t = (raw ?? '').trim().slice(0, 40);
  return /^[A-Za-z0-9_]{1,15}$/.test(t) ? `@${t}` : t;
}

// ------------------------------------------------------------------ numbers as the picture shows them

const MINUS = '\u2212';
/** Whole rupees, Indian grouping: `1,23,456`. */
export const inr = (v: number | null | undefined): string => (fin(v) ? Math.round(v).toLocaleString('en-IN') : '–');
/** A price: two decimals under ₹100, whole rupees from there. */
export const price = (v: number | null | undefined): string =>
  fin(v)
    ? Math.abs(v) < 100
      ? v.toLocaleString('en-IN', {
          minimumFractionDigits: 2,
          maximumFractionDigits: 2,
        })
      : inr(v)
    : '–';
/** Signed, with a true minus: `+4.1`, `−11.8`. */
export function signed(v: number | null | undefined, digits: number): string {
  if (!fin(v)) return '–';
  const r = Number(Math.abs(v).toFixed(digits));
  if (r === 0) return (0).toFixed(digits);
  return `${v > 0 ? '+' : MINUS}${Math.abs(v).toLocaleString('en-IN', { minimumFractionDigits: digits, maximumFractionDigits: digits })}`;
}
/** The sign a figure is coloured by: up, down, or none for zero and unknown. */
export function tone(v: number | null | undefined, digits: number): 'up' | 'down' | null {
  if (!fin(v) || Number(Math.abs(v).toFixed(digits)) === 0) return null;
  return v > 0 ? 'up' : 'down';
}

// ------------------------------------------------------------------ CSV

/** A cell as a spreadsheet reads it: quoted where it must be; text a spreadsheet would run as a formula is kept as text. */
export function csvCell(v: string | number | null | undefined): string {
  if (v === null || v === undefined) return '';
  if (typeof v === 'number') return Number.isFinite(v) ? String(Number(v.toFixed(4))) : '';
  const text = /^[=+\-@\t\r]/.test(v) ? `'${v}` : v;
  return /[",\n\r]/.test(text) ? `"${text.replace(/"/g, '""')}"` : text;
}

const round2 = (v: number | null | undefined): number | null => (fin(v) ? Math.round(v * 100) / 100 : null);

/** The list as CSV, the picture's columns first, then the figures behind them; plain numbers, no grouping. */
export function sheetCsv(rows: readonly SheetRow[], ext: Extreme, quality?: Readonly<Record<string, number>>): string {
  const e = EXTREMES[ext];
  const head = [
    '#',
    'Stock',
    'Symbol',
    'Price',
    'Market cap (Rs cr)',
    `From ${e.csv} %`,
    `At ${e.csv}`,
    '1M %',
    '3M %',
    'Sales YoY %',
    'Profit YoY %',
    'Quarter',
    'RS',
    'RVol x',
    ...(quality ? ['Quality %'] : []),
    'P/E',
    'ROE %',
    '52W high',
    '52W low',
    'ATH',
    'Delivery %',
    'Day change %',
    'Smoothness',
    'Smoothness word',
    'Swings',
    'Swing depth %',
    'Market',
  ];
  const lines = rows.map((r, i) => {
    const x = fromExtreme(r, ext);
    return [
      i + 1,
      r.name ?? r.ticker,
      r.ticker,
      round2(r.close),
      round2(r.mcap),
      round2(x.pct),
      x.pct === null ? null : x.at ? 'yes' : 'no',
      round2(r.ret1m),
      round2(r.ret3m),
      round2(r.salesYoy),
      round2(r.profitYoy),
      r.quarter,
      r.rs,
      round2(r.rvol),
      ...(quality ? [quality[r.market] ?? null] : []),
      round2(r.pe),
      round2(r.roe),
      round2(r.high52),
      round2(r.low52),
      round2(r.ath),
      round2(r.delivery),
      round2(r.change),
      r.smooth?.score ?? null,
      r.smooth ? `${r.smooth.word}${r.smooth.score === null || r.smooth.way === 'rising' ? '' : `, ${r.smooth.way}`}` : null,
      r.smooth?.score == null ? null : r.smooth.count,
      r.smooth?.score == null ? null : round2(r.smooth.deep),
      r.market,
    ]
      .map(csvCell)
      .join(',');
  });
  return [head.map(csvCell).join(','), ...lines].join('\r\n') + '\r\n';
}
