/**
 * Seasonality: the linked chart's market (or one picked here) as a map of its
 * returns — years down, months or quarters across, each cell coloured by how
 * far it rose or fell — or its years alone with a bar chart. Summary rows on
 * top (average and win rate unless others are picked), the compound yearly
 * growth under it, and against NIFTY 50 as excess returns where asked. A cell
 * clicked frames its period on the linked chart.
 *
 * Its maths are lib/seasonality's, its days lib/seasonality-data's; the
 * settings are kept on the panel, read by `readSsn`.
 */
import { createMemo, createResource, createSignal, For, Show, type JSX } from 'solid-js';
import { Segmented } from '../components/controls';
import { setOverlay, setShownPattern, setShownTrades } from '../app/ui';
import { Icon } from '../lib/icons';
import { tl } from '../lib/i18n';
import { parseMarket, symbolOf } from '../lib/markets';
import { BENCHMARK, dailyHistory } from '../lib/seasonality-data';
import {
  byKey,
  cagr,
  columnScale,
  excess,
  inSpan,
  nextSort,
  pct,
  periodName,
  periods,
  readSsn,
  rowsOf,
  slotLabel,
  slots,
  sortRows,
  stat,
  STATS,
  storedSsn,
  stretch,
  tipOf,
  tone,
  tzOf,
  whole,
  type Period,
  type Row,
  type Span,
  type SsnSettings,
  type StatId,
  type Unit,
} from '../lib/seasonality';
import { activate, tabsOf, type ChartPanelState, type SeasonalityPanelState } from '../workspace/model';
import { doc, focusPanel, marketOf, patchPanel, setPanelMarket, setPanelTimeframe, targetChart, update } from '../workspace/store';
import './seasonality.css';

const VIEWS: { id: Unit; label: string; tip: string }[] = [
  { id: 'month', label: 'Monthly', tip: 'Years down, months across, and each year’s return' },
  { id: 'quarter', label: 'Quarterly', tip: 'Years down, quarters across, and each year’s return' },
  { id: 'year', label: 'Yearly', tip: 'Each calendar year’s return, with a bar chart' },
];
const SPANS: { id: Span; label: string }[] = [
  { id: 'last5', label: 'Last 5 years' },
  { id: 'last10', label: 'Last 10 years' },
  { id: 'last15', label: 'Last 15 years' },
  { id: 'all', label: 'All years' },
  { id: 'custom', label: 'From – to…' },
];
const DAY = 86_400_000;

/** The info button's words: how the summary rows read together. */
const HOW_TO_READ =
  'How to read it: a month with a high win rate, a positive median and a low std dev is a reliable seasonal tendency. A positive average with a low win rate usually means one or two big years are doing all the work. Summary rows look down each column (that month across the years shown); the running period and the first period are left out.';

const price = (v: number) => v.toLocaleString('en-IN', { maximumFractionDigits: v >= 1000 ? 2 : 4 });
/** A cell's figure: a signed per cent, without the sign of per cent (the header says it). */
const cellText = (v: number | null, d: number) => (v == null ? '' : pct(v, d).replace('%', ''));

/** A cell's colour: the theme's bull or bear mixed into the panel's surface, by strength. */
function shade(t: number): JSX.CSSProperties | undefined {
  if (!t) return undefined;
  const mix = Math.round(8 + Math.abs(t) * 34);
  const bg = `color-mix(in oklab, var(${t > 0 ? '--bull' : '--bear'}) ${mix}%, var(--surface))`;
  // Its figure black or white on the shade, whichever reads (styles.css --bw): the theme's text fell under 4.5:1 on a strong one.
  return { background: bg, color: `color(from ${bg} srgb var(--bw) var(--bw) var(--bw))` };
}

