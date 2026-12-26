/**
 * The Winner Study: one stock's trends over its 30-week average, as the server
 * finds them (crates/edgelab plans/winners/stock.rs, the Winners study's own
 * code), read with the owner's two limits — what rise makes a trend and not a
 * false start, how many weeks without a new high make a rest. Pure.
 */
import { isTimeframe } from './timeframes';
import type { CaseRow, Growth, MarketWeek as MarketDay, Outcome, SetupKind } from './winners';

export interface StockWeek {
  /** Its last session. A week still going is not among them. */
  day: string;
  price: [number, number, number, number];
  volume: number;
  average: number | null;
  pivots: number;
}
export interface TrendRow {
  start: string;
  end: string | null;
  ended: 'average' | 'gone' | 'open';
  top: string;
  /** From the start's close to the highest close, percent. */
  rise: number;
  weeksToTop: number;
  weeks: number;
  back: number | null;
  /** Pocket pivots in the ten weeks to the start, and from it to the top. */
  pivots: [number, number];
  setup: { day: string; kinds: SetupKind[]; traits: (number | null)[] } | null;
  case: CaseRow | null;
}
export interface History {
  symbol: string;
  sector: string | null;
  industry: string | null;
  from: string;
  to: string;
  weeks: StockWeek[];
  trends: TrendRow[];
  pivots: string[];
  quarters: Growth[];
  years: Growth[];
  now: (number | null)[] | null;
  torn: string[];
  /** Whether the market's figures are the newest: else the day before's, while today's are worked out. */
  fresh?: boolean;
}
export interface ListedCase {
  symbol: string;
  market: string;
  sector: string | null;
  setups: SetupKind[];
  start: string;
  setup: string;
  outcome: Outcome;
  rise: number;
}
export interface CaseList {
  run: string | null;
  to?: string;
  gone?: number;
  cases: ListedCase[];
}

/** `trend` rose to the limit; `false` ended without it; `early` has not, and is still over: too early to tell. */
export type TrendKind = 'trend' | 'false' | 'early';
export interface Rest {
  /** The last week with a new high, and the week of the next one, or the last week there is. */
  from: string;
  to: string;
  weeks: number;
  /** The lowest weekly close of it under the high, percent. */
  depth: number;
  high: number;
  low: number;
  /** Not over: no new high yet. */
  on: boolean;
}
export interface Trend extends TrendRow {
  kind: TrendKind;
  /** Of the trends alone. */
  n: number | null;
  rests: Rest[];
  /** Weeks closed under the average since the trend before it ended; and false starts since. */
  under: number;
  /** Nothing is known before the first of them: it was under for longer. */
  underMore: boolean;
  falseBefore: number;
}
export interface Stretch {
  kind: TrendKind | 'under';
  from: string;
  /** The week it ended on; none: it goes on. */
  to: string | null;
  weeks: number;
  trend: Trend | null;
}
export interface Reading {
  trends: Trend[];
  stretches: Stretch[];
}

const DAY = 86_400_000;
const days = (d: string) => Date.parse(`${d}T00:00:00Z`) / DAY;
/** The last day that is over where a replay stands: before the Indian date its next bar opens on. A day or week it is in the middle of,
 *  and a bar that is the first of a new day, know the day before and no more. `at`: that bar's open, ms. */
export const lastFinished = (at: number): string => new Date(Math.floor((at + 19_800_000) / DAY) * DAY - DAY).toISOString().slice(0, 10);
export const weeksBetween = (a: string, b: string): number => Math.round((days(b) - days(a)) / 7);

/** The rests on the way from a trend's start to its top, by weekly closes; of one still going, the one it is in too. */
export function restsOf(weeks: readonly StockWeek[], t: TrendRow, least: number): Rest[] {
  const out: Rest[] = [];
  const from = weeks.findIndex((w) => w.day === t.start);
  if (from < 0) return out;
  let high = from;
  const rest = (to: number, on: boolean) => {
    const part = weeks.slice(high, to + 1).map((w) => w.price[3]);
    const top = weeks[high]!.price[3];
    const low = Math.min(...part);
    out.push({ from: weeks[high]!.day, to: weeks[to]!.day, weeks: to - high, depth: (low / top - 1) * 100, high: top, low, on });
  };
  let last = from;
  for (let i = from + 1; i < weeks.length && (t.end === null || weeks[i]!.day <= t.end); i += 1) {
    last = i;
    if (weeks[i]!.price[3] <= weeks[high]!.price[3]) continue;
    if (i - high >= least) rest(i, false);
    high = i;
  }
  if (t.ended === 'open' && last - high >= least) rest(last, true);
  return out;
}

