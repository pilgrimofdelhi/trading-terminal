/**
 * The info box's "Exp. move" row (lib/info-fields): a stock's volatility
 * forecast (bins/server vol.rs, `GET /api/vol?market=`, the server owner's),
 * read by components/StockInfoBox alone. Apart from lib/vol, the ticket's, on
 * purpose: shared, the two would make a chunk of their own, and the page's
 * script would carry its name.
 */
import type { Fact } from './stock-info';
import type { VolRow } from './vol';

const held = new Map<string, { at: number; answer: Promise<VolRow | null> }>();

/** A stock's forecast, read at most every ten minutes; `null` for none (signed out, not the owner, no history). */
export function volRowOf(market: string, headers: Record<string, string>): Promise<VolRow | null> {
  const got = held.get(market);
  if (got && Date.now() - got.at < 600_000) return got.answer;
  const answer = fetch(`/api/vol?market=${encodeURIComponent(market)}`, { headers })
    .then(async (res) => {
      const r = res.ok ? ((await res.json()) as VolRow) : null;
      return r && r.sigma1 > 0 && r.band > 0 ? r : null;
    })
    .catch(() => null);
  held.set(market, { at: Date.now(), answer });
  return answer;
}

const pct = (v: number) => `${v >= 10 ? v.toFixed(0) : v.toFixed(1)}%`;
const rs = (v: number) => (v >= 100 ? Math.round(v).toLocaleString('en-IN') : v.toFixed(2));
const LEVEL = { low: 'calmer than usual', normal: 'usual', high: 'jumpier than usual' };

/** The row: `±2.1% · ₹32.32`, what it means on hover. */
export const volFact = (r: VolRow): Fact => ({
  label: 'Exp. move',
  value: `±${pct(r.sigma1)} · ₹${rs(r.band)}`,
  tip: `This stock normally moves about ±${pct(r.sigma1)} (±₹${rs(r.band)}) from the last close in a session, and stays inside that range about 2 days in 3. Volatility is ${LEVEL[r.level]} for this stock now. The forecast is for the next session and updates after each close.`,
});
