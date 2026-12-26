/**
 * Trade Plan (Phase C, PAPER only): the shortlist of today or, from the
 * close on, of the next session (lib/plan-day), and what the rules see
 * in each name, the paper positions, the risk limits, and the 15:00 carry
 * review. Orders go to Stonky's paper broker, never to Dhan. See lib/trade
 * and docs/trading-rulebook.md.
 */
import { createEffect, createMemo, createSignal, For, Index, type JSX, on, onCleanup, Show } from 'solid-js';
import { Confirm, nseStocks, PaperBadge } from '../components/OrderTicket';
import { PaperResetButton } from '../components/PaperReset';
import { RegimeSize } from '../components/RegimeSize';
import {
  api,
  CHECKS,
  type Check,
  type ItemMode,
  type ItemProduct,
  istDate,
  loadAll,
  mergePlan,
  type Mode,
  nseFinder,
  otherPlan,
  overrideOpen,
  paperCashText,
  parseShortlist,
  pct,
  plan,
  type PlanEntry,
  planEntry,
  type PlanItem,
  type Position,
  positions,
  price,
  review,
  reviewShown,
  risk,
  riskView,
  regimeTip,
  regimeWords,
  rText,
  rupees,
  type Result,
  saveSettings,
  savePlan,
  setManualTicket,
  settings,
  showPlanOf,
  statusText,
  stopProblem,
  troubleOfLoad,
  valueOf,
  watchTrade,
} from '../lib/trade';
import { dayLabel, daysBefore, planDays, shownDay } from '../lib/plan-day';
import { closeDay, keepAll, keepNumber, keepStrongest, keptText, loadStrength, nextSort, sorted, type Strength, type StrengthSort, strengthTip } from '../lib/plan-strength';
import { everyVisible } from '../lib/visible-poll';
import type { TradePlanPanelState } from '../workspace/model';
import { setLinkMarket, setPanelMarket, targetChart } from '../workspace/store';
import { toast } from '../lib/toasts';

const MODES: { id: Mode; label: string; tip: string }[] = [
  { id: 'off', label: 'Off', tip: 'The rules watch the market but suggest no trades' },
  { id: 'confirm', label: 'One-tap confirm', tip: 'The rules suggest each trade as a ticket. Nothing is bought until you confirm it.' },
  { id: 'auto', label: 'Auto', tip: 'The rules place paper orders automatically, without asking you' },
];

const CHECK_LABEL: Record<Check, string> = {
  mtf: 'MTF-eligible',
  rMultiple: 'In profit ≥ 1R',
  closeInRange: 'Strong close',
  noEvents: 'No results soon',
  marketOk: 'Market OK',
  margin: 'Margin OK',
};

/** The day picked for the shortlist, the same in every Trade Plan panel: they show one plan. */
const [picked, setPicked] = createSignal<{ day: string; first: string } | null>(null);

interface Ask {
  title: string;
  body: JSX.Element;
  yes: string;
  danger?: boolean;
  run(): Promise<Result<unknown>>;
}

