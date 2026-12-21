/**
 * The automatic trade journal (Phase D): every paper position and Dhan round
 * trip the server journalled by itself, its stats, and the owner's tags,
 * notes and rating, as `/api/journal/{trades,stats,export.csv}` answer them
 * (docs/phase-d/design.md). Read by panels/TradeJournalPanel only (lazy).
 * Everything that is not a fetch is a pure function, tested without a page.
 */
import { authHeaders } from './owner';
import { parseRegimeTag, reasonOf, type RegimeTag, troubleOf, type Result } from './trade';

// ---------------------------------------------------------------- the contract

export type Source = 'paper' | 'dhan' | 'both';
export type Preset = 'today' | 'week' | 'month' | 'all' | 'custom';

export interface Leg {
  ts: number;
  qty: number;
  price: number;
  expected: number | null;
  reason: string;
  gap: boolean;
}

export interface StopStep {
  ts: number;
  why: string;
  from: number | null;
  to: number;
}

export interface Moment {
  ts: number;
  kind: string;
  text: string;
}

export interface Charges {
  brokerage: number;
  stt: number;
  exchange: number;
  sebi: number;
  gst: number;
  stamp: number;
  dp: number;
  total: number;
}

export interface Review {
  ts: number;
  carry: boolean;
  checks: Record<string, boolean>;
  reasons: string[];
  decidedBy: string;
}

/** A list row; the detail adds `timeline`, `stopMoves`, `bars`. */
export interface JTrade {
  id: string;
  source: 'paper' | 'dhan';
  market: string;
  symbol: string;
  template: string;
  origin: string;
  side: 'long' | 'short';
  product: string;
  productPath: string;
  status: 'open' | 'closed';
  entryTime: number;
  entryDay: string;
  entryPrice: number | null;
  plannedEntry: number | null;
  slippageRs: number | null;
  slippageBps: number | null;
  initialStop: number | null;
  stopBasis: string | null;
  qty: number;
  riskRs: number | null;
  riskPct: number | null;
  partials: Leg[];
  exits: Leg[];
  exitTime: number | null;
  exitDay: string | null;
  exitPrice: number | null;
  exitReason: string | null;
  holdingMs: number | null;
  pnlGross: number | null;
  charges: Charges;
  interest: number;
  pnlNet: number | null;
  rMultiple: number | null;
  maeR: number | null;
  mfeR: number | null;
  maeRs: number | null;
  mfeRs: number | null;
  rvol: number | null;
  pdh: number | null;
  abovePdhPct: number | null;
  entryNo: number | null;
  review: Review | null;
  carried: boolean;
  /** The carry to MTF: a sale of the intraday shares and a buy back as MTF (`sold` and the prices absent for an older, in-place one). */
  carry?: Carry | null;
  autoTags: string[];
  tags: string[];
  notes: string;
  rating: number | null;
  linked: string | null;
  /** Sized by the market regime ("Scale risk by market regime" on): absent when not. */
  regime?: RegimeTag | null;
}

export interface Carry {
  ts: number;
  qty: number;
  stop: number;
  trimQty: number;
  sold?: number | null;
  sellPrice?: number | null;
  buyPrice?: number | null;
  /** (buy back − sale) × qty, already in the P&L. */
  switchCost?: number | null;
}

/** `[time, open, high, low, close, volume]`. */
export type Bar = [number, number, number, number, number, number];

export interface JDetail extends JTrade {
  stopMoves: StopStep[];
  timeline: Moment[];
  bars: Bar[];
}

export interface Options {
  tags: { tag: string; count: number }[];
  templates: string[];
  products: { key: string; label: string }[];
  symbols: string[];
}

export interface TradePage {
  total: number;
  page: number;
  limit: number;
  trades: JTrade[];
  options: Options;
}

export interface Group {
  key: string;
  trades: number;
  wins: number;
  losses: number;
  winRate: number | null;
  grossPnl: number;
  netPnl: number;
  totalR: number;
  avgR: number | null;
  profitFactor: number | null;
}

export interface Brief {
  id: string;
  symbol: string;
  day: string;
  pnlNet: number | null;
  rMultiple: number | null;
}

export interface Summary {
  trades: number;
  open: number;
  wins: number;
  losses: number;
  scratches: number;
  winRate: number | null;
  avgWinRs: number | null;
  avgLossRs: number | null;
  avgWinR: number | null;
  avgLossR: number | null;
  expectancyR: number | null;
  expectancyRs: number | null;
  profitFactor: number | null;
  grossPnl: number;
  charges: number;
  interest: number;
  netPnl: number;
  totalR: number;
  rTrades: number;
  maxDrawdownRs: number;
  maxDrawdownR: number;
  best: Brief | null;
  worst: Brief | null;
  avgHoldingMs: number | null;
  avgMaeR: number | null;
  avgMfeR: number | null;
  partialPct: number | null;
  carriedPct: number | null;
  carried: Group;
}

