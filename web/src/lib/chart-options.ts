/**
 * Every setting of one chart, and the one tab of Chart settings it is on. Pure:
 * the dialog (components/ChartSettings) draws them, "Reset this tab" and the
 * search read them here. A key keeps its name for ever: charts are saved with
 * them (`chartTheme` over the workspace's theme, or the panel's own fields).
 */
import type { ChartPanelState } from '../workspace/model';
import { MINE, MINE_DEFAULTS } from './my-position';
import { CANDLE_PARTS, FONT_PX, LEGEND, VOLUME_CANDLES, WATERMARK } from './theme';
import { TRADE_DEFAULTS, TRADES } from './trade-marks';
import { TREND_DEFAULTS, TREND_ITEMS, TREND_KEYS, TRENDS_ON } from './trend-options';

export const TABS = [
  { id: 'show', label: 'Show' },
  { id: 'candles', label: 'Candles' },
  { id: 'labels', label: 'Labels' },
  { id: 'scales', label: 'Scales' },
  { id: 'trades', label: 'My trades' },
  { id: 'trends', label: 'Trends' },
  { id: 'events', label: 'Events' },
  { id: 'look', label: 'Look' },
] as const;
export type Tab = (typeof TABS)[number]['id'];

/** Values where neither the chart nor the workspace sets one. */
export const DEFAULTS: Record<string, string> = {
  hollow: '0', lineSource: '0', [VOLUME_CANDLES.ref]: '0', [VOLUME_CANDLES.size]: '100', [VOLUME_CANDLES.exag]: '100', [VOLUME_CANDLES.overlap]: '0', lineArea: '0',
  [CANDLE_PARTS.body]: '1', [CANDLE_PARTS.border]: '0', [CANDLE_PARTS.wick]: '1', [CANDLE_PARTS.previous]: '0', [CANDLE_PARTS.last]: '1',
  lastBadge: '1', countdown: '1', tickGap: '50', crossStyle: '1', crossWidth: '1', crossOff: '0',
  marginTop: '20', marginBottom: '10', rightBars: '2', separatorOff: '0', gradient: '0', grid: '0', gridAxes: '0', [FONT_PX.name]: FONT_PX.value,
  [WATERMARK.on]: '0', [WATERMARK.at]: 'mc', [WATERMARK.alpha]: '9',
  ...TRADE_DEFAULTS, ...MINE_DEFAULTS, ...TREND_DEFAULTS,
  events: '1', evResults: '1', evActions: '1', evNews: '1', evDeals: '1',
  [LEGEND.bar]: '1', [LEGEND.inputs]: '1', [LEGEND.values]: '1',
};

/** The look's keys a tab's details set. */
export const TAB_KEYS: Record<Exclude<Tab, 'show'>, readonly string[]> = {
  candles: ['bull', 'bear', 'candleBody', 'candleBorder', 'borderUp', 'borderDown', 'candleWick', 'wickUp', 'wickDown', 'hollow', 'candlePrev', 'candleSolid', 'line', 'lineSource', 'lineArea', ...Object.values(VOLUME_CANDLES)],
  labels: [...Object.values(LEGEND), ...Object.values(WATERMARK), 'lastLine', 'lastUp', 'lastDown', 'lastBadge', 'countdown'],
  scales: ['tickGap', 'marginTop', 'marginBottom', 'rightBars'],
  trades: [...Object.values(TRADES), ...Object.values(MINE)],
  trends: TREND_KEYS,
  events: ['events', 'evResults', 'evActions', 'evNews', 'evDeals'],
  look: ['background', 'gradient', 'gradientColor', 'grid', 'gridAxes', 'gridColor', 'separatorOff', 'separator', 'crossOff', 'crosshair', 'crossStyle', 'crossWidth', 'text', 'border', 'labelBackground', FONT_PX.name],
};

/** The panel's own fields a tab sets: what a new chart has. */
export const TAB_FIELDS: Partial<Record<Tab, Partial<ChartPanelState>>> = {
  candles: { line: false, volCandles: undefined, bars: undefined, barHlc: undefined, barVol: undefined },
  labels: { legendShut: false, infoShut: undefined },
  scales: { log: false, pct: undefined, invert: undefined, axisLeft: undefined },
  trades: { buySell: undefined },
};

/** The switches of Show: the look's key each turns, `1` or `0` (`off`: `1` hides it). Those of the panel's own fields are the dialog's. */
export const SWITCHES: readonly { key: string; off?: true }[] = [
  { key: 'lastLine' }, { key: 'lastBadge' }, { key: 'countdown' }, { key: LEGEND.bar }, { key: LEGEND.inputs }, { key: LEGEND.values }, { key: WATERMARK.on },
  { key: TRADES.on }, { key: TRADES.paper }, { key: MINE.on }, { key: TRENDS_ON }, { key: 'events' }, { key: 'evResults' }, { key: 'evActions' }, { key: 'evNews' }, { key: 'evDeals' },
  { key: 'grid' }, { key: 'separatorOff', off: true }, { key: 'crossOff', off: true },
];

