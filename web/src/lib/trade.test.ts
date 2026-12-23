/// <reference lib="deno.ns" />
/// <reference lib="dom" />
import { assert, assertEquals, assertStringIncludes } from 'jsr:@std/assert@1';
import {
  api,
  call,
  clampQty,
  countdownText,
  DEFAULT_SETTINGS,
  dailyLoss,
  distanceText,
  epochMs,
  FIELD_GROUPS,
  FIELDS,
  istDate,
  liveTickets,
  mergePlan,
  nextLoad,
  nseFinder,
  loadAll,
  positions as tradePositions,
  manualOrderOf,
  manualTag,
  manualTagNew,
  mayHavePlaced,
  orderProblem,
  ruleStop,
  overrideOpen,
  paperCashText,
  paperResetNotice,
  paperResetOffer,
  parsePlan,
  parsePositions,
  parseReview,
  parseRisk,
  parseSaved,
  parseSettings,
  parseShortlist,
  parseTickets,
  pollEvery,
  reasonOf,
  resetQuestion,
  resetSettings,
  reviewShown,
  riskBar,
  riskView,
  rupees,
  secondsLeft,
  settingsProblem,
  shortlistTokens,
  sizeByRisk,
  statusText,
  stopProblem,
  type Ticket,
  ticketAt,
  ticketPollEvery,
  troubleOf,
} from './trade.ts';
import { PANEL_TITLE, PANEL_TYPES, newPanel, validate, indiaWorkspace, addPanel } from '../workspace/model.ts';

// Wednesday 2026-12-16 in Mumbai (UTC+5:30), at a given IST time.
const IST = (hhmm: string, day = '2026-12-16') => Date.parse(`${day}T${hhmm}:00+05:30`);

const STOCKS = [
  { market: 'index:RELIANCE_NS', ticker: 'RELIANCE' },
  { market: 'index:M_M_NS', ticker: 'M&M' },
  { market: 'index:BAJAJ_AUTO_NS', ticker: 'BAJAJ-AUTO' },
  { market: 'index:TCS_NS', ticker: 'TCS' },
  { market: 'index:INFY_NS', ticker: 'INFY' },
];
const find = nseFinder(STOCKS);

Deno.test('shortlist: commas, spaces, new lines, tabs and semicolons all separate names', () => {
  assertEquals(shortlistTokens('RELIANCE, M&M, BAJAJ-AUTO'), ['RELIANCE', 'M&M', 'BAJAJ-AUTO']);
  assertEquals(shortlistTokens('reliance\ntcs\tinfy ; m&m'), ['RELIANCE', 'TCS', 'INFY', 'M&M']);
  assertEquals(shortlistTokens('  ,, \n  '), []);
  assertEquals(shortlistTokens('TCS tcs TCS'), ['TCS'], 'each once');
});

Deno.test('shortlist: NSE: prefixes, .NS and -EQ suffixes are dropped', () => {
  assertEquals(shortlistTokens('NSE:RELIANCE, nse:M&M, INFY.NS, TCS-EQ'), ['RELIANCE', 'M&M', 'INFY', 'TCS']);
});

Deno.test('shortlist: resolves to NSE markets, M&M and BAJAJ-AUTO included, and lists the unmatched', () => {
  const got = parseShortlist('RELIANCE, M&M, BAJAJ-AUTO\nNSE:TCS, FOOBAR, ZZZ', find);
  assertEquals(got.markets, ['index:RELIANCE_NS', 'index:M_M_NS', 'index:BAJAJ_AUTO_NS', 'index:TCS_NS']);
  assertEquals(got.unmatched, ['FOOBAR', 'ZZZ']);
  // Our own symbol spelling reaches the same market.
  assertEquals(parseShortlist('M_M BAJAJ_AUTO', find).markets, ['index:M_M_NS', 'index:BAJAJ_AUTO_NS']);
  // Rubbish is unmatched, not dropped silently.
  assertEquals(parseShortlist('RELIANCE, ???', find).unmatched, ['???']);
});

