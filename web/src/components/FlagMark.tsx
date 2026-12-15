/**
 * A symbol's flag, wherever the symbol shows outside a watchlist (the chart's
 * header, the screener's rows): a small mark in its colour, the colour's name
 * and the symbol's note in its tip. A click picks another colour or none. The
 * flags are the workspace's, one per symbol (lib/watch-store).
 */
import { createSignal, For, Show } from 'solid-js';
import { useDismiss } from '../lib/dismiss';
import { tl } from '../lib/i18n';
import { FLAG_COLORS, FLAGS } from '../lib/watchlist';
import { flagName, flagOf, noteOf, setFlags } from '../workspace/watch-marks';

export function FlagMark(props: { market: string; /** Shown only when flagged (or hovered, by CSS). */ quiet?: boolean }) {
  const [at, setAt] = createSignal<{ x: number; y: number } | null>(null);
  useDismiss(at, () => setAt(null));
  const flag = () => flagOf(props.market);
  const tip = () => [flag() ? `${tl('Flag')}: ${flagName(flag()!)}` : tl('Flag this symbol'), noteOf(props.market) ? `${tl('Note')}: ${noteOf(props.market)}` : ''].filter(Boolean).join(' · ');
  const pick = (c: string | null) => {
    setAt(null);
    setFlags([props.market], c);
  };
  return (
    <>
      <button
        class="wl-fm"
        classList={{ on: !!flag(), quiet: props.quiet && !flag() }}
        style={{ '--flag': flag() ? FLAG_COLORS[flag()!] : undefined }}
        data-tip={tip()}
        aria-label={tip()}
        aria-haspopup="menu"
        onPointerDown={(e) => e.stopPropagation()}
        onClick={(e) => {
          e.stopPropagation();
          const box = e.currentTarget.getBoundingClientRect();
          setAt(at() ? null : { x: Math.max(4, Math.min(box.left, innerWidth - 200)), y: Math.min(box.bottom + 4, innerHeight - 240) });
        }}
      >
        <i />
      </button>
      <Show when={noteOf(props.market) && !props.quiet}>
        <span class="wl-fm-note" data-tip={noteOf(props.market)} aria-label={`${tl('Note')}: ${noteOf(props.market)}`}>
          ✎
        </span>
      </Show>
      <Show when={at()}>
        {(p) => (
          <div class="menu wl-fm-menu" role="menu" style={{ position: 'fixed', left: `${p().x}px`, top: `${p().y}px` }} onPointerDown={(e) => e.stopPropagation()} onClick={(e) => e.stopPropagation()}>
            <For each={FLAGS}>
              {(c) => (
                <button role="menuitemradio" aria-checked={flag() === c} classList={{ cur: flag() === c }} onClick={() => pick(flag() === c ? null : c)}>
                  <span class="wl-fm-row">
                    <i class="wl-dot" style={{ '--flag': FLAG_COLORS[c] }} />
                    {flagName(c)}
                  </span>
                </button>
              )}
            </For>
            <Show when={flag()}>
              <hr />
              <button role="menuitem" onClick={() => pick(null)}>
                {tl('Unflag')}
              </button>
            </Show>
          </div>
        )}
      </Show>
    </>
  );
}
