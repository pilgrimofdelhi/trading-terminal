/**
 * The marks laid over the workspace (markup/Markup): their shapes, where a
 * press falls on them, moving and resizing them, and what is written down of
 * them. Pure, in the CSS pixels of the workspace area they were drawn on;
 * `fit` carries them to an area of another size.
 */
import { headOf, type Pt, smooth, thin } from './freehand.ts';

export type Kind = 'pen' | 'hl' | 'line' | 'arrow' | 'rect' | 'round' | 'ellipse' | 'spot' | 'text';
export type Fill = 'none' | 'tint' | 'solid';

export interface Mark {
  id: number;
  kind: Kind;
  /** A stroke's points; a line's two ends; a box's two opposite corners; a text's top left. */
  pts: Pt[];
  color: string;
  width: number;
  fill: Fill;
  dash: boolean;
  /** A text's words, its size, the width it wraps at (0: only where a line was broken) and its label behind it. */
  text?: string;
  size?: number;
  wrap?: number;
  bg?: boolean;
  /** Words in colours of their own, in order and apart; the rest is in the text's. */
  runs?: Run[];
}

/** The letters from `from` up to `to` of a text, in a colour of their own. */
export interface Run {
  from: number;
  to: number;
  color: string;
}

/** The marks of one workspace area, `w` × `h` CSS pixels when they were last placed. */
export interface Sheet {
  w: number;
  h: number;
  marks: Mark[];
}

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

export const KINDS: readonly Kind[] = ['pen', 'hl', 'line', 'arrow', 'rect', 'round', 'ellipse', 'spot', 'text'];
const BOXES: readonly Kind[] = ['rect', 'round', 'ellipse', 'spot'];
export const isBox = (k: Kind): boolean => BOXES.includes(k);
export const isStroke = (k: Kind): boolean => k === 'pen' || k === 'hl';
export const isLine = (k: Kind): boolean => k === 'line' || k === 'arrow';

/** A text's line height, and the room its label leaves around it, as shares of its size. */
export const LEADING = 1.3;
export const LABEL_PAD = 0.32;
export const TEXT_SIZES = { min: 9, max: 200 };

/** How wide a line of text is, at a size: the page's own measure (a canvas's), a guess until it is given. */
export type Measure = (line: string, size: number) => number;

/** A line as drawn, and where in the text it begins. */
export interface Row {
  from: number;
  text: string;
}

/** The lines a text is drawn in: where it was broken, and at `wrap` px between words (a word longer than that, within it). */
export function rowsOf(text: string, size: number, wrap: number, measure: Measure): Row[] {
  const out: Row[] = [];
  let from = 0;
  for (const para of text.split('\n')) {
    const next = from + para.length + 1;
    if (!(wrap > 0) || measure(para, size) <= wrap) {
      out.push({ from, text: para });
      from = next;
      continue;
    }
    let line = '';
    for (const word of para.split(/(?<=\s)/)) {
      if (line && measure((line + word).trimEnd(), size) > wrap) {
        out.push({ from, text: line.trimEnd() });
        from += line.length;
        line = '';
      }
      line += word;
      while (line.length > 1 && measure(line.trimEnd(), size) > wrap) {
        const chars = [...line];
        let n = chars.length - 1;
        while (n > 1 && measure(chars.slice(0, n).join(''), size) > wrap) n -= 1;
        const head = chars.slice(0, n).join('');
        out.push({ from, text: head });
        from += head.length;
        line = chars.slice(n).join('');
      }
    }
    out.push({ from, text: line.trimEnd() });
    from = next;
  }
  return out;
}

export const linesOf = (text: string, size: number, wrap: number, measure: Measure): string[] => rowsOf(text, size, wrap, measure).map((r) => r.text);

// ---------------------------------------------------------------- words in colours of their own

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

