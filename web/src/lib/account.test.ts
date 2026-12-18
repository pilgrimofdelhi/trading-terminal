/// <reference lib="deno.ns" />
/// <reference lib="dom" />
import { assert, assertAlmostEquals, assertEquals } from 'jsr:@std/assert@1';
import {
  type Account,
  accountState,
  ago,
  clockOf,
  fetchAccount,
  holdingsOfAccount,
  holdingsSource,
  liveHolding,
  livePosition,
  liveTotals,
  loadAccount,
  newestFirst,
  noticeOf,
  orderState,
  parseAccount,
  percent,
  pollEvery,
  productBadge,
  refreshAccount,
  rupees,
  sortPositions,
  troubleOf,
} from './account.ts';
import { positions as holdingPositions, type Health } from './holdings.ts';
import { addPanel, indiaWorkspace, newPanel, PANEL_TITLE, PANEL_TYPES, validate, type AccountPanelState, type HoldingsPanelState } from '../workspace/model.ts';

const AS_OF = Date.UTC(2026, 11, 14, 5, 30); // Monday 11:00 IST

/** The server's answer, as the contract has it. */
const ANSWER = {
  broker: 'dhan',
  asOf: AS_OF,
  stale: false,
  error: null,
  funds: { available: 125000.5, used: 40000, collateral: 20000, withdrawable: 100000, sodLimit: 165000.5, receivable: 0, blockedPayout: 0 },
  positions: [
    { market: 'index:RELIANCE_NS', symbol: 'RELIANCE', exchange: 'NSE', product: 'intraday', side: 'long', netQty: 10, buyQty: 10, sellQty: 0, buyAvg: 1200, sellAvg: 0, avgPrice: 1200, ltp: 1210, realised: 0, unrealised: 100, dayPnl: 100, carryForward: false },
    { market: 'index:TCS_NS', symbol: 'TCS', exchange: 'NSE', product: 'margin', side: 'short', netQty: -5, buyQty: 0, sellQty: 5, buyAvg: 0, sellAvg: 3000, avgPrice: 3000, ltp: 2990, realised: 0, unrealised: 50, dayPnl: 50, carryForward: true },
    { market: 'index:INFY_NS', symbol: 'INFY', exchange: 'NSE', product: 'cnc', side: 'closed', netQty: 0, buyQty: 20, sellQty: 20, buyAvg: 1500, sellAvg: 1510, avgPrice: 0, ltp: 1512, realised: 200, unrealised: 0, dayPnl: 200, carryForward: false },
  ],
  holdings: [
    { market: 'index:M_M_NS', symbol: 'M&M', isin: 'INE101A01026', qty: 10, t1Qty: 2, mtfQty: 0, mtfT1Qty: 0, availableQty: 8, collateralQty: 0, avgCost: 2000, ltp: 2100, value: 21000, invested: 20000, pnl: 1000, pnlPct: 5, dayChange: 150 },
    { market: null, symbol: 'SGBDEC25', isin: 'IN0020200000', qty: 4, t1Qty: 0, mtfQty: 0, mtfT1Qty: 0, availableQty: 4, collateralQty: 0, avgCost: 5000, ltp: null, value: 20000, invested: 20000, pnl: 0, pnlPct: 0, dayChange: null },
  ],
  orders: [
    { id: '1', market: 'index:RELIANCE_NS', symbol: 'RELIANCE', side: 'buy', qty: 10, filledQty: 10, remainingQty: 0, price: 0, triggerPrice: 0, avgPrice: 1200, type: 'market', product: 'intraday', validity: 'DAY', status: 'TRADED', time: '2026-12-14 09:20:05', updated: '2026-12-14 09:20:06', error: null, tag: null },
    { id: '2', market: 'index:TCS_NS', symbol: 'TCS', side: 'sell', qty: 5, filledQty: 0, remainingQty: 5, price: 3100, triggerPrice: 0, avgPrice: 0, type: 'limit', product: 'margin', validity: 'DAY', status: 'REJECTED', time: '2026-12-14 10:01:00', updated: '2026-12-14 10:01:00', error: 'Insufficient margin', tag: null },
  ],
  trades: [{ id: 't1', orderId: '1', market: 'index:RELIANCE_NS', symbol: 'RELIANCE', side: 'buy', qty: 10, price: 1200, product: 'intraday', time: '2026-12-14 09:20:06' }],
  totals: { invested: 40000, current: 41000, holdingsPnl: 1000, dayPnl: 150, positionsRealised: 200, positionsUnrealised: 150 },
};

const account = (): Account => parseAccount(structuredClone(ANSWER))!;

