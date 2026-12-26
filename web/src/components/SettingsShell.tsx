/** What every window with tabs down its side is made of: the tabs, the search over its settings, and going to one found. */
import { For, onMount, Show } from 'solid-js';
import './settings-look.css';
import { tl } from '../lib/i18n';
import { Icon, type IconName } from '../lib/icons';

export interface SideTab<T> {
  id: T;
  label: string;
  icon: IconName;
  /** How many it has, at its end. */
  n?: number;
  /** A heading over it: where a group of tabs begins. */
  head?: string;
}

/** The tabs down the side, along the top on a phone; the arrows, Home and End move along them. */
export function SideTabs<T extends string>(props: { label: string; items: readonly SideTab<T>[]; value: T; onChange(id: T): void; ref?: (el: HTMLElement) => void }) {
  let nav!: HTMLElement;
  onMount(() => nav.querySelector('.on')?.scrollIntoView({ block: 'nearest', inline: 'nearest' }));
  const onKeyDown = (e: KeyboardEvent) => {
    const step = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[e.key];
    const [n, i] = [props.items.length, props.items.findIndex((t) => t.id === props.value)];
    const to = step ? (i + step + n) % n : e.key === 'Home' ? 0 : e.key === 'End' ? n - 1 : null;
    if (to === null) return;
    e.preventDefault();
    e.stopPropagation();
    props.onChange(props.items[to]!.id);
    nav.querySelector<HTMLElement>('.on')?.focus();
  };
  return (
    <nav
      class="set-nav"
      role="tablist"
      aria-label={props.label}
      ref={(el) => {
        nav = el;
        props.ref?.(el);
      }}
      onKeyDown={onKeyDown}
    >
      <For each={props.items}>
        {(t) => (
          <>
            <Show when={t.head}>
              <div class="set-nav-head" role="presentation">{t.head}</div>
            </Show>
            <button role="tab" classList={{ on: props.value === t.id }} aria-selected={props.value === t.id} tabIndex={props.value === t.id ? 0 : -1} onClick={() => props.onChange(t.id)}>
              <Icon name={t.icon} size={18} />
              <span>{t.label}</span>
              <Show when={t.n !== undefined}>
                <span class="n">{t.n}</span>
              </Show>
            </button>
          </>
        )}
      </For>
    </nav>
  );
}

/** The search in the header: Enter goes to the first found, Escape empties it, then closes. */
export function FindSetting(props: { value: string; onInput(text: string): void; onEnter(): void; onClose(): void }) {
  return (
    <input
      class="box cs-find"
      type="search"
      placeholder={tl('Find a setting')}
      aria-label={tl('Find a setting')}
      value={props.value}
      onInput={(e) => props.onInput(e.currentTarget.value)}
      onKeyDown={(e) => {
        if (e.key === 'Tab') return;
        e.stopPropagation();
        if (e.key === 'Enter') {
          // Not given to what it goes to as well, which it would press; nor the Enter that ends a word being composed.
          if (e.isComposing) return;
          e.preventDefault();
          props.onEnter();
        }
        if (e.key === 'Escape') props.value ? props.onInput('') : props.onClose();
      }}
    />
  );
}

/** What it found, each with the tab it is on. */
export function FoundSettings<F extends { label: string }>(props: { found: readonly F[]; where(f: F): string; go(f: F): void }) {
  return (
    <Show when={props.found.length} fallback={<p class="cs-note dim">{tl('No setting by that name.')}</p>}>
      <ul class="cs-finds">
        <For each={props.found}>
          {(f) => (
            <li>
              <button onClick={() => props.go(f)}>
                {tl(f.label)} <span class="dim">{tl(props.where(f))}</span>
              </button>
            </li>
          )}
        </For>
      </ul>
    </Show>
  );
}

/** To a row, lit for a moment, its first box to type or choose in focused: never a button or a switch, which a held Enter would press. */
export function goToRow(el: HTMLElement, fallback?: HTMLElement | null): void {
  el.scrollIntoView({ block: 'start' });
  el.classList.add('cs-found');
  setTimeout(() => el.classList.remove('cs-found'), 1_400);
  (el.querySelector<HTMLElement>(':is(input, select):not(:disabled, [type=button], [type=submit])') ?? fallback)?.focus({ preventScroll: true });
}
