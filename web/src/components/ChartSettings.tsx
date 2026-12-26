/**
 * One chart's settings, each in one place (lib/chart-options says which tab):
 * Show has a switch for everything that can be on the chart, each with a gear
 * to its details; Candles, Labels, Scales, My trades, Events and Look have the
 * details, a group's dimmed while its switch, beside it, is off. Opened from
 * the gear by the A and L buttons, a right-click on the chart, or a link to one
 * tab (app/ui openChartSettings). Every change applies at once and is this
 * chart's alone, kept with the panel over the workspace's theme (`chartTheme`)
 * or in its own fields; the footer says so, on every tab, and has the button
 * that gives it to every chart and the two that take it back.
 */
import { createEffect, createSignal, For, type JSX, on as when, onMount, Show } from 'solid-js';
import './settings-look.css';
import ApplyCharts from './ApplyCharts';
import { Dialog } from './Dialog';
import { ColorField } from './ColorField';
import { ThemePreview } from './ThemePreview';
import TradesSettings from './TradesSettings';
import TrendsSettings from './TrendsSettings';
import { SCALE_MODES, scaleMode, scaleModePatch } from './ScaleMenu';
import { contrastLib } from '../lib/contrast-lazy';
import { CANDLE_PARTS, FONT_PX, LEGEND, studyTones, UI_THEME, VOLUME_CANDLES, VOLUME_REFS, VOLUME_SPACING, VOLUME_WINDOWS, WATERMARK } from '../lib/theme';
import { THEME_KEYS, THEMES, themeDefault, type ThemePreset } from '../lib/themes';
import { TRADES } from '../lib/trade-marks';
import { TRENDS_ON } from '../lib/trend-options';
import { DEFAULTS, fieldsOf, find, keysOf, type Tab, TABS } from '../lib/chart-options';
import { Icon, type IconName } from '../lib/icons';
import { stockExchange } from '../lib/markets';
import { MINE } from '../lib/my-position';
import { INFO_BOX, infoSet, infoShown, splitList, withLayer } from '../lib/study-style';
import { WATERMARK_PARTS, WATERMARK_PLACES } from './Watermark';
import { tl, tlf } from '../lib/i18n';
import type { ChartPanelState } from '../workspace/model';
import { DERIVED } from '../lib/apply-charts';
import { defaultInfoPrefs, INFO_PLACES, type InfoPlace } from '../lib/info-fields';
import { doc, marketOf, patchPanel, setInfoBox, update } from '../workspace/store';

/** The keys a theme sets on a chart: its colours and switches, not the page's. */
const CHART_KEYS = THEME_KEYS.filter((k) => !k.startsWith('ui.'));

/** Each tab's icon, and what it is for. */
const ABOUT: Record<Tab, [IconName, string]> = {
  show: ['eye', 'Turn things on this chart on or off. The arrow beside one opens its details.'],
  candles: ['candles', 'How each bar is drawn, and its colours.'],
  labels: ['section', 'What is written on the chart and its price scale.'],
  scales: ['scales', 'How prices are read, and the room around the bars.'],
  trades: ['trades', 'Your own buys, sells and holdings on the chart.'],
  trends: ['trendline', 'A stock’s trends over its 30-week average: where each began and ended, its rests, and the market under it.'],
  events: ['calendar', 'Results, dividends and news, as marks at the chart’s foot.'],
  look: ['droplet', 'Theme, background, grid and crosshair.'],
};

const LINE_SOURCES = [
  { value: '0', label: 'Close' },
  { value: '1', label: 'Open' },
  { value: '2', label: 'High' },
  { value: '3', label: 'Low' },
  { value: '4', label: '(H + L) / 2' },
  { value: '5', label: '(H + L + C) / 3' },
  { value: '6', label: '(O + H + L + C) / 4' },
];
const DENSITIES = [
  { value: '36', label: 'Dense', tip: 'A price label every 25 to 50 pixels' },
  { value: '50', label: 'Normal', tip: 'A price label every 35 to 70 pixels, as TradingView spaces them' },
  { value: '72', label: 'Roomy', tip: 'A price label every 50 to 100 pixels' },
];
const CROSS_STYLES = [
  { value: '0', label: 'Solid' },
  { value: '1', label: 'Dashed' },
  { value: '2', label: 'Dotted' },
];
const GRID_AXES = [
  { value: '0', label: 'Both' },
  { value: '1', label: 'Horizontal' },
  { value: '2', label: 'Vertical' },
];

