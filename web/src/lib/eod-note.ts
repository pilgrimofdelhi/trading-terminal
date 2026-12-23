/**
 * Whose figures the screens, breadth, sectors, health and regime are: worked
 * out live from Dhan's prices (lib/live-market); or a close's, Dhan's taken
 * after the close and provisional until NSE's evening file replaces it (server
 * `dhan_eod.rs`), or NSE's own.
 */
/** The server's `provisional`: the newest day is Dhan's, taken at `at` (epoch ms). */
export interface Provisional {
  source: string;
  day: number;
  at: number;
}

/** The server's `live`: today is in the figures, from quotes taken at `at`. */
export interface Live {
  source: string;
  /** The trading day, UTC midnight. */
  day: number;
  at: number;
  /** The session is open: its figures still move. */
  open: boolean;
  /** Stocks quoted. */
  stocks: number;
  /** Screens a stock can pass only because the day is young. */
  early: string[];
  /** Taken after the close: the whole day's. False after it, while only a reading from the session is there. */
  whole?: boolean;
}

export type MarketState = 'live' | 'starting' | 'closed' | 'off' | 'token-refused' | 'no-session' | 'failed';
/** The server's word on its live figures (`/api/market-live`). */
export interface MarketStatus {
  state: MarketState;
  at: number | null;
  next: number | null;
  message: string | null;
}

/** Live figures older than this are shown as old. */
export const OLD_MS = 3 * 60_000;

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

/** Why there are no live figures, in plain words; null when nothing is known. */
export function whyNotLive(s: MarketStatus | null | undefined): string | null {
  switch (s?.state) {
    case 'starting':
      return 'Live figures are being worked out: they show here by themselves in a moment.';
    case 'closed':
      return 'The market is closed: live figures come back when it opens.';
    case 'off':
      return 'Live figures need Dhan: connect it in Settings.';
    case 'token-refused':
      return 'No live figures: Dhan did not accept its access token, which runs out every day. Renew it in Settings.';
    case 'no-session':
      return s.message ?? 'No live figures yet: too few stocks have traded today.';
    case 'failed':
      return `No live figures: ${s.message ?? 'Dhan’s prices could not be read.'} It is tried again by itself.`;
    default:
      return null;
  }
}

/** The same in a few words, in plain sight: a close shown while the market is open must not pass for today. */
function shortWhy(s: MarketStatus | null | undefined): string {
  switch (s?.state) {
    case 'starting':
      return ' · live figures loading…';
    case 'token-refused':
      return ' · not live: Dhan token expired';
    case 'no-session':
    case 'failed':
      return ' · not live yet';
    default:
      return '';
  }
}

export interface MarketNote {
  text: string;
  tip: string;
  /** A dot before it: lit while live, muted once old; none for a close. */
  dot: 'on' | 'old' | null;
}

/** What a panel says of its figures: `Live 11:42`, `Dhan 15:30 · close pending`, or whose close they are. */
export function marketNote(a: { live: Live | null; provisional: Provisional | null; status?: MarketStatus | null; now: number; error?: string | null }): MarketNote {
  const trouble = a.error ? ` The last refresh failed (${a.error}): these are the figures before it.` : '';
  if (a.live) {
    const at = istHm(a.live.at);
    if (!a.live.open) return { text: `Dhan ${at} · close pending`, tip: `${a.live.whole === false ? `Worked out from Dhan's prices at ${at}, before the close: the day's last ones are not in.` : "Worked out from Dhan's last prices of the day."} The day's official close replaces them when it comes.${trouble}`, dot: null };
    const old = a.now - a.live.at > OLD_MS;
    return {
      text: `Live ${at}`,
      tip: `Worked out from Dhan's live prices of ${a.live.stocks.toLocaleString('en-IN')} stocks at ${at}, today so far included. ${old ? 'Nothing newer has come for more than 3 minutes.' : 'Refreshed every minute.'}${trouble}`,
      dot: old ? 'old' : 'on',
    };
  }
  const why = whyNotLive(a.status);
  return { text: `${eodNote(a.provisional)}${shortWhy(a.status)}`, tip: `${eodTip(a.provisional)}${why ? ` ${why}` : ''}${trouble}`, dot: null };
}
