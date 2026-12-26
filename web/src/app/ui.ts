/** Page-wide UI state that is not part of the saved workspace. */
import { createSignal } from 'solid-js';
import type { DrawingPoint, MagnetMode } from '../engine/protocol';
import type { ChartKind, Drawing } from '../lib/api';
import type { Style } from '../lib/drawing-style';
import { readJson, readPref, writePref } from '../lib/prefs';

export type Overlay =
  | { kind: 'symbol'; panelId: string | null; initial: string; /** Where in a watchlist to add it. */ at?: number; /** The exchange the search opens on: a trading account's. */ exchange?: string }
  | { kind: 'indicators'; panelId: string }
  | { kind: 'tpoSettings'; panelId: string }
  | { kind: 'palette' }
  | { kind: 'settings' }
  | { kind: 'help' }
  /** A timeframe typed (`15`, `1D`), begun with the key that opened it; or a date for the chart to go to. */
  | { kind: 'interval'; panelId: string; initial: string }
  | { kind: 'goto'; panelId: string };

/** Whether this server follows crypto (`/api/health`): off, the symbol search offers none of it. */
export const [cryptoOn, setCryptoOn] = createSignal(true);
/** The Winner Study on the page: its panel, and the chart in it that keys typed there are for. */
export const [studyKeys, setStudyKeys] = createSignal<readonly { panel: string; chart: string }[]>([]);

export const [overlay, setOverlay] = createSignal<Overlay | null>(null);

/** Dialogs whose code is made ready once the page has come up and gone quiet, each in an idle moment of its
 *  own, so the first open draws at once (their files are prefetched: preload.ts). */
export const ready = (...dialogs: { preload(): unknown }[]): void =>
  addEventListener('load', () => setTimeout(() => dialogs.forEach((d) => idle(() => d.preload())), 3000), { once: true });
/** In a quiet moment, or within two seconds: a page drawing charts all the time may have none. */
export const idle = (run: () => void): unknown => ('requestIdleCallback' in self ? requestIdleCallback(run, { timeout: 2000 }) : setTimeout(run, 50));
export const closeOverlay = (): void => void setOverlay(null);

/** The study or layer whose settings are open, on which chart. They stay beside the chart rather than over it, so a change is seen as it lands. */
export const [studyEditing, setStudyEditing] = createSignal<{ panelId: string; id: string } | null>(null);

/** What the keyboard and the command palette can ask of a mounted chart. */
export interface ChartController {
  key(key: string): Promise<boolean>;
  /** Arm a drawing tool, or disarm it when it is the one armed. */
  tool(kind: string): void;
  /** The heatmap, bar replay and strategy tester, whose buttons are in the bar at the foot. */
  tools?: { heatFits(): boolean; heatOn(): boolean; heat(): void; replayOn(): boolean; replay(): void; testerOn(): boolean; tester(): void };
  /** In a bar replay: what came after its bar is not to be told. */
  replaying?(): boolean;
  resetView(): void;
  showRange(days: number | null): void;
  /** Undo or redo the last drawing change; false when there was none. */
  undo(): boolean;
  redo(): boolean;
  /** Copy a picture of the chart, or save the file instead. */
  capture(save: boolean): void;
  /** For the drawing rail: why drawing is off — the server out of reach — or null. */
  offline(): string | null;
  canUndo(): boolean;
  canRedo(): boolean;
  /** The drawing selected, to delete; and how many there are on this market, to clear. */
  selected(): number | null;
  deleteSelected(): void;
  drawingCount(): number;
  clearDrawings(): void;
  /** Drawings Clear took off this market in the last day, kept in this browser, and putting them back. */
  clearedCount(): number;
  restoreCleared(): void;
  /** The chart's id, and its drawings for the layers panel: each one shown,
   *  restyled (hidden, grouped), copied or deleted from there. */
  id: string;
  drawings(): { id: number; kind: string; label: string | null; style: Record<string, string | number | boolean>; createdAt: number }[];
  selectDrawing(id: number | null): void;
  restyleDrawing(id: number, patch: Record<string, string | number | boolean>): void;
  cloneDrawing(id: number): void;
  removeDrawing(id: number): void;
  /** Ctrl+C on the selected drawing, Ctrl+V of the one copied: false when there was none. */
  /** Whether a drawing of the reader's is picked, which the arrow keys then move. */
  picked(): boolean;
  /** A crossing alert at the price under the pointer; and the chart brought to a time. */
  addAlert(): void;
  goTo(at: number): void;
  copySelected(): boolean;
  paste(): boolean;
  /** Shift+B / Shift+S: the paper order ticket on this chart's stock; false where it trades nothing (an index, crypto). */
  trade?(side: 'buy' | 'sell'): boolean;
}

