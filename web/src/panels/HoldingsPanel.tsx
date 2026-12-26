/**
 * Holdings: a broker's holdings file read into this browser (lib/holdings) and
 * looked at as a trader would: what it is worth and how it moved today, each
 * stock's trend, RS and distance from its high, a stop for each and what the
 * whole loses if every stop is hit, today's screens it turned up in, and the
 * holdings' returns beside NIFTY 50's. The holdings file never leaves the
 * browser: the server sends every stock's health, and the holdings are picked
 * from it here. The tradebook is the owner's on his server, anyone else's in
 * the browser (lib/tradebook-store); its Analytics view is panels/TradeAnalytics.
 * Or, for the server's owner, the holdings of the Dhan account (lib/account):
 * the source switch picks, Dhan by default where the account answers; Both puts
 * the two in one table, a stock a row (lib/holdings mergeHoldings).
 */
import { ask } from '../lib/ask';
import { createEffect, createMemo, createResource, createSignal, For, on, onCleanup, Show, Suspense } from 'solid-js';
import { accountState, holdingsOfAccount, holdingsSource, watchAccount } from '../lib/account';
import { Segmented } from '../components/controls';
import { analyse, flowsOf, isLong, salesOf, xirr, type Book, type Closed, type Open, type Sale } from '../lib/tradebook';
import { contextAsked, forgetTradebook, importTradebooks, isins, loadContext, loadIsins, loadTradebook, tradebookContext, tradebook as trades, tradebookFacts, tradebookImporting, tradebookKept } from '../lib/tradebook-store';
import { MarketLogo } from '../lib/exchanges';
import { Icon } from '../lib/icons';
import { asleepStop, loadStops, plannedStop, stopKey } from '../lib/my-stops';
import { TradebookUpTo } from '../components/TradebookUpTo';
import { loadHoldings, mergeHoldings, parseHoldings, positions, returnsOf, saveHoldings, STOP_RULES, summarise, type Health, type Holding, type Merged, type Position, type StopRule } from '../lib/holdings';
import { symbolOf } from '../lib/markets';
import { toast } from '../lib/toasts';
import type { HoldingsPanelState } from '../workspace/model';
import { marketOf, patchPanel, setLinkMarket, setPanelMarket, targetChart } from '../workspace/store';
import { tl, tlf } from '../lib/i18n';
import { KeyedFor } from '../components/KeyedFor';
import { MarketNote } from '../components/MarketNote';
import { useFeed } from '../lib/live-market';
import { healthFeed, screensFeed } from '../lib/market-feeds';
import { lazy } from '../lib/lazy';

/** Loaded when their view is first opened. */
const StopChecks = lazy(() => import('../components/StopChecks'));
const TradeAnalytics = lazy(() => import('./TradeAnalytics').then((m) => ({ default: m.TradeAnalytics })));

/** NIFTY 50's daily closes, for its returns beside the holdings'. */
async function niftyCloses(): Promise<number[]> {
  const res = await fetch('/api/index/candles?symbol=NIFTY_50_NSEI&interval=1d&limit=300');
  const rows = (await res.json()) as number[][] | { error?: string };
  return Array.isArray(rows) ? rows.map((r) => r[4]!) : [];
}

const inr = new Intl.NumberFormat('en-IN', { maximumFractionDigits: 0 });
// Signed as shown: Intl rounds half away from zero, so −0.5 shows as −₹1 and −0.4 as ₹0.
const rupees = (v: number) => `${v <= -0.5 ? '−' : ''}₹${inr.format(Math.abs(v))}`;
/** A change in percent, signed; a figure missing (null, undefined or not a number) shows as a dash. */
const signed = (v: number | null | undefined, digits = 1) => (v == null || !Number.isFinite(v) ? '–' : `${v > 0 ? '+' : ''}${v.toFixed(digits)}%`);
/** A figure to `digits` places, a dash where there is none. */
const fixed = (v: number | null | undefined, digits: number) => (v == null || !Number.isFinite(v) ? '–' : v.toFixed(digits));
const TREND: Record<Position['trend'], [string, string]> = {
  strong: ['Strong', 'Passes Minervini’s trend template'],
  up: ['Uptrend', 'Above a rising 200-day average'],
  flat: ['Flat', 'Above its 200-day average, which is not rising'],
  weak: ['Weak', 'Below its 200-day average'],
  unknown: ['–', 'Not enough price history to judge the trend'],
};

type SortKey = 'weight' | 'pnlPct' | 'day' | 'rs' | 'offHigh' | 'risk';

