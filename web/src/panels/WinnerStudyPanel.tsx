/**
 * Deep Dive (once Winner Study): any stock's trends over its 30-week average, all the years
 * kept, on the app's own chart (ChartPanel, with its trends layer on), and
 * beside it how the stock behaves, a trend's setup day, every trend in a table
 * and the owner's own tags and notes. The list is the newest Winners study's;
 * without one, any stock is searched for. "Train my eye" is ./WinnerEye.
 */
import { MenuGroup, MenuItem } from '../components/Menu';
import { popMenu } from '../lib/pop-menu';
import { batch, createEffect, createMemo, createResource, createSignal, For, on, onCleanup, Show, untrack } from 'solid-js';
import { unwrap } from 'solid-js/store';
import type { ChartPanel } from './ChartPanel';
import { Segmented } from '../components/controls';
import { chartSlot, send } from '../engine/client';
import { chartControllers, controllersChanged, openChartSettings, setOverlay, setStudyKeys } from '../app/ui';
import { useDismiss } from '../lib/dismiss';
import { pointerDrag } from '../lib/drag';
import { clearPref, readPref, writePref } from '../lib/prefs';
import { lazy } from '../lib/lazy';
import { tl, tlf } from '../lib/i18n';
import { symbolOf } from '../lib/markets';
import { dayWords } from '../lib/studies';
import { themeDefault } from '../lib/themes';
import { limitOf, restOf, styleOf, TREND_ITEMS, trendColour, trendOn } from '../lib/trend-options';
import { chartOf, type ListedStock, type Mode, NO_FILTER, readStudy, readTrends, STOCK, stocksOf, type Trend } from '../lib/winner-study';
import { caseList, drawnOn, errorText, Refused, stockHistory, waiting } from '../lib/winner-study-live';
import { KINDS, num, signed0 } from '../lib/winners';
import type { ChartPanelState, WinnerStudyPanelState } from '../workspace/model';
import { newPanel } from '../workspace/model';
import { detached, doc, dropDetached, holdDetached, marketOf, patchPanel, setLinkMarket, setPanelMarket, setPanelTimeframe } from '../workspace/store';
import { behaviourFacts, Facts, MyNotes, type ReadNotes, TrendCard, TrendTable } from './winner-study-parts';
import './edgelab.css';
import './winner-study.css';

const WinnerEye = lazy(() => import('./WinnerEye'));
const WinnerExport = lazy(() => import('../components/WinnerExport'));

const DAY = 86_400_000;
const WEEK = 7 * DAY;
const at = (d: string) => Date.parse(`${d}T00:00:00Z`);
/** Rows of the list drawn at first, and by each "more". */
const PAGE = 100;
/** The strips with more ways than one to be drawn. */
const STYLED = TREND_ITEMS.filter((i) => i.styles);
const HEIGHT_KEY = 'winnerStudy.chartHeight';
/** The least the chart is dragged to, and what is left in sight under it (winner-study.css), pixels. */
const CHART_LEAST = 200;
const UNDER_CHART = 90;
/** The Show menu's switches: the same keys as Chart settings → Trends. */
const SHOWN: readonly [key: string, name: string][] = [['trRests', 'Rests'], ['trPivot', 'Pocket pivots'], ['trSnort', 'Bull Snorts'], ['trLoud', 'Above-average volume'], ['trFalse', 'False starts'], ['trBreadth', 'Market breadth'], ['trMovers', '4% movers'], ['trGrowth', 'Sales and profit growth']];

