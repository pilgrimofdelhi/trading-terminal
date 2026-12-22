/**
 * Exchanges and their marks. Those `live` can be charted — they have venues,
 * streams and history loaders.
 * Marks are the official ones, on a black disc, from rsalianto's exchange icons.
 */
import { createSignal, Show, type Component, type JSX } from 'solid-js';
import { Dynamic, For } from 'solid-js/web';
import type { ExchangeMark } from './exchange-marks';
import { isIndexFuture, parseMarket, ratioLegs, stockExchange, venueLabel, type Venue } from './markets';

export type ExchangeId = 'binance' | 'bybit' | 'okx' | 'bitget' | 'hyperliquid' | 'kraken' | 'lighter' | 'index' | 'gate' | 'htx' | 'bitfinex' | 'aster' | 'deribit' | 'coinbase' | 'bitstamp' | 'bingx' | 'blofin' | 'bitunix' | 'upbit' | 'bithumb' | 'kucoin' | 'cryptocom' | 'hashkey' | 'mexc' | 'woofi' | 'nado' | 'poloniex';

interface LogoProps {
  size?: number;
}

export interface ExchangeDef {
  id: ExchangeId;
  name: string;
  /** Venues this app can chart, stream and store. */
  live: boolean;
  Logo: Component<LogoProps>;
}

function Mark(props: LogoProps & { viewBox: string; children: JSX.Element }) {
  const size = () => props.size ?? 14;
  return (
    <svg class="xlogo" width={size()} height={size()} viewBox={props.viewBox} aria-hidden="true">
      {props.children}
    </svg>
  );
}

/** A mark whose paths the chart engine draws too — one source of artwork. */
function Paths(props: LogoProps & { mark: ExchangeMark }) {
  return (
    <Mark size={props.size} viewBox={`0 0 ${props.mark.box} ${props.mark.box}`}>
      <For each={props.mark.paths}>{(path) => <path d={path.d} fill={path.fill} transform={path.t ? `translate(${path.t[0]} ${path.t[1]}) scale(${path.t[2]})` : undefined} />}</For>
    </Mark>
  );
}

/** The marks' artwork, read just after the page is up rather than with it: a mark keeps its place empty until then. */
const [marks, setMarks] = createSignal<Record<ExchangeId, ExchangeMark>>();
export const loadMarks = () =>
  import('./exchange-marks').then((m) => {
    setMarks(() => m.MARKS);
    return m;
  });

/** Every mark is path data the engine draws too — one source of artwork. */
const logo = (id: ExchangeId): Component<LogoProps> => (p) => (
  <Show when={marks()} fallback={<Mark size={p.size} viewBox="0 0 1 1" children={null} />}>
    {(all) => <Paths size={p.size} mark={all()[id]} />}
  </Show>
);

/** In the order the exchange lists show them: Index, Stonky's own, last. */
export const EXCHANGES: Record<ExchangeId, ExchangeDef> = {
  binance: { id: 'binance', name: 'Binance', live: true, Logo: logo('binance') },
  bybit: { id: 'bybit', name: 'Bybit', live: true, Logo: logo('bybit') },
  okx: { id: 'okx', name: 'OKX', live: true, Logo: logo('okx') },
  bitget: { id: 'bitget', name: 'Bitget', live: true, Logo: logo('bitget') },
  hyperliquid: { id: 'hyperliquid', name: 'Hyperliquid', live: true, Logo: logo('hyperliquid') },
  gate: { id: 'gate', name: 'Gate', live: true, Logo: logo('gate') },
  lighter: { id: 'lighter', name: 'Lighter', live: true, Logo: logo('lighter') },
  bingx: { id: 'bingx', name: 'BingX', live: true, Logo: logo('bingx') },
  kraken: { id: 'kraken', name: 'Kraken', live: true, Logo: logo('kraken') },
  htx: { id: 'htx', name: 'HTX', live: true, Logo: logo('htx') },
  bitfinex: { id: 'bitfinex', name: 'Bitfinex', live: true, Logo: logo('bitfinex') },
  aster: { id: 'aster', name: 'Aster', live: true, Logo: logo('aster') },
  deribit: { id: 'deribit', name: 'Deribit', live: true, Logo: logo('deribit') },
  coinbase: { id: 'coinbase', name: 'Coinbase', live: true, Logo: logo('coinbase') },
  bitstamp: { id: 'bitstamp', name: 'Bitstamp', live: true, Logo: logo('bitstamp') },
  blofin: { id: 'blofin', name: 'BloFin', live: true, Logo: logo('blofin') },
  bitunix: { id: 'bitunix', name: 'Bitunix', live: true, Logo: logo('bitunix') },
  upbit: { id: 'upbit', name: 'Upbit', live: true, Logo: logo('upbit') },
  bithumb: { id: 'bithumb', name: 'Bithumb', live: true, Logo: logo('bithumb') },
  kucoin: { id: 'kucoin', name: 'KuCoin', live: true, Logo: logo('kucoin') },
  cryptocom: { id: 'cryptocom', name: 'Crypto.com', live: true, Logo: logo('cryptocom') },
  hashkey: { id: 'hashkey', name: 'HashKey', live: true, Logo: logo('hashkey') },
  mexc: { id: 'mexc', name: 'MEXC', live: true, Logo: logo('mexc') },
  woofi: { id: 'woofi', name: 'WOOFi Pro', live: true, Logo: logo('woofi') },
  nado: { id: 'nado', name: 'Nado', live: true, Logo: logo('nado') },
  poloniex: { id: 'poloniex', name: 'Poloniex', live: true, Logo: logo('poloniex') },
  index: { id: 'index', name: 'Index', live: true, Logo: logo('index') },
};