Deno.test('shortlist: adding keeps rows, their modes and the bench; replacing keeps those of names still there; a new name is not benched', () => {
  const plan = parsePlan({ date: '2026-12-16', items: [{ market: 'index:TCS_NS', mode: 'auto', product: 'mis', benched: true }, { market: 'index:INFY_NS' }] })!;
  assertEquals(mergePlan(plan.items, ['index:RELIANCE_NS', 'index:TCS_NS'], false), [
    { market: 'index:TCS_NS', mode: 'auto', product: 'mis', benched: true },
    { market: 'index:INFY_NS', mode: 'inherit', product: 'auto', benched: false },
    { market: 'index:RELIANCE_NS', mode: 'inherit', product: 'auto', benched: false },
  ]);
  assertEquals(mergePlan(plan.items, ['index:RELIANCE_NS', 'index:TCS_NS'], true), [
    { market: 'index:RELIANCE_NS', mode: 'inherit', product: 'auto', benched: false },
    { market: 'index:TCS_NS', mode: 'auto', product: 'mis', benched: true },
  ]);
});

Deno.test('status text: plain words with the distance to PDH and RVol', () => {
  assertEquals(statusText({ status: 'waiting', reason: null, distPct: -0.42, rvol: 1.27 }), 'waiting · 0.4% below PDH · RVol 1.3×');
  assertEquals(statusText({ status: 'armed', reason: 'waiting for a 5-min close above PDH', distPct: 0.6, rvol: 2.4 }), 'armed · 0.6% above PDH · RVol 2.4× · waiting for a 5-min close above PDH');
  assertEquals(statusText({ status: 'blocked', reason: 'daily loss limit hit', distPct: 1, rvol: 3 }), 'blocked · daily loss limit hit');
  assertEquals(statusText({ status: 'in-trade', reason: null, distPct: 1, rvol: 3 }), 'in trade');
  assertEquals(statusText({ status: 'waiting', reason: null, distPct: null, rvol: null }), 'waiting');
  assertEquals(distanceText(0.01), 'at PDH');
});

Deno.test('risk bars: fill of the limit, amber from 60%, red from 90%', () => {
  assertEquals(riskBar(0.5, 2), { fill: 25, tone: 'ok' });
  assertEquals(riskBar(1.2, 2), { fill: 60, tone: 'amber' });
  assertEquals(riskBar(1.8, 2), { fill: 90, tone: 'red' });
  assertEquals(riskBar(3, 2), { fill: 100, tone: 'red' }, 'capped at a full bar');
  assertEquals(riskBar(-1, 2), { fill: 0, tone: 'ok' });
  assertEquals(riskBar(0, 0), { fill: 0, tone: 'ok' });
});

Deno.test('risk view: open risk, daily loss, MTF and the gap line', () => {
  const r = parseRisk({ capital: 1_000_000, openRisk: 15000, openRiskPct: 1.5, dailyRealised: -4000, dailyWorst: -9000, dailyLossPct: 0.9, locked: false, mtfValue: 2_000_000, mtfCapitalX: 2, gapLoss: { pct: 5, rs: 100000 } })!;
  const v = riskView(r, DEFAULT_SETTINGS);
  assertEquals([v.open.fill, v.open.tone], [75, 'amber']);
  assertEquals(v.loss.rs, 9000);
  assertEquals(v.loss.pct, 0.9);
  assertEquals(v.loss.tone, 'ok');
  assertEquals(v.mtf.tone, 'amber');
  assertEquals(v.gap, '5% gap down costs ₹1,00,000');
  // A profitable day is no loss.
  assertEquals(dailyLoss({ ...r, dailyWorst: 5000, dailyLossPct: -0.5 }), { rs: 0, pct: 0 });
  assertEquals(rupees(-1234.5, 2), '−₹1,234.50');
});

