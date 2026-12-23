/// <reference lib="deno.ns" />
import { assertEquals } from 'jsr:@std/assert@1';
import { createLiveMarket, parseLive, parseStatus } from './live-market.ts';

/** Tuesday 15 December 2026, `hh:mm` in Mumbai. */
const ist = (h: number, m = 0) => Date.UTC(2026, 11, 15, h, m) - 330 * 60_000;
const DAY = Date.UTC(2026, 11, 15);

/** A server and a page's clock: `go(ms)` runs the page's looks as time passes. */
function world(start: number, signedIn = true) {
  const w = {
    now: start,
    state: 'live' as string,
    httpStatus: 200,
    statusCode: 200,
    open: true,
    whole: true,
    asked: [] as string[],
    headers: [] as unknown[],
    run: null as (() => void) | null,
    n: 0,
  };
  const market = createLiveMarket({
    now: () => w.now,
    headers: () => ({ 'x-tradoor-session': 's' }),
    signedIn: () => signedIn,
    every: (run) => {
      w.run = run;
      return () => (w.run = null);
    },
    fetch: (url, init) => {
      w.asked.push(url);
      w.headers.push(init.headers);
      w.n += 1;
      const json = (status: number, body: unknown) => Promise.resolve(new Response(JSON.stringify(body), { status }));
      if (url.startsWith('/api/market-live')) return json(w.statusCode, w.statusCode === 200 ? { state: w.state, at: null, next: null, message: null } : { error: 'owner only' });
      if (w.httpStatus !== 200) return json(w.httpStatus, { error: 'busy' });
      const live = url.includes('live=1') && (w.state === 'live' || (w.state === 'closed' && !w.open)) ? { live: { source: 'dhan', day: DAY, at: w.now, open: w.open, whole: w.whole, stocks: 2_000, early: ['nr7'] } } : {};
      return json(200, { days: [w.n], provisional: null, ...live });
    },
  });
  const settle = async () => {
    for (let i = 0; i < 40; i++) await Promise.resolve();
    await new Promise((r) => setTimeout(r, 0));
  };
  const go = async (ms: number) => {
    const end = w.now + ms;
    while (w.now < end) {
      w.now += 10_000;
      w.run?.();
      await settle();
    }
  };
  const breadth = market.feed({ url: '/api/breadth?exchange=nse', exchange: 'nse', parse: (b) => (b as { days: number[] }).days });
  const count = (part: string) => w.asked.filter((u) => u.includes(part)).length;
  return { w, market, breadth, go, settle, count };
}

Deno.test('live: two panels share one request, asked again each minute with the owner’s headers', async () => {
  const { w, breadth, go, settle, count } = world(ist(11));
  const a = breadth.watch();
  const b = breadth.watch();
  await settle();
  assertEquals(w.asked, ['/api/breadth?exchange=nse&live=1'], 'one, and no status asked: the answer is live');
  assertEquals(w.headers[0], { 'x-tradoor-session': 's' });
  assertEquals([breadth.live()?.open, breadth.live()?.early], [true, ['nr7']]);
  await go(60_000);
  assertEquals(count('breadth'), 2);
  a();
  await go(60_000);
  assertEquals(count('breadth'), 3, 'one panel left: still asked');
  b();
  assertEquals(w.run, null, 'none left: the clock stops');
});

Deno.test('starting: the short status each ten seconds, the figures as soon as it is live', async () => {
  const { w, breadth, go, settle, count } = world(ist(11));
  w.state = 'starting';
  const stop = breadth.watch();
  await settle();
  assertEquals([count('breadth'), count('market-live')], [1, 1]);
  assertEquals(breadth.live(), null);
  await go(20_000);
  assertEquals([count('breadth'), count('market-live')], [1, 3], 'the large answer is not read again meanwhile');
  w.state = 'live';
  await go(10_000);
  assertEquals(count('breadth'), 2);
  assertEquals(breadth.live()?.open, true);
  stop();
});

Deno.test('closed: every ten minutes, and each minute from the open', async () => {
  const { w, breadth, go, settle, count } = world(ist(9, 10));
  w.state = 'closed';
  const stop = breadth.watch();
  await settle();
  await go(4 * 60_000);
  assertEquals(count('breadth'), 1, 'before the open: not again');
  w.state = 'live';
  await go(60_000);
  assertEquals(count('breadth'), 2, 'at 09:15');
  // The close comes: one more look finds it shut, then the slow pace.
  w.now = ist(15, 31);
  w.open = false;
  await go(10_000);
  const n = count('breadth');
  await go(9 * 60_000);
  assertEquals(count('breadth'), n);
  await go(60_000);
  assertEquals(count('breadth'), n + 1);
  stop();
});

