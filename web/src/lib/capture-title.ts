/**
 * A chart's picture made ready to pass on: over it a head that says what it is of (lib/picture-head), and
 * Stonky's logo where the live chart has it. Before any frame goes round it. Loaded with the first picture.
 */
import type { CaptureTitle } from './capture';
import { groundOf, headOf, paintHead } from './picture-head';

/** The head's height, CSS pixels. */
export const HEAD = 44;

/** Stonky's logo, as the live chart shows it; none if it will not load. */
async function logo(): Promise<HTMLImageElement | null> {
  const img = new Image();
  img.src = '/stonky-logo.png';
  return img.decode().then(() => img, () => null);
}

export async function titled({ picture, px }: { picture: ImageBitmap; px: number }, slot: string, title: CaptureTitle): Promise<HTMLCanvasElement> {
  const [mark, head] = await Promise.all([title.mark ? logo() : null, headOf(slot, groundOf(picture))]);
  const top = head ? HEAD : 0;
  const canvas = document.createElement('canvas');
  canvas.width = picture.width;
  canvas.height = picture.height + Math.round(top * px);
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('this browser will not draw the picture');
  ctx.drawImage(picture, 0, canvas.height - picture.height);
  ctx.scale(px, px);
  if (head) paintHead(ctx, head, 0, 0, picture.width / px, top, 14);
  picture.close();
  // The logo, where the live chart has it (the engine leaves it out of the picture).
  if (mark && title.mark) {
    // The letters in the theme's text colour, as the live chart shows them: tinted on a canvas of their own.
    const w = LOGO_HIGH * (mark.naturalWidth / mark.naturalHeight);
    const tint = document.createElement('canvas');
    [tint.width, tint.height] = [Math.ceil(w * px), Math.ceil(LOGO_HIGH * px)];
    const t = tint.getContext('2d');
    if (t) {
      t.drawImage(mark, 0, 0, tint.width, tint.height);
      t.globalCompositeOperation = 'source-in';
      t.fillStyle = head?.ink ?? '#dfe6e0';
      t.fillRect(0, 0, tint.width, tint.height);
      ctx.globalAlpha = 0.85;
      ctx.drawImage(tint, title.mark.x, title.mark.y + top, w, LOGO_HIGH);
      ctx.globalAlpha = 1;
    }
  }
  return canvas;
}

/** The logo's height in a picture, in CSS pixels: as on the live chart (.chart-logo, and MARK in crates/render). */
const LOGO_HIGH = 26;
