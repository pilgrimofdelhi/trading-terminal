/**
 * What a picture says each chart in it is of, in place of the chart's toolbar and legend: `MACPOWER | Daily`,
 * its logo before it (owner, 2026-12-25). A picture is for somebody else: timeframes to press, tools and
 * indicators' names are not in it. On the page nothing moves for it.
 */
import { contrast, parseColour, type Rgb } from './contrast';
import { tfName } from './timeframes';

export interface Head {
  symbol: string;
  timeframe: string;
  logo: HTMLImageElement | null;
  /** What the chart is drawn on, for the head to go on without a seam; and the letters that read on it. */
  back: string;
  ink: string;
}

/** The colour at a chart's own corner: its background, whatever theme it has of its own. */
export function groundOf(picture: ImageBitmap): string {
  const g = new OffscreenCanvas(1, 1).getContext('2d')!;
  g.drawImage(picture, 1, 1, 1, 1, 0, 0, 1, 1);
  const [r, gr, b] = g.getImageData(0, 0, 1, 1).data;
  return `rgb(${r}, ${gr}, ${b})`;
}

/** What the chart in `slot` says it is; none where it is not on the page. */
export async function headOf(slot: string, back: string): Promise<Head | null> {
  const col = document.querySelector<HTMLElement>(`.canvasbox[data-slot="${CSS.escape(slot)}"]`)?.closest<HTMLElement>('.chartcol');
  if (!col?.dataset.symbol) return null;
  const src = col.querySelector<HTMLImageElement>('.toolbar img')?.src;
  let logo: HTMLImageElement | null = null;
  if (src) {
    const img = new Image();
    // One from elsewhere that may not be read would lock the picture: the name alone then.
    img.crossOrigin = 'anonymous';
    img.src = src;
    logo = await img.decode().then(() => img, () => null);
  }
  const on = parseColour(back) as Rgb;
  const own = parseColour(getComputedStyle(col).color);
  const ink = own && contrast(own, on) >= 7 ? own : contrast([0, 0, 0], on) > contrast([255, 255, 255], on) ? [19, 23, 34] : [230, 230, 230];
  return { symbol: col.dataset.symbol, timeframe: tfName(col.dataset.tf ?? '1d'), logo, back, ink: `rgb(${ink.join(', ')})` };
}

/** The head drawn `w` × `h` CSS pixels at `x`, `y`, its words from `left`. */
export function paintHead(g: CanvasRenderingContext2D, head: Head, x: number, y: number, w: number, h: number, left: number): void {
  const family = getComputedStyle(document.body).fontFamily || 'sans-serif';
  const size = Math.min(19, h * 0.52);
  g.save();
  g.beginPath();
  g.rect(x, y, w, h);
  g.clip();
  g.fillStyle = head.back;
  g.fillRect(x, y, w, h);
  g.fillStyle = head.ink;
  g.textBaseline = 'middle';
  let at = x + left;
  // A hair down: letters stand on their line, not in its middle.
  const middle = y + h / 2 + size * 0.04;
  if (head.logo) {
    const side = size * 1.15;
    g.beginPath();
    g.save();
    g.arc(at + side / 2, y + h / 2, side / 2, 0, Math.PI * 2);
    g.clip();
    g.drawImage(head.logo, at, y + h / 2 - side / 2, side, side);
    g.restore();
    at += side + size * 0.5;
  }
  g.font = `700 ${size}px ${family}`;
  g.fillText(head.symbol, at, middle);
  at += g.measureText(head.symbol).width + size * 0.6;
  g.globalAlpha = 0.35;
  g.fillRect(at, y + h / 2 - size * 0.5, 1, size);
  at += size * 0.6;
  g.globalAlpha = 0.7;
  g.font = `400 ${size * 0.86}px ${family}`;
  g.fillText(head.timeframe, at, middle);
  g.restore();
}
