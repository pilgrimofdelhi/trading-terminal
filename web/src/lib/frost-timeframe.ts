/**
 * A Frost Script's timeframe setting, `timeframe("D")` (crates/frost-script
 * timeframe.rs): held as a number — 0 the chart's own, minutes as themselves,
 * 1,000,000 + n days, 2,000,000 + n weeks, 3,000,000 + n months — and offered
 * as TradingView offers its timeframes, any other typed in.
 */
const DAYS = 1_000_000;
const WEEKS = 2_000_000;
const MONTHS = 3_000_000;

/** TradingView's own, as the settings list them. */
export const TIMEFRAMES: readonly (readonly [string, number])[] = [
  ['Chart', 0],
  ['1 minute', 1],
  ['3 minutes', 3],
  ['5 minutes', 5],
  ['10 minutes', 10],
  ['15 minutes', 15],
  ['30 minutes', 30],
  ['45 minutes', 45],
  ['1 hour', 60],
  ['2 hours', 120],
  ['3 hours', 180],
  ['4 hours', 240],
  ['1 day', DAYS + 1],
  ['1 week', WEEKS + 1],
  ['1 month', MONTHS + 1],
];

/** A timeframe typed as Pine or the chart write one — "7", "45m", "3h", "2D", "W", "3M" — as its number; null for anything else. */
export function tfCode(text: string): number | null {
  const t = text.trim();
  if (!t || /^chart$/i.test(t)) return 0;
  const m = /^(\d{0,5})([mhHdDwWM]?)$/.exec(t);
  if (!m || (!m[1] && !m[2])) return null;
  const n = m[1] ? Number(m[1]) : 1;
  if (n === 0) return null;
  const minutes = (x: number) => (x % 1440 === 0 ? DAYS + x / 1440 : x <= 99_999 ? x : null);
  switch (m[2]) {
    case '':
    case 'm':
      return minutes(n);
    case 'h':
    case 'H':
      return minutes(n * 60);
    case 'd':
    case 'D':
      return n <= 999 ? DAYS + n : null;
    case 'w':
    case 'W':
      return n <= 999 ? WEEKS + n : null;
    default:
      return n <= 999 ? MONTHS + n : null;
  }
}

/** A timeframe's number as the script reads it: "" for the chart's own, "45m", "1h", "D", "2D", "W", "M"; null for none. */
export function tfText(code: number): string | null {
  if (!Number.isInteger(code) || code < 0) return null;
  const unit = (n: number, u: string) => (n === 1 ? u : `${n}${u}`);
  if (code === 0) return '';
  if (code <= 99_999) return code % 1440 === 0 ? unit(code / 1440, 'D') : code % 60 === 0 ? `${code / 60}h` : `${code}m`;
  if (code > DAYS && code < DAYS + 1000) return unit(code - DAYS, 'D');
  if (code > WEEKS && code < WEEKS + 1000) return unit(code - WEEKS, 'W');
  if (code > MONTHS && code < MONTHS + 1000) return unit(code - MONTHS, 'M');
  return null;
}
