/** Edge Lab's Buying in parts as one Markdown file, in the style of the studies before it. Pure. */
import { field } from './analytics-export';
import { answers, headline, notes, type PartAccount, type PartRow, type PartSide, type PartsResult, PLANS } from './parts';
import { type Gap, INDICES, WORDS } from './studies';
import type { Finding } from './trade-analytics';

type Cell = string | number | null | undefined;
type Col<T> = [name: string, about: string, get: (row: T) => Cell];

export const partsFileName = (p: PartsResult): string => `stonky-buying-in-parts-${p.to}.md`;
const fill = (f: Finding): string => f.text.replace(/\{(\d+)\}/g, (_, i: string) => String(f.values[Number(i)] ?? ''));
const gap = (name: string, about: string, of: (r: PartRow) => Gap | null): Col<PartRow>[] => [
  [name, about, (r) => of(r)?.gap],
  [`${name}_low`, 'its low end, 90 times in 100', (r) => of(r)?.ci90?.[0]],
  [`${name}_high`, 'and its high end', (r) => of(r)?.ci90?.[1]],
  [`${name}_verdict`, 'whether it is clear; empty: not judged', (r) => (of(r) ? WORDS[of(r)!.verdict] : null)],
];
const plan = <T extends { id: PartRow['id'] }>(): Col<T> => ['plan', 'how it is bought and sold', (r) => PLANS[r.id].name];
const account: Col<{ a: PartAccount; part: 'whole' | 'later' }>[] = [
  ['plan', 'how it is bought and sold', (x) => PLANS[x.a.id].name],
  ['time', 'all years, or the later part begun anew', (x) => x.part],
  ['risk_pct', 'of the account a position', (x) => x.a.risk],
  ['full_position_pct', 'of the account in one stock when full', (x) => x.a.size],
  ['a_year_5', 'percent a year, 5th of 100 orders', (x) => x.a[x.part].aYear[0]],
  ['a_year_50', 'the middle', (x) => x.a[x.part].aYear[1]],
  ['a_year_95', '95th', (x) => x.a[x.part].aYear[2]],
  ['worst_fall_50', 'from a high, the middle order', (x) => x.a[x.part].fall[1]],
  ['worst_fall_95', '95th', (x) => x.a[x.part].fall[2]],
  ['worst_fall_of_all', 'the worst order', (x) => x.a[x.part].worstFall],
  ['invested_pct', 'part of the money in stocks', (x) => x.a[x.part].invested],
  ['positions', 'held at a time on average, all years', (x) => (x.part === 'whole' ? x.a.positions : null)],
  ['passed_over_pct', 'signals without a place or the cash, all years', (x) => (x.part === 'whole' ? x.a.passed : null)],
  ['skipped_for_money_pct', 'signals with a place and not the cash, all years', (x) => (x.part === 'whole' ? x.a.short : null)],
  ['first_money_bought_pct', 'of the money planned for first buys of the signals taken, all years', (x) => (x.part === 'whole' ? x.a.firstBought : null)],
  ['later_money_bought_pct', 'of the money planned for the later parts asked for; empty: none', (x) => (x.part === 'whole' ? x.a.laterBought : null)],
  ['trades_a_year', 'closed', (x) => x.a[x.part].tradesAYear],
  ['orders_ahead_of_nifty_pct', 'made more than NIFTY 50', (x) => x.a[x.part].ahead],
];

