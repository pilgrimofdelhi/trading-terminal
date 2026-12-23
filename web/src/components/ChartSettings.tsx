/**
 * One chart's settings, in tabs, as TradingView has them: the candles or line
 * (Symbol), what the legend writes (Status line), the price scale (Scales),
 * the background, grid, crosshair and text (Canvas), the reader's own buys and
 * sells on the candles (Trades), and a whole theme
 * (Theme). Opened from the gear by the A and L buttons, or a right-click on the
 * chart. Every change applies at once and is this chart's alone, kept with the
 * panel over the workspace's theme (`chartTheme`); "Apply to all charts" makes
 * it the workspace's, "Reset" lets the chart follow the workspace again.
 */
import { createSignal, For, type JSX, Show } from 'solid-js';
import { Dialog } from './Dialog';
import { ColorField } from './ColorField';
import { ThemePreview } from './ThemePreview';
import TradesSettings from './TradesSettings';
import { SCALE_MODES, scaleMode, scaleModePatch } from './ScaleMenu';
import { contrastLib } from '../lib/contrast-lazy';
import { CANDLE_PARTS, FONT_PX, LEGEND, studyTones, UI_THEME, VOLUME_CANDLES, VOLUME_REFS, VOLUME_SPACING, VOLUME_WINDOWS, WATERMARK } from '../lib/theme';
import { THEME_KEYS, THEMES, themeDefault, type ThemePreset } from '../lib/themes';
import { TRADE_DEFAULTS } from '../lib/trade-marks';
import { tl } from '../lib/i18n';
import type { ChartPanelState } from '../workspace/model';
import { doc, marketOf, patchPanel, update } from '../workspace/store';

const TABS = ['Symbol', 'Status line', 'Scales', 'Canvas', 'Trades', 'Theme'] as const;

/** The keys a theme sets on a chart: its colours and switches, not the page's. */
const CHART_KEYS = THEME_KEYS.filter((k) => !k.startsWith('ui.'));

/** Worked out from the candles and background (App does the same for the workspace's): kept with a chart's own look, never moved to the workspace's. */
const DERIVED = ['studyUp', 'studyDown', 'measureUp', 'measureDown'];

