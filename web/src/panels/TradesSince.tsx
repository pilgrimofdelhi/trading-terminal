/**
 * Holdings → Analytics → Since a date: the trades whose first buy was on or after
 * a day the reader picks. What is booked and what the shares still held are worth
 * stand side by side, never as one record; each trade is set against NIFTY 50 over
 * its own days. Under them, whatever the date, every position well under its cost.
 */
import { createMemo, Show } from 'solid-js';
import { tl, tlf } from '../lib/i18n';
import { figuresOf, signedPct, type Kind, type Rounds } from '../lib/trade-analytics';
import type { Context } from '../lib/trade-context';
import { money, tone } from '../lib/trade-journal';
import { againstOf, type Against, holdingsOf, JUDGED, latestDay, type Holding, type NoWorth, sinceOf, WELL_UNDER, wellUnder } from '../lib/trade-views';
import { Card, type Column, dayText, type MarketOf, rupees, SortTable, Stock } from './trade-analytics-bits';
import { Trades } from './TradeList';

const WHY: Record<NoWorth, [string, string]> = {
  none: ['no price', 'No price is available for this stock, so its current value is unknown. It is not in any total.'],
  before: ['no close yet', 'There has been no close since you bought it. It is not in any total.'],
  old: ['no recent price', 'Its latest close is more than 10 days older than the market’s, so its current value is unknown. It is not in any total.'],
  doubt: ['to check', 'A rights issue, a demerger or a fall nothing explains moved its price while you held it, so its price alone does not say what you made; it is in no total'],
};

const points = (a: Against) => (a.avg === null || a.nifty === null ? '–' : `${signedPct(a.avg - a.nifty).replace('%', '')} ${tl('points')}`);

