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

export interface StockContext {
  market?: string;
  sector?: string;
  events: [string, number, EventKind][];
  /** By day: the charges of what was intraday, bought and sold, and the chart before a buy. */
  days: Record<string, { charges: [number, number, number]; entry?: Entry }>;
}

export interface Context {
  left: number;
  stocks: Record<string, StockContext>;
}

/** The server's answer, or null where it is not one. */
export function readContext(raw: unknown): Context | null {
  const o = raw as Context | null;
  return o && typeof o === 'object' && o.stocks && typeof o.stocks === 'object' ? { left: Number(o.left) || 0, stocks: o.stocks } : null;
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