export function SeasonalityPanel(props: { panel: SeasonalityPanelState }) {
  const id = props.panel.id;
  const market = () => marketOf(props.panel);
  const unit = () => props.panel.view;
  const s = createMemo(() => readSsn(props.panel.ssn));
  const set = (patch: Partial<SsnSettings>) => patchPanel(id, { ssn: storedSsn({ ...s(), ...patch }) });
  const tz = () => tzOf(market());
  const [opts, setOpts] = createSignal(false);
  const [how, setHow] = createSignal(false);

  const [bars] = createResource(() => (parseMarket(market()) ? market() : null), dailyHistory);
  const [benchBars] = createResource(() => (s().bench ? BENCHMARK : null), (m) => dailyHistory(m).catch(() => null));

  const allRows = createMemo((): Row[] => (bars.error || !bars() ? [] : rowsOf(bars()!, unit(), tz(), Date.now())));
  const years = createMemo(() => allRows().map((r) => r.year));
  const spanRows = createMemo(() => inSpan(allRows(), s().span, s().from, s().to));
  /** NIFTY 50's periods by key, for the cells and for the years, where asked. */
  const bench = createMemo(() => {
    const b = s().bench ? benchBars() : null;
    if (!b) return null;
    const btz = tzOf(BENCHMARK);
    return { cells: unit() === 'year' ? null : byKey(periods(b, unit(), btz, Date.now())), years: byKey(periods(b, 'year', btz, Date.now())) };
  });
  const benchOn = () => !!bench();
  const cellBench = (p: Period | null) => (p?.unit === 'year' ? (bench()?.years ?? null) : (bench()?.cells ?? null));
  /** What a cell shows: its return, or its return less NIFTY's. */
  const value = (p: Period | null): number | null => (!p ? null : benchOn() ? excess(p, cellBench(p)) : p.ret);
  const rows = createMemo(() => sortRows(spanRows(), s().sort, unit(), value));
  const n = () => slots(unit());
  /** Columns: each slot, then -1 for the year. */
  const cols = createMemo(() => [...Array.from({ length: n() }, (_, i) => i), -1]);
  const cellOf = (r: Row, col: number) => (col < 0 ? r.total : (r.cells[col] ?? null));
  const scales = createMemo(() => {
    const out = new Map<number, number>();
    for (const c of cols()) {
      const u: Unit = c < 0 ? 'year' : unit();
      out.set(c, s().scale === 'fixed' ? (s().clamp / 100) * stretch(u) : columnScale(rows().map((r) => value(cellOf(r, c))).filter((v): v is number => v != null)));
    }
    return out;
  });
  const growth = createMemo(() => cagr(spanRows()));
  const benchGrowth = createMemo(() => {
    const b = s().bench ? benchBars() : null;
    if (!b || !growth()) return null;
    const g = growth()!;
    return cagr(inSpan(rowsOf(b, 'year', tzOf(BENCHMARK), Date.now()), 'custom', g.from, g.to));
  });

  /** A summary figure over a column's whole periods. */
  const summary = (id: StatId, col: number) => {
    const xs = rows().map((r) => cellOf(r, col)).filter(whole).map(value).filter((v): v is number => v != null);
    return { v: stat(id, xs), n: xs.length };
  };
  const summaryText = (id: StatId, v: number | null) => (v == null ? '–' : id === 'win' ? `${Math.round(v * 100)}%` : cellText(v, s().decimals));
  const summaryTone = (id: StatId, v: number | null, col: number) => (v == null || id === 'std' ? 0 : id === 'win' ? tone(v - 0.5, 0.5) : tone(v, scales().get(col) ?? 0));
  const colName = (col: number) => (col < 0 ? tl('Total') : slotLabel(unit(), col));
  /** A header's label: a month to its first letter where the panel is narrow. */
  const colLabel = (col: number) => {
    const name = colName(col);
    return unit() === 'month' ? (
      <>
        {name.slice(0, 1)}
        <span class="ssn-hx">{name.slice(1)}</span>
      </>
    ) : (
      name
    );
  };
  const summaryTip = (id: StatId, col: number, count: number) => {
    const st = STATS.find((x) => x.id === id)!;
    return `${tl(st.label)} · ${colName(col)}: ${tl(st.tip)}${benchOn() ? ' (excess over NIFTY 50)' : ''} — ${count} whole ${count === 1 ? 'period' : 'periods'}, the first and the running one left out`;
  };

  const sortBy = (col: number) => set({ sort: nextSort(s().sort, unit(), col) });
  const sortMark = (col: number) => {
    const so = s().sort;
    return so && so.unit === unit() && so.col === col ? (so.dir === 'desc' ? '▼' : '▲') : '';
  };

  /** The linked chart (or the one in use) framing the period: the days of a recent one, weeks or months of an older. */
  const goTo = (p: Period) => {
    const charts = Object.values(doc.panels).filter((c): c is ChartPanelState => c.type === 'chart' && !c.tpo);
    const linked = props.panel.link ? charts.find((c) => c.link === props.panel.link) : undefined;
    const used = targetChart();
    const chart = linked ?? (used && !used.tpo ? used : charts[0]);
    if (!chart) return;
    const age = Date.now() - p.firstT;
    const timeframe = p.unit !== 'year' && age < 400 * DAY ? '1d' : age < 9 * 365 * DAY ? '1w' : '1M';
    const css = getComputedStyle(document.documentElement);
    // The theme's bull or bear as the chart reads a colour (#rrggbb), the fill faint over the candles.
    const own = css.getPropertyValue(p.ret >= 0 ? '--bull' : '--bear').trim();
    const color = /^#[0-9a-f]{6}$/i.test(own) ? own : p.ret >= 0 ? '#aafd35' : '#ff4d5f';
    const tabs = tabsOf(doc.root, chart.id);
    if (tabs && tabs.active !== chart.id) update((d) => activate(d, tabs.id, chart.id));
    setShownPattern(null);
    setShownTrades({
      market: market(),
      timeframe,
      from: p.firstT,
      to: p.lastT,
      parts: [{ kind: 'rect', points: [{ time: p.firstT, price: p.high }, { time: p.lastT, price: p.low }], label: null, style: { color, fill: `${color}1f`, fillOn: true } }],
      title: `${symbolOf(market())} · ${periodName(p)}`,
      summary: `${pct(p.ret, 2)}${p.partial ? ' so far' : ''}`,
      tone: p.ret > 0 ? 'bull' : p.ret < 0 ? 'bear' : '',
    });
    if (marketOf(chart) !== market()) setPanelMarket(chart.id, market());
    setPanelTimeframe(chart.id, timeframe);
    focusPanel(chart.id);
  };

  const cell = (p: Period | null, col: number, extra = '') => {
    const v = () => value(p);
    return (
      <td
        class={`ssn-c${extra}`}
        classList={{ 'ssn-now': !!p?.partial && s().current, 'ssn-first': !!p && (p.first || p.gap), 'ssn-none': !p }}
        style={shade(tone(v(), scales().get(col) ?? 0))}
        data-tip={p ? tipOf(p, tz(), price, cellBench(p)) : undefined}
        onClick={() => p && goTo(p)}
      >
        <span class="ssn-v">{cellText(v(), s().decimals)}</span>
      </td>
    );
  };

  const header = () => (
    <div class="toolbar ssn-bar">
      <button class="tb ssn-sym" data-tip="Change the symbol: on a linked panel, the whole link group follows" onClick={() => setOverlay({ kind: 'symbol', panelId: id, initial: '' })}>
        <b>{symbolOf(market())}</b>
        <Icon name="search" size={10} />
      </button>
      <Segmented class="ssn-views" items={VIEWS.map((v) => ({ id: v.id, label: tl(v.label), tip: v.tip }))} value={unit()} onChange={(view) => patchPanel(id, { view })} label={tl('View')} />
      <select class="ssn-sel" aria-label={tl('Years shown')} value={s().span} onChange={(e) => set({ span: e.currentTarget.value as Span })}>
        <For each={SPANS}>{(o) => <option value={o.id}>{tl(o.label)}</option>}</For>
      </select>
      <Show when={s().span === 'custom'}>
        <select class="ssn-sel ssn-yr" aria-label={tl('From year')} value={s().from ?? years()[years().length - 1] ?? ''} onChange={(e) => set({ from: Number(e.currentTarget.value) })}>
          <For each={[...years()].reverse()}>{(y) => <option value={y}>{y}</option>}</For>
        </select>
        <select class="ssn-sel ssn-yr" aria-label={tl('To year')} value={s().to ?? years()[0] ?? ''} onChange={(e) => set({ to: Number(e.currentTarget.value) })}>
          <For each={years()}>{(y) => <option value={y}>{y}</option>}</For>
        </select>
      </Show>
      <button class="tb" classList={{ on: s().bench }} aria-pressed={s().bench} data-tip="Against NIFTY 50: each cell its return less NIFTY 50’s over the same period, in percentage points" onClick={() => set({ bench: !s().bench })}>
        {tl('vs NIFTY')}
      </button>
      <button class="tb" classList={{ on: opts() }} aria-expanded={opts()} data-tip="Summary rows, colours, values and decimals" onClick={() => setOpts(!opts())}>
        <Icon name="settings" size={11} />
        <span class="ssn-lbl">{tl('Options')}</span>
      </button>
      {/* Hovered or focused, the tooltip; tapped (a phone has no hover), the same words under the toolbar. */}
      <button class="tb ssn-how" classList={{ on: how() }} aria-expanded={how()} data-tip={HOW_TO_READ} onClick={() => setHow(!how())}>
        <Icon name="info" size={12} />
      </button>
    </div>
  );

  const options = () => (
    <div class="ssn-opts">
      <div class="ssn-opt">
        <span class="ssn-ol">{tl('Summary')}</span>
        <div class="ssn-chips">
          <For each={STATS}>
            {(st) => (
              <button
                class="ssn-chip"
                classList={{ on: s().stats.includes(st.id) }}
                aria-pressed={s().stats.includes(st.id)}
                data-tip={st.tip}
                onClick={() => set({ stats: STATS.map((x) => x.id).filter((x) => (x === st.id ? !s().stats.includes(x) : s().stats.includes(x))) })}
              >
                {tl(st.label)}
              </button>
            )}
          </For>
        </div>
      </div>
      <div class="ssn-opt">
        <span class="ssn-ol">{tl('Colours')}</span>
        <Segmented
          items={[
            { id: 'column' as const, label: tl('Per column'), tip: 'Each column against its own spread: the strongest tenth of its moves at full colour' },
            { id: 'fixed' as const, label: tl('Fixed ±'), tip: 'One scale for every cell: full colour at ± this % a month, √3 times it a quarter and √12 times it a year' },
          ]}
          value={s().scale}
          onChange={(scale) => set({ scale })}
        />
        <Show when={s().scale === 'fixed'}>
          <input
            class="dinput ssn-num"
            type="number"
            min="0.5"
            max="100"
            step="0.5"
            aria-label={tl('Full colour at ± % a month')}
            data-tip="Full colour at ± this % a month"
            value={s().clamp}
            onChange={(e) => {
              const v = Number(e.currentTarget.value);
              if (Number.isFinite(v) && v >= 0.5 && v <= 100) set({ clamp: v });
            }}
          />
          <span class="dim">%</span>
        </Show>
      </div>
      <div class="ssn-opt">
        <span class="ssn-ol">{tl('Values')}</span>
        <Segmented
          items={[
            { id: 'auto' as const, label: tl('Auto'), tip: 'Written where the panel is wide enough, colours only where it is not' },
            { id: 'on' as const, label: tl('Show'), tip: 'Always written: a narrow panel scrolls sideways' },
            { id: 'off' as const, label: tl('Colours only'), tip: 'Colours alone: hover a cell for its figures' },
          ]}
          value={s().values}
          onChange={(values) => set({ values })}
        />
      </div>
      <div class="ssn-opt">
        <span class="ssn-ol">{tl('Decimals')}</span>
        <Segmented items={[0, 1, 2].map((d) => ({ id: d as 0 | 1 | 2, label: String(d) }))} value={s().decimals} onChange={(decimals) => set({ decimals })} />
      </div>
      <label class="ssn-opt ssn-check" data-tip="The period still running drawn with a dashed outline">
        <input type="checkbox" checked={s().current} onChange={(e) => set({ current: e.currentTarget.checked })} />
        {tl('Outline the running period')}
      </label>
    </div>
  );

  const growthLine = () => (
    <Show when={growth()}>
      {(g) => (
        <div class="ssn-foot">
          <span data-tip="Compound yearly growth over the years shown: from the close before the first to the last close">
            {tl('CAGR')} {g().from === g().to ? g().from : `${g().from}–${g().to}`} <span class="dim">({g().years.toFixed(1)} {tl('yrs')})</span>{' '}
            <b class={g().value >= 0 ? 'bull' : 'bear'}>{pct(g().value, 2)}</b>
          </span>
          <Show when={benchGrowth()}>
            {(b) => (
              <span>
                {tl('NIFTY 50')} <b class={b().value >= 0 ? 'bull' : 'bear'}>{pct(b().value, 2)}</b>
              </span>
            )}
          </Show>
          <span class="dim ssn-hint">{benchOn() ? tl('Cells: excess over NIFTY 50, % pts') : tl('Cells: return, %')} · {tl('click a cell to see it on the chart')}</span>
        </div>
      )}
    </Show>
  );

  const grid = () => (
    <div class="ssn-scroll">
      <table class="ssn-grid">
        <thead>
          <tr>
            <th class="ssn-y">
              <button class="ssn-h" data-tip="Newest year first" onClick={() => set({ sort: null })}>
                {tl('Year')}
              </button>
            </th>
            <For each={cols()}>
              {(c) => (
                <th classList={{ 'ssn-tot': c < 0 }}>
                  <button class="ssn-h" data-tip={`Sort by ${c < 0 ? 'the year’s return' : slotLabel(unit(), c)}: highest first, again for lowest first, again for newest year first`} onClick={() => sortBy(c)}>
                    {colLabel(c)}
                    <span class="ssn-arrow">{sortMark(c)}</span>
                  </button>
                </th>
              )}
            </For>
          </tr>
        </thead>
        <Show when={s().stats.length}>
          <tbody class="ssn-sum">
            <For each={STATS.filter((x) => s().stats.includes(x.id))}>
              {(st) => (
                <tr>
                  <th class="ssn-y" scope="row" data-tip={st.tip}>
                    <span class="ssn-long">{tl(st.label)}</span>
                    <span class="ssn-short">{tl(st.short)}</span>
                  </th>
                  <For each={cols()}>
                    {(c) => {
                      const r = createMemo(() => summary(st.id, c));
                      return (
                        <td class="ssn-c" classList={{ 'ssn-tot': c < 0 }} style={shade(summaryTone(st.id, r().v, c))} data-tip={summaryTip(st.id, c, r().n)}>
                          <span class="ssn-v">{summaryText(st.id, r().v)}</span>
                        </td>
                      );
                    }}
                  </For>
                </tr>
              )}
            </For>
          </tbody>
        </Show>
        <tbody>
          <For each={rows()}>
            {(r) => (
              <tr>
                <th class="ssn-y" scope="row">
                  {r.year}
                </th>
                <For each={cols()}>{(c) => cell(cellOf(r, c), c, c < 0 ? ' ssn-tot' : '')}</For>
              </tr>
            )}
          </For>
        </tbody>
      </table>
    </div>
  );

  /** The years alone: a tile each, a bar chart of them, and the summary. */
  const yearly = () => {
    const chrono = createMemo(() => [...spanRows()].sort((a, b) => a.year - b.year).filter((r) => r.total));
    const top = createMemo(() => Math.max(0, ...chrono().map((r) => value(r.total) ?? 0)));
    const bottom = createMemo(() => Math.max(0, ...chrono().map((r) => -(value(r.total) ?? 0))));
    const span = () => top() + bottom() || 1;
    return (
      <div class="ssn-years">
        <Show when={s().stats.length}>
          <div class="ssn-stats">
            <For each={STATS.filter((x) => s().stats.includes(x.id))}>
              {(st) => {
                const r = createMemo(() => summary(st.id, -1));
                return (
                  <span class="ssn-stat" data-tip={summaryTip(st.id, -1, r().n)}>
                    {tl(st.label)} <b classList={{ 'ssn-pos': summaryTone(st.id, r().v, -1) > 0, 'ssn-neg': summaryTone(st.id, r().v, -1) < 0 }}>{summaryText(st.id, r().v)}</b>
                  </span>
                );
              }}
            </For>
          </div>
        </Show>
        <div class="ssn-chart" role="img" aria-label={tl('Yearly returns, oldest to newest')} style={{ '--ssn-top': `${(top() / span()) * 100}%` }}>
          <For each={chrono()}>
            {(r) => {
              const v = () => value(r.total) ?? 0;
              return (
                <div class="ssn-col" data-tip={r.total ? tipOf(r.total, tz(), price, cellBench(r.total)) : undefined} onClick={() => r.total && goTo(r.total)}>
                  <div class="ssn-plot">
                  <div class="ssn-up">
                    <Show when={v() > 0}>
                      <i class="ssn-b ssn-bu" classList={{ 'ssn-now': !!r.total?.partial && s().current }} style={{ height: `${(v() / (top() || 1)) * 100}%` }} />
                    </Show>
                  </div>
                  <div class="ssn-dn">
                    <Show when={v() < 0}>
                      <i class="ssn-b ssn-bd" classList={{ 'ssn-now': !!r.total?.partial && s().current }} style={{ height: `${(-v() / (bottom() || 1)) * 100}%` }} />
                    </Show>
                  </div>
                  </div>
                  <span class="ssn-bl">{String(r.year).slice(2)}</span>
                </div>
              );
            }}
          </For>
        </div>
        <div class="ssn-tiles">
          <For each={rows()}>
            {(r) => (
              <button
                class="ssn-tile"
                classList={{ 'ssn-now': !!r.total?.partial && s().current, 'ssn-first': !!r.total && (r.total.first || r.total.gap) }}
                style={shade(tone(value(r.total), scales().get(-1) ?? 0))}
                data-tip={r.total ? tipOf(r.total, tz(), price, cellBench(r.total)) : undefined}
                onClick={() => r.total && goTo(r.total)}
              >
                <span class="ssn-ty">{r.year}</span>
                <b>{value(r.total) == null ? '–' : pct(value(r.total), s().decimals)}</b>
              </button>
            )}
          </For>
        </div>
        <div class="ssn-sortrow">
          <button class="tb" data-tip="Tiles by the year’s return: highest first, again for lowest first, again for newest first" onClick={() => sortBy(-1)}>
            {tl('Sort by return')} <span class="ssn-arrow">{sortMark(-1)}</span>
          </button>
        </div>
      </div>
    );
  };

  return (
    <div class={`panelcol ssn ssn-${unit()} ssn-vals-${s().values}`}>
      {header()}
      <Show when={how()}>
        <p class="ssn-note ssn-hownote">{tl(HOW_TO_READ)}</p>
      </Show>
      <Show when={opts()}>{options()}</Show>
      <Show when={parseMarket(market())} fallback={<div class="empty">{tl('Seasonality reads one market, not a ratio: pick a symbol.')}</div>}>
        <Show when={!bars.loading || bars()} fallback={<div class="empty">{tl('Reading')} {symbolOf(market())}{tl('’s daily closes…')}</div>}>
          <Show when={!bars.error} fallback={<div class="empty warn">{tl('Closes not loaded:')} {String((bars.error as Error)?.message ?? bars.error)}</div>}>
            <Show when={spanRows().length} fallback={<div class="empty">{tl('No daily closes for these years.')}</div>}>
              <div class="ssn-body">
                <Show when={s().bench && benchBars.state === 'ready' && !benchBars()}>
                  <div class="ssn-note warn">{tl('NIFTY 50’s closes could not be read: showing plain returns.')}</div>
                </Show>
                {unit() === 'year' ? yearly() : grid()}
                {growthLine()}
              </div>
            </Show>
          </Show>
        </Show>
      </Show>
    </div>
  );
}