Deno.test('tickets: countdown, quantity only down, risk at the smaller quantity, expired ones gone', () => {
  const now = Date.parse('2026-12-16T05:00:00Z');
  assertEquals(secondsLeft(now + 105_000, now), 105);
  assertEquals(countdownText(105), '1:45');
  assertEquals(countdownText(9), '0:09');
  assertEquals(secondsLeft(now - 1, now), 0);
  assertEquals(clampQty(50, 40), 40, 'never above what the rules offered');
  assertEquals(clampQty('12.7', 40), 12);
  assertEquals(clampQty(0, 40), 1);
  assertEquals(clampQty(-5, 40), 1);
  assertEquals(clampQty('abc', 40), 40);
  const [t] = parseTickets([{ id: 't1', market: 'index:RELIANCE_NS', side: 'buy', qty: 40, entryLimit: 2500, stop: 2475, slLimit: 2462.6, riskRs: 1000, riskPct: 0.1, notional: 100000, rvol: 2.3, reason: 'PDH break', created: now, expires: now + 120_000 }]) as [Ticket];
  assertEquals(t.symbol, 'RELIANCE');
  assertEquals(ticketAt(t, 20, 1_000_000), { riskRs: 500, riskPct: 0.05, notional: 50000 });
  const old = { ...t, id: 't0', created: now - 200_000, expires: now - 1 };
  const later = { ...t, id: 't2', created: now + 1 };
  assertEquals(liveTickets([later, old, t], new Set(), now).map((x) => x.id), ['t1', 't2']);
  assertEquals(liveTickets([later, t], new Set(['t1']), now).map((x) => x.id), ['t2']);
  // Seconds or ISO from the server read as ms.
  assertEquals(epochMs(1_765_000_000), 1_765_000_000_000);
  assertEquals(epochMs('2026-12-16 10:30:00'), Date.parse('2026-12-16T05:00:00Z'));
});

Deno.test('poll intervals: 2 s with the panel on screen while NSE trades, 30 s otherwise, 5 min when refused', () => {
  const open = IST('10:30');
  const closed = IST('16:00');
  assertEquals(pollEvery(open, true), 2_000);
  assertEquals(pollEvery(open, false), 30_000);
  assertEquals(pollEvery(closed, true), 30_000);
  assertEquals(pollEvery(IST('10:30', '2026-12-19'), true), 30_000, 'a Saturday');
  assertEquals(pollEvery(IST('10:30', '2026-12-25'), true), 30_000, 'a holiday');
  assertEquals(pollEvery(open, true, troubleOf(401)), 300_000);
  assertEquals(pollEvery(open, true, troubleOf(403)), 300_000);
  assertEquals(pollEvery(open, true, troubleOf(500)), 2_000, 'a passing failure keeps the pace');
  assertEquals(ticketPollEvery(open, false), 5_000);
  assertEquals(ticketPollEvery(open, true), 2_000);
  assertEquals(ticketPollEvery(closed, false), 30_000);
  assertEquals(ticketPollEvery(open, false, troubleOf(403)), 300_000);
});

Deno.test('the clock: today in Mumbai, the review from 14:55, overrides until 15:15', () => {
  assertEquals(istDate(Date.parse('2026-12-15T20:00:00Z')), '2026-12-16', 'past midnight in Mumbai');
  assert(!reviewShown(IST('14:54'), 0));
  assert(reviewShown(IST('14:55'), 0));
  assert(reviewShown(IST('11:00'), 2), 'rows from the server show at any time');
  assert(overrideOpen(IST('15:14')));
  assert(!overrideOpen(IST('15:15')));
});

/** A fetch that answers from a table, keeping what it was asked. */
function mockFetch(answers: Record<string, (init?: RequestInit) => Response>, asked: { url: string; init?: RequestInit }[] = []): typeof fetch {
  return ((url: string, init?: RequestInit) => {
    asked.push({ url, init });
    const a = answers[url];
    return a ? Promise.resolve(a(init)) : Promise.reject(new TypeError('offline'));
  }) as typeof fetch;
}

