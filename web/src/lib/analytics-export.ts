/**
 * Holdings → Analytics as one file to keep or hand to somebody: words a person reads, each table a fenced CSV block a
 * program does. Every view's figures whatever is on screen, with what each column means, so nothing in it can be
 * misread without the app. Pure; panels/AnalyticsExport saves it in the browser.
 *
 * Never in it: trade and order ids, accounts, names, addresses. Without amounts, nothing in it tells how much was
 * traded: all of it stays the same if every quantity is multiplied. So its results are before charges (some are a fixed
 * sum a sale, and the gap between a gross and a net percentage would give the size away), prices are rounded to the paisa,
 * and a trade's size is a rounded share of everything bought.
 */
import { ENOUGH, entryOf, figuresOf, type Figures, type Finding, findingsOf, groupBy, isWorth, type Kind, monthsOf, NO_SETUP, type Round, roundsOf, SETUP_RULES, SPLITS, spreadOf, sum } from './trade-analytics';
import { type Context, type Entry, type NoSetup, stockKeys } from './trade-context';
import { afterFigures, type AfterFigures, aftermathOf, againstOf, FAR, fallsOf, type Holding, holdingsOf, type Horizon, HORIZONS, JUDGED, latestDay, type NoAfter, type NoWorth, SALE_DAYS, SALES, sinceOf, STANDS, STRETCHES, WELL_UNDER, wellUnder } from './trade-views';
import { type Exits, exitFindings, type Group, GROUPS, type Part, type Report, RSI_VERDICT, rsiFindings, type RsiStudy, type RsiTest, RULES as EXITS, SPANS, VERDICT, WHY as EXIT_WHY } from './exit-test';
import { APART, buildFindings, type BuildReading, type Built, ENDS, HELD as HOLDS, months, MONTHS, PLANS, type PlanRow, type Pulls, RETURN, RISES, RISK, type Rise, trendFindings, type TrendRow, type Trends, type TrendStop } from './exit-trends';
import { fyOf, type Trade } from './tradebook';

export interface ExportAsk {
  trades: readonly Trade[];
  context: Context | null;
  /** Why there is no context, where there is none. */
  without: 'browser' | 'failed' | null;
  since: string;
  /** Today in India, `YYYY-MM-DD`, and when the file is made, `YYYY-MM-DD HH:MM`. */
  today: string;
  made: string;
  version: string;
  /** Rupees and share counts in it. */
  amounts: boolean;
  /** The exit test's answers; null: not had, and why. */
  exits?: Exits | null;
  weekly?: RsiStudy | null;
  /** And how long uptrends last, with ways to build a position on each. */
  trends?: Trends | null;
  /** Why either is not here, in words. */
  noExits?: string | null;
}

// ---------------------------------------------------------------- tables

type Cell = string | number | null | undefined | boolean;

interface Col<T> {
  name: string;
  about: string;
  get(row: T): Cell;
  /** Rupees or shares: left out without amounts. */
  amount?: boolean;
  /** Decimals; 2 unless said. */
  digits?: number;
}

/** Halves away from nothing, whatever the last binary digit of a sum: the same figure is written the same way each time. */
const rounded = (v: number, digits: number): number => (Math.sign(v) * Math.round(Number((Math.abs(v) * 10 ** digits).toPrecision(12)))) / 10 ** digits || 0;

