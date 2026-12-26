/**
 * The trends layer of a chart: a stock's trends over its 30-week average drawn
 * on the chart's own bars, and the strips under it, as the engine draws a
 * script's (`set_formula`, crates/render): text for what each part is, numbers
 * for where. Worked out for whatever bars the chart has. Pure.
 */
import type { StrategyDrawing } from '../engine/protocol';
import { hexRgb, luminance, readable } from './contrast';
import { limitOf, penOf, restOf, styleOf, trendColour, TREND_ITEMS, trendOn, WORDS } from './trend-options';
import { type History, type MarketDay, type Reading, readTrends, type Stretch } from './winner-study';
import type { Growth } from './winners';

type Look = Record<string, string | undefined>;
export interface LayerInput {
  history: History;
  market: readonly MarketDay[];
  /** When each closed bar opens, ms. */
  time: Float64Array;
  high: Float64Array;
  low: Float64Array;
  close: Float64Array;
  volume: Float64Array;
  /** The chart's Pocket Pivot Volume marks the Bull Snorts already. */
  snortsDrawn?: boolean;
  look: Look;
  /** A colour of the chart's by name. */
  theme(name: string): string;
  tl(s: string): string;
}

/** A height counted from the pane's top in pixels, and from its foot (crates/render `FROM_TOP`). */
const TOP = 1e15;
const top = (px: number) => TOP + px;
const foot = (px: number) => -TOP - px;
const DAY = 86_400_000;
const RIBBON = 19;
/** Growth on next to nothing runs to thousands: drawn no further than this, its figure written as it is. */
const GROWTH_MOST = 150;

/** `#rrggbb[aa]` as the engine takes it. */
export function rgba(c: string, part = 1): number {
  const hex = /^#[0-9a-f]{6}([0-9a-f]{2})?$/i.test(c) ? c.slice(1) : '808080';
  const a = hex.length === 8 ? parseInt(hex.slice(6), 16) : 255;
  return ((parseInt(hex.slice(0, 6), 16) * 256 + Math.round(a * part)) >>> 0) as number;
}
const sign = (v: number) => `${v < 0 ? '−' : '+'}${Math.abs(v).toFixed(0)}%`;

class Part {
  private meta: string[] = [];
  private values: number[] = [];
  constructor(
    readonly id: string,
    readonly label: string,
    own: boolean,
  ) {
    this.meta.push(`pane\t${own ? 1 : 0}`);
  }
  private add(row: (string | number)[], values: ArrayLike<number>): void {
    this.meta.push(row.map((x) => String(x).replace(/[\t\n]/g, ' ')).join('\t'));
    for (let i = 0; i < values.length; i += 1) this.values.push(values[i]!);
  }
  plot(kind: 'line' | 'histogram' | 'level', colour: number, width: number, style: number, title: string, series: ArrayLike<number>, bars?: ArrayLike<number>): void {
    this.add(['plot', kind, colour, Math.round(width * 10), style, 0, bars ? 1 : 0, title], series);
    if (bars) for (let i = 0; i < bars.length; i += 1) this.values.push(bars[i]!);
  }
  /** A figure in the legend alone, nothing drawn. */
  figure(colour: number, title: string, series: ArrayLike<number>): void {
    this.plot('line', colour, 0, 0, title, series);
  }
  /** Columns from `base` to each bar's figure, a colour each; 0 draws none. */
  columns(base: number, series: Float64Array, colours: ArrayLike<number>, title: string): void {
    const from = series.map((v) => (Number.isFinite(v) ? base : NaN));
    this.add(['candles', 0, 1, 1, 0, title], [...from, ...series.map((v) => Math.max(v, base)), ...series.map((v) => Math.min(v, base)), ...series, ...Array.from(colours), ...Array.from(colours)]);
  }
  /** Between two lines, by their places among the plots, a colour a bar. */
  fill(a: number, b: number, colours: ArrayLike<number>): void {
    this.add(['fill', a, b, 0, 1], colours);
  }
  /** Rows as high as the pane together, the first at the top: each a name and a colour a bar. */
  rows(names: string[], colours: readonly ArrayLike<number>[]): void {
    this.add(['rows', names.join('\u001f')], colours.flatMap((c) => Array.from(c)));
  }
  /** A shape under a bar's low (●, ■), clear of the others there; its words when the pointer is on it. */
  under(colour: number, shape: string, words: string, i: number): void {
    this.add(['label', colour, 0, 5, 1, 0, `${shape}\u001f${words}`], [i, 0]);
  }
  /** The chart's own volume bars, a colour each; 0 leaves one as it is. */
  volumes(colours: ArrayLike<number>): void {
    this.add(['volumes'], colours);
  }
  bg(colours: ArrayLike<number>): void {
    this.add(['bg'], colours);
  }
  line(colour: number, width: number, style: number, x1: number, y1: number, x2: number, y2: number): void {
    this.add(['line', colour, Math.round(width * 10), style, 0], [x1, y1, x2, y2]);
  }
  box(fill: number, border: number, x1: number, y1: number, x2: number, y2: number): void {
    this.add(['box', fill, border, 10], [x1, y1, x2, y2]);
  }
  /** `place`: 0 over, 1 under, 4 on it; `plain`: words alone. */
  say(colour: number, place: number, plain: boolean, text: string, x: number, y: number, size = 1, letters = 0): void {
    this.add(['label', colour, letters, place, size, plain ? 1 : 0, text], [x, y]);
  }
  /** Words over (or under) a stretch at `y`, the longest that fits it, or none. */
  note(colour: number, above: boolean, texts: string[], from: number, to: number, y: number): void {
    this.add(['note', above ? 1 : 0, colour, texts.join('\u001f')], [from, to, y]);
  }
  /** `row`: which of how many rows that fill the pane together, `0/1` the whole of it; none, a strip along its top. */
  ribbon(fill: number, texts: string[], from: number, to: number, row?: string): void {
    this.add(['ribbon', fill, 0, texts.join('\u001f'), ...(row ? [row] : [])], [from, to]);
  }
  done(): StrategyDrawing {
    return { id: this.id, label: this.label, meta: `${this.meta.join('\n')}\n`, values: Float64Array.from(this.values) };
  }
}

