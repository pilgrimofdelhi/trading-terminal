/// <reference lib="dom" />
/**
 * The backgrounds a framed picture can stand on, each drawn here on a canvas:
 * no image files. Every one goes by the size it is given, so a tile, the
 * preview and a 4K picture show the same thing. Their colours are the picture's
 * own, not the page's theme.
 */
type Ctx = CanvasRenderingContext2D;
type Rgb = [number, number, number];
/** A soft light: its middle and reach as shares of the width and height, and its colour. */
type Glow = [x: number, y: number, rx: number, ry: number, colour: string];
interface Paint {
  ctx: Ctx;
  w: number;
  h: number;
  /** A hundredth of the picture's middling side: what patterns are measured in. */
  u: number;
  /** The chart's own colours (coloursOf): its background, then its strongest. */
  chart: readonly string[];
}

export interface Background {
  id: string;
  label: string;
  family: 'Gradients' | 'Dark' | 'Pastel' | 'Paper' | 'Patterns';
  draw(p: Paint): void;
}

/** One colour, or several from one side to the other (`deg` as CSS has it: 90 is left to right, 180 down). */
function base({ ctx, w, h }: Paint, deg: number, ...stops: string[]): void {
  const a = ((deg - 90) * Math.PI) / 180;
  const half = (Math.abs(w * Math.cos(a)) + Math.abs(h * Math.sin(a))) / 2;
  const g = ctx.createLinearGradient(w / 2 - Math.cos(a) * half, h / 2 - Math.sin(a) * half, w / 2 + Math.cos(a) * half, h / 2 + Math.sin(a) * half);
  stops.forEach((s, i) => g.addColorStop(stops.length === 1 ? 0 : i / (stops.length - 1), s));
  ctx.fillStyle = g;
  ctx.fillRect(0, 0, w, h);
}

function glows({ ctx, w, h }: Paint, ...list: Glow[]): void {
  for (const [x, y, rx, ry, colour] of list) {
    ctx.save();
    ctx.translate(x * w, y * h);
    ctx.scale(rx * w, ry * h);
    const g = ctx.createRadialGradient(0, 0, 0, 0, 0, 1);
    // Eased out, so no edge is seen where it ends.
    for (const [at, a] of [[0, 1], [0.25, 0.8], [0.5, 0.42], [0.75, 0.12], [1, 0]] as const) g.addColorStop(at, colour + Math.round(a * 255).toString(16).padStart(2, '0'));
    ctx.fillStyle = g;
    ctx.beginPath();
    ctx.arc(0, 0, 1, 0, Math.PI * 2);
    ctx.fill();
    ctx.restore();
  }
}

/** The same numbers every time: a picture made twice is the same picture. */
function dice(seed: number): () => number {
  let s = seed;
  return () => (s = (s * 48_271) % 2_147_483_647) / 2_147_483_647;
}

/** Lines every `step`, both ways from the middle. */
function squares({ ctx, w, h }: Paint, step: number, width: number, colour: string): void {
  ctx.fillStyle = colour;
  for (let x = (w / 2) % step; x < w; x += step) ctx.fillRect(x - width / 2, 0, width, h);
  for (let y = (h / 2) % step; y < h; y += step) ctx.fillRect(0, y - width / 2, w, width);
}

function dots({ ctx }: Paint, x0: number, y0: number, cols: number, rows: number, step: number, r: number, colour: string): void {
  ctx.fillStyle = colour;
  ctx.beginPath();
  for (let i = 0; i < cols; i++) for (let j = 0; j < rows; j++) {
    const [x, y] = [x0 + i * step, y0 + j * step];
    ctx.moveTo(x + r, y);
    ctx.arc(x, y, r, 0, Math.PI * 2);
  }
  ctx.fill();
}

/** A map's height lines: rings round a few hills, each bent the same way as the last. */
function contours({ ctx, w, h, u }: Paint, colour: string): void {
  ctx.strokeStyle = colour;
  ctx.lineWidth = u * 0.13;
  for (const [cx, cy, a, b, seed] of [[0.12, 0.2, 1.3, 1, 1], [0.93, 0.82, 1.1, 1.25, 4]] as const) {
    ctx.beginPath();
    for (let ring = 1; ring <= 26; ring++) {
      for (let k = 0; k <= 180; k++) {
        const t = (k / 180) * Math.PI * 2;
        const r = ring * u * 3.1 * (1 + 0.16 * Math.sin(2 * t + seed) + 0.09 * Math.sin(3 * t + seed * 2 + ring * 0.05) + 0.04 * Math.sin(5 * t + ring * 0.12));
        const [x, y] = [cx * w + Math.cos(t) * r * a, cy * h + Math.sin(t) * r * b];
        if (k) ctx.lineTo(x, y);
        else ctx.moveTo(x, y);
      }
    }
    ctx.stroke();
  }
}

