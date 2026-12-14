/**
 * Premade stock screens: every screen the server runs over the newest day's
 * NSE or BSE stocks (bins/server screens.rs), one at a time, its rule written
 * under it. A row opens its stock on the linked chart, or the chart last used.
 */
import { createEffect, createMemo, createResource, createSignal, For, onCleanup, Show } from 'solid-js';
import { Segmented } from '../components/controls';
import { formatVolume } from '../lib/format';
import { Icon } from '../lib/icons';
import { MarketLogo } from '../lib/exchanges';
import { symbolOf } from '../lib/markets';
import type { ScreenerPanelState } from '../workspace/model';
import { marketOf, patchPanel, setLinkMarket, setPanelMarket, targetChart } from '../workspace/store';
import { tl } from '../lib/i18n';

export interface ScreenHit {
  market: string;
  ticker: string;
  name: string | null;
  close: number;
  change: number;
  volume: number;
  vol_ratio: number;
  rs: number | null;
  note: string;
  sector?: string;
  /** Top Picks only (bins/server screens.rs `Pick`). */
  pick?: { score: number; parts: [string, number, number][]; tags: string[]; stop: number; risk: number; why: string };
}

export interface Screen {
  id: string;
  group: string;
  name: string;
  about: string;
  hits: ScreenHit[];
  /** A word on the market (Top Picks). */
  market?: string;
}

interface Screens {
  exchange: string;
  asOf: number;
  screens: Screen[];
}

/** One answer an exchange, shared by every screener panel, asked again after this long. */
const FRESH_MS = 10 * 60_000;
const held = new Map<string, { at: number; answer: Promise<Screens> }>();

export async function screensOf(exchange: string): Promise<Screens> {
  const kept = held.get(exchange);
  if (kept && Date.now() - kept.at < FRESH_MS) return kept.answer;
  const answer = fetch(`/api/screens?exchange=${exchange}`).then(async (res) => {
    const body = (await res.json()) as Screens | { error?: string };
    if (!res.ok || !('screens' in body)) throw new Error(('error' in body && body.error) || `the server answered ${res.status}`);
    return body;
  });
  held.set(exchange, { at: Date.now(), answer });
  answer.catch(() => held.delete(exchange));
  return answer;
}

type SortKey = 'screen' | 'change' | 'vol_ratio' | 'rs' | 'close';

