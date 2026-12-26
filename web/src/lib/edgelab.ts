/**
 * Edge Lab's client: the `/api/edgelab/*` calls (the owner's alone), the
 * shapes they answer with, and the pure helpers the panel draws with. The
 * studies have files of their own (lib/parts, lib/my-entry, lib/tracking); the
 * tests taken out since are told of in docs/edgelab/what-was-tried.md.
 */
import type { EntryPlan } from './my-entry';
import type { WinnersResult } from './winners';
import { authHeaders } from './owner';
import type { PartsResult } from './parts';
import { reasonOf, type Result, troubleOf } from './trade';

// ---------------------------------------------------------------- shapes

/** What a run tests. */
export type Mode = 'parts' | 'entryPlan' | 'winners' | 'momentum';

export type MomentumScore = 'twelveOne' | 'volAdjusted';

export interface MomentumConfig {
  scores: MomentumScore[];
  months: number;
  universe: number;
  topN: number;
  buffer: number;
  regime: boolean;
  slippagePct: number;
  rfPct: number;
}

export interface RunConfig {
  mode?: Mode;
  momentum?: MomentumConfig;
  /** The account the studies are traded as. */
  plans?: { capital: number };
  from: string | null;
  to: string | null;
  settings: { capital: number; [k: string]: unknown };
  [k: string]: unknown;
}

export interface Metrics {
  start: number;
  end: number;
  totalReturnPct: number;
  cagrPct: number;
  volPct: number;
  sharpe: number | null;
  sortino: number | null;
  maxDdPct: number;
  worstMonthPct: number;
  bestMonthPct: number;
  monthsUpPct: number;
  monthsBeatPct: number | null;
  turnoverPct: number | null;
  costs: number | null;
}

export interface Portfolio {
  id: string;
  label: string;
  score: MomentumScore;
  regime: boolean;
  metrics: Metrics;
  curve: [string, number][];
  years: { year: number; retPct: number; benchPct: number | null }[];
  rebalances: number;
  inCash: number;
  avgNames: number;
  holdings: { symbol: string; qty: number; entry: number; last: number }[];
}

export interface Bench {
  id: string;
  label: string;
  metrics: Metrics;
  curve: [string, number][];
}

export interface MomentumResult {
  portfolios: Portfolio[];
  benchmarks: Bench[];
  avgUniverse: number;
  rebalances: number;
  survivorship: string;
}

export interface RunResult {
  mode: Mode;
  setup: string;
  setupName: string;
  from: string | null;
  to: string | null;
  days: number;
  notes: string[];
  /** What makes the figures less trustworthy than they look. */
  warnings?: string[];
  momentum?: MomentumResult | null;
  /** My entry and exit's (lib/my-entry). */
  entryPlan?: EntryPlan | null;
  /** Buying in parts's (lib/parts). */
  parts?: PartsResult | null;
  /** The Winners study's (lib/winners). */
  winners?: WinnersResult | null;
}

export interface Progress {
  phase: string;
  done: number;
  total: number;
  day: string | null;
}

export interface RunMeta {
  id: string;
  status: 'running' | 'done' | 'failed' | 'cancelled' | string;
  createdAt: number;
  finishedAt: number | null;
  from: string | null;
  to: string | null;
  /** Its accounts or portfolios, percent a year. */
  variants: { id: string; label: string; trades: number; aYear: number }[];
  error: string | null;
  mode: Mode;
}

export interface RunFile extends RunMeta {
  config: RunConfig;
  result: RunResult | null;
  progress?: Progress | null;
}

/** What the Run tab's form starts from. */
export interface Setups {
  defaults: RunConfig;
}

export interface Span {
  stocks: number;
  from: string | null;
  to: string | null;
}

export interface CoverageRow {
  symbol: string;
  ticker: string;
  sector: string | null;
  dailyFrom: string | null;
  dailyTo: string | null;
  intradayFrom: string | null;
  intradayTo: string | null;
  quarters: number;
  quartersTo: string | null;
  avgValueCr: number;
  liquid: boolean;
}

export interface Coverage {
  stocks: number;
  daily: Span;
  intraday: Span;
  financials: Span;
  liquid: number;
  nifty: { from: string | null; to: string | null; intraday: boolean };
  years: { year: number; daily: number; intraday: number; financials: number }[];
  rows: CoverageRow[];
  notes: string[];
}

// ---------------------------------------------------------------- requests

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
const has = (v: unknown, ...keys: string[]) => isObj(v) && keys.every((k) => k in v);


export const parseSetups = (r: unknown): Setups | null => (isObj(r) && has(r.defaults, 'settings') ? (r as unknown as Setups) : null);
export const parseCoverage = (r: unknown): Coverage | null => (has(r, 'stocks', 'daily', 'intraday', 'financials', 'rows') ? (r as unknown as Coverage) : null);
export const parseRuns = (r: unknown): RunMeta[] | null => (isObj(r) && Array.isArray(r.runs) ? (r.runs as RunMeta[]).filter((x) => has(x, 'id', 'status')) : null);
export function parseRun(r: unknown): RunFile | null {
  if (!has(r, 'id', 'status', 'config')) return null;
  const f = r as unknown as RunFile;
  return f.result != null && !(isObj(f.result) && typeof f.result.setupName === 'string') ? null : f;
}

