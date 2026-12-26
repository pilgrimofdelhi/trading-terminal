/**
 * The exit test's two later parts: ways to build a position, on the owner's own
 * first buys and on every start of an uptrend, and how long uptrends last. The
 * figures are the server's (lib/exit-trends, which has the words); this lays
 * them out.
 */
import { createMemo, createSignal, For, Show } from 'solid-js';
import { Segmented } from '../components/controls';
import type { Exits } from '../lib/exit-test';
import type { Asked } from '../lib/exit-test-store';
import { APART, buildFindings, type Built, ENDS, HELD, type HeldId, MONTHS, months, PLANS, type Pulls, RETURN, RISES, RISK, trendFindings, type TrendRow, type Trends } from '../lib/exit-trends';
import { tl, tlf } from '../lib/i18n';
import { readPref, writePref } from '../lib/prefs';
import { signedPct } from '../lib/trade-analytics';
import { tone } from '../lib/trade-journal';
import { Head, points, say, Waiting } from './exit-test-bits';
import { dayText, rupees } from './trade-analytics-bits';

const ON = 'trade-analytics-build-on';
const HOLD = 'trade-analytics-build-held';
const END = 'trade-analytics-trend-end';
const whole = (v: number | null | undefined) => (v === null || v === undefined ? '–' : `${Math.round(v)}%`);
const one = (v: number | null | undefined, mark = '%') => (v === null || v === undefined ? '–' : `${v.toFixed(1)}${mark}`);

// ---------------------------------------------------------------- ways in

