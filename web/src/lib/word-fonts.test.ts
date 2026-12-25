import { assert, assertEquals } from 'jsr:@std/assert';
import { factoryStyle } from './drawing-style.ts';
import { FIRST_FONT, WORD_FONTS, wordFont } from './word-fonts.ts';

Deno.test('each font for words is files here, with their licence, named by styles.css as the workers name them', () => {
  const css = Deno.readTextFileSync(new URL('../styles.css', import.meta.url));
  const licence = Deno.readTextFileSync(new URL('../../public/fonts/words/LICENSE.txt', import.meta.url));
  for (const f of WORD_FONTS.filter((x) => x.stack)) {
    assert(f.files.some((x) => x.name === f.stack.split(',')[0]), f.id);
    for (const { name, url, weight, range } of f.files) {
      assert(css.includes(`@font-face { font-family: ${name}; src: url(${url}) format('woff2'); font-weight: ${weight}; font-display: swap;${range ? ` unicode-range: ${range};` : ''} }`), url);
      assert(Deno.statSync(new URL(`../../public${url}`, import.meta.url)).size < 80_000, url);
      if (url.includes('/words/')) assert(licence.includes(/words\/(jost|oswald|architects-daughter|caveat)-/.exec(url)![1]!), url);
    }
  }
});

Deno.test('a new text on the chart is in the first font; one saved before fonts is in the chart’s own', () => {
  assertEquals(factoryStyle('text').textFont, FIRST_FONT);
  assertEquals([wordFont(undefined).id, wordFont('gone').id, wordFont('caveat').id], ['', '', 'caveat']);
});
