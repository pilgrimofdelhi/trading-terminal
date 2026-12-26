/**
 * The Winner Study's Export: a picture of its chart as it stands, with the
 * strips, facts and table ticked here, in the frame kept where one is on; and
 * the data as Markdown or CSV. The owner's tags and notes only where he ticks
 * them, in the data alone; never in a picture.
 */
import { createSignal, Show } from 'solid-js';
import { Dialog } from './Dialog';
import { call, chartSlot } from '../engine/client';
import { setPicturing } from '../app/ui';
import { CAPTURE_WIDE } from '../lib/capture';
import { canWrite, finished, frameHint, keep, openFrame } from '../lib/frame-out';
import { tl, tlf } from '../lib/i18n';
import { symbolOf, venueLabel } from '../lib/markets';
import { toast } from '../lib/toasts';
import { themeDefault } from '../lib/themes';
import { limitOf, restOf, styleOf, TREND_ITEMS, trendColour, trendOn } from '../lib/trend-options';
import type { History, Reading, Trend } from '../lib/winner-study';
import { trendName } from '../lib/winner-study';
import { studyCsv, studyFileName, studyText } from '../lib/winner-study-export';
import { errorText, type Notes } from '../lib/winner-study-live';
import { BREADTH_NAMES, MOVER_NAMES } from '../lib/trend-layer';
import { withFacts } from '../lib/winner-study-picture';
import { detached } from '../workspace/store';
import { behaviourFacts, setupFacts, TREND_COLS } from '../panels/winner-study-parts';
import './settings-look.css';

const STRIPS = [['trBreadth', 'Market breadth'], ['trMovers', '4% movers'], ['trGrowth', 'Sales and profit growth']] as const;
/** The strips' names in their legends (lib/trend-layer), and the lines of each. */
const NAMES: readonly (readonly string[])[] = [
  ...Object.entries(BREADTH_NAMES).map(([style, name]) => [name, ...(style === 'lines' ? ['tr20', 'tr50', 'tr200'] : ['trGood', 'trPoor'])]),
  ...Object.entries(MOVER_NAMES).map(([style, name]) => [name, ...(style === 'both' ? ['trUp4', 'trDown4'] : ['trGood', 'trPoor'])]),
  ['Sales and profit growth vs a year ago, %', 'growth'],
];
const frames = (n: number) => new Promise<void>((ok) => setTimeout(ok, n * 60));