export interface EquityPoint {
  ts: number;
  id: string;
  symbol: string;
  r: number | null;
  net: number | null;
  cumR: number;
  cumNet: number;
}

export interface Adherence {
  blocked: number;
  blockedBy: { key: string; label: string; count: number }[];
  ticketsRejected: number;
  ticketsExpired: number;
  ticketsRefused: number;
  entriesCancelled: number;
  ownerOverrides: number;
  manualStopMoves: number;
  manualExits: number;
  manualTrades: number;
  killDays: number;
}

export const TABLES = ['daily', 'weekly', 'byTemplate', 'byTag', 'byProduct', 'byTimeBucket', 'byWeekday', 'bySymbol'] as const;
export type TableKey = (typeof TABLES)[number];
export const TABLE_LABEL: Record<TableKey, string> = {
  daily: 'Daily',
  weekly: 'Weekly',
  byTemplate: 'Template',
  byTag: 'Tag',
  byProduct: 'Product',
  byTimeBucket: 'Entry time',
  byWeekday: 'Weekday',
  bySymbol: 'Stock',
};

export interface JStats {
  summary: Summary;
  equity: EquityPoint[];
  tables: Record<TableKey, Group[]>;
  adherence: Adherence;
  options: Options;
}

// ---------------------------------------------------------------- parsing

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
const num = (v: unknown): number => (typeof v === 'number' && Number.isFinite(v) ? v : 0);
const opt = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null);
const str = (v: unknown): string => (typeof v === 'string' ? v : '');
const optStr = (v: unknown): string | null => (typeof v === 'string' ? v : null);
const strs = (v: unknown): string[] => (Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : []);
const arr = <T>(v: unknown, f: (x: Record<string, unknown>) => T): T[] => (Array.isArray(v) ? v.filter(isObj).map(f) : []);

const leg = (o: Record<string, unknown>): Leg => ({ ts: num(o.ts), qty: num(o.qty), price: num(o.price), expected: opt(o.expected), reason: str(o.reason), gap: o.gap === true });

function charges(v: unknown): Charges {
  const o = isObj(v) ? v : {};
  return { brokerage: num(o.brokerage), stt: num(o.stt), exchange: num(o.exchange), sebi: num(o.sebi), gst: num(o.gst), stamp: num(o.stamp), dp: num(o.dp), total: num(o.total) };
}

function review(v: unknown): Review | null {
  if (!isObj(v)) return null;
  const checks: Record<string, boolean> = {};
  if (isObj(v.checks)) for (const [k, x] of Object.entries(v.checks)) checks[k] = x === true;
  return { ts: num(v.ts), carry: v.carry === true, checks, reasons: strs(v.reasons), decidedBy: str(v.decidedBy) || 'rules' };
}

function carry(v: unknown): Carry | null {
  if (!isObj(v)) return null;
  return { ts: num(v.ts), qty: num(v.qty), stop: num(v.stop), trimQty: num(v.trimQty), sold: opt(v.sold), sellPrice: opt(v.sellPrice), buyPrice: opt(v.buyPrice), switchCost: opt(v.switchCost) };
}

export function parseTrade(v: unknown): JTrade | null {
  if (!isObj(v) || typeof v.id !== 'string' || typeof v.symbol !== 'string') return null;
  return {
    id: v.id,
    source: v.source === 'dhan' ? 'dhan' : 'paper',
    market: str(v.market),
    symbol: v.symbol,
    template: str(v.template) || 'Manual',
    origin: str(v.origin),
    side: v.side === 'short' ? 'short' : 'long',
    product: str(v.product),
    productPath: str(v.productPath) || str(v.product).toUpperCase(),
    status: v.status === 'open' ? 'open' : 'closed',
    entryTime: num(v.entryTime),
    entryDay: str(v.entryDay),
    entryPrice: opt(v.entryPrice),
    plannedEntry: opt(v.plannedEntry),
    slippageRs: opt(v.slippageRs),
    slippageBps: opt(v.slippageBps),
    initialStop: opt(v.initialStop),
    stopBasis: optStr(v.stopBasis),
    qty: num(v.qty),
    riskRs: opt(v.riskRs),
    riskPct: opt(v.riskPct),
    partials: arr(v.partials, leg),
    exits: arr(v.exits, leg),
    exitTime: opt(v.exitTime),
    exitDay: optStr(v.exitDay),
    exitPrice: opt(v.exitPrice),
    exitReason: optStr(v.exitReason),
    holdingMs: opt(v.holdingMs),
    pnlGross: opt(v.pnlGross),
    charges: charges(v.charges),
    interest: num(v.interest),
    pnlNet: opt(v.pnlNet),
    rMultiple: opt(v.rMultiple),
    maeR: opt(v.maeR),
    mfeR: opt(v.mfeR),
    maeRs: opt(v.maeRs),
    mfeRs: opt(v.mfeRs),
    rvol: opt(v.rvol),
    pdh: opt(v.pdh),
    abovePdhPct: opt(v.abovePdhPct),
    entryNo: opt(v.entryNo),
    review: review(v.review),
    carried: v.carried === true,
    carry: carry(v.carry),
    autoTags: strs(v.autoTags),
    tags: strs(v.tags),
    notes: str(v.notes),
    rating: opt(v.rating),
    linked: optStr(v.linked),
    ...(isObj(v.regime) ? { regime: parseRegimeTag(v.regime) } : {}),
  };
}

