/**
 * The fonts words can be in, whatever the page's own is: a drawing's on the chart, and Markup's. The page has
 * their files by styles.css, a chart's worker loads them itself (engine/worker), and the chart engine knows
 * each by its id (render `WORD_FONTS`). Files: public/fonts/words.
 */
export interface WordFont {
  id: string;
  label: string;
  tip: string;
  /** CSS families, its own first; empty for the page's or the chart's. */
  stack: string;
  /** For a worker: each face's name, file, weights and the letters it is asked for, all where none are said. */
  files: readonly { name: string; url: string; weight: string; range?: string }[];
}

/** Inter: a font itself, and for the letters the others have not (Jost and Architects Daughter have no rupee sign). */
const INTER = { name: 'StonkyInter', url: '/fonts/ui/Inter.woff2', weight: '400 700' };
const NEXT = 'StonkyInter, "Segoe UI", "Helvetica Neue", Roboto, Arial, sans-serif';
const RUPEE = 'U+20B9';
const file = (name: string, of: string, weight = '400 700') => ({ name, url: `/fonts/words/${of}.woff2`, weight });

export const WORD_FONTS: readonly WordFont[] = [
  { id: '', label: 'Stonky', tip: 'The font of the whole page, as set in Themes', stack: '', files: [] },
  { id: 'jost', label: 'Jost', tip: 'Round and geometric: a free font in the manner of Futura', stack: `WordsJost, ${NEXT}`, files: [file('WordsJost', 'jost-latin-wght-normal'), INTER] },
  { id: 'inter', label: 'Inter', tip: 'Clean and open', stack: NEXT, files: [INTER] },
  { id: 'oswald', label: 'Oswald', tip: 'Tall and narrow, for headlines', stack: `WordsOswald, ${NEXT}`, files: [file('WordsOswald', 'oswald-latin-wght-normal'), { ...file('WordsOswald', 'oswald-latin-ext-wght-normal'), range: RUPEE }] },
  { id: 'architects', label: 'Architects Daughter', tip: 'Neat hand lettering, as on a drawing', stack: `WordsArchitects, ${NEXT}`, files: [file('WordsArchitects', 'architects-daughter-latin-400-normal', '400'), INTER] },
  { id: 'caveat', label: 'Caveat', tip: 'Like quick handwriting', stack: `WordsCaveat, ${NEXT}`, files: [file('WordsCaveat', 'caveat-latin-wght-normal'), { ...file('WordsCaveat', 'caveat-latin-ext-wght-normal'), range: RUPEE }] },
];

/** What a new text is in. */
export const FIRST_FONT = 'jost';

export const wordFont = (id: unknown): WordFont => WORD_FONTS.find((f) => f.id === id) ?? WORD_FONTS[0]!;