function waves({ ctx, w, h, u }: Paint, colours: readonly string[]): void {
  colours.forEach((colour, i) => {
    const y = h * (0.34 + i * 0.155);
    ctx.fillStyle = colour;
    ctx.beginPath();
    ctx.moveTo(0, h);
    for (let k = 0; k <= 120; k++) {
      const t = k / 120;
      ctx.lineTo(t * w, y + Math.sin(t * 5.2 + i * 1.9) * u * 6 + Math.sin(t * 9.5 + i * 2.7) * u * 2);
    }
    ctx.lineTo(w, h);
    ctx.fill();
  });
}

/** Made-up runs of candles, very faint, one over another so some show on every side of the picture. */
function candles({ ctx, w, h, u }: Paint, up: string, down: string): void {
  const r = dice(77);
  const step = u * 3.4;
  for (const middle of [0.14, 0.5, 0.86]) {
    let at = middle * h;
    for (let x = step * 0.4; x < w; x += step) {
      const next = Math.min((middle + 0.1) * h, Math.max((middle - 0.1) * h, at - (r() - 0.48) * u * 9));
      const [top, foot] = [Math.min(at, next), Math.max(at, next) + u * 0.8];
      ctx.fillStyle = next <= at ? up : down;
      ctx.fillRect(x, top, step * 0.62, foot - top);
      ctx.fillRect(x + step * 0.31 - u * 0.12, top - r() * u * 3, u * 0.24, foot - top + u * 4);
      at = next;
    }
  }
}

