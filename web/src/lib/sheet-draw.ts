/**
 * A Screener list drawn as a picture to share: the screen's name large, the
 * day under it, who it is by top right (Settings → Export), a line of facts,
 * then the table — each stock's logo, price, market cap, distance from the
 * list's extreme, a month's sparkline, returns, growth, RS and relative
 * volume — and Stonky's wordmark at the foot. Every colour is the theme's:
 * its surface, text, border, up and down, and shades mixed from them.
 *
 * Drawn on a canvas, at twice its size for a crisp picture, in Inter (bundled
 * in public/fonts/sheet, fetched with the first picture). Loaded with the
 * first export, never with the app.
 */
import { inkFrom, tint, type Ink } from './sheet-ink';
import { EXTREMES, fromExtreme, handleText, heatOf, inr, price, signed, tintShare, tone, type Extreme, type Facts, type HeatColumn, type SheetRow } from './sheet-rows';

export type { Ink } from './sheet-ink';

type Rgb = [number, number, number];

/** A colour as sRGB bytes, whatever CSS it is written in: painted on a pixel and read back. */
function bytesOf(css: string, fallback: Rgb): Rgb {
  const c = document.createElement('canvas');
  c.width = c.height = 1;
  const ctx = c.getContext('2d', { willReadFrequently: true });
  if (!ctx) return fallback;
  ctx.fillStyle = `rgb(${fallback.join(',')})`;
  ctx.fillStyle = css;
  ctx.fillRect(0, 0, 1, 1);
  const [r, g, b] = ctx.getImageData(0, 0, 1, 1).data;
  return [r!, g!, b!];
}

/** The active theme's colours, read off the page. */
export function inkOf(root: HTMLElement = document.documentElement): Ink {
  const probe = document.createElement('span');
  root.append(probe);
  const read = (name: string, fallback: Rgb): Rgb => {
    probe.style.color = `var(${name})`;
    const css = getComputedStyle(probe).color;
    return css ? bytesOf(css, fallback) : fallback;
  };
  const ink = inkFrom({
    surface: read('--surface', [15, 15, 15]),
    text: read('--text', [230, 230, 230]),
    border: read('--border', [36, 36, 36]),
    up: read('--bull', [170, 253, 53]),
    down: read('--bear', [255, 77, 95]),
  });
  probe.remove();
  return ink;
}

// ------------------------------------------------------------------ fonts

/** The families the sheet is drawn in, named so a copy of Inter on the computer is never taken for them. */
const TEXT = 'StonkySheet';
const DISPLAY = 'StonkySheetDisplay';
const FACES: [string, string, string][] = [
  [TEXT, '400', 'Inter-Regular'],
  [TEXT, '600', 'Inter-SemiBold'],
  [TEXT, '700', 'Inter-Bold'],
  [DISPLAY, '900', 'InterDisplay-Black'],
];
let fontsReady: Promise<void> | null = null;

/** The sheet's fonts, fetched once; a font that will not load leaves the system's sans in its place. */
export function loadFonts(): Promise<void> {
  fontsReady ??= Promise.all(
    FACES.map(async ([family, weight, file]) => {
      const face = new FontFace(family, `url(/fonts/sheet/${file}.woff2) format('woff2')`, { weight });
      document.fonts.add(await face.load());
    }),
  ).then(
    () => undefined,
    () => undefined,
  );
  return fontsReady;
}

const font = (weight: number, size: number, display = false) => `${weight} ${size}px ${display ? DISPLAY : TEXT}, Inter, system-ui, -apple-system, 'Segoe UI', sans-serif`;

// ------------------------------------------------------------------ pictures

/** A picture by URL, or null when it will not load. */
export async function image(src: string): Promise<HTMLImageElement | null> {
  const img = new Image();
  img.decoding = 'async';
  img.src = src;
  return img.decode().then(
    () => img,
    () => null,
  );
}

// ------------------------------------------------------------------ the layout, in CSS pixels

