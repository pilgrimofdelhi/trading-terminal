/**
 * One case of the Winners study: its weekly candles with the 30-week average,
 * and under them, lined up in time, volume with the pocket-pivot weeks, the
 * market's breadth, its 4% movers, and the company's growth on the days its
 * results came out. A week pointed at (or walked to with the arrow keys) is read
 * out for every strip at once; the same as a table. The bars are asked for when a
 * case is opened (`/runs/{id}/stories/{n}`).
 */
import { createEffect, createMemo, createSignal, For, type JSX, on, onCleanup, onMount, Show } from 'solid-js';
import { Segmented } from '../components/controls';
import { elcall } from '../lib/edgelab';
import { tl, tlf } from '../lib/i18n';
import { dayWords } from '../lib/studies';
import { type Loaded, nextLoad, troubleOfLoad, valueOf } from '../lib/trade';
import { beside, type CaseRow, type Growth, GROUPS, growthOf, growthTxt, KINDS, linePath, logTicks, type MarketWeek, num, OUTCOMES, parseStory, pct0, PIVOT_RULE, placed, showOwn, signed0, sourceWords, type Story, ticks, TRAIT_IDS, TRAITS, weeksTxt } from '../lib/winners';
import type { EdgeLabPanelState } from '../workspace/model';
import { setLinkMarket, setPanelMarket, targetChart } from '../workspace/store';

const LEFT = 46;
const RIGHT = 6;
const MARKS = ['START', 'SETUP', 'TOP', 'END'] as const;
const money = (v: number) => v.toLocaleString('en-IN', { maximumFractionDigits: v < 10 ? 4 : v < 1000 ? 2 : 0 });
const short = (v: number) => (v >= 1e7 ? `${(v / 1e7).toFixed(1)} crore` : v >= 1e5 ? `${(v / 1e5).toFixed(1)} lakh` : num(Math.round(v)));

