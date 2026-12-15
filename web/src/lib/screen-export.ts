/**
 * A screen's stocks taken out of the Screener: as text the Trade Plan's "Paste
 * shortlist" reads (lib/trade `shortlistTokens`), and as a dated section of a
 * watchlist (`16 Dec - Flags`). A watchlist holds each market once (lib/watchlist),
 * so a stock already in a section of the user's own stays there; one in an earlier
 * dated list moves to the new one.
 */
import { holidayOn } from './market-clock';
import { isSection, SECTION_NAME_MAX, sectionName } from './watchlist';

const DAY_MS = 86_400_000;
const IST_MS = 5.5 * 3_600_000;
/** A watchlist holds this many items at most (workspace/model `restore`). */
export const WATCHLIST_MAX = 200;

/** The tickers as the Trade Plan's paste takes them, in the order shown, each once: `RELIANCE, M&M, BAJAJ-AUTO`. */
export function shortlistText(tickers: readonly string[]): string {
  const out: string[] = [];
  for (const raw of tickers) {
    const t = raw.trim().toUpperCase();
    if (t && !out.includes(t)) out.push(t);
  }
  return out.join(', ');
}

/** Whether NSE trades on a day (days since the epoch): a weekday that is not a holiday. */
export function tradingDay(day: number): boolean {
  const wd = new Date(day * DAY_MS).getUTCDay();
  return wd >= 1 && wd <= 5 && !holidayOn(day);
}

/** The first trading day after `day`. */
export function nextTradingDay(day: number): number {
  let d = day + 1;
  while (!tradingDay(d)) d += 1;
  return d;
}

/** Mumbai's day now, as days since the epoch. */
export const istDay = (ms: number): number => Math.floor((ms + IST_MS) / DAY_MS);

/**
 * The day a screen's list is for: an end-of-day screen (the Bhavcopy's, `asOf`
 * the day it ran on, at UTC midnight) is traded on the next trading day; one
 * worked out from live prices, today.
 */
export function listDay(asOf: number, live: boolean, now: number): number {
  return live ? istDay(now) : nextTradingDay(Math.floor(asOf / DAY_MS));
}

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

/** `16 Dec - Flags`, cut to fit a section's name. */
export function datedName(day: number, screen: string): string {
  const d = new Date(day * DAY_MS);
  return `${d.getUTCDate()} ${MONTHS[d.getUTCMonth()]} - ${screen.trim()}`.slice(0, SECTION_NAME_MAX).trim();
}

/** A section name not taken in `items`: the name, else `name (2)`, `name (3)`… (cut to fit). */
export function uniqueSectionName(items: readonly string[], name: string): string {
  const taken = new Set(items.filter(isSection).map(sectionName));
  const base = name.trim().slice(0, SECTION_NAME_MAX).trim() || 'Screen';
  if (!taken.has(base)) return base;
  for (let n = 2; ; n += 1) {
    const tail = ` (${n})`;
    const next = `${base.slice(0, SECTION_NAME_MAX - tail.length).trimEnd()}${tail}`;
    if (!taken.has(next)) return next;
  }
}

/** A section a screen saved earlier: `15 Dec - …`. */
export const isDatedSection = (name: string): boolean => /^\d{1,2} [A-Z][a-z]{2} - /.test(name);

export interface DatedSection {
  items: string[];
  name: string;
  /** Markets in the new section. */
  added: number;
  /** Markets left in a section of the user's own. */
  kept: number;
  /** Markets that would not fit the watchlist's limit. */
  dropped: number;
}

/**
 * The watchlist with a new section at its end (where it takes no market that
 * was not its own) holding `markets`: those in an earlier dated section move to
 * it, those in any other section or none stay where they are.
 */
export function addDatedSection(items: readonly string[], wanted: string, markets: readonly string[]): DatedSection {
  const name = uniqueSectionName(items, wanted);
  const unique = [...new Set(markets)];
  // Each listed market's section, by its place.
  const sectionAt = new Map<string, string | null>();
  let current: string | null = null;
  for (const item of items) {
    if (isSection(item)) current = sectionName(item);
    else sectionAt.set(item, current);
  }
  const movable = (m: string) => sectionAt.has(m) && isDatedSection(sectionAt.get(m) ?? '');
  const take = unique.filter((m) => !sectionAt.has(m) || movable(m));
  const kept = unique.length - take.length;
  // As many as fit the watchlist's limit; what does not stays where it was, if it was anywhere.
  let fits = take;
  let base = items.filter((m) => !fits.includes(m));
  while (fits.length > 0 && base.length + 1 + fits.length > WATCHLIST_MAX) {
    fits = fits.slice(0, -1);
    base = items.filter((m) => !fits.includes(m));
  }
  if (base.length + 1 > WATCHLIST_MAX) return { items: [...items], name, added: 0, kept, dropped: take.length };
  return { items: [...base, `#${name}`, ...fits], name, added: fits.length, kept, dropped: take.length - fits.length };
}