/** The bar a day is in: the last to open on it or before; −1 before the first. */
export function barOf(time: Float64Array, day: string): number {
  const until = Date.parse(`${day}T00:00:00Z`) + DAY;
  let [a, b] = [0, time.length];
  while (a < b) {
    const m = (a + b) >> 1;
    if (time[m]! < until) a = m + 1;
    else b = m;
  }
  return a - 1;
}

/** A figure of certain days, joined from one to the next on the bars between; nothing after the last. */
function joined(time: Float64Array, points: readonly (readonly [string, number | null])[]): Float64Array {
  const out = new Float64Array(time.length).fill(NaN);
  let [was, v] = [-1, NaN];
  for (const [day, value] of points) {
    const i = barOf(time, day);
    const now = value ?? NaN;
    // Of several days in one bar, the last.
    if (i >= 0 && i === was) out[i] = now;
    else if (i >= 0) {
      for (let k = Math.max(0, was + 1); k <= i; k += 1) out[k] = was < 0 || !Number.isFinite(v) || !Number.isFinite(now) ? (k === i ? now : NaN) : v + ((now - v) * (k - was)) / (i - was);
    }
    [was, v] = [i, now];
  }
  return out;
}

/** What a stretch says along the top, the longest that fits. */
export function ribbonWords(s: Stretch, tl: (s: string) => string): string[] {
  const wks = `${s.weeks} ${tl(s.weeks === 1 ? 'wk' : 'wks')}`;
  if (s.kind === 'under') return [`${tl('under')}, ${wks}`, tl('under'), ''];
  const rise = sign(s.trend!.rise);
  if (s.kind === 'false') return [`× ${rise}, ${wks}`, `×`, ''];
  if (s.kind === 'early') return [`${tl('over')}, ${wks}: ${tl('too early to tell')}`, `${tl('over')}, ${wks}`, tl('over'), ''];
  return [`${tl('Trend')} ${s.trend!.n}  ${rise}  ${wks}`, `${s.trend!.n}  ${rise}  ${wks}`, `${s.trend!.n}  ${rise}`, `${s.trend!.n}`, ''];
}

/** The chart's own bars that are pocket pivots, 1 each, as the Pocket Pivot Volume indicator counts them as it comes
 *  (crates/frost-script/sources/ppv.frost): closed up, on more volume than any bar that closed down of the ten before. */
