/**
 * A settings window that floats over the workspace, as TradingView's: dragged
 * anywhere by its header with a mouse, a trackpad or a finger, as tall wherever
 * it stands (its body scrolls), its header always in reach, and done with, its
 * changes kept, on a press anywhere outside it. That press does nothing else.
 */
import { createSignal, type JSX, onCleanup, onMount } from 'solid-js';
import { pointerDrag } from './drag';

export interface Place {
  left: number;
  top: number;
}
export interface Room {
  width: number;
  height: number;
}

const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v));
/** Clear of the window's edges, and the least of the header kept in sight. */
const GAP = 8;
const GRIP = 80;

/** How big it may be in `view`: `sheet` on a phone, where the chart shows over it. */
export const windowSize = (width: number, view: Room, sheet = false): Room => ({
  width: Math.min(width, view.width - 2 * GAP),
  height: Math.round(sheet ? view.height * 0.66 : Math.min(640, view.height - 2 * GAP)),
});

/** Whole on the screen: where it opens, and after the browser's window changed size. */
export const inView = (at: Place, size: Room, view: Room): Place => ({
  left: clamp(at.left, GAP, Math.max(GAP, view.width - size.width - GAP)),
  top: clamp(at.top, GAP, Math.max(GAP, view.height - size.height - GAP)),
});

/** Dragged: past the edges as far as leaves its header to take hold of. */
export const inReach = (at: Place, size: Room, view: Room): Place => ({
  left: clamp(at.left, GRIP - size.width, view.width - GRIP),
  top: clamp(at.top, 0, view.height - 40),
});

/** What counts as the window's own though it stands apart on the page: the colour picker, a toast, a tooltip. */
const OWN = '.cpop, .toasts, .tip';
/** Buttons a press outside still works: another indicator's gear opens its settings at once. */
const WORKS = '.legend .btns';

/** The rest of a press already dealt with, up to its click, kept from the page: it draws, drags and orders nothing. */
function swallow(down: PointerEvent): void {
  const eat = (e: Event) => {
    if (e instanceof PointerEvent && e.type !== 'click' && e.pointerId !== down.pointerId) return;
    if (e.type === 'dblclick' && (e.target as Element).closest?.('.legend')) return;
    e.preventDefault();
    e.stopPropagation();
  };
  const over = (e: PointerEvent) => {
    if (e.pointerId === down.pointerId) setTimeout(done, 400);
  };
  const again = (e: PointerEvent) => e !== down && removeEventListener('click', eat, true);
  const kinds = ['pointermove', 'pointerup', 'click', 'dblclick'] as const;
  const done = () => {
    for (const k of kinds) removeEventListener(k, eat, true);
    removeEventListener('pointerup', over, true);
    removeEventListener('pointercancel', over, true);
    removeEventListener('pointerdown', again, true);
  };
  for (const k of kinds) addEventListener(k, eat, true);
  addEventListener('pointerup', over, true);
  addEventListener('pointercancel', over, true);
  addEventListener('pointerdown', again, true);
  eat(down);
}

/**
 * `start` is where it would open on a wide screen, `box` its element, and
 * `keep` what a press outside does: close, with what was changed kept.
 */
export function floatWindow(o: { width: number; start: Place; box(): HTMLElement; keep(): void }): { style(): JSX.CSSProperties; drag(e: PointerEvent): void } {
  const view = (): Room => ({ width: innerWidth, height: innerHeight });
  const size = () => windowSize(o.width, view(), innerWidth <= 760 && matchMedia('(pointer: coarse)').matches);
  // On a phone from the foot of the screen, the chart in sight over it.
  const [at, setAt] = createSignal(inView(innerWidth <= 760 ? { left: o.start.left, top: innerHeight } : o.start, size(), view()));
  const [room, setRoom] = createSignal(size());

  const drag = (e: PointerEvent) => {
    if (e.button !== 0 || (e.target as Element).closest('button')) return;
    const el = e.currentTarget as HTMLElement;
    const [x, y, from] = [e.clientX, e.clientY, at()];
    el.setPointerCapture(e.pointerId);
    pointerDrag((m) => m.pointerId === e.pointerId && setAt(inReach({ left: from.left + m.clientX - x, top: from.top + m.clientY - y }, size(), view())), undefined, el);
  };

  onMount(() => {
    const onDown = (e: PointerEvent) => {
      const on = e.target as Element;
      if (o.box().contains(on) || on.closest?.(OWN)) return;
      // A field's change lands as it loses the focus: before the window goes, or what was typed last is lost.
      const field = document.activeElement;
      if (field instanceof HTMLElement && o.box().contains(field)) field.blur();
      if (e.button === 0 && !on.closest?.(WORKS)) swallow(e);
      o.keep();
    };
    const onResize = () => {
      setRoom(size());
      setAt((a) => inView(a, { ...size(), height: 40 }, view()));
    };
    addEventListener('pointerdown', onDown, true);
    addEventListener('resize', onResize);
    onCleanup(() => {
      removeEventListener('pointerdown', onDown, true);
      removeEventListener('resize', onResize);
    });
  });

  return { style: () => ({ left: `${at().left}px`, top: `${at().top}px`, width: `${room().width}px`, 'max-height': `${room().height}px` }), drag };
}

/** Beside what it is for, `[x, y, width, height]` in `anchor`: to its right, else its left; by the price axis where neither has room. */
export const beside = (anchor: Element, at: readonly number[], width: number, view = innerWidth): Place => {
  const r = anchor.getBoundingClientRect();
  const [x, y, w = 0] = at;
  if (x === undefined || y === undefined) return byChart(anchor, width);
  const [right, left] = [r.left + x + w + 20, r.left + x - width - 20];
  return right + width + GAP <= view ? { left: right, top: r.top + y - 60 } : left >= GAP ? { left, top: r.top + y - 60 } : byChart(anchor, width);
};

/** Beside the price axis of the chart `anchor` is, under its first row. */
export const byChart = (anchor: Element, width: number): Place => {
  const r = anchor.getBoundingClientRect();
  return { left: r.right - width - 76, top: r.top + 34 };
};