Deno.test('the answer reads whole, and figures missing or nonsense read as numbers, never undefined', () => {
  const a = account();
  assertEquals(a.positions.length, 3);
  assertEquals(a.holdings[1]!.ltp, null);
  assertEquals(a.funds?.available, 125000.5);
  const odd = parseAccount({ asOf: 'x', positions: [{ symbol: 'X', netQty: '-3', avgPrice: null, ltp: 'oops' }], holdings: 'none', funds: null })!;
  assertEquals(odd.asOf, 0);
  assertEquals(odd.positions[0]!.netQty, -3);
  assertEquals(odd.positions[0]!.side, 'short', 'a side worked out from the quantity where none was sent');
  assertEquals(odd.positions[0]!.avgPrice, 0);
  assertEquals(odd.positions[0]!.ltp, null);
  assertEquals(odd.holdings, []);
  assertEquals(odd.funds, null);
  assertEquals(odd.totals.dayPnl, 0);
  assertEquals(parseAccount(null), null);
  assertEquals(parseAccount([1, 2]), null);
});

Deno.test('a live price newer than the sync moves the P&L from the server’s own last price; an older one does not', () => {
  const [long, short, closed] = account().positions;
  const stale = livePosition(long!, { price: 1300, at: AS_OF - 1 }, AS_OF);
  assertEquals([stale.last, stale.live, stale.open, stale.pnl], [1210, false, 100, 100]);
  const live = livePosition(long!, { price: 1220, at: AS_OF + 1000 }, AS_OF);
  assertEquals([live.last, live.live, live.open, live.pnl], [1220, true, 200, 200]);
  assertAlmostEquals(live.pnlPct!, (200 / 12000) * 100);
  // A short gains as the price falls: 5 short, the price 10 under the server's.
  const s = livePosition(short!, { price: 2980, at: AS_OF + 1000 }, AS_OF);
  assertEquals(s.open, 100);
  // Nothing open on a closed one: its realised is its P&L, whatever the price does.
  const c = livePosition(closed!, { price: 1600, at: AS_OF + 1000 }, AS_OF);
  assertEquals([c.live, c.open, c.pnl, c.pnlPct], [false, 0, 200, null]);
  // No server price: against the average.
  const bare = livePosition({ ...long!, ltp: null, unrealised: 0 }, { price: 1250, at: AS_OF + 1 }, AS_OF);
  assertEquals(bare.open, 500);
  // A nonsense price is not taken.
  assertEquals(livePosition(long!, { price: NaN, at: AS_OF + 1 }, AS_OF).live, false);
});

Deno.test('holdings at the live price: value, P&L and the day move with it', () => {
  const h = account().holdings[0]!;
  const live = liveHolding(h, { price: 2200, at: AS_OF + 1 }, AS_OF);
  assertEquals([live.value, live.pnl, live.pnlPct, live.dayChange], [22000, 2000, 10, 1150]);
  assertEquals(liveHolding(h, undefined, AS_OF).value, 21000);
});

Deno.test('totals add the rows as shown, and closed positions sort last', () => {
  const a = account();
  const pos = sortPositions(a.positions.map((p) => livePosition(p, p.symbol === 'RELIANCE' ? { price: 1220, at: AS_OF + 1 } : undefined, AS_OF)));
  assertEquals(pos.map((p) => p.symbol), ['RELIANCE', 'TCS', 'INFY']);
  const hold = a.holdings.map((h) => liveHolding(h, undefined, AS_OF));
  const t = liveTotals(pos, hold, a.totals);
  assertEquals([t.invested, t.current, t.holdingsPnl, t.holdingsDay], [40000, 41000, 1000, 150]);
  assertAlmostEquals(t.holdingsPnlPct!, 2.5);
  assertEquals([t.realised, t.unrealised, t.positionsPnl], [200, 250, 450]);
  // No row knows its day: the server's total.
  assertEquals(liveTotals([], hold.map((h) => ({ ...h, dayChange: null })), { ...a.totals, dayPnl: 77 }).holdingsDay, 77);
});

Deno.test('what went wrong, in plain words', () => {
  assertEquals(troubleOf(401).kind, 'signed-out');
  assertEquals(troubleOf(403).kind, 'not-owner');
  assertEquals(troubleOf(404).kind, 'no-broker');
  assertEquals(troubleOf(501).kind, 'no-broker');
  assertEquals(troubleOf(500).kind, 'server');
  assert(troubleOf(401).text.includes('Settings'));
  const a = account();
  assertEquals(noticeOf(a, AS_OF + 5_000), null);
  assertEquals(noticeOf({ ...a, error: 'DH-901: access token expired' }, AS_OF + 120_000)?.tone, 'bear');
  assert(noticeOf({ ...a, error: 'Invalid token' }, AS_OF + 120_000)!.text.includes('2 min ago'));
  const stale = noticeOf({ ...a, stale: true }, AS_OF + 30_000)!;
  assertEquals(stale.tone, 'warn');
  assert(stale.text.includes('30 s ago'));
  assertEquals([ago(12_000), ago(185_000), ago(3 * 3_600_000)], ['12 s ago', '3 min ago', '3 h ago']);
});

