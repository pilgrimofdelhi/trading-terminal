/**
 * Holdings → Analytics: how the trades of the tradebook went (lib/trade-analytics
 * says what a trade is and works every figure out). Its totals, the running
 * result, each month, the spread of results, how entries of each kind did, what
 * is left out and why, and every trade, a click from its chart. Three more views beside
 * it: panels/TradesSince (those started since a date, open ones too),
 * panels/TradeAfterSale (what stocks did once sold) and panels/ExitTest (his buys
 * with other exits).
 *
 * The charts behind the entries, splits and estimated charges come in one answer
 * from the owner's server; a tradebook kept in this browser has none of them,
 * and the page says so rather than guess.
 */
import { createEffect, createMemo, createSignal, For, on, Show, Suspense } from 'solid-js';
import { Segmented } from '../components/controls';
import { TradebookUpTo } from '../components/TradebookUpTo';
import { linePath } from '../lib/breadth-series';
import { tl, tlf } from '../lib/i18n';
import { lazy } from '../lib/lazy';
import { readPref, writePref } from '../lib/prefs';
import { barOf, compactRs, money, tone } from '../lib/trade-journal';
import { Card, dayText, rupees, shares, Stock } from './trade-analytics-bits';
import { figuresOf, findingsOf, groupBy, isWorth, marketFinder, monthsBefore, monthsOf, pick, roundsOf, runningOf, SETUP_RULES, signedPct, SPLITS, spreadOf, wilson, type By, type Doubt, type Figures, type Kind, type Round } from '../lib/trade-analytics';
import type { Context } from '../lib/trade-context';
import { dateOr } from '../lib/trade-views';
import { fyOf } from '../lib/tradebook';
import { contextAsked as asked, isins, loadContext, loadIsins, loadTradebook, tradebook, tradebookContext as context, tradebookFacts, tradebookKept } from '../lib/tradebook-store';
import { Trades } from './TradeList';
import { AfterSale } from './TradeAfterSale';
import { TradesSince } from './TradesSince';
import './trade-journal.css';
import './trade-analytics.css';

/** Its own chunk, and its figures asked for, when the view is opened. */
const ExitTest = lazy(() => import('./ExitTest').then((m) => ({ default: m.ExitTest })));
/** Loaded when the export is first asked for. */
const AnalyticsExport = lazy(() => import('./AnalyticsExport').then((m) => ({ default: m.AnalyticsExport })));

const KIND_KEY = 'trade-analytics-kind';
const PERIOD_KEY = 'trade-analytics-period';
const VIEW_KEY = 'trade-analytics-view';
const SINCE_KEY = 'trade-analytics-since';
const VIEWS = ['all', 'since', 'after', 'exits'] as const;
type View = (typeof VIEWS)[number];

const monthText = (m: string) => new Date(`${m}-01T00:00:00Z`).toLocaleDateString('en-IN', { month: 'short', year: '2-digit', timeZone: 'UTC' });
const times = (v: number | null) => (v === null ? '–' : v === Number.POSITIVE_INFINITY ? '∞' : `${v.toFixed(2)}×`);
const daysText = (v: number | null) => (v === null ? '–' : tlf(v.toFixed(v < 10 ? 1 : 0) === '1.0' ? '{0} day' : '{0} days', v.toFixed(v < 10 ? 1 : 0).replace(/\.0$/, '')));
const pctOf = (v: number | null, digits = 0) => (v === null ? '–' : `${v.toFixed(digits)}%`);

const DOUBT: Record<Doubt, string> = {
  action: 'The price was adjusted for a rights issue or demerger while you held it: part of the fall may be value you received another way.',
  jump: 'The price fell by almost half or more in one day while you held it, and no split or bonus is recorded for it here.',
  unknown: 'It lost 45% or more, and there are no prices here to tell a loss from a split or bonus.',
};

