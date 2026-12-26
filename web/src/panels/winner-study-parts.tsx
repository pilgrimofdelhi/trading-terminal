/** Pieces of the Winner Study beside its chart: how the stock behaves, one trend's setup day, every trend in a table, and the owner's own tags and notes. */
import { createEffect, createResource, createSignal, For, on, onCleanup, Show, untrack } from 'solid-js';
import { tl, tlf } from '../lib/i18n';
import { dayWords } from '../lib/studies';
import { behaviour, type History, type Reading, type Rest, type Trend, trendName } from '../lib/winner-study';
import { errorText, notesOf, type Notes, saveNote } from '../lib/winner-study-live';
import { KINDS, pct0, showOwn, signed0, TRAIT_IDS, type TraitId, TRAITS } from '../lib/winners';

const wks = (v: number | null | undefined) => (v === null || v === undefined ? '–' : tlf(Math.round(v) === 1 ? '{0} wk' : '{0} wks', Math.round(v)));

export type Fact = [label: string, value: string, tip?: string];
export function behaviourFacts(h: History, r: Reading): Fact[] {
  const b = behaviour(r);
  const rest = (x: Rest | null) => (x ? `${wks(x.weeks)}, ${signed0(x.depth)}` : '–');
  return [
    [tlf('Trends since {0}', h.from.slice(0, 4)), b.early ? tlf('{0}, and one too early to tell', b.trends) : String(b.trends)],
    ['False starts', String(b.falses), 'Moves above the average that ended before they gained enough to count as a trend'],
    ['Typical rise to top', signed0(b.rise), 'The typical gain from start to top (the median), for trends that have ended'],
    ['Typical weeks to top', wks(b.weeksToTop), 'How long this stock typically takes to reach its top (the median)'],
    ['Typical fall, top to end', signed0(b.back), 'How much this stock typically gives back from its top before the trend ends (the median)'],
    ['Rests in all', String(b.rests), 'Pauses with no new weekly closing high, across all trends'],
    ['Longest rest', rest(b.longest)],
    ['Deepest rest', rest(b.deepest)],
    ['Longest time under', b.under ? wks(b.under.weeks) : '–', 'The longest stretch of weekly closes below the 30-week average'],
  ];
}
/** The figures looked at first; the rest are folded. */
const FIRST: Partial<Record<TraitId, string>> = {
  rating: 'RS rating', underHigh: 'Below 52-week high', overAverage: 'Above 30-week average', range: 'Average daily range', baseDepth: 'Base depth, 10 weeks', pivots: 'Pocket pivots, 10 wks',
  profitNow: 'Profit growth, quarter', salesNow: 'Sales growth, quarter', profitYear: 'Profit growth, full year', salesYear: 'Sales growth, full year', above50: 'Stocks above 50-day',
};
export const setupFacts = (traits: readonly (number | null)[], first: boolean): Fact[] =>
  (first ? (Object.keys(FIRST) as TraitId[]) : TRAIT_IDS.filter((id) => !(id in FIRST))).map((id) => [FIRST[id] ?? TRAITS[id].name, showOwn(id, traits[TRAIT_IDS.indexOf(id)]), TRAITS[id].about]);

export function Facts(props: { rows: readonly Fact[]; second?: readonly Fact[] }) {
  return (
    <dl class="ws-facts">
      <For each={props.rows}>
        {([name, value, tip], i) => (
          <div>
            <dt data-tip={tip ? tl(tip) : undefined}>{tl(name)}</dt>
            <dd>
              {tl(value)}
              <Show when={props.second}>{(s) => <span class="now">{s()[i()]?.[1]}</span>}</Show>
            </dd>
          </div>
        )}
      </For>
    </dl>
  );
}

export function TrendCard(props: { h: History; t: Trend; asOf?: boolean }) {
  const now = () => (props.t.ended === 'open' && !props.asOf ? props.h.now : null);
  return (
    <section class="el-box ws-card">
      <h4>{tl(trendName(props.t))}</h4>
      <Show
        when={props.t.setup}
        fallback={<p class="el-dim">{tl('No list of the Screener had it in this trend: no setup to look at. A setup is the Trend template, a Flat base or a VCP, at most 30% under the 52-week high.')}</p>}
      >
        {(s) => (
          <>
            <p class="el-dim">
              {tlf('On the day of the setup, {0}', dayWords(s().day))}: {s().kinds.map((k) => tl(KINDS[k])).join(', ')}
            </p>
            <Show when={now()}>
              <p class="ws-two">
                <span>{tl('at the setup')}</span>
                <span class="now">{tl('latest day')}</span>
              </p>
            </Show>
            <Facts rows={setupFacts(s().traits, true)} second={now() ? setupFacts(now()!, true) : undefined} />
            <details class="ws-more">
              <summary>{tl('More figures')}</summary>
              <Facts rows={setupFacts(s().traits, false)} second={now() ? setupFacts(now()!, false) : undefined} />
            </details>
          </>
        )}
      </Show>
    </section>
  );
}

