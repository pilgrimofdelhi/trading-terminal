/**
 * The owner's broker account (Dhan), read-only: funds, today's positions,
 * holdings, orders and trades, as `GET /api/broker/account` answers them (bins/server).
 * Asked every 10 s while a panel that shows it is on screen and NSE is open,
 * every 5 minutes otherwise; `refreshAccount` asks the server to sync at once.
 *
 * Read by panels/AccountPanel and panels/HoldingsPanel (its "Dhan (live)" source).
 * The figures in here are pure functions of the server's answer and the live
 * last prices, so they are tested without a page.
 */
import { createSignal } from 'solid-js';
import type { Holding } from './holdings';
import { sessionAt } from './market-clock';
import { authHeaders } from './owner';
import { everyVisible } from './visible-poll';

export type Product = 'intraday' | 'cnc' | 'margin' | 'mtf';

export interface Funds {
  available: number;
  used: number;
  collateral: number;
  withdrawable: number;
  sodLimit: number;
  receivable: number;
  blockedPayout: number;
}

export interface AccountPosition {
  market: string | null;
  symbol: string;
  exchange: string;
  product: Product;
  side: 'long' | 'short' | 'closed';
  netQty: number;
  buyQty: number;
  sellQty: number;
  buyAvg: number;
  sellAvg: number;
  avgPrice: number;
  ltp: number | null;
  realised: number;
  unrealised: number;
  dayPnl: number;
  carryForward: boolean;
}

export interface AccountHolding {
  market: string | null;
  symbol: string;
  isin: string;
  qty: number;
  t1Qty: number;
  mtfQty: number;
  mtfT1Qty: number;
  availableQty: number;
  collateralQty: number;
  avgCost: number;
  ltp: number | null;
  value: number;
  invested: number;
  pnl: number;
  pnlPct: number;
  /** Today's change of the holding, in rupees; null when the server does not know it. */
  dayChange: number | null;
}

export interface AccountOrder {
  id: string;
  market: string | null;
  symbol: string;
  side: 'buy' | 'sell';
  qty: number;
  filledQty: number;
  remainingQty: number;
  price: number;
  triggerPrice: number;
  avgPrice: number;
  type: 'limit' | 'market' | 'sl' | 'slm';
  product: string;
  validity: string;
  status: string;
  time: number | string | null;
  updated: number | string | null;
  error: string | null;
  tag: string | null;
}

export interface AccountTrade {
  id: string;
  orderId: string;
  market: string | null;
  symbol: string;
  side: 'buy' | 'sell';
  qty: number;
  price: number;
  product: string;
  time: number | string | null;
}

export interface Totals {
  invested: number;
  current: number;
  holdingsPnl: number;
  dayPnl: number;
  positionsRealised: number;
  positionsUnrealised: number;
}

export interface Account {
  broker: string;
  asOf: number;
  stale: boolean;
  error: string | null;
  funds: Funds | null;
  positions: AccountPosition[];
  holdings: AccountHolding[];
  orders: AccountOrder[];
  trades: AccountTrade[];
  totals: Totals;
}

// ---------------------------------------------------------------- reading the answer

type Obj = Record<string, unknown>;
const isObj = (v: unknown): v is Obj => typeof v === 'object' && v !== null && !Array.isArray(v);
/** A figure, 0 where the server sent none or nonsense: a missing number must never reach toFixed. */
const num = (v: unknown): number => {
  const n = typeof v === 'string' ? Number(v) : v;
  return typeof n === 'number' && Number.isFinite(n) ? n : 0;
};
const numOrNull = (v: unknown): number | null => {
  const n = typeof v === 'string' && v !== '' ? Number(v) : v;
  return typeof n === 'number' && Number.isFinite(n) ? n : null;
};
const text = (v: unknown): string => (typeof v === 'string' ? v : typeof v === 'number' ? String(v) : '');
const textOrNull = (v: unknown): string | null => (typeof v === 'string' && v ? v : null);
const when = (v: unknown): number | string | null => (typeof v === 'number' && Number.isFinite(v) ? v : typeof v === 'string' && v ? v : null);
const market = (v: unknown): string | null => (typeof v === 'string' && v.includes(':') ? v : null);
const list = <T>(v: unknown, read: (o: Obj) => T): T[] => (Array.isArray(v) ? v.filter(isObj).map(read) : []);
const oneOf = <T extends string>(v: unknown, of: readonly T[], fallback: T): T => (of.includes(v as T) ? (v as T) : fallback);

