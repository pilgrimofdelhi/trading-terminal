/// <reference lib="deno.ns" />
/// <reference lib="dom" />
import { assert, assertEquals } from 'jsr:@std/assert@1';
import {
  type BtTrade,
  cellGrid,
  cellShade,
  allCosts,
  cellTip,
  columnsOf,
  perTradeRs,
  stressLabel,
  type Summary,
  curvePaths,
  expectedFalse,
  exitId,
  groupScreens,
  linePaths,
  type Matrix,
  matrixGroups,
  momentumWarnings,
  type ModelSpec,
  pairCount,
  parseTodayPairs,
  parseVariant,
  DEFAULT_CHOICES,
  edgeApi,
  exitTxt,
  holdTxt,
  nextSession,
  numIn,
  parseRun,
  parseToday,
  pctTxt,
  pictureOfTrade,
  planWithPicks,
  progressFrac,
  progressTxt,
  rowKey,
  rsTxt,
  rTxt,
  sortTrades,
  todayFor,
  todayQuery,
  todayVariantId,
  type Today,
  variantsOf,
} from './edgelab.ts';
import type { PlanItem } from './trade.ts';
import { addPanel, indiaWorkspace, newPanel, PANEL_TITLE, PANEL_TYPES, validate, type EdgeLabPanelState } from '../workspace/model.ts';

function trade(over: Partial<BtTrade> = {}): BtTrade {
  return {
    id: 'a-1', symbol: 'TITAN_NS', sector: 'Consumer', day: '2025-01-06', entryTs: Date.UTC(2025, 0, 6, 4, 0), entryPrice: 100.65, qty: 3030, initialStop: 99,
    stopBasis: 'dayLow', riskRs: 4999.5, exitTs: Date.UTC(2025, 0, 6, 9, 45), exitDay: '2025-01-06', exitPrice: 104.2, exitReason: 'trail', partial: true, carried: false,
    holdMin: 345, gross: 9000, charges: 120, interest: 0, net: 8880, r: 1.78, rGross: 1.8, maeR: 0.2, mfeR: 2.4,
    legs: [{ ts: Date.UTC(2025, 0, 6, 5, 0), qty: 1515, price: 104.68, kind: 'partial' }, { ts: Date.UTC(2025, 0, 6, 9, 45), qty: 1515, price: 103.7, kind: 'exit' }],
    rvol: 3.1, abovePdhPct: 0.6, entryNo: 1, niftyAboveSma: true, breadth: 61, rs3m: 4.2, salesYoy: 31, profitYoy: 40, ...over,
  };
}

Deno.test('the run tab\'s choices make the variants, ids matching the today list\'s', () => {
  const v = variantsOf(DEFAULT_CHOICES);
  assertEquals(v.map((x) => x.id), ['a', 'b', 'c']);
  assertEquals(v[0]!.filters, []);
  assertEquals(v[1]!.filters, [{ kind: 'salesYoy', minPct: 25 }]);
  assertEquals(v[2]!.filters, [{ kind: 'salesYoy', minPct: 25 }, { kind: 'profitYoy', minPct: 25 }]);
  const extra = variantsOf({ ...DEFAULT_CHOICES, a: false, growth: 30, regime: true, rs: true });
  assertEquals(extra.map((x) => x.id), ['b-mkt-rs', 'c-mkt-rs']);
  assertEquals(extra[0]!.filters.map((f) => f.kind), ['salesYoy', 'niftyAboveSma', 'niftyNotDown', 'relStrength']);
  assert(extra[1]!.label.includes('> 30%') && extra[1]!.label.endsWith('+ market + RS'));
  assertEquals(variantsOf({ ...DEFAULT_CHOICES, a: false, b: false, c: false }), []);
  assertEquals(todayQuery({ variant: 'c', growth: 25, regime: true, rs: false }), 'variant=c&growth=25&regime=true');
});

