/**
 * A broker's tradebook (Zerodha Console → Reports → Tradebook, equity), kept on
 * the owner's server or in this browser (lib/tradebook-store), matched into what was closed and what is still open:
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
import { clearPref, readPref, writePref } from './prefs';

export interface Trade {
  symbol: string;
  isin: string;
  /** `YYYY-MM-DD`. */
  date: string;
  /** `YYYY-MM-DDTHH:MM:SS` in India, or the date alone where the file has no time. */
  time: string;
  exchange: string;
  buy: boolean;
  qty: number;
  price: number;
  id: string;
  /** The order it filled; none on trades kept before order ids were read. */
  order?: string;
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

/** A CSV line's fields: quoted ones may hold commas, and `""` for a quote. */
function fields(line: string): string[] {
  const out: string[] = [];
  let [at, quoted] = ['', false];
  for (let i = 0; i < line.length; i += 1) {
    const c = line[i]!;
    if (quoted) {
      if (c !== '"') at += c;
      else if (line[i + 1] === '"') at += line[(i += 1)];
      else quoted = false;
    } else if (c === '"') quoted = true;
    else if (c === ',') {
      out.push(at.trim());
      at = '';
    } else at += c;
  }
  out.push(at.trim());
  return out;
}

/** `2026-12-14`, `14-12-2026` or `14/12/2026` (India writes the day first) as `2026-12-14`; '' for anything else. */
function dayOf(s: string): string {
  const [, y, m, d] = /^(\d{4})[-/](\d{2})[-/](\d{2})(?!\d)/.exec(s) ?? [];
  if (y) return `${y}-${m}-${d}`;
  const [, d2, m2, y2] = /^(\d{2})[-/](\d{2})[-/](\d{4})(?!\d)/.exec(s) ?? [];
  return y2 ? `${y2}-${m2}-${d2}` : '';
}

/** `2026-05-04` as `2026-04-05`: the other way of reading a day written with slashes. */
const swapped = (d: string): string => `${d.slice(0, 5)}${d.slice(8)}-${d.slice(5, 7)}`;
const YEAR_FIRST = /^\d{4}[-/]/;

/** An id as Excel writes a long number, `1.3E+15`: rounded, so many trades share it. */
const ROUNDED = /^\d(\.\d+)?E\+\d+$/i;
const EXCEL_IDS = 'Excel changed the ids in this file: download it again from Console and choose it without opening it.';

/** What a file's rows were: the equity trades, and how many were left out. */
export interface TradebookFile {
  trades: Trade[];
  /** Rows of futures, options, currency and commodities: only shares are read. */
  derivatives: number;
  /** Rows with no symbol, day, side, quantity or price that can be read. */
  unread: number;
}

const HOW = 'Choose the tradebook: Console → Reports → Tradebook → Equity, as CSV.';

/** Why a file with no tradebook header is not one, in the reader's words. */
function notATradebook(text: string, heads: string[][]): string {
  if (text.startsWith('PK')) return 'This is an Excel file. Download the tradebook again from Console, as CSV, and choose that file without opening it in Excel.';
  const holdings = heads.some((h) => h.some((c) => /^(instrument|symbol|tradingsymbol)$/.test(c)) && h.some((c) => /^(qty|quantity|quantity_)/.test(c)) && h.some((c) => /^(avg|average|buy_avg)/.test(c)));
  if (holdings) return `This is the holdings file: it has no buy or sell dates. ${HOW}`;
  return `This is not a tradebook. ${HOW}`;
}

