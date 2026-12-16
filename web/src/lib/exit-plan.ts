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

// ---------------------------------------------------------------- the ticket's exit area

/** At most this many targets (the server's `MAX_TARGETS`). */
export const MAX_TARGETS = 6;

/** Where a target is, as typed: a price, an R multiple of the stop's distance, or a percent move. */
export type TargetAt = { kind: 'price' | 'r' | 'movePct'; value: number };
export interface DraftRow {
  at: TargetAt;
  pct: number;
}

/**
 * The ticket's exit, as the owner picks it. `allAtTarget` is the ticket's own
 * target (100% there, the target row's price); the others are the rows. A
 * trail, breakeven after the first target and a time exit are optional.
 */
export interface ExitDraft {
  preset: ExitPreset;
  rows: DraftRow[];
  breakeven: boolean;
  trail: TrailSpec | null;
  /** "HH:MM" IST: everything out then. */
  timeAt: string | null;
}

export const ALL_AT_TARGET: ExitDraft = { preset: 'allAtTarget', rows: [], breakeven: false, trail: null, timeAt: null };

/** The rulebook's trail (Trade Settings' 5-min EMA − k × ATR), after the first target. */
export const ruleTrail = (s: { trailEma?: number; trailAtrMult?: number } = {}): TrailSpec => ({ kind: 'emaAtr', value: s.trailAtrMult ?? 1, ema: s.trailEma ?? 24, afterFirstTarget: true });

/** The presets when the server's list is not there (an older server): the same figures as the settings' defaults. */
export function fallbackPresets(s: { partialAtPct?: number; partialFrac?: number; trailEma?: number; trailAtrMult?: number } = {}): PresetInfo[] {
  const trail = ruleTrail(s);
  const frac = (s.partialFrac ?? 0.5) * 100;
  return [
    { id: 'allAtTarget', name: 'All at target', about: 'Everything held sold at the ticket’s target; until then only the stop', default: true, spec: { preset: 'allAtTarget' } },
    { id: 'rulebook', name: 'Rulebook', about: `${frac}% at +${s.partialAtPct ?? 4}%, the stop to breakeven, the rest trails the 5-min ${trail.ema} EMA − ${trail.value}×ATR`, default: false, spec: { preset: 'rulebook', targets: [{ movePct: s.partialAtPct ?? 4, pct: frac }], breakevenAfterTp1: true, trail } },
    { id: 'thirds', name: 'Thirds', about: `⅓ at 1.5R, ⅓ at 3R, the stop to breakeven after the first, ⅓ trails the 5-min ${trail.ema} EMA − ${trail.value}×ATR`, default: false, spec: { preset: 'thirds', targets: [{ r: 1.5, pct: 100 / 3 }, { r: 3, pct: 100 / 3 }], breakevenAfterTp1: true, trail } },
    { id: 'custom', name: 'Custom', about: 'Your own targets, trail and time exit', default: false, spec: { preset: 'custom' } },
  ];
}

const atOf = (t: TargetSpec): TargetAt => (t.price !== undefined ? { kind: 'price', value: t.price } : t.r !== undefined ? { kind: 'r', value: t.r } : { kind: 'movePct', value: t.movePct ?? 0 });

/**
 * A preset picked: its rows, breakeven and trail from its spec (the server's,
 * figures from the settings). Custom starts from what is on the ticket: the
 * rows already there, or one target at the ticket's target (or 2R) for 50%.
 */
export function draftOfPreset(p: PresetInfo, from: ExitDraft, target: number | null): ExitDraft {
  if (p.id === 'allAtTarget') return { ...ALL_AT_TARGET, trail: from.trail && !from.trail.afterFirstTarget ? from.trail : null, timeAt: from.timeAt };
  if (p.id === 'custom') {
    const rows = from.rows.length ? from.rows : [{ at: target !== null ? { kind: 'price' as const, value: target } : { kind: 'r' as const, value: 2 }, pct: 50 }];
    return { ...from, preset: 'custom', rows };
  }
  return { preset: p.id, rows: (p.spec.targets ?? []).map((t) => ({ at: atOf(t), pct: t.pct })), breakeven: p.spec.breakevenAfterTp1 ?? false, trail: p.spec.trail ?? null, timeAt: from.timeAt };
}

/** Whether the draft is just the ticket's target: sent as `target`, no plan. */
export const isPlainTarget = (d: ExitDraft): boolean => d.preset === 'allAtTarget' && !d.trail && !d.timeAt;

const targetSpecOf = (r: DraftRow): TargetSpec => ({ [r.at.kind]: r.at.value, pct: r.pct });