/** The runs kept with a text, those that make no sense left out. */
function readRuns(v: unknown, length: number): Run[] | undefined {
  if (!Array.isArray(v)) return undefined;
  let out: Run[] | undefined;
  for (const r of v.slice(0, 1000) as (Partial<Run> | null)[]) {
    if (!r || !Number.isInteger(r.from) || !Number.isInteger(r.to) || typeof r.color !== 'string' || !HEX.test(r.color)) continue;
    const [from, to] = [Math.max(0, r.from!), Math.min(length, r.to!)];
    if (to > from) out = painted(out, from, to, r.color);
  }
  return out;
}

function around(pts: readonly Pt[]): Box {
  let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const [x, y] of pts) {
    x0 = Math.min(x0, x);
    y0 = Math.min(y0, y);
    x1 = Math.max(x1, x);
    y1 = Math.max(y1, y);
  }
  return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
}

/** The box a mark's points take up, its thickness left out. */
export function boundsOf(m: Mark, measure: Measure): Box {
  if (m.kind !== 'text') return around(m.pts);
  const size = m.size ?? 20;
  const lines = linesOf(m.text ?? '', size, m.wrap ?? 0, measure);
  const w = m.wrap || Math.max(size * 0.5, ...lines.map((l) => measure(l, size)));
  return { x: m.pts[0]![0], y: m.pts[0]![1], w, h: lines.length * size * LEADING };
}

/** `m` with every point moved. */
export const moved = (m: Mark, dx: number, dy: number): Mark => ({ ...m, pts: m.pts.map(([x, y]): Pt => [x + dx, y + dy]) });

/** `to` turned about `from` to the nearest 45°, as far along it as the pointer is. */
export function snap45(from: Pt, to: Pt): Pt {
  const [dx, dy] = [to[0] - from[0], to[1] - from[1]];
  const a = Math.round(Math.atan2(dy, dx) / (Math.PI / 4)) * (Math.PI / 4);
  const d = dx * Math.cos(a) + dy * Math.sin(a);
  return [from[0] + Math.cos(a) * d, from[1] + Math.sin(a) * d];
}

/** The corner that makes the box from `from` a square, the longer side kept. */
export function square(from: Pt, to: Pt): Pt {
  const [dx, dy] = [to[0] - from[0], to[1] - from[1]];
  const s = Math.max(Math.abs(dx), Math.abs(dy));
  return [from[0] + (dx < 0 ? -s : s), from[1] + (dy < 0 ? -s : s)];
}

/** A handle: a line's end (`a`, `b`), or a box's side or corner by the compass. */
export type Handle = 'a' | 'b' | 'nw' | 'n' | 'ne' | 'e' | 'se' | 's' | 'sw' | 'w';
const COMPASS: readonly Handle[] = ['nw', 'ne', 'se', 'sw', 'n', 'e', 's', 'w'];

/** A selected mark's handles and where each is, `pad` px outside its box. */
export function handlesOf(m: Mark, measure: Measure, pad = 0): { at: Handle; p: Pt }[] {
  if (isLine(m.kind)) return [{ at: 'a', p: m.pts[0]! }, { at: 'b', p: m.pts[1]! }];
  const b = boundsOf(m, measure);
  const place = (h: Handle): Pt => [
    h.includes('w') ? b.x - pad : h.includes('e') ? b.x + b.w + pad : b.x + b.w / 2,
    h.startsWith('n') ? b.y - pad : h.startsWith('s') ? b.y + b.h + pad : b.y + b.h / 2,
  ];
  // A text has no top or bottom of its own to pull: its corners size it, its sides wrap it.
  // A side's handle on a short side would lie on the corners'.
  const room = (h: Handle) => (h === 'n' || h === 's' ? m.kind !== 'text' && b.w >= 40 : h === 'e' || h === 'w' ? b.h >= 40 || m.kind === 'text' : true);
  return COMPASS.filter(room).map((at) => ({ at, p: place(at) }));
}

