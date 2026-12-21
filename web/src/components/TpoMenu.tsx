/**
 * A TPO chart's quick settings, dropped from its header button (panels/ChartPanel):
 * the period, a preset, the block colouring and the levels most often turned on and
 * off, with the rest in TPO settings. Loaded the first time it is opened.
 */
import { For } from 'solid-js';
import { setOverlay } from '../app/ui';
import { tl } from '../lib/i18n';
import { NAKED_TIP, TPO_PRESET_TIPS, TPO_PRESETS, tpoPreset, tpoValue, withTpoPreset, withTpoValue } from '../lib/tpo-settings';
import type { ChartPanelState } from '../workspace/model';
import { patchPanel } from '../workspace/store';

export default function TpoMenu(props: {
  panel: ChartPanelState;
  /** The header button's left edge, and the chart's width to keep the menu inside. */
  left: number;
  width: number;
  /** The periods this chart's timeframe can split into, and the one in use. */
  splits: readonly { value: string; label: string }[];
  split: string | null;
  onSplit(value: string): void;
  onClose(): void;
}) {
  const tpoSet = (key: string, value: string) => patchPanel(props.panel.id, { tpoSettings: withTpoValue(props.panel.tpoSettings, key, value) });
  const tpoOn = (key: string) => tpoValue(props.panel.tpoSettings, key) === '1';
  return (
    <div class="menu" style={{ left: `${Math.max(0, Math.min(props.left - 170, props.width - 250))}px`, top: '25px', width: '240px' }} onPointerDown={(e) => e.stopPropagation()}>
      {/* How long a profile runs: the one picked is remembered for the next TPO chart. */}
      <div class="menu-head">{tl('Period')}</div>
      <div class="group tpo-periods">
        <For each={props.splits}>
          {(sp) => (
            <button classList={{ cur: props.split === sp.value }} onClick={() => props.onSplit(sp.value)}>
              {tl(sp.label)}
            </button>
          )}
        </For>
      </div>
      <hr />
      {/* A whole look in one click; "Custom" once anything is changed by hand. */}
      <div class="menu-head">
        {tl('Preset')}
        <span class="dim">{tl(tpoPreset(props.panel.tpoSettings) || 'Custom')}</span>
      </div>
      <div class="group tpo-periods">
        <For each={Object.keys(TPO_PRESETS)}>
          {(name) => (
            <button classList={{ cur: tpoPreset(props.panel.tpoSettings) === name }} data-tip={TPO_PRESET_TIPS[name]} onClick={() => patchPanel(props.panel.id, { tpoSettings: withTpoPreset(props.panel.tpoSettings, name) })}>
              {tl(name)}
            </button>
          )}
        </For>
      </div>
      <hr />
      {/* The options read most often, a click away; kept inside the panel. */}
      <For
        each={[
          { value: 'brightness', label: 'Brightness' },
          { value: 'solid', label: 'Solid colour' },
          { value: 'heatmap', label: 'Heat map' },
          { value: 'candle', label: 'Candle up/down' },
        ]}
      >
        {(mode) => (
          <button classList={{ cur: tpoValue(props.panel.tpoSettings, 'blockMode') === mode.value }} onClick={() => tpoSet('blockMode', mode.value)}>
            {tl(mode.label)}
          </button>
        )}
      </For>
      {/* Levels first, each with its own options indented under it and off while it is; then how the profile is drawn. */}
      <For
        each={[
          { head: 'Levels' },
          { key: 'poc', label: 'Point of control', tip: 'The price most brackets traded at' },
          { key: 'nakedPoc', label: 'Naked POC', tip: NAKED_TIP, of: 'poc' },
          { key: 'vaRays', label: 'Value area rays', tip: 'Lines at the value area high and low' },
          { key: 'singlePrints', label: 'Single prints', tip: 'Rows only one bracket traded, inside the profile: gaps price tends to come back and fill' },
          { key: 'spLabels', label: 'Single print labels', tip: 'Each run’s price range and rows beside it', of: 'singlePrints' },
          { key: 'tailLabels', label: 'Tails', tip: 'Two or more single prints at the very low (BT) or high (ST), named with their range' },
          { key: 'poor', label: 'Poor high low', tip: 'A high or low two brackets or more share, with no tail: unfinished business' },
          { key: 'ib', label: 'Initial balance', tip: 'The first hour’s range on 30-minute bars' },
          { key: 'ibTargets', label: 'IB targets', tip: '1.5× and 2× the range out from the high and the low', of: 'ib' },
          { head: 'Display' },
          { key: 'letters', label: 'Letters in blocks', tip: 'Each block’s bracket letter, once zoomed in far enough to read' },
          { key: 'highlight', label: 'Highlight start end', tip: 'The open’s block and the close’s block in their own colours' },
          { key: 'sessionHeader', label: 'Session header', tip: 'Each profile’s session or day written over it' },
          { key: 'stats', label: 'Header stats', tip: 'A few lines over each profile: its shape, range and rotation, and where it opened' },
          { key: 'statShape', label: 'Shape', tip: 'D, P, b or DD: where the brackets sit in the range', of: 'stats' },
          { key: 'statRange', label: 'Range and rotation', tip: 'The high to low, and the rotation factor: each bracket’s high and low against the one before, +1 up, −1 down', of: 'stats' },
          { key: 'statOpen', label: 'Open and 80% rule', tip: 'Where it opened against the last profile’s value area; the 80% rule once it is back inside for an hour, ✓ once at the far side', of: 'stats' },
          { key: 'dayType', label: 'Day type', tip: 'Each day’s type, from its initial balance and how far price went past it' },
          { key: 'vp', label: 'Volume profile', tip: 'Volume against time, beside each profile' },
        ]}
      >
        {(item) =>
          item.key === undefined ? (
            <>
              <hr />
              <div class="menu-head">{tl(item.head)}</div>
            </>
          ) : (
            <button classList={{ sub: !!item.of }} disabled={!!item.of && !tpoOn(item.of)} data-tip={item.tip} onClick={() => tpoSet(item.key, tpoOn(item.key) ? '0' : '1')}>
              {tl(item.label)}
              <span class={tpoOn(item.key) ? 'bull' : 'dim'}>{tl(tpoOn(item.key) ? 'on' : 'off')}</span>
            </button>
          )
        }
      </For>
      <hr />
      <button
        onClick={() => {
          props.onClose();
          setOverlay({ kind: 'tpoSettings', panelId: props.panel.id });
        }}
      >
        {tl('TPO settings…')}
      </button>
    </div>
  );
}
