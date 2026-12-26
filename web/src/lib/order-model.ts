/**
 * One order ticket for every broker (docs/brokers/order-fields.md): the
 * chart's ticket fills in a broker-agnostic order — side, instrument, qty,
 * product, type, price, trigger, validity, disclosed qty, AMO, tag, an
 * optional bracket (stop-loss, target) and each broker's extras — checks it
 * against the broker's capabilities and maps it to the broker. The Rust twin
 * is crates/brokers `order_model.rs`, which also builds Dhan's and Kite's
 * payloads (golden-tested).
 *
 * Today only **Paper** places orders (`toPaper` → `/api/trade/orders`); Dhan
 * and Zerodha are listed, disabled, until the static-IP server of Phase E.
 * Nothing here can reach a real broker. Pure functions, tested without a page;
 * loaded with the ticket only.
 */
import type { BreakoutEntry, LadderEntry, ManualOrder, OrderKind, OrderProduct, Position, WorkingOrder } from './trade';

export type BrokerId = 'paper' | 'dhan' | 'zerodha';
export type Side = 'buy' | 'sell';
export type Product = 'intraday' | 'delivery' | 'mtf';
export type OrderType = 'market' | 'limit' | 'stop' | 'stopLimit';
export type Validity = 'day' | 'ioc';

export interface Instrument {
  /** Stonky's market id, `index:RELIANCE_NS`. */
  market: string;
  exchange: 'NSE' | 'BSE';
  /** The exchange's symbol, `RELIANCE` (Kite's `tradingsymbol`). */
  symbol: string;
  /** Dhan's `securityId`, from its instrument list. */
  securityId?: string;
  tick: number;
  lot: number;
}

export interface Bracket {
  stopLoss?: number;
  target?: number;
}

export interface DhanExtras {
  amoTime?: 'PRE_OPEN' | 'OPEN' | 'OPEN_30' | 'OPEN_60';
  /** A super order's trailing stop step, rupees. */
  trailingJump?: number;
}

export interface KiteExtras {
  icebergLegs?: number;
  /** `validity=TTL`: minutes. */
  validityTtl?: number;
  /** -1 automatic, or a percent. */
  marketProtection?: number;
}

export interface TicketOrder {
  broker: BrokerId;
  instrument: Instrument;
  side: Side;
  qty: number;
  product: Product;
  type: OrderType;
  price?: number;
  trigger?: number;
  validity: Validity;
  disclosedQty?: number;
  amo: boolean;
  tag?: string;
  bracket?: Bracket;
  extras: { dhan?: DhanExtras; kite?: KiteExtras };
}

export interface Caps {
  id: BrokerId;
  label: string;
  /** Orders can go there now. */
  enabled: boolean;
  /** Why not, where not. */
  why?: string;
  products: readonly Product[];
  types: readonly OrderType[];
  validities: readonly Validity[];
  amo: boolean;
  /** The least disclosed quantity, percent of the order's. */
  minDisclosedPct: number;
  tagMax: number;
  tagSpaces: boolean;
  /** Sells only what is held. */
  longOnly: boolean;
  /** An intraday or MTF buy needs a stop-loss (the paper rules). */
  stopRequired: boolean;
}

const LATER = 'Live orders arrive with the cloud server (Phase E)';
const ALL_PRODUCTS: readonly Product[] = ['intraday', 'delivery', 'mtf'];
const ALL_TYPES: readonly OrderType[] = ['market', 'limit', 'stop', 'stopLimit'];

export const CAPS: Record<BrokerId, Caps> = {
  paper: { id: 'paper', label: 'Paper', enabled: true, products: ALL_PRODUCTS, types: ALL_TYPES, validities: ['day', 'ioc'], amo: false, minDisclosedPct: 0, tagMax: 40, tagSpaces: false, longOnly: true, stopRequired: true },
  dhan: { id: 'dhan', label: 'Dhan', enabled: false, why: `${LATER}: Dhan’s order APIs need a whitelisted static IP.`, products: ALL_PRODUCTS, types: ALL_TYPES, validities: ['day', 'ioc'], amo: true, minDisclosedPct: 30, tagMax: 30, tagSpaces: true, longOnly: false, stopRequired: false },
  zerodha: { id: 'zerodha', label: 'Zerodha', enabled: false, why: `${LATER}, with a Kite Connect app.`, products: ALL_PRODUCTS, types: ALL_TYPES, validities: ['day', 'ioc'], amo: true, minDisclosedPct: 10, tagMax: 20, tagSpaces: false, longOnly: false, stopRequired: false },
};
export const BROKERS: readonly Caps[] = [CAPS.paper, CAPS.dhan, CAPS.zerodha];

/** Each broker's words for the common fields: what the ticket's tips show. */
export const BROKER_WORDS: Record<Exclude<BrokerId, 'paper'>, { product: Record<Product, string>; type: Record<OrderType, string> }> = {
  dhan: { product: { intraday: 'INTRADAY', delivery: 'CNC', mtf: 'MTF' }, type: { market: 'MARKET', limit: 'LIMIT', stop: 'STOP_LOSS_MARKET', stopLimit: 'STOP_LOSS' } },
  zerodha: { product: { intraday: 'MIS', delivery: 'CNC', mtf: 'MTF' }, type: { market: 'MARKET', limit: 'LIMIT', stop: 'SL-M', stopLimit: 'SL' } },
};

