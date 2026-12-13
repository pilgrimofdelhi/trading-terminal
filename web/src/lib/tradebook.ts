/**
 * A broker's tradebook (Zerodha Console → Reports → Tradebook, equity), kept in
 * this browser, matched into what was closed and what is still open:
 *
 * - A stock is followed by its ISIN, so a rename (ADANITRANS → ADANIENSOL)
 *   is one stock; a row without an ISIN takes its symbol's from another row.
 * - Each stock's day is netted first: what was both bought and sold that day
 *   is intraday (speculative business income, not capital gains), at the
 *   day's average prices, whichever came first.
 * - The rest is delivery, matched first in, first out across days: a sale
 *   held more than 12 months is long-term, else short-term.
 * - A sale with nothing bought before it in the tradebook (shares from before
 *   its first day, a bonus, a rights entitlement, units paid as a dividend)
 *   has no known cost: it is listed apart and left out of the gains.
 *
 * Gains are before brokerage, STT and other charges, which the tradebook does
 * not carry. Tax is estimated for listed equity only, at the rates of the sale
 * date; it is not tax advice.
 */
import { readPref, writePref } from './prefs';

export interface Trade {
  symbol: string;
  isin: string;
  /** `YYYY-MM-DD`. */
  date: string;
  time: string;
  exchange: string;
  buy: boolean;
  qty: number;
  price: number;
  id: string;
}

export interface Lot {
  date: string;
  qty: number;
  price: number;
}

export type GainKind = 'intraday' | 'short' | 'long';

export interface Closed {
  key: string;
  symbol: string;
  kind: GainKind;
  qty: number;
  buyDate: string;
  buyPrice: number;
  sellDate: string;
  sellPrice: number;
  gain: number;
  /** Not listed equity (a debt, gold or silver ETF, a government security): taxed by other rules. */
  other: boolean;
}

export interface Unmatched {
  symbol: string;
  date: string;
  qty: number;
  price: number;
}

export interface Open {
  key: string;
  symbol: string;
  isin: string;
  lots: Lot[];
  qty: number;
  cost: number;
}

export interface YearGains {
  /** `FY2024-25`. */
  fy: string;
  intraday: number;
  short: number;
  long: number;
  /** Gains on what is not listed equity, kept apart. */
  other: number;
  /** Tax estimated on the listed equity's short and long-term gains, after the year's long-term exemption. */
  tax: number;
}

export interface Book {
  closed: Closed[];
  unmatched: Unmatched[];
  open: Map<string, Open>;
  years: YearGains[];
  first: string | null;
  last: string | null;
}

const KEY = 'tradebook';

function fields(line: string): string[] {
  return line.split(',').map((f) => f.trim().replace(/^"|"$/g, ''));
}

/** A tradebook CSV's equity trades. */
export function parseTradebook(text: string): Trade[] {
  const lines = text.split(/\r?\n/).filter((l) => l.trim());
  const head = fields(lines[0] ?? '').map((h) => h.replace(/^﻿/, '').toLowerCase());
  const at = (name: string) => head.indexOf(name);
  const need = ['symbol', 'trade_date', 'trade_type', 'quantity', 'price'];
  if (need.some((n) => at(n) < 0)) throw new Error('not a tradebook: export it from Zerodha Console → Reports → Tradebook, Equity, as CSV');
  const out: Trade[] = [];
  for (const line of lines.slice(1)) {
    const f = fields(line);
    const get = (n: string) => (at(n) < 0 ? '' : (f[at(n)] ?? ''));
    if (get('segment') && get('segment').toUpperCase() !== 'EQ') continue;
    const t: Trade = {
      symbol: get('symbol').toUpperCase(),
      isin: get('isin').toUpperCase(),
      date: get('trade_date').slice(0, 10),
      time: get('order_execution_time') || get('trade_date'),
      exchange: get('exchange').toUpperCase(),
      buy: get('trade_type').toLowerCase() === 'buy',
      qty: Number(get('quantity')),
      price: Number(get('price')),
      id: get('trade_id'),
    };
    if (t.symbol && /^\d{4}-\d{2}-\d{2}$/.test(t.date) && t.qty > 0 && t.price >= 0) out.push(t);
  }
  return out;
}

const idOf = (t: Trade) => `${t.exchange}|${t.id}|${t.date}|${t.symbol}|${t.buy ? 'B' : 'S'}|${t.qty}`;

/** Two lists of trades as one, a trade in both kept once. */
export function mergeTrades(a: Trade[], b: Trade[]): Trade[] {
  const seen = new Map<string, Trade>();
  for (const t of [...a, ...b]) seen.set(idOf(t), t);
  return [...seen.values()].sort((x, y) => (x.time < y.time ? -1 : x.time > y.time ? 1 : 0));
}

