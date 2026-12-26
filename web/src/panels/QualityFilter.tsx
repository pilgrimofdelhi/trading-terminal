/**
 * Edge Lab's "Quality filter" view (lib/quality `qualityReport`): does the
 * setup-quality score pick better setups, in years it never trained on? The
 * verdict in a sentence; setups by fifth of Quality (the top 20% against the
 * bottom and all); each screen filtered to Quality ≥ X, with Edge Lab's
 * costs; then, folded, whether the percentages are honest, year by year, and
 * what the score reads most. Its own chunk, loaded when the view is opened.
 */
import { createResource, For, Show } from 'solid-js';
import { HowQuality } from '../components/QualityParts';
import { type Cell, pct, qualityReport, sureOf } from '../lib/quality';
import '../components/quality.css';

const rTxt = (r: number | null) => (r == null ? '–' : `${r > 0 ? '+' : ''}${r.toFixed(2)}R`);
const retTxt = (v: number) => `${v > 0 ? '+' : ''}${v.toFixed(1)}%`;
/** A list day as the server counts them: days since 1970. */
const day = (d: number | null | undefined) => (d ? new Date(d * 86_400_000).toLocaleDateString('en-IN', { month: 'short', year: 'numeric', timeZone: 'UTC' }) : '–');

/**
 * Clearly better (or worse) than the rest of the screen's setups: the server's test, which allows for every cell of
 * the table being looked at, so the best-looking threshold of a screen is not green by luck alone. A cell the server
 * did not mark (an older report) stays plain.
 */
const cellTip = (c: Cell, s: number) => `${c.n} setups, ${pct(c.hit)} worked${s > 0 ? '. This is clearly better than the screen’s other setups, even after allowing for every cell compared.' : s < 0 ? '. This is clearly worse than the screen’s other setups, even after allowing for every cell compared.' : c.n >= 30 ? '. This is not clearly different from the screen’s other setups. With so many cells to compare, a gap this size can be luck.' : ''}`;
/** Not by colour alone: a mark beside a clearly better (▲) or worse (▼) cell, said in words to a screen reader. */
const SURE_MARK: Record<number, [string, string]> = { 1: ['▲', 'clearly better'], [-1]: ['▼', 'clearly worse'] };