Deno.test('fields and figures', () => {
  assertEquals(numIn(' 1,00,000 ', 1, 1e12), 100000);
  assertEquals(numIn('', 0, 10), null);
  assertEquals(numIn('abc', 0, 10), null);
  assertEquals(numIn('11', 0, 10), null);
  assertEquals(rTxt(0.314), '+0.31R');
  assertEquals(rTxt(-1.06), '−1.06R');
  assertEquals(rTxt(null), '–');
  assertEquals(rsTxt(4_28_186.8), '+₹4.28L');
  assertEquals(rsTxt(-1_23_45_678), '−₹1.23Cr');
  assertEquals(rsTxt(860, false), '₹860');
  // Rounded into the next unit, said in it: not ₹100.0K, ₹1000 or ₹100.0L.
  assertEquals([rsTxt(99_990), rsTxt(999.6), rsTxt(99_99_990), rsTxt(9_99_999)], ['+₹1.00L', '+₹1.0K', '+₹1.00Cr', '+₹10.0L']);
  assertEquals(pctTxt(12.345, 1, true), '+12.3%');
  assertEquals(pctTxt(-0.2, 0, true), '0%', 'no minus on a figure that rounds to zero');
  assertEquals(holdTxt(45), '45m');
  assertEquals(holdTxt(185), '3h 05m');
  assertEquals(holdTxt(2 * 24 * 60), '2.0d');
  assertEquals(exitTxt({ exitReason: 'squareOff', carried: false }), 'Square-off 15:15');
  assertEquals(exitTxt({ exitReason: 'mtfTrail', carried: true }), 'Carried → MTF trail');
  assertEquals(rowKey('exit', 'carried, then gapOpen'), 'Carried → Opened below stop');
  assertEquals(rowKey('stopBasis', 'atr'), '0.5× ATR');
  assertEquals(rowKey('year', '2025'), '2025');
  assertEquals(nextSession('2025-08-08'), '2025-08-11', 'a Friday close is for Monday');
  assertEquals(nextSession('2025-08-11'), '2025-08-12');
  // An NSE holiday is no session: the picks are for the day after it.
  assertEquals(nextSession('2026-12-24'), '2026-12-28', 'Christmas (Fri 25 Dec) skipped, then the weekend');
});

Deno.test('progress reads in words and as a share', () => {
  assertEquals(progressTxt(null), 'Starting…');
  assertEquals(progressTxt({ phase: 'prepare', done: 25, total: 100, day: null, trades: 0 }), 'Reading daily bars: 25 of 100 stocks');
  assert(progressTxt({ phase: 'simulate', done: 3, total: 10, day: '2025-01-06', trades: 7 }).includes('7 trades'));
  assert(Math.abs(progressFrac({ phase: 'prepare', done: 50, total: 100, day: null, trades: 0 }) - 0.15) < 1e-12);
  assertEquals(progressFrac({ phase: 'simulate', done: 10, total: 10, day: null, trades: 0 }), 1);
});

Deno.test('the equity path and its drawdown', () => {
  const p = curvePaths([{ day: 'a', equity: 100, ddPct: 0 }, { day: 'b', equity: 120, ddPct: 0 }, { day: 'c', equity: 90, ddPct: -25 }], 200, 100, 40);
  assertEquals([p.lo, p.hi, p.ddLo], [90, 120, -25]);
  assertEquals(p.eq, 'M0.0,66.7L100.0,0.0L200.0,100.0');
  assertEquals(p.dd, 'M0,0L0.0,0.0L100.0,0.0L200.0,40.0L200,0Z');
  assertEquals(curvePaths([], 10, 10, 10).eq, '');
});

Deno.test('trades sort by any column and draw on the chart at their day', () => {
  const ts = [trade({ id: '1', r: 1, entryTs: 3 }), trade({ id: '2', r: -1, entryTs: 1, symbol: 'ABB_NS' }), trade({ id: '3', r: 2, entryTs: 2 })];
  assertEquals(sortTrades(ts, 'r', true).map((t) => t.id), ['3', '1', '2']);
  assertEquals(sortTrades(ts, 'day', false).map((t) => t.id), ['2', '3', '1']);
  assertEquals(sortTrades(ts, 'symbol', false)[0]!.id, '2');
  const pic = pictureOfTrade(trade(), Date.UTC(2026, 0, 1))!;
  assertEquals(pic.market, 'index:TITAN_NS');
  assertEquals(pic.title, 'TITAN');
  assertEquals(pic.from, trade().entryTs);
  assertEquals(pic.to, trade().exitTs);
  assert(pic.summary.includes('Edge Lab backtest'));
});