/** Across, and the margins about the content. */
const CONTENT = 1180;
const PAD_X = 44;
const PAD_TOP = 40;
const PAD_BOTTOM = 30;
export const SHEET_WIDE = CONTENT + PAD_X * 2;
/** Inter's ascent and its normal line height, in ems. */
const ASC = 0.96875;
const LINE = 1.2109375;
const ROW = 45;
/** The column heads' size, and the picture and handle's top right. */
const HEAD = 15.5;
const FACE = 50;
const HANDLE = 19;
const LOGO = 26;
const SPARK_W = 84;
const SPARK_H = 22;
/** The stock's name and symbol take this much at most; a longer name ends in an ellipsis. */
const STOCK_MOST = 340;

interface Cell {
  text: string;
  weight?: number;
  size?: number;
  color: keyof Ink;
  spacing?: number;
}

interface Column {
  head: string;
  align: 'left' | 'right' | 'center';
  /** Extra room before the column: a gap between groups. */
  gap?: number;
  /** The column's width without padding: fixed, or measured. */
  fixed?: number;
  cell?: (r: SheetRow) => Cell;
  /** What the cell's tint is worked out from; none for an untinted column. */
  heat?: HeatColumn;
}

/** A signed figure, in up's or down's colour (each readable on its own side's tints). */
const num = (v: number | null, digits: number): Cell => {
  const t = tone(v, digits);
  return { text: signed(v, digits), color: t === 'up' ? 'upNum' : t === 'down' ? 'downNum' : v === null ? 'muteNum' : 'text' };
};

function columns(ext: Extreme): Column[] {
  const e = EXTREMES[ext];
  return [
    { head: '', align: 'right', fixed: 22 },
    { head: 'Stock', align: 'left' },
    {
      head: 'Price ₹',
      align: 'right',
      cell: (r) => ({ text: price(r.close), color: 'text' }),
    },
    {
      head: 'M-cap ₹ cr',
      align: 'right',
      cell: (r) => ({ text: inr(r.mcap), color: 'mute' }),
    },
    {
      head: e.column,
      align: 'right',
      heat: 'extreme',
      cell: (r) => {
        const x = fromExtreme(r, ext);
        if (x.at)
          return {
            text: e.at,
            weight: 700,
            size: 12.5,
            color: ext === 'low52' ? 'downNum' : 'upNum',
            spacing: 0.5,
          };
        return { text: signed(x.pct, 1), color: 'muteNum' };
      },
    },
    { head: '1 month', align: 'center', fixed: SPARK_W },
    { head: '1M %', align: 'right', heat: 'ret1m', cell: (r) => num(r.ret1m, 1) },
    { head: '3M %', align: 'right', heat: 'ret3m', cell: (r) => num(r.ret3m, 1) },
    {
      head: 'Sales YoY %',
      align: 'right',
      gap: 16,
      heat: 'salesYoy',
      cell: (r) => num(r.salesYoy, 0),
    },
    { head: 'Profit YoY %', align: 'right', heat: 'profitYoy', cell: (r) => num(r.profitYoy, 0) },
    {
      head: 'RS',
      align: 'right',
      gap: 16,
      heat: 'rs',
      cell: (r) => ({
        text: r.rs === null ? '–' : String(Math.round(r.rs)),
        weight: 700,
        color: r.rs === null ? 'muteNum' : 'textNum',
      }),
    },
    {
      head: 'RVol ×',
      align: 'right',
      heat: 'rvol',
      cell: (r) => ({
        text: r.rvol === null ? '–' : r.rvol.toFixed(1),
        color: 'muteNum',
      }),
    },
    {
      head: 'Smooth',
      align: 'right',
      cell: (r) => ({ text: r.smooth?.score == null ? '–' : `${r.smooth.score}${r.smooth.way === 'falling' ? '↓' : ''}`, color: 'text' }),
    },
  ];
}

