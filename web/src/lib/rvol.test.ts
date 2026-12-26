/// <reference lib="deno.ns" />
import { assert, assertEquals } from 'jsr:@std/assert@1';
import { batches, createRvolPoller, liveHours, liveRvolFact, parseRvol, REFRESH_MS, rvolMarket, withLiveRvol, type RvolReading } from './rvol.ts';
import type { Fact } from './stock-info.ts';

/** 2026-12-14 (a Monday) at an IST time. */
const ist = (h: number, m: number) => Date.UTC(2026, 11, 14, h, m) - 330 * 60_000;

const reading = (rvol: number, at = ist(10, 5)): RvolReading => ({ rvol, cumVol: 230_000, expected: 100_000, slot: 10, days: 20, asOf: at });

Deno.test('the server’s answer is read; a row without a reading is null', () => {
  const a = parseRvol({
    asOf: 123,
    rows: { 'index:RELIANCE_NS': { rvol: 2.3, cumVol: 230, expected: 100, slot: 10, days: 20 }, 'index:TCS_NS': null, 'index:X_NS': { rvol: 'x' } },
    reasons: { 'index:TCS_NS': 'not enough 5m history', 'index:X_NS': 7 },
  });
  assertEquals(a.asOf, 123);
  assertEquals(a.rows.get('index:RELIANCE_NS'), { rvol: 2.3, cumVol: 230, expected: 100, slot: 10, days: 20 });
  assertEquals(a.rows.get('index:TCS_NS'), null);
  assertEquals(a.rows.get('index:X_NS'), null);
  assertEquals([...a.reasons], [['index:TCS_NS', 'not enough 5m history']]);
  assertEquals(parseRvol(null).rows.size, 0);
});

Deno.test('only NSE stocks, only in the session, at most 200 a request', () => {
  assert(rvolMarket('index:RELIANCE_NS'));
  assert(!rvolMarket('index:NIFTY_50_NSEI') && !rvolMarket('index:TATA_BO') && !rvolMarket('binance:BTCUSDT'));
  assert(!liveHours(ist(9, 10)), 'the pre-open');
  assert(liveHours(ist(9, 15)) && liveHours(ist(15, 29)));
  assert(!liveHours(ist(15, 30)));
  assert(!liveHours(ist(11, 0) + 5 * 86_400_000), 'a Saturday');
  assert(!liveHours(Date.UTC(2026, 11, 25, 6)), 'Christmas');
  const many = Array.from({ length: 450 }, (_, i) => `index:S${i}_NS`);
  assertEquals(batches(many).map((b) => b.length), [200, 200, 50]);
  assertEquals(batches([]), []);
});

Deno.test('the info box’s live line replaces the day’s RVol, marked from 2×', () => {
  const hot = liveRvolFact(reading(2.31));
  assertEquals(hot.value, '2.3× @10:05');
  assertEquals([hot.label, hot.tone, hot.cls], ['RVol', 'up', 'rv-hot']);
  assert(hot.tip.startsWith('Today’s volume so far, compared with the average for this time of day over the last 20 sessions'));
  const calm = liveRvolFact(reading(1.94));
  assertEquals([calm.value, calm.tone, calm.cls], ['1.9× @10:05', undefined, 'rv-live']);
  assertEquals(liveRvolFact(reading(12.6)).value, '13× @10:05');
  const day: Fact[] = [{ label: 'M.Cap', value: '1', tip: '' }, { label: 'RVol', value: '1.2×', tip: 'eod' }, { label: 'RS', value: '90', tip: '' }];
  assertEquals(withLiveRvol(day, null), day, 'outside the session: the day’s figure');
  assertEquals(withLiveRvol(day, reading(2.31)).map((f) => f.value), ['1', '2.3× @10:05', '90']);
  assertEquals(withLiveRvol([day[0]!], reading(2.31)).map((f) => f.label), ['M.Cap', 'RVol']);
});

