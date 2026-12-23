/** The last day the tradebook has trades of, and once the market has closed since, how to bring the later ones in: Holdings' Realised and Analytics. */
import { createSignal, onCleanup, Show } from 'solid-js';
import { tl, tlf } from '../lib/i18n';
import { tradebookFacts, tradebookImporting } from '../lib/tradebook-store';
import { closedSince } from '../lib/tradebook-upto';
import { everyVisible } from '../lib/visible-poll';

export function TradebookUpTo(props: { onAdd(): void }) {
  const [now, setNow] = createSignal(Date.now());
  onCleanup(everyVisible(() => setNow(Date.now()), 60_000));
  const last = () => tradebookFacts().last;
  const day = () => new Date(`${last()}T00:00:00Z`).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' });
  return (
    <Show when={last()}>
      <div class="tb-upto">
        <b>{tlf('Tradebook up to {0}', day())}</b>
        <Show when={closedSince(last(), now())}>
          <span class="warn">{tl('Trades after that are not here. Download it again from Zerodha Console and use Add tradebook.')}</span>
          <button class="tb" disabled={tradebookImporting()} onClick={() => props.onAdd()}>
            {tl('Add tradebook')}
          </button>
        </Show>
      </div>
    </Show>
  );
}
