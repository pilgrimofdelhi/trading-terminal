/**
 * Holdings → Analytics → After I sold: where each stock stood 21 and 63 trading
 * days after a delivery sale of it, against the price it was sold at and NIFTY 50
 * over the same days, those sold at a gain apart from those sold at a loss. Facts,
 * with how many sales on how many different days stand behind each.
 */
import { createMemo, For, Show } from 'solid-js';
import { tl, tlf } from '../lib/i18n';
import { type Period, type Rounds, signedPct } from '../lib/trade-analytics';
import type { Context } from '../lib/trade-context';
import { money, tone } from '../lib/trade-journal';
import { type AfterFigures, afterFigures, type Aftermath, aftermathOf, type Horizon, type NoAfter, SALE_DAYS, SALES } from '../lib/trade-views';
import { type Column, dayText, type MarketOf, rupees, SortTable, Stock } from './trade-analytics-bits';

const WHY: Record<NoAfter, [string, string]> = {
  yet: ['not yet', 'That many trading days have not passed since the sale'],
  none: ['no price', 'No price here around that day: suspended, delisted, or a stock this server does not follow'],
  jump: ['to check', 'The price fell by almost half or more in one day after the sale, and no split or bonus is recorded for it here'],
};
const SPAN: Record<Horizon, string> = { d21: '1 month', d63: '3 months' };

