/**
 * Edge Lab's client: the `/api/edgelab/*` calls (the owner's alone), the
 * shapes they answer with, and the pure helpers the panel draws with
 * (variants from the toggles, the equity and drawdown paths, sorting, a trade
 * as the journal's chart picture). The panel is panels/EdgeLabPanel; the
 * backtester and its assumptions are docs/edgelab/design.md.
 */
import type { EntryPlan } from './my-entry';
import type { PartsResult } from './parts';
import type { ExitPlan } from './my-exit';
import type { SwingPlans } from './swing-plans';
import { NSE_HOLIDAYS } from './market-clock';
import { authHeaders } from './owner';
import { mergePlan, reasonOf, troubleOf, type PlanEntry, type Result } from './trade';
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

export type Mode = 'universe' | 'shortlists' | 'momentum' | 'plans' | 'exitPlan' | 'entryPlan' | 'parts';
export type OrbStop = { kind: 'orLow' } | { kind: 'atrFrac'; frac: number };
export type DipTrigger = { kind: 'downDays'; n: number } | { kind: 'rsi2'; below: number };
export type DipEntry = { kind: 'open' } | { kind: 'limitBelow'; pct: number };
export type DipStop = { kind: 'pullbackLow' } | { kind: 'atr'; mult: number };
export type Model =
  | { kind: 'pdh' }
  | { kind: 'orb'; minutes: number; topK: number; requireUp: boolean; stop: OrbStop }
  | { kind: 'dip'; trigger: DipTrigger; entry: DipEntry; stop: DipStop; exitMa: number; maxDays: number; mtf: boolean };
export type ExitVariant = { kind: 'rulebook' } | { kind: 'holdClose' } | { kind: 'trailOnly' } | { kind: 'wideTrail'; atrMult: number };

/** How a 5-min bar reaching both the stop and something better is filled: by its colour, or the stop first. */
export type FillRule = 'default' | 'stopFirst';

/** A stress test of the fills: the fill rule and a multiple of the run's slippage. */
export interface Stress {
  fill: FillRule;
  slippageMult: number;
}

export const NO_STRESS: Stress = { fill: 'default', slippageMult: 1 };

/** The slippage multiples the forms offer. */
export const SLIP_MULTS = [1, 2, 3] as const;

/** In words, as the server names a column's stress (`stop first · 2× slippage`); null: none. */
export function stressLabel(s: Stress | null | undefined): string | null {
  if (!s) return null;
  const parts: string[] = [];
  if (s.fill === 'stopFirst') parts.push('stop first');
  if (Math.abs(s.slippageMult - 1) > 1e-9) parts.push(`${s.slippageMult}× slippage`);
  return parts.length ? parts.join(' · ') : null;
}

/** An entry model with the exits it runs with: a family of the matrix's columns. */
export interface ModelSpec {
  id: string;
  label: string;
  model: Model;
  exits: ExitVariant[];
  /** Its own stress test (the run's applies too, the stricter); none: the default fills. */
  stress?: Stress;
}

export interface ShortlistConfig {
  screens: string[];
  models: ModelSpec[];
  minTrades: number;
  familyAlpha: number;
  /** Each screen also run as this many of its day's strongest names, and its weakest; none: whole lists only. */
  strongest?: number | null;
}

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
  shortlist?: ShortlistConfig;
  momentum?: MomentumConfig;
  /** The account the swing plans are traded as. */
  plans?: { capital: number; riskPct: number };
  setup: string;
  variants: Variant[];
  from: string | null;
  to: string | null;
  settings: RunSettings;
  maxTradesPerDay: number;
  slippagePct: number;
  /** The run's stress test of every book's fills; old runs have none. */
  stress?: Stress;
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
  /** ₹ given up to slippage (in the prices, so already in net); old runs: none. */
  slippage?: number | null;
  /** The average trade's charges, interest and slippage in R; old runs: none. */
  costR?: number | null;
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
  seR?: number | null;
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
  /** Shortlists: the stock's place on its list that day; ORB: its opening range's volume over the usual. */
  rank?: number | null;
  orRvol?: number | null;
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
  stopsPlaced?: number;
  untriggered?: number;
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
  /** A shortlist pair keeps its latest trades: the figures are on this many. */
  tradesTotal?: number | null;
}

// ---- the shortlist mode's matrix