export const needsPrice = (t: OrderType): boolean => t === 'limit' || t === 'stopLimit';
export const needsTrigger = (t: OrderType): boolean => t === 'stop' || t === 'stopLimit';

/**
 * A market the paper broker trades: an NSE stock (`index:RELIANCE_NS`). Not an
 * index (`_NSEI`), BSE, a future, crypto or a ratio — there the buttons hide.
 */
export const isPaperTradable = (market: string): boolean => /^index:[A-Z0-9&_.-]+_NS$/.test(market) && !market.includes('/');

/** `RELIANCE` of `index:RELIANCE_NS`. */
export const symbolOfMarket = (market: string): string => market.replace(/^index:/, '').replace(/_NS$/, '');

export function instrumentOf(market: string, tick = 0.05): Instrument {
  return { market, exchange: 'NSE', symbol: symbolOfMarket(market), tick: tick > 0 ? tick : 0.05, lot: 1 };
}

/** A price on the tick: nearest, or up / down to one. Two decimals, as NSE quotes. */
export function onTick(p: number, tick = 0.05, dir: 'near' | 'up' | 'down' = 'near'): number {
  if (!Number.isFinite(p)) return p;
  const t = tick > 0 ? tick : 0.05;
  const steps = p / t;
  const n = dir === 'up' ? Math.ceil(steps - 1e-9) : dir === 'down' ? Math.floor(steps + 1e-9) : Math.round(steps);
  return Math.round(n * t * 100) / 100;
}

const isTick = (p: number, tick: number): boolean => Math.abs(p / tick - Math.round(p / tick)) < 1e-6;
const positive = (v: number | undefined | null): v is number => typeof v === 'number' && Number.isFinite(v) && v > 0;

/** What the ticket knows of the market now. */
export interface MarketNow {
  last?: number | null;
  /** Today's circuit (`/api/circuit`). */
  lower?: number | null;
  upper?: number | null;
  /** On the MTF list. */
  mtf: boolean;
  /** NSE trades now. */
  open: boolean;
}

/** The order's entry price: the limit, the stop's trigger, or the last price for a market order. */
export function entryOf(o: { type: OrderType; price?: number | null; trigger?: number | null }, last?: number | null): number | null {
  const v = o.type === 'market' ? last : o.type === 'stop' ? o.trigger : o.price;
  return positive(v) ? v : null;
}

