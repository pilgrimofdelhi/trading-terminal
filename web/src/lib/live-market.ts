/**
 * The market's daily figures as the page reads them: breadth, screens, sectors,
 * stock health and the market regime. For the owner, while NSE trades, the
 * server works them out from Dhan's live prices about once a minute (`live=1`);
 * for anyone else, or when there is no live answer, they are the last close's.
 *
 * One module for all of them: a feed per address, shared by every panel that
 * shows it, asked once however many do. One clock for the page paces them:
 * each minute while the session is open and the page on screen, otherwise
 * every ten minutes. While the server is only starting, its short status is
 * asked every ten seconds and the feeds the moment it has a result, so a large
 * answer that is not live yet is not read again and again.
 *
 * What a feed last gave stays until something newer comes: a refresh that
 * fails never empties a panel. Nothing here writes, and no order is sized from
 * it (lib/regime `regimeReport` is the last close's, for that).
 */
import { createEffect, createMemo, createSignal, onCleanup } from 'solid-js';
import type { Live, MarketState, MarketStatus, Provisional } from './eod-note';
import { sessionAt } from './market-clock';
import { authHeaders, session } from './owner';
import { everyVisible } from './visible-poll';

/** How often the page's one clock looks for something due; also the pace of the status while the server starts. */
export const TICK_MS = 10_000;
/** A feed's pace while the session is open, or after a failure with nothing to show. */
export const LIVE_MS = 60_000;
/** Its pace otherwise: a new close, or a special session, shows without a reload. */
export const SLOW_MS = 10 * 60_000;
/** How long after the open the server's `closed` is not taken for a holiday. */
const OPENING_MS = 15 * 60_000;
/** A request with no answer is given up after this, so one that hangs does not stop the feed. */
const TIMEOUT_MS = 60_000;

/** The parts of an answer every feed has. */
export interface Body {
  live?: Live | null;
  provisional?: Provisional | null;
}

/** One address's figures, shared by everything that shows them. */
export interface Feed<T> {
  value(): T | undefined;
  /** Why there is nothing to show, or why the last refresh failed (`value` is then the one before). */
  error(): string | null;
  /** The answer's `live`, null for a close. */
  live(): Live | null;
  provisional(): Provisional | null;
  /** Shown from now until the returned function is called. */
  watch(): () => void;
  /** Asks now. */
  refresh(): Promise<void>;
}

export interface FeedSpec<T> {
  /** The address, without `live`: `/api/breadth?exchange=nse`. */
  url: string;
  exchange: 'nse' | 'bse';
  parse(body: unknown): T;
  /** Asked with this browser's headers whether or not it is signed in (an owner-only address). */
  own?: boolean;
}

export interface Deps {
  fetch: (url: string, init: RequestInit) => Promise<Response>;
  headers: () => Record<string, string>;
  /** Signed in: only then is anything live asked for. */
  signedIn: () => boolean;
  now: () => number;
  /** Runs `run` every `ms` while the page is on screen; returns the stop. */
  every: (run: () => void, ms: number) => () => void;
}

const STATES: readonly MarketState[] = ['live', 'starting', 'closed', 'off', 'token-refused', 'no-session', 'failed'];

/** The server's `/api/market-live` answer checked, or null when it is not one (an older server). */
export function parseStatus(raw: unknown): MarketStatus | null {
  const r = (raw ?? {}) as Record<string, unknown>;
  if (!STATES.includes(r.state as MarketState)) return null;
  const num = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? v : null);
  return { state: r.state as MarketState, at: num(r.at), next: num(r.next), message: typeof r.message === 'string' && r.message ? r.message : null };
}

/** `live` of an answer, or null for anything that is not one. */
export function parseLive(raw: unknown): Live | null {
  const l = raw as Partial<Live> | null | undefined;
  if (!l || typeof l !== 'object' || typeof l.at !== 'number' || typeof l.day !== 'number') return null;
  return { source: String(l.source ?? 'dhan'), day: l.day, at: l.at, open: l.open === true, stocks: typeof l.stocks === 'number' ? l.stocks : 0, early: Array.isArray(l.early) ? l.early.filter((x): x is string => typeof x === 'string') : [], whole: l.whole !== false };
}

