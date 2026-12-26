/**
 * The trends layer on one chart (Chart settings → Trends; always on in the
 * Winner Study): the stock's trends asked for, drawn on the chart's own bars
 * (lib/trend-layer) and handed to its engine, again whenever bars, settings or
 * theme change. In a bar replay it knows only what was known on the last bar.
 */
import { createEffect, createMemo, createSignal, on, onCleanup, Show, untrack } from 'solid-js';
import { engineRun, send } from '../engine/client';
import type { ChartBars } from '../engine/protocol';
import { errorText } from '../lib/api';
import { tl } from '../lib/i18n';
import { stockExchange } from '../lib/markets';
import { themeDefault } from '../lib/themes';
import { drawTrends, marksSnorts } from '../lib/trend-layer';
import { marketDays, setDrawnOn, stockHistory, waiting } from '../lib/winner-study-live';
import { type History, lastFinished, type MarketDay } from '../lib/winner-study';
import { UI_THEME } from '../lib/theme';
import { trendOn } from '../lib/trend-options';
import './trend-layer.css';

export default function TrendLayer(props: { sid: string; market: string; bars: ChartBars | null; look: Record<string, string>; replay: number | null; studies: string; hidden: string }) {
  const [got, setGot] = createSignal<{ market: string; day: string | undefined; history: History; days: MarketDay[] } | null>(null);
  const [trouble, setTrouble] = createSignal('');
  const here = () => stockExchange(props.market) !== null || /^index:EYE_/.test(props.market);
  // Once the chart it is in has made its engine's side, which it does on its own mount, after this one's; and again when the engine was started anew.
  let gone = false;
  createEffect(on(engineRun, () => queueMicrotask(() => !gone && send({ t: 'watchBars', id: props.sid, on: true, by: 'trends' }))));
  onCleanup(() => {
    gone = true;
    send({ t: 'watchBars', id: props.sid, on: false, by: 'trends' });
    send({ t: 'pageDrawing', id: props.sid, list: [] });
  });
  const bars = () => (props.bars?.market === props.market ? props.bars : null);
  /** In a replay, the last day known. */
  const until = createMemo(() => (props.replay === null ? undefined : lastFinished(props.replay)));
  interface Want {
    market: string;
    day: string | undefined;
  }
  let now: Want = { market: '', day: undefined };
  let under: Want | null = null;
  /** Nothing of `w` is after what is known at `now`. */
  const fits = (w: Want) => w.market === now.market && (w.day === now.day || (w.day !== undefined && (now.day === undefined || w.day < now.day)));
  const later = (w: Want) => {
    const g = untrack(got);
    return g !== null && fits(g) && w.day !== undefined && (g.day === undefined || g.day > w.day);
  };
  const read = (w: Want) => {
    under = w;
    Promise.all([stockHistory(w.market, w.day), marketDays(w.market)])
      .then(
        // One of an earlier day that comes last does not take the place of a later one's.
        ([history, days]) => !gone && fits(w) && !later(w) && setGot({ ...w, history, days: w.day ? days.filter((d) => d.day <= w.day!) : days }),
        (e) => !gone && w === now && (setGot(null), setTrouble(errorText(e))),
      )
      .finally(() => {
        if (under !== w) return;
        under = null;
        // Played on meanwhile: where it is by now.
        if (!gone && w !== now && here()) read(now);
      });
  };
  createEffect(
    on([() => props.market, until], ([market, day]) => {
      now = { market, day };
      setTrouble('');
      const g = untrack(got);
      // Drawn from more than is known here: gone at once. Of an earlier day it may stand till the next answer.
      if (g && !fits(g)) setGot(null);
      if (!here()) return;
      // A replay playing steps many times a second: the answer under way comes first, then the day it has reached.
      if (under && under.market === market && under.day !== undefined && day !== undefined) return;
      read(now);
    }),
  );
  const theme = (name: string) => props.look[name] || themeDefault(name) || UI_THEME.find((t) => t.name === name)?.value || (name.startsWith('ink') ? '' : '#808080');
  createEffect(() => {
    const [g, b] = [got(), bars()];
    const list = g && b && g.market === b.market ? drawTrends({ history: g.history, market: g.days, time: b.time, high: b.high, low: b.low, close: b.close, volume: b.volume, snortsDrawn: marksSnorts(props.studies, props.hidden), look: props.look, theme, tl }) : [];
    send({ t: 'pageDrawing', id: props.sid, list });
    if (list.length && b) setDrawnOn({ sid: props.sid, market: b.market, timeframe: b.timeframe, from: b.time[0]!, to: b.time.at(-1)!, bars: b.time.length });
  });
  // The legend stands under the ribbon.
  createEffect(() => {
    const col = document.querySelector(`.canvasbox[data-slot="${CSS.escape(props.sid)}"]`)?.closest('.chartcol');
    if (!col || !here() || !got() || !trendOn(props.look, 'trRibbon')) return;
    col.setAttribute('data-ribbon', '');
    onCleanup(() => col.removeAttribute('data-ribbon'));
  });
  return (
    <Show when={here() && (trouble() || (!got() && waiting()))}>
      <div class="pattern-bar" role="status" onPointerDown={(e) => e.stopPropagation()}>
        <span>{trouble() || tl('Working out the market’s figures of all the years, once a day: half a minute.')}</span>
      </div>
    </Show>
  );
}
