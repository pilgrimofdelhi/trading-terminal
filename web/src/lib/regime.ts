/**
 * The market regime gauge (bins/server regime.rs, crates/regime): the owner's
 * `/api/regime` read and kept a few minutes, the "Scale risk by market regime"
 * switch (off unless turned on, the owner's trade setting `regimeScale` on the
 * server, which sizes Auto mode's own entries by it too), and the pure helpers
 * the pill, the Regime panel, the Trade Plan and the order ticket share.
 *
 * Imported only by lazy chunks: none of it is in the page's first load.
 */
import { createSignal } from 'solid-js';
import { authHeaders } from './owner';
import { clearPref, readPref } from './prefs';

export type State = 'up' | 'choppy' | 'down';
export const STATES: readonly State[] = ['up', 'choppy', 'down'];

/** Plain names, as the page says them. */
export const NAME: Record<State, string> = { up: 'Uptrend', choppy: 'Choppy', down: 'Downtrend' };
/** The theme's colour family each state is drawn in: CSS classes and variables, never a colour of its own. */
export const TONE: Record<State, 'bull' | 'warn' | 'bear'> = { up: 'bull', choppy: 'warn', down: 'bear' };

export interface Probs {
  up: number;
  choppy: number;
  down: number;
}

export interface Today {
  state: State;
  label: string;
  probs: Probs;
  days: number;
  typicalDays: number;
  switchWeek: number;
  score: number;
  multiplier: number;
  headline: string;
}

export interface Bucket {
  state: State | 'all';
  days: number;
  niftyAvg: number | null;
  niftyUpShare: number | null;
  hitsAvg: number | null;
  hitsCount: number;
}

export interface Validation {
  rows: Bucket[];
  verdict: 'clear' | 'some' | 'weak' | 'too-few';
  note: string;
  from: number | null;
  to: number | null;
}

export interface StateInfo {
  state: State;
  label: string;
  ret5Pct: number;
  volPct: number;
  above200Pct: number;
  typicalDays: number;
}

export interface ModelInfo {
  features: string[];
  states: StateInfo[];
  transition: number[][];
  refits: number;
  trainedFrom: number | null;
  trainedThrough: number | null;
  outOfSampleFrom: number | null;
  logLik: number | null;
}

/** `[day ms, NIFTY close, P(up), P(choppy), P(down)]`. */
export type HistoryRow = [number, number, number, number, number];

/** The regime the server sizes entries by now (`sizing`): none when the report is missing, stale or too short. */
export interface InForce {
  state: State;
  probability: number;
  multiplier: number;
}

export interface Sizing {
  regime: InForce | null;
  /** Why none is in force, in plain words. */
  note: string | null;
}

export interface Report {
  status: 'ready' | 'short';
  /** Null from an older server. */
  sizing: Sizing | null;
  note: string | null;
  asOf: number | null;
  today: Today | null;
  history: HistoryRow[];
  validation: Validation | null;
  model: ModelInfo | null;
  multipliers: Record<State, number>;
}

const isState = (v: unknown): v is State => v === 'up' || v === 'choppy' || v === 'down';
const num = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null);

/** The server's answer checked, or null when it is not one. */
export function parseReport(raw: unknown): Report | null {
  if (!raw || typeof raw !== 'object') return null;
  const r = raw as Record<string, unknown>;
  if (r.status !== 'ready' && r.status !== 'short') return null;
  const t = r.today as Record<string, unknown> | null | undefined;
  const p = t?.probs as Record<string, unknown> | undefined;
  const today: Today | null =
    t && isState(t.state) && p && num(p.up) !== null && num(p.choppy) !== null && num(p.down) !== null
      ? {
          state: t.state,
          label: String(t.label ?? NAME[t.state]),
          probs: { up: p.up as number, choppy: p.choppy as number, down: p.down as number },
          days: num(t.days) ?? 0,
          typicalDays: num(t.typicalDays) ?? 0,
          switchWeek: num(t.switchWeek) ?? 0,
          score: num(t.score) ?? 50,
          multiplier: num(t.multiplier) ?? 1,
          headline: String(t.headline ?? ''),
        }
      : null;
  const history = Array.isArray(r.history) ? (r.history.filter((h) => Array.isArray(h) && h.length === 5 && h.every((x) => typeof x === 'number' && Number.isFinite(x))) as HistoryRow[]) : [];
  const m = (r.multipliers ?? {}) as Record<string, unknown>;
  const z = r.sizing as Record<string, unknown> | null | undefined;
  const g = z?.regime as Record<string, unknown> | null | undefined;
  const mult = num(g?.multiplier);
  const inForce: InForce | null = g && isState(g.state) && mult !== null && mult > 0 && mult <= 1 ? { state: g.state, probability: num(g.probability) ?? 0, multiplier: mult } : null;
  return {
    status: r.status,
    sizing: z && typeof z === 'object' ? { regime: inForce, note: typeof z.note === 'string' ? z.note : null } : null,
    note: typeof r.note === 'string' ? r.note : null,
    asOf: num(r.asOf),
    today,
    history,
    validation: (r.validation as Validation | null) ?? null,
    model: (r.model as ModelInfo | null) ?? null,
    multipliers: { up: num(m.up) ?? 1, choppy: num(m.choppy) ?? 0.6, down: num(m.down) ?? 0.3 },
  };
}