Deno.test('fetch errors in plain words: 401, 403, 404, 409 with its reason, 500, offline, junk', async () => {
  const at = (status: number, body = '') => mockFetch({ '/api/trade/risk': () => new Response(body, { status }) });
  const kinds = async (status: number, body?: string) => {
    const got = await api.risk(at(status, body));
    assert(!got.ok);
    return got.trouble;
  };
  assertEquals((await kinds(401)).kind, 'signed-out');
  assertStringIncludes((await kinds(401)).text, 'not signed in');
  assertEquals((await kinds(403)).kind, 'not-owner');
  assertStringIncludes((await kinds(403)).text, 'Only the owner');
  assertEquals((await kinds(404)).kind, 'not-found');
  assertEquals((await kinds(500)).kind, 'server');
  const off = await api.risk(mockFetch({}));
  assert(!off.ok && off.trouble.kind === 'offline');
  const junk = await api.risk(mockFetch({ '/api/trade/risk': () => new Response('<html>', { status: 200 }) }));
  assert(!junk.ok && junk.trouble.kind === 'server');

  // A blocked order says why.
  const asked: { url: string; init?: RequestInit }[] = [];
  const blocked = await api.order({ market: 'index:TCS_NS', side: 'buy', qty: 10, kind: 'limit', price: 4000, product: 'intraday', stop: 3960 }, mockFetch({ '/api/trade/orders': () => Response.json({ error: 'open risk would be 2.3% (limit 2%)' }, { status: 409 }) }, asked));
  assert(!blocked.ok);
  assertEquals(blocked.trouble.kind, 'blocked');
  assertEquals(blocked.trouble.text, 'Blocked by the rules: open risk would be 2.3% (limit 2%)');
  assertEquals(asked[0]!.init?.method, 'POST');
  assertEquals(JSON.parse(asked[0]!.init!.body as string).product, 'intraday');
  assert('x-tradoor-owner' in (asked[0]!.init!.headers as Record<string, string>) || 'x-tradoor-session' in (asked[0]!.init!.headers as Record<string, string>), 'owner-authenticated');

  // WT-23: a change the server never answers is given up, saying it may have gone through.
  const hung: typeof fetch = (_u, init) =>
    new Promise((_, reject) => init?.signal?.addEventListener('abort', () => reject(init.signal!.reason)));
  const late = await call('/orders', { method: 'POST', body: {}, timeoutMs: 20 }, () => ({}), hung);
  assert(!late.ok && late.trouble.kind === 'offline');
  assertStringIncludes(late.trouble.text, 'may or may not have gone through');
  // No answer, or a server error, may have placed it; a refusal is an answer (nothing placed).
  assert(!late.ok && mayHavePlaced(late.trouble));
  assert(mayHavePlaced(troubleOf(502)) && !mayHavePlaced(troubleOf(409, 'limit')) && !mayHavePlaced(troubleOf(400)));

  // A ticket gone says so, not "update the server".
  const gone = await api.confirm('t9', 10, mockFetch({ '/api/trade/tickets/t9/confirm': () => new Response('', { status: 404 }) }));
  assert(!gone.ok);
  assertStringIncludes(gone.trouble.text, 'ticket is gone');
  assertEquals(reasonOf('{"reasons":["a","b"]}'), 'a; b');
  assertEquals(reasonOf('plain words'), 'plain words');
  assertEquals(reasonOf('<html>x</html>'), null);
});

Deno.test('confirm sends the smaller quantity; reject and kill send nothing else', async () => {
  const asked: { url: string; init?: RequestInit }[] = [];
  const f = mockFetch({ '/api/trade/tickets/a%2Fb/confirm': () => new Response(null, { status: 204 }), '/api/trade/tickets/x/reject': () => new Response('{}'), '/api/trade/kill': () => Response.json({ ok: true }) }, asked);
  assert((await api.confirm('a/b', 12, f)).ok);
  assertEquals(JSON.parse(asked[0]!.init!.body as string), { qty: 12 });
  assert((await api.reject('x', f)).ok);
  assertEquals(asked[1]!.init!.body, undefined);
  assert((await api.kill(f)).ok);
});

Deno.test('a load keeps figures through a passing failure, wipes them when signed out or refused', () => {
  const okLoad = nextLoad({ kind: 'loading' }, { ok: true, value: 1 });
  assertEquals(okLoad, { kind: 'ok', value: 1 });
  const kept = nextLoad(okLoad, { ok: false, trouble: troubleOf(0) });
  assertEquals(kept.kind === 'ok' && kept.value, 1);
  assertEquals(nextLoad(okLoad, { ok: false, trouble: troubleOf(401) }).kind, 'error');
  assertEquals(nextLoad(okLoad, { ok: false, trouble: troubleOf(403) }).kind, 'error');
});

