/** Edge Lab's Winners study as one Markdown file, every setup and its figures in it. Pure. */
import { field } from './analytics-export';
import type { Finding } from './trade-analytics';
import { type Apart, askWords, both, type CaseRow, GROUPS, HELD, headline, KINDS, lines, MARKETS, notes, OUTCOMES, type Part, part, rate, SIGNS, STAGE_NAMES, STAGES, TRAIT_IDS, TRAITS, VERDICTS, type WinnersResult } from './winners';

type Cell = string | number | null | undefined;
type Col<T> = [name: string, about: string, get: (row: T) => Cell];

export const winnersFileName = (r: WinnersResult): string => `stonky-winners-study-${r.to}.md`;
const fill = (f: Finding): string => f.text.replace(/\{(\d+)\}/g, (_, i: string) => String(f.values[Number(i)] ?? ''));
const apart = <T extends { apart: Apart }>(first: string): Col<T>[] => [
  ['higher_in_100', first, (r) => r.apart.pairs],
  ['low', 'its low end, 90 times in 100', (r) => r.apart.ci90?.[0]],
  ['high', 'and its high end', (r) => r.apart.ci90?.[1]],
  ['first_half', 'the same in the earlier half', (r) => r.apart.halves[0]],
  ['second_half', 'and the later', (r) => r.apart.halves[1]],
  ['word', 'does it matter', (r) => VERDICTS[r.apart.verdict].name],
];
const parts = (first: string, name: (p: Part) => string): Col<Part>[] => [
  [first, 'which setups', name],
  ['setups', 'how many', (p) => both(p).n],
  ['winners', '+50% or more so far', (p) => both(p).won],
  ['winners_pct', 'of them', (p) => rate(both(p))],
  ['failures', 'ended without +15%', (p) => p.failed],
  ['still_going', 'without +50% so far', (p) => p.going],
];
const YES = new Set<string>(['share']);

