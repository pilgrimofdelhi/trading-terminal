/**
 * The stops the reader plans for what they hold, by stock: a plan drawn on the
 * chart, never an order. The owner's are kept on the server (`/api/stops`,
 * bins/server tradebook/stops.rs, which brings each through the splits since it
 * was set); for anyone else, or signed out, in this browser.
 *
 * A stop may have a price alert with it (lib/alerts, the server's own): moved
 * with it, deleted with it. A trailing one (lib/trail) has none: the server looks
 * at each day's close itself. In a browser nothing does.
 */
import { createSignal } from 'solid-js';
import { authHeaders } from './owner';
import { readJson, writePref } from './prefs';
import type { Isins } from './trade-marks';
import { closesOf, oddFall, type TrailRule, walkTrail } from './trail';

export interface PlannedStop {
  /** As set, on day `on` (`YYYY-MM-DD`). */
  price: number;
  on: string;
  /** `price`, `10%` under the average, `50-day`, `trail`. */
  how: string;
  symbol: string;
  isin: string;
  alert: number | null;
  /** After the splits and bonuses since; a trailing one's level for the next close. */
  now: number;
  /** A rights issue or demerger has moved the price since: worth another look. */
  moved: boolean;
  /** Its rule, where it trails, and how it stands. */
  trail?: TrailRule & {
    /** Asleep since `goneOn`: the shares it was for are sold. */
    gone: boolean;
    goneOn: string;
    high: Day | null;
    sold: Day | null;
    /** The last close it was held against. */
    checked: string;
    /** On hold: a price adjusted or unusual that he has not looked at; `asks`, whether it may have been a real fall. */
    odd: { day: string; words: string; asks: boolean } | null;
    /** Why it was not held against a close it should have been. */
    late: string;
    /** Its average and earlier closes are brought down for a demerger, a rights issue or a large dividend: not what he paid. */
    scaled: boolean;
    /** What is uncertain of its average, or was done to its level. */
    note: string;
    /** Something is to be said of it that nothing has taken yet. */
    waits: boolean;
    /** Kept in this browser: the odd days he has settled, what those before them are scaled by. */
    settled?: { day: string; factor: number }[];
  };
  /** When it was put, as the server names it: Undo takes off only what is still that. */
  made?: number;
  /** The last close that is in, against it; none where the server did not say. */
  close?: (Day & { under: boolean }) | null;
}
interface Day {
  day: string;
  price: number;
}

const PREF = 'my-stops';
/** `tells`: whether the server has anywhere to send him a word. */
const [kept, setKept] = createSignal<{ where: 'loading' | 'server' | 'browser' | 'unknown'; stops: Record<string, PlannedStop>; tells?: boolean }>({ where: 'loading', stops: {} });
export { kept as stopsKept };

/** One stock by one name on either exchange, whatever ISIN a split gives it: its company in the ISIN, else its market. */
export function stopKey(market: string, isins: Isins): string {
  const isin = isins.of.get(market) ?? '';
  return isin.startsWith('INE') ? isin.slice(0, 9) : isin || market;
}

const dayOf = (v: unknown): Day | null => {
  const d = v as Partial<Day> | null | undefined;
  return d && typeof d.day === 'string' && Number(d.price) > 0 ? { day: d.day, price: Number(d.price) } : null;
};

export function readStops(raw: unknown): Record<string, PlannedStop> {
  const out: Record<string, PlannedStop> = {};
  if (!raw || typeof raw !== 'object') return out;
  for (const [key, v] of Object.entries(raw as Record<string, Partial<PlannedStop> | null>)) {
    const price = Number(v?.price);
    if (!v || !(price > 0)) continue;
    const text = (s: unknown) => (typeof s === 'string' ? s : '');
    out[key] = { price, on: text(v.on), how: text(v.how), symbol: text(v.symbol), isin: text(v.isin), alert: typeof v.alert === 'number' ? v.alert : null, now: Number(v.now) > 0 ? Number(v.now) : price, moved: v.moved === true };
    const [t, c] = [v.trail, v.close];
    if (t && Number(t.first) > 0 && Number(t.trail) > 0 && Number(t.avg) > 0) {
      const odd = t.odd && typeof t.odd.day === 'string' ? { day: t.odd.day, words: text(t.odd.words), asks: t.odd.asks === true } : null;
      out[key]!.trail = { first: Number(t.first), trail: Number(t.trail), avg: Number(t.avg), since: text(t.since), gone: t.gone === true, goneOn: text(t.goneOn), high: dayOf(t.high), sold: dayOf(t.sold), checked: text(t.checked), odd, scaled: t.scaled === true, late: text(t.late), note: text(t.note), waits: t.waits === true, ...(Array.isArray(t.settled) && { settled: t.settled }) };
    }
    if (typeof v.made === 'number') out[key]!.made = v.made;
    if (dayOf(c)) out[key]!.close = { ...dayOf(c)!, under: c!.under === true };
  }
  return out;
}

const mine = () => readStops(readJson(PREF));

