/**
 * Holdings: a broker's holdings file read into this browser (lib/holdings) and
 * looked at as a trader would: what it is worth and how it moved today, each
 * stock's trend, RS and distance from its high, a stop for each and what the
 * whole loses if every stop is hit, today's screens it turned up in, and the
 * holdings' returns beside NIFTY 50's. The file never leaves the browser: the
 * server sends every stock's health, and the holdings are picked from it here.
 */
import { createMemo, createResource, createSignal, For, Show } from 'solid-js';
import { MarketLogo } from '../lib/exchanges';
import { Icon } from '../lib/icons';
import { loadHoldings, parseHoldings, positions, returnsOf, saveHoldings, STOP_RULES, summarise, type Health, type Holding, type Position, type StopRule } from '../lib/holdings';
import { symbolOf } from '../lib/markets';
import { toast } from '../lib/toasts';
import type { HoldingsPanelState } from '../workspace/model';
import { marketOf, patchPanel, setLinkMarket, setPanelMarket, targetChart } from '../workspace/store';
import { tl } from '../lib/i18n';
import { screensOf } from './ScreenerPanel';

const FRESH_MS = 10 * 60_000;
let heldHealth: { at: number; answer: Promise<Map<string, Health>> } | null = null;

function healthOf(): Promise<Map<string, Health>> {
  if (heldHealth && Date.now() - heldHealth.at < FRESH_MS) return heldHealth.answer;
  const answer = fetch('/api/stock-health?exchange=nse').then(async (res) => {
    const body = (await res.json()) as { stocks?: Health[]; error?: string };
    if (!res.ok || !body.stocks) throw new Error(body.error || `the server answered ${res.status}`);
    return new Map(body.stocks.map((h) => [h.market, h]));
  });
  heldHealth = { at: Date.now(), answer };
  answer.catch(() => (heldHealth = null));
  return answer;
}

/** NIFTY 50's daily closes, for its returns beside the holdings'. */
async function niftyCloses(): Promise<number[]> {
  const res = await fetch('/api/index/candles?symbol=NIFTY_50_NSEI&interval=1d&limit=300');
  const rows = (await res.json()) as number[][] | { error?: string };
  return Array.isArray(rows) ? rows.map((r) => r[4]!) : [];
}

/** Today's screens each stock turned up in, by its market. */
async function screenHits(): Promise<Map<string, string[]>> {
  const out = new Map<string, string[]>();
  try {
    for (const s of (await screensOf('nse')).screens) for (const h of s.hits) out.set(h.market, [...(out.get(h.market) ?? []), s.name]);
  } catch {
    // No screens yet: the column stays empty.
  }
  return out;
}

const inr = new Intl.NumberFormat('en-IN', { maximumFractionDigits: 0 });
const rupees = (v: number) => `${v < 0 ? '−' : ''}₹${inr.format(Math.abs(v))}`;
const signed = (v: number | null, digits = 1) => (v === null ? '–' : `${v > 0 ? '+' : ''}${v.toFixed(digits)}%`);
const TREND: Record<Position['trend'], [string, string]> = {
  strong: ['Strong', 'Passes Minervini’s trend template'],
  up: ['Uptrend', 'Above a rising 200-day average'],
  flat: ['Flat', 'Above its 200-day average, which is not rising'],
  weak: ['Weak', 'Below its 200-day average'],
  unknown: ['–', 'Not enough history, or no price'],
};

type SortKey = 'weight' | 'pnlPct' | 'day' | 'rs' | 'offHigh' | 'risk';

