/**
 * Edge Lab → Results of my entry and exit: the first line and the answers in
 * plain words, then the tables for the setup and the way in picked, the main
 * setup first. The figures are the run's (lib/my-entry, which has the words).
 */
import { createSignal, For, Show } from 'solid-js';
import { Segmented } from '../components/controls';
import { answers, type EntryAccount, type EntryPlan as Answer, type EntryRow, headline, notes, rowsOf, type SetupCount, type SetupId, SETUPS, type TriggerId, TRIGGERS, type WayId, WAYS } from '../lib/my-entry';
import { myEntryFileName, myEntryText } from '../lib/my-entry-export';
import { dayWords, INDICES, type Lists, points, type Word } from '../lib/studies';
import { tl, tlf } from '../lib/i18n';
import { signedPct } from '../lib/trade-analytics';
import { say } from './exit-test-bits';
import { type Col, Fold, one, saveText, Table, tone, TornFold, whole } from './study-bits';

type Row = EntryRow & { id: string };
const num = (v: number) => v.toLocaleString('en-IN');
const FEWER: Record<Word, string> = { up: 'clearly more', down: 'clearly fewer', luck: 'could be luck', few: 'too few' };

/** Of breakouts alone. */
const LOW_FIRST: Col<Row> = { name: 'If the low came first', tip: 'The average result if a breakout day’s low came before your buy. Daily bars cannot show the order, and the figure to the left assumes it came after.', text: (r) => signedPct(r.kindRet) };
const RESULTS: readonly Col<Row>[] = [
  { name: 'Trades', tip: 'Every signal that could be bought, across all stocks', text: (r) => num(r.trades) },
  { name: 'Won', tip: 'Share of trades that made money', text: (r) => whole(r.all.won) },
  { name: 'Average win', tip: 'The average result of winning trades', text: (r) => signedPct(r.gain) },
  { name: 'Average loss', tip: 'The average result of losing trades', text: (r) => signedPct(r.loss) },
  { name: 'Average', tip: 'The average result of all trades, after costs', text: (r) => signedPct(r.all.ret), sign: (r) => r.all.ret },
  LOW_FIRST,
  { name: 'Random day', tip: 'The result of the same exit when buying the same strong stocks on a random day in the same weeks', text: (r) => signedPct(r.random.ret), sign: (r) => r.random.ret },
  { name: 'Against a random day', tip: 'Performance over NIFTY per year in the market, minus the same figure for random days, and whether the gap is clear', gap: (r) => r.againstRandom },
  { name: 'Over NIFTY a year', tip: 'Performance over NIFTY per year in the market. A verdict is given only for the main setup.', gap: (r) => r.nifty },
  { name: 'Costs', tip: 'Charges and slippage, already included in the average', text: (r) => one(r.cost) },
];
const ENDINGS: readonly Col<Row>[] = [
  { name: 'Stopped', tip: 'Share of trades sold by the initial stop', text: (r) => whole(r.stopped) },
  { name: 'In 5 sessions', tip: 'Share of all trades stopped out within the first 5 sessions', text: (r) => whole(r.soon) },
  { name: 'Random day', tip: 'Share of random-day trades stopped out within the first 5 sessions', text: (r) => whole(r.randomSoon) },
  { name: 'Difference', tip: 'The gap from random days in percentage points, and whether it is clear. A verdict is given only for the main setup’s tight stops.', text: (r) => (r.sooner ? `${points(r.sooner.gap)} · ${tl(FEWER[r.sooner.verdict])}` : '–') },
  { name: 'Then +40%', tip: 'Of the trades stopped out, how many were up more than 40% within the next 12 months', text: (r) => whole(r.missed) },
  { name: 'Random day', tip: 'The same figure for random-day trades that were stopped out', text: (r) => whole(r.randomMissed) },
  { name: 'Reached +40%', tip: 'Share of trades that were up 40% while held', text: (r) => whole(r.hit40) },
  { name: 'Given back', tip: 'The median share of the best gain that was lost by the last sale. Covers sold trades that had been up 20% or more.', text: (r) => whole(r.back) },
  { name: 'Not known', tip: 'Breakout trades stopped out on the day of the buy, when the low may have come first. The second figure is the 5-session stop-out rate if it did.', text: (r) => (r.kindSoon === null ? '–' : `${one(r.unsure)} · ${whole(r.kindSoon)}`) },
  { name: 'Worst', tip: 'The worst result from a single trade', text: (r) => signedPct(r.worst) },
];
const SIDES: readonly Col<Row>[] = (['before', 'after'] as const).flatMap((k): Col<Row>[] => [
  { name: k === 'before' ? 'Before: trades' : 'After: trades', tip: 'Number of trades, split by the date bought', text: (r) => num(r[k].n) },
  { name: 'Average', tip: 'The average result after costs', text: (r) => signedPct(r[k].ret), sign: (r) => r[k].ret },
  { name: 'Won', tip: 'Share of trades that made money', text: (r) => whole(r[k].won) },
  { name: 'Over NIFTY a year', tip: 'Performance over NIFTY per year in the market', text: (r) => points(r[k].aYear), sign: (r) => r[k].aYear },
]);
const COUNTS: readonly Col<SetupCount>[] = [
  { name: 'Signals', tip: 'The first close that met the setup, counted once per stock every 20 sessions', text: (s) => num(s.signals) },
  { name: 'Stocks', tip: 'How many different stocks were bought', text: (s) => num(s.stocks) },
  { name: 'At the next open', tip: 'Trades bought at the next open', text: (s) => num(s.inside) },
  { name: 'On a breakout', tip: 'Trades bought when price broke above the setup’s high within 10 sessions', text: (s) => num(s.breakout) },
  { name: 'Its low is under', tip: 'The median distance from the price paid down to the setup’s low: for buys at the next open, then on a breakout', text: (s) => `${one(s.distance[0])} · ${one(s.distance[1])}` },
  { name: 'Over 10% away', tip: 'Trades left out of the row that uses the setup’s low as the stop: for buys at the next open, then on a breakout', text: (s) => `${num(s.tooWide[0])} · ${num(s.tooWide[1])}` },
];

