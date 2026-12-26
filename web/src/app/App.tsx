/**
 * The shell: a command bar, the workspace, a status line, and the dialogs.
 * Keyboard shortcuts go to the focused panel.
 */
import { ask, asked } from '../lib/ask';
import { Brand } from '../components/Brand';
import { drawFavs, FavBar, favsOnChart } from '../panels/DrawingRail';
import { createEffect, createSignal, For, onCleanup, onMount, Show } from 'solid-js';
import { lazy } from '../lib/lazy';
import type { Command } from '../components/CommandPalette';
import { lastPrice, onEngineFailure, send } from '../engine/client';
import { api } from '../lib/api';
import { deviceZone, formatClock, LOCAL_ZONE, offsetMinutes, timeZone, zoneLabel } from '../lib/timezone';
import { useDismiss } from '../lib/dismiss';
import { Icon } from '../lib/icons';
import { tabTitle } from '../lib/tab-title';
import { applyFont, fontOf } from '../lib/fonts';
import { CHART_THEME, FONT_BOLD, INK_THEME, FONT_PX, SCHEME, studyTones, TEXT_SCALE, UI_THEME } from '../lib/theme';
import { contrastLib } from '../lib/contrast-lazy';
import { allTimeframes, stepTimeframe, tfLabel, tfName } from '../lib/timeframes';
import { loadMarks } from '../lib/exchanges';
import { pageOnlyAlerts, showAlertsPanel, startAlerts, unread } from '../lib/alerts';
import { Toasts } from '../components/Toasts';
import { toast } from '../lib/toasts';
import { session, takeNotice } from '../lib/owner';
import { readPref, writePref } from '../lib/prefs';
import { isSection, visible } from '../lib/watchlist';
import { addMarket, collapsedOf, itemsOf, watchPanels } from '../workspace/watch';
import { editing, loadFormulas, setEditing } from '../lib/formulas';
import { watchAnnouncements } from '../lib/announcement';
import { AnnouncementBar } from '../components/AnnouncementBar';
import { devUnread, online, tellPresence } from '../lib/presence';
import { Layout, panelTitle } from '../workspace/Layout';
import { ChartPanel } from '../panels/ChartPanel';
import { addPanel, LINK_COLORS, newPanel, PANEL_TITLE, PANEL_TYPES, removePanel, tabsOf, TPO_SPLITS, type ChartPanelState, type DropZone, type LayoutNode, type Panel, type PanelType } from '../workspace/model';
import {
  chartShown,
  desktopKey,
  detached,
  doc,
  focusedPanel,
  focusPanel,
  maximized,
  marketOf,
  patchPanel,
  resetWorkspace,
  saveNow,
  saveState,
  setPanelLink,
  setPanelMarket,
  setLinkMarket,
  setPanelTimeframe,
  syncWithServer,
  targetChart,
  timeframeOf,
  toggleMaximized,
  update,
} from '../workspace/store';
import { type Bar, setCryptoOn, studyKeys, barOff, setBarOff, CAPTURE_KEY, chartControllers, controllersChanged, closeOverlay, covered, cycleMagnet, isTypingTarget, MAC, MAGNET_KEY, chartView, setChartView, markupOpen, mobile, mobileMenu, overlay, panelSteps, ready, sectionOpen, setMarkupOpen, toggleMarkup, setOverlay, setSectionOpen, setTrainingOpen, TOOL_KEYS, TRAINING_CHART, trainingOpen } from './ui';
import { openSection, TopSections } from './TopSections';
import { keyText, SECTIONS, sectionOfKey } from './sections';
import { quietError } from './errors';
import { tl, tlf, tlx } from '../lib/i18n';

// Dialogs opened now and then load when first opened: nobody needs them to see a chart.
const Ask = lazy(() => import('../components/Ask'));
const SymbolSearch = lazy(() => import('../components/SymbolSearch').then((m) => ({ default: m.SymbolSearch })));
const Help = lazy(() => import('../components/Help').then((m) => ({ default: m.Help })));
const CommandPalette = lazy(() => import('../components/CommandPalette').then((m) => ({ default: m.CommandPalette })));
const IndicatorPicker = lazy(() => import('../components/IndicatorPicker').then((m) => ({ default: m.IndicatorPicker })));
const FormulaEditor = lazy(() => import('../components/FormulaEditor').then((m) => ({ default: m.FormulaEditor })));
const Messenger = lazy(() => import('../components/Messenger').then((m) => ({ default: m.Messenger })));
const Settings = lazy(() => import('../components/Settings').then((m) => ({ default: m.Settings })));
const LayoutPicker = lazy(() => import('../components/LayoutPicker').then((m) => ({ default: m.LayoutPicker })));
const Desktops = lazy(() => import('../components/Desktops').then((m) => ({ default: m.Desktops })));
const LayoutsMenu = lazy(() => import('../components/LayoutsMenu').then((m) => ({ default: m.LayoutsMenu })));
/** The broker's dot (Dhan): its code arrives just after the page's, and it shows only when a broker is set up. */
const BrokerStatus = lazy(() => import('../components/BrokerStatus').then((m) => ({ default: m.BrokerStatus })));
const TpoSettings = lazy(() => import('../components/TpoSettings').then((m) => ({ default: m.TpoSettings })));
/** The drawer a top-bar section opens in: fetched the first time one is opened. */
const SectionDrawer = lazy(() => import('./SectionDrawer'));
/** Drawing and writing over the whole workspace, for its picture. */
const Markup = lazy(() => import('../markup/Markup'));
const Training = lazy(() => import('../training/Training').then((m) => ({ default: m.Training })));
/** Paper order tickets (Phase C): the pop-up that appears wherever the app is open, and the manual ticket. */
const TicketHost = lazy(() => import('../components/OrderTicket'));
const IntervalInput = lazy(() => import('../components/ChartJump').then((m) => ({ default: m.IntervalInput })));
const GoToDate = lazy(() => import('../components/ChartJump').then((m) => ({ default: m.GoToDate })));
ready(Ask, SymbolSearch, Settings, CommandPalette, IndicatorPicker, Help, LayoutPicker, LayoutsMenu, TpoSettings, IntervalInput, GoToDate);


function addNear(type: PanelType, zone: DropZone): void {
  const from = focusedPanel() ?? targetChart();
  const panel = newPanel(type, from ? { link: from.link, market: marketOf(from), timeframe: timeframeOf(from) } : undefined);
  update((d) => addPanel(d, panel, from ? (tabsOf(d.root, from.id)?.id ?? null) : null, zone));
  focusPanel(panel.id);
}

