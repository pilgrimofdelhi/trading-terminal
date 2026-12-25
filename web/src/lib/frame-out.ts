/** A picture on its way out, a chart's or the workspace's: in the frame kept where one is on, and the way to the Frame window (components/FrameWindow). Both load only when wanted. */
import type { Subject } from './frame-layout';
import { readJson } from './prefs';

export const frameOn = (): boolean => (readJson('frame') as { on?: unknown } | null)?.on === true;

/** The picture's canvas in its frame, as a PNG; as it is with none. */
export async function finished(picture: HTMLCanvasElement, of: Subject): Promise<{ blob: Blob; width: number; height: number }> {
  const canvas = frameOn() ? await (await import('./frame')).framed(picture, of) : picture;
  const blob = await new Promise<Blob | null>((ok) => canvas.toBlob(ok, 'image/png'));
  if (!blob) throw new Error('the picture was not made');
  return { blob, width: canvas.width, height: canvas.height };
}

/** What a notice says of the frame, and what its click does. */
export const frameHint = (): string => (frameOn() ? 'Click here to change its frame.' : 'Click here to put a frame around it.');

export interface FrameJob {
  of: Subject;
  picture: Promise<HTMLCanvasElement>;
  /** The file's name. */
  name: string;
}
export const openFrame = (job: FrameJob): void => void import('../components/FrameWindow').then((m) => m.openFrameWindow(job));

export function keep(blob: Blob, name: string): void {
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}
export const canWrite = (): boolean => typeof ClipboardItem === 'function' && typeof navigator.clipboard?.write === 'function';
