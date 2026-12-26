/**
 * Markets worth a glance: last price, the day's change and volume, streamed.
 * Clicking a row drives the linked group, or the last chart used.
 *
 * The panel shows one of the workspace's lists (lib/watch-store), picked in its
 * header, or a flag colour's list. It shows it in its sections, grouped by flag
 * colour, or as one plain list; filtered by flag; in its own order — sections
 * and rows dragged into place — or sorted by a column inside each group. Flags
 * and notes belong to the symbol, so they show in every list, the screener and
 * the chart. Rows are picked with Shift and Ctrl/Cmd, and the keys act on them
 * while the list has the focus (lib/watch-ops `watchKey`).
 *
 * Change and volume are the current daily candle's: since 00:00 UTC, not a
 * rolling 24 hours, which is what exchange tickers report.
 *
 * A row opens on what the page last knew, a visit before if need be, faded
 * until its stream speaks; the price then glows the way it moved, fading out
 * once it rests.
 */
import { Menu, MenuGroup, MenuItem } from '../components/Menu';
import { popMenu } from '../lib/pop-menu';
import { ask } from '../lib/ask';
import { batch, createEffect, createMemo, createResource, createSignal, For, lazy, onCleanup, onMount, Show } from 'solid-js';
import { createStore } from 'solid-js/store';
import { pointerDrag } from '../lib/drag';
import { isTypingTarget, mobile, panelSteps, setOverlay } from '../app/ui';
import { call } from '../engine/client';
import { dayOf, lastOf, watchDay, type Day } from '../lib/day-feed';
import { catalog, type Catalog } from '../lib/api';
import { useDismiss } from '../lib/dismiss';
import { formatPct, formatVolume, marketPrice, priceDecimals } from '../lib/format';
import { Icon } from '../lib/icons';
import { kindLabel, MarketLogo } from '../lib/exchanges';
import { symbolOf, venueLabel, stockExchange } from '../lib/markets';
import { blockOf, FLAG_COLORS, FLAGS, freshName, isSection, move, readRows, ROW_LIMITS, SECTION_NAME_MAX, sectionEnd, sectionName, sectionStops, type SortCol, type WatchPart, type WatchView, withoutSection } from '../lib/watchlist';
import { gridOf, rowsInView, shownColumns, WATCH_PARTS } from '../lib/watchlist-view';
import { addList, closeThen, deleteList, duplicateList, groupsOf, nextSort, rangeOf, readFilter, readSort, readView, renameList, shownOrder, SLOT_HOLD_MS, slotPicks, slotPress, stepFrom, UNFLAGGED, watchKey, without } from '../lib/watch-ops';
import { FlagMenu, menuUnder } from '../components/FlagMark';
import { FLAG_LIST, flagListColor, NOTE_MAX } from '../lib/watch-store';
import type { WatchlistPanelState } from '../workspace/model';
import { doc, marketOf, patchPanel, patchWatch, setLinkMarket, setPanelMarket, targetChart, timeframeOf } from '../workspace/store';
import { collapsedOf, flaggedWith, itemsOf, listOf, setList } from '../workspace/watch';
import { flagName, lastFlag, listName, setFlags, setNote } from '../workspace/watch-marks';
import { tl, tlf } from '../lib/i18n';
import { sparkOf, sparkPath } from '../lib/sparks';
import { useFeed } from '../lib/live-market';
import { healthFeed, screensFeed } from '../lib/market-feeds';
import './watchlist.css';

/** Import and export: loaded the first time either is opened. */
const WatchlistIO = lazy(() => import('../components/WatchlistIO'));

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

/** The views, each its own shape: groups apart, a flag, plain rows (not the columns button's table or Add a section's header). */
const VIEWS: readonly { id: WatchView; icon: 'viewSections' | 'flag' | 'viewFlat'; tip: string }[] = [
  { id: 'sections', icon: 'viewSections', tip: 'Sections: show the list as you arranged it' },
  { id: 'flag', icon: 'flag', tip: 'By flag: group by flag colour, with unflagged symbols last' },
  { id: 'flat', icon: 'viewFlat', tip: 'Flat: show one list without sections' },
];

const SORT_NAME: Record<SortCol, string> = { sym: 'Symbol', spark: '1M', last: 'Last', chg: 'Chg%', vol: 'Vol/RS' };

