/**
 * Edge Lab's shortlist and momentum modes: their Run forms, the matrix of
 * screens × entry models with the multiple-testing banner, the momentum
 * portfolios against NIFTY, and the Today list of the pairs that passed.
 * Loaded with the panel's chunk (panels/EdgeLabPanel). See lib/edgelab and
 * docs/edgelab/design.md.
 */
import { createMemo, createSignal, For, type JSX, Show } from 'solid-js';
import {
  cellGrid,
  cellShade,
  cellTip,
  columnsOf,
  type DipEntry,
  type DipStop,
  type DipTrigger,
  expectedFalse,
  type ExitVariant,
  exitId,
  groupScreens,
  linePaths,
  type Matrix,
  matrixGroups,
  MOMENTUM_ROWS,
  type MomentumConfig,
  type MomentumResult,
  type MomentumScore,
  type ModelSpec,
  NO_STRESS,
  numIn,
  pairCount,
  pctTxt,
  pfTxt,
  rsTxt,
  rTxt,
  type ScreenInfo,
  type Setups,
  SLIP_MULTS,
  type StrengthGap,
  type StrengthReport,
  type StrengthSide,
  STRENGTH_WORD,
  type Stress,
  stressLabel,
  type TodayPairs,
  toneOf,
  VERDICT_TONE,
} from '../lib/edgelab';

const verdictWord = (k: string): string => ({ edge: 'Edge', noEdge: 'No edge', decays: 'Fades out of sample', inconclusive: 'Inconclusive', insufficient: 'Too few trades' } as Record<string, string>)[k] ?? k;

function Num(props: { label: string; tip: string; value: number; lo: number; hi: number; step?: string; onChange: (v: number) => void }) {
  return (
    <label class="el-field" data-tip={props.tip}>
      <span>{props.label}</span>
      <input class="el-num" inputmode="decimal" value={props.value} onChange={(e) => {
        const v = numIn(e.currentTarget.value, props.lo, props.hi);
        if (v === null) e.currentTarget.value = String(props.value);
        else props.onChange(v);
      }} />
    </label>
  );
}

// ---------------------------------------------------------------- the shortlist form

export interface ShortlistChoice {
  screens: string[];
  models: ModelSpec[];
  /** Which preset models are on (by id). */
  on: Record<string, boolean>;
  minTrades: number;
  /** The run's stress test of every column's fills. */
  stress: Stress;
  /** Also test the strongest (and weakest) this many names of each day's list; null: whole lists only. */
  strongest: number | null;
}

/** The form's start: the long-bias screens, every preset model but the stress tests (offered, off). */
export const shortlistDefaults = (s: Setups | null): ShortlistChoice => {
  const models = structuredClone(s?.models ?? []);
  return { screens: (s?.screens ?? []).filter((x) => x.default && !x.untestable).map((x) => x.id), models, on: Object.fromEntries(models.map((m) => [m.id, !stressLabel(m.stress)])), minTrades: 50, stress: { ...NO_STRESS }, strongest: null };
};

/** What the form sends: the screens, the models switched on, the judging figures. */
export const shortlistBody = (c: ShortlistChoice) => ({ screens: c.screens, models: c.models.filter((m) => c.on[m.id]), minTrades: c.minTrades, familyAlpha: 0.05, ...(c.strongest === null ? {} : { strongest: c.strongest }) });

