/** What the views of Holdings → Analytics are made of: a figure's card, a stock's name, a table that sorts. */
import { createEffect, createMemo, createSignal, For, type JSX, on, Show } from 'solid-js';
import { tl, tlf } from '../lib/i18n';
import { money } from '../lib/trade-journal';

export const rupees = (v: number) => money(v).replace(/^\+/, '');
export const shares = (v: number) => Number(v.toFixed(2)).toLocaleString('en-IN');
export const dayText = (d: string) => new Date(`${d}T00:00:00Z`).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', year: '2-digit', timeZone: 'UTC' });

/** The market whose chart shows a stock, or null. */
export type MarketOf = (r: { key: string; symbol: string }) => string | null;

export function Card(props: { label: string; value: string; sub?: string; tone?: string; tip: string }) {
  return (
    <div class="jr-card" data-tip={props.tip}>
      <span class="jr-card-l">{props.label}</span>
      <b class={`jr-card-v ${props.tone ?? ''}`}>{props.value}</b>
      <Show when={props.sub}>
        <span class="jr-card-s">{props.sub}</span>
      </Show>
    </div>
  );
}

/** A stock's name, a button to its chart where there is one here. */
export function Stock(props: { symbol: string; market: string | null; open(market: string): void }) {
  return (
    <Show when={props.market} fallback={<span data-tip="No chart is available for this stock">{props.symbol}</span>}>
      {(m) => (
        <button class="jr-sym" data-tip="Open the chart with your buys and sells marked" onClick={(e) => (e.stopPropagation(), props.open(m()))}>
          {props.symbol}
        </button>
      )}
    </Show>
  );
}

/** Rows shown at first, and more at a time. */
const PAGE = 50;

export interface Column<T> {
  key: string;
  label: string;
  tip: string;
  /** Not in a narrow panel; `md`, nor in a middling one. */
  hide?: boolean | 'md';
  /** Words: sorted from A first. */
  text?: boolean;
  /** What it sorts by; a row with none stays last either way. */
  value(row: T): string | number | null;
  cell(row: T): JSX.Element;
  tone?(row: T): string;
  /** More to say of a row than the cell holds: a press opens it under the row. Null for a row with nothing more. */
  more?(row: T): string | null;
}

const hidden = (c: { hide?: boolean | 'md' }) => (c.hide === 'md' ? 'ta-hide-md' : c.hide ? 'jr-hide-sm' : '');

/** A list that sorts by any column, each row opening its stock's chart; `first`: the column it starts by, the most first unless `up`. */
export function SortTable<T extends { key: string; symbol: string }>(props: { class?: string; title: string; tip?: string; list: readonly T[]; columns: readonly Column<T>[]; first: string; up?: boolean; active: string; marketOf: MarketOf; open(market: string): void }) {
  const [sort, setSort] = createSignal({ key: props.first, down: !props.up });
  const [most, setMost] = createSignal(PAGE);
  /** The row opened to say more, and by which column. */
  const [opened, setOpened] = createSignal<{ row: T; key: string } | null>(null);
  const more = (r: T) => (opened()?.row === r ? (props.columns.find((c) => c.key === opened()!.key)?.more?.(r) ?? null) : null);
  createEffect(on(() => props.list, () => setMost(PAGE), { defer: true }));
  const sorted = createMemo(() => {
    const { key, down } = sort();
    const column = props.columns.find((c) => c.key === key) ?? props.columns[0]!;
    return props.list
      .map((r, i) => ({ r, i, v: column.value(r) }))
      .sort((a, b) => (a.v === null || b.v === null ? Number(a.v === null) - Number(b.v === null) || a.i - b.i : (a.v < b.v ? -1 : a.v > b.v ? 1 : a.i - b.i) * (down ? -1 : 1)))
      .map((x) => x.r);
  });
  const by = (c: Column<T>) => setSort((s) => ({ key: c.key, down: s.key === c.key ? !s.down : !c.text }));
  return (
    <Show when={props.list.length}>
      <section class="jr-list" aria-label={props.title}>
        <div class="jr-list-head">
          <b data-tip={props.tip}>{props.title}</b>
          <span class="dim">{props.list.length}</span>
        </div>
        <div class="ta-scroll">
          <table class={`jr-table ta-list ${props.class ?? ''}`}>
            <thead>
              <tr>
                <For each={props.columns}>
                  {(c) => (
                    <th scope="col" class={hidden(c)} aria-sort={sort().key === c.key ? (sort().down ? 'descending' : 'ascending') : 'none'}>
                      <button class="ta-sort" classList={{ on: sort().key === c.key }} data-tip={c.tip} onClick={() => by(c)}>
                        {tl(c.label)}
                        <Show when={sort().key === c.key}>
                          <span aria-hidden="true">{sort().down ? ' ▾' : ' ▴'}</span>
                        </Show>
                      </button>
                    </th>
                  )}
                </For>
              </tr>
            </thead>
            <tbody>
              <For each={sorted().slice(0, most())}>
                {(r) => {
                  const market = () => props.marketOf(r);
                  return (
                    <>
                      <tr classList={{ pick: !!market(), active: market() === props.active }} onClick={() => market() && props.open(market()!)}>
                        <For each={props.columns}>
                          {(c) => (
                            <td class={`${hidden(c)} ${c.tone?.(r) ?? ''}`}>
                              <Show when={c.more?.(r)} fallback={c.cell(r)}>
                                {(words) => (
                                  <button class="ta-tell" aria-expanded={more(r) !== null} data-tip={words()} onClick={(e) => (e.stopPropagation(), setOpened((o) => (o?.row === r && o.key === c.key ? null : { row: r, key: c.key })))}>
                                    {c.cell(r)}
                                  </button>
                                )}
                              </Show>
                            </td>
                          )}
                        </For>
                      </tr>
                      <Show when={more(r)}>
                        {(words) => (
                          <tr class="ta-told">
                            <td colspan={props.columns.length}>{words()}</td>
                          </tr>
                        )}
                      </Show>
                    </>
                  );
                }}
              </For>
            </tbody>
          </table>
        </div>
        <Show when={sorted().length > most()}>
          <button class="jr-btn ta-more" onClick={() => setMost((n) => n + PAGE * 4)}>
            {tlf('Show more ({0} left)', sorted().length - most())}
          </button>
        </Show>
      </section>
    </Show>
  );
}
