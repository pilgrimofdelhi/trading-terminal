/**
 * Edge Lab → Results of buying in parts: the first line and the answers in
 * plain words, then the ten plans in one fixed order, the plan and the two
 * single buys first. The figures are the run's (lib/parts, which has the words).
 */
import { createSignal, For, Show } from 'solid-js';
import { Segmented } from '../components/controls';
import { tl, tlf } from '../lib/i18n';
import { dayWords, INDICES, type Lists, points } from '../lib/studies';
import { answers, COMPARED, headline, inR, notes, type PartAccount, type PartRow, type PartsResult, PLANS, type Rally } from '../lib/parts';
import { partsFileName, partsText } from '../lib/parts-export';
import { signedPct } from '../lib/trade-analytics';
import { say } from './exit-test-bits';
import { type Col, Fold, one, saveText, Table, tone, TornFold, whole } from './study-bits';

const num = (v: number) => v.toLocaleString('en-IN');
const three = (l: readonly number[]) => l.map((v) => whole(v)).join(' · ');

const RESULTS: readonly Col<PartRow>[] = [
  { name: 'Won', tip: 'Share of trades that made money', text: (r) => whole(r.all.won) },
  { name: 'Average', tip: 'The average result per trade after costs. 1R is the planned risk on the full position, which is 1% of the account in every row.', text: (r) => inR(r.all.r), sign: (r) => r.all.r },
  { name: 'Win', tip: 'The average result of winning trades', text: (r) => inR(r.gain) },
  { name: 'Loss', tip: 'The average result of losing trades', text: (r) => inR(r.loss) },
  { name: 'On the money', tip: 'The average return on the money invested', text: (r) => signedPct(r.all.ret), sign: (r) => r.all.ret },
  { name: 'Random day', tip: 'The result of the same plan when buying the same strong stocks on a random day in the same weeks', text: (r) => inR(r.random.r), sign: (r) => r.random.r },
  { name: 'In R', tip: 'R per trade compared with a single buy and a 15% stop, and whether the gap is clear. A larger position alone can improve this figure.', gap: (r) => r.byR },
  { name: 'For the money', tip: 'Yearly performance over NIFTY 50 per rupee invested, compared with a single buy and a 15% stop. A clear gap here is the best sign of an edge.', gap: (r) => r.byMoney },
];
const FAR: readonly Col<PartRow>[] = [
  { name: 'Parts bought', tip: 'Share of trades that filled 1, 2, 3 and 4 parts', text: (r) => three(r.parts.slice(0, r.id === 'four' ? 4 : COMPARED.slice(1).includes(r.id) ? 1 : 3)) },
  { name: 'Bought', tip: 'How much of the full position was bought, on average', text: (r) => whole(r.filled) },
  { name: 'First part', tip: 'The average result of the first part per trade', text: (r) => inR(r.firstPart), sign: (r) => r.firstPart },
  { name: 'Later parts', tip: 'The average result added by the later parts per trade', text: (r) => (r.turned === null ? '–' : inR(r.added)), sign: (r) => r.added },
  { name: 'Added, then lost', tip: 'Of the trades that were added to, how many were later stopped at a loss', text: (r) => whole(r.turned) },
  { name: 'Worth 3 · 5 · 10R', tip: 'Share of trades that closed at 3R, 5R or 10R or more while held. On a full position, 5R is a 35% gain with a 7% stop, or 75% with a 15% stop.', text: (r) => three(r.reached) },
  { name: 'Ended with it', tip: 'Share of trades sold with a gain of 3R, 5R or 10R or more', text: (r) => three(r.ended) },
  { name: 'Up 50%', tip: 'Share of trades where the stock closed 50% above the first buy price while held. This measure is the same for every plan.', text: (r) => whole(r.halfUp[0]) },
  { name: 'Made 50%', tip: 'Share of trades that made 50% or more on the money invested', text: (r) => whole(r.halfUp[1]) },
  { name: 'Given back', tip: 'The median share of the best gain that was lost by the end. Covers sold trades that had reached 3R.', text: (r) => whole(r.back) },
  { name: 'Losses in a row', tip: 'The longest losing streak in 50 trades in a row: the median, then the worst', text: (r) => `${r.losing[0]} · ${r.losing[1]}` },
  { name: 'Worst', tip: 'The worst result from a single trade', text: (r) => inR(r.worst) },
];
const SIDES: readonly Col<PartRow>[] = (['before', 'after'] as const).flatMap((k): Col<PartRow>[] => [
  { name: k === 'before' ? 'Before: trades' : 'After: trades', tip: 'Number of trades, split by the date of the first buy', text: (r) => num(r[k].n) },
  { name: 'Average', tip: 'The average result after costs', text: (r) => inR(r[k].r), sign: (r) => r[k].r },
  { name: 'Won', tip: 'Share of trades that made money', text: (r) => whole(r[k].won) },
  { name: 'For the money', tip: 'Performance over NIFTY 50 per rupee invested, in percentage points a year', text: (r) => points(r[k].aYear), sign: (r) => r[k].aYear },
]);
const RALLY: readonly Col<Rally>[] = [
  { name: 'Buys', tip: 'Buys with a full 24 months of data after them', text: (r) => num(r.known[0] ?? 0) },
  { name: 'Left out', tip: 'Buys left out because of an unexplained price jump in the 24 months after or the year before', text: (r) => num(r.leftOut) },
  ...['7%', '8%', '15%'].map((f, i): Col<Rally> => ({ name: `Before −${f}`, tip: `Share of buys that closed 50% above the price paid before falling ${f}`, text: (r) => whole(r.share[i]) })),
  { name: 'At some time', tip: 'Share of buys that closed up 50% within 24 months, even if they fell first', text: (r) => whole(r.share[3]) },
];