export function ShortlistForm(props: { setups: Setups | null; choice: ShortlistChoice; onChange: (c: ShortlistChoice) => void }) {
  const c = () => props.choice;
  const set = (patch: Partial<ShortlistChoice>) => props.onChange({ ...c(), ...patch });
  const groups = createMemo(() => groupScreens(props.setups?.screens ?? []));
  const toggleScreen = (id: string, on: boolean) => set({ screens: on ? [...c().screens, id] : c().screens.filter((x) => x !== id) });
  const setModel = (id: string, f: (m: ModelSpec) => ModelSpec) => set({ models: c().models.map((m) => (m.id === id ? f(structuredClone(m)) : m)) });
  const allExits = () => props.setups?.exits ?? [];
  const chosen = () => c().models.filter((m) => c().on[m.id]);
  const pairs = () => pairCount(c().screens.length, chosen(), c().strongest !== null);
  return (
    <>
      <section class="el-box">
        <h3>Shortlists · each screen's list every day, as it stood at the previous close</h3>
        <div class="el-row">
          <button class="el-btn" data-tip="The long-bias screens that can be tested" onClick={() => set({ screens: (props.setups?.screens ?? []).filter((s) => s.default && !s.untestable).map((s) => s.id) })}>Long-bias</button>
          <button class="el-btn" onClick={() => set({ screens: (props.setups?.screens ?? []).filter((s) => !s.untestable).map((s) => s.id) })}>All</button>
          <button class="el-btn" onClick={() => set({ screens: [] })}>None</button>
          <span class="el-dim">{c().screens.length} screens</span>
        </div>
        <div class="el-groups">
          <For each={groups()}>
            {(g) => (
              <fieldset class="el-group">
                <legend>{g.group}</legend>
                <For each={g.screens}>{(s) => <ScreenCheck s={s} on={c().screens.includes(s.id)} onToggle={(on) => toggleScreen(s.id, on)} />}</For>
              </fieldset>
            )}
          </For>
        </div>
      </section>
      <section class="el-box">
        <h3>Entry models · each a column, run on every list</h3>
        <For each={c().models}>
          {(m) => (
            <div class="el-model">
              <label class="el-check" data-tip={props.setups?.modelHelp?.[m.model.kind] ?? ''}>
                <input type="checkbox" checked={!!c().on[m.id]} onChange={(e) => set({ on: { ...c().on, [m.id]: e.currentTarget.checked } })} /> <b>{m.label}</b>
              </label>
              <span class="el-dim el-desc">{props.setups?.modelHelp?.[m.model.kind] ?? ''}</span>
              <Show when={c().on[m.id]}>
                <ModelFields m={m} exits={allExits()} onChange={(f) => setModel(m.id, f)} />
              </Show>
            </div>
          )}
        </For>
        <div class="el-row">
          <Num label="Judge from" tip="A pair needs this many trades before it is judged at all" value={c().minTrades} lo={10} hi={10000} onChange={(v) => set({ minTrades: Math.round(v) })} />
          <span class="el-dim">trades</span>
        </div>
        <div class="el-row">
          <span class="el-dim" data-tip="A stress test of every column's fills. The stress-test presets above set their own; a column runs with the stricter of the two">Stress, every column:</span>
          <StressFields value={c().stress} onChange={(stress) => set({ stress })} />
        </div>
        <div class="el-row">
          <label class="el-check" data-tip="Tests the Trade Plan's Keep strongest, by the same score: each screen's list also runs as its strongest names and as its weakest, ranked at the close before. If strength matters the strongest do best and the weakest worst; to be worth using, the strongest must also beat the whole list">
            <input type="checkbox" checked={c().strongest !== null} onChange={(e) => set({ strongest: e.currentTarget.checked ? 30 : null })} /> Also test the strongest and weakest
          </label>
          <Show when={c().strongest !== null}>
            <Num label="Names kept" tip="How many names are kept from each end of the day's list, 1 to 200. Only days with a longer list than this are compared" value={c().strongest!} lo={1} hi={200} onChange={(v) => set({ strongest: Math.round(v) })} />
            <span class="el-dim">from each end of a day's list. One or two screens and one exit give the clearest answer.</span>
          </Show>
        </div>
        <div class={`el-mt ${pairs() > 600 ? 'neg' : ''}`}>
          {pairs()} pairs ({c().screens.length} screens{c().strongest !== null ? ' × 3 lists' : ''} × {columnsOf(chosen()).length} columns). Tested together, about {expectedFalse(pairs()).toFixed(0)} would look like an edge by luck at the usual 90% interval: verdicts are corrected for that (Holm), and an edge must also hold out of sample.
          <Show when={pairs() > 600}> At most 600 in one run.</Show>
        </div>
      </section>
    </>
  );
}

function ScreenCheck(props: { s: ScreenInfo; on: boolean; onToggle: (on: boolean) => void }) {
  return (
    <label class="el-check el-scr" classList={{ off: !!props.s.untestable }} data-tip={props.s.untestable ? `Cannot be tested: ${props.s.untestable}` : props.s.about}>
      <input type="checkbox" disabled={!!props.s.untestable} checked={props.on} onChange={(e) => props.onToggle(e.currentTarget.checked)} />
      {props.s.name}
      <Show when={props.s.bearish}><span class="el-tag">bearish</span></Show>
    </label>
  );
}