export function loadTrades(): Trade[] {
  try {
    const raw = JSON.parse(readPref(KEY) ?? '[]') as unknown[][];
    return raw.map(([symbol, isin, date, time, exchange, buy, qty, price, id]) => ({ symbol, isin, date, time, exchange, buy, qty, price, id }) as Trade);
  } catch {
    return [];
  }
}

export const saveTrades = (list: Trade[]): void => writePref(KEY, JSON.stringify(list.map((t) => [t.symbol, t.isin, t.date, t.time, t.exchange, t.buy, t.qty, t.price, t.id])));

/** `FY2024-25` for a date: India's financial year runs April to March. */
export function fyOf(date: string): string {
  const y = Number(date.slice(0, 4));
  const start = Number(date.slice(5, 7)) >= 4 ? y : y - 1;
  return `FY${start}-${String((start + 1) % 100).padStart(2, '0')}`;
}

/** Held more than 12 months: sold after the day a year on from the buy. */
export function isLong(buy: string, sell: string): boolean {
  const year = `${Number(buy.slice(0, 4)) + 1}${buy.slice(4)}`;
  return sell > year;
}

/** Not listed equity, by its name: debt, gold and silver ETFs and government securities are taxed by other rules. */
export const isOther = (symbol: string): boolean => /LIQUID|GOLD|SILVER|GILT|BOND|^\d+GS\d+/.test(symbol);

/** Rates changed on 23 July 2024 (Budget 2024): short-term 15% → 20%, long-term 10% → 12.5%; the long-term exemption ₹1 lakh → ₹1.25 lakh from FY2024-25. */
const RATE_CHANGE = '2024-07-23';

export function analyse(trades: Trade[]): Book {
  // One key a stock: its ISIN, from any row of its symbol where a row has none.
  const isinOf = new Map<string, string>();
  for (const t of trades) if (t.isin && !isinOf.has(t.symbol)) isinOf.set(t.symbol, t.isin);
  const keyOf = (t: Trade) => t.isin || isinOf.get(t.symbol) || t.symbol;
  // The latest symbol of each stock names it.
  const name = new Map<string, string>();
  const isin = new Map<string, string>();
  for (const t of [...trades].sort((a, b) => (a.time < b.time ? -1 : 1))) {
    name.set(keyOf(t), t.symbol);
    if (t.isin || isinOf.get(t.symbol)) isin.set(keyOf(t), t.isin || isinOf.get(t.symbol)!);
  }
  // Each stock's day, netted.
  const days = new Map<string, { key: string; date: string; bq: number; bv: number; sq: number; sv: number }>();
  for (const t of trades) {
    const k = `${keyOf(t)}|${t.date}`;
    const d = days.get(k) ?? { key: keyOf(t), date: t.date, bq: 0, bv: 0, sq: 0, sv: 0 };
    if (t.buy) {
      d.bq += t.qty;
      d.bv += t.qty * t.price;
    } else {
      d.sq += t.qty;
      d.sv += t.qty * t.price;
    }
    days.set(k, d);
  }
  const closed: Closed[] = [];
  const unmatched: Unmatched[] = [];
  const lots = new Map<string, Lot[]>();
  for (const d of [...days.values()].sort((a, b) => (a.date < b.date ? -1 : a.date > b.date ? 1 : 0))) {
    const symbol = name.get(d.key) ?? d.key;
    const other = isOther(symbol);
    const [buyAvg, sellAvg] = [d.bq > 0 ? d.bv / d.bq : 0, d.sq > 0 ? d.sv / d.sq : 0];
    const both = Math.min(d.bq, d.sq);
    if (both > 0) closed.push({ key: d.key, symbol, kind: 'intraday', qty: both, buyDate: d.date, buyPrice: buyAvg, sellDate: d.date, sellPrice: sellAvg, gain: both * (sellAvg - buyAvg), other });
    const list = lots.get(d.key) ?? [];
    lots.set(d.key, list);
    if (d.bq > both) list.push({ date: d.date, qty: d.bq - both, price: buyAvg });
    let selling = d.sq - both;
    while (selling > 1e-9 && list.length > 0) {
      const lot = list[0]!;
      const take = Math.min(selling, lot.qty);
      closed.push({ key: d.key, symbol, kind: isLong(lot.date, d.date) ? 'long' : 'short', qty: take, buyDate: lot.date, buyPrice: lot.price, sellDate: d.date, sellPrice: sellAvg, gain: take * (sellAvg - lot.price), other });
      lot.qty -= take;
      selling -= take;
      if (lot.qty <= 1e-9) list.shift();
    }
    if (selling > 1e-9) unmatched.push({ symbol, date: d.date, qty: selling, price: sellAvg });
  }
  const open = new Map<string, Open>();
  for (const [key, list] of lots) {
    const qty = list.reduce((a, l) => a + l.qty, 0);
    if (qty > 1e-9) open.set(key, { key, symbol: name.get(key) ?? key, isin: isin.get(key) ?? '', lots: list, qty, cost: list.reduce((a, l) => a + l.qty * l.price, 0) });
  }
  // A year's gains, and the tax on its listed equity.
  const byYear = new Map<string, YearGains & { stEarly: number; stLate: number; ltEarly: number; ltLate: number }>();
  for (const c of closed) {
    const fy = fyOf(c.sellDate);
    const y = byYear.get(fy) ?? { fy, intraday: 0, short: 0, long: 0, other: 0, tax: 0, stEarly: 0, stLate: 0, ltEarly: 0, ltLate: 0 };
    if (c.other) y.other += c.gain;
    else if (c.kind === 'intraday') y.intraday += c.gain;
    else if (c.kind === 'short') {
      y.short += c.gain;
      if (c.sellDate < RATE_CHANGE) y.stEarly += c.gain;
      else y.stLate += c.gain;
    } else {
      y.long += c.gain;
      if (c.sellDate < RATE_CHANGE) y.ltEarly += c.gain;
      else y.ltLate += c.gain;
    }
    byYear.set(fy, y);
  }
  const share = (a: number, b: number) => (Math.max(0, a) + Math.max(0, b) > 0 ? Math.max(0, a) / (Math.max(0, a) + Math.max(0, b)) : 0);
  const years = [...byYear.values()]
    .map(({ stEarly, stLate, ltEarly, ltLate, ...y }) => {
      // A short-term loss is set off against long-term gains; a long-term loss only against long-term gains.
      let st = stEarly + stLate;
      let lt = ltEarly + ltLate;
      if (st < 0) {
        lt += st;
        st = 0;
      }
      const exempt = y.fy >= 'FY2024-25' ? 125_000 : 100_000;
      const ltTaxed = Math.max(0, lt - exempt);
      // Each taxed at the rates of when its gains were made, before or after 23 July 2024.
      const stShare = share(stEarly, stLate);
      const ltShare = share(ltEarly, ltLate);
      const tax = st * (stShare * 0.15 + (1 - stShare) * 0.2) + ltTaxed * (ltShare * 0.1 + (1 - ltShare) * 0.125);
      return { ...y, tax };
    })
    .sort((a, b) => (a.fy < b.fy ? 1 : -1));
  const dates = trades.map((t) => t.date).sort();
  return { closed, unmatched, open, years, first: dates[0] ?? null, last: dates[dates.length - 1] ?? null };
}

