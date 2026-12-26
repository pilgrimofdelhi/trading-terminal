/**
 * Edge Lab → Results of the Winners study: the scoreboard, what winners had at
 * the setup that failures did not, the journey stage by stage, the weeks before
 * the tops, winners by market, the checklist, and every case in a list; one
 * clicked opens its story (./WinnerStory). The figures are the run's
 * (lib/winners, which has the words).
 */
import { createMemo, createSignal, For, type JSX, Show } from 'solid-js';
import { Segmented } from '../components/controls';
import { tl, tlf } from '../lib/i18n';
import { dayWords } from '../lib/studies';
import {
  askWords, both, type CaseRow, type Filter, GROUPS, HELD, headline, KINDS, lines, listed, MARKETS, notes, num, OUTCOMES, type Part, part, pct0, rate, type Rate, showTrait, signed0,
  SIGNS, type SortKey, STAGE_NAMES, STAGES, TRAITS, type TraitRow, type Verdict, VERDICTS, weeksTxt, type WinnersResult,
} from '../lib/winners';
import { winnersFileName, winnersText } from '../lib/winners-export';
import type { EdgeLabPanelState } from '../workspace/model';
import { say } from './exit-test-bits';
import { Fold, saveText, Th, TornFold } from './study-bits';
import WinnerStory, { Swatch, Tile } from './WinnerStory';
import './winners.css';

const PAGE = 100;

function Word(props: { v: Verdict }) {
  return (
    <span class="wn-word" data-tip={VERDICTS[props.v].about}>
      <Show when={VERDICTS[props.v].dots}>{(d) => <i aria-hidden="true">{d()}</i>}</Show>
      {tl(VERDICTS[props.v].name)}
    </span>
  );
}

/** Where the two middle values are, between where one in ten of all is under and one in ten over. */
function Gap(props: { t: TraitRow }) {
  const at = (v: number) => Math.min(100, Math.max(0, props.t.to > props.t.from ? ((v - props.t.from) / (props.t.to - props.t.from)) * 100 : 50));
  return (
    <Show when={props.t.winners !== null && props.t.failures !== null}>
      <div class="wn-gap" aria-hidden="true">
        <i class="line" style={{ left: `${Math.min(at(props.t.winners!), at(props.t.failures!))}%`, right: `${100 - Math.max(at(props.t.winners!), at(props.t.failures!))}%` }} />
        <i class="dot l" style={{ left: `${at(props.t.failures!)}%` }} />
        <i class="dot w" style={{ left: `${at(props.t.winners!)}%` }} />
      </div>
    </Show>
  );
}

