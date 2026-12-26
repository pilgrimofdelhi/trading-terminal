/**
 * The colour picker every colour in the app is chosen with (ColorField opens
 * it), laid out as TradingView's: the palette (a row of greys, a row of vivid
 * hues, then each hue from light to dark), a line, then "My colours", the
 * reader's saved ones with a + that adds one from the colour wheel or a hex,
 * the colour in use outlined, and an opacity where the setting keeps one.
 *
 * The saved colours are the workspace's (`doc.colours`, lib/saved-colours):
 * every picker shows the same, and they follow the reader to another browser.
 *
 * Keys: the arrows move through the swatches (one tab stop for them all),
 * Home and End to a row's ends, Enter or Space applies, Delete removes a saved
 * colour, Escape closes and hands the focus back to the swatch it opened from.
 */
import { leaving } from '../lib/leave';
import { createEffect, createSignal, For, onCleanup, onMount, Show } from 'solid-js';
import { tl, tlf } from '../lib/i18n';
import { addSavedColour, colourKey, removeSavedColour } from '../lib/saved-colours';
import { doc, setSavedColours } from '../workspace/store';
import { joinColor, splitColor } from './ColorField';

const COLS = 10;

/** The palette, ten hues wide: greys, the vivid hues, then each hue's shades, lightest first. */
export const PALETTE: readonly string[] = [
  '#ffffff', '#d1d4dc', '#b2b5be', '#9598a1', '#787b86', '#5d606b', '#434651', '#2a2e39', '#131722', '#000000',
  '#f23645', '#ff9800', '#ffeb3b', '#4caf50', '#089981', '#00bcd4', '#2962ff', '#673ab7', '#9c27b0', '#e91e63',
  '#fccbcd', '#ffe0b2', '#fff9c4', '#c8e6c9', '#ace5dc', '#b2ebf2', '#bbd9fb', '#d1c4e9', '#e1bee7', '#f8bbd0',
  '#faa1a4', '#ffcc80', '#fff59d', '#a5d6a7', '#70ccbd', '#80deea', '#90bff9', '#b39ddb', '#ce93d8', '#f48fb1',
  '#f77c80', '#ffb74d', '#fff176', '#81c784', '#42bda8', '#4dd0e1', '#5b9cf6', '#9575cd', '#ba68c8', '#f06292',
  '#f7525f', '#ffa726', '#ffee58', '#66bb6a', '#22ab94', '#26c6da', '#3179f5', '#7e57c2', '#ab47bc', '#ec407a',
  '#b22833', '#f57c00', '#fbc02d', '#388e3c', '#056656', '#0097a7', '#1848cc', '#512da8', '#7b1fa2', '#c2185b',
  '#801922', '#e65100', '#f57f17', '#1b5e20', '#00332a', '#006064', '#0c3299', '#311b92', '#4a148c', '#880e4f',
];

/** A colour saved to "My colours", first in the row. */
export function saveColour(colour: string): void {
  setSavedColours(addSavedColour(doc.colours ?? [], colour));
}

export function forgetColour(colour: string): void {
  setSavedColours(removeSavedColour(doc.colours ?? [], colour));
}

export interface ColorPopoverProps {
  anchor: HTMLElement;
  value: string;
  alpha: boolean;
  title: string;
  onChange(v: string): void;
  onClose(focusBack?: boolean): void;
}