/** A stock's name, cut to fit with an ellipsis. */
function fitted(ctx: CanvasRenderingContext2D, text: string, most: number): string {
  if (ctx.measureText(text).width <= most) return text;
  let t = text;
  while (t.length > 1 && ctx.measureText(`${t}…`).width > most) t = t.slice(0, -1);
  return `${t.trimEnd()}…`;
}

export interface SheetPage {
  title: string;
  date: string;
  facts: Facts;
  ext: Extreme;
  /** Every row of the list, for the columns' widths to be the same on every page. */
  all: readonly SheetRow[];
  rows: readonly SheetRow[];
  /** The first row's number on this page, from 1. */
  first: number;
  page: number;
  pages: number;
  ink: Ink;
  avatar: HTMLImageElement | null;
  handle: string;
  logos: ReadonlyMap<string, HTMLImageElement | null>;
  wordmark: HTMLImageElement | null;
  /** Pixels a CSS pixel: 2 for a crisp picture. */
  scale?: number;
}

/** The stock's name as shown, and its symbol. */
const nameOf = (r: SheetRow) => (r.name?.trim() || r.ticker).replace(/\s+(Limited|Ltd\.?)$/i, '');
const symbolOf = (r: SheetRow) => r.ticker.replace(/_/g, '-');

/** One page of the list drawn; its canvas. */
export function drawSheet(p: SheetPage): HTMLCanvasElement {
  const scale = p.scale ?? 2;
  const cols = columns(p.ext);
  const measure = document.createElement('canvas').getContext('2d')!;
  const width = (text: string, weight: number, size: number, spacing = 0) => {
    measure.font = font(weight, size);
    measure.letterSpacing = `${spacing}px`;
    return measure.measureText(text).width;
  };
  // Each column's widest: its head and every cell of the whole list.
  const stockWide = (r: SheetRow) => {
    const name = width(nameOf(r), 600, 14);
    return LOGO + 10 + Math.min(name, STOCK_MOST - LOGO - 10 - 70) + 6 + width(symbolOf(r), 400, 12);
  };
  const natural = cols.map((c, i) => {
    if (c.fixed) return Math.max(c.fixed, width(c.head, 700, HEAD));
    const head = width(c.head, 700, HEAD);
    const cells = p.all.map((r) =>
      i === 1 ? Math.min(STOCK_MOST, stockWide(r)) : c.cell ? (({ text, weight, size, spacing }) => width(text, weight ?? 400, size ?? 14, spacing ?? 0))(c.cell(r)) : 0,
    );
    return Math.max(head, ...cells);
  });
  const pad = (i: number) => (i === 0 ? 10 : 20) + (cols[i]!.gap ?? 0);
  // As a browser lays out a table: the room left over shared by the columns (the number's aside) in proportion to their widths.
  const used = natural.reduce((s, w, i) => s + w + pad(i), 0);
  const growable = natural.reduce((s, w, i) => s + (i === 0 ? 0 : w + pad(i)), 0);
  const spare = Math.max(0, CONTENT - used);
  const widths = natural.map((w, i) => w + pad(i) + (i === 0 ? 0 : (spare * (w + pad(i))) / growable));
  // Too wide (long heads, a 52-week-low list): the stock's column gives the room back, its names cut shorter.
  if (used > CONTENT) widths[1] = Math.max(widths[1]! - (used - CONTENT), 160);
  const lefts = widths.map((_, i) => PAD_X + widths.slice(0, i).reduce((s, w) => s + w, 0));
  const stockRoom = widths[1]! - 20;

  // Heights: the header, the facts, the table, the foot.
  const titleSize = 46;
  const dateTop = PAD_TOP + titleSize + 10;
  const ruleY = dateTop + 15 * LINE + 16;
  const factsTop = ruleY + 2;
  const factsRule = factsTop + 14 + 15 * LINE + 16;
  const headTop = factsRule + 1;
  const headRule = headTop + 16 + HEAD * LINE + 8;
  const rowsTop = headRule + 1;
  const footTop = rowsTop + p.rows.length * ROW + 18;
  const height = Math.ceil(footTop + 24 + PAD_BOTTOM);

  const canvas = document.createElement('canvas');
  canvas.width = Math.round(SHEET_WIDE * scale);
  canvas.height = Math.round(height * scale);
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('this browser will not draw the picture');
  ctx.scale(scale, scale);
  ctx.fillStyle = p.ink.surface;
  ctx.fillRect(0, 0, SHEET_WIDE, height);
  ctx.textBaseline = 'alphabetic';
  const text = (
    s: string,
    x: number,
    y: number,
    o: {
      weight?: number;
      size?: number;
      color: string;
      align?: CanvasTextAlign;
      spacing?: number;
      display?: boolean;
    },
  ) => {
    ctx.font = font(o.weight ?? 400, o.size ?? 14, o.display);
    ctx.letterSpacing = `${o.spacing ?? 0}px`;
    ctx.fillStyle = o.color;
    ctx.textAlign = o.align ?? 'left';
    ctx.fillText(s, x, y);
    return ctx.measureText(s).width;
  };
  const hline = (y: number, h: number, color: string) => {
    ctx.fillStyle = color;
    ctx.fillRect(PAD_X, y, CONTENT, h);
  };

  // ---- the title, the day, who it is by
  ctx.font = font(900, titleSize, true);
  ctx.letterSpacing = `${-0.035 * titleSize}px`;
  const handle = handleText(p.handle);
  const byWide = (p.avatar ? FACE + 12 : 0) + (handle ? width(handle, 600, HANDLE) : 0);
  const title = fitted(ctx, p.title, CONTENT - (byWide ? byWide + 32 : 0));
  text(title, PAD_X, PAD_TOP + (titleSize - LINE * titleSize) / 2 + ASC * titleSize, {
    weight: 900,
    size: titleSize,
    color: p.ink.text,
    spacing: -0.035 * titleSize,
    display: true,
  });
  text(p.date, PAD_X, dateTop + ASC * 15, { size: 15, color: p.ink.mute });
  const byBottom = dateTop + 15 * LINE;
  // The picture and the handle sit on the day's line, the handle centred on the picture.
  const byMid = byBottom - (p.avatar ? FACE : HANDLE * LINE) / 2;
  let right = PAD_X + CONTENT;
  if (handle) {
    text(handle, right, byMid + (ASC - LINE / 2) * HANDLE, {
      weight: 600,
      size: HANDLE,
      color: p.ink.text,
      align: 'right',
    });
    right -= width(handle, 600, HANDLE) + 12;
  }
  if (p.avatar) {
    ctx.save();
    ctx.beginPath();
    ctx.arc(right - FACE / 2, byMid, FACE / 2, 0, Math.PI * 2);
    ctx.clip();
    ctx.drawImage(p.avatar, right - FACE, byMid - FACE / 2, FACE, FACE);
    ctx.restore();
  }
  hline(ruleY, 2, p.ink.text);

  // ---- the facts
  const e = EXTREMES[p.ext];
  const f = p.facts;
  const facts: [string, string][] = [
    [String(f.stocks), f.stocks === 1 ? 'stock' : 'stocks'],
    [String(f.atExtreme), e.fact],
    [String(f.upMonth), 'up over the month'],
    ...(f.median3m === null ? [] : [[`${signed(f.median3m, 1)}%`, 'median 3-month return'] as [string, string]]),
    ...(f.medianRs === null ? [] : [[String(Math.round(f.medianRs)), 'median RS'] as [string, string]]),
  ];
  let x = PAD_X;
  const factsBase = factsTop + 14 + ASC * 15;
  for (const [figure, words] of facts) {
    x += text(figure, x, factsBase, { weight: 700, size: 15, color: p.ink.text }) + 4;
    x += text(words, x, factsBase, { size: 14, color: p.ink.mute }) + 34;
  }
  hline(factsRule, 1, p.ink.rule);

  // ---- the column heads, bold on a faint ground
  ctx.fillStyle = p.ink.headFill;
  ctx.fillRect(PAD_X, headTop, CONTENT, headRule - headTop);
  const headBase = headTop + 16 + ASC * HEAD;
  cols.forEach((c, i) => {
    if (!c.head) return;
    const [l, w] = [lefts[i]!, widths[i]!];
    const at = c.align === 'left' ? l + 10 : c.align === 'center' ? l + (c.gap ?? 0) + (w - (c.gap ?? 0)) / 2 : l + w - 10;
    text(c.head, at, headBase, {
      weight: 700,
      size: HEAD,
      color: p.ink.headText,
      align: c.align,
    });
  });
  hline(headRule, 1, p.ink.head);

  // ---- the rows
  p.rows.forEach((r, k) => {
    const top = rowsTop + k * ROW;
    const base = top + 22 + ASC * 14 - (LINE * 14) / 2;
    const stockBase = top + 9 + LOGO / 2 + 3.82;
    // The cells' tints first, under everything: up's colour for the stronger, down's for the weaker.
    cols.forEach((c, i) => {
      if (!c.heat || !c.cell || c.cell(r).text === '–') return;
      const t = heatOf(r, c.heat, p.ext);
      if (t === 0) return;
      ctx.fillStyle = tint(p.ink, t, tintShare(t));
      ctx.fillRect(lefts[i]!, top, widths[i]!, ROW - 1);
    });
    text(String(p.first + k), lefts[0]! + widths[0]! - 10, base, {
      size: 14,
      color: p.ink.mute,
      align: 'right',
    });
    // The logo in its circle, or the symbol's first letter.
    const cx = lefts[1]! + 10 + LOGO / 2;
    const cy = top + 9 + LOGO / 2;
    const logo = p.logos.get(r.market);
    ctx.save();
    ctx.beginPath();
    ctx.arc(cx, cy, LOGO / 2, 0, Math.PI * 2);
    ctx.fillStyle = p.ink.well;
    ctx.fill();
    if (logo) {
      ctx.clip();
      ctx.drawImage(logo, cx - LOGO / 2, cy - LOGO / 2, LOGO, LOGO);
    }
    ctx.restore();
    if (!logo)
      text(symbolOf(r).charAt(0), cx, cy + 4.1, {
        weight: 700,
        size: 11.5,
        color: p.ink.text,
        align: 'center',
      });
    // The name, semibold, the symbol after it.
    const symWide = width(symbolOf(r), 400, 12);
    ctx.font = font(600, 14);
    ctx.letterSpacing = '0px';
    const name = fitted(ctx, nameOf(r), Math.max(40, stockRoom - LOGO - 10 - 6 - symWide));
    const nameX = cx + LOGO / 2 + 10;
    const nameWide = text(name, nameX, stockBase, {
      weight: 600,
      size: 14,
      color: p.ink.text,
    });
    text(symbolOf(r), nameX + nameWide + 6 + 3.6, stockBase, {
      size: 12,
      color: p.ink.mute,
    });
    cols.forEach((c, i) => {
      if (!c.cell) return;
      const cell = c.cell(r);
      text(cell.text, lefts[i]! + widths[i]! - 10, base, {
        weight: cell.weight,
        size: cell.size ?? 14,
        color: p.ink[cell.color],
        align: 'right',
        spacing: cell.spacing,
      });
    });
    // The month's closes: the line, and a soft fill under it, in up's or down's colour by the month's sign.
    const s = cols.findIndex((c) => c.head === '1 month');
    spark(ctx, r.closes, lefts[s]! + (widths[s]! - SPARK_W) / 2, top + 10.5, r.closes.length > 1 && r.closes.at(-1)! >= r.closes[0]! ? p.ink.up : p.ink.down);
    hline(top + ROW - 1, 1, p.ink.rule);
  });

  // ---- the foot: the page, and Stonky's wordmark in the text's colour
  const footMid = footTop + 12;
  let wmLeft = PAD_X + CONTENT;
  if (p.wordmark) {
    const h = Math.min(24, (84 * p.wordmark.naturalHeight) / p.wordmark.naturalWidth);
    const w = (h * p.wordmark.naturalWidth) / p.wordmark.naturalHeight;
    const tint = document.createElement('canvas');
    [tint.width, tint.height] = [Math.ceil(w * scale), Math.ceil(h * scale)];
    const t = tint.getContext('2d');
    if (t) {
      t.drawImage(p.wordmark, 0, 0, tint.width, tint.height);
      t.globalCompositeOperation = 'source-in';
      t.fillStyle = p.ink.text;
      t.fillRect(0, 0, tint.width, tint.height);
      wmLeft = PAD_X + CONTENT - (84 - w) / 2 - w;
      ctx.drawImage(tint, wmLeft, footMid - h / 2, w, h);
    }
  }
  // The key, bottom left: five grounds from strongly weaker to strongly stronger.
  const keys = [-30, -12, 0, 12, 30];
  keys.forEach((k, i) => {
    const kx = PAD_X + i * 19;
    ctx.beginPath();
    ctx.roundRect(kx, footMid - 5, 16, 10, 2);
    ctx.fillStyle = k === 0 ? p.ink.surface : tint(p.ink, k, Math.abs(k) / 100);
    ctx.fill();
    if (k === 0) {
      ctx.beginPath();
      ctx.roundRect(kx + 0.5, footMid - 4.5, 15, 9, 1.5);
      ctx.strokeStyle = p.ink.rule;
      ctx.lineWidth = 1;
      ctx.stroke();
    }
  });
  text('weaker → stronger', PAD_X + keys.length * 19 - 3 + 8, footMid + (ASC - LINE / 2) * 12, { size: 12, color: p.ink.mute });
  if (p.pages > 1) text(`Page ${p.page} of ${p.pages}`, wmLeft - 16, footMid + (ASC - LINE / 2) * 12, { size: 12, color: p.ink.mute, align: 'right' });
  return canvas;
}