export interface TrendCol {
  id: string;
  name: string;
  tip: string;
  text(t: Trend): string;
}
export const TREND_COLS: readonly TrendCol[] = [
  { id: 'started', name: 'Started', tip: 'The week the price closed back above its 30-week average', text: (t) => dayWords(t.start) },
  { id: 'under', name: 'Under before', tip: 'Weeks spent below the average before this trend began', text: (t) => wks(t.under) + (t.underMore ? '+' : '') },
  { id: 'falses', name: 'False starts', tip: 'Failed attempts since the previous trend ended', text: (t) => String(t.falseBefore) },
  { id: 'before', name: 'Pivots before', tip: 'Pocket pivot days in the 10 weeks before the start. They match the dots on the daily chart', text: (t) => String(t.pivots[0]) },
  { id: 'rise', name: 'Rise', tip: 'Gain from the start to the highest close. For a running trend, the gain so far', text: (t) => signed0(t.rise) },
  { id: 'weeks', name: 'Weeks to top', tip: 'Weeks from the start to the highest close', text: (t) => String(Math.round(t.weeksToTop)) },
  { id: 'rests', name: 'Rests', tip: 'How many times the trend paused before its top, and the longest pause', text: (t) => (t.rests.length ? tlf('{0}, max {1}', t.rests.length, wks(Math.max(...t.rests.map((r) => r.weeks)))) : '0') },
  { id: 'inside', name: 'Pivots in rise', tip: 'Pocket pivot days from the start to the top. They match the dots on the daily chart', text: (t) => String(t.pivots[1]) },
  { id: 'back', name: 'Top to end', tip: 'How far the price fell from its top before the trend ended', text: (t) => pct0(t.back) },
  { id: 'ended', name: 'Ended', tip: 'The week the price closed below its 30-week average', text: (t) => (t.end === null ? tl('still going') : t.ended === 'gone' ? tlf('{0}, stopped trading', dayWords(t.end)) : dayWords(t.end)) },
];

export function TrendTable(props: { trends: readonly Trend[]; falses: boolean; pick: string | null; onPick(t: Trend): void }) {
  const rows = () => props.trends.filter((t) => props.falses || t.kind !== 'false');
  return (
    <div class="el-scroll">
      <table class="el-table ws-trends">
        <thead>
          <tr>
            <th scope="col">{tl('Trend')}</th>
            <For each={TREND_COLS}>
              {(c) => (
                <th scope="col" data-tip={tl(c.tip)}>
                  {tl(c.name)}
                </th>
              )}
            </For>
          </tr>
        </thead>
        <tbody>
          <For each={rows()}>
            {(t) => (
              <tr class="pick" classList={{ on: props.pick === t.start, false: t.kind === 'false' }} data-start={t.start} onClick={() => props.onPick(t)}>
                <th scope="row">
                  <button class="el-link" aria-pressed={props.pick === t.start} data-tip={tl('Zoom the chart to this trend')}>
                    {t.n !== null ? t.n : tl(trendName(t))}
                  </button>
                </th>
                <For each={TREND_COLS}>{(c) => <td>{c.text(t)}</td>}</For>
              </tr>
            )}
          </For>
        </tbody>
      </table>
      <Show when={!rows().length}>
        <p class="el-empty">{tl('No trend yet: it takes 30 weeks of prices, and a week over the average after one under it.')}</p>
      </Show>
    </div>
  );
}

/** Tags picked and added; the same for the reasons of Train my eye. */
export function Tags(props: { on: readonly string[]; offer: readonly string[]; label: string; onChange(tags: string[]): void }) {
  const [adding, setAdding] = createSignal(false);
  const all = () => [...new Set([...props.on, ...props.offer])].slice(0, 24);
  const flip = (t: string) => props.onChange(props.on.includes(t) ? props.on.filter((x) => x !== t) : [...props.on, t]);
  const add = (raw: string) => {
    const t = raw.trim().slice(0, 40);
    if (t && !props.on.some((x) => x.toLowerCase() === t.toLowerCase())) props.onChange([...props.on, t]);
    setAdding(false);
  };
  return (
    <div class="ws-tags" role="group" aria-label={props.label}>
      <For each={all()}>
        {(t) => (
          <button class="ws-chip" classList={{ on: props.on.includes(t) }} aria-pressed={props.on.includes(t)} onClick={() => flip(t)}>
            {t}
          </button>
        )}
      </For>
      <Show
        when={adding()}
        fallback={
          <button class="ws-chip add" onClick={() => setAdding(true)}>
            + {tl('add')}
          </button>
        }
      >
        <input
          class="el-in ws-add"
          maxLength={40}
          aria-label={tl('A new tag')}
          ref={(el) => queueMicrotask(() => el.focus())}
          onKeyDown={(e) => {
            if (e.key === 'Enter') add(e.currentTarget.value);
            if (e.key === 'Escape') (e.stopPropagation(), setAdding(false));
          }}
          onBlur={(e) => add(e.currentTarget.value)}
        />
      </Show>
    </div>
  );
}

