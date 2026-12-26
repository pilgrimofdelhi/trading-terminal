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
  ['sector', 'Sector · industry', 'The header line: the stock’s sector and industry (its themes on hover)'],
  ['mtf', 'MTF', 'The header chip: whether the broker funds the stock on margin (Margin Trading Facility)'],
  ['M.Cap', 'Market cap', 'Market capitalisation in ₹ crores, and Large, Mid, Small or Micro'],
  ['Circuit', 'Circuit band', 'The price band: the lowest and highest it can trade at in the session'],
  ['To circuit', 'To circuit', 'How far the last price is from the upper and lower circuit (with Dhan signed in)'],
  ['RS', 'RS rating', 'Relative strength, 1–99, against every other stock over a year: 80+ leads'],
  ['RVol', 'RVol', 'Relative volume: today’s (live in the session) against its usual'],
  ['Delivery', 'Delivery %', 'Share of the last day’s volume taken into demat, and its 20-day average'],
  ['ADR', 'ADR', 'Average daily range over 20 days, high to low, in percent'],
  ['ATR', 'ATR', '14-day average true range, in rupees and as a share of the price'],
  ['Smoothness', 'Smoothness', 'How cleanly it got here, bottom to top, on this chart’s own timeframe: 0 (whips up and down) to 100 (a clean grind)'],
  ['Exp. move', 'Expected move', 'How far it normally moves in a session, ± in percent and rupees: the volatility forecast for the next one (for this server’s owner)'],
  ['52w high', '52-week high', 'How far below the year’s high it closed'],
  ['52w low', '52-week low', 'How far above the year’s low it closed'],
  ['Trend', 'Trend', 'Stage 2 (Minervini’s trend template), or where it sits against its 200-day average'],
  ['P/E', 'P/E', 'Price over the last four quarters’ earnings (screener.in)'],
  ['ROE · ROCE', 'ROE · ROCE', 'Return on equity and on capital employed, last year (screener.in)'],
  ['Qtr YoY', 'Quarter YoY', 'The latest quarter’s sales and profit growth against a year before (screener.in)'],
  ['Debt/Equity', 'Debt/Equity', 'Borrowings over shareholders’ equity, latest balance sheet (screener.in)'],
  ['Promoters', 'Promoters', 'Promoters’ holding, and its change since the quarter before (screener.in)'],
  ['Results move', 'Results move', 'How the price took its last results, and the average move over the last eight'],
  ['Next results', 'Next results', 'When the next board meeting on results is (NSE)'],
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