const PRODUCTS = ['intraday', 'cnc', 'margin', 'mtf'] as const;

/** The server's answer read defensively: every figure a number, every list a list. Null when it is not an account at all. */
export function parseAccount(raw: unknown): Account | null {
  if (!isObj(raw)) return null;
  const f = isObj(raw.funds) ? raw.funds : null;
  const t = isObj(raw.totals) ? raw.totals : {};
  return {
    broker: text(raw.broker) || 'dhan',
    asOf: num(raw.asOf),
    stale: raw.stale === true,
    error: textOrNull(raw.error),
    funds: f && { available: num(f.available), used: num(f.used), collateral: num(f.collateral), withdrawable: num(f.withdrawable), sodLimit: num(f.sodLimit), receivable: num(f.receivable), blockedPayout: num(f.blockedPayout) },
    positions: list(raw.positions, (p) => ({
      market: market(p.market),
      symbol: text(p.symbol),
      exchange: text(p.exchange),
      product: oneOf(p.product, PRODUCTS, 'intraday'),
      side: oneOf(p.side, ['long', 'short', 'closed'] as const, num(p.netQty) > 0 ? 'long' : num(p.netQty) < 0 ? 'short' : 'closed'),
      netQty: num(p.netQty),
      buyQty: num(p.buyQty),
      sellQty: num(p.sellQty),
      buyAvg: num(p.buyAvg),
      sellAvg: num(p.sellAvg),
      avgPrice: num(p.avgPrice),
      ltp: numOrNull(p.ltp),
      realised: num(p.realised),
      unrealised: num(p.unrealised),
      dayPnl: num(p.dayPnl),
      carryForward: p.carryForward === true,
    })),
    holdings: list(raw.holdings, (h) => ({
      market: market(h.market),
      symbol: text(h.symbol),
      isin: text(h.isin),
      qty: num(h.qty),
      t1Qty: num(h.t1Qty),
      mtfQty: num(h.mtfQty),
      mtfT1Qty: num(h.mtfT1Qty),
      availableQty: num(h.availableQty),
      collateralQty: num(h.collateralQty),
      avgCost: num(h.avgCost),
      ltp: numOrNull(h.ltp),
      value: num(h.value),
      invested: num(h.invested),
      pnl: num(h.pnl),
      pnlPct: num(h.pnlPct),
      dayChange: numOrNull(h.dayChange),
    })),
    orders: list(raw.orders, (o) => ({
      id: text(o.id),
      market: market(o.market),
      symbol: text(o.symbol),
      side: o.side === 'sell' ? 'sell' : 'buy',
      qty: num(o.qty),
      filledQty: num(o.filledQty),
      remainingQty: num(o.remainingQty),
      price: num(o.price),
      triggerPrice: num(o.triggerPrice),
      avgPrice: num(o.avgPrice),
      type: oneOf(o.type, ['limit', 'market', 'sl', 'slm'] as const, 'limit'),
      product: text(o.product),
      validity: text(o.validity),
      status: text(o.status),
      time: when(o.time),
      updated: when(o.updated),
      error: textOrNull(o.error),
      tag: textOrNull(o.tag),
    })),
    trades: list(raw.trades, (x) => ({
      id: text(x.id),
      orderId: text(x.orderId),
      market: market(x.market),
      symbol: text(x.symbol),
      side: x.side === 'sell' ? 'sell' : 'buy',
      qty: num(x.qty),
      price: num(x.price),
      product: text(x.product),
      time: when(x.time),
    })),
    totals: { invested: num(t.invested), current: num(t.current), holdingsPnl: num(t.holdingsPnl), dayPnl: num(t.dayPnl), positionsRealised: num(t.positionsRealised), positionsUnrealised: num(t.positionsUnrealised) },
  };
}

// ---------------------------------------------------------------- what went wrong, in plain words

export type Problem = 'signed-out' | 'not-owner' | 'no-broker' | 'token-expired' | 'server' | 'offline';

export interface Trouble {
  kind: Problem;
  text: string;
}

/** The words for an HTTP status that is not an account. */
export function troubleOf(status: number): Trouble {
  if (status === 401) return { kind: 'signed-out', text: 'You are not signed in. Sign in from Settings → Account to see your Dhan account here.' };
  if (status === 403) return { kind: 'not-owner', text: 'Only the owner of this Stonky server can see its broker account.' };
  if (status === 404 || status === 501) return { kind: 'no-broker', text: 'No Dhan account is set up on this server yet. Set it up in Settings → Broker.' };
  return { kind: 'server', text: `The server could not load your account just now (error ${status}). It will try again by itself.` };
}

