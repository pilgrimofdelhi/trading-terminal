/**
 * Frames round pictures: the choice kept in this browser (lib/prefs), the
 * reader's own background image (IndexedDB, here alone, never sent anywhere),
 * and the drawing of one (lib/frame-layout says where, lib/frame-backgrounds on
 * what). Loaded with the first framed picture or the Frame window.
 */
import { createSignal } from 'solid-js';
import { coloursOf, known, paint } from './frame-backgrounds';
import { type FrameChoice, FRAME_DEFAULTS, frameLayout, type FrameLayout, inkFor, readChoice, type Rgb, type Subject, titleOf } from './frame-layout';
import { readJson, writePref } from './prefs';
import { handle } from './sheet-identity';

const PREF = 'frame';
const [choice, set] = createSignal<FrameChoice>(readChoice(readJson(PREF), known));
export { choice };
export function setChoice(patch: Partial<FrameChoice>): void {
  set({ ...choice(), ...patch });
  writePref(PREF, JSON.stringify(choice()));
}
/** As it comes, his words and the picture he chose kept; still on if it was. */
export const resetChoice = (): void => {
  const { on, chartWords, chartFor, workspaceWords } = choice();
  setChoice({ ...FRAME_DEFAULTS, on, chartWords, chartFor, workspaceWords });
};

// ---------------------------------------------------------------- his own image

/** A file larger than this is not read; kept, it is no wider or taller than IMAGE_SIDE. */
export const IMAGE_MAX_BYTES = 20 * 1024 * 1024;
const IMAGE_SIDE = 2560;

function store<T>(mode: IDBTransactionMode, run: (s: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    const open = indexedDB.open('stonky-frames', 1);
    open.onupgradeneeded = () => open.result.createObjectStore('images');
    open.onerror = () => reject(open.error);
    open.onsuccess = () => {
      const tx = open.result.transaction('images', mode);
      const req = run(tx.objectStore('images'));
      tx.oncomplete = () => {
        open.result.close();
        resolve(req.result);
      };
      tx.onabort = tx.onerror = () => {
        open.result.close();
        reject(tx.error);
      };
    };
  });
}

const [image, setImage] = createSignal<HTMLCanvasElement | null>(null);
export { image };

async function drawn(blob: Blob, side: number): Promise<HTMLCanvasElement> {
  const bitmap = await createImageBitmap(blob).catch(() => {
    throw new Error('that file is not a picture this browser can read');
  });
  const k = Math.min(1, side / Math.max(bitmap.width, bitmap.height));
  const canvas = sheet(bitmap.width * k, bitmap.height * k);
  const ctx = pen(canvas);
  // A see-through picture on white, as a JPEG has no see-through.
  ctx.fillStyle = '#fff';
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.imageSmoothingQuality = 'high';
  ctx.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
  bitmap.close();
  return canvas;
}

let asked: Promise<void> | null = null;
/** The image kept, read once. */
export const loadImage = (): Promise<void> =>
  (asked ??= store<Blob | undefined>('readonly', (s) => s.get('own')).then(
    async (blob) => void (blob && setImage(await drawn(blob, IMAGE_SIDE))),
    // None can be read here (a private window): there is none.
  ).catch(() => undefined));

/** A file taken as the background, made smaller and kept in this browser; false where it is not kept past this visit. */
export async function takeImage(file: Blob): Promise<boolean> {
  if (file.size > IMAGE_MAX_BYTES) throw new Error('that picture is over 20 MB');
  const canvas = await drawn(file, IMAGE_SIDE);
  const blob = await new Promise<Blob | null>((ok) => canvas.toBlob(ok, 'image/jpeg', 0.9));
  // One still being read must not come in over it.
  await loadImage();
  setImage(canvas);
  if (!blob) return false;
  return store('readwrite', (s) => s.put(blob, 'own')).then(() => true, () => false);
}

export async function forgetImage(): Promise<void> {
  await loadImage();
  setImage(null);
  if (choice().bg === 'image') setChoice({ bg: FRAME_DEFAULTS.bg });
  await store('readwrite', (s) => s.delete('own')).catch(() => undefined);
}

// ---------------------------------------------------------------- the drawing

export function sheet(w: number, h: number): HTMLCanvasElement {
  const canvas = document.createElement('canvas');
  [canvas.width, canvas.height] = [Math.max(1, Math.round(w)), Math.max(1, Math.round(h))];
  return canvas;
}
function pen(canvas: HTMLCanvasElement): CanvasRenderingContext2D {
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('this browser will not draw the picture');
  return ctx;
}

const seen = new WeakMap<HTMLCanvasElement, string[]>();
/** The picture's own colours, worked out once from a small copy of it. */
export function chartColours(picture: HTMLCanvasElement): string[] {
  let got = seen.get(picture);
  if (!got) {
    const small = sheet(240, (240 * picture.height) / picture.width);
    const ctx = pen(small);
    ctx.drawImage(picture, 0, 0, small.width, small.height);
    seen.set(picture, (got = coloursOf(ctx.getImageData(0, 0, small.width, small.height).data)));
  }
  return got;
}

/** A band of the picture, as a few pixels. */
function under(from: HTMLCanvasElement, x: number, y: number, w: number, h: number): Rgb[] {
  const small = sheet(24, 4);
  const ctx = pen(small);
  ctx.drawImage(from, Math.max(0, x), Math.max(0, y), Math.max(1, Math.min(from.width, w)), Math.max(1, h), 0, 0, 24, 4);
  const { data } = ctx.getImageData(0, 0, 24, 4);
  return Array.from({ length: 96 }, (_, i) => [data[i * 4]!, data[i * 4 + 1]!, data[i * 4 + 2]!]);
}

