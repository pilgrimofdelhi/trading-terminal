/**
 * "Apply to all charts" (components/ApplyCharts) and which charts the reader's
 * own trades stand on (components/TradesSettings). Pure: changes a draft of the
 * workspace, and gives what puts it back.
 */
import type { ChartPanelState, WorkspaceDoc } from '../workspace/model';
import { TAB_FIELDS, TAB_KEYS } from './chart-options';
import { MINE } from './my-position';
import { splitList, type StudyStyles } from './study-style';
import { TRADES } from './trade-marks';

export interface Parts {
  /** Colours, labels, margins, event marks: all of the look but the trades. */
  look: boolean;
  /** Candles, bars or line, and how the price scale reads. */
  type: boolean;
  /** `same`: the same indicators, set and coloured the same. `design`: only the colours and lines of those both have. */
  studies: 'same' | 'design' | 'no';
  trades: boolean;
}

/** Worked out from the others (App, ChartSettings `save`), never copied. */
export const DERIVED = ['studyUp', 'studyDown', 'measureUp', 'measureDown'];
const TRADE_KEYS = TAB_KEYS.trades;
const LOOK_KEYS = [...new Set([...TAB_KEYS.candles, ...TAB_KEYS.labels, ...TAB_KEYS.scales, ...TAB_KEYS.events, ...TAB_KEYS.trends, ...TAB_KEYS.look])];
const TYPE_FIELDS = Object.keys({ ...TAB_FIELDS.candles, ...TAB_FIELDS.scales }).filter((k) => k !== 'axisLeft') as (keyof ChartPanelState)[];
const STUDY_FIELDS = ['studies', 'hidden', 'removed', 'studyStyles', 'paneWeights', 'pctApart'] as const;

const filled = (o: Record<string, string>) => (Object.keys(o).length ? o : undefined);
const without = (o: Record<string, string> | undefined, gone: (k: string) => boolean) => filled(Object.fromEntries(Object.entries(o ?? {}).filter(([k]) => !gone(k))));

/** `to`'s styles with the design of `from` for each indicator and built-in layer both have; one with other numbers (EMA 20, EMA 50) takes that of the first of its kind. */
export function withDesign(from: Pick<ChartPanelState, 'studies' | 'studyStyles'>, to: Pick<ChartPanelState, 'studies' | 'studyStyles'>): StudyStyles {
  const [mine, theirs] = [splitList(from.studies), splitList(to.studies)];
  const kind = (id: string) => id.split(':')[0];
  const owner = (key: string) => key.slice(0, key.indexOf('/'));
  const pair = new Map(theirs.flatMap((id) => {
    const of = mine.includes(id) ? id : mine.find((x) => kind(x) === kind(id));
    return of ? [[id, of] as const] : [];
  }));
  // A built-in layer (the ribbon, volume) is no study of either's list.
  const layer = (o: string, list: string[]) => !list.includes(o);
  const out: StudyStyles = Object.fromEntries(Object.entries(to.studyStyles ?? {}).filter(([k]) => !pair.has(owner(k)) && !layer(owner(k), theirs)));
  for (const [key, value] of Object.entries(from.studyStyles ?? {})) {
    if (layer(owner(key), mine)) out[key] = value;
    for (const [id, of] of pair) if (of === owner(key)) out[id + key.slice(of.length)] = value;
  }
  return out;
}

/**
 * The chart `id`'s settings given to the other charts: those of its layout, or of every layout.
 * How many got them, and what puts each back as it was.
 */
