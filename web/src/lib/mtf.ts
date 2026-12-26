/**
 * The MTF (margin trading facility) list: which NSE stocks the broker funds,
 * and at what leverage (bins/server mtf.rs). The server reads Dhan's daily
 * instrument list (a stock with `MTF_LEVERAGE` above 1×), or an account
 * uploads its broker's list in Settings → Trading.
 */
/** A stock on the list: `leverage` 4.5 means the broker funds 4.5× the margin (≈22% margin). */
export interface MtfStock {
  ticker: string;
  leverage: number | null;
}

export interface MtfList {
  /** The IST day it was saved, `YYYY-MM-DD`; null with no list on the server. */
  asOf: string | null;
  /** `dhan` (read daily from Dhan's instrument list) or `upload`. */
  source: string | null;
  count: number;
  /** By market, `index:M_M_NS`. */
  byMarket: Map<string, MtfStock>;
}

export interface MtfUpload {
  asOf: string;
  count: number;
  matched: number;
  unmatched: string[];
  unmatchedCount: number;
  skipped: number;
  format: string;
}

/** NSE's ticker as the app's symbol: `M&M` → `M_M_NS` (bins/server bhavcopy.rs `symbol_of`). */
export const tickerSymbol = (ticker: string): string => `${ticker.toUpperCase().replace(/[^A-Z0-9]/g, '_')}_NS`;

/** The server's answer as a list; anything unreadable is left out. */
export function parseMtf(body: unknown): MtfList {
  const b = (body ?? {}) as { asOf?: unknown; source?: unknown; stocks?: unknown };
  const byMarket = new Map<string, MtfStock>();
  const stocks = b.stocks && typeof b.stocks === 'object' ? (b.stocks as Record<string, unknown>) : {};
  for (const [ticker, v] of Object.entries(stocks)) {
    const e = (v ?? {}) as { leverage?: unknown; symbol?: unknown };
    const symbol = typeof e.symbol === 'string' && e.symbol ? e.symbol : tickerSymbol(ticker);
    const leverage = typeof e.leverage === 'number' && Number.isFinite(e.leverage) && e.leverage > 0 ? e.leverage : null;
    byMarket.set(`index:${symbol}`, { ticker, leverage });
  }
  return { asOf: typeof b.asOf === 'string' ? b.asOf : null, source: typeof b.source === 'string' ? b.source : null, count: byMarket.size, byMarket };
}

/** A leverage as the chip shows it: `4.5×`, `5×`. */
export const leverageText = (x: number): string => `${Math.round(x * 10) / 10}×`;

/** The margin the broker asks for at a leverage, as a whole percent: 4.5× → 22%. */
export const marginPct = (x: number): number => Math.round(100 / x);

/**
 * What the badge says of a market: null when there is nothing to say (not an
 * NSE stock, or no list on the server), else whether it is on the list.
 */
export function mtfOf(list: MtfList | null | undefined, market: string): { on: boolean; leverage: number | null } | null {
  if (!list || list.count === 0 || !market.startsWith('index:') || !market.endsWith('_NS')) return null;
  const hit = list.byMarket.get(market);
  return { on: !!hit, leverage: hit?.leverage ?? null };
}

/** The chip's words and its tip. */
export function mtfChip(state: { on: boolean; leverage: number | null }, list: MtfList): { on: boolean; text: string; tip: string } {
  const from = list.source === 'dhan' ? 'Dhan’s MTF list' : 'the uploaded MTF list';
  const day = list.asOf ? ` of ${list.asOf}` : '';
  if (!state.on) return { on: false, text: 'MTF ✗', tip: `This stock is not on ${from}${day}. You can buy it for delivery with cash, but without margin funding.` };
  const lev = state.leverage;
  return {
    on: true,
    text: lev ? `MTF ✓ ${leverageText(lev)}` : 'MTF ✓',
    tip: `This stock is on ${from}${day}. The broker can fund part of a delivery buy${lev ? ` at up to ${leverageText(lev)}, so you pay about ${marginPct(lev)}% of the value` : ''}. You pay interest daily on the funded part.`,
  };
}

const FRESH_MS = 10 * 60_000;
let held: { at: number; answer: Promise<MtfList> } | null = null;

/** The list, read at most every ten minutes. */
export function loadMtf(): Promise<MtfList> {
  if (held && Date.now() - held.at < FRESH_MS) return held.answer;
  const answer = fetch('/api/mtf').then(async (res) => {
    const body = await res.json();
    if (!res.ok) throw new Error((body as { error?: string })?.error || `the server answered ${res.status}`);
    return parseMtf(body);
  });
  const mine = { at: Date.now(), answer };
  held = mine;
  answer.catch(() => {
    if (held === mine) held = null;
  });
  return answer;
}

/** The next read asks the server again. */
export const forgetMtf = () => {
  held = null;
};

/** Whether a market (`index:RELIANCE_NS`) is on the MTF list; false with no list. */
export async function isMtf(market: string): Promise<boolean> {
  return !!mtfOf(await loadMtf().catch(() => null), market)?.on;
}

/** An account's upload: a CSV or one symbol a line; `auth` the signed-in browser's headers (lib/owner `authHeaders`). */
export async function uploadMtf(text: string, auth: Record<string, string>): Promise<MtfUpload> {
  const res = await fetch('/api/mtf/upload', { method: 'POST', headers: { ...auth, 'content-type': 'text/csv' }, body: text });
  const body = await res.json().catch(() => null);
  if (!res.ok) throw new Error((body as { error?: string } | null)?.error || `the server answered ${res.status}`);
  forgetMtf();
  return body as MtfUpload;
}