export const layoutOf = (picture: { width: number; height: number }, c: FrameChoice, of: Subject): FrameLayout => frameLayout(picture.width, picture.height, c, { title: titleOf(c, of) !== null, name: c.name && handle().trim() !== '' });

export interface Framed {
  canvas: HTMLCanvasElement;
  /** The least contrast of its words, where it has any. */
  contrast: number | null;
}

/** `picture` in its frame; `k` under 1 draws the whole smaller, for the preview. */
export function compose(picture: HTMLCanvasElement, c: FrameChoice, of: Subject, k = 1, layout = layoutOf(picture, c, of)): Framed {
  const s = k * layout.scale;
  const canvas = sheet(layout.width * s, layout.height * s);
  const ctx = pen(canvas);
  paint(ctx, canvas.width, canvas.height, c.bg, { plain: c.plain, image: image(), chart: chartColours(picture) });

  // Read before the shadow and the card are down: the words stand clear of both.
  let contrast: number | null = null;
  const family = getComputedStyle(document.body).fontFamily || 'sans-serif';
  const words = (at: { y: number; size: number } | null, text: string, detail: string) => {
    if (!at || !text) return;
    const gap = detail ? at.size * 0.45 : 0;
    const fonts = (size: number) => [`700 ${size}px ${family}`, `400 ${size * 0.62}px ${family}`] as const;
    const wide = (size: number) => fonts(size).map((f, i) => ((ctx.font = f), ctx.measureText(i ? detail : text).width));
    let size = at.size * s;
    const full = wide(size);
    const room = canvas.width * 0.92;
    // Long words are written smaller, never cut.
    size *= Math.min(1, room / (full[0]! + full[1]! + gap * s));
    const [a, b] = wide(size);
    const space = detail ? size * 0.45 : 0;
    const total = a! + b! + space;
    const [x, y] = [(canvas.width - total) / 2, at.y * s];
    const { ink, plate, contrast: got } = inkFor(under(canvas, x, y - size * 0.7, total, size * 1.4));
    contrast = Math.min(contrast ?? 21, got);
    return () => {
      if (plate) {
        ctx.fillStyle = plate;
        ctx.beginPath();
        ctx.roundRect(x - size * 0.6, y - size * 0.8, total + size * 1.2, size * 1.6, size * 0.8);
        ctx.fill();
      }
      ctx.fillStyle = ink;
      ctx.textBaseline = 'middle';
      ctx.font = fonts(size)[0];
      ctx.fillText(text, x, y);
      if (detail) {
        ctx.font = fonts(size)[1];
        ctx.fillText(detail, x + a! + space, y + size * 0.06);
      }
    };
  };
  const title = titleOf(c, of);
  const writers = [words(layout.title, title?.text ?? '', title?.detail ?? ''), words(layout.name, handle().trim(), '')];

  // The card: its shadow, then the window bar and the picture within its rounded corners. Whole pixels, so 4K stays 4K.
  const [x, y, w, h] = s === 1 ? [layout.x, layout.y, layout.w, layout.h] : [layout.x * s, layout.y * s, layout.w * s, layout.h * s];
  const bar = layout.bar * s;
  const outline = new Path2D();
  outline.roundRect(x, y - bar, w, h + bar, layout.radius * s);
  const light = lightCard(picture);
  if (layout.blur > 0) {
    ctx.save();
    ctx.shadowColor = 'rgba(0, 0, 0, 0.42)';
    ctx.shadowBlur = layout.blur * s;
    ctx.shadowOffsetY = layout.drop * s;
    ctx.fillStyle = '#000';
    ctx.fill(outline);
    ctx.restore();
  }
  ctx.save();
  ctx.clip(outline);
  if (bar) {
    ctx.fillStyle = light ? '#e8eaee' : '#1b1d22';
    ctx.fillRect(x, y - bar, w, bar + 1);
    ['#ff5f57', '#febc2e', '#28c840'].forEach((colour, i) => {
      ctx.fillStyle = colour;
      ctx.beginPath();
      ctx.arc(x + bar * (0.62 + i * 0.52), y - bar / 2, bar * 0.155, 0, Math.PI * 2);
      ctx.fill();
    });
  }
  ctx.imageSmoothingQuality = 'high';
  ctx.drawImage(picture, x, y, w, h);
  ctx.restore();
  for (const write of writers) write?.();
  return { canvas, contrast };
}

/** Whether the picture is a light one: by the colour it has most of. */
const lightCard = (picture: HTMLCanvasElement) => {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(chartColours(picture)[0]!.slice(i, i + 2), 16));
  return 0.299 * r! + 0.587 * g! + 0.114 * b! > 128;
};

export const png = (canvas: HTMLCanvasElement): Promise<Blob> => new Promise((ok, no) => canvas.toBlob((b) => (b ? ok(b) : no(new Error('the picture was not made'))), 'image/png'));

/** A picture as it goes out: in the frame kept. */
export async function framed(picture: HTMLCanvasElement, of: Subject): Promise<HTMLCanvasElement> {
  const c = choice();
  if (!c.on) return picture;
  if (c.bg === 'image') await loadImage();
  return compose(picture, c, of).canvas;
}
