/** The feeds of lib/live-market, by name: what each address answers, read once for every panel that shows it. */
import type { BreadthDay } from '../panels/BreadthPanel';
import type { Screen } from '../panels/ScreenerPanel';
import type { Health } from './holdings';
import { type Feed, market } from './live-market';
import { parseReport, type Report } from './regime';

export type Exchange = 'nse' | 'bse';

const field = <T>(body: unknown, name: string): T => {
  const v = (body as Record<string, unknown>)[name];
  if (!Array.isArray(v)) throw new Error('the server’s answer was not understood');
  return v as T;
};

export const breadthFeed = (exchange: Exchange): Feed<BreadthDay[]> => market.feed({ url: `/api/breadth?exchange=${exchange}`, exchange, parse: (b) => field<BreadthDay[]>(b, 'days') });

export interface Screens {
  /** The trading day the screens ran on (UTC midnight). */
  asOf: number;
  /** When the server built these screens, epoch ms. */
  builtAt?: number;
  screens: Screen[];
}
export const screensFeed = (exchange: Exchange): Feed<Screens> =>
  market.feed({ url: `/api/screens?exchange=${exchange}`, exchange, parse: (b) => ({ asOf: (b as Screens).asOf, builtAt: (b as Screens).builtAt, screens: field<Screen[]>(b, 'screens') }) });

/** Every stock's health on one exchange, by market (`index:RELIANCE_NS`). */
export const healthFeed = (exchange: Exchange): Feed<Map<string, Health>> =>
  market.feed({ url: `/api/stock-health?exchange=${exchange}`, exchange, parse: (b) => new Map(field<Health[]>(b, 'stocks').map((h) => [h.market, h])) });

export interface Group {
  kind: 'sector' | 'industry' | 'theme';
  name: string;
  sector: string | null;
  markets: string[];
  advancing: number;
  declining: number;
  change: number;
  above50: number | null;
  ret1m: number | null;
  ret3m: number | null;
  vs_nifty3m: number | null;
  rs: number | null;
}
export const sectorsFeed = (): Feed<Group[]> => market.feed({ url: '/api/sectors?exchange=nse', exchange: 'nse', parse: (b) => field<Group[]>(b, 'groups') });

/** The regime as shown: today so far in it while the market is open. What sizes trades is `regimeReport` (lib/regime), the last close's. */
export const regimeFeed = (): Feed<Report> =>
  market.feed({
    url: '/api/regime',
    exchange: 'nse',
    own: true,
    parse: (b) => {
      const r = parseReport(b);
      if (!r) throw new Error('the server’s answer was not a regime report');
      return r;
    },
  });