/** What "Reset this tab" takes back: Show's own switches alone, any other tab's every setting. */
export const keysOf = (tab: Tab): readonly string[] => (tab === 'show' ? SWITCHES.map((s) => s.key) : TAB_KEYS[tab]);
export const fieldsOf = (tab: Tab): Partial<ChartPanelState> => (tab === 'show' ? { legendShut: false, infoShut: undefined, buySell: undefined } : (TAB_FIELDS[tab] ?? {}));

/** What can be searched for: a row's label on its tab, and other words for it. */
export const FINDS: readonly { label: string; tab: Tab; words?: string }[] = [
  { label: 'Style', tab: 'candles', words: 'candles bars line volume type' },
  { label: 'Body', tab: 'candles', words: 'colour up down green red bull bear fill' },
  { label: 'Borders', tab: 'candles', words: 'outline colour' },
  { label: 'Wick', tab: 'candles', words: 'shadow colour' },
  { label: 'Hollow', tab: 'candles', words: 'outline empty' },
  { label: 'Colour by', tab: 'candles', words: 'previous close' },
  { label: 'Bar figures', tab: 'labels', words: 'legend ohlc open high low close change volume status line timeframe' },
  { label: 'Indicator rows', tab: 'labels', words: 'legend fold names' },
  { label: 'Indicator settings', tab: 'labels', words: 'legend numbers inputs' },
  { label: 'Indicator values', tab: 'labels', words: 'legend figures' },
  { label: 'Info box', tab: 'labels', words: 'fields sector market cap float' },
  { label: 'Price line', tab: 'labels', words: 'last price current colour' },
  { label: 'Price tag', tab: 'labels', words: 'last price label scale' },
  { label: 'Countdown', tab: 'labels', words: 'time to bar close timer' },
  { label: 'Watermark', tab: 'labels', words: 'symbol background text logo' },
  { label: 'Mode', tab: 'scales', words: 'log logarithmic percent regular linear price scale' },
  { label: 'Auto-fit', tab: 'scales', words: 'auto scale' },
  { label: 'Invert', tab: 'scales', words: 'upside down' },
  { label: 'Side', tab: 'scales', words: 'left right placement axis' },
  { label: 'Price labels', tab: 'scales', words: 'density spacing dense roomy' },
  { label: 'Margins', tab: 'scales', words: 'top bottom right room empty bars offset' },
  { label: 'Buy and sell labels', tab: 'trades', words: 'my trades marks real paper tradebook arrows' },
  { label: 'Show on', tab: 'trades', words: 'only this chart all charts multi layout hide trades position' },
  { label: 'Beside the tag', tab: 'trades', words: 'price quantity shares amount rupees value size' },
  { label: 'My position', tab: 'trades', words: 'average cost stop holding lots add' },
  { label: 'Amounts', tab: 'trades', words: 'hide rupees private percent only' },
  { label: 'In pictures', tab: 'trades', words: 'screenshot save copy private' },
  { label: 'Buy/sell buttons', tab: 'trades', words: 'order paper ticket' },
  { label: 'Zerodha tradebook', tab: 'trades', words: 'import csv files forget' },
  { label: 'Trends over the 30-week average', tab: 'trends', words: 'deep dive winner study start end line stage weinstein ribbon' },
  { label: 'A trend is a rise of', tab: 'trends', words: 'limit false start percent' },
  { label: 'A rest is', tab: 'trends', words: 'weeks consolidation base without a new high' },
  { label: 'Words', tab: 'trends', words: 'labels tags' },
  ...TREND_ITEMS.map((i) => ({ label: i.name, tab: 'trends' as const, words: 'colour line width trends' })),
  { label: 'Results', tab: 'events', words: 'earnings quarterly' },
  { label: 'Dividends and splits', tab: 'events', words: 'bonus rights corporate actions' },
  { label: 'Announcements', tab: 'events', words: 'orders board meeting filings news' },
  { label: 'Bulk and block deals', tab: 'events', words: 'deal' },
  { label: 'Fill', tab: 'look', words: 'background colour gradient canvas' },
  { label: 'Grid', tab: 'look', words: 'lines horizontal vertical' },
  { label: 'Pane separators', tab: 'look', words: 'lines between panes' },
  { label: 'Crosshair', tab: 'look', words: 'cursor lines dashed dotted colour' },
  { label: 'Scale text', tab: 'look', words: 'font size colour axis' },
  { label: 'Scale lines', tab: 'look', words: 'border colour axis' },
  { label: 'Label background', tab: 'look', words: 'crosshair price time' },
  { label: 'Theme', tab: 'look', words: 'dark light white preset colours' },
];

export function find(text: string): typeof FINDS {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return [];
  const tab = (t: Tab) => TABS.find((x) => x.id === t)!.label;
  return FINDS.filter((f) => {
    const all = `${f.label} ${tab(f.tab)} ${f.words ?? ''}`.toLowerCase();
    return words.every((w) => all.includes(w));
  });
}