function Traits(props: { r: WinnersResult }) {
  const [view, setView] = createSignal<'gap' | 'figures'>('gap');
  const of = (v: number | null) => pct0(v).replace('%', '');
  return (
    <section class="el-box wn-box">
      <h4>{tl('What winners had at the setup that failures did not')}</h4>
      <p class="el-dim sp-note">{tl('Every one of these stocks had the same kinds of setup. The middle winner beside the middle failure; a trait only counts where the last column says so.')}</p>
      <div class="el-row">
        <span class="wn-keys">
          <Swatch c="w">{tl('Winners (+50% or more)')}</Swatch>
          <Swatch c="l">{tl('Failures (never reached +15%)')}</Swatch>
        </span>
        <span class="grow" />
        <Segmented
          label={tl('Show')}
          items={[
            { id: 'gap' as const, label: tl('Picture'), tip: 'Show the gap as a picture' },
            { id: 'figures' as const, label: tl('Figures'), tip: 'Show the figures behind each gap, including how certain it is' },
          ]}
          value={view()}
          onChange={setView}
        />
      </div>
      <div class="el-scroll">
        <table class="el-table wn-traits">
          <thead>
            <tr>
              <Th tip="Each trait is measured on the day of the setup, using only what was known then">{tl('Trait')}</Th>
              <Th tip="The median winner. For yes or no traits, the share of winners that had it.">{tl('Winners')}</Th>
              <Th tip="The median failure. For yes or no traits, the share of failures that had it.">{tl('Failures')}</Th>
              <Show
                when={view() === 'figures'}
                fallback={
                  <th scope="col" class="wn-gaph" data-tip="The scale runs from the lowest 10% of all setups to the highest 10%">
                    {tl('Gap')}
                  </th>
                }
              >
                <Th tip="How often the winner scores higher, out of 100 pairs of a winner and a failure with similar extension and daily range. 50 means no difference.">{tl('Higher in 100')}</Th>
                <Th tip="90% confidence range">{tl('Give or take')}</Th>
                <Th tip="The same test using pairs set up in the same week. Close to 50 means the trait only reflects the overall market.">{tl('Same week')}</Th>
                <Th tip="The result in the earlier half of the setups, then in the later half">{tl('Halves')}</Th>
              </Show>
              <th scope="col" class="wn-does">
                {tl('Does it matter?')}
              </th>
            </tr>
          </thead>
          <For each={GROUPS}>
            {(g) => (
              <tbody>
                <tr class="wn-group">
                  <th scope="rowgroup" colSpan={view() === 'gap' ? 5 : 8}>
                    <span>{tl(g.name)}</span>
                    <Show when={g.note}>{(n) => <small>{tl(n())}</small>}</Show>
                  </th>
                </tr>
                <For each={props.r.traits.filter((t) => t.group === g.id)}>
                  {(t) => (
                    <tr data-trait={t.id}>
                      <th scope="row" data-tip={TRAITS[t.id].about}>
                        {tl(TRAITS[t.id].name)}
                        <small>{tlf('{0} winners, {1} failures', num(t.known[0]), num(t.known[1]))}</small>
                      </th>
                      <td>{showTrait(t.id, t.winners)}</td>
                      <td>{showTrait(t.id, t.failures)}</td>
                      <Show
                        when={view() === 'figures'}
                        fallback={
                          <td class="wn-gaph">
                            <Gap t={t} />
                          </td>
                        }
                      >
                        <td>{of(t.apart.pairs)}</td>
                        <td>{t.apart.ci90 ? `${of(t.apart.ci90[0])} – ${of(t.apart.ci90[1])}` : '–'}</td>
                        <td>{of(t.apart.sameWeek)}</td>
                        <td>{`${of(t.apart.halves[0])} · ${of(t.apart.halves[1])}`}</td>
                      </Show>
                      <td class="wn-does">
                        <Word v={t.apart.verdict} />
                        <Show when={t.apart.verdict === 'strong' || t.apart.verdict === 'some'}>
                          <small data-tip="Based on pairs of a winner and a failure with similar distance above the average and similar daily range. The medians for the whole group can point the other way.">
                            {tl((t.apart.pairs ?? 50) > 50 ? 'winners higher, like for like' : 'winners lower, like for like')}
                          </small>
                        </Show>
                      </td>
                    </tr>
                  )}
                </For>
              </tbody>
            )}
          </For>
        </table>
      </div>
      <p class="el-dim sp-note">{tlf('Results are as the companies restate them today. The market’s own traits rest on {0} separate up and down markets, not on {1} setups.', props.r.markets, num(props.r.cases.length))}</p>
    </section>
  );
}

function Journey(props: { r: WinnersResult }) {
  const row = (id: string) => props.r.stages.find((s) => s.id === id);
  const cell = (ids: readonly string[], k: number, show: (v: number) => string) => ids.map((id) => row(id)?.at[k]).map((v) => (v === null || v === undefined ? '–' : show(v))).join(' / ');
  return (
    <section class="el-box wn-box">
      <h4>{tl('A winner’s journey, stage by stage')}</h4>
      <p class="el-dim sp-note">{tlf('The middle one of {0} winners whose trend is over. A top is known only afterwards: nothing in its column is a rule to buy or sell by.', num(props.r.finished))}</p>
      <div class="el-scroll">
        <table class="el-table wn-stages">
          <thead>
            <tr>
              <th scope="col" aria-label={tl('Figure')} />
              <For each={STAGE_NAMES}>{(n) => <th scope="col">{tl(n)}</th>}</For>
            </tr>
          </thead>
          <tbody>
            <For each={STAGES}>
              {(s) => (
                <tr>
                  <th scope="row" data-tip={s.about}>
                    {tl(s.name)}
                    <Show when={(row(s.ids[0])?.known[1] ?? 0) < props.r.finished * 0.9}>
                      <small>{tlf('{0} winners', num(Math.max(...(row(s.ids[0])?.known ?? [0]))))}</small>
                    </Show>
                  </th>
                  <For each={STAGE_NAMES}>{(_, k) => <td>{cell(s.ids, k(), s.show)}</td>}</For>
                </tr>
              )}
            </For>
          </tbody>
        </table>
      </div>
    </section>
  );
}