/** A CSV field: quoted where it must be; a number plain, with a point, no commas and an ASCII minus; empty for what is not known. */
export function field(v: Cell, digits = 2): string {
  if (v === null || v === undefined) return '';
  if (typeof v === 'boolean') return v ? 'yes' : 'no';
  if (typeof v === 'number') return v === Number.POSITIVE_INFINITY ? 'inf' : Number.isFinite(v) ? String(rounded(v, digits)) : '';
  return /[",\r\n]/.test(v) ? `"${v.replace(/"/g, '""')}"` : v;
}

const KINDS: readonly Kind[] = ['delivery', 'intraday', 'both'];
const pct = (part: number, whole: number): number | null => (whole > 0 ? (part / whole) * 100 : null);
const fill = (f: Finding): string => f.text.replace(/\{(\d+)\}/g, (_, i: string) => String(f.values[Number(i)] ?? ''));

/** The figures of a list of trades, as columns: used by several tables. */
interface FigureRow {
  f: Figures;
  /** All paid for them. */
  paid: number;
}
const rowOf = (list: readonly Round[]): FigureRow => ({ f: figuresOf(list), paid: sum(list.map((r) => r.cost)) });
const FIGURES: readonly Col<FigureRow>[] = [
  { name: 'trades', about: 'closed trades, parts sold included', get: (r) => r.f.trades },
  { name: 'won', about: 'trades that made money', get: (r) => r.f.wins },
  { name: 'lost', about: 'trades that lost money', get: (r) => r.f.losses },
  { name: 'even', about: 'trades that ended where they began: counted, neither won nor lost', get: (r) => r.f.even },
  { name: 'part_sold', about: 'how many of the trades are the part sold of a position still open', get: (r) => r.f.partial },
  { name: 'win_rate_pct', about: 'won / trades', get: (r) => r.f.winRate },
  { name: 'avg_gain_pct', about: 'average result of the winners, in percent of what was paid', get: (r) => r.f.avgWinPct },
  { name: 'avg_loss_pct', about: 'average result of the losers, negative', get: (r) => r.f.avgLossPct },
  { name: 'payoff', about: 'avg_gain_pct / size of avg_loss_pct; inf with no loser', get: (r) => r.f.payoff },
  { name: 'profit_factor', about: 'all rupees won / all rupees lost; inf with no loser', get: (r) => r.f.profitFactor },
  { name: 'avg_result_pct', about: 'expectancy: average result of every trade, each counting alike', get: (r) => r.f.avgPct },
  { name: 'avg_result_rs', about: 'expectancy in rupees', get: (r) => r.f.avgRs, amount: true },
  { name: 'net_rs', about: 'all results added up', get: (r) => r.f.net, amount: true },
  { name: 'charges_rs', about: 'estimated charges already taken off net_rs', get: (r) => r.f.charges, amount: true },
  { name: 'net_pct_of_paid', about: 'all results added up, in percent of all that was paid for these trades', get: (r) => pct(r.f.net, r.paid) },
  { name: 'max_drawdown_rs', about: 'deepest fall of the running total of closed results from its highest; swings of shares held are not in it', get: (r) => r.f.drawdown, amount: true },
  { name: 'max_drawdown_pct_of_paid', about: 'the same, in percent of all that was paid for these trades (not of capital)', get: (r) => pct(r.f.drawdown, r.paid) },
  { name: 'losing_run', about: 'most losing trades one after another', get: (r) => r.f.losing },
  { name: 'avg_days_winners', about: 'average calendar days the winners were held', get: (r) => r.f.winDays, digits: 1 },
  { name: 'avg_days_losers', about: 'average calendar days the losers were held', get: (r) => r.f.lossDays, digits: 1 },
];
const EXTREMES: readonly Col<FigureRow>[] = (['best', 'worst'] as const).flatMap((k): Col<FigureRow>[] => [
  { name: `${k}_stock`, about: `the trade that ${k === 'best' ? 'made' : 'lost'} the most rupees`, get: (r) => r.f[k]?.symbol },
  { name: `${k}_ended`, about: 'the day it ended', get: (r) => r.f[k]?.exit },
  { name: `${k}_pct`, about: 'its result', get: (r) => r.f[k]?.pct },
  { name: `${k}_rs`, about: 'its result in rupees', get: (r) => r.f[k]?.net, amount: true },
]);

/** Columns of a part of each row. */
const on = <T, P>(cols: readonly Col<P>[], part: (row: T) => P): Col<T>[] => cols.map((c) => ({ ...c, get: (row) => c.get(part(row)) }));

const REGIME = ['downtrend', 'choppy', 'uptrend'];
const NO_WORTH: Record<NoWorth, string> = { none: 'no prices for the stock here', before: 'no close since it was bought', old: 'latest close over 10 days older than the market’s', doubt: 'price moved by a rights issue, demerger or unexplained fall while held' };
const NO_AFTER: Record<NoAfter, string> = { yet: 'not yet', none: 'no price', jump: 'to check' };
const DOUBT = { action: 'rights issue or demerger while held moved the price over 5%', jump: 'price fell 45% or more in a day while held, no split recorded', unknown: 'lost 45% or more with no prices here to look for a split' };
const SPAN: Record<Horizon, [string, string]> = { d21: ['1m', '21 trading days'], d63: ['3m', '63 trading days'], d126: ['6m', '126 trading days'], d252: ['1y', '252 trading days'], now: ['today', 'latest close'] };

/** What the chances say of the stocks' gap to NIFTY after a sale. */
function chance(f: AfterFigures, h: Horizon): string {
  if (h === 'now') return 'not claimed: sales of all ages';
  if (f.few || f.thin || !f.likely) return 'too few to judge';
  return f.likely[0] > 0 ? 'ahead, more than chance' : f.likely[1] < 0 ? 'behind, more than chance' : 'within chance';
}

// ---------------------------------------------------------------- the file

export const exportName = (today: string): string => `stonky-analytics-${today}.md`;

/** The context with no charges: every result is then before them. */
const uncharged = (c: Context): Context => ({ ...c, stocks: Object.fromEntries(Object.entries(c.stocks).map(([k, s]) => [k, { ...s, days: Object.fromEntries(Object.entries(s.days).map(([d, { charges: _, ...day }]) => [d, day])) as unknown as typeof s.days }])) });

export function exportText(ask: ExportAsk): string {
  const { trades, amounts, today, since } = ask;
  const context = ask.context && !amounts ? uncharged(ask.context) : ask.context;
  const rounds = roundsOf(trades, context);
  const all = [...rounds.closed, ...rounds.doubted, ...rounds.parked].sort((a, b) => (a.ended < b.ended ? -1 : a.ended > b.ended ? 1 : a.id < b.id ? -1 : 1));
  const dates = trades.map((t) => t.date).sort();
  const latest = latestDay(context);
  const of = (kind: Kind) => rounds.closed.filter((r) => kind === 'both' || r.kind === kind);
  /** All bought in the counted trades and what is still held: what a trade's size is a share of. */
  const bought = sum(rounds.closed.map((r) => r.cost)) + sum(rounds.open.filter((o) => !o.parked).map((o) => o.cost));
  const size = (v: number) => (amounts ? `Rs ${Math.round(v)}` : `${field(pct(v, bought), 1)}% of all bought`);
  const priceDigits = amounts ? 4 : 2;

  const out: string[] = [];
  const say = (...lines: string[]) => out.push(...lines, '');
  /** A table: its columns told (unless they were before), then the CSV. */
  const table = <T>(name: string, rows: readonly T[], cols: readonly Col<T>[], told = false) => {
    const kept = cols.filter((c) => amounts || !c.amount);
    if (!told) say(...kept.map((c) => `- \`${c.name}\`: ${c.about}`));
    say(`\`\`\`csv ${name}`, kept.map((c) => field(c.name)).join(','), ...rows.map((r) => kept.map((c) => field(c.get(r), c.digits)).join(',')), '```');
  };

  /** His own buys with other exits. Without amounts, those before charges: a fixed sum a sale would give a size away. */
  const sayExits = (x: Exits) => {
    const r = amounts ? x.net : x.gross;
    const l = x.left;
    say(
      '## Exit test: the owner’s own buys with other exits',
      '',
      `- What it is: each delivery position (from nothing held to nothing held, or to today; ${x.positions.length} of them, ${x.open} still open), sold by a fixed rule instead of as it was. ${amounts ? 'After estimated charges.' : 'Before charges.'} Prices are adjusted for splits; what is not sold is at the latest close, ${x.asOf ?? 'none'}.`,
      `- How a rule sells: it looks at closing prices and sells at the next session’s open less ${x.slippagePct}% slippage. A stop the price gapped over is filled at that open. A day the stock was locked at its lower limit all day, or did not trade, is passed over. Nothing is bought again.`,
      `- Equal money (\`_pct\` columns): one buy on the first day at the price paid, no adding; every position counts alike. Real money (${amounts ? '\`_rs\`, ' : ''}\`pct_of_money_in\`): every lot bought before the rule’s exit; lots bought on that day or later are left out; the owner’s own part sales are not made under a rule.`,
      '- Freed cash: a shorter hold frees the money, and nothing is credited for it.',
      '- Clusters: many buys were made on the same days or theme, so there are fewer separate tries than positions. The differences from what the owner did are judged by resampling the months of entry in blocks of 3 months or more, Holm’s correction over all the rules, the same sign in both halves of the entries, and still so without the 3 positions that differ most. `Could be luck` means just that.',
      `- Not in it: ${l.parked} positions of cash parked in funds, ${l.action} held through a rights issue or demerger that moved the price, ${l.jump} with an unexplained fall of almost half or more in a day since the buy, ${l.none} with no prices here from the day bought, ${l.scale} whose price paid does not match the chart. ${x.stale} are in stocks with no price for days, at their last close.`,
      '- The rules:',
      ...r.rules.map((q) => `  - ${EXITS[q.id].name}: ${EXITS[q.id].about.replace(/\.$/, '')}.`),
      '',
      'In short:',
      '',
      ...exitFindings(x, r).map((f) => `- ${fill(f)}`),
    );
    const part = (name: string, about: string, get: (q: Report) => Part): Col<Report>[] => [
      { name: `${name}_avg_pct`, about: `average result ${about}`, get: (q) => get(q).avg },
      { name: `${name}_rs`, about: `result in rupees ${about}`, get: (q) => get(q).rs, amount: true },
    ];
    table('exit_rules', r.rules, [
      { name: 'exit', about: 'the rule', get: (q) => EXITS[q.id].name },
      { name: 'positions', about: 'positions replayed', get: () => x.positions.length },
      { name: 'avg_pct', about: 'average result, equal money', get: (q) => q.avg },
      { name: 'middle_pct', about: 'median result', get: (q) => q.median },
      { name: 'win_rate_pct', about: 'positions that made money', get: (q) => pct(q.won, x.positions.length) },
      { name: 'avg_gain_pct', about: 'average of those', get: (q) => q.avgGain },
      { name: 'avg_loss_pct', about: 'average of the rest', get: (q) => q.avgLoss },
      { name: 'worst_pct', about: 'the worst single position', get: (q) => q.worst },
      { name: 'avg_days', about: 'average calendar days held', get: (q) => q.days, digits: 1 },
      { name: 'nifty_pct', about: 'NIFTY 50’s average over the same days', get: (q) => q.nifty },
      { name: 'ahead_points', about: 'average result less NIFTY’s, points', get: (q) => q.ahead },
      { name: 'against_own_points', about: 'average difference from what the owner did, position by position', get: (q) => q.gap },
      { name: 'range_low', about: 'the low end of what that difference is in keeping with, 90 times in 100', get: (q) => q.ci90?.[0] },
      { name: 'range_high', about: 'and the high end', get: (q) => q.ci90?.[1] },
      { name: 'verdict', about: 'as told above', get: (q) => (q.verdict ? VERDICT[q.verdict] : null) },
      { name: 'result_rs', about: 'real money: made or lost', get: (q) => q.rs, amount: true },
      { name: 'money_in_rs', about: 'cost of the lots in it', get: (q) => q.paid, amount: true },
      { name: 'pct_of_money_in', about: 'real money: result in percent of the money in', get: (q) => pct(q.rs, q.paid) },
      { name: 'later_buys_rs', about: 'cost of lots bought on or after the day the rule had sold, left out', get: (q) => q.later, amount: true },
      { name: 'later_buys_positions', about: 'positions with such lots', get: (q) => q.laterPositions },
      { name: 'later_buys_pct_of_all', about: 'their cost as a rounded share of the cost of all lots', get: (q) => pct(q.later, q.later + q.paid), digits: 1 },
      { name: 'best5_sold_early', about: `of the owner’s ${r.top.length} best winners in rupees, how many the rule sold before he did`, get: (q) => (q.id === 'yours' ? null : q.topEarly) },
      { name: 'best5_kept_pct', about: 'what the rule made of those, in percent of what he made', get: (q) => (q.id === 'yours' ? null : q.topKept), digits: 0 },
      { name: 'down_half_avoided', about: `of the owner’s ${r.disasters} positions down by half or more, how many were not under the rule`, get: (q) => (q.id === 'yours' ? null : q.saved) },
      ...part('without_3_worst', 'without the rule’s own 3 largest losses', (q) => q.noLosses),
      ...part('without_3_best', 'without its own 3 largest gains', (q) => q.noGains),
      ...part('first_half', 'over the first half of the entries', (q) => q.firstHalf),
      ...part('second_half', 'over the second half', (q) => q.secondHalf),
      { name: 'first_half_against_own', about: 'difference from the owner’s own over the first half, points', get: (q) => (q.id === 'yours' ? null : q.firstHalf.gap) },
      { name: 'second_half_against_own', about: 'and over the second', get: (q) => (q.id === 'yours' ? null : q.secondHalf.gap) },
      { name: 'sold_by_stop', about: 'positions sold by its stop', get: (q) => q.byStop },
      { name: 'shaken_out', about: 'of those, how many later closed 25% or more above the first buy price; empty for a rule with no stop under it', get: (q) => q.shaken },
      { name: 'sold_by_average', about: 'by the 50-day average', get: (q) => q.byAverage },
      { name: 'sold_by_rsi', about: 'by the weekly RSI', get: (q) => q.byRsi },
      { name: 'sales_that_waited', about: 'sales with no tradable next open', get: (q) => q.waited },
      { name: 'sessions_waited', about: 'sessions they waited in all', get: (q) => q.waitedSessions },
    ]);
    say('### Every position under every exit', '', 'Equal money, in the order bought.');
    table('exit_positions', x.positions.flatMap((p, i) => r.rules.map((q, k) => ({ p, q, o: r.outcomes[i]![k]! }))), [
      { name: 'stock', about: 'its symbol', get: (v) => v.p.symbol },
      { name: 'first_buy', about: 'day of the first buy', get: (v) => v.p.entry },
      { name: 'buy_price', about: 'average price paid that day, as paid', get: (v) => v.p.price, digits: priceDigits },
      { name: 'exit', about: 'the rule', get: (v) => EXITS[v.q.id].name },
      { name: 'result_pct', about: 'equal money', get: (v) => v.o.pct },
      { name: 'result_rs', about: 'real money', get: (v) => v.o.rs, amount: true },
      { name: 'money_in_rs', about: 'cost of the lots in it', get: (v) => v.o.paid, amount: true },
      { name: 'later_buys_rs', about: 'cost of the lots left out', get: (v) => v.o.later, amount: true },
      { name: 'days', about: 'calendar days held', get: (v) => v.o.days, digits: 0 },
      { name: 'nifty_pct', about: 'NIFTY 50 over the same days', get: (v) => v.o.nifty },
      { name: 'sold_on', about: 'the day sold; empty: still held', get: (v) => v.o.sold },
      { name: 'sold_by', about: 'what sold it', get: (v) => (v.o.why ? EXIT_WHY[v.o.why] : null) },
    ]);
  };
  /** Ways to build a position. The plan is the same made-up sum for each, so no size of the owner's is in it: percent only. */
  const sayBuilt = (sets: [Built | null | undefined, string][]) => {
    const had = sets.filter((s): s is [Built, string] => !!s[0]);
    if (!had.length) return;
    say(
      '## Ways to build a position',
      '',
      '- What it is: the same money planned for the same stock on the same day, put in five ways, on the owner’s own first buys and on every start of an uptrend (told below). Each plan is 1 lakh rupees, whatever the owner put in, so every figure is a percent.',
      '- The ways:',
      ...Object.values(PLANS).map((p) => `  - ${p.name}: ${p.about.replace(/\.$/, '')}.`),
      '- Buys after the first are at the session’s open plus 0.1%, on what the close before told. On a day that cannot be bought (no trades, or locked at the upper limit all day) the money waits for the next. Shares are counted in fractions. Charges are each order’s own.',
      '- The holds:',
      ...Object.values(HOLDS).map((h) => `  - ${h.name}: ${h.about.replace(/\.$/, '')}.`),
      '- Cases too young for a hold are left out of it whole, also those already stopped. Money not put in earns nothing.',
      '- Worst fall: from the plan’s best close to a later one. Return and risk are judged against all on day one, case by case, by resampling months in blocks as long as the hold, Student’s t for how few such stretches there are, Holm’s correction over every way, hold and measure, the same sign in both halves of the time, and still so without the 3 largest.',
    );
    for (const [b, on] of had)
      for (const r of b.readings.filter((r) => r.n)) say('', `In short, ${on}, ${HOLDS[r.id].name.toLowerCase()} (${r.n} cases, ${r.young} too young):`, '', ...buildFindings(r).map((f) => `- ${fill(f)}`));
    table('build_plans', had.flatMap(([b, on]) => b.readings.flatMap((r) => r.plans.map((p) => ({ on, r, p })))), [
      { name: 'begun_on', about: 'whose first days', get: (v: { on: string; r: BuildReading; p: PlanRow }) => v.on },
      { name: 'hold', about: 'the exit', get: (v) => HOLDS[v.r.id].name },
      { name: 'way', about: 'how the money went in', get: (v) => PLANS[v.p.id].name },
      { name: 'cases', about: 'old enough for the hold', get: (v) => v.r.n },
      { name: 'result_pct_of_plan', about: 'average, in percent of the money planned', get: (v) => v.p.ret },
      { name: 'middle_pct_of_plan', about: 'median', get: (v) => v.p.median },
      { name: 'won_pct', about: 'cases that made money', get: (v) => pct(v.p.won, v.r.n) },
      { name: 'result_pct_of_put_in', about: 'everything made, in percent of everything put in', get: (v) => v.p.onPut },
      { name: 'put_in_pct', about: 'average part of the plan put in', get: (v) => v.p.put },
      { name: 'never_put_in_pct', about: 'and never', get: (v) => 100 - v.p.put },
      { name: 'price_paid_pct', about: 'average price paid against the first day’s', get: (v) => v.p.cost },
      { name: 'worst_fall_pct_of_plan', about: 'average over the cases', get: (v) => v.p.fall },
      { name: 'worst_fall_single_pct', about: 'the worst single case', get: (v) => v.p.deepest },
      { name: 'worst_fall_pct_of_put_in', about: 'all falls in percent of everything put in', get: (v) => v.p.fallOnPut },
      { name: 'stopped_pct', about: 'cases the stop sold', get: (v) => (v.r.id === 'stop' ? pct(v.p.stopped, v.r.n) : null) },
      { name: 'orders', about: 'buys, on average', get: (v) => v.p.orders, digits: 1 },
      { name: 'charges_pct', about: 'charges in percent of the plan', get: (v) => v.p.charges, digits: 3 },
      { name: 'return_against_one_buy', about: 'points of the plan, against all on day one', get: (v) => v.p.gap },
      { name: 'return_range_low', about: 'the low end, 90 times in 100', get: (v) => v.p.ci90?.[0] },
      { name: 'return_range_high', about: 'and the high end', get: (v) => v.p.ci90?.[1] },
      { name: 'return_verdict', about: 'as told above', get: (v) => (v.p.verdict ? RETURN[v.p.verdict] : null) },
      { name: 'fall_against_one_buy', about: 'the worst fall less all on day one’s; negative: a smaller fall', get: (v) => v.p.fallGap },
      { name: 'fall_range_low', about: 'the low end, 90 times in 100', get: (v) => v.p.fallCi90?.[0] },
      { name: 'fall_range_high', about: 'and the high end', get: (v) => v.p.fallCi90?.[1] },
      { name: 'risk_verdict', about: 'as told above', get: (v) => (v.p.fallVerdict ? RISK[v.p.fallVerdict] : null) },
    ]);
  };
  /** How long uptrends last, on every stock: nothing of the owner's in it. */
  const sayTrends = (t: Trends) => {
    say(
      '## How long uptrends last, on every stock',
      '',
      `- The owner’s claim: when a stock starts a new uptrend it generally runs for one to two years, with pullbacks in between. Tested on ${t.stocks} companies listed on NSE today (${t.known} with enough prices), ${t.starts} starts, ${t.from ?? '?'} to ${t.to ?? '?'}.`,
      '- A start, known at that close: the highest close of 252 sessions, the 50-day average over the 200-day, the 200-day over its own of 20 sessions before, none such in the 126 sessions before, liquid as in the RSI test. Bought at the next open that can be, plus 0.1%: the start price.',
      ...Object.values(ENDS).map((e) => `- ${e.name}: ${e.about.replace(/\.$/, '')}.`),
      '- A trend not over yet counts as running for as long as it is known (Kaplan and Meier), never as ended. Gains are of trends begun two years ago or more, except by year, where they are so far. Months are 21 sessions.',
      `- ${t.inside} starts came while the stock’s trend before still ran by the averages.`,
      '- Pullbacks: falls of 5% or more from a highest close before a new one. Stops: a close that far under, sold at the next open, within the first 12 months and before the trend’s end.',
      '- Judged: whether more than half last 12 months, and the groups by the year before against the least risen one, by resampling months in 12-month blocks with Holm’s correction, both halves of the time agreeing.',
      '- Companies delisted since are missing, and they mostly fell first: trends look longer and gains larger than they were. Much of this history was a strong market.',
      '',
      'In short:',
      '',
      ...trendFindings(t).map((f) => `- ${fill(f)}`),
    );
    type R = { end: string; group: string; x: TrendRow };
    table('trend_lengths', t.readings.flatMap((r) => [['all', r.all] as const, ...RISES.map((n, i) => [n, r.rises[i]!] as const), ...r.years.map(([y, x]) => [`began in ${y}`, x] as const)].map(([group, x]): R => ({ end: ENDS[r.id].name, group, x }))), [
      { name: 'lasts', about: 'what ends a trend', get: (v: R) => v.end },
      { name: 'group', about: 'all, by the rise of the year before, or by the year begun', get: (v) => v.group },
      { name: 'trends', about: 'how many began', get: (v) => v.x.n },
      { name: 'still_running', about: 'of them, not over yet', get: (v) => v.x.running },
      ...MONTHS.map((m, i): Col<R> => ({ name: `after_${m}_months_pct`, about: `still running after ${m} months`, get: (v) => v.x.alive[i], digits: 1 })),
      { name: 'middle_months', about: 'months until half had ended; empty: over half still run', get: (v) => months(v.x.middle), digits: 1 },
      { name: 'gains_of', about: 'trends the next figures are of', get: (v) => v.x.old },
      { name: 'end_middle_pct', about: 'median gain at the end', get: (v) => v.x.gain },
      { name: 'end_avg_pct', about: 'average', get: (v) => v.x.gainAvg },
      { name: 'peak_middle_pct', about: 'median gain at the highest close', get: (v) => v.x.peak },
      { name: 'peak_avg_pct', about: 'average', get: (v) => v.x.peakAvg },
      { name: 'gained_50_pct', about: 'percent of them up 50% or more at a close', get: (v) => v.x.half, digits: 1 },
      { name: 'gained_100_pct', about: 'and 100%', get: (v) => v.x.double, digits: 1 },
    ]);
    type P = { end: string; kind: string; x: Pulls };
    table('trend_pullbacks', t.readings.flatMap((r) => [['lasted 12 months or more', r.long] as const, ['failed before', r.failed] as const].map(([kind, x]): P => ({ end: ENDS[r.id].name, kind, x }))), [
      { name: 'lasts', about: 'what ends a trend', get: (v: P) => v.end },
      { name: 'kind', about: 'how it turned out', get: (v) => v.kind },
      { name: 'trends', about: 'how many', get: (v) => v.x.trends },
      { name: 'had_one_pct', about: 'with a pullback', get: (v) => v.x.any, digits: 1 },
      { name: 'middle_number', about: 'pullbacks of the middle trend', get: (v) => v.x.middle, digits: 1 },
      { name: 'avg_number', about: 'on average', get: (v) => v.x.each, digits: 1 },
      { name: 'a_year', about: 'for each 252 sessions of trend', get: (v) => v.x.aYear, digits: 1 },
      { name: 'depth_middle_pct', about: 'median depth', get: (v) => v.x.depth?.[0] },
      { name: 'depth_75_pct', about: '75th percentile', get: (v) => v.x.depth?.[1] },
      { name: 'depth_90_pct', about: '90th percentile', get: (v) => v.x.depth?.[2] },
      { name: 'sessions_middle', about: 'from the high to a new one, median', get: (v) => v.x.days?.[0], digits: 0 },
      { name: 'sessions_90', about: '90th percentile', get: (v) => v.x.days?.[1], digits: 0 },
      { name: 'deepest_middle_pct', about: 'the deepest pullback of each trend, median', get: (v) => v.x.deepest },
      { name: 'last_fall_pct', about: 'the fall it ended in, median', get: (v) => v.x.last },
    ]);
    type S = { end: string; s: TrendStop };
    table('trend_stops', t.readings.flatMap((r) => r.stops.map((s): S => ({ end: ENDS[r.id].name, s }))), [
      { name: 'lasts', about: 'what ends a trend', get: (v: S) => v.end },
      { name: 'under', about: 'what the stop is measured from', get: (v) => (v.s.trail ? 'the highest close' : 'the start price') },
      { name: 'stop_pct', about: 'how far under', get: (v) => v.s.pct, digits: 0 },
      { name: 'good_sold_pct', about: 'of the trends of 12 months or more, sold in those months', get: (v) => v.s.sold, digits: 1 },
      { name: 'failed_cut_pct', about: 'of the failed ones, sold before their end', get: (v) => v.s.cut, digits: 1 },
      { name: 'failed_with_pct', about: 'the failed ones’ average result with it', get: (v) => v.s.with },
      { name: 'failed_without_pct', about: 'and without', get: (v) => v.s.without },
    ]);
    table('trend_after_rise', t.rises.map((x, i) => ({ group: RISES[i]!, x })), [
      { name: 'year_before', about: 'the rise of the 252 sessions before the start', get: (v: { group: string; x: Rise }) => v.group },
      { name: 'starts', about: 'with 12 months after them', get: (v) => v.x.n },
      { name: 'avg_pct', about: 'average move over those 12 months', get: (v) => v.x.avg },
      { name: 'middle_pct', about: 'median', get: (v) => v.x.median },
      { name: 'over_nifty_points', about: 'average less NIFTY 50’s', get: (v) => v.x.over },
      { name: 'over_nifty_against_first', about: 'that, less the least risen group’s', get: (v) => v.x.gap },
      { name: 'over_nifty_verdict', about: 'whether that is clear', get: (v) => (v.x.verdict ? APART[v.x.verdict] : null) },
      { name: 'deepest_fall_middle_pct', about: 'deepest fall from a high in them, median', get: (v) => v.x.fall?.[0] },
      { name: 'deepest_fall_90_pct', about: '90th percentile', get: (v) => v.x.fall?.[1] },
      { name: 'under_start_pct', about: 'lowest close under the start price, median', get: (v) => v.x.under },
      { name: 'fall_against_first', about: 'average deepest fall less the least risen group’s', get: (v) => v.x.fallGap },
      { name: 'fall_verdict', about: 'whether that is clear', get: (v) => (v.x.fallVerdict ? APART[v.x.fallVerdict] : null) },
    ]);
  };
  /** Weekly RSI at 80 a second and third time, on every stock: nothing of the owner's in it. */
  const sayWeekly = (w: RsiStudy) => {
    say(
      '## Weekly RSI at 80 a second time, on every stock',
      '',
      `- The owner’s observation: weekly RSI passes 80 a first time and falls back while the price goes on rising; when it passes 80 again within a month or two, the price stalls. Tested on ${w.stocks} companies listed on NSE today (${w.liquid} liquid enough at some time), ${w.from ?? '?'} to ${w.to ?? '?'}, ${w.weeks} weeks.`,
      '- RSI: Wilder’s, 14 completed weeks, adjusted closes. First time: a weekly close at 80 or more after at least 13 weeks without one. Second: after a close under 80, the next at 80 or more within 9 weeks of the first. Third: after another dip, within the same 9 weeks. The one other setting shown is 13 weeks instead of 9; it was not judged.',
      '- What followed: from the next session’s open over 4, 8, 13 and 26 weeks (20, 40, 65 and 130 sessions). Liquid: 10 crore rupees traded a day over 20 days and a price of 50 or more that week.',
      '- A stall means doing worse than otherwise, so second and third times are set against strong stocks in the same weeks (RSI 70 to 80, in no such run) and against every first time. The same stocks’ own first times are shown, not tested: only a stock whose price held up gets a second time, so they look good by how they were picked.',
      `- Judged by resampling weeks in blocks as long as the span, Holm’s correction over all the tests, and the latest 30% of the time${w.split ? ` (from ${w.split})` : ''} agreeing.`,
      '- Companies delisted since are missing, and they mostly fell first: every kind of week looks better than it was.',
      '',
      'In short:',
      '',
      ...rsiFindings(w).map((f) => `- ${fill(f)}`),
    );
    const groups = Object.keys(GROUPS) as Group[];
    const COLS: Col<{ g: string; weeks: number; f: RsiStudy['groups']['first'][number] }>[] = [
      { name: 'after', about: 'what is followed', get: (r) => r.g },
      { name: 'weeks', about: 'over how many weeks', get: (r) => r.weeks },
      { name: 'times', about: 'how many, old enough for the span', get: (r) => r.f.n },
      { name: 'avg_pct', about: 'average move', get: (r) => (r.f.n ? r.f.avg : null) },
      { name: 'middle_pct', about: 'median move; empty for the strong stocks, whose weeks are averages already', get: (r) => (r.f.n ? r.f.median : null) },
      { name: 'over_nifty_points', about: 'average move less NIFTY 50’s', get: (r) => (r.f.n ? r.f.over : null) },
      { name: 'up_pct', about: 'share that was up', get: (r) => (r.f.n ? r.f.up : null), digits: 0 },
      { name: 'highest_pct', about: 'average highest close inside, in hindsight', get: (r) => (r.f.n ? r.f.high : null) },
      { name: 'lowest_pct', about: 'average lowest close inside, in hindsight', get: (r) => (r.f.n ? r.f.low : null) },
      { name: 'not_yet', about: 'too recent for the span', get: (r) => r.f.yet },
      { name: 'no_close', about: 'with no close for days by the end, at their last', get: (r) => r.f.gone },
    ];
    const by = (list: Record<string, RsiStudy['groups']['first'] | undefined>, names: readonly [string, string][]) => names.flatMap(([k, g]) => SPANS.map((weeks, i) => ({ g, weeks, f: list[k]?.[i] })).filter((r): r is { g: string; weeks: (typeof SPANS)[number]; f: RsiStudy['groups']['first'][number] } => !!r.f));
    table('rsi_after', [...by(w.groups, groups.map((k) => [k, GROUPS[k].name] as [string, string])), ...by(w.wider, [['second', 'Second time, within 13 weeks'], ['third', 'Third time, within 13 weeks']])], COLS);
    table('rsi_tests', [...w.tests.map((t) => ({ t, within: 9 })), ...w.widerGaps.map((t) => ({ t, within: 13 }))], [
      { name: 'time', about: '2: the second time, 3: the third', get: (r: { t: RsiTest; within: number }) => r.t.nth, digits: 0 },
      { name: 'within_weeks', about: 'of the first; 9 is the test, 13 the other setting', get: (r) => r.within, digits: 0 },
      { name: 'against', about: 'what it is set against', get: (r) => (r.t.against === 'strong' ? 'strong stocks, same weeks' : 'after a first time') },
      { name: 'weeks', about: 'over how many weeks', get: (r) => r.t.weeks },
      { name: 'times', about: 'compared', get: (r) => r.t.n },
      { name: 'difference_points', about: 'over NIFTY; negative: it did worse', get: (r) => (r.t.n ? r.t.gap : null) },
      { name: 'range_low', about: 'the low end, 90 times in 100', get: (r) => r.t.ci90?.[0] },
      { name: 'range_high', about: 'and the high end', get: (r) => r.t.ci90?.[1] },
      { name: 'latest_part_points', about: 'the same over the latest 30% of the time', get: (r) => r.t.held },
      { name: 'verdict', about: 'as told above', get: (r) => (r.within === 9 ? RSI_VERDICT[r.t.verdict] : 'not judged') },
    ]);
    table('rsi_by_year', w.years.flatMap((y) => SPANS.map((weeks, i) => ({ year: y.year, weeks, v: y.spans[i]! }))), [
      { name: 'year', about: 'of the second time', get: (r) => r.year, digits: 0 },
      { name: 'weeks', about: 'over how many weeks', get: (r) => r.weeks },
      { name: 'times', about: 'second times', get: (r) => r.v[0] },
      { name: 'second_over_nifty', about: 'their average less NIFTY’s, points', get: (r) => (r.v[0] ? r.v[1] : null) },
      { name: 'strong_over_nifty', about: 'strong stocks’ of the same weeks', get: (r) => r.v[2] },
      { name: 'first_over_nifty', about: 'first times’ of that year', get: (r) => r.v[3] },
    ]);
  };

  // 1. What this is.
  say('# Stonky trade analytics');
  say(
    `- Made: ${ask.made} (India), by Stonky ${ask.version || 'of an unknown version'}`,
    `- Tradebook: ${dates[0] ?? 'none'} to ${dates.at(-1) ?? 'none'}, Zerodha equity. Trades after its last day are not here, so a position shown as open may have been sold since.`,
    `- Latest close used: ${latest ?? 'none'}`,
    `- "Since" date chosen: ${since}`,
    amounts ? '- Amounts: rupees and share counts are included.' : '- Amounts: left out at the owner’s choice. There are no rupees and no share counts; sizes are shares of everything bought, rounded.',
    rounds.charged
      ? '- Charges: results are after ESTIMATED charges (a tradebook lists none): STT, exchange, SEBI, GST, stamp duty and depository charge at today’s rates for all years, no brokerage on delivery, 0.03% up to Rs 20 an order intraday. Open gains are before charges.'
      : `- Charges: results are BEFORE brokerage, STT and all other charges${amounts ? '; none could be estimated' : ', as a figure after them would give a trade’s size away'}. A delivery round trip costs roughly 0.2% to 0.3%, more on small trades.`,
  );
  const missing = [
    ...(ask.without === 'browser' ? ['The tradebook is kept in the browser only, with no server behind it: there are no setups, sectors, splits, NIFTY comparisons, prices of open positions or prices after a sale. A stock that split while held can show a loss that never happened.'] : []),
    ...(ask.without === 'failed' ? ['The server’s prices could not be read when this file was made: there are no setups, sectors, splits, NIFTY comparisons, prices of open positions or prices after a sale. A stock that split while held can show a loss that never happened.'] : []),
    ...(context && !context.nifty?.length ? ['NIFTY 50’s closes were not there: comparisons with it are empty.'] : []),
    ...([[ask.exits, 'The owner’s buys with other exits are'], [ask.exits?.build, 'The ways to build a position on the owner’s first buys are'], [ask.weekly, 'The test of weekly RSI on every stock is'], [ask.trends, 'How long uptrends last on every stock is']] as const).flatMap(([had, what]) => (had ? [] : [`${what} not in this file: ${ask.noExits ?? 'not worked out when it was made'}.`])),
    ...(context?.left ? [`The oldest ${context.left} stock-days had no look-up on the server.`] : []),
  ];
  say('## What is missing', '', ...(missing.length ? missing.map((m) => `- ${m}`) : ['- Nothing as a whole. Single gaps are empty cells, or said in a status column.']));
  say(
    '## How to read this',
    '',
    '- Each table is a CSV block opened by three backticks, `csv` and its name. Dates are YYYY-MM-DD, percentages are numbers without a sign for percent, an empty cell means not known (never zero), `inf` means divided by nothing.',
    '- Trade: one stock from nothing held to nothing held, however many buys and sales it took. Adding to it and selling in parts are one trade.',
    '- Intraday: what was both bought and sold in one stock on one day, at that day’s average prices, is a trade of its own even beside shares kept. The rest is delivery.',
    '- Part sold: what was sold of a position still open is one trade so far, first in first out, against the cost of the shares sold. When the rest is sold it becomes one full trade. The shares still held are in `open_positions` alone.',
    '- Result in percent: of everything paid for the shares sold. There is no R (risk multiple) anywhere: a tradebook has no stops.',
    '- NIFTY for a trade: what NIFTY 50 made on the same money, each lot from the close of its buy day to the close of its sale day (or the latest close).',
    '- Setups are INFERRED from daily prices before the first buy and the price paid; the owner never labelled them. The first rule that fits is the trade’s:',
    ...SETUP_RULES.map((s, i) => `  ${i + 1}. ${s.name}: ${s.rule}`),
    '- Entry-day volume and pocket pivot use the whole entry day, so they were not known when the trade was bought.',
    `- Too few to judge: under ${ENOUGH} trades in a group; under ${JUDGED} closed trades since a date; after a sale, under ${SALES} sales or ${SALE_DAYS} different selling days, or sales in under ${STRETCHES} separate stretches of time as long as the span.`,
    '- After a sale: each day a stock was sold from holdings is one sale, its price against the close 21, 63, 126 and 252 trading days later and the latest close, adjusted for splits. Each span has its own set of sales, so spans are not one path of the same trades.',
    '- Ahead: the stocks’ average less NIFTY’s over that row’s own span, in percentage points, from the day of the sale. Only `today` runs to the latest close.',
    '- Highest: the highest close from the sale to the end of the span. Worst fall: the deepest fall from a high to a later close between the sale and the latest close, the sale’s price being the first high. Both leave out the sale day’s own close and are known only in hindsight.',
    '- Left out of every figure: sales whose purchase is not in the tradebook, trades held out to be checked, and cash parked in liquid, gilt or bond funds. All are listed under `left_out`.',
  );

  // 2. Headline figures.
  say('## Figures, all years');
  table('figures', KINDS.map((kind) => ({ kind, row: rowOf(of(kind)) })), [{ name: 'kind', about: '`delivery`, `intraday` or `both`', get: (r) => r.kind }, ...on([...FIGURES, ...EXTREMES], (r: { kind: Kind; row: FigureRow }) => r.row)]);
  say('### What stands out');
  for (const kind of KINDS) {
    const found = findingsOf(of(kind), context, kind, size);
    say(`${kind}:`, '', ...(found.length ? found.map((f) => `- ${fill(f)}`) : ['- Under 20 trades: too few to say.']));
  }
  const years = [...new Set(rounds.closed.map((r) => fyOf(r.exit)))].sort();
  say('## By financial year', '', 'April to March, by the day a trade ended. Other columns as in `figures`.');
  table('by_year', years.flatMap((fy) => KINDS.map((kind) => ({ fy, kind, row: rowOf(of(kind).filter((r) => fyOf(r.exit) === fy)) })).filter((x) => x.row.f.trades)), [{ name: 'year', about: '', get: (r) => r.fy }, { name: 'kind', about: '', get: (r) => r.kind }, ...on(FIGURES, (r: { fy: string; kind: Kind; row: FigureRow }) => r.row)], true);
  say('## By month');
  table('by_month', KINDS.flatMap((kind) => monthsOf(of(kind)).map((m) => ({ kind, ...m, paid: sum(of(kind).filter((r) => r.exit.startsWith(m.month)).map((r) => r.cost)) }))), [
    { name: 'month', about: 'the month trades ended in; those with none are listed with 0 trades', get: (r) => r.month },
    { name: 'kind', about: 'as above', get: (r) => r.kind },
    { name: 'trades', about: 'trades that ended', get: (r) => r.trades },
    { name: 'net_rs', about: 'their results added up', get: (r) => r.net, amount: true },
    { name: 'net_pct_of_paid', about: 'the same in percent of what was paid for them', get: (r) => pct(r.net, r.paid) },
  ]);
  say('## Spread of results');
  table('spread', KINDS.flatMap((kind) => spreadOf(of(kind)).map((b) => ({ kind, ...b }))), [
    { name: 'kind', about: 'as above', get: (r) => r.kind },
    { name: 'from_pct', about: 'results from this; empty: no lower end', get: (r) => (Number.isFinite(r.from) ? r.from : null) },
    { name: 'below_pct', about: 'to under this; empty: no upper end', get: (r) => (Number.isFinite(r.to) ? r.to : null) },
    { name: 'trades', about: 'trades in it', get: (r) => r.trades },
  ]);

  // 3. The groups.
  const splits = KINDS.flatMap((kind) => SPLITS.filter((s) => s.id === 'weekday' || isWorth(s.id, of(kind), kind)).map((s) => ({ kind, s, g: groupBy(s.id, of(kind), context, size) })));
  say('## Groups', '', 'Trades split one way at a time. What each split is:', '', ...SPLITS.map((s) => `- ${s.name}: ${s.about}`), '', 'Other columns as in `figures`.');
  table('groups', splits.flatMap(({ kind, s, g }) => g.rows.map((row) => ({ kind, split: s.name, row }))), [
    { name: 'kind', about: '', get: (r) => r.kind },
    { name: 'split', about: '', get: (r) => r.split },
    { name: 'group', about: '', get: (r) => r.row.name },
    { name: 'too_few', about: '', get: (r) => r.row.few },
    ...FIGURES.filter((c) => !c.name.endsWith('_of_paid')).map((c): Col<{ kind: Kind; split: string; row: { name: string; few: boolean; figures: Figures } }> => ({ ...c, get: (r) => c.get({ f: r.row.figures, paid: 0 }) })),
  ], true);
  table('groups_not_placed', splits.flatMap(({ kind, s, g }) => g.without.map((w) => ({ kind, split: s.name, ...w }))), [
    { name: 'kind', about: 'as above', get: (r) => r.kind },
    { name: 'split', about: 'the split they could not be placed in', get: (r) => r.split },
    { name: 'why', about: 'why not', get: (r) => r.why },
    { name: 'trades', about: 'how many', get: (r) => r.trades },
  ]);

  // 4. The trades.
  const sector = (key: string) => context?.stocks[key]?.sector;
  const entry = (r: Round) => entryOf(r, context);
  const setup = (e: Entry | null) => (e ? (SETUP_RULES.find((s) => s.id === e.setup)?.name ?? null) : null);
  const noSetup = (e: Entry | null) => (setup(e) ? null : e ? (NO_SETUP[e.setup as NoSetup] ?? null) : 'no prices here for the stock');
  const [doubted, parked] = [new Set(rounds.doubted), new Set(rounds.parked)];
  say('## Trades', '', 'Every closed trade and part sold, in the order they ended. Shares and prices of a stock that split are as they were counted at the last sale (of a part sold, as counted today).');
  table('trades', all, [
    { name: 'stock', about: 'its symbol', get: (r) => r.symbol },
    { name: 'kind', about: '`delivery` or `intraday`', get: (r) => r.kind },
    { name: 'counted', about: 'whether it is in the figures', get: (r) => !doubted.has(r) && !parked.has(r) },
    { name: 'why_not', about: 'if not, why', get: (r) => (r.doubt ? `to check: ${DOUBT[r.doubt]}` : parked.has(r) ? 'cash parked in a fund' : null) },
    { name: 'first_buy', about: 'day of the first buy', get: (r) => r.entry },
    { name: 'last_buy', about: 'day of the latest buy: later than first_buy if it was added to', get: (r) => r.added },
    { name: 'last_sale', about: 'day of the last sale (of a part sold, the latest)', get: (r) => r.exit },
    { name: 'days', about: 'calendar days between the first buy and the last sale', get: (r) => r.days },
    { name: 'shares_bought', about: 'shares bought; more than shares_sold if part sold', get: (r) => r.partial?.of ?? r.qty, amount: true, digits: 4 },
    { name: 'shares_sold', about: 'shares sold, which the result is on', get: (r) => r.qty, amount: true, digits: 4 },
    { name: 'sold_pct', about: 'shares sold in percent of those bought', get: (r) => (r.partial ? pct(r.partial.sold, r.partial.of) : 100), digits: 0 },
    { name: 'avg_buy', about: 'average price paid for the shares sold', get: (r) => r.cost / r.qty, digits: priceDigits },
    { name: 'avg_sale', about: 'average price they were sold at', get: (r) => r.got / r.qty, digits: priceDigits },
    { name: 'paid_rs', about: 'paid for the shares sold', get: (r) => r.cost, amount: true },
    { name: 'got_rs', about: 'got for them', get: (r) => r.got, amount: true },
    { name: 'charges_rs', about: 'estimated charges; empty if none could be estimated', get: (r) => (rounds.charged ? r.charges : null), amount: true },
    { name: 'net_rs', about: 'got less paid less charges', get: (r) => r.net, amount: true },
    { name: 'size_pct_of_all_bought', about: 'paid, as a rounded share of everything bought for the counted trades and open positions', get: (r) => pct(r.cost, bought), digits: 1 },
    { name: 'result_pct', about: amounts ? 'net in percent of paid' : 'before charges, in percent of what was paid', get: (r) => r.pct },
    { name: 'nifty_pct', about: 'NIFTY 50 on the same money and days; empty for intraday', get: (r) => r.nifty },
    { name: 'part_sold', about: 'the rest is still held', get: (r) => !!r.partial },
    { name: 'split', about: 'held through a split or bonus, adjusted for it', get: (r) => r.split },
    { name: 'setup', about: 'inferred from prices before the first buy', get: (r) => setup(entry(r)) },
    { name: 'no_setup_why', about: 'why there is no setup', get: (r) => noSetup(entry(r)) },
    { name: 'from_50d_avg_pct', about: 'price paid against the 50-day average of the days before', get: (r) => entry(r)?.from50 },
    { name: 'from_200d_avg_pct', about: 'the same for the 200-day average', get: (r) => entry(r)?.from200 },
    { name: 'from_50d_high_pct', about: 'price paid against the highest price of the 50 days before', get: (r) => entry(r)?.fromHigh },
    { name: 'rs_vs_nifty_points', about: 'the stock’s three months to the day before, less NIFTY’s, in points', get: (r) => entry(r)?.rs },
    { name: 'market', about: 'the market regime the day before', get: (r) => REGIME[entry(r)?.regime ?? -1] },
    { name: 'entry_day_volume_x', about: 'entry day’s whole volume over its 50-day average', get: (r) => entry(r)?.dayVolume },
    { name: 'entry_day_pocket_pivot', about: 'whether the entry day closed as a pocket pivot', get: (r) => entry(r)?.dayPivot },
    { name: 'sector', about: 'as listed today', get: (r) => sector(r.key) },
  ]);

  // 5. What is held.
  const held = holdingsOf({ ...rounds, open: rounds.open.map((o) => ({ ...o, parked: false })) }, context, today);
  const cash = new Set(rounds.open.filter((o) => o.parked).map((o) => o.key));
  const holdings = held.filter((h) => !cash.has(h.key));
  const part = new Map(all.filter((r) => r.partial).map((r) => [r.key, r]));
  const last = (h: Holding) => context?.stocks[h.key]?.last;
  const HELD: Col<Holding>[] = [
    { name: 'stock', about: 'its symbol', get: (h) => h.symbol },
    { name: 'first_buy', about: 'day of the first buy', get: (h) => h.entry },
    { name: 'last_buy', about: 'day of the latest buy', get: (h) => h.added },
    { name: 'days', about: 'calendar days since the first buy', get: (h) => h.days },
    { name: 'shares', about: 'shares still held, splits and bonuses counted', get: (h) => h.qty, amount: true, digits: 4 },
    { name: 'avg_cost', about: 'their average cost, first in first out, adjusted for splits', get: (h) => h.cost / h.qty, digits: priceDigits },
    { name: 'close', about: 'the stock’s latest close here', get: (h) => last(h)?.[1] },
    { name: 'close_on', about: 'its day', get: (h) => last(h)?.[0] },
    { name: 'cost_rs', about: 'cost of the shares still held', get: (h) => h.cost, amount: true },
    { name: 'worth_rs', about: 'worth at that close; empty where no_worth_why says', get: (h) => h.worth, amount: true },
    { name: 'open_rs', about: 'worth less cost, before charges, not final', get: (h) => h.gain, amount: true },
    { name: 'open_pct', about: 'the same in percent of cost', get: (h) => h.pct },
    { name: 'nifty_pct', about: 'NIFTY 50 on the same money from the days bought to that close', get: (h) => h.nifty },
    { name: 'size_pct_of_all_bought', about: 'cost of what is held as a rounded share of everything bought', get: (h) => (cash.has(h.key) ? null : pct(h.cost, bought)), digits: 1 },
    { name: 'booked_rs', about: 'made on the part already sold, before charges; it is in `trades` as a part sold, so do not add it again', get: (h) => (part.has(h.key) ? h.booked : null), amount: true },
    { name: 'booked_pct', about: 'the result of the part already sold, as in `trades`', get: (h) => part.get(h.key)?.pct },
    { name: 'no_worth_why', about: 'why it has no worth; such positions are in no total', get: (h) => (cash.has(h.key) ? 'cash parked in a fund' : h.why ? NO_WORTH[h.why] : null) },
    { name: 'sector', about: 'as listed today', get: (h) => sector(h.key) },
  ];
  say('## Open positions', '', 'Shares still held by the tradebook’s last day. Open results are not final.');
  table('open_positions', held, HELD);

  // 6. Since a date.
  say(`## Since ${since}`, '', `Trades whose first buy was on or after ${since}, whenever they ended; one begun before and added to later belongs to its first buy and is not here. Closed ones alone make a short stretch look worse than it is, as trades cut quickly close first; counting open gains as won would make it look better. Open positions are the same in \`delivery\` and \`both\`.`);
  table('since', KINDS.map((kind) => {
    const s = sinceOf(rounds, holdings, since, kind);
    const priced = s.open.filter((h) => h.gain !== null);
    return { kind, s, f: figuresOf(s.closed), paid: sum(s.closed.map((r) => r.cost)), closed: againstOf(s.closed), open: againstOf(priced), priced: priced.length };
  }), [
    { name: 'kind', about: 'as above', get: (r) => r.kind },
    { name: 'closed', about: 'closed trades and parts sold', get: (r) => r.f.trades },
    { name: 'too_few', about: `under ${JUDGED} closed`, get: (r) => r.f.trades < JUDGED },
    { name: 'win_rate_pct', about: 'of the closed alone', get: (r) => r.f.winRate },
    { name: 'booked_rs', about: 'results of the closed', get: (r) => r.s.booked, amount: true },
    { name: 'booked_pct_of_paid', about: 'the same in percent of what was paid for them', get: (r) => pct(r.s.booked, r.paid) },
    { name: 'closed_avg_pct', about: 'average result of the closed that have NIFTY’s for their days', get: (r) => r.closed.avg },
    { name: 'closed_nifty_pct', about: 'NIFTY’s average for them', get: (r) => r.closed.nifty },
    { name: 'closed_beat_nifty', about: 'how many did better than NIFTY', get: (r) => r.closed.beat },
    { name: 'closed_compared', about: 'how many were compared', get: (r) => r.closed.trades },
    { name: 'open', about: 'positions still open', get: (r) => r.s.open.length },
    { name: 'open_with_price', about: 'how many of them have a price; the open figures are of these alone', get: (r) => r.priced },
    { name: 'open_cost_rs', about: 'their cost', get: (r) => (r.priced ? r.s.openCost : null), amount: true },
    { name: 'open_rs', about: 'their open result', get: (r) => (r.priced ? r.s.openGain : null), amount: true },
    { name: 'open_pct_of_cost', about: 'the same in percent of cost', get: (r) => pct(r.s.openGain, r.s.openCost) },
    { name: 'open_avg_pct', about: 'average open result of those compared with NIFTY', get: (r) => r.open.avg },
    { name: 'open_nifty_pct', about: 'NIFTY’s average for them', get: (r) => r.open.nifty },
    { name: 'open_beat_nifty', about: 'how many did better', get: (r) => r.open.beat },
    { name: 'together_rs', about: 'booked and open added up', get: (r) => (r.s.open.length && !r.priced ? null : r.s.booked + r.s.openGain), amount: true },
    { name: 'begun_earlier', about: 'begun before the date and added to since: left out', get: (r) => r.s.earlier },
  ]);
  say('## Open and well under cost', '', `Every open position ${-WELL_UNDER}% or more under its cost, whenever bought, the oldest first. Columns as in \`open_positions\`.`);
  table('well_under', wellUnder(holdings), HELD, true);

  // 7. After each sale.
  const sales = aftermathOf(rounds.sales, context, 'all', today);
  say('## After I sold');
  if (!context) say('No prices, so nothing can be said of what came after a sale.');
  else {
    const sides = { gain: sales.filter((s) => s.net >= 0), loss: sales.filter((s) => s.net < 0) };
    say('Sales at a gain and at a loss apart. `today` mixes sales of a few days and of years ago.');
    table('after_sale_summary', (['gain', 'loss'] as const).flatMap((k) => HORIZONS.map((h) => ({ k, h, f: afterFigures(sides[k], h), got: sum(sides[k].filter((s) => typeof s.then[h] === 'object').map((s) => s.got)) }))), [
      { name: 'sold_at', about: 'a `gain` or a `loss`', get: (r) => r.k },
      { name: 'span', about: 'from the sale: 1m, 3m, 6m and 1y are 21, 63, 126 and 252 trading days; today is the latest close', get: (r) => SPAN[r.h][0] },
      { name: 'sales', about: 'sales old enough and with a price then', get: (r) => r.f.sales },
      { name: 'selling_days', about: 'different days they were made on', get: (r) => r.f.days },
      { name: 'avg_pct', about: 'average move from the price sold at', get: (r) => r.f.avg },
      { name: 'middle_pct', about: 'the median move', get: (r) => r.f.median },
      { name: 'nifty_pct', about: 'NIFTY 50’s average over the same days', get: (r) => r.f.nifty },
      { name: 'ahead_points', about: 'the stocks’ average less NIFTY’s over this span', get: (r) => r.f.gap },
      { name: 'against_chance', about: 'whether that gap is more than chance would usually give', get: (r) => chance(r.f, r.h) },
      { name: 'stretches', about: `separate stretches of time as long as the span that the sales fall in; ${STRETCHES} are needed`, get: (r) => (r.h === 'now' ? null : r.f.stretches) },
      { name: 'rose', about: 'stood above the price sold at', get: (r) => r.f.rose },
      { name: 'fell', about: 'stood below it', get: (r) => r.f.fell },
      { name: 'highest_avg_pct', about: 'average of each one’s highest close by then, in hindsight', get: (r) => r.f.high },
      { name: 'middle_days_since', about: 'median calendar days from the sale', get: (r) => r.f.age, digits: 0 },
      { name: 'change_rs', about: 'what the shares sold were worth then, less what they were sold for, added up', get: (r) => (r.f.sales ? r.f.rupees : null), amount: true },
      { name: 'change_pct_of_got', about: 'the same in percent of what they were sold for: large sales count more than in avg_pct', get: (r) => pct(r.f.rupees, r.got) },
      { name: 'not_yet', about: 'sales too recent', get: (r) => r.f.yet },
      { name: 'no_price', about: 'sales with no price then: suspended, delisted or not followed. Such stocks have mostly fallen, so the figures flatter what was sold', get: (r) => r.f.none },
      { name: 'to_check', about: 'sales followed by an unexplained fall, left out', get: (r) => r.f.jump },
    ]);
    const falls = fallsOf(sales);
    say('### Falls on the way to today', '', 'Hindsight: while a stock was falling nobody could know which would come back, so read the falls of those down today beside the others.');
    table('after_sale_falls', STANDS.map((k) => ({ k, ...falls[k] })), [
      { name: 'stands_today', about: 'against the price sold at', get: (r) => (r.k === 'far' ? `up ${FAR}% or more` : r.k === 'up' ? `up by under ${FAR}%` : 'down') },
      { name: 'sales', about: 'sales with a price today', get: (r) => r.sales },
      { name: 'middle_worst_fall_pct', about: 'median of their worst falls, as a positive size', get: (r) => r.middle },
      { name: 'deepest_fall_pct', about: 'the deepest', get: (r) => r.deepest },
      { name: 'too_few', about: `under ${SALES} sales or ${SALE_DAYS} days`, get: (r) => r.few },
    ]);
    say('### Every sale');
    table('sales', sales, [
      { name: 'stock', about: 'its symbol', get: (s) => s.symbol },
      { name: 'sold_on', about: 'the day', get: (s) => s.date },
      { name: 'price', about: 'average price of that day’s sale, as sold (not adjusted for later splits)', get: (s) => s.price, digits: priceDigits },
      { name: 'shares', about: 'shares sold whose cost is known, less any also bought that day', get: (s) => s.got / s.price, amount: true, digits: 4 },
      { name: 'paid_rs', about: 'what they cost', get: (s) => s.cost, amount: true },
      { name: 'got_rs', about: 'what they were sold for', get: (s) => s.got, amount: true },
      { name: 'net_rs', about: 'result of this sale', get: (s) => s.net, amount: true },
      { name: 'result_pct', about: 'in percent of cost', get: (s) => s.pct },
      ...HORIZONS.flatMap((h): Col<(typeof sales)[number]>[] => {
        const [n, words] = SPAN[h];
        const then = (s: (typeof sales)[number]) => (typeof s.then[h] === 'object' ? s.then[h] : null);
        return [
          { name: `${n}_status`, about: `${words}: \`ok\`, \`not yet\`, \`no price\` or \`to check\``, get: (s) => (typeof s.then[h] === 'object' ? 'ok' : NO_AFTER[s.then[h]]) },
          { name: `${n}_pct`, about: 'the close then against the sale’s price', get: (s) => then(s)?.pct },
          { name: `${n}_nifty_pct`, about: 'NIFTY 50 over the same days', get: (s) => then(s)?.nifty },
          { name: `${n}_highest_pct`, about: 'highest close by then against the sale’s price', get: (s) => then(s)?.high },
        ];
      }),
      { name: 'today_days', about: 'calendar days from the sale to the latest close', get: (s) => (typeof s.then.now === 'object' ? s.then.now.days : null) },
      { name: 'worst_fall_pct', about: 'worst fall, as a positive size; 0 if it never fell', get: (s) => s.fall?.worst },
      { name: 'fall_from', about: 'day of the high it fell from (the sale’s, if from its price)', get: (s) => (s.fall?.worst ? s.fall.from : null) },
      { name: 'fall_to', about: 'day of the low', get: (s) => (s.fall?.worst ? s.fall.to : null) },
      { name: 'back_on', about: 'first day back at that high; empty: not yet', get: (s) => s.fall?.back },
      { name: 'lowest_under_price_pct', about: 'how far the lowest close was under the sale’s price; 0 if never', get: (s) => s.fall?.under },
      { name: 'lowest_on', about: 'its day', get: (s) => s.fall?.underOn },
    ]);
  }

  // 8. The exit test.
  if (ask.exits) sayExits(ask.exits);
  sayBuilt([[ask.exits?.build, 'the owner’s own first buys'], [ask.trends?.build, 'every uptrend start']]);
  if (ask.weekly) sayWeekly(ask.weekly);
  if (ask.trends) sayTrends(ask.trends);

  // 9. What is left out.
  const keys = stockKeys(trades);
  const names = new Map<string, string>();
  [...trades].map((t, i) => ({ t, key: keys[i]! })).sort((a, b) => (a.t.time < b.t.time ? -1 : a.t.time > b.t.time ? 1 : 0)).forEach(({ t, key }) => names.set(key, t.symbol));
  const nameOf = (key: string) => names.get(key) ?? key;
  interface Out { what: string; stock: string; date?: string; qty?: number; why?: string }
  const left: Out[] = [
    ...rounds.unknown.map((u) => ({ what: 'sale without a purchase', stock: u.symbol, date: u.date, qty: u.qty, why: 'not in the tradebook: bought before its first day, an IPO, a rights issue or a transfer' })),
    ...rounds.doubted.map((r) => ({ what: 'trade to check', stock: r.symbol, date: r.exit, qty: r.qty, why: DOUBT[r.doubt!] })),
    ...rounds.parked.map((r) => ({ what: 'cash parked', stock: r.symbol, date: r.exit, qty: r.qty, why: 'a liquid, gilt or bond fund' })),
    ...holdings.filter((h) => h.why).map((h) => ({ what: 'open position with no worth', stock: h.symbol, qty: h.qty, why: NO_WORTH[h.why!] })),
    ...(context ? [...names].filter(([key]) => !context.stocks[key]?.market).map(([, stock]) => ({ what: 'stock with no prices', stock, why: 'not listed here now: no setup, no split check, nothing after a sale' })) : []),
  ];
  say('## Left out');
  table('left_out', left, [
    { name: 'what', about: 'what it is', get: (r) => r.what },
    { name: 'stock', about: 'its symbol', get: (r) => r.stock },
    { name: 'date', about: 'the day of the sale', get: (r) => r.date },
    { name: 'shares', about: 'how many', get: (r) => r.qty, amount: true, digits: 4 },
    { name: 'why', about: 'why it is left out', get: (r) => r.why },
  ]);

  // 9. The buys and sells.
  const days = new Map<string, { date: string; stock: string; side: string; qty: number; value: number }>();
  trades.forEach((t, i) => {
    const id = `${t.date}|${nameOf(keys[i]!)}|${t.buy ? 'buy' : 'sell'}`;
    const d = days.get(id) ?? { date: t.date, stock: nameOf(keys[i]!), side: t.buy ? 'buy' : 'sell', qty: 0, value: 0 };
    days.set(id, { ...d, qty: d.qty + t.qty, value: d.value + t.qty * t.price });
  });
  say('## Buys and sells', '', 'All fills of a stock, side and day added up, as traded: shares and prices are not adjusted for splits, which are in the next table.');
  table('buys_and_sells', [...days].sort(([a], [b]) => (a < b ? -1 : 1)).map(([, d]) => d), [
    { name: 'date', about: 'the day', get: (d) => d.date },
    { name: 'stock', about: 'by its latest symbol', get: (d) => d.stock },
    { name: 'side', about: '`buy` or `sell`', get: (d) => d.side },
    { name: 'shares', about: 'shares', get: (d) => d.qty, amount: true, digits: 4 },
    { name: 'avg_price', about: 'average price', get: (d) => d.value / d.qty, digits: priceDigits },
    { name: 'size_pct_of_all_bought', about: 'value as a rounded share of everything bought', get: (d) => pct(d.value, bought), digits: 1 },
  ]);
  say('## Splits and the like', '', 'From the first trade of each stock on. On its day, `split` and `bonus` multiply shares by 1 / factor and prices by factor; `other` (rights, demerger) and `jump` (an unexplained fall) moved the price alone.');
  table('splits', Object.entries(context?.stocks ?? {}).flatMap(([key, s]) => s.events.map(([date, factor, kind]) => ({ stock: nameOf(key), date, factor, kind }))), [
    { name: 'stock', about: 'its symbol', get: (r) => r.stock },
    { name: 'date', about: 'the day it took effect', get: (r) => r.date },
    { name: 'kind', about: '`split`, `bonus`, `other` or `jump`', get: (r) => r.kind },
    { name: 'factor', about: 'price after / price before', get: (r) => r.factor, digits: 6 },
  ]);
  // The page's own minus sign, in its sentences, as a program and a keyboard have it.
  return out.join('\n').replaceAll('−', '-');
}
