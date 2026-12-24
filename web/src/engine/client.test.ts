/// <reference lib="dom" />
/// <reference lib="deno.ns" />
/** The page's side of the engine: what an error costs, and an engine started in place of one that died. */
import { assert, assertEquals } from 'jsr:@std/assert@1';
import { FakeTime } from 'jsr:@std/testing@1/time';
import type { FromWorker, ToWorker } from './protocol.ts';

const made: FakeWorker[] = [];
class FakeWorker {
  onmessage: ((e: { data: FromWorker }) => void) | null = null;
  onerror: ((e: { message: string }) => void) | null = null;
  got: ToWorker[] = [];
  dead = false;
  constructor() {
    made.push(this);
  }
  postMessage(m: ToWorker): void {
    if (!this.dead) this.got.push(m);
  }
  terminate(): void {
    this.dead = true;
  }
  says(data: FromWorker): void {
    this.onmessage?.({ data });
  }
  has(t: string): ToWorker[] {
    return this.got.filter((m) => m.t === t);
  }
}
const canvas = () => ({ dataset: {} as Record<string, string>, transferControlToOffscreen: () => ({}), remove() {}, replaceWith(this: { by?: unknown }, by: unknown) { this.by = by; } });
/** The first engine's web lock: had by the page once `free`d. */
let free: (() => void) | undefined;
Object.defineProperty(navigator, 'locks', { value: { request: (_: string, had: () => void) => new Promise<void>((done) => (free = () => (had(), done()))) }, configurable: true });
Object.assign(globalThis, { Worker: FakeWorker, document: { createElement: canvas, visibilityState: 'visible' } });

const handlers = { cursor() {}, legend() {}, studies() {}, event() {}, status() {}, replay() {} };
const status = (id: string): FromWorker => ({ t: 'status', id, value: { loading: false, error: null, bars: 300, source: 'served', live: 'live', relayed: false, exhausted: false } }) as unknown as FromWorker;
const turn = () => new Promise((r) => queueMicrotask(() => queueMicrotask(() => r(null))));

Deno.test({ name: 'an engine that dies is replaced, told all it was, and at last given up on', sanitizeOps: false, sanitizeResources: false, fn: async () => {
  const time = new FakeTime();
  try {
    const { call, engineRun, holdChart, onEngineFailure, send } = await import('./client.ts');
    let failed: string | null = null;
    onEngineFailure((m) => (failed = m));
    const chart = holdChart('p', handlers);
    const id = chart.id;
    send({ t: 'theme', key: 'text', value: '#aaa' });
    send({ t: 'create', id, gl: {}, text: {}, feed: {}, width: 800, height: 400, dpr: 2 } as unknown as ToWorker);
    const first = made[0]!;
    first.says({ t: 'ready', lock: 'engine-1' });
    send({ t: 'resize', id, width: 900, height: 500, dpr: 1.25 });
    send({ t: 'market', id, market: 'index:A_NS', timeframe: '1d', force: true });
    send({ t: 'market', id, market: 'index:B_NS', timeframe: '1w', force: true });
    send({ t: 'drawings', id, list: [] });
    send({ t: 'resetView', id });
    // Two points of a channel placed, the third to come.
    send({ t: 'tool', id, value: 'channel', style: {} });
    for (const kind of ['move', 'move', 'down', 'up', 'move', 'down', 'up', 'move', 'move'] as const) send({ t: 'pointer', id, kind, x: 1, y: 2, button: 0 });
    first.says({ t: 'event', id, event: { type: 'view', kind: 'candles', value: '7.500,12.00' } });

    // An error of its own is no end: it draws on, and answers.
    first.onerror?.({ message: 'one stray error' });
    assertEquals([made.length, failed], [1, null]);
    const answer = call('ping', { id });
    const req = (first.got.at(-1) as { req: number }).req;
    first.says({ t: 'reply', req, value: 'here' });
    assertEquals(await answer as unknown, 'here');

    // Busy for a minute with a long script, it answers nothing and lives.
    await import('./restart.ts');
    await time.tickAsync(3_000);
    await turn();
    await time.tickAsync(60_000);
    assertEquals([made.length, first.dead], [1, false], 'busy is not dead');
    first.says({ t: 'cursor', id, value: 'default' });
    // Killed by the browser, it lets go of its lock: another is started at once.
    const lost = call('ping', { id }).catch((e: Error) => e.message);
    free!();
    for (let i = 0; i < 20 && made.length < 2; i += 1) await turn();
    assertEquals([made.length, first.dead, engineRun(), failed], [2, true, 2, null]);
    assertEquals(await lost, 'the chart engine was started again');
    const second = made[1]!;
    const told = second.got.filter((m) => 'id' in m).map((m) => m.t);
    assertEquals(told, ['create', 'resize', 'market', 'drawings', 'tool', 'view'], 'the last of each, in order, nothing that was once');
    assertEquals(second.has('theme').length, 1);
    const create = second.has('create')[0] as unknown as { width: number; dpr: number };
    assertEquals([create.width, create.dpr], [900, 1.25]);
    const market = second.has('market')[0] as unknown as { market: string; force: boolean };
    assertEquals([market.market, market.force], ['index:B_NS', false]);
    assertEquals(second.has('view')[0], { t: 'view', id, kind: 'candles', spacing: 7.5, right: 12 });
    // The drawing under way goes on once the bars are in.
    second.says({ t: 'ready' });
    assertEquals(second.has('pointer').length, 0);
    second.says(status(id));
    await time.tickAsync(200);
    assertEquals(second.has('pointer').map((m) => (m as { kind: string }).kind), ['move', 'down', 'up', 'move', 'down', 'up', 'move']);

    // A page out of sight, or asleep, holds nothing against it.
    (globalThis as unknown as { document: { visibilityState: string } }).document.visibilityState = 'hidden';
    await time.tickAsync(120_000);
    assertEquals(made.length, 2);

    // Its WebAssembly trapping, again and again: three starts, then a plain message.
    for (let i = 2; i < 4; i += 1) {
      made.at(-1)!.says({ t: 'crashed', message: 'unreachable' });
      for (let k = 0; k < 20 && made.length < i + 1; k += 1) await turn();
      assertEquals(made.length, i + 1);
      made.at(-1)!.says({ t: 'ready' });
    }
    made.at(-1)!.says({ t: 'crashed', message: 'unreachable' });
    for (let k = 0; k < 20 && !failed; k += 1) await turn();
    assertEquals(made.length, 4);
    assert(failed!.includes('reload the page'), String(failed));
  } finally {
    time.restore();
  }
} });
