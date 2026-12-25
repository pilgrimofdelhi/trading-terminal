/**
 * Where a chart's info box stands (`InfoPrefs.at`): a corner or a side's middle
 * of the price pane, clear of what is there already: the price legend, a
 * script's table and the small marks at the foot. Never past the pane: it
 * scrolls instead. Loaded with the first Indian stock's chart.
 */
import type { InfoPlace } from './info-fields';

export interface ChartRoom {
  /** The canvas box, and the plot's left and right edges in it. */
  width: number;
  height: number;
  left: number;
  right: number;
  /** The price pane's. */
  top: number;
  bottom: number;
  /** The price legend: its foot from the pane's top, and where its rows end. */
  legend: { height: number; rows: number };
  /** The foot of a script's table at the top right; null with none. */
  table: number | null;
  /** The height kept at the pane's foot, right and left: event marks, the logo. */
  foot: { left: number; right: number };
}

const WIDE = 290;
const GAP = 8;
const LEAST = 90;

export function infoStyle(at: InfoPlace, r: ChartRoom): Record<string, string> {
  const left = at.endsWith('l');
  const side = left ? r.left + GAP : r.width - r.right + GAP;
  const under = r.top + r.legend.height + 10;
  // Side by side while the legend's rows end left of where the box begins; under the script's table in the same corner.
  const narrow = r.legend.rows + GAP > r.right - GAP - Math.min(WIDE, r.right - r.left - 2 * GAP);
  const top = left || narrow ? under : Math.max(r.top + 34, 34);
  const from = left ? top : Math.max(top, r.table === null ? 0 : r.table + 6);
  const foot = r.bottom - 6 - (left ? r.foot.left : r.foot.right);
  const out: Record<string, string> = { [left ? 'left' : 'right']: `${side}px`, '--si-side': `${side}px` };
  const most = (room: number): Record<string, string> => (room > 0 ? { 'max-height': `${Math.max(LEAST, Math.round(room))}px` } : {});
  if (at[0] === 'b') return { ...out, top: 'auto', bottom: `${r.height - foot}px`, ...most(foot - from) };
  if (at[0] === 'm') {
    const mid = (r.top + r.bottom) / 2;
    const half = Math.min(mid - from, foot - mid);
    // Too little of it clear around the middle: from the top down.
    if (half * 2 >= 160) return { ...out, top: `${Math.round(mid)}px`, transform: 'translateY(-50%)', ...most(half * 2) };
  }
  return { ...out, top: `${from}px`, ...most(r.bottom - from - 6) };
}
