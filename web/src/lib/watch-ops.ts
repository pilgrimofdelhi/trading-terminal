/**
 * What a watchlist panel works out from its list, apart from the page: the
 * groups it shows (sections, flag colours, or one plain list), filtered by flag
 * and sorted by a column; which rows a Shift-click or Shift+arrow selects; what
 * a key does while the list has the focus; and the lists themselves made,
 * renamed, copied and deleted. Loaded with the panel.
 */
import { FLAG_LIST, LIST_ITEMS_MAX, LIST_MAX, LIST_NAME_MAX, type WatchList, type WatchStore } from './watch-store';
import { FLAGS, isSection, sectionName, type SortCol, type WatchSort, type WatchView } from './watchlist';
import { headsOf, marketsUnder } from './watchlist-view';

// ---------------------------------------------------------------- how a panel shows its list, as stored

/** The flag filter's choice for symbols with no flag. */
export const UNFLAGGED = 'none';
const SORT_COLS: readonly SortCol[] = ['sym', 'spark', 'last', 'chg', 'vol'];

/** A panel's view as stored (workspace/model keeps it unchecked); the sections when it is none of the others. */
export const readView = (raw: unknown): WatchView => (raw === 'flag' || raw === 'flat' ? raw : 'sections');
export const readSort = (raw: unknown): WatchSort | undefined => {
  const s = raw as { col?: unknown; dir?: unknown } | null;
  return s && typeof s === 'object' && SORT_COLS.includes(s.col as SortCol) && (s.dir === 1 || s.dir === -1) ? { col: s.col as SortCol, dir: s.dir } : undefined;
};
/** The colours (and `none`) a flag filter shows; empty shows every symbol. */
export const readFilter = (raw: unknown): string[] => (Array.isArray(raw) ? [...FLAGS, UNFLAGGED].filter((c) => raw.includes(c)) : []);

// ---------------------------------------------------------------- sorting

/** The next sort a click on a column's head makes: largest first, smallest first, then the list's own order. The symbol starts A to Z. */
export function nextSort(cur: WatchSort | undefined, col: SortCol): WatchSort | undefined {
  const first: 1 | -1 = col === 'sym' ? 1 : -1;
  if (!cur || cur.col !== col) return { col, dir: first };
  return cur.dir === first ? { col, dir: -first as 1 | -1 } : undefined;
}

/** Markets in a sort's order, those with no value last; ties keep the list's order. */
export function sortMarkets(markets: readonly string[], sort: WatchSort | undefined, value: (market: string, col: SortCol) => number | string | null | undefined): string[] {
  if (!sort) return [...markets];
  const keyed = markets.map((m, i) => ({ m, i, v: value(m, sort.col) }));
  keyed.sort((a, b) => {
    const an = a.v === null || a.v === undefined || (typeof a.v === 'number' && !Number.isFinite(a.v));
    const bn = b.v === null || b.v === undefined || (typeof b.v === 'number' && !Number.isFinite(b.v));
    if (an || bn) return an === bn ? a.i - b.i : an ? 1 : -1;
    const c = typeof a.v === 'string' || typeof b.v === 'string' ? String(a.v).localeCompare(String(b.v)) : (a.v as number) - (b.v as number);
    return c === 0 ? a.i - b.i : c * sort.dir;
  });
  return keyed.map((k) => k.m);
}

// ---------------------------------------------------------------- filtering and grouping

/** Whether a market shows under a flag filter: its colour picked, or `none` picked and it has no flag. */
export function passes(market: string, flags: Record<string, string>, filter: readonly string[] | undefined): boolean {
  if (!filter || filter.length === 0) return true;
  const f = flags[market];
  return f ? filter.includes(f) : filter.includes(UNFLAGGED);
}

export interface Group {
  /** A section's item (`#Name`), `''` for markets above every section, `flag:red`, `flag:none`, or `all`. */
  key: string;
  /** Markets shown, filtered and sorted. */
  markets: string[];
  /** How many it holds before the filter: a section's count. */
  total: number;
}

/**
 * The groups a panel shows. Sections: the list's own, a folded one with no
 * rows. By flag: a group per colour in use, in the colours' order, then the
 * unflagged. Flat: one group. Each group filtered and sorted on its own; a
 * section emptied by the filter still shows its header, other groups go.
 */
