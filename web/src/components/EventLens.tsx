/**
 * The card over a chart's event mark: a corporate action read from the
 * stock's prices, or an announcement it filed, with its day and what it said.
 * Loaded the first time a mark is hovered.
 */
import { Show } from 'solid-js';
import { tl } from '../lib/i18n';

export interface StockEvent {
  at: number;
  kind: string;
  title: string;
  text: string;
  link: string | null;
  exchange?: string;
  /** Results only: the move from the close before to the close the day after, in percent. */
  reaction?: number;
}

const NAME: Record<string, string> = { split: 'Split / bonus / rights', order: 'Order', results: 'Results', board: 'Board meeting', dividend: 'Dividend', bonus: 'Bonus / split announced', deal: 'Bulk / block deal' };

export default function EventLens(props: { event: StockEvent; x: number; y: number; box: HTMLDivElement }) {
  const e = () => props.event;
  const day = () => new Date(e().at).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' });
  return (
    <div class="heat-lens fp-lens ev-lens" style={{ left: `${Math.min(props.x + 14, props.box.clientWidth - 276)}px`, top: `${Math.max(4, props.y - 120)}px` }}>
      <div class="heat-lens-head">
        <span class={`fl-tag ${e().kind === 'split' ? 'bonus' : e().kind}`}>{tl(NAME[e().kind] ?? e().kind)}</span>
        <span class="dim">
          {day()}
          {e().exchange ? ` · ${e().exchange}` : ''}
        </span>
      </div>
      <b class="ev-title">{e().title}</b>
      <Show when={e().reaction !== undefined}>
        <p class="ev-react">
          {tl('Price reaction')}{' '}
          <b classList={{ bull: e().reaction! > 0, bear: e().reaction! < 0 }}>
            {e().reaction! > 0 ? '+' : ''}
            {e().reaction!.toFixed(1)}%
          </b>{' '}
          <span class="dim">{tl('close before → day after')}</span>
        </p>
      </Show>
      <Show when={e().text}>
        <p class="ev-text">{e().text}</p>
      </Show>
      <Show when={e().link}>
        <p class="ev-more dim">{tl('The filing is in the Announcements panel.')}</p>
      </Show>
    </div>
  );
}
