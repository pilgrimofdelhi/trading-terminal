/**
 * The top bar's trading sections: the panels a trader opens all day, a click
 * (or Alt+Shift+key) away instead of behind a panel group's +. Each opens where
 * it already is in the layout, or else in a drawer over the workspace's right
 * side (app/SectionDrawer), which can pin it into the layout as a panel.
 * The rest of the India sections wait in the bar's More menu. Pure: tested
 * without a page (sections.test.ts); the bar itself is app/TopSections.tsx.
 */
import type { LayoutNode, Panel, PanelType } from '../workspace/model';

export interface Section {
  /** The panel it opens. */
  type: PanelType;
  /** On the button; hidden when the bar is narrow, the icon stays. */
  label: string;
  /** The button's icon (lib/icons). */
  icon: 'flag' | 'user' | 'pencil' | 'filter' | 'linechart';
  tip: string;
  /** With Alt+Shift, by `KeyboardEvent.code`. */
  code: string;
}

/**
 * On the bar, in the order of a trading day: the plan, the account, the
 * journal, then where the next trades are found. The Journal is the automatic
 * trade journal: the chart-drawn journal it replaced is retired.
 */
export const SECTIONS: readonly Section[] = [
  { type: 'tradeplan', label: 'NSE Paper', icon: 'flag', tip: "Trade Plan: NSE paper trading, today's shortlist, the paper positions, the risk limits and the 15:00 review", code: 'KeyP' },
  { type: 'account', label: 'Account', icon: 'user', tip: 'Account (Dhan): positions with live P&L, holdings, orders, trades and funds', code: 'KeyA' },
  { type: 'journal', label: 'Journal', icon: 'pencil', tip: 'Trade Journal: every paper and Dhan trade written down by itself, with its stats', code: 'KeyJ' },
  { type: 'screener', label: 'Screener', icon: 'filter', tip: "Screener: the day's premade stock screens", code: 'KeyS' },
  { type: 'pulse', label: 'Pulse', icon: 'linechart', tip: "Market Pulse: the market's morning look — indices, breadth, sectors, top picks", code: 'KeyM' },
];

/** The rest of the India sections, in the bar's More menu. */
export const MORE: readonly PanelType[] = ['breadth', 'regime', 'sectors', 'holdings', 'stock360', 'financials', 'seasonality', 'filings', 'edgelab', 'winnerstudy'];

/** `Alt+Shift+J`: what a section's key reads as in a tip and in Help. */
export const keyText = (s: Section): string => `Alt+Shift+${s.code.slice(3)}`;

/** The section Alt+Shift and this key opens, if any. */
export function sectionOfKey(e: Pick<KeyboardEvent, 'altKey' | 'shiftKey' | 'ctrlKey' | 'metaKey' | 'code' | 'key'>): Section | null {
  if (!e.altKey || !e.shiftKey || e.ctrlKey || e.metaKey) return null;
  // The physical key; some input sources report only the letter.
  const code = e.code || (/^[a-z]$/i.test(e.key) ? `Key${e.key.toUpperCase()}` : '');
  return SECTIONS.find((s) => s.code === code) ?? null;
}

/** Where a section opens: its panel already in the layout, shown there, or the drawer. */
export type Route = { kind: 'reveal'; panelId: string } | { kind: 'drawer' };

/**
 * A panel of that type in the layout — the one in a group's open tab first,
 * then any — is shown where it is; none, and the section opens in the drawer.
 * A panel stored but in no tab group (left over) does not count.
 */
export function routeOf(type: PanelType, panels: Readonly<Record<string, Panel>>, root: LayoutNode): Route {
  const shown: string[] = [];
  const all: string[] = [];
  const walk = (n: LayoutNode): void => {
    if (n.kind === 'tabs') {
      for (const id of n.panels) {
        if (panels[id]?.type !== type) continue;
        all.push(id);
        if (n.active === id) shown.push(id);
      }
      return;
    }
    n.children.forEach(walk);
  };
  walk(root);
  const id = shown[0] ?? all[0];
  return id ? { kind: 'reveal', panelId: id } : { kind: 'drawer' };
}

/** The id the drawer keeps a section's panel under while it is not pinned. */
export const drawerId = (type: PanelType): string => `drawer-${type}`;

/** The drawer's width before it is ever dragged: 720px, or 55% of a narrower window so the charts keep most of it. */
export const defaultDrawerWidth = (windowWidth: number): number => Math.min(720, Math.round(windowWidth * 0.55));

/** Pixels the drawer may be dragged to: at least this, and at most the window less room for the charts. */
export function drawerWidth(want: number, windowWidth: number): number {
  const max = Math.max(360, windowWidth - 240);
  return Math.round(Math.min(max, Math.max(360, Number.isFinite(want) ? want : defaultDrawerWidth(windowWidth))));
}
