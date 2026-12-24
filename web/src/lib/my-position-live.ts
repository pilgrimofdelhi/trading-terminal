/**
 * What the reader holds of a chart's stock, kept fresh (lib/my-position): the
 * Zerodha tradebook's open lots with the server's splits, the Dhan account where
 * one answers, and the stop planned for it with its alert. Loaded with the first
 * Indian stock's chart that shows it. Read only: no order is ever sent from here.
 */
import { createEffect, createMemo, createRoot, createSignal } from 'solid-js';
import type { ShownTrades } from '../app/ui';
import { accountState, watchAccount } from './account';
import { createAlert, deleteAlert, editAlert, restartAlert } from './alert-actions';
import { alertState } from './alerts';
import { mineShapes, type MyPosition, positionOf } from './my-position';
import { keepStop, loadStops, plannedStop, type PlannedStop, stopKey, stopsKept } from './my-stops';
import { session } from './owner';
import { toast } from './toasts';
import { marketFinder, type OpenRound, roundsOf } from './trade-analytics';
import { contextAsked, isins, loadContext, loadIsins, loadTradebook, tradebook, tradebookContext, tradebookFacts, tradebookKept } from './tradebook-store';
import { closedSince } from './tradebook-upto';

/** Charts showing it now. */
const [watching, setWatching] = createSignal(0);

/** The tradebook's open positions by their chart here; none until the splits are in, or known not to come. */
const open = createRoot(() => {
  createEffect(() => {
    if (tradebook().length) void loadIsins();
    if (watching() > 0 && tradebookKept().where !== 'loading') void loadContext();
  });
  return createMemo((): Map<string, OpenRound> | null => {
    if (watching() === 0 || tradebookKept().where === 'loading') return null;
    if (!tradebook().length) return new Map();
    if (contextAsked().state === 'loading') return null;
    const at = marketFinder(isins(), tradebookContext());
    return new Map(roundsOf(tradebook(), tradebookContext()).open.flatMap((o) => { const m = at(o); return m ? [[m, o] as const] : []; }));
  });
});
/** What feeds it, while a chart shows it; returns the release. */
export function watchPosition(): () => void {
  setWatching((n) => n + 1);
  void loadTradebook();
  void loadIsins();
  void loadStops();
  // The broker's account is a signed-in owner's: nobody else's page asks for one.
  const stop = session() ? watchAccount() : () => undefined;
  let done = false;
  return () => {
    if (done) return;
    done = true;
    stop();
    setWatching((n) => n - 1);
  };
}

export interface Mine {
  position: MyPosition | null;
  /** Shares of the tradebook left out, and why. */
  why: string | null;
  stop: PlannedStop | null;
  /** The stop's alert is there and waiting; null with none. */
  alert: 'on' | 'rang' | null;
  /** What the reader should know of where it is from: a tradebook behind, no splits, a broker not answering. */
  notes: string[];
  /** Everything it reads has answered. */
  settled: boolean;
}

const day = (d: string) => new Date(`${d}T00:00:00Z`).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' });

export function mineOf(market: string): Mine {
  const names = [market, ...isins().others(market)];
  const lots = open();
  const held = names.map((m) => lots?.get(m)).find((o) => o) ?? null;
  const a = accountState();
  const account = a.kind === 'loading' ? null : a.kind === 'ok' ? a.account : (a.account ?? null);
  const dhan = account?.holdings.find((h) => (h.market ? names.includes(h.market) : isins().same({ isin: h.isin, symbol: h.symbol }, market))) ?? null;
  const { position, why } = positionOf(held, dhan && { qty: dhan.qty, avg: dhan.avgCost });
  const stop = plannedStop(stopKey(market, isins()), held && !why ? held.entry : null);
  const alert = stop?.alert == null ? undefined : alertState.alerts.find((x) => x.id === stop.alert);
  const notes: string[] = [];
  if (held) {
    if (closedSince(tradebookFacts().last, Date.now())) notes.push(`Tradebook up to ${day(tradebookFacts().last)}: what you bought or sold after it is not here.`);
    const c = contextAsked().state;
    if (c === 'failed' || c === 'browser') notes.push('Not adjusted for splits or bonuses: the server’s prices were not there to look in.');
  }
  if (account && (a.kind === 'error' || account.stale)) notes.push('Dhan has not answered lately: its shares are as last read.');
  if (stop?.moved) notes.push('A rights issue or demerger has moved the price since you set this stop: look at it again.');
  if (stop && alert && Math.abs(alert.price - stop.now) > 0.01) notes.push(`This stop’s alert is at ₹${alert.price.toFixed(2)}, not at the stop: keep the stop again to move it there.`);
  return { position, why, stop, alert: alert ? (alert.active ? 'on' : 'rang') : null, notes, settled: lots !== null && (!session() || a.kind !== 'loading') && stopsKept().where !== 'loading' };
}