function Parts(props: { p: PartsResult }) {
  const p = () => props.p;
  const [part, setPart] = createSignal<'later' | 'whole'>('whole');
  const [size, setSize] = createSignal<'risk' | 'loose' | 'fall' | 'invested'>('risk');
  const [saved, setSaved] = createSignal(false);
  const name = (r: { id: PartRow['id'] }) => PLANS[r.id].name;
  const about = (r: { id: PartRow['id'] }) => PLANS[r.id].about;
  const lists = (a: PartAccount): Lists => a[part()];
  const accounts = () => (size() === 'risk' ? p().accounts : size() === 'loose' ? p().loose : (p().equal.find((e) => e.by === size())?.accounts ?? []));
  const ACCOUNT: readonly Col<PartAccount>[] = [
    { name: 'A year', tip: 'The median yearly return across all orders in which the signals could be taken', text: (a) => signedPct(lists(a).aYear[1]), sign: (a) => lists(a).aYear[1] },
    { name: 'Orders', tip: 'The range of yearly returns. 1 order in 20 did worse than the first figure, and 1 in 20 did better than the second.', text: (a) => `${signedPct(lists(a).aYear[0])} to ${signedPct(lists(a).aYear[2])}` },
    { name: 'Worst fall', tip: 'The largest fall from a high: the median order, the 95th of 100, and the worst of all', text: (a) => `${one(lists(a).fall[1])} · ${one(lists(a).fall[2])} · ${one(lists(a).worstFall)}` },
    { name: 'Invested', tip: 'Average share of the money invested in stocks', text: (a) => whole(lists(a).invested) },
    { name: 'At risk', tip: 'How much of the account each position risks', text: (a) => `${a.risk.toFixed(2)}%` },
    { name: 'Full position', tip: 'How much of the account a full position in one stock takes up', text: (a) => one(a.size) },
    { name: 'Held', tip: 'Average number of positions held at once, out of 10 places, over all years', text: (a) => a.positions.toFixed(1) },
    { name: 'Passed over', tip: 'Share of signals skipped because there was no free place or not enough cash, over all years', text: (a) => whole(a.passed) },
    { name: 'For want of cash', tip: 'Share of signals that had a free place but not enough cash', text: (a) => whole(a.short) },
    { name: 'First buys got', tip: 'How much of the money planned for first buys was invested, for the signals taken over all years', text: (a) => whole(a.firstBought) },
    { name: 'Later parts got', tip: 'How much of the money planned for later parts was invested when they were due, over all years', text: (a) => whole(a.laterBought) },
    { name: 'Ahead of NIFTY', tip: 'Share of signal orders that made more than NIFTY 50', text: (a) => whole(lists(a).ahead) },
  ];
  return (
    <div class="el-results sp">
      <div class="el-head">
        <b>{tl('Buying in parts')}</b>
        <span class="el-dim">{tlf('{0} to {1} · every signal on {2} stocks · the fourth look at these years', dayWords(p().from), dayWords(p().to), num(p().stocks))}</span>
        <span class="grow" />
        <button class="el-btn" data-tip="Save this result and all its tables to your computer as one file" onClick={() => (saveText(partsFileName(p()), (made, version) => partsText(p(), made, version)), setSaved(true))}>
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
      <Fold title="The plans" open>
        <Table class="pt-results" first="Plan" rows={p().rows} name={name} about={about} marked={(r) => COMPARED.includes(r.id)} cols={RESULTS} />
      </Fold>
      <Fold title="How far they went" open>
        <Table class="pt-far" first="Plan" rows={p().rows} name={name} about={about} marked={(r) => COMPARED.includes(r.id)} cols={FAR} />
      </Fold>
      <Fold title="How often a stock rose 50% first">
        <Table class="pt-rally" first="Bought" rows={p().rallies} name={(r) => (r.id === 'setup' ? 'On your setup' : 'On a random day of such stocks')} cols={RALLY} />
      </Fold>
      <Fold title="Before and after the date already looked at">
        <p class="el-dim sp-note">{tlf('Before and after {0}. A trade begun before it counts there whole.', dayWords(p().split))}</p>
        <Table class="pt-sides" first="Plan" rows={p().rows} name={name} about={about} marked={(r) => COMPARED.includes(r.id)} cols={SIDES} />
      </Fold>
      <Fold title="As an account">
        <div class="el-row">
          <Segmented
            items={[
              { id: 'risk' as const, label: tl('1% planned at risk'), tip: 'Start a trade only if the full plan fits, and set money aside for its later parts' },
              { id: 'loose' as const, label: tl('Money not set aside'), tip: 'Use whatever cash is available for each buy, so some buys are smaller than planned' },
              { id: 'fall' as const, label: tl('Same worst fall'), tip: 'Shrink the plan and the two single buys until they all have the same worst fall as the mildest one, over all years' },
              { id: 'invested' as const, label: tl('Same money invested'), tip: 'Shrink each one until they all have as little invested as the one with the least' },
            ]}
            value={size()}
            onChange={setSize}
          />
          <Segmented
            items={[
              { id: 'whole' as const, label: tl('All years'), tip: 'Start the account at the first trade' },
              { id: 'later' as const, label: tl('The later part'), tip: `Start a new account on ${dayWords(p().split)}` },
            ]}
            value={part()}
            onChange={setPart}
          />
        </div>
        <p class="el-dim sp-note">{tl('The bets differ in size: a plan with more money at work makes more in good years and falls further in bad ones. A larger return from a larger bet is not an edge.')}</p>
        <Show when={size() === 'fall' && part() === 'later'}>
          <p class="el-dim sp-note">{tl('The falls are made equal over all years: in the later part alone they differ.')}</p>
        </Show>
        <Table class="pt-accounts" first="Plan" rows={accounts()} name={name} about={about} marked={(a) => COMPARED.includes(a.id)} cols={ACCOUNT}>
          <For each={p().indices.filter((i) => i[part()])}>
            {(i) => (
              <tr>
                <th scope="row">{INDICES[i.id]}</th>
                <td class={tone(i[part()]!.aYear)}>{signedPct(i[part()]!.aYear)}</td>
                <td>–</td>
                <td>{one(i[part()]!.fall)}</td>
                <For each={[1, 2, 3, 4, 5, 6, 7, 8, 9]}>{() => <td>–</td>}</For>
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

/** An answer of the first version has no money set aside: it is asked for again. */
const Page = (props: { p: PartsResult }) => (
  <Show when={props.p.loose} fallback={<div class="el-empty">{tl('This answer is from before the accounts were put right. Run the test again.')}</div>}>
    <Parts p={props.p} />
  </Show>
);
export default Page;