/** Values where neither the chart nor the workspace sets one. */
const DEFAULTS: Record<string, string> = {
  hollow: '0', lineSource: '0', [VOLUME_CANDLES.ref]: '0', [VOLUME_CANDLES.size]: '100', [VOLUME_CANDLES.exag]: '100', [VOLUME_CANDLES.overlap]: '0', lineArea: '0', lastBadge: '1', countdown: '1', tickGap: '50', crossStyle: '1', crossWidth: '1',
  marginTop: '20', marginBottom: '10', rightBars: '2', separatorOff: '0', [FONT_PX.name]: FONT_PX.value, [WATERMARK.on]: '0',
  ...TRADE_DEFAULTS,
  [LEGEND.bar]: '1', [LEGEND.inputs]: '1', [LEGEND.values]: '1',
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

export default function ChartSettings(props: { panel: ChartPanelState; auto: boolean; autoScale(): void; onClose(): void }) {
  const [tab, setTab] = createSignal(0);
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
  /** This chart's look made the workspace's: every chart has it, none keeps that key of its own. */
  const applyAll = () => {
    const mine = Object.fromEntries(Object.entries(own()).filter(([k]) => !DERIVED.includes(k)));
    update((d) => {
      Object.assign(d.theme, mine);
      for (const p of Object.values(d.panels)) {
        if (p.type !== 'chart' || !p.chartTheme) continue;
        const left = Object.fromEntries(Object.entries(p.chartTheme).filter(([k]) => !(k in mine) && !DERIVED.includes(k)));
        p.chartTheme = Object.keys(left).length ? left : undefined;
      }
    });
  };

  const Row = (p: { label: string; tip?: string; children: JSX.Element }) => (
    <div class="set-row cs-row">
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

  const SymbolTab = () => (
    <>
      <h3 class="set-sub">{tl('Bars')}</h3>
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
      <h3 class="set-sub">{tl('Last price')}</h3>
      <Part k={CANDLE_PARTS.last} label="Line" up="lastUp" down="lastDown" fallback="1" />
    </>
  );

  const StatusLine = () => (
    <>
      <h3 class="set-sub">{tl('Legend')}</h3>
      <Row label="Bar" tip="Beside the symbol: the timeframe and exchange, then the bar's open, high, low, close, change and volume">
        <label class="set-check">
          <input type="checkbox" checked={get(LEGEND.bar) !== '0'} onChange={() => set(LEGEND.bar, get(LEGEND.bar) === '0' ? '1' : '0')} />
          <span>{tl('OHLC, change and volume')}</span>
        </label>
      </Row>
      <Row label="Indicator settings" tip="The figures an indicator is set with, after its name: Stochastics 14 3 3">
        <label class="set-check">
          <input type="checkbox" checked={get(LEGEND.inputs) !== '0'} onChange={() => set(LEGEND.inputs, get(LEGEND.inputs) === '0' ? '1' : '0')} />
          <span>{tl('Name and settings')}</span>
        </label>
      </Row>
      <Row label="Indicator values" tip="Each indicator's figures at the crosshair, or at the last bar">
        <label class="set-check">
          <input type="checkbox" checked={get(LEGEND.values) !== '0'} onChange={() => set(LEGEND.values, get(LEGEND.values) === '0' ? '1' : '0')} />
          <span>{tl('Figures beside the name')}</span>
        </label>
      </Row>
      <Row label="Indicators" tip="The rows under the symbol, or folded under its arrow">
        <label class="set-check">
          <input type="checkbox" checked={!props.panel.legendShut} onChange={() => pick({ legendShut: !props.panel.legendShut })} />
          <span>{tl('A row each')}</span>
        </label>
      </Row>
      <h3 class="set-sub">{tl('Trading')}</h3>
      <Row label="Buy/sell buttons" tip="On an NSE stock's chart: SELL and BUY under the symbol, which open the paper order ticket. Hidden, Shift+S, Shift+B and the right-click menu still open it">
        <label class="set-check">
          <input type="checkbox" checked={props.panel.buySell === true} onChange={() => pick({ buySell: props.panel.buySell === true ? undefined : true })} />
          <span>{tl('Show buy/sell buttons')}</span>
        </label>
      </Row>
    </>
  );

  const Scales = () => (
    <>
      <h3 class="set-sub">{tl('Price scale')}</h3>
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
      <Row label="Placement">
        <Seg label="Placement" value={props.panel.axisLeft ? 'left' : 'right'} options={[{ value: 'left', label: 'Left' }, { value: 'right', label: 'Right' }]} onPick={(v) => pick({ axisLeft: v === 'left' || undefined })} />
      </Row>
      <Row label="Labels" tip="How close together the price labels stand: round steps either way">
        <Seg label="Labels" value={get('tickGap')} options={DENSITIES} onPick={(v) => set('tickGap', v)} />
      </Row>
      <Row label="Last price" tip="The last price's tag on the scale">
        <Check k="lastBadge" label="Price label" />
      </Row>
      <Row label="Countdown" tip="The time left in the bar, under the last price">
        <Check k="countdown" label="Time to bar close" />
      </Row>
      <h3 class="set-sub">{tl('Margins')}</h3>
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

  const Canvas = () => (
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
      <Row label="Grid lines">
        <label class="set-check">
          <input type="checkbox" checked={on('grid')} onChange={() => flip('grid')} />
        </label>
        <Seg label="Grid lines" value={get('gridAxes') || '0'} options={GRID_AXES} onPick={(v) => set('gridAxes', v)} />
        <Colour k="gridColor" label="Grid colour" fallback={get('border')} disabled={!on('grid')} />
      </Row>
      <Row label="Pane separators" tip="The line between the price pane and each pane under it">
        <label class="set-check">
          <input type="checkbox" checked={get('separatorOff') !== '1'} onChange={() => set('separatorOff', get('separatorOff') === '1' ? '0' : '1')} />
        </label>
        <Colour k="separator" label="Separator colour" fallback={get('border')} disabled={get('separatorOff') === '1'} />
      </Row>
      <Row label="Crosshair">
        <Colour k="crosshair" label="Crosshair colour" />
        <Seg label="Crosshair style" value={get('crossStyle')} options={CROSS_STYLES} onPick={(v) => set('crossStyle', v)} />
        <Seg label="Crosshair width" value={get('crossWidth')} options={[1, 2, 3].map((w) => ({ value: String(w), label: `${w}px` }))} onPick={(v) => set('crossWidth', v)} />
      </Row>
      <h3 class="set-sub">{tl('Scales and text')}</h3>
      <Row label="Text" tip="The scales' writing, and its size on this chart">
        <Colour k="text" label="Text colour" />
        <Num k={FONT_PX.name} label="Text size" min={8} max={20} unit="px" />
      </Row>
      <Row label="Lines" tip="The scales' borders, and the grid's unless it has its own colour">
        <Colour k="border" label="Scale lines" />
      </Row>
      <Row label="Labels" tip="Behind the crosshair's price and time">
        <Colour k="labelBackground" label="Label background" />
      </Row>
      <Row label="Watermark" tip="The market, its exchange and timeframe, faint behind the bars (Settings → General sets what it shows)">
        <Check k={WATERMARK.on} label="Shown" />
      </Row>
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

  return (
    <Dialog class="cs-dialog" title={tl('Chart settings')} onClose={() => props.onClose()}>
      <div class="set">
        <nav class="set-nav" role="tablist">
          <For each={TABS}>
            {(name, i) => (
              <button role="tab" classList={{ on: tab() === i() }} aria-selected={tab() === i()} onClick={() => setTab(i())}>
                {tl(name)}
              </button>
            )}
          </For>
        </nav>
        <div class="set-body cs-body">
          <Show when={tab() === 0}>
            <SymbolTab />
          </Show>
          <Show when={tab() === 1}>
            <StatusLine />
          </Show>
          <Show when={tab() === 2}>
            <Scales />
          </Show>
          <Show when={tab() === 3}>
            <Canvas />
          </Show>
          <Show when={tab() === 4}>
            <TradesSettings market={marketOf(props.panel)} get={get} set={set} Row={Row} />
          </Show>
          <Show when={tab() === 5}>
            <Theme />
          </Show>
        </div>
      </div>
      <footer>
        <button class="btn" disabled={!props.panel.chartTheme} data-tip="This chart's colours and settings back to the workspace's theme" onClick={() => patchPanel(props.panel.id, { chartTheme: undefined })}>
          {tl('Reset to theme')}
        </button>
        <span class="spacer" />
        <button class="btn" disabled={!props.panel.chartTheme} data-tip="This chart's look on every chart: the workspace's theme takes it" onClick={applyAll}>
          {tl('Apply to all charts')}
        </button>
        <button class="btn primary" onClick={() => props.onClose()}>
          {tl('Close')}
        </button>
      </footer>
    </Dialog>
  );
}