export function readTrends(h: Pick<History, 'weeks' | 'trends'>, limit: number, least: number): Reading {
  const trends: Trend[] = [];
  const stretches: Stretch[] = [];
  const first = h.weeks.findIndex((w) => w.average !== null);
  const at = new Map(h.weeks.map((w, i) => [w.day, i]));
  let [n, under, falses, since, seen] = [0, 0, 0, first, false];
  const below = (to: number) => {
    if (since < 0 || to <= since) return;
    under += to - since;
    const now = to === h.weeks.length;
    stretches.push({ kind: 'under', from: h.weeks[since]!.day, to: now ? null : h.weeks[to]!.day, weeks: to - since, trend: null });
  };
  for (const row of h.trends) {
    const start = at.get(row.start);
    if (start === undefined) continue;
    // The first weeks known may be over the average, of a trend that began before: not under it.
    if (!seen && first >= 0) while (since < start && h.weeks[since]!.price[3] >= (h.weeks[since]!.average ?? Infinity)) since += 1;
    below(start);
    const kind: TrendKind = row.rise >= limit ? 'trend' : row.ended === 'open' ? 'early' : 'false';
    const t: Trend = { ...row, kind, n: kind === 'trend' ? (n += 1) : null, rests: kind === 'false' ? [] : restsOf(h.weeks, row, least), under, underMore: !seen, falseBefore: falses };
    trends.push(t);
    const end = row.end === null ? h.weeks.length : (at.get(row.end) ?? h.weeks.length);
    stretches.push({ kind, from: row.start, to: row.end, weeks: Math.round(row.weeks), trend: t });
    since = end;
    if (kind === 'false') falses += 1;
    else [under, falses, seen] = [0, 0, true];
  }
  if (since < h.weeks.length && h.trends.at(-1)?.ended !== 'open' && h.trends.at(-1)?.ended !== 'gone') below(h.weeks.length);
  return { trends, stretches };
}

export function middle(l: readonly number[]): number | null {
  if (!l.length) return null;
  const s = [...l].sort((a, b) => a - b);
  const k = s.length >> 1;
  return s.length % 2 ? s[k]! : (s[k - 1]! + s[k]!) / 2;
}

export interface Behaviour {
  trends: number;
  falses: number;
  early: number;
  /** Of the trends that ended. */
  ended: number;
  rise: number | null;
  weeksToTop: number | null;
  back: number | null;
  rests: number;
  longest: Rest | null;
  deepest: Rest | null;
  under: Stretch | null;
}
/** How the stock has moved in all the years kept. */
export function behaviour(r: Reading): Behaviour {
  const real = r.trends.filter((t) => t.kind === 'trend');
  const over = real.filter((t) => t.ended !== 'open');
  const rests = real.flatMap((t) => t.rests);
  const most = <T>(l: readonly T[], by: (x: T) => number): T | null => l.reduce<T | null>((m, x) => (m === null || by(x) > by(m) ? x : m), null);
  return {
    trends: real.length,
    falses: r.trends.filter((t) => t.kind === 'false').length,
    early: r.trends.filter((t) => t.kind === 'early').length,
    ended: over.length,
    rise: middle(over.map((t) => t.rise)),
    weeksToTop: middle(over.map((t) => t.weeksToTop)),
    back: middle(over.flatMap((t) => (t.back === null ? [] : [t.back]))),
    rests: rests.length,
    longest: most(rests, (x) => x.weeks),
    deepest: most(rests, (x) => -x.depth),
    under: most(r.stretches.filter((s) => s.kind === 'under'), (s) => s.weeks),
  };
}

/** What a trend is called: `Trend 2`, or what it is instead. */
export const trendName = (t: Pick<Trend, 'n' | 'kind'>): string => (t.n !== null ? `Trend ${t.n}` : t.kind === 'early' ? 'Too early to tell' : 'False start');

// ---------------------------------------------------------------- the list

export interface ListFilter {
  text: string;
  outcome: '' | 'both' | Outcome;
  kind: '' | SetupKind;
  year: string;
  sector: string;
}
export const NO_FILTER: ListFilter = { text: '', outcome: 'both', kind: '', year: '', sector: '' };
export interface ListedStock {
  symbol: string;
  market: string;
  /** Its best trend of those asked for. */
  best: ListedCase;
  trends: number;
}
/** The stocks with a trend asked for, the furthest risen first; a stock once. */
export function stocksOf(cases: readonly ListedCase[], f: ListFilter): ListedStock[] {
  const text = f.text.trim().toUpperCase();
  const by = new Map<string, ListedStock>();
  for (const c of cases) {
    if (f.outcome === 'both' ? c.outcome !== 'winner' && c.outcome !== 'failure' : f.outcome && c.outcome !== f.outcome) continue;
    if ((f.kind && !c.setups.includes(f.kind)) || (f.year && !c.setup.startsWith(f.year)) || (f.sector && c.sector !== f.sector)) continue;
    if (text && !c.symbol.toUpperCase().includes(text) && !(c.sector ?? '').toUpperCase().includes(text)) continue;
    const s = by.get(c.market);
    if (!s) by.set(c.market, { symbol: c.symbol, market: c.market, best: c, trends: 1 });
    else {
      s.trends += 1;
      if (c.rise > s.best.rise) s.best = c;
    }
  }
  return [...by.values()].sort((a, b) => b.best.rise - a.best.rise || (a.symbol < b.symbol ? -1 : 1));
}

