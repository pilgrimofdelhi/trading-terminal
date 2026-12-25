/**
 * An Indian stock's info box on a chart, with everything that fills it: the
 * server's health (lib/live-market: today so far while the market is open), Dhan's circuit limits, the live RVol
 * (lib/rvol), the broker's MTF list (lib/mtf), screener.in's figures
 * (lib/financials) and NSE's board meetings (lib/calendar), the fields chosen
 * in the workspace (lib/info-fields). Loaded with the first stock chart that
 * shows the box, not with the page: the box waits on the server's answers
 * anyway, and this asks for them in the same moment.
 *
 * panels/ChartPanel mounts it while the box is on for a stock, and places it.
 */
import { createEffect, createResource, createSignal, onCleanup, Show } from 'solid-js';
import { authHeaders, session } from '../lib/owner';
import { calendarOf, nextResults, whenFrom } from '../lib/calendar';
import { financialsOf, keyFigures } from '../lib/financials';
import { shownFacts } from '../lib/info-fields';
import { type ChartRoom, infoStyle } from '../lib/info-place';
import { useFeed } from '../lib/live-market';
import { healthFeed } from '../lib/market-feeds';
import { stockExchange } from '../lib/markets';
import { loadMtf, mtfChip, mtfOf } from '../lib/mtf';
import { watchRvol, withLiveRvol, type RvolReading } from '../lib/rvol';
import { circuitOf, facts, resultsFact, withCircuit } from '../lib/stock-info';
import { doc } from '../workspace/store';
import StockInfoBox from './StockInfoBox';

export default function ChartInfo(props: {
  market: string;
  /** The last traded price, for the circuit limits' distance. */
  last: number | undefined;
  /** The stock's chart events, for its last results' move. */
  events: readonly { kind: string; at: number; reaction?: number }[];
  /** Where the box goes, for the room the chart leaves it. */
  /** The chart's edges and what stands in it already, for its place (lib/info-place). */
  room: ChartRoom;
  onHide(): void;
  /** Every field turned off (or back): the legend's row says so. */
  onEmpty(empty: boolean): void;
}) {
  const exchange = () => stockExchange(props.market);
  // The day from the server's health; its delivery by day is the Delivery % indicator.
  const health = useFeed(() => {
    const ex = exchange();
    return ex ? healthFeed(ex === 'NSE' ? 'nse' : 'bse') : null;
  });
  const stockHealth = () => health.value()?.get(props.market);
  // Time-of-day RVol, live while NSE is open: in the box in place of the day's figure.
  const [liveRvol, setLiveRvol] = createSignal<RvolReading | null>(null);
  createEffect(() => {
    const m = props.market;
    setLiveRvol(null);
    if (stockExchange(m) !== 'NSE') return;
    onCleanup(watchRvol(m, (r) => setLiveRvol(r), authHeaders));
  });
  // Dhan's exact circuit limits for today, for a signed-in account: in place of the bhavcopy's band row.
  const [circuitRes] = createResource(
    () => (exchange() && session() ? props.market : null),
    async (m) => ({ market: m, answer: await circuitOf(m, authHeaders()) }),
  );
  const circuitAnswer = () => {
    const got = circuitRes.error ? undefined : circuitRes();
    return got && got.market === props.market ? got.answer : null;
  };
  // On the broker's MTF list: a chip in the box's head, for NSE stocks.
  const [mtfList] = createResource(
    () => (exchange() === 'NSE' ? true : null),
    () => loadMtf().catch(() => null),
  );
  const mtfState = () => {
    const list = mtfList.error ? null : mtfList();
    const state = list ? mtfOf(list, props.market) : null;
    return list && state ? mtfChip(state, list) : null;
  };
  // Its financials from screener.in: P/E, ROE, growth, debt, promoters.
  const [finRes] = createResource(
    () => (exchange() ? props.market : null),
    async (m) => ({ market: m, company: await financialsOf(m) }),
  );
  const financials = () => (finRes.error ? undefined : finRes());
  // NSE's listed board meetings: the stock's next results.
  const [meetings] = createResource(
    () => (exchange() ? true : null),
    () => calendarOf().catch(() => []),
  );
  const nextResultsFact = () => {
    const m = nextResults(meetings.error ? [] : (meetings() ?? []), props.market);
    return m ? [{ label: 'Next results', value: whenFrom(m.at), tip: `NSE lists its board meeting: ${m.purpose}`, tone: 'up' as const }] : [];
  };
  // Which of its fields the box shows, one choice for every chart (the Info box row's gear).
  const infoOn = (field: string) => !doc.infoBox?.hidden.includes(field);
  const rows = () => {
    const h = stockHealth();
    if (!h) return [];
    const fin = financials();
    const results = resultsFact(props.events);
    return shownFacts([...withLiveRvol(withCircuit(facts(h, health.live()?.open), circuitAnswer(), props.last), liveRvol()), ...(fin?.market === props.market ? keyFigures(fin.company) : []), ...(results ? [results] : []), ...nextResultsFact()], doc.infoBox);
  };
  /** Nothing left to show, every field turned off: the box hides itself. */
  const empty = () => !!stockHealth() && !rows().length && !infoOn('sector') && !(infoOn('mtf') && mtfState());
  createEffect(() => props.onEmpty(empty()));
  onCleanup(() => props.onEmpty(false));
  return (
    <Show when={!empty() && stockHealth()}>
      {(h) => <StockInfoBox health={h()} rows={rows()} sector={infoOn('sector')} mtf={infoOn('mtf') ? mtfState() : null} at={doc.infoBox?.at ?? 'tr'} style={infoStyle(doc.infoBox?.at ?? 'tr', props.room)} onHide={() => props.onHide()} />}
    </Show>
  );
}