export function TradeAnalytics(props: { open(market: string): void; active: string; onAdd(): void }) {
  void loadTradebook();
  createEffect(
    on(tradebookKept, ({ trades }) => {
      if (trades.length) void loadIsins();
      void loadContext();
    }),
  );
  const rounds = createMemo(() => (asked().state === 'loading' ? null : roundsOf(tradebook(), context())));

  const [view, setView] = createSignal<View>(VIEWS.find((v) => v === readPref(VIEW_KEY)) ?? 'all');
  const [exporting, setExporting] = createSignal(false);
  const [kind, setKind] = createSignal<Kind>((['delivery', 'intraday', 'both'] as const).find((k) => k === readPref(KIND_KEY)) ?? 'delivery');
  const [period, setPeriod] = createSignal(readPref(PERIOD_KEY) ?? 'all');
  const today = new Date(Date.now() + 19_800_000).toISOString().slice(0, 10);
  // Two months back, until a day is picked.
  const [since, setSince] = createSignal(dateOr(readPref(SINCE_KEY), monthsBefore(today, 2)));
  const years = createMemo(() => [...new Set([...(rounds()?.closed ?? []).map((r) => r.exit), ...(rounds()?.sales ?? []).map((x) => x.date)].map(fyOf))].sort().reverse());
  // A year kept from another tradebook is not offered: all of them, then.
  const chosen = () => (['3m', '12m'].includes(period()) || years().includes(period()) ? period() : 'all');
  const keep = (key: string, set: (v: never) => void) => (v: string) => {
    set(v as never);
    writePref(key, v);
  };
  const list = createMemo(() => pick(rounds()?.closed ?? [], kind(), chosen(), today));
  const ofKind = (k: Kind) => (view() === 'since' ? (rounds()?.closed ?? []).filter((r) => (k === 'both' || r.kind === k) && r.entry >= since()).length : pick(rounds()?.closed ?? [], k, chosen(), today).length);
  const figures = createMemo(() => figuresOf(list()));
  const findings = createMemo(() => findingsOf(list(), context(), kind(), rupees));
  const marketOf = createMemo(() => marketFinder(isins(), context()));

  return (
    <Show
      when={tradebook().length}
      fallback={
        <div class="empty hd-empty">
          <Show when={tradebookKept().where !== 'loading'} fallback={<p>{tl('Loading…')}</p>}>
            <p>{tl('Add your Zerodha tradebooks to see how your trades went: win rate, gains against losses, and which setups they came from.')}</p>
            <p>
              <button class="tb on" onClick={() => props.onAdd()}>
                {tl('Import tradebook')}
              </button>
            </p>
            <p class="dim">{tl('In Zerodha: Console → Reports → Tradebook → Equity, a financial year a file, as CSV. Choose every year at once. They are the same files that draw your buy and sell marks: added once, both use them.')}</p>
          </Show>
        </div>
      }
    >
      <div class="jr ta">
        <Show when={exporting()}>
          <Suspense>
            <AnalyticsExport since={since()} today={today} onClose={() => setExporting(false)} />
          </Suspense>
        </Show>
        <div class="toolbar jr-bar">
          <Segmented
            items={[
              { id: 'all' as const, label: tl('All trades'), tip: 'Every closed trade: its figures, by month, and how each setup did' },
              { id: 'since' as const, label: tl('Since a date'), tip: 'Only trades you started on or after a day you pick, with the positions still open beside them' },
              { id: 'after' as const, label: tl('After I sold'), tip: 'What each stock did in the three months after you sold it' },
              { id: 'exits' as const, label: tl('Exit test'), tip: 'Your own buys sold by simple rules instead, and your weekly RSI idea on every stock' },
            ]}
            value={view()}
            onChange={keep(VIEW_KEY, setView as (v: never) => void)}
          />
          <span class="grow" />
          <button class="jr-btn ta-export" data-tip="Every figure and trade of all four views in one file, saved to your computer" onClick={() => setExporting(true)}>
            {tl('Export')}
          </button>
        </div>
        {/* The exit test is of every delivery position there is: nothing to pick. */}
        <Show when={view() !== 'exits'}>
          <div class="toolbar jr-bar">
            <Show when={view() !== 'after'}>
              <Segmented
                items={[
                  { id: 'delivery' as const, label: tlf('Delivery ({0})', ofKind('delivery')), tip: 'Shares held overnight or longer' },
                  { id: 'intraday' as const, label: tlf('Intraday ({0})', ofKind('intraday')), tip: 'What was both bought and sold in one stock on one day, at that day’s average prices, even beside shares you kept' },
                  { id: 'both' as const, label: tl('Both'), tip: 'Delivery and intraday trades together' },
                ]}
                value={kind()}
                onChange={keep(KIND_KEY, setKind as (v: never) => void)}
              />
            </Show>
            <Show
              when={view() !== 'since'}
              fallback={
                <label class="ta-since">
                  {tl('Trades started since')}
                  <input type="date" class="jr-date" max={today} value={since()} onChange={(e) => (e.currentTarget.value = dateOr(e.currentTarget.value, since())) && keep(SINCE_KEY, setSince as (v: never) => void)(e.currentTarget.value)} />
                </label>
              }
            >
              <select class="jr-sel" aria-label={tl('Period')} data-tip={view() === 'after' ? 'Which sales, by the day you sold' : 'Which trades, by the day each one ended'} value={chosen()} onChange={(e) => keep(PERIOD_KEY, setPeriod as (v: never) => void)(e.currentTarget.value)}>
                <option value="all">{tl('All years')}</option>
                <option value="3m">{tl('Last 3 months')}</option>
                <option value="12m">{tl('Last 12 months')}</option>
                <For each={years()}>{(y) => <option value={y}>{y}</option>}</For>
              </select>
            </Show>
          </div>
        </Show>
        <Show when={rounds()} fallback={<div class="jr-empty" role="status">{tl('Reading the prices around your trades…')}</div>}>
          {(r) => (
            <div class="jr-body ta-body">
              <TradebookUpTo onAdd={props.onAdd} />
              <Show when={view() === 'all'}>
                <p class="ta-about">
                  {tlf('From your tradebook, {0} to {1}. One trade is a stock from the first share bought to the last one sold, however many buys and sales it took. Where you still hold a part, what you sold so far counts as a trade against what those shares cost, until the rest is sold and it becomes one full trade.', dayText(tradebookFacts().first), dayText(tradebookFacts().last))}{' '}
                  {r().charged ? tl('Results are after estimated charges: Zerodha’s and the government’s at today’s rates, as a tradebook lists none.') : tl('Results are before brokerage, STT and other charges: a tradebook lists none.')}
                </p>
              </Show>
              <Show when={asked().state === 'browser'}>
                <p class="ta-about">{tl('This tradebook is kept in this browser only, so there are no setups, no estimated charges and no adjustment for splits. Those need the owner signed in to their own server.')}</p>
              </Show>
              <Show when={(asked() as { why?: string }).why}>
                {(why) => (
                  <div class="jr-trouble ta-trouble" role="alert">
                    {tlf('The prices around your trades were not read ({0}): no setups, charges or splits below.', tl(why()))}{' '}
                    <button class="jr-btn" onClick={() => void loadContext(true)}>
                      {tl('Try again')}
                    </button>
                  </div>
                )}
              </Show>
              <Show when={view() === 'since'}>
                <TradesSince rounds={r()} context={context()} since={since()} kind={kind()} today={today} active={props.active} open={props.open} marketOf={marketOf()} />
              </Show>
              <Show when={view() === 'after'}>
                <AfterSale rounds={r()} context={context()} period={chosen()} today={today} active={props.active} open={props.open} marketOf={marketOf()} />
              </Show>
              <Show when={view() === 'exits'}>
                <Suspense fallback={<div class="jr-empty" role="status">{tl('Loading…')}</div>}>
                  <ExitTest active={props.active} open={props.open} marketOf={marketOf()} />
                </Suspense>
              </Show>
              <Show when={view() === 'all'}>
                <Show
                  when={list().length}
                  fallback={<div class="jr-empty">{r().closed.length ? tl('No trades of this kind ended in this period.') : tl('No trades to figure yet: every share bought is still held, or the purchase of those sold is not in the tradebook.')}</div>}
                >
                  <Show when={list().length < 20} fallback={<Findings list={findings()} />}>
                    <p class="ta-few">{tlf('Only {0} closed trades here: too few to say what stands out.', list().length)}</p>
                  </Show>
                  <Cards f={figures()} charged={r().charged} kind={kind()} />
                  <div class="ta-charts">
                    <Running list={list()} />
                    <Months list={list()} />
                    <Spread list={list()} />
                  </div>
                  <Groups list={list()} context={context()} kind={kind()} />
                </Show>
                <LeftOut rounds={r()} left={context()?.left ?? 0} open={props.open} marketOf={marketOf()} />
                <Trades list={list()} context={context()} active={props.active} open={props.open} marketOf={marketOf()} />
              </Show>
            </div>
          )}
        </Show>
      </div>
    </Show>
  );
}

