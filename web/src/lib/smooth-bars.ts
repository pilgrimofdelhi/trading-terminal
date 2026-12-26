/**
 * Smoothness of a chart's own closed bars, whatever the timeframe, for its info
 * box: worked out in the page by the screens' own Rust (crates/smooth-wasm over
 * crates/screens smooth.rs), a small module components/ChartInfo
 * loads with the first box that needs it. The bars are the chart worker's (`watchBars`): closed ones, and in
 * a bar replay those before its cursor alone.
 */
import type { ChartBars } from '../engine/protocol';
import type { Smoothness } from './smoothness';

export interface SmoothWasm {
  memory: WebAssembly.Memory;
  sm_alloc(len: number): number;
  sm_free(ptr: number, len: number): void;
  sm_measure(bars: number, n: number, barMs: number): number;
  sm_look_back(barMs: number): number;
}

/** As crates/smooth-wasm lists them. */
const WORDS = ['Very smooth', 'Smooth', 'Average', 'Choppy', 'Very choppy', 'Hard to trade', 'Too new', 'Rarely traded', 'Too few bars'];
const WAYS = ['rising', 'falling', 'sideways'] as const;

/** Measured whole, with no wait inside: two charts never mix. */
export function measure(x: SmoothWasm, k: Pick<ChartBars, 'barMs' | 'time' | 'open' | 'high' | 'low' | 'close' | 'volume'>): Smoothness | null {
  // All it reads, and a little over for bars it would pass by; with a day's, all: how long a stock has traded counts.
  const from = k.barMs === 86_400_000 ? 0 : Math.max(0, k.time.length - x.sm_look_back(k.barMs) - 50);
  const cols = [k.time, k.open, k.high, k.low, k.close, k.volume].map((c) => c.subarray(from));
  const n = cols[0]!.length;
  const p = x.sm_alloc(n * 6);
  const room = new Float64Array(x.memory.buffer, p, n * 6);
  cols.forEach((c, i) => room.set(c, i * n));
  const out = x.sm_measure(p, n, k.barMs);
  const f = out ? new Float64Array(x.memory.buffer, out, 14).slice() : null;
  x.sm_free(p, n * 6);
  if (!f) return null;
  const [score, word, way, straight, swings, depth, since, moved, count, deep, rest, start, bars, stuck] = f as unknown as number[];
  return { score: score! < 0 ? null : score!, word: WORDS[word!]!, way: WAYS[way!]!, straight: straight!, swings: swings!, depth: depth!, since: since!, moved: moved!, count: count!, deep: deep!, rest: rest!, from: start!, bars: bars!, stuck: stuck! };
}
