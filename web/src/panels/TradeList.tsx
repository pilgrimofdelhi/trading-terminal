/** Holdings → Analytics' list of trades, closed and part sold. */
import { Show } from 'solid-js';
import { tl } from '../lib/i18n';
import { entryOf, type Round, SETUP_RULES, signedPct } from '../lib/trade-analytics';
import type { Context } from '../lib/trade-context';
import { money, tone } from '../lib/trade-journal';
import { type Column, dayText, type MarketOf, rupees, shares, SortTable, Stock } from './trade-analytics-bits';

/** The place of a trade's setup among the rules, -1 with none. */
const setupAt = (r: Round, context: Context | null) => SETUP_RULES.findIndex((s) => s.id === entryOf(r, context)?.setup);

export function Trades(props: { title?: string; list: Round[]; context: Context | null; active: string; open(market: string): void; marketOf: MarketOf }) {
  const columns: Column<Round>[] = [
    {
      key: 'symbol',
      label: 'Stock',
      tip: 'Click a stock to open its chart',
      text: true,
      value: (r) => r.symbol,
      cell: (r) => (
        <>
          <Stock symbol={r.symbol} market={props.marketOf(r)} open={props.open} />
          <Show when={r.kind === 'intraday'}>
            <span class="jr-tag">{tl('intraday')}</span>
          </Show>
          <Show when={r.partial}>
            {(p) => (
              <span class="jr-tag" data-tip={`You sold ${shares(p().sold)} of ${shares(p().of)} shares. The result covers only the sold shares, against what they cost.`}>
                {tl('part sold')}
              </span>
            )}
          </Show>
          <Show when={r.split}>
            <span class="jr-tag" data-tip="You held this through a split or bonus. Shares and cost are adjusted for it.">{tl('split')}</span>
          </Show>
        </>
      ),
    },
    { key: 'entry', label: 'Bought', tip: 'The date of the first buy', hide: true, value: (r) => r.entry, cell: (r) => dayText(r.entry) },
    { key: 'exit', label: 'Sold', tip: 'The date of the last sale. If you still hold some shares, the latest sale so far.', value: (r) => r.ended, cell: (r) => dayText(r.exit) },
    { key: 'days', label: 'Days', tip: 'Calendar days held', hide: true, value: (r) => r.days, cell: (r) => r.days },
    { key: 'cost', label: 'Paid', tip: 'The total cost of the shares. For part-sold positions, only the cost of the shares sold.', hide: true, value: (r) => r.cost, cell: (r) => rupees(r.cost) },
    { key: 'pct', label: 'Result %', tip: 'The result as a percent of what you paid', value: (r) => r.pct, cell: (r) => signedPct(r.pct), tone: (r) => tone(r.net) },
    { key: 'net', label: 'Result', tip: 'Profit or loss in rupees', value: (r) => r.net, cell: (r) => money(r.net), tone: (r) => tone(r.net) },
    { key: 'setup', label: 'Setup', tip: 'The setup identified from prices before your first buy', hide: true, text: true, value: (r) => (setupAt(r, props.context) + 7) % 7, cell: (r) => tl(SETUP_RULES[setupAt(r, props.context)]?.name ?? 'Not known') },
  ];
  return <SortTable class="ta-trades" title={props.title ?? tl('Trades')} list={props.list} columns={columns} first="exit" active={props.active} marketOf={props.marketOf} open={props.open} />;
}