/** Whether the broker's own error is its token running out. */
export const isTokenError = (error: string | null | undefined): boolean => !!error && /token|expired|unauthori[sz]ed|\b401\b|DH-901|invalid.*auth/i.test(error);

/** "12 s ago", "3 min ago", "2 h ago". */
export function ago(ms: number): string {
  const s = Math.max(0, Math.round(ms / 1000));
  if (s < 60) return `${s} s ago`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m} min ago`;
  const h = Math.floor(m / 60);
  return h < 48 ? `${h} h ago` : `${Math.floor(h / 24)} days ago`;
}

/** A warning above an account the server did answer: its token ran out, or the figures are old. Null when all is well. */
export function noticeOf(a: Account, now: number): { tone: 'warn' | 'bear'; text: string } | null {
  if (isTokenError(a.error)) return { tone: 'bear', text: `Dhan's access token has expired, so these figures are from ${ago(now - a.asOf)}. Paste a new token in Settings → Broker.` };
  if (a.stale || a.error) return { tone: 'warn', text: `Showing figures from ${ago(now - a.asOf)}: Dhan is not answering right now${a.error ? ` (${a.error})` : ''}.` };
  return null;
}

// ---------------------------------------------------------------- live prices over the server's

/** The last price streamed for a market, and when it came (epoch ms). */
export interface Live {
  price: number;
  at: number;
}

/** The live price where it is newer than the account's sync, else none. */
const fresher = (live: Live | undefined, asOf: number): number | null => (live && Number.isFinite(live.price) && live.price > 0 && live.at > asOf ? live.price : null);

export interface PositionRow extends AccountPosition {
  /** The price shown: the stream's where it is newer than the sync. */
  last: number | null;
  /** Whether `last` is the stream's. */
  live: boolean;
  /** Unrealised and total (realised + unrealised) P&L at `last`. */
  open: number;
  pnl: number;
  /** The unrealised P&L against what the open quantity cost, in percent; null when nothing is open. */
  pnlPct: number | null;
}

/**
 * A position at the live price: the server's unrealised P&L moved by what the
 * open quantity gained since the server's own last price (a short's quantity is
 * negative, so it gains as the price falls). A closed position has nothing open
 * to move.
 */
export function livePosition(p: AccountPosition, live: Live | undefined, asOf: number): PositionRow {
  const price = p.netQty === 0 ? null : fresher(live, asOf);
  const last = price ?? p.ltp;
  const open = price === null ? p.unrealised : p.ltp !== null ? p.unrealised + p.netQty * (price - p.ltp) : p.netQty * (price - p.avgPrice);
  const cost = Math.abs(p.netQty) * p.avgPrice;
  return { ...p, last, live: price !== null, open, pnl: p.realised + open, pnlPct: cost > 0 ? (open / cost) * 100 : null };
}

export interface HoldingRow extends AccountHolding {
  last: number | null;
  live: boolean;
}

/** A holding at the live price: its value, P&L and day's change moved to it. */
export function liveHolding(h: AccountHolding, live: Live | undefined, asOf: number): HoldingRow {
  const price = fresher(live, asOf);
  if (price === null) return { ...h, last: h.ltp, live: false };
  const value = h.qty * price;
  const pnl = value - h.invested;
  const dayChange = h.dayChange === null || h.ltp === null ? h.dayChange : h.dayChange + h.qty * (price - h.ltp);
  return { ...h, last: price, live: true, value, pnl, pnlPct: h.invested > 0 ? (pnl / h.invested) * 100 : 0, dayChange };
}

/** Open positions first, largest P&L swing first; closed ones after, dimmed by the panel. */
export function sortPositions(rows: PositionRow[]): PositionRow[] {
  return [...rows].sort((a, b) => Number(a.side === 'closed') - Number(b.side === 'closed') || Math.abs(b.pnl) - Math.abs(a.pnl));
}

export interface LiveTotals {
  invested: number;
  current: number;
  holdingsPnl: number;
  holdingsPnlPct: number | null;
  /** The holdings' change today, in rupees: the rows' sum where any is known, else the server's. */
  holdingsDay: number;
  realised: number;
  unrealised: number;
  /** Realised and unrealised together: the day's P&L on positions. */
  positionsPnl: number;
}

