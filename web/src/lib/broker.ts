/**
 * The broker that streams NSE (Dhan): its token, feed and intraday-history
 * download, as `/api/broker/status` tells them (bins/server brokers.rs), and
 * NSE's session (`/api/nse/session`). The owner pastes a fresh access token
 * every morning: `setToken` sends it to the server and nowhere else. The token
 * is never logged, kept in a signal or written to storage in this browser.
 *
 * Read by the top bar's dot (components/BrokerStatus.tsx) and Settings → Broker.
 */
import { createSignal } from 'solid-js';
import { authHeaders, session } from './owner';
import { everyVisible } from './visible-poll';

export type FeedState = 'live' | 'connecting' | 'down' | 'authExpired' | 'idle';

export interface BrokerFeed {
  state: FeedState;
  subscribed?: number;
  reason?: string;
  retryInMs?: number;
}

export type BackfillPhase = 'idle' | 'no-broker' | 'waiting-for-instruments' | 'market-hours' | 'running' | 'waiting-for-token' | 'daily-limit' | 'failing' | 'waiting-for-day';

export interface Backfill {
  running: boolean;
  phase: BackfillPhase;
  done: number;
  total: number;
  current: string | null;
  errors: number;
  skipped: number;
  queued: number;
  lastRun: number | null;
  nextRun: number | null;
  etaSec: number | null;
  /** What the run is on: the broker's days before the bhavcopy's, or 5m/1m bars. */
  stage?: 'daily' | '5m' | '1m' | null;
  /** The year of the window asked for now. */
  year?: number | null;
  /** Requests made today against Dhan's daily allowance. */
  requestsToday?: number;
  /** Markets resting after a refusal of their own, asked again later. */
  resting?: number;
  /** Why the last run stopped as `failing`: Dhan's last refusal. */
  lastError?: string | null;
  /** Waiting for the last session's bars: when Dhan is next asked for them (epoch ms)… */
  nextCheck?: number | null;
  /** …and every how many minutes. `nextRun` is when the download runs again at the latest. */
  checkEveryMin?: number | null;
}

/** The token's automatic renewal (owner only): epoch ms, the error in plain words. */
export interface Renew {
  enabled: boolean;
  lastAttempt: number | null;
  lastOk: number | null;
  lastError: string | null;
  nextAttempt: number | null;
}

export interface Broker {
  id: string;
  name: string;
  configured: boolean;
  /** Whether this browser is signed in as the server's owner: only then are the token and the details told. */
  owner?: boolean;
  token?: { valid: boolean; expiresAt: number | null };
  tokenSource?: 'env' | 'saved' | 'none' | null;
  /** What Dhan last answered of the token in use (a read-only call, at once after a paste, then every 10 min). */
  tokenCheck?: TokenCheck | null;
  caps?: Record<string, unknown>;
  feed?: BrokerFeed | null;
  live?: boolean;
  subscribed?: number;
  wanted?: number;
  max?: number;
  backfill?: Backfill | null;
  renew?: Renew | null;
}

/** `ok`: Dhan takes it; `rejected`: Dhan refused it; `checking`: not asked yet (or Dhan out of reach: `error`); `none`, `expired`. */
export interface TokenCheck {
  state: 'ok' | 'rejected' | 'checking' | 'none' | 'expired';
  at: number | null;
  error: string | null;
}

export interface NseSession {
  state: 'pre-open' | 'open' | 'closed';
  phase: string;
  date: string;
  ist: string;
  tradingDay: boolean;
  holiday?: string;
  special?: string;
  openMs: number | null;
  closeMs: number | null;
  nextOpenMs: number | null;
  nextCloseMs: number | null;
  next: string;
}

const HOUR = 3_600_000;
/** Below this the owner is reminded to paste a new token. */
export const REMIND_MS = 2 * HOUR;
/** Mumbai, minutes east of UTC: NSE's times are written in it. */
export const IST_MIN = 330;

// ---- The pasted text --------------------------------------------------------

/**
 * The token in what was pasted: no spaces or line breaks, no quotes around it,
 * no `Bearer ` or `access-token:` before it.
 */