function Findings(props: { list: ReturnType<typeof findingsOf> }) {
  return (
    <Show when={props.list.length}>
      <section class="ta-box" aria-label={tl('What stands out')}>
        <h4 data-tip="Facts about these trades that their number supports. They describe the past and are not advice.">{tl('What stands out')}</h4>
        <ul class="ta-found">
          <For each={props.list}>{(f) => <li>{tlf(f.text, ...f.values.map((v) => (typeof v === 'string' ? tl(v) : v)))}</li>}</For>
        </ul>
      </section>
    </Show>
  );
}

// ---------------------------------------------------------------- figures

function Cards(props: { f: Figures; charged: boolean; kind: Kind }) {
  const f = () => props.f;
  const named = (r: Round | null) => (r ? `${r.symbol} · ${signedPct(r.pct)} · ${dayText(r.exit)}` : undefined);
  return (
    <div class="jr-cards ta-cards">
      <Card label={tl('Net result')} value={money(f().net)} tone={tone(f().net)} sub={props.charged ? tlf('after about {0} of charges', rupees(f().charges)) : tl('before charges')} tip="Everything these closed trades made or lost together" />
      <Card label={tl('Closed trades')} value={String(f().trades)} sub={[tlf('{0} won', f().wins), tlf('{0} lost', f().losses), ...(f().even ? [tlf('{0} even', f().even)] : []), ...(f().partial ? [tlf('incl. {0} part sold', f().partial)] : [])].join(' · ')} tip="Positions sold down to nothing in this period, and the part sold of those you still hold, each one trade; shares still held are counted nowhere" />
      <Card label={tl('Win rate')} value={pctOf(f().winRate)} sub={tlf('{0} of {1}', f().wins, f().trades)} tip="How many of every 100 closed trades made money" />
      <Card label={tl('Average gain')} value={signedPct(f().avgWinPct)} tone={tone(f().avgWinPct)} sub={tl('a winning trade')} tip="The average result of the trades that made money, as a percentage of what you paid for the shares" />
      <Card label={tl('Average loss')} value={signedPct(f().avgLossPct)} tone={tone(f().avgLossPct)} sub={tl('a losing trade')} tip="The average result of the trades that lost money, as a percentage of what you paid for the shares" />
      <Card label={tl('Gain against loss')} value={times(f().payoff)} sub={tl('payoff ratio')} tip="The average gain divided by the average loss, both in percent: at 2× a winner makes twice what a loser costs" />
      <Card label={tl('Profit factor')} value={times(f().profitFactor)} sub={f().losses ? tl('won ÷ lost, in ₹') : tl('no losing trade')} tip="All the rupees won divided by all the rupees lost: above 1 the trades made money together" />
      <Card label={tl('Per trade')} value={money(f().avgRs)} tone={tone(f().avgRs)} sub={`${signedPct(f().avgPct)} ${tl('on average')}`} tip="Expectancy: what an average trade made or lost, winners and losers together. The percentage counts every trade alike, the rupees count large ones more." />
      <Card label={tl('Largest win')} value={money(f().best?.net)} tone={tone(f().best?.net)} sub={named(f().best)} tip="The one trade that made the most rupees" />
      <Card label={tl('Largest loss')} value={money(f().worst?.net)} tone={tone(f().worst?.net)} sub={named(f().worst)} tip="The one trade that lost the most rupees" />
      <Card label={tl('Deepest fall')} value={money(-f().drawdown)} tone={f().drawdown > 0 ? 'neg' : 'flat'} sub={tl('from its highest total')} tip="Maximum drawdown: the most the running total of closed trades fell from its highest point; swings of shares you held are not in it" />
      <Card label={tl('Losses in a row')} value={String(f().losing)} sub={tl('the longest run')} tip="The most losing trades one after another, in the order they ended" />
      <Show when={props.kind !== 'intraday'}>
        <Card label={tl('Winners held')} value={daysText(f().winDays)} sub={tl('on average')} tip="Calendar days from the first buy to the latest sale, averaged over the trades that made money" />
        <Card label={tl('Losers held')} value={daysText(f().lossDays)} sub={tl('on average')} tip="Calendar days from the first buy to the latest sale, averaged over the trades that lost money" />
      </Show>
    </div>
  );
}