export function TradePlanPanel(props: { panel: TradePlanPanelState }) {
  onCleanup(watchTrade());
  const [now, setNow] = createSignal(Date.now());
  const clock = setInterval(() => setNow(Date.now()), 1_000);
  onCleanup(() => clearInterval(clock));

  const s = () => valueOf(settings());
  const pos = () => valueOf(positions()) ?? [];
  const days = createMemo(() => planDays(now(), valueOf(plan())?.sessions), undefined, { equals: (a, b) => a.first === b.first && a.days.join() === b.days.join() });
  const date = createMemo(() => shownDay(days(), picked()));
  createEffect(() => showPlanOf(date()));
  /** The list of the day shown; none while it is another day's that is still held. */
  const items = () => {
    const p = [valueOf(plan()), valueOf(otherPlan())].find((x) => x?.date === date());
    return p ? p.items : null;
  };
  const trouble = () => troubleOfLoad(plan()) ?? (date() === istDate(now()) ? null : troubleOfLoad(otherPlan())) ?? troubleOfLoad(settings());
  const blocked = () => {
    const t = trouble();
    return t && (t.kind === 'signed-out' || t.kind === 'not-owner' || t.kind === 'not-found') ? t : null;
  };

  // The one question asked at a time, and its answer.
  const [ask, setAsk] = createSignal<Ask | null>(null);
  const [busy, setBusy] = createSignal(false);
  const [askError, setAskError] = createSignal<string | null>(null);
  const question = (a: Ask) => {
    setAskError(null);
    setAsk(a);
  };
  const answer = async () => {
    const a = ask();
    if (!a || busy()) return;
    setBusy(true);
    const got = await a.run();
    setBusy(false);
    // Closed while it ran (or another question asked since): its answer must not close or mark that one.
    const still = ask() === a;
    if (got.ok) {
      if (still) setAsk(null);
      void loadAll();
    } else if (still) setAskError(got.trouble.text);
    else toast({ tone: 'warn', title: `${a.yes}: not done`, body: got.trouble.text }, 10_000);
  };

  const open = (market: string) => {
    if (props.panel.link) return setLinkMarket(props.panel.link, market);
    const chart = targetChart();
    if (chart) setPanelMarket(chart.id, market);
  };

  const [modeError, setModeError] = createSignal<string | null>(null);
  const setMode = (mode: Mode) => {
    const cur = s();
    if (!cur || cur.mode === mode) return;
    const run = () => saveSettings({ ...cur, mode });
    if (mode === 'auto')
      return question({
        title: 'Turn on Auto?',
        body: (
          <>
            <p>
              In <b>Auto</b> the rules place <b>paper</b> orders by themselves whenever a stock on the shortlist meets every entry rule. No ticket asks you first.
            </p>
            <p class="dim">Still paper only: nothing reaches Dhan. The risk limits and the kill switch work as always.</p>
          </>
        ),
        yes: 'Yes, turn on Auto',
        run,
      });
    void run().then((got) => setModeError(got.ok ? null : got.trouble.text));
  };

  const kill = () =>
    question({
      title: 'Kill switch',
      body: (
        <>
          <p>
            <b>Exit all paper intraday positions and take no new buys today.</b>
          </p>
          <p class="dim">
            Open paper orders are cancelled and the mode is set to Off until tomorrow: no tickets, no automatic entries and no manual buys. Carried (MTF) positions are kept, each with one stop for all its shares. You can still exit positions and raise
            stops.
          </p>
        </>
      ),
      yes: 'Exit all and stop',
      danger: true,
      run: () => api.kill(),
    });

  return (
    <div class="panelcol tp">
      <div class="toolbar tp-bar">
        <b class="tp-date" data-tip="Today’s date in India">
          {istDate(now())}
        </b>
        <div class="tp-modes" role="radiogroup" aria-label="Trading mode for today">
          <For each={MODES}>
            {(m) => (
              <button role="radio" aria-checked={s()?.mode === m.id} classList={{ on: s()?.mode === m.id, [`tp-mode-${m.id}`]: true }} data-tip={m.tip} disabled={!s()} onClick={() => setMode(m.id)}>
                {m.label}
              </button>
            )}
          </For>
        </div>
        <PaperBadge />
        <Show when={s()}>{(cur) => <PaperResetButton capital={cur().capital} flat={valueOf(risk())?.paper?.flat ?? true} label="Reset paper" disabled={!!blocked()} />}</Show>
        <span class="spacer" />
        <button class="tp-btn" disabled={!!blocked()} onClick={() => setManualTicket({})} data-tip="Create your own paper order. It goes through the same risk checks.">
          + New order
        </button>
        <button class="tp-btn tp-kill" disabled={!!blocked()} onClick={kill} data-tip="Cancel all paper orders, exit intraday positions and block new buys for today. MTF positions stay open with their stops. You can still exit trades and raise stops.">
          Kill switch
        </button>
      </div>
      <Show
        when={!blocked() && plan().kind !== 'loading'}
        fallback={
          <div class="empty">
            <Show when={blocked()} fallback={<p>Loading the trade plan…</p>}>
              {(t) => (
                <>
                  <p>{t().text}</p>
                  <button class="btn" onClick={() => void loadAll()}>
                    Try again
                  </button>
                </>
              )}
            </Show>
          </div>
        }
      >
        <Show when={trouble() ?? (modeError() ? { text: modeError()! } : null)}>{(t) => <div class="tp-notice">{t().text}</div>}</Show>
        <div class="tp-body">
          <RiskBar />
          <Shortlist items={items()} date={date()} days={days().days} now={now()} onPick={(day) => setPicked({ day, first: days().first })} onOpen={open} />
          <Positions rows={pos()} onOpen={open} ask={question} />
          <Show when={reviewShown(now(), valueOf(review())?.length ?? 0, s()?.reviewAt)}>
            <Review now={now()} ask={question} />
          </Show>
        </div>
      </Show>
      <Show when={ask()}>
        {(a) => <Confirm title={a().title} body={a().body} yes={a().yes} danger={a().danger} busy={busy()} error={askError()} onYes={() => void answer()} onClose={() => setAsk(null)} />}
      </Show>
    </div>
  );
}