export function parseDetail(v: unknown): JDetail | null {
  const t = parseTrade(v);
  if (!t || !isObj(v)) return null;
  const bars: Bar[] = Array.isArray(v.bars)
    ? v.bars.filter((b): b is number[] => Array.isArray(b) && b.length >= 5 && b.slice(0, 5).every((x) => typeof x === 'number' && Number.isFinite(x))).map((b) => [b[0], b[1], b[2], b[3], b[4], num(b[5])] as Bar)
    : [];
  return {
    ...t,
    stopMoves: arr(v.stopMoves, (o) => ({ ts: num(o.ts), why: str(o.why), from: opt(o.from), to: num(o.to) })),
    timeline: arr(v.timeline, (o) => ({ ts: num(o.ts), kind: str(o.kind), text: str(o.text) })),
    bars,
  };
}

function options(v: unknown): Options {
  const o = isObj(v) ? v : {};
  return {
    tags: arr(o.tags, (t) => ({ tag: str(t.tag), count: num(t.count) })).filter((t) => t.tag),
    templates: strs(o.templates),
    products: arr(o.products, (p) => ({ key: str(p.key), label: str(p.label) || str(p.key) })).filter((p) => p.key),
    symbols: strs(o.symbols),
  };
}

export function parsePage(v: unknown): TradePage | null {
  if (!isObj(v) || !Array.isArray(v.trades)) return null;
  return { total: num(v.total), page: num(v.page) || 1, limit: num(v.limit) || 50, trades: v.trades.map(parseTrade).filter((t): t is JTrade => t !== null), options: options(v.options) };
}

const group = (o: Record<string, unknown>): Group => ({
  key: str(o.key),
  trades: num(o.trades),
  wins: num(o.wins),
  losses: num(o.losses),
  winRate: opt(o.winRate),
  grossPnl: num(o.grossPnl),
  netPnl: num(o.netPnl),
  totalR: num(o.totalR),
  avgR: opt(o.avgR),
  profitFactor: opt(o.profitFactor),
});

const brief = (v: unknown): Brief | null => (isObj(v) && typeof v.id === 'string' ? { id: v.id, symbol: str(v.symbol), day: str(v.day), pnlNet: opt(v.pnlNet), rMultiple: opt(v.rMultiple) } : null);

