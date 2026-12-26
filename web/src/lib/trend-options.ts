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
      { key: 'trStart', name: 'Start line', tip: 'The week the stock closed back over its 30-week average', on: true, ink: 'bull', width: 2, line: 0 },
      { key: 'trEnd', name: 'End line', tip: 'The week it closed under the average again', on: true, ink: 'bear', width: 2, line: 0 },
      { key: 'trFalse', name: 'False start', tip: 'It closed over the average, but rose less than the limit before it closed under again', on: true, ink: 'text', width: 1, line: 2 },
      { key: 'trAvg', name: '30-week average', tip: 'Of weekly closes, joined from week to week', on: true, ink: 'ema200', width: 2, line: 0 },
    ],
  },
  {
    name: 'Marks',
    items: [
      { key: 'trSetup', name: 'Setup', tip: 'The first day in the trend that the Trend template, Flat base or VCP list had the stock', on: true, ink: 'study1' },
      { key: 'trTop', name: 'Top', tip: 'The highest close of the trend. It is known only afterwards', on: true, ink: 'study3' },
      { key: 'trPivot', name: 'Pocket pivots', tip: 'On the chart’s own bars, as the Pocket Pivot Volume indicator’s: a bar that closed up on more volume than any down bar of the ten before', on: true, ink: 'inkSignal' },
      { key: 'trSnort', name: 'Bull Snorts', tip: 'A square under a bar on three times its 50-bar average volume or more that closed up, in the top 35% of its range. Left to the Pocket Pivot Volume indicator where that marks them on the chart', on: true, ink: 'inkSpark' },
      { key: 'trRests', name: 'Rests', tip: 'Weeks on end without a new high on the way to the top, with their length and depth', on: true, ink: 'ema200', width: 1, line: 1 },
    ],
  },
  {
    name: 'Volume bars',
    items: [
      { key: 'trLoud', name: 'Above-average volume', tip: 'Colours the chart’s own volume bars as the Pocket Pivot Volume indicator does its own: pocket pivots, then the bars on more than the 50-bar average volume, the rest grey. A spike far over the others in view is cut short, so that they stay readable', on: true },
      { key: 'trLoudUp', name: 'Up on high volume', tip: 'Closed over the bar before', on: true, ink: 'inkBull2' },
      { key: 'trLoudDown', name: 'Down on high volume', tip: 'Closed under the bar before', on: true, ink: 'inkBear2' },
    ],
  },
  {
    name: 'Background',
    items: [
      { key: 'trRibbon', name: 'Ribbon along the top', tip: 'Each stretch over and under the average, with its rise and weeks, in the colours of the start, end and false start', on: true },
      { key: 'trOver', name: 'Band over the average', tip: 'Behind the candles, while a trend is on', on: true, ink: 'bull', alpha: 9 },
      { key: 'trUnder', name: 'Band under the average', tip: 'Behind the candles, between trends', on: true, ink: 'bear', alpha: 7 },
    ],
  },
  {
    name: 'Strips under the chart',
    items: [
      { key: 'trBreadth', name: 'Market breadth', tip: 'How many of the market’s stocks are above their own 20, 50 and 200-day averages, day by day', on: true, styles: [
        ['score', 'One score', 'The average of the three shares: over 50 most stocks are healthy, under it most are not'],
        ['heat', 'Heat rows', 'A row for each average, deeper the further from half of the stocks. The top row turns first'],
        ['phase', 'Market phase', 'Strong: over half of the stocks above both their 200 and 20-day averages. Pullback: above the 200-day alone. Recovering: above the 20-day alone. Weak: neither'],
        ['lines', 'Three lines', 'Each share as a line of its own'],
      ] },
      { key: 'trGood', name: 'Good market', tip: 'Its colour in the score, the heat rows, the phases and the delta', on: true, ink: 'bull' },
      { key: 'trPoor', name: 'Poor market', tip: 'Its colour in the same', on: true, ink: 'bear' },
      { key: 'tr20', name: 'Above the 20-day', tip: 'A line in the breadth strip', on: false, ink: 'study2', width: 1, line: 0, only: 'lines' },
      { key: 'tr50', name: 'Above the 50-day', tip: 'A line in the breadth strip', on: true, ink: 'study0', width: 2, line: 0, only: 'lines' },
      { key: 'tr200', name: 'Above the 200-day', tip: 'A line in the breadth strip', on: false, ink: 'study1', width: 1, line: 0, only: 'lines' },
      { key: 'trMovers', name: '4% movers', tip: 'Stocks up 4% or more on the day over the line, down 4% under it. On a weekly chart, the week’s average', on: false, styles: [
        ['both', 'Up and down', 'Two sets of columns'],
        ['columns', 'Delta, columns', 'Those up less those down, a column a day'],
        ['line', 'Delta, line', 'Those up less those down, the average of ten days'],
      ] },
      { key: 'trUp4', name: 'Up 4%', tip: 'Its colour', on: true, ink: 'study0', only: 'both' },
      { key: 'trDown4', name: 'Down 4%', tip: 'Its colour', on: true, ink: 'ema200', only: 'both' },
      { key: 'trGrowth', name: 'Sales and profit growth', tip: 'On the year before, percent, from the day they count: the day after the results came out, or, where that day is only a guess, the last day the law allows. By the quarter; by the full year before quarters are kept', on: true },
      { key: 'trSales', name: 'Sales', tip: 'Its colour', on: true, ink: 'study0' },
      { key: 'trProfit', name: 'Profit', tip: 'Its colour', on: true, ink: 'ema200' },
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
