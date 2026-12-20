/** The page's rows between the top bar's foot and the status bar's head, in CSS pixels:
 *  the whole page where a bar is missing or the two make no sense. */
export function workspaceBand(height: number, topBarFoot?: number, statusBarHead?: number): { top: number; bottom: number } {
  const [top, bottom] = [Math.max(0, topBarFoot ?? 0), statusBarHead ?? height];
  return top < bottom && bottom <= height ? { top, bottom } : { top: 0, bottom: height };
}

/** Across, in pixels, that the workspace's picture aims for: 4K, as a chart's picture is. */
export const SHOT_WIDE = 3840;
/** At least twice the page's CSS pixels: a Retina screen's own sharpness. */
export const SHOT_MIN_SCALE = 2;
/** Past four times the page it is only pixels, not detail. */
export const SHOT_MAX_SCALE = 4;
/** The most pixels a picture is made of (about 160 MB while it is drawn), and the longest side a browser's canvas takes. */
export const SHOT_MAX_PIXELS = 40_000_000;
export const SHOT_MAX_SIDE = 16_384;

/**
 * How many times larger than its CSS pixels the workspace of `width` × `height`
 * is drawn: 4K across where that is between twice and four times the page,
 * but never past the pixel and side limits, which win over the twice (a huge
 * window comes out as large as is safe, not at all).
 */
export function shotScale(width: number, height: number): number {
  if (!(width > 0 && height > 0)) return SHOT_MIN_SCALE;
  const want = Math.min(SHOT_MAX_SCALE, Math.max(SHOT_MIN_SCALE, SHOT_WIDE / width));
  const cap = Math.min(Math.sqrt(SHOT_MAX_PIXELS / (width * height)), SHOT_MAX_SIDE / width, SHOT_MAX_SIDE / height);
  return Math.max(1, Math.min(want, cap));
}
