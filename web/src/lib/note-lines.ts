/**
 * How a note typed on the chart is broken into lines: as the engine breaks it (`wrap_lines` in the render
 * crate), whose measure of a letter is its own. Pure.
 */

/** The engine's usual font (crates/wasm, text.rs), its lines' distance past their size, and the width a text wraps at when none is set. */
export const MONO = 'ui-monospace, SFMono-Regular, Menlo, Consolas, "Liberation Mono", monospace';
export const LINE_GAP = 4;
export const WRAP_PX = 240;

/** As much of a word as holds together, from its start. */
const HOLDS = /^[^\s\-?…—–]*[-?…—–]?/;

/**
 * A field's width that breaks `text` as the engine broke it into `lines` (one a line): `usual` where that
 * does, else the nearest that does, by the letters as wide as the field has them (`wide`). None when the
 * lines are of another text than this.
 */
export function lineWidth(text: string, lines: string, usual: number, wide: (text: string) => number): number | undefined {
  const all = lines.split('\n');
  /** The longest line fits; none has room for what begins the next. */
  let [least, under] = [0, Infinity];
  let at = 0;
  for (const [i, line] of all.entries()) {
    if (text.slice(at, at + line.length).replace(/[\t\r]/g, ' ') !== line) return undefined;
    at += line.length;
    least = Math.max(least, wide(line));
    const blanks = /^[ \t\r]*/.exec(text.slice(at))![0];
    const next = text[at + blanks.length];
    if (next === undefined || next === '\n') {
      at += blanks.length + 1;
      if (next === undefined ? i < all.length - 1 : i === all.length - 1) return undefined;
      continue;
    }
    if (i === all.length - 1) return undefined;
    // A word broken inside it: its next letter had no room.
    const inside = blanks === '' && !/[-?…—–]$/.test(line);
    const rest = text.slice(at + blanks.length);
    under = Math.min(under, wide(line + blanks + (inside ? String.fromCodePoint(rest.codePointAt(0)!) : HOLDS.exec(rest)![0])));
    at += blanks.length;
  }
  // A hair over the longest, for a width rounded down.
  return under - least < 0.2 ? least + 0.1 : Math.min(Math.max(usual, least + 0.1), under - 0.1);
}
