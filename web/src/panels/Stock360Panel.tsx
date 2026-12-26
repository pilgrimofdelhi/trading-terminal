/**
 * Stock 360: everything about the linked chart's stock on one panel. Its name,
 * sector and price; the info box's facts with its financial figures and
 * results moves; its price and RS line against NIFTY over a year; its latest
 * quarters; how the price took each result; its announcements; its delivery
 * over three months; and its peers in the same industry. A peer clicked opens
 * on the linked chart, and so on this panel.
 */
import { createMemo, createResource, createSignal, For, Show, Suspense } from 'solid-js';
import { lazy } from '../lib/lazy';
import { httpsLink } from '../lib/safe-link';
import { MarketLogo } from '../lib/exchanges';
import { HeatLegend, HeatTd } from '../components/FinHeat';
import { KeyedFor } from '../components/KeyedFor';
import { MarketNote } from '../components/MarketNote';
import { financialsOf, keyFigures, line } from '../lib/financials';
import { heatTable } from '../lib/fin-heat';
import { calendarOf, dealCrores, dealsOf, nextResults, whenFrom } from '../lib/calendar';
import type { Health } from '../lib/holdings';
import { stockExchange, symbolOf } from '../lib/markets';
import { useFeed } from '../lib/live-market';
import { healthFeed, sectorsFeed } from '../lib/market-feeds';
import { bandClose, circuit, classLine, facts, resultsFact } from '../lib/stock-info';
import { loadMtf, mtfChip, mtfOf } from '../lib/mtf';
import { stock360Facts, stock360Parts } from '../lib/stock360-fields';
import { tl } from '../lib/i18n';
import type { Stock360PanelState } from '../workspace/model';
import { doc, marketOf, setLinkMarket, setPanelMarket, targetChart } from '../workspace/store';

/** The chart info box's field settings, shared: one choice for the box and Stock 360. */
const InfoBoxSettings = lazy(() => import('../components/InfoBoxSettings'));
/** The owner's "Setup quality" line (components/QualityParts): its own chunk, so the panel does not wait on it. */
const SetupQuality = lazy(() => import('../components/QualityParts'));

interface StockEvent {
  at: number;
  kind: string;
  title: string;
  reaction?: number;
  /** A results day the server estimated from a volume spike: no announced day is kept for that quarter. */
  estimated?: boolean;
  /** `Sep 2024`: the quarter a results day is of. */
  quarter?: string;
}
interface Filing {
  at: number;
  subject: string;
  text: string;
  link: string | null;
  category: string;
  exchange?: string;
  /** `screener` where read from screener.in. */
  source?: string;
}
const json = async <T,>(url: string): Promise<T> => {
  const res = await fetch(url);
  const body = await res.json();
  if (!res.ok) throw new Error(body?.error || `the server answered ${res.status}`);
  return body as T;
};
const closes = (symbol: string) => json<number[][]>(`/api/index/candles?symbol=${symbol}&interval=1d&limit=260`).then((rows) => rows.map((r) => [r[0]!, r[4]!] as [number, number]));

const signed = (v: number | null | undefined, digits = 1) => (v == null || !Number.isFinite(v) ? '–' : `${v > 0 ? '+' : ''}${v.toFixed(digits)}%`);
const day = (ms: number) => new Date(ms).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', year: '2-digit', timeZone: 'Asia/Kolkata' });
const crores = (cr: number | null | undefined) => (cr == null ? '–' : cr >= 100_000 ? `₹${(cr / 100_000).toFixed(2)} L Cr` : `₹${Math.round(cr).toLocaleString('en-IN')} Cr`);

/** A line of values as an SVG path across `w`×`h`. */
function path(xs: number[], w: number, h: number): string {
  if (xs.length < 2) return '';
  const [lo, hi] = [Math.min(...xs), Math.max(...xs)];
  const y = (v: number) => (hi === lo ? h / 2 : h - ((v - lo) / (hi - lo)) * (h - 2) - 1);
  return xs.map((v, i) => `${i ? 'L' : 'M'}${((i / (xs.length - 1)) * w).toFixed(1)},${y(v).toFixed(1)}`).join(' ');
}

