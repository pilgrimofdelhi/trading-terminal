/**
 * Market Pulse: the morning's look at the market on one panel. NSE's session
 * by the Mumbai clock; NIFTY, Bank, Midcap, Smallcap and VIX at their last
 * close with a month's line; breadth; today's strongest and weakest sectors;
 * Top Picks; the day's orders and results; and the holdings' day, all and
 * stops broken. Every stock or index opens on the linked chart. The indices are
 * at their last close; the rest is today so far while the market is open and the
 * owner's Dhan answers (lib/live-market), else the last close too.
 */
import { createMemo, createResource, createSignal, For, onCleanup, Show } from 'solid-js';
import { KeyedFor } from '../components/KeyedFor';
import { MarketNote } from '../components/MarketNote';
import { SmoothCell, SmoothFilterButton } from '../components/Smoothness';
import { MarketLogo } from '../lib/exchanges';
import { loadHoldings, marketOfHolding, positions, summarise } from '../lib/holdings';
import { calendarOf, dealCrores, dealsOf, whenFrom } from '../lib/calendar';
import { symbolOf } from '../lib/markets';
import { sessionAt } from '../lib/market-clock';
import { istDay } from '../lib/screen-export';
import { useFeed } from '../lib/live-market';
import { breadthFeed, healthFeed, screensFeed, sectorsFeed } from '../lib/market-feeds';
import { keeps, smoothFilter } from '../lib/smoothness';
import { tl } from '../lib/i18n';
import type { PulsePanelState } from '../workspace/model';
import { doc, setLinkMarket, setPanelMarket, targetChart } from '../workspace/store';

const INDICES: [string, string][] = [
  ['NIFTY_50_NSEI', 'NIFTY 50'],
  ['NIFTY_BANK_NSEI', 'BANK'],
  ['NIFTY_MIDCAP_100_NSEI', 'MIDCAP 100'],
  ['NIFTY_SMALLCAP_100_NSEI', 'SMALLCAP 100'],
  ['INDIA_VIX_NSEI', 'INDIA VIX'],
];

interface Filing {
  symbol: string;
  market?: string | null;
  company: string;
  at: number;
  subject: string;
  category: string;
}

const json = async <T,>(url: string): Promise<T> => {
  const res = await fetch(url);
  const body = await res.json();
  if (!res.ok) throw new Error(body?.error || `the server answered ${res.status}`);
  return body as T;
};

/** An index's last 22 closes. */
const closes = (symbol: string) => json<number[][]>(`/api/index/candles?symbol=${symbol}&interval=1d&limit=23`).then((rows) => rows.map((r) => r[4]!));

const signed = (v: number | null | undefined, digits = 2) => (v == null || !Number.isFinite(v) ? '–' : `${v > 0 ? '+' : ''}${v.toFixed(digits)}%`);
const rupees = (v: number) => `${v < 0 ? '−' : ''}₹${Math.abs(Math.round(v)).toLocaleString('en-IN')}`;

/** A line of closes, as an SVG path across `w`×`h`. */
function spark(xs: number[], w: number, h: number): string {
  if (xs.length < 2) return '';
  const [lo, hi] = [Math.min(...xs), Math.max(...xs)];
  const y = (v: number) => (hi === lo ? h / 2 : h - ((v - lo) / (hi - lo)) * h);
  return xs.map((v, i) => `${i ? 'L' : 'M'}${((i / (xs.length - 1)) * w).toFixed(1)},${y(v).toFixed(1)}`).join(' ');
}