// ---------------------------------------------------------------- risk

function Bar(props: { label: string; value: string; fill: number; tone: string; tip: string }) {
  return (
    <div class="tp-meter" data-tip={props.tip}>
      <div class="tp-meter-top">
        <span>{props.label}</span>
        <b class={`tp-${props.tone}`}>{props.value}</b>
      </div>
      <div class="tp-track">
        <i class={`tp-fill tp-${props.tone}`} style={{ width: `${props.fill}%` }} />
      </div>
    </div>
  );
}

function RiskBar() {
  const view = createMemo(() => {
    const r = valueOf(risk());
    const s = valueOf(settings());
    return r && s ? { r, v: riskView(r, s) } : null;
  });
  return (
    <section class="tp-risk">
      <Show when={view()} fallback={<p class="dim tp-pad">Risk figures are loading…</p>}>
        {(x) => (
          <>
            <Show when={x().r.locked}>
              <div class="tp-locked" role="alert">
                <b>LOCKED</b> · no new trades today{x().r.lockReason ? `: ${x().r.lockReason}` : ''}
              </div>
            </Show>
            <div class="tp-meters">
              <Bar label="Open risk" value={`${rupees(x().v.open.rs)} · ${pct(x().v.open.pct)} of ${pct(x().v.open.limit, 1)}`} fill={x().v.open.fill} tone={x().v.open.tone} tip="Your loss if every open trade hits its stop, compared with your open-risk limit. Moving a stop to breakeven frees up risk, but open profit does not." />
              <Bar label="Daily loss" value={`${rupees(x().v.loss.rs)} · ${pct(x().v.loss.pct)} of ${pct(x().v.loss.limit, 1)}`} fill={x().v.loss.fill} tone={x().v.loss.tone} tip="Today’s net booked loss, with profits offsetting losses, plus the worst case at your current stops. At the limit, new entries are blocked for today." />
              <Bar label="MTF value" value={`${rupees(x().v.mtf.rs)} · ${x().v.mtf.x.toFixed(2)}× of ${x().v.mtf.cap}×`} fill={x().v.mtf.fill} tone={x().v.mtf.tone} tip="Total value of carried (MTF) positions as a multiple of your capital, compared with its limit" />
              <div class="tp-gap" data-tip="Your loss on all overnight positions if the market opens this much lower. This is for information only and has no limit.">
                <span>Overnight</span>
                <b>{x().v.gap}</b>
              </div>
              <Show when={x().r.paper}>
                {(p) => (
                  <div class="tp-gap" data-tip={`The paper account started with ${rupees(p().capital)}. Cash is that amount plus booked P&L, minus MTF interest. Equity also includes open P&L.`}>
                    <span>Paper account</span>
                    <b>{paperCashText(p())}</b>
                  </div>
                )}
              </Show>
            </div>
            <RegimeSize riskRs={valueOf(settings()) ? (valueOf(settings())!.capital * valueOf(settings())!.riskPct) / 100 : null} />
          </>
        )}
      </Show>
    </section>
  );
}

// ---------------------------------------------------------------- shortlist

