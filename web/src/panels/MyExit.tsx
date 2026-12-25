/**
 * Edge Lab → Results of my exit plan: the first line and the answers in plain
 * words, then every table, folded but the first. The figures are the run's
 * (lib/my-exit, which has the words); this lays them out. Rows are always in
 * one order, never by how they did.
 */
import { createSignal, For, type JSX, Show } from 'solid-js';
import { Segmented } from '../components/controls';
import { answers, dayWords, ENTRY, type ExitPlan as Answer, headline, HIS, type Lists, nameOf, notes, OTHERS, type PlanAccount, type PlanRow, rowsOf, STOPS, WHENS, type When } from '../lib/my-exit';
import { exitPlanFileName, exitPlanText } from '../lib/my-exit-export';
import { tl, tlf } from '../lib/i18n';
import { type Gap, INDICES, points } from '../lib/swing-plans';
import { signedPct } from '../lib/trade-analytics';
import { say } from './exit-test-bits';
import { Against, Fold, one, saveText, Th, tone, whole } from './swing-bits';

interface Col<T> {
  name: string;
  tip: string;
  /** What the cell says, and its colour's figure; or a difference with its verdict. */
  text?(r: T): string;
  sign?(r: T): number | null | undefined;
  gap?(r: T): Gap | null;
}

function Table<T extends { id: string }>(props: { class: string; rows: readonly T[]; first: string; name(r: T): string; about?(r: T): string | undefined; marked?(r: T): boolean; cols: readonly Col<T>[]; children?: JSX.Element }) {
  return (
    <div class="el-scroll">
      <table class={`el-table ${props.class}`}>
        <thead>
          <tr>
            <Th tip="Always in this order, not by how they did">{tl(props.first)}</Th>
            <For each={props.cols}>{(c) => <Th tip={c.tip}>{tl(c.name)}</Th>}</For>
          </tr>
        </thead>
        <tbody>
          <For each={props.rows}>
            {(r) => (
              <tr classList={{ 'sp-control': props.marked?.(r) }}>
                <th scope="row" data-tip={props.about?.(r)}>
                  {tl(props.name(r))}
                </th>
                <For each={props.cols}>{(c) => (c.gap ? <Against g={c.gap(r)} /> : <td class={c.sign ? tone(c.sign(r)) : ''}>{c.text!(r)}</td>)}</For>
              </tr>
            )}
          </For>
          {props.children}
        </tbody>
      </table>
    </div>
  );
}

const about = (r: { id: string }) => OTHERS[r.id]?.about;
const stopName = (r: PlanRow) => `${/\d+$/.exec(r.id)![0]}% stop`;
const other = (r: { id: string }) => r.id in OTHERS;
const average: Col<PlanRow> = { name: 'Average', tip: 'The average result after costs, percent of the money put in', text: (r) => signedPct(r.all.ret), sign: (r) => r.all.ret };
const yearly: Col<PlanRow> = { name: 'Over NIFTY a year', tip: 'What the money made over NIFTY 50 for each year it was in the market, and whether that is clear', gap: (r) => r.nifty };

