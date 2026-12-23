/**
 * The one tradebook every part of the page reads: Holdings' Realised, Reconcile
 * and XIRR, and the buy and sell marks on the charts. The owner's is kept on
 * the server (`/api/tradebook`, bins/server tradebook.rs), so a file is given
 * once and shows on every browser he signs in from; for anyone else, or signed
 * out, it stays in this browser as it always did.
 *
 * Trades this browser kept from before are sent up once, and taken from the
 * browser only when the server says it holds them: cut short, the next load
 * sends them again and the server knows each one it already has.
 */
import { createMemo, createRoot, createSignal } from 'solid-js';
import { authHeaders } from './owner';
import { readPref } from './prefs';
import { fyOf, loadTrades, mergeTrades, readTradebook, rowOf, saveTrades, tradeOf, type Trade, type TradeRow } from './tradebook';
import { readContext, type Context } from './trade-context';
import { Isins } from './trade-marks';

const KEY = 'tradebook';

/** Where the trades are: asked for, on the server, in this browser, or on a server that did not answer. */
export type Where = 'loading' | 'server' | 'browser' | 'unknown';

export interface Kept {
  where: Where;
  trades: Trade[];
  /** What is wrong, in words: a file the server could not read, or no answer. */
  trouble: string | null;
}

const [kept, setKept] = createSignal<Kept>({ where: 'loading', trades: [], trouble: null });
export { kept as tradebookKept };
export const tradebook = (): Trade[] => kept().trades;

type Answer = { trades?: TradeRow[]; trouble?: string | null; read?: number; added?: number; already?: number; changed?: number; rejected?: number; total?: number };
type Asked = { ok: true; value: Answer } | { ok: false; status: number; text: string };

/** One question to the server; its own words for a refusal, never a throw. */
async function ask(method: 'GET' | 'POST' | 'DELETE', trades?: Trade[]): Promise<Asked> {
  try {
    const res = await fetch('/api/tradebook', { method, headers: { ...authHeaders(), ...(trades ? { 'content-type': 'application/json' } : {}) }, ...(trades ? { body: JSON.stringify({ trades: trades.map(rowOf) }) } : {}) });
    const text = await res.text();
    let value: (Answer & { error?: string }) | null = null;
    try {
      value = JSON.parse(text);
    } catch {
      // Not this server's words: a proxy's page, or an older server's.
    }
    if (res.ok && value && typeof value === 'object') return { ok: true, value };
    return { ok: false, status: res.ok ? 404 : res.status, text: value?.error ?? (res.status === 413 ? 'the file is too large for the server' : `the server answered ${res.status}`) };
  } catch {
    return { ok: false, status: 0, text: 'the server did not answer' };
  }
}

/** The most of a request's body: under the 1 MB many a proxy in front of a server stops at. */
const BATCH = 900_000;

/**
 * Rows in lists small enough to send. The server matches a file's rows to its trades day by day, and must see
 * a day's together to tell two fills alike from one sent twice: a day is never divided, whatever its size.
 */
export function batchesOf(trades: readonly Trade[], most = BATCH): Trade[][] {
  const days = new Map<string, { rows: Trade[]; size: number }>();
  for (const t of trades) {
    const day = days.get(t.date) ?? { rows: [], size: 0 };
    day.rows.push(t);
    day.size += JSON.stringify(rowOf(t)).length + 1;
    days.set(t.date, day);
  }
  const out: Trade[][] = [];
  let size = Infinity;
  for (const day of days.values()) {
    if (size + day.size > most) {
      out.push([]);
      size = 0;
    }
    for (const t of day.rows) out.at(-1)!.push(t);
    size += day.size;
  }
  return out;
}

/** Trades sent up, a batch at a time; stops at the first refused, `sent` being how many went before it. */
async function send(trades: readonly Trade[]): Promise<{ sum: Required<Pick<Answer, 'read' | 'added' | 'already' | 'changed' | 'rejected'>>; sent: number; refused: { status: number; text: string } | null }> {
  const sum = { read: 0, added: 0, already: 0, changed: 0, rejected: 0 };
  let sent = 0;
  for (const batch of batchesOf(trades)) {
    const got = await ask('POST', batch);
    if (!got.ok) return { sum, sent, refused: got };
    for (const k of Object.keys(sum) as (keyof typeof sum)[]) sum[k] += got.value[k] ?? 0;
    sent += batch.length;
  }
  return { sum, sent, refused: null };
}

/** Refused for who is asking, or a server with no tradebook of its own: this browser keeps it. */
const browserKeeps = (status: number): boolean => status === 401 || status === 403 || status === 404 || status === 405;

/** Every tab reads again when one of them changes the tradebook. */
const others = typeof BroadcastChannel === 'undefined' ? null : new BroadcastChannel('tradoor-tradebook');
// A test's run ends with it open; a browser has no such method.
(others as unknown as { unref?(): void } | null)?.unref?.();
const tell = () => others?.postMessage('changed');

let loading: Promise<void> | null = null;
let loaded = false;

