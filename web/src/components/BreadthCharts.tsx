/**
 * Market breadth as small charts above the breadth table: the share of liquid
 * stocks above their 20, 50 and 200-day averages side by side, net new 52-week
 * highs as bars, and the share near their high against near their low.
 */
import { createMemo, For, Show } from 'solid-js';
import { breadthSeries, linePath, type BreadthDayLike } from '../lib/breadth-series';
import { tl } from '../lib/i18n';

const W = 200;
const H = 60;
const last = (xs: (number | null)[]) => [...xs].reverse().find((v) => v !== null) ?? null;

function Area(props: { title: string; tip: string; xs: (number | null)[]; colour: string }) {
  const path = () => linePath(props.xs, W, H, 0, 100);
  // The area under the line: the line closed down to the bottom.
  const area = () => {
    const known = props.xs.map((v, i) => [v, i] as const).filter(([v]) => v !== null);
    if (known.length < 2) return '';
    const step = props.xs.length > 1 ? W / (props.xs.length - 1) : 0;
    return `${path()} L${(known.at(-1)![1] * step).toFixed(1)},${H} L${(known[0]![1] * step).toFixed(1)},${H} Z`;
  };
  const now = () => last(props.xs);
  return (
    <div class="bc-card" data-tip={props.tip}>
      <div class="bc-head">
        <span>{tl(props.title)}</span>
        <b classList={{ bull: (now() ?? 0) >= 60, bear: (now() ?? 100) <= 40 }}>{now() === null ? '–' : `${now()!.toFixed(0)}%`}</b>
      </div>
      <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" class="bc-svg">
        <line x1="0" x2={W} y1={H / 2} y2={H / 2} class="bc-mid" />
        <path d={area()} fill={props.colour} opacity="0.25" />
        <path d={path()} fill="none" stroke={props.colour} class="bc-line" />
      </svg>
    </div>
  );
}

export function BreadthCharts(props: { days: readonly BreadthDayLike[] }) {
  const s = createMemo(() => breadthSeries(props.days));
  const net = () => s().netHighs;
  const most = () => Math.max(1, ...net().map(Math.abs));
  const known = () => s().nearHigh.some((v) => v !== null);
  return (
    <div class="bc">
      <Area title="% above 20-day" tip="The share of liquid stocks closing above their 20-day average: the short-term trend. Above 60% strong, below 40% weak." xs={s().above20} colour="#e879a6" />
      <Area title="% above 50-day" tip="The share above their 50-day average: the medium-term trend." xs={s().above50} colour="#f0b429" />
      <Area title="% above 200-day" tip="The share above their 200-day average: the long-term trend." xs={s().above200} colour="#4caf50" />
      <div class="bc-card" data-tip="New 52-week highs less new 52-week lows each day: green when highs lead, red when lows do">
        <div class="bc-head">
          <span>{tl('Net new highs')}</span>
          <b classList={{ bull: (net().at(-1) ?? 0) > 0, bear: (net().at(-1) ?? 0) < 0 }}>{net().at(-1) ?? '–'}</b>
        </div>
        <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" class="bc-svg">
          <line x1="0" x2={W} y1={H / 2} y2={H / 2} class="bc-mid" />
          <For each={net()}>
            {(v, i) => {
              const bw = W / Math.max(1, net().length);
              const h = (Math.abs(v) / most()) * (H / 2);
              return <rect x={i() * bw} width={Math.max(0.6, bw * 0.8)} y={v >= 0 ? H / 2 - h : H / 2} height={h} class={v >= 0 ? 'bc-up' : 'bc-down'} />;
            }}
          </For>
        </svg>
      </div>
      <div class="bc-card" data-tip="The share of stocks within 20% of their 52-week high (green) and within 20% of their low (red). A stock in a narrow range can be near both.">
        <div class="bc-head">
          <span>{tl('Near 52w hi/lo')}</span>
          <Show when={known()} fallback={<b class="dim">–</b>}>
            <b>
              <span class="bull">{last(s().nearHigh)?.toFixed(0)}%</span> / <span class="bear">{last(s().nearLow)?.toFixed(0)}%</span>
            </b>
          </Show>
        </div>
        <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" class="bc-svg">
          <path d={linePath(s().nearHigh, W, H, 0, Math.max(10, ...s().nearHigh.map((v) => v ?? 0), ...s().nearLow.map((v) => v ?? 0)))} fill="none" class="bc-line bc-hi" />
          <path d={linePath(s().nearLow, W, H, 0, Math.max(10, ...s().nearHigh.map((v) => v ?? 0), ...s().nearLow.map((v) => v ?? 0)))} fill="none" class="bc-line bc-lo" />
        </svg>
      </div>
    </div>
  );
}
