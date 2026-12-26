/** A footprint chart's options in its toolbar, or in the menu they fold into: how a level reads, what it counts in, and the rows' size. */
import { For, onMount } from 'solid-js';
import { tl, tlf } from '../lib/i18n';
import { type ChartPanelState, FOOTPRINT_EXTRAS, FOOTPRINT_MODES } from '../workspace/model';
import { patchPanel } from '../workspace/store';

/** `tick`: what one tick of the market's price is. `onReady`: they are on the page, for the toolbar to fit them. */
export default function FootprintOptions(props: { panel: ChartPanelState; tick: number; onReady(): void }) {
  onMount(() => props.onReady());
  return (
    <>
      <select
        class="tb"
        value={props.panel.footprintMode}
        data-tip="How a level reads: the two sides apart, their difference, or everything that traded there"
        onChange={(e) => patchPanel(props.panel.id, { footprintMode: e.currentTarget.value })}
      >
        <For each={FOOTPRINT_MODES}>
          {(m) => (
            <option value={m.value} selected={props.panel.footprintMode === m.value}>
              {tl(m.label)}
            </option>
          )}
        </For>
      </select>
      <select
        class="tb"
        value={props.panel.footprintUnit}
        data-tip="Counted in coins, or in dollars at the price each level traded at"
        onChange={(e) => patchPanel(props.panel.id, { footprintUnit: e.currentTarget.value })}
      >
        <option value="coins" selected={props.panel.footprintUnit !== 'usd'}>
          {tl('Coins')}
        </option>
        <option value="usd" selected={props.panel.footprintUnit === 'usd'}>
          USD
        </option>
      </select>
      <For each={FOOTPRINT_EXTRAS}>
        {(extra) => (
          <button class="tb" classList={{ on: props.panel[extra.key] }} data-tip={extra.tip} onClick={() => patchPanel(props.panel.id, { [extra.key]: !props.panel[extra.key] })}>
            {tl(extra.label)}
          </button>
        )}
      </For>
      <input
        class="box num"
        style={{ width: '58px' }}
        data-tip={tlf('Ticks a row covers — empty fits the rows to the zoom, so every row carries its number. One tick is {0}', props.tick)}
        value={props.panel.footprintTicks || ''}
        placeholder={tl('auto')}
        onChange={(e) => {
          const ticks = Number(e.currentTarget.value);
          patchPanel(props.panel.id, { footprintTicks: Number.isFinite(ticks) && ticks >= 0 ? Math.min(1_000, Math.round(ticks)) : 0 });
        }}
      />
    </>
  );
}