function Shortlist(props: { items: PlanItem[] | null; date: string; days: string[]; now: number; onPick(day: string): void; onOpen(m: string): void }) {
  const items = () => props.items ?? [];
  /** Today's list is the one the rules trade; the next session's waits for its day. */
  const live = () => props.date === istDate(props.now);
  const [pasting, setPasting] = createSignal(false);
  const [text, setText] = createSignal('');
  const [unmatched, setUnmatched] = createSignal<string[]>([]);
  const [error, setError] = createSignal<string | null>(null);
  const [saving, setSaving] = createSignal(false);

  const save = async (next: PlanEntry[], date = props.date) => {
    setSaving(true);
    setError(null);
    const got = await savePlan(date, next);
    setSaving(false);
    if (!got.ok) setError(got.trouble.text);
    return got.ok;
  };
  const paste = async (replace: boolean) => {
    const date = props.date;
    const find = nseFinder(await nseStocks());
    const got = parseShortlist(text(), find);
    setUnmatched(got.unmatched);
    if (!got.markets.length) return setError(got.unmatched.length ? 'None of these names matched an NSE stock.' : 'Paste some symbols first.');
    // Added to the list as the server has it now, not to one still loading here.
    const kept = await api.plan(date);
    if (!kept.ok) return setError(kept.trouble.text);
    const next = mergePlan(kept.value.items, got.markets, replace);
    if (await save(next, date)) {
      setText('');
      // Already there and benched: pasting it again does not bring it back.
      const still = next.filter((i) => i.benched && got.markets.includes(i.market)).length;
      setSaid(still ? `${still} of these ${still === 1 ? 'is' : 'are'} on the bench already and stay${still === 1 ? 's' : ''} there.` : null);
      if (!got.unmatched.length) setPasting(false);
    }
  };
  const change = (market: string, patch: Partial<Omit<PlanEntry, 'market'>>) => void save(items().map((i) => ({ ...planEntry(i), ...(i.market === market ? patch : {}) })));
  const remove = (market: string) => void save(items().filter((i) => i.market !== market).map(planEntry));

  // The list ranked against itself: asked again when its day or its names change, and now and then for a close that has come in.
  const [ranked, setRanked] = createSignal<Strength | null>(null);
  const [sort, setSort] = createSignal<StrengthSort>('list');
  const [count, setCount] = createSignal('30');
  const [said, setSaid] = createSignal<string | null>(null);
  let asked = 0;
  const askStrength = async () => {
    const date = props.date;
    const n = ++asked;
    if (!items().length) return setRanked(null);
    const got = await loadStrength(date);
    if (n === asked && props.date === date && got.ok) setRanked(got.value);
  };
  const names = createMemo(() => `${props.date}|${items().map((i) => i.market).join()}`);
  createEffect(on(names, () => void askStrength()));
  createEffect(on(() => props.date, () => (setRanked(null), setSaid(null)), { defer: true }));
  onCleanup(everyVisible(() => void askStrength(), 5 * 60_000));
  const strength = () => (ranked()?.date === props.date ? ranked() : null);
  const rowOf = createMemo(() => new Map(strength()?.rows.map((r) => [r.market, r])));
  const shown = createMemo(() => sorted(items(), strength(), sort()));
  const trading = createMemo(() => shown().filter((i) => !i.benched));
  const benched = createMemo(() => shown().filter((i) => i.benched));

  /** On his click only: the list and its ranks as the server has them now, then the rest benched. */
  const keep = async () => {
    const n = keepNumber(count());
    if (n === null) return setError('Keep how many? A whole number from 1 to 200.');
    const date = props.date;
    setSaving(true);
    setError(null);
    setSaid(null);
    const [kept, got] = [await api.plan(date), await loadStrength(date)];
    setSaving(false);
    if (!kept.ok) return setError(kept.trouble.text);
    if (!got.ok) return setError(got.trouble.text);
    if (!got.value.ranked) return setError('None of these stocks could be ranked: the server has too few daily closes for them. Nothing was benched.');
    const next = keepStrongest(kept.value.items.map(planEntry), got.value, n);
    if (!(await save(next, date)) || props.date !== date) return;
    asked++;
    setRanked(got.value);
    setSaid(keptText(next, got.value));
  };
  const bringAll = async () => {
    const date = props.date;
    const kept = await api.plan(date);
    if (!kept.ok) return setError(kept.trouble.text);
    if (await save(keepAll(kept.value.items.map(planEntry)), date)) setSaid(null);
  };

  // An empty day offers the last list there was, with its modes and products.
  const [last, setLast] = createSignal<{ of: string; date: string; items: PlanItem[] } | null>(null);
  createEffect(() => {
    const date = props.date;
    if (props.items?.length !== 0 || last()?.of === date) return;
    void (async () => {
      for (const day of daysBefore(date)) {
        const got = await api.plan(day);
        if (!got.ok || props.date !== date) return;
        if (got.value.items.length) return setLast({ of: date, date: day, items: got.value.items });
      }
      setLast({ of: date, date, items: [] });
    })();
  });
  const earlier = () => (last()?.of === props.date && last()!.items.length ? last() : null);
  /** The earlier list as it is now: it may have been changed since it was offered. */
  const reuse = async (day: string) => {
    const date = props.date;
    const got = await api.plan(day);
    if (!got.ok) return setError(got.trouble.text);
    // All of it: that day's bench was for that day's strength.
    await save(keepAll(got.value.items.map(planEntry)), date);
  };

  /** A stock of the list, trading or on the bench. */
  const row = (i: () => PlanItem) => (
    <div class="tp-row" classList={{ [`tp-st-${i().state.status}`]: true, 'tp-benched': i().benched }}>
      <button class="tp-sym" onClick={() => props.onOpen(i().market)} data-tip="Open this stock on the chart">
        {i().symbol}
      </button>
      <Show when={rowOf().get(i().market)} fallback={<span class="num r">–</span>}>
        {(r) => (
          <span class="num r tp-str" tabIndex={0} data-tip={strengthTip(r(), strength()!)}>
            <Show when={r().stretched}>
              <i class="tp-far" aria-label="Stretched">▲</i>
            </Show>
            {r().score === null ? '–' : r().score!.toFixed(0)}
          </span>
        )}
      </Show>
      <span>
        <span class="tp-mtf" classList={{ on: i().mtf.eligible }} data-tip={i().mtf.eligible ? `On the MTF list${i().mtf.leverage ? ` (${i().mtf.leverage}×)` : ''}, so it can be carried overnight` : 'Not on the MTF list, so it can only be traded intraday'}>
          {i().mtf.eligible ? '✓' : '✗'}
        </span>
      </span>
      <select disabled={saving()} value={i().mode} onChange={(e) => change(i().market, { mode: e.currentTarget.value as ItemMode })} aria-label={`Mode for ${i().symbol}`}>
        <option value="inherit">Day’s mode</option>
        <option value="confirm">Confirm</option>
        <option value="auto">Auto</option>
        <option value="off">Off</option>
      </select>
      <select disabled={saving()} value={i().product} onChange={(e) => change(i().market, { product: e.currentTarget.value as ItemProduct })} aria-label={`Product for ${i().symbol}`}>
        <option value="auto">Auto</option>
        <option value="mis">MIS only</option>
        <option value="swing">Swing</option>
      </select>
      <span class="num r">{price(i().state.pdh)}</span>
      <span class="num r">{price(i().state.ltp)}</span>
      <span class="num r" classList={{ bull: (i().state.distPct ?? -1) >= 0 }}>
        {pct(i().state.distPct, 1)}
      </span>
      <span class="num r" classList={{ 'tp-rvol-hi': (i().state.rvol ?? 0) >= 2 }}>
        {i().state.rvol === null ? '–' : `${i().state.rvol!.toFixed(1)}×`}
      </span>
      <Show when={live() && !(i().benched && i().state.status !== 'in-trade')} fallback={<span class="tp-status dim">{i().benched ? 'on the bench' : 'planned'}</span>}>
      <span class="tp-status" data-tip={statusText(i().state)}>
        <i class={`tp-chip tp-${i().state.status}`}>{i().state.status.replace('-', ' ')}</i>
        <span class="tp-why">{statusText(i().state).split(' · ').slice(1).join(' · ')}</span>
      </span>
      </Show>
      <span class="num r">{i().state.entries}</span>
      <button class="tp-btn tp-bench" aria-label={`${i().benched ? 'Bring back' : 'Bench'} ${i().symbol}`} disabled={saving()} data-tip={i().benched ? 'Take it off the bench. The rules can enter it again, using its earlier mode.' : 'Stop new entries in this stock. Any waiting ticket is withdrawn and unfilled entries placed by the rules are cancelled. An open position carries on as normal.'} onClick={() => change(i().market, { benched: !i().benched })}>
        {i().benched ? 'Back' : 'Bench'}
      </button>
      <button class="tp-x" aria-label={`Remove ${i().symbol}`} data-tip="Remove this stock from the list" disabled={saving()} onClick={() => remove(i().market)}>
        ✕
      </button>
    </div>
  );

  return (
    <section class="tp-sec">
      <header class="tp-sec-head">
        <h3>
          Shortlist{' '}
          <i class="dim">
            {props.items?.length ?? '…'}
            <Show when={benched().length}>{` · ${trading().length} trading · ${benched().length} on the bench`}</Show>
          </i>
        </h3>
        <div class="tp-modes" role="radiogroup" aria-label="Day this shortlist is for">
          <For each={props.days}>
            {(d) => (
              <button role="radio" aria-checked={props.date === d} classList={{ on: props.date === d }} disabled={saving()} data-tip={d === istDate(props.now) ? 'The list the rules trade from today' : 'The list for the next trading day. It takes effect when that day starts.'} onClick={() => props.onPick(d)}>
                {dayLabel(d, props.now)}
              </button>
            )}
          </For>
        </div>
        <span class="spacer" />
        <button class="tp-btn" classList={{ on: pasting() }} onClick={() => setPasting(!pasting())}>
          Paste shortlist
        </button>
      </header>
      <Show when={pasting()}>
        <div class="tp-paste">
          <textarea class="tp-text" rows={3} placeholder={'RELIANCE, M&M, BAJAJ-AUTO\nor one per line, NSE:TCS works too'} value={text()} onInput={(e) => setText(e.currentTarget.value)} />
          <div class="tp-paste-actions">
            <button class="tp-btn tp-primary" disabled={saving()} onClick={() => void paste(false)} data-tip={`Add these stocks to the list for ${dayLabel(props.date, props.now)}`}>
              {saving() ? 'Saving…' : 'Add'}
            </button>
            <button class="tp-btn" disabled={saving()} onClick={() => void paste(true)} data-tip={`Replace the whole list for ${dayLabel(props.date, props.now)} with these stocks`}>
              Replace list
            </button>
            <Show when={unmatched().length}>
              <span class="tp-warn">Not matched: {unmatched().join(', ')}</span>
            </Show>
          </div>
        </div>
      </Show>
      <Show when={error()}>{(e) => <div class="tp-notice">{e()}</div>}</Show>
      <Show when={!live() && items().length}>
        <p class="dim tp-pad">Saved for {dayLabel(props.date, props.now)}. Prices, PDH and RVol fill in on that day.</p>
      </Show>
      <Show when={items().length > 1}>
        <form
          class="tp-keep"
          onSubmit={(e) => {
            e.preventDefault();
            void keep();
          }}
        >
          <span class="tp-modes" role="group" aria-label="How many to keep">
            <For each={['30', '40']}>
              {(n) => (
                <button type="button" aria-pressed={count() === n} classList={{ on: count() === n }} onClick={() => setCount(n)}>
                  {n}
                </button>
              )}
            </For>
          </span>
          <input class="box tp-keep-n" inputmode="numeric" aria-label="Stocks to keep" value={count()} onInput={(e) => setCount(e.currentTarget.value)} />
          <button class="tp-btn" type="submit" disabled={saving()} data-tip="Rank this list by strength and bench all but the strongest. Benched stocks get no new entries, waiting tickets are withdrawn and unfilled entries placed by the rules are cancelled. Open positions and their stops carry on as normal.">
            Keep strongest {keepNumber(count()) ?? '…'}
          </button>
          <Show when={benched().length}>
            <button class="tp-btn" type="button" disabled={saving()} data-tip="Take every stock off the bench. Each keeps its earlier mode and product." onClick={() => void bringAll()}>
              Keep all
            </button>
          </Show>
          <Show when={strength()?.asOf}>
            {(d) => (
              <span class="dim tp-small">
                Strength at the close of {closeDay(d())}
                {strength()!.expected && strength()!.expected! > d() ? `; ${closeDay(strength()!.expected!)}'s is not in for all of them yet` : ''}
              </span>
            )}
          </Show>
          <Show when={said()}>{(t) => <span class="tp-small tp-said" role="status">{t()}</span>}</Show>
        </form>
      </Show>
      <Show
        when={items().length}
        fallback={
          <Show when={props.items} fallback={<p class="dim tp-pad">Loading the list…</p>}>
            <p class="dim tp-pad">No stocks planned for {dayLabel(props.date, props.now)}. Paste your shortlist to start, 200 stocks at most.</p>
            <Show when={earlier()}>
              {(l) => (
                <div class="tp-pad">
                  <button class="tp-btn" disabled={saving()} data-tip="Reuse the same stocks with their earlier mode and product, with none on the bench" onClick={() => void reuse(l().date)}>
                    Use the list of {dayLabel(l().date, props.now)} ({l().items.length} stock{l().items.length === 1 ? '' : 's'})
                  </button>
                </div>
              )}
            </Show>
          </Show>
        }
      >
        <div class="tp-scroll">
          <div class="tp-table tp-list">
            <div class="tp-row tp-head">
              <span>Symbol</span>
              <span class="r">
                <button class="tp-sort" classList={{ on: sort() !== 'list' }} aria-label={`Sort by strength: ${sort() === 'list' ? 'as the list was made' : `${sort()} first`}`} data-tip="How strong each stock is against the rest of this list, from 0 to 100. It averages the share of the list it beats over 1 week, 1 month and 3 months, adjusted for volatility. ▲ marks a stock far above its 50-day average. Click to sort." onClick={() => setSort(nextSort(sort()))}>
                  Strength{sort() === 'strongest' ? '↓' : sort() === 'weakest' ? '↑' : ''}
                </button>
              </span>
              <span>MTF</span>
              <span>Mode</span>
              <span>Product</span>
              <span class="r">PDH</span>
              <span class="r">LTP</span>
              <span class="r">To PDH</span>
              <span class="r">RVol</span>
              <span>Status</span>
              <span class="r" data-tip="Number of entries in this stock today">#</span>
              <span />
              <span />
            </div>
            <Index each={trading()}>{row}</Index>
            <Show when={benched().length}>
              <div class="tp-bench-head">On the bench · {benched().length}: no new entries. Open positions and their stops go on as normal.</div>
            </Show>
            <Index each={benched()}>{row}</Index>
          </div>
        </div>
      </Show>
    </section>
  );
}