// ---------------------------------------------------------------- charts

const W = 600;
const H = 110;

function Running(props: { list: Round[] }) {
  const totals = createMemo(() => runningOf(props.list));
  const range = () => [Math.min(0, ...totals()), Math.max(0, ...totals())] as const;
  const y = (v: number) => H - ((v - range()[0]) / (range()[1] - range()[0] || 1)) * H;
  /** The trade under the pointer, or stepped to by the arrow keys. */
  const [at, setAt] = createSignal<number | null>(null);
  createEffect(on(() => props.list, () => setAt(null)));
  const shown = () => Math.min(at() ?? totals().length - 1, totals().length - 1);
  const x = (i: number) => ((i + 1) / totals().length) * W;
  const point = (e: PointerEvent & { currentTarget: Element }) => {
    const box = e.currentTarget.getBoundingClientRect();
    setAt(Math.max(0, Math.min(totals().length - 1, Math.round(((e.clientX - box.left) / box.width) * totals().length) - 1)));
  };
  const step = (e: KeyboardEvent) => {
    const by = e.key === 'ArrowLeft' ? -1 : e.key === 'ArrowRight' ? 1 : 0;
    if (!by) return;
    e.preventDefault();
    e.stopPropagation();
    setAt(Math.max(0, Math.min(totals().length - 1, shown() + by)));
  };
  const said = () => {
    const r = props.list[shown()]!;
    return `${dayText(r.exit)} · ${r.symbol} ${money(r.net)} · ${tl('total')} ${money(totals()[shown()])}`;
  };
  return (
    <figure class="ta-box ta-wide">
      <figcaption data-tip="Every closed trade’s result added to those before it, in the order they ended">
        <b>{tl('Running total')}</b> <span class="num">{said()}</span>
      </figcaption>
      <div class="ta-plot">
        <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" class="jr-eq-svg" role="slider" tabindex="0" aria-label={tl('Running total, trade by trade')} aria-valuemin={1} aria-valuemax={totals().length} aria-valuenow={shown() + 1} aria-valuetext={said()} onPointerMove={point} onPointerDown={point} onPointerLeave={() => setAt(null)} onKeyDown={step} onBlur={() => setAt(null)}>
          <line x1="0" x2={W} y1={y(0)} y2={y(0)} class="jr-eq-zero" />
          <path d={linePath([0, ...totals()], W, H, range()[0], range()[1])} class="jr-eq-line jr-eq-r" />
          <Show when={at() !== null}>
            <line x1={x(shown())} x2={x(shown())} y1="0" y2={H} class="ta-at" />
          </Show>
        </svg>
      </div>
      <div class="ta-axis">
        <span>{dayText(props.list[0]!.exit)}</span>
        <span>
          {tl('highest')} {compactRs(range()[1])} · {tl('lowest')} {compactRs(range()[0])}
        </span>
        <span>{dayText(props.list.at(-1)!.exit)}</span>
      </div>
    </figure>
  );
}

