/** The export read back as a program would, against the figures it was made from. Invented trades only. */
import { assert, assertAlmostEquals, assertEquals } from 'jsr:@std/assert@1';
// @ts-ignore: a script, untyped
import { MOCK_TRADEBOOK } from '../../scripts/mock-tradebook.mjs';
import { type ExportAsk, exportName, exportText, field } from './analytics-export.ts';
import { figuresOf, roundsOf } from './trade-analytics.ts';
import type { Context } from './trade-context.ts';
import { afterFigures, aftermathOf, holdingsOf, sinceOf } from './trade-views.ts';
import { type Trade, tradeOf } from './tradebook.ts';

const TODAY = '2026-12-23';
// Ids that would show anywhere.
const TRADES: Trade[] = MOCK_TRADEBOOK.trades.map(tradeOf).map((t: Trade, i: number) => ({ ...t, id: `TRADEID${i}`, order: `ORDERID${i}` }));
const CONTEXT = MOCK_TRADEBOOK.context as Context;
const ask = (more: Partial<ExportAsk> = {}): ExportAsk => ({ trades: TRADES, context: CONTEXT, without: null, since: '2026-11-01', today: TODAY, made: '2026-12-23 11:30', version: '1.2.3', amounts: true, ...more });

/** A CSV block's fields, quotes undone. */
function fields(line: string): string[] {
  return [...line.matchAll(/(?:^|,)(?:"((?:[^"]|"")*)"|([^,"]*))/g)].map((m) => (m[1] === undefined ? m[2]! : m[1].replaceAll('""', '"')));
}
type Row = Record<string, string>;
function read(text: string): Record<string, Row[]> {
  const out: Record<string, Row[]> = {};
  for (const [, name, body] of text.matchAll(/^```csv (\w+)\n([\s\S]*?)^```$/gm)) {
    const [head, ...lines] = body!.trimEnd().split('\n').map(fields);
    for (const l of lines) assertEquals(l.length, head!.length, `${name}: ${l.join(',')}`);
    out[name!] = lines.map((l) => Object.fromEntries(head!.map((h, i) => [h, l[i]!])));
  }
  return out;
}
const near = (cell: string | undefined, want: number, what: string, by = 0.006) => (assert(cell !== '' && cell !== undefined, what), assertAlmostEquals(Number(cell), want, by, what));

Deno.test('a field is quoted where it must be, a number plain, the unknown empty', () => {
  assertEquals(['M&M', 'A,B', 'say "x"', 'two\nlines'].map((v) => field(v)), ['M&M', '"A,B"', '"say ""x"""', '"two\nlines"']);
  assertEquals([null, undefined, Number.NaN, Number.NEGATIVE_INFINITY].map((v) => field(v)), ['', '', '', '']);
  assertEquals([1234567.891, -0.5, -0.001, 0, Number.POSITIVE_INFINITY, true, false].map((v) => field(v)), ['1234567.89', '-0.5', '0', '0', 'inf', 'yes', 'no']);
  assertEquals(field(1 / 3, 4), '0.3333');
  assertEquals(fields('a,"b,""c""",,d'), ['a', 'b,"c"', '', 'd']);
  assertEquals(exportName(TODAY), 'stonky-analytics-2026-12-23.md');
});

