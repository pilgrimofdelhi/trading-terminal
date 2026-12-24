/**
 * A chart engine started in place of one that died: every chart on new
 * canvases, told all the last one was. What the page sends is kept as it goes
 * (journal.ts); how it is told again is here, loaded once the page has settled.
 */
import type { ToWorker } from './protocol';
import type { Journal } from './journal';

type Told<K extends ToWorker['t']> = Extract<ToWorker, { t: K }>;
export type Canvases = Pick<Told<'create'>, 'gl' | 'text' | 'feed'>;

/** Presses of a drawing under way worth placing again; a brush stroke longer than this starts over. */
const MOST_PRESSES = 200;

/** Everything common to the charts: the theme, the marks, the time zone. */
export const common = (j: Journal): ToWorker[] => [...j.told.values()].filter((m) => !('id' in m));

/** A chart told again from its start: made at its last size, then all it was told, in that order. */
export function chartAgain(j: Journal, id: string, canvases: Canvases): ToWorker[] {
  const told = [...j.told.values()].filter((m) => 'id' in m && m.id === id);
  const create = told.find((m) => m.t === 'create') as Told<'create'>;
  const size = told.find((m) => m.t === 'resize') as Told<'resize'> | undefined;
  // The heatmap's worker hears the view on a port of its own, which its panel makes again.
  const rest = told.filter((m) => m.t !== 'create' && m.t !== 'heat' && m.t !== 'replayAt').map((m) => (m.t === 'market' ? { ...m, force: false } : m));
  return [{ ...create, ...(size && { width: size.width, height: size.height, dpr: size.dpr }), ...canvases }, ...rest];
}

/** What waits for a chart's bars: a replay's moment, then the presses of the drawing under way. */
export function onceDrawn(j: Journal, id: string): ToWorker[] {
  const replay = j.told.get(`${id} replayAt`) as Told<'replayAt'> | undefined;
  const presses = j.presses.filter((p) => p.id === id);
  return [...(replay && replay.at !== null ? [{ ...replay, keepView: true }] : []), ...(presses.length > MOST_PRESSES ? [] : presses)];
}

/** Restarts allowed in `WITHIN_MS`: an engine that stops again and again is told of, not started for ever. */
const MOST = 3;
const WITHIN_MS = 5 * 60_000;
const at: number[] = [];

export function again(now = Date.now()): boolean {
  while (at.length > 0 && now - at[0]! > WITHIN_MS) at.shift();
  return at.length < MOST && at.push(now) > 0;
}

/** A chart's canvases replaced where they stand: one whose drawing was handed over cannot be taken back. */
export function freshCanvases<T extends { gl: HTMLCanvasElement; text: HTMLCanvasElement; feed: HTMLCanvasElement }>(chart: T): Canvases {
  const fresh = (old: HTMLCanvasElement) => {
    const canvas = document.createElement('canvas');
    canvas.dataset.offscreen = '';
    old.replaceWith(canvas);
    return canvas;
  };
  Object.assign(chart, { gl: fresh(chart.gl), text: fresh(chart.text), feed: fresh(chart.feed), footprint: undefined });
  return { gl: chart.gl.transferControlToOffscreen(), text: chart.text.transferControlToOffscreen(), feed: chart.feed.transferControlToOffscreen() };
}