/** What a read gave: the report, the owner's alone (`denied` for anyone else), or a problem in words. */
export type Got = { kind: 'ok'; report: Report } | { kind: 'denied' } | { kind: 'error'; text: string };

const FRESH_MS = 5 * 60_000;
let held: { at: number; answer: Promise<Got> } | null = null;

/** `/api/regime`, kept five minutes; `again` asks anew. */
export function regimeReport(again = false, fetcher: typeof fetch = fetch): Promise<Got> {
  if (!again && held && Date.now() - held.at < FRESH_MS) return held.answer;
  const answer = (async (): Promise<Got> => {
    try {
      const res = await fetcher('/api/regime', { headers: authHeaders() });
      if (res.status === 401 || res.status === 403) return { kind: 'denied' };
      const body = await res.json().catch(() => null);
      if (!res.ok) return { kind: 'error', text: (body as { error?: string } | null)?.error ?? `the server answered ${res.status}` };
      const report = parseReport(body);
      return report ? { kind: 'ok', report } : { kind: 'error', text: 'the server’s answer was not a regime report' };
    } catch {
      return { kind: 'error', text: 'the server could not be reached' };
    }
  })();
  held = { at: Date.now(), answer };
  void answer.then((g) => g.kind === 'error' && held?.answer === answer && (held = null));
  return answer;
}

// ---------------------------------------------------------------- the switch

/** Where this browser kept the switch before the server did: moved there once, then cleared. */
export const LEGACY_KEY = 'regimeScale';
const [on, setOn] = createSignal(false);
let asked: Promise<void> | null = null;

const put = async (value: boolean, fetcher: typeof fetch): Promise<boolean | null> => {
  try {
    const res = await fetcher('/api/trade/settings', { method: 'PUT', headers: { ...authHeaders(), 'content-type': 'application/json' }, body: JSON.stringify({ regimeScale: value }) });
    if (!res.ok) return null;
    const body = (await res.json().catch(() => null)) as { regimeScale?: unknown } | null;
    return body?.regimeScale === true;
  } catch {
    return null;
  }
};

/** When the switch was last asked, and how many changes this page has sent (an answer to an older ask never undoes one). */
let askedAt = 0;
let writes = 0;

/**
 * The switch as the server keeps it, asked on first use and again once it is a few minutes old (`again` asks anew):
 * a change made on another device, or a sign-in after the page loaded, shows. A switch this browser kept on before is
 * moved to the server once, then its local copy cleared; nothing is cleared until the server has it.
 */
export function loadScale(again = false, fetcher: typeof fetch = fetch): Promise<void> {
  if (asked && !again && Date.now() - askedAt < FRESH_MS) return asked;
  const sent = writes;
  askedAt = Date.now();
  // Declared first: a fetcher that throws at once reaches the catch before the promise is named.
  let ask: Promise<void> | null = null;
  ask = (async () => {
    try {
      const res = await fetcher('/api/trade/settings', { headers: authHeaders() });
      // Signed out, or not the owner: off, and nothing moved. Another refusal (the server busy): as it was, asked again.
      if (res.status === 401 || res.status === 403) {
        if (writes === sent) setOn(false);
        return;
      }
      if (!res.ok) {
        if (asked === ask) asked = null;
        return;
      }
      const body = (await res.json().catch(() => null)) as { regimeScale?: unknown } | null;
      let value = body?.regimeScale === true;
      const legacy = readPref(LEGACY_KEY);
      if (legacy === '1' && !value) value = (await put(true, fetcher)) ?? value;
      if (legacy !== null && (legacy !== '1' || value)) clearPref(LEGACY_KEY);
      if (writes === sent) setOn(value);
    } catch {
      // The connection: asked again on the next use.
      if (asked === ask) asked = null;
    }
  })();
  asked = ask;
  return ask;
}

/** "Scale risk by market regime": off unless the owner turns it on (the server's setting, read on first use). */
export function scaleOn(): boolean {
  void loadScale();
  return on();
}

/**
 * Turns the switch on or off on the server; shown at once, and put back to what the server holds if it says no (its
 * answer, or as it was when there is none). The problem in words, or null.
 */