export const BACKGROUNDS: readonly Background[] = [
  { id: 'aurora', label: 'Aurora', family: 'Gradients', draw: (p) => (base(p, 135, '#4a12b8', '#c80f7a'), glows(p, [0.75, 1, 0.5, 0.6, '#ff5db4'], [0, 1, 0.55, 0.8, '#8b4dff'], [1, 0, 0.6, 0.8, '#ff1f8f'])) },
  { id: 'sunset', label: 'Sunset', family: 'Gradients', draw: (p) => (base(p, 135, '#ff9a5a', '#ff6f93'), glows(p, [1, 1, 0.65, 0.85, '#c04bd8'], [0, 0, 0.6, 0.85, '#ffd36e'])) },
  { id: 'mint', label: 'Mint', family: 'Gradients', draw: (p) => (base(p, 135, '#0fb5a6', '#0b6ea8'), glows(p, [1, 1, 0.65, 0.85, '#174ea6'], [0, 0, 0.65, 0.85, '#8df0c4'])) },
  { id: 'violet', label: 'Violet sky', family: 'Gradients', draw: (p) => (base(p, 120, '#5b7cfa', '#a56bff'), glows(p, [0, 1, 0.55, 0.85, '#3b49d6'], [1, 0, 0.65, 0.85, '#5fd7ff'])) },
  { id: 'midnight', label: 'Midnight grid', family: 'Dark', draw: (p) => (base(p, 180, '#0b0d14'), glows(p, [0.9, 1, 0.65, 0.75, '#0f4a4a'], [0.2, 0, 0.65, 0.75, '#26306e']), squares(p, p.u * 4.2, p.u * 0.11, '#ffffff12')) },
  { id: 'stonky', label: 'Stonky', family: 'Dark', draw: (p) => (base(p, 180, '#070907'), glows(p, [0, 0, 0.55, 0.65, '#1c2b0b'], [0.5, 1.12, 0.75, 0.75, '#5f9e10'])) },
  { id: 'ember', label: 'Ember', family: 'Dark', draw: (p) => (base(p, 160, '#120a0c', '#1d0b0d'), glows(p, [0.95, 1.05, 0.7, 0.8, '#c2410c'], [0.6, 1.15, 0.5, 0.5, '#f59e0b'], [0, 0, 0.5, 0.6, '#3b1020'])) },
  { id: 'night', label: 'Night sky', family: 'Dark', draw: (p) => {
    base(p, 180, '#060a1c', '#16224a', '#3a2f63');
    const r = dice(9);
    for (let i = 0; i < 190; i++) {
      p.ctx.fillStyle = `rgba(255, 255, 255, ${(0.25 + r() * 0.65).toFixed(2)})`;
      p.ctx.beginPath();
      p.ctx.arc(r() * p.w, r() ** 1.5 * p.h, p.u * (0.07 + r() ** 4 * 0.24), 0, Math.PI * 2);
      p.ctx.fill();
    }
  } },
  { id: 'slate', label: 'Slate', family: 'Dark', draw: (p) => (base(p, 180, '#2b3038', '#1b1f26'), glows(p, [0.5, 0, 0.8, 0.7, '#3d4551'])) },
  { id: 'lavender', label: 'Lavender', family: 'Pastel', draw: (p) => (base(p, 135, '#e9e2ff', '#d5dcff'), glows(p, [1, 0, 0.6, 0.8, '#fbe3f5'], [0, 1, 0.6, 0.8, '#c8c2fa'])) },
  { id: 'peach', label: 'Peach cream', family: 'Pastel', draw: (p) => (base(p, 150, '#ffeedd', '#ffd9cf'), glows(p, [0, 0, 0.6, 0.8, '#fff8e6'], [1, 1, 0.6, 0.8, '#ffc2c7'])) },
  { id: 'pistachio', label: 'Pistachio', family: 'Pastel', draw: (p) => (base(p, 135, '#e4f3d8', '#cfe9dc'), glows(p, [0, 0, 0.6, 0.8, '#f6f9d9'], [1, 1, 0.6, 0.8, '#b3dcd6'])) },
  { id: 'studio', label: 'Studio grey', family: 'Paper', draw: (p) => (base(p, 180, '#eceef1', '#d0d5dc'), glows(p, [0.5, 0, 0.8, 0.7, '#ffffff'])) },
  { id: 'linen', label: 'Linen', family: 'Paper', draw: (p) => {
    base(p, 180, '#ece4d6', '#e2d8c6');
    // Threads across and down, each a little lighter or darker than the cloth.
    const r = dice(31);
    const step = p.u * 0.34;
    const thread = (x: number, y: number, tw: number, th: number) => {
      p.ctx.fillStyle = r() < 0.5 ? `rgba(110, 88, 52, ${(r() * 0.075).toFixed(3)})` : `rgba(255, 255, 255, ${(r() * 0.24).toFixed(3)})`;
      p.ctx.fillRect(x, y, tw, th);
    };
    for (let x = 0; x < p.w; x += step) thread(x, 0, step * 0.7, p.h);
    for (let y = 0; y < p.h; y += step) thread(0, y, p.w, step * 0.7);
  } },
  { id: 'graph', label: 'Graph paper', family: 'Paper', draw: (p) => (base(p, 180, '#fbfaf4'), squares(p, p.u * 2, p.u * 0.07, '#5d8fc42e'), squares(p, p.u * 10, p.u * 0.14, '#5d8fc466')) },
  { id: 'ocean', label: 'Ocean dots', family: 'Patterns', draw: (p) => {
    base(p, 180, '#d9f1ff', '#2f6df6');
    glows(p, [1, 1, 0.65, 0.65, '#1b4fe0'], [0, 0, 0.65, 0.65, '#f3fbff']);
    const step = p.u * 1.9;
    dots(p, p.u * 3, p.h - p.u * 5 - step * 6, 7, 7, step, p.u * 0.24, '#ffffff8c');
    dots(p, p.w - p.u * 3 - step * 6, p.u * 6, 7, 7, step, p.u * 0.24, '#2f6df6b0');
  } },
  { id: 'waves', label: 'Waves', family: 'Patterns', draw: (p) => (base(p, 180, '#e6fbff', '#bdeef2'), waves(p, ['#8fdce6', '#55bfd6', '#2795bd', '#136b99', '#0b4a75'])) },
  { id: 'contours', label: 'Contour lines', family: 'Patterns', draw: (p) => (base(p, 135, '#123c36', '#0c2a2b'), contours(p, '#8fd6b83d')) },
  { id: 'candles', label: 'Faint candles', family: 'Patterns', draw: (p) => (base(p, 160, '#152238', '#0d1626'), glows(p, [0.8, 0, 0.7, 0.8, '#24406b']), candles(p, '#5eead42e', '#fb718526')) },
  { id: 'chart', label: 'Chart colours', family: 'Patterns', draw: (p) => {
    const [page = '#101418', a = '#5b7cfa', b = a] = p.chart;
    const dark = lightness(page) < 0.5;
    // Off the chart's own background, so its edge is seen; the two colours it has most of from the corners.
    base(p, 180, blend(page, dark ? '#ffffff' : '#000000', dark ? 0.09 : 0.06), blend(page, dark ? '#000000' : a, dark ? 0.35 : 0.16));
    glows(p, [0, 0.05, 0.65, 0.95, blend(page, a, dark ? 0.62 : 0.55)], [1, 0.95, 0.65, 0.95, blend(page, b, dark ? 0.62 : 0.55)]);
  } },
];

