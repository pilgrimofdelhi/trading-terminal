/** The fonts a Markup text can be in; none, and it is in the page's. Their files: markup.css, public/fonts/mark. */
export interface Face {
  id: string;
  label: string;
  tip: string;
  stack: string;
}

const NEXT = 'StonkyInter, system-ui, sans-serif';

export const FACES: readonly Face[] = [
  { id: '', label: 'Stonky', tip: 'The font of the whole page, as set in Themes', stack: 'var(--font)' },
  { id: 'inter', label: 'Inter', tip: 'Clean and open', stack: NEXT },
  { id: 'jost', label: 'Jost', tip: 'Round and geometric: a free font in the manner of Futura', stack: `MarkJost, ${NEXT}` },
  { id: 'montserrat', label: 'Montserrat', tip: 'Wide and modern', stack: `MarkMontserrat, ${NEXT}` },
  { id: 'oswald', label: 'Oswald', tip: 'Tall and narrow, for headlines', stack: `MarkOswald, ${NEXT}` },
  { id: 'playfair', label: 'Playfair', tip: 'Playfair Display: elegant, with serifs', stack: 'MarkPlayfair, Georgia, serif' },
  { id: 'playfair-italic', label: 'Playfair Italic', tip: 'Playfair Display, slanted', stack: 'MarkPlayfairItalic, Georgia, serif' },
  { id: 'dancing', label: 'Dancing Script', tip: 'Cursive: joined, flowing letters', stack: 'MarkDancing, cursive' },
  { id: 'caveat', label: 'Caveat', tip: 'Like quick handwriting', stack: 'MarkCaveat, cursive' },
];

export const faceOf = (id?: string): Face => FACES.find((f) => f.id === id) ?? FACES[0]!;
