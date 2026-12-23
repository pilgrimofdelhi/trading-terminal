/**
 * Holdings → Analytics: how the trades of the tradebook went (lib/trade-analytics
 * says what a trade is and works every figure out). Its totals, the running
 * result, each month, the spread of results, how entries of each kind did, what
 * is left out and why, and every trade, a click from its chart.
 *
 * The charts behind the entries, splits and estimated charges come in one answer
 * from the owner's server; a tradebook kept in this browser has none of them,
 * and the page says so rather than guess.
 */
import { createEffect, createMemo, createSignal, For, type JSX, on, onCleanup, Show } from 'solid-js';
import { Segmented } from '../components/controls';
import { linePath } from '../lib/breadth-series';
import { tl, tlf } from '../lib/i18n';
import { authHeaders } from '../lib/owner';
import { readPref, writePref } from '../lib/prefs';
import { barOf, compactRs, money, tone } from '../lib/trade-journal';
import { entryOf, figuresOf, findingsOf, groupBy, isWorth, marketFinder, monthsOf, pick, readContext, roundsOf, runningOf, SETUP_RULES, signedPct, SPLITS, spreadOf, wilson, type By, type Context, type Doubt, type Figures, type Kind, type Round } from '../lib/trade-analytics';
import { fyOf } from '../lib/tradebook';
import { isins, loadIsins, loadTradebook, tradebook, tradebookFacts, tradebookKept } from '../lib/tradebook-store';
import './trade-journal.css';
import './trade-analytics.css';

const KIND_KEY = 'trade-analytics-kind';
const PERIOD_KEY = 'trade-analytics-period';
/** Trades shown at first, and more at a time. */
const PAGE = 50;

const rupees = (v: number) => money(v).replace(/^\+/, '');
const dayText = (d: string) => new Date(`${d}T00:00:00Z`).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', year: '2-digit', timeZone: 'UTC' });
const monthText = (m: string) => new Date(`${m}-01T00:00:00Z`).toLocaleDateString('en-IN', { month: 'short', year: '2-digit', timeZone: 'UTC' });
const times = (v: number | null) => (v === null ? '–' : v === Number.POSITIVE_INFINITY ? '∞' : `${v.toFixed(2)}×`);
const daysText = (v: number | null) => (v === null ? '–' : tlf(v.toFixed(v < 10 ? 1 : 0) === '1.0' ? '{0} day' : '{0} days', v.toFixed(v < 10 ? 1 : 0).replace(/\.0$/, '')));
const pctOf = (v: number | null, digits = 0) => (v === null ? '–' : `${v.toFixed(digits)}%`);

/** What the server said of the tradebook's charts: asked for, here, not to be had, or not for a tradebook kept in this browser. */
type Asked = { state: 'loading' } | { state: 'ok'; context: Context } | { state: 'failed'; why: string } | { state: 'browser' };

async function askContext(signal: AbortSignal): Promise<Asked> {
  try {
    const res = await fetch('/api/tradebook/context', { headers: authHeaders(), signal });
    const raw = (await res.json().catch(() => null)) as { error?: string } | null;
    const context = res.ok ? readContext(raw) : null;
    return context ? { state: 'ok', context } : { state: 'failed', why: raw?.error ?? `the server answered ${res.status}` };
  } catch {
    return { state: 'failed', why: 'the server did not answer' };
  }
}

const DOUBT: Record<Doubt, string> = {
  action: 'The price was adjusted for a rights issue or demerger while you held it: part of the fall may be value you received another way.',
  jump: 'The price fell by almost half or more in one day while you held it, and no split or bonus is recorded for it here.',
  unknown: 'It lost 45% or more, and there are no prices here to tell a loss from a split or bonus.',
};