/** What was read of his notes, and of which stock. */
export interface ReadNotes {
  market: string;
  notes: Notes;
}
/** His tags and notes of the stock, or of the trend picked: kept on his server as they are written. Nothing can be written before
 *  what is there has been read: it would go over it. */
export function MyNotes(props: { market: string; trend: Trend | null; onRead?(n: ReadNotes | null): void }) {
  const [of, setOf] = createSignal<'stock' | 'trend'>('stock');
  const [read, { mutate, refetch }] = createResource(() => props.market, async (market): Promise<ReadNotes> => ({ market, notes: await notesOf(market) }));
  const [trouble, setTrouble] = createSignal('');
  const [saved, setSaved] = createSignal(false);
  /** This stock's, never the last one's while its own are on their way. */
  const got = () => {
    const r = read.error ? undefined : read.latest;
    return r?.market === props.market ? r.notes : null;
  };
  const at = () => (of() === 'trend' && props.trend ? props.trend.start : null);
  const mine = () => {
    const n = got()?.note;
    const t = at();
    return (t ? n?.trends?.[t] : n) ?? { tags: [], note: '' };
  };
  createEffect(() => {
    const notes = got();
    props.onRead?.(notes && { market: props.market, notes });
  });
  let turn = 0;
  const keep = async (market: string, trend: string | null, tags: string[], note: string) => {
    const my = (turn += 1);
    try {
      const notes = await saveNote(market, trend, tags, note);
      if (market !== props.market || my !== turn) return;
      mutate({ market, notes });
      (setTrouble(''), setSaved(true));
    } catch (e) {
      if (market === props.market) setTrouble(errorText(e));
    }
  };
  // Written half a second after the last letter, and at once on leaving it: always to the stock and trend it was typed on.
  let waiting: (() => void) | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const flush = () => {
    clearTimeout(timer);
    const go = waiting;
    waiting = null;
    go?.();
  };
  onCleanup(flush);
  const typed = (text: string) => {
    if (!got()) return;
    const [market, trend, tags] = [props.market, at(), mine().tags];
    waiting = () => void keep(market, trend, tags, text);
    clearTimeout(timer);
    timer = setTimeout(flush, 600);
  };
  const tag = (tags: string[]) => {
    if (!got()) return;
    clearTimeout(timer);
    waiting = null;
    void keep(props.market, at(), tags, area.value);
  };
  let area!: HTMLTextAreaElement;
  // What he is typing is not written over by an answer; another stock's or trend's words are its own.
  createEffect(
    on([() => props.market, at, () => got() !== null], () => {
      flush();
      setTrouble('');
      setSaved(false);
      area.value = untrack(mine).note;
    }),
  );
  return (
    <section class="el-box ws-card ws-mine">
      <h4>{tl('My tags and notes')}</h4>
      <div class="seg-mini" role="group" aria-label={tl('Notes on')}>
        <button classList={{ on: at() === null }} aria-pressed={at() === null} onClick={() => setOf('stock')}>
          {tl('The stock')}
        </button>
        <button classList={{ on: at() !== null }} aria-pressed={at() !== null} disabled={!props.trend} onClick={() => setOf('trend')}>
          {props.trend ? tl(trendName(props.trend)) : tl('A trend')}
        </button>
      </div>
      <fieldset class="ws-write" disabled={!got()}>
        <Tags label={tl('My tags')} on={mine().tags} offer={got()?.tags ?? []} onChange={tag} />
        <textarea ref={area} class="el-in" rows={4} maxLength={4000} aria-label={tl('My notes')} placeholder={tl(got() ? 'What did this one teach?' : '')} onInput={(e) => typed(e.currentTarget.value)} onBlur={flush} />
      </fieldset>
      <Show
        when={read.error}
        fallback={
          <Show when={trouble()} fallback={<small class="el-dim">{tl(!got() ? 'Reading your notes…' : saved() ? 'Saved on your server' : 'Yours alone: kept on your server, never in a picture')}</small>}>
            <small class="el-warn" role="alert">
              {tl('Not saved:')} {trouble()}
            </small>
          </Show>
        }
      >
        <small class="el-warn" role="alert">
          {tl('Your notes could not be read, so none can be written now:')} {errorText(read.error)}
        </small>
        <button class="el-btn" onClick={() => void refetch()}>
          {tl('Try again')}
        </button>
      </Show>
    </section>
  );
}
