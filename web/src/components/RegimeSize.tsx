/**
 * The market regime beside the Trade Plan's risk: with "Scale risk by market
 * regime" on, "Regime: Choppy → size × 0.6", what a trade's risk becomes and
 * that Auto mode's own orders are sized so too; off, what it would do and the
 * switch to turn it on (the owner's trade setting, on the server). Nothing for
 * anyone but the owner, nor before the regime is built.
 */
import { createResource, createSignal, Show } from 'solid-js';
import { openSection } from '../app/TopSections';
import { multText, NAME, regimeReport, scaleOn, setScaleOn, sizeText, TONE } from '../lib/regime';
import './regime-pill.css';

const rs = (v: number) => `₹${Math.round(v).toLocaleString('en-IN')}`;

export function RegimeSize(props: { riskRs?: number | null }) {
  const [got] = createResource(() => regimeReport());
  const report = () => {
    const g = got();
    return g?.kind === 'ok' ? g.report : null;
  };
  const today = () => report()?.today ?? null;
  /** The regime the server sizes by now; none when its report is stale or missing. */
  const inForce = () => report()?.sizing?.regime ?? null;
  const [problem, setProblem] = createSignal<string | null>(null);
  const [saving, setSaving] = createSignal(false);
  const flip = async (on: boolean) => {
    setSaving(true);
    setProblem(await setScaleOn(on));
    setSaving(false);
  };
  return (
    <Show when={today()}>
      {(t) => (
        <div class={`rg-size rg-${TONE[t().state]}`} classList={{ on: scaleOn() }}>
          <button class="rg-size-name" data-tip="Open the Market Regime panel" onClick={() => openSection('regime')}>
            <i class="rg-dot" aria-hidden="true" />
            <Show when={scaleOn() && inForce()} fallback={<>Market regime: {NAME[t().state]}</>}>
              {(g) => sizeText({ ...t(), state: g().state, multiplier: g().multiplier })}
            </Show>
          </button>
          <span class="rg-size-what">
            <Show when={scaleOn()} fallback={<>Not scaling: it would size trades {multText(t().multiplier)}.</>}>
              <Show when={inForce()} fallback={<>{report()?.sizing?.note ?? 'No market regime is in force now: trades are sized as usual (×1).'}</>}>
                {(g) => (
                  <>
                    <Show when={props.riskRs && props.riskRs > 0} fallback={<>Trades are sized {multText(g().multiplier)}.</>}>
                      Risk per trade {rs(props.riskRs!)} → {rs(props.riskRs! * g().multiplier)}.
                    </Show>{' '}
                    Applies to Auto mode too.
                  </>
                )}
              </Show>
            </Show>
          </span>
          <label class="rg-size-switch" data-tip="Scale risk by market regime: smaller trades when the market is choppy or falling. Applies to every trade the rules size: Auto mode's own orders, tickets you confirm and Size by risk.">
            <input type="checkbox" checked={scaleOn()} disabled={saving()} onChange={(e) => void flip(e.currentTarget.checked)} />
            Scale risk by regime
          </label>
          <Show when={problem()}>
            <span class="rg-size-problem" role="alert">
              {problem()}
            </span>
          </Show>
        </div>
      )}
    </Show>
  );
}
