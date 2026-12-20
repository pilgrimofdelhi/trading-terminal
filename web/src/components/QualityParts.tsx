/**
 * Setup quality's pieces (lib/quality): the Screener's Quality cell (a small
 * bar and "41%", in the theme's colours, its meaning in the tooltip), the
 * "How this works" fold, and Stock 360's "Setup quality" line with the main
 * reasons in plain words. Loaded with the panels that show them.
 */
import { createResource, For, Show } from 'solid-js';
import { againstLine, barWidth, HOW, pct, qualityOfMarket, qualityShown, TECH, tipOf, toneOf, type QualityHead, unproven, UNPROVEN, type QualityRow } from '../lib/quality';
import './quality.css';

/** A row's Quality: a bar and the figure; a dash where the stock is not scored. */
export function QualityCell(props: { row: QualityRow | undefined; base: number | null }) {
  return (
    <Show when={props.row} fallback={<span class="q-cell q-none" data-tip="No Quality for this stock: too thinly traded to score (under ₹10 cr a day), too new, or on the screen only past its first 200">–</span>}>
      {(r) => (
        <span class={`q-cell q-${toneOf(r().q, props.base)}`} data-tip={`${tipOf(r().q, props.base)}${r().line ? ` Why: ${r().line}.` : ''}${r().against.length ? ` Against: ${againstLine(r())}.` : ''}`}>
          <i class="q-bar" aria-hidden="true">
            <b style={{ width: `${barWidth(r().q)}%` }} />
          </i>
          {pct(r().q)}
        </span>
      )}
    </Show>
  );
}

/** "How this works": the plain account, then the technical one folded inside. */
export function HowQuality(props: { head?: QualityHead | null }) {
  return (
    <details class="q-how">
      <summary>How this works</summary>
      <p>{HOW}</p>
      <Show when={props.head?.headline}>{(h) => <p class="q-head-line">{h()}</p>}</Show>
      <details class="q-tech">
        <summary>The technical details</summary>
        <p>{TECH}</p>
      </details>
    </details>
  );
}

/** Stock 360's line: the stock's best Quality today and why; nothing when it is on no list or not the owner. */
export default function SetupQuality(props: { market: string }) {
  const [read] = createResource(
    () => props.market,
    async (m) => ({ market: m, q: await qualityOfMarket(m) }),
  );
  // This stock's alone: while the next stock's is read, the last one's line must not show under its name.
  const got = () => {
    const r = read.error ? null : read.latest;
    return r && r.market === props.market ? r.q : null;
  };
  return (
    <Show when={got()}>
      {(g) => (
        <div class="q-360">
          <Show
            when={qualityShown(g())}
            fallback={
              <p class="q-360-line dim">
                Setup quality: hidden — not enough history yet to judge setups.
              </p>
            }
          >
            <p class="q-360-line">
              <span class="q-360-label">Setup quality</span>
              <Show when={unproven(g())}>
                <span class="q-unproven" data-tip={UNPROVEN} aria-label={UNPROVEN}>Not proven</span>
              </Show>
              <QualityCell row={g().best} base={g().baseRate} />
              <span class="q-360-why">{g().best.line || 'No single reason stands out'}</span>
            </p>
            <Show when={g().best.against.length}>
              <p class="q-360-against dim">Held back by: {againstLine(g().best)}</p>
            </Show>
            <Show when={g().screens.length > 1}>
              <p class="q-360-screens dim">
                On {g().screens.length} screens:{' '}
                <For each={g().screens}>{(s, i) => <span>{`${i() ? ', ' : ''}${s.name ?? s.screen} ${pct(s.q)}`}</span>}</For>
              </p>
            </Show>
          </Show>
          <HowQuality head={g()} />
        </div>
      )}
    </Show>
  );
}