export function TradeAnalytics(props: { open(market: string): void; active: string; onAdd(): void }) {
  void loadTradebook();
  const [asked, setAsked] = createSignal<Asked>({ state: 'loading' });
  const [again, setAgain] = createSignal(0);
  createEffect(
    on([tradebook, () => tradebookKept().where, again], ([trades, where]) => {
      if (where === 'loading' || !trades.length) return;
      void loadIsins();
      if (where === 'browser') return void setAsked({ state: 'browser' });
      const stop = new AbortController();
      onCleanup(() => stop.abort());
      setAsked({ state: 'loading' });
      void askContext(stop.signal).then((a) => stop.signal.aborted || setAsked(a));
    }),
  );
  const context = () => {
    const a = asked();
    return a.state === 'ok' ? a.context : null;
  };
  const rounds = createMemo(() => (asked().state === 'loading' ? null : roundsOf(tradebook(), context())));

  const [kind, setKind] = createSignal<Kind>((['delivery', 'intraday', 'both'] as const).find((k) => k === readPref(KIND_KEY)) ?? 'delivery');
  const [period, setPeriod] = createSignal(readPref(PERIOD_KEY) ?? 'all');
  const today = new Date(Date.now() + 19_800_000).toISOString().slice(0, 10);
  const years = createMemo(() => [...new Set((rounds()?.closed ?? []).map((r) => fyOf(r.exit)))].sort().reverse());
  // A year kept from another tradebook is not offered: all of them, then.
  const chosen = () => (['3m', '12m'].includes(period()) || years().includes(period()) ? period() : 'all');
  const keep = (key: string, set: (v: never) => void) => (v: string) => {
    set(v as never);
    writePref(key, v);
  };
  const list = createMemo(() => pick(rounds()?.closed ?? [], kind(), chosen(), today));
  const ofKind = (k: Kind) => pick(rounds()?.closed ?? [], k, chosen(), today).length;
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
        <div class="toolbar jr-bar">
          <Segmented
            items={[
              { id: 'delivery' as const, label: tlf('Delivery ({0})', ofKind('delivery')), tip: 'Shares held overnight or longer' },
              { id: 'intraday' as const, label: tlf('Intraday ({0})', ofKind('intraday')), tip: 'What was both bought and sold in one stock on one day, at that day’s average prices, even beside shares you kept' },
              { id: 'both' as const, label: tl('Both'), tip: 'Delivery and intraday trades together' },
            ]}
            value={kind()}
            onChange={keep(KIND_KEY, setKind as (v: never) => void)}
          />
          <select class="jr-sel" aria-label={tl('Period')} data-tip="Which trades, by the day each one ended" value={chosen()} onChange={(e) => keep(PERIOD_KEY, setPeriod as (v: never) => void)(e.currentTarget.value)}>
            <option value="all">{tl('All years')}</option>
            <option value="3m">{tl('Last 3 months')}</option>
            <option value="12m">{tl('Last 12 months')}</option>
            <For each={years()}>{(y) => <option value={y}>{y}</option>}</For>
          </select>
        </div>
        <Show when={rounds()} fallback={<div class="jr-empty" role="status">{tl('Reading the prices around your trades…')}</div>}>
          {(r) => (
            <div class="jr-body ta-body">
              <p class="ta-about">
                {tlf('From your tradebook, {0} to {1}. One trade is a stock from the first share bought to the last one sold, however many buys and sales it took.', dayText(tradebookFacts().first), dayText(tradebookFacts().last))}{' '}
                {r().charged ? tl('Results are after estimated charges: Zerodha’s and the government’s at today’s rates, as a tradebook lists none.') : tl('Results are before brokerage, STT and other charges: a tradebook lists none.')}
              </p>
              <Show when={asked().state === 'browser'}>
                <p class="ta-about">{tl('This tradebook is kept in this browser only, so there are no setups, no estimated charges and no adjustment for splits. Those need the owner signed in to their own server.')}</p>
              </Show>
              <Show when={(asked() as { why?: string }).why}>
                {(why) => (
                  <div class="jr-trouble ta-trouble" role="alert">
                    {tlf('The prices around your trades were not read ({0}): no setups, charges or splits below.', tl(why()))}{' '}
                    <button class="jr-btn" onClick={() => setAgain((n) => n + 1)}>
                      {tl('Try again')}
                    </button>
                  </div>
                )}
              </Show>
              <Show
                when={list().length}
                fallback={<div class="jr-empty">{r().closed.length ? tl('No trades of this kind ended in this period.') : tl('No closed trades yet: every share bought is still held, or its purchase is not in the tradebook.')}</div>}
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

function Cards(props: { f: Figures; charged: boolean; kind: Kind }) {
  const f = () => props.f;
  const named = (r: Round | null) => (r ? `${r.symbol} · ${signedPct(r.pct)} · ${dayText(r.exit)}` : undefined);
  return (
    <div class="jr-cards ta-cards">
      <Card label={tl('Net result')} value={money(f().net)} tone={tone(f().net)} sub={props.charged ? tlf('after about {0} of charges', rupees(f().charges)) : tl('before charges')} tip="Everything these closed trades made or lost together" />
      <Card label={tl('Closed trades')} value={String(f().trades)} sub={[tlf('{0} won', f().wins), tlf('{0} lost', f().losses), ...(f().even ? [tlf('{0} even', f().even)] : [])].join(' · ')} tip="Positions sold down to nothing in this period; those still open are listed further down and counted nowhere" />
      <Card label={tl('Win rate')} value={pctOf(f().winRate)} sub={tlf('{0} of {1}', f().wins, f().trades)} tip="How many of every 100 closed trades made money" />
      <Card label={tl('Average gain')} value={signedPct(f().avgWinPct)} tone={tone(f().avgWinPct)} sub={tl('a winning trade')} tip="The average result of the trades that made money, as a percentage of what you paid for the shares" />
      <Card label={tl('Average loss')} value={signedPct(f().avgLossPct)} tone={tone(f().avgLossPct)} sub={tl('a losing trade')} tip="The average result of the trades that lost money, as a percentage of what you paid for the shares" />
      <Card label={tl('Gain against loss')} value={times(f().payoff)} sub={tl('payoff ratio')} tip="The average gain divided by the average loss, both in percent: at 2× a winner makes twice what a loser costs" />
      <Card label={tl('Profit factor')} value={times(f().profitFactor)} sub={f().losses ? tl('won ÷ lost, in ₹') : tl('no losing trade')} tip="All the rupees won divided by all the rupees lost: above 1 the trades made money together" />
      <Card label={tl('Per trade')} value={money(f().avgRs)} tone={tone(f().avgRs)} sub={`${signedPct(f().avgPct)} ${tl('on average')}`} tip="Expectancy: what an average trade made or lost, winners and losers together. The percentage counts every trade alike, the rupees count large ones more." />
      <Card label={tl('Largest win')} value={money(f().best?.net)} tone={tone(f().best?.net)} sub={named(f().best)} tip="The one trade that made the most rupees" />
      <Card label={tl('Largest loss')} value={money(f().worst?.net)} tone={tone(f().worst?.net)} sub={named(f().worst)} tip="The one trade that lost the most rupees" />
      <Card label={tl('Deepest fall')} value={money(-f().drawdown)} tone={f().drawdown > 0 ? 'neg' : 'flat'} sub={tl('from its highest total')} tip="Maximum drawdown: the most the running total of closed trades fell from its highest point; swings while a trade was open are not in it" />
      <Card label={tl('Losses in a row')} value={String(f().losing)} sub={tl('the longest run')} tip="The most losing trades one after another, in the order they ended" />
      <Show when={props.kind !== 'intraday'}>
        <Card label={tl('Winners held')} value={daysText(f().winDays)} sub={tl('on average')} tip="Calendar days from the first buy to the last sale, averaged over the trades that made money" />
        <Card label={tl('Losers held')} value={daysText(f().lossDays)} sub={tl('on average')} tip="Calendar days from the first buy to the last sale, averaged over the trades that lost money" />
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
          <summary>{tlf(r().open.length === 1 ? '{0} position still open: in no figure above' : '{0} positions still open: in no figure above', r().open.length)}</summary>
          <div class="jr-scroll">
            <table class="jr-table">
              <thead>
                <tr>
                  <th scope="col">{tl('Stock')}</th>
                  <th scope="col" class="jr-hide-sm">{tl('First bought')}</th>
                  <th scope="col">{tl('Shares left')}</th>
                  <th scope="col">{tl('Their cost')}</th>
                  <th scope="col" data-tip="Made on the shares of this position already sold, matched first in, first out, before charges">{tl('Booked so far')}</th>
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
                      <td>{Number(o.qty.toFixed(2)).toLocaleString('en-IN')}</td>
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

/** A stock's name, a button to its chart where there is one here. */
function Stock(props: { symbol: string; market: string | null; open(market: string): void }) {
  return (
    <Show when={props.market} fallback={<span data-tip="This stock has no chart here">{props.symbol}</span>}>
      {(m) => (
        <button class="jr-sym" data-tip="Show on the chart, with your buys and sales marked" onClick={(e) => (e.stopPropagation(), props.open(m()))}>
          {props.symbol}
        </button>
      )}
    </Show>
  );
}

// ---------------------------------------------------------------- every trade

type SortKey = 'symbol' | 'entry' | 'exit' | 'days' | 'cost' | 'pct' | 'net' | 'setup';

const COLUMNS: { key: SortKey; label: string; tip: string; hide?: boolean }[] = [
  { key: 'symbol', label: 'Stock', tip: 'Click a stock for its chart' },
  { key: 'entry', label: 'Bought', tip: 'The day of the first buy', hide: true },
  { key: 'exit', label: 'Sold', tip: 'The day the last share was sold' },
  { key: 'days', label: 'Days', tip: 'Calendar days held', hide: true },
  { key: 'cost', label: 'Paid', tip: 'Everything paid for the shares', hide: true },
  { key: 'pct', label: 'Result %', tip: 'The result in percent of what was paid' },
  { key: 'net', label: 'Result', tip: 'Made or lost, in rupees' },
  { key: 'setup', label: 'Setup', tip: 'The setup worked out from the prices before the first buy', hide: true },
];

function Trades(props: { list: Round[]; context: Context | null; active: string; open(market: string): void; marketOf(r: { key: string; symbol: string }): string | null }) {
  const [sort, setSort] = createSignal<{ key: SortKey; down: boolean }>({ key: 'exit', down: true });
  const [most, setMost] = createSignal(PAGE);
  createEffect(on(() => props.list, () => setMost(PAGE), { defer: true }));
  const setupOf = (r: Round) => SETUP_RULES.findIndex((s) => s.id === entryOf(r, props.context)?.setup);
  const value = (r: Round, key: SortKey): string | number => (key === 'setup' ? (setupOf(r) + 7) % 7 : key === 'exit' ? r.ended : r[key]);
  const sorted = createMemo(() => {
    const { key, down } = sort();
    return props.list.map((r, i) => ({ r, i, v: value(r, key) })).sort((a, b) => (a.v < b.v ? -1 : a.v > b.v ? 1 : a.i - b.i) * (down ? -1 : 1)).map((x) => x.r);
  });
  const by = (key: SortKey) => setSort((s) => ({ key, down: s.key === key ? !s.down : key !== 'symbol' && key !== 'setup' }));
  const cell = (key: SortKey, r: Round): JSX.Element => {
    switch (key) {
      case 'symbol':
        return (
          <>
            <Stock symbol={r.symbol} market={props.marketOf(r)} open={props.open} />
            <Show when={r.kind === 'intraday'}>
              <span class="jr-tag">{tl('intraday')}</span>
            </Show>
            <Show when={r.split}>
              <span class="jr-tag" data-tip="Held through a split or bonus: shares and cost are adjusted for it">{tl('split')}</span>
            </Show>
          </>
        );
      case 'entry':
        return dayText(r.entry);
      case 'exit':
        return dayText(r.exit);
      case 'days':
        return r.days;
      case 'cost':
        return rupees(r.cost);
      case 'pct':
        return signedPct(r.pct);
      case 'net':
        return money(r.net);
      case 'setup':
        return tl(SETUP_RULES[setupOf(r)]?.name ?? 'Not known');
    }
  };
  return (
    <Show when={props.list.length}>
      <section class="jr-list" aria-label={tl('Trades')}>
        <div class="jr-list-head">
          <b>{tl('Trades')}</b>
          <span class="dim">{props.list.length}</span>
        </div>
        <div class="jr-scroll">
          <table class="jr-table ta-trades">
            <thead>
              <tr>
                <For each={COLUMNS}>
                  {(c) => (
                    <th scope="col" classList={{ 'jr-hide-sm': !!c.hide }} aria-sort={sort().key === c.key ? (sort().down ? 'descending' : 'ascending') : 'none'}>
                      <button class="ta-sort" classList={{ on: sort().key === c.key }} data-tip={c.tip} onClick={() => by(c.key)}>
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
                    <tr classList={{ pick: !!market(), active: market() === props.active }} onClick={() => market() && props.open(market()!)}>
                      <For each={COLUMNS}>{(c) => <td classList={{ 'jr-hide-sm': !!c.hide, [tone(r.net)]: c.key === 'pct' || c.key === 'net' }}>{cell(c.key, r)}</td>}</For>
                    </tr>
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
