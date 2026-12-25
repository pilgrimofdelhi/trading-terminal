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
  { name: 'Won', tip: 'How many of every 100 made money', text: (r) => whole(r.all.won) },
  { name: 'Average', tip: 'A trade after costs. 1R is what the whole position is planned to risk: 1% of the account in every row', text: (r) => inR(r.all.r), sign: (r) => r.all.r },
  { name: 'Win', tip: 'The average of those that made money', text: (r) => inR(r.gain) },
  { name: 'Loss', tip: 'The average of the rest', text: (r) => inR(r.loss) },
  { name: 'On the money', tip: 'The average result on the money put in', text: (r) => signedPct(r.all.ret), sign: (r) => r.all.ret },
  { name: 'Random day', tip: 'The same plan from a random day of the same strong stocks, in the same weeks', text: (r) => inR(r.random.r), sign: (r) => r.random.r },
  { name: 'In R', tip: 'R a trade, against one buy with a 15% stop, and whether that is clear. A larger bet can win this alone', gap: (r) => r.byR },
  { name: 'For the money', tip: 'Against it for each rupee in the market, points a year over NIFTY 50, and whether that is clear. This is what an edge shows in', gap: (r) => r.byMoney },
];
const FAR: readonly Col<PartRow>[] = [
  { name: 'Parts bought', tip: 'Trades that got one part, two, three and four, of every 100', text: (r) => three(r.parts.slice(0, r.id === 'four' ? 4 : COMPARED.slice(1).includes(r.id) ? 1 : 3)) },
  { name: 'Bought', tip: 'Of the full position, on average', text: (r) => whole(r.filled) },
  { name: 'First part', tip: 'What it made by itself, a trade', text: (r) => inR(r.firstPart), sign: (r) => r.firstPart },
  { name: 'Later parts', tip: 'What they added, a trade', text: (r) => (r.turned === null ? '–' : inR(r.added)), sign: (r) => r.added },
  { name: 'Added, then lost', tip: 'Of trades that were added to: then stopped at a loss', text: (r) => whole(r.turned) },
  { name: 'Worth 3 · 5 · 10R', tip: 'At some close while held, of every 100. 5R is a gain of 35% on a full position with a 7% stop, and of 75% with a 15% one', text: (r) => three(r.reached) },
  { name: 'Ended with it', tip: 'Sold with 3R, 5R and 10R or more, of every 100', text: (r) => three(r.ended) },
  { name: 'Up 50%', tip: 'The stock closed 50% over the first price while held, of every 100: the same yardstick for every plan', text: (r) => whole(r.halfUp[0]) },
  { name: 'Made 50%', tip: 'Ended with 50% or more on the money put in, of every 100', text: (r) => whole(r.halfUp[1]) },
  { name: 'Given back', tip: 'Of trades worth 3R and sold: the part of the best gone at the end, the middle one', text: (r) => whole(r.back) },
  { name: 'Losses in a row', tip: 'The longest run in fifty trades one after the other: the middle fifty and the worst', text: (r) => `${r.losing[0]} · ${r.losing[1]}` },
  { name: 'Worst', tip: 'The worst single trade', text: (r) => inR(r.worst) },
];
const SIDES: readonly Col<PartRow>[] = (['before', 'after'] as const).flatMap((k): Col<PartRow>[] => [
  { name: k === 'before' ? 'Before: trades' : 'After: trades', tip: 'By the day of the first buy', text: (r) => num(r[k].n) },
  { name: 'Average', tip: 'After costs', text: (r) => inR(r[k].r), sign: (r) => r[k].r },
  { name: 'Won', tip: 'How many of every 100 made money', text: (r) => whole(r[k].won) },
  { name: 'For the money', tip: 'Over NIFTY 50 for each rupee in the market, points a year', text: (r) => points(r[k].aYear), sign: (r) => r[k].aYear },
]);
const RALLY: readonly Col<Rally>[] = [
  { name: 'Buys', tip: 'Those whose 24 months are over', text: (r) => num(r.known[0] ?? 0) },
  { name: 'Left out', tip: 'A price tore apart in those 24 months, or in the year before', text: (r) => num(r.leftOut) },
  ...['7%', '8%', '15%'].map((f, i): Col<Rally> => ({ name: `Before −${f}`, tip: `Closed 50% over the price paid before ${f} under it, of every 100`, text: (r) => whole(r.share[i]) })),
  { name: 'At some time', tip: 'Closed 50% up within 24 months, whatever came before', text: (r) => whole(r.share[3]) },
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
    { name: 'A year', tip: 'The middle order of the signals', text: (a) => signedPct(lists(a).aYear[1]), sign: (a) => lists(a).aYear[1] },
    { name: 'Orders', tip: 'One order in twenty made less than the first, one in twenty more than the second', text: (a) => `${signedPct(lists(a).aYear[0])} to ${signedPct(lists(a).aYear[2])}` },
    { name: 'Worst fall', tip: 'From a high: the middle order, the 95th of 100, and the worst of all', text: (a) => `${one(lists(a).fall[1])} · ${one(lists(a).fall[2])} · ${one(lists(a).worstFall)}` },
    { name: 'Invested', tip: 'Part of the money in stocks, on average', text: (a) => whole(lists(a).invested) },
    { name: 'At risk', tip: 'Of the account a position', text: (a) => `${a.risk.toFixed(2)}%` },
    { name: 'Full position', tip: 'Of the account, in one stock', text: (a) => one(a.size) },
    { name: 'Held', tip: 'Positions at a time on average, of ten places; all years', text: (a) => a.positions.toFixed(1) },
    { name: 'Passed over', tip: 'Signals without a place or the cash, all years', text: (a) => whole(a.passed) },
    { name: 'For want of cash', tip: 'Those of them that had a place, but the money was not there', text: (a) => whole(a.short) },
    { name: 'First buys got', tip: 'Of the money planned for the first buys of the signals taken; all years', text: (a) => whole(a.firstBought) },
    { name: 'Later parts got', tip: 'Of the money planned for the later parts asked for; all years', text: (a) => whole(a.laterBought) },
    { name: 'Ahead of NIFTY', tip: 'How many of every 100 orders made more than NIFTY 50', text: (a) => whole(lists(a).ahead) },
  ];
  return (
    <div class="el-results sp">
      <div class="el-head">
        <b>{tl('Buying in parts')}</b>
        <span class="el-dim">{tlf('{0} to {1} · every signal on {2} stocks · the fourth look at these years', dayWords(p().from), dayWords(p().to), num(p().stocks))}</span>
        <span class="grow" />
        <button class="el-btn" data-tip="All of this and every table in one file, saved to your computer" onClick={() => (saveText(partsFileName(p()), (made, version) => partsText(p(), made, version)), setSaved(true))}>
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
              { id: 'risk' as const, label: tl('1% planned at risk'), tip: 'Every plan as it is: begun only if all of it fits, the later parts’ money set aside for them' },
              { id: 'loose' as const, label: tl('Money not set aside'), tip: 'Each buy takes what cash there is: some are made smaller than planned' },
              { id: 'fall' as const, label: tl('Same worst fall'), tip: 'The plan and the two single buys, each made small enough to fall as little as the one that falls least, over all years' },
              { id: 'invested' as const, label: tl('Same money invested'), tip: 'Each made small enough to have as little invested as the one with the least' },
            ]}
            value={size()}
            onChange={setSize}
          />
          <Segmented
            items={[
              { id: 'whole' as const, label: tl('All years'), tip: 'From the first trade on' },
              { id: 'later' as const, label: tl('The later part'), tip: `From ${dayWords(p().split)}, begun anew` },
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
