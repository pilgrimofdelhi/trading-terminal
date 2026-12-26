/**
 * Premade stock screens: every screen the server runs over the newest day's
 * NSE or BSE stocks (bins/server screens.rs), one at a time, its rule written
 * under it. A row opens its stock on the linked chart, or the chart last used.
 * While the market is open the owner's lists are of today so far (lib/live-market):
 * the rows on screen are kept and only their figures change; nothing is saved or
 * alerted from them but what the owner clicks.
 */
import { createMemo, createResource, createSignal, For, Show } from 'solid-js';
import { Portal } from 'solid-js/web';
import { Segmented } from '../components/controls';
import { formatVolume } from '../lib/format';
import { Icon } from '../lib/icons';
import { MarketLogo } from '../lib/exchanges';
import { symbolOf } from '../lib/markets';
import { addDatedSection, datedName, listDay, shortlistText } from '../lib/screen-export';
import { toast } from '../lib/toasts';
import type { ScreenerPanelState } from '../workspace/model';
import { listOf, setList, watchPanels } from '../workspace/watch';
import { FlagMark } from '../components/FlagMark';
import { doc, marketOf, patchPanel, setLinkMarket, setPanelMarket, targetChart } from '../workspace/store';
import { tl } from '../lib/i18n';
import { useFeed } from '../lib/live-market';
import { screensFeed } from '../lib/market-feeds';
import { KeyedFor } from '../components/KeyedFor';
import { MarketNote } from '../components/MarketNote';
import { useDismiss } from '../lib/dismiss';
import { errorText } from '../lib/api';
import { csvQuality, hiddenNote, qualityOfScreen, qualityShown } from '../lib/quality';
import { HowQuality, QualityCell } from '../components/QualityParts';
import { SmoothCell, SmoothFilterButton } from '../components/Smoothness';
import { keeps, smoothFilter, type Smoothness } from '../lib/smoothness';

