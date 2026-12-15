/**
 * The watchlists, stored once for the whole workspace (`WorkspaceDoc.watch`):
 * the named lists, each with its sections, and what belongs to a symbol
 * wherever it is listed — its flag colour and its note — with the reader's
 * names for the colours. A watchlist panel shows one list by `listId`; any
 * number of panels may show the same one. A flag colour is a list of its own
 * as well (`flag:red`), made of every symbol flagged so.
 *
 * Before this, every panel held its own markets and flags. `ensureWatch` moves
 * them here: each such panel's markets become a list named after it
 * (`Watchlist`, `Watchlist 2`…), and its flags join the shared ones. Where two
 * panels flagged one symbol differently, the desktop changed last wins, and on
 * one desktop the panel met first (see `ensureWatch`). It is safe to run any
 * number of times: a panel showing a list that exists is left as it is.
 */
import type { Desktop, Panel, WatchlistPanelState } from '../workspace/model';
import { isMarket } from './markets';
import { FLAGS, isSection, SECTION_NAME_MAX, sectionName } from './watchlist';

export interface WatchList {
  id: string;
  name: string;
  /** Markets and section headers (`#Name`) in order; see lib/watchlist. */
  items: string[];
  /** Sections folded shut, by name. */
  collapsed: string[];
}

export interface WatchStore {
  lists: WatchList[];
  /** A flag colour (lib/watchlist FLAGS) by market. */
  flags: Record<string, string>;
  /** The reader's names for the colours: `red: 'PDH tomorrow'`. */
  names: Record<string, string>;
  /** A line of the reader's own by market. */
  notes: Record<string, string>;
}

export const LIST_MAX = 100;
export const LIST_ITEMS_MAX = 200;
export const LIST_NAME_MAX = 40;
export const NOTE_MAX = 280;
export const FLAG_NAME_MAX = 24;
const MARKS_MAX = 5_000;

/** The list made of every symbol flagged one colour: `flag:red`. */
export const FLAG_LIST = 'flag:';
export const flagListColor = (id: string | undefined): string | null => (id?.startsWith(FLAG_LIST) && FLAGS.includes(id.slice(FLAG_LIST.length)) ? id.slice(FLAG_LIST.length) : null);

export const emptyWatch = (): WatchStore => ({ lists: [], flags: {}, names: {}, notes: {} });

export const isObj = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
export const isSectionItem = (v: unknown): v is string => typeof v === 'string' && isSection(v) && v.length > 1 && v.length <= SECTION_NAME_MAX + 1;
const LIST_ID = /^[\w-]{1,48}$/;

/** A list's items as stored: markets and sections, each once, 200 at most. */
export const readItems = (raw: unknown): string[] => (Array.isArray(raw) ? [...new Set(raw.filter((m: unknown) => isMarket(m) || isSectionItem(m)))].slice(0, LIST_ITEMS_MAX) : []);

/** Folded sections that the items still have. */
export const readCollapsed = (raw: unknown, items: readonly string[]): string[] => {
  const names = new Set(items.filter(isSection).map(sectionName));
  return Array.isArray(raw) ? [...new Set(raw.filter((n: unknown): n is string => typeof n === 'string' && names.has(n)))] : [];
};

const readMap = (raw: unknown, ok: (k: string, v: string) => boolean): Record<string, string> =>
  Object.fromEntries(Object.entries(isObj(raw) ? raw : {}).filter((e): e is [string, string] => typeof e[1] === 'string' && ok(e[0], e[1])).slice(0, MARKS_MAX));

