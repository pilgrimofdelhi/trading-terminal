/**
 * Two copies of the watchlists (lib/watch-store) as one, for the workspace's
 * merge when another PC or tab saved too (workspace/desktops `merge3`). Loaded
 * with the first such merge rather than with the page.
 */
import { LIST_MAX, type WatchStore } from './watch-store';

const same = (a: unknown, b: unknown): boolean => JSON.stringify(a) === JSON.stringify(b);

/**
 * Two copies of the store as one, against the last both agreed on: each list,
 * flag, note and colour name from the side that changed it, or the newer side
 * when both did, so a symbol flagged on one PC and a list made on another both
 * survive. Without a base, the newer whole.
 */
export function mergeWatch(ours: WatchStore | undefined, theirs: WatchStore | undefined, base: WatchStore | undefined, oursNewer: boolean): WatchStore | undefined {
  if (!ours || !theirs || !base) return (oursNewer ? ours : theirs) ?? ours ?? theirs;
  const pick = <T>(o: T, t: T, b: T): T => (same(o, b) ? t : same(t, b) ? o : oursNewer ? o : t);
  const map = <T>(o: Record<string, T>, t: Record<string, T>, b: Record<string, T>): Record<string, T> => {
    const out: Record<string, T> = {};
    for (const k of Object.keys({ ...o, ...t })) {
      const v = pick(o[k], t[k], b[k]);
      if (v !== undefined) out[k] = v;
    }
    return out;
  };
  const byId = (s: WatchStore) => Object.fromEntries(s.lists.map((l) => [l.id, l]));
  const ids = (s: WatchStore) => s.lists.map((l) => l.id);
  const lists = map(byId(ours), byId(theirs), byId(base));
  return {
    lists: [...new Set([...pick(ids(ours), ids(theirs), ids(base)), ...Object.keys(lists)])].flatMap((id) => lists[id] ?? []).slice(0, LIST_MAX),
    flags: map(ours.flags, theirs.flags, base.flags),
    names: map(ours.names, theirs.names, base.names),
    notes: map(ours.notes, theirs.notes, base.notes),
  };
}