// ---------------------------------------------------------------- positions

function Positions(props: { rows: Position[]; onOpen(m: string): void; ask(a: Ask): void }) {
  const sorted = () => [...props.rows].sort((a, b) => Number(a.status === 'closed') - Number(b.status === 'closed') || b.opened - a.opened);
  const [editing, setEditing] = createSignal<string | null>(null);
  const [draft, setDraft] = createSignal('');
  const [error, setError] = createSignal<string | null>(null);

  const raise = (p: Position) => {
    const next = Number(draft());
    const problem = stopProblem(p, next);
    if (problem) return setError(problem);
    setError(null);
    setEditing(null);
    props.ask({
      title: 'Raise the stop?',
      body: (
        <p>
          Move the stop of <b>{p.symbol}</b> from {price(p.stop)} up to <b>{price(next)}</b>. A stop can only go up.
        </p>
      ),
      yes: 'Raise stop',
      run: () => api.moveStop(p.id, next),
    });
  };
  const exit = (p: Position) =>
    props.ask({
      title: `Exit ${p.symbol}?`,
      body: (
        <p>
          Sell all <b>{p.qty}</b> {p.symbol} at the market (paper). P&L now: <b>{rupees(p.pnl, 0, true)}</b>.
        </p>
      ),
      yes: 'Exit position',
      danger: true,
      run: () => api.exit(p.id, undefined),
    });

  return (
    <section class="tp-sec">
      <header class="tp-sec-head">
        <h3>
          Positions <i class="dim">{props.rows.filter((p) => p.status === 'open').length} open</i>
        </h3>
        <PaperBadge />
      </header>
      <Show when={error()}>{(e) => <div class="tp-notice">{e()}</div>}</Show>
      <Show when={props.rows.length} fallback={<p class="dim tp-pad">No paper positions today.</p>}>
        <div class="tp-scroll">
          <div class="tp-table tp-pos">
            <div class="tp-row tp-head">
              <span>Symbol</span>
              <span>Product</span>
              <span class="r">Qty</span>
              <span class="r">Entry</span>
              <span class="r">Stop</span>
              <span class="r">LTP</span>
              <span class="r">P&L</span>
              <span class="r">R</span>
              <span data-tip="Whether part of the position has been sold for profit">Part.</span>
              <span data-tip="Whether the trailing stop is active">Trail</span>
              <span class="r" data-tip="The furthest price has moved against you (MAE) and in your favour (MFE) since entry">MAE / MFE</span>
              <span />
            </div>
            <Index each={sorted()}>
              {(p) => (
                <div class="tp-row" classList={{ 'tp-closed': p().status === 'closed' }} data-tip={p().status === 'closed' && p().exitReason ? `Closed: ${p().exitReason}` : undefined}>
                  <span class="tp-sym-cell">
                    <button class="tp-sym" onClick={() => props.onOpen(p().market)}>
                      {p().symbol}
                    </button>
                    <Show when={p().regime}>
                      {(g) => (
                        <span class="tp-regime" data-tip={regimeTip(g(), p().qty)}>
                          {regimeWords(g())}
                        </span>
                      )}
                    </Show>
                  </span>
                  <span>
                    <span class="tp-badge" classList={{ mtf: p().product === 'mtf' }}>
                      {p().product === 'mtf' ? 'MTF' : 'MIS'}
                    </span>
                  </span>
                  <span class="num r">{p().qty}</span>
                  <span class="num r">{price(p().entry)}</span>
                  <span class="num r">
                    <Show
                      when={editing() === p().id}
                      fallback={
                        <button class="tp-stop" disabled={p().status === 'closed'} data-tip={p().status === 'open' ? 'Raise the stop' : undefined} onClick={() => (setDraft(p().stop.toFixed(2)), setError(null), setEditing(p().id))}>
                          {price(p().stop)}
                          <Show when={p().status === 'open'}> ✎</Show>
                        </button>
                      }
                    >
                      <span class="tp-stop-edit">
                        <input class="box" type="number" step={0.05} value={draft()} onInput={(e) => setDraft(e.currentTarget.value)} onKeyDown={(e) => (e.key === 'Enter' ? raise(p()) : e.key === 'Escape' ? setEditing(null) : undefined)} ref={(el) => queueMicrotask(() => el.select())} />
                        <button class="tp-btn" onClick={() => raise(p())}>
                          Raise
                        </button>
                      </span>
                    </Show>
                  </span>
                  <span class="num r">{price(p().ltp)}</span>
                  <span class="num r" classList={{ bull: p().pnl > 0, bear: p().pnl < 0 }}>
                    {rupees(p().pnl, 0, true)}
                  </span>
                  <span class="num r" classList={{ bull: (p().rMultiple ?? 0) > 0, bear: (p().rMultiple ?? 0) < 0 }}>
                    {rText(p().rMultiple)}
                  </span>
                  <span>{p().partialDone ? '✓' : '–'}</span>
                  <span>{p().trailing ? '✓' : '–'}</span>
                  <span class="num r tp-small">
                    {price(p().mae)} / {price(p().mfe)}
                  </span>
                  <span>
                    <Show when={p().status === 'open'} fallback={<span class="dim tp-small">{p().exitReason ?? 'closed'}</span>}>
                      <button class="tp-btn tp-exit" onClick={() => exit(p())}>
                        Exit
                      </button>
                    </Show>
                  </span>
                </div>
              )}
            </Index>
          </div>
        </div>
      </Show>
    </section>
  );
}

