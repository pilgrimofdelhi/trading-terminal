/// <reference lib="deno.ns" />
/// <reference lib="dom" />
import { assert, assertAlmostEquals, assertEquals } from 'jsr:@std/assert@1';
import {
  addTag,
  barOf,
  calendarOf,
  compactRs,
  frameFor,
  monthRange,
  monthWeeks,
  pictureOf,
  stepId,
  streakOf,
  streakText,
  type Bar,
  chartScale,
  DEFAULT_FILTERS,
  emptyText,
  exitText,
  holdText,
  journalApi,
  marksOf,
  money,
  parseDetail,
  parsePage,
  parseStats,
  parseTrade,
  pctFmt,
  queryOf,
  rangeOf,
  ratio,
  rFmt,
  stopSteps,
  suggestTags,
  tone,
  whenText,
} from './trade-journal.ts';
import { newPanel, PANEL_TITLE, PANEL_TYPES } from '../workspace/model.ts';

/** 2026-12-16 (a Wednesday) 11:00 IST. */
const WED = Date.UTC(2026, 11, 16, 5, 30);

const TRADE = {
  id: 'paper-20261214-AAA-1',
  source: 'paper',
  market: 'index:AAA_NS',
  symbol: 'AAA',
  template: 'PDH breakout',
  origin: 'ticket',
  side: 'long',
  product: 'mis',
  productPath: 'MIS',
  status: 'closed',
  entryTime: Date.UTC(2026, 11, 14, 4, 36),
  entryDay: '2026-12-14',
  entryPrice: 101.6,
  plannedEntry: 101.75,
  slippageRs: -272.7,
  slippageBps: -14.7,
  initialStop: 99,
  stopBasis: 'dayLow',
  qty: 1818,
  riskRs: 4726.8,
  riskPct: 0.47,
  partials: [{ ts: Date.UTC(2026, 11, 14, 4, 51), qty: 909, price: 105.7, expected: 105.6, reason: '+4%', gap: false }],
  exits: [{ ts: Date.UTC(2026, 11, 14, 6, 40), qty: 909, price: 105.95, expected: 106, reason: 'trail', gap: false }],
  exitTime: Date.UTC(2026, 11, 14, 6, 40),
  exitDay: '2026-12-14',
  exitPrice: 105.825,
  exitReason: 'trail',
  holdingMs: 124 * 60_000,
  pnlGross: 7681.05,
  charges: { brokerage: 60, stt: 48.1, exchange: 11.2, sebi: 0.38, gst: 12.87, stamp: 5.54, dp: 0, total: 138.09 },
  interest: 0,
  pnlNet: 7542.96,
  rMultiple: 1.63,
  maeR: 0.2,
  mfeR: 2.1,
  maeRs: 945.36,
  mfeRs: 9926.28,
  rvol: 2.5,
  pdh: 100,
  abovePdhPct: 1.6,
  entryNo: 1,
  review: null,
  carried: false,
  autoTags: ['partial'],
  tags: ['A+'],
  notes: '',
  rating: 4,
  linked: null,
};

const GROUP = { key: '2026-12-14', trades: 2, wins: 1, losses: 1, winRate: 50, grossPnl: 200, netPnl: 150, totalR: 0.5, avgR: 0.25, profitFactor: 2.5 };

Deno.test('a trade parses, odd fields falling back to nothing', () => {
  const t = parseTrade(TRADE)!;
  assertEquals([t.symbol, t.template, t.productPath, t.rMultiple, t.partials.length, t.charges.total, t.tags], ['AAA', 'PDH breakout', 'MIS', 1.63, 1, 138.09, ['A+']]);
  const odd = parseTrade({ id: 'x', symbol: 'B', rMultiple: 'big', side: 'sideways', partials: [1, { qty: 2 }], charges: null })!;
  assertEquals([odd.rMultiple, odd.side, odd.partials.length, odd.charges.total, odd.template, odd.status], [null, 'long', 1, 0, 'Manual', 'closed']);
  assertEquals(parseTrade({ symbol: 'B' }), null);
  assertEquals(parseTrade(null), null);
});

