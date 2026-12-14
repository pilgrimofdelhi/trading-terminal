/**
 * A month of daily closes for a watchlist row's line: Indian stocks and
 * indices (`index:` markets), asked of the server a few at a time and kept
 * for the page's life, a fresh ask after half an hour.
 */
const FRESH_MS = 30 * 60_000;
const AT_ONCE = 4;
const held = new Map<string, { at: number; answer: Promise<number[]> }>();
const waiting: (() => void)[] = [];
let running = 0;

function slot(): Promise<void> {
  if (running < AT_ONCE) {
    running++;
    return Promise.resolve();
  }
  return new Promise((ok) => waiting.push(ok));
}
function done(): void {
  const next = waiting.shift();
  if (next) next();
  else running--;
}

/** The last 23 daily closes of an `index:` market, oldest first; none for any other. */
export function sparkOf(market: string): Promise<number[]> {
  if (!market.startsWith('index:') || market.includes('/')) return Promise.resolve([]);
  const kept = held.get(market);
  if (kept && Date.now() - kept.at < FRESH_MS) return kept.answer;
  const answer = slot().then(async () => {
    try {
      const res = await fetch(`/api/index/candles?symbol=${market.slice(6)}&interval=1d&limit=23`);
      const rows = (await res.json()) as number[][] | { error?: string };
      return Array.isArray(rows) ? rows.map((r) => r[4]!) : [];
    } catch {
      return [];
    } finally {
      done();
    }
  });
  held.set(market, { at: Date.now(), answer });
  return answer;
}

/** A line of closes as an SVG path across `w`×`h`. */
export function sparkPath(xs: number[], w: number, h: number): string {
  if (xs.length < 2) return '';
  const [lo, hi] = [Math.min(...xs), Math.max(...xs)];
  const y = (v: number) => (hi === lo ? h / 2 : h - ((v - lo) / (hi - lo)) * (h - 2) - 1);
  return xs.map((v, i) => `${i ? 'L' : 'M'}${((i / (xs.length - 1)) * w).toFixed(1)},${y(v).toFixed(1)}`).join(' ');
}
