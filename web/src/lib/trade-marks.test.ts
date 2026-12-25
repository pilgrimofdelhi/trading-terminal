import { assertEquals } from 'jsr:@std/assert@1';
import { readTradebook, type Trade } from './tradebook.ts';
import { companyOf, type Fill, fillsOfJournal, fillsOfTradebook, Isins, istMs, marksSent, TRADES } from './trade-marks.ts';

// Invented trades and stocks, all.
const trade = (over: Partial<Trade> = {}): Trade => ({ symbol: 'AAA', isin: 'INE000A01011', date: '2026-12-14', time: '2026-12-14T09:15:00', exchange: 'NSE', buy: true, qty: 10, price: 100, id: '1', order: '9', ...over });
const isins = new Isins({ nse: { INE000A01011: 'AAA_NS', INE000B01019: 'NEWNAME_NS', INE000C01017: 'M_M_NS' }, bse: { INE000A01011: 'AAA_BO', INE000D01015: 'ONLYB_BO' } });
const sent = (trades: Trade[], market = 'index:AAA_NS', look = {}, at: number | null = null) => {
  const { fills } = marksSent(fillsOfTradebook(trades), market, isins, look, at);
  return Array.from({ length: fills.length / 7 }, (_, i) => fills.slice(i * 7, i * 7 + 7));
};

Deno.test('a tradebook’s time is India’s, wherever the browser is', () => {
  // 09:15 in India is 03:45 UTC, 15:29:59 is 09:59:59.
  assertEquals(new Date(istMs('2026-12-14T09:15:00')).toISOString(), '2026-12-14T03:45:00.000Z');
  assertEquals(new Date(istMs('2026-12-14T15:29:59')).toISOString(), '2026-12-14T09:59:59.000Z');
  const [exact, dated, broken] = fillsOfTradebook([trade(), trade({ time: '2026-12-14' }), trade({ time: 'x', date: 'y' })]);
  assertEquals([exact!.dated, exact!.time, dated!.dated, dated!.time, broken], [false, Date.UTC(2026, 11, 14, 3, 45), true, Date.UTC(2026, 11, 14), undefined]);
});

Deno.test('one order’s fills share its number, and rows without order ids their second', () => {
  const orders = (l: Trade[]) => sent(l).map((f) => f[6]);
  assertEquals(orders([trade({ id: '1' }), trade({ id: '2', time: '2026-12-14T09:15:04' }), trade({ id: '3', order: '10' })]), [0, 0, 1]);
  assertEquals(orders([trade({ order: undefined }), trade({ id: '2', order: undefined }), trade({ id: '3', order: undefined, time: '2026-12-14T09:16:00' }), trade({ id: '4', order: undefined, buy: false })]), [0, 0, 1, 2]);
});

Deno.test('a stock is known by its ISIN, through a rename and on both exchanges, else by its symbol', () => {
  assertEquals(sent([trade()], 'index:AAA_BO').length, 1, 'bought on NSE, seen on BSE’s chart');
  assertEquals(sent([trade({ exchange: 'BSE' })]).length, 1, 'and the other way');
  assertEquals(sent([trade({ symbol: 'OLDNAME', isin: 'INE000B01019' })], 'index:NEWNAME_NS').length, 1, 'renamed since');
  assertEquals(sent([trade()], 'index:NEWNAME_NS').length, 0);
  assertEquals(sent([trade({ symbol: 'AAA', isin: 'INE000B01019' })]).length, 0, 'its old symbol is another company’s now');
  assertEquals(sent([trade({ isin: '', symbol: 'AAA-BE' })]).length, 1, 'no ISIN: by symbol, whatever its series');
  assertEquals(sent([trade({ isin: 'INE000A01099' })]).length, 1, 'an ISIN from before a split, on no list now');
  assertEquals(sent([trade({ isin: '', symbol: 'M&M' })], 'index:M_M_NS').length, 1);
  assertEquals(sent([trade()], 'index:AAA_NS').length, 1);
  assertEquals(['BAJAJ-AUTO', 'X-SM', 'index:M_M_NS', '3MINDIA-T'].map(companyOf), ['BAJAJ_AUTO', 'X', 'M_M', '3MINDIA']);
  assertEquals([isins.lists({ symbol: 'ZZZ', isin: '' }), isins.lists({ symbol: 'ONLYB', isin: '' }), isins.others('index:AAA_NS')], [false, true, ['index:AAA_BO']]);
  // With no list at all, symbols do.
  assertEquals(marksSent(fillsOfTradebook([trade()]), 'index:AAA_BO', new Isins(), {}, null).fills.length, 7);
});

