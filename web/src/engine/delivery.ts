/**
 * An NSE stock's delivery for a chart's Frost Scripts: `delivery` and
 * `delivered` (crates/frost-script `DELIVERY`), given as another market's bars
 * are, six columns, the percent as open to close and the shares as volume.
 * Read from the server's `/api/delivery` (bins/server indices.rs, NSE's daily
 * `sec_bhavdata_full`) the first time a script on the chart reads them, and
 * only for an NSE stock: any other market is given nothing, and reads na.
 *
 * - A bar of a day or longer: the days that open inside it, the percent their
 *   average and the shares their sum.
 * - A bar shorter than a day: its day's figures, the same on each bar of it.
 *
 * A day NSE has not given yet (today, until its file is read after the close)
 * is na.
 */
import { stockExchange } from '../lib/markets';
import { indexAuth } from './index-auth';

/** The market name crates/frost-script gives them under (`DELIVERY`). */
export const DELIVERY = 'delivery';

/** `[ms of the day's UTC midnight, percent, shares]`; the shares are missing from a server older than them. */
export type DeliveryRow = readonly [number, number, number?];

const DAY = 86_400_000;
/** India's clock, ahead of UTC: a bar's day is its day there. */
const IST = 19_800_000;
/** Asked again this often while a script reads it: NSE gives a day's once, after the close. */
const REFRESH_MS = 30 * 60_000;

/** The UTC midnight of the day `ms` falls in, in India: as the server dates a day's row. */
const dayOf = (ms: number): number => Math.floor((ms + IST) / DAY) * DAY;

/** The rows folded into bars opening at `time`, `barMs` long, into `out` at `at`, a column of `n` after another. */
export function foldDelivery(rows: readonly DeliveryRow[], time: Float64Array, barMs: number, out: Float64Array, at: number): void {
  const n = time.length;
  const put = (i: number, pct: number, shares: number) => {
    for (let f = 0; f < 4; f += 1) out[at + f * n + i] = pct;
    out[at + 4 * n + i] = shares;
  };
  if (barMs < DAY) {
    const byDay = new Map(rows.map((r) => [r[0], r]));
    for (let i = 0; i < n; i += 1) {
      const r = byDay.get(dayOf(time[i]!));
      if (r) put(i, r[1], r[2] ?? Number.NaN);
    }
    return;
  }
  let r = 0;
  for (let i = 0; i < n; i += 1) {
    // By the day each bar opens in India: a daily bar opening at UTC or Indian midnight, or at
    // 09:15 there, is that day's, never the day before's.
    const from = dayOf(time[i]!);
    // The last bar runs its length on; a month's (given as 30 days) to its 31st.
    const to = i + 1 < n ? dayOf(time[i + 1]!) : from + (barMs >= 28 * DAY ? 31 * DAY : barMs);
    while (r < rows.length && rows[r]![0] < from) r += 1;
    let [pct, shares, count] = [0, 0, 0];
    for (; r < rows.length && rows[r]![0] < to; r += 1, count += 1) {
      pct += rows[r]![1];
      shares += rows[r]![2] ?? Number.NaN;
    }
    if (count > 0) put(i, pct / count, shares);
  }
}

/** One stock's delivery, followed for as long as a script reads it. */
export class Delivery {
  rows: DeliveryRow[] = [];
  private timer: ReturnType<typeof setInterval> | undefined;
  private request = 0;

  constructor(
    readonly market: string,
    private readonly barMs: number,
    private readonly due: () => void,
    // Called as a plain function: `this.get(…)` would call the browser's own fetch on this
    // object, which it refuses ("Illegal invocation"), and nothing was ever asked for.
    private readonly get: typeof fetch = (input, init) => fetch(input, init),
    private readonly path = '/api/delivery',
  ) {
    void this.load();
    this.timer = setInterval(() => void this.load(), REFRESH_MS);
  }

  /** Its days at the chart's bars, into `out` at `at`. */
  columns(time: Float64Array, out: Float64Array, at: number): void {
    foldDelivery(this.rows, time, this.barMs, out, at);
  }

  private async load(): Promise<void> {
    const req = ++this.request;
    try {
      const res = await this.get(`${this.path}?market=${encodeURIComponent(this.market)}`, { headers: indexAuth() });
      if (!res.ok || req !== this.request) return;
      const got = (await res.json()) as unknown;
      if (!Array.isArray(got) || req !== this.request) return;
      this.rows = got.filter((r): r is DeliveryRow => Array.isArray(r) && typeof r[0] === 'number' && typeof r[1] === 'number');
      this.due();
    } catch (e) {
      // The server away: what it had stays, and it asks again next time. Said, so a fault here shows.
      console.warn('delivery:', e);
    }
  }

  stop(): void {
    clearInterval(this.timer);
    this.timer = undefined;
    this.request += 1;
  }
}

/**
 * The chart's delivery where it is an NSE stock; null, read as na, for any other market.
 * `path` another server's rows of the same shape, `[day, value, second value]`: `/api/vol/days`
 * gives `expmove` (bins/server vol.rs), each day's forecast σ in percent and the close it is around.
 */
export function deliveryOf(chart: string, barMs: number, due: () => void, get?: typeof fetch, path?: string): Delivery | null {
  return stockExchange(chart) === 'NSE' ? new Delivery(chart, barMs, due, get, path) : null;
}
