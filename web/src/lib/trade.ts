/**
 * Paper trading (Phase C): the owner's trade plan, order tickets, paper
 * positions, risk and the 15:00 review, as `/api/trade/*` answers them
 * (docs/phase-c/design.md). PAPER only: every order goes to the server's
 * PaperBroker; nothing here can reach a real broker.
 *
 * Read by panels/TradePlanPanel, components/OrderTicket (the global ticket
 * pop-up and the manual ticket) and Settings → Trading rules. Everything that
 * is not a fetch or a signal is a pure function, tested without a page.
 * Imported only by lazy chunks: none of it is in the page's first load.
 */
import { createSignal } from 'solid-js';
import { sessionAt } from './market-clock';
import { tickerSymbol } from './mtf';
import { authHeaders } from './owner';
import { riskShares } from './regime-qty';
import { everyVisible } from './visible-poll';
import type { ExitPlanSpec, ExitPlanState, PresetInfo } from './exit-plan';
import type { EntrySpec } from './ladder';

// ---------------------------------------------------------------- the contract

export type Mode = 'off' | 'confirm' | 'auto';
export type ItemMode = 'inherit' | Mode;
export type ItemProduct = 'auto' | 'mis' | 'swing';
export type Status = 'waiting' | 'armed' | 'ticket' | 'in-trade' | 'done' | 'skipped' | 'blocked';

export interface TradeSettings {
  capital: number;
  paper: boolean;
  mode: Mode;
  riskPct: number;
  maxNotionalPct: number;
  openRiskPct: number;
  dailyLossPct: number;
  entryStart: string;
  entryEnd: string;
  rvolMin: number;
  maxAbovePdhPct: number;
  reentries: number;
  entryLimitPct: number;
  minStopPct: number;
  atrStopMult: number;
  slLimitGapPct: number;
  partialAtPct: number;
  partialFrac: number;
  trailEma: number;
  trailAtrMult: number;
  reviewAt: string;
  squareOff: string;
  carryMinR: number;
  carryTopRangePct: number;
  eventDays: number;
  marketSma: number;
  marketMaxDropPct: number;
  mtfMaxCapitalX: number;
  gapPct: number;
  ticketTtlSec: number;
}

/** The rulebook's own figures (docs/trading-rulebook.md). */
export const DEFAULT_SETTINGS: TradeSettings = {
  capital: 1_000_000,
  paper: true,
  mode: 'confirm',
  riskPct: 0.5,
  maxNotionalPct: 50,
  openRiskPct: 2,
  dailyLossPct: 2,
  entryStart: '09:15',
  entryEnd: '14:00',
  rvolMin: 2,
  maxAbovePdhPct: 3,
  reentries: 1,
  entryLimitPct: 0.1,
  minStopPct: 1,
  atrStopMult: 0.5,
  slLimitGapPct: 0.5,
  partialAtPct: 4,
  partialFrac: 0.5,
  trailEma: 24,
  trailAtrMult: 1,
  reviewAt: '15:00',
  squareOff: '15:15',
  carryMinR: 1,
  carryTopRangePct: 30,
  eventDays: 3,
  marketSma: 50,
  marketMaxDropPct: 1,
  mtfMaxCapitalX: 2.5,
  gapPct: 5,
  ticketTtlSec: 120,
};

export interface PlanState {
  pdh: number | null;
  ltp: number | null;
  distPct: number | null;
  rvol: number | null;
  dayLow: number | null;
  atrDaily: number | null;
  status: Status;
  reason: string | null;
  entries: number;
}

/** A stock of a day's list, as it is saved. */
export interface PlanEntry {
  market: string;
  mode: ItemMode;
  product: ItemProduct;
  /** On the bench: no new entry of the rules' own, its mode and product kept for its return. */
  benched: boolean;
}

export interface PlanItem extends PlanEntry {
  symbol: string;
  mtf: { eligible: boolean; leverage: number | null };
  state: PlanState;
}

/** The sessions a list can be made for, today's (when there is one) and the next, and today's close; by the server's calendar. */
export interface Sessions {
  days: string[];
  close: number | null;
}

export interface Plan {
  date: string;
  items: PlanItem[];
  sessions?: Sessions;
}

/** What the market regime did to an entry's size (the server's audit trail): which, how likely, by how much, and the rules' shares before it. */
export interface RegimeTag {
  state: 'up' | 'choppy' | 'down';
  probability: number;
  multiplier: number;
  /** Null where the web sized it (a manual order). */
  fullQty: number | null;
}

const REGIME_NAMES = { up: 'Uptrend', choppy: 'Choppy', down: 'Downtrend' } as const;

/** A regime tag as the server sends it, or null. */
export function parseRegimeTag(v: unknown): RegimeTag | null {
  if (!isObj(v)) return null;
  const state = v.state === 'up' || v.state === 'choppy' || v.state === 'down' ? v.state : null;
  const m = typeof v.multiplier === 'number' && Number.isFinite(v.multiplier) ? v.multiplier : null;
  if (!state || m === null) return null;
  return { state, probability: typeof v.probability === 'number' && Number.isFinite(v.probability) ? v.probability : 0, multiplier: m, fullQty: typeof v.fullQty === 'number' && Number.isFinite(v.fullQty) ? v.fullQty : null };
}

/** "Regime: Choppy ×0.6", in plain words. */
export const regimeWords = (g: RegimeTag): string => `Regime: ${REGIME_NAMES[g.state]} ×${Number(g.multiplier.toFixed(2))}`;

/** The longer line for a tip: "Regime: Choppy ×0.6 — sized down by the market regime (1,090 of 1,818 shares; 71% likely)". */
export function regimeTip(g: RegimeTag, qty?: number): string {
  const of = g.fullQty !== null && qty !== undefined && g.fullQty !== qty ? `${qty.toLocaleString('en-IN')} of ${g.fullQty.toLocaleString('en-IN')} shares, ` : '';
  return `${regimeWords(g)}. The rules set this trade’s size for the market regime (${of}${Math.round(g.probability * 100)}% likely).`;
}

export interface Ticket {
  id: string;
  market: string;
  symbol: string;
  side: 'buy' | 'sell';
  qty: number;
  entryLimit: number;
  stop: number;
  slLimit: number;
  riskRs: number;
  riskPct: number;
  notional: number;
  rvol: number | null;
  reason: string;
  /** `mtf`: a swing stock on the MTF list, bought as MTF from the start. Absent from an older server: intraday. */
  product?: 'intraday' | 'mtf';
  created: number;
  expires: number;
  /** Sized down by the market regime: the server's sizing, already in `qty`. */
  regime?: RegimeTag | null;
}

export interface Position {
  id: string;
  market: string;
  symbol: string;
  product: 'intraday' | 'mtf';
  qty: number;
  entry: number;
  initialStop: number;
  stop: number;
  slLimit: number;
  ltp: number | null;
  pnl: number;
  r: number;
  rMultiple: number | null;
  partialDone: boolean;
  trailing: boolean;
  carried: boolean;
  mae: number | null;
  mfe: number | null;
  opened: number;
  status: 'open' | 'closed';
  exitReason: string | null;
  /** The owner's take-profit (the chart ticket's target); null when none, or from an older server. */
  target: number | null;
  /** The exit plan the order asked for (docs/design/exit-plans.md); absent when none. */
  exitPlan?: ExitPlanState;
  /** A manual order's (the chart ticket's): exits only as the owner asked, never by the rulebook. */
  manual?: boolean;
  /** An older scale-in ladder's: one stop order per filled rung, all at `stop` (docs/design/entries.md); absent for any other position. */
  stops?: RungStop[];
  /** A rung of a ladder of independent rungs: its own trade, with its own stop and target. */
  ladderId?: string;
  rung?: number;
  /** Sized by the market regime ("Scale risk by market regime" on). */
  regime?: RegimeTag | null;
}

/** A filled rung's own stop order, at its ladder position's one stop price. */
export interface RungStop {
  rung: number;
  /** Shares on its stop order: working, or sold when it filled; 0 with none. */
  qty: number;
  /** The rung's shares bought, and of them still held. */
  filledQty: number;
  heldQty: number;
  orderId: string | null;
  /** Its stop order's state; null when it has none (its shares sold by a target, say). */
  status: 'open' | 'filled' | 'cancelled' | 'rejected' | null;
}

/** A paper order working now (`GET /api/trade/orders`): the chart draws it. */
export interface WorkingOrder {
  id: string;
  market: string;
  symbol: string;
  side: 'buy' | 'sell';
  qty: number;
  filledQty: number;
  kind: OrderKind;
  price: number | null;
  trigger: number | null;
  product: string;
  /** Its managed position's, where it is one's: `entry`, `stop`, `partial` or `exit`; null for a plain order. */
  positionId: string | null;
  role: 'entry' | 'stop' | 'partial' | 'exit' | null;
  /** A managed entry's stop and target. */
  stop: number | null;
  target: number | null;
  /** A ladder's rung (1 the top) and its ladder; a breakout's order. */
  rung?: number;
  ladderId?: string;
  breakoutId?: string;
}

