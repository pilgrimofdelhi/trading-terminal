/**
 * Edge Lab → Results of a swing plans run: the first line and five answers in
 * plain words, what they suggest, then every table, folded. The figures are the
 * run's (lib/swing-plans, which has the words); this lays them out.
 */
import { createSignal, For, type JSX, Show } from 'solid-js';
import { Segmented } from '../components/controls';
import { BUILDS } from '../lib/swing-plans';
import { ACCOUNTS, answers, CHECKED, ENTRIES, type EntryId, type EntryRow, EXITS, type ExitId, FALLS, type Figures, type Gap, headline, INDICES, notes, points, type Step, type Sum, suggestions, type SwingPlans as Answer, type Traded, WORDS } from '../lib/swing-plans';
import { plansFileName, plansText } from '../lib/swing-plans-export';
import type { PlanId } from '../lib/exit-trends';
import { tl, tlf } from '../lib/i18n';
import { signedPct } from '../lib/trade-analytics';
import { say } from './exit-test-bits';

const whole = (v: number | null | undefined) => (v === null || v === undefined ? '–' : `${Math.round(v)}%`);
const one = (v: number | null | undefined) => (v === null || v === undefined ? '–' : `${v.toFixed(1)}%`);
const tone = (v: number | null | undefined) => (v === null || v === undefined || Math.abs(v) < 0.05 ? '' : v > 0 ? 'pos' : 'neg');

function Th(props: { tip: string; children: JSX.Element }) {
  return (
    <th scope="col" data-tip={props.tip}>
      {props.children}
    </th>
  );
}
function Fold(props: { title: string; open?: boolean; children: JSX.Element }) {
  return (
    <details class="el-box el-fold" open={props.open}>
      <summary>{tl(props.title)}</summary>
      {props.children}
    </details>
  );
}
/** A difference and whether it is clear. */
function Against(props: { g: Gap | null | undefined; words?: typeof WORDS; good?: 'up' | 'down' }) {
  const good = () => props.good ?? 'up';
  return (
    <td
      class={props.g?.verdict === 'up' || props.g?.verdict === 'down' ? (props.g.verdict === good() ? 'pos' : 'neg') : ''}
      data-tip={props.g?.ci90 ? tlf('In keeping with anything from {0} to {1} points (90 times in 100)', points(props.g.ci90[0]), points(props.g.ci90[1])) : undefined}
    >
      {props.g ? `${props.g.verdict === 'few' && !props.g.ci90 ? '' : `${points(props.g.gap)} · `}${tl((props.words ?? WORDS)[props.g.verdict])}` : '–'}
    </td>
  );
}

const EntryTable = (props: { rows: EntryRow[]; judged: boolean }) => {
  const [span, setSpan] = createSignal(1);
  return (
    <>
      <div class="el-row">
        <span class="el-dim">{tl('After')}</span>
        <Segmented items={[3, 6, 12].map((m, i) => ({ id: String(i), label: tlf('{0} months', m), tip: 'From the next open after the signal' }))} value={String(span())} onChange={(v) => setSpan(Number(v))} />
      </div>
      <div class="el-scroll">
        <table class="el-table sp-entries">
          <thead>
            <tr>
              <Th tip="What is bought, one buy each">{tl('Entry')}</Th>
              <Th tip="How many are old enough for the span">{tl('Trades')}</Th>
              <Th tip="The average move">{tl('Average')}</Th>
              <Th tip="The middle one: as many did better as worse">{tl('Middle')}</Th>
              <Th tip="How many of every 100 were up">{tl('Up')}</Th>
              <Th tip="Less NIFTY 50 over the same days, in points">{tl('Over NIFTY')}</Th>
              <Th tip="The average of random liquid stocks bought the same days">{tl('Random')}</Th>
              <Show when={props.judged}>
                <Th tip="The entry less the random stocks, and whether it is clear">{tl('Against random')}</Th>
              </Show>
              <Th tip="The deepest fall from a high in the 12 months after: the middle one, and one in ten fell more than the second">{tl('Deepest fall')}</Th>
            </tr>
          </thead>
          <tbody>
            <For each={props.rows}>
              {(e) => {
                const s = () => e.spans[span()]!;
                return (
                  <tr classList={{ 'sp-control': e.id === 'control' }}>
                    <th scope="row" data-tip={ENTRIES[e.id].about}>
                      {tl(ENTRIES[e.id].name)}
                    </th>
                    <td data-tip={tlf('{0} signals; {1} could not be bought in ten days; {2} were in companies that have left since', e.signals, e.unbought, e.gone)}>{s().n}</td>
                    <Show when={s().n} fallback={<For each={props.judged ? [1, 2, 3, 4, 5, 6] : [1, 2, 3, 4, 5]}>{() => <td>–</td>}</For>}>
                      <td class={tone(s().ret)}>{signedPct(s().ret)}</td>
                      <td class={tone(s().median)}>{signedPct(s().median)}</td>
                      <td>{whole(s().up)}</td>
                      <td>{points(s().over)}</td>
                      <td>{s().control === null ? '–' : signedPct(s().control)}</td>
                      <Show when={props.judged}>
                        <Against g={s().against} />
                      </Show>
                    </Show>
                    <td>{e.fall ? `${one(e.fall[0])} · ${one(e.fall[1])}` : '–'}</td>
                  </tr>
                );
              }}
            </For>
          </tbody>
        </table>
      </div>
    </>
  );
};