Deno.test('answers read defensively: missing figures are numbers or null, never undefined', () => {
  const p = parsePlan({ date: '2026-12-16', items: [{ market: 'index:M_M_NS', mtf: { eligible: true, leverage: '4.5' }, state: { status: 'nonsense', pdh: '3000', ltp: null } }, { nope: 1 }, 'x'] })!;
  assertEquals(p.items.length, 1);
  assertEquals(p.items[0]!.symbol, 'M-M');
  assertEquals(p.items[0]!.mtf, { eligible: true, leverage: 4.5 });
  assertEquals(p.items[0]!.state.status, 'waiting');
  assertEquals(p.items[0]!.state.pdh, 3000);
  assertEquals(p.items[0]!.state.ltp, null);
  assertEquals(parsePlan(null), null);
  const [pos] = parsePositions([{ id: 'p1', market: 'index:TCS_NS', product: 'mtf', qty: '10', entry: 4000, stop: 3960, ltp: 4100, status: 'closed', exitReason: 'stop' }]);
  assertEquals([pos!.product, pos!.qty, pos!.status, pos!.rMultiple, pos!.exitReason], ['mtf', 10, 'closed', null, 'stop']);
  const [rv] = parseReview([{ positionId: 'p1', market: 'index:TCS_NS', carry: true, checks: { mtf: true, rMultiple: false }, reasons: ['up 0.6R', 3] }]);
  assertEquals(rv!.checks.mtf, true);
  assertEquals(rv!.checks.rMultiple, false);
  assertEquals(rv!.checks.margin, null);
  assertEquals(rv!.reasons, ['up 0.6R']);
  const s = parseSettings({ capital: '500000', mode: 'auto', paper: false, entryEnd: 'late' })!;
  assertEquals([s.capital, s.mode, s.paper, s.entryEnd], [500000, 'auto', true, '14:00']);
});

Deno.test('manual orders: size by risk, the notional cap, and problems in words', () => {
  // ₹10L capital, 0.5% risk = ₹5,000; ₹20 a share risk → 250 shares; 50% notional at ₹1,000 = 500 cap.
  assertEquals(sizeByRisk(DEFAULT_SETTINGS, 1000, 980), { qty: 250, riskRs: 5000, notional: 250000, capped: false, full: 250 });
  // A tight stop is capped by the notional: 5000/2 = 2500 shares but 500,000/1000 = 500.
  assertEquals(sizeByRisk(DEFAULT_SETTINGS, 1000, 998).qty, 500);
  assert(sizeByRisk(DEFAULT_SETTINGS, 1000, 998).capped);
  assertEquals(sizeByRisk(DEFAULT_SETTINGS, 1000, 1010).qty, 0, 'a stop above a buy sizes nothing');
  assertEquals(sizeByRisk(DEFAULT_SETTINGS, 1000, 1020, 'sell').qty, 250);
  const bare = { market: 'index:TCS_NS', side: 'buy' as const, qty: 10, kind: 'limit' as const, price: 4000, product: 'intraday' as const };
  assertEquals(orderProblem(bare), 'A stop is required for an intraday or MTF buy.');
  assertEquals(orderProblem({ ...bare, product: 'mtf' }), 'A stop is required for an intraday or MTF buy.');
  assertEquals(orderProblem({ ...bare, product: 'cnc' }), null, 'a CNC buy is not managed');
  assertEquals(orderProblem({ ...bare, side: 'sell' }), null, 'a sell needs no stop');
  const base = { ...bare, stop: 3960 };
  assertEquals(orderProblem(base), null);
  assertEquals(orderProblem({ ...base, market: '' }), 'Pick a stock first.');
  assertEquals(orderProblem({ ...base, qty: 2.5 }), 'Quantity must be a whole number of shares, at least 1.');
  assertEquals(orderProblem({ ...base, price: undefined }), 'Enter a limit price.');
  assertEquals(orderProblem({ ...base, kind: 'slm', price: undefined }), 'Enter a trigger price.');
  assertEquals(orderProblem({ ...base, stop: 4010 }), 'The stop must be below the entry for a buy.');
  assertEquals(orderProblem({ ...base, kind: 'market', price: undefined }), null);
});

Deno.test('the rule stop: farthest of today\'s low, 1% and 0.5 × daily ATR, down to a tick', () => {
  // 1,000: 1% → 990; ATR 30 → 985; a day low of 980 is farthest.
  assertEquals(ruleStop(DEFAULT_SETTINGS, 1000, 980, 30), 980);
  assertEquals(ruleStop(DEFAULT_SETTINGS, 1000, 995, 30), 985);
  assertEquals(ruleStop(DEFAULT_SETTINGS, 1000, 995, 10), 990);
  assertEquals(ruleStop(DEFAULT_SETTINGS, 1000, null, null), 990, 'never closer than 1%');
  assertEquals(ruleStop(DEFAULT_SETTINGS, 101.6, 1000, null), 100.55, '100.584 down to a tick; a day low above it is ignored');
  assertEquals(ruleStop(DEFAULT_SETTINGS, 0, 980, 30), null);
});

