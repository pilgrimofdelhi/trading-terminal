/**
 * One indicator's settings, under Inputs, Style and Source tabs, laid out as
 * TradingView's: a column of names and one of controls, on every row. Every
 * change shows at once. Ok, or a press anywhere outside, keeps them; Cancel, the
 * ✕ and Escape put the chart back as it was; Defaults starts over, or saves what is set as
 * what the indicator starts with when added. A study's identity is its
 * parameters, so a new length swaps it for the study of that length, its style
 * and its place in the legend kept.
 */
import { createEffect, createMemo, createResource, createSignal, For, onCleanup, onMount, Show, untrack, type JSX } from 'solid-js';
import { byChart, floatWindow } from '../lib/float-window';
import { bareName, namesOnly, ROW, withNamesOnly } from '../lib/legend-names';
import { isRs, legendShows } from '../lib/rs-index';
import { Portal } from 'solid-js/web';
import { studyCatalog } from '../engine/client';
import type { StudyMeta, StudyParam } from '../engine/protocol';
import { currentDefault, entries, LAYER_DEFS, NOTES, otherOwners, paramOrder, paramUi, savedDefault, startingStyles, startingValues, studyId, studyNumbers, studyPlots, toHex, withScaleRow, withDefault, type NumberInput, type ParamUi, type StudyDefault, type StylePlot } from '../lib/study-schema';
import { toast } from '../lib/toasts';
import { dropOwner, isLineType, numberOf, PLOT_TYPES, plotStyle, replaceStudy, splitList, withNumber, withPlot } from '../lib/study-style';
import { CHART_THEME, LEGEND } from '../lib/theme';
import type { ChartPanelState } from '../workspace/model';
import { doc, patchPanel, update } from '../workspace/store';
import { formulaDefinition, formulaLabels, formulaOf, isFormulaKind, isOurs, paintedPlots, setEditing } from '../lib/formulas';
import { BUILT_IN, SOURCES, UNWRITTEN } from '../lib/formula-sources';
import { inputGroups } from '../lib/input-groups';
import { ColorField } from './ColorField';
import { NumField, SettingRow, Tabs } from './controls';
import { tl, tlf } from '../lib/i18n';
import { drawnAs, inkLabel, inkOf, themeReader } from '../lib/inks';
import { TIMEFRAMES, tfCode, tfText } from '../lib/frost-timeframe';
import { isStyleKind, pickedColour, STYLE_ORDER, styleOf, styleRows, type StyleRow } from '../lib/study-marks';

const WIDTHS = [1, 1.5, 2, 3, 4];
const PATTERNS = [
  ['0', 'Solid'],
  ['1', 'Dashed'],
  ['2', 'Dotted'],
] as const;
const DIALOG_WIDTH = 440;
/** In this chunk, not one of its own: the chart's info box settings (components/InfoBoxSettings). */
export { default as InfoBoxSettings } from './InfoBoxSettings';
/** A plot type as a small picture, by its code: [strokes, filled]. */
const TYPE_ART: Record<number, readonly [string, string?]> = {
  1: ['M1 11 6 5l5 4 6-7'],
  2: ['M1 11 5 5l3 2.5M11 8l2 1.5 4-7.500'],
  3: ['M1 11h5V7h5V3h6'],
  4: ['M1 11h4M7 7h4M13 3h4'],
  5: ['M1 9 6 4l5 3 6-5', 'M1 9 6 4l5 3 6-5v11H1z'],
  6: ['M1 9 6 4M11 7l6-5', 'M1 9 6 4v9H1zM11 7l6-5v11h-6z'],
  7: ['', 'M1 7h4v6H1zM7 2h4v11H7zM13 5h4v8h-4z'],
  8: ['M2 13V8M6 13V3M10 13V6M14 13V1'],
  9: ['M5 9a2 2 0 1 1-4 0 2 2 0 0 1 4 0zM11 4a2 2 0 1 1-4 0 2 2 0 0 1 4 0zM17 8a2 2 0 1 1-4 0 2 2 0 0 1 4 0z'],
  10: ['M3 7v5M.5 9.5h5M9 2v5M6.500 4.500h5M15 6v5M12.500 8.500h5'],
  11: ['M1 11h5M12 3h5M6 7h6', 'M9 4l3 3-3 3-3-3z'],
  12: ['', 'M1 8h2v5H1zM4.500 1h7.500v12H4.500zM13.500 6H17v7h-3.500z'],
};