export function WatchlistPanel(props: { panel: WatchlistPanelState }) {
  const id = props.panel.id;
  const [rows, setRows] = createStore<Record<string, Row>>({});
  // Indian stocks' RS, distance from the year's high and Top Picks tag, from the server's daily build.
  // Read live while the market is open (lib/live-market), and only for the exchanges this list holds stocks of.
  const holds = (exchange: 'NSE' | 'BSE') => createMemo(() => itemsOf(props.panel).some((m) => stockExchange(m) === exchange));
  const [hasNse, hasBse] = [holds('NSE'), holds('BSE')];
  const nseHealth = useFeed(() => (hasNse() ? healthFeed('nse') : null));
  const bseHealth = useFeed(() => (hasBse() ? healthFeed('bse') : null));
  const screens = useFeed(() => (hasNse() ? screensFeed('nse') : null));
  const picks = createMemo(() => new Map((screens.value()?.screens.find((x) => x.id === 'top-picks')?.hits ?? []).map((h) => [h.market, h.pick?.tags ?? []])));
  const healthOfRow = (m: string) => nseHealth.value()?.get(m) ?? bseHealth.value()?.get(m);
  const tagsOf = (m: string) => picks().get(m);
  const [products, setProducts] = createSignal<Catalog | null>(null);
  const [menu, setMenu] = createSignal<{ x: number; y: number; item: string | null } | null>(null);
  const [editing, setEditing] = createSignal<string | null>(null);
  const [drag, setDrag] = createSignal<Drag | null>(null);
  /** The columns-and-rows menu, where it opens. */
  const [setup, setSetup] = createSignal<{ x: number; y: number } | null>(null);
  /** The list picker, where it opens. */
  const [picker, setPicker] = createSignal<{ x: number; y: number } | null>(null);
  /** A note being written, for which market, where. */
  const [noting, setNoting] = createSignal<{ market: string; x: number; y: number } | null>(null);
  /** The colours' names being edited, where. */
  const [naming, setNaming] = createSignal<{ x: number; y: number } | null>(null);
  /** The colour picker a row's flag slot opened: the row, where, and the slot to give the focus back to. */
  const [slotPick, setSlotPick] = createSignal<{ item: string; x: number; y: number; back: HTMLElement } | null>(null);
  /** The import or export dialog. */
  const [io, setIo] = createSignal<'import' | 'export' | null>(null);
  /** The flag filter's chips shown. */
  const [chips, setChips] = createSignal(false);
  /** A word on why a row will not drag, for a moment. */
  const [hint, setHint] = createSignal<string | null>(null);
  const [width, setWidth] = createSignal(Infinity);
  let list!: HTMLDivElement;
  let root!: HTMLDivElement;

  useDismiss(setup, () => setSetup(null));
  useDismiss(picker, () => setPicker(null));
  useDismiss(naming, () => setNaming(null));
  useDismiss(slotPick, () => setSlotPick(null));
  catalog().then(setProducts, () => {});

  // ------------------------------------------------------------ the list shown

  const flagColor = () => flagListColor(props.panel.listId);
  const shownList = () => listOf(props.panel);
  const items = () => itemsOf(props.panel);
  const markets = () => items().filter((m) => !isSection(m));
  const collapsed = () => collapsedOf(props.panel);
  const flags = () => doc.watch.flags;
  const notes = () => doc.watch.notes;
  /** A flag colour's list has no sections: its sections view is its flat one. */
  const view = (): WatchView => (flagColor() && readView(props.panel.view) !== 'flag' ? 'flat' : readView(props.panel.view));
  const filter = () => readFilter(props.panel.filter);
  const sort = () => readSort(props.panel.sort);
  /** Rows drag in the list's own order, its sections shown. */
  const canDrag = () => view() === 'sections' && !sort() && !flagColor();
  const setItems = (next: readonly string[], folded?: readonly string[]) => {
    const l = shownList();
    if (l) setList(l.id, next, folded);
  };

  /** A section being dragged: every section shows folded meanwhile, so it
   *  moves among their headers as a market moves among rows. */
  const [folding, setFolding] = createSignal(false);
  const folded = () => (folding() ? items().filter(isSection).map(sectionName) : collapsed());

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

  /** The month's change by market, from the sparklines, for sorting by it. */
  const [months, setMonths] = createStore<Record<string, number | null>>({});
  const monthOf = (m: string, xs: readonly number[]) => setMonths(m, xs.length > 1 && xs[0] ? ((xs.at(-1)! - xs[0]) / xs[0]) * 100 : null);
  createEffect(() => {
    if (sort()?.col !== 'spark') return;
    for (const m of markets()) if (!(m in months)) void sparkOf(m).then((xs) => monthOf(m, xs), () => {});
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

  const changePct = (r: Row | undefined): number | null => (r?.day ? ((r.last - r.day.open) / r.day.open) * 100 : null);
  const digits = (market: string, last: number) => products()?.byMarket.get(market)?.priceDecimals ?? priceDecimals(last);

  // ------------------------------------------------------------ groups, sorted and filtered

  const valueOf = (m: string, col: SortCol): number | string | null | undefined => {
    switch (col) {
      case 'sym':
        return symbolOf(m);
      case 'spark':
        return months[m];
      case 'last':
        return rows[m]?.last;
      case 'chg':
        return changePct(rows[m]);
      case 'vol':
        return healthOfRow(m)?.rs ?? rows[m]?.day?.volume;
    }
  };
  const groups = createMemo(() => groupsOf(view(), items(), flags(), { collapsed: folded(), filter: filter(), sort: sort(), value: valueOf }));
  const order = createMemo(() => shownOrder(groups()));

  // ------------------------------------------------------------ picking rows

  const [sel, setSel] = createSignal<ReadonlySet<string>>(new Set());
  const [cursor, setCursor] = createSignal<string | null>(null);
  let anchor: string | null = null;
  /** The row the keys start from: the one last clicked or stepped to, else the one open. */
  const here = () => {
    const c = cursor();
    return c && markets().includes(c) ? c : current();
  };
  /** What an action takes: the rows picked, else the row it was asked on, else the one the keys are on. */
  const targets = (item?: string | null): string[] => {
    if (item && !isSection(item) && !sel().has(item)) return [item];
    if (sel().size) return order().filter((m) => sel().has(m));
    const h = item ?? here();
    return h && markets().includes(h) ? [h] : [];
  };
  // Rows no longer listed leave the selection.
  createEffect(() => {
    const listed = new Set(markets());
    if ([...sel()].some((m) => !listed.has(m))) setSel(new Set([...sel()].filter((m) => listed.has(m))));
  });

  const reveal = (m: string | null) => {
    if (m) requestAnimationFrame(() => list?.querySelector<HTMLElement>(`.wl-row[data-item="${CSS.escape(m)}"]`)?.scrollIntoView({ block: 'nearest' }));
  };
  // The row now open — stepped to with the arrow keys or opened elsewhere — is
  // scrolled into view in its own group.
  createEffect(() => reveal(current()));

  const clickRow = (e: MouseEvent, item: string) => {
    if (dragged) return;
    if (e.shiftKey) {
      setSel(new Set(rangeOf(order(), anchor ?? here(), item)));
      setCursor(item);
      return;
    }
    if (e.metaKey || e.ctrlKey) {
      const next = new Set(sel());
      if (next.size === 0 && here() && here() !== item) next.add(here()!);
      if (next.has(item)) next.delete(item);
      else next.add(item);
      setSel(next);
      anchor = item;
      setCursor(item);
      return;
    }
    setSel(new Set<string>());
    anchor = item;
    setCursor(item);
    open(item);
  };

  /** Up or down a row, as shown, opening it; with `extend`, the selection grows to it instead. */
  const step = (by: number, extend = false): boolean => {
    const from = here();
    const next = stepFrom(order(), from, by);
    if (!next) return false;
    if (extend) {
      anchor ??= from ?? next;
      setSel(new Set(rangeOf(order(), anchor, next)));
    } else {
      setSel(new Set<string>());
      anchor = next;
      open(next);
    }
    setCursor(next);
    reveal(next);
    // Stepping from a row's flag slot, the focus goes along to the next row's.
    if ((document.activeElement as HTMLElement | null)?.classList.contains('wl-fslot')) requestAnimationFrame(() => list?.querySelector<HTMLElement>(`.wl-row[data-item="${CSS.escape(next)}"] .wl-fslot`)?.focus({ preventScroll: true }));
    return true;
  };
  // The arrow keys from a chart walk this list as it is shown.
  panelSteps.set(id, (by) => step(by));
  onCleanup(() => panelSteps.delete(id));

  // ------------------------------------------------------------ editing the list

  const flagRows = (ms: readonly string[], color: string | null) => setFlags(ms, color);

  // ------------------------------------------------------------ a row's flag slot, at its left edge (as on TradingView)

  /** The one slot the Tab key stops at: the row the keys are on, else the first shown. */
  const slotStop = () => {
    const h = here();
    return h && order().includes(h) ? h : (order()[0] ?? null);
  };
  const pickFor = (item: string, el: HTMLElement) => {
    setMenu(null);
    setSlotPick({ item, ...menuUnder(el), back: el });
  };
  let holdTimer: ReturnType<typeof setTimeout> | undefined;
  /** Set when a held press opened the picker: the click its release makes is not a flag. */
  let held = false;
  onCleanup(() => clearTimeout(holdTimer));
  const holdSlot = (e: PointerEvent, item: string) => {
    held = false;
    clearTimeout(holdTimer);
    if (e.button !== 0) return;
    const el = e.currentTarget as HTMLElement;
    const stop = () => {
      clearTimeout(holdTimer);
      for (const t of ['pointerup', 'pointercancel', 'pointerleave'] as const) el.removeEventListener(t, stop);
    };
    for (const t of ['pointerup', 'pointercancel', 'pointerleave'] as const) el.addEventListener(t, stop);
    holdTimer = setTimeout(() => {
      held = true;
      stop();
      pickFor(item, el);
    }, SLOT_HOLD_MS);
  };
  const pressSlot = (e: MouseEvent, item: string) => {
    if (held) {
      held = false;
      e.stopPropagation();
      return;
    }
    const p = slotPress(e, flags()[item], lastFlag());
    // Shift, Ctrl or Cmd: the row's own click, a range or one more row picked.
    if (p.kind === 'row') return;
    e.stopPropagation();
    if (p.kind === 'pick') return pickFor(item, e.currentTarget as HTMLElement);
    // A row among those picked flags them all, as the menu and the keys do.
    flagRows(targets(item), p.color);
    setCursor(item);
  };
  const slotTip = (item: string) => {
    const c = flags()[item];
    return c ? `${tl('Flag')}: ${flagName(c)}. ${tl('Click to remove it, or right-click to choose a colour.')}` : `${tlf('Flag {0}', flagName(lastFlag()))}. ${tl('Right-click to choose another colour.')}`;
  };

  /** Markets out of the list; a flag colour's list unflags them. */
  const removeMarkets = (ms: readonly string[]) => {
    if (ms.length === 0) return;
    if (flagColor()) return setFlags(ms, null);
    setItems(without(items(), ms));
    setSel(new Set<string>());
  };

  const remove = async (item: string): Promise<void> => {
    if (isSection(item)) {
      // A section is a list of its own: it goes with its symbols (flags and notes stay).
      const size = () => sectionEnd(items(), items().indexOf(item)) - items().indexOf(item) - 1;
      if (!items().includes(item)) return;
      if (size() > 0 && !(await ask(tlf('Delete the section “{0}” and its {1} symbols? Their flags and notes stay.', sectionName(item), size()), tl('Delete'), true))) return;
      // The list as it is now it is answered.
      const all = items();
      const at = all.indexOf(item);
      if (at === -1) return;
      setItems(withoutSection(all, at), collapsed().filter((c) => c !== sectionName(item)));
      setSel(new Set<string>());
      return;
    }
    removeMarkets([item]);
  };

  /** A new section above `before` (the end by default), named at once. */
  const addSection = (before: string | null) => {
    if (!shownList()) return;
    const name = freshName(items());
    const next = [...items()];
    const at = before === null ? next.length : next.indexOf(before);
    next.splice(at === -1 ? next.length : at, 0, `#${name}`);
    setItems(next);
    if (view() !== 'sections') patchPanel(id, { view: undefined });
    setEditing(name);
  };

  const rename = (from: string, to: string) => {
    setEditing(null);
    const name = to.trim().slice(0, SECTION_NAME_MAX);
    if (!name || name === from || items().includes(`#${name}`)) return;
    setItems(
      items().map((m) => (m === `#${from}` ? `#${name}` : m)),
      collapsed().map((n) => (n === from ? name : n)),
    );
  };

  const toggle = (name: string) => {
    const c = collapsed();
    setItems(items(), c.includes(name) ? c.filter((n) => n !== name) : [...c, name]);
  };

  const addSymbol = (at: number) => setOverlay({ kind: 'symbol', panelId: id, initial: '', at });
  /** Where a symbol added from the keys goes: under the row the keys are on, else at the end. */
  const addHere = () => {
    const h = here();
    const i = h ? items().indexOf(h) : -1;
    addSymbol(i === -1 || !canDrag() ? items().length : i + 1);
  };

  const editNote = (market: string | null, x?: number, y?: number) => {
    if (!market) return;
    const el = list?.querySelector<HTMLElement>(`.wl-row[data-item="${CSS.escape(market)}"]`)?.getBoundingClientRect();
    const px = x ?? (el ? el.left + 16 : innerWidth / 2 - 130);
    const py = y ?? (el ? el.bottom + 2 : innerHeight / 3);
    setNoting({ market, x: Math.max(4, Math.min(px, innerWidth - 268)), y: Math.max(4, Math.min(py, innerHeight - 150)) });
  };

  // ------------------------------------------------------------ the keys, while the list has the focus

  const onKey = (e: KeyboardEvent) => {
    const t = e.target as HTMLElement;
    if (isTypingTarget(t) || t.closest('.menu, .dialog, .wl-pop') || noting() || io()) return;
    const k = watchKey(e);
    if (!k) return;
    // Enter and Space press a button that has the focus.
    if ((k.kind === 'open' || e.key === ' ') && t.closest('button, [role="button"]')) return;
    if (k.kind === 'clear' && sel().size === 0) return;
    e.preventDefault();
    e.stopPropagation();
    switch (k.kind) {
      case 'step':
        step(k.step, k.extend);
        break;
      case 'open': {
        const h = here();
        if (h) open(h);
        break;
      }
      case 'flag':
        flagRows(targets(), k.color);
        break;
      case 'last-flag': {
        const ms = targets();
        const c = lastFlag();
        flagRows(ms, ms.every((m) => flags()[m] === c) ? null : c);
        break;
      }
      case 'remove':
        removeMarkets(targets());
        break;
      case 'note':
        editNote(targets()[0] ?? null);
        break;
      case 'add':
        addHere();
        break;
      case 'all':
        setSel(new Set(order()));
        break;
      case 'clear':
        setSel(new Set<string>());
        break;
    }
  };

  // ------------------------------------------------------------ dragging

  let press: { from: number; x: number; y: number; started: boolean; blocked: boolean } | null = null;
  let dragged = false;
  let hintTimer: ReturnType<typeof setTimeout> | undefined;
  const showHint = (text: string) => {
    setHint(text);
    clearTimeout(hintTimer);
    hintTimer = setTimeout(() => setHint(null), 3500);
  };
  onCleanup(() => clearTimeout(hintTimer));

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
      if (press.blocked) {
        const s = sort();
        showHint(
          s
            ? tlf('Sorted by {0}: click its header until the arrow goes to drag rows again', tl(SORT_NAME[s.col]))
            : flagColor()
              ? tl('A flag list keeps the order symbols were flagged in')
              : tl('Rows drag in the Sections view'),
        );
        return;
      }
      if (isSection(items()[press.from]!)) setFolding(true);
    }
    if (press.blocked) return;
    // Near an edge, the section under the pointer, else the list, scrolls to reach rows out of view.
    const section = (document.elementFromPoint(e.clientX, e.clientY) as HTMLElement | null)?.closest<HTMLElement>('.wl-rows');
    const edge = (el: HTMLElement, pad: number) => {
      const box = el.getBoundingClientRect();
      const by = e.clientY < box.top + pad ? -8 : e.clientY > box.bottom - pad ? 8 : 0;
      const before = el.scrollTop;
      el.scrollTop += by;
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
      if (d && d.to !== null) setItems(move(items(), d.from, d.to));
    });
  };

  const onDown = (e: PointerEvent, item: string) => {
    if (e.button !== 0 || editing() !== null || e.shiftKey || e.metaKey || e.ctrlKey || (e.target as HTMLElement).closest('button, input')) return;
    press = { from: items().indexOf(item), x: e.clientX, y: e.clientY, started: false, blocked: !canDrag() };
    unfollow = pointerDrag(onMove, onUp);
  };
  onCleanup(onUp);

  const openMenu = (e: MouseEvent, item: string | null) => {
    e.preventDefault();
    e.stopPropagation();
    // A right-click on a row not picked picks it alone.
    if (item && !isSection(item) && !sel().has(item)) setSel(new Set<string>());
    setMenu({ x: e.clientX, y: e.clientY, item });
  };

  /** A menu item's action, with the menu as it was when picked: closing it first ends its `<Show>`. */
  const run = (f: (at: { x: number; y: number; item: string | null }) => void) => closeThen(menu, () => setMenu(null), f);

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
  const headerOf = (item: string, shown: number) => (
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
      <span class="dim num">{filter().length && !collapsed().includes(sectionName(item)) ? `${shown}/${sectionCount(item)}` : sectionCount(item)}</span>
    </div>
  );

  /** A flag colour's group header, in the By flag view. */
  const flagHeader = (key: string, count: number) => {
    const c = key.slice(FLAG_LIST.length);
    return (
      <div class="wl-section wl-fgroup" data-group={key}>
        <i class="wl-dot" classList={{ none: c === UNFLAGGED }} style={{ '--flag': FLAG_COLORS[c] ?? 'transparent' }} />
        <span class="name">{c === UNFLAGGED ? tl('Unflagged') : flagName(c)}</span>
        <span class="dim num">{count}</span>
      </div>
    );
  };

  const tipOf = (item: string) => {
    const h = healthOfRow(item);
    return [
      `${symbolOf(item)} · ${venueLabel(item)}`,
      ...(flags()[item] ? [`${tl('Flag')}: ${flagName(flags()[item]!)}`] : []),
      ...(h ? [`RS ${h.rs ?? '–'}`, `${((1 - h.close / h.high52) * 100).toFixed(1)}% below its 52-week high`] : []),
      ...(tagsOf(item)?.length ? [`Top Pick: ${tagsOf(item)!.join(', ')}`] : []),
    ].join(' · ');
  };

  /** A market's row. */
  const rowOf = (item: string) => (
    <div
      class="wl-row"
      data-item={item}
      role="row"
      aria-selected={sel().has(item)}
      classList={{ active: item === current(), picked: sel().has(item), cursor: item === cursor() && sel().size > 0, dragging: moving(item) }}
      data-tip={tipOf(item)}
      onPointerDown={(e) => onDown(e, item)}
      onPointerEnter={() => warm(item)}
      onPointerLeave={() => clearTimeout(hoverTimer)}
      onClick={(e) => clickRow(e, item)}
      onContextMenu={(e) => openMenu(e, item)}
    >
      <button
        class="wl-fslot"
        classList={{ on: !!flags()[item] }}
        style={{ '--flag': flags()[item] ? FLAG_COLORS[flags()[item]!] : undefined }}
        tabIndex={item === slotStop() ? 0 : -1}
        data-tip={slotTip(item)}
        aria-label={slotTip(item)}
        aria-haspopup="menu"
        aria-pressed={!!flags()[item]}
        onPointerDown={(e) => holdSlot(e, item)}
        onClick={(e) => pressSlot(e, item)}
        onContextMenu={(e) => {
          e.preventDefault();
          e.stopPropagation();
          pickFor(item, e.currentTarget);
        }}
        onKeyDown={(e) => {
          if (!slotPicks(e)) return;
          e.preventDefault();
          e.stopPropagation();
          pickFor(item, e.currentTarget);
        }}
      >
        <i />
      </button>
      <span class="sym">
        {/* The mark and name first; the kind and screen tags after, each shown whole or not at all (styles.css). */}
        <span class="wl-id">
          <MarketLogo market={item} size={13} />
          <span class="name">{symbolOf(item)}</span>
          <Show when={notes()[item]}>
            {(n) => (
              <span class="wl-note" data-tip={n()} aria-label={`${tl('Note')}: ${n()}`}>
                <Icon name="comment" size={10} />
              </span>
            )}
          </Show>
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
          createEffect(() => line() && monthOf(item, xs()));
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
        data-tip={flagColor() ? 'Unflag' : 'Remove from the watchlist'}
        aria-label={flagColor() ? tl('Unflag') : tl('Remove from the watchlist')}
        onClick={(e) => {
          e.stopPropagation();
          remove(item);
        }}
      >
        <Icon name="close" size={10} stroke={2.4} />
      </button>
    </div>
  );

  /** A column's head: sorts by it, largest first, smallest first, then the list's order. */
  const sortHead = (col: SortCol, label: string, cls: string, tip: string) => (
    <button
      class={`wl-sh ${cls}`}
      classList={{ on: sort()?.col === col }}
      aria-sort={sort()?.col === col ? (sort()!.dir === 1 ? 'ascending' : 'descending') : 'none'}
      data-tip={`${tip}. ${tl('Click to sort by largest first, again for smallest first, and again for your own order.')}`}
      onClick={() => patchPanel(id, { sort: nextSort(sort(), col) })}
    >
      {label}
      <Show when={sort()?.col === col}>
        <span class="wl-arrow" aria-hidden="true">
          {sort()!.dir === 1 ? '▲' : '▼'}
        </span>
      </Show>
    </button>
  );

  const counts = createMemo(() => {
    const out: Record<string, number> = {};
    for (const m of markets()) {
      const c = flags()[m] ?? UNFLAGGED;
      out[c] = (out[c] ?? 0) + 1;
    }
    return out;
  });
  const toggleFilter = (c: string) => {
    const f = filter();
    const next = f.includes(c) ? f.filter((x) => x !== c) : [...f, c];
    patchPanel(id, { filter: next.length ? next : undefined });
  };

  const popAt = (el: HTMLElement, w: number) => {
    const box = el.getBoundingClientRect();
    return { x: Math.max(4, Math.min(box.left, innerWidth - w - 4)), y: box.bottom + 2 };
  };

  return (
    <div class="panelcol wl" ref={root} tabIndex={0} aria-label={tlf('Watchlist {0}', listName(props.panel.listId))} classList={{ plain: props.panel.fade === false }} style={{ '--wl-cols': gridOf(cols()) }} onKeyDown={onKey}>
      <div class="toolbar">
        <button
          class="wl-listbtn"
          classList={{ on: !!picker() }}
          aria-haspopup="listbox"
          data-tip="Open, create, rename, copy or delete a list, or import and export one"
          onPointerDown={(e) => e.stopPropagation()}
          onClick={(e) => setPicker(picker() ? null : popAt(e.currentTarget, 240))}
        >
          <Show when={flagColor()}>{(c) => <i class="wl-dot" style={{ '--flag': FLAG_COLORS[c()] }} />}</Show>
          <span class="wl-listname">{listName(props.panel.listId)}</span>
          <Icon name="chevron" size={10} />
        </button>
        <span class="dim">{markets().length}</span>
        <span class="spacer" />
        <div class="wl-views" role="group" aria-label={tl('View')}>
          <For each={VIEWS}>
            {(v) => (
              <button class="iconbtn" classList={{ on: view() === v.id }} aria-pressed={view() === v.id} data-tip={v.tip} aria-label={tl(v.tip.split(':')[0]!)} onClick={() => patchPanel(id, { view: v.id === 'sections' ? undefined : v.id })}>
                <Icon name={v.icon} size={13} />
              </button>
            )}
          </For>
        </div>
        <button class="iconbtn" classList={{ on: chips() || filter().length > 0 }} aria-pressed={chips() || filter().length > 0} data-tip="Show only the flag colours you choose" aria-label={tl('Flag filter')} onClick={() => setChips(!chips())}>
          <Icon name="filter" size={12} />
        </button>
        <button
          class="iconbtn"
          classList={{ on: !!setup() }}
          data-tip="Choose which columns to show and how many rows each section shows"
          aria-label={tl('Columns and rows per section')}
          onPointerDown={(e) => e.stopPropagation()}
          onClick={(e) => {
            const box = e.currentTarget.getBoundingClientRect();
            setMenu(null);
            setSetup(setup() ? null : { x: Math.max(4, Math.min(box.right - 210, innerWidth - 214)), y: box.bottom + 2 });
          }}
        >
          <Icon name="columns" size={13} />
        </button>
        <Show when={!flagColor()}>
          <button class="iconbtn" data-tip="Add a section" aria-label={tl('Add a section')} onClick={() => addSection(null)}>
            <Icon name="section" size={13} />
          </button>
        </Show>
        <button class="iconbtn" data-tip="Add a market (Ins or A)" aria-label={tl('Add a market')} onClick={() => addSymbol(items().length)}>
          <Icon name="plus" size={13} />
        </button>
      </div>
      <Show when={chips() || filter().length > 0}>
        <div class="wl-chips" role="group" aria-label={tl('Flag filter')}>
          <For each={FLAGS.filter((c) => counts()[c] || filter().includes(c))}>
            {(c) => (
              <button class="wl-chip" classList={{ on: filter().includes(c) }} aria-pressed={filter().includes(c)} data-tip={tlf('Show only {0}', flagName(c))} onClick={() => toggleFilter(c)}>
                <i class="wl-dot" style={{ '--flag': FLAG_COLORS[c] }} />
                <span class="wl-chipname">{flagName(c)}</span>
                <span class="num">{counts()[c] ?? 0}</span>
              </button>
            )}
          </For>
          <button class="wl-chip" classList={{ on: filter().includes(UNFLAGGED) }} aria-pressed={filter().includes(UNFLAGGED)} data-tip="Show only symbols with no flag" onClick={() => toggleFilter(UNFLAGGED)}>
            <i class="wl-dot none" />
            <span class="wl-chipname">{tl('Unflagged')}</span>
            <span class="num">{counts()[UNFLAGGED] ?? 0}</span>
          </button>
          <Show when={filter().length > 0}>
            <button class="wl-chip wl-chipx" data-tip="Show every symbol" onClick={() => patchPanel(id, { filter: undefined })}>
              {tl('All')}
            </button>
          </Show>
          <button class="iconbtn wl-namesbtn" data-tip="Give each flag colour your own name, such as Red = PDH tomorrow" aria-label={tl('Name the flag colours')} onPointerDown={(e) => e.stopPropagation()} onClick={(e) => setNaming(naming() ? null : popAt(e.currentTarget, 240))}>
            <Icon name="pencil" size={11} />
          </button>
        </div>
      </Show>
      <div class="scroll wl-list" ref={list} onContextMenu={(e) => openMenu(e, null)}>
        <div class="wl-head">
          {sortHead('sym', tl('Symbol'), 'l', tl('Symbol'))}
          <Show when={has('spark')}>{sortHead('spark', '1M', 'r spark-h', tl('Daily closes over the last month, for Indian stocks and indices'))}</Show>
          <Show when={has('last')}>{sortHead('last', tl('Last'), 'r', tl('Last price'))}</Show>
          <Show when={has('chg')}>{sortHead('chg', tl('Chg%'), 'r chg', tl("Change since the day's open, 00:00 UTC"))}</Show>
          <Show when={has('vol')}>{sortHead('vol', `${tl('Vol')}/RS`, 'r vol', tl('Crypto shows volume since 00:00 UTC in the base coin. Indian stocks show their RS rating from 1 to 99, where 80 and above are leaders'))}</Show>
        </div>
        <For each={groups()}>
          {(g) => (
            <>
              <Show when={view() === 'sections' && g.key !== ''}>{headerOf(g.key, g.markets.length)}</Show>
              <Show when={view() === 'flag'}>{flagHeader(g.key, g.markets.length)}</Show>
              <Show when={g.markets.length > 0}>
                <div class="wl-rows" style={{ 'max-height': `calc(${rowsInView(g.markets.length, limit())} * var(--wl-rh))` }}>
                  <For each={g.markets}>{(item) => rowOf(item)}</For>
                </div>
              </Show>
            </>
          )}
        </For>
        <Show when={items().length === 0}>
          <div class="empty">{flagColor() ? tlf('Nothing flagged {0} yet. Flag a symbol from any list, the screener or the chart.', flagName(flagColor()!)) : tl('Empty. Add a market with + above.')}</div>
        </Show>
        <Show when={items().length > 0 && order().length === 0 && filter().length > 0}>
          <div class="empty">
            {tl('No symbol here has these flags.')}{' '}
            <button class="wl-link" onClick={() => patchPanel(id, { filter: undefined })}>
              {tl('Show all')}
            </button>
          </div>
        </Show>
        <Show when={drag()?.to != null}>
          <div class="wl-drop" style={{ top: `${Math.max(0, drag()!.lineY - 1)}px` }} />
        </Show>
      </div>
      <Show when={sel().size > 1}>
        <div class="wl-selbar" role="status">
          <span>{tlf('{0} picked', sel().size)}</span>
          <span class="spacer" />
          <For each={FLAGS}>{(c) => <button class="wl-swatch" style={{ '--flag': FLAG_COLORS[c] }} data-tip={tlf('Flag {0}', flagName(c))} aria-label={tlf('Flag {0}', flagName(c))} onClick={() => flagRows(targets(), c)} />}</For>
          <button class="iconbtn" data-tip="Remove the flag (0)" aria-label={tl('Unflag')} onClick={() => flagRows(targets(), null)}>
            <Icon name="eraser" size={12} />
          </button>
          <button class="iconbtn" data-tip={flagColor() ? 'Remove the flag from the selected symbols (Del)' : 'Remove the selected symbols from this list (Del)'} aria-label={tl('Remove')} onClick={() => removeMarkets(targets())}>
            <Icon name="trash" size={12} />
          </button>
          <button class="iconbtn" data-tip="Clear the selection (Esc)" aria-label={tl('Clear the selection')} onClick={() => setSel(new Set<string>())}>
            <Icon name="close" size={11} />
          </button>
        </div>
      </Show>
      <Show when={slotPick()}>
        {(p) => (
          <FlagMenu
            at={p()}
            flag={flags()[p().item]}
            back={p().back}
            onPick={(c) => {
              const item = p().item;
              setSlotPick(null);
              flagRows(targets(item), c);
            }}
          />
        )}
      </Show>
      <Show when={hint()}>
        <div class="wl-hint" role="status">
          {hint()}
        </div>
      </Show>
      <Show when={setup()}>
        {(at) => (
          <div class="menu wl-menu wl-setup" ref={popMenu} role="menu" aria-label={tl('Columns and rows')} style={{ position: 'fixed', left: `${at().x}px`, top: `${at().y}px` }} onPointerDown={(e) => e.stopPropagation()} onContextMenu={(e) => e.preventDefault()}>
            <div class="menu-head">{tl('Columns')}</div>
            <MenuItem label={tl('Symbol')} note={tl('always')} on disabled pick={() => {}} />
            <For each={WATCH_PARTS}>{(p) => <MenuItem stay label={tl(p.label)} on={on(p.id)} pick={() => togglePart(p.id)} />}</For>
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
            <MenuItem stay icon="droplet" label={tl('Price glow')} note={props.panel.fade === false ? tl('plain') : tl('fading')} on={props.panel.fade !== false} pick={() => patchPanel(id, { fade: props.panel.fade === false })} />
            <MenuItem icon="clipboard" label={tl('Import…')} pick={() => (setSetup(null), setIo('import'))} />
            <MenuItem icon="download" label={tl('Export…')} pick={() => (setSetup(null), setIo('export'))} />
          </div>
        )}
      </Show>
      <Show when={picker()}>{(at) => <ListPicker at={at()} panel={props.panel} onClose={() => setPicker(null)} onIo={(m) => (setPicker(null), setIo(m))} />}</Show>
      <Show when={naming()}>
        {(at) => (
          <div class="menu wl-pop wl-names" ref={popMenu} role="dialog" aria-label={tl('Flag colour names')} style={{ position: 'fixed', left: `${at().x}px`, top: `${at().y}px` }} onPointerDown={(e) => e.stopPropagation()}>
            <div class="menu-head">{tl('Flag colour names')}</div>
            <For each={FLAGS}>
              {(c, i) => (
                <label class="wl-namerow">
                  <i class="wl-dot" style={{ '--flag': FLAG_COLORS[c] }} />
                  <input
                    value={doc.watch.names[c] ?? ''}
                    placeholder={c[0]!.toUpperCase() + c.slice(1)}
                    maxLength={24}
                    aria-label={tlf('Name for {0}', c)}
                    onChange={(e) => {
                      const v = e.currentTarget.value.trim().slice(0, 24);
                      patchWatch((w) => {
                        if (v) w.names[c] = v;
                        else delete w.names[c];
                      });
                    }}
                    onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()}
                  />
                  <span class="dim num" data-tip="Press this key in a focused watchlist to set this flag">
                    {i() + 1}
                  </span>
                </label>
              )}
            </For>
          </div>
        )}
      </Show>
      <Show when={noting()}>
        {(n) => {
          let box!: HTMLTextAreaElement;
          const save = () => {
            setNote(n().market, box.value);
            setNoting(null);
            root.focus({ preventScroll: true });
          };
          const cancel = () => {
            setNoting(null);
            root.focus({ preventScroll: true });
          };
          return (
            <div class="menu wl-pop wl-notebox" ref={popMenu} role="dialog" aria-label={tlf('Note on {0}', symbolOf(n().market))} style={{ position: 'fixed', left: `${n().x}px`, top: `${n().y}px` }} onPointerDown={(e) => e.stopPropagation()}>
              <div class="menu-head">{tlf('Note on {0}', symbolOf(n().market))}</div>
              <textarea
                ref={(el) => {
                  box = el;
                  setTimeout(() => el.focus());
                }}
                maxLength={NOTE_MAX}
                rows={3}
                placeholder={tl('Why you are watching it: the level, the catalyst…')}
                value={notes()[n().market] ?? ''}
                onKeyDown={(e) => {
                  e.stopPropagation();
                  if (e.key === 'Enter' && !e.shiftKey) {
                    e.preventDefault();
                    save();
                  }
                  if (e.key === 'Escape') cancel();
                }}
              />
              <div class="wl-notefoot">
                <span class="dim">{tl('Enter saves · Esc cancels')}</span>
                <span class="spacer" />
                <Show when={notes()[n().market]}>
                  <button
                    class="tb"
                    onClick={() => {
                      setNote(n().market, '');
                      cancel();
                    }}
                  >
                    {tl('Delete')}
                  </button>
                </Show>
                <button class="tb on" onClick={save}>
                  {tl('Save')}
                </button>
              </div>
            </div>
          );
        }}
      </Show>
      <Show when={io()}>{(mode) => <WatchlistIO mode={mode()} panel={props.panel} onClose={() => (setIo(null), root.focus({ preventScroll: true }))} />}</Show>
      <Show when={drag()}>
        {(d) => (
          <div class="wl-ghost" style={{ left: `${d().x + 12}px`, top: `${d().y - 10}px` }}>
            {tl(d().label)}
          </div>
        )}
      </Show>
      <Show when={menu()} keyed>
        {(m) => {
          const item = m.item;
          const market = item !== null && !isSection(item);
          const at = item === null ? items().length : items().indexOf(item);
          const picked = () => targets(item);
          const many = () => market && picked().length > 1;
          const flagHere = () => (market && !many() ? flags()[item!] : undefined);
          const anyFlag = () => markets().some((x) => flags()[x]);
          return (
            <Menu x={m.x} y={m.y} class="wl-menu" label={item === null ? tl('Watchlist') : isSection(item) ? sectionName(item) : symbolOf(item)} onClose={() => setMenu(null)}>
              <Show when={market}>
                <MenuGroup title={many() ? tlf('{0} picked', picked().length) : undefined}>
                  <div class="wl-flags">
                    <For each={FLAGS}>
                      {(c, i) => (
                        <button
                          class="swatch"
                          role="menuitemcheckbox"
                          aria-checked={flagHere() === c}
                          aria-keyshortcuts={`${i() + 1}`}
                          tabIndex={-1}
                          classList={{ on: flagHere() === c }}
                          style={{ '--flag': FLAG_COLORS[c] }}
                          data-tip={`${flagHere() === c ? tl('Unflag') : tlf('Flag {0}', flagName(c))} (${i() + 1})`}
                          aria-label={tlf('Flag {0}', flagName(c))}
                          onClick={run(() => flagRows(picked(), flagHere() === c ? null : c))}
                        />
                      )}
                    </For>
                  </div>
                  <Show when={picked().some((x) => flags()[x])}>
                    <MenuItem icon="close" label={many() ? tlf('Unflag {0} symbols', picked().length) : `${tl('Unflag')} ${symbolOf(item!)}`} keys="0" pick={run(() => flagRows(picked(), null))} />
                  </Show>
                  <MenuItem icon="pencil" label={tl('Name the flag colours…')} pick={run(({ x, y }) => setNaming({ x, y }))} />
                </MenuGroup>
                <Show when={!many()}>
                  <MenuGroup>
                    <MenuItem icon="comment" label={notes()[item!] ? tl('Edit note…') : tl('Add a note…')} keys="N" pick={run((at) => editNote(item!, at.x, at.y))} />
                  </MenuGroup>
                </Show>
              </Show>
              <MenuGroup>
                <Show when={!market && anyFlag()}>
                  <MenuItem icon="close" label={tl('Unflag every symbol in this list')} pick={run(() => flagRows(markets(), null))} />
                </Show>
                <Show when={item !== null && isSection(item)}>
                  <MenuItem icon="pencil" label={tl('Rename section')} pick={run(() => setEditing(sectionName(item!)))} />
                  <MenuItem icon={collapsed().includes(sectionName(item!)) ? 'down' : 'up'} label={collapsed().includes(sectionName(item!)) ? tl('Expand section') : tl('Collapse section')} pick={run(() => toggle(sectionName(item!)))} />
                </Show>
                <MenuItem icon="plus" label={tl('Add symbol…')} note={item !== null && isSection(item) ? tl('to this section') : item === null ? undefined : tl('below')} keys={item === null ? 'Ins' : undefined} pick={run(() => addSymbol(item !== null && isSection(item) ? sectionEnd(items(), at) : item === null ? at : at + 1))} />
                <Show when={!flagColor()}>
                  <MenuItem icon="section" label={tl('Add section')} note={item === null ? tl('at the end') : tl('above')} pick={run(() => addSection(item))} />
                </Show>
              </MenuGroup>
              <MenuGroup>
                <MenuItem icon="columns" label={tl('Columns and rows…')} pick={run(({ x, y }) => setSetup({ x, y }))} />
                <MenuItem icon="droplet" label={tl('Price glow')} note={props.panel.fade === false ? tl('plain') : tl('fading')} on={props.panel.fade !== false} pick={run(() => patchPanel(id, { fade: props.panel.fade === false }))} />
              </MenuGroup>
              <Show when={item !== null}>
                <MenuGroup>
                  <MenuItem
                    icon="trash"
                    danger
                    label={isSection(item!) ? tl('Remove section') : flagColor() ? (many() ? tlf('Unflag {0} symbols', picked().length) : tlf('Unflag {0}', symbolOf(item!))) : many() ? tlf('Remove {0} symbols', picked().length) : tlf('Remove {0}', symbolOf(item!))}
                    keys={market ? 'Del' : undefined}
                    pick={run(() => (market ? removeMarkets(picked()) : void remove(item!)))}
                  />
                </MenuGroup>
              </Show>
            </Menu>
          );
        }}
      </Show>
    </div>
  );
}

