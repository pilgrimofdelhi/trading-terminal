/**
 * A freehand stroke made neat, as the chart's brush is (crates/render/src/freehand.rs,
 * whose steps and figures these are): the points a hand gave thinned for
 * keeping, and drawn as a smooth curve through them that keeps the corners it meant.
 */
export type Pt = [number, number];

/** How far apart the curve's points are laid before smoothing (px). */
const STEP = 4;
/** The reach each side of a point (px) over which its turn is measured. */
const REACH = 10;
/** A turn sharper than this is a corner kept sharp: the cosine of about 66°. */
const CORNER_COS = 0.4;
/** How many times the laid points are eased toward their neighbours. */
const RELAX = 4;
/** The most points a stroke is laid at. */
const MOST = 4000;

const far = (a: Pt, b: Pt): number => Math.hypot(a[0] - b[0], a[1] - b[1]);
const lerp = (a: Pt, b: Pt, t: number): Pt => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];

function offLine(p: Pt, a: Pt, b: Pt): number {
  const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
  const len2 = dx * dx + dy * dy;
  const t = len2 > 0 ? Math.min(1, Math.max(0, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2)) : 0;
  return Math.hypot(p[0] - a[0] - dx * t, p[1] - a[1] - dy * t);
}

/** The points that carry the stroke more than `eps` px from the line through the ones kept either side (Ramer–Douglas–Peucker). */
export function thin(points: readonly Pt[], eps: number): Pt[] {
  const last = points.length - 1;
  if (last <= 1) return [...points];
  const keep = new Set([0, last]);
  const todo: [number, number][] = [[0, last]];
  for (let at = todo.pop(); at; at = todo.pop()) {
    const [a, b] = at;
    let [most, best] = [eps, -1];
    for (let i = a + 1; i < b; i += 1) {
      const d = offLine(points[i]!, points[a]!, points[b]!);
      if (d > most) [most, best] = [d, i];
    }
    if (best < 0) continue;
    keep.add(best);
    todo.push([a, best], [best, b]);
  }
  return points.filter((_, i) => keep.has(i));
}

/** The stroke through `points` as it is drawn: its corners where it has them, smooth between. Its ends are its own. */
export function smooth(points: readonly Pt[]): Pt[] {
  // Points under a pixel and a half apart add only jitter; the last stands for one too near it.
  const pts: Pt[] = [];
  for (const p of points) if (pts.length === 0 || far(p, pts.at(-1)!) >= 1.5) pts.push(p);
  const end = points.at(-1);
  if (end && pts.at(-1) !== end) {
    if (pts.length > 1) pts.pop();
    pts.push(end);
  }
  if (pts.length < 3) return pts;
  const along = [0];
  for (let i = 1; i < pts.length; i += 1) along.push(along[i - 1]! + far(pts[i]!, pts[i - 1]!));
  const step = Math.max(STEP, along.at(-1)! / MOST);
  const out: Pt[] = [];
  const cuts = corners(pts, along);
  for (let c = 1; c < cuts.length; c += 1) {
    const piece = resample(pts.slice(cuts[c - 1]!, cuts[c]! + 1), step);
    for (let r = 0; r < RELAX; r += 1) relax(piece);
    const cut = chaikin(piece);
    for (let i = out.length > 0 ? 1 : 0; i < cut.length; i += 1) out.push(cut[i]!);
  }
  return out;
}

/** Where the stroke turns sharply, measured over REACH each side so that jitter does not count; with its ends. */
function corners(pts: readonly Pt[], along: readonly number[]): number[] {
  const last = pts.length - 1;
  const cuts = [0];
  let best: { at: number; cos: number } | null = null;
  let [back, fwd] = [0, 0];
  for (let i = 1; i < last; i += 1) {
    while (back + 1 < i && along[i]! - along[back + 1]! >= REACH) back += 1;
    fwd = Math.max(fwd, i + 1);
    while (fwd < last && along[fwd]! - along[i]! < REACH) fwd += 1;
    let cos = 1;
    // Too near an end to tell a corner from the hand settling.
    if (along[i]! - along[back]! >= REACH / 2 && along[fwd]! - along[i]! >= REACH / 2) {
      const [p, a, b] = [pts[i]!, pts[back]!, pts[fwd]!];
      const [ux, uy, vx, vy] = [p[0] - a[0], p[1] - a[1], b[0] - p[0], b[1] - p[1]];
      cos = (ux * vx + uy * vy) / Math.max(1e-6, Math.hypot(ux, uy) * Math.hypot(vx, vy));
    }
    if (cos < CORNER_COS) {
      if (!best || cos < best.cos) best = { at: i, cos };
    } else if (best) {
      cuts.push(best.at);
      best = null;
    }
  }
  if (best) cuts.push(best.at);
  cuts.push(last);
  return cuts;
}

/** Points every `step` px along `pts`, its two ends kept. */
function resample(pts: readonly Pt[], step: number): Pt[] {
  const out: Pt[] = [pts[0]!];
  let left = step;
  for (let i = 1; i < pts.length; i += 1) {
    const [a, b] = [pts[i - 1]!, pts[i]!];
    const len = far(a, b);
    let d = 0;
    while (len - d >= left) {
      d += left;
      out.push(lerp(a, b, d / len));
      left = step;
    }
    left -= len - d;
  }
  const end = pts.at(-1)!;
  if (out.length > 1 && far(end, out.at(-1)!) < step / 3) out.pop();
  out.push(end);
  return out;
}

/** Each point eased a quarter toward each neighbour, in place; the ends stay. */
function relax(pts: Pt[]): void {
  let prev = pts[0]!;
  for (let i = 1; i < pts.length - 1; i += 1) {
    const [p, q] = [pts[i]!, pts[i + 1]!];
    pts[i] = [0.25 * prev[0] + 0.5 * p[0] + 0.25 * q[0], 0.25 * prev[1] + 0.5 * p[1] + 0.25 * q[1]];
    prev = p;
  }
}

/** Chaikin's corner cutting, once; the ends kept. */
function chaikin(pts: readonly Pt[]): Pt[] {
  if (pts.length < 3) return [...pts];
  const out: Pt[] = [pts[0]!];
  for (let j = 0; j + 1 < pts.length; j += 1) {
    if (j > 0) out.push(lerp(pts[j]!, pts[j + 1]!, 0.25));
    if (j + 2 < pts.length) out.push(lerp(pts[j]!, pts[j + 1]!, 0.75));
  }
  out.push(pts.at(-1)!);
  return out;
}

/** An open arrowhead at `tip`: two wings 35° off the line from `from` (drawings.rs `arrow`), never longer than the line. */
export function headOf(from: Pt, tip: Pt, width: number): Pt[] {
  const len = far(from, tip);
  if (len < 1) return [tip];
  const [ux, uy] = [(tip[0] - from[0]) / len, (tip[1] - from[1]) / len];
  const size = Math.min(6 + width * 2.8, len);
  const [back, side] = [size * 0.819, size * 0.574];
  const wing = (s: number): Pt => [tip[0] - ux * back - uy * side * s, tip[1] - uy * back + ux * side * s];
  return [wing(1), tip, wing(-1)];
}