/** One entry's rows of a step, picked. */
function Steps(props: { steps: Step[]; first: EntryId; children(rows: Step): JSX.Element }) {
  const [entry, setEntry] = createSignal<EntryId>(props.first);
  return (
    <>
      <div class="el-row">
        <label class="el-field">
          {tl('After the entry')}
          <select class="el-sel" value={entry()} onChange={(e) => setEntry(e.currentTarget.value as EntryId)}>
            <For each={props.steps}>{(s) => <option value={s.entry}>{tl(ENTRIES[s.entry].name)}</option>}</For>
          </select>
        </label>
      </div>
      <Show when={props.steps.find((s) => s.entry === entry())} keyed>
        {(s) => props.children(s)}
      </Show>
    </>
  );
}

const SumHead = () => (
  <>
    <Th tip="How many">{tl('Trades')}</Th>
    <Th tip="The average result after costs, percent of the money planned">{tl('Average')}</Th>
    <Th tip="The middle one">{tl('Middle')}</Th>
    <Th tip="How many of every 100 made money">{tl('Won')}</Th>
    <Th tip="Calendar days in the market, on average">{tl('Days')}</Th>
    <Th tip="What the money made over NIFTY 50 for each year it was in the market, percent of the plan">{tl('Over NIFTY a year')}</Th>
    <Th tip="The fall from its best close to a later one, on average">{tl('Worst fall')}</Th>
  </>
);
const SumCells = (props: { s: Sum }) => (
  <>
    <td data-tip={tlf('{0} still held, at the last close', props.s.open)}>{props.s.n}</td>
    <td class={tone(props.s.ret)}>{signedPct(props.s.ret)}</td>
    <td class={tone(props.s.median)}>{signedPct(props.s.median)}</td>
    <td>{whole(props.s.won)}</td>
    <td>{Math.round(props.s.days)}</td>
    <td class={tone(props.s.aYear)}>{points(props.s.aYear)}</td>
    <td>{one(props.s.fall)}</td>
  </>
);

