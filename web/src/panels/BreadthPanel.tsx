/**
 * Market breadth, a row a trading day, newest first, as Stockbee's Market
 * Monitor lays it out: stocks up and down 4% on the day with their 5- and
 * 10-day ratios, up and down 25% in a quarter and 13% in 34 days, the share
 * above the 50- and 200-day averages, 52-week highs and lows, and advancers
 * against decliners. Counted over the liquid NSE or BSE stocks (bins/server
 * screens.rs). A figure leaning one way is coloured that way. While the market
 * is open the owner's top row is today so far, worked out live (lib/live-market).
 */
import { BreadthCharts } from '../components/BreadthCharts';
import { createEffect, createMemo, createSignal, on, Show } from 'solid-js';
import { Segmented } from '../components/controls';
import { Icon } from '../lib/icons';
import type { BreadthPanelState } from '../workspace/model';
import { patchPanel } from '../workspace/store';
import { tl } from '../lib/i18n';
import { KeyedFor } from '../components/KeyedFor';
import { MarketNote } from '../components/MarketNote';
import { market, useFeed } from '../lib/live-market';
import { breadthFeed } from '../lib/market-feeds';
import { istDay } from '../lib/screen-export';
import { lazy } from '../lib/lazy';

// The owner's market regime gauge (components/RegimePill): its own chunk, so the breadth does not wait on it.
const RegimePill = lazy(() => import('../components/RegimePill'));

export interface BreadthDay {
  day: number;
  stocks: number;
  advancing: number;
  declining: number;
  up4: number;
  down4: number;
  up25q: number;
  down25q: number;
  up13x34: number;
  down13x34: number;
  above50: number;
  of50: number;
  above200: number;
  of200: number;
  highs: number;
  lows: number;
  above20?: number;
  of20?: number;
  near_high?: number;
  near_low?: number;
  of52?: number;
}

const DAY_MS = 86_400_000;
/** The sum of `pick` over the `n` days ending at `i`. */
const sumBack = (days: BreadthDay[], i: number, n: number, pick: (d: BreadthDay) => number) => days.slice(Math.max(0, i - n + 1), i + 1).reduce((a, d) => a + pick(d), 0);
const ratio = (up: number, down: number) => (down === 0 ? (up > 0 ? Infinity : 1) : up / down);
const pct = (part: number, of: number) => (of > 0 ? (part / of) * 100 : NaN);
/** Leaning up, down, or neither: two to one either way, or a share past 60% / under 40%. */
const lean = (r: number): 'bull' | 'bear' | '' => (r >= 2 ? 'bull' : r <= 0.5 ? 'bear' : '');
const leanPct = (p: number): 'bull' | 'bear' | '' => (p >= 60 ? 'bull' : p <= 40 ? 'bear' : '');

