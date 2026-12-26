/**
 * A frame round a picture (a chart's, the workspace's): what the reader chose,
 * and where everything goes. Pure; lib/frame draws it.
 *
 * All sizes are the picture's own pixels and go by its size, so a frame looks
 * the same round a small picture and a 4K one. The picture itself is never cropped, and
 * never drawn smaller than it is, unless the whole would be past what a canvas takes.
 */
import { luminance } from './contrast';

export type Shape = 'own' | '16:9' | '1:1' | '4:5' | '9:16';
export const SHAPES: readonly { id: Shape; label: string; tip: string; ratio: number | null }[] = [
  { id: 'own', label: 'As it is', tip: 'Keep the picture’s own shape, with the padding you choose', ratio: null },
  { id: '16:9', label: '16:9', tip: 'Wide, for X, YouTube and slides', ratio: 16 / 9 },
  { id: '1:1', label: '1:1', tip: 'Square, for Instagram and WhatsApp', ratio: 1 },
  { id: '4:5', label: '4:5', tip: 'Tall, for an Instagram post', ratio: 4 / 5 },
  { id: '9:16', label: '9:16', tip: 'A phone’s full screen, for stories and shorts', ratio: 9 / 16 },
];

export interface FrameChoice {
  /** Off: pictures are as they always were. */
  on: boolean;
  /** A background's id (lib/frame-backgrounds), `plain` or `image`. */
  bg: string;
  /** The plain background's colour. */
  plain: string;
  shape: Shape;
  /** Padding left and right, and over and under it, 0 to PAD_MAX; corners, 0 to 100; shadow, 0 to 100. */
  pad: number;
  padY: number;
  radius: number;
  shadow: number;
  bar: boolean;
  title: boolean;
  name: boolean;
  /** His own words over a chart, and the symbol they were written for: another symbol's picture says its own name. */
  chartWords: string;
  chartFor: string;
  /** His own words over a workspace. */
  workspaceWords: string;
}

export const FRAME_DEFAULTS: Readonly<FrameChoice> = { on: false, bg: 'aurora', plain: '#2f6df6', shape: 'own', pad: 7, padY: 7, radius: 35, shadow: 60, bar: false, title: false, name: false, chartWords: '', chartFor: '', workspaceWords: '' };
export const WORDS_MAX = 80;
export const PAD_MAX = 30;

const within = (v: unknown, min: number, max: number, usual: number): number => (typeof v === 'number' && Number.isFinite(v) ? Math.min(max, Math.max(min, v)) : usual);

/** What was kept, whatever it holds: anything not understood is as it comes. */
export function readChoice(raw: unknown, known: (bg: string) => boolean): FrameChoice {
  const d = FRAME_DEFAULTS;
  if (!raw || typeof raw !== 'object') return { ...d };
  const r = raw as Record<string, unknown>;
  const flag = (k: 'on' | 'bar' | 'title' | 'name') => (typeof r[k] === 'boolean' ? (r[k] as boolean) : d[k]);
  const words = (k: string, max: number) => (typeof r[k] === 'string' ? (r[k] as string).slice(0, max) : '');
  return {
    on: flag('on'),
    bg: typeof r.bg === 'string' && known(r.bg) ? r.bg : d.bg,
    plain: typeof r.plain === 'string' && /^#[0-9a-f]{6}$/i.test(r.plain) ? r.plain : d.plain,
    shape: SHAPES.some((s) => s.id === r.shape) ? (r.shape as Shape) : d.shape,
    pad: within(r.pad, 0, PAD_MAX, d.pad),
    // One kept from before there were two is both.
    padY: within(r.padY, 0, PAD_MAX, within(r.pad, 0, PAD_MAX, d.padY)),
    radius: within(r.radius, 0, 100, d.radius),
    shadow: within(r.shadow, 0, 100, d.shadow),
    bar: flag('bar'),
    title: flag('title'),
    name: flag('name'),
    chartWords: words('chartWords', WORDS_MAX),
    chartFor: words('chartFor', 40),
    workspaceWords: words('workspaceWords', WORDS_MAX),
  };
}

/** What a picture is of: a chart's symbol with its timeframe and exchange, or the workspace. */
export interface Subject {
  kind: 'chart' | 'workspace';
  symbol: string;
  detail: string;
}

/** What the title says: his words where they are for this, else a chart's symbol; nothing for a workspace without any. */
export function titleOf(c: FrameChoice, of: Subject): { text: string; detail: string } | null {
  if (!c.title) return null;
  if (of.kind === 'workspace') return c.workspaceWords.trim() ? { text: c.workspaceWords.trim(), detail: '' } : null;
  return c.chartWords.trim() && c.chartFor === of.symbol ? { text: c.chartWords.trim(), detail: '' } : { text: of.symbol, detail: of.detail };
}

/** The most pixels a framed picture is made of, and its longest side: what browsers' canvases take. */
export const FRAME_MAX_PIXELS = 120_000_000;
export const FRAME_MAX_SIDE = 16_384;