export function AfterSale(props: { rounds: Rounds; context: Context | null; period: Period; today: string; active: string; open(market: string): void; marketOf: MarketOf }) {
  const list = createMemo(() => aftermathOf(props.rounds.sales, props.context, props.period, props.today));
  const sides = createMemo(() =>
    [
      { id: 'gain', name: 'Sold at a gain', list: list().filter((s) => s.net >= 0) },
      { id: 'loss', name: 'Sold at a loss', list: list().filter((s) => s.net < 0) },
    ].map((x) => ({ ...x, d21: afterFigures(x.list, 'd21'), d63: afterFigures(x.list, 'd63') })),
  );
  const all = createMemo(() => afterFigures(list(), 'd63'));
  const headline = (id: string, f: AfterFigures) => {
    if (f.few)
      return tlf(id === 'gain' ? 'Sold at a gain: {0} sales on {1} different days are 3 months old. Too few to judge; {2} sales on {3} days are needed.' : 'Sold at a loss: {0} sales on {1} different days are 3 months old. Too few to judge; {2} sales on {3} days are needed.', f.sales, f.days, SALES, SALE_DAYS);
    const said = tlf(
      id === 'gain' ? 'After you sold winners, they went on to {0} on average in 3 months (NIFTY {1}); {2} of {3} rose further. The middle one: {4}.' : 'After you sold losers, they went on to {0} on average in 3 months (NIFTY {1}); {2} of {3} fell further. The middle one: {4}.',
      signedPct(f.avg),
      signedPct(f.nifty),
      id === 'gain' ? f.rose : f.fell,
      f.sales,
      signedPct(f.median),
    );
    if (!f.likely) return said;
    const clear = f.likely[0] > 0 || f.likely[1] < 0;
    const gap = Math.abs(f.gap!).toFixed(1);
    const words = f.gap! >= 0 ? (clear ? 'On average that is {0} points ahead of NIFTY over {1} selling days, more than chance alone would usually give.' : 'On average that is {0} points ahead of NIFTY over {1} selling days, no more than chance could give.') : clear ? 'On average that is {0} points behind NIFTY over {1} selling days, more than chance alone would usually give.' : 'On average that is {0} points behind NIFTY over {1} selling days, no more than chance could give.';
    return `${said} ${tlf(words, gap, f.days)}`;
  };
  const cell = (v: Aftermath[Horizon]) => (typeof v === 'object' ? signedPct(v.pct) : <span class="dim" data-tip={WHY[v][1]}>{tl(WHY[v][0])}</span>);
  const later = (h: Horizon): Column<Aftermath> => ({
    key: h,
    label: SPAN[h],
    tip: h === 'd21' ? 'The close 21 trading days after the sale, against the price you sold at' : 'The close 63 trading days after the sale, against the price you sold at',
    value: (s) => (typeof s[h] === 'object' ? s[h].pct : null),
    cell: (s) => cell(s[h]),
    tone: (s) => (typeof s[h] === 'object' ? tone(s[h].pct) : ''),
  });
  const columns: Column<Aftermath>[] = [
    { key: 'symbol', label: 'Stock', tip: 'Click a stock for its chart', text: true, value: (s) => s.symbol, cell: (s) => <Stock symbol={s.symbol} market={props.marketOf(s)} open={props.open} /> },
    { key: 'date', label: 'Sold', tip: 'The day of the sale; each day a stock was sold on is a row', value: (s) => s.date, cell: (s) => dayText(s.date) },
    { key: 'price', label: 'At', tip: 'The average price of that day’s sale, as you sold it', hide: true, value: (s) => s.price, cell: (s) => s.price.toFixed(2) },
    { key: 'pct', label: 'Your result', tip: 'What the sale made or lost, in percent of what the shares cost', hide: true, value: (s) => s.pct, cell: (s) => signedPct(s.pct), tone: (s) => tone(s.net) },
    later('d21'),
    later('d63'),
    { key: 'nifty', label: 'NIFTY', tip: 'NIFTY 50 over the same 63 trading days', hide: true, value: (s) => (typeof s.d63 === 'object' ? s.d63.nifty : null), cell: (s) => signedPct(typeof s.d63 === 'object' ? s.d63.nifty : null) },
    { key: 'high', label: 'Highest, in hindsight', tip: 'The highest close of those 63 days against the price you sold at. Nobody could have known it was the highest until they were over.', hide: true, value: (s) => s.high, cell: (s) => <span class="dim">{signedPct(s.high)}</span> },
  ];
  const sums = () => {
    const [g, l] = [sides()[0]!.d63, sides()[1]!.d63];
    const one = (f: AfterFigures) => tlf(f.rupees >= 0 ? '{0} more' : '{0} less', rupees(Math.abs(f.rupees)));
    return tlf('Added up, the shares sold at a gain were worth {0} 3 months later than you sold them for, and those sold at a loss {1}. One large sale can make most of such a sum, and it leaves out what you did with the money meanwhile.', one(g), one(l));
  };
  return (
    <Show when={props.context?.nifty && list().length} fallback={<div class="jr-empty">{props.context?.nifty ? tl('No delivery sales of shares with a known cost in this period.') : tl('What came after each sale is read from the owner’s own server, which has not sent it.')}</div>}>
      <p class="ta-about">{tl('Each day you sold a stock from your holdings is one sale. The price then is set against its close 21 and 63 trading days later, about one and three months, adjusted for any split since, and NIFTY 50 over the same days. Intraday trades are not here. These are facts about the past, not advice.')}</p>
      <section class="ta-box" aria-label={tl('In short')}>
        <ul class="ta-found ta-after-said">
          <For each={sides()}>{(x) => <li>{headline(x.id, x.d63)}</li>}</For>
          <Show when={all().sales}>
            <li>{sums()}</li>
          </Show>
        </ul>
      </section>
      <div class="jr-scroll">
        <table class="jr-table ta-table ta-after">
          <thead>
            <tr>
              <th scope="col">{tl('After')}</th>
              <th scope="col" data-tip="Sales old enough and with a price then">{tl('Sales')}</th>
              <th scope="col" class="jr-hide-sm" data-tip="The different days they were made on. Stocks sold on one day share the same market, so many sales on few days say less than they seem to.">{tl('Selling days')}</th>
              <th scope="col" data-tip="The average move from the price you sold at">{tl('Average')}</th>
              <th scope="col" data-tip="The middle one: as many did better as worse. One stock that ran far moves the average, not this.">{tl('Middle')}</th>
              <th scope="col" data-tip="NIFTY 50’s average over the same days">{tl('NIFTY')}</th>
              <th scope="col" class="jr-hide-sm" data-tip="How many stood above the price you sold at">{tl('Rose')}</th>
              <th scope="col" class="jr-hide-sm" data-tip="The average of each stock’s highest close in the 63 days. Known only once they were over: nobody sells every stock at its highest.">{tl('Highest, in hindsight')}</th>
            </tr>
          </thead>
          <tbody>
            <For each={sides()}>
              {(x) => (
                <For each={['d21', 'd63'] as const}>
                  {(h) => {
                    const f = () => x[h];
                    return (
                      <tr classList={{ few: f().few }}>
                        <th scope="row">
                          <span>{tl(x.name)}</span>
                          <Show when={f().few}>
                            <em data-tip={`Under ${SALES} sales, or sold on under ${SALE_DAYS} different days`}>{tl('too few to judge')}</em>
                          </Show>
                          <small>{tlf('{0} later', tl(SPAN[h]))}</small>
                        </th>
                        <td>{f().sales}</td>
                        <td class="jr-hide-sm">{f().days}</td>
                        <td class={f().few ? '' : tone(f().avg)}>{signedPct(f().avg)}</td>
                        <td class={f().few ? '' : tone(f().median)}>{signedPct(f().median)}</td>
                        <td>{signedPct(f().nifty)}</td>
                        <td class="jr-hide-sm">{f().sales ? tlf('{0} of {1}', f().rose, f().sales) : '–'}</td>
                        <td class="jr-hide-sm dim">{signedPct(f().high)}</td>
                      </tr>
                    );
                  }}
                </For>
              )}
            </For>
          </tbody>
        </table>
      </div>
      <ul class="ta-notes">
        <Show when={all().yet}>
          <li>{tlf('Not yet 3 months old: {0} sales, in no 3-month figure.', all().yet)}</li>
        </Show>
        <Show when={all().none}>
          <li>{tlf('No price 3 months later: {0} sales (suspended, delisted, or not followed here). Stocks that vanish have mostly fallen first, so without them what you sold tends to look better than it was.', all().none)}</li>
        </Show>
        <Show when={all().jump}>
          <li>{tlf('A fall after the sale that nothing here explains: {0} sales, left out to be checked.', all().jump)}</li>
        </Show>
      </ul>
      <SortTable class="ta-sales" title={tl('Sales')} list={list()} columns={columns} first="date" active={props.active} marketOf={props.marketOf} open={props.open} />
    </Show>
  );
}
