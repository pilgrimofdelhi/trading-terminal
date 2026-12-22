/**
 * A heatmap cell's colour (panels/SeasonalityPanel, the financial tables of
 * lib/fin-heat): the theme's up or down colour mixed into the panel's surface,
 * by strength. Each theme picks those two (Blue Pink: blue and pink, kind to
 * red–green colour blindness), so every heatmap reads as its charts do. As fills
 * (`--bull-fill`), not the shades its text takes; `--heat` strengthens them on a white page.
 */
import type { JSX } from 'solid-js';

/** `t` in [-1, 1]: above 0 the up colour, below the down colour; 0 none. */
export function shade(t: number): JSX.CSSProperties | undefined {
  if (!t) return undefined;
  const mix = Math.round(8 + Math.abs(t) * 34);
  const bg = `color-mix(in oklab, var(${t > 0 ? '--bull-fill' : '--bear-fill'}) calc(${mix}% * var(--heat)), var(--surface))`;
  // Its figure black or white on the shade, whichever reads (styles.css --bw): the theme's text fell under 4.5:1 on a strong one.
  return { background: bg, color: `color(from ${bg} srgb var(--bw) var(--bw) var(--bw))` };
}
