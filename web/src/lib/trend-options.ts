/**
 * What the trends layer can show on a chart, and how each part looks: kept with
 * the chart's own look, over the workspace's (Chart settings → Trends). A colour
 * nobody chose is the theme's, by the name here. Pure.
 */
import { themeInks } from './inks';
import { INK_THEME } from './theme';

type Look = Record<string, string | undefined>;

export interface TrendItem {
  /** Its key: `1` or `0`; with C its colour, W its width, S its line (0 solid, 1 dashed, 2 dotted). */
  key: string;
  name: string;
  tip: string;
  on: boolean;
  /** The theme's colour it has until another is picked, and how much of it, percent. */
  ink?: string;
  alpha?: number;
  width?: number;
  line?: number;
  /** The ways it can be drawn, the usual one first: kept under its key and V. */
  styles?: readonly (readonly [value: string, name: string, tip: string])[];
  /** Read by one style of its strip alone. */
  only?: string;
}
export interface TrendGroup {
  name: string;
  items: readonly TrendItem[];
}

/** The whole layer: off on an ordinary chart until asked for. */
export const TRENDS_ON = 'trends';
export const LIMIT = 'trLimit';
export const REST = 'trRest';
export const WORDS = 'trWords';

export const TREND_GROUPS: readonly TrendGroup[] = [
  {
    name: 'Lines',
    items: [
      { key: 'trStart', name: 'Start line', tip: 'The week the price closed back above its 30-week average', on: true, ink: 'bull', width: 2, line: 0 },
      { key: 'trEnd', name: 'End line', tip: 'The week the price closed below its 30-week average again', on: true, ink: 'bear', width: 2, line: 0 },
      { key: 'trFalse', name: 'False start', tip: 'A move above the average that ended before it gained enough to count as a trend', on: true, ink: 'text', width: 1, line: 2 },
      { key: 'trAvg', name: '30-week average', tip: 'The average of the last 30 weekly closes. Winner Study uses it to tell trends apart', on: true, ink: 'ema200', width: 2, line: 0 },
    ],
  },
  {
    name: 'Marks',
    items: [
      { key: 'trSetup', name: 'Setup', tip: 'The first day of the trend this stock made the Trend Template, Flat Base or VCP list', on: true, ink: 'study1' },
      { key: 'trTop', name: 'Top', tip: 'The highest close of the trend. You only know it in hindsight', on: true, ink: 'study3' },
      { key: 'trPivot', name: 'Pocket pivots', tip: 'An up bar with more volume than any down bar of the last 10. Often a sign of early buying by big players', on: true, ink: 'inkSignal' },
      { key: 'trSnort', name: 'Bull Snorts', tip: 'A surge in demand: at least 3× average volume, with the close up and near the high. Hidden here if your Pocket Pivot Volume indicator already shows them', on: true, ink: 'inkSpark' },
      { key: 'trRests', name: 'Rests', tip: 'Pauses during a trend, with no new weekly closing high. Shows how long each lasted and how far the price dipped', on: true, ink: 'ema200', width: 1, line: 1 },
    ],
  },
  {
    name: 'Volume bars',
    items: [
      { key: 'trLoud', name: 'Above-average volume', tip: 'Colours the volume bars that beat their 50-bar average. Very tall bars are cut short so the rest stay readable', on: true },
      { key: 'trLoudUp', name: 'Up on high volume', tip: 'Closed higher on above-average volume. Buyers were in control', on: true, ink: 'inkBull2' },
      { key: 'trLoudDown', name: 'Down on high volume', tip: 'Closed lower on above-average volume. Sellers were in control', on: true, ink: 'inkBear2' },
    ],
  },
  {
    name: 'Background',
    items: [
      { key: 'trRibbon', name: 'Ribbon along the top', tip: 'Labels each trend with its gain and length', on: true },
      { key: 'trOver', name: 'Band over the average', tip: 'Shades the chart while a trend is running', on: true, ink: 'bull', alpha: 9 },
      { key: 'trUnder', name: 'Band under the average', tip: 'Shades the chart between trends', on: true, ink: 'bear', alpha: 7 },
    ],
  },
  {
    name: 'Strips under the chart',
    items: [
      { key: 'trBreadth', name: 'Market breadth', tip: 'How much of the market is taking part: the share of stocks above their 20, 50 and 200-day averages', on: true, styles: [
        ['score', 'One score', 'One number for market health. Above 50 is healthy, below 50 is weak'],
        ['heat', 'Heat rows', 'One row per average. The stronger the colour, the stronger the reading. The top row usually turns first'],
        ['phase', 'Market phase', 'Strong: over half of all stocks are above both their 20 and 200-day averages. Pullback: only the 200-day. Recovering: only the 20-day. Weak: neither'],
        ['lines', 'Three lines', 'A separate line for each average'],
      ] },
      { key: 'trGood', name: 'Good market', tip: 'The colour for healthy readings in the strips below the chart', on: true, ink: 'bull' },
      { key: 'trPoor', name: 'Poor market', tip: 'The colour for weak readings in the strips below the chart', on: true, ink: 'bear' },
      { key: 'tr20', name: 'Above the 20-day', tip: 'The share of stocks in a short-term uptrend', on: false, ink: 'study2', width: 1, line: 0, only: 'lines' },
      { key: 'tr50', name: 'Above the 50-day', tip: 'The share of stocks in a medium-term uptrend', on: true, ink: 'study0', width: 2, line: 0, only: 'lines' },
      { key: 'tr200', name: 'Above the 200-day', tip: 'The share of stocks in a long-term uptrend', on: false, ink: 'study1', width: 1, line: 0, only: 'lines' },
      { key: 'trMovers', name: '4% movers', tip: 'How many stocks jumped or dropped 4% or more in a day. On longer timeframes, the daily average', on: false, styles: [
        ['both', 'Up and down', 'Stocks up 4% above the line, stocks down 4% below it'],
        ['heat', 'Heat rows, daily', 'Rows for stocks up 4%, down 4% and the difference, day by day. The stronger the colour, the bigger the number'],
        ['heatDelta', 'Heat rows, smooth delta', 'The difference is averaged over 10 days to show the market’s phase. The up and down rows stay daily'],
        ['heatAll', 'Heat rows, all smooth', 'All three rows are averaged over 10 days. The calmest view, but single big days no longer stand out'],
        ['columns', 'Delta, columns', 'Stocks up 4% minus stocks down 4%, day by day'],
        ['line', 'Delta, line', 'Stocks up 4% minus stocks down 4%, smoothed over 10 days'],
      ] },
      { key: 'trUp4', name: 'Up 4%', tip: 'The colour for stocks up 4% or more', on: true, ink: 'study0', only: 'both' },
      { key: 'trDown4', name: 'Down 4%', tip: 'The colour for stocks down 4% or more', on: true, ink: 'ema200', only: 'both' },
      { key: 'trGrowth', name: 'Sales and profit growth', tip: 'Growth compared with the same period a year ago, shown from the day the results were known. If that day is not on record, an estimate is used. Quarterly where available, otherwise yearly', on: true, styles: [
        ['heat', 'Heat rows', 'One row for sales and one for profit, with the growth figure in each box'],
        ['columns', 'Columns', 'A pair of columns for each set of results. Taller means faster growth, capped at 150%'],
      ] },
      { key: 'trSales', name: 'Sales', tip: 'Show sales growth. The colour is for the Columns style', on: true, ink: 'study0' },
      { key: 'trProfit', name: 'Profit', tip: 'Show profit growth. The colour is for the Columns style', on: true, ink: 'ema200' },
    ],
  },
];
export const TREND_ITEMS: readonly TrendItem[] = TREND_GROUPS.flatMap((g) => g.items);
/** Which part belongs to which strip: of no use while that is off. */
export const PARENT: Record<string, string> = { trLoudUp: 'trLoud', trLoudDown: 'trLoud', tr20: 'trBreadth', tr50: 'trBreadth', tr200: 'trBreadth', trUp4: 'trMovers', trDown4: 'trMovers', trSales: 'trGrowth', trProfit: 'trGrowth' };

