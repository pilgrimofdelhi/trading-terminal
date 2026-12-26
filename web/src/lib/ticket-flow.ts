/**
 * How the chart's order ticket behaves (docs/design/order-ticket.md), apart
 * from how it looks: the order of its fields, what it fills in, how it sizes,
 * which field each problem belongs to, and what a key does. Pure, tested
 * without a page (`ticket-flow.test.ts`); loaded with the ticket only.
 *
 * The decisions run as a trader makes them: side → type → entry → stop →
 * quantity (from the risk) → target → review → place.
 */
import { riskShares } from './regime-qty';
import { CAPS, freshTicket, levelAt, onTick, type OrderType, type Side, type TicketSeed, type TicketState } from './order-model';

// ---------------------------------------------------------------- fields

/** The ticket's fields, top to bottom: the order a problem is shown and focused in. */
export type Field = 'side' | 'product' | 'validity' | 'type' | 'trigger' | 'price' | 'stopLoss' | 'qty' | 'target' | 'advanced' | 'general';
export const FIELD_ORDER: readonly Field[] = ['side', 'product', 'validity', 'type', 'trigger', 'price', 'stopLoss', 'qty', 'target', 'advanced', 'general'];

/** The field a problem of `orderProblems` belongs to, so it is shown under it. */
export function problemField(p: string): Field {
  if (/delivery buy|MTF list|that product/i.test(p)) return 'product';
  if (/^IOC/.test(p)) return 'validity';
  if (/disclosed|after-market|^the tag/i.test(p)) return 'advanced';
  if (/^quantity/i.test(p)) return 'qty';
  if (/stop-loss|’s stop\b|^The stop must|its stop \(/i.test(p)) return 'stopLoss';
  // A ladder's shares per rung, under the size.
  if (/shares per leg|needs its shares|whole lots of|legs’ shares/i.test(p)) return 'qty';
  if (/target/i.test(p)) return 'target';
  if (/^trigger|trigger price|stop triggers/i.test(p)) return 'trigger';
  // A breakout's level and buffer, a ladder's ends and rungs: the entry's rows.
  if (/level|buffer|ladder|legs?\b/i.test(p)) return 'price';
  if (/^price|limit price|stop-limit’s price/i.test(p)) return 'price';
  return 'general';
}

/** Problems by field, in `FIELD_ORDER`; the first field with one is the one to focus. */
export function problemsByField(problems: readonly string[]): { by: Partial<Record<Field, string[]>>; first: Field | null } {
  const by: Partial<Record<Field, string[]>> = {};
  for (const p of problems) (by[problemField(p)] ??= []).push(p);
  return { by, first: FIELD_ORDER.find((f) => by[f]?.length) ?? null };
}

// ---------------------------------------------------------------- the stop the rules want

export type StopBy = 'pct' | 'atr' | 'dayLow';
export const STOP_BY_WORDS: Record<StopBy, string> = { pct: 'closest stop %', atr: '× daily ATR', dayLow: 'today’s low' };

/**
 * The rulebook's stop (docs/trading-rulebook.md): the farthest from the entry
 * of `minStopPct`, `atrStopMult` × daily ATR and today's low (a buy's; a sell's
 * mirrors the first two), on the tick away from the entry — with which of the
 * three it is. As trade.ts `ruleStop` for a buy.
 */
export function ruleStopOf(side: Side, entry: number | null, s: { minStopPct: number; atrStopMult: number }, dayLow: number | null, atrDaily: number | null, tick = 0.05): { price: number; by: StopBy } | null {
  if (entry === null || !(entry > 0)) return null;
  const buy = side === 'buy';
  const dir = buy ? -1 : 1;
  let best = { at: entry * (1 + (dir * s.minStopPct) / 100), by: 'pct' as StopBy };
  const farther = (at: number) => (buy ? at < best.at - 1e-9 : at > best.at + 1e-9);
  if (atrDaily !== null && atrDaily > 0 && s.atrStopMult > 0) {
    const at = entry + dir * s.atrStopMult * atrDaily;
    if (farther(at)) best = { at, by: 'atr' };
  }
  if (buy && dayLow !== null && dayLow > 0 && dayLow < entry && farther(dayLow)) best = { at: dayLow, by: 'dayLow' };
  const price = onTick(best.at, tick, buy ? 'down' : 'up');
  return price > 0 ? { price, by: best.by } : null;
}

/** A target `r` times the stop's distance past the entry, on the tick. */
export function rTarget(side: Side, entry: number | null, stop: number | null, r: number, tick = 0.05): number | null {
  if (entry === null || stop === null) return null;
  const risk = side === 'buy' ? entry - stop : stop - entry;
  if (!(risk > 0) || !(r > 0)) return null;
  return onTick(side === 'buy' ? entry + r * risk : entry - r * risk, tick, side === 'buy' ? 'up' : 'down');
}

/** The R presets the target offers. */
export const R_PRESETS = [1.5, 2, 3] as const;

/**
 * The ticket as it opens: `freshTicket`, with the rulebook's stop where the
 * rules and the stock's day are known (else the closest stop %), and the target
 * off — one click on a preset (2R, 3R) turns it on.
 */
export function openTicket(seed: TicketSeed, last: number | null, tick: number, rules: { minStopPct: number; atrStopMult: number } | null, day: { dayLow: number | null; atrDaily: number | null } | null, now = Date.now()): { t: TicketState; stopBy: StopBy | null } {
  const t = freshTicket(seed, last, tick, rules?.minStopPct ?? 1, now);
  t.targetOn = false;
  let stopBy: StopBy | null = null;
  if (t.side === 'buy') {
    const rs = ruleStopOf('buy', entryOfState(t, last), rules ?? { minStopPct: 1, atrStopMult: 0 }, day?.dayLow ?? null, day?.atrDaily ?? null, tick);
    if (rs) {
      t.stopLoss = rs.price;
      stopBy = rs.by;
      t.target = rTarget('buy', entryOfState(t, last), rs.price, 2, tick);
    }
  }
  return { t, stopBy };
}

const entryOfState = (t: { type: OrderType; price: number | null; trigger: number | null }, last: number | null): number | null => {
  const v = t.type === 'market' ? last : t.type === 'stop' ? t.trigger : t.price;
  return v !== null && v > 0 ? v : null;
};

// ---------------------------------------------------------------- size

/** What the size box holds: percent of capital at risk, rupees at risk, or shares. */
export type SizeUnit = 'pct' | 'rs' | 'qty';

/**
 * Shares for what the size box holds, and the rupees they risk at the stop (capped by the largest position). Sized by
 * risk with a regime `multiplier` (the switch on, one in force): the risk's shares scaled first, then the cap, as the
 * server sizes (lib/regime-qty `riskShares`); `full` is the shares without the regime.
 */
export function sizeOf(unit: SizeUnit, value: number | null, o: { side: Side; entry: number | null; stop: number | null; capital: number; maxNotionalPct?: number; multiplier?: number | null }): { qty: number; riskRs: number | null; capped: boolean; full: number } {
  const per = o.entry !== null && o.stop !== null ? (o.side === 'buy' ? o.entry - o.stop : o.stop - o.entry) : null;
  const riskOf = (q: number) => (per !== null && per > 0 ? q * per : null);
  if (unit === 'qty') {
    const q = value !== null && value > 0 ? Math.round(value) : 0;
    return { qty: q, riskRs: riskOf(q), capped: false, full: q };
  }
  const budget = value === null || !(value > 0) ? 0 : unit === 'pct' ? (o.capital * value) / 100 : value;
  if (per === null || !(per > 0) || !(budget > 0) || o.entry === null) return { qty: 0, riskRs: null, capped: false, full: 0 };
  const maxNotional = o.maxNotionalPct && o.capital > 0 ? (o.capital * o.maxNotionalPct) / 100 : null;
  const z = riskShares(budget, per, o.entry, maxNotional, o.multiplier);
  return { qty: z.qty, riskRs: riskOf(z.qty), capped: z.capped, full: z.full };
}

/** The size box's step for − / + and ↑ / ↓. */
export const SIZE_STEP: Record<SizeUnit, number> = { pct: 0.05, rs: 100, qty: 1 };

// ---------------------------------------------------------------- typing and keys

/**
 * A stop's or a target's box read: a price (`1,512.30`), a percent from the
 * entry (`1.5%`), or, for a target, R multiples of the stop's distance (`2r`).
 */
export function parseLevel(text: string, o: { entry: number | null; below: boolean; tick: number; risk?: number | null }): number | null {
  const s = text.replace(/[,₹\s]/g, '').toLowerCase();
  if (!s) return null;
  const pct = /^(\d+(?:\.\d+)?)%$/.exec(s);
  if (pct) return o.entry !== null ? levelAt(o.entry, Number(pct[1]), o.below, o.tick) : null;
  const r = /^(\d+(?:\.\d+)?)r$/.exec(s);
  if (r) return o.entry !== null && o.risk && o.risk > 0 ? onTick(o.entry + (o.below ? -1 : 1) * Number(r[1]) * o.risk, o.tick, o.below ? 'down' : 'up') : null;
  const n = Number(s);
  return Number.isFinite(n) && n > 0 ? onTick(n, o.tick) : null;
}

/** − / + or ↑ / ↓ on a number: a tick for a price, one for a whole count, `by` of them (Shift: ten). */
export function stepValue(value: number | null, by: number, step: number, whole = false): number | null {
  const v = value ?? 0;
  if (whole) return Math.max(0, Math.round(v + by * step));
  const next = Math.round((v + by * step) / step) * step;
  const out = Math.round(next * 100) / 100;
  return out > 0 ? out : null;
}

export type Stage = 'edit' | 'review';

/**
 * The idempotency tag for the order reviewed (`key`: its body without the tag):
 * the first order keeps the ticket's tag, the same order again keeps its tag (a
 * double click or a retry places it once), an order changed in any way gets a
 * fresh one (else the server would answer the earlier order for it). `unsure`:
 * the last send had no answer (it may have been placed), so the next keeps its
 * tag whatever changed: placed, the server answers that one, never a second.
 */
export function reviewTag(prev: { key: string; tag: string } | null, key: string, current: string, fresh: () => string, unsure = false): { key: string; tag: string } {
  if (!prev) return { key, tag: current };
  if (unsure) return { key, tag: prev.tag };
  return prev.key === key ? prev : { key, tag: fresh() };
}
export type KeyAct = { do: 'review' } | { do: 'place' } | { do: 'back' } | { do: 'close' } | { do: 'step'; by: number } | null;

/**
 * What a key does in the ticket. Enter: review the order, then (again) place
 * it. Esc: back from the review, else close. ↑ / ↓ in a number box: a step
 * (Shift: ten). A button's own Enter and Space are its own.
 */
export function keyAction(k: { key: string; shift?: boolean; alt?: boolean; ctrl?: boolean; inButton?: boolean; numeric?: boolean }, stage: Stage): KeyAct {
  if (k.alt || k.ctrl) return null;
  if (k.key === 'Escape') return stage === 'review' ? { do: 'back' } : { do: 'close' };
  if (k.key === 'Enter') {
    if (k.inButton) return null;
    return stage === 'review' ? { do: 'place' } : { do: 'review' };
  }
  if (stage === 'edit' && k.numeric && (k.key === 'ArrowUp' || k.key === 'ArrowDown')) return { do: 'step', by: (k.key === 'ArrowUp' ? 1 : -1) * (k.shift ? 10 : 1) };
  return null;
}

// ---------------------------------------------------------------- where it floats

/**
 * A dragged ticket's top-left corner kept in the window: wholly across, and
 * its header and the first lines on screen down (`keep` px below its top).
 */
export function clampToWindow(p: { x: number; y: number }, width: number, keep: number, win: { width: number; height: number }): { x: number; y: number } {
  return { x: Math.round(Math.min(Math.max(0, p.x), Math.max(0, win.width - width))), y: Math.round(Math.min(Math.max(0, p.y), Math.max(0, win.height - keep))) };
}

// ---------------------------------------------------------------- words

const rupees = (v: number | null | undefined): string => (v == null || !Number.isFinite(v) ? '–' : `₹${v.toLocaleString('en-IN', { minimumFractionDigits: 2, maximumFractionDigits: 2 })}`);
export const TYPE_WORDS: Record<OrderType, string> = { market: 'Market', limit: 'Limit', stop: 'Stop', stopLimit: 'Stop-limit' };

/**
 * The place button's words: the whole order in a line, without the broker
 * (shown as a tag beside it) — `Buy 120 RELIANCE · ₹1,283.70 limit`.
 */
export function goLabel(t: Pick<TicketState, 'side' | 'qty' | 'type' | 'price' | 'trigger' | 'broker'>, symbol: string): string {
  const c = CAPS[t.broker];
  if (!c.enabled) return `${c.label}: live orders arrive in Phase E`;
  const at = t.type === 'market' ? 'market' : t.type === 'limit' ? `${rupees(t.price)} limit` : t.type === 'stop' ? `stop ${rupees(t.trigger)}` : `stop ${rupees(t.trigger)} → ${rupees(t.price)}`;
  return `${t.side === 'buy' ? 'Buy' : 'Sell'} ${t.qty ?? 0} ${symbol} · ${at}`;
}

/**
 * What the target earns: rupees for the whole quantity (the target exits all
 * of it) and the multiple of the stop's risk — null without a target, a
 * quantity, or a target on the right side of the entry.
 */
export function rewardOf(side: Side, entry: number | null, stop: number | null, target: number | null, qty: number | null): { rs: number; r: number | null } | null {
  if (entry === null || target === null || !qty || !(qty > 0)) return null;
  const per = side === 'buy' ? target - entry : entry - target;
  if (!(per > 0)) return null;
  const risk = stop === null ? null : side === 'buy' ? entry - stop : stop - entry;
  return { rs: per * qty, r: risk !== null && risk > 0 ? per / risk : null };
}

/** Product chips' short names, with the long ones in their tips. */
export const PRODUCT_CHIPS = [
  { id: 'intraday', label: 'MIS', tip: 'Intraday (MIS): squared off by the day’s square-off time' },
  { id: 'delivery', label: 'CNC', tip: 'Delivery (CNC): bought with full payment and held as shares' },
  { id: 'mtf', label: 'MTF', tip: 'Margin trading facility (MTF): held overnight, partly funded by the broker' },
] as const;
