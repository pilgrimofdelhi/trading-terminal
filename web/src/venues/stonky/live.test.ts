/// <reference lib="deno.ns" />
/**
 * The Stonky live stream: its topics and frames, the poller filling in while
 * the socket is down, and the hub routing NSE markets onto it.
 *
 * Run with `deno task test`; tsc skips this file (see tsconfig exclude).
 */
import { assert, assertEquals } from 'jsr:@std/assert@1';
import { FakeTime } from 'jsr:@std/testing@1/time';
import { FALLBACK_MS, liveOrPoll, liveTopic, pollId, setBrokerLive, stonkyLive, type ConnectionLike, type PollerLike } from './live.ts';
import { setIndexAuth } from '../../engine/index-auth.ts';
import { StreamHub, type SocketState, type StreamListener, type StreamMsg } from '../../engine/streams.ts';

const test = (name: string, fn: () => Promise<void> | void) => Deno.test({ name, fn, sanitizeOps: false, sanitizeResources: false });

test('topics: NSE klines from 1m to 1d, and trades', () => {
  assertEquals(liveTopic({ kind: 'kline', symbol: 'RELIANCE_NS', interval: '5m' }), 'k:RELIANCE_NS:5m');
  assertEquals(liveTopic({ kind: 'kline', symbol: 'NIFTY_50_NSEI', interval: '1h' }), 'k:NIFTY_50_NSEI:1h');
  assertEquals(liveTopic({ kind: 'kline', symbol: 'M_M_NS', interval: '1d' }), 'k:M_M_NS:1d');
  assertEquals(liveTopic({ kind: 'trades', symbol: 'M_M_NS' }), 't:M_M_NS');
  assertEquals(liveTopic({ kind: 'kline', symbol: 'RELIANCE_NS', interval: '1w' }), '');
  assertEquals(liveTopic({ kind: 'kline', symbol: 'RELIANCE_BO', interval: '5m' }), '');
  assertEquals(liveTopic({ kind: 'kline', symbol: 'TOTAL', interval: '1m' }), '');
  assertEquals(liveTopic({ kind: 'liquidations', symbol: 'RELIANCE_NS' }), '');
});

test('frames, reads and refusals of the wire format', () => {
  const p = stonkyLive('ws://x/api/live/ws');
  assertEquals(p.frames('subscribe', ['k:A_NS:1m', 't:A_NS']), [{ op: 'sub', topics: ['k:A_NS:1m', 't:A_NS'] }]);
  assertEquals(p.frames('unsubscribe', Array.from({ length: 150 }, (_, i) => `t:S${i}_NS`)).length, 2);
  const seen: [string, StreamMsg][] = [];
  const emit = (t: string, m: StreamMsg) => seen.push([t, m]);
  p.read({ k: { s: 'RELIANCE_NS', i: '5m', t: 1000, o: 1, h: 3, l: 0.5, c: 2, v: 70, n: 42, x: false } }, emit);
  p.read({ t: { s: 'RELIANCE_NS', T: 1500, p: 2.5, q: 7, n: 43 } }, emit);
  p.read({ s: { feed: 'live', live: true, auth: true } }, emit);
  p.read({ op: 'pong' }, emit);
  assertEquals(seen, [
    ['k:RELIANCE_NS:5m', { kind: 'kline', openTime: 1000, open: 1, high: 3, low: 0.5, close: 2, volume: 70, lastTradeId: 42, closed: false }],
    ['t:RELIANCE_NS', { kind: 'trade', time: 1500, price: 2.5, qty: 7, lastTradeId: 43 }],
  ]);
  assertEquals(p.refused?.({ e: 'the broker does not stream this market', topic: 'k:X_NS:1m' }), { bad: 'k:X_NS:1m', batch: ['k:X_NS:1m'] });
  assertEquals(p.refused?.({ e: 'sign in', code: 'auth' }), null);
  assertEquals(p.heartbeat, { op: 'ping' });
  assert(p.quiet);
  // The session goes as the first message, read when the socket opens.
  setIndexAuth({ 'x-tradoor-owner': 'a-browser-of-its-own' });
  assertEquals(p.open, []);
  setIndexAuth({ 'x-tradoor-session': 'abc' });
  assertEquals(p.open, [{ op: 'auth', session: 'abc' }]);
  setIndexAuth({});
});

/** A connection and a poller that record what they were given. */
function fakes() {
  const conn = { listener: null as StreamListener | null, topic: '', removed: false };
  const poll = { listener: null as StreamListener | null, adds: 0, removed: 0 };
  const c: ConnectionLike = {
    add(topic, listener) {
      conn.topic = topic;
      conn.listener = listener;
      return () => void (conn.removed = true);
    },
  };
  const p: PollerLike = {
    add(_id, _res, listener) {
      poll.adds += 1;
      poll.listener = listener;
      return () => void (poll.removed += 1);
    },
  };
  return { conn, poll, c, p };
}

const kline = (close: number, id: number): StreamMsg => ({ kind: 'kline', openTime: 0, open: 1, high: 2, low: 0.5, close, volume: 1, lastTradeId: id, closed: false });