export function TradesSince(props: { rounds: Rounds; context: Context | null; since: string; kind: Kind; today: string; active: string; open(market: string): void; marketOf: MarketOf }) {
  const holdings = createMemo(() => holdingsOf(props.rounds, props.context, props.today));
  const s = createMemo(() => sinceOf(props.rounds, holdings(), props.since, props.kind));
  const figures = createMemo(() => figuresOf(s().closed));
  const closed = createMemo(() => againstOf(s().closed));
  const open = createMemo(() => againstOf(s().open.filter((h) => h.gain !== null)));
  const under = createMemo(() => wellUnder(holdings()));
  const asOf = () => latestDay(props.context);
  const priced = () => s().open.length - s().unpriced;
  const flag = (h: Holding) => (
    <Show when={h.why}>{(w) => <span class="jr-tag" data-tip={WHY[w()][1]}>{tl(WHY[w()][0])}</span>}</Show>
  );
  const columns: Column<Holding>[] = [
    {
      key: 'symbol',
      label: 'Stock',
      tip: 'Click a stock to open its chart',
      text: true,
      value: (h) => h.symbol,
      cell: (h) => (
        <>
          <Stock symbol={h.symbol} market={props.marketOf(h)} open={props.open} />
          {flag(h)}
        </>
      ),
    },
    { key: 'entry', label: 'Bought', tip: 'The date of the first buy', hide: true, value: (h) => h.entry, cell: (h) => dayText(h.entry) },
    { key: 'days', label: 'Days', tip: 'Calendar days since the first buy', value: (h) => h.days, cell: (h) => h.days },
    { key: 'cost', label: 'Cost', tip: 'What the shares you still hold cost, matched first in, first out and adjusted for splits', hide: true, value: (h) => h.cost, cell: (h) => rupees(h.cost) },
    { key: 'worth', label: 'Worth now', tip: 'The value of the shares you still hold, at the latest close', hide: true, value: (h) => h.worth, cell: (h) => (h.worth === null ? '–' : rupees(h.worth)) },
    { key: 'pct', label: 'Open %', tip: 'The gain or loss on shares you still hold, before charges. It is not final until you sell.', value: (h) => h.pct, cell: (h) => signedPct(h.pct), tone: (h) => tone(h.pct) },
    { key: 'gain', label: 'Open ₹', tip: 'The gain or loss on shares you still hold, in rupees before charges', value: (h) => h.gain, cell: (h) => money(h.gain), tone: (h) => tone(h.gain) },
    { key: 'nifty', label: 'NIFTY', tip: 'What NIFTY 50 returned on the same money, from your buy dates to the same close', hide: true, value: (h) => h.nifty, cell: (h) => signedPct(h.nifty) },
  ];
  const against = (a: Against) => (a.trades ? `${tlf('you {0}, NIFTY {1}', signedPct(a.avg), signedPct(a.nifty))} · ${tlf('{0} of {1} beat it', a.beat, a.trades)}` : tl('nothing to compare yet'));
  return (
    <>
      <p class="ta-about">
        {tlf('Counts each trade whose first buy was on or after {0}, whenever it ended.', dayText(props.since))}{' '}
        {tl('A position you began before that day and added to later belongs to its first buy, so it is not counted.')}
        <Show when={s().earlier}> {tlf('That leaves out {0}.', s().earlier)}</Show>
      </p>
      <Show when={s().closed.length + s().open.length} fallback={<div class="jr-empty">{tl('No trades of this kind started since then.')}</div>}>
        <Show when={s().closed.length < JUDGED}>
          <p class="ta-few" role="note">
            <b>{tl('Too few to judge.')}</b> {tlf('{0} closed since then; about {1} are needed before a record says much.', s().closed.length, JUDGED)}
          </p>
        </Show>
        <p class="ta-about">{tl('Trades cut quickly close first, so the closed ones alone make a short stretch look worse than it is; counting open gains as won would make it look better. So the two stand apart, and nothing open is final.')}</p>
        <div class="jr-cards ta-cards">
          <Card label={tl('Booked')} value={money(s().booked)} tone={tone(s().booked)} sub={[tlf('{0} closed', s().closed.length), ...(figures().partial ? [tlf('incl. {0} part sold', figures().partial)] : [])].join(' · ')} tip={props.rounds.charged ? 'Profit or loss on closed trades and part sales, after estimated charges' : 'Profit or loss on closed trades and part sales, before charges'} />
          <Show when={props.kind !== 'intraday'}>
            <Card label={tl('Open, not final')} value={priced() ? money(s().openGain) : '–'} tone={priced() ? tone(s().openGain) : 'flat'} sub={priced() ? tlf('{0} held, on {1} paid, at the close of {2}', priced(), rupees(s().openCost), dayText(asOf()!)) : tl('no prices for what is held')} tip="The gain or loss on shares you still hold at the latest close, before charges. It changes daily until you sell." />
            <Card label={tl('Together')} value={money(s().booked + s().openGain)} tone={tone(s().booked + s().openGain)} sub={s().unpriced ? tlf('without {0} held with no price', s().unpriced) : tl('booked and open')} tip="Booked and open results added together, as if you sold everything at the latest close" />
          </Show>
          <Card label={tl('Closed: win rate')} value={figures().winRate === null ? '–' : `${figures().winRate!.toFixed(0)}%`} sub={tlf('{0} of {1}', figures().wins, figures().trades)} tip="Win rate of closed trades and part sales only. Open positions are not counted." />
          <Show when={props.kind !== 'intraday'}>
            <Card label={tl('Closed against NIFTY')} value={points(closed())} tone={tone((closed().avg ?? 0) - (closed().nifty ?? 0))} sub={against(closed())} tip="The average closed delivery trade minus what NIFTY 50 returned on the same money over the same days. It shows how much came from your stock picks rather than the market. Intraday trades are not included." />
            <Card label={tl('Open against NIFTY')} value={points(open())} tone={tone((open().avg ?? 0) - (open().nifty ?? 0))} sub={against(open())} tip="The average open position minus what NIFTY 50 returned over the same days, at the latest close. It is not final." />
          </Show>
        </div>
        <SortTable class="ta-open" title={tl('Still open')} tip="Positions you started on or after that day, valued at the latest close" list={s().open} columns={columns} first="days" active={props.active} marketOf={props.marketOf} open={props.open} />
        <Trades title={tl('Closed and part sold')} list={s().closed} context={props.context} active={props.active} open={props.open} marketOf={props.marketOf} />
      </Show>
      <Show when={props.kind !== 'intraday'}>
        <SortTable class="ta-under" title={tl('Open and well under what you paid')} tip={`Every position you hold that is ${-WELL_UNDER}% or more below cost at the latest close, whenever you bought it. The oldest come first.`} list={under()} columns={columns} first="entry" up active={props.active} marketOf={props.marketOf} open={props.open} />
      </Show>
    </>
  );
}
