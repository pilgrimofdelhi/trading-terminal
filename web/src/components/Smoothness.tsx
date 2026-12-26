/**
 * Smoothness in the lists (lib/smoothness): a row's cell, and the filter's
 * button with its menu, the same one choice in the Screener, Market Pulse and
 * Sectors, with how many stocks it hides.
 */
import { createSignal, Show } from 'solid-js';
import { Portal } from 'solid-js/web';
import { useDismiss } from '../lib/dismiss';
import { tl, tlf } from '../lib/i18n';
import { filterOn, OFF, setSmoothFilter, smoothFilter, smoothTip, smoothTone, type Smoothness } from '../lib/smoothness';

/** `78`, an arrow after a stock that fell; a dash where there is no figure. */
export function SmoothCell(props: { of: Smoothness | null | undefined; six?: boolean }) {
  const v = () => (props.six ? props.of?.six : props.of?.score);
  return (
    <span class="num r" classList={{ bull: !props.six && smoothTone(props.of) === 'up', bear: !props.six && smoothTone(props.of) === 'down' }} data-tip={smoothTip(props.of)}>
      {v() ?? '–'}
      {!props.six && v() != null && props.of?.way === 'falling' ? '↓' : ''}
    </span>
  );
}

export function SmoothFilterButton(props: { hidden: number; column?: boolean }) {
  const [at, setAt] = createSignal<{ right: number; top: number } | null>(null);
  useDismiss(
    () => at() !== null,
    () => setAt(null),
  );
  const on = () => filterOn(smoothFilter());
  const least = (key: 'min' | 'min6', label: string) => (
    <label class="dplot" data-tip="A stock without the figure is hidden too">
      <span class="dplot-name">{tl(label)}</span>
      <span class="spacer" />
      <input class="dinput sm-min" type="number" min="0" max="100" step="5" inputmode="numeric" placeholder={tl('any')} aria-label={tl(label)} value={smoothFilter()[key] ?? ''} onChange={(e) => setSmoothFilter({ [key]: e.currentTarget.value === '' ? null : Number(e.currentTarget.value) })} />
    </label>
  );
  return (
    <>
      <button
        class="tb sm-btn"
        classList={{ on: on() }}
        aria-haspopup="dialog"
        aria-expanded={at() !== null}
        data-tip="Hide choppy stocks: keep only those that rose smoothly over the last year (Smoothness)"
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
            <div class="menu sm-menu" role="dialog" aria-label={tl('Smoothness')} style={{ position: 'fixed', right: `${p().right}px`, top: `${p().top}px` }} onPointerDown={(e) => e.stopPropagation()}>
              <label class="dcheck">
                <input type="checkbox" checked={smoothFilter().hide} onChange={(e) => setSmoothFilter({ hide: e.currentTarget.checked })} />
                {tl('Hide choppy stocks')}
              </label>
              {least('min', 'Smoothness at least')}
              {least('min6', '6 months at least')}
              <Show when={props.column}>
                <label class="dcheck">
                  <input type="checkbox" checked={smoothFilter().six} onChange={(e) => setSmoothFilter({ six: e.currentTarget.checked })} />
                  {tl('6-month column')}
                </label>
              </Show>
              <p class="dnote">{tl('Any of these also hides stocks that are not rising. The same choice holds in the Screener, Market Pulse and Sectors.')}</p>
              <Show when={on()}>
                <button onClick={() => setSmoothFilter({ ...OFF, six: smoothFilter().six })}>{tl('Show every stock')}</button>
              </Show>
            </div>
          </Portal>
        )}
      </Show>
    </>
  );
}