/**
 * The order's `exitPlan`, or null for a plain target. All at target with a
 * trail or a time exit goes as `allAtTarget` beside the order's `target` (the
 * server runs it as one 100% target); the rest as their rows, which the server
 * takes over the preset's own.
 */
export function specOf(d: ExitDraft): ExitPlanSpec | null {
  if (isPlainTarget(d)) return null;
  const spec: ExitPlanSpec = { preset: d.preset };
  if (d.preset !== 'allAtTarget') {
    spec.targets = d.rows.map(targetSpecOf);
    spec.breakevenAfterTp1 = d.breakeven;
  }
  if (d.trail) spec.trail = { ...d.trail, afterFirstTarget: d.preset !== 'allAtTarget' && d.rows.length > 0 && d.trail.afterFirstTarget !== false };
  if (d.timeAt) spec.timeExit = { at: d.timeAt };
  return spec;
}

export interface Tranche {
  /** 1-based, as TP1, TP2… */
  n: number;
  /** The rows (0-based) it is: more than one when merged for too few shares. */
  of: number[];
  pct: number;
  price: number;
  qty: number;
  reward: number;
}

/**
 * The plan's targets on the ticket's figures, as the server sizes them: prices
 * from the entry and the stop, whole lots of `qty`, merged when too few
 * (`splitShares`). All at target is one tranche at `target`, 100%.
 */
export function tranchesOf(d: ExitDraft, o: { entry: number | null; stop: number | null; qty: number; target: number | null; tick: number; lot?: number }): Tranche[] {
  if (o.entry === null || !(o.qty > 0)) return [];
  const rows = d.preset === 'allAtTarget' ? (o.target !== null ? [{ at: { kind: 'price' as const, value: o.target }, pct: 100 }] : []) : d.rows;
  if (!rows.length) return [];
  const stop = o.stop ?? o.entry;
  const prices = rows.map((r) => targetPrice(targetSpecOf(r), o.entry!, stop, o.tick));
  return splitShares(o.qty, rows.map((r) => r.pct), o.lot ?? 1).map((g, i) => {
    const price = prices[g.of[0]!]!;
    return { n: i + 1, of: g.of, pct: g.pct, price, qty: g.qty, reward: reward(o.entry!, price, g.qty) };
  });
}

/** The trail in a few words: `EMA−ATR`, `2×ATR`, `1.5%`, `₹4`. */
export function trailWords(t: TrailSpec): string {
  if (t.kind === 'emaAtr') return t.value === 1 ? 'EMA−ATR' : `EMA−${t.value}×ATR`;
  if (t.kind === 'atr') return `${t.value}×ATR`;
  if (t.kind === 'pct') return `${t.value}%`;
  return `₹${t.value}`;
}

/** The problem with the draft before the server sees it, in its words; null when none. */
export function draftProblem(d: ExitDraft, o: { entry: number | null; stop: number | null; tick: number; intraday: boolean; squareOff?: string }): string | null {
  const fmt = (v: number) => v.toFixed(2);
  if (d.preset !== 'allAtTarget') {
    if (d.rows.length > MAX_TARGETS) return `At most ${MAX_TARGETS} targets (${d.rows.length} asked)`;
    for (const [i, r] of d.rows.entries()) {
      if (!(r.at.value > 0)) return `Target ${i + 1}'s price, R multiple or percent move must be above 0`;
      if (!(r.pct > 0 && r.pct <= 100)) return `Target ${i + 1}'s share must be more than 0% and at most 100%`;
    }
    const over = sharesProblem(d.rows.map(targetSpecOf));
    if (over) return over;
    if (o.entry !== null && o.stop !== null) {
      let prev: number | null = null;
      for (const [i, r] of d.rows.entries()) {
        const p = targetPrice(targetSpecOf(r), o.entry, o.stop, o.tick);
        if (p <= o.entry) return `Target ${i + 1} (${fmt(p)}) must be above the entry (${fmt(o.entry)}) for a buy`;
        if (prev !== null && p < prev) return `Targets must run in order away from the entry: target ${i + 1} (${fmt(p)}) comes before target ${i} (${fmt(prev)})`;
        prev = p;
      }
    }
  }
  if (d.trail) {
    if (!(d.trail.value > 0)) return 'The trail needs a value above 0';
    if (d.trail.kind === 'pct' && d.trail.value >= 100) return 'A percent trail must be under 100%';
  }
  if (d.timeAt) {
    const m = /^(\d{1,2}):(\d{2})$/.exec(d.timeAt);
    if (!m) return 'A time exit needs a time of day like 15:00';
    const so = /^(\d{1,2}):(\d{2})$/.exec(o.squareOff ?? '15:15');
    if (o.intraday && so && Number(m[1]) * 60 + Number(m[2]) >= Number(so[1]) * 60 + Number(so[2])) return `The time exit (${d.timeAt}) must be before the ${o.squareOff ?? '15:15'} square-off for an intraday position`;
    // MTF too sells in the session only (crates/engine exit_plan: nothing sells after the close).
    if (!o.intraday && Number(m[1]) * 60 + Number(m[2]) >= 15 * 60 + 30) return `The time exit (${d.timeAt}) must be before the 15:30 close: nothing sells after it`;
  }
  return null;
}

