/**
 * The exit test's two later parts, their shapes and words (Holdings → Analytics →
 * Exit test): ways to build a position (crates/edgelab building.rs), on the
 * owner's own first buys and on every start of an uptrend, and how long uptrends
 * last (uptrends.rs). As in lib/exit-test, what the page and the export both say
 * is here, as sentences with values for lib/i18n `tlf`. Pure.
 */
import { type Finding, signedPct } from './trade-analytics';

// ---------------------------------------------------------------- shapes

export type PlanId = 'once' | 'daily' | 'steps' | 'both' | 'above';
export type HeldId = 'stop' | 'held6' | 'held12';

export interface PlanRow {
  id: PlanId;
  /** Percent of the money planned. */
  ret: number;
  median: number;
  won: number;
  /** Everything made, in percent of everything put in. */
  onPut: number;
  put: number;
  /** The average price paid over the first. */
  cost: number;
  fall: number;
  deepest: number;
  fallOnPut: number;
  stopped: number;
  orders: number;
  charges: number;
  gap: number | null;
  ci90: [number, number] | null;
  halves: [number | null, number | null];
  verdict: 'higher' | 'lower' | 'luck' | 'few' | '';
  fallGap: number | null;
  fallCi90: [number, number] | null;
  fallVerdict: 'larger' | 'smaller' | 'luck' | 'few' | '';
}
export interface BuildReading {
  id: HeldId;
  n: number;
  young: number;
  plans: PlanRow[];
}
export interface Built {
  /** ₹ planned for each case. */
  planned: number;
  cases: number;
  readings: BuildReading[];
}

