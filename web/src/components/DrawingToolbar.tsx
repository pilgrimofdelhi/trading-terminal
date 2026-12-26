/** The strip beside a drawing while it is selected: its colour and width
 *  at hand, its saved styles, its lock, its settings, and delete. A locked one
 *  keeps only the lock and delete: it is not moved or edited until unlocked. */
import { popMenu } from '../lib/pop-menu';
import { createSignal, For, onCleanup, onMount, Show } from 'solid-js';
import { useDismiss } from '../lib/dismiss';
import { StyleMenu } from './StyleMenu';
import type { Drawing } from '../lib/api';
import { KIND_NAMES } from '../lib/drawing-options';
import { defaultStyle, NOTE_KINDS, type Style } from '../lib/drawing-style';
import { Icon } from '../lib/icons';
import { ColorField } from './ColorField';
import { tl } from '../lib/i18n';

/** Clear of the drawing, and of the chart's edges. */
const GAP = 12;
const EDGE = 6;

export function DrawingToolbar(props: { drawing: Drawing; near: number[]; onRestyle(patch: Style): void; onType(): void; onSettings(): void; onDelete(): void }) {
  const d = () => props.drawing;
  const locked = () => d().style.locked === true;
  const [styles, setStyles] = createSignal(false);
  useDismiss(styles, () => setStyles(false));
  let strip!: HTMLDivElement;
  const [size, setSize] = createSignal([0, 0]);
  onMount(() => {
    const seen = new ResizeObserver(() => setSize([strip.offsetWidth, strip.offsetHeight]));
    seen.observe(strip);
    onCleanup(() => seen.disconnect());
  });
  /** Over the drawing, or under it where there is no room; at the chart's top for one out of sight or as wide as the chart. */
  const at = () => {
    const [x, y, w, h] = props.near;
    const [sw = 0, sh = 0] = size();
    const { clientWidth: cw = 0, clientHeight: ch = 0 } = strip?.offsetParent ?? {};
    if (x === undefined || !sw || !cw || w! > cw * 0.7) return undefined;
    const over = y! - sh - GAP;
    const top = over >= EDGE ? over : Math.min(y! + h! + GAP, ch - sh - 30);
    return { left: `${Math.max(EDGE, Math.min(x + w! / 2 - sw / 2, cw - sw - EDGE))}px`, top: `${top}px`, transform: 'none' };
  };
  return (
    <div class="dtoolbar" ref={strip} style={at()} onPointerDown={(e) => e.stopPropagation()} onDblClick={(e) => e.stopPropagation()} onContextMenu={(e) => e.stopPropagation()}>
      <span class="name">{tl(KIND_NAMES[String(d().style.tool)] ?? KIND_NAMES[d().kind] ?? d().kind)}</span>
      <Show when={!locked() && !['long', 'short', 'text', 'measure'].includes(d().kind)}>
        <ColorField value={String(d().style.color ?? defaultStyle(d().kind).color ?? '#2962ff')} onChange={(v) => props.onRestyle({ color: v })} title={tl('Line colour')} />
        {/* An arrow marker is as thick as it is long. */}
        <Show when={d().kind === 'marker' && d().label}>
          <ColorField value={String(d().style.textColor ?? '#ffffff')} onChange={(v) => props.onRestyle({ textColor: v })} title={tl('Text colour')} />
        </Show>
        <Show when={d().kind !== 'marker'}>
          <select class="dinput narrow" data-tip="Thickness" value={String(d().style.width ?? defaultStyle(d().kind).width ?? 1.5)} onChange={(e) => props.onRestyle({ width: Number(e.currentTarget.value) })}>
          <For each={[1, 1.5, 2, 3, 4, 6, 8]}>{(w) => <option value={w}>{w}{tl('px')}</option>}</For>
        </select>
        </Show>
      </Show>
      <Show when={!locked() && d().id >= 0}>
        <span class="dstyles">
          <button classList={{ on: styles() }} data-tip="Saved styles — apply one, or save this look" aria-expanded={styles()} onClick={() => setStyles((v) => !v)}>
            <Icon name="droplet" size={13} />
          </button>
          <Show when={styles()}>
            <div class="menu" ref={popMenu} role="group" aria-label={tl('Saved styles')} onPointerDown={(e) => e.stopPropagation()}>
              <StyleMenu kind={d().kind} style={d().style} onApply={(s) => props.onRestyle(s)} onDone={() => setStyles(false)} />
            </div>
          </Show>
        </span>
      </Show>
      <Show when={d().id >= 0}>
        <button class="lock" classList={{ on: locked() }} aria-pressed={locked()} aria-label={tl(locked() ? 'Unlock' : 'Lock')} data-tip={locked() ? 'Unlock' : 'Lock'} onClick={() => props.onRestyle({ locked: !locked() })}>
          <Icon name={locked() ? 'lock' : 'unlock'} size={13} />
        </button>
      </Show>
      <Show when={NOTE_KINDS.has(d().kind)}>
        <button data-tip="Edit the text on the chart (Enter)" disabled={d().id < 0 || locked()} onClick={() => props.onType()}>
          <Icon name="pencil" size={13} />
        </button>
      </Show>
      <button data-tip="Settings (double-click the drawing)" disabled={d().id < 0 || locked()} onClick={() => props.onSettings()}>
        <Icon name="settings" size={13} />
      </button>
      <button class="del" data-tip="Delete (Delete)" onClick={() => props.onDelete()}>
        <Icon name="trash" size={13} />
      </button>
    </div>
  );
}
