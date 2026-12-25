/** Edge Lab's My entry and exit as one Markdown file, in the style of the studies before it. Pure. */
import { field } from './analytics-export';
import { answers, type EntryPlan, type EntryRow, headline, notes, SETUPS, TRIGGERS, WAYS } from './my-entry';
import type { Side } from './my-exit';
import { type Gap, INDICES, WORDS } from './swing-plans';
import type { Finding } from './trade-analytics';

type Cell = string | number | null | undefined;
interface Col<T> {
  name: string;
  about: string;
  get(row: T): Cell;
}

export const myEntryFileName = (p: EntryPlan): string => `stonky-my-entry-and-exit-${p.to}.md`;
const fill = (f: Finding): string => f.text.replace(/\{(\d+)\}/g, (_, i: string) => String(f.values[Number(i)] ?? ''));
const gap = (name: string, about: string, of: (r: EntryRow) => Gap | null): Col<EntryRow>[] => [
  { name: `${name}_points`, about, get: (r) => of(r)?.gap },
  { name: `${name}_low`, about: 'its low end, 90 times in 100', get: (r) => of(r)?.ci90?.[0] },
  { name: `${name}_high`, about: 'and its high end', get: (r) => of(r)?.ci90?.[1] },
  { name: `${name}_verdict`, about: 'whether it is clear; empty: not judged', get: (r) => (of(r) ? WORDS[of(r)!.verdict] : null) },
];
const FEWER: Record<Gap['verdict'], string> = { up: 'Clearly more', down: 'Clearly fewer', luck: 'Could be luck', few: 'Too few to judge' };

