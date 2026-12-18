/** A market is `venue:SYMBOL` — the same spelling the server, the data
 *  directory and the drawings table use. BTCUSDT exists on many venues at many
 *  prices, so the venue is part of the identity. The symbol is this app's
 *  spelling; where an exchange names the market otherwise (`BTC-USDT-SWAP`,
 *  `BTC/USD`, a Lighter market number) the catalogue carries that name. */
export type Venue =
  | 'binance-spot'
  | 'binance-perp'
  | 'bybit-spot'
  | 'bybit-perp'
  | 'okx-spot'
  | 'okx-perp'
  | 'bitget-spot'
  | 'bitget-perp'
  | 'hyperliquid-perp'
  | 'kraken-spot'
  | 'kraken-perp'
  | 'lighter-perp'
  | 'gate-spot'
  | 'gate-perp'
  | 'aster-spot'
  | 'aster-perp'
  | 'htx-spot'
  | 'htx-perp'
  | 'bitfinex-spot'
  | 'bitfinex-perp'
  | 'deribit-perp'
  | 'coinbase-spot'
  | 'bitstamp-spot'
  | 'bitstamp-perp'
  | 'bingx-spot'
  | 'bingx-perp'
  | 'blofin-perp'
  | 'bitunix-perp'
  | 'upbit-spot'
  | 'bithumb-spot'
  | 'kucoin-spot'
  | 'kucoin-perp'
  | 'cryptocom-spot'
  | 'cryptocom-perp'
  | 'hashkey-spot'
  | 'hashkey-perp'
  | 'mexc-perp'
  | 'woofi-perp'
  | 'nado-perp'
  | 'poloniex-spot'
  | 'poloniex-perp'
  /** Series the Stonky server works out: the crypto market cap and its parts, the VIX. */
  | 'index';

export const VENUES = [...['binance', 'bybit', 'okx', 'bitget', 'kraken', 'gate', 'aster', 'htx', 'bitfinex', 'bitstamp', 'bingx'].flatMap((e) => [`${e}-spot`, `${e}-perp`]), 'hyperliquid-perp', 'lighter-perp', 'deribit-perp', 'blofin-perp', 'bitunix-perp', 'coinbase-spot', ...['kucoin', 'cryptocom', 'hashkey', 'poloniex'].flatMap((e) => [`${e}-spot`, `${e}-perp`]), 'upbit-spot', 'bithumb-spot', 'mexc-perp', 'woofi-perp', 'nado-perp', 'index'] as readonly Venue[];

const EXCHANGE_NAME: Record<string, string> = { binance: 'Binance', bybit: 'Bybit', okx: 'OKX', bitget: 'Bitget', hyperliquid: 'Hyperliquid', kraken: 'Kraken', lighter: 'Lighter', gate: 'Gate', aster: 'Aster', htx: 'HTX', bitfinex: 'Bitfinex', deribit: 'Deribit', coinbase: 'Coinbase', bitstamp: 'Bitstamp', bingx: 'BingX', blofin: 'BloFin', bitunix: 'Bitunix', upbit: 'Upbit', bithumb: 'Bithumb', kucoin: 'KuCoin', cryptocom: 'Crypto.com', hashkey: 'HashKey', mexc: 'MEXC', woofi: 'WOOFi Pro', nado: 'Nado', poloniex: 'Poloniex', index: 'Index' };

export interface MarketRef {
  venue: Venue;
  symbol: string;
}

const MARKET = /^([a-z]+(?:-(?:spot|perp))?):([A-Z0-9_]+)$/;
const KNOWN = new Set<string>(VENUES);

export function parseMarket(ref: string): MarketRef | null {
  const m = MARKET.exec(ref);
  return m && KNOWN.has(m[1]!) ? { venue: m[1] as Venue, symbol: m[2]! } : null;
}

/** The market-cap indices count in billions of dollars: their prices read `1.75T`, `761.80B`. */
export const inBillions = (market: string): boolean => /^index:(TOTAL|TOTAL2|TOTAL3|TOTALES|OTHERS)$/.test(market);

export const isMarket = (v: unknown): v is string => typeof v === 'string' && parseMarket(v) !== null;