export function parseStats(v: unknown): JStats | null {
  if (!isObj(v) || !isObj(v.summary)) return null;
  const s = v.summary;
  const a = isObj(v.adherence) ? v.adherence : {};
  const tables = {} as Record<TableKey, Group[]>;
  for (const k of TABLES) tables[k] = arr(v[k], group);
  return {
    summary: {
      trades: num(s.trades),
      open: num(s.open),
      wins: num(s.wins),
      losses: num(s.losses),
      scratches: num(s.scratches),
      winRate: opt(s.winRate),
      avgWinRs: opt(s.avgWinRs),
      avgLossRs: opt(s.avgLossRs),
      avgWinR: opt(s.avgWinR),
      avgLossR: opt(s.avgLossR),
      expectancyR: opt(s.expectancyR),
      expectancyRs: opt(s.expectancyRs),
      profitFactor: opt(s.profitFactor),
      grossPnl: num(s.grossPnl),
      charges: num(s.charges),
      interest: num(s.interest),
      netPnl: num(s.netPnl),
      totalR: num(s.totalR),
      rTrades: num(s.rTrades),
      maxDrawdownRs: num(s.maxDrawdownRs),
      maxDrawdownR: num(s.maxDrawdownR),
      best: brief(s.best),
      worst: brief(s.worst),
      avgHoldingMs: opt(s.avgHoldingMs),
      avgMaeR: opt(s.avgMaeR),
      avgMfeR: opt(s.avgMfeR),
      partialPct: opt(s.partialPct),
      carriedPct: opt(s.carriedPct),
      carried: group(isObj(s.carried) ? s.carried : {}),
    },
    equity: arr(v.equity, (p) => ({ ts: num(p.ts), id: str(p.id), symbol: str(p.symbol), r: opt(p.r), net: opt(p.net), cumR: num(p.cumR), cumNet: num(p.cumNet) })),
    tables,
    adherence: {
      blocked: num(a.blocked),
      blockedBy: arr(a.blockedBy, (b) => ({ key: str(b.key), label: str(b.label) || str(b.key), count: num(b.count) })),
      ticketsRejected: num(a.ticketsRejected),
      ticketsExpired: num(a.ticketsExpired),
      ticketsRefused: num(a.ticketsRefused),
      entriesCancelled: num(a.entriesCancelled),
      ownerOverrides: num(a.ownerOverrides),
      manualStopMoves: num(a.manualStopMoves),
      manualExits: num(a.manualExits),
      manualTrades: num(a.manualTrades),
      killDays: num(a.killDays),
    },
    options: options(v.options),
  };
}

// ---------------------------------------------------------------- filters

export interface Filters {
  preset: Preset;
  /** `YYYY-MM-DD`, for `custom`. */
  from: string;
  to: string;
  source: Source;
  template: string;
  tag: string;
  product: string;
  symbol: string;
}

export const DEFAULT_FILTERS: Filters = { preset: 'month', from: '', to: '', source: 'both', template: '', tag: '', product: '', symbol: '' };

const IST_MS = 19_800_000;
const DAY_MS = 86_400_000;
const istDay = (ms: number): string => new Date(ms + IST_MS).toISOString().slice(0, 10);

/** The dates a preset covers, in IST; `{}` for all. */
export function rangeOf(f: Pick<Filters, 'preset' | 'from' | 'to'>, now: number): { from?: string; to?: string } {
  const today = istDay(now);
  switch (f.preset) {
    case 'today':
      return { from: today, to: today };
    case 'week': {
      // Monday of this IST week.
      const d = new Date(now + IST_MS);
      const back = (d.getUTCDay() + 6) % 7;
      return { from: istDay(now - back * DAY_MS), to: today };
    }
    case 'month':
      return { from: `${today.slice(0, 8)}01`, to: today };
    case 'all':
      return {};
    case 'custom': {
      const ok = (s: string) => /^\d{4}-\d{2}-\d{2}$/.test(s);
      const r: { from?: string; to?: string } = {};
      if (ok(f.from)) r.from = f.from;
      if (ok(f.to)) r.to = f.to;
      if (r.from && r.to && r.from > r.to) return { from: r.to, to: r.from };
      return r;
    }
  }
}

/** The query string of the filters (no leading `?`). */
export function queryOf(f: Filters, now: number, extra: Record<string, string | number> = {}): string {
  const q = new URLSearchParams();
  const r = rangeOf(f, now);
  if (r.from) q.set('from', r.from);
  if (r.to) q.set('to', r.to);
  if (f.source !== 'both') q.set('source', f.source);
  if (f.template) q.set('template', f.template);
  if (f.tag) q.set('tag', f.tag);
  if (f.product) q.set('product', f.product);
  if (f.symbol) q.set('symbol', f.symbol);
  for (const [k, v] of Object.entries(extra)) q.set(k, String(v));
  return q.toString();
}

/** What an empty list says, in plain words. */
export function emptyText(f: Filters): string {
  const where: Record<Preset, string> = { today: 'today', week: 'this week', month: 'this month', all: 'yet', custom: 'in this range' };
  const narrowed = f.template || f.tag || f.product || f.symbol || f.source !== 'both';
  return f.preset === 'all' ? `No closed trades yet${narrowed ? ' that match these filters' : ''}. Trades appear here by themselves as they fill.` : `No closed trades ${where[f.preset]}${narrowed ? ' that match these filters' : ''}.`;
}

// ---------------------------------------------------------------- words and numbers

const fmts = new Map<number, Intl.NumberFormat>();
const fmt = (digits: number): Intl.NumberFormat => {
  let f = fmts.get(digits);
  if (!f) fmts.set(digits, (f = new Intl.NumberFormat('en-IN', { minimumFractionDigits: digits, maximumFractionDigits: digits })));
  return f;
};

