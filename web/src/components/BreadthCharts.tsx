/**
 * Market breadth as six small charts above the breadth table: the share of
 * liquid stocks above their 20, 50 and 200-day averages, net new 52-week highs
 * as bars, the share near their high against near their low, and advancers less
 * decliners added up. Pointed at, all six show the same day: its date and what
 * each was then. Dragged, they go back in time together.
 */
import { createMemo, createSignal, For, type JSX, Show } from 'solid-js';
import { breadthSeries, linePath, shownDays, type BreadthDayLike } from '../lib/breadth-series';
import { pointerDrag } from '../lib/drag';
import { tl } from '../lib/i18n';

const W = 200;
const H = 60;
const DAY_MS = 86_400_000;
type Series = (number | null)[];
/** A point on a chart for the day pointed at: how high, 0 to 1, and its colour. */
interface Dot {
  y: number;
  colour: string;
}

const date = (day: number) => new Date(day * DAY_MS).toLocaleDateString('en-IN', { weekday: 'short', day: 'numeric', month: 'short', year: '2-digit', timeZone: 'UTC' }).replaceAll(',', '');
const pct = (v: number | null | undefined) => (v === null || v === undefined ? '–' : `${v.toFixed(0)}%`);
const signed = (v: number) => `${v > 0 ? '+' : v < 0 ? '−' : ''}${Math.abs(v).toLocaleString('en-IN')}`;

