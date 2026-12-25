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

/** The groups of the library, in the order shown. */
export const FAMILIES = ['Gradients', 'Dark', 'Pastel', 'Paper', 'Waves', 'Patterns'] as const;
export type Family = (typeof FAMILIES)[number];

export interface Background {
  id: string;
  label: string;
  family: Family;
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

/** Ridges one behind another, the nearest last: `rough` 0 is rolling hills, 1 is peaks. */
function ridges({ ctx, w, h, u }: Paint, colours: readonly string[], from: number, rough: number, seed: number): void {
  const r = dice(seed);
  colours.forEach((colour, i) => {
    const y = h * (from + (i * (0.98 - from)) / colours.length);
    const [a, b, c] = [r() * 9, r() * 9, r() * 9];
    const n = Math.ceil(w / (u * (rough ? 5 : 1.2)));
    ctx.fillStyle = colour;
    ctx.beginPath();
    ctx.moveTo(0, h);
    for (let k = 0; k <= n; k++) {
      const t = (k / n) * (w / u) * 0.05;
      const roll = Math.sin(t + a) * 5 + Math.sin(t * 2.3 + b) * 2.4;
      ctx.lineTo((k / n) * w, y + (roll + rough * (Math.sin(t * 5.1 + c) * 2.5 + (r() - 0.5) * 7)) * u);
    }
    ctx.lineTo(w, h);
    ctx.fill();
  });
}

/** Many fine lines that part and meet, as ribbons in the wind. */
function ribbons({ ctx, w, h, u }: Paint, from: string, to: string, n = 46): void {
  ctx.lineWidth = u * 0.12;
  for (let i = 0; i < n; i++) {
    const k = i / (n - 1);
    ctx.strokeStyle = blend(from, to, k) + 'a6';
    ctx.beginPath();
    for (let s = 0; s <= 90; s++) {
      const t = s / 90;
      const y = h * (0.5 + (k - 0.5) * (0.25 + 0.75 * Math.abs(Math.sin(t * 3.4 + 0.5)))) + Math.sin(t * 6 + k * 2.6) * u * 13;
      if (s) ctx.lineTo(t * w, y);
      else ctx.moveTo(0, y);
    }
    ctx.stroke();
  }
}

/** Discs, or rings of `ring` lines, scattered by `seed`. */
function bubbles({ ctx, w, h, u }: Paint, colours: readonly string[], n: number, big: number, seed: number): void {
  const r = dice(seed);
  for (let i = 0; i < n; i++) {
    ctx.fillStyle = colours[i % colours.length]!;
    ctx.beginPath();
    ctx.arc(r() * w, r() * h, u * big * (0.2 + r() ** 2), 0, Math.PI * 2);
    ctx.fill();
  }
}

/** Rings from a corner, a colour each in turn. */
function rings({ ctx, w, h, u }: Paint, x: number, y: number, step: number, colours: readonly string[]): void {
  for (let i = Math.ceil(Math.hypot(w, h) / (u * step)); i > 0; i--) {
    ctx.fillStyle = colours[i % colours.length]!;
    ctx.beginPath();
    ctx.arc(x * w, y * h, i * u * step, 0, Math.PI * 2);
    ctx.fill();
  }
}

/** Six-sided cells, some filled. */
function hexes({ ctx, w, h, u }: Paint, line: string, fill: string): void {
  const r = dice(12);
  const side = u * 4.2;
  const across = side * Math.sqrt(3);
  ctx.strokeStyle = line;
  ctx.fillStyle = fill;
  ctx.lineWidth = u * 0.12;
  for (let row = 0; row * side * 1.5 < h + side * 2; row++) for (let col = 0; col * across < w + across; col++) {
    const [x, y] = [col * across + (row % 2 ? across / 2 : 0), row * side * 1.5];
    ctx.beginPath();
    for (let k = 0; k < 6; k++) ctx.lineTo(x + Math.sin((k * Math.PI) / 3) * side, y + Math.cos((k * Math.PI) / 3) * side);
    ctx.closePath();
    if (r() < 0.16) ctx.fill();
    ctx.stroke();
  }
}

/** Cut paper: a net of triangles, each shaded a little off its neighbours. */
function facets({ ctx, w, h, u }: Paint, a: string, b: string): void {
  const r = dice(5);
  const [cols, rows] = [Math.ceil(w / (u * 12)), Math.ceil(h / (u * 12))];
  const at = Array.from({ length: rows + 1 }, (_, j) => Array.from({ length: cols + 1 }, (_, i): [number, number] => [((i + (i && i < cols ? (r() - 0.5) * 0.7 : 0)) / cols) * w, ((j + (j && j < rows ? (r() - 0.5) * 0.7 : 0)) / rows) * h]));
  const tri = (...p: [number, number][]) => {
    const k = (p[0]![0] / w + p[0]![1] / h) / 2;
    ctx.fillStyle = ctx.strokeStyle = blend(blend(a, b, k), r() < 0.5 ? '#ffffff' : '#000000', r() * 0.13);
    ctx.lineWidth = u * 0.05;
    ctx.beginPath();
    for (const [x, y] of p) ctx.lineTo(x, y);
    ctx.closePath();
    ctx.fill();
    // Over the hairline between two.
    ctx.stroke();
  };
  for (let j = 0; j < rows; j++) for (let i = 0; i < cols; i++) {
    const [p, q, s, t] = [at[j]![i]!, at[j]![i + 1]!, at[j + 1]![i + 1]!, at[j + 1]![i]!];
    tri(p, q, t);
    tri(q, s, t);
  }
}

function stripes({ ctx, w, h, u }: Paint, wide: number, colours: readonly string[]): void {
  ctx.save();
  ctx.translate(w / 2, h / 2);
  ctx.rotate(-Math.PI / 5);
  const reach = Math.hypot(w, h) / 2;
  for (let x = -reach, i = 0; x < reach; x += u * wide, i++) {
    ctx.fillStyle = colours[i % colours.length]!;
    ctx.fillRect(x, -reach, u * wide + 1, reach * 2);
  }
  ctx.restore();
}

/** Fans of arcs laid as roof tiles, as on old Japanese cloth. */
function fans({ ctx, w, h, u }: Paint, colours: readonly string[]): void {
  const r = u * 5.4;
  for (let row = 0; (row - 1) * r * 0.5 < h; row++) for (let x = row % 2 ? 0 : -r; x < w + r; x += r * 2) {
    for (let k = 0; k < 4; k++) {
      ctx.fillStyle = colours[k % colours.length]!;
      ctx.beginPath();
      ctx.arc(x + r / 2, row * r * 0.5 + r * 0.5, r * (1 - k * 0.25), 0, Math.PI * 2);
      ctx.fill();
    }
  }
}

/** Large soft-edged shapes in from the corners. */
function blobs({ ctx, w, h, u }: Paint, list: readonly [x: number, y: number, r: number, colour: string, seed: number][]): void {
  for (const [x, y, r, colour, seed] of list) {
    ctx.fillStyle = colour;
    ctx.beginPath();
    for (let k = 0; k < 90; k++) {
      const t = (k / 90) * Math.PI * 2;
      const d = r * u * (1 + 0.17 * Math.sin(t * 2 + seed) + 0.1 * Math.sin(t * 3 + seed * 2.3));
      ctx.lineTo(x * w + Math.cos(t) * d, y * h + Math.sin(t) * d);
    }
    ctx.fill();
  }
}

/** Small shapes thrown about: discs, squares, triangles, squiggles. */
function confetti({ ctx, w, h, u }: Paint, colours: readonly string[]): void {
  const r = dice(23);
  const step = u * 9;
  for (let y = step / 2; y < h + step; y += step) for (let x = step / 2; x < w + step; x += step) {
    ctx.save();
    ctx.translate(x + (r() - 0.5) * step * 0.7, y + (r() - 0.5) * step * 0.7);
    ctx.rotate(r() * Math.PI * 2);
    ctx.fillStyle = ctx.strokeStyle = colours[Math.floor(r() * colours.length)]!;
    ctx.lineWidth = u * 0.4;
    ctx.lineCap = 'round';
    ctx.beginPath();
    const what = Math.floor(r() * 4);
    if (what === 0) ctx.arc(0, 0, u * 0.85, 0, Math.PI * 2);
    else if (what === 1) ctx.rect(-u * 0.75, -u * 0.75, u * 1.5, u * 1.5);
    else if (what === 2) (ctx.moveTo(0, -u), ctx.lineTo(u, u * 0.8), ctx.lineTo(-u, u * 0.8), ctx.closePath());
    else for (let k = 0; k <= 16; k++) ctx.lineTo((k / 16 - 0.5) * u * 4, Math.sin((k / 16) * Math.PI * 4) * u * 0.5);
    if (what === 3) ctx.stroke();
    else ctx.fill();
    ctx.restore();
  }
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
  { id: 'chart', label: 'Chart colours', family: 'Gradients', draw: (p) => {
    const [page = '#101418', a = '#5b7cfa', b = a] = p.chart;
    const dark = lightness(page) < 0.5;
    // Off the chart's own background, so its edge is seen; the two colours it has most of from the corners.
    base(p, 180, blend(page, dark ? '#ffffff' : '#000000', dark ? 0.09 : 0.06), blend(page, dark ? '#000000' : a, dark ? 0.35 : 0.16));
    glows(p, [0, 0.05, 0.65, 0.95, blend(page, a, dark ? 0.62 : 0.55)], [1, 0.95, 0.65, 0.95, blend(page, b, dark ? 0.62 : 0.55)]);
  } },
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
  { id: 'waves', label: 'Sea waves', family: 'Waves', draw: (p) => (base(p, 180, '#e6fbff', '#bdeef2'), waves(p, ['#8fdce6', '#55bfd6', '#2795bd', '#136b99', '#0b4a75'])) },
  { id: 'dunes', label: 'Dunes', family: 'Waves', draw: (p) => (base(p, 180, '#ffe9c9', '#ffcf9a'), glows(p, [0.78, 0.18, 0.3, 0.4, '#fff6df']), waves(p, ['#f6c07f', '#e9a35f', '#d58447', '#b56536', '#8d4a2b'])) },
  { id: 'dusk', label: 'Dusk waves', family: 'Waves', draw: (p) => (base(p, 180, '#ffb88a', '#f0779a'), waves(p, ['#d45d9b', '#a24aa0', '#73399a', '#4a2b82', '#291c5c'])) },
  { id: 'hills', label: 'Green hills', family: 'Waves', draw: (p) => (base(p, 180, '#eef7e4', '#cfe8d0'), ridges(p, ['#a9d3b0', '#7dbb94', '#549d7a', '#33795f', '#1d5648'], 0.36, 0, 41)) },
  { id: 'peaks', label: 'Mountains', family: 'Waves', draw: (p) => (base(p, 180, '#dfe9f7', '#f3dfe2'), ridges(p, ['#b9c7de', '#90a4c6', '#647cab', '#3f5788', '#22365f'], 0.34, 1, 18)) },
  { id: 'ribbons', label: 'Ribbons', family: 'Waves', draw: (p) => (base(p, 160, '#0c1030', '#1a0f35'), ribbons(p, '#38bdf8', '#e879f9')) },
  { id: 'ocean', label: 'Ocean dots', family: 'Patterns', draw: (p) => {
    base(p, 180, '#d9f1ff', '#2f6df6');
    glows(p, [1, 1, 0.65, 0.65, '#1b4fe0'], [0, 0, 0.65, 0.65, '#f3fbff']);
    const step = p.u * 1.9;
    dots(p, p.u * 3, p.h - p.u * 5 - step * 6, 7, 7, step, p.u * 0.24, '#ffffff8c');
    dots(p, p.w - p.u * 3 - step * 6, p.u * 6, 7, 7, step, p.u * 0.24, '#2f6df6b0');
  } },
  { id: 'contours', label: 'Contour lines', family: 'Patterns', draw: (p) => (base(p, 135, '#123c36', '#0c2a2b'), contours(p, '#8fd6b83d')) },
  { id: 'candles', label: 'Faint candles', family: 'Patterns', draw: (p) => (base(p, 160, '#152238', '#0d1626'), glows(p, [0.8, 0, 0.7, 0.8, '#24406b']), candles(p, '#5eead42e', '#fb718526')) },
  { id: 'blobs', label: 'Blobs', family: 'Patterns', draw: (p) => (base(p, 180, '#fff4e8'), blobs(p, [[0.02, 0.08, 34, '#ffc7b2', 1], [0.98, 0.9, 40, '#a8d8d0', 2.4], [0.93, 0.05, 22, '#ffe08f', 4], [0.08, 0.98, 24, '#c9b8f2', 5.5]])) },
  { id: 'confetti', label: 'Confetti', family: 'Patterns', draw: (p) => (base(p, 180, '#f7f5ff'), confetti(p, ['#6d5efc', '#ff7a59', '#17b897', '#ffc233', '#ff5fa2'])) },
  { id: 'bubbles', label: 'Bubbles', family: 'Patterns', draw: (p) => (base(p, 135, '#3b82f6', '#7c3aed'), bubbles(p, ['#ffffff17', '#ffffff24', '#9be7ff26'], 46, 17, 61)) },
  { id: 'rings', label: 'Rainbow rings', family: 'Patterns', draw: (p) => (base(p, 180, '#fde9d4'), rings(p, 0, 1, 11, ['#f4735e', '#f9a65a', '#fbd07c', '#7cc6b2', '#3f8fa8'])) },
  { id: 'fans', label: 'Fans', family: 'Patterns', draw: (p) => (base(p, 180, '#cfe0f0'), fans(p, ['#e6eff8', '#c3d7eb', '#e6eff8', '#c3d7eb'])) },
  { id: 'hex', label: 'Honeycomb', family: 'Patterns', draw: (p) => (base(p, 145, '#1b1f2b', '#10131c'), glows(p, [0.85, 0.1, 0.6, 0.8, '#7a4b10']), hexes(p, '#f5b94233', '#f5b9422e')) },
  { id: 'facets', label: 'Cut paper', family: 'Patterns', draw: (p) => facets(p, '#22c1c3', '#5b3fd6') },
  { id: 'stripes', label: 'Stripes', family: 'Patterns', draw: (p) => (base(p, 180, '#ffd9e0'), stripes(p, 6, ['#ffe6ea', '#ffd2da'])) },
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
