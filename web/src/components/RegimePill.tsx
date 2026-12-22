/**
 * The market regime as a pill ("Market: Uptrend 78%"), in the theme's up,
 * neutral or down colours; a click opens the Market Regime panel (or shows it
 * where it already is). The owner's alone: for anyone else it is not there.
 * Its own chunk, loaded by the Market Breadth panel's header.
 */
import { Show } from 'solid-js';
import { openSection } from '../app/TopSections';
import { NAME, pctText, pillText, TONE } from '../lib/regime';
import { useFeed } from '../lib/live-market';
import { regimeFeed } from '../lib/market-feeds';
import './regime-pill.css';

export default function RegimePill() {
  const feed = useFeed(regimeFeed);
  const today = () => feed.value()?.today ?? null;
  return (
    <Show when={today()}>
      {(t) => (
        <button
          class={`rg-pill rg-${TONE[t().state]}`}
          data-tip={`Market regime: ${NAME[t().state]} is ${pctText(t().probs[t().state])} likely ${feed.live()?.open ? 'on today’s prices so far' : 'today'}, from NIFTY 50 and how many stocks are rising. Market score ${t().score}/100. Click for what it means.`}
          aria-label={`${pillText(t())}. Open the Market Regime panel`}
          onClick={() => openSection('regime')}
        >
          <i class="rg-dot" aria-hidden="true" />
          {pillText(t())}
        </button>
      )}
    </Show>
  );
}
