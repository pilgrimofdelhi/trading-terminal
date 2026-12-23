/**
 * What the owner's server says of the tradebook's charts (`/api/tradebook/context`,
 * bins/server tradebook/context.rs), and what one stock is, as it names them: read by
 * the gains realised (lib/tradebook), the analytics (lib/trade-analytics) and the one
 * store that asks for it (lib/tradebook-store). Imports nothing, so any of them may.
 */
export type SetupId = 'below200' | 'extended' | 'breakout' | 'pullback20' | 'pullback50' | 'other';
/** Why an entry has no setup. */
export type NoSetup = 'short' | 'none' | 'scale';

export interface Entry {
  setup: SetupId | NoSetup;
  from50?: number;
  from200?: number;
  fromHigh?: number;
  rs?: number;
  regime?: 0 | 1 | 2;
  dayVolume?: number;
  dayPivot?: boolean;
}

/** Shares multiplied, more shares at no cost, the price alone moved (rights, a demerger), or a fall nothing explains. A server from before `bonus` calls one a split. */
export type EventKind = 'split' | 'bonus' | 'other' | 'jump';

/** A rights issue or demerger that moved the price by more than this is worth a warning. */
export const MOVED = 0.05;

/** A session after a sale, the close then and the highest close from the sale to it; null where the stock had none for days. */
export type Later = [string, number | null, number | null];

/** The stock 21, 63, 126 and 252 sessions after a sale and at its latest close, in the shares of that day; absent: not reached yet. */
export interface After {
  d21?: Later;
  d63?: Later;
  d126?: Later;
  d252?: Later;
  now?: Later;
  fall?: Fall;
}

/** The falls from the sale's price to the latest close, by the closes of the days after the sale, in percent. */
export interface Fall {
  /** The deepest from a high (`from`, the sale's day where its price was the high) to a later close (`to`); 0 with none. */
  worst: number;
  from: string;
  to: string;
  /** The first day it closed at that high again. */
  back?: string;
  /** The lowest close under the sale's price, and its day; 0 where it never was. */
  under: number;
  underOn?: string;
}

export interface StockContext {
  market?: string;
  sector?: string;
  events: [string, number, EventKind][];
  /** By day: the charges of what was intraday, bought and sold, and the chart before a buy. */
  days: Record<string, { charges: [number, number, number]; entry?: Entry; after?: After }>;
  /** The latest close here and its day. */
  last?: [string, number];
}

export interface Context {
  left: number;
  /** NIFTY 50's closes, oldest first; none from a server before they were sent. */
  nifty?: [string, number][];
  stocks: Record<string, StockContext>;
}

/** The server's answer, or null where it is not one. */
export function readContext(raw: unknown): Context | null {
  const o = raw as Context | null;
  return o && typeof o === 'object' && o.stocks && typeof o.stocks === 'object' ? { left: Number(o.left) || 0, ...(Array.isArray(o.nifty) ? { nifty: o.nifty } : {}), stocks: o.stocks } : null;
}

const DAY = 86_400_000;
/** A close stands for a day it is missing for no longer than this many calendar days. */
export const FRESH = 10;
export const daysBetween = (from: string, to: string): number => Math.round((Date.parse(to) - Date.parse(from)) / DAY);

/** NIFTY 50's close on a day, or the last before it where the day is missing; null with none near. */
export function niftyOf(context: Context | null): (day: string) => number | null {
  const list = context?.nifty ?? [];
  return (day) => {
    let [lo, hi] = [0, list.length];
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (list[mid]![0] <= day) lo = mid + 1;
      else hi = mid;
    }
    const at = list[lo - 1];
    return at && at[1] > 0 && daysBetween(at[0], day) <= FRESH ? at[1] : null;
  };
}

/** Each row's stock, as the server names it (context.rs `stock_keys`): rows in the order given. */
export function stockKeys(trades: readonly { symbol: string; isin: string }[]): string[] {
  const isinOf = new Map<string, string>();
  for (const t of trades) if (t.isin && !isinOf.has(t.symbol)) isinOf.set(t.symbol, t.isin);
  const byCode = new Map<string, string>();
  const bySymbol = new Map<string, string>();
  return trades.map((t) => {
    const isin = t.isin || isinOf.get(t.symbol) || '';
    if (!isin) return t.symbol;
    // A company's, without the serial a split changes.
    if (isin.startsWith('INE')) return isin.slice(0, 9);
    const key = byCode.get(isin) ?? bySymbol.get(t.symbol) ?? isin;
    byCode.set(isin, key);
    if (!bySymbol.has(t.symbol)) bySymbol.set(t.symbol, key);
    return key;
  });
}
