/**
 * Trade Journal (Phase D): every paper position and Dhan round trip, written
 * down by the server with no input — fills, slippage, stops, partials, the
 * 15:00 review, carries, MTF interest, charges, R and MAE/MFE — with its
 * stats by day, week, template, tag, product, entry time, weekday and stock.
 * Tags, notes and a rating are optional extras. From the chart-drawn journal
 * it replaced: the month's P&L calendar, the streak, net bars in the
 * breakdowns, a trade drawn on its chart, and ↑/↓ through the trades. See
 * lib/trade-journal and docs/phase-d/design.md.
 */
import { batch, createEffect, createMemo, createSignal, For, type JSX, on, onCleanup, onMount, Show } from 'solid-js';
import { linePath } from '../lib/breadth-series';
import { nextLoad, type Loaded, troubleOfLoad, valueOf } from '../lib/trade';
import {
  addTag,
  barOf,
  BASIS,
  calendarOf,
  compactRs,
  type Bar,
  chartScale,
  CHECK_TEXT,
  DEFAULT_FILTERS,
  downloadCsv,
  emptyText,
  exitText,
  type Filters,
  type Group,
  holdText,
  type JDetail,
  journalApi,
  type JStats,
  type Legacy,
  legacyCounts,
  type JTrade,
  marksOf,
  money,
  monthRange,
  monthWeeks,
  pctFmt,
  pictureOf,
  type Preset,
  queryOf,
  ratio,
  rFmt,
  stepId,
  stopSteps,
  streakOf,
  streakText,
  suggestTags,
  TABLE_LABEL,
  TABLES,
  type TableKey,
  tone,
  type TradePage,
  whenText,
} from '../lib/trade-journal';
import { everyVisible } from '../lib/visible-poll';
import { readPref, writePref } from '../lib/prefs';
import { useDismiss } from '../lib/dismiss';
import { drawerId } from '../app/sections';
import { setSectionOpen, setShownPattern, setShownTrades } from '../app/ui';
import { activate, tabsOf, type ChartPanelState, type TradeJournalPanelState } from '../workspace/model';
import { doc, focusPanel, marketOf, setLinkMarket, setPanelMarket, setPanelTimeframe, targetChart, update } from '../workspace/store';
import './trade-journal.css';

const PRESETS: { id: Preset; label: string }[] = [
  { id: 'today', label: 'Today' },
  { id: 'week', label: 'This week' },
  { id: 'month', label: 'This month' },
  { id: 'all', label: 'All' },
  { id: 'custom', label: 'Custom' },
];

const SOURCES: { id: Filters['source']; label: string; tip: string }[] = [
  { id: 'paper', label: 'Paper', tip: "Stonky's paper account" },
  { id: 'dhan', label: 'Dhan', tip: 'Your real Dhan trades, from the account sync' },
  { id: 'both', label: 'Both', tip: 'Paper and Dhan together' },
];

const PAGE = 50;

