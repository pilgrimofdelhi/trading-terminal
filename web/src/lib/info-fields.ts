/**
 * Which of the chart's info box fields show, and in what order: the box
 * (panels/ChartPanel) reads the choice here; its settings
 * (components/InfoBoxSettings, lib/info-field-edits) list the fields and make
 * the changes, loaded on first use. One choice for every chart, kept in the
 * workspace (`doc.infoBox`) so it follows the layout to another browser.
 *
 * A field is known by its row's own label (`RVol`, `M.Cap`: lib/stock-info,
 * lib/financials, lib/rvol), or `sector` and `mtf` for the header line's two.
 * The fields left out are kept, not the ones shown: a workspace saved before
 * there was a choice, and a field added later, show.
 */
import type { Fact } from './stock-info';

/** Where the box stands in the price pane; the top right unless chosen (lib/info-place). */
export type InfoPlace = 'tl' | 'tr' | 'ml' | 'mr' | 'bl' | 'br';
export const INFO_PLACES: { value: InfoPlace; label: string }[] = [
  { value: 'tr', label: 'Top right' },
  { value: 'mr', label: 'Middle right' },
  { value: 'br', label: 'Bottom right' },
  { value: 'tl', label: 'Top left' },
  { value: 'ml', label: 'Middle left' },
  { value: 'bl', label: 'Bottom left' },
];

export interface InfoPrefs {
  /** Fields left out. */
  hidden: string[];
  /** Every row in the order chosen, where moved; empty is the box's own. */
  order: string[];
  /** Left out for the top right. */
  at?: InfoPlace;
}

export const defaultInfoPrefs = (): InfoPrefs => ({ hidden: [], order: [] });

const names = (v: unknown): string[] => (Array.isArray(v) ? v.filter((k): k is string => typeof k === 'string' && k.length < 25).slice(0, 40) : []);

/** A stored choice read back; anything else (a layout from before) is every field, in its own order. */
export function readInfoPrefs(raw: unknown): InfoPrefs {
  const r = (raw && typeof raw === 'object' ? raw : {}) as Record<string, unknown>;
  const at = INFO_PLACES.find((p) => p.value === r.at && p.value !== 'tr')?.value;
  return { hidden: names(r.hidden), order: names(r.order), ...(at && { at }) };
}

export const isShown = (p: InfoPrefs, field: string): boolean => !p.hidden.includes(field);

/** The box's rows, the hidden ones left out (no gap: the box shrinks) and the rest in the order chosen; a row not in it keeps its place after them. */
export function shownFacts<T extends Pick<Fact, 'label'>>(rows: readonly T[], p: InfoPrefs = defaultInfoPrefs()): T[] {
  const place = (r: T) => (p.order.indexOf(r.label) + 99) % 99;
  return rows.filter((r) => isShown(p, r.label)).sort((a, b) => place(a) - place(b));
}