export function ScreenerPanel(props: { panel: ScreenerPanelState }) {
  const [aboutOpen, setAboutOpen] = createSignal(false);
  const [tick, setTick] = createSignal(0);
  const [data] = createResource(
    () => [props.panel.exchange, tick()] as const,
    ([exchange]) => screensOf(exchange),
  );
  // A resource that failed throws when read: everything below reads it through this, which does not.
  const got = () => (data.error ? undefined : data());
  const failed = () => (data.error ? String((data.error as Error)?.message ?? data.error) : null);
  // Still being built on the server: asked again each minute until it is.
  createEffect(() => {
    if (!failed()) return;
    const again = setTimeout(() => setTick((n) => n + 1), 60_000);
    onCleanup(() => clearTimeout(again));
  });
  const [sort, setSort] = createSignal<SortKey>('screen');
  const screen = createMemo(() => {
    const list = got()?.screens ?? [];
    return list.find((s) => s.id === props.panel.screen) ?? list[0];
  });
  const groups = createMemo(() => {
    const out = new Map<string, Screen[]>();
    for (const s of got()?.screens ?? []) out.set(s.group, [...(out.get(s.group) ?? []), s]);
    return [...out];
  });
  const [sector, setSector] = createSignal('');
  // Every sector any screen found a stock in today, so the list is the same whichever screen is open.
  const sectorsHere = createMemo(() => [...new Set((got()?.screens ?? []).flatMap((s) => s.hits.map((h) => h.sector)).filter((s): s is string => !!s))].sort());
  const hits = createMemo(() => {
    const list = (screen()?.hits ?? []).filter((h) => !sector() || h.sector === sector());
    const key = sort();
    if (key !== 'screen') list.sort((a, b) => (b[key] ?? -1) - (a[key] ?? -1));
    return list;
  });
  const asOf = () => {
    const at = got()?.asOf;
    return at ? new Date(at).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' }) : '';
  };

  const open = (market: string) => {
    if (props.panel.link) return setLinkMarket(props.panel.link, market);
    const chart = targetChart();
    if (chart) setPanelMarket(chart.id, market);
  };
  const head = (key: SortKey, label: string, tip: string) => (
    <button class="sc-sort" classList={{ on: sort() === key }} data-tip={tip} onClick={() => setSort(sort() === key ? 'screen' : key)}>
      {label}
    </button>
  );

  return (
    <div class="panelcol sc">
      <div class="toolbar">
        <Segmented
          items={[
            { id: 'nse', label: 'NSE', tip: 'NSE stocks' },
            { id: 'bse', label: 'BSE', tip: 'BSE stocks' },
          ]}
          value={props.panel.exchange}
          onChange={(exchange) => patchPanel(props.panel.id, { exchange })}
        />
        <button class="tb" classList={{ on: screen()?.id === 'top-picks' }} data-tip="Top Picks: the day’s best 15, scored on RS, earnings, setup, demand and sector together (NSE)" onClick={() => patchPanel(props.panel.id, { screen: 'top-picks', exchange: 'nse' })}>
          ★ {tl('Top Picks')}
        </button>
        <select class="sc-pick" value={screen()?.id ?? ''} onChange={(e) => patchPanel(props.panel.id, { screen: e.currentTarget.value })} aria-label={tl('Screen')}>
          <For each={groups()}>
            {([group, list]) => (
              <optgroup label={group}>
                <For each={list}>{(s) => <option value={s.id}>{`${s.name} (${s.hits.length})`}</option>}</For>
              </optgroup>
            )}
          </For>
        </select>
        <Show when={sectorsHere().length}>
          <select class="sc-pick sc-sector" value={sector()} onChange={(e) => setSector(e.currentTarget.value)} aria-label={tl('Sector')} data-tip="Only this sector’s stocks">
            <option value="">{tl('All sectors')}</option>
            <For each={sectorsHere()}>{(s) => <option value={s}>{s}</option>}</For>
          </select>
        </Show>
        <span class="spacer" />
        <Show when={asOf()}>
          <span class="sc-asof" data-tip="The trading day the screens ran on: after each evening's Bhavcopy">{asOf()}</span>
        </Show>
        <button
          class="iconbtn"
          data-tip="Ask the server again"
          aria-label={tl('Refresh')}
          onClick={() => {
            held.delete(props.panel.exchange);
            setTick((n) => n + 1);
          }}
        >
          <Icon name="reset" size={13} />
        </button>
      </div>
      <Show when={screen()}>
        {(s) => (
          <p class="sc-about" classList={{ open: aboutOpen() }} data-tip={aboutOpen() ? undefined : s().about} onClick={() => setAboutOpen((v) => !v)} title={aboutOpen() ? 'Click to fold' : undefined}>
            <span class="sc-about-more">{aboutOpen() ? '▾' : '▸'}</span> {s().about}
          </p>
        )}
      </Show>
      <Show when={screen()?.market}>{(m) => <p class="sc-market" classList={{ warn: /under its 50 and 200|careful|choosy/.test(m()) }}>{m()}</p>}</Show>
      <div class="sc-list">
        <Show when={!failed()} fallback={<div class="empty warn">{tl('Screens not loaded:')} {failed()}</div>}>
          <Show when={got()} fallback={<div class="empty">{tl('Reading the screens')}</div>}>
            <div class="sc-head">
              <span>{tl('Stock')}</span>
              {head('close', tl('Close'), 'Sort by price')}
              {head('change', tl('Chg%'), 'Sort by the day’s change')}
              {head('vol_ratio', tl('Vol×'), 'Sort by volume over its 50-day average')}
              {head('rs', 'RS', 'Sort by relative strength, 1 to 99: the year’s weighted performance ranked among all liquid stocks')}
              <span class="sc-note-h">{tl('Why')}</span>
            </div>
            <For each={hits()} fallback={<div class="empty">{tl('No stock passes this screen today.')}</div>}>
              {(h) => (
                <div class="sc-row" classList={{ active: marketOf(props.panel) === h.market }} data-tip={h.name ?? h.ticker} onClick={() => open(h.market)}>
                  <span class="sym">
                    <MarketLogo market={h.market} size={13} />
                    <span class="name">{symbolOf(h.market)}</span>
                  </span>
                  <span class="num r">{h.close.toFixed(2)}</span>
                  <span class="num r" classList={{ bull: h.change > 0, bear: h.change < 0 }}>
                    {h.change > 0 ? '+' : ''}
                    {h.change.toFixed(2)}%
                  </span>
                  <span class="num r" data-tip={`${formatVolume(h.volume)} shares`}>
                    {h.vol_ratio.toFixed(1)}×
                  </span>
                  <span class="num r" classList={{ bull: (h.rs ?? 0) >= 80 }}>{h.rs ?? '–'}</span>
                  <span class="sc-note">{h.note}</span>
                  <Show when={h.pick}>
                    {(p) => (
                      <div class="sc-pk">
                        <div class="sc-score" data-tip={`Score ${p().score} of 100`}>
                          <i style={{ width: `${p().score}%` }} />
                          <b>{p().score.toFixed(0)}</b>
                        </div>
                        <For each={p().tags}>{(t) => <span class={`sc-tag sc-tag-${t.toLowerCase().replace(/[^a-z]+/g, '-')}`}>{tl(t)}</span>}</For>
                        <For each={p().parts}>
                          {([name, got, of]) => (
                            <span class="sc-part" data-tip={`${name}: ${got} of ${of}`}>
                              {tl(name)} <b classList={{ bull: got >= of * 0.7, bear: got <= of * 0.2 }}>{got.toFixed(0)}</b>
                              <span class="dim">/{of}</span>
                            </span>
                          )}
                        </For>
                        <span class="sc-stop" data-tip="A stop under the last 5 days’ lows, or 1.5× ATR under the close, whichever is nearer; the risk is how far that is">
                          {tl('Stop')} <b>{p().stop.toFixed(2)}</b> <span class="bear">−{p().risk.toFixed(1)}%</span>
                        </span>
                        <span class="sc-why dim">{p().why}</span>
                      </div>
                    )}
                  </Show>
                </div>
              )}
            </For>
          </Show>
        </Show>
      </div>
    </div>
  );
}
