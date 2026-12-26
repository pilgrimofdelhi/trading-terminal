/** Pieces of Edge Lab's whole-market answers (./Parts, ./MyEntry, ./Tracking). */
import { For, type JSX, Show } from 'solid-js';
import { type Gap, points, type Torn, WORDS } from '../lib/studies';
import { tl, tlf } from '../lib/i18n';

export const whole = (v: number | null | undefined) => (v === null || v === undefined ? '–' : `${Math.round(v)}%`);
export const one = (v: number | null | undefined) => (v === null || v === undefined ? '–' : `${v.toFixed(1)}%`);
export const tone = (v: number | null | undefined) => (v === null || v === undefined || Math.abs(v) < 0.05 ? '' : v > 0 ? 'pos' : 'neg');

export function Th(props: { tip: string; children: JSX.Element }) {
  return (
    <th scope="col" data-tip={props.tip}>
      {props.children}
    </th>
  );
}
export function Fold(props: { title: string; open?: boolean; children: JSX.Element }) {
  return (
    <details class="el-box el-fold" open={props.open}>
      <summary>{tl(props.title)}</summary>
      {props.children}
    </details>
  );
}
/** A difference and whether it is clear. */
export function Against(props: { g: Gap | null | undefined; words?: typeof WORDS; good?: 'up' | 'down' }) {
  const good = () => props.good ?? 'up';
  return (
    <td
      class={props.g?.verdict === 'up' || props.g?.verdict === 'down' ? (props.g.verdict === good() ? 'pos' : 'neg') : ''}
      data-tip={props.g?.ci90 ? tlf('90% confidence range: {0} to {1} points', points(props.g.ci90[0]), points(props.g.ci90[1])) : undefined}
    >
      {props.g ? `${props.g.verdict === 'few' && !props.g.ci90 ? '' : `${points(props.g.gap)} · `}${tl((props.words ?? WORDS)[props.g.verdict])}` : '–'}
    </td>
  );
}

/** A text made now, in India's time, saved to the owner's computer. */
export function saveText(name: string, text: (made: string, version: string) => string): void {
  const made = new Date(Date.now() + 19_800_000).toISOString().slice(0, 16).replace('T', ' ');
  const url = URL.createObjectURL(new Blob([text(made, import.meta.env.VERSION ?? '')], { type: 'text/markdown;charset=utf-8' }));
  const a = document.createElement('a');
  a.href = url;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 30_000);
}

export interface Col<T> {
  name: string;
  tip: string;
  /** What the cell says, and its colour's figure; or a difference with its verdict. */
  text?(r: T): string;
  sign?(r: T): number | null | undefined;
  gap?(r: T): Gap | null;
}

export function Table<T extends { id: string }>(props: { class: string; rows: readonly T[]; first: string; name(r: T): string; about?(r: T): string | undefined; marked?(r: T): boolean; cols: readonly Col<T>[]; children?: JSX.Element }) {
  return (
    <div class="el-scroll">
      <table class={`el-table ${props.class}`}>
        <thead>
          <tr>
            <Th tip="These stay in a fixed order and are not ranked by result">{tl(props.first)}</Th>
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

/** The days a price tore apart overnight, by name, and the trades left out for them. */
export function TornFold(props: { torn: Torn[]; trades: number; children?: JSX.Element }) {
  const days = (): (Torn & { id: string })[] => props.torn.map((t) => ({ ...t, id: `${t.symbol} ${t.day}` }));
  return (
    <Fold title="Prices that tore apart, left out">
      <p class="sp-note">
        {tlf(props.torn.length ? '{0} trades were held or read across a day that opened over 40% under the close before, or two thirds over it, with no split, bonus or demerger known. These are the days to check.' : 'No stock opened over 40% under its last close, or two thirds over it, in any of these trades.', props.trades)}
      </p>
      {props.children}
      <Show when={props.torn.length}>
        <Table class="xp-torn" first="Stock" rows={days()} name={(t) => days().find((d) => d.id === t.id)!.symbol} cols={TORN} />
      </Show>
    </Fold>
  );
}
const TORN: readonly Col<Torn & { id: string }>[] = [
  { name: 'Day', tip: 'The day of the unexplained price jump', text: (t) => t.day },
  { name: 'Overnight', tip: 'The open compared with the previous close', text: (t) => `${t.change > 0 ? '+' : '−'}${Math.abs(t.change).toFixed(1)}%` },
  { name: 'Trades left out', tip: 'How many trades were left out because of it', text: (t) => String(t.trades) },
];