function ModelFields(props: { m: ModelSpec; exits: { exit: ExitVariant; id: string; label: string; help: string }[]; onChange: (f: (m: ModelSpec) => ModelSpec) => void }) {
  const model = () => props.m.model;
  const hasExit = (id: string) => props.m.exits.some((e) => exitId(e) === id || (id.startsWith('wide') && e.kind === 'wideTrail'));
  const toggleExit = (x: ExitVariant, on: boolean) => props.onChange((m) => ({ ...m, exits: on ? [...m.exits, x] : m.exits.filter((e) => e.kind !== x.kind) }));
  const wide = () => props.m.exits.find((e): e is { kind: 'wideTrail'; atrMult: number } => e.kind === 'wideTrail');
  return (
    <div class="el-mfields">
      <Show when={model().kind !== 'dip'}>
        <div class="el-row">
          <span class="el-dim">Exits:</span>
          <For each={props.exits}>
            {(x) => (
              <label class="el-check" data-tip={x.help}>
                <input type="checkbox" checked={hasExit(x.id)} onChange={(e) => toggleExit(x.exit, e.currentTarget.checked)} /> {x.exit.kind === 'wideTrail' ? 'wide trail' : x.label}
              </label>
            )}
          </For>
          <Show when={wide()}>
            {(w) => <Num label="× ATR" tip="The wide trail's distance: EMA − this many 5-min ATRs" value={w().atrMult} lo={0.2} hi={10} onChange={(v) => props.onChange((m) => ({ ...m, exits: m.exits.map((e) => (e.kind === 'wideTrail' ? { kind: 'wideTrail', atrMult: v } : e)) }))} />}
          </Show>
        </div>
        <div class="el-row">
          <span class="el-dim">Stress:</span>
          <StressFields value={props.m.stress ?? NO_STRESS} onChange={(stress) => props.onChange((m) => ({ ...m, stress }))} />
        </div>
      </Show>
      <Show when={model().kind === 'orb' && model()}>
        {(o) => {
          const orb = o() as Extract<ModelSpec['model'], { kind: 'orb' }>;
          const put = (patch: Partial<typeof orb>) => props.onChange((m) => ({ ...m, model: { ...(m.model as typeof orb), ...patch } }));
          return (
            <div class="el-row">
              <label class="el-field" data-tip="The opening range: the first 5, 15 or 30 minutes">
                <span>Range</span>
                <select class="el-sel" value={orb.minutes} onChange={(e) => put({ minutes: Number(e.currentTarget.value) })}>
                  <For each={[5, 15, 30]}>{(v) => <option value={v}>{v} min</option>}</For>
                </select>
              </label>
              <Num label="In play: top" tip="Of the list's names, this many with the highest opening-range volume over its 14-session average (above 1×)" value={orb.topK} lo={1} hi={200} onChange={(v) => put({ topK: Math.round(v) })} />
              <label class="el-check" data-tip="Only when the opening range closed above its open (the paper trades the first candle's direction)">
                <input type="checkbox" checked={orb.requireUp} onChange={(e) => put({ requireUp: e.currentTarget.checked })} /> range up
              </label>
              <label class="el-field" data-tip="Where the stop goes: the opening range's low, or a fraction of the daily ATR under the fill (the paper: 10%)">
                <span>Stop</span>
                <select class="el-sel" value={orb.stop.kind} onChange={(e) => put({ stop: e.currentTarget.value === 'orLow' ? { kind: 'orLow' } : { kind: 'atrFrac', frac: 0.1 } })}>
                  <option value="atrFrac">ATR fraction</option>
                  <option value="orLow">range's low</option>
                </select>
              </label>
              <Show when={orb.stop.kind === 'atrFrac' && orb.stop}>
                {(st) => <Num label="× ATR" tip="The fraction of daily ATR(14) under the fill" value={(st() as { frac: number }).frac} lo={0.01} hi={3} onChange={(v) => put({ stop: { kind: 'atrFrac', frac: v } })} />}
              </Show>
            </div>
          );
        }}
      </Show>
      <Show when={model().kind === 'dip' && model()}>
        {(d0) => {
          const dip = d0() as Extract<ModelSpec['model'], { kind: 'dip' }>;
          const put = (patch: Partial<typeof dip>) => props.onChange((m) => ({ ...m, model: { ...(m.model as typeof dip), ...patch } }));
          const trig = (v: string, n: number): DipTrigger => (v === 'rsi2' ? { kind: 'rsi2', below: n } : { kind: 'downDays', n: Math.round(n) });
          const entry = (v: string, n: number): DipEntry => (v === 'open' ? { kind: 'open' } : { kind: 'limitBelow', pct: n });
          const stop = (v: string, n: number): DipStop => (v === 'pullbackLow' ? { kind: 'pullbackLow' } : { kind: 'atr', mult: n });
          return (
            <div class="el-row">
              <label class="el-field" data-tip="What makes a dip: RSI(2) under a level, or lower closes in a row (above the 50-day either way)">
                <span>Dip</span>
                <select class="el-sel" value={dip.trigger.kind} onChange={(e) => put({ trigger: trig(e.currentTarget.value, e.currentTarget.value === 'rsi2' ? 10 : 3) })}>
                  <option value="rsi2">RSI(2) under</option>
                  <option value="downDays">down closes</option>
                </select>
                <input class="el-num" inputmode="decimal" value={dip.trigger.kind === 'rsi2' ? dip.trigger.below : dip.trigger.n} onChange={(e) => {
                  const v = numIn(e.currentTarget.value, 1, 50);
                  if (v !== null) put({ trigger: trig(dip.trigger.kind, v) });
                }} />
              </label>
              <label class="el-field" data-tip="The next session: at the open, or a limit under the signal's close">
                <span>Buy</span>
                <select class="el-sel" value={dip.entry.kind} onChange={(e) => put({ entry: entry(e.currentTarget.value, 1) })}>
                  <option value="open">at the open</option>
                  <option value="limitBelow">limit % under</option>
                </select>
                <Show when={dip.entry.kind === 'limitBelow'}>
                  <input class="el-num" inputmode="decimal" value={(dip.entry as { pct: number }).pct} onChange={(e) => {
                    const v = numIn(e.currentTarget.value, 0, 10);
                    if (v !== null) put({ entry: entry('limitBelow', v) });
                  }} />
                </Show>
              </label>
              <label class="el-field" data-tip="Under the pullback's low (last three sessions), or ATRs under the entry">
                <span>Stop</span>
                <select class="el-sel" value={dip.stop.kind} onChange={(e) => put({ stop: stop(e.currentTarget.value, 2) })}>
                  <option value="atr">× ATR</option>
                  <option value="pullbackLow">pullback's low</option>
                </select>
                <Show when={dip.stop.kind === 'atr'}>
                  <input class="el-num" inputmode="decimal" value={(dip.stop as { mult: number }).mult} onChange={(e) => {
                    const v = numIn(e.currentTarget.value, 0.2, 10);
                    if (v !== null) put({ stop: stop('atr', v) });
                  }} />
                </Show>
              </label>
              <Num label="Out over" tip="Sold at the next open after a close above this many days' average" value={dip.exitMa} lo={2} hi={50} onChange={(v) => put({ exitMa: Math.round(v) })} />
              <Num label="or after" tip="Sold at the next open after this many sessions held" value={dip.maxDays} lo={1} hi={60} onChange={(v) => put({ maxDays: Math.round(v) })} />
              <label class="el-check" data-tip="Bought on margin (MTF), interest charged a night; off: cash (CNC)">
                <input type="checkbox" checked={dip.mtf} onChange={(e) => put({ mtf: e.currentTarget.checked })} /> MTF
              </label>
            </div>
          );
        }}
      </Show>
    </div>
  );
}