export function Tile(props: { label: string; value: string; sub: string; tip?: string }) {
  return (
    <div class="wn-tile" data-tip={props.tip}>
      <span>{props.label}</span>
      <b>{props.value}</b>
      <span>{props.sub}</span>
    </div>
  );
}
export function Swatch(props: { c: string; children: JSX.Element }) {
  return (
    <span class="wn-key">
      <i class={props.c} />
      {props.children}
    </span>
  );
}
export default function WinnerStory(props: { c: CaseRow; n: number; runId: string; market: MarketWeek[]; panel: EdgeLabPanelState; back(): void }) {
  const c = () => props.c;
  const [got, setGot] = createSignal<Loaded<Story>>({ kind: 'loading' });
  const [view, setView] = createSignal<'chart' | 'table'>('chart');
  let asked = 0;
  const load = async () => {
    const n = ++asked;
    const answer = await elcall(`/runs/${encodeURIComponent(props.runId)}/stories/${props.n}`, {}, parseStory);
    if (n === asked) setGot((x) => nextLoad(x, answer));
  };
  createEffect(on(() => [props.runId, props.n], () => (setGot({ kind: 'loading' }), void load())));
  onCleanup(() => asked++);
  let head!: HTMLButtonElement;
  onMount(() => head.focus({ preventScroll: true }));
  // As the Screener opens a stock: the linked chart, else the last one used.
  const chart = () => {
    const market = c().market && `index:${c().market}`;
    if (!market) return;
    if (props.panel.link) return setLinkMarket(props.panel.link, market);
    const target = targetChart();
    if (target) setPanelMarket(target.id, market);
  };
  const going = () => c().ended === 'open';
  return (
    <div
      class="el-results wn-story"
      onKeyDown={(e) => {
        if (e.key === 'Escape') {
          e.stopPropagation();
          props.back();
        }
      }}
    >
      <div class="el-head">
        <button class="el-btn" ref={head} onClick={() => props.back()}>
          ← {tl('Back to the study')}
        </button>
        <span class="grow" />
        <button class="el-btn" disabled={!c().market} data-tip={c().market ? 'Open this stock on the linked chart' : 'This company no longer trades, so it has no chart'} onClick={chart}>
          {tl('Open the chart')}
        </button>
      </div>
      <div>
        <b class="wn-title">{tlf('One stock’s story: {0}', c().symbol)}</b>
        <p class="el-dim sp-note">
          {[c().sector, tlf('{0} on {1}', c().setups.map((k) => tl(KINDS[k])).join(', '), dayWords(c().setup)), tl(OUTCOMES[c().outcome]), c().ended === 'gone' ? tl('it stopped trading') : null].filter(Boolean).join(' · ')}
        </p>
      </div>
      <div class="wn-tiles">
        <Tile label={tl(going() ? 'Start to the highest so far' : 'Start to top')} value={signed0(c().riseStart)} sub={weeksTxt(c().weeks[0])} tip="The gain from the weekly close that started the trend" />
        <Tile label={tl(going() ? 'Setup to the highest so far' : 'Setup to top')} value={signed0(c().rise)} sub={weeksTxt(c().weeks[1])} tip="The gain from the next open after the setup" />
        <Tile label={tl('Top to end')} value={signed0(c().back)} sub={going() ? tl('still going') : weeksTxt(c().weeks[2])} tip="The drop from the highest close to the weekly close below the 30-week average" />
        <Tile label={tl('Pocket pivots, base')} value={num(c().pivots[0])} sub={tl('10 weeks before the setup')} tip={PIVOT_RULE} />
        <Tile label={tl('Pocket pivots, rise')} value={num(c().pivots[1])} sub={tl(going() ? 'setup to the highest so far' : 'setup to top')} tip={PIVOT_RULE} />
        <Tile label={tl('Pocket pivots, last 8')} value={num(c().pivots[2])} sub={tl(going() ? 'weeks before the highest so far' : 'weeks before the top')} tip={PIVOT_RULE} />
      </div>
      <Show when={troubleOfLoad(got())}>
        {(t) => (
          <div class="el-trouble">
            {t().text}{' '}
            <button class="el-btn" onClick={() => void load()}>
              {tl('Try again')}
            </button>
          </div>
        )}
      </Show>
      <Show when={valueOf(got())} fallback={<Show when={!troubleOfLoad(got())}><div class="el-empty">{tl('Reading its weeks…')}</div></Show>}>
        {(s) => (
          <section class="el-box wn-box">
            <div class="el-row">
              <Segmented
                label={tl('Show')}
                items={[
                  { id: 'chart' as const, label: tl('Chart'), tip: 'Show the weeks as a chart' },
                  { id: 'table' as const, label: tl('Table'), tip: 'Show the same weeks as numbers' },
                ]}
                value={view()}
                onChange={setView}
              />
            </div>
            <Show when={view() === 'chart'} fallback={<Weeks s={s()} market={beside(s().days, props.market)} />}>
              <Strips s={s()} market={beside(s().days, props.market)} />
            </Show>
          </section>
        )}
      </Show>
      <section class="el-box wn-box">
        <h4>{tl('On the day of the setup')}</h4>
        <dl class="wn-own">
          <For each={GROUPS}>
            {(g) => (
              <For each={TRAIT_IDS.map((id, k) => ({ id, k })).slice(...PLACES[g.id])}>
                {({ id, k }) => (
                  <div data-tip={TRAITS[id].about}>
                    <dt>{tl(TRAITS[id].name)}</dt>
                    <dd>{showOwn(id, c().traits[k])}</dd>
                  </div>
                )}
              </For>
            )}
          </For>
        </dl>
      </section>
    </div>
  );
}
/** Each group's traits, from and to. */
const PLACES: Record<(typeof GROUPS)[number]['id'], [number, number]> = { growth: [0, 6], years: [6, 10], price: [10, 20], volume: [20, 25], market: [25, 31] };

const growthTitle = (by: 'quarter' | 'year') => (by === 'quarter' ? 'Growth on the year before, % (placed on the day results came out)' : 'Growth of the full year on the year before, % (placed on the day results came out)');

