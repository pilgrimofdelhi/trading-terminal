/** What every list that drops from a button does the same (components/Menu for those at a point): the arrows, Home and
 *  End go along its rows, it stays in the window, and its picture fades as it goes. `ref={popMenu}` on the box. */
import { onMount } from 'solid-js';
import { leaving, returning } from './leave';

const ROWS = 'button:not(:disabled), input:not(:disabled), select, a[href]';
const TYPED = 'input:not([type=checkbox], [type=radio]), select, textarea';

/** The arrows, Home and End along the rows; true when it was one of them. */
export function stepRows(e: KeyboardEvent, box: HTMLElement, rows = ROWS): boolean {
  if ((e.target as Element).matches(TYPED)) return false;
  const side = !!(e.target as Element).closest('.group, .lm-row, .wl-flags');
  const step = { ArrowDown: 1, ArrowUp: -1, ArrowRight: side ? 1 : 0, ArrowLeft: side ? -1 : 0 }[e.key];
  if (!step && e.key !== 'Home' && e.key !== 'End') return false;
  const all = [...box.querySelectorAll<HTMLElement>(rows)].filter((el) => el.getClientRects().length > 0);
  const at = all.indexOf(document.activeElement as HTMLElement);
  const to = e.key === 'Home' ? 0 : e.key === 'End' ? -1 : at < 0 ? (step! > 0 ? 0 : -1) : (at + step!) % all.length;
  all.at(to)?.focus();
  e.preventDefault();
  e.stopPropagation();
  return true;
}

export function popMenu(box: HTMLElement): void {
  leaving(box, 90);
  returning(() => box);
  box.tabIndex = -1;
  // On the box itself: before the page's own keys, which are heard on the window.
  box.addEventListener('keydown', (e) => stepRows(e, box));
  const place = () => {
    if (!box.isConnected) return;
    const r = box.getBoundingClientRect();
    const over = Math.max(0, r.right - innerWidth + 6) - Math.max(0, 6 - r.left);
    if (over) box.style.translate = `${-over}px`;
    // At a point it moves up; under its button, which stays in sight, it scrolls.
    const fixed = getComputedStyle(box).position === 'fixed';
    // What cuts it off: the window, or a panel's edge it hangs in.
    let foot = innerHeight - 6;
    if (!fixed) for (let p = box.parentElement; p; p = p.parentElement) if (getComputedStyle(p).overflowY !== 'visible') foot = Math.min(foot, p.getBoundingClientRect().bottom - 4);
    const low = r.bottom - foot;
    if (low <= 0) return;
    if (fixed && r.top - low >= 6) box.style.translate = `${-over}px ${-low}px`;
    else Object.assign(box.style, { maxHeight: `${Math.max(120, foot - r.top)}px`, overflowY: 'auto' });
  };
  onMount(() => {
    if (!box.contains(document.activeElement)) box.focus({ preventScroll: true });
    // After its own list has fitted itself (a chart's `fitMenu`).
    queueMicrotask(place);
  });
}
