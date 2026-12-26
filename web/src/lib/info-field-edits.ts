/**
 * The info box's fields as its settings list them, and the settings' changes
 * to the choice (lib/info-fields). Loaded with the settings
 * (components/InfoBoxSettings), not with the page.
 */
import type { InfoPrefs } from './info-fields';
import { orderOf } from './stock-info';

/** The box's header line: the sector and industry, and the MTF chip. They keep their place. */
export const HEAD = ['sector', 'mtf'];

/** Each field, by its row's own label (or the header's key), in the box's own order: its name in the settings, and what it tells. */
export const FIELDS: [field: string, name: string, tip: string][] = [
  ['sector', 'Sector · industry', 'The stock’s sector and industry, in the header line. Hover to see its themes.'],
  ['mtf', 'MTF', 'Whether the broker funds this stock on margin (MTF), shown in the header'],
  ['M.Cap', 'Market cap', 'Market cap in ₹ crores, with the size: Large, Mid, Small or Micro'],
  ['Circuit', 'Circuit band', 'The lowest and highest prices the stock can trade at in this session'],
  ['To circuit', 'To circuit', 'How far the last price is from the upper and lower circuit limits. Needs Dhan to be connected.'],
  ['RS', 'RS rating', 'How strong the stock was over a year against all others, from 1 to 99. 80 and above are leaders.'],
  ['RVol', 'RVol', 'Volume relative to its usual level, updated live during the session'],
  ['Delivery', 'Delivery %', 'Share of the last day’s volume taken into demat, with the 20-day average'],
  ['ADR', 'ADR', 'The average daily high-to-low range over 20 days, in percent'],
  ['ATR', 'ATR', 'The 14-day ATR, in rupees and as a percent of the price'],
  ['Smoothness', 'Smoothness', 'How cleanly the stock trends on this chart’s timeframe. 0 whips up and down and 100 is a clean, steady trend.'],
  ['Exp. move', 'Expected move', 'How far the stock normally moves in a session, ± in percent and rupees. It is a volatility forecast for the next session, available only to this server’s owner.'],
  ['52w high', '52-week high', 'How far the last close is below the 52-week high'],
  ['52w low', '52-week low', 'How far the last close is above the 52-week low'],
  ['Trend', 'Trend', 'Shows Stage 2 when the stock passes Minervini’s trend template. Otherwise shows its position against the 200-day average.'],
  ['P/E', 'P/E', 'Price divided by earnings over the last 4 quarters (screener.in)'],
  ['ROE · ROCE', 'ROE · ROCE', 'Return on equity and return on capital employed for the last year (screener.in)'],
  ['Qtr YoY', 'Quarter YoY', 'Sales and profit growth in the latest quarter compared with a year earlier (screener.in)'],
  ['Debt/Equity', 'Debt/Equity', 'Borrowings divided by shareholders’ equity, from the latest balance sheet (screener.in)'],
  ['Promoters', 'Promoters', 'How much of the company the promoters own, and the change since the previous quarter (screener.in)'],
  ['Results move', 'Results move', 'How price reacted to the last results, and the average move over the last 8'],
  ['Next results', 'Next results', 'The date of the next board meeting on results (NSE)'],
];
const KEYS = FIELDS.map(([k]) => k);
const ROWS = KEYS.filter((k) => !HEAD.includes(k));

/** The rows in the order the box shows them: those placed, then the rest in their own order. */
export function rowOrder(p: InfoPrefs): string[] {
  const placed = orderOf(p).filter((k) => ROWS.includes(k));
  return [...placed, ...ROWS.filter((k) => !placed.includes(k))];
}

/** Every field in the settings' order: the header's two, then the rows as the box shows them. */
export const settingsOrder = (p: InfoPrefs): string[] => [...HEAD, ...rowOrder(p)];

/** Every field off: the box hides itself and its legend row says so. */
export const allOff = (p: InfoPrefs): boolean => KEYS.every((k) => p.hidden.includes(k));

export const isDefault = (p: InfoPrefs): boolean => !p.hidden.length && !p.order.length;

export function setShown(p: InfoPrefs, field: string, on: boolean): InfoPrefs {
  return { ...p, hidden: [...KEYS, ...p.hidden.filter((k) => !KEYS.includes(k))].filter((k) => (k === field ? !on : p.hidden.includes(k))) };
}

/** Every field on, the order kept. */
export const showAll = (p: InfoPrefs): InfoPrefs => ({ ...p, hidden: [] });

/** A row one place up (-1) or down (+1); a header field or an edge stays. Back in the box's own order, nothing is kept. */
export function moveField(p: InfoPrefs, field: string, by: -1 | 1): InfoPrefs {
  const order = rowOrder(p);
  const i = order.indexOf(field);
  const j = i + by;
  if (i < 0 || j < 0 || j >= order.length) return p;
  [order[i], order[j]] = [order[j]!, order[i]!];
  return { ...p, order: order.every((k, n) => k === ROWS[n]) ? [] : order };
}
