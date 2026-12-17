/**
 * Edge Lab's client: the `/api/edgelab/*` calls (the owner's alone), the
 * shapes they answer with, and the pure helpers the panel draws with
 * (variants from the toggles, the equity and drawdown paths, sorting, a trade
 * as the journal's chart picture). The panel is panels/EdgeLabPanel; the
 * backtester and its assumptions are docs/edgelab/design.md.
 */
import { NSE_HOLIDAYS } from './market-clock';
import { authHeaders } from './owner';
import { mergePlan, reasonOf, troubleOf, type ItemMode, type ItemProduct, type PlanItem, type Result } from './trade';
import { pictureOf, type TradePicture } from './trade-journal';

// ---------------------------------------------------------------- shapes

export type Filter =
  | { kind: 'salesYoy'; minPct: number }
  | { kind: 'profitYoy'; minPct: number }
  | { kind: 'niftyAboveSma' }
  | { kind: 'niftyNotDown'; maxDropPct: number }
  | { kind: 'breadth'; minPct: number }
  | { kind: 'relStrength'; sectorLeading: boolean };

export interface Variant {
  id: string;
  label: string;
  filters: Filter[];
}

/** The run's settings as the server takes them; anything left out is the Trade Plan's. */
export interface RunSettings {
  capital: number;
  riskPct: number;
  maxNotionalPct: number;
  openRiskPct: number;
  dailyLossPct: number;
  rvolMin: number;
  [k: string]: unknown;
}

export interface RunConfig {
  setup: string;
  variants: Variant[];
  from: string | null;
  to: string | null;
  settings: RunSettings;
  maxTradesPerDay: number;
  slippagePct: number;
  minAvgValueCr: number;
  minPrice: number;
  carry: boolean;
  oosFraction: number;
  fundamentalsLagDays: number;
  [k: string]: unknown;
}

export interface Summary {
  trades: number;
  wins: number;
  losses: number;
  winRate: number;
  avgWinR: number;
  avgLossR: number;
  expectancyR: number;
  expectancyRs: number;
  profitFactor: number | null;
  gross: number;
  charges: number;
  interest: number;
  net: number;
  totalR: number;
  maxDdRs: number;
  maxDdPct: number;
  maxDdR: number;
  longestLosingStreak: number;
  avgHoldMin: number;
  exposurePct: number;
  returnPct: number;
  cagrPct: number | null;
  ci90: [number, number] | null;
  enough: boolean;
  days: number;
  from: string | null;
  to: string | null;
}

export interface Row {
  key: string;
  trades: number;
  winRate: number;
  avgR: number;
  totalR: number;
  net: number;
  profitFactor: number | null;
}

export interface Bin {
  lo: number | null;
  hi: number | null;
  count: number;
}

export interface CurvePoint {
  day: string;
  equity: number;
  ddPct: number;
}

export interface Verdict {
  kind: 'edge' | 'noEdge' | 'inconclusive' | 'decays' | 'insufficient' | string;
  text: string;
}

export interface Leg {
  ts: number;
  qty: number;
  price: number;
  kind: string;
}

export interface BtTrade {
  id: string;
  symbol: string;
  sector: string | null;
  day: string;
  entryTs: number;
  entryPrice: number;
  qty: number;
  initialStop: number;
  stopBasis: string;
  riskRs: number;
  exitTs: number;
  exitDay: string;
  exitPrice: number;
  exitReason: string;
  partial: boolean;
  carried: boolean;
  holdMin: number;
  gross: number;
  charges: number;
  interest: number;
  net: number;
  r: number;
  rGross: number;
  maeR: number;
  mfeR: number;
  legs: Leg[];
  rvol: number;
  abovePdhPct: number;
  entryNo: number;
  niftyAboveSma: boolean | null;
  breadth: number | null;
  rs3m: number | null;
  salesYoy: number | null;
  profitYoy: number | null;
}

export interface Counters {
  days: number;
  daysWithCandidates: number;
  signals: number;
  entries: number;
  unfilled: number;
  blocked: Record<string, number>;
  maxTrades: number;
  filteredIntraday: number;
  carried: number;
  reviewDailyNifty: number;
}