function Months(props: { list: Round[] }) {
  const months = createMemo(() => monthsOf(props.list));
  const top = () => Math.max(0, ...months().map((m) => m.net));
  const low = () => Math.min(0, ...months().map((m) => m.net));
  const span = () => top() - low() || 1;
  const best = () => months().reduce((a, m) => (m.net > a.net ? m : a));
  const worst = () => months().reduce((a, m) => (m.net < a.net ? m : a));
  const traded = () => months().filter((m) => m.trades);
  return (
    <figure class="ta-box">
      <figcaption data-tip="What the trades that ended in each month made or lost together; a month with none is left empty">
        <b>{tl('By month')}</b> <span>{tlf('{0} of {1} months up', traded().filter((m) => m.net > 0).length, traded().length)}</span>
      </figcaption>
      <div class="ta-cols" role="list" aria-label={tl('By month')}>
        <For each={months()}>
          {(m) => (
            <div class="ta-col" role="listitem" aria-label={`${monthText(m.month)}: ${money(m.net)}`} data-tip={m.trades ? `${monthText(m.month)}: ${money(m.net)} from ${m.trades} ${m.trades === 1 ? 'trade' : 'trades'}` : `${monthText(m.month)}: no trade ended`}>
              <Show when={m.trades}>
                <i class={m.net >= 0 ? 'pos' : 'neg'} style={{ top: `${((top() - Math.max(0, m.net)) / span()) * 100}%`, height: `${(Math.abs(m.net) / span()) * 100}%` }} />
              </Show>
            </div>
          )}
        </For>
        <hr class="ta-zero" style={{ top: `${(top() / span()) * 100}%` }} />
      </div>
      <div class="ta-axis">
        <span>{monthText(months()[0]!.month)}</span>
        <span>
          {tl('best')} {compactRs(best().net)} · {tl('worst')} {compactRs(worst().net)}
        </span>
        <span>{monthText(months().at(-1)!.month)}</span>
      </div>
    </figure>
  );
}

