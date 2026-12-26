/**
 * Edge Lab: what the owner's ideas would have made after costs, on this
 * server's history. Run (Buying in parts, My entry and exit, the Winners study
 * and the Momentum portfolio, a button each), Results (each with a view of its own, and the
 * Screener's quality score checked), Tracking (the owner's setup followed on
 * days to come, panels/Tracking) and Coverage (what data there is). See
 * lib/edgelab; what was tried and taken out: docs/edgelab/what-was-tried.md.
 */
import { batch, createEffect, createMemo, createSignal, For, type JSX, on, onCleanup, onMount, Show, Suspense } from 'solid-js';
import { type Coverage, edgeApi, MODE_WORD, type Mode, type MomentumConfig, numIn, pctTxt, progressFrac, progressTxt, type RunFile, type RunMeta, type RunResult, type Setups } from '../lib/edgelab';
import { lazy } from '../lib/lazy';
import { type Loaded, nextLoad, troubleOfLoad, valueOf } from '../lib/trade';
import { everyVisible } from '../lib/visible-poll';
import type { EdgeLabPanelState } from '../workspace/model';
import { patchPanel } from '../workspace/store';
import { MomentumForm, MomentumResults } from './edgelab-momentum';
import './edgelab.css';

/** The setup-quality check (panels/QualityFilter): its own chunk, loaded when its view is opened. */
const QualityFilter = lazy(() => import('./QualityFilter'));
/** Each study's results and their file: a chunk of their own, loaded with the first looked at. */
const Parts = lazy(() => import('./Parts'));
const EntryPlan = lazy(() => import('./MyEntry'));
const Winners = lazy(() => import('./Winners'));
/** Paper tracking, loaded when its tab is opened. */
const Tracking = lazy(() => import('./Tracking'));

type Tab = EdgeLabPanelState['tab'];