export function Building(props: { own: Asked<Exits>; trends: Asked<Trends> }) {
  const [on, setOn] = createSignal<'own' | 'all'>(readPref(ON) === 'all' ? 'all' : 'own');
  const [held, setHeld] = createSignal<HeldId>((['stop', 'held6', 'held12'] as const).find((h) => h === readPref(HOLD)) ?? 'stop');
  const asked = (): Asked<unknown> => (on() === 'own' ? props.own : props.trends);
  const built = (): Built | null => {
    if (on() === 'all') return props.trends.state === 'ok' ? props.trends.value.build : null;
    return props.own.state === 'ok' ? (props.own.value.build ?? null) : null;
  };
  const reading = createMemo(() => built()?.readings.find((r) => r.id === held()));
  return (
    <>
      <p class="ta-about">
        {tl('The same money planned for the same stock on the same day, ₹1 lakh each, put in five ways. Buys after the first are at the day’s open, 0.1% over it, on what the close before told; charges are each order’s own. Money not put in earns nothing here.')}
      </p>
      <div class="ta-span">
        <Segmented
          items={[
            { id: 'own' as const, label: tl('Your first buys'), tip: 'Use the day and price of your first buy in each delivery position above' },
            { id: 'all' as const, label: tl('Every uptrend start'), tip: 'Use every uptrend start in every liquid stock, as defined in the last section of this page' },
          ]}
          value={on()}
          onChange={(v) => (setOn(v), writePref(ON, v))}
        />
        <Segmented items={(Object.keys(HELD) as HeldId[]).map((id) => ({ id, label: tl(HELD[id].name), tip: HELD[id].about }))} value={held()} onChange={(v) => (setHeld(v), writePref(HOLD, v))} />
      </div>
      <Show when={reading()} fallback={<Show when={asked().state === 'ok'} fallback={<Waiting of={asked()} words={tl('Working it out…')} />}><div class="jr-empty">{tl('This server does not have this part yet: update Stonky on it.')}</div></Show>}>
        {(r) => (
          <Show when={r().n} fallback={<div class="jr-empty">{tlf('None of the {0} cases is old enough for this.', r().young)}</div>}>
            <section class="ta-box" aria-label={tl('In short')}>
              <ul class="ta-found ta-build-said">
                <For each={buildFindings(r())}>{(f) => <li>{say(f)}</li>}</For>
              </ul>
            </section>
            <div class="jr-scroll">
              <table class="jr-table ta-table ta-ways">
                <thead>
                  <tr>
                    <Head tip="The buying plans stay in this order and are not ranked by result">{tl('Way in')}</Head>
                    <Head tip="The average result as a percent of the money planned">{tl('Of planned')}</Head>
                    <Head tip="Total profit as a percent of all the money invested">{tl('Of money in')}</Head>
                    <Head tip="How much of the planned money was invested on average. The rest was never used." hide="md">{tl('Put in')}</Head>
                    <Head tip="How the average price paid compares with the first day’s price" hide="md">{tl('Average price')}</Head>
                    <Head tip="Share of cases that made money" hide="md">{tl('Won')}</Head>
                    <Head tip="The average largest drop from the plan’s best close, in rupees per ₹1 lakh planned">{tl('Worst fall')}</Head>
                    <Head tip="Those drops as a percent of all the money invested" hide="md">{tl('Fall of money in')}</Head>
                    <Show when={held() === 'stop'}>
                      <Head tip="How often the 15% stop was hit" hide>{tl('Stopped out')}</Head>
                    </Show>
                    <Head tip="How the result compares with buying everything on day one, in points of the money planned. “Clear” needs a gap that luck would rarely produce, allowing for every plan and holding period tested, and both halves of the period must agree." hide>{tl('Return')}</Head>
                    <Head tip="How the worst fall compares with buying everything on day one, judged in the same way" hide>{tl('Risk')}</Head>
                  </tr>
                </thead>
                <tbody>
                  <For each={r().plans}>
                    {(p) => (
                      <tr classList={{ 'ta-yours': p.id === 'once' }}>
                        <th scope="row">
                          <span data-tip={PLANS[p.id].about}>{tl(PLANS[p.id].name)}</span>
                        </th>
                        <td class={tone(p.ret)}>{signedPct(p.ret)}</td>
                        <td class={tone(p.onPut)}>{signedPct(p.onPut)}</td>
                        <td class="ta-hide-md">{whole(p.put)}</td>
                        <td class="ta-hide-md">{signedPct(p.cost)}</td>
                        <td class="ta-hide-md">{whole((p.won / r().n) * 100)}</td>
                        <td data-tip={tlf('Worst single case: {0}. On average, the plan took {1} orders and paid {2} of the planned money in charges.', rupees((p.deepest / 100) * built()!.planned), p.orders.toFixed(0), `${p.charges.toFixed(2)}%`)}>{rupees((p.fall / 100) * built()!.planned)}</td>
                        <td class="ta-hide-md">{one(p.fallOnPut)}</td>
                        <Show when={held() === 'stop'}>
                          <td class="jr-hide-sm">{whole((p.stopped / r().n) * 100)}</td>
                        </Show>
                        <td class="jr-hide-sm" data-tip={p.ci90 ? tlf('90% confidence range: {0} to {1} points', points(p.ci90[0]), points(p.ci90[1])) : undefined}>
                          {p.verdict ? `${points(p.gap)} · ${tl(RETURN[p.verdict])}` : '–'}
                        </td>
                        <td class="jr-hide-sm" data-tip={p.fallCi90 ? tlf('90% confidence range: {0} to {1} points', points(p.fallCi90[0]), points(p.fallCi90[1])) : undefined}>
                          {p.fallVerdict ? `${points(p.fallGap)} · ${tl(RISK[p.fallVerdict])}` : '–'}
                        </td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
            <ul class="ta-notes">
              <li>{tlf('{0} cases are old enough for this; {1} are younger and left out whole, however they stand, as counting only those already stopped would make it look worse.', r().n, r().young)}</li>
              <li>{tl('Zerodha takes no fixed sum on a delivery buy, only about ₹15 on a day you sell: forty small buys cost about what one large one does.')}</li>
              <li>{tl('Shares are counted in fractions. A real order is whole shares, so a small daily buy of a high-priced stock cannot be made as here.')}</li>
              <Show when={on() === 'own'}>
                <li>{tl('These are stocks you picked, on days you picked. The uptrend starts are the wider test.')}</li>
              </Show>
            </ul>
          </Show>
        )}
      </Show>
    </>
  );
}

// ---------------------------------------------------------------- uptrends

export function Uptrends(props: { t: Trends }) {
  const [end, setEnd] = createSignal<'cross' | 'fall30'>(readPref(END) === 'fall30' ? 'fall30' : 'cross');
  const r = () => props.t.readings.find((x) => x.id === end())!;
  const findings = createMemo(() => trendFindings(props.t));
  const groups = (): [string, TrendRow][] => [['All', r().all], ...RISES.map((n, i): [string, TrendRow] => [n, r().rises[i]!])];
  const middle = (x: TrendRow) => (x.middle === null ? (x.n ? tl('not reached') : '–') : months(x.middle)!.toFixed(1));
  const kinds = (): [string, Pulls][] => [['Lasted 12 months or more', r().long], ['Failed before', r().failed]];
  return (
    <>
      <p class="ta-about">
        {tlf('You say a new uptrend generally runs for one to two years with pullbacks in between. Tested on {0} companies listed on NSE, {1} with enough prices: {2} starts, {3} to {4}. A start is the first close at a 52-week high with the 50-day average over a rising 200-day, none such in the 126 sessions before, in a liquid stock; it is bought at the next open.', props.t.stocks.toLocaleString('en-IN'), props.t.known.toLocaleString('en-IN'), props.t.starts.toLocaleString('en-IN'), props.t.from ? dayText(props.t.from) : '–', props.t.to ? dayText(props.t.to) : '–')}
      </p>
      <section class="ta-box" aria-label={tl('In short')}>
        <ul class="ta-found ta-trend-said">
          <For each={findings()}>{(f) => <li>{say(f)}</li>}</For>
        </ul>
      </section>
      <Show when={props.t.starts}>
        <div class="ta-span">
          <span>{tl('A trend lasts')}</span>
          <Segmented items={(Object.keys(ENDS) as ('cross' | 'fall30')[]).map((id) => ({ id, label: tl(ENDS[id].name), tip: ENDS[id].about }))} value={end()} onChange={(v) => (setEnd(v), writePref(END, v))} />
        </div>
        <div class="jr-scroll">
          <table class="jr-table ta-table ta-lasted">
            <thead>
              <tr>
                <Head tip="All trends first, then grouped by how far the stock had risen in the 252 sessions before the start">{tl('Still running after')}</Head>
                <Head tip="How many trends started">{tl('Trends')}</Head>
                <For each={MONTHS}>{(m) => <Head tip="Share of trends still running after this long. Trends that have not ended count for as long as they are known." hide={m === 3 || m === 18}>{tlf('{0} months', m)}</Head>}</For>
                <Head tip="Months until half the trends had ended">{tl('Middle length')}</Head>
              </tr>
            </thead>
            <tbody>
              <For each={groups()}>
                {([name, x]) => (
                  <tr classList={{ 'ta-yours': name === 'All' }}>
                    <th scope="row">{tl(name)}</th>
                    <td data-tip={tlf('{0} of these trends are still running', x.running)}>{x.n}</td>
                    <For each={MONTHS}>{(m, i) => <td class={m === 3 || m === 18 ? 'jr-hide-sm' : ''}>{whole(x.alive[i()])}</td>}</For>
                    <td>{middle(x)}</td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </div>
        <h4>{tl('What they gained')}</h4>
        <div class="jr-scroll">
          <table class="jr-table ta-table ta-gained">
            <thead>
              <tr>
                <Head tip="Includes only trends that started 2 or more years ago, so each has had time to play out">{tl('From the start price')}</Head>
                <Head tip="How many trends these figures cover">{tl('Trends')}</Head>
                <Head tip="The median result when the trend ended, sold at the next open. Trends still running use the latest close.">{tl('At the end')}</Head>
                <Head tip="The average result. A few very large gains pull it up." hide>{tl('Average')}</Head>
                <Head tip="The median gain at the highest close, known only in hindsight">{tl('At the peak')}</Head>
                <Head tip="Share of trends that closed up 50% or more before they ended">{tl('Gained 50%')}</Head>
                <Head tip="Share of trends that closed up 100% or more before they ended">{tl('100%')}</Head>
              </tr>
            </thead>
            <tbody>
              <For each={groups()}>
                {([name, x]) => (
                  <tr classList={{ 'ta-yours': name === 'All' }}>
                    <th scope="row">{tl(name)}</th>
                    <td>{x.old}</td>
                    <td class={tone(x.gain)}>{signedPct(x.gain)}</td>
                    <td class="jr-hide-sm">{signedPct(x.gainAvg)}</td>
                    <td>{signedPct(x.peak)}</td>
                    <td>{whole(x.half)}</td>
                    <td>{whole(x.double)}</td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </div>
        <h4>{tl('Pullbacks on the way')}</h4>
        <p class="ta-about">{tl('Falls of 5% or more from a highest close, before a new one. Which kind a trend is, is only known afterwards.')}</p>
        <div class="jr-scroll">
          <table class="jr-table ta-table ta-pulls">
            <thead>
              <tr>
                <Head tip="Trends grouped by how they turned out">{tl('Trend')}</Head>
                <Head tip="How many">{tl('Trends')}</Head>
                <Head tip="Share of trends that had a pullback of 5% or more and then made a new high" hide>{tl('Had one')}</Head>
                <Head tip="Pullbacks in the median trend, then the average number per year of trend">{tl('How many')}</Head>
                <Head tip="The median pullback. Half were this deep or deeper.">{tl('Depth')}</Head>
                <Head tip="One pullback in 4 was deeper than this" hide="md">{tl('Deepest 25%')}</Head>
                <Head tip="One pullback in 10 was deeper than this">{tl('Deepest 10%')}</Head>
                <Head tip="Sessions to recover from the old high to a new one: the median, then the level that 1 in 10 exceeded" hide>{tl('Sessions')}</Head>
                <Head tip="The median final fall, which ended the trend and was never recovered" hide="md">{tl('Last fall')}</Head>
              </tr>
            </thead>
            <tbody>
              <For each={kinds()}>
                {([name, x]) => (
                  <tr>
                    <th scope="row">{tl(name)}</th>
                    <td>{x.trends}</td>
                    <td class="jr-hide-sm">{whole(x.any)}</td>
                    <td>{x.middle === null ? '–' : tlf('{0} · {1} a year', one(x.middle, ''), one(x.aYear, ''))}</td>
                    <td>{one(x.depth?.[0])}</td>
                    <td class="ta-hide-md">{one(x.depth?.[1])}</td>
                    <td>{one(x.depth?.[2])}</td>
                    <td class="jr-hide-sm">{x.days ? `${Math.round(x.days[0])} · ${Math.round(x.days[1])}` : '–'}</td>
                    <td class="ta-hide-md">{one(x.last)}</td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </div>
        <h4>{tl('What a first stop would have done')}</h4>
        <div class="jr-scroll">
          <table class="jr-table ta-table ta-stops">
            <thead>
              <tr>
                <Head tip="Sells at the next open after a close this far below">{tl('Stop')}</Head>
                <Head tip="Of the trends that lasted 12 months, how many this stop sold during that time. Lower is better.">{tl('Good trends sold')}</Head>
                <Head tip="Of the trends that failed, how many this stop sold before they ended. Higher is better.">{tl('Failed ones cut')}</Head>
                <Head tip="The average result of failed trends with this stop">{tl('Failed, with it')}</Head>
                <Head tip="The average result of failed trends held to the end with no stop" hide>{tl('Without')}</Head>
              </tr>
            </thead>
            <tbody>
              <For each={r().stops}>
                {(s) => (
                  <tr>
                    <th scope="row">{tlf(s.trail ? '{0}% under the highest close' : '{0}% under the start price', s.pct)}</th>
                    <td>{whole(s.sold)}</td>
                    <td>{whole(s.cut)}</td>
                    <td class={tone(s.with)}>{signedPct(s.with)}</td>
                    <td class={`jr-hide-sm ${tone(s.without)}`}>{signedPct(s.without)}</td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </div>
        <h4>{tl('The 12 months after, by how far it had already risen')}</h4>
        <div class="jr-scroll">
          <table class="jr-table ta-table ta-risen">
            <thead>
              <tr>
                <Head tip="How far the stock rose in the 252 sessions before the trend started">{tl('The year before')}</Head>
                <Head tip="How many starts have 12 months of data after them">{tl('Starts')}</Head>
                <Head tip="The average move over the next 12 months, whether or not the trend lasted">{tl('Average')}</Head>
                <Head tip="The median move over the next 12 months">{tl('Middle')}</Head>
                <Head tip="The average move minus NIFTY 50’s over the same days, in percentage points" hide="md">{tl('Over NIFTY')}</Head>
                <Head tip="The gap over NIFTY compared with the group that had risen least, and whether the difference is clear" hide>{tl('Against the first')}</Head>
                <Head tip="The deepest fall from a high in the 12 months: the median, then the level that 1 in 10 exceeded">{tl('Deepest fall')}</Head>
                <Head tip="The median lowest close below the start price" hide="md">{tl('Under the start')}</Head>
                <Head tip="Whether these falls are deeper than in the group that had risen least" hide>{tl('Falls against the first')}</Head>
              </tr>
            </thead>
            <tbody>
              <For each={props.t.rises}>
                {(x, i) => (
                  <tr>
                    <th scope="row">{tl(RISES[i()]!)}</th>
                    <td>{x.n}</td>
                    <td class={tone(x.avg)}>{signedPct(x.avg)}</td>
                    <td class={tone(x.median)}>{signedPct(x.median)}</td>
                    <td class="ta-hide-md">{points(x.over)}</td>
                    <td class="jr-hide-sm">{x.verdict ? `${points(x.gap)} · ${tl(APART[x.verdict])}` : '–'}</td>
                    <td>{x.fall ? `${one(x.fall[0])} · ${one(x.fall[1])}` : '–'}</td>
                    <td class="ta-hide-md">{one(x.under)}</td>
                    <td class="jr-hide-sm">{x.fallVerdict ? `${points(x.fallGap)} · ${tl(APART[x.fallVerdict])}` : '–'}</td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </div>
        <h4>{tl('By the year they began')}</h4>
        <div class="jr-scroll">
          <table class="jr-table ta-table ta-begun">
            <thead>
              <tr>
                <Head tip="The year the trend started">{tl('Year')}</Head>
                <Head tip="How many trends started that year">{tl('Trends')}</Head>
                <Head tip="How many are still running. Their gains are not final." hide>{tl('Still running')}</Head>
                <Head tip="Share of trends still running after 12 months">{tlf('{0} months', 12)}</Head>
                <Head tip="Share of trends still running after 24 months">{tlf('{0} months', 24)}</Head>
                <Head tip="The median result when the trend ended, or so far if it is still running">{tl('At the end')}</Head>
                <Head tip="The median gain at the highest close">{tl('At the peak')}</Head>
                <Head tip="Share of trends that closed up 100% or more" hide>{tl('100%')}</Head>
              </tr>
            </thead>
            <tbody>
              <For each={r().years}>
                {([year, x]) => (
                  <tr>
                    <th scope="row">{year}</th>
                    <td>{x.n}</td>
                    <td class="jr-hide-sm">{x.running}</td>
                    <td>{whole(x.alive[2])}</td>
                    <td>{whole(x.alive[4])}</td>
                    <td class={tone(x.gain)}>{signedPct(x.gain)}</td>
                    <td>{signedPct(x.peak)}</td>
                    <td class="jr-hide-sm">{whole(x.double)}</td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </div>
        <ul class="ta-notes">
          <li>{tl('Only companies listed today are here. Those delisted since are missing, and they mostly fell first: trends look longer and gains larger than they were.')}</li>
          <li>{tl('Most of this history was a strong market, 2020 to 2024 above all. The rows by year show how much a trend’s length owes to when it began.')}</li>
          <li>{tlf('A trend not over yet counts as running for as long as it is known, never as ended. {0} are too young to be called lasting or failed. {1} starts came while the stock’s trend before was still running.', r().open, props.t.inside)}</li>
          <li>{tl('A stop here is what it would have sold, not what was then missed or bought again.')}</li>
        </ul>
      </Show>
    </>
  );
}
