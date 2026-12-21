/**
 * The order ticket's volatility line, under the stop-loss (trade/ChartTrade):
 * how far this stock normally moves in a day, what the stop is against that
 * ("0.6× a normal day's move: likely to be hit by noise"), and a "Suggest
 * stop" that puts the stop k normal moves from the entry, with the shares
 * the same risk would buy there. Nothing changes the stop unless the button
 * is pressed. From the server's volatility forecast (lib/vol), the owner's:
 * for anyone else, or a stock without one, it shows nothing.
 */
import { createResource, createSignal, Show } from 'solid-js';
import { authHeaders } from '../lib/owner';
import { HOW, LEVEL_WORDS, moveText, stopVerdict, suggestedStop, todayTimes, volOf } from '../lib/vol';

const K_KEY = 'stonky.volStopK';
const readK = (): number => {
  try {
    const k = Number(localStorage.getItem(K_KEY));
    return k >= 0.5 && k <= 5 ? k : 1.5;
  } catch {
    return 1.5;
  }
};
/** The suggested stop's distance, in normal days' moves: 1.5 to start with, kept as typed. */
const [k, setK] = createSignal(readK());

interface Validation {
  stocks: number;
  stockDays: number;
  harWins: boolean;
  scores: { name: string; qlike: number; harBeats: number | null }[];
}

const money = (v: number) => v.toLocaleString('en-IN', { minimumFractionDigits: 2, maximumFractionDigits: 2 });

export default function VolHint(props: {
  market: string;
  side: 'buy' | 'sell';
  entry: number | null;
  stop: number | null;
  last: number | null;
  tick: number;
  /** The verdict ("1.3× a normal day's move: reasonable") is shown elsewhere (the ticket's stop slider). */
  hideVerdict?: boolean;
  /** The shares the risk asked would buy with a stop here; null when not sized by risk. */
  qtyAt(stop: number): number | null;
  onStop(price: number): void;
}) {
  const [vol] = createResource(() => props.market, (m) => volOf(m, authHeaders()));
  const [how, setHow] = createSignal(false);
  const [test] = createResource(how, () =>
    fetch('/api/vol/validation', { headers: authHeaders() })
      .then((r) => (r.ok ? (r.json() as Promise<Validation>) : null))
      .catch(() => null),
  );
  const at = () => props.entry ?? props.last ?? vol.latest?.close ?? null;
  const verdict = () => {
    const v = vol.latest;
    const e = props.entry;
    return v && e !== null && props.stop !== null ? stopVerdict(e, props.stop, v, props.side) : null;
  };
  const suggested = () => {
    const v = vol.latest;
    const e = props.entry;
    if (!v || e === null) return null;
    const raw = suggestedStop(e, v, k(), props.side);
    const t = props.tick > 0 ? props.tick : 0.05;
    // On the tick, outward: never tighter than asked.
    return Number(((props.side === 'buy' ? Math.floor(raw / t + 1e-9) : Math.ceil(raw / t - 1e-9)) * t).toFixed(2));
  };
  const today = () => {
    const v = vol.latest;
    const x = v && todayTimes(props.last, v);
    return x !== null && x !== undefined && x >= 0.1 ? x : null;
  };
  const testWords = () => {
    const v = test();
    if (!v) return 'Its own check against the usual rules of thumb is not ready yet: it needs more than a year of history.';
    const [har, atr, sd] = [v.scores[0], v.scores[1], v.scores[2]];
    const pct = (x: number | null | undefined) => `${Math.round((x ?? 0) * 100)}%`;
    const head = `Checked on days it had not seen (${v.stockDays.toLocaleString('en-IN')} stock-days over ${v.stocks} of the most traded stocks): it came closer than the ATR-based guess for ${pct(atr?.harBeats)} of them, and closer than the 20-day one for ${pct(sd?.harBeats)}.`;
    const tail = v.harWins ? '' : ' It did not beat every rule of thumb there: take it as a second opinion.';
    return `${head}${tail} (QLIKE loss, lower is better: this ${har?.qlike.toFixed(3)}, ATR ${atr?.qlike.toFixed(3)}, 20-day σ ${sd?.qlike.toFixed(3)}.)`;
  };

  return (
    <Show when={vol.latest && at()}>
      {(price) => (
        <div class="ct-vol" data-field="vol">
          <div class="ct-vol-line">
            <span>
              Normal daily move: <b class="num">{moveText(vol.latest!, price())}</b>
            </span>
            <span class="ct-vol-dim">
              volatility now: {LEVEL_WORDS[vol.latest!.level]}
              <Show when={today()}>{(x) => ` · today ${x().toFixed(1)}× a normal day`}</Show>
            </span>
          </div>
          <Show when={!props.hideVerdict && verdict()}>{(v) => <div class={`ct-vol-say ${v().tone}`}>{v().words}</div>}</Show>
          <Show when={suggested()}>
            {(s) => {
              const q = () => props.qtyAt(s());
              return (
                <div class="ct-vol-line ct-vol-sug">
                  <button type="button" class="ct-add" data-tip="Puts the stop-loss this many normal days’ moves from the entry. Your stop is not changed until you press it" onClick={() => props.onStop(s())}>
                    Suggest stop
                  </button>
                  <label class="ct-vol-k" data-tip="How many normal days’ moves away: 1.5 leaves room for an ordinary day">
                    <input
                      type="number"
                      min="0.5"
                      max="5"
                      step="0.25"
                      value={k()}
                      aria-label="Normal days’ moves from the entry"
                      onInput={(e) => {
                        const v = Number(e.currentTarget.value);
                        if (v >= 0.5 && v <= 5) {
                          setK(v);
                          try {
                            localStorage.setItem(K_KEY, String(v));
                          } catch {
                            /* private mode */
                          }
                        }
                      }}
                    />
                    × →
                  </label>
                  <span class="num">
                    ₹{money(s())}
                    <Show when={q()}>{(n) => <span class="ct-vol-dim">{` · ${n().toLocaleString('en-IN')} shares for the same risk`}</span>}</Show>
                  </span>
                </div>
              );
            }}
          </Show>
          <details class="ct-vol-how" onToggle={(e) => setHow(e.currentTarget.open)}>
            <summary>How this works</summary>
            <p>{HOW}</p>
            <p>{test.loading ? 'Reading its check…' : testWords()}</p>
          </details>
        </div>
      )}
    </Show>
  );
}