export function HoldingsPanel(props: { panel: HoldingsPanelState }) {
  const [csv, setCsv] = createSignal<Holding[]>(loadHoldings());
  // The Dhan account, asked while the panel may show it: a CSV chosen asks nothing.
  const [askDhan, setAskDhan] = createSignal(props.panel.source !== 'csv');
  let stopDhan: (() => void) | null = askDhan() ? watchAccount() : null;
  onCleanup(() => stopDhan?.());
  const dhan = () => {
    const s = accountState();
    return s.kind === 'ok' ? s.account : s.kind === 'error' ? (s.account ?? null) : null;
  };
  const source = () => holdingsSource(props.panel.source, dhan() !== null);
  const dhanList = createMemo(() => holdingsOfAccount(dhan()?.holdings ?? []));
  const both = createMemo(() => mergeHoldings(dhanList(), csv()));
  const list = (): Holding[] => (source() === 'dhan' ? dhanList() : source() === 'both' ? both() : csv());
  const setList = (l: Holding[]) => setCsv(l);
  const pickSource = (s: 'dhan' | 'csv' | 'both') => {
    patchPanel(props.panel.id, { source: s });
    if (s !== 'csv' && !askDhan()) {
      setAskDhan(true);
      stopDhan = watchAccount();
    }
  };
  const dhanTrouble = () => {
    const s = accountState();
    return s.kind === 'error' ? s.trouble.text : s.kind === 'loading' ? 'Loading your Dhan account…' : null;
  };
  /** In Both, what is missing from the table: a source not there. */
  const bothNotice = () => [...(dhan() ? [] : [accountState().kind === 'loading' ? tl('Dhan loading…') : tl('Dhan not connected')]), ...(csv().length ? [] : [tl('Zerodha CSV not imported')])].join(' · ');
  /** Merged rows opened to show each broker's part, by market. */
  const [opened, setOpened] = createSignal<ReadonlySet<string>>(new Set());
  const toggle = (market: string) =>
    setOpened((o) => {
      const n = new Set(o);
      if (!n.delete(market)) n.add(market);
      return n;
    });
  const BROKER = { dhan: ['D', 'Dhan'], zerodha: ['Z', 'Zerodha'] } as const;
  const legsOf = (h: Holding) => (source() === 'both' ? ((h as Merged).legs ?? []) : []);
  const legTip = (h: Holding) => `${h.qty} at ₹${fixed(h.avg, 2)}`;
  const [tick, setTick] = createSignal(0);
  const health = useFeed(() => healthFeed('nse'));
  // Before every memo that reads it: one runs as it is made, the tradebook being in already once a chart has read it.
  const healthMap = () => health.value() ?? new Map<string, Health>();
  const [nifty] = createResource(tick, () => niftyCloses().catch(() => []));
  const screens = useFeed(() => screensFeed('nse'));
  /** Today's screens each stock turned up in, by its market; none before the screens are read. */
  const hits = createMemo(() => {
    const out = new Map<string, string[]>();
    for (const s of screens.value()?.screens ?? []) for (const h of s.hits) out.set(h.market, [...(out.get(h.market) ?? []), s.name]);
    return out;
  });
  const [sort, setSort] = createSignal<SortKey>('weight');
  void loadTradebook();
  // The stops planned on the charts, by each stock's ISIN.
  void loadStops();
  void loadIsins();
  const book = createMemo<Book | null>(() => (trades().length ? analyse(trades(), tradebookContext()) : null));
  createEffect(on(tradebookKept, () => void loadContext()));
  /** What is still open from the tradebook, by symbol as the holdings name it. */
  const openBy = createMemo(() => new Map([...(book()?.open.values() ?? [])].map((o) => [o.symbol, o])));
  const today = new Date().toISOString().slice(0, 10);
  const totalXirr = createMemo(() => {
    const b = book();
    if (!b) return null;
    return xirr(flowsOf(b, (symbol) => healthMap().get(`index:${symbol.replace(/[^A-Z0-9]/g, '_')}_NS`)?.close ?? null, today));
  });
  const [fy, setFy] = createSignal<string | null>(null);
  let file!: HTMLInputElement;
  let tradeFiles!: HTMLInputElement;

  const rows = createMemo(() => {
    const out = positions(list(), healthMap(), props.panel.stop, (market) => plannedStop(stopKey(market, isins()))?.now ?? null);
    const key = sort();
    const val = (r: Position): number => {
      if (key === 'day') return r.health?.change ?? -1e9;
      if (key === 'rs') return r.health?.rs ?? -1;
      if (key === 'offHigh') return r.offHigh ?? -1e9;
      return r[key];
    };
    return out.sort((a, b) => val(b) - val(a));
  });
  const [picked, setPicked] = createSignal<ReadonlySet<string> | null>(null);
  const shown = () => (picked() ? rows().filter((r) => picked()!.has(r.market)) : rows());
  const ownStop = (r: Position) => (r.planned ? plannedStop(stopKey(r.market, isins())) : null);
  /** Which stop a row shows: his own, how that stands, or none of his. */
  const stopWord = (r: Position) => {
    const t = ownStop(r)?.trail;
    if (asleepStop(stopKey(r.market, isins()))) return tl('asleep');
    return t?.odd ? tl('on hold') : t?.late ? tl('late') : t ? tl('trail') : r.planned ? tl('mine') : '';
  };
  const sum = createMemo(() => summarise(rows()));
  /** The holdings' worth by sector, in percent, largest first; unknown last. */
  const bySector = createMemo(() => {
    const out = new Map<string, number>();
    for (const r of rows()) if (r.weight > 0) out.set(r.health?.sector ?? 'Unclassified', (out.get(r.health?.sector ?? 'Unclassified') ?? 0) + r.weight);
    return [...out].sort((a, b) => (a[0] === 'Unclassified' ? 1 : b[0] === 'Unclassified' ? -1 : b[1] - a[1]));
  });
  const bench = createMemo(() => returnsOf(nifty.error ? [] : (nifty() ?? [])));

  const importFile = async (f: File | undefined) => {
    if (!f) return;
    try {
      const got = parseHoldings(await f.text());
      if (got.length === 0) throw new Error('no holdings in the file');
      saveHoldings(got);
      setList(got);
      if (source() === 'dhan') patchPanel(props.panel.id, { source: 'csv' });
      toast({ tone: 'info', title: `${got.length} holdings read`, body: 'Kept in this browser only.' }, 4_000);
    } catch (e) {
      toast({ tone: 'warn', title: 'Holdings not read', body: e instanceof Error ? e.message : String(e) });
    }
    file.value = '';
  };
  const importTrades = async (files: FileList | null) => {
    const list = [...(files ?? [])];
    if (!list.length) return;
    const results = await importTradebooks(list);
    for (const r of results) toast({ tone: r.ok ? 'info' : 'warn', title: r.ok ? `Tradebook read: ${r.name}` : `Not read: ${r.name}`, body: r.text }, r.ok ? 8_000 : undefined);
    tradeFiles.value = '';
  };
  const clearTrades = async () => {
    if (!(await ask(`Forget all ${tradebookFacts().trades.toLocaleString('en-IN')} trades of your tradebook? You would have to import every file again.`, tl('Forget them'), true))) return;
    const wrong = await forgetTradebook();
    if (wrong) toast({ tone: 'warn', title: 'Tradebook not forgotten', body: wrong });
  };
  /** Of a holding's open lots in the tradebook: when the oldest was bought, and how much is long-term now. */
  const heldOf = (h: Holding): { since: string; long: number; qty: number; next: string | null } | null => {
    // The tradebook is Zerodha's: in Both, the stock as the Zerodha file names it.
    const instrument = legsOf(h).find((l) => l.broker === 'zerodha')?.holding.instrument ?? h.instrument;
    const o: Open | undefined = openBy().get(instrument.replace(/-(SM|ST|BE|BZ|EQ)$/, ''));
    if (!o?.lots.length) return null;
    const long = o.lots.filter((l) => isLong(l.date, today)).reduce((a, l) => a + l.qty, 0);
    const pending = o.lots.find((l) => !isLong(l.date, today));
    const next = pending ? `${Number(pending.date.slice(0, 4)) + 1}${pending.date.slice(4)}` : null;
    return { since: o.lots[0]!.date, long, qty: o.qty, next };
  };
  const clear = async () => {
    if (!(await ask(source() === 'both' ? 'Forget the Zerodha CSV holdings kept in this browser? Dhan’s stay.' : 'Forget the holdings kept in this browser?', tl('Forget them'), true))) return;
    saveHoldings([]);
    setList([]);
  };
  const open = (market: string) => {
    if (props.panel.link) return setLinkMarket(props.panel.link, market);
    const chart = targetChart();
    if (chart) setPanelMarket(chart.id, market);
  };
  const head = (key: SortKey | null, label: string, tip: string) =>
    key ? (
      <button class="sc-sort" classList={{ on: sort() === key }} data-tip={tip} onClick={() => setSort(key)}>
        {label}
      </button>
    ) : (
      <span data-tip={tip}>{label}</span>
    );

  return (
    <div class="panelcol hd">
      <input ref={file} type="file" accept=".csv,text/csv" hidden onChange={(e) => void importFile(e.currentTarget.files?.[0])} />
      <input ref={tradeFiles} type="file" accept=".csv,text/csv" multiple hidden onChange={(e) => void importTrades(e.currentTarget.files)} />
      <div class="toolbar">
        <Segmented
          items={[
            { id: 'dhan' as const, label: tl('Dhan (live)'), tip: 'Show holdings from the Dhan account connected to this server (owner only)' },
            { id: 'csv' as const, label: tl('Zerodha CSV'), tip: 'Show holdings from the Zerodha Console file you imported, saved only in this browser' },
            { id: 'both' as const, label: tl('Both'), tip: 'Show Dhan and Zerodha holdings in one table. A stock held at both shows as one row, with quantities added and the average cost weighted by quantity.' },
          ]}
          value={source()}
          onChange={pickSource}
        />
        <button class="tb" style={{ display: source() === 'dhan' ? 'none' : undefined }} data-tip="Import a CSV from Zerodha Console → Portfolio → Holdings → Download. Any CSV with Instrument, Qty. and Avg. cost columns also works." onClick={() => file.click()}>
          <Icon name="folder" size={13} />
          <span>{source() === 'both' ? (csv().length ? tl('Import Zerodha CSV again') : tl('Import Zerodha CSV')) : csv().length ? tl('Import again') : tl('Import holdings CSV')}</span>
        </button>
        <button class="tb" data-tip="Import the CSVs from Zerodha Console → Reports → Tradebook → Equity, one per financial year. You can select them all at once and import again at any time. Each trade is counted once, and importing never removes any." disabled={tradebookImporting()} onClick={() => tradeFiles.click()}>
          <Icon name="folder" size={13} />
          <span>{trades().length ? tl('Add tradebook') : tl('Import tradebook')}</span>
        </button>
        <Segmented
          items={[
            { id: 'holdings', label: tl('Holdings'), tip: 'See each holding’s health, risk and returns' },
            { id: 'gains', label: tl('Realised'), tip: 'See realised gains by financial year, split into intraday, short-term and long-term' },
            { id: 'analytics', label: tl('Analytics'), tip: 'See how your closed trades did: win rate, average gain and loss, and which setups they came from' },
            { id: 'reconcile', label: tl('Reconcile'), tip: 'Compare your holdings file with the open positions in your tradebook' },
          ]}
          value={props.panel.view}
          onChange={(view) => patchPanel(props.panel.id, { view })}
        />
        <select class="sc-pick hd-stop" value={props.panel.stop} onChange={(e) => patchPanel(props.panel.id, { stop: e.currentTarget.value as StopRule })} aria-label={tl('Stop rule')} data-tip="Choose how the stop is set for each holding">
          <For each={STOP_RULES}>{(r) => <option value={r.id}>{`${tl('Stop')}: ${r.label}`}</option>}</For>
        </select>
        <span class="spacer" />
        <Show when={props.panel.view === 'holdings' && rows().length}>
          <MarketNote feed={health} tip="Prices, daily change and RS for these stocks." />
        </Show>
        <Show when={source() !== 'dhan'} fallback={<span class="sc-asof" data-tip="From your Dhan account through this server. It refreshes automatically.">{tl('From Dhan')}</span>}>
          <span class="sc-asof" data-tip={source() === 'both' ? 'Dhan data comes through this server. Your Zerodha file stays in this browser and is never sent to the server.' : 'Your holdings file stays in this browser and is never sent to the server'}>
            {source() === 'both' ? tl('Dhan + Zerodha CSV') : tl('In this browser only')}
          </span>
        </Show>
        <button class="iconbtn" data-tip="Refresh these figures" aria-label={tl('Refresh')} onClick={() => (health.refresh(), screens.refresh(), setTick((n) => n + 1))}>
          <Icon name="reset" size={13} />
        </button>
        <Show when={source() !== 'dhan' && csv().length && props.panel.view === 'holdings'}>
          <button class="iconbtn" data-tip={source() === 'both' ? 'Remove the imported Zerodha holdings from this browser' : 'Remove these holdings from this browser'} aria-label={source() === 'both' ? tl('Forget the Zerodha CSV holdings') : tl('Forget these holdings')} onClick={clear}>
            <Icon name="trash" size={13} />
          </button>
        </Show>
        <Show when={trades().length && props.panel.view !== 'holdings'}>
          <button class="iconbtn" data-tip="Delete your imported tradebook" aria-label={tl('Forget the tradebook')} onClick={() => void clearTrades()}>
            <Icon name="trash" size={13} />
          </button>
        </Show>
      </div>
      <Show when={tradebookKept().trouble}>
        <div class="empty warn" role="alert">{tradebookKept().trouble}</div>
      </Show>
      <Show when={props.panel.view === 'gains'}>
        <Gains book={book()} fy={fy()} onFy={setFy} open={open} onAdd={() => tradeFiles.click()} />
      </Show>
      <Show when={props.panel.view === 'analytics'}>
        <Suspense fallback={<div class="empty">{tl('Loading…')}</div>}>
          <TradeAnalytics open={open} active={marketOf(props.panel)} onAdd={() => tradeFiles.click()} />
        </Suspense>
      </Show>
      <Show when={props.panel.view === 'reconcile'}>
        {/* The tradebook is Zerodha's: in Both, it is set against the Zerodha file alone, not Dhan's holdings. */}
        <Reconcile book={book()} holdings={source() === 'both' ? csv() : list()} note={source() === 'both' ? tl('Both: the Zerodha CSV only, as the tradebook is Zerodha’s.') : ''} />
      </Show>
      <Show
        when={props.panel.view === 'holdings' && list().length}
        fallback={
          <div class="empty hd-empty" style={{ display: props.panel.view === 'holdings' ? undefined : 'none' }}>
            <Show when={source() !== 'csv'}>
              <p>{dhanTrouble() ?? tl('No holdings in your Dhan account.')}</p>
              <p class="dim">{tl('Or use a holdings file instead:')}</p>
            </Show>
            <p>{tl('Import your holdings to see their health, risk and returns against NIFTY.')}</p>
            <p>
              <button class="tb on" onClick={() => (source() === 'dhan' && pickSource('csv'), file.click())}>
                {tl('Import holdings CSV')}
              </button>
            </p>
            <p class="dim">{tl('In Zerodha: Console → Portfolio → Holdings → Download, as CSV. The file stays in this browser.')}</p>
          </div>
        }
      >
        <Show when={source() === 'both' && bothNotice()}>
          <div class="hold-brk-note" data-tip={dhan() ? undefined : (dhanTrouble() ?? undefined)}>{bothNotice()}</div>
        </Show>
        <Show when={health.failed()}>
          <div class="empty warn">{tl('Stock health not loaded:')} {health.failed()}</div>
        </Show>
        <div class="hd-sum">
          <div>
            <span>{tl('Invested')}</span>
            <b class="num">{rupees(sum().invested)}</b>
          </div>
          <div>
            <span>{tl('Value')}</span>
            <b class="num">{rupees(sum().value)}</b>
          </div>
          <div>
            <span>{tl('P&L')}</span>
            <b class="num" classList={{ bull: sum().pnl > 0, bear: sum().pnl < 0 }}>
              {rupees(sum().pnl)} <i>{signed(sum().pnlPct)}</i>
            </b>
          </div>
          <div>
            <span>{tl('Today')}</span>
            <b class="num" classList={{ bull: sum().day > 0, bear: sum().day < 0 }}>
              {rupees(sum().day)}
            </b>
          </div>
          <div data-tip="How much you would lose from today’s prices if every stop is hit">
            <span>{tl('Risk to stops')}</span>
            <b class="num bear">{rupees(sum().risk)}</b>
          </div>
          <div data-tip="Your total profit or loss against cost if every stop is hit. A stop above today’s price is counted at today’s price.">
            <span>{tl('P&L at stops')}</span>
            <b class="num" classList={{ bull: sum().atStops > 0, bear: sum().atStops < 0 }}>{rupees(sum().atStops)}</b>
          </div>
          <Show when={totalXirr() !== null}>
            <div data-tip="Your annual return (XIRR) from the tradebook. It includes matched buys and sales, intraday gains and open positions at today’s price. Sales with no known cost and all charges are left out.">
              <span>{tl('XIRR, all trades')}</span>
              <b class="num" classList={{ bull: totalXirr()! > 0, bear: totalXirr()! < 0 }}>{signed(totalXirr())}</b>
            </div>
          </Show>
        </div>
        <div class="hd-bench" data-tip="How your current holdings, weighted by value, moved against NIFTY 50. This uses price returns over each period, not your gain since buying.">
          <span class="dim">{tl('Holdings vs NIFTY 50')}</span>
          <For each={['1M', '3M', '6M', '1Y'] as const}>
            {(span) => {
              const mine = () => sum().returns[span];
              const theirs = () => bench()[span];
              const ahead = () => (mine() !== null && theirs() !== null ? mine()! - theirs()! : null);
              return (
                <span class="hd-span">
                  <b>{span}</b> <span class="num" classList={{ bull: (mine() ?? 0) > 0, bear: (mine() ?? 0) < 0 }}>{signed(mine())}</span>
                  <span class="dim"> / </span>
                  <span class="num dim">{signed(theirs())}</span>
                  <Show when={ahead() !== null}>
                    <span class="num" classList={{ bull: ahead()! > 0, bear: ahead()! < 0 }}> ({signed(ahead())})</span>
                  </Show>
                </span>
              );
            }}
          </For>
        </div>
        <div class="hd-alloc" aria-hidden="true">
          <For each={rows().filter((r) => r.weight > 0)}>
            {(r, i) => <span style={{ width: `${r.weight}%`, background: `hsl(${(i() * 47) % 360} 55% 52%)` }} data-tip={`${symbolOf(r.market)} · ${fixed(r.weight, 1)}% of your holdings`} />}
          </For>
        </div>
        <Show when={bySector().length}>
          <div class="hd-sectors" data-tip="The current value of your holdings by sector, largest first">
            <For each={bySector()}>
              {([sector, weight]) => (
                <span class="hd-sector">
                  {sector} <b class="num">{fixed(weight, 0)}%</b>
                </span>
              )}
            </For>
          </div>
        </Show>
        <Suspense>
          <StopChecks rows={rows()} cash={source() === 'csv' ? null : (dhan()?.funds?.available ?? null)} mtf={source() !== 'csv' && (dhan()?.holdings ?? []).some((h) => h.mtfQty > 0)} onPick={setPicked} />
        </Suspense>
        <div class="sc-list">
          <div class="hd-head">
            <span>{tl('Stock')}</span>
            {head('weight', tl('Weight'), 'This stock’s share of the total value of your holdings')}
            {head('pnlPct', tl('P&L%'), 'Against your average cost')}
            {head('day', tl('Day'), 'The last day’s change')}
            {head(null, tl('Trend'), 'Strong passes the trend template. Uptrend is above a rising 200-day average. Weak is below the 200-day average.')}
            {head('rs', 'RS', 'Relative strength against liquid NSE stocks, from 1 (weakest) to 99 (strongest)')}
            {head('offHigh', tl('Off high'), 'From the 52-week high')}
            {head(null, tl('Long-term'), 'Shares held for more than 12 months, out of those still open in your tradebook. If none, the date the next lot turns long-term.')}
            {head(null, tl('Stop'), 'Your own stop from the stock’s chart is marked “mine”, or “trail” if it follows the highest close. Other stocks use the rule selected above.')}
            {head(null, tl('To stop'), 'How far today’s price is from the stop. Above 0% means price is already below the stop.')}
            {head('risk', tl('Risk'), 'How much you would lose from today’s price if the stop is hit')}
            <span class="sc-note-h">{tl('Today’s screens')}</span>
          </div>
          <KeyedFor each={shown()} by={(r) => r.market}>
            {(r) => (
              <>
              <div class="hd-row" classList={{ active: marketOf(props.panel) === r().market, flagged: r().flags.length > 0 }} onClick={() => open(r().market)} data-tip={[`${r().holding.instrument}: ${r().holding.qty} at ₹${fixed(r().holding.avg, 2)}${r().health ? `, now ₹${fixed(r().health!.close, 2)}` : ''}`, ...(r().health?.sector ? [`${r().health!.sector}${r().health!.industry ? ` · ${r().health!.industry}` : ''}${r().health!.themes?.length ? ` · ${r().health!.themes!.join(', ')}` : ''}`] : []), ...(r().health?.delivery != null ? [`delivery ${fixed(r().health!.delivery, 0)}% (20-day average ${fixed(r().health!.delivery_avg, 0)}%)`] : []), ...r().flags].join(' · ')}>
                <span class="sym">
                  <Show when={legsOf(r().holding).length > 1}>
                    <button class="hold-brk-tog" aria-expanded={opened().has(r().market)} aria-label={tl('Each broker’s part')} data-tip="How much each broker holds" onClick={(e) => (e.stopPropagation(), toggle(r().market))}>
                      {opened().has(r().market) ? '▾' : '▸'}
                    </button>
                  </Show>
                  <MarketLogo market={r().market} size={13} />
                  <span class="name">{symbolOf(r().market)}</span>
                  <For each={(['dhan', 'zerodha'] as const).filter((b) => legsOf(r().holding).some((l) => l.broker === b))}>
                    {(b) => (
                      <i class={`hold-brk-b ${b}`} data-tip={`${BROKER[b][1]}: ${legsOf(r().holding).filter((l) => l.broker === b).map((l) => legTip(l.holding)).join(' + ')}`}>
                        {BROKER[b][0]}
                      </i>
                    )}
                  </For>
                  <Show when={r().flags.length}>
                    <i class="hd-flag">!</i>
                  </Show>
                </span>
                <span class="num r">{fixed(r().weight, 1)}%</span>
                <span class="num r" classList={{ bull: r().pnlPct > 0, bear: r().pnlPct < 0 }}>{r().health ? signed(r().pnlPct) : '–'}</span>
                <span class="num r" classList={{ bull: (r().health?.change ?? 0) > 0, bear: (r().health?.change ?? 0) < 0 }}>{r().health ? signed(r().health!.change, 2) : '–'}</span>
                <span class={`hd-trend ${r().trend}`} data-tip={TREND[r().trend][1]}>{TREND[r().trend][0]}</span>
                <span class="num r" classList={{ bull: (r().health?.rs ?? 0) >= 80, bear: r().health?.rs !== null && r().health?.rs !== undefined && r().health!.rs! < 30 }}>{r().health?.rs ?? '–'}</span>
                <span class="num r">{signed(r().offHigh, 0)}</span>
                <span class="num r hd-lt" data-tip={heldOf(r().holding) ? `Held since ${heldOf(r().holding)!.since}, from your tradebook${heldOf(r().holding)!.next ? `. The next shares turn long-term on ${DATE(heldOf(r().holding)!.next!)}.` : ''}` : 'This holding is not in your tradebook'}>
                  {(() => {
                    const h = heldOf(r().holding);
                    if (!h) return '–';
                    if (h.long >= h.qty) return tl('all');
                    return h.long > 0 ? `${h.long}/${h.qty}` : h.next ? DATE(h.next) : '–';
                  })()}
                </span>
                <span class="num r" classList={{ bear: !!r().health && r().stop !== null && r().health!.close < r().stop!, 'hd-own': stopWord(r()) !== '' }} data-tip={asleepStop(stopKey(r().market, isins())) ? 'Your trailing stop is asleep because you sold the shares it covered. The rule’s stop is shown until you set yours again.' : ownStop(r())?.trail?.odd ? `This stop is on hold because the price was adjusted or moved unusually (${ownStop(r())!.trail!.odd!.words}). Check it on the stock’s chart.` : ownStop(r())?.trail?.late ? `This stop was not checked: ${ownStop(r())!.trail!.late}` : ownStop(r())?.trail ? `Your trailing stop for the next close. It starts ${ownStop(r())!.trail!.first}% below your average price, then follows ${ownStop(r())!.trail!.trail}% below the highest close.` : r().planned ? 'The stop you set on this stock’s chart. It replaces the rule’s stop.' : undefined}>
                  {fixed(r().stop, 2)}
                  <Show when={stopWord(r())}>
                    <i>{stopWord(r())}</i>
                  </Show>
                </span>
                <span class="num r" classList={{ bear: r().stop !== null && !!r().health && r().health!.close <= r().stop! }}>{r().stop !== null && r().health ? signed((r().stop! / r().health!.close - 1) * 100) : '–'}</span>
                <span class="num r">{r().risk > 0 ? rupees(r().risk) : '–'}</span>
                <span class="sc-note">{hits().get(r().market)?.join(', ') ?? ''}</span>
              </div>
              <Show when={legsOf(r().holding).length > 1 && opened().has(r().market)}>
                <For each={legsOf(r().holding)}>
                  {(l) => {
                    const pnl = () => (r().health ? (r().health!.close / l.holding.avg - 1) * 100 : null);
                    return (
                      <div class="hold-brk-leg">
                        <i class={`hold-brk-b ${l.broker}`}>{BROKER[l.broker][0]}</i>
                        <span>{BROKER[l.broker][1]}</span>
                        <span class="num">{legTip(l.holding)}</span>
                        <span class="num dim">{rupees(l.holding.qty * l.holding.avg)}</span>
                        <span class="num" classList={{ bull: (pnl() ?? 0) > 0, bear: (pnl() ?? 0) < 0 }}>{signed(pnl())}</span>
                      </div>
                    );
                  }}
                </For>
              </Show>
              </>
            )}
          </KeyedFor>
        </div>
      </Show>
    </div>
  );
}

