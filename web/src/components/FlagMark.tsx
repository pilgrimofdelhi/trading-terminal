/**
 * A symbol's flag, wherever the symbol shows outside a watchlist (the chart's
 * header, the screener's rows): a small round mark in its colour, the colour's
 * name and the symbol's note in its tip. A click picks another colour or none.
 * The flags are the workspace's, one per symbol (lib/watch-store). FlagMenu, the
 * colour picker, is also the one a watchlist row's flag slot opens.
 */
import { Icon } from '../lib/icons';
import { leaving } from '../lib/leave';
import { createSignal, For, onCleanup, Show } from 'solid-js';
import { useDismiss } from '../lib/dismiss';
import { tl } from '../lib/i18n';
import { FLAG_COLORS, FLAGS } from '../lib/watchlist';
import { flagName, flagOf, noteOf, setFlags } from '../workspace/watch-marks';

/** Where a picker opened from `el` goes: under it, inside the window. */
export const menuUnder = (el: Element): { x: number; y: number } => {
  const box = el.getBoundingClientRect();
  return { x: Math.max(4, Math.min(box.left, innerWidth - 200)), y: Math.min(box.bottom + 4, innerHeight - 240) };
};

/** The flag colours by name, the current one ticked; picking it again, or Unflag, takes the flag off. */
export function FlagMenu(props: { at: { x: number; y: number }; flag: string | undefined; onPick(color: string | null): void; /** Given the focus back when the menu goes. */ back?: HTMLElement }) {
  let first: HTMLButtonElement | undefined;
  let box!: HTMLDivElement;
  const back = props.back;
  // The focus goes into the menu, onto the current colour or the first, so the keys work it at once.
  const t = setTimeout(() => first?.focus({ preventScroll: true }));
  onCleanup(() => {
    clearTimeout(t);
    const a = document.activeElement;
    if (back?.isConnected && (!a || a === document.body || box.contains(a))) back.focus({ preventScroll: true });
  });
  return (
    <div
      ref={(el) => leaving((box = el), 90)}
      class="menu wl-fm-menu"
      role="menu"
      aria-label={tl('Flag')}
      style={{ position: 'fixed', left: `${props.at.x}px`, top: `${props.at.y}px` }}
      onPointerDown={(e) => e.stopPropagation()}
      onClick={(e) => e.stopPropagation()}
      onContextMenu={(e) => e.preventDefault()}
      onKeyDown={(e) => {
        if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
        e.preventDefault();
        e.stopPropagation();
        const items = [...e.currentTarget.querySelectorAll<HTMLElement>('button')];
        const i = items.indexOf(document.activeElement as HTMLElement);
        items[(i + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length]?.focus();
      }}
    >
      <For each={FLAGS}>
        {(c) => (
          <button
            ref={(el) => {
              if (props.flag === c || (!props.flag && c === FLAGS[0])) first = el;
            }}
            role="menuitemradio"
            aria-checked={props.flag === c}
            classList={{ cur: props.flag === c }}
            onClick={() => props.onPick(props.flag === c ? null : c)}
          >
            <span class="wl-fm-row">
              <i class="wl-dot" style={{ '--flag': FLAG_COLORS[c] }} />
              {flagName(c)}
            </span>
            <Show when={props.flag === c}>
              <Icon name="check" size={16} stroke={2.2} />
            </Show>
          </button>
        )}
      </For>
      <Show when={props.flag}>
        <hr />
        <button role="menuitem" onClick={() => props.onPick(null)}>
          {tl('Unflag')}
        </button>
      </Show>
    </div>
  );
}

export function FlagMark(props: { market: string; /** Shown only when flagged (or hovered, by CSS). */ quiet?: boolean }) {
  const [at, setAt] = createSignal<{ x: number; y: number } | null>(null);
  useDismiss(at, () => setAt(null));
  const flag = () => flagOf(props.market);
  const tip = () => [flag() ? `${tl('Flag')}: ${flagName(flag()!)}` : tl('Flag this symbol'), noteOf(props.market) ? `${tl('Note')}: ${noteOf(props.market)}` : ''].filter(Boolean).join(' · ');
  const pick = (c: string | null) => {
    setAt(null);
    setFlags([props.market], c);
  };
  let mark!: HTMLButtonElement;
  return (
    <>
      <button
        ref={mark}
        class="wl-fm"
        classList={{ on: !!flag(), quiet: props.quiet && !flag() }}
        style={{ '--flag': flag() ? FLAG_COLORS[flag()!] : undefined }}
        data-tip={tip()}
        aria-label={tip()}
        aria-haspopup="menu"
        onPointerDown={(e) => e.stopPropagation()}
        onClick={(e) => {
          e.stopPropagation();
          setAt(at() ? null : menuUnder(e.currentTarget));
        }}
      >
        <i />
      </button>
      <Show when={noteOf(props.market) && !props.quiet}>
        <span class="wl-fm-note" data-tip={noteOf(props.market)} aria-label={`${tl('Note')}: ${noteOf(props.market)}`}>
          ✎
        </span>
      </Show>
      <Show when={at()}>{(p) => <FlagMenu at={p()} flag={flag()} onPick={pick} back={mark} />}</Show>
    </>
  );
}
