/**
 * Price alerts: the list and log from the server. The actions on them
 * (lib/alert-actions) and the watcher that fires them load when first wanted.
 *
 * The browser watches prices — it holds the exchanges' streams already — so an
 * alert fires the moment a chart sees it. One tab watches (the one holding the
 * `tradoor-alerts` lock); the others follow its changes over a BroadcastChannel,
 * so two tabs never fire one alert twice. The server watches too, for the alerts
 * nobody has open, and refuses a second trigger of one that already stopped —
 * which is why every tab reads the list again now and then, watching or not.
 *
 * The prices are weighed by lib/alert-watch, an Indian stock's by lib/stock-alerts.
 *
 * Rule alerts (a rule over the built-in indicators) are weighed at each bar's
 * close by lib/rule-watch, loaded in the watching tab once one is active.
 */
import { createSignal } from 'solid-js';
import { createStore, produce } from 'solid-js/store';
import { api, catalog, errorText, type Alert, type AlertKind, type AlertLog, type AlertRule, type Catalog } from './api';
import { alertTitle, onClose } from './alert-rules';
import { watchDay } from './day-feed';
import { priceDecimals } from './format';
import { readPref, writePref } from './prefs';
import { setPanelMarket, targetChart } from '../workspace/store';

interface State {
  alerts: Alert[];
  log: AlertLog[];
  loaded: boolean;
  error: string | null;
  /** Signed in with Telegram or Discord: only an account makes alerts. */
  account: boolean;
}

export const [state, setState] = createStore<State>({ alerts: [], log: [], loaded: false, error: null, account: true });
export const alertState = state;

/** The markets the page weighs an alert on: a watchlist's that are left to it, or the alert's own. */
export function pageMarkets(a: Alert): string[] {
  if (!a.markets) return [a.market];
  const served = new Set(a.servedMarkets ?? []);
  return a.markets.filter((m) => !served.has(m) && (a.repeat || a.firedBars?.[m] === undefined));
}

/** An active alert that stops when the last Stonky tab closes: the server weighs none or only part of it. */
export function leftToPage(a: Alert): boolean {
  if (!a.active || !onClose(a.condition) || !(a.rule || a.script) || !a.timeframe) return false;
  return a.markets ? pageMarkets(a).length > 0 : !a.served;
}

/** How many alerts this tab has to stay open for: the top bar and the tab's title say so. */
export const pageOnlyAlerts = (): number => state.alerts.filter(leftToPage).length;

/** How often a tab reads the list again, for what fired elsewhere. */
const REFRESH_MS = 30_000;

const SEEN_KEY = 'alerts-seen';
const [seen, setSeen] = createSignal(Number(readPref(SEEN_KEY)) || 0);

/** Log lines not looked at yet, for the badge. */
export const unread = (): number => state.log.filter((l) => l.time > seen()).length;

export function markLogSeen(): void {
  const newest = state.log.reduce((t, l) => Math.max(t, l.time), seen());
  setSeen(newest);
  writePref(SEEN_KEY, String(newest));
}

const [products, setProducts] = createSignal<Catalog | null>(null);
/** Decimals a market's price is written with: the exchange's tick, else the price's own. */
export const digitsFor = (market: string, price: number): number => products()?.byMarket.get(market)?.priceDecimals ?? priceDecimals(price);
export const titleOf = (a: { market: string; condition: AlertKind; price: number; markets?: string[] | null } & AlertRule): string => alertTitle(a, digitsFor(a.market, a.price));

const channel = typeof BroadcastChannel === 'function' ? new BroadcastChannel('tradoor-alerts') : null;
/** Tells the other tabs the list changed. */
export const changed = () => channel?.postMessage('changed');

/** When the list was last read. */
export let listedAt = 0;

export async function loadAlerts(): Promise<void> {
  try {
    const { alerts, log, account } = await api.alerts();
    setState({ alerts, log, loaded: true, error: null, account: account !== false });
    listedAt = Date.now();
  } catch (e) {
    setState({ loaded: true, error: errorText(e) });
  }
}

export function upsert(alert: Alert): void {
  setState(
    produce((s) => {
      const i = s.alerts.findIndex((a) => a.id === alert.id);
      if (i === -1) s.alerts.unshift(alert);
      else s.alerts[i] = alert;
    }),
  );
}

type Actions = typeof import('./alert-actions');
/** An action by name, its code loaded with the first: a click's or a key's. */
const act = <K extends 'createAlert' | 'editAlert' | 'styleAlert' | 'deleteAlert' | 'showAlertsPanel'>(name: K) =>
  ((...args: never[]) => import('./alert-actions').then((m) => (m[name] as (...a: never[]) => unknown)(...args))) as unknown as (...args: Parameters<Actions[K]>) => Promise<Awaited<ReturnType<Actions[K]>>>;
export const createAlert = act('createAlert');
export const editAlert = act('editAlert');
export const styleAlert = act('styleAlert');
export const deleteAlert = act('deleteAlert');
export const showAlertsPanel = act('showAlertsPanel');

/** Shows a market on the chart in use. */
export function openMarket(market: string): void {
  const chart = targetChart();
  if (chart) setPanelMarket(chart.id, market);
}

/** A trigger the server took: the alert as it is now, and the log line it wrote. */
export function recorded({ alert, log }: { alert: Alert; log: AlertLog | null }): void {
  upsert(alert);
  if (log) setState('log', (list) => [log, ...list]);
  changed();
}

/** What weighs the prices, a chunk of its own (alert-watch.ts): asked for again where it does not come. */
const watch = (): void => void import('./alert-watch').then((m) => m.watch(watchDay), () => setTimeout(watch, 10_000));

let started = false;

export function startAlerts(): void {
  if (started) return;
  started = true;
  catalog().then(setProducts, () => {});
  void loadAlerts();
  // Another tab fired, made or deleted one: read the list again.
  if (channel) channel.onmessage = () => void loadAlerts();
  if (navigator.locks) {
    // Held until the tab closes; the next tab in line then takes over watching.
    void navigator.locks.request('tradoor-alerts', () => {
      watch();
      return new Promise<void>(() => {});
    });
  } else {
    watch();
  }
  // Every tab catches up now and then: the server fires the alerts no tab is
  // watching, and a message from another tab can be missed.
  setInterval(() => void loadAlerts(), REFRESH_MS);
}
