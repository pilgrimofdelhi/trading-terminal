/**
 * Sectors: NSE's 22 sectors, the industries under them and the themes
 * (assets/sectors, bins/server sectors.rs), each a tile coloured by how it
 * did: the day, a month, three months against NIFTY 50, or the share of its
 * stocks above their 50-day average. A tile chosen lists its stocks, best
 * first; a stock opens on the linked chart.
 */
import { createMemo, createResource, createSignal, For, lazy, Show, Suspense } from 'solid-js';
import { Segmented } from '../components/controls';
import { MarketLogo } from '../lib/exchanges';
import type { Health } from '../lib/holdings';
import { Icon } from '../lib/icons';
import { groupIndexOf, symbolOf } from '../lib/markets';
import type { SectorsPanelState } from '../workspace/model';
import { marketOf, patchPanel, setLinkMarket, setPanelMarket, targetChart } from '../workspace/store';
import { tl } from '../lib/i18n';
import { RotationChart } from '../components/RotationChart';

// Loaded when first shown: its table, maths and styles are this view's alone.
const SectorSeason = lazy(() => import('./SectorSeason'));

interface Group {
  kind: 'sector' | 'industry' | 'theme';
  name: string;
  sector: string | null;
  markets: string[];
  advancing: number;
  declining: number;
  change: number;
  above50: number | null;
  ret1m: number | null;
  ret3m: number | null;
  vs_nifty3m: number | null;
  rs: number | null;
}

const FRESH_MS = 10 * 60_000;
let held: { at: number; answer: Promise<[Group[], Map<string, Health>]> } | null = null;

function load(): Promise<[Group[], Map<string, Health>]> {
  if (held && Date.now() - held.at < FRESH_MS) return held.answer;
  const json = async (url: string) => {
    const res = await fetch(url);
    const body = await res.json();
    if (!res.ok) throw new Error(body.error || `the server answered ${res.status}`);
    return body;
  };
  const answer = Promise.all([json('/api/sectors?exchange=nse'), json('/api/stock-health?exchange=nse')]).then(([s, h]) => [s.groups as Group[], new Map((h.stocks as Health[]).map((x) => [x.market, x]))] as [Group[], Map<string, Health>]);
  held = { at: Date.now(), answer };
  answer.catch(() => (held = null));
  return answer;
}

type Metric = SectorsPanelState['metric'];
const METRICS: { id: Metric; label: string; tip: string; scale: number }[] = [
  { id: 'change', label: '1D', tip: 'The day’s average change, each stock weighed alike', scale: 3 },
  { id: 'ret1m', label: '1M', tip: 'The average return over a month', scale: 12 },
  { id: 'vs_nifty3m', label: '3M vs NIFTY', tip: 'The average 3-month return less NIFTY 50’s, in points', scale: 20 },
  { id: 'above50', label: '>50D', tip: 'The share of its stocks above their 50-day average (50% is neutral)', scale: 50 },
];

const valueOf = (g: Group, m: Metric): number | null => (m === 'above50' ? (g.above50 === null ? null : g.above50 - 50) : g[m]);
const fmt = (g: Group, m: Metric): string => {
  const v = g[m];
  if (v === null) return '–';
  return m === 'above50' ? `${v.toFixed(0)}%` : `${v > 0 ? '+' : ''}${v.toFixed(m === 'change' ? 2 : 1)}${m === 'vs_nifty3m' ? ' pts' : '%'}`;
};
/** Green for up, red for down, stronger the further from nothing, up to the metric's scale. */
const tint = (v: number | null, scale: number) => {
  if (v === null) return 'var(--surface-2)';
  const k = Math.min(1, Math.abs(v) / scale);
  return `color-mix(in oklab, ${v >= 0 ? 'var(--bull-fill)' : 'var(--bear-fill)'} ${Math.round(12 + k * 58)}%, var(--surface-2))`;
};

