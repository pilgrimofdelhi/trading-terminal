/**
 * Sector rotation (a relative rotation graph, as JdK's RRG draws it, worked
 * out openly): each group's weekly closes against NIFTY 50's as a ratio,
 * normalised against its own last quarter (see `rotation`). RS-Ratio above
 * 100: stronger against NIFTY than its usual; RS-Momentum above 100: getting
 * stronger. Leading, Weakening, Lagging, Improving follow round clockwise.
 */

export type Quadrant = 'Leading' | 'Weakening' | 'Lagging' | 'Improving';
export interface RotationPoint {
  /** The week's last trading day, ms. */
  at: number;
  ratio: number;
  momentum: number;
}

/** Weeks each group is read against: about a quarter. */
const WEEKS = 12;

/** The last trading day of each week (weeks counted from 1 Jan 1970, a Thursday: Monday-based), oldest first. */
export function weekly(rows: readonly (readonly [number, number])[]): [number, number][] {
  const out: [number, number][] = [];
  const week = (t: number) => Math.floor((t / 86_400_000 + 3) / 7);
  for (const r of rows) {
    if (out.length && week(out[out.length - 1]![0]) === week(r[0])) out[out.length - 1] = [r[0], r[1]];
    else out.push([r[0], r[1]]);
  }
  return out;
}

/** z-score of `xs[i]` among the `n` values ending at `i`; none until there are `n`. */
function z(xs: number[], i: number, n: number): number | null {
  if (i + 1 < n) return null;
  const part = xs.slice(i + 1 - n, i + 1);
  const mean = part.reduce((a, v) => a + v, 0) / n;
  const sd = Math.sqrt(part.reduce((a, v) => a + (v - mean) ** 2, 0) / n);
  return sd > 0 ? (xs[i]! - mean) / sd : 0;
}

/** Smoothed: an exponential average over `n`. */
function ema(xs: (number | null)[], n: number): (number | null)[] {
  const k = 2 / (n + 1);
  let prev: number | null = null;
  return xs.map((v) => (v === null ? null : (prev = prev === null ? v : prev + k * (v - prev))));
}

/**
 * A group's path, its last `tail` weeks, from its daily closes and NIFTY's
 * (`[ms, close]`, oldest first), as rotation graphs normalise it: RS-Ratio is
 * 100 plus how far its strength against NIFTY stands from its own last
 * `WEEKS` weeks (in standard deviations), RS-Momentum 100 plus the same of
 * RS-Ratio's week-on-week change; both smoothed over three weeks. So each
 * group is read against its own habits, and the groups spread round 100
 * whether small companies as a whole led NIFTY lately or lagged it.
 */
export function rotation(group: readonly (readonly [number, number])[], nifty: readonly (readonly [number, number])[], tail = 5): RotationPoint[] {
  const bench = new Map(nifty.map(([t, c]) => [Math.floor(t / 86_400_000), c]));
  const rel = weekly(group.filter(([t]) => bench.has(Math.floor(t / 86_400_000))).map(([t, c]) => [t, c / bench.get(Math.floor(t / 86_400_000))!] as const));
  const values = rel.map((r) => r[1]);
  const ratio = ema(values.map((_, i) => z(values, i, WEEKS)), 3);
  const change = ratio.map((v, i) => (v === null || i === 0 || ratio[i - 1] === null ? null : v - ratio[i - 1]!));
  const known = change.map((v) => v ?? 0);
  const momentum = ema(change.map((v, i) => (v === null ? null : z(known, i, WEEKS))), 3);
  const out: RotationPoint[] = [];
  rel.forEach(([at], i) => {
    const [r, m] = [ratio[i], momentum[i]];
    if (r != null && m != null && i >= 2 * WEEKS) out.push({ at, ratio: 100 + r, momentum: 100 + m });
  });
  return out.slice(-tail);
}

/**
 * The groups' own average, a day at a time: each group's close over its first,
 * averaged (geometrically) over those that traded that day. Against it, the
 * graph shows which groups lead the others, whatever the market as a whole did.
 */
export function average(groups: readonly (readonly (readonly [number, number])[])[]): [number, number][] {
  const sums = new Map<number, { t: number; log: number; n: number }>();
  for (const g of groups) {
    const base = g[0]?.[1];
    if (!base || base <= 0) continue;
    for (const [t, c] of g) {
      if (c <= 0) continue;
      const day = Math.floor(t / 86_400_000);
      const s = sums.get(day) ?? { t, log: 0, n: 0 };
      s.log += Math.log(c / base);
      s.n += 1;
      sums.set(day, s);
    }
  }
  const most = Math.max(0, ...[...sums.values()].map((s) => s.n));
  // A day only some groups traded on (a group's first days) would tilt the average: left out.
  return [...sums.values()].filter((s) => s.n >= most * 0.8).sort((a, b) => a.t - b.t).map((s) => [s.t, 1000 * Math.exp(s.log / s.n)]);
}

export function quadrant(p: Pick<RotationPoint, 'ratio' | 'momentum'>): Quadrant {
  if (p.ratio >= 100) return p.momentum >= 100 ? 'Leading' : 'Weakening';
  return p.momentum >= 100 ? 'Improving' : 'Lagging';
}