export function BreadthPanel(props: { panel: BreadthPanelState }) {
  const feed = useFeed(() => breadthFeed(props.panel.exchange));
  const got = feed.value;
  const failed = feed.failed;
  /** Today so far, in the live answer: its counts still grow. */
  const isToday = (day: number) => feed.live()?.day === day * DAY_MS && istDay(market.clock()) === day;
  const soFar = () => (feed.live() ? '. Today so far is counted in' : '');
  const todayTip = () => (feed.live()?.open ? 'Today so far: its counts are still building' : 'Today, from Dhan’s last prices: the official close replaces it');
  const [span, setSpan] = createSignal<'30' | '60' | '250'>('60');
  /** The charts dragged back, in days; the table keeps to the newest. */
  const [back, setBack] = createSignal(0);
  createEffect(on([span, () => props.panel.exchange], () => setBack(0), { defer: true }));
  const rows = createMemo(() => {
    const days = got() ?? [];
    const out = days.map((d, i) => ({
      d,
      r5: ratio(sumBack(days, i, 5, (x) => x.up4), sumBack(days, i, 5, (x) => x.down4)),
      r10: ratio(sumBack(days, i, 10, (x) => x.up4), sumBack(days, i, 10, (x) => x.down4)),
    }));
    return out.slice(-Number(span())).reverse();
  });
  const date = (day: number) => new Date(day * DAY_MS).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', year: '2-digit', timeZone: 'UTC' });
  const fmtRatio = (r: number) => (Number.isFinite(r) ? r.toFixed(2) : '∞');
  const fmtPct = (p: number) => (Number.isFinite(p) ? `${p.toFixed(0)}%` : '–');

  return (
    <div class="panelcol br">
      <div class="toolbar">
        <Segmented
          items={[
            { id: 'nse', label: 'NSE', tip: 'NSE stocks' },
            { id: 'bse', label: 'BSE', tip: 'BSE stocks' },
          ]}
          value={props.panel.exchange}
          onChange={(exchange) => patchPanel(props.panel.id, { exchange })}
        />
        <Segmented
          items={[
            { id: '30', label: '30D', tip: 'The last 30 trading days' },
            { id: '60', label: '60D', tip: 'The last 60 trading days' },
            { id: '250', label: '1Y', tip: 'The last year of trading days' },
          ]}
          value={span()}
          onChange={setSpan}
        />
        <RegimePill />
        <span class="spacer" />
        <MarketNote feed={feed} exchange={props.panel.exchange} />
        <span class="br-note" data-tip="Only stocks closing at ₹20 or more with ₹50 lakh traded a day count">
          {tl('Liquid stocks')}
        </span>
        <button
          class="iconbtn"
          data-tip="Ask the server again"
          aria-label={tl('Refresh')}
          onClick={() => {
            feed.refresh();
          }}
        >
          <Icon name="reset" size={13} />
        </button>
      </div>
      <div class="br-list">
        <Show when={!failed()} fallback={<div class="empty warn">{tl('Breadth not loaded:')} {failed()}</div>}>
          <Show when={got()} fallback={<div class="empty">{tl('Reading the breadth')}</div>}>
            <BreadthCharts days={got() ?? []} span={Number(span())} back={back()} onBack={setBack} />
            <table class="br-table">
              <thead>
                <tr>
                  <th>{tl('Date')}</th>
                  <th data-tip="Liquid stocks traded that day">{tl('Stocks')}</th>
                  <th data-tip="Up 4% or more on the day">↑4%</th>
                  <th data-tip="Down 4% or more on the day">↓4%</th>
                  <th data-tip={`Up 4% days over down 4% days, the last 5 days${soFar()}`}>5D</th>
                  <th data-tip={`Up 4% days over down 4% days, the last 10 days${soFar()}`}>10D</th>
                  <th data-tip="Up 25% or more in a quarter (65 trading days)">↑25%Q</th>
                  <th data-tip="Down 25% or more in a quarter (65 trading days)">↓25%Q</th>
                  <th data-tip="Up 13% or more in 34 trading days">↑13%</th>
                  <th data-tip="Down 13% or more in 34 trading days">↓13%</th>
                  <th data-tip="Share above their 50-day average">&gt;50D</th>
                  <th data-tip="Share above their 200-day average">&gt;200D</th>
                  <th data-tip="New 52-week highs">{tl('NH')}</th>
                  <th data-tip="New 52-week lows">{tl('NL')}</th>
                  <th data-tip="Advancing / declining">A/D</th>
                </tr>
              </thead>
              <tbody>
                <KeyedFor each={rows()} by={(r) => r.d.day}>
                  {(row) => (
                    <tr classList={{ 'br-today': isToday(row().d.day) }}>
                      <td class="br-date" data-tip={isToday(row().d.day) ? todayTip() : undefined}>
                        <Show when={isToday(row().d.day)} fallback={date(row().d.day)}>
                          {tl('Today')} <Show when={feed.live()?.open}><span class="br-live">{tl('live')}</span></Show>
                        </Show>
                      </td>
                      <td class="num dim">{row().d.stocks}</td>
                      <td class="num" classList={{ bull: lean(ratio(row().d.up4, row().d.down4)) === 'bull' }}>{row().d.up4}</td>
                      <td class="num" classList={{ bear: lean(ratio(row().d.up4, row().d.down4)) === 'bear' }}>{row().d.down4}</td>
                      <td class={`num ${lean(row().r5)}`}>{fmtRatio(row().r5)}</td>
                      <td class={`num ${lean(row().r10)}`}>{fmtRatio(row().r10)}</td>
                      <td class="num" classList={{ bull: lean(ratio(row().d.up25q, row().d.down25q)) === 'bull' }}>{row().d.up25q}</td>
                      <td class="num" classList={{ bear: lean(ratio(row().d.up25q, row().d.down25q)) === 'bear' }}>{row().d.down25q}</td>
                      <td class="num" classList={{ bull: lean(ratio(row().d.up13x34, row().d.down13x34)) === 'bull' }}>{row().d.up13x34}</td>
                      <td class="num" classList={{ bear: lean(ratio(row().d.up13x34, row().d.down13x34)) === 'bear' }}>{row().d.down13x34}</td>
                      <td class={`num ${leanPct(pct(row().d.above50, row().d.of50))}`}>{fmtPct(pct(row().d.above50, row().d.of50))}</td>
                      <td class={`num ${leanPct(pct(row().d.above200, row().d.of200))}`}>{fmtPct(pct(row().d.above200, row().d.of200))}</td>
                      <td class="num" classList={{ bull: lean(ratio(row().d.highs, row().d.lows)) === 'bull' }}>{row().d.highs}</td>
                      <td class="num" classList={{ bear: lean(ratio(row().d.highs, row().d.lows)) === 'bear' }}>{row().d.lows}</td>
                      <td class={`num ${lean(ratio(row().d.advancing, row().d.declining))}`}>{fmtRatio(ratio(row().d.advancing, row().d.declining))}</td>
                    </tr>
                  )}
                </KeyedFor>
              </tbody>
            </table>
          </Show>
        </Show>
      </div>
    </div>
  );
}