export function pocketPivots(close: Float64Array, volume: Float64Array): Float64Array {
  return close.map((c, i) => {
    if (i < 11 || !(c > close[i - 1]!)) return 0;
    let most = 0;
    for (let k = i - 10; k < i; k += 1) if (close[k]! < close[k - 1]!) most = Math.max(most, volume[k]!);
    return volume[i]! > most ? 1 : 0;
  });
}

/** The average volume of the 50 bars to each, itself among them; NaN before there are. */
function usual(volume: Float64Array): Float64Array {
  let sum = 0;
  return volume.map((v, i) => {
    sum += v - (i >= 50 ? volume[i - 50]! : 0);
    return i >= 49 ? sum / 50 : NaN;
  });
}

/** The bars on more than their average volume that are no pocket pivot by name: 1 closed up, −1 down, 0 neither. As the same indicator. */
export function loudBars(close: Float64Array, volume: Float64Array): Float64Array {
  const avg = usual(volume);
  return close.map((c, i) => (i > 0 && volume[i]! > avg[i]! ? Math.sign(c - close[i - 1]!) : 0));
}

/** How many times the average volume a Bull Snort had, by bar, or 0: three times or more, closed in the top 35% of its range and up (crates/screens `bull_snort`). */
export function bullSnorts(high: Float64Array, low: Float64Array, close: Float64Array, volume: Float64Array): Float64Array {
  const avg = usual(volume);
  return close.map((c, i) => {
    const range = high[i]! - low[i]!;
    return avg[i]! > 0 && volume[i]! >= 3 * avg[i]! && range > 0 && c >= low[i]! + 0.65 * range && c > close[i - 1]! ? volume[i]! / avg[i]! : 0;
  });
}

const PPV = 'fx-tradoor.ppv';
/** The place of "Bull Snort" among that indicator's settings (crates/frost-script/sources/ppv.frost). */
export const SNORT_INPUT = 12;
/** Whether a chart's Pocket Pivot Volume, on and shown, marks the Bull Snorts itself. */
export function marksSnorts(studies: string, hidden: string): boolean {
  const off = hidden.split(',');
  return studies.split(',').some((id) => (id === PPV || id.startsWith(`${PPV}:`)) && !off.includes(id) && !(Number(id.split(':')[1 + SNORT_INPUT]) < 0));
}

/** Each strip's name by its style: its legend's, and in a picture. */
export const BREADTH_NAMES: Record<string, string> = { score: 'Market breadth score', heat: 'Stocks above their average, heat', phase: 'Market phase', lines: 'Stocks above their average, %' };
export const MOVER_NAMES: Record<string, string> = { both: 'Stocks up and down 4% a day', heat: 'Stocks up and down 4%, heat', heatDelta: 'Stocks up and down 4%, heat, smooth delta', heatAll: 'Stocks up and down 4%, heat, 10-day averages', columns: 'Up 4% less down 4%, by the day', line: 'Up 4% less down 4%, 10-day average' };

/** The market in a word, from the shares of stocks above their 200 and 20-day averages; none before both are known. */
export function phaseOf(above200: number, above20: number): 'Strong' | 'Pullback' | 'Recovering' | 'Weak' | '' {
  if (!Number.isFinite(above200) || !Number.isFinite(above20)) return '';
  return above200 >= 50 ? (above20 >= 50 ? 'Strong' : 'Pullback') : above20 >= 50 ? 'Recovering' : 'Weak';
}