export function BreadthCharts(props: { days: readonly BreadthDayLike[]; span: number; back: number; onBack(back: number): void }) {
  const shown = createMemo(() => shownDays(props.days, props.span, props.back));
  const s = createMemo(() => breadthSeries(shown().days));
  const n = () => shown().days.length;
  /** The day pointed at, by its place; none, and each chart gives its newest. */
  const [over, setOver] = createSignal<number | null>(null);
  const [panning, setPanning] = createSignal(false);
  const at = () => {
    const i = over();
    return i !== null && i < n() ? i : n() - 1;
  };
  const pointed = () => over() !== null && over()! < n();
  const pick = (xs: Series): number | null => {
    if (pointed()) return xs[at()] ?? null;
    return [...xs].reverse().find((v) => v !== null) ?? null;
  };

  /** A line's day stands at its point, a bar's in the middle of its bar. */
  const place = (i: number, bars: boolean) => (bars ? (i + 0.5) / n() : n() > 1 ? i / (n() - 1) : 0);
  const Card = (p: { title: string; tip: string; value: JSX.Element; dots: Dot[]; bars?: boolean; children: JSX.Element }) => {
    let plot!: HTMLDivElement;
    const day = (x: number) => {
      const r = plot.getBoundingClientRect();
      const t = (x - r.left) / (r.width || 1);
      return Math.min(n() - 1, Math.max(0, p.bars ? Math.floor(t * n()) : Math.round(t * (n() - 1))));
    };
    const press = (e: PointerEvent) => {
      if (e.button !== 0 || e.pointerType === 'touch' || shown().most === 0) return;
      e.preventDefault();
      const [x, from, per] = [e.clientX, shown().back, (plot.clientWidth || 1) / Math.max(1, n() - 1)];
      setPanning(true);
      pointerDrag((m) => props.onBack(shownDays(props.days, props.span, from + (m.clientX - x) / per).back), () => setPanning(false));
    };
    const left = () => `${place(at(), p.bars === true) * 100}%`;
    return (
      <div class="bc-card">
        <div class="bc-head" data-tip={p.tip}>
          <span>{tl(p.title)}</span>
          {p.value}
        </div>
        <div
          ref={plot}
          class="bc-plot"
          classList={{ panning: panning() }}
          onPointerMove={(e) => setOver(day(e.clientX))}
          onPointerLeave={() => setOver(null)}
          onPointerDown={press}
          onDblClick={() => props.onBack(0)}
        >
          <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" class="bc-svg">
            {p.children}
          </svg>
          <Show when={pointed()}>
            <i class="bc-cross" style={{ left: left() }} />
            <For each={p.dots}>{(d) => <i class="bc-dot" style={{ left: left(), top: `${(1 - d.y) * 100}%`, background: d.colour }} />}</For>
            <span class="bc-date" classList={{ end: at() > n() / 2 }} style={at() > n() / 2 ? { right: `calc(${100 - place(at(), p.bars === true) * 100}% + 6px)` } : { left: `calc(${left()} + 6px)` }}>
              {date(s().days[at()]!)}
            </span>
          </Show>
        </div>
      </div>
    );
  };

  const Area = (p: { title: string; tip: string; xs: Series; colour: string }) => {
    const path = () => linePath(p.xs, W, H, 0, 100);
    // The area under the line: the line closed down to the bottom.
    const area = () => {
      const known = p.xs.map((v, i) => [v, i] as const).filter(([v]) => v !== null);
      if (known.length < 2) return '';
      const step = p.xs.length > 1 ? W / (p.xs.length - 1) : 0;
      return `${path()} L${(known.at(-1)![1] * step).toFixed(1)},${H} L${(known[0]![1] * step).toFixed(1)},${H} Z`;
    };
    const now = () => pick(p.xs);
    return (
      <Card
        title={p.title}
        tip={p.tip}
        value={<b classList={{ bull: (now() ?? 0) >= 60, bear: (now() ?? 100) <= 40 }}>{pct(now())}</b>}
        dots={now() === null ? [] : [{ y: now()! / 100, colour: p.colour }]}
      >
        <line x1="0" x2={W} y1={H / 2} y2={H / 2} class="bc-mid" />
        <path d={area()} fill={p.colour} opacity="0.25" />
        <path d={path()} fill="none" stroke={p.colour} class="bc-line" />
      </Card>
    );
  };

  const net = () => s().netHighs;
  const most = () => Math.max(1, ...net().map(Math.abs));
  const netNow = () => net()[at()] ?? null;
  const top = () => Math.max(10, ...s().nearHigh.map((v) => v ?? 0), ...s().nearLow.map((v) => v ?? 0));
  const known = () => s().nearHigh.some((v) => v !== null);
  const near = () => [pick(s().nearHigh), pick(s().nearLow)] as const;
  const line = () => s().adLine;
  const reach = createMemo(() => [Math.min(0, ...line()), Math.max(1, ...line())] as const);
  const today = () => shown().days[at()];
  return (
    <div class="bc-wrap">
      <div class="bc">
        <Area title="% above 20-day" tip="Share of liquid stocks above their 20-day average, a read on the short-term trend. Above 60% is strong and below 40% is weak." xs={s().above20} colour="#e879a6" />
        <Area title="% above 50-day" tip="Share of liquid stocks above their 50-day average, a read on the medium-term trend" xs={s().above50} colour="#f0b429" />
        <Area title="% above 200-day" tip="Share of liquid stocks above their 200-day average, a read on the long-term trend" xs={s().above200} colour="#4caf50" />
        <Card
          title="Net new highs"
          tip="New 52-week highs minus new 52-week lows each day. Green means highs lead, red means lows lead."
          bars
          value={<b classList={{ bull: (netNow() ?? 0) > 0, bear: (netNow() ?? 0) < 0 }}>{netNow() === null ? '–' : signed(netNow()!)}</b>}
          dots={[]}
        >
          <line x1="0" x2={W} y1={H / 2} y2={H / 2} class="bc-mid" />
          <For each={net()}>
            {(v, i) => {
              const bw = W / Math.max(1, net().length);
              const h = (Math.abs(v) / most()) * (H / 2);
              return <rect x={i() * bw} width={Math.max(0.6, bw * 0.8)} y={v >= 0 ? H / 2 - h : H / 2} height={h} class={v >= 0 ? 'bc-up' : 'bc-down'} />;
            }}
          </For>
        </Card>
        <Card
          title="Near 52w hi/lo"
          tip="Share of stocks within 20% of their 52-week high (green) and within 20% of their 52-week low (red). A stock in a narrow range can count in both."
          value={
            <Show when={known()} fallback={<b class="dim">–</b>}>
              <b>
                <span class="bull">{pct(near()[0])}</span> / <span class="bear">{pct(near()[1])}</span>
              </b>
            </Show>
          }
          dots={near().flatMap((v, i) => (v === null ? [] : [{ y: v / top(), colour: i ? 'var(--bear)' : 'var(--bull)' }]))}
        >
          <path d={linePath(s().nearHigh, W, H, 0, top())} fill="none" class="bc-line bc-hi" />
          <path d={linePath(s().nearLow, W, H, 0, top())} fill="none" class="bc-line bc-lo" />
        </Card>
        <Card
          title="Advance-decline"
          tip="Running total of advancing minus declining stocks over the days shown. If it falls while the index rises, fewer stocks are driving the rally. The figures show the day's advances / declines."
          value={
            <Show when={today()?.advancing !== undefined} fallback={<b class="dim">–</b>}>
              <b>
                <span class="bull">{today()!.advancing}</span> / <span class="bear">{today()!.declining}</span>
              </b>
            </Show>
          }
          dots={n() ? [{ y: (line()[at()]! - reach()[0]) / (reach()[1] - reach()[0]), colour: 'var(--info)' }] : []}
        >
          <line x1="0" x2={W} y1={H - (-reach()[0] / (reach()[1] - reach()[0])) * H} y2={H - (-reach()[0] / (reach()[1] - reach()[0])) * H} class="bc-mid" />
          <path d={linePath(line(), W, H, ...reach())} fill="none" stroke="var(--info)" class="bc-line" />
        </Card>
      </div>
      <Show when={shown().back > 0}>
        <button class="bc-back" onClick={() => props.onBack(0)}>
          {tl('Back to the newest day')}
        </button>
      </Show>
    </div>
  );
}
