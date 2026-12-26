/**
 * Holdings: a broker's holdings file (Zerodha's Console export, or any CSV with
 * an instrument, a quantity and an average cost), kept in this browser alone,
 * and what is worked out of it against each stock's health (bins/server
 * screens.rs `Health`), which the page asks for whole so the holdings are
 * never sent anywhere.
 */
import { readPref, writePref } from './prefs';
import type { Smoothness } from './smoothness';

export interface Holding {
  /** The broker's own name: `CELLECOR-SM`. */
  instrument: string;
  qty: number;
  avg: number;
  /** The ISIN, where the broker gives one: the surest way to tell two brokers hold the same stock. */
  isin?: string;
}

/** A stock's health as the server works it out. */
export interface Health {
  market: string;
  close: number;
  change: number;
  ret1m: number | null;
  ret3m: number | null;
  ret6m: number | null;
  ret1y: number | null;
  /** The 20-day average (servers before it was added send none). */
  sma20?: number | null;
  sma50: number | null;
  sma200: number | null;
  rising200: boolean | null;
  high52: number;
  low52: number;
  atr: number | null;
  rs: number | null;
  template: boolean;
  vol_ratio: number | null;
  /** The last day's delivered share of the volume, and its 20-day average, in percent (NSE). */
  delivery?: number | null;
  delivery_avg?: number | null;
  /** The 20-day average daily range, in percent. */
  adr?: number | null;
  /** How cleanly it got here, of daily bars (servers before it was added send none). */
  smooth?: Smoothness | null;
  /** NSE's price band for the next day: "2", "5", "10", "20" or "No Band". */
  band?: string | null;
  /** Market capitalisation, ₹ crores (NSE's shares × the close). */
  mcap?: number | null;
  /** Its industry, sector and themes (assets/sectors). */
  industry?: string | null;
  sector?: string | null;
  themes?: string[];
}

export type StopRule = 'cost8' | 'cost6' | 'ltp6' | 'sma20' | 'sma50' | 'atr2';

export const STOP_RULES: { id: StopRule; label: string; tip: string }[] = [
  { id: 'cost8', label: '8% below cost', tip: 'Minervini’s rule: cut a loss before it passes 7–8% of what you paid' },
  { id: 'cost6', label: '6% below cost', tip: 'A tighter stop, 6% below what you paid' },
  { id: 'ltp6', label: '6% below price', tip: 'A trailing stop 6% below the last close, so it moves with the price' },
  { id: 'sma20', label: 'Below 20-day', tip: 'Exit on a close below the 20-day average, for a short-term trend stop' },
  { id: 'sma50', label: 'Below 50-day', tip: 'Exit on a close below the 50-day average' },
  { id: 'atr2', label: '2× ATR', tip: 'A stop 2× the 14-day ATR below the last close' },
];

const KEY = 'holdings';

/** Split a CSV line, double quotes respected. */
function fields(line: string): string[] {
  const out: string[] = [];
  let cur = '';
  let quoted = false;
  for (let i = 0; i < line.length; i++) {
    const c = line[i]!;
    if (c === '"' && quoted && line[i + 1] === '"') {
      cur += '"';
      i++;
    } else if (c === '"') quoted = !quoted;
    else if (c === ',' && !quoted) {
      out.push(cur);
      cur = '';
    } else cur += c;
  }
  out.push(cur);
  return out.map((f) => f.trim());
}

/** The holdings in a broker's CSV: Zerodha's columns, or any that name an instrument, a quantity and an average cost. */
export function parseHoldings(text: string): Holding[] {
  const lines = text.split(/\r?\n/).filter((l) => l.trim());
  const head = fields(lines[0] ?? '').map((h) => h.replace(/^﻿/, '').toLowerCase());
  const col = (re: RegExp) => head.findIndex((h) => re.test(h));
  const [name, qty, avg, isin] = [col(/^(instrument|symbol|tradingsymbol|stock|scrip)/), col(/^(qty|quantity)/), col(/^(avg|average)/), col(/^isin/)];
  if (name < 0 || qty < 0 || avg < 0) throw new Error('no Instrument, Qty. and Avg. cost columns: export Holdings from Zerodha Console as CSV');
  const out: Holding[] = [];
  for (const line of lines.slice(1)) {
    const f = fields(line);
    const h: Holding = { instrument: (f[name] ?? '').toUpperCase(), qty: Number((f[qty] ?? '').replace(/,/g, '')), avg: Number((f[avg] ?? '').replace(/,/g, '')) };
    const code = isin < 0 ? '' : (f[isin] ?? '').toUpperCase();
    if (code) h.isin = code;
    if (h.instrument && Number.isFinite(h.qty) && h.qty > 0 && Number.isFinite(h.avg) && h.avg >= 0) out.push(h);
  }
  return out;
}