/** What is wrong with the order for its broker, in plain words; empty when it can go. As crates/brokers `order_model::problems`. */
export function orderProblems(o: TicketOrder, now: MarketNow): string[] {
  const c = CAPS[o.broker];
  const out: string[] = [];
  const i = o.instrument;
  if (!c.enabled) out.push(c.why ?? `${c.label} takes no orders yet`);
  if (!(o.qty >= 1) || !Number.isInteger(o.qty)) out.push('Quantity must be a whole number, at least 1');
  else if (i.lot > 1 && o.qty % i.lot !== 0) out.push(`Quantity must be a multiple of the lot (${i.lot})`);
  if (!c.products.includes(o.product)) out.push('This broker does not take that product');
  if (o.product === 'mtf' && !now.mtf) out.push('Not on the MTF list: buy it as Delivery or Intraday');
  if (needsPrice(o.type) && !positive(o.price)) out.push('Enter a limit price');
  if (needsTrigger(o.type) && !positive(o.trigger)) out.push('Enter a trigger price');
  const tick = i.tick > 0 ? i.tick : 0.05;
  const checks: [string, number | undefined][] = [
    ['Price', needsPrice(o.type) ? o.price : undefined],
    ['Trigger', needsTrigger(o.type) ? o.trigger : undefined],
  ];
  for (const [name, v] of checks) {
    if (!positive(v)) continue;
    if (!isTick(v, tick)) out.push(`${name} must be a multiple of the tick (${tick})`);
    if ((positive(now.lower) && v < now.lower - 1e-6) || (positive(now.upper) && v > now.upper + 1e-6)) out.push(`${name} is outside today’s circuit (${now.lower ?? '–'} – ${now.upper ?? '–'})`);
  }
  if (o.type === 'stopLimit' && positive(o.price) && positive(o.trigger)) {
    if (o.side === 'buy' && o.price < o.trigger - 1e-6) out.push('A buy stop-limit’s price must be at or above its trigger');
    if (o.side === 'sell' && o.price > o.trigger + 1e-6) out.push('A sell stop-limit’s price must be at or below its trigger');
  }
  if (needsTrigger(o.type) && positive(o.trigger) && positive(now.last)) {
    if (o.side === 'buy' && o.trigger <= now.last) out.push('A buy stop triggers above the last price: use a limit below it');
    if (o.side === 'sell' && o.trigger >= now.last) out.push('A sell stop triggers below the last price: use a limit above it');
  }
  if (!c.validities.includes(o.validity) || (o.validity === 'ioc' && needsTrigger(o.type))) out.push('IOC is for market and limit orders');
  if (positive(o.disclosedQty)) {
    if (o.disclosedQty > o.qty) out.push('Disclosed quantity is more than the order’s');
    else if (o.disclosedQty < (o.qty * c.minDisclosedPct) / 100 - 1e-6) out.push(`Disclosed quantity must be at least ${c.minDisclosedPct}% of the order’s`);
  }
  if (o.amo) {
    if (!c.amo) out.push(`${c.label} takes no after-market orders`);
    else if (now.open) out.push('After-market orders are placed outside market hours');
  }
  if (o.tag !== undefined) {
    const ok = new RegExp(`^[A-Za-z0-9_${c.tagSpaces ? ' ' : ''}${o.broker === 'paper' ? ':' : ''}-]*$`);
    if (o.tag.length > c.tagMax || !ok.test(o.tag)) out.push(`The tag must be at most ${c.tagMax} letters, digits, - or _`);
  }
  const entry = entryOf(o, now.last);
  const b = o.bracket;
  const buy = o.side === 'buy';
  if (b && entry !== null) {
    if (positive(b.stopLoss) && (buy ? b.stopLoss >= entry : b.stopLoss <= entry)) out.push(buy ? 'The stop-loss must be below the entry' : 'The stop-loss must be above the entry');
    // A buy limit at or over the market (or a market buy) fills now, at about the last price: its stop goes under that too (as the server).
    else if (buy && positive(b.stopLoss) && (o.type === 'limit' || o.type === 'market') && positive(now.last) && b.stopLoss >= now.last - 1e-9) {
      out.push(`The stop-loss (${b.stopLoss.toFixed(2)}) must be below the last price (${now.last.toFixed(2)}): a buy at or above the market fills now, at about ${now.last.toFixed(2)}`);
    }
    if (positive(b.target) && (buy ? b.target <= entry : b.target >= entry)) out.push(buy ? 'The target must be above the entry' : 'The target must be below the entry');
  }
  const bracketed = !!b && (positive(b.stopLoss) || positive(b.target));
  if (c.longOnly && !buy && bracketed) out.push('Paper sells close what is held: no stop-loss or target on a sell');
  if (c.stopRequired && buy && o.product !== 'delivery' && !positive(b?.stopLoss)) out.push('A stop-loss is required for an intraday or MTF buy');
  if (o.broker === 'paper' && o.product === 'delivery' && bracketed) out.push('A delivery buy is unmanaged on paper: a stop-loss or target needs Intraday or MTF');
  return out;
}

const PAPER_KIND: Record<OrderType, OrderKind> = { market: 'market', limit: 'limit', stop: 'slm', stopLimit: 'sl' };
const PAPER_PRODUCT: Record<Product, OrderProduct> = { intraday: 'intraday', delivery: 'cnc', mtf: 'mtf' };

/** The paper broker's body for `/api/trade/orders` (docs/phase-c/design.md, Manual orders). */
export function toPaper(o: TicketOrder): ManualOrder {
  const m: ManualOrder = { market: o.instrument.market, side: o.side, qty: o.qty, kind: PAPER_KIND[o.type], product: PAPER_PRODUCT[o.product] };
  if (needsPrice(o.type) && positive(o.price)) m.price = o.price;
  if (needsTrigger(o.type) && positive(o.trigger)) m.trigger = o.trigger;
  if (positive(o.bracket?.stopLoss)) m.stop = o.bracket.stopLoss;
  if (positive(o.bracket?.target)) m.target = o.bracket.target;
  if (o.validity !== 'day') m.validity = o.validity;
  if (positive(o.disclosedQty)) m.disclosedQty = o.disclosedQty;
  if (o.amo) m.amo = true;
  if (o.tag) m.tag = o.tag;
  return m;
}

/** A fresh idempotency key, one per ticket opened: `st-` and base-36 time and noise. */
export const newTag = (now = Date.now(), noise = Math.random()): string => `st-${now.toString(36)}${Math.floor(noise * 36 ** 4).toString(36).padStart(4, '0')}`;

// ---------------------------------------------------------------- figures

/** The trade's risk and reward a share, and reward ÷ risk. */
export function riskReward(side: Side, entry: number | null, stop?: number | null, target?: number | null): { risk: number | null; reward: number | null; rr: number | null } {
  if (entry === null) return { risk: null, reward: null, rr: null };
  const risk = positive(stop) ? (side === 'buy' ? entry - stop : stop - entry) : null;
  const reward = positive(target) ? (side === 'buy' ? target - entry : entry - target) : null;
  const rr = risk !== null && reward !== null && risk > 0 && reward > 0 ? reward / risk : null;
  return { risk, reward, rr };
}

/** How far a level is from the entry: rupees a share and percent. */
export const distance = (entry: number, level: number): { rs: number; pct: number } => ({ rs: Math.abs(level - entry), pct: entry > 0 ? (Math.abs(level - entry) / entry) * 100 : 0 });