export function applyCharts(d: WorkspaceDoc, id: string, parts: Parts, everywhere: boolean, now = Date.now()): { charts: number; undo(d: WorkspaceDoc): void } {
  const from = d.panels[id];
  if (from?.type !== 'chart') return { charts: 0, undo: () => {} };
  const src = structuredClone(from);
  const given = (k: string) => (TRADE_KEYS.includes(k) ? parts.trades : parts.look);
  const keys = [...(parts.look ? LOOK_KEYS : []), ...(parts.trades ? TRADE_KEYS : [])];
  const own = Object.fromEntries(Object.entries(src.chartTheme ?? {}).filter(([k]) => given(k) && !DERIVED.includes(k)));
  const look = { ...d.theme, ...own };
  const others = everywhere ? d.desktops.filter((x) => x.panels) : [];
  const was = structuredClone({ theme: d.theme, panels: d.panels, others: others.map((x) => ({ id: x.id, theme: x.theme, panels: x.panels! })) });
  let charts = 0;

  // The look becomes the layout's own, which every chart in it follows.
  Object.assign(d.theme, own);
  for (const x of others) {
    const theme = { ...x.theme };
    for (const k of keys) {
      if (look[k] === undefined) delete theme[k];
      else theme[k] = look[k]!;
    }
    x.theme = theme;
    x.savedAt = now;
  }
  for (const p of [d.panels, ...others.map((x) => x.panels!)].flatMap((l) => Object.values(l))) {
    if (p.type !== 'chart') continue;
    if (keys.length) p.chartTheme = without(p.chartTheme, (k) => (DERIVED.includes(k) ? parts.look : given(k)));
    if (p.id === id) continue;
    charts++;
    const take = (fields: readonly (keyof ChartPanelState)[]) => Object.assign(p, structuredClone(Object.fromEntries(fields.map((k) => [k, src[k]]))));
    if (parts.look) take(['infoShut', 'axisLeft']);
    if (parts.trades) take(['buySell']);
    if (parts.type) take(TYPE_FIELDS);
    if (parts.studies === 'same') take(STUDY_FIELDS);
    else if (parts.studies === 'design') p.studyStyles = withDesign(src, p);
  }

  const FIELDS = ['chartTheme', 'infoShut', 'axisLeft', 'buySell', ...TYPE_FIELDS, ...STUDY_FIELDS] as (keyof ChartPanelState)[];
  const back = (now: WorkspaceDoc['panels'] | undefined, then: WorkspaceDoc['panels']) => {
    for (const [pid, p] of Object.entries(then)) {
      const q = now?.[pid];
      if (p.type === 'chart' && q?.type === 'chart') Object.assign(q, structuredClone(Object.fromEntries(FIELDS.map((k) => [k, p[k]]))));
    }
  };
  return {
    charts,
    undo: (to) => {
      // A layout may have been switched since: each is found where it is held now.
      const held = (x?: { panels?: WorkspaceDoc['panels'] }) => x?.panels;
      const mineNow = id in to.panels ? to : to.desktops.find((x) => held(x) && id in held(x)!);
      if (mineNow) {
        mineNow.theme = structuredClone(was.theme);
        back(mineNow.panels, was.panels);
      }
      for (const w of was.others) {
        const x = to.desktops.find((y) => y.id === w.id);
        if (!x) continue;
        const at = x.panels ? x : to;
        at.theme = structuredClone(w.theme ?? {});
        back(at.panels, w.panels);
        x.savedAt = Date.now();
      }
    },
  };
}

const OWN = [TRADES.on, MINE.on];
/** The reader's position and buy/sell labels on one chart of the layout alone, a chart added later without them too; or on all. */
export function tradesOn(d: WorkspaceDoc, id: string, which: 'this' | 'all'): void {
  for (const k of OWN) {
    if (which === 'this') d.theme[k] = '0';
    else delete d.theme[k];
  }
  for (const p of Object.values(d.panels)) {
    if (p.type !== 'chart') continue;
    const left = without(p.chartTheme, (k) => (OWN as string[]).includes(k));
    p.chartTheme = which === 'this' && p.id === id ? { ...left, ...Object.fromEntries(OWN.map((k) => [k, '1'])) } : left;
  }
}
/** Which it is now; null where the charts are set one by one. */
export function tradesWhere(d: Pick<WorkspaceDoc, 'theme' | 'panels'>, id: string): 'this' | 'all' | null {
  const charts = Object.values(d.panels).filter((p): p is ChartPanelState => p.type === 'chart');
  const on = (p: ChartPanelState) => OWN.map((k) => (p.chartTheme?.[k] ?? d.theme[k] ?? '1') === '1');
  if (charts.every((p) => on(p).every(Boolean))) return 'all';
  return charts.every((p) => on(p).every((v) => v === (p.id === id))) ? 'this' : null;
}