Deno.test('order statuses in four words, newest first, times in Mumbai', () => {
  assertEquals(['TRADED', 'PART_TRADED', 'PENDING', 'TRANSIT', 'CANCELLED', 'EXPIRED', 'REJECTED', 'weird'].map(orderState), ['traded', 'open', 'open', 'open', 'cancelled', 'cancelled', 'rejected', 'other']);
  const a = account();
  assertEquals(newestFirst(a.orders).map((o) => o.id), ['2', '1']);
  assertEquals(clockOf('2026-12-14 09:20:05'), '09:20:05');
  assertEquals(clockOf(AS_OF), '11:00:00');
  assertEquals(clockOf(null), '–');
  assertEquals(['intraday', 'cnc', 'mtf', 'margin', 'bo'].map(productBadge), ['MIS', 'CNC', 'MTF', 'NRML', 'BO']);
});

Deno.test('rupees with Indian grouping, a dash where there is no figure', () => {
  assertEquals(rupees(123456.78), '₹1,23,456.78');
  assertEquals(rupees(-4560, 0), '−₹4,560');
  assertEquals(rupees(25, 2, true), '+₹25.00');
  assertEquals(rupees(undefined), '–');
  assertEquals(rupees(NaN), '–');
  assertEquals(percent(1.256), '+1.26%');
  assertEquals(percent(null), '–');
  // A figure that rounds to nothing has no sign: not −₹0.00 or −0.00%.
  assertEquals(rupees(-0.004), '₹0.00');
  assertEquals(rupees(-0.4, 0), '₹0');
  assertEquals(rupees(0.001, 2, true), '₹0.00');
  assertEquals(percent(-0.001), '0.00%');
});

Deno.test('asks every 10 s while NSE is open, every 5 minutes when closed or when the server will not answer', () => {
  const ok = { kind: 'ok' as const, account: account() };
  assertEquals(pollEvery(AS_OF, ok), 10_000);
  assertEquals(pollEvery(Date.UTC(2026, 11, 13, 5, 30), ok), 300_000, 'a Sunday');
  assertEquals(pollEvery(AS_OF, { kind: 'error', trouble: troubleOf(403) }), 300_000);
  assertEquals(pollEvery(AS_OF, { kind: 'error', trouble: troubleOf(500) }), 10_000);
});

/** A fetch that answers from a table, keeping what it was asked. */
function mockFetch(answers: Record<string, () => Response>, asked: string[] = []): typeof fetch {
  return ((input: RequestInfo | URL, init?: RequestInit) => {
    const url = String(input);
    asked.push(`${init?.method ?? 'GET'} ${url}`);
    const headers = new Headers(init?.headers);
    assert(headers.has('x-tradoor-owner') || headers.has('x-tradoor-session'), 'sent as this browser');
    const answer = answers[url];
    return answer ? Promise.resolve(answer()) : Promise.reject(new TypeError('network'));
  }) as typeof fetch;
}

Deno.test('fetching: the account, or what stopped it', async () => {
  const ok = await fetchAccount(mockFetch({ '/api/broker/account': () => Response.json(ANSWER) }));
  assert('account' in ok && ok.account.positions.length === 3);
  for (const [status, kind] of [[401, 'signed-out'], [403, 'not-owner'], [404, 'no-broker'], [501, 'no-broker'], [500, 'server']] as const) {
    const got = await fetchAccount(mockFetch({ '/api/broker/account': () => new Response('no', { status }) }));
    assertEquals('trouble' in got && got.trouble.kind, kind);
  }
  const off = await fetchAccount(mockFetch({}));
  assertEquals('trouble' in off && off.trouble.kind, 'offline');
  const junk = await fetchAccount(mockFetch({ '/api/broker/account': () => new Response('<html>', { status: 200 }) }));
  assertEquals('trouble' in junk && junk.trouble.kind, 'server');
});

Deno.test('refresh asks the server to sync, then reads again; a server error keeps the figures, signing out drops them', async () => {
  const asked: string[] = [];
  let status = 200;
  const f = mockFetch({ '/api/broker/account/refresh': () => new Response(null, { status: 204 }), '/api/broker/account': () => (status === 200 ? Response.json(ANSWER) : new Response('', { status })) }, asked);
  await refreshAccount(f);
  assertEquals(asked, ['POST /api/broker/account/refresh', 'GET /api/broker/account']);
  assertEquals(accountState().kind, 'ok');
  status = 500;
  await loadAccount(f);
  const s = accountState();
  assert(s.kind === 'error' && s.account?.positions.length === 3, 'kept through a server error');
  status = 401;
  await loadAccount(f);
  const out = accountState();
  assert(out.kind === 'error' && !out.account, 'not shown once signed out');
});

