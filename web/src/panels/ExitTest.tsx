/**
 * Holdings → Analytics → Exit test. First the owner's own buys, each replayed
 * with a fixed list of simple exits: at equal money and with his real money,
 * set against what he did, with what a few lucky or bad positions weigh. Then
 * ways to build a position (./ExitTrends), then his observation on weekly RSI, a
 * second and third time at 80, put to every stock the server has, and how long
 * uptrends last. The figures are the server's (lib/exit-test); this
 * says them and what they cannot say.
 */
import { createEffect, createMemo, createSignal, For, on, Show } from 'solid-js';
import { Segmented } from '../components/controls';
import { type Exits, exitFindings, GROUPS, type Group, type Outcome, type Report, RSI_VERDICT, rsiFindings, type RsiStudy, type RsiTest, type RuleId, RULES, SPANS, VERDICT, WHY } from '../lib/exit-test';
import { type Asked, exitsAsked, loadExitTest, studyAsked, trendsAsked } from '../lib/exit-test-store';
import { tl, tlf } from '../lib/i18n';
import { readPref, writePref } from '../lib/prefs';
import { signedPct } from '../lib/trade-analytics';
import { money, tone } from '../lib/trade-journal';
import { contextAsked, tradebook } from '../lib/tradebook-store';
import { doc, marketOf as marketShown, setPanelTimeframe, targetChart } from '../workspace/store';
import { Head, points, say, Waiting } from './exit-test-bits';
import { Building, Uptrends } from './ExitTrends';
import { type Column, dayText, type MarketOf, rupees, SortTable, Stock } from './trade-analytics-bits';

const READING = 'trade-analytics-exit-money';
const RULE = 'trade-analytics-exit-rule';
const INK: Record<string, string> = { better: 'pos', worse: 'neg', luck: '', few: '', no: '' };

export function ExitTest(props: { active: string; open(market: string): void; marketOf: MarketOf }) {
  const here = () => contextAsked().state !== 'browser';
  createEffect(on([tradebook, here], () => void (here() && tradebook().length && loadExitTest(tradebook()))));
  const value = <T,>(a: Asked<T>) => (a.state === 'ok' ? a.value : null);
  return (
    <Show when={here()} fallback={<div class="jr-empty">{tl('This is worked out on the owner’s own server from its prices: sign in there to see it.')}</div>}>
      <section class="ta-groups" aria-label={tl('Your own buys')}>
        <h4>{tl('Your own buys, with other exits')}</h4>
        <Show when={value(exitsAsked())} fallback={<Waiting of={exitsAsked()} words={tl('Replaying your buys…')} />}>
          {(x) => <Own x={x()} active={props.active} open={props.open} marketOf={props.marketOf} />}
        </Show>
      </section>
      <section class="ta-groups ta-part ta-build" aria-label={tl('Ways to build a position')}>
        <h4>{tl('Ways to build a position')}</h4>
        <Building own={exitsAsked()} trends={trendsAsked()} />
      </section>
      <section class="ta-groups ta-part ta-rsi" aria-label={tl('Weekly RSI at 80 a second time')}>
        <h4>{tl('Your weekly RSI idea, on every stock')}</h4>
        <Show when={value(studyAsked())} fallback={<Waiting of={studyAsked()} words={tl('Reading every stock’s weekly prices. The first time after new prices this takes some seconds…')} />}>
          {(s) => <Weekly s={s()} own={value(exitsAsked())} active={props.active} open={props.open} />}
        </Show>
      </section>
      <section class="ta-groups ta-part ta-trends" aria-label={tl('How long uptrends last')}>
        <h4>{tl('How long uptrends last, on every stock')}</h4>
        <Show when={value(trendsAsked())} fallback={<Waiting of={trendsAsked()} words={tl('Reading every stock’s prices for its uptrends. The first time after new prices this takes some seconds…')} />}>
          {(t) => <Uptrends t={t()} />}
        </Show>
      </section>
    </Show>
  );
}

// ---------------------------------------------------------------- his own buys

