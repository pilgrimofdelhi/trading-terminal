/**
 * The chart's own way into the watchlist: add the market it shows, or take it
 * out again, without going to the Watchlist panel; and its flag, beside it.
 */
import { Icon } from '../lib/icons';
import { toast } from '../lib/toasts';
import { addMarket, itemsOf, listOf, setList, watchPanels } from '../workspace/watch';
import { tl } from '../lib/i18n';
import { FlagMark } from './FlagMark';

export default function WatchlistStar(props: { market: string }) {
  const listed = () => watchPanels().some((p) => itemsOf(p).includes(props.market));
  const toggle = () => {
    const all = watchPanels();
    if (all.length === 0) {
      toast({ tone: 'warn', title: 'No watchlist open', body: 'Open a Watchlist panel first.' });
      return;
    }
    if (!listed()) {
      addMarket(all.find((p) => listOf(p)) ?? all[0]!, props.market);
      return;
    }
    // Out of every list on screen it is in; its flag and note stay the symbol's.
    for (const l of new Set(all.map(listOf))) if (l?.items.includes(props.market)) setList(l.id, l.items.filter((m) => m !== props.market));
  };
  return (
    <>
      <FlagMark market={props.market} />
      <button
        class="tb wl-toggle"
        classList={{ in: listed() }}
        aria-pressed={listed()}
        aria-label={listed() ? tl('In your watchlist') : tl('Add to your watchlist')}
        data-tip={listed() ? 'In your watchlist — click to remove it' : 'Add this market to your watchlist'}
        onClick={toggle}
      >
        <Icon name="star" size={13} fill={listed()} />
      </button>
    </>
  );
}
