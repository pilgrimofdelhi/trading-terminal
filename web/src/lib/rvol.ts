/**
 * Time-of-day relative volume of NSE stocks, live (bins/server rvol.rs,
 * `GET /api/rvol?markets=`): today's volume so far against the average of the
 * last 20 sessions at the same time of day. The trading rulebook enters only
 * at 2× or more.
 *
 * One poller for the page: views say which markets they show (`watchRvol`),
 * and while NSE's market is open it asks the server for all of them every
 * 30 s, at most 200 a request. Outside the session it asks nothing, and views
 * keep their end-of-day figure. The server answers a signed-in account only:
 * once it refuses, the poller rests until the page loads again (signing in
 * reloads it).
 */
import type { Fact } from './stock-info';
import { sessionAt } from './market-clock';

/** The rulebook's entry threshold. */
export const RVOL_ENTRY = 2;
export const REFRESH_MS = 30_000;
/** The most markets the server takes in one request. */
export const BATCH = 200;

export interface RvolRow {
  rvol: number;
  cumVol: number;
  expected: number;
  /** The five-minute slot of the session, 0 = 09:15. */
  slot: number;
  /** Sessions averaged. */
  days: number;
}

export interface RvolReading extends RvolRow {
  /** When the server worked it out, epoch ms. */
  asOf: number;
}

export interface RvolAnswer {
  asOf: number;
  rows: Map<string, RvolRow | null>;
  reasons: Map<string, string>;
}

const num = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null);

/** The server's answer; a row that is not a reading is `null`. */
export function parseRvol(body: unknown): RvolAnswer {
  const b = (body ?? {}) as { asOf?: unknown; rows?: unknown; reasons?: unknown };
  const rows = new Map<string, RvolRow | null>();
  const reasons = new Map<string, string>();
  for (const [m, v] of Object.entries(b.rows && typeof b.rows === 'object' ? (b.rows as Record<string, unknown>) : {})) {
    const r = (v ?? {}) as Record<string, unknown>;
    const [rvol, cumVol, expected, slot, days] = [num(r.rvol), num(r.cumVol), num(r.expected), num(r.slot), num(r.days)];
    rows.set(m, rvol !== null && cumVol !== null && expected !== null && slot !== null && days !== null ? { rvol, cumVol, expected, slot, days } : null);
  }
  for (const [m, v] of Object.entries(b.reasons && typeof b.reasons === 'object' ? (b.reasons as Record<string, unknown>) : {})) {
    if (typeof v === 'string') reasons.set(m, v);
  }
  return { asOf: num(b.asOf) ?? 0, rows, reasons };
}

/** Whether a market is one the server reads: an NSE stock. */
export const rvolMarket = (market: string): boolean => market.startsWith('index:') && market.endsWith('_NS');

/** Whether live readings are wanted now: NSE's normal market is open. */
export const liveHours = (now: number): boolean => sessionAt(now).state === 'open';

/** Markets in requests of at most `size`. */
export function batches(markets: readonly string[], size = BATCH): string[][] {
  const out: string[][] = [];
  for (let i = 0; i < markets.length; i += size) out.push(markets.slice(i, i + size));
  return out;
}

/** `2.3×` */
export const rvolText = (x: number): string => `${x >= 10 ? Math.round(x) : x.toFixed(1)}×`;

/**
 * The info box's live line: `2.3× @10:05`, toned up and marked (`rv-hot`) from
 * the rulebook's 2×.
 */
export function liveRvolFact(r: RvolReading): Fact {
  const at = sessionAt(r.asOf).ist;
  const hot = r.rvol >= RVOL_ENTRY;
  const vol = (v: number) => Math.round(v).toLocaleString('en-IN');
  return {
    label: 'RVol',
    value: `${rvolText(r.rvol)} @${at}`,
    tip: `Today’s volume so far, compared with the average for this time of day over the last ${r.days === 20 ? '20' : `${r.days} (of 20)`} sessions: ${vol(r.cumVol)} traded by ${at}, against a usual ${vol(r.expected)}. Your trading rules look for 2× or more before an entry.`,
    tone: hot ? 'up' : undefined,
    cls: hot ? 'rv-hot' : 'rv-live',
  };
}