export interface TrendRow {
  n: number;
  running: number;
  /** Percent still running after each of `MONTHS`. */
  alive: (number | null)[];
  /** Sessions. */
  middle: number | null;
  old: number;
  gain: number | null;
  gainAvg: number | null;
  peak: number | null;
  peakAvg: number | null;
  half: number | null;
  double: number | null;
}
export interface Pulls {
  trends: number;
  any: number | null;
  middle: number | null;
  each: number | null;
  aYear: number | null;
  depth: [number, number, number] | null;
  days: [number, number] | null;
  deepest: number | null;
  last: number | null;
}
export interface TrendStop {
  trail: boolean;
  pct: number;
  sold: number | null;
  cut: number | null;
  with: number | null;
  without: number | null;
}
export interface TrendReading {
  id: 'cross' | 'fall30';
  all: TrendRow;
  long: Pulls;
  failed: Pulls;
  open: number;
  stops: TrendStop[];
  rises: TrendRow[];
  years: [number, TrendRow][];
  /** Percent of those of 12 months ago or more that ran past them. */
  year: number;
  ci90: [number, number] | null;
  verdict: 'most' | 'fewer' | 'unclear' | 'few';
}
export interface Rise {
  n: number;
  avg: number | null;
  median: number | null;
  over: number | null;
  fall: [number, number] | null;
  under: number | null;
  gap: number | null;
  verdict: 'up' | 'down' | 'luck' | 'few' | '';
  fallGap: number | null;
  fallVerdict: 'up' | 'down' | 'luck' | 'few' | '';
}
export interface Trends {
  stocks: number;
  known: number;
  starts: number;
  inside: number;
  from: string | null;
  to: string | null;
  readings: TrendReading[];
  rises: Rise[];
  build: Built;
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
export const isBuilt = (v: unknown): v is Built => isObj(v) && Array.isArray(v.readings) && v.readings.length === 3;
export function readTrends(raw: unknown): Trends | null {
  const o = raw as Trends | null;
  return isObj(o) && Array.isArray(o.readings) && o.readings.length === 2 && Array.isArray(o.rises) && isBuilt(o.build) ? o : null;
}

// ---------------------------------------------------------------- words

export const MONTHS = [3, 6, 12, 18, 24] as const;
/** Sessions in months of 21, as the server counts them. */
export const months = (sessions: number | null) => (sessions === null ? null : sessions / 21);

export const PLANS: Record<PlanId, { name: string; about: string }> = {
  once: { name: 'All on day one', about: 'Invests all the planned money at the first price' },
  daily: { name: 'Every day for 40 sessions', about: 'Invests 1/40 of the money in each of 40 sessions, starting on day one' },
  steps: { name: '40%, more as it rises', about: 'Invests 40% on day one, 30% after the first close 10% above the first price, and 30% after the first close 20% above it' },
  both: { name: '40%, then every day', about: 'Invests 40% on day one and the rest in equal parts over the next 40 sessions' },
  above: { name: '40%, then days above your average', about: 'Invests 40% on day one and the rest in equal parts over the next 40 sessions. It skips a day’s part for good if the previous close was below your average price.' },
};
export const HELD: Record<HeldId, { name: string; about: string }> = {
  stop: { name: '15% stop', about: 'Sells everything after a close 15% or more below the average price paid. Otherwise it holds for 12 months.' },
  held6: { name: 'Held 6 months', about: 'Holds without selling and measures the value after 126 sessions' },
  held12: { name: 'Held 12 months', about: 'Holds without selling and measures the value after 252 sessions' },
};
export const RETURN: Record<Exclude<PlanRow['verdict'], ''>, string> = { higher: 'Clearly higher', lower: 'Clearly lower', luck: 'Could be luck', few: 'Too few to judge' };
export const RISK: Record<Exclude<PlanRow['fallVerdict'], ''>, string> = { smaller: 'Clearly smaller', larger: 'Clearly larger', luck: 'Could be luck', few: 'Too few to judge' };
export const ENDS: Record<TrendReading['id'], { name: string; about: string }> = {
  cross: { name: 'Until the averages cross back', about: 'The trend ends at the first close with the 50-day average below the 200-day average' },
  fall30: { name: 'Until 30% off its high', about: 'The trend ends at the first close 30% or more below the highest close since it started' },
};
export const RISES = ['Up less than 50% in the year before', 'Up 50% to 100%', 'Up 100% to 200%', 'Up over 200%'] as const;
export const APART: Record<Exclude<Rise['verdict'], ''>, string> = { up: 'Clearly higher', down: 'Clearly lower', luck: 'Could be luck', few: 'Too few to judge' };

const points = (v: number | null) => signedPct(v).replace('%', '');
const whole = (v: number | null) => (v === null ? '–' : `${Math.round(v)}%`);
const one = (v: number | null) => (v === null ? '–' : v.toFixed(1));

/** Which way in was the lower risk and which the lower return, in one reading. */
export function buildFindings(r: BuildReading): Finding[] {
  const once = r.plans[0];
  if (!once) return [];
  const rest = r.plans.slice(1);
  const out: Finding[] = [];
  const list = (l: PlanRow[], v: (p: PlanRow) => number | null) => l.map((p) => `${PLANS[p.id].name} (${points(v(p))})`).join('; ');
  if (rest.every((p) => p.verdict === 'few' && p.fallVerdict === 'few'))
    out.push({ text: 'With {0} cases, begun in a few stretches of time, no way of building a position can be told from another by more than luck. The figures below are what happened.', values: [r.n] });
  else {
    const of = <K extends 'verdict' | 'fallVerdict'>(k: K, v: PlanRow[K]) => rest.filter((p) => p[k] === v);
    const [lower, higher] = [of('verdict', 'lower'), of('verdict', 'higher')];
    const [smaller, larger] = [of('fallVerdict', 'smaller'), of('fallVerdict', 'larger')];
    if (lower.length) out.push({ text: 'Lower return than all on day one, clearly, in points of the money planned: {0}.', values: [list(lower, (p) => p.gap)] });
    if (higher.length) out.push({ text: 'Higher return than all on day one, clearly, in points of the money planned: {0}.', values: [list(higher, (p) => p.gap)] });
    if (!lower.length && !higher.length) out.push({ text: 'No way of building the position clearly earned more or less than all on day one: the differences could be luck.', values: [] });
    if (smaller.length) out.push({ text: 'Lower risk, clearly, by the worst fall in points of the money planned: {0}.', values: [list(smaller, (p) => p.fallGap)] });
    if (larger.length) out.push({ text: 'Higher risk, clearly, by the worst fall in points of the money planned: {0}.', values: [list(larger, (p) => p.fallGap)] });
    const both = lower.filter((p) => smaller.includes(p));
    if (both.length) out.push({ text: 'So these were both the lower risk and the lower return: {0}. Money kept back neither falls nor earns.', values: [both.map((p) => PLANS[p.id].name).join('; ')] });
  }
  const daily = r.plans.find((p) => p.id === 'daily');
  if (daily)
    out.push({
      text: daily.cost > 0 ? 'Buying every day did not even the price out downwards: the average price paid ended {0} above the first day’s, as prices were higher on average while it was bought.' : 'Buying every day did lower the price: the average price paid ended {0} below the first day’s.',
      values: [one(Math.abs(daily.cost)) + '%'],
    });
  const mix = r.plans.find((p) => p.id === 'both');
  if (mix && daily)
    out.push({
      text: 'For every 100 rupees put in, the worst fall was {0} with all on day one, {1} every day and {2} with 40% first and the rest daily; and what was made {3}, {4} and {5}.',
      values: [one(once.fallOnPut), one(daily.fallOnPut), one(mix.fallOnPut), one(once.onPut), one(daily.onPut), one(mix.onPut)],
    });
  return out;
}

/** The owner's claim on uptrends, answered. */
export function trendFindings(t: Trends): Finding[] {
  const out: Finding[] = [];
  const v = t.readings.map((r) => r.verdict);
  if (!t.starts) return [{ text: 'No start of an uptrend is known here yet: a stock needs a year and a half of prices before one.', values: [] }];
  const claim = v.every((x) => x === 'most')
    ? 'Your claim holds: clearly more than half of the uptrends here still ran after 12 months, however their end is read.'
    : v.every((x) => x === 'fewer')
      ? 'Your claim does not hold: clearly fewer than half of the uptrends here lasted 12 months, however their end is read. The ones that run for one to two years are the ones remembered.'
      : v.every((x) => x === 'few')
        ? 'Too little history to say whether uptrends generally last a year: they began in too few separate stretches of time.'
        : v.includes('most') && v.includes('fewer')
          ? 'Your claim depends on what ends a trend: more than half lasted 12 months by one reading and fewer than half by the other.'
          : 'Your claim is not settled by this: whether more or fewer than half last 12 months is not clear in both readings.';
  out.push({ text: claim, values: [] });
  for (const r of t.readings) {
    const values = [ENDS[r.id].name, whole(r.all.alive[2] ?? null), whole(r.all.alive[4] ?? null)];
    if (r.all.middle === null) out.push({ text: '{0}: {1} still ran after 12 months and {2} after 24. More than half still run, so there is no middle length yet.', values });
    else out.push({ text: '{0}: {1} still ran after 12 months and {2} after 24. The middle one lasted {3} months.', values: [...values, one(months(r.all.middle))] });
  }
  // The first reading: its end is not itself a fall.
  const r = t.readings[0]!;
  if (r.long.depth && r.long.days)
    out.push({
      text: 'Pullbacks, yes: of the trends that lasted 12 months or more, {0} had a fall of 5% or more and a new high after it, {1} in the middle one. Half of these falls were {2} or deeper, one in ten {3} or deeper, and half took {4} sessions or more to a new high.',
      values: [whole(r.long.any), r.long.middle ?? 0, `${one(r.long.depth[0])}%`, `${one(r.long.depth[2])}%`, Math.round(r.long.days[0])],
    });
  const stop = (pct: number, trail: boolean) => r.stops.find((s) => s.pct === pct && s.trail === trail);
  const [a, b, c] = [stop(8, false), stop(10, false), stop(20, false)];
  if (a?.sold != null && b?.sold != null && c?.sold != null)
    out.push({
      text: 'A first stop under the start price, 8%, 10% or 20%: it would have sold {0}, {1} or {2} of the trends that went on to last 12 months, and cut {3}, {4} or {5} of those that failed before they ended.',
      values: [whole(a.sold), whole(b.sold), whole(c.sold), whole(a.cut), whole(b.cut), whole(c.cut)],
    });
  const top = t.rises[3];
  if (top?.n) {
    const said = top.verdict === 'up' ? 'clearly more' : top.verdict === 'down' ? 'clearly less' : top.verdict === 'luck' ? 'a difference that could be luck' : 'too few to judge';
    out.push({
      text: 'Stocks already up over 200% in the year before moved {0} in the next 12 months on average ({1} for the middle one), against {2} for those up less than 50%: {3}. On the way, half of them fell {4} or more from a high.',
      values: [signedPct(top.avg), signedPct(top.median), signedPct(t.rises[0]?.avg ?? null), said, `${one(top.fall?.[0] ?? null)}%`],
    });
  }
  return out;
}
