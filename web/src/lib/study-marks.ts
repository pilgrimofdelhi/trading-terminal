/**
 * A Frost Script's marks and colours as settings (crates/frost-script `InputKind::Mark` and
 * `Paint`: `input hve = mark("◆", themehigh) "HVE: highest volume ever"`, `input pivot =
 * color(themesignal) "Pocket pivot"`), shown in its settings' Style tab as TradingView shows
 * a script's plots: the shape drawn in its colour, its name, a tick to turn it off and its
 * colour. Saved as the script's other settings are, a number each in the study's id: the
 * colour (`0xRRGGBBAA`, or a theme colour, lib/inks) while on, and below 0 while off, its
 * colour kept to come back to (crates/frost-script `off_value`).
 */
import type { FormulaInputKind, StudyParam } from '../engine/protocol';

export const isStyleKind = (kind: FormulaInputKind | undefined): boolean => kind === 'mark' || kind === 'paint';

/** A mark's or paint's value read: its colour, and whether it is on. */
export function styleValue(v: number): { colour: number; on: boolean } {
  return v < 0 ? { colour: -v - 1, on: false } : { colour: v, on: true };
}

/** The value for a colour, on or off. */
export const styleOf = (colour: number, on: boolean): number => (on ? colour : -colour - 1);

/** A colour picked as `#rrggbb` or `#rrggbbaa`: the opacity kept from `keep` where the picker gave none. */
export function pickedColour(hex: string, keep: number): number {
  const rgb = parseInt(hex.slice(1, 7), 16);
  const alpha = hex.length >= 9 ? parseInt(hex.slice(7, 9), 16) : keep % 256;
  return (rgb * 256 + alpha) >>> 0;
}

export interface StyleRow {
  /** The setting's place among the script's. */
  index: number;
  name: string;
  label: string;
  /** A mark's shape; null for a colour (a bar, a line, a shade). */
  shape: string | null;
  colour: number;
  on: boolean;
  /** Its colour as the script starts it: a theme colour, which follows the theme. */
  base: number;
  /** A colour of the reader's own rather than the script's. */
  own: boolean;
}

/**
 * The Style tab's rows of a script's marks and colours: the marks first, then the colours, each in
 * the order written, or as `order` names them (those it leaves out after).
 */
export function styleRows(params: readonly StudyParam[], values: readonly number[], labels: Record<string, string> = {}, order: readonly string[] = []): StyleRow[] {
  const rows = params.flatMap((p, index): StyleRow[] => {
    if (!isStyleKind(p.kind)) return [];
    const v = values[index];
    const { colour, on } = styleValue(Number.isFinite(v) ? v! : p.default);
    return [{ index, name: p.name, label: labels[p.name] ?? p.name, shape: p.kind === 'mark' ? (p.options?.[0] ?? '■') : null, colour, on, base: p.default, own: colour !== p.default }];
  });
  const place = (r: StyleRow) => {
    const at = order.indexOf(r.name);
    return (at < 0 ? order.length : at) * 2 + (r.shape === null ? 1 : 0);
  };
  return rows.map((r, i) => [r, i] as const).sort((a, b) => place(a[0]) - place(b[0]) || a[1] - b[1]).map(([r]) => r);
}

/** By study kind: the order its Style tab lists its marks and colours in, where not as written. */
export const STYLE_ORDER: Record<string, readonly string[]> = {
  'fx-tradoor.ppv': ['hveInk', 'ipoInk', 'hvyInk', 'hvqInk', 'snortInk', 'lowQInk', 'lowYInk', 'pivotInk', 'upInk', 'downInk', 'dryInk', 'otherInk'],
};