Deno.test('read back, the file is the analytics it was made from', () => {
  const text = exportText(ask());
  const t = read(text);
  const rounds = roundsOf(TRADES, CONTEXT);
  assert(rounds.charged);
  for (const [i, kind] of (['delivery', 'intraday', 'both'] as const).entries()) {
    const f = figuresOf(rounds.closed.filter((r) => kind === 'both' || r.kind === kind));
    const row = t.figures![i]!;
    assertEquals([row.kind, row.trades, row.won, row.lost, row.part_sold, row.losing_run], [kind, f.trades, f.wins, f.losses, f.partial, f.losing].map(String));
    near(row.win_rate_pct, f.winRate!, 'win rate');
    near(row.net_rs, f.net, 'net');
    near(row.profit_factor, f.profitFactor!, 'profit factor');
    near(row.max_drawdown_rs, f.drawdown, 'drawdown');
  }
  // Every trade, the ones left out of the figures marked; those counted add up to the net.
  assertEquals(t.trades!.length, rounds.closed.length + rounds.doubted.length + rounds.parked.length);
  const counted = t.trades!.filter((r) => r.counted === 'yes');
  assertEquals(counted.length, rounds.closed.length);
  assertAlmostEquals(counted.reduce((a, r) => a + Number(r.net_rs), 0), figuresOf(rounds.closed).net, 2);
  for (const r of t.trades!) near(r.net_rs, Number(r.got_rs) - Number(r.paid_rs) - Number(r.charges_rs), `${r.stock} net`, 0.02);
  for (const r of t.trades!) near(r.paid_rs, Number(r.shares_sold) * Number(r.avg_buy), `${r.stock} paid`, 1);
  // Split, bonus and part sold, by hand: 100 at 400 for 20 at 2,000; 100 of 200 at 100; 5 of 30 at 5,800.
  const of = (stock: string) => t.trades!.filter((r) => r.stock === stock).at(-1)!;
  assertEquals(['shares_bought', 'shares_sold', 'avg_buy', 'avg_sale', 'split', 'part_sold'].map((k) => of('HALFWAY')[k]), ['100', '100', '400', '440', 'yes', 'no']);
  assertEquals(['shares_bought', 'shares_sold', 'sold_pct', 'avg_buy', 'avg_sale', 'part_sold'].map((k) => of('BONUSCO')[k]), ['200', '100', '50', '100', '130', 'yes']);
  assertEquals(['shares_bought', 'shares_sold', 'sold_pct', 'paid_rs', 'setup', 'last_sale'].map((k) => of('KAYNES')[k]), ['30', '5', '17', '29000', 'Breakout', '2026-12-08']);
  assertEquals([of('PARTEDCO').counted, /demerger/.test(of('PARTEDCO').why_not!), of('LIQUIDBEES').why_not], ['no', true, 'cash parked in a fund']);
  // Positions, since the date, and what is under water.
  const held = holdingsOf(rounds, CONTEXT, TODAY);
  assertEquals(t.open_positions!.length, held.length);
  const open = (stock: string) => t.open_positions!.find((r) => r.stock === stock)!;
  assertEquals(['shares', 'close', 'close_on', 'worth_rs', 'open_rs', 'open_pct', 'booked_rs'].map((k) => open('NEWLEAF')[k]), ['50', '690', '2026-12-22', '34500', '4500', '15', '']);
  assertEquals(['worth_rs', 'open_rs', 'open_pct', 'no_worth_why'].map((k) => open('STILLHELD')[k]), ['', '', '', 'no prices for the stock here'], 'empty, never 0');
  assertEquals([open('KAYNES').booked_rs, t.well_under!.map((r) => r.stock)], ['1501.25', ['SINKWELL']]);
  const s = sinceOf(rounds, held, '2026-11-01', 'delivery');
  near(t.since![0]!.booked_rs, s.booked, 'since booked');
  assertEquals([t.since![0]!.closed, t.since![0]!.too_few, t.since![0]!.open_rs, t.since![0]!.begun_earlier], [String(s.closed.length), 'yes', '4500', '1']);
  // After each sale.
  const sales = aftermathOf(rounds.sales, CONTEXT, 'all', TODAY);
  assertEquals(t.sales!.length, sales.length);
  const f = afterFigures(sales.filter((x) => x.net < 0), 'd126');
  const row = t.after_sale_summary!.find((r) => r.sold_at === 'loss' && r.span === '6m')!;
  assertEquals([row.sales, row.not_yet, row.no_price, row.against_chance], [String(f.sales), String(f.yet), String(f.none), 'too few to judge']);
  near(row.ahead_points, f.gap!, 'ahead');
  near(row.change_rs, f.rupees, 'change');
  for (const [i, r] of t.sales!.entries()) {
    const now = sales[i]!.then.now;
    if (typeof now === 'object') near(r.today_pct, now.pct, 'today');
    else assertEquals(r.today_pct, '');
    assertEquals(r.worst_fall_pct === '', sales[i]!.fall === null);
  }
  assert(t.sales!.some((r) => r['1y_status'] === 'not yet' && r['1y_pct'] === '') && t.sales!.some((r) => r['3m_status'] === 'no price'));
  // The groups add up to what could be placed.
  const placed = (split: string) => [...t.groups!, ...t.groups_not_placed!].filter((r) => r.kind === 'delivery' && r.split === split).reduce((a, r) => a + Number(r.trades), 0);
  for (const split of ['Setup', 'Against NIFTY', 'Market', 'Entry day volume', 'Pocket pivot', 'Sector', 'Position size', 'Time held', 'Weekday']) assertEquals(String(placed(split)), t.figures![0]!.trades, split);
  assert(t.groups!.every((r) => (r.too_few === 'yes') === Number(r.trades) < 10));
  assertEquals(t.left_out!.find((r) => r.stock === 'OLDGIFT' && r.what === 'sale without a purchase')!.shares, '40');
  // The tables are of dates and plain numbers.
  for (const m of text.matchAll(/^```csv \w+\n([\s\S]*?)^```$/gm)) assert(!/[₹−]|\d,\d{2,3},\d{3}/.test(m[1]!.replace(/"[^"]*"/g, '')) || !/[₹−]/.test(m[1]!));
  assert(!/[₹−]/.test(text) && !/NaN|undefined|Infinity|\[object/.test(text));
});

Deno.test('the buys and sells in it give the same results again', () => {
  const t = read(exportText(ask()));
  // Read back as a tradebook: one fill a side a day.
  const back: Trade[] = t.buys_and_sells!.map((r, i) => ({ symbol: r.stock!, isin: '', date: r.date!, time: r.date!, exchange: 'NSE', buy: r.side === 'buy', qty: Number(r.shares), price: Number(r.avg_price), id: String(i) }));
  const events: Context = { left: 0, stocks: {} };
  for (const r of t.splits!) (events.stocks[r.stock!] ??= { market: 'x', events: [], days: {} }).events.push([r.date!, Number(r.factor), r.kind as 'split']);
  const again = roundsOf(back, events);
  const first = roundsOf(TRADES, { ...CONTEXT, stocks: Object.fromEntries(Object.entries(CONTEXT.stocks).map(([k, s]) => [k, { ...s, days: {} }])) });
  assertEquals([again.closed.length, again.open.length, again.unknown.length], [first.closed.length, first.open.length, first.unknown.length]);
  assertAlmostEquals(figuresOf(again.closed).net, figuresOf(first.closed).net, 5);
});

Deno.test('no ids in it, with amounts or without', () => {
  for (const amounts of [true, false]) {
    const text = exportText(ask({ amounts }));
    assert(!/TRADEID|ORDERID|INE\d|INE\w{9}|INF\w{9}|https?:|\/api|localhost|@/.test(text), 'no trade, order or security id, no address');
  }
});

Deno.test('without amounts, nothing tells them', () => {
  const text = exportText(ask({ amounts: false }));
  const t = read(text);
  // No such column, and no sentence with one.
  for (const [name, rows] of Object.entries(t)) for (const col of Object.keys(rows[0] ?? {})) assert(!/_rs$|^shares/.test(col), `${name}.${col}`);
  assert(!/₹|\bRs\b|_rs\b|`shares/.test(text));
  // Every amount and count of shares of the full file, looked for in this one's cells; small ones are any number's.
  const cells = new Set(Object.values(t).flat().flatMap((r) => Object.values(r)));
  for (const rows of Object.values(read(exportText(ask())))) for (const r of rows) for (const [col, v] of Object.entries(r)) if (/_rs$/.test(col) && Math.abs(Number(v)) >= 5000) assert(!cells.has(v) && !cells.has(String(Math.round(Number(v)))), `${col} ${v}`);
  // The proof: ten times the shares, and charges of any size, give the very same file.
  const times = (k: number) => TRADES.map((x) => ({ ...x, qty: x.qty * k }));
  const dearer: Context = { ...CONTEXT, stocks: Object.fromEntries(Object.entries(CONTEXT.stocks).map(([k, s]) => [k, { ...s, days: Object.fromEntries(Object.entries(s.days).map(([d, x]) => [d, { ...x, charges: [7, 77, 777] as [number, number, number] }])) }])) };
  assertEquals(exportText(ask({ amounts: false, trades: times(10) })), text);
  assertEquals(exportText(ask({ amounts: false, trades: times(3), context: dearer })), text);
  assert(exportText(ask({ trades: times(10) })) !== exportText(ask()), 'and with amounts it does not');
  // Results before charges, and said so: a fixed charge in a percentage would tell the size.
  assert(/results are BEFORE/.test(text));
  const h = t.trades!.find((r) => r.stock === 'HALFWAY')!;
  assertEquals([h.result_pct, h.avg_buy, h.avg_sale], ['10', '400', '440']);
  assert(t.trades!.every((r) => r.counted === 'no' || /^\d+(\.\d)?$/.test(r.size_pct_of_all_bought!)), 'a rounded share');
});

Deno.test('with no context, or no trades that count, the file says what is missing', () => {
  for (const without of ['failed', 'browser'] as const) {
    const text = exportText(ask({ context: null, without }));
    const t = read(text);
    assert(/there are no setups, sectors, splits, NIFTY comparisons/.test(text) && /BEFORE brokerage/.test(text) && /nothing can be said of what came after a sale/.test(text));
    assertEquals([t.sales, t.trades!.every((r) => r.setup === '' && r.nifty_pct === '' && r.charges_rs === ''), t.open_positions!.every((r) => r.worth_rs === '')], [undefined, true, true]);
  }
  const old = exportText(ask({ context: { left: 3, stocks: CONTEXT.stocks } }));
  assert(/NIFTY 50’s closes were not there/.test(old) && /oldest 3 stock-days/.test(old));
  const none = exportText(ask({ trades: [], context: { left: 0, stocks: {} } }));
  assertEquals([read(none).trades, read(none).figures!.map((r) => [r.trades, r.win_rate_pct, r.avg_result_pct])], [[], [['0', '', ''], ['0', '', ''], ['0', '', '']]]);
  assert(!/NaN|undefined|Infinity/.test(none));
});