/** A level `pct` percent from the entry, on the side `away` (below for a buy's stop), on the tick. */
export function levelAt(entry: number, pct: number, below: boolean, tick = 0.05): number {
  const raw = entry * (1 + ((below ? -1 : 1) * pct) / 100);
  return onTick(raw, tick, below ? 'down' : 'up');
}

/**
 * Shares so that the stop loses `riskPct` of capital, capped at
 * `maxNotionalPct` of capital — Trade Plan's settings — or at a rupee risk
 * typed in the ticket. Zero when the stop is on the wrong side.
 */
export function qtyForRisk(o: { side: Side; entry: number | null; stop: number | null; capital: number; riskRs: number; maxNotionalPct?: number }): { qty: number; capped: boolean } {
  const per = o.entry !== null && o.stop !== null ? (o.side === 'buy' ? o.entry - o.stop : o.stop - o.entry) : 0;
  if (!(per > 0) || !(o.riskRs > 0) || o.entry === null) return { qty: 0, capped: false };
  const byRisk = Math.floor(o.riskRs / per + 1e-9);
  const byNotional = o.maxNotionalPct && o.capital > 0 ? Math.floor((o.capital * o.maxNotionalPct) / 100 / o.entry) : Number.POSITIVE_INFINITY;
  return { qty: Math.max(0, Math.min(byRisk, byNotional)), capped: byNotional < byRisk };
}

/** The margin an order blocks: its value over the product's leverage (paper: intraday 5×, MTF the list's or 4×, delivery 1×). */
export function marginOf(product: Product, notional: number, mtfLeverage: number | null = null, misLeverage = 5): number {
  const lev = product === 'intraday' ? misLeverage : product === 'mtf' ? (mtfLeverage ?? 4) : 1;
  return notional / Math.max(1, lev);
}

/**
 * One order's charges, estimated as the trade journal does (bins/server
 * journal/auto/charges.rs, docs/phase-d/design.md #10): brokerage 0.03%
 * capped at ₹20, STT (intraday 0.025% on a sell; delivery 0.1% both sides),
 * NSE 0.00297%, SEBI ₹10 a crore, GST 18% on brokerage + exchange + SEBI,
 * stamp duty on a buy (intraday 0.003%, delivery 0.015%). MTF as delivery.
 */
export function chargesOf(side: Side, product: Product, qty: number, price: number): { total: number; brokerage: number; stt: number; exchange: number; sebi: number; gst: number; stamp: number } {
  const value = Math.max(0, qty * price);
  const delivery = product !== 'intraday';
  const brokerage = value > 0 ? Math.min(20, value * 0.0003) : 0;
  const stt = delivery ? value * 0.001 : side === 'sell' ? value * 0.00025 : 0;
  const exchange = value * 0.0000297;
  const sebi = (value / 1e7) * 10;
  const gst = (brokerage + exchange + sebi) * 0.18;
  const stamp = side === 'buy' ? value * (delivery ? 0.00015 : 0.00003) : 0;
  const r2 = (v: number) => Math.round(v * 100) / 100;
  return { total: r2(brokerage + stt + exchange + sebi + gst + stamp), brokerage: r2(brokerage), stt: r2(stt), exchange: r2(exchange), sebi: r2(sebi), gst: r2(gst), stamp: r2(stamp) };
}

// ---------------------------------------------------------------- the ticket and the chart

/** What the ticket holds while open; `null` is an empty field. */
export interface TicketState {
  broker: BrokerId;
  side: Side;
  type: OrderType;
  price: number | null;
  trigger: number | null;
  qty: number | null;
  product: Product;
  validity: Validity;
  disclosedQty: number | null;
  amo: boolean;
  stopOn: boolean;
  stopLoss: number | null;
  targetOn: boolean;
  target: number | null;
  tag: string;
  extras: { dhan: DhanExtras; kite: KiteExtras };
}

/** A line the chart draws for the open ticket; a drag sets `field`. */
export type LineField = 'price' | 'trigger' | 'stopLoss' | 'target';
export interface TicketLine {
  field: LineField;
  price: number;
  label: string;
  tone: 'buy' | 'sell' | 'sl' | 'tp';
}

const fixed = (v: number) => v.toLocaleString('en-IN', { minimumFractionDigits: 2, maximumFractionDigits: 2 });

/** The ticket's lines on the chart: the entry (limit and/or trigger), the stop-loss and the target, each with what it means. */
export function ticketLines(t: TicketState, last: number | null): TicketLine[] {
  const out: TicketLine[] = [];
  const side = t.side === 'buy' ? 'Buy' : 'Sell';
  const qty = t.qty ?? 0;
  const tone = t.side === 'buy' ? ('buy' as const) : ('sell' as const);
  if (needsTrigger(t.type) && positive(t.trigger)) out.push({ field: 'trigger', price: t.trigger, label: `${side} ${t.type === 'stop' ? 'stop' : 'stop-limit trigger'} ${qty}`, tone });
  if (needsPrice(t.type) && positive(t.price)) out.push({ field: 'price', price: t.price, label: `${side} ${t.type === 'limit' ? 'limit' : 'stop-limit price'} ${qty}`, tone });
  const entry = entryOf(t, last);
  if (t.stopOn && positive(t.stopLoss)) {
    const loss = entry !== null ? Math.abs(entry - t.stopLoss) * qty : null;
    out.push({ field: 'stopLoss', price: t.stopLoss, label: `Stop-loss${loss !== null ? ` −₹${fixed(loss)}` : ''}`, tone: 'sl' });
  }
  if (t.targetOn && positive(t.target)) {
    const gain = entry !== null ? Math.abs(t.target - entry) * qty : null;
    out.push({ field: 'target', price: t.target, label: `Target${gain !== null ? ` +₹${fixed(gain)}` : ''}`, tone: 'tp' });
  }
  return out;
}