function Signs(props: { r: WinnersResult }) {
  return (
    <section class="el-box wn-box">
      <h4>{tl('Was there a warning before the top?')}</h4>
      <p class="el-dim sp-note">
        {tlf('The eight weeks to the top against ordinary weeks in the middle of the same rise, of {0} winners that rose for 16 weeks or more. A top is the highest price there was, so strength before it is bound to show and is no sign; only weakness could be one.', num(props.r.long))}
      </p>
      <div class="el-scroll">
        <table class="el-table wn-signs">
          <thead>
            <tr>
              <Th tip="Each figure covers 8 weeks">{tl('Figure')}</Th>
              <Th tip="The median winner in the 8 weeks before its top">{tl('Before the top')}</Th>
              <Th tip="The median winner in an ordinary 8 weeks of its rise">{tl('Ordinary weeks')}</Th>
              <Th tip="Out of 100 ordinary weeks in the same stock, how many the weeks before the top scored higher than. 50 means no difference.">{tl('Higher than')}</Th>
              <th scope="col" class="wn-does">
                {tl('A warning?')}
              </th>
            </tr>
          </thead>
          <tbody>
            <For each={props.r.signs}>
              {(s) => (
                <tr>
                  <th scope="row" data-tip={SIGNS[s.id]?.about}>
                    {tl(SIGNS[s.id]?.name ?? s.id)}
                  </th>
                  <td>{s.top === null ? '–' : SIGNS[s.id]?.show(s.top)}</td>
                  <td>{s.middle === null ? '–' : SIGNS[s.id]?.show(s.middle)}</td>
                  <td>{s.apart.pairs === null ? '–' : tlf('{0} of 100', s.apart.pairs.toFixed(0))}</td>
                  <td class="wn-does">
                    <Word v={s.apart.verdict} />
                  </td>
                </tr>
              )}
            </For>
          </tbody>
        </table>
      </div>
    </section>
  );
}

const share = (r: Rate) => (r.n ? `${pct0(rate(r))}` : '–');
function Bars(props: { r: WinnersResult }) {
  const most = () => Math.max(1, ...props.r.byMarket.map((p) => rate(both(p)) ?? 0));
  return (
    <section class="el-box wn-box">
      <h4>{tl('Setups that became winners, by market')}</h4>
      <p class="el-dim sp-note">{tl('By the share of stocks above their 50-day average on the day of the setup. Without the setups of the last nine months.')}</p>
      <div class="wn-bars">
        <For each={props.r.byMarket}>
          {(p) => (
            <div class="wn-bar" data-tip={tlf('{0}: {1} setups, {2} winners so far and {3} failures', tl(MARKETS[p.id] ?? p.id), num(both(p).n), num(both(p).won), num(p.failed))}>
              <span>{tl(MARKETS[p.id] ?? p.id)}</span>
              <span class="wn-track">
                <i style={{ width: `${((rate(both(p)) ?? 0) / most()) * 100}%` }} />
              </span>
              <b>{share(both(p))}</b>
              <small>{tlf('{0} setups', num(both(p).n))}</small>
            </div>
          )}
        </For>
      </div>
    </section>
  );
}

