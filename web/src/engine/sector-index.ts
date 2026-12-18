/** An Indian stock's own sector's index, for a Frost Script's `close("sector")` (engine/others). */
import { groupIndexOf, ratioLegs, stockExchange } from '../lib/markets';

/** Each exchange's sectors and the stocks in them (bins/server `/api/sectors`), read once a worker. */
const sectors = new Map<string, Promise<{ kind: string; name: string; markets: string[] }[]>>();

/** The index of the sector an Indian stock is in (`index:SEC_…_SX`); null for anything else or a stock in none. */
export async function sectorIndexOf(chart: string, get: typeof fetch = (input, init) => fetch(input, init)): Promise<string | null> {
  const stock = ratioLegs(chart)?.[0] ?? chart;
  const exchange = stockExchange(stock)?.toLowerCase();
  if (!exchange) return null;
  let groups = sectors.get(exchange);
  if (!groups) {
    groups = get(`/api/sectors?exchange=${exchange}`)
      .then(async (res) => (res.ok ? (((await res.json()) as { groups?: { kind: string; name: string; markets: string[] }[] }).groups ?? []) : []))
      .catch(() => []);
    sectors.set(exchange, groups);
    // Out of reach: asked again by the next chart that wants it.
    void groups.then((g) => g.length === 0 && sectors.delete(exchange));
  }
  const found = (await groups).find((g) => g.kind === 'sector' && g.markets.includes(stock));
  return found ? groupIndexOf('sector', found.name) : null;
}