export async function setScaleOn(value: boolean, fetcher: typeof fetch = fetch): Promise<string | null> {
  const was = on();
  writes += 1;
  setOn(value);
  const got = await put(value, fetcher);
  if (got === value) return null;
  setOn(got ?? was);
  return 'The server did not take the change: try again.';
}

/**
 * The multiplier entries are sized by now: the server's regime in force (`sizing`), with the switch on and under
 * ×1; null for none (the rules' own size).
 */
export function sizingMult(r: Report | null | undefined): number | null {
  const g = r?.sizing?.regime;
  return scaleOn() && g && g.multiplier < 1 ? g.multiplier : null;
}

/** The regime in force, with the switch on: what sizes the tickets (a × 1 uptrend included). */
export function sizingRegime(r: Report | null | undefined): InForce | null {
  return scaleOn() ? (r?.sizing?.regime ?? null) : null;
}

// ---------------------------------------------------------------- words and figures

export const pctText = (p: number): string => `${Math.round(p * 100)}%`;

/** On the pill: "Market: Uptrend 78%". */
export function pillText(t: Today): string {
  return `Market: ${NAME[t.state]} ${pctText(t.probs[t.state])}`;
}

/** "~3 days", "~6 weeks", "~4 months" (as the server says it). */
export function durationText(days: number): string {
  if (days < 8) return `~${Math.max(1, Math.round(days))} days`;
  if (days < 60) return `~${Math.round(days / 5)} weeks`;
  return `~${Math.round(days / 21)} months`;
}

/** "× 0.6", the multiplier as the page shows it (a space that does not break the line). */
export const multText = (m: number): string => `×\u00a0${Number(m.toFixed(2))}`;

/** "Regime: Choppy → size × 0.6". */
export function sizeText(t: Today): string {
  return `Regime: ${NAME[t.state]} → size ${multText(t.multiplier)}`;
}

export { regimeQty, scaledQty } from './regime-qty';

/** What it means for the owner today, in plain words. */
export function adviceOf(state: State, mult: number): string[] {
  switch (state) {
    case 'up':
      return ['Breakouts have the wind behind them.', `Normal position size (${multText(mult)}).`, 'Let winners run: trail your stop rather than selling early.'];
    case 'choppy':
      return ['Moves often fade and false breakouts are common: be picky.', `Consider a smaller size (${multText(mult)}) and taking partial profits sooner.`, 'Expect more stop-outs than usual.'];
    case 'down':
      return ['Most breakouts fail in this kind of market.', `Trade small (${multText(mult)}) or sit out and protect your cash.`, 'Wait for the gauge to turn before buying hard.'];
  }
}

/** One stretch of days in the same most-likely state, for the history band. */
export interface Run {
  state: State;
  from: number;
  to: number;
}

/** The most likely state of a history row. */
export function stateOfRow(h: HistoryRow): State {
  const [, , u, c, d] = h;
  return u >= c && u >= d ? 'up' : c >= d ? 'choppy' : 'down';
}

/** Consecutive rows (by index) in the same most-likely state. */
export function runsOf(rows: readonly HistoryRow[]): Run[] {
  const out: Run[] = [];
  rows.forEach((h, i) => {
    const s = stateOfRow(h);
    const last = out[out.length - 1];
    if (last && last.state === s) last.to = i;
    else out.push({ state: s, from: i, to: i });
  });
  return out;
}

/** The last `days` calendar days of the history. */
export function lastSpan(rows: readonly HistoryRow[], days: number): HistoryRow[] {
  if (!rows.length) return [];
  const from = rows[rows.length - 1]![0] - days * 86_400_000;
  return rows.filter((h) => h[0] >= from);
}

/** An SVG path of NIFTY's closes over `w` × `h`, oldest at the left; the range drawn. */
export function closePath(rows: readonly HistoryRow[], w: number, h: number): { d: string; lo: number; hi: number } {
  if (rows.length < 2) return { d: '', lo: 0, hi: 0 };
  let lo = Infinity;
  let hi = -Infinity;
  for (const r of rows) {
    lo = Math.min(lo, r[1]);
    hi = Math.max(hi, r[1]);
  }
  const span = hi - lo || 1;
  const step = w / (rows.length - 1);
  const d = rows.map((r, i) => `${i ? 'L' : 'M'}${(i * step).toFixed(1)} ${(h - ((r[1] - lo) / span) * h).toFixed(1)}`).join('');
  return { d, lo, hi };
}

/** The check's verdict in plain words, for the panel's caution line. */
export function verdictText(v: Validation['verdict']): string {
  switch (v) {
    case 'clear':
      return 'So far it has told good and bad markets apart well.';
    case 'some':
      return 'So far it has told good and bad markets apart only somewhat.';
    case 'weak':
      return 'So far it has not told good and bad markets apart well: treat it as a description of now, not a forecast.';
    case 'too-few':
      return 'There is not enough history yet to say how reliable it is.';
  }
}
