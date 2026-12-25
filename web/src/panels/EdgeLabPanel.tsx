/**
 * Edge Lab: does a setup make money after costs, on this server's history,
 * with the rules the live engine trades by? Run (the setup, its growth
 * variants, the period and the risk figures), Results (the verdict, the
 * variants side by side, in- vs out-of-sample, the equity curve, the R
 * spread and every breakdown), Trades (each one, opened on a chart), Today
 * (the next session's A+ list, added to the Trade Plan by hand) and Coverage
 * (what data there is); Tracking follows the owner's setup on days to come (panels/Tracking). Its first mode, Swing plans, is one button: every entry, exit
 * and way of buying on every stock (panels/SwingPlans shows what came of it). See lib/edgelab and docs/edgelab/design.md.
 */
import { batch, createEffect, createMemo, createSignal, For, type JSX, on, onCleanup, onMount, Show, Suspense } from 'solid-js';
import {
  BREAKDOWNS,
  binLabel,
  type BtTrade,
  type Choices,
  type Coverage,
  curvePaths,
  DEFAULT_CHOICES,
  edgeApi,
  allCosts,
  exitTxt,
  holdTxt,
  nextSession,
  numIn,
  pctTxt,
  pfTxt,
  pictureOfTrade,
  planWithPicks,
  progressFrac,
  progressTxt,
  rowKey,
  rsTxt,
  rTxt,
  type RunFile,
  type RunMeta,
  type Setups,
  type SortKey,
  sortTrades,
  stressLabel,
  type Summary,
  type Mode,
  type MomentumConfig,
  momentumWarnings,
  type Today,
  type TodayPairs,
  todayFor,
  toneOf,
  variantsOf,
  type VariantResult,
  VERDICT_TONE,
} from '../lib/edgelab';
import { api as tradeApi, istDate, type Loaded, nextLoad, troubleOfLoad, valueOf } from '../lib/trade';
import { everyVisible } from '../lib/visible-poll';
import { setShownPattern, setShownTrades } from '../app/ui';
import { activate, tabsOf, type ChartPanelState, type EdgeLabPanelState } from '../workspace/model';
import { doc, focusPanel, marketOf, patchPanel, setLinkMarket, setPanelMarket, setPanelTimeframe, targetChart, update } from '../workspace/store';
import { MatrixView, MomentumForm, MomentumView, shortlistBody, shortlistDefaults, type ShortlistChoice, ShortlistForm, StrengthView, TodayPairsView } from './edgelab-modes';
import './edgelab.css';
import { lazy } from '../lib/lazy';

/** The setup-quality check (panels/QualityFilter): its own chunk, loaded when its view is opened. */
const QualityFilter = lazy(() => import('./QualityFilter'));
/** The swing plans' results and their file: a chunk of their own, loaded with the first of them looked at. */
const SwingPlans = lazy(() => import('./SwingPlans'));
/** My exit plan's, the same way. */
const ExitPlan = lazy(() => import('./MyExit'));
/** And my entry and exit's. */
const EntryPlan = lazy(() => import('./MyEntry'));
/** Buying in parts's. */
const Parts = lazy(() => import('./Parts'));
/** Paper tracking, loaded when its tab is opened. */
const Tracking = lazy(() => import('./Tracking'));

type Tab = EdgeLabPanelState['tab'];

const TABS: { id: Tab; label: string; tip: string }[] = [
  { id: 'run', label: 'Run', tip: 'Choose a setup, its variants and the period, and run the backtest' },
  { id: 'results', label: 'Results', tip: 'The verdict, the variants side by side, the equity curve and the breakdowns' },
  { id: 'trades', label: 'Trades', tip: "Every simulated trade; click one to see it on a chart" },
  { id: 'today', label: 'Today', tip: "The next session's A+ list: stocks passing the setup's filters just under their trigger" },
  { id: 'tracking', label: 'Tracking', tip: 'Your setup followed on paper from a day you choose on: a fair test on days to come' },
  { id: 'coverage', label: 'Coverage', tip: 'What data the server has to test on' },
];

