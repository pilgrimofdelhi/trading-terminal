/** A paper track as one Markdown file, in the style of Edge Lab's studies. Pure. */
import { field } from './analytics-export';
import { WORDS } from './swing-plans';
import type { Finding } from './trade-analytics';
import { facts, headline, needWords, noteWords, PLACES, RULES, type OpenRow, type Track, WHY } from './tracking';

type Cell = string | number | null | undefined;
type Col<T> = [name: string, about: string, get: (row: T) => Cell];
const fill = (f: Finding): string => f.text.replace(/\{(\d+)\}/g, (_, i: string) => String(f.values[Number(i)] ?? ''));

export const trackFileName = (t: Track): string => `stonky-tracking-${t.day ?? t.from}.md`;

export function trackText(t: Track, made: string, version: string): string {
  const out: string[] = [];
  const say = (...l: string[]) => out.push(...l);
  const table = <T>(name: string, rows: readonly T[], cols: readonly Col<T>[]) => {
    if (!rows.length) return;
    say('', `Columns of \`${name}\`: ${cols.map((c) => `\`${c[0]}\` ${c[1]}`).join('; ')}.`, '', `\`\`\`csv ${name}`, cols.map((c) => c[0]).join(','), ...rows.map((r) => cols.map((c) => field(c[2](r))).join(',')), '```', '');
  };
  const open: Col<OpenRow>[] = [
    ['symbol', 'the stock', (r) => r.symbol],
    ['seen', 'the close it was a signal on', (r) => r.seen],
    ['bought', 'the day bought, at its open', (r) => r.bought],
    ['paid', 'the price with slippage', (r) => r.paid],
    ['now', 'the last close', (r) => r.now],
    ['result_pct', 'since the buy, the buy’s charges in it', (r) => r.ret],
    ['worth_rs', 'what the account holds of it', (r) => r.worth],
    ['gain_rs', 'more than it cost', (r) => r.gain],
    ['sold_at', 'the price that sells it', (r) => r.level],
    ['decided', 'sold at the next open', (r) => (r.due ? 'yes' : 'no')],
  ];
  say('# Paper tracking: your setup on days to come', '', `Made ${made} by Stonky ${version}. Begun ${t.from}, rules version ${t.version}; ${t.day ? `prices to ${t.day}, ${t.sessions} sessions` : 'no session yet'}${t.endedAt ? '; ended' : ''}. On paper only: no order was placed.`, '');
  say(`**${fill(headline(t))}**`, '', ...facts(t).map((f) => `- ${fill(f)}`), '', '## How long it needs', '', fill(needWords(t.need)));
  if (t.verdict) say('', `Verdict, said once: ${WORDS[t.verdict.verdict]}, ${t.verdict.gap.toFixed(2)} points for each year in the market${t.verdict.ci90 ? ` (${t.verdict.ci90[0].toFixed(2)} to ${t.verdict.ci90[1].toFixed(2)}, 90 times in 100)` : ''}.`);
  say('', '## The rules', '', ...RULES.map((r) => `- ${r}`), '', '## Held now', '', 'The account of your setup.');
  table('open', t.open, open);
  say('Your own plan’s, whose price that sells is the 5% stop; a close under the 50-day average does as well.');
  table('own_plan_open', t.own, open);
  say('## Signals waiting', '', 'A list on paper, not advice to buy.');
  table('tomorrow', t.tomorrow, [['symbol', 'the stock', (r) => r.symbol], ['seen', 'the close it was a signal on', (r) => r.seen], ['place', 'what the account does', (r) => PLACES[r.place]]]);
  say('## Sold');
  table('sold', t.sold, [
    ['symbol', 'the stock', (r) => r.symbol],
    ['bought', 'day', (r) => r.bought],
    ['sold', 'day', (r) => r.sold],
    ['paid', 'price with slippage', (r) => r.paid],
    ['price', 'sold at', (r) => r.price],
    ['result_pct', 'after costs', (r) => r.ret],
    ['over_nifty_points', 'less NIFTY 50 over the same days', (r) => r.over],
    ['days', 'calendar days held', (r) => r.days],
    ['gain_rs', 'for the account', (r) => r.gain],
    ['why', 'what sold it', (r) => WHY[r.why]],
  ]);
  say('## Day by day', '', '₹, each line from the same money.');
  table('days', t.lines, [
    ['day', 'the session', (l) => l.day],
    ['setup', 'your setup’s account', (l) => l.main],
    ['own_plan', 'your own plan’s', (l) => l.own],
    ['chance_5', 'the lists drawn by chance: 5th of 100', (l) => l.lists[0]],
    ['chance_50', 'the middle one', (l) => l.lists[1]],
    ['chance_95', '95th', (l) => l.lists[2]],
    ['nifty_50', 'bought and held', (l) => l.nifty50],
    ['nifty_500', 'the same', (l) => l.nifty500],
    ['caught_up_later', 'the computer was off', (l) => (l.late ? 'yes' : 'no')],
  ]);
  say('## Every signal, a place or not', '', `Bought ${t.every.bought} of ${t.every.signals}, sold again ${t.every.closed}. Average result so far ${t.every.ret?.toFixed(2) ?? '–'}%; of the ${t.every.drawn} trades drawn by chance on the same evenings ${t.every.drawnRet?.toFixed(2) ?? '–'}%. Open trades are in both as they stand: this is no verdict.`);
  if (t.notes.length) say('', '## Notes', '', ...t.notes.map((n) => `- ${fill(noteWords(n))}`));
  return `${out.join('\n').replace(/\n{3,}/g, '\n\n').trim()}\n`;
}
