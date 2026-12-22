/// <reference lib="deno.ns" />
import { assertEquals } from 'jsr:@std/assert@1';
import { groupsIn, inputGroups } from './input-groups.ts';

const names = ['length', 'smooth', 'colour', 'late'];
const nameOf = (i: number) => names[i]!;

Deno.test('a script’s own comment lines head the settings under them', () => {
  const source = '// A note\ninput length = 5\n// --- Smoothing ---\ninput smooth = 2 "x"\n// == Colours ==\ninput colour = red\n// ---------\nx = 1';
  assertEquals(groupsIn(source), [['Smoothing', ' smooth'], ['Colours', ' colour']]);
  assertEquals(inputGroups([0, 1, 2, 3], nameOf, undefined, source), [{ head: '', items: [0, 3] }, { head: 'Smoothing', items: [1] }, { head: 'Colours', items: [2] }]);
});

Deno.test('without headings, one list in its own order', () => {
  assertEquals(inputGroups([2, 0, 1], nameOf), [{ head: '', items: [2, 0, 1] }]);
});

// Stonky's own: read as text, as formula-sources pulls its scripts in through Vite.
Deno.test({
  name: 'Stonky’s own headings name every setting of their script, each once',
  ignore: (await Deno.permissions.query({ name: 'read', path: '..' })).state !== 'granted',
  fn: async () => {
    const text = await Deno.readTextFile(new URL('./formula-sources.ts', import.meta.url));
    const blocks = [...text.matchAll(/'tradoor\.(\w+)': \{\n {4}groups: \[\n([\s\S]*?)\n {4}\],/g)];
    assertEquals(blocks.length, 7);
    for (const [, id, body] of blocks) {
      const listed = [...body!.matchAll(/\['[^']+', '([^']+)'\]/g)].flatMap((m) => m[1]!.split(' '));
      const script = await Deno.readTextFile(new URL(`../../../crates/frost-script/sources/${id}.frost`, import.meta.url));
      const inputs = [...script.matchAll(/^input (\w+) = (\w+\()?/gm)].filter((m) => m[2] !== 'mark(' && m[2] !== 'color(').map((m) => m[1]!);
      assertEquals([...listed].sort(), inputs.sort(), id);
    }
  },
});