export interface VariantResult {
  id: string;
  label: string;
  filters: string[];
  from: string | null;
  to: string | null;
  split: string | null;
  summary: Summary;
  inSample: Summary;
  outSample: Summary;
  verdict: Verdict;
  curve: CurvePoint[];
  histogram: Bin[];
  breakdowns: Record<string, Row[]>;
  counters: Counters;
  watched: number;
  noFundamentals: number;
  trades: BtTrade[];
}

export interface DataUsed {
  stocks: number;
  stocksWithDaily: number;
  candidates: number;
  stocksWithFundamentals: number;
  stocksWithIntraday: number;
  cases: number;
  noIntraday: number;
  noBaseline: number;
  intradayFrom: string | null;
  intradayTo: string | null;
  fundamentalsFrom: string | null;
  niftyIntradayDays: number;
  /** The period's stock-days liquid enough at the time, and those with 5-min bars kept. */
  liquidStockDays?: number;
  liquidWithIntraday?: number;
  [k: string]: unknown;
}

export interface RunResult {
  setup: string;
  setupName: string;
  from: string | null;
  to: string | null;
  days: number;
  data: DataUsed;
  variants: VariantResult[];
  notes: string[];
  /** What makes the figures less trustworthy than they look (incomplete universe, best of several variants). */
  warnings?: string[];
}

export interface Progress {
  phase: string;
  done: number;
  total: number;
  day: string | null;
  trades: number;
}

export interface RunMeta {
  id: string;
  status: 'running' | 'done' | 'failed' | 'cancelled' | string;
  createdAt: number;
  finishedAt: number | null;
  from: string | null;
  to: string | null;
  carry: boolean;
  variants: { id: string; label: string; trades: number; expectancyR: number; verdict: string }[];
  error: string | null;
}

export interface RunFile extends RunMeta {
  config: RunConfig;
  result: RunResult | null;
  progress?: Progress | null;
}

export interface SetupInfo {
  id: string;
  name: string;
  description: string;
  presets: Variant[];
}

export interface Setups {
  setups: SetupInfo[];
  filters: { filter: Filter; label: string; fundamentals: boolean }[];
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

export interface APick {
  symbol: string;
  ticker: string;
  sector: string | null;
  close: number;
  trigger: number;
  distPct: number;
  atr: number | null;
  avgValueCr: number;
  rs3m: number | null;
  salesYoy: number | null;
  profitYoy: number | null;
  score: number;
  near: number;
  strength: number;
  growth: number;
}

export interface TodayList {
  asOf: string | null;
  variant: string;
  label: string;
  filters: string[];
  nearPdhPct: number;
  niftyAboveSma: boolean | null;
  breadth: number | null;
  picks: APick[];
  stocks: number;
  liquid: number;
  noFundamentals: number;
}

export interface Tested {
  runId: string;
  finishedAt: number | null;
  from: string | null;
  to: string | null;
  summary: Summary;
  outSample: Summary;
  verdict: Verdict;
}

export interface Today {
  list: TodayList;
  tested: Tested | null;
}

// ---------------------------------------------------------------- the API

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
const has = (v: unknown, ...keys: string[]) => isObj(v) && keys.every((k) => k in v);

export const parseSetups = (r: unknown): Setups | null => (has(r, 'setups', 'filters', 'defaults') && Array.isArray((r as Setups).setups) ? (r as unknown as Setups) : null);
export const parseCoverage = (r: unknown): Coverage | null => (has(r, 'stocks', 'daily', 'intraday', 'financials', 'rows') ? (r as unknown as Coverage) : null);
export const parseRuns = (r: unknown): RunMeta[] | null => (isObj(r) && Array.isArray(r.runs) ? (r.runs as RunMeta[]).filter((x) => has(x, 'id', 'status')) : null);
export function parseRun(r: unknown): RunFile | null {
  if (!has(r, 'id', 'status', 'config')) return null;
  const f = r as unknown as RunFile;
  if (f.result != null && !(isObj(f.result) && Array.isArray(f.result.variants))) return null;
  return f;
}
export const parseToday = (r: unknown): Today | null => (isObj(r) && has(r.list, 'picks') && Array.isArray((r.list as TodayList).picks) ? { list: r.list as TodayList, tested: isObj(r.tested) ? (r.tested as unknown as Tested) : null } : null);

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
  today: (q: TodayQuery, f?: typeof fetch) => elcall(`/today?${todayQuery(q)}`, {}, parseToday, f),
};