const DATE = (d: string) => new Date(`${d}T00:00:00Z`).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', year: '2-digit', timeZone: 'UTC' });
const KIND: Record<Closed['kind'], string> = { intraday: 'Intraday', short: 'Short-term', long: 'Long-term' };

/** Gains realised, a financial year a row; a year chosen lists what was sold in it. */
function Gains(props: { book: Book | null; fy: string | null; onFy: (fy: string | null) => void; open: (market: string) => void; onAdd: () => void }) {
  const chosen = () => props.fy ?? props.book?.years[0]?.fy ?? null;
  const sold = createMemo(() => (props.book?.closed ?? []).filter((c) => chosen() && c.sellDate >= `${chosen()!.slice(2, 6)}-04-01` && c.sellDate <= `${Number(chosen()!.slice(2, 6)) + 1}-03-31`));
  const sales = createMemo(() => salesOf(sold()));
  /** Sales opened to their lots. */
  const [opened, setOpened] = createSignal<ReadonlySet<string>>(new Set());
  const toggle = (id: string) =>
    setOpened((o) => {
      const n = new Set(o);
      if (!n.delete(id)) n.add(id);
      return n;
    });
  const show = (symbol: string) => props.open(`index:${symbol.replace(/[^A-Z0-9]/g, '_')}_NS`);
  const why = () => {
    const a = contextAsked();
    return a.state === 'failed' ? tl(a.why) : a.state === 'browser' ? tl('this tradebook is kept in this browser only, and the splits are read by the owner’s own server') : null;
  };
  return (
    <Show
      when={props.book}
      fallback={
        <div class="empty hd-empty">
          <p>{tl('Import your tradebook to see the gains realised each year: intraday, short and long-term.')}</p>
          <p class="dim">{tl('In Zerodha: Console → Reports → Tradebook → Equity, a financial year a file, as CSV. Choose every year at once.')}</p>
        </div>
      }
    >
      {(b) => (
        <div class="sc-list">
          <TradebookUpTo onAdd={props.onAdd} />
          <p class="sc-about gn-about">
            {tl('Matched first in, first out from')} {DATE(b().first!)} {tl('to')} {DATE(b().last!)}. {tl('Before brokerage, STT and other charges. The tax is an estimate for listed equity at the rates of each sale (15%/20% short-term, 10%/12.5% long-term over the year’s exemption); intraday is business income taxed at your slab, and Other (debt, gold, government securities) has its own rules. Not tax advice.')}{' '}
            <Show when={contextAsked().state === 'ok'}>
              {tl('Shares and prices are adjusted for splits. Bonus shares count at no cost from the day they came, as for tax, so the totals can differ from Analytics while some are still held.')}
              <Show when={b().unchecked}> {tlf('{0} of the stocks sold have no prices here, so a split of theirs is not known.', b().unchecked)}</Show>
            </Show>
          </p>
          <Show when={contextAsked().state === 'loading'}>
            <p class="gn-sub" role="status">{tl('Looking for splits and bonuses: the gains are worked out again when they are in.')}</p>
          </Show>
          <Show when={why()}>
            {(w) => (
              <p class="gn-sub warn" role="alert">
                {tlf('Not adjusted for splits or bonuses: {0}. A stock that split while you held it can show a loss that never happened.', w())}{' '}
                <Show when={contextAsked().state === 'failed'}>
                  <button class="tb" onClick={() => void loadContext(true)}>
                    {tl('Try again')}
                  </button>
                </Show>
              </p>
            )}
          </Show>
          <div class="gn-head">
            <span>{tl('Year')}</span>
            <span>{tl('Intraday')}</span>
            <span>{tl('Short-term')}</span>
            <span>{tl('Long-term')}</span>
            <span>{tl('Other')}</span>
            <span>{tl('Est. tax')}</span>
          </div>
          <For each={b().years}>
            {(y) => (
              <div class="gn-row" classList={{ active: chosen() === y.fy }} onClick={() => props.onFy(y.fy)}>
                <span>{y.fy}</span>
                <span class="num r" classList={{ bull: y.intraday > 0, bear: y.intraday < 0 }}>{rupees(y.intraday)}</span>
                <span class="num r" classList={{ bull: y.short > 0, bear: y.short < 0 }}>{rupees(y.short)}</span>
                <span class="num r" classList={{ bull: y.long > 0, bear: y.long < 0 }}>{rupees(y.long)}</span>
                <span class="num r dim">{rupees(y.other)}</span>
                <span class="num r">{rupees(y.tax)}</span>
              </div>
            )}
          </For>
          <Show when={chosen()}>
            <div class="gn-sub">
              {tl('Sold in')} {chosen()} · {tlf(sales().length === 1 ? '{0} sale' : '{0} sales', sales().length)} · {tlf(sold().length === 1 ? '{0} lot' : '{0} lots', sold().length)}
            </div>
            <div class="gn-lot gn-lot-head">
              <span>{tl('Stock')}</span>
              <span>{tl('Kind')}</span>
              <span>{tl('Qty')}</span>
              <span>{tl('Bought')}</span>
              <span>{tl('Sold')}</span>
              <span>{tl('Gain')}</span>
            </div>
            <For each={sales()}>
              {(s) => (
                <Show when={s.lots.length > 1} fallback={<LotRow lot={s.lots[0]!} name onOpen={() => show(s.symbol)} />}>
                  <SaleRow sale={s} opened={opened().has(s.id)} onToggle={() => toggle(s.id)} onOpen={() => show(s.symbol)} />
                  <Show when={opened().has(s.id)}>
                    <For each={s.lots}>{(c) => <LotRow lot={c} onOpen={() => show(s.symbol)} />}</For>
                  </Show>
                </Show>
              )}
            </For>
          </Show>
          <Show when={b().unmatched.length}>
            <div class="gn-sub warn">{tl('Sold with no buy before it in the tradebook: shares from before its first day, a rights entitlement or units paid as a dividend. Their cost is unknown, so they are left out of the gains.')}</div>
            <For each={b().unmatched}>
              {(u) => (
                <div class="gn-lot">
                  <span class="name">{u.symbol}</span>
                  <span class="dim">{tl('No cost')}</span>
                  <span class="num r">{amount(u.qty)}</span>
                  <span class="num r dim">–</span>
                  <span class="num r">
                    {DATE(u.date)} · {fixed(u.price, 2)}
                  </span>
                  <span class="num r dim">{rupees(u.qty * u.price)}</span>
                </div>
              )}
            </For>
          </Show>
        </div>
      )}
    </Show>
  );
}

