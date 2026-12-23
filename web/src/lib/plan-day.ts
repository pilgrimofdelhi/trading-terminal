/**
 * The trading day a shortlist is for. The plan is kept by its day on the
 * server, and a stock pasted once the market has closed is for the next
 * session: saved under the day it was pasted on, it would be gone by morning.
 */
import { istDay, nextTradingDay, tradingDay } from './screen-export.ts';
import { istMinutes, type Sessions } from './trade.ts';

const DAY_MS = 86_400_000;
/** The close of the regular session, minutes since midnight in Mumbai. */
const CLOSE_MIN = 15 * 60 + 30;

const text = (day: number): string => new Date(day * DAY_MS).toISOString().slice(0, 10);
const dayOf = (date: string): number => Date.parse(`${date}T00:00:00Z`) / DAY_MS;

export interface PlanDays {
  /** The days a list can be made for: today, while it is a trading day, and the next session. */
  days: string[];
  /** The one shown until another is picked: today's up to the close, the next session's from it on. */
  first: string;
}

/**
 * `server`: the sessions as the server's calendar has them (a special session,
 * a holiday moved), with today's close. Kept from before midnight, or not in
 * yet: this page's own calendar.
 */
export function planDays(now: number, server?: Sessions | null): PlanDays {
  const today = istDay(now);
  if (server?.days.length && server.days.every((d) => dayOf(d) >= today) && (server.close === null) === (server.days[0] !== text(today))) {
    return { days: server.days, first: server.close === null || now < server.close ? server.days[0]! : server.days.at(-1)! };
  }
  const next = text(nextTradingDay(today));
  if (!tradingDay(today)) return { days: [next], first: next };
  return { days: [text(today), next], first: istMinutes(now) < CLOSE_MIN ? text(today) : next };
}

/** The day to show: the one picked while it is still offered and was picked since the first one last changed. */
export const shownDay = (d: PlanDays, picked: { day: string; first: string } | null): string => (picked && picked.first === d.first && d.days.includes(picked.day) ? picked.day : d.first);

/** `Today · Wed 23 Dec`, `Tomorrow · Thu 24 Dec`, `Mon 28 Dec`. */
export function dayLabel(date: string, now: number): string {
  const day = dayOf(date);
  const said = new Date(day * DAY_MS).toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric', month: 'short', timeZone: 'UTC' }).replace(',', '');
  const away = day - istDay(now);
  return away === 0 ? `Today · ${said}` : away === 1 ? `Tomorrow · ${said}` : said;
}

/** How many trading days back an earlier list is looked for. */
const LOOK_BACK = 5;

/** The trading days before `date`, the latest first: where the last list may be. */
export function daysBefore(date: string, n = LOOK_BACK): string[] {
  const out: string[] = [];
  for (let d = dayOf(date) - 1; out.length < n; d -= 1) if (tradingDay(d)) out.push(text(d));
  return out;
}