export function HoldingsPanel(props: { panel: HoldingsPanelState }) {
  const [list, setList] = createSignal<Holding[]>(loadHoldings());
  const [tick, setTick] = createSignal(0);
  const [health] = createResource(tick, () => healthOf());
  const [nifty] = createResource(tick, () => niftyCloses().catch(() => []));
  const [hits] = createResource(tick, () => screenHits());
  const [sort, setSort] = createSignal<SortKey>('weight');
  let file!: HTMLInputElement;

  const healthMap = () => (health.error ? new Map<string, Health>() : (health() ?? new Map<string, Health>()));
  const rows = createMemo(() => {
    const out = positions(list(), healthMap(), props.panel.stop);
    const key = sort();
    const val = (r: Position): number => {
      if (key === 'day') return r.health?.change ?? -1e9;
      if (key === 'rs') return r.health?.rs ?? -1;
      if (key === 'offHigh') return r.offHigh ?? -1e9;
      return r[key];
    };
    return out.sort((a, b) => val(b) - val(a));
  });
  const sum = createMemo(() => summarise(rows()));
  const bench = createMemo(() => returnsOf(nifty.error ? [] : (nifty() ?? [])));

  const importFile = async (f: File | undefined) => {
    if (!f) return;
    try {
      const got = parseHoldings(await f.text());
      if (got.length === 0) throw new Error('no holdings in the file');
      saveHoldings(got);
      setList(got);
      toast({ tone: 'info', title: `${got.length} holdings read`, body: 'Kept in this browser only.' }, 4_000);
    } catch (e) {
      toast({ tone: 'warn', title: 'Holdings not read', body: e instanceof Error ? e.message : String(e) });
    }
    file.value = '';
  };
  const clear = () => {
    if (!confirm('Forget the holdings kept in this browser?')) return;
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
      <div class="toolbar">
        <button class="tb" data-tip="Zerodha Console → Portfolio → Holdings → Download (CSV). Any CSV with Instrument, Qty. and Avg. cost columns reads." onClick={() => file.click()}>
          <Icon name="folder" size={13} />
          <span>{list().length ? tl('Import again') : tl('Import holdings CSV')}</span>
        </button>
        <select class="sc-pick hd-stop" value={props.panel.stop} onChange={(e) => patchPanel(props.panel.id, { stop: e.currentTarget.value as StopRule })} aria-label={tl('Stop rule')} data-tip="How each holding’s stop is set">
          <For each={STOP_RULES}>{(r) => <option value={r.id}>{`${tl('Stop')}: ${r.label}`}</option>}</For>
        </select>
        <span class="spacer" />
        <span class="sc-asof" data-tip="Your holdings are kept in this browser only; the server is never sent them">{tl('In this browser only')}</span>
        <button class="iconbtn" data-tip="Ask the server again" aria-label={tl('Refresh')} onClick={() => ((heldHealth = null), setTick((n) => n + 1))}>
          <Icon name="reset" size={13} />
        </button>
        <Show when={list().length}>
          <button class="iconbtn" data-tip="Forget these holdings" aria-label={tl('Forget these holdings')} onClick={clear}>
            <Icon name="trash" size={13} />
          </button>
        </Show>
      </div>
      <Show
        when={list().length}
        fallback={
          <div class="empty hd-empty">
            <p>{tl('Import your holdings to see their health, risk and returns against NIFTY.')}</p>
            <p class="dim">{tl('In Zerodha: Console → Portfolio → Holdings → Download, as CSV. The file stays in this browser.')}</p>
          </div>
        }
      >
        <Show when={health.error}>
          <div class="empty warn">{tl('Stock health not loaded:')} {String((health.error as Error)?.message ?? health.error)}</div>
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
          <div data-tip="What the holdings lose from today’s prices if every stop is hit">
            <span>{tl('Risk to stops')}</span>
            <b class="num bear">{rupees(sum().risk)}</b>
          </div>
        </div>
        <div class="hd-bench" data-tip="The holdings as they are now, weighted by value, against NIFTY 50: price returns over each span, not what was earned since buying">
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
            {(r, i) => <span style={{ width: `${r.weight}%`, background: `hsl(${(i() * 47) % 360} 55% 52%)` }} data-tip={`${symbolOf(r.market)} · ${r.weight.toFixed(1)}%`} />}
          </For>
        </div>
        <div class="sc-list">
          <div class="hd-head">
            <span>{tl('Stock')}</span>
            {head('weight', tl('Weight'), 'Share of what the holdings are worth')}
            {head('pnlPct', tl('P&L%'), 'Against your average cost')}
            {head('day', tl('Day'), 'The last day’s change')}
            {head(null, tl('Trend'), 'Strong: the trend template · Uptrend: above a rising 200-day · Weak: under the 200-day')}
            {head('rs', 'RS', 'Relative strength, 1 to 99, among liquid NSE stocks')}
            {head('offHigh', tl('Off high'), 'From the 52-week high')}
            {head(null, tl('Stop'), 'By the rule chosen above')}
            {head('risk', tl('Risk'), 'Lost from today’s price if the stop is hit')}
            <span class="sc-note-h">{tl('Today’s screens')}</span>
          </div>
          <For each={rows()}>
            {(r) => (
              <div class="hd-row" classList={{ active: marketOf(props.panel) === r.market, flagged: r.flags.length > 0 }} onClick={() => open(r.market)} data-tip={[`${r.holding.instrument}: ${r.holding.qty} at ₹${r.holding.avg.toFixed(2)}${r.health ? `, now ₹${r.health.close.toFixed(2)}` : ''}`, ...r.flags].join(' · ')}>
                <span class="sym">
                  <MarketLogo market={r.market} size={13} />
                  <span class="name">{symbolOf(r.market)}</span>
                  <Show when={r.flags.length}>
                    <i class="hd-flag">!</i>
                  </Show>
                </span>
                <span class="num r">{r.weight.toFixed(1)}%</span>
                <span class="num r" classList={{ bull: r.pnlPct > 0, bear: r.pnlPct < 0 }}>{r.health ? signed(r.pnlPct) : '–'}</span>
                <span class="num r" classList={{ bull: (r.health?.change ?? 0) > 0, bear: (r.health?.change ?? 0) < 0 }}>{r.health ? signed(r.health.change, 2) : '–'}</span>
                <span class={`hd-trend ${r.trend}`} data-tip={TREND[r.trend][1]}>{TREND[r.trend][0]}</span>
                <span class="num r" classList={{ bull: (r.health?.rs ?? 0) >= 80, bear: r.health?.rs !== null && r.health?.rs !== undefined && r.health.rs < 30 }}>{r.health?.rs ?? '–'}</span>
                <span class="num r">{signed(r.offHigh, 0)}</span>
                <span class="num r" classList={{ bear: !!r.health && r.stop !== null && r.health.close < r.stop }}>{r.stop === null ? '–' : r.stop.toFixed(2)}</span>
                <span class="num r">{r.risk > 0 ? rupees(r.risk) : '–'}</span>
                <span class="sc-note">{(hits() ?? new Map<string, string[]>()).get(r.market)?.join(', ') ?? ''}</span>
              </div>
            )}
          </For>
        </div>
      </Show>
    </div>
  );
}