const FILL_TIP = {
  default: "A 5-min bar's path follows its colour: up bars open, low, high, close; down bars open, high, low, close. On an up-closing entry bar the low is taken to come before the entry, so it cannot stop the trade out",
  stopFirst: "Pessimistic: every bar open, (the buy-stop's trigger), low, high, close. A stop inside a bar's range goes before any target, and the entry bar's low after the entry: a 5-min bar cannot say which came first",
};

/** The fill rule and the slippage multiple of a stress test. */
function StressFields(props: { value: Stress; onChange: (s: Stress) => void }) {
  return (
    <>
      <label class="el-field" data-tip={FILL_TIP[props.value.fill]}>
        <span>Fills</span>
        <select class="el-sel" value={props.value.fill} onChange={(e) => props.onChange({ ...props.value, fill: e.currentTarget.value === 'stopFirst' ? 'stopFirst' : 'default' })}>
          <option value="default">Default</option>
          <option value="stopFirst">Stop first</option>
        </select>
      </label>
      <label class="el-field" data-tip="The run's slippage times this, on every fill that slips (entries, stops, partials, exits)">
        <span>Slippage</span>
        <select class="el-sel" value={props.value.slippageMult} onChange={(e) => props.onChange({ ...props.value, slippageMult: Number(e.currentTarget.value) })}>
          <For each={SLIP_MULTS}>{(x) => <option value={x}>×{x}</option>}</For>
        </select>
      </label>
    </>
  );
}

// ---------------------------------------------------------------- the momentum form

