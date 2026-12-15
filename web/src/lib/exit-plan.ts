/**
 * Exit plans (docs/design/exit-plans.md): the request `POST /api/trade/orders`
 * takes as `exitPlan`, the plan state `GET /api/trade/positions` answers on a
 * planned position, and the small sums a ticket needs to draw a line per
 * target with its reward. Types and pure functions only: no UI, no fetch.
 * The server sizes and checks the plan again on the fill; `splitShares` here
 * is the same rule for a preview.
 */

export type ExitPreset = 'allAtTarget' | 'rulebook' | 'thirds' | 'custom';
export type TrailKind = 'pct' | 'points' | 'atr' | 'emaAtr';

/** One target: exactly one of `price`, `r` or `movePct`, and `pct` of the position. */
export interface TargetSpec {
  price?: number;
  r?: number;
  movePct?: number;
  pct: number;
}

export interface TrailSpec {
  kind: TrailKind;
  /** The percent, the rupees, or the ATR multiple. */
  value: number;
  /** EMA length for `emaAtr` (the settings' trailEma when absent). */
  ema?: number;
  activation?: number;
  afterFirstTarget?: boolean;
}

export interface ExitPlanSpec {
  preset?: ExitPreset;
  /** `allAtTarget`'s price. */
  target?: number;
  targets?: TargetSpec[];
  breakevenAfterTp1?: boolean;
  trail?: TrailSpec;
  /** `at` is "HH:MM" IST; `bars` counts completed 5-minute bars. */
  timeExit?: { at?: string; bars?: number };
}

export interface PlanTargetState {
  target: number;
  /** The targets asked that it is (more than one when merged). */
  of: number[];
  pct: number;
  price: number;
  qty: number;
  filledQty: number;
  workingQty: number;
  remainingQty: number;
  status: 'waiting' | 'working' | 'done' | 'dropped';
  rewardRs: number;
}

/** `exitPlan` on a position (and on the order's answer). */
export interface ExitPlanState {
  preset: ExitPreset | null;
  dir: 'long' | 'short';
  targets: PlanTargetState[];
  heldQty: number;
  /** Shares no target takes: on the stop, and on the trail when there is one. */
  trailQty: number;
  stop: number;
  stopQty: number;
  breakevenAfterTp1: boolean;
  trail: TrailSpec | null;
  trailActive: boolean;
  trailLevel: number | null;
  timeExit: { at?: string; bars?: number } | null;
  deadline: number | null;
  barsSeen: number;
  warnings: string[];
}

export interface PresetInfo {
  id: ExitPreset;
  name: string;
  about: string;
  default: boolean;
  spec: ExitPlanSpec;
}

const ceilTick = (x: number, tick: number) => (tick > 0 ? Math.round(Math.ceil(x / tick - 1e-7) * tick * 1e6) / 1e6 : x);
const floorTick = (x: number, tick: number) => (tick > 0 ? Math.round(Math.floor(x / tick + 1e-7) * tick * 1e6) / 1e6 : x);

/** A target's price as the server resolves it: R from |entry − stop|, on the tick away from the entry. */
export function targetPrice(t: TargetSpec, entry: number, stop: number, tick: number, long = true): number {
  const sign = long ? 1 : -1;
  const raw = t.price ?? (t.r !== undefined ? entry + sign * t.r * Math.abs(entry - stop) : entry + (sign * entry * (t.movePct ?? 0)) / 100);
  return long ? ceilTick(raw, tick) : floorTick(raw, tick);
}

/** Rupees a target makes from the entry for its shares (a short's below the entry). */
export function reward(entry: number, price: number, qty: number, long = true): number {
  return Math.round((long ? price - entry : entry - price) * qty * 100) / 100;
}

/**
 * Whole lots per target, as the server splits them: each at least one lot,
 * later targets merged into earlier ones when there are too few, and with
 * targets at 100% the last takes the rounding. `lots` per entry, `of` the
 * (0-based) targets it is.
 */
export function splitShares(qty: number, pcts: number[], lot = 1): { of: number[]; pct: number; qty: number }[] {
  const lots = Math.floor(qty / Math.max(1, lot));
  if (lots <= 0 || pcts.length === 0) return [];
  const groups = pcts.map((p, i) => ({ of: [i], pct: p }));
  for (;;) {
    const total = groups.reduce((a, g) => a + g.pct, 0);
    const n = groups.map((g) => Math.max(1, Math.floor((lots * g.pct) / 100 + 1e-6)));
    let fits: boolean;
    if (total >= 100 - 1e-6) {
      const last = lots - n.slice(0, -1).reduce((a, b) => a + b, 0);
      fits = last >= 1;
      if (fits) n[n.length - 1] = last;
    } else fits = n.reduce((a, b) => a + b, 0) <= lots;
    if (fits || groups.length === 1) {
      if (!fits) n[n.length - 1] = lots;
      return groups.map((g, i) => ({ of: g.of, pct: g.pct, qty: (n[i] ?? 1) * Math.max(1, lot) }));
    }
    const g = groups.pop()!;
    const into = groups[groups.length - 1]!;
    into.of.push(...g.of);
    into.pct += g.pct;
  }
}

/** The plain-English problem with targets' shares, or null (the server's words). */
export function sharesProblem(targets: TargetSpec[]): string | null {
  const total = targets.reduce((a, t) => a + t.pct, 0);
  if (total > 100 + 1e-6) return `Targets add up to ${Math.round(total * 100) / 100}% — max 100%`;
  return null;
}
