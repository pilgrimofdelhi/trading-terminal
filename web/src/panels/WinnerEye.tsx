/**
 * Train my eye (Winner Study): a chart of the newest Winners study, a winner or
 * a failure, stopped on the day of its setup. The server hands it over under
 * another name, with other dates and prices and no bar after that day
 * (bins/server winner_study.rs), so nothing on the page can tell: not the
 * scale, the pointer, the title or a mark. Buy or Skip, and the real chart
 * comes with what happened.
 */
import { createEffect, createMemo, createSignal, on, onCleanup, Show, untrack } from 'solid-js';
import type { ChartPanel, TrainingChart } from './ChartPanel';
import { chartSlot, send } from '../engine/client';
import { tl, tlf } from '../lib/i18n';
import { symbolOf } from '../lib/markets';
import { dayWords } from '../lib/studies';
import { limitOf, restOf } from '../lib/trend-options';
import { CHART_START, readTrends, weeksBetween } from '../lib/winner-study';
import { drawnOn, errorText, type Eye, type EyeAnswer, type EyeCard, eyeAnswer, eyeCard, eyeMore, eyeNew, give, type Score, waiting } from '../lib/winner-study-live';
import { num, OUTCOMES, showOwn, signed0, TRAIT_IDS, type TraitId } from '../lib/winners';
import { type ChartPanelState, newPanel } from '../workspace/model';
import { detached, doc, dropDetached, holdDetached, patchPanel, setPanelMarket } from '../workspace/store';
import { type Fact, Facts, Tags } from './winner-study-parts';

const WEEK = 7 * 86_400_000;
const at = (d: string) => Date.parse(`${d}T00:00:00Z`);
const REASONS = ['pocket pivots', 'tight base', 'good market', 'strong growth'];

