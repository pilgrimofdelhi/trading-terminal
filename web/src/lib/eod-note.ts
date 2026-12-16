/**
 * Whose close the end-of-day figures (screens, breadth, sectors, health) are
 * of: Dhan's, taken after the close and provisional until NSE's evening file
 * replaces it (server `dhan_eod.rs`), or NSE's own.
 */
/** The server's `provisional`: the newest day is Dhan's, taken at `at` (epoch ms). */
export interface Provisional {
  source: string;
  day: number;
  at: number;
}

/** `15:45`: an instant's time in Mumbai (UTC+5:30). */
function istHm(ms: number): string {
  const m = Math.floor((ms + 330 * 60_000) / 60_000) % 1440;
  return `${String(Math.floor(m / 60)).padStart(2, '0')}:${String(m % 60).padStart(2, '0')}`;
}

/** `Dhan close 15:45 (provisional) · NSE file pending`, or `NSE close`. */
export function eodNote(p: Provisional | null | undefined): string {
  if (!p) return 'NSE close';
  const at = p.at > 0 ? ` ${istHm(p.at)}` : '';
  return `Dhan close${at} (provisional) · NSE file pending`;
}

/** The tip under it. */
export function eodTip(p: Provisional | null | undefined): string {
  return p
    ? "Built from Dhan's quotes after the close. NSE's evening file replaces this day when it comes: its close, and delivery %, which only NSE publishes."
    : "Built from NSE's end-of-day file (Bhavcopy).";
}