/** The NSE stock a holding is: the broker's series suffix (`-SM`, `-BE`) dropped, named as the server names it. */
export const marketOfHolding = (instrument: string): string => `index:${instrument.replace(/-(SM|ST|BE|BZ|EQ)$/, '').replace(/[^A-Z0-9]/g, '_')}_NS`;

export function loadHoldings(): Holding[] {
  try {
    const list = JSON.parse(readPref(KEY) ?? '[]') as Holding[];
    // Figures read back as numbers whatever was kept: a holding without them is left out.
    return Array.isArray(list)
      ? list.map((h): Holding => ({ instrument: String(h?.instrument ?? ''), qty: Number(h?.qty), avg: Number(h?.avg), ...(typeof h?.isin === 'string' && h.isin ? { isin: h.isin } : {}) })).filter((h) => h.instrument && h.qty > 0 && Number.isFinite(h.avg))
      : [];
  } catch {
    return [];
  }
}

export const saveHoldings = (list: Holding[]): void => writePref(KEY, JSON.stringify(list));

export type Broker = 'dhan' | 'zerodha';

/** One broker's part of a holding shown combined. */
export interface Leg {
  broker: Broker;
  holding: Holding;
}

/** A holding of both brokers' put together: the quantities added, the cost averaged by quantity, each broker's part kept. */
export interface Merged extends Holding {
  legs: Leg[];
}

/**
 * Dhan's holdings and Zerodha's as one list, a stock a row: two holdings are the
 * same stock when their ISINs match or, where either has none, when they name
 * the same NSE stock (the series suffix dropped). Two different ISINs are two
 * stocks whatever their names. Named as Dhan names it where Dhan holds it (the
 * live account's current name), else as the file does.
 */
export function mergeHoldings(dhan: readonly Holding[], zerodha: readonly Holding[]): Merged[] {
  const out: (Merged & { market: string })[] = [];
  const legs: Leg[] = [...dhan.map((holding) => ({ broker: 'dhan' as const, holding })), ...zerodha.map((holding) => ({ broker: 'zerodha' as const, holding }))];
  for (const leg of legs) {
    const h = leg.holding;
    const market = marketOfHolding(h.instrument);
    const same = out.find((m) => (m.isin && h.isin ? m.isin === h.isin : m.market === market));
    if (!same) {
      out.push({ instrument: h.instrument, qty: h.qty, avg: h.avg, ...(h.isin ? { isin: h.isin } : {}), legs: [leg], market });
      continue;
    }
    const qty = same.qty + h.qty;
    same.avg = qty > 0 ? (same.qty * same.avg + h.qty * h.avg) / qty : 0;
    same.qty = qty;
    same.isin ??= h.isin;
    same.legs.push(leg);
  }
  return out.map(({ market: _, ...m }) => m);
}

/** One holding as the panel shows it. */
export interface Position {
  holding: Holding;
  market: string;
  health: Health | null;
  invested: number;
  value: number;
  pnl: number;
  pnlPct: number;
  /** Its share of what the holdings are worth now, in percent. */
  weight: number;
  stop: number | null;
  /** The stop is the reader's own plan for this stock (lib/my-stops), not the rule's. */
  planned: boolean;
  /** What is lost from today's price if the stop is hit; 0 where the price is already under it. */
  risk: number;
  /** In a word: strong (trend template), up (above a rising 200-day), weak (under the 200-day), or unknown. */
  trend: 'strong' | 'up' | 'flat' | 'weak' | 'unknown';
  /** From the year's high, in percent (negative). */
  offHigh: number | null;
  /** What wants a look: a loss past 8% under the 200-day, a position past 20% of the whole, no price. */
  flags: string[];
}

export function stopOf(rule: StopRule, h: Holding, health: Health | null): number | null {
  if (rule === 'cost8') return h.avg * 0.92;
  if (rule === 'cost6') return h.avg * 0.94;
  if (!health) return null;
  if (rule === 'ltp6') return health.close * 0.94;
  if (rule === 'sma20') return health.sma20 ?? null;
  if (rule === 'sma50') return health.sma50;
  return health.atr === null ? null : health.close - 2 * health.atr;
}