export default function WinnerExport(props: { chartId: string; market: string; history: History; read: Reading; trend: Trend | null; look: Record<string, string>; set(k: string, v: string): void; notes: Notes | null; onClose(): void }) {
  const shown = Object.fromEntries(STRIPS.map(([k]) => [k, trendOn(props.look, k)]));
  const [strips, setStrips] = createSignal<Record<string, boolean>>(shown);
  const [facts, setFacts] = createSignal(true);
  const [table, setTable] = createSignal(true);
  const [notes, setNotes] = createSignal(false);
  const [busy, setBusy] = createSignal(false);
  const [trouble, setTrouble] = createSignal('');
  const timeframe = () => (detached[props.chartId]?.timeframe === '1w' ? 'Weekly' : 'Daily');
  const of = () => ({ kind: 'chart' as const, symbol: symbolOf(props.market), detail: `${timeframe()} · ${venueLabel(props.market)}` });
  const name = () => studyFileName(props.history, 'png');

  const cards = () => {
    if (!facts()) return [];
    const plain = (l: ReturnType<typeof behaviourFacts>) => l.map(([a, b]) => [tl(a), tl(b)] as const);
    const s = props.trend?.setup;
    return [{ title: tl('How this stock behaves'), rows: plain(behaviourFacts(props.history, props.read)) }, ...(s ? [{ title: tlf('{0}, on the day of the setup', tl(trendName(props.trend!))), rows: plain(setupFacts(s.traits, true)) }] : [])];
  };
  const rows = () => props.read.trends.filter((t) => t.kind !== 'false' || trendOn(props.look, 'trFalse'));
  const paint = async (): Promise<HTMLCanvasElement> => {
    const slot = chartSlot(props.chartId);
    if (!slot) throw new Error(tl('The chart is not on the page.'));
    // Strips ticked here and not on the chart, or the other way: there for the picture, and back.
    const other = STRIPS.filter(([k]) => strips()[k] !== shown[k]).map(([k]) => k);
    for (const k of other) props.set(k, strips()[k] ? '1' : '0');
    if (other.length) await frames(6);
    const { titled, HEAD } = await import('../lib/capture-title');
    // What each strip is, from its own legend on the page.
    const names = [...document.querySelectorAll<HTMLElement>(`.canvasbox[data-slot="${CSS.escape(slot)}"] .pane-legend`)].flatMap((el) => {
      const [name, ...lines] = NAMES.find(([n]) => el.textContent?.includes(tl(n!))) ?? [];
      return name ? [{ top: el.offsetTop - 3 + HEAD, text: tl(name), lines: (lines[0] === 'growth' ? (styleOf(props.look, 'trGrowth') === 'columns' ? ['trSales', 'trProfit'] : ['trGood', 'trPoor']) : lines).filter((k) => trendOn(props.look, k)).map((k) => { const i = TREND_ITEMS.find((x) => x.key === k)!; return [tl(i.name), trendColour(props.look, i, (n) => props.look[n] || themeDefault(n) || '#808080')] as const; }) }] : [];
    });
    setPicturing(true);
    try {
      const shot = call('capture', { id: slot, wide: CAPTURE_WIDE, mark: false });
      setPicturing(false);
      const got = await shot;
      const px = got.px;
      const chart = await titled(got, slot, { symbol: of().symbol, detail: of().detail });
      return withFacts(chart, px, names, cards(), table() ? { title: tl('Every trend of this stock'), head: [tl('Trend'), ...TREND_COLS.map((c) => tl(c.name))], rows: rows().map((t) => [t.n !== null ? String(t.n) : tl(trendName(t)), ...TREND_COLS.map((c) => c.text(t))]) } : null);
    } finally {
      setPicturing(false);
      for (const k of other) props.set(k, shown[k] ? '1' : '0');
    }
  };
  const work = async (f: () => Promise<void>) => {
    if (busy()) return;
    setBusy(true);
    setTrouble('');
    try {
      await f();
    } catch (e) {
      setTrouble(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  const picture = (save: boolean) =>
    work(async () => {
      const canvas = paint();
      const blob = canvas.then((c) => finished(c, of())).then((f) => f.blob);
      const said = (what: string) => toast({ tone: 'info', title: tl(what), body: frameHint(), action: () => openFrame({ of: of(), picture: canvas, name: name() }) }, 8_000);
      const file = async () => (keep(await blob, name()), said('Picture saved'));
      if (save || !canWrite()) return file();
      // Written while the click is in hand, with the promise of the picture (lib/capture).
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': blob })]).then(() => said('Picture copied'), file);
    });
  const frame = () => {
    openFrame({ of: of(), picture: paint(), name: name() });
    props.onClose();
  };

  const given = () => ({ history: props.history, read: props.read, limit: limitOf(props.look), rest: restOf(props.look), notes: notes() ? (props.notes?.note ?? null) : null });
  const made = () => new Date(Date.now() + 19_800_000).toISOString().slice(0, 16).replace('T', ' ');
  const text = () => studyText(given(), made(), import.meta.env.VERSION ?? '');
  const copy = () => work(async () => { await navigator.clipboard.writeText(text()); toast({ tone: 'info', title: tl('Data copied'), body: tl('Paste it anywhere.') }, 5_000); });
  const save = (kind: 'md' | 'csv') => keep(new Blob([kind === 'md' ? text() : studyCsv(given())], { type: `text/${kind === 'md' ? 'markdown' : 'csv'};charset=utf-8` }), studyFileName(props.history, kind));

  const Tick = (p: { on: boolean; label: string; flip(v: boolean): void }) => (
    <label class="set-check">
      <input type="checkbox" checked={p.on} onChange={(e) => p.flip(e.currentTarget.checked)} />
      <span>{tl(p.label)}</span>
    </label>
  );
  return (
    <Dialog class="cs-dialog ws-export" title={tlf('Export {0}', symbolOf(props.market))} onClose={props.onClose}>
      <div class="wsx">
        <fieldset>
          <legend>{tl('Picture: the chart as it stands, and')}</legend>
          {STRIPS.map(([k, label]) => (
            <Tick on={strips()[k]!} label={label} flip={(v) => setStrips({ ...strips(), [k]: v })} />
          ))}
          <Tick on={facts()} label="Facts" flip={setFacts} />
          <Tick on={table()} label="Table of trends" flip={setTable} />
        </fieldset>
        <div class="row">
          <button class="btn primary" disabled={busy()} onClick={() => void picture(false)}>
            {tl('Copy picture')}
          </button>
          <button class="btn" disabled={busy()} onClick={() => void picture(true)}>
            {tl('Save picture')}
          </button>
          <button class="btn" disabled={busy()} data-tip={tl('Add a background frame, then copy or save')} onClick={frame}>
            {tl('Frame…')}
          </button>
        </div>
        <fieldset>
          <legend>{tl('Data: every trend, rest, setup and result')}</legend>
          <Tick on={notes()} label="My tags and notes too" flip={setNotes} />
        </fieldset>
        <div class="row">
          <button class="btn" disabled={busy()} onClick={() => void copy()}>
            {tl('Copy data')}
          </button>
          <button class="btn" onClick={() => save('md')}>
            {tl('Save as Markdown')}
          </button>
          <button class="btn" onClick={() => save('csv')}>
            {tl('Save trends as CSV')}
          </button>
        </div>
        <Show when={trouble()}>
          <p class="el-warn" role="alert">
            {trouble()}
          </p>
        </Show>
        <small class="dim">{tl('Your tags and notes are never in a picture.')}</small>
      </div>
    </Dialog>
  );
}
