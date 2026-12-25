/**
 * Edge Lab's My exit plan as one Markdown file, in the style of the swing
 * plans': what the page says, then every table as CSV with what its columns
 * mean. Nothing of the owner's trades is in it. Pure.
 */
import { field } from './analytics-export';
import { answers, changed, type ExitPlan, headline, type Lists, nameOf, notes, type PlanAccount, type PlanRow, type Side } from './my-exit';
import { type Gap, INDICES, WORDS } from './swing-plans';
import type { Finding } from './trade-analytics';

type Cell = string | number | null | undefined;
interface Col<T> {
  name: string;
  about: string;
  get(row: T): Cell;
}

export const exitPlanFileName = (p: ExitPlan): string => `stonky-my-exit-plan-${p.to}.md`;
const fill = (f: Finding): string => f.text.replace(/\{(\d+)\}/g, (_, i: string) => String(f.values[Number(i)] ?? ''));
const gap = (name: string, about: string, of: (r: PlanRow) => Gap | null): Col<PlanRow>[] => [
  { name: `${name}_points`, about, get: (r) => of(r)?.gap },
  { name: `${name}_low`, about: 'its low end, 90 times in 100', get: (r) => of(r)?.ci90?.[0] },
  { name: `${name}_high`, about: 'and its high end', get: (r) => of(r)?.ci90?.[1] },
  { name: `${name}_verdict`, about: 'whether it is clear', get: (r) => (of(r) ? WORDS[of(r)!.verdict] : null) },
];