/**
 * A line dragged to `price`: its field takes it, on the tick. Moving the entry
 * (the limit, or a stop's trigger) carries the stop-loss and the target with
 * it, so the bracket keeps its distances — as TradingView's order lines do.
 */
export function withLine(t: TicketState, field: LineField, price: number, tick = 0.05): TicketState {
  const p = onTick(price, tick);
  if (!(p > 0)) return t;
  const entryField: LineField = t.type === 'stop' || (t.type === 'stopLimit' && field === 'trigger') ? 'trigger' : 'price';
  const next = { ...t, [field]: p };
  if (field === entryField) {
    const from = t[entryField];
    if (positive(from)) {
      const d = p - from;
      if (t.stopOn && positive(t.stopLoss)) next.stopLoss = onTick(t.stopLoss + d, tick);
      if (t.targetOn && positive(t.target)) next.target = onTick(t.target + d, tick);
      // A stop-limit's price moves with its trigger.
      if (t.type === 'stopLimit' && field === 'trigger' && positive(t.price)) next.price = onTick(t.price + d, tick);
    }
  }
  return next;
}

/**
 * Another order type picked: its price fields filled where empty — a stop's
 * trigger half a percent beyond the last price (above for a buy, below for a
 * sell, where a stop must be), a stop-limit's limit a tenth of a percent past
 * its trigger, a limit at the trigger it had or the last price.
 */
export function withType(t: TicketState, type: OrderType, last: number | null, tick = 0.05): TicketState {
  if (t.type === type) return t;
  const buy = t.side === 'buy';
  const ref = positive(last) ? last : (t.price ?? t.trigger);
  const next: TicketState = { ...t, type };
  if (needsTrigger(type) && !needsTrigger(t.type) && positive(ref)) next.trigger = onTick(ref * (buy ? 1.005 : 0.995), tick, buy ? 'up' : 'down');
  if (type === 'stopLimit' && positive(next.trigger)) next.price = onTick(next.trigger * (buy ? 1.001 : 0.999), tick, buy ? 'up' : 'down');
  if (type === 'limit' && !positive(next.price)) next.price = positive(t.trigger) ? t.trigger : positive(ref) ? onTick(ref, tick) : null;
  if (needsTrigger(type) && t.validity === 'ioc') next.validity = 'day';
  return next;
}

/** The ticket as an order, for the checks and `toPaper`. */
export function orderOf(t: TicketState, instrument: Instrument): TicketOrder {
  const o: TicketOrder = { broker: t.broker, instrument, side: t.side, qty: t.qty ?? 0, product: t.product, type: t.type, validity: t.validity, amo: t.amo, extras: {} };
  if (needsPrice(t.type) && t.price !== null) o.price = t.price;
  if (needsTrigger(t.type) && t.trigger !== null) o.trigger = t.trigger;
  if (t.disclosedQty) o.disclosedQty = t.disclosedQty;
  if (t.tag) o.tag = t.tag;
  const bracket: Bracket = {};
  if (t.stopOn && t.stopLoss !== null) bracket.stopLoss = t.stopLoss;
  if (t.targetOn && t.target !== null) bracket.target = t.target;
  if (bracket.stopLoss !== undefined || bracket.target !== undefined) o.bracket = bracket;
  if (t.broker === 'dhan' && Object.keys(t.extras.dhan).length) o.extras.dhan = t.extras.dhan;
  if (t.broker === 'zerodha' && Object.keys(t.extras.kite).length) o.extras.kite = t.extras.kite;
  return o;
}

/** What opens the ticket: a side, and from the chart's menu a type and a price. */
export interface TicketSeed {
  side: Side;
  type?: OrderType;
  price?: number;
}

/**
 * A fresh ticket. A buy defaults to Intraday with a stop-loss the rules' way
 * (`stopPct` under the entry) — the paper rules need one — and a target at
 * twice that distance; a sell (closing what is held) to Delivery with no bracket.
 */