export function MomentumForm(props: { value: MomentumConfig; onChange: (m: MomentumConfig) => void }) {
  const m = () => props.value;
  const set = (patch: Partial<MomentumConfig>) => props.onChange({ ...m(), ...patch });
  const score = (s: MomentumScore, on: boolean) => set({ scores: on ? [...new Set([...m().scores, s])] : m().scores.filter((x) => x !== s) });
  return (
    <section class="el-box">
      <h3>Momentum portfolio · the strongest stocks, rebalanced monthly, against NIFTY bought and held</h3>
      <div class="el-row">
        <label class="el-check" data-tip="The return from 12 months back to 1 month back (Jegadeesh & Titman): the latest month is skipped">
          <input type="checkbox" checked={m().scores.includes('twelveOne')} onChange={(e) => score('twelveOne', e.currentTarget.checked)} /> 12-1 month return
        </label>
        <label class="el-check" data-tip="The 6- and 12-month returns over the year's volatility, z-scored and averaged (NSE's Nifty200 Momentum 30 way)">
          <input type="checkbox" checked={m().scores.includes('volAdjusted')} onChange={(e) => score('volAdjusted', e.currentTarget.checked)} /> Volatility-adjusted 6 & 12 months
        </label>
        <label class="el-check" data-tip="Also run each score with NIFTY's 200-day average as a switch: under it at a rebalance, everything goes to cash">
          <input type="checkbox" checked={m().regime} onChange={(e) => set({ regime: e.currentTarget.checked })} /> and with the regime filter
        </label>
      </div>
      <div class="el-row">
        <Num label="Every" tip="Rebalance every this many months, on the month's last session; traded at the next open" value={m().months} lo={1} hi={12} onChange={(v) => set({ months: Math.round(v) })} />
        <span class="el-dim">months</span>
        <Num label="Universe" tip="The most traded stocks over 6 months at each rebalance, point in time" value={m().universe} lo={20} hi={3000} onChange={(v) => set({ universe: Math.round(v) })} />
        <Num label="Hold" tip="This many, equal weight when bought" value={m().topN} lo={5} hi={100} onChange={(v) => set({ topN: Math.round(v) })} />
        <Num label="Keep within ×" tip="A holding stays while it ranks within this multiple of the top: fewer trades" value={m().buffer} lo={1} hi={3} onChange={(v) => set({ buffer: v })} />
        <Num label="Slippage %" tip="A side, on every order" value={m().slippagePct} lo={0} hi={2} onChange={(v) => set({ slippagePct: v })} />
        <Num label="Risk-free %" tip="For Sharpe and Sortino, a year" value={m().rfPct} lo={0} hi={20} onChange={(v) => set({ rfPct: v })} />
      </div>
      <div class="el-warn">Survivorship: companies delisted before the store began are missing, and they are mostly past losers, so the history leans optimistic. Dividends are in neither side.</div>
    </section>
  );
}

// ---------------------------------------------------------------- the strongest of each list

const SIDES: { key: 'strongest' | 'whole' | 'weakest'; label: (n: number) => string }[] = [
  { key: 'strongest', label: (n) => `Strongest ${n}` },
  { key: 'whole', label: () => 'Whole list' },
  { key: 'weakest', label: (n) => `Weakest ${n}` },
];

