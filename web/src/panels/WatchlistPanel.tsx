/**
 * Markets worth a glance: last price, the day's change and volume, streamed.
 * Clicking a row drives the linked group, or the last chart used. The list never
 * reorders itself — knowing where each symbol sits is the point of a fixed
 * column — but it can be split into sections, flagged and dragged into order.
 *
 * Change and volume are the current daily candle's: since 00:00 UTC, not a
 * rolling 24 hours, which is what exchange tickers report.
 *
 * A row opens on what the page last knew, a visit before if need be, faded
 * until its stream speaks; the price then glows the way it moved, fading out
 * once it rests.
 */
import { batch, createEffect, createResource, createSignal, For, onCleanup, onMount, Show } from 'solid-js';
import { pointerDrag } from '../lib/drag';
import { createStore } from 'solid-js/store';
import { mobile, setOverlay } from '../app/ui';
import { call } from '../engine/client';
import { dayOf, lastOf, watchDay, type Day } from '../lib/day-feed';
import { catalog, type Catalog } from '../lib/api';
import { useDismiss } from '../lib/dismiss';
import { formatPct, formatVolume, marketPrice, priceDecimals } from '../lib/format';
import { Icon } from '../lib/icons';
import { kindLabel, MarketLogo } from '../lib/exchanges';
import { parseMarket, symbolOf, venueLabel } from '../lib/markets';
import { blockOf, FLAG_COLORS, FLAGS, freshName, isSection, move, readRows, ROW_LIMITS, SECTION_NAME_MAX, sectionEnd, sectionName, sectionStops, type WatchPart } from '../lib/watchlist';
import { gridOf, headsOf, marketsUnder, rowsInView, shownColumns, WATCH_PARTS } from '../lib/watchlist-view';
import type { WatchlistPanelState } from '../workspace/model';
import { doc, marketOf, patchPanel, setLinkMarket, setPanelMarket, targetChart, timeframeOf } from '../workspace/store';
import { tl, tlf } from '../lib/i18n';
import { sparkOf, sparkPath } from '../lib/sparks';
import { healthOf } from '../lib/stock-info';
import type { Health } from '../lib/holdings';
import { screensOf } from './ScreenerPanel';

interface Row {
  last: number;
  /** The daily candle's, once one has arrived. */
  day: Day | null;
  /** Figures from before this page's stream: the catalogue's, or a visit before. */
  stale: boolean;
  /** The way the price last moved, while it is still moving: 1 up, -1 down. */
  move: number;
}

interface Drag {
  from: number;
  label: string;
  x: number;
  y: number;
  /** Where it would land, as an index into the list; null where it would not move. */
  to: number | null;
  lineY: number;
}

/** How long the pointer rests on a row before its market is fetched. */
const HOVER_MS = 120;

/** How long a price glows after its last move. */
const GLOW_MS = 600;

/** How far a press travels before it is a drag rather than a click. */
const DRAG_PX = 4;