/** `m` with its handle `at` dragged by (dx, dy) from where it was; `keep` keeps its proportions (a line: 45°). */
export function resized(m: Mark, at: Handle, dx: number, dy: number, keep: boolean, measure: Measure): Mark {
  if (at === 'a' || at === 'b') {
    const [still, end] = at === 'a' ? [m.pts[1]!, m.pts[0]!] : [m.pts[0]!, m.pts[1]!];
    const to: Pt = [end[0] + dx, end[1] + dy];
    const p = keep ? snap45(still, to) : to;
    return { ...m, pts: at === 'a' ? [p, still] : [still, p] };
  }
  const b = boundsOf(m, measure);
  const [west, east, north, south] = [at.includes('w'), at.includes('e'), at.startsWith('n'), at.startsWith('s')];
  if (m.kind === 'text') {
    const size = m.size ?? 20;
    if (!north && !south) {
      const w = Math.max(size * 2, b.w + (east ? dx : -dx));
      return { ...m, wrap: w, pts: [[west ? b.x + b.w - w : b.x, b.y]] };
    }
    // Along the box's own diagonal, so either way the pointer goes counts.
    const along = ((east ? dx : -dx) * b.w + (south ? dy : -dy) * b.h) / (b.w * b.w + b.h * b.h);
    const next = Math.min(TEXT_SIZES.max, Math.max(TEXT_SIZES.min, size * (1 + along)));
    const sized = { ...m, size: next, wrap: m.wrap ? (m.wrap * next) / size : 0 };
    const c = boundsOf(sized, measure);
    return { ...sized, pts: [[west ? b.x + b.w - c.w : b.x, north ? b.y + b.h - c.h : b.y]] };
  }
  let sx = b.w > 0 ? (b.w + (east ? dx : west ? -dx : 0)) / b.w : 1;
  let sy = b.h > 0 ? (b.h + (south ? dy : north ? -dy : 0)) / b.h : 1;
  if (keep && (east || west) && (north || south)) {
    const s = Math.max(Math.abs(sx), Math.abs(sy));
    sx = sx < 0 ? -s : s;
    sy = sy < 0 ? -s : s;
  }
  const [ax, ay] = [west ? b.x + b.w : b.x, north ? b.y + b.h : b.y];
  return { ...m, pts: m.pts.map(([x, y]): Pt => [ax + (x - ax) * sx, ay + (y - ay) * sy]) };
}

/** How far `p` is from the segment `a`–`b`. */
export function offSegment(p: Pt, a: Pt, b: Pt): number {
  const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
  const len2 = dx * dx + dy * dy;
  const t = len2 > 0 ? Math.min(1, Math.max(0, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2)) : 0;
  return Math.hypot(p[0] - a[0] - dx * t, p[1] - a[1] - dy * t);
}

const inside = (p: Pt, b: Box, by = 0): boolean => p[0] >= b.x - by && p[0] <= b.x + b.w + by && p[1] >= b.y - by && p[1] <= b.y + b.h + by;

/** Whether `p` is on the mark as drawn, `tol` px of slack: a filled shape anywhere in it, an outline on its line. */
export function touches(m: Mark, p: Pt, tol: number, measure: Measure): boolean {
  const reach = m.width / 2 + tol;
  if (isStroke(m.kind) || isLine(m.kind)) {
    if (m.pts.length === 1) return Math.hypot(p[0] - m.pts[0]![0], p[1] - m.pts[0]![1]) <= reach;
    return m.pts.some((q, i) => i > 0 && offSegment(p, m.pts[i - 1]!, q) <= reach);
  }
  const b = boundsOf(m, measure);
  if (m.kind === 'text') return inside(p, b, tol + (m.bg ? (m.size ?? 20) * LABEL_PAD : 0));
  if (!inside(p, b, reach)) return false;
  const full = m.fill !== 'none' && m.kind !== 'spot';
  if (m.kind === 'ellipse') {
    const [rx, ry] = [b.w / 2, b.h / 2];
    const [x, y] = [p[0] - b.x - rx, p[1] - b.y - ry];
    const at = (by: number) => (rx + by > 0 && ry + by > 0 ? (x / (rx + by)) ** 2 + (y / (ry + by)) ** 2 : Infinity);
    return at(reach) <= 1 && (full || at(-reach) >= 1);
  }
  return full || !(p[0] > b.x + reach && p[0] < b.x + b.w - reach && p[1] > b.y + reach && p[1] < b.y + b.h - reach);
}

