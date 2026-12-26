/**
 * What the reader holds of a chart's stock, kept fresh (lib/my-position): the
 * Zerodha tradebook's open lots with the server's splits, the Dhan account where
 * one answers, and the stop planned for it with its alert. Loaded with the first
 * Indian stock's chart that shows it. Read only: no order is ever sent from here.
 */
import { ask } from './ask';
import { createEffect, createMemo, createRoot, createSignal } from 'solid-js';
import type { ShownTrades } from '../app/ui';
import { accountState, watchAccount } from './account';
import { createAlert, deleteAlert, editAlert, restartAlert } from './alert-actions';
import { alertState } from './alerts';
import { mineShapes, type MyPosition, positionOf } from './my-position';
import { asleepStop, followHeld, type HeldNow, keepNew, keepStop, loadStops, plannedStop, type PlannedStop, stopKey, stopsKept, wouldBe } from './my-stops';
import { session } from './owner';
import { toast } from './toasts';
import { closesOf, levelOf, oddFall, type TrailRule, type TrailWalk, walkTrail } from './trail';
import { tl, tlf } from './i18n';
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
/**
 * The trailing stops of this browser follow what is held: a changed average, or nothing left. Only what every source has
 * answered for: a tradebook out of reach is not shares sold. The server's follow by themselves; where one goes by another
 * average than this page has, it is the page that is behind (open since before a split, or a file read elsewhere).
 */
createRoot(() => {
  let said = '';
  let asked = 0;
  createEffect(() => {
    if (watching() === 0 || stopsKept().where !== 'server' || contextAsked().state !== 'ok') return;
    const behind = [...(open() ?? [])].some(([m, o]) => {
      const t = plannedStop(stopKey(m, isins()))?.trail;
      const p = t && !t.odd && !t.scaled && !o.doubt && !o.parked ? mineOf(m).position : null;
      return !!p && Math.abs(t!.avg / p.avg - 1) > 0.005;
    });
    if (!behind || Date.now() - asked < 600_000) return;
    asked = Date.now();
    void loadTradebook(true).then(() => loadContext(true));
  });
  createEffect(() => {
    if (watching() === 0 || !isins().of.size) return;
    const { where, stops } = stopsKept();
    const a = accountState();
    const [lots, c] = [open(), contextAsked().state];
    if (where !== 'browser' || !lots || c === 'failed') return;
    // No broker set up here is an answer; one that did not answer is none.
    const none = !session() || (a.kind === 'error' && (a.trouble.kind === 'no-broker' || a.trouble.kind === 'not-owner'));
    if (!none && (a.kind !== 'ok' || a.account.stale)) return;
    if (none && !tradebook().length) return;
    const account = a.kind === 'ok' && !none ? a.account.holdings.flatMap((h) => (h.market ? [h.market] : [])) : [];
    const markets = new Map([...lots.keys(), ...account].map((m) => [stopKey(m, isins()), m]));
    const held: Record<string, HeldNow | null> = {};
    for (const [key, s] of Object.entries(stops)) {
      if (!s.trail) continue;
      const market = markets.get(key);
      const { position, why } = market ? mineOf(market) : { position: null, why: null };
      // A cost in doubt says nothing of what is held.
      if (why) continue;
      if (!position) {
        if (!s.trail.gone) held[key] = null;
        continue;
      }
      const now = heldNow(position);
      if (Math.abs(now.avg - s.trail.avg) > 0.011 || (now.since && now.since < s.trail.since) || (s.trail.gone && now.entry && now.entry <= s.trail.since)) held[key] = now;
    }
    const what = JSON.stringify(held);
    // The same thing said twice changes nothing: once is enough.
    if (what === '{}' || what === said) return;
    said = what;
    void followHeld(held);
  });
});

/** A position as a trailing stop follows it. Its beginning is known only of the tradebook's: with Dhan's shares beside them, nobody says. */
const heldNow = (p: MyPosition): HeldNow => ({ avg: digits(p.avg), since: p.lots[0]?.date ?? null, entry: p.parts.some((x) => x.broker === 'Dhan') ? null : p.since });

/** What feeds it, while a chart shows it; returns the release. */
export function watchPosition(): () => void {
  setWatching((n) => n + 1);
  void loadTradebook();
  void loadIsins();
  void loadStops();
  // The broker's account is a signed-in owner's: nobody else's page asks for one.
  const stop = session() ? watchAccount() : () => undefined;
  // A page left open for days: each evening's look, and a split's morning.
  const again = setInterval(() => void loadStops(), 300_000);
  let done = false;
  return () => {
    if (done) return;
    done = true;
    clearInterval(again);
    stop();
    setWatching((n) => n - 1);
  };
}

