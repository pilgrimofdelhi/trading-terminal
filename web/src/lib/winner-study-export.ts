/** One stock's Winner Study as a Markdown file and as a CSV of its trends. Pure. His tags and notes only when handed in. */
import { field } from './analytics-export';
import { growthsOf } from './trend-layer';
import { behaviour, type History, type Reading, type Trend, trendName } from './winner-study';
import { KINDS, TRAIT_IDS, TRAITS } from './winners';

type Cell = string | number | null | undefined;
export interface Given {
  history: History;
  read: Reading;
  /** What rise made a trend, and how many weeks a rest. */
  limit: number;
  rest: number;
  notes: { tags: string[]; note: string; trends?: Record<string, { tags: string[]; note: string }> } | null;
}
export const studyFileName = (h: History, kind: string): string => `stonky-winner-study-${h.symbol.replace(/[^A-Za-z0-9_-]/g, '_')}-${h.to}.${kind}`;

const one = (v: number | null | undefined) => (v === null || v === undefined ? null : Math.round(v * 100) / 100);
const COLS: [name: string, about: string, get: (t: Trend) => Cell][] = [
  ['trend', 'its number, or what it is instead', (t) => t.n ?? trendName(t)],
  ['start', 'the week it closed over the 30-week average after one under it', (t) => t.start],
  ['weeks_under_before', 'closed under the average since the trend before it ended', (t) => t.under],
  ['false_starts_before', 'since then', (t) => t.falseBefore],
  ['pivots_10_weeks_before', 'pocket pivots in the ten weeks to the start', (t) => t.pivots[0]],
  ['setup', 'the first day a list had it', (t) => t.setup?.day],
  ['lists', 'which', (t) => t.setup?.kinds.map((k) => KINDS[k]).join(' + ')],
  ['top', 'the highest close; of one still going, so far', (t) => t.top],
  ['rise_pct', 'from the start’s close to it', (t) => one(t.rise)],
  ['weeks_to_top', '', (t) => t.weeksToTop],
  ['rests', 'on the way', (t) => t.rests.length],
  ['longest_rest_weeks', '', (t) => (t.rests.length ? Math.max(...t.rests.map((r) => r.weeks)) : null)],
  ['deepest_rest_pct', 'under the high before it', (t) => (t.rests.length ? one(Math.min(...t.rests.map((r) => r.depth))) : null)],
  ['pivots_in_rise', 'pocket pivots from the start to the top', (t) => t.pivots[1]],
  ['top_to_end_pct', '', (t) => one(t.back)],
  ['end', 'the week it closed under the average; empty: still going', (t) => t.end],
  ['ended', 'average, gone (stopped trading) or open', (t) => t.ended],
];
/** Every trend, and at its setup every figure. */
export function studyCsv(g: Given): string {
  const cols = [...COLS, ...TRAIT_IDS.map((id, k): (typeof COLS)[number] => [`at_setup_${id}`, TRAITS[id].name, (t) => t.setup?.traits[k]])];
  return `${[cols.map((c) => c[0]).join(','), ...g.read.trends.map((t) => cols.map((c) => field(c[2](t))).join(','))].join('\n')}\n`;
}

export function studyText(g: Given, made: string, version: string): string {
  const { history: h, read } = g;
  const b = behaviour(read);
  const out: string[] = [];
  const say = (...l: string[]) => out.push(...l);
  const v = (x: number | null) => (x === null ? 'not known' : String(Math.round(x * 10) / 10));
  const table = <T>(name: string, rows: readonly T[], cols: readonly [string, string, (r: T) => Cell][]) => {
    if (!rows.length) return;
    say('', `Columns of \`${name}\`: ${cols.map((c) => `\`${c[0]}\` ${c[1]}`.trim()).join('; ')}.`, '', `\`\`\`csv ${name}`, cols.map((c) => c[0]).join(','), ...rows.map((r) => cols.map((c) => field(c[2](r))).join(',')), '```', '');
  };
  say(`# ${h.symbol}: its trends over the 30-week average`, '', `Made ${made} by Stonky ${version}. ${h.sector ? `${h.sector}. ` : ''}Prices ${h.from} to ${h.to}.`, '');
  say(`A trend begins with a weekly close over the 30-week average after one under it, and ends with the next one under it. It counts as a trend from a rise of ${g.limit}%; one that ended with less is a false start. A rest is ${g.rest} weeks or more without a new weekly closing high.`, '');
  say('## How this stock behaves', '', `- Trends: ${b.trends}; false starts: ${b.falses}${b.early ? '; one still going, too early to tell' : ''}.`, `- Middle rise to the top: ${v(b.rise)}%, in ${v(b.weeksToTop)} weeks; from the top to the end ${v(b.back)}%. Of the ${b.ended} trends that ended.`, `- Rests: ${b.rests}; longest ${b.longest ? `${b.longest.weeks} weeks` : 'none'}; deepest ${b.deepest ? `${v(b.deepest.depth)}%` : 'none'}.`, `- Longest time under the average: ${b.under ? `${b.under.weeks} weeks` : 'none'}.`, '');
  if (h.torn.length) say(`Its price tore apart overnight on ${h.torn.join(', ')}: do not read a trend across that day.`, '');
  say('## Every trend', '', 'A top is known only afterwards.');
  table('trends', read.trends, COLS);
  table('rests', read.trends.flatMap((t) => t.rests.map((r) => ({ t, r }))), [
    ['trend', '', (x) => x.t.n ?? trendName(x.t)],
    ['from', 'the last week with a new high', (x) => x.r.from],
    ['to', 'the week of the next', (x) => x.r.to],
    ['weeks', '', (x) => x.r.weeks],
    ['depth_pct', 'the lowest weekly close under that high', (x) => one(x.r.depth)],
    ['over', 'no: it was still resting', (x) => (x.r.on ? 'no' : 'yes')],
  ]);
  say('## At each setup', '', 'What was known on that day. Empty: not known.');
  table('setups', read.trends.filter((t) => t.setup), [['trend', '', (t) => t.n ?? trendName(t)], ['setup', 'the day', (t) => t.setup!.day], ...TRAIT_IDS.map((id, k): [string, string, (t: Trend) => Cell] => [id, TRAITS[id].name, (t) => t.setup!.traits[k]])]);
  say('## Sales and profit', '', 'Growth on the year before, percent, from the day it was known. Full years only before the quarters begin; as the company restates them today.');
  table('growth', growthsOf(h), [['known', 'the day', (x) => x.day], ['period_end', '', (x) => x.end], ['of', 'a quarter or a year', (x) => (x.yearly ? 'year' : 'quarter')], ['sales_pct', '', (x) => x.sales], ['profit_pct', '', (x) => x.profit]]);
  if (g.notes && (g.notes.tags.length || g.notes.note || Object.keys(g.notes.trends ?? {}).length)) {
    const note = (name: string, n: { tags: string[]; note: string }) => say(`- ${name}: ${[n.tags.join(', '), n.note.replace(/\s*\n\s*/g, ' / ')].filter(Boolean).join('. ')}`);
    say('## My notes', '');
    if (g.notes.tags.length || g.notes.note) note('The stock', g.notes);
    for (const [day, n] of Object.entries(g.notes.trends ?? {})) note(`Trend begun ${day}`, n);
    say('');
  }
  return `${out.join('\n').replace(/\n{3,}/g, '\n\n').trim()}\n`;
}