export function SectorsPanel(props: { panel: SectorsPanelState }) {
  const [tick, setTick] = createSignal(0);
  const [data] = createResource(tick, () => load());
  const failed = () => (data.error ? String((data.error as Error)?.message ?? data.error) : null);
  const got = () => (data.error ? undefined : data());
  const metric = () => METRICS.find((m) => m.id === props.panel.metric) ?? METRICS[0]!;
  const tiles = createMemo(() => {
    const m = props.panel.metric;
    return (got()?.[0] ?? []).filter((g) => g.kind === props.panel.view).sort((a, b) => (valueOf(b, m) ?? -1e9) - (valueOf(a, m) ?? -1e9));
  });
  const chosen = createMemo(() => tiles().find((g) => g.name === props.panel.chosen) ?? null);
  const stocks = createMemo(() => {
    const g = chosen();
    const health = got()?.[1];
    if (!g || !health) return [];
    return g.markets.map((m) => health.get(m)).filter((h): h is Health => !!h).sort((a, b) => b.change - a.change);
  });
  const open = (market: string) => {
    if (props.panel.link) return setLinkMarket(props.panel.link, market);
    const chart = targetChart();
    if (chart) setPanelMarket(chart.id, market);
  };
  const pct = (v: number | null | undefined, d = 1) => (v === null || v === undefined ? '–' : `${v > 0 ? '+' : ''}${v.toFixed(d)}%`);

  return (
    <div class="panelcol sx">
      <div class="toolbar">
        <Show when={!props.panel.season}>
        <Segmented
          items={[
            { id: 'sector', label: tl('Sectors'), tip: 'NSE’s 22 sectors' },
            { id: 'industry', label: tl('Industries'), tip: 'The industries of the Screener and StockEdge lists' },
            { id: 'theme', label: tl('Themes'), tip: '37 themes across sectors: Defence, Railways, Renewables, PSU, Banks, Capital Markets, EMS, Electrification, Infrastructure, Housing, EV, Hospitals, FMCG, Sugar & Ethanol and more (assets/sectors/themes.csv)' },
          ]}
          value={props.panel.view}
          onChange={(view) => patchPanel(props.panel.id, { view, chosen: '' })}
        />
        </Show>
        <Show when={!props.panel.rotation && !props.panel.season}>
          <Segmented items={METRICS.map((m) => ({ id: m.id, label: m.label, tip: m.tip }))} value={props.panel.metric} onChange={(metric) => patchPanel(props.panel.id, { metric })} />
        </Show>
        <button class="tb" classList={{ on: !!props.panel.rotation }} data-tip="Sector rotation: which groups are leading, weakening, lagging or improving against NIFTY, with their last 6 weeks’ path" onClick={() => patchPanel(props.panel.id, { rotation: !props.panel.rotation || undefined, season: undefined })}>
          {tl('Rotation')}
        </button>
        <button class="tb" classList={{ on: !!props.panel.season }} data-tip="Seasonality: how each sector, industry, theme or NSE sector index did every year, quarter and month, ranked against the others, NIFTY 50 underneath" onClick={() => patchPanel(props.panel.id, { season: !props.panel.season || undefined, rotation: undefined })}>
          {tl('Seasonality')}
        </button>
        <span class="spacer" />
        <button
          class="iconbtn"
          data-tip="Ask the server again"
          aria-label={tl('Refresh')}
          onClick={() => {
            held = null;
            setTick((n) => n + 1);
          }}
        >
          <Icon name="reset" size={13} />
        </button>
      </div>
      <Show when={props.panel.season}>
        <Suspense fallback={<div class="empty">{tl('Loading')}</div>}>
          <SectorSeason panel={props.panel} refresh={tick()} onOpen={open} />
        </Suspense>
      </Show>
      <Show when={props.panel.rotation}>
        <Show when={props.panel.view !== 'industry'} fallback={<div class="empty">{tl('Rotation is drawn for Sectors and Themes: 190 industries would be unreadable.')}</div>}>
          <RotationChart kind={props.panel.view as 'sector' | 'theme'} names={(got()?.[0] ?? []).filter((g) => g.kind === props.panel.view).map((g) => g.name)} onOpen={open} />
        </Show>
      </Show>
      <div class="sc-list" style={{ display: props.panel.rotation || props.panel.season ? 'none' : undefined }}>
        <Show when={!failed()} fallback={<div class="empty warn">{tl('Sectors not loaded:')} {failed()}</div>}>
          <Show when={got()} fallback={<div class="empty">{tl('Reading the sectors')}</div>}>
            <div class="sx-grid">
              <For each={tiles()}>
                {(g) => (
                  <button class="sx-tile" classList={{ on: chosen()?.name === g.name }} style={{ '--tile': tint(valueOf(g, props.panel.metric), metric().scale) }} onClick={() => patchPanel(props.panel.id, { chosen: chosen()?.name === g.name ? '' : g.name })} onDblClick={() => open(groupIndexOf(g.kind as 'sector' | 'theme' | 'industry', g.name))} data-tip={`Double-click: chart its index · ${g.name}${g.sector ? ` · ${g.sector}` : ''} · ${g.markets.length} stocks · ${g.advancing} up, ${g.declining} down · 1M ${pct(g.ret1m)} · 3M vs NIFTY ${g.vs_nifty3m === null ? '–' : `${g.vs_nifty3m.toFixed(1)} pts`} · ${g.above50 === null ? '–' : g.above50.toFixed(0)}% above the 50-day · median RS ${g.rs ?? '–'}`}>
                    <span class="sx-name">{g.name}</span>
                    <b class="sx-val">{fmt(g, props.panel.metric)}</b>
                    <span class="sx-sub">
                      {g.markets.length} · <span class="up">{g.advancing}↑</span> <span class="down">{g.declining}↓</span>
                    </span>
                  </button>
                )}
              </For>
            </div>
            <Show when={chosen()}>
              {(g) => (
                <>
                  <div class="gn-sub sx-chosen">
                    <span>
                      {g().name} · {stocks().length} {tl('stocks, best day first')}
                    </span>
                    <Show when={g().name}>
                      <button class="tb" data-tip="Chart this group's equal-weight index since 2018 on the linked chart (or double-click its tile); vs NIFTY there shows its strength against the market" onClick={() => open(groupIndexOf(g().kind as 'sector' | 'theme' | 'industry', g().name))}>
                        <Icon name="path" size={12} />
                        <span>{tl('Chart its index')}</span>
                      </button>
                    </Show>
                  </div>
                  <div class="sx-row sx-head">
                    <span>{tl('Stock')}</span>
                    <span>{tl('Day')}</span>
                    <span>1M</span>
                    <span>3M</span>
                    <span>RS</span>
                    <span>{tl('Trend')}</span>
                  </div>
                  <For each={stocks()}>
                    {(h) => (
                      <div class="sx-row" classList={{ active: marketOf(props.panel) === h.market }} onClick={() => open(h.market)}>
                        <span class="sym">
                          <MarketLogo market={h.market} size={13} />
                          <span class="name">{symbolOf(h.market)}</span>
                        </span>
                        <span class="num r" classList={{ bull: h.change > 0, bear: h.change < 0 }}>{pct(h.change, 2)}</span>
                        <span class="num r" classList={{ bull: (h.ret1m ?? 0) > 0, bear: (h.ret1m ?? 0) < 0 }}>{pct(h.ret1m)}</span>
                        <span class="num r" classList={{ bull: (h.ret3m ?? 0) > 0, bear: (h.ret3m ?? 0) < 0 }}>{pct(h.ret3m)}</span>
                        <span class="num r">{h.rs ?? '–'}</span>
                        <span class={`hd-trend ${h.template ? 'strong' : h.sma200 === null ? 'unknown' : h.close > h.sma200 ? 'up' : 'weak'}`}>{h.template ? tl('Strong') : h.sma200 === null ? '–' : h.close > h.sma200 ? tl('Uptrend') : tl('Weak')}</span>
                      </div>
                    )}
                  </For>
                </>
              )}
            </Show>
          </Show>
        </Show>
      </div>
    </div>
  );
}
