/**
 * What the page told the chart engine, kept so that one started in its place
 * can be told it again (restart.ts): the last of each setting for each chart,
 * in the order they were sent, and the presses of a drawing under way.
 */
import type { FromWorker, ToWorker } from './protocol';

type Pointer = Extract<ToWorker, { t: 'pointer' }>;

/** What happens once and is done with: input, a view asked for, a picture. */
const ONCE = /^(call|destroy|wheel|resetView|autoScale|range|span|replayPick|replayStep|footprint|liquidated|loseGpu)$/;

export class Journal {
  readonly told = new Map<string, ToWorker>();
  presses: Pointer[] = [];

  sent(msg: ToWorker): void {
    const id = 'id' in msg ? msg.id : '';
    if (msg.t === 'pointer') {
      const tool = this.told.get(`${id} tool`) as { value: string } | undefined;
      if (!tool?.value || msg.kind === 'leave') return;
      // Between presses only where the pointer is now matters, but to a brush.
      if (msg.kind === 'move' && tool.value !== 'brush' && this.presses.at(-1)?.kind === 'move') this.presses.pop();
      this.presses.push(msg);
      return;
    }
    if (msg.t === 'tool') this.placed(id);
    if (msg.t === 'destroy') this.forget(id);
    if (ONCE.test(msg.t)) return;
    const key = msg.t === 'theme' ? `theme ${msg.key}` : `${id} ${msg.t}`;
    // Told last, told again last: a drawing picked after the drawings.
    this.told.delete(key);
    this.told.set(key, msg);
  }

  /** What the engine says that a new one should know: the view as scrolled, a replay's moment, a drawing placed. */
  heard(msg: FromWorker): void {
    if (msg.t === 'evicted') this.forget(msg.id);
    else if (msg.t === 'replay') this.told.set(`${msg.id} replayAt`, { t: 'replayAt', id: msg.id, at: msg.value.at });
    else if (msg.t === 'event') {
      const { event, id } = msg;
      if (event.type === 'toolFinished' || event.type === 'drawingCreated') this.placed(id);
      if (event.type === 'view') {
        const [spacing, right] = event.value.split(',').map(Number);
        this.told.set(`${id} view`, { t: 'view', id, kind: event.kind, spacing: spacing!, right: right! });
      }
    }
  }

  private placed(id: string): void {
    this.presses = this.presses.filter((p) => p.id !== id);
  }

  private forget(id: string): void {
    this.placed(id);
    for (const key of this.told.keys()) if (key.startsWith(`${id} `)) this.told.delete(key);
  }
}