export interface Mine {
  position: MyPosition | null;
  /** Shares of the tradebook left out, and why. */
  why: string | null;
  stop: PlannedStop | null;
  /** A trailing one the shares of which were sold. */
  asleep: PlannedStop | null;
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
  const key = stopKey(market, isins());
  // One left over by shares sold is shown only to be cleared.
  const stop = position ? plannedStop(key, held && !why ? held.entry : null) : (stopsKept().stops[key] ?? null);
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
  const asleep = position ? asleepStop(key) : null;
  return { position, why, stop, asleep, alert: alert ? (alert.active ? 'on' : 'rang') : null, notes, settled: lots !== null && (!session() || a.kind !== 'loading') && stopsKept().where !== 'loading' };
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
  return mineShapes(position, stop?.now ?? null, at?.price ?? null, look, { avg: css('--info', '#5ab6ff'), stop: css('--warn', '#ffc247'), buy: css('--muted', '#8a8a8a'), back: /^#[0-9a-f]{6}$/i.test(page) ? `${page}d9` : '' }, stop?.trail && (stop.trail.odd ? 'hold' : 'trail'));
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

/** A trailing stop on a position as it would be: its rule with the average he has, its level, and what brought that down. */
export interface Trailed {
  market: string;
  rule: TrailRule;
  walk: TrailWalk;
  known: boolean;
  odd: { day: string; factor: number } | null;
  note: string;
}

/** One by this page's own average and closes; `asServer` then has the last word. */
export async function trailHere(market: string, first: number, trail: number, since?: string): Promise<Trailed | null> {
  const p = mineOf(market).position;
  if (!p) return null;
  const day = p.lots[0]?.date;
  const rule: TrailRule = { first, trail, avg: digits(p.avg), since: since || day || new Date(Date.now() + 19_800_000).toISOString().slice(0, 10) };
  const closes = await closesOf(market);
  // Which day's shares the average is of: the tradebook's prices may have been read before a split.
  rule.terms = Object.values(tradebookContext()?.stocks ?? {}).find((s) => s.market === market)?.last?.[0] ?? closes.at(-1)?.[0];
  return { market, rule, walk: walkTrail(rule, closes), known: day !== undefined, odd: oddFall(closes, rule.since), note: '' };
}

/** These as the server would keep them, all asked for together. */
export async function asServer(list: Trailed[]): Promise<Trailed[]> {
  const would = await wouldBe(Object.fromEntries(list.map((x) => [stopKey(x.market, isins()), put({ ...x, level: x.walk.level })])));
  return list.map((x) => {
    const s = would[stopKey(x.market, isins())];
    return s?.trail ? { ...x, walk: { level: s.now, high: s.trail.high, sold: s.trail.sold, close: s.close ?? x.walk.close }, note: s.trail.scaled ? s.trail.note : '' } : x;
  });
}

export async function trailOf(market: string, first: number, trail: number, since?: string): Promise<Trailed | null> {
  const x = await trailHere(market, first, trail, since);
  return x && (await asServer([x]))[0]!;
}

const nameOf = (market: string) => ({ symbol: market.replace(/^index:/, '').replace(/_(NS|BO)$/, ''), isin: isins().of.get(market) ?? '' });

const put = ({ market, rule, level }: { market: string; rule: TrailRule; level: number }) => ({ ...nameOf(market), price: level, how: 'trail', alert: null, trail: rule });

/** A trailing stop set on one, at the level shown, whatever was there. An alert of a fixed one goes: the server looks at the closes itself. Why not, if not. */
export async function planTrail(x: { market: string; rule: TrailRule; level: number }): Promise<string | null> {
  const key = stopKey(x.market, isins());
  const old = stopsKept().stops[key]?.alert ?? null;
  const wrong = await keepStop(key, put(x));
  if (wrong) return wrong;
  if (old !== null && alertState.alerts.some((a) => a.id === old)) await deleteAlert(old).catch(() => toast({ tone: 'warn', title: 'The old stop’s alert is still there', body: 'Delete it in Alerts.' }, 8_000));
  const got = plannedStop(key);
  // Another average, or for whatever else another level than the box said.
  if (got?.trail && (Math.abs(got.trail.avg / x.rule.avg - 1) > 0.005 || Math.abs(got.now - x.level) > 0.011)) {
    const [its, page] = [got.trail.avg.toFixed(2), x.rule.avg.toFixed(2)];
    const body = got.trail.scaled
      ? `Your average counts as ₹${its} here, not ₹${page}: the price was brought down since you bought, by a demerger, a rights issue or a dividend paid to you.`
      : its === page ? 'It goes by the closes your server has now.' : `Your server has your average as ₹${its}, not the ₹${page} this page had: it goes by its own.`;
    toast({ tone: 'info', title: `Kept at ₹${got.now.toFixed(2)}`, body }, 12_000);
  }
  return null;
}
/** Trailing stops set on these, where there is none yet; which were, for Undo. */
export const planTrails = (list: { market: string; rule: TrailRule; level: number }[]): ReturnType<typeof keepNew> => keepNew(Object.fromEntries(list.map((x) => [stopKey(x.market, isins()), put(x)])));

/** Where a kept trailing stop would stand with another average: what adding does to it. */
export const trailWith = (s: PlannedStop, p: MyPosition, avg: number, qty: number): number => {
  // What he paid for those held now counts as the server has it, brought down for a demerger or a large dividend.
  const less = s.trail!.scaled ? ((p.avg - s.trail!.avg) * p.qty) / qty : 0;
  return levelOf({ ...s.trail!, avg: avg - less }, s.trail!.high?.price ?? 0);
};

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
    if (style?.mine === 'stop' && stop?.trail) {
      // Asked, and still trailing once answered: nothing else changed it meanwhile.
      if ((await ask(tlf('Your stop trails by itself. Make it a fixed stop at ₹{0} instead? It would then stay there.', digits(price).toFixed(2)), tl('Make it fixed'))) && mineOf(market).stop?.trail) await planStop(market, price, 'price', last);
    } else if (style?.mine === 'stop') await planStop(market, price, 'price', last);
    else if (style?.mine === 'avg' && !stop) await planStop(market, price, 'price', last);
    else if (style?.mine === 'avg') toast({ tone: 'info', title: 'Your average is what you paid', body: 'Drag the stop’s own line to move the stop.' }, 4_000);
  }
  // Drawn again even where nothing changed, so the line goes back.
  setDrawn((n) => n + 1);
}
const [drawn, setDrawn] = createSignal(0);
export { drawn as mineDrawn };