Deno.test("a carry's sale and buy back come through the parser (the replay's bug: they were dropped, so the switch's cost never showed)", () => {
  const c = parseTrade({ ...TRADE, carried: true, carry: { ts: 5, qty: 138, stop: 1949, trimQty: 0, sold: 138, sellPrice: 1979.51, buyPrice: 1981.49, switchCost: 273.24 } })!.carry;
  assertEquals(c, { ts: 5, qty: 138, stop: 1949, trimQty: 0, sold: 138, sellPrice: 1979.51, buyPrice: 1981.49, switchCost: 273.24 });
  // An older carry (a conversion): no legs.
  assertEquals(parseTrade({ ...TRADE, carry: { ts: 5, qty: 10, stop: 9, trimQty: 0 } })!.carry?.switchCost, null);
  assertEquals(parseTrade(TRADE)!.carry, null);
});

Deno.test('a detail keeps well-formed bars only', () => {
  const d = parseDetail({ ...TRADE, bars: [[1, 2, 3, 1, 2, 9], [1, 2, 'x', 1, 2], [5, 1, 2, 0.5, 1.5]], stopMoves: [{ ts: 1, why: 'initial', from: null, to: 99 }], timeline: [{ ts: 1, kind: 'fill', text: 'Bought' }] })!;
  assertEquals(d.bars, [[1, 2, 3, 1, 2, 9], [5, 1, 2, 0.5, 1.5, 0]]);
  assertEquals(d.stopMoves[0], { ts: 1, why: 'initial', from: null, to: 99 });
  assertEquals(d.timeline.length, 1);
});

Deno.test('a page and the stats parse', () => {
  const p = parsePage({ total: 3, page: 2, limit: 1, trades: [TRADE, { bad: 1 }], options: { tags: [{ tag: 'A+', count: 2 }, { count: 1 }], templates: ['Manual'], products: [{ key: 'mis', label: 'MIS' }], symbols: ['AAA'] } })!;
  assertEquals([p.total, p.page, p.trades.length, p.options.tags.length, p.options.products[0]!.label], [3, 2, 1, 1, 'MIS']);
  assertEquals(parsePage({}), null);
  const s = parseStats({
    summary: { trades: 2, wins: 1, losses: 1, winRate: 50, expectancyR: 0.25, profitFactor: 2.5, netPnl: 150, maxDrawdownRs: 100, best: { id: 'a', symbol: 'AAA', day: '2026-12-14', pnlNet: 300, rMultiple: 2 }, worst: null, carried: GROUP },
    equity: [{ ts: 1, id: 'a', symbol: 'AAA', r: 2, net: 300, cumR: 2, cumNet: 300 }],
    daily: [GROUP],
    byTag: [GROUP, { ...GROUP, key: 'A+' }],
    adherence: { blocked: 3, blockedBy: [{ key: 'openRisk', label: 'Open risk limit', count: 2 }], killDays: 1 },
  })!;
  assertEquals([s.summary.trades, s.summary.best?.id, s.summary.worst, s.summary.carried.profitFactor, s.equity[0]!.cumNet], [2, 'a', null, 2.5, 300]);
  assertEquals([s.tables.daily.length, s.tables.byTag.length, s.tables.weekly.length], [1, 2, 0]);
  assertEquals([s.adherence.blocked, s.adherence.blockedBy[0]!.label, s.adherence.killDays, s.adherence.ticketsExpired], [3, 'Open risk limit', 1, 0]);
  assertEquals(parseStats({ equity: [] }), null);
});

Deno.test('date presets in IST', () => {
  assertEquals(rangeOf({ preset: 'today', from: '', to: '' }, WED), { from: '2026-12-16', to: '2026-12-16' });
  assertEquals(rangeOf({ preset: 'week', from: '', to: '' }, WED), { from: '2026-12-14', to: '2026-12-16' });
  assertEquals(rangeOf({ preset: 'month', from: '', to: '' }, WED), { from: '2026-12-01', to: '2026-12-16' });
  assertEquals(rangeOf({ preset: 'all', from: '', to: '' }, WED), {});
  // 23:30 IST on a Sunday is still that Sunday: the week from the Monday before.
  const sunLate = Date.UTC(2026, 11, 20, 18, 0);
  assertEquals(rangeOf({ preset: 'week', from: '', to: '' }, sunLate), { from: '2026-12-14', to: '2026-12-20' });
  // Custom: swapped ends put right, a half-typed date ignored.
  assertEquals(rangeOf({ preset: 'custom', from: '2026-12-10', to: '2026-12-01' }, WED), { from: '2026-12-01', to: '2026-12-10' });
  assertEquals(rangeOf({ preset: 'custom', from: '2026-12', to: '2026-12-05' }, WED), { to: '2026-12-05' });
});

