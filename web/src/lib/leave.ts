/** How a dialog or menu goes away: at once for the page — its keys, clicks and focus are the page's again in the same
 *  moment — while its picture fades over what it covered. Nothing waits for it. */
import { onCleanup } from 'solid-js';

const STILL = '(prefers-reduced-motion: reduce)';

export function leaving(el: HTMLElement, ms = 120): void {
  onCleanup(() => {
    const parent = el.parentNode;
    if (!parent || matchMedia(STILL).matches || document.hidden) return;
    // Taken off the page a list loses its place: put back for the fade.
    const scrolled = [...el.querySelectorAll('*')].filter((e) => e.scrollTop > 0).map((e) => [e, e.scrollTop] as const);
    queueMicrotask(() => {
      if (el.isConnected || !parent.isConnected) return;
      el.inert = true;
      el.dataset.leaving = '';
      parent.appendChild(el);
      for (const [e, top] of scrolled) e.scrollTop = top;
      const done = () => el.remove();
      el.animate({ opacity: [1, 0] }, { duration: ms, easing: 'ease-out', fill: 'forwards' }).finished.then(done, done);
    });
  });
}

/** The focus back where it was, for a keyboard: a mouse's stays with the page, whose keys (Space, Tab) it would otherwise take. */
export function returning(box: () => HTMLElement): void {
  const from = document.activeElement as HTMLElement | null;
  if (!from?.matches(':focus-visible')) return;
  onCleanup(() => {
    const at = document.activeElement;
    if (at === document.body || box().contains(at)) queueMicrotask(() => from.isConnected && (document.activeElement === document.body || !document.activeElement) && from.focus({ preventScroll: true }));
  });
}