export function EdgeLabPanel(props: { panel: EdgeLabPanelState }) {
  /** Results: the backtest's, or the setup-quality check's. */
  const [qview, setQview] = createSignal(false);
  const tab = () => props.panel.tab;
  // In the layout, or in the drawer the top bar's More opens it in.
  const setTab = (t: Tab) => patchPanel(props.panel.id, { tab: t });
  const [setups, setSetups] = createSignal<Loaded<Setups>>({ kind: 'loading' });
  const [runs, setRuns] = createSignal<Loaded<RunMeta[]>>({ kind: 'loading' });
  const [runId, setRunIdNow] = createSignal<string | null>(props.panel.runId ?? null);
  /** The run shown, kept with the panel so it opens on it again. */
  const setRunId = (id: string | null) => {
    setRunIdNow(id);
    patchPanel(props.panel.id, { runId: id ?? undefined });
  };
  const [run, setRun] = createSignal<Loaded<RunFile> | null>(null);
  const [note, setNote] = createSignal<string | null>(null);
  /** A shortlist run's pair picked in the matrix, and its full result (read on demand). */
  const [pairId, setPairId] = createSignal<string | null>(null);
  const [pair, setPair] = createSignal<Loaded<VariantResult> | null>(null);
  let pairAsked = 0;
  async function pickPair(p: string | null) {
    setPairId(p);
    const id = runId();
    const n = ++pairAsked;
    if (!p || !id) return setPair(null);
    setPair({ kind: 'loading' });
    const got = await edgeApi.pair(id, p);
    if (n !== pairAsked) return;
    setPair((x) => nextLoad(x ?? { kind: 'loading' }, got));
  }
  createEffect(on(runId, () => void pickPair(null), { defer: true }));

  async function loadRuns() {
    const got = await edgeApi.runs();
    setRuns((x) => nextLoad(x, got));
    if (got.ok && runId() !== null && !got.value.some((r) => r.id === runId())) setRunId(null);
    if (got.ok && runId() === null) {
      const first = got.value.find((r) => r.status === 'running') ?? got.value.find((r) => r.status === 'done');
      if (first) setRunId(first.id);
    }
  }
  // The 1.5 s poll can have two questions on their way: only the latest one's answer is drawn.
  let runAsked = 0;
  /** The run just started from here: one the server had the answer of already is done at once. */
  let begun: string | null = null;
  async function loadRun() {
    const id = runId();
    const n = ++runAsked;
    if (!id) return setRun(null);
    const got = await edgeApi.run(id);
    if (id !== runId() || n !== runAsked) return;
    const prev = run();
    setRun(nextLoad(prev ?? { kind: 'loading' }, got));
    const was = prev && valueOf(prev)?.status;
    if (got.ok && (was === 'running' || begun === id) && got.value.status !== 'running') {
      void loadRuns();
      if (got.value.status === 'done') setTab('results');
    }
    if (got.ok) begun = null;
  }
  onMount(() => {
    void edgeApi.setups().then((g) => setSetups((x) => nextLoad(x, g)));
    void loadRuns();
  });
  createEffect(on(runId, () => void loadRun()));
  const running = () => valueOf(run() ?? { kind: 'loading' })?.status === 'running';
  onCleanup(everyVisible(() => {
    if (running()) void loadRun();
  }, 1_500));
  onCleanup(everyVisible(() => void loadRuns(), 30_000));

  const file = () => {
    const r = run();
    return r ? valueOf(r) : null;
  };
  const result = () => file()?.result ?? null;
  const trouble = () => troubleOfLoad(setups()) ?? troubleOfLoad(runs()) ?? (run() ? troubleOfLoad(run()!) : null);

  // A run is being started: a second click (or Enter) waits for it rather than starting another.
  const [starting, setStarting] = createSignal(false);
  async function start(cfg: Record<string, unknown>) {
    if (starting()) return;
    setNote(null);
    setStarting(true);
    const got = await edgeApi.start(cfg).finally(() => setStarting(false));
    if (!got.ok) return setNote(got.trouble.text);
    begun = got.value;
    const same = runId() === got.value;
    batch(() => {
      setRun({ kind: 'loading' });
      setRunId(got.value);
    });
    if (same) void loadRun();
    void loadRuns();
  }
  async function cancel() {
    const id = runId();
    if (!id) return;
    const got = await edgeApi.cancel(id);
    setNote(got.ok ? 'Cancelling…' : got.trouble.text);
  }
  async function remove(id: string) {
    const got = await edgeApi.remove(id);
    if (!got.ok) return setNote(got.trouble.text);
    if (runId() === id) setRunId(null);
    void loadRuns();
  }

  return (
    <div class="el">
      <div class="toolbar el-bar">
        <div class="el-tabs" role="tablist" aria-label="Edge Lab">
          <For each={TABS}>
            {(t) => (
              <button role="tab" aria-selected={tab() === t.id} classList={{ on: tab() === t.id }} data-tip={t.tip} onClick={() => setTab(t.id)}>
                {t.label}
              </button>
            )}
          </For>
        </div>
        <span class="grow" />
        <Show when={(tab() === 'results' || tab() === 'trades') && (valueOf(runs())?.length ?? 0) > 0}>
          <select class="el-sel" aria-label="Run" value={runId() ?? ''} onChange={(e) => setRunId(e.currentTarget.value || null)}>
            <For each={valueOf(runs()) ?? []}>{(r) => <option value={r.id}>{runLabel(r)}</option>}</For>
          </select>
        </Show>
        <Show when={running()}>
          <span class="el-live" data-tip={progressTxt(file()?.progress)}>
            running {Math.round(progressFrac(file()?.progress) * 100)}%
          </span>
        </Show>
      </div>
      <Show when={note()}>
        <div class="el-note">{note()}</div>
      </Show>
      <Show when={trouble()}>{(t) => <div class="el-trouble">{t().text}</div>}</Show>
      <div class="el-body">
        <Show when={tab() === 'run'}>
          <RunTab setups={valueOf(setups())} runs={valueOf(runs()) ?? []} current={file()} running={running()} starting={starting()} onStart={start} onCancel={cancel} onOpen={(id) => batch(() => { setRunId(id); setTab('results'); })} onDelete={remove} />
        </Show>
        <Show when={tab() === 'results'}>
          <div class="el-qswitch">
            <div class="el-seg" role="tablist" aria-label="Results view">
              <button role="tab" aria-selected={!qview()} classList={{ on: !qview() }} data-tip="The backtest run's results" onClick={() => setQview(false)}>
                Backtest
              </button>
              <button role="tab" aria-selected={qview()} classList={{ on: qview() }} data-tip="Does the Screener's setup-quality score pick better setups? Checked on years it never trained on, with Edge Lab's costs" onClick={() => setQview(true)}>
                Quality filter
              </button>
            </div>
          </div>
          <Show when={qview()}>
            <Suspense fallback={<div class="el-empty">Reading the Quality check…</div>}>
              <QualityFilter />
            </Suspense>
          </Show>
          <Show when={!qview()}>
            <Show when={result()} fallback={<Empty file={file()} />}>
              {(r) => (
                <Show when={r().mode === 'shortlists' && r().matrix} fallback={
                  <Show when={r().mode === 'momentum' && r().momentum} fallback={
                    <Show when={r().mode === 'plans' && r().plans} fallback={
                      <Show when={r().mode === 'exitPlan' && r().exitPlan} fallback={
                        <Show when={r().mode === 'entryPlan' && r().entryPlan} fallback={
                          <Show when={r().mode === 'parts' && r().parts} fallback={<Results file={file()!} result={r()} />}>
                            {(p) => <Suspense fallback={<div class="el-empty">Reading the results…</div>}><Parts p={p()} /></Suspense>}
                          </Show>
                        }>
                          {(p) => <Suspense fallback={<div class="el-empty">Reading the results…</div>}><EntryPlan p={p()} /></Suspense>}
                        </Show>
                      }>
                        {(p) => <Suspense fallback={<div class="el-empty">Reading the results…</div>}><ExitPlan p={p()} /></Suspense>}
                      </Show>
                    }>
                      {(p) => <Suspense fallback={<div class="el-empty">Reading the results…</div>}><SwingPlans p={p()} /></Suspense>}
                    </Show>
                  }>
                    {(m) => <MomentumResults file={file()!} result={r()}>{<MomentumView r={m()} />}</MomentumResults>}
                  </Show>
                }>
                  {(m) => (
                    <div class="el-results">
                      <RunHead file={file()!} result={r()} />
                      <Show when={r().warnings?.filter((w) => !w.includes('pairs tested')).length}>
                        <ul class="el-warnings" role="alert">
                          <For each={r().warnings?.filter((w) => !w.includes('pairs tested'))}>{(w) => <li>{w}</li>}</For>
                        </ul>
                      </Show>
                      <Show when={m().strength}>{(s) => <StrengthView s={s()} m={m()} onPick={(p) => void pickPair(p)} />}</Show>
                      <MatrixView m={m()} picked={pairId()} onPick={(p) => void pickPair(p)} />
                      <Show when={pair()}>
                        {(pl) => (
                          <Show when={valueOf(pl())} fallback={<div class="el-empty">{troubleOfLoad(pl())?.text ?? 'Reading the pair…'}</div>}>
                            {(v) => (
                              <div class="el-pair">
                                <div class="el-head">
                                  <b>{v().label}</b>
                                  <span class="el-dim">{v().from} → {v().to}</span>
                                  <Show when={m().cols.find((c) => v().id.endsWith(`~${c.id}`))?.stress}>{(st) => <span class="el-stress" data-tip="This column's fills were stress-tested">stress: {st()}</span>}</Show>
                                </div>
                                <Detail v={v()} />
                              </div>
                            )}
                          </Show>
                        )}
                      </Show>
                      <Notes result={r()} />
                    </div>
                  )}
                </Show>
              )}
            </Show>
          </Show>
        </Show>
        <Show when={tab() === 'trades'}>
          <Show when={result()} fallback={<Empty file={file()} />}>
            {(r) => (
              <Show when={r().mode === 'shortlists'} fallback={<Show when={r().variants.length} fallback={<div class="el-empty">This run has no trades list: what it found is on the Results tab.</div>}><Trades panel={props.panel} variants={r().variants} /></Show>}>
                <Show when={pair() && valueOf(pair()!)} fallback={<div class="el-empty">Pick a pair in the matrix on the Results tab to see its trades.</div>}>
                  {(v) => <Trades panel={props.panel} variants={[v()]} />}
                </Show>
              </Show>
            )}
          </Show>
        </Show>
        <Show when={tab() === 'today'}>
          <TodayTab panel={props.panel} />
        </Show>
        <Show when={tab() === 'tracking'}>
          <Suspense fallback={<div class="el-empty">Reading the track…</div>}>
            <Tracking />
          </Suspense>
        </Show>
        <Show when={tab() === 'coverage'}>
          <CoverageTab />
        </Show>
      </div>
    </div>
  );
}

function runLabel(r: RunMeta): string {
  const when = new Date(r.createdAt).toLocaleString('en-IN', { day: '2-digit', month: 'short', hour: '2-digit', minute: '2-digit', hour12: false, timeZone: 'Asia/Kolkata' });
  const v = r.mode === 'shortlists' ? `shortlists${r.pairs != null ? ` · ${r.pairs} pairs · ${r.edges ?? 0} edges` : ''}` : r.mode === 'momentum' ? 'momentum' : r.mode === 'plans' ? 'swing plans' : r.mode === 'exitPlan' ? 'my exit plan' : r.mode === 'entryPlan' ? 'my entry and exit' : r.mode === 'parts' ? 'buying in parts' : r.variants.map((x) => x.id).join('/');
  return `${when} · ${v}${r.status === 'done' ? '' : ` · ${r.status}`}`;
}

/** The run's line above any mode's results. */
function RunHead(props: { file: RunFile; result: RunFile['result'] & object }) {
  return (
    <div class="el-head">
      <b>{props.result.setupName}</b>
      <span class="el-dim">
        {props.result.from} → {props.result.to} · {props.result.days} sessions{props.result.mode === 'momentum' ? '' : ` · ${props.result.data.cases} stock-days at 5-min`} · capital {rsTxt(props.file.config.settings.capital, false)}{props.result.mode === 'momentum' ? '' : ` · risk ${props.file.config.settings.riskPct}% · slippage ${props.file.config.slippagePct}%`}
      </span>
      <Show when={props.result.mode !== 'momentum' && stressLabel(props.file.config.stress)}>{(st) => <span class="el-stress" data-tip="The stress test every column of this run ran with (a column's own may be stricter: see its header)">stress: {st()}</span>}</Show>
    </div>
  );
}

function Notes(props: { result: RunFile['result'] & object }) {
  return (
    <details class="el-notes">
      <summary>Assumptions</summary>
      <ul>
        <For each={props.result.notes}>{(n) => <li>{n}</li>}</For>
      </ul>
    </details>
  );
}

function MomentumResults(props: { file: RunFile; result: RunFile['result'] & object; children: JSX.Element }) {
  return (
    <div class="el-results">
      <RunHead file={props.file} result={props.result} />
      {/* The survivorship note is the view's own banner; the rest (a benchmark left out) here. */}
      <Show when={momentumWarnings(props.result.warnings).length}>
        <ul class="el-warnings" role="alert">
          <For each={momentumWarnings(props.result.warnings)}>{(w) => <li>{w}</li>}</For>
        </ul>
      </Show>
      {props.children}
      <Notes result={props.result} />
    </div>
  );
}

function Empty(props: { file: RunFile | null }) {
  const f = () => props.file;
  return (
    <div class="el-empty">
      <Show when={f()} fallback="No finished run yet: start one on the Run tab.">
        {(x) => (x().status === 'running' ? progressTxt(x().progress) : x().status === 'failed' ? `This run failed: ${x().error ?? 'unknown error'}` : x().status === 'cancelled' ? 'This run was cancelled.' : 'No results.')}
      </Show>
    </div>
  );
}

// ---------------------------------------------------------------- Run

function Field(props: { label: string; tip: string; children: JSX.Element }) {
  return (
    <label class="el-field" data-tip={props.tip}>
      <span>{props.label}</span>
      {props.children}
    </label>
  );
}

function ProgressBar(props: { p: RunFile['progress'] }) {
  const pct = () => progressFrac(props.p) * 100;
  return (
    <div class="el-progress" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(pct())}>
      <div class="el-progress-bar" style={{ width: `${pct().toFixed(1)}%` }} />
      <span>{progressTxt(props.p)}</span>
    </div>
  );
}

