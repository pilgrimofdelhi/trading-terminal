/**
 * Holdings → Analytics → Exit test: the owner's buys replayed with a few simple
 * exits, and what followed a weekly RSI of 80 on every stock. Both are worked out
 * on his server (`/api/tradebook/exits`, bins/server tradebook/exits.rs; the rules
 * and the statistics are crates/edgelab exits.rs and rsi_weeks.rs) and asked for
 * when first looked at (lib/exit-test-store). Here: their shapes, and the words the
 * page and the export share, as sentences with values for lib/i18n `tlf`. Pure.
 */
import type { Built } from './exit-trends';
import { type Finding, signedPct } from './trade-analytics';

// ---------------------------------------------------------------- shapes

export type RuleId = 'yours' | 'held' | 'stop8' | 'stop10' | 'stop15' | 'stop20' | 'trail20' | 'avg50' | 'avg50stop15' | 'rsi2' | 'rsi3';
export type Why = 'stop' | 'trail' | 'average' | 'rsi' | 'own';

export interface Outcome {
  /** One buy on the first day, equal money. */
  pct: number;
  /** His own lots of before the exit: ₹ made, paid for them, and paid for those left out. */
  rs: number;
  paid: number;
  later: number;
  days: number;
  nifty: number | null;
  /** The day it was sold; null: still held. */
  sold: string | null;
  why: Why | null;
  /** Sessions the sale waited; `asked`: the rule has signalled and there was no day to sell on yet. */
  waited: number;
  asked: boolean;
  /** Its stop sold, and the stock later closed 25% or more over his first buy price. */
  shaken: boolean;
}

export interface Part {
  n: number;
  avg: number;
  /** Less his own over the same positions, points. */
  gap: number;
  rs: number;
}

export interface Report {
  id: RuleId;
  avg: number;
  median: number;
  won: number;
  avgGain: number | null;
  avgLoss: number | null;
  worst: number;
  days: number;
  nifty: number | null;
  ahead: number | null;
  rs: number;
  paid: number;
  later: number;
  laterPositions: number;
  sold: number;
  byStop: number;
  byAverage: number;
  byRsi: number;
  /** Of `byStop`, those that later closed 25% or more over his price; null for a rule with no stop under it. */
  shaken: number | null;
  waited: number;
  waitedSessions: number;
  asked: number;
  topEarly: number;
  topKept: number | null;
  saved: number;
  disastersAvg: number | null;
  noLosses: Part;
  noGains: Part;
  firstHalf: Part;
  secondHalf: Part;
  gap: number | null;
  ci90: [number, number] | null;
  pValue: number | null;
  verdict: 'better' | 'worse' | 'luck' | 'few' | '';
}

export interface Results {
  rules: Report[];
  outcomes: Outcome[][];
  /** Places of his best winners in ₹. */
  top: number[];
  disasters: number;
}

export interface Exits {
  asOf: string | null;
  from: string | null;
  slippagePct: number;
  open: number;
  stale: number;
  left: { parked: number; action: number; jump: number; none: number; scale: number };
  positions: { key: string; symbol: string; entry: string; price: number }[];
  net: Results;
  /** Before charges: for the export without amounts. */
  gross: Results;
  /** Ways to build a position on his first buys; a server from before it has none. */
  build?: Built;
}

export interface GroupFigures {
  n: number;
  avg: number;
  median: number | null;
  over: number;
  up: number;
  high: number;
  low: number;
  yet: number;
  gone: number;
}
export type Group = 'first' | 'second' | 'third' | 'same' | 'strong2' | 'strong3';

export interface RsiTest {
  nth: 2 | 3;
  against: 'strong' | 'firsts';
  weeks: number;
  n: number;
  gap: number;
  ci90: [number, number] | null;
  held: number | null;
  pValue: number | null;
  verdict: 'worse' | 'luck' | 'no' | 'few';
}

export interface RsiExample {
  symbol: string;
  first: string;
  firstRsi: number;
  second: string;
  secondRsi: number;
  third: string | null;
  between: number;
  after: (number | null)[];
}

export interface RsiStudy {
  stocks: number;
  liquid: number;
  from: string | null;
  to: string | null;
  weeks: number;
  short: boolean;
  groups: Record<Group, GroupFigures[]>;
  tests: RsiTest[];
  split: string | null;
  wider: Record<'second' | 'third', GroupFigures[]>;
  widerGaps: RsiTest[];
  path: { firsts: number; seconds: number; thirds: number; dipped: number; roseOn: number; secondHigher: number; secondWeaker: number };
  /** By span: how many, their average over NIFTY's, the strong stocks' and the first times'. */
  years: { year: number; n: number; spans: [number, number, number | null, number | null][] }[];
  examples: RsiExample[];
  verdict: 'yes' | 'partly' | 'no' | 'few';
}