/** The alert that stands on its stop, whose line says it: none where the two have parted. */
export const stopAlert = (market: string): number | null => {
  const { stop, alert } = mineOf(market);
  const at = stop && alert === 'on' ? alertState.alerts.find((x) => x.id === stop.alert) : undefined;
  return at && Math.abs(at.price - stop!.now) <= 0.01 ? at.id : null;
};

const css = (name: string, fallback: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;
/** The price the lines' figures were last worked out at, a market: a busy stock's lines are sent once a second, not on every trade. */
const seen = new Map<string, { at: number; price: number }>();

/** A chart's lines, as the engine takes them. */
export function mineLines(market: string, look: Record<string, string | undefined>, last: number | null): ShownTrades['parts'] {
  const { position, stop } = mineOf(market);
  if (!position) return [];
  let at = seen.get(market);
  if (last !== null && (!at || Date.now() - at.at >= 1_000)) seen.set(market, (at = { at: Date.now(), price: last }));
  const page = css('--bg', '');
  const alert = stopAlert(market) !== null;
  return mineShapes(position, stop?.now ?? null, at?.price ?? null, look, { avg: css('--info', '#5ab6ff'), stop: css('--warn', '#ffc247'), buy: css('--muted', '#8a8a8a'), back: /^#[0-9a-f]{6}$/i.test(page) ? `${page}d9` : '' }, alert);
}

// ---------------------------------------------------------------- the stop

const digits = (price: number) => Number(price.toFixed(2));

/**
 * The stop planned at `price`: `alert` with a price alert there, moved with it; left out, as it was. `was`: the stop as shown when
 * `price` was put in its place. Whether it was kept. The stop goes first and its alert to where the server says it is: around a
 * split, the two would otherwise each be worked out from the price beside them.
 */
export async function planStop(market: string, price: number, how: string, last: number | null, alert?: boolean, was?: number): Promise<boolean> {
  if (!(price > 0)) return false;
  const key = stopKey(market, isins());
  const before = plannedStop(key);
  const wants = alert ?? before?.alert != null;
  const id = before?.alert ?? null;
  const atPrice = last ?? undefined;
  const named = { how, symbol: market.replace(/^index:/, '').replace(/_(NS|BO)$/, ''), isin: isins().of.get(market) ?? '' };
  const wrong = await keepStop(key, { ...named, price: digits(price), alert: id, was: was ?? before?.now, atPrice });
  if (wrong) {
    toast({ tone: 'warn', title: 'Stop not saved', body: wrong }, 8_000);
    return false;
  }
  const at = plannedStop(key)?.now ?? digits(price);
  // The server's own stop is in today's shares; one of this browser's is as typed.
  const now = stopsKept().where === 'server' || undefined;
  let has = id;
  try {
    const there = id === null ? undefined : alertState.alerts.find((x) => x.id === id);
    if (!wants) {
      if (there) await deleteAlert(there.id);
      has = null;
    } else if (there) {
      if (there.price !== at) await editAlert(there.id, { price: at, atPrice, now });
      // One that rang waits again at its new price.
      if (!there.active) await restartAlert(there.id);
    } else has = (await createAlert(market, 'crossing', at, 'My planned stop', atPrice, false, now)).id;
    // The stop again, only to say which alert is its own.
    const lost = has === id ? null : await keepStop(key, { ...named, price: at, alert: has, was: at, atPrice });
    if (lost) toast({ tone: 'warn', title: 'Stop saved, its alert was not', body: lost }, 8_000);
  } catch (e) {
    toast({ tone: 'warn', title: 'Stop saved, its alert was not', body: e instanceof Error ? e.message : String(e) }, 8_000);
  }
  return true;
}

export async function clearStop(market: string): Promise<void> {
  const key = stopKey(market, isins());
  const before = stopsKept().stops[key];
  if (before?.alert != null && alertState.alerts.some((x) => x.id === before.alert)) {
    try {
      await deleteAlert(before.alert);
    } catch (e) {
      // The stop stays while its alert does, or the alert would ring for nothing.
      toast({ tone: 'warn', title: 'Stop not cleared', body: `Its alert could not be deleted: ${e instanceof Error ? e.message : String(e)}` }, 8_000);
      return;
    }
  }
  const wrong = await keepStop(key, null);
  if (wrong) toast({ tone: 'warn', title: 'Stop not cleared', body: wrong }, 8_000);
}

/** One of its lines let go at `price`: the stop's moves it, the average's sets a first one there. */
export async function dropMine(market: string, style: Record<string, string | number | boolean> | undefined, price: number | undefined, last: number | null): Promise<void> {
  const { stop } = mineOf(market);
  if (price && price > 0) {
    if (style?.mine === 'stop') await planStop(market, price, 'price', last);
    else if (style?.mine === 'avg' && !stop) await planStop(market, price, 'price', last);
    else if (style?.mine === 'avg') toast({ tone: 'info', title: 'Your average is what you paid', body: 'Drag the stop’s own line to move the stop.' }, 4_000);
  }
  // Drawn again even where nothing changed, so the line goes back.
  setDrawn((n) => n + 1);
}
const [drawn, setDrawn] = createSignal(0);
export { drawn as mineDrawn };