/** A list of a few, shown as a picture of the one picked, as TradingView's: the browser's own list lies over it, unseen. */
const Pick = (p: { label: string; tip?: string; class: string; onPick(v: string): void; art: JSX.Element; children: JSX.Element }) => (
  <span class="dpick">
    <span class="dpick-art" aria-hidden="true">{p.art}</span>
    <select class={p.class} aria-label={p.label} data-tip={p.tip} onChange={(e) => p.onPick(e.currentTarget.value)}>
      {p.children}
    </select>
  </span>
);
/** The last price line's colours, left empty, are the candles' own. */
const UNSET: Record<string, string> = { lastUp: 'bull', lastDown: 'bear' };
const theme = (name: string): string => doc.theme[name] || (UNSET[name] ? theme(UNSET[name]!) : CHART_THEME.find((t) => t.name === name)?.value ?? '#000000');

export function StudySettings(props: { panel: ChartPanelState; target: string; meta(id: string): StudyMeta | undefined; anchor: HTMLElement; onClose(): void }) {
  const originalStyles = untrack(() => props.panel.studyStyles ?? {});
  const kind = props.target.split(':')[0]!;
  const layer = LAYER_DEFS.find((l) => l.id === kind);
  const formula = isFormulaKind(kind);
  // A formula's settings are the ones it writes, read by the formula module.
  const [defs] = createResource(() => (layer ? Promise.resolve([]) : formula ? formulaDefinition(kind).then((d) => (d ? [d] : [])) : studyCatalog()));
  const [labels] = createResource(() => (formula ? formulaLabels(kind) : Promise.resolve({} as Record<string, string>)));
  const [painted] = createResource(() => (formula ? paintedPlots(kind) : Promise.resolve([] as string[])));
  /** How it is worked out, as a formula: a built-in's own, or the formula itself. */
  const source = () => (formula ? formulaOf(kind)?.source : SOURCES[kind]?.source);
  /** Why a built-in has no script: what it reads that a script is not given. */
  const unwritten = () => (formula ? undefined : UNWRITTEN[kind]);
  const def = () => defs()?.find((d) => d.kind === kind);
  const about = createMemo(() => (layer ?? entries(defs() ?? []).find((e) => e.id === kind)));

  /** The study as it stands: its id moves as its parameters do. */
  const [current, setCurrent] = createSignal(props.target);
  const [problem, setProblem] = createSignal<string | null>(null);
  const styles = () => props.panel.studyStyles;
  const owner = (o?: string) => o ?? current();
  const patch = (next: Partial<ChartPanelState>) => patchPanel(props.panel.id, next);

  const values = (): number[] => {
    const given = current().split(':').slice(1).map(Number);
    return (def()?.params ?? []).map((p, i) => (Number.isFinite(given[i]) ? given[i]! : p.default));
  };
  const setValue = (i: number, param: StudyParam, ui: ParamUi, value: number) => {
    if (!(value >= param.min && value <= param.max)) {
      setProblem(tlf('{0} runs from {1} to {2}.', tl(ui.label), param.min, param.max));
      return;
    }
    const next = values();
    next[i] = param.step >= 1 ? Math.round(value) : Math.round(value * 100) / 100;
    const id = studyId({ kind, params: def()?.params ?? [] }, next);
    if (id === current()) {
      setProblem(null);
    } else if (splitList(props.panel.studies).includes(id)) {
      setProblem('The same one is already on this chart.');
    } else {
      setProblem(null);
      patch(replaceStudy(props.panel, current(), id));
      setCurrent(id);
    }
  };

  /** What was saved as its default; a layer, on every chart already, has none. */
  const saved = () => (layer ? null : savedDefault(doc.studyDefaults, kind));
  const saveDefault = (next: StudyDefault | null) => update((d) => void (d.studyDefaults = withDefault(d.studyDefaults, kind, next)));
  const [menu, setMenu] = createSignal(false);
  /** Whole: to what was saved as its default, or Stonky's own where none was or `own` says so; a layer's own numbers and styles forgotten. */
  const reset = (own: boolean) => {
    setMenu(false);
    setProblem(null);
    const d = def();
    const start = own ? null : saved();
    const id = d && d.params.length > 0 ? studyId(d, startingValues(d, start)) : current();
    const taken = id !== current() && splitList(props.panel.studies).includes(id);
    let next = dropOwner(props.panel.studyStyles, current());
    for (const other of otherOwners(kind)) next = dropOwner(next, other);
    if (taken) setProblem('The same one with its usual inputs is already on this chart, so the inputs stay.');
    const at = id !== current() && !taken ? id : current();
    if (start) next = startingStyles(next, kind, at, start);
    if (at !== current()) {
      patch({ ...replaceStudy(props.panel, current(), id), studyStyles: next });
      setCurrent(id);
    } else {
      patch({ studyStyles: next });
    }
  };
  /** What is set now, as what it starts with when added to a chart; Stonky's own again is nothing to keep. */
  const saveAsDefault = () => {
    setMenu(false);
    const now = values();
    const mine = currentDefault(kind, current(), now, props.panel.studyStyles, otherOwners(kind));
    const usual = (def()?.params ?? []).every((p, i) => now[i] === p.default) && Object.keys(mine.styles).length === 0;
    saveDefault(usual ? null : mine);
    toast({ tone: 'info', title: tlf('Saved as the default for {0}', about()?.name ?? kind), body: 'Added to a chart from now on, it starts with these inputs and styles' });
  };
  /** Stonky's own inputs and styles, and the saved default forgotten. */
  const forget = () => {
    saveDefault(null);
    reset(true);
  };
  /** This one back as it was: the legend stays in use meanwhile, and what was done there stands. */
  /** The chart's look before every indicator's values were hidden or shown from here, to put back. */
  let lookBefore: { was: ChartPanelState['chartTheme'] } | undefined;
  const cancel = () => {
    const swapped = replaceStudy(props.panel, current(), props.target);
    const mine = (key: string) => [props.target, ...otherOwners(kind)].some((owner) => key.startsWith(`${owner}/`));
    let styles = dropOwner(swapped.studyStyles, props.target);
    for (const other of otherOwners(kind)) styles = dropOwner(styles, other);
    patch({ ...swapped, ...(lookBefore ? { chartTheme: lookBefore.was } : {}), studyStyles: { ...styles, ...Object.fromEntries(Object.entries(originalStyles).filter(([key]) => mine(key))) } });
    props.onClose();
  };

  const numbers = (): readonly NumberInput[] => layer?.inputs ?? studyNumbers(kind);
  /** The settings the Inputs tab shows: a script's marks and colours are the Style tab's. */
  const inputOrder = () => paramOrder(kind, def()?.params.length ?? 0).filter((i) => !isStyleKind(def()!.params[i]!.kind));
  /** The same under their headings, where the script gives them (lib/input-groups). */
  const inputSets = createMemo(() => inputGroups(inputOrder(), (i) => def()!.params[i]!.name, BUILT_IN[kind.slice(3)]?.groups, formula ? source() : undefined));
  const hasInputs = () => numbers().length > 0 || inputOrder().length > 0;
  /** A script's marks and colours (lib/study-marks), each a row of the Style tab. */
  const marks = createMemo(() => styleRows(def()?.params ?? [], values(), labels() ?? {}, STYLE_ORDER[kind]));
  const markKeys = createMemo(() => marks().map((r) => r.index), undefined, { equals: (a, b) => a.length === b.length && a.every((k, i) => k === b[i]) });
  /**
   * What the chart draws of it. A changed setting makes it another study, of which the chart knows nothing until
   * that one is worked out: the last one's stands until then, or every row would go and come back, a flicker.
   */
  const meta = createMemo<StudyMeta | undefined>((last) => props.meta(current()) ?? last);
  const plots = createMemo((): readonly StylePlot[] => layer?.plots ?? withScaleRow(current(), studyPlots(meta()?.id ?? current(), meta()?.lines ?? [], meta()?.fills ?? [])));
  /** Keyed by plot, not by the row built from each new reading: a row made anew would shut the colour palette open on it. */
  const plotKeys = createMemo(() => plots().map((p) => p.key), undefined, { equals: (a, b) => a.length === b.length && a.every((k, i) => k === b[i]) });
  const [tab, setTab] = createSignal<'inputs' | 'style' | 'source'>('inputs');
  const showing = () => (tab() === 'source' && (source() || unwritten()) ? 'source' : tab() === 'inputs' && (hasInputs() || defs.loading) ? 'inputs' : 'style');
  const openSource = () => {
    const text = source();
    if (!text) return;
    props.onClose();
    const f = formula ? formulaOf(kind) : undefined;
    // Someone else's public script opens as a copy of one's own, as a built-in's source does.
    if (f && !f.by) setEditing({ id: f.id, panelId: props.panel.id });
    else setEditing({ seed: { name: f ? `My ${f.name}`.slice(0, 40) : `My ${SOURCES[kind]?.name ?? 'script'}`, source: text }, panelId: props.panel.id });
  };

  // ---------------------------------------------------------------- where it stands

  let box!: HTMLDivElement;
  const win = floatWindow({ width: DIALOG_WIDTH, start: untrack(() => byChart(props.anchor, DIALOG_WIDTH)), box: () => box, keep: () => props.onClose() });
  onMount(() => {
    // The dialog keeps the keyboard: a letter typed here must not open the symbol search.
    const onKey = (e: KeyboardEvent) => {
      e.stopPropagation();
      if (e.key === 'Escape') {
        if (menu()) setMenu(false);
        else cancel();
      }
      else if (e.key === 'Enter' && e.target instanceof HTMLInputElement) props.onClose();
    };
    box.addEventListener('keydown', onKey);
    onCleanup(() => box.removeEventListener('keydown', onKey));
  });
  // Ready to type a new length in, but for a finger: a keyboard over the chart would hide the change.
  createEffect(() => {
    if (defs.state !== 'ready') return;
    // After the fields' own effects: a number field writes its value only while it has no focus.
    queueMicrotask(() => {
      const field = matchMedia('(pointer: coarse)').matches ? null : box.querySelector<HTMLInputElement>('input.num');
      if (field) field.focus();
      else box.focus();
    });
  });

  // ---------------------------------------------------------------- controls

  /** A box to tick, its name beside it. */
  const Tick = (p: { label: string; tip?: string; on: boolean; disabled?: boolean; onChange(on: boolean): void }) => (
    <label class="dcheck" data-tip={p.tip ? tl(p.tip) : undefined}>
      <input type="checkbox" aria-label={tl(p.label)} checked={p.on} disabled={p.disabled} onChange={(e) => p.onChange(e.currentTarget.checked)} />
      {tl(p.label)}
    </label>
  );

  const Param = (p: { param: StudyParam; index: number }) => {
    const label = labels()?.[p.param.name];
    // One of Stonky's own scripts says what each of its settings does, in plain words.
    const hint = BUILT_IN[kind.slice(3)]?.hints?.[p.param.name];
    const base = paramUi(kind, p.param);
    const ui = { ...base, ...(label ? { label } : {}), ...(hint ? { hint } : {}) };
    const value = () => values()[p.index] ?? p.param.default;
    const set = (v: number) => setValue(p.index, p.param, ui, v);
    // A Frost Script's setting of its own kind: a tick, a colour, one of a list, a moment.
    const row = (control: JSX.Element) => (
      <SettingRow label={ui.label} tip={ui.hint}>
        {control}
      </SettingRow>
    );
    if (p.param.kind === 'bool' || ui.toggle) return <Tick label={ui.label} tip={ui.hint} on={value() !== 0} onChange={(on) => set(on ? 1 : 0)} />;
    if (p.param.kind === 'colour') {
      // A theme colour (lib/inks) shows as this chart's theme has it, and follows the theme until set here.
      const read = createMemo(() => themeReader({ ...doc.theme, ...props.panel.chartTheme }));
      const hex = () => drawnAs(value(), read()).slice(0, 7);
      const themed = () => inkOf(p.param.default) !== null;
      const own = () => themed() && value() !== p.param.default;
      return row(
        <>
          {/* The colour's own opacity kept: the picker gives red, green and blue alone. */}
          <ColorField class="dswatch" alpha={false} title={tl(ui.label)} value={hex()} onChange={(v) => set((parseInt(v.slice(1, 7), 16) * 256 + (value() % 256)) >>> 0)} />
          <Show when={own()} fallback={<Show when={themed()}><span class="dim" data-tip="The theme's: it changes with the theme (Settings, Theme, Indicator colours)">{tl(inkLabel(p.param.default) ?? 'Theme')}</span></Show>}>
            <button class="dim" data-tip={tlf('Back to the theme colour ({0}), which follows the theme', tl(inkLabel(p.param.default) ?? ''))} aria-label={tl('Back to the theme colour')} onClick={() => set(p.param.default)}>
              ↺
            </button>
          </Show>
        </>,
      );
    }
    if (p.param.kind === 'timeframe') {
      // TradingView's timeframes, or any other: minutes, hours, days, weeks or months.
      const known = () => TIMEFRAMES.some(([, c]) => c === value());
      const [other, setOther] = createSignal(untrack(() => !known()));
      return row(
        <>
          <select
            class="dinput"
            aria-label={tl(ui.label)}
            onChange={(e) => {
              const v = e.currentTarget.value;
              setOther(v === 'other');
              if (v !== 'other') set(Number(v));
            }}
          >
            <For each={TIMEFRAMES}>
              {([name, code]) => (
                <option value={code} selected={!other() && value() === code}>
                  {tl(name)}
                </option>
              )}
            </For>
            <option value="other" selected={other()}>
              {tl('Other…')}
            </option>
          </select>
          <Show when={other()}>
            <input
              class="dinput"
              aria-label={tlf('{0}, any', tl(ui.label))}
              data-tip="Minutes as 7 or 7m, hours as 3h, or 2D, 2W, 3M"
              value={tfText(value()) ?? ''}
              onChange={(e) => {
                const c = tfCode(e.currentTarget.value);
                if (c === null) setProblem(tlf('{0} is not a timeframe: minutes as 7, hours as 3h, or 2D, 2W, 3M.', e.currentTarget.value));
                else {
                  setProblem(null);
                  set(c);
                }
              }}
            />
          </Show>
        </>,
      );
    }
    if (p.param.kind === 'choice') {
      return row(
        <select class="dinput" aria-label={tl(ui.label)} onChange={(e) => set(Number(e.currentTarget.value))}>
          <For each={p.param.options ?? []}>
            {(o, i) => (
              <option value={i()} selected={value() === i()}>
                {o}
              </option>
            )}
          </For>
        </select>,
      );
    }
    if (p.param.kind === 'time') {
      const at = () => (Number.isFinite(value()) ? new Date(value()).toISOString().slice(0, 16) : '');
      return (
        <SettingRow label={`${tl(ui.label)} (UTC)`} tip={ui.hint}>
          <input
            class="dinput when"
            type="datetime-local"
            aria-label={tl(ui.label)}
            value={at()}
            onChange={(e) => {
              const t = Date.parse(`${e.currentTarget.value}:00Z`);
              if (Number.isFinite(t)) set(t);
            }}
          />
        </SettingRow>
      );
    }
    if (ui.bits) {
      const bits = ui.bits;
      return (
        <>
        <p class="dhead">{tl(ui.label)}</p>
        <div class="dbits">
          <For each={bits}>
            {(name, i) => (
              <label class="dcheck">
                <input
                  type="checkbox"
                  checked={(value() & (1 << i())) !== 0}
                  onChange={(e) => {
                    const next = e.currentTarget.checked ? value() | (1 << i()) : value() & ~(1 << i());
                    // At least one: an empty sum is not a study.
                    if (next === 0) e.currentTarget.checked = true;
                    else set(next);
                  }}
                />
                {name}
              </label>
            )}
          </For>
        </div>
        </>
      );
    }
    if (ui.band !== undefined)
      return (
        <div class="drow" data-tip={ui.hint ? tl(ui.hint) : undefined}>
          <label class="dcheck dlabel">
            <input type="checkbox" aria-label={tlf('{0} on', tl(ui.label))} checked={value() > 0} onChange={(e) => set(e.currentTarget.checked ? ui.band! : 0)} />
            {tl(ui.label)}
          </label>
          <div class="dctl">
            <Show when={value() > 0}>
              {/* A 0 typed on the way to 0.5 must not turn the band off under the fingers. */}
              <NumField class="dinput num" value={value()} step={p.param.step} label={tl(ui.label)} onValue={(v) => (v <= 0 ? undefined : set(v))} />
            </Show>
          </div>
        </div>
      );
    return (
      <SettingRow label={ui.label} tip={ui.hint}>
        <Show when={ui.options} fallback={<NumField class="dinput num" value={value()} step={p.param.step} label={tl(ui.label)} onValue={set} />}>
          {(options) => (
            <select class="dinput" aria-label={tl(ui.label)} onChange={(e) => set(Number(e.currentTarget.value))}>
              <For each={ui.order ?? options().map((_, i) => i)}>
                {(i) => (
                  <option value={i} selected={value() === i}>
                    {tl(options()[i]!)}
                  </option>
                )}
              </For>
            </select>
          )}
        </Show>
      </SettingRow>
    );
  };

  const Num = (p: { input: NumberInput }) => {
    const i = p.input;
    return (
      <SettingRow label={i.label} tip={i.hint}>
        <NumField
          class="dinput num"
          value={numberOf(styles(), owner(i.owner), i.key, i.default)}
          step={i.step ?? 1}
          label={tl(i.label)}
          onValue={(v) => {
            if (v >= i.min && v <= i.max) {
              setProblem(null);
              patch({ studyStyles: withNumber(styles(), owner(i.owner), i.key, Math.round(v), i.default) });
            } else {
              setProblem(tlf('{0} runs from {1} to {2}.', tl(i.label), i.min, i.max));
            }
          }}
        />
      </SettingRow>
    );
  };

  /** A mark's shape as the chart draws it under the candles (■ ● ▲ ▼ ◆), or a bar for a colour: a picture, in the colour. */
  const Shape = (p: { shape: string | null; colour: string; off: boolean }) => (
    <svg class="dshape" classList={{ off: p.off }} viewBox="0 0 12 12" width="12" height="12" aria-hidden="true" fill={p.colour}>
      {p.shape === null ? <rect x="3.5" y="0.5" width="5" height="11" rx="1" /> : p.shape === '●' ? <circle cx="6" cy="6" r="5" /> : p.shape === '▲' ? <path d="M6 1 11.5 11H.5z" /> : p.shape === '▼' ? <path d="M6 11 11.5 1H.5z" /> : p.shape === '◆' ? <path d="M6 0 12 6 6 12 0 6z" /> : <rect x="1" y="1" width="10" height="10" rx="1" />}
    </svg>
  );

  /** A mark or a colour of a script's: its shape (or a bar) in its colour, its name, on or off, and its colour. */
  const Mark = (p: { index: number }) => {
    const row = () => marks().find((r) => r.index === p.index);
    const param = () => def()!.params[p.index]!;
    const read = createMemo(() => themeReader({ ...doc.theme, ...props.panel.chartTheme }));
    const set = (r: StyleRow, colour: number, on: boolean) => {
      const ui = { label: r.label };
      setValue(p.index, param(), ui, styleOf(colour, on));
    };
    // One of Stonky's own scripts says what each mark and colour stands for, in plain words.
    const hint = () => BUILT_IN[kind.slice(3)]?.hints?.[param().name];
    return (
      <Show when={row()}>
        {(r) => {
          const hex = () => drawnAs(r().colour, read());
          return (
            <div class="dplot dmark" data-mark={r().name} data-shape={r().shape ?? ''}>
              <label class="dcheck dplot-name" data-tip={hint()}>
                <input type="checkbox" checked={r().on} onChange={(e) => set(r(), r().colour, e.currentTarget.checked)} />
                <Shape shape={r().shape} colour={hex()} off={!r().on} />
                {tl(r().label)}
              </label>
              <Show when={r().own}>
                <button class="dim dundo" data-tip={tlf('Back to the theme colour ({0}), which follows the theme', tl(inkLabel(r().base) ?? ''))} aria-label={tlf('{0}: back to the theme colour', r().label)} onClick={() => set(r(), r().base, r().on)}>
                  ↺
                </button>
              </Show>
              <div class="dpicks">
              {/* The theme's colour, named in the swatch's tip: it follows the theme (Settings, Theme, Indicator colours) until one is picked. */}
              <ColorField
                alpha={r().shape === null}
                title={!r().own && inkOf(r().base) !== null ? tlf('{0} colour: the theme’s {1}, which follows the theme', r().label, tl(inkLabel(r().base) ?? '')) : tlf('{0} colour', r().label)}
                value={r().shape === null ? hex() : hex().slice(0, 7)}
                onChange={(v) => set(r(), pickedColour(v, r().colour), r().on)}
              />
              </div>
            </div>
          );
        }}
      </Show>
    );
  };

  const Plot = (p: { plotKey: string }) => {
    const row = () => plots().find((x) => x.key === p.plotKey);
    const own = () => plotStyle(styles(), owner(row()?.owner), p.plotKey);
    const set = (patchStyle: Parameters<typeof withPlot>[3]) => patch({ studyStyles: withPlot(styles(), owner(row()?.owner), p.plotKey, patchStyle) });
    const color = () => {
      const r = row();
      if (own().color) return own().color;
      if (r?.theme) return `${theme(r.theme).slice(0, 7)}${r.alpha ?? ''}`;
      return toHex(r?.color ?? '#000000');
    };
    const width = () => own().width || String(row()?.width ?? 1);
    /** What it draws as now: the type picked, else its own. 0 where it has no choice of type. */
    const drawn = () => Number(own().type) || row()?.drawn || 0;
    const pattern = () => own().pattern || row()?.pattern || '0';
    const typeTip = () => {
      const t = PLOT_TYPES.find(([c]) => c === drawn());
      return t && `${tl(t[1])}: ${tl(t[2])}`;
    };
    // A histogram drawn as a line takes a width, and a line style; columns take neither, a histogram a width alone.
    const widthShown = (r: StylePlot) => (r.drawn ? drawn() !== 7 && drawn() !== 12 && (!r.noWidth || r.drawn === 7) : !r.noWidth);
    const patternShown = (r: StylePlot) => !r.noPattern && !painted()?.includes(r.label) && (!r.drawn || isLineType(drawn()));
    return (
      <Show when={row()}>
        {(r) => (
          <div class="dplot-group" data-plot={r().key}>
            <div class="dplot">
              <Show when={!r().noToggle} fallback={<span class="dplot-name" classList={{ indent: r().indent }}>{tl(r().label)}</span>}>
                <label class="dcheck dplot-name">
                  <input type="checkbox" checked={!own().off} onChange={(e) => set({ off: !e.currentTarget.checked })} />
                  {tl(r().label)}
                </label>
              </Show>
              <Show when={own().color}>
                <button class="dim dundo" data-tip="Back to its own colour: the theme's, where it takes one" aria-label={tl('Back to the theme colour')} onClick={() => set({ color: '' })}>
                  ↺
                </button>
              </Show>
              <Show when={!r().onlyToggle}>
                {/* On the one line, as TradingView has them: colour, thickness, line style, plot type. */}
                <div class="dpicks">
                  {/* A histogram whose bars take the script's colour settings: those are set under Colours, each kind of bar its own. */}
                  <Show when={!r().noColor}>
                    <Show when={!painted()?.includes(r().label) || own().color} fallback={<span class="dim dtheme" data-tip="Each kind of bar takes its own colour: set them under Colours below">{tl('Colours below')}</span>}>
                      <ColorField value={color()} onChange={(c) => set({ color: c })} title={tlf('{0} colour', r().label)} />
                    </Show>
                  </Show>
                  <Show when={widthShown(r())}>
                    <Pick class="dwidth" label={tlf('{0} width', r().label)} tip={`${tl('Thickness')}: ${width()} ${tl('px')}`} onPick={(v) => set({ width: v })} art={<i style={{ 'border-top-width': `${width()}px` }} />}>
                      <For each={WIDTHS}>
                        {(w) => (
                          <option value={w} selected={width() === String(w)}>
                            {w} {tl('px')}
                          </option>
                        )}
                      </For>
                    </Pick>
                    <Show when={patternShown(r())}>
                      <Pick class="dpattern" label={tlf('{0} line style', r().label)} tip={`${tl('Line style')}: ${tl(PATTERNS.find(([v]) => v === pattern())?.[1])}`} onPick={(v) => set({ pattern: v })} art={<i style={{ 'border-top-style': PATTERNS.find(([v]) => v === pattern())?.[1].toLowerCase() as 'solid' }} />}>
                        <For each={PATTERNS}>
                          {([value, name]) => (
                            <option value={value} selected={pattern() === value}>
                              {tl(name)}
                            </option>
                          )}
                        </For>
                      </Pick>
                    </Show>
                  </Show>
                  {/* TradingView's Plot type: the same values as a line, step line, area, columns, histogram, circles or crosses. */}
                  <Show when={r().drawn}>
                    <Pick
                      class="dtype"
                      label={tlf('{0} plot type', r().label)}
                      tip={typeTip()}
                      onPick={(v) => set({ type: v === String(r().drawn) ? '' : v })}
                      art={
                        <svg viewBox="0 0 18 14" width="18" height="14" fill="none" stroke="currentColor" stroke-width="1.4">
                          <path d={TYPE_ART[drawn()]?.[1] ?? ''} fill="currentColor" stroke="none" opacity={drawn() < 7 ? 0.35 : 1} />
                          <path d={TYPE_ART[drawn()]?.[0] ?? ''} />
                        </svg>
                      }
                    >
                      <For each={PLOT_TYPES.filter(([c]) => !r().types || r().types!.includes(c))}>
                        {([code, name, tip]) => (
                          <option value={code} selected={drawn() === code} title={tl(tip)}>
                            {tl(name)}
                            {code === r().drawn ? ` (${tl('its own')})` : ''}
                          </option>
                        )}
                      </For>
                    </Pick>
                  </Show>
                </div>
              </Show>
            </div>
          </div>
        )}
      </Show>
    );
  };

  // ---------------------------------------------------------------- what the chart writes of it

  /** Its row in the legend: whether it has figures there, and settings after its name, to turn off. */
  const row = meta;
  const hasValues = () => !kind.startsWith('vwaplevels') && ((row()?.lines.some((l) => legendShows(current(), l.label)) ?? false) || (row()?.stats.length ?? 0) > 0);
  const hasLabel = () => kind === 'ribbon' || isRs(current()) || (row() !== undefined && bareName(row()!.label) !== row()!.label);
  const outputs = () => plotKeys().filter((k) => k === 'scale' || (kind === 'swingmap' && k === 'stats'));
  const chartOff = (key: string) => (props.panel.chartTheme?.[key] ?? doc.theme[key]) === '0';
  const names = () => namesOnly(doc.theme, props.panel.chartTheme);
  const flipAll = () => {
    lookBefore ??= { was: props.panel.chartTheme };
    patch({ chartTheme: withNamesOnly(doc.theme, props.panel.chartTheme, !names()) });
  };
  const Said = (p: { part: string; key: string; label: string; tip: string }) => (
    <Tick
      label={p.label}
      tip={chartOff(p.key) ? 'Off for every indicator on this chart' : p.tip}
      disabled={chartOff(p.key)}
      on={!chartOff(p.key) && !plotStyle(styles(), current(), p.part).off}
      onChange={(on) => patch({ studyStyles: withPlot(styles(), current(), p.part, { off: !on }) })}
    />
  );
  const Output = () => (
    <>
      <Show when={outputs().length > 0 || hasValues()}>
        <p class="dhead">{tl('Output values')}</p>
        <For each={outputs()}>{(key) => <Plot plotKey={key} />}</For>
        <Show when={hasValues()}>
          <Said part={ROW.values} key={LEGEND.values} label="Values in status line" tip="Its figures after its name, at the top of the chart" />
        </Show>
      </Show>
      <Show when={hasLabel()}>
        <p class="dhead">{tl('Input values')}</p>
        <Said part={ROW.inputs} key={LEGEND.inputs} label="Inputs in status line" tip="Its settings after its name, at the top of the chart" />
      </Show>
      <Show when={hasValues() || hasLabel()}>
        <button class="dbtn dall" data-tip="Every indicator's row on this chart: its name alone, or its settings and figures too. Also on the chart's right-click menu" onClick={flipAll}>
          {names() ? tl('Show values for all indicators') : tl('Hide values for all indicators')}
        </button>
      </Show>
    </>
  );

  return (
    <Portal>
      <div
        ref={box}
        class="dsettings study-settings ind-settings"
        role="dialog"
        aria-label={about()?.name}
        tabIndex={-1}
        style={win.style()}
        onPointerDown={(e) => {
          e.stopPropagation();
          if (!(e.target as Element).closest('.dmenu-at')) setMenu(false);
        }}
        onWheel={(e) => e.stopPropagation()}
      >
        <header onPointerDown={win.drag}>
          <span class="title">{about()?.name ?? ''}</span>
          <span class="spacer" />
          <button class="x" data-tip="Cancel (esc)" aria-label={tl('Cancel')} onClick={cancel}>
            ✕
          </button>
        </header>
        <Tabs
          items={[
            ...(hasInputs() ? [{ id: 'inputs' as const, label: tl('Inputs') }] : []),
            { id: 'style' as const, label: tl('Style') },
            ...(source() || unwritten() ? [{ id: 'source' as const, label: tl('Source') }] : []),
          ]}
          value={showing()}
          onChange={setTab}
        />
        <div class="dbody">
          <Show when={showing() === 'source' && !source()}>
            <p class="dnote">{tl('This one is not written in Frost Script.')} {unwritten()}</p>
          </Show>
          <Show when={showing() === 'source' && source()}>
            <p class="dnote">
              {(() => {
                const by = formula && !isOurs(kind) ? formulaOf(kind)?.by : undefined;
                return by ? tlf("@{0}'s script from the Community, as it is written. Read it before you trade on it; open a copy to make one of your own.", by) : formula && !isOurs(kind) ? tl('Your script, as it is written.') : tl('How Stonky works it out, written in Frost Script with its usual settings. Open a copy to make a script of your own.');
              })()}
            </p>
            <Show when={formula ? formulaOf(kind)?.about : undefined}>{(a) => <p class="fx-described">{a()}</p>}</Show>
            <pre class="fx-source">{source()}</pre>
            <button class="dbtn" onClick={openSource}>
              {formula && !formulaOf(kind)?.by ? tl('Edit the script') : tl('Open a copy in Frost Script')}
            </button>
          </Show>
          <Show when={showing() !== 'source'}>
          <Show
            when={showing() === 'inputs'}
            fallback={
              <>
                <For each={plotKeys().filter((k) => !outputs().includes(k))} fallback={<Show when={markKeys().length === 0}><p class="dnote">{tl('Nothing to style while it draws nothing.')}</p></Show>}>
                  {(key) => <Plot plotKey={key} />}
                </For>
                <Show when={markKeys().some((i) => def()?.params[i]?.kind === 'mark')}>
                  <p class="dhead">{tl('Marks')}</p>
                </Show>
                <For each={markKeys().filter((i) => def()?.params[i]?.kind === 'mark')}>{(i) => <Mark index={i} />}</For>
                <Show when={markKeys().some((i) => def()?.params[i]?.kind === 'paint')}>
                  <p class="dhead">{tl('Colours')}</p>
                </Show>
                <For each={markKeys().filter((i) => def()?.params[i]?.kind === 'paint')}>{(i) => <Mark index={i} />}</For>
                <Output />
              </>
            }
          >
            <For each={inputSets()}>
              {(set) => (
                <>
                  <Show when={set.head}>{(head) => <p class="dhead">{tl(head())}</p>}</Show>
                  <For each={set.items}>{(i) => <Param param={def()!.params[i]!} index={i} />}</For>
                </>
              )}
            </For>
            <For each={numbers()}>{(input) => <Num input={input} />}</For>
            <p class="dnote">{NOTES[kind] ?? about()?.about}</p>
          </Show>
          </Show>
          <Show when={problem()}>
            <p class="dnote warn">▲ {problem()}</p>
          </Show>
        </div>
        <footer>
          <div class="dmenu-at">
            <button class="dbtn" aria-haspopup="menu" aria-expanded={menu()} onClick={() => setMenu(!menu())}>
              {tl('Defaults')} ▾
            </button>
            <Show when={menu()}>
              <div class="menu dmenu" role="menu">
                <button role="menuitem" data-tip={saved() ? 'Back to the inputs and styles saved as its default' : 'Its usual inputs and colours'} onClick={() => reset(false)}>
                  {tl('Reset settings')}
                </button>
                <Show when={!layer}>
                  <button role="menuitem" data-tip="Added to a chart from now on, it starts with these inputs and styles" onClick={saveAsDefault}>
                    {tl('Save as default')}
                  </button>
                </Show>
                <Show when={saved()}>
                  <button role="menuitem" data-tip="Forgets the saved default: its usual inputs and colours again" onClick={forget}>
                    {tl('Back to Stonky’s defaults')}
                  </button>
                </Show>
              </div>
            </Show>
          </div>
          <span class="spacer" />
          <button class="dbtn" onClick={cancel}>
            {tl('Cancel')}
          </button>
          <button class="dbtn primary" onClick={() => props.onClose()}>
            {tl('Ok')}
          </button>
        </footer>
      </div>
    </Portal>
  );
}