export default function WinnerEye(props: { panelId: string; chart: typeof ChartPanel; look: Record<string, string>; timeframe: string; open(market: string, start: string): void }) {
  const chartId = `${props.panelId}-eye`;
  const [card, setCard] = createSignal<Eye | null>(null);
  const [told, setTold] = createSignal<EyeAnswer | null>(null);
  const [reasons, setReasons] = createSignal<string[]>([]);
  const [busy, setBusy] = createSignal(false);
  const [trouble, setTrouble] = createSignal('');
  const live = (): EyeCard | null => { const c = card(); return c && 'symbol' in c ? c : null; };
  const score = (): Score | null => { const c = card(); return told()?.score ?? (c && 'score' in c ? c.score : null); };

  // Nothing of his own on it, nor a mark that names a day.
  holdDetached({ ...(newPanel('chart') as ChartPanelState), ...CHART_START, id: chartId, link: null, timeframe: props.timeframe, market: '', chartTheme: { ...props.look, ...CHART_START.chartTheme, trends: '1' } } as ChartPanelState);
  onCleanup(() => queueMicrotask(() => dropDetached(chartId)));
  createEffect(on(() => props.timeframe, (tf) => patchPanel(chartId, { timeframe: tf }), { defer: true }));
  createEffect(on(() => props.look, (l) => patchPanel(chartId, { chartTheme: { ...l, ...CHART_START.chartTheme, trends: '1' } }), { defer: true }));
  const chart = () => detached[chartId] as ChartPanelState | undefined;

  const take = (c: Eye) => {
    if ('symbol' in c) {
      const market = `index:${c.symbol}`;
      give(market, c.history, c.market);
      setPanelMarket(chartId, market);
    }
    setCard(c);
  };
  const run = async (f: () => Promise<unknown>) => {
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
  const next = () => run(async () => { const c = await eyeCard(); (setTold(null), setReasons([])); take(c); });
  const anew = () => run(async () => { const c = await eyeNew(); (setTold(null), setReasons([])); take(c); });
  void next();
  const say = (said: 'buy' | 'skip' | null) => run(async () => { const a = await eyeAnswer(live()!.symbol, said, reasons()); setTold(a); setPanelMarket(chartId, a.market); });

  // The last two and a half years with room after them, empty; then the whole of what happened.
  createEffect(() => {
    const [d, t, c] = [drawnOn(), told(), live()];
    const slot = chartSlot(chartId);
    if (!slot || d?.sid !== slot || d.market !== untrack(chart)?.market) return;
    if (t) send({ t: 'span', id: slot, from: at(t.case.start) - 52 * WEEK, to: at(t.case.end ?? t.case.top) + 16 * WEEK });
    else if (c) send({ t: 'span', id: slot, from: at(c.history.to) - 130 * WEEK, to: at(c.history.to) + 36 * WEEK });
  });

  const facts = createMemo((): Fact[] => {
    const c = live();
    if (!c) return [];
    const look = { ...doc.theme, ...props.look };
    const t = readTrends(c.history, limitOf(look), restOf(look)).trends.at(-1);
    const now = c.history.now;
    const v = (id: TraitId) => showOwn(id, now?.[TRAIT_IDS.indexOf(id)]);
    return [
      ['Weeks since START', t && t.ended === 'open' ? String(weeksBetween(t.start, c.history.to)) : 'over: it closed under the average'],
      ['Weeks under before', t ? `${t.under}${t.underMore ? '+' : ''}` : '–'],
      ['False starts before', t ? String(t.falseBefore) : '–'],
      ['Pocket pivots, last 10 wks', v('pivots')],
      ['RS rating', v('rating')],
      ['Below 52-week high', v('underHigh')],
      ['Above 30-week average', v('overAverage')],
      ['Average daily range', v('range')],
      ['Profit growth, latest quarter', v('profitNow')],
      ['Stocks above 50-day', v('above50')],
    ];
  });
  const training: TrainingChart = {
    get toolbar() {
      return <b class="ws-hidden">{told() ? symbolOf(told()!.market) : tl('Name hidden')}</b>;
    },
    overlay: () => [],
    hover: () => null,
  };
  const Host = props.chart;
  const Scores = () => (
    <Show when={score()}>
      {(s) => (
        <section class="el-box ws-card">
          <h4>{tl('My score so far')}</h4>
          <Facts
            rows={[
              ['Charts done', tlf('{0} of {1}', num(s().done + s().shown), s().of)],
              ['I said Buy', String(s().buys)],
              ['of them winners', s().buys ? `${s().buysWon} (${Math.round((s().buysWon / s().buys) * 100)}%)` : '–'],
              ['I said Skip', String(s().skips)],
              ['of them winners, missed', s().skips ? String(s().skipsWon) : '–'],
            ]}
          />
          <p class="el-dim">{tlf('About {0} in 100 of the setups this set is drawn from became winners. So buying everything does not score well: your Buys should win more often than that.', s().mix)}</p>
        </section>
      )}
    </Show>
  );
  return (
    <div class="ws-body ws-eye" classList={{ asking: !told() }}>
      <main class="ws-main">
        <Show when={trouble()}>
          <p class="el-trouble" role="alert">
            {trouble()}{' '}
            <button class="el-btn" onClick={() => void next()}>
              {tl('Try again')}
            </button>{' '}
            <button class="el-btn" onClick={() => void anew()}>
              {tl('Begin a new set')}
            </button>
          </p>
        </Show>
        <Show when={!card() && !trouble()}>
          <p class="el-note" role="status">{tl(waiting() ? 'The first time each day the figures of the whole market are worked out: about half a minute.' : 'Getting a chart…')}</p>
        </Show>
        <Show when={card() && 'none' in card()!}>
          <p class="el-empty">{tl('The charts to train on are the winners and failures of the Winners study. Run it once: Edge Lab, Run the winners study.')}</p>
        </Show>
        <Show when={card() && 'over' in card()! && (card() as { over: boolean }).over && !told()}>
          <div class="el-empty">
            <p>{tl('You have done every chart of this set.')}</p>
            <button class="el-btn primary" disabled={busy()} onClick={() => void anew()}>
              {tl('Begin a new set')}
            </button>
          </div>
        </Show>
        <Show when={live()}>
          {(c) => (
            <>
              <p class="ws-key">
                <span>
                  <b>{told() ? symbolOf(told()!.market) : tl('Name hidden')}</b> {tlf('{0} of {1}', c().n, c().score.of)}
                </span>
                <Show when={!told()}>
                  <span>{tl('The dates and prices are not the real ones: the setup’s day closes at 100.')}</span>
                </Show>
              </p>
              <div class="ws-chart">
                <Show when={chart()?.market}>
                  <Host panel={chart()!} training={training} />
                </Show>
                <Show when={!told()}>
                  <div class="ws-hide">
                    <b>{tl('The future is hidden')}</b>
                    {tl('Choose, then see what happened')}
                  </div>
                </Show>
              </div>
            </>
          )}
        </Show>
      </main>
      <aside class="ws-side">
        <Show when={live()}>
          {(c) => (
            <Show
              when={told()}
              fallback={
                <>
                  <section class="el-box ws-card">
                    <h4>{c().weeks === 1 ? tl('What you know a week after the setup') : c().weeks ? tlf('What you know {0} weeks after the setup', c().weeks) : tl('What you know on this day')}</h4>
                    <Facts rows={facts()} />
                  </section>
                  <section class="el-box ws-card">
                    <h4>{tl('Would you buy here?')}</h4>
                    <div class="ws-ask">
                      <button class="el-btn primary" disabled={busy()} onClick={() => void say('buy')}>
                        {tl('Buy')}
                      </button>
                      <button class="el-btn" disabled={busy()} onClick={() => void say('skip')}>
                        {tl('Skip')}
                      </button>
                      <button class="el-btn" disabled={busy() || !c().more} data-tip={tl('Reveal one more week. Your answer is still judged from the setup')} onClick={() => void run(async () => take(await eyeMore()))}>
                        {tl('+1 week')}
                      </button>
                      <button class="el-btn" disabled={busy()} data-tip={tl('Skip this one. It does not affect your score')} onClick={() => void say(null)}>
                        {tl('Show it all')}
                      </button>
                    </div>
                    <small class="el-dim">{tl('Why? (optional)')}</small>
                    <Tags label={tl('Why')} on={reasons()} offer={REASONS} onChange={setReasons} />
                  </section>
                </>
              }
            >
              {(t) => (
                <section class="el-box ws-card">
                  <h4>{tl('What happened')}</h4>
                  <p class="ws-was" role="status">
                    <b>{tl(t().answer.said === null ? 'Not counted' : (t().answer.said === 'buy') === t().answer.won ? 'You read it right' : 'You read it wrong')}.</b>{' '}
                    {tlf('{0}, set up on {1}: {2}, {3} from the next day’s open to its highest close, and the trend ended {4}.', symbolOf(t().market), dayWords(t().case.setup), tl(OUTCOMES[t().case.outcome]).toLowerCase(), signed0(t().case.rise), t().case.end ? dayWords(t().case.end!) : tl('not yet'))}
                  </p>
                  <button class="el-btn primary" disabled={busy()} onClick={() => void next()}>
                    {tl(t().over ? 'See my score' : 'Next chart')}
                  </button>
                  <button class="el-btn" onClick={() => props.open(t().market, t().case.start)}>
                    {tl('Study this stock')}
                  </button>
                </section>
              )}
            </Show>
          )}
        </Show>
        <Scores />
      </aside>
    </div>
  );
}