// ---------------------------------------------------------------- the run form

/** The Run tab's choices. */
export interface Choices {
  a: boolean;
  b: boolean;
  c: boolean;
  /** Growth threshold, percent (sales, and profit for c). */
  growth: number;
  /** Add the market regime filters (NIFTY above its average, not down > 1% at the trigger). */
  regime: boolean;
  /** Add relative strength (stock and sector beating NIFTY over 3 months). */
  rs: boolean;
}

export const DEFAULT_CHOICES: Choices = { a: true, b: true, c: true, growth: 25, regime: false, rs: false };

/** The variants the choices make: (a) none, (b) sales, (c) sales and profit growth, each with the extras; ids as the Today tab's. */
export function variantsOf(c: Choices): Variant[] {
  const g = Number.isFinite(c.growth) ? c.growth : 25;
  const extra: Filter[] = [];
  let suffix = '';
  let tail = '';
  if (c.regime) {
    extra.push({ kind: 'niftyAboveSma' }, { kind: 'niftyNotDown', maxDropPct: 1 });
    suffix += '-mkt';
    tail += ' + market';
  }
  if (c.rs) {
    extra.push({ kind: 'relStrength', sectorLeading: true });
    suffix += '-rs';
    tail += ' + RS';
  }
  const out: Variant[] = [];
  if (c.a) out.push({ id: `a${suffix}`, label: `S1${tail}`, filters: [...extra] });
  if (c.b) out.push({ id: `b${suffix}`, label: `S1 + sales > ${g}%${tail}`, filters: [{ kind: 'salesYoy', minPct: g }, ...extra] });
  if (c.c) out.push({ id: `c${suffix}`, label: `S1 + growth > ${g}%${tail}`, filters: [{ kind: 'salesYoy', minPct: g }, { kind: 'profitYoy', minPct: g }, ...extra] });
  return out;
}

export interface TodayQuery {
  variant: 'a' | 'b' | 'c';
  growth: number;
  regime: boolean;
  rs: boolean;
}

export function todayQuery(q: TodayQuery): string {
  const p = new URLSearchParams({ variant: q.variant, growth: String(q.growth) });
  if (q.regime) p.set('regime', 'true');
  if (q.rs) p.set('rs', 'true');
  return p.toString();
}

/** The variant id the server answers a today query with (`c`, `c-mkt-rs`): as `variantsOf`'s ids. */
export const todayVariantId = (q: TodayQuery): string => `${q.variant}${q.regime ? '-mkt' : ''}${q.rs ? '-rs' : ''}`;

/** Whether a today answer is for the query now chosen (answers can arrive out of order: a stale one is dropped). */
export const todayFor = (q: TodayQuery, t: Today): boolean => t.list.variant === todayVariantId(q) && (q.variant === 'a' || t.list.filters.some((f) => f.includes(`> ${q.growth}%`)));

/**
 * The Trade Plan's items with `markets` added: names already there keep their
 * mode and product; new ones come in as **confirm** (a ticket asks before
 * anything is bought, whatever the day's default mode), product auto.
 */
export function planWithPicks(current: readonly PlanItem[], markets: readonly string[]): { market: string; mode: ItemMode; product: ItemProduct }[] {
  const had = new Set(current.map((i) => i.market));
  return mergePlan(current, markets, false).map((i) => (had.has(i.market) ? i : { ...i, mode: 'confirm' as const }));
}