Deno.test('the Holdings panel reads Dhan holdings as its own, named as the server names each stock', () => {
  const list = holdingsOfAccount(account().holdings);
  assertEquals(list, [
    { instrument: 'M_M', qty: 10, avg: 2000, isin: 'INE101A01026' },
    { instrument: 'SGBDEC25', qty: 4, avg: 5000, isin: 'IN0020200000' },
  ]);
  const health = new Map<string, Health>([['index:M_M_NS', { market: 'index:M_M_NS', close: 2100, change: 1, ret1m: 1, ret3m: 1, ret6m: 1, ret1y: 1, sma50: 1900, sma200: 1800, rising200: true, high52: 2300, low52: 1500, atr: 40, rs: 70, template: false, vol_ratio: 1 }]]);
  const rows = holdingPositions(list, health, 'cost8');
  assertEquals(rows[0]!.market, 'index:M_M_NS', 'the same stock the health is kept under');
  assertEquals([rows[0]!.invested, rows[0]!.value, rows[0]!.pnl], [20000, 21000, 1000]);
  assertEquals(holdingsOfAccount([{ ...account().holdings[0]!, qty: 0 }]), [], 'nothing held, nothing listed');
  // Dhan where the account answers, the CSV where not; a choice made stands.
  assertEquals([holdingsSource(undefined, true), holdingsSource(undefined, false), holdingsSource('csv', true), holdingsSource('dhan', false)], ['dhan', 'csv', 'csv', 'dhan']);
  assertEquals([holdingsSource('both', true), holdingsSource('both', false)], ['both', 'both'], 'Both stands, whatever answers');
});

Deno.test('the Holdings panel keeps Both as its source through a save; anything else read is dropped', () => {
  const doc = indiaWorkspace();
  const hold = Object.values(doc.panels).find((p) => p.type === 'holdings') as HoldingsPanelState;
  assertEquals(hold.source, undefined, 'the default stays: Dhan where it answers, else the CSV');
  hold.source = 'both';
  const again = validate(JSON.parse(JSON.stringify(doc)))!;
  assertEquals((again.panels[hold.id] as HoldingsPanelState).source, 'both');
  const bad = JSON.parse(JSON.stringify(doc));
  bad.panels[hold.id].source = 'all';
  assertEquals((validate(bad)!.panels[hold.id] as HoldingsPanelState).source, undefined);
});

Deno.test('the Account panel is a panel type: in the menu, titled, and kept through a save', () => {
  assert(PANEL_TYPES.includes('account'));
  assertEquals(PANEL_TITLE.account, 'Account (Dhan)');
  const doc = indiaWorkspace();
  const panel = { ...(newPanel('account') as AccountPanelState), tab: 'orders' as const };
  assertEquals((newPanel('account') as AccountPanelState).tab, 'positions');
  addPanel(doc, panel, null, 'right');
  const hold = Object.values(doc.panels).find((p) => p.type === 'holdings') as HoldingsPanelState;
  hold.source = 'csv';
  const again = validate(JSON.parse(JSON.stringify(doc)))!;
  assertEquals((again.panels[panel.id] as AccountPanelState).tab, 'orders');
  assertEquals((again.panels[hold.id] as HoldingsPanelState).source, 'csv');
  const bad = JSON.parse(JSON.stringify(doc));
  bad.panels[panel.id].tab = 'buy-now';
  assertEquals((validate(bad)!.panels[panel.id] as AccountPanelState).tab, 'positions');
});

Deno.test('refresh: a poll on its way when the sync is asked is followed by a fresh read', async () => {
  // The poll's answer is the account before the sync; the one shown at the end is after it.
  let version = 1;
  let release!: () => void;
  const gate = new Promise<void>((r) => (release = r));
  const answerOf = (v: number) => Response.json({ ...ANSWER, positions: ANSWER.positions.slice(0, v) });
  const f = ((input: RequestInfo | URL) => {
    const url = String(input);
    if (url === '/api/broker/account/refresh') {
      version = 2;
      return Promise.resolve(new Response(null, { status: 204 }));
    }
    const v = version;
    return v === 1 ? gate.then(() => answerOf(1)) : Promise.resolve(answerOf(2));
  }) as typeof fetch;
  const poll = loadAccount(f);
  const sync = refreshAccount(f);
  release();
  await Promise.all([poll, sync]);
  const s = accountState();
  assert(s.kind === 'ok' && s.account.positions.length === 2, 'the account after the sync');
});
