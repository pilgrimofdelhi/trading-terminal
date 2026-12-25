/**
 * A picture of a chart, copied to the clipboard in one press.
 *
 * The engine draws the chart again into canvases of its own, so the picture is
 * as large as asked for however small the panel is — 4K across by default. The
 * clipboard item is made while the click is still in hand, because Safari only
 * allows a write that starts in the gesture, and it takes the promise of the
 * picture rather than the picture itself. Where a browser will not write an
 * image at all, the file is offered instead.
 */
import { call } from '../engine/client';
import { errorText } from './api';
import { canWrite, finished, frameHint, keep, openFrame } from './frame-out';
import type { Subject } from './frame-layout';
import { toast } from './toasts';

/** Across, in pixels: 4K, the width of a screenshot worth keeping. */
export const CAPTURE_WIDE = 3840;

/** What a picture says it is of, top left: see capture-title. */
export interface CaptureTitle {
  symbol: string;
  /** Its timeframe and exchange, as the legend has them. */
  detail: string;
  /** The bar's prices and its change, as the legend shows them; empty for none. */
  ohlc: string;
  change: string;
  up: boolean;
  /** When the picture was taken, or the replay's time. */
  time: string;
  /** Where Stonky's logo goes, as the live chart has it (CSS pixels); none where the pane is too small. */
  mark?: { x: number; y: number };
}

/** The chart in `slot` drawn again, with its title on. */
const taken = (slot: string, title: CaptureTitle): Promise<HTMLCanvasElement> =>
  Promise.all([call('capture', { id: slot, wide: CAPTURE_WIDE, mark: false }), import('./capture-title')]).then(([shot, { titled }]) => titled(shot, title));

/** A frame's title spells the timeframe out. */
const subject = (title: CaptureTitle): Subject => ({ kind: 'chart', symbol: title.symbol, detail: title.detail.replace(/^[DWM](?= )/, (t) => ({ D: 'Daily', W: 'Weekly', M: 'Monthly' })[t]!) });

/**
 * Copy the chart in `slot`; `save` writes the file instead, as does a browser
 * that refuses the clipboard. `name` is what the file is called. In the frame
 * kept, where one is on; the notice's click goes to the Frame window with this
 * same picture.
 */
export function captureChart(slot: string, name: string, title: CaptureTitle, save = false): void {
  const of = subject(title);
  const canvas = taken(slot, title);
  const picture = canvas.then((c) => finished(c, of)).then((f) => f.blob);
  const said = (what: string, then = '') => toast({ tone: 'info', title: what, body: `${then}${frameHint()}`, action: () => openFrame({ of, picture: canvas, name }) }, 8_000);
  const failed = (e: unknown) => toast({ tone: 'warn', title: 'Picture not taken', body: errorText(e) });
  const file = () => picture.then((blob) => (keep(blob, name), said('Chart picture saved')), failed);
  if (save || !canWrite()) {
    void file();
    return;
  }
  navigator.clipboard.write([new ClipboardItem({ 'image/png': picture })]).then(
    () => said('Chart copied', 'Paste it anywhere. '),
    // A browser that would not take it still gives the file.
    file,
  );
}

/** The chart in `slot`, straight to the Frame window. */
export function frameChart(slot: string, name: string, title: CaptureTitle): void {
  openFrame({ of: subject(title), picture: taken(slot, title), name });
}
