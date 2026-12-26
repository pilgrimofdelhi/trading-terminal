/** The price scale's own menu, on a right-click over it: reset, auto, upside down, which side, regular, logarithmic or percent. */
import { For } from 'solid-js';
import { tl } from '../lib/i18n';
import type { ChartPanelState } from '../workspace/model';
import { MenuGroup, MenuItem } from './Menu';

/** A price scale's modes: regular, logarithmic, or in percent from the first bar in view. */
export const SCALE_MODES = [
  { value: 'linear', label: 'Regular' },
  { value: 'log', label: 'Logarithmic' },
  { value: 'pct', label: 'Percent' },
] as const;
export type ScaleMode = (typeof SCALE_MODES)[number]['value'];
export const scaleMode = (p: ChartPanelState): ScaleMode => (p.pct ? 'pct' : p.log ? 'log' : 'linear');
export const scaleModePatch = (m: ScaleMode): Partial<ChartPanelState> => ({ log: m === 'log', pct: m === 'pct' || undefined });

export function ScaleMenu(props: { panel: ChartPanelState; auto: boolean; autoScale(): void; pick(patch: Partial<ChartPanelState>): void; settings(): void }) {
  return (
    <>
      <MenuGroup>
        <MenuItem icon="reset" label={tl('Reset price scale')} keys="Alt+R" pick={() => props.autoScale()} />
        <MenuItem icon="scales" label={tl('Auto')} note={props.auto ? undefined : tl('fits the bars')} on={props.auto} pick={() => !props.auto && props.autoScale()} />
        <MenuItem icon="sort" label={tl('Invert scale')} keys="Alt+I" on={!!props.panel.invert} pick={() => props.pick({ invert: !props.panel.invert })} />
        <MenuItem icon="daterange" label={props.panel.axisLeft ? tl('Move scale to right') : tl('Move scale to left')} pick={() => props.pick({ axisLeft: !props.panel.axisLeft || undefined })} />
      </MenuGroup>
      <MenuGroup title={tl('Mode')}>
        <For each={SCALE_MODES}>{(m) => <MenuItem one label={tl(m.label)} keys={m.value === 'log' ? 'Alt+L' : m.value === 'pct' ? 'Alt+P' : undefined} on={scaleMode(props.panel) === m.value} pick={() => props.pick(scaleModePatch(m.value))} />}</For>
      </MenuGroup>
      <MenuGroup>
        <MenuItem icon="settings" label={tl('Scale settings…')} pick={() => props.settings()} />
      </MenuGroup>
    </>
  );
}
