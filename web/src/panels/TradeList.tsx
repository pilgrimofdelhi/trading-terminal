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
      tip: 'Click a stock for its chart',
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
              <span class="jr-tag" data-tip={`${shares(p().sold)} of ${shares(p().of)} shares sold; the result is on the shares sold, against what they cost`}>
                {tl('part sold')}
              </span>
            )}
          </Show>
          <Show when={r.split}>
            <span class="jr-tag" data-tip="Held through a split or bonus: shares and cost are adjusted for it">{tl('split')}</span>
          </Show>
        </>
      ),
    },
    { key: 'entry', label: 'Bought', tip: 'The day of the first buy', hide: true, value: (r) => r.entry, cell: (r) => dayText(r.entry) },
    { key: 'exit', label: 'Sold', tip: 'The day of the last sale; of a position you still hold a part of, the latest', value: (r) => r.ended, cell: (r) => dayText(r.exit) },
    { key: 'days', label: 'Days', tip: 'Calendar days held', hide: true, value: (r) => r.days, cell: (r) => r.days },
    { key: 'cost', label: 'Paid', tip: 'Everything paid for the shares; of a part sold, for the shares sold', hide: true, value: (r) => r.cost, cell: (r) => rupees(r.cost) },
    { key: 'pct', label: 'Result %', tip: 'The result in percent of what was paid', value: (r) => r.pct, cell: (r) => signedPct(r.pct), tone: (r) => tone(r.net) },
    { key: 'net', label: 'Result', tip: 'Made or lost, in rupees', value: (r) => r.net, cell: (r) => money(r.net), tone: (r) => tone(r.net) },
    { key: 'setup', label: 'Setup', tip: 'The setup worked out from the prices before the first buy', hide: true, text: true, value: (r) => (setupAt(r, props.context) + 7) % 7, cell: (r) => tl(SETUP_RULES[setupAt(r, props.context)]?.name ?? 'Not known') },
  ];
  return <SortTable class="ta-trades" title={props.title ?? tl('Trades')} list={props.list} columns={columns} first="exit" active={props.active} marketOf={props.marketOf} open={props.open} />;
}