/**
 * One market priced in another — `bybit-perp:XPLUSDT/binance-spot:BTCUSDT`,
 * or written `BYBIT:XPLUSDT.P/BINANCE:BTCUSDT` — drawn as the first's
 * candles divided by the second's. Its two markets, or null for anything else.
 */
export function ratioLegs(ref: string): [string, string] | null {
  const at = ref.indexOf('/');
  if (at < 0) return null;
  const [a, b] = [ref.slice(0, at), ref.slice(at + 1)];
  return a !== b && parseMarket(a) && parseMarket(b) ? [a, b] : null;
}

export const isRatio = (ref: string): boolean => ratioLegs(ref) !== null;

/** What a chart may show: one market, or one priced in another. */
export const isChartMarket = (v: unknown): v is string => typeof v === 'string' && (parseMarket(v) !== null || ratioLegs(v) !== null);

export const ratioOf = (a: string, b: string): string => `${a}/${b}`;

/** Each Indian stock's own ticker by its symbol here (`M_M_NS` is M&M, `VEEFIN_BO` VEEFIN): the catalogue's, as read. */
const NSE_TICKERS = new Map<string, string>();
export function noteTicker(symbol: string, ticker: string): void {
  NSE_TICKERS.set(symbol, ticker);
}

export function symbolOf(ref: string): string {
  const legs = ratioLegs(ref);
  if (legs) return `${symbolOf(legs[0])}/${symbolOf(legs[1])}`;
  const m = parseMarket(ref);
  if (!m) return ref;
  // A sector's or theme's index by its name: `SEC_CAPITAL_GOODS_SX` is CAPITAL GOODS.
  if (m.venue === 'index' && m.symbol.endsWith('_SX')) return m.symbol.replace(/^(SEC|TH|IND)_/, '').slice(0, -3).replace(/_/g, ' ');
  // An NSE index by its name: `NIFTY_50_NSEI` is NIFTY 50.
  if (m.venue === 'index' && m.symbol.endsWith('_NSEI')) return m.symbol.slice(0, -5).replace(/_/g, ' ');
  // A BSE index future the same way: `SENSEX_FUT_BSEI` is SENSEX FUT.
  if (m.venue === 'index' && m.symbol.endsWith('_BSEI')) return m.symbol.slice(0, -5).replace(/_/g, ' ');
  // An NSE stock by its ticker alone: `WELSPUNLIV_NS` is WELSPUNLIV, `M_M_NS` M&M once the
  // catalogue is read (a dash till then, the commoner of the two a symbol here stands for).
  if (m.venue === 'index' && (m.symbol.endsWith('_NS') || m.symbol.endsWith('_BO'))) return NSE_TICKERS.get(m.symbol) ?? m.symbol.slice(0, -3).replace(/_/g, '-');
  // An index is named with its dot: `BTC_D` is BTC.D.
  return m.venue === 'index' ? m.symbol.replace(/_/g, '.') : m.symbol;
}

/** A sector's or theme's equal-weight index (bins/server bhavcopy.rs `group_symbol`): `SEC_CAPITAL_GOODS_SX`. */
export const groupIndexOf = (kind: 'sector' | 'theme' | 'industry', name: string): string =>
  `index:${kind === 'sector' ? 'SEC' : kind === 'industry' ? 'IND' : 'TH'}_${name
    .toUpperCase()
    .replace(/[^A-Z0-9]+/g, '_')
    .replace(/^_|_$/g, '')}_SX`;

/** Whether a market is a sector's or theme's index. */
export const isGroupIndex = (ref: string): boolean => /^index:(SEC|TH|IND)_[A-Z0-9_]+_SX$/.test(ref);

/** An Indian stock's exchange, `NSE` or `BSE`, from its symbol (`index:RELIANCE_NS`); null for anything else. */
export function stockExchange(ref: string): 'NSE' | 'BSE' | null {
  const m = parseMarket(ref);
  if (m?.venue !== 'index') return null;
  return m.symbol.endsWith('_NS') ? 'NSE' : m.symbol.endsWith('_BO') ? 'BSE' : null;
}

/** NSE's open, 09:15 IST, as ms after UTC midnight (03:45 UTC). */
export const NSE_SESSION_ANCHOR = 13_500_000;
/** How long NSE's session runs from it: to 15:30 IST. */
export const NSE_SESSION_LENGTH = 22_500_000;