Deno.test('responses are checked before they are drawn', () => {
  assertEquals(parseRun({ id: 'x' }), null);
  assertEquals(parseRun({ id: 'x', status: 'done', config: {}, result: { variants: 'no' } }), null);
  assert(parseRun({ id: 'x', status: 'running', config: {}, result: null }) !== null);
  assertEquals(parseToday({ list: {} }), null);
  assertEquals(parseToday({ list: { picks: [] }, tested: null })?.tested, null);
});

Deno.test('the API names its troubles', async () => {
  const answer = (status: number, body: unknown): typeof fetch => (() => Promise.resolve(new Response(JSON.stringify(body), { status }))) as typeof fetch;
  const a = await edgeApi.runs(answer(401, { error: 'sign in' }));
  assert(!a.ok && a.trouble.text.includes('not signed in'));
  const b = await edgeApi.runs(answer(403, { error: 'no' }));
  assert(!b.ok && b.trouble.text.includes('Only the owner'));
  const c = await edgeApi.start({}, answer(409, { error: 'run x is still running: one at a time' }));
  assert(!c.ok && c.trouble.text === 'run x is still running: one at a time');
  const d = await edgeApi.start({}, answer(202, { id: '20261216-1' }));
  assert(d.ok && d.value === '20261216-1');
  let asked = '';
  const spy = ((url: string, init: RequestInit) => {
    asked = `${init.method} ${url}`;
    return Promise.resolve(new Response(null, { status: 204 }));
  }) as unknown as typeof fetch;
  const e = await edgeApi.remove('a/b', spy);
  assert(e.ok);
  assertEquals(asked, 'DELETE /api/edgelab/runs/a%2Fb');
});

Deno.test('the panel is a workspace panel that survives a reload', () => {
  assert(PANEL_TYPES.includes('edgelab'));
  assertEquals(PANEL_TITLE.edgelab, 'Edge Lab');
  const p = newPanel('edgelab') as EdgeLabPanelState;
  assertEquals(p.tab, 'run');
  const doc = indiaWorkspace();
  addPanel(doc, { ...p, tab: 'today' }, Object.keys(doc.panels)[0]!, 'right');
  const back = validate(JSON.parse(JSON.stringify(doc)))!.panels[p.id] as EdgeLabPanelState;
  assertEquals([back.type, back.tab], ['edgelab', 'today']);
  const bad = validate(JSON.parse(JSON.stringify({ ...doc, panels: { ...doc.panels, [p.id]: { ...p, tab: 'nope' } } })))!.panels[p.id] as EdgeLabPanelState;
  assertEquals(bad.tab, 'run');
});

Deno.test("a today answer for another variant (a slow, stale one) is not drawn", () => {
  const list = (variant: string, filters: string[]): Today => ({ list: { asOf: '2025-01-06', variant, label: '', filters, nearPdhPct: 2, niftyAboveSma: null, breadth: null, picks: [], stocks: 0, liquid: 0, noFundamentals: 0 }, tested: null });
  const c = { variant: 'c' as const, growth: 25, regime: false, rs: false };
  assertEquals(todayVariantId(c), 'c');
  assertEquals(todayVariantId({ ...c, regime: true, rs: true }), 'c-mkt-rs');
  assertEquals(todayVariantId({ ...c, regime: true, rs: true }), variantsOf({ ...DEFAULT_CHOICES, regime: true, rs: true })[2]!.id);
  const cList = list('c', ['Sales YoY > 25%', 'Net profit YoY > 25%']);
  assert(todayFor(c, cList));
  // The S1 list arriving after "+ sales & profit" was chosen: dropped.
  assert(!todayFor(c, list('a', [])));
  // The same variant at another threshold: dropped too.
  assert(!todayFor({ ...c, growth: 30 }, cList));
  assert(todayFor({ ...c, variant: 'a' }, list('a', [])));
});