/** The spans of [`RsiStudy`]'s lists, weeks. */
export const SPANS = [4, 8, 13, 26] as const;

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
export function readExits(raw: unknown): Exits | null {
  const o = raw as Exits | null;
  const whole = (r: Results | undefined) => isObj(r) && Array.isArray(r.rules) && Array.isArray(r.outcomes);
  return isObj(o) && Array.isArray(o.positions) && isObj(o.left) && whole(o.net) && whole(o.gross) ? o : null;
}
export function readStudy(raw: unknown): RsiStudy | null {
  const o = raw as RsiStudy | null;
  return isObj(o) && isObj(o.groups) && Array.isArray(o.tests) && Array.isArray(o.years) && isObj(o.path) ? o : null;
}

// ---------------------------------------------------------------- words

/** Each rule's name and what it does, in the server's order. */
export const RULES: Record<RuleId, { name: string; about: string }> = {
  yours: { name: 'What you did', about: 'Your own sales. Shares you still hold are valued at the latest close.' },
  held: { name: 'Held to today', about: 'Holds every position without selling, valued at the latest close' },
  stop8: { name: '8% stop loss', about: 'Sells after a close 8% or more below your first buy price' },
  stop10: { name: '10% stop loss', about: 'Sells after a close 10% or more below your first buy price' },
  stop15: { name: '15% stop loss', about: 'Sells after a close 15% or more below your first buy price' },
  stop20: { name: '20% stop loss', about: 'Sells after a close 20% or more below your first buy price' },
  trail20: { name: '20% trailing stop', about: 'Sells after a close 20% or more below the highest close since you bought, starting from your buy price' },
  avg50: { name: 'Close under the 50-day average', about: 'Sells after a close below the 50-day average, once the stock has closed above it since you bought. A stock bought below its average is not sold at once.' },
  avg50stop15: { name: '50-day average and a 15% stop', about: 'Sells after a close below the 50-day average, once the stock has closed above it since you bought. A 15% stop also applies from the start.' },
  rsi2: { name: 'Weekly RSI at 80 a second time', about: 'Sells after the second week with RSI at 80 or more. It must come within 9 weeks of the first, after a dip below 80. A 15% stop also applies from the start.' },
  rsi3: { name: 'Weekly RSI at 80 a third time', about: 'Sells after the third week with RSI at 80 or more. It must come within 9 weeks of the first, after another dip below 80. A 15% stop also applies from the start.' },
};
export const WHY: Record<Why, string> = { stop: 'stop loss', trail: 'trailing stop', average: 'under the 50-day average', rsi: 'weekly RSI', own: 'your sale' };
export const VERDICT: Record<Exclude<Report['verdict'], ''>, string> = { better: 'Clearly better', worse: 'Clearly worse', luck: 'Could be luck', few: 'Too few to judge' };

const points = (v: number) => Math.abs(v).toFixed(1);

/** What the replay says, in plain sentences: never a best rule where it could be luck. */
export function exitFindings(x: Exits, r: Results): Finding[] {
  const others = r.rules.slice(1);
  if (!x.positions.length || !others.length) return [];
  const out: Finding[] = [];
  const name = (l: Report[]) => l.map((q) => RULES[q.id].name).join(', ');
  const [better, worse] = [others.filter((q) => q.verdict === 'better'), others.filter((q) => q.verdict === 'worse')];
  for (const q of better) out.push({ text: '{0}: clearly better than what you did, by {1} points a position on average, over {2} positions.', values: [RULES[q.id].name, points(q.gap!), x.positions.length] });
  if (worse.length) out.push({ text: 'Clearly worse than what you did: {0}.', values: [name(worse)] });
  if (!better.length) {
    if (others.every((q) => q.verdict === 'few')) out.push({ text: 'With {0} positions, bought in a few stretches of time, no exit can be told from luck. Read the figures below as what happened, not as what to do.', values: [x.positions.length] });
    else out.push({ text: 'None of these exits is clearly better than what you did. Where one looks better, it could be luck: the gap is small beside how much single positions differ, or it rests on a few of them or on one stretch of time.', values: [] });
  }
  // What a stop costs: said for each plain one, beside what it saves.
  const plain = others.filter((q) => /^stop\d+$/.test(q.id) && q.byStop && q.shaken !== null);
  if (plain.length) out.push({ text: 'Shaken out: positions a stop sold that later closed 25% or more above your first buy price. {0}.', values: [plain.map((q) => `${RULES[q.id].name}: ${q.shaken} of ${q.byStop}`).join('; ')] });
  if (r.disasters) {
    const best = Math.max(...others.map((q) => q.saved));
    const stops = others.filter((q) => q.saved === best);
    out.push({ text: 'Of your positions, {0} ended down by half or more. Fewest did so again under: {1} ({2} of the {0} avoided). A stop limits a loss; it also sells some that would have come back.', values: [r.disasters, name(stops), best] });
  }
  return out;
}