/**
 * A price field waiting for a chart click: while one has focus (and until
 * another field takes it), a click on a chart fills it with the price there
 * instead of panning. `pickPrice` wires a field to it.
 */
export const [pricePick, setPricePick] = createSignal<{ set(price: number): void } | null>(null);

/** Props for an <input> whose price a chart click can fill: `{...pickPrice(setX)}`. */
export const pickPrice = (set: (price: number) => void) => ({
  'data-pick': '',
  onFocus: () => setPricePick({ set }),
});

// Another field taken leaves the chart to its own clicks again; a click on a chart takes no focus.
if (typeof document !== 'undefined') {
  document.addEventListener('focusin', (e) => {
    if (pricePick() && !(e.target instanceof HTMLElement && e.target.hasAttribute('data-pick'))) setPricePick(null);
  });
  document.addEventListener('keydown', (e) => e.key === 'Escape' && pricePick() && setPricePick(null));
}

/** The section Settings opens on: the last one, or the one asked for (a Trade panel asks for trading). */
export const [settingsSection, setSettingsSection] = createSignal('account');

/** The chart whose layers panel is open, by id. */
export const [layersOpen, setLayersOpen] = createSignal<string | null>(null);

export const chartControllers = new Map<string, ChartController>();
/**
 * A market's drawings changed somewhere else: on another chart of it, which says
 * what became of one and which it was, or in the journal, whose word is to read
 * them again. Charts of a market all show its drawings, on every timeframe.
 */
export interface DrawingNews {
  market: string;
  /** Candles and TPO keep their drawings apart; left out, either. */
  chart?: ChartKind;
  /** The panel it happened on, which has it already. */
  from?: string;
  saved?: Drawing;
  gone?: number;
}
export const [drawingsChanged, setDrawingsChanged] = createSignal<DrawingNews | null>(null, { equals: false });
/** Bumped as charts come and go, so a rail looking a chart up finds it. */
export const [controllersChanged, setControllersChanged] = createSignal(0);

/**
 * The drawing tool armed, one for every chart: a tool picked on the rail draws
 * on whichever chart is clicked next, and is put down once that drawing is done.
 */
export const [armedTool, setArmedTool] = createSignal('');
/** One rail at the workspace's left for its charts, once it shows more than one; each chart then keeps none of its own. */
export const [sharedRail, setSharedRail] = createSignal(false);

export type { MagnetMode };

/** Up and Down in a panel with a list of its own to walk, by the panel's id: true when it took the key. */
export const panelSteps = new Map<string, (step: number) => boolean>();

/** Alt + the key arms a drawing tool on the chart in use. Alt+R resets the
 *  chart's view and Alt+I turns its price scale upside down (App.tsx).
 *  By `KeyboardEvent.code`: on a Mac, Alt changes the letter `key` reports. */