function RunTab(props: { setups: Setups | null; runs: RunMeta[]; current: RunFile | null; running: boolean; starting: boolean; onStart: (cfg: Record<string, unknown>) => void; onCancel: () => void; onOpen: (id: string) => void; onDelete: (id: string) => void }) {
  const d = () => props.setups?.defaults;
  const [choices, setChoices] = createSignal<Choices>({ ...DEFAULT_CHOICES });
  const [from, setFrom] = createSignal('');
  const [to, setTo] = createSignal('');
  const [capital, setCapital] = createSignal('');
  const [risk, setRisk] = createSignal('');
  const [maxTrades, setMaxTrades] = createSignal('');
  const [slip, setSlip] = createSignal('');
  const [minValue, setMinValue] = createSignal('');
  const [holdOut, setHoldOut] = createSignal('');
  const [carry, setCarry] = createSignal(false);
  const [problem, setProblem] = createSignal<string | null>(null);
  /** The run whose × was clicked once: a second click deletes it. */
  const [armed, setArmed] = createSignal<string | null>(null);
  const ch = (patch: Partial<Choices>) => setChoices({ ...choices(), ...patch });
  const variants = createMemo(() => variantsOf(choices()));
  /** The setup picked (WT-21): the first until another is chosen. */
  const [setupId, setSetupId] = createSignal<string | null>(null);
  const setup = () => props.setups?.setups.find((s) => s.id === setupId()) ?? props.setups?.setups[0];
  const [mode, setMode] = createSignal<Mode>('plans');
  const [planCapital, setPlanCapital] = createSignal('');
  const [planRisk, setPlanRisk] = createSignal('');
  const [sl, setSl] = createSignal<ShortlistChoice | null>(null);
  const shortlist = () => sl() ?? shortlistDefaults(props.setups);
  const [mom, setMom] = createSignal<MomentumConfig | null>(null);
  const momentum = (): MomentumConfig => mom() ?? props.setups?.momentum ?? { scores: ['twelveOne', 'volAdjusted'], months: 1, universe: 300, topN: 25, buffer: 1.5, regime: true, slippagePct: 0.1, rfPct: 6 };

  /** The swing plans, or my exit plan: everything is fixed but the account's money, and for the first its risk. */
  function runPlans(mode: 'plans' | 'exitPlan' | 'entryPlan' | 'parts') {
    const [capital, risk] = [planCapital().trim() ? numIn(planCapital(), 10_000, 1e12) : undefined, planRisk().trim() ? numIn(planRisk(), 0.1, 5) : undefined];
    if (capital === null) return setProblem('Capital must be a number from 10,000');
    if (risk === null) return setProblem('Risk % must be a number from 0.1 to 5');
    setProblem(null);
    props.onStart({ mode, plans: { capital: capital ?? 1_000_000, riskPct: risk ?? 1 } });
  }

  function submit() {
    const cfg: Record<string, unknown> = { mode: mode(), setup: setup()?.id ?? 'pdh-breakout', variants: variants(), carry: carry() };
    if (mode() === 'shortlists') {
      const body = shortlistBody(shortlist());
      if (!body.screens.length) return setProblem('Pick at least one screen');
      if (!body.models.length) return setProblem('Pick at least one entry model');
      cfg.shortlist = body;
      if (stressLabel(shortlist().stress)) cfg.stress = shortlist().stress;
    }
    if (mode() === 'momentum') {
      if (!momentum().scores.length) return setProblem('Pick at least one score');
      cfg.momentum = momentum();
    }
    const settings: Record<string, number> = {};
    const fields: [string, () => string, number, number, (v: number) => void][] = [
      ['Capital', capital, 10_000, 1e12, (v) => (settings.capital = v)],
      ['Risk %', risk, 0.01, 5, (v) => (settings.riskPct = v)],
      ['Max trades a day', maxTrades, 1, 50, (v) => (cfg.maxTradesPerDay = Math.round(v))],
      ['Slippage %', slip, 0, 2, (v) => (cfg.slippagePct = v)],
      ['Min traded value', minValue, 0, 100_000, (v) => (cfg.minAvgValueCr = v)],
      ['Hold-out %', holdOut, 0, 90, (v) => (cfg.oosFraction = v / 100)],
    ];
    for (const [name, get, lo, hi, put] of fields) {
      if (get().trim() === '') continue;
      const v = numIn(get(), lo, hi);
      if (v === null) return setProblem(`${name} must be a number from ${lo} to ${hi}`);
      put(v);
    }
    if (mode() === 'universe' && !variants().length) return setProblem('Pick at least one variant');
    if (from() && to() && from() > to()) return setProblem('From must be on or before To');
    if (from()) cfg.from = from();
    if (to()) cfg.to = to();
    if (Object.keys(settings).length) cfg.settings = settings;
    setProblem(null);
    props.onStart(cfg);
  }

  const ph = (v: unknown, suffix = '') => (v == null ? '' : `${v}${suffix}`);
  const runWord = () => (mode() === 'shortlists' ? 'Run the matrix' : mode() === 'momentum' ? 'Run the portfolio' : `Run ${variants().length > 1 ? `${variants().length} variants` : 'backtest'}`);
  return (
    <div class="el-run">
      <div class="el-seg el-modes" role="radiogroup" aria-label="What to test">
        <For each={[
          { id: 'plans' as Mode, l: 'Swing plans', tip: 'Which entry, exit and way of buying would have paid, on every NSE stock: one button, no settings' },
          { id: 'universe' as Mode, l: 'Whole universe', tip: 'A setup and its growth variants on every liquid stock: the rule alone' },
          { id: 'shortlists' as Mode, l: 'Shortlists', tip: "Each screen's list every day as a shortlist, crossed with entry models: which pair has an edge?" },
          { id: 'momentum' as Mode, l: 'Momentum portfolio', tip: 'The strongest stocks held for a month at a time, against NIFTY bought and held' },
        ]}>
          {(o) => (
            <button role="radio" aria-checked={mode() === o.id} classList={{ on: mode() === o.id }} data-tip={o.tip} onClick={() => setMode(o.id)}>
              {o.l}
            </button>
          )}
        </For>
      </div>
      <Show when={mode() === 'plans'}>
        <section class="el-box sp-run">
          <h3>Buying in parts · a larger position behind one 7% stop</h3>
          <p class="sp-note">
            Your setup bought in parts: 40% at the next open, 30% once 5% up, 30% once 10% up, with one stop 7% under the average of all, then a trailing stop 20% under the high. Against one buy with a 15% stop, one with 7%, and seven variations. The question is whether the parts make more for what they risk, or are only a larger bet.
          </p>
          <div class="el-row">
            <Show when={!props.running}>
              <button class="el-btn primary sp-mine sp-parts" disabled={!props.setups || props.starting} onClick={() => runPlans('parts')}>{props.starting ? 'Starting…' : 'Test buying in parts'}</button>
              <Show when={props.runs.find((r) => r.mode === 'parts' && r.status === 'done')}>
                {(r) => (
                  <button class="el-btn" data-tip="The latest finished one" onClick={() => props.onOpen(r().id)}>
                    See the last result
                  </button>
                )}
              </Show>
            </Show>
          </div>
          <h3 class="sp-second">Swing plans · which entry, exit and way of buying would have paid, on every NSE stock</h3>
          <p class="sp-note">
            It buys every stock by four fixed entries, sells by fourteen fixed exits, tries buying back after a stop and five ways to put the money in, picks the best on the first years and checks that one on the later ones. It then trades it as an account of ₹10 lakh against NIFTY 50. There is nothing to choose; it takes some minutes and never places an order.
          </p>
          <div class="el-row">
            <Show when={props.running} fallback={<button class="el-btn primary sp-go" disabled={!props.setups || props.starting} onClick={() => runPlans('plans')}>{props.starting ? 'Starting…' : 'Run the whole-market test'}</button>}>
              <button class="el-btn" onClick={() => props.onCancel()}>Stop</button>
            </Show>
            <Show when={!props.running && props.runs.find((r) => r.mode === 'plans' && r.status === 'done')}>
              {(r) => (
                <button class="el-btn" data-tip="The latest finished one" onClick={() => props.onOpen(r().id)}>
                  See the last result
                </button>
              )}
            </Show>
          </div>
          <h3 class="sp-second">My exit plan · your stop and targets, on strong stocks in an uptrend</h3>
          <p class="sp-note">
            Stops of 3, 4, 5 and 6%, touched in the day; 25% sold at +40% and 25% at +50%; the rest, and all before that, sold after a close under the 50-day average. The days to buy are drawn by chance, as yours are your own. Beside it: wider stops, waiting for the close, starting the 50-day rule later, and selling under the 200-day average.
          </p>
          <div class="el-row">
            <Show when={!props.running}>
              <button class="el-btn primary sp-mine" disabled={!props.setups || props.starting} onClick={() => runPlans('exitPlan')}>{props.starting ? 'Starting…' : 'Test my exit plan'}</button>
              <Show when={props.runs.find((r) => r.mode === 'exitPlan' && r.status === 'done')}>
                {(r) => (
                  <button class="el-btn" data-tip="The latest finished one" onClick={() => props.onOpen(r().id)}>
                    See the last result
                  </button>
                )}
              </Show>
            </Show>
          </div>
          <h3 class="sp-second">My entry and exit · your setups with your exits, every signal on every stock</h3>
          <p class="sp-note">
            The same strong stocks, bought when they come back near the 20-day average in a tight range, a flag, a base or a VCP: at the next open, or over the setup's high. Sold by your plan, or a wider trailing stop. The question is whether waiting for the setup beats a random day of the same stocks.
          </p>
          <div class="el-row">
            <Show when={!props.running}>
              <button class="el-btn primary sp-mine sp-both" disabled={!props.setups || props.starting} onClick={() => runPlans('entryPlan')}>{props.starting ? 'Starting…' : 'Test my entry and exit'}</button>
              <Show when={props.runs.find((r) => r.mode === 'entryPlan' && r.status === 'done')}>
                {(r) => (
                  <button class="el-btn" data-tip="The latest finished one" onClick={() => props.onOpen(r().id)}>
                    See the last result
                  </button>
                )}
              </Show>
            </Show>
          </div>
          <Show when={problem()}>
            <div class="el-warn">{problem()}</div>
          </Show>
          <Show when={props.running && props.current}>{(f) => <ProgressBar p={f().progress} />}</Show>
          <Show when={!props.running && (props.current?.mode === 'plans' || props.current?.mode === 'exitPlan' || props.current?.mode === 'entryPlan' || props.current?.mode === 'parts') && props.current?.status === 'failed'}>
            <div class="el-warn">The last one stopped: {props.current?.error ?? 'unknown error'}</div>
          </Show>
          <details class="el-notes">
            <summary>Settings</summary>
            <div class="el-row">
              <Field label="Capital ₹" tip="What the account starts with. Blank: 10,00,000">
                <input class="el-in" inputmode="decimal" placeholder="1000000" value={planCapital()} onInput={(e) => setPlanCapital(e.currentTarget.value)} />
              </Field>
              <Field label="Risk %" tip="Part of the account lost if a position's first exit is hit. Blank: 1. My exit plan always shows both 1 and 0.5">
                <input class="el-in" inputmode="decimal" placeholder="1" value={planRisk()} onInput={(e) => setPlanRisk(e.currentTarget.value)} />
              </Field>
            </div>
          </details>
        </section>
      </Show>
      <Show when={mode() === 'shortlists'}>
        <ShortlistForm setups={props.setups} choice={shortlist()} onChange={setSl} />
      </Show>
      <Show when={mode() === 'momentum'}>
        <MomentumForm value={momentum()} onChange={setMom} />
      </Show>
      <Show when={mode() === 'universe'}>
      <section class="el-box">
        <h3>Setup</h3>
        <div class="el-row">
          <select class="el-sel" aria-label="Setup" value={setup()?.id ?? 'pdh-breakout'} onChange={(e) => setSetupId(e.currentTarget.value || null)}>
            <For each={props.setups?.setups ?? []}>{(s) => <option value={s.id}>{s.name}</option>}</For>
          </select>
          <span class="el-dim el-desc">{setup()?.description ?? 'Loading…'}</span>
        </div>
        <h3>Variants · run side by side</h3>
        <div class="el-row">
          <label class="el-check" data-tip="The rulebook alone">
            <input type="checkbox" checked={choices().a} onChange={(e) => ch({ a: e.currentTarget.checked })} /> (a) S1
          </label>
          <label class="el-check" data-tip="Only stocks whose latest usable quarter's sales grew more than the threshold over the same quarter a year before">
            <input type="checkbox" checked={choices().b} onChange={(e) => ch({ b: e.currentTarget.checked })} /> (b) + sales growth
          </label>
          <label class="el-check" data-tip="Sales and net profit both grew more than the threshold, year on year (screener.in's quarters: sales and revenue are the same line)">
            <input type="checkbox" checked={choices().c} onChange={(e) => ch({ c: e.currentTarget.checked })} /> (c) + sales and profit growth
          </label>
          <Field label="YoY >" tip="The growth threshold, percent">
            <input class="el-num" inputmode="decimal" value={choices().growth} onChange={(e) => ch({ growth: numIn(e.currentTarget.value, 0, 1000) ?? 25 })} />
            <span class="el-dim">%</span>
          </Field>
        </div>
        <div class="el-row">
          <label class="el-check" data-tip="Add to every variant: NIFTY 50 above its 50-day average at the previous close, and not down more than 1% at the trigger">
            <input type="checkbox" checked={choices().regime} onChange={(e) => ch({ regime: e.currentTarget.checked })} /> Market regime filter
          </label>
          <label class="el-check" data-tip="Add to every variant: the stock's 3-month return above NIFTY's, and its sector's average too">
            <input type="checkbox" checked={choices().rs} onChange={(e) => ch({ rs: e.currentTarget.checked })} /> Relative strength filter
          </label>
        </div>
      </section>
      </Show>
      <Show when={mode() !== 'plans'}>
      <section class="el-box">
        <h3>Period and money · blank is the Trade Plan's figure</h3>
        <div class="el-grid">
          <Field label="From" tip="Blank: from the first day with 5-min bars">
            <input type="date" class="el-in" value={from()} onChange={(e) => setFrom(e.currentTarget.value)} />
          </Field>
          <Field label="To" tip="Blank: to the last day kept">
            <input type="date" class="el-in" value={to()} onChange={(e) => setTo(e.currentTarget.value)} />
          </Field>
          <Field label="Capital ₹" tip="Fixed through the run, as in Settings (no compounding)">
            <input class="el-in" inputmode="decimal" placeholder={ph(d()?.settings.capital)} value={capital()} onInput={(e) => setCapital(e.currentTarget.value)} />
          </Field>
          <Field label="Risk %" tip="Capital at risk per trade">
            <input class="el-in" inputmode="decimal" placeholder={ph(d()?.settings.riskPct)} value={risk()} onInput={(e) => setRisk(e.currentTarget.value)} />
          </Field>
          <Field label="Trades/day" tip="Entries a day, the whole book">
            <input class="el-in" inputmode="numeric" placeholder={ph(d()?.maxTradesPerDay)} value={maxTrades()} onInput={(e) => setMaxTrades(e.currentTarget.value)} />
          </Field>
          <Field label="Slippage %" tip="Per side, on every fill but limits filled at their limit">
            <input class="el-in" inputmode="decimal" placeholder={ph(d()?.slippagePct)} value={slip()} onInput={(e) => setSlip(e.currentTarget.value)} />
          </Field>
          <Field label="Liquidity ₹cr" tip="Universe: 20-day average traded value at least this">
            <input class="el-in" inputmode="decimal" placeholder={ph(d()?.minAvgValueCr)} value={minValue()} onInput={(e) => setMinValue(e.currentTarget.value)} />
          </Field>
          <Field label="Hold-out %" tip="The latest share of the period kept out of sample">
            <input class="el-in" inputmode="decimal" placeholder={d() ? String(Math.round(d()!.oosFraction * 100)) : ''} value={holdOut()} onInput={(e) => setHoldOut(e.currentTarget.value)} />
          </Field>
        </div>
        <div class="el-row">
          <label class="el-check" classList={{ hide: mode() === 'momentum' }} data-tip="Off: every trade squares off at 15:15. On: the 15:00 review's carry to MTF with every stock taken as MTF-eligible and no results-date check (neither is kept historically), held days on daily bars (in the shortlist mode, S1 with its rulebook exits only)">
            <input type="checkbox" checked={carry()} onChange={(e) => setCarry(e.currentTarget.checked)} /> Model the 15:00 carry to MTF
          </label>
          <span class="grow" />
          <Show when={props.running} fallback={<button class="el-btn primary" disabled={!props.setups || props.starting} onClick={submit}>{props.starting ? 'Starting…' : runWord()}</button>}>
            <button class="el-btn" onClick={() => props.onCancel()}>Cancel run</button>
          </Show>
        </div>
        <Show when={problem()}>
          <div class="el-warn">{problem()}</div>
        </Show>
        <Show when={props.running && props.current}>{(f) => <ProgressBar p={f().progress} />}</Show>
      </section>
      </Show>
      <section class="el-box">
        <h3>Runs</h3>
        <Show when={props.runs.length} fallback={<div class="el-dim">None yet.</div>}>
          <div class="el-scroll">
          <table class="el-table">
            <thead>
              <tr>
                <th>Started</th>
                <th>Period</th>
                <th>Variants · trades · expectancy</th>
                <th>Status</th>
                <th />
              </tr>
            </thead>
            <tbody>
              <For each={props.runs}>
                {(r) => (
                  <tr
                    class="pick"
                    tabIndex={0}
                    onClick={() => props.onOpen(r.id)}
                    onKeyDown={(e) => {
                      if (e.target === e.currentTarget && (e.key === 'Enter' || e.key === ' ')) {
                        e.preventDefault();
                        props.onOpen(r.id);
                      }
                    }}
                  >
                    <td>{runLabel(r).split(' · ')[0]}</td>
                    <td>{r.from && r.to ? `${r.from} → ${r.to}` : '–'}</td>
                    <td class="el-left">
                      <Show when={r.mode === 'shortlists'} fallback={<For each={r.variants}>{(v) => <span class={`el-vchip ${VERDICT_TONE[v.verdict] ?? ''}`} data-tip={v.label}>{r.mode === 'momentum' || r.mode === 'plans' || r.mode === 'exitPlan' || r.mode === 'entryPlan' || r.mode === 'parts' ? `${v.id} CAGR ${pctTxt(v.expectancyR, 1, true)}` : `${v.id} ${v.trades} ${rTxt(v.expectancyR)}`}</span>}</For>}>
                        <span class={`el-vchip ${r.edges ? 'pos' : ''}`} data-tip={r.variants.map((v) => `${v.id} ${v.trades} ${rTxt(v.expectancyR)}`).join(' · ') || 'No pair passed'}>{r.pairs != null ? `${r.pairs} pairs · ${r.judged ?? 0} judged · ${r.edges ?? 0} edges` : 'shortlists'}</span>
                      </Show>
                    </td>
                    <td class={r.status === 'failed' ? 'neg' : 'el-dim'} data-tip={r.error ?? ''}>{r.status}</td>
                    <td>
                      <Show when={r.status !== 'running'}>
                        <button
                          class="el-x"
                          classList={{ armed: armed() === r.id }}
                          aria-label={armed() === r.id ? 'Click again to delete this run' : 'Delete this run'}
                          data-tip={armed() === r.id ? 'Click again to delete: a run cannot be brought back' : 'Delete this run'}
                          onClick={(e) => {
                            e.stopPropagation();
                            // Two clicks: a finished run is hours of work, gone at once otherwise.
                            if (armed() !== r.id) {
                              setArmed(r.id);
                              // Safari does not focus a clicked button, so no blur ends it: a few seconds do.
                              setTimeout(() => armed() === r.id && setArmed(null), 5_000);
                              return;
                            }
                            setArmed(null);
                            props.onDelete(r.id);
                          }}
                          onBlur={() => armed() === r.id && setArmed(null)}
                        >
                          {armed() === r.id ? 'Delete?' : '×'}
                        </button>
                      </Show>
                    </td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
          </div>
        </Show>
      </section>
    </div>
  );
}

// ---------------------------------------------------------------- Results

type Metric = { label: string; tip: string; of: (s: Summary) => string; tone?: (s: Summary) => string };

const METRICS: Metric[] = [
  { label: 'Trades', tip: 'Closed trades in the period', of: (s) => `${s.trades}${s.enough ? '' : ' (few)'}` },
  { label: 'Win rate', tip: 'Share with net P&L above zero', of: (s) => pctTxt(s.winRate, 0) },
  { label: 'Avg win / loss', tip: 'In net R', of: (s) => `${rTxt(s.avgWinR)} / ${rTxt(s.avgLossR)}` },
  { label: 'Expectancy', tip: 'Mean net R a trade, and its bootstrap 90% interval', of: (s) => `${rTxt(s.expectancyR)}${s.ci90 ? ` (${rTxt(s.ci90[0])}…${rTxt(s.ci90[1])})` : ''}`, tone: (s) => toneOf(s.expectancyR) },
  { label: 'Per trade ₹', tip: 'Mean net rupees a trade', of: (s) => rsTxt(s.expectancyRs), tone: (s) => toneOf(s.expectancyRs) },
  { label: 'Profit factor', tip: 'Net wins ÷ net losses', of: (s) => pfTxt(s.profitFactor) },
  { label: 'Net P&L', tip: 'After charges, slippage and MTF interest', of: (s) => `${rsTxt(s.net)} · ${pctTxt(s.returnPct, 1, true)}`, tone: (s) => toneOf(s.net) },
  { label: 'CAGR-like', tip: 'The return a year at that pace on the fixed capital (250 sessions a year)', of: (s) => pctTxt(s.cagrPct, 1, true) },
  { label: 'Max drawdown', tip: 'Daily equity from its peak: ₹, percent, and in R on the running sum of R', of: (s) => `${rsTxt(-s.maxDdRs)} · ${pctTxt(-s.maxDdPct)} · ${rTxt(-s.maxDdR, 1)}`, tone: (s) => (s.maxDdRs > 0 ? 'neg' : 'flat') },
  { label: 'Losing streak', tip: 'The most losers in a row', of: (s) => String(s.longestLosingStreak) },
  { label: 'Avg hold', tip: 'Entry to last sale', of: (s) => holdTxt(s.avgHoldMin) },
  { label: 'Exposure', tip: 'Share of sessions with a position on', of: (s) => pctTxt(s.exposurePct, 0) },
  { label: 'Costs', tip: 'Charges (the journal model), MTF interest and slippage (in the prices; old runs did not count it)', of: (s) => rsTxt(-allCosts(s)) },
  { label: 'Costs a trade', tip: "The average trade's charges, interest and slippage over its risk", of: (s) => rTxt(s.costR) },
];

function Results(props: { file: RunFile; result: RunFile['result'] & object }) {
  const [pick, setPick] = createSignal(0);
  const v = () => props.result.variants[Math.min(pick(), props.result.variants.length - 1)]!;
  const many = () => props.result.variants.length > 1;
  return (
    <div class="el-results">
      <div class="el-head">
        <b>{props.result.setupName}</b>
        <span class="el-dim">
          {props.result.from} → {props.result.to} · {props.result.days} sessions · {props.result.data.cases} stock-days at 5-min · capital {rsTxt(props.file.config.settings.capital, false)} · risk {props.file.config.settings.riskPct}% · carry {props.file.config.carry ? 'on' : 'off'}
        </span>
      </div>
      <Show when={many()}>
        <div class="el-scroll">
          <table class="el-table el-compare">
            <thead>
              <tr>
                <th />
                <For each={props.result.variants}>
                  {(x, i) => (
                    <th classList={{ on: i() === pick() }} data-tip={x.filters.join(' · ') || 'No filter'}>
                      <button class="el-link" onClick={() => setPick(i())}>{x.label}</button>
                    </th>
                  )}
                </For>
              </tr>
            </thead>
            <tbody>
              <tr>
                <td>Verdict</td>
                <For each={props.result.variants}>{(x) => <td class={`el-vk ${VERDICT_TONE[x.verdict.kind] ?? ''}`} data-tip={x.verdict.text}>{verdictWord(x.verdict.kind)}</td>}</For>
              </tr>
              <For each={METRICS}>
                {(m) => (
                  <tr>
                    <td data-tip={m.tip}>{m.label}</td>
                    <For each={props.result.variants}>{(x) => <td class={m.tone?.(x.summary) ?? ''}>{m.of(x.summary)}</td>}</For>
                  </tr>
                )}
              </For>
              <tr>
                <td data-tip="Expectancy and trades before the split, and after it">In / out of sample</td>
                <For each={props.result.variants}>{(x) => <td>{`${rTxt(x.inSample.expectancyR)} (${x.inSample.trades}) / ${rTxt(x.outSample.expectancyR)} (${x.outSample.trades})`}</td>}</For>
              </tr>
              <tr>
                <td data-tip="The days the variant ran: a growth filter starts once results are usable">Period</td>
                <For each={props.result.variants}>{(x) => <td class="el-dim">{x.from ? `${x.from} → ${x.to}` : 'no data'}</td>}</For>
              </tr>
            </tbody>
          </table>
        </div>
      </Show>
      <Show when={many()}>
        <div class="el-chips" role="radiogroup" aria-label="Variant">
          <For each={props.result.variants}>
            {(x, i) => (
              <button role="radio" aria-checked={i() === pick()} classList={{ on: i() === pick() }} onClick={() => setPick(i())}>
                {x.label}
              </button>
            )}
          </For>
        </div>
      </Show>
      <Show when={props.result.warnings?.length}>
        <ul class="el-warnings" role="alert">
          <For each={props.result.warnings}>{(w) => <li>{w}</li>}</For>
        </ul>
      </Show>
      <Detail v={v()} />
      <details class="el-notes">
        <summary>Data used and assumptions</summary>
        <p class="el-dim">
          {props.result.data.stocksWithDaily} stocks with daily bars, {props.result.data.stocksWithIntraday} with 5-min bars ({props.result.data.intradayFrom} → {props.result.data.intradayTo}), {props.result.data.stocksWithFundamentals} with results (usable from {props.result.data.fundamentalsFrom ?? '–'}); {props.result.data.candidates} candidate stock-days ({Number(props.result.data.outsideIntraday ?? 0)} more outside 5-min coverage were skipped), {props.result.data.cases} read at 5-min, {props.result.data.noIntraday} without 5-min bars, {props.result.data.noBaseline} without an RVol baseline; NIFTY 5-min bars on {props.result.data.niftyIntradayDays} sessions. Of the period's {props.result.data.liquidStockDays ?? '–'} stock-days liquid enough at the time, {props.result.data.liquidWithIntraday ?? '–'} have 5-min bars.
        </p>
        <ul>
          <For each={props.result.notes}>{(n) => <li>{n}</li>}</For>
        </ul>
      </details>
    </div>
  );
}

/** One variant's or pair's verdict, figures, curve, R spread, breakdowns and funnel. */
function Detail(props: { v: VariantResult }) {
  const [table, setTable] = createSignal('year');
  return (
    <>
      <div class={`el-verdict ${VERDICT_TONE[props.v.verdict.kind] ?? ''}`}>
        <b>{verdictWord(props.v.verdict.kind)}</b> {props.v.verdict.text}
      </div>
      <Show when={props.v.summary.trades > 0}>
        <div class="el-cards">
          <Card label="Expectancy" value={rTxt(props.v.summary.expectancyR)} tone={toneOf(props.v.summary.expectancyR)} sub={props.v.summary.ci90 ? `90% CI ${rTxt(props.v.summary.ci90![0])}…${rTxt(props.v.summary.ci90![1])}` : 'too few for an interval'} tip="Mean net R a trade; the bootstrap 90% interval of that mean (whole days resampled)" />
          <Card label="Trades" value={String(props.v.summary.trades)} sub={`${props.v.summary.wins}W ${props.v.summary.losses}L · ${pctTxt(props.v.summary.winRate, 0)}`} tip="Closed trades; winners have net P&L above zero" />
          <Card label="Net P&L" value={rsTxt(props.v.summary.net)} tone={toneOf(props.v.summary.net)} sub={`${pctTxt(props.v.summary.returnPct, 1, true)} · costs ${rsTxt(-allCosts(props.v.summary))}`} tip="The whole period after charges, slippage and MTF interest, on the fixed capital; costs: charges, interest and slippage paid" />
          <Card label="Per trade ₹" value={rsTxt(props.v.summary.expectancyRs)} tone={toneOf(props.v.summary.expectancyRs)} sub={props.v.summary.costR == null ? 'net of costs' : `costs ${rTxt(props.v.summary.costR)} a trade`} tip="The average trade's net rupees after every cost; its costs (charges, interest and slippage) in R" />
          <Card label="Profit factor" value={pfTxt(props.v.summary.profitFactor)} sub={`avg ${rTxt(props.v.summary.avgWinR)} / ${rTxt(props.v.summary.avgLossR)}`} tip="Net wins ÷ net losses; average winner and loser in R" />
          <Card label="Max drawdown" value={pctTxt(-props.v.summary.maxDdPct)} tone={props.v.summary.maxDdPct > 0 ? 'neg' : 'flat'} sub={`${rsTxt(-props.v.summary.maxDdRs)} · ${rTxt(-props.v.summary.maxDdR, 1)} · streak ${props.v.summary.longestLosingStreak}`} tip="The deepest fall of daily equity from a peak; in R; the most losers in a row" />
          <Card label="Hold · exposure" value={holdTxt(props.v.summary.avgHoldMin)} sub={`in a trade ${pctTxt(props.v.summary.exposurePct, 0)} of sessions`} tip="Average time from entry to the last sale; share of sessions with a position on" />
        </div>
        <SampleTable v={props.v} />
        <Curve v={props.v} />
        <Histogram v={props.v} />
        <div class="el-tabs2" role="tablist">
          <For each={BREAKDOWNS.filter((b) => props.v.breakdowns[b.key])}>
            {(b) => (
              <button role="tab" aria-selected={table() === b.key} classList={{ on: table() === b.key }} onClick={() => setTable(b.key)}>
                {b.label}
              </button>
            )}
          </For>
        </div>
        <Breakdown table={table()} rows={props.v.breakdowns[table()] ?? []} />
      </Show>
      <Funnel v={props.v} />
    </>
  );
}

const verdictWord = (k: string): string => ({ edge: 'Edge', noEdge: 'No edge', decays: 'Fades out of sample', inconclusive: 'Inconclusive', insufficient: 'Too few trades' } as Record<string, string>)[k] ?? k;

function Card(props: { label: string; value: string; sub?: string; tone?: string; tip: string }) {
  return (
    <div class="el-card" data-tip={props.tip}>
      <span class="el-card-l">{props.label}</span>
      <b class={`el-card-v ${props.tone ?? ''}`}>{props.value}</b>
      <Show when={props.sub}>
        <span class="el-card-s">{props.sub}</span>
      </Show>
    </div>
  );
}

function SampleTable(props: { v: VariantResult }) {
  const rows: Metric[] = [METRICS[0]!, METRICS[1]!, METRICS[3]!, METRICS[5]!, METRICS[6]!, METRICS[8]!];
  return (
    <div class="el-scroll">
      <table class="el-table">
        <thead>
          <tr>
            <th data-tip={`The latest part of the period, from ${props.v.split ?? '–'}, held out`}>In vs out of sample</th>
            <th>In · to {props.v.split ?? '–'}</th>
            <th>Out · from {props.v.split ?? '–'}</th>
          </tr>
        </thead>
        <tbody>
          <For each={rows}>
            {(m) => (
              <tr>
                <td>{m.label}</td>
                <td class={m.tone?.(props.v.inSample) ?? ''}>{m.of(props.v.inSample)}</td>
                <td class={m.tone?.(props.v.outSample) ?? ''}>{m.of(props.v.outSample)}</td>
              </tr>
            )}
          </For>
        </tbody>
      </table>
    </div>
  );
}

const CW = 600;
const CH = 120;
const DH = 36;

function Curve(props: { v: VariantResult }) {
  const p = createMemo(() => curvePaths(props.v.curve, CW, CH, DH));
  const split = () => {
    const i = props.v.curve.findIndex((c) => props.v.split != null && c.day >= props.v.split);
    return i > 0 ? (i / (props.v.curve.length - 1)) * CW : null;
  };
  return (
    <div class="el-chart">
      <div class="el-chart-head">
        <span>Equity (₹, daily close, carried positions marked)</span>
        <span class="el-dim">
          {rsTxt(p().lo, false)} – {rsTxt(p().hi, false)} · worst drawdown {pctTxt(p().ddLo)}
        </span>
      </div>
      <svg viewBox={`0 0 ${CW} ${CH + DH + 4}`} preserveAspectRatio="none" class="el-svg" role="img" aria-label="Equity curve with its drawdown under it">
        <Show when={split()}>{(x) => <line x1={x()} x2={x()} y1="0" y2={CH + DH + 4} class="el-split" />}</Show>
        <path d={p().eq} class="el-eq" />
        <g transform={`translate(0 ${CH + 4})`}>
          <path d={p().dd} class="el-dd" />
        </g>
      </svg>
      <Show when={split()}>
        <div class="el-dim el-legend">The dashed line is where the out-of-sample part starts ({props.v.split}).</div>
      </Show>
    </div>
  );
}

function Histogram(props: { v: VariantResult }) {
  const max = () => Math.max(1, ...props.v.histogram.map((b) => b.count));
  return (
    <div class="el-chart">
      <div class="el-chart-head">
        <span>R per trade (net)</span>
        <span class="el-dim">{props.v.summary.trades} trades</span>
      </div>
      <div class="el-hist" role="img" aria-label="How many trades ended in each half-R band">
        <For each={props.v.histogram}>
          {(b) => (
            <div class="el-hbar" data-tip={`${binLabel(b)}: ${b.count}`}>
              <div class={`el-hfill ${b.hi != null && b.hi <= 0 ? 'neg' : 'pos'}`} style={{ height: `${(b.count / max()) * 100}%` }} />
              <span>{b.lo == null ? `<${b.hi}` : b.lo}</span>
            </div>
          )}
        </For>
      </div>
    </div>
  );
}

function Breakdown(props: { table: string; rows: VariantResult['breakdowns'][string] }) {
  return (
    <div class="el-scroll">
      <table class="el-table">
        <thead>
          <tr>
            <th />
            <th>Trades</th>
            <th>Win</th>
            <th>Avg R</th>
            <th>Total R</th>
            <th>Net</th>
            <th>PF</th>
          </tr>
        </thead>
        <tbody>
          <For each={props.rows}>
            {(r) => (
              <tr>
                <td>{rowKey(props.table, r.key)}</td>
                <td>{r.trades}</td>
                <td>{pctTxt(r.winRate, 0)}</td>
                <td class={toneOf(r.avgR)}>{rTxt(r.avgR)}</td>
                <td class={toneOf(r.totalR)}>{rTxt(r.totalR, 1)}</td>
                <td class={toneOf(r.net)}>{rsTxt(r.net)}</td>
                <td>{pfTxt(r.profitFactor)}</td>
              </tr>
            )}
          </For>
        </tbody>
      </table>
    </div>
  );
}

function Funnel(props: { v: VariantResult }) {
  const c = () => props.v.counters;
  const blocked = () => Object.entries(c().blocked).map(([k, n]) => `${k} ${n}`).join(', ') || 'none';
  return (
    <div class="el-funnel el-dim">
      {props.v.watched} stock-days watched{props.v.noFundamentals ? ` (${props.v.noFundamentals} left out without results)` : ''} → {c().signals} signals → {c().entries} entries · not filled {c().unfilled} · over the day's limit {c().maxTrades} · blocked by risk: {blocked()}
      {c().filteredIntraday ? ` · NIFTY down ${c().filteredIntraday}` : ''}
      {c().carried ? ` · carried ${c().carried}` : ''}
      {c().stopsPlaced ? ` · ORB buy-stops ${c().stopsPlaced}, never reached ${c().untriggered ?? 0}` : ''}
    </div>
  );
}

// ---------------------------------------------------------------- Trades

const COLS: { key: SortKey | null; label: string }[] = [
  { key: 'day', label: 'Day' },
  { key: 'symbol', label: 'Stock' },
  { key: null, label: 'Entry' },
  { key: null, label: 'Stop' },
  { key: null, label: 'Qty' },
  { key: null, label: 'Exit' },
  { key: 'exit', label: 'Why' },
  { key: 'r', label: 'R' },
  { key: 'net', label: 'Net' },
  { key: 'rvol', label: 'RVol' },
  { key: 'hold', label: 'Hold' },
];

const SHOW = 300;

function Trades(props: { panel: EdgeLabPanelState; variants: VariantResult[] }) {
  const [pick, setPick] = createSignal(0);
  const [sort, setSort] = createSignal<{ key: SortKey; desc: boolean }>({ key: 'day', desc: true });
  const [shown, setShown] = createSignal(SHOW);
  const v = () => props.variants[Math.min(pick(), props.variants.length - 1)]!;
  const rows = createMemo(() => sortTrades(v().trades, sort().key, sort().desc));
  const by = (key: SortKey) => setSort((s) => ({ key, desc: s.key === key ? !s.desc : key !== 'symbol' }));
  const time = (ts: number) => new Date(ts).toLocaleTimeString('en-IN', { hour: '2-digit', minute: '2-digit', hour12: false, timeZone: 'Asia/Kolkata' });
  return (
    <div class="el-trades">
      <div class="el-chips" role="radiogroup" aria-label="Variant">
        <For each={props.variants}>
          {(x, i) => (
            <button role="radio" aria-checked={i() === pick()} classList={{ on: i() === pick() }} onClick={() => { setPick(i()); setShown(SHOW); }}>
              {x.label} · {x.trades.length}
            </button>
          )}
        </For>
        <span class="el-dim">Click a trade to draw it on a chart.{v().tradesTotal ? ` The latest ${v().trades.length} of ${v().tradesTotal} are kept; the figures are on all of them.` : ''}</span>
      </div>
      <div class="el-scroll">
        <table class="el-table el-tlist">
          <thead>
            <tr>
              <For each={COLS}>
                {(c) => (
                  <th aria-sort={c.key && sort().key === c.key ? (sort().desc ? 'descending' : 'ascending') : undefined}>
                    <Show when={c.key} fallback={c.label}>
                      {(k) => <button class="el-link" onClick={() => by(k())}>{c.label}{sort().key === k() ? (sort().desc ? ' ↓' : ' ↑') : ''}</button>}
                    </Show>
                  </th>
                )}
              </For>
            </tr>
          </thead>
          <tbody>
            <For each={rows().slice(0, shown())}>
              {(t) => (
                <tr class="pick" onClick={() => drawTrade(props.panel, t)}>
                  <td>{t.day} <span class="el-dim">{time(t.entryTs)}</span></td>
                  <td class="el-left"><b>{t.symbol.replace(/_NS$/, '')}</b>{t.entryNo > 1 ? ' ↻' : ''}</td>
                  <td>{t.entryPrice.toFixed(2)}</td>
                  <td class="el-dim">{t.initialStop.toFixed(2)}</td>
                  <td>{t.qty}</td>
                  <td>{t.exitPrice.toFixed(2)}</td>
                  <td class="el-left">{exitTxt(t)}{t.partial ? ' · ½' : ''}</td>
                  <td class={toneOf(t.r)}>{rTxt(t.r)}</td>
                  <td class={toneOf(t.net)}>{rsTxt(t.net)}</td>
                  <td>{t.rvol.toFixed(1)}</td>
                  <td class="el-dim">{holdTxt(t.holdMin)}</td>
                </tr>
              )}
            </For>
          </tbody>
        </table>
      </div>
      <Show when={rows().length > shown()}>
        <button class="el-btn" onClick={() => setShown(shown() + SHOW)}>Show {Math.min(SHOW, rows().length - shown())} more of {rows().length - shown()}</button>
      </Show>
    </div>
  );
}

/** A trade drawn on a candle chart at its day, as the journal does. */
function drawTrade(panel: EdgeLabPanelState, t: BtTrade) {
  const pic = pictureOfTrade(t, Date.now());
  const market = `index:${t.symbol}`;
  const used = targetChart();
  const charts = Object.values(doc.panels).filter((p): p is ChartPanelState => p.type === 'chart' && !p.tpo);
  const chart = used && !used.tpo ? used : (charts.find((p) => tabsOf(doc.root, p.id)?.active === p.id) ?? charts[0]);
  if (!chart || !pic) {
    if (panel.link) setLinkMarket(panel.link, market);
    else if (chart) setPanelMarket(chart.id, market);
    return;
  }
  const tabs = tabsOf(doc.root, chart.id);
  batch(() => {
    if (tabs && tabs.active !== chart.id) update((d) => activate(d, tabs.id, chart.id));
    setShownPattern(null);
    setShownTrades(pic);
    if (marketOf(chart) !== pic.market) setPanelMarket(chart.id, pic.market);
    setPanelTimeframe(chart.id, pic.timeframe);
    focusPanel(chart.id);
  });
}

// ---------------------------------------------------------------- Today

function TodayTab(props: { panel: EdgeLabPanelState }) {
  /** The pairs that passed in the newest shortlist run, or S1's A+ list. */
  const [which, setWhich] = createSignal<'pairs' | 'aplus'>('pairs');
  const [pairs, setPairs] = createSignal<Loaded<TodayPairs>>({ kind: 'loading' });
  onMount(async () => {
    const got = await edgeApi.todayPairs();
    setPairs((x) => nextLoad(x, got));
  });
  const [variant, setVariant] = createSignal<'a' | 'b' | 'c'>('c');
  const [growth, setGrowth] = createSignal(25);
  const [regime, setRegime] = createSignal(false);
  const [rs, setRs] = createSignal(false);
  const [today, setToday] = createSignal<Loaded<Today>>({ kind: 'loading' });
  const [chosen, setChosen] = createSignal<Set<string>>(new Set());
  const [msg, setMsg] = createSignal<string | null>(null);
  const [asking, setAsking] = createSignal(false);
  // Answers can come back out of order (a growth variant reads every results file and is slower):
  // only the latest request's, and only one for the variant chosen, is drawn.
  let asked = 0;
  createEffect(
    on([variant, growth, regime, rs, which], async () => {
      if (which() !== 'aplus') return;
      const n = ++asked;
      const q = { variant: variant(), growth: growth(), regime: regime(), rs: rs() };
      setToday({ kind: 'loading' });
      setChosen(new Set<string>());
      const got = await edgeApi.today(q);
      if (n !== asked || (got.ok && !todayFor(q, got.value))) return;
      setToday((x) => nextLoad(x, got));
    }),
  );
  const t = () => valueOf(today());
  const toggle = (sym: string) => {
    const s = new Set(chosen());
    if (s.has(sym)) s.delete(sym);
    else s.add(sym);
    setChosen(s);
  };
  const asOf = () => (which() === 'pairs' ? valueOf(pairs())?.asOf : t()?.list.asOf) ?? null;
  const forDay = () => (asOf() ? nextSession(asOf()!) : istDate(Date.now()));
  async function add() {
    const markets = [...chosen()].map((s) => `index:${s}`);
    if (!markets.length) return;
    const date = forDay();
    const plan = await tradeApi.plan(date);
    if (!plan.ok) return setMsg(plan.trouble.text);
    const next = planWithPicks(plan.value.items, markets);
    const saved = await tradeApi.savePlan(date, next);
    const still = next.filter((i) => i.benched && markets.includes(i.market)).length;
    setAsking(false);
    setMsg(saved.ok ? `Added ${markets.length} to the Trade Plan of ${date} in confirm mode: a ticket asks you before anything is bought. Change it there.${still ? ` ${still} ${still === 1 ? 'was' : 'were'} on the bench there and stay${still === 1 ? 's' : ''} so until you bring ${still === 1 ? 'it' : 'them'} back.` : ''}` : saved.trouble.text);
    if (saved.ok) setChosen(new Set<string>());
  }
  const chart = (sym: string) => {
    const market = `index:${sym}`;
    if (props.panel.link) return setLinkMarket(props.panel.link, market);
    const c = targetChart();
    if (c) setPanelMarket(c.id, market);
  };
  return (
    <div class="el-today">
      <div class="el-row">
        <div class="el-seg" role="radiogroup" aria-label="Which list">
          <button role="radio" aria-checked={which() === 'pairs'} classList={{ on: which() === 'pairs' }} data-tip="Today's names of the shortlist × model pairs that passed in the newest shortlist run" onClick={() => { setWhich('pairs'); setChosen(new Set<string>()); }}>Pairs that passed</button>
          <button role="radio" aria-checked={which() === 'aplus'} classList={{ on: which() === 'aplus' }} data-tip="S1's A+ list: stocks passing the growth filters just under tomorrow's trigger" onClick={() => { setWhich('aplus'); setChosen(new Set<string>()); }}>S1 A+ list</button>
        </div>
        <span class="grow" />
        <button class="el-btn primary" disabled={!chosen().size} data-tip="Adds the ticked names to the Trade Plan in confirm mode (a ticket asks before any buy); you confirm first" onClick={() => setAsking(true)}>
          Add {chosen().size || ''} to Trade Plan
        </button>
      </div>
      <Show when={asking()}>
        <div class="el-confirm">
          Add {[...chosen()].map((s) => s.replace(/_NS$/, '')).join(', ')} to the Trade Plan of {forDay()}?
          <button class="el-btn primary" onClick={() => void add()}>Add</button>
          <button class="el-btn" onClick={() => setAsking(false)}>Cancel</button>
        </div>
      </Show>
      <Show when={msg()}>
        <div class="el-note">{msg()}</div>
      </Show>
      <Show when={which() === 'pairs'}>
        <Show when={troubleOfLoad(pairs())}>{(x) => <div class="el-trouble">{x().text}</div>}</Show>
        <Show when={valueOf(pairs())} fallback={<div class="el-empty">{pairs().kind === 'loading' ? 'Reading the newest shortlist run and today’s lists…' : ''}</div>}>
          {(d) => <TodayPairsView data={d()} chosen={chosen()} onToggle={toggle} onChart={chart} />}
        </Show>
      </Show>
      <Show when={which() === 'aplus'}>
      <div class="el-row">
        <div class="el-seg" role="radiogroup" aria-label="Variant">
          <For each={[{ id: 'a' as const, l: 'S1' }, { id: 'b' as const, l: '+ sales' }, { id: 'c' as const, l: '+ sales & profit' }]}>
            {(o) => (
              <button role="radio" aria-checked={variant() === o.id} classList={{ on: variant() === o.id }} onClick={() => setVariant(o.id)}>
                {o.l}
              </button>
            )}
          </For>
        </div>
        <Field label="YoY >" tip="The growth threshold, percent">
          <input class="el-num" inputmode="decimal" value={growth()} onChange={(e) => setGrowth(numIn(e.currentTarget.value, 0, 1000) ?? 25)} />
        </Field>
        <label class="el-check">
          <input type="checkbox" checked={regime()} onChange={(e) => setRegime(e.currentTarget.checked)} /> Market regime
        </label>
        <label class="el-check">
          <input type="checkbox" checked={rs()} onChange={(e) => setRs(e.currentTarget.checked)} /> Relative strength
        </label>
      </div>
      <Show when={troubleOfLoad(today())}>{(x) => <div class="el-trouble">{x().text}</div>}</Show>
      <Show when={t()} fallback={<div class="el-empty">{today().kind === 'loading' ? 'Reading the latest close…' : ''}</div>}>
        {(d) => (
          <>
            <div class="el-dim el-asof">
              For {d().list.asOf ? nextSession(d().list.asOf!) : '–'}, from the close of {d().list.asOf ?? '–'} · {d().list.filters.join(' · ') || 'no filter'} · within {d().list.nearPdhPct}% under the trigger · NIFTY {d().list.niftyAboveSma == null ? '–' : d().list.niftyAboveSma ? 'above' : 'below'} its average · breadth {pctTxt(d().list.breadth, 0)} · {d().list.liquid} of {d().list.stocks} stocks liquid enough
            </div>
            <div class={`el-tested ${d().tested ? (VERDICT_TONE[d().tested!.verdict.kind] ?? '') : ''}`}>
              <Show when={d().tested} fallback="Not tested yet: run this variant on the Run tab to see how it did.">
                {(x) => (
                  <>
                    Tested {x().from} → {x().to}: {x().summary.trades} trades, {rTxt(x().summary.expectancyR)}/trade, win {pctTxt(x().summary.winRate, 0)}, PF {pfTxt(x().summary.profitFactor)}; out of sample {rTxt(x().outSample.expectancyR)} over {x().outSample.trades}. <b>{verdictWord(x().verdict.kind)}</b>
                  </>
                )}
              </Show>
            </div>
            <Show when={d().list.picks.length} fallback={<div class="el-empty">No stock passes the filters within {d().list.nearPdhPct}% of its trigger.</div>}>
              <div class="el-scroll">
                <table class="el-table">
                  <thead>
                    <tr>
                      <th />
                      <th class="el-left">Stock</th>
                      <th class="el-left">Sector</th>
                      <th>Close</th>
                      <th data-tip="Tomorrow's trigger: today's high">Trigger</th>
                      <th data-tip="How far under the trigger the close is">Under</th>
                      <th data-tip="3-month return less NIFTY's, points">RS 3m</th>
                      <th>Sales YoY</th>
                      <th>Profit YoY</th>
                      <th data-tip="Near (0–40) + strength (0–30) + growth (0–30)">Score</th>
                    </tr>
                  </thead>
                  <tbody>
                    <For each={d().list.picks}>
                      {(p) => (
                        <tr classList={{ on: chosen().has(p.symbol) }}>
                          <td>
                            <input type="checkbox" aria-label={`Choose ${p.ticker}`} checked={chosen().has(p.symbol)} onChange={() => toggle(p.symbol)} />
                          </td>
                          <td class="el-left">
                            <button class="el-link" data-tip="Open on the chart" onClick={() => chart(p.symbol)}>
                              <b>{p.ticker}</b>
                            </button>
                          </td>
                          <td class="el-left el-dim">{p.sector ?? '–'}</td>
                          <td>{p.close.toFixed(2)}</td>
                          <td>{p.trigger.toFixed(2)}</td>
                          <td>{pctTxt(p.distPct, 2)}</td>
                          <td class={toneOf(p.rs3m)}>{p.rs3m == null ? '–' : `${p.rs3m > 0 ? '+' : '−'}${Math.abs(p.rs3m).toFixed(1)}`}</td>
                          <td>{pctTxt(p.salesYoy, 0, true)}</td>
                          <td>{pctTxt(p.profitYoy, 0, true)}</td>
                          <td data-tip={`near ${p.near} + strength ${p.strength} + growth ${p.growth}`}>
                            <b>{p.score.toFixed(0)}</b>
                          </td>
                        </tr>
                      )}
                    </For>
                  </tbody>
                </table>
              </div>
            </Show>
          </>
        )}
      </Show>
      </Show>
    </div>
  );
}

// ---------------------------------------------------------------- Coverage

function CoverageTab() {
  const [cov, setCov] = createSignal<Loaded<Coverage>>({ kind: 'loading' });
  const [filter, setFilter] = createSignal('');
  onMount(async () => {
    const got = await edgeApi.coverage();
    setCov((x) => nextLoad(x, got));
  });
  const c = () => valueOf(cov());
  const rows = createMemo(() => {
    const f = filter().trim().toUpperCase();
    return (c()?.rows ?? []).filter((r) => !f || r.ticker.includes(f) || (r.sector ?? '').toUpperCase().includes(f));
  });
  return (
    <div class="el-cov">
      <Show when={troubleOfLoad(cov())}>{(x) => <div class="el-trouble">{x().text}</div>}</Show>
      <Show when={c()} fallback={<div class="el-empty">{cov().kind === 'loading' ? 'Reading every stock’s files…' : ''}</div>}>
        {(x) => (
          <>
            <div class="el-cards">
              <Card label="Daily bars" value={`${x().daily.stocks} stocks`} sub={`${x().daily.from ?? '–'} → ${x().daily.to ?? '–'}`} tip="The bhavcopy store, back-adjusted for splits and bonuses" />
              <Card label="5-min bars" value={`${x().intraday.stocks} stocks`} sub={`${x().intraday.from ?? '–'} → ${x().intraday.to ?? '–'}`} tip="The intraday store (Dhan's history): entries need these" />
              <Card label="Results" value={`${x().financials.stocks} companies`} sub={`quarters ${x().financials.from ?? '–'} → ${x().financials.to ?? '–'}`} tip="screener.in's quarterly pages kept on the server" />
              <Card label="Liquid now" value={String(x().liquid)} sub="20-day traded value ≥ the floor" tip="Stocks passing the default liquidity floor at the latest close" />
              <Card label="NIFTY 50" value={x().nifty.intraday ? 'daily + 5-min' : 'daily only'} sub={`${x().nifty.from ?? '–'} → ${x().nifty.to ?? '–'}`} tip="For the regime filter and the 15:00 review's market check" />
            </div>
            <div class="el-scroll">
              <table class="el-table">
                <thead>
                  <tr>
                    <th class="el-left">Year</th>
                    <th>Daily</th>
                    <th>5-min</th>
                    <th>Results</th>
                  </tr>
                </thead>
                <tbody>
                  <For each={x().years}>
                    {(y) => (
                      <tr>
                        <td class="el-left">{y.year}</td>
                        <td>{y.daily}</td>
                        <td>{y.intraday}</td>
                        <td>{y.financials}</td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
            <ul class="el-dim el-cnotes">
              <For each={x().notes}>{(n) => <li>{n}</li>}</For>
            </ul>
            <div class="el-row">
              <input class="el-in" placeholder="Filter by stock or sector" aria-label="Filter stocks" value={filter()} onInput={(e) => setFilter(e.currentTarget.value)} />
              <span class="el-dim">{rows().length} stocks</span>
            </div>
            <div class="el-scroll">
              <table class="el-table">
                <thead>
                  <tr>
                    <th class="el-left">Stock</th>
                    <th class="el-left">Sector</th>
                    <th>Daily</th>
                    <th>5-min</th>
                    <th>Quarters</th>
                    <th>Value ₹cr</th>
                  </tr>
                </thead>
                <tbody>
                  <For each={rows().slice(0, 400)}>
                    {(r) => (
                      <tr>
                        <td class="el-left"><b>{r.ticker}</b></td>
                        <td class="el-left el-dim">{r.sector ?? '–'}</td>
                        <td>{r.dailyFrom ? `${r.dailyFrom} → ${r.dailyTo}` : '–'}</td>
                        <td>{r.intradayFrom ? `${r.intradayFrom} → ${r.intradayTo}` : '–'}</td>
                        <td>{r.quarters || '–'}</td>
                        <td class={r.liquid ? '' : 'el-dim'}>{r.avgValueCr.toFixed(1)}</td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
          </>
        )}
      </Show>
    </div>
  );
}
