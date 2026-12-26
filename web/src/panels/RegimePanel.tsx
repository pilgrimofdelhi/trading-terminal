/**
 * Market Regime: is the market trending up, choppy, or trending down today,
 * in plain words first — a headline, the three chances as one bar, what it
 * means for the owner's trades, the "Scale risk by market regime" switch, and
 * the last two years as a coloured band under NIFTY 50. The maths (a hidden
 * Markov model fitted walk-forward, crates/regime) and its out-of-sample check
 * wait behind "How this works".
 *
 * While the market is open the reading has today so far in it (lib/live-market);
 * trades are sized by the last close's all the same. The owner's alone (`/api/regime`); its own chunk, fetched when opened.
 */
import { createMemo, createResource, createSignal, For, Match, Show, Switch } from 'solid-js';
import { MarketNote } from '../components/MarketNote';
import { type Live, whyNotLive } from '../lib/eod-note';
import { Icon } from '../lib/icons';
import { market, useFeed } from '../lib/live-market';
import { regimeFeed } from '../lib/market-feeds';
import { adviceOf, closePath, durationText, type HistoryRow, lastSpan, multText, NAME, pctText, regimeReport, type Report, runsOf, scaleOn, setScaleOn, stateOfRow, STATES, TONE, type Validation, verdictText } from '../lib/regime';
import './regime.css';

const date = (ms: number, year = true) => new Date(ms).toLocaleDateString('en-IN', { day: 'numeric', month: 'short', ...(year ? { year: 'numeric' } : {}), timeZone: 'UTC' });
const signed = (v: number | null, d = 1) => (v === null ? '–' : `${v > 0 ? '+' : ''}${v.toFixed(d)}%`);
const toneOf = (v: number | null) => (v === null ? '' : v > 0 ? 'rg-pos' : v < 0 ? 'rg-neg' : '');

export default function RegimePanel() {
  const feed = useFeed(regimeFeed);
  // What sizes trades is the last close's reading, live or not: asked apart (lib/regime), and only told from here.
  const [tick, setTick] = createSignal(0);
  // Again with each day read live: a panel left open for days must not tell an old close's size.
  const [close] = createResource(
    () => `${tick()}:${feed.live()?.day ?? 0}`,
    (key) => regimeReport(!key.startsWith('0:')),
  );
  const closeReport = () => {
    const g = close.latest;
    return g?.kind === 'ok' ? g.report : null;
  };
  return (
    <div class="panelcol rg">
      <div class="toolbar rg-bar">
        <b class="rg-title">Is the market on your side?</b>
        <span class="spacer" />
        <Show when={feed.live()} fallback={<Show when={feed.value()?.asOf}>{(at) => <span class="rg-asof" data-tip={whyNotLive(market.status('nse')) ?? undefined}>As of {date(at())}</span>}</Show>}>
          <MarketNote feed={feed} />
        </Show>
        <button
          class="iconbtn"
          data-tip="Refresh these figures"
          aria-label="Refresh"
          onClick={() => {
            feed.refresh();
            setTick((n) => n + 1);
          }}
        >
          <Icon name="reset" size={13} />
        </button>
      </div>
      <div class="rg-body">
        <Switch fallback={<p class="rg-empty">Reading the market regime…</p>}>
          <Match when={feed.failed() === 'denied'}>
            <p class="rg-empty">The market regime is the owner’s: sign in as this server’s owner to see it.</p>
          </Match>
          <Match when={feed.failed()}>{(text) => <p class="rg-empty rg-warn">The market regime did not load: {text()}.</p>}</Match>
          <Match when={feed.value()?.today && feed.value()}>{(report) => <Ready report={report()} close={closeReport()} live={feed.live()} />}</Match>
          <Match when={feed.value()}>{(report) => <p class="rg-empty">{report().note ?? 'The market regime is not ready yet.'}</p>}</Match>
        </Switch>
      </div>
    </div>
  );
}