export const TOOL_KEYS: Record<string, string> = {
  KeyT: 'trendline',
  KeyH: 'horizontal',
  KeyV: 'vertical',
  KeyC: 'cross',
  KeyX: 'cross',
  KeyJ: 'ray',
  'Shift+KeyR': 'rect',
  'Shift+KeyC': 'channel',
  KeyF: 'fib',
  KeyN: 'text',
  KeyM: 'ruler',
  KeyU: 'long',
  KeyD: 'short',
  KeyB: 'brush',
  KeyO: 'path',
};
/** A tool's key as it is written: `Alt+T`, `Alt+Shift+R`. */
export const toolKey = (kind: string): string | undefined => {
  const code = Object.entries(TOOL_KEYS).find(([, k]) => k === kind)?.[0];
  return code && `Alt+${code.replace('Key', '')}`;
};
/** A Mac, where Cmd does what Ctrl does elsewhere, and Ctrl with a click is a right-click. */
export const MAC = /Mac|iPhone|iPad/.test(navigator.platform);
/** A phone, where the workspace is one chart and a menu (Layout's MobileShell).
 *  Set by the layout, read by the chart, whose toolbar carries the button. */
export const [mobile, setMobile] = createSignal(false);
/** Whether that menu is open. */
export const [mobileMenu, setMobileMenu] = createSignal(false);
/** The section the top bar opened in its drawer beside the workspace (app/sections.ts): a panel type, or none. */
export const [sectionOpen, setSectionOpen] = createSignal<string | null>(null);
/** Markup over the workspace (markup/Markup): drawn on, its panels held still. */
/** The top bar and the bar at the foot, each put away for a quiet screen: kept in this browser. */
export type Bar = 'top' | 'foot';
const [barsOff, setBarsOff] = createSignal<Record<Bar, boolean>>({ top: readPref('bar-top') === 'off', foot: readPref('bar-foot') === 'off' });
/** Never on a phone, whose bars are its menus. */
export const barOff = (bar: Bar): boolean => !mobile() && barsOff()[bar];
export function setBarOff(bar: Bar, off: boolean): void {
  setBarsOff((b) => ({ ...b, [bar]: off }));
  writePref(`bar-${bar}`, off ? 'off' : 'on');
}

export const [markupOpen, setMarkupOpen] = createSignal(false);
/** Markup's own Done, while it is up: what is typed is written down and the marks kept. */
export const markupDone: { run: (() => void) | null } = { run: null };
/** Its button: on, and pressed again, off as Done puts it off. */
export const toggleMarkup = (): void => void (!markupOpen() ? setMarkupOpen(true) : markupDone.run ? markupDone.run() : setMarkupOpen(false));
/** The training view over the workspace, and the id its chart goes by. */
export const [trainingOpen, setTrainingOpen] = createSignal(false);
export const TRAINING_CHART = 'training-chart';
/** The workspace is under one of them: unseen, its charts stop drawing and its panels are not laid out. */
export const covered = (): boolean => trainingOpen();

/** Alt + Shift + this key turns the magnet through off, weak and strong (Alt+G is TradingView's go to a date). */
export const MAGNET_KEY = 'KeyG';
/** Alt + this key copies a picture of the chart, as Alt+S does; with shift, saves the file. */
export const CAPTURE_KEY = 'KeyK';

/** The drawing magnet, one setting for every chart, remembered by this browser. */
const MAGNETS: readonly MagnetMode[] = ['off', 'weak', 'strong'];
const storedMagnet = readPref('magnet');
export const [magnet, setMagnetSignal] = createSignal<MagnetMode>(MAGNETS.includes(storedMagnet as MagnetMode) ? (storedMagnet as MagnetMode) : 'off');
export function setMagnet(mode: MagnetMode): void {
  setMagnetSignal(mode);
  writePref('magnet', mode);
}
/** A mouse wheel's notch zooms in one step (the default), or glides out over a few frames. One setting for every chart, in this browser. */
export const [smoothZoom, setSmoothZoomSignal] = createSignal(readPref('smoothZoom') === '1');
export function setSmoothZoom(on: boolean): void {
  setSmoothZoomSignal(on);
  writePref('smoothZoom', on ? '1' : '0');
}