async function read(): Promise<void> {
  const got = await ask('GET');
  if (!got.ok) {
    const mine = loadTrades();
    if (browserKeeps(got.status)) setKept({ where: 'browser', trades: mine, trouble: null });
    // What was read before stays on screen; before that, what this browser holds.
    else setKept((k) => ({ where: k.where === 'server' ? 'server' : 'unknown', trades: k.trades.length ? k.trades : mine, trouble: `Your tradebook could not be read: ${got.text}.` }));
    loaded = browserKeeps(got.status);
    return;
  }
  loaded = true;
  const raw = readPref(KEY);
  const mine = loadTrades();
  if (mine.length) {
    // From before the server kept them: up, then out of the browser once it says it has every one.
    const up = await send(mine);
    const done = !up.refused && up.sum.read === mine.length && !up.sum.rejected;
    if (done && readPref(KEY) === raw) saveTrades([]);
    const again = up.sent ? await ask('GET') : got;
    const v = again.ok ? again.value : got.value;
    const here = (v.trades ?? []).map(tradeOf);
    setKept({ where: 'server', trades: done ? here : mergeTrades(mine, here), trouble: done ? (v.trouble ?? null) : `The trades this browser kept could not be moved to the server${up.refused ? ` (${up.refused.text})` : ''}: they are still here, and are tried again when the page next loads.` });
    if (done) tell();
    return;
  }
  setKept({ where: 'server', trades: (got.value.trades ?? []).map(tradeOf), trouble: got.value.trouble ?? null });
}

/** The tradebook asked for once; again after a failure, or when `fresh`. */
export function loadTradebook(fresh = false): Promise<void> {
  if (loading && !fresh) return loading;
  if (loaded && !fresh) return Promise.resolve();
  const run = (loading ?? Promise.resolve()).then(read).finally(() => {
    if (loading === run) loading = null;
  });
  return (loading = run);
}

if (others) others.onmessage = () => void loadTradebook(true);
if (typeof addEventListener === 'function')
  addEventListener('storage', (e: Event) => {
    // Another tab of a browser that keeps its own.
    if ((e as StorageEvent).key === `tradoor:${KEY}` && kept().where === 'browser') setKept({ where: 'browser', trades: loadTrades(), trouble: null });
  });

// ---------------------------------------------------------------- the charts behind it

/** What the server said of the tradebook's charts: asked for, here, not to be had, or not for a tradebook kept in this browser. */
export type ContextAsked = { state: 'loading' } | { state: 'ok'; context: Context } | { state: 'failed'; why: string } | { state: 'browser' };

const [asked, setAsked] = createSignal<ContextAsked>({ state: 'loading' });
export { asked as contextAsked };
/** The server's word on the trades shown, or null while there is none. */
export const tradebookContext = (): Context | null => {
  const a = asked();
  return a.state === 'ok' ? a.context : null;
};
/** The trades it was last asked for. */
let askedFor: Trade[] | null = null;

/** The context of the trades kept, asked for once for each tradebook however many views want it; again when `fresh`. */
export async function loadContext(fresh = false): Promise<void> {
  const { where, trades } = kept();
  if (where === 'loading' || !trades.length || (trades === askedFor && !fresh)) return;
  askedFor = trades;
  if (where === 'browser') return void setAsked({ state: 'browser' });
  setAsked({ state: 'loading' });
  let got: ContextAsked;
  try {
    const res = await fetch('/api/tradebook/context', { headers: authHeaders() });
    const raw = (await res.json().catch(() => null)) as { error?: string } | null;
    const context = res.ok ? readContext(raw) : null;
    got = context ? { state: 'ok', context } : { state: 'failed', why: raw?.error ?? `the server answered ${res.status}` };
  } catch {
    got = { state: 'failed', why: 'the server did not answer' };
  }
  // The tradebook changed meanwhile: the later asking's answer is the one.
  if (askedFor === trades) setAsked(got);
}

// ---------------------------------------------------------------- the listed stocks

const [isins, setIsins] = createSignal(new Isins());
export { isins };
let asking: Promise<Isins> | null = null;

/** Every listed stock's ISIN, asked for once there are trades to match. */
export function loadIsins(): Promise<Isins> {
  return (asking ??= fetch('/api/isins')
    .then(async (res) => {
      if (!res.ok) throw new Error(String(res.status));
      const got = new Isins(await res.json());
      setIsins(got);
      // A server still reading its lists: the next chart asks again.
      if (!got.size) asking = null;
      return got;
    })
    .catch(() => {
      // Symbols alone match meanwhile; the next chart asks again.
      asking = null;
      return isins();
    }));
}

// ---------------------------------------------------------------- importing

/** One file's result, in words. */
export interface FileResult {
  name: string;
  ok: boolean;
  text: string;
}

const n = (v: number) => v.toLocaleString('en-IN');
const count = (v: number, one: string, many = `${one}s`) => `${n(v)} ${v === 1 ? one : many}`;