export function exitPlanText(p: ExitPlan, made: string, version: string): string {
  const out: string[] = [];
  const say = (...l: string[]) => out.push(...l);
  const table = <T>(name: string, rows: readonly T[], cols: readonly Col<T>[]) => {
    if (!rows.length) return;
    say('', `Columns of \`${name}\`: ${cols.map((c) => `\`${c.name}\` ${c.about}`).join('; ')}.`, '', `\`\`\`csv ${name}`, cols.map((c) => c.name).join(','), ...rows.map((r) => cols.map((c) => field(c.get(r))).join(',')), '```', '');
  };
  say('# My exit plan, on strong stocks in an uptrend', '', `Made ${made} by Stonky ${version}. Prices ${p.from} to ${p.to}, ${p.sessions} sessions; the later part begins ${p.split}.`, '', '## In short', '', `**${fill(headline(p))}**`, '');
  answers(p).forEach((a, i) => say(`${i + 1}. ${a.title}: ${fill(a.say)}`));
  say('', '## How it was tested', '', ...notes(p).map((n) => `- ${n}`), '', '## Every exit, on the same trades', '', 'His plan by stop, the same stops decided on the close, the 50-day rule begun later, and four other exits. No row is chosen as the best.');
  table('exits', p.rows, [
    { name: 'exit', about: 'what sells', get: (r) => nameOf(r.id) },
    { name: 'different_trades', about: 'of all lists together', get: (r) => r.trades },
    { name: 'won_pct', about: 'that made money', get: (r) => r.all.won },
    { name: 'avg_win_pct', about: 'average of those', get: (r) => r.gain },
    { name: 'avg_loss_pct', about: 'average of the rest', get: (r) => r.loss },
    { name: 'avg_pct', about: 'average result after costs, percent of the money put in', get: (r) => r.all.ret },
    { name: 'avg_pct_with_torn', about: 'the same with the trades left out for a torn price, as the first version of this test had it', get: (r) => r.withTorn },
    { name: 'avg_pct_list_5', about: 'the average of a list: 5th of 100', get: (r) => r.lists[0] },
    { name: 'avg_pct_list_95', about: 'and 95th', get: (r) => r.lists[1] },
    { name: 'middle_pct', about: 'median', get: (r) => r.median },
    { name: 'worst_pct', about: 'the worst single trade', get: (r) => r.worst },
    { name: 'costs_pct', about: 'charges and slippage in that result', get: (r) => r.cost },
    { name: 'days', about: 'calendar days held, average', get: (r) => r.days },
    { name: 'over_nifty_points', about: 'average less NIFTY 50’s on the same days', get: (r) => r.all.over },
    ...gap('a_year_over_nifty', 'over NIFTY 50 for each year in the market', (r) => r.nifty),
    ...gap('a_year_over_random', 'over random stocks of the same days sold the same way, for each year in the market', (r) => r.againstRandom),
    ...gap('a_year_over_200_day', 'over the same trades sold under the 200-day average, for each year in the market', (r) => r.against200),
    ...gap('over_close', 'the stop in the day less the same stop on the close, a trade', (r) => r.againstClose),
    ...gap('a_year_over_your_plan', 'the 50-day rule begun later less from the buy, same stop, for each year in the market', (r) => r.againstPlan),
  ]);
  say('## How the trades ended');
  table('endings', p.rows, [
    { name: 'exit', about: 'what sells', get: (r) => nameOf(r.id) },
    { name: 'stopped_pct', about: 'sold by the first stop', get: (r) => r.stopped },
    { name: 'sessions_to_stop', about: 'from the buy, the middle one; 0 is the day bought', get: (r) => r.wait },
    { name: 'stopped_in_5_sessions_pct', about: 'of all trades, the day bought the first', get: (r) => r.soon },
    { name: 'reached_40_pct', about: 'were 40% up while held', get: (r) => r.hit40 },
    { name: 'reached_50_pct', about: 'and 50%', get: (r) => r.hit50 },
    { name: 'losing_run_middle', about: 'most losses in a row in a list, the middle list', get: (r) => r.losing[0] },
    { name: 'losing_run_worst', about: 'and the worst list', get: (r) => r.losing[1] },
    { name: 'stopped_then_40_pct', about: 'of stop-outs a year old, over +40% within that year', get: (r) => r.missed },
    { name: 'sold_by_50_day_before_40_pct', about: 'by the 50-day rule before the first target', get: (r) => r.early },
    { name: 'those_then_40_pct', about: 'of those a year old, over +40% within that year: closed too early', get: (r) => r.tooEarly },
    { name: 'round_trips_pct', about: 'had been 20% up or more and ended at a loss', get: (r) => r.round },
    { name: 'up_20_pct', about: 'sold after having been 20% up or more', get: (r) => r.big },
    { name: 'given_back_middle_pct', about: 'of those, the part of the best gain gone at the last sale, median; over 100: at a loss', get: (r) => r.back?.[0] },
    { name: 'given_back_avg_pct', about: 'and average', get: (r) => r.back?.[1] },
    { name: 'best_gain_pct', about: 'their best gain, average', get: (r) => r.best },
    { name: 'gain_kept_pct', about: 'their result, average', get: (r) => r.kept },
    { name: 'stop_and_target_same_day_pct', about: 'taken as the stop first', get: (r) => r.both },
    { name: 'still_held_pct', about: 'valued at the last close', get: (r) => r.open },
  ]);
  type S = { r: PlanRow; part: string; s: Side };
  say(`## Before and after ${p.split}`);
  table('before_after', p.rows.flatMap((r): S[] => [{ r, part: 'before', s: r.before }, { r, part: 'after', s: r.after }, { r, part: 'random stocks, all the time', s: r.random }]), [
    { name: 'exit', about: 'what sells', get: (x) => nameOf(x.r.id) },
    { name: 'time', about: 'by the day bought', get: (x) => x.part },
    { name: 'trades_a_list', about: 'average', get: (x) => x.s.n },
    { name: 'won_pct', about: 'that made money', get: (x) => x.s.won },
    { name: 'avg_pct', about: 'average result', get: (x) => x.s.ret },
    { name: 'over_nifty_points', about: 'less NIFTY 50', get: (x) => x.s.over },
    { name: 'over_nifty_a_year', about: 'for each year in the market', get: (x) => x.s.aYear },
  ]);
  type A = { a: PlanAccount; part: string; l: Lists };
  say('## As an account', '', `Each of the ${p.lists} lists traded by itself.`);
  table('accounts', p.accounts.flatMap((a): A[] => [{ a, part: 'whole', l: a.whole }, { a, part: 'later', l: a.later }]), [
    { name: 'exit', about: 'what sells', get: (x) => nameOf(x.a.id) },
    { name: 'time', about: 'the whole, or the later part alone, begun anew', get: (x) => x.part },
    { name: 'risk_asked_pct', about: 'of the account a position', get: (x) => x.a.risk },
    { name: 'position_pct', about: 'of the account in one stock', get: (x) => x.a.size },
    { name: 'risk_taken_pct', about: 'what the stop then risks', get: (x) => x.a.taken },
    { name: 'lost_at_a_stop_pct', about: 'of the account, average, with gaps and costs', get: (x) => x.a.lost },
    { name: 'a_year_5', about: 'percent a year, 5th of 100 lists', get: (x) => x.l.aYear[0] },
    { name: 'a_year_50', about: 'the middle', get: (x) => x.l.aYear[1] },
    { name: 'a_year_95', about: '95th', get: (x) => x.l.aYear[2] },
    { name: 'worst_fall_50', about: 'from a high, the middle list', get: (x) => x.l.fall[1] },
    { name: 'worst_fall_95', about: '95th', get: (x) => x.l.fall[2] },
    { name: 'worst_fall_of_all', about: 'the worst list', get: (x) => x.l.worstFall },
    { name: 'trades_a_year', about: 'closed, the middle list', get: (x) => x.l.tradesAYear },
    { name: 'invested_pct', about: 'part of the money in stocks', get: (x) => x.l.invested },
    { name: 'lists_ahead_of_nifty_pct', about: 'made more than NIFTY 50', get: (x) => x.l.ahead },
  ]);
  table('indices', p.indices.flatMap((i) => (['whole', 'later'] as const).flatMap((part) => (i[part] ? [{ name: INDICES[i.id], part, f: i[part]! }] : []))), [
    { name: 'index', about: 'bought and held', get: (x) => x.name },
    { name: 'time', about: 'as above', get: (x) => x.part },
    { name: 'a_year_pct', about: 'made a year', get: (x) => x.f.aYear },
    { name: 'worst_fall_pct', about: 'from a high', get: (x) => x.f.fall },
  ]);
  if (p.torn) {
    say('## Prices that tore apart', '', fill(changed(p)), '', p.torn.length ? 'Days to check: a split, bonus or demerger the exchange’s files did not tell of, another company under the name, or a wrong price.' : 'None were found.');
    table('torn_prices', p.torn, [
      { name: 'symbol', about: 'as it was last', get: (t) => t.symbol },
      { name: 'day', about: 'the day it opened so', get: (t) => t.day },
      { name: 'open_against_last_close_pct', about: 'the change overnight', get: (t) => t.change },
      { name: 'trades_left_out', about: 'for it', get: (t) => t.trades },
    ]);
  }
  return `${out.join('\n').replace(/\n{3,}/g, '\n\n').trim()}\n`;
}