/** Off, weak, strong, off again. */
export const cycleMagnet = (): void => setMagnet(MAGNETS[(MAGNETS.indexOf(magnet()) + 1) % MAGNETS.length]!);

/**
 * What every chart leaves out or holds still, from the rail's eye and lock:
 * drawings, indicators, and the positions and orders on it hidden; drawings
 * the pointer passes through, indicators whose legend buttons are put away.
 * Only a view: nothing on the drawings or the workspace changes. Remembered by this browser.
 */
export interface ChartView {
  hideDrawings: boolean;
  hideIndicators: boolean;
  hidePositions: boolean;
  lockDrawings: boolean;
  lockIndicators: boolean;
}
const storedView = readJson('chartView');
const viewKey = (k: keyof ChartView) => !!storedView && typeof storedView === 'object' && (storedView as Record<string, unknown>)[k] === true;
export const [chartView, setChartViewSignal] = createSignal<ChartView>({
  hideDrawings: viewKey('hideDrawings'),
  hideIndicators: viewKey('hideIndicators'),
  hidePositions: viewKey('hidePositions'),
  lockDrawings: viewKey('lockDrawings'),
  lockIndicators: viewKey('lockIndicators'),
});
export function setChartView(patch: Partial<ChartView>): void {
  const next = { ...chartView(), ...patch };
  setChartViewSignal(next);
  writePref('chartView', JSON.stringify(next));
}

/** A pattern the Signal panel opened, drawn on the charts of its market until
 *  it is closed or kept (ChartPanel). Shown, not saved. */
export interface ShownPattern {
  market: string;
  side: 'bear' | 'bull';
  drives: { at: number; price: number }[];
  score: number;
  divergence: boolean;
  /** At the line: the third drive is price reaching it now, not yet a closed bar. */
  stage?: 'line';
  /** The trade, from the bar it was entered on: take-profits and the stop. */
  levels?: { tp: number[]; sl: number };
  enteredAt?: number;
  /** The length of bar it was found on, which the chart frames it at; four hours where not said. */
  timeframe?: string;
  /** The limit entry, from the bar it was set on to the end of its two days. */
  limit?: { price: number; from: number; until: number };
}
export const [shownPattern, setShownPattern] = createSignal<ShownPattern | null>(null);

/** Journal trades drawn where each was entered and closed (lib/trade-journal `pictureOf`), on
 *  the charts of their market until closed or saved (ChartPanel). Shown, not saved. */
export interface ShownTrades {
  market: string;
  /** The length of bar the chart frames them at. */
  timeframe: string;
  /** The first entry and the last close. */
  from: number;
  to: number;
  parts: { kind: string; points: DrawingPoint[]; label: string | null; style: Style }[];
  /** Over the chart: the pair, and how the trades went. */
  title: string;
  summary: string;
  tone: 'bull' | 'bear' | '';
}
export const [shownTrades, setShownTrades] = createSignal<ShownTrades | null>(null);

/** What the order system lays over a market's charts — its orders, positions, fills and algos — by market (trade/chart-live). */
export const [liveShapes, setLiveShapes] = createSignal<Record<string, ShownTrades['parts']>>({});

/** Paper orders, positions and the open order ticket's lines over a stock's charts, by market (trade/paper-lines). */
export const [paperShapes, setPaperShapes] = createSignal<Record<string, ShownTrades['parts']>>({});

/** A chart's settings, open at one tab: `null`, shut. */
export const [chartSettings, openChartSettings] = createSignal<{ panelId: string; tab?: import('../lib/chart-options').Tab } | null>(null, { equals: false });

/** A picture of the charts is being taken: what is not for pictures is sent to them without (lib/my-position), and back at once. */
export const [picturing, setPicturing] = createSignal(false);

/** The panel whose tab is being dragged, while it is. */
export const [dragging, setDragging] = createSignal<string | null>(null);

/** A bare-letter shortcut must never fire while someone is typing. */
export function isTypingTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.tagName === 'SELECT' || target.isContentEditable;
}