Deno.test('just after the close: each minute until the day’s last figures are in, then the slow pace', async () => {
  const { w, breadth, go, settle, count } = world(ist(15, 30));
  w.open = false;
  w.whole = false;
  const stop = breadth.watch();
  await settle();
  assertEquals(breadth.live()?.whole, false);
  w.whole = true;
  await go(60_000);
  assertEquals([count('breadth'), breadth.live()?.whole], [2, true]);
  await go(5 * 60_000);
  assertEquals(count('breadth'), 2);
  stop();
});

Deno.test('opened after the close: the day’s last figures show once they are worked out', async () => {
  const { w, breadth, go, settle } = world(ist(15, 40));
  w.state = 'starting';
  const stop = breadth.watch();
  await settle();
  assertEquals(breadth.live(), null);
  // Worked out: the server says `closed`, and has them.
  w.state = 'closed';
  w.open = false;
  await go(10_000);
  assertEquals(breadth.live()?.open, false);
  stop();
});

Deno.test('a holiday the page does not know: the server says closed, so not each minute', async () => {
  const { w, breadth, go, settle, count } = world(ist(11));
  w.state = 'closed';
  const stop = breadth.watch();
  await settle();
  await go(5 * 60_000);
  assertEquals(count('breadth'), 1);
  stop();
});

Deno.test('the server says closed just after the open, its clock behind: looked at again each minute', async () => {
  const { w, breadth, go, settle } = world(ist(9, 15));
  w.state = 'closed';
  const stop = breadth.watch();
  await settle();
  assertEquals(breadth.live(), null);
  w.state = 'live';
  await go(60_000);
  assertEquals(breadth.live()?.open, true);
  stop();
});

Deno.test('refused while the server was starting: Refresh asks for live figures again', async () => {
  const { w, breadth, settle } = world(ist(11));
  w.state = 'starting';
  w.statusCode = 401;
  const stop = breadth.watch();
  await settle();
  w.state = 'live';
  w.statusCode = 200;
  await breadth.refresh();
  assertEquals(breadth.live()?.open, true);
  stop();
});

Deno.test('a refresh that fails leaves what was shown, and says so', async () => {
  const { w, breadth, go, settle } = world(ist(11));
  const stop = breadth.watch();
  await settle();
  const shown = breadth.value();
  w.httpStatus = 500;
  await go(60_000);
  assertEquals(breadth.value(), shown);
  assertEquals(breadth.error(), 'busy');
  w.httpStatus = 200;
  await go(60_000);
  assertEquals(breadth.error(), null);
  stop();
});

Deno.test('token refused: the close’s figures, looked at again each minute until it is renewed', async () => {
  const { w, market, breadth, go, settle } = world(ist(11));
  w.state = 'token-refused';
  const stop = breadth.watch();
  await settle();
  assertEquals([breadth.live(), market.status('nse')?.state], [null, 'token-refused']);
  w.state = 'live';
  await go(60_000);
  assertEquals([breadth.live()?.open, market.status('nse')?.state], [true, 'live']);
  stop();
});

Deno.test('signed out: the address as it always was, no headers, no status', async () => {
  const { w, breadth, go, settle } = world(ist(11), false);
  const stop = breadth.watch();
  await settle();
  await go(5 * 60_000);
  assertEquals(w.asked, ['/api/breadth?exchange=nse']);
  assertEquals(w.headers, [undefined]);
  stop();
});

Deno.test('signed in, not the owner: refused once, then the plain address', async () => {
  const { w, breadth, go, settle } = world(ist(11));
  w.state = 'off';
  w.statusCode = 403;
  const stop = breadth.watch();
  await settle();
  await go(10 * 60_000);
  assertEquals(w.asked, ['/api/breadth?exchange=nse&live=1', '/api/market-live?exchange=nse', '/api/breadth?exchange=nse']);
  stop();
});

Deno.test('an owner-only address refused is not asked again by itself', async () => {
  const { w, market, go, settle } = world(ist(11), false);
  w.httpStatus = 401;
  const f = market.feed({ url: '/api/regime', exchange: 'nse', own: true, parse: (b) => b });
  const stop = f.watch();
  await settle();
  assertEquals([f.error(), w.headers.length, w.headers[0]], ['denied', 1, { 'x-tradoor-session': 's' }]);
  await go(20 * 60_000);
  assertEquals(w.asked.length, 1);
  stop();
});

Deno.test('answers that are not ones', () => {
  assertEquals([parseLive(null), parseLive({}), parseLive(true)], [null, null, null]);
  assertEquals([parseStatus({ state: 'odd' }), parseStatus(null)], [null, null]);
});