function Strips(props: { s: Story; market: (MarketWeek | null)[] }) {
  let box!: HTMLDivElement;
  const [w, setW] = createSignal(640);
  const [at, setAt] = createSignal<number | null>(null);
  onMount(() => {
    const fit = () => setW(Math.max(220, box.clientWidth));
    fit();
    const seen = new ResizeObserver(fit);
    seen.observe(box);
    onCleanup(() => seen.disconnect());
  });
  const s = () => props.s;
  const n = () => s().days.length;
  const step = () => (w() - LEFT - RIGHT) / n();
  const x = (i: number) => LEFT + (i + 0.5) * step();
  const wide = () => Math.max(1, step() * 0.74);
  const growth = createMemo(() => ({ by: growthOf(s()).by, rows: placed(s(), growthOf(s()).rows) }));
  const point = (e: PointerEvent) => {
    const i = Math.floor((e.clientX - box.getBoundingClientRect().left - LEFT) / step());
    setAt(i >= 0 && i < n() ? i : null);
  };
  const keys = (e: KeyboardEvent) => {
    const by = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
    const end = { Home: 0, End: n() - 1 }[e.key];
    if (by === undefined && end === undefined) return;
    e.preventDefault();
    setAt(end ?? Math.min(n() - 1, Math.max(0, (at() ?? (by! > 0 ? -1 : n())) + by!)));
  };
  /** A strip: its height, what is drawn on it, and the marks and the week pointed at across it. */
  const Strip = (p: { h: number; label: string; tags?: boolean; children: JSX.Element }) => (
    <svg class="wn-svg" width={w()} height={p.h} viewBox={`0 0 ${w()} ${p.h}`} role="img" aria-label={p.label}>
      <Show when={at() !== null}>
        <rect class="wn-at" x={x(at()!) - step() / 2} width={step()} y={0} height={p.h} />
      </Show>
      {p.children}
      <For each={MARKS}>
        {(_, k) => (
          <Show when={s().marks[k()] !== null}>
            <line class="wn-mark" x1={x(s().marks[k()]!)} x2={x(s().marks[k()]!)} y1={p.tags ? 34 : 0} y2={p.h} />
          </Show>
        )}
      </For>
    </svg>
  );
  const Lines = (p: { of: number[]; y: (v: number) => number; show: (v: number) => string }) => (
    <For each={p.of}>
      {(v) => (
        <>
          <line class="wn-grid" x1={LEFT} x2={w() - RIGHT} y1={p.y(v)} y2={p.y(v)} />
          <text class="wn-tick" x={LEFT - 6} y={p.y(v) + 4} text-anchor="end">
            {p.show(v)}
          </text>
        </>
      )}
    </For>
  );
  // Price.
  const H = 300;
  const range = createMemo(() => {
    const [lo, hi] = [Math.min(...s().prices.map((p) => p[2]), ...s().average.filter((a) => a !== null)), Math.max(...s().prices.map((p) => p[1]))];
    return { lo, hi };
  });
  /** A price many times over is drawn by its ratios: its beginning would lie flat otherwise. */
  const log = () => range().hi > range().lo * 4;
  const scaled = (v: number) => (log() ? Math.log(v) : v);
  const py = (v: number) => H - 8 - ((scaled(v) - scaled(range().lo)) / (scaled(range().hi) - scaled(range().lo) || 1)) * (H - 50);
  /** The marks' names, two rows of them so that near ones do not meet. */
  const tags = createMemo(() => {
    let free = [-Infinity, -Infinity];
    return MARKS.flatMap((name, k) => {
      const m = s().marks[k];
      if (m === null || m === undefined) return [];
      const width = name.length * 7.5 + 10;
      const left = Math.min(w() - width - 1, Math.max(1, x(m) - width / 2));
      const row = left > free[0]! ? 0 : 1;
      free = free.map((f, i) => (i === row ? left + width + 3 : f));
      return [{ name, left, width, row }];
    });
  });
  // Volume.
  const most = createMemo(() => Math.max(1, ...s().volume));
  const vy = (v: number) => 100 - (v / most()) * 84;
  // The market.
  const by = (v: number) => 112 - (v / 100) * 104;
  const four = createMemo(() => Math.max(1, ...props.market.flatMap((m) => (m ? [m.up4, m.down4] : []))));
  const fy = (v: number) => 60 - (v / four()) * 56;
  // Growth: a figure over 100 in a strip of its own height; the tallest are cut and say what they are.
  const cap = createMemo(() => Math.min(150, Math.max(25, ...growth().rows.flatMap((g) => [g.sales, g.profit]).filter((v) => v !== null).map(Math.abs))));
  const down = createMemo(() => growth().rows.some((g) => (g.sales ?? 0) <= -0.5 || (g.profit ?? 0) <= -0.5));
  const zero = () => (down() ? 82 : 128);
  const gy = (v: number) => zero() - (Math.max(-cap(), Math.min(cap(), v)) / cap()) * (v < 0 ? 44 : zero() - 18);
  const gap = createMemo(() => Math.min(...growth().rows.map((g, i, l) => (i ? (g.at - l[i - 1]!.at) * step() : Infinity)), 1e6));
  const barW = () => Math.max(2, Math.min(18, gap() / 2 - 3));
  const Bar = (p: { g: Growth & { at: number }; of: 'sales' | 'profit' }) => {
    const v = () => p.g[p.of];
    const left = () => x(p.g.at) + (p.of === 'sales' ? -barW() - 1 : 1);
    return (
      <Show when={v() !== null}>
        <rect class={`${p.of === 'sales' ? 'w' : 'l'} ${p.g.source === 'real' ? '' : 'est'}`} x={left()} width={barW()} y={Math.min(gy(v()!), zero())} height={Math.max(1, Math.abs(gy(v()!) - zero()))} />
        <Show when={gap() >= 52}>
          <text class="wn-val" x={left() + barW() / 2 + (p.of === 'sales' ? -3 : 3)} y={v()! <= -0.5 ? gy(v()!) + 13 : gy(v()!) - 5} text-anchor="middle">
            {v()! > 999.5 ? '999+' : pct0(v()).replace('%', '')}
          </text>
        </Show>
      </Show>
    );
  };
  const read = (): string[] => {
    const i = at();
    if (i === null) return [];
    const [p, m, g] = [s().prices[i]!, props.market[i], growth().rows.filter((g) => g.at === i)];
    return [
      tlf('Open {0}, high {1}, low {2}, close {3}', ...p.map(money)),
      ...(s().average[i] === null ? [] : [tlf('30-week average {0}', money(s().average[i]!))]),
      s().pivots[i] ? tlf('volume {0}, {1} pocket pivots', short(s().volume[i]!), s().pivots[i]!) : tlf('volume {0}', short(s().volume[i]!)),
      ...(m ? [tlf('stocks above 20-day {0}, 50-day {1}, 200-day {2}', pct0(m.above20), pct0(m.above50), pct0(m.above200)), tlf('up 4% {0} a day, down 4% {1}', m.up4.toFixed(0), m.down4.toFixed(0))] : []),
      ...g.map((g) => tlf(growth().by === 'quarter' ? 'results of the quarter to {0}: sales {1}, profit {2} ({3})' : 'results of the year to {0}: sales {1}, profit {2} ({3})', dayWords(g.end), growthTxt(g.sales), growthTxt(g.profit), tl(sourceWords[g.source]))),
    ];
  };
  return (
    <div class="wn-strips" ref={box} tabIndex={0} role="group" aria-label={tl('The weeks of this trend. Left and right move from week to week')} onPointerMove={point} onPointerDown={point} onPointerLeave={(e) => e.pointerType === 'mouse' && setAt(null)} onKeyDown={keys} onBlur={() => setAt(null)}>
      <div class="wn-read" aria-live="polite">
        <Show when={at() !== null} fallback={<span class="el-dim">{tl('Point at a week to read it on every strip')}</span>}>
          <b>{tlf('Week to {0}', dayWords(s().days[at()!]!))}</b> {read().join(' · ')}
        </Show>
      </div>
      <h5>{tl('Price')}</h5>
      <span class="wn-keys">
        <Swatch c="avg">{tl('30-week average')}</Swatch>
        <Show when={log()}>
          <span class="el-dim">{tl('drawn by ratio: each doubling is as tall as the last')}</span>
        </Show>
      </span>
      <Strip h={H} tags label={tl('Weekly candles with the 30-week average')}>
        <Lines of={log() ? logTicks(range().lo, range().hi) : ticks(range().lo, range().hi)} y={py} show={money} />
        <For each={s().prices}>
          {([o, h, l, c], i) => (
            <g class={c >= o ? 'up' : 'down'}>
              <line x1={x(i())} x2={x(i())} y1={py(h)} y2={py(l)} />
              <rect x={x(i()) - wide() / 2} width={wide()} y={py(Math.max(o, c))} height={Math.max(1, Math.abs(py(o) - py(c)))} />
            </g>
          )}
        </For>
        <path class="wn-line avg" d={linePath(s().average, x, py)} />
        <For each={tags()}>
          {(t) => (
            <g class="wn-tag">
              <rect x={t.left} y={t.row * 17 + 1} width={t.width} height={15} rx={2} />
              <text x={t.left + t.width / 2} y={t.row * 17 + 12.5} text-anchor="middle">
                {tl(t.name)}
              </text>
            </g>
          )}
        </For>
      </Strip>
      <h5>{tl('Volume and pocket pivots')}</h5>
      <span class="wn-keys">
        <Swatch c="w">{tl('Week with a pocket pivot')}</Swatch>
        <Swatch c="rest">{tl('Other weeks')}</Swatch>
        <span class="el-dim">{tl('by the Screener’s rule, over the 50-day average only: the chart’s indicator can mark more')}</span>
      </span>
      <Strip h={102} label={tl('Weekly volume, the weeks with a pocket pivot marked')}>
        <For each={s().volume}>
          {(v, i) => (
            <>
              <rect class={s().pivots[i()] ? 'w' : 'rest'} x={x(i()) - wide() / 2} width={wide()} y={vy(v)} height={Math.max(0.5, 100 - vy(v))} />
              <Show when={s().pivots[i()]}>
                <circle class="w" cx={x(i())} cy={vy(v) - 8} r={Math.min(3.5, Math.max(1.5, step() / 2))} />
              </Show>
            </>
          )}
        </For>
      </Strip>
      <h5>{tl('Market: stocks above their averages')}</h5>
      <span class="wn-keys">
        <Swatch c="d20">{tl('20-day')}</Swatch>
        <Swatch c="d50">{tl('50-day')}</Swatch>
        <Swatch c="d200">{tl('200-day')}</Swatch>
      </span>
      <Strip h={116} label={tl('The share of stocks above their 20, 50 and 200-day averages')}>
        <Lines of={[25, 50, 75]} y={by} show={(v) => `${v}%`} />
        <path class="wn-line d200" d={linePath(props.market.map((m) => m?.above200 ?? null), x, by)} />
        <path class="wn-line d50" d={linePath(props.market.map((m) => m?.above50 ?? null), x, by)} />
        <path class="wn-line d20" d={linePath(props.market.map((m) => m?.above20 ?? null), x, by)} />
      </Strip>
      <h5>{tl('Market: stocks moving 4% or more in a day')}</h5>
      <span class="wn-keys">
        <Swatch c="w">{tl('Up 4%')}</Swatch>
        <Swatch c="l">{tl('Down 4%')}</Swatch>
        <span class="el-dim">{tl('the week’s average')}</span>
      </span>
      <Strip h={120} label={tl('Stocks up and down 4% or more a day')}>
        <text class="wn-tick" x={LEFT - 6} y={34} text-anchor="end">{tl('up')}</text>
        <text class="wn-tick" x={LEFT - 6} y={94} text-anchor="end">{tl('down')}</text>
        <For each={props.market}>
          {(m, i) => (
            <Show when={m}>
              <rect class="w" x={x(i()) - wide() / 2} width={wide()} y={fy(m!.up4)} height={Math.max(0, 59.5 - fy(m!.up4))} />
              <rect class="l" x={x(i()) - wide() / 2} width={wide()} y={60.5} height={Math.max(0, 59.5 - fy(m!.down4))} />
            </Show>
          )}
        </For>
      </Strip>
      <h5>{tl(growthTitle(growth().by))}</h5>
      <Show when={growth().rows.length} fallback={<p class="el-dim sp-note">{tl('No results of this company are kept for this time.')}</p>}>
        <span class="wn-keys">
          <Swatch c="w">{tl('Sales')}</Swatch>
          <Swatch c="l">{tl('Profit')}</Swatch>
          <Show when={growth().rows.some((g) => g.source !== 'real')}>
            <Swatch c="est">{tl('Paler: the day is estimated, or not known and drawn when results were due')}</Swatch>
          </Show>
        </span>
        <Strip h={146} label={tl('Growth of sales and profit on the year before')}>
          <line class="wn-zero" x1={LEFT} x2={w() - RIGHT} y1={zero()} y2={zero()} />
          <For each={growth().rows}>
            {(g) => (
              <>
                <Bar g={g} of="sales" />
                <Bar g={g} of="profit" />
              </>
            )}
          </For>
        </Strip>
      </Show>
    </div>
  );
}