export default function ChartSettings(props: { panel: ChartPanelState; tab?: Tab; auto: boolean; autoScale(): void; infoBox(): void; onClose(): void }) {
  const [tab, setTab] = createSignal<Tab>(props.tab ?? 'show');
  const [text, setText] = createSignal('');
  let body!: HTMLDivElement;
  let nav!: HTMLElement;
  /** To a tab, and one of its rows. */
  const go = (to: Tab, row?: string) => {
    setText('');
    setTab(to);
    body.scrollTop = 0;
    const el = row && body.querySelector<HTMLElement>(`[data-row="${CSS.escape(row)}"]`);
    if (!el) return;
    el.scrollIntoView({ block: 'start' });
    el.classList.add('cs-found');
    setTimeout(() => el.classList.remove('cs-found'), 1_400);
    (el.querySelector<HTMLElement>('input:not(:disabled), button:not(:disabled), select:not(:disabled)') ?? nav.querySelector<HTMLElement>('.on'))?.focus({ preventScroll: true });
  };
  createEffect(when(() => props.tab, (t) => t && go(t), { defer: true }));
  const own = (): Record<string, string> => props.panel.chartTheme ?? {};
  /** The workspace's value, or the default. */
  const base = (k: string): string => doc.theme[k] ?? (k in DEFAULTS ? DEFAULTS[k]! : themeDefault(k) || (UI_THEME.find((t) => t.name === k)?.value ?? ''));
  const get = (k: string): string => own()[k] ?? base(k);
  const on = (k: string) => get(k) === '1';
  const save = (next: Record<string, string>) => {
    // Studies and measures in tones that read on this chart: the candles' or the page's (App's rule), made to stand out.
    for (const k of DERIVED) delete next[k];
    if (['bull', 'bear', 'background'].some((k) => k in next)) {
      const pick = (k: string) => next[k] ?? base(k);
      const [up, down] = studyTones(pick);
      const lib = contrastLib();
      const [mUp, mDown] = lib ? lib.measureTones(up, down, pick('background')) : [up, down];
      Object.assign(next, { studyUp: up, studyDown: down, measureUp: mUp, measureDown: mDown });
    }
    patchPanel(props.panel.id, { chartTheme: Object.keys(next).length ? next : undefined });
  };
  /** A value of this chart's own; the workspace's again where it matches it. */
  const set = (k: string, v: string | null) => {
    const next = { ...own() };
    if (v === null || v === base(k)) delete next[k];
    else next[k] = v;
    save(next);
  };
  const flip = (k: string) => set(k, on(k) ? '0' : '1');
  const pick = (patch: Partial<ChartPanelState>) => patchPanel(props.panel.id, patch);

  /** The theme this chart is drawn in exactly, if one. */
  const current = () => THEMES.find((t) => CHART_KEYS.every((k) => (get(k) || themeDefault(k)).toLowerCase() === (t.colors[k] ?? themeDefault(k)).toLowerCase()))?.id;
  const [everyChart, setEveryChart] = createSignal(false);
  const useTheme = (t: ThemePreset) => {
    if (everyChart()) {
      // The workspace's theme, page and all, as Settings → Themes picks it; no chart keeps a colour of its own.
      update((d) => {
        const out: Record<string, string> = {};
        for (const [k, v] of Object.entries(d.theme)) if (!THEME_KEYS.includes(k)) out[k] = v;
        d.theme = { ...out, ...t.colors };
        for (const p of Object.values(d.panels)) {
          if (p.type !== 'chart' || !p.chartTheme) continue;
          const left = Object.fromEntries(Object.entries(p.chartTheme).filter(([k]) => !CHART_KEYS.includes(k) && !DERIVED.includes(k)));
          p.chartTheme = Object.keys(left).length ? left : undefined;
        }
      });
      return;
    }
    const next = { ...own() };
    for (const k of CHART_KEYS) next[k] = t.colors[k] ?? themeDefault(k);
    // Only what differs from the workspace's: the rest follows it.
    for (const k of CHART_KEYS) if (next[k] === base(k)) delete next[k];
    save(next);
  };
  const [applying, setApplying] = createSignal(false);

  /** Whether a tab has anything this chart does not share with the workspace, or that a new chart would not have. */
  const changed = (t: Tab) => keysOf(t).some((k) => k in own()) || Object.entries(fieldsOf(t)).some(([k, v]) => (props.panel[k as keyof ChartPanelState] || undefined) !== (v || undefined));
  const reset = (tabs: readonly Tab[], all: boolean) => {
    const keys = new Set(tabs.flatMap((t) => keysOf(t)));
    pick(Object.assign({}, ...tabs.map(fieldsOf)));
    save(all ? {} : Object.fromEntries(Object.entries(own()).filter(([k]) => !keys.has(k))));
  };
  const resetAll = () => {
    if (confirm(tl('Every setting of this chart back to the workspace’s, its style, scale and colours too? Its indicators and drawings stay.'))) reset(TABS.map((t) => t.id), true);
  };

  const Row = (p: { label: string; tip?: string; children: JSX.Element }) => (
    <div class="set-row cs-row" data-row={p.label}>
      <span class="label" data-tip={p.tip ? tl(p.tip) : undefined}>
        {tl(p.label)}
      </span>
      <div class="grow set-inline">{p.children}</div>
    </div>
  );
  const Check = (p: { k: string; label: string }) => (
    <label class="set-check">
      <input type="checkbox" checked={on(p.k)} onChange={() => flip(p.k)} />
      <span>{tl(p.label)}</span>
    </label>
  );
  /** Rows under the switch they depend on, which stands beside their name; dimmed and out of reach while it is off. */
  const Group = (p: { label: string; tip?: string; on: boolean; flip(): void; children: JSX.Element }) => (
    <section class="cs-group" data-row={p.label}>
      <label class="cs-group-head">
        <input type="checkbox" checked={p.on} onChange={() => p.flip()} />
        <span data-tip={p.tip ? tl(p.tip) : undefined}>{tl(p.label)}</span>
      </label>
      <fieldset disabled={!p.on} aria-label={tl(p.label)}>
        {p.children}
      </fieldset>
    </section>
  );
  const Colour = (p: { k: string; label: string; fallback?: string; disabled?: boolean }) => (
    <ColorField alpha={false} title={tl(p.label)} disabled={p.disabled} value={(get(p.k) || p.fallback || '#000000').slice(0, 7)} onChange={(v) => set(p.k, v)} />
  );
  const Seg = (p: { value: string; options: readonly { value: string; label: string; tip?: string }[]; label: string; onPick(v: string): void }) => (
    <div class="seg-mini" role="group" aria-label={tl(p.label)}>
      <For each={p.options}>
        {(o) => (
          <button classList={{ on: p.value === o.value }} aria-pressed={p.value === o.value} data-tip={o.tip ? tl(o.tip) : undefined} onClick={() => p.onPick(o.value)}>
            {tl(o.label)}
          </button>
        )}
      </For>
    </div>
  );
  const Num = (p: { k: string; label: string; min: number; max: number; unit: string }) => (
    <>
      <input
        class="box num"
        type="number"
        aria-label={tl(p.label)}
        min={p.min}
        max={p.max}
        value={get(p.k)}
        onChange={(e) => {
          const v = Number(e.currentTarget.value);
          set(p.k, Number.isFinite(v) && v >= p.min && v <= p.max ? String(v) : null);
        }}
      />
      <span class="dim">{tl(p.unit)}</span>
    </>
  );
  /** A candle part: on or off, with its up and down colours (the body's where none is set). */
  const Part = (p: { k: string; label: string; up: string; down: string; fallback: string }) => (
    <Row label={p.label}>
      <label class="set-check">
        <input type="checkbox" checked={(get(p.k) || p.fallback) === '1'} onChange={() => set(p.k, (get(p.k) || p.fallback) === '1' ? '0' : '1')} />
      </label>
      <Colour k={p.up} label={`${p.label}: up`} fallback={get('bull')} disabled={(get(p.k) || p.fallback) !== '1'} />
      <Colour k={p.down} label={`${p.label}: down`} fallback={get('bear')} disabled={(get(p.k) || p.fallback) !== '1'} />
    </Row>
  );
  const line = () => props.panel.line === true;
  const volCandles = () => props.panel.volCandles === true && !line();
  const apart = () => volCandles() && get(VOLUME_CANDLES.overlap) !== '1';
  const bars = () => props.panel.bars === true && !line() && !volCandles();
  const STYLES = [
    { value: 'candles', label: 'Candles' },
    { value: 'volcandles', label: 'Volume candles', tip: 'Each body as wide as its bar’s volume: wide on heavy days, thin on quiet ones. Plain candles where a market has no volume' },
    { value: 'bars', label: 'Bars', tip: 'A stem from the low to the high, a tick left at the open and right at the close: lighter than candles where a chart is crowded' },
    { value: 'line', label: 'Line' },
  ];

  const Candles = () => (
    <>
      <Row label="Style">
        <Seg label="Style" value={line() ? 'line' : volCandles() ? 'volcandles' : bars() ? 'bars' : 'candles'} options={STYLES} onPick={(v) => pick({ line: v === 'line', volCandles: v === 'volcandles' || undefined, bars: v === 'bars' || undefined, tpo: '', footprint: false })} />
      </Row>
      <Show
        when={!line()}
        fallback={
          <>
            <Row label="Line">
              <Colour k="line" label="Line colour" />
            </Row>
            <Row label="Price source" tip="What the line goes through">
              <select class="box" aria-label={tl('Price source')} onChange={(e) => set('lineSource', e.currentTarget.value)}>
                <For each={LINE_SOURCES}>{(s) => <option value={s.value} selected={get('lineSource') === s.value}>{tl(s.label)}</option>}</For>
              </select>
            </Row>
            <Row label="Area" tip="The line's colour, faint, down to the foot of the pane">
              <Check k="lineArea" label="Fill under the line" />
            </Row>
          </>
        }
      >
        <Show when={bars()}>
          <Row label="Bar" tip="OHLC: open, high, low and close. HLC: no tick for the open">
            <Seg label="Bar" value={props.panel.barHlc ? 'hlc' : 'ohlc'} options={[{ value: 'ohlc', label: 'OHLC' }, { value: 'hlc', label: 'HLC' }]} onPick={(v) => pick({ barHlc: v === 'hlc' || undefined })} />
          </Row>
          <Row label="Volume bars" tip="Each bar as thick as its volume: heavy days thick, quiet ones thin. Plain bars where a market has no volume">
            <label class="set-check">
              <input type="checkbox" checked={props.panel.barVol === true} onChange={(e) => pick({ barVol: e.currentTarget.checked || undefined })} />
            </label>
          </Row>
        </Show>
        <Show when={volCandles()}>
          <Row label="Spacing" tip="Side by side: a heavy candle takes more room and none covers another. Overlapping: every candle has the same room, so time runs evenly">
            <Seg label="Spacing" value={apart() ? '0' : '1'} options={VOLUME_SPACING} onPick={(v) => set(VOLUME_CANDLES.overlap, v)} />
          </Row>
        </Show>
        <Show when={volCandles() || (bars() && props.panel.barVol)}>
          <Row label="Width by" tip="What a body's volume is measured against: a day of typical volume is as wide as a plain candle, a quieter one thinner, a heavier one wider">
            <Seg label="Width by" value={get(VOLUME_CANDLES.ref) === '0' ? '0' : '50'} options={apart() ? VOLUME_WINDOWS : VOLUME_REFS} onPick={(v) => set(VOLUME_CANDLES.ref, v)} />
          </Row>
          {/* Side by side, a candle fills its room: zooming is its size. */}
          <Show when={!apart()}>
            <Row label={bars() ? 'Bar size' : 'Candle size'} tip="How big every one is, quiet and heavy alike: 100%, a day of typical volume as wide as a plain candle">
              <input
                type="range"
                aria-label={tl('Candle size')}
                min="50"
                max="200"
                step="10"
                value={get(VOLUME_CANDLES.size)}
                onInput={(e) => set(VOLUME_CANDLES.size, e.currentTarget.value)}
              />
              <span class="dim num">{get(VOLUME_CANDLES.size)}%</span>
            </Row>
          </Show>
          <Row label="Exaggeration" tip="How much volume changes the width: more makes heavy days much wider and quiet ones thinner, less evens them out">
            <input
              type="range"
              aria-label={tl('Exaggeration')}
              min="50"
              max="400"
              step="25"
              value={get(VOLUME_CANDLES.exag)}
              onInput={(e) => set(VOLUME_CANDLES.exag, e.currentTarget.value)}
            />
            <span class="dim num">{get(VOLUME_CANDLES.exag)}%</span>
          </Row>
        </Show>
        {/* Bars have no body, border or wick of their own: two colours. */}
        <Show
          when={!bars()}
          fallback={
            <Row label="Colours">
              <Colour k="bull" label="Up bars" />
              <Colour k="bear" label="Down bars" />
            </Row>
          }
        >
        <Row label="Body">
          <label class="set-check">
            <input type="checkbox" checked={get(CANDLE_PARTS.body) !== '0'} onChange={() => set(CANDLE_PARTS.body, get(CANDLE_PARTS.body) === '0' ? '1' : '0')} />
          </label>
          <Colour k="bull" label="Up candles" />
          <Colour k="bear" label="Down candles" />
        </Row>
        <Part k={CANDLE_PARTS.border} label="Borders" up="borderUp" down="borderDown" fallback="0" />
        <Part k={CANDLE_PARTS.wick} label="Wick" up="wickUp" down="wickDown" fallback="1" />
        <Row label="Hollow" tip="Rising candles drawn as their outline, falling ones filled">
          <Check k="hollow" label="Hollow rising candles" />
        </Row>
        </Show>
        <Row label="Colour by" tip="Up or down against the bar before, not the bar's own open">
          <Check k={CANDLE_PARTS.previous} label="Previous close" />
        </Row>
      </Show>
    </>
  );

  // ---------------------------------------------------------------- the switches
  const stock = () => stockExchange(marketOf(props.panel)) !== null;
  const infoOn = () => infoShown(props.panel, stock()) && !splitList(props.panel.removed).includes(INFO_BOX);
  const flipInfo = () => pick(infoOn() ? infoSet(false, stock()) : { ...withLayer(props.panel, INFO_BOX), ...infoSet(true, stock()) });
  const flipRows = () => pick({ legendShut: !props.panel.legendShut });
  const flipButtons = () => pick({ buySell: props.panel.buySell === true ? undefined : true });
  /** One thing that can be on the chart: its switch, and the gear to its details (`row` on `tab`). */
  interface Switch {
    label: string;
    tip: string;
    on(): boolean;
    flip(): void;
    tab: Tab;
    row: string;
    /** Only where the market has it. */
    stocks?: true;
  }
  const key = (k: string, label: string, tip: string, tab: Tab, row = label, more: Partial<Switch> = {}): Switch => ({ label, tip, on: () => on(k), flip: () => flip(k), tab, row, ...more });
  const inverse = (k: string, label: string, tip: string, tab: Tab): Switch => ({ label, tip, on: () => !on(k), flip: () => flip(k), tab, row: label });
  const priceLine = key('lastLine', 'Price line', 'The line across the chart at the last price', 'labels');
  const priceTag = key('lastBadge', 'Price tag', 'The last price’s tag on the scale', 'labels');
  const countdown = key('countdown', 'Countdown', 'The time left in the bar, under the last price', 'labels');
  const barFigures = key(LEGEND.bar, 'Bar figures', 'Beside the symbol: the timeframe and exchange, then the bar’s open, high, low, close, change and volume', 'labels');
  const rows: Switch = { label: 'Indicator rows', tip: 'A row for each indicator under the symbol, or all folded under its arrow. The eye on a row hides that one', on: () => !props.panel.legendShut, flip: flipRows, tab: 'labels', row: 'Indicator rows' };
  const inputs = key(LEGEND.inputs, 'Indicator settings', 'The figures an indicator is set with, after its name: Stochastics 14 3 3', 'labels');
  const values = key(LEGEND.values, 'Indicator values', 'Each indicator’s figures at the crosshair, or at the last bar', 'labels');
  const infoBox: Switch = { label: 'Info box', tip: 'An Indian stock’s sector, size, results and more, in the corner you choose. On an index or a coin, once turned on, how smoothly it moved', on: infoOn, flip: flipInfo, tab: 'labels', row: 'Info box' };
  const watermark = key(WATERMARK.on, 'Watermark', 'The market, its exchange and timeframe, faint behind the bars', 'labels');
  const buttons: Switch = { label: 'Buy/sell buttons', tip: 'On an NSE stock’s chart: SELL and BUY under the symbol, which open the paper order ticket. Hidden, Shift+S, Shift+B and the right-click menu still open it', on: () => props.panel.buySell === true, flip: flipButtons, tab: 'trades', row: 'Buy/sell buttons', stocks: true };
  const events = key('events', 'Event marks', 'The small marks at the foot of a stock’s chart, each on its day', 'events', 'Event marks', { stocks: true });
  const kinds = [
    key('evResults', 'Results', 'The day a company’s quarterly results came', 'events', 'Results', { stocks: true }),
    key('evActions', 'Dividends and splits', 'Dividends, bonus issues, splits and rights', 'events', 'Dividends and splits', { stocks: true }),
    key('evNews', 'Announcements', 'Orders won and board meetings, as filed', 'events', 'Announcements', { stocks: true }),
    key('evDeals', 'Bulk and block deals', 'Large trades the exchange publishes, with who bought and sold', 'events', 'Bulk and block deals', { stocks: true }),
  ];
  const grid = key('grid', 'Grid', 'Faint lines at the scales’ labels', 'look');
  const separators = inverse('separatorOff', 'Pane separators', 'The line between the price pane and each pane under it', 'look');
  const crosshair = inverse('crossOff', 'Crosshair', 'The two lines through the pointer. Off, the scales still show its price and time', 'look');
  const GROUPS: [string, Switch[]][] = [
    ['Price', [priceLine, priceTag, countdown]],
    ['Labels', [barFigures, rows, inputs, values, infoBox, watermark]],
    ['My trades', [
      key(TRADES.on, 'Buy and sell labels', 'B and S on the candles you bought and sold on', 'trades', 'Buy and sell labels', { stocks: true }),
      key(TRADES.paper, 'Paper trades', 'Your paper trades among the buy and sell labels, outlined only', 'trades', 'Which', { stocks: true }),
      key(MINE.on, 'My position', 'Of a stock you hold: your average, the stop you plan and what adding would do', 'trades', 'My position', { stocks: true }),
      buttons,
    ]],
    ['Studies', [key(TRENDS_ON, 'Trends', 'Where each of the stock’s trends over its 30-week average began and ended, its rests, and the market under the chart', 'trends', 'Trends over the 30-week average', { stocks: true })]],
    ['Events', [events, ...kinds]],
    ['Canvas', [grid, crosshair, separators]],
  ];
  /** A switch that only works under another: paper trades with the labels off, a kind of event with the marks off. */
  const under = (w: Switch) => (w.label === 'Paper trades' && !on(TRADES.on) ? 'Buy and sell labels' : kinds.includes(w) && !on('events') ? 'Event marks' : w === countdown && !on('lastBadge') ? 'Price tag' : null);
  const TheSwitch = (p: { s: Switch }) => (
    <label class="set-check" data-tip={tl(p.s.tip)}>
      <input type="checkbox" checked={p.s.on()} disabled={under(p.s) !== null} onChange={() => p.s.flip()} />
      <span>{tl(p.s.label)}</span>
    </label>
  );
  /** The same switch on its own tab, where it has no details but itself. */
  const Lone = (p: { s: Switch; say: string }) => (
    <Row label={p.s.label} tip={p.s.tip}>
      <label class="set-check">
        <input type="checkbox" checked={p.s.on()} disabled={under(p.s) !== null} onChange={() => p.s.flip()} />
        <span>{tl(p.say)}</span>
      </label>
    </Row>
  );

  const ShowTab = () => (
    <div class="cs-shows">
      <For each={GROUPS}>
        {([name, list]) => (
          <section>
            <h3 class="set-sub">{tl(name)}</h3>
            <For each={list}>
              {(s) => (
                <div class="cs-show" data-show={s.label}>
                  <TheSwitch s={s} />
                  <Show when={s.stocks && !stock()}>
                    <span class="dim">{tl('NSE and BSE stocks')}</span>
                  </Show>
                  <span class="spacer" />
                  <button class="iconbtn" data-tip={tl('More of it')} aria-label={tlf('{0}: more settings', tl(s.label))} onClick={() => go(s.tab, s.row)}>
                    <Icon name="chevron" size={14} />
                  </button>
                </div>
              )}
            </For>
          </section>
        )}
      </For>
      <p class="cs-note dim">{tl('An indicator is hidden by the eye on its row in the legend, drawings and paper orders by the eye in the drawing bar.')}</p>
    </div>
  );

  const parts = () => (get(WATERMARK.parts) || WATERMARK_PARTS.map((p) => p.value).join(',')).split(',').filter(Boolean);
  const setPart = (part: string, keep: boolean) => {
    const next = WATERMARK_PARTS.map((p) => p.value).filter((p) => (p === part ? keep : parts().includes(p)));
    set(WATERMARK.parts, next.length === WATERMARK_PARTS.length && !doc.theme[WATERMARK.parts] ? null : next.join(',') || 'none');
  };
  const Labels = () => (
    <>
      <h3 class="set-sub">{tl('Legend')}</h3>
      <Lone s={barFigures} say="Open, high, low, close, change and volume" />
      <Lone s={rows} say="A row each" />
      <Lone s={inputs} say="Name and settings" />
      <Lone s={values} say="Figures beside the name" />
      <h3 class="set-sub">{tl('Last price')}</h3>
      <Row label="Price line" tip={priceLine.tip}>
        <label class="set-check">
          <input type="checkbox" checked={on('lastLine')} onChange={() => flip('lastLine')} />
        </label>
        <Colour k="lastUp" label="Line: up" fallback={get('bull')} disabled={!on('lastLine')} />
        <Colour k="lastDown" label="Line: down" fallback={get('bear')} disabled={!on('lastLine')} />
      </Row>
      <Lone s={priceTag} say="Price label on the scale" />
      <Lone s={countdown} say="Time to bar close" />
      <Group label="Info box" tip={infoBox.tip} on={infoOn()} flip={flipInfo}>
        <Row label="Position" tip="Where on the price pane it stands: one choice for every chart">
          <select class="box" aria-label={tl('Info box position')} onChange={(e) => setInfoBox({ ...(doc.infoBox ?? defaultInfoPrefs()), at: e.currentTarget.value === 'tr' ? undefined : (e.currentTarget.value as InfoPlace) })}>
            <For each={INFO_PLACES}>{(p) => <option value={p.value} selected={(doc.infoBox?.at ?? 'tr') === p.value}>{tl(p.label)}</option>}</For>
          </select>
        </Row>
        <Row label="Fields" tip="Which figures it has and in what order: one choice for every chart">
          <button class="btn" onClick={() => props.infoBox()}>
            {tl('Choose its fields…')}
          </button>
          <span class="dim">{tl('the same on every chart')}</span>
        </Row>
      </Group>
      <Group label="Watermark" tip={watermark.tip} on={on(WATERMARK.on)} flip={() => flip(WATERMARK.on)}>
        <Row label="It says" tip="The ticker alone, your text alone, or any of them together">
          <For each={WATERMARK_PARTS}>
            {(p) => (
              <label class="set-check">
                <input type="checkbox" checked={parts().includes(p.value)} onChange={(e) => setPart(p.value, e.currentTarget.checked)} />
                <span>{tl(p.label)}</span>
              </label>
            )}
          </For>
        </Row>
        <Row label="Your text" tip="A line under the timeframe: your name, a channel, a note. Up to 40 letters">
          <input class="box wide" maxLength={40} aria-label={tl('Your text')} placeholder={tl('Optional')} value={get(WATERMARK.text)} onChange={(e) => set(WATERMARK.text, e.currentTarget.value.trim() || (doc.theme[WATERMARK.text] ? '' : null))} />
        </Row>
        <Row label="Position">
          <select class="box" aria-label={tl('Position')} onChange={(e) => set(WATERMARK.at, e.currentTarget.value)}>
            <For each={WATERMARK_PLACES}>{(p) => <option value={p.value} selected={get(WATERMARK.at) === p.value}>{tl(p.label)}</option>}</For>
          </select>
        </Row>
        <Row label="Colour" tip="The page's text colour unless you pick one; how strongly it shows over the chart">
          <Colour k={WATERMARK.color} label="Watermark colour" fallback="#dfe6e0" />
          <input type="range" aria-label={tl('Watermark strength')} min={2} max={60} value={get(WATERMARK.alpha)} onInput={(e) => set(WATERMARK.alpha, e.currentTarget.value)} />
          <span class="num dim">{get(WATERMARK.alpha)}%</span>
        </Row>
      </Group>
    </>
  );

  const Events = () => (
    <>
      <Show when={!stock()}>
        <p class="cs-note dim">{tl('Event marks are drawn on NSE and BSE stocks’ charts.')}</p>
      </Show>
      <Group label="Event marks" tip={events.tip} on={on('events')} flip={() => flip('events')}>
        <For each={kinds}>{(k) => <Lone s={k} say="Shown" />}</For>
      </Group>
      <p class="cs-note dim">{tl('Point at a mark to read it. A bar with several has them stacked.')}</p>
    </>
  );

  const Scales = () => (
    <>
      <Row label="Mode" tip="Regular; logarithmic, where equal percentage moves take equal space; or in percent from the first bar in view">
        <Seg label="Mode" value={scaleMode(props.panel)} options={SCALE_MODES} onPick={(v) => pick(scaleModePatch(v as (typeof SCALE_MODES)[number]['value']))} />
      </Row>
      <Row label="Auto-fit" tip="The scale follows the bars on screen; dragging it turns this off">
        <label class="set-check">
          <input type="checkbox" checked={props.auto} disabled={props.auto} onChange={() => props.autoScale()} />
          <span>{props.auto ? tl('Follows the bars') : tl('Fit to the bars')}</span>
        </label>
      </Row>
      <Row label="Invert" tip="The price pane upside down">
        <label class="set-check">
          <input type="checkbox" checked={!!props.panel.invert} onChange={() => pick({ invert: !props.panel.invert || undefined })} />
          <span>{tl('Upside down')}</span>
        </label>
      </Row>
      <Row label="Side" tip="Which edge of the chart the prices stand at">
        <Seg label="Side" value={props.panel.axisLeft ? 'left' : 'right'} options={[{ value: 'left', label: 'Left' }, { value: 'right', label: 'Right' }]} onPick={(v) => pick({ axisLeft: v === 'left' || undefined })} />
      </Row>
      <Row label="Price labels" tip="How close together the price labels stand: round steps either way">
        <Seg label="Price labels" value={get('tickGap')} options={DENSITIES} onPick={(v) => set('tickGap', v)} />
      </Row>
      <h3 class="set-sub" data-row="Margins">{tl('Margins')}</h3>
      <Row label="Top" tip="Empty room above the highest bar on screen">
        <Num k="marginTop" label="Top margin" min={0} max={45} unit="%" />
      </Row>
      <Row label="Bottom" tip="Empty room under the lowest bar on screen">
        <Num k="marginBottom" label="Bottom margin" min={0} max={45} unit="%" />
      </Row>
      <Row label="Right" tip="Empty bars right of the last one, where the chart opens or resets">
        <Num k="rightBars" label="Right margin" min={0} max={200} unit="bars" />
      </Row>
    </>
  );

  const Look = () => (
    <>
      <h3 class="set-sub">{tl('Background')}</h3>
      <Row label="Fill">
        <Seg label="Fill" value={on('gradient') ? '1' : '0'} options={[{ value: '0', label: 'Solid' }, { value: '1', label: 'Gradient' }]} onPick={(v) => {
          if (v === '1' && !get('gradientColor')) set('gradientColor', get('labelBackground'));
          set('gradient', v);
        }} />
        <Colour k="background" label="Background" />
        <Show when={on('gradient')}>
          <Colour k="gradientColor" label="The colour at the foot" fallback={get('labelBackground')} />
        </Show>
      </Row>
      <Group label="Grid" tip={grid.tip} on={on('grid')} flip={() => flip('grid')}>
        <Row label="Lines">
          <Seg label="Grid lines" value={get('gridAxes') || '0'} options={GRID_AXES} onPick={(v) => set('gridAxes', v)} />
          <Colour k="gridColor" label="Grid colour" fallback={get('border')} />
        </Row>
      </Group>
      <Group label="Crosshair" tip={crosshair.tip} on={!on('crossOff')} flip={() => flip('crossOff')}>
        <Row label="Lines">
          <Colour k="crosshair" label="Crosshair colour" />
          <Seg label="Crosshair style" value={get('crossStyle')} options={CROSS_STYLES} onPick={(v) => set('crossStyle', v)} />
          <Seg label="Crosshair width" value={get('crossWidth')} options={[1, 2, 3].map((w) => ({ value: String(w), label: `${w}px` }))} onPick={(v) => set('crossWidth', v)} />
        </Row>
      </Group>
      <Group label="Pane separators" tip={separators.tip} on={!on('separatorOff')} flip={() => flip('separatorOff')}>
        <Row label="Colour">
          <Colour k="separator" label="Separator colour" fallback={get('border')} />
        </Row>
      </Group>
      <h3 class="set-sub">{tl('Scales')}</h3>
      <Row label="Scale text" tip="The scales' writing, and its size on this chart">
        <Colour k="text" label="Text colour" />
        <Num k={FONT_PX.name} label="Text size" min={8} max={20} unit="px" />
      </Row>
      <Row label="Scale lines" tip="The scales' borders, and the grid's unless it has its own colour">
        <Colour k="border" label="Scale lines" />
      </Row>
      <Row label="Label background" tip="Behind the crosshair's price and time">
        <Colour k="labelBackground" label="Label background" />
      </Row>
      <h3 class="set-sub" data-row="Theme">{tl('Theme')}</h3>
      <Theme />
    </>
  );

  const Theme = () => (
    <>
      <Row label="Use on">
        <Seg label="Use on" value={everyChart() ? 'all' : 'this'} options={[{ value: 'this', label: 'This chart' }, { value: 'all', label: 'All charts and the page' }]} onPick={(v) => setEveryChart(v === 'all')} />
      </Row>
      <div class="themes cs-themes">
        <For each={THEMES}>
          {(t) => (
            <button class="theme-card" classList={{ on: current() === t.id }} aria-pressed={current() === t.id} onClick={() => useTheme(t)}>
              <ThemePreview theme={t} />
              <span class="theme-name">{t.name}</span>
            </button>
          )}
        </For>
      </div>
    </>
  );

  /** The arrows move along the tabs, as a tab list's do. */
  const arrows = (e: KeyboardEvent) => {
    const step = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[e.key];
    const i = TABS.findIndex((t) => t.id === tab());
    const to = step ? (i + step + TABS.length) % TABS.length : e.key === 'Home' ? 0 : e.key === 'End' ? TABS.length - 1 : null;
    if (to === null) return;
    e.preventDefault();
    go(TABS[to]!.id);
    nav.querySelector<HTMLElement>('.on')?.focus();
  };
  const found = () => find(text());
  onMount(() => nav.querySelector<HTMLElement>('.on')?.scrollIntoView({ block: 'nearest', inline: 'nearest' }));

  return (
    <Dialog
      cross
      class="cs-dialog"
      title={tl('Chart settings')}
      head={
        <input
          class="box cs-find"
          type="search"
          placeholder={tl('Find a setting')}
          aria-label={tl('Find a setting')}
          value={text()}
          onInput={(e) => setText(e.currentTarget.value)}
          onKeyDown={(e) => {
            e.stopPropagation();
            if (e.key === 'Enter' && found()[0]) go(found()[0]!.tab, found()[0]!.label);
            if (e.key === 'Escape') text() ? setText('') : props.onClose();
          }}
        />
      }
      onClose={() => props.onClose()}
    >
      <div class="set">
        <nav class="set-nav" role="tablist" aria-label={tl('Chart settings')} ref={nav} onKeyDown={arrows}>
          <For each={TABS}>
            {(t) => (
              <button role="tab" classList={{ on: tab() === t.id }} aria-selected={tab() === t.id} tabIndex={tab() === t.id ? 0 : -1} onClick={() => go(t.id)}>
                <Icon name={ABOUT[t.id][0]} size={18} />
                <span>{tl(t.label)}</span>
              </button>
            )}
          </For>
        </nav>
        <div class="set-body cs-body" role="tabpanel" ref={body}>
          <Show when={text().trim()}>
            <Show when={found().length} fallback={<p class="cs-note dim">{tl('No setting by that name.')}</p>}>
              <ul class="cs-finds">
                <For each={found()}>
                  {(f) => (
                    <li>
                      <button onClick={() => go(f.tab, f.label)}>
                        {tl(f.label)} <span class="dim">{tl(TABS.find((t) => t.id === f.tab)!.label)}</span>
                      </button>
                    </li>
                  )}
                </For>
              </ul>
            </Show>
          </Show>
          {/* Hidden, not taken down, while a search is on: a setting found is there at once. */}
          <div class="cs-tab" hidden={text().trim() !== ''}>
            <div class="cs-head">
              <h2>{tl(TABS.find((t) => t.id === tab())!.label)}</h2>
              <p>{tl(ABOUT[tab()][1])}</p>
            </div>
            <Show when={tab() === 'show'}>
              <ShowTab />
            </Show>
            <Show when={tab() === 'candles'}>
              <Candles />
            </Show>
            <Show when={tab() === 'labels'}>
              <Labels />
            </Show>
            <Show when={tab() === 'scales'}>
              <Scales />
            </Show>
            <Show when={tab() === 'trades'}>
              <TradesSettings id={props.panel.id} market={marketOf(props.panel)} get={get} set={set} Row={Row} Group={Group}>
                <h3 class="set-sub">{tl('Paper trading')}</h3>
                <Lone s={buttons} say="Show buy/sell buttons" />
              </TradesSettings>
            </Show>
            <Show when={tab() === 'trends'}>
              <TrendsSettings market={marketOf(props.panel)} get={get} set={set} Row={Row} Group={Group} />
            </Show>
            <Show when={tab() === 'events'}>
              <Events />
            </Show>
            <Show when={tab() === 'look'}>
              <Look />
            </Show>
          </div>
        </div>
      </div>
      <Show when={applying()}>
        <ApplyCharts id={props.panel.id} onClose={() => setApplying(false)} />
      </Show>
      <footer class="cs-foot">
        <span class="cs-scope">{tl('For this chart only, saved as you go')}</span>
        <button class="btn" disabled={!changed(tab())} data-tip="This tab's settings back to the workspace's" onClick={() => reset([tab()], false)}>
          {tl('Reset this tab')}
        </button>
        <button class="btn" disabled={!props.panel.chartTheme && !TABS.some((t) => changed(t.id))} data-tip="Every setting of this chart back to the workspace's" onClick={resetAll}>
          {tl('Reset all')}
        </button>
        <button class="btn" aria-expanded={applying()} data-tip="Choose what of this chart the others get: look, indicators, candle type" onClick={() => setApplying(!applying())}>
          {tl('Apply to all charts…')}
        </button>
        <button class="btn primary" onClick={() => props.onClose()}>
          {tl('Close')}
        </button>
      </footer>
    </Dialog>
  );
}
