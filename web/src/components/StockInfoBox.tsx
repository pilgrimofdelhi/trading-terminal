/**
 * A chart's info box, top right of a chart's price pane (panels/ChartPanel
 * works out its rows: lib/stock-info, lib/info-fields). Loaded with the first
 * stock chart that shows it, not with the page.
 */
import { createResource, For, Show } from 'solid-js';
import type { Health } from '../lib/holdings';
import { Icon } from '../lib/icons';
import { tl } from '../lib/i18n';
import { authHeaders } from '../lib/owner';
import { classLine, type Fact, shownFacts } from '../lib/stock-info';
import { volFact, volRowOf } from '../lib/vol-fact';
import { doc } from '../workspace/store';

export default function StockInfoBox(props: {
  /** None for an index or a coin: its rows alone, no header. */
  health: Health | undefined;
  rows: Fact[];
  /** The sector line turned on (left empty when off: it still holds the close button to the right). */
  sector: boolean;
  mtf: { on: boolean; text: string; tip: string } | null;
  at: string;
  style: Record<string, string>;
  onHide(): void;
}) {
  // The volatility forecast's row (lib/vol-fact), the server owner's: read here, so the page carries none of it,
  // and placed and switched as every row is (lib/info-fields).
  const [vol] = createResource(() => props.health?.market, (m) => volRowOf(m, authHeaders()));
  const rows = () => {
    const v = vol.latest;
    if (!v || v.market !== props.health?.market) return props.rows;
    // After ATR and Smoothness, its neighbours, where the box's own order is kept; a placed order sorts it anyway.
    const rows = [...props.rows];
    const at = rows.findLastIndex((r) => r.label === 'ATR' || r.label === 'Smoothness');
    rows.splice(at < 0 ? rows.length : at + 1, 0, volFact(v));
    return shownFacts(rows, doc.infoBox);
  };
  return (
    <div class="stock-info" classList={{ bare: !props.health }} data-at={props.at} style={props.style} onPointerDown={(e) => e.stopPropagation()}>
      <div class="si-head">
        <span class="si-class" data-tip={!props.sector ? undefined : props.health?.themes?.length ? `Themes: ${props.health.themes.join(', ')}` : 'Sector · industry'}>
          {props.sector && props.health ? classLine(props.health) || '—' : ''}
        </span>
        <Show when={props.mtf}>
          {(c) => (
            <span class="mtf-chip" classList={{ 'mtf-on': c().on, 'mtf-off': !c().on }} data-tip={c().tip}>
              {c().text}
            </span>
          )}
        </Show>
        <button class="iconbtn" aria-label={tl('Hide')} data-tip="Hide the box. Click “Info” in the chart’s header to bring it back." onClick={() => props.onHide()}>
          <Icon name="close" size={9} />
        </button>
      </div>
      <For each={rows()}>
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
