/**
 * Seasonality's data: a market's whole daily history, from the candle API the
 * charts read (the Stonky server's `/api/index/candles` for NSE/BSE stocks,
 * indices and futures; the exchange's own for crypto), page after page back
 * until there is no more. Aggregated in the browser (lib/seasonality): a month
 * is a handful of numbers, and the days are fetched once and kept a while.
 */
import { parseMarket } from './markets';
import { pageLimit, rowsIn, type Row } from '../engine/exchange-rest';

/** Pages at most: 2,000 days each on the Stonky server, some 30 years. */
const MAX_PAGES = 16;
/** Days kept this long before asking again. */
const KEEP_MS = 10 * 60_000;

const kept = new Map<string, { at: number; rows: Promise<Row[]> }>();

/** NIFTY 50: the benchmark an excess return is read against. */
export const BENCHMARK = 'index:NIFTY_50_NSEI';

async function load(market: string): Promise<Row[]> {
  const ref = parseMarket(market);
  if (!ref) throw new Error('Seasonality reads one market, not a ratio');
  const limit = pageLimit(ref);
  let rows: Row[] = [];
  let end: number | undefined;
  for (let page = 0; page < MAX_PAGES; page++) {
    const got = (await rowsIn(ref, '1d', end === undefined ? {} : { end }, limit)).filter((r) => end === undefined || r[0]! <= end);
    if (!got.length) break;
    const first = got[0]![0]!;
    rows = [...got, ...rows.filter((r) => r[0]! > got[got.length - 1]![0]!)];
    // No further back: a short page, or none older than the last.
    if (got.length < limit / 2 || (end !== undefined && first >= end)) break;
    end = first - 1;
  }
  return rows;
}

/** The market's daily bars, oldest first: kept a few minutes, a failure not kept. */
export function dailyHistory(market: string): Promise<Row[]> {
  const hit = kept.get(market);
  if (hit && Date.now() - hit.at < KEEP_MS) return hit.rows;
  const rows = load(market);
  kept.set(market, { at: Date.now(), rows });
  rows.catch(() => kept.delete(market));
  return rows;
}