export default function QualityFilter() {
  const [got] = createResource(() => qualityReport());
  return (
    <div class="el-results q-filter">
      <Show
        when={got()}
        fallback={<div class="el-empty">{got.loading ? 'Reading the Quality check…' : 'Setup quality is not ready: it trains once a week on every screen’s lists since 2020 (the server’s owner only).'}</div>}
      >
        {(r) => (
          <>
            <div class="el-verdict" classList={{ pos: r().verdict === 'lift', neg: r().verdict === 'no-lift', warn: r().verdict === 'too-few' }}>
              <b>{r().headline}</b>
              <div class="el-dim">{r().note}</div>
            </div>
            <div class="el-cards">
              <div class="el-card" data-tip="Every stock a buying screen listed, counted once per day, where the outcome is known">
                <span class="el-card-l">Setups checked</span>
                <span class="el-card-v">{r().events.toLocaleString('en-IN')}</span>
                <span class="el-card-s">{day(r().from)} → {day(r().to)}</span>
              </div>
              <div class="el-card" data-tip="Share of all setups that rose 2× a normal move before falling 1×, within 10 sessions">
                <span class="el-card-l">Worked, on average</span>
                <span class="el-card-v">{pct(r().baseRate)}</span>
                <span class="el-card-s">+2× ATR before −1×</span>
              </div>
              <div class="el-card" data-tip="How well Quality ranked setups it was not trained on. 50% is a coin toss and 100% is perfect, but in markets even 55% is useful.">
                <span class="el-card-l">Ranking skill</span>
                <span class="el-card-v">{r().auc == null ? '–' : pct(r().auc! * 100)}</span>
                <span class="el-card-s">50% = chance</span>
              </div>
            </div>
            <h4 class="q-h">Setups by Quality, in years the model never saw</h4>
            <div class="el-scroll">
              <table class="el-table">
                <thead>
                  <tr>
                    <th>Quality</th>
                    <th data-tip="Number of setups">Setups</th>
                    <th data-tip="Share of setups that rose 2× a normal move before falling 1×">Worked</th>
                    <th data-tip="The average move from the next open to the close 10 sessions later">10-day move</th>
                    <th data-tip="The average result per trade in R (multiples of the risk to the stop), after slippage and charges">Average result</th>
                  </tr>
                </thead>
                <tbody>
                  <For each={r().lift}>
                    {(q) => (
                      <tr classList={{ 'q-all': q.label === 'All' }}>
                        <td>{q.label === 'All' ? 'All setups' : q.label}</td>
                        <td>{q.n.toLocaleString('en-IN')}</td>
                        <td>{pct(q.hit)}</td>
                        <td classList={{ bull: q.ret > 0, bear: q.ret < 0 }}>{retTxt(q.ret)}</td>
                        <td classList={{ bull: (q.r ?? 0) > 0, bear: (q.r ?? 0) < 0 }}>{rTxt(q.r)}</td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
            <Show when={r().thresholds.length && r().filter.length}>
              <h4 class="q-h">Trading only Quality ≥ X: the average result per screen</h4>
              <p class="el-dim q-p">Each trade bought at the next open, out at +2× ATR, −1× ATR or after 10 sessions, after Edge Lab’s slippage and charges. Green with ▲: clearly better than the screen’s other setups, even allowing for picking among every cell here (red with ▼: clearly worse); plain: could be luck. The small number is how many.</p>
              <div class="el-scroll">
                <table class="el-table q-mx">
                  <thead>
                    <tr>
                      <th>Screen</th>
                      <th>Every setup</th>
                      <For each={r().thresholds}>{(x) => <th>≥ {x}%</th>}</For>
                    </tr>
                  </thead>
                  <tbody>
                    <For each={r().filter}>
                      {(f) => (
                        <tr classList={{ 'q-all': f.screen === 'all' }}>
                          <td>{f.name}</td>
                          <td data-tip={`${f.all.n} setups, ${pct(f.all.hit)} worked`}>
                            {rTxt(f.all.r)} <span class="el-dim">{f.all.n}</span>
                          </td>
                          <For each={f.by}>
                            {(c, i) => (
                              <td classList={{ bull: sureOf(f, i()) > 0, bear: sureOf(f, i()) < 0, 'el-dim': c.n < 30 }} data-tip={cellTip(c, sureOf(f, i()))}>
                                <Show when={SURE_MARK[sureOf(f, i())]}>
                                  {(m) => (
                                    <span class="q-sure" role="img" aria-label={m()[1]}>
                                      {m()[0]}{' '}
                                    </span>
                                  )}
                                </Show>
                                {c.n ? rTxt(c.r) : '–'} <span class="el-dim">{c.n}</span>
                              </td>
                            )}
                          </For>
                        </tr>
                      )}
                    </For>
                  </tbody>
                </table>
              </div>
            </Show>
            <details class="el-notes">
              <summary>Is the percentage honest?</summary>
              <p class="el-dim q-p">Setups grouped by the Quality they were given, against how many worked. Close numbers mean "40%" really meant about 40%.</p>
              <table class="el-table q-small">
                <thead>
                  <tr>
                    <th>Said</th>
                    <th>Happened</th>
                    <th>Setups</th>
                  </tr>
                </thead>
                <tbody>
                  <For each={r().reliability}>
                    {(b) => (
                      <tr>
                        <td>{pct(b.predicted)}</td>
                        <td>{pct(b.actual)}</td>
                        <td>{b.n.toLocaleString('en-IN')}</td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </details>
            <details class="el-notes">
              <summary>Period by period</summary>
              <p class="el-dim q-p">Each period judged by a model trained only on the periods before it, with a 10-session gap so no outcome leaks across.</p>
              <table class="el-table q-small">
                <thead>
                  <tr>
                    <th>Period</th>
                    <th>Setups</th>
                    <th>Top 20% worked</th>
                    <th>All worked</th>
                  </tr>
                </thead>
                <tbody>
                  <For each={r().folds}>
                    {(f) => (
                      <tr>
                        <td>
                          {day(f.from)} → {day(f.to)}
                        </td>
                        <td>{f.test.toLocaleString('en-IN')}</td>
                        <td classList={{ bull: f.topHit > f.allHit, bear: f.topHit < f.allHit }}>{pct(f.topHit)}</td>
                        <td>{pct(f.allHit)}</td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </details>
            <details class="el-notes">
              <summary>What it reads most</summary>
              <ul class="q-imp">
                <For each={r().importance.filter(([, v]) => v >= 1).slice(0, 10)}>
                  {([name, v]) => (
                    <li>
                      <span>{name}</span>
                      <i class="q-imp-bar" aria-hidden="true">
                        <b style={{ width: `${Math.min(100, v * 2)}%` }} />
                      </i>
                      <span class="el-dim">{pct(v)}</span>
                    </li>
                  )}
                </For>
              </ul>
            </details>
            <HowQuality />
          </>
        )}
      </Show>
    </div>
  );
}