Deno.test('names added from the A+ list come in asking first, whatever the plan\'s default', () => {
  const item = (market: string, mode: PlanItem['mode']): PlanItem => ({ market, symbol: market, mode, product: 'mis', benched: market === 'index:TITAN_NS', mtf: { eligible: false, leverage: null }, state: {} as PlanItem['state'] });
  const got = planWithPicks([item('index:TITAN_NS', 'auto')], ['index:TITAN_NS', 'index:INFY_NS']);
  assertEquals(got, [
    { market: 'index:TITAN_NS', mode: 'auto', product: 'mis', benched: true },
    { market: 'index:INFY_NS', mode: 'confirm', product: 'auto', benched: false },
  ]);
});


Deno.test('the matrix\'s columns, pairs and luck, as the server names them', () => {
  const models: ModelSpec[] = [
    { id: 'pdh', label: 'S1', model: { kind: 'pdh' }, exits: [{ kind: 'rulebook' }, { kind: 'holdClose' }, { kind: 'trailOnly' }, { kind: 'wideTrail', atrMult: 2 }] },
    { id: 'orb5', label: 'ORB', model: { kind: 'orb', minutes: 5, topK: 20, requireUp: true, stop: { kind: 'atrFrac', frac: 0.1 } }, exits: [] },
    { id: 'dip', label: 'Dip', model: { kind: 'dip', trigger: { kind: 'rsi2', below: 10 }, entry: { kind: 'open' }, stop: { kind: 'atr', mult: 2 }, exitMa: 5, maxDays: 10, mtf: false }, exits: [{ kind: 'holdClose' }] },
  ];
  assertEquals(columnsOf(models).map((c) => c.id), ['pdh.rb', 'pdh.close', 'pdh.trail', 'pdh.wide20', 'orb5.rb', 'dip']);
  assertEquals(exitId({ kind: 'wideTrail', atrMult: 1.5 }), 'wide15');
  assertEquals(pairCount(34, models), 204);
  assertEquals(pairCount(2, models, true), 36, 'the whole list, its strongest and its weakest');
  assertEquals(expectedFalse(200), 10);
});

Deno.test('screens grouped in the panel\'s order; the matrix by row and column', () => {
  const g = groupScreens([
    { id: 'gainers', name: 'Top gainers', group: 'Classic', about: '', default: true },
    { id: 'top-picks', name: 'Top Picks', group: 'Best', about: '', default: true },
    { id: 'vcp', name: 'VCP', group: 'Minervini', about: '', default: true },
    { id: 'x', name: 'X', group: 'Other', about: '', default: false },
  ]);
  assertEquals(g.map((x) => x.group), ['Best', 'Minervini', 'Classic', 'Other']);
  const v = (kind: string) => ({ kind, text: '' });
  const cell = (row: number, col: number, e: number, kind: string, trades = 100) => ({ pair: `${row}~${col}`, row, col, trades, winRate: 40, expectancyR: e, net: 0, ci90: null, ciAdj: null, pValue: null, holm: false, inExpectancyR: e, oosTrades: 30, oosExpectancyR: e, verdict: v(kind) });
  const m: Matrix = {
    rows: [{ id: 'a', name: 'A', group: 'Classic', daysWithNames: 9, avgNames: 3 }, { id: 'b', name: 'B', group: 'Best', daysWithNames: 9, avgNames: 3 }],
    cols: [{ id: 'pdh.rb', model: 'S1', exit: 'rulebook exits', label: 'S1 · rulebook exits' }, { id: 'dip', model: 'Dip', exit: null, label: 'Dip' }],
    cells: [cell(0, 0, -0.2, 'noEdge'), cell(1, 1, 0.5, 'edge'), cell(1, 0, 0.1, 'inconclusive'), cell(0, 1, 0.3, 'insufficient', 5)],
    pairs: 4, judged: 3, minTrades: 50, familyAlpha: 0.05, expectedFalse: 0.15, naiveEdges: 2, edges: 1, method: '',
  };
  const grid = cellGrid(m);
  assertEquals(grid[1]![1]!.verdict.kind, 'edge');
  assertEquals(grid[0]![0]!.expectancyR, -0.2);
  assertEquals(matrixGroups(m), [{ group: 'Best', rows: [1] }, { group: 'Classic', rows: [0] }]);
  assertEquals(cellShade(grid[1]![1]!), { tone: 'pos', alpha: 1 });
  assertEquals(cellShade(grid[1]![0]!).tone, 'warn', 'positive but not proven');
  assertEquals(cellShade(grid[0]![0]!).tone, 'neg');
  assertEquals(cellShade(grid[0]![1]!), { tone: 'flat', alpha: 0 });
});