/**
 * Where a market's intraday bars start counting, as ms after UTC midnight, for the
 * engine's `bar_start` and `fold_candles`: an NSE or BSE stock or an NSE index
 * (`index:` and `_NS`, `_BO` or `_NSEI`) opens its 30m and hourly bars at 09:15 IST;
 * anything else, 0, the epoch's hours. A ratio of two Indian markets is one.
 */
export function sessionAnchor(ref: string): number {
  const legs = ratioLegs(ref);
  if (legs) return legs.every((leg) => sessionAnchor(leg) === NSE_SESSION_ANCHOR) ? NSE_SESSION_ANCHOR : 0;
  const m = parseMarket(ref);
  return m?.venue === 'index' && (stockExchange(ref) !== null || m.symbol.endsWith('_NSEI') || isBseIndex(ref)) ? NSE_SESSION_ANCHOR : 0;
}

/** An Indian index future (the front contract, rolled by the server): `index:NIFTY_FUT_NSEI`, `index:SENSEX_FUT_BSEI`. It trades, so it has volume and a book, unlike its index. */
export const isIndexFuture = (ref: string): boolean => /^index:[A-Z0-9_]+_FUT_(NSEI|BSEI)$/.test(ref);

/**
 * Where a market's order book comes from, for the heatmap and the DOM: `nse` the
 * server's (Dhan's depth: NSE stocks and NIFTY / BANK NIFTY futures), `bse` none to
 * draw (a BSE stock or a SENSEX / BANKEX future: Dhan streams no BSE depth), `index`
 * none at all (nothing trades on an index: NIFTY 50, SENSEX, a sector's, BTC.D), and
 * null for a coin's market, whose exchanges stream their own.
 */
export type BookSource = 'nse' | 'bse' | 'index' | null;
export function bookSource(market: string): BookSource {
  if (/^index:([A-Z0-9_]+_NS|[A-Z0-9_]+_FUT_NSEI)$/.test(market)) return 'nse';
  if (/^index:([A-Z0-9_]+_BO|[A-Z0-9_]+_FUT_BSEI)$/.test(market)) return 'bse';
  return market.startsWith('index:') ? 'index' : null;
}

/** BSE's indices and index futures the broker streams: `index:SENSEX`, `index:BANKEX`, `index:SENSEX_FUT_BSEI`. */
export const isBseIndex = (ref: string): boolean => /^index:(SENSEX|BANKEX|[A-Z0-9_]+_BSEI)$/.test(ref);

export function venueLabel(ref: string): string {
  const legs = ratioLegs(ref);
  if (legs) return `${venueLabel(legs[0])} / ${venueLabel(legs[1])}`;
  const stock = stockExchange(ref);
  if (stock) return stock;
  if (/^index:[A-Z0-9_]+_NSEI$/.test(ref)) return 'NSE';
  if (/^index:SEC_[A-Z0-9_]+_SX$/.test(ref)) return 'Sector';
  if (/^index:TH_[A-Z0-9_]+_SX$/.test(ref)) return 'Theme';
  if (/^index:IND_[A-Z0-9_]+_SX$/.test(ref)) return 'Industry';
  if (isBseIndex(ref)) return 'BSE';
  const m = parseMarket(ref);
  // `Binance` for spot, `Binance Perp` for the perpetuals.
  return m ? EXCHANGE_NAME[m.venue.split('-')[0]!] + (m.venue.endsWith('perp') ? ' Perp' : '') : '';
}

export const isPerp = (ref: string): boolean => parseMarket(ref)?.venue.endsWith('perp') ?? false;

export const DEFAULT_MARKET = 'binance-perp:BTCUSDT';

/** A testnet market of an exchange the order system trades (`hyperliquid-perp:BTCUSD_TESTNET`):
 *  its native name is `testnet:BTC`, so a loader that knows no testnet asks the mainnet for a
 *  name it has not and shows nothing, never mainnet prices on a testnet chart. */
export const isTestnetMarket = (ref: string): boolean => ref.endsWith('_TESTNET');
/** The exchange's own name on its testnet, or null for a mainnet name. */
export const testnetName = (native: string): string | null => (native.startsWith('testnet:') ? native.slice(8) : null);
