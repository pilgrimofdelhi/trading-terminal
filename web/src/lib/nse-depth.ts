/**
 * NSE stocks' order book heatmap: the server's columns of Dhan's 20- and
 * 200-level depth (bins/server depth.rs), a column every 3 s on the live
 * socket's `d:{SYMBOL}` topic, for the server's owner alone. The server
 * samples the book as the page samples a coin's (lib/heatmap `sample`), so a
 * column goes straight to the heatmap's worker as a coin's does. Loaded with
 * the heatmap only.
 */
import { MID, ROWS } from './heatmap';

/** A market whose book the server streams: an NSE stock (`index:RELIANCE_NS`), or an NSE index future (`index:NIFTY_FUT_NSEI`, its front contract's book). */
export const isNseStock = (market: string): boolean => /^index:([A-Z0-9_]+_NS|[A-Z0-9_]+_FUT_NSEI)$/.test(market);

/** An Indian market with no book to draw: BSE's (Dhan's depth feeds carry NSE alone). */
export const noIndianBook = (market: string): boolean => /^index:(SENSEX|BANKEX|[A-Z0-9_]+_BSEI|[A-Z0-9_]+_BO)$/.test(market);

/** A size as the server keeps it (crates/codec heat `quantize`) back in shares. */
export const sizeOf = (q: number): number => (q > 0 ? (2 ** (q / 16) - 1) / 100 : 0);

/** One column, as the heatmap worker's `col` message takes it. */
export interface DepthColumn {
  time: number;
  step: number;
  mid: number;
  base: number;
  sizes: Float32Array;
  bid: number;
  /** The book it came from: `200` or `20` levels a side. */
  levels: string;
}

/** The `d` frame's column: rows from `o`, the rest empty. Null when it is not one. */
export function readColumn(d: unknown): DepthColumn | null {
  if (!d || typeof d !== 'object') return null;
  const f = d as Record<string, unknown>;
  const [time, step, mid, base, o, b] = [f.T, f.step, f.mid, f.base, f.o, f.b].map(Number);
  if (!(time! > 0 && step! > 0 && mid! > 0) || !Number.isInteger(base) || !Array.isArray(f.q)) return null;
  const sizes = new Float32Array(ROWS);
  const from = Math.max(0, Math.min(ROWS, Math.trunc(o!) || 0));
  (f.q as unknown[]).slice(0, ROWS - from).forEach((q, i) => (sizes[from + i] = sizeOf(Number(q) || 0)));
  // How much of the middle row is bids: never more than the row.
  const bid = Math.min(sizeOf(b! || 0), sizes[MID]!);
  return { time: time!, step: step!, mid: mid!, base: base!, sizes, bid, levels: String(f.n ?? '') };
}

type Listener = { column: (c: DepthColumn) => void; refused: (why: string) => void };

/** The live socket's `d:` topics, one socket for every chart's heatmap. */
const listeners = new Map<string, Set<Listener>>();
let socket: WebSocket | null = null;
let retry = 0;
let ping: ReturnType<typeof setInterval> | undefined;
/** This browser's session token (lib/owner `session`), read at each connection. */
let session: () => string | null = () => null;

function url(): string {
  return `${location.protocol === 'https:' ? 'wss:' : 'ws:'}//${location.host}/api/live/ws`;
}

function connect(): void {
  if (socket || listeners.size === 0) return;
  const token = session();
  if (!token) {
    for (const set of listeners.values()) for (const l of set) l.refused('Sign in (Settings → Account) to see NSE’s order book.');
    return;
  }
  const ws = new WebSocket(url());
  socket = ws;
  ws.onopen = () => {
    retry = 0;
    ws.send(JSON.stringify({ op: 'auth', session: token }));
    ws.send(JSON.stringify({ op: 'sub', topics: [...listeners.keys()].map((s) => `d:${s}`) }));
    ping = setInterval(() => ws.readyState === WebSocket.OPEN && ws.send('{"op":"ping"}'), 15_000);
  };
  ws.onmessage = (e) => {
    let m: Record<string, unknown>;
    try {
      m = JSON.parse(String(e.data));
    } catch {
      return;
    }
    const d = m.d as Record<string, unknown> | undefined;
    if (d) {
      const c = readColumn(d);
      if (c) for (const l of listeners.get(String(d.s)) ?? []) l.column(c);
    } else if (typeof m.e === 'string' && typeof m.topic === 'string' && m.topic.startsWith('d:')) {
      for (const l of listeners.get(m.topic.slice(2)) ?? []) l.refused(m.e);
    }
  };
  ws.onclose = () => {
    clearInterval(ping);
    if (socket !== ws) return;
    socket = null;
    if (listeners.size === 0) return;
    retry = Math.min(retry + 1, 6);
    setTimeout(connect, 1000 * 2 ** (retry - 1));
  };
}

/**
 * A stock's columns (`symbol`: `RELIANCE_NS`) while held: one socket for all,
 * opened at the first and closed after the last. `refused` hears why there are
 * none (not signed in, not the owner, no broker). `token`: the session's.
 */
export function holdDepth(symbol: string, column: (c: DepthColumn) => void, refused: (why: string) => void, token: () => string | null): () => void {
  session = token;
  const l: Listener = { column, refused };
  let set = listeners.get(symbol);
  if (!set) {
    listeners.set(symbol, (set = new Set()));
    if (socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify({ op: 'sub', topics: [`d:${symbol}`] }));
  }
  set.add(l);
  connect();
  return () => {
    set!.delete(l);
    if (set!.size > 0) return;
    listeners.delete(symbol);
    if (socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify({ op: 'unsub', topics: [`d:${symbol}`] }));
    if (listeners.size === 0) {
      const ws = socket;
      socket = null;
      clearInterval(ping);
      ws?.close();
    }
  };
}
