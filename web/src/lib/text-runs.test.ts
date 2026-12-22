import { assertEquals } from 'jsr:@std/assert@1';
import { lookOf } from './drawing-style.ts';
import { colorIn, painted, pieces, retyped, type Run, runsOf, trimmed, withRuns } from './text-runs.ts';

const [RED, BLUE] = ['#ff0000', '#0000ff'];
const cut = (text: string, runs: Run[] | undefined, from = 0) => pieces(text, runs, from).map((p) => `${p.text}${p.color === RED ? '/r' : p.color === BLUE ? '/b' : ''}`);

Deno.test('markup words: a colour on part of a text, over another, and the whole of it', () => {
  let runs = painted(undefined, 4, 7, RED);
  assertEquals(cut('one two three', runs), ['one ', 'two/r', ' three']);
  runs = painted(runs, 6, 13, BLUE);
  assertEquals(cut('one two three', runs), ['one ', 'tw/r', 'o three/b']);
  assertEquals(painted(runs, 4, 6, BLUE), [{ from: 4, to: 13, color: BLUE }]);
  assertEquals([colorIn(runs, 4, 6, '#fff'), colorIn(runs, 0, 3, '#fff'), colorIn(runs, 0, 6, '#fff'), colorIn(runs, 5, 8, '#fff')], [RED, '#fff', '', '']);
  assertEquals(cut('', runs), ['']);
});

Deno.test('markup words: colours follow the letters as the text is edited', () => {
  const runs = [{ from: 4, to: 7, color: RED }];
  const typed = (old: string, now: string, caret: number) => cut(now, retyped(runs, old, now, caret));
  const old = 'one two three';
  assertEquals(typed(old, 'one! two three', 4), ['one! ', 'two/r', ' three']);
  assertEquals(typed(old, 'one twoo three', 8), ['one ', 'twoo/r', ' three'], 'typed after a coloured letter, as it');
  assertEquals(typed(old, 'one ttwo three', 5), ['one t', 'two/r', ' three'], 'typed before the first, as what is before');
  assertEquals(typed(old, 'one six three', 7), ['one ', 'six/r', ' three'], 'typed over, as what was there');
  assertEquals(typed(old, 'three', 0), ['three']);
  assertEquals(typed(old, 'onwo three', 2), ['on', 'wo/r', ' three']);
  assertEquals(cut('a\nb', retyped([{ from: 0, to: 1, color: RED }], 'a\n', 'a\nb', 3)), ['a/r', '\nb'], 'a new line begins plain');
});

Deno.test('drawing words: kept flat in the style and read back, nonsense left out and none past the text', () => {
  const runs = [{ from: 0, to: 4, color: RED }, { from: 6, to: 9, color: `${BLUE}80` }];
  const style = withRuns({ textColor: '#ffffff' }, runs);
  assertEquals(style, { textColor: '#ffffff', textRuns: '0-4:#ff0000|6-9:#0000ff80' } as typeof style);
  assertEquals(runsOf(style, 'one two three'), runs);
  assertEquals(runsOf(style, 'one two'), [runs[0]!, { ...runs[1]!, to: 7 }], 'an older browser made the text shorter');
  assertEquals(runsOf(style, 'one'), [{ from: 0, to: 3, color: RED }]);
  assertEquals(withRuns(style, undefined), { textColor: '#ffffff' } as typeof style);
  for (const bad of [undefined, null, 7, true, '', '|', '1-2', 'x-2:#ff0000', '2-1:#ff0000', '-1-2:#ff0000', '0-2:red', '0-2:#ff0', '9-12:#ff0000', '1e9-2:#ff0000']) assertEquals(runsOf({ textRuns: bad }, 'one two'), undefined, String(bad));
  assertEquals(runsOf({ textRuns: `junk|0-3:${RED}|2-5:${BLUE}` }, 'one two'), [{ from: 0, to: 2, color: RED }, { from: 2, to: 5, color: BLUE }]);
});

Deno.test('drawing words: never more than the server takes in a style, and no part of a look', () => {
  const many = Array.from({ length: 2000 }, (_, i) => ({ from: i * 2, to: i * 2 + 1, color: `${RED}80` }));
  assertEquals(JSON.stringify(withRuns({}, many)).length < 7000, true);
  assertEquals(lookOf({ textColor: BLUE, textRuns: '0-1:#ff0000' }), { textColor: BLUE });
});

Deno.test('drawing words: kept without the blanks around the text, ₹, emoji and Hindi counted as the browser does', () => {
  const words = '  \n₹5 🚀 नमस्ते \n';
  const at = (s: string, color: string) => ({ from: words.indexOf(s), to: words.indexOf(s) + s.length, color });
  const { text, runs } = trimmed(words, [at('₹5', RED), at('नमस्ते \n', BLUE)]);
  assertEquals([text, ...cut(text, runs)], ['₹5 🚀 नमस्ते', '₹5/r', ' 🚀 ', 'नमस्ते/b']);
  assertEquals(trimmed('  a ', [{ from: 0, to: 2, color: RED }]), { text: 'a', runs: undefined });
  assertEquals(trimmed(' a '), { text: 'a', runs: undefined });
});