function Ready(props: { report: Report; close: Report | null; live: Live | null }) {
  const [saving, setSaving] = createSignal(false);
  const [problem, setProblem] = createSignal<string | null>(null);
  /** The last close's report: a live answer never sizes a trade. */
  const sizer = () => (props.live ? props.close : props.report);
  const inForce = () => sizer()?.sizing?.regime ?? null;
  const offMult = () => sizer()?.today?.multiplier ?? null;
  const flip = async (on: boolean) => {
    setSaving(true);
    setProblem(await setScaleOn(on));
    setSaving(false);
  };
  const t = () => props.report.today!;
  const tone = () => TONE[t().state];
  const verdict = () => props.report.validation?.verdict;
  return (
    <>
      <section class={`rg-head rg-${tone()}`}>
        <div class="rg-headline">
          <span class="rg-state">{NAME[t().state]}</span>
          <span class="rg-likely">{pctText(t().probs[t().state])} likely</span>
          <span class="spacer" />
          <span class="rg-score" data-tip="A score from 0 to 100: the chance of an uptrend against the chance of a downtrend. 0 is clearly risk-off, 50 is mixed and 100 is clearly risk-on.">
            Market score <b>{t().score}</b>
            <small>/100</small>
          </span>
        </div>
        <p class="rg-line">{t().headline.replace(/^[^:]+: \d+% likely\.\s*/, '')}</p>
        <p class="rg-sub">
          {NAME[t().state]} has been the most likely for {t().days} trading day{t().days === 1 ? '' : 's'}. Chance it changes within a week: {pctText(t().switchWeek)}.
        </p>
      </section>

      <section class="rg-sec" aria-label="Today's chances">
        <div class="rg-bar3" role="img" aria-label={STATES.map((s) => `${NAME[s]} ${pctText(t().probs[s])}`).join(', ')}>
          <For each={STATES}>{(s) => <i class={`rg-${TONE[s]}`} style={{ width: `${t().probs[s] * 100}%` }} />}</For>
        </div>
        <div class="rg-legend">
          <For each={STATES}>
            {(s) => (
              <span classList={{ on: s === t().state }}>
                <i class={`rg-key rg-${TONE[s]}`} />
                {NAME[s]} {pctText(t().probs[s])}
              </span>
            )}
          </For>
        </div>
      </section>

      <section class="rg-sec">
        <h3>What it means for you</h3>
        <ul class="rg-advice">
          <For each={adviceOf(t().state, t().multiplier)}>{(line) => <li>{line}</li>}</For>
        </ul>
        <Show when={verdict() === 'weak' || verdict() === 'too-few'}>
          <p class="rg-caution">{verdictText(verdict()!)}</p>
        </Show>
      </section>

      <section class="rg-sec rg-scale">
        <label class="rg-switch">
          <input type="checkbox" checked={scaleOn()} disabled={saving()} onChange={(e) => void flip(e.currentTarget.checked)} />
          <span>Scale risk by market regime</span>
        </label>
        <p class="rg-dim">
          <Show when={scaleOn()} fallback={<>Off: trades are sized as usual.<Show when={offMult()}>{(m) => <> Turned on, today’s size would be {multText(m())}: a trade that would risk ₹10,000 would risk {rs(10_000 * m())}.</>}</Show></>}>
            <Show when={inForce()} fallback={<>On. {sizer()?.sizing?.note ?? 'No market regime is in force now: trades are sized as usual (×1).'}</>}>
              {(g) => (
                <>
                  On: every trade the rules size uses {multText(g().multiplier)} today, so a trade that would risk ₹10,000 risks {rs(10_000 * g().multiplier)}. That includes the orders Auto mode places by itself, tickets you confirm and “Size by risk”.
                </>
              )}
            </Show>
          </Show>{' '}
          Uptrend {multText(props.report.multipliers.up)}, Choppy {multText(props.report.multipliers.choppy)}, Downtrend {multText(props.report.multipliers.down)}.
        </p>
        <Show when={props.live}>
          <p class="rg-dim rg-lastclose">
            Sizing uses the last close’s reading{sizer()?.today ? ` (${NAME[sizer()!.today!.state]})` : ''}, not the live one above.
          </p>
        </Show>
        <Show when={problem()}>
          <p class="rg-caution" role="alert">
            {problem()}
          </p>
        </Show>
      </section>

      <History rows={props.report.history} />

      <details class="rg-sec rg-how">
        <summary>How this works</summary>
        <How report={props.report} />
      </details>
    </>
  );
}

const rs = (v: number) => `₹${Math.round(v).toLocaleString('en-IN')}`;

