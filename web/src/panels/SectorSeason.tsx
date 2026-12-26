/**
 * The Sectors panel's Seasonality view: each sector's (or industry's, theme's,
 * NSE sector index's) price return by calendar year, quarter or month, a cell
 * tinted by its rank in its column, NIFTY 50 underneath for reference. Rows
 * can be hidden (kept with the layout). A name clicked lists the stocks
 * Stonky files under it with their return that year so far; a cell clicked,
 * over that cell's period. A stock clicked opens on the linked chart. To the
 * owner, years before NSE's own files (2018) come from Dhan's daily bars: left
 * of a dashed line, and for Stonky's groups in italics (built from today's
 * members). The average of all years shows the month or quarter running now
 * beside its average. The figures: lib/sector-season; the closes: bins/server
 * sector_season.rs.
 */
import { createMemo, createResource, createSignal, For, Show } from 'solid-js';
import { Segmented } from '../components/controls';
import { MarketLogo } from '../lib/exchanges';
import { loadHoldings, marketOfHolding } from '../lib/holdings';
import { Icon } from '../lib/icons';
import { tl, tlf } from '../lib/i18n';
import { symbolOf } from '../lib/markets';
import { cellOf, cellTip, colName, colOld, columns, firstYear, fromNse, nextSort, nseYear, num, periodCache, rankTable, readSeason, sortRows, step, STEPS, storedSeason, table, yearNow, yearsOf, type Cell, type Col, type SeasonSettings, type Series, type Source } from '../lib/sector-season';
import type { SectorsPanelState } from '../workspace/model';
import { doc, marketOf, patchPanel } from '../workspace/store';
import './sector-season.css';

interface Answer {
  source: Source;
  /** The newest day read: of the indices' file for NSE indices, else the stocks'; NIFTY 50's, the indices'. */
  asOf: number | null;
  niftyAsOf?: number | null;
  /** When NSE's own files start: before it, closes are Dhan's daily bars (to the owner). */
  nseFrom?: number | null;
  /** Older closes in it: `some`; `waiting` (the owner's History download has fetched none yet); `off` (not signed in). */
  older?: 'some' | 'waiting' | 'off';
  nifty: Series;
  series: Series[];
}
interface StockSeries {
  market: string;
  ticker: string;
  name: string | null;
  closes: [number, number][];
}
interface StocksAnswer {
  name: string;
  groups: [string, string][];
  asOf?: number | null;
  nseFrom?: number | null;
  /** How many stocks are filed under it, and whether only the first of them were sent. */
  total?: number;
  capped?: boolean;
  stocks: StockSeries[];
}

const KEEP_MS = 10 * 60_000;
const held = new Map<string, { at: number; asked: number; answer: Promise<unknown> }>();

/** An answer, kept a while; asked again once the panel's Refresh is pressed (`asked` past the one kept). */
function get<T>(url: string, asked: number): Promise<T> {
  const hit = held.get(url);
  if (hit && hit.asked === asked && Date.now() - hit.at < KEEP_MS) return hit.answer as Promise<T>;
  const answer = fetch(url, asked ? { cache: 'no-cache' } : undefined).then(async (res) => {
    const body = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(body.error || `the server answered ${res.status}`);
    return body as T;
  });
  held.set(url, { at: Date.now(), asked, answer });
  answer.catch(() => held.get(url)?.answer === answer && held.delete(url));
  return answer;
}

const SOURCE_ITEMS: { id: Source; label: string; tip: string; what: string }[] = [
  { id: 'nse', label: 'NSE indices', what: 'NSE sector indices', tip: 'Use NSE’s own sector indices, such as Nifty Bank, Nifty IT and Nifty Pharma. Returns are price returns, as published by NSE.' },
  { id: 'sector', label: 'Sectors', what: 'sectors', tip: 'Use Stonky’s 22 sectors. Each is an equal-weight index of the NSE stocks in that sector today.' },
  { id: 'industry', label: 'Industries', what: 'industries', tip: 'Use Stonky’s industries. Each is an equal-weight index of the NSE stocks in that industry today.' },
  { id: 'theme', label: 'Themes', what: 'themes', tip: 'Use your custom themes, such as Defence, Railways, PSU Banks and EMS. Each is an equal-weight index of its stocks today.' },
];

