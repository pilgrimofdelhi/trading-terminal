/** Colours a workspace can override. Chart keys go to the engine; `ui.*` keys
 *  set the page's CSS tokens. Defaults mirror tradoor-render's Theme and styles.css. */

export interface ThemeKey {
  name: string;
  label: string;
  value: string;
}

/** The chart's colours, by the name the engine knows each by: Settings (CHART_LABELS) says what each colours. */
export const CHART_THEME: readonly { name: string; value: string }[] = [
  { name: 'background', value: '#0f0f0f' },
  { name: 'border', value: '#232823' },
  { name: 'text', value: '#7c847d' },
  { name: 'labelBackground', value: '#2a2f2a' },
  { name: 'crosshair', value: '#7c847d' },
  { name: 'bull', value: '#a4c588' },
  { name: 'bear', value: '#d97161' },
  // The page's alone: sent with the line chart's style (ChartPanel), as the engine's theme has no slot for it.
  { name: 'line', value: '#2962ff' },
  { name: 'ribbonFast', value: '#aafd35' },
  { name: 'ribbonSlow', value: '#ff293a' },
  { name: 'ema200', value: '#ffb03a' },
  { name: 'tpo', value: '#5f9f3a' },
  { name: 'tpoOutside', value: '#858c86' },
  { name: 'tpoPoc', value: '#e6f5d3' },
  { name: 'drawing', value: '#ff5fd2' },
  { name: 'drawingSelected', value: '#ffa8e6' },
  { name: 'study0', value: '#7fb2ff' },
  { name: 'study1', value: '#c58fff' },
  { name: 'study2', value: '#ffd166' },
  { name: 'study3', value: '#4ecdc4' },
  { name: 'study4', value: '#ff8fab' },
  { name: 'study5', value: '#9ae66e' },
];

/** The indicator colours a theme may set (lib/inks), `inkBull1` …: each the page sends empty, to be worked out from the theme, until set. */
export const INK_THEME: readonly string[] = 'Bull1 Bull2 Bull3 Bull4 Bear1 Bear2 Bear3 Bear4 Neutral Line1 Line2 Line3 Line4 Line5 Fore High Low Zone Level Signal Quiet Spark'.split(' ').map((n) => `ink${n}`);

/** Whether a colour stands out from a background: the engine's test (Color::readable_on), brightness 45 apart. */
export function readableOn(color: string, background: string): boolean {
  const light = (hex: string) => {
    const v = parseInt(hex.slice(1, 7), 16);
    return 0.299 * (v >> 16) + 0.587 * ((v >> 8) & 255) + 0.114 * (v & 255);
  };
  return Math.abs(light(color) - light(background)) >= 45;
}

/** A study's up and down, and a measure's before it is made to read: the candles' (`get` reads a
 *  theme's colour by name), or the page's where either candle colour is lost on the chart (white on white). */
export function studyTones(get: (name: string) => string): [string, string] {
  const lost = ['bull', 'bear'].some((name) => !readableOn(get(name), get('background')));
  return lost ? [get('ui.bull'), get('ui.bear')] : [get('bull'), get('bear')];
}

/**
 * The candles' parts, kept with the theme: each part on or off (`1`, `0`), and the
 * borders' and wicks' own colours, the body's where none is set. The page sends them
 * with the chart's styles (ChartPanel), as the engine's theme has no slots for them.
 */
export const CANDLE_PARTS = { body: 'candleBody', border: 'candleBorder', wick: 'candleWick', previous: 'candlePrev', last: 'lastLine' } as const;

