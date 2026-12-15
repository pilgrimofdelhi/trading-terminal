/**
 * A symbol's flag and note, and the colours' names (lib/watch-store): the same
 * wherever the symbol shows — every watchlist, the screener, the chart's header.
 */
import { flagListColor, NOTE_MAX } from '../lib/watch-store';
import { FLAGS, isSection } from '../lib/watchlist';
import { doc, patchWatch } from './store';

export const flagOf = (market: string): string | undefined => doc.watch.flags[market];
export const noteOf = (market: string): string | undefined => doc.watch.notes[market];
/** A colour's name: the reader's, else the colour's own (`Red`). */
export const flagName = (color: string): string => doc.watch.names[color] || color[0]!.toUpperCase() + color.slice(1);

/** A list's name, or the colour's for a flag list. */
export function listName(id: string | undefined): string {
  const color = flagListColor(id);
  if (color) return flagName(color);
  return doc.watch.lists.find((l) => l.id === id)?.name ?? 'Watchlist';
}

/** `markets` flagged `color`; null unflags them. */
export function setFlags(markets: readonly string[], color: string | null): void {
  if (color !== null && !FLAGS.includes(color)) return;
  patchWatch((w) => {
    for (const m of markets) {
      if (isSection(m)) continue;
      if (color) w.flags[m] = color;
      else delete w.flags[m];
    }
  });
}

/** A market's note, spaces folded, cut to fit; empty deletes it. */
export function setNote(market: string, text: string): void {
  const note = text.replace(/\s+/g, ' ').trim().slice(0, NOTE_MAX);
  patchWatch((w) => {
    if (note) w.notes[market] = note;
    else delete w.notes[market];
  });
}
