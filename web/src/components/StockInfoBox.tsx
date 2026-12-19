/**
 * An Indian stock's info box, top right of a chart's price pane (panels/ChartPanel
 * works out its rows: lib/stock-info, lib/info-fields). Loaded with the first
 * stock chart that shows it, not with the page.
 */
import { For, Show } from 'solid-js';
import type { Health } from '../lib/holdings';
import { Icon } from '../lib/icons';
import { tl } from '../lib/i18n';
import { classLine, type Fact } from '../lib/stock-info';

export default function StockInfoBox(props: {
  health: Health;
  rows: Fact[];
  /** The sector line turned on (left empty when off: it still holds the close button to the right). */
  sector: boolean;
  mtf: { on: boolean; text: string; tip: string } | null;
  style: Record<string, string>;
  onHide(): void;
}) {
  return (
    <div class="stock-info" style={props.style} onPointerDown={(e) => e.stopPropagation()}>
      <div class="si-head">
        <span class="si-class" data-tip={!props.sector ? undefined : (props.health.themes ?? []).length ? `Themes: ${(props.health.themes ?? []).join(', ')}` : 'Sector · industry'}>
          {props.sector ? classLine(props.health) || '—' : ''}
        </span>
        <Show when={props.mtf}>
          {(c) => (
            <span class="mtf-chip" classList={{ 'mtf-on': c().on, 'mtf-off': !c().on }} data-tip={c().tip}>
              {c().text}
            </span>
          )}
        </Show>
        <button class="iconbtn" aria-label={tl('Hide')} data-tip="Hide the box — “Info” in the chart’s header brings it back" onClick={() => props.onHide()}>
          <Icon name="close" size={9} />
        </button>
      </div>
      <For each={props.rows}>
        {(f) => (
          <div class="si-row" data-tip={f.tip}>
            <span>{tl(f.label)}</span>
            <b class={[f.tone, f.cls].filter(Boolean).join(' ')}>{f.value}</b>
          </div>
        )}
      </For>
    </div>
  );
}
