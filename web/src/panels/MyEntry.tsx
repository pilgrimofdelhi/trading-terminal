/**
 * Edge Lab → Results of my entry and exit: the first line and the answers in
 * plain words, then the tables for the setup and the way in picked, the main
 * setup first. The figures are the run's (lib/my-entry, which has the words).
 */
import { createSignal, For, Show } from 'solid-js';
import { Segmented } from '../components/controls';
import { answers, type EntryAccount, type EntryPlan as Answer, type EntryRow, headline, notes, rowsOf, type SetupCount, type SetupId, SETUPS, type TriggerId, TRIGGERS, type WayId, WAYS } from '../lib/my-entry';
import { myEntryFileName, myEntryText } from '../lib/my-entry-export';
import { dayWords, type Lists } from '../lib/my-exit';
import { tl, tlf } from '../lib/i18n';
import { INDICES, points, type Word } from '../lib/swing-plans';
import { signedPct } from '../lib/trade-analytics';
import { say } from './exit-test-bits';
import { type Col, Fold, one, saveText, Table, tone, TornFold, whole } from './swing-bits';

type Row = EntryRow & { id: string };
const num = (v: number) => v.toLocaleString('en-IN');
const FEWER: Record<Word, string> = { up: 'clearly more', down: 'clearly fewer', luck: 'could be luck', few: 'too few' };