const paper: Fill = { symbol: 'index:AAA_NS', isin: '', time: istMs('2026-12-14T10:00:00'), dated: false, buy: false, qty: 5, price: 101, source: 'paper', order: 'p1' };

Deno.test('real and paper have their own switches, under the one for all', () => {
  const all = [...fillsOfTradebook([trade()]), paper, { ...paper, source: 'dhan' as const }];
  const kinds = (look: Record<string, string>) => marksSent(all, 'index:AAA_NS', isins, look, null).fills.filter((_, i) => i % 7 === 3);
  assertEquals([kinds({}), kinds({ [TRADES.real]: '0' }), kinds({ [TRADES.paper]: '0' }), kinds({ [TRADES.on]: '0' })], [[0, 1, 0], [1], [0, 0], []]);
});

Deno.test('neither price nor quantity unless asked; colours the theme’s until chosen', () => {
  const style = (look: Record<string, string>) => marksSent([], 'index:AAA_NS', isins, look, null).style;
  assertEquals(style({}), [0, 0, 0, 0, 0, 0]);
  assertEquals(style({ [TRADES.style]: 'arrow', [TRADES.price]: '1', [TRADES.qty]: '1', [TRADES.buy]: '#0000ff', [TRADES.sell]: 'red' }), [1, 1, 1, 0xffff, 0, 0]);
  assertEquals(style({ [TRADES.amount]: '1' })[5], 1);
});

Deno.test('a replay shows only what had been done by then', () => {
  const at = (s: string, t: Trade) => sent([t], undefined, {}, istMs(s)).length;
  assertEquals([at('2026-12-14T09:15:00', trade()), at('2026-12-14T09:16:00', trade())], [0, 1]);
  const dated = trade({ time: '2026-12-14' });
  assertEquals([at('2026-12-14T15:29:00', dated), at('2026-12-14T15:30:00', dated)], [0, 1], 'a day’s trade with no time, once the day is over');
});

Deno.test('the journal’s fills are read strictly', () => {
  const ok = { time: 1_700_000_000_000, side: 'buy', qty: 5, price: 10, order: 'a', source: 'paper', market: 'index:AAA_NS' };
  const bad = [{ ...ok, qty: 0 }, { ...ok, side: 'x' }, { ...ok, source: 'x' }, { ...ok, time: null }, null];
  assertEquals(fillsOfJournal({ fills: [ok, ...bad] }).map((f) => [f.source, f.buy]), [['paper', true]]);
  assertEquals([fillsOfJournal(null), fillsOfJournal({}), fillsOfJournal({ fills: 'x' })], [[], [], []]);
});

Deno.test('fifty thousand trades read and marked while nobody waits', () => {
  const head = 'symbol,isin,trade_date,exchange,segment,series,trade_type,auction,quantity,price,trade_id,order_id,order_execution_time\n';
  const lines = Array.from({ length: 50_000 }, (_, k) => `S${k % 300},,2026-12-${String(1 + (k % 28)).padStart(2, '0')},NSE,EQ,EQ,buy,false,10,100,${k},${k >> 2},2026-12-${String(1 + (k % 28)).padStart(2, '0')}T10:00:00`);
  let at = performance.now();
  const got = readTradebook(head + lines.join('\n'));
  const read = performance.now() - at;
  const fills = fillsOfTradebook(got.trades);
  at = performance.now();
  const n = marksSent(fills, 'index:S7_NS', isins, {}, null).fills.length / 7;
  console.log(`50,000 trades: read ${read.toFixed(0)} ms, a chart's ${(performance.now() - at).toFixed(0)} ms`);
  assertEquals([got.trades.length, n], [50_000, 167]);
});
