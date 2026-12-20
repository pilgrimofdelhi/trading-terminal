/**
 * The other markets a chart's Frost Scripts read — `cvd("bybit-perp")` and the
 * like — loaded the first time a script asks for one: found in the catalogue
 * (lib/other-markets), its history read as any chart's is and folded to the
 * chart's bars, its forming bar streamed. A script is given each market's bars
 * at the chart's times, NaN where that market had none; one the exchange does
 * not list stays NaN throughout, and draws nothing.
 */
import { fold_candles, timeframe_info } from '../wasm/pkg/tradoor_wasm.js';
import { listing } from '../lib/catalog-wire';
import { parseMarket, ratioLegs, sessionAnchor, stockExchange } from '../lib/markets';
import { sectorIndexOf } from './sector-index';
import { nativeOf } from '../lib/native';
import { resolveOther } from '../lib/other-markets';
import { serve, servedCoin } from './served';
import { deliveryOf, DELIVERY } from './delivery';
import { emptyCols, openSeries, type CandleSeries, type Cols, type Series } from './history';
import { lacksUtcOf, marketInterval } from './intervals';
import type { OtherBars } from './formula';
import type { KlineMsg, StreamHub } from './streams';

/** What the chart's worker lends. */
export interface OtherHost {
  hub: StreamHub;
  base: string;
  interval: string;
  /** A chart bar's length, in ms. */
  barMs: number;
  /** The stream the chart's forming bar is built from, and whether its bar groups several. */
  live: string;
  group: number;
  /** A series' bars folded to the chart's. */
  fold(c: Cols): Cols;
  /** Base bars a series needs for this many of the chart's. */
  need(series: CandleSeries, bars: number): number;
  /** Shorter klines combined into the chart's forming bar. */
  combiner(history: Cols): (k: KlineMsg) => KlineMsg | null;
  /** A market's bars came in or moved: run the scripts again when they can afford it. */
  due(): void;
  /** The open time of the first bar in view: `close("visible")`, for a line from 0% there. */
  visible(): number;
}

/** A script's name for an index as the chart names it: `index:NIFTY_50_NSEI`. */
const INDEX = /^index:[A-Z0-9_]{1,64}$/;


interface Held {
  series?: Series;
  cols: Cols;
  /** Streamed bars newer than the history, by open time. */
  live: Map<number, KlineMsg>;
  /** Chart bars its history was asked to cover. */
  asked: number;
  off: (() => void)[];
  /** What the server records, in place of a market: see served.ts and delivery.ts. */
  served?: { columns(time: Float64Array, out: Float64Array, at: number): void; stop(): void } | null;
}


export class OtherMarkets {
  /** By the name the script gives. */
  readonly held = new Map<string, Held>();

  constructor(
    private readonly chart: string,
    private readonly host: OtherHost,
  ) {}

  /** Markets scripts asked for, each loaded deep enough for `bars` of the chart's. */
  want(names: Iterable<string>, bars: number): void {
    for (const name of names) {
      if (this.held.has(name)) continue;
      const h: Held = { cols: emptyCols(), live: new Map(), asked: bars, off: [] };
      this.held.set(name, h);
      void this.load(name, h).catch(() => undefined);
    }
  }

  /** Only these are still read: the rest let go. */
  keep(names: ReadonlySet<string>): void {
    for (const [name, h] of this.held) {
      if (names.has(name)) continue;
      for (const off of h.off) off();
      this.held.delete(name);
    }
  }

  /** Every market held, its bars at `time`: six columns each, NaN where it had no bar. */
  columns(time: Float64Array): OtherBars {
    const n = time.length;
    const cols = new Float64Array(this.held.size * 6 * n).fill(Number.NaN);
    let at = 0;
    for (const h of this.held.values()) {
      if (h.served !== undefined) {
        h.served?.columns(time, cols, at);
        at += 6 * n;
        continue;
      }
      // The chart widened: so does the history behind it.
      if (h.series && n > h.asked) void h.series.ensure(this.host.need(h.series, (h.asked = n))).catch(() => undefined);
      const c = h.cols;
      // Folded bars always carry their buyers, -1 where unknown.
      const from = [c.open, c.high, c.low, c.close, c.volume, c.buy];
      for (let i = 0, j = 0; i < n; i += 1) {
        const t = time[i]!;
        while (c.time[j]! < t) j += 1;
        if (c.time[j] === t) {
          for (let f = 0; f < 6; f += 1) cols[at + f * n + i] = from[f]![j]!;
          continue;
        }
        // Only the newest bar or two are streamed past the history.
        const k = h.live.get(t);
        if (k) [k.open, k.high, k.low, k.close, k.volume, k.closed ? (k.buy ?? -1) : -1].forEach((v, f) => (cols[at + f * n + i] = v));
      }
      at += 6 * n;
    }
    return { names: [...this.held.keys()].join('\n'), cols };
  }

