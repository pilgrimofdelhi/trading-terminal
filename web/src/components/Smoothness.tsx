/**
 * Smoothness in the lists (lib/smoothness): a row's cell, and the filter's
 * button with its menu, the same one choice in the Screener, Market Pulse and
 * Sectors, with how many stocks it hides.
 */
import { createSignal, Show } from 'solid-js';
import { Portal } from 'solid-js/web';
import { useDismiss } from '../lib/dismiss';
import { tl, tlf } from '../lib/i18n';
import { popMenu } from '../lib/pop-menu';
import { MenuItem } from './Menu';
import { filterOn, OFF, setSmoothFilter, smoothFilter, smoothTip, smoothTone, type Smoothness } from '../lib/smoothness';

/** `72`, an arrow after a stock that fell; a dash where there is no figure. */
export function SmoothCell(props: { of: Smoothness | null | undefined }) {
  return (
    <span class="num r" classList={{ bull: smoothTone(props.of) === 'up', bear: smoothTone(props.of) === 'down' }} data-tip={smoothTip(props.of)}>
      {props.of?.score ?? '–'}
      {props.of?.score != null && props.of.way === 'falling' ? '↓' : ''}
    </span>
  );
}

export function SmoothFilterButton(props: { hidden: number }) {
  const [at, setAt] = createSignal<{ right: number; top: number } | null>(null);
  useDismiss(
    () => at() !== null,
    () => setAt(null),
  );
  const on = () => filterOn(smoothFilter());
  return (
    <>
      <button
        class="tb sm-btn"
        classList={{ on: on() }}
        aria-haspopup="menu"
        aria-expanded={at() !== null}
        data-tip="Hide choppy stocks: keep only those rising smoothly on the daily chart (Smoothness)"
        onPointerDown={(e) => at() && e.stopPropagation()}
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          setAt(at() ? null : { right: Math.max(4, Math.min(innerWidth - r.right, innerWidth - 254)), top: r.bottom + 2 });
        }}
      >
        {on() ? tlf('{0} choppy hidden', props.hidden) : tl('Hide choppy')} ▾
      </button>
      <Show when={at()}>
        {(p) => (
          <Portal>
            <div class="menu sm-menu" ref={popMenu} role="menu" aria-label={tl('Smoothness')} style={{ position: 'fixed', right: `${p().right}px`, top: `${p().top}px` }} onPointerDown={(e) => e.stopPropagation()}>
              <MenuItem label={tl('Hide choppy stocks')} on={smoothFilter().hide} stay pick={() => setSmoothFilter({ hide: !smoothFilter().hide })} />
              <label class="dplot" data-tip="A stock without the figure is hidden too">
                <span class="dplot-name">{tl('Smoothness at least')}</span>
                <span class="spacer" />
                <input class="dinput sm-min" type="number" min="0" max="100" step="5" inputmode="numeric" placeholder={tl('any')} aria-label={tl('Smoothness at least')} value={smoothFilter().min ?? ''} onChange={(e) => setSmoothFilter({ min: e.currentTarget.value === '' ? null : Number(e.currentTarget.value) })} />
              </label>
              <p class="dnote">{tl('Either also hides stocks that are not rising. The same choice holds in the Screener, Market Pulse and Sectors.')}</p>
              <Show when={on()}>
                <MenuItem label={tl('Show every stock')} icon="reset" stay pick={() => setSmoothFilter(OFF)} />
              </Show>
            </div>
          </Portal>
        )}
      </Show>
    </>
  );
}