export interface Risk {
  capital: number;
  openRisk: number;
  openRiskPct: number;
  dailyRealised: number;
  dailyWorst: number;
  dailyLossPct: number;
  locked: boolean;
  lockReason: string | null;
  mtfValue: number;
  mtfCapitalX: number;
  gapLoss: { pct: number; rs: number };
  /** The paper account's own money: its starting cash, cash now and equity (cash + open P&L); null from an older server. */
  paper: PaperMoney | null;
}

export interface PaperMoney {
  capital: number;
  cash: number;
  equity: number;
  available: number;
  /** No paper position open, no order working. */
  flat: boolean;
}

/** `PUT /api/trade/settings`'s answer: the settings, and the paper account's starting cash beside them. */
export interface SavedSettings {
  settings: TradeSettings;
  /** Null from an older server. */
  paperCapital: number | null;
  paperFlat: boolean;
}

export const CHECKS = ['mtf', 'rMultiple', 'closeInRange', 'noEvents', 'marketOk', 'margin'] as const;
export type Check = (typeof CHECKS)[number];

export interface ReviewRow {
  positionId: string;
  market: string;
  carry: boolean;
  checks: Record<Check, boolean | null>;
  reasons: string[];
  decidedBy: 'rules' | 'owner';
}

export type OrderKind = 'limit' | 'market' | 'sl' | 'slm';
export type OrderProduct = 'intraday' | 'mtf' | 'cnc';

export interface ManualOrder {
  market: string;
  side: 'buy' | 'sell';
  qty: number;
  kind: OrderKind;
  price?: number;
  trigger?: number;
  product: OrderProduct;
  stop?: number;
  /** With `stop` on an intraday or MTF buy: the managed position is sold whole once the price reaches it. */
  target?: number;
  validity?: 'day' | 'ioc';
  disclosedQty?: number;
  amo?: boolean;
  /** The ticket's idempotency key: the same tag twice the same day is one order. */
  tag?: string;
  /**
   * How the position comes off (docs/design/exit-plans.md), with `stop`. Not with
   * `target` (refused), except `{ preset: 'allAtTarget' }`, which is `target` itself
   * (with a trail or time exit beside it, a plan of one 100% target there).
   */
  exitPlan?: ExitPlanSpec;
  /** A breakout or a scale-in ladder (docs/design/entries.md): the server sets the kind and prices from it. */
  entry?: EntrySpec;
  /** The shares are Size by risk's scaled by the market regime: the server keeps the regime with the position. */
  regimeSized?: boolean;
}

/** A breakout armed or working (`GET /api/trade/entries`). */
export interface BreakoutEntry {
  id: string;
  market: string;
  level: number;
  limit: number | null;
  on: 'touch' | 'close5m';
  validity: 'day' | 'gtc';
  qty: number;
  stop: number | null;
  status: EntryStatus;
  orderId: string | null;
  reason: string | null;
}
export type EntryStatus = 'armed' | 'working' | 'filled' | 'cancelled' | 'ended';
/** A ladder of today's: its rungs and their state. */
export interface LadderEntry {
  id: string;
  market: string;
  /** An older ladder's one stop; an independent one's lowest rung stop. */
  stop: number;
  working: boolean;
  filledQty: number;
  plannedQty: number;
  rungs: LadderRungState[];
  /** Each rung its own trade (docs/design/entries.md); false for a ladder from an older book. */
  independent?: boolean;
  /** An independent ladder's rungs still holding shares, their shares, and how many have a stop working. */
  openRungs?: number;
  heldQty?: number;
  stopsWorking?: number;
}
export interface LadderRungState {
  n: number;
  price: number;
  qty: number;
  status: EntryStatus;
  orderId: string | null;
  fillPrice: number | null;
  /** An independent rung's own stop and target, and its position once filled. */
  stop?: number | null;
  target?: number | null;
  positionId?: string | null;
}

// ---------------------------------------------------------------- reading answers

type Obj = Record<string, unknown>;
const isObj = (v: unknown): v is Obj => typeof v === 'object' && v !== null && !Array.isArray(v);
const num = (v: unknown, fallback = 0): number => {
  const n = typeof v === 'string' && v !== '' ? Number(v) : v;
  return typeof n === 'number' && Number.isFinite(n) ? n : fallback;
};
const numOrNull = (v: unknown): number | null => {
  const n = typeof v === 'string' && v !== '' ? Number(v) : v;
  return typeof n === 'number' && Number.isFinite(n) ? n : null;
};
const text = (v: unknown): string => (typeof v === 'string' ? v : typeof v === 'number' ? String(v) : '');
const textOrNull = (v: unknown): string | null => (typeof v === 'string' && v ? v : null);
const oneOf = <T extends string>(v: unknown, of: readonly T[], fallback: T): T => (of.includes(v as T) ? (v as T) : fallback);
const list = <T>(v: unknown, read: (o: Obj) => T): T[] => (Array.isArray(v) ? v.filter(isObj).map(read) : []);
const boolOrNull = (v: unknown): boolean | null => (typeof v === 'boolean' ? v : isObj(v) && typeof v.ok === 'boolean' ? v.ok : null);

/** A time the server sent, as epoch ms: ms, seconds, or an ISO string (a zone-less one read as Mumbai's). */
export function epochMs(v: unknown): number {
  if (typeof v === 'number' && Number.isFinite(v)) return v < 1e11 ? v * 1000 : v;
  if (typeof v !== 'string' || !v) return 0;
  const iso = v.trim().replace(' ', 'T');
  const ms = Date.parse(/([zZ]|[+-]\d{2}:?\d{2})$/.test(iso) ? iso : `${iso}+05:30`);
  return Number.isFinite(ms) ? ms : 0;
}

const MODES = ['off', 'confirm', 'auto'] as const;
const ITEM_MODES = ['inherit', 'off', 'confirm', 'auto'] as const;
const ITEM_PRODUCTS = ['auto', 'mis', 'swing'] as const;
const STATUSES = ['waiting', 'armed', 'ticket', 'in-trade', 'done', 'skipped', 'blocked'] as const;

export function parseSettings(raw: unknown): TradeSettings | null {
  if (!isObj(raw)) return null;
  const out = { ...DEFAULT_SETTINGS } as Record<string, unknown>;
  for (const [k, d] of Object.entries(DEFAULT_SETTINGS)) {
    const v = raw[k];
    if (typeof d === 'number') out[k] = num(v, d);
    else if (typeof d === 'boolean') out[k] = typeof v === 'boolean' ? v : d;
    else if (k === 'mode') out[k] = oneOf(v, MODES, d as Mode);
    else out[k] = typeof v === 'string' && /^\d{1,2}:\d{2}$/.test(v) ? v : d;
  }
  // Phase C is paper only, whatever the server says.
  out.paper = true;
  return out as unknown as TradeSettings;
}

export const symbolFromMarket = (market: string): string => {
  const m = /^index:(.+)_(NS|BO)$/.exec(market);
  return m ? m[1]!.replace(/_/g, '-') : market.replace(/^[^:]*:/, '');
};

export function parsePlan(raw: unknown): Plan | null {
  if (!isObj(raw)) return null;
  return {
    date: text(raw.date),
    ...(isObj(raw.sessions) && Array.isArray(raw.sessions.days) ? { sessions: { days: raw.sessions.days.filter((d) => typeof d === 'string' && /^\d{4}-\d\d-\d\d$/.test(d)), close: typeof raw.sessions.close === 'number' ? raw.sessions.close : null } } : {}),
    items: list(raw.items, (o) => {
      const s = isObj(o.state) ? o.state : {};
      const m = isObj(o.mtf) ? o.mtf : {};
      const market = text(o.market);
      return {
        market,
        symbol: text(o.symbol) || symbolFromMarket(market),
        mode: oneOf(o.mode, ITEM_MODES, 'inherit'),
        product: oneOf(o.product, ITEM_PRODUCTS, 'auto'),
        benched: o.benched === true,
        mtf: { eligible: m.eligible === true, leverage: numOrNull(m.leverage) },
        state: {
          pdh: numOrNull(s.pdh),
          ltp: numOrNull(s.ltp),
          distPct: numOrNull(s.distPct),
          rvol: numOrNull(s.rvol),
          dayLow: numOrNull(s.dayLow),
          atrDaily: numOrNull(s.atrDaily),
          status: oneOf(s.status, STATUSES, 'waiting'),
          reason: textOrNull(s.reason),
          entries: num(s.entries),
        },
      };
    }).filter((i) => i.market),
  };
}

