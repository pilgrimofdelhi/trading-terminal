/**
 * The page's side of the engine worker. One worker serves every chart, so they
 * share WASM memory, loaded history and exchange sockets.
 */
import { createSignal } from 'solid-js';
import { createStore } from 'solid-js/store';
import { nextPrice, type LastPrice } from '../lib/last-price';
import { authHeaders } from '../lib/owner';
import { Journal } from './journal';
import type { CallName, ChartBars, Calls, ChartEvent, ChartStatus, FromWorker, Legend, ReplayState, StudyDefinition, StudyMeta, ToWorker } from './protocol';

export interface SlotHandlers {
  cursor(value: string): void;
  legend(value: Legend): void;
  studies(value: StudyMeta[]): void;
  event(event: ChartEvent): void;
  status(value: ChartStatus): void;
  replay(value: ReplayState): void;
  /** The chart's closed bars, while its strategy tester watches them. */
  bars?(value: ChartBars): void;
}


let worker: Worker | null = null;
/** When the worker last said anything, for `?debug`'s line. */
export let heardAt = 0;
/** `?debug`: this module's own name, how many times it has run in the page, and the workers it made — more than one each is a second engine. */
const CLIENT = Math.random().toString(36).slice(2, 6);
const runs = globalThis as { __tradoorClients?: number };
runs.__tradoorClients = (runs.__tradoorClients ?? 0) + 1;
let workersMade = 0;
export const debugClient = (): string => `client ${CLIENT} ran ${runs.__tradoorClients}× made ${workersMade}`;
let failure: string | null = null;
const failureListeners = new Set<(message: string) => void>();
const slots = new Map<string, SlotHandlers>();
/** Engine slot → the chart panel it belongs to. */
const panelOf = new Map<string, string>();
const [prices, setPrices] = createStore<Record<string, LastPrice>>({});

/** A chart panel's last price, kept while the panel is off screen. */
export const lastPrice = (panelId: string): LastPrice | undefined => prices[panelId];
const pending = new Map<number, { resolve(value: unknown): void; reject(error: Error): void }>();
let nextRequest = 1;
let nextSlot = 1;
/** What this engine has been told, for one started in its place. */
const journal = new Journal();
const [run, setRun] = createSignal(1);
/** Which engine this is, counted from 1: what is held by one alone (a heatmap's port, a footprint's cells) is made again as it changes. */
export const engineRun = run;
/** Whether this engine's WebAssembly is in, and the pings it has not answered. */
let ready = false;
/** Charts of a new engine whose bars are on their way. */
const waiting = new Set<string>();
let unanswered = 0;
let beatAt = 0;
/** How often the engine is asked whether it is there; with this many unanswered in a row it is not. */
const BEAT_MS = 5_000;
const BEATS = 4;

function fail(message: string): void {
  failure = message;
  for (const p of pending.values()) p.reject(new Error(message));
  pending.clear();
  for (const listener of failureListeners) listener(message);
}

/** How an engine is started in another's place, loaded once the page has settled: the network may be what is gone by then. */
let restarter: typeof import('./restart') | undefined;
const loadRestarter = () => import('./restart').then((m) => (restarter = m));

/** An engine that died, or stopped answering, replaced by another told all it was (restart.ts). */
async function restart(why: string): Promise<void> {
  const old = worker;
  if (!old || failure) return;
  old.onmessage = old.onerror = null;
  old.terminate();
  ready = false;
  unanswered = 0;
  console.warn('chart engine started again:', why);
  const how = restarter ?? (await loadRestarter().catch(() => null));
  for (const p of pending.values()) p.reject(new Error('the chart engine was started again'));
  pending.clear();
  if (!how?.again()) return fail('the chart engine stopped several times; reload the page (what is saved is safe)');
  worker = null;
  const next = engine();
  for (const msg of how.common(journal)) next.postMessage(msg);
  for (const chart of charts.values()) {
    if (!journal.told.has(`${chart.id} create`)) continue;
    const canvases = how.freshCanvases(chart);
    const [create, ...told] = how.chartAgain(journal, chart.id, canvases);
    next.postMessage(create, [canvases.gl, canvases.text, canvases.feed]);
    for (const msg of told) next.postMessage(msg);
    waiting.add(chart.id);
  }
  setRun((n) => n + 1);
}

/** Asked every few seconds while the page is looked at: a worker the browser killed says nothing, not even that. */
function beat(): void {
  const now = Date.now();
  // The page slept, or is out of sight, where timers run late: nothing to hold against the engine.
  const awake = now - beatAt < 2 * BEAT_MS && document.visibilityState !== 'hidden';
  beatAt = now;
  if (!worker || !ready || failure) return;
  if (!awake) unanswered = 0;
  if (!restarter) void loadRestarter().catch(() => {});
  if (unanswered >= BEATS) return void restart('no answer');
  unanswered += 1;
  worker.postMessage({ t: 'call', req: 0, name: 'ping', args: { id: '' } } satisfies ToWorker);
}