Deno.test('equity lines share one log scale', () => {
  const { paths, lo, hi } = linePaths([[100, 200, 400], [100, 100, 100]], 100, 100);
  assertEquals([lo, hi], [100, 400]);
  assertEquals(paths[0], 'M0.0,100.0L50.0,50.0L100.0,0.0', 'doubling is the same height each time');
  assertEquals(paths[1], 'M0.0,100.0L50.0,100.0L100.0,100.0');
});

Deno.test('a pair and today\'s pairs read back', () => {
  assertEquals(parseVariant({ id: 'x' }), null);
  assert(parseVariant({ id: 'x', summary: {}, trades: [], curve: [] }) !== null);
  assertEquals(parseTodayPairs({ run: null, pairs: [] })?.pairs.length, 0);
  assertEquals(parseTodayPairs({ run: null }), null);
  assertEquals(progressTxt({ phase: 'lists', done: 3, total: 9, day: null, trades: 0 }), "Building the screens' lists: 3 of 9 days");
  assert(progressFrac({ phase: 'lists', done: 9, total: 9, day: null, trades: 0 }) <= progressFrac({ phase: 'simulate', done: 0, total: 9, day: null, trades: 0 }));
});

Deno.test('a momentum run shows its other warnings beside the survivorship banner', () => {
  const w = ['Survivorship: the universe is the stocks the store has bars for today.', 'NIFTY 200 is kept only from 2024-01-01: it does not cover the period\'s start, so it is left out rather than shown flat before its data.'];
  assertEquals(momentumWarnings(w), [w[1]]);
  assertEquals(momentumWarnings(undefined), []);
});

Deno.test('stress tests in words, and a cell\'s rupees and costs in its tooltip', () => {
  assertEquals(stressLabel({ fill: 'stopFirst', slippageMult: 2 }), 'stop first · 2× slippage');
  assertEquals(stressLabel({ fill: 'default', slippageMult: 3 }), '3× slippage');
  assertEquals(stressLabel({ fill: 'default', slippageMult: 1 }), null);
  assertEquals(stressLabel(undefined), null);
  const cell = { pair: 'top-picks~orb5sf.close', row: 0, col: 0, trades: 200, winRate: 30, expectancyR: 0.2, net: 50_000, costR: 0.31, ci90: null, ciAdj: null, pValue: null, holm: false, inExpectancyR: 0.2, oosTrades: 60, oosExpectancyR: 0.1, verdict: { kind: 'inconclusive', text: 'Could be luck.' } };
  assertEquals(perTradeRs(cell), 250);
  const tip = cellTip(cell, { id: 'top-picks', name: 'Top Picks', group: 'Best', daysWithNames: 1, avgNames: 1 }, { id: 'orb5sf.close', model: 'ORB', exit: 'hold to close', label: 'ORB · hold to close', stress: 'stop first' });
  assert(tip.includes('(stop first)') && tip.includes('+0.20R/trade (+₹250)') && tip.includes('+₹50.0K net in all') && tip.includes('costs +0.31R a trade'), tip);
  // An old run's cell: no costs in R, the rupees still from its net.
  const old = cellTip({ ...cell, costR: undefined }, { id: 'a', name: 'A', group: 'Best', daysWithNames: 1, avgNames: 1 }, { id: 'x', model: 'X', exit: null, label: 'X' });
  assert(!old.includes('costs') && old.includes('(+₹250)'), old);
  const s = { charges: 100, interest: 10, slippage: 40 } as Summary;
  assertEquals(allCosts(s), 150);
  assertEquals(allCosts({ ...s, slippage: undefined }), 110, 'old runs did not count slippage');
});
