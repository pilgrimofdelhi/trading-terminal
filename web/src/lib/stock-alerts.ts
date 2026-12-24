/**
 * An Indian stock's price alerts, weighed in the watching tab (alerts.ts). As
 * any other's, but for the days a split, a bonus or a consolidation goes ex:
 * the server carries the levels over it (bins/server splits.rs), and knows of
 * it before a page left open does. So the list is read again on a new day
 * before any price is weighed, the price before is read in the day's shares,
 * and the server takes a trigger before anyone is told of it.
 */
import { announce } from './alert-watch';
import { alertState, listedAt, loadAlerts, recorded, upsert } from './alerts';
import { EVERY_TIME_GAP_MS, fires, onClose, rearms } from './alert-rules';
import { api, type AlertCondition } from './api';
import { carried, istDay } from './carried';

const last = new Map<string, number>();
const firing = new Set<number>();
/** When one the server turned down may be told of again: such a price comes many times a second. */
const again = new Map<number, number>();
const AGAIN_MS = 10_000;
let asked = 0;

export function onStockPrice(market: string, cur: number): void {
  const now = Date.now();
  const today = istDay(now);
  // With no server to ask, the list as it is.
  if (istDay(listedAt) !== today && !alertState.error) {
    if (now - asked > 5_000) {
      asked = now;
      void loadAlerts();
    }
    return;
  }
  const seen = last.get(market) ?? null;
  last.set(market, cur);
  for (const a of alertState.alerts) {
    if (!a.active || a.market !== market || onClose(a.condition) || firing.has(a.id)) continue;
    const condition = a.condition as AlertCondition;
    if (a.repeat && a.armed === false) {
      if (!rearms(condition, a.price, cur)) continue;
      firing.add(a.id);
      upsert({ ...a, armed: true });
      api.updateAlert(a.id, { rearm: true }).then(({ alert }) => upsert(alert), () => {}).finally(() => firing.delete(a.id));
      continue;
    }
    const prev = carried(seen, cur, a.splits, today);
    if (!fires(condition, a.price, prev, cur) || now < (again.get(a.id) ?? 0)) continue;
    if (a.repeat && a.triggeredAt && now - a.triggeredAt < EVERY_TIME_GAP_MS) continue;
    again.set(a.id, now + AGAIN_MS);
    firing.add(a.id);
    api
      .triggerAlert(a.id, cur, prev, undefined, undefined, undefined, a.price)
      .then(
        (r) => {
          if (r.log) announce(a, cur, prev);
          recorded(r);
        },
        // No server to ask: the reader is told all the same.
        () => {
          upsert({ ...a, active: !!a.repeat, armed: false, triggeredAt: now, triggerPrice: cur });
          announce(a, cur, prev);
        },
      )
      .finally(() => firing.delete(a.id));
  }
}