export function myEntryText(p: EntryPlan, made: string, version: string): string {
  const out: string[] = [];
  const say = (...l: string[]) => out.push(...l);
  const table = <T>(name: string, rows: readonly T[], cols: readonly Col<T>[]) => {
    if (!rows.length) return;
    say('', `Columns of \`${name}\`: ${cols.map((c) => `\`${c.name}\` ${c.about}`).join('; ')}.`, '', `\`\`\`csv ${name}`, cols.map((c) => c.name).join(','), ...rows.map((r) => cols.map((c) => field(c.get(r))).join(',')), '```', '');
  };
  const key: Col<EntryRow>[] = [
    { name: 'setup', about: 'what is waited for; the main one is the first', get: (r) => SETUPS[r.setup].name },
    { name: 'way_in', about: 'the next open, or a breakout', get: (r) => TRIGGERS[r.trigger].name },
    { name: 'exit', about: 'what sells', get: (r) => WAYS[r.exit].name },
  ];
  say('# My entry and exit: your setups with your exits, on every NSE stock', '', `Made ${made} by Stonky ${version}. Prices ${p.from} to ${p.to}, ${p.sessions} sessions; the later part begins ${p.split}.`, '', '## In short', '', `**${fill(headline(p))}**`, '');
  answers(p).forEach((a, i) => say(`${i + 1}. ${a.title}: ${fill(a.say)}`));
  say('', '## How it was tested', '', ...notes(p).map((n) => `- ${n}`), '', '## The setups');
  table('setups', p.setups, [
    { name: 'setup', about: 'which', get: (s) => SETUPS[s.id].name },
    { name: 'signals', about: 'first closes, once in 20 sessions a stock', get: (s) => s.signals },
    { name: 'stocks', about: 'different ones bought', get: (s) => s.stocks },
    { name: 'trades_inside', about: 'at the next open', get: (s) => s.inside },
    { name: 'trades_breakout', about: 'over the high within ten sessions', get: (s) => s.breakout },
    { name: 'low_under_inside_pct', about: 'the setup’s low under the price paid, the middle one', get: (s) => s.distance[0] },
    { name: 'low_under_breakout_pct', about: 'the same on a breakout', get: (s) => s.distance[1] },
    { name: 'low_too_far_inside', about: 'trades where it was over 10% away', get: (s) => s.tooWide[0] },
    { name: 'low_too_far_breakout', about: 'the same on a breakout', get: (s) => s.tooWide[1] },
  ]);
  say('## Every setup, way in and exit', '', 'In a fixed order; no row is chosen for how it did.');
  table('results', p.rows, [
    ...key,
    { name: 'trades', about: 'how many', get: (r) => r.trades },
    { name: 'won_pct', about: 'that made money', get: (r) => r.all.won },
    { name: 'avg_win_pct', about: 'average of those', get: (r) => r.gain },
    { name: 'avg_loss_pct', about: 'average of the rest', get: (r) => r.loss },
    { name: 'avg_pct', about: 'average result after costs', get: (r) => r.all.ret },
    { name: 'avg_pct_low_first', about: 'a breakout’s average had the low of its day come before the buy; daily bars cannot say', get: (r) => r.kindRet },
    { name: 'random_avg_pct', about: 'the same exit from a random day of the same stocks and weeks', get: (r) => r.random.ret },
    { name: 'middle_pct', about: 'median', get: (r) => r.median },
    { name: 'worst_pct', about: 'the worst single trade', get: (r) => r.worst },
    { name: 'costs_pct', about: 'charges and slippage in the result', get: (r) => r.cost },
    { name: 'days', about: 'calendar days held, average', get: (r) => r.days },
    { name: 'over_nifty_points', about: 'average less NIFTY 50’s', get: (r) => r.all.over },
    ...gap('a_year_over_random', 'over the random days for each year in the market', (r) => r.againstRandom),
    ...gap('a_year_over_nifty', 'over NIFTY 50 for each year in the market', (r) => r.nifty),
  ]);
  say('## How the trades ended');
  table('endings', p.rows, [
    ...key,
    { name: 'stopped_pct', about: 'sold by the first stop', get: (r) => r.stopped },
    { name: 'stopped_in_5_sessions_pct', about: 'of all trades', get: (r) => r.soon },
    { name: 'stopped_in_5_low_first_pct', about: 'a breakout’s, had the low of its day come before the buy', get: (r) => r.kindSoon },
    { name: 'random_stopped_in_5_pct', about: 'of the random days', get: (r) => r.randomSoon },
    { name: 'in_5_difference', about: 'points of 100', get: (r) => r.sooner?.gap },
    { name: 'in_5_verdict', about: 'whether it is clear; empty: not judged', get: (r) => (r.sooner ? FEWER[r.sooner.verdict] : null) },
    { name: 'stopped_then_40_pct', about: 'of stop-outs a year old, over +40% within that year', get: (r) => r.missed },
    { name: 'random_then_40_pct', about: 'of the random days’', get: (r) => r.randomMissed },
    { name: 'reached_40_pct', about: 'while held', get: (r) => r.hit40 },
    { name: 'round_trips_pct', about: 'had been 20% up or more and ended at a loss', get: (r) => r.round },
    { name: 'given_back_middle_pct', about: 'of those 20% up and sold, the part of the best gain gone', get: (r) => r.back },
    { name: 'stopped_on_breakout_day_pct', about: 'bought in the day and stopped on it: the low may have come first', get: (r) => r.unsure },
    { name: 'still_held_pct', about: 'at the last close', get: (r) => r.open },
  ]);
  say(`## Before and after ${p.split}`);
  type S = { r: EntryRow; part: string; s: Side };
  table<S>('before_after', p.rows.flatMap((r): S[] => [{ r, part: 'before', s: r.before }, { r, part: 'after', s: r.after }]), [
    ...key.map((c): Col<S> => ({ ...c, get: (x) => c.get(x.r) })),
    { name: 'time', about: 'by the day bought', get: (x) => x.part },
    { name: 'trades', about: 'how many', get: (x) => x.s.n },
    { name: 'won_pct', about: 'that made money', get: (x) => x.s.won },
    { name: 'avg_pct', about: 'average result', get: (x) => x.s.ret },
    { name: 'over_nifty_points', about: 'less NIFTY 50', get: (x) => x.s.over },
    { name: 'over_nifty_a_year', about: 'for each year in the market', get: (x) => x.s.aYear },
  ]);
  say('## The main setup as an account', '', `Its signals taken in ${p.orders} random orders.`);
  table('accounts', p.accounts.flatMap((a) => (['whole', 'later'] as const).map((part) => ({ a, part, l: a[part] }))), [
    { name: 'way_in', about: 'how it is bought', get: (x) => TRIGGERS[x.a.trigger].name },
    { name: 'exit', about: 'what sells', get: (x) => WAYS[x.a.exit].name },
    { name: 'time', about: 'the whole, or the later part begun anew', get: (x) => x.part },
    { name: 'risk_asked_pct', about: 'of the account a position', get: (x) => x.a.risk },
    { name: 'position_pct', about: 'of the account in one stock, the middle one', get: (x) => x.a.size },
    { name: 'risk_taken_pct', about: 'what the stop then risks', get: (x) => x.a.taken },
    { name: 'a_year_5', about: 'percent a year, 5th of 100 orders', get: (x) => x.l.aYear[0] },
    { name: 'a_year_50', about: 'the middle', get: (x) => x.l.aYear[1] },
    { name: 'a_year_95', about: '95th', get: (x) => x.l.aYear[2] },
    { name: 'worst_fall_50', about: 'from a high, the middle order', get: (x) => x.l.fall[1] },
    { name: 'worst_fall_95', about: '95th', get: (x) => x.l.fall[2] },
    { name: 'worst_fall_of_all', about: 'the worst order', get: (x) => x.l.worstFall },
    { name: 'trades_a_year', about: 'closed', get: (x) => x.l.tradesAYear },
    { name: 'invested_pct', about: 'part of the money in stocks', get: (x) => x.l.invested },
    { name: 'orders_ahead_of_nifty_pct', about: 'made more than NIFTY 50', get: (x) => x.l.ahead },
  ]);
  table('indices', p.indices.flatMap((i) => (['whole', 'later'] as const).flatMap((part) => (i[part] ? [{ name: INDICES[i.id], part, f: i[part]! }] : []))), [
    { name: 'index', about: 'bought and held', get: (x) => x.name },
    { name: 'time', about: 'as above', get: (x) => x.part },
    { name: 'a_year_pct', about: 'made a year', get: (x) => x.f.aYear },
    { name: 'worst_fall_pct', about: 'from a high', get: (x) => x.f.fall },
  ]);
  say('## Prices that tore apart', '', p.torn.length ? 'Days to check: a split, bonus or demerger the exchange’s files did not tell of, another company under the name, or a wrong price.' : 'None were found.');
  table('torn_prices', p.torn, [
    { name: 'symbol', about: 'as it was last', get: (t) => t.symbol },
    { name: 'day', about: 'the day it opened so', get: (t) => t.day },
    { name: 'open_against_last_close_pct', about: 'the change overnight', get: (t) => t.change },
    { name: 'trades_left_out', about: 'for it', get: (t) => t.trades },
  ]);
  return `${out.join('\n').replace(/\n{3,}/g, '\n\n').trim()}\n`;
}