/** The annual rate that brings dated cash flows to nothing (XIRR); null where none does. */
export function xirr(flows: { date: string; amount: number }[]): number | null {
  if (!flows.some((f) => f.amount > 0) || !flows.some((f) => f.amount < 0)) return null;
  const t0 = Date.parse(flows[0]!.date);
  const at = flows.map((f) => ({ years: (Date.parse(f.date) - t0) / (365 * 86_400_000), amount: f.amount }));
  const npv = (r: number) => at.reduce((a, f) => a + f.amount / (1 + r) ** f.years, 0);
  let [lo, hi] = [-0.9999, 100];
  if (npv(lo) * npv(hi) > 0) return null;
  for (let i = 0; i < 200; i++) {
    const mid = (lo + hi) / 2;
    if (npv(lo) * npv(mid) <= 0) hi = mid;
    else lo = mid;
  }
  return ((lo + hi) / 2) * 100;
}

/**
 * The money in and out of what was matched, what is still open valued at
 * `prices` today: for XIRR. A sale with no known cost is left out, as it
 * would count money back with none put in.
 */
export function flowsOf(book: Book, prices: (symbol: string) => number | null, today: string): { date: string; amount: number }[] {
  const flows: { date: string; amount: number }[] = [];
  for (const c of book.closed) {
    if (c.kind === 'intraday') flows.push({ date: c.sellDate, amount: c.gain });
    else flows.push({ date: c.buyDate, amount: -c.qty * c.buyPrice }, { date: c.sellDate, amount: c.qty * c.sellPrice });
  }
  for (const o of book.open.values()) {
    const p = prices(o.symbol);
    if (p === null) continue;
    for (const l of o.lots) flows.push({ date: l.date, amount: -l.qty * l.price });
    flows.push({ date: today, amount: p * o.qty });
  }
  return flows.sort((a, b) => (a.date < b.date ? -1 : a.date > b.date ? 1 : 0));
}