/** Whether keeping the strongest helped: the one line, then each screen × entry traded the three ways. */
export function StrengthView(props: { s: StrengthReport; m: Matrix; onPick: (pair: string) => void }) {
  const tone = (kind: string) => VERDICT_TONE[kind] ?? '';
  const cell = (row: number, col: number) => props.m.cells.find((c) => c.row === row && c.col === col)?.pair;
  const gap = (g: StrengthGap) => `${rTxt(g.diffR)}${g.ci90 ? ` (90% ${rTxt(g.ci90[0])}…${rTxt(g.ci90[1])})` : ''}${g.oosDiffR == null ? '' : `, latest part ${rTxt(g.oosDiffR)}`}`;
  const figures = (x: StrengthSide) => (
    <>
      <td>{x.trades}</td>
      <td class={toneOf(x.expectancyR)}>{rTxt(x.expectancyR)}</td>
      <td>{pctTxt(x.winRate, 0)}</td>
      <td>{x.trades ? pfTxt(x.profitFactor) : '–'}</td>
      <td class={toneOf(x.net)}>{rsTxt(x.net)}</td>
      <td class={x.maxDdR > 0 ? 'neg' : ''}>{`${rTxt(-x.maxDdR, 1)} · ${pctTxt(-x.maxDdPct)}`}</td>
    </>
  );
  return (
    <div class="el-strength">
      <div class={`el-verdict ${tone(props.s.verdict.kind)}`}>
        <b>{STRENGTH_WORD[props.s.verdict.kind] ?? props.s.verdict.kind}</b> {props.s.verdict.text}
      </div>
      <Show when={props.s.pairs.some((p) => p.days > 0)}>
        <div class="el-scroll">
          <table class="el-table">
            <thead>
              <tr>
                <th class="el-left" data-tip={`Only the days whose list had more than ${props.s.keep} ranked names: on the rest the three are the same trades`}>Keep the strongest {props.s.keep}?</th>
                <th>Trades</th>
                <th data-tip="Mean net R a trade, after every cost">Expectancy</th>
                <th>Win</th>
                <th data-tip="Net wins ÷ net losses">PF</th>
                <th data-tip="Net ₹ in all, after every cost: fewer trades can earn less even when each is better">Net</th>
                <th data-tip="The deepest fall of realised P&L from a peak, in R and percent">Drawdown</th>
              </tr>
            </thead>
            <tbody>
              <For each={props.s.pairs.filter((p) => p.days > 0)}>
                {(p) => (
                  <>
                    <tr class="el-mxg">
                      <td colSpan={7} data-tip={p.verdict.text}>
                        {props.m.rows[p.row]?.name} × {props.m.cols[p.col]?.label} · {p.days} of {p.listDays} days · <b class={tone(p.verdict.kind)}>{STRENGTH_WORD[p.verdict.kind] ?? p.verdict.kind}</b>
                        <Show when={p.strongest.trades && p.weakest.trades}>
                          {' '}
                          · the strongest against the whole list {gap(p.vsWhole)} · against the weakest {gap(p.vsWeakest)}
                        </Show>
                      </td>
                    </tr>
                    <For each={SIDES}>
                      {(side, i) => {
                        // The matrix has a screen's three rows together: whole, strongest, weakest.
                        const pair = () => cell(p.row + [1, 0, 2][i()]!, p.col);
                        return (
                          <tr>
                            <td class="el-left">
                              <Show when={pair()} fallback={side.label(props.s.keep)}>
                                {(id) => (
                                  <button class="el-link" data-tip="Every day of this one, in full, under the matrix" onClick={() => props.onPick(id())}>
                                    {side.label(props.s.keep)}
                                  </button>
                                )}
                              </Show>
                            </td>
                            {figures(p[side.key])}
                          </tr>
                        );
                      }}
                    </For>
                  </>
                )}
              </For>
            </tbody>
          </table>
        </div>
      </Show>
    </div>
  );
}

// ---------------------------------------------------------------- the matrix

export function MatrixView(props: { m: Matrix; picked: string | null; onPick: (pair: string) => void }) {
  const grid = createMemo(() => cellGrid(props.m));
  const groups = createMemo(() => matrixGroups(props.m));
  const [onlyJudged, setOnlyJudged] = createSignal(false);
  return (
    <div class="el-matrix">
      <div class="el-mt" role="note">
        <b>{props.m.pairs} pairs tested</b> ({props.m.judged} with at least {props.m.minTrades} trades): about {props.m.expectedFalse.toFixed(1)} would look like an edge by luck at the usual 90% interval. {props.m.naiveEdges} cleared zero before the correction; <b class={props.m.edges ? 'pos' : ''}>{props.m.edges} pass{props.m.edges === 1 ? 'es' : ''}</b> after it and out of sample.
      </div>
      <div class="el-row">
        <label class="el-check"><input type="checkbox" checked={onlyJudged()} onChange={(e) => setOnlyJudged(e.currentTarget.checked)} /> Only rows with a judged pair</label>
        <span class="grow" />
        <span class="el-legend-row"><i class="el-sw pos" /> edge <i class="el-sw warn" /> positive, not proven <i class="el-sw neg" /> negative <i class="el-sw flat" /> too few</span>
      </div>
      <div class="el-scroll">
        <table class="el-table el-mx">
          <thead>
            <tr>
              <th class="el-left">Screen</th>
              <th data-tip="Sessions whose list had a tradeable name; the average names on them">Days · names</th>
              <For each={props.m.cols}>{(c) => <th class="el-mxh" data-tip={c.stress ? `${c.label} · stress: ${c.stress}` : c.label}><span>{c.model}</span><span class="el-dim">{c.exit ?? 'own exits'}</span><Show when={c.stress}><span class="el-stress">{c.stress}</span></Show></th>}</For>
            </tr>
          </thead>
          <tbody>
            <For each={groups()}>
              {(g) => (
                <>
                  <tr class="el-mxg"><td colSpan={props.m.cols.length + 2}>{g.group}</td></tr>
                  <For each={g.rows.filter((r) => !onlyJudged() || grid()[r]!.some((c) => c && c.trades >= props.m.minTrades))}>
                    {(r) => {
                      const row = props.m.rows[r]!;
                      return (
                        <tr>
                          <td class="el-left el-mxn">{row.name}</td>
                          <td class="el-dim">{row.daysWithNames} · {row.avgNames.toFixed(row.avgNames < 10 ? 1 : 0)}</td>
                          <For each={grid()[r]!}>
                            {(c, ci) => (
                              <Show when={c && c.trades > 0 && c} fallback={<td class="el-dim" data-tip="No trade: the list never had a name this entry took">–</td>}>
                                {(cell) => {
                                  const sh = cellShade(cell());
                                  return (
                                    <td
                                      class={`el-cell ${sh.tone}`}
                                      classList={{ on: props.picked === cell().pair, judged: cell().trades >= props.m.minTrades }}
                                      style={{ '--a': `${(0.08 + 0.17 * sh.alpha).toFixed(2)}` } as JSX.CSSProperties}
                                      data-tip={cellTip(cell(), row, props.m.cols[ci()]!)}
                                      tabIndex={0}
                                      role="button"
                                      aria-label={`${row.name}, ${props.m.cols[ci()]!.label}: ${verdictWord(cell().verdict.kind)}`}
                                      onClick={() => props.onPick(cell().pair)}
                                      onKeyDown={(e) => (e.key === 'Enter' || e.key === ' ') && (e.preventDefault(), props.onPick(cell().pair))}
                                    >
                                      <b>{rTxt(cell().expectancyR)}</b>
                                      <span>{cell().trades}{cell().verdict.kind === 'edge' ? ' ✓' : cell().verdict.kind === 'decays' ? ' ↘' : ''}</span>
                                    </td>
                                  );
                                }}
                              </Show>
                            )}
                          </For>
                        </tr>
                      );
                    }}
                  </For>
                </>
              )}
            </For>
          </tbody>
        </table>
      </div>
      <details class="el-notes">
        <summary>How the verdicts are corrected</summary>
        <p>{props.m.method}</p>
      </details>
    </div>
  );
}

