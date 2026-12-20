/** The page's rows between the top bar's foot and the status bar's head, in CSS pixels:
 *  the whole page where a bar is missing or the two make no sense. */
export function workspaceBand(height: number, topBarFoot?: number, statusBarHead?: number): { top: number; bottom: number } {
  const [top, bottom] = [Math.max(0, topBarFoot ?? 0), statusBarHead ?? height];
  return top < bottom && bottom <= height ? { top, bottom } : { top: 0, bottom: height };
}