export function drawTrends(o: LayerInput): StrategyDrawing[] {
  const { time, look, theme, tl } = o;
  const n = time.length;
  if (!n) return [];
  const on = (k: string) => trendOn(look, k);
  const ink = (k: string) => rgba(trendColour(look, TREND_ITEMS.find((i) => i.key === k)!, theme));
  const pen = (k: string) => penOf(look, k, theme);
  const words = on(WORDS);
  /** The market's days, but for those after the last bar: a stock that stopped trading has bars no longer. */
  const barMs = Math.max(DAY, n > 3 ? Math.min(time[n - 1]! - time[n - 2]!, time[n - 2]! - time[n - 3]!, time[n - 3]! - time[n - 4]!) : DAY);
  const market = o.market.filter((d) => Date.parse(`${d.day}T00:00:00Z`) < time[n - 1]! + barMs);
  // Words alone, on the chart's own ground: a colour picked for a line may not read there.
  const ground = hexRgb(theme('background').slice(0, 7));
  const legible = (c: string) => rgba(readable(c.slice(0, 7), [ground], luminance(ground) > 0.18 ? [0, 0, 0] : [255, 255, 255]));
  /** A quiet tag by a bar: small letters in the part's colour on a tint of it. */
  const tag = (p: Part, colour: string, place: number, text: string, x: number, y: number) => {
    const tint = hexRgb(colour.slice(0, 7)).map((v, i) => Math.round(ground[i]! + (v - ground[i]!) * 0.16)) as typeof ground;
    p.say(((tint[0] * 65536 + tint[1] * 256 + tint[2]) * 256 + 225) >>> 0, place, false, text, x, y, 0, rgba(readable(colour.slice(0, 7), [tint], luminance(ground) > 0.18 ? [0, 0, 0] : [255, 255, 255])));
  };
  const read: Reading = readTrends(o.history, limitOf(look), restOf(look));
  const at = (day: string) => (Date.parse(`${day}T00:00:00Z`) >= time[n - 1]! + barMs ? n : barOf(time, day));
  // Of what is before the chart's first bar, or after its last, nothing is drawn; what began before begins at its edge.
  const seen = (i: number) => i >= 0 && i < n;
  const out: StrategyDrawing[] = [];

  /** Each trend's start and end from `head` pixels under a pane's top to its foot. */
  const edges = (p: Part, head: number) => {
    for (const t of read.trends) {
      const [a, b] = [at(t.start), t.end === null ? -1 : at(t.end)];
      if (t.kind === 'false') {
        if (!on('trFalse')) continue;
        const q = pen('trFalse');
        if (seen(a)) p.line(rgba(q.colour), q.width, q.line, a, top(head), a, foot(0));
        continue;
      }
      if (on('trStart') && seen(a)) {
        const q = pen('trStart');
        p.line(rgba(q.colour), q.width, q.line, a, top(head), a, foot(0));
      }
      if (on('trEnd') && seen(b)) {
        const q = pen('trEnd');
        p.line(rgba(q.colour), q.width, q.line, b, top(head), b, foot(0));
      }
    }
  };

  // ------------------------------------------------------------ on the candles
  const main = new Part('ws', tl('Trends'), false);
  if (on('trOver') || on('trUnder')) {
    const bg = new Float64Array(n);
    const [over, under, falses] = [on('trOver') ? ink('trOver') : 0, on('trUnder') ? ink('trUnder') : 0, on('trOver') && on('trFalse') ? rgba(pen('trFalse').colour.slice(0, 7), 0.12) : 0];
    for (const s of read.stretches) {
      const [a, b] = [Math.max(0, at(s.from)), s.to === null ? n : at(s.to)];
      const c = s.kind === 'under' ? under : s.kind === 'false' ? falses : over;
      for (let i = a; i < b; i += 1) bg[i] = c;
    }
    main.bg(bg);
  }
  if (on('trRests')) {
    const q = pen('trRests');
    const c = rgba(q.colour);
    for (const t of read.trends) {
      for (const r of t.rests) {
        const [a, b] = [at(r.from), Math.min(n - 1, at(r.to))];
        if (!seen(b) || a >= n) continue;
        const x = Math.max(0, a);
        main.box(rgba(q.colour.slice(0, 7), 0.08), 0, x, r.high, b, r.low);
        for (const [x1, y1, x2, y2] of [[x, r.high, b, r.high], [x, r.low, b, r.low], [x, r.high, x, r.low], [b, r.high, b, r.low]] as const) main.line(c, q.width, q.line, x1, y1, x2, y2);
if (words) {
          const [wks, depth] = [`${r.weeks} ${tl('wks')}`, sign(r.depth)];
          main.note(legible(q.colour), false, [`${tl(r.on ? 'resting' : 'rest')} ${wks}, ${depth}`, `${wks}, ${depth}`], x, b, r.low);
        }
      }
    }
  }
  edges(main, on('trRibbon') ? RIBBON : 0);
  if (words) {
    for (const t of read.trends) {
      const [a, b] = [at(t.start), t.end === null ? -1 : at(t.end)];
      if (t.kind === 'false') {
        if (on('trFalse') && seen(a)) main.say(legible(pen('trFalse').colour), 4, true, '×', a, foot(12), 2);
        continue;
      }
      const name = t.n === null ? '' : ` ${t.n}`;
      if (on('trStart') && seen(a)) tag(main, pen('trStart').colour, 4, `${tl('Start')}${name}`, a, foot(11));
      // A row up: the next start is often close behind.
      if (on('trEnd') && seen(b)) tag(main, pen('trEnd').colour, 4, `${tl('End')}${name}`, b, foot(28));
    }
  }
  if (on('trAvg')) {
    const q = pen('trAvg');
    main.plot('line', rgba(q.colour), q.width, q.line, tl('30-week average'), joined(time, o.history.weeks.map((w) => [w.day, w.average] as const)));
  }
  const pivots = pocketPivots(o.close, o.volume);
  // Nearest the candle, as the indicator's own; none twice where that is on the chart with them.
  if (on('trSnort') && !o.snortsDrawn) {
    const c = ink('trSnort');
    bullSnorts(o.high, o.low, o.close, o.volume).forEach((times, i) => times && main.under(c, '■', `${tl('Bull Snort')} · ${times.toFixed(1)}× ${tl('average volume')}`, i));
  }
  if (on('trPivot')) {
    pivots.forEach((yes, i) => yes && main.under(rgba(pen('trPivot').colour, 0.75), '•', tl('Pocket pivot'), i));
  }
  if (on('trLoud')) {
    const [up, down, pivot, rest] = [on('trLoudUp') ? ink('trLoudUp') : 0, on('trLoudDown') ? ink('trLoudDown') : 0, on('trPivot') ? ink('trPivot') : 0, rgba(theme('text'), 0.22)];
    const loud = loudBars(o.close, o.volume);
    // As the indicator's bars: a pocket pivot's own colour first.
    main.volumes(loud.map((way, i) => (pivots[i] && pivot) || (way > 0 ? up : way < 0 ? down : 0) || rest));
  }
  for (const t of read.trends) {
    if (t.kind === 'false') continue;
    const [s, k] = [t.setup ? at(t.setup.day) : -1, at(t.top)];
    if (on('trSetup') && seen(s)) tag(main, pen('trSetup').colour, 1, words ? tl('Setup') : '▴', s, o.low[s]!);
    // Of one still going the highest so far is no top yet.
    if (on('trTop') && t.ended !== 'open' && seen(k)) tag(main, pen('trTop').colour, 0, words ? tl('Top') : '▾', k, o.high[k]!);
  }
  if (on('trRibbon')) {
    const c = { trend: rgba(pen('trStart').colour, 0.32), early: rgba(pen('trStart').colour, 0.2), under: rgba(pen('trEnd').colour, 0.18), false: rgba(pen('trFalse').colour, 0.16) };
    for (const s of read.stretches) {
      const [a, b] = [Math.max(0, at(s.from)), s.to === null ? n : at(s.to)];
      if (b > a) main.ribbon(c[s.kind], words ? ribbonWords(s, tl) : [''], a, b);
    }
  }
  out.push(main.done());

  // ------------------------------------------------------------ the strips
  const [good, poor] = [on('trGood') ? pen('trGood').colour : '', on('trPoor') ? pen('trPoor').colour : ''];
  /** The good market's colour or the poor one's, so much of it. */
  const tone = (up: boolean, part = 1) => (up ? good && rgba(good, part) : poor && rgba(poor, part)) || 0;
  if (on('trBreadth')) {
    const style = styleOf(look, 'trBreadth');
    const shares = ([['tr200', '200-day', (w: MarketDay) => w.above200], ['tr50', '50-day', (w: MarketDay) => w.above50], ['tr20', '20-day', (w: MarketDay) => w.above20]] as const).map(([k, name, get]) => ({ k, name, of: joined(time, market.map((w) => [w.day, get(w)] as const)) }));
    const p = new Part('ws-trBreadth', tl(BREADTH_NAMES[style]!), true);
    const ink = rgba(theme('text'));
    const middle = () => p.line(rgba(theme('text'), 0.4), 1, 2, 0, 50, n, 50);
    if (style === 'lines') {
      edges(p, 0);
      middle();
      for (const { k, name, of } of shares) {
        if (!on(k)) continue;
        const q = pen(k);
        p.plot('line', rgba(q.colour), q.width, q.line, tl(name), of);
      }
    } else if (style === 'score') {
      edges(p, 0);
      middle();
      const score = shares[0]!.of.map((v, i) => (v + shares[1]!.of[i]! + shares[2]!.of[i]!) / 3);
      p.columns(50, score, score.map((v) => (Number.isFinite(v) ? tone(v >= 50) : 0)), tl('Score'));
    } else {
      const [far, , near] = shares.map((x) => x.of) as [Float64Array, Float64Array, Float64Array];
      if (style === 'heat') {
        // The quickest to turn on top; half of the stocks is no colour, 15% or 85% all of it.
        const rows = [...shares].reverse();
        p.rows(rows.map((x) => tl(x.name)), rows.map((x) => x.of.map((v) => (Number.isFinite(v) ? tone(v >= 50, Math.min(1, Math.abs(v - 50) / 35)) : 0))));
      } else {
        for (let a = 0, b = 0; a < n; a = b) {
          const phase = phaseOf(far[a]!, near[a]!);
          for (b = a + 1; b < n && phaseOf(far[b]!, near[b]!) === phase; ) b += 1;
          if (phase) p.ribbon(tone(phase === 'Strong' || phase === 'Pullback', phase === 'Strong' || phase === 'Weak' ? 1 : 0.4), words ? [tl(phase), ''] : [''], a, b, '0/1');
        }
      }
      edges(p, 0);
      for (const x of [...shares].reverse()) if (style === 'heat' || x.k !== 'tr50') p.figure(ink, tl(x.name), x.of);
    }
    out.push(p.done());
  }
  if (on('trMovers')) {
    const style = styleOf(look, 'trMovers');
    const p = new Part('ws-trMovers', tl(MOVER_NAMES[style]!), true);
    edges(p, 0);
    /** Ten days' average of a day's figure, of days whatever the bars; none before there are ten. */
    const tenDays = (of: (d: MarketDay) => number) => joined(time, market.map((d, i) => [d.day, i < 9 ? null : market.slice(i - 9, i + 1).reduce((s, x) => s + of(x), 0) / 10] as const));
    const less = (d: MarketDay) => d.up4 - d.down4;
    if (style === 'line') {
      const line = tenDays(less);
      const tones = (part: number) => line.map((v) => (Number.isFinite(v) ? tone(v >= 0, part) : 0));
      p.plot('level', rgba(theme('text'), 0.4), 1, 0, '', new Float64Array(n));
      p.plot('line', rgba(theme('text')), 2, 0, tl('Average of 10 days'), line, tones(1));
      p.fill(0, 1, tones(0.15));
    } else {
      const [up, down] = [new Float64Array(n).fill(NaN), new Float64Array(n).fill(NaN)];
      // A day's own count; of a longer bar, its days' average.
      const count = new Uint16Array(n);
      for (const d of market) {
        const i = at(d.day);
        if (!seen(i)) continue;
        const k = (count[i]! += 1);
        up[i] = k === 1 ? d.up4 : up[i]! + (d.up4 - up[i]!) / k;
        down[i] = k === 1 ? -d.down4 : down[i]! + (-d.down4 - down[i]!) / k;
      }
      if (style.startsWith('heat')) {
        const all = style === 'heatAll';
        const rows = [all ? tenDays((d) => d.up4) : up, all ? tenDays((d) => d.down4) : down.map((v) => -v), style === 'heat' ? up.map((v, i) => v + down[i]!) : tenDays(less)] as const;
        // The heaviest days have all of the colour: as heavy as one in twenty of those there are.
        const most = (v: Float64Array) => { const all = [...v].filter(Number.isFinite).map(Math.abs).sort((a, b) => a - b); return Math.max(1, all[Math.floor(all.length * 0.95)] ?? 1); };
        const deep = (v: Float64Array, is: (x: number) => boolean) => { const m = most(v); return v.map((x) => (Number.isFinite(x) ? tone(is(x), Math.min(1, Math.abs(x) / m)) : 0)); };
        const names = [all ? tl('Up, 10 days') : tl('Up 4%'), all ? tl('Down, 10 days') : tl('Down 4%'), style === 'heat' ? tl('Delta') : tl('Delta, 10 days')];
        p.rows(names, [deep(rows[0], () => true), deep(rows[1], () => false), deep(rows[2], (x) => x >= 0)]);
        rows.forEach((v, i) => p.figure(rgba(theme('text')), names[i]!, v));
      } else if (style === 'columns') {
        const net = up.map((v, i) => v + down[i]!);
        p.plot('level', rgba(theme('text'), 0.4), 1, 0, '', new Float64Array(n));
        p.columns(0, net, net.map((v) => (Number.isFinite(v) ? tone(v >= 0) : 0)), tl('Up less down'));
      } else {
        if (on('trUp4')) p.plot('histogram', ink('trUp4'), 1, 0, tl('Up 4%'), up);
        if (on('trDown4')) p.plot('histogram', ink('trDown4'), 1, 0, tl('Down 4%'), down);
      }
    }
    out.push(p.done());
  }
  if (on('trGrowth')) {
    const p = new Part('ws-trGrowth', tl('Sales and profit growth vs a year ago, %'), true);
    const reports = growthsOf(o.history).map((g, k, all) => ({ ...g, a: Math.max(0, at(g.day)), b: k + 1 < all.length ? at(all[k + 1]!.day) : n })).filter((g) => g.b > g.a);
    const said = (v: number, yearly: boolean) => { const t = v > 999.5 ? '>+999%' : sign(v); return yearly ? [`${t} ${tl('yr')}`, t] : [t]; };
    if (styleOf(look, 'trGrowth') === 'heat') {
      // A row for each, a cell a report: how strong the growth is by its colour, its figure in it.
      const kinds = ([['trSales', tl('Sales'), 'sales'], ['trProfit', tl('Profit'), 'profit']] as const).filter(([k]) => on(k));
      kinds.forEach(([, , of], row) => {
        for (const g of reports) {
          const v = g[of];
          if (v !== null) p.ribbon(tone(v >= 0, 0.12 + 0.68 * Math.min(1, Math.abs(v) / 50)), words ? [...said(v, g.yearly), ''] : [''], g.a, g.b, `${row}/${kinds.length}`);
        }
      });
      edges(p, 0);
      if (kinds.length) p.rows(kinds.map((k) => k[1]), kinds.map(() => new Float64Array(n)));
      for (const [, name, of] of kinds) {
        const v = new Float64Array(n).fill(NaN);
        for (const g of reports) v.fill(g[of] ?? NaN, g.a, g.b);
        p.figure(rgba(theme('text')), name, v);
      }
    } else {
      edges(p, 0);
      // Bars stand on nought, whatever is in view: a line there, which the scale holds.
      p.plot('level', rgba(theme('text'), 0.4), 1, 0, '', new Float64Array(n));
      const [sales, profit] = [new Float64Array(n).fill(NaN), new Float64Array(n).fill(NaN)];
      const drawn = (v: number | null) => (v === null ? NaN : Math.max(-GROWTH_MOST, Math.min(GROWTH_MOST, v)));
      // Every column as wide as the next, four weeks, a pair from the day its report counts.
      const four = n > 1 ? (28 * DAY * (n - 1)) / (time[n - 1]! - time[0]!) : 1;
      for (const g of reports) {
        const w = Math.min(four, (g.b - g.a) * 0.45);
        for (let i = g.a; i < g.b; i += 1) [sales[i], profit[i]] = [drawn(g.sales), drawn(g.profit)];
        for (const [key, v, x] of [['trSales', g.sales, g.a], ['trProfit', g.profit, g.a + w * 1.08]] as const) {
          if (v === null || !on(key)) continue;
          p.box(ink(key), 0, x, 0, x + w, drawn(v));
          if (words) p.note(legible(pen(key).colour), v >= 0, said(v, g.yearly), x - w * 0.6, x + w * 1.6, drawn(v));
        }
      }
      // Not stroked: they give the pane its scale, which a box does not.
      if (on('trSales')) p.plot('line', ink('trSales'), 0, 0, tl('Sales'), sales);
      if (on('trProfit')) p.plot('line', ink('trProfit'), 0, 0, tl('Profit'), profit);
    }
    out.push(p.done());
  }
  return out;
}

/** The quarters, and before the first of them the full years: never both of one time. */
export function growthsOf(h: Pick<History, 'quarters' | 'years'>): (Growth & { yearly: boolean })[] {
  const known = (l: readonly Growth[]) => l.filter((g) => g.sales !== null || g.profit !== null);
  const quarters = known(h.quarters);
  const first = quarters[0]?.day ?? '9999';
  return [...known(h.years).filter((g) => g.day < first).map((g) => ({ ...g, yearly: true })), ...quarters.map((g) => ({ ...g, yearly: false }))];
}
