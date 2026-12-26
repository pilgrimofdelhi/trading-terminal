/** What a chart says over a pattern the Signal panel shows on it, and over the journal's trades: what they are, kept as drawings or closed. */
import { Show } from 'solid-js';
import { setShownPattern, setShownTrades, type ShownPattern, type ShownTrades } from '../app/ui';
import { digitsFor } from '../lib/alerts';
import { formatPrice } from '../lib/format';
import { tl, tlf } from '../lib/i18n';
import { Icon } from '../lib/icons';

export default function ShownBars(props: { pattern: ShownPattern | null; trades: ShownTrades | null; keepPattern(p: ShownPattern): void; keepTrades(s: ShownTrades): void }) {
  return (
    <>
      <Show when={props.pattern}>
        {(p) => (
          <div class="pattern-bar" onPointerDown={(e) => e.stopPropagation()}>
            <span class={p().side === 'bear' ? 'bear' : 'bull'}>{p().side === 'bear' ? '▼' : '▲'} {tl('Three drives')}</span>
            <span class="dim">
              {p().stage === 'line' ? tl('at the line · not confirmed yet') : tlf('score {0}{1}', p().score, p().divergence ? ' · RSI divergence' : '')}
              {p().limit ? tlf(' · limit {0}', formatPrice(p().limit!.price, digitsFor(p().market, p().limit!.price))) : ''}
            </span>
            <button class="tb" data-tip="Save the line and the circles as drawings on this chart" onClick={() => props.keepPattern(p())}>
              {tl('Keep drawings')}
            </button>
            <button class="iconbtn" aria-label={tl('Close the pattern')} data-tip="Close — nothing is saved" onClick={() => setShownPattern(null)}>
              <Icon name="close" size={11} />
            </button>
          </div>
        )}
      </Show>
      <Show when={props.trades}>
        {(s) => (
          <div class="pattern-bar" onPointerDown={(e) => e.stopPropagation()}>
            <span>{tl(s().title)}</span>
            <span class={s().tone}>{s().summary}</span>
            <button class="tb" data-tip="Save them as drawings on this chart: pictures of these trades, not new ones" onClick={() => props.keepTrades(s())}>
              {tl('Save drawings')}
            </button>
            <button class="iconbtn" aria-label={tl('Close the trades')} data-tip="Close — nothing is saved" onClick={() => setShownTrades(null)}>
              <Icon name="close" size={11} />
            </button>
          </div>
        )}
      </Show>
    </>
  );
}