export function liveTotals(positions: PositionRow[], holdings: HoldingRow[], server: Totals): LiveTotals {
  const sum = <T>(rows: T[], pick: (r: T) => number) => rows.reduce((a, r) => a + pick(r), 0);
  const invested = sum(holdings, (h) => h.invested);
  const current = sum(holdings, (h) => h.value);
  const days = holdings.filter((h) => h.dayChange !== null);
  const realised = sum(positions, (p) => p.realised);
  const unrealised = sum(positions, (p) => p.open);
  return {
    invested,
    current,
    holdingsPnl: current - invested,
    holdingsPnlPct: invested > 0 ? (current / invested - 1) * 100 : null,
    holdingsDay: days.length ? sum(days, (h) => h.dayChange!) : server.dayPnl,
    realised,
    unrealised,
    positionsPnl: realised + unrealised,
  };
}

// ---------------------------------------------------------------- orders and trades

export type OrderState = 'open' | 'traded' | 'cancelled' | 'rejected' | 'other';

/** Dhan's (and most brokers') order statuses, in four words. */
export function orderState(status: string): OrderState {
  const s = status.toLowerCase();
  if (/reject/.test(s)) return 'rejected';
  if (/cancel|expire/.test(s)) return 'cancelled';
  if (/traded|complete|filled|executed/.test(s) && !/part/.test(s)) return 'traded';
  if (/pending|open|transit|trigger|part|modified|placed|new/.test(s)) return 'open';
  return 'other';
}

/** A time the server sent, as epoch ms: a number as it is, a date-time without a zone read as Mumbai's. */
export function timeMs(v: number | string | null): number {
  if (typeof v === 'number') return v;
  if (!v) return 0;
  const iso = v.trim().replace(' ', 'T');
  const zoned = /([zZ]|[+-]\d{2}:?\d{2})$/.test(iso) ? iso : `${iso}+05:30`;
  const ms = Date.parse(zoned);
  return Number.isFinite(ms) ? ms : 0;
}

/** `10:15:30`, Mumbai time. */
export function clockOf(v: number | string | null): string {
  const ms = timeMs(v);
  if (!ms) return typeof v === 'string' ? v : '–';
  return new Date(ms + 5.5 * 3_600_000).toISOString().slice(11, 19);
}

/** Newest first. */
export const newestFirst = <T extends { time: number | string | null }>(rows: readonly T[]): T[] => [...rows].sort((a, b) => timeMs(b.time) - timeMs(a.time));

export const PRODUCT_BADGE: Record<string, string> = { intraday: 'MIS', cnc: 'CNC', mtf: 'MTF', margin: 'NRML' };
export const productBadge = (p: string): string => PRODUCT_BADGE[p.toLowerCase()] ?? p.toUpperCase();

// ---------------------------------------------------------------- for the Holdings panel

/** Dhan's holdings as the Holdings panel's own (lib/holdings), named as the server names each stock. */
export function holdingsOfAccount(rows: readonly AccountHolding[]): Holding[] {
  return rows
    .map((h) => {
      // `index:M_M_NS` back to `M_M`, which the panel names again as the same market.
      const fromMarket = h.market?.startsWith('index:') && h.market.endsWith('_NS') ? h.market.slice(6, -3) : '';
      return { instrument: (fromMarket || h.symbol).toUpperCase(), qty: h.qty, avg: h.avgCost, ...(h.isin ? { isin: h.isin.toUpperCase() } : {}) };
    })
    .filter((h) => h.instrument && h.qty > 0 && Number.isFinite(h.avg));
}

export type HoldingsSource = 'dhan' | 'csv' | 'both';

/** The source the Holdings panel shows: the one chosen (Both is Dhan's and the CSV's together), else Dhan where the account answered, else the CSV. */
export const holdingsSource = (chosen: HoldingsSource | undefined, dhanAnswered: boolean): HoldingsSource => chosen ?? (dhanAnswered ? 'dhan' : 'csv');

// ---------------------------------------------------------------- asking the server

export type AccountState = { kind: 'loading' } | { kind: 'ok'; account: Account } | { kind: 'error'; trouble: Trouble; account?: Account };

/** One ask: the account, or what stopped it. */
export async function fetchAccount(fetcher: typeof fetch = fetch): Promise<{ account: Account } | { trouble: Trouble }> {
  let res: Response;
  try {
    res = await fetcher('/api/broker/account', { headers: authHeaders() });
  } catch {
    return { trouble: { kind: 'offline', text: 'Cannot reach the server. Check the connection; it will try again by itself.' } };
  }
  if (!res.ok) return { trouble: troubleOf(res.status) };
  try {
    const account = parseAccount(await res.json());
    return account ? { account } : { trouble: troubleOf(502) };
  } catch {
    return { trouble: troubleOf(502) };
  }
}

