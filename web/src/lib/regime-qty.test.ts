/// <reference lib="deno.ns" />
/// <reference lib="dom" />
import { assert, assertEquals } from 'jsr:@std/assert@1';
import VECTORS from '../../../crates/engine/src/regime-vectors.json' with { type: 'json' };
import { regimeQty, riskShares, scaledQty } from './regime-qty.ts';
import { parsePositions, parseRegimeTag, parseTickets, regimeTip, regimeWords, sizeByRisk } from './trade.ts';
import { parseTrade } from './trade-journal.ts';
import { sizeOf } from './ticket-flow.ts';
import { LEGACY_KEY, loadScale, parseReport, scaleOn, setScaleOn, sizingMult, sizingRegime } from './regime.ts';

// The server's sums (crates/engine sizing.rs `regime_qty`, `size`) on the same vectors: the web must give the same shares.
Deno.test('the regime’s shares are the server’s: regimeQty on the shared vectors', () => {
  for (const c of VECTORS.regimeQty) assertEquals(scaledQty(c.qty, c.multiplier), c.out, JSON.stringify(c));
  assertEquals(scaledQty(7, Number.NaN), 7, 'not a number: unscaled, as the server');
  assertEquals(regimeQty(333, null), 333);
  assertEquals(regimeQty(333, 1), 333);
  assertEquals(regimeQty(333, 0.6), 199);
});

Deno.test('Size by risk and the chart ticket size as the server does: the regime first, then the cap', () => {
  for (const c of VECTORS.size) {
    const s = { capital: c.capital, riskPct: c.riskPct, maxNotionalPct: c.maxNotionalPct };
    const z = sizeByRisk(s, c.entry, c.stop, 'buy', c.multiplier);
    assertEquals(z.qty, c.qty, `sizeByRisk ${JSON.stringify(c)}`);
    assertEquals(z.full, c.fullQty, `sizeByRisk full ${JSON.stringify(c)}`);
    const o = sizeOf('pct', c.riskPct, { side: 'buy', entry: c.entry, stop: c.stop, capital: c.capital, maxNotionalPct: c.maxNotionalPct, multiplier: c.multiplier });
    assertEquals(o.qty, c.qty, `sizeOf ${JSON.stringify(c)}`);
    assertEquals(o.full, c.fullQty, `sizeOf full ${JSON.stringify(c)}`);
    // Never more than without the regime.
    assert(z.qty <= sizeByRisk(s, c.entry, c.stop, 'buy').qty);
  }
  // The old order (scale after the cap) would have given 29 here; the server's gives 49.
  assertEquals(riskShares(5000, 15, 1001, 50_000, 0.6).qty, 49);
});

// ---------------------------------------------------------------- the switch, the server's

const SETTINGS_URL = '/api/trade/settings';

function server(start: { regimeScale: boolean } | null) {
  const seen: { method: string; body: unknown }[] = [];
  let value = start?.regimeScale ?? false;
  const f = (async (url: string, init?: RequestInit) => {
    assertEquals(url, SETTINGS_URL);
    const method = init?.method ?? 'GET';
    const body = init?.body ? JSON.parse(String(init.body)) : null;
    seen.push({ method, body });
    if (!start) return new Response('{"error":"sign in"}', { status: 401 });
    if (method === 'PUT') value = (body as { regimeScale: boolean }).regimeScale;
    return Response.json({ capital: 1, regimeScale: value });
  }) as typeof fetch;
  return { f, seen, value: () => value };
}

const LOCAL = `tradoor:${LEGACY_KEY}`;

Deno.test('the switch is read from the server; a switch this browser kept on is moved there once, then cleared', async () => {
  localStorage.setItem(LOCAL, '1');
  const s = server({ regimeScale: false });
  await loadScale(true, s.f);
  assertEquals(s.seen.map((x) => x.method), ['GET', 'PUT']);
  assertEquals(s.seen[1]!.body, { regimeScale: true });
  assert(s.value(), 'the server has it now');
  assertEquals(localStorage.getItem(LOCAL), null, 'the local copy is gone');
  assert(scaleOn());
  // Asked again (a reload): only read, nothing moved.
  await loadScale(true, s.f);
  assertEquals(s.seen.map((x) => x.method), ['GET', 'PUT', 'GET']);
});

Deno.test('nothing is moved or cleared for someone the server does not answer', async () => {
  localStorage.setItem(LOCAL, '1');
  const s = server(null);
  await loadScale(true, s.f);
  assertEquals(s.seen.map((x) => x.method), ['GET']);
  assertEquals(localStorage.getItem(LOCAL), '1', 'kept until the server has it');
  localStorage.removeItem(LOCAL);
});

Deno.test('an off local copy is just cleared; the server’s own value stands', async () => {
  localStorage.setItem(LOCAL, '');
  const s = server({ regimeScale: true });
  await loadScale(true, s.f);
  assertEquals(s.seen.map((x) => x.method), ['GET']);
  assertEquals(localStorage.getItem(LOCAL), null);
  assert(scaleOn());
});

