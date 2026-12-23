/** Pieces the parts of the exit test share (./ExitTest, ./ExitTrends). */
import { type JSX, Show } from 'solid-js';
import { type Asked, loadExitTest } from '../lib/exit-test-store';
import { tl, tlf } from '../lib/i18n';
import { type Finding, signedPct } from '../lib/trade-analytics';
import { tradebook } from '../lib/tradebook-store';

/** Percentage points, signed. */
export const points = (v: number | null) => signedPct(v).replace('%', '');
export const say = (f: Finding) => tlf(f.text, ...f.values.map((v) => (typeof v === 'string' ? tl(v) : v)));

/** An answer still on its way, or not to be had. */
export function Waiting(props: { of: Asked<unknown>; words: string }) {
  return (
    <Show when={(props.of as { why?: string }).why} fallback={<div class="jr-empty" role="status">{props.words}</div>}>
      {(why) => (
        <div class="jr-trouble ta-trouble" role="alert">
          {tlf('This could not be worked out ({0}).', tl(why()))}{' '}
          <button class="jr-btn" onClick={() => void loadExitTest(tradebook(), true)}>
            {tl('Try again')}
          </button>
        </div>
      )}
    </Show>
  );
}

export function Head(props: { children: JSX.Element; tip: string; hide?: boolean | 'md' }) {
  return (
    <th scope="col" class={props.hide === 'md' ? 'ta-hide-md' : props.hide ? 'jr-hide-sm' : ''} data-tip={props.tip}>
      {props.children}
    </th>
  );
}
