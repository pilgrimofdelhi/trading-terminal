/**
 * The stops the reader plans for what they hold, by stock: a plan drawn on the
 * chart, never an order. The owner's are kept on the server (`/api/stops`,
 * bins/server tradebook/stops.rs, which brings each through the splits since it
 * was set); for anyone else, or signed out, in this browser.
 *
 * A stop may have a price alert with it (lib/alerts, the server's own): moved
 * with it, deleted with it.
 */
import { createSignal } from 'solid-js';
import { authHeaders } from './owner';
import { readJson, writePref } from './prefs';
import type { Isins } from './trade-marks';

export interface PlannedStop {
  /** As set, on day `on` (`YYYY-MM-DD`). */
  price: number;
  on: string;
  /** `price`, `10%` under the average, `50-day`. */
  how: string;
  symbol: string;
  isin: string;
  alert: number | null;
  /** After the splits and bonuses since. */
  now: number;
  /** A rights issue or demerger has moved the price since: worth another look. */
  moved: boolean;
}

const PREF = 'my-stops';
const [kept, setKept] = createSignal<{ where: 'loading' | 'server' | 'browser' | 'unknown'; stops: Record<string, PlannedStop> }>({ where: 'loading', stops: {} });
export { kept as stopsKept };

/** One stock by one name on either exchange, whatever ISIN a split gives it: its company in the ISIN, else its market. */
export function stopKey(market: string, isins: Isins): string {
  const isin = isins.of.get(market) ?? '';
  return isin.startsWith('INE') ? isin.slice(0, 9) : isin || market;
}

export function readStops(raw: unknown): Record<string, PlannedStop> {
  const out: Record<string, PlannedStop> = {};
  if (!raw || typeof raw !== 'object') return out;
  for (const [key, v] of Object.entries(raw as Record<string, Partial<PlannedStop> | null>)) {
    const price = Number(v?.price);
    if (!v || !(price > 0)) continue;
    const text = (s: unknown) => (typeof s === 'string' ? s : '');
    out[key] = { price, on: text(v.on), how: text(v.how), symbol: text(v.symbol), isin: text(v.isin), alert: typeof v.alert === 'number' ? v.alert : null, now: Number(v.now) > 0 ? Number(v.now) : price, moved: v.moved === true };
  }
  return out;
}

const mine = () => readStops(readJson(PREF));

async function ask(method: 'GET' | 'PUT' | 'DELETE', key?: string, body?: unknown): Promise<{ status: number; stops: Record<string, PlannedStop> | null; error: string }> {
  try {
    const res = await fetch(`/api/stops${key === undefined ? '' : `/${encodeURIComponent(key)}`}`, { method, headers: { ...authHeaders(), ...(body ? { 'content-type': 'application/json' } : {}) }, ...(body ? { body: JSON.stringify(body) } : {}) });
    const got = (await res.json().catch(() => null)) as { stops?: unknown; error?: string } | null;
    return { status: res.status, stops: res.ok && got?.stops ? readStops(got.stops) : null, error: got?.error ?? `the server answered ${res.status}` };
  } catch {
    return { status: 0, stops: null, error: 'the server did not answer' };
  }
}

let loading: Promise<void> | null = null;
let asked = 0;
/** Asked for once; again after a failure, and with a chart opened later: a split's ex-date may have come. */
export function loadStops(): Promise<void> {
  if (kept().where === 'browser' || (kept().where === 'server' && Date.now() - asked < 300_000)) return Promise.resolve();
  return (loading ??= ask('GET')
    .then((got) => {
      if (got.stops) asked = (setKept({ where: 'server', stops: got.stops }), Date.now());
      // Those it has stand while the server is away.
      else if (kept().where === 'server') return;
      // Not the owner, signed out, or a server from before stops: this browser keeps them.
      else setKept([200, 401, 403, 404, 405].includes(got.status) ? { where: 'browser', stops: mine() } : { where: 'unknown', stops: {} });
    })
    .finally(() => (loading = null)));
}

/** Today in India. */
const today = () => new Date(Date.now() + 19_800_000).toISOString().slice(0, 10);

/** A stop kept, or forgotten (null); why not, if not. `was`: the stop it is put in the place of, as shown; `atPrice`: the stock's price beside it. */
export async function keepStop(key: string, stop: (Omit<PlannedStop, 'on' | 'now' | 'moved'> & { was?: number; atPrice?: number }) | null): Promise<string | null> {
  await loadStops();
  if (kept().where === 'unknown') return 'your stops could not be read from the server';
  if (kept().where === 'server') {
    const got = await ask(stop ? 'PUT' : 'DELETE', key, stop ?? undefined);
    if (!got.stops) return got.error;
    setKept({ where: 'server', stops: got.stops });
    return null;
  }
  const { [key]: _, ...rest } = kept().stops;
  const next = stop ? { ...rest, [key]: { price: stop.price, how: stop.how, symbol: stop.symbol, isin: stop.isin, alert: stop.alert, on: today(), now: stop.price, moved: false } } : rest;
  writePref(PREF, JSON.stringify(next));
  setKept({ where: 'browser', stops: next });
  return null;
}

/**
 * The stop planned for a stock, if any: not one from before the position it was for was begun (`since`), which was for
 * shares sold since.
 */
export function plannedStop(key: string, since: string | null = null): PlannedStop | null {
  const s = kept().stops[key];
  return s && !(since && s.on && s.on < since) ? s : null;
}