export function freshTicket(seed: TicketSeed, last: number | null, tick = 0.05, stopPct = 1, now = Date.now()): TicketState {
  const type = seed.type ?? 'limit';
  const at = positive(seed.price) ? onTick(seed.price, tick) : positive(last) ? onTick(last, tick) : null;
  const buy = seed.side === 'buy';
  const entry = at;
  const t: TicketState = {
    broker: 'paper',
    side: seed.side,
    type,
    price: needsPrice(type) ? at : null,
    trigger: needsTrigger(type) ? at : null,
    qty: null,
    product: buy ? 'intraday' : 'delivery',
    validity: 'day',
    disclosedQty: null,
    amo: false,
    stopOn: buy,
    stopLoss: buy && entry !== null ? levelAt(entry, stopPct, true, tick) : null,
    targetOn: buy,
    target: buy && entry !== null ? levelAt(entry, stopPct * 2, false, tick) : null,
    tag: newTag(now),
    extras: { dhan: {}, kite: {} },
  };
  // A stop-limit buys a little above its trigger.
  if (type === 'stopLimit' && at !== null) t.price = onTick(at * (buy ? 1.001 : 0.999), tick, buy ? 'up' : 'down');
  return t;
}

/** The confirmation's words: what will be placed, in one sentence. */
export function summary(t: TicketState, symbol: string, last: number | null): string {
  const at = t.type === 'market' ? `at market${positive(last) ? ` (≈ ₹${fixed(last)})` : ''}` : t.type === 'limit' ? `limit ₹${fixed(t.price ?? 0)}` : t.type === 'stop' ? `stop at ₹${fixed(t.trigger ?? 0)}` : `stop-limit: trigger ₹${fixed(t.trigger ?? 0)}, limit ₹${fixed(t.price ?? 0)}`;
  const product = { intraday: 'Intraday', delivery: 'Delivery', mtf: 'MTF' }[t.product];
  const parts = [`${t.side === 'buy' ? 'Buy' : 'Sell'} ${t.qty ?? 0} ${symbol} ${at} · ${product}${t.validity === 'ioc' ? ' · IOC' : ''}`];
  if (t.stopOn && positive(t.stopLoss)) parts.push(`stop-loss ₹${fixed(t.stopLoss)}`);
  if (t.targetOn && positive(t.target)) parts.push(`target ₹${fixed(t.target)}`);
  return parts.join(' · ');
}

// ---------------------------------------------------------------- paper orders and positions on the chart

const signed = (v: number): string => `${v >= 0 ? '+' : '−'}₹${fixed(Math.abs(v))}`;

/**
 * A ladder of independent rungs (docs/design/entries.md), calm: each waiting
 * rung dashed at its price (its × cancels that rung alone, a drag moves it);
 * each filled rung dotted with ✓ at its buy, and its own stop (and target) as
 * a short line from its fill, named only by its rung, the figures in its tip.
 * One summary on the top line: `Ladder 4/10 filled · 3 stops working`, each
 * rung in its tip. Rung positions of a ladder no longer listed (an MTF one
 * held overnight) are drawn the same way.
 */
function independentLines(market: string, orders: readonly WorkingOrder[], positions: readonly Position[], ladders: readonly LadderEntry[]): BookLine[] {
  const out: BookLine[] = [];
  const rungPos = positions.filter((p) => p.market === market && p.status === 'open' && p.ladderId);
  const ids = [...new Set([...ladders.filter((l) => l.independent).map((l) => l.id), ...rungPos.map((p) => p.ladderId!)])];
  for (const id of ids) {
    const l = ladders.find((x) => x.id === id);
    const filled = rungPos.filter((p) => p.ladderId === id).sort((a, b) => (a.rung ?? 0) - (b.rung ?? 0));
    const waiting = orders.filter((o) => o.market === market && o.ladderId === id).sort((a, b) => (a.rung ?? 0) - (b.rung ?? 0));
    if (!filled.length && !waiting.length) continue;
    const total = l?.rungs.length ?? filled.length + waiting.length;
    const done = l ? l.rungs.filter((r) => r.status === 'filled').length : filled.length;
    const stops = l?.stopsWorking ?? filled.length;
    const summary = `Ladder ${done}/${total} filled · ${stops} stop${stops === 1 ? '' : 's'} working`;
    const one = (p: Position) => `L${p.rung} ${p.qty} @ ${fixed(p.entry)} · stop ${fixed(p.stop)}${positive(p.target) ? ` · target ${fixed(p.target)}` : ''} · ${signed(p.pnl)}`;
    const tip = filled.map(one).join('\n');
    // Named on the summary line only: the rungs are often a few pixels apart; every rung's figures are in its tip.
    filled.forEach((p, i) => {
      const what = `L${p.rung} ✓ ${p.qty} · ${signed(p.pnl)}`;
      out.push({ price: p.entry, label: i === 0 ? `${summary} · ${what}` : '', tone: p.pnl >= 0 ? 'pos-up' : 'pos-down', dash: 'dotted', act: null, tip: i === 0 ? tip : one(p) });
      const loss = (p.stop - p.entry) * p.qty;
      if (positive(p.stop)) out.push({ price: p.stop, label: `L${p.rung}`, tone: 'sl', dash: 'dashed', from: p.opened, act: { kind: 'stop', positionId: p.id }, tip: `Leg ${p.rung}’s stop ₹${fixed(p.stop)} · ${p.qty} shares · ${signed(loss)}. Drag to move it.` });
      if (positive(p.target)) out.push({ price: p.target, label: `L${p.rung}`, tone: 'tp', dash: 'dashed', from: p.opened, act: { kind: 'target', positionId: p.id }, tip: `Leg ${p.rung}’s target ₹${fixed(p.target)} · ${p.qty} shares · ${signed((p.target - p.entry) * p.qty)}` });
    });
    waiting.forEach((o, i) => {
      if (!positive(o.price)) return;
      const what = `L${o.rung} · buy ${o.qty - o.filledQty}`;
      // The top waiting rung and the last named; those between, the line and its × alone.
      const label = !filled.length && i === 0 ? `${summary} · ${what}` : i === 0 || i === waiting.length - 1 ? what : '';
      out.push({ price: o.price, label, tone: 'buy', dash: 'dashed', act: { kind: 'order', id: o.id, field: 'price', cancel: true }, tip: `Leg ${o.rung} · buy ${o.qty - o.filledQty} at ₹${fixed(o.price)}` });
    });
  }
  return out;
}