export function partsText(p: PartsResult, made: string, version: string): string {
  const out: string[] = [];
  const say = (...l: string[]) => out.push(...l);
  const table = <T>(name: string, rows: readonly T[], cols: readonly Col<T>[]) => {
    if (!rows.length) return;
    say('', `Columns of \`${name}\`: ${cols.map((c) => `\`${c[0]}\` ${c[1]}`).join('; ')}.`, '', `\`\`\`csv ${name}`, cols.map((c) => c[0]).join(','), ...rows.map((r) => cols.map((c) => field(c[2](r))).join(',')), '```', '');
  };
  const both = (l: PartAccount[]) => l.flatMap((a) => (['whole', 'later'] as const).map((part) => ({ a, part })));
  say('# Buying in parts: a larger position behind one tight stop', '', `Made ${made} by Stonky ${version}. Prices ${p.from} to ${p.to}, ${p.sessions} sessions; the later part begins ${p.split}. The fourth look at the same years.`, '', '## In short', '', `**${fill(headline(p))}**`, '');
  answers(p).forEach((a, i) => say(`${i + 1}. ${a.title}: ${fill(a.say)}`));
  say('', '## The plans', '', ...p.rows.map((r) => `- ${PLANS[r.id].name}: ${PLANS[r.id].about.replace(/\.$/, '')}.`), '', '## How it was tested', '', ...notes(p).map((n) => `- ${n}`), '', '## Results', '', 'The plan first, then what it is held against, then the variations; no row is chosen for how it did.');
  table('results', p.rows, [
    plan<PartRow>(),
    ['stop_pct', 'on the whole', (r) => r.stop],
    ['full_position_pct', 'of the account', (r) => r.size],
    ['trades', 'how many', (r) => r.trades],
    ['won_pct', 'that made money', (r) => r.all.won],
    ['avg_r', 'average result after costs', (r) => r.all.r],
    ['avg_win_r', 'of those that made money', (r) => r.gain],
    ['avg_loss_r', 'of the rest', (r) => r.loss],
    ['middle_r', 'median', (r) => r.median],
    ['worst_r', 'the worst single trade', (r) => r.worst],
    ['avg_pct', 'on the money put in', (r) => r.all.ret],
    ['random_avg_r', 'the same from a random day of the same stocks and weeks', (r) => r.random.r],
    ['days', 'calendar days held, average', (r) => r.days],
    ['costs_pct', 'charges and slippage, of the full position', (r) => r.cost],
    ...gap('r_over_one_buy', 'R a trade over one buy with a 15% stop', (r) => r.byR),
    ...gap('money_over_one_buy', 'over it for each rupee in the market, points a year', (r) => r.byMoney),
    ...gap('money_over_nifty', 'over NIFTY 50 for each rupee in the market, points a year', (r) => r.nifty),
    ...gap('money_over_random', 'over the random days, the same', (r) => r.againstRandom),
  ]);
  say(`Against one buy with a 7% stop the plan made ${p.byR7.gap.toFixed(2)}R a trade more (${WORDS[p.byR7.verdict]}), and ${p.byMoney7.gap.toFixed(2)} points a year more for each rupee (${WORDS[p.byMoney7.verdict]}).`, '', '## Parts, and how far they went');
  table('parts', p.rows, [
    plan<PartRow>(),
    ...[1, 2, 3, 4].map((n): Col<PartRow> => [`got_${n}_pct`, `trades that got ${n} part${n > 1 ? 's' : ''}`, (r) => r.parts[n - 1]]),
    ['bought_pct', 'of the full position, on average', (r) => r.filled],
    ['first_part_r', 'what the first part made, R a trade', (r) => r.firstPart],
    ['later_parts_r', 'what the later ones added', (r) => r.added],
    ['added_then_stopped_pct', 'of trades added to and over: stopped at a loss', (r) => r.turned],
    ...[3, 5, 10].map((n, i): Col<PartRow> => [`worth_${n}r_pct`, `worth ${n}R at a close while held`, (r) => r.reached[i]]),
    ...[3, 5, 10].map((n, i): Col<PartRow> => [`ended_${n}r_pct`, `ended with ${n}R or more`, (r) => r.ended[i]]),
    ['stock_up_50_pct', 'the stock closed 50% over the first price while held', (r) => r.halfUp[0]],
    ['made_50_pct', 'ended with 50% or more on the money put in', (r) => r.halfUp[1]],
    ['given_back_pct', 'of the best, trades worth 3R and sold, the middle one', (r) => r.back],
    ['losses_in_a_row', 'the longest run in fifty trades, the middle fifty', (r) => r.losing[0]],
    ['losses_in_a_row_worst', 'the worst fifty', (r) => r.losing[1]],
    ['most_at_risk_r', 'at the stop’s own price, at any stage', (r) => r.risk],
    ['first_part_risk_r', 'what a trade that got only the first part risks', (r) => r.firstRisk],
    ['stopped_pct', 'sold by the first stop or the one on the whole', (r) => r.stopped],
    ['still_held_pct', 'at the last close', (r) => r.open],
  ]);
  say('## How often a stock rose 50% first');
  table('rallies', p.rallies, [
    ['bought', 'on a signal, or a random day', (r) => (r.id === 'setup' ? 'Your setup' : 'A random day')],
    ['known', 'buys whose 24 months are over', (r) => r.known[0]],
    ['left_out', 'for a price that tore apart in what is read', (r) => r.leftOut],
    ...['7', '8', '15'].map((f, i): Col<PartsResult['rallies'][number]> => [`before_${f}_pct`, `closed 50% up before ${f}% down, of 100`, (r) => r.share[i]]),
    ['ever', 'closed 50% up at some time in 24 months', (r) => r.share[3]],
  ]);
  say(`## Before and after ${p.split}`);
  table('before_after', p.rows.flatMap((r) => (['before', 'after'] as const).map((part) => ({ id: r.id, part, s: r[part] as PartSide }))), [
    ['plan', 'how it is bought and sold', (x) => PLANS[x.id].name],
    ['time', 'by the day of the first buy', (x) => x.part],
    ['trades', 'how many', (x) => x.s.n],
    ['won_pct', 'that made money', (x) => x.s.won],
    ['avg_r', 'average result', (x) => x.s.r],
    ['avg_pct', 'on the money put in', (x) => x.s.ret],
    ['money_over_nifty', 'for each rupee in the market, points a year', (x) => x.s.aYear],
  ]);
  say('## As accounts', '', `The signals taken in ${p.orders} random orders, 1% planned at risk a position. A position is begun only if all of it fits, and the money of its later parts is set aside for them.`);
  table('accounts', both(p.accounts), account);
  say('The same with no money set aside: each buy takes what cash there is.');
  table('accounts_money_not_set_aside', both(p.loose), account);
  for (const e of p.equal) {
    say(e.by === 'fall' ? `Each made small enough for about the same worst fall, ${e.level.toFixed(1)}%, in the middle order over all years.` : `Each made small enough for the same part of the money invested, ${e.level.toFixed(0)}%, over all years.`);
    table(`equal_${e.by}`, both(e.accounts), account);
  }
  table('indices', p.indices.flatMap((i) => (['whole', 'later'] as const).flatMap((part) => (i[part] ? [{ name: INDICES[i.id], part, f: i[part]! }] : []))), [
    ['index', 'bought and held', (x) => x.name],
    ['time', 'as above', (x) => x.part],
    ['a_year_pct', 'made a year', (x) => x.f.aYear],
    ['worst_fall_pct', 'from a high', (x) => x.f.fall],
  ]);
  say('## Prices that tore apart', '', p.torn.length ? 'Days to check: a split, bonus or demerger the exchange’s files did not tell of, another company under the name, or a wrong price.' : 'None were found.');
  table('torn_prices', p.torn, [
    ['symbol', 'as it was last', (t) => t.symbol],
    ['day', 'the day it opened so', (t) => t.day],
    ['open_against_last_close_pct', 'the change overnight', (t) => t.change],
    ['trades_left_out', 'for it', (t) => t.trades],
  ]);
  return `${out.join('\n').replace(/\n{3,}/g, '\n\n').trim()}\n`;
}
