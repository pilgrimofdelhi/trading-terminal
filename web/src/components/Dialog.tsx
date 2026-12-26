/**
 * The one dialog shell: the backdrop closes it, so does Escape; its header has
 * the title, what stands beside it and the cross; its body scrolls between that
 * header and its footer. Focused as it opens, so its keys work from the first
 * one, unless it says what to focus (a search box) or focuses its own. Tab stays
 * inside it, and the focus goes back where it was. Its look is `.dialog` in
 * styles.css: a dialog's own class sets its size and what is its own.
 */
import { Show, type JSX } from 'solid-js';
import { tl } from '../lib/i18n';
import { Icon } from '../lib/icons';
import { leaving, returning } from '../lib/leave';

const FIELDS = 'button, input, select, textarea, a[href], summary, [tabindex]';

/** Tab from the last control goes to the first, and back. */
function keepTab(e: KeyboardEvent, box: HTMLElement): void {
  const all = [...box.querySelectorAll<HTMLElement>(FIELDS)].filter((el) => el.tabIndex >= 0 && !el.matches(':disabled') && el.getClientRects().length > 0);
  const at = all.indexOf(e.target as HTMLElement);
  if (e.shiftKey ? at > 0 : at !== all.length - 1) return;
  e.preventDefault();
  all.at(e.shiftKey ? -1 : 0)?.focus();
}

export function Dialog(props: {
  class: string;
  title?: string;
  /** Its name where the header shows none: a search's. */
  label?: string;
  /** In the header after the title, where the space would be: a search box. */
  head?: JSX.Element;
  /** Every key, before the dialog's own; one it answers (preventDefault) stops there. */
  onKey?(e: KeyboardEvent): void;
  /** What takes the focus as it opens; false: the dialog's own content does. */
  focus?: (() => HTMLElement | undefined) | false;
  /** Dragged by its header (Settings): what a press on it does, and where the dialog now stands. */
  grab?: { down(e: PointerEvent, box: HTMLElement): void; home(): void; at(): string | undefined };
  /** It stops for an answer (components/Ask). */
  alert?: boolean;
  onClose(): void;
  children: JSX.Element;
}) {
  let box!: HTMLDivElement;
  returning(() => box);
  const onHeader = (e: Event) => !(e.target as Element).closest('button, input');
  return (
    <div class="backdrop" ref={(el) => leaving(el)} onPointerDown={(e) => (props.alert && e.stopPropagation(), props.onClose())}>
      <div
        class={`dialog ${props.class}`}
        role={props.alert ? 'alertdialog' : 'dialog'}
        aria-modal="true"
        aria-label={props.title ?? props.label}
        style={{ translate: props.grab?.at() }}
        tabIndex={-1}
        ref={(el) => {
          box = el;
          if (props.focus !== false) queueMicrotask(() => (props.focus ? props.focus() : el)?.focus());
        }}
        onPointerDown={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          // Enter on the cross is the cross's alone: never the search's pick.
          if (e.key !== 'Enter' || !(e.target as Element).closest('.x')) props.onKey?.(e);
          if (e.defaultPrevented) return;
          if (e.key === 'Tab') keepTab(e, box);
          if (e.key !== 'Escape') return;
          e.stopPropagation();
          props.onClose();
        }}
      >
        <header classList={{ grab: !!props.grab }} onPointerDown={(e) => onHeader(e) && props.grab?.down(e, box)} onDblClick={(e) => onHeader(e) && props.grab?.home()}>
          <Show when={props.title}>
            <span class="title">{props.title}</span>
          </Show>
          {props.head}
          <button class="x" aria-label={tl('Close')} data-tip="Close (Esc)" onClick={() => props.onClose()}>
            <Icon name="close" size={16} />
          </button>
        </header>
        {props.children}
      </div>
    </div>
  );
}

/** The search a picker opens on: the whole width of its header. */
export function SearchHead(props: { ref: (el: HTMLInputElement) => void; value: string; label: string; onInput(text: string): void }) {
  return (
    <label class="dlg-search">
      <Icon name="search" size={16} />
      <input ref={props.ref} class="q" value={props.value} placeholder={props.label} aria-label={props.label} spellcheck={false} autocomplete="off" onInput={(e) => props.onInput(e.currentTarget.value)} />
    </label>
  );
}