const RESULTS: readonly Col<PlanRow>[] = [
  { name: 'Won', tip: 'How many of every 100 made money', text: (r) => whole(r.all.won) },
  { name: 'Average win', tip: 'Of those that made money', text: (r) => signedPct(r.gain) },
  { name: 'Average loss', tip: 'Of the rest', text: (r) => signedPct(r.loss) },
  average,
  { name: 'Lists', tip: 'The average of a list of trades: one list in twenty did worse than the first, one in twenty better than the second', text: (r) => `${signedPct(r.lists[0])} to ${signedPct(r.lists[1])}` },
  { name: 'Costs', tip: 'Charges and slippage, already in the average', text: (r) => one(r.cost) },
  { name: 'Over NIFTY', tip: 'The average less NIFTY 50’s on the same days, in points', text: (r) => points(r.all.over), sign: (r) => r.all.over },
  yearly,
  { name: 'Over random stocks', tip: 'For each year in the market, against random liquid stocks bought the same days and sold the same way', gap: (r) => r.againstRandom },
];
const ENDINGS: readonly Col<PlanRow>[] = [
  { name: 'Stopped', tip: 'Sold by the first stop, of every 100', text: (r) => whole(r.stopped) },
  { name: 'Sessions to it', tip: 'From the buy to the stop, the middle one; 0 is the day bought', text: (r) => (r.wait === null ? '–' : String(Math.round(r.wait))) },
  { name: 'In 5 sessions', tip: 'Stopped in the first five sessions, the day bought the first; of all trades', text: (r) => whole(r.soon) },
  { name: 'Then +40%', tip: 'Of the stop-outs, how many were over +40% within 12 months after: what the stop missed', text: (r) => whole(r.missed) },
  { name: 'Reached +40%', tip: 'While held', text: (r) => whole(r.hit40) },
  { name: '+50%', tip: 'While held', text: (r) => whole(r.hit50) },
  { name: 'Losses in a row', tip: 'The longest run in a list of trades: the middle list, and the worst', text: (r) => `${Math.round(r.losing[0])} · ${r.losing[1]}` },
  { name: 'Stop and target', tip: 'Trades with a day that touched both: taken as the stop first', text: (r) => one(r.both) },
  { name: 'Worst', tip: 'The worst single trade', text: (r) => signedPct(r.worst) },
];
const BACK: readonly Col<PlanRow>[] = [
  { name: 'Were up 20%', tip: 'Trades, now sold, whose best gain was 20% or more', text: (r) => whole(r.big) },
  { name: 'Best gain', tip: 'Theirs, on average, by the day’s high', text: (r) => signedPct(r.best) },
  { name: 'Kept', tip: 'What those trades made, on average', text: (r) => signedPct(r.kept), sign: (r) => r.kept },
  { name: 'Given back', tip: 'Part of the best gain that was gone at the last sale: the middle trade. Over 100%: sold under the price paid', text: (r) => whole(r.back?.[0]) },
  { name: 'On average', tip: 'The same, averaged', text: (r) => whole(r.back?.[1]) },
  { name: 'Round trips', tip: 'Had been 20% up or more and still ended at a loss, of all trades', text: (r) => one(r.round) },
  { name: 'Against the 200-day', tip: 'For each year in the market, less the same trades sold under the 200-day average', gap: (r) => r.against200 },
];
const RULE: readonly Col<PlanRow>[] = [
  average,
  yearly,
  { name: 'Sold before +40%', tip: 'By the 50-day rule, of all trades', text: (r) => whole(r.early) },
  { name: 'Closed too early', tip: 'Of those, how many were over +40% within 12 months', text: (r) => whole(r.tooEarly) },
  { name: 'Round trips', tip: 'Had been 20% up or more and still ended at a loss, of all trades', text: (r) => one(r.round) },
  { name: 'Stopped', tip: 'Sold by the first stop', text: (r) => whole(r.stopped) },
  { name: 'Against your plan', tip: 'For each year in the market, less the 50-day rule from the buy with the same stop', gap: (r) => r.againstPlan },
];
const SIDES: readonly Col<PlanRow>[] = (['before', 'after'] as const).flatMap((k): Col<PlanRow>[] => [
  { name: k === 'before' ? 'Before: average' : 'After: average', tip: 'By the day bought', text: (r) => signedPct(r[k].ret), sign: (r) => r[k].ret },
  { name: 'Won', tip: 'How many of every 100 made money', text: (r) => whole(r[k].won) },
  { name: 'Over NIFTY', tip: 'A trade, in points', text: (r) => points(r[k].over), sign: (r) => r[k].over },
  { name: 'A year', tip: 'Over NIFTY 50 for each year in the market', text: (r) => points(r[k].aYear), sign: (r) => r[k].aYear },
]);