function Spread(props: { list: Round[] }) {
  const bins = createMemo(() => spreadOf(props.list));
  const most = () => Math.max(1, ...bins().map((b) => b.trades));
  const words = (b: { from: number; to: number }) => (b.from === Number.NEGATIVE_INFINITY ? `worse than ${b.to}%`.replace('-', '−') : b.to === Number.POSITIVE_INFINITY ? `${b.from}% or more` : `${b.from}% to ${b.to}%`.replaceAll('-', '−'));
  return (
    <figure class="ta-box">
      <figcaption data-tip="How many trades ended in each span of gain or loss, in percent of what you paid">
        <b>{tl('Spread of results')}</b> <span>{tl('trades by gain or loss')}</span>
      </figcaption>
      <div class="ta-cols ta-spread" role="list" aria-label={tl('Spread of results')}>
        <For each={bins()}>
          {(b) => (
            <div class="ta-col" role="listitem" aria-label={`${words(b)}: ${b.trades}`} data-tip={`${words(b)}: ${b.trades} ${b.trades === 1 ? 'trade' : 'trades'}`}>
              <Show when={b.trades}>
                <span class="ta-n">{b.trades}</span>
                <i class={b.from >= 0 ? 'pos' : 'neg'} style={{ height: `${(b.trades / most()) * 78}%`, bottom: '0' }} />
              </Show>
            </div>
          )}
        </For>
      </div>
      {/* Each label under the line between two bars. */}
      <div class="ta-edges" aria-hidden="true">
        <For each={bins().slice(1)}>{(b, i) => <span style={{ left: `${((i() + 1) / bins().length) * 100}%` }}>{String(b.from).replace('-', '−')}</span>}</For>
      </div>
    </figure>
  );
}

// ---------------------------------------------------------------- which setups

