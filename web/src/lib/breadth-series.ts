/**
 * The breadth panel's charts' series, out of the server's days (screens.rs
 * `BreadthDay`): the share of stocks above their 20, 50 and 200-day averages,
 * net new 52-week highs, and the share near their high and their low.
 */
export interface BreadthDayLike {
  day: number;
  highs: number;
  lows: number;
  advancing?: number;
  declining?: number;
  above50: number;
  of50: number;
  above200: number;
  of200: number;
  above20?: number;
  of20?: number;
  near_high?: number;
  near_low?: number;
  of52?: number;
}

const share = (part: number | undefined, of: number | undefined): number | null => (part === undefined || !of ? null : (part / of) * 100);

export interface BreadthSeries {
  days: number[];
  above20: (number | null)[];
  above50: (number | null)[];
  above200: (number | null)[];
  netHighs: number[];
  nearHigh: (number | null)[];
  nearLow: (number | null)[];
  /** Stocks up less stocks down, added up day by day over the days given: where it goes matters, not how high it stands. */
  adLine: number[];
}

export function breadthSeries(days: readonly BreadthDayLike[]): BreadthSeries {
  let sum = 0;
  return {
    days: days.map((d) => d.day),
    above20: days.map((d) => share(d.above20, d.of20)),
    above50: days.map((d) => share(d.above50, d.of50)),
    above200: days.map((d) => share(d.above200, d.of200)),
    netHighs: days.map((d) => d.highs - d.lows),
    nearHigh: days.map((d) => share(d.near_high, d.of52)),
    nearLow: days.map((d) => share(d.near_low, d.of52)),
    adLine: days.map((d) => (sum += (d.advancing ?? 0) - (d.declining ?? 0))),
  };
}

/** A line through the known values across `w`×`h`, `lo`–`hi` bottom to top; gaps where none. */
export function linePath(xs: readonly (number | null)[], w: number, h: number, lo: number, hi: number): string {
  const step = xs.length > 1 ? w / (xs.length - 1) : 0;
  const y = (v: number) => h - ((Math.min(hi, Math.max(lo, v)) - lo) / (hi - lo || 1)) * h;
  let out = '';
  let pen = false;
  xs.forEach((v, i) => {
    if (v === null) {
      pen = false;
      return;
    }
    out += `${pen ? 'L' : 'M'}${(i * step).toFixed(1)},${y(v).toFixed(1)} `;
    pen = true;
  });
  return out.trim();
}

/** The days shown: `span` of them, ending `back` before the last; and how far back it can go. */
export function shownDays<T>(days: readonly T[], span: number, back: number): { days: T[]; back: number; most: number } {
  const most = Math.max(0, days.length - span);
  const at = Math.min(most, Math.max(0, Math.round(back)));
  return { days: days.slice(Math.max(0, days.length - at - span), days.length - at), back: at, most };
}
