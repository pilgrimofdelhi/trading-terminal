import { assert, assertEquals } from 'jsr:@std/assert@1';
import { lineWidth } from './note-lines.ts';

/** A letter ten wide, a W twenty. */
const wide = (text: string) => [...text].reduce((w, c) => w + (c === 'W' ? 20 : 10), 0);

Deno.test('the usual width stands where it breaks a text as the engine did', () => {
  assertEquals(lineWidth('the quick brown fox', 'the quick\nbrown fox', 104, wide), 104);
  assertEquals(lineWidth('one line', 'one line', 500, wide), 500);
  assertEquals(lineWidth('', '', 240, wide), 240);
});

Deno.test('else the nearest that does: the longest line in, no room for what begins the next', () => {
  // The engine took a W for ten.
  assertEquals(lineWidth('WWW WWW by', 'WWW WWW\nby', 75, wide), 130.1);
  // And had no room where the field has: "brown" is kept off the first line.
  assertEquals(lineWidth('the quick brown', 'the quick\nbrown', 200, wide), 149.9);
  // Only as far as a hyphen, whose word may go on to the next line after it.
  assertEquals(lineWidth('a risk-reward', 'a\nrisk-\nreward', 200, wide), 69.9);
});

Deno.test('a word broken inside it, blanks and breaks as typed', () => {
  const w = lineWidth('abcdefgh\n\n  ij  kl ', 'abcde\nfgh\n\n  ij\nkl', 300, wide)!;
  assert(w > 50 && w < 60, String(w));
  assertEquals(lineWidth('a\tb', 'a b', 100, wide), 100);
});

Deno.test('lines of another text say nothing', () => {
  for (const [text, lines] of [['abc', 'ab'], ['ab', 'abc'], ['ab\n', 'ab'], ['ab', 'ab\n'], ['ab cd', 'ab'], ['ab cd', 'ab\nce']]) assertEquals(lineWidth(text!, lines!, 100, wide), undefined, `${text}|${lines}`);
});
