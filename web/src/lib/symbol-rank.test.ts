/// <reference lib="deno.ns" />
/**
 * The symbol picker's order, on a few markets made up for it.
 *
 * Run with `deno task test`; tsc skips this file (see tsconfig exclude).
 */
import { assertEquals } from 'jsr:@std/assert@1';
import type { Product } from './api.ts';
import { popularity, rank } from './symbol-rank.ts';

const market = (venue: string, symbol: string, base: string, quote: string, volume: number | null, change: number | null = 0): Product => ({
  market: `${venue}:${symbol}`,
  venue,
  symbol,
  base,
  quote,
  kind: venue.endsWith('perp') ? 'perp' : 'spot',
  priceDecimals: 2,
  quoteVolume24h: volume,
  lastPrice: 1,
  changePct: change,
});

const LIST: Product[] = [
  market('binance-perp', 'BTCUSDT', 'BTC', 'USDT', 900, 1),
  market('bybit-perp', 'BTCUSDT', 'BTC', 'USDT', 400, 1.2),
  market('binance-spot', 'BTCIDR', 'BTC', 'IDR', 5_000_000_000, 1),
  market('binance-perp', 'SOLUSDT', 'SOL', 'USDT', 100, 4),
  market('bybit-perp', 'SOLUSDT', 'SOL', 'USDT', 50, 4.5),
  market('binance-perp', 'SONICUSDT', 'SONIC', 'USDT', 120, -3),
  market('binance-perp', '1000SHIBUSDT', '1000SHIB', 'USDT', 30, 9),
  market('bybit-perp', 'SHIB1000USDT', 'SHIB1000', 'USDT', 20, 8),
  // A stock token: Bitget reports the stock's own turnover, which the server drops.
  market('bitget-spot', 'RSPYUSDT', 'RSPY', 'USDT', null, 0.7),
  // A stablecoin against another: billions a day, and nothing to chart.
  market('binance-spot', 'USDCUSDT', 'USDC', 'USDT', 5000, 0.01),
];
const VOLUMES = new Map(LIST.map((p) => [p.market, p.quoteVolume24h]));
// Movers need a million a day: these are scaled up for that test alone.
const BIG = LIST.map((p) => ({ ...p, quoteVolume24h: p.quoteVolume24h === null ? null : p.quoteVolume24h * 1_000_000 }));
const markets = (list: Product[]) => list.map((p) => p.market);

Deno.test('a coin is traded as the sum of its dollar markets, under every name', () => {
  const pop = popularity(LIST);
  assertEquals(pop.get('BTC'), 1300, 'BTC/IDR is counted in rupiah, not dollars');
  assertEquals(pop.get('SHIB'), 50, "Binance's 1000SHIB and Bybit's SHIB1000 are one coin");
  assertEquals(pop.has('RSPY'), false, 'no turnover of its own');
});

Deno.test('with nothing typed, each coin shows once, the most traded first', () => {
  const rows = rank(LIST, '', 'all', null, 'popular', popularity(LIST));
  assertEquals(markets(rows), ['binance-perp:BTCUSDT', 'binance-perp:SOLUSDT', 'binance-perp:SONICUSDT', 'binance-perp:1000SHIBUSDT', 'bitget-spot:RSPYUSDT']);
  assertEquals(markets(rank(LIST, 'USDC', 'all', null, 'popular', popularity(LIST))), ['binance-spot:USDCUSDT'], 'a stablecoin is found when typed');
});

Deno.test('a prefix puts the more traded coin first, then its busiest market', () => {
  const rows = rank(LIST, 'SO', 'all', null, 'popular', popularity(LIST));
  // SONIC's one market outdoes either of SOL's, but SOL trades more in all.
  assertEquals(markets(rows), ['binance-perp:SOLUSDT', 'bybit-perp:SOLUSDT', 'binance-perp:SONICUSDT']);
});

Deno.test('a coin asked for by name lists every market it has', () => {
  const rows = rank(LIST, 'BTC', 'all', null, 'popular', popularity(LIST));
  assertEquals(markets(rows), ['binance-perp:BTCUSDT', 'bybit-perp:BTCUSDT', 'binance-spot:BTCIDR']);
  assertEquals(VOLUMES.get(rows[0]!.market), 900);
});

Deno.test("the day's movers: dollar markets of a million or more, one per coin", () => {
  const up = rank(BIG, '', 'all', null, 'gainers', popularity(BIG));
  // SHIB at +9% on its busiest market; RSPY has no turnover to count; BTC/IDR is no dollar market.
  assertEquals(markets(up), ['binance-perp:1000SHIBUSDT', 'binance-perp:SOLUSDT', 'binance-perp:BTCUSDT', 'binance-perp:SONICUSDT']);
  const down = rank(BIG, '', 'all', null, 'losers', popularity(BIG));
  assertEquals(down[0]!.market, 'binance-perp:SONICUSDT');
  const quiet = rank(LIST, '', 'all', null, 'gainers', popularity(LIST));
  assertEquals(quiet, [], 'nothing here turns over a million');
});