function dispatch(msg: FromWorker): void {
  journal.heard(msg);
  switch (msg.t) {
    case 'ready':
      ready = true;
      return;
    case 'crashed':
      void restart(msg.message);
      return;
    case 'fatal':
      fail(msg.message);
      return;
    case 'reply': {
      const p = pending.get(msg.req);
      if (!p) return;
      pending.delete(msg.req);
      if (msg.error !== undefined) p.reject(new Error(msg.error));
      else p.resolve(msg.value);
      return;
    }
    case 'evicted': {
      // Let go for room while off screen: the panel builds a new chart when shown.
      const panel = panelOf.get(msg.id);
      slots.delete(msg.id);
      panelOf.delete(msg.id);
      if (panel && charts.get(panel)?.id === msg.id) charts.delete(panel);
      return;
    }
    case 'price': {
      const panel = panelOf.get(msg.id);
      if (panel) setPrices(panel, nextPrice(prices[panel], msg.market, msg.price, msg.precision));
      return;
    }
    default: {
      const h = slots.get(msg.id);
      if (!h) return;
      if (msg.t === 'cursor') h.cursor(msg.value);
      else if (msg.t === 'legend') h.legend(msg.value);
      else if (msg.t === 'studies') h.studies(msg.value);
      else if (msg.t === 'event') h.event(msg.event);
      else if (msg.t === 'replay') h.replay(msg.value);
      else if (msg.t === 'bars') h.bars?.(msg.value);
      else {
        h.status(msg.value);
        // The first frame lays the bars out: a press is read off where they stand.
        if (!msg.value.loading && msg.value.bars > 0 && waiting.delete(msg.id)) {
          setTimeout(() => restarter!.onceDrawn(journal, msg.id).forEach((m) => worker?.postMessage(m)), 120);
        }
      }
    }
  }
}

function engine(): Worker {
  if (worker) return worker;
  worker = new Worker(new URL('./worker.ts', import.meta.url), { type: 'module', name: 'tradoor-engine' });
  workersMade += 1;
  worker.onmessage = (e: MessageEvent<FromWorker>) => {
    heardAt = Date.now();
    unanswered = 0;
    dispatch(e.data);
  };
  // An error the engine did not catch is said (App hears it) and no more: it draws on. One that never started is started again.
  worker.onerror = (e) => {
    if (!ready) void restart(e.message || 'it did not start');
  };
  if (beatAt === 0) {
    beatAt = Date.now();
    setInterval(beat, BEAT_MS);
  }
  // Signing in or out loads the page again: the headers of this load serve the worker's life.
  worker.postMessage({ t: 'auth', headers: authHeaders() } satisfies ToWorker);
  return worker;
}

/** Starts the chart engine — its worker and WebAssembly — before any chart
 *  asks for it, alongside the page's own first requests. */
export const warmEngine = (): void => void engine();

export function send(msg: ToWorker, transfer: Transferable[] = []): void {
  journal.sent(msg);
  engine().postMessage(msg, transfer);
}

export function call<K extends CallName>(name: K, args: Calls[K]['args']): Promise<Calls[K]['result']> {
  if (failure) return Promise.reject(new Error(failure));
  const req = nextRequest++;
  return new Promise((resolve, reject) => {
    pending.set(req, { resolve: resolve as (value: unknown) => void, reject });
    send({ t: 'call', req, name, args });
  });
}

export interface HeldChart {
  /** The engine slot's id. */
  readonly id: string;
  /** Another once the engine was started again (`engineRun`), as the two after it. */
  readonly gl: HTMLCanvasElement;
  readonly text: HTMLCanvasElement;
  /** The liquidation feed, over the other two: a hit moving redraws it alone. */
  readonly feed: HTMLCanvasElement;
  /** Whether the canvases have been handed to the engine yet. */
  created: boolean;
  /** What the panel last fed this chart's footprint, kept with it while it is parked. */
  footprint?: { drawn: string; bars: readonly unknown[]; since: number | null; resume?: unknown };
}

const charts = new Map<string, HeldChart>();

/**
 * A chart panel's canvases and engine slot, kept for as long as the panel is in
 * the workspace rather than for as long as it is mounted. A browser gives a
 * page about sixteen WebGL contexts and frees a dropped one only when it gets
 * round to it, so a context per mount runs out after a few tab switches and the
 * oldest chart goes blank. One per panel never does — and a tab shown again
 * draws at once, with its bars still loaded. Pair with `releaseChart`.
 */
export function holdChart(panelId: string, handlers: SlotHandlers): HeldChart {
  let chart = charts.get(panelId);
  if (!chart) {
    chart = { id: `chart-${nextSlot++}`, gl: document.createElement('canvas'), text: document.createElement('canvas'), feed: document.createElement('canvas'), created: false };
    charts.set(panelId, chart);
    panelOf.set(chart.id, panelId);
  }
  slots.set(chart.id, handlers);
  return chart;
}

/** The engine slot a chart panel draws in, for a message to it from outside the panel. */
export const chartSlot = (panelId: string): string | undefined => charts.get(panelId)?.id;

/** The panel's chart is off screen: kept, paused, while the panel still exists; freed once it does not. */
export function releaseChart(panelId: string, stillOpen: boolean): void {
  const chart = charts.get(panelId);
  if (!chart) return;
  slots.delete(chart.id);
  chart.gl.remove();
  chart.text.remove();
  chart.feed.remove();
  if (stillOpen) {
    if (chart.created) send({ t: 'visible', id: chart.id, value: false, parked: true });
    return;
  }
  charts.delete(panelId);
  panelOf.delete(chart.id);
  setPrices(panelId, undefined!);
  if (chart.created) send({ t: 'destroy', id: chart.id });
}

export function onEngineFailure(listener: (message: string) => void): () => void {
  failureListeners.add(listener);
  if (failure) listener(failure);
  return () => void failureListeners.delete(listener);
}

let catalog: Promise<StudyDefinition[]> | null = null;

export function studyCatalog(): Promise<StudyDefinition[]> {
  catalog ??= call('studyCatalog', {});
  return catalog;
}