/** The column a name clicked lists its stocks over: this year (so far). */
const ytdCol = (now: number, asOf: number | null | undefined): Col => columns({ unit: 'year', year: null }, yearNow(now), now, asOf)[0]!;

/** The arrow keys' moves in the table: rows, columns. */
const ARROWS: Record<string, [number, number]> = { ArrowLeft: [0, -1], ArrowRight: [0, 1], ArrowUp: [-1, 0], ArrowDown: [1, 0] };

/** `refresh`: the panel's Refresh presses, each asking the server again and taking today afresh. */
export default function SectorSeason(props: { panel: SectorsPanelState; refresh?: number; onOpen(market: string): void }) {
  const s = createMemo(() => readSeason(props.panel.ss));
  const set = (patch: Partial<SeasonSettings>) => patchPanel(props.panel.id, { ss: storedSeason({ ...s(), ...patch }) });
  const asked = () => props.refresh ?? 0;
  // Today (the running month, YTD) as of the last Refresh: not frozen at the panel's first showing.
  const nowOf = createMemo(() => (asked(), Date.now()));
  const [data] = createResource(
    () => `${s().src}|${asked()}`,
    (key) => get<Answer>(`/api/sector-seasonality?source=${key.split('|')[0]}`, asked()),
  );
  // Read only once in (`state`): a resource read while it loads would put the whole view in the panel's
  // Suspense fallback, and one read after it failed throws to the panel's error boundary.
  const got = () => (data.state === 'ready' ? data() : undefined);
  const failed = () => (data.error ? String((data.error as Error)?.message ?? data.error) : null);
  const hidden = createMemo(() => new Set(s().hidden[s().src] ?? []));
  // Dhan's older closes, when the answer has any: all of them, or only from NSE's own files on (the History chooser).
  const nseFrom = () => got()?.nseFrom ?? null;
  const hasOld = () => got()?.older === 'some' && nseFrom() != null;
  const trim = () => hasOld() && s().from === 'nse';
  const markOld = () => (hasOld() && s().from === 'all' ? nseFrom() : null);
  const nseY = () => (nseFrom() != null ? nseYear(nseFrom()!) : 2018);
  const all = createMemo(() => {
    const list = got()?.series ?? [];
    return trim() ? list.map((x) => ({ ...x, closes: fromNse(x.closes, nseFrom()) })) : list;
  });
  const shown = createMemo(() => all().filter((x) => !hidden().has(x.name)));
  const view = createMemo(() => ({ unit: s().unit, year: s().unit === 'year' ? null : s().year }));
  // Columns from the first year any series of the source has, shown or not: hiding one does not move them.
  const first = createMemo(() => firstYear(all(), nowOf()));
  const years = createMemo(() => yearsOf(all(), nowOf()));
  const asOf = () => got()?.asOf;
  const built = createMemo(() => table(shown(), view(), nowOf(), first(), asOf(), markOld()));
  const nifty = createMemo(() => {
    const raw = got()?.nifty;
    const n = raw && trim() ? { ...raw, closes: fromNse(raw.closes, nseFrom()) } : raw;
    return n && n.closes.length ? table([n], view(), nowOf(), first(), got()?.niftyAsOf ?? asOf(), markOld()).rows[0]! : null;
  });
  // The dashed line: before the first column of NSE's own files, when an older one is shown.
  const divider = (c: number) => {
    const cols = built().cols;
    const from = markOld();
    return c > 0 && from != null && colOld(cols[c - 1]!, from) && !colOld(cols[c]!, from);
  };
  const ranked = createMemo(() => {
    const { rows, cols } = built();
    const r = rankTable(rows, cols.length);
    return { byName: new Map(rows.map((row, i) => [row.name, r.rank[i]!])), count: r.count };
  });
  const rows = createMemo(() => sortRows(built().rows, s().sort, built().cols.map((c) => c.id)));
  const hiddenCount = () => all().length - shown().length;

  // ------------------------------------------------------------ the chooser of rows
  const [choosing, setChoosing] = createSignal(false);
  const [query, setQuery] = createSignal('');
  const setHidden = (names: string[]) => set({ hidden: { ...s().hidden, [s().src]: names } });
  const toggle = (name: string) => setHidden(hidden().has(name) ? [...hidden()].filter((n) => n !== name) : [...hidden(), name]);
  const matching = createMemo(() => {
    const q = query().trim().toLowerCase();
    return all().filter((x) => !q || x.name.toLowerCase().includes(q));
  });

  // ------------------------------------------------------------ the stock list
  const [open, setOpen] = createSignal<{ name: string; market: string; col: Col; colIndex: number | null } | null>(null);
  const [only, setOnly] = createSignal<'all' | 'watch' | 'held'>('all');
  const [stockSort, setStockSort] = createSignal<{ by: 'name' | 'ret'; dir: 1 | -1 }>({ by: 'ret', dir: -1 });
  const [stocks] = createResource(
    () => (open() ? `${asked()}|${open()!.market}` : undefined),
    (key) => get<StocksAnswer>(`/api/sector-seasonality/stocks?market=${encodeURIComponent(key.slice(key.indexOf('|') + 1))}`, asked()),
  );
  const listed = () => (stocks.state === 'ready' ? stocks() : undefined);
  const watched = createMemo(() => new Set(doc.watch.lists.flatMap((l) => l.items).filter((m) => !m.startsWith('#'))));
  const holdings = createMemo(() => new Set(loadHoldings().map((h) => marketOfHolding(h.instrument))));
  const stockRows = createMemo(() => {
    const o = open();
    const answer = listed();
    if (!o || !answer) return [];
    const keep = only() === 'watch' ? watched() : only() === 'held' ? holdings() : null;
    const from = answer.nseFrom ?? nseFrom();
    const cut = trim() && from != null;
    const out = answer.stocks.filter((x) => !keep || keep.has(x.market)).map((x) => ({ ...x, cell: cellOf(periodCache(cut ? fromNse(x.closes, from) : x.closes, nowOf(), answer.asOf), o.col, markOld() == null ? null : from) }));
    const { by, dir } = stockSort();
    return out.sort((a, b) => {
      if (by === 'name') return dir * a.ticker.localeCompare(b.ticker);
      const x = a.cell.v;
      const y = b.cell.v;
      if (x === null || y === null) return x === null && y === null ? a.ticker.localeCompare(b.ticker) : x === null ? 1 : -1;
      return dir * (x - y) || a.ticker.localeCompare(b.ticker);
    });
  });
  const showRow = (name: string, market: string, colIndex: number | null) => {
    const col = colIndex === null ? ytdCol(nowOf(), asOf()) : built().cols[colIndex]!;
    const cur = open();
    if (cur && cur.market === market && cur.colIndex === colIndex) return setOpen(null);
    setOpen({ name, market, col, colIndex });
  };
  const sortStocks = (by: 'name' | 'ret') => setStockSort((c) => (c.by === by ? { by, dir: (c.dir * -1) as 1 | -1 } : { by, dir: by === 'name' ? 1 : -1 }));

  const arrow = (col: string) => {
    const so = s().sort;
    const name = col === 'name';
    return so && so.col === col ? (so.dir === 'desc' ? (name ? '▲' : '▼') : name ? '▼' : '▲') : '';
  };
  const what = () => SOURCE_ITEMS.find((x) => x.id === s().src)!.what;

  // ------------------------------------------------------------ the keyboard in the table
  // One cell of the ranked rows is in the Tab order at a time; the arrows (Home, End) move it, Enter or Space opens it.
  let gridEl: HTMLTableElement | undefined;
  const [at, setAt] = createSignal<[number, number]>([0, 0]);
  const atNow = (): [number, number] => [Math.max(0, Math.min(at()[0], rows().length - 1)), Math.max(0, Math.min(at()[1], built().cols.length - 1))];
  const moveTo = (r: number, c: number) => {
    const rr = Math.max(0, Math.min(r, rows().length - 1));
    const cc = Math.max(0, Math.min(c, built().cols.length - 1));
    setAt([rr, cc]);
    gridEl?.querySelector<HTMLElement>(`[data-at="${rr}:${cc}"]`)?.focus();
  };
  const cellKey = (e: KeyboardEvent, r: number, c: number, open: () => void) => {
    const last = built().cols.length - 1;
    const by = ARROWS[e.key];
    if (by) moveTo(r + by[0], c + by[1]);
    else if (e.key === 'Home') moveTo(e.ctrlKey ? 0 : r, 0);
    else if (e.key === 'End') moveTo(e.ctrlKey ? rows().length - 1 : r, last);
    else if (e.key === 'Enter' || e.key === ' ') open();
    else return;
    e.preventDefault();
  };

  const cellTd = (name: string, market: string, cell: Cell, c: number, rank: number | null, ref: boolean, r = -1) => {
    const col = () => built().cols[c]!;
    const tone = () => (ref || rank === null ? null : step(rank, ranked().count[c] ?? 0));
    const on = () => {
      const o = open();
      return !ref && !!o && o.market === market && o.colIndex === c;
    };
    const what = () => (ref ? `${cellTip(name, col(), cell, null, 0, 0)}\nShown for reference and not ranked` : cellTip(name, col(), cell, rank, ranked().count[c] ?? 0, hiddenCount()));
    const tip = () => `${what()}${ref || cell.v === null ? '' : '\nClick or press Enter to see its stocks over this period'}`;
    const pick = () => !ref && cell.v !== null && showRow(name, market, c);
    return (
      <td
        class="sse-c"
        classList={{ [`sse-s${tone()}`]: tone() !== null, 'sse-none': cell.v === null && !cell.now, 'sse-tot': col().kind === 'period' && col().unit === 'year' && s().unit !== 'year', 'sse-on': on(), 'sse-run': col().kind === 'period' && (col() as { partial: boolean }).partial, 'sse-old': !ref && !!cell.old && col().kind === 'period' && s().src !== 'nse', 'sse-div': divider(c) }}
        data-tip={tip()}
        data-at={ref ? undefined : `${r}:${c}`}
        tabIndex={ref ? undefined : atNow()[0] === r && atNow()[1] === c ? 0 : -1}
        aria-label={ref ? undefined : what().replaceAll('\n', '. ')}
        aria-selected={ref ? undefined : on()}
        onFocus={() => !ref && setAt([r, c])}
        onKeyDown={(e) => !ref && cellKey(e, r, c, pick)}
        onClick={pick}
      >
        {num(cell.v)}
        <Show when={cell.now}>{(p) => <span class="sse-now">{tl('now')} {num(p().ret)}</span>}</Show>
      </td>
    );
  };

  return (
    <div
      class="sse"
      classList={{ 'sse-open': !!open() }}
      // Focus held in the view wherever it is clicked, for its Esc.
      tabIndex={-1}
      onKeyDown={(e) => {
        if (e.key !== 'Escape') return;
        if (choosing()) setChoosing(false);
        else if (open()) setOpen(null);
        else return;
        e.stopPropagation();
      }}
    >
      <div class="sse-bar">
        <Segmented items={SOURCE_ITEMS.map((x) => ({ id: x.id, label: tl(x.label), tip: x.tip }))} value={s().src} onChange={(src) => (setOpen(null), set({ src, sort: null }))} label={tl('Which groups')} />
        <Segmented
          items={[
            { id: 'year' as const, label: tl('Years'), tip: 'Show one column per calendar year, oldest first. The current year is year to date.' },
            { id: 'quarter' as const, label: tl('Quarters'), tip: 'Show Q1 to Q4 for the year you choose, or each quarter’s average over all years' },
            { id: 'month' as const, label: tl('Months'), tip: 'Show January to December for the year you choose, or each month’s average over all years to see seasonality' },
          ]}
          value={s().unit}
          onChange={(unit) => (setOpen(null), set({ unit, sort: null }))}
          label={tl('Columns')}
        />
        <Show when={s().unit !== 'year'}>
          <select class="sse-sel" aria-label={tl('Which year')} data-tip="Choose one year, or the average of all full years to see seasonality" value={s().year === null ? 'avg' : String(s().year)} onChange={(e) => (setOpen(null), set({ year: e.currentTarget.value === 'avg' ? null : Number(e.currentTarget.value) }))}>
            <option value="avg">{tl('Average of all years')}</option>
            <For each={years()}>{(y) => <option value={String(y)}>{y}</option>}</For>
          </select>
        </Show>
        <Show when={hasOld()}>
          <Segmented
            items={[
              { id: 'all' as const, label: tl('All years'), tip: `Use every year with price data. Years before ${nseY()} come from Dhan’s daily bars.` },
              { id: 'nse' as const, label: `${tl('From')} ${nseY()}`, tip: `Use only ${nseY()} onward, when NSE’s own daily files begin. Averages cover these years alone.` },
            ]}
            value={s().from}
            onChange={(from) => (setOpen(null), set({ from }))}
            label={tl('History')}
          />
        </Show>
        <span class="spacer" />
        <button class="tb" classList={{ on: choosing() }} aria-expanded={choosing()} data-tip={`Choose which ${what()} to show. Hidden ones are left out of the ranks.`} onClick={() => setChoosing(!choosing())}>
          {tl('Choose rows')} · {shown().length}/{all().length}
        </button>
      </div>
      <Show when={choosing()}>
        <div class="sse-choose">
          <div class="sse-choose-bar">
            <input class="dinput sse-search" placeholder={tl('Search')} aria-label={tl('Search')} value={query()} ref={(el) => setTimeout(() => el.focus())} onInput={(e) => setQuery(e.currentTarget.value)} />
            <button class="tb" data-tip="Show every row" onClick={() => setHidden([])}>
              {tl('All')}
            </button>
            <button class="tb" data-tip="Hide every row, then tick the ones you want" onClick={() => setHidden(all().map((x) => x.name))}>
              {tl('None')}
            </button>
            <button class="iconbtn" aria-label={tl('Close')} data-tip="Close this list (Esc)" onClick={() => setChoosing(false)}>
              <Icon name="close" size={12} />
            </button>
          </div>
          <div class="sse-checks">
            <For each={matching()}>
              {(x) => (
                <label class="sse-check">
                  <input type="checkbox" checked={!hidden().has(x.name)} onChange={() => toggle(x.name)} />
                  <span>{x.name}</span>
                </label>
              )}
            </For>
          </div>
        </div>
      </Show>
      <div class="sse-body">
        <div class="sse-scroll">
          <Show when={!failed()} fallback={<div class="empty warn">{tl('Seasonality not loaded:')} {failed()}</div>}>
            <Show when={got()} fallback={<div class="empty">{tl('Reading the closes')}</div>}>
              <Show when={all().length} fallback={<div class="empty">{tl('No series yet: the server is still reading the history.')}</div>}>
                <table class="sse-grid" classList={{ [`sse-${s().unit}`]: true }} role="grid" aria-label={tl('Price return, %')} aria-readonly="true" ref={gridEl}>
                  <thead>
                    <tr>
                      <th class="sse-name">
                        <button class="sse-h" data-tip="Price return in %. Click to sort by name." onClick={() => set({ sort: nextSort(s().sort, 'name') })}>
                          {tl('Price return, %')}
                          <span class="sse-arrow">{arrow('name')}</span>
                        </button>
                      </th>
                      <For each={built().cols}>
                        {(col) => (
                          <th classList={{ 'sse-tot': col.kind === 'period' && col.unit === 'year' && s().unit !== 'year', 'sse-div': divider(built().cols.indexOf(col)), 'sse-oldh': markOld() != null && colOld(col, markOld()) }}>
                            <button class="sse-h" data-tip={`${colName(col)}. Click to sort best first, again for worst first, and again to sort by name.`} onClick={() => set({ sort: nextSort(s().sort, col.id) })}>
                              {col.label}
                              <span class="sse-arrow">{arrow(col.id)}</span>
                            </button>
                          </th>
                        )}
                      </For>
                    </tr>
                  </thead>
                  <tbody>
                    <For each={rows()}>
                      {(row, r) => (
                        <tr classList={{ 'sse-picked': open()?.market === row.market }}>
                          <th class="sse-name">
                            <button class="sse-n" data-tip={`${row.name}\nClick to see its stocks for this year so far`} onClick={() => showRow(row.name, row.market, null)}>
                              {row.name}
                            </button>
                          </th>
                          <For each={row.cells}>{(cell, c) => cellTd(row.name, row.market, cell, c(), ranked().byName.get(row.name)?.[c()] ?? null, false, r())}</For>
                        </tr>
                      )}
                    </For>
                    <Show when={nifty()}>
                      {(n) => (
                        <tr class="sse-ref">
                          <th class="sse-name">
                            <span class="sse-n" data-tip="NIFTY 50 is shown for reference and not ranked">
                              {n().name}
                            </span>
                          </th>
                          <For each={n().cells}>{(cell, c) => cellTd(n().name, n().market, cell, c(), null, true)}</For>
                        </tr>
                      )}
                    </Show>
                  </tbody>
                </table>
                <div class="sse-legend">
                  <span>{tl('Rank in its column:')}</span>
                  <For each={Array.from({ length: STEPS }, (_, i) => i)}>
                    {(i) => (
                      <span class="sse-key">
                        <i class={`sse-sw sse-s${i}`} />
                        {[tl('bottom fifth'), tl('4th fifth'), tl('middle'), tl('2nd fifth'), tl('top fifth (best)')][i]}
                      </span>
                    )}
                  </For>
                  <span class="dim">
                    {tl('The colour is the rank among the rows shown, not up or down: a negative figure has a minus sign.')} {hiddenCount() ? `${hiddenCount()} ${tl('hidden, not ranked.')} ` : ''}
                    {tl('NIFTY 50 is for reference, not ranked. Blank: no closes yet. Click a name or a cell for its stocks.')}
                  </span>
                  <Show when={s().src !== 'nse'}>
                    <span class="dim" data-tip="Each index uses the stocks in the group today. Stocks that were delisted, dropped out or changed group are missing, so older years can look better than they really were.">
                      {tl('Built from today’s members, so older years may look better than they were.')}
                    </span>
                  </Show>
                  <Show when={markOld() != null}>
                    <span class="dim sse-oldnote" data-tip={`NSE’s own daily files start in ${nseY()}. Earlier years use Dhan’s daily bars, joined where the two sources agree. Choose “From ${nseY()}” to leave them out.`}>
                      {s().src === 'nse' ? `${tl('Left of the dashed line: before')} ${nseY()}, ${tl('from Dhan’s daily bars.')}` : `${tl('Before')} ${nseY()} (${tl('italics, left of the dashed line')}): ${tl('from Dhan’s daily bars of today’s listed members only, so those years lean further on the stocks that survived.')}`}
                    </span>
                  </Show>
                  <Show when={got()?.older === 'waiting'}>
                    <span class="dim">{tlf('Years before {0} appear once the History download (broker status) fetches Dhan’s older daily bars.', nseY())}</span>
                  </Show>
                  <Show when={s().unit !== 'year' && s().year === null}>
                    <span class="dim">{tl('“now”: the month or quarter running, so far; it joins the average once it ends.')}</span>
                  </Show>
                </div>
              </Show>
            </Show>
          </Show>
        </div>
        <Show when={open()}>
          {(o) => (
            <aside class="sse-drawer" aria-label={tl('Stocks')}>
              <div class="sse-dhead">
                <button class="iconbtn" aria-label={tl('Back')} data-tip="Go back to the table (Esc)" ref={(el) => setTimeout(() => el.focus())} onClick={() => setOpen(null)}>
                  <Icon name="close" size={12} />
                </button>
                <div class="sse-dtitle">
                  <b>{o().name}</b>
                  <span class="dim">
                    {colName(o().col)}
                    {listed() ? ` · ${stockRows().length} ${tl('stocks')}` : ''}
                  </span>
                </div>
                <button class="tb" data-tip="Open this group’s index on the linked chart" onClick={() => props.onOpen(o().market)}>
                  <Icon name="path" size={12} />
                </button>
              </div>
              <Show when={watched().size || holdings().size}>
                <Segmented
                  class="sse-only"
                  items={[
                    { id: 'all' as const, label: tl('All'), tip: 'Show every stock Stonky lists in this group' },
                    ...(watched().size ? [{ id: 'watch' as const, label: tl('My watchlists'), tip: 'Show only stocks on your watchlists' }] : []),
                    ...(holdings().size ? [{ id: 'held' as const, label: tl('My holdings'), tip: 'Show only stocks in your loaded holdings' }] : []),
                  ]}
                  value={only()}
                  onChange={setOnly}
                />
              </Show>
              <Show when={listed()?.groups.length === 0 || (listed() && s().src === 'nse')}>
                <div class="sse-dnote dim">
                  {listed()?.groups.length ? `${tl('Stonky’s stocks filed under')} ${listed()!.groups.map((g) => g[1]).join(', ')}: ${tl('NSE’s own list of members may differ.')}` : tl('Stonky files no stocks under a group matching this NSE index.')}
                </div>
              </Show>
              <Show when={listed()?.capped}>
                <div class="sse-dnote">{tlf('Only the first {0} of its {1} stocks are listed here.', listed()!.stocks.length, listed()!.total)}</div>
              </Show>
              <div class="sse-list">
                <Show when={!stocks.error} fallback={<div class="empty warn">{tl('Stocks not loaded:')} {String((stocks.error as Error)?.message ?? stocks.error)}</div>}>
                  <Show when={!stocks.loading} fallback={<div class="empty">{tl('Reading its stocks')}</div>}>
                    <div class="sse-srow sse-shead">
                      <button class="sse-h" onClick={() => sortStocks('name')} data-tip="Sort by symbol">
                        {tl('Stock')}
                        <span class="sse-arrow">{stockSort().by === 'name' ? (stockSort().dir > 0 ? '▲' : '▼') : ''}</span>
                      </button>
                      <button class="sse-h r" onClick={() => sortStocks('ret')} data-tip={o().col.kind === 'avg' ? 'The stock’s average return over the full years it has data for, and how many of those were up' : 'The stock’s price return over this period'}>
                        {o().col.kind === 'avg' ? tl('Avg %') : tl('Return %')}
                        <span class="sse-arrow">{stockSort().by === 'ret' ? (stockSort().dir < 0 ? '▼' : '▲') : ''}</span>
                      </button>
                    </div>
                    <For each={stockRows()} fallback={<div class="empty">{only() === 'all' ? tl('No stocks') : tl('None of your stocks are in it')}</div>}>
                      {(x) => (
                        <button class="sse-srow" classList={{ active: marketOf(props.panel) === x.market }} data-tip={`${x.name ?? x.ticker}\n${cellTip(x.ticker, o().col, x.cell, null, 0, 0)}\nClick to open it on the linked chart`} onClick={() => props.onOpen(x.market)}>
                          <span class="sym">
                            <MarketLogo market={x.market} size={13} />
                            <span class="name">{symbolOf(x.market)}</span>
                          </span>
                          <span class="num r" classList={{ bull: (x.cell.v ?? 0) > 0, bear: (x.cell.v ?? 0) < 0 }}>
                            {x.cell.v === null ? '–' : `${num(x.cell.v)}${o().col.kind === 'avg' ? ` · ${x.cell.up}/${x.cell.n}↑` : ''}`}
                          </span>
                        </button>
                      )}
                    </For>
                  </Show>
                </Show>
              </div>
            </aside>
          )}
        </Show>
      </div>
    </div>
  );
}