/** A picked market lands in the panel that asked: a watchlist gains a row, anything else switches. */
function pickMarket(panelId: string | null, market: string, at?: number): void {
  const panel = (panelId && (doc.panels[panelId] ?? detached[panelId])) || targetChart();
  if (!panel) return;
  if (panel.type === 'watchlist') {
    addMarket(panel, market, at);
  } else {
    setPanelMarket(panel.id, market);
  }
}

function commands(): Command[] {
  const focus = focusedPanel() ?? targetChart();
  const list: Command[] = [];
  if (focus && focus.type !== 'watchlist') {
    list.push({ group: 'Panel', label: 'Change symbol…', hint: 'a–z', run: () => setOverlay({ kind: 'symbol', panelId: focus.id, initial: '' }) });
    for (const tf of allTimeframes(doc.customTimeframes)) list.push({ group: 'Timeframe', label: tfName(tf), hint: tfLabel(tf), run: () => setPanelTimeframe(focus.id, tf) });
  }
  if (focus?.type === 'chart') {
    const chart = focus;
    list.push(
      { group: 'Chart', label: 'Add indicator…', hint: '/', run: () => setOverlay({ kind: 'indicators', panelId: chart.id }) },
      { group: 'Chart', label: chart.log ? 'Linear price scale' : 'Logarithmic price scale', hint: 'Alt+L', run: () => patchPanel(chart.id, { log: !chart.log }) },
      { group: 'Chart', label: chart.invert ? 'Price scale the right way up' : 'Invert price scale', hint: 'Alt+I', run: () => patchPanel(chart.id, { invert: !chart.invert }) },
      { group: 'Chart', label: 'Go to date…', hint: 'Alt+G', run: () => setOverlay({ kind: 'goto', panelId: chart.id }) },
      { group: 'Chart', label: 'Reset chart view', hint: 'Alt+R', run: () => chartControllers.get(chart.id)?.resetView() },
      { group: 'Chart', label: 'Show all loaded history', run: () => chartControllers.get(chart.id)?.showRange(null) },
      { group: 'Chart style', label: 'Candles', run: () => patchPanel(chart.id, { tpo: '' }) },
      { group: 'Chart style', label: 'TPO settings…', run: () => setOverlay({ kind: 'tpoSettings', panelId: chart.id }) },
      ...TPO_SPLITS.map((split) => ({ group: 'Chart style', label: `TPO — ${tl(split.label)}`, run: () => patchPanel(chart.id, { tpo: split.value }) })),
    );
  }
  const zones: [DropZone, string][] = [
    ['center', 'as a tab'],
    ['right', 'split right'],
    ['bottom', 'split down'],
  ];
  for (const type of PANEL_TYPES) for (const [zone, where] of zones) list.push({ group: 'New panel', label: `${tl(PANEL_TITLE[type])} — ${tl(where)}`, run: () => addNear(type, zone) });
  if (focus) {
    list.push({ group: 'Link', label: 'Unlink this panel', run: () => setPanelLink(focus.id, null) });
    for (const color of LINK_COLORS) list.push({ group: 'Link', label: tlf('Link this panel to {0}', tlx('color', color)), run: () => setPanelLink(focus.id, color) });
    list.push({ group: 'Panel', label: `Close ${panelTitle(focus)}`, run: () => update((d) => removePanel(d, focus.id)) });
  }
  for (const s of SECTIONS) list.push({ group: 'Open', label: tl(PANEL_TITLE[s.type]), hint: keyText(s), run: () => openSection(s.type) });
  list.push(
    { group: 'App', label: 'Settings and colours…', run: () => setOverlay({ kind: 'settings' }) },
    { group: 'App', label: 'Frost Script — write an indicator of your own', run: () => setEditing({ panelId: targetChart()?.id }) },
    { group: 'App', label: 'Mark up the workspace — draw and write over it', hint: 'Alt+Shift+D', run: toggleMarkup },
    { group: 'App', label: barOff('top') ? 'Show the top bar' : 'Hide the top bar', run: () => toggleBar('top') },
    { group: 'App', label: barOff('foot') ? 'Show the bottom bar' : 'Hide the bottom bar', run: () => toggleBar('foot') },
    { group: 'App', label: 'Keyboard shortcuts', hint: '?', run: () => setOverlay({ kind: 'help' }) },
    {
      group: 'App',
      label: 'Reset workspace to default',
      run: async () => {
        if (await ask(tl('Replace this workspace with the default layout?'), tl('Replace it'), true)) resetWorkspace();
      },
    },
  );
  return list;
}

/**
 * Up and Down walk a watchlist, switching the chart to the next market in it:
 * the focused watchlist, else the one linked with this panel, else any.
 */
function stepWatchlist(panel: Panel, step: number): boolean {
  const lists = watchPanels().filter((p) => itemsOf(p).length > 0);
  const list = panel.type === 'watchlist' ? panel : (lists.find((w) => panel.link && w.link === panel.link) ?? lists.find((w) => !w.link) ?? lists[0]);
  if (!list) return false;
  // A watchlist on screen walks its rows as it shows them: sorted, filtered, grouped by flag.
  const shown = panelSteps.get(list.id);
  if (shown && panel.type !== 'watchlist') return shown(step);
  const items = itemsOf(list);
  if (items.length === 0) return false;
  // What the list drives: its link, the panel asked from, or the last chart.
  const target = panel.type === 'watchlist' ? targetChart() : panel;
  const current = list.link ? doc.links[list.link].market : target ? marketOf(target) : null;
  // Markets as shown: not section headers, nor what a folded section hides.
  const rows = visible(items, collapsedOf(list)).map((i) => items[i]!).filter((m) => !isSection(m));
  if (rows.length === 0) return false;
  const at = current ? rows.indexOf(current) : -1;
  const next = rows[at === -1 ? (step > 0 ? 0 : rows.length - 1) : (at + step + rows.length) % rows.length]!;
  if (panel.type === 'watchlist' && list.link) setLinkMarket(list.link, next);
  else if (target) setPanelMarket(target.id, next);
  return true;
}

/** The top bar's two layout menus: the saved and recommended layouts, and the charts on screen. */
const [topMenu, setTopMenu] = createSignal<'layouts' | 'grid' | null>(null);

/** The charts in front in their tab groups, as they lie on screen. */
const chartsShown = (node: LayoutNode): string[] => (node.kind === 'tabs' ? (doc.panels[node.active ?? '']?.type === 'chart' ? [node.active!] : []) : node.children.flatMap(chartsShown));