export interface ScreenHit {
  market: string;
  ticker: string;
  name: string | null;
  close: number;
  change: number;
  volume: number;
  vol_ratio: number;
  rs: number | null;
  smooth?: Smoothness;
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

type SortKey = 'screen' | 'change' | 'vol_ratio' | 'rs' | 'close' | 'quality' | 'smooth' | 'six';

export function ScreenerPanel(props: { panel: ScreenerPanelState }) {
  const [aboutOpen, setAboutOpen] = createSignal(false);
  const feed = useFeed(() => screensFeed(props.panel.exchange));
  const got = feed.value;
  const failed = feed.failed;
  /** The session is open and the list is of today so far. */
  const live = () => !!feed.live()?.open;
  /** The open screen is one a stock can pass only because the day is young. */
  const early = () => live() && !!screen() && feed.live()!.early.includes(screen()!.id);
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
  // Setup quality (lib/quality): the owner's NSE screens, shown only when the check found it helps.
  const [quality] = createResource(
    () => (props.panel.exchange === 'nse' && screen()?.id) || null,
    async (id) => ({ id, head: await qualityOfScreen(id) }),
  );
  // The open screen's own: while another screen's is read, the last one's figures (by market) must not show against it.
  const qual = () => {
    const got = quality.error ? null : quality.latest;
    return got && got.id === screen()?.id && props.panel.exchange === 'nse' ? got.head : null;
  };
  const qOn = () => qualityShown(qual());
  const [sector, setSector] = createSignal('');
  // Every sector any screen found a stock in today, so the list is the same whichever screen is open.
  const sectorsHere = createMemo(() => [...new Set((got()?.screens ?? []).flatMap((s) => s.hits.map((h) => h.sector)).filter((s): s is string => !!s))].sort());
  // A sector this exchange's screens do not have (chosen on NSE, then BSE picked) filters nothing, as its picker shows.
  const shownSector = () => (sectorsHere().includes(sector()) ? sector() : '');
  const inSector = createMemo(() => (screen()?.hits ?? []).filter((h) => !shownSector() || h.sector === shownSector()));
  const six = () => smoothFilter().six;
  const hits = createMemo(() => {
    const list = inSector().filter((h) => keeps(smoothFilter(), h.smooth));
    const key = sort();
    if (key === 'quality') {
      const rows = qual()?.rows ?? {};
      list.sort((a, b) => (rows[b.market]?.q ?? -1) - (rows[a.market]?.q ?? -1));
    } else if (key === 'smooth' || key === 'six') {
      const of = (h: ScreenHit) => (key === 'six' ? h.smooth?.six : h.smooth?.score) ?? -1;
      list.sort((a, b) => of(b) - of(a));
    } else if (key !== 'screen') list.sort((a, b) => (b[key] ?? -1) - (a[key] ?? -1));
    return list;
  });
  const asOf = () => {
    const at = got()?.asOf;
    return at ? new Date(at).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' }) : '';
  };
  /** When the server built them, in Mumbai's time: `15 Dec, 16:12`. */
  const builtAt = () => {
    const at = got()?.builtAt;
    return at ? new Date(at).toLocaleString('en-IN', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit', hour12: false, timeZone: 'Asia/Kolkata' }) : '';
  };

  // ---------------------------------------------------------------- out of the screener
  /** The tickers shown, in the order shown. */
  const tickers = () => hits().map((h) => h.ticker?.trim() || symbolOf(h.market));
  const copy = async () => {
    const list = tickers();
    if (list.length === 0) return toast({ tone: 'warn', title: tl('Nothing to copy'), body: tl('No stock passes this screen today.') }, 5000);
    try {
      await navigator.clipboard.writeText(shortlistText(list));
      toast({ tone: 'info', title: `Copied ${list.length} stock${list.length === 1 ? '' : 's'} — paste into Trade Plan`, body: tl('Trade Plan → Paste shortlist') }, 5000);
    } catch {
      toast({ tone: 'warn', title: tl('Could not copy'), body: tl('The browser did not allow the clipboard.') }, 6000);
    }
  };
  /** The list a screen is saved to: the one shown by the watchlist linked with this panel, else an unlinked one's, else the first's; a flag list's panel saves to the first list. */
  const watchlist = () => {
    const panels = watchPanels();
    const p = panels.find((w) => props.panel.link && w.link === props.panel.link) ?? panels.find((w) => !w.link) ?? panels[0];
    return p ? (listOf(p) ?? doc.watch.lists[0]) : undefined;
  };
  /** The name being edited before a save, or null when not saving. */
  const [naming, setNaming] = createSignal<string | null>(null);
  const startSave = () => {
    const s = screen();
    const at = got()?.asOf;
    if (!s || !at) return;
    if (hits().length === 0) return toast({ tone: 'warn', title: tl('Nothing to save'), body: tl('No stock passes this screen today.') }, 5000);
    if (!watchlist()) return toast({ tone: 'warn', title: tl('No watchlist open'), body: tl('Open a Watchlist panel first.') }, 6000);
    setNaming(datedName(listDay(at, live(), Date.now()), s.name));
  };
  const save = (wanted: string) => {
    const list = watchlist();
    setNaming(null);
    if (!list || !wanted.trim()) return;
    const r = addDatedSection(list.items, wanted, hits().map((h) => h.market));
    if (r.added === 0 && r.items.length === list.items.length) {
      return toast({ tone: 'warn', title: tl('Watchlist full'), body: tl('A watchlist holds 200 items: remove some first.') }, 6000);
    }
    setList(list.id, r.items, list.collapsed.filter((n) => n !== r.name));
    const notes = [r.kept ? `${r.kept} already in other sections stayed there` : '', r.dropped ? `${r.dropped} did not fit (200 at most)` : ''].filter(Boolean).join('; ');
    toast({ tone: 'info', title: `${r.added} stock${r.added === 1 ? '' : 's'} saved to ${list.name} › ${r.name}`, body: notes ? `${notes}.` : tl('A new section at the end of the watchlist.') }, 8000);
  };

  // ---------------------------------------------------------------- export: pictures to share, or a CSV
  /** The export menu's place, under its button (the toolbar clips what overflows it), or null when shut. */
  const [exportAt, setExportAt] = createSignal<{ right: number; top: number } | null>(null);
  const exportOpen = () => exportAt() !== null;
  const [exporting, setExporting] = createSignal(false);
  useDismiss(exportOpen, () => setExportAt(null));
  const exportAs = async (kind: 'png' | 'csv') => {
    setExportAt(null);
    const s = screen();
    if (!s || exporting()) return;
    setExporting(true);
    try {
      const m = await import('../lib/sheet-export');
      const ask = { exchange: props.panel.exchange, screen: s.id, markets: feed.live() ? null : hits().map((h) => h.market), quality: csvQuality(qual()) };
      const done = await (kind === 'png' ? m.exportImages(ask) : m.exportCsv(ask));
      const what = kind === 'csv' ? 'CSV saved' : done.files === 1 ? 'Picture saved' : `${done.files} pictures saved`;
      toast({ tone: 'info', title: what, body: `${s.name}: ${done.stocks} stock${done.stocks === 1 ? '' : 's'}${ask.markets ? '' : ', as of the last close'}.` }, 5000);
    } catch (e) {
      toast({ tone: 'warn', title: tl('Not exported'), body: errorText(e) }, 7000);
    } finally {
      setExporting(false);
    }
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
          <KeyedFor each={groups()} by={(g) => g[0]}>
            {(g) => (
              <optgroup label={g()[0]}>
                <KeyedFor each={g()[1]} by={(s) => s.id}>
                  {(s) => (
                    <option value={s().id} selected={s().id === screen()?.id}>
                      {`${s().name} (${s().hits.length})`}
                    </option>
                  )}
                </KeyedFor>
              </optgroup>
            )}
          </KeyedFor>
        </select>
        <Show when={sectorsHere().length}>
          <select class="sc-pick sc-sector" value={shownSector()} onChange={(e) => setSector(e.currentTarget.value)} aria-label={tl('Sector')} data-tip="Only this sector’s stocks">
            <option value="">{tl('All sectors')}</option>
            <For each={sectorsHere()}>{(s) => <option value={s} selected={s === shownSector()}>{s}</option>}</For>
          </select>
        </Show>
        <SmoothFilterButton hidden={inSector().length - hits().length} column />
        <span class="spacer" />
        <MarketNote feed={feed} exchange={props.panel.exchange} lead={asOf()} tip={`The trading day the screens ran on${builtAt() && !feed.live() ? `, built ${builtAt()} IST` : ''}.`} after={builtAt() ? `built ${builtAt()}` : undefined} />
        <button class="iconbtn" data-tip="Copy these stocks’ tickers (as filtered and sorted) for the Trade Plan’s Paste shortlist" aria-label={tl('Copy tickers')} disabled={!hits().length} onClick={() => void copy()}>
          <Icon name="copy" size={13} />
        </button>
        <button class="iconbtn" classList={{ on: naming() !== null }} data-tip="Save these stocks as a new dated section of your watchlist, named for the day they are for: the next trading day after an end-of-day screen" aria-label={tl('Save as watchlist')} disabled={!hits().length} onClick={() => (naming() === null ? startSave() : setNaming(null))}>
          <Icon name="plus" size={13} />
        </button>
        <button
          class="iconbtn sc-exp"
          classList={{ on: exportOpen() }}
          data-tip={feed.live() ? 'Export this screen as of the last close: pictures to share, or a CSV. Live lists are not exported' : 'Export this list: pictures to share, or a CSV'}
          aria-label={tl('Export')}
          aria-haspopup="menu"
          aria-expanded={exportOpen()}
          disabled={!hits().length || exporting()}
          onPointerDown={(e) => exportOpen() && e.stopPropagation()}
          onClick={(e) => {
            const r = e.currentTarget.getBoundingClientRect();
            setExportAt(exportOpen() ? null : { right: Math.max(4, innerWidth - r.right), top: r.bottom + 2 });
          }}
        >
          <Icon name="download" size={13} />
        </button>
        <Show when={exportAt()}>
          {(at) => (
            <Portal>
              <div class="menu sc-exp-menu" role="menu" style={{ position: 'fixed', right: `${at().right}px`, top: `${at().top}px` }} onPointerDown={(e) => e.stopPropagation()}>
                <button role="menuitem" onClick={() => void exportAs('png')}>
                  {tl('Picture (PNG)')}
                  <span class="dim">{!feed.live() && hits().length > 25 ? `${Math.ceil(hits().length / 25)} ${tl('pages')}` : ''}</span>
                </button>
                <button role="menuitem" onClick={() => void exportAs('csv')}>
                  {tl('Spreadsheet (CSV)')}
                </button>
              </div>
            </Portal>
          )}
        </Show>
        <button
          class="iconbtn"
          data-tip="Ask the server again"
          aria-label={tl('Refresh')}
          onClick={() => {
            feed.refresh();
          }}
        >
          <Icon name="reset" size={13} />
        </button>
      </div>
      <Show when={naming() !== null}>
        <form
          class="scx-save"
          onSubmit={(e) => {
            e.preventDefault();
            save(String(new FormData(e.currentTarget).get('name') ?? ''));
          }}
        >
          <span class="dim">{tl('Watchlist section')}</span>
          <input
            class="dinput scx-name"
            name="name"
            value={naming()!}
            maxLength={40}
            aria-label={tl('Section name')}
            ref={(el) => queueMicrotask(() => (el.focus(), el.select()))}
            onKeyDown={(e) => e.key === 'Escape' && setNaming(null)}
          />
          <button class="tb" type="submit">{tl('Save')}</button>
          <button class="tb" type="button" onClick={() => setNaming(null)}>{tl('Cancel')}</button>
        </form>
      </Show>
      <Show when={screen()}>
        {(s) => (
          <p class="sc-about" classList={{ open: aboutOpen() }} data-tip={aboutOpen() ? undefined : s().about} onClick={() => setAboutOpen((v) => !v)} title={aboutOpen() ? 'Click to fold' : undefined}>
            <span class="sc-about-more">{aboutOpen() ? '▾' : '▸'}</span> {s().about}
          </p>
        )}
      </Show>
      <Show when={early()}>
        <p class="mkt-hint">{tl('May drop out by the close: a stock can pass this rule just because the day is young.')}</p>
      </Show>
      <Show when={screen()?.market}>{(m) => <p class="sc-market" classList={{ warn: /under its 50 and 200|careful|choosy/.test(m()) }}>{m()}</p>}</Show>
      <Show when={hiddenNote(qual())}>
        {(n) => (
          <div class="sc-qnote">
            <span>{n()}</span>
            <HowQuality head={qual()} />
          </div>
        )}
      </Show>
      <div class="sc-list" classList={{ 'sc-q': qOn(), 'sc-six': six() }}>
        <Show when={!failed()} fallback={<div class="empty warn">{tl('Screens not loaded:')} {failed()}</div>}>
          <Show when={got()} fallback={<div class="empty">{tl('Reading the screens')}</div>}>
            <div class="sc-head">
              <span>{tl('Stock')}</span>
              {head('close', live() ? tl('Price') : tl('Close'), 'Sort by price')}
              {head('change', tl('Chg%'), 'Sort by the day’s change')}
              {head('vol_ratio', tl('Vol×'), live() ? 'Sort by today’s volume so far over the 50-day average of whole days' : 'Sort by volume over its 50-day average')}
              {head('rs', 'RS', 'Sort by relative strength, 1 to 99: the year’s weighted performance ranked among all liquid stocks')}
              {head('smooth', tl('Smooth'), 'Sort by Smoothness, 0 to 100: how steadily it moved over the last year. 100 is a clean grind, 0 whips up and down; ↓ after a stock that fell')}
              <Show when={six()}>{head('six', '6M', 'Sort by Smoothness over the last six months alone')}</Show>
              <Show when={qOn()}>{head('quality', tl('Quality'), `Sort by setup quality: how often setups like this one reached +2× a normal move before −1× in the past${live() ? ', as of the last close' : ''} (the average: ${Math.round(qual()?.baseRate ?? 0)}%)`)}</Show>
              <span class="sc-note-h">{tl('Why')}</span>
            </div>
            <KeyedFor each={hits()} by={(h) => h.market} fallback={<div class="empty">{inSector().length ? tl('Every stock here is choppy or not rising: “Hide choppy” hides them.') : live() ? tl('No stock passes this screen so far today.') : tl('No stock passes this screen today.')}</div>}>
              {(h) => (
                <div class="sc-row" classList={{ active: marketOf(props.panel) === h().market }} data-tip={h().name ?? h().ticker} onClick={() => open(h().market)}>
                  <span class="sym">
                    <MarketLogo market={h().market} size={13} />
                    <span class="name">{symbolOf(h().market)}</span>
                    <FlagMark market={h().market} quiet />
                  </span>
                  <span class="num r">{h().close.toFixed(2)}</span>
                  <span class="num r" classList={{ bull: h().change > 0, bear: h().change < 0 }}>
                    {h().change > 0 ? '+' : ''}
                    {h().change.toFixed(2)}%
                  </span>
                  <span class="num r" data-tip={`${formatVolume(h().volume)} shares`}>
                    {h().vol_ratio.toFixed(1)}×
                  </span>
                  <span class="num r" classList={{ bull: (h().rs ?? 0) >= 80 }}>{h().rs ?? '–'}</span>
                  <SmoothCell of={h().smooth} />
                  <Show when={six()}>
                    <SmoothCell of={h().smooth} six />
                  </Show>
                  <Show when={qOn()}>
                    <QualityCell row={qual()?.rows[h().market]} base={qual()?.baseRate ?? null} />
                  </Show>
                  <span class="sc-note">{h().note}</span>
                  <Show when={h().pick}>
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
            </KeyedFor>
          </Show>
        </Show>
      </div>
    </div>
  );
}