export function groupsOf(
  view: WatchView,
  items: readonly string[],
  flags: Record<string, string>,
  opts: { collapsed?: readonly string[]; filter?: readonly string[]; sort?: WatchSort; value?: (market: string, col: SortCol) => number | string | null | undefined } = {},
): Group[] {
  const shown = (ms: readonly string[]) => sortMarkets(ms.filter((m) => passes(m, flags, opts.filter)), opts.sort, opts.value ?? (() => null));
  const markets = items.filter((m) => !isSection(m));
  if (view === 'sections') {
    return headsOf(items).map((head) => {
      const all = marketsUnder(items, head, []);
      const folded = head !== '' && (opts.collapsed ?? []).includes(sectionName(head));
      return { key: head, markets: folded ? [] : shown(all), total: all.length };
    }).filter((g) => g.key !== '' || g.total > 0);
  }
  if (view === 'flat') return markets.length ? [{ key: 'all', markets: shown(markets), total: markets.length }] : [];
  const out: Group[] = [];
  for (const c of [...FLAGS, UNFLAGGED]) {
    const all = markets.filter((m) => (c === UNFLAGGED ? !FLAGS.includes(flags[m] ?? '') : flags[m] === c));
    const ms = shown(all);
    if (ms.length) out.push({ key: `${FLAG_LIST}${c}`, markets: ms, total: all.length });
  }
  return out;
}

/** The rows as shown, top to bottom. */
export const shownOrder = (groups: readonly Group[]): string[] => groups.flatMap((g) => g.markets);

// ---------------------------------------------------------------- selecting

/** The rows from `anchor` to `to`, both in, in the order shown; `to` alone when the anchor is not shown. */
export function rangeOf(order: readonly string[], anchor: string | null, to: string): string[] {
  const a = anchor === null ? -1 : order.indexOf(anchor);
  const b = order.indexOf(to);
  if (b === -1) return [];
  if (a === -1) return [to];
  return order.slice(Math.min(a, b), Math.max(a, b) + 1);
}

/** The row `step` rows on from `from` in the order shown, stopping at the ends; the first or last when `from` is not shown. */
export function stepFrom(order: readonly string[], from: string | null, step: number): string | null {
  if (order.length === 0) return null;
  const at = from === null ? -1 : order.indexOf(from);
  if (at === -1) return step > 0 ? order[0]! : order[order.length - 1]!;
  return order[Math.max(0, Math.min(order.length - 1, at + step))]!;
}

// ---------------------------------------------------------------- keys

export type WatchKey =
  | { kind: 'flag'; color: string | null }
  | { kind: 'last-flag' }
  | { kind: 'remove' }
  | { kind: 'note' }
  | { kind: 'add' }
  | { kind: 'step'; step: number; extend: boolean }
  | { kind: 'open' }
  | { kind: 'all' }
  | { kind: 'clear' };

/**
 * What a key does while a watchlist has the focus; null leaves it to the page
 * (another letter still starts a symbol search, which adds to the list).
 * Alt+Enter flags with the colour used last; 1–7 a colour, 0 none; Delete
 * removes; N writes a note; Insert or A adds a symbol; arrows step, with Shift
 * widening the selection, and Space steps down, with Shift up; Enter opens the row in the chart; Ctrl+A selects every row.
 */
export function watchKey(e: { key: string; code?: string; altKey: boolean; ctrlKey: boolean; metaKey: boolean; shiftKey: boolean }): WatchKey | null {
  const mod = e.ctrlKey || e.metaKey;
  if (e.altKey && !mod && (e.key === 'Enter' || e.code === 'Enter' || e.code === 'NumpadEnter')) return { kind: 'last-flag' };
  if (e.altKey) return null;
  if (mod) return e.key.toLowerCase() === 'a' && !e.shiftKey ? { kind: 'all' } : null;
  if (e.key === 'ArrowUp' || e.key === 'ArrowDown') return { kind: 'step', step: e.key === 'ArrowUp' ? -1 : 1, extend: e.shiftKey };
  if (e.key === ' ') return { kind: 'step', step: e.shiftKey ? -1 : 1, extend: false };
  if (e.shiftKey && e.key.length === 1 && /[a-z]/i.test(e.key)) return null;
  // The digit keys by where they are, so Shift or a keyboard layout does not change them.
  const digit = /^Digit([0-7])$|^Numpad([0-7])$/.exec(e.code ?? '')?.slice(1).find(Boolean) ?? (/^[0-7]$/.test(e.key) ? e.key : null);
  if (digit !== null && !e.shiftKey) return { kind: 'flag', color: digit === '0' ? null : FLAGS[Number(digit) - 1]! };
  switch (e.key) {
    case 'Delete':
    case 'Backspace':
      return { kind: 'remove' };
    case 'Insert':
    case 'a':
    case 'A':
      return { kind: 'add' };
    case 'n':
    case 'N':
      return { kind: 'note' };
    case 'Enter':
      return { kind: 'open' };
    case 'Escape':
      return { kind: 'clear' };
  }
  return null;
}

// ---------------------------------------------------------------- a row's flag slot