/** `+₹1,234`, `−₹560`; a dash for nothing. */
export function money(v: number | null | undefined, digits = 0): string {
  if (v == null || !Number.isFinite(v)) return '–';
  const r = Math.abs(v) < 0.5 / 10 ** digits ? 0 : v;
  return `${r < 0 ? '−' : r > 0 ? '+' : ''}₹${fmt(digits).format(Math.abs(r))}`;
}

/** `+1.25R`. */
export function rFmt(v: number | null | undefined, digits = 2): string {
  if (v == null || !Number.isFinite(v)) return '–';
  const r = Math.abs(v) < 0.5 / 10 ** digits ? 0 : v;
  return `${r > 0 ? '+' : r < 0 ? '−' : ''}${Math.abs(r).toFixed(digits)}R`;
}

/** `pos`, `neg` or `flat`: how a figure is coloured. */
export const tone = (v: number | null | undefined): 'pos' | 'neg' | 'flat' => (v == null || !Number.isFinite(v) || v === 0 ? 'flat' : v > 0 ? 'pos' : 'neg');

export const pctFmt = (v: number | null | undefined, digits = 0): string => (v == null || !Number.isFinite(v) ? '–' : `${v.toFixed(digits)}%`);

export const ratio = (v: number | null | undefined): string => (v == null || !Number.isFinite(v) ? '–' : v.toFixed(2));

/** `45m`, `2h 05m`, `3d 4h`. */
export function holdText(ms: number | null | undefined): string {
  if (ms == null || !Number.isFinite(ms) || ms < 0) return '–';
  const m = Math.round(ms / 60_000);
  if (m < 60) return `${m}m`;
  const h = Math.floor(m / 60);
  if (h < 24) return `${h}h ${String(m % 60).padStart(2, '0')}m`;
  return `${Math.floor(h / 24)}d ${h % 24}h`;
}

/** `14 Dec 10:06` in IST. */
export function whenText(ms: number | null | undefined, withDay = true): string {
  if (ms == null || !Number.isFinite(ms)) return '–';
  const d = new Date(ms + IST_MS);
  const hm = `${String(d.getUTCHours()).padStart(2, '0')}:${String(d.getUTCMinutes()).padStart(2, '0')}`;
  if (!withDay) return hm;
  const mon = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'][d.getUTCMonth()];
  return `${d.getUTCDate()} ${mon} ${hm}`;
}

const EXIT: Record<string, string> = {
  stop: 'Stop',
  breakeven: 'Breakeven stop',
  trail: 'Trail',
  stopGap: 'Gap through stop',
  gapOpen: 'Opened below stop',
  target: 'Target',
  squareOff: 'Square-off',
  timeExit: 'Time exit',
  manual: 'Manual exit',
  kill: 'Kill switch',
  paperReset: 'Paper reset',
  fill: 'Sold',
};

export const exitText = (t: Pick<JTrade, 'status' | 'exitReason'>): string => (t.status === 'open' ? 'Open' : t.exitReason ? (EXIT[t.exitReason] ?? t.exitReason) : '–');

export const BASIS: Record<string, string> = { dayLow: "Day's low", minPct: '1% floor', atr: '0.5× ATR', manual: 'your stop' };

export const CHECK_TEXT: Record<string, string> = { mtf: 'MTF-eligible', rMultiple: '≥ 1R', closeInRange: 'Strong close', noEvents: 'No results soon', marketOk: 'Market OK', margin: 'Margin OK' };

/** Tag suggestions for what is typed: known tags not already on the trade, the most used first. */
export function suggestTags(typed: string, known: readonly { tag: string; count: number }[], have: readonly string[], max = 8): string[] {
  const t = typed.trim().toLowerCase();
  const on = new Set(have.map((h) => h.toLowerCase()));
  return known
    .filter((k) => !on.has(k.tag.toLowerCase()) && (!t || k.tag.toLowerCase().includes(t)))
    .sort((a, b) => b.count - a.count || a.tag.localeCompare(b.tag))
    .slice(0, max)
    .map((k) => k.tag);
}

/** A tag added: trimmed, once (case aside), at most 32 characters and 20 tags. */
export function addTag(tags: readonly string[], typed: string): string[] {
  const t = typed.trim().slice(0, 32);
  if (!t || tags.some((x) => x.toLowerCase() === t.toLowerCase()) || tags.length >= 20) return [...tags];
  return [...tags, t];
}

// ---------------------------------------------------------------- the mini-chart

export interface Mark {
  ts: number;
  price: number;
  kind: 'entry' | 'partial' | 'exit';
}