test('the poller fills in while the socket says nothing or is down', () => {
  const time = new FakeTime(1_800_000_000_000);
  try {
    const { conn, poll, c, p } = fakes();
    const got: StreamMsg[] = [];
    const states: SocketState[] = [];
    const off = liveOrPoll({ kind: 'kline', symbol: 'RELIANCE_NS', interval: '1m' }, { message: (m) => got.push(m), state: (s) => states.push(s) }, c, p);
    assertEquals(conn.topic, 'k:RELIANCE_NS:1m');
    conn.listener!.state('live', false);
    // Silent for the fallback time: the poller starts, its bars ranked by the clock.
    time.tick(FALLBACK_MS);
    assertEquals(poll.adds, 1);
    poll.listener!.message(kline(5, 0));
    assertEquals((got[0] as { lastTradeId: number }).lastTradeId, pollId(Date.now()));
    // A live message: the poller stops, live messages pass as they are.
    conn.listener!.message(kline(6, 99));
    assertEquals(poll.removed, 1);
    assertEquals(got.at(-1), kline(6, 99));
    // The socket drops: polled again at once.
    conn.listener!.state('retrying', false);
    assertEquals(poll.adds, 2);
    off();
    assert(conn.removed);
    assertEquals(poll.removed, 2);
    assert(states.includes('live'));
  } finally {
    time.restore();
  }
});

test('a trade topic reports no state and polls nothing', () => {
  const time = new FakeTime(0);
  try {
    const { conn, poll, c, p } = fakes();
    const states: SocketState[] = [];
    liveOrPoll({ kind: 'trades', symbol: 'RELIANCE_NS' }, { message: () => {}, state: (s) => states.push(s) }, c, p);
    conn.listener!.state('retrying', false);
    time.tick(FALLBACK_MS * 2);
    assertEquals(poll.adds, 0);
    assertEquals(states, []);
  } finally {
    time.restore();
  }
});

class FakeSocket {
  static opened: FakeSocket[] = [];
  readyState = 1;
  readonly sent: string[] = [];
  onopen: (() => void) | null = null;
  onmessage: ((e: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  onerror: (() => void) | null = null;
  constructor(readonly url: string) {
    FakeSocket.opened.push(this);
    queueMicrotask(() => this.onopen?.());
  }
  send(data: string): void {
    this.sent.push(data);
  }
  close(): void {
    if (this.readyState === 3) return;
    this.readyState = 3;
    this.onclose?.();
  }
}

const settle = async () => {
  for (let i = 0; i < 10; i++) await new Promise((r) => setTimeout(r, 0));
};

test('the hub routes NSE markets to the live socket when signed in and the server has a feed', async () => {
  (globalThis as unknown as { WebSocket: unknown }).WebSocket = FakeSocket;
  const asked: string[] = [];
  const realFetch = globalThis.fetch;
  globalThis.fetch = ((url: string) => {
    asked.push(String(url));
    return Promise.resolve(new Response('{}', { status: 200 }));
  }) as typeof fetch;
  try {
    // Signed in, the feed there: a socket, the session first, then the subscription.
    FakeSocket.opened = [];
    setIndexAuth({ 'x-tradoor-session': 'tok' });
    setBrokerLive(true);
    const seen: StreamMsg[] = [];
    const listener: StreamListener = { message: (m) => seen.push(m), state: () => {} };
    const hub = new StreamHub();
    const off = hub.subscribe('index', { kind: 'kline', symbol: 'RELIANCE_NS', interval: '5m' }, listener);
    const offT = hub.subscribe('index', { kind: 'trades', symbol: 'RELIANCE_NS' }, listener);
    await settle();
    assertEquals(FakeSocket.opened.length, 1);
    const s = FakeSocket.opened[0]!;
    assertEquals(JSON.parse(s.sent[0]!), { op: 'auth', session: 'tok' });
    assertEquals(s.sent.slice(1).flatMap((f) => JSON.parse(f).topics).sort(), ['k:RELIANCE_NS:5m', 't:RELIANCE_NS']);
    s.onmessage?.({ data: JSON.stringify({ k: { s: 'RELIANCE_NS', i: '5m', t: 1, o: 1, h: 1, l: 1, c: 1, v: 1, n: 7, x: false } }) });
    assertEquals(seen.length, 1);
    off();
    offT();
    // A stock on BSE, and a weekly bar: the poller as before, no socket.
    hub.subscribe('index', { kind: 'kline', symbol: 'RELIANCE_BO', interval: '5m' }, listener)();
    hub.subscribe('index', { kind: 'kline', symbol: 'RELIANCE_NS', interval: '1w' }, listener)();
    // Signed out: the poller.
    setIndexAuth({ 'x-tradoor-owner': 'a-browser-of-its-own' });
    asked.length = 0;
    const offOut = new StreamHub().subscribe('index', { kind: 'kline', symbol: 'TCS_NS', interval: '1m' }, listener);
    await settle();
    assert(asked.some((u) => u.startsWith('/api/index/latest') && u.includes('TCS_NS')), asked.join(' '));
    offOut();
    // Signed in, but no broker feed on the server: the poller.
    setIndexAuth({ 'x-tradoor-session': 'tok' });
    setBrokerLive(false);
    FakeSocket.opened = [];
    asked.length = 0;
    const offNo = new StreamHub().subscribe('index', { kind: 'kline', symbol: 'INFY_NS', interval: '1m' }, listener);
    await settle();
    assertEquals(FakeSocket.opened.length, 0);
    assert(asked.some((u) => u.includes('INFY_NS')), asked.join(' '));
    offNo();
  } finally {
    globalThis.fetch = realFetch;
    setIndexAuth({});
    setBrokerLive(null);
  }
});