/** `plan`: the stop the reader set for a stock, by market, in place of the rule's. */
export function positions(list: Holding[], health: Map<string, Health>, rule: StopRule, plan: (market: string) => number | null = () => null): Position[] {
  const rows = list.map((holding) => {
    const market = marketOfHolding(holding.instrument);
    const hl = health.get(market) ?? null;
    const price = hl?.close ?? 0;
    const invested = holding.qty * holding.avg;
    const value = holding.qty * price;
    const own = plan(market);
    const stop = own ?? stopOf(rule, holding, hl);
    const trend: Position['trend'] = !hl
      ? 'unknown'
      : hl.template
        ? 'strong'
        : hl.sma200 === null
          ? 'unknown'
          : hl.close > hl.sma200
            ? hl.rising200
              ? 'up'
              : 'flat'
            : 'weak';
    return {
      holding,
      market,
      health: hl,
      invested,
      value,
      pnl: hl ? value - invested : 0,
      pnlPct: hl && invested > 0 ? (value / invested - 1) * 100 : 0,
      weight: 0,
      stop,
      planned: own !== null,
      risk: hl && stop !== null ? Math.max(0, (price - stop) * holding.qty) : 0,
      trend,
      offHigh: hl && hl.high52 > 0 ? (price / hl.high52 - 1) * 100 : null,
      flags: [] as string[],
    };
  });
  const total = rows.reduce((a, r) => a + r.value, 0);
  for (const r of rows) {
    r.weight = total > 0 ? (r.value / total) * 100 : 0;
    if (!r.health) r.flags.push('No price available: it may be suspended, renamed or not listed on NSE');
    if (r.health && r.pnlPct <= -8 && r.trend === 'weak') r.flags.push('Down more than 8% and below its 200-day average');
    if (r.weight > 20) r.flags.push(`${r.weight.toFixed(0)}% of your portfolio is in this one stock`);
  }
  return rows;
}

export interface Summary {
  invested: number;
  value: number;
  pnl: number;
  pnlPct: number;
  /** Today's move of what is held, in rupees. */
  day: number;
  risk: number;
  /** Profit (or loss, below 0) against what was paid if every stop is hit: each stock sold at its stop. */
  atStops: number;
  /** The holdings' weighted price return over each span, as held now: not what was earned since buying. */
  returns: Record<'1M' | '3M' | '6M' | '1Y', number | null>;
}

export function summarise(rows: Position[]): Summary {
  const priced = rows.filter((r) => r.health);
  const invested = priced.reduce((a, r) => a + r.invested, 0);
  const value = priced.reduce((a, r) => a + r.value, 0);
  const day = priced.reduce((a, r) => a + r.value - r.value / (1 + r.health!.change / 100), 0);
  const weighted = (pick: (h: Health) => number | null) => {
    const have = priced.filter((r) => pick(r.health!) !== null);
    const worth = have.reduce((a, r) => a + r.value, 0);
    return worth > 0 && have.length > 0 ? have.reduce((a, r) => a + (r.value / worth) * pick(r.health!)!, 0) : null;
  };
  return {
    invested,
    value,
    pnl: value - invested,
    pnlPct: invested > 0 ? (value / invested - 1) * 100 : 0,
    day,
    // Sold at the stop where it is under today's price, else at today's price.
    atStops: priced.reduce((a, r) => a + ((r.stop !== null && r.stop < r.health!.close ? r.stop : r.health!.close) - r.holding.avg) * r.holding.qty, 0),
    risk: rows.reduce((a, r) => a + r.risk, 0),
    returns: { '1M': weighted((h) => h.ret1m), '3M': weighted((h) => h.ret3m), '6M': weighted((h) => h.ret6m), '1Y': weighted((h) => h.ret1y) },
  };
}

/** Returns over the same spans from a series' daily closes, oldest first: a benchmark's. */
export function returnsOf(closes: number[]): Summary['returns'] {
  const n = closes.length;
  const back = (d: number) => (n > d ? (closes[n - 1]! / closes[n - 1 - d]! - 1) * 100 : null);
  return { '1M': back(21), '3M': back(63), '6M': back(126), '1Y': back(252) };
}