export default function ColorPopover(props: ColorPopoverProps) {
  let box!: HTMLDivElement;
  let grid!: HTMLDivElement;
  let hexBox: HTMLInputElement | undefined;
  const parts = () => splitColor(props.value);
  const current = () => colourKey(parts().hex);
  const saved = () => doc.colours ?? [];
  const apply = (hex: string) => props.onChange(props.alpha ? joinColor(hex, parts().opacity) : hex);
  /** The swatch the arrows are on: the one Tab lands on. */
  const [at, setAt] = createSignal(Math.max(0, PALETTE.indexOf(current() ?? '')));
  const [adding, setAdding] = createSignal(false);
  const [draft, setDraft] = createSignal(parts().hex.toLowerCase());
  const [pos, setPos] = createSignal<{ left: number; top: number } | null>(null);

  const swatches = () => [...grid.querySelectorAll<HTMLButtonElement>('[data-i]')];
  const focusAt = (i: number) => {
    const all = swatches();
    const n = Math.max(0, Math.min(all.length - 1, i));
    setAt(n);
    all[n]?.focus();
  };

  // Placed by its swatch: under it where it fits, else over it, else as high
  // as the screen allows, and never off either side; again as it grows.
  const place = () => {
    const r = props.anchor.getBoundingClientRect();
    const vw = document.documentElement.clientWidth || innerWidth;
    const vh = innerHeight;
    const w = box.offsetWidth;
    const h = box.offsetHeight;
    const left = Math.max(4, Math.min(r.left, vw - w - 4));
    const top = r.bottom + 4 + h <= vh - 4 ? r.bottom + 4 : r.top - 4 - h >= 4 ? r.top - 4 - h : Math.max(4, vh - h - 4);
    setPos({ left, top });
  };
  const seen = new ResizeObserver(() => box.isConnected && place());
  addEventListener('resize', place);
  let gone = false;
  onCleanup(() => {
    gone = true;
    seen.disconnect();
    removeEventListener('resize', place);
  });
  // A lazy part is put on the page after it mounts: placed and focused on the next frame.
  onMount(() => requestAnimationFrame(opened));
  const opened = () => {
    if (gone) return;
    if (!box.isConnected) return void requestAnimationFrame(opened);
    place();
    seen.observe(box);
    // The colour in use takes the focus, so the arrows start from it; a click's open shows no ring.
    const i = PALETTE.indexOf(current() ?? '');
    const s = saved().indexOf(current() ?? '');
    focusAt(i >= 0 ? i : s >= 0 ? PALETTE.length + s : 0);
  };

  // Closed by a press anywhere outside it, heard on the way down: a dialog the
  // field sits in keeps its own presses from the chart, and the picker stayed
  // open over the dialog's buttons. Escape closes it and hands the focus back
  // to the swatch, so a second Escape reaches the dialog.
  createEffect(() => {
    const onDown = (e: PointerEvent) => {
      const t = e.target as Node;
      if (!box.contains(t) && !props.anchor.contains(t)) props.onClose();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      e.stopPropagation();
      e.preventDefault();
      props.onClose(true);
    };
    addEventListener('pointerdown', onDown, true);
    addEventListener('keydown', onKey, true);
    onCleanup(() => {
      removeEventListener('pointerdown', onDown, true);
      removeEventListener('keydown', onKey, true);
    });
  });

  const onGridKey = (e: KeyboardEvent) => {
    const all = swatches();
    const i = all.indexOf(document.activeElement as HTMLButtonElement);
    if (i < 0) return;
    const last = all.length - 1;
    const rowStart = i - (i % COLS);
    let next: number | null = null;
    if (e.key === 'ArrowRight') next = Math.min(last, i + 1);
    else if (e.key === 'ArrowLeft') next = Math.max(0, i - 1);
    else if (e.key === 'ArrowDown') next = rowStart + COLS <= last ? Math.min(last, i + COLS) : i;
    else if (e.key === 'ArrowUp') next = i - COLS >= 0 ? i - COLS : i;
    else if (e.key === 'Home') next = e.ctrlKey ? 0 : rowStart;
    else if (e.key === 'End') next = e.ctrlKey ? last : Math.min(last, rowStart + COLS - 1);
    else if ((e.key === 'Delete' || e.key === 'Backspace') && all[i]!.dataset.saved) {
      e.preventDefault();
      forgetColour(all[i]!.dataset.saved);
      queueMicrotask(() => focusAt(i));
      return;
    }
    if (next === null) return;
    e.preventDefault();
    focusAt(next);
  };

  const addDraft = () => {
    const k = colourKey(draft());
    if (!k) return hexBox?.focus();
    saveColour(k);
    apply(k);
    setAdding(false);
    queueMicrotask(() => focusAt(PALETTE.length));
  };
  const takeDraft = (raw: string) => {
    const k = colourKey(raw);
    if (!k) return;
    setDraft(k);
    apply(k);
  };

  // Its tooltip is its name too (lib/tooltip names a bare button by it).
  const said = (p: { colour: string; saved?: boolean }) => (p.saved ? tlf('{0} (saved). Right-click or press Delete to remove it.', p.colour) : p.colour);
  const Swatch = (p: { colour: string; index: number; saved?: boolean }) => (
    <button
      type="button"
      class="cp-sw"
      classList={{ cur: current() === p.colour }}
      style={{ '--c': p.colour }}
      data-i={p.index}
      data-saved={p.saved ? p.colour : undefined}
      tabIndex={at() === p.index ? 0 : -1}
      aria-label={said(p)}
      aria-current={current() === p.colour ? 'true' : undefined}
      aria-keyshortcuts={p.saved ? 'Delete' : undefined}
      data-tip={said(p)}
      onFocus={() => setAt(p.index)}
      onClick={() => apply(p.colour)}
      onContextMenu={(e) => {
        if (!p.saved) return;
        e.preventDefault();
        forgetColour(p.colour);
      }}
    />
  );

  return (
    <div
      ref={(el) => leaving((box = el), 90)}
      class="cpop"
      role="dialog"
      aria-label={props.title}
      style={pos() ? { left: `${pos()!.left}px`, top: `${pos()!.top}px` } : { visibility: 'hidden', left: '0px', top: '0px' }}
      onPointerDown={(e) => e.stopPropagation()}
      // Its keys are its own: an arrow is not the chart's timeframe, nor Delete its drawing's.
      onKeyDown={(e) => e.stopPropagation()}
      onFocusOut={(e) => {
        const to = e.relatedTarget as Node | null;
        if (to && !box.contains(to) && !props.anchor.contains(to)) props.onClose();
      }}
    >
      <div ref={grid} class="cp-grid" role="group" aria-label={tl('Colours')} onKeyDown={onGridKey}>
        <div class="cp-palette">
          <For each={PALETTE}>{(c, i) => <Swatch colour={c} index={i()} />}</For>
        </div>
        <div class="cp-rule" />
        <div class="cp-cap" id="cp-mine">
          {tl('My colours')}
        </div>
        <div class="cp-mine" role="group" aria-labelledby="cp-mine">
          <For each={saved()}>
            {(c, i) => (
              <span class="cp-saved">
                <Swatch colour={c} index={PALETTE.length + i()} saved />
                <button type="button" class="cp-x" tabIndex={-1} aria-label={tlf('Remove {0}', c)} data-tip={tlf('Remove {0}', c)} onClick={() => forgetColour(c)}>
                  ×
                </button>
              </span>
            )}
          </For>
          <button
            type="button"
            class="cp-sw cp-add"
            classList={{ on: adding() }}
            data-i={PALETTE.length + saved().length}
            tabIndex={at() === PALETTE.length + saved().length ? 0 : -1}
            aria-label={tl('Add a colour to My colours')}
            aria-expanded={adding()}
            data-tip={tl('Add a colour')}
            onFocus={() => setAt(PALETTE.length + saved().length)}
            onClick={() => {
              setDraft(parts().hex.toLowerCase());
              setAdding(!adding());
              if (adding()) queueMicrotask(() => hexBox?.select());
            }}
          >
            +
          </button>
        </div>
      </div>
      <Show when={adding()}>
        <div class="cp-new">
          <input type="color" aria-label={tl('Colour wheel')} value={draft()} onInput={(e) => takeDraft(e.currentTarget.value)} />
          <input
            ref={hexBox}
            class="cp-hex num"
            aria-label={tl('Hex colour')}
            maxLength={7}
            spellcheck={false}
            value={draft()}
            // Six digits as they are typed; three, or a slip, once left.
            onInput={(e) => /^#?[0-9a-f]{6}$/i.test(e.currentTarget.value.trim()) && takeDraft(e.currentTarget.value)}
            onChange={(e) => {
              takeDraft(e.currentTarget.value);
              e.currentTarget.value = draft();
            }}
            onKeyDown={(e) => {
              if (e.key !== 'Enter') return;
              e.preventDefault();
              takeDraft(e.currentTarget.value);
              addDraft();
            }}
          />
          <button type="button" class="cp-save" disabled={!colourKey(draft())} onClick={addDraft}>
            {tl('Add')}
          </button>
        </div>
      </Show>
      <Show when={props.alpha}>
        <div class="cp-opacity">
          <label for="cp-alpha">{tl('Opacity')}</label>
          <input id="cp-alpha" type="range" min="0" max="100" value={parts().opacity} onInput={(e) => props.onChange(joinColor(parts().hex, Number(e.currentTarget.value)))} />
          <span class="cp-pct">
            <input
              class="num"
              type="number"
              min="0"
              max="100"
              aria-label={tl('Opacity, per cent')}
              value={parts().opacity}
              onChange={(e) => {
                const v = Math.round(Number(e.currentTarget.value));
                if (!Number.isFinite(v)) return void (e.currentTarget.value = String(parts().opacity));
                props.onChange(joinColor(parts().hex, Math.max(0, Math.min(100, v))));
              }}
            />
            %
          </span>
        </div>
      </Show>
    </div>
  );
}