export default function WinnerStudyPanel(props: { panel: WinnerStudyPanelState; chart: typeof ChartPanel }) {
  const id = props.panel.id;
  const chartId = `${id}-chart`;
  /** The stock of the link group it is in; none where it is in none, or the group is on an index or a coin. */
  const linked = () => (props.panel.link && STOCK.test(marketOf(props.panel)) ? marketOf(props.panel) : null);
  const kept0 = readStudy(unwrap(props.panel).ws, marketOf(props.panel));
  const group = untrack(linked);
  const first = group && group !== kept0.market ? { ...kept0, market: group, pick: null } : kept0;
  const [mode, setMode] = createSignal<Mode>(first.mode);
  const [pick, setPick] = createSignal(first.pick);
  const [filter, setFilter] = createSignal(first.filter);
  const [parts, setParts] = createSignal({ list: first.list, facts: first.facts, table: first.table });
  const [exporting, setExporting] = createSignal(false);
  // The bar between the chart and its table, dragged: the chart's height, the table whole under it, the two scrolled together. 0 until it is.
  const [tall, setTall] = createSignal(Number(readPref(HEIGHT_KEY)) || 0);
  const keepHeight = () => (tall() ? writePref(HEIGHT_KEY, String(tall())) : clearPref(HEIGHT_KEY));
  /** By so many pixels from now: down is a taller chart, never so tall that nothing under it is left to scroll by. */
  const sizer = () => {
    const from = host!.offsetHeight;
    const page = host!.parentElement!;
    const most = getComputedStyle(page).overflowY === 'auto' ? Math.max(CHART_LEAST, page.clientHeight - UNDER_CHART) : 1600;
    return (by: number) => setTall(Math.round(Math.min(most, Math.max(CHART_LEAST, from + by))));
  };
  let stopSizing: (() => void) | undefined;
  onCleanup(() => stopSizing?.());
  const onSplitKey = (e: KeyboardEvent) => {
    const by = { ArrowUp: -24, ArrowDown: 24 }[e.key];
    if (!by) return;
    e.preventDefault();
    e.stopPropagation();
    sizer()(by);
    keepHeight();
  };
  const [notes, setNotes] = createSignal<ReadNotes | null>(null);
  const [showing, setShowing] = createSignal(false);
  /** The strip whose styles are unfolded in the Show menu. */
  const [styling, setStyling] = createSignal('');
  useDismiss(showing, () => setShowing(false));

  const [cases] = createResource(caseList);
  const list = () => (cases.error ? null : (cases() ?? null));

  // What is typed here is for its chart: a stock's name, a timeframe. In "Train my eye" there is none to change.
  createEffect(() => {
    if (mode() === 'eye') return;
    const keys = { panel: id, chart: chartId };
    setStudyKeys((l) => [...l, keys]);
    onCleanup(() => setStudyKeys((l) => l.filter((k) => k !== keys)));
  });
  // Its chart, kept beside the layout as the training view's is; what is set on it is kept with this panel.
  if (!detached[chartId]) holdDetached({ ...(newPanel('chart') as ChartPanelState), ...first.chart, id: chartId, link: null, market: first.market } as ChartPanelState);
  onCleanup(() => queueMicrotask(() => !doc.panels[id] && !detached[id] && dropDetached(chartId)));
  const chart = () => detached[chartId] as ChartPanelState;
  const market = () => chart()?.market ?? '';
  // None yet: the furthest risen of the list.
  createEffect(() => {
    const l = list();
    if (!market() && l?.cases.length) open(stocksOf(l.cases, NO_FILTER)[0]!);
  });
  const kept = createMemo(() => JSON.stringify({ mode: mode(), market: market(), pick: pick(), ...parts(), filter: filter(), chart: chart() ? chartOf(chart() as unknown as Record<string, unknown>) : {} }));
  createEffect(on(kept, (s) => { const t = setTimeout(() => patchPanel(id, { ws: JSON.parse(s) as unknown }), 400); onCleanup(() => clearTimeout(t)); }, { defer: true }));

  const [history] = createResource(() => market() || null, async (m) => ({ market: m, history: await stockHistory(m) }));
  const h = () => {
    const got = history.error ? undefined : history();
    return got && got.market === market() ? got.history : null;
  };
  /** Its chart is in a bar replay: what this page knows of later is put away. */
  const replaying = createMemo(() => (controllersChanged(), chartControllers.get(chartId)?.replaying?.() ?? false));
  createEffect(() => replaying() && setExporting(false));
  const look = createMemo((): Record<string, string> => ({ ...doc.theme, ...chart()?.chartTheme }));
  const on_ = (k: string) => trendOn(look(), k);
  const set = (k: string, v: string) => patchPanel(chartId, { chartTheme: { ...chart().chartTheme, [k]: v } });
  const read = createMemo(() => { const x = h(); return x ? readTrends(x, limitOf(look()), restOf(look())) : null; });
  /** The trend looked at: the one picked, or the last. */
  const trend = createMemo((): Trend | null => {
    const all = read()?.trends ?? [];
    return all.find((t) => t.start === pick()) ?? all.filter((t) => t.kind !== 'false').at(-1) ?? null;
  });

  // ---------------------------------------------------------------- zoom
  /** The stretch asked for, until the chart has its bars. */
  let host: HTMLDivElement | undefined;
  let aim: { from: number; to: number; deepened: boolean } | null = null;
  const go = () => {
    const x = untrack(h);
    if (!x) return;
    const t = untrack(trend);
    aim =
      untrack(mode) === 'trend' && t
        ? { from: at(t.start) - 26 * WEEK, to: Math.min(at(t.end ?? x.to) + 10 * WEEK, at(x.to) + 4 * WEEK), deepened: false }
        : { from: at(x.from), to: at(x.to) + 3 * WEEK, deepened: false };
    arrive();
  };
  const arrive = () => {
    const [d, slot] = [untrack(drawnOn), chartSlot(chartId)];
    if (!aim || !slot || d?.sid !== slot || d.market !== untrack(market) || d.timeframe !== untrack(chart).timeframe) return;
    if (d.from > aim.from + WEEK && !aim.deepened) {
      // More of its past, once: a stock listed later has no more.
      aim.deepened = true;
      const x = untrack(h);
      send({ t: 'depth', id: slot, bars: (x?.weeks.length ?? 600) * (d.timeframe === '1w' ? 1 : 5) + 60 });
    }
    // More bars than half a pixel each has room for: the newest of them, not the oldest.
    const room = ((host?.clientWidth ?? 1200) - 130) * 2;
    const newest = d.to - ((d.to - d.from) / d.bars) * room;
    send({ t: 'span', id: slot, from: Math.max(aim.from, d.from, untrack(mode) === 'whole' ? newest : 0), to: aim.to });
    if (d.from <= aim.from + WEEK) aim = null;
  };
  createEffect(on(() => [h(), mode(), pick(), chart()?.timeframe], go));
  createEffect(on(drawnOn, arrive, { defer: true }));

  const open = (s: Pick<ListedStock, 'market' | 'best'>) =>
    batch(() => {
      setPick(s.best.start);
      setPanelMarket(chartId, `index:${s.market}`);
      if (mode() === 'eye') setMode('whole');
    });
  // Another stock searched for on the chart itself: the last one's trend is not its.
  createEffect(on(market, (m, was) => was && m !== was && !untrack(() => list()?.cases.some((c) => `index:${c.market}` === m && c.start === pick())) && setPick(null), { defer: true }));
  // One stock for the whole link group: picked anywhere in it, it is studied here; picked here, the group goes to it.
  createEffect(on(linked, (m) => m && m !== untrack(market) && setPanelMarket(chartId, m), { defer: true }));
  createEffect(on(market, (m, was) => m && was && m !== was && props.panel.link && m !== marketOf(props.panel) && setLinkMarket(props.panel.link, m), { defer: true }));
  const search = () => setOverlay({ kind: 'symbol', panelId: chartId, initial: '' });

  // ---------------------------------------------------------------- the list
  const [most, setMost] = createSignal(PAGE);
  const rows = createMemo(() => stocksOf(list()?.cases ?? [], filter()));
  const [years, sectors] = [createMemo(() => [...new Set((list()?.cases ?? []).map((c) => c.setup.slice(0, 4)))].sort()), createMemo(() => [...new Set((list()?.cases ?? []).flatMap((c) => c.sector ?? []))].sort())];
  const place = () => rows().findIndex((r) => `index:${r.market}` === market());
  const step = (by: number) => {
    const all = rows();
    const next = all[place() < 0 ? 0 : place() + by];
    if (!next) return;
    if (place() + by >= most()) setMost(place() + by + PAGE);
    open(next);
    queueMicrotask(() => document.querySelector(`#${CSS.escape(id)}-list .cur`)?.scrollIntoView({ block: 'nearest' }));
  };
  const put = (f: Partial<ReturnType<typeof filter>>) => (setFilter({ ...filter(), ...f }), setMost(PAGE));

  const swatch = (key: string) => trendColour(look(), TREND_ITEMS.find((i) => i.key === key)!, (n) => look()[n] || themeDefault(n) || (n.startsWith('ink') ? '' : '#808080')).slice(0, 7);
  const trouble = () => (history.error ? errorText(history.error) : '');
  const Host = props.chart;

  const Head = () => (
    <header class="ws-head">
      <Show when={mode() !== 'eye'}>
        <button class="ws-name" data-tip={tl('Change stock, or just start typing its name')} onClick={search}>
          <b>{market() ? symbolOf(market()) : tl('Pick a stock')}</b>
          <span aria-hidden="true">▾</span>
        </button>
        <span class="el-dim ws-sector">{h()?.sector ?? ''}</span>
      </Show>
      <Segmented
        label={tl('What to show')}
        items={[
          { id: 'whole' as const, label: tl('Whole history'), tip: 'All the years kept' },
          { id: 'trend' as const, label: tl('One trend'), tip: 'Zoomed to one: pick it in the table' },
          { id: 'eye' as const, label: tl('Train my eye'), tip: 'A chart with its name and future hidden: would you buy here?' },
        ]}
        value={mode()}
        onChange={setMode}
      />
      <Segmented
        label={tl('Bars')}
        items={[
          { id: '1d', label: tl('Daily') },
          { id: '1w', label: tl('Weekly') },
        ]}
        value={chart().timeframe}
        onChange={(tf) => setPanelTimeframe(chartId, tf)}
      />
      <span class="grow" />
      <span class="ws-pop">
        <button class="ws-chip" aria-haspopup="true" aria-expanded={showing()} data-tip={tl('Choose what the chart shows and how')} onPointerDown={(e) => showing() && e.stopPropagation()} onClick={() => setShowing(!showing())}>
          {tl('Show')} <span aria-hidden="true">▾</span>
        </button>
        <Show when={showing()}>
          <div class="menu ws-show" ref={popMenu} role="menu" aria-label={tl('On the chart')} onPointerDown={(e) => e.stopPropagation()}>
            <MenuGroup>
              <For each={SHOWN}>{([k, name]) => <MenuItem stay label={tl(name)} on={on_(k)} pick={() => set(k, on_(k) ? '0' : '1')} />}</For>
            </MenuGroup>
            {/* How the two strips are drawn: a style picked switches its strip on. */}
            <MenuGroup title={tl('Drawn as')}>
              <For each={STYLED}>
                {(i) => (
                  <>
                    <MenuItem label={tl(i.name)} value={tl(i.styles!.find(([v]) => v === styleOf(look(), i.key))![1])} open={styling() === i.key} pick={() => setStyling(styling() === i.key ? '' : i.key)} />
                    <Show when={styling() === i.key}>
                      <For each={i.styles!}>{([v, name, tip]) => <MenuItem sub stay one label={tl(name)} tip={tip} on={on_(i.key) && styleOf(look(), i.key) === v} pick={() => patchPanel(chartId, { chartTheme: { ...chart().chartTheme, [i.key]: '1', [`${i.key}V`]: v } })} />}</For>
                    </Show>
                  </>
                )}
              </For>
            </MenuGroup>
            <Show when={mode() !== 'eye'}>
              <MenuGroup>
                <MenuItem icon="replay" label={tl(replaying() ? 'End the replay' : 'Replay this chart bar by bar')} pick={() => (setShowing(false), chartControllers.get(chartId)?.tools?.replay())} />
                <MenuItem icon="settings" label={tl('All settings: lines, colours, limits')} pick={() => (setShowing(false), openChartSettings({ panelId: chartId, tab: 'trends' }))} />
              </MenuGroup>
            </Show>
          </div>
        </Show>
      </span>
      <Show when={mode() !== 'eye'}>
      <div class="ws-chips" role="group" aria-label={tl('Beside the chart')}>
        <For each={[['list', 'List'], ['facts', 'Facts'], ['table', 'Table']] as const}>
          {([k, name]) => (
            <button class="ws-chip" classList={{ on: parts()[k] }} aria-pressed={parts()[k]} onClick={() => setParts({ ...parts(), [k]: !parts()[k] })}>
              {tl(name)}
            </button>
          )}
        </For>
      </div>
      <button class="el-btn" disabled={!h() || replaying()} data-tip={replaying() ? tl('Hidden during a replay, so it does not give away what happens next') : undefined} onClick={() => setExporting(true)}>
        {tl('Export')}
      </button>
      </Show>
    </header>
  );

  const List = () => (
    <aside class="ws-list" aria-label={tl('Winners and failures')}>
      <Show
        when={list()?.run}
        fallback={
          <p class="el-dim">
            {cases.loading
              ? tl('Reading the list…')
              : cases.error
                ? cases.error instanceof Refused ? tl(cases.error.message) : errorText(cases.error)
                : tl('A list of past winners and failures comes from the Winners study: Edge Lab, Run the winners study. Until then, search any stock: everything here works the same.')}
          </p>
        }
      >
        <input class="el-in" type="search" placeholder={tl('Find in the list')} aria-label={tl('Find in the list')} value={filter().text} onInput={(e) => put({ text: e.currentTarget.value })} />
        <select class="el-sel" aria-label={tl('What it became')} onChange={(e) => put({ outcome: e.currentTarget.value as ReturnType<typeof filter>['outcome'] })}>
          <For each={[['both', 'Won or failed'], ['winner', 'Winners'], ['failure', 'Failures'], ['open', 'Still going'], ['between', 'Between'], ['', 'All of them']] as const}>
            {([v, name]) => (
              <option value={v} selected={filter().outcome === v}>
                {tl(name)}
              </option>
            )}
          </For>
        </select>
        <select class="el-sel" aria-label={tl('Year')} onChange={(e) => put({ year: e.currentTarget.value })}>
          <option value="">{tl('All years')}</option>
          <For each={years()}>{(y) => <option value={y} selected={filter().year === y}>{y}</option>}</For>
        </select>
        <select class="el-sel" aria-label={tl('Sector')} onChange={(e) => put({ sector: e.currentTarget.value })}>
          <option value="">{tl('All sectors')}</option>
          <For each={sectors()}>{(s) => <option value={s} selected={filter().sector === s}>{s}</option>}</For>
        </select>
        <select class="el-sel" aria-label={tl('Setup')} onChange={(e) => put({ kind: e.currentTarget.value as ReturnType<typeof filter>['kind'] })}>
          <option value="">{tl('Every setup')}</option>
          <For each={Object.entries(KINDS)}>{([k, name]) => <option value={k} selected={filter().kind === k}>{tl(name)}</option>}</For>
        </select>
        <div class="ws-steps">
          <button class="el-btn" disabled={place() <= 0} onClick={() => step(-1)}>
            ← {tl('Previous')}
          </button>
          <button class="el-btn" disabled={place() >= rows().length - 1} onClick={() => step(1)}>
            {tl('Next')} →
          </button>
        </div>
        <small class="el-dim">{tlf('{0} stocks. Rise: from the setup, their best', num(rows().length))}</small>
        <ul id={`${id}-list`}>
          <For each={rows().slice(0, most())}>
            {(r) => (
              <li>
                <button classList={{ cur: `index:${r.market}` === market() }} aria-current={`index:${r.market}` === market() || undefined} data-tip={tlf('{0}. Setup on {1}. The gain here is measured from the next day’s open, so it differs from the table', r.best.sector ?? r.symbol, dayWords(r.best.setup))} onClick={() => open(r)}>
                  <b>{r.symbol}</b>
                  <span class="ws-rise">{replaying() && `index:${r.market}` === market() ? '' : signed0(r.best.rise)}</span>
                  <small>{tlf(r.trends === 1 ? '{0} trend' : '{0} trends', r.trends)}</small>
                </button>
              </li>
            )}
          </For>
        </ul>
        <Show when={rows().length > most()}>
          <button class="el-btn" onClick={() => setMost(most() + PAGE)}>
            {tl('Show more')}
          </button>
        </Show>
        <Show when={!rows().length}>
          <p class="el-dim">{tl('None like that. Take a filter off.')}</p>
        </Show>
      </Show>
    </aside>
  );

  return (
    <div class="el ws" classList={{ 'no-list': !parts().list || mode() === 'eye', 'no-facts': !parts().facts && mode() !== 'eye' }}>
      <Head />
      <Show when={mode() !== 'eye'} fallback={<WinnerEye panelId={id} chart={props.chart} look={{ ...chart().chartTheme }} timeframe={chart().timeframe === '1w' ? '1w' : '1d'} open={(m, start) => batch(() => { setPick(start); setPanelMarket(chartId, m); setMode('trend'); })} />}>
        <div class="ws-body">
          <Show when={parts().list}>
            <List />
          </Show>
          <main class="ws-main" classList={{ sized: tall() > 0 }} style={{ '--ws-chart': tall() ? `${tall()}px` : undefined }}>
            <Show when={trouble()}>
              <p class="el-trouble" role="alert">
                {trouble()}
              </p>
            </Show>
            <Show when={!h() && !trouble() && waiting()}>
              <p class="el-note" role="status">
                {tl('The first time each day the figures of the whole market are worked out: about half a minute.')}
              </p>
            </Show>
            <p class="ws-key" aria-hidden="true">
              <span><i class="line" style={{ background: swatch('trAvg') }} />{tl('30-week average')}</span>
              <span><i style={{ background: swatch('trStart') }} />{tl('Over it: a trend')}</span>
              <span><i style={{ background: swatch('trEnd') }} />{tl('Under it')}</span>
              <Show when={on_('trFalse')}><span><b>×</b> {tlf('False start: rose under {0}%', limitOf(look()))}</span></Show>
              <Show when={on_('trRests')}><span><i class="dash" style={{ 'border-color': swatch('trRests') }} />{tlf('Rest: {0} weeks or more without a new high', restOf(look()))}</span></Show>
              <Show when={on_('trPivot')}><span><i class="dot" style={{ background: swatch('trPivot') }} />{tl('Pocket pivot')}</span></Show>
              <Show when={on_('trSnort')}><span><i style={{ background: swatch('trSnort') }} />{tl('Bull Snort')}</span></Show>
              <Show when={on_('trLoud') && on_('trLoudUp')}><span><i class="bar" style={{ background: swatch('trLoudUp') }} />{tl('High volume, up')}</span></Show>
              <Show when={on_('trLoud') && on_('trLoudDown')}><span><i class="bar" style={{ background: swatch('trLoudDown') }} />{tl('High volume, down')}</span></Show>
            </p>
            <div class="ws-chart" ref={host}>
              <Show when={market()} fallback={<p class="el-empty">{tl('Type any stock’s name to see its trends.')}</p>}>
                <Host panel={chart()} study />
              </Show>
            </div>
            <Show when={replaying()}>
              <p class="el-note" role="status">{tl('A replay is on: the facts and the table are put away, for they know what came after.')}</p>
            </Show>
            <Show when={parts().table && !replaying() && read()}>
              {(r) => (
                <>
                <div
                  class="ws-split"
                  role="separator"
                  tabIndex={0}
                  aria-orientation="horizontal"
                  aria-label={tl('Chart height')}
                  data-tip="Drag to resize the chart. Double-click to reset"
                  onPointerDown={(e) => {
                    e.preventDefault();
                    const [y, size] = [e.clientY, sizer()];
                    stopSizing = pointerDrag((m) => size(m.clientY - y), keepHeight);
                  }}
                  onDblClick={() => (setTall(0), keepHeight())}
                  onKeyDown={onSplitKey}
                />
                <section class="ws-table" aria-label={tl('Every trend of this stock')}>
                  <h4>
                    {tl('Every trend of this stock')} <small class="el-dim">{tl('Click a row to zoom to it')}</small>
                  </h4>
                  <TrendTable trends={r().trends} falses={on_('trFalse')} pick={mode() === 'trend' ? (trend()?.start ?? null) : pick()} onPick={(t) => batch(() => { setPick(t.start); setMode('trend'); })} />
                </section>
                </>
              )}
            </Show>
          </main>
          <Show when={parts().facts}>
            <aside class="ws-side" aria-label={tl('Facts')}>
              <Show when={h() && read() && !replaying()}>
                <section class="el-box ws-card">
                  <h4>{tl('How this stock behaves')}</h4>
                  <Facts rows={behaviourFacts(h()!, read()!)} />
                  <Show when={h()!.torn.length}>
                    <small class="el-warn">{tlf('Its price tore apart on {0}: a split nobody told of, or a wrong price. Do not read a trend across that day.', h()!.torn.map(dayWords).join(', '))}</small>
                  </Show>
                </section>
                <Show when={trend()}>{(t) => <TrendCard h={h()!} t={t()} />}</Show>
              </Show>
              <Show when={market()}>
                <MyNotes market={market()} trend={replaying() ? null : trend()} onRead={setNotes} />
              </Show>
            </aside>
          </Show>
        </div>
      </Show>
      <Show when={exporting() && h() && read()}>
        <WinnerExport chartId={chartId} market={market()} history={h()!} read={read()!} trend={trend()} look={look()} set={set} notes={notes()?.market === market() ? notes()!.notes : null} onClose={() => setExporting(false)} />
      </Show>
    </div>
  );
}
