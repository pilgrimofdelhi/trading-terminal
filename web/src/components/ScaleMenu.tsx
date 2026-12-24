/** The price scale's own menu, on a right-click over it: reset, auto, upside down, which side, regular, logarithmic or percent. */
import { For } from 'solid-js';
import { tl } from '../lib/i18n';
import type { ChartPanelState } from '../workspace/model';

/** A price scale's modes: regular, logarithmic, or in percent from the first bar in view. */
export const SCALE_MODES = [
  { value: 'linear', label: 'Regular' },
  { value: 'log', label: 'Logarithmic' },
  { value: 'pct', label: 'Percent' },
] as const;
export type ScaleMode = (typeof SCALE_MODES)[number]['value'];
export const scaleMode = (p: ChartPanelState): ScaleMode => (p.pct ? 'pct' : p.log ? 'log' : 'linear');
export const scaleModePatch = (m: ScaleMode): Partial<ChartPanelState> => ({ log: m === 'log', pct: m === 'pct' || undefined });

export default function ScaleMenu(props: { panel: ChartPanelState; auto: boolean; autoScale(): void; pick(patch: Partial<ChartPanelState>): void; settings(): void; close(): void }) {
  const pick = (patch: Partial<ChartPanelState>) => {
    props.pick(patch);
    props.close();
  };
  const fit = () => {
    if (!props.auto) props.autoScale();
    props.close();
  };
  return (
    <>
      <button
        onClick={() => {
          props.autoScale();
          props.close();
        }}
      >
        {tl('Reset price scale')}
        <span class="dim">Alt+R</span>
      </button>
      <hr />
      <button classList={{ cur: props.auto }} onClick={fit}>
        {tl('Auto')}
        <span class="dim">{props.auto ? '✓' : tl('fits the bars')}</span>
      </button>
      <button classList={{ cur: !!props.panel.invert }} onClick={() => pick({ invert: !props.panel.invert })}>
        {tl('Invert scale')}
        <span class="dim">{props.panel.invert ? '✓ ' : ''}Alt+I</span>
      </button>
      <hr />
      <button onClick={() => pick({ axisLeft: !props.panel.axisLeft || undefined })}>{props.panel.axisLeft ? tl('Move scale to right') : tl('Move scale to left')}</button>
      <hr />
      <For each={SCALE_MODES}>
        {(m) => (
          <button classList={{ cur: scaleMode(props.panel) === m.value }} onClick={() => pick(scaleModePatch(m.value))}>
            {tl(m.label)}
            <span class="dim">{scaleMode(props.panel) === m.value ? '✓' : ''}</span>
          </button>
        )}
      </For>
      <hr />
      <button
        onClick={() => {
          props.close();
          props.settings();
        }}
      >
        {tl('Scale settings…')}
      </button>
    </>
  );
}