export function parseTickets(raw: unknown): Ticket[] {
  return list(raw, (o) => {
    const market = text(o.market);
    return {
      id: text(o.id),
      market,
      symbol: text(o.symbol) || symbolFromMarket(market),
      side: o.side === 'sell' ? ('sell' as const) : ('buy' as const),
      qty: Math.max(0, Math.floor(num(o.qty))),
      entryLimit: num(o.entryLimit),
      stop: num(o.stop),
      slLimit: num(o.slLimit),
      riskRs: num(o.riskRs),
      riskPct: num(o.riskPct),
      notional: num(o.notional),
      rvol: numOrNull(o.rvol),
      reason: text(o.reason),
      created: epochMs(o.created),
      expires: epochMs(o.expires),
      regime: parseRegimeTag(o.regime),
    };
  }).filter((t) => t.id);
}

const PRESET_IDS = ['allAtTarget', 'rulebook', 'thirds', 'custom'] as const;

/** `GET /api/trade/exit-presets`: the named plans; an unknown id is left out. */
export function parsePresets(raw: unknown): PresetInfo[] {
  return list(raw, (o) => ({ id: oneOf(o.id, PRESET_IDS, 'custom'), known: PRESET_IDS.includes(o.id as never), name: text(o.name), about: text(o.about), default: o.default === true, spec: (isObj(o.spec) ? o.spec : {}) as ExitPlanSpec }))
    .filter((p) => p.known)
    .map(({ known: _, ...p }) => p);
}

export function parsePositions(raw: unknown): Position[] {
  return list(raw, (o) => {
    const market = text(o.market);
    return {
      id: text(o.id),
      market,
      symbol: text(o.symbol) || symbolFromMarket(market),
      product: o.product === 'mtf' ? ('mtf' as const) : ('intraday' as const),
      qty: num(o.qty),
      entry: num(o.entry),
      initialStop: num(o.initialStop),
      stop: num(o.stop),
      slLimit: num(o.slLimit),
      ltp: numOrNull(o.ltp),
      pnl: num(o.pnl),
      r: num(o.r),
      rMultiple: numOrNull(o.rMultiple),
      partialDone: o.partialDone === true || (typeof o.partialDone === 'number' && o.partialDone > 0),
      trailing: o.trailing === true,
      carried: o.carried === true,
      mae: numOrNull(o.mae),
      mfe: numOrNull(o.mfe),
      opened: epochMs(o.opened),
      status: o.status === 'closed' ? ('closed' as const) : ('open' as const),
      exitReason: textOrNull(o.exitReason),
      target: numOrNull(o.target),
      ...(isObj(o.exitPlan) ? { exitPlan: o.exitPlan as unknown as ExitPlanState } : {}),
      ...(o.manual === true ? { manual: true } : {}),
      ...(Array.isArray(o.stops) ? { stops: parseRungStops(o.stops) } : {}),
      ...(typeof o.ladderId === 'string' && typeof o.rung === 'number' ? { ladderId: o.ladderId, rung: o.rung } : {}),
      ...(isObj(o.regime) ? { regime: parseRegimeTag(o.regime) } : {}),
    };
  }).filter((p) => p.id);
}

const STOP_STATES = ['open', 'filled', 'cancelled', 'rejected'] as const;

/** A ladder position's `stops`: one per filled rung, in fill order. */
export function parseRungStops(raw: unknown): RungStop[] {
  return list(raw, (o) => ({
    rung: num(o.rung),
    qty: num(o.qty),
    filledQty: num(o.filledQty),
    heldQty: num(o.heldQty),
    orderId: textOrNull(o.orderId),
    status: STOP_STATES.includes(o.status as never) ? (o.status as RungStop['status']) : null,
  })).filter((s) => s.rung > 0);
}

/** `GET /api/trade/instrument`: what the chart's ticket asks first. */
export interface InstrumentFacts {
  market: string;
  tick: number;
  last: number | null;
  mtf: { eligible: boolean; leverage: number | null };
  misLeverage: number;
  open: boolean;
  /** Shares a sell may close, by product: held less what is on sell orders. */
  sellable: { intraday: number; cnc: number; mtf: number };
  /** A managed position is open in it (a sell exits it from Positions). */
  managed: boolean;
}

export function parseInstrument(raw: unknown): InstrumentFacts | null {
  if (!isObj(raw)) return null;
  const m = isObj(raw.mtf) ? raw.mtf : {};
  const s = isObj(raw.sellable) ? raw.sellable : {};
  const tick = num(raw.tick, 0.05);
  return {
    market: text(raw.market),
    tick: tick > 0 ? tick : 0.05,
    last: numOrNull(raw.last),
    mtf: { eligible: m.eligible === true, leverage: numOrNull(m.leverage) },
    misLeverage: num(raw.misLeverage, 5),
    open: raw.open === true,
    sellable: { intraday: num(s.intraday), cnc: num(s.cnc), mtf: num(s.mtf) },
    managed: raw.managed === true,
  };
}

export function parseOrders(raw: unknown): WorkingOrder[] {
  return list(raw, (o) => {
    const market = text(o.market);
    const role = oneOf(o.role, ['entry', 'stop', 'partial', 'exit'] as const, 'entry');
    return {
      id: text(o.id),
      market,
      symbol: text(o.symbol) || symbolFromMarket(market),
      side: o.side === 'sell' ? ('sell' as const) : ('buy' as const),
      qty: num(o.qty),
      filledQty: num(o.filledQty),
      kind: oneOf(o.kind, ['limit', 'market', 'sl', 'slm'] as const, 'limit'),
      price: numOrNull(o.price),
      trigger: numOrNull(o.trigger),
      product: text(o.product),
      positionId: textOrNull(o.positionId),
      role: o.role == null ? null : role,
      stop: numOrNull(o.stop),
      target: numOrNull(o.target),
      ...(typeof o.rung === 'number' ? { rung: o.rung, ladderId: text(o.ladderId) } : {}),
      ...(typeof o.breakoutId === 'string' ? { breakoutId: o.breakoutId } : {}),
    };
  }).filter((o) => o.id);
}

const ENTRY_STATUSES = ['armed', 'working', 'filled', 'cancelled', 'ended'] as const;
/** `GET /api/trade/entries`: breakouts and ladders, for the chart's lines. */
export function parseEntries(raw: unknown): { breakouts: BreakoutEntry[]; ladders: LadderEntry[] } | null {
  if (!isObj(raw)) return null;
  const breakouts = list(raw.breakouts, (b) => ({
    id: text(b.id),
    market: text(b.market),
    level: num(b.level),
    limit: numOrNull(b.limit),
    on: b.on === 'close5m' ? ('close5m' as const) : ('touch' as const),
    validity: b.validity === 'gtc' ? ('gtc' as const) : ('day' as const),
    qty: num(b.qty),
    stop: numOrNull(b.stop),
    status: oneOf(b.status, ENTRY_STATUSES, 'ended'),
    orderId: textOrNull(b.orderId),
    reason: textOrNull(b.reason),
  }));
  const ladders = list(raw.ladders, (l) => ({
    id: text(l.id),
    market: text(l.market),
    stop: num(l.stop),
    working: l.working === true,
    filledQty: num(l.filledQty),
    plannedQty: num(l.plannedQty),
    rungs: list(l.rungs, (r): LadderRungState => ({
      n: num(r.n),
      price: num(r.price),
      qty: num(r.qty),
      status: oneOf(r.status, ENTRY_STATUSES, 'cancelled'),
      orderId: textOrNull(r.orderId),
      fillPrice: numOrNull(r.fillPrice),
      ...('stop' in r ? { stop: numOrNull(r.stop), target: numOrNull(r.target), positionId: textOrNull(r.positionId) } : {}),
    })),
    ...(l.independent === true ? { independent: true, openRungs: num(l.openRungs), heldQty: num(l.heldQty), stopsWorking: num(l.stopsWorking) } : {}),
  }));
  return { breakouts, ladders };
}

export function parseRisk(raw: unknown): Risk | null {
  if (!isObj(raw)) return null;
  const g = isObj(raw.gapLoss) ? raw.gapLoss : {};
  return {
    capital: num(raw.capital),
    openRisk: num(raw.openRisk),
    openRiskPct: num(raw.openRiskPct),
    dailyRealised: num(raw.dailyRealised),
    dailyWorst: num(raw.dailyWorst),
    dailyLossPct: num(raw.dailyLossPct),
    locked: raw.locked === true,
    lockReason: textOrNull(raw.lockReason),
    mtfValue: num(raw.mtfValue),
    mtfCapitalX: num(raw.mtfCapitalX),
    gapLoss: { pct: num(g.pct, 5), rs: num(g.rs) },
    paper: isObj(raw.paper) ? { capital: num(raw.paper.capital), cash: num(raw.paper.cash), equity: num(raw.paper.equity), available: num(raw.paper.available), flat: raw.paper.flat === true } : null,
  };
}