/** One request to `/api/edgelab/*`, owner-authenticated, read by `parse`. */
export async function elcall<T>(path: string, init: { method?: string; body?: unknown }, parse: (raw: unknown) => T | null, fetcher: typeof fetch = fetch): Promise<Result<T>> {
  const notFound = 'This server has no Edge Lab yet: update Stonky on the server.';
  let res: Response;
  try {
    const headers: Record<string, string> = { ...authHeaders() };
    if (init.body !== undefined) headers['content-type'] = 'application/json';
    res = await fetcher(`/api/edgelab${path}`, { method: init.method ?? 'GET', headers, body: init.body === undefined ? undefined : JSON.stringify(init.body) });
  } catch {
    return { ok: false, trouble: troubleOf(0) };
  }
  if (!res.ok) {
    const reason = reasonOf(await res.text().catch(() => ''));
    const t = troubleOf(res.status, reason, notFound);
    if (res.status === 401) t.text = 'You are not signed in. Sign in from Settings → Account to use Edge Lab.';
    if (res.status === 403) t.text = 'Only the owner of this Stonky server can use Edge Lab.';
    if (res.status === 404 && reason?.includes('no longer kept')) t.text = 'The drawings of this older study are no longer kept. Run it again to see them.';
    if (res.status === 409) t.text = reason ?? 'A run is already going: one at a time.';
    return { ok: false, trouble: t };
  }
  try {
    const text = await res.text();
    const v = parse(text ? JSON.parse(text) : {});
    return v === null ? { ok: false, trouble: troubleOf(502) } : { ok: true, value: v };
  } catch {
    return { ok: false, trouble: troubleOf(502) };
  }
}

const enc = encodeURIComponent;
const ok = () => true;

export const edgeApi = {
  setups: (f?: typeof fetch) => elcall('/setups', {}, parseSetups, f),
  coverage: (f?: typeof fetch) => elcall('/coverage', {}, parseCoverage, f),
  runs: (f?: typeof fetch) => elcall('/runs', {}, parseRuns, f),
  run: (id: string, f?: typeof fetch) => elcall(`/runs/${enc(id)}`, {}, parseRun, f),
  start: (cfg: Partial<RunConfig>, f?: typeof fetch) => elcall('/runs', { method: 'POST', body: cfg }, (r) => (isObj(r) && typeof r.id === 'string' ? r.id : null), f),
  cancel: (id: string, f?: typeof fetch) => elcall(`/runs/${enc(id)}/cancel`, { method: 'POST' }, ok, f),
  remove: (id: string, f?: typeof fetch) => elcall(`/runs/${enc(id)}`, { method: 'DELETE' }, ok, f),
};

// ---------------------------------------------------------------- the momentum portfolio

/** Several equity series on one log scale (they can grow ten times apart), x by point index. */
export function linePaths(series: readonly (readonly number[])[], w: number, h: number): { paths: string[]; lo: number; hi: number } {
  let lo = Infinity;
  let hi = -Infinity;
  for (const s of series) for (const v of s) if (v > 0) { lo = Math.min(lo, v); hi = Math.max(hi, v); }
  if (!Number.isFinite(lo) || !Number.isFinite(hi)) return { paths: series.map(() => ''), lo: 0, hi: 0 };
  const [l, u] = [Math.log(lo), Math.log(hi)];
  const span = u - l || 1;
  const paths = series.map((s) => {
    if (s.length < 2) return '';
    return s.map((v, i) => `${i ? 'L' : 'M'}${((i / (s.length - 1)) * w).toFixed(1)},${(h - ((Math.log(Math.max(v, lo)) - l) / span) * h).toFixed(1)}`).join('');
  });
  return { paths, lo, hi };
}

/** A momentum run's warnings shown above its view: all but survivorship, which the view shows itself (e.g. a benchmark left out). */
export const momentumWarnings = (warnings: readonly string[] | undefined): string[] => (warnings ?? []).filter((w) => !w.startsWith('Survivorship'));