/** The style entries the engine draws the candles' parts and the grid from (`price/…`, `chart/grid`): none where all are as they always were. */
export function candleStyles(theme: Record<string, string | undefined>): string {
  const on = (key: string, fallback: string) => (theme[key] ?? fallback) === '1';
  const out: string[] = [];
  if (!on(CANDLE_PARTS.body, '1')) out.push('price/body=,1,1');
  if (theme.candleSolid === '1') out.push('price/solid=1');
  if (!on(CANDLE_PARTS.wick, '1')) out.push('price/wickUp=,1,1');
  else if (theme.wickUp || theme.wickDown) out.push(`price/wickUp=${theme.wickUp ?? ''},1`, `price/wickDown=${theme.wickDown ?? ''},1`);
  if (on(CANDLE_PARTS.border, '0')) out.push(`price/borderUp=${theme.borderUp ?? ''},1`, `price/borderDown=${theme.borderDown ?? ''},1`);
  if (on(CANDLE_PARTS.previous, '0')) out.push('price/prev=1');
  // The last price: its line across the chart on or off, its colours the candles' until set.
  if (!on(CANDLE_PARTS.last, '1')) out.push('price/lastLine=,1,1');
  if (theme.lastUp || theme.lastDown) out.push(`price/lastUp=${theme.lastUp ?? ''},1`, `price/lastDown=${theme.lastDown ?? ''},1`);
  // The grid: off unless `grid` is 1, in `gridColor` or the grid and borders' own;
  // both ways, or (`gridAxes`) only the level lines (1) or only the upright ones (2).
  if (theme.grid === '1') out.push(`chart/grid=${theme.gridColor ?? ''},1`, `chart/gridAxes=${theme.gridAxes ?? 0}`);
  // The price pane's room above and below the bars (%), the empty bars right of the last, the price labels' spacing
  // (px), and the lines between panes. Hollow rising candles, and what a line goes through (0 the closes … 6 OHLC/4).
  for (const key of ['marginTop', 'marginBottom', 'rightBars', 'tickGap']) if (theme[key]) out.push(`chart/${key}=${theme[key]}`);
  for (const key of ['hollow', 'lineSource']) if (theme[key]) out.push(`price/${key}=${theme[key]}`);
  // The last price's tag and the countdown, each `0` when off; the crosshair's lines: their pattern (0 solid, 1 dashed, 2 dotted) and width.
  if (theme.lastBadge === '0') out.push('price/lastBadge=,1,1');
  if (theme.countdown === '0') out.push('chart/countdown=,1,1');
  if (theme.crossStyle || theme.crossWidth) out.push(`chart/crosshair=,${theme.crossWidth ?? 1},0,${theme.crossStyle ?? 1}`);
  if (theme.separatorOff === '1') out.push('chart/separator=,1,1');
  else if (theme.separator) out.push(`chart/separator=${theme.separator},1`);
  // The background fading from its own colour at the top to `gradientColor` at the foot (Settings sets one with the switch).
  if (theme.gradient === '1') out.push(`chart/gradient=${theme.gradientColor},1`);
  return out.join(';');
}

/**
 * Volume candles' settings, kept with the theme: what a body's volume is measured against (`volRef`:
 * `0` the bars on the chart, else the N bars up to each one), how big they all are (`volSize`, %: 100, a
 * bar of typical volume as wide as a plain candle) and how hard (`volExag`, %: 100 as is, 200 the heavy bars
 * wider and the quiet ones thinner still). VOLUME_REFS are the choices offered.
 */
export const VOLUME_CANDLES = { ref: 'volRef', size: 'volSize', exag: 'volExag', overlap: 'volOverlap' } as const;
/** How volume candles stand (owner, 2026-12-23): `0` side by side, each taking the room its volume asks for, as
 *  Zerodha's; `1` evenly spaced, a heavy one over its neighbours. */
export const VOLUME_SPACING = [
  { value: '0', label: 'Side by side', tip: 'High-volume candles get more room and quiet ones less, so none overlap. Volume columns line up below their candles.' },
  { value: '1', label: 'Overlapping', tip: 'Every candle gets equal room, so time stays evenly spaced. High-volume candles overlap their neighbours.' },
];
/** Side by side, a width cannot go by the bars on screen: it would change as the chart is scrolled. */
export const VOLUME_WINDOWS = [
  { value: '0', label: 'Last 100 bars', tip: 'Compare each bar with the typical volume of the 100 bars up to it' },
  { value: '50', label: 'Last 50 bars', tip: 'Compare each bar with the typical volume of the 50 bars up to it. This adapts faster when volume picks up.' },
];
export const VOLUME_REFS = [
  { value: '0', label: 'Visible range', tip: 'Compare every bar with the typical volume of the bars on screen, so the widest are the highest-volume bars you can see' },
  { value: '50', label: 'Rolling 50 bars', tip: 'Compare each bar with the typical volume of the 50 bars up to it, so its width does not change as you scroll' },
];

