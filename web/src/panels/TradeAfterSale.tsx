/**
 * Holdings → Analytics → After I sold: where each stock stood one, three and six
 * months and a year after a delivery sale of it, and stands today, against the
 * price it was sold at and NIFTY 50 over the same days, those sold at a gain apart
 * from those sold at a loss, and how far each fell on the way to today. Facts, with how many sales stand behind each; the
 * span picked is the one the sentences, the sum and the hindsight high are of.
 */
import { createMemo, createSignal, For, Show } from 'solid-js';
import { Segmented } from '../components/controls';
import { tl, tlf } from '../lib/i18n';
import { readPref, writePref } from '../lib/prefs';
import { type Period, type Rounds, signedPct } from '../lib/trade-analytics';
import type { Context, Fall } from '../lib/trade-context';
import { tone } from '../lib/trade-journal';
import { type AfterFigures, afterFigures, type Aftermath, aftermathOf, FAR, fallsOf, type Horizon, HORIZONS, latestDay, type NoAfter, SALE_DAYS, SALES, type Stand, STANDS, STRETCHES, type Then } from '../lib/trade-views';
import { type Column, dayText, type MarketOf, rupees, SortTable, Stock } from './trade-analytics-bits';

const WHY: Record<NoAfter, [string, string]> = {
  yet: ['not yet', 'Not enough trading days have passed since the sale'],
  none: ['no price', 'No price is available around that day. The stock may be suspended, delisted or not covered by this server.'],
  jump: ['to check', 'The price fell by almost half or more in one day after the sale, and no split or bonus is on record'],
};
/** Each span's short name, its row's, how a sentence says it, and its trading days. */
const SPAN: Record<Exclude<Horizon, 'now'>, { short: string; row: string; said: string; days: number }> = {
  d21: { short: '1M', row: '1 month later', said: 'after 1 month', days: 21 },
  d63: { short: '3M', row: '3 months later', said: 'after 3 months', days: 63 },
  d126: { short: '6M', row: '6 months later', said: 'after 6 months', days: 126 },
  d252: { short: '1Y', row: '1 year later', said: 'after 1 year', days: 252 },
};
const SPAN_KEY = 'trade-analytics-span';
const SIDES = [
  { id: 'gain', name: 'Sold at a gain' },
  { id: 'loss', name: 'Sold at a loss' },
] as const;

const STAND: Record<Stand, string> = { far: `Up ${FAR}% or more`, up: `Up, by under ${FAR}%`, down: 'Down' };
const fell = (v: number | null) => (v === null ? '–' : signedPct(-v));

/** A sale's falls in words. */
function fallWords(f: Fall, sold: string): string {
  const size = (v: number) => v.toFixed(1);
  const worst =
    f.worst < 0.05
      ? tl('It has not fallen from a high since you sold it.')
      : `${f.from === sold ? tlf('Fell {0}% from your sale price of {1} to {2}', size(f.worst), dayText(f.from), dayText(f.to)) : tlf('Fell {0}% from its high of {1} to {2}', size(f.worst), dayText(f.from), dayText(f.to))}, ${f.back ? tlf('back at that level by {0}.', dayText(f.back)) : tl('not back at that level yet.')}`;
  const under = f.under >= 0.05 && f.underOn ? tlf('At its lowest, on {0}, it was {1}% under your sale price.', dayText(f.underOn), size(f.under)) : tl('It never closed under your sale price.');
  return `${worst} ${under}`;
}