Deno.test('filters make the query', () => {
  assertEquals(queryOf(DEFAULT_FILTERS, WED), 'from=2026-12-01&to=2026-12-16');
  assertEquals(queryOf({ ...DEFAULT_FILTERS, preset: 'all', source: 'dhan', tag: 'A+ setup', product: 'mis-mtf' }, WED, { page: 2, limit: 50 }), 'source=dhan&tag=A%2B+setup&product=mis-mtf&page=2&limit=50');
  assertEquals(queryOf({ ...DEFAULT_FILTERS, preset: 'today', template: 'PDH breakout', symbol: 'AAA' }, WED), 'from=2026-12-16&to=2026-12-16&template=PDH+breakout&symbol=AAA');
});

Deno.test('plain-language empty states', () => {
  assertEquals(emptyText({ ...DEFAULT_FILTERS, preset: 'today' }), 'No closed trades today.');
  assertEquals(emptyText({ ...DEFAULT_FILTERS, preset: 'custom' }), 'No closed trades in this range.');
  assertEquals(emptyText({ ...DEFAULT_FILTERS, preset: 'week', tag: 'x' }), 'No closed trades this week that match these filters.');
  assert(emptyText({ ...DEFAULT_FILTERS, preset: 'all' }).startsWith('No closed trades yet.'));
});

Deno.test('formatting', () => {
  assertEquals([money(7542.96), money(-560.4), money(0), money(null), money(1234.5, 2), money(0.001, 2)], ['+₹7,543', '−₹560', '₹0', '–', '+₹1,234.50', '₹0.00']);
  assertEquals(money(1234567), '+₹12,34,567');
  assertEquals([rFmt(1.625), rFmt(-1.05), rFmt(0), rFmt(-0.001), rFmt(undefined), rFmt(2.04, 1)], ['+1.63R', '−1.05R', '0.00R', '0.00R', '–', '+2.0R']);
  assertEquals([tone(1), tone(-0.5), tone(0), tone(null)], ['pos', 'neg', 'flat', 'flat']);
  assertEquals([pctFmt(40), pctFmt(33.333, 1), pctFmt(null)], ['40%', '33.3%', '–']);
  assertEquals([ratio(1.5), ratio(null)], ['1.50', '–']);
  assertEquals([holdText(45 * 60_000), holdText(124 * 60_000), holdText(51 * 3_600_000), holdText(null), holdText(-1)], ['45m', '2h 04m', '2d 3h', '–', '–']);
  assertEquals([whenText(TRADE.entryTime), whenText(TRADE.entryTime, false), whenText(null)], ['14 Dec 10:06', '10:06', '–']);
  const t = parseTrade(TRADE)!;
  assertEquals([exitText(t), exitText({ ...t, status: 'open' }), exitText({ ...t, exitReason: 'stopGap' }), exitText({ ...t, exitReason: 'novel' })], ['Trail', 'Open', 'Gap through stop', 'novel']);
});

Deno.test('tags: suggestions and adding', () => {
  const known = [
    { tag: 'A+', count: 2 },
    { tag: 'fomo', count: 5 },
    { tag: 'gap', count: 1 },
    { tag: 'breakout', count: 5 },
  ];
  assertEquals(suggestTags('', known, ['A+']), ['breakout', 'fomo', 'gap']);
  assertEquals(suggestTags('O', known, []), ['breakout', 'fomo']);
  assertEquals(suggestTags('', known, ['FOMO', 'gap'], 1), ['breakout']);
  assertEquals(addTag(['A+'], '  late entry '), ['A+', 'late entry']);
  assertEquals(addTag(['A+'], 'a+'), ['A+']);
  assertEquals(addTag(['A+'], '   '), ['A+']);
  assertEquals(addTag([], 'x'.repeat(40))[0]!.length, 32);
  assertEquals(addTag(Array.from({ length: 20 }, (_, i) => `t${i}`), 'more').length, 20);
});

