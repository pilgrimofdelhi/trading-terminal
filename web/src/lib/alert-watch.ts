/**
 * The watching tab's prices against its alerts (alerts.ts), and how one that
 * fired is told. Loaded once a tab watches: the first screen does without it.
 */
import { createEffect, createRoot } from 'solid-js';
import { alertState as state, digitsFor, openMarket, recorded, titleOf, upsert } from './alerts';
import { EVERY_TIME_GAP_MS, fires, onClose, rearms, rose } from './alert-rules';
import { api, type Alert, type AlertCondition } from './api';
import type { watchDay as WatchDay } from './day-feed';
import { formatPrice } from './format';
import { stockExchange } from './markets';
import { toast } from './toasts';

export function announce(a: Alert, value: number, from: number | null): void {
  const title = titleOf(a);
  // Without the price it was set from, the price it came from says the way.
  const way = rose(a.condition, a.price, a.startPrice ?? from);
  const body = `${a.message ? `${a.message} · ` : ''}${onClose(a.condition) ? 'close' : 'price'} ${formatPrice(value, digitsFor(a.market, value))}`;
  toast({ tone: 'alert', title, body, way, action: () => openMarket(a.market) }, 30_000);
  // The sound set in Settings, and a notice from the system when the page is out of sight (lib/alert-ring).
  void import('./alert-ring').then((m) => m.ring(a.id, title, body, () => openMarket(a.market)));
}

const last = new Map<string, number>();
const firing = new Set<number>();

function onPrice(market: string, cur: number): void {
  const prev = last.get(market) ?? null;
  last.set(market, cur);
  for (const a of state.alerts) {
    if (onClose(a.condition)) continue;
    if (!a.active || a.market !== market || firing.has(a.id)) continue;
    const condition = a.condition as AlertCondition;
    // Every time: once fired, armed again when the price has gone back from the level.
    if (a.repeat && a.armed === false) {
      if (!rearms(condition, a.price, cur)) continue;
      firing.add(a.id);
      upsert({ ...a, armed: true });
      api.updateAlert(a.id, { rearm: true }).then(({ alert }) => upsert(alert), () => {}).finally(() => firing.delete(a.id));
      continue;
    }
    if (!fires(condition, a.price, prev, cur)) continue;
    if (a.repeat && a.triggeredAt && Date.now() - a.triggeredAt < EVERY_TIME_GAP_MS) continue;
    firing.add(a.id);
    upsert({ ...a, active: !!a.repeat, armed: false, triggeredAt: Date.now(), triggerPrice: cur });
    announce(a, cur, prev);
    api.triggerAlert(a.id, cur, prev).then(recorded, () => {}).finally(() => firing.delete(a.id));
  }
}

/** One stream per market with an active alert, while this tab is the one watching. */
export function watch(watchDay: typeof WatchDay): void {
  createRoot(() => {
    const subs = new Map<string, () => void>();
    createEffect(() => {
      if (state.alerts.some((a) => a.active && onClose(a.condition))) void import('./rule-watch').then((m) => m.watchRules());
    });
    createEffect(() => {
      const want = new Set(state.alerts.filter((a) => a.active && !onClose(a.condition)).map((a) => a.market));
      for (const [m, off] of subs) {
        if (!want.has(m)) {
          off();
          subs.delete(m);
          last.delete(m);
        }
      }
      for (const m of want) if (!subs.has(m)) subs.set(m, watchDay(m, stockExchange(m) ? (day) => void import('./stock-alerts').then((k) => k.onStockPrice(m, day.close)) : (day) => onPrice(m, day.close)));
    });
  });
}