const amount = (v: number) => Number(v.toFixed(2)).toLocaleString('en-IN');
const DOUBT: Record<NonNullable<Closed['doubt']>, string> = {
  action: 'The price was adjusted for a rights issue or demerger while you held this. Part of the fall may be value you received another way. It is not adjusted here.',
  jump: 'The price fell by almost half or more in one day while you held this, and no split or bonus is on record. The loss may not be real.',
};

/** Which kinds a sale's lots are, in words: `Short-term`, or `Mixed`. */
const kindOf = (c: Closed) => (c.other ? 'Other' : KIND[c.kind]);

/** A stock's sale of a day, its lots added up. */
function SaleRow(props: { sale: Sale; opened: boolean; onToggle(): void; onOpen(): void }) {
  const kinds = () => [...new Set(props.sale.lots.map(kindOf))];
  const doubt = () => props.sale.lots.find((c) => c.doubt)?.doubt;
  return (
    <div class="gn-lot" onClick={() => props.onOpen()}>
      <span class="name">
        <button class="gn-tog" aria-expanded={props.opened} aria-label={`${props.sale.symbol}: ${tlf('{0} lots', props.sale.lots.length)}`} data-tip="Show the buy lots matched to this sale" onClick={(e) => (e.stopPropagation(), props.onToggle())}>
          {props.opened ? '▾' : '▸'}
        </button>
        {props.sale.symbol}
        <Show when={doubt()}>{(d) => <i class="hd-flag" role="img" aria-label={tl(DOUBT[d()])} data-tip={DOUBT[d()]}>!</i>}</Show>
      </span>
      <span class={`gn-kind ${kinds().length === 1 ? props.sale.lots[0]!.kind : ''}`} data-tip={kinds().length > 1 ? kinds().join(' + ') : undefined}>{kinds().length === 1 ? tl(kinds()[0]!) : tl('Mixed')}</span>
      <span class="num r">{amount(props.sale.qty)}</span>
      <span class="num r" data-tip="The average price you paid for the shares you sold">
        {tlf('{0} lots', props.sale.lots.length)} · {fixed(props.sale.buyPrice, 2)}
      </span>
      <span class="num r">
        {DATE(props.sale.sellDate)} · {fixed(props.sale.sellPrice, 2)}
      </span>
      <span class="num r" classList={{ bull: props.sale.gain > 0, bear: props.sale.gain < 0 }}>{rupees(props.sale.gain)}</span>
    </div>
  );
}