export function winnersText(r: WinnersResult, made: string, version: string): string {
  const out: string[] = [];
  const say = (...l: string[]) => out.push(...l);
  const table = <T>(name: string, rows: readonly T[], cols: readonly Col<T>[]) => {
    if (!rows.length) return;
    say('', `Columns of \`${name}\`: ${cols.map((c) => `\`${c[0]}\` ${c[1]}`).join('; ')}.`, '', `\`\`\`csv ${name}`, cols.map((c) => c[0]).join(','), ...rows.map((x) => cols.map((c) => field(c[2](x))).join(',')), '```', '');
  };
  const year = r.split.slice(0, 4);
  say('# Winners study: what the stocks that rose far had in common', '', `Made ${made} by Stonky ${version}. Prices ${r.from} to ${r.to}, ${r.sessions} sessions. The fifth look at the same years.`, '', '## In short', '', `**${fill(headline(r))}**`, '', ...lines(r).map((l) => `- ${fill(l)}`), '', '## How it was done', '', ...notes(r).map((n) => `- ${n}`), '', '## Scoreboard', '');
  const s = r.score;
  say(`${r.cases.length} setups in ${s.stocks} stocks: ${s.winners} winners (${s.openWinners} still going), ${s.failures} failures, ${s.between} between, ${s.open} still going without +50%.`, '');
  table('reached', [25, 50, 100].map((to, i) => ({ to, n: s.reached[i]! })), [
    ['rise_pct', 'from the next open after the setup, at some close', (x) => x.to],
    ['setups', 'that reached it so far', (x) => x.n],
    ['setups_pct', 'of all', (x) => part(x.n, r.cases.length)],
  ]);
  say(`The middle one of ${r.finished} winners whose trend is over: ${field(s.weeks)} weeks from the setup to the top, +${field(s.rise)}%, and ${field(s.back)}% from the top to the end.`, '', '## Traits at the setup', '', 'Empty: not known. Growth by the quarter and by the full year are never mixed.');
  table('traits', r.traits, [
    ['trait', 'what', (t) => TRAITS[t.id].name],
    ['group', 'its kind', (t) => GROUPS.find((g) => g.id === t.group)?.name],
    ['winners', 'the middle winner; of a yes or no, percent of them', (t) => t.winners],
    ['failures', 'the middle failure, the same way', (t) => t.failures],
    ['winners_known', 'winners with the figure', (t) => t.known[0]],
    ['failures_known', 'failures with it', (t) => t.known[1]],
    ...apart<(typeof r.traits)[number]>('of 100 pairs of a winner and a failure like it in room and swing, those the winner is higher in'),
    ['same_week', 'the same of pairs set up in the same week', (t) => t.apart.sameWeek],
  ]);
  say('## Stage by stage', '', 'The middle winner whose trend is over. The top is known only afterwards.');
  table('stages', r.stages, [
    ['figure', 'what', (x) => STAGES.flatMap((s) => s.ids.map((id, k) => ({ id, name: s.ids.length > 1 ? s.name.split(' / ')[k]! : s.name }))).find((s) => s.id === x.id)?.name ?? x.id],
    ...STAGE_NAMES.map((n, k): Col<(typeof r.stages)[number]> => [n.split(':')[0]!.toLowerCase(), n, (x) => x.at[k]]),
    ['known', 'winners with the figure at the setup', (x) => x.known[1]],
  ]);
  say('## Before the top', '', 'The eight weeks to the top against ordinary weeks of the same rise. “Built in”: strength, which any highest price has before it.');
  table('before_the_top', r.signs, [
    ['figure', 'what', (x) => SIGNS[x.id]?.name ?? x.id],
    ['before_the_top', 'the middle winner', (x) => x.top],
    ['ordinary_weeks', 'the middle winner’s middle ordinary week', (x) => x.middle],
    ['known', 'winners', (x) => x.known],
    ...apart<(typeof r.signs)[number]>('of 100 ordinary weeks those the top was higher than'),
  ]);
  say('## By market, year and kind of setup');
  table('by_market', r.byMarket, parts('stocks_above_50_day', (p) => MARKETS[p.id] ?? p.id));
  table('by_year', r.byYear, parts('year', (p) => p.id));
  table('by_setup', r.bySetup, parts('setup', (p) => KINDS[p.id as keyof typeof KINDS]));
  say('## Checklist', '', `Found in setups made by the end of ${Number(year) - 2}, as they stood a year later, then checked on setups from ${year} on, but for the last nine months’. The figures from before flatter it: it was picked for them. On prices of pure chance about three points in ten held up too.`, ...(r.checks.length ? [] : ['', 'None was clear enough, or the years before are too few to tell.']));
  table('checklist', r.checks, [
    ['point', 'what it asks', (c) => askWords(c)],
    ['before_with_pct', `setups by the end of ${Number(year) - 2} with it: winners by the start of ${year}`, (c) => rate(c.before[0])],
    ['before_with', 'of how many', (c) => c.before[0].n],
    ['before_without_pct', 'winners of those without', (c) => rate(c.before[1])],
    ['before_without', 'of how many', (c) => c.before[1].n],
    ['after_with_pct', `the same from ${year} on, so far`, (c) => rate(c.after[0])],
    ['after_with', 'of how many', (c) => c.after[0].n],
    ['after_without_pct', 'without', (c) => rate(c.after[1])],
    ['after_without', 'of how many', (c) => c.after[1].n],
    ['held', 'whether it held up', (c) => HELD[c.verdict].name],
  ]);
  table('points_met', r.checks.length ? [...r.byChecks, r.allChecks] : [], [
    ['points', `of ${r.checks.length}`, (p) => p.id],
    ['before', `setups by the end of ${Number(year) - 2}`, (p) => p.before.n],
    ['before_winners_pct', 'of them', (p) => rate(p.before)],
    ['after', `setups from ${year} on`, (p) => p.after.n],
    ['after_winners_pct', 'of them, so far', (p) => rate(p.after)],
  ]);
  say('## Every setup');
  table('cases', r.cases, [
    ['stock', 'as it was last', (c) => c.symbol],
    ['sector', 'today’s', (c) => c.sector],
    ['setups', 'the lists it was on', (c) => c.setups.map((k) => KINDS[k]).join(' + ')],
    ['start', 'the weekly close over the 30-week average', (c) => c.start],
    ['setup', 'the day', (c) => c.setup],
    ['bought', 'the open the rise is from', (c) => c.buy],
    ['top', 'the highest close; of one still going, so far', (c) => c.top],
    ['end', 'the weekly close under the average; empty: still going', (c) => c.end],
    ['ended', 'average, gone (stopped trading) or open', (c) => c.ended],
    ['became', 'what it is counted as', (c) => OUTCOMES[c.outcome]],
    ['rise_pct', 'from the open after the setup to the highest close', (c) => c.rise],
    ['rise_from_start_pct', 'from the start’s close', (c) => c.riseStart],
    ['top_to_end_pct', 'close to close', (c) => c.back],
    ['weeks_start_to_top', '', (c) => c.weeks[0]],
    ['weeks_setup_to_top', '', (c) => c.weeks[1]],
    ['weeks_top_to_end', '', (c) => (c.ended === 'open' ? null : c.weeks[2])],
    ['pivots_before', 'pocket pivots in the 10 weeks to the setup', (c) => c.pivots[0]],
    ['pivots_rise', 'from the setup to the top', (c) => c.pivots[1]],
    ['pivots_last_8', 'in the 8 weeks to the top', (c) => c.pivots[2]],
    ...TRAIT_IDS.map((id, k): Col<CaseRow> => [id, `${TRAITS[id].name}${YES.has(TRAITS[id].kind) ? ' (100 yes, 0 no)' : ''}`, (c) => c.traits[k]]),
  ]);
  say('## Prices that tore apart', '', r.torn.length ? 'Days to check: a split, bonus or demerger the exchange’s files did not tell of, another company under the name, or a wrong price.' : 'None were found.');
  table('torn_prices', r.torn, [
    ['symbol', 'as it was last', (t) => t.symbol],
    ['day', 'the day it opened so', (t) => t.day],
    ['open_against_last_close_pct', 'the change overnight', (t) => t.change],
    ['trends_left_out', 'for it', (t) => t.trades],
  ]);
  return `${out.join('\n').replace(/\n{3,}/g, '\n\n').trim()}\n`;
}