export interface RowInfo {
  id: string;
  name: string;
  group: string;
  daysWithNames: number;
  avgNames: number;
  /** A run that tested strength: the screen, and the part of its list this row trades. */
  screen?: string;
  part?: 'whole' | 'strongest' | 'weakest';
}

/** A list traded one way over the days compared: whole, its strongest or its weakest. */
export interface StrengthSide {
  trades: number;
  /** The days it entered on. */
  entryDays: number;
  expectancyR: number;
  winRate: number;
  profitFactor: number | null;
  net: number;
  maxDdPct: number;
  maxDdR: number;
}

/** A screen × entry's strongest names against its whole list and its weakest. */
export interface StrengthPair {
  row: number;
  col: number;
  /** Sessions whose list was longer than what is kept, of those with any name. */
  days: number;
  listDays: number;
  strongest: StrengthSide;
  whole: StrengthSide;
  weakest: StrengthSide;
  /** The strongest less the weakest, and less the whole list. */
  vsWeakest: StrengthGap;
  vsWhole: StrengthGap;
  verdict: Verdict;
}

export interface StrengthGap {
  diffR: number;
  ci90: [number, number] | null;
  oosDiffR: number | null;
  pValue: number | null;
  holm: boolean;
}

export interface StrengthReport {
  keep: number;
  verdict: Verdict;
  pairs: StrengthPair[];
}

export interface ColInfo {
  id: string;
  model: string;
  exit: string | null;
  label: string;
  /** The stress test its books ran with, in words; none: the default fills. */
  stress?: string | null;
}

export interface Cell {
  pair: string;
  row: number;
  col: number;
  trades: number;
  winRate: number;
  expectancyR: number;
  /** Net ₹ after every cost, the whole period. */
  net: number;
  /** The average trade's costs in R; old runs: none. */
  costR?: number | null;
  ci90: [number, number] | null;
  ciAdj: [number, number] | null;
  pValue: number | null;
  holm: boolean;
  inExpectancyR: number;
  oosTrades: number;
  oosExpectancyR: number;
  verdict: Verdict;
}

export interface Matrix {
  rows: RowInfo[];
  cols: ColInfo[];
  cells: Cell[];
  pairs: number;
  judged: number;
  minTrades: number;
  familyAlpha: number;
  expectedFalse: number;
  naiveEdges: number;
  edges: number;
  method: string;
  /** Whether strength ordered the trades, where the run tested it. */
  strength?: StrengthReport | null;
}

// ---- the momentum mode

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
  mode?: Mode;
  matrix?: Matrix | null;
  momentum?: MomentumResult | null;
  /** The swing plans' answer (lib/swing-plans). */
  plans?: SwingPlans | null;
  /** My exit plan's (lib/my-exit). */
  exitPlan?: ExitPlan | null;
  /** My entry and exit's (lib/my-entry). */
  entryPlan?: EntryPlan | null;
  /** Buying in parts's (lib/parts). */
  parts?: PartsResult | null;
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
  mode?: Mode;
  pairs?: number | null;
  judged?: number | null;
  edges?: number | null;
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

export interface ScreenInfo {
  id: string;
  name: string;
  group: string;
  about: string;
  bearish?: boolean;
  untestable?: string | null;
  default: boolean;
}

export interface ExitInfo {
  exit: ExitVariant;
  id: string;
  label: string;
  help: string;
}

export interface Setups {
  setups: SetupInfo[];
  filters: { filter: Filter; label: string; fundamentals: boolean }[];
  defaults: RunConfig;
  screens?: ScreenInfo[];
  models?: ModelSpec[];
  modelHelp?: Record<string, string>;
  exits?: ExitInfo[];
  momentum?: MomentumConfig;
}

/** A passing pair's names for the next session (`GET /today/pairs`). */
export interface TodayPair {
  pair: string;
  screen: string;
  screenName: string;
  column: string;
  label: string;
  intraday: boolean;
  trades: number;
  expectancyR: number;
  winRate: number;
  ci90: [number, number] | null;
  ciAdj: [number, number] | null;
  oosTrades: number;
  oosExpectancyR: number;
  verdict: Verdict;
  names: { symbol: string; ticker: string; rank: number; close: number | null; signal: boolean | null }[];
}

