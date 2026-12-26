/**
 * The order ticket's slider (docs/design/order-ticket.md v8): a native range input laid over a drawn track (its fill,
 * tick marks with labels, and for a stop the "noise" zone closer than one normal move), with a compact number box
 * beside it for exact typing and a readout under it. Loaded with the ticket (trade/ChartTrade) only.
 *
 * The native input gives touch, pointer drag and the slider role; the keys are this file's own so every browser does
 * the same (lib/ticket-sliders `sliderKey`: arrows a step, Shift five, PageUp/PageDown ten, Home/End the ends).
 * `valueText` is what a screen reader says, in plain words.
 */
import { createEffect, createSignal, For, type JSX, Show, untrack } from 'solid-js';
import { pctAlong, type Range, sliderKey, snap, type Typed } from '../lib/ticket-sliders';

export interface Tick {
  at: number;
  label: string;
}

export default function Slider(props: {
  /** The row's name, shown and said. */
  label: string;
  /** stop / target / risk / entry: the fill's colour. */
  tone: 'risk' | 'stop' | 'target' | 'entry' | 'split';
  range: Range;
  value: number | null;
  valueText: string;
  ticks?: Tick[];
  /** The noise zone's far end, in the slider's unit (a stop: one normal move). */
  zone?: number | null;
  /** Live, as it moves (and from the keys). */
  onInput(v: number): void;
  /** The number box: what it shows, its prefix or unit, and a typed value read (a number taken; words: not taken, and why, shown under the box; null: nothing). */
  box?: { text: string; pre?: string; post?: string; hint?: string; label: string; parse(s: string): Typed; onTyped(v: number): void };
  /** Beside the label: a unit switch, a "rule" mark. */
  head?: JSX.Element;
  /** Under the track. */
  out?: JSX.Element;
  field?: string;
  error?: string | null;
  /** The fill from the middle (a price around the last), not from the left. */
  centred?: boolean;
}) {
  const v = () => (props.value === null ? props.range.min : snap(props.value, props.range));
  /** Why the last figure typed was not taken: shown until the next one, or the slider moved. */
  const [said, setSaid] = createSignal<string | null>(null);
  /**
   * The number box: while a figure is being typed in it, the live figure (a stop's distance as the last price moves,
   * the forecast arriving) does not overwrite it; it shows again once the figure is taken or the box is left.
   */
  let boxEl: HTMLInputElement | undefined;
  let typing = false;
  createEffect(() => {
    const text = props.box?.text ?? '';
    if (boxEl && !typing) boxEl.value = text;
  });
  const at = () => pctAlong(v(), props.range);
  const mid = () => pctAlong((props.range.min + props.range.max) / 2, props.range);
  const fill = () => (props.centred ? { left: `${Math.min(at(), mid())}%`, width: `${Math.abs(at() - mid())}%` } : { width: `${at()}%` });
  const key = (e: KeyboardEvent) => {
    const to = sliderKey(e.key, e.shiftKey, v(), props.range);
    if (to === null) return;
    e.preventDefault();
    e.stopPropagation();
    setSaid(null);
    if (to !== v()) props.onInput(to);
  };
  /** The box's figure read and taken; false when it was refused (its words shown, nothing changed). */
  const commit = (el: HTMLInputElement): boolean => {
    const b = props.box;
    if (!b || el.value === b.text) return true;
    const got = b.parse(el.value);
    if (typeof got === 'number') {
      setSaid(null);
      b.onTyped(got);
    } else setSaid(got);
    typing = false;
    el.value = props.box?.text ?? '';
    return typeof got === 'number' || got === null;
  };
  return (
    <div class={`ct-sl ct-sl-${props.tone}`} classList={{ bad: !!props.error, none: props.value === null }} data-field={props.field}>
      <div class="ct-sl-head">
        <span class="ct-sl-lab">{props.label}</span>
        {props.head}
      </div>
      <Show when={props.box}>
        {(b) => (
          <div class="ct-box ct-sl-box">
            <Show when={b().pre}>
              <span class="ct-pre" aria-hidden="true">
                {b().pre}
              </span>
            </Show>
            <input
              ref={boxEl}
              class="ct-in num"
              inputMode="decimal"
              aria-label={b().label}
              aria-invalid={said() ? true : undefined}
              title={b().hint}
              value={untrack(() => b().text)}
              onFocus={(e) => e.currentTarget.select()}
              onInput={() => (typing = true)}
              onChange={(e) => commit(e.currentTarget)}
              onBlur={(e) => {
                typing = false;
                e.currentTarget.value = props.box?.text ?? '';
              }}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  // A refused figure: Enter stays here, its words shown, rather than going on to the review.
                  if (!commit(e.currentTarget)) {
                    e.preventDefault();
                    e.stopPropagation();
                  }
                  return;
                }
                if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return;
                // A step from the keys: the box shows the stepped figure, whatever was half typed.
                typing = false;
                key(e);
              }}
            />
            <Show when={b().post}>
              <span class="ct-post" aria-hidden="true">
                {b().post}
              </span>
            </Show>
          </div>
        )}
      </Show>
      <div class="ct-sl-rail">
        <div class="ct-sl-inner" aria-hidden="true">
          <Show when={props.zone && props.zone > props.range.min}>
            <span class="ct-sl-zone" style={{ width: `${pctAlong(props.zone!, props.range)}%` }} />
          </Show>
          <span class="ct-sl-fill" style={fill()} />
          <For each={props.ticks ?? []}>
            {(t) => (
              <span class="ct-sl-tick" classList={{ start: pctAlong(t.at, props.range) < 3, end: pctAlong(t.at, props.range) > 97 }} style={{ left: `${pctAlong(t.at, props.range)}%` }}>
                <i />
                <b>{t.label}</b>
              </span>
            )}
          </For>
        </div>
        <input
          type="range"
          class="ct-sl-in"
          min={props.range.min}
          max={props.range.max}
          step={props.range.step}
          value={v()}
          aria-label={props.label}
          aria-valuetext={props.valueText}
          onInput={(e) => {
            setSaid(null);
            props.onInput(snap(Number(e.currentTarget.value), props.range));
          }}
          onKeyDown={key}
        />
      </div>
      <Show when={props.out}>
        <div class="ct-sl-out num">{props.out}</div>
      </Show>
      <Show when={said()}>
        <p class="ct-err ct-sl-said" role="alert">
          {said()}
        </p>
      </Show>
      <Show when={props.error}>
        <p class="ct-err" role="alert">
          {props.error}
        </p>
      </Show>
    </div>
  );
}

/** A ladder's split as a stacked bar: each leg's share, its % inside when it fits, its shares in the tip. */
export function SplitBar(props: { legs: { price: number; qty: number; pct: number }[]; money(v: number): string }) {
  return (
    <div class="ct-split num" role="img" aria-label={`The split: ${props.legs.map((l, i) => `leg ${i + 1} ${l.pct}%`).join(', ')}`}>
      <For each={props.legs}>
        {(l, i) => (
          <span style={{ 'flex-grow': Math.max(l.qty, 0.0001) }} data-tip={`Leg ${i() + 1}: ${l.qty.toLocaleString('en-IN')} shares at ₹${props.money(l.price)} (${l.pct}% of the total)`}>
            {l.pct >= 8 && props.legs.length <= 12 ? `${l.pct}%` : ''}
          </span>
        )}
      </For>
    </div>
  );
}
