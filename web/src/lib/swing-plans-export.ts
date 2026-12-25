/**
 * Edge Lab's swing plans as one Markdown file: what the page says, then every
 * table as CSV with what its columns mean, as Holdings → Analytics' own file.
 * Nothing of the owner's is in it: the account is a made-up one. Pure.
 */
import { field } from './analytics-export';
import { ACCOUNTS, type AccountRow, answers, type BackRow, BUILDS, CHECKED, ENTRIES, type EntryRow, EXITS, type ExitId, FALLS, type Gap, headline, INDICES, notes, type SpanRow, type Step, type Sum, suggestions, type SwingPlans, type Traded, type Tried, type Figures, WORDS } from './swing-plans';
import type { PlanId } from './exit-trends';
import type { Finding } from './trade-analytics';

type Cell = string | number | null | undefined;
interface Col<T> {
  name: string;
  about: string;
  get(row: T): Cell;
}

export const plansFileName = (p: SwingPlans): string => `stonky-swing-plans-${p.to}.md`;
const fill = (f: Finding): string => f.text.replace(/\{(\d+)\}/g, (_, i: string) => String(f.values[Number(i)] ?? ''));

const gapCols = <T>(what: string, of: (r: T) => Gap | null | undefined, words = WORDS): Col<T>[] => [
  { name: `${what}_points`, about: 'the difference', get: (r) => of(r)?.gap },
  { name: `${what}_low`, about: 'its low end, 90 times in 100', get: (r) => of(r)?.ci90?.[0] },
  { name: `${what}_high`, about: 'and its high end', get: (r) => of(r)?.ci90?.[1] },
  { name: `${what}_verdict`, about: 'whether it is clear', get: (r) => (of(r) ? words[of(r)!.verdict] : null) },
];
const sumCols = <T>(of: (r: T) => Sum | null): Col<T>[] => [
  { name: 'trades', about: 'how many', get: (r) => of(r)?.n },
  { name: 'avg_pct', about: 'average result, percent of the plan, after costs', get: (r) => of(r)?.ret },
  { name: 'middle_pct', about: 'median', get: (r) => of(r)?.median },
  { name: 'won_pct', about: 'that made money', get: (r) => of(r)?.won },
  { name: 'over_nifty_points', about: 'average less what the same money made in NIFTY 50 on the same days', get: (r) => of(r)?.over },
  { name: 'days', about: 'calendar days in the market, average', get: (r) => of(r)?.days },
  { name: 'over_nifty_a_year', about: 'over NIFTY 50 for each year in the market: the measure', get: (r) => of(r)?.aYear },
  { name: 'worst_pct', about: 'the worst single one', get: (r) => of(r)?.worst },
  { name: 'worst_fall_pct', about: 'fall from its best close to a later one, average', get: (r) => of(r)?.fall },
  { name: 'stopped_pct', about: 'sold by the first stop', get: (r) => of(r)?.stopped },
  { name: 'still_held', about: 'valued at the last close', get: (r) => of(r)?.open },
];