export function AfterSale(props: { rounds: Rounds; context: Context | null; period: Period; today: string; active: string; open(market: string): void; marketOf: MarketOf }) {
  const [span, setSpan] = createSignal<Horizon>(HORIZONS.find((h) => h === readPref(SPAN_KEY)) ?? 'd63');
  const pick = (h: Horizon) => {
    setSpan(h);
    writePref(SPAN_KEY, h);
  };
  const list = createMemo(() => aftermathOf(props.rounds.sales, props.context, props.period, props.today));
  const sides = createMemo(() => {
    const [gain, loss] = [list().filter((s) => s.net >= 0), list().filter((s) => s.net < 0)];
    const of = (l: Aftermath[]) => Object.fromEntries(HORIZONS.map((h) => [h, afterFigures(l, h)])) as Record<Horizon, AfterFigures>;
    return { gain: of(gain), loss: of(loss) };
  });
  const all = createMemo(() => afterFigures(list(), span()));
  const falls = createMemo(() => fallsOf(list()));
  const asOf = () => latestDay(props.context);
  /** The span in a sentence: `after 3 months`, `by 22 Dec 26`. */
  const said = () => {
    const h = span();
    return h === 'now' ? tlf('by {0}', dayText(asOf() ?? props.today)) : tl(SPAN[h].said);
  };
  const headline = (id: 'gain' | 'loss', f: AfterFigures) => {
    if (f.few)
      return tlf(id === 'gain' ? 'Sold at a gain: {0} sales on {1} different days have a price {4}. Too few to judge; {2} sales on {3} days are needed.' : 'Sold at a loss: {0} sales on {1} different days have a price {4}. Too few to judge; {2} sales on {3} days are needed.', f.sales, f.days, SALES, SALE_DAYS, said());
    const facts = tlf(
      id === 'gain' ? 'The winners you sold stood {0} from your price on average {5} (NIFTY {1}); {2} of {3} had risen further. The middle one: {4}.' : 'The losers you sold stood {0} from your price on average {5} (NIFTY {1}); {2} of {3} had fallen further. The middle one: {4}.',
      signedPct(f.avg),
      signedPct(f.nifty),
      id === 'gain' ? f.rose : f.fell,
      f.sales,
      signedPct(f.median),
      said(),
    );
    if (span() === 'now') return `${facts} ${tlf('The middle time since the sale is {0} days, some far more and some far less, so nothing is claimed from it.', Math.round(f.age!))}`;
    if (!f.likely) return `${facts} ${tlf('Too few to judge against chance: these sales fall in {0} separate stretches of that length, and {1} are needed.', f.stretches, STRETCHES)}`;
    const clear = f.likely[0] > 0 || f.likely[1] < 0;
    const words = f.gap! >= 0 ? (clear ? 'On average that is {0} points ahead of NIFTY, more than chance alone would usually give.' : 'On average that is {0} points ahead of NIFTY, no more than chance could give.') : clear ? 'On average that is {0} points behind NIFTY, more than chance alone would usually give.' : 'On average that is {0} points behind NIFTY, no more than chance could give.';
    return `${facts} ${tlf(words, Math.abs(f.gap!).toFixed(1))}`;
  };
  const sums = () => {
    const one = (f: AfterFigures) => tlf(f.rupees >= 0 ? '{0} more' : '{0} less', rupees(Math.abs(f.rupees)));
    return tlf('Added up, the shares sold at a gain were worth {0} {2} than you sold them for, and those sold at a loss {1}. One large sale can make most of such a sum, and it leaves out what you did with the money meanwhile.', one(sides().gain[span()]), one(sides().loss[span()]), said());
  };
  const highs = () => tlf('Only in hindsight: the highest close from the sale to then was {0} from your price on average for those sold at a gain, {1} for those sold at a loss.', signedPct(sides().gain[span()].high), signedPct(sides().loss[span()].high));

  const known = (s: Aftermath, h: Horizon): Then | null => {
    const t = s.then[h];
    return typeof t === 'object' ? t : null;
  };
  const name = (h: Horizon) => (h === 'now' ? tl('till today') : tl(SPAN[h].short));
  const columns = createMemo((): Column<Aftermath>[] => {
    const h = span();
    const later = (k: Horizon): Column<Aftermath> => ({
      key: k,
      label: k === 'now' ? 'Today' : SPAN[k].short,
      tip: k === 'now' ? 'The latest close compared with your sale price' : `The close ${SPAN[k].days} trading days after the sale, compared with your sale price`,
      // In a narrow panel the span picked and today's.
      hide: k !== h && k !== 'now',
      value: (s) => known(s, k)?.pct ?? null,
      cell: (s) => {
        const t = s.then[k];
        return typeof t === 'object' ? signedPct(t.pct) : <span class="dim" data-tip={WHY[t][1]}>{tl(WHY[t][0])}</span>;
      },
      tone: (s) => tone(known(s, k)?.pct),
    });
    return [
      { key: 'symbol', label: 'Stock', tip: 'Click a stock to open its chart', text: true, value: (s) => s.symbol, cell: (s) => <Stock symbol={s.symbol} market={props.marketOf(s)} open={props.open} /> },
      { key: 'date', label: 'Sold', tip: 'The sale date. Each day you sold a stock gets its own row.', value: (s) => s.date, cell: (s) => dayText(s.date) },
      { key: 'price', label: 'At', tip: 'Your average sale price that day', hide: 'md', value: (s) => s.price, cell: (s) => s.price.toFixed(2) },
      { key: 'pct', label: 'Your result', tip: 'The profit or loss on the sale, as a percent of what the shares cost', hide: true, value: (s) => s.pct, cell: (s) => signedPct(s.pct), tone: (s) => tone(s.net) },
      ...HORIZONS.map(later),
      {
        key: 'fall',
        label: 'Worst fall',
        tip: 'The largest fall you would have sat through if you had kept the shares until today. It is measured on closing prices, from your sale price or a later high. Click a figure to see its dates.',
        value: (s) => s.fall?.worst ?? null,
        cell: (s) => fell(s.fall?.worst ?? null),
        more: (s) => (s.fall ? fallWords(s.fall, s.date) : null),
      },
      { key: 'nifty', label: tlf('NIFTY {0}', name(h)), tip: 'NIFTY 50’s move from your sale to the end of the period selected above', hide: 'md', value: (s) => known(s, h)?.nifty ?? null, cell: (s) => signedPct(known(s, h)?.nifty ?? null) },
      { key: 'high', label: tlf('Highest {0}', name(h)), tip: 'The highest close from the day after your sale to the end of the period selected above, compared with your sale price. This is known only in hindsight.', hide: 'md', value: (s) => known(s, h)?.high ?? null, cell: (s) => <span class="dim">{signedPct(known(s, h)?.high ?? null)}</span> },
    ];
  });
  return (
    <Show when={props.context?.nifty && list().length} fallback={<div class="jr-empty">{props.context?.nifty ? tl('No delivery sales of shares with a known cost in this period.') : tl('What came after each sale is read from the owner’s own server, which has not sent it.')}</div>}>
      <p class="ta-about">{tl('Each day you sold a stock from your holdings is one sale. The price then is set against its close one, three and six months and a year later (21, 63, 126 and 252 trading days) and its latest, adjusted for any split since, and NIFTY 50 over the same days. Intraday trades are not here. These are facts about the past, not advice.')}</p>
      <section class="ta-box" aria-label={tl('In short')}>
        <div class="ta-span">
          <span>{tl('How they stood')}</span>
          <Segmented items={HORIZONS.map((h) => ({ id: h, label: h === 'now' ? tl('Till today') : tl(SPAN[h].short), tip: h === 'now' ? 'From each sale to the latest close, however long ago it was' : `${SPAN[h].days} trading days after each sale` }))} value={span()} onChange={pick} />
        </div>
        <ul class="ta-found ta-after-said">
          <For each={SIDES}>{(x) => <li>{headline(x.id, sides()[x.id][span()])}</li>}</For>
          <Show when={all().sales}>
            <li>{sums()}</li>
            <li>{highs()}</li>
          </Show>
        </ul>
      </section>
      <div class="jr-scroll">
        <table class="jr-table ta-table ta-after">
          <thead>
            <tr>
              <th scope="col">{tl('Span')}</th>
              <th scope="col" data-tip="Sales that are old enough and have a price at that point. The number differs by period.">{tl('Sales')}</th>
              <th scope="col" data-tip="The average move from your sale price">{tl('Average')}</th>
              <th scope="col" data-tip="The median move. Half did better and half did worse. Unlike the average, one huge winner does not distort it.">{tl('Middle')}</th>
              <th scope="col" class="jr-hide-sm" data-tip="How many stocks were above your sale price">{tl('Rose')}</th>
              <th scope="col" class="jr-hide-sm" data-tip="NIFTY 50’s average move over the same period, measured from each sale">{tl('NIFTY')}</th>
              <th scope="col" data-tip="The stocks’ average move minus NIFTY 50’s over the period in this row, in percentage points. Only the Till today row runs to now.">{tl('Ahead')}</th>
            </tr>
          </thead>
          <For each={SIDES}>
            {(x) => (
              <tbody>
                <tr class="ta-side">
                  <th scope="rowgroup" colspan="7">
                    {tl(x.name)}
                  </th>
                </tr>
                <For each={HORIZONS}>
                  {(h) => {
                    const f = () => sides()[x.id][h];
                    const grey = () => f().few || f().thin;
                    return (
                      <tr classList={{ few: grey() }}>
                        <th scope="row">
                          <span>{h === 'now' ? tlf('Till today, {0}', dayText(asOf() ?? props.today)) : tl(SPAN[h].row)}</span>
                          <Show when={grey()}>
                            <em data-tip={f().few ? `Fewer than ${SALES} sales, or sales on fewer than ${SALE_DAYS} different days` : `These sales cover only ${f().stretches} separate periods of this length. It takes ${STRETCHES} to tell a real gap over NIFTY from luck, because sales close together saw the same market.`}>{tl('too few to judge')}</em>
                          </Show>
                          <Show when={h === 'now' && f().age !== null}>
                            <small>{tlf('sales of all ages, the middle one {0} days ago', Math.round(f().age!))}</small>
                          </Show>
                        </th>
                        <td>{f().sales}</td>
                        <td class={grey() ? '' : tone(f().avg)}>{signedPct(f().avg)}</td>
                        <td class={grey() ? '' : tone(f().median)}>{signedPct(f().median)}</td>
                        <td class="jr-hide-sm">{f().sales ? tlf('{0} of {1}', f().rose, f().sales) : '–'}</td>
                        <td class="jr-hide-sm">{signedPct(f().nifty)}</td>
                        <td class={grey() ? '' : tone(f().gap)}>{signedPct(f().gap).replace('%', '')}</td>
                      </tr>
                    );
                  }}
                </For>
              </tbody>
            )}
          </For>
        </table>
      </div>
      <ul class="ta-notes">
        <li>{tl('Ahead is the stocks’ average less NIFTY’s over that row’s own span, from the day you sold. Only the Till today row runs to now.')}</li>
        <li>{tl('Each span has its own sales: only older ones have a year behind them, so the rows are not the same trades and do not show one path. Till today mixes sales of a few days and of years ago.')}</li>
        <Show when={all().yet}>
          <li>{tlf('Too recent to have a price {1}: {0} sales, not in those figures.', all().yet, said())}</li>
        </Show>
        <Show when={all().none}>
          <li>{tlf('No price {1}: {0} sales (suspended, delisted, or not followed here). Stocks that vanish have mostly fallen first, so without them what you sold tends to look better than it was.', all().none, said())}</li>
        </Show>
        <Show when={all().jump}>
          <li>{tlf('A fall after the sale that nothing here explains: {0} sales, left out to be checked.', all().jump)}</li>
        </Show>
      </ul>
      <section class="ta-groups" aria-label={tl('Falls on the way to today')}>
        <h4>{tl('Falls on the way to today')}</h4>
        <p class="ta-about">
          {falls().far.sales
            ? tlf('Of the {0} sales whose stock stands {1}% or more above your price today, the middle one fell {2}% from a high on the way, and the deepest {3}%.', falls().far.sales, FAR, falls().far.middle!.toFixed(1), falls().far.deepest!.toFixed(1))
            : tlf('No stock you sold stands {0}% or more above your price today.', FAR)}{' '}
          <Show when={falls().far.sales && falls().far.few}>{tl('Too few to judge.')} </Show>
          {tl('This is hindsight: while a stock was falling nobody could know which would come back, so read the falls of those that are down today beside them.')}
        </p>
        <div class="jr-scroll">
          <table class="jr-table ta-table ta-falls">
            <thead>
              <tr>
                <th scope="col" data-tip="The latest close compared with your sale price">{tl('Stands today')}</th>
                <th scope="col" data-tip="Number of sales with a price available today">{tl('Sales')}</th>
                <th scope="col" data-tip="The median of their worst falls from a high, between your sale and today">{tl('Middle fall')}</th>
                <th scope="col" data-tip="The largest of these falls">{tl('Deepest fall')}</th>
              </tr>
            </thead>
            <tbody>
              <For each={STANDS}>
                {(k) => (
                  <tr classList={{ few: falls()[k].few }}>
                    <th scope="row">
                      <span>{tl(STAND[k])}</span>
                      <Show when={falls()[k].few}>
                        <em data-tip={`Fewer than ${SALES} sales, or sales on fewer than ${SALE_DAYS} different days`}>{tl('too few to judge')}</em>
                      </Show>
                    </th>
                    <td>{falls()[k].sales}</td>
                    <td>{fell(falls()[k].middle)}</td>
                    <td>{fell(falls()[k].deepest)}</td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </div>
      </section>
      <SortTable class="ta-sales" title={tl('Sales')} list={list()} columns={columns()} first="date" active={props.active} marketOf={props.marketOf} open={props.open} />
    </Show>
  );
}