export interface FrameLayout {
  /** The whole picture's size. */
  width: number;
  height: number;
  /** The picture within it, at its own size to the pixel. */
  x: number;
  y: number;
  w: number;
  h: number;
  /** The window bar over it, 0 with none; the corners' radius; the shadow's softness and drop. */
  bar: number;
  radius: number;
  blur: number;
  drop: number;
  /** The title's and name's middle and size, where there are any. */
  title: { y: number; size: number } | null;
  name: { y: number; size: number } | null;
  /** 1, or less where the whole is past what a canvas takes: drawn that much smaller. */
  scale: number;
}

export function frameLayout(w: number, h: number, c: Pick<FrameChoice, 'shape' | 'pad' | 'padY' | 'radius' | 'shadow' | 'bar'>, has: { title: boolean; name: boolean }): FrameLayout {
  // One unit for every size: a long thin picture's frame is no thicker than a square one's of as many pixels.
  const u = Math.sqrt(w * h);
  const [pad, padY] = [c.pad, c.padY].map((v) => Math.round((u * v) / 100)) as [number, number];
  const bar = c.bar ? Math.round(u * 0.036) : 0;
  const ratio = SHAPES.find((s) => s.id === c.shape)?.ratio ?? null;
  /** Text `k` times its usual size: the sizes, and the room it takes over and under the card. */
  const texts = (k: number) => {
    const [title, name] = [has.title ? Math.round(u * 0.03 * k) : 0, has.name ? Math.round(u * 0.0185 * k) : 0];
    const [over, under] = [title && Math.round(title * 2.1), name && Math.round(name * 2.5)];
    return { title, name, over, under };
  };
  const sized = (k: number) => {
    const t = texts(k);
    // Text keeps off the edge however thin the room.
    const edge = t.over || t.under ? Math.max(padY, Math.round(u * 0.02)) : padY;
    const [least, tall] = [w + pad * 2, h + bar + t.over + t.under + edge * 2];
    if (ratio === null) return { t, edge, width: least, height: tall, spare: 0 };
    const [width, height] = least / tall < ratio ? [Math.ceil(tall * ratio), tall] : [least, Math.ceil(least / ratio)];
    return { t, edge, width, height, spare: height - tall };
  };
  let s = sized(1);
  // A tall shape has room to spare over a wide picture: larger words, never so large that the whole grows for them.
  if (s.spare > 0 && (has.title || has.name)) {
    const k = Math.min(1.9, Math.sqrt((s.width * s.height) / (s.width * (s.height - s.spare))));
    const larger = sized(k);
    if (larger.width <= s.width && larger.height <= s.height) s = larger;
  }
  const { t, width, height } = s;
  const group = t.over + bar + h + t.under;
  const top = Math.round((height - group) / 2);
  const x = Math.round((width - w) / 2);
  const y = top + t.over + bar;
  const scale = Math.min(1, Math.sqrt(FRAME_MAX_PIXELS / (width * height)), FRAME_MAX_SIDE / width, FRAME_MAX_SIDE / height);
  return {
    width, height, x, y, w, h, bar, scale,
    radius: Math.round((u * 0.05 * c.radius) / 100),
    blur: (u * 0.11 * c.shadow) / 100,
    drop: (u * 0.045 * c.shadow) / 100,
    title: t.title ? { y: top + t.title * 0.7, size: t.title } : null,
    name: t.name ? { y: y + h + t.name * 1.65, size: t.name } : null,
  };
}

// ---------------------------------------------------------------- the text's colour

export type Rgb = [number, number, number];
export const LIGHT_INK = '#ffffff';
export const DARK_INK = '#10151f';
/** WCAG's least for text to read. */
export const READS = 4.5;

const ratioOf = (a: number, b: number) => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
/** The least contrast of `ink` over the pixels it stands on. */
const least = (ink: Rgb, on: readonly Rgb[]) => Math.min(...on.map((p) => ratioOf(luminance(ink), luminance(p))));
const over = (p: Rgb, by: Rgb, a: number): Rgb => [0, 1, 2].map((i) => p[i]! * (1 - a) + by[i]! * a) as Rgb;
const WHITE: Rgb = [255, 255, 255];
const BLACK: Rgb = [16, 21, 31];

/**
 * White or near black, whichever reads better on the pixels behind the words;
 * where neither reads on all of them (a photograph, a gradient from dark to
 * light), a soft plate behind the words, only as strong as it takes.
 */
export function inkFor(on: readonly Rgb[]): { ink: string; plate: string | null; contrast: number } {
  if (!on.length) return { ink: LIGHT_INK, plate: null, contrast: 21 };
  const [light, dark] = [least(WHITE, on), least(BLACK, on)];
  const white = light >= dark;
  const best = Math.max(light, dark);
  if (best >= READS) return { ink: white ? LIGHT_INK : DARK_INK, plate: null, contrast: best };
  const [ink, behind] = white ? [WHITE, BLACK] : [BLACK, WHITE];
  for (let a = 0.15; ; a = Math.min(1, a + 0.05)) {
    const contrast = least(ink, on.map((p) => over(p, behind, a)));
    if (contrast >= READS || a >= 1) return { ink: white ? LIGHT_INK : DARK_INK, plate: `rgba(${behind.join(', ')}, ${a.toFixed(2)})`, contrast };
  }
}