export function plansText(p: SwingPlans, made: string, version: string): string {
  const out: string[] = [];
  const say = (...l: string[]) => out.push(...l);
  const table = <T>(name: string, rows: readonly T[], cols: readonly Col<T>[]) => {
    if (!rows.length) return;
    say('', `Columns of \`${name}\`: ${cols.map((c) => `\`${c.name}\` ${c.about}`).join('; ')}.`, '', `\`\`\`csv ${name}`, cols.map((c) => c.name).join(','), ...rows.map((r) => cols.map((c) => field(c.get(r))).join(',')), '```', '');
  };
  say('# Swing plans: entries, exits and ways to build, on every NSE company', '', `Made ${made} by Stonky ${version}. Prices ${p.from} to ${p.to}, ${p.sessions} sessions; the later part begins ${p.split}.`, '', '## In short', '', `**${fill(headline(p))}**`, '');
  answers(p).forEach((a, i) => say(`${i + 1}. ${a.title}: ${fill(a.say)}`));
  const hints = suggestions(p);
  say('', '## What this suggests', '', ...(hints.length ? hints.map((h) => `- ${fill(h)}`) : ['- Nothing here is clear enough to change what you do.']), '', '## How it was tested', '', ...notes(p).map((n) => `- ${n}`), '');
  say('The entries:', '', ...Object.values(ENTRIES).map((e) => `- ${e.name}: ${e.about}.`), '', 'The exits:', '', ...Object.values(EXITS).map((e) => `- ${e.name}: ${e.about}.`), '', 'The ways to put the money in:', '', ...Object.values(BUILDS).map((e) => `- ${e.name}: ${e.about}.`));

  type E = { when: string; e: EntryRow; s: SpanRow };
  const spans = (when: string, l: readonly EntryRow[]): E[] => l.flatMap((e) => e.spans.map((s) => ({ when, e, s })));
  say('', '## Entries', '', 'Each as one buy, against random liquid stocks bought the same days. The years before are companies listed today alone, and were not judged.');
  table('entries', [...spans('main', p.entries), ...spans('before', p.earlier?.entries ?? [])], [
    { name: 'time', about: '`main`, or the years `before` it', get: (r: E) => r.when },
    { name: 'entry', about: 'which', get: (r) => ENTRIES[r.e.id].name },
    { name: 'months', about: 'after the buy', get: (r) => r.s.sessions / 21 },
    { name: 'signals', about: 'seen', get: (r) => r.e.signals },
    { name: 'could_not_be_bought', about: 'locked or not traded for ten days', get: (r) => r.e.unbought },
    { name: 'in_companies_gone_since', about: 'of those bought', get: (r) => r.e.gone },
    { name: 'known', about: 'old enough for the span', get: (r) => r.s.n },
    { name: 'avg_pct', about: 'average move', get: (r) => r.s.ret },
    { name: 'middle_pct', about: 'median', get: (r) => r.s.median },
    { name: 'up_pct', about: 'share that was up', get: (r) => r.s.up },
    { name: 'over_nifty_points', about: 'average less NIFTY 50’s', get: (r) => r.s.over },
    { name: 'random_avg_pct', about: 'the random stocks of the same days', get: (r) => r.s.control },
    ...gapCols<E>('against_random', (r) => r.s.against),
    { name: 'deepest_fall_middle_pct', about: 'from a high in the 12 months after, median', get: (r) => r.e.fall?.[0] },
    { name: 'deepest_fall_90_pct', about: 'and 90th percentile', get: (r) => r.e.fall?.[1] },
  ]);
  type T = { step: Step; r: Tried };
  const flat = (l: readonly Step[]): T[] => l.flatMap((step) => step.rows.map((r) => ({ step, r })));
  say('', '## Exits', '', 'Each on every entry, one buy; against the 15% stop, for each year in the market.');
  table('exits', flat(p.exits), [{ name: 'entry', about: 'which', get: (x: T) => ENTRIES[x.step.entry].name }, { name: 'exit', about: 'what sells', get: (x) => EXITS[x.r.id as ExitId].name }, ...sumCols<T>((x) => x.r), ...gapCols<T>('against_15_stop', (x) => x.r.against)]);
  say('', '## Buying back', '', 'Bought once more at the open after a close over the first price, within 126 sessions of a stop.');
  table('buying_back', p.backs, [
    { name: 'entry', about: 'which', get: (b: BackRow) => ENTRIES[b.entry].name },
    { name: 'stop', about: 'the stop', get: (b) => EXITS[b.exit].name },
    { name: 'trades', about: 'how many', get: (b) => b.plain.n },
    { name: 'bought_back', about: 'of them', get: (b) => b.again },
    { name: 'over_nifty_without', about: 'points of the plan a trade', get: (b) => b.plain.over },
    { name: 'over_nifty_with', about: 'and with it', get: (b) => b.back.over },
    ...gapCols<BackRow>('with_against_without', (b) => b.against),
  ]);
  say('', '## Ways to put the money in', '', `Sold by the chosen plan’s exit${p.choice ? ` (${EXITS[p.choice.exit].name.toLowerCase()})` : ''}; against all on day one, in points of the money planned.`);
  table('building', flat(p.builds), [{ name: 'entry', about: 'which', get: (x: T) => ENTRIES[x.step.entry].name }, { name: 'way', about: 'how', get: (x) => BUILDS[x.r.id as PlanId].name }, ...sumCols<T>((x) => x.r), { name: 'put_in_pct', about: 'of the plan, average', get: (x) => x.r.put }, { name: 'orders', about: 'average', get: (x) => x.r.orders }, ...gapCols<T>('against_once', (x) => x.r.against), ...gapCols<T>('worst_fall_against_once', (x) => x.r.fallAgainst, FALLS)]);
  const c = p.choice;
  if (c) {
    say('', '## The one choice, and what it did afterwards', '', `Chosen: ${ENTRIES[c.entry].name}; ${EXITS[c.exit].name}; ${BUILDS[c.build].name}. ${c.tried} combinations were looked at.`);
    const rows: { when: string; s: Sum | null }[] = [{ when: 'before the split, as chosen', s: c.learnt }, { when: 'after it', s: c.later }, { when: 'random stocks, after it', s: c.control }, { when: 'the years before the main part', s: p.earlier?.chosen ?? null }, { when: 'random stocks, the years before', s: p.earlier?.control ?? null }];
    table('choice', rows.filter((r) => r.s), [{ name: 'time', about: 'which part', get: (r) => r.when }, ...sumCols<{ when: string; s: Sum | null }>((r) => r.s)]);
    table('choice_checked', [{ against: 'NIFTY 50', g: c.nifty }, { against: 'random stocks', g: c.random }], [{ name: 'against', about: 'what', get: (r: { against: string; g: Gap }) => r.against }, ...gapCols<{ against: string; g: Gap }>('a_year', (r) => r.g, CHECKED)]);
  }
  type A = { name: string; part: string; f: Figures; t: Traded | null };
  const accounts: A[] = [...p.accounts.flatMap((a: AccountRow) => (['whole', 'later'] as const).map((k) => ({ name: ACCOUNTS[a.id].name, part: k, f: a[k], t: a[k] }))), ...p.indices.flatMap((i) => (['whole', 'later'] as const).flatMap((k) => (i[k] ? [{ name: INDICES[i.id], part: k, f: i[k]!, t: null }] : [])))];
  say('', '## As an account');
  table('accounts', accounts, [
    { name: 'account', about: 'whose', get: (a: A) => a.name },
    { name: 'time', about: 'the whole, or the later part alone, begun anew', get: (a) => a.part },
    { name: 'from', about: 'first day', get: (a) => a.f.from },
    { name: 'to', about: 'last day', get: (a) => a.f.to },
    { name: 'a_year_pct', about: 'made a year', get: (a) => a.f.aYear },
    { name: 'total_pct', about: 'in all', get: (a) => a.f.total },
    { name: 'worst_fall_pct', about: 'from a high', get: (a) => a.f.fall },
    { name: 'longest_under_a_high_days', about: 'calendar days', get: (a) => a.f.underDays },
    { name: 'trades_a_year', about: 'closed', get: (a) => a.t?.tradesAYear },
    { name: 'won_pct', about: 'of them', get: (a) => a.t?.won },
    { name: 'invested_pct', about: 'part of the money in stocks, average', get: (a) => a.t?.invested },
    { name: 'signals_passed_over', about: 'no place or no cash', get: (a) => a.t?.passed },
    { name: 'costs_pct', about: 'charges, percent of the capital', get: (a) => a.t?.costs },
    { name: 'a_year_with_cash_at_6_pct', about: 'if idle cash earned 6%', get: (a) => a.t?.idleAYear },
    { name: 'random_order_a_year_5', about: 'the same signals in 200 random orders: 5th percentile', get: (a) => a.t?.luckAYear[0] },
    { name: 'random_order_a_year_50', about: 'the middle', get: (a) => a.t?.luckAYear[1] },
    { name: 'random_order_a_year_95', about: '95th', get: (a) => a.t?.luckAYear[2] },
    { name: 'random_order_fall_95', about: 'the worst fall of the unlucky ones, 95th', get: (a) => a.t?.luckFall[2] },
  ]);
  table('years', accounts.filter((a) => a.part === 'whole').flatMap((a) => a.f.years.map(([year, v]) => ({ a, year, v }))), [
    { name: 'account', about: 'whose', get: (r: { a: A; year: number; v: number }) => r.a.name },
    { name: 'year', about: 'the first and the last may be part of one', get: (r) => r.year },
    { name: 'made_pct', about: 'that year', get: (r) => r.v },
  ]);
  return `${out.join('\n').replace(/\n{3,}/g, '\n\n').trim()}\n`;
}