// ---------------------------------------------------------------- what the server says, checked

const isObj = (r: unknown): r is Record<string, unknown> => typeof r === 'object' && r !== null;
export const parseHistory = (r: unknown): History | null => (isObj(r) && Array.isArray(r.weeks) && Array.isArray(r.trends) && Array.isArray(r.pivots) && typeof r.to === 'string' ? (r as unknown as History) : null);
/** The market by the day: the very figures a setup's day is read with. */
export type { MarketDay };
type DayRow = [string, number | null, number | null, number | null, number, number];
export const marketRows = (rows: unknown): MarketDay[] | null => (Array.isArray(rows) ? (rows as DayRow[]).map(([day, above20, above50, above200, up4, down4]) => ({ day, above20, above50, above200, up4, down4 })) : null);
export const parseCases = (r: unknown): CaseList | null => (isObj(r) && Array.isArray(r.cases) ? (r as unknown as CaseList) : null);

// ---------------------------------------------------------------- what the panel keeps

export type Mode = 'whole' | 'trend' | 'eye';
export interface StudyPrefs {
  mode: Mode;
  market: string;
  /** The trend looked at, by the day it began. */
  pick: string | null;
  list: boolean;
  facts: boolean;
  table: boolean;
  filter: ListFilter;
  /** Its chart's own settings, as a chart in the layout has them. */
  chart: Record<string, unknown>;
}
const CHART_FIELDS = { timeframe: 'string', studies: 'string', hidden: 'string', removed: 'string', paneWeights: 'string', log: 'boolean', legendShut: 'boolean', infoShut: 'boolean', line: 'boolean', bars: 'boolean', volCandles: 'boolean', barHlc: 'boolean', barVol: 'boolean', axisLeft: 'boolean', pct: 'boolean', invert: 'boolean', pctApart: 'boolean', paneShut: 'string', paneMax: 'string' } as const;
/** What a chart opened here begins with: candles, volume and the trends. */
export const CHART_START = { timeframe: '1d', studies: '', hidden: 'ribbon,ema200,liquidations,@info', removed: 'ribbon,ema200,liquidations,@info', log: true, legendShut: false, infoShut: true, chartTheme: { trends: '1', trades: '0', mine: '0', events: '0' } };
/** A stock whose trends can be read: NSE's and BSE's. */
export const STOCK = /^index:[A-Z0-9&_.-]+_(NS|BO)$/;
/** What was kept, every value checked; `from` the stock in use elsewhere. */
export function readStudy(raw: unknown, from: string): StudyPrefs {
  const r = isObj(raw) ? raw : {};
  const f = isObj(r.filter) ? r.filter : {};
  const word = (v: unknown) => (typeof v === 'string' && v.length <= 60 ? v : '');
  const c = isObj(r.chart) ? r.chart : {};
  const chart: Record<string, unknown> = { ...CHART_START };
  for (const [k, t] of Object.entries(CHART_FIELDS)) if (typeof c[k] === t) chart[k] = c[k];
  if (isObj(c.studyStyles)) chart.studyStyles = c.studyStyles;
  if (isObj(c.chartTheme)) chart.chartTheme = Object.fromEntries(Object.entries(c.chartTheme).filter(([, v]) => typeof v === 'string' && v.length <= 40));
  chart.chartTheme = { ...(chart.chartTheme as object), trends: '1' };
  if (!isTimeframe(chart.timeframe)) chart.timeframe = CHART_START.timeframe;
  return {
    mode: r.mode === 'trend' || r.mode === 'eye' ? r.mode : 'whole',
    market: typeof r.market === 'string' && STOCK.test(r.market) ? r.market : STOCK.test(from) ? from : '',
    pick: typeof r.pick === 'string' && /^\d{4}-\d{2}-\d{2}$/.test(r.pick) ? r.pick : null,
    list: r.list !== false,
    facts: r.facts !== false,
    table: r.table !== false,
    filter: {
      text: word(f.text),
      outcome: ['', 'winner', 'failure', 'between', 'open'].includes(f.outcome as string) ? (f.outcome as ListFilter['outcome']) : 'both',
      kind: ['trend-template', 'flat-base', 'vcp'].includes(f.kind as string) ? (f.kind as SetupKind) : '',
      year: word(f.year),
      sector: word(f.sector),
    },
    chart,
  };
}
export const chartOf = (p: Record<string, unknown>): Record<string, unknown> => Object.fromEntries([...Object.keys(CHART_FIELDS), 'studyStyles', 'chartTheme'].flatMap((k) => (p[k] === undefined ? [] : [[k, p[k]]])));