export function TradeJournalPanel(props: { panel: TradeJournalPanelState }) {
  const [filters, setFilters] = createSignal<Filters>({ ...DEFAULT_FILTERS });
  const [page, setPage] = createSignal(1);
  const [stats, setStats] = createSignal<Loaded<JStats>>({ kind: 'loading' });
  const [list, setList] = createSignal<Loaded<TradePage>>({ kind: 'loading' });
  const [table, setTable] = createSignal<TableKey | 'rules' | 'calendar'>('calendar');
  const [openId, setOpenId] = createSignal<string | null>(null);
  const [note, setNote] = createSignal<string | null>(null);

  const set = (patch: Partial<Filters>) => {
    setFilters({ ...filters(), ...patch });
    setPage(1);
  };

  let asked = 0;
  async function load() {
    const n = ++asked;
    const f = filters();
    const now = Date.now();
    const [s, l] = await Promise.all([journalApi.stats(queryOf(f, now)), journalApi.trades(queryOf(f, now, { page: page(), limit: PAGE }))]);
    if (n !== asked) return;
    setStats(nextLoad(stats(), s));
    setList(nextLoad(list(), l));
  }
  createEffect(on([filters, page], () => void load()));
  onCleanup(everyVisible(() => void load(), 20_000));

  const s = () => valueOf(stats());
  const opts = () => s()?.options ?? valueOf(list())?.options ?? { tags: [], templates: [], products: [], symbols: [] };
  const trouble = () => troubleOfLoad(stats()) ?? troubleOfLoad(list());

  const showChart = (market: string) => {
    if (!market) return;
    if (props.panel.link) return setLinkMarket(props.panel.link, market);
    const chart = targetChart();
    if (chart) setPanelMarket(chart.id, market);
  };

  async function exportCsv(path?: string) {
    setNote('Preparing the CSV…');
    const err = await downloadCsv(queryOf(filters(), Date.now()), path);
    setNote(err);
  }

  /** The trade drawn on a candle chart as a position, framed from its entry to its exit, as the chart-drawn journal did. */
  const drawOnChart = (t: JDetail) => {
    const pic = pictureOf(t, Date.now());
    if (!pic) return showChart(t.market);
    const used = targetChart();
    const charts = Object.values(doc.panels).filter((p): p is ChartPanelState => p.type === 'chart' && !p.tpo);
    const chart = used && !used.tpo ? used : (charts.find((p) => tabsOf(doc.root, p.id)?.active === p.id) ?? charts[0]);
    if (!chart) return showChart(t.market);
    const tabs = tabsOf(doc.root, chart.id);
    batch(() => {
      if (tabs && tabs.active !== chart.id) update((d) => activate(d, tabs.id, chart.id));
      setShownPattern(null);
      setShownTrades(pic);
      if (marketOf(chart) !== pic.market) setPanelMarket(chart.id, pic.market);
      setPanelTimeframe(chart.id, pic.timeframe);
      focusPanel(chart.id);
    });
    setOpenId(null);
    // Opened from the top bar's drawer: out of the chart's way.
    if (props.panel.id === drawerId('journal')) setSectionOpen(null);
  };

  // The retired journal's rows of this account, offered as CSV while there are any.
  const [legacy, setLegacy] = createSignal<Legacy>({ trades: 0, reviews: 0 });
  const [oldMenu, setOldMenu] = createSignal(false);
  useDismiss(oldMenu, () => setOldMenu(false));
  onMount(() => void legacyCounts().then(setLegacy));
  const ids = () => valueOf(list())?.trades.map((t) => t.id) ?? [];

  return (
    <div class="jr">
      <div class="toolbar jr-bar">
        <div class="jr-seg" role="radiogroup" aria-label="Date range">
          <For each={PRESETS}>
            {(p) => (
              <button role="radio" aria-checked={filters().preset === p.id} classList={{ on: filters().preset === p.id }} onClick={() => set({ preset: p.id })}>
                {p.label}
              </button>
            )}
          </For>
        </div>
        <Show when={filters().preset === 'custom'}>
          <input type="date" class="jr-date" aria-label="From" value={filters().from} onChange={(e) => set({ from: e.currentTarget.value })} />
          <span class="dim">–</span>
          <input type="date" class="jr-date" aria-label="To" value={filters().to} onChange={(e) => set({ to: e.currentTarget.value })} />
        </Show>
        <div class="jr-seg" role="radiogroup" aria-label="Source">
          <For each={SOURCES}>
            {(o) => (
              <button role="radio" aria-checked={filters().source === o.id} classList={{ on: filters().source === o.id }} data-tip={o.tip} onClick={() => set({ source: o.id })}>
                {o.label}
              </button>
            )}
          </For>
        </div>
        <select class="jr-sel" aria-label="Template" value={filters().template} onChange={(e) => set({ template: e.currentTarget.value })}>
          <option value="">All templates</option>
          <For each={opts().templates}>{(t) => <option value={t}>{t}</option>}</For>
        </select>
        <select class="jr-sel" aria-label="Tag" value={filters().tag} onChange={(e) => set({ tag: e.currentTarget.value })}>
          <option value="">All tags</option>
          <For each={opts().tags}>{(t) => <option value={t.tag}>{`${t.tag} (${t.count})`}</option>}</For>
        </select>
        <select class="jr-sel" aria-label="Product" value={filters().product} onChange={(e) => set({ product: e.currentTarget.value })}>
          <option value="">All products</option>
          <For each={opts().products}>{(p) => <option value={p.key}>{p.label}</option>}</For>
        </select>
        <Show when={filters().symbol}>
          <button class="jr-chip on" data-tip="Show every stock" onClick={() => set({ symbol: '' })}>
            {filters().symbol} ×
          </button>
        </Show>
        <span class="grow" />
        <button class="jr-btn" data-tip="Every trade in these filters as a spreadsheet" onClick={() => void exportCsv()}>
          Export CSV
        </button>
        <Show when={legacy().trades + legacy().reviews > 0}>
          <span class="jr-menu-at">
            <button class="jr-btn" aria-expanded={oldMenu()} data-tip="The chart-drawn journal this one replaced: what it kept, as spreadsheets" onPointerDown={(e) => e.stopPropagation()} onClick={() => setOldMenu(!oldMenu())}>
              Old journal ▾
            </button>
            <Show when={oldMenu()}>
              <div class="menu jr-menu" onPointerDown={(e) => e.stopPropagation()}>
                <Show when={legacy().trades > 0}>
                  <button onClick={() => (setOldMenu(false), void exportCsv('/api/journal/legacy/trades.csv'))}>
                    Export old journal trades (CSV)<span class="dim">{legacy().trades}</span>
                  </button>
                </Show>
                <Show when={legacy().reviews > 0}>
                  <button onClick={() => (setOldMenu(false), void exportCsv('/api/journal/legacy/reviews.csv'))}>
                    Export old weekly reviews (CSV)<span class="dim">{legacy().reviews}</span>
                  </button>
                </Show>
              </div>
            </Show>
          </span>
        </Show>
      </div>
      <Show when={note()}>
        <div class="jr-note">{note()}</div>
      </Show>
      <Show when={trouble()}>{(t) => <div class="jr-trouble">{t().text}</div>}</Show>
      <div class="jr-body">
        <Show when={s()} fallback={<div class="jr-empty">{stats().kind === 'loading' ? 'Loading the journal…' : ''}</div>}>
          {(st) => (
            <>
              <Cards s={st()} />
              <Show when={st().summary.trades > 0} fallback={<div class="jr-empty">{emptyText(filters())}</div>}>
                <Equity points={st().equity} />
                <div class="jr-tabs" role="tablist">
                  <For each={['calendar' as const, ...TABLES, 'rules' as const]}>
                    {(k) => (
                      <button role="tab" aria-selected={table() === k} classList={{ on: table() === k }} onClick={() => setTable(k)}>
                        {k === 'rules' ? 'Rules' : k === 'calendar' ? 'Calendar' : TABLE_LABEL[k]}
                      </button>
                    )}
                  </For>
                </div>
                <Show when={table() === 'calendar'}>
                  <Calendar filters={filters()} onDay={(day) => set({ preset: 'custom', from: day, to: day })} />
                </Show>
                <Show when={table() === 'rules'}>
                  <Rules s={st()} />
                </Show>
                <Show when={table() !== 'rules' && table() !== 'calendar'}>
                  <GroupTable
                    rows={st().tables[table() as TableKey]}
                    onPick={table() === 'bySymbol' ? (k) => set({ symbol: k }) : table() === 'byTag' ? (k) => set({ tag: k }) : table() === 'byTemplate' ? (k) => set({ template: k }) : undefined}
                  />
                </Show>
              </Show>
            </>
          )}
        </Show>
        <Show when={valueOf(list())}>
          {(l) => (
            <TradeList
              page={l()}
              empty={emptyText(filters()).replace('closed trades', 'trades')}
              onOpen={setOpenId}
              onChart={showChart}
              onPage={(p) => setPage(p)}
            />
          )}
        </Show>
      </div>
      <Show when={openId()} keyed>
        {(id) => <Drawer id={id} known={opts().tags} onClose={() => setOpenId(null)} onChart={showChart} onDraw={drawOnChart} onStep={(step) => { const next = stepId(ids(), id, step); if (next) setOpenId(next); }} onSaved={() => void load()} />}
      </Show>
    </div>
  );
}

