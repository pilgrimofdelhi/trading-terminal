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
import { drawTrends } from '../lib/trend-layer';
import { marketWeeks, setDrawnOn, stockHistory, waiting } from '../lib/winner-study-live';
import type { History } from '../lib/winner-study';
import type { MarketWeek } from '../lib/winners';
import { UI_THEME } from '../lib/theme';
import { trendOn } from '../lib/trend-options';
import './trend-layer.css';

export default function TrendLayer(props: { sid: string; market: string; bars: ChartBars | null; look: Record<string, string>; replay: number | null }) {
  const [got, setGot] = createSignal<{ market: string; history: History; weeks: MarketWeek[] } | null>(null);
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
  /** In a replay, the day before the first bar hidden. */
  const until = createMemo(() => (props.replay === null ? undefined : new Date(props.replay - 1).toISOString().slice(0, 10)));
  let turn = 0;
  createEffect(
    on([() => props.market, until], ([market, day]) => {
      const mine = (turn += 1);
      setTrouble('');
      if (!here()) return void setGot(null);
      if (untrack(got)?.market !== market) setGot(null);
      const read = () =>
        void Promise.all([stockHistory(market, day), marketWeeks(market)]).then(
          ([history, weeks]) => mine === turn && setGot({ market, history, weeks: day ? weeks.filter((w) => w.day <= day) : weeks }),
          (e) => mine === turn && (setGot(null), setTrouble(errorText(e))),
        );
      // A replay playing steps many times a second: asked for where it rests.
      if (!day) return read();
      const t = setTimeout(read, 120);
      onCleanup(() => clearTimeout(t));
    }),
  );
  const theme = (name: string) => props.look[name] || themeDefault(name) || UI_THEME.find((t) => t.name === name)?.value || '#808080';
  createEffect(() => {
    const [g, b] = [got(), bars()];
    const list = g && b && g.market === b.market ? drawTrends({ history: g.history, market: g.weeks, time: b.time, high: b.high, low: b.low, look: props.look, theme, tl }) : [];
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