/** The answer to the weekly RSI idea, in plain sentences. */
export function rsiFindings(s: RsiStudy): Finding[] {
  const out: Finding[] = [];
  const at = (nth: 2 | 3, against: RsiTest['against'], weeks: number) => s.tests.find((t) => t.nth === nth && t.against === against && t.weeks === weeks);
  if (s.short) out.push({ text: 'This server has {0} weeks of prices, under three years: too short a history to test this. The figures below are only what it has.', values: [s.weeks] });
  const said: Record<RsiStudy['verdict'], string> = {
    yes: 'Your observation holds here: after the second or third time at 80, prices did clearly worse than strong stocks of the same weeks and than after a first time.',
    partly: 'Half of it holds: after the second or third time at 80, prices did clearly worse than one of the two things they are set against, not both.',
    no: 'Your observation does not hold clearly here: after the second or third time at 80, prices did not do clearly worse than strong stocks of the same weeks, nor than after a first time.',
    few: 'Too few second times to say whether prices stall after them.',
  };
  out.push({ text: said[s.verdict], values: [] });
  const worse = s.tests.filter((t) => t.verdict === 'worse');
  if (s.verdict === 'partly') out.push({ text: 'What it did worse than: {0}.', values: [[...new Set(worse.map((t) => (t.against === 'strong' ? 'strong stocks of the same weeks' : 'after a first time')))].join(', ')] });
  const [a, b, second] = [at(2, 'strong', 8), at(2, 'firsts', 8), s.groups.second?.[1]];
  if (second?.n && a && b)
    out.push({
      text: 'In the 8 weeks after a second time the average stock moved {0} ({1} against NIFTY), over {2} times. Against strong stocks of the same weeks that is {3} points, and against first times {4} points.',
      values: [signedPct(second.avg), signedPct(second.over), second.n, signedPct(a.gap).replace('%', ''), signedPct(b.gap).replace('%', '')],
    });
  const p = s.path;
  if (p.dipped)
    out.push({
      text: 'The other half of it, that price keeps rising while RSI falls: of {0} first times whose RSI then dropped under 80, the price stood higher than at the first in {1}% when RSI was at its lowest. {2} of {3} first times were followed by a second within 9 weeks; at that second time the price was higher in {4}% and RSI lower than at the first in {5}%.',
      values: [p.dipped, Math.round((p.roseOn / p.dipped) * 100), p.seconds, p.firsts, p.seconds ? Math.round((p.secondHigher / p.seconds) * 100) : 0, p.seconds ? Math.round((p.secondWeaker / p.seconds) * 100) : 0],
    });
  return out;
}

export const GROUPS: Record<Group, { name: string; about: string }> = {
  first: { name: 'First time at 80', about: 'The first weekly close with RSI at 80 or more, after at least 13 weeks without one' },
  second: { name: 'Second time', about: 'The next weekly close with RSI at 80 or more, within 9 weeks of the first and after a close back below 80' },
  third: { name: 'Third time', about: 'The third weekly close with RSI at 80 or more, within the same 9 weeks and after another dip below 80' },
  strong2: { name: 'Strong stocks, weeks of the second times', about: 'Every liquid stock with a weekly RSI of 70 to 80 in the same weeks as the second times, and not in a run of its own' },
  strong3: { name: 'Strong stocks, weeks of the third times', about: 'Every liquid stock with a weekly RSI of 70 to 80 in the same weeks as the third times, and not in a run of its own' },
  same: { name: 'The first times that had a second', about: 'The same stocks’ own first times. This is not a fair comparison, because a stock only gets a second time if its price held up after the first. It is shown for reference and not tested.' },
};
export const RSI_VERDICT: Record<RsiTest['verdict'], string> = { worse: 'Clearly worse', luck: 'Could be luck', no: 'Not worse', few: 'Too few to judge' };