const TABS: { id: Tab; label: string; tip: string }[] = [
  { id: 'run', label: 'Run', tip: 'Start a new test or open a past run' },
  { id: 'results', label: 'Results', tip: 'See what a test found, in words and tables' },
  { id: 'tracking', label: 'Tracking', tip: 'Track your setup on paper from a day you choose, as a fair test on new data' },
  { id: 'coverage', label: 'Coverage', tip: 'See how much data the server has for testing' },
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
        <Show when={tab() === 'results' && !qview() && (valueOf(runs())?.length ?? 0) > 0}>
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
              <button role="tab" aria-selected={!qview()} classList={{ on: !qview() }} data-tip="See the results of each run" onClick={() => setQview(false)}>
                Tests
              </button>
              <button role="tab" aria-selected={qview()} classList={{ on: qview() }} data-tip="Check whether the Screener's setup-quality score picks better setups. It is tested on years it never trained on, using Edge Lab's costs." onClick={() => setQview(true)}>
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
              {(r) => <Results file={file()!} result={r()} panel={props.panel} />}
            </Show>
          </Show>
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

/** Each test's own view. */
function Results(props: { file: RunFile; result: RunResult; panel: EdgeLabPanelState }) {
  return (
    <Suspense fallback={<div class="el-empty">Reading the results…</div>}>
      <Show when={props.result.parts}>{(p) => <Parts p={p()} />}</Show>
      <Show when={props.result.entryPlan}>{(p) => <EntryPlan p={p()} />}</Show>
      <Show when={props.result.winners}>{(w) => <Winners r={w()} runId={props.file.id} panel={props.panel} />}</Show>
      <Show when={props.result.momentum}>{(m) => <MomentumResults file={props.file} result={props.result} momentum={m()} />}</Show>
    </Suspense>
  );
}

function runLabel(r: RunMeta): string {
  const when = new Date(r.createdAt).toLocaleString('en-IN', { day: '2-digit', month: 'short', hour: '2-digit', minute: '2-digit', hour12: false, timeZone: 'Asia/Kolkata' });
  return `${when} · ${MODE_WORD[r.mode] ?? r.mode}${r.status === 'done' ? '' : ` · ${r.status}`}`;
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

/** A study with nothing to choose: what it is, its button, and its last result. */
function Study(props: { mode: Mode; title: string; go: string; children: string; runs: RunMeta[]; running: boolean; off: boolean; starting: boolean; onStart: () => void; onOpen: (id: string) => void }) {
  return (
    <section class="el-box sp-run" data-mode={props.mode}>
      <h3>{props.title}</h3>
      <p class="sp-note">{props.children}</p>
      <Show when={!props.running}>
        <div class="el-row">
          <button class="el-btn primary sp-go" disabled={props.off} onClick={() => props.onStart()}>
            {props.starting ? 'Starting…' : props.go}
          </button>
          <Last mode={props.mode} runs={props.runs} onOpen={props.onOpen} />
        </div>
      </Show>
    </section>
  );
}
function Last(props: { mode: Mode; runs: RunMeta[]; onOpen: (id: string) => void }) {
  return (
    <Show when={props.runs.find((r) => r.mode === props.mode && r.status === 'done')}>
      {(r) => (
        <button class="el-btn" data-tip="The most recent run that finished" onClick={() => props.onOpen(r().id)}>
          See the last result
        </button>
      )}
    </Show>
  );
}

function RunTab(props: { setups: Setups | null; runs: RunMeta[]; current: RunFile | null; running: boolean; starting: boolean; onStart: (cfg: Record<string, unknown>) => void; onCancel: () => void; onOpen: (id: string) => void; onDelete: (id: string) => void }) {
  const [from, setFrom] = createSignal('');
  const [to, setTo] = createSignal('');
  const [capital, setCapital] = createSignal('');
  const [problem, setProblem] = createSignal<string | null>(null);
  /** The run whose × was clicked once: a second click deletes it. */
  const [armed, setArmed] = createSignal<string | null>(null);
  const [mom, setMom] = createSignal<MomentumConfig | null>(null);
  const momentum = (): MomentumConfig => mom() ?? props.setups?.defaults.momentum ?? { scores: ['twelveOne', 'volAdjusted'], months: 1, universe: 300, topN: 25, buffer: 1.5, regime: true, slippagePct: 0.1, rfPct: 6 };
  const off = () => !props.setups || props.starting;

  function portfolio() {
    if (!momentum().scores.length) return setProblem('Pick at least one score');
    const money = capital().trim() ? numIn(capital(), 10_000, 1e12) : undefined;
    if (money === null) return setProblem('Capital must be a number from 10,000');
    if (from() && to() && from() > to()) return setProblem('From must be on or before To');
    setProblem(null);
    props.onStart({ mode: 'momentum', momentum: momentum(), ...(from() ? { from: from() } : {}), ...(to() ? { to: to() } : {}), ...(money ? { settings: { capital: money } } : {}) });
  }
  const study = (mode: Mode) => ({ mode, runs: props.runs, running: props.running, off: off(), starting: props.starting, onStart: () => props.onStart({ mode }), onOpen: props.onOpen });

  return (
    <div class="el-run">
      <Show when={props.running && props.current}>
        {(f) => (
          <section class="el-box">
            <h3>{MODE_WORD[f().mode] ?? ''} is running</h3>
            <ProgressBar p={f().progress} />
            <div class="el-row">
              <button class="el-btn" onClick={() => props.onCancel()}>Cancel run</button>
            </div>
          </section>
        )}
      </Show>
      <Show when={!props.running && props.current?.status === 'failed'}>
        <div class="el-warn">The last one stopped: {props.current?.error ?? 'unknown error'}</div>
      </Show>
      <Study {...study('parts')} title="Buying in parts · a larger position behind one 7% stop" go="Test buying in parts">
        Your setup bought in parts: 40% at the next open, 30% once 5% up, 30% once 10% up, with one stop 7% under the average of all, then a trailing stop 20% under the high. Against one buy with a 15% stop, one with 7%, and seven variations. The question is whether the parts make more for what they risk, or are only a larger bet.
      </Study>
      <Study {...study('entryPlan')} title="My entry and exit · your setups with your exits, every signal on every stock" go="Test my entry and exit">
        Strong stocks in an uptrend, bought when they come back near the 20-day average in a tight range, a flag, a base or a VCP: at the next open, or over the setup's high. Sold by your plan, or a wider trailing stop. The question is whether waiting for the setup beats a random day of the same stocks. Tracking works out from its result how long it needs.
      </Study>
      <Study {...study('winners')} title="Winners study · what the stocks that rose far had in common" go="Run the winners study">
        Every stock that set up in a new rise over its 30-week average, followed to the end of it. What did those that rose 50% or more have at the setup that the failures did not: growth, price, volume, pocket pivots, the market? Then their journey to the top, and each stock’s own story to look at. A study to learn from, not a rule to trade.
      </Study>
      <section class="el-box sp-run" data-mode="momentum">
        <h3>Momentum portfolio · the strongest stocks, rebalanced monthly, against NIFTY bought and held</h3>
        <MomentumForm value={momentum()} onChange={setMom} />
        <div class="el-grid">
          <Field label="From" tip="Leave blank to start from the first available day">
            <input type="date" class="el-in" value={from()} onChange={(e) => setFrom(e.currentTarget.value)} />
          </Field>
          <Field label="To" tip="Leave blank to end on the last day of data">
            <input type="date" class="el-in" value={to()} onChange={(e) => setTo(e.currentTarget.value)} />
          </Field>
          <Field label="Capital ₹" tip="Leave blank to use the Trade Plan's figure">
            <input class="el-in" inputmode="decimal" placeholder={String(props.setups?.defaults.settings.capital ?? '')} value={capital()} onInput={(e) => setCapital(e.currentTarget.value)} />
          </Field>
        </div>
        <Show when={problem()}>
          <div class="el-warn">{problem()}</div>
        </Show>
        <Show when={!props.running}>
          <div class="el-row">
            <button class="el-btn primary sp-go" disabled={off()} onClick={portfolio}>
              {props.starting ? 'Starting…' : 'Run the portfolio'}
            </button>
            <Last mode="momentum" runs={props.runs} onOpen={props.onOpen} />
          </div>
        </Show>
      </section>
      <section class="el-box">
        <h3>Runs</h3>
        <Show when={props.runs.length} fallback={<div class="el-dim">None yet.</div>}>
          <div class="el-scroll">
          <table class="el-table">
            <thead>
              <tr>
                <th>Started</th>
                <th>Period</th>
                <th>What was tested</th>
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
                      <For each={r.variants} fallback={r.mode === 'winners' ? MODE_WORD.winners : ''}>{(v) => <span class="el-vchip" data-tip={v.label}>{`${v.id} ${pctTxt(v.aYear, 1, true)} a year`}</span>}</For>
                    </td>
                    <td class={r.status === 'failed' ? 'neg' : 'el-dim'} data-tip={r.error ?? ''}>{r.status}</td>
                    <td>
                      <Show when={r.status !== 'running'}>
                        <button
                          class="el-x"
                          classList={{ armed: armed() === r.id }}
                          aria-label={armed() === r.id ? 'Click again to delete this run' : 'Delete this run'}
                          data-tip={armed() === r.id ? 'Click again to delete this run for good' : 'Delete this run'}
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
              <Card label="Daily bars" value={`${x().daily.stocks} stocks`} sub={`${x().daily.from ?? '–'} → ${x().daily.to ?? '–'}`} tip="Daily prices from NSE's bhavcopy files, adjusted for splits and bonuses" />
              <Card label="5-min bars" value={`${x().intraday.stocks} stocks`} sub={`${x().intraday.from ?? '–'} → ${x().intraday.to ?? '–'}`} tip="Intraday prices from Dhan. The volatility forecasts use these." />
              <Card label="Results" value={`${x().financials.stocks} companies`} sub={`quarters ${x().financials.from ?? '–'} → ${x().financials.to ?? '–'}`} tip="Quarterly results from screener.in, saved on the server" />
              <Card label="Liquid now" value={String(x().liquid)} sub="20-day traded value ≥ the floor" tip="Stocks that pass the default liquidity filter at the latest close" />
              <Card label="NIFTY 50" value={x().nifty.intraday ? 'daily + 5-min' : 'daily only'} sub={`${x().nifty.from ?? '–'} → ${x().nifty.to ?? '–'}`} tip="The benchmark that tests are compared with" />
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