Deno.test('indices and index perpetuals are found under their common names', () => {
  const list: Product[] = [
    ...LIST,
    { ...market('binance-perp', 'SPXUSDT', 'SPX', 'USDT', 80), name: undefined },
    { ...market('hyperliquid-perp', 'SP500USD', 'SP500', 'USD', 60), name: 'S&P 500 · trade.xyz' },
    { ...market('hyperliquid-perp', 'XYZ100USD', 'XYZ100', 'USD', 70), name: 'Nasdaq-100 · trade.xyz' },
    { ...market('index', 'BTC_D', 'BTC_D', '%', null), kind: 'index' },
    { ...market('index', 'TOTAL2', 'TOTAL2', 'USD', null), kind: 'index' },
  ];
  const first = (q: string) => rank(list, q, 'all', null, 'popular', popularity(list), ['index'])[0]?.market;
  assertEquals(first('NASDAQ'), 'hyperliquid-perp:XYZ100USD');
  assertEquals(first('BTC.D'), 'index:BTC_D', 'a dot spelled as traders write it');
  assertEquals(first('CRYPTOCAP:TOTAL2'), 'index:TOTAL2', 'a common prefix names no exchange');
  const spx = rank(list, 'SPX', 'all', null, 'popular', popularity(list)).map((p) => p.market);
  assertEquals(spx.slice(0, 2), ['binance-perp:SPXUSDT', 'hyperliquid-perp:SP500USD'], 'the coin spelled so first, then the index');
  assertEquals(rank(list, '', 'all', 'index', 'popular', popularity(list)).length, 2, 'the Index exchange lists them all');
});

Deno.test('a group keeps its own markets, and a currency pair is no stablecoin there', () => {
  const tag = (p: Product, c: Product['class']): Product => ({ ...p, class: c });
  const list = [
    market('binance-perp', 'BTCUSDT', 'BTC', 'USDT', 900),
    tag(market('binance-perp', 'XAUUSDT', 'XAU', 'USDT', 500), 'commodity'),
    tag(market('kraken-spot', 'EURUSD', 'EUR', 'USD', 300), 'forex'),
    tag(market('kraken-spot', 'EURGBP', 'EUR', 'GBP', 100), 'forex'),
    market('binance-spot', 'USDCUSDT', 'USDC', 'USDT', 9000),
  ];
  const symbols = (c: Parameters<typeof rank>[7]) => rank(list, '', 'all', null, 'popular', popularity(list), [], c).map((p) => p.symbol);
  assertEquals(symbols('crypto'), ['BTCUSDT']);
  assertEquals(symbols('commodity'), ['XAUUSDT']);
  assertEquals(symbols('forex').sort(), ['EURGBP', 'EURUSD']);
  assertEquals(symbols('all').includes('USDCUSDT'), false);
});

Deno.test('every match is returned, not the first hundred', () => {
  const many = Array.from({ length: 250 }, (_, i) => market('binance-perp', `C${i}USDT`, `C${i}`, 'USDT', 1000 - i));
  assertEquals(rank(many, '', 'all', null, 'popular', popularity(many)).length, 250);
  assertEquals(rank(many, 'C', 'all', null, 'popular', popularity(many)).length, 250);
});

Deno.test("a group past the coins lists every exchange's market, a name's together", () => {
  const gold = (venue: string, volume: number): Product => ({ ...market(venue, 'XAUUSDT', 'XAU', 'USDT', volume), class: 'commodity' });
  const list = [gold('binance-perp', 500), gold('bybit-perp', 300), { ...market('bybit-perp', 'CLUSDT', 'CL', 'USDT', 100), class: 'commodity' as const }, gold('okx-perp', 200)];
  const got = rank(list, '', 'all', null, 'popular', popularity(list), [], 'commodity').map((p) => p.market);
  assertEquals(got, ['binance-perp:XAUUSDT', 'bybit-perp:XAUUSDT', 'okx-perp:XAUUSDT', 'bybit-perp:CLUSDT']);
  assertEquals(rank(list, '', 'all', null, 'popular', popularity(list), [], 'all').length, 2, 'All keeps one a name');
});