/** The store as saved, made safe: unknown markets, colours and oversized text dropped. */
export function readWatch(raw: unknown): WatchStore {
  if (!isObj(raw)) return emptyWatch();
  const lists: WatchList[] = [];
  if (Array.isArray(raw.lists)) {
    for (const l of raw.lists) {
      if (lists.length >= LIST_MAX) break;
      if (!isObj(l) || typeof l.id !== 'string' || !LIST_ID.test(l.id) || lists.some((x) => x.id === l.id)) continue;
      const name = typeof l.name === 'string' ? l.name.trim().slice(0, LIST_NAME_MAX) : '';
      const items = readItems(l.items);
      lists.push({ id: l.id, name: name || 'Watchlist', items, collapsed: readCollapsed(l.collapsed, items) });
    }
  }
  return {
    lists,
    flags: readMap(raw.flags, (k, v) => isMarket(k) && FLAGS.includes(v)),
    names: readMap(raw.names, (k, v) => FLAGS.includes(k) && !!v.trim() && v.length <= FLAG_NAME_MAX),
    notes: readMap(raw.notes, (k, v) => isMarket(k) && !!v.trim() && v.length <= NOTE_MAX),
  };
}

/** A list name not yet taken: `Watchlist`, `Watchlist 2`, … */
export function freshListName(lists: readonly { name: string }[], base = 'Watchlist'): string {
  const taken = new Set(lists.map((l) => l.name.toLowerCase()));
  const stem = base.trim().slice(0, LIST_NAME_MAX) || 'Watchlist';
  let name = stem;
  for (let n = 2; taken.has(name.toLowerCase()); n += 1) name = `${stem.slice(0, LIST_NAME_MAX - 4).trimEnd()} ${n}`;
  return name;
}

/** The once-only move of every panel's own list and flags into the shared store (`WorkspaceDoc.migrations`). */
export const WATCH_MIGRATION = 'watchlists-1';

type Layouts = { watch?: WatchStore; panels: Record<string, Panel>; desktops: Desktop[] };

/**
 * Every watchlist panel of every desktop showing a list that exists, the store
 * created where there is none. A panel without one gets a list of its own
 * from what it holds when `migrating` (or when the store has no list at all,
 * as when a copy saved by an older page lost it); otherwise it shows the first
 * list. Flags still held by a panel join the shared ones where the symbol has
 * none yet: desktops changed most recently first, and on each the panels in
 * the order the layout stores them. Lists are named in desktop order.
 */
export function ensureWatch(doc: Layouts, migrating: boolean): WatchStore {
  const w = (doc.watch ??= emptyWatch());
  const layouts = doc.desktops.map((d) => ({ panels: d.panels ?? doc.panels, at: d.savedAt }));
  // Stored, the top-level layout is the first desktop's, the same panels; a document without desktops has only it.
  if (!layouts.some((l) => l.panels === doc.panels)) layouts.unshift({ panels: doc.panels, at: doc.desktops[0]?.savedAt ?? 0 });
  const creating = migrating || w.lists.length === 0;
  const watchlists = (panels: Record<string, Panel>) => Object.values(panels).filter((p): p is WatchlistPanelState => p.type === 'watchlist');
  for (const { panels } of layouts) {
    for (const p of watchlists(panels)) {
      if (w.lists.some((l) => l.id === p.listId) || flagListColor(p.listId)) continue;
      if (creating || w.lists.length === 0) {
        // Named for the panel, so two browsers moving one layout make the same list.
        const id = w.lists.some((l) => l.id === `wl-${p.id}`) || !LIST_ID.test(`wl-${p.id}`) ? `wl-${Math.random().toString(36).slice(2, 10)}` : `wl-${p.id}`;
        w.lists.push({ id, name: freshListName(w.lists), items: p.markets.slice(0, LIST_ITEMS_MAX), collapsed: [...p.collapsed] });
        p.listId = id;
      } else p.listId = w.lists[0]!.id;
    }
  }
  // Flags a panel still holds: the desktop changed last first.
  for (const { panels } of layouts.sort((a, b) => b.at - a.at)) {
    for (const p of watchlists(panels)) {
      for (const [m, c] of Object.entries(p.flags ?? {})) w.flags[m] ??= c;
      p.flags = {};
    }
  }
  return w;
}