Deno.test('mini-chart: marks, stop steps and scaling', () => {
  const t = parseTrade(TRADE)!;
  assertEquals(marksOf(t).map((m) => [m.kind, m.price]), [['entry', 101.6], ['partial', 105.7], ['exit', 105.95]]);
  assertEquals(marksOf({ ...t, entryPrice: null, partials: [], exits: [] }), []);
  const steps = stopSteps([{ ts: 30, why: 'breakeven', from: 99, to: 101.6 }, { ts: 10, why: 'initial', from: null, to: 99 }, { ts: 50, why: 'trail', from: 101.6, to: 104 }], 80);
  assertEquals(steps, [{ from: 10, to: 30, price: 99 }, { from: 30, to: 50, price: 101.6 }, { from: 50, to: 80, price: 104 }]);
  // Four 5-min bars, 400 × 100 px: 100 px a bar.
  const t0 = Date.UTC(2026, 11, 14, 3, 45);
  const bars: Bar[] = [0, 1, 2, 3].map((i) => [t0 + i * 300_000, 100, 102, 98 + i, 101, 10]);
  const sc = chartScale(bars, [97], 400, 100, 0);
  assertEquals([sc.lo, sc.hi, sc.barW], [97, 102, 100]);
  // Prices: the high at the top, the low at the bottom.
  assertEquals([sc.y(102), sc.y(97), sc.y(99.5)], [0, 100, 50]);
  // Times: by bar, halfway into the second bar is 1.5; before the first 0; after the last its end.
  assertEquals([sc.x(t0 - 1), sc.x(t0 + 450_000), sc.x(t0 + 3 * 300_000 + 150_000), sc.x(t0 + 99 * 300_000)], [0, 1.5, 3.5, 4]);
  assertEquals(sc.px(2), 200);
  // With padding the range sits inside.
  const padded = chartScale(bars, [], 400, 100, 10);
  assertAlmostEquals(padded.y(102), 10);
  assertAlmostEquals(padded.y(98), 90);
  // Nothing to scale: still a range.
  const none = chartScale([], [], 100, 50);
  assert(none.hi > none.lo);
  assertEquals(none.x(123), 0);
});

Deno.test('requests go to /api/journal with the owner headers and read troubles', async () => {
  const seen: { url: string; method: string; body: string | null }[] = [];
  const fake = (status: number, body: unknown) =>
    ((url: string, init?: RequestInit) => {
      seen.push({ url, method: init?.method ?? 'GET', body: (init?.body as string) ?? null });
      return Promise.resolve(new Response(typeof body === 'string' ? body : JSON.stringify(body), { status }));
    }) as typeof fetch;
  const ok = await journalApi.stats('from=2026-12-01', fake(200, { summary: { trades: 0 } }));
  assert(ok.ok && ok.value.summary.trades === 0);
  assertEquals(seen.at(-1)!.url, '/api/journal/stats?from=2026-12-01');
  const ed = await journalApi.edit('dhan-20261214-M&M-1', { rating: null }, fake(200, TRADE));
  assert(ed.ok);
  assertEquals([seen.at(-1)!.url, seen.at(-1)!.method, seen.at(-1)!.body], ['/api/journal/trades/dhan-20261214-M%26M-1', 'PATCH', '{"rating":null}']);
  const no = await journalApi.trades('', fake(403, { error: 'only the owner' }));
  assert(!no.ok && no.trouble.kind === 'not-owner' && no.trouble.text.includes('trade journal'));
  const old = await journalApi.trade('x', fake(404, ''));
  assert(!old.ok && old.trouble.text.includes('no trade journal yet'));
  const bad = await journalApi.trades('', fake(200, '<html>'));
  assert(!bad.ok && bad.trouble.kind === 'server');
});

Deno.test('the panel is offered as Trade Journal', () => {
  assert(PANEL_TYPES.includes('journal'));
  assertEquals(PANEL_TITLE.journal, 'Trade Journal');
  assertEquals(newPanel('journal').type, 'journal');
});

// ---------------------------------------------------------------- from the chart-drawn journal

Deno.test('the streak is the latest closed trades in a row that won, or lost; a scratch or an orphan ends it', () => {
  const p = (...nets: (number | null)[]) => nets.map((net) => ({ net }));
  assertEquals(streakOf(p(-5, 10, 20, 30)), { n: 3, kind: 'win' });
  assertEquals(streakOf(p(10, -1, -2)), { n: 2, kind: 'loss' });
  assertEquals(streakOf(p(10, 0)), { n: 0, kind: null });
  assertEquals(streakOf(p(10, null, -3)), { n: 1, kind: 'loss' });
  assertEquals(streakOf([]), { n: 0, kind: null });
  assertEquals([streakText({ n: 1, kind: 'win' }), streakText({ n: 3, kind: 'loss' }), streakText({ n: 0, kind: null })], ['1 win', '3 losses', '–']);
});

Deno.test('a calendar day reads short, in thousands and lakhs', () => {
  assertEquals([compactRs(850), compactRs(-1234), compactRs(12_345), compactRs(150_000), compactRs(-2_500_000), compactRs(0)], ['+₹850', '−₹1.2K', '+₹12K', '+₹1.5L', '−₹25L', '₹0']);
  assertEquals([compactRs(99_990), compactRs(999.6), compactRs(9_960)], ['+₹1.0L', '+₹1.0K', '+₹10K']);
});