/** India's markets as the server lists them: NSE's indices named as NSE writes them, stocks by ticker. */
const INDIA: Product[] = [
  ...[
    ['NIFTY_50_NSEI', 'Nifty 50'],
    ['NIFTY_BANK_NSEI', 'Nifty Bank'],
    ['NIFTY_FINANCIAL_SERVICES_NSEI', 'Nifty Financial Services'],
    ['NIFTY_MIDCAP_SELECT_NSEI', 'Nifty Midcap Select'],
    ['NIFTY_NEXT_50_NSEI', 'Nifty Next 50'],
    ['NIFTY_IT_NSEI', 'Nifty IT'],
    ['NIFTY_AUTO_NSEI', 'Nifty Auto'],
    ['NIFTY_PHARMA_NSEI', 'Nifty Pharma'],
    ['NIFTY_MIDCAP_100_NSEI', 'Nifty Midcap 100'],
    ['NIFTY_SMALLCAP_100_NSEI', 'Nifty Smallcap 100'],
    ['INDIA_VIX_NSEI', 'India VIX'],
  ].map(([symbol, base]): Product => ({ ...market('index', symbol, base, 'INR', null), kind: 'index', class: 'index' })),
  { ...market('index', 'SENSEX', 'SENSEX', 'INR', null), kind: 'index', class: 'index' },
  { ...market('index', 'VIX', 'VIX', '', null), kind: 'index', class: 'index' },
  ...[
    ['NIFTYBEES_NS', 'NIFTYBEES', 'etf'],
    ['BANKBEES_NS', 'BANKBEES', 'etf'],
    ['BAJAJ_AUTO_NS', 'BAJAJ-AUTO', 'stock'],
    ['M_M_NS', 'M&M', 'stock'],
    ['MMTC_NS', 'MMTC', 'stock'],
  ].map(([symbol, base, c]): Product => ({ ...market('index', symbol, base, 'INR', null), kind: 'index', class: c as Product['class'] })),
  market('binance-perp', 'MMTUSDT', 'MMT', 'USDT', 900),
];
const first = (q: string) => rank(INDIA, q, 'all', null, 'popular', popularity(INDIA))[0]?.symbol;

Deno.test("India's indices are found by the names traders use, spaces, case and punctuation aside", () => {
  const cases: [string, string][] = [
    ['NIFTY', 'NIFTY_50_NSEI'],
    ['nifty50', 'NIFTY_50_NSEI'],
    ['Nifty 50', 'NIFTY_50_NSEI'],
    ['N50', 'NIFTY_50_NSEI'],
    ['NSE:NIFTY', 'NIFTY_50_NSEI'],
    ['banknifty', 'NIFTY_BANK_NSEI'],
    ['Bank Nifty', 'NIFTY_BANK_NSEI'],
    ['NIFTY BANK', 'NIFTY_BANK_NSEI'],
    ['finnifty', 'NIFTY_FINANCIAL_SERVICES_NSEI'],
    ['NIFTY FIN SERVICE', 'NIFTY_FINANCIAL_SERVICES_NSEI'],
    ['nifty financial services', 'NIFTY_FINANCIAL_SERVICES_NSEI'],
    ['MIDCPNIFTY', 'NIFTY_MIDCAP_SELECT_NSEI'],
    ['nifty midcap select', 'NIFTY_MIDCAP_SELECT_NSEI'],
    ['NIFTYNXT50', 'NIFTY_NEXT_50_NSEI'],
    ['Nifty Next 50', 'NIFTY_NEXT_50_NSEI'],
    ['nifty it', 'NIFTY_IT_NSEI'],
    ['NIFTY AUTO', 'NIFTY_AUTO_NSEI'],
    ['niftypharma', 'NIFTY_PHARMA_NSEI'],
    ['India VIX', 'INDIA_VIX_NSEI'],
    ['SENSEX', 'SENSEX'],
    ['BSE SENSEX', 'SENSEX'],
    ['smallcap 100', 'NIFTY_SMALLCAP_100_NSEI'],
    ['Midcap 100', 'NIFTY_MIDCAP_100_NSEI'],
  ];
  for (const [q, want] of cases) assertEquals(first(q), want, q);
});

Deno.test('a common name puts the index before the funds and stocks spelt like it', () => {
  const nifty = rank(INDIA, 'NIFTY', 'all', null, 'popular', popularity(INDIA)).map((p) => p.symbol);
  assertEquals(nifty[0], 'NIFTY_50_NSEI');
  assertEquals(nifty.indexOf('NIFTYBEES_NS') > nifty.indexOf('NIFTY_BANK_NSEI'), true, 'the indices before the ETF');
  // Typed in part: the index is found before the word is whole.
  assertEquals(first('BANKNIF'), 'NIFTY_BANK_NSEI');
  assertEquals(first('FINNIF'), 'NIFTY_FINANCIAL_SERVICES_NSEI');
  // VIX is first the Cboe's, typed exactly; India's next.
  const vix = rank(INDIA, 'VIX', 'all', null, 'popular', popularity(INDIA)).map((p) => p.symbol);
  assertEquals(vix.slice(0, 2), ['VIX', 'INDIA_VIX_NSEI']);
});

Deno.test("a stock is found without its ticker's punctuation", () => {
  assertEquals(first('BAJAJAUTO'), 'BAJAJ_AUTO_NS');
  assertEquals(first('bajaj auto'), 'BAJAJ_AUTO_NS');
  assertEquals(first('BAJAJ-AUTO'), 'BAJAJ_AUTO_NS');
  assertEquals(first('MM'), 'M_M_NS', 'before MMTC and the MMT coin');
  assertEquals(first('M&M'), 'M_M_NS');
  // The coins' own order is as before.
  assertEquals(first('MMT'), 'MMTUSDT');
});
