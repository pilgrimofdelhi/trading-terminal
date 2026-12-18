/**
 * The reader's own colours, "My colours" in every colour picker
 * (components/ColorPopover): kept in the workspace (`doc.colours`), so they
 * follow the reader to another browser with the rest of it, and shared by
 * every picker. A colour is kept as `#rrggbb`, lower case: the opacity is each
 * setting's own, as with the palette's colours. The newest is first.
 */

/** How many are kept; adding past it lets the oldest go. */
export const MAX_SAVED_COLOURS = 30;

/** `#rrggbb` in lower case out of `#rgb`, `#rrggbb` or `#rrggbbaa` (the opacity dropped), with or without `#`; else null. */
export function colourKey(raw: unknown): string | null {
  if (typeof raw !== 'string') return null;
  let c = raw.trim().replace(/^#/, '').toLowerCase();
  if (!/^([0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$/.test(c)) return null;
  if (c.length === 3) c = [...c].map((ch) => ch + ch).join('');
  return `#${c.slice(0, 6)}`;
}

/** A stored list read back: colours alone, once each, at most the cap. */
export function readSavedColours(raw: unknown): string[] {
  if (!Array.isArray(raw)) return [];
  const out: string[] = [];
  for (const c of raw) {
    const k = colourKey(c);
    if (k && !out.includes(k)) out.push(k);
    if (out.length >= MAX_SAVED_COLOURS) break;
  }
  return out;
}

/** `colour` first in the list; one already there (in any case) moves to the front, and past the cap the oldest goes. */
export function addSavedColour(list: readonly string[], colour: string): string[] {
  const k = colourKey(colour);
  if (!k) return [...list];
  return [k, ...list.filter((c) => c !== k)].slice(0, MAX_SAVED_COLOURS);
}

/** The list without `colour`, matched in any case. */
export function removeSavedColour(list: readonly string[], colour: string): string[] {
  const k = colourKey(colour);
  return k ? list.filter((c) => c !== k) : [...list];
}