/** What a file brought: `731 trades read: 12 new, 719 already here. 3 futures and options rows skipped.` */
export function importWords(r: { read: number; added: number; already: number; changed: number; derivatives: number; unread: number; strange?: { trades: number; stocks: number } }): string {
  const parts = [r.added ? `${n(r.added)} new` : 'none new', r.already ? `${n(r.already)} already here` : '', r.changed ? `${n(r.changed)} corrected by this file` : ''].filter(Boolean);
  return [
    `${count(r.read, 'trade')} read: ${parts.join(', ')}.`,
    r.strange?.trades ? `${count(r.strange.trades, 'trade')} on ${count(r.strange.stocks, 'stock')} with no chart here.` : '',
    r.derivatives ? `${count(r.derivatives, 'futures, options or other non-share row')} skipped.` : '',
    r.unread ? `${count(r.unread, 'row')} could not be read.` : '',
  ]
    .filter(Boolean)
    .join(' ');
}

/** The trades on stocks this server has no chart for; none where the list is not in. */
export function strangeTo(list: readonly Trade[], known: Isins): { trades: number; stocks: number } {
  if (known.size === 0) return { trades: 0, stocks: 0 };
  const out = list.filter((t) => !known.lists(t));
  return { trades: out.length, stocks: new Set(out.map((t) => t.isin || t.symbol)).size };
}

const [importing, setImporting] = createSignal(false);
export { importing as tradebookImporting };

/** Files read in, one after another: a bad one says so and the rest go on. */
export async function importTradebooks(files: readonly File[]): Promise<FileResult[]> {
  if (!files.length || importing()) return [];
  setImporting(true);
  const out: FileResult[] = [];
  let changed = false;
  try {
    await loadTradebook();
    const known = await loadIsins();
    for (const f of files) {
      const say = (ok: boolean, text: string) => out.push({ name: f.name, ok, text });
      try {
        const got = readTradebook(await f.text());
        if (!got.trades.length) {
          say(false, got.derivatives ? 'Only futures, options or other non-share rows in it. Choose the Equity tradebook: Console → Reports → Tradebook → Equity.' : 'No trades in it.');
          continue;
        }
        const more = { derivatives: got.derivatives, strange: strangeTo(got.trades, known) };
        if (kept().where !== 'browser') {
          const { sum, sent, refused } = await send(got.trades);
          if (sent) changed = true;
          if (!refused) {
            const { read, added, already, changed: fixed, rejected } = sum;
            say(true, importWords({ read: read - rejected, added, already, changed: fixed, unread: got.unread + rejected, ...more }));
            continue;
          }
          if (sent) {
            say(false, `Only the first ${n(sent)} of ${n(got.trades.length)} trades were saved: ${refused.text}. Choose the file again for the rest; none will be there twice.`);
            continue;
          }
          if (!browserKeeps(refused.status)) {
            say(false, `Not imported: ${refused.text}. Nothing was added; try again.`);
            continue;
          }
          setKept({ where: 'browser', trades: loadTrades(), trouble: null });
        }
        const before = loadTrades();
        const all = mergeTrades(before, got.trades);
        saveTrades(all);
        if (loadTrades().length !== all.length) {
          saveTrades(before);
          say(false, 'Not imported: this browser has no room to keep it.');
          continue;
        }
        setKept({ where: 'browser', trades: all, trouble: null });
        const added = all.length - before.length;
        say(true, importWords({ read: got.trades.length, added, already: got.trades.length - added, changed: 0, unread: got.unread, ...more }));
      } catch (e) {
        say(false, e instanceof Error ? e.message : 'The file could not be read.');
      }
    }
    if (changed) {
      await loadTradebook(true);
      tell();
    }
  } finally {
    setImporting(false);
  }
  return out;
}

/** Every trade forgotten, where they are kept; why not, if not. */
export async function forgetTradebook(): Promise<string | null> {
  if (kept().where !== 'browser') {
    const got = await ask('DELETE');
    if (!got.ok) return got.text;
  }
  saveTrades([]);
  setKept((k) => ({ where: k.where, trades: [], trouble: null }));
  tell();
  return null;
}

// ---------------------------------------------------------------- what is kept, told

/** Every financial year from the first trade's to the last's, newest first, with how many trades: 0 for one with none. */
export function yearsOf(trades: readonly Trade[]): { fy: string; trades: number }[] {
  const by = new Map<string, number>();
  for (const t of trades) by.set(fyOf(t.date), (by.get(fyOf(t.date)) ?? 0) + 1);
  const starts = [...by.keys()].map((y) => Number(y.slice(2, 6)));
  if (!starts.length) return [];
  const out: { fy: string; trades: number }[] = [];
  for (let y = Math.max(...starts); y >= Math.min(...starts); y -= 1) {
    const fy = fyOf(`${y}-04-01`);
    out.push({ fy, trades: by.get(fy) ?? 0 });
  }
  return out;
}

/** The trades kept, told once for whoever shows it. */
export const tradebookFacts = createRoot(() =>
  createMemo(() => {
    const list = tradebook();
    let [first, last] = ['', ''];
    for (const t of list) {
      if (!first || t.date < first) first = t.date;
      if (t.date > last) last = t.date;
    }
    return { trades: list.length, first, last, years: yearsOf(list) };
  }),
);