Deno.test('turning the switch writes the server; a refusal puts it back', async () => {
  const s = server({ regimeScale: true });
  await loadScale(true, s.f);
  assertEquals(await setScaleOn(false, s.f), null);
  assertEquals(s.value(), false);
  assert(!scaleOn());
  const no = (async () => new Response('{}', { status: 500 })) as typeof fetch;
  const problem = await setScaleOn(true, no);
  assert(problem && problem.includes('did not take'));
  assert(!scaleOn(), 'put back');
});

Deno.test('the switch shows the server’s value: a denied first ask is asked again, an answer older than a change never undoes it', async () => {
  // Signed out at first (the page loaded before the sign-in): off; asked again later, the owner's "on" shows.
  await loadScale(true, server(null).f);
  assert(!scaleOn());
  await loadScale(true, server({ regimeScale: true }).f);
  assert(scaleOn(), 'the server’s on shows once it answers');
  // The server busy: what was shown stays (not turned off by a 500).
  await loadScale(true, (async () => new Response('{}', { status: 503 })) as typeof fetch);
  assert(scaleOn(), 'a 500 is no answer');
  // A slow read sent before the owner turned it off answers "on" after: the change stands.
  let release!: () => void;
  const slow = (async () => {
    await new Promise<void>((r) => (release = r));
    return Response.json({ regimeScale: true });
  }) as typeof fetch;
  const reading = loadScale(true, slow);
  assertEquals(await setScaleOn(false, server({ regimeScale: true }).f), null);
  release();
  await reading;
  assert(!scaleOn(), 'the older read did not undo the change');
  // A refusal that says what the server holds: shown as the server has it.
  const holds = (async () => Response.json({ regimeScale: false })) as typeof fetch;
  assert(await setScaleOn(true, holds));
  assert(!scaleOn());
});

Deno.test('tickets size by the server’s regime in force, with the switch on', async () => {
  const base = { status: 'ready', asOf: 1, today: { state: 'choppy', probs: { up: 0.2, choppy: 0.7, down: 0.1 }, multiplier: 0.6 }, history: [], multipliers: {} };
  const inForce = parseReport({ ...base, sizing: { regime: { state: 'choppy', probability: 0.7, multiplier: 0.6 }, note: null } })!;
  const stale = parseReport({ ...base, sizing: { regime: null, note: 'The market regime is 5 trading days old: trades are sized as usual (×1) until it is built again.' } })!;
  assertEquals(stale.sizing?.note?.includes('5 trading days old'), true);
  const on = server({ regimeScale: true });
  await loadScale(true, on.f);
  assertEquals(sizingMult(inForce), 0.6);
  assertEquals(sizingRegime(inForce)?.state, 'choppy');
  assertEquals(sizingMult(stale), null, 'stale: ×1');
  assertEquals(sizingMult(parseReport(base)), null, 'an older server: ×1');
  // Odd figures from the server: none in force.
  assertEquals(parseReport({ ...base, sizing: { regime: { state: 'choppy', probability: 0.7, multiplier: 1.6 }, note: null } })!.sizing?.regime, null);
  const off = server({ regimeScale: false });
  await loadScale(true, off.f);
  assertEquals(sizingMult(inForce), null, 'off: ×1');
});

Deno.test('the audit trail reads in plain words on tickets, positions and the Journal', () => {
  const g = parseRegimeTag({ state: 'choppy', probability: 0.71, multiplier: 0.6, fullQty: 1818 })!;
  assertEquals(regimeWords(g), 'Regime: Choppy ×0.6');
  assertEquals(regimeWords({ ...g, state: 'up', multiplier: 1 }), 'Regime: Uptrend ×1');
  assertEquals(regimeTip(g, 1090), 'Regime: Choppy ×0.6. The rules set this trade’s size for the market regime (1,090 of 1,818 shares, 71% likely).');
  assertEquals(parseRegimeTag({ state: 'sideways', multiplier: 0.6 }), null);
  assertEquals(parseRegimeTag(null), null);
  assertEquals(parseTickets([{ id: 't1', market: 'index:A_NS', qty: 1090, regime: { state: 'down', probability: 0.8, multiplier: 0.3, fullQty: 3633 } }])[0]!.regime?.state, 'down');
  assertEquals(parseTickets([{ id: 't1', market: 'index:A_NS', qty: 5 }])[0]!.regime, null);
  assertEquals(parsePositions([{ id: 'p', market: 'index:A_NS', regime: { state: 'choppy', probability: 0.7, multiplier: 0.6 } }])[0]!.regime?.fullQty, null);
  assertEquals('regime' in parsePositions([{ id: 'p', market: 'index:A_NS' }])[0]!, false);
  assertEquals(parseTrade({ id: 'paper-1', symbol: 'AAA', regime: { state: 'choppy', probability: 0.7, multiplier: 0.6, fullQty: 10 } })!.regime?.multiplier, 0.6);
});