export const known = (id: string): boolean => id === 'plain' || id === 'image' || BACKGROUNDS.some((b) => b.id === id);

export function paint(ctx: Ctx, w: number, h: number, bg: string, { plain, image, chart }: { plain: string; image: CanvasImageSource | null; chart: readonly string[] }): void {
  ctx.save();
  if (bg === 'image' && image) {
    // Filling it, cut where the shapes differ.
    const [iw, ih] = [(image as HTMLCanvasElement).width, (image as HTMLCanvasElement).height];
    const k = Math.max(w / iw, h / ih);
    ctx.imageSmoothingQuality = 'high';
    ctx.drawImage(image, (w - iw * k) / 2, (h - ih * k) / 2, iw * k, ih * k);
  } else {
    const found = BACKGROUNDS.find((b) => b.id === bg);
    if (found) found.draw({ ctx, w, h, u: Math.sqrt(w * h) / 100, chart });
    else {
      ctx.fillStyle = plain;
      ctx.fillRect(0, 0, w, h);
    }
  }
  ctx.restore();
}

// ---------------------------------------------------------------- colours

const parts = (hex: string): Rgb => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)) as Rgb;
const hexOf = (c: readonly number[]) => `#${c.map((v) => Math.round(v).toString(16).padStart(2, '0')).join('')}`;
export const blend = (a: string, b: string, k: number): string => hexOf(parts(a).map((v, i) => v * (1 - k) + parts(b)[i]! * k));
export const lightness = (hex: string): number => { const [r, g, b] = parts(hex); return (0.299 * r + 0.587 * g + 0.114 * b) / 255; };

/**
 * A picture's own colours from its pixels (RGBA): the one it has most of, its
 * background, then the two strongest that differ, of hues well apart.
 */
export function coloursOf(data: ArrayLike<number>): string[] {
  const plain = new Map<number, number>();
  const hues = Array.from({ length: 12 }, () => ({ n: 0, r: 0, g: 0, b: 0 }));
  for (let i = 0; i < data.length; i += 4) {
    const [r, g, b] = [data[i]!, data[i + 1]!, data[i + 2]!];
    const key = ((r >> 3) << 10) | ((g >> 3) << 5) | (b >> 3);
    plain.set(key, (plain.get(key) ?? 0) + 1);
    const [max, min] = [Math.max(r, g, b), Math.min(r, g, b)];
    const strong = max ? (max - min) / max : 0;
    if (strong < 0.25 || max < 60) continue;
    const d = max - min;
    const hue = max === r ? ((g - b) / d + 6) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
    const box = hues[Math.floor(hue * 2) % 12]!;
    const weight = strong * (max / 255);
    box.n += weight;
    box.r += r * weight;
    box.g += g * weight;
    box.b += b * weight;
  }
  let [most, key] = [0, 0];
  for (const [k, n] of plain) if (n > most) [most, key] = [n, k];
  const page = hexOf([(key >> 10) & 31, (key >> 5) & 31, key & 31].map((v) => (v * 255) / 31));
  const ranked = hues.map((x, i) => ({ ...x, i })).filter((x) => x.n > 0).sort((x, y) => y.n - x.n);
  const first = ranked[0];
  const second = first && ranked.find((x) => { const d = Math.abs(x.i - first.i); return Math.min(d, 12 - d) >= 2; });
  return [page, ...[first, second].flatMap((x) => (x ? [hexOf([x.r / x.n, x.g / x.n, x.b / x.n])] : []))];
}