/** One lot sold; named where it is the whole sale. */
function LotRow(props: { lot: Closed; name?: boolean; onOpen(): void }) {
  return (
    <div class="gn-lot" classList={{ 'gn-part': !props.name }} onClick={() => props.onOpen()}>
      <span class="name">
        {props.name ? props.lot.symbol : ''}
        <Show when={props.lot.bonus}>
          <em class="gn-mark" data-tip="Bonus shares have no cost and are held from the day you received them, as tax rules treat them">{tl('bonus')}</em>
        </Show>
        <Show when={props.lot.split}>
          <em class="gn-mark" data-tip="You held these through a split. Quantity and price are adjusted for it.">{tl('split')}</em>
        </Show>
        <Show when={props.lot.doubt}>{(d) => <i class="hd-flag" role="img" aria-label={tl(DOUBT[d()])} data-tip={DOUBT[d()]}>!</i>}</Show>
      </span>
      <span class={`gn-kind ${props.lot.kind}`}>{tl(kindOf(props.lot))}</span>
      <span class="num r">{amount(props.lot.qty)}</span>
      <span class="num r">
        {DATE(props.lot.buyDate)} · {fixed(props.lot.buyPrice, 2)}
      </span>
      <span class="num r">
        {DATE(props.lot.sellDate)} · {fixed(props.lot.sellPrice, 2)}
      </span>
      <span class="num r" classList={{ bull: props.lot.gain > 0, bear: props.lot.gain < 0 }}>{rupees(props.lot.gain)}</span>
    </div>
  );
}