export interface TodayPairs {
  run: { id: string; finishedAt: number | null; from: string | null; to: string | null; pairs: number; judged: number; edges: number; expectedFalse: number } | null;
  asOf?: string | null;
  pairs: TodayPair[];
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
export const parseVariant = (r: unknown): VariantResult | null => (has(r, 'id', 'summary', 'trades', 'curve') && Array.isArray((r as VariantResult).trades) ? (r as unknown as VariantResult) : null);
export const parseTodayPairs = (r: unknown): TodayPairs | null => (isObj(r) && Array.isArray(r.pairs) ? (r as unknown as TodayPairs) : null);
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
  pair: (id: string, pair: string, f?: typeof fetch) => elcall(`/runs/${enc(id)}/pairs/${enc(pair)}`, {}, parseVariant, f),
  todayPairs: (f?: typeof fetch) => elcall('/today/pairs', {}, parseTodayPairs, f),
};

// ---------------------------------------------------------------- shortlists and momentum

/** An exit's column id, as the server names it (`rb`, `close`, `trail`, `wide20`). */
export function exitId(e: ExitVariant): string {
  switch (e.kind) {
    case 'rulebook': return 'rb';
    case 'holdClose': return 'close';
    case 'trailOnly': return 'trail';
    case 'wideTrail': return `wide${Math.round(e.atrMult * 10)}`;
  }
}

export function exitLabel(e: ExitVariant): string {
  switch (e.kind) {
    case 'rulebook': return 'rulebook exits';
    case 'holdClose': return 'hold to close';
    case 'trailOnly': return 'trail only';
    case 'wideTrail': return `wide trail ${e.atrMult}×ATR`;
  }
}

/** A model's columns: one per exit for an intraday model (the rulebook's when none), one for the dip. */
export function columnsOf(models: readonly ModelSpec[]): { id: string; label: string }[] {
  const out: { id: string; label: string }[] = [];
  for (const m of models) {
    if (m.model.kind === 'dip') {
      out.push({ id: m.id, label: m.label });
      continue;
    }
    const exits = m.exits.length ? m.exits : [{ kind: 'rulebook' } as ExitVariant];
    for (const e of exits) out.push({ id: `${m.id}.${exitId(e)}`, label: `${m.label} · ${exitLabel(e)}` });
  }
  return out;
}

/** Screen × column pairs a run would test: three for each screen when its strongest and weakest names run too. */
export const pairCount = (screens: number, models: readonly ModelSpec[], strongest = false): number => screens * (strongest ? 3 : 1) * columnsOf(models).length;

/** The strength test's verdict, in a word or two. */
export const STRENGTH_WORD: Record<string, string> = { edge: 'Strength helps', orders: 'In order, not better', noEdge: 'No help', decays: 'Did not hold', inconclusive: 'Not proven', insufficient: 'Too thin' };

/** Pairs with no edge whose 90% interval still clears zero, on average: 5% of those tested. */
export const expectedFalse = (pairs: number): number => 0.05 * pairs;

/** The screens' groups in the panel's order. */
export const SCREEN_GROUPS = ['Best', 'Minervini', 'Stockbee', 'Relative strength', 'Delivery', 'Classic', 'Growth', 'Yours', 'Universe'];

export function groupScreens(screens: readonly ScreenInfo[]): { group: string; screens: ScreenInfo[] }[] {
  const by = new Map<string, ScreenInfo[]>();
  for (const s of screens) by.set(s.group, [...(by.get(s.group) ?? []), s]);
  const order = [...SCREEN_GROUPS, ...[...by.keys()].filter((g) => !SCREEN_GROUPS.includes(g))];
  return order.filter((g) => by.has(g)).map((g) => ({ group: g, screens: by.get(g)! }));
}

/** The default screens: long-bias and testable. */
export const defaultScreens = (screens: readonly ScreenInfo[]): string[] => screens.filter((s) => s.default && !s.untestable).map((s) => s.id);

/** The matrix's cells by row and column. */
export function cellGrid(m: Matrix): (Cell | null)[][] {
  const g: (Cell | null)[][] = m.rows.map(() => m.cols.map(() => null));
  for (const c of m.cells) if (g[c.row] && c.col < m.cols.length) g[c.row]![c.col] = c;
  return g;
}