export function PulsePanel(props: { panel: PulsePanelState }) {
  // Read each second, so the clock turns with the minute (not up to half a minute late); drawn again only when what it says changes.
  const [now, setNow] = createSignal(Date.now());
  const timer = setInterval(() => setNow(Date.now()), 1_000);
  onCleanup(() => clearInterval(timer));
  const session = createMemo(() => sessionAt(now()), undefined, { equals: (a, b) => a.state === b.state && a.ist === b.ist && a.next === b.next && a.holiday === b.holiday });

  const [tick, setTick] = createSignal(0);
  const [indices] = createResource(tick, () => Promise.all(INDICES.map(async ([s, name]) => ({ market: `index:${s}`, name, closes: await closes(s).catch(() => [] as number[]) }))));
  const breadthDays = useFeed(() => breadthFeed('nse'));
  const breadth = () => breadthDays.value()?.at(-1);
  const groups = useFeed(sectorsFeed);
  const sectors = createMemo(() => (groups.value() ?? []).filter((g) => g.kind === 'sector').sort((a, b) => b.change - a.change));
  const screens = useFeed(() => screensFeed('nse'));
  const [news] = createResource(tick, () => json<{ filings: Filing[] }>('/api/filings?days=1').then((f) => f.filings));
  const health = useFeed(() => healthFeed('nse'));
  const refresh = () => {
    setTick((n) => n + 1);
    for (const f of [breadthDays, groups, screens, health]) f.refresh();
  };
  const [meetings] = createResource(tick, () => calendarOf());
  const [deals] = createResource(tick, () => dealsOf(null, 3));

  /** A resource's value, none while it failed: one source down leaves the rest of the panel standing. */
  const ok = <T,>(r: { (): T | undefined; error: unknown }) => (r.error ? undefined : r());
  // Your stocks: the holdings' and every watchlist's, starred and first in the calendar.
  const mine = createMemo(() => new Set([...loadHoldings().map((h) => marketOfHolding(h.instrument)), ...Object.values(doc.panels).flatMap((p) => (p.type === 'watchlist' ? p.markets : []))]));
  // Mumbai's day: changes once a day, not with the clock's every second.
  const istToday = createMemo(() => istDay(now()));
  const upcoming = createMemo(() => {
    // From Mumbai's today (meetings are dated at UTC midnight): a list read yesterday holds days gone by.
    const today = istToday() * 86_400_000;
    const week = today + 7 * 86_400_000;
    const list = (ok(meetings) ?? []).filter((m) => m.results && m.at >= today && m.at <= week && m.market);
    return [...list.filter((m) => mine().has(m.market!)), ...list.filter((m) => !mine().has(m.market!))].slice(0, 12);
  });
  const bigDeals = createMemo(() => {
    const list = ok(deals) ?? [];
    const latest = list[0]?.at;
    return list.filter((d) => d.at === latest).sort((a, b) => dealCrores(b) - dealCrores(a)).slice(0, 10);
  });
  const topPicks = () => screens.value()?.screens.find((s) => s.id === 'top-picks');
  const steady = createMemo(() => (topPicks()?.hits ?? []).filter((h) => keeps(smoothFilter(), h.smooth)));
  const picks = createMemo(() => steady().slice(0, 10));
  const marketNote = createMemo(() => topPicks()?.market);
  const orders = createMemo(() => (ok(news) ?? []).filter((f) => f.category === 'order').slice(0, 8));
  const results = createMemo(() => (ok(news) ?? []).filter((f) => f.category === 'results').slice(0, 8));
  const book = createMemo(() => {
    const list = loadHoldings();
    const h = health.value();
    if (!list.length || !h) return null;
    const rows = positions(list, h, 'cost8');
    // No prices yet (the server still building): nothing to sum.
    if (!rows.some((r) => r.health)) return null;
    return { sum: summarise(rows), broken: rows.filter((r) => r.health && r.stop !== null && r.health.close < r.stop) };
  });

  const open = (market: string | null | undefined) => {
    if (!market) return;
    if (props.panel.link) return setLinkMarket(props.panel.link, market);
    const chart = targetChart();
    if (chart) setPanelMarket(chart.id, market);
  };

  return (
    <div class="panelcol mkt-pulse">
      <div class="toolbar">
        <span class="pl-session" classList={{ bull: session().state === 'open', warn: session().state === 'pre-open' }} data-tip="NSE trading hours in IST: pre-open 09:00–09:15 and open 09:15–15:30, Monday to Friday, except NSE holidays. The 2027 holidays are tentative until NSE publishes them.">
          ● NSE {session().state === 'open' ? tl('Open') : session().state === 'pre-open' ? tl('Pre-open') : session().holiday ? `${tl('Closed')}: ${session().holiday}` : tl('Closed')} · {session().ist} IST
          <Show when={session().next}>
            <span class="dim"> · {tl('opens')} {session().next}</span>
          </Show>
        </span>
        <span class="spacer" />
        <span class="dim pl-asof">{breadthDays.live() ? tl('Indices: last close') : tl('Prices: last close (each evening’s Bhavcopy)')}</span>
        <Show when={breadthDays.live()}>
          <MarketNote feed={breadthDays} />
        </Show>
        <button class="tb" data-tip="Refresh these figures" aria-label={tl('Refresh')} onClick={refresh}>
          ↻
        </button>
      </div>
      <div class="pl-body">
        <Show when={marketNote()}>{(m) => <p class="sc-market" classList={{ warn: /under its 50 and 200|careful|choosy/.test(m()) }}>{m()}</p>}</Show>
        <div class="pl-indices">
          <For each={ok(indices) ?? []}>
            {(ix) => {
              const last = () => ix.closes.at(-1);
              const chg = () => (ix.closes.length >= 2 ? (ix.closes.at(-1)! / ix.closes.at(-2)! - 1) * 100 : null);
              const month = () => (ix.closes.length >= 2 ? (ix.closes.at(-1)! / ix.closes[0]! - 1) * 100 : null);
              const vix = ix.name === 'INDIA VIX';
              return (
                <button class="pl-ix" onClick={() => open(ix.market)} data-tip={`${ix.name}: ${signed(month(), 1)} over the past month. Click to open its chart.`}>
                  <span class="dim">{ix.name}</span>
                  <b class="num">{last()?.toLocaleString('en-IN', { maximumFractionDigits: 2 }) ?? '–'}</b>
                  <span class="num" classList={{ bull: vix ? (chg() ?? 0) < 0 : (chg() ?? 0) > 0, bear: vix ? (chg() ?? 0) > 0 : (chg() ?? 0) < 0 }}>{signed(chg())}</span>
                  <svg viewBox="0 0 100 24" preserveAspectRatio="none" class="pl-spark">
                    <path d={spark(ix.closes, 100, 24)} classList={{ up: (month() ?? 0) >= 0, down: (month() ?? 0) < 0 }} />
                  </svg>
                </button>
              );
            }}
          </For>
        </div>
        <div class="pl-grid">
          <section class="pl-card">
            <h4>
              {tl('Breadth')} <MarketNote feed={breadthDays} />
            </h4>
            <Show when={breadth()} fallback={<p class="dim">{tl('Not read yet')}</p>}>
              {(b) => {
                const pct = (a: number, of: number) => (of > 0 ? (a / of) * 100 : 0);
                return (
                  <div class="pl-kv">
                    <span>{tl('Advancing / declining')}</span>
                    <b class="num">
                      <span class="bull">{b().advancing}</span> / <span class="bear">{b().declining}</span>
                    </b>
                    <span>{tl('Above 50-day')}</span>
                    <b class="num" classList={{ bull: pct(b().above50, b().of50) >= 60, bear: pct(b().above50, b().of50) <= 40 }}>{pct(b().above50, b().of50).toFixed(0)}%</b>
                    <span>{tl('Above 200-day')}</span>
                    <b class="num" classList={{ bull: pct(b().above200, b().of200) >= 60, bear: pct(b().above200, b().of200) <= 40 }}>{pct(b().above200, b().of200).toFixed(0)}%</b>
                    <span>{tl('52-week highs / lows')}</span>
                    <b class="num">
                      <span class="bull">{b().highs}</span> / <span class="bear">{b().lows}</span>
                    </b>
                  </div>
                );
              }}
            </Show>
          </section>
          <section class="pl-card">
            <h4>{tl('Sectors today')}</h4>
            <div class="pl-two">
              <div>
                <For each={sectors().slice(0, 5)}>
                  {(g) => (
                    <div class="pl-row">
                      <span class="pl-name">{g.name}</span>
                      <b class="num" classList={{ bull: g.change > 0, bear: g.change < 0 }}>{signed(g.change)}</b>
                    </div>
                  )}
                </For>
              </div>
              <div>
                <For each={sectors().slice(-5).reverse()}>
                  {(g) => (
                    <div class="pl-row">
                      <span class="pl-name">{g.name}</span>
                      <b class="num" classList={{ bear: g.change < 0, bull: g.change > 0 }}>{signed(g.change)}</b>
                    </div>
                  )}
                </For>
              </div>
            </div>
          </section>
          <section class="pl-card">
            <h4>{tl('Your holdings')}</h4>
            <Show when={book()} fallback={<p class="dim">{loadHoldings().length ? tl('Your holdings’ prices are not read yet.') : tl('Import your holdings in the Holdings panel to see them here.')}</p>}>
              {(bk) => (
                <>
                  <div class="pl-kv">
                    <span>{tl('Today')}</span>
                    <b class="num" classList={{ bull: bk().sum.day > 0, bear: bk().sum.day < 0 }}>{rupees(bk().sum.day)}</b>
                    <span>{tl('Total P&L')}</span>
                    <b class="num" classList={{ bull: bk().sum.pnl > 0, bear: bk().sum.pnl < 0 }}>
                      {rupees(bk().sum.pnl)} ({signed(bk().sum.pnlPct, 1)})
                    </b>
                  </div>
                  <Show when={bk().broken.length} fallback={<p class="dim pl-note">{tl('No holding under its stop (8% below cost).')}</p>}>
                    <p class="warn pl-note">{tl('Under their stop (8% below cost):')}</p>
                    <For each={bk().broken}>
                      {(r) => (
                        <button class="pl-row pl-link" onClick={() => open(r.market)}>
                          <span class="pl-name">{symbolOf(r.market)}</span>
                          <b class="num bear">{signed(r.pnlPct, 1)}</b>
                        </button>
                      )}
                    </For>
                  </Show>
                </>
              )}
            </Show>
          </section>
          <section class="pl-card pl-wide">
            <h4>
              ★ {tl('Top Picks')} <span class="dim">{tl('the day’s best, scored out of 100')}</span> <SmoothFilterButton hidden={(topPicks()?.hits.length ?? 0) - steady().length} />
            </h4>
            <Show when={picks().length} fallback={<p class="dim">{topPicks()?.hits.length ? tl('Every stock here is choppy or not rising: “Hide choppy” hides them.') : tl('No Top Picks yet: the screens are built after each evening’s Bhavcopy.')}</p>}>
              <KeyedFor each={picks()} by={(h) => h.market}>
                {(h) => (
                  <button class="pl-row pl-link" onClick={() => open(h().market)} data-tip={h().pick?.why}>
                    <span class="pl-sym">
                      <MarketLogo market={h().market} size={13} />
                      {symbolOf(h().market)}
                    </span>
                    <b class="num pl-score">{h().pick?.score.toFixed(0)}</b>
                    <span class="pl-tags">
                      <For each={h().pick?.tags ?? []}>{(t) => <span class={`sc-tag sc-tag-${t.toLowerCase().replace(/[^a-z]+/g, '-')}`}>{tl(t)}</span>}</For>
                    </span>
                    <span class="num" classList={{ bull: h().change > 0, bear: h().change < 0 }}>{signed(h().change)}</span>
                    <span class="num dim">RS {h().rs ?? '–'}</span>
                    <span class="num dim">
                      <span class="pl-word">{tl('Smooth')} </span>
                      <SmoothCell of={h().smooth} />
                    </span>
                  </button>
                )}
              </KeyedFor>
            </Show>
          </section>
          <section class="pl-card">
            <h4>
              {tl('Results this week')} <span class="dim">★ {tl('yours')}</span>
            </h4>
            <Show when={upcoming().length} fallback={<p class="dim">{tl('No results meetings listed for the week.')}</p>}>
              <For each={upcoming()}>
                {(m) => (
                  <button class="pl-row pl-link" onClick={() => open(m.market)} data-tip={m.purpose}>
                    <span class="pl-sym">
                      {mine().has(m.market!) ? '★ ' : ''}
                      {symbolOf(m.market!)}
                    </span>
                    <span class="pl-when dim">{whenFrom(m.at)}</span>
                  </button>
                )}
              </For>
            </Show>
          </section>
          <section class="pl-card">
            <h4>
              {tl('Bulk & block deals')} <span class="dim">{bigDeals()[0] ? new Date(bigDeals()[0]!.at).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', timeZone: 'UTC' }) : ''}</span>
            </h4>
            <Show when={bigDeals().length} fallback={<p class="dim">{tl('None kept yet: they are read each evening from today on.')}</p>}>
              <For each={bigDeals()}>
                {(d) => (
                  <button class="pl-row pl-link" onClick={() => open(d.market)} data-tip={`${d.client} ${d.buy ? 'bought' : 'sold'} ${d.qty.toLocaleString('en-IN')} shares at ₹${d.price} (${d.kind} deal)`}>
                    <span class="pl-sym">{d.market ? symbolOf(d.market) : d.ticker}</span>
                    <span class="pl-name dim">{d.client}</span>
                    <b class="num" classList={{ bull: d.buy, bear: !d.buy }}>
                      {d.buy ? 'B' : 'S'} ₹{dealCrores(d).toFixed(1)} Cr
                    </b>
                  </button>
                )}
              </For>
            </Show>
          </section>
          <section class="pl-card">
            <h4>{tl('Orders won today')}</h4>
            <Show when={orders().length} fallback={<p class="dim">{tl('None yet today.')}</p>}>
              <For each={orders()}>
                {(f) => (
                  <button class="pl-row pl-link" onClick={() => open(f.market)} data-tip={f.subject}>
                    <span class="pl-sym">{f.market ? symbolOf(f.market) : f.symbol}</span>
                    <span class="pl-name dim">{f.company}</span>
                  </button>
                )}
              </For>
            </Show>
          </section>
          <section class="pl-card">
            <h4>{tl('Results today')}</h4>
            <Show when={results().length} fallback={<p class="dim">{tl('None yet today.')}</p>}>
              <For each={results()}>
                {(f) => (
                  <button class="pl-row pl-link" onClick={() => open(f.market)} data-tip={f.subject}>
                    <span class="pl-sym">{f.market ? symbolOf(f.market) : f.symbol}</span>
                    <span class="pl-name dim">{f.company}</span>
                  </button>
                )}
              </For>
            </Show>
          </section>
        </div>
      </div>
    </div>
  );
}
