/**
 * Financials: the linked chart's company as screener.in shows it, read by the
 * server and kept (bins/server financials.rs): the figures worth a glance,
 * then its quarterly results, profit and loss, balance sheet, cash flow,
 * ratios and shareholding.
 */
import { createResource, For, Show } from 'solid-js';
import { Segmented } from '../components/controls';
import { financialsOf, keyFigures } from '../lib/financials';
import { stockExchange, symbolOf } from '../lib/markets';
import type { FinancialsPanelState } from '../workspace/model';
import { marketOf, patchPanel } from '../workspace/store';
import { tl } from '../lib/i18n';

const VIEWS = [
  { id: 'quarters', label: 'Quarterly' },
  { id: 'profit-loss', label: 'P&L' },
  { id: 'balance-sheet', label: 'Balance sheet' },
  { id: 'cash-flow', label: 'Cash flow' },
  { id: 'ratios', label: 'Ratios' },
  { id: 'shareholding', label: 'Shareholding' },
] as const;

/** Newest first: the latest quarter or year at the left. */
const figure = (v: number | null, label: string) => (v === null ? '' : /%|growth|days|payout/i.test(label) || Math.abs(v) < 100 ? v.toLocaleString('en-IN', { maximumFractionDigits: 2 }) : Math.round(v).toLocaleString('en-IN'));

export function FinancialsPanel(props: { panel: FinancialsPanelState }) {
  const market = () => marketOf(props.panel);
  const [company] = createResource(() => (stockExchange(market()) ? market() : null), (m) => financialsOf(m));
  const table = () => company()?.tables[props.panel.view];
  return (
    <div class="fin">
      <div class="gn-sub">
        <Segmented items={VIEWS.map((v) => ({ id: v.id, label: tl(v.label) }))} value={props.panel.view} onChange={(view) => patchPanel(props.panel.id, { view })} />
      </div>
      <Show when={stockExchange(market())} fallback={<div class="empty"><p>{tl('Open an Indian stock on the linked chart to see its financials.')}</p></div>}>
        <Show when={!company.loading} fallback={<div class="empty"><p>{tl('Reading')} {symbolOf(market())} {tl('from screener.in — a company not read before takes up to a minute…')}</p></div>}>
          <Show when={!company.error && company()} fallback={<div class="empty"><p class="warn">{tl('Financials not loaded:')} {String((company.error as Error)?.message ?? '')}</p></div>}>
            {(c) => (
              <>
                <div class="fin-head">
                  <b>{symbolOf(market())}</b>
                  <span class="dim">
                    {c().consolidated ? tl('Consolidated') : tl('Standalone')} · ₹ Cr · {tl('read')} {new Date(c().fetched_at).toLocaleDateString('en-IN')} · screener.in
                  </span>
                </div>
                <div class="fin-facts">
                  <For each={[...c().ratios.filter(([n]) => !/Current Price|High \/ Low|Face Value/.test(n)).map(([label, value]) => ({ label, value, tip: '' })), ...keyFigures(c()).filter((f) => !['P/E', 'ROE · ROCE'].includes(f.label))]}>
                    {(f) => (
                      <span class="fin-fact" data-tip={f.tip || undefined}>
                        <span class="dim">{tl(f.label)}</span> <b>{f.value}</b>
                      </span>
                    )}
                  </For>
                </div>
                <Show when={table()} fallback={<div class="empty"><p class="dim">{tl('Not on its page.')}</p></div>}>
                  {(t) => (
                    <div class="fin-table">
                      <table>
                        <thead>
                          <tr>
                            <th />
                            <For each={[...t().columns].reverse()}>{(col) => <th>{col}</th>}</For>
                          </tr>
                        </thead>
                        <tbody>
                          <For each={t().rows}>
                            {(r) => (
                              <tr classList={{ strong: /^(Sales|Revenue|Net Profit|Operating Profit|Total)/.test(r.label) }}>
                                <td>{r.label}</td>
                                <For each={[...r.values].reverse()}>{(v) => <td class="num" classList={{ bear: v !== null && v < 0 }}>{figure(v, r.label)}</td>}</For>
                              </tr>
                            )}
                          </For>
                        </tbody>
                      </table>
                    </div>
                  )}
                </Show>
              </>
            )}
          </Show>
        </Show>
      </Show>
    </div>
  );
}