export const TREND_DEFAULTS: Record<string, string> = {
  [TRENDS_ON]: '0', [LIMIT]: '20', [REST]: '7', [WORDS]: '1',
  ...Object.fromEntries(TREND_ITEMS.flatMap((i) => [[i.key, i.on ? '1' : '0'], ...(i.width === undefined ? [] : [[`${i.key}W`, String(i.width)]]), ...(i.line === undefined ? [] : [[`${i.key}S`, String(i.line)]]), ...(i.styles ? [[`${i.key}V`, i.styles[0]![0]]] : [])])),
};
/** Every key of it, for "Reset this tab" and "Apply to all charts". */
export const TREND_KEYS: readonly string[] = [...Object.keys(TREND_DEFAULTS), ...TREND_ITEMS.filter((i) => i.ink).map((i) => `${i.key}C`)];

export const trendOn = (look: Look, key: string): boolean => (look[key] ?? TREND_DEFAULTS[key]) === '1';
/** How a strip is drawn: the style picked, or its usual one. */
export function styleOf(look: Look, key: string): string {
  const all = TREND_ITEMS.find((i) => i.key === key)?.styles ?? [];
  return (all.find(([v]) => v === look[`${key}V`]) ?? all[0])?.[0] ?? '';
}
/** Whether an item says nothing now: its strip is off, or drawn in a style that does not read it. */
export const idle = (look: Look, item: TrendItem): boolean => {
  const strip = PARENT[item.key];
  return strip !== undefined && (!trendOn(look, strip) || (item.only !== undefined && item.only !== styleOf(look, strip)));
};
const within = (raw: string | undefined, low: number, high: number, usual: number): number => {
  const v = Number(raw);
  return raw !== undefined && raw !== '' && Number.isFinite(v) ? Math.min(high, Math.max(low, v)) : usual;
};
export const limitOf = (look: Look): number => within(look[LIMIT], 1, 200, 20);
export const restOf = (look: Look): number => Math.round(within(look[REST], 2, 52, 7));

/** An item's colour, `#rrggbb` or `#rrggbbaa`: the one picked, or the theme's (`theme` reads one by name). */
export function trendColour(look: Look, item: TrendItem, theme: (name: string) => string): string {
  const own = look[`${item.key}C`];
  if (own) return own;
  const name = item.ink ?? 'text';
  // An indicator colour the theme does not set is worked out from those it does.
  const c = (name.startsWith('ink') ? themeInks(theme)[INK_THEME.indexOf(name)]! : theme(name)).slice(0, 7);
  return item.alpha === undefined ? c : c + Math.round(item.alpha * 2.55).toString(16).padStart(2, '0');
}
export interface Pen {
  colour: string;
  width: number;
  line: number;
}
export function penOf(look: Look, key: string, theme: (name: string) => string): Pen {
  const item = TREND_ITEMS.find((i) => i.key === key)!;
  return { colour: trendColour(look, item, theme), width: within(look[`${key}W`], 1, 6, item.width ?? 1), line: within(look[`${key}S`], 0, 2, item.line ?? 0) };
}