export const MOMENTUM_ROWS: { label: string; tip: string; of: (m: Metrics) => string; tone?: (m: Metrics) => string }[] = [
  { label: 'CAGR', tip: 'Compound annual growth rate over the period', of: (m) => pctTxt(m.cagrPct, 1, true), tone: (m) => toneOf(m.cagrPct) },
  { label: 'Total return', tip: 'Total return from start to end', of: (m) => pctTxt(m.totalReturnPct, 0, true), tone: (m) => toneOf(m.totalReturnPct) },
  { label: 'Volatility', tip: 'Volatility: the standard deviation of daily returns, expressed per year', of: (m) => pctTxt(m.volPct, 1) },
  { label: 'Sharpe', tip: 'Return above the risk-free rate, divided by volatility', of: (m) => (m.sharpe == null ? '–' : m.sharpe.toFixed(2)) },
  { label: 'Sortino', tip: 'Return above the risk-free rate, divided by downside volatility', of: (m) => (m.sortino == null ? '–' : m.sortino.toFixed(2)) },
  { label: 'Max drawdown', tip: 'The largest fall from a peak', of: (m) => pctTxt(-m.maxDdPct, 1), tone: () => 'neg' },
  { label: 'Worst month', tip: 'The worst single calendar month', of: (m) => pctTxt(m.worstMonthPct, 1, true), tone: (m) => toneOf(m.worstMonthPct) },
  { label: 'Best month', tip: 'The best single calendar month', of: (m) => pctTxt(m.bestMonthPct, 1, true) },
  { label: 'Months up', tip: 'Share of months with a gain', of: (m) => pctTxt(m.monthsUpPct, 0) },
  { label: 'Months beating NIFTY', tip: 'Share of months that beat NIFTY 50', of: (m) => pctTxt(m.monthsBeatPct, 0) },
  { label: 'Turnover / year', tip: 'How much of the portfolio is replaced: half of all buys and sells, divided by average equity', of: (m) => pctTxt(m.turnoverPct, 0) },
  { label: 'Costs', tip: 'Total charges paid. Slippage is already included in the trade prices.', of: (m) => (m.costs == null ? '–' : rsTxt(-m.costs)) },
];

// ---------------------------------------------------------------- words and figures

/** A positive number from a field, or null (empty or nonsense). */
export function numIn(text: string, lo: number, hi: number): number | null {
  const v = Number(text.trim().replace(/,/g, ''));
  return text.trim() !== '' && Number.isFinite(v) && v >= lo && v <= hi ? v : null;
}

/** ₹ in lakh or crore where large: `₹4.3L`, `−₹1.2Cr`, `₹860`. */
export function rsTxt(v: number | null | undefined, signed = true): string {
  if (v == null || !Number.isFinite(v)) return '–';
  const sign = v < -0.5 ? '−' : v > 0.5 && signed ? '+' : '';
  const a = Math.abs(v);
  const unitOf = (x: number): [number, string, number] => (x >= 1e7 ? [1e7, 'Cr', 2] : x >= 1e5 ? [1e5, 'L', x >= 1e6 ? 1 : 2] : x >= 1e3 ? [1e3, 'K', 1] : [1, '', 0]);
  const [u0, , d0] = unitOf(a);
  // In the unit of the figure as rounded: 99,990 is ₹1.00L, not ₹100.0K.
  const [u, name, d] = unitOf(Number((a / u0).toFixed(d0)) * u0);
  return `${sign}₹${(a / u).toFixed(d)}${name}`;
}

export function pctTxt(v: number | null | undefined, d = 1, signed = false): string {
  if (v == null || !Number.isFinite(v)) return '–';
  const r = Number(v.toFixed(d));
  return `${signed && r > 0 ? '+' : r < 0 ? '−' : ''}${Math.abs(r).toFixed(d)}%`;
}

export const toneOf = (v: number | null | undefined): 'pos' | 'neg' | 'flat' => (v == null || !Number.isFinite(v) || Math.abs(v) < 1e-9 ? 'flat' : v > 0 ? 'pos' : 'neg');

/** Each test as its runs are named. */
export const MODE_WORD: Record<Mode, string> = { parts: 'buying in parts', entryPlan: 'my entry and exit', winners: 'winners study', momentum: 'momentum' };

export function progressTxt(p: Progress | null | undefined): string {
  if (!p) return 'Starting…';
  const own = STEPS[p.phase];
  return own ? own[0].replace('{0}', String(p.done)).replace('{1}', String(p.total)).replace('{day}', p.day ?? '') : 'Queued…';
}

/** A run's steps: their words, and the parts of the whole they begin and end at. */
const STEPS: Record<string, [string, number, number]> = {
  prepare: ['Reading daily bars: {0} of {1} stocks', 0, 0.2],
  simulate: ['Simulating {day}: session {0} of {1}', 0.2, 1],
  done: ['Finishing…', 1, 1],
  delisted: ['Reading the companies that no longer trade…', 0, 0.2],
  setups: ['Finding your setups: {0} of {1} stocks', 0.2, 0.5],
  mysetups: ['Buying and selling them your way: {0} of {1} stocks', 0.5, 0.85],
  parts: ['Buying and selling them in ten ways: {0} of {1} stocks', 0.5, 0.8],
  winfind: ['Following every rise over the 30-week average: {0} of {1} stocks', 0.2, 0.55],
  winread: ['Reading the setups: {0} of {1} stocks', 0.55, 0.85],
  winjudge: ['Comparing winners with failures…', 0.85, 1],
  myaccount: ['Trading it as an account…', 0.85, 1],
};

export const progressFrac = (p: Progress | null | undefined): number => {
  const own = p && STEPS[p.phase];
  return own ? own[1] + (own[2] - own[1]) * (p.total > 0 ? p.done / p.total : 0) : 0;
};
