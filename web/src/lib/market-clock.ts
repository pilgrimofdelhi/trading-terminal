/**
 * NSE's session in Mumbai time: pre-open 09:00–09:15, the market 09:15–15:30,
 * Monday to Friday, but on NSE's trading holidays.
 */
const IST_MS = 5.5 * 3_600_000;

/**
 * NSE's weekday trading holidays (equities), `YYYY-MM-DD` and the occasion.
 * 2026 from NSE's list as brokers publish it (Zerodha, Angel One, Upstox,
 * Kotak); 2027 tentative — the dates at least three brokers agree on before
 * NSE's own circular (due in December 2026): replace them with NSE's once it
 * is out. Kept in step with NSE_HOLIDAYS in crates/brokers/src/clock.rs.
 */
export const NSE_HOLIDAYS: Record<string, string> = {
  '2026-01-15': 'Municipal elections (Maharashtra)',
  '2026-01-26': 'Republic Day',
  '2026-03-03': 'Holi',
  '2026-03-26': 'Shri Ram Navami',
  '2026-03-31': 'Shri Mahavir Jayanti',
  '2026-04-03': 'Good Friday',
  '2026-04-14': 'Dr. Baba Saheb Ambedkar Jayanti',
  '2026-05-01': 'Maharashtra Day',
  '2026-05-28': 'Bakri Id',
  '2026-06-26': 'Muharram',
  '2026-09-14': 'Ganesh Chaturthi',
  '2026-10-02': 'Mahatma Gandhi Jayanti',
  '2026-10-20': 'Dussehra',
  '2026-11-10': 'Diwali Balipratipada',
  '2026-11-24': 'Prakash Gurpurb Sri Guru Nanak Dev',
  '2026-12-25': 'Christmas',
  // 2027: until NSE's circular (not out as of 19 Dec 2026), the weekday
  // closures that at least three broker/market sites agree on: Choice
  // Broking, Pocketful, Alice Blue, aoccalculator.in, beinoptions.com and
  // wellstrack.com (URLs and dissents in docs/market-calendar-2027.md).
  // "(tentative)": a lunar date some calendars put a day apart.
  '2027-01-26': 'Republic Day',
  '2027-03-10': 'Id-ul-Fitr (tentative)',
  '2027-03-22': 'Holi (tentative)',
  '2027-03-26': 'Good Friday',
  '2027-04-14': 'Dr. Baba Saheb Ambedkar Jayanti',
  '2027-04-15': 'Shri Ram Navami',
  '2027-04-19': 'Shri Mahavir Jayanti',
  '2027-05-17': 'Bakri Id (tentative)',
  '2027-06-16': 'Muharram (tentative)',
  '2027-10-29': 'Diwali Laxmi Pujan',
};

/** The holiday a day (days since the epoch, Mumbai's) is, if one. */
export function holidayOn(day: number): string | undefined {
  return NSE_HOLIDAYS[new Date(day * 86_400_000).toISOString().slice(0, 10)];
}

export type Session = 'pre-open' | 'open' | 'closed';

export function sessionAt(ms: number): { state: Session; ist: string; next: string; holiday?: string } {
  const t = new Date(ms + IST_MS);
  const day = t.getUTCDay();
  const mins = t.getUTCHours() * 60 + t.getUTCMinutes();
  const holiday = holidayOn(Math.floor((ms + IST_MS) / 86_400_000));
  const weekday = day >= 1 && day <= 5 && !holiday;
  const state: Session = weekday && mins >= 540 && mins < 555 ? 'pre-open' : weekday && mins >= 555 && mins < 930 ? 'open' : 'closed';
  const pad = (n: number) => String(n).padStart(2, '0');
  const ist = `${pad(t.getUTCHours())}:${pad(t.getUTCMinutes())}`;
  // The next 09:15 on a weekday.
  let next = '';
  if (state === 'closed') {
    const d = new Date(Date.UTC(t.getUTCFullYear(), t.getUTCMonth(), t.getUTCDate()));
    if (!weekday || mins >= 555) d.setUTCDate(d.getUTCDate() + 1);
    while (d.getUTCDay() === 0 || d.getUTCDay() === 6 || holidayOn(Math.floor(d.getTime() / 86_400_000))) d.setUTCDate(d.getUTCDate() + 1);
    const opens = d.getTime() + 555 * 60_000 - IST_MS;
    const left = Math.max(0, opens - ms);
    const h = Math.floor(left / 3_600_000);
    const m = Math.floor((left % 3_600_000) / 60_000);
    next = `${d.toLocaleDateString('en-IN', { weekday: 'short', timeZone: 'UTC' })} 09:15 · in ${h}h ${pad(m)}m`;
  }
  return holiday ? { state, ist, next, holiday } : { state, ist, next };
}