  private async load(name: string, h: Held): Promise<void> {
    // The first bar in view's open time, on every bar: where a line from 0% starts.
    // `clock`: the page's time now on the newest bar of an Indian stock's chart, na elsewhere (no
    // bars, no newest: a typed array lets the write at -1 go):
    // Pocket Pivot Volume works out how far NSE's session has gone from it (sources/ppv.frost).
    if (name === 'visible' || name === 'clock') {
      h.served = {
        columns: (time, out, at) =>
          name === 'clock' ? stockExchange(this.chart) && (out[at + 4 * time.length - 1] = Date.now()) : out.fill(this.host.visible(), at + 3 * time.length, at + 4 * time.length),
        stop: () => undefined,
      };
      this.host.due();
      return;
    }
    // An NSE stock's delivery, `delivery` and `delivered`: nothing for any other market.
    // And its volatility forecast, `expmove` (sources/expmove.frost), read the same way.
    if (name === DELIVERY || name === 'expmove') {
      const delivery = deliveryOf(this.chart, this.host.barMs, () => this.host.due(), undefined, name === DELIVERY ? undefined : '/api/vol/days');
      h.served = delivery;
      if (delivery) h.off.push(() => delivery.stop());
      this.host.due();
      return;
    }
    // A timeframe's own candles, for security(…) (crates/frost-script timeframe.rs): the chart's
    // market at `frame:1d` and the like, folded on its session, closed ones alone, oldest first,
    // each open time in the sixth column, as many as the chart has bars: the newest of them.
    if (name.startsWith('frame:')) {
      const tf = timeframe_info(name.slice(6)) as { timeframe: string; base: string; interval: string; barMs: number; baseMs: number };
      const series = await openSeries(this.chart, tf.base, tf.interval);
      let c = emptyCols();
      const fold = () => {
        const s = series.cols;
        c = fold_candles(tf.timeframe, s.time, s.open, s.high, s.low, s.close, s.volume, s.buy, Date.now(), sessionAnchor(this.chart)) as unknown as Cols;
        this.host.due();
      };
      h.off.push(series.subscribe(fold));
      // As many as the chart has bars, and three hundred at least to warm an average.
      void series.ensure(Math.min(6e4, (Math.max(h.asked, 300) * tf.barMs) / tf.baseMs)).then(fold);
      fold();
      h.served = {
        columns: (time, out, at) => {
          const [n, m] = [time.length, Math.min(time.length, c.time.length)];
          [c.open, c.high, c.low, c.close, c.volume, c.time].forEach((col, f) => out.set(col.subarray(col.length - m), at + f * n));
        },
        stop() {},
      };
      return;
    }
    // What the server records, in place of a market: see served.ts.
    if (/^(oi|funding|liq|longshort)/.test(name)) {
      const own = parseMarket(ratioLegs(this.chart)?.[0] ?? this.chart);
      const base = (await listing()).products.find((p) => p.market === `${own?.venue}:${own?.symbol}`)?.base;
      const served = serve(name, own ? servedCoin(base, own.symbol) : null, () => this.host.due());
      if (this.held.get(name) !== h) return served?.stop();
      h.served = served;
      if (served) h.off.push(() => served.stop());
      this.host.due();
      return;
    }
    // An index by its name, as the chart names it; `sector`, the stock's own sector's.
    const market = INDEX.test(name) ? name : name === 'sector' ? await sectorIndexOf(this.chart) : resolveOther(name, this.chart, (await listing()).products);
    const ref = market && parseMarket(market);
    if (!ref) return;
    const host = this.host;
    const series = await openSeries(market, host.base, host.interval);
    const mine = () => this.held.get(name) === h;
    const refold = () => {
      h.cols = host.fold(series.cols);
      const last = h.cols.time[h.cols.time.length - 1]!;
      for (const t of h.live.keys()) if (t <= last) h.live.delete(t);
      host.due();
    };
    if (!mine()) return;
    h.series = series;
    h.off.push(series.subscribe(refold));
    await series.ensure(host.need(series, h.asked));
    const symbol = await nativeOf(market);
    if (!mine()) return;
    refold();
    const streamed = marketInterval(market, ref.venue, host.live);
    const combine = streamed !== host.live || host.group > 1 ? host.combiner(h.cols) : null;
    h.off.push(
      host.hub.subscribe(ref.venue, { kind: 'kline', symbol, interval: streamed, quiet: lacksUtcOf(market) }, {
        message: (msg) => {
          const k = msg.kind === 'kline' && (combine ? combine(msg) : msg);
          if (!k) return;
          h.live.set(k.openTime, k);
          // A bar closed: the exchange's own copy of it is asked for, as the chart's is.
          if (k.closed) void series.refreshTail().catch(() => undefined);
          host.due();
        },
        state: () => undefined,
      }),
    );
  }
}