export const ALL_EXCHANGES: readonly ExchangeDef[] = Object.values(EXCHANGES);
export const LIVE_EXCHANGES: readonly ExchangeDef[] = ALL_EXCHANGES.filter((e) => e.live);

export const exchangeOfVenue = (venue: Venue | string): ExchangeDef => EXCHANGES[venue.split('-')[0] as ExchangeId] ?? EXCHANGES.binance;

export function ExchangeLogo(props: { exchange: ExchangeDef; size?: number }) {
  return <Dynamic component={props.exchange.Logo} size={props.size} />;
}

/** PERP, SPOT, EQ (an Indian stock), FUT (an Indian index future) or INDEX: what a market is, as its row says it. */
export const kindLabel = (market: string): string => {
  const venue = parseMarket(market)?.venue;
  if (/^index:SEC_.*_SX$/.test(market)) return 'SECTOR';
  if (/^index:TH_.*_SX$/.test(market)) return 'THEME';
  if (/^index:IND_.*_SX$/.test(market)) return 'INDUSTRY';
  if (isIndexFuture(market)) return 'FUT';
  return stockExchange(market) ? 'EQ' : venue === 'index' ? 'INDEX' : venue?.endsWith('perp') ? 'PERP' : 'SPOT';
};

/**
 * An Indian stock's own logo, where Stonky has one (web/logos.ts copies them from
 * assets/company-logos/NSE): `index:M_M_NS` is /logos/nse/M_M.svg. A BSE stock's
 * ticker is mostly NSE's, so it looks there too.
 */
export function stockLogoUrl(market: string): string | null {
  if (!stockExchange(market)) return null;
  return `/logos/nse/${parseMarket(market)!.symbol.slice(0, -3)}.svg`;
}

/** Logos that would not load, so each is asked for once. */
const missingLogos = new Set<string>();

/** A market's mark: an Indian stock's company logo where there is one, else its exchange's. */
/** An Indian index (NSE's, the Sensex, a sector's or theme's): shown with India's flag. */
export const isIndianIndex = (market: string): boolean => /^index:([A-Z0-9_]+_NSEI|[A-Z0-9_]+_BSEI|SENSEX|BANKEX|(SEC|TH|IND)_[A-Z0-9_]+_SX)$/.test(market);

/** India's flag, drawn: saffron, white with the navy wheel, green. */
export function IndiaFlag(props: { size?: number }) {
  const s = () => props.size ?? 14;
  return (
    <svg class="xlogo flag-in" width={s()} height={s()} viewBox="0 0 14 14" aria-hidden="true">
      <rect x="0" y="2.5" width="14" height="3" fill="#FF9933" />
      <rect x="0" y="5.5" width="14" height="3" fill="#FFFFFF" />
      <rect x="0" y="8.5" width="14" height="3" fill="#138808" />
      <circle cx="7" cy="7" r="1.2" fill="none" stroke="#000080" stroke-width="0.5" />
    </svg>
  );
}

export function MarketLogo(props: { market: string; size?: number }) {
  if (isIndianIndex(props.market)) return <IndiaFlag size={props.size} />;
  const [broken, setBroken] = createSignal(0);
  const url = () => {
    broken();
    const u = stockLogoUrl(props.market);
    return u && !missingLogos.has(u) ? u : null;
  };
  return (
    <Show when={url()} fallback={<ExchangeLogo exchange={exchangeOfVenue(parseMarket(props.market)?.venue ?? 'binance')} size={props.size} />}>
      {(u) => (
        <img
          class="xlogo stock-logo"
          src={u()}
          width={props.size ?? 14}
          height={props.size ?? 14}
          alt=""
          draggable={false}
          onError={() => {
            missingLogos.add(u());
            setBroken((n) => n + 1);
          }}
        />
      )}
    </Show>
  );
}

/** Logo, optionally the exchange's name, and its kind — for a ratio, each
 *  of its markets' logos either side of the stroke. */
export function VenueTag(props: { market: string; name?: boolean; size?: number; /** A stock's logo alone, its words in the tip. */ quiet?: boolean }) {
  const legs = () => ratioLegs(props.market);
  return (
    <Show when={legs()} fallback={<OneVenue market={props.market} name={props.name} size={props.size} quiet={props.quiet} />}>
      {(l) => (
        <span class="venue ratio" data-tip={venueLabel(props.market)}>
          <OneVenue market={l()[0]} size={props.size} quiet={props.quiet} />
          <span class="dim">/</span>
          <OneVenue market={l()[1]} size={props.size} quiet={props.quiet} />
        </span>
      )}
    </Show>
  );
}

function OneVenue(props: { market: string; name?: boolean; size?: number; quiet?: boolean }) {
  const ref = () => parseMarket(props.market);
  const exchange = () => exchangeOfVenue(ref()?.venue ?? 'binance');
  const stock = () => stockExchange(props.market);
  const bare = () => props.quiet && !!stock();
  const tip = () => {
    const r = ref();
    if (!r) return undefined;
    if (stock()) return `${stock()} stock · end-of-day bars from its Bhavcopy`;
    return r.venue === 'index' ? 'Worked out by the Stonky server' : `${exchange().name} ${r.venue.endsWith('perp') ? 'perpetual' : 'spot'}`;
  };
  return (
    <span class="venue" data-tip={tip()}>
      <MarketLogo market={props.market} size={props.size} />
      {props.name && !bare() ? <span class="venue-name">{stock() ?? exchange().name}</span> : null}
      {bare() ? null : <span class="kind">{kindLabel(props.market)}</span>}
    </span>
  );
}
