/**
 * Who a Screener picture is by, top right (lib/sheet-draw): a round picture
 * and a handle, set in Settings → Export. Kept in this browser with the other
 * per-browser conveniences (lib/prefs): a picture is cropped square and made
 * small first, a few kilobytes of JPEG.
 */
import { createSignal } from 'solid-js';
import { readPref, writePref } from './prefs';

const AVATAR = 'export-avatar';
const HANDLE = 'export-handle';
/** Across, in pixels: twice the 40 the picture shows it at, with room to spare. */
export const AVATAR_PX = 160;
/** A picture larger than this is not read. */
export const AVATAR_MAX_BYTES = 20 * 1024 * 1024;

const [avatar, setAvatarSignal] = createSignal<string | null>(readPref(AVATAR));
const [handle, setHandleSignal] = createSignal<string>(readPref(HANDLE) ?? '');
export { avatar, handle };

export function setAvatar(dataUrl: string | null): void {
  writePref(AVATAR, dataUrl ?? '');
  setAvatarSignal(dataUrl || null);
}

export function setHandle(text: string): void {
  const t = text.trim().slice(0, 40);
  writePref(HANDLE, t);
  setHandleSignal(t);
}

/** A picture file as a square JPEG data URL, cropped from its middle and made `AVATAR_PX` across. */
export async function squareAvatar(file: Blob): Promise<string> {
  if (file.size > AVATAR_MAX_BYTES) throw new Error('that picture is over 20 MB');
  const bitmap = await createImageBitmap(file).catch(() => {
    throw new Error('that file is not a picture this browser can read');
  });
  const side = Math.min(bitmap.width, bitmap.height);
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = AVATAR_PX;
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('this browser will not draw the picture');
  // A see-through picture on white, as a JPEG has no see-through.
  ctx.fillStyle = '#fff';
  ctx.fillRect(0, 0, AVATAR_PX, AVATAR_PX);
  ctx.imageSmoothingQuality = 'high';
  ctx.drawImage(bitmap, (bitmap.width - side) / 2, (bitmap.height - side) / 2, side, side, 0, 0, AVATAR_PX, AVATAR_PX);
  bitmap.close();
  return canvas.toDataURL('image/jpeg', 0.88);
}
