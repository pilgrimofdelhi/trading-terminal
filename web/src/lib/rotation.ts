/**
 * Sector rotation (a relative rotation graph, as JdK's RRG draws it, worked
 * out simply): each group's weekly closes against NIFTY 50's as a ratio;
 * RS-Ratio is that ratio against its own 10-week average (above 100: stronger
 * than the market lately), RS-Momentum is RS-Ratio against a week before
 * (above 100: getting stronger). Leading, Weakening, Lagging, Improving
 * follow round the four quarters clockwise.
 */

export type Quadrant = 'Leading' | 'Weakening' | 'Lagging' | 'Improving';
export interface RotationPoint {
  /** The week's last trading day, ms. */
  at: number;
  ratio: number;
  momentum: number;
}

const WEEKS = 10;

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

/** A group's path, its last `tail` weeks: from its daily closes and NIFTY's (`[ms, close]`, oldest first). */
export function rotation(group: readonly (readonly [number, number])[], nifty: readonly (readonly [number, number])[], tail = 6): RotationPoint[] {
  const bench = new Map(nifty.map(([t, c]) => [Math.floor(t / 86_400_000), c]));
  const rel = weekly(group.filter(([t]) => bench.has(Math.floor(t / 86_400_000))).map(([t, c]) => [t, c / bench.get(Math.floor(t / 86_400_000))!] as const));
  const rsr: { at: number; v: number }[] = [];
  for (let i = WEEKS - 1; i < rel.length; i++) {
    const avg = rel.slice(i - WEEKS + 1, i + 1).reduce((a, r) => a + r[1], 0) / WEEKS;
    rsr.push({ at: rel[i]![0], v: (100 * rel[i]![1]) / avg });
  }
  const out: RotationPoint[] = [];
  for (let i = 1; i < rsr.length; i++) out.push({ at: rsr[i]!.at, ratio: rsr[i]!.v, momentum: (100 * rsr[i]!.v) / rsr[i - 1]!.v });
  return out.slice(-tail);
}

export function quadrant(p: Pick<RotationPoint, 'ratio' | 'momentum'>): Quadrant {
  if (p.ratio >= 100) return p.momentum >= 100 ? 'Leading' : 'Weakening';
  return p.momentum >= 100 ? 'Improving' : 'Lagging';
}