/** The rows grouped as the run form groups the screens, in the run's order within a group. */
export function matrixGroups(m: Matrix): { group: string; rows: number[] }[] {
  const by = new Map<string, number[]>();
  m.rows.forEach((r, i) => by.set(r.group, [...(by.get(r.group) ?? []), i]));
  const order = [...SCREEN_GROUPS, ...[...by.keys()].filter((g) => !SCREEN_GROUPS.includes(g))];
  return order.filter((g) => by.has(g)).map((g) => ({ group: g, rows: by.get(g)! }));
}

/** A cell's colour: the verdict's, shaded by how far its expectancy is from zero (0.4R full). */
export function cellShade(c: Cell): { tone: string; alpha: number } {
  const tone = VERDICT_TONE[c.verdict.kind] ?? 'flat';
  if (c.verdict.kind === 'insufficient') return { tone: 'flat', alpha: 0 };
  return { tone: c.expectancyR > 0 ? (tone === 'pos' ? 'pos' : 'warn') : 'neg', alpha: Math.min(1, Math.abs(c.expectancyR) / 0.4) };
}

/** A cell's average net ₹ a trade (its net over its trades). */
export const perTradeRs = (c: { net: number; trades: number }): number => (c.trades > 0 ? c.net / c.trades : 0);

/** All costs paid: charges, MTF interest and slippage (old runs: without slippage, which they did not count). */
export const allCosts = (s: Summary): number => s.charges + s.interest + (s.slippage ?? 0);

/** In words: the cell's figures for its tooltip. */
export function cellTip(c: Cell, row: RowInfo, col: ColInfo): string {
  const ci = c.ci90 ? ` · 90% ${rTxt(c.ci90[0])}…${rTxt(c.ci90[1])}` : '';
  const adj = c.ciAdj ? ` · corrected ${rTxt(c.ciAdj[0])}…${rTxt(c.ciAdj[1])}` : '';
  const stress = col.stress ? ` (${col.stress})` : '';
  const costs = c.costR == null ? '' : `, costs ${rTxt(c.costR)} a trade`;
  return `${row.name} × ${col.label}${stress}: ${c.trades} trades, ${rTxt(c.expectancyR)}/trade (${rsTxt(perTradeRs(c))}), ${rsTxt(c.net)} net in all${costs}${ci}${adj}; out of sample ${rTxt(c.oosExpectancyR)} over ${c.oosTrades}. ${c.verdict.text}`;
}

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

/** The momentum table's rows: label, tip, and the figure of a series' metrics. */
/** A momentum run's warnings shown above its view: all but survivorship, which the view shows itself (e.g. a benchmark left out). */
export const momentumWarnings = (warnings: readonly string[] | undefined): string[] => (warnings ?? []).filter((w) => !w.startsWith('Survivorship'));