Deno.test('a month is weeks from Monday, its days by IST date, and its range its first and last day', () => {
  assertEquals(monthRange(2026, 11), { from: '2026-12-01', to: '2026-12-31' });
  assertEquals(monthRange(2028, 1), { from: '2028-02-01', to: '2028-02-29' });
  const w = monthWeeks(2026, 11);
  assertEquals(w.length, 5);
  assertEquals(w[0], [null, '2026-12-01', '2026-12-02', '2026-12-03', '2026-12-04', '2026-12-05', '2026-12-06'], '1 December 2026 is a Tuesday');
  assertEquals(w[4], ['2026-12-28', '2026-12-29', '2026-12-30', '2026-12-31', null, null, null]);
  assert(w.every((row) => row.length === 7));
});

Deno.test('the calendar puts each day\'s net and R on its date, and adds up the weeks and the month', () => {
  const weeks = monthWeeks(2026, 11);
  const cal = calendarOf(weeks, [GROUP, { ...GROUP, key: '2026-12-15', netPnl: -50, totalR: -1, trades: 1 }, { ...GROUP, key: '2026-11-30', netPnl: 999 }]);
  assertEquals(cal.days[2]![0], { net: 150, r: 0.5, trades: 2 }, 'Monday 14th');
  assertEquals(cal.days[2]![1], { net: -50, r: -1, trades: 1 });
  assertEquals(cal.days[2]![2], null);
  assertEquals(cal.weeks[2], { net: 100, r: -0.5, trades: 3 });
  assertEquals(cal.weeks[0], { net: 0, r: 0, trades: 0 });
  assertEquals(cal.month, { net: 100, r: -0.5, trades: 3 }, 'November is not in December');
});

Deno.test('a breakdown row is a bar from zero, as wide as its share of the widest span', () => {
  const rows = [{ netPnl: 300 }, { netPnl: -100 }];
  assertEquals(barOf(300, rows), { left: 25, width: 75 });
  assertEquals(barOf(-100, rows), { left: 0, width: 25 });
  assertEquals(barOf(0, [{ netPnl: 0 }]), { left: 0, width: 0 });
});

Deno.test('a trade on the chart: a position from its fill to its exit, its partial and exit as legs, framed at the shortest bar that fits', () => {
  const t = parseTrade(TRADE)!;
  const pic = pictureOf(t, WED)!;
  assertEquals([pic.market, pic.title, pic.from, pic.to, pic.tone], ['index:AAA_NS', 'AAA', t.entryTime, t.exitTime!, t.pnlNet! > 0 ? 'bull' : 'bear']);
  assertEquals(pic.timeframe, '5m', 'two days back: 5-minute bars still reach it');
  assertEquals(pictureOf(t, WED + 8 * 86_400_000)!.timeframe, '15m', 'ten days back: they would not');
  const part = pic.parts[0]!;
  assertEquals(part.kind, 'long');
  assertEquals(part.points.map((p) => p.price), [101.6, 99, 105.95], 'entry, the initial stop, the best price taken');
  assertEquals(part.style.legs, 't,105.7,50', 'the partial a leg; the last exit is the box\'s target');
  assertEquals(part.style.margin, 1818 * 101.6);
  assert(part.label!.startsWith('Long · +'), part.label!);
  assertEquals(pictureOf({ ...t, entryPrice: null }, WED), null);
  const blind = pictureOf({ ...t, initialStop: null, partials: [], exits: [] }, WED)!;
  assertEquals(blind.parts[0]!.points.map((p) => p.price), [101.6, 100.58, 102.62], 'stop unknown: 1% under, target 1R');
  assert(blind.parts[0]!.label!.endsWith('stop unknown'));
  const open = pictureOf({ ...t, status: 'open', exitTime: null }, t.entryTime + 30 * 60_000)!;
  assertEquals([open.to, open.timeframe], [t.entryTime + 30 * 60_000, '5m']);
  assertEquals(frameFor(0, 86_400_000 * 30, 86_400_000 * 31), '1d');
});

Deno.test('↑ and ↓ walk the listed trades and stop at either end', () => {
  const ids = ['a', 'b', 'c'];
  assertEquals([stepId(ids, 'b', 1), stepId(ids, 'b', -1), stepId(ids, 'c', 1), stepId(ids, 'a', -1), stepId(ids, 'x', 1)], ['c', 'a', null, null, null]);
});