/** A line of what is working at the paper broker, as the chart draws it; a drag or the × acts on `act`. */
export interface BookLine {
  price: number;
  label: string;
  tone: 'buy' | 'sell' | 'sl' | 'tp' | 'pos-up' | 'pos-down';
  dash: 'solid' | 'dashed' | 'dotted';
  /** More than the label holds, shown when the line is pointed at (a ladder's stop orders, rung by rung). */
  tip?: string;
  /** A short line from this time on (an independent ladder rung's stop or target, from its fill), not across the chart. */
  from?: number;
  act:
    | { kind: 'order'; id: string; field: 'price' | 'trigger'; cancel: boolean }
    | { kind: 'stop'; positionId: string }
    | { kind: 'target'; positionId: string }
    | { kind: 'entryTarget'; positionId: string }
    // A breakout or a ladder: its × cancels it (a ladder's unfilled rungs); a rung's drag moves that rung's order.
    | { kind: 'entry'; id: string; orderId: string | null; field: 'price' | 'trigger' }
    | null;
}

const KIND_WORD: Record<OrderKind, string> = { limit: 'limit', market: 'market', sl: 'stop-limit', slm: 'stop' };

/** A ladder position's working stop orders (one per filled rung). */
const rungStops = (p: Position) => (p.stops ?? []).filter((s) => s.status === 'open' && s.qty > 0);

/** A ladder's one stop line says how many orders it is: ` · 3 orders`; nothing for any other position. */
const ordersWord = (p: Position): string => {
  const n = rungStops(p).length;
  return p.stops ? ` · ${n} order${n === 1 ? '' : 's'}` : '';
};

/** The stop line's tip: each rung's order and shares. */
const rungTip = (p: Position): { tip?: string } => {
  const live = rungStops(p);
  return live.length ? { tip: `Each filled leg has its own stop order, all at ₹${fixed(p.stop)}: ${live.map((s) => `leg ${s.rung} · ${s.qty} shares`).join(', ')}` } : {};
};

/**
 * A market's paper orders and open positions as lines: each working order at
 * its price (or trigger) with its side, qty and type, cancellable (a managed
 * position's stop is moved, not cancelled); a managed entry's stop and target;
 * each open position at its average with its P&L, its stop and its target.
 */