/** The box's facts with the live line in place of the end-of-day RVol (or added, when the day's is not known). */
export function withLiveRvol(facts: readonly Fact[], live: RvolReading | null | undefined): Fact[] {
  if (!live) return [...facts];
  const line = liveRvolFact(live);
  const at = facts.findIndex((f) => f.label === 'RVol');
  if (at < 0) return [...facts, line];
  return facts.map((f, i) => (i === at ? line : f));
}

export interface PollerDeps {
  fetch: (url: string, init: RequestInit) => Promise<Response>;
  headers: () => Record<string, string>;
  now: () => number;
  setTimeout: (f: () => void, ms: number) => unknown;
  clearTimeout: (t: unknown) => void;
}

type Listener = (r: RvolReading | null) => void;

/** The page's poller (see the module docs); `deps` for tests. */
export function createRvolPoller(deps: PollerDeps) {
  const wanted = new Map<string, Set<Listener>>();
  const cache = new Map<string, { at: number; reading: RvolReading | null }>();
  let timer: unknown = null;
  let busy = false;
  let refused = false;

  const tell = (m: string) => {
    const r = cache.get(m)?.reading ?? null;
    for (const l of wanted.get(m) ?? []) l(r);
  };

  /** Asks for every wanted market now; returns when the answers are in. */
  async function poll(): Promise<void> {
    if (busy || refused) return;
    const now = deps.now();
    if (!liveHours(now)) {
      // The session is over: readings of it say nothing live any more.
      for (const m of cache.keys()) {
        cache.delete(m);
        tell(m);
      }
      return;
    }
    const markets = [...wanted.keys()];
    if (!markets.length) return;
    busy = true;
    try {
      for (const part of batches(markets)) {
        const res = await deps.fetch(`/api/rvol?markets=${part.map(encodeURIComponent).join(',')}`, { headers: deps.headers() });
        if (res.status === 401 || res.status === 403) {
          refused = true;
          return;
        }
        if (!res.ok) continue;
        const answer = parseRvol(await res.json());
        for (const m of part) {
          const row = answer.rows.get(m) ?? null;
          cache.set(m, { at: deps.now(), reading: row ? { ...row, asOf: answer.asOf } : null });
          tell(m);
        }
      }
    } catch {
      // Offline for now: the next round tries again.
    } finally {
      busy = false;
    }
  }

  function schedule(ms: number): void {
    if (timer !== null) deps.clearTimeout(timer);
    timer = null;
    if (!wanted.size || refused) return;
    timer = deps.setTimeout(() => {
      timer = null;
      void poll().finally(() => schedule(REFRESH_MS));
    }, ms);
  }

  return {
    /** Readings of `market` to `listener` until the returned function is called: the cached one now, then each fresh one. */
    watch(market: string, listener: Listener): () => void {
      if (!rvolMarket(market)) {
        listener(null);
        return () => {};
      }
      const set = wanted.get(market) ?? new Set<Listener>();
      const isNew = !wanted.has(market);
      set.add(listener);
      wanted.set(market, set);
      const got = cache.get(market);
      listener(got && deps.now() - got.at < REFRESH_MS && liveHours(deps.now()) ? got.reading : null);
      // A market not asked for yet is asked for soon, with any others added at the same time.
      if (isNew && !(got && deps.now() - got.at < REFRESH_MS)) schedule(50);
      else if (timer === null) schedule(REFRESH_MS);
      return () => {
        set.delete(listener);
        if (!set.size) wanted.delete(market);
        if (!wanted.size) schedule(0);
      };
    },
    poll,
    /** Markets watched now. */
    watched: () => [...wanted.keys()],
  };
}

let page: ReturnType<typeof createRvolPoller> | null = null;

/**
 * Live readings of `market` for a view, on the page's poller; call the result
 * when it no longer shows them. `headers`: the signed-in browser's (lib/owner
 * `authHeaders`), read at each request.
 */
export function watchRvol(market: string, listener: Listener, headers: () => Record<string, string>): () => void {
  page ??= createRvolPoller({
    fetch: (url, init) => fetch(url, init),
    headers,
    now: Date.now,
    setTimeout: (f, ms) => setTimeout(f, ms),
    clearTimeout: (t) => clearTimeout(t as ReturnType<typeof setTimeout>),
  });
  return page.watch(market, listener);
}
