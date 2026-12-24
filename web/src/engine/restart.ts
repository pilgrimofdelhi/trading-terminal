/**
 * A chart engine started in place of one that died: every chart on new
 * canvases, told all the last one was. What the page sends is kept as it goes
 * (journal.ts); how it is told again is here, with what notices that it died,
 * loaded once the page has settled.
 */
import type { HeldChart } from './client';
import type { Journal } from './journal';
import type { FromWorker, ToWorker } from './protocol';

type Told<K extends ToWorker['t']> = Extract<ToWorker, { t: K }>;
type Canvases = Pick<Told<'create'>, 'gl' | 'text' | 'feed'>;

/** Presses of a drawing under way worth placing again; a brush stroke longer than this starts over. */
const MOST_PRESSES = 200;

/** Everything common to the charts: the theme, the marks, the time zone. */
const common = (j: Journal): ToWorker[] => [...j.told.values()].filter((m) => !('id' in m));

/** A chart told again from its start: made at its last size, then all it was told, in that order. */
function chartAgain(j: Journal, id: string, canvases: Canvases): ToWorker[] {
  const told = [...j.told.values()].filter((m) => 'id' in m && m.id === id);
  const create = told.find((m) => m.t === 'create') as Told<'create'>;
  const size = told.find((m) => m.t === 'resize') as Told<'resize'> | undefined;
  // The heatmap's worker hears the view on a port of its own, which its panel makes again.
  const rest = told.filter((m) => m.t !== 'create' && m.t !== 'heat' && m.t !== 'replayAt').map((m) => (m.t === 'market' ? { ...m, force: false } : m));
  return [{ ...create, ...(size && { width: size.width, height: size.height, dpr: size.dpr }), ...canvases }, ...rest];
}

/** What waits for a chart's bars: a replay's moment, then the presses of the drawing under way. */
function onceDrawn(j: Journal, id: string): ToWorker[] {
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
function freshCanvases(chart: HeldChart): Canvases {
  const fresh = (old: HTMLCanvasElement) => {
    const canvas = document.createElement('canvas');
    canvas.dataset.offscreen = '';
    old.replaceWith(canvas);
    return canvas;
  };
  Object.assign(chart, { gl: fresh(chart.gl), text: fresh(chart.text), feed: fresh(chart.feed), footprint: undefined });
  return { gl: chart.gl.transferControlToOffscreen(), text: chart.text.transferControlToOffscreen(), feed: chart.feed.transferControlToOffscreen() };
}

/** Charts of a new engine whose bars are on their way. */
const waiting = new Set<string>();

/** Everything the last engine was told, told to `next`. */
export function retell(j: Journal, charts: Iterable<HeldChart>, next: Worker): void {
  for (const msg of common(j)) next.postMessage(msg);
  for (const chart of charts) {
    if (!j.told.has(`${chart.id} create`)) continue;
    const canvases = freshCanvases(chart);
    const [create, ...told] = chartAgain(j, chart.id, canvases);
    next.postMessage(create, [canvases.gl, canvases.text, canvases.feed]);
    for (const msg of told) next.postMessage(msg);
    waiting.add(chart.id);
  }
}

/** A chart's bars in: what waited for them goes on, once its first frame has laid them out, for a press is read off where they stand. */
export function drawn(j: Journal, msg: Extract<FromWorker, { t: 'status' }>, to: Worker): void {
  if (msg.value.loading || !(msg.value.bars > 0) || !waiting.delete(msg.id)) return;
  setTimeout(() => onceDrawn(j, msg.id).forEach((m) => to.postMessage(m)), 120);
}

/** How often the engine is asked whether it is there, and how many in a row may go unanswered: a long script on a slow machine
 *  keeps it from answering, and is no death. Where the browser has locks that is told at once by the engine's own, and only a
 *  worker gone round in circles for minutes is given up on; where it has none, silence is all there is to go by. */
const BEAT_MS = 5_000;
const HUNG = 36;
const SILENT = 18;

/** Watches the engine for as long as the page is open. */
export function watch(engine: () => Worker | null, lock: () => string | undefined, heardAt: () => number, dead: (why: string) => unknown): void {
  let [unanswered, askedAt, beatAt] = [0, 0, Date.now()];
  let held: string | undefined;
  const beat = () => {
    const now = Date.now();
    // The page slept, or is out of sight, where timers run late: nothing to hold against the engine.
    const awake = now - beatAt < 2 * BEAT_MS && document.visibilityState !== 'hidden';
    beatAt = now;
    if (!awake || heardAt() >= askedAt) unanswered = 0;
    const worker = engine();
    if (!worker) return;
    const its = lock();
    if (its && its !== held) {
      held = its;
      // Had only once the worker lets go of it, which it does by dying: by the browser's hand, or by ours for another.
      navigator.locks.request(its, () => void (engine() === worker && lock() === its && dead('gone'))).catch(() => {});
    }
    if (unanswered >= (its ? HUNG : SILENT)) {
      unanswered = 0;
      return void dead('no answer');
    }
    unanswered += 1;
    askedAt = now;
    worker.postMessage({ t: 'call', req: 0, name: 'ping', args: { id: '' } } satisfies ToWorker);
  };
  beat();
  setInterval(beat, BEAT_MS);
}