export type SlotPress = { kind: 'set'; color: string | null } | { kind: 'pick' } | { kind: 'row' };

/**
 * What a press on the flag slot at a row's left edge does, as on TradingView:
 * a plain click flags the row with the colour used last, or unflags it when it
 * has a flag; the right button or Alt picks the colour; Shift, Ctrl or Cmd are
 * the row's own (a range, one more row picked), so the slot does nothing.
 */
export function slotPress(e: { button: number; altKey: boolean; ctrlKey: boolean; metaKey: boolean; shiftKey: boolean }, flag: string | undefined, last: string): SlotPress {
  if (e.button === 2 || e.altKey) return { kind: 'pick' };
  if (e.button !== 0) return { kind: 'row' };
  if (e.shiftKey || e.ctrlKey || e.metaKey) return { kind: 'row' };
  return { kind: 'set', color: flag ? null : FLAGS.includes(last) ? last : FLAGS[0]! };
}

/** The keys that open the colour picker from a focused flag slot: the context-menu key, Shift+F10, Alt+Down. */
export const slotPicks = (e: { key: string; altKey: boolean; shiftKey: boolean }): boolean => e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10') || (e.altKey && e.key === 'ArrowDown');

/** How long a press is held, on a touch screen above all, before it opens the colour picker. */
export const SLOT_HOLD_MS = 500;

// ---------------------------------------------------------------- the lists

/** A list name not yet taken: `Watchlist`, `Watchlist 2`, … */
export function freshListName(lists: readonly { name: string }[], base = 'Watchlist'): string {
  const taken = new Set(lists.map((l) => l.name.toLowerCase()));
  const stem = base.trim().slice(0, LIST_NAME_MAX) || 'Watchlist';
  let name = stem;
  for (let n = 2; taken.has(name.toLowerCase()); n += 1) name = `${stem.slice(0, LIST_NAME_MAX - 4).trimEnd()} ${n}`;
  return name;
}


/** A list name as typed, cut to fit; empty when there is nothing to it. */
export const cleanListName = (name: string): string => name.replace(/\s+/g, ' ').trim().slice(0, LIST_NAME_MAX).trim();

/** A new list at the end; its id, or null when there are as many as there may be. */
export function addList(w: WatchStore, name: string, items: readonly string[] = [], id = `wl-${Math.random().toString(36).slice(2, 10)}`): string | null {
  if (w.lists.length >= LIST_MAX) return null;
  w.lists.push({ id, name: freshListName(w.lists, cleanListName(name) || 'Watchlist'), items: [...new Set(items)].slice(0, LIST_ITEMS_MAX), collapsed: [] });
  return id;
}

/** A list renamed; false when the name is empty or another list has it. */
export function renameList(w: WatchStore, id: string, name: string): boolean {
  const next = cleanListName(name);
  const l = w.lists.find((x) => x.id === id);
  if (!l || !next || w.lists.some((x) => x !== l && x.name.toLowerCase() === next.toLowerCase())) return false;
  l.name = next;
  return true;
}

/** A copy of a list after it, `Name copy`; its id. */
export function duplicateList(w: WatchStore, id: string, newId?: string): string | null {
  const l = w.lists.find((x) => x.id === id);
  if (!l || w.lists.length >= LIST_MAX) return null;
  const copy: WatchList = { id: newId ?? `wl-${Math.random().toString(36).slice(2, 10)}`, name: freshListName(w.lists, `${l.name.slice(0, LIST_NAME_MAX - 5)} copy`), items: [...l.items], collapsed: [...l.collapsed] };
  w.lists.splice(w.lists.indexOf(l) + 1, 0, copy);
  return copy.id;
}

/** A list deleted; the last one never is. The list to show in its place, or null when nothing was deleted. */
export function deleteList(w: WatchStore, id: string): string | null {
  const i = w.lists.findIndex((x) => x.id === id);
  if (i === -1 || w.lists.length <= 1) return null;
  w.lists.splice(i, 1);
  return w.lists[Math.min(i, w.lists.length - 1)]!.id;
}

/** Markets out of a list; a section header listed goes with them, its markets staying. */
export const without = (items: readonly string[], gone: readonly string[]): string[] => {
  const out = new Set(gone);
  return items.filter((m) => !out.has(m));
};

// ---------------------------------------------------------------- menus

/**
 * A menu item's action: the menu read, then closed, then the action run with
 * what was read. Closing first disposes what the menu drew, so an action that
 * read the menu after (where it was, for a popup opened in its place) failed:
 * "Stale read from <Show>", the note, colour names and columns never opening.
 */
export const closeThen = <T>(read: () => T | null, close: () => void, act: (at: T) => void) => (): void => {
  const at = read();
  close();
  if (at !== null) act(at);
};