/** The markers of a trade: its entry, each partial and each exit. */
export function marksOf(t: Pick<JTrade, 'entryTime' | 'entryPrice' | 'partials' | 'exits'>): Mark[] {
  const m: Mark[] = [];
  if (t.entryPrice != null) m.push({ ts: t.entryTime, price: t.entryPrice, kind: 'entry' });
  for (const p of t.partials) m.push({ ts: p.ts, price: p.price, kind: 'partial' });
  for (const e of t.exits) m.push({ ts: e.ts, price: e.price, kind: 'exit' });
  return m;
}

/** The stop as steps: each level from when it was set until the next (or `end`). */
export function stopSteps(moves: readonly StopStep[], end: number): { from: number; to: number; price: number }[] {
  const s = [...moves].sort((a, b) => a.ts - b.ts);
  return s.map((m, i) => ({ from: m.ts, to: i + 1 < s.length ? s[i + 1]!.ts : end, price: m.to }));
}

export interface Scale {
  lo: number;
  hi: number;
  /** The bar index a time falls in (fractional between bars; clamped to the ends). */
  x(ts: number): number;
  /** Pixels from the top of a price. */
  y(price: number): number;
  /** A bar's left edge in pixels. */
  px(i: number): number;
  barW: number;
}

/**
 * Fits bars, marks and stop levels into `w × h` pixels with `pad` around the
 * price range: x by bar index (no gaps for nights), y linear in price.
 */
export function chartScale(bars: readonly Bar[], prices: readonly number[], w: number, h: number, pad = 6): Scale {
  const all = [...bars.flatMap((b) => [b[2], b[3]]), ...prices].filter((p) => Number.isFinite(p) && p > 0);
  let lo = all.length ? Math.min(...all) : 0;
  let hi = all.length ? Math.max(...all) : 1;
  if (hi - lo < 1e-9) {
    lo -= 1;
    hi += 1;
  }
  const n = Math.max(1, bars.length);
  const barW = w / n;
  const x = (ts: number): number => {
    if (!bars.length) return 0;
    if (ts <= bars[0]![0]) return 0;
    for (let i = 0; i < bars.length; i++) {
      const start = bars[i]![0];
      const next = i + 1 < bars.length ? bars[i + 1]![0] : start + 300_000;
      if (ts < next) return i + Math.min(1, (ts - start) / Math.max(1, next - start));
    }
    return bars.length;
  };
  const y = (p: number): number => pad + (1 - (p - lo) / (hi - lo)) * (h - 2 * pad);
  return { lo, hi, x, y, px: (i) => i * barW, barW };
}

// ---------------------------------------------------------------- what the old journal did well

/** The run the latest closed trades make: how many in a row won, or lost (a scratch or an orphan ends it). */
export function streakOf(points: readonly Pick<EquityPoint, 'net'>[]): { n: number; kind: 'win' | 'loss' | null } {
  let n = 0;
  let kind: 'win' | 'loss' | null = null;
  for (let i = points.length - 1; i >= 0; i--) {
    const net = points[i]!.net;
    const k = net == null || net === 0 ? null : net > 0 ? 'win' : 'loss';
    if (k === null || (kind !== null && k !== kind)) break;
    kind = k;
    n++;
  }
  return { n, kind };
}

/** `3 wins`, `1 loss`, `–`. */
export const streakText = (s: { n: number; kind: 'win' | 'loss' | null }): string => (s.kind === null ? '–' : `${s.n} ${s.kind === 'win' ? (s.n === 1 ? 'win' : 'wins') : s.n === 1 ? 'loss' : 'losses'}`);

/** `+₹850`, `−₹12K`, `+₹1.2L`: a calendar day's figure, short, in lakhs past a lakh. */
export function compactRs(v: number): string {
  const sign = v > 0.5 ? '+' : v < -0.5 ? '−' : '';
  const a = Math.abs(v);
  const unitOf = (x: number): [number, string, number] => (x >= 100_000 ? [100_000, 'L', x >= 1_000_000 ? 0 : 1] : x >= 1_000 ? [1_000, 'K', x >= 10_000 ? 0 : 1] : [1, '', 0]);
  const [u0, , d0] = unitOf(a);
  // In the unit of the figure as rounded: 99,990 is ₹1.0L, not ₹100K.
  const [u, name, d] = unitOf(Number((a / u0).toFixed(d0)) * u0);
  return `${sign}₹${(a / u).toFixed(d)}${name}`;
}

/** A month's first and last IST day, `YYYY-MM-DD`; `m` is 0–11. */
export function monthRange(y: number, m: number): { from: string; to: string } {
  const last = new Date(Date.UTC(y, m + 1, 0)).getUTCDate();
  const mm = String(m + 1).padStart(2, '0');
  return { from: `${y}-${mm}-01`, to: `${y}-${mm}-${String(last).padStart(2, '0')}` };
}