/** The holdings file against what the tradebook leaves open, each difference with what usually explains it. */
function Reconcile(props: { book: Book | null; holdings: Holding[]; note: string }) {
  const rows = createMemo(() => {
    const b = props.book;
    if (!b) return [];
    const open = new Map([...b.open.values()].map((o) => [o.symbol, Number(o.qty.toFixed(2))]));
    const held = new Map(props.holdings.map((h) => [h.instrument.replace(/-(SM|ST|BE|BZ|EQ)$/, ''), h.qty]));
    const names = [...new Set([...open.keys(), ...held.keys()])].sort();
    return names.map((symbol) => {
      const [h, t] = [held.get(symbol) ?? 0, open.get(symbol) ?? 0];
      const why =
        h === t
          ? ''
          : h > t
            ? t === 0
              ? `Not bought in the tradebook: an IPO allotment, a transfer in, or bought after ${DATE(b.last!)}`
              : `More held than bought: ${tradebookContext() ? '' : 'a split, bonus shares, '}a rights issue, units paid as a dividend, or bought after ${DATE(b.last!)}`
            : h === 0
              ? `Not in the holdings: sold or transferred after ${DATE(b.last!)}, a buyback, or renamed or merged`
              : `Fewer held than bought: sold after ${DATE(b.last!)}, a buyback or a consolidation`;
      return { symbol, h, t, why };
    });
  });
  const off = () => rows().filter((r) => r.h !== r.t);
  return (
    <Show when={props.book} fallback={<div class="empty hd-empty"><p>{tl('Import both the holdings file and the tradebook to compare them.')}</p></div>}>
      <div class="sc-list">
        <p class="sc-about">
          {props.note ? `${props.note} ` : ''}
          {off().length === 0 ? tl('Every holding matches what the tradebook leaves open.') : `${off().length} ${tl('of')} ${rows().length} ${tl('differ. The tradebook only has trades: what came in another way is not in it, and a trade after its last day is not either.')}`}
        </p>
        <div class="rc-row rc-head">
          <span>{tl('Stock')}</span>
          <span>{tl('Holdings')}</span>
          <span>{tl('Tradebook')}</span>
          <span>{tl('Difference')}</span>
          <span>{tl('Likely why')}</span>
        </div>
        <For each={[...off(), ...rows().filter((r) => r.h === r.t)]}>
          {(r) => (
            <div class="rc-row" classList={{ off: r.h !== r.t }}>
              <span class="name">{r.symbol}</span>
              <span class="num r">{r.h}</span>
              <span class="num r">{r.t}</span>
              <span class="num r" classList={{ bull: r.h > r.t, bear: r.h < r.t }}>{r.h === r.t ? '✓' : `${r.h > r.t ? '+' : ''}${Number((r.h - r.t).toFixed(2))}`}</span>
              <span class="dim rc-why">{r.why}</span>
            </div>
          )}
        </For>
      </div>
    </Show>
  );
}
