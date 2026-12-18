/**
 * Financials: the linked chart's company as screener.in shows it, read by the
 * server and kept (bins/server financials.rs): the figures worth a glance,
 * then its quarterly results, profit and loss, balance sheet, cash flow,
 * ratios and shareholding.
 */
import { createMemo, createResource, createSignal, For, onCleanup, onMount, Show } from 'solid-js';
import { Segmented } from '../components/controls';
import { HeatLegend, rowTip } from '../components/FinHeat';
import { financialsOf, keyFigures, shownRows, shownValue, type RowKind } from '../lib/financials';
import { heatOn, heatTable, isBank } from '../lib/fin-heat';
import { shade } from '../lib/shade';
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

/** Each tab's colour key: what its lines' colours stand for. */
const KEY: Record<string, [RowKind, string][]> = {
  quarters: [['income', 'Income'], ['cost', 'Costs'], ['profit', 'Profit (red if a loss)'], ['margin', 'Margins'], ['growth', 'Growth']],
  'profit-loss': [['income', 'Income'], ['cost', 'Costs'], ['profit', 'Profit (red if a loss)'], ['margin', 'Margins'], ['growth', 'Growth']],
  'balance-sheet': [['equity', 'Equity'], ['debt', 'Debt'], ['liability', 'Other liabilities'], ['asset', 'Assets']],
  'cash-flow': [['operating', 'Operating'], ['investing', 'Investing'], ['financing', 'Financing'], ['cash', 'Net / free cash']],
  ratios: [['days', 'Working-capital days'], ['return', 'Returns']],
  shareholding: [['promoter', 'Promoters'], ['fii', 'FIIs'], ['dii', 'DIIs'], ['public', 'Public']],
};
/** Lines whose sign is their colour: a loss, an outflow or a fall reads red. */
const SIGNED: RowKind[] = ['profit', 'growth', 'cash', 'operating'];

export function FinancialsPanel(props: { panel: FinancialsPanelState }) {
  const market = () => marketOf(props.panel);
  const [company] = createResource(() => (stockExchange(market()) ? market() : null), (m) => financialsOf(m));
  const table = () => company()?.tables[props.panel.view];
  // The table's lines as shown, and each cell's colour against its comparable period (lib/fin-heat).
  const rows = createMemo(() => {
    const t = table();
    if (!t) return [];
    const shown = shownRows(props.panel.view, t);
    const heat = heatTable(props.panel.view, t.columns, shown);
    return shown.map((r, i) => ({ ...r, heat: heat[i]! }));
  });
  const bank = () => isBank(table()?.rows.map((r) => r.label) ?? []);
  // The panel scrolls as one; the tabs stay on top, and the table's dates stay under them.
  let tabs!: HTMLDivElement;
  const [top, setTop] = createSignal(0);
  onMount(() => {
    const ro = new ResizeObserver(() => setTop(tabs.offsetHeight));
    ro.observe(tabs);
    onCleanup(() => ro.disconnect());
  });
  return (
    <div class="fin" style={{ '--fin-top': `${top()}px` }}>
      <div class="gn-sub fin-tabs" ref={tabs}>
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
                <div class="fin-key">
                  <For each={KEY[props.panel.view] ?? []}>
                    {([kind, label]) => (
                      <span class={`fin-k fk-${kind}`}>
                        <i />
                        {tl(label)}
                      </span>
                    )}
                  </For>
                  <span class="dim">{tl('Newest first · ₹ Cr unless marked · italic: worked out here')}</span>
                </div>
                <HeatLegend section={props.panel.view} />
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
                          <For each={rows()}>
                            {(r) => (
                              <tr class={`fk-${r.kind}`} classList={{ strong: /^(Sales|Revenue|Net Profit|Operating Profit|Total|Free Cash)/.test(r.label), derived: !!r.derived }}>
                                <td data-tip={rowTip(r.label, bank())}>
                                  <i class="fin-dot" />
                                  {r.label}
                                </td>
                                <For each={[...r.values].reverse()}>
                                  {(v, i) => {
                                    const cell = () => (heatOn() ? r.heat[r.values.length - 1 - i()] : null);
                                    return (
                                      <td class="num" classList={{ bull: SIGNED.includes(r.kind) && v !== null && v > 0, bear: v !== null && v < 0, 'fh-warn': !!cell()?.warn }} style={shade(cell()?.t ?? 0)} data-tip={cell()?.tip}>
                                        {shownValue(v, r)}
                                      </td>
                                    );
                                  }}
                                </For>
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
