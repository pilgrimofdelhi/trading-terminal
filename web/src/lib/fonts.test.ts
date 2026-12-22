import { assert, assertEquals } from 'jsr:@std/assert';
import { defaultWorkspace, validate } from '../workspace/model.ts';
import { chartTextWidth, FONT, FONTS, fontOf } from './fonts.ts';
import { THEMES, withTheme } from './themes.ts';

const reread = (theme: Record<string, string>) => validate(JSON.parse(JSON.stringify({ ...defaultWorkspace(), theme })))!.theme;

Deno.test('a font picked is kept with the workspace, and through a change of theme', () => {
  for (const f of FONTS) assertEquals(fontOf(reread({ [FONT]: f.id })).id, f.id);
  for (const t of THEMES) assertEquals(withTheme({ [FONT]: 'inter' }, t)[FONT], 'inter', t.id);
});

Deno.test('a workspace saved before fonts, or with one no longer offered, is in the usual monospace', () => {
  for (const theme of [{}, { bull: '#123456' }, { [FONT]: 'comic' }, { [FONT]: '' }]) {
    const font = fontOf(reread(theme as Record<string, string>));
    assertEquals([font.id, font.stack, font.url], ['mono', '', undefined]);
  }
});

Deno.test('each bundled font is a file here with its licence, named by styles.css as the workers name it', () => {
  const css = Deno.readTextFileSync(new URL('../styles.css', import.meta.url));
  const licence = Deno.readTextFileSync(new URL('../../public/fonts/ui/LICENSE.txt', import.meta.url));
  for (const f of FONTS.filter((x) => x.url)) {
    // The workers take the stack's first family as the face's name: one plain word.
    const family = f.stack.split(',')[0]!;
    assert(/^\w+$/.test(family), family);
    assert(css.includes(`@font-face { font-family: ${family}; src: url(${f.url})`), family);
    assert(licence.includes(f.url!.split('/').pop()!), f.url);
    assert(Deno.statSync(new URL(`../../public${f.url}`, import.meta.url)).size < 60_000, f.url);
  }
});

Deno.test('a chart label in the usual monospace is as wide as it was', () => {
  assertEquals(chartTextWidth('Long 1250 @ 1,450.00', 10, FONTS[0]!), 20 * 10 * 0.57);
});