// ---------------------------------------------------------------- stats

function Card(props: { label: string; value: string; sub?: string; tone?: string; tip: string }) {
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

function Cards(props: { s: JStats }) {
  const m = () => props.s.summary;
  return (
    <div class="jr-cards">
      <Card label="P&L net" value={money(m().netPnl)} tone={tone(m().netPnl)} sub={`gross ${money(m().grossPnl)} · costs ${money(-(m().charges + m().interest))}`} tip="After estimated brokerage, STT, exchange, GST, stamp, DP and MTF interest" />
      <Card label="Trades" value={String(m().trades)} sub={`${m().wins}W ${m().losses}L${m().open ? ` · ${m().open} open` : ''}`} tip="Closed trades in range (open ones are listed below but not counted)" />
      <Card label="Win rate" value={pctFmt(m().winRate)} sub={`avg win ${money(m().avgWinRs)} · loss ${money(m().avgLossRs)}`} tip="Share of closed trades with net P&L above zero" />
      <Card label="Expectancy" value={rFmt(m().expectancyR)} tone={tone(m().expectancyR)} sub={`${money(m().expectancyRs)} a trade`} tip="The average R per trade (trades with a known stop), and the average net ₹" />
      <Card label="Profit factor" value={ratio(m().profitFactor)} sub={`total ${rFmt(m().totalR, 1)}`} tip="Net wins ÷ net losses" />
      <Card label="Max drawdown" value={money(-m().maxDrawdownRs)} tone={m().maxDrawdownRs > 0 ? 'neg' : 'flat'} sub={rFmt(-m().maxDrawdownR, 1)} tip="The deepest fall of the equity curve from a peak, in ₹ and R" />
      <Card label="Avg hold" value={holdText(m().avgHoldingMs)} sub={`MAE ${rFmt(m().avgMaeR)} · MFE ${rFmt(m().avgMfeR)}`} tip="Average holding time; average worst and best excursion in R" />
      <Card
        label="Streak now"
        value={streakText(streakOf(props.s.equity))}
        tone={streakOf(props.s.equity).kind === 'win' ? 'pos' : streakOf(props.s.equity).kind === 'loss' ? 'neg' : 'flat'}
        sub={`best ${props.s.summary.best ? `${money(props.s.summary.best.pnlNet)} ${props.s.summary.best.symbol}` : '–'} · worst ${props.s.summary.worst ? `${money(props.s.summary.worst.pnlNet)} ${props.s.summary.worst.symbol}` : '–'}`}
        tip="The latest closed trades in a row that won, or lost; the best and worst trade in range"
      />
      <Card
        label="Partials · carries"
        value={`${pctFmt(m().partialPct)} · ${pctFmt(m().carriedPct)}`}
        sub={m().carried.trades ? `carried: ${m().carried.wins}/${m().carried.trades} won, ${money(m().carried.netPnl)}` : 'no carries'}
        tip="Share of trades that booked the +4% partial; share carried to MTF, and how the carries ended"
      />
    </div>
  );
}

const EW = 600;
const EH = 110;

function Equity(props: { points: JStats['equity'] }) {
  const rs = () => props.points.map((p) => p.cumR);
  const ns = () => props.points.map((p) => p.cumNet);
  const range = (xs: number[]) => [Math.min(0, ...xs), Math.max(0, ...xs)] as const;
  const path = (xs: number[]) => {
    const [lo, hi] = range(xs);
    // From 0 before the first trade.
    return linePath([0, ...xs], EW, EH, lo, hi);
  };
  const zero = () => {
    const [lo, hi] = range(rs());
    return EH - ((0 - lo) / (hi - lo || 1)) * EH;
  };
  const last = () => props.points.at(-1);
  return (
    <div class="jr-equity">
      <div class="jr-eq-head">
        <span>Equity curve</span>
        <span class="jr-eq-r">● R {rFmt(last()?.cumR, 1)}</span>
        <span class="jr-eq-n">● ₹ {money(last()?.cumNet)}</span>
      </div>
      <svg viewBox={`0 0 ${EW} ${EH}`} preserveAspectRatio="none" class="jr-eq-svg" role="img" aria-label="Cumulative R and rupees, trade by trade">
        <line x1="0" x2={EW} y1={zero()} y2={zero()} class="jr-eq-zero" />
        <path d={path(ns())} class="jr-eq-line jr-eq-n" />
        <path d={path(rs())} class="jr-eq-line jr-eq-r" />
      </svg>
    </div>
  );
}

function GroupTable(props: { rows: Group[]; onPick?: (key: string) => void }) {
  return (
    <Show when={props.rows.length} fallback={<div class="jr-empty">Nothing to break down here.</div>}>
      <div class="jr-scroll">
        <table class="jr-table">
          <thead>
            <tr>
              <th />
              <th>Trades</th>
              <th>Win %</th>
              <th>Net P&L</th>
              <th class="jr-hide-sm">Gross</th>
              <th class="jr-hide-sm jr-barcol" />
              <th>Avg R</th>
              <th class="jr-hide-sm">Total R</th>
              <th class="jr-hide-sm">PF</th>
            </tr>
          </thead>
          <tbody>
            <For each={props.rows}>
              {(g) => (
                <tr classList={{ pick: !!props.onPick }} onClick={() => props.onPick?.(g.key)}>
                  <td class="jr-key">{g.key}</td>
                  <td>{g.trades}</td>
                  <td>{pctFmt(g.winRate)}</td>
                  <td class={tone(g.netPnl)}>{money(g.netPnl)}</td>
                  <td class="jr-hide-sm">{money(g.grossPnl)}</td>
                  <td class="jr-hide-sm jr-barcol">
                    <div class="jr-track">
                      <i class={g.netPnl >= 0 ? 'pos' : 'neg'} style={{ left: `${barOf(g.netPnl, props.rows).left}%`, width: `${barOf(g.netPnl, props.rows).width}%` }} />
                    </div>
                  </td>
                  <td class={tone(g.avgR)}>{rFmt(g.avgR)}</td>
                  <td class={`jr-hide-sm ${tone(g.totalR)}`}>{rFmt(g.totalR, 1)}</td>
                  <td class="jr-hide-sm">{ratio(g.profitFactor)}</td>
                </tr>
              )}
            </For>
          </tbody>
        </table>
      </div>
    </Show>
  );
}

function Rules(props: { s: JStats }) {
  const a = () => props.s.adherence;
  const row = (label: string, n: number, tip: string) => (
    <tr data-tip={tip}>
      <td class="jr-key">{label}</td>
      <td>{n}</td>
    </tr>
  );
  return (
    <div class="jr-scroll">
      <table class="jr-table jr-rules">
        <tbody>
          {row('Signals blocked by a risk rule', a().blocked, 'Entries a rule stopped (open risk, daily loss…), paper account')}
          <For each={a().blockedBy}>{(b) => row(`  · ${b.label}`, b.count, b.key)}</For>
          {row('Tickets rejected', a().ticketsRejected, 'Tickets you turned down')}
          {row('Tickets expired', a().ticketsExpired, 'Tickets left unconfirmed until they expired')}
          {row('Tickets refused at the tap', a().ticketsRefused, 'Confirmed, but the rules no longer took them')}
          {row('Entries that did not fill', a().entriesCancelled, 'Entry orders cancelled unfilled')}
          {row('Manual trades', a().manualTrades, 'Trades you entered yourself')}
          {row('Carry decisions you overrode', a().ownerOverrides, 'The 15:00 review decided by you, not the rules')}
          {row('Stops you moved', a().manualStopMoves, 'Stop moves by hand')}
          {row('Exits by hand', a().manualExits, 'Positions you exited yourself')}
          {row('Days the kill switch was used', a().killDays, 'Days with the kill switch')}
        </tbody>
      </table>
    </div>
  );
}

// ---------------------------------------------------------------- the calendar

const CAL_UNIT_KEY = 'journal-calendar-unit';
const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'];
const WEEKDAYS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];

