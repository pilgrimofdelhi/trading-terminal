/**
 * The one menu: rows of an icon, their words and, at the far end, a note, a tag
 * or the keys that do the same; a thing that is on or off has a tick. It opens
 * at the pointer and turns to the other side of it by the screen's edge; the
 * arrows, Home, End and Enter work it, Escape and a press outside close it, and
 * any other key closes it and is the page's again. Its look is `.menu` in styles.css.
 */
import { stepRows } from '../lib/pop-menu';
import { createContext, createSignal, For, onCleanup, onMount, Show, useContext, type JSX } from 'solid-js';
import { Portal } from 'solid-js/web';
import { useDismiss } from '../lib/dismiss';
import { Icon, type IconName } from '../lib/icons';
import { leaving, returning } from '../lib/leave';

const Closing = createContext<() => void>(() => {});
const MARGIN = 6;
/** Keys as the rows write them. */
const NAMES: Record<string, string> = { Delete: 'Del', Backspace: 'Del', Insert: 'Ins' };

/** Open at a point of the window, over everything. */
export function Menu(props: { x: number; y: number; label: string; class?: string; onClose(): void; children: JSX.Element }) {
  let box!: HTMLDivElement;
  const [at, setAt] = createSignal({ x: props.x, y: props.y });
  returning(() => box);
  useDismiss(() => true, () => props.onClose());
  onMount(() => {
    const place = (first: boolean) => {
      const [w, h] = [box.offsetWidth, box.offsetHeight];
      // The other side of the pointer where this one has no room; grown since (a row unfolded), only moved up.
      const fit = (from: number, size: number, room: number) => Math.max(MARGIN, first && from + size > room - MARGIN && from - size >= MARGIN ? from - size : Math.min(from, room - MARGIN - size));
      setAt((p) => ({ x: fit(p.x, w, innerWidth), y: fit(p.y, h, innerHeight) }));
    };
    place(true);
    const grown = new ResizeObserver(() => place(false));
    grown.observe(box);
    onCleanup(() => grown.disconnect());
    box.focus({ preventScroll: true });
  });
  const onKeyDown = (e: KeyboardEvent) => {
    if (stepRows(e, box, '[role^=menuitem]:not(:disabled)')) return;
    // A row's own key does that row: `N`, `Del`. One with Alt or Ctrl closes the menu and is the page's.
    const own = !e.ctrlKey && !e.metaKey && !e.altKey && box.querySelector<HTMLElement>(`[aria-keyshortcuts="${CSS.escape(NAMES[e.key] ?? e.key.toUpperCase())}"]:not(:disabled)`);
    if (own) {
      e.preventDefault();
      e.stopPropagation();
      return e.repeat ? undefined : own.click();
    }
    // Enter and Space are the row's own click.
    if (e.key === 'Enter' || e.key === ' ') return e.stopPropagation();
    if (e.key !== 'Tab') {
      if (!/^(Shift|Control|Alt|Meta)$/.test(e.key)) props.onClose();
      return;
    }
    props.onClose();
    e.preventDefault();
    e.stopPropagation();
  };
  return (
    <Portal>
      <div
        ref={(el) => {
          box = el;
          leaving(el, 90);
        }}
        class={`menu at-point ${props.class ?? ''}`}
        role="menu"
        aria-label={props.label}
        tabIndex={-1}
        style={{ left: `${at().x}px`, top: `${at().y}px` }}
        onPointerDown={(e) => e.stopPropagation()}
        onContextMenu={(e) => (e.preventDefault(), e.stopPropagation())}
        onKeyDown={onKeyDown}
        // One row lit, the pointer's or the keys'.
        onPointerOver={(e) => (e.target as Element).closest<HTMLElement>('[role^=menuitem]')?.focus({ preventScroll: true })}
      >
        <Closing.Provider value={() => props.onClose()}>{props.children}</Closing.Provider>
      </div>
    </Portal>
  );
}

export interface MenuRow {
  label: string;
  icon?: IconName;
  /** A tone for its icon: up's or down's. */
  tone?: 'bull' | 'bear';
  /** The keys that do the same: `Alt+R`. */
  keys?: string;
  /** A word on what it does, quiet; a tag, boxed; a figure. */
  note?: string;
  tag?: string;
  value?: string;
  /** On or off, with a tick; `one` when it is one choice of several. */
  on?: boolean;
  one?: boolean;
  /** Unfolds rows under it, and whether they show: a click leaves the menu open. */
  open?: boolean;
  /** A click leaves the menu open: a list of things to turn on and off. */
  stay?: boolean;
  /** Any mark of its own, where an icon would be. */
  mark?: JSX.Element;
  /** One of those rows. */
  sub?: boolean;
  danger?: boolean;
  disabled?: boolean;
  tip?: string;
  pick(): void;
}

export function MenuItem(props: MenuRow) {
  const close = useContext(Closing);
  return (
    <button
      role={props.on === undefined ? 'menuitem' : props.one ? 'menuitemradio' : 'menuitemcheckbox'}
      aria-checked={props.on}
      aria-expanded={props.open}
      aria-keyshortcuts={props.keys}
      tabIndex={-1}
      disabled={props.disabled}
      class="mrow"
      classList={{ sub: props.sub, del: props.danger }}
      data-tip={props.tip}
      onClick={() => {
        const stay = props.stay || props.open !== undefined;
        props.pick();
        if (!stay) close();
      }}
    >
      <span class={`mi ${props.tone ?? ''}`}>{props.mark ?? (props.icon && <Icon name={props.icon} size={16} />)}</span>
      <span class="ml">{props.label}</span>
      <Show when={props.note}>
        <span class="dim">{props.note}</span>
      </Show>
      <Show when={props.value}>
        <span class="num">{props.value}</span>
      </Show>
      <Show when={props.tag}>
        <span class="mtag">{props.tag}</span>
      </Show>
      {/* Before the keys, which stay in their column whether it is on or not. */}
      <Show when={props.on}>
        <span class="mtick">
          <Icon name="check" size={16} stroke={2.2} />
        </span>
      </Show>
      <Show when={props.keys}>
        <span class="mkeys">
          <For each={props.keys!.split('+')}>{(k) => <kbd>{k}</kbd>}</For>
        </span>
      </Show>
      <Show when={props.open !== undefined}>
        <span class="mtick" classList={{ shut: !props.open }}>
          <Icon name="chevron" size={14} />
        </span>
      </Show>
    </button>
  );
}

/** Rows that belong together, a hairline from the ones before, under a quiet heading where they need one. */
export function MenuGroup(props: { title?: string; children: JSX.Element }) {
  return (
    <div class="mgroup" role="group" aria-label={props.title}>
      <Show when={props.title}>
        <div class="menu-head" aria-hidden="true">{props.title}</div>
      </Show>
      {props.children}
    </div>
  );
}