/** A poller on a fake clock, timers and server. */
function rig(now: number, answer: (markets: string[]) => { status: number; body?: unknown }) {
  const clock = { now };
  const timers: { at: number; f: () => void; id: number }[] = [];
  const asked: { url: string; headers: Record<string, string> }[] = [];
  let id = 0;
  const poller = createRvolPoller({
    fetch: (url, init) => {
      asked.push({ url, headers: init.headers as Record<string, string> });
      const markets = decodeURIComponent(url.split('markets=')[1]!).split(',');
      const { status, body } = answer(markets);
      return Promise.resolve(new Response(JSON.stringify(body ?? { error: 'no' }), { status }));
    },
    headers: () => ({ 'x-tradoor-session': 'abc' }),
    now: () => clock.now,
    setTimeout: (f, ms) => {
      timers.push({ at: clock.now + ms, f, id: ++id });
      return id;
    },
    clearTimeout: (t) => {
      const i = timers.findIndex((x) => x.id === t);
      if (i >= 0) timers.splice(i, 1);
    },
  });
  /** Moves the clock on by `ms`, running the timers due, and lets their fetches finish. */
  const advance = async (ms: number) => {
    const to = clock.now + ms;
    for (;;) {
      timers.sort((a, b) => a.at - b.at);
      const next = timers[0];
      if (!next || next.at > to) break;
      timers.shift();
      clock.now = next.at;
      next.f();
      for (let i = 0; i < 10; i++) await Promise.resolve();
      await new Promise((r) => setTimeout(r, 0));
    }
    clock.now = to;
  };
  return { poller, asked, advance, clock, timers };
}

const row = (rvol: number) => ({ rvol, cumVol: 1, expected: 1, slot: 3, days: 20 });

Deno.test('markets watched together are asked for together, with the account’s headers, every 30 s', async () => {
  const r = rig(ist(10, 0), (ms) => ({ status: 200, body: { asOf: ist(10, 0), rows: Object.fromEntries(ms.map((m) => [m, m === 'index:TCS_NS' ? null : row(2.5)])) } }));
  const seen: (number | null)[] = [];
  const stop = r.poller.watch('index:RELIANCE_NS', (x) => seen.push(x?.rvol ?? null));
  r.poller.watch('index:TCS_NS', () => {});
  const nifty: (number | null)[] = [];
  r.poller.watch('index:NIFTY_50_NSEI', (x) => nifty.push(x?.rvol ?? null));
  await r.advance(100);
  assertEquals(r.asked.length, 1);
  assertEquals(r.asked[0]!.url, '/api/rvol?markets=index%3ARELIANCE_NS,index%3ATCS_NS');
  assertEquals(r.asked[0]!.headers, { 'x-tradoor-session': 'abc' });
  assertEquals(seen, [null, 2.5]);
  assertEquals(nifty, [null], 'an index is never asked for');
  // A second view of the same market gets the cached reading at once, no request.
  const again: (number | null)[] = [];
  r.poller.watch('index:RELIANCE_NS', (x) => again.push(x?.rvol ?? null));
  assertEquals(again, [2.5]);
  await r.advance(REFRESH_MS);
  assertEquals(r.asked.length, 2);
  stop();
  assertEquals(r.poller.watched(), ['index:RELIANCE_NS', 'index:TCS_NS']);
});

Deno.test('nothing is asked outside the session, and the live figures are dropped at the close', async () => {
  const r = rig(ist(15, 29) + 40_000, (ms) => ({ status: 200, body: { asOf: ist(15, 29), rows: Object.fromEntries(ms.map((m) => [m, row(3)])) } }));
  const seen: (number | null)[] = [];
  r.poller.watch('index:RELIANCE_NS', (x) => seen.push(x?.rvol ?? null));
  await r.advance(100);
  assertEquals(seen, [null, 3]);
  await r.advance(REFRESH_MS + 1_000);
  await r.advance(5 * REFRESH_MS);
  assertEquals(r.asked.length, 1, 'after 15:30 no request');
  assertEquals(seen, [null, 3, null], 'back to the day’s figure');
});

Deno.test('a signed-out browser is refused once, then left alone', async () => {
  const r = rig(ist(11, 0), () => ({ status: 401 }));
  const seen: (number | null)[] = [];
  r.poller.watch('index:RELIANCE_NS', (x) => seen.push(x?.rvol ?? null));
  await r.advance(100);
  await r.advance(10 * REFRESH_MS);
  assertEquals(r.asked.length, 1);
  assertEquals(seen, [null]);
});