/** What widens by volume, and how: volume candles' bodies and volume bars' stems alike. */
function byVolume(theme: Record<string, string | undefined>): string[] {
  const num = (v: string | undefined, min: number, max: number) => (v !== undefined && Number.isFinite(Number(v)) && Number(v) >= min && Number(v) <= max ? v : null);
  const ref = num(theme[VOLUME_CANDLES.ref], 0, 500);
  const size = num(theme[VOLUME_CANDLES.size], 50, 200);
  const exag = num(theme[VOLUME_CANDLES.exag], 25, 400);
  return [ref !== null && ref !== '0' ? `price/volRef=${ref}` : '', size !== null && size !== '100' ? `price/volSize=${size}` : '', exag !== null && exag !== '100' ? `price/volExag=${exag}` : ''].filter(Boolean);
}

/** The engine's entries for volume candles: none unless the chart is drawn as them. */
export function volumeCandleStyles(theme: Record<string, string | undefined>, on: boolean): string {
  return on ? ['price/volBody=1', ...(theme[VOLUME_CANDLES.overlap] === '1' ? ['price/volOverlap=1'] : []), ...byVolume(theme)].join(';') : '';
}

/** The engine's entries for bars: none unless the chart is drawn as them. */
export function barStyles(theme: Record<string, string | undefined>, on: boolean, { hlc, vol }: { hlc?: boolean; vol?: boolean }): string {
  return on ? ['price/bars=1', ...(hlc ? ['price/barHlc=1'] : []), ...(vol ? ['price/barVol=1', ...byVolume(theme)] : [])].join(';') : '';
}

export const FONT_PX = { name: 'fontPx', value: '11' };

/** The page's text, as a share of its usual size: every size in the CSS is in rem, so one root size moves them all. */
export const TEXT_SCALE = { name: 'ui.textScale', value: '1' };

/** What a chart's legend writes, each `0` when the reader turned it off: the bar's
 *  open, high, low, close, change and volume, the market and timeframe beside the
 *  symbol, an indicator's settings after its name, and its figures. */
export const LEGEND = { bar: 'ui.legendBar', inputs: 'ui.legendInputs', values: 'ui.legendValues' } as const;

/** A faint mark behind every chart: `on` is `1` when shown, `at` where (see WATERMARK_PLACES), `text` the reader's own line. */
export const WATERMARK = { on: 'ui.wm', at: 'ui.wmAt', text: 'ui.wmText', parts: 'ui.wmParts', color: 'ui.wmColor', alpha: 'ui.wmAlpha' } as const;

/** Bold text on the page and on the charts: `1`, or left out. */
export const FONT_BOLD = { name: 'fontBold', value: '0' };

/** Whether the page is light or dark, for the browser's own controls and scrollbars: a theme's, not a swatch. */
export const SCHEME = { name: 'ui.scheme', css: '--scheme' };

export const UI_THEME: readonly (ThemeKey & { css: string })[] = [
  // Stonky's own: Crayons Dark's neutral greys and white accent, with Tradoor's lime and red for up and down.
  { name: 'ui.primary', css: '--primary', label: 'Accent', value: '#f7f7f7' },
  { name: 'ui.bg', css: '--bg', label: 'Page', value: '#080808' },
  { name: 'ui.surface', css: '--surface', label: 'Panels', value: '#0f0f0f' },
  { name: 'ui.border', css: '--border', label: 'Borders', value: '#242424' },
  { name: 'ui.text', css: '--text', label: 'Text', value: '#e6e6e6' },
  { name: 'ui.bull', css: '--bull', label: 'Up', value: '#aafd35' },
  { name: 'ui.bear', css: '--bear', label: 'Down', value: '#ff4d5f' },
];