// ---------------------------------------------------------------- 15:00 review

function Review(props: { now: number; ask(a: Ask): void }) {
  const rows = () => valueOf(review()) ?? [];
  const byId = createMemo(() => new Map((valueOf(positions()) ?? []).map((p) => [p.id, p])));
  const canOverride = () => overrideOpen(props.now, valueOf(settings())?.squareOff);
  const decide = (id: string, symbol: string, carry: boolean) =>
    props.ask({
      title: carry ? `Carry ${symbol} overnight?` : `Square off ${symbol}?`,
      body: <p>{carry ? `${symbol} will be converted to MTF and held overnight (paper), whatever the rules said.` : `${symbol} will be closed by square-off (paper), whatever the rules said.`}</p>,
      yes: carry ? 'Carry to MTF' : 'Square off',
      danger: !carry,
      run: () => api.decide(id, carry),
    });
  return (
    <section class="tp-sec">
      <header class="tp-sec-head">
        <h3>15:00 review</h3>
        <span class="dim tp-small">Carry to MTF only if every check holds; otherwise square off by {valueOf(settings())?.squareOff ?? '15:15'}.</span>
      </header>
      <Show when={rows().length} fallback={<p class="dim tp-pad">No open positions to review yet.</p>}>
        <For each={rows()}>
          {(r) => {
            const symbol = () => byId().get(r.positionId)?.symbol ?? r.market.replace(/^index:|_NS$/g, '');
            return (
              <div class="tp-review" classList={{ carry: r.carry }}>
                <div class="tp-review-top">
                  <b class="tp-sym-text">{symbol()}</b>
                  <span class="tp-verdict" classList={{ bull: r.carry, bear: !r.carry }}>
                    {r.carry ? '✓ Carry to MTF' : '✗ Square off'}
                  </span>
                  <span class="dim tp-small">{r.decidedBy === 'owner' ? 'your choice' : 'by the rules'}</span>
                  <span class="spacer" />
                  <Show when={canOverride()} fallback={<span class="dim tp-small">Overrides closed at square-off</span>}>
                    <div class="tp-modes tp-override">
                      <button classList={{ on: r.carry }} onClick={() => !r.carry && decide(r.positionId, symbol(), true)}>
                        Carry
                      </button>
                      <button classList={{ on: !r.carry }} onClick={() => r.carry && decide(r.positionId, symbol(), false)}>
                        Square off
                      </button>
                    </div>
                  </Show>
                </div>
                <div class="tp-checks">
                  <For each={CHECKS}>
                    {(c) => (
                      <span class="tp-check" classList={{ ok: r.checks[c] === true, no: r.checks[c] === false }}>
                        {r.checks[c] === true ? '✓' : r.checks[c] === false ? '✗' : '?'} {CHECK_LABEL[c]}
                      </span>
                    )}
                  </For>
                </div>
                <Show when={r.reasons.length}>
                  <p class="tp-reasons">{r.reasons.join(' · ')}</p>
                </Show>
              </div>
            );
          }}
        </For>
      </Show>
    </section>
  );
}
