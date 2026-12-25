/**
 * The reader's own trades on a chart: every source's executions as one kind of
 * fill, those of the chart's company, and what the engine draws them from
 * (crates/render trades.rs puts each in its bar and makes one mark a side a
 * bar). Pure: tested without a page or a server. Which trades there are, and
 * keeping them fresh, is lib/trade-marks-live's.
 *
 * A stock is known by its ISIN first (a company renamed since, and its NSE and
 * BSE listings, are one), else by its symbol: `X-BE` and `X` are one stock.
 * Times are epoch ms whatever the browser's own time zone: a tradebook's are
 * India's clock with none written.
 */
import type { Trade } from './tradebook';

export interface Fill {
  /** As the source names it, or the market itself. */
  symbol: string;
  isin: string;
  /** Epoch ms; with only a date (`dated`), that date's UTC midnight. */
  time: number;
  dated: boolean;
  buy: boolean;
  qty: number;
  /** As paid: never adjusted for a split or bonus since. */
  price: number;
  source: 'zerodha' | 'dhan' | 'paper';
  /** Fills of one order share it, within a source. */
  order: string;
}

const IST_MS = 330 * 60_000;
/** India's market shuts at 15:30, ten hours after the UTC midnight its day is keyed by. */
const SHUT_MS = 10 * 3_600_000;

/** `2026-12-14T09:15:00` on India's clock. */
export const istMs = (s: string): number => Date.parse(`${s}Z`) - IST_MS;

/** A tradebook's trades. Rows kept before order ids were read: those of one second and side are one order. */
export function fillsOfTradebook(trades: readonly Trade[]): Fill[] {
  return trades.flatMap((t): Fill[] => {
    const at = t.time.length > 10 ? istMs(t.time) : Number.NaN;
    const dated = Number.isNaN(at);
    const time = dated ? Date.parse(`${t.date}T00:00:00Z`) : at;
    if (!Number.isFinite(time)) return [];
    return [{ symbol: t.symbol, isin: t.isin, time, dated, buy: t.buy, qty: t.qty, price: t.price, source: 'zerodha', order: t.order ? `${t.date}|${t.order}` : `${t.time}|${t.symbol}|${t.buy}` }];
  });
}

/** What `/api/journal/fills` answers: Stonky's own, on paper and through Dhan. */
export function fillsOfJournal(raw: unknown): Fill[] {
  const list = (raw as { fills?: unknown } | null)?.fills;
  if (!Array.isArray(list)) return [];
  return list.flatMap((f: Record<string, unknown> | null): Fill[] => {
    const { market, time, side, qty, price, order, source } = f ?? {};
    if (typeof market !== 'string' || typeof time !== 'number' || typeof qty !== 'number' || typeof price !== 'number' || !(time > 0) || !(qty > 0) || !(price >= 0)) return [];
    if ((side !== 'buy' && side !== 'sell') || (source !== 'paper' && source !== 'dhan')) return [];
    return [{ symbol: market, isin: '', time, dated: false, buy: side === 'buy', qty, price, source, order: String(order ?? time) }];
  });
}

/** NSE's and BSE's series as a broker writes them after a symbol: the same share. */
const SERIES = /-(EQ|BE|BZ|BL|BT|SM|ST|SZ|T|M|X)$/;
/** A symbol as this server's markets are named, with no exchange: `M&M-BE` and `index:M_M_NS` are `M_M`. */
export const companyOf = (symbol: string): string =>
  symbol.startsWith('index:') ? symbol.slice(6).replace(/_(NS|BO)$/, '') : symbol.toUpperCase().replace(SERIES, '').replace(/[^A-Z0-9]/g, '_');

/** The listed stocks by ISIN (`/api/isins`). */
export class Isins {
  /** The ISIN of a market. */
  readonly of = new Map<string, string>();
  /** Every company listed, by ISIN and by its name with no exchange. */
  private readonly known = new Set<string>();

