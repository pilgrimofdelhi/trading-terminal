/**
 * Stonky's own live stream: NSE stocks' and indices' klines and trades from the
 * broker feed the server holds (bins/server live_ws.rs; the wire format is
 * docs/phase-a/live-wire.md). Signed-in accounts only: the broker's data is
 * not for redistribution.
 *
 * `stonkyLive()` is a `Protocol` for the engine's `Connection`; `nseLive()` is
 * what `StreamHub` routes an `index` market ending `_NS` or `_NSEI` through:
 * the live socket when the server has a broker feed and this browser is signed
 * in, the `/api/index/latest` poller otherwise, and the poller again whenever
 * the socket is down or says nothing for a while.
 */
import { indexAuth } from '../../engine/index-auth';
import type { SocketState, StreamListener, StreamMsg, StreamSpec } from '../../engine/streams';
import { chunks, num, type Json, type Protocol } from '../kit';

/** An index market the live stream may carry: NSE's stocks and indices, and the broker's BSE indices and index futures (bins/server `intraday::serves`). */
export const isNseLive = (symbol: string): boolean => /_NS$|_NSEI$|_BSEI$|^SENSEX$|^BANKEX$/.test(symbol);

/** Minutes in a length the server folds (1m to 1d), or 0. */
function minutes(interval: string): number {
  const m = /^(\d+)([mhd])$/.exec(interval);
  if (!m) return 0;
  const n = Number(m[1]) * (m[2] === 'm' ? 1 : m[2] === 'h' ? 60 : 1440);
  return n >= 1 && n <= 1440 ? n : 0;
}

/** The topic for a spec: `k:{SYM}:{iv}` or `t:{SYM}`; '' for what is not streamed. */
export function liveTopic(spec: StreamSpec): string {
  if (!isNseLive(spec.symbol)) return '';
  if (spec.kind === 'kline') return minutes(spec.interval) > 0 ? `k:${spec.symbol}:${spec.interval}` : '';
  if (spec.kind === 'trades') return `t:${spec.symbol}`;
  return '';
}

/** `ws(s)://{this site}/api/live/ws`; '' where there is no page (tests). */
export function liveUrl(): string {
  const loc = (globalThis as { location?: Location }).location;
  if (!loc?.host) return '';
  return `${loc.protocol === 'https:' ? 'wss:' : 'ws:'}//${loc.host}/api/live/ws`;
}

/** The signed-in browser's session token, as the page gave it (index-auth). */
const sessionToken = (): string | undefined => indexAuth()['x-tradoor-session'];

export function stonkyLive(url = liveUrl()): Protocol {
  return {
    urls: [url],
    topic: (spec) => liveTopic(spec),
    frames: (op, topics) => chunks(topics, 100).map((t) => ({ op: op === 'subscribe' ? 'sub' : 'unsub', topics: t })),
    read(m: Json, emit: (topic: string, msg: StreamMsg) => void) {
      const k = m.k as Json | undefined;
      if (k && typeof k === 'object') {
        emit(`k:${k.s}:${k.i}`, { kind: 'kline', openTime: num(k.t), open: num(k.o), high: num(k.h), low: num(k.l), close: num(k.c), volume: num(k.v), lastTradeId: num(k.n), closed: k.x === true });
        return;
      }
      const t = m.t as Json | undefined;
      if (t && typeof t === 'object') emit(`t:${t.s}`, { kind: 'trade', time: num(t.T), price: num(t.p), qty: num(t.q), lastTradeId: num(t.n) });
    },
    // One refused topic at a time: it is dropped, and never asked for again on this socket.
    refused: (m) => (typeof m.e === 'string' && typeof m.topic === 'string' ? { bad: m.topic, batch: [m.topic] } : null),
    heartbeat: { op: 'ping' },
    // Read when the socket opens, so a sign-in since is used.
    get open() {
      const session = sessionToken();
      return session ? [{ op: 'auth', session }] : [];
    },
    // A market may trade nothing for minutes, and nothing at all at night: any frame, a pong included, is proof enough.
    quiet: true,
  };
}