/** How often to ask: 10 s while NSE trades, 5 minutes otherwise or when the server said it never will (no broker, not the owner). */
export function pollEvery(now: number, last: AccountState): number {
  if (last.kind === 'error' && ['signed-out', 'not-owner', 'no-broker'].includes(last.trouble.kind)) return 5 * 60_000;
  return sessionAt(now).state === 'closed' ? 5 * 60_000 : 10_000;
}

const [state, setState] = createSignal<AccountState>({ kind: 'loading' });
const [syncing, setSyncing] = createSignal(false);
export { state as accountState, syncing as accountSyncing };

let lastAsk = 0;
let inFlight: Promise<void> | null = null;

/** Ask now; the account kept where the server failed after answering before. */
export function loadAccount(fetcher: typeof fetch = fetch): Promise<void> {
  inFlight ??= (async () => {
    lastAsk = Date.now();
    const got = await fetchAccount(fetcher);
    if ('account' in got) setState({ kind: 'ok', account: got.account });
    else {
      const prev = state();
      const kept = prev.kind === 'ok' ? prev.account : prev.kind === 'error' ? prev.account : undefined;
      // Signed out or not the owner: the figures must not stay on screen.
      const keep = kept && (got.trouble.kind === 'server' || got.trouble.kind === 'offline');
      setState(keep ? { kind: 'error', trouble: got.trouble, account: kept } : { kind: 'error', trouble: got.trouble });
    }
  })().finally(() => (inFlight = null));
  return inFlight;
}

/** The ↻ button: the server syncs with Dhan at once, then the account is asked again. */
export async function refreshAccount(fetcher: typeof fetch = fetch): Promise<void> {
  if (syncing()) return;
  setSyncing(true);
  try {
    await fetcher('/api/broker/account/refresh', { method: 'POST', headers: authHeaders() }).catch(() => undefined);
    // A poll's question on its way was asked before the sync: its answer is the old account, so ask again after it.
    if (inFlight) await inFlight;
    await loadAccount(fetcher);
  } finally {
    setSyncing(false);
  }
}

let watchers = 0;
let stopPoll: (() => void) | null = null;

/** Keep the account fresh while something on screen shows it. Returns the stop. */
export function watchAccount(): () => void {
  watchers++;
  if (watchers === 1) {
    if (Date.now() - lastAsk > 5_000) void loadAccount();
    stopPoll = everyVisible(() => {
      if (Date.now() - lastAsk >= pollEvery(Date.now(), state()) - 500) void loadAccount();
    }, 10_000);
  }
  let stopped = false;
  return () => {
    if (stopped) return;
    stopped = true;
    if (--watchers === 0) {
      stopPoll?.();
      stopPoll = null;
    }
  };
}

// ---------------------------------------------------------------- figures, Indian style

const grouped = new Map<number, Intl.NumberFormat>();
const fmt = (digits: number) => {
  let f = grouped.get(digits);
  if (!f) grouped.set(digits, (f = new Intl.NumberFormat('en-IN', { minimumFractionDigits: digits, maximumFractionDigits: digits })));
  return f;
};

/** `₹1,23,456.78`, `−₹4,560.00`, or `+₹…` with `sign`; a dash where there is no figure. */
export function rupees(v: number | null | undefined, digits = 2, sign = false): string {
  if (v == null || !Number.isFinite(v)) return '–';
  // Signed as shown: a figure that rounds to nothing is neither a gain nor a loss.
  const shown = Number(Math.abs(v).toFixed(digits));
  const s = shown === 0 ? '' : v < 0 ? '−' : sign && v > 0 ? '+' : '';
  return `${s}₹${fmt(digits).format(Math.abs(v))}`;
}

/** A price or quantity with Indian grouping, no symbol: `2,456.30`. */
export const grouped2 = (v: number | null | undefined, digits = 2): string => (v == null || !Number.isFinite(v) ? '–' : fmt(digits).format(v));

/** `+1.25%`, `−0.40%`, a dash where there is no figure. */
export const percent = (v: number | null | undefined, digits = 2): string => (v == null || !Number.isFinite(v) ? '–' : `${Number(Math.abs(v).toFixed(digits)) === 0 ? '' : v > 0 ? '+' : '−'}${fmt(digits).format(Math.abs(v))}%`);

/** The class for a gain or a loss. */
export const tone = (v: number | null | undefined): string => (v == null || !Number.isFinite(v) || v === 0 ? '' : v > 0 ? 'bull' : 'bear');