/** A sparkline of `closes` in a box at (x, y). */
function spark(ctx: CanvasRenderingContext2D, closes: readonly number[], x: number, y: number, color: string): void {
  const pts = closes.filter((v) => Number.isFinite(v));
  if (pts.length < 2) return;
  const [w, h] = [SPARK_W, SPARK_H];
  const lo = Math.min(...pts);
  const hi = Math.max(...pts);
  const xy = pts.map((v, i) => [x + (i / (pts.length - 1)) * (w - 2) + 1, y + h - 2 - ((v - lo) / (hi - lo || 1)) * (h - 4)] as const);
  // The fill: the colour at a fifth at the top of the box, fading to none at its foot.
  ctx.save();
  ctx.beginPath();
  ctx.moveTo(x + 1, y + h);
  for (const [px, py] of xy) ctx.lineTo(px, py);
  ctx.lineTo(xy.at(-1)![0], y + h);
  ctx.closePath();
  ctx.fillStyle = gradientOf(ctx, color, y, h);
  ctx.fill();
  ctx.restore();
  ctx.beginPath();
  xy.forEach(([px, py], i) => (i ? ctx.lineTo(px, py) : ctx.moveTo(px, py)));
  ctx.strokeStyle = color;
  ctx.lineWidth = 1.4;
  ctx.lineJoin = 'round';
  ctx.stroke();
}

/** A vertical gradient of `color` (`rgb(r,g,b)`) from 20% at `y` to none at `y + h`. */
function gradientOf(ctx: CanvasRenderingContext2D, color: string, y: number, h: number): CanvasGradient {
  const g = ctx.createLinearGradient(0, y, 0, y + h);
  const [r, gr, b] = color.match(/\d+/g)!.map(Number);
  g.addColorStop(0, `rgba(${r},${gr},${b},0.2)`);
  g.addColorStop(1, `rgba(${r},${gr},${b},0)`);
  return g;
}
