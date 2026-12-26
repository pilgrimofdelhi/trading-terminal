/**
 * Edge Lab's momentum portfolio: its Run form and its results against NIFTY.
 * Loaded with the panel's chunk (panels/EdgeLabPanel). See lib/edgelab.
 */
import { createMemo, createSignal, For, Show } from 'solid-js';
import { linePaths, MOMENTUM_ROWS, type MomentumConfig, type MomentumResult, type MomentumScore, momentumWarnings, numIn, pctTxt, rsTxt, type RunFile, type RunResult, toneOf } from '../lib/edgelab';

function Num(props: { label: string; tip: string; value: number; lo: number; hi: number; step?: string; onChange: (v: number) => void }) {
  return (
    <label class="el-field" data-tip={props.tip}>
      <span>{props.label}</span>
      <input class="el-num" inputmode="decimal" value={props.value} onChange={(e) => {
        const v = numIn(e.currentTarget.value, props.lo, props.hi);
        if (v === null) e.currentTarget.value = String(props.value);
        else props.onChange(v);
      }} />
    </label>
  );
}

export function MomentumForm(props: { value: MomentumConfig; onChange: (m: MomentumConfig) => void }) {
  const m = () => props.value;
  const set = (patch: Partial<MomentumConfig>) => props.onChange({ ...m(), ...patch });
  const score = (s: MomentumScore, on: boolean) => set({ scores: on ? [...new Set([...m().scores, s])] : m().scores.filter((x) => x !== s) });
  return (
    <>
      <div class="el-row">
        <label class="el-check" data-tip="Rank stocks by their return from 12 months ago to 1 month ago. The latest month is skipped (Jegadeesh & Titman).">
          <input type="checkbox" checked={m().scores.includes('twelveOne')} onChange={(e) => score('twelveOne', e.currentTarget.checked)} /> 12-1 month return
        </label>
        <label class="el-check" data-tip="Rank stocks by an average of their 6- and 12-month returns, adjusted for a year of volatility. NSE's Nifty200 Momentum 30 index uses this method.">
          <input type="checkbox" checked={m().scores.includes('volAdjusted')} onChange={(e) => score('volAdjusted', e.currentTarget.checked)} /> Volatility-adjusted 6 & 12 months
        </label>
        <label class="el-check" data-tip="Also test each score with a market filter. If NIFTY is below its 200-day average at a rebalance, everything moves to cash.">
          <input type="checkbox" checked={m().regime} onChange={(e) => set({ regime: e.currentTarget.checked })} /> and with the regime filter
        </label>
      </div>
      <div class="el-row">
        <Num label="Every" tip="How many months between rebalances. Stocks are ranked on the month's last session and traded at the next open." value={m().months} lo={1} hi={12} onChange={(v) => set({ months: Math.round(v) })} />
        <span class="el-dim">months</span>
        <Num label="Universe" tip="How many of the most traded stocks to choose from. They are picked at each rebalance from the previous 6 months of trading." value={m().universe} lo={20} hi={3000} onChange={(v) => set({ universe: Math.round(v) })} />
        <Num label="Hold" tip="How many stocks to hold, each bought at equal weight" value={m().topN} lo={5} hi={100} onChange={(v) => set({ topN: Math.round(v) })} />
        <Num label="Keep within ×" tip="Keep a holding while it ranks within this multiple of the number held. A higher value means fewer trades." value={m().buffer} lo={1} hi={3} onChange={(v) => set({ buffer: v })} />
        <Num label="Slippage %" tip="Slippage on each side, applied to every order" value={m().slippagePct} lo={0} hi={2} onChange={(v) => set({ slippagePct: v })} />
        <Num label="Risk-free %" tip="The yearly risk-free rate used in the Sharpe and Sortino ratios" value={m().rfPct} lo={0} hi={20} onChange={(v) => set({ rfPct: v })} />
      </div>
      <div class="el-warn">Survivorship: companies delisted before the store began are missing, and they are mostly past losers, so the history leans optimistic. Dividends are in neither side.</div>
    </>
  );
}

// ---------------------------------------------------------------- the results

const MW = 600;
const MH = 160;