/**
 * The exit area's words. `line`: the one line it folds to ("2 targets + trail
 * EMA−ATR"); `hint`: who sells what ("Sells all 118 sh at target", "TP1 39 ·
 * TP2 39 · 40 sh trail"); `total`: rupees if every target is hit.
 */
export function exitWords(d: ExitDraft, tr: Tranche[], qty: number): { line: string; hint: string; total: number | null } {
  const total = tr.length ? Math.round(tr.reduce((a, t) => a + t.reward, 0) * 100) / 100 : null;
  const sold = tr.reduce((a, t) => a + t.qty, 0);
  const rest = Math.max(0, qty - sold);
  const extra = [...(d.trail ? [`trail ${trailWords(d.trail)}`] : []), ...(d.timeAt ? [`out ${d.timeAt}`] : [])];
  if (d.preset === 'allAtTarget') {
    const hint = qty > 0 ? `Sells all ${qty.toLocaleString('en-IN')} sh at target` : 'Sells the whole position at target';
    return { line: ['All at target', ...extra].join(' · '), hint, total };
  }
  const n = d.rows.length;
  // The time exit goes with who sells what, so the line stays short.
  const line = [`${n} target${n === 1 ? '' : 's'}`, ...(d.trail ? [`trail ${trailWords(d.trail)}`] : [])].join(' · ');
  const parts = tr.map((t) => `TP${t.n} ${t.qty.toLocaleString('en-IN')}`);
  if (rest > 0) parts.push(`${rest.toLocaleString('en-IN')} sh ${d.trail ? 'trail' : 'on the stop'}`);
  else if (parts.length) parts[parts.length - 1] += ' sh';
  if (d.timeAt) parts.push(`out ${d.timeAt}`);
  return { line, hint: parts.join(' · ') || 'No targets yet', total };
}

/** A row's place as typed: `1,595.40` a price, `1.5r` R, `4%` a move; null when it reads as none. */
export function parseAt(text: string): TargetAt | null {
  const s = text.replace(/[,₹\s]/g, '').toLowerCase();
  const r = /^(\d+(?:\.\d+)?)r$/.exec(s);
  if (r) return Number(r[1]) > 0 ? { kind: 'r', value: Number(r[1]) } : null;
  const p = /^\+?(\d+(?:\.\d+)?)%$/.exec(s);
  if (p) return Number(p[1]) > 0 ? { kind: 'movePct', value: Number(p[1]) } : null;
  const n = Number(s);
  return s && Number.isFinite(n) && n > 0 ? { kind: 'price', value: n } : null;
}

/** A row's place shown: `1.5R`, `+4%`, or the price. */
export const atText = (a: TargetAt): string => (a.kind === 'r' ? `${a.value}R` : a.kind === 'movePct' ? `+${a.value}%` : a.value.toLocaleString('en-IN', { minimumFractionDigits: 2, maximumFractionDigits: 2 }));

/**
 * A row added after the last, one R further (`lastR`: the last's R when it is
 * a price or a move; else at 1.5R steps): for what is
 * left of 100%, or, with nothing left, half of the last row's share.
 */
export function addRow(d: ExitDraft, lastR: number | null = null): ExitDraft {
  if (d.rows.length >= MAX_TARGETS) return d;
  const round = (v: number) => Math.round(v * 100) / 100;
  const left = round(100 - d.rows.reduce((a, r) => a + r.pct, 0));
  const rows = d.rows.map((r) => ({ ...r }));
  const last = rows.at(-1);
  // One R past the last (its R from the ticket's figures when it is a price or a move).
  const from = last?.at.kind === 'r' ? last.at.value : lastR;
  const at: TargetAt = { kind: 'r', value: from !== null && from > 0 ? Math.round(from) + 1 : (rows.length + 1) * 1.5 };
  let pct = left;
  if (!(left > 0) && last) {
    pct = round(last.pct / 2);
    last.pct = round(last.pct - pct);
  }
  return { ...d, preset: 'custom', rows: [...rows, { at, pct: pct > 0 ? pct : 100 }] };
}
