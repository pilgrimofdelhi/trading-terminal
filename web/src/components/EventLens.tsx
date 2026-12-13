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
}

const NAME: Record<string, string> = { split: 'Split / bonus / rights', order: 'Order', results: 'Results', board: 'Board meeting', dividend: 'Dividend', bonus: 'Bonus / split announced' };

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
      <Show when={e().text}>
        <p class="ev-text">{e().text}</p>
      </Show>
      <Show when={e().link}>
        <p class="ev-more dim">{tl('The filing is in the Announcements panel.')}</p>
      </Show>
    </div>
  );
}