// ---------------------------------------------------------------- momentum results

const MW = 600;
const MH = 160;

export function MomentumView(props: { r: MomentumResult }) {
  const series = createMemo(() => [...props.r.portfolios.map((p) => ({ id: p.id, label: p.label, curve: p.curve, bench: false })), ...props.r.benchmarks.map((b) => ({ id: b.id, label: b.label, curve: b.curve, bench: true }))]);
  const paths = createMemo(() => linePaths(series().map((s) => s.curve.map((c) => c[1])), MW, MH));
  const [pick, setPick] = createSignal(0);
  const p = () => props.r.portfolios[Math.min(pick(), props.r.portfolios.length - 1)];
  const first = () => series()[0]?.curve[0]?.[0] ?? '';
  const last = () => series()[0]?.curve.at(-1)?.[0] ?? '';
  return (
    <div class="el-mom">
      <div class="el-warnings" role="alert">{props.r.survivorship}</div>
      <div class="el-scroll">
        <table class="el-table el-compare">
          <thead>
            <tr>
              <th />
              <For each={props.r.portfolios}>{(x, i) => <th classList={{ on: i() === pick() }}><button class="el-link" onClick={() => setPick(i())}>{x.label}</button></th>}</For>
              <For each={props.r.benchmarks}>{(b) => <th>{b.label}</th>}</For>
            </tr>
          </thead>
          <tbody>
            <For each={MOMENTUM_ROWS}>
              {(row) => (
                <tr>
                  <td data-tip={row.tip}>{row.label}</td>
                  <For each={props.r.portfolios}>{(x) => <td class={row.tone?.(x.metrics) ?? ''}>{row.of(x.metrics)}</td>}</For>
                  <For each={props.r.benchmarks}>{(b) => <td class={`el-dim ${row.tone?.(b.metrics) ?? ''}`}>{row.of(b.metrics)}</td>}</For>
                </tr>
              )}
            </For>
            <tr>
              <td data-tip="Rebalances; spent in cash by the regime filter; names held on average">Rebalances</td>
              <For each={props.r.portfolios}>{(x) => <td>{x.rebalances}{x.regime ? ` · ${x.inCash} in cash` : ''} · {x.avgNames.toFixed(0)} names</td>}</For>
              <For each={props.r.benchmarks}>{() => <td class="el-dim">–</td>}</For>
            </tr>
          </tbody>
        </table>
      </div>
      <div class="el-chart">
        <div class="el-chart-head">
          <span>Equity, log scale ({first()} → {last()})</span>
          <span class="el-dim">{rsTxt(paths().lo, false)} – {rsTxt(paths().hi, false)}</span>
        </div>
        <svg viewBox={`0 0 ${MW} ${MH}`} preserveAspectRatio="none" class="el-svg" role="img" aria-label="Each portfolio's equity against NIFTY's">
          <For each={series()}>{(s, i) => <path d={paths().paths[i()]} class={`el-line l${i()} ${s.bench ? 'bench' : ''}`} />}</For>
        </svg>
        <div class="el-legend-row">
          <For each={series()}>{(s, i) => <span><i class={`el-sw2 l${i()} ${s.bench ? 'bench' : ''}`} />{s.label}</span>}</For>
        </div>
      </div>
      <Show when={p()}>
        {(x) => (
          <>
            <div class="el-chips" role="radiogroup" aria-label="Portfolio">
              <For each={props.r.portfolios}>{(y, i) => <button role="radio" aria-checked={i() === pick()} classList={{ on: i() === pick() }} onClick={() => setPick(i())}>{y.label}</button>}</For>
            </div>
            <div class="el-scroll">
              <table class="el-table">
                <thead>
                  <tr><th class="el-left">Year</th><th>Portfolio</th><th>NIFTY 50</th><th>Difference</th></tr>
                </thead>
                <tbody>
                  <For each={x().years}>
                    {(y) => (
                      <tr>
                        <td class="el-left">{y.year}</td>
                        <td class={toneOf(y.retPct)}>{pctTxt(y.retPct, 1, true)}</td>
                        <td class={`el-dim ${toneOf(y.benchPct)}`}>{pctTxt(y.benchPct, 1, true)}</td>
                        <td class={toneOf(y.benchPct == null ? null : y.retPct - y.benchPct)}>{y.benchPct == null ? '–' : pctTxt(y.retPct - y.benchPct, 1, true)}</td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
            <div class="el-dim">Held at the end: {x().holdings.map((h) => h.symbol.replace(/_NS$/, '')).join(', ') || 'cash'}</div>
          </>
        )}
      </Show>
    </div>
  );
}

// ---------------------------------------------------------------- today: the pairs that passed

export function TodayPairsView(props: { data: TodayPairs; chosen: Set<string>; onToggle: (symbol: string) => void; onChart: (symbol: string) => void }) {
  return (
    <div class="el-today">
      <Show when={props.data.run} fallback={<div class="el-empty">No shortlist run yet: run the shortlist mode on the Run tab first.</div>}>
        {(run) => (
          <div class="el-tested">
            From the run of {run().from} → {run().to}: {run().pairs} pairs, {run().judged} judged, <b>{run().edges} passed</b> after the correction (about {run().expectedFalse.toFixed(1)} would by luck alone). Lists from the close of {props.data.asOf ?? '–'}.
          </div>
        )}
      </Show>
      <Show when={props.data.run && !props.data.pairs.length}>
        <div class="el-empty">No pair passed: nothing here is tested well enough to trade. The matrix shows which came closest.</div>
      </Show>
      <For each={props.data.pairs}>
        {(p) => (
          <section class="el-box">
            <h3>
              <b>{p.screenName}</b> × {p.label} · {p.trades} trades, {rTxt(p.expectancyR)}/trade{p.ciAdj ? ` (corrected ${rTxt(p.ciAdj[0])}…${rTxt(p.ciAdj[1])})` : ''}, win {pctTxt(p.winRate, 0)}, out of sample {rTxt(p.oosExpectancyR)} over {p.oosTrades} · <span class={VERDICT_TONE[p.verdict.kind] ?? ''}>{verdictWord(p.verdict.kind)}</span>
            </h3>
            <Show when={p.names.length} fallback={<div class="el-dim">The screen lists no tradeable name today.</div>}>
              <div class="el-names">
                <For each={p.names}>
                  {(n) => (
                    <span class="el-name" classList={{ on: props.chosen.has(n.symbol), dim: n.signal === false }} data-tip={n.signal === false ? 'On the list, but no dip at this close' : n.signal ? 'A dip at this close: the model buys tomorrow' : `#${n.rank} on the list`}>
                      <input type="checkbox" aria-label={`Choose ${n.ticker}`} checked={props.chosen.has(n.symbol)} onChange={() => props.onToggle(n.symbol)} />
                      <button class="el-link" onClick={() => props.onChart(n.symbol)}>
                        <span class="el-dim">{n.rank}</span> <b>{n.ticker}</b>
                      </button>
                      {n.signal ? ' •' : ''}
                    </span>
                  )}
                </For>
              </div>
            </Show>
          </section>
        )}
      </For>
    </div>
  );
}