export function parseSaved(raw: unknown): SavedSettings | null {
  const settings = parseSettings(raw);
  if (!settings || !isObj(raw)) return null;
  return { settings, paperCapital: numOrNull(raw.paperCapital), paperFlat: raw.paperFlat === true };
}

/** `{ok, capital}` of a paper reset. */
export const parseReset = (raw: unknown): { capital: number } | null => (isObj(raw) && raw.ok === true ? { capital: num(raw.capital) } : null);

export function parseReview(raw: unknown): ReviewRow[] {
  return list(raw, (o) => {
    const c = isObj(o.checks) ? o.checks : {};
    return {
      positionId: text(o.positionId),
      market: text(o.market),
      carry: o.carry === true,
      checks: Object.fromEntries(CHECKS.map((k) => [k, boolOrNull(c[k])])) as Record<Check, boolean | null>,
      reasons: Array.isArray(o.reasons) ? o.reasons.filter((r): r is string => typeof r === 'string') : [],
      decidedBy: o.decidedBy === 'owner' ? ('owner' as const) : ('rules' as const),
    };
  }).filter((r) => r.positionId);
}

// ---------------------------------------------------------------- what went wrong, in plain words

export type Problem = 'signed-out' | 'not-owner' | 'not-found' | 'blocked' | 'refused' | 'server' | 'offline';

export interface Trouble {
  kind: Problem;
  status: number;
  text: string;
}

/** The server's own words in an error body: `{error}`, `{reason}` or `{message}`, or plain text. */
export function reasonOf(body: string): string | null {
  const t = body.trim();
  if (!t) return null;
  try {
    const j = JSON.parse(t) as unknown;
    if (isObj(j)) {
      const r = j.reason ?? j.error ?? j.message;
      if (typeof r === 'string' && r) return r;
      if (Array.isArray(j.reasons) && j.reasons.length) return j.reasons.filter((x) => typeof x === 'string').join('; ');
    }
    if (typeof j === 'string') return j;
    return null;
  } catch {
    return t.length <= 300 && !t.startsWith('<') ? t : null;
  }
}

/** Words for an HTTP status; `notFound` says what a 404 means for this request. */
export function troubleOf(status: number, reason: string | null = null, notFound = 'This server has no paper trading yet: update Stonky on the server.'): Trouble {
  if (status === 0) return { kind: 'offline', status, text: 'Cannot reach the server. Check the connection; it will try again by itself.' };
  if (status === 401) return { kind: 'signed-out', status, text: 'You are not signed in. Sign in from Settings → Account to use the Trade Plan.' };
  if (status === 403) return { kind: 'not-owner', status, text: 'Only the owner of this Stonky server can use paper trading.' };
  if (status === 404) return { kind: 'not-found', status, text: notFound };
  if (status === 409) return { kind: 'blocked', status, text: `Blocked by the rules: ${reason ?? 'a risk limit stops this order.'}` };
  if (status === 400 || status === 422) return { kind: 'refused', status, text: `The server refused this: ${reason ?? 'check the figures.'}` };
  return { kind: 'server', status, text: `The server had a problem (error ${status}). Try again in a moment.` };
}

export type Result<T> = { ok: true; value: T } | { ok: false; trouble: Trouble };

/** One request to `/api/trade/*`, owner-authenticated, read by `parse`. */
/** How long a request to `/api/trade` may go unanswered before it is given up (WT-23). */
export const CALL_TIMEOUT_MS = 30_000;

export async function call<T>(path: string, init: { method?: string; body?: unknown; notFound?: string; timeoutMs?: number }, parse: (raw: unknown) => T | null, fetcher: typeof fetch = fetch): Promise<Result<T>> {
  let res: Response;
  try {
    const headers: Record<string, string> = { ...authHeaders() };
    if (init.body !== undefined) headers['content-type'] = 'application/json';
    const signal = typeof AbortSignal.timeout === 'function' ? AbortSignal.timeout(init.timeoutMs ?? CALL_TIMEOUT_MS) : undefined;
    res = await fetcher(`/api/trade${path}`, { method: init.method ?? 'GET', headers, body: init.body === undefined ? undefined : JSON.stringify(init.body), signal });
  } catch (e) {
    if (e instanceof Error && (e.name === 'TimeoutError' || e.name === 'AbortError') && (init.method ?? 'GET') !== 'GET') {
      // A change asked for and not answered: it may have been made. The same order sent again is never placed twice.
      return { ok: false, trouble: { kind: 'offline', status: 0, text: 'No answer from the server in time: this may or may not have gone through. Check the orders and positions, then try again.' } };
    }
    return { ok: false, trouble: troubleOf(0) };
  }
  if (!res.ok) {
    const reason = reasonOf(await res.text().catch(() => ''));
    return { ok: false, trouble: troubleOf(res.status, reason, init.notFound) };
  }
  let raw: unknown = null;
  try {
    const body = await res.text();
    raw = body ? JSON.parse(body) : {};
  } catch {
    return { ok: false, trouble: troubleOf(502) };
  }
  const value = parse(raw);
  return value === null ? { ok: false, trouble: troubleOf(502) } : { ok: true, value };
}

const ok = () => true;
const enc = encodeURIComponent;

export const api = {
  settings: (f?: typeof fetch) => call('/settings', {}, parseSettings, f),
  saveSettings: (s: TradeSettings, f?: typeof fetch) => call('/settings', { method: 'PUT', body: { ...s, paper: true } }, parseSaved, f),
  plan: (date: string, f?: typeof fetch) => call(`/plan?date=${enc(date)}`, {}, parsePlan, f),
  savePlan: (date: string, items: PlanEntry[], f?: typeof fetch) => call('/plan', { method: 'PUT', body: { date, items } }, (r) => parsePlan(r) ?? { date, items: [] }, f),
  tickets: (f?: typeof fetch) => call('/tickets', {}, parseTickets, f),
  confirm: (id: string, qty: number | undefined, f?: typeof fetch) =>
    call(`/tickets/${enc(id)}/confirm`, { method: 'POST', body: qty === undefined ? undefined : { qty }, notFound: 'This ticket is gone: it expired or was already handled.' }, ok, f),
  reject: (id: string, f?: typeof fetch) => call(`/tickets/${enc(id)}/reject`, { method: 'POST', notFound: 'This ticket is gone: it expired or was already handled.' }, ok, f),
  order: (o: ManualOrder, f?: typeof fetch) => call('/orders', { method: 'POST', body: o }, ok, f),
  /** The order placed: its id, status and the managed position it opens, if any. */
  place: (o: ManualOrder, f?: typeof fetch) =>
    call('/orders', { method: 'POST', body: o }, (r) => (isObj(r) ? { orderId: text(r.orderId), status: text(r.status), positionId: textOrNull(r.positionId), message: textOrNull(r.message), warnings: Array.isArray(r.warnings) ? r.warnings.filter((w): w is string => typeof w === 'string') : [], repeat: r.repeat === true } : null), f),
  orders: (f?: typeof fetch) => call('/orders', {}, parseOrders, f),
  /** The exit presets with the settings' figures (`GET /api/trade/exit-presets`). */
  exitPresets: (f?: typeof fetch) => call('/exit-presets', {}, parsePresets, f),
  /** The ticket's exit plan checked and sized as the order would be, nothing placed: its warnings, or a refusal. */
  checkExitPlan: (b: { market: string; qty: number; entry: number; stop: number; product: 'intraday' | 'mtf'; exitPlan: ExitPlanSpec }, f?: typeof fetch) =>
    call('/exit-plan/check', { method: 'POST', body: b }, (r) => (isObj(r) ? { warnings: Array.isArray(r.warnings) ? r.warnings.filter((w): w is string => typeof w === 'string') : [] } : null), f),
  instrument: (market: string, f?: typeof fetch) => call(`/instrument?market=${enc(market)}`, {}, parseInstrument, f),
  /** Breakouts and ladders (docs/design/entries.md). */
  entries: (f?: typeof fetch) => call('/entries', {}, parseEntries, f),
  /** A breakout no longer waits, or a ladder's unfilled rungs go (the shares bought keep their stop). */
  cancelEntry: (id: string, f?: typeof fetch) => call(`/entries/${enc(id)}/cancel`, { method: 'POST', notFound: 'That entry is gone.' }, ok, f),
  cancelOrder: (id: string, f?: typeof fetch) => call(`/orders/${enc(id)}/cancel`, { method: 'POST', notFound: 'That order is no longer working.' }, ok, f),
  modifyOrder: (id: string, change: { price?: number; trigger?: number }, f?: typeof fetch) => call(`/orders/${enc(id)}/modify`, { method: 'POST', body: change, notFound: 'That order is no longer working.' }, ok, f),
  setTarget: (id: string, target: number | null, f?: typeof fetch) => call(`/positions/${enc(id)}/target`, { method: 'POST', body: { target }, notFound: 'That position is no longer open.' }, ok, f),
  positions: (f?: typeof fetch) => call('/positions', {}, parsePositions, f),
  exit: (id: string, qty: number | undefined, f?: typeof fetch) => call(`/positions/${enc(id)}/exit`, { method: 'POST', body: qty === undefined ? undefined : { qty }, notFound: 'That position is no longer open.' }, ok, f),
  moveStop: (id: string, stop: number, f?: typeof fetch) => call(`/positions/${enc(id)}/stop`, { method: 'POST', body: { stop }, notFound: 'That position is no longer open.' }, ok, f),
  risk: (f?: typeof fetch) => call('/risk', {}, parseRisk, f),
  review: (f?: typeof fetch) => call('/review', {}, parseReview, f),
  decide: (positionId: string, carry: boolean, f?: typeof fetch) => call(`/review/${enc(positionId)}`, { method: 'POST', body: { carry }, notFound: 'That position is no longer open.' }, ok, f),
  kill: (f?: typeof fetch) => call('/kill', { method: 'POST' }, ok, f),
  /** A fresh paper account; `force` closes what is open first. 409 while something is open and not forced. */
  resetPaper: (o: { capital?: number; force?: boolean } = {}, f?: typeof fetch) => {
    const body = { ...(o.capital === undefined ? {} : { capital: o.capital }), ...(o.force ? { force: true } : {}) };
    return call('/paper/reset', { method: 'POST', body: Object.keys(body).length ? body : undefined }, parseReset, f);
  },
};