function onKeyDown(e: KeyboardEvent): void {
  // The training view's chart takes the drawing keys; the workspace's wait behind it.
  const training = trainingOpen();
  const inUse = (chart: ChartPanelState | null) => chartControllers.get(training ? TRAINING_CHART : (chart?.id ?? ''));
  if (!training && (e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
    e.preventDefault();
    setOverlay(overlay()?.kind === 'palette' ? null : { kind: 'palette' });
    return;
  }
  // Alt + a digit: that desktop.
  if (!training && !overlay() && !isTypingTarget(e.target) && desktopKey(e)) return;
  // Alt + Shift + a letter: a top-bar section (app/sections.ts).
  const section = !overlay() && !isTypingTarget(e.target) ? sectionOfKey(e) : null;
  if (section) {
    e.preventDefault();
    openSection(section.type);
    return;
  }
  // Alt + Shift + H: both bars away for a quiet screen; with either one away, both back.
  if (e.altKey && e.shiftKey && !e.ctrlKey && !e.metaKey && e.code === 'KeyH' && !overlay() && !isTypingTarget(e.target) && !mobile()) {
    e.preventDefault();
    const away = !barOff('top') && !barOff('foot');
    for (const bar of ['top', 'foot'] as const) if (barOff(bar) !== away) toggleBar(bar);
    return;
  }
  // Alt + Shift + D: draw over the whole workspace. Open, Markup has the keys, this one to close it too.
  if (e.altKey && e.shiftKey && !e.ctrlKey && !e.metaKey && e.code === 'KeyD' && !overlay() && !isTypingTarget(e.target)) {
    e.preventDefault();
    setMarkupOpen(true);
    return;
  }
  // Ctrl + Alt + H (Cmd + Option + H): the drawings of every chart hidden, and shown again.
  if (e.altKey && !e.shiftKey && (e.ctrlKey || e.metaKey) && e.code === 'KeyH' && !overlay() && !isTypingTarget(e.target)) {
    e.preventDefault();
    setChartView({ hideDrawings: !chartView().hideDrawings });
    return;
  }
  // Alt + a letter: TradingView's key for a drawing tool, the price scale, a picture, an alert… on the chart in use.
  if (e.altKey && !e.ctrlKey && !e.metaKey && !overlay() && !isTypingTarget(e.target)) {
    // The physical key; some input sources report only the letter.
    const code = e.code || (/^[a-z]$/i.test(e.key) ? `Key${e.key.toUpperCase()}` : '');
    if (e.shiftKey && code === MAGNET_KEY) {
      e.preventDefault();
      cycleMagnet();
      return;
    }
    const kind = TOOL_KEYS[`${e.shiftKey ? 'Shift+' : ''}${code}`];
    const focus = focusedPanel();
    const control = inUse(focus?.type === 'chart' ? focus : targetChart());
    // The chart in use alone, and back; with one thing on screen there is nothing to fill.
    if (code === 'Enter' || code === 'NumpadEnter') {
      const chart = focus?.type === 'chart' ? focus : targetChart();
      if (chart && !mobile() && doc.root.kind === 'split') {
        e.preventDefault();
        toggleMaximized(chart.id);
      }
      return;
    }
    // The chart in use back to its last bars, every axis autoscaling.
    if (!e.shiftKey && code === 'KeyR' && control) {
      e.preventDefault();
      control.resetView();
      return;
    }
    // The chart in use upside down, and back.
    const chart = focus?.type === 'chart' ? focus : targetChart();
    // Its scale upside down, logarithmic or in percent; and each back.
    if (!e.shiftKey && (code === 'KeyI' || code === 'KeyL' || code === 'KeyP')) {
      if (chart) {
        e.preventDefault();
        patchPanel(chart.id, code === 'KeyI' ? { invert: !chart.invert } : code === 'KeyL' ? { log: !chart.log || !!chart.pct, pct: undefined } : { pct: chart.pct ? undefined : true });
      }
      return;
    }
    // Go to a date; an alert at the price under the pointer; its market into the watchlist.
    if (!e.shiftKey && !training && chart && control && (code === 'KeyG' || code === 'KeyA' || code === 'KeyW')) {
      e.preventDefault();
      if (code === 'KeyG') setOverlay({ kind: 'goto', panelId: chart.id });
      else if (code === 'KeyA') control.addAlert();
      else void import('../components/WatchlistStar').then((m) => m.addToWatchlist(marketOf(chart)));
      return;
    }
    // A picture of the chart in use: shift saves the file instead of copying.
    if ((code === CAPTURE_KEY || (code === 'KeyS' && !e.shiftKey)) && control) {
      e.preventDefault();
      control.capture(e.shiftKey);
      return;
    }
    if (kind && control) {
      e.preventDefault();
      control.tool(kind);
      return;
    }
  }
  // Ctrl+Z / Ctrl+Shift+Z / Ctrl+Y: undo and redo drawings on the chart in use.
  const mod = e.metaKey || e.ctrlKey;
  const k = e.key.toLowerCase();
  if (mod && !e.altKey && (k === 'z' || k === 'y') && !overlay() && !isTypingTarget(e.target)) {
    const focus = focusedPanel();
    const control = inUse(focus?.type === 'chart' ? focus : targetChart());
    if (control) {
      e.preventDefault();
      if (k === 'y' || e.shiftKey) control.redo();
      else control.undo();
    }
    return;
  }
  // Ctrl+C / Ctrl+V: the selected drawing copied, and put on the chart in use.
  // Text selected on the page is copied as ever.
  if (mod && !e.altKey && !e.shiftKey && (k === 'c' || k === 'v') && !overlay() && !isTypingTarget(e.target) && !getSelection()?.toString()) {
    const focus = focusedPanel();
    const control = inUse(focus?.type === 'chart' ? focus : targetChart());
    if (control && (k === 'c' ? control.copySelected() : control.paste())) e.preventDefault();
    return;
  }
  // Ctrl+S is the browser's "save this page", which is never what is meant
  // here and drops a half-page of HTML in the downloads. The workspace saves
  // itself; the key brings that forward, and the footer says it happened.
  if (mod && !e.altKey && k === 's' && !isTypingTarget(e.target)) {
    e.preventDefault();
    saveNow();
    return;
  }
  // Ctrl + an arrow: the chart zoomed, or moved on by a quarter of what it shows.
  if (mod && !e.altKey && !e.shiftKey && e.key.startsWith('Arrow') && !overlay() && !isTypingTarget(e.target)) {
    const focus = focusedPanel();
    const control = !focus || focus.type === 'chart' || training ? inUse(focus?.type === 'chart' ? focus : targetChart()) : undefined;
    if (control) {
      e.preventDefault();
      void control.key(`Ctrl+${e.key}`);
    }
    return;
  }
  // Dialogs own the keyboard while open; modifiers belong to the browser.
  if (e.metaKey || e.ctrlKey || e.altKey || isTypingTarget(e.target)) return;
  const open = overlay();
  if (open) {
    // Letters typed while the symbol search is still coming join its query: its
    // box takes them once it is there, and before that the first letter's search
    // opens with them (it reads `initial` as it is made), so "eth" is never just "E".
    if (open.kind === 'symbol' && e.key.length === 1) {
      const box = document.querySelector<HTMLInputElement>('.dialog input.q:not([data-leaving] *)');
      if (box) box.focus();
      else {
        e.preventDefault();
        open.initial += e.key.toUpperCase();
      }
    }
    return;
  }
  if (e.key === '?') {
    e.preventDefault();
    setOverlay({ kind: 'help' });
    return;
  }
  // An indicator for the chart in use; every command is Ctrl+K's.
  if (e.key === '/') {
    e.preventDefault();
    const chart = focusedPanel()?.type === 'chart' ? focusedPanel() : targetChart();
    setOverlay(chart && !training ? { kind: 'indicators', panelId: chart.id } : { kind: 'palette' });
    return;
  }
  // The saved layouts, under their button in the top bar.
  if (e.key === '.' && !training && !mobile()) {
    e.preventDefault();
    setBarOff('top', false);
    setTopMenu(topMenu() === 'layouts' ? null : 'layouts');
    return;
  }
  // A Winner Study in use, or open over the workspace, has a chart of its own.
  const study = studyKeys().findLast((k) => detached[k.panel] || focusedPanel()?.id === k.panel);
  const panel = training ? detached[TRAINING_CHART] : ((study && detached[study.chart]) ?? focusedPanel() ?? targetChart());
  if (!panel) return;
  if (panel.type === 'chart' && (e.key === 'Escape' || e.key === 'Enter' || e.key === 'Delete' || e.key === 'Backspace')) {
    if (e.key === 'Delete' || e.key === 'Backspace') e.preventDefault();
    void chartControllers.get(panel.id)?.key(e.key);
    return;
  }
  // The arrows move what is picked on the chart; left and right, with nothing picked, the chart itself by a bar.
  if (panel.type === 'chart' && !e.shiftKey && e.key.startsWith('Arrow')) {
    const control = chartControllers.get(panel.id);
    if (control && (control.picked() || e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {
      e.preventDefault();
      void control.key(e.key);
      return;
    }
  }
  // The rest — another symbol, timeframe or list row — is the workspace's.
  if (training) return;
  // The keys that go to a focused button or tab first.
  const free = !(e.target instanceof Element) || !e.target.closest('button, a, input, select, summary, [role="tab"], [role="button"], [role="slider"], [role="separator"]');
  // Tab: the next chart on screen; with Shift, the one before.
  if (e.key === 'Tab' && free) {
    const charts = chartsShown(doc.root);
    if (charts.length < 2) return;
    e.preventDefault();
    const at = charts.indexOf(panel.id);
    const next = charts[at === -1 ? 0 : (at + (e.shiftKey ? -1 : 1) + charts.length) % charts.length]!;
    if (maximized() !== null) toggleMaximized(next);
    else focusPanel(next);
    return;
  }
  // A panel with a list of its own walks that (the Signal panel's patterns); any other, a watchlist.
  const step = e.key === 'ArrowUp' || (e.key === ' ' && e.shiftKey && free) ? -1 : e.key === 'ArrowDown' || (e.key === ' ' && free) ? 1 : 0;
  if (step && (panelSteps.get(panel.id)?.(step) || stepWatchlist(panel, step))) {
    e.preventDefault();
    return;
  }
  if (panel.type !== 'watchlist' && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {
    e.preventDefault();
    setPanelTimeframe(panel.id, stepTimeframe(timeframeOf(panel), e.key === 'ArrowLeft' ? -1 : 1, allTimeframes(doc.customTimeframes)));
    return;
  }
  // A digit (or a comma): the timeframe typed.
  if (/^[0-9,]$/.test(e.key) && panel.type !== 'watchlist') {
    e.preventDefault();
    setOverlay({ kind: 'interval', panelId: panel.id, initial: e.key });
    return;
  }
  // Shift+B / Shift+S on a stock's chart: the paper order ticket (else, as any letter, the search).
  if (e.shiftKey && (e.code === 'KeyB' || e.code === 'KeyS') && panel.type === 'chart' && chartControllers.get(panel.id)?.trade?.(e.code === 'KeyB' ? 'buy' : 'sell')) {
    e.preventDefault();
    return;
  }
  // Letters only: typing a ticker opens the search with that letter already in it.
  if (/^[a-z]$/i.test(e.key)) {
    e.preventDefault();
    setOverlay({ kind: 'symbol', panelId: panel.id, initial: e.key.toUpperCase() });
  }
}

function applyTheme(): void {
  // The marks travel from here so the worker does not carry their artwork, and come a moment after the page.
  void loadMarks().then(({ MARK_ORDER, MARKS, markSpec }) => send({ t: 'marks', list: MARK_ORDER.map((id, index) => ({ index, box: MARKS[id].box, spec: markSpec(MARKS[id]) })) }));
  for (const t of CHART_THEME) createEffect(() => send({ t: 'theme', key: t.name, value: doc.theme[t.name] ?? t.value }));
  // The indicators' colours: a theme's own, else (empty) worked out by the chart from the theme.
  for (const k of INK_THEME) createEffect(() => send({ t: 'theme', key: k, value: doc.theme[k] ?? '' }));
  // Once a workspace: the Pine ports' old default colours follow the theme (workspace/ink-migration).
  createEffect(() => {
    if (!doc.migrations?.includes('indicator-inks-1')) void import('../workspace/ink-migration').then((m) => update(m.migrateInks));
  });
  // Once a workspace: Pocket Pivot Volume's old mark ticks as its Style tab's marks (workspace/ppv-migration).
  createEffect(() => {
    if (doc.migrations?.includes('indicator-inks-1') && !doc.migrations.includes('ppv-marks-1'))
      void import('../workspace/ppv-migration').then((m) => m.migrateWhenRead(doc, update, (kind) => import('../lib/formulas').then((f) => f.formulaDefinition(kind))));
  });
  // A study's up and down: the page's where either candle colour is lost on the chart (white on white), else the candles'.
  // A measure's the same, made to stand out from the chart once lib/contrast is in.
  createEffect(() => {
    const get = (name: string) => doc.theme[name] ?? (CHART_THEME.find((t) => t.name === name) ?? UI_THEME.find((t) => t.name === name))!.value;
    const [up, down] = studyTones(get);
    send({ t: 'theme', key: 'studyUp', value: up });
    send({ t: 'theme', key: 'studyDown', value: down });
    const lib = contrastLib();
    const [mUp, mDown] = lib ? lib.measureTones(up, down, get('background')) : [up, down];
    send({ t: 'theme', key: 'measureUp', value: mUp });
    send({ t: 'theme', key: 'measureDown', value: mDown });
  });
  // The zone's offset, again every minute: daylight saving moves it under a running page.
  createEffect(() => {
    const zone = timeZone();
    const push = () => send({ t: 'timeZone', offsetMinutes: offsetMinutes(zone) });
    push();
    const timer = setInterval(push, 60_000);
    onCleanup(() => clearInterval(timer));
  });
  createEffect(() => send({ t: 'theme', key: FONT_PX.name, value: doc.theme[FONT_PX.name] ?? FONT_PX.value }));
  createEffect(() => send({ t: 'theme', key: FONT_BOLD.name, value: doc.theme[FONT_BOLD.name] ?? FONT_BOLD.value }));
  // The font: the page's own, and the charts', whose worker loads its file for itself.
  createEffect(() => {
    const font = fontOf(doc.theme);
    applyFont(font);
    send({ t: 'theme', key: 'font', value: font.stack, url: font.url });
  });
  // The page's text: its size from the root (every size in the CSS is in rem), bold from an attribute.
  createEffect(() => {
    const root = document.documentElement;
    const scale = Number(doc.theme[TEXT_SCALE.name]);
    root.style.fontSize = scale >= 0.8 && scale <= 1.6 && scale !== 1 ? `${scale * 16}px` : '';
    root.toggleAttribute('data-bold', doc.theme[FONT_BOLD.name] === '1');
    // A light page mixes its faint text darker (styles.css): grey on white read as nothing.
    root.toggleAttribute('data-light', doc.theme[SCHEME.name] === 'light');
    root.toggleAttribute('data-white', doc.theme['ui.scheme'] === 'light' && !!doc.theme['ui.bg'] && doc.theme['ui.bg'].toLowerCase() === doc.theme['ui.surface']?.toLowerCase());
  });
  for (const t of [...UI_THEME, SCHEME]) {
    // The accent, up and down: set as they are until lib/contrast is in, then made readable below.
    const made = ['--primary', '--bull', '--bear'].includes(t.css);
    createEffect(() => {
      const value = doc.theme[t.name];
      if (made && contrastLib()) return;
      if (value) document.documentElement.style.setProperty(t.css, value);
      else document.documentElement.style.removeProperty(t.css);
    });
  }
  // Every text readable on the theme's colours: its greys, accent, up, down, amber and blue moved, as little as it takes, to 4.5:1 (lib/contrast).
  createEffect(() => {
    const lib = contrastLib();
    if (!lib) return;
    const page = (name: string) => {
      const v = doc.theme[name];
      return v && /^#[0-9a-f]{6}$/i.test(v) ? v : UI_THEME.find((t) => t.name === name)!.value;
    };
    const tokens = lib.readableTokens({ primary: page('ui.primary'), bg: page('ui.bg'), surface: page('ui.surface'), text: page('ui.text'), bull: page('ui.bull'), bear: page('ui.bear'), light: doc.theme[SCHEME.name] === 'light' });
    for (const [k, v] of Object.entries(tokens)) document.documentElement.style.setProperty(k, v);
    // The theme's own up and down, for fills on a white page (styles.css data-white).
    for (const k of ['bull', 'bear']) document.documentElement.style.setProperty(`--${k}-own`, page(`ui.${k}`));
  });
  // A chart lighter or darker than the page around it (a white chart on a dark page): its legends take the chart's colours.
  createEffect(() => {
    const root = document.documentElement;
    const value = (name: string) => doc.theme[name] ?? [...CHART_THEME, ...UI_THEME].find((t) => t.name === name)?.value ?? '#000000';
    const light = (hex: string) => {
      const n = parseInt(hex.slice(1, 7), 16);
      return 0.299 * (n >> 16) + 0.587 * ((n >> 8) & 255) + 0.114 * (n & 255) > 140;
    };
    const chart = value('background');
    const differs = light(chart) !== light(value('ui.surface'));
    root.toggleAttribute('data-chart-light', differs && light(chart));
    root.toggleAttribute('data-chart-dark', differs && !light(chart));
    if (differs) {
      root.style.setProperty('--chart-bg', chart);
      root.style.setProperty('--chart-border', value('border'));
      // The legend's up and down: the page's, moved as little as it takes to read at 4.5:1 on the chart (lib/contrast).
      const lib = contrastLib();
      for (const [prop, name] of [['--chart-bull', 'ui.bull'], ['--chart-bear', 'ui.bear']] as const) {
        const c = value(name);
        const bg = lib?.parseColour(chart);
        root.style.setProperty(prop, lib && bg && /^#[0-9a-f]{6}$/i.test(c) ? lib.readable(c, [bg], light(chart) ? [0, 0, 0] : [255, 255, 255]) : c);
      }
    } else {
      for (const p of ['--chart-bg', '--chart-border', '--chart-bull', '--chart-bear']) root.style.removeProperty(p);
    }
  });
}

function Health() {
  const [state, setState] = createSignal<'checking' | 'ok' | 'db' | 'down'>('checking');
  const check = async () => {
    try {
      const health = await api.health();
      setCryptoOn(health.crypto !== false);
      setState(health.ok ? 'ok' : 'db');
    } catch {
      setState('down');
    }
  };
  onMount(() => {
    void check();
    const timer = setInterval(() => void check(), 60_000);
    onCleanup(() => clearInterval(timer));
  });
  const title = () =>
    ({
      checking: 'Checking the Stonky server…',
      ok: 'Server and database reachable: drawings and layouts are saved.',
      db: 'The server answers but its database does not: drawings cannot be saved.',
      down: 'The Stonky server is not reachable. Charts still load from the exchanges; drawings and layout sync are paused.',
    })[state()];
  return (
    <span class="item" data-tip={title()}>
      <span class="health" classList={{ bull: state() === 'ok', warn: state() === 'db', bear: state() === 'down', dim: state() === 'checking' }}>
        <Icon name="server" size={12} />
      </span>
      <span>{state() === 'down' ? tl('OFFLINE') : state() === 'db' ? tl('NO DB') : tl('SERVER')}</span>
    </span>
  );
}

function Clock() {
  const [now, setNow] = createSignal(Date.now());
  const timer = setInterval(() => setNow(Date.now()), 1000);
  onCleanup(() => clearInterval(timer));
  return (
    <span class="item num" data-tip={tlf('Times are shown in {0} — change it in Settings', timeZone() === LOCAL_ZONE ? tlf('your local time ({0})', deviceZone()) : timeZone())}>
      <span class="dim">{zoneLabel()}</span>
      <span>{formatClock(now())}</span>
    </span>
  );
}

/** The workspace's own shape, small: a cell for each tab group, the charts filled in. It changes as the layout does. */
function LayoutIcon() {
  const cells = () => {
    const out: [number, number, number, number, boolean][] = [];
    const walk = (n: LayoutNode, x: number, y: number, w: number, h: number) => {
      if (n.kind === 'tabs') return void out.push([x, y, w, h, doc.panels[n.active]?.type === 'chart']);
      let at = 0;
      n.children.forEach((child, i) => {
        const size = n.sizes[i] ?? 0;
        if (n.dir === 'row') walk(child, x + at * w, y, size * w, h);
        else walk(child, x, y + at * h, w, size * h);
        at += size;
      });
    };
    walk(doc.root, 0, 0, 1, 1);
    return out;
  };
  return (
    <svg viewBox="0 0 20 14" width="20" height="14" aria-hidden="true">
      <For each={cells()}>
        {([x, y, w, h, chart]) => <rect x={1 + x * 18} y={1 + y * 12} width={w * 18} height={h * 12} fill={chart ? 'currentColor' : 'none'} fill-opacity="0.3" stroke="currentColor" stroke-width="1" />}
      </For>
    </svg>
  );
}

/** Said only when the layout is not safely saved; saved, the corner keeps the link to the code. */
const SAVE_TEXT = {
  saved: '',
  pending: 'layout changed',
  saving: 'saving layout…',
  local: 'layout saved in this browser only',
  conflict: 'another tab changed this layout',
} as const;

/** Stonky messenger, open or not: its panel is loaded the first time it is opened. */
const [messengerOpen, setMessengerOpen] = createSignal(false);

function toggleBar(bar: Bar): void {
  const off = !barOff(bar);
  if (off && bar === 'foot') setMessengerOpen(false);
  setBarOff(bar, off);
  if (off) toast({ tone: 'info', title: bar === 'top' ? 'Top bar hidden' : 'Bottom bar hidden', body: bar === 'top' ? 'Move the mouse to the very top of the page for the eye that brings it back, or press Alt+Shift+H.' : 'Move the mouse to the very bottom of the page for the eye that brings it back, or press Alt+Shift+H.' }, 6_000);
}

/** A bar's own eye, at its end: puts the bar away. */
function HideBar(props: { bar: Bar; class: string }) {
  return (
    <button class={`${props.class} hide-bar`} data-tip={props.bar === 'top' ? 'Hide the top bar. To bring it back, move the mouse to the very top of the page and click the eye. Alt+Shift+H hides or shows both bars.' : 'Hide the bottom bar. To bring it back, move the mouse to the very bottom of the page and click the eye. Alt+Shift+H hides or shows both bars.'} onClick={() => toggleBar(props.bar)}>
      <Icon name="eyeOff" size={13} />
    </button>
  );
}

/** How near a page's edge, in pixels, the pointer calls a hidden bar's eye up, and how far off it lets it go. */
const EDGE_IN = 8;
const EDGE_OUT = 44;

/** With a bar away, its eye at the page's edge: seen only while the pointer is there, or always where there is no pointer to bring (styles.css). */
function ShowBar(props: { bar: Bar }) {
  const [near, setNear] = createSignal(false);
  onMount(() => {
    const onMove = (e: PointerEvent) => {
      const d = props.bar === 'top' ? e.clientY : innerHeight - e.clientY;
      // Not in the middle of a drag: a drawing or a chart pulled to the edge.
      if (near()) setNear(d <= EDGE_OUT);
      else if (d <= EDGE_IN && e.buttons === 0) setNear(true);
    };
    addEventListener('pointermove', onMove, { passive: true });
    onCleanup(() => removeEventListener('pointermove', onMove));
  });
  return (
    <button class={`show-bar ${props.bar}`} classList={{ near: near() }} onClick={() => toggleBar(props.bar)}>
      <Icon name="eye" size={13} />
      <span>{tl(props.bar === 'top' ? 'Show the top bar' : 'Show the bottom bar')}</span>
    </button>
  );
}

/** The chart in use: its heatmap, bar replay and strategy tester. */
function ChartTools() {
  const chart = () => targetChart();
  const tools = () => {
    controllersChanged();
    const c = chart();
    return trainingOpen() || !c ? undefined : chartControllers.get(c.id)?.tools;
  };
  const on = () => (chart() ? panelTitle(chart()!) : '');
  return (
    <Show when={tools()}>
      {(t) => (
        <span class="chart-tools">
          <Show when={t().heatFits()}>
            <button class="heat-btn" classList={{ on: t().heatOn() }} aria-pressed={t().heatOn()} aria-label={tl('Heatmap')} data-tip={tlf('Show the order-book heatmap on the active chart ({0}). When it is on, click again for its settings.', on())} onPointerDown={(e) => e.stopPropagation()} onClick={() => t().heat()}>
              <Icon name="flame" size={12} />
              <span>{tl('Heatmap')}</span>
            </button>
          </Show>
          <button class="replay-btn" classList={{ on: t().replayOn() }} aria-pressed={t().replayOn()} aria-label={tl('Bar replay')} data-tip={tlf('Replay past bars on the active chart ({0}). Pick a bar to hide everything after it, then play the market forward.', on())} onClick={() => t().replay()}>
            <Icon name="replay" size={12} />
            <span>{tl('Replay')}</span>
          </button>
          <button class="tester-btn" classList={{ on: t().testerOn() }} aria-pressed={t().testerOn()} aria-label={tl('Strategy tester')} data-tip={tlf('Backtest a strategy on the active chart ({0}), using the bars it shows', on())} onClick={() => t().tester()}>
            <Icon name="flask" size={12} />
            <span>{tl('Backtest')}</span>
          </button>
        </span>
      )}
    </Show>
  );
}

function StatusBar() {
  return (
    <footer class="statusbar">
      <span class="ver">v{import.meta.env.VERSION}</span>
      <span class="caps">{focusedPanel() ? panelTitle(focusedPanel()!) : tl('no panel focused')}</span>
      <For
        each={[
          ['a–z', 'symbol'],
          ['0–9', 'timeframe'],
          ['/', 'indicators'],
          [MAC ? '⌘K' : 'Ctrl+K', 'commands'],
          ['?', 'help'],
        ]}
      >
        {([key, label]) => (
          <span class="hint-key">
            <kbd>{key}</kbd>
            {tlx('status', label!)}
          </span>
        )}
      </For>
      <Show when={!mobile()}>
        <ChartTools />
      </Show>
      <span class="spacer" />
      <span classList={{ warn: saveState() === 'local' || saveState() === 'conflict' }}>{tl(SAVE_TEXT[saveState()])}</span>
      <button
        class="msgr-btn"
        classList={{ on: messengerOpen() }}
        data-tip="Stonky messenger — talk with everyone here"
        aria-label={tlf('Stonky messenger, {0} online', online())}
        aria-expanded={messengerOpen()}
        onClick={() => setMessengerOpen((v) => !v)}
      >
        <Icon name="chat" size={13} />
        <span class="dot" aria-hidden="true" />
        <span class="num">{online() || '·'}</span>
        <span class="lbl">{tl('online')}</span>
        <Show when={devUnread() && !messengerOpen()}>
          <span class="msgr-new" data-tip="A new message from Stonky's developer" />
        </Show>
      </button>
      <Show when={!mobile()}>
        <HideBar bar="foot" class="bar-eye" />
      </Show>
      <Show when={messengerOpen()}>
        <Messenger onClose={() => setMessengerOpen(false)} />
      </Show>
    </footer>
  );
}

function Overlays() {
  return (
    <Show when={overlay()} keyed>
      {(o) => {
        switch (o.kind) {
          case 'symbol': {
            const panel = o.panelId ? (doc.panels[o.panelId] ?? detached[o.panelId]) : undefined;
            return (
              <SymbolSearch
                initial={o.initial}
                title={panel?.type === 'watchlist' ? tl('Add to watchlist') : tl('Symbol')}
                current={panel && panel.type !== 'watchlist' ? marketOf(panel) : undefined}
                ratios={panel?.type !== 'watchlist' && !o.exchange}
                exchange={o.exchange}
                timeframe={panel && panel.type !== 'watchlist' ? timeframeOf(panel) : undefined}
                onClose={closeOverlay}
                onSelect={(market) => {
                  closeOverlay();
                  pickMarket(o.panelId, market, o.at);
                }}
              />
            );
          }
          case 'indicators': {
            const panel = doc.panels[o.panelId] ?? detached[o.panelId];
            if (panel?.type !== 'chart') return null;
            return <IndicatorPicker panel={panel} onClose={closeOverlay} />;
          }
          case 'tpoSettings': {
            const panel = doc.panels[o.panelId] ?? detached[o.panelId];
            return panel?.type === 'chart' ? <TpoSettings panel={panel} onClose={closeOverlay} /> : null;
          }
          case 'palette':
            return <CommandPalette commands={commands()} onClose={closeOverlay} />;
          case 'settings':
            return <Settings onClose={closeOverlay} />;
          case 'help':
            return <Help onClose={closeOverlay} />;
          case 'interval':
            return <IntervalInput panelId={o.panelId} initial={o.initial} onClose={closeOverlay} />;
          case 'goto':
            return <GoToDate onGo={(at) => chartControllers.get(o.panelId)?.goTo(at)} onClose={closeOverlay} />;
        }
      }}
    </Show>
  );
}

/** The workspace's picture: saved, or in the Frame window. */
const shot = (how: 'shootWorkspace' | 'frameWorkspace') => void import('../lib/workspace-shot').then((m) => m[how]()).catch((e) => toast({ tone: 'warn', title: tl('Workspace picture not saved'), body: String(e?.message ?? e) }));

/**
 * The browser's own menu — Reload, Save as, Inspect — is never what is wanted
 * over a chart or a list, and it buries the app's own menus. Panels that have
 * one have already shown it by the time this runs. Text fields keep theirs,
 * where Paste is the point, and so do links, for Copy link address.
 */
function onContextMenu(e: MouseEvent): void {
  if (isTypingTarget(e.target)) return;
  if (e.target instanceof HTMLElement && e.target.closest('a[href]')) return;
  e.preventDefault();
}

/** Search engines and link previews, which render the page but do not trade from it. */
const IS_CRAWLER = /bot\b|crawler|spider|slurp|facebookexternalhit|bingpreview|embedly|preview/i.test(navigator.userAgent);

export function App() {
  const [engineError, setEngineError] = createSignal<string | null>(null);
  /** A Trade panel in the layout, a tab behind another included: nothing pops up over trading. */
  const trading = () => Object.values(doc.panels).some((p) => p.type === 'trade');
  useDismiss(topMenu, () => setTopMenu(null));
  const toggle = (menu: 'layouts' | 'grid') => setTopMenu(topMenu() === menu ? null : menu);
  // The engine keeps the charts' crosshairs and time in step itself, as the layout's switches say.
  createEffect(() => send({ t: 'sync', crosshair: doc.sync.crosshair, time: doc.sync.time }));
  applyTheme();
  // The chart last used names the browser tab, with its live price. A search
  // engine's crawler keeps the page's own title, which says what the site is.
  const pageTitle = document.title;
  if (!IS_CRAWLER) {
    createEffect(() => {
      const chart = targetChart();
      // A dot first while this tab holds alerts no server weighs: closing it stops them.
      const held = pageOnlyAlerts() > 0 ? '● ' : '';
      document.title = held + (chart ? tabTitle(marketOf(chart), lastPrice(chart.id)) : pageTitle);
    });
  }
  onMount(() => {
    const chart = targetChart();
    if (chart) focusPanel(chart.id);
    // A link from Telegram opens its chart once the layout is in; new signals are told as they come.
    void syncWithServer().then(() => /[?&](signal|market|script|indicator|bt)=/.test(location.search) && void import('../lib/deeplink').then((m) => m.followLink()));
    startAlerts();
    // Signed out by the server or another browser: said once, with the way back.
    const notice = takeNotice();
    if (notice) toast({ tone: 'info', title: 'Signed out', body: notice, action: () => setOverlay({ kind: 'settings' }) }, 30_000);
    if (!IS_CRAWLER) {
      tellPresence();
      void loadFormulas();
      watchAnnouncements();
      setTimeout(() => void import('../lib/signal-alerts').then((m) => m.watchSignals()), 4_000);
    }
    addEventListener('keydown', onKeyDown);
    addEventListener('contextmenu', onContextMenu);
    // An error nobody caught is said, not swallowed: in an update it also ends
    // the rest of that update, and a phone has no console to read it in.
    const told = new Set<string>();
    addEventListener('error', (e) => {
      // Another site's script, the browser's ResizeObserver notice, or said already (errors.ts).
      if (quietError(e.message, e.filename, location.origin, told)) return;
      told.add(e.message);
      toast({ tone: 'warn', title: 'Something went wrong', body: e.message }, 20_000);
    });
    const off = onEngineFailure(setEngineError);
    onCleanup(() => {
      removeEventListener('keydown', onKeyDown);
      removeEventListener('contextmenu', onContextMenu);
      off();
    });
  });

  return (
    <div class="shell" classList={{ 'no-top': barOff('top'), 'no-foot': barOff('foot') }}>
      <header class="topbar">
        {/* Home: out of the journal or paper trading, back to the workspace. */}
        <button class="brand-home" data-tip="Go back to the workspace" aria-label={tl('Home')} onClick={() => (setSectionOpen(null), setTrainingOpen(false), closeOverlay())}>
          <Brand />
        </button>
        <button class="item" data-tip="Commands (/ or Ctrl K)" onClick={() => setOverlay({ kind: 'palette' })}>
          <Icon name="command" size={12} /> <span>{tl('Commands')}</span> <kbd>{MAC ? '⌘K' : 'Ctrl K'}</kbd>
        </button>
        <HideBar bar="top" class="item icon" />
        <TopSections />
        <button class="item" classList={{ on: trainingOpen() }} data-tip="Paper trade Binance BTC, ETH and SOL in USDT at live prices. Crypto must be turned on." onClick={() => (setSectionOpen(null), setTrainingOpen(!trainingOpen()))}>
          <Icon name="indicators" size={12} /> <span>{tl('Crypto Paper')}</span>
        </button>
        <span class="layout-at">
          <button class="item" classList={{ on: topMenu() === 'layouts' }} data-tip={tlf('Layouts: recommended, your own, and as a file — {0} in use', doc.name)} onPointerDown={(e) => e.stopPropagation()} onClick={() => toggle('layouts')}>
            <Icon name="layout" size={12} /> <span>{tl('Layouts')}</span>
          </button>
          <Show when={topMenu() === 'layouts'}>
            <LayoutsMenu onClose={() => setTopMenu(null)} />
          </Show>
        </span>
        <Show when={!mobile()}>
          <Desktops />
        </Show>
        <span class="spacer" />
        <button
          class="item icon"
          classList={{ on: markupOpen() }}
          data-tip="Mark up the whole workspace, then save or copy the picture (Alt+Shift+D). Marks stay fixed on the screen. For marks that follow price, use the chart's drawing tools."
          aria-pressed={markupOpen()}
          onClick={toggleMarkup}
        >
          <Icon name="highlighter" size={13} />
        </button>
        <button
          class="item icon"
          data-tip="Save a sharp picture of the whole workspace as a 4K-wide PNG"
          onClick={() => shot('shootWorkspace')}
        >
          <Icon name="camera" size={13} />
        </button>
        <button class="item icon" data-tip="Frame a picture of the workspace, then copy or save it" onClick={() => shot('frameWorkspace')}>
          <Icon name="frame" size={13} />
        </button>
        <span class="layout-at end">
          <button class="item icon" classList={{ on: topMenu() === 'grid' }} data-tip="Charts on screen, and what they keep in step" aria-label={tl('Charts on screen')} onPointerDown={(e) => e.stopPropagation()} onClick={() => toggle('grid')}>
            <LayoutIcon />
          </button>
          <Show when={topMenu() === 'grid'}>
            <LayoutPicker onClose={() => setTopMenu(null)} />
          </Show>
        </span>
        <BrokerStatus />
        <Health />
        <Show when={pageOnlyAlerts()}>
          {(n) => (
            <button class="item held-alerts" data-tip="These alerts are checked by this browser alone: under 15m, or past what the server weighs for you. Closing the last Stonky tab stops them." onClick={showAlertsPanel}>
              <span class="dot">●</span>
              <span class="long">{n() === 1 ? tl('1 alert needs this tab open') : `${n()} ${tl('alerts need this tab open')}`}</span>
              <span class="short">{n()}</span>
            </button>
          )}
        </Show>
        <button class="item icon alerts-btn" data-tip="Alerts" aria-label={unread() > 0 ? `${tl('Alerts')} (${unread()})` : tl('Alerts')} onClick={showAlertsPanel}>
          <Icon name="alarm" size={13} />
          <Show when={unread() > 0}>
            <span class="al-badge">{unread()}</span>
          </Show>
        </button>
        <Clock />
        <button class="item icon" data-tip="Settings and colours" aria-label={tl('Settings')} onClick={() => setOverlay({ kind: 'settings' })}>
          <Icon name="settings" size={16} />
        </button>
        <button class="item icon" data-tip="Keyboard shortcuts (?)" aria-label={tl('Keyboard shortcuts')} onClick={() => setOverlay({ kind: 'help' })}>
          <span>?</span>
        </button>
      </header>
      <main style={{ display: 'flex', 'flex-direction': 'column', 'min-height': '0', overflow: 'hidden', position: 'relative' }}>
        {/* Atop the workspace, inside its row of the shell's grid: shown or not, the rows stay. */}
        <AnnouncementBar />
        <Show when={engineError()}>{(message) => <div class="banner">{tl('▲ Charts cannot be drawn:')} {message()}</div>}</Show>
        <Layout />
        {/* Under training, which covers it the moment its code has arrived. */}
        <Show when={covered()}>
          <p class="opening muted">{tl('Opening…')}</p>
        </Show>
        {/* A top-bar section in its drawer, beside the charts; keyed, another section starts its own. */}
        <Show when={!mobile() && sectionOpen()} keyed>
          {(type) => <SectionDrawer type={type as PanelType} onClose={() => setSectionOpen(null)} />}
        </Show>
        <Show when={trainingOpen()}>
          <Training chart={ChartPanel} />
        </Show>
        {/* Last, over all of it, and within what the camera pictures. */}
        <Show when={markupOpen()}>
          <Markup onClose={() => setMarkupOpen(false)} />
        </Show>
      </main>
      <StatusBar />
      <Show when={barOff('top')}>
        <ShowBar bar="top" />
      </Show>
      <Show when={barOff('foot')}>
        <ShowBar bar="foot" />
      </Show>
      {/* With a chart to draw on, the Winner Study's own too, and no other section open over it. A phone has its starred tools in the chart's bottom bar instead. */}
      <Show when={!mobile() && favsOnChart() && drawFavs().length > 0 && (trainingOpen() || studyKeys().some((k) => detached[k.panel]) || (!sectionOpen() && (chartShown() || studyKeys().length > 0)))}>
        <FavBar />
      </Show>
      <Overlays />
      <Show when={asked()} keyed>
        {(q) => <Ask q={q} />}
      </Show>
      {/* Keyed: opened again on another formula, it starts over on that one. */}
      <Show when={editing()} keyed>
        {(e) => <FormulaEditor id={e.id} seed={e.seed} panelId={e.panelId} />}
      </Show>
      <TicketHost />
      <Toasts />
    </div>
  );
}