  constructor(raw?: unknown) {
    for (const list of Object.values((raw ?? {}) as Record<string, Record<string, string>>)) {
      for (const [isin, symbol] of Object.entries(list ?? {})) {
        if (typeof symbol !== 'string') continue;
        this.of.set(`index:${symbol}`, isin);
        this.known.add(isin).add(companyOf(`index:${symbol}`));
      }
    }
  }

  get size(): number {
    return this.of.size;
  }

  /** Whether a stock of a broker's file is one of these. */
  lists(t: { isin: string; symbol: string }): boolean {
    return (!!t.isin && this.known.has(t.isin)) || this.known.has(companyOf(t.symbol));
  }

  /** The other names of a market's company here: the same ISIN on the other exchange. */
  others(market: string): string[] {
    const isin = this.of.get(market);
    return isin ? [...this.of].filter(([m, i]) => i === isin && m !== market).map(([m]) => m) : [];
  }

  /** Whether a fill is of the company whose chart is `market`. */
  same(f: Pick<Fill, 'isin' | 'symbol'>, market: string): boolean {
    const chart = this.of.get(market);
    const isin = f.isin || this.of.get(f.symbol);
    // Both known: that settles it, even where a ticker was given to another company since.
    if (chart && isin && (chart === isin || this.known.has(isin))) return chart === isin;
    return companyOf(f.symbol) === companyOf(market);
  }
}

/** The chart settings' keys (Chart settings → My trades), kept with the chart's look: `1` or `0`, or as named. */
export const TRADES = { on: 'trades', real: 'tradesReal', paper: 'tradesPaper', style: 'tradesStyle', price: 'tradesPrice', qty: 'tradesQty', amount: 'tradesAmount', buy: 'tradesBuy', sell: 'tradesSell' } as const;
/** What each is until set: marks on, of both kinds, with neither price nor quantity. */
export const TRADE_DEFAULTS: Record<string, string> = { [TRADES.on]: '1', [TRADES.real]: '1', [TRADES.paper]: '1', [TRADES.style]: 'label', [TRADES.price]: '0', [TRADES.qty]: '0', [TRADES.amount]: '0' };

type Look = Record<string, string | undefined>;
const setTo = (look: Look, key: string): boolean => (look[key] ?? TRADE_DEFAULTS[key]) === '1';

/** `#rrggbb` as the engine takes it, 0 for the theme's. */
const ink = (v: string | undefined): number => (/^#[0-9a-f]{6}$/i.test(v ?? '') ? parseInt(`${v!.slice(1)}ff`, 16) : 0);

/**
 * What the engine is sent: each fill of the chart's company as seven numbers, and how to draw
 * them. In a replay (`replayAt`) only what had been done by then; a day's with no time, once it is over.
 */
export function marksSent(fills: readonly Fill[], market: string, isins: Isins, look: Look, replayAt: number | null): { fills: number[]; style: number[] } {
  const style = [look[TRADES.style] === 'arrow' ? 1 : 0, +setTo(look, TRADES.price), +setTo(look, TRADES.qty), ink(look[TRADES.buy]), ink(look[TRADES.sell]), +setTo(look, TRADES.amount)];
  if (!setTo(look, TRADES.on)) return { fills: [], style };
  const [real, paper] = [setTo(look, TRADES.real), setTo(look, TRADES.paper)];
  const orders = new Map<string, number>();
  const out: number[] = [];
  for (const f of fills) {
    if (!(f.source === 'paper' ? paper : real) || !isins.same(f, market)) continue;
    if (replayAt !== null && (f.dated ? f.time + SHUT_MS > replayAt : f.time >= replayAt)) continue;
    const order = `${f.source}|${f.order}`;
    if (!orders.has(order)) orders.set(order, orders.size);
    out.push(f.time, +f.dated, +f.buy, +(f.source === 'paper'), f.qty, f.price, orders.get(order)!);
  }
  return { fills: out, style };
}