/** A month's weeks, Monday to Sunday, each day `YYYY-MM-DD` or null outside the month. */
export function monthWeeks(y: number, m: number): (string | null)[][] {
  const { from } = monthRange(y, m);
  const count = new Date(Date.UTC(y, m + 1, 0)).getUTCDate();
  const lead = (new Date(Date.UTC(y, m, 1)).getUTCDay() + 6) % 7;
  const cells: (string | null)[] = [...Array<null>(lead).fill(null), ...Array.from({ length: count }, (_, i) => `${from.slice(0, 8)}${String(i + 1).padStart(2, '0')}`)];
  while (cells.length % 7) cells.push(null);
  return Array.from({ length: cells.length / 7 }, (_, i) => cells.slice(i * 7, i * 7 + 7));
}

export interface CalDay {
  net: number;
  r: number;
  trades: number;
}

/** The month as the calendar draws it: each day's closed trades, and each week's together, from the stats' daily rows. */
export function calendarOf(weeks: readonly (string | null)[][], daily: readonly Group[]): { days: (CalDay | null)[][]; weeks: CalDay[]; month: CalDay } {
  const byDay = new Map(daily.map((g) => [g.key, { net: g.netPnl, r: g.totalR, trades: g.trades }]));
  const sum = (xs: readonly (CalDay | null)[]): CalDay => xs.reduce<CalDay>((a, d) => (d ? { net: a.net + d.net, r: a.r + d.r, trades: a.trades + d.trades } : a), { net: 0, r: 0, trades: 0 });
  const days = weeks.map((row) => row.map((d) => (d ? (byDay.get(d) ?? null) : null)));
  const totals = days.map(sum);
  return { days, weeks: totals, month: sum(totals) };
}

/** A breakdown row's net as a bar from zero: where it starts and how wide, in % of the widest span among the rows. */
export function barOf(v: number, rows: readonly Pick<Group, 'netPnl'>[]): { left: number; width: number } {
  const neg = Math.max(0, ...rows.map((g) => -g.netPnl));
  const span = neg + Math.max(0, ...rows.map((g) => g.netPnl)) || 1;
  return { left: ((neg + Math.min(0, v)) / span) * 100, width: (Math.abs(v) / span) * 100 };
}

const MIN = 60_000;
/** Bar lengths a chart is opened at for a trade, shortest first. */
const FRAMES: readonly [string, number][] = [
  ['5m', 5 * MIN],
  ['15m', 15 * MIN],
  ['1h', 60 * MIN],
  ['1d', 1440 * MIN],
];

/** The shortest bar that shows the trade whole, ~300 bars across at most, and still reaches back to it in the bars a chart first loads. */
export function frameFor(from: number, to: number, now: number): string {
  for (const [tf, ms] of FRAMES) if ((to - from) / ms <= 300 && (now - from) / ms <= 1400) return tf;
  return '1d';
}

/** A trade drawn on its chart (app/ui `ShownTrades`): a long or short position from entry to exit, its partials and exits as legs. */
export interface TradePicture {
  market: string;
  timeframe: string;
  from: number;
  to: number;
  parts: { kind: string; points: { time: number; price: number }[]; label: string | null; style: Record<string, string | number | boolean> }[];
  title: string;
  summary: string;
  tone: 'bull' | 'bear' | '';
}

/**
 * The trade as a position drawing, as the chart-drawn journal showed its own:
 * the box from the fill to the exit (or now), its stop the initial stop (1%
 * away, said in the label, where it is unknown), its target the best price
 * taken or 1R, whichever is farther; each partial and exit a leg at its price
 * and share. Null for a trade with no entry price.
 */
