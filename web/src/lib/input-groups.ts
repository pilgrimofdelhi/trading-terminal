/**
 * A script's settings under headings, as TradingView groups them. Stonky's own
 * scripts name theirs beside their hints (lib/formula-sources `groups`); any
 * other gives one with a comment line of its own over the settings it heads:
 *
 *   // --- Smoothing ---
 *   input length = 5
 *
 * Only how they are listed: a setting's place in the script, by which it is
 * saved, is left alone.
 */

/** A heading, and the names of the settings under it, by spaces. */
export type Group = readonly [head: string, names: string];

export interface InputSet {
  /** Empty for those before any heading. */
  head: string;
  items: number[];
}

/** The headings a script's own text gives, each with its settings' names. */
export function groupsIn(source: string): Group[] {
  const out: [string, string][] = [];
  for (const line of source.split('\n')) {
    const head = /^\s*\/\/\s*[-=]{2,}\s*(.*?[^\s=-])\s*[-=]*\s*$/.exec(line)?.[1];
    if (head) out.push([head, '']);
    const name = /^\s*input\s+(\w+)/.exec(line)?.[1];
    if (name && out.length) out.at(-1)![1] += ` ${name}`;
  }
  return out.filter(([, names]) => names);
}

/** The settings in `order`, under their headings; those no heading names come first. */
export function inputGroups(order: readonly number[], nameOf: (i: number) => string, own?: readonly Group[], source?: string): InputSet[] {
  const groups = own ?? (source ? groupsIn(source) : []);
  const left = new Set(order);
  const sets = groups.map(([head, names]) => ({
    head,
    items: names.trim().split(/\s+/).flatMap((n) => {
      const i = [...left].find((x) => nameOf(x) === n);
      if (i === undefined) return [];
      left.delete(i);
      return [i];
    }),
  }));
  return [{ head: '', items: [...left] }, ...sets].filter((s) => s.items.length > 0);
}
