/** Whose figures a panel shows, at the right of its toolbar: `Live 11:42` with a dot, or a close's (lib/eod-note). */
import { createMemo, Show } from 'solid-js';
import { marketNote } from '../lib/eod-note';
import { market, type UsedFeed } from '../lib/live-market';
import './market-note.css';

export function MarketNote(props: {
  feed: UsedFeed<unknown>;
  exchange?: 'nse' | 'bse';
  /** Words before it: the day the figures are of. */
  lead?: string;
  /** Said before the tip, and after the note of a close. */
  tip?: string;
  after?: string;
}) {
  const note = createMemo(() => marketNote({ live: props.feed.live(), provisional: props.feed.provisional(), status: market.status(props.exchange ?? 'nse'), now: market.clock(), error: props.feed.error() }));
  return (
    <Show when={props.feed.value()}>
      <span class="mkt-note" classList={{ live: note().dot === 'on' }} data-tip={`${props.tip ? `${props.tip} ` : ''}${note().tip}`}>
        <Show when={props.lead}>{props.lead} · </Show>
        <Show when={note().dot}>{(d) => <i class="mkt-dot" classList={{ old: d() === 'old' }} aria-hidden="true" />}</Show>
        {note().text}
        <Show when={props.after && !props.feed.live()}> · {props.after}</Show>
      </span>
    </Show>
  );
}