export function createLiveMarket(deps: Deps) {
  interface Entry {
    feed: Feed<unknown>;
    watchers: number;
    due(now: number): boolean;
    ask(): Promise<void>;
  }
  const feeds = new Map<string, Entry>();
  /** This page's clock, as its last look: what a note says of an answer's age. */
  const [clock, setClock] = createSignal(deps.now());
  /** The server said this account is not its owner: nothing live is asked again (signing in loads the page anew). */
  let refused = false;
  let stop: (() => void) | null = null;

  const wantsLive = () => deps.signedIn() && !refused;
  const clockOpen = (at: number) => sessionAt(at).state === 'open';

  // ------------------------------------------------------------ why there is none: one answer an exchange
  const makeStatus = (exchange: 'nse' | 'bse') => {
    const [value, setValue] = createSignal<MarketStatus | null>(null);
    let at = -Infinity;
    let busy: Promise<void> | null = null;
    const ask = (): Promise<void> => {
      if (busy) return busy;
      at = deps.now();
      busy = (async () => {
        try {
          const res = await deps.fetch(`/api/market-live?exchange=${exchange}`, { headers: deps.headers(), signal: AbortSignal.timeout(TIMEOUT_MS) });
          if (res.status === 401 || res.status === 403) {
            refused = true;
            setValue(null);
          } else setValue(res.ok ? parseStatus(await res.json()) : null);
        } catch {
          setValue(null);
        } finally {
          busy = null;
        }
      })();
      return busy;
    };
    return { value, setValue, ask, askedAt: () => at };
  };
  const statuses = { nse: makeStatus('nse'), bse: makeStatus('bse') };

  function make<T>(spec: FeedSpec<T>): Entry {
    const [got, setGot] = createSignal<{ value: T; live: Live | null; provisional: Provisional | null } | undefined>(undefined);
    const [error, setError] = createSignal<string | null>(null);
    const status = statuses[spec.exchange];
    let askedAt = -Infinity;
    let denied = false;
    let busy: Promise<void> | null = null;

    const pace = (now: number): number => {
      if (denied) return Infinity;
      if (error() && !got()) return LIVE_MS;
      if (!wantsLive()) return SLOW_MS;
      const live = got()?.live;
      // The day's last figures, after the close, wait for its official ones; the next day's open brings live ones again.
      // Right after the close they are still to come: what shows is the session's last reading.
      if (live) return live.open || !live.whole || clockOpen(now) ? LIVE_MS : SLOW_MS;
      const s = status.value();
      if (s?.state === 'live' || s?.state === 'starting') return LIVE_MS;
      // Dhan not set up: nothing to wait for.
      if (s?.state === 'off') return SLOW_MS;
      // `closed`, said while this page's clock has the market open: a holiday the page does not know. Said before the open: old.
      // So is one said in the first minutes: the server's clock may be behind this one.
      if (s?.state === 'closed' && clockOpen(status.askedAt()) && clockOpen(status.askedAt() - OPENING_MS)) return SLOW_MS;
      return clockOpen(now) ? LIVE_MS : SLOW_MS;
    };

    const ask = (): Promise<void> => {
      if (busy) return busy;
      askedAt = deps.now();
      const live = wantsLive();
      busy = (async () => {
        try {
          const url = live ? `${spec.url}${spec.url.includes('?') ? '&' : '?'}live=1` : spec.url;
          const res = await deps.fetch(url, { cache: 'no-cache', signal: AbortSignal.timeout(TIMEOUT_MS), ...(live || spec.own ? { headers: deps.headers() } : {}) });
          if (spec.own && (res.status === 401 || res.status === 403)) {
            denied = true;
            setGot(undefined);
            setError('denied');
            return;
          }
          const body = (await res.json().catch(() => null)) as (Body & { error?: string }) | null;
          if (!res.ok || !body) throw new Error(body?.error || `the server answered ${res.status}`);
          const now = parseLive(body.live);
          setGot({ value: spec.parse(body), live: now, provisional: body.provisional ?? null });
          setError(null);
          if (live && !now) {
            // No live answer: why, once for all the feeds that ask in the same moment.
            if (deps.now() - status.askedAt() >= TICK_MS / 2) await status.ask();
          } else if (now) status.setValue({ state: 'live', at: now.at, next: null, message: null });
        } catch (e) {
          setError(e instanceof TypeError || (e as Error)?.name === 'TimeoutError' ? 'the server could not be reached' : String((e as Error)?.message ?? e));
        } finally {
          busy = null;
        }
      })();
      return busy;
    };

    const entry: Entry = {
      watchers: 0,
      due: (now) => now - askedAt >= pace(now) - 500,
      ask,
      feed: {
        value: () => got()?.value,
        error,
        live: () => got()?.live ?? null,
        provisional: () => got()?.provisional ?? null,
        refresh: () => {
          denied = false;
          // The reader asks: an account refused while the server was only starting is asked for again.
          refused = false;
          return ask();
        },
        watch() {
          entry.watchers += 1;
          setClock(deps.now());
          if (entry.due(deps.now())) void ask();
          stop ??= deps.every(tick, TICK_MS);
          let left = false;
          return () => {
            if (left) return;
            left = true;
            entry.watchers -= 1;
            if (![...feeds.values()].some((e) => e.watchers)) {
              stop?.();
              stop = null;
            }
          };
        },
      },
    };
    return entry;
  }

  /** The page's one look: the status while the server starts, then whatever is due. */
  function tick(): void {
    const now = deps.now();
    setClock(now);
    for (const [url, entry] of feeds) if (entry.watchers && entry.due(now)) void feeds.get(url)!.ask();
    if (!wantsLive()) return;
    for (const exchange of ['nse', 'bse'] as const) {
      const s = statuses[exchange];
      const here = [...feeds].filter(([url, e]) => e.watchers && exchangeOf(url) === exchange).map(([, e]) => e);
      if (!here.length || s.value()?.state !== 'starting') continue;
      void s.ask().then(() => {
        // It has a result now (after the close it says `closed`): every panel's at once.
        if (s.value()?.state === 'live' || s.value()?.state === 'closed') for (const e of here) if (e.watchers && !e.feed.live()) void e.ask();
      });
    }
  }
  const exchangeOf = (url: string) => (/[?&]exchange=bse\b/.test(url) ? 'bse' : 'nse');

  return {
    feed<T>(spec: FeedSpec<T>): Feed<T> {
      let entry = feeds.get(spec.url);
      if (!entry) feeds.set(spec.url, (entry = make(spec) as Entry));
      return entry.feed as Feed<T>;
    },
    /** Why there are no live figures; null before it was asked, and for anyone but the owner. */
    status: (exchange: 'nse' | 'bse') => statuses[exchange].value(),
    clock,
  };
}

/** The page's own. */
export const market = createLiveMarket({
  fetch: (url, init) => fetch(url, init),
  headers: authHeaders,
  signedIn: () => session() !== null,
  now: Date.now,
  every: (run, ms) => everyVisible(run, ms),
});

/** A feed for a component, watched while it is there; null for none. Another feed is taken up when `pick` changes. */
export function useFeed<T>(pick: () => Feed<T> | null) {
  const feed = createMemo(pick);
  createEffect(() => {
    const f = feed();
    if (f) onCleanup(f.watch());
  });
  return {
    value: () => feed()?.value(),
    error: () => feed()?.error() ?? null,
    /** Why there is nothing to show; null while something is. */
    failed: () => (feed()?.value() === undefined ? (feed()?.error() ?? null) : null),
    live: () => feed()?.live() ?? null,
    provisional: () => feed()?.provisional() ?? null,
    refresh: () => void feed()?.refresh(),
  };
}
export type UsedFeed<T> = ReturnType<typeof useFeed<T>>;
