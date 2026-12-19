/** A colour swatch that opens the colour picker (ColorPopover): the palette,
 *  the reader's saved colours, a custom colour and, where the setting keeps
 *  one, an opacity. Every colour in the app is chosen through it. Kept apart
 *  from the drawing dialog so the chart's toolbar can use it without loading
 *  the dialog, and the picker itself is loaded on the first open. */
import { createSignal, type JSX, lazy, onCleanup, Show } from 'solid-js';
import { Portal } from 'solid-js/web';
import { tl } from '../lib/i18n';

const ColorPopover = lazy(() => import('./ColorPopover'));

/** `#rrggbb` and an opacity 0–100 out of any `#rgb`, `#rrggbb` or `#rrggbbaa`. */
export function splitColor(color: unknown, fallback = '#2962ff'): { hex: string; opacity: number } {
  let c = typeof color === 'string' && color.startsWith('#') ? color.slice(1) : fallback.slice(1);
  if (c.length === 3) c = [...c].map((ch) => ch + ch).join('');
  const hex = `#${c.slice(0, 6).padEnd(6, '0')}`;
  const opacity = c.length >= 8 ? Math.round((parseInt(c.slice(6, 8), 16) / 255) * 100) : 100;
  return { hex, opacity: Number.isFinite(opacity) ? opacity : 100 };
}

export function joinColor(hex: string, opacity: number): string {
  if (opacity >= 100) return hex;
  const a = Math.round((Math.max(0, opacity) / 100) * 255)
    .toString(16)
    .padStart(2, '0');
  return `${hex}${a}`;
}

/** Only one picker is open at a time: opening one closes the last. */
let closeOpenPalette: (() => void) | null = null;

export interface ColorFieldProps {
  value: string;
  onChange(v: string): void;
  /** What it colours: the swatch's tooltip and name, and the picker's. */
  title?: string;
  /** Whether the setting keeps an opacity (`#rrggbbaa`); without it the picker has no opacity and hands back `#rrggbb`. Default true. */
  alpha?: boolean;
  disabled?: boolean;
  /** Classes for the swatch, as `chip` for Settings' larger squares. */
  class?: string;
  /** Drawn over the swatch (Settings' indicator colours are numbered). */
  children?: JSX.Element;
}

/** A colour swatch that opens the picker. */
export function ColorField(props: ColorFieldProps) {
  // Placed on the page's body, not in the dialog or the chart: a scroll box
  // would clip it, and a panel's container query would make `fixed` mean the panel.
  const [open, setOpen] = createSignal(false);
  let button!: HTMLButtonElement;
  const close = (focusBack = false) => {
    if (closeOpenPalette === shut) closeOpenPalette = null;
    setOpen(false);
    if (focusBack) button.focus();
  };
  const shut = () => close();
  const toggle = () => {
    if (open()) return close();
    if (closeOpenPalette !== shut) closeOpenPalette?.();
    closeOpenPalette = shut;
    setOpen(true);
  };
  onCleanup(() => {
    if (closeOpenPalette === shut) closeOpenPalette = null;
  });
  const alpha = () => props.alpha !== false;
  const parts = () => splitColor(props.value);
  const name = () => props.title ?? tl('Colour');
  const said = () => `${name()}: ${parts().hex}${alpha() && parts().opacity < 100 ? `, ${parts().opacity}%` : ''}`;
  return (
    <span class="dcolor">
      <button
        ref={button}
        type="button"
        class={`swatchbtn${props.class ? ` ${props.class}` : ''}`}
        classList={{ open: open() }}
        // The tooltip names it for screen readers too (lib/tooltip): what it colours and the colour.
        data-tip={said()}
        aria-label={said()}
        aria-haspopup="dialog"
        aria-expanded={open()}
        disabled={props.disabled}
        onPointerDown={(e) => e.stopPropagation()}
        onPointerEnter={() => void import('./ColorPopover')}
        onClick={toggle}
        style={{ '--c': props.value || 'transparent' }}
      >
        {props.children}
      </button>
      <Show when={open()}>
        <Portal>
          <ColorPopover anchor={button} value={props.value} alpha={alpha()} title={name()} onChange={(v) => props.onChange(v)} onClose={close} />
        </Portal>
      </Show>
    </span>
  );
}
