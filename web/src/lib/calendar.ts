/**
 * The board meetings NSE lists from today on (`/api/calendar`, results among
 * them) and its bulk and block deals (`/api/deals`), asked once a while.
 */
export interface Meeting {
  market: string | null;
  ticker: string;
  at: number;
  purpose: string;
  results: boolean;
}
export interface Deal {
  market: string | null;
  ticker: string;
  at: number;
  client: string;
  buy: boolean;
  qty: number;
  price: number;
  kind: 'bulk' | 'block';
}

const FRESH_MS = 15 * 60_000;
let meetings: { at: number; answer: Promise<Meeting[]> } | null = null;
const dealsHeld = new Map<string, { at: number; answer: Promise<Deal[]> }>();

const json = async <T,>(url: string): Promise<T> => {
  const res = await fetch(url);
  const body = await res.json();
  if (!res.ok) throw new Error(body?.error || `the server answered ${res.status}`);
  return body as T;
};

export function calendarOf(): Promise<Meeting[]> {
  if (meetings && Date.now() - meetings.at < FRESH_MS) return meetings.answer;
  const answer = json<{ meetings: Meeting[] }>('/api/calendar').then((b) => b.meetings);
  meetings = { at: Date.now(), answer };
  answer.catch(() => (meetings = null));
  return answer;
}

/** One stock's deals (all kept), or every stock's of the last `days`. */
export function dealsOf(market: string | null, days = 3): Promise<Deal[]> {
  const key = market ?? `days:${days}`;
  const kept = dealsHeld.get(key);
  if (kept && Date.now() - kept.at < FRESH_MS) return kept.answer;
  const answer = json<{ deals: Deal[] }>(market ? `/api/deals?market=${encodeURIComponent(market)}` : `/api/deals?days=${days}`).then((b) => b.deals);
  dealsHeld.set(key, { at: Date.now(), answer });
  answer.catch(() => dealsHeld.delete(key));
  return answer;
}

/** A stock's next results meeting, if NSE lists one. */
export const nextResults = (list: readonly Meeting[], market: string): Meeting | undefined => list.find((m) => m.market === market && m.results);

/** `18 Dec (Fri) · in 4 days` from Mumbai's today. */
export function whenFrom(at: number, now = Date.now()): string {
  const day = (ms: number) => Math.floor((ms + 5.5 * 3_600_000) / 86_400_000);
  const n = Math.floor(at / 86_400_000) - day(now);
  const label = new Date(at).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', weekday: 'short', timeZone: 'UTC' });
  return `${label} · ${n <= 0 ? 'today' : n === 1 ? 'tomorrow' : `in ${n} days`}`;
}

/** ₹ crores of a deal. */
export const dealCrores = (d: Pick<Deal, 'qty' | 'price'>): number => (d.qty * d.price) / 1e7;