/** A kline id for a polled bar, on the server's scale (seconds × 2^20): a live one later outranks it. */
export const pollId = (ms: number): number => Math.floor(ms / 1000) * 1_048_576;

/** A live message must arrive this soon after subscribing, or the poller fills in. */
export const FALLBACK_MS = 10_000;

export interface PollerLike {
  add(id: string, resolution: string, listener: StreamListener): () => void;
}

export interface ConnectionLike {
  add(topic: string, listener: StreamListener, quiet?: boolean): () => void;
}

/**
 * A spec on the live socket, with the poller filling in for a kline while the
 * socket is not live or has said nothing for it. Only a kline reports state:
 * a trade topic rides alongside one and has no poller of its own.
 */
export function liveOrPoll(spec: StreamSpec, listener: StreamListener, conn: ConnectionLike, poller: PollerLike | null): () => void {
  const topic = liveTopic(spec);
  const kline = spec.kind === 'kline';
  let pollOff: (() => void) | null = null;
  let heard = false;
  let gone = false;
  let connState: SocketState = 'connecting';
  const startPoll = () => {
    if (gone || pollOff || !poller || spec.kind !== 'kline') return;
    pollOff = poller.add(spec.symbol, spec.interval, {
      message: (m) => {
        if (m.kind === 'kline') listener.message({ ...m, lastTradeId: pollId(Date.now()) });
      },
      state: (s, relayed) => listener.state(s, relayed),
    });
  };
  const stopPoll = () => {
    pollOff?.();
    pollOff = null;
    if (kline) listener.state(connState, false);
  };
  let timer: ReturnType<typeof setTimeout> | undefined = setTimeout(() => {
    if (!heard) startPoll();
  }, FALLBACK_MS);
  const off = conn.add(
    topic,
    {
      message: (m) => {
        heard = true;
        clearTimeout(timer);
        if (pollOff) stopPoll();
        listener.message(m);
      },
      state: (s, relayed) => {
        connState = s;
        if (!kline) return;
        if (s === 'retrying' || s === 'stalled') {
          heard = false;
          startPoll();
        }
        if (!pollOff) listener.state(s, relayed);
      },
    },
    true,
  );
  return () => {
    gone = true;
    clearTimeout(timer);
    timer = undefined;
    off();
    pollOff?.();
    pollOff = null;
  };
}

let status: { at: number; live: Promise<boolean> } | null = null;
const STATUS_MS = 5 * 60_000;

/** Whether the server has a broker with a live feed (`/api/broker/status`), asked every five minutes at most. */
export function brokerLive(now = Date.now()): Promise<boolean> {
  if (!status || now - status.at > STATUS_MS) {
    const live = fetch('/api/broker/status')
      .then((r) => (r.ok ? (r.json() as Promise<{ brokers?: { configured?: boolean; caps?: { liveTicks?: boolean } }[] }>) : null))
      .then((b) => (b?.brokers ?? []).some((x) => x.configured === true && x.caps?.liveTicks === true))
      .catch(() => false);
    status = { at: now, live };
  }
  return status.live;
}

/** Tests: the answer `brokerLive` gives, or null to ask again. */
export function setBrokerLive(live: boolean | null): void {
  status = live === null ? null : { at: Date.now(), live: Promise.resolve(live) };
}

/**
 * An NSE market's stream: live where it can be (signed in, the server has a
 * broker feed, a length the server folds), else the poller as before.
 */
export function nseLive(spec: StreamSpec, listener: StreamListener, poller: PollerLike, connection: () => ConnectionLike): () => void {
  const fallback = (): (() => void) => {
    if (spec.kind === 'kline') return poller.add(spec.symbol, spec.interval, listener);
    // Nothing to poll a trade from: quiet, and the kline beside it reports the state.
    return () => {};
  };
  if (liveTopic(spec) === '' || !sessionToken()) return fallback();
  let off: (() => void) | null = null;
  let dropped = false;
  if (spec.kind === 'kline') listener.state('connecting', false);
  void brokerLive().then((live) => {
    if (dropped) return;
    off = live ? liveOrPoll(spec, listener, connection(), poller) : fallback();
  });
  return () => {
    dropped = true;
    off?.();
  };
}
