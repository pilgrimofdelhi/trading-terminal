/**
 * The market regime beside the Trade Plan's risk: with "Scale risk by market
 * regime" on, "Regime: Choppy → size × 0.6" and what a trade's risk becomes;
 * off, what it would do and the switch to turn it on. Nothing for anyone but
 * the owner, nor before the regime is built.
 */
import { createResource, Show } from 'solid-js';
import { openSection } from '../app/TopSections';
import { multText, NAME, regimeReport, scaleOn, setScaleOn, sizeText, TONE } from '../lib/regime';
import './regime-pill.css';

const rs = (v: number) => `₹${Math.round(v).toLocaleString('en-IN')}`;

export function RegimeSize(props: { riskRs?: number | null }) {
  const [got] = createResource(() => regimeReport());
  const today = () => {
    const g = got();
    return g?.kind === 'ok' ? g.report.today : null;
  };
  return (
    <Show when={today()}>
      {(t) => (
        <div class={`rg-size rg-${TONE[t().state]}`} classList={{ on: scaleOn() }}>
          <button class="rg-size-name" data-tip="Open the Market Regime panel" onClick={() => openSection('regime')}>
            <i class="rg-dot" aria-hidden="true" />
            <Show when={scaleOn()} fallback={<>Market regime: {NAME[t().state]}</>}>
              {sizeText(t())}
            </Show>
          </button>
          <span class="rg-size-what">
            <Show when={scaleOn()} fallback={<>Not scaling: it would size trades {multText(t().multiplier)}.</>}>
              <Show when={props.riskRs && props.riskRs > 0} fallback={<>Tickets you confirm and Size by risk are sized {multText(t().multiplier)}.</>}>
                Risk per trade {rs(props.riskRs!)} → {rs(props.riskRs! * t().multiplier)}.
              </Show>
            </Show>
          </span>
          <label class="rg-size-switch" data-tip="Scale risk by market regime: smaller trades when the market is choppy or falling. Applies to tickets you confirm and Size by risk, not to Auto mode's own orders.">
            <input type="checkbox" checked={scaleOn()} onChange={(e) => setScaleOn(e.currentTarget.checked)} />
            Scale risk by regime
          </label>
        </div>
      )}
    </Show>
  );
}
