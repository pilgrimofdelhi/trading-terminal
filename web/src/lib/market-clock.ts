/**
 * NSE's session in Mumbai time: pre-open 09:00–09:15, the market 09:15–15:30,
 * Monday to Friday. Exchange holidays are not known here: on one it reads
 * "open" by the clock while nothing trades.
 */
const IST_MS = 5.5 * 3_600_000;

export type Session = 'pre-open' | 'open' | 'closed';

export function sessionAt(ms: number): { state: Session; ist: string; next: string } {
  const t = new Date(ms + IST_MS);
  const day = t.getUTCDay();
  const mins = t.getUTCHours() * 60 + t.getUTCMinutes();
  const weekday = day >= 1 && day <= 5;
  const state: Session = weekday && mins >= 540 && mins < 555 ? 'pre-open' : weekday && mins >= 555 && mins < 930 ? 'open' : 'closed';
  const pad = (n: number) => String(n).padStart(2, '0');
  const ist = `${pad(t.getUTCHours())}:${pad(t.getUTCMinutes())}`;
  // The next 09:15 on a weekday.
  let next = '';
  if (state === 'closed') {
    const d = new Date(Date.UTC(t.getUTCFullYear(), t.getUTCMonth(), t.getUTCDate()));
    if (!weekday || mins >= 555) d.setUTCDate(d.getUTCDate() + 1);
    while (d.getUTCDay() === 0 || d.getUTCDay() === 6) d.setUTCDate(d.getUTCDate() + 1);
    const opens = d.getTime() + 555 * 60_000 - IST_MS;
    const left = Math.max(0, opens - ms);
    const h = Math.floor(left / 3_600_000);
    const m = Math.floor((left % 3_600_000) / 60_000);
    next = `${d.toLocaleDateString('en-IN', { weekday: 'short', timeZone: 'UTC' })} 09:15 · in ${h}h ${pad(m)}m`;
  }
  return { state, ist, next };
}
