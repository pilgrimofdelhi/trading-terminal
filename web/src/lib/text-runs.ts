/**
 * Words of one text in colours of their own: what the Markup tool's texts and
 * the chart's text drawings share. Pure. A run is counted in letters as the
 * browser counts them (UTF-16 units) from the start of the whole text; the
 * chart's engine counts the same (`TextRun` in the render crate).
 */

export const HEX = /^#[0-9a-f]{6}$/i;

/** The letters from `from` up to `to` of a text, in a colour of their own. */
export interface Run {
  from: number;
  to: number;
  color: string;
}

/** `text`, which begins at `from` of its mark, cut where its colour changes; no colour is the mark's own. */
export function pieces(text: string, runs: readonly Run[] = [], from = 0): { text: string; color?: string }[] {
  const out: { text: string; color?: string }[] = [];
  let at = 0;
  for (const run of runs) {
    const [a, b] = [Math.max(at, run.from - from), Math.min(text.length, run.to - from)];
    if (b <= a) continue;
    if (a > at) out.push({ text: text.slice(at, a) });
    out.push({ text: text.slice(a, b), color: run.color });
    at = b;
  }
  if (at < text.length || out.length === 0) out.push({ text: text.slice(at) });
  return out;
}

/** Runs in order, empty ones gone and like neighbours joined; none at all is `undefined`. */
function tidy(runs: Run[]): Run[] | undefined {
  const out: Run[] = [];
  for (const r of runs.filter((x) => x.to > x.from).sort((a, b) => a.from - b.from)) {
    const last = out.at(-1);
    if (last && last.to === r.from && last.color === r.color) last.to = r.to;
    else out.push({ ...r });
  }
  return out.length > 0 ? out : undefined;
}

/** What `runs` leave outside `from`–`to`. */
const outside = (runs: readonly Run[], from: number, to: number): Run[] => runs.flatMap((r) => [{ ...r, to: Math.min(r.to, from) }, { ...r, from: Math.max(r.from, to) }]);

/** `runs` with the letters from `from` up to `to` in `color`. */
export const painted = (runs: readonly Run[] | undefined, from: number, to: number, color: string): Run[] | undefined => tidy([...outside(runs ?? [], from, to), { from, to, color }]);

/** The one colour of the letters from `from` up to `to`, `own` where they have none; empty when they differ. */
export function colorIn(runs: readonly Run[] | undefined, from: number, to: number, own: string): string {
  const all = new Set(pieces(' '.repeat(to - from), runs, from).map((p) => p.color ?? own));
  return all.size === 1 ? [...all][0]! : '';
}

/**
 * `runs` after the text was edited from `old` to `now`, the caret then at
 * `caret`: each letter keeps its colour, and what was typed or pasted takes
 * that of the letters it replaced, else of the one before it on its line.
 */
export function retyped(runs: readonly Run[] | undefined, old: string, now: string, caret: number): Run[] | undefined {
  if (!runs) return undefined;
  // What follows the caret is as it was; before it, as much as is the same.
  let tail = 0;
  while (tail < Math.min(old.length, now.length - caret) && old[old.length - 1 - tail] === now[now.length - 1 - tail]) tail += 1;
  let head = 0;
  while (head < Math.min(old.length, now.length) - tail && old[head] === now[head]) head += 1;
  const [end, to] = [old.length - tail, now.length - tail];
  const by = to - end;
  const like = end > head ? head : head > 0 && old[head - 1] !== '\n' ? head - 1 : -1;
  const color = runs.find((r) => r.from <= like && like < r.to)?.color;
  const kept = runs.flatMap((r) => [{ ...r, to: Math.min(r.to, head) }, { ...r, from: Math.max(r.from, end) + by, to: r.to + by }]);
  return tidy(color ? [...kept, { from: head, to, color }] : kept);
}

/** The runs kept with a text `length` letters long, those that make no sense left out; colours as `ok` has them. */
export function readRuns(v: unknown, length: number, ok = HEX): Run[] | undefined {
  if (!Array.isArray(v)) return undefined;
  let out: Run[] | undefined;
  for (const r of v.slice(0, 1000) as (Partial<Run> | null)[]) {
    if (!r || !Number.isInteger(r.from) || !Number.isInteger(r.to) || typeof r.color !== 'string' || !ok.test(r.color)) continue;
    const [from, to] = [Math.max(0, r.from!), Math.min(length, r.to!)];
    if (to > from) out = painted(out, from, to, r.color);
  }
  return out;
}

// ---------------------------------------------------------------- a drawing's

/** Where a drawing's style keeps them, as `from-to:#rrggbb` a run and `|` between: a style's values are flat, and a look (`LOOK_KEYS`) has none. */
export const RUNS_KEY = 'textRuns';
/** As many as the engine draws, so a style stays under what the server takes. */
const MOST = 300;
/** A drawing's colours may be see-through. */
const HEXA = /^#[0-9a-f]{6}([0-9a-f]{2})?$/i;

/** The runs of a drawing's `style`, over its `text`. */
export function runsOf(style: Record<string, unknown>, text: string): Run[] | undefined {
  const kept = style[RUNS_KEY];
  if (typeof kept !== 'string' || !kept) return undefined;
  const run = (part: string) => {
    const m = /^(\d+)-(\d+):(.+)$/.exec(part);
    return m && { from: Number(m[1]), to: Number(m[2]), color: m[3] };
  };
  return readRuns(kept.split('|').slice(0, MOST).map(run), text.length, HEXA);
}

/** `style` with `runs` for its words; none, and it has none. */
export function withRuns<S extends Record<string, unknown>>(style: S, runs: readonly Run[] | undefined): S {
  const { [RUNS_KEY]: _, ...rest } = style;
  return (runs?.length ? { ...rest, [RUNS_KEY]: runs.slice(0, MOST).map((r) => `${r.from}-${r.to}:${r.color}`).join('|') } : rest) as S;
}

/** The text as it is kept, no blanks around it, and its runs moved along. */
export function trimmed(text: string, runs?: readonly Run[]): { text: string; runs?: Run[] } {
  const out = text.trim();
  const by = text.length - text.trimStart().length;
  const moved = runs?.map((r) => ({ ...r, from: Math.max(0, r.from - by), to: Math.min(out.length, r.to - by) }));
  return { text: out, runs: moved && tidy(moved) };
}