/** The list picker: every list and flag colour's, with a search; make, rename, copy and delete lists. */
function ListPicker(props: { at: { x: number; y: number }; panel: WatchlistPanelState; onClose(): void; onIo(mode: 'import' | 'export'): void }) {
  const [q, setQ] = createSignal('');
  /** A name being typed for a new list or the one shown. */
  const [typing, setTyping] = createSignal<{ mode: 'new' | 'rename'; value: string } | null>(null);
  const [error, setError] = createSignal('');
  const id = props.panel.id;
  const show = (listId: string) => {
    patchPanel(id, { listId });
    props.onClose();
  };
  const own = () => listOf(props.panel);
  const lists = () => doc.watch.lists.filter((l) => l.name.toLowerCase().includes(q().trim().toLowerCase()));
  const colours = () => FLAGS.filter((c) => flagName(c).toLowerCase().includes(q().trim().toLowerCase()) || c.includes(q().trim().toLowerCase()));
  const commit = () => {
    const t = typing();
    if (!t) return;
    let next: string | null = null;
    let ok = true;
    patchWatch((w) => {
      if (t.mode === 'new') next = addList(w, t.value || 'Watchlist');
      else ok = !!own() && renameList(w, own()!.id, t.value);
    });
    if (t.mode === 'rename' && !ok) return setError(tl('That name is empty or taken.'));
    if (t.mode === 'new' && !next) return setError(tl('100 lists at most: delete one first.'));
    setTyping(null);
    setError('');
    if (next) show(next);
  };
  const duplicate = () => {
    const l = own();
    if (!l) return;
    let next: string | null = null;
    patchWatch((w) => (next = duplicateList(w, l.id)));
    if (next) show(next);
  };
  const remove = async () => {
    const l = own();
    if (!l || doc.watch.lists.length <= 1) return;
    if (!(await ask(tlf('Delete the list “{0}” and its {1} symbols? Their flags and notes stay.', l.name, l.items.filter((m) => !isSection(m)).length), tl('Delete'), true))) return;
    let next: string | null = null;
    patchWatch((w) => (next = deleteList(w, l.id)));
    // Every panel that showed it shows the next.
    for (const p of Object.values(doc.panels)) if (p.type === 'watchlist' && p.listId === l.id && next) patchPanel(p.id, { listId: next });
    props.onClose();
  };
  const count = (n: number) => <span class="dim num">{n}</span>;
  return (
    <div class="menu wl-pop wl-lists" ref={popMenu} role="dialog" aria-label={tl('Lists')} style={{ position: 'fixed', left: `${props.at.x}px`, top: `${props.at.y}px` }} onPointerDown={(e) => e.stopPropagation()}>
      <Show
        when={typing()}
        fallback={
          <input
            class="wl-q"
            placeholder={tl('Find a list')}
            aria-label={tl('Find a list')}
            value={q()}
            ref={(el) => setTimeout(() => el.focus())}
            onInput={(e) => setQ(e.currentTarget.value)}
            onKeyDown={(e) => {
              e.stopPropagation();
              if (e.key === 'Escape') props.onClose();
              if (e.key === 'Enter' && lists()[0]) show(lists()[0]!.id);
            }}
          />
        }
      >
        {(t) => (
          <div class="wl-typing">
            <input
              class="wl-q"
              maxLength={40}
              value={t().value}
              placeholder={t().mode === 'new' ? tl('New list name') : tl('List name')}
              aria-label={t().mode === 'new' ? tl('New list name') : tl('List name')}
              ref={(el) =>
                setTimeout(() => {
                  el.focus();
                  el.select();
                })
              }
              onInput={(e) => setTyping({ ...t(), value: e.currentTarget.value })}
              onKeyDown={(e) => {
                e.stopPropagation();
                if (e.key === 'Enter') commit();
                if (e.key === 'Escape') setTyping(null);
              }}
            />
            <button class="tb on" onClick={commit}>
              {t().mode === 'new' ? tl('Create') : tl('Rename')}
            </button>
          </div>
        )}
      </Show>
      <Show when={error()}>
        <div class="wl-err">{error()}</div>
      </Show>
      <div class="wl-listscroll" role="listbox" aria-label={tl('Lists')}>
        <For each={lists()}>
          {(l) => (
            <button role="option" aria-selected={l.id === props.panel.listId} classList={{ cur: l.id === props.panel.listId }} onClick={() => show(l.id)}>
              <span class="wl-listname">{l.name}</span>
              {count(l.items.filter((m) => !isSection(m)).length)}
            </button>
          )}
        </For>
        <Show when={colours().length}>
          <div class="menu-head">{tl('Flag lists')}</div>
          <For each={colours()}>
            {(c) => (
              <button role="option" aria-selected={props.panel.listId === `${FLAG_LIST}${c}`} classList={{ cur: props.panel.listId === `${FLAG_LIST}${c}` }} onClick={() => show(`${FLAG_LIST}${c}`)}>
                <span class="wl-listname">
                  <i class="wl-dot" style={{ '--flag': FLAG_COLORS[c] }} />
                  {flagName(c)}
                </span>
                {count(flaggedWith(c).length)}
              </button>
            )}
          </For>
        </Show>
      </div>
      <hr />
      <div class="group wl-listacts">
        <button onClick={() => (setError(''), setTyping({ mode: 'new', value: '' }))}>{tl('New')}</button>
        <button disabled={!own()} onClick={() => (setError(''), setTyping({ mode: 'rename', value: own()?.name ?? '' }))}>
          {tl('Rename')}
        </button>
        <button disabled={!own()} onClick={duplicate}>
          {tl('Duplicate')}
        </button>
        <button disabled={!own() || doc.watch.lists.length <= 1} data-tip={doc.watch.lists.length <= 1 ? 'You cannot delete your only list' : undefined} onClick={remove}>
          {tl('Delete')}
        </button>
      </div>
      <div class="group wl-listacts">
        <button disabled={!own()} onClick={() => props.onIo('import')}>
          {tl('Import…')}
        </button>
        <button onClick={() => props.onIo('export')}>{tl('Export…')}</button>
      </div>
    </div>
  );
}