/** A tradebook CSV read: its columns in any order, quoted or not, a few lines of heading before them allowed. */
export function readTradebook(text: string): TradebookFile {
  const lines = text.replace(/^\uFEFF/, '').split(/\r\n|\n|\r/).filter((l) => l.trim());
  const heads = lines.slice(0, 30).map((l) => fields(l).map((h) => h.replace(/^\uFEFF/, '').toLowerCase().replace(/[^a-z]+/g, '_').replace(/_$/, '')));
  const row = heads.findIndex((h) => ['symbol', 'trade_date', 'trade_type', 'quantity', 'price'].every((n) => h.includes(n)));
  if (row < 0) throw new Error(notATradebook(text, heads));
  const at = new Map(heads[row]!.map((name, i) => [name, i]));
  const out: TradebookFile = { trades: [], derivatives: 0, unread: 0 };
  for (const line of lines.slice(row + 1)) {
    const f = fields(line);
    const get = (n: string) => f[at.get(n) ?? -1] ?? '';
    if (get('segment') && !/^(EQ|NSE_EQ|BSE_EQ|EQUITY)$/i.test(get('segment'))) {
      out.derivatives += 1;
      continue;
    }
    if (ROUNDED.test(get('trade_id')) || ROUNDED.test(get('order_id'))) throw new Error(EXCEL_IDS);
    const done = get('order_execution_time');
    const doneOn = dayOf(done);
    let date = dayOf(get('trade_date'));
    // `05/04/2026` done on `2026-05-04`: a month written first, as Excel set for America saves it.
    if (YEAR_FIRST.test(done) && !YEAR_FIRST.test(get('trade_date')) && date && doneOn === swapped(date)) date = doneOn;
    // The time on that day; a time alone is the trade date's.
    const clock = /(?:^|[T ])(\d{2}:\d{2}:\d{2})(?:\.\d+)?$/.exec(done)?.[1];
    const time = clock && (doneOn || date) === date ? `${date}T${clock}` : '';
    const side = get('trade_type').toLowerCase();
    const num = (n: string) => (get(n) ? Number(get(n).replace(/,/g, '')) : Number.NaN);
    const t: Trade = { symbol: get('symbol').toUpperCase(), isin: get('isin').toUpperCase(), date, time: time || date, exchange: get('exchange').toUpperCase(), buy: side === 'buy' || side === 'b', qty: num('quantity'), price: num('price'), id: get('trade_id'), order: get('order_id') };
    if (t.symbol && date && !Number.isNaN(Date.parse(date)) && /^(buy|sell|b|s)$/.test(side) && t.qty > 0 && t.price >= 0) out.trades.push(t);
    else out.unread += 1;
  }
  return out;
}

/** A tradebook CSV's equity trades. */
export const parseTradebook = (text: string): Trade[] => readTradebook(text).trades;

const idOf = (t: Trade) => `${t.exchange}|${t.id}|${t.date}|${t.symbol}|${t.buy ? 'B' : 'S'}|${t.qty}${t.id ? '' : `|${t.time}|${t.price}`}`;

/**
 * Two lists of trades as one, a trade in both kept once (in this browser only; the server
 * merges its own, bins/server tradebook.rs): the later list's row, with the order id either
 * has. Rows with no trade id that are alike are counted, so two fills alike stay two.
 Two rows of one
 * list under the same ids at different prices are two trades.
 */
export function mergeTrades(a: Trade[], b: Trade[]): Trade[] {
  const seen = new Map<string, Trade>();
  for (const list of [a, b]) {
    const alike = new Map<string, number>();
    const prices = new Map<string, number[]>();
    for (const t of list) {
      let id = idOf(t);
      if (!t.id) {
        const n = alike.get(id) ?? 0;
        alike.set(id, n + 1);
        id += `|${n}`;
      } else {
        const at = prices.get(id) ?? [];
        prices.set(id, at);
        if (!at.includes(t.price)) at.push(t.price);
        id += `|${at.indexOf(t.price)}`;
      }
      const order = t.order || seen.get(id)?.order;
      seen.set(id, order && !t.order ? { ...t, order } : t);
    }
  }
  return [...seen.values()].sort((x, y) => (x.time < y.time ? -1 : x.time > y.time ? 1 : 0));
}

/** A trade as a plain list, as this browser and the server keep it. */
export type TradeRow = [string, string, string, string, string, boolean, number, number, string, string?];
export const rowOf = (t: Trade): TradeRow => [t.symbol, t.isin, t.date, t.time, t.exchange, t.buy, t.qty, t.price, t.id, t.order ?? ''];
export const tradeOf = ([symbol, isin, date, time, exchange, buy, qty, price, id, order]: TradeRow): Trade => ({ symbol, isin, date, time: time || date, exchange, buy, qty, price, id, ...(order ? { order } : {}) });

/** The trades kept in this browser. */
export function loadTrades(): Trade[] {
  try {
    return (JSON.parse(readPref(KEY) ?? '[]') as TradeRow[]).map(tradeOf);
  } catch {
    return [];
  }
}

export const saveTrades = (list: Trade[]): void => (list.length ? writePref(KEY, JSON.stringify(list.map(rowOf))) : clearPref(KEY));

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