function MomentumView(props: { r: MomentumResult }) {
  const series = createMemo(() => [...props.r.portfolios.map((p) => ({ id: p.id, label: p.label, curve: p.curve, bench: false })), ...props.r.benchmarks.map((b) => ({ id: b.id, label: b.label, curve: b.curve, bench: true }))]);
  const paths = createMemo(() => linePaths(series().map((s) => s.curve.map((c) => c[1])), MW, MH));
  const [pick, setPick] = createSignal(0);
  const p = () => props.r.portfolios[Math.min(pick(), props.r.portfolios.length - 1)];
  const first = () => series()[0]?.curve[0]?.[0] ?? '';
  const last = () => series()[0]?.curve.at(-1)?.[0] ?? '';
  return (
    <div class="el-mom">
      <div class="el-warnings" role="alert">{props.r.survivorship}</div>
      <div class="el-scroll">
        <table class="el-table el-compare">
          <thead>
            <tr>
              <th />
              <For each={props.r.portfolios}>{(x, i) => <th classList={{ on: i() === pick() }}><button class="el-link" onClick={() => setPick(i())}>{x.label}</button></th>}</For>
              <For each={props.r.benchmarks}>{(b) => <th>{b.label}</th>}</For>
            </tr>
          </thead>
          <tbody>
            <For each={MOMENTUM_ROWS}>
              {(row) => (
                <tr>
                  <td data-tip={row.tip}>{row.label}</td>
                  <For each={props.r.portfolios}>{(x) => <td class={row.tone?.(x.metrics) ?? ''}>{row.of(x.metrics)}</td>}</For>
                  <For each={props.r.benchmarks}>{(b) => <td class={`el-dim ${row.tone?.(b.metrics) ?? ''}`}>{row.of(b.metrics)}</td>}</For>
                </tr>
              )}
            </For>
            <tr>
              <td data-tip="Number of rebalances, how many were spent in cash by the market filter, and the average number of stocks held">Rebalances</td>
              <For each={props.r.portfolios}>{(x) => <td>{x.rebalances}{x.regime ? ` · ${x.inCash} in cash` : ''} · {x.avgNames.toFixed(0)} names</td>}</For>
              <For each={props.r.benchmarks}>{() => <td class="el-dim">–</td>}</For>
            </tr>
          </tbody>
        </table>
      </div>
      <div class="el-chart">
        <div class="el-chart-head">
          <span>Equity, log scale ({first()} → {last()})</span>
          <span class="el-dim">{rsTxt(paths().lo, false)} – {rsTxt(paths().hi, false)}</span>
        </div>
        <svg viewBox={`0 0 ${MW} ${MH}`} preserveAspectRatio="none" class="el-svg" role="img" aria-label="Each portfolio's equity against NIFTY's">
          <For each={series()}>{(s, i) => <path d={paths().paths[i()]} class={`el-line l${i()} ${s.bench ? 'bench' : ''}`} />}</For>
        </svg>
        <div class="el-legend-row">
          <For each={series()}>{(s, i) => <span><i class={`el-sw2 l${i()} ${s.bench ? 'bench' : ''}`} />{s.label}</span>}</For>
        </div>
      </div>
      <Show when={p()}>
        {(x) => (
          <>
            <div class="el-chips" role="radiogroup" aria-label="Portfolio">
              <For each={props.r.portfolios}>{(y, i) => <button role="radio" aria-checked={i() === pick()} classList={{ on: i() === pick() }} onClick={() => setPick(i())}>{y.label}</button>}</For>
            </div>
            <div class="el-scroll">
              <table class="el-table">
                <thead>
                  <tr><th class="el-left">Year</th><th>Portfolio</th><th>NIFTY 50</th><th>Difference</th></tr>
                </thead>
                <tbody>
                  <For each={x().years}>
                    {(y) => (
                      <tr>
                        <td class="el-left">{y.year}</td>
                        <td class={toneOf(y.retPct)}>{pctTxt(y.retPct, 1, true)}</td>
                        <td class={`el-dim ${toneOf(y.benchPct)}`}>{pctTxt(y.benchPct, 1, true)}</td>
                        <td class={toneOf(y.benchPct == null ? null : y.retPct - y.benchPct)}>{y.benchPct == null ? '–' : pctTxt(y.retPct - y.benchPct, 1, true)}</td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
            <div class="el-dim">Held at the end: {x().holdings.map((h) => h.symbol.replace(/_NS$/, '')).join(', ') || 'cash'}</div>
          </>
        )}
      </Show>
    </div>
  );
}

export function MomentumResults(props: { file: RunFile; result: RunResult; momentum: MomentumResult }) {
  return (
    <div class="el-results">
      <div class="el-head">
        <b>{props.result.setupName}</b>
        <span class="el-dim">
          {props.result.from} → {props.result.to} · {props.result.days} sessions · capital {rsTxt(props.file.config.settings.capital, false)}
        </span>
      </div>
      {/* The survivorship note is the view's own banner; the rest (a benchmark left out) here. */}
      <Show when={momentumWarnings(props.result.warnings).length}>
        <ul class="el-warnings" role="alert">
          <For each={momentumWarnings(props.result.warnings)}>{(w) => <li>{w}</li>}</For>
        </ul>
      </Show>
      <MomentumView r={props.momentum} />
      <details class="el-notes">
        <summary>Assumptions</summary>
        <ul>
          <For each={props.result.notes}>{(n) => <li>{n}</li>}</For>
        </ul>
      </details>
    </div>
  );
}