function Groups(props: { list: Round[]; context: Context | null; kind: Kind }) {
  const [by, setBy] = createSignal<By>('setup');
  const offered = createMemo(() => SPLITS.filter((s) => isWorth(s.id, props.list, props.kind)));
  const split = () => offered().find((s) => s.id === by()) ?? offered()[0]!;
  const grouped = createMemo(() => groupBy(split().id, props.list, props.context, rupees));
  const nets = () => grouped().rows.map((g) => ({ netPnl: g.figures.net }));
  /** What the count allows for the win rate, in words. */
  const range = (f: Figures) => {
    const [a, b] = wilson(f.wins, f.trades).map((v) => Math.round(v * 100));
    return `${f.wins} of ${f.trades} won. With this many trades, the lasting win rate could be anywhere from about ${a}% to ${b}%.`;
  };
  return (
    <section class="ta-groups" aria-label={tl('How each setup did')}>
      <h4>{tl('How each setup did')}</h4>
      <div class="jr-tabs" role="tablist">
        <For each={offered()}>
          {(s) => (
            <button role="tab" aria-selected={split().id === s.id} classList={{ on: split().id === s.id }} onClick={() => setBy(s.id)}>
              {tl(s.name)}
            </button>
          )}
        </For>
      </div>
      <p class="ta-about">{tl(split().about)}</p>
      <Show when={grouped().rows.length}>
        <div class="jr-scroll">
          <table class="jr-table ta-table">
            <thead>
              <tr>
                <th scope="col">{tl(split().name)}</th>
                <th scope="col" data-tip="Closed trades in the group">{tl('Trades')}</th>
                <th scope="col" data-tip="How many of every 100 made money">{tl('Win rate')}</th>
                <th scope="col" class="jr-hide-sm" data-tip="The average gain of the trades that made money, in percent of what was paid">{tl('Avg gain')}</th>
                <th scope="col" class="jr-hide-sm" data-tip="The average loss of the trades that lost money, in percent of what was paid">{tl('Avg loss')}</th>
                <th scope="col" data-tip="Expectancy: the average result of every trade in the group">{tl('Per trade')}</th>
                <th scope="col" data-tip="Everything the group made or lost together">{tl('Total')}</th>
                <th scope="col" class="jr-hide-sm jr-barcol" aria-hidden="true" />
              </tr>
            </thead>
            <tbody>
              <For each={grouped().rows}>
                {(g) => (
                  <tr classList={{ few: g.few }}>
                    <th scope="row">
                      <span>{tl(g.name)}</span>
                      <Show when={g.few}>
                        <em data-tip="Under 10 trades: a result this small in number is mostly chance">{tl('too few to judge')}</em>
                      </Show>
                      <Show when={g.rule}>
                        <small>{tl(g.rule)}</small>
                      </Show>
                    </th>
                    <td>{g.figures.trades}</td>
                    <td data-tip={range(g.figures)}>{pctOf(g.figures.winRate)}</td>
                    <td class={`jr-hide-sm ${g.few ? '' : tone(g.figures.avgWinPct)}`}>{signedPct(g.figures.avgWinPct)}</td>
                    <td class={`jr-hide-sm ${g.few ? '' : tone(g.figures.avgLossPct)}`}>{signedPct(g.figures.avgLossPct)}</td>
                    <td class={g.few ? '' : tone(g.figures.avgPct)} data-tip={`${money(g.figures.avgRs)} a trade on average`}>
                      {signedPct(g.figures.avgPct)}
                      <small>{money(g.figures.avgRs)}</small>
                    </td>
                    <td class={g.few ? '' : tone(g.figures.net)}>{money(g.figures.net)}</td>
                    <td class="jr-hide-sm jr-barcol" aria-hidden="true">
                      <div class="jr-track">
                        <i class={g.few ? 'ta-dimbar' : g.figures.net >= 0 ? 'pos' : 'neg'} style={{ left: `${barOf(g.figures.net, nets()).left}%`, width: `${barOf(g.figures.net, nets()).width}%` }} />
                      </div>
                    </td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </div>
      </Show>
      <Show when={grouped().without.length}>
        <p class="ta-about">
          {tl('Not in this table:')} {grouped().without.map((w) => `${w.trades} (${tl(w.why)})`).join(', ')}.
        </p>
      </Show>
    </section>
  );
}

// ---------------------------------------------------------------- what is not in the figures

function LeftOut(props: { rounds: ReturnType<typeof roundsOf>; left: number; open(market: string): void; marketOf(r: { key: string; symbol: string }): string | null }) {
  const r = () => props.rounds;
  const doubt = () => r().doubted.reduce((a, x) => a + x.net, 0);
  const splits = () => r().closed.filter((x) => x.split).length;
  const stocks = () => new Set(r().unknown.map((u) => u.symbol)).size;
  return (
    <section class="ta-out" aria-label={tl('Not in the figures')}>
      <Show when={r().open.length}>
        <details class="ta-box">
          <summary>{tlf(r().open.length === 1 ? '{0} position still open: the shares left are in no figure above' : '{0} positions still open: the shares left are in no figure above', r().open.length)}</summary>
          <div class="jr-scroll">
            <table class="jr-table">
              <thead>
                <tr>
                  <th scope="col">{tl('Stock')}</th>
                  <th scope="col" class="jr-hide-sm">{tl('First bought')}</th>
                  <th scope="col">{tl('Shares left')}</th>
                  <th scope="col">{tl('Their cost')}</th>
                  <th scope="col" data-tip="Made on the shares of this position already sold, matched first in, first out, before charges. It is in the figures above as a trade marked part sold">{tl('Booked so far')}</th>
                </tr>
              </thead>
              <tbody>
                <For each={r().open}>
                  {(o) => (
                    <tr>
                      <td>
                        <Stock symbol={o.symbol} market={props.marketOf(o)} open={props.open} />
                      </td>
                      <td class="jr-hide-sm">{dayText(o.entry)}</td>
                      <td>{shares(o.qty)}</td>
                      <td>{rupees(o.cost)}</td>
                      <td class={tone(o.booked)}>{o.booked ? money(o.booked) : '–'}</td>
                    </tr>
                  )}
                </For>
              </tbody>
            </table>
          </div>
        </details>
      </Show>
      <Show when={r().doubted.length}>
        <details class="ta-box ta-warn">
          <summary>{tlf(r().doubted.length === 1 ? '{0} trade held out for you to check ({1} by its prices alone)' : '{0} trades held out for you to check ({1} by their prices alone)', r().doubted.length, money(doubt()))}</summary>
          <p class="ta-about">{tl('A split, bonus or demerger can make a trade look like a large loss that never happened. These are left out of every figure above; if they are real losses, the net result is that much lower.')}</p>
          <For each={r().doubted}>
            {(x) => (
              <p class="ta-doubt">
                <Stock symbol={x.symbol} market={props.marketOf(x)} open={props.open} /> {dayText(x.entry)} – {dayText(x.exit)}, {money(x.net)} ({signedPct(x.pct, 0)}). {tl(DOUBT[x.doubt!])}
              </p>
            )}
          </For>
        </details>
      </Show>
      <ul class="ta-notes">
        <Show when={r().unknown.length}>
          <li>{tlf(r().unknown.length === 1 ? '{0} sale left out, in full or in part: the purchase is not in your tradebook (bought before its first day, a bonus, an IPO or shares moved in), so there is no cost to set it against.' : '{0} sales ({1} stocks) left out, in full or in part: the purchase is not in your tradebook (bought before its first day, a bonus, an IPO or shares moved in), so there is no cost to set them against.', r().unknown.length, stocks())}</li>
        </Show>
        <Show when={r().parked.length}>
          <li>{tlf(r().parked.length === 1 ? '{0} trade in a liquid, gilt or bond fund left out ({1}): money parked, not a trade.' : '{0} trades in liquid, gilt or bond funds left out ({1}): money parked, not trades.', r().parked.length, money(r().parked.reduce((a, x) => a + x.net, 0)))}</li>
        </Show>
        <Show when={splits()}>
          <li>{tlf(splits() === 1 ? '{0} trade was held through a split or bonus: its shares and cost are adjusted for it.' : '{0} trades were held through a split or bonus: their shares and cost are adjusted for it.', splits())}</li>
        </Show>
        <Show when={props.left}>
          <li>{tlf('The oldest {0} days of trading are too many for the server to look up at once, so no charges are taken off anywhere.', props.left.toLocaleString('en-IN'))}</li>
        </Show>
      </ul>
    </section>
  );
}