/**
 * A month of days, each with what its closed trades netted, and each week's
 * beside it, in ₹ or in R — the chart-drawn journal's P&L calendar, over the
 * same filters but its own month. A day opens its trades in the list below.
 */
function Calendar(props: { filters: Filters; onDay(day: string): void }) {
  const [unit, setUnit] = createSignal<'rs' | 'r'>(readPref(CAL_UNIT_KEY) === 'r' ? 'r' : 'rs');
  const pick = (u: 'rs' | 'r') => {
    setUnit(u);
    writePref(CAL_UNIT_KEY, u);
  };
  const today = new Date(Date.now() + 19_800_000).toISOString().slice(0, 10);
  // Opens on the month the filters end in, else this one.
  const start = (props.filters.preset === 'custom' && /^\d{4}-\d{2}/.test(props.filters.to) ? props.filters.to : today).slice(0, 7);
  const [month, setMonth] = createSignal({ y: Number(start.slice(0, 4)), m: Number(start.slice(5, 7)) - 1 });
  const [daily, setDaily] = createSignal<Loaded<JStats>>({ kind: 'loading' });
  let asked = 0;
  createEffect(
    on([month, () => props.filters], async ([mo, f]) => {
      const n = ++asked;
      const r = monthRange(mo.y, mo.m);
      const got = await journalApi.stats(queryOf({ ...f, preset: 'custom', from: r.from, to: r.to }, Date.now()));
      if (n === asked) setDaily(nextLoad(daily(), got));
    }),
  );
  const weeks = createMemo(() => monthWeeks(month().y, month().m));
  const cal = createMemo(() => calendarOf(weeks(), valueOf(daily())?.tables.daily ?? []));
  const measure = (d: { net: number; r: number }) => (unit() === 'r' ? d.r : d.net);
  const figure = (v: number, short: boolean) => (unit() === 'r' ? rFmt(v, short ? 1 : 2) : short ? compactRs(v) : money(v));
  const biggest = createMemo(() => Math.max(unit() === 'r' ? 0.01 : 1, ...cal().days.flat().map((d) => (d ? Math.abs(measure(d)) : 0))));
  const step = (n: number) => setMonth(({ y, m }) => ({ y: m + n < 0 ? y - 1 : m + n > 11 ? y + 1 : y, m: (m + n + 12) % 12 }));
  return (
    <div class="jr-cal">
      <div class="jr-cal-head">
        <button class="jr-btn" aria-label="Previous month" onClick={() => step(-1)}>
          ‹
        </button>
        <span class="jr-cal-month">
          {MONTHS[month().m]} {month().y}
        </span>
        <button class="jr-btn" aria-label="Next month" onClick={() => step(1)}>
          ›
        </button>
        <span class="grow" />
        <b class={tone(measure(cal().month))}>{cal().month.trades ? figure(measure(cal().month), false) : '–'}</b>
        <div class="jr-seg" role="radiogroup" aria-label="Calendar unit">
          <button role="radio" aria-checked={unit() === 'rs'} classList={{ on: unit() === 'rs' }} data-tip="Each day's net P&L in rupees" onClick={() => pick('rs')}>
            ₹
          </button>
          <button role="radio" aria-checked={unit() === 'r'} classList={{ on: unit() === 'r' }} data-tip="Each day in R: what it made against what it risked" onClick={() => pick('r')}>
            R
          </button>
        </div>
      </div>
      <Show when={troubleOfLoad(daily())}>{(t) => <div class="jr-trouble">{t().text}</div>}</Show>
      <div class="jr-cal-grid">
        <For each={WEEKDAYS}>{(d) => <span class="jr-wd">{d}</span>}</For>
        <span class="jr-wd">Week</span>
        <For each={weeks()}>
          {(row, w) => (
            <>
              <For each={row}>
                {(day, i) => {
                  const d = () => cal().days[w()]?.[i()] ?? null;
                  const v = () => (d() ? measure(d()!) : 0);
                  return (
                    <button
                      class="jr-day"
                      classList={{ blank: !day, up: v() > 0, down: v() < 0, today: day === today, has: !!d() }}
                      style={{ '--s': String(0.1 + Math.min(1, Math.abs(v()) / biggest()) * 0.25) }}
                      disabled={!day || !d()}
                      data-tip={d() ? `${day}: ${money(d()!.net)} · ${rFmt(d()!.r)} from ${d()!.trades} trade${d()!.trades > 1 ? 's' : ''} — click for them` : undefined}
                      onClick={() => day && d() && props.onDay(day)}
                    >
                      <Show when={day}>
                        <span class="jr-date">{Number(day!.slice(8))}</span>
                        <Show when={d()}>
                          <span class={tone(v())}>{figure(v(), true)}</span>
                        </Show>
                      </Show>
                    </button>
                  );
                }}
              </For>
              <div class={`jr-week ${cal().weeks[w()]?.trades ? tone(measure(cal().weeks[w()]!)) : 'flat'}`}>{cal().weeks[w()]?.trades ? figure(measure(cal().weeks[w()]!), true) : '–'}</div>
            </>
          )}
        </For>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------- the list

function TradeList(props: { page: TradePage; empty: string; onOpen(id: string): void; onChart(market: string): void; onPage(p: number): void }) {
  const pages = () => Math.max(1, Math.ceil(props.page.total / props.page.limit));
  return (
    <div class="jr-list">
      <div class="jr-list-head">
        <b>Trades</b>
        <span class="dim">{props.page.total}</span>
        <span class="grow" />
        <Show when={pages() > 1}>
          <button class="jr-btn" disabled={props.page.page <= 1} onClick={() => props.onPage(props.page.page - 1)}>
            ‹
          </button>
          <span class="dim">
            {props.page.page} / {pages()}
          </span>
          <button class="jr-btn" disabled={props.page.page >= pages()} onClick={() => props.onPage(props.page.page + 1)}>
            ›
          </button>
        </Show>
      </div>
      <Show when={props.page.trades.length} fallback={<div class="jr-empty">{props.empty}</div>}>
        <div class="jr-scroll">
          <table class="jr-table jr-trades">
            <thead>
              <tr>
                <th>Date</th>
                <th>Stock</th>
                <th class="jr-hide-sm">Template</th>
                <th class="jr-hide-sm">Product</th>
                <th>R</th>
                <th>P&L net</th>
                <th class="jr-hide-sm">MAE / MFE</th>
                <th class="jr-hide-sm">Exit</th>
                <th class="jr-hide-sm">Tags</th>
              </tr>
            </thead>
            <tbody>
              <For each={props.page.trades}>
                {(t) => (
                  <tr class="pick" onClick={() => props.onOpen(t.id)}>
                    <td class="jr-when">{whenText(t.exitTime ?? t.entryTime)}</td>
                    <td>
                      <button
                        class="jr-sym"
                        data-tip="Show on the chart"
                        onClick={(e) => {
                          e.stopPropagation();
                          props.onChart(t.market);
                        }}
                      >
                        {t.symbol}
                      </button>
                      <Show when={t.source === 'dhan'}>
                        <span class="jr-src">Dhan</span>
                      </Show>
                    </td>
                    <td class="jr-hide-sm">{t.template}</td>
                    <td class="jr-hide-sm">{t.productPath}</td>
                    <td class={`jr-r ${tone(t.rMultiple)}`}>{rFmt(t.rMultiple)}</td>
                    <td class={tone(t.pnlNet)}>{money(t.pnlNet)}</td>
                    <td class="jr-hide-sm dim">
                      {rFmt(t.maeR == null ? null : -t.maeR, 1)} / {rFmt(t.mfeR, 1)}
                    </td>
                    <td class="jr-hide-sm">{exitText(t)}</td>
                    <td class="jr-hide-sm">
                      <For each={[...t.tags, ...t.autoTags].slice(0, 4)}>{(g) => <span class="jr-tag">{g}</span>}</For>
                    </td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </div>
      </Show>
    </div>
  );
}

// ---------------------------------------------------------------- the detail drawer

function Drawer(props: { id: string; known: { tag: string; count: number }[]; onClose(): void; onChart(market: string): void; onDraw(t: JDetail): void; onStep(step: number): void; onSaved(): void }) {
  const [d, setD] = createSignal<Loaded<JDetail>>({ kind: 'loading' });
  const [saving, setSaving] = createSignal<string | null>(null);
  const [typed, setTyped] = createSignal('');
  const fetchIt = async () => setD(nextLoad(d(), await journalApi.trade(props.id)));
  void fetchIt();
  // Esc closes it (and only it: the top bar's drawer around the panel waits); ↑/↓ or k/j walk the trades listed.
  const key = (e: KeyboardEvent) => {
    const typing = e.target instanceof HTMLElement && (e.target.tagName === 'INPUT' || e.target.tagName === 'TEXTAREA' || e.target.tagName === 'SELECT' || e.target.isContentEditable);
    if (e.key === 'Escape') {
      e.preventDefault();
      props.onClose();
      return;
    }
    if (typing || e.altKey || e.ctrlKey || e.metaKey) return;
    const step = e.key === 'ArrowUp' || e.key === 'k' ? -1 : e.key === 'ArrowDown' || e.key === 'j' ? 1 : 0;
    if (step) {
      e.preventDefault();
      e.stopPropagation();
      props.onStep(step);
    }
  };
  // Captured, ahead of the page's own keys (↑/↓ walk a watchlist there).
  onMount(() => document.addEventListener('keydown', key, true));
  onCleanup(() => document.removeEventListener('keydown', key, true));

  async function save(body: { tags?: string[]; notes?: string; rating?: number | null }) {
    setSaving('Saving…');
    const got = await journalApi.edit(props.id, body);
    if (!got.ok) return setSaving(got.trouble.text);
    const cur = valueOf(d());
    if (cur) setD({ kind: 'ok', value: { ...cur, tags: got.value.tags, notes: got.value.notes, rating: got.value.rating } });
    setSaving('Saved');
    setTimeout(() => setSaving(null), 1_200);
    props.onSaved();
  }

  return (
    <div class="jr-drawer-back" onClick={(e) => e.target === e.currentTarget && props.onClose()}>
      <aside class="jr-drawer" role="dialog" aria-label="Trade details">
        <Show when={valueOf(d())} fallback={<div class="jr-empty">{troubleOfLoad(d())?.text ?? 'Loading…'}</div>}>
          {(t) => {
            const fig = (label: string, value: JSX.Element, tip?: string) => (
              <div class="jr-fig" data-tip={tip}>
                <span>{label}</span>
                <b>{value}</b>
              </div>
            );
            const suggestions = createMemo(() => suggestTags(typed(), props.known, t().tags));
            const addTyped = (v: string) => {
              const next = addTag(t().tags, v);
              setTyped('');
              if (next.length !== t().tags.length) void save({ tags: next });
            };
            return (
              <>
                <header class="jr-d-head">
                  <button class="jr-sym big" data-tip="Show on the chart" onClick={() => props.onChart(t().market)}>
                    {t().symbol}
                  </button>
                  <span class="jr-d-sub">
                    {t().template} · {t().productPath} · {t().source === 'dhan' ? 'Dhan' : 'Paper'} · {whenText(t().entryTime)}
                  </span>
                  <span class="grow" />
                  <b class={`jr-d-r ${tone(t().rMultiple)}`}>{rFmt(t().rMultiple)}</b>
                  <button class="jr-btn" data-tip="Draw this trade on the chart, from its entry to its exit, with its stop and exits (↑/↓ for the next trade)" onClick={() => props.onDraw(t())}>
                    On chart
                  </button>
                  <button class="jr-x" aria-label="Close" onClick={() => props.onClose()}>
                    ×
                  </button>
                </header>
                <MiniChart t={t()} />
                <div class="jr-figs">
                  {fig('Entry', `${t().qty} @ ${t().entryPrice?.toFixed(2) ?? '–'}`)}
                  {fig('Planned', t().plannedEntry?.toFixed(2) ?? '–', 'The entry order’s limit')}
                  {fig('Slippage', t().slippageRs == null ? '–' : `${money(-t().slippageRs!, 0)} · ${t().slippageBps?.toFixed(1)} bps`, 'Against the limit: positive costs you')}
                  {fig('Stop', t().initialStop == null ? 'unknown' : `${t().initialStop!.toFixed(2)} (${BASIS[t().stopBasis ?? ''] ?? t().stopBasis ?? '–'})`)}
                  {fig('Risk', t().riskRs == null ? '–' : `${money(t().riskRs).replace('+', '')}${t().riskPct == null ? '' : ` · ${t().riskPct!.toFixed(2)}%`}`)}
                  {fig('Exit', t().status === 'open' ? 'open' : `${t().exitPrice?.toFixed(2) ?? '–'} · ${exitText(t())}`)}
                  {fig('Held', holdText(t().holdingMs))}
                  {fig('P&L gross', <span class={tone(t().pnlGross)}>{money(t().pnlGross)}</span>)}
                  {fig(
                    'Charges',
                    money(-t().charges.total, 2),
                    `Brokerage ₹${t().charges.brokerage} · STT ₹${t().charges.stt} · exchange ₹${t().charges.exchange} · SEBI ₹${t().charges.sebi} · GST ₹${t().charges.gst} · stamp ₹${t().charges.stamp} · DP ₹${t().charges.dp} (an estimate)`,
                  )}
                  <Show when={t().interest > 0}>{fig('MTF interest', money(-t().interest, 2))}</Show>
                  {fig('P&L net', <span class={tone(t().pnlNet)}>{money(t().pnlNet)}</span>)}
                  {fig('MAE / MFE', `${rFmt(t().maeR == null ? null : -t().maeR!)} / ${rFmt(t().mfeR)}`, `${money(t().maeRs == null ? null : -t().maeRs!)} / ${money(t().mfeRs)}`)}
                  {fig('RVol at entry', t().rvol == null ? '–' : `${t().rvol!.toFixed(1)}×`)}
                  {fig('Above PDH', t().abovePdhPct == null ? '–' : `${t().abovePdhPct!.toFixed(2)}%`)}
                </div>
                <Show when={t().review}>
                  {(r) => (
                    <div class="jr-review">
                      <b>15:00 review: {r().carry ? 'carry to MTF' : 'square off'}</b>
                      <span class="dim"> ({r().decidedBy === 'owner' ? 'your call' : 'the rules'})</span>
                      <div class="jr-checks">
                        <For each={Object.entries(r().checks)}>{([k, ok]) => <span classList={{ 'jr-ok': ok, 'jr-no': !ok }}>{`${ok ? '✓' : '✗'} ${CHECK_TEXT[k] ?? k}`}</span>}</For>
                      </div>
                    </div>
                  )}
                </Show>
                <ol class="jr-timeline">
                  <For each={t().timeline}>
                    {(m) => (
                      <li class={`jr-t-${m.kind}`}>
                        <time>{whenText(m.ts)}</time>
                        <span>{m.text}</span>
                      </li>
                    )}
                  </For>
                </ol>
                <div class="jr-edit">
                  <div class="jr-tags">
                    <For each={t().autoTags}>{(g) => <span class="jr-tag auto" data-tip="Added by the journal">{g}</span>}</For>
                    <For each={t().tags}>
                      {(g) => (
                        <span class="jr-tag mine">
                          {g}
                          <button aria-label={`Remove ${g}`} onClick={() => void save({ tags: t().tags.filter((x) => x !== g) })}>
                            ×
                          </button>
                        </span>
                      )}
                    </For>
                    <input
                      class="jr-tag-in"
                      placeholder="add tag"
                      maxLength={32}
                      value={typed()}
                      onInput={(e) => setTyped(e.currentTarget.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter' || e.key === ',') {
                          e.preventDefault();
                          addTyped(typed());
                        }
                      }}
                    />
                  </div>
                  <Show when={suggestions().length}>
                    <div class="jr-suggest">
                      <For each={suggestions()}>
                        {(g) => (
                          <button class="jr-chip" onClick={() => addTyped(g)}>
                            + {g}
                          </button>
                        )}
                      </For>
                    </div>
                  </Show>
                  <div class="jr-stars" role="radiogroup" aria-label="Rating">
                    <For each={[1, 2, 3, 4, 5]}>
                      {(n) => (
                        <button role="radio" aria-checked={t().rating === n} classList={{ on: (t().rating ?? 0) >= n }} data-tip={t().rating === n ? 'Clear the rating' : `${n} of 5`} onClick={() => void save({ rating: t().rating === n ? null : n })}>
                          ★
                        </button>
                      )}
                    </For>
                    <span class="dim">{saving() ?? ''}</span>
                  </div>
                  <textarea
                    class="jr-notes"
                    placeholder="Notes (optional): what you saw, what you would do again"
                    maxLength={4000}
                    value={t().notes}
                    onBlur={(e) => e.currentTarget.value !== t().notes && void save({ notes: e.currentTarget.value })}
                  />
                </div>
              </>
            );
          }}
        </Show>
      </aside>
    </div>
  );
}

const MARK_COLOUR: Record<string, string> = { entry: '--info', partial: '--warn', exit: '--bear' };

function MiniChart(props: { t: JDetail }) {
  let canvas!: HTMLCanvasElement;
  let box!: HTMLDivElement;
  const draw = () => {
    const t = props.t;
    const bars: Bar[] = t.bars;
    if (!canvas || !box) return;
    const w = box.clientWidth;
    const h = 180;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
    canvas.style.height = `${h}px`;
    const g = canvas.getContext('2d');
    if (!g || !bars.length) return;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    const css = getComputedStyle(canvas);
    const c = (v: string, fb: string) => css.getPropertyValue(v).trim() || fb;
    const marks = marksOf(t);
    const end = t.exitTime ?? bars.at(-1)![0] + 300_000;
    const steps = stopSteps(t.stopMoves, end);
    const sc = chartScale(bars, [...marks.map((m) => m.price), ...steps.map((s) => s.price)], w, h);
    const bw = sc.barW;
    bars.forEach((b, i) => {
      const up = b[4] >= b[1];
      g.strokeStyle = g.fillStyle = up ? c('--bull', '#7c3') : c('--bear', '#e44');
      const x = sc.px(i) + bw / 2;
      g.beginPath();
      g.moveTo(x, sc.y(b[2]));
      g.lineTo(x, sc.y(b[3]));
      g.stroke();
      const top = sc.y(Math.max(b[1], b[4]));
      g.fillRect(sc.px(i) + bw * 0.15, top, Math.max(1, bw * 0.7), Math.max(1, sc.y(Math.min(b[1], b[4])) - top));
    });
    // The stop: a red step line.
    g.strokeStyle = c('--bear', '#e44');
    g.setLineDash([4, 3]);
    g.beginPath();
    steps.forEach((s, i) => {
      const x0 = sc.x(s.from) * bw;
      const x1 = sc.x(s.to) * bw;
      const y = sc.y(s.price);
      if (i === 0) g.moveTo(x0, y);
      else g.lineTo(x0, y);
      g.lineTo(x1, y);
    });
    g.stroke();
    g.setLineDash([]);
    for (const m of marks) {
      const x = sc.x(m.ts) * bw;
      const y = sc.y(m.price);
      g.fillStyle = c(MARK_COLOUR[m.kind]!, '#fff');
      g.beginPath();
      if (m.kind === 'entry') {
        g.moveTo(x, y + 2);
        g.lineTo(x - 5, y + 10);
        g.lineTo(x + 5, y + 10);
      } else {
        g.moveTo(x, y - 2);
        g.lineTo(x - 5, y - 10);
        g.lineTo(x + 5, y - 10);
      }
      g.closePath();
      g.fill();
    }
  };
  onMount(() => {
    const ro = new ResizeObserver(() => draw());
    ro.observe(box);
    onCleanup(() => ro.disconnect());
  });
  createEffect(on(() => props.t, () => draw(), { defer: true }));
  return (
    <div class="jr-chart" ref={box}>
      <Show when={props.t.bars.length} fallback={<div class="jr-empty">No 5-min bars stored for this day.</div>}>
        <canvas ref={canvas} role="img" aria-label="5-minute bars of the trade with entry, exits and the stop" />
        <div class="jr-legend">
          <span class="jr-l-entry">▲ entry</span>
          <span class="jr-l-partial">▼ partial</span>
          <span class="jr-l-exit">▼ exit</span>
          <span class="jr-l-stop">┄ stop</span>
        </div>
      </Show>
    </div>
  );
}