const W = 600;
const H = 130;

function History(props: { rows: HistoryRow[] }) {
  const rows = createMemo(() => lastSpan(props.rows, 730));
  const path = createMemo(() => closePath(rows(), W, H));
  const runs = createMemo(() => runsOf(rows()));
  const [at, setAt] = createSignal<number | null>(null);
  const shown = () => {
    const r = rows();
    const i = at();
    return i === null ? r[r.length - 1] : r[i];
  };
  const move = (e: PointerEvent) => {
    const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const n = rows().length;
    if (n < 2 || box.width <= 0) return;
    setAt(Math.max(0, Math.min(n - 1, Math.round(((e.clientX - box.left) / box.width) * (n - 1)))));
  };
  return (
    <section class="rg-sec">
      <h3>The last two years</h3>
      <Show when={rows().length > 1} fallback={<p class="rg-dim">Not enough days read yet to draw.</p>}>
        <div class="rg-readout">
          <Show when={shown()}>
            {(h) => (
              <>
                <b>{date(h()[0])}</b>
                <span>NIFTY 50 {h()[1].toLocaleString('en-IN', { maximumFractionDigits: 0 })}</span>
                <span class={`rg-tag rg-${TONE[stateOfRow(h())]}`}>
                  {NAME[stateOfRow(h())]} {pctText(Math.max(h()[2], h()[3], h()[4]))}
                </span>
              </>
            )}
          </Show>
        </div>
        <div class="rg-chart" onPointerMove={move} onPointerLeave={() => setAt(null)}>
          <span class="rg-y rg-y-hi">{path().hi.toLocaleString('en-IN', { maximumFractionDigits: 0 })}</span>
          <span class="rg-y rg-y-lo">{path().lo.toLocaleString('en-IN', { maximumFractionDigits: 0 })}</span>
          <svg class="rg-line-svg" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-label="NIFTY 50 over the last two years">
            <path d={path().d} fill="none" stroke="currentColor" stroke-width="1.5" vector-effect="non-scaling-stroke" />
            <Show when={at() !== null}>
              <line x1={(at()! / (rows().length - 1)) * W} x2={(at()! / (rows().length - 1)) * W} y1="0" y2={H} class="rg-cursor" vector-effect="non-scaling-stroke" />
            </Show>
          </svg>
          <svg class="rg-band" viewBox={`0 0 ${rows().length} 1`} preserveAspectRatio="none" role="img" aria-label="The regime each day, in the up, neutral and down colours">
            <For each={runs()}>{(r) => <rect x={r.from} width={r.to - r.from + 1} y="0" height="1" class={`rg-fill-${TONE[r.state]}`} />}</For>
          </svg>
        </div>
        <div class="rg-axis">
          <span>{date(rows()[0]![0])}</span>
          <span>{date(rows()[Math.floor(rows().length / 2)]![0])}</span>
          <span>{date(rows()[rows().length - 1]![0])}</span>
        </div>
        <div class="rg-legend">
          <For each={STATES}>
            {(s) => (
              <span>
                <i class={`rg-key rg-${TONE[s]}`} />
                {NAME[s]}
              </span>
            )}
          </For>
        </div>
      </Show>
    </section>
  );
}

const ROW_NAME: Record<string, string> = { up: 'Uptrend days', choppy: 'Choppy days', down: 'Downtrend days', all: 'All days' };