/** The mark a press at `p` picks: the frontmost it is on, else the smallest outline it is inside of. */
export function pick(marks: readonly Mark[], p: Pt, tol: number, measure: Measure): Mark | null {
  // A spotlight lies under the rest, whenever it was drawn.
  const order = [...marks.filter((m) => m.kind === 'spot'), ...marks.filter((m) => m.kind !== 'spot')];
  for (let i = order.length - 1; i >= 0; i -= 1) if (touches(order[i]!, p, tol, measure)) return order[i]!;
  const area = (m: Mark) => {
    const b = boundsOf(m, measure);
    return b.w * b.h;
  };
  const held = order.filter((m) => isBox(m.kind) && inside(p, boundsOf(m, measure)));
  return held.sort((a, b) => area(a) - area(b))[0] ?? null;
}

/** Too small to have been meant: a click with a shape's tool, a text left empty. */
export function nothing(m: Mark): boolean {
  if (m.kind === 'text') return !m.text?.trim();
  if (isStroke(m.kind)) return m.pts.length === 0;
  const b = around(m.pts);
  return Math.hypot(b.w, b.h) < 5;
}

/** A stroke let go: only the points that carry its shape kept. */
export const settled = (m: Mark): Mark => (isStroke(m.kind) ? { ...m, pts: thin(m.pts, 0.5) } : m);

/** The marks on an area of another size: places move with it, thickness and letters stay as they are. */
export function fit(s: Sheet, w: number, h: number): Sheet {
  if (!(w > 0 && h > 0) || (s.w === w && s.h === h)) return s;
  const [kx, ky] = [w / s.w, h / s.h];
  return { w, h, marks: s.marks.map((m) => ({ ...m, pts: m.pts.map(([x, y]): Pt => [x * kx, y * ky]), ...(m.wrap ? { wrap: m.wrap * kx } : {}) })) };
}

const n = (v: number): string => String(Math.round(v * 100) / 100);
const poly = (pts: readonly Pt[]): string => pts.map(([x, y], i) => `${i ? 'L' : 'M'}${n(x)} ${n(y)}`).join('');

/** The `d` a stroke or a line is drawn with. */
export function strokePath(m: Mark): string {
  const pts = isStroke(m.kind) ? smooth(m.pts) : m.pts;
  // A dot: a line of no length, round at its ends.
  return pts.length === 1 ? `${poly(pts)}l.01 0` : poly(pts);
}

/** An arrow's open head: two wings off its tip, as the chart's arrows have. */
export const headPath = (m: Mark): string => poly(headOf(m.pts[0]!, m.pts[1]!, m.width));

/** Black or white, whichever reads on `#rrggbb` (WCAG's luminance). */
export function inkOn(hex: string): string {
  const v = parseInt(hex.slice(1, 7), 16);
  const f = (c: number) => (c / 255 <= 0.04045 ? c / 255 / 12.92 : ((c / 255 + 0.055) / 1.055) ** 2.4);
  return 0.2126 * f((v >> 16) & 255) + 0.7152 * f((v >> 8) & 255) + 0.0722 * f(v & 255) > 0.179 ? '#000000' : '#ffffff';
}

// ---------------------------------------------------------------- undo

/** What undo goes back through: whole sheets, which share the marks that did not change. */
export interface History {
  past: Sheet[];
  now: Sheet;
  next: Sheet[];
  /** What the last step was of: the same again (a nudge, a slider) joins it. */
  tag?: string;
}
const STEPS = 200;

export const fresh = (now: Sheet): History => ({ past: [], now, next: [] });

export function edit(h: History, marks: Mark[], tag?: string): History {
  const now = { ...h.now, marks };
  if (tag && tag === h.tag && h.past.length > 0) return { past: h.past, now, next: [], tag };
  return { past: [...h.past, h.now].slice(-STEPS), now, next: [], tag };
}