export function pictureOf(t: Pick<JTrade, 'market' | 'symbol' | 'side' | 'entryTime' | 'entryPrice' | 'initialStop' | 'qty' | 'partials' | 'exits' | 'exitTime' | 'status' | 'rMultiple' | 'pnlNet' | 'template' | 'productPath' | 'exitReason'>, now: number): TradePicture | null {
  const entry = t.entryPrice;
  if (entry == null || !(entry > 0) || !t.market) return null;
  const dir = t.side === 'long' ? 1 : -1;
  const stop = t.initialStop != null && (entry - t.initialStop) * dir > 0 ? t.initialStop : Number((entry * (1 - 0.01 * dir)).toFixed(2));
  const outs = [...t.partials, ...t.exits];
  const risk = Math.abs(entry - stop);
  const target = outs.reduce((far, l) => ((l.price - far) * dir > 0 ? l.price : far), Number((entry + dir * risk).toFixed(4)));
  const bought = t.qty > 0 ? t.qty : outs.reduce((a, l) => a + l.qty, 0);
  const between = (p: number, a: number, b: number) => p > Math.min(a, b) && p < Math.max(a, b);
  const legs = bought > 0
    ? outs
      .filter((l) => l.price !== entry && (between(l.price, entry, target) || between(l.price, entry, stop)))
      .slice(0, 12)
      .map((l) => `${between(l.price, entry, target) ? 't' : 'c'},${l.price},${Math.min(1000, Math.max(0.01, Number(((l.qty / bought) * 100).toFixed(2))))}`)
      .join('|')
    : '';
  const from = t.entryTime;
  const end = t.status === 'open' ? now : (t.exitTime ?? now);
  const to = end > from ? end : from + 60 * MIN;
  const outcome = t.status === 'open' ? 'Open' : `${rFmt(t.rMultiple)} ${money(t.pnlNet)}`;
  const label = `${t.side === 'long' ? 'Long' : 'Short'} · ${outcome}${t.initialStop == null ? ' · stop unknown' : ''}`;
  return {
    market: t.market,
    timeframe: frameFor(from, to, now),
    from,
    to,
    parts: [{ kind: t.side, points: [{ time: from, price: entry }, { time: from, price: stop }, { time: to, price: target }], label, style: { sizeBy: 'margin', margin: bought * entry, leverage: 1, ...(legs ? { legs } : {}) } }],
    title: t.symbol,
    summary: [t.template, t.productPath, t.status === 'open' ? 'open' : exitText(t), outcome].filter(Boolean).join(' · '),
    tone: t.pnlNet == null || t.pnlNet === 0 ? '' : t.pnlNet > 0 ? 'bull' : 'bear',
  };
}

/** The step ↑/↓ (or k/j) take through the trades listed: the id before or after, or null at an end. */
export function stepId(ids: readonly string[], at: string, step: number): string | null {
  const i = ids.indexOf(at);
  if (i === -1) return null;
  return ids[i + step] ?? null;
}

// ---------------------------------------------------------------- requests

async function jcall<T>(path: string, init: { method?: string; body?: unknown }, parse: (raw: unknown) => T | null, fetcher: typeof fetch = fetch): Promise<Result<T>> {
  const notFound = 'This server has no trade journal yet: update Stonky on the server.';
  let res: Response;
  try {
    const headers: Record<string, string> = { ...authHeaders() };
    if (init.body !== undefined) headers['content-type'] = 'application/json';
    res = await fetcher(`/api/journal${path}`, { method: init.method ?? 'GET', headers, body: init.body === undefined ? undefined : JSON.stringify(init.body) });
  } catch {
    return { ok: false, trouble: troubleOf(0) };
  }
  if (!res.ok) {
    const t = troubleOf(res.status, reasonOf(await res.text().catch(() => '')), notFound);
    if (res.status === 401) t.text = 'You are not signed in. Sign in from Settings → Account to read your trade journal.';
    if (res.status === 403) t.text = 'Only the owner of this Stonky server can read its trade journal.';
    return { ok: false, trouble: t };
  }
  try {
    const v = parse(await res.json());
    return v === null ? { ok: false, trouble: troubleOf(502) } : { ok: true, value: v };
  } catch {
    return { ok: false, trouble: troubleOf(502) };
  }
}

export const journalApi = {
  trades: (q: string, f?: typeof fetch) => jcall(`/trades?${q}`, {}, parsePage, f),
  trade: (id: string, f?: typeof fetch) => jcall(`/trades/${encodeURIComponent(id)}`, {}, parseDetail, f),
  edit: (id: string, body: { tags?: string[]; notes?: string; rating?: number | null }, f?: typeof fetch) => jcall(`/trades/${encodeURIComponent(id)}`, { method: 'PATCH', body }, parseTrade, f),
  stats: (q: string, f?: typeof fetch) => jcall(`/stats?${q}`, {}, parseStats, f),
};

/** Downloads the CSV of the filters (the owner's headers go with it, so not a plain link). */
export async function downloadCsv(q: string): Promise<string | null> {
  try {
    const res = await fetch(`/api/journal/export.csv?${q}`, { headers: authHeaders() });
    if (!res.ok) return troubleOf(res.status, reasonOf(await res.text().catch(() => ''))).text;
    const blob = await res.blob();
    const name = /filename="([^"]+)"/.exec(res.headers.get('content-disposition') ?? '')?.[1] ?? 'stonky-journal.csv';
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = name;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1_000);
    return null;
  } catch {
    return troubleOf(0).text;
  }
}