function Checklist(props: { r: WinnersResult }) {
  const year = () => props.r.split.slice(0, 4);
  return (
    <section class="el-box wn-box">
      <h4>{tl('Checklist')}</h4>
      <p class="el-dim sp-note">{tlf('Found in setups made by the end of {0}, as they stood a year later, then checked on setups from {1} on.', Number(year()) - 2, year())}</p>
      <Show when={props.r.checks.length} fallback={<p class="sp-note wn-none">{tlf('No trait told winners from failures clearly enough before {0} to be put on a list, or the years before are too few to tell.', year())}</p>}>
        <ul class="wn-checks">
          <For each={props.r.checks}>
            {(c) => (
              <li>
                <span>
                  {tl(askWords(c))}
                  <small>
                    {tlf('Winners with it and without: before {0}, {1} and {2}; from then on, {3} and {4}', year(), share(c.before[0]), share(c.before[1]), share(c.after[0]), share(c.after[1]))}
                  </small>
                </span>
                <span class="wn-held" data-tip={HELD[c.verdict].about}>
                  <i aria-hidden="true">{HELD[c.verdict].mark}</i> {tl(HELD[c.verdict].name)}
                </span>
              </li>
            )}
          </For>
        </ul>
        <div class="el-scroll">
          <table class="el-table wn-bychecks">
            <thead>
              <tr>
                <Th tip="How many of the points above a setup met. Only setups with all the figures are counted.">{tl('Points met')}</Th>
                <Th tip="Of the setups made a year or more before this date, how many had become winners by then">{tlf('Before {0}', year())}</Th>
                <Th tip="Of the setups made from this year on, how many are winners so far">{tlf('From {0}', year())}</Th>
              </tr>
            </thead>
            <tbody>
              <For each={[...props.r.byChecks, props.r.allChecks]}>
                {(p) => (
                  <tr classList={{ 'sp-control': p.id === 'all' }}>
                    <th scope="row">{p.id === 'all' ? tl('All setups') : tlf('{0} of {1}', p.id, props.r.checks.length)}</th>
                    <td>{tlf('{0} of {1}', share(p.before), num(p.before.n))}</td>
                    <td>{tlf('{0} of {1}', share(p.after), num(p.after.n))}</td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </div>
      </Show>
      <p class="el-dim sp-note">{tl('The figures from before flatter each point: it was picked for them. On prices of pure chance about three points in ten held up as well. And the later years were read by the four studies before this one: a clue, not proof.')}</p>
    </section>
  );
}

function Parts(props: { rows: readonly Part[]; first: string; name(p: Part): string }) {
  return (
    <div class="el-scroll">
      <table class="el-table wn-parts">
        <thead>
          <tr>
            <th scope="col">{tl(props.first)}</th>
            <Th tip="How many">{tl('Setups')}</Th>
            <Th tip="Setups up 50% or more so far">{tl('Winners')}</Th>
            <Th tip="Winners as a share of all setups in this row">{tl('Share')}</Th>
            <Th tip="Setups whose trend ended without reaching 15%">{tl('Failures')}</Th>
            <Th tip="Setups still in their trend that have not reached 50%">{tl('Still going')}</Th>
          </tr>
        </thead>
        <tbody>
          <For each={props.rows}>
            {(p) => (
              <tr>
                <th scope="row">{props.name(p)}</th>
                <td>{num(both(p).n)}</td>
                <td>{num(both(p).won)}</td>
                <td>{share(both(p))}</td>
                <td>{num(p.failed)}</td>
                <td>{num(p.going)}</td>
              </tr>
            )}
          </For>
        </tbody>
      </table>
    </div>
  );
}

const COLS: { id: SortKey; name: string; tip: string; text(c: CaseRow): string }[] = [
  { id: 'setup', name: 'Set up', tip: 'The date of the setup', text: (c) => dayWords(c.setup) },
  { id: 'rise', name: 'Rise', tip: 'The gain from the next open after the setup to the highest close of the trend. For trends still running, the gain so far.', text: (c) => signed0(c.rise) },
  { id: 'weeks', name: 'Weeks', tip: 'Weeks from the setup to the top', text: (c) => (c.ended === 'open' ? '–' : String(Math.round(c.weeks[1]))) },
  { id: 'top', name: 'Top', tip: 'The date of the highest close. Not shown for trends still running.', text: (c) => (c.ended === 'open' ? '–' : dayWords(c.top)) },
  { id: 'outcome', name: 'Became', tip: 'A winner gained 50% or more. A failure ended without reaching 15%.', text: (c) => tl(OUTCOMES[c.outcome]) },
];

export function Winners(props: { r: WinnersResult; runId: string; panel: EdgeLabPanelState }) {
  const r = () => props.r;
  const [open, setOpen] = createSignal<number | null>(null);
  const [filter, setFilter] = createSignal<Filter>({ text: '', outcome: 'winner', kind: '', year: '' });
  const [sort, setSort] = createSignal<{ by: SortKey; down: boolean }>({ by: 'rise', down: true });
  const [most, setMost] = createSignal(PAGE);
  const [saved, setSaved] = createSignal(false);
  let box!: HTMLDivElement;
  const set = (f: Partial<Filter>) => (setFilter({ ...filter(), ...f }), setMost(PAGE));
  const rows = createMemo(() => listed(r().cases, filter(), sort().by, sort().down));
  const years = createMemo(() => [...new Set(r().cases.map((c) => c.setup.slice(0, 4)))].sort());
  const all = () => r().cases.length;
  const reached = (k: 0 | 1 | 2) => pct0(part(r().score.reached[k], all()));
  /** The panel's own scrolling box. */
  const scroller = () => box.closest('.el-body');
  let was = 0;
  const show = (n: number) => {
    was = scroller()?.scrollTop ?? 0;
    setOpen(n);
    scroller()?.scrollTo({ top: 0 });
  };
  const back = () => {
    const n = open();
    setOpen(null);
    scroller()?.scrollTo({ top: was });
    box.querySelector<HTMLElement>(`[data-case="${n}"] button`)?.focus({ preventScroll: true });
  };
  return (
    <div class="el-results sp wn" ref={box}>
      <Show when={open() !== null}>
        <WinnerStory c={r().cases[open()!]!} n={open()!} runId={props.runId} market={r().market} panel={props.panel} back={back} />
      </Show>
      <div class="el-results" hidden={open() !== null}>
        <div class="el-head">
          <b class="wn-title">{tl('Winners study')}</b>
          <span class="grow" />
          <button class="el-btn" data-tip="Save every setup and all the figures to your computer as one file" onClick={() => (saveText(winnersFileName(r()), (made, version) => winnersText(r(), made, version)), setSaved(true))}>
            {tl(saved() ? 'Saved' : 'Export')}
          </button>
        </div>
        <p class="el-dim sp-note">{tl('What stocks that made big moves looked like before, during and at the top, beside stocks with the same setup that failed.')}</p>
        <div class="wn-tiles">
          <Tile label={tl('Setups followed')} value={num(all())} sub={tlf('{0} to {1}', r().cases[0]?.setup.slice(0, 4) ?? '–', dayWords(r().to))} tip="Counts one setup per trend, for every company that had one" />
          <Tile label={tl('Reached +25%')} value={reached(0)} sub={tlf('{0} setups', num(r().score.reached[0]))} tip="Share of setups that closed up 25% or more before the trend ended, measured from the next open after the setup" />
          <Tile label={tl('Reached +50%')} value={reached(1)} sub={tlf('{0}: the winners', num(r().score.reached[1]))} tip={`Share of setups that closed up 50% or more. ${num(r().score.open)} are still running below that and count as not there yet.`} />
          <Tile label={tl('Reached +100%')} value={reached(2)} sub={tlf('{0} setups', num(r().score.reached[2]))} />
          <Tile label={tl('Setup to top')} value={weeksTxt(r().score.weeks)} sub={tl('middle winner')} tip={`Based on ${num(r().finished)} winners whose trend is over`} />
          <Tile label={tl('Lost before the end')} value={pct0(r().score.back === null ? null : -r().score.back!)} sub={tl('from the top to the exit')} tip="The median winner’s drop from its highest close to the weekly close below the 30-week average" />
        </div>
        <section class="el-verdict sp-head warn" aria-label={tl('In short')}>
          <p class="sp-first">{say(headline(r()))}</p>
          <ul class="sp-said">
            <For each={lines(r())}>{(l) => <li>{say(l)}</li>}</For>
          </ul>
        </section>
        <Traits r={r()} />
        <Journey r={r()} />
        <Signs r={r()} />
        <div class="wn-two">
          <Bars r={r()} />
          <Checklist r={r()} />
        </div>
        <section class="el-box wn-box wn-list">
          <h4>{tl('The stories')}</h4>
          <p class="el-dim sp-note">{tl('Every setup followed. Click one to see its whole trend, with volume, the market and its results lined up under the price.')}</p>
          <div class="el-row">
            <input class="el-in wn-find" placeholder={tl('Stock or sector')} aria-label={tl('Filter by stock or sector')} value={filter().text} onInput={(e) => set({ text: e.currentTarget.value })} />
            <select class="el-sel" aria-label={tl('What it became')} value={filter().outcome} onChange={(e) => set({ outcome: e.currentTarget.value as Filter['outcome'] })}>
              <option value="">{tl('Winners, failures and the rest')}</option>
              <For each={Object.entries(OUTCOMES)}>{([id, name]) => <option value={id}>{tl(name)}</option>}</For>
            </select>
            <select class="el-sel" aria-label={tl('Setup')} value={filter().kind} onChange={(e) => set({ kind: e.currentTarget.value as Filter['kind'] })}>
              <option value="">{tl('Every setup')}</option>
              <For each={Object.entries(KINDS)}>{([id, name]) => <option value={id}>{tl(name)}</option>}</For>
            </select>
            <select class="el-sel" aria-label={tl('Year')} value={filter().year} onChange={(e) => set({ year: e.currentTarget.value })}>
              <option value="">{tl('Every year')}</option>
              <For each={years()}>{(y) => <option value={y}>{y}</option>}</For>
            </select>
            <span class="el-dim">{tlf('{0} of {1}', num(rows().length), num(all()))}</span>
          </div>
          <div class="el-scroll">
            <table class="el-table wn-cases">
              <thead>
                <tr>
                  <For each={[{ id: 'symbol' as const, name: 'Stock', tip: 'Sort by name' }, ...COLS]}>
                    {(c) => (
                      <th scope="col" aria-sort={sort().by === c.id ? (sort().down ? 'descending' : 'ascending') : undefined}>
                        <button class="el-link" classList={{ on: sort().by === c.id }} data-tip={c.tip} onClick={() => setSort({ by: c.id, down: sort().by === c.id ? !sort().down : c.id !== 'symbol' })}>
                          {tl(c.name)}
                          {sort().by === c.id ? (sort().down ? ' ↓' : ' ↑') : ''}
                        </button>
                      </th>
                    )}
                  </For>
                  <th scope="col">{tl('Setup')}</th>
                </tr>
              </thead>
              <tbody>
                <For each={rows().slice(0, most())}>
                  {({ c, n }) => (
                    <tr class="pick" data-case={n} onClick={() => show(n)}>
                      <th scope="row">
                        <button class="el-link" onClick={(e) => (e.stopPropagation(), show(n))}>
                          {c.symbol}
                        </button>
                        <Show when={c.sector}>{(s) => <small>{s()}</small>}</Show>
                      </th>
                      <For each={COLS}>{(col) => <td>{col.text(c)}</td>}</For>
                      <td>{c.setups.map((k) => tl(KINDS[k])).join(', ')}</td>
                    </tr>
                  )}
                </For>
              </tbody>
            </table>
          </div>
          <Show when={rows().length > most()}>
            <div class="el-row">
              <button class="el-btn wn-more" onClick={() => setMost(most() + PAGE)}>
                {tlf('Show {0} more', Math.min(PAGE, rows().length - most()))}
              </button>
            </div>
          </Show>
          <Show when={!rows().length}>
            <div class="el-empty">{tl('No setup fits these filters.')}</div>
          </Show>
        </section>
        <Fold title="By year, and by kind of setup">
          <Parts rows={r().byYear} first="Year" name={(p) => p.id} />
          <Parts rows={r().bySetup} first="Setup" name={(p) => tl(KINDS[p.id as keyof typeof KINDS])} />
          <p class="el-dim sp-note">{tl('A stock can be on more than one list the same day. By kind of setup, those of the last nine months are left out.')}</p>
        </Fold>
        <Fold title="How it was done, and what it cannot tell">
          <ul class="sp-notes">
            <For each={notes(r())}>{(n) => <li>{n}</li>}</For>
          </ul>
        </Fold>
        <TornFold torn={r().torn} trades={r().left.torn} />
      </div>
    </div>
  );
}

export default Winners;