async function ask(method: 'GET' | 'PUT' | 'POST' | 'DELETE', key?: string, body?: unknown): Promise<{ status: number; stops: Record<string, PlannedStop> | null; tells?: boolean; set?: string[]; would?: Record<string, PlannedStop>; error: string }> {
  try {
    const res = await fetch(`/api/stops${key === undefined ? '' : `/${key.split('/').map(encodeURIComponent).join('/')}`}`, { method, headers: { ...authHeaders(), ...(body ? { 'content-type': 'application/json' } : {}) }, ...(body ? { body: JSON.stringify(body) } : {}) });
    const got = (await res.json().catch(() => null)) as { stops?: unknown; would?: unknown; tells?: boolean; set?: string[]; error?: string } | null;
    return { status: res.status, stops: res.ok && got?.stops ? readStops(got.stops) : null, tells: got?.tells, set: got?.set, would: readStops(got?.would), error: got?.error ?? `the server answered ${res.status}` };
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
      if (got.stops) asked = (setKept({ where: 'server', stops: got.stops, tells: got.tells }), Date.now());
      // Those it has stand while the server is away.
      else if (kept().where === 'server') return;
      // Not the owner, signed out, or a server from before stops: this browser keeps them.
      else setKept([200, 401, 403, 404, 405].includes(got.status) ? { where: 'browser', stops: mine() } : { where: 'unknown', stops: {} });
      if (kept().where === 'browser') void walkOwn();
    })
    .finally(() => (loading = null)));
}

/** Today in India. */
const today = () => new Date(Date.now() + 19_800_000).toISOString().slice(0, 10);

/** A stop as it is put: `was`, the one it is put in the place of, as shown; `atPrice`, the stock's price beside it. */
export type StopPut = Pick<PlannedStop, 'price' | 'how' | 'symbol' | 'isin' | 'alert'> & { trail?: TrailRule; was?: number; atPrice?: number };

/** What trailing stops would be, kept now, by the average and the closes the server goes by: only it knows of a dividend or a
 * demerger since the buy. Asked in lots; none of those where this browser keeps them, or it does not say. */
export async function wouldBe(puts: Record<string, StopPut>): Promise<Record<string, PlannedStop>> {
  await loadStops();
  const [out, list]: [Record<string, PlannedStop>, [string, StopPut][]] = [{}, kept().where === 'server' ? Object.entries(puts) : []];
  for (let i = 0; i < list.length; i += 300) Object.assign(out, (await ask('POST', 'preview', { stops: Object.fromEntries(list.slice(i, i + 300)) })).would);
  return out;
}

/** Several stops kept, or forgotten (null); why not, if not. */
export async function keepStops(puts: Record<string, StopPut | null>): Promise<string | null> {
  await loadStops();
  if (kept().where === 'unknown') return 'your stops could not be read from the server';
  const keys = Object.keys(puts);
  if (kept().where === 'server') {
    const one = keys.length === 1 ? puts[keys[0]!]! : null;
    const got = keys.length === 1 ? await ask(one ? 'PUT' : 'DELETE', keys[0], one ?? undefined) : await ask('PUT', undefined, { stops: puts });
    if (!got.stops) return got.error;
    setKept({ where: 'server', stops: got.stops, tells: got.tells });
    return keys.some((k) => puts[k]?.trail && !got.stops![k]?.trail) ? 'this server keeps fixed stops only: update it for trailing ones' : null;
  }
  // As it is kept now: another tab may have written since.
  const next = mine();
  for (const [key, p] of Object.entries(puts)) {
    if (p) next[key] = own(p);
    else delete next[key];
  }
  keepOwn(next);
  await walkOwn();
  return null;
}

const own = (p: StopPut): PlannedStop => ({ price: p.price, how: p.how, symbol: p.symbol, isin: p.isin, alert: p.alert, on: today(), now: p.price, moved: false, made: Date.now(), ...(p.trail && { trail: { ...p.trail, gone: false, goneOn: '', high: null, sold: null, checked: '', odd: null, scaled: false, late: '', note: '', waits: false } }) });

/** Stops set only where there is none yet: one set in another tab meanwhile stands. Which were, each with its name for `undoStops`. */
export async function keepNew(puts: Record<string, StopPut>): Promise<{ wrong: string } | { made: Record<string, number> }> {
  await loadStops();
  const { where } = kept();
  if (where !== 'server' && where !== 'browser') return { wrong: 'your stops could not be read from the server' };
  if (where === 'server') {
    const got = await ask('PUT', undefined, { stops: puts, onlyNew: true });
    if (!got.stops) return { wrong: got.error };
    setKept({ where, stops: got.stops, tells: got.tells });
    return { made: Object.fromEntries((got.set ?? []).map((k) => [k, got.stops![k]?.made ?? 0])) };
  }
  const next = mine();
  const set = Object.keys(puts).filter((k) => !next[k]);
  for (const k of set) next[k] = own(puts[k]!);
  keepOwn(next);
  await walkOwn();
  return { made: Object.fromEntries(set.map((k) => [k, next[k]!.made!])) };
}