function Checked(props: { v: Validation }) {
  return (
    <>
      <p>
        Every day below was read by a model trained only on the days before it, then we looked at what happened over the next 20 trading days ({props.v.from ? date(props.v.from) : '–'} to {props.v.to ? date(props.v.to) : '–'}).
      </p>
      <div class="rg-tablewrap">
        <table class="rg-table">
          <thead>
            <tr>
              <th>Reading</th>
              <th data-tip="Number of trading days with this reading">Days</th>
              <th data-tip="NIFTY 50's average move over the next 20 trading days">NIFTY next 20d</th>
              <th data-tip="How often NIFTY 50 was higher 20 trading days later">NIFTY higher</th>
              <th data-tip="The average move over the next 20 trading days for stocks that hit a new 52-week high that day">52-wk highs next 20d</th>
            </tr>
          </thead>
          <tbody>
            <For each={props.v.rows}>
              {(r) => (
                <tr classList={{ 'rg-all': r.state === 'all' }}>
                  <td>{ROW_NAME[r.state] ?? r.state}</td>
                  <td>{r.days.toLocaleString('en-IN')}</td>
                  <td class={toneOf(r.niftyAvg)}>{signed(r.niftyAvg, 2)}</td>
                  <td>{r.niftyUpShare === null ? '–' : `${r.niftyUpShare.toFixed(0)}%`}</td>
                  <td class={toneOf(r.hitsAvg)} data-tip={r.hitsCount ? `Based on ${r.hitsCount.toLocaleString('en-IN')} stock-days` : 'No stocks hit a new 52-week high on these days'}>
                    {signed(r.hitsAvg, 2)}
                  </td>
                </tr>
              )}
            </For>
          </tbody>
        </table>
      </div>
      <p class={props.v.verdict === 'weak' || props.v.verdict === 'too-few' ? 'rg-caution' : ''}>{props.v.note}</p>
    </>
  );
}

function How(props: { report: Report }) {
  const m = () => props.report.model;
  return (
    <div class="rg-how-body">
      <p>
        Every evening, after the day’s prices are in, the gauge looks at NIFTY 50 (its recent return, how jumpy it has been, and where it sits against its 200-day average) and at the whole market (how many stocks are above their 50- and 200-day averages, new 52-week highs against new lows, and rising against falling stocks).
      </p>
      <p>
        A statistical model (a 3-state hidden Markov model) has learned from the history since 2018 what an uptrend, a choppy market and a downtrend usually look like on these figures, and how long each tends to last. Today’s chances come only from days up to today: the model is retrained once a month on the past alone, so no reading ever peeks at the future. While the market is open, the reading above adds today’s prices so far to the same model: it can still change by the close.
      </p>
      <Show when={props.report.validation}>{(v) => <Checked v={v()} />}</Show>
      <Show when={m()}>
        {(mm) => (
          <>
            <h4>What each regime has looked like</h4>
            <div class="rg-tablewrap">
              <table class="rg-table">
                <thead>
                  <tr>
                    <th>Regime</th>
                    <th data-tip="NIFTY 50's average 5-day move in this regime">NIFTY 5-day</th>
                    <th data-tip="NIFTY 50's typical annual volatility in this regime">Volatility</th>
                    <th data-tip="Share of stocks above their 200-day average">Above 200-day</th>
                    <th data-tip="How many days this regime usually lasts once it starts, based on the chance of it continuing each day">Usually lasts</th>
                  </tr>
                </thead>
                <tbody>
                  <For each={mm().states}>
                    {(s) => (
                      <tr>
                        <td>{s.label}</td>
                        <td class={toneOf(s.ret5Pct)}>{signed(s.ret5Pct, 2)}</td>
                        <td>{s.volPct.toFixed(0)}%</td>
                        <td>{s.above200Pct.toFixed(0)}%</td>
                        <td>{durationText(s.typicalDays)}</td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
            <h4>For the curious</h4>
            <ul class="rg-tech">
              <li>Inputs (standardised): {mm().features.join('; ')}.</li>
              <li>Gaussian HMM, 3 states, diagonal covariance, fitted by Baum-Welch from several random starts (best likelihood kept); states ordered by mean return less volatility, so the names never swap.</li>
              <li>
                Walk-forward: {mm().refits} monthly refits on an expanding window; readings from the forward (filtered) probabilities only, never the smoothed ones. Learning from {mm().trainedFrom ? date(mm().trainedFrom!) : '–'}; out-of-sample readings from {mm().outOfSampleFrom ? date(mm().outOfSampleFrom!) : '–'}; last refit on days to {mm().trainedThrough ? date(mm().trainedThrough!) : '–'}.
              </li>
              <li>
                Chance of staying in a regime the next day: {mm().states.map((s, i) => `${NAME[s.state]} ${pctText(mm().transition[i]?.[i] ?? 0)}`).join(', ')}.
              </li>
            </ul>
          </>
        )}
      </Show>
      <p class="rg-dim">A regime describes the market as a whole; any one stock can do the opposite. It is a guide for sizing and patience, not a signal to buy or sell. Data to {props.report.asOf ? date(props.report.asOf) : '–'}.</p>
    </div>
  );
}