// ---------------------------------------------------------------- the shortlist

/** A pasted shortlist as tickers: commas, semicolons, spaces, tabs or new lines between them; `NSE:` and `.NS`/`-EQ` dropped; each once. */
export function shortlistTokens(text: string): string[] {
  const out: string[] = [];
  for (const raw of text.split(/[\s,;|]+/)) {
    let t = raw.trim().toUpperCase().replace(/^["'(]+|["')]+$/g, '');
    t = t.replace(/^(NSE|NSE_EQ|NSEEQ)\s*:/, '').replace(/\.(NS|NSE)$/, '').replace(/-EQ$/, '');
    if (!t || !/^[A-Z0-9&_.-]+$/.test(t)) {
      if (t) out.push(t);
      continue;
    }
    if (!out.includes(t)) out.push(t);
  }
  return out;
}

/** What the catalog knows of an NSE stock: its market and its ticker (`M&M`). */
export interface NseStock {
  market: string;
  ticker: string;
  name?: string;
  last?: number | null;
}

/** A finder from the catalog's NSE stocks: by ticker (`M&M`), by our symbol (`M_M`), or by its market. */
export function nseFinder(stocks: readonly NseStock[]): (ticker: string) => string | null {
  const by = new Map<string, string>();
  for (const s of stocks) {
    by.set(s.ticker.toUpperCase(), s.market);
    by.set(s.market, s.market);
  }
  return (t) => {
    const up = t.toUpperCase();
    return by.get(up) ?? by.get(`index:${tickerSymbol(up)}`) ?? null;
  };
}

/** A pasted shortlist resolved to NSE markets; tickers the catalog does not know are listed, not guessed. */
export function parseShortlist(text: string, find: (ticker: string) => string | null): { markets: string[]; unmatched: string[] } {
  const markets: string[] = [];
  const unmatched: string[] = [];
  for (const t of shortlistTokens(text)) {
    const m = find(t);
    if (!m) unmatched.push(t);
    else if (!markets.includes(m)) markets.push(m);
  }
  return { markets, unmatched };
}

/** What is saved of a stock on the list. */
export const planEntry = ({ market, mode, product, benched }: PlanEntry): PlanEntry => ({ market, mode, product, benched });

/** The plan's new items: the markets pasted, each keeping its mode, product and place on the bench where it was already planned; a new one is not benched. */
export function mergePlan(current: readonly PlanEntry[], markets: readonly string[], replace: boolean): PlanEntry[] {
  const keep = (m: string) => current.find((i) => i.market === m);
  const all = replace ? [...markets] : [...current.map((i) => i.market), ...markets.filter((m) => !keep(m))];
  return all.map((market) => ({ market, mode: keep(market)?.mode ?? 'inherit', product: keep(market)?.product ?? 'auto', benched: keep(market)?.benched ?? false }));
}

// ---------------------------------------------------------------- words and figures

export const STATUS_LABEL: Record<Status, string> = { waiting: 'waiting', armed: 'armed', ticket: 'ticket', 'in-trade': 'in trade', done: 'done', skipped: 'skipped', blocked: 'blocked' };

const fixed = (v: number, d: number) => (Math.round(Math.abs(v) * 10 ** d) / 10 ** d).toFixed(d);

/** `0.4% below PDH`, `1.2% above PDH`, `at PDH`. */
export function distanceText(distPct: number | null): string | null {
  if (distPct === null) return null;
  if (Math.abs(distPct) < 0.05) return 'at PDH';
  return `${fixed(distPct, 1)}% ${distPct < 0 ? 'below' : 'above'} PDH`;
}

export const rvolText = (rvol: number | null): string | null => (rvol === null ? null : `RVol ${fixed(rvol, 1)}×`);

/** A row's status as a line: `waiting · 0.4% below PDH · RVol 1.3×`, `blocked · daily loss limit hit`. */
export function statusText(s: Pick<PlanState, 'status' | 'reason' | 'distPct' | 'rvol'>): string {
  const parts: string[] = [STATUS_LABEL[s.status]];
  if (s.status === 'waiting' || s.status === 'armed') {
    const d = distanceText(s.distPct);
    const r = rvolText(s.rvol);
    if (d) parts.push(d);
    if (r) parts.push(r);
  }
  if (s.reason && !parts.includes(s.reason)) parts.push(s.reason);
  return parts.join(' · ');
}

export type Tone = 'ok' | 'amber' | 'red';

/** A bar's fill (0–100, of the limit) and colour: amber from 60% of the limit, red from 90%. */
export function riskBar(valuePct: number, limitPct: number): { fill: number; tone: Tone } {
  const used = limitPct > 0 ? (Math.max(0, valuePct) / limitPct) * 100 : valuePct > 0 ? 100 : 0;
  return { fill: Math.min(100, used), tone: used >= 90 ? 'red' : used >= 60 ? 'amber' : 'ok' };
}

/** Today's loss so far (booked plus at current stops), in ₹ and % of capital; a profit is no loss. */
export function dailyLoss(r: Risk): { rs: number; pct: number } {
  const given = Math.max(0, r.dailyLossPct);
  const rs = r.dailyWorst < 0 ? -r.dailyWorst : (r.capital * given) / 100;
  return { rs, pct: given > 0 ? given : r.capital > 0 ? (rs / r.capital) * 100 : 0 };
}

/** The pieces of the risk bar as the panel shows them. */
export function riskView(r: Risk, s: Pick<TradeSettings, 'openRiskPct' | 'dailyLossPct' | 'mtfMaxCapitalX'>) {
  const loss = dailyLoss(r);
  return {
    open: { rs: r.openRisk, pct: r.openRiskPct, limit: s.openRiskPct, ...riskBar(r.openRiskPct, s.openRiskPct) },
    loss: { rs: loss.rs, pct: loss.pct, limit: s.dailyLossPct, ...riskBar(loss.pct, s.dailyLossPct) },
    mtf: { rs: r.mtfValue, x: r.mtfCapitalX, cap: s.mtfMaxCapitalX, ...riskBar(r.mtfCapitalX, s.mtfMaxCapitalX) },
    gap: `${fixed(r.gapLoss.pct, 0)}% gap down costs ${rupees(r.gapLoss.rs, 0)}`,
  };
}

/** `Paper cash ₹10,12,345 · equity ₹10,15,000`: equity only while it differs. */
export function paperCashText(p: PaperMoney): string {
  const cash = `Paper cash ${rupees(p.cash)}`;
  return Math.abs(p.equity - p.cash) >= 0.5 ? `${cash} · equity ${rupees(p.equity)}` : cash;
}

// ---------------------------------------------------------------- resetting the paper account

/** After a save: the paper account's capital when it differs from the capital saved (the reset to offer), else null. */
export const paperResetOffer = (saved: SavedSettings): { from: number; to: number } | null =>
  saved.paperCapital !== null && Math.abs(saved.paperCapital - saved.settings.capital) >= 0.5 ? { from: saved.paperCapital, to: saved.settings.capital } : null;

/** The notice in Settings → Trading rules after a changed capital is saved. */
export const paperResetNotice = (o: { from: number; to: number }): string => `Paper account still has ${rupees(o.from)} — Reset paper account to start with ${rupees(o.to)}`;

/** The reset's question: plain while the account is flat; with positions open or orders working, it closes them first. */
export function resetQuestion(capital: number, flat: boolean): { title: string; text: string; note: string; yes: string; force: boolean } {
  const text = `Start the paper account again with ${rupees(capital)}? Today's paper trades stay in the journal.`;
  if (flat) return { title: 'Reset paper account', text, note: 'Paper positions, risk figures and today’s per-stock counts start again. Your settings and today’s shortlist stay.', yes: 'Reset paper account', force: false };
  return {
    title: 'Close positions and reset?',
    text,
    note: 'Paper positions are open or orders are working: every paper order is cancelled and every paper position is sold at the last price first.',
    yes: 'Close positions and reset',
    force: true,
  };
}

// ---------------------------------------------------------------- tickets

/** Whole seconds a ticket has left; 0 once it is gone. */
export const secondsLeft = (expires: number, now: number): number => Math.max(0, Math.ceil((expires - now) / 1000));

/** `1:45`, `0:09`. */
export function countdownText(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}

/** A quantity typed into a ticket: whole, at least 1, and never above what the rules offered. */
export function clampQty(typed: unknown, max: number): number {
  const n = Math.floor(num(typed, max));
  return Math.max(Math.min(1, max), Math.min(max, n));
}

/** A ticket's risk and notional at a smaller quantity. */
export function ticketAt(t: Ticket, qty: number, capital: number): { riskRs: number; riskPct: number; notional: number } {
  const perShare = t.qty > 0 ? t.riskRs / t.qty : Math.abs(t.entryLimit - t.stop);
  const riskRs = perShare * qty;
  return { riskRs, riskPct: capital > 0 ? (riskRs / capital) * 100 : t.qty > 0 ? (t.riskPct * qty) / t.qty : 0, notional: t.entryLimit * qty };
}

/** Tickets still worth showing: not expired, not answered here, oldest first. */
export const liveTickets = (all: readonly Ticket[], answered: ReadonlySet<string>, now: number): Ticket[] =>
  all.filter((t) => !answered.has(t.id) && (t.expires === 0 || t.expires > now)).sort((a, b) => a.created - b.created);

// ---------------------------------------------------------------- manual orders

/**
 * "Size by risk": how many shares put `riskPct` of capital at risk between the
 * entry and the stop, capped so the position is worth at most `maxNotionalPct`
 * of capital. Zero where the stop is not below the entry (a buy) or above it (a sell).
 * With a regime `multiplier` (the switch on, one in force): the risk's shares
 * scaled first, then the cap, as the server sizes (lib/regime-qty); `full` is
 * the shares without it.
 */
export function sizeByRisk(s: Pick<TradeSettings, 'capital' | 'riskPct' | 'maxNotionalPct'>, entry: number, stop: number, side: 'buy' | 'sell' = 'buy', multiplier: number | null = null): { qty: number; riskRs: number; notional: number; capped: boolean; full: number } {
  const perShare = side === 'buy' ? entry - stop : stop - entry;
  if (!(entry > 0) || !(perShare > 0) || !(s.capital > 0)) return { qty: 0, riskRs: 0, notional: 0, capped: false, full: 0 };
  const z = riskShares((s.capital * s.riskPct) / 100, perShare, entry, (s.capital * s.maxNotionalPct) / 100, multiplier);
  return { qty: z.qty, riskRs: z.qty * perShare, notional: z.qty * entry, capped: z.capped, full: z.full };
}

/**
 * The rulebook's stop for a buy at `entry`: the farthest below it of today's
 * low, `minStopPct` and `atrStopMult` × daily ATR (so never closer than
 * `minStopPct`), down to a tick. What the manual ticket fills in; null with no entry.
 */
export function ruleStop(s: Pick<TradeSettings, 'minStopPct' | 'atrStopMult'>, entry: number, dayLow: number | null, atrDaily: number | null, tick = 0.05): number | null {
  if (!(entry > 0)) return null;
  let stop = entry * (1 - s.minStopPct / 100);
  if (atrDaily !== null && atrDaily > 0) stop = Math.min(stop, entry - s.atrStopMult * atrDaily);
  if (dayLow !== null && dayLow > 0) stop = Math.min(stop, dayLow);
  const floored = Math.floor(stop / tick + 1e-9) * tick;
  return floored > 0 ? Math.round(floored * 100) / 100 : null;
}

/** What is wrong with a manual order before it is sent, in plain words; null when it can go. */
export function orderProblem(o: ManualOrder): string | null {
  if (!o.market) return 'Pick a stock first.';
  if (!(o.qty >= 1) || !Number.isInteger(o.qty)) return 'Quantity must be a whole number of shares, at least 1.';
  if ((o.kind === 'limit' || o.kind === 'sl') && !(o.price && o.price > 0)) return 'Enter a limit price.';
  if ((o.kind === 'sl' || o.kind === 'slm') && !(o.trigger && o.trigger > 0)) return 'Enter a trigger price.';
  // An intraday or MTF buy is a managed position: its stop goes to the broker once filled.
  if (o.side === 'buy' && o.product !== 'cnc' && !(o.stop && o.stop > 0)) return 'A stop is required for an intraday or MTF buy.';
  if (o.stop !== undefined) {
    const ref = o.price ?? o.trigger;
    if (ref && o.side === 'buy' && o.stop >= ref) return 'The stop must be below the entry for a buy.';
    if (ref && o.side === 'sell' && o.stop <= ref) return 'The stop must be above the entry for a sell.';
  }
  return null;
}

/**
 * The manual ticket's order as sent. A paper sell closes what is held: it
 * takes no stop (one left from a buy is dropped, else the server refuses it).
 */
export function manualOrderOf(f: { market: string; side: 'buy' | 'sell'; qty: string; kind: OrderKind; product: OrderProduct; price: string; trigger: string; stop: string }): ManualOrder {
  const n = (v: string): number | undefined => {
    const x = Number(v);
    return v.trim() !== '' && Number.isFinite(x) ? x : undefined;
  };
  const o: ManualOrder = { market: f.market, side: f.side, qty: Number(f.qty), kind: f.kind, product: f.product };
  if (f.kind === 'limit' || f.kind === 'sl') o.price = n(f.price);
  if (f.kind === 'sl' || f.kind === 'slm') o.trigger = n(f.trigger);
  const s = n(f.stop);
  if (s !== undefined && f.side === 'buy') o.stop = s;
  return o;
}

/**
 * The idempotency tag a manual order is sent with: the same order again (a
 * retry after no answer, a double click) keeps its tag, so the server places it
 * once and answers the first; any change gets a fresh tag, except after a send
 * that had no answer (`unsure`).
 */
export function manualTag(prev: { key: string; tag: string } | null, o: ManualOrder, fresh: () => string, unsure = false): { key: string; tag: string } {
  const key = JSON.stringify({ ...o, tag: undefined });
  // The last send had no answer (it may have been placed): the next keeps its tag whatever changed, so it is never placed twice.
  if (prev && unsure) return { key, tag: prev.tag };
  return prev && prev.key === key ? prev : { key, tag: fresh() };
}

/** A send that failed without a clear answer (offline, no answer in time, a server or gateway error): it may have gone through. */
export const mayHavePlaced = (t: Trouble): boolean => t.kind === 'offline' || t.kind === 'server';

/** A fresh tag for a manual order: `mt-` and base-36 time and noise (letters and digits, as the server takes). */
export const manualTagNew = (now = Date.now(), noise = Math.random()): string => `mt-${now.toString(36)}${Math.floor(noise * 36 ** 4).toString(36).padStart(4, '0')}`;

/** A new stop for an open position: only up (for a long), and below the last price. Null when fine. */
export function stopProblem(p: Pick<Position, 'stop' | 'ltp'>, next: number): string | null {
  if (!Number.isFinite(next) || next <= 0) return 'Enter a price.';
  if (next <= p.stop) return `The stop can only be raised: it is ${p.stop.toFixed(2)} now.`;
  if (p.ltp !== null && next >= p.ltp) return `The stop must stay below the last price (${p.ltp.toFixed(2)}).`;
  return null;
}

// ---------------------------------------------------------------- the clock

const IST_MS = 5.5 * 3_600_000;

/** Today in Mumbai, `YYYY-MM-DD`. */
export const istDate = (now: number): string => new Date(now + IST_MS).toISOString().slice(0, 10);

/** Minutes since midnight in Mumbai. */
export const istMinutes = (now: number): number => {
  const t = new Date(now + IST_MS);
  return t.getUTCHours() * 60 + t.getUTCMinutes();
};

const minutesOf = (hhmm: string): number => {
  const [h, m] = hhmm.split(':').map(Number);
  return (h ?? 0) * 60 + (m ?? 0);
};

/** The 15:00 review shows from five minutes before `reviewAt`, or whenever the server has rows. */
export const reviewShown = (now: number, rows: number, reviewAt = '15:00'): boolean => rows > 0 || istMinutes(now) >= minutesOf(reviewAt) - 5;

/** The owner can override a carry decision until square-off. */
export const overrideOpen = (now: number, squareOff = '15:15'): boolean => istMinutes(now) < minutesOf(squareOff);

/** Whether NSE is trading (09:15–15:30 on a trading day). */
export const marketOpen = (now: number): boolean => sessionAt(now).state === 'open';

/**
 * How often to ask: every 2 s while the Trade Plan panel is on screen and NSE
 * trades, every 30 s otherwise; every 5 minutes once the server has said it never
 * will answer this browser (signed out, not the owner, no paper trading).
 */
export function pollEvery(now: number, panelShown: boolean, trouble: Trouble | null = null): number {
  if (trouble && (trouble.kind === 'signed-out' || trouble.kind === 'not-owner' || trouble.kind === 'not-found')) return 5 * 60_000;
  return panelShown && marketOpen(now) ? 2_000 : 30_000;
}

/**
 * Tickets have a two-minute life, so they are asked for more often than the
 * rest: 2 s with the panel on screen, 5 s anywhere else while NSE trades, 30 s
 * when it does not; 5 minutes for a browser the server will not answer.
 */
export function ticketPollEvery(now: number, panelShown: boolean, trouble: Trouble | null = null): number {
  const base = pollEvery(now, panelShown, trouble);
  return base === 30_000 && marketOpen(now) ? 5_000 : base;
}

// ---------------------------------------------------------------- figures, Indian style

const fmts = new Map<number, Intl.NumberFormat>();
const fmt = (digits: number) => {
  let f = fmts.get(digits);
  if (!f) fmts.set(digits, (f = new Intl.NumberFormat('en-IN', { minimumFractionDigits: digits, maximumFractionDigits: digits })));
  return f;
};

/** `₹1,23,456`, `−₹4,560.50`; a dash where there is no figure. */
export function rupees(v: number | null | undefined, digits = 0, sign = false): string {
  if (v == null || !Number.isFinite(v)) return '–';
  return `${v < 0 ? '−' : sign && v > 0 ? '+' : ''}₹${fmt(digits).format(Math.abs(v))}`;
}

/** A price with Indian grouping: `2,456.30`. */
export const price = (v: number | null | undefined): string => (v == null || !Number.isFinite(v) ? '–' : fmt(2).format(v));

/** `0.45%`. */
export const pct = (v: number | null | undefined, digits = 2): string => (v == null || !Number.isFinite(v) ? '–' : `${v < 0 ? '−' : ''}${fixed(v, digits)}%`);

/** `+1.4R`. */
export const rText = (v: number | null | undefined): string => (v == null || !Number.isFinite(v) ? '–' : `${v > 0 ? '+' : v < 0 ? '−' : ''}${fixed(v, 1)}R`);

// ---------------------------------------------------------------- the settings form

export type FieldGroup = 'Capital & risk' | 'Entry' | 'Stops & exits' | '15:00 review & MTF' | 'Tickets';

export interface Field {
  key: Exclude<keyof TradeSettings, 'paper' | 'mode'>;
  group: FieldGroup;
  label: string;
  unit: string;
  help: string;
  kind: 'num' | 'time';
  min?: number;
  max?: number;
  step?: number;
}

export const FIELD_GROUPS: readonly FieldGroup[] = ['Capital & risk', 'Entry', 'Stops & exits', '15:00 review & MTF', 'Tickets'];

const n = (key: Field['key'], group: FieldGroup, label: string, unit: string, help: string, min: number, max: number, step: number): Field => ({ key, group, label, unit, help, kind: 'num', min, max, step });
const t = (key: Field['key'], group: FieldGroup, label: string, help: string): Field => ({ key, group, label, unit: 'IST', help, kind: 'time' });

/** Every rule the owner can change, with a line on what it does. */
export const FIELDS: readonly Field[] = [
  n('capital', 'Capital & risk', 'Capital', '₹', 'The money every trade is sized from. Change it any day.', 1000, 1e10, 1000),
  n('riskPct', 'Capital & risk', 'Risk per trade', '% of capital', 'What one trade loses if its stop is hit.', 0.05, 5, 0.05),
  n('maxNotionalPct', 'Capital & risk', 'Largest position', '% of capital', 'A single position is never worth more than this.', 1, 500, 1),
  n('openRiskPct', 'Capital & risk', 'Open risk limit', '% of capital', 'Most you can lose across all open trades at their stops.', 0.1, 20, 0.1),
  n('dailyLossPct', 'Capital & risk', 'Daily loss limit', '% of capital', 'No new trades once today’s net loss (booked, profits offsetting losses, + at current stops) reaches this.', 0.1, 20, 0.1),
  t('entryStart', 'Entry', 'Entries from', 'No entry before this time.'),
  t('entryEnd', 'Entry', 'Entries until', 'No new trades after this time.'),
  n('rvolMin', 'Entry', 'Minimum RVol', '× normal', 'Volume must be at least this many times normal for the time of day.', 0.5, 20, 0.1),
  n('maxAbovePdhPct', 'Entry', 'Too far above PDH', '%', 'Skip a stock already this far above the previous day’s high.', 0.1, 20, 0.1),
  n('reentries', 'Entry', 'Re-entries', 'per stock per day', 'Extra tries on the same stock after a stop-out.', 0, 5, 1),
  n('entryLimitPct', 'Entry', 'Entry limit', '% above last', 'The buy limit is the last price plus this much.', 0, 2, 0.05),
  n('minStopPct', 'Stops & exits', 'Closest stop', '% below entry', 'The stop is never closer than this.', 0.1, 20, 0.1),
  n('atrStopMult', 'Stops & exits', 'ATR stop', '× daily ATR', 'The stop is at least this many daily ATRs below entry.', 0, 5, 0.1),
  n('slLimitGapPct', 'Stops & exits', 'SL-limit gap', '% below stop', 'The stop order’s limit sits this far below its trigger.', 0.05, 5, 0.05),
  n('partialAtPct', 'Stops & exits', 'Book partial at', '% move', 'Book part of the trade once it is up this much, then stop to breakeven.', 0.5, 50, 0.5),
  n('partialFrac', 'Stops & exits', 'Partial size', 'fraction (0.5 = half)', 'How much of the position the partial books.', 0.05, 1, 0.05),
  n('trailEma', 'Stops & exits', 'Trail EMA', 'bars (5-min)', 'The rest trails under this EMA on the 5-minute chart.', 2, 200, 1),
  n('trailAtrMult', 'Stops & exits', 'Trail distance', '× ATR (5-min)', 'How far under the EMA the trailing stop sits.', 0, 5, 0.1),
  t('reviewAt', '15:00 review & MTF', 'Review at', 'When open trades are checked for carrying overnight.'),
  t('squareOff', '15:00 review & MTF', 'Square off at', 'Trades not carried are closed by this time.'),
  n('carryMinR', '15:00 review & MTF', 'Carry needs at least', 'R profit', 'Only a trade up at least this many R is carried.', 0, 10, 0.1),
  n('carryTopRangePct', '15:00 review & MTF', 'Strong close', '% top of day’s range', 'The price must close in the top part of the day’s range.', 5, 100, 5),
  n('eventDays', '15:00 review & MTF', 'No results within', 'days', 'Do not carry a stock with results or a board meeting this soon.', 0, 30, 1),
  n('marketSma', '15:00 review & MTF', 'Market average', 'days', 'NIFTY 50 must be above its average of this many days.', 5, 400, 1),
  n('marketMaxDropPct', '15:00 review & MTF', 'Market fall limit', '% today', 'Do not carry if NIFTY 50 is down more than this today.', 0.1, 10, 0.1),
  n('mtfMaxCapitalX', '15:00 review & MTF', 'MTF total cap', '× capital', 'All carried (MTF) positions together stay under this.', 0.5, 10, 0.1),
  n('gapPct', '15:00 review & MTF', 'Gap shown', '%', 'The overnight gap the risk bar prices (“a 5% gap down costs ₹X”).', 1, 50, 1),
  n('ticketTtlSec', 'Tickets', 'Ticket lasts', 'seconds', 'An order ticket you have not confirmed expires after this.', 15, 600, 5),
];

/** The form's figures checked against each field's range; the first problem in words, or null. */
export function settingsProblem(s: TradeSettings): string | null {
  for (const f of FIELDS) {
    const v = s[f.key];
    if (f.kind === 'time') {
      if (typeof v !== 'string' || !/^\d{1,2}:\d{2}$/.test(v)) return `${f.label}: enter a time like 09:15.`;
    } else if (typeof v !== 'number' || !Number.isFinite(v) || v < (f.min ?? -Infinity) || v > (f.max ?? Infinity)) {
      return `${f.label}: enter a number from ${f.min} to ${f.max} (${f.unit}).`;
    }
  }
  if (minutesOf(s.entryEnd) <= minutesOf(s.entryStart)) return 'Entries until must be later than Entries from.';
  if (minutesOf(s.squareOff) <= minutesOf(s.reviewAt)) return 'Square off must be later than Review at.';
  return null;
}

/** Back to the rulebook's figures, keeping the capital and today's mode. */
export const resetSettings = (s: TradeSettings): TradeSettings => ({ ...DEFAULT_SETTINGS, capital: s.capital, mode: s.mode });

// ---------------------------------------------------------------- shared state

export type Loaded<T> = { kind: 'loading' } | { kind: 'ok'; value: T; trouble?: Trouble } | { kind: 'error'; trouble: Trouble };

const [settings, setSettings] = createSignal<Loaded<TradeSettings>>({ kind: 'loading' });
const [plan, setPlan] = createSignal<Loaded<Plan>>({ kind: 'loading' });
const [positions, setPositions] = createSignal<Loaded<Position[]>>({ kind: 'loading' });
const [risk, setRisk] = createSignal<Loaded<Risk>>({ kind: 'loading' });
const [review, setReview] = createSignal<Loaded<ReviewRow[]>>({ kind: 'loading' });
const [tickets, setTickets] = createSignal<Ticket[]>([]);
const [ticketTrouble, setTicketTrouble] = createSignal<Trouble | null>(null);
/** Tickets confirmed or rejected here, kept off screen until the server drops them. */
const [answered, setAnswered] = createSignal<ReadonlySet<string>>(new Set());
export { answered, plan, positions, review, risk, settings, ticketTrouble, tickets };

/** The value of a load, kept across a failure that is the server's or the connection's. */
export const valueOf = <T>(l: Loaded<T>): T | null => (l.kind === 'ok' ? l.value : null);
export const troubleOfLoad = <T>(l: Loaded<T>): Trouble | null => (l.kind === 'error' ? l.trouble : l.kind === 'ok' ? (l.trouble ?? null) : null);

/** A load's next state: signed out or not the owner wipes what was shown; a passing failure keeps it. */
export function nextLoad<T>(prev: Loaded<T>, got: Result<T>): Loaded<T> {
  if (got.ok) return { kind: 'ok', value: got.value };
  const keep = prev.kind === 'ok' && (got.trouble.kind === 'server' || got.trouble.kind === 'offline');
  return keep ? { kind: 'ok', value: prev.value, trouble: got.trouble } : { kind: 'error', trouble: got.trouble };
}

export async function loadSettings(): Promise<void> {
  const got = await api.settings();
  setSettings((p) => nextLoad(p, got));
}

/** Loads asked and the latest whose answer is shown: an answer older than the one shown is dropped. */
let loadsAsked = 0;
let loadShown = 0;

/**
 * Another day's plan, while a panel shows one (lib/plan-day). Today's stays in
 * `plan`: the ticket's stop is worked out from today's figures.
 */
const [otherPlan, setOtherPlan] = createSignal<Loaded<Plan>>({ kind: 'loading' });
export { otherPlan };
let otherDay: string | null = null;
/** Show another day's plan beside today's; today's own needs no asking. */
export function showPlanOf(date: string): void {
  const next = date === istDate(Date.now()) ? null : date;
  if (next === otherDay) return;
  otherDay = next;
  if (next) void readPlan(next);
}
/** Past midnight the day that was the next one is today's own plan. */
function dayTurned(): void {
  if (otherDay === istDate(Date.now())) otherDay = null;
}
/** Goes up with every save, before it is sent and once it is answered: a read begun before is of the old list. */
let planSaves = 0;
async function readPlan(date: string): Promise<void> {
  const saves = planSaves;
  takePlan(date, saves, await api.plan(date));
}
/** A day's plan as read, dropped when it was saved since or its day is no longer shown. */
function takePlan(date: string, saves: number, got: Result<Plan>): void {
  if (saves !== planSaves) return;
  dayTurned();
  if (date === otherDay) setOtherPlan((x) => nextLoad(x, got));
  else if (date === istDate(Date.now())) setPlan((x) => nextLoad(x, got));
}

/** Everything the panel shows, asked at once. */
export async function loadAll(date = istDate(Date.now())): Promise<void> {
  dayTurned();
  if (otherDay) void readPlan(otherDay);
  const saves = planSaves;
  const n = ++loadsAsked;
  const [s, p, pos, r, rv, tk] = await Promise.all([api.settings(), api.plan(date), api.positions(), api.risk(), api.review(), api.tickets()]);
  // A poll asked before an exit or the kill switch can answer after the load that followed it: not shown over it.
  if (n < loadShown) return;
  loadShown = n;
  setSettings((x) => nextLoad(x, s));
  if (saves === planSaves) setPlan((x) => nextLoad(x, p));
  setPositions((x) => nextLoad(x, pos));
  setRisk((x) => nextLoad(x, r));
  setReview((x) => nextLoad(x, rv));
  takeTickets(tk);
}

function takeTickets(got: Result<Ticket[]>): void {
  if (got.ok) {
    setTickets(got.value);
    setTicketTrouble(null);
    // Forget answers the server no longer lists.
    const ids = new Set(got.value.map((t) => t.id));
    const kept = [...answered()].filter((id) => ids.has(id));
    if (kept.length !== answered().size) setAnswered(new Set(kept));
  } else {
    setTicketTrouble(got.trouble);
    if (got.trouble.kind !== 'server' && got.trouble.kind !== 'offline') setTickets([]);
  }
}

export async function loadTickets(): Promise<void> {
  takeTickets(await api.tickets());
}

/** Mark a ticket answered here so it leaves the screen at once. */
export const markAnswered = (id: string): void => void setAnswered(new Set([...answered(), id]));

/** Save settings, keeping the answer (and the paper account's capital beside it). */
export async function saveSettings(s: TradeSettings): Promise<Result<SavedSettings>> {
  const got = await api.saveSettings(s);
  if (got.ok) setSettings({ kind: 'ok', value: got.value.settings });
  return got;
}

/** Reset the paper account, then show what the server now holds. */
export async function resetPaper(o: { capital?: number; force?: boolean }): Promise<Result<{ capital: number }>> {
  const got = await api.resetPaper(o);
  if (got.ok) void loadAll();
  return got;
}

/** Save the plan and show what the server now holds. */
export async function savePlan(date: string, items: PlanEntry[]): Promise<Result<Plan>> {
  planSaves++;
  const got = await api.savePlan(date, items);
  planSaves++;
  if (got.ok) await readPlan(date);
  return got;
}

let panels = 0;
let lastAsk = 0;
let lastTicketAsk = 0;
let stopPanelPoll: (() => void) | null = null;
let ticketWatchers = 0;
let stopTicketPoll: (() => void) | null = null;

const firstTrouble = (): Trouble | null => troubleOfLoad(plan()) ?? troubleOfLoad(settings());

/** Keep the panel's figures fresh while a Trade Plan panel is on screen. Returns the stop. */
export function watchTrade(): () => void {
  panels++;
  if (panels === 1) {
    if (Date.now() - lastAsk > 1_500) {
      lastAsk = Date.now();
      void loadAll();
    }
    stopPanelPoll = everyVisible(() => {
      if (Date.now() - lastAsk >= pollEvery(Date.now(), true, firstTrouble()) - 300) {
        lastAsk = Date.now();
        void loadAll();
      }
    }, 1_000);
  }
  let stopped = false;
  return () => {
    if (stopped) return;
    stopped = true;
    if (--panels === 0) {
      stopPanelPoll?.();
      stopPanelPoll = null;
      otherDay = null;
    }
  };
}

/** Keep the tickets fresh wherever the app is open (the global pop-up). Returns the stop. */
export function watchTickets(): () => void {
  ticketWatchers++;
  if (ticketWatchers === 1) {
    lastTicketAsk = Date.now();
    void loadTickets();
    stopTicketPoll = everyVisible(() => {
      // With the panel open its own poll brings tickets too.
      if (panels > 0) return;
      if (Date.now() - lastTicketAsk >= ticketPollEvery(Date.now(), false, ticketTrouble()) - 300) {
        lastTicketAsk = Date.now();
        void loadTickets();
      }
    }, 1_000);
  }
  let stopped = false;
  return () => {
    if (stopped) return;
    stopped = true;
    if (--ticketWatchers === 0) {
      stopTicketPoll?.();
      stopTicketPoll = null;
    }
  };
}

/** The manual ticket is opened from the Trade Plan panel; the pop-up host shows it. */
export const [manualTicket, setManualTicket] = createSignal<{ market?: string } | null>(null);