Deno.test('a stop only goes up, and stays under the last price', () => {
  const p = { stop: 980, ltp: 1030 };
  assertEquals(stopProblem(p, 1000), null);
  assertStringIncludes(stopProblem(p, 970)!, 'only be raised');
  assertStringIncludes(stopProblem(p, 980)!, 'only be raised');
  assertStringIncludes(stopProblem(p, 1031)!, 'below the last price');
  assertEquals(stopProblem(p, Number.NaN), 'Enter a price.');
});

Deno.test('settings form: every setting has a field with a unit and a line, ranges hold the defaults', () => {
  const keys = Object.keys(DEFAULT_SETTINGS).filter((k) => k !== 'paper' && k !== 'mode').sort();
  assertEquals(FIELDS.map((f) => f.key).sort(), keys);
  for (const f of FIELDS) {
    assert(FIELD_GROUPS.includes(f.group), f.key);
    assert(f.unit && f.help && f.label, f.key);
  }
  assertEquals(settingsProblem(DEFAULT_SETTINGS), null);
  assertStringIncludes(settingsProblem({ ...DEFAULT_SETTINGS, riskPct: 50 })!, 'Risk per trade');
  assertStringIncludes(settingsProblem({ ...DEFAULT_SETTINGS, entryEnd: '09:00' })!, 'later than');
  assertStringIncludes(settingsProblem({ ...DEFAULT_SETTINGS, capital: Number.NaN })!, 'Capital');
  const reset = resetSettings({ ...DEFAULT_SETTINGS, capital: 250000, mode: 'auto', riskPct: 1 });
  assertEquals([reset.capital, reset.mode, reset.riskPct], [250000, 'auto', 0.5]);
});

Deno.test('the Trade Plan panel is a panel type: in the menu, titled, and kept through a save', () => {
  assert(PANEL_TYPES.includes('tradeplan'));
  assertEquals(PANEL_TITLE.tradeplan, 'Trade Plan');
  const doc = indiaWorkspace();
  const panel = newPanel('tradeplan');
  addPanel(doc, panel, null, 'right');
  const again = validate(JSON.parse(JSON.stringify(doc)))!;
  assertEquals(again.panels[panel.id]?.type, 'tradeplan');
});

Deno.test('paper reset: the client sends nothing, or the capital and force; 409 says to close positions first', async () => {
  const asked: { url: string; init?: RequestInit }[] = [];
  const f = mockFetch({ '/api/trade/paper/reset': () => Response.json({ ok: true, capital: 500000 }) }, asked);
  const plain = await api.resetPaper({}, f);
  assert(plain.ok);
  assertEquals(plain.value, { capital: 500000 });
  assertEquals(asked[0]!.init?.method, 'POST');
  assertEquals(asked[0]!.init?.body, undefined, 'no body: the settings’ capital');
  await api.resetPaper({ capital: 250000 }, f);
  assertEquals(JSON.parse(asked[1]!.init!.body as string), { capital: 250000 });
  await api.resetPaper({ capital: 250000, force: true }, f);
  assertEquals(JSON.parse(asked[2]!.init!.body as string), { capital: 250000, force: true });
  assert('x-tradoor-owner' in (asked[2]!.init!.headers as Record<string, string>) || 'x-tradoor-session' in (asked[2]!.init!.headers as Record<string, string>), 'owner-authenticated');
  const refused = await api.resetPaper({}, mockFetch({ '/api/trade/paper/reset': () => Response.json({ error: 'Exit or close your paper positions first' }, { status: 409 }) }));
  assert(!refused.ok);
  assertEquals(refused.trouble.status, 409);
  assertStringIncludes(refused.trouble.text, 'Exit or close your paper positions first');
  const odd = await api.resetPaper({}, mockFetch({ '/api/trade/paper/reset': () => Response.json({ capital: 1 }) }));
  assert(!odd.ok, 'no ok: not a reset');
});

Deno.test('paper reset: the question in plain words, and the close-first one while positions are open', () => {
  const flat = resetQuestion(500000, true);
  assertEquals(flat.text, "Start the paper account again with ₹5,00,000? Today's paper trades stay in the journal.");
  assertEquals([flat.yes, flat.force], ['Reset paper account', false]);
  const open = resetQuestion(1_000_000, false);
  assertEquals(open.text, "Start the paper account again with ₹10,00,000? Today's paper trades stay in the journal.");
  assertEquals([open.yes, open.force], ['Close positions and reset', true]);
  assertStringIncludes(open.note, 'sold at the last price');
});