export function Stock360Panel(props: { panel: Stock360PanelState }) {
  const market = () => marketOf(props.panel);
  const exch = () => stockExchange(market());
  const sym = () => market().slice(6);
  const ok = <T,>(r: { (): T | undefined; error: unknown }) => (r.error ? undefined : r());

  // Live while the market is open (lib/live-market): the price, the day's change, RS, its sector and its peers.
  const health = useFeed(() => {
    const e = exch();
    return e ? healthFeed(e === 'NSE' ? 'nse' : 'bse') : null;
  });
  const nseHealth = useFeed(() => (exch() ? healthFeed('nse') : null));
  const h = () => health.value()?.get(market());
  const [fin] = createResource(() => (exch() === 'NSE' ? market() : null), (m) => financialsOf(m));
  const [events] = createResource(() => (exch() ? market() : null), (m) => json<{ events: StockEvent[] }>(`/api/chart-events?market=${encodeURIComponent(m)}`).then((b) => b.events));
  const [filings] = createResource(() => (exch() ? market() : null), (m) => json<{ filings: Filing[] }>(`/api/filings?market=${encodeURIComponent(m)}`).then((b) => b.filings.map((f) => ({ ...f, link: httpsLink(f.link) }))));
  const [delivery] = createResource(() => (exch() === 'NSE' ? market() : null), (m) => json<[number, number][]>(`/api/delivery?market=${encodeURIComponent(m)}`));
  const [lines] = createResource(
    () => (exch() ? sym() : null),
    async (s) => {
      const [own, nifty] = await Promise.all([closes(s), closes('NIFTY_50_NSEI').catch(() => [] as [number, number][])]);
      const bench = new Map(nifty.map(([t, c]) => [Math.floor(t / 86_400_000), c]));
      const rs = own.filter(([t]) => bench.has(Math.floor(t / 86_400_000))).map(([t, c]) => c / bench.get(Math.floor(t / 86_400_000))!);
      return { price: own.map((r) => r[1]), rs };
    },
  );
  /** The price cards' word while they have no line: still reading, or why there is none (not "Reading…" for ever). */
  const linesNote = () => (lines.loading ? tl('Reading…') : lines.error ? `${tl('Not read:')} ${String((lines.error as Error)?.message ?? lines.error)}` : tl('No prices kept for it yet.'));
  const [meetings] = createResource(() => calendarOf().catch(() => []));
  const nextMeeting = () => nextResults(ok(meetings) ?? [], market());
  const [stockDeals] = createResource(() => (exch() === 'NSE' ? market() : null), (m) => dealsOf(m));
  const groups = useFeed(() => (exch() ? sectorsFeed() : null));
  // On the broker's MTF list or not (lib/mtf): the chip by the name.
  const [mtfList] = createResource(() => loadMtf().catch(() => null));
  const mtf = () => {
    const list = ok(mtfList);
    const state = list ? mtfOf(list, market()) : null;
    return list && state ? mtfChip(state, list) : null;
  };

  const allFacts = createMemo(() => {
    const x = h();
    const f = ok(fin);
    const r = resultsFact(ok(events) ?? []);
    return stock360Facts([...(x ? facts(x, health.live()?.open) : []), ...(f ? keyFigures(f) : []), ...(r ? [r] : [])], doc.infoBox);
  });
  // The info box's field choice (lib/stock360-fields): what this panel repeats of the box goes with it.
  const parts = () => stock360Parts(doc.infoBox);
  const [fieldsOpen, setFieldsOpen] = createSignal(false);
  let col!: HTMLDivElement;
  let fieldsBtn: HTMLButtonElement | undefined;
  const quarters = createMemo(() => {
    const q = ok(fin)?.tables.quarters;
    if (!q) return null;
    // Each cell's colour against the same quarter a year before, worked on the whole table (lib/fin-heat).
    const heat = heatTable('quarters', q.columns, q.rows);
    // The last five quarters, newest first as the Financials panel shows them; a bank's margin is its financing margin (no OPM on its page).
    const pick = (name: string) => {
      const at = q.rows.findIndex((r) => r.label.toLowerCase().replace(/\s*%$/, '') === name.toLowerCase().replace(/\s*%$/, ''));
      if (at < 0) return [];
      const cells = heat[at]!;
      return q.rows[at]!.values.map((v, i) => ({ v, heat: cells[i] ?? null })).slice(-5).reverse();
    };
    const bank = !line(q, 'OPM %') && !!line(q, 'Financing Margin %');
    const sales = pick('Sales').length ? pick('Sales') : pick('Revenue');
    return { cols: q.columns.slice(-5).reverse(), sales, profit: pick('Net Profit'), opm: bank ? pick('Financing Margin %') : pick('OPM %'), margin: bank ? 'Fin. margin' : 'OPM' };
  });
  const reactions = createMemo(() => (ok(events) ?? []).filter((e) => e.kind === 'results' && typeof e.reaction === 'number').sort((a, b) => b.at - a.at).slice(0, 8));
  const peers = createMemo(() => {
    const me = h();
    if (!me?.industry) return [];
    const all = nseHealth.value() ?? new Map<string, Health>();
    return [...all.values()].filter((p) => p.industry === me.industry).sort((a, b) => (b.mcap ?? 0) - (a.mcap ?? 0)).slice(0, 12);
  });
  const group = (kind: string, name: string | null | undefined) => (name ? (groups.value() ?? []).find((g) => g.kind === kind && g.name === name) : undefined);
  const deliveryDays = createMemo(() => (ok(delivery) ?? []).slice(-60));

  const open = (m: string) => {
    if (props.panel.link) return setLinkMarket(props.panel.link, m);
    const chart = targetChart();
    if (chart) setPanelMarket(chart.id, m);
  };

  return (
    <div class="panelcol s360" ref={col}>
      <Show when={exch()} fallback={<div class="empty">{tl('Open an Indian stock on the linked chart: Stock 360 follows it.')}</div>}>
        <div class="pl-body">
          <div class="s3-head">
            <MarketLogo market={market()} size={22} />
            <div class="s3-title">
              <span class="mtf-row">
                <b>{symbolOf(market())}</b>
                <Show when={parts().mtf && mtf()}>
                  {(c) => (
                    <span class="mtf-chip" classList={{ 'mtf-on': c().on, 'mtf-off': !c().on }} data-tip={c().tip}>
                      {c().text}
                    </span>
                  )}
                </Show>
              </span>
              <span class="dim">
                {exch()}
                {parts().sector && h() ? ` · ${classLine(h()!)}` : ''}
              </span>
            </div>
            <Show when={h()}>
              {(x) => (
                <div class="s3-price">
                  <b class="num">{x().close.toLocaleString('en-IN', { maximumFractionDigits: 2 })}</b>
                  <span class="num" classList={{ bull: x().change > 0, bear: x().change < 0 }}>{signed(x().change, 2)}</span>
                  <Show when={parts().mcap}>
                    <span class="dim">M.Cap {crores(x().mcap)}</span>
                  </Show>
                  <MarketNote feed={health} exchange={exch() === 'BSE' ? 'bse' : 'nse'} />
                </div>
              )}
            </Show>
          </div>
          <Show when={exch() === 'NSE'}>
            <Suspense>
              <SetupQuality market={market()} />
            </Suspense>
          </Show>
          <Show when={parts().nextResults && nextMeeting()}>
            {(m) => (
              <p class="s3-next" data-tip={m().purpose}>
                {tl('Next results')}: <b>{whenFrom(m().at)}</b>
              </p>
            )}
          </Show>
          <Show when={parts().sector && h()?.themes?.length}>
            <div class="s3-themes">
              <For each={h()!.themes}>{(t) => <span class="sc-tag">{t}</span>}</For>
            </div>
          </Show>
          <Show when={parts().circuit && h() && circuit(bandClose(h()!, !!health.live()?.open), h()!.band)}>
            {(c) => (
              <div class="s3-band" data-tip={`${health.live()?.open ? 'Today’s' : 'Tomorrow’s'} circuit limits. Price cannot trade outside this band.`}>
                <span class="num bear">{c().lower.toFixed(2)}</span>
                <div class="s3-bar">
                  <i style={{ left: '50%' }} />
                </div>
                <span class="num bull">{c().upper.toFixed(2)}</span>
                <span class="dim">{c().band}% band</span>
              </div>
            )}
          </Show>
          <div class="pl-grid">
            <section class="pl-card">
              <h4>{tl('Price, 1 year')}</h4>
              <Show when={ok(lines)?.price.length} fallback={<p class="dim">{linesNote()}</p>}>
                <svg viewBox="0 0 200 60" preserveAspectRatio="none" class="s3-line">
                  <path d={path(ok(lines)!.price, 200, 60)} classList={{ up: ok(lines)!.price.at(-1)! >= ok(lines)!.price[0]!, down: ok(lines)!.price.at(-1)! < ok(lines)!.price[0]! }} />
                </svg>
                <p class="dim">
                  {tl('1 year')} {signed((ok(lines)!.price.at(-1)! / ok(lines)!.price[0]! - 1) * 100)} {parts().range52 && h() ? `· 52w ${h()!.low52.toFixed(0)} – ${h()!.high52.toFixed(0)}` : ''}
                </p>
              </Show>
            </section>
            <section class="pl-card">
              <h4>{tl('RS line vs NIFTY 50, 1 year')}</h4>
              <Show when={ok(lines)?.rs.length} fallback={<p class="dim">{linesNote()}</p>}>
                <svg viewBox="0 0 200 60" preserveAspectRatio="none" class="s3-line">
                  <path d={path(ok(lines)!.rs, 200, 60)} classList={{ up: ok(lines)!.rs.at(-1)! >= ok(lines)!.rs[0]!, down: ok(lines)!.rs.at(-1)! < ok(lines)!.rs[0]! }} />
                </svg>
                <p class="dim">
                  {ok(lines)!.rs.at(-1)! >= ok(lines)!.rs[0]! ? tl('Rising: beating the market.') : tl('Falling: trailing the market.')} {tl('vs NIFTY over the year')} {signed((ok(lines)!.rs.at(-1)! / ok(lines)!.rs[0]! - 1) * 100)}
                </p>
              </Show>
            </section>
            <section class="pl-card">
              <h4>{tl('Sector strength')}</h4>
              <div class="pl-kv">
                <For each={[['industry', h()?.industry], ['sector', h()?.sector]] as const}>
                  {([kind, name]) => {
                    const g = () => group(kind, name);
                    return (
                      <Show when={name}>
                        <span>{name}</span>
                        <b class="num" data-tip="Change today, then the 3-month return minus NIFTY’s">
                          <span classList={{ bull: (g()?.change ?? 0) > 0, bear: (g()?.change ?? 0) < 0 }}>{signed(g()?.change, 2)}</span> · <span classList={{ bull: (g()?.vs_nifty3m ?? 0) > 0, bear: (g()?.vs_nifty3m ?? 0) < 0 }}>{g()?.vs_nifty3m == null ? '–' : `${g()!.vs_nifty3m! > 0 ? '+' : ''}${g()!.vs_nifty3m!.toFixed(1)} pts`}</span>
                        </b>
                      </Show>
                    );
                  }}
                </For>
              </div>
            </section>
            <section class="pl-card pl-wide">
              <h4>
                {tl('Key facts')}
                <button ref={fieldsBtn} class="tb s3-fields" data-tip="Choose which facts to show and their order. The chart’s info box uses the same choice." aria-haspopup="dialog" onClick={() => setFieldsOpen(true)}>
                  {tl('Fields…')}
                </button>
              </h4>
              <div class="s3-facts">
                <Show when={!allFacts().length && h()}>
                  <p class="dim">{tl('Every field is turned off: Fields… brings them back.')}</p>
                </Show>
                <For each={allFacts()}>
                  {(f) => (
                    <div class="s3-fact" data-tip={f.tip}>
                      <span class="dim">{tl(f.label)}</span>
                      <b class={f.tone ?? ''}>{f.value}</b>
                    </div>
                  )}
                </For>
              </div>
            </section>
            <section class="pl-card pl-wide">
              <h4>{tl('Latest quarters')} <span class="dim">₹ Cr</span></h4>
              <Show when={quarters()} fallback={<p class="dim">{exch() === 'NSE' ? tl('Financials not read yet.') : tl('Financials are read for NSE stocks.')}</p>}>
                {(q) => (
                  <table class="s3-table">
                    <thead>
                      <tr>
                        <th />
                        <For each={q().cols}>{(c) => <th>{c.replace(/ 20/, ' ')}</th>}</For>
                      </tr>
                    </thead>
                    <tbody>
                      <tr>
                        <td>{tl('Sales')}</td>
                        <For each={q().sales}>{(c) => <HeatTd c={c}>{c.v == null ? '' : Math.round(c.v).toLocaleString('en-IN')}</HeatTd>}</For>
                      </tr>
                      <tr>
                        <td>{tl('Net profit')}</td>
                        <For each={q().profit}>{(c) => <HeatTd c={c} bear={(c.v ?? 0) < 0}>{c.v == null ? '' : Math.round(c.v).toLocaleString('en-IN')}</HeatTd>}</For>
                      </tr>
                      <tr>
                        <td>{tl(q().margin)}</td>
                        <For each={q().opm}>{(c) => <HeatTd c={c}>{c.v == null ? '' : `${c.v}%`}</HeatTd>}</For>
                      </tr>
                    </tbody>
                  </table>
                )}
              </Show>
              <Show when={quarters()}>
                <HeatLegend section="quarters" />
              </Show>
            </section>
            <section class="pl-card">
              <h4>{tl('Results reactions')} <span class="dim">{tl('close before → day after')}</span></h4>
              <Show when={reactions().length} fallback={<p class="dim">{tl('No results days known yet.')}</p>}>
                <For each={reactions()}>
                  {(e) => (
                    <div class="pl-row" data-tip={e.estimated ? tl('Estimated date. No results announcement is on record for this quarter, so this is the day with the largest volume spike in the results window.') : e.quarter ? `Results for the ${e.quarter} ${tl('quarter')}` : undefined}>
                      <span class="pl-name">
                        {day(e.at)}
                        <Show when={e.estimated}>
                          {' '}
                          <span class="dim s3-est">{tl('est.')}</span>
                        </Show>
                      </span>
                      <b class="num" classList={{ bull: e.reaction! > 0, bear: e.reaction! < 0 }}>{signed(e.reaction)}</b>
                    </div>
                  )}
                </For>
              </Show>
            </section>
            <section class="pl-card">
              <h4>{tl('Delivery %, 3 months')}</h4>
              <Show when={deliveryDays().length} fallback={<p class="dim">{exch() === 'NSE' ? tl('Not read yet.') : tl('NSE stocks only.')}</p>}>
                <svg viewBox={`0 0 ${deliveryDays().length * 4} 40`} preserveAspectRatio="none" class="s3-bars">
                  <For each={deliveryDays()}>{([, p], i) => <rect x={i() * 4} y={40 - (p / 100) * 40} width="3" height={(p / 100) * 40} />}</For>
                </svg>
                <p class="dim">
                  {tl('Latest')} {deliveryDays().at(-1)![1].toFixed(0)}% · {tl('average')} {(deliveryDays().reduce((a, d) => a + d[1], 0) / deliveryDays().length).toFixed(0)}%
                </p>
              </Show>
            </section>
            <section class="pl-card pl-wide">
              <h4>{tl('Peers')} <span class="dim">{h()?.industry ?? ''}</span></h4>
              <Show when={peers().length > 1} fallback={<p class="dim">{tl('No peers known in its industry.')}</p>}>
                <table class="s3-table s3-peers">
                  <thead>
                    <tr>
                      <th>{tl('Stock')}</th>
                      <th>{nseHealth.live()?.open ? tl('Price') : tl('Close')}</th>
                      <th>1D</th>
                      <th>3M</th>
                      <th>1Y</th>
                      <th>RS</th>
                      <th>{tl('Off high')}</th>
                      <th>M.Cap</th>
                    </tr>
                  </thead>
                  <tbody>
                    <KeyedFor each={peers()} by={(p) => p.market}>
                      {(p) => (
                        <tr classList={{ me: p().market === market() }} onClick={() => open(p().market)}>
                          <td>{symbolOf(p().market)}</td>
                          <td class="num">{p().close.toFixed(2)}</td>
                          <td class="num" classList={{ bull: p().change > 0, bear: p().change < 0 }}>{signed(p().change)}</td>
                          <td class="num" classList={{ bull: (p().ret3m ?? 0) > 0, bear: (p().ret3m ?? 0) < 0 }}>{signed(p().ret3m)}</td>
                          <td class="num" classList={{ bull: (p().ret1y ?? 0) > 0, bear: (p().ret1y ?? 0) < 0 }}>{signed(p().ret1y)}</td>
                          <td class="num" classList={{ bull: (p().rs ?? 0) >= 80 }}>{p().rs ?? '–'}</td>
                          <td class="num">{p().high52 > 0 ? signed((p().close / p().high52 - 1) * 100, 0) : '–'}</td>
                          <td class="num">{crores(p().mcap)}</td>
                        </tr>
                      )}
                    </KeyedFor>
                  </tbody>
                </table>
              </Show>
            </section>
            <section class="pl-card pl-wide">
              <h4>
                {tl('Bulk & block deals')} <span class="dim">{tl('kept from the day Stonky began reading them')}</span>
              </h4>
              <Show when={(ok(stockDeals) ?? []).length} fallback={<p class="dim">{tl('None kept for this stock.')}</p>}>
                <table class="s3-table">
                  <thead>
                    <tr>
                      <th>{tl('Day')}</th>
                      <th class="s3-client">{tl('Client')}</th>
                      <th>{tl('Side')}</th>
                      <th>{tl('Shares')}</th>
                      <th>{tl('Price')}</th>
                      <th>₹ Cr</th>
                    </tr>
                  </thead>
                  <tbody>
                    <For each={(ok(stockDeals) ?? []).slice(0, 20)}>
                      {(d) => (
                        <tr>
                          <td>{day(d.at)}</td>
                          <td class="s3-client" style={{ 'text-align': 'left' }}>
                            {d.client} <span class="dim">{d.kind}</span>
                          </td>
                          <td classList={{ bull: d.buy, bear: !d.buy }}>{d.buy ? 'BUY' : 'SELL'}</td>
                          <td class="num">{d.qty.toLocaleString('en-IN')}</td>
                          <td class="num">{d.price.toFixed(2)}</td>
                          <td class="num">{dealCrores(d).toFixed(1)}</td>
                        </tr>
                      )}
                    </For>
                  </tbody>
                </table>
              </Show>
            </section>
            <section class="pl-card pl-wide">
              <h4>{tl('Announcements')}</h4>
              <Show when={(ok(filings) ?? []).length} fallback={<p class="dim">{tl('None read yet.')}</p>}>
                <For each={(ok(filings) ?? []).slice(0, 10)}>
                  {(f) => (
                    <div class="s3-filing">
                      <span class="dim num">{day(f.at)}</span>
                      <span class={`fl-tag ${f.category}`}>{f.category}</span>
                      <Show when={f.link} fallback={<span class="pl-name">{f.subject}</span>}>
                        <a class="pl-name" href={f.link!} target="_blank" rel="noopener noreferrer" data-tip={f.text}>
                          {f.subject}
                        </a>
                      </Show>
                      <Show when={f.source === 'screener'}>
                        <span class="dim" data-tip="From the company’s page on screener.in">screener.in</span>
                      </Show>
                    </div>
                  )}
                </For>
              </Show>
            </section>
          </div>
        </div>
      </Show>
      <Show when={fieldsOpen()}>
        <InfoBoxSettings
          anchor={col}
          onClose={() => {
            setFieldsOpen(false);
            // Back where the keyboard was: the dialog took it when it opened.
            fieldsBtn?.focus({ preventScroll: true });
          }}
        />
      </Show>
    </div>
  );
}