/** A positive number from a field, or null (empty or nonsense). */
export function numIn(text: string, lo: number, hi: number): number | null {
  const v = Number(text.trim().replace(/,/g, ''));
  return text.trim() !== '' && Number.isFinite(v) && v >= lo && v <= hi ? v : null;
}

// ---------------------------------------------------------------- words and figures

export const rTxt = (v: number | null | undefined, d = 2): string => (v == null || !Number.isFinite(v) ? '–' : `${v > 0 ? '+' : v < 0 ? '−' : ''}${Math.abs(v).toFixed(d)}R`);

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

export const pfTxt = (v: number | null | undefined): string => (v == null || !Number.isFinite(v) ? '∞' : v.toFixed(2));

/** `45m`, `3h 05m`, `2.4d` from minutes. */
export function holdTxt(min: number): string {
  if (!Number.isFinite(min) || min <= 0) return '–';
  if (min < 60) return `${Math.round(min)}m`;
  if (min < 24 * 60) return `${Math.floor(min / 60)}h ${String(Math.round(min % 60)).padStart(2, '0')}m`;
  return `${(min / (24 * 60)).toFixed(1)}d`;
}

export const toneOf = (v: number | null | undefined): 'pos' | 'neg' | 'flat' => (v == null || !Number.isFinite(v) || Math.abs(v) < 1e-9 ? 'flat' : v > 0 ? 'pos' : 'neg');

export const VERDICT_TONE: Record<string, 'pos' | 'neg' | 'warn' | 'flat'> = { edge: 'pos', noEdge: 'neg', decays: 'warn', inconclusive: 'warn', insufficient: 'flat' };

export const EXIT_TEXT: Record<string, string> = {
  stop: 'Stop',
  stopGap: 'Gap through stop',
  breakeven: 'Breakeven',
  trail: 'Trail',
  target: 'Target',
  squareOff: 'Square-off 15:15',
  gapOpen: 'Opened below stop',
  mtfTrail: 'MTF trail',
  endOfData: 'Open at end',
};

export const exitTxt = (t: Pick<BtTrade, 'exitReason' | 'carried'>): string => `${t.carried ? 'Carried → ' : ''}${EXIT_TEXT[t.exitReason] ?? t.exitReason}`;

export const BREAKDOWNS: { key: string; label: string }[] = [
  { key: 'year', label: 'Year' },
  { key: 'month', label: 'Month' },
  { key: 'sector', label: 'Sector' },
  { key: 'regime', label: 'Regime' },
  { key: 'breadth', label: 'Breadth' },
  { key: 'rvol', label: 'RVol' },
  { key: 'entryTime', label: 'Entry time' },
  { key: 'exit', label: 'Exit' },
  { key: 'partial', label: 'Partial' },
  { key: 'entryNo', label: 'Re-entry' },
  { key: 'stopBasis', label: 'Stop basis' },
];

/** A breakdown row's key in words: exit reasons named, `carried, then stop` too. */
export function rowKey(table: string, key: string): string {
  if (table === 'exit') {
    const m = /^carried, then (.+)$/.exec(key);
    return m ? `Carried → ${EXIT_TEXT[m[1]!] ?? m[1]}` : (EXIT_TEXT[key] ?? key);
  }
  if (table === 'stopBasis') return ({ dayLow: "Day's low", minPct: '1% floor', atr: '0.5× ATR' } as Record<string, string>)[key] ?? key;
  return key;
}

export function progressTxt(p: Progress | null | undefined): string {
  if (!p) return 'Starting…';
  if (p.phase === 'prepare') return `Reading daily bars: ${p.done} of ${p.total} stocks`;
  if (p.phase === 'simulate') return `Simulating ${p.day ?? ''}: session ${p.done} of ${p.total} · ${p.trades} trades so far`;
  if (p.phase === 'done') return 'Finishing…';
  return 'Queued…';
}

export const progressFrac = (p: Progress | null | undefined): number => (!p || p.total <= 0 ? 0 : p.phase === 'prepare' ? 0.15 * (p.done / p.total) : p.phase === 'simulate' ? 0.15 + 0.85 * (p.done / p.total) : p.phase === 'done' ? 1 : 0);

