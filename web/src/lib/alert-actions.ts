/**
 * What is done to the alerts (alerts.ts): made, edited, restyled, restarted,
 * deleted, and their panel shown. Loaded with the first click or key that asks.
 */
import { changed, loadAlerts, setState, state, upsert } from './alerts';
import { api, type Alert, type AlertCondition, type AlertScript, type AlertStyle } from './api';
import { readJson, writePref } from './prefs';
import { activate, addPanel, newPanel, tabsOf } from '../workspace/model';
import { doc, targetChart, update } from '../workspace/store';

let asked = false;
/** Asked once, on a click that makes an alert: the browser allows asking only then. */
export function askNotifications(): void {
  if (asked || typeof Notification === 'undefined' || Notification.permission !== 'default') return;
  asked = true;
  void Notification.requestPermission().catch(() => {});
}

/**
 * The style last given to an alert's line in this browser: the next alert is
 * drawn in it too, so a reader who likes theirs red need not say so each time.
 */
const LAST_STYLE = 'alert-style';
function lastStyle(): AlertStyle | undefined {
  const s = readJson(LAST_STYLE);
  return s && typeof s === 'object' && !Array.isArray(s) ? (s as AlertStyle) : undefined;
}

export async function createAlert(market: string, condition: AlertCondition, price: number, message: string | null = null, atPrice?: number, repeat = false, now?: boolean): Promise<Alert> {
  askNotifications();
  const { alert } = await api.createAlert({ market, condition, price, message, atPrice, now, style: lastStyle(), repeat });
  ensurePanel();
  upsert(alert);
  changed();
  return alert;
}

/**
 * A new price is in the terms of `was`, the one it was shown at (as it stands here, unless said): a split may have come in
 * between, and the price of the market beside it may still be of before. `now`: in today's.
 */
export async function editAlert(id: number, patch: { price?: number; condition?: AlertCondition; message?: string | null; atPrice?: number; repeat?: boolean; was?: number; now?: boolean }): Promise<void> {
  const was = patch.was ?? state.alerts.find((a) => a.id === id)?.price;
  const { alert } = await api.updateAlert(id, patch.price === undefined ? patch : { ...patch, was });
  upsert(alert);
  changed();
}

/** How its line is drawn; the alert itself is left as it was. */
export async function styleAlert(id: number, style: AlertStyle): Promise<void> {
  const { alert } = await api.updateAlert(id, { style });
  writePref(LAST_STYLE, JSON.stringify(alert.style ?? style));
  upsert(alert);
  changed();
}

export async function restartAlert(id: number): Promise<void> {
  const { alert } = await api.updateAlert(id, { active: true });
  upsert(alert);
  changed();
}

export async function deleteAlert(id: number): Promise<void> {
  const before = state.alerts;
  setState('alerts', (list) => list.filter((a) => a.id !== id));
  try {
    await api.deleteAlert(id);
    changed();
  } catch (e) {
    setState('alerts', before);
    throw e;
  }
}

export async function clearAlerts(which: 'stopped' | 'active' | 'all'): Promise<void> {
  await api.clearAlerts(which);
  setState('alerts', (list) => list.filter((a) => (which === 'all' ? false : which === 'stopped' ? a.active : !a.active)));
  changed();
}

export async function restartAllAlerts(): Promise<void> {
  await api.restartAlerts();
  await loadAlerts();
  changed();
}

export async function clearAlertLog(): Promise<void> {
  await api.clearAlertLog();
  setState('log', []);
  changed();
}

/**
 * A layout made before alerts existed has nowhere to list them: the first
 * alert adds the panel, under the watchlist where there is one.
 */
export function ensurePanel(): void {
  const panels = Object.values(doc.panels);
  if (panels.some((p) => p.type === 'alerts')) return;
  const beside = panels.find((p) => p.type === 'watchlist') ?? targetChart();
  update((d) => addPanel(d, newPanel('alerts'), beside ? (tabsOf(d.root, beside.id)?.id ?? null) : null, beside?.type === 'watchlist' ? 'bottom' : 'right'));
}

/** Brings the alerts panel to the front, adding it where the layout has none. */
export function showAlertsPanel(): void {
  ensurePanel();
  update((d) => {
    const panel = Object.values(d.panels).find((p) => p.type === 'alerts');
    const tabs = panel && tabsOf(d.root, panel.id);
    if (panel && tabs) activate(d, tabs.id, panel.id);
  });
}

/** An alert on a rule over the built-in indicators, weighed on `timeframe`'s closed bars; on each of `markets` when given. */
export async function createRuleAlert(market: string, rule: string, timeframe: string, repeat: boolean, message: string | null = null, markets: string[] | null = null): Promise<Alert> {
  askNotifications();
  const { alert } = await api.createAlert({ market, rule, timeframe, repeat, message, markets });
  ensurePanel();
  upsert(alert);
  changed();
  return alert;
}

/** An alert on a script's alert(…) calls, weighed on `timeframe`'s closed bars; on each of `markets` when given. */
export async function createScriptAlert(market: string, script: AlertScript, timeframe: string, repeat: boolean, message: string | null = null, markets: string[] | null = null): Promise<Alert> {
  askNotifications();
  const { alert } = await api.createAlert({ market, script, timeframe, repeat, message, markets });
  ensurePanel();
  upsert(alert);
  changed();
  return alert;
}

export async function editRuleAlert(id: number, patch: { rule?: string; script?: AlertScript; timeframe?: string; repeat?: boolean; message?: string | null; markets?: string[] }): Promise<void> {
  const { alert } = await api.updateAlert(id, patch);
  upsert(alert);
  changed();
}