function Own(props: { x: Exits; active: string; open(market: string): void; marketOf: MarketOf }) {
  const [reading, setReading] = createSignal<'equal' | 'real'>(readPref(READING) === 'real' ? 'real' : 'equal');
  const [rule, setRule] = createSignal<RuleId>((Object.keys(RULES) as RuleId[]).find((k) => k !== 'yours' && k === readPref(RULE)) ?? 'stop15');
  const r = () => props.x.net;
  const n = () => props.x.positions.length;
  const findings = createMemo(() => exitFindings(props.x, r()));
  const own = () => r().rules[0]!;
  const waited = () => r().rules.slice(1).map((q) => ({ q, name: tl(RULES[q.id].name) })).filter(({ q }) => q.waited || q.asked);
  const name = (q: Report) => (
    <th scope="row">
      <span data-tip={RULES[q.id].about}>{tl(RULES[q.id].name)}</span>
    </th>
  );
  const rows = createMemo(() => {
    const at = r().rules.findIndex((q) => q.id === rule());
    return props.x.positions.map((p, i) => ({ ...p, his: r().outcomes[i]![0]!, its: r().outcomes[i]![at]! }));
  });
  type Row = Exits['positions'][number] & { his: Outcome; its: Outcome };
  const columns = createMemo((): Column<Row>[] => {
    const real = reading() === 'real';
    const of = (o: Outcome) => (real ? o.rs : o.pct);
    const text = (v: number) => (real ? money(v) : signedPct(v));
    return [
      { key: 'symbol', label: 'Stock', tip: 'Click a stock to open its chart', text: true, value: (p) => p.symbol, cell: (p) => <Stock symbol={p.symbol} market={props.marketOf(p)} open={props.open} /> },
      { key: 'entry', label: 'Bought', tip: 'The date of your first buy', value: (p) => p.entry, cell: (p) => dayText(p.entry) },
      { key: 'his', label: 'Yours', tip: 'Your actual result. Shares you still hold are valued at the latest close.', value: (p) => of(p.his), cell: (p) => text(of(p.his)), tone: (p) => tone(of(p.his)) },
      { key: 'its', label: 'Under the rule', tip: 'What the selected rule would have made', value: (p) => of(p.its), cell: (p) => text(of(p.its)), tone: (p) => tone(of(p.its)) },
      { key: 'gap', label: 'Difference', tip: 'The rule’s result minus yours', value: (p) => of(p.its) - of(p.his), cell: (p) => (real ? money(of(p.its) - of(p.his)) : points(of(p.its) - of(p.his))), tone: (p) => tone(of(p.its) - of(p.his)) },
      { key: 'left', label: 'You left', tip: 'The date of your last sale. Empty if you still hold the stock.', hide: 'md', value: (p) => p.his.sold, cell: (p) => (p.his.sold ? dayText(p.his.sold) : <span class="dim">{tl('held')}</span>) },
      { key: 'sold', label: 'Rule sold', tip: 'The day the rule would have sold at the open, and why', hide: true, value: (p) => p.its.sold, cell: (p) => (p.its.sold ? `${dayText(p.its.sold)}${p.its.why ? ` · ${tl(WHY[p.its.why])}` : ''}` : <span class="dim">{p.its.asked ? tl('at the next open') : tl('held')}</span>) },
    ];
  });
  const left = () => {
    const l = props.x.left;
    const of: [number, string][] = [
      [l.parked, 'cash parked in funds: {0}'],
      [l.action, 'held through a rights issue or demerger that moved the price: {0}'],
      [l.jump, 'an unexplained fall of almost half or more in a day since you bought: {0}'],
      [l.none, 'no prices here from the day you bought: {0}'],
      [l.scale, 'the price you paid does not match the chart: {0}'],
    ];
    return of.filter(([k]) => k).map(([k, t]) => tlf(t, k));
  };
  return (
    <Show when={n()} fallback={<div class="jr-empty">{tl('No delivery position here has prices to replay.')}</div>}>
      <p class="ta-about">
        {tlf('Your {0} delivery positions since {1}, {2} of them still open, each sold by a rule instead of by you. A rule looks at closing prices and sells at the next day’s open, {3}% under it, after your charges; a stop the price jumped over is filled at that open. What no rule sold is at the latest close, {4}. Nothing is bought again.', n(), dayText(props.x.from!), props.x.open, props.x.slippagePct, dayText(props.x.asOf!))}
      </p>
      <section class="ta-box" aria-label={tl('In short')}>
        <ul class="ta-found ta-exit-said">
          <For each={findings()}>{(f) => <li>{say(f)}</li>}</For>
          <li>{tl('Your buys came in clusters, many on the same days or on one theme, so they are fewer separate tries than they look; and these are results on buys already made, not a promise for the next ones.')}</li>
        </ul>
      </section>
      <div class="ta-span">
        <Segmented
          items={[
            { id: 'equal' as const, label: tl('Your picks, equal money'), tip: 'Test each position as one buy on your first day, with no adding. Every position counts equally.' },
            { id: 'real' as const, label: tl('Your real money'), tip: 'Test the lots you actually bought, in rupees. Lots bought after a rule’s exit are left out.' },
          ]}
          value={reading()}
          onChange={(v) => (setReading(v), writePref(READING, v))}
        />
      </div>
      <Show
        when={reading() === 'real'}
        fallback={
          <div class="jr-scroll">
            <table class="jr-table ta-table ta-exits">
              <thead>
                <tr>
                  <Head tip="The exits stay in this order and are not ranked by result">{tl('Exit')}</Head>
                  <Head tip="The average result, with every position counted equally">{tl('Average')}</Head>
                  <Head tip="The median result. Half the positions did better and half did worse." hide>{tl('Middle')}</Head>
                  <Head tip="Share of positions that made money">{tl('Won')}</Head>
                  <Head tip="The average winning position and the average losing one" hide>{tl('Gain / loss')}</Head>
                  <Head tip="The worst result from a single position" hide="md">{tl('Worst')}</Head>
                  <Head tip="Average calendar days held. A shorter hold frees up money for other trades, but that benefit is not counted here." hide>{tl('Days')}</Head>
                  <Head tip="The average result minus NIFTY 50’s over the same days, in percentage points" hide="md">{tl('Ahead of NIFTY')}</Head>
                  <Head tip="Of the positions this rule’s stop sold, how many later closed 25% or more above your first buy price" hide>{tl('Shaken out')}</Head>
                  <Head tip="The average difference from your own results, in percentage points per position">{tl('Against yours')}</Head>
                  <Head tip="Says whether the difference looks real rather than luck. It must hold after allowing for every exit tested, in both halves of your buys, and without relying on 3 positions.">{tl('Verdict')}</Head>
                </tr>
              </thead>
              <tbody>
                <For each={r().rules}>
                  {(q) => (
                    <tr classList={{ 'ta-yours': q.id === 'yours' }}>
                      {name(q)}
                      <td class={tone(q.avg)}>{signedPct(q.avg)}</td>
                      <td class={`jr-hide-sm ${tone(q.median)}`}>{signedPct(q.median)}</td>
                      <td>{`${Math.round((q.won / n()) * 100)}%`}</td>
                      <td class="jr-hide-sm">{`${signedPct(q.avgGain)} / ${signedPct(q.avgLoss)}`}</td>
                      <td class="ta-hide-md">{signedPct(q.worst, 0)}</td>
                      <td class="jr-hide-sm">{Math.round(q.days)}</td>
                      <td class="ta-hide-md">{points(q.ahead)}</td>
                      <td class="jr-hide-sm">{q.shaken === null ? '–' : tlf('{0} of {1}', q.shaken, q.byStop)}</td>
                      <td data-tip={q.ci90 ? tlf('90% confidence range: {0} to {1} points', points(q.ci90[0]), points(q.ci90[1])) : undefined}>{points(q.gap)}</td>
                      <td class={INK[q.verdict] ?? ''}>{q.verdict ? tl(VERDICT[q.verdict]) : '–'}</td>
                    </tr>
                  )}
                </For>
              </tbody>
            </table>
          </div>
        }
      >
        <div class="jr-scroll">
          <table class="jr-table ta-table ta-exits">
            <thead>
              <tr>
                <Head tip="The exits stay in this order and are not ranked by result">{tl('Exit')}</Head>
                <Head tip="Total profit or loss in rupees, on lots bought before the rule’s exit">{tl('Result')}</Head>
                <Head tip="What those lots cost" hide>{tl('Money in')}</Head>
                <Head tip="Profit or loss as a percent of the money invested">{tl('Of money in')}</Head>
                <Head tip="The cost of lots you bought on or after the day the rule sold. They are left out of all its results." hide="md">{tl('Later buys left out')}</Head>
                <Head tip="Of your 5 biggest winners in rupees, how many the rule sold before you did">{tl('Best 5 sold early')}</Head>
                <Head tip="What the rule made on those 5 winners, as a percent of what you made">{tl('Kept of them')}</Head>
                <Head tip={`Of your ${r().disasters} positions that ended down 50% or more, how many would have avoided that under the rule`} hide>{tl('−50% avoided')}</Head>
              </tr>
            </thead>
            <tbody>
              <For each={r().rules}>
                {(q) => (
                  <tr classList={{ 'ta-yours': q.id === 'yours' }}>
                    {name(q)}
                    <td class={tone(q.rs)}>{money(q.rs)}</td>
                    <td class="jr-hide-sm">{rupees(q.paid)}</td>
                    <td class={tone(q.rs)}>{signedPct(q.paid ? (q.rs / q.paid) * 100 : null)}</td>
                    <td class="ta-hide-md">{q.later ? tlf('{0} in {1}', rupees(q.later), q.laterPositions) : '–'}</td>
                    <td>{q.id === 'yours' ? '–' : tlf('{0} of {1}', q.topEarly, r().top.length)}</td>
                    <td>{q.id === 'yours' || q.topKept === null ? '–' : `${Math.round(q.topKept)}%`}</td>
                    <td class="jr-hide-sm">{q.id === 'yours' || !r().disasters ? '–' : tlf('{0} of {1}', q.saved, r().disasters)}</td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </div>
      </Show>
      <h4>{tl('Does it hold up?')}</h4>
      <p class="ta-about">{tl('A few positions can make a rule look good or bad. Here is each without its own three largest losses, and without its three largest gains, and over the first and the second half of your buys. A rule worth trusting looks alike in all four.')}</p>
      <div class="jr-scroll">
        <table class="jr-table ta-table ta-steady">
          <thead>
            <tr>
              <Head tip="The same exits as in the table above">{tl('Exit')}</Head>
              <Head tip="The rule’s result without its 3 largest losses">{tl('Without 3 worst')}</Head>
              <Head tip="The rule’s result without its 3 largest gains">{tl('Without 3 best')}</Head>
              <Head tip="Result on the earlier half of your positions, with the difference from yours in brackets">{tl('First half')}</Head>
              <Head tip="Result on the later half of your positions, with the difference from yours in brackets">{tl('Second half')}</Head>
            </tr>
          </thead>
          <tbody>
            <For each={r().rules}>
              {(q) => {
                const real = () => reading() === 'real';
                const cell = (p: Report['noLosses']) => (real() ? money(p.rs) : signedPct(p.avg));
                const half = (p: Report['noLosses'], mine: Report['noLosses']) => (q.id === 'yours' ? cell(p) : `${cell(p)} (${real() ? money(p.rs - mine.rs) : points(p.gap)})`);
                return (
                  <tr classList={{ 'ta-yours': q.id === 'yours' }}>
                    {name(q)}
                    <td>{cell(q.noLosses)}</td>
                    <td>{cell(q.noGains)}</td>
                    <td>{half(q.firstHalf, own().firstHalf)}</td>
                    <td>{half(q.secondHalf, own().secondHalf)}</td>
                  </tr>
                );
              }}
            </For>
          </tbody>
        </table>
      </div>
      <ul class="ta-notes">
        <li>{tl('A shorter hold frees the money sooner. What you might have made with it meanwhile is not counted, for or against any exit.')}</li>
        <li>{tl('Your real money: a rule holds every lot you bought until it sells all of them; your own part sales on the way are not made. The stop is always under your first buy price, not your average.')}</li>
        <Show when={waited().length}>
          <li>{tlf('Sales that could not be made at the next open, as the stock was locked at its lower limit all day or did not trade: {0}.', waited().map(({ q, name }) => `${name}: ${[q.waited ? tlf('{0} sold after waiting {1} sessions in all', q.waited, q.waitedSessions) : '', q.asked ? tlf('{0} not sold yet', q.asked) : ''].filter(Boolean).join(', ')}`).join('; '))}</li>
        </Show>
        <Show when={props.x.stale}>
          <li>{tlf('In stocks with no price here for days (suspended, delisted or renamed), valued at their last close: {0}. Holding them may have ended worse than it looks.', props.x.stale)}</li>
        </Show>
        <Show when={left().length}>
          <li>{tlf('Left out: {0}.', left().join('; '))}</li>
        </Show>
      </ul>
      <div class="ta-span">
        <label class="ta-since">
          {tl('Position by position, under')}
          <select class="jr-sel" value={rule()} onChange={(e) => (setRule(e.currentTarget.value as RuleId), writePref(RULE, e.currentTarget.value))}>
            <For each={r().rules.slice(1)}>{(q) => <option value={q.id}>{tl(RULES[q.id].name)}</option>}</For>
          </select>
        </label>
      </div>
      <SortTable class="ta-replayed" title={tl('Positions')} list={rows()} columns={columns()} first="entry" active={props.active} marketOf={props.marketOf} open={props.open} />
    </Show>
  );
}

// ---------------------------------------------------------------- weekly RSI

const SHOWN: readonly Group[] = ['first', 'second', 'strong2', 'third', 'strong3', 'same'];
const AGAINST = { strong: 'strong stocks, same weeks', firsts: 'all first times' } as const;

function Weekly(props: { s: RsiStudy; own: Exits | null; active: string; open(market: string): void }) {
  const [span, setSpan] = createSignal(1);
  const findings = createMemo(() => rsiFindings(props.s));
  const weeks = () => SPANS[span()]!;
  const signals = () => (['rsi2', 'rsi3'] as const).map((id) => props.own?.net.rules.find((q) => q.id === id)?.byRsi ?? 0);
  const tests = (list: readonly RsiTest[]) => list.filter((t) => t.weeks === weeks());
  /** The stock on the linked chart, a week a bar: an episode is seen whole. */
  const look = (symbol: string) => {
    const market = `index:${symbol}`;
    props.open(market);
    // The chart it opened on: the one last used, else the first now showing it.
    const last = targetChart();
    const chart = last && marketShown(last) === market ? last : Object.values(doc.panels).find((p) => p.type === 'chart' && marketShown(p) === market);
    if (chart) setPanelTimeframe(chart.id, '1w');
  };
  const gapRow = (t: RsiTest, judged: boolean) => (
    <tr classList={{ few: judged && t.verdict === 'few' }}>
      <th scope="row">{tlf(t.nth === 2 ? 'Second time against {0}' : 'Third time against {0}', tl(AGAINST[t.against]))}</th>
      <td>{t.n}</td>
      <td>{t.n ? points(t.gap) : '–'}</td>
      <td class="jr-hide-sm">{t.n && t.ci90 ? `${points(t.ci90[0])} … ${points(t.ci90[1])}` : '–'}</td>
      <td>{t.held === null ? '–' : points(t.held)}</td>
      <td class={judged ? (t.verdict === 'worse' ? 'neg' : '') : 'dim'}>{judged ? tl(RSI_VERDICT[t.verdict]) : tl('not judged')}</td>
    </tr>
  );
  const figures = (name: string, about: string, f: () => RsiStudy['groups']['first'][number] | undefined, sub = false) => (
    <tr classList={{ few: sub }}>
      <th scope="row">
        <span data-tip={about}>{tl(name)}</span>
      </th>
      <td>{f()?.n ?? 0}</td>
      <Show when={f()?.n} fallback={<For each={['', 'jr-hide-sm', '', 'jr-hide-sm', 'ta-hide-md', 'ta-hide-md']}>{(c) => <td class={c}>–</td>}</For>}>
        <td class={sub ? '' : tone(f()!.avg)}>{signedPct(f()!.avg)}</td>
        <td class="jr-hide-sm">{signedPct(f()!.median)}</td>
        <td class={sub ? '' : tone(f()!.over)}>{points(f()!.over)}</td>
        <td class="jr-hide-sm">{`${Math.round(f()!.up)}%`}</td>
        <td class="ta-hide-md">{signedPct(f()!.high)}</td>
        <td class="ta-hide-md">{signedPct(f()!.low)}</td>
      </Show>
    </tr>
  );
  return (
    <>
      <p class="ta-about">
        {tlf('You noticed that after weekly RSI passes 80 a first time it falls back while the price goes on rising, and that when it passes 80 again the price stalls. Tested on {0} companies listed on NSE, {1} of them liquid enough at some time, {2} to {3}. A stall is doing worse than otherwise, so what followed is set against strong stocks of the same weeks (RSI 70 to 80) and against every first time.', props.s.stocks.toLocaleString('en-IN'), props.s.liquid.toLocaleString('en-IN'), props.s.from ? dayText(props.s.from) : '–', props.s.to ? dayText(props.s.to) : '–')}
      </p>
      <section class="ta-box" aria-label={tl('In short')}>
        <ul class="ta-found ta-rsi-said">
          <For each={findings()}>{(f) => <li>{say(f)}</li>}</For>
          <Show when={props.own}>
            <li>{tlf('In your own positions above, the second time sold {0} and the third {1}: far too few to test the idea on them alone.', signals()[0]!, signals()[1]!)}</li>
          </Show>
        </ul>
      </section>
      <div class="ta-span">
        <span>{tl('What followed over')}</span>
        <Segmented items={SPANS.map((w, i) => ({ id: String(i), label: tlf('{0} weeks', w), tip: `The ${w * 5} trading days starting at the next open after that week’s close` }))} value={String(span())} onChange={(v) => setSpan(Number(v))} />
      </div>
      <div class="jr-scroll">
        <table class="jr-table ta-table ta-weekly">
          <thead>
            <tr>
              <Head tip="Time since the signal week closed, measured from the next day’s open">{tl('After')}</Head>
              <Head tip="How many cases are old enough to measure over this span">{tl('Times')}</Head>
              <Head tip="The average price move">{tl('Average')}</Head>
              <Head tip="The median move. Not shown for strong stocks, whose weekly figures are already averages." hide>{tl('Middle')}</Head>
              <Head tip="The average move minus NIFTY 50’s over the same days, in percentage points">{tl('Over NIFTY')}</Head>
              <Head tip="Share of cases that ended higher" hide>{tl('Up')}</Head>
              <Head tip="The average highest close within the span, known only in hindsight" hide="md">{tl('Highest')}</Head>
              <Head tip="The average lowest close within the span, known only in hindsight" hide="md">{tl('Lowest')}</Head>
            </tr>
          </thead>
          <tbody>
            <For each={SHOWN}>{(g) => figures(GROUPS[g].name, GROUPS[g].about, () => props.s.groups[g]?.[span()], g === 'same' || g === 'strong2' || g === 'strong3')}</For>
          </tbody>
        </table>
      </div>
      <h4>{tl('Does the price stall?')}</h4>
      <div class="jr-scroll">
        <table class="jr-table ta-table ta-stall">
          <thead>
            <tr>
              <Head tip="What the second time is compared with. A negative difference means it did worse.">{tl('Set against')}</Head>
              <Head tip="How many cases were compared">{tl('Times')}</Head>
              <Head tip="The average difference in performance over NIFTY, in percentage points">{tl('Difference')}</Head>
              <Head tip="90% confidence range for the difference. Weeks close together are treated as a group." hide>{tl('Range')}</Head>
              <Head tip={`The most recent 30% of the period on its own${props.s.split ? `, from ${dayText(props.s.split)}` : ''}. It must agree with the full result.`}>{tl('Latest part')}</Head>
              <Head tip="“Clearly worse” needs a result that luck would rarely produce, allowing for every test here, and agreement from the latest part">{tl('Verdict')}</Head>
            </tr>
          </thead>
          <tbody>
            <For each={tests(props.s.tests)}>{(t) => gapRow(t, true)}</For>
            <tr class="ta-side">
              <th scope="rowgroup" colspan="6">
                {tl('The one other setting tried: a second or third time within 13 weeks instead of 9')}
              </th>
            </tr>
            <For each={tests(props.s.widerGaps)}>{(t) => gapRow(t, false)}</For>
          </tbody>
        </table>
      </div>
      <Show when={props.s.years.length}>
        <h4>{tl('Second times by year')}</h4>
        <div class="jr-scroll">
          <table class="jr-table ta-table ta-by-year">
            <thead>
              <tr>
                <Head tip="The year of the second time">{tl('Year')}</Head>
                <Head tip="How many cases are old enough to measure over this span">{tl('Times')}</Head>
                <Head tip="Average result minus NIFTY 50’s, in percentage points">{tl('Second time')}</Head>
                <Head tip="Average for strong stocks in the same weeks, minus NIFTY 50">{tl('Strong stocks')}</Head>
                <Head tip="Average for first times in that year, minus NIFTY 50">{tl('First times')}</Head>
              </tr>
            </thead>
            <tbody>
              <For each={props.s.years}>
                {(y) => {
                  const v = () => y.spans[span()]!;
                  return (
                    <tr>
                      <th scope="row">{y.year}</th>
                      <td>{v()[0]}</td>
                      <td>{v()[0] ? points(v()[1]) : '–'}</td>
                      <td>{v()[0] ? points(v()[2]) : '–'}</td>
                      <td>{points(v()[3])}</td>
                    </tr>
                  );
                }}
              </For>
            </tbody>
          </table>
        </div>
      </Show>
      <Show when={props.s.examples.length}>
        <h4>{tl('The latest second times, to look at')}</h4>
        <div class="jr-scroll">
          <table class="jr-table ta-table ta-episodes">
            <thead>
              <tr>
                <Head tip="Click a stock to open its weekly chart">{tl('Stock')}</Head>
                <Head tip="The week of the first time, with its RSI">{tl('First time')}</Head>
                <Head tip="The week of the second time, with its RSI">{tl('Second time')}</Head>
                <Head tip="How much price moved between the first time and the second">{tl('Between')}</Head>
                <Head tip="The move from the next open after the second time, over the span selected above. Empty until that span is over.">{tl('After it')}</Head>
              </tr>
            </thead>
            <tbody>
              <For each={props.s.examples}>
                {(e) => (
                  <tr class="pick" onClick={() => look(e.symbol)}>
                    <th scope="row">
                      <button class="jr-sym" data-tip="Show this stock on a weekly chart" onClick={(ev) => (ev.stopPropagation(), look(e.symbol))}>
                        {e.symbol.replace(/_NS$/, '')}
                      </button>
                    </th>
                    <td>{`${dayText(e.first)} · ${e.firstRsi.toFixed(0)}`}</td>
                    <td>{`${dayText(e.second)} · ${e.secondRsi.toFixed(0)}`}</td>
                    <td class={tone(e.between)}>{signedPct(e.between)}</td>
                    <td class={tone(e.after[span()] ?? null)}>{signedPct(e.after[span()] ?? null)}</td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </div>
      </Show>
      <ul class="ta-notes">
        <li>{tl('Only companies listed today are here. Those delisted since are missing, and they mostly fell first: after every kind of week, prices look better than they were.')}</li>
        <li>{tl('A stock counts only in weeks it was liquid: ₹10 crore traded a day over 20 days and a price of ₹50 or more, by prices adjusted for later splits.')}</li>
        <li>{tl('RSI is Wilder’s over 14 completed weeks, as on the chart; the first needs 13 weeks without one at 80 before it.')}</li>
        <Show when={props.s.groups.second?.[span()]?.gone}>{(k) => <li>{tlf('{0} of the second times had no close for days by the end of this span: their last close is taken.', k())}</li>}</Show>
      </ul>
    </>
  );
}