function Weeks(props: { s: Story; market: (MarketWeek | null)[] }) {
  const s = () => props.s;
  const growth = () => ({ by: growthOf(s()).by, rows: placed(s(), growthOf(s()).rows) });
  const mark = (i: number) => MARKS.filter((_, k) => s().marks[k] === i).map((m) => tl(m)).join(' ');
  const blank = (v: number | null | undefined, f: (v: number) => string) => (v === null || v === undefined ? '' : f(v));
  return (
    <div class="el-scroll wn-weeks">
      <table class="el-table">
        <thead>
          <tr>
            <For each={['Week to', '', 'Open', 'High', 'Low', 'Close', '30-week average', 'Volume', 'Pocket pivots', 'Above 20-day', 'Above 50-day', 'Above 200-day', 'Up 4% a day', 'Down 4% a day', growth().by === 'quarter' ? 'Sales, quarter' : 'Sales, full year', growth().by === 'quarter' ? 'Profit, quarter' : 'Profit, full year']}>{(h) => <th scope="col" aria-label={h ? undefined : tl('Stage')}>{tl(h)}</th>}</For>
          </tr>
        </thead>
        <tbody>
          <For each={s().days}>
            {(d, i) => {
              const m = () => props.market[i()];
              const g = () => growth().rows.find((g) => g.at === i());
              return (
                <tr classList={{ 'sp-control': mark(i()) !== '' }}>
                  <th scope="row">{dayWords(d)}</th>
                  <td>{mark(i())}</td>
                  <For each={s().prices[i()]}>{(p) => <td>{money(p)}</td>}</For>
                  <td>{blank(s().average[i()], money)}</td>
                  <td>{num(s().volume[i()]!)}</td>
                  <td>{s().pivots[i()]}</td>
                  <td>{blank(m()?.above20, pct0)}</td>
                  <td>{blank(m()?.above50, pct0)}</td>
                  <td>{blank(m()?.above200, pct0)}</td>
                  <td>{blank(m()?.up4, (v) => v.toFixed(0))}</td>
                  <td>{blank(m()?.down4, (v) => v.toFixed(0))}</td>
                  <td>{blank(g()?.sales, growthTxt)}</td>
                  <td>{blank(g()?.profit, growthTxt)}</td>
                </tr>
              );
            }}
          </For>
        </tbody>
      </table>
    </div>
  );
}