export function SwingPlans(props: { p: Answer }) {
  const p = () => props.p;
  const first = (): EntryId => p().choice?.entry ?? 'trend';
  const [part, setPart] = createSignal<'later' | 'whole'>('later');
  const [saved, setSaved] = createSignal(false);
  const save = () => {
    const url = URL.createObjectURL(new Blob([plansText(p(), new Date(Date.now() + 19_800_000).toISOString().slice(0, 16).replace('T', ' '), import.meta.env.VERSION ?? '')], { type: 'text/markdown;charset=utf-8' }));
    const a = document.createElement('a');
    a.href = url;
    a.download = plansFileName(p());
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 30_000);
    setSaved(true);
  };
  const lines = (): { name: string; about: string; f: Figures; t: Traded | null }[] => [
    ...p().accounts.map((a) => ({ name: ACCOUNTS[a.id].name, about: `${ACCOUNTS[a.id].about}: ${ENTRIES[a.entry].name}; ${EXITS[a.exit].name}; ${BUILDS[a.build].name}`, f: a[part()], t: a[part()] })),
    ...p().indices.flatMap((i) => (i[part()] ? [{ name: INDICES[i.id], about: 'Bought and held, without its dividends', f: i[part()]!, t: null }] : [])),
  ];
  const years = () => [...new Set(p().accounts.flatMap((a) => a.whole.years.map((y) => y[0])).concat(p().indices.flatMap((i) => i.whole?.years.map((y) => y[0]) ?? [])))].sort();
  const yearLines = () => [...p().accounts.map((a) => ({ name: ACCOUNTS[a.id].name, years: a.whole.years })), ...p().indices.flatMap((i) => (i.whole ? [{ name: INDICES[i.id], years: i.whole.years }] : []))];
  const hints = () => suggestions(p());
  return (
    <div class="el-results sp">
      <div class="el-head">
        <b>{tl('Swing plans')}</b>
        <span class="el-dim">{tlf('{0} to {1} · {2} companies, {3} of them gone since', p().from, p().to, p().stocks.toLocaleString('en-IN'), p().gone.toLocaleString('en-IN'))}</span>
        <span class="grow" />
        <button class="el-btn" data-tip="All of this and every table in one file, saved to your computer" onClick={save}>
          {tl(saved() ? 'Saved' : 'Export')}
        </button>
      </div>
      <section class={`el-verdict sp-head ${p().choice?.verdict === 'held' ? 'pos' : 'warn'}`} aria-label={tl('In short')}>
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
      <section class="el-box sp-hints" aria-label={tl('What this suggests for you')}>
        <b>{tl('What this suggests for you')}</b>
        <Show when={hints().length} fallback={<p>{tl('Nothing here is clear enough to change what you do.')}</p>}>
          <ul>
            <For each={hints()}>{(h) => <li>{say(h)}</li>}</For>
          </ul>
        </Show>
      </section>
      <Fold title="The entries, against random stocks">
        <EntryTable rows={p().entries} judged />
      </Fold>
      <Fold title="The exits">
        <Steps steps={p().exits} first={first()}>
          {(s) => (
            <div class="el-scroll">
              <table class="el-table sp-exits">
                <thead>
                  <tr>
                    <Th tip="What sells; always in this order">{tl('Exit')}</Th>
                    <SumHead />
                    <Th tip="A year in the market, less the plain 15% stop’s, and whether it is clear">{tl('Against a 15% stop')}</Th>
                  </tr>
                </thead>
                <tbody>
                  <For each={s.rows}>
                    {(r) => (
                      <tr classList={{ 'sp-control': r.id === 'stop15' }}>
                        <th scope="row" data-tip={EXITS[r.id as ExitId].about}>
                          {tl(EXITS[r.id as ExitId].name)}
                        </th>
                        <SumCells s={r} />
                        <Against g={r.against} />
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
          )}
        </Steps>
      </Fold>
      <Fold title="Buying back after a stop">
        <div class="el-scroll">
          <table class="el-table sp-backs">
            <thead>
              <tr>
                <Th tip="The entry and its stop">{tl('Entry and stop')}</Th>
                <Th tip="How many trades">{tl('Trades')}</Th>
                <Th tip="Bought once more at the open after a close over the first price, within 126 sessions">{tl('Bought back')}</Th>
                <Th tip="Over NIFTY 50 a trade, points of the plan">{tl('Without')}</Th>
                <Th tip="Over NIFTY 50 a trade, points of the plan">{tl('With')}</Th>
                <Th tip="With it less without, and whether it is clear">{tl('Difference')}</Th>
              </tr>
            </thead>
            <tbody>
              <For each={p().backs}>
                {(b) => (
                  <tr>
                    <th scope="row">{`${tl(ENTRIES[b.entry].name)} · ${tl(EXITS[b.exit].name)}`}</th>
                    <td>{b.plain.n}</td>
                    <td>{b.again}</td>
                    <td>{points(b.plain.over)}</td>
                    <td>{points(b.back.over)}</td>
                    <Against g={b.against} />
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </div>
      </Fold>
      <Fold title="Ways to put the money in">
        <p class="el-dim sp-note">{tlf('The same money planned each time, sold by: {0}.', tl(EXITS[p().choice?.exit ?? 'avg200'].name))}</p>
        <Steps steps={p().builds} first={first()}>
          {(s) => (
            <div class="el-scroll">
              <table class="el-table sp-builds">
                <thead>
                  <tr>
                    <Th tip="How the money goes in">{tl('Way')}</Th>
                    <SumHead />
                    <Th tip="Part of the plan that was put in, on average">{tl('Put in')}</Th>
                    <Th tip="The result over NIFTY less all on day one’s, points of the plan">{tl('Return')}</Th>
                    <Th tip="The worst fall less all on day one’s, points of the plan">{tl('Risk')}</Th>
                  </tr>
                </thead>
                <tbody>
                  <For each={s.rows}>
                    {(r) => (
                      <tr classList={{ 'sp-control': r.id === 'once' }}>
                        <th scope="row" data-tip={BUILDS[r.id as PlanId].about}>
                          {tl(BUILDS[r.id as PlanId].name)}
                        </th>
                        <SumCells s={r} />
                        <td>{whole(r.put)}</td>
                        <Against g={r.against} />
                        <Against g={r.fallAgainst} words={FALLS} good="down" />
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
          )}
        </Steps>
      </Fold>
      <Show when={p().choice}>
        {(c) => (
          <Fold title="The one choice, and what it did afterwards">
            <p class="el-dim sp-note">{tlf('Best of {0} combinations before {1}: {2}; {3}; {4}. Then looked at once.', c().tried, p().split, tl(ENTRIES[c().entry].name), tl(EXITS[c().exit].name), tl(BUILDS[c().build].name))}</p>
            <div class="el-scroll">
              <table class="el-table sp-choice">
                <thead>
                  <tr>
                    <Th tip="Which trades">{tl('Time')}</Th>
                    <SumHead />
                  </tr>
                </thead>
                <tbody>
                  <For each={[['Before, as chosen', c().learnt], ['After', c().later], ['Random stocks, after', c().control]] as [string, Sum][]}>
                    {([name, s]) => (
                      <tr classList={{ 'sp-control': name.startsWith('Random') }}>
                        <th scope="row">{tl(name)}</th>
                        <SumCells s={s} />
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
            <div class="el-scroll">
              <table class="el-table sp-checked">
                <tbody>
                  <tr>
                    <th scope="row">{tl('After, against NIFTY 50, a year in the market')}</th>
                    <Against g={c().nifty} words={CHECKED} />
                  </tr>
                  <tr>
                    <th scope="row">{tl('After, against random stocks')}</th>
                    <Against g={c().random} words={CHECKED} />
                  </tr>
                </tbody>
              </table>
            </div>
          </Fold>
        )}
      </Show>
      <Fold title="As a real account">
        <div class="el-row">
          <Segmented
            items={[
              { id: 'later' as const, label: tl('The later years'), tip: `From ${p().split}: what nothing was chosen on` },
              { id: 'whole' as const, label: tl('All years'), tip: 'The plan was chosen on the first part of these: it looks better there than it was' },
            ]}
            value={part()}
            onChange={setPart}
          />
        </div>
        <div class="el-scroll">
          <table class="el-table sp-accounts">
            <thead>
              <tr>
                <Th tip="What was traded">{tl('Account')}</Th>
                <Th tip="Made a year">{tl('A year')}</Th>
                <Th tip="The worst fall from a high">{tl('Worst fall')}</Th>
                <Th tip="The longest time under a high, calendar days">{tl('Days under')}</Th>
                <Th tip="Trades closed a year, and how many of every 100 made money">{tl('Trades a year')}</Th>
                <Th tip="Part of the money in stocks, on average">{tl('Invested')}</Th>
                <Th tip="A year if idle cash had earned 6%">{tl('Cash at 6%')}</Th>
                <Th tip="A year when the same signals are taken in 200 random orders: one in twenty made less than the first, one in twenty more than the second">{tl('By luck of the order')}</Th>
              </tr>
            </thead>
            <tbody>
              <For each={lines()}>
                {(l) => (
                  <tr classList={{ 'sp-control': !l.t }}>
                    <th scope="row" data-tip={l.about}>
                      {tl(l.name)}
                    </th>
                    <td class={tone(l.f.aYear)}>{signedPct(l.f.aYear)}</td>
                    <td>{one(l.f.fall)}</td>
                    <td>{l.f.underDays}</td>
                    <td>{l.t ? `${Math.round(l.t.tradesAYear)} · ${whole(l.t.won)}` : '–'}</td>
                    <td>{l.t ? whole(l.t.invested) : '–'}</td>
                    <td>{l.t ? signedPct(l.t.idleAYear) : '–'}</td>
                    <td>{l.t ? tlf('{0} to {1}', signedPct(l.t.luckAYear[0]), signedPct(l.t.luckAYear[2])) : '–'}</td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </div>
        <div class="el-scroll">
          <table class="el-table sp-years">
            <thead>
              <tr>
                <Th tip="All years; the first and the last may be part of one">{tl('Year by year')}</Th>
                <For each={years()}>{(y) => <th scope="col">{y}</th>}</For>
              </tr>
            </thead>
            <tbody>
              <For each={yearLines()}>
                {(l) => (
                  <tr>
                    <th scope="row">{tl(l.name)}</th>
                    <For each={years()}>
                      {(y) => {
                        const v = l.years.find((x) => x[0] === y)?.[1];
                        return <td class={tone(v)}>{v === undefined ? '–' : signedPct(v)}</td>;
                      }}
                    </For>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </div>
      </Fold>
      <Show when={p().earlier}>
        {(e) => (
          <Fold title="The years before: a look, not a test">
            <p class="el-dim sp-note">{tlf('{0} to {1}, from your broker’s older prices. Only companies still listed are in them, so every figure looks better than it was, and the volumes are not adjusted for splits. Nothing above uses them.', e().from, e().to)}</p>
            <EntryTable rows={e().entries} judged={false} />
            <Show when={e().chosen?.n}>
              <p class="sp-note">{tlf('The plan chosen: {0} points over NIFTY 50 for each year in the market, over {1} trades; random stocks {2}.', points(e().chosen!.aYear), e().chosen!.n, points(e().control?.aYear))}</p>
            </Show>
          </Fold>
        )}
      </Show>
      <Fold title="How it was tested, and what it cannot tell">
        <ul class="sp-notes">
          <For each={notes(p())}>{(n) => <li>{tl(n)}</li>}</For>
        </ul>
      </Fold>
    </div>
  );
}

export default SwingPlans;
