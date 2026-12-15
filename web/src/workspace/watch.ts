/**
 * The shared watchlists (lib/watch-store) as the page uses them: what a
 * watchlist panel shows, and the changes anything may make to a list — the
 * chart's star, the screener's saved sections, the symbol search. Flags and
 * notes are workspace/watch-marks, loaded with what shows them.
 */
import { flagListColor, LIST_ITEMS_MAX, type WatchList } from '../lib/watch-store';
import { insertMarket } from '../lib/watchlist';
import type { WatchlistPanelState } from './model';
import { doc, patchWatch } from './store';

/** The list a panel shows; null for a flag colour's. */
export const listOf = (p: WatchlistPanelState): WatchList | null => doc.watch.lists.find((l) => l.id === p.listId) ?? null;

/** The markets flagged `color`, in the order they were flagged. */
export const flaggedWith = (color: string): string[] => Object.keys(doc.watch.flags).filter((m) => doc.watch.flags[m] === color);

/** What a panel shows, sections and all. */
export function itemsOf(p: WatchlistPanelState): string[] {
  const color = flagListColor(p.listId);
  return color ? flaggedWith(color) : (listOf(p)?.items ?? []);
}

/** The folded sections of the list a panel shows. */
export const collapsedOf = (p: WatchlistPanelState): string[] => listOf(p)?.collapsed ?? [];

/** A list's items (and folded sections) replaced. */
export function setList(id: string, items: readonly string[], collapsed?: readonly string[]): void {
  patchWatch((w) => {
    const l = w.lists.find((x) => x.id === id);
    if (!l) return;
    l.items = [...items].slice(0, LIST_ITEMS_MAX);
    if (collapsed) l.collapsed = [...collapsed];
  });
}

/** A market into the list a panel shows, at `at` (the end by default): a flag list flags it. */
export function addMarket(p: WatchlistPanelState, market: string, at?: number): void {
  const color = flagListColor(p.listId);
  if (color) return patchWatch((w) => void (w.flags[market] = color));
  const l = listOf(p);
  if (!l) return;
  if (at === undefined && l.items.includes(market)) return;
  if (!l.items.includes(market) && l.items.length >= LIST_ITEMS_MAX) return;
  setList(l.id, insertMarket(l.items, market, at));
}

/** The watchlist panels of the layout on screen. */
export const watchPanels = (): WatchlistPanelState[] => Object.values(doc.panels).filter((p): p is WatchlistPanelState => p.type === 'watchlist');