// ---------------------------------------------------------------- drawing

/** The equity line and the drawdown area in `w × h`, x by point index. */
export function curvePaths(points: readonly CurvePoint[], w: number, h: number, ddH: number): { eq: string; dd: string; lo: number; hi: number; ddLo: number } {
  if (points.length < 2) return { eq: '', dd: '', lo: 0, hi: 0, ddLo: 0 };
  let lo = Infinity;
  let hi = -Infinity;
  let ddLo = 0;
  for (const p of points) {
    lo = Math.min(lo, p.equity);
    hi = Math.max(hi, p.equity);
    ddLo = Math.min(ddLo, p.ddPct);
  }
  const span = hi - lo || 1;
  const x = (i: number) => ((i / (points.length - 1)) * w).toFixed(1);
  const y = (v: number) => (h - ((v - lo) / span) * h).toFixed(1);
  const eq = points.map((p, i) => `${i ? 'L' : 'M'}${x(i)},${y(p.equity)}`).join('');
  const dy = (v: number) => (ddLo < 0 ? (v / ddLo) * ddH : 0).toFixed(1);
  const dd = `M0,0${points.map((p, i) => `L${x(i)},${dy(p.ddPct)}`).join('')}L${w},0Z`;
  return { eq, dd, lo, hi, ddLo };
}

export const binLabel = (b: Bin): string => (b.lo == null ? `< ${b.hi}R` : b.hi == null ? `≥ ${b.lo}R` : `${b.lo}…${b.hi}`);

// ---------------------------------------------------------------- the trades

export type SortKey = 'day' | 'symbol' | 'r' | 'net' | 'rvol' | 'hold' | 'exit';

export function sortTrades(trades: readonly BtTrade[], key: SortKey, desc: boolean): BtTrade[] {
  const v = (t: BtTrade): number | string => (key === 'day' ? t.entryTs : key === 'symbol' ? t.symbol : key === 'r' ? t.r : key === 'net' ? t.net : key === 'rvol' ? t.rvol : key === 'hold' ? t.holdMin : t.exitReason);
  return [...trades].sort((a, b) => {
    const x = v(a);
    const y = v(b);
    const c = typeof x === 'string' ? x.localeCompare(y as string) : x - (y as number);
    return (desc ? -c : c) || a.entryTs - b.entryTs;
  });
}

/** A backtest trade as the journal's chart picture: the chart opens at its day with its entry, stop and sales drawn. */
export function pictureOfTrade(t: BtTrade, now: number): TradePicture | null {
  const leg = (l: Leg) => ({ ts: l.ts, qty: l.qty, price: l.price, expected: null, reason: l.kind, gap: false });
  return pictureOf(
    {
      market: `index:${t.symbol}`,
      symbol: t.symbol.replace(/_NS$/, ''),
      side: 'long',
      entryTime: t.entryTs,
      entryPrice: t.entryPrice,
      initialStop: t.initialStop,
      qty: t.qty,
      partials: t.legs.filter((l) => l.kind !== 'exit').map(leg),
      exits: t.legs.filter((l) => l.kind === 'exit').map(leg),
      exitTime: t.exitTs,
      status: 'closed',
      rMultiple: t.r,
      pnlNet: t.net,
      template: 'Edge Lab backtest',
      productPath: t.carried ? 'MIS→MTF' : 'MIS',
      exitReason: t.exitReason,
    },
    now,
  );
}

/** The weekday after `day` (`YYYY-MM-DD`): the session a list made at that close is for (exchange holidays not known here). */
export function nextSession(day: string): string {
  const d = new Date(`${day}T00:00:00Z`);
  if (Number.isNaN(d.getTime())) return day;
  // Not a weekend, nor one of NSE's trading holidays.
  do d.setUTCDate(d.getUTCDate() + 1);
  while (d.getUTCDay() === 0 || d.getUTCDay() === 6 || NSE_HOLIDAYS[d.toISOString().slice(0, 10)] !== undefined);
  return d.toISOString().slice(0, 10);
}