Deno.test('paper reset: a saved capital the paper account does not have is offered, with the notice', () => {
  const saved = parseSaved({ ...DEFAULT_SETTINGS, capital: 500000, paperCapital: 1000000, paperFlat: true })!;
  assertEquals([saved.settings.capital, saved.paperCapital, saved.paperFlat], [500000, 1000000, true]);
  const offer = paperResetOffer(saved)!;
  assertEquals(offer, { from: 1000000, to: 500000 });
  assertEquals(paperResetNotice(offer), 'Paper account still has ₹10,00,000 — Reset paper account to start with ₹5,00,000');
  assertEquals(paperResetOffer(parseSaved({ ...DEFAULT_SETTINGS, paperCapital: 1000000 })!), null, 'the same capital: nothing to offer');
  assertEquals(paperResetOffer(parseSaved({ ...DEFAULT_SETTINGS, capital: 5 })!), null, 'an older server says nothing');
  assertEquals(parseSaved(null), null);
});

Deno.test('paper cash in the risk bar: cash, and equity while positions are open', () => {
  const r = parseRisk({ capital: 1_000_000, paper: { capital: 1_000_000, cash: 1_012_345.4, equity: 1_015_000, available: 900_000, flat: false } })!;
  assertEquals(r.paper, { capital: 1_000_000, cash: 1_012_345.4, equity: 1_015_000, available: 900_000, flat: false });
  assertEquals(paperCashText(r.paper!), 'Paper cash ₹10,12,345 · equity ₹10,15,000');
  assertEquals(paperCashText({ ...r.paper!, equity: r.paper!.cash }), 'Paper cash ₹10,12,345');
  assertEquals(parseRisk({ capital: 1 })!.paper, null, 'an older server');
});

Deno.test('a ladder position answers its stops, one per filled rung', () => {
  const [p] = parsePositions([{ id: 'L1', market: 'index:TCS_NS', qty: 20, entry: 198.5, stop: 193, status: 'open', stops: [{ rung: 1, qty: 10, filledQty: 10, heldQty: 10, orderId: 'P4', status: 'open' }, { rung: 2, qty: 10, filledQty: 10, heldQty: 0, orderId: 'P5', status: 'filled' }, { rung: 3, qty: '0', heldQty: 0, orderId: null, status: 'odd' }, { rung: 0 }, 'x'] }]);
  assertEquals(p!.stops, [
    { rung: 1, qty: 10, filledQty: 10, heldQty: 10, orderId: 'P4', status: 'open' },
    { rung: 2, qty: 10, filledQty: 10, heldQty: 0, orderId: 'P5', status: 'filled' },
    { rung: 3, qty: 0, filledQty: 0, heldQty: 0, orderId: null, status: null },
  ]);
  const [q] = parsePositions([{ id: 'p2', market: 'index:TCS_NS', qty: 5, entry: 100, stop: 95 }]);
  assert(!('stops' in q!), 'no stops key for a position that is not a ladder');
});

Deno.test('the manual ticket: a sell takes no stop left from a buy; the same order sent again keeps its tag', () => {
  const f = { market: 'index:RELIANCE_NS', side: 'buy' as const, qty: '10', kind: 'limit' as const, product: 'intraday' as const, price: '1500', trigger: '', stop: '1480' };
  assertEquals(manualOrderOf(f), { market: 'index:RELIANCE_NS', side: 'buy', qty: 10, kind: 'limit', product: 'intraday', price: 1500, stop: 1480 });
  // Switched to a sell with the buy's stop still in its box: the stop is not sent (paper sells close what is held).
  const sell = manualOrderOf({ ...f, side: 'sell' });
  assertEquals(sell.stop, undefined);
  assertEquals(orderProblem(sell), null);
  // A retry of the same order keeps its tag (the server answers the first); an edited one is new.
  let n = 0;
  const fresh = () => `mt-${++n}`;
  const a = manualTag(null, manualOrderOf(f), fresh);
  const again = manualTag(a, { ...manualOrderOf(f), tag: a.tag }, fresh);
  assertEquals(again.tag, a.tag);
  const edited = manualTag(a, manualOrderOf({ ...f, qty: '11' }), fresh);
  assert(edited.tag !== a.tag);
  // After a send with no answer, a changed order keeps the tag too: if the first was placed, the server answers it, not a second.
  const unsure = manualTag(a, manualOrderOf({ ...f, stop: '1479' }), fresh, true);
  assertEquals(unsure.tag, a.tag);
  assertEquals(manualTag(unsure, manualOrderOf({ ...f, stop: '1479' }), fresh).tag, a.tag, 'the same again keeps it');
  // The tag is what the server takes: letters, digits, -, at most 40.
  assert(/^[A-Za-z0-9_:-]{1,40}$/.test(manualTagNew(1_781_600_000_000, 0.999999)));
});