export function ExitPlan(props: { p: Answer }) {
  const p = () => props.p;
  const [part, setPart] = createSignal<'later' | 'whole'>('later');
  const [risk, setRisk] = createSignal(1);
  const [stop, setStop] = createSignal('5');
  const [saved, setSaved] = createSignal(false);
  const others = Object.keys(OTHERS);
  const plan = () => rowsOf(p(), STOPS.map((s) => `day${s}`));
  const beside = () => [...plan(), ...rowsOf(p(), others)];
  const lists = (a: PlanAccount): Lists => a[part()];
  const account: readonly Col<PlanAccount>[] = [
    { name: 'A year', tip: 'The middle list', text: (a) => signedPct(lists(a).aYear[1]), sign: (a) => lists(a).aYear[1] },
    { name: 'Lists', tip: 'One list in twenty made less than the first, one in twenty more than the second', text: (a) => `${signedPct(lists(a).aYear[0])} to ${signedPct(lists(a).aYear[2])}` },
    { name: 'Ahead of NIFTY', tip: 'How many of every 100 lists made more than NIFTY 50', text: (a) => whole(lists(a).ahead) },
    { name: 'Worst fall', tip: 'From a high: the middle list, the 95th of 100, and the worst of all', text: (a) => `${one(lists(a).fall[1])} · ${one(lists(a).fall[2])} · ${one(lists(a).worstFall)}` },
    { name: 'In one stock', tip: 'Part of the account in a position; a fifth at the most', text: (a) => whole(a.size) },
    { name: 'Risk taken', tip: 'What that risks at the stop’s own price, percent of the account', text: (a) => `${a.taken.toFixed(2)}%` },
    { name: 'Lost at a stop', tip: 'What a stop-out took from the account on average, with gaps and costs', text: (a) => (a.lost === null ? '–' : `${a.lost.toFixed(2)}%`) },
    { name: 'Trades a year', tip: 'Closed, the middle list', text: (a) => String(Math.round(lists(a).tradesAYear)) },
    { name: 'Invested', tip: 'Part of the money in stocks, on average', text: (a) => whole(lists(a).invested) },
  ];
  return (
    <div class="el-results sp">
      <div class="el-head">
        <b>{tl('My exit plan')}</b>
        <span class="el-dim">{tlf('{0} to {1} · {2} lists of about {3} trades', dayWords(p().from), dayWords(p().to), p().lists, Math.round(p().drawn))}</span>
        <span class="grow" />
        <button class="el-btn" data-tip="All of this and every table in one file, saved to your computer" onClick={() => (saveText(exitPlanFileName(p()), (made, version) => exitPlanText(p(), made, version)), setSaved(true))}>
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
      <p class="sp-note el-dim">{tl(ENTRY)}</p>
      <Fold title="Your plan and the others, on the same trades" open>
        <Table class="xp-results" first="Exit" rows={beside()} name={(r) => nameOf(r.id)} about={about} marked={other} cols={RESULTS} />
      </Fold>
      <Fold title="How the trades ended">
        <Table class="xp-endings" first="Exit" rows={beside()} name={(r) => nameOf(r.id)} about={about} marked={other} cols={ENDINGS} />
      </Fold>
      <Fold title="Sold too late? What was given back">
        <Table class="xp-back" first="Exit" rows={beside()} name={(r) => nameOf(r.id)} about={about} marked={other} cols={BACK} />
      </Fold>
      <Fold title="When the 50-day rule starts">
        <div class="el-row">
          <span class="el-dim">{tl('With a stop of')}</span>
          <Segmented items={HIS.map((s) => ({ id: String(s), label: `${s}%`, tip: 'The same trades with this stop' }))} value={stop()} onChange={setStop} />
        </div>
        <Table class="xp-rule" first="The rule begins" rows={rowsOf(p(), (Object.keys(WHENS) as When[]).map((w) => `${w}${stop()}`))} name={(r) => WHENS[r.id.slice(0, -stop().length) as When].name} about={(r) => WHENS[r.id.slice(0, -stop().length) as When].about} marked={(r) => r.id.startsWith('day')} cols={RULE} />
      </Fold>
      <Fold title="The stop in the day, or on the close">
        <Table
          class="xp-close"
          first="Stop"
          rows={plan()}
          name={stopName}
          cols={[
            { name: 'In the day', tip: 'The average result when sold as the stop is touched', text: (r) => signedPct(r.all.ret), sign: (r) => r.all.ret },
            { name: 'On the close', tip: 'The average result when a close under the stop is waited for, sold at the next open', text: (r) => signedPct(rowsOf(p(), [r.id.replace('day', 'close')])[0]?.all.ret ?? null) },
            { name: 'Average loss', tip: 'In the day, and on the close', text: (r) => `${signedPct(r.loss)} · ${signedPct(rowsOf(p(), [r.id.replace('day', 'close')])[0]?.loss ?? null)}` },
            { name: 'Stopped', tip: 'In the day, and on the close', text: (r) => `${whole(r.stopped)} · ${whole(rowsOf(p(), [r.id.replace('day', 'close')])[0]?.stopped)}` },
            { name: 'In the day less on the close', tip: 'Points a trade over NIFTY, and whether it is clear', gap: (r) => r.againstClose },
          ]}
        />
      </Fold>
      <Fold title="Before and after the date already looked at">
        <p class="el-dim sp-note">{tlf('Before and after {0}. A trade begun before it counts there whole.', dayWords(p().split))}</p>
        <Table class="xp-sides" first="Exit" rows={beside()} name={(r) => nameOf(r.id)} about={about} marked={other} cols={SIDES} />
      </Fold>
      <Fold title="As an account">
        <div class="el-row">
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
        <Table
          class="xp-accounts"
          first="Exit"
          rows={p().accounts.filter((a) => a.risk === risk())}
          name={(a) => nameOf(a.id)}
          about={about}
          marked={other}
          cols={account}
        >
          <For each={p().indices.filter((i) => i[part()])}>
            {(i) => (
              <tr class="sp-control">
                <th scope="row">{INDICES[i.id]}</th>
                <td class={tone(i[part()]!.aYear)}>{signedPct(i[part()]!.aYear)}</td>
                <td>–</td>
                <td>–</td>
                <td>{one(i[part()]!.fall)}</td>
                <For each={[1, 2, 3, 4, 5]}>{() => <td>–</td>}</For>
              </tr>
            )}
          </For>
        </Table>
        <Show when={p().accounts.some((a) => a.risk === risk() && a.capped)}>
          <p class="sp-note">{tlf('With a stop of {0} the limit of a fifth in one stock decides the size: less than {1}% of the account is risked.', p().accounts.filter((a) => a.risk === risk() && a.capped).map((a) => `${a.id.slice(3)}%`).join(', '), risk())}</p>
        </Show>
      </Fold>
      <Fold title="How it was tested, and what it cannot tell">
        <ul class="sp-notes">
          <For each={notes(p())}>{(n) => <li>{tl(n)}</li>}</For>
        </ul>
      </Fold>
    </div>
  );
}

export default ExitPlan;