/** Those just set, taken off again, but for any changed since. */
export async function undoStops(made: Record<string, number>): Promise<string | null> {
  if (kept().where === 'server') {
    const got = await ask('POST', 'undo', { made });
    if (!got.stops) return got.error;
    setKept({ where: 'server', stops: got.stops, tells: got.tells });
    return null;
  }
  const next = mine();
  for (const [k, m] of Object.entries(made)) if (next[k]?.made === m) delete next[k];
  keepOwn(next);
  await walkOwn();
  return null;
}

/** A trailing stop on hold for an odd price, kept again: as a real fall, or as an adjustment. */
export async function settleStop(key: string, real: boolean): Promise<string | null> {
  if (kept().where === 'server') {
    const got = await ask('POST', `${key}/checked`, { real });
    if (!got.stops) return got.error;
    setKept({ where: 'server', stops: got.stops, tells: got.tells });
    return null;
  }
  const next = mine();
  const s = next[key];
  const closes = s?.trail && (await closesFor(s));
  const odd = closes ? oddFall(closes, s!.on) : null;
  if (!s?.trail || !odd) return 'its daily closes could not be read';
  next[key] = { ...s, trail: { ...s.trail, avg: real ? s.trail.avg : s.trail.avg * odd.factor, settled: [...(s.trail.settled ?? []), { day: odd.day, factor: real ? 1 : odd.factor }] } };
  keepOwn(next);
  await walkOwn();
  return null;
}
export const keepStop = (key: string, stop: StopPut | null): Promise<string | null> => keepStops({ [key]: stop });

function keepOwn(stops: Record<string, PlannedStop>): void {
  writePref(PREF, JSON.stringify(stops));
  setKept({ where: 'browser', stops });
}

const closesFor = (s: PlannedStop) => closesOf(`index:${s.symbol}_NS`).catch(() => closesOf(`index:${s.symbol}_BO`)).catch(() => null);

/** This browser's trailing stops at their level of today: worked out here, as no server does it. One whose closes cannot be read stays as it was. */
async function walkOwn(): Promise<void> {
  const list = Object.entries(kept().stops).filter(([, s]) => s.trail && !s.trail.gone);
  const got = await Promise.all(
    list.map(async ([key, s]) => {
      const closes = await closesFor(s);
      if (!closes) return [];
      const settled = s.trail!.settled ?? [];
      const scaled = closes.map(([d, c]) => [d, c * settled.filter((x) => x.day > d).reduce((a, x) => a * x.factor, 1)] as const);
      const fall = oddFall(closes.filter(([d]) => d > (settled.at(-1)?.day ?? '')), s.on);
      const w = walkTrail(s.trail!, fall ? scaled.filter(([d]) => d < fall.day) : scaled);
      const odd = fall && { day: fall.day, words: `it closed ${Math.round((1 - fall.factor) * 100)}% lower in a day`, asks: true };
      return [[key, { ...s, now: w.level, trail: { ...s.trail!, high: w.high, sold: w.sold, odd, checked: closes.at(-1)?.[0] ?? '' }, close: w.close && { ...w.close, under: w.close.under && !odd } }] as const];
    }),
  );
  if (kept().where === 'browser' && got.flat().length) setKept({ where: 'browser', stops: { ...kept().stops, ...Object.fromEntries(got.flat()) } });
}

/** What is held of each trailing stop's stock now (null: nothing): the average it goes by. For stops kept in this browser alone: the server works out its own. */
export interface HeldNow {
  avg: number;
  /** The first buy of the shares held, and the day the position was begun, where known. */
  since: string | null;
  entry: string | null;
}
export async function followHeld(held: Record<string, HeldNow | null>): Promise<void> {
  if (kept().where !== 'browser') return;
  const next = mine();
  for (const [key, h] of Object.entries(held)) {
    const s = next[key];
    if (!s?.trail) continue;
    const again = h && ((h.entry && h.entry > s.trail.since) || (s.trail.gone && !h.entry));
    if (!h || again) next[key] = { ...s, trail: { ...s.trail, gone: true, goneOn: s.trail.goneOn || today() } };
    else next[key] = { ...s, trail: { ...s.trail, avg: h.avg * (s.trail.settled ?? []).filter((x) => x.day > (h.since ?? '')).reduce((a, x) => a * x.factor, 1), gone: false, goneOn: '', since: h.since && h.since < s.trail.since ? h.since : s.trail.since } };
  }
  keepOwn(next);
  await walkOwn();
}

/**
 * The stop planned for a stock, if any: not one from before the position it was for was begun (`since`), which was for
 * shares sold since. A trailing one says itself when they are (`gone`).
 */
export function plannedStop(key: string, since: string | null = null): PlannedStop | null {
  const s = kept().stops[key];
  if (s?.trail) return s.trail.gone ? null : s;
  return s && !(since && s.on && s.on < since) ? s : null;
}

/** A trailing stop asleep: the shares it was for were sold, and it says nothing until it is set again. */
export function asleepStop(key: string): PlannedStop | null {
  const s = kept().stops[key];
  return s?.trail?.gone ? s : null;
}