/** One step back, or forward; on the area as it is now, whatever its size was then. */
export function undo(h: History): History {
  const to = h.past.at(-1);
  return to ? { past: h.past.slice(0, -1), now: fit(to, h.now.w, h.now.h), next: [h.now, ...h.next] } : h;
}

export function redo(h: History): History {
  const to = h.next[0];
  return to ? { past: [...h.past, h.now], now: fit(to, h.now.w, h.now.h), next: h.next.slice(1) } : h;
}

// ---------------------------------------------------------------- kept

/** The marks of each desktop, as kept in this browser, with when they last changed. */
export type Kept = Record<string, Sheet & { at: number }>;
const MOST = 500;
const HEX = /^#[0-9a-f]{6}$/i;

function readMark(v: unknown, id: number): Mark | null {
  if (!v || typeof v !== 'object') return null;
  const m = v as Record<string, unknown>;
  const kind = KINDS.find((k) => k === m.kind);
  if (!kind || !Array.isArray(m.pts) || m.pts.length === 0) return null;
  const pts = m.pts.filter((p): p is Pt => Array.isArray(p) && p.length === 2 && p.every((c) => typeof c === 'number' && Number.isFinite(c)));
  const need = isStroke(kind) || kind === 'text' ? 1 : 2;
  if (pts.length !== m.pts.length || pts.length < need) return null;
  const num = (x: unknown, lo: number, hi: number, or: number) => (typeof x === 'number' && Number.isFinite(x) ? Math.min(hi, Math.max(lo, x)) : or);
  const mark: Mark = {
    id,
    kind,
    pts: isStroke(kind) ? pts : pts.slice(0, need),
    color: typeof m.color === 'string' && HEX.test(m.color) ? m.color : '#ff4d5f',
    width: num(m.width, 1, 80, 3),
    fill: m.fill === 'tint' || m.fill === 'solid' ? m.fill : 'none',
    dash: m.dash === true,
  };
  if (kind !== 'text') return mark;
  if (typeof m.text !== 'string' || !m.text.trim()) return null;
  const text = m.text.slice(0, 5000);
  const runs = readRuns(m.runs, text.length);
  return { ...mark, text, size: num(m.size, TEXT_SIZES.min, TEXT_SIZES.max, 20), wrap: num(m.wrap, 0, 20_000, 0), bg: m.bg === true, ...(runs && { runs }) };
}

/** What was kept, whatever is in the store: a sheet that makes no sense is left out, as is such a mark. */
export function readKept(raw: unknown): Kept {
  const out: Kept = {};
  if (!raw || typeof raw !== 'object') return out;
  for (const [key, v] of Object.entries(raw)) {
    const s = v as Partial<Sheet & { at: number }> | null;
    if (!s || !Array.isArray(s.marks) || !(Number(s.w) > 0 && Number(s.h) > 0)) continue;
    const marks = s.marks.slice(0, MOST).map((m, i) => readMark(m, i + 1)).filter((m) => m !== null);
    if (marks.length > 0) out[key] = { w: Number(s.w), h: Number(s.h), at: Number(s.at) || 0, marks };
  }
  return out;
}

const TENTH = (v: number) => Math.round(v * 10) / 10;
/** How long the marks of a desktop that is gone wait, should it come back from another browser. */
const LINGER = 30 * 86_400_000;

/** `kept` with `sheet` in it as `key`'s — none left, none kept — and those of desktops long gone dropped. */
export function keep(kept: Kept, key: string, sheet: Sheet, at: number, known: readonly string[]): Kept {
  const out: Kept = {};
  for (const [k, v] of Object.entries(kept)) if (k !== key && (known.includes(k) || at - v.at < LINGER)) out[k] = v;
  if (sheet.marks.length > 0) out[key] = { w: sheet.w, h: sheet.h, at, marks: sheet.marks.map((m) => ({ ...m, pts: m.pts.map(([x, y]): Pt => [TENTH(x), TENTH(y)]) })) };
  return out;
}