export function bookLines(market: string, orders: readonly WorkingOrder[], positions: readonly Position[], entries: { breakouts: readonly BreakoutEntry[]; ladders: readonly LadderEntry[] } = { breakouts: [], ladders: [] }): BookLine[] {
  const out: BookLine[] = [];
  const ladders = entries.ladders.filter((l) => l.market === market);
  const held = (id: string) => positions.some((p) => p.id === id && p.status === 'open');
  out.push(...independentLines(market, orders, positions, ladders));
  const own = new Set(ladders.filter((l) => l.independent).map((l) => l.id));
  for (const o of orders.filter((x) => x.market === market && x.ladderId && !own.has(x.ladderId))) {
    // A ladder's working rung: dashed, its × the ladder's; its stop is drawn once, below.
    const l = ladders.find((x) => x.id === o.ladderId);
    if (!positive(o.price)) continue;
    out.push({ price: o.price, label: `Leg ${o.rung}${l ? `/${l.rungs.length}` : ''} · buy ${o.qty - o.filledQty} · paper`, tone: 'buy', dash: 'dashed', act: { kind: 'entry', id: o.ladderId!, orderId: o.id, field: 'price' } });
  }
  for (const l of ladders.filter((x) => x.working && !x.independent)) {
    for (const r of l.rungs.filter((x) => x.status === 'filled')) out.push({ price: r.fillPrice ?? r.price, label: `Leg ${r.n}/${l.rungs.length} ✓ ${r.qty} bought`, tone: 'buy', dash: 'dotted', act: null });
    // No position yet: one stop line for the ladder, which only ever covers filled shares.
    if (!held(l.id) && positive(l.stop)) out.push({ price: l.stop, label: `Stop-loss · on the shares filled (${l.filledQty} of ${l.plannedQty})`, tone: 'sl', dash: 'dotted', act: null });
  }
  for (const b of entries.breakouts.filter((x) => x.market === market && x.status === 'armed')) {
    out.push({ price: b.level, label: `Breakout ↑ buy ${b.qty} · ${b.on === 'close5m' ? 'on a 5-min close above' : 'placed at the open'} · paper`, tone: 'buy', dash: 'dashed', act: { kind: 'entry', id: b.id, orderId: null, field: 'price' } });
    if (positive(b.stop)) out.push({ price: b.stop, label: `Stop-loss ${b.qty} (after the fill)`, tone: 'sl', dash: 'dotted', act: null });
  }
  for (const o of orders.filter((x) => x.market === market && !x.ladderId)) {
    const at = o.kind === 'slm' || (o.kind === 'sl' && o.role === 'stop') ? o.trigger : (o.price ?? o.trigger);
    if (!positive(at)) continue;
    const left = o.qty - o.filledQty;
    if (o.role === 'stop') continue; // drawn with its position, as the position's stop
    if (o.role === 'partial' || o.role === 'exit') {
      out.push({ price: at, label: `${o.role === 'exit' ? 'Exit' : 'Partial'} sell ${left}`, tone: 'sell', dash: 'dotted', act: null });
      continue;
    }
    const field = o.kind === 'slm' || (o.kind === 'sl' && o.breakoutId) ? 'trigger' : 'price';
    if (o.breakoutId) {
      // A breakout working: at its level (the trigger), with the limit it may pay.
      const lvl = o.kind === 'sl' && positive(o.trigger) ? o.trigger : at;
      out.push({ price: lvl, label: `Breakout buy ${left}${o.kind === 'sl' ? ` · ${fixed(lvl)} → ${fixed(o.price ?? lvl)}` : ' · limit'} · paper`, tone: 'buy', dash: 'dashed', act: { kind: 'order', id: o.id, field, cancel: true } });
    } else {
      out.push({ price: at, label: `${o.side === 'buy' ? 'Buy' : 'Sell'} ${KIND_WORD[o.kind]} ${left}${o.product === 'cnc' ? ' · CNC' : o.product === 'mtf' ? ' · MTF' : ''} · paper`, tone: o.side, dash: 'dashed', act: { kind: 'order', id: o.id, field, cancel: true } });
    }
    if (o.role === 'entry' && o.positionId) {
      if (positive(o.stop)) out.push({ price: o.stop, label: `Stop-loss ${left} (after the fill)`, tone: 'sl', dash: 'dotted', act: null });
      if (positive(o.target)) out.push({ price: o.target, label: `Target ${left} (after the fill)`, tone: 'tp', dash: 'dotted', act: { kind: 'entryTarget', positionId: o.positionId } });
    }
  }
  for (const p of positions.filter((x) => x.market === market && x.status === 'open' && !x.ladderId)) {
    const pnl = p.pnl;
    out.push({ price: p.entry, label: `Long ${p.qty} @ ${fixed(p.entry)} · ${pnl >= 0 ? '+' : '−'}₹${fixed(Math.abs(pnl))}${p.rMultiple !== null ? ` (${p.rMultiple >= 0 ? '+' : ''}${p.rMultiple.toFixed(2)}R)` : ''} · paper`, tone: pnl >= 0 ? 'pos-up' : 'pos-down', dash: 'solid', act: null });
    const plan = p.exitPlan;
    if (plan) {
      // An exit plan's targets: each with its share and state; the stop on what they leave, named a trail once it trails.
      for (const t of plan.targets) {
        if (t.status === 'dropped' || !positive(t.price)) continue;
        const what = t.status === 'done' ? `${t.filledQty} sold ✓` : t.status === 'working' ? `selling ${t.workingQty}` : `${t.remainingQty} left · +₹${fixed(Math.max(0, t.rewardRs))}`;
        out.push({ price: t.price, label: `TP${t.target} ${Math.round(t.pct)}% · ${what}`, tone: 'tp', dash: t.status === 'done' ? 'dotted' : 'dashed', act: null });
      }
      if (positive(p.stop)) {
        const pl = (p.stop - p.entry) * plan.stopQty;
        out.push({ price: p.stop, label: `${plan.trailActive || p.trailing ? 'Trail stop' : 'Stop'} ${plan.stopQty}${ordersWord(p)} · ${pl >= 0 ? '+' : '−'}₹${fixed(Math.abs(pl))}`, tone: 'sl', dash: 'dashed', act: { kind: 'stop', positionId: p.id }, ...rungTip(p) });
      }
      continue;
    }
    // A stop raised over the entry locks a gain: signed, not a loss of ₹0.
    if (positive(p.stop)) out.push({ price: p.stop, label: `Stop ${p.qty}${ordersWord(p)} · ${signed((p.stop - p.entry) * p.qty)}`, tone: 'sl', dash: 'dashed', act: { kind: 'stop', positionId: p.id }, ...rungTip(p) });
    if (positive(p.target)) out.push({ price: p.target, label: `Target ${p.qty} · +₹${fixed(Math.max(0, (p.target - p.entry) * p.qty))}`, tone: 'tp', dash: 'dashed', act: { kind: 'target', positionId: p.id } });
  }
  return out;
}