export function cleanToken(text: string): string {
  let t = text.trim();
  for (let i = 0; i < 4; i++) {
    const before = t;
    t = t.replace(/^(?:bearer|access[-_ ]?token|token)\s*[:=]?\s*/i, '');
    t = t.replace(/^["'`]+|["'`,;]+$/g, '').trim();
    if (t === before) break;
  }
  return t.replace(/\s+/g, '');
}

/** The `exp` of a JWT, epoch ms, when it can be read. */
export function jwtExpiry(token: string): number | null {
  const part = token.split('.')[1];
  if (!part) return null;
  try {
    const b64 = part.replace(/-/g, '+').replace(/_/g, '/');
    const exp = (JSON.parse(atob(b64 + '='.repeat((4 - (b64.length % 4)) % 4))) as { exp?: unknown }).exp;
    return typeof exp === 'number' && Number.isFinite(exp) ? exp * 1000 : null;
  } catch {
    return null;
  }
}

/** Why a cleaned token will not do, in plain words; null when it may. */
export function tokenProblem(token: string, now = Date.now()): string | null {
  if (!token) return 'Paste the token first.';
  if (token.split('.').length !== 3 || token.length < 40) return 'That does not look like a Dhan access token. It is a long code with two dots in it: copy the whole of it again.';
  const exp = jwtExpiry(token);
  if (exp !== null && exp <= now) return 'That token has already expired. Generate a new one on Dhan and paste that.';
  return null;
}

// ---- Words for what the server says ------------------------------------------

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
const WEEKDAYS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
const pad = (n: number) => String(n).padStart(2, '0');
/** `1,540`, the same on every device. */
export const count = (n: number): string => Math.round(n).toLocaleString('en-US');

/** A wall-clock moment `offsetMin` east of UTC: `{ day: '15 Dec', weekday: 'Tue', hm: '19:41' }`. */
export function wall(ms: number, offsetMin: number): { day: string; weekday: string; hm: string } {
  const t = new Date(ms + offsetMin * 60_000);
  return { day: `${t.getUTCDate()} ${MONTHS[t.getUTCMonth()]}`, weekday: WEEKDAYS[t.getUTCDay()]!, hm: `${pad(t.getUTCHours())}:${pad(t.getUTCMinutes())}` };
}

/** Hours a token has left, fractional; null when its expiry is not known. Negative once run out. */
export function hoursLeft(expiresAt: number | null | undefined, now: number): number | null {
  return typeof expiresAt === 'number' ? (expiresAt - now) / HOUR : null;
}

/** `5h left`, `1h 20m left`, `45 min left`, `expired`. */
export function leftText(ms: number): string {
  if (ms <= 0) return 'expired';
  const mins = Math.floor(ms / 60_000);
  if (mins < 60) return `${Math.max(1, mins)} min left`;
  const h = Math.floor(mins / 60);
  return h >= 2 ? `${h}h left` : `${h}h ${mins % 60}m left`;
}

/** `valid until 15 Dec 19:41 · 5h left`, `expired 15 Dec 19:41`, or what is known without an expiry. */
export function untilText(token: Broker['token'], now: number, offsetMin: number): string {
  const at = token?.expiresAt;
  if (typeof at !== 'number') return token?.valid ? 'valid (expiry not known)' : 'no token yet';
  const w = wall(at, offsetMin);
  if (!token?.valid || at <= now) return `expired ${w.day} ${w.hm}`;
  return `valid until ${w.day} ${w.hm} · ${leftText(at - now)}`;
}

/** `today 18:40`, or `14 Dec 18:40` on another day, in the wall clock `offsetMin` east of UTC. */
function dayTime(ms: number, now: number, offsetMin: number): string {
  const w = wall(ms, offsetMin);
  return `${wall(now, offsetMin).day === w.day ? 'today' : w.day} ${w.hm}`;
}

/**
 * The renewal, a line: `Auto-renew: on · renewed today 18:40`, or
 * `Auto-renew failed: reason — paste a new token`. Null from a server that does not renew.
 */
export function renewText(r: Renew | null | undefined, now: number, offsetMin: number): { text: string; failed: boolean } | null {
  if (!r) return null;
  if (!r.enabled) return { text: 'Auto-renew: off · paste a new token each day', failed: false };
  if (r.lastError) return { text: `Auto-renew failed: ${r.lastError} — paste a new token`, failed: true };
  if (typeof r.lastOk === 'number') return { text: `Auto-renew: on · renewed ${dayTime(r.lastOk, now, offsetMin)}`, failed: false };
  if (typeof r.nextAttempt === 'number') return { text: `Auto-renew: on · renews ${dayTime(r.nextAttempt, now, offsetMin)}`, failed: false };
  return { text: 'Auto-renew: on', failed: false };
}

/** The token can no longer be used: none, refused, or run out. Not known (false) to anyone but the owner, bar a refused one. */
export function tokenExpired(b: Broker, now: number): boolean {
  if (b.owner === false) return b.feed?.state === 'authExpired';
  const t = b.token;
  // A feed that refused an older token: Dhan's own answer to the one in use since says more.
  const feedRefused = b.feed?.state === 'authExpired' && b.tokenCheck?.state !== 'ok' && b.tokenCheck?.state !== 'checking';
  return !t?.valid || (typeof t.expiresAt === 'number' && t.expiresAt <= now) || b.tokenCheck?.state === 'rejected' || feedRefused;
}

/** `2 min ago`, `just now`. */
function agoText(ms: number): string {
  const mins = Math.floor(ms / 60_000);
  if (mins < 1) return 'just now';
  if (mins < 60) return `${mins} min ago`;
  return `${Math.floor(mins / 60)}h ago`;
}

/** The token, a line and its tone: working, being checked, rejected, expired, or none. */
export function tokenLine(b: Broker, now: number, offsetMin: number): { tone: Tone | 'dim'; text: string } {
  const t = b.token;
  const c = b.tokenCheck;
  const until = untilText(t, now, offsetMin);
  if (!t?.valid && typeof t?.expiresAt !== 'number') return { tone: 'bear', text: 'No token: paste one below' };
  if (!t?.valid || (typeof t.expiresAt === 'number' && t.expiresAt <= now)) return { tone: 'bear', text: `Token ${until}: paste a new one` };
  if (c?.state === 'rejected') return { tone: 'bear', text: `${c.error || 'Dhan rejected this token'}: paste a new one` };
  if (c?.state === 'ok') return { tone: needsToken(b, now) ? 'warn' : 'bull', text: `Token ✓ working · ${until}${c.at ? ` (checked ${agoText(now - c.at)})` : ''}` };
  if (c?.error) return { tone: 'warn', text: `Token saved, not confirmed: ${c.error} · ${until}` };
  return { tone: 'dim', text: `Token saved, checking with Dhan… · ${until}` };
}

/** Whether the paste box shows open: no token, or one rejected, expired or running out; else behind "Replace token". */
export function pasteOpen(b: Broker, now: number): boolean {
  return needsToken(b, now) || b.tokenCheck?.state === 'rejected';
}

/** Whether to nudge the owner to paste a new token: expired, or under two hours left. */
export function needsToken(b: Broker, now: number): boolean {
  if (!b.configured || b.owner === false) return false;
  if (tokenExpired(b, now)) return true;
  const at = b.token?.expiresAt;
  return typeof at === 'number' && at - now < REMIND_MS;
}

export type Tone = 'bull' | 'warn' | 'bear';

export interface Light {
  tone: Tone;
  /** The top bar's words: `Dhan live`. */
  label: string;
  /** Said after the label where there is room: `market closed`. */
  note?: string;
  /** The hover tip. */
  tip: string;
  /** Show the reminder badge. */
  remind: boolean;
}

/** The top bar's dot; null with no broker set up. */
export function lightOf(b: Broker | null | undefined, now: number): Light | null {
  if (!b?.configured) return null;
  const remind = needsToken(b, now);
  const feed = b.feed;
  if (tokenExpired(b, now)) {
    const none = !b.token?.expiresAt && b.tokenSource === 'none';
    if (b.owner !== false && b.token?.valid && b.tokenCheck?.state === 'rejected') return { tone: 'bear', label: 'Dhan token rejected', tip: `${b.tokenCheck.error || 'Dhan rejected the token'}. Click to paste a new access token.`, remind };
    if (b.owner === false) return { tone: 'bear', label: 'Dhan token expired', tip: 'Live NSE prices are stopped until the server’s owner pastes a new access token', remind };
    return { tone: 'bear', label: none ? 'Dhan needs a token' : 'Dhan token expired', tip: 'Live NSE prices are stopped. Click to paste a new access token.', remind };
  }
  const soon = remind ? ` The token expires soon (${leftText((b.token?.expiresAt ?? now) - now)}). Paste a new one.` : '';
  if (feed?.state === 'down') return { tone: 'bear', label: `Dhan down: ${feed.reason || 'no connection'}`, tip: `The live feed dropped${feed.retryInMs ? `. Trying again in ${Math.ceil(feed.retryInMs / 1000)} s` : ''}.${soon}`, remind };
  if (feed?.state === 'live') {
    const n = feed.subscribed ?? b.subscribed ?? 0;
    return { tone: 'bull', label: 'Dhan live', tip: `Live NSE prices: ${count(n)} stocks streaming${b.max ? ` (up to ${count(b.max)})` : ''}.${soon}`, remind };
  }
  if (feed?.state === 'idle') return { tone: 'warn', label: 'Dhan idle', note: 'market closed', tip: `The market is closed. The live feed starts again when it opens.${soon}`, remind };
  return { tone: 'warn', label: 'Dhan connecting', tip: `Connecting to Dhan's live feed…${soon}`, remind };
}

/** The feed, a line. */
export function feedText(b: Broker): string {
  const f = b.feed;
  if (!f) return 'Starting…';
  switch (f.state) {
    case 'live':
      return `Live · ${count(f.subscribed ?? b.subscribed ?? 0)} stocks streaming${b.max ? ` (up to ${count(b.max)})` : ''}`;
    case 'connecting':
      return 'Connecting…';
    case 'idle':
      return 'Resting while the market is closed';
    case 'authExpired':
      return 'Stopped: Dhan refused the token. Paste a new one.';
    case 'down':
      return `Down: ${f.reason || 'no connection'}${f.retryInMs ? ` · retrying in ${Math.ceil(f.retryInMs / 1000)} s` : ''}`;
  }
  return f.state;
}

/** `in 17h 45m`, `in 25 min`, `in 2d 21h`. */
function inText(ms: number): string {
  const mins = Math.max(0, Math.round(ms / 60_000));
  if (mins < 60) return `in ${mins} min`;
  const h = Math.floor(mins / 60);
  return h < 24 ? `in ${h}h ${pad(mins % 60)}m` : `in ${Math.floor(h / 24)}d ${h % 24}h`;
}

/** `Market open · closes 15:30`, `Closed · opens Tue 09:15 (in 17h 45m)`, in Mumbai's time. */
export function sessionText(s: NseSession | null | undefined, now: number): string {
  if (!s) return '…';
  if (s.state === 'open') return s.closeMs ? `Market open · closes ${wall(s.closeMs, IST_MIN).hm}` : 'Market open';
  if (s.state === 'pre-open') return s.openMs ? `Pre-open · opens ${wall(s.openMs, IST_MIN).hm}` : 'Pre-open';
  const why = s.holiday ? `Closed (${s.holiday})` : 'Closed';
  if (!s.nextOpenMs) return why;
  const w = wall(s.nextOpenMs, IST_MIN);
  const today = wall(now, IST_MIN).day === w.day;
  return `${why} · opens ${today ? 'today' : w.weekday} ${w.hm} (${inText(s.nextOpenMs - now)})`;
}

/** `~25 min left`, `~1h 10m left`, `under a minute left`. */
export function etaText(sec: number): string {
  if (sec < 60) return 'under a minute left';
  const mins = Math.round(sec / 60);
  return mins < 60 ? `~${mins} min left` : `~${Math.floor(mins / 60)}h ${pad(mins % 60)}m left`;
}

/** The intraday-history download, a line and how far along (0–1) when it is running. */
export function backfillText(b: Backfill | null | undefined): { text: string; part: number | null } | null {
  if (!b) return null;
  if (b.running || b.phase === 'running') {
    const part = b.total > 0 ? Math.min(1, b.done / b.total) : null;
    const of = b.total > 0 ? ` ${count(b.done)}/${count(b.total)}` : '';
    const what = b.stage === 'daily' ? 'Downloading full history: daily bars before 2018' : b.stage ? `Downloading full history: ${b.stage === '1m' ? '1-min' : '5-min'}${b.year ? ` ${b.year}` : ''}` : 'Downloading intraday history';
    return { text: `${what}${of.replace(' ', ' · ')}${b.etaSec != null ? ` · ${etaText(b.etaSec)}` : ''}`, part };
  }
  const queued = b.queued > 0 ? ` · ${count(b.queued)} chart${b.queued === 1 ? '' : 's'} waiting` : '';
  switch (b.phase) {
    case 'waiting-for-token':
      return { text: `History download paused: waiting for a new token${queued}`, part: null };
    case 'daily-limit':
      return { text: `History download paused: Dhan's requests for today are used up, on again after midnight${queued}`, part: null };
    case 'market-hours':
      return { text: `History download resumes after the market closes${queued}`, part: null };
    case 'no-broker':
      return { text: `History download waits for Dhan to connect${queued}`, part: null };
    case 'waiting-for-instruments':
      return { text: `History download is getting ready…${queued}`, part: null };
    case 'waiting-for-day':
      if (b.nextCheck) {
        const every = b.checkEveryMin ? ` every ${b.checkEveryMin} minute${b.checkEveryMin === 1 ? '' : 's'}` : '';
        return { text: `History download: waiting for Dhan to publish the last session's bars — checking${every} (next check ${wall(b.nextCheck, IST_MIN).hm})${queued}`, part: null };
      }
      return { text: `History download: waiting for Dhan to publish the last session's bars — trying again${b.nextRun ? ` at ${wall(b.nextRun, IST_MIN).hm}` : ' soon'}${queued}`, part: null };
    case 'failing':
      return { text: `History download paused: Dhan refuses requests${b.lastError ? ` (${b.lastError.replace(/^broker error /, '')})` : ''}, trying again in 15 min${queued}`, part: null };
  }
  // Markets left to ask again: not up to date while any are.
  if (b.resting) {
    return { text: `History download: ${count(b.resting)} market${b.resting === 1 ? '' : 's'} to ask again later${queued}`, part: null };
  }
  return { text: `History up to date${queued}`, part: null };
}

/** The server's words for a refused token, in plain ones. */
export function saveError(status: number, message: string): string {
  if (status === 0) return 'The Stonky server is not reachable. Check it is running, then try again.';
  if (status === 401) return 'Sign in first (Settings → Account): only the server owner’s signed-in account can set the token.';
  if (status === 403) return 'Only this server’s owner can set the token (the account named in TRADOOR_OWNER, or local mode’s account).';
  if (status === 404) return 'Dhan is not set up on this server: add your Client ID to the .env file first.';
  if (status === 400) return `Dhan's token was not accepted: it could not be read or has already expired. Copy the whole token again${message ? ` (${message})` : ''}.`;
  return `The token was not saved${message ? `: ${message}` : ''}. Try again in a minute.`;
}

// ---- The live state ---------------------------------------------------------

const POLL_MS = 30_000;
const [broker, setBroker] = createSignal<Broker | null>(null);
const [nse, setNse] = createSignal<NseSession | null>(null);
const [now, setNow] = createSignal(Date.now());
const [loaded, setLoaded] = createSignal(false);

/** Dhan as the server last told it; null before the first answer or when unreachable. */
export { broker, loaded, now, nse };

let users = 0;
let stop: (() => void) | null = null;
let asking: Promise<void> | null = null;

/** Ask the server now (at most one question at a time). */
export function refresh(): Promise<void> {
  asking ??= (async () => {
    try {
      // Signed in, the owner is told the token's state too; signed out, no id is sent (local mode would refuse it).
      const res = await fetch('/api/broker/status', { headers: session() ? authHeaders() : {} });
      const body = (await res.json()) as { brokers?: Broker[] };
      const d = body.brokers?.find((b) => b.id === 'dhan') ?? body.brokers?.[0] ?? null;
      setBroker(d);
      if (d?.configured) {
        const s = await fetch('/api/nse/session').then((r) => (r.ok ? (r.json() as Promise<NseSession>) : null));
        setNse(s);
      }
    } catch {
      // The server is away: what was known stands until it answers again.
    } finally {
      setNow(Date.now());
      setLoaded(true);
      asking = null;
    }
  })();
  return asking;
}

/** Keep the state fresh while anything shows it: every 30 s on screen, and on focus. Returns the release. */
export function watchBroker(): () => void {
  if (users++ === 0) {
    void refresh();
    const off = everyVisible(() => void refresh(), POLL_MS);
    const focus = () => void refresh();
    addEventListener('focus', focus);
    stop = () => {
      off();
      removeEventListener('focus', focus);
    };
  }
  let done = false;
  return () => {
    if (done) return;
    done = true;
    if (--users === 0) {
      stop?.();
      stop = null;
    }
  };
}

export type SaveResult = { ok: true; expiresAt: number | null } | { ok: false; message: string };

/**
 * Send a pasted token to the server for broker `id`. The text is cleaned and
 * checked first; it goes to the server only, and is kept nowhere here.
 */
export async function setToken(text: string, id = 'dhan'): Promise<SaveResult> {
  const token = cleanToken(text);
  const problem = tokenProblem(token);
  if (problem) return { ok: false, message: problem };
  let res: Response;
  try {
    res = await fetch(`/api/broker/${encodeURIComponent(id)}/token`, { method: 'PUT', headers: { ...authHeaders(), 'content-type': 'text/plain' }, body: token });
  } catch {
    return { ok: false, message: saveError(0, '') };
  }
  const body = (await res.json().catch(() => null)) as { valid?: boolean; expiresAt?: number | null; error?: string } | null;
  if (!res.ok) return { ok: false, message: saveError(res.status, typeof body?.error === 'string' ? body.error : '') };
  void refresh();
  // The server asks Dhan at once: its answer is in the status a moment later.
  for (const ms of [1500, 4000, 8000]) setTimeout(() => void refresh(), ms);
  if (body?.valid === false) return { ok: false, message: saveError(400, '') };
  return { ok: true, expiresAt: typeof body?.expiresAt === 'number' ? body.expiresAt : null };
}
