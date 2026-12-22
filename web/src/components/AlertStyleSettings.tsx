/**
 * How an alert's line is drawn: its colour and opacity, thickness and dash,
 * as a drawing's are set. The chart shows each change as it is made; Ok, or a
 * click anywhere else, keeps it, and Cancel or Escape puts the line back.
 */
import { createSignal, For, onMount, untrack } from 'solid-js';
import { Portal } from 'solid-js/web';
import type { AlertStyle } from '../lib/api';
import { ColorField } from './ColorField';
import { SettingRow } from './controls';
import { byChart, floatWindow } from '../lib/float-window';
import { tl } from '../lib/i18n';

/** The line every alert has until given another: the theme's alert green, dashed, a pixel wide. */
const DEFAULT = { color: '#22ab94', dash: 'dashed', width: 1 } as const;
const WIDTHS = [1, 1.5, 2, 3, 4];

/** `onApply` keeps the style and `onCancel` puts the line back; either closes it. */
export function AlertStyleSettings(props: { anchor: HTMLElement; title: string; style: AlertStyle | undefined; onPreview(style: AlertStyle): void; onApply(style: AlertStyle): void; onCancel(): void }) {
  const [style, setStyle] = createSignal<AlertStyle>({ ...props.style });
  const set = (next: AlertStyle) => {
    setStyle(next);
    props.onPreview(next);
  };
  let panel!: HTMLDivElement;
  onMount(() => queueMicrotask(() => panel.focus()));

  const ok = () => props.onApply(style());
  const changed = () => (['color', 'dash', 'width'] as const).some((k) => style()[k] !== props.style?.[k]);
  // A press outside is done with it: what was changed is kept, and with nothing changed there is nothing to save.
  const win = floatWindow({ width: 340, start: untrack(() => byChart(props.anchor, 340)), box: () => panel, keep: () => (changed() ? ok() : props.onCancel()) });

  return (
    <Portal>
    <div
      ref={panel}
      class="dsettings al-style"
      tabIndex={-1}
      style={win.style()}
      onPointerDown={(e) => e.stopPropagation()}
      onWheel={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === 'Escape') props.onCancel();
        else if (e.key === 'Enter') ok();
      }}
    >
      <header onPointerDown={win.drag}>
        <span class="title">{tl('Alert line')}</span>
        <span class="spacer" />
        <button class="x" data-tip="Cancel (esc)" onClick={() => props.onCancel()}>
          ✕
        </button>
      </header>
      <div class="dbody">
        <p class="dnote">{tl(props.title)}</p>
        <SettingRow label="Colour">
          <ColorField value={style().color ?? DEFAULT.color} title={tl('Colour and opacity')} onChange={(color) => set({ ...style(), color })} />
        </SettingRow>
        <SettingRow label="Line">
          <select class="dinput narrow" data-tip="Thickness" value={String(style().width ?? DEFAULT.width)} onChange={(e) => set({ ...style(), width: Number(e.currentTarget.value) })}>
            <For each={WIDTHS}>{(w) => <option value={w}>{w}{tl('px')}</option>}</For>
          </select>
          <select class="dinput narrow" data-tip="Line style" value={style().dash ?? DEFAULT.dash} onChange={(e) => set({ ...style(), dash: e.currentTarget.value as AlertStyle['dash'] })}>
            <option value="solid">───</option>
            <option value="dashed">- - -</option>
            <option value="dotted">·····</option>
          </select>
        </SettingRow>
      </div>
      <footer>
        <button class="dbtn" data-tip="The chart's own: green, dashed, a pixel" onClick={() => set({})}>
          {tl('Defaults')}
        </button>
        <span class="spacer" />
        <button class="dbtn" onClick={() => props.onCancel()}>
          {tl('Cancel')}
        </button>
        <button class="dbtn primary" onClick={ok}>
          {tl('Ok')}
        </button>
      </footer>
    </div>
    </Portal>
  );
}
