/**
 * How a watchlist panel lays its list out: which figure columns show, and the
 * list in parts (markets above any section, then each section), each part
 * showing so many rows before it scrolls on its own. Kept apart from
 * lib/watchlist, which the workspace loads up front, so it loads with the panel.
 */
import { isSection, sectionEnd, sectionName, type WatchPart } from './watchlist';

/** The figures beside a market, left to right; the symbol is always first. */
export type WatchColumn = 'spark' | 'last' | 'chg' | 'vol';

export const WATCH_PARTS: readonly { id: WatchPart; label: string }[] = [
  { id: 'spark', label: '1M chart' },
  { id: 'last', label: 'Last price' },
  { id: 'chg', label: 'Chg%' },
  { id: 'vol', label: 'Vol / RS' },
  { id: 'kind', label: 'Type badge (EQ, INDEX)' },
  { id: 'tags', label: 'Top Pick tags' },
];

/** Each figure's width, in px, and the gap between columns. */
const WIDTH: Record<WatchColumn, number> = { spark: 46, last: 72, chg: 54, vol: 50 };
const GAP = 6;
/** The row's padding, a section's scrollbar and the list's. */
const PAD = 16 + 5 + 8;
/** When the panel is narrow, these go first, in this order, until the symbol
 *  keeps this much room. */
const SQUEEZE: readonly [WatchColumn, number][] = [
  ['spark', 80],
  ['vol', 80],
  ['chg', 30],
];

/** The figure columns shown at `width` px with `hidden` switched off. */
export function shownColumns(hidden: readonly string[], width = Infinity): WatchColumn[] {
  let cols = (['spark', 'last', 'chg', 'vol'] as const).filter((c) => !hidden.includes(c));
  const room = () => width - PAD - cols.reduce((sum, c) => sum + WIDTH[c] + GAP, 0);
  for (const [c, need] of SQUEEZE) if (cols.includes(c) && room() < need) cols = cols.filter((x) => x !== c);
  return cols;
}

/** The grid for a row: the symbol takes what the figures leave. */
export const gridOf = (cols: readonly WatchColumn[]): string => ['minmax(0, 1fr)', ...cols.map((c) => `${WIDTH[c]}px`)].join(' ');

/** How many of a section's `count` rows show at once. */
export const rowsInView = (count: number, limit: number): number => (limit > 0 ? Math.min(count, limit) : count);

/** The heads of the list's parts: '' for markets above the first section, then each section. */
export function headsOf(items: readonly string[]): string[] {
  const heads = items.filter(isSection);
  return items.length > 0 && !isSection(items[0]!) ? ['', ...heads] : heads;
}

/** The markets under a head ('' for those above any section); none while it is folded. */
export function marketsUnder(items: readonly string[], head: string, collapsed: readonly string[]): string[] {
  if (head !== '' && collapsed.includes(sectionName(head))) return [];
  const at = head === '' ? -1 : items.indexOf(head);
  if (head !== '' && at === -1) return [];
  return items.slice(at + 1, sectionEnd(items, at));
}