Deno.test('an older load answering after a newer one is not shown over it', async () => {
  // A poll asked before an exit answers last: the position it still lists open must not come back.
  const real = globalThis.fetch;
  const gates: (() => void)[] = [];
  let round = 0;
  globalThis.fetch = ((input: RequestInfo | URL) => {
    const url = String(input);
    const mine = url.includes('/positions') ? round : -1;
    const body = url.includes('/positions') ? JSON.stringify(mine === 0 ? [{ id: 'p1', market: 'index:A_NS', qty: 5, entry: 100, stop: 95, status: 'open' }] : [{ id: 'p1', market: 'index:A_NS', qty: 5, entry: 100, stop: 95, status: 'closed' }]) : url.includes('/tickets') || url.includes('/review') ? '[]' : '{}';
    const res = () => new Response(body, { status: 200 });
    if (mine === 0) return new Promise<Response>((r) => gates.push(() => r(res())));
    return Promise.resolve(res());
  }) as typeof fetch;
  try {
    const old = loadAll('2026-12-17');
    round = 1;
    await loadAll('2026-12-17');
    gates.forEach((g) => g());
    await old;
    const shown = tradePositions();
    assert(shown.kind === 'ok' && shown.value[0]?.status === 'closed', 'the newer answer stays');
  } finally {
    globalThis.fetch = real;
  }
});

Deno.test('a list read before a save is not shown over it; another day’s list leaves today’s alone', async () => {
  const { otherPlan, plan, savePlan, showPlanOf } = await import('./trade.ts');
  const real = globalThis.fetch;
  const [today, next] = [istDate(Date.now()), istDate(Date.now() + 86_400_000)];
  const kept: Record<string, string[]> = { [today]: ['A_NS'], [next]: ['A_NS'] };
  let hold: ((go: () => void) => void) | null = null;
  globalThis.fetch = ((input: RequestInfo | URL, init?: RequestInit) => {
    const url = new URL(String(input), 'http://x');
    if (!url.pathname.endsWith('/plan')) return Promise.resolve(new Response('[]', { status: 200 }));
    const body = init?.method === 'PUT' ? JSON.parse(String(init.body)) : null;
    if (body) kept[body.date] = body.items.map((i: { market: string }) => i.market.slice(6));
    const date = body?.date ?? url.searchParams.get('date');
    const res = new Response(JSON.stringify({ date, items: kept[date].map((s) => ({ market: `index:${s}` })) }), { status: 200 });
    const h = hold;
    return h && !body ? new Promise<Response>((r) => h(() => r(res))) : Promise.resolve(res);
  }) as typeof fetch;
  const names = (l: ReturnType<typeof plan>) => (l.kind === 'ok' ? l.value.items.map((i) => i.market) : []);
  const item = (market: string) => ({ market, mode: 'inherit' as const, product: 'auto' as const, benched: false });
  try {
    const gates: (() => void)[] = [];
    hold = (go) => gates.push(go);
    showPlanOf(next);
    const poll = loadAll();
    hold = null;
    await savePlan(next, [item('index:A_NS'), item('index:B_NS')]);
    gates.forEach((g) => g());
    await poll;
    assertEquals(names(otherPlan()), ['index:A_NS', 'index:B_NS'], 'the older answer is dropped');
    await loadAll();
    assertEquals(names(plan()), ['index:A_NS'], 'today’s list is the ticket’s still');
    // Midnight passes with the panel open: the next day's list is today's own from then on.
    const clock = Date.now;
    Date.now = () => clock() + 86_400_000;
    try {
      await savePlan(next, [item('index:C_NS')]);
      assertEquals(names(plan()), ['index:C_NS'], 'a save past midnight shows in today’s list at once');
    } finally {
      Date.now = clock;
    }
  } finally {
    showPlanOf(today);
    globalThis.fetch = real;
  }
});