export function EntryPlan(props: { p: Answer }) {
  const p = () => props.p;
  const [setup, setSetup] = createSignal<SetupId>('main');
  const [trigger, setTrigger] = createSignal<TriggerId>('inside');
  const [part, setPart] = createSignal<'later' | 'whole'>('later');
  const [risk, setRisk] = createSignal(1);
  const [saved, setSaved] = createSignal(false);
  const rows = (): Row[] => rowsOf(p(), setup(), trigger()).map((r) => ({ ...r, id: r.exit }));
  const name = (r: { id: string }) => WAYS[r.id as WayId].name;
  const about = (r: { id: string }) => WAYS[r.id as WayId].about;
  const lists = (a: EntryAccount): Lists => a[part()];
  const ways = () => <Segmented items={(Object.keys(TRIGGERS) as TriggerId[]).map((id) => ({ id, label: tl(TRIGGERS[id].name), tip: TRIGGERS[id].about }))} value={trigger()} onChange={setTrigger} />;
  const pick = () => (
    <div class="el-row">
      <label class="el-field">
        {tl('Setup')}
        <select class="el-sel" value={setup()} onChange={(e) => setSetup(e.currentTarget.value as SetupId)}>
          <For each={Object.keys(SETUPS) as SetupId[]}>{(s) => <option value={s}>{tl(SETUPS[s].name)}</option>}</For>
        </select>
      </label>
      {ways()}
    </div>
  );
  const account: readonly Col<EntryAccount & { id: string }>[] = [
    { name: 'A year', tip: 'The median yearly return across all orders in which the signals could be taken', text: (a) => signedPct(lists(a).aYear[1]), sign: (a) => lists(a).aYear[1] },
    { name: 'Orders', tip: 'The range of yearly returns. 1 order in 20 did worse than the first figure, and 1 in 20 did better than the second.', text: (a) => `${signedPct(lists(a).aYear[0])} to ${signedPct(lists(a).aYear[2])}` },
    { name: 'Ahead of NIFTY', tip: 'Share of signal orders that made more than NIFTY 50', text: (a) => whole(lists(a).ahead) },
    { name: 'Worst fall', tip: 'The largest fall from a high: the median order, the 95th of 100, and the worst of all', text: (a) => `${one(lists(a).fall[1])} · ${one(lists(a).fall[2])} · ${one(lists(a).worstFall)}` },
    { name: 'In one stock', tip: 'The median position size as a share of the account, capped at one fifth', text: (a) => whole(a.size) },
    { name: 'Risk taken', tip: 'How much of the account is at risk if price hits the stop exactly', text: (a) => `${a.taken.toFixed(2)}%` },
    { name: 'Trades a year', tip: 'Closed', text: (a) => String(Math.round(lists(a).tradesAYear)) },
    { name: 'Invested', tip: 'Average share of the money invested in stocks', text: (a) => whole(lists(a).invested) },
  ];
  return (
    <div class="el-results sp">
      <div class="el-head">
        <b>{tl('My entry and exit')}</b>
        <span class="el-dim">{tlf('{0} to {1} · every signal on {2} stocks', dayWords(p().from), dayWords(p().to), num(p().stocks))}</span>
        <span class="grow" />
        <button class="el-btn" data-tip="Save this result and all its tables to your computer as one file" onClick={() => (saveText(myEntryFileName(p()), (made, version) => myEntryText(p(), made, version)), setSaved(true))}>
          {tl(saved() ? 'Saved' : 'Export')}
        </button>
      </div>
      <section class="el-verdict sp-head warn" aria-label={tl('In short')}>
        <p class="sp-first">{say(headline(p()))}</p>
        <ol class="sp-said">
          <For each={answers(p())}>
            {(a) => (
              <li>
                <b>{tl(a.title)}.</b> {say(a.say)}
              </li>
            )}
          </For>
        </ol>
      </section>
      <Fold title="Setup, way in and exit" open>
        {pick()}
        <p class="el-dim sp-note">{`${tl(SETUPS[setup()].about).replace(/\.$/, '')}. ${tl(TRIGGERS[trigger()].about).replace(/\.$/, '')}.`}</p>
        <Table class="xe-results" first="Exit" rows={rows()} name={name} about={about} cols={trigger() === 'breakout' ? RESULTS : RESULTS.filter((c) => c !== LOW_FIRST)} />
      </Fold>
      <Fold title="How the trades ended">
        {pick()}
        <Table class="xe-endings" first="Exit" rows={rows()} name={name} about={about} cols={ENDINGS} />
      </Fold>
      <Fold title="How many signals, stocks and trades">
        <Table class="xe-counts" first="Setup" rows={p().setups} name={(s) => SETUPS[s.id].name} about={(s) => SETUPS[s.id].about} marked={(s) => s.id === 'main'} cols={COUNTS} />
      </Fold>
      <Fold title="Before and after the date already looked at">
        {pick()}
        <p class="el-dim sp-note">{tlf('Before and after {0}. A trade begun before it counts there whole.', dayWords(p().split))}</p>
        <Table class="xe-sides" first="Exit" rows={rows()} name={name} about={about} cols={SIDES} />
      </Fold>
      <Fold title="The main setup as an account">
        <div class="el-row">
          {ways()}
          <Segmented
            items={[
              { id: 'later' as const, label: tl('The later part'), tip: `Start a new account on ${dayWords(p().split)}` },
              { id: 'whole' as const, label: tl('All years'), tip: 'Start the account at the first trade' },
            ]}
            value={part()}
            onChange={setPart}
          />
          <Segmented items={[1, 0.5].map((r) => ({ id: String(r), label: tlf('Risk {0}%', r), tip: 'Risk this much of the account on each position, with no more than one fifth in one stock' }))} value={String(risk())} onChange={(v) => setRisk(Number(v))} />
        </div>
        <Table class="xe-accounts" first="Exit" rows={p().accounts.filter((a) => a.risk === risk() && a.trigger === trigger()).map((a) => ({ ...a, id: a.exit }))} name={name} about={about} cols={account}>
          <For each={p().indices.filter((i) => i[part()])}>
            {(i) => (
              <tr class="sp-control">
                <th scope="row">{INDICES[i.id]}</th>
                <td class={tone(i[part()]!.aYear)}>{signedPct(i[part()]!.aYear)}</td>
                <td>–</td>
                <td>–</td>
                <td>{one(i[part()]!.fall)}</td>
                <For each={[1, 2, 3, 4]}>{() => <td>–</td>}</For>
              </tr>
            )}
          </For>
        </Table>
      </Fold>
      <TornFold torn={p().torn} trades={p().leftOut} />
      <Show when={notes(p())}>
        {(l) => (
          <Fold title="How it was tested, and what it cannot tell">
            <ul class="sp-notes">
              <For each={l()}>{(n) => <li>{tl(n)}</li>}</For>
            </ul>
          </Fold>
        )}
      </Show>
    </div>
  );
}

export default EntryPlan;
