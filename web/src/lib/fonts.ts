/**
 * The terminal's font, picked in Settings: one for the page and every canvas. Kept with the theme by its id,
 * apart from the colours (picking a theme leaves it), left out for the usual monospace.
 *
 * The bundled ones are in public/fonts/ui, a file each of every weight from regular to bold, all with
 * figures of one width; styles.css names them (`@font-face`), so a browser fetches one only once it is used.
 */
import { createSignal } from 'solid-js';

export const FONT = 'ui.font';

export interface FontChoice {
  id: string;
  label: string;
  note: string;
  /** The CSS families, first choice first; empty for the page's own (`--font` in styles.css) and the engine's. The first is a name with no spaces or quotes. */
  stack: string;
  /** Its file, for the workers, which see none of the page's fonts. */
  url?: string;
}

/** The system's plain sans: Segoe UI on Windows, Helvetica Neue on a Mac, Roboto on Android. Each has figures of one width, as San Francisco (`system-ui` on a Mac) has not. */
const SANS = '"Segoe UI", "Helvetica Neue", Roboto, Arial, sans-serif';

export const FONTS: readonly FontChoice[] = [
  { id: 'mono', label: 'Monospace', note: 'The usual: every letter as wide as the next', stack: '' },
  { id: 'system', label: 'System sans', note: "Your computer's own plain font, nothing to download", stack: SANS },
  { id: 'inter', label: 'Inter', note: 'Clean and open, made for screens', stack: `StonkyInter, ${SANS}`, url: '/fonts/ui/Inter.woff2' },
  { id: 'roboto', label: 'Roboto', note: 'Compact: the most on a small screen', stack: `StonkyRoboto, ${SANS}`, url: '/fonts/ui/Roboto.woff2' },
  { id: 'plex', label: 'IBM Plex Sans', note: 'Letters and figures hard to mistake', stack: `StonkyPlex, ${SANS}`, url: '/fonts/ui/IBMPlexSans.woff2' },
  { id: 'jetbrains', label: 'JetBrains Mono', note: 'Monospace, taller and wider', stack: 'StonkyJetBrains, ui-monospace, Menlo, Consolas, monospace', url: '/fonts/ui/JetBrainsMono.woff2' },
];

/** The font a theme asks for: the usual one unless it names another that is offered. */
export const fontOf = (theme: Record<string, string | undefined>): FontChoice => FONTS.find((f) => f.id === theme[FONT]) ?? FONTS[0]!;

/** Moves on each time a font's file has come: a canvas drawn before it is drawn again. */
export const [fontLoads, setFontLoads] = createSignal(0);

/** The page's font put in place, and said once its file is in. */
export function applyFont(font: FontChoice): void {
  const { style } = document.documentElement;
  if (font.stack) style.setProperty('--font', font.stack);
  else style.removeProperty('--font');
  // One file holds every weight. One that will not come leaves the system's sans in its place.
  if (font.url) document.fonts.load(`12px ${font.stack}`).then(() => setFontLoads((n) => n + 1), () => {});
}

let measure: CanvasRenderingContext2D | null = null;

/** How wide a chart writes `text` at `px`: its glyphs, or in the usual monospace some 0.57 of the size a character (0.55 to 0.6 across faces). */
export function chartTextWidth(text: string, px: number, font: FontChoice): number {
  if (!font.stack) return text.length * px * 0.57;
  fontLoads();
  measure ??= document.createElement('canvas').getContext('2d');
  if (!measure) return text.length * px * 0.57;
  measure.font = `${px}px ${font.stack}`;
  return measure.measureText(text).width;
}