export function WatchlistPanel(props: { panel: WatchlistPanelState }) {
  const id = props.panel.id;
  const [rows, setRows] = createStore<Record<string, Row>>({});
  // Indian stocks' RS, distance from the year's high and Top Picks tag, from the server's daily build.
  const [health] = createResource(async () => {
    const [nse, bse] = await Promise.all([healthOf('nse').catch(() => new Map<string, Health>()), healthOf('bse').catch(() => new Map<string, Health>())]);
    return new Map([...bse, ...nse]);
  });
  const [picks] = createResource(async () => {
    const s = await screensOf('nse').catch(() => null);
    return new Map((s?.screens.find((x) => x.id === 'top-picks')?.hits ?? []).map((h) => [h.market, h.pick?.tags ?? []]));
  });
  const healthOfRow = (m: string) => (health.error ? undefined : health()?.get(m));
  const tagsOf = (m: string) => (picks.error ? undefined : picks()?.get(m));
  const [products, setProducts] = createSignal<Catalog | null>(null);
  const [menu, setMenu] = createSignal<{ x: number; y: number; item: string | null } | null>(null);
  const [editing, setEditing] = createSignal<string | null>(null);
  const [drag, setDrag] = createSignal<Drag | null>(null);
  /** The columns-and-rows menu, where it opens. */
  const [setup, setSetup] = createSignal<{ x: number; y: number } | null>(null);
  const [width, setWidth] = createSignal(Infinity);
  let list!: HTMLDivElement;
  let root!: HTMLDivElement;

  useDismiss(menu, () => setMenu(null));
  useDismiss(setup, () => setSetup(null));
  catalog().then(setProducts, () => {});

  const items = () => props.panel.markets;
  const markets = () => items().filter((m) => !isSection(m));
  const collapsed = () => props.panel.collapsed ?? [];
  const flags = () => props.panel.flags ?? {};
  /** A section being dragged: every section shows folded meanwhile, so it
   *  moves among their headers as a market moves among rows. */
  const [folding, setFolding] = createSignal(false);
  const folded = () => (folding() ? items().filter(isSection).map(sectionName) : collapsed());
  const heads = () => headsOf(items());

  // Columns and rows: what the owner switched off, then what the panel's width leaves room for.
  const hidden = () => props.panel.hide ?? [];
  const on = (part: WatchPart) => !hidden().includes(part);
  const cols = () => shownColumns(hidden(), width());
  const has = (c: string) => (cols() as string[]).includes(c);
  const limit = () => readRows(props.panel.rows);
  const togglePart = (part: WatchPart) => patchPanel(id, { hide: on(part) ? [...hidden(), part] : hidden().filter((x) => x !== part) });
  onMount(() => {
    const ro = new ResizeObserver(() => setWidth(root.clientWidth));
    ro.observe(root);
    onCleanup(() => ro.disconnect());
  });

  // Seed the price from the catalogue so rows are not blank until the first tick.
  createEffect(() => {
    const c = products();
    if (!c) return;
    for (const m of markets()) {
      const p = c.byMarket.get(m);
      if (p?.lastPrice != null && !rows[m]) setRows(m, { last: p.lastPrice, day: null, stale: true, move: 0 });
    }
  });

  // One daily-candle stream per market, kept while the market stays listed.
  const subs = new Map<string, () => void>();
  const glows = new Map<string, ReturnType<typeof setTimeout>>();
  const update = (m: string, day: Day) => {
    const was = rows[m]?.last;
    const move = was == null || day.close === was ? (rows[m]?.move ?? 0) : day.close > was ? 1 : -1;
    setRows(m, { last: day.close, day, stale: false, move });
    if (move === 0 || day.close === was) return;
    clearTimeout(glows.get(m));
    glows.set(m, setTimeout(() => setRows(m, 'move', 0), GLOW_MS));
  };
  createEffect(() => {
    const want = new Set(markets());
    for (const [m, off] of subs) {
      if (!want.has(m)) {
        off();
        subs.delete(m);
      }
    }
    for (const m of want) {
      if (!subs.has(m)) {
        // What the page already knows, so a panel mounted afresh shows numbers
        // at once rather than dashes until the market trades again.
        const known = dayOf(m);
        const last = lastOf(m);
        if (last) setRows(m, { last: last.close, day: known ?? null, stale: !last.live, move: 0 });
        // Off a phone, the price follows every trade as a chart's does; a phone keeps to the lighter candle.
        subs.set(m, watchDay(m, (day) => update(m, day), !mobile()));
      }
    }
  });
  onCleanup(() => {
    for (const off of subs.values()) off();
    subs.clear();
    for (const t of glows.values()) clearTimeout(t);
  });

  /** A market under the pointer is fetched before it is clicked. */
  let hoverTimer: ReturnType<typeof setTimeout> | undefined;
  const asked = new Set<string>();
  const warm = (market: string) => {
    clearTimeout(hoverTimer);
    const chart = targetChart();
    if (!chart || asked.has(market)) return;
    hoverTimer = setTimeout(() => {
      asked.add(market);
      void call('prefetch', { market, timeframe: timeframeOf(chart) }).catch(() => asked.delete(market));
    }, HOVER_MS);
  };
  onCleanup(() => clearTimeout(hoverTimer));

  const current = (): string | null => {
    if (props.panel.link) return doc.links[props.panel.link].market;
    const chart = targetChart();
    return chart ? marketOf(chart) : null;
  };

  const open = (market: string) => {
    if (props.panel.link) {
      setLinkMarket(props.panel.link, market);
      return;
    }
    const chart = targetChart();
    if (chart) setPanelMarket(chart.id, market);
  };

  // The row now open — stepped to with the arrow keys or opened elsewhere — is
  // scrolled into view in its own section.
  createEffect(() => {
    const m = current();
    if (!m) return;
    requestAnimationFrame(() => list?.querySelector<HTMLElement>(`.wl-row[data-item="${CSS.escape(m)}"]`)?.scrollIntoView({ block: 'nearest' }));
  });

  const changePct = (r: Row | undefined): number | null => (r?.day ? ((r.last - r.day.open) / r.day.open) * 100 : null);
  const digits = (market: string, last: number) => products()?.byMarket.get(market)?.priceDecimals ?? priceDecimals(last);

  // ------------------------------------------------------------ editing the list

  const setFlag = (market: string, color: string | null) => {
    const next = { ...flags() };
    if (color && next[market] !== color) next[market] = color;
    else delete next[market];
    patchPanel(id, { flags: next });
  };

  const remove = (item: string) => {
    if (isSection(item)) {
      // The section goes; its symbols stay, in the section above.
      patchPanel(id, { markets: items().filter((m) => m !== item), collapsed: collapsed().filter((n) => n !== sectionName(item)) });
      return;
    }
    const next = { ...flags() };
    delete next[item];
    patchPanel(id, { markets: items().filter((m) => m !== item), flags: next });
  };

  /** A new section above `before` (the end by default), named at once. */
  const addSection = (before: string | null) => {
    const name = freshName(items());
    const list = [...items()];
    const at = before === null ? list.length : list.indexOf(before);
    list.splice(at === -1 ? list.length : at, 0, `#${name}`);
    patchPanel(id, { markets: list });
    setEditing(name);
  };

  const rename = (from: string, to: string) => {
    setEditing(null);
    const name = to.trim().slice(0, SECTION_NAME_MAX);
    if (!name || name === from || items().includes(`#${name}`)) return;
    patchPanel(id, {
      markets: items().map((m) => (m === `#${from}` ? `#${name}` : m)),
      collapsed: collapsed().map((n) => (n === from ? name : n)),
    });
  };

  const toggle = (name: string) => {
    const c = collapsed();
    patchPanel(id, { collapsed: c.includes(name) ? c.filter((n) => n !== name) : [...c, name] });
  };

  const addSymbol = (at: number) => setOverlay({ kind: 'symbol', panelId: id, initial: '', at });

  // ------------------------------------------------------------ dragging

  let press: { from: number; x: number; y: number; started: boolean } | null = null;
  let dragged = false;

  /** Where a drop at `y` (viewport) lands, and where the line for it goes in the list. */
  const dropAt = (from: number, y: number): { to: number | null; lineY: number } => {
    const box = list.getBoundingClientRect();
    // Rows scrolled out of their section's view are not places to drop.
    const inView = (el: HTMLElement) => {
      const r = el.getBoundingClientRect();
      const b = (el.closest('.wl-rows') ?? list).getBoundingClientRect();
      return r.top + r.height / 2 > b.top && r.top + r.height / 2 < b.bottom;
    };
    const els = [...list.querySelectorAll<HTMLElement>('[data-item]')].filter(inView);
    const [start, end] = blockOf(items(), from);
    const bottom = els.length ? els[els.length - 1]!.getBoundingClientRect().bottom : box.top;
    const landing = (to: number, edge: number) => ({ to: to >= start && to <= end ? null : to, lineY: edge - box.top + list.scrollTop });
    // A section carries its markets, so it lands between whole sections, never
    // among another's rows. Every section is folded while it moves, so the
    // places it may land are rows on screen, chosen as a market's are: the
    // first whose middle is below the pointer.
    if (isSection(items()[from]!)) {
      for (const to of sectionStops(items())) {
        const r = els.find((el) => el.dataset.item === items()[to])?.getBoundingClientRect();
        if (r && y < r.top + r.height / 2) return landing(to, r.top);
      }
      return landing(items().length, bottom);
    }
    let to = items().length;
    let edge = bottom;
    for (const el of els) {
      const r = el.getBoundingClientRect();
      if (y < r.top + r.height / 2) {
        to = items().indexOf(el.dataset.item!);
        edge = r.top;
        break;
      }
    }
    return landing(to, edge);
  };

  const onMove = (e: PointerEvent) => {
    if (!press) return;
    if (!press.started) {
      if (Math.hypot(e.clientX - press.x, e.clientY - press.y) < DRAG_PX) return;
      press.started = true;
      setMenu(null);
      if (isSection(items()[press.from]!)) setFolding(true);
    }
    // Near an edge, the section under the pointer, else the list, scrolls to reach rows out of view.
    const section = (document.elementFromPoint(e.clientX, e.clientY) as HTMLElement | null)?.closest<HTMLElement>('.wl-rows');
    const edge = (el: HTMLElement, pad: number) => {
      const box = el.getBoundingClientRect();
      const step = e.clientY < box.top + pad ? -8 : e.clientY > box.bottom - pad ? 8 : 0;
      const before = el.scrollTop;
      el.scrollTop += step;
      return el.scrollTop !== before;
    };
    if (!(section && edge(section, 14))) edge(list, 20);
    const item = items()[press.from]!;
    setDrag({ from: press.from, label: isSection(item) ? sectionName(item).toUpperCase() : symbolOf(item), x: e.clientX, y: e.clientY, ...dropAt(press.from, e.clientY) });
  };

  let unfollow = () => {};
  const onUp = () => {
    unfollow();
    const d = drag();
    if (press?.started) {
      dragged = true;
      // The click this release makes is not a click on the row.
      setTimeout(() => (dragged = false));
    }
    press = null;
    batch(() => {
      setDrag(null);
      setFolding(false);
      if (d && d.to !== null) patchPanel(id, { markets: move(items(), d.from, d.to) });
    });
  };

  const onDown = (e: PointerEvent, item: string) => {
    if (e.button !== 0 || editing() !== null || (e.target as HTMLElement).closest('button, input')) return;
    press = { from: items().indexOf(item), x: e.clientX, y: e.clientY, started: false };
    unfollow = pointerDrag(onMove, onUp);
  };
  onCleanup(onUp);

  const openMenu = (e: MouseEvent, item: string | null) => {
    e.preventDefault();
    e.stopPropagation();
    setMenu({ x: Math.min(e.clientX, innerWidth - 210), y: Math.min(e.clientY, innerHeight - 240), item });
  };

  const run = (f: () => void) => () => {
    setMenu(null);
    f();
  };

  /** Rows that would move with the drag under way. */
  const moving = (item: string): boolean => {
    const d = drag();
    if (!d) return false;
    const [start, end] = blockOf(items(), d.from);
    const i = items().indexOf(item);
    return i >= start && i < end;
  };

  const sectionCount = (item: string) => {
    const i = items().indexOf(item);
    return sectionEnd(items(), i) - i - 1;
  };

  /** A section's header row: folds on a click, renames on a double click. */
  const headerOf = (item: string) => (
    <div
      class="wl-section"
      data-item={item}
      classList={{ dragging: moving(item) }}
      onPointerDown={(e) => onDown(e, item)}
      onClick={() => !dragged && editing() === null && toggle(sectionName(item))}
      onDblClick={() => setEditing(sectionName(item))}
      onContextMenu={(e) => openMenu(e, item)}
    >
      <span class="chev" classList={{ shut: collapsed().includes(sectionName(item)) }}>
        <Icon name="chevron" size={11} stroke={2.2} />
      </span>
      <Show when={editing() === sectionName(item)} fallback={<span class="name">{sectionName(item)}</span>}>
        <input
          class="wl-rename"
          value={sectionName(item)}
          maxLength={SECTION_NAME_MAX}
          ref={(el) =>
            setTimeout(() => {
              el.focus();
              el.select();
            })
          }
          onClick={(e) => e.stopPropagation()}
          onBlur={(e) => rename(sectionName(item), e.currentTarget.value)}
          onKeyDown={(e) => {
            e.stopPropagation();
            if (e.key === 'Enter') e.currentTarget.blur();
            if (e.key === 'Escape') {
              e.currentTarget.value = sectionName(item);
              e.currentTarget.blur();
            }
          }}
        />
      </Show>
      <span class="dim num">{sectionCount(item)}</span>
    </div>
  );

  /** A market's row. */
  const rowOf = (item: string) => (
    <div
      class="wl-row"
      data-item={item}
      classList={{ active: item === current(), dragging: moving(item) }}
      data-tip={[`${symbolOf(item)} · ${venueLabel(item)}`, ...(healthOfRow(item) ? [`RS ${healthOfRow(item)!.rs ?? '–'}`, `${((1 - healthOfRow(item)!.close / healthOfRow(item)!.high52) * 100).toFixed(1)}% under the 52-week high`] : []), ...(tagsOf(item)?.length ? [`Top Pick: ${tagsOf(item)!.join(', ')}`] : [])].join(' · ')}
      onPointerDown={(e) => onDown(e, item)}
      onPointerEnter={() => warm(item)}
      onPointerLeave={() => clearTimeout(hoverTimer)}
      onClick={() => !dragged && open(item)}
      onContextMenu={(e) => openMenu(e, item)}
    >
      <Show when={flags()[item]}>{(c) => <span class="flag" style={{ background: FLAG_COLORS[c()] }} />}</Show>
      <span class="sym">
        {/* The mark and name first; the kind and screen tags after, each shown whole or not at all (styles.css). */}
        <span class="wl-id">
          <MarketLogo market={item} size={13} />
          <span class="name">{symbolOf(item)}</span>
        </span>
        <span class="wl-marks">
          <Show when={on('kind')}>
            <span class="kind">{kindLabel(item)}</span>
          </Show>
          <For each={on('tags') ? (tagsOf(item) ?? []) : []}>{(t) => <span class={`sc-tag wl-tag sc-tag-${t.toLowerCase().replace(/[^a-z]+/g, '-')}`}>{t === 'Breakout-ready' ? 'BO' : t}</span>}</For>
        </span>
      </span>
      <Show when={has('spark')}>
        {(() => {
          const [line] = createResource(() => item, sparkOf);
          const xs = () => (line.error ? [] : (line() ?? []));
          return (
            <svg class="wl-spark" viewBox="0 0 46 14" preserveAspectRatio="none" aria-hidden="true">
              <path d={sparkPath(xs(), 46, 14)} classList={{ up: xs().length > 1 && xs().at(-1)! >= xs()[0]!, down: xs().length > 1 && xs().at(-1)! < xs()[0]! }} />
            </svg>
          );
        })()}
      </Show>
      <Show when={has('last')}>
        <span class="num r muted last" classList={{ stale: rows[item]?.stale, up: rows[item]?.move === 1, down: rows[item]?.move === -1 }}>
          {rows[item] ? marketPrice(item, rows[item]!.last, digits(item, rows[item]!.last)) : '—'}
        </span>
      </Show>
      <Show when={has('chg')}>
        <span class="num r chg" classList={{ stale: rows[item]?.stale, bull: (changePct(rows[item]) ?? 0) > 0, bear: (changePct(rows[item]) ?? 0) < 0, dim: changePct(rows[item]) === null }}>
          {formatPct(changePct(rows[item]))}
        </span>
      </Show>
      <Show when={has('vol')}>
        <Show
          when={healthOfRow(item)}
          fallback={
            <span class="num r vol muted" classList={{ stale: rows[item]?.stale }}>
              {formatVolume(rows[item]?.day?.volume)}
            </span>
          }
        >
          {(x) => (
            <span class="num r vol" classList={{ bull: (x().rs ?? 0) >= 80, muted: (x().rs ?? 0) < 80 }}>
              {x().rs ?? '–'}
            </span>
          )}
        </Show>
      </Show>
      <button
        class="x"
        data-tip="Remove from the watchlist"
        onClick={(e) => {
          e.stopPropagation();
          remove(item);
        }}
      >
        <Icon name="close" size={10} stroke={2.4} />
      </button>
    </div>
  );

  return (
    <div class="panelcol wl" ref={root} classList={{ plain: props.panel.fade === false }} style={{ '--wl-cols': gridOf(cols()) }}>
      <div class="toolbar">
        <span class="caps" style={{ padding: '0 4px' }}>
          {tl('Watchlist')}
        </span>
        <span class="dim">{markets().length}</span>
        <span class="spacer" />
        <button
          class="iconbtn"
          classList={{ on: !!setup() }}
          data-tip="Columns and rows per section"
          aria-label={tl('Columns and rows per section')}
          onPointerDown={(e) => e.stopPropagation()}
          onClick={(e) => {
            const box = e.currentTarget.getBoundingClientRect();
            setMenu(null);
            setSetup(setup() ? null : { x: Math.max(4, Math.min(box.right - 210, innerWidth - 214)), y: box.bottom + 2 });
          }}
        >
          <Icon name="menu" size={13} />
        </button>
        <button class="iconbtn" data-tip="Add a section" onClick={() => addSection(null)}>
          <Icon name="section" size={13} />
        </button>
        <button class="iconbtn" data-tip="Add a market" onClick={() => addSymbol(items().length)}>
          <Icon name="plus" size={13} />
        </button>
      </div>
      <div class="scroll wl-list" ref={list} onContextMenu={(e) => openMenu(e, null)}>
        <div class="wl-head">
          <span>{tl('Symbol')}</span>
          <Show when={has('spark')}>
            <span class="r spark-h" data-tip="Indian stocks and indices: the last month’s daily closes">
              1M
            </span>
          </Show>
          <Show when={has('last')}>
            <span class="r">{tl('Last')}</span>
          </Show>
          <Show when={has('chg')}>
            <span class="r chg" data-tip="Change since the day's open, 00:00 UTC">
              {tl('Chg%')}
            </span>
          </Show>
          <Show when={has('vol')}>
            <span class="r vol" data-tip="Crypto: volume since 00:00 UTC, in the base coin. Indian stocks: RS rating, 1–99 (80 and up leads)">
              {tl('Vol')}/RS
            </span>
          </Show>
        </div>
        <For each={heads()}>
          {(head) => {
            const under = () => marketsUnder(items(), head, folded());
            return (
              <>
                <Show when={head !== ''}>{headerOf(head)}</Show>
                <Show when={under().length > 0}>
                  <div class="wl-rows" style={{ 'max-height': `calc(${rowsInView(under().length, limit())} * var(--wl-rh))` }}>
                    <For each={under()}>{(item) => rowOf(item)}</For>
                  </div>
                </Show>
              </>
            );
          }}
        </For>
        <Show when={items().length === 0}>
          <div class="empty">{tl('Empty. Add a market with + above.')}</div>
        </Show>
        <Show when={drag()?.to != null}>
          <div class="wl-drop" style={{ top: `${Math.max(0, drag()!.lineY - 1)}px` }} />
        </Show>
      </div>
      <Show when={setup()}>
        {(at) => (
          <div class="menu wl-menu wl-setup" style={{ position: 'fixed', left: `${at().x}px`, top: `${at().y}px` }} onPointerDown={(e) => e.stopPropagation()} onContextMenu={(e) => e.preventDefault()}>
            <div class="menu-head">{tl('Columns')}</div>
            <button class="wl-check" disabled role="menuitemcheckbox" aria-checked="true">
              <i class="wl-box on">
                <Icon name="check" size={10} stroke={2.6} />
              </i>
              <span>{tl('Symbol')}</span>
              <span class="dim">{tl('always')}</span>
            </button>
            <For each={WATCH_PARTS}>
              {(p) => (
                <button class="wl-check" role="menuitemcheckbox" aria-checked={on(p.id)} onClick={() => togglePart(p.id)}>
                  <i class="wl-box" classList={{ on: on(p.id) }}>
                    <Show when={on(p.id)}>
                      <Icon name="check" size={10} stroke={2.6} />
                    </Show>
                  </i>
                  <span>{tl(p.label)}</span>
                </button>
              )}
            </For>
            <div class="menu-head">{tl('Rows per section')}</div>
            <div class="group wl-limits">
              <For each={ROW_LIMITS}>
                {(n) => (
                  <button classList={{ cur: limit() === n }} aria-pressed={limit() === n} onClick={() => patchPanel(id, { rows: n })}>
                    {n === 0 ? tl('All') : n}
                  </button>
                )}
              </For>
            </div>
            <hr />
            <button onClick={() => patchPanel(id, { fade: props.panel.fade === false })}>
              {tl('Price glow')}
              <span class="dim">{props.panel.fade === false ? tl('plain') : tl('fading')}</span>
            </button>
          </div>
        )}
      </Show>
      <Show when={drag()}>
        {(d) => (
          <div class="wl-ghost" style={{ left: `${d().x + 12}px`, top: `${d().y - 10}px` }}>
            {tl(d().label)}
          </div>
        )}
      </Show>
      <Show when={menu()}>
        {(m) => {
          const item = m().item;
          const at = item === null ? items().length : items().indexOf(item);
          const anyFlag = Object.keys(flags()).length > 0;
          return (
            <div class="menu wl-menu" style={{ position: 'fixed', left: `${m().x}px`, top: `${m().y}px` }} onPointerDown={(e) => e.stopPropagation()} onContextMenu={(e) => e.preventDefault()}>
              <Show when={item !== null && !isSection(item)}>
                <div class="wl-flags">
                  <For each={FLAGS}>
                    {(c) => (
                      <button
                        class="swatch"
                        classList={{ on: flags()[item!] === c }}
                        style={{ '--flag': FLAG_COLORS[c] }}
                        data-tip={flags()[item!] === c ? 'Unflag' : tlf('Flag {0}', c)}
                        aria-label={tlf('Flag {0}', c)}
                        onClick={run(() => setFlag(item!, c))}
                      />
                    )}
                  </For>
                </div>
                <Show when={flags()[item!]}>
                  <button onClick={run(() => setFlag(item!, null))}>
                    {tl('Unflag')} {symbolOf(item!)}
                  </button>
                </Show>
              </Show>
              <Show when={anyFlag}>
                <button onClick={run(() => patchPanel(id, { flags: {} }))}>{tl('Unflag all symbols')}</button>
              </Show>
              <Show when={item !== null && !isSection(item) && anyFlag}>
                <hr />
              </Show>
              <Show when={item !== null && isSection(item)}>
                <button onClick={run(() => setEditing(sectionName(item!)))}>{tl('Rename section')}</button>
                <button onClick={run(() => toggle(sectionName(item!)))}>{collapsed().includes(sectionName(item!)) ? tl('Expand section') : tl('Collapse section')}</button>
              </Show>
              <button onClick={run(() => addSection(item))}>
                {tl('Add section')}
                <span class="dim">{item === null ? tl('at the end') : tl('above')}</span>
              </button>
              <button onClick={run(() => addSymbol(item !== null && isSection(item) ? sectionEnd(items(), at) : item === null ? at : at + 1))}>
                {tl('Add symbol…')}
                <span class="dim">{item !== null && isSection(item) ? tl('to this section') : item === null ? '' : tl('below')}</span>
              </button>
              <hr />
              <button onClick={run(() => setSetup({ x: m().x, y: m().y }))}>{tl('Columns and rows…')}</button>
              <button onClick={run(() => patchPanel(id, { fade: props.panel.fade === false }))}>
                {tl('Price glow')}
                <span class="dim">{props.panel.fade === false ? tl('plain') : tl('fading')}</span>
              </button>
              <Show when={item !== null}>
                <hr />
                <button onClick={run(() => remove(item!))}>{isSection(item!) ? tl('Remove section') : tlf('Remove {0}', symbolOf(item!))}</button>
              </Show>
            </div>
          );
        }}
      </Show>
    </div>
  );
}