/** Of breakouts alone. */
const LOW_FIRST: Col<Row> = { name: 'If the low came first', tip: 'A breakout’s average had the low of its day come before the buy: daily bars cannot say. The figure before counts it as after', text: (r) => signedPct(r.kindRet) };
const RESULTS: readonly Col<Row>[] = [
  { name: 'Trades', tip: 'Every signal that could be bought, on every stock', text: (r) => num(r.trades) },
  { name: 'Won', tip: 'How many of every 100 made money', text: (r) => whole(r.all.won) },
  { name: 'Average win', tip: 'Of those that made money', text: (r) => signedPct(r.gain) },
  { name: 'Average loss', tip: 'Of the rest', text: (r) => signedPct(r.loss) },
  { name: 'Average', tip: 'The average result after costs', text: (r) => signedPct(r.all.ret), sign: (r) => r.all.ret },
  LOW_FIRST,
  { name: 'Random day', tip: 'The same exit from a random day of the same strong stocks, in the same weeks', text: (r) => signedPct(r.random.ret), sign: (r) => r.random.ret },
  { name: 'Against a random day', tip: 'Over NIFTY for each year in the market, less the random days’, and whether that is clear', gap: (r) => r.againstRandom },
  { name: 'Over NIFTY a year', tip: 'For each year in the market; judged for the main setup alone', gap: (r) => r.nifty },
  { name: 'Costs', tip: 'Charges and slippage, already in the average', text: (r) => one(r.cost) },
];
const ENDINGS: readonly Col<Row>[] = [
  { name: 'Stopped', tip: 'Sold by the first stop', text: (r) => whole(r.stopped) },
  { name: 'In 5 sessions', tip: 'Stopped in the first five sessions, of all trades', text: (r) => whole(r.soon) },
  { name: 'Random day', tip: 'The same of the random days', text: (r) => whole(r.randomSoon) },
  { name: 'Difference', tip: 'Points of 100, and whether it is clear; judged for the main setup’s tight stops alone', text: (r) => (r.sooner ? `${points(r.sooner.gap)} · ${tl(FEWER[r.sooner.verdict])}` : '–') },
  { name: 'Then +40%', tip: 'Of the stop-outs, how many were over +40% within 12 months after', text: (r) => whole(r.missed) },
  { name: 'Random day', tip: 'The same of the random days', text: (r) => whole(r.randomMissed) },
  { name: 'Reached +40%', tip: 'While held', text: (r) => whole(r.hit40) },
  { name: 'Given back', tip: 'Of trades 20% up or more and sold: the part of the best gain gone at the last sale, the middle one', text: (r) => whole(r.back) },
  { name: 'Not known', tip: 'Bought during a breakout’s day and stopped on it by its low, which may have come before the buy; and the stop-outs in 5 sessions had it been so', text: (r) => (r.kindSoon === null ? '–' : `${one(r.unsure)} · ${whole(r.kindSoon)}`) },
  { name: 'Worst', tip: 'The worst single trade', text: (r) => signedPct(r.worst) },
];
const SIDES: readonly Col<Row>[] = (['before', 'after'] as const).flatMap((k): Col<Row>[] => [
  { name: k === 'before' ? 'Before: trades' : 'After: trades', tip: 'By the day bought', text: (r) => num(r[k].n) },
  { name: 'Average', tip: 'After costs', text: (r) => signedPct(r[k].ret), sign: (r) => r[k].ret },
  { name: 'Won', tip: 'How many of every 100 made money', text: (r) => whole(r[k].won) },
  { name: 'Over NIFTY a year', tip: 'For each year in the market', text: (r) => points(r[k].aYear), sign: (r) => r[k].aYear },
]);
const COUNTS: readonly Col<SetupCount>[] = [
  { name: 'Signals', tip: 'First closes of the setup, once in 20 sessions a stock', text: (s) => num(s.signals) },
  { name: 'Stocks', tip: 'Different ones bought', text: (s) => num(s.stocks) },
  { name: 'At the next open', tip: 'Trades', text: (s) => num(s.inside) },
  { name: 'On a breakout', tip: 'Trades over the setup’s high within ten sessions', text: (s) => num(s.breakout) },
  { name: 'Its low is under', tip: 'The setup’s low under the price paid, the middle one: at the next open, and on a breakout', text: (s) => `${one(s.distance[0])} · ${one(s.distance[1])}` },
  { name: 'Over 10% away', tip: 'Trades left out of the row with the setup’s stop: at the next open, and on a breakout', text: (s) => `${num(s.tooWide[0])} · ${num(s.tooWide[1])}` },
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
    { name: 'A year', tip: 'The middle order of the signals', text: (a) => signedPct(lists(a).aYear[1]), sign: (a) => lists(a).aYear[1] },
    { name: 'Orders', tip: 'One order in twenty made less than the first, one in twenty more than the second', text: (a) => `${signedPct(lists(a).aYear[0])} to ${signedPct(lists(a).aYear[2])}` },
    { name: 'Ahead of NIFTY', tip: 'How many of every 100 orders made more than NIFTY 50', text: (a) => whole(lists(a).ahead) },
    { name: 'Worst fall', tip: 'From a high: the middle order, the 95th of 100, and the worst of all', text: (a) => `${one(lists(a).fall[1])} · ${one(lists(a).fall[2])} · ${one(lists(a).worstFall)}` },
    { name: 'In one stock', tip: 'Part of the account in a position, the middle one; a fifth at the most', text: (a) => whole(a.size) },
    { name: 'Risk taken', tip: 'What that risks at the stop’s own price, percent of the account', text: (a) => `${a.taken.toFixed(2)}%` },
    { name: 'Trades a year', tip: 'Closed', text: (a) => String(Math.round(lists(a).tradesAYear)) },
    { name: 'Invested', tip: 'Part of the money in stocks, on average', text: (a) => whole(lists(a).invested) },
  ];
  return (
    <div class="el-results sp">
      <div class="el-head">
        <b>{tl('My entry and exit')}</b>
        <span class="el-dim">{tlf('{0} to {1} · every signal on {2} stocks', dayWords(p().from), dayWords(p().to), num(p().stocks))}</span>
        <span class="grow" />
        <button class="el-btn" data-tip="All of this and every table in one file, saved to your computer" onClick={() => (saveText(myEntryFileName(p()), (made, version) => myEntryText(p(), made, version)), setSaved(true))}>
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
        <p class="el-dim sp-note">{`${tl(SETUPS[setup()].about)}. ${tl(TRIGGERS[trigger()].about)}.`}</p>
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
              { id: 'later' as const, label: tl('The later part'), tip: `From ${dayWords(p().split)}, begun anew` },
              { id: 'whole' as const, label: tl('All years'), tip: 'From the first trade on' },
            ]}
            value={part()}
            onChange={setPart}
          />
          <Segmented items={[1, 0.5].map((r) => ({ id: String(r), label: tlf('Risk {0}%', r), tip: 'Of the account a position, unless a fifth of it in one stock is less' }))} value={String(risk())} onChange={(v) => setRisk(Number(v))} />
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