export const MOMENTUM_ROWS: { label: string; tip: string; of: (m: Metrics) => string; tone?: (m: Metrics) => string }[] = [
  { label: 'CAGR', tip: 'Compound annual growth over the period', of: (m) => pctTxt(m.cagrPct, 1, true), tone: (m) => toneOf(m.cagrPct) },
  { label: 'Total return', tip: 'From the start to the end', of: (m) => pctTxt(m.totalReturnPct, 0, true), tone: (m) => toneOf(m.totalReturnPct) },
  { label: 'Volatility', tip: "Daily returns' standard deviation, a year", of: (m) => pctTxt(m.volPct, 1) },
  { label: 'Sharpe', tip: 'Return above the risk-free rate over volatility', of: (m) => (m.sharpe == null ? '–' : m.sharpe.toFixed(2)) },
  { label: 'Sortino', tip: 'Return above the risk-free rate over downside volatility', of: (m) => (m.sortino == null ? '–' : m.sortino.toFixed(2)) },
  { label: 'Max drawdown', tip: 'The deepest fall from a peak', of: (m) => pctTxt(-m.maxDdPct, 1), tone: () => 'neg' },
  { label: 'Worst month', tip: 'The worst calendar month', of: (m) => pctTxt(m.worstMonthPct, 1, true), tone: (m) => toneOf(m.worstMonthPct) },
  { label: 'Best month', tip: 'The best calendar month', of: (m) => pctTxt(m.bestMonthPct, 1, true) },
  { label: 'Months up', tip: 'Share of months that gained', of: (m) => pctTxt(m.monthsUpPct, 0) },
  { label: 'Months beating NIFTY', tip: 'Share of months better than NIFTY 50', of: (m) => pctTxt(m.monthsBeatPct, 0) },
  { label: 'Turnover / year', tip: 'Half of everything bought and sold, over the average equity', of: (m) => pctTxt(m.turnoverPct, 0) },
  { label: 'Costs', tip: 'Charges paid (slippage is in the prices)', of: (m) => (m.costs == null ? '–' : rsTxt(-m.costs)) },
];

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
 * mode, product and place on the bench; new ones come in as **confirm** (a ticket asks before
 * anything is bought, whatever the day's default mode), product auto.
 */
export function planWithPicks(current: readonly PlanEntry[], markets: readonly string[]): PlanEntry[] {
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

export const VERDICT_TONE: Record<string, 'pos' | 'neg' | 'warn' | 'flat'> = { edge: 'pos', noEdge: 'neg', decays: 'warn', orders: 'warn', inconclusive: 'warn', insufficient: 'flat' };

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
  timeExit: 'Time exit',
  maExit: 'Close over 5-day',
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
  { key: 'rank', label: 'List rank' },
  { key: 'orRvol', label: 'OR RVol' },
];

/** A breakdown row's key in words: exit reasons named, `carried, then stop` too. */
export function rowKey(table: string, key: string): string {
  if (table === 'exit') {
    const m = /^carried, then (.+)$/.exec(key);
    return m ? `Carried → ${EXIT_TEXT[m[1]!] ?? m[1]}` : (EXIT_TEXT[key] ?? key);
  }
  if (table === 'stopBasis') return ({ dayLow: "Day's low", minPct: '1% floor', atr: '0.5× ATR', atrMult: 'k × ATR', orLow: "Range's low", atrFrac: 'ATR fraction', pullbackLow: "Pullback's low" } as Record<string, string>)[key] ?? key;
  return key;
}

export function progressTxt(p: Progress | null | undefined): string {
  if (!p) return 'Starting…';
  if (p.phase === 'lists') return `Building the screens' lists: ${p.done} of ${p.total} days`;
  if (p.phase === 'prepare') return `Reading daily bars: ${p.done} of ${p.total} stocks`;
  if (p.phase === 'simulate') return `Simulating ${p.day ?? ''}: session ${p.done} of ${p.total} · ${p.trades} trades so far`;
  if (p.phase === 'done') return 'Finishing…';
  const own = PLAN_PHASES[p.phase];
  if (own) return own[0].replace('{0}', String(p.done)).replace('{1}', String(p.total));
  return 'Queued…';
}

/** The swing plans' steps: their words, and the parts of the whole they begin and end at. */
const PLAN_PHASES: Record<string, [string, number, number]> = {
  delisted: ['Reading the companies that no longer trade…', 0, 0.2],
  entries: ['Finding the entries: {0} of {1} stocks', 0.2, 0.4],
  exits: ['Trying the exits: {0} of {1} stocks', 0.4, 0.7],
  building: ['Trying the ways to put the money in: {0} of {1} stocks', 0.7, 0.8],
  account: ['Trading it as an account…', 0.8, 0.9],
  earlier: ['Looking at the years before 2018…', 0.9, 1],
  // My exit plan's own, after the first.
  draws: ['Finding strong stocks: {0} of {1}', 0.2, 0.5],
  myexits: ['Selling by your plan and the others: {0} of {1} stocks', 0.5, 0.85],
  setups: ['Finding your setups: {0} of {1} stocks', 0.2, 0.5],
  mysetups: ['Buying and selling them your way: {0} of {1} stocks', 0.5, 0.85],
  parts: ['Buying and selling them in ten ways: {0} of {1} stocks', 0.5, 0.8],
  myaccount: ['Trading it as an account…', 0.85, 1],
};

export const progressFrac = (p: Progress | null | undefined): number => {
  const own = p && PLAN_PHASES[p.phase];
  return own ? own[1] + (own[2] - own[1]) * (p.total > 0 ? p.done / p.total : 0) : stepFrac(p);
};
const stepFrac = (p: Progress | null | undefined): number => (!p || p.total <= 0 ? 0 : p.phase === 'lists' ? 0.1 * (p.done / p.total) : p.phase === 'prepare' ? 0.1 + 0.1 * (p.done / p.total) : p.phase === 'simulate' ? 0.2 + 0.8 * (p.done / p.total) : p.phase === 'done' ? 1 : 0);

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
